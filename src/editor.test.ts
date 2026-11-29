// @vitest-environment happy-dom
import { undo } from "@codemirror/commands";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { cursorStats, type CursorStats } from "./cursorStats";
import { createNoteEditor, styleNonce } from "./editor";

const options = {
  text: "",
  label: "Note",
  placeholder: "Write",
  taskLabel: "Task",
  onChange: () => undefined,
  onFocus: () => undefined,
};

describe("createNoteEditor", () => {
  it("shows a note saved with CRLF line ends instead of an empty editor", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const editor = createNoteEditor(parent, { ...options, text: "Start\r\nzwei" });
    expect(parent.querySelector(".cm-content")?.textContent).toContain("zwei");
    editor.load("# Einkauf\r\n\r\n- [ ] Milch\r\n- [x] Brot");
    expect(parent.querySelector(".cm-content")?.textContent).toContain("Milch");
    expect(parent.querySelector(".cm-content")?.textContent).toContain("Brot");
    editor.destroy();
    parent.remove();
  });

  it("shows line numbers only when asked, hidden from screen readers and outside the text", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const text = ["eins", "zwei"].join("\n");
    const plain = createNoteEditor(parent, { ...options, text });
    expect(parent.querySelector(".cm-lineNumbers")).toBeNull();
    plain.destroy();
    const numbered = createNoteEditor(parent, {
      ...options,
      text,
      lineNumbers: true,
    });
    const gutter = parent.querySelector(".cm-lineNumbers");
    expect(gutter).not.toBeNull();
    expect(gutter?.closest(".cm-gutters")?.getAttribute("aria-hidden")).toBe("true");
    // The numbers live beside the editable text, so they are neither edited nor copied with it.
    expect(parent.querySelector(".cm-content")?.contains(gutter ?? null)).toBe(false);
    expect(parent.querySelector(".cm-content")?.textContent).toBe("einszwei");
    numbered.destroy();
    parent.remove();
  });

  it("turns the line numbers on and off in place, keeping text, selection and history", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const editor = createNoteEditor(parent, { ...options, text: "eins\nzwei" });
    const content = parent.querySelector(".cm-content");
    if (!(content instanceof HTMLElement)) throw new Error("no editor");
    const view = EditorView.findFromDOM(content);
    if (view === null) throw new Error("no view");
    view.dispatch({ changes: { from: 0, insert: "null " } });
    view.dispatch({ selection: EditorSelection.single(2, 7) });
    editor.setLineNumbers(true);
    expect(parent.querySelector(".cm-lineNumbers")).not.toBeNull();
    // The same view: nothing was built anew.
    expect(EditorView.findFromDOM(content)).toBe(view);
    expect(view.state.doc.toString()).toBe("null eins\nzwei");
    expect(view.state.selection.main).toMatchObject({ anchor: 2, head: 7 });
    editor.setLineNumbers(false);
    expect(parent.querySelector(".cm-lineNumbers")).toBeNull();
    // The typed text can still be undone.
    // On the view: focusing, as the menu's undo does, needs a real browser.
    undo(view);
    expect(view.state.doc.toString()).toBe("eins\nzwei");
    // A note loaded later keeps the choice.
    editor.setLineNumbers(true);
    editor.load("drei");
    expect(parent.querySelector(".cm-lineNumbers")).not.toBeNull();
    editor.destroy();
    parent.remove();
  });

  it("reports the cursor, the selection and the length as they change", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const seen: CursorStats[] = [];
    const editor = createNoteEditor(parent, {
      ...options,
      text: "eins\r\nzwei",
      onCursor: (stats) => seen.push(stats),
    });
    // Right away, with the cursor at the end of the loaded text.
    expect(seen.at(-1)).toEqual({ line: 2, column: 5, selected: 0, length: 9 });
    const content = parent.querySelector(".cm-content");
    if (!(content instanceof HTMLElement)) throw new Error("no editor");
    const view = EditorView.findFromDOM(content);
    if (view === null) throw new Error("no view");
    view.dispatch({ selection: EditorSelection.cursor(2) });
    expect(seen.at(-1)).toEqual({ line: 1, column: 3, selected: 0, length: 9 });
    view.dispatch({ selection: EditorSelection.single(1, 7) });
    expect(seen.at(-1)).toEqual(cursorStats(view.state.doc.toString(), 1, 7));
    expect(seen.at(-1)).toMatchObject({ line: 2, column: 3, selected: 6 });
    // Selected backwards (Shift+Up): the same characters, the cursor at the start.
    view.dispatch({ selection: EditorSelection.single(7, 1) });
    expect(seen.at(-1)).toEqual(cursorStats(view.state.doc.toString(), 7, 1));
    expect(seen.at(-1)).toMatchObject({ line: 1, column: 2, selected: 6 });
    const thumbs = String.fromCodePoint(0x1f44d);
    view.dispatch({
      changes: { from: 0, insert: thumbs },
      selection: EditorSelection.cursor(thumbs.length),
    });
    expect(seen.at(-1)).toEqual({ line: 1, column: 2, selected: 0, length: 10 });
    // Another note: its numbers, not the last ones.
    editor.load("neu");
    expect(seen.at(-1)).toEqual({ line: 1, column: 4, selected: 0, length: 3 });
    // One update that changes text and selection together is reported once.
    const before = seen.length;
    view.dispatch({ changes: { from: 3, insert: "!" } });
    expect(seen.length).toBe(before + 1);
    editor.destroy();
    parent.remove();
  });

  it("recounts a long text after typing pauses, with the cursor current at once", () => {
    vi.useFakeTimers();
    try {
      const parent = document.createElement("div");
      document.body.append(parent);
      const onCursor = vi.fn<(stats: CursorStats) => void>();
      const long = "x".repeat(60_000);
      const editor = createNoteEditor(parent, { ...options, text: long, onCursor });
      expect(onCursor).toHaveBeenLastCalledWith({
        line: 1,
        column: 60_001,
        selected: 0,
        length: 60_000,
      });
      const content = parent.querySelector(".cm-content");
      if (!(content instanceof HTMLElement)) throw new Error("no editor");
      const view = EditorView.findFromDOM(content);
      if (view === null) throw new Error("no view");
      view.dispatch({ changes: { from: 60_000, insert: "\nab" }, selection: { anchor: 60_003 } });
      expect(onCursor).toHaveBeenLastCalledWith({
        line: 2,
        column: 3,
        selected: 0,
        length: 60_000,
      });
      vi.advanceTimersByTime(250);
      expect(onCursor).toHaveBeenLastCalledWith({
        line: 2,
        column: 3,
        selected: 0,
        length: 60_003,
      });
      editor.destroy();
      parent.remove();
    } finally {
      vi.useRealTimers();
    }
  });

  it("tells screen readers when the note is read only", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const editor = createNoteEditor(parent, { ...options, text: "Text", readOnly: true });
    const content = () => parent.querySelector(".cm-content");
    expect(content()?.getAttribute("aria-readonly")).toBe("true");
    editor.setReadOnly(false);
    expect(content()?.hasAttribute("aria-readonly")).toBe(false);
    editor.setReadOnly(true);
    expect(content()?.getAttribute("aria-readonly")).toBe("true");
    editor.destroy();
    parent.remove();
  });

  it("gives CodeMirror's style elements the nonce Tauri put into the page", () => {
    const meta = document.createElement("meta");
    meta.name = "hangar-style-nonce";
    meta.content = "__TAURI_STYLE_NONCE__";
    document.head.append(meta);
    // The dev server leaves the placeholder: no nonce, and no policy to satisfy.
    expect(styleNonce()).toBeNull();
    meta.content = "12345678901234567890";
    expect(styleNonce()).toBe("12345678901234567890");
    const parent = document.createElement("div");
    document.body.append(parent);
    const editor = createNoteEditor(parent, options);
    const styles = Array.from(document.querySelectorAll("style"));
    expect(styles.length).toBeGreaterThan(0);
    expect(styles.map((style) => style.getAttribute("nonce"))).toEqual(
      styles.map(() => "12345678901234567890"),
    );
    editor.destroy();
    parent.remove();
    meta.remove();
  });
});

describe("one click on a link (ADR 0016)", () => {
  // happy-dom announces a selection change in the middle of the editor's own update when the
  // editor writes the DOM selection after a press; without a DOM selection it writes none.
  beforeEach(() => {
    vi.spyOn(document, "getSelection").mockReturnValue(null);
  });
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("follows it on every click, the cursor put back where it was", async () => {
    vi.useFakeTimers();
    const parent = document.createElement("div");
    document.body.append(parent);
    const follow = vi.fn<(title: string) => void>();
    const editor = createNoteEditor(parent, {
      ...options,
      text: "see [[Plan]] here",
      links: {
        exists: () => true,
        follow,
        hint: (title) => title,
        platform: "windows",
      },
    });
    const content = parent.querySelector(".cm-content");
    if (!(content instanceof HTMLElement)) throw new Error("no editor");
    const view = EditorView.findFromDOM(content);
    if (!view) throw new Error("no view");
    view.dispatch({ selection: EditorSelection.cursor(0) });
    // Inside "Plan": "see [[" is six characters.
    const at = vi.spyOn(view, "posAtCoords").mockReturnValue(8);
    const clickOnce = async () => {
      const title = parent.querySelector(".cm-note-link");
      if (!(title instanceof HTMLElement)) throw new Error("no link");
      const init = {
        bubbles: true,
        cancelable: true,
        button: 0,
        detail: 1,
        clientX: 5,
        clientY: 5,
      };
      title.dispatchEvent(new MouseEvent("mousedown", init));
      // As the editor does on a press: the cursor lands in the link.
      view.dispatch({ selection: EditorSelection.cursor(8) });
      // The press redrew the link (the cursor stands in it now): release on what is there now.
      parent.querySelector(".cm-note-link")?.dispatchEvent(new MouseEvent("mouseup", init));
      await vi.advanceTimersByTimeAsync(300);
    };
    await clickOnce();
    expect(follow).toHaveBeenCalledTimes(1);
    expect(follow).toHaveBeenLastCalledWith("Plan");
    expect(view.state.selection.main.head).toBe(0);
    expect(parent.querySelector(".cm-note-link-editing")).toBeNull();
    await clickOnce();
    expect(follow).toHaveBeenCalledTimes(2);
    at.mockRestore();
    editor.destroy();
    parent.remove();
    vi.useRealTimers();
  });

  it("leaves a cursor the person moved meanwhile, and follows nothing once the editor is gone", async () => {
    vi.useFakeTimers();
    const parent = document.createElement("div");
    document.body.append(parent);
    const follow = vi.fn<(title: string) => void>();
    const editor = createNoteEditor(parent, {
      ...options,
      text: "see [[Plan]] here",
      links: { exists: () => true, follow, hint: (title) => title, platform: "windows" },
    });
    const content = parent.querySelector(".cm-content");
    if (!(content instanceof HTMLElement)) throw new Error("no editor");
    const view = EditorView.findFromDOM(content);
    if (!view) throw new Error("no view");
    view.dispatch({ selection: EditorSelection.cursor(0) });
    vi.spyOn(view, "posAtCoords").mockReturnValue(8);
    const title = parent.querySelector(".cm-note-link");
    if (!(title instanceof HTMLElement)) throw new Error("no link");
    const init = { bubbles: true, cancelable: true, button: 0, detail: 1, clientX: 5, clientY: 5 };
    title.dispatchEvent(new MouseEvent("mousedown", init));
    view.dispatch({ selection: EditorSelection.cursor(8) });
    // The press redrew the link (the cursor stands in it now): release on what is there now.
    parent.querySelector(".cm-note-link")?.dispatchEvent(new MouseEvent("mouseup", init));
    view.dispatch({ selection: EditorSelection.cursor(15) });
    await vi.advanceTimersByTimeAsync(300);
    expect(view.state.selection.main.head).toBe(15);
    expect(follow).toHaveBeenCalledTimes(1);
    // A click whose editor goes before the double-click pause ends follows nothing.
    parent.querySelector(".cm-note-link")?.dispatchEvent(new MouseEvent("mousedown", init));
    // The press redrew the link (the cursor stands in it now): release on what is there now.
    parent.querySelector(".cm-note-link")?.dispatchEvent(new MouseEvent("mouseup", init));
    editor.destroy();
    await vi.advanceTimersByTimeAsync(300);
    expect(follow).toHaveBeenCalledTimes(1);
    parent.remove();
    vi.useRealTimers();
  });
});
