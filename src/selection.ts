// A selection of notes in the list and the actions on it (ADR 0033): pure functions, no React and
// no backend. A selection is a set of note keys (`noteKey`) with an anchor, the note a range starts
// from. The list's order comes in as an array of keys, so these functions never read the page.
// useSelection.tsx wires them to the keys, the clicks and the commands.

import type { NoteColor } from "./colors";
import type { MessageKey, PluralKey } from "./i18n";

export interface Selection {
  readonly keys: ReadonlySet<string>;
  /** The note a Shift+click or Shift+arrow range starts from; `null` while there is none. */
  readonly anchor: string | null;
}

export const NO_SELECTION: Selection = { keys: new Set(), anchor: null };

export function selectionCount(selection: Selection): number {
  return selection.keys.size;
}

export function isSelected(selection: Selection, key: string): boolean {
  return selection.keys.has(key);
}

/** The selection of exactly these notes, without an anchor. */
export function only(keys: Iterable<string>): Selection {
  const set = new Set(keys);
  return set.size === 0 ? NO_SELECTION : { keys: set, anchor: null };
}

/** Ctrl+click: the note in or out, and it becomes the anchor. */
export function toggled(selection: Selection, key: string): Selection {
  const keys = new Set(selection.keys);
  if (!keys.delete(key)) keys.add(key);
  return { keys, anchor: key };
}

/** The keys from `a` to `b` in the list's order, either way round; empty if one is missing. */
function between(order: readonly string[], a: string, b: string): string[] {
  const from = order.indexOf(a);
  const to = order.indexOf(b);
  if (from < 0 || to < 0) return [];
  return order.slice(Math.min(from, to), Math.max(from, to) + 1);
}

/**
 * Shift+click: the range from the anchor to `target`. It replaces the selection, or with
 * `additive` (Ctrl+Shift+click) joins it. The anchor stays, so the next Shift+click moves only the
 * end of the range. Without an anchor in the list the clicked note is selected alone.
 */
export function ranged(
  selection: Selection,
  order: readonly string[],
  target: string,
  additive: boolean,
): Selection {
  if (!order.includes(target)) return selection;
  const anchor =
    selection.anchor !== null && order.includes(selection.anchor) ? selection.anchor : target;
  const range = between(order, anchor, target);
  const keys = additive ? new Set([...selection.keys, ...range]) : new Set(range);
  return { keys, anchor };
}

/**
 * Shift+arrow: the range from the anchor to the row the arrow moved the focus to. The anchor is
 * the one of the selection, else the row the focus left. Going back towards the anchor shrinks the
 * range again.
 */
export function extended(
  selection: Selection,
  order: readonly string[],
  focused: string,
  target: string,
): Selection {
  if (!order.includes(target)) return selection;
  const anchor =
    selection.anchor !== null && order.includes(selection.anchor)
      ? selection.anchor
      : order.includes(focused)
        ? focused
        : target;
  return { keys: new Set(between(order, anchor, target)), anchor };
}

/** Ctrl+A: everything the list shows, anchored at its first note. */
export function allOf(order: readonly string[]): Selection {
  const first = order[0];
  return first === undefined ? NO_SELECTION : { keys: new Set(order), anchor: first };
}

/**
 * Only notes the list still shows stay selected. The same object comes back while none went, so
 * a state that is set from it settles instead of rendering again.
 */
export function pruned(selection: Selection, order: readonly string[]): Selection {
  if (selection.keys.size === 0) return selection;
  const shown = new Set(order);
  const kept = [...selection.keys].filter((key) => shown.has(key));
  if (kept.length === selection.keys.size) return selection;
  if (kept.length === 0) return NO_SELECTION;
  const anchor = selection.anchor !== null && shown.has(selection.anchor) ? selection.anchor : null;
  return { keys: new Set(kept), anchor };
}

/**
 * Where the selection holds: a change of any part ends it (ADR 0033), the view, the scope, the
 * search and each color and category filter. The parts are joined by a character none of them can
 * hold, so a search for "sky" is not the color sky.
 */
export function contextKey(parts: {
  view: string;
  scope: string;
  query: string;
  colors: ReadonlySet<string>;
  categories: ReadonlySet<string>;
}): string {
  return [
    parts.view,
    parts.scope,
    parts.query.trim(),
    [...parts.colors].sort().join(","),
    [...parts.categories].sort().join(","),
  ].join("\n");
}

/**
 * The row the focus goes to once `removed` rows left the list: the first remaining one after the
 * last removed row, else the last remaining one before; `null` if none is left or none went.
 */
export function nextFocusAfterRemoval(
  order: readonly string[],
  removed: ReadonlySet<string>,
): string | null {
  let last = -1;
  order.forEach((key, index) => {
    if (removed.has(key)) last = index;
  });
  if (last < 0) return null;
  const after = order.slice(last + 1).find((key) => !removed.has(key));
  if (after !== undefined) return after;
  return [...order.slice(0, last)].reverse().find((key) => !removed.has(key)) ?? null;
}

// ---- What an action does to the selected notes -------------------------------------------------

/** The parts of a row the actions look at. */
export interface PlanRow {
  color: NoteColor;
  pinned: boolean;
  archived: boolean;
  categories: readonly string[];
}

export type BulkOp =
  | { kind: "color"; color: NoteColor }
  | { kind: "pin"; pinned: boolean }
  | { kind: "category"; id: string; member: boolean }
  | { kind: "archive" }
  | { kind: "delete" };

/** The rows an action changes: a note that is in the wanted state already is left alone. */
export function bulkTargets<T extends PlanRow>(op: BulkOp, rows: readonly T[]): T[] {
  switch (op.kind) {
    case "color":
      return rows.filter((row) => row.color !== op.color);
    case "pin":
      return rows.filter((row) => row.pinned !== op.pinned);
    case "category":
      return rows.filter((row) => row.categories.includes(op.id) !== op.member);
    case "archive":
      return rows.filter((row) => !row.archived);
    case "delete":
      return [...rows];
  }
}

/**
 * A row as an action leaves it, `null` when it leaves the notes (deleted). A queued action starts
 * from this rather than from the list, which shows the change only once it rendered again.
 */
export function appliedTo<T extends PlanRow>(op: BulkOp, row: T): T | null {
  switch (op.kind) {
    case "color":
      return { ...row, color: op.color };
    case "pin":
      return { ...row, pinned: op.pinned };
    case "category": {
      const others = row.categories.filter((id) => id !== op.id);
      return { ...row, categories: op.member ? [...others, op.id] : others };
    }
    case "archive":
      return { ...row, archived: true };
    case "delete":
      return null;
  }
}

/** The pin button pins, or unpins when every selected note is pinned. */
export function pinTarget(rows: readonly PlanRow[]): boolean {
  return !(rows.length > 0 && rows.every((row) => row.pinned));
}

/** A category's check in the menu files the notes in it, or takes them out when all are in it. */
export function categoryTarget(rows: readonly PlanRow[], id: string): boolean {
  return !(rows.length > 0 && rows.every((row) => row.categories.includes(id)));
}

/** Whether "Move to archive" has anything to do: archived notes (search hits) cannot go again. */
export function archiveAvailable(rows: readonly PlanRow[]): boolean {
  return rows.some((row) => !row.archived);
}

/** The color every selected note has, `null` for a mixed selection. */
export function uniformColor(rows: readonly PlanRow[]): NoteColor | null {
  const first = rows[0]?.color;
  return first !== undefined && rows.every((row) => row.color === first) ? first : null;
}

// ---- Running an action over the notes ----------------------------------------------------------

export interface BatchResult<T> {
  done: T[];
  failed: { item: T; error: unknown }[];
}

/** How many notes one call to the backend carries: progress shows between the calls, and the
 * other writers of the notes folder get their turn. */
export const BULK_CHUNK = 50;

/**
 * Runs `step` for one chunk of the items after the other. `step` answers for each item of its
 * chunk, `null` or the error it failed with; a call that fails altogether fails its whole chunk.
 * A failed item is noted and the rest go on, unless `stops` says the error would hit every item
 * (the notes became read only): then the remaining chunks are not sent and count as failed,
 * unchanged, with that error. `progress` hears how many items are through.
 */
export async function runChunks<T>(
  items: readonly T[],
  step: (chunk: readonly T[]) => Promise<readonly unknown[]>,
  stops: (error: unknown) => boolean = () => false,
  progress: (done: number) => void = () => undefined,
  size: number = BULK_CHUNK,
): Promise<BatchResult<T>> {
  const result: BatchResult<T> = { done: [], failed: [] };
  for (let from = 0; from < items.length; from += size) {
    const chunk = items.slice(from, from + size);
    let errors: readonly unknown[];
    try {
      errors = await step(chunk);
    } catch (error) {
      errors = chunk.map(() => error);
    }
    let stop: { error: unknown } | null = null;
    for (const [index, item] of chunk.entries()) {
      // An answer that leaves a note out says nothing good about it.
      const error = index < errors.length ? errors[index] : "task";
      if (error === null) {
        result.done.push(item);
      } else {
        result.failed.push({ item, error });
        if (stops(error)) stop = { error };
      }
    }
    if (stop !== null) {
      for (const rest of items.slice(from + size)) {
        result.failed.push({ item: rest, error: stop.error });
      }
      break;
    }
    progress(from + chunk.length);
  }
  return result;
}

/** How far a running action is, and how far it was when a screen reader was last told. */
export interface Progress {
  done: number;
  total: number;
  spoken: number;
}

/** The progress after `done` of `total`; it is spoken anew only at each quarter. */
export function progressAt(before: Progress | null, done: number, total: number): Progress {
  const quarter = (count: number) => Math.floor((count * 4) / total);
  const spoken = before === null || quarter(done) > quarter(before.spoken) ? done : before.spoken;
  return { done, total, spoken };
}

/** Everything worked, some of it, or nothing. */
export function batchOutcome(result: BatchResult<unknown>): "all" | "partial" | "none" {
  if (result.failed.length === 0) return "all";
  return result.done.length === 0 ? "none" : "partial";
}

/** What a notice names: an action, or taking back the last one. */
export type NoticeKind =
  "color" | "pin" | "unpin" | "categoryAdd" | "categoryRemove" | "archive" | "delete" | "undo";

export function noticeKind(op: BulkOp): Exclude<NoticeKind, "undo"> {
  switch (op.kind) {
    case "color":
    case "archive":
    case "delete":
      return op.kind;
    case "pin":
      return op.pinned ? "pin" : "unpin";
    case "category":
      return op.member ? "categoryAdd" : "categoryRemove";
  }
}

const DONE_KEYS: Record<NoticeKind, PluralKey> = {
  color: "selection.done.color",
  pin: "selection.done.pin",
  unpin: "selection.done.unpin",
  categoryAdd: "selection.done.categoryAdd",
  categoryRemove: "selection.done.categoryRemove",
  archive: "selection.done.archive",
  delete: "selection.done.delete",
  undo: "selection.done.undo",
};

const PARTIAL_KEYS: Record<NoticeKind, MessageKey> = {
  color: "selection.partial.color",
  pin: "selection.partial.pin",
  unpin: "selection.partial.unpin",
  categoryAdd: "selection.partial.categoryAdd",
  categoryRemove: "selection.partial.categoryRemove",
  archive: "selection.partial.archive",
  delete: "selection.partial.delete",
  undo: "selection.partial.undo",
};

/** The text (a plural pair, `pluralKey`) that says an action went through for every note. */
export function doneKey(op: BulkOp | "undo"): PluralKey {
  return DONE_KEYS[op === "undo" ? "undo" : noticeKind(op)];
}

/** The text that says how many of the notes an action reached, and that the rest is unchanged. */
export function partialKey(op: BulkOp | "undo"): MessageKey {
  return PARTIAL_KEYS[op === "undo" ? "undo" : noticeKind(op)];
}
