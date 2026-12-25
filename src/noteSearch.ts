// Finding words in the text of one note, without the editor (editorFind.ts draws and replaces).
// Plain text only, no patterns: a dot is a dot. A place holds whole characters as a person sees
// them: a search for "e" never takes the letter out of an "e" with an accent of its own, nor one
// person out of a family. A letter and its accent count alike in one piece or in two.

export interface SearchFor {
  query: string;
  matchCase: boolean;
  wholeWord: boolean;
}

/** One place in the text. */
export interface Place {
  from: number;
  to: number;
}

/** The longest selection taken over into the search field. */
export const TAKEN_LENGTH = 100;

/**
 * Upper and lower case alike, one unit for one unit, so a place found here is one in the text.
 * "İ" is the one letter whose small form is longer; "ς" is "σ" at the end of a Greek word, and
 * which of the two a capital becomes depends on its neighbours.
 */
export function fold(text: string): string {
  return text.replaceAll("\u0130", "i").toLowerCase().replaceAll("ς", "σ");
}

const WORD = /[\p{L}\p{N}\p{M}_]/u;

/** The whole character that ends right before `at`, `""` at the start. */
function before(text: string, at: number): string {
  const low = text.charCodeAt(at - 1);
  return text.slice(low >= 0xdc00 && low <= 0xdfff ? at - 2 : at - 1, at);
}

/** The whole character that starts at `at`, `""` at the end. */
function after(text: string, at: number): string {
  const code = text.codePointAt(at);
  return code === undefined ? "" : String.fromCodePoint(code);
}

/** Whether a word goes on across `at`. */
function insideWord(text: string, at: number): boolean {
  return at > 0 && at < text.length && WORD.test(before(text, at)) && WORD.test(after(text, at));
}

/** Where two characters may belong together: accents, joiners, flags, skin tones, Korean letters. */
const JOINS =
  /[\p{M}\p{Cf}\p{Emoji_Modifier}\p{Regional_Indicator}\p{Grapheme_Extend}\u0d4e\u0e33\u0eb3\u1100-\u11ff\ua960-\ua97f\ud7b0-\ud7ff\u{111c2}\u{111c3}\u{1193f}\u{11941}\u{11a3a}\u{11a84}-\u{11a89}\u{11d46}\u{11f02}]/u;

let segmenter: Intl.Segmenter | null = null;

/**
 * Tells whether a character as a person sees it ends or starts at a place of `text`. Hardly any
 * place needs the segmenter; where one does, only the stretch around it is taken apart, and kept
 * for the next question.
 */
function edgesOf(text: string): (at: number) => boolean {
  /** Certain without looking further: nothing on either side joins its neighbour. */
  const plain = (at: number): boolean => {
    if (at <= 0 || at >= text.length) return true;
    const [left, right] = [text.charCodeAt(at - 1), text.charCodeAt(at)];
    if (left < 0x300 && right < 0x300) return true;
    if (left >= 0xd800 && left <= 0xdbff && right >= 0xdc00 && right <= 0xdfff) return false;
    return !JOINS.test(before(text, at)) && !JOINS.test(after(text, at));
  };
  let from = 0;
  let to = 0;
  let edges = new Set<number>();
  return (at) => {
    if (plain(at)) return true;
    if (at <= from || at >= to) {
      from = at - 1;
      while (!plain(from)) from -= 1;
      to = at + 1;
      while (!plain(to)) to += 1;
      segmenter ??= new Intl.Segmenter(undefined, { granularity: "grapheme" });
      const start = from;
      const parts = segmenter.segment(text.slice(from, to));
      edges = new Set(Array.from(parts, ({ index }) => start + index));
    }
    return edges.has(at);
  };
}

/** A letter with its accents, or a Korean syllable, in several pieces. */
const PIECES = /\P{M}\p{M}+|[\u1100-\u1112][\u1161-\u1175][\u11a8-\u11c2]?/gu;

/**
 * The text with every letter in as few pieces as it can have, and the way back: `original` tells
 * where a place of it is in `text`, asked from the start to the end.
 */
function composed(text: string): { text: string; original: (at: number) => number } {
  /** After each letter that got shorter: where, and by how much the text is shorter up to there. */
  const shifts: { at: number; by: number }[] = [];
  let by = 0;
  const whole = /[\u0300-\uffff]/.test(text)
    ? text.replace(PIECES, (pieces, offset: number) => {
        const one = pieces.normalize("NFC");
        if (one.length !== pieces.length) {
          const at = offset - by + one.length;
          by += pieces.length - one.length;
          shifts.push({ at, by });
        }
        return one;
      })
    : text;
  let next = 0;
  let shift = 0;
  const original = (at: number) => {
    for (let found = shifts[next]; found !== undefined && found.at <= at; found = shifts[next]) {
      shift = found.by;
      next += 1;
    }
    return at + shift;
  };
  return { text: whole, original };
}

/** Every place, in order; none overlaps the one before. */
export function findAll(note: string, { query, matchCase, wholeWord }: SearchFor): Place[] {
  if (query === "") return [];
  const { text, original } = composed(note);
  const one = composed(query).text;
  const wanted = matchCase ? one : fold(one);
  const within = matchCase ? text : fold(text);
  const isEdge = edgesOf(text);
  const places: Place[] = [];
  for (let at = within.indexOf(wanted); at !== -1;) {
    const end = at + wanted.length;
    const taken =
      isEdge(at) && isEdge(end) && !(wholeWord && (insideWord(text, at) || insideWord(text, end)));
    if (taken) places.push({ from: original(at), to: original(end) });
    at = within.indexOf(wanted, taken ? end : at + 1);
  }
  return places;
}

/** The index of the first place at or after `pos`; `places.length` when there is none. */
export function firstFrom(places: readonly Place[], pos: number): number {
  let low = 0;
  let high = places.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((places[middle]?.from ?? 0) < pos) low = middle + 1;
    else high = middle;
  }
  return low;
}

/** The same, from the top again after the last one; -1 without any. */
export function nearestFrom(places: readonly Place[], pos: number): number {
  if (places.length === 0) return -1;
  return firstFrom(places, pos) % places.length;
}

/** One place on or back, around the ends. */
export function stepped(index: number, count: number, step: 1 | -1): number {
  return count === 0 ? -1 : (index + step + count) % count;
}

/** What a selection puts into the search field: a few words of one line, else `null`. */
export function queryFrom(selected: string): string | null {
  if (selected.length > TAKEN_LENGTH || selected.includes("\n")) return null;
  return selected.trim() === "" ? null : selected;
}
