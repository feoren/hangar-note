// What the "Today" view and the calendar show (ADR 0062), worked out from the open tasks and the
// listed notes. Pure: days are `YYYY-MM-DD` strings, "today" comes in, so midnight and clock
// changes are tested. No page reads or writes anything here.

import { addDays, isoOf, parseIso, weekdayOf, type WeekStart } from "./dueDates";
import type { TaskGroup, TaskItem } from "./openTasks";
import { todayTitle } from "./templates";

/** A task with the note it lies in. */
export interface DueItem {
  group: TaskGroup;
  task: TaskItem;
}

/** By day, then time (a task without one first); `sort` keeps the list's order for the rest. */
function byWhen(a: DueItem, b: DueItem): number {
  const when = ({ task }: DueItem) => `${task.due ?? ""} ${task.time ?? ""}`;
  return when(a).localeCompare(when(b));
}

/** Every task with a date, under its day. */
export function itemsByDay(groups: readonly TaskGroup[]): Map<string, DueItem[]> {
  const days = new Map<string, DueItem[]>();
  for (const group of groups) {
    for (const task of group.tasks) {
      if (task.due === null) continue;
      const items = days.get(task.due) ?? [];
      items.push({ group, task });
      days.set(task.due, items);
    }
  }
  for (const items of days.values()) items.sort(byWhen);
  return days;
}

/** The tasks that are past due and those due today, each by day and time. */
export function todayItems(
  groups: readonly TaskGroup[],
  today: string,
): { overdue: DueItem[]; today: DueItem[] } {
  const all = [...itemsByDay(groups)].sort(([a], [b]) => a.localeCompare(b));
  return {
    overdue: all.filter(([day]) => day < today).flatMap(([, items]) => items),
    today: all.find(([day]) => day === today)?.[1] ?? [],
  };
}

/** The `count` notes changed last, newest first; a note without a time is left out. */
export function recentNotes<T extends { updatedAt: number | null }>(
  rows: readonly T[],
  count: number,
): T[] {
  return rows
    .filter((row) => row.updatedAt !== null)
    .sort((a, b) => (b.updatedAt ?? 0) - (a.updatedAt ?? 0))
    .slice(0, count);
}

// ---- The month ------------------------------------------------------------------------------------

/** The month `YYYY-MM` a day lies in. */
export function monthOf(day: string): string {
  return day.slice(0, 7);
}

/** The month's whole weeks, from the week of its first day to the week of its last one. */
export function monthGrid(month: string, start: WeekStart): string[][] {
  const first = `${month}-01`;
  let day = addDays(first, -((weekdayOf(first) - start + 7) % 7));
  const weeks: string[][] = [];
  do {
    const from = day;
    weeks.push(Array.from({ length: 7 }, (_, at) => addDays(from, at)));
    day = addDays(from, 7);
  } while (monthOf(day) === month);
  return weeks;
}

/**
 * The same day of the month `count` months on, or that month's last day; `day` itself past the
 * calendar's ends.
 */
export function shiftMonth(day: string, count: number): string {
  const parts = parseIso(day);
  if (parts === null) return day;
  const at = parts.year * 12 + parts.month - 1 + count;
  const year = Math.floor(at / 12);
  const month = (at % 12) + 1;
  for (let date = parts.day; date > 0; date -= 1) {
    const found = isoOf(year, month, date);
    if (parseIso(found) !== null) return found;
  }
  return day;
}

/** Noon of a day in local time: a clock change never moves it to another day. */
export function localNoon(day: string): Date {
  const parts = parseIso(day);
  const date = new Date(2000, 0, 1, 12);
  if (parts !== null) date.setFullYear(parts.year, parts.month - 1, parts.day);
  return date;
}

/** The first day of each shown day's note of the day, found by its title (ADR 0015). */
export function dailyNotes<T extends { title: string; updatedAt: number | null }>(
  days: readonly string[],
  rows: readonly T[],
  language: string,
): Map<string, T> {
  // The newest of two with one title, as the backend picks it.
  const byTitle = new Map<string, T>();
  for (const row of rows) {
    const kept = byTitle.get(row.title);
    if (kept === undefined || (row.updatedAt ?? 0) > (kept.updatedAt ?? 0)) {
      byTitle.set(row.title, row);
    }
  }
  const found = new Map<string, T>();
  for (const day of days) {
    const row = byTitle.get(todayTitle(localNoon(day), language));
    if (row !== undefined) found.set(day, row);
  }
  return found;
}
