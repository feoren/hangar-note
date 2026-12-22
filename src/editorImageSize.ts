// The handle at the corner of an image in the editor (ADR 0038): dragging it, or the arrow keys on
// it, change the width noted in the image's link (imageWidth.ts).
//
// While the size changes only the drawing does; the text changes once at the end, as one step to
// undo. The place of the link is kept in a state field meanwhile: it moves with every change of the
// text, and is lost once the link itself changes or another note is loaded, which starts a new
// state. So a size never ends up at another image or in another note.

import { isolateHistory, redo, undo } from "@codemirror/commands";
import { syntaxTree } from "@codemirror/language";
import { StateEffect, StateField, type EditorState, type Extension } from "@codemirror/state";
import { ViewPlugin, type EditorView, type ViewUpdate } from "@codemirror/view";

import {
  clampWidth,
  MIN_IMAGE_WIDTH,
  splitWidth,
  widthBounds,
  widthChange,
  widthForKey,
  type WidthBounds,
} from "./imageWidth";
import { setChosenWidth } from "./noteImageView";

/** The words of the handle in the UI language. */
export interface ResizeWords {
  /** Its name: "Image size". */
  size: string;
  /** How it is used. */
  sizeHint: string;
}

/** The place of an image's link in the text. */
export interface LinkPlace {
  from: number;
  to: number;
}

const HANDLE = "cm-image-handle";
const PICKED = "cm-image-picked";
const RESIZING = "cm-image-resizing";
/** Pixels the pointer moves before a press counts as a drag: a hand is never quite still. */
const DRAG_START = 3;

// ---- The place in the text ---------------------------------------------------------------------

interface Resize extends LinkPlace {
  id: number;
  /** The link as it was; once it reads otherwise, the resize is off. */
  link: string;
}

const resizeStarted = StateEffect.define<Resize>();
const resizeEnded = StateEffect.define<number>();

const currentResize = StateField.define<Resize | null>({
  create: () => null,
  update: (resize, tr) => {
    let next = resize;
    if (next !== null && tr.docChanged) {
      const from = tr.changes.mapPos(next.from, 1);
      const to = tr.changes.mapPos(next.to, -1);
      const intact = from < to && tr.state.sliceDoc(from, to) === next.link;
      next = intact ? { ...next, from, to } : null;
    }
    for (const effect of tr.effects) {
      if (effect.is(resizeStarted)) next = effect.value;
      if (effect.is(resizeEnded) && next?.id === effect.value) next = null;
    }
    return next;
  },
});

function inTable(state: EditorState, pos: number): boolean {
  let node: ReturnType<ReturnType<typeof syntaxTree>["resolveInner"]> | null = syntaxTree(
    state,
  ).resolveInner(pos, 1);
  for (; node !== null; node = node.parent) if (node.name === "Table") return true;
  return false;
}

/** The alternative text of a link as it stands there, with its width. */
const altOf = (link: string) => link.slice(2, link.indexOf("]("));

/** Notes `width` in the link of the resize `id`; `false` when its place is gone or locked. */
function writeWidth(view: EditorView, id: number, width: number | null): boolean {
  const { state } = view;
  const resize = state.field(currentResize, false);
  if (resize?.id !== id) return false;
  const alt = altOf(resize.link);
  const same = splitWidth(alt).width === width;
  if (state.readOnly || same) {
    view.dispatch({ effects: resizeEnded.of(id) });
    return same;
  }
  const change = widthChange(alt, width, inTable(state, resize.from));
  const start = resize.from + 2;
  view.dispatch({
    changes: { from: start + change.from, to: start + alt.length, insert: change.insert },
    effects: resizeEnded.of(id),
    annotations: isolateHistory.of("full"),
    userEvent: "input.imageSize",
  });
  return true;
}

// ---- One resize --------------------------------------------------------------------------------

let lastResize = 0;

/** A size being changed: by a drag until it is let go, by the keys until Enter or the focus goes. */
interface Session {
  id: number;
  slot: HTMLElement;
  bounds: WidthBounds;
  /** The width when it began, and the one shown now. */
  start: number;
  width: number;
  /** The width noted in the text, shown again when nothing comes of it. */
  noted: number | null;
  /** Takes its listeners back. */
  over: AbortController;
}

class ImageSizes {
  private session: Session | null = null;

  constructor(
    private readonly view: EditorView,
    private readonly placeOf: (view: EditorView, slot: HTMLElement) => LinkPlace | null,
  ) {}

  update(update: ViewUpdate): void {
    const { session } = this;
    if (session === null) return;
    const kept = update.state.field(currentResize, false)?.id === session.id;
    if (!kept || update.state.readOnly) this.drop(session);
  }

  destroy(): void {
    if (this.session !== null) this.drop(this.session);
  }

  /** Whether the size of `slot` is being changed, `null` for any. */
  active(slot: HTMLElement): Session | null {
    return this.session?.slot === slot ? this.session : null;
  }

  begin(slot: HTMLElement): Session | null {
    this.commit();
    const { view } = this;
    const img = slot.querySelector("img");
    const place = view.state.readOnly || img === null ? null : this.placeOf(view, slot);
    const bounds = img === null ? null : widthBounds(img.naturalWidth, slot.clientWidth);
    if (img === null || place === null || bounds === null) return null;
    lastResize += 1;
    const id = lastResize;
    const link = view.state.sliceDoc(place.from, place.to);
    view.dispatch({ effects: resizeStarted.of({ ...place, id, link }) });
    const start = img.offsetWidth;
    const noted = splitWidth(altOf(link)).width;
    this.session = { id, slot, bounds, start, width: start, noted, over: new AbortController() };
    return this.session;
  }

  show(session: Session, width: number): void {
    session.width = clampWidth(width, session.bounds, session.start);
    setChosenWidth(session.slot, session.width);
    describe(session.slot, session.width, session.bounds);
    this.view.requestMeasure();
  }

  /** Takes the listeners back and shows the noted size again. No change of the editor. */
  private drop(session: Session): void {
    this.session = null;
    session.over.abort();
    session.slot.classList.remove(RESIZING);
    setChosenWidth(session.slot, session.noted);
    this.view.requestMeasure();
  }

  cancel(): void {
    cancelImageSize(this.view);
  }

  /** Writes the size shown; one that never changed is no change of the text. */
  commit(): void {
    const { session } = this;
    if (session === null) return;
    if (session.width === session.start) this.cancel();
    else this.write(session, session.width);
  }

  /** The automatic size again. */
  reset(slot: HTMLElement): void {
    const session = this.active(slot) ?? this.begin(slot);
    if (session !== null) this.write(session, null);
  }

  private write(session: Session, width: number | null): void {
    // Kept as drawn until the new text is: the image does not jump back in between.
    this.session = null;
    session.over.abort();
    session.slot.classList.remove(RESIZING);
    const written = writeWidth(this.view, session.id, width);
    setChosenWidth(session.slot, written ? width : session.noted);
    this.view.requestMeasure();
  }

  /** Remembers the image clicked last: its handle stays without the pointer over it. */
  pick(target: EventTarget | null): void {
    const slot = target instanceof HTMLImageElement ? target.closest(".cm-note-image") : null;
    for (const each of this.view.contentDOM.querySelectorAll(`.${PICKED}`)) {
      if (each !== slot) each.classList.remove(PICKED);
    }
    slot?.classList.add(PICKED);
  }
}

/** Tells assistive technology the width shown. */
function describe(slot: HTMLElement, width: number, bounds: WidthBounds | null): void {
  const handle = slot.querySelector(`.${HANDLE}`);
  if (handle === null) return;
  handle.setAttribute("aria-valuenow", String(width));
  handle.setAttribute("aria-valuetext", `${String(width)} px`);
  if (bounds !== null) handle.setAttribute("aria-valuemax", String(bounds.max));
}

/** The resizing of images; `placeOf` finds the link an image of the editor stands for. */
export function imageSizes(placeOf: (view: EditorView, slot: HTMLElement) => LinkPlace | null) {
  const plugin = ViewPlugin.define((view) => new ImageSizes(view, placeOf), {
    eventHandlers: {
      mousedown(event) {
        this.pick(event.target);
      },
    },
  });
  const extension: Extension = [currentResize, plugin];
  return {
    extension,
    /** Gives the image in `slot` its handle, or takes it away; `name` is the image's. */
    handle: (view: EditorView, slot: HTMLElement, name: string, words: ResizeWords | null) => {
      const img = slot.querySelector("img");
      const wanted = words !== null && img !== null && img.naturalWidth > MIN_IMAGE_WIDTH;
      const present = slot.querySelector(`.${HANDLE}`);
      if (!wanted) {
        present?.remove();
        return;
      }
      const handle = present ?? createHandle(view, slot, words, () => view.plugin(plugin));
      handle.setAttribute("aria-label", `${words.size}: ${name}`);
      if (present === null) slot.append(handle);
      const { width } = img;
      describe(slot, width, { min: MIN_IMAGE_WIDTH, max: Math.max(width, img.naturalWidth) });
    },
  };
}

/** Ends a change of an image's size without writing it (Escape); `false` when none is under way. */
export function cancelImageSize(view: EditorView): boolean {
  const resize = view.state.field(currentResize, false) ?? null;
  // The plugin takes its listeners and the drawing back once the place is gone.
  if (resize !== null) view.dispatch({ effects: resizeEnded.of(resize.id) });
  return resize !== null;
}

function createHandle(
  view: EditorView,
  slot: HTMLElement,
  words: ResizeWords,
  sizes: () => ImageSizes | null,
): HTMLElement {
  const handle = view.dom.ownerDocument.createElement("span");
  handle.className = HANDLE;
  handle.tabIndex = 0;
  // A slider in all but looks: one value between two ends, changed with the arrow keys.
  handle.setAttribute("role", "slider");
  handle.setAttribute("aria-valuemin", String(MIN_IMAGE_WIDTH));
  handle.title = words.sizeHint;

  handle.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || !event.isPrimary) return;
    const all = sizes();
    const session = all?.begin(slot) ?? null;
    if (all === null || session === null) return;
    handle.setPointerCapture(event.pointerId);
    slot.classList.add(RESIZING);
    const startX = event.clientX;
    let dragging = false;
    const { signal } = session.over;
    handle.addEventListener(
      "pointermove",
      (move) => {
        const moved = move.clientX - startX;
        dragging ||= Math.abs(moved) >= DRAG_START;
        if (dragging) all.show(session, session.start + moved);
      },
      { signal },
    );
    handle.addEventListener(
      "pointerup",
      () => {
        const changed = session.width !== session.start;
        all.commit();
        // So that Ctrl+Z takes the new size back right away.
        if (changed) view.focus();
      },
      { signal },
    );
    for (const lost of ["pointercancel", "lostpointercapture"]) {
      handle.addEventListener(
        lost,
        () => {
          all.cancel();
        },
        { signal },
      );
    }
    // The focus stays where it was, so Escape is caught wherever it goes.
    view.dom.ownerDocument.defaultView?.addEventListener(
      "keydown",
      (key) => {
        if (key.key !== "Escape") return;
        key.preventDefault();
        key.stopPropagation();
        all.cancel();
      },
      { signal, capture: true },
    );
  });
  // Neither the cursor nor the focus moves with a press on the handle.
  handle.addEventListener("mousedown", (event) => {
    event.preventDefault();
  });
  handle.addEventListener("dblclick", (event) => {
    event.preventDefault();
    sizes()?.reset(slot);
    view.focus();
  });

  handle.addEventListener("focus", () => {
    const img = slot.querySelector("img");
    if (img !== null) {
      describe(slot, img.offsetWidth, widthBounds(img.naturalWidth, slot.clientWidth));
    }
  });
  handle.addEventListener("blur", () => {
    // The image may be leaving the editor right now, which takes no change until it is done.
    queueMicrotask(() => {
      const all = sizes();
      if (all?.active(slot) != null && !slot.classList.contains(RESIZING)) all.commit();
    });
  });
  handle.addEventListener("keydown", (event) => {
    const all = sizes();
    if (all === null || slot.classList.contains(RESIZING)) return;
    if (!onKey(view, all, slot, event)) return;
    event.preventDefault();
    event.stopPropagation();
  });
  return handle;
}

/** A key on the handle; whether it did something. */
function onKey(
  view: EditorView,
  all: ImageSizes,
  slot: HTMLElement,
  event: KeyboardEvent,
): boolean {
  const session = all.active(slot);
  const { key } = event;
  if (event.altKey) return false;
  if (event.ctrlKey || event.metaKey) {
    const letter = key.toLowerCase();
    if (letter !== "z" && letter !== "y") return false;
    all.commit();
    (letter === "y" || event.shiftKey ? redo : undo)(view);
    return true;
  }
  if (key === "Escape") {
    if (session === null) view.focus();
    else all.cancel();
    return true;
  }
  if (key === "Enter") {
    all.commit();
    return true;
  }
  if (key === "Delete" || key === "Backspace") {
    all.reset(slot);
    return true;
  }
  const img = slot.querySelector("img");
  const bounds = img === null ? null : widthBounds(img.naturalWidth, slot.clientWidth);
  if (img === null || bounds === null) return false;
  const width = widthForKey(key, event.shiftKey, session?.width ?? img.offsetWidth, bounds);
  if (width === null) return false;
  const active = session ?? all.begin(slot);
  if (active !== null) all.show(active, width);
  return true;
}
