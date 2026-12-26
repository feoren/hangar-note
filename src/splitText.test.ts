import { describe, expect, it } from "vitest";

import { splitParts } from "./splitText";

const TEXT = "Intro\n\n## Trip\npack\n\n### Train\nbook\n\n## Work\nmail\n";

const whole = (parts: { before: string; moved: string; after: string }) =>
  parts.before + parts.moved + parts.after;

describe("what moves into its own note", () => {
  it("is the selection, with its first line as the title", () => {
    const parts = splitParts(TEXT, TEXT.indexOf("pack"), TEXT.indexOf("\n\n###"));
    expect(parts).toMatchObject({ moved: "pack", title: "pack" });
    expect(parts && whole(parts)).toBe(TEXT);
  });

  it("is without a selection the section, its smaller headings included", () => {
    const at = TEXT.indexOf("pack");
    const parts = splitParts(TEXT, at, at);
    expect(parts).toMatchObject({ moved: "## Trip\npack\n\n### Train\nbook", title: "Trip" });
    expect(parts?.after).toBe("\n\n## Work\nmail\n");
    expect(parts && whole(parts)).toBe(TEXT);
  });

  it("is the last section to the end", () => {
    const parts = splitParts(TEXT, TEXT.length, TEXT.length);
    expect(parts).toMatchObject({ moved: "## Work\nmail", after: "\n" });
  });

  it("is nothing above the first heading, in blank text or through a link", () => {
    expect(splitParts(TEXT, 0, 0)).toBeNull();
    expect(splitParts("a\n\n\nb", 2, 3)).toBeNull();
    expect(splitParts("see [[Trip]] now", 7, 16)).toBeNull();
  });

  it("does not end a section at a comment in code", () => {
    const text = "## One\n```sh\n## not a heading\n```\nrest\n## Two";
    expect(splitParts(text, 8, 8)?.moved).toBe("## One\n```sh\n## not a heading\n```\nrest");
  });
});
