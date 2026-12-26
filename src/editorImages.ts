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
// an image never ends up in another note; the person is told when it went nowhere. One over the
// limits is scaled down before (imageShrink.ts). Resizing an image is editorImageSize.ts.

import { isolateHistory } from "@codemirror/commands";
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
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

import { FILE_DROP } from "./browserGuard";
import { imageSizes, type LinkPlace, type ResizeWords } from "./editorImageSize";
import { imageTextButtons, type EditorImageText, type ImageTextRead } from "./editorImageText";
import { fitImage } from "./imageShrink";
import {
  fileBase64,
  imageLinks,
  imageMarkdown,
  pastedImages,
  type ImageScope,
  type ImageSource,
} from "./noteImages";
import { drawImage, setChosenWidth, type ImageWords } from "./noteImageView";

/** The words of an image in the editor. */
export type EditorImageWords = ImageWords & ResizeWords;

/** What the editor needs to show and take images. */
export interface EditorImages {
  /** The images of the note being loaded, asked for at each load. */
  scope: () => ImageScope;
  words: EditorImageWords;
  /** An image was not pasted: an error code of the backend, or "image-too-large" from here. */
  onFailed: (error: unknown) => void;
  /** An image was stored, but its note was left, reloaded or locked before it was put in. */
  onDropped: () => void;
  /** Images were pasted, at least one of them scaled down to fit. */
  onShrunk: () => void;
  /** Whether the note in the editor still takes one, for a window that leaves a note without
   * loading another into the editor. Without it, it does. */
  takes?: () => boolean;
  /** The text in an image (ADR 0051): copied or put into the note. Without it, not offered. */
  text?: EditorImageText;
}

// ---- Showing -----------------------------------------------------------------------------------

/** The widget each element was last drawn for. */
const current = new WeakMap<HTMLElement, ImageWidget>();

class ImageWidget extends WidgetType {
  constructor(
    readonly path: string,
    readonly alt: string,
    readonly width: number | null,
    /** Whether its size can be changed: not in a locked note. */
    readonly resizable: boolean,
    readonly source: ImageSource,
    readonly words: EditorImageWords,
    readonly text: ImageTextRead | null,
  ) {
    super();
  }

  override eq(other: ImageWidget): boolean {
    return (
      this.sameImage(other) &&
      other.alt === this.alt &&
      other.width === this.width &&
      other.resizable === this.resizable
    );
  }

  private sameImage(other: ImageWidget): boolean {
    return other.path === this.path && other.source === this.source;
  }

  private get name(): string {
    return this.alt.trim() === "" ? this.words.image : this.alt.trim();
  }

  private handle(slot: HTMLElement, view: EditorView): void {
    sizes.handle(view, slot, this.name, this.resizable ? this.words : null);
    if (this.text !== null) {
      imageTextButtons(view, slot, this.path, this.resizable, this.text, () => placeOf(view, slot));
    }
  }

  toDOM(view: EditorView): HTMLElement {
    const slot = view.dom.ownerDocument.createElement("div");
    slot.className = "cm-note-image";
    current.set(slot, this);
    setChosenWidth(slot, this.width);
    void drawImage(slot, this.path, this.alt, this.source, this.words, () => {
      // Another name or a lock may have come since the image was asked for.
      (current.get(slot) ?? this).handle(slot, view);
      view.requestMeasure();
    });
    return slot;
  }

  /** The same image in another size keeps its element: it neither blinks nor loses the focus. */
  override updateDOM(slot: HTMLElement, view: EditorView): boolean {
    const before = current.get(slot);
    const img = slot.querySelector("img");
    if (before === undefined || img === null || !this.sameImage(before)) return false;
    current.set(slot, this);
    img.alt = this.name;
    setChosenWidth(slot, this.width);
    this.handle(slot, view);
    return true;
  }

  override ignoreEvent(event: Event): boolean {
    // The handle's events are its own; a press on the image puts the cursor beside it.
    return (
      event.target instanceof Element &&
      event.target.closest(".cm-image-handle, .cm-image-text") !== null
    );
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
  words: EditorImageWords,
  before: DecorationSet,
  text: ImageTextRead | null,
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
  for (const { from, to, alt, width, path } of links) {
    if (to <= parsed ? !isImageAt(state, from) : !shownBefore(from, to)) continue;
    ranges.push(quietLink.range(from, to));
    ranges.push(
      Decoration.widget({
        widget: new ImageWidget(path, alt, width, !state.readOnly, source, words, text),
        block: true,
        side: 1,
      }).range(state.doc.lineAt(to).to),
    );
  }
  return Decoration.set(ranges, true);
}

/**
 * The link the image in `slot` stands for: the images of one line stand below it in the order of
 * their links. `null` where that cannot be told for sure.
 */
function placeOf(view: EditorView, slot: HTMLElement): LinkPlace | null {
  const widget = current.get(slot);
  const { state } = view;
  const line = state.doc.lineAt(view.posAtDOM(slot));
  let index = 0;
  let above = slot.previousElementSibling;
  for (
    ;
    above?.classList.contains("cm-note-image") === true;
    above = above.previousElementSibling
  ) {
    index += 1;
  }
  const link = imageLinks(line.text).filter(({ from }) => isImageAt(state, line.from + from))[
    index
  ];
  if (link === undefined || link.path !== widget?.path || link.width !== widget.width) return null;
  return { from: line.from + link.from, to: line.from + link.to };
}

const sizes = imageSizes(placeOf);

/** Shows each image of the note below the line that links it, with the handle for its size. */
export function shownImages(
  source: ImageSource,
  words: EditorImageWords,
  text: ImageTextRead | null = null,
): Extension {
  const shown = StateField.define<DecorationSet>({
    create: (state) => imageDecorations(state, source, words, Decoration.none, text),
    update: (shown, tr) =>
      tr.docChanged ||
      syntaxTree(tr.startState) !== syntaxTree(tr.state) ||
      tr.startState.readOnly !== tr.state.readOnly
        ? imageDecorations(tr.state, source, words, shown.map(tr.changes), text)
        : shown,
    provide: (field) => EditorView.decorations.from(field),
  });
  return [shown, sizes.extension];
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
  /** Not while only a file dialog is open. */
  waits: () => boolean;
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
  const pastes = (view.state.field(pendingPastes, false) ?? []).filter((paste) => paste.waits());
  if (pastes.length === 0) return null;
  return Promise.all(pastes.map((paste) => paste.done)).then(() => undefined);
}

/**
 * Puts `insert` where the paste `id` stood; an empty one only ends the paste. `false` when its
 * note is gone or locked meanwhile.
 */
function finishPaste(view: EditorView, id: number, insert: string, ownLine: boolean): boolean {
  const { state } = view;
  const paste = state.field(pendingPastes, false)?.find((each) => each.id === id);
  if (paste === undefined) return false;
  if (insert === "" || state.readOnly) {
    view.dispatch({ effects: pasteEnded.of({ id }) });
    return false;
  }
  const intact = state.sliceDoc(paste.from, paste.to) === paste.selected;
  const pasted = { from: paste.from, to: intact ? paste.to : paste.from };
  const { main } = state.selection;
  // The cursor goes behind the image only when it still waits where the image was pasted.
  const waits = main.from === pasted.from && main.to === pasted.to;
  let { from, to } = pasted;
  if (ownLine) ({ from, to, insert } = onOwnLine(state, from, to, insert));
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

/** The tables and code blocks on the lines from `from` to `to`: where nothing may be put into. */
function blockAt(state: EditorState, from: number, to: number) {
  const start = state.doc.lineAt(from).from;
  const end = state.doc.lineAt(to).to;
  const tree = ensureSyntaxTree(state, end, 200) ?? syntaxTree(state);
  const blocks: { from: number; to: number; closed: boolean }[] = [];
  tree.iterate({
    from: start,
    to: end,
    enter: (node) => {
      if (!["Table", "FencedCode", "CodeBlock"].includes(node.name)) return true;
      if (node.to < start || node.from > end) return false;
      // A fence without its closing mark runs to the end of the text.
      const closed = node.name !== "FencedCode" || node.node.getChildren("CodeMark").length > 1;
      blocks.push({ from: node.from, to: node.to, closed });
      return false;
    },
  });
  const [first] = blocks;
  const last = blocks.at(-1);
  if (first === undefined || last === undefined) return null;
  return { from: first.from, to: last.to, closed: last.closed };
}

/**
 * `insert` on a line of its own, without cutting a word: a place inside a written line moves to
 * that line's end, one in a table or a code block behind the whole of it, after a blank line (a
 * code block that is never closed: in front of it). At the end of the note a new line follows,
 * where the cursor then waits.
 */
function onOwnLine(state: EditorState, from: number, to: number, insert: string) {
  const { doc } = state;
  const block = blockAt(state, from, to);
  if (block !== null) {
    if (!block.closed) {
      const before = doc.lineAt(block.from).from;
      const gap = before > 0 && doc.lineAt(before - 1).text.trim() !== "" ? "\n" : "";
      return { from: before, to: before, insert: `${gap}${insert}\n\n` };
    }
    const after = doc.lineAt(block.to).to;
    return { from: after, to: after, insert: `\n\n${insert}${after === doc.length ? "\n" : ""}` };
  }
  let line = doc.lineAt(from);
  if (from === to && line.text.trim() !== "") from = to = line.to;
  line = doc.lineAt(from);
  if (doc.sliceString(line.from, from).trim() !== "") insert = `\n${insert}`;
  const end = doc.lineAt(to);
  if (doc.sliceString(to, end.to).trim() !== "") insert = `${insert}\n`;
  else if (to === doc.length) insert = `${insert}\n`;
  return { from, to, insert };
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
type PasteReports = Pick<EditorImages, "onFailed" | "onDropped" | "onShrunk" | "takes">;

/**
 * Keeps the place `at` for something that takes a moment (an image, an attached file): it moves
 * with the text, and `finish` puts the insert there, answering `false` when the note is gone.
 * [`pendingImages`] waits for it too. Needs [`imagePaste`] in the editor.
 */
export function laterInsert(
  view: EditorView,
  at: { from: number; to: number },
  { ownLine = false, waits = true } = {},
) {
  lastPaste += 1;
  const id = lastPaste;
  let over: () => void = () => undefined;
  const done = new Promise<void>((resolve) => {
    over = resolve;
  });
  const { from, to } = at;
  let waited = waits;
  view.dispatch({
    effects: pasteStarted.of({
      id,
      from,
      to,
      selected: view.state.sliceDoc(from, to),
      done,
      waits: () => waited,
    }),
  });
  return {
    finish: (insert: string): boolean => {
      try {
        return finishPaste(view, id, insert, ownLine);
      } finally {
        over();
      }
    },
    /** From now on whoever saves or leaves the note waits for it. */
    wait: () => {
      waited = true;
    },
    /** Ends it without touching a destroyed editor. */
    drop: () => {
      over();
    },
  };
}

export async function storeImages(
  view: EditorView,
  files: readonly File[],
  scope: ImageScope,
  { onFailed, onDropped, onShrunk, takes }: PasteReports,
  gone: () => boolean,
  at: { from: number; to: number } = view.state.selection.main,
  ownLine = false,
): Promise<void> {
  // Reported at the end: a window takes its line away at the next change, the paste below included.
  let failure: { error: unknown } | null = null;
  let shrunk = false;
  const later = laterInsert(view, at, { ownLine });
  const links: string[] = [];
  try {
    // One after another: a large one takes a lot of memory while it is scaled down.
    for (const file of files) {
      const image = await fitImage(file);
      if (image === null) {
        failure = { error: "image-too-large" };
        continue;
      }
      links.push(imageMarkdown(await scope.add(await fileBase64(image.blob))));
      shrunk ||= image.shrunk;
    }
  } catch (error) {
    failure = { error };
  }
  // A destroyed editor would still take the change and report it to be saved.
  let placed = false;
  if (gone()) later.drop();
  else placed = later.finish(takes?.() === false ? "" : links.join("\n"));
  if (links.length > 0 && !placed) onDropped();
  else if (failure !== null) onFailed(failure.error);
  else if (shrunk) onShrunk();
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

/** A note that takes no images or files (a shared one): a paste or a drop only says so. */
export function imagesRefused(onRefused: () => void): Extension {
  const takes = EditorView.contentAttributes.of({ [FILE_DROP]: "" });
  const handlers = EditorView.domEventHandlers({
    drop: (event, view) => {
      // CodeMirror would put the text of a dropped file into the note.
      if ((event.dataTransfer?.files.length ?? 0) === 0) return false;
      event.preventDefault();
      if (!view.state.readOnly) onRefused();
      return true;
    },
    paste: (event, view) => {
      if (pastedImages(event.clipboardData).length === 0) return false;
      event.preventDefault();
      if (!view.state.readOnly) onRefused();
      return true;
    },
  });
  return [takes, handlers];
}
