// @vitest-environment happy-dom
import { undo } from "@codemirror/commands";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { createNoteEditor, type NoteEditor } from "./editor";
import { calloutDecorations, enterCallout } from "./editorCallouts";
import { renderMarkdown } from "./markdownPreview";

let opened: { editor: NoteEditor; parent: HTMLElement }[] = [];

beforeEach(() => {
  document.documentElement.lang = "en";
});

afterEach(() => {
  for (const { editor, parent } of opened) {
    editor.destroy();
    parent.remove();
  }
  opened = [];
});

/** An editor with the cursor at `^`, or at the end. */
function open(marked: string) {
  const parent = document.createElement("div");
  document.body.append(parent);
  const editor = createNoteEditor(parent, {
    text: marked.replace("^", ""),
    label: "Note",
    placeholder: "Write",
    taskLabel: "Task",
    onChange: () => undefined,
    onFocus: () => undefined,
  });
  opened.push({ editor, parent });
  const content = parent.querySelector<HTMLElement>(".cm-content");
  const view = content === null ? null : EditorView.findFromDOM(content);
  if (view === null) throw new Error("no editor");
  const at = marked.indexOf("^");
  view.dispatch({ selection: EditorSelection.cursor(at < 0 ? view.state.doc.length : at) });
  const asMarked = () => {
    const head = view.state.selection.main.head;
    const text = view.state.doc.toString();
    return `${text.slice(0, head)}^${text.slice(head)}`;
  };
  return { editor, view, parent, now: asMarked };
}

describe("a callout in the editor", () => {
  it("carries its kind on every line and reads its mark as a word", () => {
    const { parent } = open("> [!TIP]\n> Water the plants.\n\nAfter^");
    const lines = [...parent.querySelectorAll(".cm-callout-tip")];
    expect(lines).toHaveLength(2);
    expect(lines[0]?.querySelector(".cm-callout-title")?.textContent).toBe("Tip");
    expect(lines[1]?.textContent).toBe("Water the plants.");
  });

  it("leaves a plain quote as it is", () => {
    const { parent } = open("> [!TIP] and more\n\nAfter^");
    expect(parent.querySelector(".cm-callout")).toBeNull();
  });

  it("goes on with Enter and ends with Enter on an empty line, undone like typing", () => {
    const { view, now } = open("> [!TIP]\n> one^");
    expect(enterCallout(view)).toBe(true);
    expect(now()).toBe("> [!TIP]\n> one\n> ^");
    expect(enterCallout(view)).toBe(true);
    expect(now()).toBe("> [!TIP]\n> one\n\n^");
    undo(view);
    expect(view.state.doc.toString()).toContain("> one");
  });

  it("hands Enter on outside a box and in a list inside one", () => {
    expect(enterCallout(open("plain^").view)).toBe(false);
    expect(enterCallout(open("> quote^").view)).toBe(false);
    expect(enterCallout(open("> [!TIP]\n> - item^").view)).toBe(false);
  });

  it("is put around the cursor's line by its command, apart from the text around", () => {
    const { editor, now } = open("Before\nwords^\nAfter");
    editor.format("warning");
    expect(now()).toBe("Before\n\n> [!WARNING]\n> words^\n\nAfter");
    // A box is not put into a box.
    editor.format("tip");
    expect(now()).toBe("Before\n\n> [!WARNING]\n> words^\n\nAfter");
  });
});

describe("a callout in the preview", () => {
  it("is a box with a symbol and a word, without the mark", () => {
    const html = renderMarkdown("> [!IMPORTANT]\n> **Keys** inside.");
    const root = document.createElement("div");
    root.innerHTML = html;
    const box = root.querySelector("blockquote");
    expect(box?.className).toBe("md-callout md-callout-important");
    expect(box?.querySelector(".md-callout-title")?.textContent).toBe("Important");
    expect(box?.querySelector(".md-callout-title svg")).not.toBeNull();
    expect(box?.querySelector("strong")?.textContent).toBe("Keys");
    expect(html).not.toContain("[!");
  });

  it("keeps a box whose text starts a block later, and every plain quote", () => {
    expect(renderMarkdown("> [!TIP]\n>\n> - one")).toContain("md-callout-tip");
    expect(renderMarkdown("> [!TIP]\n>\n> - one")).not.toContain("[!");
    expect(renderMarkdown("> [!TIP] no")).toContain("[!TIP] no");
    expect(renderMarkdown("> > [!TIP]\n> > deep")).toContain("[!TIP]");
    expect(renderMarkdown("- item\n\n  > [!TIP]\n  > x")).toContain("[!TIP]");
  });

  it("keeps the line numbers of tasks in a box, so a tick finds its line", () => {
    expect(renderMarkdown("> [!TIP]\n> - [ ] one")).toContain('data-line="1"');
  });
});

describe("a very long callout", () => {
  it("dresses only the lines in sight", () => {
    const text = `> [!TIP]\n${"> more\n".repeat(300)}`;
    const { view } = open(text);
    const middle = view.state.doc.line(100);
    const seen = calloutDecorations({
      state: view.state,
      visibleRanges: [{ from: middle.from, to: view.state.doc.line(110).to }],
    });
    expect(seen.size).toBe(11);
  });
});
