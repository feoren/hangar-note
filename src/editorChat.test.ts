// @vitest-environment happy-dom
// The preview follows the writing only until the person moves what scrolls around it.
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

import { watchScrolling } from "./editorChat";

afterEach(() => {
  document.body.innerHTML = "";
});

describe("watching for the person's own scrolling", () => {
  it("tells of wheel and keys in the editor, not outside it, until it is stopped", () => {
    const parent = document.body.appendChild(document.createElement("div"));
    const outside = document.body.appendChild(document.createElement("textarea"));
    const view = new EditorView({ parent });
    const stop = vi.fn();
    const unwatch = watchScrolling(view, stop);
    outside.dispatchEvent(new Event("keydown", { bubbles: true }));
    expect(stop).not.toHaveBeenCalled();
    view.contentDOM.dispatchEvent(new Event("wheel", { bubbles: true }));
    view.contentDOM.dispatchEvent(new Event("keydown", { bubbles: true }));
    expect(stop).toHaveBeenCalledTimes(2);
    unwatch();
    view.contentDOM.dispatchEvent(new Event("wheel", { bubbles: true }));
    expect(stop).toHaveBeenCalledTimes(2);
    view.destroy();
  });
});
