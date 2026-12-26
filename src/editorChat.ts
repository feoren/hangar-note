// The AI's proposal inside the editor (ADR 0050). The document is not touched while the model
// writes or while its proposal waits: old lines are struck through, new ones shown below them in
// a block of their own, and the editor is locked. So nothing is saved, the file stays as it was,
// and keeping the proposal is one ordinary edit (editor.ts, `chatKeep`). Any other change of the
// document drops the proposal. The model's text is only ever set as text.

import {
  EditorState,
  Prec,
  StateEffect,
  StateField,
  type Range,
  type Text,
} from "@codemirror/state";
import { Decoration, EditorView, WidgetType, type DecorationSet } from "@codemirror/view";

import { diffLines } from "./chatDiff";
import { drawnRow, inFirstCell, tableRows } from "./editorTables";
import { isRow, type Align } from "./tables";
import { visible } from "./hiddenChars";

export interface ChatPreview {
  /** The document the proposal was made for. */
  base: string;
  /** The whole document as proposed, as far as written. */
  next: string;
  done: boolean;
  /** Said by a screen reader before a line that goes and a line that comes. */
  labels?: ChatLabels | undefined;
}

export interface ChatLabels {
  removed: string;
  added: string;
}

export const setChatPreview = StateEffect.define<ChatPreview | null>();

const TASK = /^(\s*)(?:[-*+]|\d+[.)])\s+\[([ xX])\]\s?(.*)$/;
const HEADING = /^#{1,6}\s+(.*)$/;

/** Text for a screen reader only. */
function spoken(doc: Document, text: string): HTMLElement {
  const span = doc.createElement("span");
  span.className = "sr-only";
  span.textContent = `${text}: `;
  return span;
}

class RemovedLabel extends WidgetType {
  constructor(readonly label: string) {
    super();
  }

  override eq(other: RemovedLabel): boolean {
    return other.label === this.label;
  }

  toDOM(view: EditorView): HTMLElement {
    return spoken(view.dom.ownerDocument, this.label);
  }
}

function writingCaret(doc: Document): HTMLElement {
  const caret = doc.createElement("span");
  caret.className = "cm-ai-caret";
  caret.setAttribute("aria-hidden", "true");
  return caret;
}

/** A new row inside a table, in the table's own columns. */
class AddedRow extends WidgetType {
  constructor(
    readonly line: string,
    readonly aligns: readonly Align[],
    readonly head: boolean,
    readonly writing: boolean,
    readonly label: string,
  ) {
    super();
  }

  override eq(other: AddedRow): boolean {
    return (
      other.line === this.line &&
      other.head === this.head &&
      other.writing === this.writing &&
      other.label === this.label &&
      other.aligns.join() === this.aligns.join()
    );
  }

  toDOM(view: EditorView): HTMLElement {
    const doc = view.dom.ownerDocument;
    const row = drawnRow(doc, visible(this.line), this.aligns);
    if (this.head) row.classList.add("cm-table-head");
    if (this.label !== "") row.firstElementChild?.prepend(spoken(doc, this.label));
    if (this.writing) row.lastElementChild?.append(writingCaret(doc));
    return row;
  }
}

class AddedLines extends WidgetType {
  constructor(
    readonly lines: readonly string[],
    readonly writing: boolean,
    readonly label: string,
  ) {
    super();
  }

  override eq(other: AddedLines): boolean {
    return (
      other.writing === this.writing &&
      other.label === this.label &&
      other.lines.length === this.lines.length &&
      other.lines.every((line, at) => line === this.lines[at])
    );
  }

  toDOM(view: EditorView): HTMLElement {
    const doc = view.dom.ownerDocument;
    const block = doc.createElement("div");
    block.className = "cm-ai-added";
    this.lines.forEach((raw, at) => {
      const row = doc.createElement("div");
      row.className = "cm-ai-line";
      const line = visible(raw);
      const task = TASK.exec(line);
      const heading = HEADING.exec(line);
      if (task) {
        const box = doc.createElement("input");
        box.type = "checkbox";
        box.className = "cm-task";
        box.checked = task[2] !== " ";
        box.disabled = true;
        row.append(task[1] ?? "", box, ` ${task[3] ?? ""}`);
      } else if (heading) {
        row.classList.add("cm-ai-heading");
        row.textContent = heading[1] ?? "";
      } else {
        row.textContent = line === "" ? " " : line;
      }
      if (this.label !== "") row.prepend(spoken(doc, this.label));
      if (this.writing && at === this.lines.length - 1) row.append(writingCaret(doc));
      block.append(row);
    });
    return block;
  }
}

const removedLine = Decoration.line({ class: "cm-ai-removed" });

function decorations(state: EditorState, preview: ChatPreview | null): DecorationSet {
  if (preview === null) return Decoration.none;
  const { doc } = state;
  const ranges: Range<Decoration>[] = [];
  const hunks = diffLines(preview.base, preview.next, preview.done);
  hunks.forEach((hunk, index) => {
    for (let line = hunk.from; line < hunk.to && line < doc.lines; line += 1) {
      const { from, text } = doc.line(line + 1);
      ranges.push(removedLine.range(from));
      if (preview.labels !== undefined) {
        const widget = new RemovedLabel(preview.labels.removed);
        ranges.push(Decoration.widget({ widget, side: -1 }).range(from + inFirstCell(text)));
      }
    }
    if (hunk.add.length === 0) return;
    const writing = !preview.done && index === hunks.length - 1;
    const label = preview.labels?.added ?? "";
    // Below the lines that go; above the line it comes before when none go.
    const after = hunk.to > hunk.from || hunk.from >= doc.lines;
    let at = after
      ? doc.line(Math.min(Math.max(hunk.to, 1), doc.lines)).to
      : doc.line(hunk.from + 1).from;
    let side = after ? 1 : -1;
    // Rows that join a table stand behind the row before them: inside the table's own box.
    let table = hunk.add.some(isRow) ? tableRows(state, at) : null;
    if (!after && hunk.from > 0 && hunk.add.some(isRow)) {
      const above = doc.line(hunk.from).to;
      const joined = tableRows(state, above);
      if (joined !== null) [table, at, side] = [joined, above, 1];
    }
    // Lines that come before a header stay outside.
    if (!after && table !== null && at <= table.from) table = null;
    const block = (lines: readonly string[], last: boolean) => {
      const widget = new AddedLines(lines, writing && last, label);
      ranges.push(Decoration.widget({ widget, block: true, side }).range(at));
    };
    if (table === null) {
      block(hunk.add, true);
      return;
    }
    const header = doc.lineAt(table.from).number - 1;
    let text: string[] = [];
    for (const [number, line] of hunk.add.entries()) {
      const last = number === hunk.add.length - 1;
      if (!isRow(line)) {
        text.push(line);
        if (last) block(text, true);
        continue;
      }
      if (text.length > 0) block(text, false);
      text = [];
      const head = number === 0 && hunk.from === header;
      const widget = new AddedRow(line, table.aligns, head, writing && last, label);
      ranges.push(Decoration.widget({ widget, block: true, side }).range(at));
    }
  });
  return Decoration.set(ranges, true);
}

/** Where the latest change of a proposal stands, to scroll there; `null` without one. */
export function lastChange(doc: Text, preview: ChatPreview): number | null {
  const hunk = diffLines(preview.base, preview.next, preview.done).at(-1);
  if (hunk === undefined) return null;
  return doc.line(Math.min(Math.max(hunk.to, 1), doc.lines)).to;
}

/** How far to scroll so that `caret` stands inside `box` with some room; 0 when it does. */
export function followShift(
  caret: { top: number; bottom: number },
  box: { top: number; bottom: number },
  margin = 24,
): number {
  if (caret.bottom + margin > box.bottom) return caret.bottom + margin - box.bottom;
  if (caret.top - margin < box.top) return caret.top - margin - box.top;
  return 0;
}

function scroller(from: Element): Element | null {
  for (let each = from.parentElement; each !== null; each = each.parentElement) {
    const { overflowY } = getComputedStyle(each);
    if ((overflowY === "auto" || overflowY === "scroll") && each.scrollHeight > each.clientHeight) {
      return each;
    }
  }
  return null;
}

/** The ways a person scrolls: wheel, finger, scrollbar, keys. */
const SCROLLING = ["wheel", "touchmove", "pointerdown", "keydown"] as const;

/**
 * Calls `stop` when the person moves what scrolls around the editor, the editor itself included;
 * the chat below is outside of it. Returns how to stop listening.
 */
export function watchScrolling(view: EditorView, stop: () => void): () => void {
  const doc = view.dom.ownerDocument;
  const onEvent = (event: Event) => {
    const box = scroller(view.contentDOM) ?? view.dom;
    if (event.target instanceof Node && box.contains(event.target)) stop();
  };
  for (const type of SCROLLING) doc.addEventListener(type, onEvent, true);
  return () => {
    for (const type of SCROLLING) doc.removeEventListener(type, onEvent, true);
  };
}

/** Keeps the writing mark of the proposal in sight, in whatever scrolls around it. */
export function followCaret(view: EditorView) {
  view.requestMeasure({
    key: followCaret,
    read: () => {
      const caret = view.dom.querySelector(".cm-ai-caret");
      const box = caret === null ? null : scroller(caret);
      if (caret === null || box === null) return null;
      return {
        box,
        shift: followShift(caret.getBoundingClientRect(), box.getBoundingClientRect()),
      };
    },
    write: (found) => {
      if (found !== null && found.shift !== 0) found.box.scrollTop += found.shift;
    },
  });
}

export const chatPreview = StateField.define<ChatPreview | null>({
  create: () => null,
  update(value, tr) {
    for (const effect of tr.effects) {
      if (effect.is(setChatPreview)) return effect.value;
    }
    // Changed by anything else: the proposal no longer fits.
    return tr.docChanged ? null : value;
  },
  provide: (field) => [
    EditorView.decorations.compute([field], (state) => decorations(state, state.field(field))),
    // Before the window's own lock, whatever it says: no typing while a proposal is open.
    Prec.highest(
      EditorState.readOnly.computeN([field], (state) => (state.field(field) ? [true] : [])),
    ),
    EditorView.contentAttributes.compute([field], (state): Record<string, string> =>
      state.field(field) ? { "aria-readonly": "true" } : {},
    ),
  ],
});
