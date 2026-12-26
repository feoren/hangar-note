import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import { CALLOUT_KINDS, calloutBlock, calloutEnter, calloutKind, calloutLine } from "./callouts";
import { titleFromText } from "./notes";
import { cardLines, noteExcerpt } from "./noteText";
import { contrastRatio, NOTE_TONES } from "./colors";

describe("callout markers", () => {
  it("reads GitHub's five kinds, in any case", () => {
    expect(calloutLine("> [!TIP]")).toBe("tip");
    expect(calloutLine(">[!important]  ")).toBe("important");
    expect(calloutLine("> [!Warning]")).toBe("warning");
    expect(calloutLine("> [!NOTE]")).toBe("note");
    expect(calloutLine("> [!CAUTION]")).toBe("caution");
  });

  it("leaves everything else a plain quote", () => {
    for (const line of ["> [!TIP] and more", "> [!HINT]", "[!TIP]", "> > [!TIP]", "    > [!TIP]"]) {
      expect(calloutLine(line), line).toBeNull();
    }
    expect(calloutKind("[TIP]")).toBeNull();
  });
});

describe("Enter in a callout", () => {
  it("goes on in the box", () => {
    expect(calloutEnter("> [!TIP]", 8, false)).toBe("continue");
    expect(calloutEnter("> words", 4, true)).toBe("continue");
  });

  it("ends the box on an empty last line only", () => {
    expect(calloutEnter("> ", 2, true)).toBe("leave");
    expect(calloutEnter(">", 1, true)).toBe("leave");
    expect(calloutEnter("> ", 2, false)).toBe("continue");
  });

  it("leaves lists, quotes and the mark itself to the editor", () => {
    expect(calloutEnter("> - item", 8, true)).toBeNull();
    expect(calloutEnter("> > deeper", 6, true)).toBeNull();
    expect(calloutEnter("> words", 0, true)).toBeNull();
    expect(calloutEnter("lazy words", 3, true)).toBeNull();
  });
});

describe("a new callout", () => {
  it("has an empty line to write in", () => {
    expect(calloutBlock("tip", [""])).toBe("> [!TIP]\n> ");
  });

  it("takes the lines it replaces into the box, losing nothing", () => {
    expect(calloutBlock("warning", ["one", "", "- two"])).toBe("> [!WARNING]\n> one\n>\n> - two");
  });
});

describe("the callouts' colors", () => {
  const styles = readFileSync(new URL("./styles.css", import.meta.url), "utf8");
  const value = (name: string) => new RegExp(`${name}: (#[0-9a-f]{6});`).exec(styles)?.[1] ?? "";

  it("reach 4.5 : 1 on every note color and on the window's ground, light and dark", () => {
    for (const theme of ["dark", "light"] as const) {
      const grounds = [
        theme === "dark" ? "#0e1116" : "#ffffff",
        ...Object.values(NOTE_TONES[theme]).map((tone) => tone.background),
      ];
      for (const kind of CALLOUT_KINDS) {
        const color = value(theme === "dark" ? `--callout-${kind}` : `--callout-light-${kind}`);
        for (const ground of grounds) {
          expect(contrastRatio(color, ground), `${theme} ${kind} ${ground}`).toBeGreaterThanOrEqual(
            4.5,
          );
        }
      }
    }
  });
});

describe("the marker in lists and titles", () => {
  it("shows neither as title nor in the excerpt", () => {
    const text = "> [!TIP]\n> Book early";
    expect(titleFromText(text)).toBe("Book early");
    expect(noteExcerpt(text, "Trip")).toBe("Book early");
    expect(cardLines(text, "Trip")).toEqual([{ kind: "text", text: "Book early" }]);
  });
});
