// @vitest-environment happy-dom
import {
  cursorCharRight,
  cursorDocEnd,
  cursorLineEnd,
  deleteCharBackward,
  deleteCharForward,
  insertNewlineAndIndent,
  redo,
  selectAll,
  undo,
} from "@codemirror/commands";
import { EditorSelection, type ChangeSpec } from "@codemirror/state";
import { EditorView, runScopeHandlers } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

import { createNoteEditor, type NoteEditor } from "./editor";
import { setChatPreview } from "./editorChat";
import { translate, type MessageKey } from "./i18n";
import { headingsIn } from "./editorFold";
import { createOutlineStore, headingsOf } from "./outline";

let opened: { editor: NoteEditor; parent: HTMLElement }[] = [];

afterEach(() => {
  vi.useRealTimers();
  for (const { editor, parent } of opened) {
    editor.destroy();
    parent.remove();
  }
  opened = [];
});

const NOTE = "# Title\nintro\n\n## One\nalpha\nbeta\n\n## Two\ngamma\n\n## Three\ndelta";

function open(text = NOTE, readOnly = false) {
  const parent = document.createElement("div");
  document.body.append(parent);
  const store = createOutlineStore();
  const editor = createNoteEditor(parent, {
    text,
    label: "Note",
    placeholder: "Write",
    taskLabel: "Task",
    onChange: () => undefined,
    onFocus: () => undefined,
    readOnly,
    sections: {
      store,
      words: {
        fold: "Fold",
        hidden: (lines) => `${String(lines)} hidden`,
        open: (lines) => `Open ${String(lines)}`,
        folded: "folded",
        opened: "opened",
      },
    },
  });
  opened.push({ editor, parent });
  const content = parent.querySelector<HTMLElement>(".cm-content");
  const view = content === null ? null : EditorView.findFromDOM(content);
  if (content === null || view === null) throw new Error("no editor");
  const put = (at: number, head = at) => {
    // happy-dom answers a selection set in the focused text with a change of its own.
    view.contentDOM.blur();
    view.dispatch({ selection: EditorSelection.range(at, head), userEvent: "select" });
  };
  /** Folds the section whose heading is `heading`; the cursor goes to the heading's end. */
  const fold = (heading: string) => {
    put(text.indexOf(heading) + heading.length);
    expect(editor.foldSections("toggle")).toBe(true);
  };
  const folded = () => [...parent.querySelectorAll(".cm-folded")].map((mark) => mark.textContent);
  const type = (words: string) => {
    view.dispatch(view.state.replaceSelection(words), { userEvent: "input.type" });
  };
  return {
    editor,
    view,
    content,
    parent,
    store,
    put,
    fold,
    folded,
    type,
    text: () => view.state.doc.toString(),
  };
}

const head = (view: EditorView) => view.state.selection.main.head;

/** The headings as the editor has them are always those of its text. */
const expectHeadings = (view: EditorView, why?: string) => {
  expect(headingsIn(view.state), why).toEqual(headingsOf(view.state.doc.iterLines()));
};

describe("the headings after a change", () => {
  const PARTS = [
    "# Titel",
    ...[1, 2, 3, 4, 5, 6].flatMap((part) => [`## Teil ${String(part)}`, `Mehr ${String(part)}`]),
  ].join("\n");

  it("stay right when words around them change from outside at once", () => {
    const { editor, view, folded } = open(PARTS);
    editor.update(PARTS.replace("Mehr 2", "Neue 2").replace("Mehr 4", "Neue 4"));
    expectHeadings(view);
    editor.foldSections("foldAll");
    editor.foldSections("openAll");
    view.dispatch({ selection: { anchor: PARTS.indexOf("Mehr 3") } });
    editor.foldSections("toggle");
    expect(folded()).toEqual(["1 hidden"]);
    expect(view.state.selection.main.head).toBe(PARTS.indexOf("\nMehr 3"));
  });

  it("stay right when nearly the same text is put in over them", () => {
    const { editor, view, put, folded, content } = open(PARTS);
    const from = PARTS.indexOf("Mehr 1");
    put(from, PARTS.length);
    view.dispatch(view.state.replaceSelection(PARTS.slice(from).replace("Mehr 5", "Mahr 5")), {
      userEvent: "input.paste",
    });
    expectHeadings(view);
    put(PARTS.indexOf("Mehr 3"));
    editor.foldSections("toggle");
    expect(folded()).toEqual(["1 hidden"]);
    expect(content.textContent).toContain("Mehr 1");
    expect(content.textContent).not.toContain("Mehr 3");
  });

  it("stay right when the same text is put in over all of it, or a part is moved", () => {
    const { view, put } = open(PARTS);
    put(0, PARTS.length);
    view.dispatch(view.state.replaceSelection(PARTS), { userEvent: "input.paste" });
    expectHeadings(view);
    const [from, to] = [PARTS.indexOf("## Teil 2"), PARTS.indexOf("## Teil 3")];
    view.dispatch({
      changes: [
        { from, to },
        { from: PARTS.indexOf("## Teil 5"), insert: PARTS.slice(from, to) },
      ],
      userEvent: "move.drop",
    });
    expectHeadings(view);
  });

  // 2,400 changes in a real editor: a busy machine needs more than the default five seconds.
  it("stay right after random changes, and every mark stands behind a heading", () => {
    let seed = 63;
    const below = (limit: number) => {
      seed = (Math.imul(seed, 1_103_515_245) + 12_345) >>> 0;
      return Math.floor((seed / 2 ** 32) * limit);
    };
    const pieces = ["## A", "# B", "x", "", "```", "- y", "  z", "| a | b |", "| - | - |", "> # q"];
    const some = () =>
      Array.from({ length: 1 + below(5) }, () => pieces[below(pieces.length)]).join("\n");
    for (let round = 0; round < 60; round += 1) {
      const { editor, view, parent, store } = open(`# T\n${some()}\n${some()}\n## E\nend`);
      for (let step = 0; step < 40; step += 1) {
        const { doc } = view.state;
        const before = doc.toString();
        if (below(4) === 0) editor.foldSections(below(2) === 0 ? "foldAll" : "openAll");
        const places = Array.from({ length: 2 * (1 + below(3)) }, () => {
          const line = doc.line(1 + below(doc.lines));
          return [line.from, line.to, below(doc.length + 1)][below(3)] ?? 0;
        }).sort((a, b) => a - b);
        const changes: ChangeSpec[] = [];
        for (let at = 0; at < places.length; at += 2) {
          const [from = 0, to = 0] = places.slice(at, at + 2);
          const old = before.slice(from, to);
          // The same text, nearly the same, another one, or nothing.
          const insert = [old, old.replace(/[xyz]/g, "w"), some(), "", `${old}\n`][below(5)] ?? "";
          changes.push({ from, to, insert });
        }
        if (below(3) === 0) {
          editor.update(view.state.changes(changes).apply(doc).toString());
        } else {
          view.dispatch({ changes, ...(below(2) === 0 ? { userEvent: "input.paste" } : {}) });
        }
        const why = JSON.stringify([before, view.state.doc.toString(), changes]);
        expectHeadings(view, why);
        const at = headingsIn(view.state).map(({ from }) => from);
        for (const mark of parent.querySelectorAll(".cm-folded")) {
          const line = view.state.doc.lineAt(view.posAtDOM(mark));
          expect(at, why).toContain(line.from);
        }
      }
      store.attach(null);
      editor.destroy();
      parent.remove();
      opened = [];
    }
  }, 30_000);
});

describe("folding a section", () => {
  it("hides the lines below the heading and keeps the text", () => {
    const { fold, folded, content, text, editor } = open();
    fold("## One");
    expect(folded()).toEqual(["2 hidden"]);
    expect(content.textContent).not.toContain("alpha");
    expect(content.textContent).toContain("gamma");
    expect(text()).toBe(NOTE);
    expect(editor.foldSections("toggle")).toBe(true);
    expect(folded()).toEqual([]);
  });

  it("folds from inside the section, with the cursor at the heading's end", () => {
    const { editor, view, put } = open();
    put(NOTE.indexOf("beta") + 2);
    editor.foldSections("toggle");
    expect(head(view)).toBe(NOTE.indexOf("## One") + 6);
  });

  it("answers to Ctrl+. and to the buttons", () => {
    const { content, parent, put, folded } = open();
    put(NOTE.indexOf("alpha"));
    const press = () => {
      const event = new KeyboardEvent("keydown", {
        key: ".",
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      });
      content.dispatchEvent(event);
      expect(event.defaultPrevented).toBe(true);
    };
    press();
    expect(folded()).toHaveLength(1);
    press();
    expect(folded()).toHaveLength(0);
    const line = [...parent.querySelectorAll(".cm-line")].find((each) =>
      each.textContent.includes("Two"),
    );
    line?.querySelector<HTMLElement>(".cm-fold")?.click();
    const mark = parent.querySelector<HTMLElement>(".cm-folded");
    expect(mark?.getAttribute("aria-label")).toBe("Open 1");
    expect(mark?.getAttribute("aria-expanded")).toBe("false");
    mark?.click();
    expect(folded()).toHaveLength(0);
  });

  it("folds all sections but the title, and opens all", () => {
    const { editor, folded } = open();
    expect(editor.foldSections("openAll")).toBe(false);
    expect(editor.foldSections("foldAll")).toBe(true);
    expect(folded()).toEqual(["2 hidden", "1 hidden", "1 hidden"]);
    expect(editor.foldSections("openAll")).toBe(true);
    expect(folded()).toEqual([]);
  });

  it("has nothing to do without a section or without text in it", () => {
    const { editor, put, parent } = open("intro\n# A\n\n# B\ntext");
    put(0);
    expect(editor.foldSections("toggle")).toBe(false);
    put(8);
    expect(editor.foldSections("toggle")).toBe(false);
    expect(parent.querySelectorAll(".cm-fold")).toHaveLength(1);
  });

  it("works in a note one can only read", () => {
    const { fold, folded } = open(NOTE, true);
    fold("## One");
    expect(folded()).toHaveLength(1);
  });

  it("draws no frame of a hidden code block around the line below", () => {
    const { fold, parent } = open("## A\n```\ncode\n```\n\n## B\ntext");
    expect(parent.querySelector(".cm-code-block")).not.toBeNull();
    fold("## A");
    expect(parent.querySelector(".cm-code-block")).toBeNull();
  });
});

describe("hidden text is never changed unseen", () => {
  it("Backspace below a folded section opens it first", () => {
    const { fold, folded, put, view, text } = open("## A\nalpha\n## B\nbeta");
    fold("## A");
    put(11);
    deleteCharBackward(view);
    expect(text()).toBe("## A\nalpha\n## B\nbeta");
    expect(folded()).toEqual([]);
    deleteCharBackward(view);
    expect(text()).toBe("## A\nalpha## B\nbeta");
  });

  it("Delete at the end of the heading opens it first", () => {
    const { fold, folded, view, text } = open();
    fold("## One");
    deleteCharForward(view);
    expect(text()).toBe(NOTE);
    expect(folded()).toEqual([]);
  });

  it("typing over a selection across it opens it first", () => {
    const { fold, folded, put, type, text } = open();
    fold("## One");
    put(NOTE.indexOf("intro"), NOTE.indexOf("## Two"));
    type("x");
    expect(text()).toBe(NOTE);
    expect(folded()).toEqual([]);
    type("x");
    expect(text()).toBe("# Title\nx## Two\ngamma\n\n## Three\ndelta");
  });

  it("typing at the end of the heading goes on with the heading", () => {
    const { fold, folded, put, type, view, text } = open();
    fold("## One");
    // Where the End key would put it: behind the mark.
    put(NOTE.indexOf("beta") + 4);
    expect(head(view)).toBe(NOTE.indexOf("## One") + 6);
    type("!");
    expect(text()).toBe(NOTE.replace("## One", "## One!"));
    expect(folded()).toHaveLength(1);
  });

  it("Enter at the end of the heading shows where the new line goes", () => {
    const { fold, folded, view, text } = open();
    fold("## One");
    insertNewlineAndIndent(view);
    expect(text()).toBe(NOTE.replace("## One", "## One\n"));
    expect(folded()).toEqual([]);
  });

  it("the arrows step over it", () => {
    const { fold, folded, view, content } = open();
    fold("## One");
    cursorLineEnd(view);
    expect(head(view)).toBe(NOTE.indexOf("## One") + 6);
    const right = new KeyboardEvent("keydown", { key: "ArrowRight" });
    expect(runScopeHandlers(view, right, "editor")).toBe(true);
    expect(head(view)).toBe(NOTE.indexOf("beta") + 5);
    expect(folded()).toHaveLength(1);
    cursorCharRight(view);
    expect(content.textContent).not.toContain("alpha");
  });

  it("the end of the note, folded away, stops at the heading", () => {
    const { fold, view, type, text } = open();
    fold("## Three");
    cursorDocEnd(view);
    type("x");
    expect(text().endsWith("## Threex\ndelta")).toBe(true);
  });

  it("dictating over a selection across it opens it and writes behind the selection", () => {
    const { editor, fold, folded, put, text, view } = open();
    for (const [from, to] of [
      [NOTE.indexOf("intro"), NOTE.indexOf("## Two") + 6],
      [NOTE.indexOf("## One"), NOTE.indexOf("beta") + 4],
    ] as const) {
      fold("## One");
      put(from, to);
      expect(folded()).toHaveLength(1);
      expect(editor.dictate("said")).toBe(true);
      expect(folded()).toEqual([]);
      expect(text()).toBe(`${NOTE.slice(0, to)} said${NOTE.slice(to)}`);
      expect(head(view)).toBe(to + 5);
      expect(view.state.selection.main.empty).toBe(true);
      undo(view);
      expect(text()).toBe(NOTE);
    }
  });

  it("dictated words in front of a heading leave it one", () => {
    const { editor, fold, put, text, view } = open();
    fold("## One");
    const to = NOTE.indexOf("## Two");
    put(NOTE.indexOf("intro"), to);
    editor.dictate("said");
    expect(text()).toBe(`${NOTE.slice(0, to)}said\n${NOTE.slice(to)}`);
    expect(head(view)).toBe(to + 4);
    undo(view);
    expect(text()).toBe(NOTE);
  });

  it("dictating over a selection without hidden text still replaces it", () => {
    const { editor, fold, folded, put, text } = open();
    fold("## One");
    put(NOTE.indexOf("intro"), NOTE.indexOf("intro") + 5);
    editor.dictate("said");
    expect(text()).toBe(NOTE.replace("intro", "said"));
    expect(folded()).toHaveLength(1);
  });

  it("folds up to the next heading below a code block that stands behind the mark of a list", () => {
    const { content, fold, folded } = open("# A\n1. ```sh\n   # no\n   ```\n\n# B\nbelow\n");
    fold("# A");
    expect(folded()).toEqual(["3 hidden"]);
    expect(content.textContent).toContain("below");
  });

  it("changes elsewhere leave it folded", () => {
    const { fold, folded, put, type, text } = open();
    fold("## Two");
    put(NOTE.indexOf("intro"));
    type("An ");
    expect(folded()).toEqual(["1 hidden"]);
    expect(text()).toBe(NOTE.replace("intro", "An intro"));
  });

  it("a heading that becomes text opens its section", () => {
    const { fold, folded, put, view } = open();
    fold("## Two");
    put(NOTE.indexOf("## Two") + 3);
    for (let times = 0; times < 3; times += 1) deleteCharBackward(view);
    expect(folded()).toEqual([]);
  });
});

describe("everything else works on the whole text", () => {
  it("selecting all takes the hidden text along", () => {
    const { fold, view } = open();
    fold("## One");
    selectAll(view);
    const { from, to } = view.state.selection.main;
    expect(view.state.sliceDoc(from, to)).toBe(NOTE);
  });

  it("shows in the mark that a selection takes the hidden lines along", () => {
    const { fold, put, parent } = open();
    fold("## One");
    const selected = () => parent.querySelector(".cm-folded")?.classList.contains("cm-folded-on");
    expect(selected()).toBe(false);
    put(NOTE.indexOf("intro"), NOTE.indexOf("## Two"));
    expect(selected()).toBe(true);
    // Backwards as well, and from the end of the heading on.
    put(NOTE.indexOf("## Two"), NOTE.indexOf("## One") + 6);
    expect(selected()).toBe(true);
    put(NOTE.indexOf("intro"), NOTE.indexOf("## One") + 6);
    expect(selected()).toBe(false);
  });

  it.each([
    ["only in the section, which stays folded", "none", 1],
    ["on both sides of it, which opens it", "see [[Old]]", 0],
  ])("renaming a link changes the hidden ones too: %s", (_where, intro, marks) => {
    const text = `# A\n${intro}\n\n## B\n[[Old]] and [[old]]\n\n## C\nend`;
    const { editor, content, fold, folded, text: now } = open(text);
    fold("## B");
    // The backend renames; the notes area hands the new text in as a change from outside.
    const renamed = text.replace(/\[\[old\]\]/gi, "[[New name]]");
    editor.update(renamed);
    expect(now()).toBe(renamed);
    expect(folded()).toHaveLength(marks);
    editor.foldSections("openAll");
    expect(content.textContent).toContain("[[New name]] and [[New name]]");
  });

  it("keeping a proposal writes into the folded section and shows it", () => {
    const { editor, fold, folded, text, view } = open();
    fold("## One");
    editor.chatBegin(() => undefined, { removed: "Removed", added: "Added" });
    editor.chatShow(NOTE.replace("beta", "better"), true);
    expect(folded()).toEqual([]);
    expect(editor.chatKeep()).toBe(true);
    expect(text()).toBe(NOTE.replace("beta", "better"));
    expect(folded()).toEqual([]);
    undo(view);
    expect(text()).toBe(NOTE);
  });

  it("discarding a proposal leaves the text as it was", () => {
    const { editor, fold, text } = open();
    fold("## One");
    editor.chatBegin(() => undefined, { removed: "Removed", added: "Added" });
    editor.chatShow(NOTE.replace("beta", "better"), true);
    editor.chatEnd();
    expect(text()).toBe(NOTE);
  });

  it("undo and redo open what they change", () => {
    const { fold, folded, put, type, view, text } = open();
    put(NOTE.indexOf("alpha"));
    type("x");
    put(0);
    view.dispatch({ selection: { anchor: text().indexOf("## One") } });
    fold("## One");
    undo(view);
    expect(text()).toBe(NOTE);
    expect(folded()).toEqual([]);
    fold("## One");
    redo(view);
    expect(text()).toContain("xalpha");
    expect(folded()).toEqual([]);
  });

  it("a jump to a hidden line and to a heading opens the section", () => {
    const { editor, fold, folded, view } = open();
    fold("## One");
    editor.revealLine(4);
    expect(folded()).toEqual([]);
    fold("## One");
    editor.revealHeading(3);
    expect(folded()).toEqual([]);
    expect(head(view)).toBe(NOTE.indexOf("## One"));
  });

  it("a change from elsewhere keeps the fold and puts the text in", () => {
    const { editor, fold, folded, text } = open();
    fold("## Two");
    const next = NOTE.replace("intro", "other words");
    editor.update(next);
    expect(text()).toBe(next);
    expect(folded()).toEqual(["1 hidden"]);
  });

  it("another note starts with everything open", () => {
    const { editor, fold, folded } = open();
    fold("## Two");
    editor.load(NOTE);
    expect(folded()).toEqual([]);
  });

  it("an open proposal shows all of the text, and nothing folds meanwhile", () => {
    const { editor, fold, folded, view } = open();
    fold("## One");
    const labels = { removed: "Removed", added: "Added" };
    const next = NOTE.replace("alpha", "new");
    view.dispatch({ effects: setChatPreview.of({ base: NOTE, next, done: true, labels }) });
    expect(folded()).toEqual([]);
    expect(editor.foldSections("foldAll")).toBe(false);
  });

  it("a found place opens its section, and replacing all reaches the hidden ones", () => {
    const { editor, fold, folded, parent, text } = open(`${NOTE}\ngamma`);
    const enter = (name: MessageKey, value: string) => {
      const field = parent.querySelector<HTMLInputElement>(
        `.cm-find input[aria-label="${translate("en", name)}"]`,
      );
      if (field === null) throw new Error("no field");
      field.focus();
      field.value = value;
      field.dispatchEvent(new Event("input", { bubbles: true }));
    };
    fold("## Two");
    editor.find("replace");
    enter("notes.searchShort", "gamma");
    expect(folded()).toEqual([]);
    editor.foldSections("foldAll");
    expect(folded()).toHaveLength(3);
    enter("find.with", "omega");
    parent
      .querySelector<HTMLElement>(
        `.cm-find button[aria-label="${translate("en", "find.replaceAll")}"]`,
      )
      ?.click();
    expect(text()).toBe(`${NOTE}\ngamma`.replaceAll("gamma", "omega"));
  });
});

describe("the outline of the editor", () => {
  it("is there at once and follows after a pause", () => {
    vi.useFakeTimers();
    const { store, put, type, editor } = open();
    const names = () => store.get().entries.map(({ line, text }) => `${String(line)} ${text}`);
    expect(names()).toEqual(["0 Title", "3 One", "7 Two", "10 Three"]);
    put(NOTE.indexOf("## Two") + 6);
    type("fold");
    expect(names()).toContain("7 Two");
    vi.advanceTimersByTime(300);
    expect(names()).toContain("7 Twofold");
    editor.update("no headings");
    vi.advanceTimersByTime(300);
    expect(names()).toEqual([]);
  });

  it("lets go of its editor", () => {
    const { store, editor } = open();
    expect(store.editor()).toBe(editor);
    editor.destroy();
    expect(store.editor()).toBeNull();
  });
});
