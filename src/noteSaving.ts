// The way of one open note's text to its file (ADR 0071): what waits, on which version it was
// typed, and whether the file changed outside. Each pane has its own, so a save, a refusal or a
// change outside in one note never touches another. No React and no timers here; useNotePane.tsx
// decides when to save and what to tell the person.
//
// States of the open note's text, and what leads from one to the next:
//
//   clean      nothing waits
//   waiting    typed text waits (`put`); a save takes it (`flush`)
//   saving     its text is on the way; text typed meanwhile waits behind it, on the new version
//   failed     the save did not work: the text waits again, unless newer text already does
//   merging    the save was refused because text was appended to the file outside (the inbox,
//              ADR 0068): the text of both is on the way on the new version (appendMerge.ts)
//   conflict   the file changed outside in any other way: nothing more is sent until the note is read again
//              (`settle`) or left without its text (`drop`)
//
// Text leaves this object in two ways only: written to the very note it was typed in, or `drop`.

import { type NoteFolder } from "./api";
import { APPEND_TRIES, mergeAppend } from "./appendMerge";
import { noteKey, typedBase, type NoteRef } from "./notes";

/** Typed text on its way to its file, with the version it was typed on (sent as `expected`). */
export interface SaveJob {
  folder: NoteFolder;
  id: string;
  text: string;
  base: string;
  /**
   * The text of that version, which tells an append outside from any other change; `null`: not
   * known, so every change outside is the person's to decide.
   */
  stored: string | null;
}

export type SaveOutcome =
  /** `more`: text typed meanwhile waits for its own save. */
  | { kind: "saved"; job: SaveJob; more: boolean }
  | { kind: "tooLarge"; job: SaveJob }
  /** The file changed outside since the text was read. */
  | { kind: "changed"; job: SaveJob }
  | { kind: "failed"; job: SaveJob; error: unknown };

export interface SavePort {
  /** Writes against the version in `job.base` and answers the new one. */
  write: (job: SaveJob) => Promise<string>;
  tooLarge: (text: string) => boolean;
  isChanged: (error: unknown) => boolean;
  /** The file as it is now, `null` when it is gone. */
  read: (ref: NoteRef) => Promise<{ version: string; text: string } | null>;
  /** Text appended outside is in `job` now, below what was typed: an editor shows both. */
  appended: (job: SaveJob) => void;
  /** Told once per save that was tried, before `flush` answers. */
  done: (outcome: SaveOutcome) => void;
}

export interface NoteSaving {
  /** The note was read or created with this version and text: what is typed next rests on it. */
  opened: (ref: NoteRef, version: string, text?: string) => void;
  /** The version the text shown for `key` rests on, `null` for another note. */
  versionOf: (key: string) => string | null;
  /** Typed text of the open note; it replaces the text that waited. */
  typed: (folder: NoteFolder, id: string, text: string) => void;
  /** Text with a version of its own, for a note just created. */
  put: (job: SaveJob) => void;
  /** Text waits for its save. */
  waiting: () => boolean;
  /** Text waits, or a save was refused: the text here wins over a reading of the file. */
  waits: () => boolean;
  /**
   * Text is on its way to its file. A `flush` with nothing to save does not count: two steps that
   * each make sure of the same pane would wait for one another for ever.
   */
  busy: () => boolean;
  /** The file changed outside. */
  conflicted: () => boolean;
  /** The editor shows a text read anew: whatever was refused for the old one is over. */
  settle: () => void;
  /** Lets the unsaved text go; only the person decides that. */
  drop: () => void;
  /** Saves what waits, after the saves before it. `true`: nothing is left to save. */
  flush: () => Promise<boolean>;
  /** The last save asked for; another object than before means that one was asked for since. */
  running: () => Promise<boolean>;
}

export function createNoteSaving(port: () => SavePort): NoteSaving {
  let waiting: SaveJob | null = null;
  let base: { key: string; version: string; text: string | null } | null = null;
  /** The note whose file changed outside (`noteKey`). */
  let conflict: string | null = null;
  /**
   * Text of a note this pane no longer shows, typed as it was left: it goes to its own file, next
   * to what is typed now and never instead of it.
   */
  const aside: SaveJob[] = [];
  let underWay = false;
  /** Saves run one after the other, so each sends the version the one before it brought back. */
  let running: Promise<boolean> = Promise.resolve(true);
  // Read through a call: an await in between may have changed it.
  const newer = () => waiting;

  /** `job` waits next; text of another note that still waited keeps its own save. */
  const wait = (job: SaveJob) => {
    if (waiting !== null && noteKey(waiting) !== noteKey(job)) aside.push(waiting);
    waiting = job;
  };

  /** One save, from the text to what came of it. The text is the caller's again if it failed. */
  const send = async (
    job: SaveJob,
  ): Promise<{ version: string } | { refusal: Exclude<SaveOutcome, { kind: "saved" }> }> => {
    const { write, tooLarge, isChanged } = port();
    if (tooLarge(job.text)) return { refusal: { kind: "tooLarge", job } };
    try {
      return { version: await write(job) };
    } catch (error) {
      return {
        refusal: isChanged(error) ? { kind: "changed", job } : { kind: "failed", job, error },
      };
    }
  };

  /**
   * The refused save's note was only appended to outside: the text of both, to be sent on the new
   * version. `null` for every other change.
   */
  const withAppended = async (job: SaveJob): Promise<SaveJob | null> => {
    if (job.stored === null) return null;
    const fresh = await port().read({ folder: job.folder, id: job.id });
    if (fresh === null) return null;
    const key = noteKey(job);
    // Typed while it was refused and read: that text is the newest.
    const next = newer();
    const newest = next !== null && noteKey(next) === key ? next.text : job.text;
    const text = mergeAppend(job.stored, newest, fresh.text);
    if (text === null) return null;
    if (next !== null && noteKey(next) === key) waiting = null;
    if (base?.key === key) base = { key, version: fresh.version, text: fresh.text };
    const both = { ...job, text, base: fresh.version, stored: fresh.text };
    port().appended(both);
    return both;
  };

  /** `send` until nothing appended outside is in the way; `job` is what was sent last. */
  const deliver = async (first: SaveJob) => {
    let job = first;
    for (let tries = 1; ; tries += 1) {
      const answer = await send(job);
      if ("version" in answer || answer.refusal.kind !== "changed" || tries >= APPEND_TRIES) {
        return { job, answer };
      }
      let both: SaveJob | null;
      try {
        both = await withAppended(job);
      } catch (error) {
        // The file could not be read: a failed save, tried again later.
        return { job, answer: { refusal: { kind: "failed" as const, job, error } } };
      }
      if (both === null) return { job, answer };
      job = both;
    }
  };

  const saveWaiting = async (): Promise<boolean> => {
    const first = waiting;
    if (first === null) return true;
    const key = noteKey(first);
    // Changed outside: the text stays, the notice already says what to do.
    if (conflict === key) return false;
    waiting = null;
    const { job, answer } = await deliver(first);
    const next = newer();
    const sameNote = next !== null && noteKey(next) === key;
    if ("version" in answer) {
      // What was typed meanwhile, and what is typed next, continues the text just saved.
      if (base?.key === key) base = { key, version: answer.version, text: job.text };
      if (sameNote) {
        next.base = answer.version;
        next.stored = job.text;
      }
      port().done({ kind: "saved", job, more: next !== null });
      return true;
    }
    // Kept for the next attempt, unless newer text of this note replaced it meanwhile.
    if (next === null) waiting = job;
    else if (!sameNote) aside.push(job);
    if (answer.refusal.kind === "changed") conflict = key;
    port().done(answer.refusal);
    return false;
  };

  const saveNow = async (): Promise<boolean> => {
    let saved = await saveWaiting();
    for (const left of aside.splice(0)) {
      const { job, answer } = await deliver(left);
      if ("version" in answer) {
        // Written after all: what was refused for this note is over.
        if (conflict === noteKey(job)) conflict = null;
        port().done({ kind: "saved", job, more: waiting !== null });
        continue;
      }
      aside.push(job);
      port().done(answer.refusal);
      saved = false;
    }
    return saved;
  };

  return {
    opened: (ref, version, text) => {
      base = { key: noteKey(ref), version, text: text ?? null };
    },
    versionOf: (key) => (base?.key === key ? base.version : null),
    typed: (folder, id, text) => {
      const key = noteKey({ folder, id });
      const before = waiting === null ? null : { key: noteKey(waiting), version: waiting.base };
      const known = waiting !== null && before?.key === key ? waiting.stored : null;
      wait({
        folder,
        id,
        text,
        base: typedBase(key, before, base),
        stored: before?.key === key ? known : base?.key === key ? base.text : null,
      });
    },
    put: (job) => {
      wait({ ...job });
    },
    waiting: () => waiting !== null,
    waits: () => waiting !== null || aside.length > 0 || conflict !== null,
    busy: () => underWay,
    conflicted: () => conflict !== null,
    settle: () => {
      conflict = null;
    },
    drop: () => {
      waiting = null;
      aside.length = 0;
      conflict = null;
    },
    flush: () => {
      const run = async () => {
        if (waiting === null && aside.length === 0) return conflict === null;
        underWay = true;
        try {
          return await saveNow();
        } finally {
          underWay = false;
        }
      };
      running = running.then(run, run);
      return running;
    },
    running: () => running,
  };
}
