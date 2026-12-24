import { describe, expect, it } from "vitest";

import { diffLines } from "./chatDiff";
import { followShift } from "./editorChat";
import { visible } from "./hiddenChars";

describe("diffLines", () => {
  it("finds nothing in equal texts", () => {
    expect(diffLines("a\nb", "a\nb", true)).toEqual([]);
  });

  it("keeps the lines that stay and names what changes", () => {
    expect(diffLines("a\nb\nc\nd", "a\nB\nc\nd\ne", true)).toEqual([
      { from: 1, to: 2, add: ["B"] },
      { from: 4, to: 4, add: ["e"] },
    ]);
  });

  it("does not strike what the model has not reached yet", () => {
    expect(diffLines("a\nb\nc\nd\ne", "a\nB", false)).toEqual([{ from: 1, to: 2, add: ["B"] }]);
    expect(diffLines("a\nb\nc", "", false)).toEqual([{ from: 0, to: 1, add: [""] }]);
  });

  it("takes a huge change as one instead of matching it", () => {
    const old = Array.from({ length: 2100 }, (_, i) => `o${String(i)}`).join("\n");
    const fresh = Array.from({ length: 2100 }, (_, i) => `n${String(i)}`).join("\n");
    expect(diffLines(old, fresh, true)).toHaveLength(1);
  });
});

describe("following the writing", () => {
  it("scrolls only as far as the mark is out of sight", () => {
    const box = { top: 0, bottom: 100 };
    expect(followShift({ top: 40, bottom: 56 }, box)).toBe(0);
    expect(followShift({ top: 110, bottom: 126 }, box)).toBe(50);
    expect(followShift({ top: -30, bottom: -14 }, box)).toBe(-54);
  });
});

describe("hidden characters in a proposal", () => {
  it("marks all the editor marks", () => {
    // One of each kind the editor knows (`highlightSpecialChars`, `EDITOR_EXTRA_HIDDEN`).
    const hidden =
      "\u0007\u007f\u00ad\u034f\u061c\u115f\u17b4\u180e\u200b\u200e\u2028\u202a\u202e" +
      "\u2060\u2067\u206f\u3164\ufeff\uffa0\ufff0\ufff9\ufffc\u{1bca0}\u{1d173}\u{e0080}";
    for (const char of hidden) {
      expect(visible(`a${char}b`), char.codePointAt(0)?.toString(16)).toBe("a\u2022b");
    }
    expect(visible("a\tb\nc \u{1f469}\u200d\u{1f4bb}")).toBe("a\tb\nc \u{1f469}\u200d\u{1f4bb}");
  });
});
