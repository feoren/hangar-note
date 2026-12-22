// Filters in the notes area's search (ADR 0025): `color:<color>`, `in:<project or private>` and
// `open:` (the note lies on the desktop) narrow what the text finds, or list what they match
// alone; `category:<start of a name>`, `is:pinned`, `is:archived` and `has:tasks` join them
// (addendum of 0.9.0). The quick search reads the same words in the backend
// (`search_filters.rs`), with the same rules and the same test cases. Pure, so every rule is
// tested.
//
// A word is a filter only when it is complete and names something known: `color:` takes a color's
// key (`mint`), its name in the app's language or the person's own name of it; `in:` the start of a
// project's name or of "private" (also in the app's language); `open:` nothing more; `category:`
// the start of the name of one of the person's categories; `is:` only `pinned` or `archived`,
// `has:` only `tasks` (a note with an open task, as "All open tasks" counts it). Anything else,
// `color:`, `color:beige` or `in:nowhere`, is searched as text, never an error. The keys and the
// values of `is:` and `has:` stay English in every language, as `color:` is no word a note is
// searched for.

import { NOTE_COLORS, colorLabelKey, isCustomColor, paletteColors, type NoteColor } from "./colors";
import type { Translate } from "./i18n";

/** What the words of a search may name. Every name in lower case. */
export interface SearchVocabulary {
  /** Each color with its names: its key, its name in the app's language, the person's own. */
  colors: readonly { color: NoteColor; names: readonly string[] }[];
  /** "private" and the name of the private level in the app's language. */
  privateNames: readonly string[];
  /** The names of the projects the notes folder knows, as the sidebar shows them. */
  projects: readonly string[];
  /** The person's categories: each ID with its name in lower case. */
  categories: readonly { id: string; name: string }[];
}

/** An `in:` word: the start it names, and whether the private notes and any project have it. */
export interface PlaceFilter {
  prefix: string;
  private: boolean;
  projects: boolean;
}

/** Within a kind any word may match (two colors: either), across kinds every kind must. */
export interface SearchFilters {
  colors: readonly NoteColor[];
  places: readonly PlaceFilter[];
  open: boolean;
  /** The IDs of every category a `category:` word names, sorted; a note in any of them passes. */
  categories: readonly string[];
  pinned: boolean;
  archived: boolean;
  /**
   * A note with at least one open task. Needs the note's text, which only the backend reads
   * (`notes_with_open_tasks`); a caller asks for it only when this is set.
   */
  hasTasks: boolean;
}

export interface ParsedSearch {
  /** The words that are no filter, as typed when there is no filter at all. */
  text: string;
  /** `null` without any filter. */
  filters: SearchFilters | null;
}

/**
 * A row as the filters see it: `project` is `null` for a private note of no project. A shared
 * note has no categories, no pin, no archive and no task state, so the filters for those never
 * match it.
 */
export interface FilterRow {
  color: NoteColor;
  onDesktop: boolean;
  project: string | null;
  categories: readonly string[];
  pinned: boolean;
  archived: boolean;
  hasTasks: boolean;
}

const lower = (text: string) => text.toLowerCase();

/** The vocabulary of the app's language `t`, the person's own color names and the projects. */
export function searchVocabulary(
  t: Translate,
  ownColorNames: Partial<Record<NoteColor, string>> | undefined,
  projects: readonly string[],
  categories: readonly { id: string; name: string }[] = [],
): SearchVocabulary {
  return {
    colors: paletteColors([], Object.keys(ownColorNames ?? {}).filter(isCustomColor)).map(
      (color) => {
        const own = ownColorNames?.[color]?.trim() ?? "";
        const label = isCustomColor(color) ? [] : [t(colorLabelKey(color))];
        const names = [color, ...label, ...(own === "" ? [] : [own])];
        return { color, names: names.map(lower) };
      },
    ),
    privateNames: ["private", lower(t("level.private"))],
    projects: projects.map(lower),
    categories: categories.map(({ id, name }) => ({ id, name: lower(name.trim()) })),
  };
}

type Word =
  | { kind: "color"; colors: NoteColor[] }
  | { kind: "place"; place: PlaceFilter }
  | { kind: "open" }
  | { kind: "category"; ids: string[] }
  | { kind: "pinned" }
  | { kind: "archived" }
  | { kind: "hasTasks" };

/** The filter a word names, `null` for a word that is searched as text. */
function filterOf(word: string, vocabulary: SearchVocabulary): Word | null {
  const colon = word.indexOf(":");
  if (colon <= 0) return null;
  const key = lower(word.slice(0, colon));
  const value = lower(word.slice(colon + 1));
  switch (key) {
    case "open":
      return value === "" ? { kind: "open" } : null;
    case "is":
      return value === "pinned"
        ? { kind: "pinned" }
        : value === "archived"
          ? { kind: "archived" }
          : null;
    case "has":
      return value === "tasks" ? { kind: "hasTasks" } : null;
    case "category": {
      if (value === "") return null;
      const ids = vocabulary.categories
        .filter((each) => each.name.startsWith(value))
        .map((each) => each.id);
      return ids.length === 0 ? null : { kind: "category", ids };
    }
    case "color": {
      if (value === "") return null;
      const colors = vocabulary.colors
        .filter((each) => each.names.includes(value))
        .map((each) => each.color);
      // Any color by its value too: one no longer in the palette stays findable.
      if (isCustomColor(value)) colors.push(value);
      return colors.length === 0 ? null : { kind: "color", colors };
    }
    case "in": {
      if (value === "") return null;
      const place: PlaceFilter = {
        prefix: value,
        private: vocabulary.privateNames.some((name) => name.startsWith(value)),
        projects: vocabulary.projects.some((name) => name.startsWith(value)),
      };
      return place.private || place.projects ? { kind: "place", place } : null;
    }
    default:
      return null;
  }
}

/** The text and the filters of `query`. */
export function parseSearch(query: string, vocabulary: SearchVocabulary): ParsedSearch {
  const colors = new Set<NoteColor>();
  const places: PlaceFilter[] = [];
  let open = false;
  const categories = new Set<string>();
  let pinned = false;
  let archived = false;
  let hasTasks = false;
  let any = false;
  const text: string[] = [];
  for (const word of query.split(/\s+/u)) {
    if (word === "") continue;
    const filter = filterOf(word, vocabulary);
    if (filter === null) {
      text.push(word);
      continue;
    }
    any = true;
    if (filter.kind === "color") for (const color of filter.colors) colors.add(color);
    else if (filter.kind === "place") places.push(filter.place);
    else if (filter.kind === "open") open = true;
    else if (filter.kind === "category") for (const id of filter.ids) categories.add(id);
    else if (filter.kind === "pinned") pinned = true;
    else if (filter.kind === "archived") archived = true;
    else hasTasks = true;
  }
  if (!any) return { text: query, filters: null };
  return {
    text: text.join(" "),
    filters: {
      // The palette's order, own colors last.
      colors: [
        ...NOTE_COLORS.filter((color) => colors.has(color)),
        ...[...colors].filter(isCustomColor).sort(),
      ],
      places,
      open,
      categories: [...categories].sort(),
      pinned,
      archived,
      hasTasks,
    },
  };
}

/** The key a set of notes with open tasks holds a note under. */
export const taskNoteKey = (folderKey: string, id: string) => `${folderKey}/${id}`;

/** Whether `row` passes `filters`. */
export function matchesFilters(row: FilterRow, filters: SearchFilters): boolean {
  if (filters.colors.length > 0 && !filters.colors.includes(row.color)) return false;
  if (filters.open && !row.onDesktop) return false;
  if ((filters.pinned && !row.pinned) || (filters.archived && !row.archived)) return false;
  if (filters.hasTasks && !row.hasTasks) return false;
  if (
    filters.categories.length > 0 &&
    !row.categories.some((id) => filters.categories.includes(id))
  )
    return false;
  if (filters.places.length === 0) return true;
  const project = row.project === null ? null : lower(row.project);
  // A project counts by the start of its name, also one the vocabulary did not know (a project
  // with shared notes only).
  return filters.places.some((place) =>
    project === null ? place.private : project.startsWith(place.prefix),
  );
}

/** The names a suggestion may offer besides the fixed words: all in their own spelling. */
export interface SuggestionNames {
  /** The names of the person's categories (`category:`). */
  categories: readonly string[];
  /** The names of the projects (`in:`). */
  projects: readonly string[];
}

/** The most suggestions one word gets, so the list stays short. */
export const MAX_SUGGESTIONS = 8;

/** The words that need no name, in the order they are offered. */
const FIXED_WORDS = ["is:pinned", "is:archived", "has:tasks", "open:", "in:private"];

/** A name as one filter value: the parser splits words at spaces, so only its first word counts. */
const firstWord = (name: string): string => name.trim().split(/\s+/u)[0] ?? "";

/**
 * The filter words the last, unfinished word of `query` may become: those that start with it
 * (any case), never one it already is. The words are the fixed ones, `color:<key>` and
 * `category:<name>` / `in:<project>` from `names` (a name with spaces by its first word). The
 * word must be at the end of the query and at least two characters, so a text word of one letter
 * offers nothing. Pure: the caller shows them and keeps the choice.
 */
export function suggestFilters(query: string, names: SuggestionNames): string[] {
  const last = /(?:^|\s)(\S+)$/u.exec(query)?.[1];
  if (last === undefined || last.length < 2) return [];
  const typed = lower(last);
  const candidates = [
    ...FIXED_WORDS,
    ...names.categories.map((name) => `category:${firstWord(name)}`),
    ...names.projects.map((name) => `in:${firstWord(name)}`),
    ...NOTE_COLORS.map((color) => `color:${color}`),
    "category:",
    "color:",
  ];
  const seen = new Set<string>();
  const found: string[] = [];
  for (const word of candidates) {
    const key = lower(word);
    if (seen.has(key) || key === typed || !key.startsWith(typed)) continue;
    seen.add(key);
    found.push(word);
  }
  return found.slice(0, MAX_SUGGESTIONS);
}

/**
 * `query` with its last word replaced by `word`. A word that is complete gets a space after it
 * so the next one can start; one that still wants a value (`category:`) does not.
 */
export function acceptSuggestion(query: string, word: string): string {
  const start = query.search(/\S+$/u);
  const head = start < 0 ? query : query.slice(0, start);
  return `${head}${word}${word.endsWith(":") && word !== "open:" ? "" : " "}`;
}
