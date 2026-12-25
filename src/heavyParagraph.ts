// Whether a note holds a paragraph the Markdown parser cannot take. @lezer/markdown reads a
// paragraph in one step that nothing can interrupt, and for many inputs that step grows with the
// square of the paragraph (1.8.1 and 1.8.3 alike): runs of spaces, an open link title, links,
// images, emphasis, open HTML, nested lists. So the length of a paragraph has a hard limit,
// whatever it holds; an HTML block that only its end closes counts as one paragraph. This check
// is linear and runs before the parser does. Pure functions.

import { LanguageDescription } from "@codemirror/language";
import { languages } from "@codemirror/language-data";

/** The net under everything: the worst input known takes about 0.35 s at this length. */
export const MAX_LENGTH = 16 * 1024;
/** Signs that cost a search of their own, limited below the length too. */
const MAX_MARKS = 2000;

/** Brackets, emphasis, quote marks, the starts of bare links and of list items. */
const MARKS = /[[\]*_~>]|www\.|:\/\/|(?<![^\s>])(?:[-+]|\d{1,9}[.)])(?=\s)/g;
/** A blank line, also in a quote. Longer runs of `>` are nesting and count as text. */
const BLANK = /^(?:(?: {0,3}>){0,8}[ \t]*)$/;
const HEADING = /^ {0,3}#{1,6}(?:[ \t]|$)/;
/** A list item with text: its indentation, its marker, the number in it and the gap after it. */
const ITEM = /^( *)([-+*]|(\d{1,9})([.)]))([ \t]+)\S/;
/** A fence at the left edge: no list or quote can hold it. */
const FENCE = /^(?:(`{3,})([^`]*)|(~{3,})(.*))$/;
/** After one of these a line that looks like a fence or a table may be none. */
const DOUBT = /^[\s>*+\-\d.)]*(?:<|```|~~~)/;
/** The line under a table's head, at the left edge; the parser takes no blank after the last bar. */
const DELIMITER = /^\|(?:[ \t]*:?-+:?[ \t]*\|)+$/;

/** Whether a line closes an HTML block. */
type Closes = (line: string) => boolean;

const holds =
  (end: string): Closes =>
  (line) =>
    line.includes(end);

/**
 * A block of HTML that blank lines do not close (CommonMark), each with what closes it. This
 * follows the Markdown parser and filters nothing: a comment goes on behind `--!>`, where a
 * browser would end it.
 */
const HTML_BLOCKS: readonly [RegExp, Closes][] = (
  [
    [
      "(?:pre|script|style|textarea)(?![a-z0-9-])",
      (line) => /<\/(?:pre|script|style|textarea)>/i.test(line),
    ],
    ["!--", holds("-->")],
    ["\\?", holds("?>")],
    ["!\\[CDATA\\[", holds("]]>")],
    ["![a-z]", holds(">")],
  ] satisfies [string, Closes][]
).map(([open, closes]) => [new RegExp(`^[\\s>*+\\-\\d.)]*<${open}`, "i"), closes]);

/** What closes the HTML block that `line` opens and leaves open, or null. */
function openHtml(line: string): Closes | null {
  const closes = HTML_BLOCKS.find(([open]) => open.test(line))?.[1];
  return closes === undefined || closes(line) ? null : closes;
}

/** How many bars a line between bars has; 0 for any other line and with an escape in it. */
function cells(line: string): number {
  if (!line.startsWith("|") || !line.trimEnd().endsWith("|") || line.includes("\\")) return 0;
  return line.split("|").length - 1;
}

/** Code of these is skipped: its own parser does not have the cost, Markdown's does. */
function plainCode(info: string): boolean {
  const name = /\S*/.exec(info.trim())?.[0] ?? "";
  return LanguageDescription.matchLanguageName(languages, name, true)?.name !== "Markdown";
}

/** The list item of the line before, when that line certainly is one. */
interface Item {
  indent: number;
  /** The column its text starts in, where a child begins; null behind a tab. */
  content: number | null;
  /** `.` or `)` of a numbered one. */
  delimiter: string | undefined;
}

/**
 * Whether `line` certainly is a list item, so a block of its own even right below `before`
 * (CommonMark). `first`: the line follows a blank one.
 */
function itemOf(line: string, before: Item | null, first: boolean): Item | null {
  const found = ITEM.exec(line);
  if (found === null) return null;
  const [, space = "", marker = "", number, delimiter, gap = ""] = found;
  const indent = space.length;
  // Behind more than four blanks the text is code and counts from the first of them.
  const content = gap.includes("\t")
    ? null
    : indent + marker.length + (gap.length > 4 ? 1 : gap.length);
  // A number other than 1 opens no list below a paragraph; it goes on one only right below.
  const opens = number === undefined || number === "1";
  const top = indent <= 3 && (opens || first);
  // A sibling or a child. Between the two the line only goes on in the text of `before`.
  const next =
    before !== null &&
    (indent === before.indent ||
      (before.content !== null && indent >= before.content && indent <= before.content + 3)) &&
    (opens || (indent === before.indent && delimiter === before.delimiter));
  return top || next ? { indent, content, delimiter } : null;
}

/**
 * Whether one paragraph of `lines` is past the limits, taken at `share` of their size: a note
 * already shown plain gets its formatting back only well below them, so it does not flicker at
 * the edge. Where in doubt whether a line starts a new paragraph, it does not.
 */
export function heavyParagraph(lines: Iterable<string>, share = 1): boolean {
  let marks = 0;
  let length = 0;
  let fence: string | null = null;
  let trusted = true;
  let first = true;
  let item: Item | null = null;
  /** The bars of a line that may head a table. */
  let head = 0;
  /** Inside a table: each of its rows starts anew, but the parser reads all of them in one step. */
  let table = false;
  /** The squares of the lengths and of the marks of its rows, added up. */
  let rowLengths = 0;
  let rowMarks = 0;
  /** Inside an HTML block, what closes it. */
  let html: Closes | null = null;
  const start = () => {
    marks = 0;
    length = 0;
  };
  for (const line of lines) {
    if (fence !== null) {
      const close = /^ {0,3}(`{3,}|~{3,})[ \t]*$/.exec(line)?.[1];
      if (close !== undefined && close.startsWith(fence)) fence = null;
      continue;
    }
    const open = trusted ? FENCE.exec(line) : null;
    if (open !== null && plainCode(open[2] ?? open[4] ?? "")) {
      fence = open[1] ?? open[3] ?? null;
      item = null;
      head = 0;
      table = false;
      start();
      continue;
    }
    if (DOUBT.test(line)) trusted = false;
    const inHtml: boolean = html !== null;
    if (html === null) html = openHtml(line);
    else if (html(line)) html = null;
    if (!inHtml && BLANK.test(line)) {
      first = true;
      item = null;
      head = 0;
      table = false;
      start();
      continue;
    }
    table =
      (table && line.startsWith("|")) || (head > 0 && DELIMITER.test(line) && cells(line) === head);
    head = first && trusted ? cells(line) : 0;
    item = itemOf(line, item, first);
    if (!inHtml && (table || item !== null || HEADING.test(line))) start();
    first = false;
    const found = line.match(MARKS)?.length ?? 0;
    marks += found;
    length += line.length + 1;
    if (marks > MAX_MARKS * share || length > MAX_LENGTH * share) return true;
    rowLengths = table ? rowLengths + line.length ** 2 : 0;
    rowMarks = table ? rowMarks + found ** 2 : 0;
    if (rowLengths > (MAX_LENGTH * share) ** 2 || rowMarks > (MAX_MARKS * share) ** 2) return true;
  }
  return false;
}
