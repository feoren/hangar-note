// The Markdown language of the editor, taken away while a note holds a paragraph its parser
// cannot take (heavyParagraph.ts): the note then shows as plain text below a short word about it.

import { Compartment, EditorState, type Extension, type Text } from "@codemirror/state";
import { EditorView, showPanel, type Panel } from "@codemirror/view";

import { heavyParagraph } from "./heavyParagraph";
import { createTranslator, detectLanguage } from "./i18n";

/** How far below the limits a plain note has to be to get its formatting back. */
const BACK = 0.8;

// Calm, in the note's own tones; `&.cm-editor` outweighs CodeMirror's panel colors.
const theme = EditorView.theme({
  "&.cm-editor .cm-panels": { backgroundColor: "transparent", color: "var(--note-muted)" },
  "&.cm-editor .cm-panels-top": { borderBottom: "none" },
  // Opaque: on a page that scrolls as a whole, the text passes below it.
  ".cm-plain-notice": {
    padding: "6px 14px 0",
    backgroundColor: "var(--note-bg)",
    fontSize: "0.85em",
    lineHeight: "1.4",
  },
  // A search needs the room; the notice is back once it closes.
  ".cm-panels:has(.cm-find) .cm-plain-notice": { display: "none" },
});

function notice(): Panel {
  const dom = document.createElement("div");
  dom.className = "cm-plain-notice";
  dom.setAttribute("role", "status");
  // The window's language, read as `editorDue` does: no window has to hand the text over.
  const t = createTranslator(detectLanguage(document.documentElement.lang));
  dom.textContent = t("editor.plainText");
  return { dom, top: true };
}

/**
 * `markdown` as long as `doc` allows it, so the parser never sees a text it could not finish,
 * whether typed, pasted, loaded, undone or kept from a proposal. The language goes within the
 * change that brings such a text. It comes back in a change of its own: CodeMirror builds a new
 * field against the document before the transaction, which would still be the heavy one.
 */
export function markdownWhileLight(doc: Text, markdown: () => Extension): Extension {
  const slot = new Compartment();
  const plain = showPanel.of(notice);
  const isPlain = (state: EditorState) => slot.get(state) === plain;
  return [
    theme,
    slot.of(heavyParagraph(doc.iterLines()) ? plain : markdown()),
    // An extender, not a filter: undo and redo skip filters.
    EditorState.transactionExtender.of((tr) =>
      tr.docChanged && !isPlain(tr.startState) && heavyParagraph(tr.newDoc.iterLines())
        ? { effects: slot.reconfigure(plain) }
        : null,
    ),
    EditorView.updateListener.of(({ view, docChanged }) => {
      // `view.state`, not the update's: another listener may have changed the text since.
      if (!docChanged || !isPlain(view.state)) return;
      if (heavyParagraph(view.state.doc.iterLines(), BACK)) return;
      view.dispatch({ effects: slot.reconfigure(markdown()) });
    }),
  ];
}
