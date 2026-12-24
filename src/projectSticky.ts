// What the notes area knows of sticky notes shown only with their project (ADR 0028): which
// notes the backend reports as hidden right now (`hidden_stickies`).

import type { HiddenSticky } from "./api";

/**
 * Whether the note `id` in the scope `folderKey` sits on the desktop but is hidden right now
 * because another project is active in Hangar. `false` while the scope is not known yet.
 */
export function isHiddenSticky(
  hidden: readonly HiddenSticky[],
  folderKey: string | null,
  id: string | null,
): boolean {
  return hiddenSticky(hidden, folderKey, id) !== null;
}

/** The entry of that note, `null` while it is not hidden. */
export function hiddenSticky(
  hidden: readonly HiddenSticky[],
  folderKey: string | null,
  id: string | null,
): HiddenSticky | null {
  if (folderKey === null || id === null) return null;
  return hidden.find((each) => each.folderKey === folderKey && each.id === id) ?? null;
}
