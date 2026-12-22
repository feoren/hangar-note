// @vitest-environment happy-dom
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, it, vi } from "vitest";

import { createImageCache } from "./noteImages";
import {
  buildSheet,
  IMAGE_WAIT_MS,
  printFileTitle,
  printHeading,
  printNote,
  PRINT_CLASS,
  SHEET_CLASS,
  type PrintWords,
} from "./printNote";

const words: PrintWords = {
  hiddenChar: (code) => `Hidden ${code}`,
  due: (iso) => `Due ${iso}`,
  untitled: "Untitled",
};

/** happy-dom has no print dialog: a stand-in that records what the dialog would see. */
function stubPrint(run: () => void) {
  const print = vi.fn(run);
  Object.defineProperty(window, "print", { value: print, configurable: true, writable: true });
  return print;
}

afterEach(() => {
  document.body.replaceChildren();
  document.documentElement.classList.remove(PRINT_CLASS);
  document.title = "";
});

describe("printHeading", () => {
  it("leaves out a title the first line already says", () => {
    expect(printHeading("Groceries", "# Groceries\n\n- milk")).toBeNull();
    expect(printHeading("Groceries", "groceries\nmilk")).toBeNull();
    expect(printHeading("Plan", "- [ ] **Plan**\n- more")).toBeNull();
  });

  it("puts a chosen title above a text that starts otherwise", () => {
    expect(printHeading("Trip", "- passport\n- tickets")).toBe("Trip");
    expect(printHeading("  Trip  ", "")).toBe("Trip");
  });

  it("has no heading without a title", () => {
    expect(printHeading("   ", "text")).toBeNull();
  });
});

describe("printFileTitle", () => {
  it("names the PDF after the note, else with the fallback", () => {
    expect(printFileTitle(" Trip ", "Untitled")).toBe("Trip");
    expect(printFileTitle("", "Untitled")).toBe("Untitled");
  });
});

describe("buildSheet", () => {
  it("renders the Markdown with its tasks, due dates and the heading", () => {
    const sheet = buildSheet(
      document,
      { title: "Trip", text: "- [x] passport @2026-12-24\n- [ ] tickets\n\n```\ncode\n```" },
      words,
    );
    expect(sheet.classList.contains(SHEET_CLASS)).toBe(true);
    expect(sheet.querySelector(".print-title")?.textContent).toBe("Trip");
    const boxes = sheet.querySelectorAll<HTMLInputElement>("input.md-task");
    expect(boxes).toHaveLength(2);
    expect(boxes[0]?.checked).toBe(true);
    expect(boxes[1]?.checked).toBe(false);
    // Enabled, so the paper does not show them pale.
    expect(boxes[0]?.disabled).toBe(false);
    expect(sheet.querySelector(".md-due")?.textContent).toBe("Due 2026-12-24");
    expect(sheet.querySelector("pre")?.textContent).toContain("code");
    // Paper has no use for the copy button.
    expect(sheet.querySelector(".md-code-copy")).toBeNull();
  });

  it("keeps the title as text, never as markup", () => {
    const sheet = buildSheet(document, { title: "<b>marker</b>", text: "body" }, words);
    expect(sheet.querySelector(".print-title")?.textContent).toBe("<b>marker</b>");
    expect(sheet.querySelector("b")).toBeNull();
  });

  it("writes HTML in the note as text", () => {
    const sheet = buildSheet(document, { title: "T", text: "<i>marker</i>" }, words);
    expect(sheet.querySelector("i")).toBeNull();
    expect(sheet.textContent).toContain("<i>marker</i>");
  });
});

describe("printNote", () => {
  it("shows only the sheet while the dialog is open and cleans up after it", () => {
    document.title = "Hangar Note";
    const seen: { sheet: boolean; root: boolean; title: string }[] = [];
    const print = stubPrint(() => {
      seen.push({
        sheet: document.querySelector(`.${SHEET_CLASS}`) !== null,
        root: document.documentElement.classList.contains(PRINT_CLASS),
        title: document.title,
      });
    });
    printNote(window, { title: "Trip", text: "- passport" }, words);
    expect(print).toHaveBeenCalledTimes(1);
    expect(seen).toEqual([{ sheet: true, root: true, title: "Trip" }]);

    window.dispatchEvent(new Event("afterprint"));
    expect(document.querySelector(`.${SHEET_CLASS}`)).toBeNull();
    expect(document.documentElement.classList.contains(PRINT_CLASS)).toBe(false);
    expect(document.title).toBe("Hangar Note");
  });

  it("clears a sheet left without afterprint before the next one", () => {
    document.title = "Hangar Note";
    stubPrint(() => undefined);
    printNote(window, { title: "One", text: "one" }, words);
    printNote(window, { title: "Two", text: "two" }, words);
    expect(document.querySelectorAll(`.${SHEET_CLASS}`)).toHaveLength(1);
    expect(document.title).toBe("Two");
    window.dispatchEvent(new Event("afterprint"));
    expect(document.querySelectorAll(`.${SHEET_CLASS}`)).toHaveLength(0);
    expect(document.title).toBe("Hangar Note");
  });
});

describe("the print style", () => {
  const css = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");

  it("never shows the sheet on screen", () => {
    expect(css).toMatch(/\.print-sheet\s*\{\s*display:\s*none;/);
  });

  it("prints only the sheet while a note waits, light whatever the theme", () => {
    const print = css.slice(css.indexOf("@media print"));
    expect(print).toContain(`:root.${PRINT_CLASS} body > :not(.${SHEET_CLASS})`);
    expect(print).toContain("color-scheme: light");
    expect(print).toContain("white-space: pre-wrap");
  });

  it("uses the light theme's colors, so paper and the light theme stay one", () => {
    const block = (start: string) => {
      const from = css.indexOf(start);
      expect(from, start).toBeGreaterThanOrEqual(0);
      return css.slice(from, css.indexOf("}", from));
    };
    const light = new Map(
      Array.from(
        block(':root[data-theme="light"] {').matchAll(/(--[\w-]+):\s*(#[0-9a-f]{6});/gi),
      ).map(([, name, value]) => [name, value?.toLowerCase()]),
    );
    const print = css.slice(css.indexOf("@media print"));
    const sheet = block(":root.print-note .print-sheet {");
    // Each variable the sheet sets, and the light theme's variable it stands for. Accents are the
    // text color on paper; the code's ground is the page's white, not a panel's grey.
    const standsFor: Record<string, string> = {
      "--text": "--text",
      "--muted": "--muted",
      "--border": "--border",
      "--panel": "--bg",
      "--accent": "--text",
      "--error": "--error",
      "--note-text": "--text",
      "--note-muted": "--muted",
      "--note-accent": "--text",
    };
    for (const [name, source] of Object.entries(standsFor)) {
      const set = new RegExp(`${name}:\\s*(#[0-9a-f]{6});`, "i").exec(sheet)?.[1]?.toLowerCase();
      expect(set, name).toBe(light.get(source));
    }
    // Every other color the print style names is one of the light theme's too.
    const allowed = new Set(
      ["--text", "--muted", "--border", "--bg", "--error"].map((name) => light.get(name)),
    );
    for (const [color] of print.matchAll(/#[0-9a-f]{6}\b/gi)) {
      expect(allowed.has(color.toLowerCase()), color).toBe(true);
    }
  });
});

describe("images on paper (ADR 0038)", () => {
  const path = `assets/${"a".repeat(64)}.png`;
  const note = { title: "Trip", text: `![Coast](${path})` };
  const imageWords = { image: "Image", unavailable: "Image not available" };
  const source = (read: () => Promise<unknown>) => ({
    source: createImageCache().scope("", { read, add: () => Promise.resolve(path) }),
    words: imageWords,
  });

  it("opens the dialog once the image stands", async () => {
    let answer: (image: unknown) => void = () => undefined;
    let seen: string | null | undefined;
    const print = stubPrint(() => {
      seen = document.querySelector(".print-sheet img")?.getAttribute("alt");
    });
    printNote(
      window,
      note,
      words,
      source(
        () =>
          new Promise((resolve) => {
            answer = resolve;
          }),
      ),
    );
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(print).not.toHaveBeenCalled();
    // happy-dom tells the load of a data: address by itself.
    answer({ mime: "image/png", data: "AAAA" });
    await vi.waitFor(() => {
      expect(print).toHaveBeenCalledTimes(1);
    });
    expect(seen).toBe("Coast");
    window.dispatchEvent(new Event("afterprint"));
  });

  it("prints a calm line for a missing image, and only the note asked for last", async () => {
    const print = stubPrint(() => undefined);
    const missing = source(() => Promise.reject(new Error("image-missing")));
    printNote(window, note, words, missing);
    printNote(window, { ...note, title: "Second" }, words, missing);
    await vi.waitFor(() => {
      expect(print).toHaveBeenCalled();
    });
    await Promise.resolve();
    expect(print).toHaveBeenCalledTimes(1);
    expect(document.title).toBe("Second");
    expect(document.querySelector(".print-sheet")?.textContent).toContain("Image not available");
    window.dispatchEvent(new Event("afterprint"));
  });

  it("does not wait for an image that never comes", async () => {
    vi.useFakeTimers();
    try {
      const print = stubPrint(() => undefined);
      printNote(
        window,
        note,
        words,
        source(() => new Promise(() => undefined)),
      );
      await vi.advanceTimersByTimeAsync(IMAGE_WAIT_MS);
      expect(print).toHaveBeenCalledTimes(1);
      window.dispatchEvent(new Event("afterprint"));
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("printing in a shipped font (ADR 0042)", () => {
  it("loads the font's faces before the dialog opens", async () => {
    let arrive: () => void = () => undefined;
    const faces = new Promise<void>((resolve) => {
      arrive = resolve;
    });
    const load = vi.fn(() => faces);
    Object.defineProperty(document, "fonts", { value: { load }, configurable: true });
    document.documentElement.dataset.noteFont = "lora";
    const print = stubPrint(() => undefined);
    try {
      printNote(window, { title: "Title", text: "Text" }, words);
      expect(load).toHaveBeenCalledWith('11pt "Note Lora"', "Title\nText");
      expect(print).not.toHaveBeenCalled();
      arrive();
      await vi.waitFor(() => {
        expect(print).toHaveBeenCalledOnce();
      });
    } finally {
      delete document.documentElement.dataset.noteFont;
      Reflect.deleteProperty(document, "fonts");
      window.dispatchEvent(new Event("afterprint"));
    }
  });
});
