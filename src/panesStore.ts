// The notes side by side across a restart (ADR 0071): the layout, how its panes share the room,
// and which note was in which one. Like the line numbers (lineNumbersChoice.ts) this lives in the
// webview's localStorage: it is about this window alone. A note is kept by its folder's key and its
// ID only, never by title, text or path, and whatever is stored is checked like any input.

import { parsePaneRatios, type PaneRatios } from "./paneRatios";
import { isLayoutId, zoneCount, type LayoutId } from "./snapLayouts";

export const PANES_KEY = "hangar-note.area.panes";

export interface StoredNote {
  /** The backend's key of the folder: `general` or 32 hex digits. */
  folderKey: string;
  id: string;
}

export interface StoredPanes {
  layout: LayoutId;
  /** The zone with the focus. */
  focus: number;
  /** The note of each zone, `null` for an empty one. */
  notes: (StoredNote | null)[];
  ratios: PaneRatios;
}

export const NO_PANES: StoredPanes = { layout: "single", focus: 0, notes: [null], ratios: {} };

/** Longer than any key or ID the backend gives. */
const MAX_KEY = 200;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseNote(value: unknown): StoredNote | null {
  if (!isRecord(value)) return null;
  const { folderKey, id } = value;
  if (typeof folderKey !== "string" || typeof id !== "string") return null;
  if (folderKey === "" || id === "" || folderKey.length > MAX_KEY || id.length > MAX_KEY)
    return null;
  return { folderKey, id };
}

/** What was stored; anything missing or malformed counts as one note alone. */
export function parsePanes(raw: string | null): StoredPanes {
  if (raw === null) return NO_PANES;
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return NO_PANES;
  }
  if (!isRecord(value)) return NO_PANES;
  const ratios = parsePaneRatios(value["ratios"]);
  const layout = value["layout"];
  if (!isLayoutId(layout)) return { ...NO_PANES, ratios };
  const count = zoneCount(layout);
  const list: unknown[] = Array.isArray(value["notes"]) ? value["notes"] : [];
  const seen = new Set<string>();
  const notes = Array.from({ length: count }, (_, zone) => {
    const note = parseNote(list[zone]);
    if (note === null) return null;
    // One note never shows twice.
    const key = `${note.folderKey}/${note.id}`;
    if (seen.has(key)) return null;
    seen.add(key);
    return note;
  });
  const focus = value["focus"];
  return {
    layout,
    focus:
      typeof focus === "number" && Number.isInteger(focus) && focus >= 0 && focus < count
        ? focus
        : 0,
    notes,
    ratios,
  };
}

export function readPanes(): StoredPanes {
  try {
    return parsePanes(window.localStorage.getItem(PANES_KEY));
  } catch {
    return NO_PANES;
  }
}

/** Kept for the next start; storage that refuses costs only that. */
export function writePanes(panes: StoredPanes): void {
  try {
    window.localStorage.setItem(PANES_KEY, JSON.stringify(panes));
  } catch {
    // The arrangement still holds while the app runs.
  }
}

/** Forgets the arrangement, as a new installation has none. For tests. */
export function forgetPanes(): void {
  try {
    window.localStorage.removeItem(PANES_KEY);
  } catch {
    // Nothing was kept then.
  }
}
