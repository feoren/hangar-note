// Moving a part of the open note into its own note, merging selected notes, and "Undo" for both
// (ADR 0075). The writes and their order are the backend's; here the open note is saved first,
// held still while it is split, and read again afterwards.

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

/** What of the editor splitting reads and holds still. */
export type SplitEditor = Pick<NoteEditor, "text" | "selectionRange" | "setReadOnly">;

/** What splitting and merging take from the notes area. */
export interface RestructureEnv {
  t: Translate;
  language: Language;
  writable: () => boolean;
  editor: () => SplitEditor | null;
  /** The open note, when it can be edited here: not on the desktop and no draft. */
  open: () => NoteRef | null;
  /** Saves what was typed; `false` when it could not. */
  flush: () => Promise<boolean>;
  /** The version of the open note as last saved or read. */
  version: (ref: NoteRef) => string | null;
  /** Saves and closes the open note if it is one of `refs`; `false` when it could not. */
  release: (refs: readonly NoteRef[]) => Promise<boolean>;
  /** The open note and the list as the files are now. */
  reload: () => Promise<void>;
  openNote: (ref: NoteRef) => Promise<void>;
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

  /** Runs `work` with the open note held still: typed meanwhile, the next save met a change. */
  const still = async (work: () => Promise<void>) => {
    const editor = env.editor();
    editor?.setReadOnly(true);
    try {
      await work();
    } finally {
      editor?.setReadOnly(!env.writable());
    }
  };

  /** The notice with "Undo"; a refused undo says that nothing was changed. */
  const offerUndo = (message: string, detail: string | undefined, undo: number) => {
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
                if (!(await env.flush())) return;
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
                await env.reload();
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

  const split = () => {
    const ref = env.open();
    const editor = env.editor();
    if (ref === null || editor === null || !env.writable()) return;
    const { from, to } = editor.selectionRange();
    const parts = splitParts(editor.text(), from, to);
    if (parts === null) {
      env.inform({ message: env.t("restructure.nothing") });
      return;
    }
    once(() =>
      still(async () => {
        if (!(await env.flush())) return;
        const expected = env.version(ref);
        if (expected === null || env.editor() !== editor) return;
        const made = await splitNote({
          folder: ref.folder,
          id: ref.id,
          expected,
          ...parts,
          fallback: env.t("notes.untitled"),
        });
        await env.reload();
        offerUndo(env.t("restructure.split", { title: made.title }), undefined, made.undo);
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

  const merged = (result: MergeResult) => {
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
    );
  };

  const merge = (rows: readonly MergeRow[], title: string) => {
    setMerging(null);
    once(async () => {
      const refs = rows.map((row) => ({ folder: row.folder, id: row.id }));
      if (!(await env.release(refs))) return;
      const result = await mergeNotes(refs, title, env.t("notes.untitled"));
      await env.reload();
      await env.openNote({ folder: { path: result.path }, id: result.id });
      merged(result);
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
