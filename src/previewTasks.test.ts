// @vitest-environment happy-dom
import { readFileSync } from "node:fs";
import path from "node:path";

import { afterEach, expect, it } from "vitest";

import { renderMarkdown } from "./markdownPreview";

afterEach(() => {
  document.head.replaceChildren();
  document.body.replaceChildren();
});

// The tasks page uses the same class for its rows, which are laid out side by side. In a note this
// tore a task with a link or bold words into narrow columns.
it("lets the text of a task flow in the preview", () => {
  const style = document.createElement("style");
  style.textContent = readFileSync(path.join(import.meta.dirname, "styles.css"), "utf8");
  document.head.append(style);
  const preview = document.createElement("div");
  preview.className = "note-preview";
  preview.innerHTML = renderMarkdown("- [ ] Read the [plan](https://example.com) **today**");
  document.body.append(preview);

  const task = preview.querySelector(".task-item");
  if (!task) throw new Error("no task in the preview");
  expect(getComputedStyle(task).display).toBe("list-item");
});
