// @vitest-environment happy-dom
// Copying outside the editor of a locked note, and inside it (lockedCopy.ts, editorSecret.ts).
import { afterEach, describe, expect, it, vi } from "vitest";

import { createNoteEditor } from "./editor";
import { copySecret, guardSecret } from "./lockedCopy";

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

describe("a selection that reaches into a page of locked notes", () => {
  let stop: () => void = () => undefined;
  afterEach(() => {
    stop();
    window.getSelection()?.removeAllRanges();
  });
  const at = (id: string): HTMLElement => {
    const found = document.getElementById(id);
    if (found === null) throw new Error(`no ${id}`);
    return found;
  };
  const guard = () => {
    document.body.innerHTML = `<nav id="side">All notes</nav><p id="next">Other</p>
      <main id="page"><h2 id="title">Lantern plan</h2>
      <div data-no-copy id="code">AAAA-BBBB</div><p id="after">End</p>
      <div class="cm-editor"><div id="text">words</div></div></main>`;
    const copy = vi.fn(() => Promise.resolve(true));
    stop = guardSecret(at("page"), () => copy);
    return copy;
  };
  const select = (from: string, to: string) => {
    const end = at(to);
    window.getSelection()?.setBaseAndExtent(at(from), 0, end, end.childNodes.length);
  };
  const fire = (type: string, target: EventTarget) => {
    const event = new Event(type, { bubbles: true, cancelable: true });
    target.dispatchEvent(event);
    return event;
  };

  it("goes through the backend although the event is told outside", () => {
    const copy = guard();
    select("side", "title");
    for (const type of ["copy", "cut"]) {
      copy.mockClear();
      expect(fire(type, at("side")).defaultPrevented, type).toBe(true);
      expect(copy).toHaveBeenCalledTimes(1);
      expect(copy).toHaveBeenCalledWith(expect.stringContaining("Lantern plan"));
    }
  });

  it("is not dragged out, not by its words either", () => {
    guard();
    select("side", "title");
    expect(fire("dragstart", at("side").firstChild ?? at("side")).defaultPrevented).toBe(true);
  });

  it("gives out no code it only runs over", () => {
    const copy = guard();
    select("side", "after");
    expect(fire("copy", at("side")).defaultPrevented).toBe(true);
    expect(copy).not.toHaveBeenCalled();
  });

  it("stays as it is wholly outside, and in the editor, which answers itself", () => {
    const copy = guard();
    select("side", "next");
    for (const type of ["copy", "dragstart"])
      expect(fire(type, at("side")).defaultPrevented).toBe(false);
    expect(fire("copy", at("text")).defaultPrevented).toBe(false);
    expect(copy).not.toHaveBeenCalled();
  });

  it("is let through once the page is gone", () => {
    guard();
    select("side", "title");
    stop();
    expect(fire("copy", at("side")).defaultPrevented).toBe(false);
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
