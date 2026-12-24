// @vitest-environment happy-dom
// Copying outside the editor of a locked note, and inside it (lockedCopy.ts, editorSecret.ts).
import { afterEach, describe, expect, it, vi } from "vitest";

import { createNoteEditor } from "./editor";
import { copySecret } from "./lockedCopy";

const copied = (target: EventTarget | null, defaultPrevented = false) => {
  const preventDefault = vi.fn();
  const copy = vi.fn();
  copySecret({ defaultPrevented, preventDefault, target }, copy);
  return { preventDefault, copy };
};

const field = (html: string) => {
  document.body.innerHTML = html;
  const input = document.querySelector("input");
  if (input === null) throw new Error("no field");
  input.setSelectionRange(0, 4);
  return input;
};

afterEach(() => {
  document.body.innerHTML = "";
});

describe("copying from a page of locked notes", () => {
  it("goes through the backend and never by itself", () => {
    const { preventDefault, copy } = copied(field('<input value="lamp post">'));
    expect(preventDefault).toHaveBeenCalled();
    expect(copy).toHaveBeenCalledWith("lamp");
  });

  it("gives out no code", () => {
    const { preventDefault, copy } = copied(
      field('<form data-no-copy><input value="AAAA-BBBB"></form>'),
    );
    expect(preventDefault).toHaveBeenCalled();
    expect(copy).not.toHaveBeenCalled();
  });

  it("leaves what the editor answered alone", () => {
    expect(copied(field('<input value="lamp">'), true).copy).not.toHaveBeenCalled();
  });
});

describe("the editor of a locked note", () => {
  const make = (copy: (text: string) => Promise<boolean>) => {
    const host = document.createElement("div");
    document.body.append(host);
    const editor = createNoteEditor(host, {
      secret: { copy },
      text: "lamp post",
      label: "Text",
      placeholder: "",
      taskLabel: "",
      onChange: () => undefined,
      onFocus: () => undefined,
      codeCopy: { label: "", copied: "", copy },
      hiddenChar: () => "",
    });
    const content = host.querySelector(".cm-content");
    if (content === null) throw new Error("no editor");
    return { editor, content };
  };

  it("has no spell check and lets nothing complete or learn", () => {
    const { content } = make(() => Promise.resolve(true));
    expect(content.getAttribute("spellcheck")).toBe("false");
    expect(content.getAttribute("autocomplete")).toBe("off");
    expect(content.getAttribute("writingsuggestions")).toBe("false");
  });

  it("lets no text be dragged out", () => {
    const { content } = make(() => Promise.resolve(true));
    const drag = new Event("dragstart", { bubbles: true, cancelable: true });
    content.dispatchEvent(drag);
    expect(drag.defaultPrevented).toBe(true);
  });

  it("writes no copy onto the clipboard itself", () => {
    const { content } = make(() => Promise.resolve(true));
    for (const type of ["copy", "cut"]) {
      const event = new Event(type, { bubbles: true, cancelable: true });
      content.dispatchEvent(event);
      expect(event.defaultPrevented, type).toBe(true);
    }
  });
});
