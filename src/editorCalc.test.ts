// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { createNoteEditor, type NoteEditor } from "./editor";
import { editorCalc } from "./editorCalc";

const calc = { hint: (result: string) => `= ${result}`, decimal: () => "," as const };

let editor: NoteEditor | null = null;

afterEach(() => {
  editor?.destroy();
  editor = null;
  document.body.replaceChildren();
});

function open(text: string, readOnly = false) {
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
    calc,
  });
  const content = host.querySelector<HTMLElement>(".cm-content");
  if (content === null) throw new Error("no editor");
  const tab = () => {
    content.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Tab", bubbles: true, cancelable: true }),
    );
  };
  const shown = () => [...host.querySelectorAll(".cm-calc")].map((each) => each.textContent);
  return { host, onChange, tab, shown };
}

describe("calculations in the editor", () => {
  it("shows the result without changing the text", () => {
    const { shown, onChange } = open("3 * 49,90 =\nplain");
    expect(shown()).toEqual([" 149,70"]);
    expect(onChange).not.toHaveBeenCalled();
  });

  it("takes the result with Tab behind the =", () => {
    const { tab, shown, onChange } = open("3 * 4 =");
    tab();
    expect(onChange).toHaveBeenLastCalledWith("3 * 4 = 12");
    expect(shown()).toEqual([]);
  });

  it("takes the result with a click, without a second space", () => {
    const { host, onChange } = open("3 * 4 = \nnext");
    host.querySelector<HTMLElement>(".cm-calc")?.click();
    expect(onChange).toHaveBeenLastCalledWith("3 * 4 = 12\nnext");
  });

  it("leaves Tab to list indenting where the cursor is not behind a calculation", () => {
    const { tab, onChange } = open("1+1 =\n- item");
    tab();
    expect(onChange).toHaveBeenLastCalledWith("1+1 =\n  - item");
  });

  it("shows nothing in code, in links or while read only", () => {
    expect(open("```\n1+1 =\n```").shown()).toEqual([]);
    editor?.destroy();
    expect(open("```\n1+1 =").shown()).toEqual([]);
    editor?.destroy();
    expect(open("1+1 =", true).shown()).toEqual([]);
  });
});

describe("editorCalc", () => {
  it("builds the number format once per language, not once per line", () => {
    const format = vi.spyOn(Intl, "NumberFormat");
    const words = editorCalc((key) => key);
    document.documentElement.lang = "de";
    expect([words.decimal(), words.decimal(), words.decimal()]).toEqual([",", ",", ","]);
    document.documentElement.lang = "en";
    expect([words.decimal(), words.decimal()]).toEqual([".", "."]);
    expect(format).toHaveBeenCalledTimes(2);
    format.mockRestore();
    document.documentElement.lang = "";
  });
});
