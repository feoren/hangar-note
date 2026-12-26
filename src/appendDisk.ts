// Test support: a note's file whose readings and writings wait until the test lets them through,
// so typing and appends can fall anywhere between them.

export interface SlowDisk {
  text: () => string;
  version: () => string;
  /** Text appended by another writer, as the inbox does it. */
  append: (added: string) => void;
  read: () => Promise<{ text: string; version: string }>;
  write: (text: string, expected: string | undefined) => Promise<string>;
  /** The oldest waiting reading or writing, or `null` when none waits. */
  next: () => ((fail: boolean) => void) | null;
}

export function slowDisk(text: string, version: string): SlowDisk {
  let stored = text;
  let now = version;
  let count = 0;
  const waiting: ((fail: boolean) => void)[] = [];
  const later = <T>(run: () => T) =>
    new Promise<T>((resolve, reject) => {
      waiting.push((fail) => {
        if (fail) {
          reject(new Error("io"));
          return;
        }
        try {
          resolve(run());
        } catch (error) {
          reject(error instanceof Error ? error : new Error(String(error)));
        }
      });
    });
  const changed = (next: string) => {
    stored = next;
    count += 1;
    now = `disk-${String(count)}`;
  };
  return {
    text: () => stored,
    version: () => now,
    append: (added) => {
      changed(`${stored.trimEnd()}\n\n${added}\n`);
    },
    read: () => later(() => ({ text: stored, version: now })),
    write: (next, expected) =>
      new Promise<string>((resolve, reject) => {
        later(() => {
          // The backend's code, as `invoke` rejects with it.
          if (expected !== now) return null;
          changed(next);
          return now;
        }).then((made) => {
          // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
          if (made === null) reject("changed");
          else resolve(made);
        }, reject);
      }),
    next: () => waiting.shift() ?? null,
  };
}

/** A small seeded generator, so a failing run can be repeated. */
export function seeded(seed: number): (below: number) => number {
  let state = seed;
  return (below) => {
    state = (state * 48271) % 2147483647;
    return state % below;
  };
}

/** How often `token` stands in `text` as a word of its own. */
export const timesIn = (text: string, token: string) =>
  text.split(/\s+/).filter((word) => word === token).length;
