// Putting a note away until a day (ADR 0074): which notes are away or back on a day, and the days
// offered. Days are local calendar dates compared as text, so midnight, clock changes and time
// zones need no arithmetic on hours. Pure.

import type { Snooze } from "./api";
import { weekStartOf } from "./dueDates";
import type { Language } from "./i18n";
import { localDay } from "./templates";

/** Hidden from the list: its day has not come. */
export function isAway(snooze: Snooze | null | undefined, today: string): boolean {
  return snooze != null && snooze.until > today;
}

/** Back, and marked so: from its day until the end of the day it was opened. */
export function isBack(snooze: Snooze | null | undefined, today: string): boolean {
  return snooze != null && snooze.until <= today && (snooze.seen == null || snooze.seen === today);
}

export function awayOrBack(
  snooze: Snooze | null | undefined,
  today: string,
): "away" | "back" | null {
  if (isAway(snooze, today)) return "away";
  return isBack(snooze, today) ? "back" : null;
}

/** The rows the list shows on `today`, those that are back marked. */
export function withoutAway<T extends { snooze?: Snooze | null | undefined }>(
  rows: readonly T[],
  today: string,
): (T & { back: boolean })[] {
  return rows
    .filter((row) => !isAway(row.snooze, today))
    .map((row) => ({ ...row, back: isBack(row.snooze, today) }));
}

export interface SnoozeDays {
  tomorrow: string;
  /** The first day of next week, as the language counts weeks. */
  week: string;
  /** The same date next month, or that month's last day. */
  month: string;
}

export function snoozeDays(now: Date, language: Language): SnoozeDays {
  const year = now.getFullYear();
  const month = now.getMonth();
  const date = now.getDate();
  // Noon, so no clock change moves a date.
  const day = (y: number, m: number, d: number) => localDay(new Date(y, m, d, 12));
  const toWeek = (weekStartOf(language) - now.getDay() + 7) % 7 || 7;
  const lastOfNext = new Date(year, month + 2, 0, 12).getDate();
  return {
    tomorrow: day(year, month, date + 1),
    week: day(year, month, date + toWeek),
    month: day(year, month + 1, Math.min(date, lastOfNext)),
  };
}

/** "Mon, 4 Jan" in the app's language, with the year once it is not the current one. */
export function snoozeDate(day: string, language: Language, today: string): string {
  const [year = 0, month = 1, date = 1] = day.split("-").map(Number);
  return new Intl.DateTimeFormat(language, {
    weekday: "short",
    day: "numeric",
    month: "short",
    ...(day.slice(0, 4) === today.slice(0, 4) ? {} : { year: "numeric" }),
  }).format(new Date(year, month - 1, date, 12));
}
