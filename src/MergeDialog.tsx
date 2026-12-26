// The small window before notes are merged (ADR 0075): their order, the new note's name and where
// it goes. A native <dialog>: Escape closes it, the focus stays inside and returns.

import { useEffect, useId, useRef, useState } from "react";

import type { Translate } from "./i18n";
import { CloseIcon } from "./icons";
import { endsComposition } from "./shortcuts";

interface Props {
  t: Translate;
  /** In the list's order, which is the order in the new note. */
  titles: readonly string[];
  place: string;
  onMerge: (title: string) => void;
  onClose: () => void;
}

export function MergeDialog({ t, titles, place, onMerge, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [title, setTitle] = useState(titles[0] ?? "");
  const headingId = useId();

  useEffect(() => {
    const element = dialog.current;
    if (element === null) return;
    const before = document.activeElement;
    if (typeof element.showModal === "function" && !element.open) element.showModal();
    element.querySelector("input")?.select();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);

  return (
    <dialog
      ref={dialog}
      className="keys-dialog merge-dialog"
      aria-labelledby={headingId}
      onClose={onClose}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onKeyDown={(event) => {
        // Escape that ends a composition belongs to the input method; the dialog stays.
        if (event.key === "Escape" && endsComposition(event.nativeEvent)) event.preventDefault();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <form
        className="keys-box merge-box"
        onSubmit={(event) => {
          event.preventDefault();
          onMerge(title);
        }}
      >
        <header className="keys-head">
          <h2 id={headingId}>{t("restructure.mergeTitle")}</h2>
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
        <ol className="merge-order" aria-label={t("restructure.order")}>
          {titles.map((each, index) => (
            <li key={index}>{each}</li>
          ))}
        </ol>
        <label className="merge-name">
          <span>{t("restructure.name")}</span>
          <input
            type="text"
            value={title}
            maxLength={80}
            onChange={(event) => {
              setTitle(event.target.value);
            }}
          />
        </label>
        <p className="field-hint">{t("restructure.hint", { place })}</p>
        <div className="merge-actions">
          <button type="button" className="secondary-button" onClick={onClose}>
            {t("notes.reloadCancel")}
          </button>
          <button type="submit" className="primary-button">
            {t("restructure.merge")}
          </button>
        </div>
      </form>
    </dialog>
  );
}
