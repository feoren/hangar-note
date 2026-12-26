// The clean-up page's rules (ADR 0073): what makes a note matter, and which notes an action
// takes. Nothing is ever chosen by itself. Pure.

import type { CleanupNote, CleanupScan } from "./api";
import type { MessageKey } from "./i18n";
import { isAway } from "./snooze";

export const cleanupKey = (note: { folderKey: string; id: string }) =>
  `${note.folderKey}\n${note.id}`;

const FLAGS: readonly (readonly [keyof CleanupNote, MessageKey])[] = [
  ["pinned", "cleanup.flag.pinned"],
  ["onDesktop", "cleanup.flag.onDesktop"],
  ["inbox", "cleanup.flag.inbox"],
  ["tasks", "cleanup.flag.tasks"],
  ["reminder", "cleanup.flag.reminder"],
  ["files", "cleanup.flag.files"],
  ["linked", "cleanup.flag.linked"],
];

/** Why one should look twice before this note goes, on the day `today`. */
export function cleanupFlags(note: CleanupNote, today: string): MessageKey[] {
  const flags = FLAGS.filter(([field]) => note[field] === true).map(([, key]) => key);
  return isAway(note.snooze, today) ? ["cleanup.flag.snoozed", ...flags] : flags;
}

/** A note on the desktop is its sticky note's: it is closed there first. */
export const selectable = (note: CleanupNote) => !note.onDesktop;

/** The chosen notes the page still shows, in its order. */
export function selectedNotes(scan: CleanupScan, chosen: ReadonlySet<string>): CleanupNote[] {
  return [...scan.empty, ...scan.duplicates.flat(), ...scan.old].filter(
    (note) => selectable(note) && chosen.has(cleanupKey(note)),
  );
}

/** How many groups of equal notes would keep no copy. */
export function emptiedGroups(scan: CleanupScan, chosen: ReadonlySet<string>): number {
  return scan.duplicates.filter((group) =>
    group.every((note) => selectable(note) && chosen.has(cleanupKey(note))),
  ).length;
}
