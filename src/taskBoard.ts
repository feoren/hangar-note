// The task board of a note (ADR 0077): its tasks as cards in three columns, and what a change on
// the board writes into the text. The text is the only place anything is kept: "in progress" is
// the word `#doing` in an open task's line, written at its end. Pure.

import { lineDue, stripDue, type DueMark } from "./dueDates";
import { codeSpans } from "./links";
import { taskMarkOffset, toggleTaskAtLine } from "./noteText";
import { tickAtLine } from "./recur";

export const COLUMNS = ["open", "doing", "done"] as const;
export type Column = (typeof COLUMNS)[number];

export interface Subtask {
  line: number;
  done: boolean;
  title: string;
  due: DueMark | null;
}

export interface Card extends Subtask {
  column: Column;
  /** The task's words as written, without box and `#doing`: what editing shows. */
  raw: string;
  subtasks: Subtask[];
}

const DOING = "#doing";
const LIST_ITEM = /^([ \t]*)(?:[-*+]|\d+[.)])(?:[ \t]|$)/;

/** The lines of `text` with their ends, so a change leaves every other byte alone. */
function split(text: string): { lines: string[]; ends: string[] } {
  const raw = text.split(/(?<=\n)/);
  const lines = raw.map((line) => line.replace(/\r?\n$/, ""));
  return { lines, ends: raw.map((line, at) => line.slice(lines[at]?.length ?? 0)) };
}

function join({ lines, ends }: { lines: string[]; ends: string[] }): string {
  return lines.map((line, at) => line + (ends[at] ?? "")).join("");
}

const blank = (char: string | undefined) => char === undefined || char === " " || char === "\t";

/**
 * `line` without every `#doing` that is a word of its own outside inline code, each with the
 * blanks before it. One pass: a pattern over runs of blanks takes seconds on a long one.
 */
function withoutDoing(line: string): string {
  const spans = codeSpans(line);
  let span = 0;
  let kept = "";
  let last = 0;
  for (let at = line.indexOf(DOING); at >= 0; at = line.indexOf(DOING, at + DOING.length)) {
    let end = at + DOING.length;
    if (!blank(line[at - 1]) || !blank(line[end])) continue;
    while ((spans[span]?.[1] ?? Infinity) <= at) span += 1;
    if (at >= (spans[span]?.[0] ?? Infinity)) continue;
    let from = at;
    while (from > last && blank(line[from - 1])) from -= 1;
    if (from === 0) while (end < line.length && blank(line[end])) end += 1;
    kept += line.slice(last, from);
    last = end;
  }
  return kept + line.slice(last);
}

const width = (indent: string) => indent.replaceAll("\t", "    ").length;

function parseTask(line: string, at: number) {
  const box = taskMarkOffset(line);
  if (box === null) return null;
  const words = line.slice(box + 2).trim();
  const done = line[box] !== " ";
  const raw = withoutDoing(words);
  return {
    line: at,
    done,
    raw,
    doing: raw !== words,
    title: stripDue(raw),
    due: lineDue(`- [ ] ${raw}`),
  };
}

/** The cards of `text`: its tasks outside code, those under a task as that card's subtasks. */
export function cardsOf(text: string): Card[] {
  const { lines } = split(text);
  const cards: Card[] = [];
  /** The list items the line lies in, outermost first. */
  let open: { indent: number; card: Card | null }[] = [];
  let fence: string | null = null;
  lines.forEach((line, at) => {
    const mark = /^[ \t]*(`{3,}(?![^`]*`)|~{3,})/.exec(line)?.[1];
    if (fence !== null) {
      if (mark?.startsWith(fence) === true) fence = null;
      return;
    }
    if (mark !== undefined) {
      fence = mark;
      return;
    }
    const item = LIST_ITEM.exec(line);
    if (item === null) {
      // A line at the margin ends the list; an empty or indented one belongs to it.
      if (/^\S/.test(line)) open = [];
      return;
    }
    const indent = width(item[1] ?? "");
    open = open.filter((each) => each.indent < indent);
    const parent = open.find((each) => each.card !== null)?.card ?? null;
    const task = parseTask(line, at);
    let card: Card | null = null;
    if (task !== null) {
      const { doing, raw, ...rest } = task;
      if (parent !== null) {
        parent.subtasks.push(rest);
      } else {
        const column: Column = rest.done ? "done" : doing ? "doing" : "open";
        card = { ...rest, raw, column, subtasks: [] };
        cards.push(card);
      }
    }
    open.push({ indent, card });
  });
  return cards;
}

/** The line with `#doing` at its end, or without it. */
function withDoing(line: string, doing: boolean): string {
  const bare = withoutDoing(line);
  return doing ? `${bare.trimEnd()} #doing` : bare;
}

function changeLine(text: string, at: number, change: (line: string) => string): string {
  const parts = split(text);
  const line = parts.lines[at];
  if (line === undefined) return text;
  parts.lines[at] = change(line);
  return join(parts);
}

/**
 * `text` with the card on line `at` in `column`; `next` is the date a repeating task got its next
 * turn on. The same text when nothing is to change.
 */
export function moveCard(
  text: string,
  at: number,
  column: Column,
  today: string,
): { text: string; next: string | null } {
  const card = cardsOf(text).find((each) => each.line === at);
  if (card === undefined || card.column === column) return { text, next: null };
  const unticked = card.done ? toggleTaskAtLine(text, at) : text;
  const bare = changeLine(unticked, at, (line) => withDoing(line, column === "doing"));
  return column === "done" ? tickAtLine(bare, at, today) : { text: bare, next: null };
}

/** A click on a subtask's box. */
export function tickSubtask(text: string, at: number, today: string) {
  return tickAtLine(text, at, today);
}

/** The card's words replaced; box, indent and column stay. Empty words change nothing. */
export function editCard(text: string, at: number, words: string): string {
  const card = cardsOf(text).find((each) => each.line === at);
  const clean = withoutDoing(words.replace(/\s+/g, " ").trim());
  if (card === undefined || clean === "" || clean === card.raw) return text;
  return changeLine(text, at, (line) => {
    const box = taskMarkOffset(line) ?? 0;
    return withDoing(`${line.slice(0, box + 2)} ${clean}`, card.column === "doing");
  });
}

/**
 * A new card at the end of `column`: after the last card's lines, else at the end of the text,
 * with the last card's list marker. Empty words change nothing.
 */
export function addCard(text: string, column: Column, words: string): string {
  const clean = withoutDoing(words.replace(/\s+/g, " ").trim());
  if (clean === "") return text;
  const parts = text === "" ? { lines: [], ends: [] } : split(text);
  const last = cardsOf(text).at(-1);
  const end = parts.ends.find((each) => each !== "") ?? "\n";
  const before = last === undefined ? "" : (parts.lines[last.line] ?? "");
  const marker = /^[ \t]*(?:[-*+]|\d+[.)])/.exec(before)?.[0] ?? "-";
  const numbered = /^([ \t]*)(\d+)([.)])$/.exec(marker);
  const bullet = numbered
    ? `${numbered[1] ?? ""}${String(Number(numbered[2]) + 1)}${numbered[3] ?? "."}`
    : marker;
  const line = withDoing(
    `${bullet} [${column === "done" ? "x" : " "}] ${clean}`,
    column === "doing",
  );
  let at: number;
  if (last === undefined) {
    at = parts.lines.length;
  } else {
    // Past the card's own indented lines.
    const depth = width(/^[ \t]*/.exec(before)?.[0] ?? "");
    at = last.line + 1;
    while (at < parts.lines.length) {
      const next = parts.lines[at] ?? "";
      if (next.trim() === "" || width(/^[ \t]*/.exec(next)?.[0] ?? "") <= depth) break;
      at += 1;
    }
  }
  const previous = parts.lines[at - 1];
  // A last line without an end stays without one: the new line takes its place there.
  const unended = previous !== undefined && parts.ends[at - 1] === "";
  if (unended) parts.ends[at - 1] = end;
  const added = [line];
  // A first task is a list of its own: an empty line keeps it off the paragraph before it.
  if (last === undefined && previous !== undefined && previous.trim() !== "") added.unshift("");
  const ends = added.map(() => end);
  if (unended || text === "") ends[ends.length - 1] = "";
  parts.lines.splice(at, 0, ...added);
  parts.ends.splice(at, 0, ...ends);
  return join(parts);
}
