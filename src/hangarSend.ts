// "Send to Hangar": a note goes to a running agent session in Hangar, where it waits as a card
// until the person uses it there. This module holds what the dialog (HangarSendDialog.tsx), the
// notes area and the sticky note show: the words for a session's state, a session's name and
// details, the sentence for every answer, and which notes wait. Pure, so every answer is tested.

import type {
  HangarSendResult,
  HangarSession,
  HangarSessionState,
  HangarUnavailable,
  HangarWaiting,
} from "./api";
import { errorMessage } from "./errors";
import type { MessageKey, Params } from "./i18n";

/** A sentence and its numbers, for `t(key, params)`. */
export interface HangarText {
  key: MessageKey;
  params?: Params;
}

/** The short words for what a session is doing. */
export const HANGAR_STATE_TEXTS: Readonly<Record<HangarSessionState, MessageKey>> = {
  working: "hangar.state.working",
  waiting: "hangar.state.waiting",
  idle: "hangar.state.idle",
  starting: "hangar.state.starting",
};

/** What a session row shows: its name, its program unless that is the name, its folder. */
export interface SessionLabel {
  name: string;
  program: string | null;
  folder: string | null;
}

/** A session's name is its title; a session without one goes by its program. */
export function sessionLabel(session: HangarSession): SessionLabel {
  const title = session.title.trim();
  const program = session.program.trim();
  const name = title === "" ? program : title;
  const folder = session.folderName?.trim() ?? "";
  return {
    name,
    program: program === "" || program.toLowerCase() === name.toLowerCase() ? null : program,
    folder: folder === "" ? null : folder,
  };
}

/** The calm sentence the dialog shows instead of the list. */
export const HANGAR_UNAVAILABLE_TEXTS: Readonly<Record<HangarUnavailable, MessageKey>> = {
  "not-installed": "hangar.notInstalled",
  unreachable: "hangar.unreachable",
  busy: "hangar.busy",
  "not-delivered": "hangar.noList",
  refused: "hangar.noList",
};

/** Whether asking again can help: not while Hangar is not installed at all. */
export function canRetry(status: HangarUnavailable): boolean {
  return status !== "not-installed";
}

/** The sentence for a send that did not leave the note waiting, `null` for one that did. */
export function sendResultText(answer: HangarSendResult): HangarText | null {
  switch (answer.result) {
    case "waiting":
      return null;
    case "too-long":
      return { key: "hangar.tooLong", params: { chars: answer.chars, max: answer.max } };
    case "empty":
      return { key: "hangar.empty" };
    case "not-installed":
      return { key: "hangar.notInstalled" };
    case "unreachable":
      return { key: "hangar.unreachable" };
    case "busy":
      return { key: "hangar.busy" };
    case "not-delivered":
      return { key: "hangar.notDelivered" };
    case "gone":
      return { key: "hangar.gone" };
    case "queue-full":
      return { key: "hangar.queueFull" };
    case "refused":
      return { key: "hangar.refused" };
    case "old-key":
      return { key: "sharedNotes.oldKeySend" };
  }
}

/** The sentence for a send whose command itself failed (a storage or command code). */
export function sendErrorText(error: unknown): HangarText {
  return { key: errorMessage(error, "action")?.key ?? "error.failed" };
}

/** Whether the note `id` of the folder `folderKey` waits in Hangar. */
export function isWaiting(
  waiting: readonly HangarWaiting[],
  folderKey: string | null,
  id: string | null,
): boolean {
  if (folderKey === null || id === null) return false;
  return waiting.some((each) => each.folderKey === folderKey && each.id === id);
}

/** The waiting notes with `note` among them, once. */
export function withWaiting(
  waiting: readonly HangarWaiting[],
  note: HangarWaiting,
): readonly HangarWaiting[] {
  return isWaiting(waiting, note.folderKey, note.id) ? waiting : [...waiting, note];
}
