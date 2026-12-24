// What the editor of a locked note does differently (ADR 0053): nothing the WebView or Windows
// would keep of its text. No spell check, no suggestions; copying and cutting go through the
// backend, which keeps the text out of the clipboard history and takes it back; no text is dragged
// out of the window.

import { Prec, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";

export interface EditorSecret {
  /** Puts the text on the clipboard through the backend; `false` when it was refused. */
  copy: (text: string) => Promise<boolean>;
}

/** On the editor's content: nothing learns, checks or completes what is typed. */
export const SECRET_ATTRIBUTES: Readonly<Record<string, string>> = {
  spellcheck: "false",
  autocomplete: "off",
  autocorrect: "off",
  autocapitalize: "off",
  writingsuggestions: "false",
  translate: "no",
};

export function secretText(secret: EditorSecret): Extension {
  const take = (event: Event, view: EditorView, cut: boolean): boolean => {
    event.preventDefault();
    const { doc, selection } = view.state;
    const text = selection.ranges
      .filter((range) => !range.empty)
      .map((range) => doc.sliceString(range.from, range.to))
      .join("\n");
    if (text === "") return true;
    void secret.copy(text).then((copied) => {
      // Cut only what is on the clipboard now, and only while the selection is still that text.
      if (!cut || !copied || view.state.readOnly) return;
      if (!view.state.doc.eq(doc) || !view.state.selection.eq(selection)) return;
      view.dispatch(view.state.replaceSelection(""), { userEvent: "delete.cut" });
    });
    return true;
  };
  return Prec.highest(
    EditorView.domEventHandlers({
      copy: (event, view) => take(event, view, false),
      cut: (event, view) => take(event, view, true),
      dragstart: (event) => {
        event.preventDefault();
        return true;
      },
    }),
  );
}
