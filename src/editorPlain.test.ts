// @vitest-environment happy-dom
import { undo } from "@codemirror/commands";
import { language, syntaxTree } from "@codemirror/language";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";

import { createNoteEditor, type NoteEditor } from "./editor";

const KB = 1024;
const fill = (unit: string, size: number) =>
  unit.repeat(Math.ceil(size / unit.length)).slice(0, size);
const LOAD = fill("[a](", 256 * KB);
const NOTE = "# Title\n\nSome **bold** words.\n";

let editor: NoteEditor | null = null;
let host: HTMLElement | null = null;

afterEach(() => {
  editor?.destroy();
  host?.remove();
  editor = null;
});

function open(text: string) {
  const parent = document.createElement("div");
  document.body.append(parent);
  host = parent;
  editor = createNoteEditor(parent, {
    text,
    label: "Note",
    placeholder: "",
    taskLabel: "Done",
    onChange: () => undefined,
    onFocus: () => undefined,
  });
  const dom = parent.querySelector<HTMLElement>(".cm-editor");
  const view = dom === null ? null : EditorView.findFromDOM(dom);
  if (view === null) throw new Error("no view");
  return { editor, view, parent };
}

const plain = (view: EditorView, parent: HTMLElement) => {
  const off = view.state.facet(language) === null;
  expect(parent.querySelector(".cm-plain-notice") !== null).toBe(off);
  return off;
};

describe("a paragraph the parser cannot take", () => {
  it.each(["[](", "[a](", "![|1](", "1. "])(
    "opens 256 KiB of %s without the Markdown language, quickly",
    (unit) => {
      const start = performance.now();
      const { view, parent } = open(fill(unit, 256 * KB));
      expect(plain(view, parent)).toBe(true);
      expect(syntaxTree(view.state).length).toBe(0);
      // Generous: with the parser on, this takes many seconds.
      expect(performance.now() - start).toBeLessThan(4000);
    },
    30_000,
  );

  it("leaves a normal note formatted", () => {
    const { view, parent } = open(fill("- [ ] a task\n", 32 * KB));
    expect(plain(view, parent)).toBe(false);
    expect(syntaxTree(view.state).length).toBeGreaterThan(0);
  });

  it("switches with a paste and back with its undo", () => {
    const { view, parent } = open(NOTE);
    view.dispatch({ changes: { from: view.state.doc.length, insert: LOAD }, userEvent: "input" });
    expect(plain(view, parent)).toBe(true);
    undo(view);
    expect(plain(view, parent)).toBe(false);
  });

  it("switches while typing, and back only well below the limit", () => {
    const { view, parent } = open("[".repeat(2000));
    expect(plain(view, parent)).toBe(false);
    view.dispatch({ changes: { from: 2000, insert: "[" }, userEvent: "input.type" });
    expect(plain(view, parent)).toBe(true);
    view.dispatch({ changes: { from: 0, to: 2 }, userEvent: "delete" });
    expect(plain(view, parent)).toBe(true);
    view.dispatch({ changes: { from: 0, to: 500 }, userEvent: "delete" });
    expect(plain(view, parent)).toBe(false);
  });

  it("switches with a note that is loaded or changed elsewhere", () => {
    const { editor, view, parent } = open(NOTE);
    editor.load(LOAD);
    expect(plain(view, parent)).toBe(true);
    editor.load(NOTE);
    expect(plain(view, parent)).toBe(false);
    editor.update(LOAD);
    expect(plain(view, parent)).toBe(true);
    editor.update(NOTE);
    expect(plain(view, parent)).toBe(false);
  });

  it.each(["[](", "[a](", "![|1](", "1. "])("takes a paste of %s without parsing it", (unit) => {
    const { view, parent } = open(NOTE);
    const start = performance.now();
    view.dispatch({ changes: { from: view.state.doc.length, insert: fill(unit, 256 * KB) } });
    view.dispatch({ changes: { from: view.state.doc.length, insert: "x" }, userEvent: "input" });
    view.dispatch({ changes: { from: NOTE.length, to: view.state.doc.length } });
    expect(plain(view, parent)).toBe(false);
    expect(performance.now() - start).toBeLessThan(4000);
  });

  it("switches when a proposal of the AI is kept", () => {
    const { editor, view, parent } = open(NOTE);
    editor.chatBegin(() => undefined);
    editor.chatShow(fill("[a](", 16 * KB), true);
    expect(editor.chatKeep()).toBe(true);
    expect(plain(view, parent)).toBe(true);
  });
});
