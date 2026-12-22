// The "Update" button in the sidebar's head beside the app's name, as in Hangar, or at the top
// right of the notes while the sidebar is away (updatePlace.ts): there only while an update of
// Hangar Note waits, one click installs it. Pure, so the rules are tested.

import type { UpdateView } from "./api";
import type { Translate } from "./i18n";

/** The button for an update: its version, and whether the installation runs already. */
export interface UpdatePill {
  version: string;
  installing: boolean;
}

/**
 * The button for `view`, `null` when there is nothing to install: an update found, one being
 * installed, or one whose installation failed (a click tries again). A failed check offers
 * nothing, and neither does a build that does not update itself.
 */
export function updatePill(view: UpdateView): UpdatePill | null {
  if (!view.enabled) return null;
  switch (view.phase) {
    case "available":
      return { version: view.version, installing: false };
    case "installing":
      return { version: view.version, installing: true };
    case "failed":
      return view.step === "install" && view.version !== null
        ? { version: view.version, installing: false }
        : null;
    default:
      return null;
  }
}

/** The button's word with its padding and border on both sides, and the gap before the button. */
const PILL_PADDING = 22;
const PILL_GAP = 8;

/**
 * Whether the button's word fits beside the app's name in the sidebar's head, all in px: `room` from
 * the start of the name to the end of the button. The name is never cut for it; without the room
 * the button keeps only its icon.
 */
export function pillWordFits(room: number, name: number, word: number): boolean {
  return Math.ceil(name) + PILL_GAP + Math.ceil(word) + PILL_PADDING <= room;
}

/** Tooltip and accessible name: the version and that Hangar Note restarts afterwards. */
export function updatePillHint(pill: UpdatePill, t: Translate): string {
  return pill.installing ? t("update.installing") : t("update.pillHint", { version: pill.version });
}
