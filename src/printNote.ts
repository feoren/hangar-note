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

import type { Rule } from "./dueDates";
import { renderMarkdown } from "./markdownPreview";
import { loadNoteFont } from "./noteTextStyle";
import type { ImageSource } from "./noteImages";
import { FILE_SLOT, fillFiles, type FileWords } from "./fileCardView";
import type { FileScope } from "./noteFiles";
import { fillImages, type ImageWords } from "./noteImageView";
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
  /** A due date in words (ADR 0036), with its time, and a repeat word's (ADR 0046). */
  due: (iso: string, time: string | null) => string;
  repeat?: ((rule: Rule) => string) | undefined;
  /** The PDF's file name when the note has no title. */
  untitled: string;
}

/** The images of the note (ADR 0038), read from its scope. */
export interface PrintImages {
  source: ImageSource;
  words: ImageWords;
  /** The note's attached files (ADR 0065), drawn as cards nothing can be done with. */
  files?: { source: FileScope; words: FileWords };
}

/** How long the dialog waits for the note's images; what is not there by then is left out. */
export const IMAGE_WAIT_MS = 10_000;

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
/** The latest print asked for: one still waiting for its images gives way to it. */
let latest = 0;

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
  // renderMarkdown emits no raw HTML, links or loaded images (html: false, markdownPreview.ts), the same
  // output the preview sets as its inner HTML.
  body.innerHTML = renderMarkdown(
    note.text,
    false,
    undefined,
    undefined,
    words.hiddenChar,
    words.due,
    words.repeat,
  );
  sheet.append(body);
  return sheet;
}

/**
 * Opens the print dialog for `note` in `win`, once its images stand on the sheet: the dialog takes
 * the page as it is. A note without images opens it at once. The dialog blocks the page while it is open; the
 * sheet stays until it closes, so a dialog that renders its preview later still finds it.
 */
export function printNote(
  win: Window,
  note: PrintableNote,
  words: PrintWords,
  images?: PrintImages,
): void {
  pending?.();
  latest += 1;
  const mine = latest;
  const sheet = buildSheet(win.document, note, words);
  const drawn = images === undefined ? null : fillImages(sheet, images.source, images.words);
  const pictures = drawn === null || drawn.count === 0 ? null : drawn.done;
  const files = images?.files;
  const cards =
    files === undefined || sheet.querySelector(`[${FILE_SLOT}]`) === null
      ? null
      : fillFiles(sheet, files.source, files.words);
  const font = loadNoteFont(win.document, `${note.title}\n${note.text}`);
  if (pictures === null && cards === null && font === null) {
    openDialog(win, sheet, printFileTitle(note.title, words.untitled));
    return;
  }
  let timer = 0;
  const waited = new Promise<void>((resolve) => {
    timer = win.setTimeout(resolve, IMAGE_WAIT_MS);
  });
  void Promise.race([Promise.all([pictures, cards, font]), waited]).then(() => {
    win.clearTimeout(timer);
    if (mine === latest) openDialog(win, sheet, printFileTitle(note.title, words.untitled));
  });
}

function openDialog(win: Window, sheet: HTMLElement, title: string): void {
  const doc = win.document;
  const before = doc.title;
  doc.body.append(sheet);
  doc.documentElement.classList.add(PRINT_CLASS);
  doc.title = title;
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
