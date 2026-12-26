// "For later" (ADR 0074): the notes of the shown scopes that are away until a day, the soonest
// first. Each can be opened, brought back now or given another day. Escape goes back.

import { useEffect, useRef, useState } from "react";

import { listNotes, type NoteFolder, type NoteRow } from "./api";
import type { AppSettings } from "./appSettings";
import { noteTone } from "./colors";
import { useT, type Language } from "./i18n";
import { BackIcon } from "./icons";
import type { NoteRef } from "./notes";
import { leavesPage } from "./shortcuts";
import { isAway, snoozeDate } from "./snooze";
import { SymbolMark } from "./symbolIcons";
import { useToday } from "./useToday";

export interface LaterPageProps {
  folders: readonly NoteFolder[];
  mixed: boolean;
  language: Language;
  theme: AppSettings["theme"];
  writable: boolean;
  refresh: number;
  projectLabel: (folder: NoteFolder) => string;
  onOpen: (ref: NoteRef) => void;
  onBringBack: (ref: NoteRef, title: string) => void;
  onChangeDay: (row: NoteRow) => void;
  onBack: () => void;
}

export function LaterPage(props: LaterPageProps) {
  const { folders, mixed, language, theme, writable, refresh, projectLabel } = props;
  const { onOpen, onBringBack, onChangeDay, onBack } = props;
  const t = useT();
  const today = useToday();
  const [rows, setRows] = useState<readonly NoteRow[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const back = useRef<HTMLButtonElement>(null);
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
    let live = true;
    Promise.all(folders.map((folder) => listNotes(folder))).then(
      (lists) => {
        if (!live) return;
        setRows(lists.flat());
        setFailed(false);
      },
      () => {
        if (live) setFailed(true);
      },
    );
    return () => {
      live = false;
    };
    // `key` names the folders.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, attempt, refresh]);

  useEffect(() => {
    back.current?.focus();
  }, []);

  const away = (rows ?? [])
    .filter((row) => isAway(row.snooze, today))
    .sort((a, b) => (a.snooze?.until ?? "").localeCompare(b.snooze?.until ?? ""));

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
        <h1>{t("later.title")}</h1>
      </header>
      <div className="list-wrap single-wrap">
        {failed && (
          <div className="notes-empty" role="alert">
            <p>{t("notes.loadFailed")}</p>
            <button
              type="button"
              className="secondary-button"
              onClick={() => {
                setAttempt((n) => n + 1);
              }}
            >
              {t("notes.retry")}
            </button>
          </div>
        )}
        {!failed && rows !== null && away.length === 0 && (
          <div className="notes-empty">
            <p>{t("later.empty")}</p>
            <button type="button" className="secondary-button" onClick={onBack}>
              {t("notes.backToNotes")}
            </button>
          </div>
        )}
        <ul className="trash-list archive-list">
          {away.map((row) => {
            const ref: NoteRef = { folder: { path: row.path }, id: row.id };
            const edge: Record<string, string> = {
              "--note-edge": noteTone(row.color, theme).edge,
            };
            return (
              <li key={`${row.folderKey}\n${row.id}`} className="trash-row later-row" style={edge}>
                <button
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
                    <span>
                      {t("later.returns", {
                        date: snoozeDate(row.snooze?.until ?? today, language, today),
                      })}
                    </span>
                  </span>
                </button>
                {writable && (
                  <span className="later-actions">
                    <button
                      type="button"
                      className="secondary-button"
                      aria-label={t("later.bringBackNamed", { title: row.title })}
                      onClick={() => {
                        onBringBack(ref, row.title);
                        back.current?.focus();
                      }}
                    >
                      {t("snooze.bringBack")}
                    </button>
                    <button
                      type="button"
                      className="secondary-button"
                      aria-label={t("later.changeNamed", { title: row.title })}
                      onClick={() => {
                        onChangeDay(row);
                      }}
                    >
                      {t("later.change")}
                    </button>
                  </span>
                )}
              </li>
            );
          })}
        </ul>
      </div>
    </>
  );
}
