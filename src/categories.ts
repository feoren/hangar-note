// The person's own categories (ADR 0011): the name rules the backend applies, the filter, the
// counts and what a row shows of them. Pure logic; Sidebar.tsx and NoteParts.tsx draw it,
// useNotesArea.tsx holds the state.

import type { Category } from "./api";

export type { Category } from "./api";

/** The backend's limit (`MAX_CATEGORY_NAME_CHARS` in categories.rs), the color names' too. */
export const MAX_CATEGORY_NAME_LENGTH = 40;
/** How many dots a row shows before "+n". */
export const ROW_DOTS = 3;

/** A row as far as categories go; an older backend leaves `categories` out. */
interface WithCategories {
  categories?: readonly string[] | undefined;
}

/** What is wrong with a name, as the backend would refuse it, or `null`. */
export type NameProblem = "empty" | "invalid" | "exists";

/**
 * A name by the backend's rules (`notes::validate_title` and the length above): trimmed, not
 * empty, no control characters, the line and paragraph separators included. `null` if refused.
 */
export function cleanCategoryName(text: string): string | null {
  const name = text.trim();
  if (name === "" || Array.from(name).length > MAX_CATEGORY_NAME_LENGTH) return null;
  for (const char of name) {
    const code = char.codePointAt(0) ?? 0;
    if (code < 0x20 || (code >= 0x7f && code <= 0x9f) || code === 0x2028 || code === 0x2029) {
      return null;
    }
  }
  return name;
}

/**
 * Why `text` cannot name a category (another one than `except` has it already, without regard to
 * case, as the backend compares), or `null` when it can.
 */
export function categoryNameProblem(
  text: string,
  categories: readonly { id: string; name: string }[],
  except: string | null = null,
): NameProblem | null {
  if (text.trim() === "") return "empty";
  const name = cleanCategoryName(text);
  if (name === null) return "invalid";
  const lower = name.toLowerCase();
  return categories.some((other) => other.id !== except && other.name.toLowerCase() === lower)
    ? "exists"
    : null;
}

/** The chosen categories that still exist (a deleted one leaves the filter). */
export function liveChoice(
  chosen: ReadonlySet<string>,
  categories: readonly Category[],
): ReadonlySet<string> {
  const live = new Set(categories.filter((category) => chosen.has(category.id)).map((c) => c.id));
  return live.size === chosen.size ? chosen : live;
}

/** The rows in any of the chosen categories; none chosen shows all. */
export function filterByCategories<T extends WithCategories>(
  rows: readonly T[],
  chosen: ReadonlySet<string>,
): T[] {
  if (chosen.size === 0) return [...rows];
  return rows.filter((row) => (row.categories ?? []).some((id) => chosen.has(id)));
}

/** How many rows each category holds. */
export function categoryCounts(rows: readonly WithCategories[]): Map<string, number> {
  const counts = new Map<string, number>();
  for (const row of rows) {
    for (const id of row.categories ?? []) counts.set(id, (counts.get(id) ?? 0) + 1);
  }
  return counts;
}

/** A row's categories that exist, in the categories' order. */
export function rowCategories(row: WithCategories, categories: readonly Category[]): Category[] {
  const ids = new Set(row.categories ?? []);
  return categories.filter((category) => ids.has(category.id));
}

/** What a row shows: up to [`ROW_DOTS`] dots and how many more there are. */
export function rowDots(shown: readonly Category[]): { dots: Category[]; more: number } {
  return { dots: shown.slice(0, ROW_DOTS), more: Math.max(0, shown.length - ROW_DOTS) };
}

/** Where "Move left" (`-1`) or "Move right" (`1`) puts a category, `null` at that end. */
export function movedTo(categories: readonly Category[], id: string, step: -1 | 1): number | null {
  const at = categories.findIndex((category) => category.id === id);
  if (at < 0) return null;
  const to = at + step;
  return to < 0 || to >= categories.length ? null : to;
}

/** The note's categories after one was added or taken away, in the categories' order. */
export function withMembership(
  ids: readonly string[],
  id: string,
  member: boolean,
  categories: readonly Category[],
): string[] {
  const next = new Set(ids);
  if (member) next.add(id);
  else next.delete(id);
  return categories.filter((category) => next.has(category.id)).map((category) => category.id);
}
