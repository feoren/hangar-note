// The quick search over every program (ADR 0017), as pure logic for its window
// (SearchWindow.tsx): which row the arrow keys choose, how a row names its level, which answer of
// several typed in a row is still the one to show, and the theme and language the window starts
// with. The window learns only its look from the settings (`search_settings`), nothing else.

import type { QuickHit, SearchLook } from "./api";
import { accentOf, appearancePair, type Accent, type Appearance } from "./appearance";
import { resolveLanguage, resolveTheme } from "./appSettings";
import type { Language, Translate } from "./i18n";
import { lookOf, type Look } from "./looks";
import type { SearchKey } from "./shortcuts";

/** Quiet time after a keystroke before the search runs, so fast typing searches once. */
export const SEARCH_DELAY_MS = 120;
/** The longest text the field takes: the store refuses longer ones (`MAX_QUERY_CHARS`). */
export const MAX_SEARCH_CHARS = 200;

/** The row Up or Down chooses among `count`, wrapping at the ends; -1 while there is none. */
export function moveChoice(index: number, count: number, key: Extract<SearchKey, "up" | "down">) {
  if (count <= 0) return -1;
  if (index < 0) return key === "down" ? 0 : count - 1;
  return key === "down" ? (index + 1) % count : (index - 1 + count) % count;
}

/**
 * The level a row belongs to: its project's name, "Private", or for a shared project note its
 * project and "Shared".
 */
export function levelText(
  hit: Pick<QuickHit, "project"> & { shared?: boolean },
  t: Translate,
): string {
  const level = hit.project ?? t("level.private");
  return hit.shared === true ? `${level} · ${t("sharedNotes.group")}` : level;
}

/**
 * Hands out a number per search and says whether an answer is the newest one asked for, so a
 * slow answer to an older text never replaces the rows of the text shown.
 */
export function latestOnly() {
  let asked = 0;
  return {
    next: () => ++asked,
    isLatest: (ticket: number) => ticket === asked,
  };
}

/** What the window shows under the field while the rows are known. */
export type SearchView =
  | { kind: "loading" }
  | { kind: "failed" }
  /** No note at all (an empty field) or none found (a text). */
  | { kind: "empty"; searched: boolean }
  | { kind: "rows"; rows: QuickHit[]; searched: boolean };

/** The view for an answer to `query`. */
export function viewOf(query: string, rows: QuickHit[]): SearchView {
  const searched = query.trim() !== "";
  return rows.length === 0 ? { kind: "empty", searched } : { kind: "rows", rows, searched };
}

/** The colors, language and look the window starts with. */
export function resolveSearchLook(
  look: SearchLook,
  systemDark: boolean,
  systemTag: string | undefined,
): { appearance: Appearance; accent: Accent; language: Language; look: Look } {
  return {
    appearance: appearancePair(look)[resolveTheme(look.theme, systemDark)],
    accent: accentOf(look),
    language: resolveLanguage(look.language, systemTag),
    look: lookOf(look.look),
  };
}
