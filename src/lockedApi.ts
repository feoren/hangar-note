// The commands of the locked private notes (ADR 0053; src-tauri/src/locked.rs). The notes area
// calls the `locked*` ones; a locked note on the desktop only the `lockedSticky*` ones and those
// marked "both", and never names its note. A call on an open note carries the session its window
// got at unlocking; once the notes are locked it is refused with the code `late`. Every answer is
// checked by lockedNotes.ts.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type { NoteFolder } from "./api";
import type { NoteColor } from "./colors";
import {
  parseCodeFile,
  parseCount,
  parseGone,
  parseHardware,
  parseId,
  parseIds,
  parseLockedList,
  parseLockedNote,
  parseLockedSaved,
  parseLockedStatus,
  parseLockedTrash,
  parseLockedVersions,
  parseLockedVersionText,
  parseMoveAnswer,
  parseMoves,
  parsePlainKeys,
  parseRemains,
  parseSetUp,
  parseStickyStatus,
  parseUnlocked,
  type PlainKey,
} from "./lockedNotes";

/** Draw the cover, drop every text and the code, then `lockedDrawn` and `lockedHandedOver`. */
export const LOCKED_COVER_EVENT = "locked-cover";
/** The state or the list changed: ask again. */
export const LOCKED_CHANGED_EVENT = "locked-changed";

type Args = Record<string, unknown>;

async function ask<T>(
  parse: (value: unknown) => T | null,
  command: string,
  args: Args = {},
): Promise<T> {
  const answer = parse(await invoke<unknown>(command, args));
  if (answer === null) throw new Error("The backend's answer is not what it promises");
  return answer;
}

const tell = (command: string, args: Args = {}) => invoke<null>(command, args);

/** Only what is sent to the window `label`: another one's cover is not this one's. */
const on = (event: string, label: string, handler: () => void): Promise<UnlistenFn> =>
  listen(
    event,
    () => {
      handler();
    },
    { target: label },
  );

export const onLockedCover = (label: string, handler: () => void) =>
  on(LOCKED_COVER_EVENT, label, handler);
export const onLockedChanged = (label: string, handler: () => void) =>
  on(LOCKED_CHANGED_EVENT, label, handler);

// ----- State --------------------------------------------------------------------------------------

export const lockedStatus = () => ask(parseLockedStatus, "locked_status");
/** Both: the words for a copy ("Conflict") and a note without a title, in the window's language. */
export const lockedSetNames = (label: string, untitled: string) =>
  tell("locked_set_names", { label, untitled });
export const lockedNewsRead = () => tell("locked_news_read");
/** 1, 5 or 15; the answer is what is stored. */
export const lockedSetMinutes = (minutes: number) =>
  ask(parseCount, "locked_set_minutes", { minutes });
/** Before the field for the code, the set-up or the list is shown. */
export const lockedEnter = () => tell("locked_enter");
/** Once none of it is on screen any more. */
export const lockedLeave = (session: number | null) => tell("locked_leave", { session });
/** Both: "Lock now". */
export const lockedLock = () => tell("locked_lock");
/** Both: the person typed, clicked or scrolled. */
export const lockedInput = (session: number) => tell("locked_input", { session });
/** Both: the cover is drawn, no text is left on screen. */
export const lockedDrawn = () => tell("locked_drawn");
/** Both: after the cover event, what was typed last or `null`. */
export const lockedHandedOver = (session: number, opening: number | null, text: string | null) =>
  tell("locked_handed_over", { session, opening, text });

// ----- Unlocking and set-up -------------------------------------------------------------------------

export const lockedUnlockCode = (vault: string | null, code: string) =>
  ask(parseUnlocked, "locked_unlock_code", { vault, code });
/** Windows Hello; only right after the person's click. */
export const lockedUnlockDevice = (vault: string | null) =>
  ask(parseUnlocked, "locked_unlock_device", { vault });
/** Both: "Cancel" while Windows Hello asks. */
export const lockedCancelPrompt = () => tell("locked_cancel_prompt");
/** "Put new notes here": makes the open vault writable and the home of new notes. */
export const lockedAllowWriting = (session: number) => tell("locked_allow_writing", { session });
/** "Put my file back" after `vaultFileChanged`. */
export const lockedReinstate = (session: number) => tell("locked_reinstate", { session });
/**
 * The new recovery code; shown once and kept nowhere else. `startOver` only after the person said yes
 * to the question: the new place then takes the one of notes neither code nor Hello opens any more.
 */
export const lockedBeginSetUp = (startOver: boolean) =>
  ask(parseSetUp, "locked_begin_set_up", { startOver });
export const lockedCancelSetUp = () => tell("locked_cancel_set_up");
export const lockedCopyCode = () => tell("locked_copy_code");
/** "Save as file": the backend's own dialog; `heading` is the file's first line. */
export const lockedSaveCode = (heading: string) =>
  ask(parseCodeFile, "locked_save_code", { heading });
export const lockedFinishSetUp = (first: string, second: string) =>
  ask(parseUnlocked, "locked_finish_set_up", { first, second });
/** Makes the key; with `unconfirmed` warn before `lockedAddDevice`. */
export const lockedPrepareDevice = (session: number) =>
  ask(parseHardware, "locked_prepare_device", { session });
export const lockedAddDevice = (session: number, acceptUnconfirmed: boolean) =>
  tell("locked_add_device", { session, acceptUnconfirmed });
export const lockedCancelDevice = () => tell("locked_cancel_device");
export const lockedRemoveDevice = (session: number) => tell("locked_remove_device", { session });

// ----- Notes, in the notes area ---------------------------------------------------------------------

export const lockedList = (session: number) => ask(parseLockedList, "locked_list", { session });
/** The ids of the notes that match. */
export const lockedSearch = (session: number, query: string) =>
  ask(parseIds, "locked_search", { session, query });
export const lockedOpen = (session: number, id: string) =>
  ask(parseLockedNote, "locked_open", { session, id });
/** The new note's id. */
export const lockedCreate = (session: number, title: string, text: string, color: NoteColor) =>
  ask(parseId, "locked_create", { session, title, text, color });
export const lockedRename = (session: number, id: string, title: string) =>
  tell("locked_rename", { session, id, title });
export const lockedSetColor = (session: number, id: string, color: NoteColor) =>
  tell("locked_set_color", { session, id, color });
/** Takes a note that is not `current` as it is. */
export const lockedAccept = (session: number, id: string, version: string) =>
  tell("locked_accept", { session, id, version });
export const lockedDelete = (session: number, id: string) => tell("locked_delete", { session, id });
/** For good, a new note nobody wrote in; `false` when it is no such one and stays. */
export const lockedDiscardBlank = (session: number, id: string) =>
  ask(parseGone, "locked_discard_blank", { session, id });
export const lockedTrash = (session: number) => ask(parseLockedTrash, "locked_trash", { session });
/** The id the note has now. */
export const lockedRestore = (session: number, id: string) =>
  ask(parseId, "locked_restore", { session, id });
export const lockedPurge = (session: number, id: string) => tell("locked_purge", { session, id });
export const lockedVersions = (session: number, id: string) =>
  ask(parseLockedVersions, "locked_versions", { session, id });
export const lockedReadVersion = (session: number, id: string, version: string) =>
  ask(parseLockedVersionText, "locked_read_version", { session, id, version });
export const lockedRestoreVersion = (session: number, id: string, version: string) =>
  ask(parseLockedSaved, "locked_restore_version", { session, id, version });

// ----- Texts ------------------------------------------------------------------------------------------

/** Both: at least twice a second while somebody types. */
export const lockedDraft = (session: number, opening: number, text: string) =>
  tell("locked_draft", { session, opening, text });
/** Both. After `saved-as-copy` the window goes on with that note. */
export const lockedSave = (session: number, opening: number, text: string) =>
  ask(parseLockedSaved, "locked_save", { session, opening, text });
export const lockedClose = (session: number, opening: number, text: string | null) =>
  tell("locked_close", { session, opening, text });
/** Both: the only way of a locked text onto the clipboard. */
export const lockedCopy = (session: number, text: string) => tell("locked_copy", { session, text });

// ----- On the desktop -----------------------------------------------------------------------------------

export const lockedToDesktop = (session: number, id: string) =>
  tell("locked_to_desktop", { session, id });
export const lockedStickyStatus = () => ask(parseStickyStatus, "locked_sticky_status");
/** Windows Hello; only right after the person's click. The code is typed in the notes area. */
export const lockedStickyUnlock = () => ask(parseStickyStatus, "locked_sticky_unlock");
export const lockedStickyOpen = (session: number) =>
  ask(parseLockedNote, "locked_sticky_open", { session });
/** Saves, leaves the desktop and closes the window. */
export const lockedStickyClose = (
  session: number | null,
  opening: number | null,
  text: string | null,
) => tell("locked_sticky_close", { session, opening, text });

// ----- "Lock note" and "Remove lock" ----------------------------------------------------------------------

export const lockedLockNote = (session: number, folder: NoteFolder, id: string) =>
  ask(parseMoveAnswer, "locked_lock_note", { session, folder, id });
export const lockedRemoveLock = (session: number, id: string) =>
  ask(parseMoveAnswer, "locked_remove_lock", { session, id });
export const lockedResumeMoves = () => ask(parseMoves, "locked_resume_moves");
/** Hidden plaintext without a record comes back into the list of its scope. */
export const lockedBringBack = (scope: string, title: string) =>
  ask(parsePlainKeys, "locked_bring_back", { scope, title });
/** Only after every stranded text was brought back; how many records went. */
export const lockedDiscardDamaged = () => ask(parseCount, "locked_discard_damaged");
/** Gives a move up; only behind a question. What of the plaintext stays. */
export const lockedDiscard = (journal: string) => ask(parseRemains, "locked_discard", { journal });
/** A plain note that came back stays the note it is. */
export const lockedAcceptPlain = (key: PlainKey) =>
  tell("locked_accept_plain", { scope: key.scope, id: key.id });
