// "Clean up" (ADR 0073): private notes that are empty, equal or long unused, in three groups with
// a sentence each. Nothing is chosen beforehand; chosen notes go into the archive or the trash,
// with "Undo". The notes are looked through in the background and the look can be stopped.

import { useCallback, useEffect, useId, useRef, useState } from "react";

import {
  changeNotes,
  cleanupCancel,
  cleanupDelete,
  cleanupScan,
  setNoteSnooze,
  type CleanupNote,
  type CleanupScan,
  type NoteFolder,
} from "./api";
import type { AppSettings } from "./appSettings";
import { cleanupFlags, cleanupKey, emptiedGroups, selectable, selectedNotes } from "./cleanup";
import { noteTone } from "./colors";
import { errorMessage } from "./errors";
import { pluralKey, useT, type Language, type PluralKey } from "./i18n";
import { BackIcon } from "./icons";
import type { NoteRef } from "./notes";
import { leavesPage } from "./shortcuts";
import { useToday } from "./useToday";

/** Rows of a group shown at once; thousands would slow the page down. */
const PAGE = 100;
/** The most notes one call takes (`MAX_CLEANUP_NOTES` in `tidy.rs`). */
const CHUNK = 100;

export interface CleanupPageProps {
  folders: readonly NoteFolder[];
  language: Language;
  theme: AppSettings["theme"];
  writable: boolean;
  projectLabel: (folder: NoteFolder) => string;
  onOpen: (ref: NoteRef) => void;
  /** Saves and closes the open note if it is among `refs`; `false` when it could not be saved. */
  release: (refs: readonly NoteRef[], mode: "archive" | "delete") => Promise<boolean>;
  /** Counts the changes to the notes; the page looks again. */
  refresh: number;
  /** Tells the notes area that notes left or came back. */
  onChanged: () => void;
  onBack: () => void;
}

type Load =
  | { state: "loading" }
  | { state: "failed" }
  | { state: "stopped" }
  | { state: "ready"; scan: CleanupScan };

interface Status {
  text: string;
  undo?: () => void;
  error?: boolean;
}

const refOf = (note: CleanupNote): NoteRef => ({ folder: { path: note.path }, id: note.id });

function chunks<T>(items: readonly T[]): T[][] {
  return Array.from({ length: Math.ceil(items.length / CHUNK) }, (_, at) =>
    items.slice(at * CHUNK, (at + 1) * CHUNK),
  );
}

export function CleanupPage(props: CleanupPageProps) {
  const { folders, language, theme, writable, projectLabel } = props;
  const { onOpen, release, onChanged, onBack, refresh } = props;
  const t = useT();
  const today = useToday();
  const ids = useId();
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const [attempt, setAttempt] = useState(0);
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [shown, setShown] = useState<Readonly<Record<string, number>>>({});
  const [status, setStatus] = useState<Status | null>(null);
  const [busy, setBusy] = useState(false);
  const stopped = useRef(false);
  const back = useRef<HTMLButtonElement>(null);
  const undoButton = useRef<HTMLButtonElement>(null);
  /** After a move or its "Undo" the focus goes where the next step is, once nothing is disabled. */
  const refocus = useRef(false);
  const key = folders.map((folder) => folder.path ?? "").join("|");

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      // A dialog in front takes Escape for itself.
      if (!leavesPage(event)) return;
      if (document.querySelector("dialog[open]") !== null) return;
      event.preventDefault();
      onBack();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, [onBack]);

  useEffect(() => {
    back.current?.focus();
  }, []);

  useEffect(() => {
    let live = true;
    let running = true;
    // Stopped by the person: a change elsewhere does not start it again.
    if (stopped.current) return;
    cleanupScan(folders).then(
      (scan) => {
        running = false;
        if (!live) return;
        if (!scan.cancelled) setLoad({ state: "ready", scan });
        // Stopped by a late "cancel" of an earlier visit: look again.
        else if (!stopped.current) setAttempt((n) => n + 1);
      },
      () => {
        running = false;
        if (live) setLoad({ state: "failed" });
      },
    );
    return () => {
      live = false;
      if (running) void cleanupCancel().catch(() => null);
    };
    // `key` names the folders.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, attempt, refresh]);

  useEffect(() => {
    if (busy || !refocus.current) return;
    refocus.current = false;
    (undoButton.current ?? back.current)?.focus();
  }, [busy, status]);

  const again = useCallback(() => {
    stopped.current = false;
    setLoad({ state: "loading" });
    setAttempt((n) => n + 1);
  }, []);

  const scan = load.state === "ready" ? load.scan : null;
  const picked = scan === null ? [] : selectedNotes(scan, chosen);
  const marked = picked.filter((note) => cleanupFlags(note, today).length > 0).length;
  const emptied = scan === null ? 0 : emptiedGroups(scan, chosen);

  const counted = (base: PluralKey, count: number) =>
    t(pluralKey(language, base, count), { count: String(count) });

  const failed = (error: unknown, more: Pick<Status, "undo"> = {}) => {
    const message = errorMessage(error, "action");
    setStatus({ text: t(message?.key ?? "error.failed"), error: true, ...more });
  };

  /** "Undo": the notes back out of the trash or the archive. */
  const takeBack = async (notes: readonly CleanupNote[], from: "archive" | "delete") => {
    setBusy(true);
    refocus.current = true;
    // Every packet is tried before a failure is told.
    let wrong: unknown = null;
    for (const chunk of chunks(notes)) {
      try {
        const codes = await changeNotes(
          chunk.map(refOf),
          from === "delete" ? { kind: "restore" } : { kind: "archive", archived: false },
        );
        wrong ??= codes.find((code) => code !== null) ?? null;
        if (from === "delete") continue;
        // The archive ended the day a note was put away until (ADR 0074).
        for (const [at, note] of chunk.entries()) {
          if (codes[at] !== null || note.snooze === null) continue;
          try {
            await setNoteSnooze(refOf(note).folder, note.id, note.snooze);
          } catch (error) {
            wrong ??= error;
          }
        }
      } catch (error) {
        wrong ??= error;
      }
    }
    if (wrong === null) setStatus({ text: counted("selection.done.undo", notes.length) });
    else failed(wrong);
    setBusy(false);
    onChanged();
    again();
  };

  const act = async (mode: "archive" | "delete") => {
    if (busy || picked.length === 0) return;
    setBusy(true);
    setStatus(null);
    const done: CleanupNote[] = [];
    let left = 0;
    const undo = () => (done.length === 0 ? {} : { undo: () => void takeBack(done, mode) });
    try {
      if (!(await release(picked.map(refOf), mode))) return;
      refocus.current = true;
      for (const chunk of chunks(picked)) {
        const codes =
          mode === "delete"
            ? await cleanupDelete(chunk.map((note) => ({ ...refOf(note), version: note.version })))
            : await changeNotes(chunk.map(refOf), { kind: "archive", archived: true });
        chunk.forEach((note, at) => {
          if (codes[at] === null) done.push(note);
          else left += 1;
        });
      }
      const said = counted(
        mode === "delete" ? "selection.done.delete" : "selection.done.archive",
        done.length,
      );
      setStatus({
        text: left === 0 ? said : `${said} ${counted("cleanup.left", left)}`,
        ...undo(),
      });
    } catch (error) {
      // What went through before the failure can still be taken back.
      failed(error, undo());
    } finally {
      setBusy(false);
      setChosen(new Set());
      onChanged();
      again();
    }
  };

  const day = (ms: number | null) =>
    ms === null ? "" : new Intl.DateTimeFormat(language, { dateStyle: "medium" }).format(ms);

  const openedText = (note: CleanupNote) => {
    if (note.opened === null) return t("cleanup.notRecorded", { date: day(note.updatedAt) });
    const [year = 0, month = 1, date = 1] = note.opened.split("-").map(Number);
    return t("cleanup.opened", { date: day(new Date(year, month - 1, date, 12).getTime()) });
  };

  const row = (note: CleanupNote, meta: string, newest: boolean) => {
    const rowKey = cleanupKey(note);
    const edge: Record<string, string> = { "--note-edge": noteTone(note.color, theme).edge };
    return (
      <li key={rowKey} className="trash-row cleanup-row" style={edge}>
        <input
          id={`${ids}-${rowKey}`}
          type="checkbox"
          aria-label={t("cleanup.select", { title: note.title })}
          disabled={!writable || busy || !selectable(note)}
          checked={selectable(note) && chosen.has(rowKey)}
          onChange={(event) => {
            const next = new Set(chosen);
            if (event.target.checked) next.add(rowKey);
            else next.delete(rowKey);
            setChosen(next);
          }}
        />
        <label className="cleanup-text" htmlFor={`${ids}-${rowKey}`}>
          <span className="cleanup-title">{note.title}</span>
          <span className="cleanup-meta">
            {newest && <span className="cleanup-flag newest">{t("cleanup.newest")}</span>}
            {note.path !== null && <span>{projectLabel({ path: note.path })}</span>}
            <span>{meta}</span>
            {cleanupFlags(note, today).map((flag) => (
              <span key={flag} className="cleanup-flag">
                {t(flag)}
              </span>
            ))}
          </span>
        </label>
        <button
          type="button"
          className="secondary-button"
          aria-label={t("cleanup.openNamed", { title: note.title })}
          onClick={() => {
            onOpen(refOf(note));
          }}
        >
          {t("cleanup.open")}
        </button>
      </li>
    );
  };

  const more = (name: string, total: number) => {
    const count = shown[name] ?? PAGE;
    if (total <= count) return null;
    return (
      <button
        type="button"
        className="secondary-button cleanup-more"
        onClick={() => {
          setShown({ ...shown, [name]: count + PAGE });
        }}
      >
        {t("cleanup.more", { count: String(total - count) })}
      </button>
    );
  };

  const section = (name: "empty" | "duplicates" | "old", count: number, body: React.ReactNode) =>
    count > 0 && (
      <section className="cleanup-section" aria-labelledby={`${ids}-${name}`}>
        <h2 id={`${ids}-${name}`} className="due-heading">
          {t(`cleanup.${name}`)} <span className="cleanup-count">{count}</span>
        </h2>
        <p className="field-hint">{t(`cleanup.${name}Hint`)}</p>
        {body}
      </section>
    );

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
        <h1>{t("cleanup.title")}</h1>
      </header>
      <div className="list-wrap single-wrap cleanup">
        {load.state === "loading" && (
          <div className="notes-empty">
            <p role="status">{t("cleanup.looking")}</p>
            <button
              type="button"
              className="secondary-button"
              onClick={() => {
                stopped.current = true;
                void cleanupCancel().catch(() => null);
                setLoad({ state: "stopped" });
              }}
            >
              {t("cleanup.stop")}
            </button>
          </div>
        )}
        {(load.state === "stopped" || load.state === "failed") && (
          <div className="notes-empty" role="alert">
            <p>{t(load.state === "failed" ? "notes.loadFailed" : "cleanup.stopped")}</p>
            <button type="button" className="secondary-button" onClick={again}>
              {t("cleanup.again")}
            </button>
          </div>
        )}
        {scan !== null && (
          <>
            {scan.cut && <p className="notes-message">{t("cleanup.cut")}</p>}
            {scan.empty.length + scan.duplicates.length + scan.old.length === 0 && (
              <div className="notes-empty">
                <p>{t("cleanup.nothing")}</p>
                <button type="button" className="secondary-button" onClick={onBack}>
                  {t("notes.backToNotes")}
                </button>
              </div>
            )}
            {section(
              "empty",
              scan.empty.length,
              <>
                <ul className="trash-list">
                  {scan.empty
                    .slice(0, shown.empty ?? PAGE)
                    .map((note) => row(note, day(note.updatedAt), false))}
                </ul>
                {more("empty", scan.empty.length)}
              </>,
            )}
            {section(
              "duplicates",
              scan.duplicates.length,
              <>
                {scan.duplicates.slice(0, shown.duplicates ?? PAGE).map((group) => {
                  const first = group[0];
                  if (first === undefined) return null;
                  return (
                    <div
                      key={cleanupKey(first)}
                      className="cleanup-group"
                      role="group"
                      aria-label={t("cleanup.group", { title: first.title })}
                    >
                      <ul className="trash-list">
                        {group.map((note, at) => row(note, day(note.updatedAt), at === 0))}
                      </ul>
                      <details className="cleanup-compare">
                        <summary>{t("cleanup.compare")}</summary>
                        <div className="cleanup-previews">
                          {group.map((note) => (
                            <figure key={cleanupKey(note)}>
                              <figcaption>{note.title}</figcaption>
                              <pre tabIndex={0}>{note.preview}</pre>
                            </figure>
                          ))}
                        </div>
                      </details>
                    </div>
                  );
                })}
                {more("duplicates", scan.duplicates.length)}
              </>,
            )}
            {section(
              "old",
              scan.old.length,
              <>
                <ul className="trash-list">
                  {scan.old
                    .slice(0, shown.old ?? PAGE)
                    .map((note) => row(note, openedText(note), false))}
                </ul>
                {more("old", scan.old.length)}
              </>,
            )}
          </>
        )}
      </div>
      <footer className="cleanup-foot">
        {status !== null && (
          <p className={status.error === true ? "error-text" : undefined} role="status">
            {status.text}{" "}
            {status.undo !== undefined && (
              <button
                ref={undoButton}
                type="button"
                className="secondary-button"
                disabled={busy}
                onClick={status.undo}
              >
                {t("notes.undo")}
              </button>
            )}
          </p>
        )}
        {picked.length > 0 && (
          <div className="cleanup-actions">
            <p aria-live="polite">
              {counted("selection.count", picked.length)}
              {marked > 0 && ` · ${counted("cleanup.marked", marked)}`}
              {emptied > 0 && ` · ${t("cleanup.noCopyLeft")}`}
            </p>
            <button
              type="button"
              className="secondary-button"
              disabled={busy}
              onClick={() => void act("archive")}
            >
              {t("archive.move")}
            </button>
            <button
              type="button"
              className="primary-button"
              disabled={busy}
              onClick={() => void act("delete")}
            >
              {t("cleanup.toTrash")}
            </button>
          </div>
        )}
      </footer>
    </>
  );
}
