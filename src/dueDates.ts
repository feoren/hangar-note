// A task's due date (ADR 0036): `@YYYY-MM-DD` as a word of its own in a task line, or the Obsidian
// Tasks form (the calendar emoji U+1F4C5, an optional variation selector, white space, the date),
// which is only ever read, never written. Pure functions; the editor, the preview and the list of
// open tasks use them. The core holds the same rule (`crates/hangar-note-core/src/tasks.rs`,
// `due_date`), and both test suites read `src/dueDates.cases.json`, so the editor and the list
// cannot disagree about which line has a date:
//
// - Only a task line has a date, a ticked one too; the date must exist in the calendar (year 1 to
//   9999). White space (space or tab) or the text's edge stands on both sides of `@date`; after the
//   Obsidian form's date too. A date inside an inline code span does not count.
// - With several dates the last one counts. No time, no repeat, no reminder (ADR 0001).
//
// Days are plain `YYYY-MM-DD` strings and are counted in whole days on the UTC calendar, so a
// change between summer and winter time never moves one. "Today" is the local day of the machine.

import { codeSpans } from "./links";
import { detectLanguage, type Language, type Translate } from "./i18n";
import { taskMarkOffset } from "./noteText";

/** A day's year, month and day. */
export interface Ymd {
  year: number;
  month: number;
  day: number;
}

/** The date a task line holds and the range of the token it came from, in the line's UTF-16 units. */
export interface DueMark {
  date: string;
  from: number;
  to: number;
}

const ISO = /^(\d{4})-(\d{2})-(\d{2})$/;
const CALENDAR = "\u{1F4C5}";
const VARIATION_SELECTOR = "\uFE0F";
const DAY_MS = 86_400_000;

function blank(char: string | undefined): boolean {
  return char === " " || char === "\t";
}

function daysIn(year: number, month: number): number {
  if (month === 2) return year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0) ? 29 : 28;
  return [4, 6, 9, 11].includes(month) ? 30 : 31;
}

/** The parts of a calendar day written `YYYY-MM-DD`, `null` for anything else or a day that does not exist. */
export function parseIso(text: string): Ymd | null {
  const match = ISO.exec(text);
  if (match === null) return null;
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  if (year < 1 || month < 1 || month > 12 || day < 1 || day > daysIn(year, month)) return null;
  return { year, month, day };
}

/** `YYYY-MM-DD` of the parts, zero padded. */
export function isoOf(year: number, month: number, day: number): string {
  const two = (value: number) => String(value).padStart(2, "0");
  return `${String(year).padStart(4, "0")}-${two(month)}-${two(day)}`;
}

/**
 * The due date of a note's line and where its token stands; `null` when the line is no task or
 * holds no valid date. The last valid one counts.
 */
export function lineDue(line: string): DueMark | null {
  const box = taskMarkOffset(line);
  if (box === null) return null;
  const spans = codeSpans(line);
  const inCode = (at: number) => spans.some(([from, to]) => at >= from && at < to);
  const dateAt = (mark: number, start: number): DueMark | null => {
    const date = line.slice(start, start + 10);
    if (parseIso(date) === null || (start + 10 < line.length && !blank(line[start + 10]))) {
      return null;
    }
    return inCode(mark) ? null : { date, from: mark, to: start + 10 };
  };
  let found: DueMark | null = null;
  // Only the text after the box: its `]` is at `box + 1`.
  for (let at = box + 2; at < line.length; at += 1) {
    if (line[at] === "@" && blank(line[at - 1])) {
      found = dateAt(at, at + 1) ?? found;
    } else if (line.startsWith(CALENDAR, at)) {
      let start = at + CALENDAR.length;
      if (line.startsWith(VARIATION_SELECTOR, start)) start += VARIATION_SELECTOR.length;
      while (blank(line[start])) start += 1;
      found = dateAt(at, start) ?? found;
    }
  }
  return found;
}

/** A task's text as plain words without the date that counts; the rest stays as it is. */
export function stripDue(text: string): string {
  const prefix = "- [ ] ";
  const mark = lineDue(prefix + text);
  if (mark === null) return text;
  const before = text.slice(0, mark.from - prefix.length).trimEnd();
  const after = text.slice(mark.to - prefix.length).trimStart();
  return before === "" || after === "" ? before + after : `${before} ${after}`;
}

// ---- Days -------------------------------------------------------------------------------------

function dayNumber(iso: string): number {
  const parts = parseIso(iso);
  if (parts === null) return Number.NaN;
  return Math.floor(Date.UTC(parts.year, parts.month - 1, parts.day) / DAY_MS);
}

function isoOfDay(day: number): string {
  const date = new Date(day * DAY_MS);
  return isoOf(date.getUTCFullYear(), date.getUTCMonth() + 1, date.getUTCDate());
}

/** The local day of `now`. */
export function localIso(now: Date): string {
  return isoOf(now.getFullYear(), now.getMonth() + 1, now.getDate());
}

/** The day `count` days after (or, negative, before) `iso`. */
export function addDays(iso: string, count: number): string {
  return isoOfDay(dayNumber(iso) + count);
}

/** The weekday of `iso`: 0 for Sunday to 6 for Saturday. */
export function weekdayOf(iso: string): number {
  return (((dayNumber(iso) + 4) % 7) + 7) % 7;
}

/** The first day after `iso` that is `weekday` (0 Sunday to 6 Saturday). */
export function nextWeekday(iso: string, weekday: number): string {
  const ahead = (weekday - weekdayOf(iso) + 7) % 7;
  return addDays(iso, ahead === 0 ? 7 : ahead);
}

/** Milliseconds from `now` to the next local midnight, when the day changes. */
export function msUntilNextDay(now: Date): number {
  const next = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  return next.getTime() - now.getTime();
}

// ---- Weeks and groups ---------------------------------------------------------------------------

/** The day a week starts on: 1 for Monday, 0 for Sunday. */
export type WeekStart = 0 | 1;

/**
 * The first day of the week in the places each language is mostly written (CLDR's week data):
 * Sunday for English, Japanese, Chinese and Portuguese (Brazil), Monday for the rest.
 */
export function weekStartOf(language: Language): WeekStart {
  return language === "en" || language === "ja" || language === "zh" || language === "pt" ? 0 : 1;
}

/** The last day of the week `iso` lies in. */
export function weekEnd(iso: string, start: WeekStart): string {
  const passed = (weekdayOf(iso) - start + 7) % 7;
  return addDays(iso, 6 - passed);
}

export type DueBucket = "overdue" | "today" | "week" | "later" | "none";

/** The groups of the list of open tasks, in the order they are shown. */
export const DUE_BUCKETS: readonly DueBucket[] = ["overdue", "today", "week", "later", "none"];

/** Where a task with the due day `due` (or none) belongs on `today`. */
export function dueBucket(due: string | null, today: string, start: WeekStart): DueBucket {
  if (due === null) return "none";
  if (due < today) return "overdue";
  if (due === today) return "today";
  return due <= weekEnd(today, start) ? "week" : "later";
}

// ---- Suggestions while typing ---------------------------------------------------------------------

export interface DueSuggestion {
  kind: "today" | "tomorrow" | "nextMonday";
  date: string;
}

/** The days offered after an at sign: today, tomorrow and the next Monday. */
export function dueSuggestions(today: string): DueSuggestion[] {
  return [
    { kind: "today", date: today },
    { kind: "tomorrow", date: addDays(today, 1) },
    { kind: "nextMonday", date: nextWeekday(today, 1) },
  ];
}

/**
 * What was typed after an at sign at the end of `before` (the line up to the cursor): `null`
 * unless the line is a task line and the at sign stands as a word's start after the box, followed
 * only by letters. An address (`me@host`), a name with digits or a date being typed offers
 * nothing.
 */
export function typedDue(before: string): { typed: string } | null {
  if (taskMarkOffset(before) === null) return null;
  const match = /@(\p{L}*)$/u.exec(before);
  if (match?.[1] === undefined) return null;
  const at = match.index;
  const box = taskMarkOffset(before) ?? 0;
  if (at < box + 3 || !blank(before[at - 1])) return null;
  return { typed: match[1] };
}

// ---- Words ------------------------------------------------------------------------------------------

const dayFormats = new Map<string, Intl.DateTimeFormat>();

/** The day short and readable in `language`: weekday, day and month, the year outside this year. */
export function formatDue(iso: string, language: Language, today: string): string {
  const parts = parseIso(iso);
  if (parts === null) return iso;
  const sameYear = parts.year === parseIso(today)?.year;
  const key = `${language}|${String(sameYear)}`;
  let format = dayFormats.get(key);
  if (format === undefined) {
    format = new Intl.DateTimeFormat(language, {
      weekday: "short",
      day: "numeric",
      month: "short",
      ...(sameYear ? {} : { year: "numeric" }),
      timeZone: "UTC",
    });
    dayFormats.set(key, format);
  }
  return format.format(new Date(Date.UTC(parts.year, parts.month - 1, parts.day)));
}

/**
 * The words on a due date's badge: the day short, "Today" and "Tomorrow" in words, and a day that
 * is past says so, so the color is never the only sign.
 */
export function dueLabel(iso: string, today: string, language: Language, t: Translate): string {
  if (iso === today) return t("tasks.due.today");
  if (iso === addDays(today, 1)) return t("tasks.due.tomorrow");
  const date = formatDue(iso, language, today);
  return iso < today ? t("tasks.due.overdue", { date }) : date;
}

// ---- What the editor and the preview need ------------------------------------------------------------

/** The words the editor shows for due dates (ADR 0036): the suggestions and the mark's tooltip. */
export interface EditorDue {
  /** The suggestions' labels. */
  labels: { today: string; tomorrow: string; nextMonday: string; pick: string };
  /** The accessible name of the field for "Pick a date". */
  pickLabel: string;
  /** The tooltip of a date's mark in the text and the preview. */
  title: (iso: string) => string;
  /** A date in words for the preview's badge. */
  format: (iso: string) => string;
}

/** The editor's words in the UI language (the page's `lang`, set from the settings). */
export function editorDue(t: Translate): EditorDue {
  const language = () => detectLanguage(document.documentElement.lang);
  return {
    labels: {
      today: t("tasks.due.today"),
      tomorrow: t("tasks.due.tomorrow"),
      nextMonday: t("tasks.due.nextMonday"),
      pick: t("tasks.due.pick"),
    },
    pickLabel: t("tasks.due.pickLabel"),
    title: (iso) =>
      t("tasks.due.title", { date: formatDue(iso, language(), localIso(new Date())) }),
    format: (iso) => formatDue(iso, language(), localIso(new Date())),
  };
}
