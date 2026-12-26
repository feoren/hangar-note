// Repeating tasks and what the editor writes for times and repeats (ADR 0046). Ticking a repeating
// task keeps the ticked line without its repeat word and writes the same task open above it with
// the next date. The core holds the same rules (`crates/hangar-note-core/src/recur.rs`), and both
// test suites read `src/repeat.cases.json`. Pure functions.

import {
  addDays,
  daysIn,
  isoOf,
  lineDue,
  parseIso,
  ruleWord,
  stripDue,
  weekdayOf,
  type Repeat,
  type Rule,
} from "./dueDates";
import { forEachLine, taskMarkOffset, tickedMarkOffsets, toggleTaskAtLine } from "./noteText";

/**
 * The next date of a series due on `date`, ticked on `today`: the first one after both, and the
 * rule to write beside it. A series keeps its day of the month: where a month is too short, its
 * last day stands in and the word remembers the day. `null` past the year 9999.
 */
export function nextDate(
  date: string,
  { repeat, day: wanted }: Rule,
  today: string,
): { date: string; rule: Rule } | null {
  const due = parseIso(date);
  const now = parseIso(today);
  if (due === null || now === null) return null;
  const anchor =
    wanted !== null && wanted > due.day && due.day === daysIn(due.year, due.month)
      ? wanted
      : due.day;
  const after = date > today ? date : today;
  const plain = (next: string) => ({ date: next, rule: { repeat, day: null } });
  // Past 9999 the arithmetic gives years of five digits, which are no dates here.
  const bounded = (next: string) => (parseIso(next) === null ? null : plain(next));
  if (repeat === "daily") return after >= "9999-12-31" ? null : bounded(addDays(after, 1));
  if (repeat === "weekdays") {
    if (after >= "9999-12-31") return null;
    let next = addDays(after, 1);
    while (weekdayOf(next) === 0 || weekdayOf(next) === 6) next = addDays(next, 1);
    return bounded(next);
  }
  if (repeat === "weekly") {
    let next = date;
    while (next <= after) {
      if (next > "9999-12-24") return null;
      next = addDays(next, 7);
    }
    return plain(next);
  }
  const step = repeat === "monthly" ? 1 : 12;
  const start = due.year * 12 + due.month - 1;
  const gone = Math.max(0, Math.floor((now.year * 12 + now.month - 1 - start) / step));
  for (let count = Math.max(gone, 1); count <= gone + 2; count += 1) {
    const at = start + count * step;
    const year = Math.floor(at / 12);
    const month = (at % 12) + 1;
    if (year > 9999) return null;
    const day = Math.min(anchor, daysIn(year, month));
    const next = isoOf(year, month, day);
    if (next > after) {
      return { date: next, rule: { repeat, day: day < anchor ? anchor : null } };
    }
  }
  return null;
}

// ---- The text -----------------------------------------------------------------------------------

function indent(line: string): number {
  return line.length - line.replace(/^[ \t]+/, "").length;
}

/** What names a task apart from when it is due: its words without date, time and repeat word. */
function bare(line: string): string | null {
  const box = taskMarkOffset(line);
  if (box === null) return null;
  return stripDue(line.slice(box + 2))
    .trim()
    .replace(/\s+/g, " ");
}

/** The last task-level line of one indentation, as a later line of the same one sees it. */
interface Above {
  level: number;
  name: string | null;
  /** A later line of this name and level belongs to a series. */
  series: boolean;
}

/**
 * The indices of `lines` that hold a finished turn of a series: a ticked task above which, at its
 * own indentation, stands the same task with a repeat word, past finished turns in between. One
 * pass, since a note holds many thousands of lines.
 */
export function pastTurns(lines: readonly string[]): Set<number> {
  const past = new Set<number>();
  // By rising indentation: a blank or less indented line ends what a later one can reach.
  const open: Above[] = [];
  lines.forEach((line, at) => {
    if (line.trim() === "") {
      open.length = 0;
      return;
    }
    const level = indent(line);
    while ((open.at(-1)?.level ?? -1) > level) open.pop();
    const same = open.at(-1)?.level === level ? open.pop() : undefined;
    const name = bare(line);
    const due = lineDue(line);
    const box = taskMarkOffset(line);
    const continues = same !== undefined && same.series && same.name === name;
    const repeats = due !== null && due.repeat !== null;
    const ticked = due !== null && box !== null && line[box] !== " ";
    if (continues && due !== null && !repeats) past.add(at);
    open.push({ level, name, series: repeats || (ticked && continues) });
  });
  return past;
}

/**
 * The boxes "Untick all" unticks: every ticked one but the finished turns of a series, which would
 * come back as second open tasks.
 */
export function untickOffsets(text: string): number[] {
  const past = pastTurns(text.split("\n").map((line) => line.replace(/\r$/, "")));
  // The offsets rise, so the line numbers are counted along.
  let line = 0;
  let end = text.indexOf("\n");
  return tickedMarkOffsets(text).filter((at) => {
    while (end >= 0 && end < at) {
      line += 1;
      end = text.indexOf("\n", end + 1);
    }
    return !past.has(line);
  });
}

function daysBetween(from: string, to: string): number {
  return Math.round((Date.parse(to) - Date.parse(from)) / 86_400_000);
}

/** A task line with its date moved by `days`. */
function shiftDate(line: string, days: number): string {
  const mark = lineDue(line);
  if (mark === null) return line;
  const date = addDays(mark.date, days);
  if (parseIso(date) === null) return line;
  return line.slice(0, mark.dateAt) + date + line.slice(mark.dateAt + 10);
}

export interface Rolled {
  text: string;
  /** The date of the open task written above the ticked one. */
  next: string;
}

/**
 * `text` with the repeating task on line `at` ticked on `today`; `null` when the line is no open
 * task with a date and a repeat word, so ticking it is an ordinary tick. The indented lines below
 * (its subtasks, unticked again, their own dates moved by as many days) go with the new turn.
 */
export function roll(text: string, at: number, today: string): Rolled | null {
  const raw = text.split(/(?<=\n)/);
  const lines = raw.map((line) => line.replace(/\r?\n$/, ""));
  const ending = (index: number) => (raw[index] ?? "").slice((lines[index] ?? "").length);
  // Only a task outside code blocks.
  const tasks = new Map<number, boolean>();
  forEachLine(text, (line, index) => {
    const box = taskMarkOffset(line);
    if (box !== null) tasks.set(index, line[box] !== " ");
  });
  const line = lines[at];
  if (line === undefined || tasks.get(at) !== false) return null;
  const mark = lineDue(line);
  const box = taskMarkOffset(line);
  if (mark === null || mark.repeat === null || box === null) return null;
  const word = mark.repeat;
  const found = nextDate(mark.date, word, today);
  if (found === null) return null;

  // The open task: the same line with the new date and word, from the back.
  const edits = [
    { from: mark.dateAt, to: mark.dateAt + 10, insert: found.date },
    { from: word.from, to: word.to, insert: ruleWord(found.rule) },
  ].sort((a, b) => b.from - a.from);
  const fresh = edits.reduce(
    (left, { from, to, insert }) => left.slice(0, from) + insert + left.slice(to),
    line,
  );

  // The ticked one: without the word and the blank before it.
  let from = word.from;
  while (from > box + 3 && (line[from - 1] === " " || line[from - 1] === "\t")) from -= 1;
  // Right after the box the blank behind the word goes too, or two would stay.
  let to = word.to;
  if (from === box + 3) while (line[to] === " " || line[to] === "\t") to += 1;
  const cut = line.slice(0, from) + line.slice(to);
  const done = `${cut.slice(0, box)}x${cut.slice(box + 1)}`;

  const level = indent(line);
  let end = at + 1;
  let fence: string | null = null;
  while (end < lines.length) {
    const child = lines[end] ?? "";
    if (fence === null && (child.trim() === "" || indent(child) <= level)) break;
    const marker = /^\s*(`{3,}(?![^`]*`)|~{3,})/.exec(child)?.[1];
    if (marker !== undefined) {
      if (fence === null) fence = marker;
      else if (marker[0] === fence[0] && marker.length >= fence.length) fence = null;
    }
    end += 1;
  }
  const eol = ending(at) === "" ? "\n" : ending(at);
  const moved = daysBetween(mark.date, found.date);
  const past = pastTurns(lines);
  const children = lines.slice(at + 1, end).map((child, offset) => {
    const index = at + 1 + offset;
    const inside = taskMarkOffset(child);
    const moves = inside !== null && tasks.has(index) && !past.has(index);
    const next = moves
      ? shiftDate(`${child.slice(0, inside)} ${child.slice(inside + 1)}`, moved)
      : child;
    return next + (ending(index) === "" ? eol : ending(index));
  });
  return {
    next: found.date,
    // The ticked line takes the block's last ending, so the text ends as it did.
    text: [
      ...raw.slice(0, at),
      fresh + eol,
      ...children,
      done + ending(end - 1),
      ...raw.slice(end),
    ].join(""),
  };
}

/**
 * A click on a box: `text` with the task on line `at` ticked or unticked, and the next date when
 * a repeating task got its next turn.
 */
export function tickAtLine(
  text: string,
  at: number,
  today: string,
): { text: string; next: string | null } {
  return roll(text, at, today) ?? { text: toggleTaskAtLine(text, at), next: null };
}

// ---- What the suggestions write ------------------------------------------------------------------

export interface LineEdit {
  line: string;
  /** Where the cursor goes. */
  cursor: number;
}

/** `line` without `from..to` (the typed `@word`) and the blank before it at the end. */
function without(line: string, from: number, to: number): string {
  const after = line.slice(to);
  const before = line.slice(0, from);
  return after.trim() === "" ? before.replace(/(\S)[ \t]+$/, "$1") + after : before + after;
}

/**
 * The line with the typed `@word` (`from..to`) gone and `time` beside the date, in place of the
 * time it had; `null` without an `@` date.
 */
export function setTime(line: string, from: number, to: number, time: string): LineEdit | null {
  const left = without(line, from, to);
  const mark = lineDue(left);
  if (mark === null || left[mark.from] !== "@") return null;
  const dateEnd = mark.dateAt + 10;
  const next = `${left.slice(0, dateEnd)} ${time}${left.slice(mark.to)}`;
  return { line: next, cursor: dateEnd + time.length + 1 };
}

/**
 * The line with the typed `@word` (`from..to`) as the repeat word, in place of the one it had. A
 * task without a date gets `today` first, as a repeat counts only with one.
 */
export function setRepeat(
  line: string,
  from: number,
  to: number,
  repeat: Repeat,
  today: string,
): LineEdit {
  const word = `@${repeat}`;
  const old = lineDue(line.slice(0, from) + line.slice(to))?.repeat;
  const dated = lineDue(line.slice(0, from) + line.slice(to)) !== null;
  const insert = dated ? word : `@${today} ${word}`;
  let before = line.slice(0, from);
  let after = line.slice(to);
  if (old != null) {
    // Its range is in the line without the typed word.
    if (old.from >= from) {
      after = without(after, old.from - from, old.to - from).trimEnd();
    } else {
      before = without(before, old.from, old.to).replace(/[ \t]*$/, " ");
    }
  }
  return { line: before + insert + after, cursor: before.length + insert.length };
}
