// The quiet dotted line under words that name another note (ADR 0076), and the small box that
// makes a link of one. Nothing opens by itself: the box comes under the resting pointer or with
// Alt+Shift+Enter; Alt+Enter links at once. The line being typed shows nothing.

import { syntaxTree } from "@codemirror/language";
import { Prec, StateEffect, StateField, type EditorState, type Extension } from "@codemirror/state";
import {
  Decoration,
  EditorView,
  hoverTooltip,
  showTooltip,
  ViewPlugin,
  type DecorationSet,
  type Tooltip,
  type ViewUpdate,
} from "@codemirror/view";

import { linkHints, type LinkHint, type LinkIndex } from "./linkSuggest";
import { matchFollowLinkShortcut, matchPreviewLinkShortcut } from "./shortcuts";

export interface LinkSuggestions {
  index: LinkIndex;
  /** The open note's title, which is never suggested. */
  own: () => string;
  /** The words of the box: the button that links, and the one that stops suggesting. */
  words: { link: (title: string) => string; ignore: string; hint: string };
  ignore: (title: string) => void;
}

export const setSuggestions = StateEffect.define<LinkSuggestions | null>();

const suggestions = StateField.define<LinkSuggestions | null>({
  create: () => null,
  update: (value, tr) =>
    tr.effects.reduce((now, effect) => (effect.is(setSuggestions) ? effect.value : now), value),
});

/** The start of the line the person is typing on, `null` once the cursor left it. */
const typedLine = StateField.define<number | null>({
  create: () => null,
  update(value, tr) {
    if (tr.docChanged && tr.isUserEvent("input.link")) return null;
    if (tr.docChanged && (tr.isUserEvent("input") || tr.isUserEvent("delete"))) {
      return tr.state.doc.lineAt(tr.state.selection.main.head).from;
    }
    if (value === null) return null;
    const at = tr.changes.mapPos(value);
    return tr.selection !== undefined &&
      tr.state.doc.lineAt(tr.state.selection.main.head).from !== at
      ? null
      : at;
  },
});

const LEFT_OUT = /Code|Heading|^Link$|^Image$|URL|Autolink|HTML|Comment/;

/** The suggestions of the line that holds `pos`, with places in the document. */
function hintsAt(state: EditorState, pos: number): LinkHint[] {
  const config = state.field(suggestions, false);
  if (config == null || state.readOnly) return [];
  const line = state.doc.lineAt(pos);
  if (state.field(typedLine) === line.from) return [];
  const excluded: { from: number; to: number }[] = [];
  syntaxTree(state).iterate({
    from: line.from,
    to: line.to,
    enter: (node) => {
      if (!LEFT_OUT.test(node.name)) return true;
      excluded.push({ from: node.from - line.from, to: node.to - line.from });
      return false;
    },
  });
  return linkHints(line.text, config.index, config.own(), excluded).map((hint) => ({
    ...hint,
    from: hint.from + line.from,
    to: hint.to + line.from,
  }));
}

const hintAt = (state: EditorState, pos: number) =>
  hintsAt(state, pos).find((hint) => pos >= hint.from && pos <= hint.to) ?? null;

const underline = Decoration.mark({ class: "cm-link-hint" });

/** Only the lines in sight are looked through, so a long note costs no more than a short one. */
const plugin = ViewPlugin.fromClass(
  class {
    marks: DecorationSet;
    constructor(view: EditorView) {
      this.marks = this.build(view);
    }
    update(update: ViewUpdate) {
      const { startState: before, state } = update;
      if (
        update.docChanged ||
        update.viewportChanged ||
        before.field(suggestions) !== state.field(suggestions) ||
        before.field(typedLine) !== state.field(typedLine) ||
        before.readOnly !== state.readOnly ||
        syntaxTree(before) !== syntaxTree(state)
      ) {
        this.marks = this.build(update.view);
      }
    }
    build(view: EditorView): DecorationSet {
      const found = [];
      let done = -1;
      for (const { from, to } of view.visibleRanges) {
        for (let pos = from; pos <= to;) {
          const line = view.state.doc.lineAt(pos);
          if (line.from > done) {
            for (const hint of hintsAt(view.state, line.from)) {
              found.push(underline.range(hint.from, hint.to));
            }
            done = line.from;
          }
          pos = line.to + 1;
        }
      }
      return Decoration.set(found);
    }
  },
  { decorations: (value) => value.marks },
);

/** Puts the brackets around the words, if they are still there. */
function link(view: EditorView, hint: LinkHint): void {
  if (view.state.readOnly || view.state.sliceDoc(hint.from, hint.to) !== hint.title) return;
  view.dispatch({
    changes: [
      { from: hint.from, insert: "[[" },
      { from: hint.to, insert: "]]" },
    ],
    userEvent: "input.link",
  });
}

const openBox = StateEffect.define<Tooltip | null>();

function box(hint: LinkHint): Tooltip {
  return {
    pos: hint.from,
    end: hint.to,
    above: true,
    create: (view) => {
      const config = view.state.field(suggestions);
      const dom = view.dom.ownerDocument.createElement("div");
      dom.className = "cm-link-box";
      const button = (text: string, run: () => void) => {
        const made = dom.appendChild(view.dom.ownerDocument.createElement("button"));
        made.type = "button";
        made.textContent = text;
        made.addEventListener("click", () => {
          view.dispatch({ effects: openBox.of(null) });
          run();
          view.focus();
        });
        return made;
      };
      if (config !== null) {
        button(config.words.link(hint.title), () => {
          link(view, hint);
        }).title = config.words.hint;
        button(config.words.ignore, () => {
          config.ignore(hint.title);
        });
      }
      dom.addEventListener("keydown", (event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        view.dispatch({ effects: openBox.of(null) });
        view.focus();
      });
      return { dom };
    },
  };
}

/** The box asked for by key; any change or move of the cursor closes it. */
const keyboardBox = StateField.define<Tooltip | null>({
  create: () => null,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(openBox)) return effect.value;
    return tr.docChanged || tr.selection !== undefined ? null : value;
  },
  provide: (field) => showTooltip.from(field),
});

const keys = EditorView.domEventHandlers({
  keydown: (event, view) => {
    const preview = matchPreviewLinkShortcut(event);
    if (!preview && !matchFollowLinkShortcut(event)) return false;
    const hint = hintAt(view.state, view.state.selection.main.head);
    if (hint === null) return false;
    event.preventDefault();
    if (!preview) {
      link(view, hint);
    } else {
      view.dispatch({ effects: openBox.of(box(hint)) });
      view.requestMeasure({
        read: () => view.dom.querySelector<HTMLButtonElement>(".cm-link-box button"),
        write: (button) => button?.focus(),
      });
    }
    return true;
  },
});

const theme = EditorView.baseTheme({
  ".cm-link-hint": {
    textDecoration: "underline dotted",
    textDecorationColor: "var(--note-muted, var(--muted))",
    textDecorationThickness: "1px",
    textUnderlineOffset: "3px",
  },
});

/** `config` is what a new state starts with, as after another note was loaded. */
export function linkSuggestionMarks(config: LinkSuggestions | null = null): Extension {
  return [
    suggestions.init(() => config),
    typedLine,
    plugin,
    keyboardBox,
    hoverTooltip((view, pos) => {
      const hint = hintAt(view.state, pos);
      return hint === null ? null : box(hint);
    }),
    Prec.high(keys),
    theme,
  ];
}

/** What is underlined on the line holding `pos`; for the tests. */
export const suggestedAt = hintsAt;
