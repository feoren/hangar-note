// Text appended to a note on disk (the inbox, ADR 0068) while it was being typed in: both are
// kept, so the save that was refused as `changed` needs no question. Only a pure append below a
// blank line counts; every other change outside stays the person's to decide.

const unixLines = (text: string) => text.replace(/\r\n?/g, "\n");

/** How often a save takes an append and tries again, as `TRIES` in the core does. */
export const APPEND_TRIES = 4;

/**
 * `mine` with what `theirs` added below `base`, or `null` when `theirs` is no such append. `base`
 * is the text both started from.
 */
export function mergeAppend(base: string, mine: string, theirs: string): string | null {
  const before = unixLines(base).trimEnd();
  const after = unixLines(theirs);
  if (before === "") {
    if (after.trim() === "") return null;
  } else if (!after.startsWith(`${before}\n\n`) || after.slice(before.length).trim() === "") {
    return null;
  }
  // Both already hold the same: nothing to add a second time.
  if (after.trimEnd() === mine.trimEnd()) return mine;
  const added = after.slice(before.length);
  // Nothing typed is left: the appended lines alone, their indent kept.
  if (mine.trim() === "") return added.replace(/^(?:[ \t]*\n)+/, "");
  // Line ends at the end only: a blank just typed stays.
  const typed = mine.replace(/\n+$/, "");
  return before === "" ? `${typed}\n\n${added}` : `${typed}${added}`;
}
