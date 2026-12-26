// @vitest-environment happy-dom
import {
  acceptCompletion,
  completionStatus,
  currentCompletions,
  moveCompletionSelection,
  startCompletion,
} from "@codemirror/autocomplete";
import { redo, undo } from "@codemirror/commands";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { cursorStats, type CursorStats } from "./cursorStats";
import { localIso } from "./dueDates";
import { createNoteEditor, styleNonce, type EditorOptions } from "./editor";
import { markHiddenChars } from "./hiddenChars";

const options = {
  text: "",
  label: "Note",
  placeholder: "Write",
  taskLabel: "Task",
  onChange: () => undefined,
  onFocus: () => undefined,
};

describe("an update from outside", () => {
  function open(text: string) {
    const parent = document.createElement("div");
    document.body.append(parent);
    const onChange = vi.fn();
    const editor = createNoteEditor(parent, { ...options, text, onChange });
    const content = parent.querySelector(".cm-content");
    if (!(content instanceof HTMLElement)) throw new Error("no editor");
    const view = EditorView.findFromDOM(content);
    if (view === null) throw new Error("no view");
    const changed: { from: number; to: number; insert: string }[] = [];
    const apply = view.update.bind(view);
    vi.spyOn(view, "update").mockImplementation((transactions) => {
      for (const transaction of transactions) {
        transaction.changes.iterChanges((from, to, _a, _b, inserted) => {
          changed.push({ from, to, insert: inserted.toString() });
        });
      }
      apply(transactions);
    });
    const close = () => {
      editor.destroy();
      parent.remove();
    };
    return { editor, view, onChange, changed, close };
  }

  it("keeps the cursor and reports no change to save", () => {
    const { editor, view, onChange, changed, close } = open("eins\nzwei\ndrei");
    view.dispatch({ selection: EditorSelection.cursor(2) });
    editor.update("eins\nzwei\nvier");
    expect(view.state.doc.toString()).toBe("eins\nzwei\nvier");
    expect(view.state.selection.main.head).toBe(2);
    expect(changed).toEqual([{ from: 10, to: 14, insert: "vier" }]);
    expect(onChange).not.toHaveBeenCalled();
    close();
  });

  it("starts the undo history anew, and what is typed afterwards can be undone", () => {
    const { editor, view, close } = open("eins");
    view.dispatch({ changes: { from: 0, insert: "null " }, userEvent: "input.type" });
    editor.update("null eins zwei");
    expect(undo(view)).toBe(false);
    expect(view.state.doc.toString()).toBe("null eins zwei");
    view.dispatch({ changes: { from: 0, insert: "neu " }, userEvent: "input.type" });
    expect(undo(view)).toBe(true);
    expect(view.state.doc.toString()).toBe("null eins zwei");
    close();
  });

  it("never lets an older step tear the text that came from outside", () => {
    const { editor, view, onChange, close } = open("milk a\nmilk b\nmilk c");
    view.dispatch({
      changes: [0, 7, 14].map((from) => ({ from, to: from + 4, insert: "tea" })),
      userEvent: "input.replace.all",
    });
    onChange.mockClear();
    editor.update("Xtea a\ntea b\ntea cY");
    undo(view);
    redo(view);
    expect(view.state.doc.toString()).toBe("Xtea a\ntea b\ntea cY");
    expect(onChange).not.toHaveBeenCalled();
    close();
  });

  it("keeps the undo history when nothing differs", () => {
    const { editor, view, close } = open("eins");
    view.dispatch({ changes: { from: 0, insert: "null " }, userEvent: "input.type" });
    editor.update("null eins");
    expect(undo(view)).toBe(true);
    expect(view.state.doc.toString()).toBe("eins");
    close();
  });

  it("never cuts a surrogate pair apart", () => {
    // Both pairs share their first half; the second two share their last half.
    for (const [before, after] of [
      ["a \u{1F600} b", "a \u{1F601} b"],
      ["a \u{1F200} b", "a \u{1F600} b"],
    ] as const) {
      const { editor, view, changed, close } = open(before);
      editor.update(after);
      expect(view.state.doc.toString()).toBe(after);
      expect(changed).toEqual([{ from: 2, to: 4, insert: after.slice(2, 4) }]);
      close();
    }
  });

  it("takes CRLF line ends as the editor's own, also at the edge of what changed", () => {
    const { editor, view, changed, close } = open("eins\r\nzwei\r\ndrei");
    editor.update("eins\r\nzwei\r\ndrei");
    expect(changed).toEqual([]);
    editor.update("eins\r\nneu\r\nzwei\r\ndrei");
    expect(view.state.doc.toString()).toBe("eins\nneu\nzwei\ndrei");
    expect(changed).toEqual([{ from: 5, to: 5, insert: "neu\n" }]);
    close();
  });
});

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

  it("tells its page about the column of numbers only while there is one", () => {
    const parent = document.createElement("div");
    parent.className = "note-page";
    document.body.append(parent);
    const editor = createNoteEditor(parent, { ...options, text: "eins", lineNumbers: true });
    expect(parent.hasAttribute("data-numbered")).toBe(true);
    // Another note is a new state: the old column goes, the new one stays.
    editor.load("zwei");
    expect(parent.hasAttribute("data-numbered")).toBe(true);
    editor.setLineNumbers(false);
    expect(parent.hasAttribute("data-numbered")).toBe(false);
    editor.setLineNumbers(true);
    editor.destroy();
    expect(parent.hasAttribute("data-numbered")).toBe(false);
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

/** The view behind an editor made in `parent`. */
function viewIn(parent: HTMLElement): EditorView {
  const content = parent.querySelector(".cm-content");
  if (!(content instanceof HTMLElement)) throw new Error("no editor");
  const view = EditorView.findFromDOM(content);
  if (view === null) throw new Error("no view");
  return view;
}

describe("the text Ctrl+K links (ADR 0059)", () => {
  const links: EditorOptions["links"] = {
    exists: () => null,
    follow: () => undefined,
    hint: (title) => title,
    platform: "windows",
  };
  const linksSelection = (
    extra: Partial<EditorOptions>,
    from: number,
    to: number,
    linked = true,
  ) => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const editor = createNoteEditor(parent, {
      ...options,
      text: "eins zwei",
      ...(linked ? { links } : {}),
      ...extra,
    });
    viewIn(parent).dispatch({ selection: EditorSelection.range(from, to) });
    const answer = editor.linksSelection();
    editor.destroy();
    parent.remove();
    return answer;
  };

  it("is selected, can be changed, and stands where notes are linked", () => {
    expect(linksSelection({}, 0, 4)).toBe(true);
    expect(linksSelection({}, 4, 4)).toBe(false);
    expect(linksSelection({ readOnly: true }, 0, 4)).toBe(false);
    expect(linksSelection({}, 0, 4, false)).toBe(false);
  });
});

describe("untick all (ADR 0024)", () => {
  it("unticks every task in one change that one undo takes back, code untouched", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const text = "# Pack\n- [x] tent\n  * [X] pegs\n- [ ] food\n```\n- [x] code\n```";
    const editor = createNoteEditor(parent, { ...options, text });
    const view = viewIn(parent);
    view.dispatch({ selection: EditorSelection.cursor(3) });
    expect(editor.untickAll()).toBe(2);
    expect(view.state.doc.toString()).toBe(
      "# Pack\n- [ ] tent\n  * [ ] pegs\n- [ ] food\n```\n- [x] code\n```",
    );
    // The cursor stays where it was.
    expect(view.state.selection.main.head).toBe(3);
    expect(editor.untickAll()).toBe(0);
    undo(view);
    expect(view.state.doc.toString()).toBe(text);
    editor.destroy();
    parent.remove();
  });

  it("changes nothing while read only", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const editor = createNoteEditor(parent, { ...options, text: "- [x] a", readOnly: true });
    expect(editor.untickAll()).toBe(0);
    expect(viewIn(parent).state.doc.toString()).toBe("- [x] a");
    editor.destroy();
    parent.remove();
  });
});

describe("code blocks (ADR 0024)", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("wrap each fenced block and give it a copy button that copies its content", async () => {
    vi.useFakeTimers();
    const parent = document.createElement("div");
    document.body.append(parent);
    const copied: string[] = [];
    const editor = createNoteEditor(parent, {
      ...options,
      text: "Intro\n```ts\nconst a = 1;\n```\n\n~~~\nplain\n~~~",
      codeCopy: {
        label: "Copy code",
        copied: "Copied",
        copy: (text) => {
          copied.push(text);
          return Promise.resolve(true);
        },
      },
    });
    const buttons = Array.from(parent.querySelectorAll<HTMLButtonElement>(".cm-code-copy"));
    expect(buttons).toHaveLength(2);
    expect(parent.querySelectorAll(".cm-code-block")).toHaveLength(2);
    const [first, second] = buttons;
    if (first === undefined || second === undefined) throw new Error("no buttons");
    expect(first.getAttribute("aria-label")).toBe("Copy code");
    expect(first.contentEditable).toBe("false");
    first.click();
    await vi.advanceTimersByTimeAsync(0);
    expect(copied).toEqual(["const a = 1;"]);
    expect(first.getAttribute("aria-label")).toBe("Copied");
    expect(first.textContent).toBe("Copied");
    await vi.advanceTimersByTimeAsync(1600);
    expect(first.getAttribute("aria-label")).toBe("Copy code");
    expect(first.textContent).toBe("");
    second.click();
    await vi.advanceTimersByTimeAsync(0);
    expect(copied).toEqual(["const a = 1;", "plain"]);
    // Copying never changes the note.
    expect(viewIn(parent).state.doc.toString()).toContain("```ts");
    editor.destroy();
    parent.remove();
  });

  it("ends the frame with the block, not with the line below it", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const editor = createNoteEditor(parent, {
      ...options,
      text: "Intro\n```\nx\n```\nBelow\n```\ny\n```",
    });
    const framed = Array.from(parent.querySelectorAll(".cm-code-block"), (block) =>
      Array.from(block.querySelectorAll(".cm-line"), (line) => line.textContent),
    );
    expect(framed).toEqual([
      ["```", "x", "```"],
      ["```", "y", "```"],
    ]);
    editor.destroy();
    parent.remove();
  });

  it("draws no copy button without the window's copy", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const editor = createNoteEditor(parent, { ...options, text: "```\nx\n```" });
    expect(parent.querySelector(".cm-code-copy")).toBeNull();
    expect(parent.querySelector(".cm-code-block")).not.toBeNull();
    editor.destroy();
    parent.remove();
  });
});

describe("hidden characters (ADR 0024)", () => {
  /**
   * The characters the preview marks in code (hiddenChars.ts), every one of them, astral too,
   * each after a letter, as the editor test below places them: some are judged by their
   * neighbours.
   */
  const previewMarks = (): string[] => {
    let all = "";
    for (let code = 0; code <= 0x10ffff; code += 1) {
      // Surrogates are no characters; "<" would open a tag, which the marking skips.
      if ((code >= 0xd800 && code <= 0xdfff) || code === 0x3c) continue;
      all += `a${String.fromCodePoint(code)}`;
    }
    const marked = markHiddenChars(all, (name) => name);
    return Array.from(marked.matchAll(/<span class="md-hidden-char"[^>]*>([^<]*)<\/span>/gu), (m) =>
      String(m[1]),
    );
  };

  it("shows direction overrides, embeddings, isolates and zero width characters as named dots", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const hidden = ["\u200b", "\u200e", "\u200f", "\u202a", "\u202b", "\u202c", "\u202d", "\u202e"];
    hidden.push("\u2066", "\u2067", "\u2068", "\u2069", "\ufeff");
    const editor = createNoteEditor(parent, {
      ...options,
      text: `rm -rf ./a${hidden.join("x")}\n\`\`\`sh\necho "ok\u202e"\n\`\`\``,
      hiddenChar: (code) => `Hidden character ${code}`,
    });
    const marks = Array.from(parent.querySelectorAll<HTMLElement>(".cm-specialChar"));
    expect(marks.map((mark) => mark.title)).toEqual([
      ...hidden.map(
        (char) =>
          `Hidden character U+${(char.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0")}`,
      ),
      "Hidden character U+202E",
    ]);
    expect(marks[0]?.getAttribute("aria-label")).toBe("Hidden character U+200B");
    expect(marks[0]?.getAttribute("role")).toBe("img");
    // Drawn as a dot: the character itself is not in the page, so it cannot turn text around.
    expect(parent.querySelector(".cm-content")?.textContent).not.toMatch(
      /[\u202a-\u202e\u2066-\u2069]/u,
    );
    // The text itself stays as it is.
    expect(viewIn(parent).state.doc.toString()).toContain("\u202e");
    editor.destroy();
    parent.remove();
  });

  it("draws a tag character as one dot named by its code point", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    // "rm" spelled in tag characters, which most fonts draw as nothing ("ASCII smuggling").
    const editor = createNoteEditor(parent, {
      ...options,
      text: "ls\u{e0072}\u{e006d} \u2060\u3164",
      hiddenChar: (code) => `Hidden character ${code}`,
    });
    const marks = Array.from(parent.querySelectorAll<HTMLElement>(".cm-specialChar"));
    expect(marks.map((mark) => mark.title)).toEqual([
      "Hidden character U+E0072",
      "Hidden character U+E006D",
      "Hidden character U+2060",
      "Hidden character U+3164",
    ]);
    expect(marks.map((mark) => mark.textContent)).toEqual(["\u2022", "\u2022", "\u2022", "\u2022"]);
    // Neither half of a tag character is left in the page.
    expect(parent.querySelector(".cm-content")?.textContent).not.toMatch(/[\ud800-\udfff]/);
    expect(viewIn(parent).state.doc.toString()).toBe("ls\u{e0072}\u{e006d} \u2060\u3164");
    editor.destroy();
    parent.remove();
  });

  it("leaves the joiners and variation selectors of emoji and scripts alone", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const editor = createNoteEditor(parent, {
      ...options,
      text: "\u{1f469}\u200d\u{1f4bb} \u2764\ufe0f \u0645\u06cc\u200c\u062e\u0648\u0627\u0645",
    });
    expect(parent.querySelector(".cm-specialChar")).toBeNull();
    editor.destroy();
    parent.remove();
  });

  it("marks every character the preview marks in code", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    // A carriage return ends a line in the editor (the preview never sees one: markdown-it makes
    // every line end a line break).
    const chars = previewMarks().filter((char) => char !== "\r");
    expect(chars).toContain("\u202e");
    expect(chars).not.toContain("\n");
    expect(chars).not.toContain("\t");
    expect(chars).toContain("\u{e0041}");
    expect(chars).toContain("\u206a");
    expect(chars).toContain("\u{1d173}");
    // Unassigned but default ignorable: drawn as nothing, so marked as well.
    for (const unassigned of [
      "\u2065",
      "\ufff0",
      "\ufff8",
      "\u{e0080}",
      "\u{e01f0}",
      "\u{e0fff}",
    ]) {
      expect(chars).toContain(unassigned);
    }
    // After a letter: a lone selector or joiner stays unmarked, an ideographic selector not.
    expect(chars).toContain("\u{e0100}");
    expect(chars).not.toContain("\ufe0f");
    expect(chars).not.toContain("\u200d");
    // On one line, each after a letter, so no two of them meet.
    const editor = createNoteEditor(parent, {
      ...options,
      text: chars.map((c) => `a${c}`).join(""),
    });
    expect(parent.querySelectorAll(".cm-specialChar")).toHaveLength(chars.length);
    editor.destroy();
    parent.remove();
  });

  const ENGLAND = "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}";
  const SCOTLAND = "\u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}";
  const WALES = "\u{1f3f4}\u{e0067}\u{e0062}\u{e0077}\u{e006c}\u{e0073}\u{e007f}";
  const FAMILY = "\u{1f468}\u200d\u{1f469}\u200d\u{1f467}";

  /** The names of the dots the editor draws for `text`, in order. */
  const editorMarks = (text: string): string[] => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const editor = createNoteEditor(parent, { ...options, text, hiddenChar: (code) => code });
    const marks = Array.from(parent.querySelectorAll<HTMLElement>(".cm-specialChar"), (mark) =>
      mark.getAttribute("aria-label"),
    );
    // The text itself stays as it is: a copy is exact.
    expect(viewIn(parent).state.doc.toString()).toBe(text);
    editor.destroy();
    parent.remove();
    return marks.map((mark) => String(mark));
  };

  /** The names of the marks the preview's code gets for `text` (no "<" in it), in order. */
  const previewNames = (text: string): string[] =>
    Array.from(markHiddenChars(text, (name) => name).matchAll(/aria-label="([^"]*)"/gu), (match) =>
      String(match[1]),
    );

  it("leaves the three tag flags alone and marks every other tag", () => {
    expect(editorMarks(`${ENGLAND} ${SCOTLAND} ${WALES}`)).toEqual([]);
    // A black flag with tags that make no RGI flag: each tag a dot.
    expect(editorMarks("\u{1f3f4}\u{e0072}\u{e006d}\u{e007f}")).toEqual([
      "U+E0072",
      "U+E006D",
      "U+E007F",
    ]);
    expect(editorMarks("a\u{e0041}b")).toEqual(["U+E0041"]);
    // A tag after a whole flag, and a flag with one tag too many inside.
    expect(editorMarks(`${ENGLAND}\u{e0041}`)).toEqual(["U+E0041"]);
    expect(
      editorMarks("\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e0041}\u{e007f}"),
    ).toHaveLength(7);
  });

  it("marks chains of variation selectors and joiners, not a single one", () => {
    // One emoji selector and one ideographic variation stay as they are.
    expect(editorMarks("\u2764\ufe0f \u845b\u{e0100}")).toEqual([]);
    // A second selector after the first one.
    expect(editorMarks("\u2764\ufe0f\ufe0f\ufe0e")).toEqual(["U+FE0F", "U+FE0E"]);
    expect(editorMarks("\u845b\u{e0100}\u{e0101}")).toEqual(["U+E0101"]);
    // An ideographic selector after no ideograph.
    expect(editorMarks("a\u{e0100}")).toEqual(["U+E0100"]);
    // Two or more joiners in a row, each of them; a family emoji has single ones.
    expect(editorMarks("a\u200d\u200c\u200db")).toEqual(["U+200D", "U+200C", "U+200D"]);
    expect(editorMarks(`${FAMILY} a\u200cb`)).toEqual([]);
  });

  it("marks what the preview marks in code, also where neighbours decide", () => {
    const texts = [
      `${ENGLAND}${SCOTLAND}${WALES}`,
      "\u{1f3f4}\u{e0072}\u{e006d}\u{e007f}",
      `x\u{e0041}${ENGLAND}\u{e0041}`,
      "\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
      "\u2764\ufe0f\ufe0f \u845b\u{e0100}\u{e0101} a\u{e0100} \u{e0100}",
      `${FAMILY} \u200d\u200d\u200c a\u200c\u2060\u200d`,
      "\u206a\u206f\u034f\u17b4\u17b5\u180b\u180c\u180d\u180f\u{1bca0}\u{1bca3}\u{1d173}\u{1d17a}",
    ];
    for (const text of texts) expect(editorMarks(text)).toEqual(previewNames(text));
  });

  it("judges a character anew when its neighbour changes", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    createNoteEditor(parent, { ...options, text: "\u845b\u{e0100} \u2764\ufe0f" });
    const view = viewIn(parent);
    const names = () =>
      Array.from(parent.querySelectorAll(".cm-specialChar"), (mark) => mark.getAttribute("title"));
    expect(names()).toEqual([]);
    // A selector typed before the emoji's one: the old one is the second now.
    view.dispatch({ changes: { from: 5, insert: "\ufe0e" } });
    expect(names()).toEqual(["U+FE0F"]);
    // The ideograph gone, its selector follows nothing.
    view.dispatch({ changes: { from: 0, to: 1 } });
    expect(names()).toEqual(["U+E0100", "U+FE0F"]);
    view.destroy();
    parent.remove();
  });
});

describe("due dates (ADR 0036)", () => {
  const due = {
    labels: {
      today: "Heute",
      tomorrow: "Morgen",
      nextMonday: "Nächsten Montag",
      pick: "Datum wählen …",
    },
    pickLabel: "Fälligkeitsdatum",
    title: (iso: string) => `Fällig ${iso}`,
    format: (iso: string) => iso,
  };

  // As for the links: happy-dom announces a selection change in the middle of the editor's update.
  beforeEach(() => {
    vi.spyOn(document, "getSelection").mockReturnValue(null);
  });
  afterEach(() => {
    vi.restoreAllMocks();
  });

  function open(text: string, extra: Partial<Parameters<typeof createNoteEditor>[1]> = {}) {
    const parent = document.createElement("div");
    document.body.append(parent);
    const editor = createNoteEditor(parent, { ...options, text, due, ...extra });
    const content = parent.querySelector(".cm-content");
    if (!(content instanceof HTMLElement)) throw new Error("no editor");
    const view = EditorView.findFromDOM(content);
    if (!view) throw new Error("no view");
    return { parent, editor, view };
  }

  /** Types `text` at the end as a person does, and waits for the suggestions. */
  async function type(view: EditorView, text: string) {
    view.focus();
    const end = view.state.doc.length;
    view.dispatch({
      changes: { from: end, insert: text },
      selection: EditorSelection.cursor(end + text.length),
      userEvent: "input.type",
    });
    startCompletion(view);
    await vi.waitFor(() => {
      if (currentCompletions(view.state).length === 0 && completionStatus(view.state) !== null) {
        throw new Error("pending");
      }
    });
    return currentCompletions(view.state).map((each) => each.label);
  }

  it("marks the date of a task line and leaves the text as typed", () => {
    const { parent, editor } = open("- [ ] Angebot @2026-12-24\n- [x] done @2026-12-25\n");
    const marks = Array.from(parent.querySelectorAll(".cm-due"));
    expect(marks.map((each) => each.textContent)).toEqual(["@2026-12-24", "@2026-12-25"]);
    expect(marks[0]?.getAttribute("title")).toBe("Fällig 2026-12-24");
    expect(parent.querySelector(".cm-content")?.textContent).toContain("@2026-12-24");
    editor.destroy();
    parent.remove();
  });

  it("strikes a ticked task through from its first letter, not from the space before it", () => {
    const { parent } = open("- [x] done\n- [x]  two\n- [ ] open\n- [x] \n");
    const struck = [...parent.querySelectorAll(".cm-task-done")].map((el) => el.textContent);
    expect(struck).toEqual(["done", "two"]);
  });

  it("marks nothing outside task lines, in code or without the option", () => {
    const text =
      "plain @2026-12-24\n- item @2026-12-24\n```\n- [ ] x @2026-12-24\n```\n- [ ] `@2026-12-24`\n";
    const { parent, editor } = open(text);
    expect(parent.querySelector(".cm-due")).toBeNull();
    editor.destroy();
    const off = createNoteEditor(parent, { ...options, text: "- [ ] a @2026-12-24" });
    expect(parent.querySelector(".cm-due")).toBeNull();
    off.destroy();
    parent.remove();
  });

  it("offers today, tomorrow, the next Monday and a picker after @ in a task line", async () => {
    const { parent, editor, view } = open("- [ ] send ");
    expect(await type(view, "@")).toEqual(["Heute", "Morgen", "Nächsten Montag", "Datum wählen …"]);
    editor.destroy();
    parent.remove();
  });

  it("narrows the suggestions to what was typed", async () => {
    const { parent, editor, view } = open("- [ ] send ");
    // "Montag" starts with it as well.
    expect(await type(view, "@mo")).toEqual(["Morgen", "Nächsten Montag"]);
    editor.destroy();
    parent.remove();
    const again = open("- [ ] send ");
    expect(await type(again.view, "@zz")).toEqual([]);
    again.editor.destroy();
    again.parent.remove();
    return;
    editor.destroy();
    parent.remove();
  });

  it("offers nothing for an address, a name with digits, a plain line or code", async () => {
    const cases: [string, string][] = [
      ["- [ ] mail me", "@host"],
      ["- [ ] ask ", "@2026-1"],
      ["plain ", "@"],
      ["- item ", "@"],
      ["```\n- [ ] x ", "@"],
    ];
    for (const [text, typed] of cases) {
      const { parent, editor, view } = open(text);
      expect(await type(view, typed), text + typed).toEqual([]);
      editor.destroy();
      parent.remove();
    }
  });

  it("offers nothing while the note is read only", async () => {
    const { parent, editor, view } = open("- [ ] send ", { readOnly: true });
    expect(await type(view, "@")).toEqual([]);
    editor.destroy();
    parent.remove();
  });

  it("writes the chosen day after the @", async () => {
    const { parent, editor, view } = open("- [ ] send ");
    await type(view, "@");
    const today = localIso(new Date());
    const [first] = currentCompletions(view.state);
    expect(first?.detail).toBe(today);
    await new Promise((resolve) => setTimeout(resolve, 120));
    expect(acceptCompletion(view)).toBe(true);
    expect(view.state.doc.toString()).toBe(`- [ ] send @${today}`);
    expect(parent.querySelector(".cm-due")?.textContent).toBe(`@${today}`);
    editor.destroy();
    parent.remove();
  });

  it("opens the system's date field for a picked day and writes it after the @", async () => {
    const { parent, editor, view } = open("- [ ] send ");
    await type(view, "@");
    await new Promise((resolve) => setTimeout(resolve, 120));
    for (let i = 0; i < 3; i += 1) expect(moveCompletionSelection(true)(view)).toBe(true);
    expect(acceptCompletion(view)).toBe(true);
    const field = parent.querySelector<HTMLInputElement>("input.cm-due-picker");
    expect(field?.type).toBe("date");
    expect(field?.getAttribute("aria-label")).toBe("Fälligkeitsdatum");
    if (field === null) throw new Error("no field");
    field.value = "2027-03-04";
    field.dispatchEvent(new Event("change"));
    expect(view.state.doc.toString()).toBe("- [ ] send @2027-03-04");
    expect(parent.querySelector("input.cm-due-picker")).toBeNull();
    editor.destroy();
    parent.remove();
  });

  it("writes nothing when the date field is left", async () => {
    const { parent, editor, view } = open("- [ ] send ");
    await type(view, "@");
    await new Promise((resolve) => setTimeout(resolve, 120));
    for (let i = 0; i < 3; i += 1) expect(moveCompletionSelection(true)(view)).toBe(true);
    acceptCompletion(view);
    const field = parent.querySelector("input.cm-due-picker");
    field?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(parent.querySelector("input.cm-due-picker")).toBeNull();
    expect(view.state.doc.toString()).toBe("- [ ] send @");
    editor.destroy();
    parent.remove();
  });

  it("offers titles and days from one completion", async () => {
    const { parent, editor, view } = open("- [ ] see ", {
      links: {
        exists: () => true,
        follow: () => undefined,
        suggest: () => ["Plan"],
        hint: (title: string) => title,
        platform: "windows",
      },
    });
    expect(await type(view, "[[")).toEqual(["Plan"]);
    editor.destroy();
    parent.remove();
  });
});

describe("times and repeating tasks (ADR 0046)", () => {
  const due = {
    labels: { today: "Heute", tomorrow: "Morgen", nextMonday: "Montag", pick: "Datum wählen …" },
    pickLabel: "Fälligkeitsdatum",
    title: (iso: string) => `Fällig ${iso}`,
    format: (iso: string) => iso,
    repeat: {
      label: ({ repeat }: { repeat: string }) => `jede:${repeat}`,
      at: (time: string) => `Um ${time}`,
      pickTime: "Uhrzeit wählen …",
      timeLabel: "Uhrzeit",
    },
  };

  beforeEach(() => {
    vi.spyOn(document, "getSelection").mockReturnValue(null);
  });
  afterEach(() => {
    vi.restoreAllMocks();
  });

  function open(text: string) {
    const parent = document.createElement("div");
    document.body.append(parent);
    const editor = createNoteEditor(parent, { ...options, text, due });
    const content = parent.querySelector(".cm-content");
    if (!(content instanceof HTMLElement)) throw new Error("no editor");
    const view = EditorView.findFromDOM(content);
    if (!view) throw new Error("no view");
    const close = () => {
      editor.destroy();
      parent.remove();
    };
    return { parent, editor, view, close };
  }

  async function choose(view: EditorView, text: string, label: string) {
    view.focus();
    const end = view.state.doc.length;
    view.dispatch({
      changes: { from: end, insert: text },
      selection: EditorSelection.cursor(end + text.length),
      userEvent: "input.type",
    });
    startCompletion(view);
    await vi.waitFor(() => {
      expect(currentCompletions(view.state).length).toBeGreaterThan(0);
    });
    const index = currentCompletions(view.state).findIndex((each) => each.label === label);
    expect(index).toBeGreaterThanOrEqual(0);
    await new Promise((resolve) => setTimeout(resolve, 120));
    for (let i = 0; i < index; i += 1) moveCompletionSelection(true)(view);
    expect(acceptCompletion(view)).toBe(true);
  }

  it("offers a time and a repeat in words beside a date", async () => {
    const timed = open("- [ ] call @2027-03-01 ");
    await choose(timed.view, "@", "Um 09:00");
    expect(timed.view.state.doc.toString()).toBe("- [ ] call @2027-03-01 09:00");
    await choose(timed.view, " @", "jede:weekly");
    expect(timed.view.state.doc.toString()).toBe("- [ ] call @2027-03-01 09:00 @weekly");
    timed.close();
  });

  it("writes today with a repeat chosen for a task without a date", async () => {
    const plain = open("- [ ] water ");
    await choose(plain.view, "@", "jede:daily");
    expect(plain.view.state.doc.toString()).toBe(`- [ ] water @${localIso(new Date())} @daily`);
    plain.close();
  });

  it("writes the next turn with a tick and takes both back with one undo", () => {
    const text = "- [ ] a @2020-01-01 @daily\n- [ ] b";
    const { editor, view, close } = open(text);
    const next = editor.toggleTask(0);
    expect(next).not.toBeNull();
    expect(view.state.doc.toString()).toBe(
      `- [ ] a @${String(next)} @daily\n- [x] a @2020-01-01\n- [ ] b`,
    );
    editor.edit("undo");
    expect(view.state.doc.toString()).toBe(text);
    close();
  });

  it("leaves finished turns ticked when every box is unticked", () => {
    const text = "- [ ] a @2030-01-02 @daily\n- [x] a @2030-01-01\n- [x] b";
    const { editor, view, close } = open(text);
    expect(editor.untickAll()).toBe(1);
    expect(view.state.doc.toString()).toBe(
      "- [ ] a @2030-01-02 @daily\n- [x] a @2030-01-01\n- [ ] b",
    );
    close();
  });

  it("shows a repeat word in words outside the line being edited", () => {
    const { parent, view, close } = open("- [ ] a @2030-01-02 @weekly\n");
    const badges = () => Array.from(parent.querySelectorAll(".cm-due"), (b) => b.textContent);
    expect(badges()).toContain("jede:weekly");
    expect(view.state.doc.toString()).toContain("@weekly");
    close();
  });
});

describe("the date and time fields of the suggestions (ADR 0046)", () => {
  beforeEach(() => {
    vi.spyOn(document, "getSelection").mockReturnValue(null);
  });
  afterEach(() => {
    vi.restoreAllMocks();
  });

  const due = {
    labels: { today: "Heute", tomorrow: "Morgen", nextMonday: "Montag", pick: "Datum wählen …" },
    pickLabel: "Fälligkeitsdatum",
    title: (iso: string) => iso,
    format: (iso: string) => iso,
    repeat: {
      label: ({ repeat }: { repeat: string }) => repeat,
      at: (time: string) => `Um ${time}`,
      pickTime: "Uhrzeit wählen …",
      timeLabel: "Uhrzeit",
    },
  };

  /** A note with the field of `label` open after "@", as a browser behaves when it is removed. */
  async function field(text: string, label: string) {
    const parent = document.createElement("div");
    document.body.append(parent);
    const editor = createNoteEditor(parent, { ...options, text, due });
    const content = parent.querySelector(".cm-content");
    if (!(content instanceof HTMLElement)) throw new Error("no editor");
    const view = EditorView.findFromDOM(content);
    if (!view) throw new Error("no view");
    view.focus();
    const end = view.state.doc.length;
    view.dispatch({
      changes: { from: end, insert: "@" },
      selection: EditorSelection.cursor(end + 1),
      userEvent: "input.type",
    });
    startCompletion(view);
    await vi.waitFor(() => {
      expect(currentCompletions(view.state).length).toBeGreaterThan(0);
    });
    const index = currentCompletions(view.state).findIndex((each) => each.label === label);
    await new Promise((resolve) => setTimeout(resolve, 120));
    for (let i = 0; i < index; i += 1) moveCompletionSelection(true)(view);
    acceptCompletion(view);
    const input = parent.querySelector<HTMLInputElement>("input.cm-due-picker");
    if (!input) throw new Error("no field");
    // A browser blurs a focused field once, while it is removed.
    let blurred = false;
    const remove = vi.fn(() => {
      if (!blurred) {
        blurred = true;
        input.dispatchEvent(new Event("blur"));
      }
      HTMLElement.prototype.remove.call(input);
    });
    input.remove = remove;
    const press = (key: string) => {
      input.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
    };
    /** The value the field holds after `key`, announced as a browser does. */
    const typed = (key: string, value: string) => {
      press(key);
      input.value = value;
      input.dispatchEvent(new Event("change"));
    };
    const close = () => {
      editor.destroy();
      parent.remove();
    };
    return { view, input, remove, press, typed, close };
  }

  const TIMED = "- [ ] call @2030-01-02 ";

  it("writes a typed time only with Enter, once, and gives the text the focus back", async () => {
    const { view, typed, press, remove, close } = await field(TIMED, "Uhrzeit wählen …");
    typed("1", "01:00");
    typed("4", "14:00");
    typed("3", "14:03");
    typed("0", "14:30");
    expect(view.state.doc.toString()).toBe(`${TIMED}@`);
    press("Enter");
    expect(view.state.doc.toString()).toBe("- [ ] call @2030-01-02 14:30");
    expect(remove).toHaveBeenCalledTimes(1);
    expect(view.hasFocus).toBe(true);
    close();
  });

  it("writes the time when the field is left", async () => {
    const { view, input, typed, remove, close } = await field(TIMED, "Uhrzeit wählen …");
    typed("9", "09:00");
    input.dispatchEvent(new Event("blur"));
    expect(view.state.doc.toString()).toBe("- [ ] call @2030-01-02 09:00");
    expect(remove).toHaveBeenCalledTimes(1);
    close();
  });

  it("writes nothing after Escape", async () => {
    const { view, typed, press, remove, close } = await field(TIMED, "Uhrzeit wählen …");
    typed("9", "09:00");
    press("Escape");
    expect(view.state.doc.toString()).toBe(`${TIMED}@`);
    expect(remove).toHaveBeenCalledTimes(1);
    expect(view.hasFocus).toBe(true);
    close();
  });

  it("waits for a typed date the same way", async () => {
    const { view, typed, press, close } = await field("- [ ] send ", "Datum wählen …");
    typed("2", "0002-03-04");
    expect(view.state.doc.toString()).toBe("- [ ] send @");
    typed("7", "2027-03-04");
    press("Enter");
    expect(view.state.doc.toString()).toBe("- [ ] send @2027-03-04");
    close();
  });
});
