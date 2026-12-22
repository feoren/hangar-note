// @vitest-environment happy-dom
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { EditorSelection, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createNoteEditor } from "./editor";
import { formatBarWords, placeBar, wantsBar, type Box } from "./editorFormatBar";
import { translate } from "./i18n";

describe("placeBar", () => {
  const bar = { width: 200, height: 36 };
  const window = { width: 800, height: 600 };
  const text: Box = { left: 300, top: 50, right: 800, bottom: 560 };
  const at = (left: number, top: number, right = left + 60, bottom = top + 20): Box => ({
    left,
    top,
    right,
    bottom,
  });

  it("stands centered above the selection", () => {
    expect(placeBar(at(500, 300), bar, text, window)).toEqual({ left: 430, top: 258 });
  });

  it("stays over the text at both sides, where nothing cuts it off or lies above it", () => {
    const sheet = { ...text, right: 700 };
    expect(placeBar(at(300, 300), bar, sheet, window)?.left).toBe(304);
    expect(placeBar(at(690, 300), bar, sheet, window)?.left).toBe(496);
  });

  it("stays inside the window where the text is narrower than the bar or reaches past it", () => {
    const narrow = { ...text, left: 10, right: 150 };
    expect(placeBar(at(10, 300), bar, narrow, window)?.left).toBe(4);
    expect(placeBar(at(780, 300), bar, { ...text, left: 640 }, window)?.left).toBe(596);
    expect(placeBar(at(780, 300), bar, { ...text, right: 900 }, window)?.left).toBe(596);
  });

  it("goes below where there is no room above", () => {
    expect(placeBar(at(500, 10), bar, { ...text, top: 0 }, window)).toEqual({ left: 430, top: 36 });
    // The first line of a small sticky note: over its header there is room.
    const small = { width: 200, height: 160 };
    const spot = placeBar(at(14, 48), { width: 188, height: 34 }, { ...text, top: 40 }, small);
    expect(spot).toEqual({ left: 4, top: 8 });
  });

  it("stands at the top of the text for a selection taller than it", () => {
    expect(placeBar(at(500, -900, 560, 2000), bar, text, window)?.top).toBe(54);
    const all = at(500, Number.NEGATIVE_INFINITY, 560, Number.POSITIVE_INFINITY);
    expect(placeBar(all, bar, text, window)?.top).toBe(54);
  });

  it("goes below a selection that starts out of sight", () => {
    expect(placeBar(at(500, -900, 560, 200), bar, text, window)?.top).toBe(206);
  });

  it("is gone while the selection is out of sight", () => {
    expect(placeBar(at(500, 10), bar, text, window)).toBeNull();
    expect(placeBar(at(500, 570), bar, text, window)).toBeNull();
  });
});

describe("wantsBar", () => {
  const state = (doc: string, from: number, to: number, readOnly = false) =>
    EditorState.create({
      doc,
      selection: EditorSelection.single(from, to),
      extensions: [markdown({ base: markdownLanguage }), EditorState.readOnly.of(readOnly)],
    });

  it("needs selected text that can be formatted", () => {
    expect(wantsBar(state("one two", 0, 3))).toBe(true);
    expect(wantsBar(state("one two", 7, 4))).toBe(true);
    expect(wantsBar(state("one two", 3, 3))).toBe(false);
    expect(wantsBar(state("one two", 3, 4))).toBe(false);
    expect(wantsBar(state("one two", 0, 3, true))).toBe(false);
    expect(wantsBar(state("```\ncode\n```", 4, 8))).toBe(false);
  });
});

describe("the format bar in the editor", () => {
  let parent: HTMLElement;
  // As in editorMarks.test.ts: happy-dom reports the selection while it is being made.
  const quiet = (event: Event) => {
    event.stopImmediatePropagation();
  };

  beforeEach(() => {
    vi.useFakeTimers();
    document.addEventListener("selectionchange", quiet, true);
    parent = document.createElement("div");
    document.body.append(parent);
  });

  afterEach(() => {
    vi.useRealTimers();
    document.removeEventListener("selectionchange", quiet, true);
    parent.remove();
  });

  function open(text: string, links = true) {
    const onShown = vi.fn<(shown: boolean) => void>();
    const editor = createNoteEditor(parent, {
      text,
      label: "Note",
      placeholder: "Write",
      taskLabel: "Task",
      onChange: () => undefined,
      onFocus: () => undefined,
      formatBar: {
        ...formatBarWords((key, vars) => translate("en", key, vars), "windows"),
        onShown,
      },
      ...(links
        ? {
            links: {
              exists: () => null,
              follow: () => undefined,
              hint: (title: string) => title,
              platform: "windows" as const,
            },
          }
        : {}),
    });
    const content = parent.querySelector(".cm-content");
    if (!(content instanceof HTMLElement)) throw new Error("no editor");
    const view = EditorView.findFromDOM(content);
    if (view === null) throw new Error("no view");
    content.focus();
    const button = (format: string) => {
      const found = parent.querySelector(`.cm-format-bar [data-format="${format}"]`);
      if (!(found instanceof HTMLButtonElement)) throw new Error(`no button ${format}`);
      return found;
    };
    const select = (from: number, to: number) => {
      view.dispatch({ selection: EditorSelection.single(from, to) });
      vi.advanceTimersByTime(500);
    };
    return { editor, content, view, button, select, onShown };
  }

  it("comes with a selection and goes with it", () => {
    const { editor, select, onShown } = open("one two");
    vi.advanceTimersByTime(500);
    expect(onShown).not.toHaveBeenCalled();
    select(0, 3);
    expect(onShown.mock.calls).toEqual([[true]]);
    select(2, 2);
    expect(onShown.mock.calls).toEqual([[true], [false]]);
    editor.destroy();
  });

  it("names its buttons with their shortcuts and shows what is set", () => {
    const { editor, button, select } = open("**one** two");
    select(2, 5);
    expect(button("bold").title).toBe("Bold (Ctrl+B)");
    expect(button("link").title).toBe("Link to a note (Ctrl+K)");
    expect(button("bold").getAttribute("aria-label")).toBe("Bold");
    expect(button("bold").getAttribute("aria-pressed")).toBe("true");
    expect(button("italic").getAttribute("aria-pressed")).toBe("false");
    button("bold").click();
    expect(button("bold").getAttribute("aria-pressed")).toBe("false");
    editor.destroy();
  });

  it("keeps the focus and the selection when a button is pressed", () => {
    const { editor, view, content, button, select, onShown } = open("one two");
    select(0, 3);
    const press = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    button("bold").dispatchEvent(press);
    expect(press.defaultPrevented).toBe(true);
    button("bold").click();
    expect(view.state.doc.toString()).toBe("**one** two");
    expect(view.state.sliceDoc(view.state.selection.main.from, view.state.selection.main.to)).toBe(
      "one",
    );
    expect(document.activeElement).toBe(content);
    expect(onShown.mock.calls).toEqual([[true]]);
    editor.destroy();
  });

  it("closes with Escape until the selection changes", () => {
    const { editor, content, select, onShown } = open("one two");
    select(0, 3);
    const escape = () => {
      const event = new KeyboardEvent("keydown", {
        key: "Escape",
        bubbles: true,
        cancelable: true,
      });
      content.dispatchEvent(event);
      return event.defaultPrevented;
    };
    expect(escape()).toBe(true);
    vi.advanceTimersByTime(500);
    expect(onShown.mock.calls).toEqual([[true], [false]]);
    expect(editor.closeFormatBar()).toBe(false);
    select(0, 2);
    expect(onShown.mock.calls).toHaveLength(3);
    expect(editor.closeFormatBar()).toBe(true);
    editor.destroy();
  });

  it("waits while the mouse button is down", () => {
    const { editor, content, view, onShown } = open("one two");
    content.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 2 }));
    view.dispatch({ selection: EditorSelection.single(0, 3) });
    vi.advanceTimersByTime(2000);
    expect(onShown).not.toHaveBeenCalled();
    document.dispatchEvent(new MouseEvent("mouseup", { bubbles: true, button: 2 }));
    vi.advanceTimersByTime(500);
    expect(onShown.mock.calls).toEqual([[true]]);
    editor.destroy();
  });

  it("goes when the note is locked, loses the focus or another one is loaded", () => {
    const { editor, content, select, onShown } = open("one two");
    select(0, 3);
    editor.setReadOnly(true);
    expect(onShown).toHaveBeenLastCalledWith(false);
    editor.setReadOnly(false);
    vi.advanceTimersByTime(500);
    expect(onShown).toHaveBeenLastCalledWith(true);
    content.blur();
    vi.advanceTimersByTime(500);
    expect(onShown).toHaveBeenLastCalledWith(false);
    content.focus();
    vi.advanceTimersByTime(500);
    expect(onShown).toHaveBeenLastCalledWith(true);
    editor.load("three");
    expect(onShown).toHaveBeenLastCalledWith(false);
    expect(parent.querySelectorAll(".cm-format-bar")).toHaveLength(1);
    editor.destroy();
  });

  it("offers no link where notes have none", () => {
    const { editor, view } = open("one", false);
    expect(parent.querySelector('[data-format="link"]')).toBeNull();
    view.dispatch({ selection: EditorSelection.single(0, 3) });
    editor.format("link");
    expect(view.state.doc.toString()).toBe("one");
    editor.destroy();
  });
});
