// Printing a note (ADR 0037): the note's rendered Markdown on a light sheet, printed through the
// WebView's own print dialog (`window.print()`), which also saves it as a PDF. No Tauri API and
// no permission: on Windows and Linux Tauri's own `print` does nothing else than call
// `window.print()` in the page.
//
// The sheet is an element of its own at the end of <body>, hidden on screen; while it is there the
// root carries `PRINT_CLASS`, and the print style (styles.css, "Printing a note") hides everything
// else, so no sidebar, list or button reaches the paper whatever the window shows. The page's
// title becomes the note's title for that time: the dialog offers it as the PDF's file name. Both
// go again once the dialog closes (`afterprint`), or at the next print at the latest.
//
// Loaded only when a note is printed (dynamic import), as it brings the Markdown renderer.

import { renderMarkdown } from "./markdownPreview";
import { titleFromText } from "./notes";

/** On the root while a note waits to be printed; the print style shows only its sheet then. */
export const PRINT_CLASS = "print-note";

/** The sheet's class; on screen it never shows. */
export const SHEET_CLASS = "print-sheet";

export interface PrintableNote {
  title: string;
  text: string;
}

/** The words the sheet needs in the UI language. */
export interface PrintWords {
  /** The name of a hidden character in code, given as `U+202E`. */
  hiddenChar: (code: string) => string;
  /** A due date in words (ADR 0036). */
  due: (iso: string) => string;
  /** The PDF's file name when the note has no title. */
  untitled: string;
}

/**
 * The heading above the note, or `null` when the note's own first line already says its title (a
 * title that follows the first line, or a first line the person wrote as the title): the paper
 * shows it once.
 */
export function printHeading(title: string, text: string): string | null {
  const shown = title.trim();
  if (shown === "") return null;
  const first = titleFromText(text);
  return first !== null && first.toLowerCase() === shown.toLowerCase() ? null : shown;
}

/** The page's title while printing, which the dialog offers as the PDF's file name. */
export function printFileTitle(title: string, untitled: string): string {
  const shown = title.trim();
  return shown === "" ? untitled : shown;
}

/** Puts the sheet back out and the title back, once; set while a sheet waits. */
let pending: (() => void) | null = null;

/** The sheet for `note`: its heading (if the text does not start with it) and its Markdown. */
export function buildSheet(doc: Document, note: PrintableNote, words: PrintWords): HTMLElement {
  const sheet = doc.createElement("article");
  sheet.className = SHEET_CLASS;
  const heading = printHeading(note.title, note.text);
  if (heading !== null) {
    const h1 = doc.createElement("h1");
    h1.className = "print-title";
    h1.textContent = heading;
    sheet.append(h1);
  }
  const body = doc.createElement("div");
  // The preview's own classes, so the paper reads like the preview; the print style only makes it
  // light and lets long lines wrap.
  body.className = "note-preview print-body";
  // Tasks as enabled boxes: a disabled one prints pale grey, and nobody can reach the sheet to
  // tick one (it never shows on screen). No copy button on code, no link targets: paper cannot
  // use them.
  // renderMarkdown emits no raw HTML, links or images (html: false, markdownPreview.ts), the same
  // output the preview sets as its inner HTML.
  body.innerHTML = renderMarkdown(
    note.text,
    false,
    undefined,
    undefined,
    words.hiddenChar,
    words.due,
  );
  sheet.append(body);
  return sheet;
}

/**
 * Opens the print dialog for `note` in `win`. The dialog blocks the page while it is open; the
 * sheet stays until it closes, so a dialog that renders its preview later still finds it.
 */
export function printNote(win: Window, note: PrintableNote, words: PrintWords): void {
  pending?.();
  const doc = win.document;
  const sheet = buildSheet(doc, note, words);
  const before = doc.title;
  doc.body.append(sheet);
  doc.documentElement.classList.add(PRINT_CLASS);
  doc.title = printFileTitle(note.title, words.untitled);
  const finish = () => {
    if (pending !== finish) return;
    pending = null;
    win.removeEventListener("afterprint", finish);
    sheet.remove();
    doc.documentElement.classList.remove(PRINT_CLASS);
    doc.title = before;
  };
  pending = finish;
  win.addEventListener("afterprint", finish);
  win.print();
}
