import { describe, expect, it } from "vitest";

import { blockText } from "./blockInsert";
import { foldWords, slashLine, slashRank, slashTrigger } from "./slashMenu";

describe("when the menu opens", () => {
  it.each([
    ["/", 0, ""],
    ["/tab", 0, "tab"],
    ["milk /da", 5, "da"],
    ["  /über", 2, "über"],
    ["- [ ] /", 6, ""],
    ["1. /", 3, ""],
    ["| /ti", 2, "ti"],
  ])("opens for %j", (before, at, query) => {
    expect(slashTrigger(before)).toEqual({ at, query });
  });

  it.each([
    "https://",
    "https://example.org/a",
    "a/b",
    "1/2",
    "see /usr/bin",
    "12 /",
    "(3+4) /",
    "50% /",
    "2 = /",
    "//",
    "/ two",
    "",
  ])("stays closed for %j", (before) => {
    expect(slashTrigger(before)).toBeNull();
  });
});

describe("what a typed word finds", () => {
  it("ignores case and accents", () => {
    expect(foldWords("Überschrift Straße")).toBe("uberschrift strasse");
    expect(slashRank("uber", "Überschrift", [])).toBe(0);
    expect(slashRank("ÜBER", "Uberschrift", [])).toBe(0);
  });

  it("ranks the start of the name before a word of it or a search word", () => {
    expect(slashRank("num", "Numbered list", [])).toBe(0);
    expect(slashRank("numberedl", "Numbered list", [])).toBe(0);
    expect(slashRank("list", "Numbered list", [])).toBe(1);
    expect(slashRank("todo", "Aufgabe", ["todo checkbox"])).toBe(1);
    expect(slashRank("xyz", "Aufgabe", ["todo"])).toBeNull();
    expect(slashRank("", "Aufgabe", [])).toBe(0);
  });
});

describe("what a line becomes", () => {
  it.each([
    ["milk", "task", "- [ ] milk"],
    ["- milk", "task", "- [ ] milk"],
    ["- [x] milk", "task", "- [x] milk"],
    ["", "bullet", "- "],
    ["milk", "heading", "## milk"],
    ["## milk", "heading", "## milk"],
    ["milk", "numbered", "1. milk"],
    ["  - [ ] milk", "numbered", "  1. milk"],
    ["## milk", "numbered", "1. milk"],
    ["", "numbered", "1. "],
    ["milk", "quote", "> milk"],
    ["> milk", "quote", "> milk"],
  ] as const)("turns %j into %s", (line, entry, expected) => {
    expect(slashLine(line, entry)).toBe(expected);
  });
});

describe("a block in place of a line", () => {
  it("takes the place of an empty line or a mark alone", () => {
    expect(blockText({ line: "", above: null, below: null }, "---")).toEqual({
      insert: "---",
      at: 0,
    });
    expect(blockText({ line: "- ", above: "", below: "" }, "---").insert).toBe("---");
  });

  it("keeps a blank line to the text around it", () => {
    expect(blockText({ line: "", above: "text", below: "more" }, "---")).toEqual({
      insert: "\n---\n",
      at: 1,
    });
    expect(blockText({ line: "text ", above: null, below: null }, "---")).toEqual({
      insert: "text\n\n---",
      at: 6,
    });
  });

  it("leaves a line to go on in when asked", () => {
    expect(blockText({ line: "", above: null, below: null }, "---", true).insert).toBe("---\n");
  });
});
