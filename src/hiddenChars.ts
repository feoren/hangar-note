// Characters that hide in a note's text (ADR 0024): controls, zero width characters and the
// marks that change the direction of text. A copy button copies code as it is, hidden characters
// included, into a terminal for example; and a direction override makes code read differently
// from what it does ("Trojan Source"). So the editor and the preview's code show each of them as
// a marked dot whose tooltip names it.
//
// Beyond those: the word joiner and the invisible math operators (U+2060 to U+2064), the
// deprecated format characters (U+206A to U+206F), the combining grapheme joiner (U+034F), the
// Khmer inherent vowels (U+17B4, U+17B5), the Mongolian free variation selectors and vowel
// separator (U+180B to U+180F), the Hangul fillers (U+115F, U+1160, U+3164, U+FFA0), the
// shorthand format controls (U+1BCA0 to U+1BCA3) and the musical format controls (U+1D173 to
// U+1D17A): each draws as nothing or as blank space and can carry text in hiding ("emoji
// smuggling") that an agent CLI reads in a terminal although nobody sees it in the note. So can
// the unassigned code points Unicode reserves as default ignorable (U+2065, U+FFF0 to U+FFF8,
// U+E0080 to U+E00FF, U+E01F0 to U+E0FFF): a browser draws them as nothing, and no text needs
// them.
//
// Some invisible characters belong in ordinary text, so they are marked only where text never
// needs them (`contextualHiddenChars`):
// - the Unicode tag characters (U+E0000 to U+E007F), which spell ASCII in hiding ("ASCII
//   smuggling"); only the three flag emoji built from them (England, Scotland, Wales), each as
//   its one fixed sequence, stay unmarked. No rule of their grammar is followed: any tags after a
//   black flag would be a channel again.
// - a variation selector (U+FE00 to U+FE0F, U+E0100 to U+E01EF) right after another one, since a
//   character takes one at most; an ideographic variation selector (U+E0100 onward) also when no
//   CJK ideograph stands right before it.
// - the zero width non-joiner and joiner (U+200C, U+200D) in a run of two or more. Emoji, Persian
//   and the Indic scripts need one at a time.
// The editor and the preview judge them with the same function, so both mark the same.

/**
 * What the editor marks beyond CodeMirror's own list (`highlightSpecialChars`), which leaves out
 * the direction embeddings and their end (U+202A to U+202C), the first strong isolate (U+2068)
 * and the invisible characters named above. With them, every direction override, embedding and
 * isolate shows. CodeMirror matches with the `u` flag: an astral character, two UTF-16 units, is
 * one match and one dot. The characters judged by their neighbours are not here: CodeMirror's
 * matcher reads a changed stretch without what follows it, so the editor marks them itself.
 */
export const EDITOR_EXTRA_HIDDEN =
  // Each character in the class is meant alone, never as a sequence.
  // eslint-disable-next-line no-misleading-character-class
  /[\u034f\u115f\u1160\u17b4\u17b5\u180b-\u180f\u202a-\u202c\u2060-\u2065\u2068\u206a-\u206f\u3164\uffa0\ufff0-\ufff8\u{1bca0}-\u{1bca3}\u{1d173}-\u{1d17a}\u{e0080}-\u{e00ff}\u{e01f0}-\u{e0fff}]/u;

/**
 * Everything the preview marks in code regardless of its neighbours: CodeMirror's list and
 * `EDITOR_EXTRA_HIDDEN`, without the line break and the tab, which code shows as they are, and
 * without the object replacement character (U+FFFC), which has a glyph of its own.
 */
const HIDDEN =
  // Control characters are exactly the target here, and each character in the class is meant
  // alone, never as a sequence.
  // eslint-disable-next-line no-control-regex, no-misleading-character-class
  /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u180b-\u180f\u200b\u200e\u200f\u2028\u2029\u202a-\u202e\u2060-\u206f\u3164\ufeff\uffa0\ufff0-\ufffb\u{1bca0}-\u{1bca3}\u{1d173}-\u{1d17a}\u{e0080}-\u{e00ff}\u{e01f0}-\u{e0fff}]/gu;

/** Any character judged by its neighbours; a text without one needs no closer look. */
const CONTEXTUAL =
  // Each character in the class is meant alone, never as a sequence.
  // eslint-disable-next-line no-misleading-character-class
  /[\u200c\u200d\ufe00-\ufe0f\u{e0000}-\u{e007f}\u{e0100}-\u{e01ef}]/u;

/**
 * The only tag sequences left unmarked: the RGI flags of England, Scotland and Wales, each a
 * black flag, the tags "gbeng", "gbsct" or "gbwls" and the cancel tag.
 */
const FLAGS = [
  "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
  "\u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
  "\u{1f3f4}\u{e0067}\u{e0062}\u{e0077}\u{e006c}\u{e0073}\u{e007f}",
] as const;

const BLACK_FLAG = 0x1f3f4;
const IDEOGRAPH = /^\p{Ideographic}$/u;

/**
 * UTF-16 units before and after a stretch that `contextualHiddenChars` has to read to judge every
 * character in it: a flag is 14 units long, every other rule looks at the next neighbour only.
 */
export const HIDDEN_CONTEXT_UNITS = 16;

function isJoiner(code: number): boolean {
  return code === 0x200c || code === 0x200d;
}

function isIdeographicSelector(code: number): boolean {
  return code >= 0xe0100 && code <= 0xe01ef;
}

function isSelector(code: number): boolean {
  return (code >= 0xfe00 && code <= 0xfe0f) || isIdeographicSelector(code);
}

function isTag(code: number): boolean {
  return code >= 0xe0000 && code <= 0xe007f;
}

function isIdeograph(code: number): boolean {
  return code >= 0 && IDEOGRAPH.test(String.fromCodePoint(code));
}

/**
 * The UTF-16 offsets, ascending, of the characters in `text` that are hidden by where they stand
 * (see the top of this file): tags outside the three flags, a variation selector after another
 * one, an ideographic one after anything but an ideograph, and joiners in a run of two or more.
 * The start of `text` counts as no character.
 */
export function contextualHiddenChars(text: string): number[] {
  if (!CONTEXTUAL.test(text)) return [];
  const starts: number[] = [];
  // The code point before the one looked at; -1 at the start.
  let previous = -1;
  // Tags before this offset belong to one of the three flags.
  let flagEnd = 0;
  for (let at = 0; at < text.length;) {
    const code = text.codePointAt(at) ?? 0;
    if (code === BLACK_FLAG) {
      const flag = FLAGS.find((sequence) => text.startsWith(sequence, at));
      if (flag !== undefined) flagEnd = at + flag.length;
    }
    if (isTag(code)) {
      if (at >= flagEnd) starts.push(at);
    } else if (isJoiner(code)) {
      // A joiner is one unit, so the neighbour after it starts at the next one.
      if (isJoiner(previous) || isJoiner(text.charCodeAt(at + 1))) starts.push(at);
    } else if (isSelector(code)) {
      if (isSelector(previous) || (isIdeographicSelector(code) && !isIdeograph(previous))) {
        starts.push(at);
      }
    }
    previous = code;
    at += code > 0xffff ? 2 : 1;
  }
  return starts;
}

/** The UTF-16 offsets, ascending, of every character the preview marks in code. */
function previewHiddenChars(text: string): number[] {
  const fixed = Array.from(text.matchAll(HIDDEN), (match) => match.index);
  const contextual = contextualHiddenChars(text);
  // The two sets never share a character, so the merge needs no check for doubles.
  return contextual.length === 0 ? fixed : [...fixed, ...contextual].sort((a, b) => a - b);
}

/**
 * `text` with a dot in place of every hidden character, the object replacement character
 * included: for places that show a text without its marks (the AI's proposal and answer, ADR
 * 0050). The same characters as the editor marks.
 */
export function visible(text: string): string {
  const plain = text.replaceAll("\ufffc", "\u2022");
  const starts = previewHiddenChars(plain);
  if (starts.length === 0) return plain;
  let out = "";
  let done = 0;
  for (const at of starts) {
    out += `${plain.slice(done, at)}\u2022`;
    done = at + ((plain.codePointAt(at) ?? 0) > 0xffff ? 2 : 1);
  }
  return out + plain.slice(done);
}

/** A code point as Unicode writes it: `U+202E`, `U+E0041`. */
export function codePointName(code: number): string {
  return `U+${code.toString(16).toUpperCase().padStart(4, "0")}`;
}

/**
 * `html` with every hidden character outside its tags wrapped in a marked span that keeps the
 * character, so a copy of the text stays as it was. Only for HTML whose text and attribute values
 * are escaped (no `>` in them): tags are skipped whole, so an attribute never gets markup, and the
 * text between them is judged as one, so a sequence split by a tag is judged as it is copied.
 * `title` is the span's tooltip and accessible name, already escaped for an attribute; the span
 * is an image to assistive technology, so its name is read instead of the character or the dot.
 */
export function markHiddenChars(html: string, title: (name: string) => string): string {
  // Even parts are text, odd parts tags.
  const parts = html.split(/(<[^>]*>)/u);
  const starts = previewHiddenChars(parts.filter((_, index) => index % 2 === 0).join(""));
  if (starts.length === 0) return html;
  let out = "";
  // Where the current part starts in the text, and the next mark to place.
  let base = 0;
  let next = 0;
  for (const [index, part] of parts.entries()) {
    if (index % 2 === 1) {
      out += part;
      continue;
    }
    let done = 0;
    for (let start = starts[next]; start !== undefined; start = starts[next]) {
      const at = start - base;
      if (at >= part.length) break;
      const code = part.codePointAt(at) ?? 0;
      const end = at + (code > 0xffff ? 2 : 1);
      const name = title(codePointName(code));
      out += `${part.slice(done, at)}<span class="md-hidden-char" role="img" title="${name}" aria-label="${name}">${part.slice(at, end)}</span>`;
      done = end;
      next += 1;
    }
    out += part.slice(done);
    base += part.length;
  }
  return out;
}
