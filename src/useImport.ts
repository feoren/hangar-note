// "Import notes" (ADR 0029): drives the import dialog's states (`importFlow.ts`) through the
// backend's three commands and its progress event. The folder is chosen in the backend's own
// dialog; this window only ever holds the token that names it.

import { useEffect, useReducer } from "react";

import { importCancel, importPreview, importRun, onImportProgress, type NoteFolder } from "./api";
import {
  IMPORT_IDLE,
  importErrorText,
  importStep,
  importToken,
  parseImportOutcome,
  parseImportPreview,
  parseImportProgress,
  type ImportState,
} from "./importFlow";

export interface Importer {
  state: ImportState;
  /** The folder dialog, then the preview. */
  open: () => void;
  start: () => void;
  stop: () => void;
  close: () => void;
}

/**
 * `target`: where the notes go (General or the project), `null` while nothing can be written.
 * `imported`: after a run that made notes, so the list shows them.
 */
export function useImport(target: NoteFolder | null, imported: () => void): Importer {
  const [state, dispatch] = useReducer(importStep, IMPORT_IDLE);

  // Plain functions of this render: each reads the state it was made with, and a second click
  // before the next render is caught by `importStep`, which ignores an event that does not fit.
  const open = () => {
    const kind = state.kind;
    if (target === null || kind === "previewing" || kind === "importing" || kind === "ready") {
      return;
    }
    dispatch({ kind: "pick" });
    importPreview(target).then(
      (answer) => {
        try {
          dispatch({ kind: "previewed", preview: parseImportPreview(answer) });
        } catch {
          dispatch({ kind: "failed", error: "import.error.failed" });
        }
      },
      (error: unknown) => {
        dispatch({ kind: "failed", error: importErrorText(error) });
      },
    );
  };

  const start = () => {
    const current = state;
    if (current.kind !== "ready" || current.preview.notes === 0) return;
    const { token } = current.preview;
    dispatch({ kind: "start" });
    importRun(token).then(
      (answer) => {
        try {
          const outcome = parseImportOutcome(answer);
          dispatch({ kind: "finished", outcome });
          if (outcome.created > 0) imported();
        } catch {
          dispatch({ kind: "failed", error: "import.error.failed" });
          imported();
        }
      },
      (error: unknown) => {
        dispatch({ kind: "failed", error: importErrorText(error) });
        // Notes may have been made before the failure.
        imported();
      },
    );
  };

  /** "Cancel" while the folder is read (no token yet) or notes are made. */
  const stop = () => {
    const current = state;
    if (current.kind !== "importing" && current.kind !== "previewing") return;
    dispatch({ kind: "stop" });
    // Nothing to tell when it fails: the reading or the run then simply ends on its own.
    importCancel(importToken(current)).catch(() => undefined);
  };

  const close = () => {
    const current = state;
    // A preview nobody runs: the backend forgets the folder it keeps for it.
    if (current.kind === "ready") importCancel(current.preview.token).catch(() => undefined);
    dispatch({ kind: "close" });
  };

  const importing = state.kind === "importing";
  useEffect(() => {
    if (!importing) return;
    let live = true;
    let unlisten: (() => void) | null = null;
    void onImportProgress((payload) => {
      const progress = parseImportProgress(payload);
      if (progress !== null) dispatch({ kind: "progress", progress });
    }).then((stopListening) => {
      if (live) unlisten = stopListening;
      else stopListening();
    });
    return () => {
      live = false;
      unlisten?.();
    };
  }, [importing]);

  return { state, open, start, stop, close };
}
