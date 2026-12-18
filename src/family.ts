// The Hangar family in the settings (ADR 0013): one row per sister app with its name, one sentence
// and exactly one button. "Open" starts the app once it is installed, "Learn more" opens its
// product page in the browser otherwise; both through the backend, which knows the program and
// the page, so the window only ever names an app. Hangar Backup writes no
// `install.json`, so it always reads "Learn more". Pure, so every choice is tested.

import type { FamilyApp, FamilyAppView } from "./api";
import type { MessageKey } from "./i18n";

export interface FamilyEntry {
  app: FamilyApp;
  name: MessageKey;
  sentence: MessageKey;
}

/** The sister apps in the order the settings list them. */
export const FAMILY: readonly FamilyEntry[] = [
  { app: "hangar", name: "family.hangar", sentence: "family.hangarLine" },
  { app: "hangar-drive", name: "family.hangarDrive", sentence: "family.hangarDriveLine" },
  { app: "hangar-backup", name: "family.hangarBackup", sentence: "family.hangarBackupLine" },
];

/** What a row's one button does. */
export type FamilyAction = "open" | "learnMore";

export function familyAction(installed: boolean): FamilyAction {
  return installed ? "open" : "learnMore";
}

export const FAMILY_ACTION_LABELS: Readonly<Record<FamilyAction, MessageKey>> = {
  open: "family.open",
  learnMore: "family.learnMore",
};

/** Each entry with what its button does, from the backend's answer. */
export function familyRows(
  views: readonly FamilyAppView[],
): (FamilyEntry & { action: FamilyAction })[] {
  return FAMILY.map((entry) => ({
    ...entry,
    action: familyAction(views.some((view) => view.app === entry.app && view.installed)),
  }));
}
