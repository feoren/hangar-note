// @vitest-environment happy-dom
import { undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

import { parseImageTextAnswer } from "./api";
import type { ImageTextAnswer } from "./api";
import { createNoteEditor, type NoteEditor } from "./editor";
import { createImageCache } from "./noteImages";

const LINK = `![](assets/${"a".repeat(64)}.png)`;
const words = { image: "Image", unavailable: "Missing", size: "Size", sizeHint: "Drag" };

let editor: NoteEditor | null = null;

async function settle() {
  await new Promise((resolve) => setTimeout(resolve, 10));
}

async function open(
  answer: ImageTextAnswer,
  offered = true,
  readOnly = false,
  doc = `${LINK}\nafter`,
  copies = true,
) {
  const parent = document.createElement("div");
  document.body.append(parent);
  const read = vi.fn(() => Promise.resolve(answer));
  const copy = vi.fn(() => Promise.resolve(copies));
  const notify = vi.fn();
  const scope = createImageCache().scope("", {
    read: () => Promise.resolve({ mime: "image/png", data: "AAAA" }),
    add: () => Promise.resolve(""),
  });
  editor = createNoteEditor(parent, {
    text: doc,
    label: "Note",
    placeholder: "Write",
    taskLabel: "Task",
    readOnly,
    onChange: () => undefined,
    onFocus: () => undefined,
    images: {
      scope: () => scope,
      words,
      onFailed: () => undefined,
      onDropped: () => undefined,
      onShrunk: () => undefined,
      text: {
        bind: () => ({
          words: { copy: "Copy text", insert: "Insert text" },
          offered: Promise.resolve(offered),
          read,
          copy,
          notify,
        }),
      },
    },
  });
  await settle();
  const content = parent.querySelector<HTMLElement>(".cm-content");
  const view = content === null ? null : EditorView.findFromDOM(content);
  if (!view) throw new Error("editor missing");
  // happy-dom decodes nothing: the load is what draws the buttons.
  parent.querySelector("img")?.dispatchEvent(new Event("load"));
  await settle();
  const button = (kind: string) =>
    parent.querySelector<HTMLButtonElement>(`[data-image-text="${kind}"]`);
  return { view, button, read, copy, notify };
}

afterEach(() => {
  editor?.destroy();
  editor = null;
  document.body.replaceChildren();
});

describe("the text in an image (ADR 0051)", () => {
  it("is copied without changing the note", async () => {
    const { view, button, copy, notify } = await open({ status: "text", text: "Total 42" });
    button("copy")?.click();
    await settle();
    expect(copy).toHaveBeenCalledWith("Total 42");
    expect(notify).toHaveBeenCalledWith("imageText.copied");
    expect(view.state.doc.toString()).toBe(`${LINK}\nafter`);
  });

  it("is put below the image's line as one undo step", async () => {
    const { view, button } = await open({ status: "text", text: "Total 42" });
    button("insert")?.click();
    await settle();
    expect(view.state.doc.toString()).toBe(`${LINK}\nTotal 42\nafter`);
    undo(view);
    expect(view.state.doc.toString()).toBe(`${LINK}\nafter`);
  });

  it("says why there is none and leaves a locked note alone", async () => {
    const { button, copy, notify } = await open({ status: "noLanguage" }, true, true);
    expect(button("insert")).toBeNull();
    button("copy")?.click();
    await settle();
    expect(notify).toHaveBeenCalledWith("imageText.noLanguage");
    expect(copy).not.toHaveBeenCalled();
  });

  it("is not offered where nothing can be recognized", async () => {
    const { button, read } = await open({ status: "none" }, false);
    expect(button("copy")).toBeNull();
    expect(read).not.toHaveBeenCalled();
  });

  it("is put after the table that holds the image, not into it", async () => {
    const table = `| a | b |\n| --- | --- |\n| ${LINK} | x |\n| y | z |`;
    const { view, button } = await open(
      { status: "text", text: "Total 42" },
      true,
      false,
      `${table}\n\nafter`,
    );
    button("insert")?.click();
    await settle();
    expect(view.state.doc.toString()).toBe(`${table}\n\nTotal 42\n\nafter`);
  });

  it("goes in as plain text, never as Markdown", async () => {
    const found = "# Head\n- [ ] buy\n1. one\n**b** <i> a_b _c_ [[x]] `q` &amp; #tag > 2";
    const { view, button } = await open({ status: "text", text: found });
    button("insert")?.click();
    await settle();
    expect(view.state.doc.toString().split("\n").slice(1, -1)).toEqual([
      "\\# Head",
      "\\- \\[ \\] buy",
      "1\\. one",
      "\\*\\*b\\*\\* \\<i> a_b \\_c\\_ \\[\\[x\\]\\] \\`q\\` \\&amp; #tag > 2",
    ]);
  });

  it("says when the text was not copied", async () => {
    const { button, notify } = await open(
      { status: "text", text: "Total 42" },
      true,
      false,
      LINK,
      false,
    );
    button("copy")?.click();
    await settle();
    expect(notify).toHaveBeenCalledWith("imageText.copyFailed");
  });

  it("reads the backend's answers field by field", () => {
    expect(parseImageTextAnswer({ status: "text", text: "a" })).toEqual({
      status: "text",
      text: "a",
    });
    expect(parseImageTextAnswer({ status: "text" })).toEqual({ status: "failed" });
    expect(parseImageTextAnswer(null)).toEqual({ status: "failed" });
  });
});
