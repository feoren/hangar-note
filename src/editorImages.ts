// Images in the editor (ADR 0038): pasting one and showing the ones a note links. The text stays
// plain Markdown; each image stands as a block below the line that links it.
//
// CodeMirror takes block decorations only from a state field, since they change the height of the
// document. The field finds the links in the text and asks the syntax tree whether each one is an
// image, so code and escaped text show none. Where the tree does not reach yet (a long note is
// parsed in steps), what was shown stays, so nothing jumps while typing.
//
// A paste stores the image first, which takes a moment. The place is kept in a state field too: it
// moves with every change, and a note loaded meanwhile starts a new state that does not know it, so
// an image never ends up in another note; the person is told when it went nowhere.

import { isolateHistory } from "@codemirror/commands";
import { syntaxTree } from "@codemirror/language";
import {
  EditorSelection,
  StateEffect,
  StateField,
  type EditorState,
  type Extension,
  type Range,
  type Transaction,
} from "@codemirror/state";
import {
  Decoration,
  EditorView,
  ViewPlugin,
  WidgetType,
  type DecorationSet,
} from "@codemirror/view";

import {
  fileBase64,
  imageLinks,
  imageMarkdown,
  MAX_IMAGE_BYTES,
  pastedImages,
  type ImageScope,
  type ImageSource,
} from "./noteImages";
import { drawImage, type ImageWords } from "./noteImageView";

/** What the editor needs to show and take images. */
export interface EditorImages {
  /** The images of the note being loaded, asked for at each load. */
  scope: () => ImageScope;
  words: ImageWords;
  /** An image was not pasted: an error code of the backend, or "image-too-large" from here. */
  onFailed: (error: unknown) => void;
  /** An image was stored, but its note was left, reloaded or locked before it was put in. */
  onDropped: () => void;
  /** Whether the note in the editor still takes one, for a window that leaves a note without
   * loading another into the editor. Without it, it does. */
  takes?: () => boolean;
}

// ---- Showing -----------------------------------------------------------------------------------

class ImageWidget extends WidgetType {
  constructor(
    readonly path: string,
    readonly alt: string,
    readonly source: ImageSource,
    readonly words: ImageWords,
  ) {
    super();
  }

  override eq(other: ImageWidget): boolean {
    return other.path === this.path && other.alt === this.alt && other.source === this.source;
  }

  toDOM(view: EditorView): HTMLElement {
    const slot = view.dom.ownerDocument.createElement("div");
    slot.className = "cm-note-image";
    void drawImage(slot, this.path, this.alt, this.source, this.words, () => {
      view.requestMeasure();
    });
    return slot;
  }

  override ignoreEvent(): boolean {
    return false;
  }
}

const CODE = new Set(["InlineCode", "FencedCode", "CodeBlock", "CodeText"]);

/** Whether the Markdown at `pos` is an image outside code. */
function isImageAt(state: EditorState, pos: number): boolean {
  let image = false;
  let node: ReturnType<ReturnType<typeof syntaxTree>["resolveInner"]> | null = syntaxTree(
    state,
  ).resolveInner(pos, 1);
  for (; node !== null; node = node.parent) {
    if (node.name === "Image") image = true;
    // A Markdown example inside a code block has image nodes of its own.
    if (CODE.has(node.name)) return false;
  }
  return image;
}

const quietLink = Decoration.mark({ class: "cm-image-link" });

function imageDecorations(
  state: EditorState,
  source: ImageSource,
  words: ImageWords,
  before: DecorationSet,
): DecorationSet {
  const links = imageLinks(state.doc.toString());
  if (links.length === 0) return Decoration.none;
  const parsed = syntaxTree(state).length;
  const shownBefore = (from: number, to: number) => {
    let found = false;
    before.between(from, to, (start, end) => {
      if (start === from && end === to) found = true;
    });
    return found;
  };
  const ranges: Range<Decoration>[] = [];
  for (const { from, to, alt, path } of links) {
    if (to <= parsed ? !isImageAt(state, from) : !shownBefore(from, to)) continue;
    ranges.push(quietLink.range(from, to));
    ranges.push(
      Decoration.widget({
        widget: new ImageWidget(path, alt, source, words),
        block: true,
        side: 1,
      }).range(state.doc.lineAt(to).to),
    );
  }
  return Decoration.set(ranges, true);
}

/** Shows each image of the note below the line that links it. */
export function shownImages(source: ImageSource, words: ImageWords): Extension {
  return StateField.define<DecorationSet>({
    create: (state) => imageDecorations(state, source, words, Decoration.none),
    update: (shown, tr) =>
      tr.docChanged || syntaxTree(tr.startState) !== syntaxTree(tr.state)
        ? imageDecorations(tr.state, source, words, shown.map(tr.changes))
        : shown,
    provide: (field) => EditorView.decorations.from(field),
  });
}

// ---- Pasting -----------------------------------------------------------------------------------

/** Where an image goes once it is stored: the selection of its paste, moved with the text. */
interface PendingPaste {
  id: number;
  from: number;
  to: number;
  /** What was selected; typed over meanwhile, it is not replaced any more. */
  selected: string;
  /** Resolves once the paste is over. */
  done: Promise<void>;
}

/** A paste that is over, with the place of what it put into the text. */
interface EndedPaste {
  id: number;
  inserted?: { from: number; to: number };
}

const pasteStarted = StateEffect.define<PendingPaste>();
const pasteEnded = StateEffect.define<EndedPaste>();

function movePaste(paste: PendingPaste, tr: Transaction): PendingPaste {
  // Text typed at the place itself goes behind the image, as it was typed after the paste.
  const from = tr.changes.mapPos(paste.from, -1);
  return { ...paste, from, to: Math.max(from, tr.changes.mapPos(paste.to, -1)) };
}

const pendingPastes = StateField.define<readonly PendingPaste[]>({
  create: () => [],
  update: (pastes, tr) => {
    let next = tr.docChanged ? pastes.map((paste) => movePaste(paste, tr)) : pastes;
    for (const effect of tr.effects) {
      if (effect.is(pasteStarted)) next = [...next, effect.value];
      if (effect.is(pasteEnded)) {
        const { id, inserted } = effect.value;
        next = next.filter((paste) => paste.id !== id);
        if (inserted === undefined) continue;
        // A later paste at the same place goes behind this one: the order of pasting is kept.
        next = next.map((paste) =>
          paste.id > id && paste.from === inserted.from
            ? { ...paste, from: inserted.to, to: Math.max(paste.to, inserted.to) }
            : paste,
        );
      }
    }
    return next;
  },
});

let lastPaste = 0;

/** The images of the note in the editor that are still on their way, `null` without one. */
export function pendingImages(view: EditorView): Promise<void> | null {
  const pastes = view.state.field(pendingPastes, false) ?? [];
  if (pastes.length === 0) return null;
  return Promise.all(pastes.map((paste) => paste.done)).then(() => undefined);
}

/**
 * Puts `insert` where the paste `id` stood; an empty one only ends the paste. `false` when its
 * note is gone or locked meanwhile.
 */
function finishPaste(view: EditorView, id: number, insert: string): boolean {
  const { state } = view;
  const paste = state.field(pendingPastes, false)?.find((each) => each.id === id);
  if (paste === undefined) return false;
  if (insert === "" || state.readOnly) {
    view.dispatch({ effects: pasteEnded.of({ id }) });
    return false;
  }
  const intact = state.sliceDoc(paste.from, paste.to) === paste.selected;
  const from = paste.from;
  const to = intact ? paste.to : from;
  const { main } = state.selection;
  // The cursor goes behind the image only when it still waits where the image was pasted.
  const waits = main.from === from && main.to === to;
  view.dispatch({
    changes: { from, to, insert },
    ...(waits
      ? { selection: EditorSelection.cursor(from + insert.length), scrollIntoView: true }
      : {}),
    effects: pasteEnded.of({ id, inserted: { from, to: from + insert.length } }),
    // A step of its own: one undo takes the image out and nothing typed before or after it.
    annotations: isolateHistory.of("full"),
    userEvent: "input.paste",
  });
  if (waits) showPasted(view, from + insert.length);
  return true;
}

/** Brings the image below the line at `pos` into view: a paste at the lower edge shows its image. */
function showPasted(view: EditorView, pos: number): void {
  const { node } = view.domAtPos(pos);
  const line = (node instanceof Element ? node : node.parentElement)?.closest(".cm-line");
  const slot = line?.nextElementSibling;
  const img = slot?.classList.contains("cm-note-image") === true ? slot.querySelector("img") : null;
  if (!img) return;
  const reveal = () => {
    img.scrollIntoView({ block: "nearest" });
  };
  // Its height is known once it is decoded.
  if (img.complete && img.naturalWidth > 0) reveal();
  else img.addEventListener("load", reveal, { once: true });
}

/** What the windows are told about a paste (see [`EditorImages`]). */
type PasteReports = Pick<EditorImages, "onFailed" | "onDropped" | "takes">;

async function storeImages(
  view: EditorView,
  files: readonly File[],
  scope: ImageScope,
  { onFailed, onDropped, takes }: PasteReports,
  gone: () => boolean,
): Promise<void> {
  // Asked before reading, so a huge file never fills the memory.
  const small = files.filter((file) => file.size <= MAX_IMAGE_BYTES);
  // Reported at the end: a window takes its line away at the next change, the paste below included.
  let failure: { error: unknown } | null =
    small.length < files.length ? { error: "image-too-large" } : null;
  if (small.length === 0) {
    onFailed(failure?.error);
    return;
  }
  const { from, to } = view.state.selection.main;
  lastPaste += 1;
  const id = lastPaste;
  let over: () => void = () => undefined;
  const done = new Promise<void>((resolve) => {
    over = resolve;
  });
  view.dispatch({
    effects: pasteStarted.of({ id, from, to, selected: view.state.sliceDoc(from, to), done }),
  });
  const links: string[] = [];
  try {
    try {
      for (const file of small) {
        links.push(imageMarkdown(await scope.add(await fileBase64(file))));
      }
    } catch (error) {
      failure = { error };
    }
    // A destroyed editor would still take the change and report it to be saved.
    const placed = !gone() && finishPaste(view, id, takes?.() === false ? "" : links.join("\n"));
    if (links.length > 0 && !placed) onDropped();
    else if (failure !== null) onFailed(failure.error);
  } finally {
    over();
  }
}

/** Takes pasted images into the note. */
export function imagePaste(scope: ImageScope, reports: PasteReports): Extension {
  let gone = false;
  return [
    pendingPastes,
    ViewPlugin.define(() => ({
      destroy: () => {
        gone = true;
      },
    })),
    EditorView.domEventHandlers({
      paste: (event, view) => {
        const files = pastedImages(event.clipboardData);
        if (files.length === 0) return false;
        event.preventDefault();
        if (!view.state.readOnly) {
          void storeImages(view, files, scope, reports, () => gone);
        }
        return true;
      },
    }),
  ];
}

/** A note that takes no images (a shared one): a pasted image only says so. */
export function imagesRefused(onRefused: () => void): Extension {
  return EditorView.domEventHandlers({
    paste: (event, view) => {
      if (pastedImages(event.clipboardData).length === 0) return false;
      event.preventDefault();
      if (!view.state.readOnly) onRefused();
      return true;
    },
  });
}
