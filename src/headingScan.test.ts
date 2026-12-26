import MarkdownIt from "markdown-it";
import { describe, expect, it } from "vitest";

import { headingLines, lineShape } from "./headingScan";

/** The parser of the preview (markdownPreview.ts), whose headings are the ones to match. */
const preview = new MarkdownIt({ html: false, linkify: true, breaks: true });

/** The lines of its `#` headings that stand in no list and no quote. */
function shown(text: string): number[] {
  return preview
    .parse(text, {})
    .filter((token) => token.type === "heading_open" && token.level === 0)
    .filter((token) => token.markup.startsWith("#"))
    .map((token) => token.map?.[0] ?? -1);
}
const scanned = (text: string) => headingLines(text.split("\n"));

/** The same numbers on every run, so a failure can be looked at again. */
function numbers(seed: number): (below: number) => number {
  let state = seed;
  return (below) => {
    state = (Math.imul(state, 1_103_515_245) + 12_345) >>> 0;
    return Math.floor((state / 2 ** 32) * below);
  };
}

const PREFIXES = ["", "", "", "", " ", "  ", "   ", "    ", "     ", "\t", "      ", "- ", "* "];
const MARKS = ["1. ", "1) ", "2. ", "10. ", "> ", ">", "-\t", "+   ", "-     ", "- - ", "- > "];
const BODIES = [
  ...["", "", "", "text", "more text", "# A", "## B", "### C ##", "#tag", "#", "    # code"],
  ...["```", "```sh", "````", "~~~", "~~~ x", "```x```", "---", "***", "* * *", "===", "-", "1."],
  ...["a | b", "|a|b|", "-|-", "|---|:-:|", "| - |", "|a|", "- [ ] task", "[ ] task", "_x_"],
];

function randomText(next: (below: number) => number): string {
  const pick = (from: readonly string[]) => from[next(from.length)] ?? "";
  return Array.from({ length: 2 + next(9) }, () => {
    const marks = Array.from({ length: next(3) }, () => pick([...PREFIXES, ...MARKS])).join("");
    return marks + pick(BODIES);
  }).join("\n");
}

describe("the headings of a note", () => {
  it("are those the preview shows, in random texts", () => {
    const next = numbers(63);
    const apart: string[] = [];
    let found = 0;
    for (let round = 0; round < 20_000; round += 1) {
      const text = randomText(next);
      const expected = shown(text);
      found += expected.length;
      if (scanned(text).join() !== expected.join()) apart.push(text);
    }
    expect(apart.sort((a, b) => a.length - b.length).slice(0, 3)).toEqual([]);
    expect(found).toBeGreaterThan(5_000);
  });

  it("stay the same for a line that keeps its shape", () => {
    const next = numbers(64);
    for (let round = 0; round < 5_000; round += 1) {
      const lines = randomText(next).split("\n");
      const at = next(lines.length);
      const line = lines[at] ?? "";
      const other = line.replace(/[a-z]+/, "other words");
      if (lineShape(other) !== lineShape(line)) continue;
      const before = scanned(lines.join("\n"));
      expect(scanned(lines.map((each, place) => (place === at ? other : each)).join("\n"))).toEqual(
        before,
      );
    }
  });
});
