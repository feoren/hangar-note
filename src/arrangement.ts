// Which note pane sits in which zone of the snap layout (ADR 0071). Pure transitions, so every way
// to open, swap, close or enlarge a note goes through one tested place.
//
// The notes area has four panes for good, each with its own editor, saving and undo
// (useNotePane.tsx); a layout only decides which of them show and where. Moving a note to another
// zone moves its pane, never its text, so nothing typed can end up in another note.
//
// The rules are those of Hangar's panes (its src/split.ts, MIT, same owner): the same number of
// zones swaps, another number fills again in reading order, and a note opened from the list takes
// an empty pane before it takes the focused one.

import { zoneCount, type LayoutId } from "./snapLayouts";

/** The most notes side by side: the zones of the largest layout. */
export const PANE_COUNT = 4;

export interface Arrangement {
  layout: LayoutId;
  /** The pane in each zone, every one of them different. */
  slots: readonly number[];
  /** The focused pane, always one of `slots`: the keys, the menus and the chat act on it. */
  focus: number;
  /** The focused pane fills the area alone; the others wait behind it, alive and saved. */
  large: boolean;
}

export const ONE_NOTE: Arrangement = { layout: "single", slots: [0], focus: 0, large: false };

/** Whether a pane holds a note. A pane out of the arrangement never does. */
export type Filled = (pane: number) => boolean;

/** A step to another arrangement: `closing` are the notes that must be saved and closed first. */
export interface Step {
  next: Arrangement;
  closing: number[];
}

const ALL = Array.from({ length: PANE_COUNT }, (_, pane) => pane);

function closingOf(before: Arrangement, next: Arrangement, filled: Filled): number[] {
  return before.slots.filter((pane) => filled(pane) && !next.slots.includes(pane));
}

/** `panes` cut to `room`: the focused one stays, then the others in their order. */
function trimmed(panes: readonly number[], room: number, focus: number): number[] {
  if (panes.length <= room) return [...panes];
  const kept = new Set(panes.includes(focus) && room > 0 ? [focus] : []);
  for (const pane of panes) if (kept.size < room) kept.add(pane);
  return panes.filter((pane) => kept.has(pane));
}

/** `panes` first, then empty ones, until every zone has its pane. */
function topUp(panes: readonly number[], count: number, filled: Filled): number[] {
  const slots = [...panes];
  for (const pane of ALL.filter((each) => !filled(each))) {
    if (slots.length >= count) break;
    if (!slots.includes(pane)) slots.push(pane);
  }
  return slots;
}

/** Another layout for the notes shown: they keep their order, the focused one always stays. */
export function arranged(now: Arrangement, layout: LayoutId, filled: Filled): Step {
  const count = zoneCount(layout);
  let slots: readonly number[] = now.slots;
  if (count !== now.slots.length) {
    const notes = now.slots.filter(filled);
    slots = topUp(trimmed(notes, count, now.focus), count, filled);
  }
  const next: Arrangement = {
    layout,
    slots,
    focus: slots.includes(now.focus) ? now.focus : (slots[0] ?? 0),
    large: false,
  };
  return { next, closing: closingOf(now, next, filled) };
}

/**
 * The note in `pane`, or with `null` a note not open yet, goes into `zone` of `layout`. In a layout
 * with as many zones it changes places with the note there, or takes that note's pane; in another
 * layout the other notes fill the zones around it in their order. `next.focus` is the pane to open
 * a new note in.
 */
export function placed(
  now: Arrangement,
  layout: LayoutId,
  zone: number,
  pane: number | null,
  filled: Filled,
): Step {
  const count = zoneCount(layout);
  const at = Math.min(Math.max(zone, 0), count - 1);
  let slots: number[];
  let own: number;
  if (count === now.slots.length) {
    slots = [...now.slots];
    const there = slots[at] ?? 0;
    own = pane ?? there;
    const from = slots.indexOf(own);
    if (from >= 0) slots[from] = there;
    slots[at] = own;
  } else {
    const others = now.slots.filter((each) => each !== pane && filled(each));
    const kept = trimmed(others, count - 1, now.focus);
    // For a note not open yet an empty pane, else the one whose note has no room any more.
    own =
      pane ??
      ALL.find((each) => !filled(each) && !kept.includes(each)) ??
      others.find((each) => !kept.includes(each)) ??
      0;
    const around = topUp(kept, count, (each) => filled(each) || each === own).slice(0, count - 1);
    slots = [...around.slice(0, at), own, ...around.slice(at)];
  }
  const next: Arrangement = { layout, slots, focus: own, large: false };
  return { next, closing: closingOf(now, next, filled) };
}

/** The layout with one zone less, for a pane that is closed. */
const SMALLER: Record<LayoutId, LayoutId> = {
  single: "single",
  pair: "single",
  rows: "single",
  triple: "pair",
  mainStack: "pair",
  quad: "mainStack",
};

/** Closes a pane: the others share its room. The last one only loses its note. */
export function closed(now: Arrangement, pane: number, filled: Filled): Step {
  const zone = now.slots.indexOf(pane);
  if (zone < 0) return { next: now, closing: [] };
  if (now.layout === "single") {
    return { next: { ...now, large: false }, closing: filled(pane) ? [pane] : [] };
  }
  const slots = now.slots.filter((each) => each !== pane);
  const next: Arrangement = {
    layout: SMALLER[now.layout],
    slots,
    focus: pane === now.focus ? (slots[Math.min(zone, slots.length - 1)] ?? 0) : now.focus,
    large: now.large && pane !== now.focus,
  };
  return { next, closing: filled(pane) ? [pane] : [] };
}

/** The zone of a pane, `null` while it is not part of the arrangement. */
export function zoneOf(now: Arrangement, pane: number): number | null {
  const zone = now.slots.indexOf(pane);
  return zone < 0 ? null : zone;
}

/** The focus on another pane of the arrangement; a note made large hands its room over. */
export function focusedOn(now: Arrangement, pane: number): Arrangement {
  return pane === now.focus || !now.slots.includes(pane) ? now : { ...now, focus: pane };
}

/** F6 and Shift+F6: the next or the previous pane in reading order, around the ends. */
export function focusStepped(now: Arrangement, step: 1 | -1): Arrangement {
  const count = now.slots.length;
  const zone = Math.max(0, now.slots.indexOf(now.focus));
  return focusedOn(now, now.slots[(zone + step + count) % count] ?? now.focus);
}

/** The focused pane alone over the whole area, and back to its place among the others. */
export function largeToggled(now: Arrangement, pane = now.focus): Arrangement {
  if (now.layout === "single" || !now.slots.includes(pane)) return now;
  return { ...now, focus: pane, large: !(now.large && pane === now.focus) };
}

/**
 * The pane a note opened from the list goes to: the focused one while it is empty, else the first
 * empty one, else it takes the focused one's place. `alone`: only the focused pane is in sight, so
 * a note never opens where nobody sees it.
 */
export function paneToOpen(now: Arrangement, filled: Filled, alone: boolean): number {
  if (alone || now.large || !filled(now.focus)) return now.focus;
  return now.slots.find((pane) => !filled(pane)) ?? now.focus;
}

/**
 * Where "Open beside" puts a note not open yet: into an empty pane, else into the layout one zone
 * larger, beside the focused note. Four notes fill the largest one: the last other pane gives its
 * place.
 */
export function besideTarget(now: Arrangement, filled: Filled): { layout: LayoutId; zone: number } {
  const empty = now.slots.findIndex((pane) => !filled(pane));
  if (empty >= 0) return { layout: now.layout, zone: empty };
  switch (now.layout) {
    case "single":
      return { layout: "pair", zone: 1 };
    case "pair":
    case "rows":
      return { layout: "mainStack", zone: 2 };
    case "triple":
    case "mainStack":
      return { layout: "quad", zone: 3 };
    case "quad": {
      const last = now.slots.length - 1;
      return { layout: "quad", zone: now.slots[last] === now.focus ? last - 1 : last };
    }
  }
}
