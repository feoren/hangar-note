// "Import notes" (ADR 0029): the modal dialog over the notes area, from reading the chosen folder
// to the result. The native <dialog>: Escape closes it except while the folder is read or notes
// are made (then they can only be stopped, so a result is never lost), and the focus goes back
// where it was.

import { useEffect, useRef } from "react";

import type { Translate } from "./i18n";
import { CloseIcon } from "./icons";
import {
  offersFileChoice,
  reasonText,
  showsCloudHint,
  unlistedProblems,
  type ImportProblem,
  type ImportState,
} from "./importFlow";
import type { Importer } from "./useImport";

function Problems({
  t,
  problems,
  problemCount,
  heading,
}: {
  t: Translate;
  problems: readonly ImportProblem[];
  problemCount: number;
  heading: string;
}) {
  if (problemCount === 0) return null;
  const more = unlistedProblems(problems, problemCount);
  return (
    <details className="import-problems">
      <summary>{heading}</summary>
      <ul>
        {/* Two entries can show the same path (an unreadable entry, names that differ only in
            invisible characters), so the place in the list keys them. */}
        {problems.map((problem, index) => (
          <li key={`${String(index)}:${problem.path}`}>
            <span className="import-path">{problem.path}</span>
            <span className="import-reason">{t(reasonText(problem.reason))}</span>
          </li>
        ))}
      </ul>
      {more > 0 && <p className="import-more">{t("import.more", { count: more })}</p>}
    </details>
  );
}

/** The way out for a folder kept by cloud storage, shown without unfolding the list. */
function CloudHint({ t, problems }: { t: Translate; problems: readonly ImportProblem[] }) {
  return showsCloudHint(problems) ? <p className="import-quiet">{t("import.cloudHint")}</p> : null;
}

/**
 * "Folder: name", the name in a <bdi>: a name from the chosen folder that reads right to left
 * cannot reorder the label around it.
 */
function FolderLine({ t, name }: { t: Translate; name: string }) {
  const [before = "", after = ""] = t("import.folder").split("{folder}");
  return (
    <li>
      {before}
      <bdi className="import-folder">{name}</bdi>
      {after}
    </li>
  );
}

/** A count line, left out while its count is 0. */
function Count({ text, count }: { text: string; count: number }) {
  return count === 0 ? null : <li>{text}</li>;
}

function Body({ t, state, target }: { t: Translate; state: ImportState; target: string }) {
  switch (state.kind) {
    case "idle":
      return null;
    case "previewing":
      return (
        <p className="import-status" role="status">
          {t(
            state.stopping
              ? "import.stopping"
              : state.sticky === true
                ? "import.readingSticky"
                : "import.reading",
          )}
        </p>
      );
    case "failed":
      return (
        <p className="import-status" role="alert">
          {t(state.error)}
        </p>
      );
    case "ready":
    case "importing": {
      const { preview } = state;
      return (
        <>
          <ul className="import-facts">
            {preview.sticky === null ? (
              <FolderLine t={t} name={preview.folderName} />
            ) : (
              <li>{t("import.stickySource")}</li>
            )}
            <li>{t("import.target", { target })}</li>
          </ul>
          {preview.notes === 0 ? (
            <p className="import-lead">{t("import.nothing")}</p>
          ) : (
            <p className="import-lead">{t("import.notes", { count: preview.notes })}</p>
          )}
          <ul className="import-counts">
            <Count
              text={t("import.duplicates", { count: preview.duplicates })}
              count={preview.duplicates}
            />
            <Count
              text={t("import.links", { count: preview.convertedLinks })}
              count={preview.convertedLinks}
            />
            <Count
              text={t("import.trimmedLinks", { count: preview.trimmedLinks })}
              count={preview.trimmedLinks}
            />
            <Count
              text={t("import.keptLinks", { count: preview.keptLinks })}
              count={preview.keptLinks}
            />
            <Count text={t("import.embeds", { count: preview.embeds })} count={preview.embeds} />
            <Count
              text={t("import.stickyDeleted", { count: preview.sticky?.deleted ?? 0 })}
              count={preview.sticky?.deleted ?? 0}
            />
            <Count
              text={t("import.stickyImages", { count: preview.sticky?.withImages ?? 0 })}
              count={preview.sticky?.withImages ?? 0}
            />
            <Count
              text={t("import.stickyCleaned", { count: preview.sticky?.cleaned ?? 0 })}
              count={preview.sticky?.cleaned ?? 0}
            />
            <Count
              text={t("import.clearedFrontMatter", { count: preview.clearedFrontMatter })}
              count={preview.clearedFrontMatter}
            />
            <Count
              text={t("import.otherFiles", { count: preview.otherFiles })}
              count={preview.otherFiles}
            />
          </ul>
          {preview.cut && <p className="import-warning">{t("import.cut")}</p>}
          <Problems
            t={t}
            problems={preview.problems}
            problemCount={preview.problemCount}
            heading={t(preview.sticky === null ? "import.skipped" : "import.stickySkipped", {
              count: preview.problemCount,
            })}
          />
          <CloudHint t={t} problems={preview.problems} />
          {state.kind === "importing" ? (
            <div className="import-progress" role="status">
              <progress max={Math.max(state.progress.total, 1)} value={state.progress.done} />
              <span>
                {state.stopping
                  ? t("import.stopping")
                  : t("import.progress", {
                      done: state.progress.done,
                      total: state.progress.total,
                    })}
              </span>
            </div>
          ) : (
            <p className="import-quiet">
              {t(preview.sticky === null ? "import.untouched" : "import.stickyUntouched")}
            </p>
          )}
        </>
      );
    }
    case "done": {
      const { outcome } = state;
      return (
        <>
          <p className="import-lead" role="status">
            {outcome.cancelled
              ? t("import.cancelled", { count: outcome.created, total: outcome.total })
              : t("import.done", { count: outcome.created })}
          </p>
          <ul className="import-counts">
            <Count
              text={t("import.duplicates", { count: outcome.duplicates })}
              count={outcome.duplicates}
            />
          </ul>
          <Problems
            t={t}
            problems={outcome.problems}
            problemCount={outcome.problemCount}
            heading={t("import.problems", { count: outcome.problemCount })}
          />
          <CloudHint t={t} problems={outcome.problems} />
        </>
      );
    }
  }
}

/** `target`: the level the notes go to, as the person reads it ("Private", "Project · name"). */
export function ImportDialog({
  t,
  importer,
  target,
}: {
  t: Translate;
  importer: Importer;
  target: string;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const action = useRef<HTMLButtonElement>(null);
  const { state } = importer;
  const busy = state.kind === "previewing" || state.kind === "importing";

  useEffect(() => {
    const element = dialog.current;
    if (element === null) return;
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

  // Each step's own button takes the focus, so Enter does what the step offers ("Import", or
  // "Cancel" when there is nothing new, then "Done"). While the folder is read or notes are made
  // the box holds it: the button just pressed is gone, and Enter must not stop the run by chance.
  useEffect(() => {
    (action.current ?? dialog.current)?.focus();
  }, [state.kind]);

  return (
    <dialog
      ref={dialog}
      tabIndex={-1}
      className="import-dialog"
      aria-labelledby="import-title"
      aria-busy={busy}
      onCancel={(event) => {
        event.preventDefault();
        importer.close();
      }}
    >
      <div className="import-box">
        <header className="keys-head">
          <h2 id="import-title">{t("import.title")}</h2>
          {!busy && (
            <button
              type="button"
              className="icon-button"
              aria-label={t("notes.closeSheet")}
              title={t("notes.closeSheet")}
              onClick={importer.close}
            >
              <CloseIcon />
            </button>
          )}
        </header>
        <Body t={t} state={state} target={target} />
        <footer className="import-actions">
          {state.kind === "ready" && (
            <>
              <button
                ref={state.preview.notes > 0 ? undefined : action}
                type="button"
                className="secondary-button"
                onClick={importer.close}
              >
                {t("import.cancel")}
              </button>
              {state.preview.notes > 0 && (
                <button
                  ref={action}
                  type="button"
                  className="primary-button"
                  onClick={importer.start}
                >
                  {t("import.start")}
                </button>
              )}
            </>
          )}
          {(state.kind === "importing" || state.kind === "previewing") && (
            <button
              type="button"
              className="secondary-button"
              disabled={state.stopping}
              onClick={importer.stop}
            >
              {t("import.cancel")}
            </button>
          )}
          {state.kind === "failed" && offersFileChoice(state.error) && (
            <button type="button" className="secondary-button" onClick={importer.openStickyFile}>
              {t("import.stickyChoose")}
            </button>
          )}
          {(state.kind === "done" || state.kind === "failed") && (
            <button ref={action} type="button" className="primary-button" onClick={importer.close}>
              {t("import.close")}
            </button>
          )}
        </footer>
      </div>
    </dialog>
  );
}
