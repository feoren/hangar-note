import { describe, expect, it } from "vitest";

import { contextualHiddenChars, markHiddenChars } from "./hiddenChars";

describe("contextualHiddenChars (ADR 0024)", () => {
  it("names the offsets of the characters hidden by where they stand", () => {
    expect(contextualHiddenChars("plain text")).toEqual([]);
    // A tag outside a flag is two units long; the joiners after it are one each.
    expect(contextualHiddenChars("a\u{e0041}\u200c\u200d")).toEqual([1, 3, 4]);
    // An ideographic selector at the start follows no ideograph.
    expect(contextualHiddenChars("\u{e0100}\u845b\u{e0100}")).toEqual([0]);
    // A selector at the start follows no selector.
    expect(contextualHiddenChars("\ufe0f\ufe0f")).toEqual([1]);
  });

  it("keeps a flag only whole and only as one of the three", () => {
    const england = "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}";
    expect(contextualHiddenChars(england)).toEqual([]);
    // Cut short by one tag: every tag marked.
    expect(contextualHiddenChars(england.slice(0, -2))).toEqual([2, 4, 6, 8, 10]);
    // Twice in a row, each whole.
    expect(contextualHiddenChars(`${england}${england}`)).toEqual([]);
  });
});

describe("markHiddenChars", () => {
  it("judges the text across tags, as the copy reads it", () => {
    const marked = markHiddenChars('<b>\u2764\ufe0f</b><i class="x">\ufe0f</i>', (name) => name);
    expect(marked).toBe(
      '<b>\u2764\ufe0f</b><i class="x"><span class="md-hidden-char" role="img" title="U+FE0F" aria-label="U+FE0F">\ufe0f</span></i>',
    );
    // A flag split by a tag is still the same text, so it stays unmarked.
    const split = "\u{1f3f4}\u{e0067}\u{e0062}<b>\u{e0065}\u{e006e}\u{e0067}\u{e007f}</b>";
    expect(markHiddenChars(split, (name) => name)).toBe(split);
  });

  it("marks the unassigned default ignorable code points, drawn as nothing", () => {
    const chars = [
      "\u2065",
      "\ufff0",
      "\ufff8",
      "\u{e0080}",
      "\u{e00ff}",
      "\u{e01f0}",
      "\u{e0fff}",
    ];
    const names = (text: string) =>
      Array.from(markHiddenChars(text, (name) => name).matchAll(/aria-label="([^"]*)"/gu), (m) =>
        String(m[1]),
      );
    expect(names(chars.map((char) => `a${char}`).join(""))).toEqual([
      "U+2065",
      "U+FFF0",
      "U+FFF8",
      "U+E0080",
      "U+E00FF",
      "U+E01F0",
      "U+E0FFF",
    ]);
    // The last ideographic selector right before them is still judged by where it stands: after
    // an ideograph it stays unmarked.
    expect(names("\u845b\u{e01ef}\u{e01f0}")).toEqual(["U+E01F0"]);
  });
});
