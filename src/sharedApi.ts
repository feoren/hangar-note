// The commands of the shared project notes (ADR 0021, "Commands"; src-tauri/src/shared.rs and
// shared_desk.rs). The notes area calls the `shared*` ones; a shared note on the desktop only the
// `sharedSticky*` ones, which take its note from the window's label, never from the window. A folder is named by its scope key, never by a path; every answer
// is checked by sharedNotes.ts before the window uses it, and an answer that is not what the
// backend promises rejects with an `Error`, so it reads as any other failure.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import { parseHangarSendResult, type HangarSendResult } from "./api";
import { isNoteColor, type NoteColor } from "./colors";
import { parseRollAnswer, type RollAnswer } from "./rollUp";
import type { NoteVersions, VersionText } from "./versions";
import {
  parseMoved,
  parseSaveCode,
  parseSaved,
  parseSharedNote,
  parseSharedRows,
  parseSharedStatus,
  parseSharedTrash,
  parseUnlock,
  parseSharedChanged,
  parseSharedHits,
  parseVersion,
  parseSharedVersions,
  parseVersionText,
  parseStickyLook,
  parseStickyNote,
  parseTeamOverview,
  SHARED_CHANGED_EVENT,
  SHARED_STICKY_CHANGED_EVENT,
  TEAM_CHANGED_EVENT,
  type Moved,
  type SaveCodeOutcome,
  type SavedOutcome,
  type SharedNote,
  type SharedHit,
  type SharedNoteRow,
  type SharedStatus,
  type SharedTrashRow,
  type StickyLook,
  type StickyLookChange,
  type StickyNote,
  type TeamOverview,
  type UnlockOutcome,
} from "./sharedNotes";

function checked<T>(value: T | null): T {
  if (value === null) throw new Error("The backend's answer is not what it promises");
  return value;
}

export const sharedStatus = (folderKey: string, label: string, untitled: string) =>
  invoke<unknown>("shared_status", { folderKey, label, untitled }).then((value): SharedStatus =>
    checked(parseSharedStatus(value)),
  );

/**
 * The "Team" level's view of one project folder (ADR 0022, "Team level"): whether its shared notes
 * are a team's and, open, their rows. Unlike `sharedStatus` it only reads: nothing is resolved or
 * sealed, the folder is neither watched nor searchable, and no sticky note comes back.
 */
export const sharedTeamOverview = (folderKey: string, untitled: string) =>
  invoke<unknown>("shared_team_overview", { folderKey, untitled }).then((value): TeamOverview =>
    checked(parseTeamOverview(value)),
  );

/**
 * Whether the "Team" level shows a team's folder now: Hangar's team poll keeps running for as long
 * as it does (and the notes area is shown), so the level hears `team-changed`.
 */
export const sharedTeamLevel = (shown: boolean) => invoke<null>("shared_team_level", { shown });

/**
 * The recovery code of a new setup, the same while the setup waits. Shown once in the setup
 * dialog and kept nowhere else.
 */
export const sharedPrepare = (folderKey: string) =>
  invoke<unknown>("shared_prepare", { folderKey }).then((value): string =>
    checked(typeof value === "string" ? value : null),
  );

export const sharedCancel = (folderKey: string) => invoke<null>("shared_cancel", { folderKey });

/** The code onto the clipboard; the backend clears it after 60 s if it is still there. */
export const sharedCopyCode = (folderKey: string) =>
  invoke<null>("shared_copy_code", { folderKey });

/** "Save as file": the backend's save dialog; refused inside any Git repository. */
export const sharedSaveCode = (folderKey: string, heading: string) =>
  invoke<unknown>("shared_save_code", { folderKey, heading }).then((value): SaveCodeOutcome =>
    checked(parseSaveCode(value)),
  );

export const sharedEnable = (folderKey: string, label: string, untitled: string) =>
  invoke<unknown>("shared_enable", { folderKey, label, untitled }).then((value): SharedStatus =>
    checked(parseSharedStatus(value)),
  );

/**
 * The person's yes to the shared notes a status showed as `changed`: `vault` is the id it named.
 * Another one meanwhile is not covered by it and shows as changed again.
 */
export const sharedAccept = (folderKey: string, vault: string, label: string, untitled: string) =>
  invoke<unknown>("shared_accept", { folderKey, vault, label, untitled }).then(
    (value): SharedStatus => checked(parseSharedStatus(value)),
  );

export const sharedUnlock = (folderKey: string, code: string, label: string, untitled: string) =>
  invoke<unknown>("shared_unlock", { folderKey, code, label, untitled }).then(
    (value): UnlockOutcome => checked(parseUnlock(value)),
  );

export const sharedList = (folderKey: string) =>
  invoke<unknown>("shared_list", { folderKey }).then((value): SharedNoteRow[] =>
    parseSharedRows(value),
  );

export const sharedRead = (folderKey: string, id: string) =>
  invoke<unknown>("shared_read", { folderKey, id }).then((value): SharedNote =>
    checked(parseSharedNote(value)),
  );

export const sharedCreate = (folderKey: string, title: string) =>
  invoke<unknown>("shared_create", { folderKey, title }).then((value): SharedNote =>
    checked(parseSharedNote(value)),
  );

export const sharedSave = (
  folderKey: string,
  id: string,
  text: string,
  version: string,
  label: string,
) =>
  invoke<unknown>("shared_save", { folderKey, id, text, version, label }).then(
    (value): SavedOutcome => checked(parseSaved(value)),
  );

/** A new title; answers the note's new version. */
export const sharedRename = (folderKey: string, id: string, title: string, version: string) =>
  invoke<unknown>("shared_rename", { folderKey, id, title, version }).then((value): string =>
    checked(parseVersion(value)),
  );

/** Into Hangar Note's own trash of the shared notes, only while the note is still at `version`. */
export const sharedDelete = (folderKey: string, id: string, version: string) =>
  invoke<null>("shared_delete", { folderKey, id, version });

export const sharedTrash = (folderKey: string) =>
  invoke<unknown>("shared_trash", { folderKey }).then((value): SharedTrashRow[] =>
    parseSharedTrash(value),
  );

/** Back from the trash; answers the id (a new one if the old id is taken meanwhile). */
export const sharedRestore = (folderKey: string, id: string) =>
  invoke<unknown>("shared_restore", { folderKey, id }).then((value): string =>
    checked(typeof value === "string" && value !== "" ? value : null),
  );

/** A private note of the project into its shared notes. */
export const sharedMoveIn = (folderKey: string, id: string) =>
  invoke<unknown>("shared_move_in", { folderKey, id }).then((value): Moved =>
    checked(parseMoved(value)),
  );

/** A shared note into the project's private notes; `id` of the answer is the private note. */
export const sharedMoveOut = (folderKey: string, id: string) =>
  invoke<unknown>("shared_move_out", { folderKey, id }).then((value): Moved =>
    checked(parseMoved(value)),
  );

/** A shared note's earlier versions with its text now (ADR 0023). */
export const sharedVersions = (folderKey: string, id: string) =>
  invoke<unknown>("shared_versions", { folderKey, id }).then((value): NoteVersions =>
    checked(parseSharedVersions(value)),
  );

/** One earlier version of a shared note, opened in memory for its preview. */
export const sharedReadVersion = (folderKey: string, id: string, version: string) =>
  invoke<unknown>("shared_read_version", { folderKey, id, version }).then((value): VersionText =>
    checked(parseVersionText(value)),
  );

/**
 * Brings an earlier version of a shared note back, only while the note is still at `expected`;
 * the text now is kept as a version first. Answers the note afterwards.
 */
export const sharedRestoreVersion = (
  folderKey: string,
  id: string,
  version: string,
  expected: string,
) =>
  invoke<unknown>("shared_restore_version", { folderKey, id, version, expected }).then(
    (value): SharedNote => checked(parseSharedNote(value)),
  );

/** A color for a shared note; answers the color as written. */
export const sharedSetColor = (folderKey: string, id: string, color: NoteColor) =>
  invoke<unknown>("shared_set_color", { folderKey, id, color }).then((value): NoteColor =>
    checked(isNoteColor(value) ? value : null),
  );

/**
 * The shared notes of the projects opened in this run that match `query`, title hits first; a
 * team's notes by their title only.
 */
export const sharedSearch = (query: string) =>
  invoke<unknown>("shared_search", { query }).then((value): SharedHit[] => parseSharedHits(value));

/**
 * Another program changed the shared notes of the project `folderKey` names (Hangar saved, a
 * `git pull`). Only the notes area hears it; a payload that is not one is left out.
 */
export function onSharedChanged(handler: (folderKey: string) => void): Promise<UnlistenFn> {
  return listen<unknown>(SHARED_CHANGED_EVENT, (event) => {
    const folderKey = parseSharedChanged(event.payload);
    if (folderKey !== null) handler(folderKey);
  });
}

/**
 * Hangar's team state changed, or Hangar started or quit (no payload): a team's shared notes may
 * open, close or take saves again. Only the notes area hears it.
 */
export function onTeamChanged(handler: () => void): Promise<UnlistenFn> {
  return listen<unknown>(TEAM_CHANGED_EVENT, () => {
    handler();
  });
}

// ---- A shared note on the desktop and sent to Hangar ------------------------------------------

/** Puts the shared note `id` of `folderKey` onto the desktop, or brings its sticky note forward. */
export const sharedToDesktop = (folderKey: string, id: string) =>
  invoke<null>("shared_to_desktop", { folderKey, id });

/**
 * Sends the saved text of a shared note to the agent session `session`. A team note under an old
 * key answers `old-key` and is not sent until `confirmed`.
 */
export const sendSharedToHangar = (
  folderKey: string,
  id: string,
  session: number,
  confirmed: boolean,
): Promise<HangarSendResult> =>
  invoke<unknown>("send_shared_to_hangar", { folderKey, id, session, confirmed }).then(
    parseHangarSendResult,
  );

/** The state of the calling sticky note's vault. */
export const sharedStickyStatus = (label: string, untitled: string) =>
  invoke<unknown>("shared_sticky_status", { label, untitled }).then((value): SharedStatus =>
    checked(parseSharedStatus(value)),
  );

/** The calling sticky note's note, scope key and look. */
export const sharedStickyRead = () =>
  invoke<unknown>("shared_sticky_read").then((value): StickyNote =>
    checked(parseStickyNote(value)),
  );

export const sharedStickySave = (id: string, text: string, version: string, label: string) =>
  invoke<unknown>("shared_sticky_save", { id, text, version, label }).then((value): SavedOutcome =>
    checked(parseSaved(value)),
  );

export const sharedStickyRename = (id: string, title: string, version: string) =>
  invoke<unknown>("shared_sticky_rename", { id, title, version }).then((value): string =>
    checked(parseVersion(value)),
  );

export const sharedStickySetLook = (change: StickyLookChange) =>
  invoke<unknown>("shared_sticky_set_look", { change }).then((value): StickyLook =>
    checked(parseStickyLook(value)),
  );

/** Rolls the calling shared sticky note up to its title bar or out again (ADR 0034). */
export const sharedStickyRoll = (rolledUp: boolean) =>
  invoke<unknown>("shared_sticky_roll", { rolledUp }).then((value): RollAnswer =>
    checked(parseRollAnswer(value)),
  );

/** Whether the calling shared sticky window is rolled up now; asked without reading the note. */
export const sharedStickyRolled = () => invoke<boolean>("shared_sticky_rolled");

/** Off the desktop; the notes area edits the note again. */
export const sharedStickyClose = () => invoke<null>("shared_sticky_close");

export const sendSharedStickyToHangar = (
  session: number,
  confirmed: boolean,
): Promise<HangarSendResult> =>
  invoke<unknown>("send_shared_sticky_to_hangar", { session, confirmed }).then(
    parseHangarSendResult,
  );

/** The state of this sticky note's vault may have changed (to its own label only). */
export function onSharedStickyChanged(label: string, handler: () => void): Promise<UnlistenFn> {
  return listen(
    SHARED_STICKY_CHANGED_EVENT,
    () => {
      handler();
    },
    { target: label },
  );
}
