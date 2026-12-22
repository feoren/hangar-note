// @vitest-environment happy-dom
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { ensureSyntaxTree } from "@codemirror/language";
import { EditorSelection, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createNoteEditor, type EditorOptions } from "./editor";
import { inCode, quietMarks, touchedLines, type QuietOptions, type Span } from "./editorMarks";

const IMAGE = `assets/${"a".repeat(64)}.png`;
const ALL: QuietOptions = { links: true, image: "Image" };

function stateOf(text: string, selection = EditorSelection.single(0)): EditorState {
  const state = EditorState.create({
    doc: text,
    selection,
    extensions: [
      markdown({ base: markdownLanguage }),
      EditorState.allowMultipleSelections.of(true),
    ],
  });
  ensureSyntaxTree(state, text.length, 5000);
  return state;
}

/** `text` as it is drawn: hidden marks gone, bullets as dots, images as `<name>`. */
function drawn(text: string, shown: readonly Span[] = [], options = ALL): string {
  const state = stateOf(text);
  let out = "";
  let at = 0;
  for (const mark of quietMarks(state, [{ from: 0, to: text.length }], shown, options)) {
    if (mark.kind === "code") continue;
    out += text.slice(at, mark.from);
    if (mark.kind === "bullet") out += "\u2022";
    if (mark.kind === "image") out += `<${mark.text}>`;
    at = mark.to;
  }
  return out + text.slice(at);
}

describe("quietMarks", () => {
  it.each([
    ["# Title", "Title"],
    ["###   Title ##", "Title"],
    ["some **bold** and *slanted* or __bold__ _too_", "some bold and slanted or bold too"],
    ["***both*** and ~~gone~~", "both and gone"],
    ["run `pnpm test` or ``a ` b``", "run pnpm test or a ` b"],
    ["see [[Plan]] here", "see Plan here"],
    ["## A **bold** [[Plan]]", "A bold Plan"],
  ])("hides the marks of %j", (text, expected) => {
    expect(drawn(text)).toBe(expected);
  });

  it.each([
    "2 * 3 * 4 and snake_case_name",
    "\\*not slanted\\*",
    "> quoted",
    "1. first",
    "[site](https://example.org)",
    "Title\n===",
    "#",
    "## ",
    "#hashtag",
    "text **open",
  ])("leaves %j as it is", (text) => {
    expect(drawn(text)).toBe(text);
  });

  it("draws a bullet as a dot, whatever its character, and leaves tasks to their box", () => {
    expect(drawn("- a\n* b\n  + c")).toBe("\u2022 a\n\u2022 b\n  \u2022 c");
    expect(drawn("- [ ] a\n- [x] b")).toBe("- [ ] a\n- [x] b");
    // Not a list yet, or a line of its own.
    expect(drawn("-")).toBe("-");
    expect(drawn("a\n\n---")).toBe("a\n\n---");
  });

  it("draws the dot in the line being edited too", () => {
    expect(drawn("- **a**", [{ from: 0, to: 7 }])).toBe("\u2022 **a**");
  });

  it("keeps every character of a code block", () => {
    const block = "```md\n# T\n- **a** [[b]] `c`\n```";
    expect(drawn(block)).toBe(block);
    const indented = "text\n\n    **a** [[b]]";
    expect(drawn(indented)).toBe(indented);
  });

  it("shows a link's title letter by letter", () => {
    expect(drawn("[[a *b* `c]]")).toBe("a *b* `c");
    expect(drawn("`[[a]]`")).toBe("[[a]]");
  });

  it("keeps the brackets where notes have no links", () => {
    expect(drawn("[[Plan]] **b**", [], { links: false, image: null })).toBe("[[Plan]] b");
  });

  it("folds the address of a note's image into its name", () => {
    expect(drawn(`![](${IMAGE})`)).toBe("<Image>");
    expect(drawn(`a ![A *cat*](${IMAGE}) b`)).toBe("a <A *cat*> b");
  });

  it("leaves other addresses, and all of them where images are not shown", () => {
    const foreign = "![x](https://example.org/a.png)";
    expect(drawn(foreign)).toBe(foreign);
    const own = `![](${IMAGE})`;
    expect(drawn(own, [], { links: true, image: null })).toBe(own);
    expect(drawn(own, [{ from: 0, to: 3 }])).toBe(own);
  });

  it("shows the marks of the lines being edited only", () => {
    const text = "**a**\n**b**\n**c**";
    expect(drawn(text, [{ from: 6, to: 11 }])).toBe("a\n**b**\nc");
  });

  it("reports a mark once when two visible stretches meet in it", () => {
    const state = stateOf("a **b** c");
    const marks = quietMarks(
      state,
      [
        { from: 0, to: 4 },
        { from: 4, to: 9 },
      ],
      [],
      ALL,
    );
    expect(marks.map(({ from, to }) => [from, to])).toEqual([
      [2, 4],
      [5, 7],
    ]);
  });
});

describe("touchedLines", () => {
  it("covers the whole lines of every range", () => {
    const text = "one\ntwo\nthree\nfour";
    const selection = EditorSelection.create([
      EditorSelection.range(6, 1),
      EditorSelection.cursor(16),
    ]);
    expect(touchedLines(stateOf(text, selection))).toEqual([
      { from: 0, to: 7 },
      { from: 14, to: 18 },
    ]);
  });
});

describe("inCode", () => {
  it("tells code from text", () => {
    const state = stateOf("a `b` c\n\n```\nd\n```");
    expect([0, 3, 6, 13].map((pos) => inCode(state, pos))).toEqual([false, true, false, true]);
  });
});

describe("the marks in the editor", () => {
  let parent: HTMLElement;
  // happy-dom reports a selection change while it is being made, a browser afterwards; the editor
  // refuses the former. None of these tests selects through the page.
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

  function open(text: string, more: Partial<EditorOptions> = {}) {
    const editor = createNoteEditor(parent, {
      text,
      label: "Note",
      placeholder: "Write",
      taskLabel: "Task",
      onChange: () => undefined,
      onFocus: () => undefined,
      ...more,
    });
    const content = parent.querySelector(".cm-content");
    if (!(content instanceof HTMLElement)) throw new Error("no editor");
    const view = EditorView.findFromDOM(content);
    if (view === null) throw new Error("no view");
    const lines = () => Array.from(content.querySelectorAll(".cm-line"), (l) => l.textContent);
    return { editor, content, view, lines };
  }

  const TEXT = "**a**\n**b**";

  it("hides every mark without the focus and never changes the text", () => {
    const { editor, view, lines } = open(TEXT);
    expect(lines()).toEqual(["a", "b"]);
    expect(view.state.doc.toString()).toBe(TEXT);
    editor.destroy();
  });

  it("shows the marks of the cursor's line while it has the focus", () => {
    const { editor, view, content, lines } = open(TEXT);
    content.focus();
    vi.advanceTimersByTime(500);
    expect(lines()).toEqual(["a", "**b**"]);
    view.dispatch({ selection: EditorSelection.cursor(1) });
    expect(lines()).toEqual(["**a**", "b"]);
    view.dispatch({ selection: EditorSelection.single(1, 8) });
    expect(lines()).toEqual(["**a**", "**b**"]);
    content.blur();
    vi.advanceTimersByTime(500);
    expect(lines()).toEqual(["a", "b"]);
    editor.destroy();
  });

  it("hides them all while read only, also with the focus", () => {
    const { editor, content, lines } = open(TEXT);
    content.focus();
    vi.advanceTimersByTime(500);
    editor.setReadOnly(true);
    expect(lines()).toEqual(["a", "b"]);
    editor.setReadOnly(false);
    expect(lines()).toEqual(["a", "**b**"]);
    editor.destroy();
  });

  it("moves nothing under a pressed mouse button, and shows the marks a moment later", () => {
    const { editor, view, content, lines } = open(TEXT);
    content.focus();
    vi.advanceTimersByTime(500);
    content.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 2 }));
    view.dispatch({ selection: EditorSelection.cursor(3) });
    vi.advanceTimersByTime(2000);
    expect(lines()).toEqual(["a", "**b**"]);
    document.dispatchEvent(new MouseEvent("mouseup", { bubbles: true, button: 2 }));
    vi.advanceTimersByTime(200);
    expect(lines()).toEqual(["a", "**b**"]);
    vi.advanceTimersByTime(100);
    expect(lines()).toEqual(["**a**", "b"]);
    editor.destroy();
  });

  it("does not keep typing waiting after a click", () => {
    const { editor, view, content, lines } = open(TEXT);
    content.focus();
    vi.advanceTimersByTime(500);
    content.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 2 }));
    view.dispatch({ selection: EditorSelection.cursor(5) });
    document.dispatchEvent(new MouseEvent("mouseup", { bubbles: true, button: 2 }));
    view.dispatch({ changes: { from: 5, insert: "!" }, userEvent: "input.type" });
    expect(lines()).toEqual(["**a**!", "b"]);
    editor.destroy();
  });

  it("lets nothing run on once the editor is gone or holds another note", () => {
    const { editor, content, lines } = open(TEXT);
    content.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 2 }));
    editor.load("*c*");
    document.dispatchEvent(new MouseEvent("mouseup", { bubbles: true, button: 2 }));
    expect(lines()).toEqual(["c"]);
    editor.destroy();
    expect(() => vi.advanceTimersByTime(1000)).not.toThrow();
  });
});
