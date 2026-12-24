// Whether a note holds a paragraph the Markdown parser cannot take. @lezer/markdown reads a
// paragraph in one step that nothing can interrupt, and for links, images, emphasis and nested
// lists that step grows with the square of the paragraph (1.8.1 and 1.8.3 alike): 64 KiB of
// `[a](` take over a second, 128 KiB several. This check is linear and runs before the parser
// does. Pure functions.

import { LanguageDescription } from "@codemirror/language";
import { languages } from "@codemirror/language-data";

/** Signs that cost the parser a search of their own; one step stays below 150 ms at the limits. */
const MAX_MARKS = 2000;
/** Signs times length, the shape of the cost: the above up to 16 KiB, 30 signs up to 1 MiB. */
const MAX_WORK = MAX_MARKS * 16 * 1024;

/** Brackets, emphasis, quote marks, the starts of bare links and of list items. */
const MARKS = /[[\]*>]|www\.|:\/\/|(?<![^\s>])(?:[-+]|\d{1,9}[.)])(?=\s)/g;
/** A blank line, also in a quote. Longer runs of `>` are nesting and count as text. */
const BLANK = /^(?:(?: {0,3}>){0,8}[ \t]*)$/;
/** A line that starts a block of its own even right below a paragraph (CommonMark). */
const NEW_BLOCK = /^ {0,3}(?:(?:[-+*]|1[.)])[ \t]+\S|#{1,6}(?:[ \t]|$))/;
/** A fence at the left edge: no list or quote can hold it. */
const FENCE = /^(?:(`{3,})([^`]*)|(~{3,})(.*))$/;
/** After one of these a line that looks like a fence may be none, or close one not seen here. */
const DOUBT = /^[\s>*+\-\d.)]*(?:<|```|~~~)/;

/** Code of these is skipped: its own parser does not have the cost, Markdown's does. */
function plainCode(info: string): boolean {
  const name = /\S*/.exec(info.trim())?.[0] ?? "";
  return LanguageDescription.matchLanguageName(languages, name, true)?.name !== "Markdown";
}

/**
 * Whether one paragraph of `lines` is past the limits, taken at `share` of their size: a note
 * already shown plain gets its formatting back only well below them, so it does not flicker at
 * the edge.
 */
export function heavyParagraph(lines: Iterable<string>, share = 1): boolean {
  let marks = 0;
  let length = 0;
  let fence: string | null = null;
  let trusted = true;
  for (const line of lines) {
    if (fence !== null) {
      const close = /^ {0,3}(`{3,}|~{3,})[ \t]*$/.exec(line)?.[1];
      if (close !== undefined && close.startsWith(fence)) fence = null;
      continue;
    }
    const open = trusted ? FENCE.exec(line) : null;
    if (open !== null && plainCode(open[2] ?? open[4] ?? "")) {
      fence = open[1] ?? open[3] ?? null;
      marks = 0;
      length = 0;
      continue;
    }
    if (DOUBT.test(line)) trusted = false;
    if (BLANK.test(line)) {
      marks = 0;
      length = 0;
      continue;
    }
    if (NEW_BLOCK.test(line)) {
      marks = 0;
      length = 0;
    }
    marks += line.match(MARKS)?.length ?? 0;
    length += line.length + 1;
    if (marks > MAX_MARKS * share || marks * length > MAX_WORK * share) return true;
  }
  return false;
}
