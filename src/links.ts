// Links between notes (ADR 0016): `[[Title]]` names another note by its title. Pure functions;
// the editor, the preview and the notes area use them. The same rules hold in the core
// (`crates/hangar-note-core/src/links.rs`), which rewrites links after a rename:
//
// - A link is `[[`, a target of 1 to MAX_TARGET_CHARS characters without `[`, `]`, a line break or
//   a control character and not blank, then `]]`. Inline code spans hold no links; fenced code is
//   the caller's to skip (the editor knows it from its syntax tree, `textLinks` skips it here).
// - Targets compare trimmed and lowercased (`normalizeTitle`).
// - One click on a link's title opens it (`plainClickOpens`), except while the cursor is in it.
// - A target resolves among the listed notes: those of the linking note's own scope first, the
//   newest of them by last change; else the newest of all scopes; equal times go to the smaller
//   scope key, then the smaller ID.
//
// A link's text is only ever shown as text and used to look a note up in the list the backend
// sent: never as HTML, an address or a path.

import type { LinkTarget } from "./api";

/** Longest link target: a note title is at most this long (`MAX_TITLE_CHARS`). */
export const MAX_TARGET_CHARS = 200;

/** At most this many suggestions while typing after `[[`. */
export const MAX_SUGGESTIONS = 8;

/** A link in a line or text: the range of its target between the brackets. */
export interface LinkSpan {
  from: number;
  to: number;
  target: string;
}

/** The form two targets compare in: trimmed and lowercased. */
export function normalizeTitle(title: string): string {
  return title.trim().toLowerCase();
}

// eslint-disable-next-line no-control-regex -- control characters are exactly the target here.
const UNLINKABLE = /[[\]\u0000-\u001f\u007f-\u009f\u2028\u2029]/u;

/** Whether `title` can stand inside `[[` and `]]` as it is. */
export function linkable(title: string): boolean {
  return (
    title.trim() !== "" && Array.from(title).length <= MAX_TARGET_CHARS && !UNLINKABLE.test(title)
  );
}

/**
 * The ranges of inline code spans, in order: a run of backticks up to the next run of the same
 * length; a run without one is plain text. Linear in the line's length: the runs are listed once,
 * and each run learns the next one of its length from a pass backwards, so a run that never closes
 * does not search the rest of the line again.
 */
export function codeSpans(line: string): [number, number][] {
  const runs: [number, number][] = [];
  for (let at = line.indexOf("`"); at >= 0; at = line.indexOf("`", at)) {
    let end = at + 1;
    while (line[end] === "`") end += 1;
    runs.push([at, end]);
    at = end;
  }
  const next: number[] = new Array<number>(runs.length).fill(-1);
  const seen = new Map<number, number>();
  for (let index = runs.length - 1; index >= 0; index -= 1) {
    const [from, to] = runs[index] ?? [0, 0];
    next[index] = seen.get(to - from) ?? -1;
    seen.set(to - from, index);
  }
  const spans: [number, number][] = [];
  for (let index = 0; index < runs.length; index += 1) {
    const closing = next[index] ?? -1;
    if (closing < 0) continue;
    spans.push([runs[index]?.[0] ?? 0, runs[closing]?.[1] ?? 0]);
    index = closing;
  }
  return spans;
}

/**
 * The links of one line, offsets within the line (UTF-16 units). Linear in the line's length: the
 * `[[` are visited in order, so the code span holding one, the next `]]` and the next `[` are each
 * found by moving forward from where the last search stopped, never from the start again.
 */
export function lineLinks(line: string): LinkSpan[] {
  if (!line.includes("[[")) return [];
  const spans = codeSpans(line);
  let span = 0;
  const inCode = (at: number) => {
    while ((spans[span]?.[1] ?? Infinity) <= at) span += 1;
    const [from, to] = spans[span] ?? [Infinity, Infinity];
    return at >= from && at < to;
  };
  // The first `]]` and the first `[` at or after the last searched position; -1 for none.
  let close = -2;
  let bracket = -2;
  const links: LinkSpan[] = [];
  let from = 0;
  for (;;) {
    const open = line.indexOf("[[", from);
    if (open < 0) break;
    const start = open + 2;
    if (close !== -1 && close < start) close = line.indexOf("]]", start);
    if (close < 0) break;
    if (bracket !== -1 && bracket < start) bracket = line.indexOf("[", start);
    if ((bracket >= 0 && bracket < close) || inCode(open)) {
      from = open + 1;
      continue;
    }
    const target = line.slice(start, close);
    if (linkable(target)) links.push({ from: start, to: close, target });
    from = close + 2;
  }
  return links;
}

/** The fence a line opens or closes: its character and length, `null` for any other line. */
function fenceOf(line: string): [string, number] | null {
  const marker = /^\s*(`{3,}(?![^`]*`)|~{3,})/.exec(line)?.[1];
  return marker === undefined ? null : [marker[0] ?? "`", marker.length];
}

/** Every link of `text` outside fenced code blocks; offsets in `text`. */
export function textLinks(text: string): LinkSpan[] {
  const found: LinkSpan[] = [];
  let open: [string, number] | null = null;
  let offset = 0;
  for (const raw of text.split("\n")) {
    const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
    const start = offset;
    offset += raw.length + 1;
    const fence = fenceOf(line);
    if (fence !== null) {
      if (open === null) open = fence;
      else if (fence[0] === open[0] && fence[1] >= open[1]) open = null;
      continue;
    }
    if (open !== null) continue;
    for (const link of lineLinks(line)) {
      found.push({ from: start + link.from, to: start + link.to, target: link.target });
    }
  }
  return found;
}

/** The link whose brackets hold `column` of `line` (its edges included), `null` without one. */
export function linkAt(line: string, column: number): LinkSpan | null {
  return lineLinks(line).find((link) => column >= link.from - 2 && column <= link.to + 2) ?? null;
}

/** Whether `a` is a better pick than `b`: newer, then the smaller scope key, then the smaller ID. */
function better(a: LinkTarget, b: LinkTarget): boolean {
  const at = a.updatedAt ?? -1;
  const bt = b.updatedAt ?? -1;
  if (at !== bt) return at > bt;
  if (a.folderKey !== b.folderKey) return a.folderKey < b.folderKey;
  return a.id < b.id;
}

function newest(targets: readonly LinkTarget[]): LinkTarget | null {
  let best: LinkTarget | null = null;
  for (const target of targets) if (best === null || better(target, best)) best = target;
  return best;
}

/** The note `title` names, seen from a note in the scope `fromKey`; `null` without one. */
export function resolveLink(
  targets: readonly LinkTarget[],
  fromKey: string | null,
  title: string,
): LinkTarget | null {
  const wanted = normalizeTitle(title);
  if (wanted === "") return null;
  const matching = targets.filter((target) => normalizeTitle(target.title) === wanted);
  return newest(matching.filter((target) => target.folderKey === fromKey)) ?? newest(matching);
}

/** A note under "Links to this note" (ADR 0024) with the place to name beside its title. */
export interface Backlink {
  note: LinkTarget;
  /** The project or level it lies in when that is another than the open note's; else `null`. */
  place: string | null;
}

/**
 * The notes under "Links to this note" (ADR 0024), each named with its place when it lies in
 * another scope than the open note, so two notes of one title from different projects stay
 * apart; beside the open note the title says enough. `open` is the open note's scope key, or,
 * while that is not known yet, its folder path (`null` for General); `placeOf` names a folder.
 */
export function backlinkPlaces(
  found: readonly LinkTarget[],
  open: { key: string | null; path: string | null },
  placeOf: (path: string | null) => string,
): Backlink[] {
  return found.map((note) => {
    const elsewhere = open.key === null ? note.path !== open.path : note.folderKey !== open.key;
    return { note, place: elsewhere ? placeOf(note.path) : null };
  });
}

/**
 * Titles to offer while typing after `[[`: those starting with what was typed first, then those
 * containing it; within each, the linking note's own scope first, then the newest. Each title
 * once (by `normalizeTitle`), only titles that can stand in a link, at most `max`.
 */
export function linkSuggestions(
  targets: readonly LinkTarget[],
  typed: string,
  fromKey: string | null,
  max = MAX_SUGGESTIONS,
): string[] {
  const wanted = normalizeTitle(typed);
  const rank = (target: LinkTarget): number | null => {
    const title = normalizeTitle(target.title);
    if (title.startsWith(wanted)) return 0;
    return title.includes(wanted) ? 1 : null;
  };
  const ranked = targets
    .filter((target) => linkable(target.title))
    .map((target) => ({ target, rank: rank(target) }))
    .filter((item): item is { target: LinkTarget; rank: number } => item.rank !== null)
    .sort((a, b) => {
      if (a.rank !== b.rank) return a.rank - b.rank;
      const aHome = a.target.folderKey === fromKey;
      const bHome = b.target.folderKey === fromKey;
      if (aHome !== bHome) return aHome ? -1 : 1;
      if (better(a.target, b.target)) return -1;
      return better(b.target, a.target) ? 1 : 0;
    });
  const seen = new Set<string>();
  const titles: string[] = [];
  for (const { target } of ranked) {
    const key = normalizeTitle(target.title);
    if (seen.has(key)) continue;
    seen.add(key);
    titles.push(target.title);
    if (titles.length >= max) break;
  }
  return titles;
}

/** A press moved further than this many px is a drag (a selection), never a click on a link. */
export const LINK_DRAG_PX = 4;
/**
 * A click on a link opens it this long after the press, unless a second press came meanwhile: a
 * double click selects a word as anywhere else.
 */
export const LINK_DOUBLE_CLICK_MS = 250;

/** What a press and release on the editor's text were. */
export interface LinkClick {
  button: number;
  shift: boolean;
  alt: boolean;
  ctrl: boolean;
  meta: boolean;
  /** The press's click count (`detail`): 2 for the second press of a double click. */
  clicks: number;
  /** How far the pointer moved between press and release, in px. */
  moved: number;
  /** Nothing is selected after the release. */
  selectionEmpty: boolean;
  /** The press landed on the link's title, not on its brackets. */
  onTitle: boolean;
  /** The cursor stood inside this link, brackets included, before the press. */
  cursorInLink: boolean;
}

/**
 * Whether a plain click opens the link under it (ADR 0016), as a live preview does: one click on
 * the title opens it, unless the person is editing it (the cursor stood in it already), selects
 * (a drag, Shift, a double click) or presses another button or modifier (Ctrl+click has its own
 * way, `isFollowClick`). The brackets stay a place to click into the link and edit it.
 */
export function plainClickOpens(click: LinkClick): boolean {
  return (
    click.button === 0 &&
    !click.shift &&
    !click.alt &&
    !click.ctrl &&
    !click.meta &&
    click.clicks === 1 &&
    click.moved <= LINK_DRAG_PX &&
    click.selectionEmpty &&
    click.onTitle &&
    !click.cursorInLink
  );
}

/**
 * The selection to put back before a click follows its link (ADR 0016): the editor placed the
 * cursor in the link on the press, and left there it would make the next click on that link an
 * edit instead of a follow. `before` comes back only while the selection is still the one the
 * click `placed`; anything the person did in the meantime (typing, another selection) stays.
 */
export function restoreAfterFollow<T>(
  before: T,
  placed: T,
  now: T,
  same: (a: T, b: T) => boolean,
): T | null {
  return same(now, placed) ? before : null;
}

/** The typed start of a link before the cursor (`[[Pla|`), `null` when the cursor is in none. */
export function typedLink(before: string): string | null {
  const match = /\[\[([^[\]\n]*)$/.exec(before);
  if (match?.[1] === undefined || Array.from(match[1]).length > MAX_TARGET_CHARS) return null;
  return match[1];
}
