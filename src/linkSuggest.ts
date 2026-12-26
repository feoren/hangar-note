// Which words of a note name another note and could be a link (ADR 0076). Rather none than a
// wrong one: whole words only, titles long and particular enough, one note per title. Pure.

import { isUntitled } from "./notes";
import { linkable, normalizeTitle } from "./links";

export interface LinkHint {
  /** Places in the line. */
  from: number;
  to: number;
  /** The note's title as it is written there. */
  title: string;
}

/** The titles to look for, by their first two characters. */
export type LinkIndex = ReadonlyMap<string, readonly { key: string; title: string }[]>;

/** At most this many titles the person said no to are kept (the backend's limit). */
export const MAX_IGNORED = 500;

/** Han, kana and hangul are written without spaces between words. */
const DENSE = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]/u;
const WORD = /[\p{L}\p{N}\p{M}_]/u;
const MIN_LENGTH = 4;
const MIN_DENSE_LENGTH = 2;

/** Words that name a note often and mean it seldom, in the languages the app speaks. */
const COMMON = new Set(
  (
    "about after again also date days done draft file files home idea ideas info later list " +
    "meeting more note notes open plan plans project task tasks team test text time todo today " +
    "tomorrow week work year " +
    "alles arbeit aufgabe aufgaben datei dateien datum dies eine entwurf heute idee ideen liste " +
    "morgen notiz notizen offen projekt sonstiges termin termine treffen woche zeit " +
    "tareas nota notas idea ideas lista proyecto " +
    "idée idées liste projet réunion tâches " +
    "appunti elenco progetto riunione " +
    "lista notatki pomysły zadania " +
    "ideia ideias projeto tarefas " +
    "идеи заметка заметки задачи список проект " +
    "liste notlar fikir görev proje " +
    "σημείωση σημειώσεις ιδέες λίστα εργασίες " +
    "笔记 计划 项目 任务 想法 会议 今天 明天 " +
    "メモ ノート 予定 計画 会議 今日 明日"
  ).split(" "),
);

/** Lowercase of the same length, so places stay places (a few letters grow when lowered). */
function lower(text: string): string {
  const plain = text.toLowerCase();
  if (plain.length === text.length) return plain;
  return Array.from(text, (each) => {
    const small = each.toLowerCase();
    return small.length === each.length ? small : each;
  }).join("");
}

function worthSuggesting(title: string, untitled: readonly string[]): boolean {
  if (title !== title.trim() || !linkable(title)) return false;
  const length = Array.from(title).length;
  if (length < (DENSE.test(title) ? MIN_DENSE_LENGTH : MIN_LENGTH)) return false;
  // Numbers and dates name a day, not a note.
  if (!/\p{L}/u.test(title)) return false;
  return !COMMON.has(normalizeTitle(title)) && !isUntitled(title, untitled);
}

/**
 * The index over `titles` (every note's, doubles included): a title two notes share, one the
 * person said no to, and one too short or common is left out.
 */
export function buildLinkIndex(
  titles: readonly string[],
  ignored: readonly string[],
  untitled: readonly string[],
): LinkIndex {
  const count = new Map<string, number>();
  for (const title of titles) {
    const key = normalizeTitle(title);
    count.set(key, (count.get(key) ?? 0) + 1);
  }
  const no = new Set(ignored.map(normalizeTitle));
  const index = new Map<string, { key: string; title: string }[]>();
  for (const title of titles) {
    const key = normalizeTitle(title);
    if (count.get(key) !== 1 || no.has(key) || !worthSuggesting(title, untitled)) continue;
    const small = lower(title);
    const start = small.slice(0, 2);
    const bucket = index.get(start);
    if (bucket === undefined) index.set(start, [{ key: small, title }]);
    else bucket.push({ key: small, title });
  }
  // The longest first: "Trip to Rome" before "Trip".
  for (const bucket of index.values()) bucket.sort((a, b) => b.key.length - a.key.length);
  return index;
}

/**
 * Links and tags of a line: nothing in them is suggested. Each ends at the next bracket of its
 * kind, so a line of open brackets is not searched over and over.
 */
const BRACKETS = /\[\[[^[\]\n]*\]\]|!?\[[^[\]\n]*\]\([^()\n]*\)|<[^<>\n]*>/gu;

/** A word that is an address or a mail address; asked of each word, never of the whole line. */
const ADDRESS = /:\/\/|@[^@]+\.|^\W*www\.|\.[a-z]{2,}\//iu;

/** Longer lines are data, not prose, and are left alone. */
const MAX_LINE = 5_000;

const range = (found: RegExpExecArray) => ({
  from: found.index,
  to: found.index + found[0].length,
});

let segmenter: Intl.Segmenter | null = null;

/** Where words begin and end in a line that holds dense script. */
function wordEdges(line: string): Set<number> {
  segmenter ??= new Intl.Segmenter(undefined, { granularity: "word" });
  const edges = new Set([line.length]);
  for (const { index } of segmenter.segment(line)) edges.add(index);
  return edges;
}

/**
 * The words of `line` that could be links, left to right, never overlapping. `own` is the open
 * note's title, `excluded` what the editor knows to be code, a heading or a link.
 */
export function linkHints(
  line: string,
  index: LinkIndex,
  own: string,
  excluded: readonly { from: number; to: number }[] = [],
): LinkHint[] {
  if (index.size === 0 || line.length < MIN_DENSE_LENGTH || line.length > MAX_LINE) return [];
  const small = lower(line);
  const self = normalizeTitle(own);
  const blocked = [
    ...excluded,
    ...Array.from(line.matchAll(BRACKETS), range),
    ...Array.from(line.matchAll(/\S+/gu))
      .filter((found) => ADDRESS.test(found[0]))
      .map(range),
  ];
  const edges = DENSE.test(line) ? wordEdges(line) : null;
  const inWord = (at: number) => at >= 0 && at < line.length && WORD.test(line.charAt(at));
  /** Whether a word may begin or end between the characters at `at - 1` and `at`. */
  const edge = (at: number) => {
    if (!inWord(at - 1) || !inWord(at)) return true;
    const dense = DENSE.test(line.charAt(at - 1)) || DENSE.test(line.charAt(at));
    return dense && edges?.has(at) === true;
  };
  const found: LinkHint[] = [];
  for (let at = 0; at < line.length - 1; at += 1) {
    const bucket = index.get(small.slice(at, at + 2));
    if (bucket === undefined || !edge(at)) continue;
    const match = bucket.find(
      ({ key }) =>
        small.startsWith(key, at) &&
        edge(at + key.length) &&
        normalizeTitle(key) !== self &&
        !blocked.some((range) => at < range.to && at + key.length > range.from),
    );
    if (match === undefined) continue;
    const to = at + match.key.length;
    found.push({ from: at, to, title: line.slice(at, to) });
    at = to - 1;
  }
  return found;
}
