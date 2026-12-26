// Text snippets in the editor (ADR 0072): after `;` at the start of a word the matching ones are
// offered in the same list as the "/" menu. Enter or Tab writes one, Escape leaves what was typed;
// nothing is ever written without that. A choice is one step of undo.
//
// The list is asked for anew at the first letter of each key, so a change in the settings shows at once
// in every window.

import { type Completion, type CompletionSource } from "@codemirror/autocomplete";
import { isolateHistory } from "@codemirror/commands";
import { ensureSyntaxTree, language } from "@codemirror/language";
import { EditorSelection } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";

import { listSnippets, type Snippet } from "./api";
import { inCode } from "./editorMarks";
import { plainPlace } from "./editorSlash";
import { typedLink } from "./links";
import { expandSnippet, matchSnippets, snippetTrigger } from "./snippets";

/** The longest first line shown beside a key. */
const DETAIL_CHARS = 60;

function detailOf(snippet: Snippet): string {
  const line = snippet.text.split("\n").find((each) => each.trim() !== "") ?? "";
  const chars = Array.from(line.trim());
  return chars.length > DETAIL_CHARS ? `${chars.slice(0, DETAIL_CHARS).join("")}…` : line.trim();
}

/** Writes `snippet` over the typed `;key`, `from` to `to`. */
function insert(view: EditorView, snippet: Snippet, from: number, to: number): void {
  const { text, cursor } = expandSnippet(snippet.text, new Date());
  view.dispatch({
    changes: { from, to, insert: text },
    selection: EditorSelection.cursor(from + cursor),
    // A table's cell keeps it on one line (editorTables.ts).
    userEvent: "input.complete.snippet",
    annotations: isolateHistory.of("full"),
    scrollIntoView: true,
  });
}

export function snippetSource(): CompletionSource {
  let asked: Promise<readonly Snippet[]> | null = null;
  const load = () => {
    asked = listSnippets().then(
      (answer) => answer.snippets,
      () => [],
    );
    return asked;
  };
  /** Where the `;` stood the last time. */
  let askedAt: number | null = null;
  return (context) => {
    const { state, pos } = context;
    // Without the Markdown language (editorPlain.ts) code cannot be told from text.
    if (state.readOnly || context.view?.composing === true || state.facet(language) === null) {
      return null;
    }
    const line = state.doc.lineAt(pos);
    const before = state.sliceDoc(line.from, pos);
    const found = snippetTrigger(before);
    if (found === null) {
      // The next key may arrive as several letters at once: it reads anew all the same.
      askedAt = null;
      return null;
    }
    if (typedLink(before) !== null) return null;
    const at = line.from + found.at;
    if (ensureSyntaxTree(state, pos, 50) === null || inCode(state, at) || plainPlace(state, at)) {
      return null;
    }
    // Read anew for each key typed, so a change in the settings shows at once.
    const fresh = asked === null || at !== askedAt || found.query.length === 1;
    askedAt = at;
    const known = fresh ? load() : (asked ?? load());
    return known.then((snippets) => {
      const options = matchSnippets(snippets, found.query).map((snippet): Completion => ({
        label: `;${snippet.key}`,
        detail: detailOf(snippet),
        type: "snippet-text",
        // `to` moves with the typing and with changes from outside; the key in front of it too.
        apply: (view: EditorView, _completion: unknown, from: number, to: number) => {
          if (view.state.sliceDoc(from - 1, from) === ";") insert(view, snippet, from - 1, to);
        },
      }));
      return options.length === 0 ? null : { from: at + 1, to: pos, filter: false, options };
    });
  };
}
