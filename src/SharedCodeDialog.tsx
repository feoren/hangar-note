// The dialogs of the notes recovery code (ADR 0021, "Turning on and unlocking"), as Hangar's
// SharedNotesDialog.tsx: a small modal <dialog> (Escape, the close button or a click beside it
// closes it; the focus stays inside and goes back where it was).
//
// "setup" has two steps. First one sentence of what turning on does; "Continue" creates the code.
// Then the code, shown once in 8 groups of 4, with "Copy" (the backend clears the clipboard after a
// minute) and "Save as file" (refused inside a repository), and "Turn on" only once "I saved the
// code" is ticked. Closing before that drops the waiting setup in the backend too.
// "accept" is the question before shared notes that were not confirmed here are used: who can read
// along from then on. Nothing is confirmed before its own button.
// "unlock" takes the code; a wrong code, a typo or a team code are calm answers below the field.
//
// The code lives in this dialog's state only: it is never logged, stored or kept after it closes.

import { useEffect, useId, useRef, useState } from "react";

import type { MessageKey, Translate } from "./i18n";
import { CloseIcon } from "./icons";
import {
  sharedCancel,
  sharedCopyCode,
  sharedEnable,
  sharedPrepare,
  sharedSaveCode,
  sharedUnlock,
} from "./sharedApi";
import { codeGroups, sharedErrorKey, unlockHint, type SharedStatus } from "./sharedNotes";
import { endsComposition } from "./shortcuts";

export type CodeDialogMode = "setup" | "unlock" | "accept";

interface Props {
  mode: CodeDialogMode;
  folderKey: string;
  /** The project's name, for the heading of the code file. */
  project: string;
  t: Translate;
  /** The copy label and the untitled title the backend needs for the status it answers. */
  label: string;
  untitled: string;
  /** Turned on or unlocked: the group shows the notes. */
  onDone: (status: SharedStatus) => void;
  /** The yes of "accept". */
  onAccept: () => void;
  onClose: () => void;
}

const TITLES: Record<CodeDialogMode, MessageKey> = {
  setup: "sharedNotes.setupTitle",
  unlock: "sharedNotes.unlockTitle",
  accept: "sharedNotes.useThese",
};

export function SharedCodeDialog(props: Props) {
  const { mode, t, onClose } = props;
  const dialog = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  /** Set once the setup has a code waiting in the backend, so closing drops it. */
  const prepared = useRef(false);

  useEffect(() => {
    const element = dialog.current;
    if (element === null) return;
    const before = document.activeElement;
    if (typeof element.showModal === "function" && !element.open) element.showModal();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);

  const close = () => {
    if (prepared.current) void sharedCancel(props.folderKey).catch(() => null);
    prepared.current = false;
    onClose();
  };

  return (
    <dialog
      ref={dialog}
      className="shared-dialog"
      aria-labelledby={titleId}
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
      onKeyDown={(event) => {
        // Escape closes this dialog only, not the page behind it.
        if (endsComposition(event.nativeEvent)) {
          if (event.key === "Escape") event.preventDefault();
          return;
        }
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        close();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) close();
      }}
    >
      <div className="shared-dialog-box">
        <header className="shared-dialog-head">
          <h2 id={titleId}>{t(TITLES[mode])}</h2>
          <button
            type="button"
            className="icon-button"
            aria-label={t("sharedNotes.close")}
            title={t("sharedNotes.close")}
            onClick={close}
          >
            <CloseIcon />
          </button>
        </header>
        {mode === "setup" ? (
          <Setup {...props} preparedRef={prepared} onCancel={close} />
        ) : mode === "accept" ? (
          <Accept t={t} onAccept={props.onAccept} onCancel={close} />
        ) : (
          <Unlock {...props} onCancel={close} />
        )}
      </div>
    </dialog>
  );
}

function Accept({
  t,
  onAccept,
  onCancel,
}: Pick<Props, "t" | "onAccept"> & { onCancel: () => void }) {
  return (
    <>
      <p className="shared-dialog-text">{t("sharedNotes.acceptBody")}</p>
      <div className="shared-dialog-actions">
        <button type="button" className="secondary-button" onClick={onCancel}>
          {t("sharedNotes.cancel")}
        </button>
        <button type="button" className="primary-button" onClick={onAccept}>
          {t("sharedNotes.useThese")}
        </button>
      </div>
    </>
  );
}

function Setup({
  folderKey,
  project,
  t,
  label,
  untitled,
  onDone,
  preparedRef,
  onCancel,
}: Props & { preparedRef: React.RefObject<boolean>; onCancel: () => void }) {
  const [code, setCode] = useState<string | null>(null);
  const [step, setStep] = useState<"intro" | "code">("intro");
  const [saved, setSaved] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState("");
  const groups = code === null ? null : codeGroups(code);

  const prepare = async () => {
    setBusy(true);
    setProblem(null);
    setStep("code");
    try {
      const next = await sharedPrepare(folderKey);
      preparedRef.current = true;
      setCode(next);
    } catch (error) {
      setProblem(t(sharedErrorKey(error)));
    }
    setBusy(false);
  };

  const copy = () => {
    setProblem(null);
    sharedCopyCode(folderKey)
      .then(() => {
        setNotice(t("sharedNotes.codeCopied"));
      })
      .catch((error: unknown) => {
        setProblem(t(sharedErrorKey(error)));
      });
  };

  const saveFile = () => {
    setProblem(null);
    sharedSaveCode(folderKey, t("sharedNotes.fileHeading", { project }))
      .then((outcome) => {
        if (outcome.outcome === "saved")
          setNotice(t("sharedNotes.codeSaved", { path: outcome.path }));
        else if (outcome.outcome === "insideRepository") {
          setNotice("");
          setProblem(t("sharedNotes.codeInRepository"));
        }
      })
      .catch((error: unknown) => {
        setProblem(t(sharedErrorKey(error)));
      });
  };

  const turnOn = async () => {
    setBusy(true);
    setProblem(null);
    try {
      const status = await sharedEnable(folderKey, label, untitled);
      preparedRef.current = false;
      onDone(status);
      return;
    } catch (error) {
      // The backend keeps the setup unless it timed out; a code that is not the one shown any
      // more must be saved again before turning on.
      const again = await sharedPrepare(folderKey).catch(() => null);
      if (again !== null && again !== code) {
        setCode(again);
        setSaved(false);
        setNotice("");
        setProblem(t("sharedNotes.codeChanged"));
      } else {
        setProblem(t(sharedErrorKey(error)));
      }
    }
    setBusy(false);
  };

  if (step === "intro") {
    return (
      <>
        <p className="shared-dialog-text">{t("sharedNotes.setupBody")}</p>
        <div className="shared-dialog-actions">
          <button type="button" className="secondary-button" onClick={onCancel}>
            {t("sharedNotes.cancel")}
          </button>
          <button
            type="button"
            className="primary-button"
            // The step's one choice, right where the dialog opens.
            autoFocus
            onClick={() => void prepare()}
          >
            {t("sharedNotes.continue")}
          </button>
        </div>
      </>
    );
  }

  return (
    <>
      <p className="shared-dialog-label" id="shared-code-label">
        {t("sharedNotes.codeLabel")}
      </p>
      <output className="shared-code" aria-labelledby="shared-code-label" aria-busy={code === null}>
        {groups === null ? (
          <span className="shared-code-wait">{code ?? t("sharedNotes.preparing")}</span>
        ) : (
          groups.map((group, index) => (
            <span key={index} className="shared-code-group">
              {group}
            </span>
          ))
        )}
      </output>
      <p className="shared-dialog-text muted">{t("sharedNotes.codeWarning")}</p>
      <div className="shared-dialog-row">
        <button type="button" className="secondary-button" disabled={code === null} onClick={copy}>
          {t("sharedNotes.copyCode")}
        </button>
        <button
          type="button"
          className="secondary-button"
          disabled={code === null}
          onClick={saveFile}
        >
          {t("sharedNotes.saveCode")}
        </button>
      </div>
      <p className="shared-dialog-note muted" role="status">
        {notice}
      </p>
      <label className="shared-confirm">
        <input
          type="checkbox"
          checked={saved}
          disabled={code === null}
          onChange={(event) => {
            setSaved(event.currentTarget.checked);
          }}
        />
        <span>{t("sharedNotes.confirmSaved")}</span>
      </label>
      <div className="shared-dialog-problem" role="alert">
        {problem !== null && <p>{problem}</p>}
      </div>
      <div className="shared-dialog-actions">
        <button type="button" className="secondary-button" onClick={onCancel}>
          {t("sharedNotes.cancel")}
        </button>
        <button
          type="button"
          className="primary-button"
          disabled={!saved || code === null || busy}
          onClick={() => void turnOn()}
        >
          {t("sharedNotes.turnOn")}
        </button>
      </div>
    </>
  );
}

function Unlock({
  folderKey,
  t,
  label,
  untitled,
  onDone,
  onCancel,
}: Props & { onCancel: () => void }) {
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  /** A calm answer to a code that did not open (wrong, typo, team code). */
  const [hint, setHint] = useState<string | null>(null);
  /** A failure of the command itself. */
  const [problem, setProblem] = useState<string | null>(null);
  const hintId = useId();

  const unlock = async () => {
    if (typed.trim() === "" || busy) return;
    setBusy(true);
    setHint(null);
    setProblem(null);
    try {
      const outcome = await sharedUnlock(folderKey, typed, label, untitled);
      if (outcome.outcome === "unlocked") {
        onDone(outcome.status);
        return;
      }
      const key = unlockHint(outcome);
      if (key !== null) setHint(t(key));
    } catch (error) {
      setProblem(t(sharedErrorKey(error)));
    }
    setBusy(false);
  };

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void unlock();
      }}
    >
      <p className="shared-dialog-text">{t("sharedNotes.unlockBody")}</p>
      <label className="shared-dialog-label" htmlFor={`${hintId}-code`}>
        {t("sharedNotes.codeLabel")}
      </label>
      <input
        id={`${hintId}-code`}
        className="shared-code-input"
        type="text"
        value={typed}
        spellCheck={false}
        autoComplete="off"
        autoCapitalize="characters"
        autoCorrect="off"
        aria-describedby={hintId}
        // The dialog's one field: typing starts at once.
        autoFocus
        onChange={(event) => {
          setTyped(event.currentTarget.value);
          setHint(null);
        }}
      />
      <p className="shared-dialog-note" id={hintId} role="status">
        {hint ?? ""}
      </p>
      <div className="shared-dialog-problem" role="alert">
        {problem !== null && <p>{problem}</p>}
      </div>
      <div className="shared-dialog-actions">
        <button type="button" className="secondary-button" onClick={onCancel}>
          {t("sharedNotes.cancel")}
        </button>
        <button type="submit" className="primary-button" disabled={busy || typed.trim() === ""}>
          {t("sharedNotes.unlockButton")}
        </button>
      </div>
    </form>
  );
}
