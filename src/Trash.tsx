// "Recently deleted": the trash of the shown scopes, newest first, with "Restore" per note. While
// the notes are read only it says why nothing can be restored instead of hiding the buttons
// silently; a failed load offers "Try again"; an empty trash says what it is for. Its rows look
// like the list's: the color as a 3 px edge, the time as the list says it. Escape goes back,
// wherever the focus is. In the "Project" level the project's shared notes that were deleted here
// (ADR 0021) are listed among them, marked "Shared"; they can be restored while the private notes
// are read only, since they live in the repository.

import { useCallback, useEffect, useRef, useState } from "react";

import { listTrash, type NoteFolder, type TrashRow } from "./api";
import type { AppSettings } from "./appSettings";
import { noteTone } from "./colors";
import { relativeTime } from "./format";
import { useT } from "./i18n";
import { BackIcon, LockIcon } from "./icons";
import type { SharedTrashRow } from "./sharedNotes";

export interface TrashProps {
  folders: readonly NoteFolder[];
  mixed: boolean;
  language: string;
  now: number;
  theme: AppSettings["theme"];
  writable: boolean;
  projectLabel: (folder: NoteFolder) => string;
  onRestore: (folder: NoteFolder, id: string, title: string) => Promise<string | undefined>;
  /** The deleted shared notes of the project shown, `null` while they are not open. */
  shared?: {
    list: () => Promise<SharedTrashRow[]>;
    restore: (id: string, title: string) => Promise<string | undefined>;
  } | null;
  onBack: () => void;
}

/** A row of the trash: a private note, or a shared note of the project. */
type Item = { kind: "private"; row: TrashRow } | { kind: "shared"; row: SharedTrashRow };

type Load = { state: "loading" } | { state: "failed" } | { state: "ready"; items: Item[] };

function deletedAt(item: Item): number {
  return item.row.deletedAt ?? 0;
}

export function Trash(props: TrashProps) {
  const { folders, mixed, language, now, theme, writable, projectLabel, onRestore, onBack } = props;
  const shared = props.shared ?? null;
  const sharedOn = shared !== null;
  const t = useT();
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const [attempt, setAttempt] = useState(0);
  const back = useRef<HTMLButtonElement>(null);
  const retryButton = useRef<HTMLButtonElement>(null);
  const key = folders.map((folder) => folder.path ?? "").join("|");

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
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
    Promise.all([
      Promise.all(folders.map((folder) => listTrash(folder))),
      shared === null ? Promise.resolve([]) : shared.list().catch(() => []),
    ])
      .then(([lists, sharedRows]) => {
        if (!live) return;
        const items: Item[] = [
          ...lists.flat().map((row): Item => ({ kind: "private", row })),
          ...sharedRows.map((row): Item => ({ kind: "shared", row })),
        ];
        setLoad({ state: "ready", items: items.sort((a, b) => deletedAt(b) - deletedAt(a)) });
      })
      .catch(() => {
        if (live) setLoad({ state: "failed" });
      });
    return () => {
      live = false;
    };
    // `key` names the folders.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, attempt, sharedOn]);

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

  const items = load.state === "ready" ? load.items : [];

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
        <h1>{t("notes.trash")}</h1>
      </header>
      <div className="list-wrap single-wrap">
        {!writable && load.state === "ready" && items.some((item) => item.kind === "private") && (
          <p className="notes-message">{t("notes.trashReadOnly")}</p>
        )}
        {load.state === "failed" && (
          <div className="notes-empty" role="alert">
            <p>{t("notes.trashLoadFailed")}</p>
            <button ref={retryButton} type="button" className="secondary-button" onClick={retry}>
              {t("notes.retry")}
            </button>
          </div>
        )}
        {load.state === "ready" && items.length === 0 && (
          <div className="notes-empty">
            <p>{t("notes.trashEmpty")}</p>
            <button type="button" className="secondary-button" onClick={onBack}>
              {t("notes.backToNotes")}
            </button>
          </div>
        )}
        <ul className="trash-list">
          {items.map((item) => {
            const row = item.row;
            const time = row.deletedAt === null ? "" : relativeTime(row.deletedAt, now, language);
            // The note's color as the same 3 px edge its row had in the list; a shared note has
            // none, it shows the quiet edge of the borders.
            const edge: Record<string, string> = {
              "--note-edge":
                item.kind === "private" ? noteTone(item.row.color, theme).edge : "var(--border)",
            };
            const done = () => {
              setLoad((old) =>
                old.state === "ready"
                  ? { state: "ready", items: old.items.filter((each) => each !== item) }
                  : old,
              );
            };
            const restore = () => {
              const restored =
                item.kind === "private"
                  ? onRestore({ path: item.row.path }, item.row.id, item.row.title)
                  : (shared?.restore(item.row.id, item.row.title) ?? Promise.resolve(undefined));
              void restored.then((back) => {
                if (back !== undefined) done();
              });
            };
            return (
              <li
                key={
                  item.kind === "private"
                    ? `${item.row.folderKey}
${item.row.id}`
                    : `shared
${item.row.id}`
                }
                className="trash-row"
                style={edge}
              >
                <span className="trash-text">
                  <span className="note-row-title">{row.title}</span>
                  <span className="note-row-meta">
                    {item.kind === "shared" && (
                      <span className="trash-shared">
                        <LockIcon size={12} />
                        {t("sharedNotes.group")}
                      </span>
                    )}
                    {mixed && item.kind === "private" && (
                      <span className="note-row-project">
                        {projectLabel({ path: item.row.path })}
                      </span>
                    )}
                    {time !== "" && (
                      <span title={t("notes.deletedAgo", { time })}>
                        <span aria-hidden="true">{time}</span>
                        <span className="sr-only">{t("notes.deletedAgo", { time })}</span>
                      </span>
                    )}
                  </span>
                </span>
                {(writable || item.kind === "shared") && (
                  <button
                    type="button"
                    className="secondary-button"
                    aria-label={t("notes.restoreNamed", { title: row.title })}
                    onClick={restore}
                  >
                    {t("notes.restore")}
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      </div>
    </>
  );
}
