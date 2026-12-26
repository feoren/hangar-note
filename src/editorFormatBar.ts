// The format bar over a selection (ADR 0040): bold, italic, struck, heading, bullet list, task and
// a link to a note, for people who know neither Markdown nor the shortcuts. It runs the same
// commands as the shortcuts (editorFormat.ts) and shows what the selection already has.
//
// It never takes the focus, waits until the mouse button is up and the marks of the line have
// settled (editorMarks.ts), and stays off the selected text: above it, below it where there is no
// room above. Escape closes it until the selection changes.

import { completionStatus } from "@codemirror/autocomplete";
import { syntaxTree } from "@codemirror/language";
import { Prec, type EditorState, type Extension } from "@codemirror/state";
import { EditorView, ViewPlugin, type ViewUpdate } from "@codemirror/view";

import { activeFormats, canInsertTable, canLink, inCodeBlock, type Format } from "./editorFormat";
import type { Translate } from "./i18n";
import { lineIcon, type IconShape } from "./lineIcon";
import { LINK_DOUBLE_CLICK_MS } from "./links";
import { shortcutLabel, type Platform } from "./shortcuts";

export interface EditorFormatBar {
  /** The bar's name for screen readers. */
  label: string;
  /** A button's name, and its tooltip with the shortcut. */
  words: (format: Format) => { name: string; title: string };
  /** "Move into its own note" (ADR 0075), where the window can. */
  split?: { name: string; run: () => void };
  /** The bar came or went; a sticky note puts its fixed buttons away meanwhile. */
  onShown?: (shown: boolean) => void;
}

/** The bar's words in the UI language. */
export function formatBarWords(t: Translate, platform: Platform): EditorFormatBar {
  return {
    label: t("format.bar"),
    words: (format) => {
      if (format === "table") {
        const name = t("table.insert");
        return { name, title: name };
      }
      const name = t(`format.${format}`);
      const keys = shortcutLabel(format, platform, t);
      return { name, title: t("common.withShortcut", { label: name, keys }) };
    },
  };
}

// ---- Rules -------------------------------------------------------------------------------------

/** Whether the selection is one to format: some text, writable, outside code blocks. */
export function wantsBar(state: EditorState): boolean {
  const { main, ranges } = state.selection;
  if (state.readOnly || main.empty || ranges.length > 1) return false;
  return state.sliceDoc(main.from, main.to).trim() !== "" && !inCodeBlock(state);
}

export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface Size {
  width: number;
  height: number;
}

/** Between the bar and the selection. */
const GAP = 6;
/** Between the bar and the edge of the text or the window. */
const EDGE = 4;

/**
 * Where the bar goes, in the window's pixels: centered above the selection, below it without room
 * above. A selection taller than the text's visible part leaves neither; then the bar stands at
 * the top of that part. To the sides it stays over the text and its line numbers, since a box
 * around them may cut it off or lie above it, and only a text narrower than the bar leaves it the
 * window. `null` while the selection is scrolled out of sight.
 */
export function placeBar(
  selection: Box,
  bar: Size,
  text: Box,
  window: Size,
): { left: number; top: number } | null {
  if (selection.bottom <= text.top || selection.top >= text.bottom) return null;
  const middle = (selection.left + selection.right) / 2 - bar.width / 2;
  let first = Math.max(0, text.left) + EDGE;
  let last = Math.min(window.width, text.right) - EDGE - bar.width;
  if (last < first) {
    first = EDGE;
    last = window.width - EDGE - bar.width;
  }
  const left = Math.max(first, Math.min(middle, last));
  const above = selection.top - GAP - bar.height;
  const below = selection.bottom + GAP;
  // Above may reach over the note's header, but not where the selection starts out of sight.
  if (selection.top >= text.top - 1 && above >= EDGE) return { left, top: above };
  if (selection.bottom <= text.bottom + 1 && below + bar.height <= window.height - EDGE) {
    return { left, top: below };
  }
  return { left, top: Math.max(EDGE, text.top + EDGE) };
}

// ---- Drawing -----------------------------------------------------------------------------------

const LINES: IconShape = ["path", { d: "M6 4.5h7.5M6 11.5h7.5" }];
const ICONS: Partial<Record<Format, readonly IconShape[]>> = {
  heading: [["path", { d: "M4 3v10M12 3v10M4 8h8" }]],
  // As BulletIcon and TaskIcon (icons.tsx), which the fixed bar of a sticky note shows.
  bullet: [
    ["circle", { cx: "3", cy: "4.5", r: "0.7", fill: "currentColor" }],
    ["circle", { cx: "3", cy: "11.5", r: "0.7", fill: "currentColor" }],
    LINES,
  ],
  task: [
    ["rect", { x: "2", y: "2.5", width: "4", height: "4", rx: "1" }],
    ["path", { d: "M2.8 11.6l1.2 1.2 2.2-2.6" }],
    ["path", { d: "M8.5 4.5h5M8.5 11.5h5" }],
  ],
  table: [["path", { d: "M2 3h12v10H2zM2 6.5h12M6 6.5V13M10 6.5V13" }]],
  link: [
    ["path", { d: "M6.8 9.2a2.6 2.6 0 0 0 3.7 0l2.2-2.2a2.6 2.6 0 0 0-3.7-3.7l-.9.9" }],
    ["path", { d: "M9.2 6.8a2.6 2.6 0 0 0-3.7 0L3.3 9a2.6 2.6 0 0 0 3.7 3.7l.9-.9" }],
  ],
};
/** As SplitIcon (icons.tsx): a part leaving the page. */
const SPLIT: readonly IconShape[] = [
  ["path", { d: "M9 2.5H3.5v11h9V8" }],
  ["path", { d: "M10 6l3.5-3.5M10.5 2.5h3v3" }],
];
const LETTERS: Partial<Record<Format, readonly ["b" | "i" | "s", string]>> = {
  bold: ["b", "B"],
  italic: ["i", "I"],
  strike: ["s", "S"],
};

const ORDER: readonly Format[] = [
  "bold",
  "italic",
  "strike",
  "heading",
  "bullet",
  "task",
  "table",
  "link",
];

/** After the last press: a double click is over, and the marks of the line have come (260 ms). */
const AFTER_PRESS_MS = LINK_DOUBLE_CLICK_MS + 30;
/** After a key: Shift and an arrow held down do not make the bar flicker along. */
const AFTER_KEY_MS = 150;

class FormatBar {
  private readonly dom: HTMLElement;
  private readonly buttons = new Map<Format, HTMLButtonElement>();
  private shown = false;
  private pressed = false;
  /** Closed with Escape; the next selection brings the bar back. */
  private dismissed = false;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private stopListening: (() => void) | null = null;

  constructor(
    private readonly view: EditorView,
    private readonly bar: EditorFormatBar,
    links: boolean,
    run: (view: EditorView, format: Format) => void,
  ) {
    const doc = view.dom.ownerDocument;
    this.dom = doc.createElement("div");
    this.dom.className = "cm-format-bar";
    this.dom.setAttribute("role", "toolbar");
    this.dom.setAttribute("aria-label", bar.label);
    this.dom.hidden = true;
    // The focus and the selection stay in the editor.
    this.dom.addEventListener("mousedown", (event) => {
      event.preventDefault();
    });
    for (const format of ORDER) {
      if (format === "link" && !links) continue;
      const button = doc.createElement("button");
      const { name, title } = bar.words(format);
      button.type = "button";
      // The keyboard has the shortcut the tooltip names, so Tab goes past the bar.
      button.tabIndex = -1;
      button.dataset.format = format;
      button.title = title;
      button.setAttribute("aria-label", name);
      const letter = LETTERS[format];
      if (letter === undefined) button.append(lineIcon(ICONS[format] ?? [], 16));
      else {
        const [tag, text] = letter;
        const drawn = doc.createElement(tag);
        drawn.textContent = text;
        button.append(drawn);
      }
      button.addEventListener("click", () => {
        run(view, format);
      });
      this.buttons.set(format, button);
      this.dom.append(button);
    }
    const { split } = bar;
    if (split !== undefined) {
      const button = doc.createElement("button");
      button.type = "button";
      button.tabIndex = -1;
      button.dataset.action = "split";
      button.title = split.name;
      button.setAttribute("aria-label", split.name);
      button.append(lineIcon(SPLIT, 16));
      button.addEventListener("click", () => {
        split.run();
      });
      this.dom.append(button);
    }
    view.dom.append(this.dom);
    view.scrollDOM.addEventListener("scroll", this.follow, { passive: true });
    // The notes area scrolls a page around the editor, and a window may change its size.
    doc.addEventListener("scroll", this.follow, { passive: true, capture: true });
    doc.defaultView?.addEventListener("resize", this.follow);
  }

  update(update: ViewUpdate) {
    if (update.selectionSet && !update.docChanged) this.dismissed = false;
    if (
      !update.selectionSet &&
      !update.docChanged &&
      !update.focusChanged &&
      !update.geometryChanged &&
      update.startState.readOnly === update.state.readOnly &&
      syntaxTree(update.startState) === syntaxTree(update.state)
    ) {
      return;
    }
    this.refresh(AFTER_KEY_MS);
  }

  press() {
    this.pressed = true;
    this.hide();
    this.stopListening?.();
    const doc = this.view.dom.ownerDocument;
    const up = () => {
      this.stopListening?.();
      this.pressed = false;
      this.dismissed = false;
      this.refresh(AFTER_PRESS_MS);
    };
    doc.addEventListener("mouseup", up);
    doc.addEventListener("dragend", up);
    this.stopListening = () => {
      doc.removeEventListener("mouseup", up);
      doc.removeEventListener("dragend", up);
      this.stopListening = null;
    };
  }

  /** Closes the bar; `false` when there was none to close. */
  close(): boolean {
    if (!this.shown) return false;
    this.dismissed = true;
    this.hide();
    return true;
  }

  destroy() {
    this.hide();
    this.stopListening?.();
    const doc = this.view.dom.ownerDocument;
    this.view.scrollDOM.removeEventListener("scroll", this.follow);
    doc.removeEventListener("scroll", this.follow, { capture: true });
    doc.defaultView?.removeEventListener("resize", this.follow);
    this.dom.remove();
  }

  private readonly follow = () => {
    if (this.shown) this.place();
  };

  /** Shows, moves or hides the bar for the editor as it is now. */
  private refresh(delay: number) {
    const { view } = this;
    const wanted =
      !this.pressed &&
      !this.dismissed &&
      view.hasFocus &&
      !view.composing &&
      completionStatus(view.state) === null &&
      wantsBar(view.state);
    if (!wanted) {
      this.hide();
      return;
    }
    if (this.shown) {
      this.paint();
      this.place();
      return;
    }
    // Each further key starts the wait anew, a release of the button always waits its own time.
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = null;
      this.shown = true;
      this.paint();
      this.place();
      this.bar.onShown?.(true);
    }, delay);
  }

  private hide() {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    this.dom.hidden = true;
    if (!this.shown) return;
    this.shown = false;
    this.bar.onShown?.(false);
  }

  private paint() {
    const { state } = this.view;
    const active = activeFormats(state);
    for (const [format, button] of this.buttons) {
      // A table is put in, never taken away: it has no pressed state.
      if (format === "table") button.disabled = !canInsertTable(state);
      else button.setAttribute("aria-pressed", String(active.has(format)));
      if (format === "link") button.disabled = !canLink(state);
    }
  }

  private place() {
    const { view, dom } = this;
    view.requestMeasure({
      key: this,
      read: () => {
        const { from, to } = view.state.selection.main;
        const start = view.coordsAtPos(from, 1);
        const end = view.coordsAtPos(to, -1);
        const text = view.scrollDOM.getBoundingClientRect();
        // Text far out of sight is not drawn and has no place: it lies beyond the visible part.
        const top = start?.top ?? Number.NEGATIVE_INFINITY;
        const bottom = end?.bottom ?? Number.POSITIVE_INFINITY;
        const oneLine = start !== null && end !== null && end.top < start.bottom;
        const { clientWidth, clientHeight } = dom.ownerDocument.documentElement;
        return {
          selection: {
            top,
            bottom,
            left: start?.left ?? text.left,
            right: oneLine ? end.right : (start?.left ?? text.left),
          },
          text: visiblePart(view),
          window: { width: clientWidth, height: clientHeight },
        };
      },
      write: ({ selection, text, window }) => {
        if (!this.shown) return;
        dom.hidden = false;
        const { offsetWidth: width, offsetHeight: height } = dom;
        const spot = placeBar(selection, { width, height }, text, window);
        if (spot === null) {
          dom.hidden = true;
          return;
        }
        // A box around the editor may be what "fixed" counts from (the paper look's sheet), so the
        // place is given from wherever the bar's own zero lies.
        dom.style.left = "0";
        dom.style.top = "0";
        const zero = dom.getBoundingClientRect();
        dom.style.left = `${String(Math.round(spot.left - zero.left))}px`;
        dom.style.top = `${String(Math.round(spot.top - zero.top))}px`;
      },
    });
  }
}

/** The part of the text in sight: the editor inside every box around it that scrolls. */
function visiblePart(view: EditorView): Box {
  const own = view.scrollDOM.getBoundingClientRect();
  const box = { left: own.left, top: own.top, right: own.right, bottom: own.bottom };
  for (let at = view.dom.parentElement; at !== null; at = at.parentElement) {
    if (at.scrollHeight <= at.clientHeight) continue;
    const { overflowY } = getComputedStyle(at);
    if (overflowY !== "auto" && overflowY !== "scroll") continue;
    const outer = at.getBoundingClientRect();
    box.top = Math.max(box.top, outer.top);
    box.bottom = Math.min(box.bottom, outer.bottom);
  }
  return box;
}

const barPlugin = ViewPlugin.define<FormatBar, BarSetup>(
  (view, { bar, links, run }) => new FormatBar(view, bar, links, run),
  {
    eventObservers: {
      // On the text only: the bar stands beside it, so a press on a button is no new selection.
      mousedown() {
        this.press();
      },
    },
    eventHandlers: {
      keydown(event) {
        if (event.key !== "Escape" || !this.close()) return false;
        event.preventDefault();
        event.stopPropagation();
        return true;
      },
    },
  },
);

interface BarSetup {
  bar: EditorFormatBar;
  /** Whether a selection can become a link to a note here. */
  links: boolean;
  run: (view: EditorView, format: Format) => void;
}

export function formatBar(setup: BarSetup): Extension {
  // Before the editor's keys: its own Escape would drop the selection as well.
  return Prec.high(barPlugin.of(setup));
}

/** Closes the bar of `view`; `false` when none is open. */
export function closeFormatBar(view: EditorView): boolean {
  return view.plugin(barPlugin)?.close() ?? false;
}
