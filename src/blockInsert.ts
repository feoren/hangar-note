// Putting a block (table, code, divider) where a line stands (ADR 0060). Markdown needs a blank
// line around it, or it grows into the paragraph next to it: a `---` right under text would even
// turn that text into a heading. Pure.

export interface BlockPlace {
  /** The line that is replaced, without what asked for the block. */
  line: string;
  /** The lines above and below; `null` at the start or the end of the note. */
  above: string | null;
  below: string | null;
}

/** A list, task or heading mark alone, or nothing at all: the block takes the line's place. */
const EMPTY_LINE = /^\s*(?:(?:[-*+]|\d+[.)])(?:\s+\[[ xX]\])?|#{1,6})?\s*$/;

const blank = (line: string | null) => line === null || line.trim() === "";

/**
 * The text that replaces the line, and where `block` starts in it. `room` asks for a line below
 * the block, for the cursor to go on (after a divider).
 */
export function blockText(
  { line, above, below }: BlockPlace,
  block: string,
  room = false,
): { insert: string; at: number } {
  const kept = line.trimEnd();
  const before = EMPTY_LINE.test(kept) ? (blank(above) ? "" : "\n") : `${kept}\n\n`;
  const after = room || !blank(below) ? "\n" : "";
  return { insert: `${before}${block}${after}`, at: before.length };
}
