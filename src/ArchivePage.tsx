// "Archive" (ADR 0032): the archived private notes of the shown scopes, newest change first. A
// click on a note opens it (it stays archived), "Bring back" puts it into the list again, and the
// trash button deletes it into "Recently deleted" like any other note. While the notes are read
// only it says why nothing can change instead of hiding the buttons silently; a failed load
// offers "Try again"; an empty archive says what it is for. Its rows look like the trash's: the
// color as a 3 px edge. Escape goes back, wherever the focus is, as in the trash.

import { useCallback, useEffect, useRef, useState } from "react";

import { listArchive, type NoteFolder, type NoteRow } from "./api";
import type { AppSettings } from "./appSettings";
import { noteTone } from "./colors";
import { relativeTime } from "./format";
import { useT } from "./i18n";
import { BackIcon, TrashIcon } from "./icons";
import type { NoteRef } from "./notes";
import { SymbolMark } from "./symbolIcons";
import { leavesPage } from "./shortcuts";

export interface ArchivePageProps {
  folders: readonly NoteFolder[];
  mixed: boolean;
  language: string;
  now: number;
  theme: AppSettings["theme"];
  writable: boolean;
  /** Changes when the archive changed elsewhere (a menu, an undo, notes changed outside). */
  refresh: number;
  projectLabel: (folder: NoteFolder) => string;
  onOpen: (ref: NoteRef) => void;
  /** Answers whether the note is back in the list. */
  onRestore: (ref: NoteRef, title: string) => Promise<boolean>;
  /** Answers whether the note was deleted. */
  onDelete: (ref: NoteRef, title: string) => Promise<boolean>;
  onBack: () => void;
}

type Load = { state: "loading" } | { state: "failed" } | { state: "ready"; rows: NoteRow[] };

function changedAt(row: NoteRow): number {
  return row.updatedAt ?? 0;
}

export function ArchivePage(props: ArchivePageProps) {
  const { folders, mixed, language, now, theme, writable, refresh, projectLabel } = props;
  const { onOpen, onRestore, onDelete, onBack } = props;
  const t = useT();
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const [attempt, setAttempt] = useState(0);
  const back = useRef<HTMLButtonElement>(null);
  const retryButton = useRef<HTMLButtonElement>(null);
  const openers = useRef(new Map<string, HTMLButtonElement>());
  const key = folders.map((folder) => folder.path ?? "").join("|");

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!leavesPage(event)) return;
      event.preventDefault();
      onBack();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, [onBack]);

  useEffect(() => {
    let live = true;
    Promise.all(folders.map((folder) => listArchive(folder)))
      .then((lists) => {
        if (!live) return;
        setLoad({ state: "ready", rows: lists.flat().sort((a, b) => changedAt(b) - changedAt(a)) });
      })
      .catch(() => {
        if (live) setLoad({ state: "failed" });
      });
    return () => {
      live = false;
    };
    // `key` names the folders.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, attempt, refresh]);

  useEffect(() => {
    back.current?.focus();
  }, []);

  useEffect(() => {
    if (load.state === "failed") retryButton.current?.focus();
  }, [load.state]);

  const retry = useCallback(() => {
    setLoad({ state: "loading" });
    setAttempt((n) => n + 1);
  }, []);

  const rows = load.state === "ready" ? load.rows : [];

  return (
    <>
      <header className="pane-head">
        <button
          ref={back}
          type="button"
          className="icon-button"
          aria-label={t("notes.back")}
          title={t("notes.back")}
          onClick={onBack}
        >
          <BackIcon />
        </button>
        <h1>{t("archive.title")}</h1>
      </header>
      <div className="list-wrap single-wrap">
        {!writable && load.state === "ready" && rows.length > 0 && (
          <p className="notes-message">{t("archive.readOnly")}</p>
        )}
        {load.state === "failed" && (
          <div className="notes-empty" role="alert">
            <p>{t("archive.loadFailed")}</p>
            <button ref={retryButton} type="button" className="secondary-button" onClick={retry}>
              {t("notes.retry")}
            </button>
          </div>
        )}
        {load.state === "ready" && rows.length === 0 && (
          <div className="notes-empty">
            <p>{t("archive.empty")}</p>
            <button type="button" className="secondary-button" onClick={onBack}>
              {t("notes.backToNotes")}
            </button>
          </div>
        )}
        <ul className="trash-list archive-list">
          {rows.map((row) => {
            const ref: NoteRef = { folder: { path: row.path }, id: row.id };
            const time = row.updatedAt === null ? "" : relativeTime(row.updatedAt, now, language);
            const edge: Record<string, string> = {
              "--note-edge": noteTone(row.color, theme).edge,
            };
            const rowKey = `${row.folderKey}\n${row.id}`;
            const gone = () => {
              // The focus goes to the row that takes its place, else to "Back".
              const index = rows.indexOf(row);
              const nextRow = rows[index + 1] ?? rows[index - 1];
              const nextKey = nextRow === undefined ? null : `${nextRow.folderKey}\n${nextRow.id}`;
              requestAnimationFrame(() => {
                const next = nextKey === null ? undefined : openers.current.get(nextKey);
                (next?.isConnected === true ? next : back.current)?.focus();
              });
              setLoad((old) =>
                old.state === "ready"
                  ? { state: "ready", rows: old.rows.filter((each) => each !== row) }
                  : old,
              );
            };
            return (
              <li key={rowKey} className="trash-row" style={edge}>
                <button
                  ref={(element) => {
                    if (element === null) openers.current.delete(rowKey);
                    else openers.current.set(rowKey, element);
                  }}
                  type="button"
                  className="trash-text archive-open"
                  onClick={() => {
                    onOpen(ref);
                  }}
                >
                  <span className="note-row-title">
                    <SymbolMark symbol={row.symbol} />
                    {row.title}
                  </span>
                  <span className="note-row-meta">
                    {mixed && (
                      <span className="note-row-project">{projectLabel({ path: row.path })}</span>
                    )}
                    {time !== "" && (
                      <span title={t("archive.changedAgo", { time })}>
                        <span aria-hidden="true">{time}</span>
                        <span className="sr-only">{t("archive.changedAgo", { time })}</span>
                      </span>
                    )}
                  </span>
                </button>
                {writable && (
                  <>
                    <button
                      type="button"
                      className="secondary-button"
                      aria-label={t("archive.restoreNamed", { title: row.title })}
                      onClick={() => {
                        void onRestore(ref, row.title).then((back) => {
                          if (back) gone();
                        });
                      }}
                    >
                      {t("archive.restore")}
                    </button>
                    <button
                      type="button"
                      className="icon-button"
                      aria-label={t("archive.deleteNamed", { title: row.title })}
                      title={t("notes.delete")}
                      onClick={() => {
                        void onDelete(ref, row.title).then((deleted) => {
                          if (deleted) gone();
                        });
                      }}
                    >
                      <TrashIcon />
                    </button>
                  </>
                )}
              </li>
            );
          })}
        </ul>
      </div>
    </>
  );
}
