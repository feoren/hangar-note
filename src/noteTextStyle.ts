// Puts the chosen font and size of the notes' text (ADR 0042) on the page: an attribute and a
// custom property on the root, which styles.css reads where note text stands. With the system's
// font at 100 percent neither is set, so nothing differs from a page without them.

import type { NoteFont } from "./api";
import { shippedFont, SHIPPED_FONTS } from "./noteFonts";
import { TEXT_SIZE_DEFAULT } from "./textSize";

/** Sent on the window after a change, so the editor measures its text again. */
export const TEXT_STYLE_EVENT = "note-text-style";

export function applyNoteTextStyle(doc: Document, font: NoteFont | undefined, size: number): void {
  const root = doc.documentElement;
  const shipped = shippedFont(font);
  if (shipped === null) delete root.dataset.noteFont;
  else root.dataset.noteFont = shipped;
  if (size === TEXT_SIZE_DEFAULT) root.style.removeProperty("--note-scale");
  else root.style.setProperty("--note-scale", String(size / 100));
  doc.defaultView?.dispatchEvent(new Event(TEXT_STYLE_EVENT));
}

/**
 * Loads the faces of the chosen font that `text` needs, for a sheet that is not shown before it is
 * printed; `null` when there is nothing to wait for.
 */
export function loadNoteFont(doc: Document, text: string): Promise<unknown> | null {
  const shipped = shippedFont(doc.documentElement.dataset.noteFont);
  if (shipped === null || !("fonts" in doc)) return null;
  const family = `"${SHIPPED_FONTS[shipped].family}"`;
  return Promise.all(
    ["", "700 ", "italic "].map((style) => doc.fonts.load(`${style}11pt ${family}`, text)),
  ).catch(() => null);
}
