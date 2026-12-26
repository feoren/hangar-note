// @vitest-environment happy-dom
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ENDED_BEFORE } from "./compositionTesting";
import { createNoteEditor, type EditorOptions, type NoteEditor } from "./editor";
import { inNote, takeFindKey } from "./findKeys";
import { translate, type MessageKey } from "./i18n";

let editor: NoteEditor | null = null;

beforeEach(() => {
  document.documentElement.lang = "en";
});

afterEach(() => {
  editor?.destroy();
  editor = null;
  document.body.replaceChildren();
  vi.useRealTimers();
});

const text = (key: MessageKey) => translate("en", key);

function open(note: string, options: Partial<EditorOptions> = {}) {
  const parent = document.createElement("div");
  parent.className = "note";
  document.body.append(parent);
  const onChange = vi.fn();
  const made = createNoteEditor(parent, {
    text: note,
    label: "Note",
    placeholder: "",
    taskLabel: "Task",
    onChange,
    onFocus: () => undefined,
    ...options,
  });
  editor = made;
  const content = parent.querySelector<HTMLElement>(".cm-content");
  const view = content === null ? null : EditorView.findFromDOM(content);
  if (view === null) throw new Error("no view");
  const bar = () => parent.querySelector<HTMLElement>(".cm-find");
  const input = (key: MessageKey) => {
    const found = parent.querySelector<HTMLInputElement>(
      `.cm-find input[aria-label="${text(key)}"]`,
    );
    if (found === null) throw new Error(`no field ${key}`);
    return found;
  };
  const button = (key: MessageKey) => {
    const found = parent.querySelector<HTMLButtonElement>(
      `.cm-find button[aria-label="${text(key)}"]`,
    );
    if (found === null) throw new Error(`no button ${key}`);
    return found;
  };
  const type = (key: MessageKey, value: string) => {
    const field = input(key);
    field.focus();
    field.value = value;
    field.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const press = (target: HTMLElement, key: string, more: KeyboardEventInit = {}) => {
    const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...more });
    target.dispatchEvent(event);
    return event;
  };
  return {
    editor: made,
    parent,
    view,
    onChange,
    bar,
    query: () => input("notes.searchShort"),
    insert: () => input("find.with"),
    button,
    search: (value: string) => {
      type("notes.searchShort", value);
    },
    replaceWith: (value: string) => {
      type("find.with", value);
    },
    press,
    count: () => parent.querySelector(".cm-find-count")?.textContent,
    marked: () => [...parent.querySelectorAll(".cm-find-place")].map((each) => each.textContent),
    current: () =>
      [...parent.querySelectorAll(".cm-find-current")].map((each) => each.textContent).join(""),
    head: () => view.state.selection.main.head,
    doc: () => view.state.doc.toString(),
    cursor: (at: number, to = at) => {
      // happy-dom answers a selection set in the focused text with a change of its own.
      view.contentDOM.blur();
      view.dispatch({ selection: { anchor: at, head: to } });
    },
  };
}

const NOTE = "Milk and bread\nmilk again\nno more MILK";

describe("searching in the note", () => {
  it("opens with the field focused and counts while typing", () => {
    const it = open(NOTE);
    it.cursor(0);
    it.editor.find("find");
    expect(document.activeElement).toBe(it.query());
    expect(it.count()).toBe("");
    it.search("milk");
    expect(it.count()).toBe("1 of 3");
    expect(it.marked()).toEqual(["Milk", "milk", "MILK"]);
    expect(it.current()).toBe("Milk");
    // No selection: the bar over a selection and the question of an AI chat stay out of it.
    expect(it.view.state.selection.main.empty).toBe(true);
    expect(it.head()).toBe(4);
    expect(it.onChange).not.toHaveBeenCalled();
  });

  it("starts from the cursor and stays at its place while the word grows", () => {
    const it = open(NOTE);
    it.cursor(10);
    it.editor.find("find");
    it.search("m");
    expect(it.count()).toBe("2 of 4");
    it.search("mi");
    it.search("milk");
    expect(it.count()).toBe("2 of 3");
    expect(it.head()).toBe(19);
  });

  it("goes on with Enter and F3, back with Shift, around the ends", () => {
    const it = open(NOTE);
    it.cursor(0);
    it.editor.find("find");
    it.search("milk");
    it.press(it.query(), "Enter");
    expect(it.count()).toBe("2 of 3");
    it.editor.find("next");
    it.editor.find("next");
    expect(it.count()).toBe("1 of 3");
    it.press(it.query(), "Enter", { shiftKey: true });
    expect(it.count()).toBe("3 of 3");
    it.editor.find("previous");
    expect(it.count()).toBe("2 of 3");
    expect(document.activeElement).toBe(it.query());
  });

  it("leaves Enter alone that ends a composition", () => {
    const it = open(NOTE);
    it.editor.find("find");
    it.search("milk");
    const before = it.count();
    it.press(it.query(), "Enter", { isComposing: true });
    expect(it.count()).toBe(before);
  });

  it("closes with Escape, the cursor at the place", () => {
    const it = open(NOTE);
    it.cursor(0);
    it.editor.find("find");
    it.search("again");
    const event = it.press(it.query(), "Escape");
    expect(event.defaultPrevented).toBe(true);
    expect(it.bar()).toBeNull();
    expect(it.marked()).toEqual([]);
    expect(it.head()).toBe(25);
    expect(it.view.hasFocus).toBe(true);
    expect(it.editor.closeFind()).toBe(false);
  });

  it("takes over a short selection, and stands at it", () => {
    const it = open(NOTE);
    it.cursor(15, 19);
    it.editor.find("find");
    expect(it.query().value).toBe("milk");
    expect(it.count()).toBe("2 of 3");
    it.editor.closeFind();
    it.cursor(0, 20);
    it.editor.find("find");
    // Over two lines it is none; the last words are still there.
    expect(it.query().value).toBe("milk");
  });

  it("goes on with the last words after it was closed", () => {
    const it = open(NOTE);
    it.cursor(0);
    it.editor.find("next");
    // Nothing searched yet: the field opens.
    expect(document.activeElement).toBe(it.query());
    it.search("milk");
    it.editor.closeFind();
    it.view.contentDOM.blur();
    it.editor.find("next");
    expect(it.count()).toBe("2 of 3");
    // The bar shows where one is, the focus stays where it was.
    expect(document.activeElement).toBe(document.body);
  });

  it("counts from the cursor again once it moved", () => {
    const it = open(NOTE);
    it.cursor(0);
    it.editor.find("find");
    it.search("milk");
    it.cursor(30);
    expect(it.count()).toBe("3 of 3");
    it.editor.find("next");
    expect(it.count()).toBe("3 of 3");
    expect(it.head()).toBe(NOTE.length);
  });

  it("says that there is none, and has nothing to press then", () => {
    vi.useFakeTimers();
    const it = open(NOTE);
    it.editor.find("replace");
    it.search("butter");
    expect(it.count()).toBe("No matches");
    vi.runAllTimers();
    expect(it.bar()?.querySelector('[role="status"]')?.textContent).toBe("No matches");
    for (const key of ["find.next", "find.previous", "find.replace", "find.replaceAll"] as const) {
      expect(it.button(key).disabled).toBe(true);
    }
  });

  it("keeps to case and whole words with its switches", () => {
    const it = open("Tag tag Tage");
    it.cursor(0);
    it.editor.find("replace");
    it.search("tag");
    expect(it.count()).toBe("1 of 3");
    it.button("find.wholeWord").click();
    expect(it.count()).toBe("1 of 2");
    expect(it.button("find.wholeWord").getAttribute("aria-pressed")).toBe("true");
    it.button("find.matchCase").click();
    expect(it.count()).toBe("1 of 1");
    expect(it.head()).toBe(7);
  });

  it("follows the text as it changes", () => {
    const it = open(NOTE);
    it.cursor(0);
    it.editor.find("find");
    it.search("milk");
    it.editor.update(`milk\n${NOTE}`);
    expect(it.count()).toBe("2 of 4");
    expect(it.current()).toBe("Milk");
  });

  it("stays open with its words and the focus while its note changes outside", () => {
    const it = open(NOTE);
    it.cursor(0);
    it.editor.find("replace");
    it.search("milk");
    it.replaceWith("tea");
    it.button("find.matchCase").click();
    for (const field of [it.query(), it.insert()]) {
      field.focus();
      it.editor.update(`${it.doc()}\nmilk from outside`);
      expect(document.activeElement).toBe(field);
      expect([it.query().value, it.insert().value]).toEqual(["milk", "tea"]);
      expect(it.button("find.matchCase").getAttribute("aria-pressed")).toBe("true");
    }
    expect(it.count()).toMatch(/ of 3$/);
    expect(it.doc()).toBe(`${NOTE}\nmilk from outside\nmilk from outside`);
    expect(it.onChange).not.toHaveBeenCalled();
  });

  it("closes with its note, and the focus does not go into the next one", () => {
    const it = open(NOTE);
    it.editor.find("find");
    it.search("milk");
    it.editor.load("Another note");
    expect(it.bar()).toBeNull();
    expect(it.view.hasFocus).toBe(false);
    expect(it.doc()).toBe("Another note");
  });

  it("keeps an Escape that ends a composition to its field", () => {
    const it = open(NOTE);
    it.editor.find("find");
    const outside = vi.fn();
    it.parent.addEventListener("keydown", outside);
    it.press(it.query(), "Escape", { isComposing: true });
    // WebKit tells the end of the composition before the key that ended it.
    it.press(it.query(), "Escape", ENDED_BEFORE);
    expect(it.bar()).not.toBeNull();
    expect(outside).not.toHaveBeenCalled();
  });

  it("does not format while its field has the focus", () => {
    const it = open(NOTE);
    it.cursor(0, 4);
    it.editor.find("find");
    it.editor.format("bold");
    expect(it.doc()).toBe(NOTE);
  });
});

describe("hidden characters", () => {
  it("shows them where the search stands", () => {
    const it = open("Some **bold** words\n- [ ] a task\n- a bullet\n\nend");
    const line = (index: number) => it.parent.querySelectorAll(".cm-line")[index]?.textContent;
    expect(line(0)).toBe("Some bold words");
    it.editor.find("find");
    it.search("**");
    expect(line(0)).toBe("Some **bold** words");
    expect(it.current()).toBe("**");
    it.search("- [ ]");
    expect(line(0)).toBe("Some bold words");
    expect(line(1)).toBe("- [ ] a task");
    it.search("- a b");
    expect(line(1)).not.toContain("[ ]");
    expect(line(2)).toBe("- a bullet");
  });

  it("shows them in a note that is read only, too", () => {
    const it = open("Some **bold** words", { readOnly: true });
    it.editor.find("find");
    it.search("**bold");
    expect(it.parent.querySelector(".cm-line")?.textContent).toBe("Some **bold** words");
  });
});

describe("replacing", () => {
  it("replaces one by one and goes on", () => {
    const it = open(NOTE);
    it.cursor(0);
    it.editor.find("replace");
    it.search("milk");
    it.replaceWith("oat milk");
    it.press(it.insert(), "Enter");
    expect(it.doc()).toBe("oat milk and bread\nmilk again\nno more MILK");
    // The next one, not the word just written.
    expect(it.count()).toBe("2 of 3");
    expect(document.activeElement).toBe(it.insert());
    it.button("find.replace").click();
    expect(it.doc()).toBe("oat milk and bread\noat milk again\nno more MILK");
    it.press(it.insert(), "z", { ctrlKey: true });
    it.press(it.insert(), "z", { ctrlKey: true });
    expect(it.doc()).toBe(NOTE);
    // Nothing of its own left to take back: the key is the field's.
    expect(it.press(it.insert(), "z", { ctrlKey: true }).defaultPrevented).toBe(false);
  });

  it("shows a place before it replaces it", () => {
    const it = open(NOTE);
    it.cursor(0);
    it.editor.find("replace");
    it.search("milk");
    it.cursor(20);
    it.button("find.replace").click();
    expect(it.doc()).toBe(NOTE);
    expect(it.count()).toBe("3 of 3");
  });

  it("replaces all as one step, which one undo takes back", () => {
    const it = open(NOTE);
    it.editor.find("replace");
    it.search("milk");
    it.replaceWith("$& tea");
    it.button("find.replaceAll").click();
    expect(it.doc()).toBe("$& tea and bread\n$& tea again\nno more $& tea");
    expect(it.count()).toBe("Replaced: 3");
    expect(it.onChange).toHaveBeenCalledTimes(1);
    it.press(it.insert(), "z", { ctrlKey: true });
    expect(it.doc()).toBe(NOTE);
    expect(it.count()).toMatch(/ of 3$/);
  });

  it("takes back only its own replacement, not a later change of another kind", () => {
    const it = open("milk [ ]\n- [x] milk");
    it.editor.find("replace");
    it.search("milk");
    it.replaceWith("tea");
    it.button("find.replaceAll").click();
    expect(it.count()).toBe("Replaced: 2");
    it.editor.untickAll();
    // Replaced long ago: the bar says what is there now.
    expect(it.count()).toBe("No matches");
    expect(it.press(it.insert(), "z", { ctrlKey: true }).defaultPrevented).toBe(false);
    expect(it.doc()).toBe("tea [ ]\n- [ ] tea");
  });

  it("forgets its replacement over a change from outside", () => {
    const it = open(NOTE);
    it.editor.find("replace");
    it.search("milk");
    it.replaceWith("tea");
    it.button("find.replaceAll").click();
    it.editor.update(`milk\n${it.doc()}`);
    expect(it.count()).toBe("1 of 1");
    const doc = it.doc();
    expect(it.press(it.insert(), "z", { ctrlKey: true }).defaultPrevented).toBe(false);
    expect(it.doc()).toBe(doc);
  });

  it("replaces places of different lengths", () => {
    const it = open("\u00fcber u\u0308ber");
    it.editor.find("replace");
    it.search("\u00fcber");
    expect(it.marked()).toEqual(["\u00fcber", "u\u0308ber"]);
    it.replaceWith("x");
    it.button("find.replaceAll").click();
    expect(it.doc()).toBe("x x");
  });

  it("ends with a word that holds the one searched for", () => {
    const it = open("a a a");
    it.editor.find("replace");
    it.search("a");
    it.replaceWith("aa");
    it.button("find.replaceAll").click();
    expect(it.doc()).toBe("aa aa aa");
  });

  it("searches a read only note without offering to replace", () => {
    const it = open(NOTE, { readOnly: true });
    it.editor.find("replace");
    it.search("milk");
    expect(it.count()).toBe("1 of 3");
    expect(it.button("find.replace").hidden).toBe(true);
    expect(it.button("find.replaceAll").hidden).toBe(true);
    it.button("find.replaceAll").click();
    expect(it.doc()).toBe(NOTE);
    it.editor.setReadOnly(false);
    expect(it.button("find.replaceAll").hidden).toBe(false);
  });

  it("does not replace under an open proposal of the AI", () => {
    const it = open(NOTE);
    it.editor.find("replace");
    it.search("milk");
    it.editor.chatBegin(() => undefined, undefined);
    it.button("find.replaceAll").click();
    expect(it.button("find.replaceAll").hidden).toBe(true);
    expect(it.doc()).toBe(NOTE);
  });
});

describe("the bar", () => {
  it("opens and closes its second row", () => {
    const it = open(NOTE);
    it.editor.find("find");
    const more = it.button("find.more");
    expect(more.getAttribute("aria-expanded")).toBe("false");
    more.click();
    expect(more.getAttribute("aria-expanded")).toBe("true");
    it.insert().focus();
    more.click();
    expect(document.activeElement).toBe(it.query());
  });

  it("has a name for every control and is a search for screen readers", () => {
    const it = open(NOTE);
    it.editor.find("replace");
    expect(it.bar()?.getAttribute("role")).toBe("search");
    for (const each of it.bar()?.querySelectorAll("button, input") ?? []) {
      expect(each.getAttribute("aria-label")).toBeTruthy();
    }
  });
});

describe("where the keys count", () => {
  const key = (target: EventTarget, name = "f") => {
    const event = new KeyboardEvent("keydown", {
      key: name,
      ctrlKey: true,
      bubbles: true,
      cancelable: true,
    });
    Object.defineProperty(event, "target", { value: target });
    return event;
  };

  it("takes them in the note and leaves them elsewhere", () => {
    const it = open(NOTE);
    const list = document.createElement("input");
    document.body.append(list);
    expect(takeFindKey(key(list), it.parent, it.editor)).toBe(false);
    expect(it.bar()).toBeNull();
    expect(takeFindKey(key(it.view.contentDOM, "b"), it.parent, it.editor)).toBe(false);
    const event = key(it.view.contentDOM);
    expect(takeFindKey(event, it.parent, it.editor)).toBe(true);
    expect(event.defaultPrevented).toBe(true);
    expect(it.bar()).not.toBeNull();
  });

  it("counts none for a rolled up note, behind a dialog, or without a note", () => {
    const it = open(NOTE);
    expect(inNote(it.parent, document.body)).toBe(true);
    it.parent.classList.add("rolled");
    expect(inNote(it.parent, document.body)).toBe(false);
    it.parent.classList.remove("rolled");
    const dialog = document.createElement("dialog");
    dialog.setAttribute("open", "");
    document.body.append(dialog);
    expect(inNote(it.parent, document.body)).toBe(false);
    expect(inNote(null, document.body)).toBe(false);
  });
});

describe("a very long note", () => {
  it("draws only what is in sight and keeps up", () => {
    const long = "A line with milk and bread in it.\n".repeat(31_000);
    const it = open(long);
    it.editor.find("find");
    const start = performance.now();
    it.search("milk");
    it.editor.find("next");
    const took = performance.now() - start;
    expect(it.count()).toMatch(/ of 31000$/);
    expect(it.marked().length).toBeLessThan(2000);
    // Generous, as the suite runs under load; alone it takes a few milliseconds.
    expect(took).toBeLessThan(2000);
  });
});
