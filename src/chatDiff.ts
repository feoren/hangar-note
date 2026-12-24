// The line changes between the note and what the AI proposes (ADR 0050), for the preview in the
// editor. While the answer still streams, only as many old lines count as replaced as new ones
// came, so the rest of the note does not look struck through before the model got there.

export interface Hunk {
  /** Old lines `[from, to)` that go. */
  from: number;
  to: number;
  /** The lines that come in their place (before line `from` when nothing goes). */
  add: string[];
}

/** Above this many cells the middle part counts as one change instead of being matched. */
const MAX_CELLS = 4_000_000;

function matched(a: readonly string[], b: readonly string[]): [number, number][] {
  const width = b.length + 1;
  const table = new Uint32Array((a.length + 1) * width);
  const at = (i: number, j: number) => table[i * width + j] ?? 0;
  for (let i = a.length - 1; i >= 0; i -= 1) {
    for (let j = b.length - 1; j >= 0; j -= 1) {
      table[i * width + j] =
        a[i] === b[j] ? at(i + 1, j + 1) + 1 : Math.max(at(i + 1, j), at(i, j + 1));
    }
  }
  const pairs: [number, number][] = [];
  let i = 0;
  let j = 0;
  while (i < a.length && j < b.length) {
    if (a[i] === b[j]) {
      pairs.push([i, j]);
      i += 1;
      j += 1;
    } else if (at(i + 1, j) >= at(i, j + 1)) i += 1;
    else j += 1;
  }
  return pairs;
}

export function diffLines(base: string, next: string, done: boolean): Hunk[] {
  if (base === next) return [];
  const a = base.split("\n");
  const b = next.split("\n");
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start += 1;
  let end = 0;
  // A partial answer has no true end yet.
  if (done) {
    while (
      end < a.length - start &&
      end < b.length - start &&
      a[a.length - 1 - end] === b[b.length - 1 - end]
    ) {
      end += 1;
    }
  }
  const old = a.slice(start, a.length - end);
  const fresh = b.slice(start, b.length - end);
  const pairs = old.length * fresh.length <= MAX_CELLS ? matched(old, fresh) : [];
  pairs.push([old.length, fresh.length]);
  const hunks: Hunk[] = [];
  let i = 0;
  let j = 0;
  for (const [nextI, nextJ] of pairs) {
    if (nextI > i || nextJ > j) {
      hunks.push({ from: start + i, to: start + nextI, add: fresh.slice(j, nextJ) });
    }
    i = nextI + 1;
    j = nextJ + 1;
  }
  const last = hunks[hunks.length - 1];
  if (!done && last !== undefined && last.to === a.length) {
    last.to = Math.min(last.to, last.from + last.add.length);
  }
  return hunks.filter((hunk) => hunk.to > hunk.from || hunk.add.length > 0);
}
