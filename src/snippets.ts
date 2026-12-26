// Text snippets (ADR 0072) as text: when `;` starts one, which keys fit, and what a snippet's text
// becomes. Pure; editorSnippets.ts offers and writes, the core keeps them (snippets.rs).

import type { Snippet } from "./api";
import { foldWords } from "./slashMenu";
import { localDay, localTime } from "./templates";

/** The limits of `snippets.rs`. */
export const MAX_SNIPPET_KEY = 32;
export const MAX_SNIPPET_TEXT = 10_000;
export const MAX_SNIPPETS = 100;

/** The characters of a key: letters, their accents, digits, `_` and `-`. */
const KEY = /^[\p{L}\p{M}\p{N}_-]+$/u;

export interface SnippetTrigger {
  /** Where the `;` stands in `before`. */
  at: number;
  query: string;
}

/**
 * A `;` at the start of a line or after a blank, followed only by the key being typed. A `;` alone
 * is none: it is punctuation, and Enter after it has to make a new line.
 */
export function snippetTrigger(before: string): SnippetTrigger | null {
  const found = /(^|\s);([\p{L}\p{M}\p{N}_-]+)$/u.exec(before);
  if (found === null) return null;
  return { at: found.index + (found[1]?.length ?? 0), query: found[2] ?? "" };
}

/** A key as typed in the settings; a `;` in front is allowed and not part of it. */
export function cleanKey(key: string): string {
  return key.trim().replace(/^;/, "");
}

export function validKey(key: string): boolean {
  const clean = cleanKey(key);
  return KEY.test(clean) && Array.from(clean).length <= MAX_SNIPPET_KEY;
}

export function validText(text: string): boolean {
  return (
    text.trim() !== "" &&
    Array.from(text).length <= MAX_SNIPPET_TEXT &&
    // eslint-disable-next-line no-control-regex
    !/[\u0000-\u0008\u000B-\u001F\u007F-\u009F]/.test(text.replace(/\r\n?/g, "\n"))
  );
}

/** The snippets whose key starts with `query`, by key. */
export function matchSnippets(snippets: readonly Snippet[], query: string): Snippet[] {
  const wanted = foldWords(query);
  const exact = query.toLowerCase();
  return snippets
    .filter((snippet) => foldWords(snippet.key).startsWith(wanted))
    .sort(
      (a, b) =>
        // What was typed as it is comes before what only fits without accents.
        Number(!a.key.toLowerCase().startsWith(exact)) -
          Number(!b.key.toLowerCase().startsWith(exact)) || a.key.localeCompare(b.key),
    );
}

export interface Expanded {
  text: string;
  /** Where the cursor goes, in the text. */
  cursor: number;
}

/**
 * The text a snippet writes: `{{date}}` and `{{time}}` as in templates, and the cursor at the first
 * `{{cursor}}`, else at the end. Anything else stays as written.
 */
export function expandSnippet(text: string, now: Date): Expanded {
  const filled = text
    .replaceAll("{{date}}", () => localDay(now))
    .replaceAll("{{time}}", () => localTime(now));
  const [before = "", ...rest] = filled.split("{{cursor}}");
  const whole = before + rest.join("");
  return { text: whole, cursor: rest.length === 0 ? whole.length : before.length };
}
