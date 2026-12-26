// What the page "Ask your notes" decides without a window (ADR 0070): which numbers of an answer
// lead to a note, and what a note made from an answer holds. An answer is only ever text: nothing
// in it loads or opens anything, and only the app's own numbers become buttons.

import type { Passage, Source } from "./askApi";

export type AnswerPart = { text: string } | { cite: number };

const CITATION = /\[(\d{1,3}(?:\s*,\s*\d{1,3})*)\]/g;

/** `[2]` or `[1, 3]` become citations where the number names a source that was sent. */
export function citeParts(answer: string, sent: ReadonlySet<number>): AnswerPart[] {
  const parts: AnswerPart[] = [];
  let text = "";
  let from = 0;
  for (const found of answer.matchAll(CITATION)) {
    const numbers = (found[1] ?? "").split(",").map((each) => Number(each.trim()));
    if (!numbers.some((n) => sent.has(n))) continue;
    text += answer.slice(from, found.index);
    from = found.index + found[0].length;
    for (const n of numbers) {
      if (!sent.has(n)) {
        text += `[${String(n)}]`;
        continue;
      }
      if (text !== "") parts.push({ text });
      text = "";
      parts.push({ cite: n });
    }
  }
  text += answer.slice(from);
  if (text !== "") parts.push({ text });
  return parts;
}

/** The numbers an answer names, among those sent. */
export function cited(answer: string, sent: ReadonlySet<number>): number[] {
  const numbers = citeParts(answer, sent).flatMap((part) => ("cite" in part ? [part.cite] : []));
  return [...new Set(numbers)].sort((a, b) => a - b);
}

/** A title that can stand in `[[...]]` (links.ts). */
function linked(title: string): string {
  return /[[\]|]/.test(title) ? title : `[[${title}]]`;
}

/**
 * The text of a note made from an answer: the question, the answer, and the notes it names (all
 * that were sent where it names none), as links.
 */
export function answerNote(
  question: string,
  answer: string,
  sources: readonly Source[],
  heading: string,
): string {
  const named = new Set(cited(answer, new Set(sources.map((source) => source.n))));
  const list = sources
    .filter((source) => named.size === 0 || named.has(source.n))
    .map((source) => `- [${String(source.n)}] ${linked(source.title)}`);
  const quoted = question
    .split("\n")
    .map((line) => `> ${line}`)
    .join("\n");
  return `${quoted}\n\n${answer}\n\n## ${heading}\n\n${list.join("\n")}\n`;
}

/** Where a text goes, in the words of the chat's model button. */
export function placeOf(to: { cloud: boolean; network: boolean }): "here" | "network" | "cloud" {
  if (to.cloud) return "cloud";
  return to.network ? "network" : "here";
}

/**
 * The line `passage` starts at in the note as it is now: where its first lines stand, nearest to
 * where they stood; the note's start where they are gone. Never a line that holds something else.
 */
export function findLine(text: string, passage: Passage): number {
  const [first, second] = passage.text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
  if (first === undefined) return 0;
  const lines = text.split("\n").map((line) => line.trim());
  const near = (at: number) => Math.abs(at - passage.line);
  const found = lines.flatMap((line, at) => {
    if (!line.includes(first)) return [];
    const next = lines.slice(at + 1).find(Boolean);
    return second === undefined || next?.includes(second) ? [at] : [];
  });
  return found.sort((a, b) => near(a) - near(b))[0] ?? 0;
}

const TITLE_CHARS = 60;

/** The title of a note made from an answer: its question, shortened. */
export function noteTitle(question: string, fallback: string): string {
  const words = Array.from(question.replace(/\s+/g, " ").trim());
  if (words.length === 0) return fallback;
  if (words.length <= TITLE_CHARS) return words.join("");
  return `${words.slice(0, TITLE_CHARS).join("").trimEnd()}\u2026`;
}
