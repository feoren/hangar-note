import { describe, expect, it } from "vitest";

import {
  expandSnippet,
  matchSnippets,
  MAX_SNIPPET_KEY,
  snippetTrigger,
  validKey,
  validText,
} from "./snippets";

const NOW = new Date(2026, 11, 26, 9, 5);

describe("the trigger", () => {
  it("is a semicolon at the start of a word", () => {
    expect(snippetTrigger(";gr")).toEqual({ at: 0, query: "gr" });
    expect(snippetTrigger("\t;Grüße")).toEqual({ at: 1, query: "Grüße" });
  });

  it("is none in the middle of a word, twice or after a blank behind it", () => {
    for (const before of [
      "a;gr",
      ";;gr",
      "Hallo ;",
      ";",
      "a\u00a0;",
      "a\u202f;",
      "a\t;",
      "；gr",
      "a ;gr ",
      "&amp;",
      "gr",
      "x=1;y",
      ";a.b",
    ]) {
      expect(snippetTrigger(before), before).toBeNull();
    }
  });
});

describe("keys and texts", () => {
  it("follows the core's rule", () => {
    for (const good of ["hi", ";hi", "Gruß", "a_b-2", "挨拶"])
      expect(validKey(good), good).toBe(true);
    for (const bad of ["", ";", "a b", "a.b", ";;a", "k".repeat(MAX_SNIPPET_KEY + 1)]) {
      expect(validKey(bad), bad).toBe(false);
    }
    expect(validText("a\n\tb")).toBe(true);
    expect(validText(" \n")).toBe(false);
    expect(validText("a\u0007")).toBe(false);
  });

  it("offers the keys that start with what was typed, without accents and case", () => {
    const list = [
      { id: "1", key: "Grüße", text: "a" },
      { id: "2", key: "gruss", text: "b" },
      { id: "3", key: "adr", text: "c" },
    ];
    expect(matchSnippets(list, "gru").map((each) => each.key)).toEqual(["gruss", "Grüße"]);
    expect(matchSnippets(list, "").map((each) => each.key)).toEqual(["adr", "gruss", "Grüße"]);
    expect(matchSnippets(list, "russ")).toEqual([]);
  });
});

describe("placeholders", () => {
  it("fills date and time and puts the cursor where asked", () => {
    expect(expandSnippet("{{date}} {{time}}: {{cursor}}!", NOW)).toEqual({
      text: "2026-12-26 09:05: !",
      cursor: 18,
    });
  });

  it("puts the cursor at the end without one and drops further ones", () => {
    expect(expandSnippet("ab", NOW)).toEqual({ text: "ab", cursor: 2 });
    expect(expandSnippet("a{{cursor}}b{{cursor}}c", NOW)).toEqual({ text: "abc", cursor: 1 });
  });

  it("leaves unknown placeholders as written", () => {
    expect(expandSnippet("{{weather}} {date}", NOW).text).toBe("{{weather}} {date}");
  });
});
