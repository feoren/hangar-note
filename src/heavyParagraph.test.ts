import { markdownLanguage } from "@codemirror/lang-markdown";
import { describe, expect, it } from "vitest";

import { heavyParagraph, MAX_LENGTH } from "./heavyParagraph";
import { fill, KB, SLOW } from "./slowTexts.testing";

const heavy = (text: string, share?: number) => heavyParagraph(text.split("\n"), share);

describe("heavyParagraph", () => {
  it.each(SLOW)("finds 256 KiB of %s", (_name, text) => {
    expect(heavy(text)).toBe(true);
  });

  it("finds one that reaches over many lines", () => {
    expect(heavy(fill("[a](\n", 64 * KB))).toBe(true);
    expect(heavy(fill("www.a.de( ", 64 * KB))).toBe(true);
    expect(heavy(fill(">", 64 * KB))).toBe(true);
    expect(heavy("[".repeat(3000))).toBe(true);
    // Cheap to parse at this size, slow to draw: thousands of spans in one paragraph.
    expect(heavy(fill("_.", 8 * KB))).toBe(true);
    expect(heavy(fill("~~a", 8 * KB))).toBe(true);
    expect(heavy(fill("words of a long text\n", 64 * KB))).toBe(true);
  });

  it.each([
    ["tasks", fill("- [ ] a task with [a link](http://example.com)\n", 256 * KB)],
    ["indented tasks", fill("- [ ] a\n  - [ ] b\n    - [ ] c\n      - [ ] d\n", 64 * KB)],
    ["a numbered list", fill("1. one step\n2. another\n3. a third\n", 64 * KB)],
    ["a table", `| a | b |\n| --- | :-: |\n${fill("| [t](u) | *x* |\n", 64 * KB)}`],
    ["paragraphs", fill("Some **bold** words in a sentence.\n\n", 256 * KB)],
    ["names with underscores", fill("file_name_x\n", 3 * KB)],
    ["code in a fence", `\`\`\`json\n${fill('{"a": [1, [2]]},\n', 128 * KB)}\n\`\`\``],
  ])("leaves %s alone", (_name, text) => {
    expect(heavy(text)).toBe(false);
  });

  it("does not take a new paragraph on trust where the parser may see none", () => {
    const load = fill("[a](", 64 * KB);
    // Markdown in a fence is parsed like the note itself.
    expect(heavy(`\`\`\`markdown\n${load}\n\`\`\``)).toBe(true);
    // The indented fence opens a block that the second line closes.
    expect(heavy(`  \`\`\`\n\`\`\`\n${load}`)).toBe(true);
    // Inside an HTML comment the fence is none, and the text after it is a paragraph again.
    expect(heavy(`<!--\n\`\`\`\n-->\n${load}`)).toBe(true);
    // A backtick in the info string makes it no fence.
    expect(heavy(`\`\`\`a\`\n${load}`)).toBe(true);
    // Below a paragraph only a list that starts at 1 interrupts.
    expect(heavy(`text\n${fill("2. a\n", 64 * KB)}`)).toBe(true);
    expect(heavy(`1. a\n   ===\nfoo\n${fill("2. a\n", 64 * KB)}`)).toBe(true);
    // Bars below a paragraph, or with no line under the head, are no table.
    expect(heavy(`text\n|a|\n|-|\n${fill("|a|\n", 64 * KB)}`)).toBe(true);
    expect(heavy(`|a|b|\n|-|\n${fill("|a|\n", 64 * KB)}`)).toBe(true);
    // With a blank behind the last bar the parser takes no table.
    expect(heavy(`|a|\n|-| \n${fill("|a|\n", 64 * KB)}`)).toBe(true);
    // A long row is as costly as a long paragraph.
    expect(heavy(`|a|\n|-|\n|${"a".repeat(64 * KB)}|`)).toBe(true);
  });

  it.each(["<pre>", "<script>", "<!--", "- <style>", "> <?x", "<![CDATA["])(
    "counts on over blank lines inside %s, which only its end closes",
    (opener) => {
      expect(heavy(`${opener}\n${fill("<a \n\n", 64 * KB)}`)).toBe(true);
    },
  );

  it("ends a comment where the parser does, not where a browser would", () => {
    const text = `<!--\n--!>\n${fill("Some words.\n\n", 64 * KB)}`;
    const block = markdownLanguage.parser.parse(text).topNode.firstChild;
    expect([block?.name, block?.to]).toEqual(["CommentBlock", text.length]);
    expect(heavy(text)).toBe(true);
  });

  it("starts anew at blank lines once such a block is closed", () => {
    const rest = fill("Some words.\n\n", 64 * KB);
    expect(heavy(`<!-- a note -->\n${rest}`)).toBe(false);
    expect(heavy(`<pre>\nx\n\ny\n</pre>\n${rest}`)).toBe(false);
  });

  it("goes on in one paragraph below an item whose text starts further in", () => {
    // Too deep for the outer list, too shallow for a child: the parser reads one paragraph.
    expect(heavy(`   1. x\n${fill(`    - ${"[](".repeat(630)}\n`, 128 * KB)}`)).toBe(true);
  });

  it.each([
    ["bullets", `- a\n${fill(`  - ${"[](".repeat(30)}\n`, 64 * KB)}`],
    ["numbers", `1. a\n${fill(`   - ${"[](".repeat(30)}\n`, 64 * KB)}`],
    ["a wide gap", `-     a\n${fill(`  - ${"[](".repeat(30)}\n`, 64 * KB)}`],
    ["nested lists", fill("1. a\n   - b\n     * c\n       10) d\n   - e\n2. f\n", 64 * KB)],
  ])("leaves lists with %s alone", (_name, text) => {
    expect(heavy(text)).toBe(false);
  });

  it("adds up the rows of a table, which the parser reads in one step", () => {
    const row = `|x${" ".repeat(MAX_LENGTH - 8)}x|\n`;
    expect(heavy(`|a|\n|-|\n${row.repeat(16)}`)).toBe(true);
    const brackets = `|${"[".repeat(1900)}|\n`;
    expect(heavy(`|a|\n|-|\n${brackets.repeat(16)}`)).toBe(true);
    const rows = "| [a name](http://example.com) | *some* words about it |\n".repeat(800);
    expect(heavy(`| a | b |\n| - | - |\n${rows}`)).toBe(false);
  });

  it("asks for less to switch back than to switch off", () => {
    const text = "[".repeat(1900);
    expect(heavy(text)).toBe(false);
    expect(heavy(text, 0.8)).toBe(true);
  });
});

// The limit against the parser itself: whatever passes the check holds no longer paragraph, so no
// step of the parser reads more. Random short lines, repeated; the same ones on every run.
describe("the limit on a paragraph", () => {
  const pieces = [
    ...'a x [ ] ( ) : " _ * ~ < = # | - + . ` \\ >'.split(" "),
    " ",
    "   ",
    "    ",
    "\n",
    "\n",
    "\n",
    "\n\n",
    "- ",
    "1. ",
    "2. ",
    "2) ",
    "> ",
    "```",
    "~~~",
    "<!--",
    "-->",
    "<div>",
    "|a|",
    "|-|",
    "---",
    "===",
    "***",
    "# ",
    "[a]: ",
  ];
  const INLINE = /^(Paragraph|ATXHeading\d|SetextHeading\d|LinkReference|Task|TableCell)$/;

  it("holds for every paragraph the parser finds in a text that passes", () => {
    let seed = 7;
    const below = (count: number) => (seed = (seed * 48271) % 2147483647) % count;
    const unit = () =>
      Array.from({ length: 1 + below(8) }, () => pieces[below(pieces.length)] ?? "").join("");
    let passed = 0;
    for (let round = 0; round < 2500; round += 1) {
      const head = below(2) === 0 ? unit() : "";
      const text = head + fill(unit(), MAX_LENGTH + 4 * KB);
      if (heavy(text)) continue;
      passed += 1;
      let longest = 0;
      markdownLanguage.parser.parse(text).iterate({
        enter: (node) => {
          if (INLINE.test(node.name)) longest = Math.max(longest, node.to - node.from);
        },
      });
      expect(longest, JSON.stringify(text.slice(0, 120))).toBeLessThanOrEqual(MAX_LENGTH);
    }
    expect(passed).toBeGreaterThan(300);
  }, 60_000);
});

// Lists are where the check starts anew within a text without blank lines. Against the parser, at
// a small share of the limits, so that a few lines reach them.
describe("a new list item", () => {
  const markers = ["- ", "* ", "1. ", "2. ", "1) ", "-  ", "-    ", "-     ", "-\t", "10. ", ""];
  const texts = ["x", "a [b](c) d", "some more words here", "===", "|a|", "# h"];

  it("is one for the parser too wherever the check takes it for one", () => {
    let seed = 11;
    const below = (count: number) => (seed = (seed * 48271) % 2147483647) % count;
    const pick = (list: readonly string[]) => list[below(list.length)] ?? "";
    const share = 120 / MAX_LENGTH;
    let passed = 0;
    for (let round = 0; round < 20000; round += 1) {
      const lines = Array.from({ length: 4 + below(24) }, () =>
        below(12) === 0 ? "" : `${" ".repeat(below(9))}${pick(markers)}${pick(texts)}`,
      );
      if (heavyParagraph(lines, share)) continue;
      passed += 1;
      const text = lines.join("\n");
      markdownLanguage.parser.parse(text).iterate({
        enter: (node) => {
          if (node.name === "Paragraph") {
            expect(node.to - node.from, JSON.stringify(text)).toBeLessThanOrEqual(120);
          }
        },
      });
    }
    expect(passed).toBeGreaterThan(500);
  }, 60_000);
});
