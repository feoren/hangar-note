// The result of a calculation, shown pale behind its `=` (ADR 0047). Only a drawing: the file
// changes when the person takes the result with Tab, the cursor right behind the `=`, or a click.
// Only the lines in view are read.

import { syntaxTree } from "@codemirror/language";
import { EditorSelection, type EditorState, type Extension, type Range } from "@codemirror/state";
import {
  Decoration,
  EditorView,
  ViewPlugin,
  WidgetType,
  type DecorationSet,
  type ViewUpdate,
} from "@codemirror/view";

import { lineCalculation, type Decimal } from "./calc";
import { inCode } from "./editorMarks";
import { detectLanguage, type Translate } from "./i18n";

/** The editor's words and number format for calculations. */
export interface EditorCalc {
  /** The result's tooltip and accessible name, which also says how to take it. */
  hint: (result: string) => string;
  /** The decimal sign of the UI language. */
  decimal: () => Decimal;
}

/** Asked for every line in view, so each language's sign is found once. */
const decimalSigns = new Map<string, Decimal>();

function decimalSign(language: string): Decimal {
  let sign = decimalSigns.get(language);
  if (sign === undefined) {
    sign = new Intl.NumberFormat(language).format(1.5).includes(",") ? "," : ".";
    decimalSigns.set(language, sign);
  }
  return sign;
}

/** In the UI language (the page's `lang`, set from the settings). */
export function editorCalc(t: Translate): EditorCalc {
  return {
    hint: (result) => t("calc.hint", { result }),
    decimal: () => decimalSign(detectLanguage(document.documentElement.lang)),
  };
}

/** How long typing rests before a result behind the cursor is read out. */
const ANNOUNCE_AFTER_MS = 800;

const LINK_NODES = new Set(["Link", "Image", "URL", "Autolink"]);

function inLink(state: EditorState, pos: number): boolean {
  for (let node = syntaxTree(state).resolveInner(pos, -1); node.parent; node = node.parent) {
    if (LINK_NODES.has(node.name)) return true;
  }
  return false;
}

interface Found {
  /** Where the line ends, and the result is drawn. */
  at: number;
  /** Right behind the `=`. */
  after: number;
  result: string;
}

/** The calculation of the line at `pos`, `null` without one. */
function calculationAt(state: EditorState, pos: number, calc: EditorCalc): Found | null {
  const line = state.doc.lineAt(pos);
  const found = lineCalculation(line.text, calc.decimal());
  if (found === null) return null;
  const equals = line.from + found.equals;
  if (inCode(state, equals) || inLink(state, equals)) return null;
  return { at: line.to, after: equals + 1, result: found.result };
}

/** Writes the result behind the `=`; one step of the undo history. */
function take(view: EditorView, found: Found): void {
  const gap = /\s$/.test(view.state.sliceDoc(found.at - 1, found.at)) ? "" : " ";
  const insert = `${gap}${found.result}`;
  view.dispatch({
    changes: { from: found.at, insert },
    selection: EditorSelection.cursor(found.at + insert.length),
    userEvent: "input.complete",
    scrollIntoView: true,
  });
}

/** The calculation whose `=` the cursor stands behind, with nothing selected. */
function atCursor(state: EditorState, calc: EditorCalc): Found | null {
  const { main, ranges } = state.selection;
  if (state.readOnly || ranges.length > 1 || !main.empty) return null;
  const found = calculationAt(state, main.head, calc);
  return found !== null && main.head >= found.after ? found : null;
}

/** Tab takes the result; `false` anywhere else, so Tab does what it did before. */
export function takeCalculation(calc: EditorCalc) {
  return (view: EditorView): boolean => {
    const found = atCursor(view.state, calc);
    if (found === null) return false;
    take(view, found);
    return true;
  };
}

class ResultWidget extends WidgetType {
  constructor(
    readonly result: string,
    readonly calc: EditorCalc,
  ) {
    super();
  }

  override eq(other: ResultWidget): boolean {
    return other.result === this.result && other.calc === this.calc;
  }

  override toDOM(view: EditorView): HTMLElement {
    const span = document.createElement("span");
    span.className = "cm-calc";
    span.contentEditable = "false";
    span.textContent = ` ${this.result}`;
    const hint = this.calc.hint(this.result);
    span.title = hint;
    span.setAttribute("role", "button");
    span.setAttribute("aria-label", hint);
    span.addEventListener("mousedown", (event) => {
      event.preventDefault();
    });
    span.addEventListener("click", (event) => {
      event.preventDefault();
      // Read again: the drawing may be older than the text.
      const found = calculationAt(view.state, view.posAtDOM(span), this.calc);
      if (found === null || view.state.readOnly) return;
      take(view, found);
      view.focus();
    });
    return span;
  }

  override ignoreEvent(): boolean {
    return true;
  }
}

function results(view: EditorView, calc: EditorCalc): DecorationSet {
  const ranges: Range<Decoration>[] = [];
  const { state } = view;
  if (state.readOnly) return Decoration.none;
  let seen = -1;
  for (const { from, to } of view.visibleRanges) {
    for (let pos = from; pos <= to;) {
      const line = state.doc.lineAt(pos);
      pos = line.to + 1;
      if (line.from <= seen) continue;
      seen = line.from;
      const found = calculationAt(state, line.from, calc);
      if (found === null) continue;
      const widget = new ResultWidget(found.result, calc);
      ranges.push(Decoration.widget({ widget, side: 1 }).range(found.at));
    }
  }
  return Decoration.set(ranges);
}

const theme = EditorView.theme({
  ".cm-calc": {
    color: "var(--note-muted)",
    cursor: "pointer",
    userSelect: "none",
    whiteSpace: "pre",
  },
  ".cm-calc:hover": { color: "var(--note-text)", textDecoration: "underline dotted" },
});

export function calculations(calc: EditorCalc): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      timer: ReturnType<typeof setTimeout> | null = null;

      constructor(view: EditorView) {
        this.decorations = results(view, calc);
      }

      update(update: ViewUpdate) {
        if (
          update.docChanged ||
          update.viewportChanged ||
          update.startState.readOnly !== update.state.readOnly ||
          syntaxTree(update.startState) !== syntaxTree(update.state)
        ) {
          this.decorations = results(update.view, calc);
        }
        if (update.docChanged || update.selectionSet) this.announce(update.view);
      }

      /** Screen readers hear a result once typing rests behind it. */
      announce(view: EditorView) {
        this.destroy();
        if (!view.hasFocus || atCursor(view.state, calc) === null) return;
        this.timer = setTimeout(() => {
          this.timer = null;
          const found = atCursor(view.state, calc);
          if (found !== null) {
            view.dispatch({ effects: EditorView.announce.of(calc.hint(found.result)) });
          }
        }, ANNOUNCE_AFTER_MS);
      }

      destroy() {
        if (this.timer !== null) clearTimeout(this.timer);
        this.timer = null;
      }
    },
    { decorations: (value) => value.decorations },
  );
  return [plugin, theme];
}
