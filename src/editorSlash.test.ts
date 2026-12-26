// @vitest-environment happy-dom
import {
  acceptCompletion,
  completionStatus,
  currentCompletions,
  moveCompletionSelection,
  startCompletion,
} from "@codemirror/autocomplete";
import { undo } from "@codemirror/commands";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createNoteEditor, type EditorLinks, type EditorOptions, type NoteEditor } from "./editor";
import { loadDictionary } from "./i18n";
import { localDay } from "./templates";

let opened: { editor: NoteEditor; parent: HTMLElement }[] = [];

beforeEach(async () => {
  document.documentElement.lang = "en";
  await loadDictionary("de");
});

afterEach(() => {
  for (const { editor, parent } of opened) {
    editor.destroy();
    parent.remove();
  }
  opened = [];
});

const LINKS: EditorLinks = {
  exists: () => null,
  follow: () => undefined,
  suggest: () => ["Alpha"],
  hint: (title) => title,
  platform: "windows",
};

/** An editor with the cursor at `^`; `type` writes there as a key would. */
function open(marked: string, more: Partial<EditorOptions> = {}, links = true) {
  const parent = document.createElement("div");
  document.body.append(parent);
  const editor = createNoteEditor(parent, {
    text: marked.replace("^", ""),
    label: "Note",
    placeholder: "Write",
    taskLabel: "Task",
    onChange: () => undefined,
    onFocus: () => undefined,
    ...(links ? { links: LINKS } : {}),
    ...more,
  });
  opened.push({ editor, parent });
  const content = parent.querySelector<HTMLElement>(".cm-content");
  const view = content === null ? null : EditorView.findFromDOM(content);
  if (content === null || view === null) throw new Error("no editor");
  const at = marked.indexOf("^");
  view.dispatch({ selection: EditorSelection.cursor(at < 0 ? view.state.doc.length : at) });
  const type = (text: string) => {
    const head = view.state.selection.main.head;
    view.dispatch({
      changes: { from: head, insert: text },
      selection: EditorSelection.cursor(head + text.length),
      userEvent: "input.type",
    });
  };
  /** The entries offered once the sources have answered. */
  const offered = async () => {
    startCompletion(view);
    await vi.waitFor(() => {
      expect(completionStatus(view.state)).not.toBe("pending");
    });
    return currentCompletions(view.state).map((each) => each.label);
  };
  const choose = async (label: string) => {
    const labels = await offered();
    const index = labels.indexOf(label);
    expect(index).toBeGreaterThanOrEqual(0);
    // The list takes no choice in its first moment.
    await new Promise((resolve) => setTimeout(resolve, 100));
    for (let i = 0; i < index; i += 1) moveCompletionSelection(true)(view);
    expect(acceptCompletion(view)).toBe(true);
  };
  const shown = () => {
    const text = view.state.doc.toString();
    const head = view.state.selection.main.head;
    return `${text.slice(0, head)}^${text.slice(head)}`;
  };
  const press = (key: string, keyCode: number) => {
    // CodeMirror reads `keyCode` for its way out with Escape and Tab.
    const event = new KeyboardEvent("keydown", { key, keyCode, bubbles: true, cancelable: true }); // eslint-disable-line @typescript-eslint/no-deprecated
    content.dispatchEvent(event);
    return event.defaultPrevented;
  };
  return { editor, view, type, offered, choose, shown, press };
}

const ALL = [
  "Task",
  "List",
  "Numbered list",
  "Heading",
  "Table",
  "Code block",
  "Quote",
  "Divider",
  "Tip",
  "Important",
  "Warning",
  "Today's date",
  "Time",
  "Link to a note",
];

describe("the menu after a slash", () => {
  it("opens while typing and lists every entry", async () => {
    const { type, view } = open("");
    type("/");
    await vi.waitFor(() => {
      expect(currentCompletions(view.state).map((each) => each.label)).toEqual(ALL);
    });
  });

  it("filters by German and English words, without accents", async () => {
    const german = open("/uber");
    expect(await german.offered()).toEqual(["Heading"]);
    expect(await open("/tabelle").offered()).toEqual(["Table"]);
    expect(await open("/check").offered()).toEqual(["Task"]);
    expect(await open("/li").offered()).toEqual([
      "List",
      "Link to a note",
      "Numbered list",
      "Divider",
    ]);
  });

  it("is gone without a word that fits", async () => {
    expect(await open("/qqq").offered()).toEqual([]);
  });

  it.each([
    "```\n/^\n```",
    "```\n/^",
    "`a /^`",
    "https:/^/",
    "a/^",
    "1 /^",
    "[x](<a /^>)",
    "[[a /^",
  ])("stays closed in %j", async (text) => {
    const { offered } = open(text);
    expect((await offered()).filter((label) => ALL.includes(label))).toEqual([]);
  });

  it("is closed in a note that cannot be written", async () => {
    expect(await open("/", { readOnly: true }).offered()).toEqual([]);
  });

  it("offers no link where there are none", async () => {
    const locked = open("/", { secret: { copy: () => Promise.resolve(true) } }, false);
    expect(await locked.offered()).toEqual(ALL.slice(0, -1));
  });

  it("offers only what fits in a cell of a table", async () => {
    expect(await open("| /^ |\n| --- |").offered()).toEqual([
      "Today's date",
      "Time",
      "Link to a note",
    ]);
  });

  it.each([
    ["/^", "Task", "- [ ] ^"],
    ["milk /^", "Task", "- [ ] milk^"],
    ["/^", "List", "- ^"],
    ["/^", "Numbered list", "1. ^"],
    ["/^", "Heading", "## ^"],
    ["/^", "Quote", "> ^"],
    ["- /^", "Task", "- [ ] ^"],
    ["## /^", "List", "- ^"],
    ["- [ ] /^", "Numbered list", "1. ^"],
    ["/^", "Code block", "```\n^\n```"],
    ["text\n/^\nmore", "Divider", "text\n\n---\n^\nmore"],
    [
      "/^",
      "Table",
      "| ^    |     |     |\n| --- | --- | --- |\n|     |     |     |\n|     |     |     |",
    ],
  ])("writes for %j the entry %s", async (text, label, expected) => {
    const { choose, shown, view } = open(text);
    await choose(label);
    expect(shown()).toBe(expected);
    expect(undo(view)).toBe(true);
    expect(view.state.doc.toString()).toBe(text.replace("^", ""));
  });

  it("writes today's date and the time", async () => {
    const before = new Date();
    const date = open("on /^");
    await date.choose("Today's date");
    expect([before, new Date()].map((each) => `on ${localDay(each)}^`)).toContain(date.shown());
    const time = open("at /^");
    await time.choose("Time");
    expect(time.shown()).toMatch(/^at \d\d:\d\d\^$/);
  });

  it("starts a link and offers the titles", async () => {
    const { choose, shown, view } = open("see /^");
    await choose("Link to a note");
    expect(shown()).toBe("see [[^]]");
    await vi.waitFor(() => {
      expect(currentCompletions(view.state).map((each) => each.label)).toEqual(["Alpha"]);
    });
  });

  it("is taken with Tab", async () => {
    const { offered, press, shown } = open("/");
    await offered();
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(press("Tab", 9)).toBe(true);
    expect(shown()).toBe("- [ ] ^");
  });

  it("closes with Escape and leaves the slash", async () => {
    const { offered, editor, view } = open("/");
    await offered();
    expect(editor.closeFormatBar()).toBe(true);
    expect(completionStatus(view.state)).toBeNull();
    expect(view.state.doc.toString()).toBe("/");
    expect(editor.closeFormatBar()).toBe(false);
  });
});

describe("an entry taken after the note changed from outside", () => {
  const BODY = "important line one\nimportant line two\nbuy milk /";

  it.each([
    ["longer", `alpha and much more above\n\n${BODY}`],
    ["shorter", `a\n\n${BODY}`],
  ])("writes where the slash now stands, the text above %s", async (_, changed) => {
    for (const [label, written] of [
      ["Today's date", /buy milk \d{4}-\d\d-\d\d$/],
      ["Task", /- \[ \] buy milk$/],
    ] as const) {
      const { editor, view, offered } = open(`alpha\n\n${BODY}^`);
      const labels = await offered();
      editor.update(changed);
      await new Promise((resolve) => setTimeout(resolve, 100));
      const index = currentCompletions(view.state).findIndex((each) => each.label === label);
      expect(labels).toContain(label);
      expect(index).toBeGreaterThanOrEqual(0);
      for (let i = 0; i < index; i += 1) moveCompletionSelection(true)(view);
      expect(acceptCompletion(view)).toBe(true);
      const text = view.state.doc.toString();
      expect(text).toMatch(written);
      expect(text.startsWith(changed.slice(0, changed.indexOf("buy")))).toBe(true);
    }
  });

  it.each([
    ["longer", "| much longer than before |\n\ntext above\n\n/"],
    ["shorter", "t\n\n/"],
  ])("puts a table where the slash now stands, the text above %s", async (_, changed) => {
    const { editor, view, offered } = open("text above\n\n/^");
    const index = (await offered()).indexOf("Table");
    editor.update(changed);
    await new Promise((resolve) => setTimeout(resolve, 100));
    for (let i = 0; i < index; i += 1) moveCompletionSelection(true)(view);
    expect(acceptCompletion(view)).toBe(true);
    const text = view.state.doc.toString();
    expect(text.startsWith(changed.slice(0, -1))).toBe(true);
    expect(text.slice(changed.length - 1)).toMatch(/^\| {5}\|/);
  });
});
