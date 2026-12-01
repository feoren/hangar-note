// Characters that hide in a note's text (ADR 0024): controls, zero width characters and the
// marks that change the direction of text. A copy button copies code as it is, hidden characters
// included, into a terminal for example; and a direction override makes code read differently
// from what it does ("Trojan Source"). So the editor and the preview's code blocks show each of
// them as a marked dot whose tooltip names it.
//
// The zero width joiner and non-joiner (U+200C, U+200D) stay unmarked on purpose: emoji
// sequences, Persian and the Indic scripts need them in ordinary text, and neither changes the
// order in which text reads.

/**
 * What the editor marks beyond CodeMirror's own list (`highlightSpecialChars`), which leaves out
 * the direction embeddings and their end (U+202A to U+202C) and the first strong isolate
 * (U+2068). With them, every direction override, embedding and isolate shows.
 */
export const EDITOR_EXTRA_HIDDEN = /[\u202a-\u202c\u2068]/u;

/**
 * Everything the preview marks in a code block: CodeMirror's list and `EDITOR_EXTRA_HIDDEN`,
 * without the line break and the tab, which code shows as they are, and without the object
 * replacement character (U+FFFC), which has a glyph of its own.
 */
const HIDDEN =
  // eslint-disable-next-line no-control-regex -- control characters are exactly the target here.
  /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u00ad\u061c\u200b\u200e\u200f\u2028\u2029\u202a-\u202e\u2066-\u2069\ufeff\ufff9-\ufffb]/u;

/** A code point as Unicode writes it: `U+202E`. */
export function codePointName(code: number): string {
  return `U+${code.toString(16).toUpperCase().padStart(4, "0")}`;
}

/**
 * `html` with every hidden character outside its tags wrapped in a marked span that keeps the
 * character, so a copy of the text stays as it was. Only for HTML whose text and attribute values
 * are escaped (no `>` in them): tags are skipped whole, so an attribute never gets markup.
 * `title` is the span's tooltip, already escaped for an attribute.
 */
export function markHiddenChars(html: string, title: (name: string) => string): string {
  return html.replace(new RegExp(`<[^>]*>|${HIDDEN.source}`, "gu"), (found) => {
    if (found.startsWith("<")) return found;
    const name = codePointName(found.codePointAt(0) ?? 0);
    return `<span class="md-hidden-char" title="${title(name)}">${found}</span>`;
  });
}
