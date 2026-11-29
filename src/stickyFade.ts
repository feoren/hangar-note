// A sticky note that turns see-through while it is not in use (ADR 0018): only when the person
// switched it on for this note, the pointer is elsewhere, its window has no focus and its menu is
// closed. Its window is built transparent, so the note's own opacity lets the desktop and the
// windows behind it show through; it never goes so far that the note cannot be found again, and
// it stays a normal window under the pointer, so pointing at it brings it back at once.

/** How opaque a faded note stays: text and color remain readable. */
export const FADED_OPACITY = 0.6;

export interface FadeInputs {
  /** The note's own setting ("See-through when not in use"). */
  seeThrough: boolean;
  /** The pointer is over the note's window. */
  pointerInside: boolean;
  /** The note's window is the active one. */
  windowFocused: boolean;
  /** Its menu is open: the person is choosing something in it. */
  menuOpen: boolean;
}

/** Whether the note shows faded now. */
export function isFaded(inputs: FadeInputs): boolean {
  return inputs.seeThrough && !inputs.pointerInside && !inputs.windowFocused && !inputs.menuOpen;
}

/** The custom property the style sheet takes the faded opacity from (`.note.faded`). */
export function fadeVariables(): Record<string, string> {
  return { "--note-faded-opacity": String(FADED_OPACITY) };
}
