// The notes list's order and its groups by date (ADR 0061). Pure: the day comes in as `now`, so
// midnight, the start of the week and the clock changes are tested. Days are compared by their
// calendar date, never by hours passed, so a day of 23 or 25 hours is one day.

import { dayNumber } from "./format";
import type { Language, Translate } from "./i18n";
import { byLastChange, pinnedFirst } from "./notes";

/** What the list is sorted by (`ListSort` in settings.rs). No "created": nothing stores it. */
export type ListSort = "changed" | "title";

export const LIST_SORTS: readonly ListSort[] = ["changed", "title"];

export interface Sortable {
  title: string;
  updatedAt: number | null;
  pinned: boolean;
}

/** Pinned notes first, then by the last change or by title ("2" before "10", case ignored). */
export function sortRows<T extends Sortable>(
  rows: readonly T[],
  sort: ListSort,
  language: Language,
): T[] {
  if (sort === "changed") return pinnedFirst(byLastChange(rows));
  const collator = new Intl.Collator(language, { numeric: true, sensitivity: "base" });
  return pinnedFirst([...rows].sort((a, b) => collator.compare(a.title, b.title)));
}

/**
 * The first day of the week by the app's language (0 = Sunday), as CLDR has it for the language's
 * main region: en (US), ja and pt (Brazil) start on Sunday.
 */
const SUNDAY_FIRST: ReadonlySet<Language> = new Set<Language>(["en", "ja", "pt"]);

export function weekStart(language: Language): 0 | 1 {
  return SUNDAY_FIRST.has(language) ? 0 : 1;
}

export type GroupKey =
  | "pinned"
  | "today"
  | "yesterday"
  | "week"
  | "month"
  | `month:${string}`
  | "undated"
  | "titles"
  | "others";

/** The group of a row in the list sorted by the last change. */
export function dateGroup(row: Sortable, now: number, language: Language): GroupKey {
  if (row.pinned) return "pinned";
  if (row.updatedAt === null) return "undated";
  const today = new Date(now);
  const changed = new Date(row.updatedAt);
  const age = dayNumber(today) - dayNumber(changed);
  // A time ahead of this computer's clock (another computer's note) counts as today.
  if (age <= 0) return "today";
  if (age === 1) return "yesterday";
  const intoWeek = (today.getDay() - weekStart(language) + 7) % 7;
  if (age <= intoWeek) return "week";
  const year = changed.getFullYear();
  const month = changed.getMonth();
  if (year === today.getFullYear() && month === today.getMonth()) return "month";
  return `month:${String(year)}-${String(month + 1)}`;
}

export interface Group {
  key: GroupKey;
  /** Where its first row stands in the sorted list. */
  start: number;
}

/**
 * The groups of rows already sorted by `sortRows`, in their order; a group without rows is not
 * there. By title there are no dates: only the pinned ones are set apart.
 */
export function groupRows(
  rows: readonly Sortable[],
  sort: ListSort,
  now: number,
  language: Language,
): Group[] {
  const anyPinned = rows.some((row) => row.pinned);
  const groups: Group[] = [];
  rows.forEach((row, start) => {
    const key: GroupKey =
      sort === "changed"
        ? dateGroup(row, now, language)
        : row.pinned
          ? "pinned"
          : anyPinned
            ? "others"
            : "titles";
    if (groups.at(-1)?.key !== key) groups.push({ key, start });
  });
  return groups;
}

const FIXED_HEADINGS = {
  pinned: "list.pinned",
  today: "list.today",
  yesterday: "list.yesterday",
  week: "list.week",
  month: "list.month",
  undated: "list.undated",
  titles: "list.titles",
  others: "list.others",
} as const;

function isFixed(key: GroupKey): key is keyof typeof FIXED_HEADINGS {
  return Object.hasOwn(FIXED_HEADINGS, key);
}

/** A group's heading; a month reads by its name, with the year once it is not this year. */
export function groupHeading(key: GroupKey, t: Translate, now: number, language: Language): string {
  if (isFixed(key)) return t(FIXED_HEADINGS[key]);
  const match = /^month:(\d+)-(\d+)$/.exec(key);
  const year = Number(match?.[1]);
  const name = new Intl.DateTimeFormat(language, {
    month: "long",
    ...(year === new Date(now).getFullYear() ? {} : { year: "numeric" }),
  }).format(new Date(year, Number(match?.[2]) - 1, 1));
  // Some languages write month names small; a heading starts with a capital.
  return name.charAt(0).toLocaleUpperCase(language) + name.slice(1);
}
