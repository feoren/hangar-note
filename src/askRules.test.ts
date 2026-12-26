import { describe, expect, it } from "vitest";

import type { Source } from "./askApi";
import { answerNote, cited, citeParts, findLine, noteTitle, placeOf } from "./askRules";

const source = (n: number, title: string): Source => ({
  n,
  folderKey: "general",
  path: null,
  id: `id-${String(n)}`,
  title,
  project: null,
  archived: false,
  passages: [{ line: 0, text: "x" }],
  cut: false,
  matched: [],
});

describe("citations of an answer", () => {
  it("turns only numbers of sent sources into citations", () => {
    expect(citeParts("Friday [1][2, 7] not [9], [x] [ ]", new Set([1, 2]))).toEqual([
      { text: "Friday " },
      { cite: 1 },
      { cite: 2 },
      { text: "[7] not [9], [x] [ ]" },
    ]);
  });

  it("leaves a link or image of an answer as plain text", () => {
    const answer = "![a](marker.png) [b](https://example.invalid)";
    expect(citeParts(answer, new Set([1]))).toEqual([{ text: answer }]);
  });

  it("names each cited source once", () => {
    expect(cited("[2] [1] [2] [5]", new Set([1, 2]))).toEqual([1, 2]);
  });
});

describe("a note made from an answer", () => {
  const sources = [source(1, "Offer"), source(2, "Odd [title]")];

  it("links the cited notes and quotes the question", () => {
    expect(answerNote("When?\nReally?", "Friday [1]", sources, "Sources")).toBe(
      "> When?\n> Really?\n\nFriday [1]\n\n## Sources\n\n- [1] [[Offer]]\n",
    );
  });

  it("lists every sent note where the answer names none, a title that cannot be linked as text", () => {
    expect(answerNote("q", "a", sources, "S")).toContain("- [1] [[Offer]]\n- [2] Odd [title]\n");
  });
});

describe("where a text goes", () => {
  it("is the cloud before the network before this computer", () => {
    expect(placeOf({ cloud: true, network: true })).toBe("cloud");
    expect(placeOf({ cloud: false, network: true })).toBe("network");
    expect(placeOf({ cloud: false, network: false })).toBe("here");
  });
});

describe("the place of a passage in the note as it is now", () => {
  const text = "# Offer\n\nDue Friday\nmore\n\nDue Friday";

  it("is where its text stands, the nearest one of several", () => {
    expect(findLine(text, { line: 2, text: "Due Friday\nmore" })).toBe(2);
    expect(findLine("new\n\n" + text, { line: 2, text: "Due Friday" })).toBe(4);
    expect(findLine(text, { line: 5, text: "Due Friday" })).toBe(5);
  });

  it("is the note's start where the text is gone", () => {
    expect(findLine(text, { line: 3, text: "Due Monday" })).toBe(0);
  });
});

describe("the title of a note made from an answer", () => {
  it("is the question, shortened", () => {
    expect(noteTitle("When is it?", "Answer")).toBe("When is it?");
    expect(noteTitle("  one\ntwo  ", "Answer")).toBe("one two");
    expect(noteTitle("x".repeat(200), "Answer").length).toBeLessThanOrEqual(61);
    expect(noteTitle("", "Answer")).toBe("Answer");
  });
});
