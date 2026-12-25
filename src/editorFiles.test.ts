// @vitest-environment happy-dom
import { undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

import { installBrowserGuard } from "./browserGuard";
import { createNoteEditor, type NoteEditor } from "./editor";
import type { FileWords } from "./fileCardView";
import { fileScope, type FileBackend, type FileRefusal } from "./noteFiles";
import { createImageCache } from "./noteImages";
import { renderMarkdown } from "./markdownPreview";

const HASH = "0123456789abcdef".repeat(2);
const PATH = `files/${HASH}/Plan.pdf`;
const words: FileWords = {
  kind: "File",
  unavailable: "File not available",
  open: (name, type, size) => `Open ${name}, ${type}, ${size}`,
  show: (name, type, size) => `Show ${name}, ${type}, ${size}`,
  language: "en",
};

let editor: NoteEditor | null = null;

afterEach(() => {
  editor?.destroy();
  editor = null;
  document.body.replaceChildren();
});

function open(text: string, over: Partial<FileBackend> = {}, readOnly = false) {
  const parent = document.createElement("div");
  document.body.append(parent);
  const backend = {
    read: vi.fn(() => Promise.resolve({ name: "Plan.pdf", size: 2048, action: "open" })),
    open: vi.fn(() => Promise.resolve("open")),
    add: vi.fn((name: string) => Promise.resolve({ address: PATH, name })),
    pick: vi.fn(() =>
      Promise.resolve({ files: [{ address: PATH, name: "Plan.pdf" }], failed: null }),
    ),
    ...over,
  };
  const source = fileScope(backend);
  const onFailed = vi.fn();
  const onDropped = vi.fn();
  const copied = vi.fn();
  const onCopying = vi.fn(() => copied);
  const onRefused = vi.fn<(refusal: FileRefusal) => void>();
  editor = createNoteEditor(parent, {
    text,
    label: "Note",
    placeholder: "Write",
    taskLabel: "Task",
    onChange: () => undefined,
    onFocus: () => undefined,
    images: {
      scope: () =>
        createImageCache().scope("", {
          read: () => Promise.resolve(null),
          add: () => Promise.resolve(""),
        }),
      words: { image: "Image", unavailable: "no", size: "Size", sizeHint: "Drag" },
      onFailed,
      onDropped,
      onShrunk: () => undefined,
    },
    files: { scope: () => source, words, onFailed, onDropped, onCopying, onRefused },
  });
  const content = parent.querySelector<HTMLElement>(".cm-content");
  if (!content) throw new Error("editor missing");
  const view = EditorView.findFromDOM(content);
  if (!view) throw new Error("editor missing");
  if (readOnly) editor.setReadOnly(true);
  return {
    parent,
    content,
    view,
    editor,
    backend,
    onFailed,
    onDropped,
    onCopying,
    onRefused,
    copied,
  };
}

function drop(content: HTMLElement, files: File[]): Event {
  const event = new Event("drop", { bubbles: true, cancelable: true });
  Object.defineProperty(event, "dataTransfer", {
    value: { files, getData: () => "", types: ["Files"] },
  });
  Object.defineProperty(event, "clientX", { value: 0 });
  Object.defineProperty(event, "clientY", { value: 0 });
  content.dispatchEvent(event);
  return event;
}

describe("attached files in the editor", () => {
  it("show as a card with name, type and size that opens on a click", async () => {
    const { parent, backend } = open(`[anything](${PATH})\n\ntext`);
    await vi.waitFor(() => {
      expect(parent.querySelector(".note-file-meta")?.textContent).toBe("PDF · 2 kB");
    });
    const card = parent.querySelector<HTMLButtonElement>("button.note-file-card");
    expect(card?.getAttribute("aria-label")).toBe("Open Plan.pdf, PDF, 2 kB");
    card?.click();
    expect(backend.open).toHaveBeenCalledWith(PATH, "open");
  });

  it("ask about a changed file instead of opening anything", async () => {
    const opened = vi.fn((_path: string, wish: string) =>
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- error codes
      wish === "open" ? Promise.reject("file-changed") : Promise.resolve("open"),
    );
    const { parent, onRefused, onFailed } = open(`[a](${PATH})\n\ntext`, { open: opened });
    parent.querySelector<HTMLButtonElement>("button.note-file-card")?.click();
    await vi.waitFor(() => {
      expect(onRefused).toHaveBeenCalled();
    });
    expect(onFailed).not.toHaveBeenCalled();
    const refusal = onRefused.mock.calls[0]?.[0];
    expect(refusal?.message).toBe("files.changed");
    expect(refusal?.actions.map((each) => each.label)).toEqual([
      "files.openAnyway",
      "files.reveal",
    ]);
    refusal?.actions[0]?.run();
    refusal?.actions[1]?.run();
    expect(opened.mock.calls.map((call) => call[1])).toEqual(["open", "anyway", "show"]);
  });

  it("say that another program holds the file open, with the folder still reachable", async () => {
    const { parent, onRefused } = open(`[a](${PATH})\n\ntext`, {
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- error codes
      open: () => Promise.reject("file-busy"),
    });
    parent.querySelector<HTMLButtonElement>("button.note-file-card")?.click();
    await vi.waitFor(() => {
      expect(onRefused).toHaveBeenCalled();
    });
    const refusal = onRefused.mock.calls[0]?.[0];
    expect(refusal?.message).toBe("files.busy");
    expect(refusal?.actions.map((each) => each.label)).toEqual(["files.reveal"]);
  });

  it.each(["Delete", "Backspace"])("lose their link on %s, undoably", (key) => {
    const text = `before\n[a](${PATH})\nsee [b](${PATH}) now\nend`;
    const { parent, view } = open(text);
    // happy-dom reports a selection change at once, in the middle of CodeMirror's own update, so
    // the focus is only watched here; that it lands in the text is checked in a real browser.
    const focus = vi.spyOn(view, "focus").mockImplementation(() => undefined);
    const cards = () => parent.querySelectorAll<HTMLButtonElement>("button.note-file-card");
    expect(cards()[0]?.getAttribute("aria-keyshortcuts")).toBe("Delete Backspace");
    const press = (card: HTMLElement | undefined) => {
      card?.focus();
      const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
      card?.dispatchEvent(event);
      return event.defaultPrevented;
    };
    expect(press(cards()[0])).toBe(true);
    expect(view.state.doc.toString()).toBe(`before\nsee [b](${PATH}) now\nend`);
    expect(focus).toHaveBeenCalled();
    undo(view);
    expect(view.state.doc.toString()).toBe(text);
  });

  it("keep their link on Delete in a note that is only read", () => {
    const text = `[a](${PATH})\n\ntext`;
    const { parent, view } = open(text, {}, true);
    const card = parent.querySelector<HTMLButtonElement>("button.note-file-card");
    card?.dispatchEvent(new KeyboardEvent("keydown", { key: "Delete", bubbles: true }));
    expect(view.state.doc.toString()).toBe(text);
  });

  it.each([
    ["the header row", 2],
    ["the delimiter row", 9],
    ["a data row", 14],
  ])("put a drop on %s behind the whole table", async (_row, at) => {
    const table = "|a|b|\n|-|-|\n|1|2|";
    const { content, view } = open(`${table}\n\nend`);
    vi.spyOn(view, "posAtCoords").mockReturnValue(at);
    expect(at).toBeLessThanOrEqual(table.length);
    drop(content, [new File(["a"], "a.txt")]);
    await vi.waitFor(() => {
      expect(view.state.doc.toString()).toBe(`${table}\n\n[a.txt](${PATH})\n\nend`);
    });
  });

  it.each([
    ["a fenced block", "```js\nx\n\ny\n```", [0, 6, 8, 11]],
    ["an indented block", "    x\n    y", [2, 9]],
  ])("put a drop into %s behind it, never inside", async (_what, block, places) => {
    for (const at of places) {
      const { content, view, editor } = open(`${block}\nend\n`);
      vi.spyOn(view, "posAtCoords").mockReturnValue(at);
      drop(content, [new File(["a"], "a.txt")]);
      await vi.waitFor(() => {
        expect(view.state.doc.toString()).toContain(PATH);
      });
      expect(view.state.doc.toString()).toBe(`${block}\n\n[a.txt](${PATH})\nend\n`);
      editor.destroy();
    }
  });

  it("put a drop before a code block that is never closed", async () => {
    const { content, view } = open("top\n```\nx");
    vi.spyOn(view, "posAtCoords").mockReturnValue(9);
    drop(content, [new File(["a"], "a.txt")]);
    await vi.waitFor(() => {
      expect(view.state.doc.toString()).toBe(`top\n\n[a.txt](${PATH})\n\n\`\`\`\nx`);
    });
  });

  it("say when the file is not there", async () => {
    const { parent } = open(`[Plan.pdf](${PATH})`, {
      read: () => Promise.reject(new Error("file-missing")),
    });
    await vi.waitFor(() => {
      expect(parent.querySelector(".note-file-missing")).not.toBeNull();
    });
    expect(parent.querySelector<HTMLButtonElement>(".note-file-card")?.disabled).toBe(true);
  });

  it("show only the card outside the line being edited, the name once", async () => {
    const { content, parent } = open(`see [holiday.jpg](${PATH})\n\nmore`);
    await vi.waitFor(() => {
      expect(parent.querySelectorAll(".note-file-card")).toHaveLength(1);
    });
    expect(content.textContent).not.toContain(HASH);
    expect(content.textContent.split("Plan.pdf")).toHaveLength(2);
  });

  it("draw a card for an address in angle brackets, none for one written with entities", () => {
    expect(open(`[x](<${PATH}>)\n\nmore`).parent.querySelector(".note-file-card")).not.toBeNull();
    editor?.destroy();
    document.body.replaceChildren();
    const coded = open(`[x](${PATH.replace("/", "&#47;")})\n\nmore`);
    expect(coded.parent.querySelector(".note-file-card")).toBeNull();
  });

  it("put dropped files on lines of their own without cutting a word", async () => {
    const { content, view } = open("start\nnext");
    drop(content, [new File(["a"], "a.txt"), new File(["b"], "b.txt")]);
    await vi.waitFor(() => {
      expect(view.state.doc.toString()).toBe(`start\n[a.txt](${PATH})\n[b.txt](${PATH})\nnext`);
    });
  });

  it("say that a large file is being copied", async () => {
    const big = new File(["x"], "big.bin");
    Object.defineProperty(big, "size", { value: 20 * 1024 * 1024 });
    let finish: (file: { address: string; name: string }) => void = () => undefined;
    const { content, onCopying, copied } = open("", {
      add: () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    });
    drop(content, [big]);
    expect(onCopying).toHaveBeenCalledOnce();
    await vi.waitFor(() => {
      finish({ address: PATH, name: "big.bin" });
      expect(copied).toHaveBeenCalledOnce();
    });
  });

  it.each(["failed", "left"])("take the copying hint away when the copy %s", async (end) => {
    let finish: () => void = () => undefined;
    const { editor, copied } = open("", {
      pick: (copying) =>
        new Promise((resolve, reject) => {
          copying(true);
          finish = () => {
            if (end === "failed") reject(new Error("no"));
            else resolve({ files: [], failed: null });
          };
        }),
    });
    editor.attachFile();
    expect(copied).not.toHaveBeenCalled();
    if (end === "left") editor.destroy();
    finish();
    await vi.waitFor(() => {
      expect(copied).toHaveBeenCalledOnce();
    });
  });

  it("call a folder that cannot be read not a plain file", async () => {
    const folder = new File(["x"], "docs");
    Object.defineProperty(folder, "arrayBuffer", {
      value: () => Promise.reject(new DOMException("NotReadableError")),
    });
    const { content, onFailed, backend } = open("");
    drop(content, [folder]);
    await vi.waitFor(() => {
      expect(onFailed).toHaveBeenCalledWith("file-not-plain");
    });
    expect(backend.add).not.toHaveBeenCalled();
  });

  it("do not make a note wait while the dialog is open", async () => {
    let chosen: (value: { files: never[]; failed: null }) => void = () => undefined;
    let copying: (large: boolean) => void = () => undefined;
    const { editor } = open("", {
      pick: vi.fn((onCopy: (large: boolean) => void) => {
        copying = onCopy;
        return new Promise<{ files: never[]; failed: null }>((resolve) => {
          chosen = resolve;
        });
      }),
    });
    editor.attachFile();
    expect(editor.pendingImages()).toBeNull();
    copying(false);
    expect(editor.pendingImages()).not.toBeNull();
    chosen({ files: [], failed: null });
    await vi.waitFor(() => {
      expect(editor.pendingImages()).toBeNull();
    });
  });

  it("draw nothing for a link in code", () => {
    const { parent } = open(`\`[Plan.pdf](${PATH})\``);
    expect(parent.querySelector(".note-file-card")).toBeNull();
  });

  it("are copied from a drop and linked in the text", async () => {
    const { content, view, backend } = open("start");
    const event = drop(content, [new File(["x"], "Plan.pdf", { type: "application/pdf" })]);
    expect(event.defaultPrevented).toBe(true);
    await vi.waitFor(() => {
      expect(view.state.doc.toString()).toContain(`[Plan.pdf](${PATH})`);
    });
    expect(backend.add).toHaveBeenCalledOnce();
  });

  it("say why a drop was not taken and leave the text", async () => {
    const { content, view, onFailed } = open("start", {
      add: () => Promise.reject(new Error("file-not-plain")),
    });
    drop(content, [new File(["x"], "a.txt")]);
    await vi.waitFor(() => {
      expect(onFailed).toHaveBeenCalled();
    });
    expect(view.state.doc.toString()).toBe("start");
  });

  it("are chosen in the dialog from Attach file", async () => {
    const { editor, view } = open("");
    editor.attachFile();
    await vi.waitFor(() => {
      expect(view.state.doc.toString()).toBe(`[Plan.pdf](${PATH})\n`);
    });
  });
});

describe("attached files in the preview", () => {
  it("become a slot with the file's own name, whatever the link says", () => {
    const html = renderMarkdown(`[holiday.jpg](files/${HASH}/setup.exe)`);
    expect(html).toContain(`data-note-file="files/${HASH}/setup.exe"`);
    expect(html).toContain(">setup.exe</span>");
    expect(html).not.toContain("holiday");
  });

  it("leave other links as they are", () => {
    expect(renderMarkdown("[a](files/x.pdf)")).toContain('class="md-link"');
  });
});

describe("files dropped while the guard is on", () => {
  let remove = () => {};

  afterEach(() => {
    remove();
  });

  function drag(element: Element, type: string) {
    const event = new Event(type, { bubbles: true, cancelable: true });
    const dataTransfer = {
      types: ["Files"],
      files: [new File(["x"], "Plan.pdf")],
      dropEffect: "",
      getData: () => "",
    };
    Object.defineProperty(event, "dataTransfer", { value: dataTransfer });
    Object.defineProperty(event, "clientX", { value: 0 });
    Object.defineProperty(event, "clientY", { value: 0 });
    element.dispatchEvent(event);
    return { prevented: event.defaultPrevented, effect: dataTransfer.dropEffect };
  }

  it("reach a note that can be written, and navigate nowhere", async () => {
    remove = installBrowserGuard(window, { blockBrowserKeys: false });
    const { content, view } = open("");
    expect(drag(content, "dragover")).toEqual({ prevented: true, effect: "copy" });
    expect(drag(content, "drop").prevented).toBe(true);
    await vi.waitFor(() => {
      expect(view.state.doc.toString()).toContain(`[Plan.pdf](${PATH})`);
    });
  });

  it("are refused everywhere else, on a read only note too", () => {
    remove = installBrowserGuard(window, { blockBrowserKeys: false });
    const { content, parent, backend } = open("", {}, true);
    for (const element of [content, parent, document.body]) {
      expect(drag(element, "dragover")).toEqual({ prevented: true, effect: "none" });
      expect(drag(element, "drop").prevented).toBe(true);
    }
    expect(backend.add).not.toHaveBeenCalled();
  });
});
