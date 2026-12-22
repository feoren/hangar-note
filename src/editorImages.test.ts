// @vitest-environment happy-dom
import { undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

import { createNoteEditor, type NoteEditor } from "./editor";
import { fitImage, MAX_IMAGE_BYTES } from "./imageShrink";
import { createImageCache } from "./noteImages";

vi.mock("./imageShrink", async (original) => {
  const real = await original<typeof import("./imageShrink")>();
  return { ...real, fitImage: vi.fn((file: Blob) => real.fitImage(file)) };
});

const PATH = `assets/${"a".repeat(64)}.png`;
const LINK = `![](${PATH})`;
const words = {
  image: "Image",
  unavailable: "Image not available",
  size: "Image size",
  sizeHint: "Drag",
};

let editor: NoteEditor | null = null;
let parent: HTMLElement;

/** An editor with images; `store` finishes the save of a pasted one. */
function open(text: string, add?: () => Promise<string>) {
  parent = document.createElement("div");
  document.body.append(parent);
  let store: (path: string) => void = () => undefined;
  const onChange = vi.fn();
  const onFailed = vi.fn();
  const onDropped = vi.fn();
  const onShrunk = vi.fn();
  let taken = true;
  const adding = vi.fn(
    add ??
      (() =>
        new Promise<string>((resolve) => {
          store = resolve;
        })),
  );
  const scope = createImageCache().scope("", {
    read: () => Promise.resolve({ mime: "image/png", data: "AAAA" }),
    add: adding,
  });
  editor = createNoteEditor(parent, {
    text,
    label: "Note",
    placeholder: "Write",
    taskLabel: "Task",
    onChange,
    onFocus: () => undefined,
    images: { scope: () => scope, words, onFailed, onDropped, onShrunk, takes: () => taken },
  });
  const content = parent.querySelector<HTMLElement>(".cm-content");
  if (!content) throw new Error("editor missing");
  const view = EditorView.findFromDOM(content);
  if (!view) throw new Error("editor missing");
  const finish = async (path = PATH) => {
    await vi.waitFor(() => {
      expect(adding).toHaveBeenCalled();
    });
    store(path);
    await settle();
  };
  const leaveNote = () => {
    taken = false;
  };
  return {
    view,
    content,
    editor,
    onChange,
    onFailed,
    onDropped,
    onShrunk,
    adding,
    finish,
    leaveNote,
  };
}

async function settle() {
  await new Promise((resolve) => setTimeout(resolve, 10));
}

function paste(content: HTMLElement, text: string, files: File[]): Event {
  const event = new Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(event, "clipboardData", {
    value: { files, getData: (type: string) => (type === "text/plain" ? text : "") },
  });
  content.dispatchEvent(event);
  return event;
}

const png = () => new File(["x"], "image.png", { type: "image/png" });

afterEach(() => {
  editor?.destroy();
  editor = null;
  parent.remove();
});

describe("pasting an image", () => {
  it("puts its link at the cursor, as one step to undo", async () => {
    const { view, content, finish } = open("ab");
    view.dispatch({ selection: { anchor: 1 } });
    expect(paste(content, "", [png()]).defaultPrevented).toBe(true);
    await finish();
    expect(view.state.doc.toString()).toBe(`a${LINK}b`);
    expect(view.state.selection.main.head).toBe(1 + LINK.length);
    undo(view);
    expect(view.state.doc.toString()).toBe("ab");
  });

  it("follows its place while the text changes, and leaves the cursor where it went", async () => {
    const { view, content, finish } = open("ab");
    view.dispatch({ selection: { anchor: 1 } });
    paste(content, "", [png()]);
    view.dispatch({ changes: { from: 0, insert: "new " }, selection: { anchor: 0 } });
    view.dispatch({ changes: { from: 5, insert: "typed" } });
    await finish();
    expect(view.state.doc.toString()).toBe(`new a${LINK}typedb`);
    expect(view.state.selection.main.head).toBe(0);
    undo(view);
    expect(view.state.doc.toString()).toBe("new atypedb");
  });

  it("replaces what was selected, unless it was typed over meanwhile", async () => {
    const first = open("one two");
    first.view.dispatch({ selection: { anchor: 4, head: 7 } });
    paste(first.content, "", [png()]);
    await first.finish();
    expect(first.view.state.doc.toString()).toBe(`one ${LINK}`);
    first.editor.destroy();
    parent.remove();

    const second = open("one two");
    second.view.dispatch({ selection: { anchor: 4, head: 7 } });
    paste(second.content, "", [png()]);
    second.view.dispatch({ changes: { from: 4, to: 7, insert: "six" } });
    await second.finish();
    expect(second.view.state.doc.toString()).toContain("six");
    expect(second.view.state.doc.toString()).toContain(LINK);
  });

  it("goes nowhere once another note is loaded, the note is locked or the editor is gone", async () => {
    const loaded = open("ab");
    paste(loaded.content, "", [png()]);
    loaded.editor.load("other");
    await loaded.finish();
    expect(loaded.view.state.doc.toString()).toBe("other");
    loaded.editor.destroy();
    parent.remove();

    const locked = open("ab");
    paste(locked.content, "", [png()]);
    locked.editor.setReadOnly(true);
    await locked.finish();
    expect(locked.view.state.doc.toString()).toBe("ab");
    locked.editor.destroy();
    parent.remove();

    const gone = open("ab");
    paste(gone.content, "", [png()]);
    gone.editor.destroy();
    await gone.finish();
    expect(gone.onChange).not.toHaveBeenCalled();
  });

  it("says that an image was not pasted when its note cannot take it any more", async () => {
    const changes: ((note: ReturnType<typeof open>) => void)[] = [
      (note) => {
        note.editor.load("other");
      },
      (note) => {
        note.editor.setReadOnly(true);
      },
      (note) => {
        note.editor.destroy();
      },
      // The note left for one the editor does not show (on the desktop, deleted).
      (note) => {
        note.leaveNote();
      },
    ];
    for (const change of changes) {
      const note = open("ab");
      paste(note.content, "", [png()]);
      change(note);
      await note.finish();
      expect(note.onDropped).toHaveBeenCalledTimes(1);
      expect(note.onChange).not.toHaveBeenCalled();
      note.editor.destroy();
      parent.remove();
    }
  });

  it("says nothing more when the image went in", async () => {
    const { content, finish, onDropped } = open("ab");
    paste(content, "", [png()]);
    await finish();
    expect(onDropped).not.toHaveBeenCalled();
  });

  it("reports a file over the limit only after the other image is in", async () => {
    const { content, finish, onFailed, onChange } = open("ab");
    const large = png();
    Object.defineProperty(large, "size", { value: MAX_IMAGE_BYTES + 1 });
    paste(content, "", [large, png()]);
    await finish();
    expect(onFailed).toHaveBeenCalledExactlyOnceWith("image-too-large");
    // A change takes the sticky note's line away, so the report has to come after it.
    expect(onFailed.mock.invocationCallOrder[0]).toBeGreaterThan(
      onChange.mock.invocationCallOrder[0] ?? Infinity,
    );
  });

  it.each([
    ["the first", [0, 1], 0],
    ["the second", [1, 0], 0],
    ["the first, over a selection", [0, 1], 2],
    ["the second, over a selection", [1, 0], 2],
  ])(
    "keeps the order of two quick pastes when %s is stored first",
    async (_name, order, marked) => {
      const stores: ((path: string) => void)[] = [];
      const add = () =>
        new Promise<string>((resolve) => {
          stores.push(resolve);
        });
      const { view, content, adding } = open("xy", add);
      view.dispatch({ selection: { anchor: 0, head: marked } });
      paste(content, "", [png()]);
      paste(content, "", [png()]);
      await vi.waitFor(() => {
        expect(adding).toHaveBeenCalledTimes(2);
      });
      const paths = [PATH, `assets/${"b".repeat(64)}.png`];
      for (const at of order) {
        stores[at]?.(paths[at] ?? "");
        await settle();
      }
      const links = paths.map((path) => `![](${path})`).join("");
      expect(view.state.doc.toString()).toBe(marked === 0 ? `${links}xy` : links);
      expect(view.state.selection.main.head).toBe(links.length);
    },
  );

  it("tells when the images on their way are in", async () => {
    const { view, content, editor: note, finish } = open("");
    expect(note.pendingImages()).toBeNull();
    paste(content, "", [png()]);
    const pending = note.pendingImages();
    expect(pending).not.toBeNull();
    await finish();
    await pending;
    expect(view.state.doc.toString()).toBe(LINK);
    expect(note.pendingImages()).toBeNull();
  });

  it("does nothing in a read-only note", async () => {
    const { content, editor: note, adding, onFailed } = open("ab");
    note.setReadOnly(true);
    paste(content, "", [png()]);
    await settle();
    expect(adding).not.toHaveBeenCalled();
    expect(onFailed).not.toHaveBeenCalled();
  });

  it("lets text win over the picture beside it", async () => {
    const { content, adding } = open("ab");
    paste(content, "Cell", [png()]);
    await settle();
    expect(adding).not.toHaveBeenCalled();
  });

  it("refuses a file over the limit before reading it", async () => {
    const { content, adding, onFailed } = open("ab");
    const large = png();
    Object.defineProperty(large, "size", { value: MAX_IMAGE_BYTES + 1 });
    paste(content, "", [large]);
    await settle();
    expect(onFailed).toHaveBeenCalledWith("image-too-large");
    expect(adding).not.toHaveBeenCalled();
  });

  it("reports what the backend refuses and leaves the text alone", async () => {
    // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- as Tauri does.
    const { view, content, onFailed } = open("ab", () => Promise.reject("image-type"));
    paste(content, "", [png()]);
    await vi.waitFor(() => {
      expect(onFailed).toHaveBeenCalledWith("image-type");
    });
    expect(view.state.doc.toString()).toBe("ab");
  });

  it("says that an image was scaled down once it is in", async () => {
    const { view, content, finish, onShrunk, onFailed, onChange } = open("ab");
    vi.mocked(fitImage).mockResolvedValueOnce({ blob: png(), shrunk: true });
    paste(content, "", [png()]);
    expect(onShrunk).not.toHaveBeenCalled();
    await finish();
    expect(view.state.doc.toString()).toContain(LINK);
    expect(onShrunk).toHaveBeenCalledTimes(1);
    // A change takes the sticky note's line away, so the report has to come after it.
    expect(onShrunk.mock.invocationCallOrder[0]).toBeGreaterThan(
      onChange.mock.invocationCallOrder[0] ?? Infinity,
    );
    expect(onFailed).not.toHaveBeenCalled();
  });

  it("says nothing of the kind for an image that fits", async () => {
    const { content, finish, onShrunk } = open("ab");
    paste(content, "", [png()]);
    await finish();
    expect(onShrunk).not.toHaveBeenCalled();
  });

  it("is only answered in a note that takes no images", () => {
    parent = document.createElement("div");
    document.body.append(parent);
    const onImageRefused = vi.fn();
    editor = createNoteEditor(parent, {
      text: "ab",
      label: "Note",
      placeholder: "Write",
      taskLabel: "Task",
      onChange: () => undefined,
      onFocus: () => undefined,
      onImageRefused,
    });
    const content = parent.querySelector<HTMLElement>(".cm-content");
    if (!content) throw new Error("editor missing");
    paste(content, "", [png()]);
    expect(onImageRefused).toHaveBeenCalledTimes(1);
    expect(parent.querySelector(".cm-note-image")).toBeNull();
  });
});

describe("images in the editor", () => {
  const shown = () => parent.querySelectorAll(".cm-note-image");

  it("stand below the line that links them", async () => {
    open(`# Title\n\nText ![Cat](${PATH}) more\nnext`);
    await settle();
    expect(shown()).toHaveLength(1);
    expect(shown()[0]?.previousElementSibling?.textContent).toContain("Text");
    expect(shown()[0]?.nextElementSibling?.textContent).toBe("next");
    expect(shown()[0]?.querySelector("img")?.alt).toBe("Cat");
  });

  it("are not drawn from code, escaped text or another address", async () => {
    open(
      [
        "```",
        LINK,
        "```",
        "",
        "```md",
        LINK,
        "```",
        "",
        `\`${LINK}\``,
        "",
        `\\${LINK}`,
        "",
        "![x](https://example.com/x.png)",
      ].join("\n"),
    );
    await settle();
    expect(shown()).toHaveLength(0);
  });

  it("keep their element while the text around them changes", async () => {
    const { view } = open(`a\n\n${LINK}\n\nb`);
    await settle();
    const before = shown()[0];
    view.dispatch({ changes: { from: 0, insert: "typed " } });
    view.dispatch({ changes: { from: view.state.doc.length, insert: " more" } });
    expect(before).toBeDefined();
    expect(shown()[0]).toBe(before);
  });

  it("go with their link", async () => {
    const { view } = open(LINK);
    await settle();
    view.dispatch({ changes: { from: LINK.length - 1, to: LINK.length } });
    expect(shown()).toHaveLength(0);
  });
});
