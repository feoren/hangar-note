// Callouts in the editor (ADR 0078): the lines of a box carry its color, the line `> [!TIP]` reads
// as a symbol and a word while nobody edits it (editorMarks.ts hides the marks), and Enter goes on
// in the box or ends it. Only decorations: the text stays the Markdown.

import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import {
  EditorSelection,
  Prec,
  type EditorState,
  type Extension,
  type Range,
  type TransactionSpec,
} from "@codemirror/state";
import {
  Decoration,
  EditorView,
  keymap,
  ViewPlugin,
  WidgetType,
  type DecorationSet,
  type ViewUpdate,
} from "@codemirror/view";

import { blockText } from "./blockInsert";
import { CALLOUT_ICONS } from "./calloutIcons";
import { calloutBlock, calloutEnter, calloutLine, type CalloutKind } from "./callouts";
import { createTranslator, detectLanguage } from "./i18n";
import { lineIcon } from "./lineIcon";

/** A callout's lines, by number, and its kind. */
export interface CalloutSpan {
  from: number;
  to: number;
  kind: CalloutKind;
}

/** The callouts of the top level that reach into `from` to `to`, as GitHub shows them. */
export function calloutsIn(state: EditorState, from: number, to: number): CalloutSpan[] {
  const found: CalloutSpan[] = [];
  syntaxTree(state).iterate({
    from,
    to,
    enter: (node) => {
      if (node.name === "Document") return true;
      if (node.name === "Blockquote") {
        const first = state.doc.lineAt(node.from);
        const kind = calloutLine(first.text);
        if (kind !== null) {
          found.push({ from: first.number, to: state.doc.lineAt(node.to).number, kind });
        }
      }
      return false;
    },
  });
  return found;
}

/** The symbol and the word in place of `> [!TIP]`. */
export class CalloutTitle extends WidgetType {
  constructor(readonly kind: CalloutKind) {
    super();
  }

  override eq(other: CalloutTitle): boolean {
    return other.kind === this.kind;
  }

  override toDOM(view: EditorView): HTMLElement {
    const doc = view.dom.ownerDocument;
    const t = createTranslator(detectLanguage(doc.documentElement.lang));
    const title = doc.createElement("span");
    title.className = "cm-callout-title";
    title.append(lineIcon(CALLOUT_ICONS[this.kind], 14), t(`callout.${this.kind}`));
    return title;
  }

  override ignoreEvent(): boolean {
    return false;
  }
}

const emphasis = Decoration.mark({ class: "cm-callout-em" });

export function calloutDecorations(
  view: Pick<EditorView, "state" | "visibleRanges">,
): DecorationSet {
  const { state } = view;
  const lines = new Map<number, Range<Decoration>>();
  // By place: a box reaching over two visible stretches is met twice.
  const slanted = new Map<number, Range<Decoration>>();
  for (const { from, to } of view.visibleRanges) {
    for (const box of calloutsIn(state, from, to)) {
      syntaxTree(state).iterate({
        from: Math.max(from, state.doc.line(box.from).from),
        to: Math.min(to, state.doc.line(box.to).to),
        enter: (node) => {
          if (node.name === "Emphasis") {
            slanted.set(node.from, emphasis.range(node.from, node.to));
          }
        },
      });
      // The lines in sight only: one box can be the whole of a long note.
      const last = Math.min(box.to, state.doc.lineAt(to).number);
      for (
        let number = Math.max(box.from, state.doc.lineAt(from).number);
        number <= last;
        number += 1
      ) {
        const start = state.doc.line(number).from;
        const classes = [
          "cm-callout",
          `cm-callout-${box.kind}`,
          ...(number === box.from ? ["cm-callout-first"] : []),
          ...(number === box.to ? ["cm-callout-last"] : []),
        ];
        lines.set(start, Decoration.line({ class: classes.join(" ") }).range(start));
      }
    }
  }
  return Decoration.set([...lines.values(), ...slanted.values()], true);
}

const plugin = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = calloutDecorations(view);
    }
    update(update: ViewUpdate) {
      if (
        update.docChanged ||
        update.viewportChanged ||
        syntaxTree(update.startState) !== syntaxTree(update.state)
      ) {
        this.decorations = calloutDecorations(update.view);
      }
    }
  },
  { decorations: (value) => value.decorations },
);

/** Enter inside a callout; `false` hands the key on. */
export function enterCallout(view: EditorView): boolean {
  const { state } = view;
  const { main } = state.selection;
  if (state.readOnly || !main.empty || state.selection.ranges.length > 1) return false;
  if (view.composing) return false;
  ensureSyntaxTree(state, main.head, 50);
  const line = state.doc.lineAt(main.head);
  const box = calloutsIn(state, line.from, line.to).find(
    (each) => line.number >= each.from && line.number <= each.to,
  );
  if (box === undefined) return false;
  const what = calloutEnter(line.text, main.head - line.from, line.number === box.to);
  if (what === null) return false;
  // Without the empty line between, what is typed next would still belong to the quote.
  const change: TransactionSpec =
    what === "leave"
      ? {
          changes: { from: line.from, to: line.to, insert: "\n" },
          selection: EditorSelection.cursor(line.from + 1),
        }
      : {
          changes: { from: main.head, insert: "\n> " },
          selection: EditorSelection.cursor(main.head + 3),
        };
  view.dispatch(change, { userEvent: "input", scrollIntoView: true });
  return true;
}

/**
 * A new callout in place of the lines from `from` to `to`, whose text goes into the box, with the
 * empty lines Markdown needs around it. `taken` is left out: the "/" word that asked for it. The
 * cursor ends in the box.
 */
export function calloutInsertion(
  state: EditorState,
  kind: CalloutKind,
  from: number,
  to: number,
  taken: { from: number; to: number } | null = null,
): TransactionSpec {
  const { doc } = state;
  const first = doc.lineAt(from);
  const last = doc.lineAt(to);
  const text =
    taken === null
      ? doc.sliceString(first.from, last.to)
      : doc.sliceString(first.from, taken.from) + doc.sliceString(taken.to, last.to);
  const block = calloutBlock(
    kind,
    text.split("\n").map((line) => line.trimEnd()),
  );
  const placed = blockText(
    {
      line: "",
      above: first.number > 1 ? doc.line(first.number - 1).text : null,
      below: last.number < doc.lines ? doc.line(last.number + 1).text : null,
    },
    block,
  );
  return {
    changes: { from: first.from, to: last.to, insert: placed.insert },
    selection: EditorSelection.cursor(first.from + placed.at + block.length),
  };
}

const tint = (kind: CalloutKind) => ({
  boxShadow: `inset 3px 0 0 var(--callout-${kind})`,
  backgroundColor: `color-mix(in srgb, var(--callout-${kind}) 9%, transparent)`,
  "& .cm-callout-title": { color: `var(--callout-${kind})` },
});

// No vertical margins: CodeMirror does not measure them (editorMargins.test.ts).
const theme = EditorView.theme({
  "& .cm-line.cm-callout": { paddingLeft: "12px", paddingRight: "8px" },
  "& .cm-line.cm-callout-first": { paddingTop: "4px", borderTopRightRadius: "6px" },
  "& .cm-line.cm-callout-last": { paddingBottom: "4px", borderBottomRightRadius: "6px" },
  "& .cm-line.cm-callout-note": tint("note"),
  "& .cm-line.cm-callout-tip": tint("tip"),
  "& .cm-line.cm-callout-important": tint("important"),
  "& .cm-line.cm-callout-warning": tint("warning"),
  "& .cm-line.cm-callout-caution": tint("caution"),
  // A quote is slanted; a box reads upright, and only what is meant as slanted stays so.
  "& .cm-line.cm-callout span": { fontStyle: "normal" },
  "& .cm-line.cm-callout .cm-callout-em, & .cm-line.cm-callout .cm-callout-em span": {
    fontStyle: "italic",
  },
  ".cm-callout-title": {
    display: "inline-flex",
    alignItems: "center",
    gap: "6px",
    fontWeight: "700",
    fontStyle: "normal",
    verticalAlign: "text-bottom",
  },
});

export function callouts(): Extension {
  // Before the Markdown language's own Enter, which would end the quote differently.
  return [plugin, theme, Prec.high(keymap.of([{ key: "Enter", run: enterCallout }]))];
}
