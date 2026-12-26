// The small pictures of the list (ADR 0080): what was fetched is kept for this run of the window,
// and only a few are fetched at once. A row that scrolls out of sight before its turn is not
// fetched at all.

import { imageDataUrl } from "./noteImages";

/** How many pictures are fetched at once. */
const AT_ONCE = 3;
/** The most pictures kept in memory; one is a few KiB. */
const KEPT = 300;

export interface PictureJob {
  /** Changes whenever the picture may have: the note, its image and its last change. */
  key: string;
  load: () => Promise<unknown>;
}

type Listener = (address: string | null) => void;

export function createPictures(kept = KEPT) {
  const known = new Map<string, string | null>();
  const waiting = new Map<string, { job: PictureJob; listeners: Set<Listener> }>();
  const running = new Map<string, Set<Listener>>();

  const remember = (key: string, address: string | null) => {
    known.set(key, address);
    const [oldest] = known.keys();
    if (known.size > kept && oldest !== undefined) known.delete(oldest);
  };

  const start = () => {
    for (const [key, { job, listeners }] of waiting) {
      if (running.size >= AT_ONCE) return;
      waiting.delete(key);
      running.set(key, listeners);
      void job
        .load()
        .then((answer) => {
          const address = imageDataUrl(answer);
          remember(key, address);
          return address;
        })
        // Not kept: the next time the row comes into sight it is asked for again.
        .catch(() => null)
        .then((address) => {
          running.delete(key);
          for (const listener of listeners) listener(address);
          start();
        });
    }
  };

  return {
    /** What is known now: the address, `null` for no picture, else `undefined`. */
    known: (key: string) => known.get(key),
    /** Tells `listener` the picture once it is there; the answer takes the wish back. */
    want(job: PictureJob, listener: Listener): () => void {
      const listeners =
        running.get(job.key) ?? waiting.get(job.key)?.listeners ?? new Set<Listener>();
      listeners.add(listener);
      if (!running.has(job.key)) waiting.set(job.key, { job, listeners });
      start();
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) waiting.delete(job.key);
      };
    },
  };
}

export const listPictures = createPictures();
