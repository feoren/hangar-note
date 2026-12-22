// @vitest-environment happy-dom
import { undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createNoteEditor, type NoteEditor } from "./editor";
import { createImageCache } from "./noteImages";

const path = (digit: string) => `assets/${digit.repeat(64)}.png`;
const A = path("a");
const B = path("b");
const words = {
  image: "Image",
  unavailable: "Image not available",
  size: "Image size",
  sizeHint: "Drag",
};

let editor: NoteEditor;
let parent: HTMLElement;

// A page without a layout: every image is 800 pixels wide of its own, the text 600.
const NATURAL = 800;
const ROOM = 600;

beforeEach(() => {
  vi.spyOn(HTMLImageElement.prototype, "naturalWidth", "get").mockReturnValue(NATURAL);
  vi.spyOn(HTMLImageElement.prototype, "naturalHeight", "get").mockReturnValue(NATURAL / 2);
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(ROOM);
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockImplementation(function (
    this: HTMLElement,
  ) {
    const chosen =
      this.closest<HTMLElement>(".cm-note-image")?.style.getPropertyValue("--image-chosen");
    return chosen === undefined || chosen === "" ? 500 : Math.min(ROOM, parseInt(chosen, 10));
  });
});

afterEach(() => {
  editor.destroy();
  parent.remove();
  vi.restoreAllMocks();
});

async function settle() {
  await new Promise((resolve) => setTimeout(resolve, 5));
}

async function open(text: string, readOnly = false) {
  parent = document.createElement("div");
  document.body.append(parent);
  const onChange = vi.fn();
  const scope = createImageCache().scope("", {
    read: () => Promise.resolve({ mime: "image/png", data: "AAAA" }),
    add: () => Promise.resolve(A),
  });
  editor = createNoteEditor(parent, {
    text,
    label: "Note",
    placeholder: "Write",
    taskLabel: "Task",
    readOnly,
    onChange,
    onFocus: () => undefined,
    images: {
      scope: () => scope,
      words,
      onFailed: vi.fn(),
      onDropped: vi.fn(),
      onShrunk: vi.fn(),
    },
  });
  await loaded();
  const content = parent.querySelector<HTMLElement>(".cm-content");
  const view = content && EditorView.findFromDOM(content);
  if (!view) throw new Error("editor missing");
  return { view, onChange, text: () => view.state.doc.toString() };
}

/** Lets the images arrive, as the browser would. */
async function loaded() {
  await settle();
  for (const img of parent.querySelectorAll("img")) img.dispatchEvent(new Event("load"));
}

const handles = () => [...parent.querySelectorAll<HTMLElement>(".cm-image-handle")];
function handle(index = 0): HTMLElement {
  const found = handles()[index];
  if (!found) throw new Error("handle missing");
  found.setPointerCapture = () => undefined;
  return found;
}
const shown = (index = 0) =>
  handle(index).closest<HTMLElement>(".cm-note-image")?.style.getPropertyValue("--image-chosen");

const pointer = (target: HTMLElement, type: string, clientX: number) => {
  target.dispatchEvent(
    new PointerEvent(type, { clientX, button: 0, isPrimary: true, pointerId: 1, bubbles: true }),
  );
};
const key = (target: EventTarget, name: string, init: KeyboardEventInit = {}) => {
  const event = new KeyboardEvent("keydown", {
    key: name,
    bubbles: true,
    cancelable: true,
    ...init,
  });
  target.dispatchEvent(event);
  return event;
};

describe("dragging the corner of an image", () => {
  it("changes the drawing on the way and the text once at the end", async () => {
    const { view, text, onChange } = await open(`a\n![Cat](${A})\nb`);
    const corner = handle();
    pointer(corner, "pointerdown", 500);
    pointer(corner, "pointermove", 450);
    pointer(corner, "pointermove", 400);
    expect(shown()).toBe("400px");
    expect(onChange).not.toHaveBeenCalled();
    pointer(corner, "pointerup", 400);
    expect(text()).toBe(`a\n![Cat|400](${A})\nb`);
    expect(onChange).toHaveBeenCalledTimes(1);
    // The same element: no blink.
    expect(handle()).toBe(corner);
    expect(shown()).toBe("400px");
    undo(view);
    expect(text()).toBe(`a\n![Cat](${A})\nb`);
    expect(shown()).toBe("");
  });

  it("ends at the text's width and at 40 pixels", async () => {
    const { text } = await open(`![](${A})`);
    pointer(handle(), "pointerdown", 500);
    pointer(handle(), "pointermove", 5000);
    pointer(handle(), "pointerup", 5000);
    expect(text()).toBe(`![|600](${A})`);
    pointer(handle(), "pointerdown", 500);
    pointer(handle(), "pointermove", -5000);
    pointer(handle(), "pointerup", -5000);
    expect(text()).toBe(`![|40](${A})`);
  });

  it("changes nothing with a mere click", async () => {
    const { text, onChange } = await open(`![|700](${A})`);
    pointer(handle(), "pointerdown", 500);
    pointer(handle(), "pointerup", 500);
    expect(text()).toBe(`![|700](${A})`);
    expect(shown()).toBe("700px");
    expect(onChange).not.toHaveBeenCalled();
  });

  it("takes a shaky click for no drag, but follows a drag back to a small change", async () => {
    const { text, onChange } = await open(`![](${A})`);
    pointer(handle(), "pointerdown", 500);
    pointer(handle(), "pointermove", 502);
    pointer(handle(), "pointerup", 502);
    expect(text()).toBe(`![](${A})`);
    expect(onChange).not.toHaveBeenCalled();
    pointer(handle(), "pointerdown", 500);
    pointer(handle(), "pointermove", 450);
    pointer(handle(), "pointermove", 499);
    pointer(handle(), "pointerup", 499);
    expect(text()).toBe(`![|499](${A})`);
  });

  it("goes back with Escape or when the pointer is lost", async () => {
    const { text, onChange } = await open(`![|300](${A})`);
    for (const end of [
      () => key(window, "Escape"),
      () => {
        pointer(handle(), "pointercancel", 0);
      },
    ]) {
      pointer(handle(), "pointerdown", 300);
      pointer(handle(), "pointermove", 200);
      expect(shown()).toBe("200px");
      end();
      expect(shown()).toBe("300px");
      pointer(handle(), "pointermove", 100);
      pointer(handle(), "pointerup", 100);
      expect(shown()).toBe("300px");
    }
    expect(text()).toBe(`![|300](${A})`);
    expect(onChange).not.toHaveBeenCalled();
    // Escape is anyone's again.
    expect(key(window, "Escape").defaultPrevented).toBe(false);
  });

  it("goes back to the automatic size with a double click", async () => {
    const { view, text } = await open(`![Cat|300](${A})`);
    handle().dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true }));
    expect(text()).toBe(`![Cat](${A})`);
    expect(shown()).toBe("");
    undo(view);
    expect(text()).toBe(`![Cat|300](${A})`);
  });

  it("tells the images of a line and the same image twice apart", async () => {
    const line = `![](${A}) \`![](${A})\` ![](${B}) ![](${A})`;
    const { text } = await open(`${line}\n![](${A})`);
    expect(handles()).toHaveLength(4);
    const drag = (index: number, to: number) => {
      pointer(handle(index), "pointerdown", 500);
      pointer(handle(index), "pointermove", to);
      pointer(handle(index), "pointerup", to);
    };
    drag(2, 200);
    drag(3, 300);
    drag(1, 100);
    expect(text()).toBe(`![](${A}) \`![](${A})\` ![|100](${B}) ![|200](${A})\n![|300](${A})`);
    expect([0, 1, 2, 3].map(shown)).toEqual(["", "100px", "200px", "300px"]);
  });

  it("escapes the bar in a table", async () => {
    const { text } = await open(`| a | b |\n| - | - |\n| ![x](${A}) | c |\n`);
    pointer(handle(), "pointerdown", 500);
    pointer(handle(), "pointermove", 200);
    pointer(handle(), "pointerup", 200);
    expect(text()).toContain(`| ![x\\|200](${A}) | c |`);
    expect(shown()).toBe("200px");
  });
});

describe("a text that changes during a drag", () => {
  const begin = () => {
    pointer(handle(), "pointerdown", 500);
    pointer(handle(), "pointermove", 200);
  };

  it("takes the size at the moved place", async () => {
    const { view, text } = await open(`a\n![](${A})`);
    begin();
    view.dispatch({ changes: { from: 0, insert: `![](${A})\n` } });
    await loaded();
    const corner = handle(1);
    expect(shown(1)).toBe("200px");
    pointer(corner, "pointerup", 200);
    expect(text()).toBe(`![](${A})\na\n![|200](${A})`);
  });

  it("takes no size once the link changed, another note came or the note is locked", async () => {
    const changes: [(view: EditorView) => void, string][] = [
      [
        (view) => {
          view.dispatch({ changes: { from: 2, insert: "x" } });
        },
        `![x](${A})`,
      ],
      [
        () => {
          editor.load(`![](${A})`);
        },
        `![](${A})`,
      ],
      [
        () => {
          editor.setReadOnly(true);
        },
        `![](${A})`,
      ],
      [
        (view) => {
          view.dispatch({ changes: { from: 0, to: view.state.doc.length } });
        },
        "",
      ],
    ];
    for (const [change, expected] of changes) {
      const { view, text } = await open(`![](${A})`);
      begin();
      const corner = handle();
      change(view);
      pointer(corner, "pointermove", 150);
      pointer(corner, "pointerup", 150);
      expect(text()).toBe(expected);
      expect(key(window, "Escape").defaultPrevented).toBe(false);
      editor.destroy();
      parent.remove();
    }
  });
});

describe("the handle with the keyboard", () => {
  it("has a name, a value and a place in the tab order", async () => {
    await open(`![Cat|300](${A})\n\n![](${B})`);
    expect(handle().getAttribute("role")).toBe("slider");
    expect(handle().getAttribute("aria-label")).toBe("Image size: Cat");
    expect(handle(1).getAttribute("aria-label")).toBe("Image size: Image");
    expect(handle().tabIndex).toBe(0);
    handle().focus();
    expect(handle().getAttribute("aria-valuenow")).toBe("300");
    expect(handle().getAttribute("aria-valuemax")).toBe("600");
  });

  it("changes the size with the arrows and writes it with Enter, as one step", async () => {
    const { view, text, onChange } = await open(`![](${A})`);
    handle().focus();
    key(handle(), "ArrowLeft");
    key(handle(), "ArrowLeft");
    key(handle(), "ArrowLeft", { shiftKey: true });
    expect(shown()).toBe("430px");
    expect(onChange).not.toHaveBeenCalled();
    key(handle(), "Enter");
    expect(text()).toBe(`![|430](${A})`);
    key(handle(), "z", { ctrlKey: true });
    expect(text()).toBe(`![](${A})`);
    expect(view.state.doc.length).toBeGreaterThan(0);
  });

  it("writes it when the focus goes", async () => {
    const { text } = await open(`![](${A})`);
    handle().focus();
    key(handle(), "ArrowLeft");
    handle().blur();
    await settle();
    expect(text()).toBe(`![|490](${A})`);
  });

  it("takes it back with Escape, and leaves for the text with the next", async () => {
    const { view, text } = await open(`![|300](${A})`);
    handle().focus();
    key(handle(), "ArrowLeft");
    expect(key(handle(), "Escape").defaultPrevented).toBe(true);
    expect(shown()).toBe("300px");
    expect(document.activeElement).toBe(handle());
    key(handle(), "Escape");
    expect(document.activeElement).toBe(view.contentDOM);
    await settle();
    expect(text()).toBe(`![|300](${A})`);
  });

  it("is told to stop by the window as well", async () => {
    const { text } = await open(`![](${A})`);
    expect(editor.cancelImageSize()).toBe(false);
    key(handle(), "ArrowLeft");
    expect(editor.cancelImageSize()).toBe(true);
    expect(shown()).toBe("");
    expect(text()).toBe(`![](${A})`);
  });

  it("brings the automatic size back with Delete", async () => {
    const { text } = await open(`![Cat|300](${A})`);
    key(handle(), "Delete");
    expect(text()).toBe(`![Cat](${A})`);
  });
});

describe("a locked note", () => {
  it("has no handle, and gets it with the lock gone", async () => {
    await open(`![](${A})`, true);
    expect(handles()).toHaveLength(0);
    editor.setReadOnly(false);
    expect(handles()).toHaveLength(1);
    editor.setReadOnly(true);
    expect(handles()).toHaveLength(0);
  });
});
