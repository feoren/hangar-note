// The text of an open locked note on its way to the backend (ADR 0053), in the notes area and on
// the desktop. Two rhythms: what was typed goes over as a draft while somebody types, so that a
// lock loses no more than a few characters, and it is saved in the quiet time of every other note.
// A save that fails keeps the text and is tried again. Stopped, it sends and says nothing more.

import type { LockedSaved } from "./lockedNotes";
import { SAVE_DELAY_MS, type SaveState } from "./saver";

/** The backend asks for the text at the latest 500 ms after a change. */
export const DRAFT_DELAY_MS = 400;
/** After a save that failed. */
export const RETRY_DELAY_MS = 5_000;

export interface WriterOptions {
  text: string;
  draft: (text: string) => Promise<unknown>;
  /** `null`: the text the backend has already, tried once more. */
  save: (text: string | null) => Promise<LockedSaved>;
  /** `error` only with "failed". */
  onState: (state: SaveState, error?: unknown) => void;
  onSaved: (saved: LockedSaved, text: string) => void;
  /** The notes were locked meanwhile: the text has to go. */
  onLate: () => void;
}

export interface LockedWriter {
  change: (text: string) => void;
  text: () => string;
  /** Whether something typed is not saved yet. */
  pending: () => boolean;
  /** `true` once everything typed is saved, `false` when it could not be. */
  flush: () => Promise<boolean>;
  stop: () => void;
}

export const isLate = (error: unknown): boolean => error === "late";

export function createLockedWriter(options: WriterOptions): LockedWriter {
  let text = options.text;
  let saved = options.text;
  /** What the backend was given last by a save, which counts as somebody writing. */
  let given: string | null = null;
  let stopped = false;
  let draftTimer: ReturnType<typeof setTimeout> | null = null;
  let saveTimer: ReturnType<typeof setTimeout> | null = null;
  let running: Promise<boolean> | null = null;

  const stop = () => {
    stopped = true;
    if (draftTimer !== null) clearTimeout(draftTimer);
    if (saveTimer !== null) clearTimeout(saveTimer);
    draftTimer = null;
    saveTimer = null;
    text = "";
    saved = "";
    given = null;
  };
  const late = () => {
    // The cover takes the text first; only then is it gone.
    options.onLate();
    stop();
  };

  const saveIn = (delay: number) => {
    if (saveTimer !== null) clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      saveTimer = null;
      void run();
    }, delay);
  };

  const once = async (): Promise<boolean> => {
    const sent = text;
    options.onState("saving");
    try {
      // The same text again would hold the time limit open for as long as a disk refuses.
      const again = given === sent;
      given = sent;
      const answer = await options.save(again ? null : sent);
      if (stopped) return true;
      saved = sent;
      given = null;
      options.onSaved(answer, sent);
    } catch (error) {
      if (stopped) return false;
      if (isLate(error)) {
        late();
        return false;
      }
      options.onState("failed", error);
      saveIn(RETRY_DELAY_MS);
      return false;
    }
    if (text !== saved) return once();
    options.onState("saved");
    return true;
  };

  const run = (): Promise<boolean> => {
    if (stopped) return Promise.resolve(false);
    if (saveTimer !== null) clearTimeout(saveTimer);
    saveTimer = null;
    running ??= once().finally(() => {
      running = null;
    });
    return running;
  };

  return {
    change: (next) => {
      if (stopped || next === text) return;
      text = next;
      options.onState("pending");
      saveIn(SAVE_DELAY_MS);
      // From the first change on, not after the last: somebody who never pauses is drafted too.
      draftTimer ??= setTimeout(() => {
        draftTimer = null;
        options.draft(text).catch((error: unknown) => {
          // Any other failure is the save's to tell.
          if (!stopped && isLate(error)) late();
        });
      }, DRAFT_DELAY_MS);
    },
    text: () => text,
    pending: () => text !== saved || running !== null,
    flush: () => (text === saved && running === null ? Promise.resolve(true) : run()),
    stop,
  };
}

/** Tells the backend that somebody is there, at most every five seconds. */
export const INPUT_PULSE_MS = 5_000;

export function createInputPulse(send: () => void, now: () => number = Date.now): () => void {
  let last = -Infinity;
  return () => {
    if (now() - last < INPUT_PULSE_MS) return;
    last = now();
    send();
  };
}
