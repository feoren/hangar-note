// Text logic of a note: checklists, the excerpt for the list, captured text and the
// formatting toggles. Pure functions; the editor, the preview, the list and the sticky notes use
// them alike. Checklists, excerpt and capture are taken from Hangar's src/noteText.ts
// (MIT, same owner); the toggles are this app's (ADR 0001).

import { withoutCalloutMark } from "./callouts";
import { withoutCutImageLinks, withoutImageLinks } from "./noteImages";
import { isRow, parseTable, splitRow } from "./tables";

/** A Markdown task line: list marker, then `[ ]` or `[x]`. Group 1: everything before the box. */
const TASK_LINE = /^(\s*(?:[-*+]|\d+[.)])\s+)\[([ xX])\](?=\s|$)/;
/** Any list item (bullet or numbered), with or without a task box. */
const LIST_LINE = /^\s*(?:[-*+]|\d+[.)])(?:\s|$)/;

export interface ChecklistProgress {
  done: number;
  total: number;
}

/** Ticked and all task items, outside fenced code blocks. */
export function checklistProgress(text: string): ChecklistProgress {
  let done = 0;
  let total = 0;
  forEachLine(text, (line) => {
    const match = TASK_LINE.exec(line);
    if (!match) return;
    total += 1;
    if (match[2] !== " ") done += 1;
  });
  return { done, total };
}

/**
 * The text as the editor holds it: CodeMirror splits lines at `\r\n`, `\r` and `\n` and keeps
 * only `\n`. A position taken from the raw text (the cursor at its end) would point past the end
 * of a document loaded from a CRLF file, and CodeMirror refuses such a state.
 */
export function editorText(text: string): string {
  return text.replace(/\r\n?/g, "\n");
}

/** Calls `visit` for each line outside fenced code blocks (``` or ~~~), with its index. */
export function forEachLine(text: string, visit: (line: string, index: number) => void): void {
  let fence: string | null = null;
  text.split(/\r?\n/).forEach((line, index) => {
    const marker = /^\s*(`{3,}(?![^`]*`)|~{3,})/.exec(line)?.[1];
    if (marker !== undefined) {
      if (fence === null) fence = marker;
      else if (marker[0] === fence[0] && marker.length >= fence.length) fence = null;
      return;
    }
    if (fence === null) visit(line, index);
  });
}

/** Is line `index` (0-based) a task item outside a code block? */
export function isTaskLine(text: string, index: number): boolean {
  let found = false;
  forEachLine(text, (line, at) => {
    if (at === index && TASK_LINE.test(line)) found = true;
  });
  return found;
}

/**
 * Ticks or unticks the task on line `index` (0-based). Other lines, line endings and the rest of
 * the line stay untouched; a line that is no task returns the text unchanged.
 */
export function toggleTaskAtLine(text: string, index: number): string {
  if (!isTaskLine(text, index)) return text;
  const parts = text.split(/(\r?\n)/);
  // `split` with a capture group keeps the separators at odd positions.
  const position = index * 2;
  const line = parts[position];
  if (line === undefined) return text;
  parts[position] = line.replace(TASK_LINE, (_all, before: string, mark: string) =>
    mark === " " ? `${before}[x]` : `${before}[ ]`,
  );
  return parts.join("");
}

/**
 * The offsets in `text` (UTF-16 units) of the mark inside every ticked box (`x` or `X` of `[x]`),
 * outside fenced code blocks, in order. Any indentation and every list marker count, as for
 * `checklistProgress`; line endings stay as they are.
 */
export function tickedMarkOffsets(text: string): number[] {
  const offsets: number[] = [];
  const starts: number[] = [];
  let start = 0;
  for (const line of text.split("\n")) {
    starts.push(start);
    start += line.length + 1;
  }
  forEachLine(text, (line, index) => {
    const match = TASK_LINE.exec(line);
    if (match?.[1] === undefined || match[2] === " ") return;
    offsets.push((starts[index] ?? 0) + match[1].length + 1);
  });
  return offsets;
}

/**
 * Every ticked task unticked (`[x]` and `[X]` become `[ ]`), for "Untick all" in a note's menu.
 * Code blocks, the rest of each line and the line endings stay untouched.
 */
export function untickAll(text: string): string {
  const offsets = tickedMarkOffsets(text);
  if (offsets.length === 0) return text;
  let next = "";
  let last = 0;
  for (const at of offsets) {
    next += `${text.slice(last, at)} `;
    last = at + 1;
  }
  return next + text.slice(last);
}

/** Offset in `line` of the character inside `[ ]`, or `null` if it is no task line. */
export function taskMarkOffset(line: string): number | null {
  const match = TASK_LINE.exec(line);
  return match?.[1] === undefined ? null : match[1].length + 1;
}

export function isListLine(line: string): boolean {
  return LIST_LINE.test(line);
}

/** A link to another note (`[[Title]]`, ADR 0016): the list and the cards show only its title. */
const NOTE_LINK = /\[\[([^[\]\n]+)\]\]/g;

// An alternation, not a class: V8 misses a letter outside the BMP for /[\p{L}]$/u (Node 26).
const WORD_END = /(?:\p{L}|\p{N}|\p{M})$/u;
const WORD_START = /^[\p{L}\p{N}]/u;

/**
 * Replacer for a run of underscores: kept between two letters or digits, where it belongs to the
 * word (archived_at), dropped at a word's edge, where it is an emphasis marker (CommonMark). The
 * neighbours are read as two UTF-16 units, so a letter outside the BMP counts as one code point.
 * No lookbehind: WebKit before Safari 16.4 (macOS 13.0 to 13.2) rejects it at parse time.
 */
function keepIntrawordUnderscores(run: string, offset: number, line: string): string {
  const end = offset + run.length;
  const inWord =
    WORD_END.test(line.slice(Math.max(0, offset - 2), offset)) &&
    WORD_START.test(line.slice(end, end + 2));
  return inWord ? run : "";
}

/** Longest excerpt below the title in the list. */
export const EXCERPT_LENGTH = 120;

/** Between two lines of the excerpt when one of them is a list item or a checklist entry. */
export const EXCERPT_ITEM_SEPARATOR = " · ";

function cutExcerpt(text: string): string {
  const chars = Array.from(text);
  return chars.length > EXCERPT_LENGTH
    ? `${chars
        .slice(0, EXCERPT_LENGTH - 1)
        .join("")
        .trimEnd()}…`
    : text;
}

/**
 * What each line of a table reads as in a list or on a card, by line index: its filled cells, set
 * apart as list items are, and `""` for the delimiter row. Lines of code keep their bars.
 */
function tableRows(lines: readonly string[]): ReadonlyMap<number, string> {
  const rows = new Map<number, string>();
  let fence: string | null = null;
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index] ?? "";
    const marker = /^\s*(`{3,}(?![^`]*`)|~{3,})/.exec(line)?.[1];
    if (marker !== undefined) {
      if (fence === null) fence = marker;
      else if (marker.startsWith(fence)) fence = null;
    }
    if (fence !== null || parseTable([line, lines[index + 1] ?? ""]) === null) continue;
    const start = index;
    for (; index < lines.length && isRow(lines[index] ?? ""); index += 1) {
      const delimiter = index === start + 1;
      const cells = delimiter ? [] : splitRow(lines[index] ?? "").filter((cell) => cell !== "");
      rows.set(index, cells.join(EXCERPT_ITEM_SEPARATOR).replace(/\\\|/g, "|"));
    }
    index -= 1;
  }
  return rows;
}

/** The lines with text as the list shows them: plain, without the one that names the note. */
function plainLines(text: string, title: string): { item: boolean; text: string }[] {
  const raws = text.split(/\r?\n/);
  const tables = tableRows(raws);
  const lines = raws
    .map((source, index) => ({ raw: tables.get(index) ?? source, row: tables.has(index) }))
    .map(({ raw, row }) => ({
      item: row || isListLine(raw),
      text: withoutImageLinks(withoutCalloutMark(raw))
        .replace(/^\s*(?:#{1,6}\s+|>\s*|[-*+]\s+(?:\[[ xX]\]\s+)?|\d+[.)]\s+)*/, "")
        .replace(/^(`{3,}(?![^`]*`)|~{3,}).*$/, "")
        .replace(NOTE_LINK, "$1")
        .replace(/[*`~]+/g, "")
        .replace(/_+/g, keepIntrawordUnderscores)
        .replace(/\s+/g, " ")
        .trim(),
    }))
    .filter((line) => line.text !== "" && !/^[-=#>|]+$/.test(line.text));
  if (lines[0] !== undefined && lines[0].text.toLowerCase() === title.trim().toLowerCase()) {
    lines.shift();
  }
  return lines;
}

/** The first `count` lines of the content for a list with room for them, each plain and cut. */
export function noteLines(text: string, title: string, count: number): string[] {
  return plainLines(text, title)
    .slice(0, count)
    .map((line) => cutExcerpt(line.text));
}

/**
 * Preview text for the list: the content without the first line that names the note, without
 * Markdown characters, whitespace collapsed, at most EXCERPT_LENGTH characters. List items and
 * checklist entries are set apart by EXCERPT_ITEM_SEPARATOR, so a checklist does not read as one
 * long sentence; lines of prose run on with a space.
 */
export function noteExcerpt(text: string, title: string): string {
  const lines = plainLines(text, title);
  const joined = lines
    .map((line, index) => {
      const before = lines[index - 1];
      if (before === undefined) return line.text;
      return (line.item || before.item ? EXCERPT_ITEM_SEPARATOR : " ") + line.text;
    })
    .join("");
  return cutExcerpt(joined);
}

/** `|---|:-:|` in a line. */
const DELIMITER_RUN = /\|(?:\s*:?-{3,}:?\s*\|)+/g;

/**
 * A search hit is one line, so a table in it shows by its delimiter row or by two rows meeting
 * (`| a | | b |`): its cells are then set apart, and other text with a bar stays as it is.
 */
function withoutTableBars(excerpt: string): string {
  const rows = /\|[^|]*[^|\s][^|]*\|\s+\|\s[^|]*\|/;
  if (excerpt.search(DELIMITER_RUN) < 0 && !rows.test(excerpt)) return excerpt;
  return excerpt
    .replace(DELIMITER_RUN, "|")
    .split(/(?<!\\)\|/)
    .map((cell) => cell.trim())
    .filter((cell) => cell !== "")
    .join(EXCERPT_ITEM_SEPARATOR)
    .replace(/\\\|/g, "|");
}

/**
 * A search hit's excerpt as plain text (ADR 0017). The backend's excerpt is already one line, so
 * Markdown sits in the middle of it: headings (`#` to `######`), list and task marks (`-`, `*`,
 * `+`, `[ ]`, `[x]`), quotes, emphasis (`**`, `*`, `_` at a word's edge, `` ` ``, `~~`) go
 * wherever they stand as marks, `[[Link]]` reads `Link`. A number goes only with a task box: in
 * one line a list number reads like a date ("am 3. Dezember"), so it stays. A leading title the
 * note repeats is dropped; the ellipses of a cut excerpt stay. An image reads as its alternative
 * text, never as its address.
 */
export function plainExcerpt(excerpt: string, title: string): string {
  const plain = withoutTableBars(withoutCutImageLinks(excerpt))
    .replace(NOTE_LINK, "$1")
    .replace(/(^|\s)#{1,6}(?=\s|$)/g, "$1")
    .replace(/(^|\s)(?:[-*+]|\d{1,3}[.)])\s+\[[ xX]\](?=\s|$)/g, "$1")
    .replace(/(^|\s)[-*+>](?=\s)/g, "$1")
    .replace(/~~|\*+|`+/g, "")
    .replace(/_+/g, keepIntrawordUnderscores)
    .replace(/\s+/g, " ")
    .trim();
  const name = title.trim();
  if (name !== "" && plain.toLowerCase().startsWith(name.toLowerCase())) {
    const rest = plain.slice(name.length);
    // A table right below the title leaves its separator in front.
    if (rest === "" || rest.startsWith(" ")) return rest.replace(/^\s*(?:·\s+)?/, "").trim();
  }
  return plain;
}

/**
 * The content of a fenced code block (` ``` ` or `~~~`) as the copy button of a code block takes
 * it: `block` holds the block's whole lines, from its opening fence to its closing one (or to the
 * end of the note when none closes it). The fence lines go; inside, as CommonMark has it, up to as
 * many leading spaces as the opening fence was indented by. Text that does not start with a fence
 * comes back as it is.
 */
export function fencedBody(block: string): string {
  const lines = block.split(/\r?\n/);
  const opening = /^( {0,3})(`{3,}|~{3,})/.exec(lines[0] ?? "");
  if (opening?.[1] === undefined || opening[2] === undefined) return block;
  const indent = opening[1].length;
  const marker = opening[2];
  const body = lines.slice(1);
  const last = body.at(-1);
  if (last !== undefined) {
    const closing = /^ {0,3}(`{3,}|~{3,})\s*$/.exec(last)?.[1];
    if (closing !== undefined && closing[0] === marker[0] && closing.length >= marker.length) {
      body.pop();
    }
  }
  return body.map((line) => line.replace(new RegExp(`^ {0,${String(indent)}}`), "")).join("\n");
}

/** A code fence that does not occur in `text`, so the captured output cannot end it early. */
function fenceFor(text: string): string {
  let fence = "```";
  while (text.includes(fence)) fence += "`";
  return fence;
}

/** C0 and C1 controls, DEL, line and paragraph separators. */
// eslint-disable-next-line no-control-regex -- control characters are exactly the target here.
const HEADING_BREAKERS = new RegExp("[\u0000-\u001f\u007f-\u009f\u2028\u2029]", "g");

/**
 * A session title as plain text inside the italic heading: the program sets the title (OSC 0
 * and 2), so control characters and line breaks become spaces and Markdown characters are
 * escaped. Otherwise a title could end the heading or add lines to the note.
 */
function headingText(source: string): string {
  return source
    .replace(HEADING_BREAKERS, " ")
    .replace(/\s+/g, " ")
    .trim()
    .replace(/[\\_*`~[\]]/g, "\\$&");
}

/**
 * Adds terminal output at the end of a note: a line with time and source, then the text as a
 * code block (spacing and symbols of terminal output stay as they are). `existing` may be empty.
 */
export function appendCapture(
  existing: string,
  captured: string,
  stamp: string,
  source: string,
  compose: (stamp: string, label: string) => string = (time, label) => `${time} · ${label}`,
): string {
  const body = captured.replace(/\r\n?/g, "\n").replace(/\s+$/, "");
  const fence = fenceFor(body);
  const label = headingText(source);
  const heading = label === "" ? `_${stamp}_` : `_${compose(stamp, label)}_`;
  const block = `${heading}\n\n${fence}\n${body}\n${fence}\n`;
  const trimmed = existing.replace(/\s+$/, "");
  return trimmed === "" ? block : `${trimmed}\n\n${block}`;
}

export interface TextEdit {
  from: number;
  to: number;
  insert: string;
  /** The selection afterwards. */
  selection: { anchor: number; head: number };
}

/**
 * Wraps the selection in `mark` (`**`, `*`, `~~`) or removes the mark when it already surrounds
 * it. Without a selection the marks are inserted with the cursor between them.
 */
export function toggleWrap(text: string, from: number, to: number, mark: string): TextEdit {
  const before = text.slice(Math.max(0, from - mark.length), from);
  const after = text.slice(to, to + mark.length);
  const inner = text.slice(from, to);
  if (before === mark && after === mark) {
    return {
      from: from - mark.length,
      to: to + mark.length,
      insert: inner,
      selection: { anchor: from - mark.length, head: to - mark.length },
    };
  }
  if (inner.length >= 2 * mark.length && inner.startsWith(mark) && inner.endsWith(mark)) {
    const stripped = inner.slice(mark.length, inner.length - mark.length);
    return {
      from,
      to,
      insert: stripped,
      selection: { anchor: from, head: from + stripped.length },
    };
  }
  return {
    from,
    to,
    insert: `${mark}${inner}${mark}`,
    selection: { anchor: from + mark.length, head: to + mark.length },
  };
}

/** What a line can be turned into as a whole. */
export type LineKind = "heading" | "bullet" | "task";

/** The indent of a line with its quote marks; what turns the line into something comes after. */
const LINE_PREFIX = /^((?:\s*>)*\s*)(?:[-*+]\s+(?:\[[ xX]\]\s+)?)?(?:#{1,6}\s+)?/;
const LINE_KINDS: Readonly<Record<LineKind, { has: RegExp; prefix: string }>> = {
  // The second level: the first one is the note's own title.
  heading: { has: /^(?:\s*>)*\s*#{1,6}\s/, prefix: "## " },
  bullet: { has: /^(?:\s*>)*\s*[-*+]\s+(?!\[[ xX]\]\s)/, prefix: "- " },
  task: { has: /^(?:\s*>)*\s*[-*+]\s+\[[ xX]\]\s/, prefix: "- [ ] " },
};

/** Nothing on it but perhaps quote marks. */
const isBlank = (line: string) => /^[\s>]*$/.test(line);

/** Whether every line with text is of that kind already; blank lines do not count. */
export function hasLinePrefix(lines: readonly string[], kind: LineKind): boolean {
  const written = lines.filter((line) => !isBlank(line));
  return written.length > 0 && written.every((line) => LINE_KINDS[kind].has.test(line));
}

/** Where the text of a line starts, after its list, task, heading or quote mark. */
export function textStart(line: string): number {
  return (
    /^\s*(?:>\s*)*(?:(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?)?(?:#{1,6}\s+)?/.exec(line)?.[0]
      .length ?? 0
  );
}

/**
 * Turns the lines into headings (`## `), bullets (`- `) or checklist items (`- [ ] `), or removes
 * that prefix when every line already has it. A line is one of them at a time; one that is it
 * already and a blank line among others stay as they are, and a quote stays a quote. Returns the new lines.
 */
export function toggleLinePrefix(lines: readonly string[], kind: LineKind): string[] {
  const { has, prefix } = LINE_KINDS[kind];
  const remove = hasLinePrefix(lines, kind);
  const allBlank = lines.every(isBlank);
  return lines.map((line) => {
    if (isBlank(line) && !allBlank) return line;
    if (!remove && has.test(line)) return line;
    const match = LINE_PREFIX.exec(line);
    const indent = match?.[1] ?? "";
    const rest = line.slice(match?.[0].length ?? 0);
    return remove ? `${indent}${rest}` : `${indent}${prefix}${rest}`;
  });
}

/** Most lines a card of the "paper" look shows; the rest fades out under them. */
export const CARD_LINES = 8;

/** One line of a card's content, as the "paper" look draws it. */
export type CardLine =
  | { kind: "heading" | "text"; text: string }
  | { kind: "bullet"; text: string; marker: string }
  /** `line` is the 0-based line in the note's text, `source` that line as it was read. */
  | { kind: "task"; text: string; done: boolean; line: number; source: string };

/** Markdown marks off a line's text, as the excerpt does. */
function plainText(text: string): string {
  return withoutImageLinks(text)
    .replace(NOTE_LINK, "$1")
    .replace(/[*_`~]+/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

/**
 * The first lines of a note for its card: headings, list items and checklist items (which can be
 * ticked on the card) and prose, without the first line when it is the title, without fenced code
 * and blank lines, at most `max` lines. Each task keeps its line and its text as read, so a tick
 * can check that the line is still the same before it writes.
 */
export function cardLines(text: string, title: string, max = CARD_LINES): CardLine[] {
  const result: CardLine[] = [];
  let first = true;
  const tables = tableRows(text.split(/\r?\n/));
  forEachLine(text, (raw, line) => {
    const row = tables.get(line);
    const source = row ?? withoutCalloutMark(raw);
    if (result.length >= max || source.trim() === "") return;
    const isFirst = first;
    first = false;
    const task = TASK_LINE.exec(source);
    if (task) {
      result.push({
        kind: "task",
        text: plainText(source.slice(task[0].length)),
        done: task[2] !== " ",
        line,
        source,
      });
      return;
    }
    const heading = /^\s*#{1,6}\s+(.*)$/.exec(source);
    if (heading) {
      const value = plainText(heading[1] ?? "");
      if (isFirst && value.toLowerCase() === title.trim().toLowerCase()) return;
      if (value !== "") result.push({ kind: "heading", text: value });
      return;
    }
    const bullet = /^\s*([-*+]|\d+[.)])\s+(.*)$/.exec(source);
    if (bullet) {
      const marker = bullet[1] ?? "-";
      result.push({
        kind: "bullet",
        text: plainText(bullet[2] ?? ""),
        marker: /^\d/.test(marker) ? marker : "•",
      });
      return;
    }
    const value = plainText(source.replace(/^\s*>\s*/, ""));
    if (value === "" || /^[-=#>|]+$/.test(value)) return;
    if (isFirst && value.toLowerCase() === title.trim().toLowerCase()) return;
    result.push({ kind: "text", text: value });
  });
  return result;
}
