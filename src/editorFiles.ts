// Attached files in the editor (ADR 0065): the card in place of a link to one, a drop into the
// text, and "attach a file" for the "/" menu and the menus. Where a file goes once it is copied is
// kept as for a pasted image (editorImages.ts), so it never ends up in another note.

import { isolateHistory } from "@codemirror/commands";
import { EditorSelection, Facet, type Extension } from "@codemirror/state";
import { EditorView, ViewPlugin, WidgetType } from "@codemirror/view";

import { FILE_DROP } from "./browserGuard";
import { laterInsert, storeImages, type EditorImages } from "./editorImages";
import { drawFileCard, type FileWords } from "./fileCardView";
import {
  fileLinks,
  fileMarkdown,
  isImageFile,
  LARGE_FILE_BYTES,
  openFile,
  type FileRefusal,
  type FileScope,
} from "./noteFiles";

/** What the editor needs to show and take attached files. */
export interface EditorFiles {
  /** The files of the note being loaded, asked for at each load. */
  scope: () => FileScope;
  words: FileWords;
  /** A file was not attached or not opened: an error code of the backend. */
  onFailed: (error: unknown) => void;
  /** A file was copied, but its note was left, reloaded or locked before it was put in. */
  onDropped: () => void;
  /** A large file is being copied; the answer is called once that is over. */
  onCopying?: () => () => void;
  /** A click on a card opened nothing: the file was changed or is open elsewhere. */
  onRefused: (refusal: FileRefusal) => void;
  /** As [`EditorImages.takes`]. */
  takes?: () => boolean;
}

/** "Attach a file" of the editor in this state; `null` for a note that takes none. */
export const attachFile = Facet.define<
  (view: EditorView) => void,
  ((view: EditorView) => void) | null
>({ combine: (values) => values[0] ?? null });

// ---- Showing -----------------------------------------------------------------------------------

/** What draws the cards of the note loaded; `null` for a note that takes no files. */
export const fileCards = Facet.define<
  { files: EditorFiles; source: FileScope },
  { files: EditorFiles; source: FileScope } | null
>({ combine: (values) => values[0] ?? null });

/**
 * The card in place of an attached file's link, outside the lines being edited (editorMarks.ts).
 * `alone`: nothing else stands on its line, so it takes the line's width and never widens it.
 */
export class FileWidget extends WidgetType {
  constructor(
    readonly path: string,
    readonly alone: boolean,
    readonly cards: { files: EditorFiles; source: FileScope },
  ) {
    super();
  }

  override eq(other: FileWidget): boolean {
    return (
      other.path === this.path &&
      other.alone === this.alone &&
      other.cards.source === this.cards.source
    );
  }

  toDOM(view: EditorView): HTMLElement {
    const { files, source } = this.cards;
    const slot = view.dom.ownerDocument.createElement("span");
    slot.className = this.alone ? "cm-note-file cm-note-file-alone" : "cm-note-file";
    const open = (path: string) => {
      openFile(source, path, files.onRefused, files.onFailed);
    };
    void drawFileCard(slot, this.path, source, files.words, { open }, () => {
      view.requestMeasure();
    });
    if (!view.state.readOnly) {
      slot.querySelector("button")?.setAttribute("aria-keyshortcuts", "Delete Backspace");
    }
    slot.addEventListener("keydown", (event) => {
      if (event.key !== "Delete" && event.key !== "Backspace") return;
      // Never the window's own Delete, which is about the note.
      event.preventDefault();
      event.stopPropagation();
      removeLink(view, slot, this.path);
    });
    return slot;
  }

  /** The card's button takes its own clicks and keys. */
  override ignoreEvent(): boolean {
    return true;
  }
}

/** Takes the link of the card in `slot` out of the text; its own line goes with it. */
function removeLink(view: EditorView, slot: HTMLElement, path: string) {
  const { state } = view;
  if (state.readOnly) return;
  const at = view.posAtDOM(slot);
  const line = state.doc.lineAt(at);
  const link = fileLinks(line.text).find(
    (each) => each.path === path && line.from + each.from === at,
  );
  if (link === undefined) return;
  let from = at;
  let to = line.from + link.to;
  if (line.text.trim() === line.text.slice(link.from, link.to)) {
    from = line.from;
    to = line.to;
    if (to < state.doc.length) to += 1;
    else if (from > 0) from -= 1;
  }
  view.dispatch({
    changes: { from, to },
    selection: EditorSelection.cursor(from),
    annotations: isolateHistory.of("full"),
    userEvent: "delete",
    scrollIntoView: true,
  });
  view.focus();
}

// ---- Attaching ---------------------------------------------------------------------------------

const noLinks: string[] = [];

/** Puts what `work` answers at `at`, once it is there, and reports what went wrong. */
async function attach(
  view: EditorView,
  at: { from: number; to: number },
  files: EditorFiles,
  work: (wait: () => void) => Promise<{ links: string[]; failure: unknown }>,
  gone: () => boolean,
  waits = true,
): Promise<void> {
  const later = laterInsert(view, at, { ownLine: true, waits });
  const { links, failure } = await work(later.wait).catch((error: unknown) => ({
    links: noLinks,
    failure: error,
  }));
  let placed = false;
  if (gone()) later.drop();
  else placed = later.finish(files.takes?.() === false ? "" : links.join("\n"));
  if (links.length > 0 && !placed) files.onDropped();
  else if (failure !== null) files.onFailed(failure);
}

/** Copies dropped files one after another, as large ones take memory. */
async function copyAll(source: FileScope, dropped: readonly File[]) {
  const links: string[] = [];
  let failure: unknown = null;
  for (const file of dropped) {
    try {
      links.push(fileMarkdown(await source.add(file)));
    } catch (error) {
      failure ??= error;
    }
  }
  return { links, failure };
}

/**
 * Takes files into the note: a drop (pictures as images, the rest as attachments) and the dialog
 * of "Attach file".
 */
export function fileAttach(
  files: EditorFiles,
  source: FileScope,
  images: EditorImages | undefined,
): Extension {
  let gone = false;
  const pick = (view: EditorView) => {
    if (view.state.readOnly) return;
    const { from, to } = view.state.selection.main;
    void attach(
      view,
      { from, to },
      files,
      async (wait) => {
        let copied: (() => void) | undefined;
        try {
          const picked = await source.pick((large) => {
            wait();
            if (large) copied = files.onCopying?.();
          });
          return { links: picked.files.map(fileMarkdown), failure: picked.failed };
        } finally {
          copied?.();
        }
      },
      () => gone,
      false,
    );
  };
  return [
    fileCards.of({ files, source }),
    EditorView.contentAttributes.of({ [FILE_DROP]: "" }),
    attachFile.of(pick),
    ViewPlugin.define(() => ({
      destroy: () => {
        gone = true;
      },
    })),
    EditorView.domEventHandlers({
      drop: (event, view) => {
        const dropped = Array.from(event.dataTransfer?.files ?? []);
        if (dropped.length === 0) return false;
        event.preventDefault();
        if (view.state.readOnly) return true;
        const pos =
          view.posAtCoords({ x: event.clientX, y: event.clientY }) ??
          view.state.selection.main.head;
        const at = { from: pos, to: pos };
        const pictures = images === undefined ? [] : dropped.filter(isImageFile);
        const others = dropped.filter((file) => !pictures.includes(file));
        if (images !== undefined && pictures.length > 0) {
          void storeImages(view, pictures, images.scope(), images, () => gone, at, true);
        }
        if (others.length > 0) {
          const large = others.some((file) => file.size >= LARGE_FILE_BYTES);
          const copied = large ? files.onCopying?.() : undefined;
          void attach(
            view,
            at,
            files,
            () => copyAll(source, others).finally(() => copied?.()),
            () => gone,
          );
        }
        return true;
      },
    }),
  ];
}
