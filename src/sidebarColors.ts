// The sidebar's colors as one row of dots (ADR 0040, 0041): the colors that shown notes have and
// those chosen in the filter, in the palette's order, each with how many of the shown notes carry
// it. Pure logic; Sidebar.tsx draws it.

import { paletteColors, type NoteColor, type OwnColor } from "./colors";

export interface ColorDot {
  color: NoteColor;
  /** Notes of the shown list with this color; 0 for a chosen color no shown note uses. */
  count: number;
}

/** A chosen color stays without notes, so its filter can always be switched off. */
export function colorDots(
  counts: ReadonlyMap<NoteColor, number>,
  chosen: ReadonlySet<NoteColor>,
  own: readonly OwnColor[] = [],
): ColorDot[] {
  return paletteColors(own, [...counts.keys(), ...chosen])
    .map((color) => ({ color, count: counts.get(color) ?? 0 }))
    .filter(({ color, count }) => count > 0 || chosen.has(color));
}
