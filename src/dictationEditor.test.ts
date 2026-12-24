// @vitest-environment happy-dom
import { undo } from "@codemirror/commands";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";

import { createNoteEditor } from "./editor";

function open(text: string, readOnly = false) {
  const parent = document.createElement("div");
  document.body.append(parent);
  const onChange = vi.fn();
  const editor = createNoteEditor(parent, {
    text,
    label: "Note",
    placeholder: "Write",
    taskLabel: "Task",
    readOnly,
    onChange,
    onFocus: () => undefined,
  });
  const content = parent.querySelector<HTMLElement>(".cm-content");
  const view = content === null ? null : EditorView.findFromDOM(content);
  if (view === null) throw new Error("no view");
  return { editor, view, onChange };
}

describe("a dictated text", () => {
  it("replaces the selection with sensible spaces, as one step of undo", () => {
    const { editor, view, onChange } = open("Kaufe alt und geh.");
    view.dispatch({ selection: EditorSelection.range(6, 9) });
    expect(editor.dictate("frisches Brot")).toBe(true);
    expect(view.state.doc.toString()).toBe("Kaufe frisches Brot und geh.");
    expect(view.state.selection.main.head).toBe("Kaufe frisches Brot".length);
    expect(onChange).toHaveBeenLastCalledWith("Kaufe frisches Brot und geh.");
    undo(view);
    expect(view.state.doc.toString()).toBe("Kaufe alt und geh.");
    editor.destroy();
  });

  it("is refused by a note that cannot be written", () => {
    const { editor, view } = open("fest", true);
    expect(editor.dictate("neu")).toBe(false);
    expect(view.state.doc.toString()).toBe("fest");
    editor.destroy();
  });
});
