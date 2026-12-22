// The width a person gave an image of a note (ADR 0038): `![Name|400](assets/...)`. It stands at the
// end of the alternative text, as Obsidian writes it, so the text stays plain Markdown and the same
// image can have two sizes in one note. This module holds the rule and the sums; the handle in the
// editor is editorImageSize.ts. The backend knows the same rule (`shown_name` in images.rs), both
// are held to withoutImages.cases.json.

/** The narrowest and the widest width that counts, in CSS pixels; any other number is a name. */
export const MIN_IMAGE_WIDTH = 40;
export const MAX_IMAGE_WIDTH = 4000;

/** What one press of an arrow key changes, alone and with Shift. */
export const WIDTH_STEP = 10;
export const WIDTH_LEAP = 50;

// 40 to 4000 without leading zeros. In a table the bar has to be escaped (`\|`).
const WIDTH_END = /\\?\|([4-9]\d|[1-9]\d{2}|[1-3]\d{3}|4000)$/;

export interface NamedWidth {
  name: string;
  /** `null`: the automatic size. */
  width: number | null;
}

/** The name and the width in the alternative text of an image link. */
export function splitWidth(alt: string): NamedWidth {
  const match = WIDTH_END.exec(alt);
  return match === null
    ? { name: alt, width: null }
    : { name: alt.slice(0, match.index), width: Number(match[1]) };
}

/** `alt` without its width: what a person reads. */
export function imageName(alt: string): string {
  return splitWidth(alt).name;
}

/** The change that gives the alternative text `alt` another width: its end from `from` on. */
export function widthChange(
  alt: string,
  width: number | null,
  inTable: boolean,
): { from: number; insert: string } {
  let { name } = splitWidth(alt);
  // What is left has to be automatic, also where two widths stood behind each other.
  if (width === null) while (splitWidth(name).width !== null) name = imageName(name);
  const bar = inTable ? "\\|" : "|";
  return { from: name.length, insert: width === null ? "" : `${bar}${String(width)}` };
}

export interface WidthBounds {
  min: number;
  max: number;
}

/**
 * How narrow and how wide an image `natural` pixels wide can be drawn in a text `room` wide: never
 * enlarged, never beyond the text. `null` when it is too small to have a choice.
 */
export function widthBounds(natural: number, room: number): WidthBounds | null {
  const max = Math.floor(Math.min(natural, room, MAX_IMAGE_WIDTH));
  return max > MIN_IMAGE_WIDTH ? { min: MIN_IMAGE_WIDTH, max } : null;
}

/**
 * `width` within `bounds`, on the way from the width `start`. A tall image can be drawn narrower than
 * any width that can be noted: it stays as it is until it is made wider.
 */
export function clampWidth(width: number, { min, max }: WidthBounds, start: number): number {
  if (start < min && width <= start) return start;
  return Math.round(Math.min(max, Math.max(min, width)));
}

/** The width a key on the handle asks for, within `bounds` or not; `null` for a key that asks none. */
export function widthForKey(
  key: string,
  shift: boolean,
  width: number,
  bounds: WidthBounds,
): number | null {
  const step = shift ? WIDTH_LEAP : WIDTH_STEP;
  if (key === "ArrowLeft" || key === "ArrowDown") return width - step;
  if (key === "ArrowRight" || key === "ArrowUp") return width + step;
  if (key === "Home") return bounds.min;
  if (key === "End") return bounds.max;
  return null;
}
