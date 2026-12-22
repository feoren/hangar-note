// The sidebar's colors as one row of dots (ADR 0040): always all eight in the colors' own order, so a
// dot never moves, each with how many of the shown notes carry it. Pure logic; Sidebar.tsx draws it.

import { NOTE_COLORS, type NoteColor } from "./colors";

export interface ColorDot {
  color: NoteColor;
  /** Notes of the shown list with this color; 0 for a color no shown note uses. */
  count: number;
}

/**
 * The dots, or none while there is nothing to filter: no shown note has a color and none is chosen
 * (a chosen one stays, so its filter can always be switched off).
 */
export function colorDots(
  counts: ReadonlyMap<NoteColor, number>,
  chosen: ReadonlySet<NoteColor>,
): ColorDot[] {
  const dots = NOTE_COLORS.map((color) => ({ color, count: counts.get(color) ?? 0 }));
  return dots.some(({ color, count }) => count > 0 || chosen.has(color)) ? dots : [];
}
