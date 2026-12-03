// "Third-party licenses" from the app menu's Help (ADR 0026): THIRD_PARTY_NOTICES.md, which the
// installer puts beside the program, rendered in a modal dialog like the keyboard shortcuts (the
// native <dialog>: Escape closes it, the focus stays inside and goes back where it was). This
// module is its own chunk, loaded when the dialog first opens; the text and the Markdown renderer
// load only then as well (licenses.ts).

import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { getThirdPartyNotices } from "./api";
import { CloseIcon } from "./icons";
import { followReference, linkAnchors, loadLicenses, type LicensesView } from "./licenses";
import type { NotesModel } from "./useNotesArea";

const markdownRenderer = () =>
  import("./markdownPreview").then(
    ({ renderMarkdown }) =>
      (text: string) =>
        renderMarkdown(text, true),
  );

export function LicensesDialog({ m, onClose }: { m: NotesModel; onClose: () => void }) {
  const { t } = m;
  const dialog = useRef<HTMLDialogElement>(null);
  const [view, setView] = useState<LicensesView>({ state: "loading" });
  const text = useRef<HTMLDivElement>(null);

  // Before the first paint of the text, so the references never show as plain text first.
  useLayoutEffect(() => {
    if (view.state === "shown" && text.current !== null) linkAnchors(text.current);
  }, [view]);

  useEffect(() => {
    let live = true;
    void loadLicenses(getThirdPartyNotices, markdownRenderer).then((next) => {
      if (live) setView(next);
    });
    return () => {
      live = false;
    };
  }, []);

  useEffect(() => {
    const element = dialog.current;
    if (element === null) return;
    // Where the focus was when it opened (the app menu's button, or in a narrow window the button
    // that brings the sidebar back).
    const before = document.activeElement;
    if (typeof element.showModal === "function" && !element.open) element.showModal();
    return () => {
      const back =
        before instanceof HTMLElement && before.isConnected && before !== document.body
          ? before
          : document.querySelector<HTMLElement>(".menu-button, [data-focus-id='nav']");
      back?.focus();
    };
  }, []);

  return (
    <dialog
      ref={dialog}
      className="licenses-dialog"
      aria-labelledby="licenses-title"
      aria-busy={view.state === "loading"}
      onClose={onClose}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => {
        // A click on the backdrop (outside the box) closes it.
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className="licenses-box">
        <header className="keys-head licenses-head">
          <h2 id="licenses-title">{t("menu.licenses")}</h2>
          <button
            type="button"
            className="icon-button"
            aria-label={t("notes.closeSheet")}
            title={t("notes.closeSheet")}
            onClick={onClose}
          >
            <CloseIcon />
          </button>
        </header>
        {view.state === "loading" && <p className="licenses-note">{t("note.loading")}</p>}
        {view.state === "failed" && (
          <p className="licenses-note" role="alert">
            {t("licenses.unreadable")}
          </p>
        )}
        {view.state === "shown" && (
          <div
            ref={text}
            className="licenses-text"
            role="region"
            tabIndex={0}
            aria-label={t("menu.licenses")}
            onClick={(event) => {
              followReference(
                event.currentTarget,
                event.target,
                window.matchMedia("(prefers-reduced-motion: reduce)").matches,
              );
            }}
            // Safe whatever the file holds: markdownPreview.ts renders with html: false, so any
            // HTML in it shows as text, and without links or images; read only, so no task
            // checkbox works.
            // linkAnchors then turns the references to its own headings into buttons with the
            // reference's text as a text node, never parsing a string.
            dangerouslySetInnerHTML={{ __html: view.html }}
          />
        )}
      </div>
    </dialog>
  );
}
