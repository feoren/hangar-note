// The "/" menu as text (ADR 0060): when it opens, what a typed word matches, and what a line
// becomes. Pure functions; editorSlash.ts draws and applies.

import { hasLinePrefix, toggleLinePrefix, type LineKind } from "./noteText";

export interface SlashTrigger {
  /** Where the "/" stands in `before`. */
  at: number;
  query: string;
}

/**
 * A "/" at the start of a line or after a blank, followed only by the word being typed. So
 * addresses and paths (`https://`, `a/b`, `1/2`) open nothing, and neither does a "/" behind a
 * number or a bracket, which is a division.
 */
export function slashTrigger(before: string): SlashTrigger | null {
  const found = /(^|\s)\/([\p{L}\p{M}\p{N}]*)$/u.exec(before);
  if (found === null) return null;
  const at = found.index + (found[1]?.length ?? 0);
  if (/[\p{N})%=]\s*$/u.test(before.slice(0, at))) return null;
  return { at, query: found[2] ?? "" };
}

/** Lower case without accents, so "uberschrift" finds "Überschrift". */
export function foldWords(text: string): string {
  return text
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/ß/g, "ss")
    .replace(/ı/g, "i");
}

/**
 * How well `query` fits an entry: 0 the start of its name, 1 the start of one of its words or
 * search words, `null` not at all.
 */
export function slashRank(query: string, name: string, words: readonly string[]): 0 | 1 | null {
  const wanted = foldWords(query);
  const label = foldWords(name);
  if (label.startsWith(wanted) || label.replace(/\s+/g, "").startsWith(wanted)) return 0;
  const parts = [label, ...words.map(foldWords)].flatMap((each) => each.split(/\s+/));
  return parts.some((part) => part.startsWith(wanted)) ? 1 : null;
}

export type LineEntry = LineKind | "numbered" | "quote";

/** The line turned into the entry's kind; one that is it already stays as it is. */
export function slashLine(line: string, entry: LineEntry): string {
  if (entry === "quote") return /^\s*>/.test(line) ? line : `> ${line}`;
  if (entry === "numbered") {
    const [mark = "", indent = ""] =
      /^(\s*)(?:(?:[-*+]|\d+[.)])(?:\s+\[[ xX]\])?(?:\s+|$))?(?:#{1,6}(?:\s+|$))?/.exec(line) ?? [];
    return `${indent}1. ${line.slice(mark.length)}`;
  }
  if (hasLinePrefix([line], entry)) return line;
  return toggleLinePrefix([line], entry)[0] ?? line;
}
