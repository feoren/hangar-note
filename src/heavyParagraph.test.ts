import { describe, expect, it } from "vitest";

import { heavyParagraph } from "./heavyParagraph";

const KB = 1024;
const fill = (unit: string, size: number) =>
  unit.repeat(Math.ceil(size / unit.length)).slice(0, size);
const heavy = (text: string, share?: number) => heavyParagraph(text.split("\n"), share);

describe("heavyParagraph", () => {
  it.each(["[](", "[a](", "![|1](", "1. "])("finds 256 KiB of %s in one paragraph", (unit) => {
    expect(heavy(fill(unit, 256 * KB))).toBe(true);
  });

  it("finds one that reaches over many lines", () => {
    expect(heavy(fill("[a](\n", 64 * KB))).toBe(true);
    expect(heavy(fill("www.a.de( ", 64 * KB))).toBe(true);
    expect(heavy(fill(">", 64 * KB))).toBe(true);
    // A few openers far apart: each is searched for to the end of the paragraph.
    expect(heavy(fill(`[a](${"(".repeat(500)}`, 512 * KB))).toBe(true);
  });

  it("leaves ordinary long notes alone", () => {
    expect(heavy(fill("- [ ] a task with [a link](http://example.com)\n", 256 * KB))).toBe(false);
    expect(heavy(fill("1. one step\n2. another\n", 16 * KB))).toBe(false);
    expect(heavy(fill("Some **bold** words in a sentence.\n\n", 256 * KB))).toBe(false);
    expect(heavy(fill("pasted prose without any of those signs\n", 512 * KB))).toBe(false);
    expect(heavy(`\`\`\`json\n${fill('{"a": [1, [2]]},\n', 128 * KB)}\n\`\`\``)).toBe(false);
  });

  it("does not take a fence on trust where the parser may see none", () => {
    const load = fill("[a](", 64 * KB);
    // Markdown in a fence is parsed like the note itself.
    expect(heavy(`\`\`\`markdown\n${load}\n\`\`\``)).toBe(true);
    // The indented fence opens a block that the second line closes.
    expect(heavy(`  \`\`\`\n\`\`\`\n${load}`)).toBe(true);
    // Inside an HTML comment the fence is none, and the text after it is a paragraph again.
    expect(heavy(`<!--\n\`\`\`\n-->\n${load}`)).toBe(true);
    // A backtick in the info string makes it no fence.
    expect(heavy(`\`\`\`a\`\n${load}`)).toBe(true);
    // A long line of quote marks is nesting, not a blank line.
    expect(heavy(fill(">", 64 * KB))).toBe(true);
  });

  it("asks for less to switch back than to switch off", () => {
    const text = "[".repeat(1900);
    expect(heavy(text)).toBe(false);
    expect(heavy(text, 0.8)).toBe(true);
  });
});
