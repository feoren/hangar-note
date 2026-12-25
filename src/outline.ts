// The sections of a note (ADR 0063): its headings (`#` to `######`) in the order of the text, how
// far each section reaches, which one a line belongs to, and the small store that hands them to the
// outline beside the note. Pure functions over lines, so they hold whether the editor shows the
// text formatted, plain or not at all; editorFold.ts keeps the result with the editor's document.
//
// Read here and not from the editor's Markdown tree: that one is parsed step by step and is away
// while a note is too heavy for it (heavyParagraph.ts); an outline would then miss its end.

import { headingLines } from "./headingScan";
import { plainExcerpt } from "./noteText";

export interface Heading {
  /** 1 to 6. */
  level: number;
  /** Where its line starts, as an offset into the text with one character per line break. */
  from: number;
  /** Its words without marks; empty for a heading nobody named yet. */
  text: string;
}

/** Longer than any heading one reads in a narrow column. */
const MAX_TEXT = 200;

/** Code, which keeps its brackets, or a link or an image with its address, or an address in <>. */
const LINKS =
  /(`+)[^`]+\1|!?\[((?:[^[\]\\]|\\.)*)\](?:\((?:[^()\\]|\\.|\([^()]*\))*\)|\[[^[\]]*\])|<(https?:[^<>\s]+)>/g;

/** The words with only the text of their links; `[[Title]]` is left to `plainExcerpt`. */
function linkWords(words: string): string {
  const named = (part: string) =>
    part.replace(LINKS, (whole: string, code?: string, text?: string, address?: string) =>
      code === undefined ? (text ?? address ?? whole) : whole,
    );
  // Twice: an image may be the text of a link.
  return named(named(words));
}

/** A heading's level and words, or `null` for any other line ("#tag" is none, as in Markdown). */
export function headingOf(line: string): { level: number; text: string } | null {
  const marks = /^ {0,3}(#{1,6})(?=[ \t]|$)/.exec(line);
  if (marks?.[1] === undefined) return null;
  let words = line.slice(marks[0].length, marks[0].length + 4 * MAX_TEXT).trim();
  // "## Title ##": the closing marks are not part of the title.
  let end = words.length;
  while (end > 0 && words[end - 1] === "#") end -= 1;
  if (end === 0 || /[ \t]/.test(words.charAt(end - 1))) words = words.slice(0, end).trimEnd();
  return { level: marks[1].length, text: plainExcerpt(linkWords(words), "").slice(0, MAX_TEXT) };
}

/** Every heading of the note itself, as the preview has them (headingScan.ts). */
export function headingsOf(text: Iterable<string>): Heading[] {
  const lines = [...text];
  const found: Heading[] = [];
  let [from, next] = [0, 0];
  for (const index of headingLines(lines)) {
    for (; next < index; next += 1) from += (lines[next]?.length ?? 0) + 1;
    const heading = headingOf(lines[index] ?? "");
    if (heading !== null) found.push({ ...heading, from });
  }
  return found;
}

/** The index of the last heading that starts at or before `position`, -1 before the first one. */
export function headingAt(headings: readonly Heading[], position: number): number {
  let [low, high] = [0, headings.length];
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((headings[middle]?.from ?? Infinity) <= position) low = middle + 1;
    else high = middle;
  }
  return low - 1;
}

/** Where the section of heading `index` ends: before the next one of its level or above. */
export function sectionEnd(headings: readonly Heading[], index: number, length: number): number {
  const level = headings[index]?.level ?? 0;
  for (let next = index + 1; next < headings.length; next += 1) {
    const heading = headings[next];
    if (heading !== undefined && heading.level <= level) return heading.from - 1;
  }
  return length;
}

/**
 * The sections "Fold all" closes: every one, but not a lone heading above all others (the note's
 * title), whose fold would leave a single line of the note.
 */
export function foldableTogether(headings: readonly Heading[]): number[] {
  const top = Math.min(...headings.map((heading) => heading.level));
  const lone =
    headings.length > 1 && headings.filter((heading) => heading.level === top).length === 1;
  return headings.flatMap((heading, index) => (lone && heading.level === top ? [] : [index]));
}

export type FoldAction = "toggle" | "foldAll" | "openAll";

/** A heading as the outline and the command search show it. */
export interface OutlineEntry {
  /** 0-based, as the tasks and links name lines. */
  line: number;
  /** How many of the headings shown stand above it; 0 for the outermost. */
  depth: number;
  text: string;
}

export interface Outline {
  entries: readonly OutlineEntry[];
  /** How many lines the note has. */
  lines: number;
}

export const NO_OUTLINE: Outline = { entries: [], lines: 0 };

/** The named headings with their depth; `lineOf` gives the 0-based line of an offset. */
export function outlineEntries(
  headings: readonly Heading[],
  lineOf: (from: number) => number,
): OutlineEntry[] {
  const above: number[] = [];
  return headings
    .filter((heading) => heading.text !== "")
    .map(({ level, from, text }) => {
      while (above.length > 0 && (above[above.length - 1] ?? 0) >= level) above.pop();
      const depth = above.length;
      above.push(level);
      return { line: lineOf(from), depth, text };
    });
}

/** Fewer headings or lines are seen at a glance. */
export const OUTLINE_MIN_HEADINGS = 3;
export const OUTLINE_MIN_LINES = 30;

export function outlineHelps({ entries, lines }: Outline): boolean {
  return entries.length >= OUTLINE_MIN_HEADINGS && lines >= OUTLINE_MIN_LINES;
}

/** The entry `line` belongs to, -1 above the first one. */
export function entryAt(entries: readonly OutlineEntry[], line: number): number {
  let found = -1;
  for (const [index, entry] of entries.entries()) {
    if (entry.line > line) break;
    found = index;
  }
  return found;
}

export function sameOutline(a: Outline, b: Outline): boolean {
  return (
    outlineHelps(a) === outlineHelps(b) &&
    a.entries.length === b.entries.length &&
    a.entries.every((entry, index) => {
      const other = b.entries[index];
      return entry.line === other?.line && entry.depth === other.depth && entry.text === other.text;
    })
  );
}

/** What the editor that shows the text does with its sections (`NoteEditor`). */
export interface SectionEditor {
  sectionLine: (sight: { from: number; to: number }) => number;
  revealHeading: (line: number) => void;
  foldSections: (action: FoldAction) => boolean;
}

export interface OutlineStore {
  /** The editor puts itself here while it lives, `null` when it goes. */
  attach: (editor: SectionEditor | null) => void;
  editor: () => SectionEditor | null;
  get: () => Outline;
  set: (outline: Outline) => void;
  /** Hears of another outline. */
  subscribe: (listener: () => void) => () => void;
  /** The cursor went elsewhere: the current section may be another. */
  moved: () => void;
  onMoved: (listener: () => void) => () => void;
}

/** What the outline and the commands do with the sections of the note in sight. */
export interface NoteSections {
  store: OutlineStore;
  /** Goes to the heading on a 0-based line. */
  jump: (line: number) => void;
  /** `null` where only reading makes sense: the preview folds nothing. */
  fold: ((action: FoldAction) => void) | null;
}

/** The sections of the note an editor shows. */
export function editorSections(store: OutlineStore): NoteSections {
  return {
    store,
    jump: (line) => store.editor()?.revealHeading(line),
    fold: (action) => {
      store.editor()?.foldSections(action);
    },
  };
}

/** Outside React's state, as the status line's numbers are (cursorStats.ts). */
export function createOutlineStore(): OutlineStore {
  let current = NO_OUTLINE;
  let attached: SectionEditor | null = null;
  const readers = new Set<() => void>();
  const followers = new Set<() => void>();
  const join = (set: Set<() => void>) => (listener: () => void) => {
    set.add(listener);
    return () => {
      set.delete(listener);
    };
  };
  return {
    attach: (editor) => {
      attached = editor;
    },
    editor: () => attached,
    get: () => current,
    set: (outline) => {
      if (sameOutline(current, outline)) return;
      current = outline;
      for (const reader of readers) reader();
    },
    subscribe: join(readers),
    moved: () => {
      for (const follower of followers) follower();
    },
    onMoved: join(followers),
  };
}
