// Moving a part of the open note into its own note, merging selected notes, and "Undo" for both
// (ADR 0075). The writes and their order are the backend's; here the open notes of all panes
// (ADR 0071) are saved first, held still meanwhile, and read again afterwards.

import { useRef, useState, type ReactNode } from "react";

import {
  isChanged,
  MAX_BULK_NOTES,
  mergeNotes,
  splitNote,
  undoRestructure,
  type MergeResult,
  type NoteFolder,
} from "./api";
import type { NoteEditor } from "./editor";
import { errorMessage } from "./errors";
import { pluralKey, type Language, type Translate } from "./i18n";
import { MergeDialog } from "./MergeDialog";
import type { NoteRef } from "./notes";
import type { Notice } from "./NoticeSlot";
import { splitParts } from "./splitText";

/** A note chosen for merging, as the list shows it. */
export interface MergeRow {
  folder: NoteFolder;
  id: string;
  title: string;
  onDesktop: boolean;
}

/** What of the editor splitting reads. */
export type SplitEditor = Pick<NoteEditor, "text" | "selectionRange">;

/** What splitting and merging take from the notes area. */
export interface RestructureEnv {
  t: Translate;
  language: Language;
  writable: () => boolean;
  /** The pane in use: a command that names no other comes from it. */
  pane: () => number;
  editor: (pane: number) => SplitEditor | null;
  /** The note of a pane, when it can be edited there: not on the desktop and no draft. */
  open: (pane: number) => NoteRef | null;
  /** No open note takes text while `on`. */
  hold: (on: boolean) => void;
  /** Saves what was typed in every pane; `false` when a note of `refs` could not be. */
  flush: (refs: readonly NoteRef[]) => Promise<boolean>;
  /** The version of an open note as last saved or read. */
  version: (ref: NoteRef) => string | null;
  /** The open notes and the list as the files are now. One of `refs` that is gone closes. */
  reload: (refs: readonly NoteRef[]) => Promise<void>;
  /** Opens a note, in `pane` while that is free. */
  openNote: (ref: NoteRef, pane: number) => Promise<void>;
  inform: (notice: Notice) => void;
  report: (notice: Notice) => void;
  dismiss: (notice: Notice) => void;
  fail: (error: unknown) => void;
  /** Where the merged note goes, as words. */
  place: (folder: NoteFolder) => string;
}

export function useRestructure(env: RestructureEnv) {
  const [merging, setMerging] = useState<readonly MergeRow[] | null>(null);
  /** One at a time: a second click while the first still writes does nothing. */
  const busy = useRef(false);

  const once = (work: () => Promise<void>) => {
    if (busy.current) return;
    busy.current = true;
    void work()
      .catch((error: unknown) => {
        const message = errorMessage(error, "action");
        if (message === null) env.fail(error);
        else env.report({ message: env.t(message.key) });
      })
      .finally(() => {
        busy.current = false;
      });
  };

  /** Runs `work` with the open notes held still: typed meanwhile, the next save met a change. */
  const still = async <T,>(work: () => Promise<T>): Promise<T> => {
    env.hold(true);
    try {
      return await work();
    } finally {
      env.hold(false);
    }
  };

  /** The notice with "Undo" for `refs`; a refused undo says that nothing was changed. */
  const offerUndo = (
    message: string,
    detail: string | undefined,
    undo: number,
    refs: readonly NoteRef[],
  ) => {
    const notice: Notice = {
      message,
      ...(detail === undefined ? {} : { detail }),
      action: {
        label: env.t("notes.undo"),
        run: () => {
          once(async () => {
            // Closed once it is done or can never be; after a failure it is offered again.
            const undone = { settled: false };
            try {
              await still(async () => {
                // What was typed meanwhile is saved first, so the backend sees it and keeps it.
                if (!(await env.flush(refs))) return;
                try {
                  const skipped = await undoRestructure(undo);
                  undone.settled = true;
                  env.dismiss(notice);
                  env.inform({
                    message: env.t("restructure.undone"),
                    ...(skipped === 0 ? {} : { detail: env.t("restructure.linksKept") }),
                  });
                } catch (error) {
                  if (!isChanged(error)) throw error;
                  undone.settled = true;
                  env.dismiss(notice);
                  env.report({ message: env.t("restructure.undoChanged") });
                }
                await env.reload(refs);
              });
            } finally {
              if (!undone.settled) env.inform(notice);
            }
          });
        },
      },
    };
    env.inform(notice);
  };

  const split = (pane = env.pane()) => {
    const ref = env.open(pane);
    const editor = env.editor(pane);
    if (ref === null || editor === null || !env.writable()) return;
    const { from, to } = editor.selectionRange();
    const parts = splitParts(editor.text(), from, to);
    if (parts === null) {
      env.inform({ message: env.t("restructure.nothing") });
      return;
    }
    once(() =>
      still(async () => {
        if (!(await env.flush([ref]))) return;
        const expected = env.version(ref);
        if (expected === null || env.editor(pane) !== editor) return;
        const made = await splitNote({
          folder: ref.folder,
          id: ref.id,
          expected,
          ...parts,
          fallback: env.t("notes.untitled"),
        });
        await env.reload([ref]);
        offerUndo(env.t("restructure.split", { title: made.title }), undefined, made.undo, [
          ref,
          { folder: ref.folder, id: made.id },
        ]);
      }),
    );
  };

  const askMerge = (rows: readonly MergeRow[]) => {
    if (!env.writable() || rows.length < 2) return;
    if (rows.length > MAX_BULK_NOTES) {
      env.inform({ message: env.t("restructure.tooMany") });
      return;
    }
    if (rows.some((row) => row.onDesktop)) {
      env.inform({ message: env.t("restructure.onDesktop") });
      return;
    }
    setMerging(rows);
  };

  const merged = (result: MergeResult, refs: readonly NoteRef[]) => {
    const count = result.trashed + result.kept;
    const notes = [
      ...(result.kept === 0
        ? []
        : [
            env.t(pluralKey(env.language, "restructure.kept", result.kept), { count: result.kept }),
          ]),
      ...(result.skipped === 0 ? [] : [env.t("restructure.linksKept")]),
    ];
    offerUndo(
      env.t(pluralKey(env.language, "restructure.merged", count), {
        count,
        title: result.title,
      }),
      notes.length === 0 ? undefined : notes.join(" "),
      result.undo,
      refs,
    );
  };

  const merge = (rows: readonly MergeRow[], title: string) => {
    setMerging(null);
    const pane = env.pane();
    once(async () => {
      const refs = rows.map((row) => ({ folder: row.folder, id: row.id }));
      const made = await still(async () => {
        if (!(await env.flush(refs))) return null;
        try {
          return await mergeNotes(refs, title, env.t("notes.untitled"));
        } finally {
          // Those in the trash close only now: after a refusal every note is open as it was.
          await env.reload(refs);
        }
      });
      if (made === null) return;
      const ref = { folder: { path: made.path }, id: made.id };
      await env.openNote(ref, pane);
      merged(made, [...refs, ref]);
    });
  };

  const first = merging?.[0];
  const dialog: ReactNode =
    merging === null || first === undefined ? null : (
      <MergeDialog
        t={env.t}
        titles={merging.map((row) => row.title)}
        place={env.place(first.folder)}
        onMerge={(title) => {
          merge(merging, title);
        }}
        onClose={() => {
          setMerging(null);
        }}
      />
    );

  return { split, askMerge, dialog };
}
