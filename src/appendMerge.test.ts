import { describe, expect, it } from "vitest";

import { mergeAppend } from "./appendMerge";

describe("text appended on disk while the note was being typed in (ADR 0068)", () => {
  it("keeps both: what was typed, then what was appended", () => {
    expect(mergeAppend("one\n", "one, typed on\n", "one\n\nclip\n")).toBe(
      "one, typed on\n\nclip\n",
    );
    expect(mergeAppend("one", "zero\none", "one\n\nclip\n\nmore\n")).toBe(
      "zero\none\n\nclip\n\nmore\n",
    );
  });

  it("compares over line ends", () => {
    expect(mergeAppend("one\r\ntwo\r\n", "one\ntwo!\n", "one\ntwo\n\nclip\n")).toBe(
      "one\ntwo!\n\nclip\n",
    );
  });

  it("takes an empty note's first text below what was typed", () => {
    expect(mergeAppend("", "typed", "clip\n")).toBe("typed\n\nclip\n");
    expect(mergeAppend("\n", "", "clip\n")).toBe("clip\n");
  });

  it("never doubles what both already hold", () => {
    expect(mergeAppend("one", "one\n\ntwo", "one\n\ntwo\n")).toBe("one\n\ntwo");
    expect(mergeAppend("", "clip", "clip\n")).toBe("clip");
  });

  it("appends the same text a second time", () => {
    expect(mergeAppend("a\n\nx\n", "a\n\nx", "a\n\nx\n\nx\n")).toBe("a\n\nx\n\nx\n");
  });

  it("keeps the appended text's indent and the blank just typed", () => {
    expect(mergeAppend("one", "", "one\n\n    code\n")).toBe("    code\n");
    expect(mergeAppend("one", "one ", "one\n\ntwo\n")).toBe("one \n\ntwo\n");
  });

  it("leaves every other change to the person", () => {
    expect(mergeAppend("one\n", "one!\n", "uno\n")).toBeNull();
    expect(mergeAppend("one\n", "one!\n", "one and\n")).toBeNull();
    expect(mergeAppend("one\n", "one!\n", "one\nright below\n")).toBeNull();
    expect(mergeAppend("one\n", "one!\n", "one\n")).toBeNull();
  });
});
