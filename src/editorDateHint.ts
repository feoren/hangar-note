// The hint for a day written in words (ADR 0067, dateWords.ts): while a line is being typed and
// the cursor stands at its end, a quiet note behind it says what Tab would make of it. Nothing
// changes without Tab; Escape hides the hint for that line.
//
// Only a line typed in shows it: a line merely visited keeps Tab for what it did before
// (indenting a list item). Tables, the "/" menu and calculations come first on Tab.

import { completionStatus } from "@codemirror/autocomplete";
import { isolateHistory } from "@codemirror/commands";
import {
  EditorSelection,
  StateEffect,
  StateField,
  type EditorState,
  type Extension,
} from "@codemirror/state";
import {
  Decoration,
  EditorView,
  ViewPlugin,
  WidgetType,
  type DecorationSet,
  type ViewUpdate,
} from "@codemirror/view";

import { phraseTask, type PhraseTask } from "./dateWords";
import { editorDue } from "./dueDates";
import { inCode } from "./editorMarks";
import { detectLanguage, type Translate } from "./i18n";

export interface DateHintWords {
  /** "Tab: task on Sat, 26 Dec at 14:00". */
  label: (date: string, time: string | null) => string;
  /** The hint's tooltip and what a screen reader hears after it: how to hide it. */
  hide: string;
}

/** The hint's words in the UI language. */
export function dateHintWords(t: Translate): DateHintWords {
  const due = editorDue(t);
  return {
    label: (date, time) => t("dateHint.task", { date: due.format(date, time) }),
    hide: t("dateHint.hide"),
  };
}

interface Typed {
  /** The start of the line typed in last, while the cursor stays on it. */
  line: number | null;
  /** Lines whose hint the person hid. */
  hidden: readonly number[];
}

const dismiss = StateEffect.define<number>();

const typed = StateField.define<Typed>({
  create: () => ({ line: null, hidden: [] }),
  update(value, tr) {
    let { line, hidden } = value;
    if (tr.docChanged) {
      hidden = hidden.map((at) => tr.changes.mapPos(at));
      line = line === null ? null : tr.changes.mapPos(line);
    }
    const head = tr.state.doc.lineAt(tr.state.selection.main.head).from;
    if (tr.docChanged && (tr.isUserEvent("input.type") || tr.isUserEvent("delete"))) line = head;
    else if (tr.docChanged && !tr.isUserEvent("input.type")) line = null;
    else if (line !== head) line = null;
    for (const effect of tr.effects) {
      if (effect.is(dismiss)) hidden = [...hidden, effect.value];
    }
    return line === value.line && hidden === value.hidden ? value : { line, hidden };
  },
});

/** What Tab would make of the cursor's line, `null` while no hint may show. */
function offer(state: EditorState, now: Date): (PhraseTask & { from: number; to: number }) | null {
  const { line: at, hidden } = state.field(typed);
  const { main } = state.selection;
  if (at === null || state.readOnly || !main.empty || hidden.includes(at)) return null;
  // The suggestions have the keys while they are open.
  if (completionStatus(state) === "active") return null;
  const line = state.doc.lineAt(main.head);
  if (line.from !== at || main.head < line.from + line.text.trimEnd().length) return null;
  if (inCode(state, line.from + line.text.search(/\S|$/))) return null;
  const language = detectLanguage(document.documentElement.lang);
  const found = phraseTask(line.text, language, now);
  return found === null ? null : { ...found, from: line.from, to: line.to };
}

/** Tab: the line becomes the task, as one step of undo. */
export function takeDateHint(view: EditorView): boolean {
  if (view.composing || view.state.field(typed, false) === undefined) return false;
  const found = offer(view.state, new Date());
  if (found === null) return false;
  view.dispatch({
    changes: { from: found.from, to: found.to, insert: found.line },
    selection: EditorSelection.cursor(found.from + found.line.length),
    userEvent: "input.complete",
    annotations: isolateHistory.of("full"),
    scrollIntoView: true,
  });
  return true;
}

/** Escape: the hint of this line goes and stays gone; `false` when there was none. */
export function hideDateHint(view: EditorView): boolean {
  if (view.state.field(typed, false) === undefined) return false;
  const found = offer(view.state, new Date());
  if (found === null) return false;
  view.dispatch({ effects: dismiss.of(found.from) });
  return true;
}

class HintWidget extends WidgetType {
  constructor(
    readonly words: string,
    readonly title: string,
  ) {
    super();
  }

  override eq(other: HintWidget): boolean {
    return other.words === this.words;
  }

  toDOM(view: EditorView): HTMLElement {
    const hint = view.dom.ownerDocument.createElement("span");
    hint.className = "cm-date-hint";
    hint.textContent = this.words;
    hint.title = this.title;
    // Said by the status line below instead: inside the text it would read as part of the note.
    hint.setAttribute("aria-hidden", "true");
    return hint;
  }
}

const theme = EditorView.theme({
  ".cm-date-hint": {
    marginInlineStart: "0.6em",
    padding: "0 6px",
    borderRadius: "4px",
    fontSize: "0.85em",
    // A narrow sticky note moves it below the line, whole; it never makes the text scroll sideways.
    display: "inline-block",
    maxWidth: "100%",
    whiteSpace: "normal",
    overflowWrap: "anywhere",
    color: "var(--note-muted)",
    backgroundColor: "color-mix(in srgb, var(--note-muted) 12%, transparent)",
    userSelect: "none",
    pointerEvents: "none",
  },
});

export function dateHint(words: DateHintWords): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet = Decoration.none;
      said: HTMLElement;
      constructor(view: EditorView) {
        this.said = view.dom.ownerDocument.createElement("div");
        this.said.className = "sr-only";
        this.said.setAttribute("role", "status");
        view.dom.append(this.said);
        this.draw(view);
      }
      update(update: ViewUpdate) {
        this.draw(update.view);
      }
      draw(view: EditorView) {
        const found = view.composing ? null : offer(view.state, new Date());
        const label = found === null ? "" : words.label(found.date, found.time);
        this.decorations =
          found === null
            ? Decoration.none
            : Decoration.set(
                Decoration.widget({ widget: new HintWidget(label, words.hide), side: 1 }).range(
                  found.to,
                ),
              );
        const said = label === "" ? "" : `${label}. ${words.hide}`;
        if (this.said.textContent !== said) this.said.textContent = said;
      }
      destroy() {
        this.said.remove();
      }
    },
    { decorations: (value) => value.decorations },
  );
  return [typed, plugin, theme];
}
