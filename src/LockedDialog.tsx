// The questions of the locked notes (ADR 0053), one small modal dialog for all of them. "Cancel"
// has the focus, so that Enter never locks, deletes or gives anything up by accident.

import { useEffect, useId, useRef, useState, type ReactNode } from "react";

import { useT, type MessageKey } from "./i18n";
import type { LockedAsk } from "./lockedArea";
import { SECRET_FIELD } from "./secretField";
import { endsComposition } from "./shortcuts";

interface Question {
  title: string;
  body: ReactNode;
  yes: MessageKey;
  /** Instead of "Cancel". */
  no?: MessageKey;
}

interface Props {
  ask: LockedAsk;
  /** `answer`: the title typed for a text without a record, else empty. */
  onYes: (answer: string) => void;
  onClose: () => void;
}

export function LockedDialog({ ask, onYes, onClose }: Props) {
  const t = useT();
  const ids = useId();
  const dialog = useRef<HTMLDialogElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const [title, setTitle] = useState("");
  const typed = ask.is === "bringBack";

  useEffect(() => {
    const element = dialog.current;
    if (element === null) return;
    const before = document.activeElement;
    if (typeof element.showModal === "function" && !element.open) element.showModal();
    (field.current ?? cancel.current)?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);

  const question = ((): Question => {
    switch (ask.is) {
      case "lock":
        return {
          title: t("locked.lockAsk", { title: ask.target.title }),
          yes: "locked.lock",
          body: (
            <>
              <p>{t("locked.lockGone")}</p>
              {ask.target.reminders && <p>{t("locked.lockReminders")}</p>}
              <p>{t("locked.lockDeleted")}</p>
              <p>{t("locked.lockElsewhere")}</p>
              <p>
                <strong>{t("locked.lockStaysHead")}</strong> {t("locked.lockStays")}
              </p>
              <p>{t("locked.lockPasswords")}</p>
            </>
          ),
        };
      case "removeLock":
        return {
          title: t("locked.removeAsk", { title: ask.title }),
          yes: "locked.removeLock",
          body: <p>{t("locked.removeText")}</p>,
        };
      case "purge":
        return {
          title: t("locked.purgeAsk", { title: ask.title }),
          yes: "locked.purge",
          body: <p>{t("locked.purgeText")}</p>,
        };
      case "giveUp":
        return {
          title: t("locked.giveUpAsk"),
          yes: "locked.giveUp",
          body: (
            <>
              <p>{t("locked.giveUpText")}</p>
              {ask.left !== null && <p>{t(`locked.${ask.left}`)}</p>}
            </>
          ),
        };
      case "allowWriting":
        return {
          title: t("locked.allowWritingAsk"),
          yes: "locked.allowWriting",
          body: <p>{t("locked.allowWritingText")}</p>,
        };
      case "removeHello":
        return {
          title: t("locked.helloRemoveAsk"),
          yes: "locked.helloRemoveYes",
          body: <p>{t("locked.helloRemoveText")}</p>,
        };
      case "startOver":
        return {
          title: t("locked.startOverAsk"),
          yes: "locked.startOver",
          body: (
            <>
              <p>{t("locked.startOverText")}</p>
              <p>{t("locked.startOverNew")}</p>
            </>
          ),
        };
      case "folderMissing":
        return {
          title: t("locked.startOverAsk"),
          yes: "locked.startOverAnyway",
          no: "locked.lookAgain",
          body: <p>{t("locked.folderMissing")}</p>,
        };
      case "bringBack":
        return {
          title: t("locked.bringBackAsk"),
          yes: "locked.bringBack",
          body: (
            <>
              <label className="shared-dialog-label" htmlFor={`${ids}-title`}>
                {t("locked.bringBackTitle")}
              </label>
              <input
                ref={field}
                id={`${ids}-title`}
                className="locked-input"
                type="text"
                maxLength={200}
                {...SECRET_FIELD}
                value={title}
                onChange={(event) => {
                  setTitle(event.currentTarget.value);
                }}
              />
            </>
          ),
        };
    }
  })();

  return (
    <dialog
      ref={dialog}
      className="shared-dialog locked-dialog"
      aria-labelledby={`${ids}-head`}
      aria-describedby={typed ? undefined : `${ids}-text`}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onKeyDown={(event) => {
        if (endsComposition(event.nativeEvent)) {
          if (event.key === "Escape") event.preventDefault();
          return;
        }
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        onClose();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <form
        className="locked-dialog-box"
        onSubmit={(event) => {
          event.preventDefault();
          if (!typed || title.trim() !== "") onYes(title.trim());
        }}
      >
        <h2 id={`${ids}-head`}>{question.title}</h2>
        <div id={`${ids}-text`} className="locked-dialog-text">
          {question.body}
        </div>
        <div className="shared-dialog-actions">
          <button ref={cancel} type="button" className="secondary-button" onClick={onClose}>
            {t(question.no ?? "sharedNotes.cancel")}
          </button>
          <button type="submit" className="primary-button" disabled={typed && title.trim() === ""}>
            {t(question.yes)}
          </button>
        </div>
      </form>
    </dialog>
  );
}
