// The "Update" button at the top right of the notes, beside Hangar Drive's sign and the look
// switch (LookSwitch.tsx), as Hangar shows one at the top right of its sidebar: there only while
// an update of Hangar Note waits, one click installs it. Pure, so the rules are tested.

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

/** Tooltip and accessible name: the version and that Hangar Note restarts afterwards. */
export function updatePillHint(pill: UpdatePill, t: Translate): string {
  return pill.installing ? t("update.installing") : t("update.pillHint", { version: pill.version });
}
