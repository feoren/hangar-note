// @vitest-environment happy-dom
import { closeCompletion } from "@codemirror/autocomplete";
import { undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createNoteEditor, type NoteEditor } from "./editor";

const words = {
  label: (date: string, time: string | null) => `Tab: ${date} ${time ?? ""}`.trim(),
  hide: "Esc hides",
};

let editor: NoteEditor | null = null;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 11, 25, 10, 0));
  document.documentElement.lang = "de";
});

afterEach(() => {
  vi.useRealTimers();
  editor?.destroy();
  editor = null;
  document.body.replaceChildren();
});

function open(text: string, hint = true, readOnly = false) {
  const onChange = vi.fn<(text: string) => void>();
  const host = document.body.appendChild(document.createElement("div"));
  editor = createNoteEditor(host, {
    text,
    label: "Note",
    placeholder: "",
    taskLabel: "Task",
    onChange,
    onFocus: () => undefined,
    readOnly,
    ...(hint ? { dateHint: words } : {}),
  });
  const dom = host.querySelector<HTMLElement>(".cm-editor");
  const view = dom === null ? null : EditorView.findFromDOM(dom);
  if (view === null) throw new Error("no editor");
  const type = (typed: string) => {
    const from = view.state.selection.main.head;
    view.dispatch({
      changes: { from, insert: typed },
      selection: { anchor: from + typed.length },
      userEvent: "input.type",
    });
  };
  const key = (name: string, shiftKey = false) =>
    view.contentDOM.dispatchEvent(
      new KeyboardEvent("keydown", { key: name, shiftKey, bubbles: true, cancelable: true }),
    );
  const shown = () => host.querySelector(".cm-date-hint")?.textContent ?? null;
  const said = () => host.querySelector('[role="status"]')?.textContent ?? "";
  return { view, type, key, shown, said, text: () => view.state.doc.toString() };
}

describe("the date hint in the editor", () => {
  it("says what Tab makes of a typed line and changes nothing by itself", () => {
    const note = open("");
    note.type("morgen 14 Uhr Zahnarzt");
    expect(note.shown()).toBe("Tab: 2026-12-26 14:00");
    expect(note.said()).toBe("Tab: 2026-12-26 14:00. Esc hides");
    expect(note.text()).toBe("morgen 14 Uhr Zahnarzt");
  });

  it("takes it with Tab as one step of undo", () => {
    const note = open("");
    note.type("morgen 14 Uhr Zahnarzt");
    note.key("Tab");
    expect(note.text()).toBe("- [ ] Zahnarzt @2026-12-26 14:00");
    expect(note.shown()).toBeNull();
    undo(note.view);
    expect(note.text()).toBe("morgen 14 Uhr Zahnarzt");
  });

  it("goes with Escape for that line, and Tab is what it was", () => {
    const note = open("");
    note.type("- Zahnarzt morgen");
    expect(editor?.closeFormatBar()).toBe(true);
    expect(note.shown()).toBeNull();
    note.type(" ");
    expect(note.shown()).toBeNull();
    note.key("Tab");
    expect(note.text()).toBe("  - Zahnarzt morgen ");
  });

  it("goes with the Escape key itself, one step a press (the notes area)", () => {
    const note = open("");
    note.type("Zahnarzt morgen");
    // The completion's short look at the typed word is over (it never opens a list here).
    closeCompletion(note.view);
    // Taken: the paper look's card does not close with the same press.
    expect(note.key("Escape")).toBe(false);
    expect(note.shown()).toBeNull();
    expect(note.key("Escape")).toBe(true);
  });

  it("wraps in a narrow note instead of scrolling sideways", () => {
    const note = open("");
    note.type("Zahnarzt morgen");
    const hint = note.view.dom.querySelector(".cm-date-hint");
    expect(hint).not.toBeNull();
    expect(hint && getComputedStyle(hint).whiteSpace).not.toBe("nowrap");
  });

  it("leaves Tab to indenting on a line that was only visited", () => {
    const note = open("- Zahnarzt morgen");
    expect(note.shown()).toBeNull();
    note.key("Tab");
    expect(note.text()).toBe("  - Zahnarzt morgen");
  });

  it("shows only with the cursor at the end of the typed line", () => {
    const note = open("");
    note.type("Zahnarzt morgen");
    note.view.dispatch({ selection: { anchor: 0 } });
    expect(note.shown()).toBeNull();
    note.view.dispatch({ selection: { anchor: note.text().length } });
    expect(note.shown()).not.toBeNull();
    note.type("\nx");
    note.view.dispatch({ selection: { anchor: 3 } });
    expect(note.shown()).toBeNull();
  });

  it("leaves Tab to tables", () => {
    const note = open("| a | b |\n| --- | --- |\n| ");
    note.type("morgen");
    expect(note.shown()).toBeNull();
    note.key("Tab");
    expect(note.text()).toContain("| morgen |");
    expect(note.text()).not.toContain("@2026");
  });

  it("offers nothing in code, read only, or where no hint is wanted", () => {
    const code = open("```\n");
    code.type("morgen Zahnarzt");
    expect(code.shown()).toBeNull();
    editor?.destroy();
    const locked = open("", true, true);
    locked.type("morgen Zahnarzt");
    expect(locked.shown()).toBeNull();
    editor?.destroy();
    const without = open("", false);
    without.type("morgen Zahnarzt");
    expect(without.shown()).toBeNull();
  });

  it("waits while an input method composes", () => {
    const note = open("");
    vi.spyOn(EditorView.prototype, "composing", "get").mockReturnValue(true);
    note.type("Zahnarzt morgen");
    expect(note.shown()).toBeNull();
    note.key("Tab");
    expect(note.text()).toBe("Zahnarzt morgen");
    vi.restoreAllMocks();
  });
});
