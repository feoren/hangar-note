import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { ensureSyntaxTree } from "@codemirror/language";
import { EditorSelection, EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";

import { activeFormats, canLink, formatChange, inCodeBlock, type Format } from "./editorFormat";
import { textLinks } from "./links";

/** A state from a text whose selection stands between two `|`; one `|` is a cursor. */
function stateOf(marked: string, readOnly = false): EditorState {
  const from = marked.indexOf("|");
  const to = marked.lastIndexOf("|");
  const doc = marked.replaceAll("|", "");
  return EditorState.create({
    doc,
    selection: EditorSelection.single(from, from === to ? from : to - 1),
    extensions: [markdown({ base: markdownLanguage }), EditorState.readOnly.of(readOnly)],
  });
}

/** The text after `format`, its selection marked as in `stateOf`. */
function applied(marked: string, format: Format): string {
  const state = stateOf(marked);
  const change = formatChange(state, format);
  if (change === null) return marked;
  const next = state.update(change).state;
  const { from, to, empty } = next.selection.main;
  const text = next.doc.toString();
  if (empty) return `${text.slice(0, from)}|${text.slice(from)}`;
  return `${text.slice(0, from)}|${text.slice(from, to)}|${text.slice(to)}`;
}

describe("bold, italic and struck", () => {
  it.each<[string, Format, string]>([
    ["a |word| b", "bold", "a **|word|** b"],
    ["a **|word|** b", "bold", "a |word| b"],
    ["a |**word**| b", "bold", "a |word| b"],
    ["a __|word|__ b", "bold", "a |word| b"],
    ["a |word| b", "strike", "a ~~|word|~~ b"],
    // Italic inside bold is a format of its own, not half of the bold marks.
    ["a **|word|** b", "italic", "a ***|word|*** b"],
    ["a ***|word|*** b", "bold", "a *|word|* b"],
    // A part of a bold word: the word as a whole.
    ["a **w|or|d** b", "bold", "a w|or|d b"],
    // Blanks at the ends stay outside, or the marks would not count.
    ["a| word |b", "bold", "a| **word** |b"],
    // What is bold inside is bold once.
    ["|some **bold** words|", "bold", "**|some bold words|**"],
    ["a **bo|ld** wo|rd", "bold", "a **bo|ld wo|**rd"],
    // Line by line, past the marks of the lines.
    ["|- one\n\n- [ ] two\n## three|", "bold", "|- **one**\n\n- [ ] **two**\n## **three|**"],
    ["|- **one**\n- **two**|", "bold", "|- one\n- two|"],
    ["|- **one**\n- two|", "bold", "|- **one**\n- **two|**"],
    // Around code and links, never inside.
    ["a `c|od|e` b", "bold", "a **`c|od|e`** b"],
    ["a [[T|it|le]] b", "bold", "a **[[T|it|le]]** b"],
    // At the cursor, as ever.
    ["a |", "bold", "a **|**"],
  ])("%j with %s is %j", (before, format, after) => {
    expect(applied(before, format)).toBe(after);
  });
});

/** An image address as the app writes it. */
const IMAGE = `assets/${"0123456789abcdef".repeat(4)}.png`;

describe("a selection that cuts something in two", () => {
  it.each<[string, Format, string]>([
    ["|and `code| bit`", "bold", "**|and `code| bit`**"],
    ["|and [[Weekly| sync]]", "bold", "**|and [[Weekly| sync]]**"],
    ["|and *slanted| words*", "bold", "**|and *slanted| words***"],
    [
      "|and [the| page](https://example.com/a)",
      "bold",
      "**|and [the| page](https://example.com/a)**",
    ],
    [
      `![|Plan](${IMAGE.slice(0, 20)}|${IMAGE.slice(20)})`,
      "bold",
      `**![|Plan](${IMAGE.slice(0, 20)}|${IMAGE.slice(20)})**`,
    ],
    // Again until nothing is cut: the link reaches into the slanted words.
    ["|a `b| c` d*", "italic", "*|a `b| c`* d*"],
    ["*a `b|b` c* [[d| e]]", "strike", "~~*a `b|b` c* [[d| e]]~~"],
    // A format over the end of a line is one, not two.
    ["|x *a\nb|* y", "bold", "**|x *a\nb|*** y"],
  ])("%j with %s is %j, and back", (before, format, after) => {
    expect(applied(before, format)).toBe(after);
    expect([...activeFormats(stateOf(after))]).toContain(format);
    expect(applied(after, format)).toBe(before);
  });

  it("offers no link over it", () => {
    for (const marked of [
      "|mix **bol|d words**",
      "|and `code| bit`",
      "|and [[Weekly| sync]]",
      "[|the| page](https://example.com/a)",
      `![|Plan|](${IMAGE})`,
      "|https://exam|ple.com/a",
    ]) {
      expect(canLink(stateOf(marked)), marked).toBe(false);
      expect(applied(marked, "link")).toBe(marked);
    }
    expect(applied("|**bold**| words", "link")).toBe("|**[[bold]]**| words");
  });
});

describe("any selection in a mixed text", () => {
  const TEXT = [
    "# Trip to the *coast*",
    "",
    "Some **bold words**, *slanted **and bold** ones* and ~~struck *and slanted* text~~ here",
    "Run `pnpm test` twice, see [[Weekly sync]] and [the page](https://example.com/a_b_c) again",
    `Before ![Plan of *it*](${IMAGE}) after, ***both at once*** and https://example.com/x too`,
    "",
    "- milk **fresh** and a\\*star",
    "- [x] call [[Anna]] at `10 * 2 * 3`",
    "> quoted *over",
    "> two* lines, wo**rd**s",
    "",
    "1. first __old__ and _older_",
  ].join("\n");
  const FORMATS = ["bold", "italic", "strike", "heading", "bullet", "task", "link"] as const;

  const open = (doc: string, from: number, to: number) =>
    EditorState.create({
      doc,
      selection: EditorSelection.single(from, to),
      extensions: [markdown({ base: markdownLanguage })],
    });
  /** What no format may touch: addresses, titles of linked notes, code. */
  const kept = (state: EditorState) => {
    const found: string[] = [];
    ensureSyntaxTree(state, state.doc.length, 1000)?.iterate({
      enter: (node) => {
        if (node.name === "URL" || node.name === "InlineCode") {
          found.push(state.sliceDoc(node.from, node.to));
        }
      },
    });
    return found;
  };
  const targets = (state: EditorState) =>
    textLinks(state.doc.toString()).map((link) => link.target);
  const words = (state: EditorState) => state.doc.toString().replace(/[*_~]/g, "");

  it("never grows with a second click and keeps addresses, links and code", () => {
    // A fixed sequence (a linear congruential generator), so a failure comes back.
    let seed = 20261222;
    const random = (below: number) => {
      seed = (seed * 1103515245 + 12345) % 2147483648;
      return Math.floor((seed / 2147483648) * below);
    };
    for (let round = 0; round < 120; round++) {
      const from = random(TEXT.length);
      const to = Math.min(TEXT.length, from + 1 + random(round % 2 === 0 ? 24 : 200));
      const start = open(TEXT, from, to);
      for (const format of FORMATS) {
        const note = `${format} on ${JSON.stringify(TEXT.slice(from, to))} at ${String(from)}`;
        let state = start;
        const texts = [TEXT];
        for (let click = 0; click < 5; click++) {
          const was = activeFormats(state).has(format);
          const change = formatChange(state, format);
          if (change === null) {
            // Nothing to do: blanks and marks of a line, or a link that cannot be one.
            const blank = /^[\s>#\-\d.[\]x]*$/.test(TEXT.slice(from, to));
            const nothing = format === "link" ? !canLink(state) : blank;
            expect(nothing || click > 0, note).toBe(true);
            break;
          }
          state = state.update(change).state;
          texts.push(state.doc.toString());
          expect(activeFormats(state).has(format), `${note} -> ${state.doc.toString()}`).toBe(!was);
          expect(kept(state), note).toEqual(kept(start));
          if (format !== "link") expect(targets(state), note).toEqual(targets(start));
          if (["bold", "italic", "strike"].includes(format)) {
            expect(words(state), note).toBe(words(start));
          }
        }
        // Two clicks give no more than there was: a heading comes back on its level (`##`), and
        // the format over the end of a line comes back as one per line. From then on, with
        // nothing half formatted left, further clicks add nothing.
        const [before = "", , second = before, third = before, fourth = second, fifth = third] =
          texts;
        const overLines = format === "italic" && from < TEXT.indexOf("two*") + 4;
        const more = format === "heading" ? 1 : overLines && to > TEXT.indexOf("*over") ? 2 : 0;
        expect(second.length, note).toBeLessThanOrEqual(before.length + more);
        expect(fourth.length, note).toBeLessThanOrEqual(second.length);
        expect(fifth.length, note).toBeLessThanOrEqual(third.length);
      }
    }
  }, 30_000);
});

describe("headings and lists", () => {
  it.each<[string, Format, string]>([
    ["o|n|e", "heading", "|## one|"],
    ["|# one|", "heading", "|one|"],
    ["|- one\n\ntwo|", "heading", "|## one\n\n## two|"],
    ["|one\n\ntwo|", "bullet", "|- one\n\n- two|"],
    ["|## one|", "bullet", "|- one|"],
    ["|- one\n- two|", "task", "|- [ ] one\n- [ ] two|"],
    ["on|e", "task", "- [ ] one|"],
    ["|", "bullet", "- |"],
    ["|> one|", "heading", "|> ## one|"],
  ])("%j with %s is %j", (before, format, after) => {
    expect(applied(before, format)).toBe(after);
  });
});

describe("links to a note", () => {
  it.each([
    ["see |Plan| now", "see [[|Plan|]] now"],
    ["see [[|Plan|]] now", "see |Plan| now"],
    ["see [[Pl|a|n]] now", "see Pl|a|n now"],
    ["see |", "see [[|]]"],
    // No title spans lines, holds brackets or stands in code.
    ["|a\nb|", "|a\nb|"],
    ["|a [b]|", "|a [b]|"],
    ["`|a|`", "`|a|`"],
  ])("%j is %j", (before, after) => {
    expect(applied(before, "link")).toBe(after);
  });

  it("says beforehand whether there is one to make or take away", () => {
    expect(canLink(stateOf("|Plan|"))).toBe(true);
    expect(canLink(stateOf("[[|Plan|]]"))).toBe(true);
    expect(canLink(stateOf("|a\nb|"))).toBe(false);
  });
});

describe("activeFormats", () => {
  const active = (marked: string) => [...activeFormats(stateOf(marked))].sort();

  it.each([
    ["|plain|", []],
    ["**|b|**", ["bold"]],
    ["***|b|***", ["bold", "italic"]],
    ["**|b** c|", []],
    ["|~~a~~|", ["strike"]],
    ["## |one|", ["heading"]],
    ["|- one\n\n- two|", ["bullet"]],
    ["|- one\n- [ ] two|", []],
    ["- [x] |one|", ["task"]],
    ["[[|a|]]", ["link"]],
  ])("of %j are %j", (marked, expected) => {
    expect(active(marked)).toEqual(expected);
  });

  it("names exactly what its command would take away", () => {
    for (const marked of ["**|b|**", "|- **a**\n- **b**|", "## |a|", "- [ ] |a|", "[[|a|]]"]) {
      const state = stateOf(marked);
      for (const format of activeFormats(state)) {
        const change = formatChange(state, format);
        if (change === null) throw new Error("no change");
        expect(activeFormats(state.update(change).state).has(format), `${marked} ${format}`).toBe(
          false,
        );
      }
    }
  });
});

describe("the limits", () => {
  it("changes nothing while read only", () => {
    for (const format of ["bold", "heading", "link"] as const) {
      expect(formatChange(stateOf("|a|", true), format)).toBeNull();
    }
  });

  it("knows a block of code wherever the selection touches it", () => {
    expect(inCodeBlock(stateOf("```\n|a|\n```"))).toBe(true);
    expect(inCodeBlock(stateOf("|x\n\n```\na|\n```"))).toBe(true);
    expect(inCodeBlock(stateOf("|x| `y`\n\n```\na\n```"))).toBe(false);
    expect(inCodeBlock(stateOf("`|y|`"))).toBe(false);
  });
});
