// @vitest-environment happy-dom
import { currentCompletions } from "@codemirror/autocomplete";
import { undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

const listSnippets = vi.hoisted(() => vi.fn());
vi.mock("./api", async (actual) => ({ ...(await actual<typeof import("./api")>()), listSnippets }));

import { createNoteEditor, type NoteEditor } from "./editor";

const SNIPPETS = {
  snippets: [{ id: "1", key: "hi", text: "Hello {{cursor}}|\nBye" }],
  newer: false,
};

let editor: NoteEditor | null = null;
let host: HTMLElement;

function open(text: string): EditorView {
  listSnippets.mockResolvedValue(SNIPPETS);
  host = document.body.appendChild(document.createElement("div"));
  editor = createNoteEditor(host, {
    text,
    label: "Note",
    placeholder: "",
    taskLabel: "Task",
    onChange: () => undefined,
    onFocus: () => undefined,
  });
  const view = EditorView.findFromDOM(host.querySelector<HTMLElement>(".cm-editor") ?? host);
  if (view === null) throw new Error("no editor");
  return view;
}

function type(view: EditorView, text: string): void {
  for (const char of text) {
    const at = view.state.selection.main.head;
    view.dispatch({
      changes: { from: at, insert: char },
      selection: { anchor: at + 1 },
      userEvent: "input.type",
    });
  }
}

const offered = (view: EditorView) => currentCompletions(view.state).map((each) => each.label);

async function settled(): Promise<void> {
  await new Promise((done) => setTimeout(done, 200));
}

function press(view: EditorView, key: string): void {
  view.contentDOM.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
}

afterEach(() => {
  editor?.destroy();
  editor = null;
  host.remove();
  listSnippets.mockReset();
});

describe("snippets while typing", () => {
  it("are offered after `;` and written only when taken, as one step of undo", async () => {
    const view = open("");
    type(view, ";h");
    await settled();
    expect(offered(view)).toEqual([";hi"]);
    expect(view.state.doc.toString()).toBe(";h");
    press(view, "Tab");
    expect(view.state.doc.toString()).toBe("Hello |\nBye");
    expect(view.state.selection.main.head).toBe(6);
    undo(view);
    expect(view.state.doc.toString()).toBe(";h");
  });

  it("are taken with Enter and left alone with Escape", async () => {
    const view = open("");
    type(view, ";hi");
    await settled();
    press(view, "Escape");
    expect(offered(view)).toEqual([]);
    expect(view.state.doc.toString()).toBe(";hi");
    type(view, " ;h");
    await settled();
    press(view, "Enter");
    expect(view.state.doc.toString()).toBe(";hi Hello |\nBye");
  });

  it("leave a lone `;` alone: Enter makes a new line", async () => {
    for (const before of ["- premier point ", "", "x\u00a0", "x\u202f", "x\t"]) {
      const view = open(before);
      view.dispatch({ selection: { anchor: view.state.doc.length } });
      type(view, ";");
      await settled();
      expect(offered(view), before).toEqual([]);
      press(view, "Enter");
      expect(view.state.doc.toString(), before).not.toContain("Hello");
      expect(view.state.doc.lines, before).toBe(2);
      editor?.destroy();
      editor = null;
      host.remove();
    }
  });

  it("are read anew at the first letter of a key", async () => {
    const view = open("");
    type(view, ";h");
    await settled();
    press(view, "Escape");
    listSnippets.mockResolvedValue({ snippets: [{ id: "2", key: "new", text: "x" }] });
    type(view, " ;n");
    await settled();
    expect(offered(view)).toEqual([";new"]);
  });

  it("are read anew when several letters of a key come at once", async () => {
    const view = open("");
    type(view, ";h");
    await settled();
    press(view, "Escape");
    listSnippets.mockResolvedValue({ snippets: [{ id: "2", key: "new", text: "x" }] });
    view.dispatch({ changes: { from: 0, to: 2 }, userEvent: "delete.backward" });
    type(view, ";");
    await settled();
    view.dispatch({
      changes: { from: 1, insert: "ne" },
      selection: { anchor: 3 },
      userEvent: "input.type",
    });
    await settled();
    expect(offered(view)).toEqual([";new"]);
  });

  it("are not offered in code, in a link or in the middle of a word", async () => {
    for (const [before, typed] of [
      ["```\n", ";h"],
      ["a `", ";h"],
      ["[[", ";h"],
      ["word", ";h"],
    ] as const) {
      const view = open(before);
      type(view, typed);
      await settled();
      expect(offered(view), before).toEqual([]);
      editor?.destroy();
      editor = null;
      host.remove();
    }
  });

  it("stay on one line inside a table's cell", async () => {
    const view = open("| a | b |\n| --- | --- |\n| x |  |");
    view.dispatch({ selection: { anchor: view.state.doc.length - 2 } });
    type(view, ";h");
    await settled();
    press(view, "Tab");
    expect(view.state.doc.line(3).text).toContain("Hello \\| Bye");
    expect(view.state.doc.lines).toBe(3);
  });
});
