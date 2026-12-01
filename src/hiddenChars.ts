// Characters that hide in a note's text (ADR 0024): controls, zero width characters and the
// marks that change the direction of text. A copy button copies code as it is, hidden characters
// included, into a terminal for example; and a direction override makes code read differently
// from what it does ("Trojan Source"). So the editor and the preview's code show each of them as
// a marked dot whose tooltip names it.
//
// Beyond those: the word joiner and the invisible math operators (U+2060 to U+2064), the
// Mongolian vowel separator (U+180E), the Hangul fillers (U+115F, U+1160, U+3164, U+FFA0), which
// draw as blank space, and the Unicode tag characters (U+E0000 to U+E007F), which draw as nothing
// at all and spell ASCII in hiding ("ASCII smuggling"): text an agent CLI reads in a terminal
// although nobody sees it in the note. The few flag emoji built from tags (England, Scotland,
// Wales) show their tags as dots too; text hidden in code weighs more.
//
// The zero width joiner and non-joiner (U+200C, U+200D) and the variation selectors (U+FE00 to
// U+FE0F) stay unmarked on purpose: emoji, Persian, the Indic scripts and CJK variants need them
// in ordinary text, and none of them changes the order in which text reads.

/**
 * What the editor marks beyond CodeMirror's own list (`highlightSpecialChars`), which leaves out
 * the direction embeddings and their end (U+202A to U+202C), the first strong isolate (U+2068)
 * and the invisible characters named above. With them, every direction override, embedding and
 * isolate shows. CodeMirror matches with the `u` flag: a tag character, two UTF-16 units, is one
 * match and one dot.
 */
export const EDITOR_EXTRA_HIDDEN =
  /[\u115f\u1160\u180e\u202a-\u202c\u2060-\u2064\u2068\u3164\uffa0\u{e0000}-\u{e007f}]/u;

/**
 * Everything the preview marks in code: CodeMirror's list and `EDITOR_EXTRA_HIDDEN`, without the
 * line break and the tab, which code shows as they are, and without the object replacement
 * character (U+FFFC), which has a glyph of its own.
 */
const HIDDEN =
  // eslint-disable-next-line no-control-regex -- control characters are exactly the target here.
  /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u00ad\u061c\u115f\u1160\u180e\u200b\u200e\u200f\u2028\u2029\u202a-\u202e\u2060-\u2064\u2066-\u2069\u3164\ufeff\uffa0\ufff9-\ufffb\u{e0000}-\u{e007f}]/u;

/** A code point as Unicode writes it: `U+202E`, `U+E0041`. */
export function codePointName(code: number): string {
  return `U+${code.toString(16).toUpperCase().padStart(4, "0")}`;
}

/**
 * `html` with every hidden character outside its tags wrapped in a marked span that keeps the
 * character, so a copy of the text stays as it was. Only for HTML whose text and attribute values
 * are escaped (no `>` in them): tags are skipped whole, so an attribute never gets markup.
 * `title` is the span's tooltip and accessible name, already escaped for an attribute; the span
 * is an image to assistive technology, so its name is read instead of the character or the dot.
 */
export function markHiddenChars(html: string, title: (name: string) => string): string {
  return html.replace(new RegExp(`<[^>]*>|${HIDDEN.source}`, "gu"), (found) => {
    if (found.startsWith("<")) return found;
    const name = title(codePointName(found.codePointAt(0) ?? 0));
    return `<span class="md-hidden-char" role="img" title="${name}" aria-label="${name}">${found}</span>`;
  });
}
