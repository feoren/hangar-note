// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  excerptOf,
  HOVER_DELAY_MS,
  installLinkPreview,
  LEAVE_DELAY_MS,
  type LinkPreviewContent,
  type LinkPreviewSource,
} from "./linkPreview";

const source = (read: LinkPreviewSource["read"]): LinkPreviewSource => ({
  read,
  render: (text) => Promise.resolve(`<p>${text}</p>`),
  words: {
    label: (title) => `Preview: ${title}`,
    missing: "No such note.",
    failed: "Cannot load.",
    empty: "Empty.",
    progress: (done, total) => `${String(done)} of ${String(total)}`,
  },
});

const note = (title: string, text: string): LinkPreviewContent => ({ title, text });

function link(title: string): HTMLElement {
  const element = document.createElement("span");
  element.dataset["noteLink"] = title;
  element.title = "Open";
  element.tabIndex = 0;
  document.body.append(element);
  return element;
}

const over = (element: Element) =>
  element.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
const out = (element: Element, to: Element | null = null) =>
  element.dispatchEvent(new MouseEvent("mouseout", { bubbles: true, relatedTarget: to }));
const key = (element: Element, init: KeyboardEventInit) => {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  element.dispatchEvent(event);
  return event;
};
const popup = () => document.querySelector<HTMLElement>(".link-preview:not([hidden])");

let remove: () => void = () => undefined;

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  remove();
  document.body.replaceChildren();
  vi.useRealTimers();
});

describe("the preview of a link to another note (ADR 0069)", () => {
  it("shows the title, the start of the text and the progress after the pointer rests", async () => {
    const read = vi.fn(() => Promise.resolve(note("Plan", "# Plan\n- [x] a\n- [ ] b")));
    remove = installLinkPreview(source(read));
    const anchor = link("Plan");
    over(anchor);
    await vi.advanceTimersByTimeAsync(HOVER_DELAY_MS - 1);
    expect(read).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(popup()?.querySelector("h2")?.textContent).toBe("Plan");
    expect(popup()?.textContent).toContain("1 of 2");
    expect(popup()?.textContent).not.toContain("# Plan");
    // The link's own tooltip would cover the preview.
    expect(anchor.title).toBe("");
    out(anchor);
    await vi.advanceTimersByTimeAsync(LEAVE_DELAY_MS);
    expect(popup()).toBeNull();
    expect(anchor.title).toBe("Open");
  });

  it("reads nothing while the pointer only passes over links", async () => {
    const read = vi.fn(() => Promise.resolve(note("a", "a")));
    remove = installLinkPreview(source(read));
    for (const title of ["a", "b", "c"]) {
      const anchor = link(title);
      over(anchor);
      await vi.advanceTimersByTimeAsync(50);
      out(anchor);
    }
    await vi.advanceTimersByTimeAsync(2000);
    expect(read).not.toHaveBeenCalled();
  });

  it("never shows a late answer for another link", async () => {
    const waiting = new Map<string, (content: LinkPreviewContent) => void>();
    remove = installLinkPreview(
      source(
        (title) =>
          new Promise((resolve) => {
            waiting.set(title, resolve);
          }),
      ),
    );
    const first = link("first");
    const second = link("second");
    over(first);
    await vi.advanceTimersByTimeAsync(HOVER_DELAY_MS);
    out(first, second);
    over(second);
    await vi.advanceTimersByTimeAsync(HOVER_DELAY_MS);
    waiting.get("second")?.(note("second", "two"));
    await vi.advanceTimersByTimeAsync(0);
    waiting.get("first")?.(note("first", "one"));
    await vi.advanceTimersByTimeAsync(0);
    expect(popup()?.querySelector("h2")?.textContent).toBe("second");
  });

  it("stays while the pointer is inside it", async () => {
    remove = installLinkPreview(source(() => Promise.resolve(note("a", "text"))));
    const anchor = link("a");
    over(anchor);
    await vi.advanceTimersByTimeAsync(HOVER_DELAY_MS);
    const box = popup();
    if (box === null) throw new Error("no preview");
    out(anchor, box);
    over(box);
    await vi.advanceTimersByTimeAsync(LEAVE_DELAY_MS * 2);
    expect(popup()).not.toBeNull();
  });

  it("opens with Alt+Shift+Enter on the link and closes with Escape, which goes no further", async () => {
    remove = installLinkPreview(source(() => Promise.resolve(note("a", "text"))));
    const anchor = link("a");
    anchor.focus();
    key(anchor, { key: "Enter", altKey: true, shiftKey: true });
    await vi.advanceTimersByTimeAsync(0);
    expect(popup()).not.toBeNull();
    const heard = vi.fn();
    document.body.addEventListener("keydown", heard);
    const escape = key(anchor, { key: "Escape" });
    document.body.removeEventListener("keydown", heard);
    expect(popup()).toBeNull();
    expect(escape.defaultPrevented).toBe(true);
    expect(heard).not.toHaveBeenCalled();
  });

  it("finds the link the cursor stands in", async () => {
    remove = installLinkPreview(source(() => Promise.resolve(note("a", "text"))));
    const editor = document.createElement("div");
    editor.className = "cm-editor";
    const content = document.createElement("div");
    content.tabIndex = 0;
    const anchor = document.createElement("span");
    anchor.className = "cm-note-link cm-note-link-editing";
    anchor.dataset["noteLink"] = "a";
    content.append(anchor);
    editor.append(content);
    document.body.append(editor);
    content.focus();
    key(content, { key: "Enter", altKey: true, shiftKey: true });
    await vi.advanceTimersByTimeAsync(0);
    expect(popup()).not.toBeNull();
    // Typing on puts it away.
    key(content, { key: "x" });
    expect(popup()).toBeNull();
  });

  it("says in one sentence that there is no such note, or that it cannot be read", async () => {
    remove = installLinkPreview(
      source((title) =>
        title === "gone" ? Promise.resolve(null) : Promise.reject(new Error("io")),
      ),
    );
    const gone = link("gone");
    over(gone);
    await vi.advanceTimersByTimeAsync(HOVER_DELAY_MS);
    expect(popup()?.textContent).toBe("goneNo such note.");
    const broken = link("broken");
    out(gone, broken);
    over(broken);
    await vi.advanceTimersByTimeAsync(HOVER_DELAY_MS);
    expect(popup()?.textContent).toBe("brokenCannot load.");
  });

  it("shows only the start of a long note, without its title again", () => {
    const lines = Array.from({ length: 40 }, (_, n) => `line ${String(n)}`).join("\n");
    expect(excerptOf("A", `# A\n\n${lines}`).split("\n")).toHaveLength(12);
    expect(excerptOf("A", "A\nbody")).toBe("body");
    expect(excerptOf("A", "x".repeat(5000))).toHaveLength(800);
  });
});
