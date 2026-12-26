// @vitest-environment happy-dom
import { markdown } from "@codemirror/lang-markdown";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

import { linkSuggestionMarks, setSuggestions, suggestedAt } from "./editorLinkSuggest";
import { buildLinkIndex } from "./linkSuggest";

let view: EditorView;

function open(doc: string) {
  view = new EditorView({
    parent: document.body,
    state: EditorState.create({ doc, extensions: [markdown(), linkSuggestionMarks()] }),
  });
  view.dispatch({
    effects: setSuggestions.of({
      index: buildLinkIndex(["Budget"], [], []),
      own: () => "",
      words: { link: (title) => title, ignore: "no", hint: "" },
      ignore: vi.fn(),
    }),
  });
}

const at = (pos: number) => suggestedAt(view.state, pos).map((hint) => hint.from);

const press = (shift: boolean) =>
  view.contentDOM.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "Enter",
      altKey: true,
      shiftKey: shift,
      bubbles: true,
      cancelable: true,
    }),
  );

afterEach(() => {
  view.destroy();
});

describe("link suggestions in the editor", () => {
  it("underlines the word, not in headings or code", () => {
    open("# Budget\n\n`Budget` and Budget\n\n```\nBudget\n```");
    expect(at(0)).toEqual([]);
    expect(at(10)).toEqual([23]);
    expect(at(view.state.doc.line(6).from)).toEqual([]);
    expect(view.dom.querySelectorAll(".cm-link-hint")).toHaveLength(1);
  });

  it("is silent on the line being typed until the cursor leaves it", () => {
    open("Budge\nother");
    view.dispatch({
      changes: { from: 5, insert: "t" },
      selection: { anchor: 6 },
      userEvent: "input.type",
    });
    expect(at(0)).toEqual([]);
    view.dispatch({ selection: { anchor: 8 } });
    expect(at(0)).toEqual([0]);
  });

  it("links with Alt+Enter and keeps the written words", () => {
    open("the budget now");
    view.dispatch({ selection: { anchor: 6 } });
    press(false);
    expect(view.state.doc.toString()).toBe("the [[budget]] now");
  });

  it("opens its box only when asked, with Alt+Shift+Enter", () => {
    open("the budget now");
    view.dispatch({ selection: { anchor: 6 } });
    expect(document.querySelector(".cm-link-box")).toBeNull();
    press(true);
    expect(document.querySelectorAll(".cm-link-box button")).toHaveLength(2);
    expect(view.state.doc.toString()).toBe("the budget now");
  });
});
