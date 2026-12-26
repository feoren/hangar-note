// "Earlier versions" of one note (ADR 0019): the versions Hangar Note kept, newest first, each
// with its time (relative and in full), why it was kept when that is not the usual, and its first
// line. The chosen one shows read only, as it differs from the note now: lines that come back are
// marked, lines that would go are struck through, long unchanged runs folded. One button brings
// it back; the text now is kept as a version first, so that can be undone the same way. A note on
// the desktop is restored after it left the desktop (its sticky note is its only editor), read
// only nothing is restored; both say why. Escape goes back, wherever the focus is, as in the trash.
//
// The page serves a shared project note too (ADR 0023), from its own source: its versions are
// sealed files opened in memory by the backend. A team's rows carry no line (each would cost
// Hangar a call), and a team version Hangar marks as sealed with an old key it never learned is
// shown with Hangar's mark but never brought back. A shared note on the desktop says that its
// sticky note has to close first, since the notes area cannot take it off the desktop.

import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from "react";

import { listVersions, readVersion } from "./api";
import { relativeTime } from "./format";
import { useT } from "./i18n";
import { BackIcon } from "./icons";
import { plainExcerpt } from "./noteText";
import type { NoteRef } from "./notes";
import {
  diffCounts,
  foldUnchanged,
  kindLabel,
  lineDiff,
  shownVersions,
  versionStamp,
  type DiffItem,
  type NoteVersions,
  type VersionRow,
  type VersionText,
} from "./versions";
import { leavesPage } from "./shortcuts";

/** Unchanged lines kept on each side of a change. */
const CONTEXT_LINES = 3;

/** What bringing a version back came to: done (the page closes), changed meanwhile, or failed. */
export type RestoreResult = "done" | "changed" | "failed";

/** Where the page gets a note's versions: a private note's or a shared note's. */
export interface VersionsSource {
  /** Names the note; another key loads the page anew. */
  key: string;
  list: () => Promise<NoteVersions>;
  read: (version: string) => Promise<VersionText>;
}

/** The versions of a private note (ADR 0019). */
export function privateVersions(target: NoteRef): VersionsSource {
  return {
    key: `${target.folder.path ?? ""}\n${target.id}`,
    list: () => listVersions(target.folder, target.id),
    read: (version) =>
      readVersion(target.folder, target.id, version).then((text) => ({ text, oldKey: false })),
  };
}

export interface VersionsPageProps {
  source: VersionsSource;
  language: string;
  now: number;
  writable: boolean;
  onRestore: (row: VersionRow, expected: string) => Promise<RestoreResult>;
  /**
   * Takes the note off the desktop; `true` once it is back in the notes area. `null` where the
   * notes area cannot (a shared note: its sticky note closes on the desktop).
   */
  onFromDesktop: (() => Promise<boolean>) | null;
  onBack: () => void;
  /** At the end of the page's head. */
  headEnd?: ReactNode;
}

type Load = { state: "loading" } | { state: "failed" } | { state: "ready"; data: NoteVersions };
type Text = { state: "loading" } | { state: "failed" } | ({ state: "ready" } & VersionText);

export function VersionsPage(props: VersionsPageProps) {
  const { source, language, now, writable, onRestore, onFromDesktop, onBack, headEnd } = props;
  const t = useT();
  const ids = useId();
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const [attempt, setAttempt] = useState(0);
  const [chosen, setChosen] = useState<string | null>(null);
  /** The text read for a version, by its ID: one read for another version counts as loading. */
  const [read, setRead] = useState<{ id: string; text: Text } | null>(null);
  const [busy, setBusy] = useState(false);
  const back = useRef<HTMLButtonElement>(null);
  const retryButton = useRef<HTMLButtonElement>(null);
  const targetKey = source.key;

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
    source
      .list()
      .then((data) => {
        if (!live) return;
        setLoad({ state: "ready", data });
        // The newest stays chosen when it is still there, else the newest of the fresh list.
        setChosen((old) => {
          const rows = shownVersions(data.versions);
          return rows.some((row) => row.id === old) ? old : (rows[0]?.id ?? null);
        });
      })
      .catch(() => {
        if (live) setLoad({ state: "failed" });
      });
    return () => {
      live = false;
    };
    // `targetKey` names the note.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [targetKey, attempt]);

  useEffect(() => {
    if (chosen === null) return;
    let live = true;
    source
      .read(chosen)
      .then((value) => {
        if (live) setRead({ id: chosen, text: { state: "ready", ...value } });
      })
      .catch(() => {
        if (live) setRead({ id: chosen, text: { state: "failed" } });
      });
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [targetKey, chosen]);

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

  const data = load.state === "ready" ? load.data : null;
  const rows = data === null ? [] : shownVersions(data.versions);
  const row = rows.find((each) => each.id === chosen) ?? null;
  const text: Text = read !== null && read.id === chosen ? read.text : { state: "loading" };

  const restore = () => {
    if (data === null || row === null || busy) return;
    setBusy(true);
    void onRestore(row, data.version).then((result) => {
      setBusy(false);
      // Changed meanwhile: the page shows the note as it is now.
      if (result === "changed") retry();
    });
  };

  const fromDesktop = () => {
    if (busy || onFromDesktop === null) return;
    setBusy(true);
    void onFromDesktop().then((moved) => {
      setBusy(false);
      if (moved) retry();
    });
  };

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
        <h1>{t("versions.title")}</h1>
        {headEnd}
      </header>
      <div className="list-wrap single-wrap versions-wrap" aria-busy={load.state === "loading"}>
        {data !== null && <p className="tasks-scope versions-of">{data.title}</p>}
        {data !== null && !data.enabled && <p className="notes-message">{t("versions.off")}</p>}
        {load.state === "failed" && (
          <div className="notes-empty" role="alert">
            <p>{t("versions.failed")}</p>
            <button ref={retryButton} type="button" className="secondary-button" onClick={retry}>
              {t("notes.retry")}
            </button>
          </div>
        )}
        {data !== null && rows.length === 0 && (
          <div className="notes-empty">
            <p>{t("versions.empty")}</p>
            <button type="button" className="secondary-button" onClick={onBack}>
              {t("notes.backToNotes")}
            </button>
          </div>
        )}
        {data !== null && rows.length > 0 && (
          <div className="versions-layout">
            <ul className="versions-list" aria-label={t("versions.title")}>
              {rows.map((each) => {
                const mark = kindLabel(each.kind);
                const stamp = versionStamp(each.at, language);
                return (
                  <li key={each.id}>
                    <button
                      type="button"
                      className={each.id === chosen ? "version-row on" : "version-row"}
                      aria-current={each.id === chosen ? "true" : undefined}
                      onClick={() => {
                        setChosen(each.id);
                      }}
                    >
                      <span className="version-when">
                        <span className="version-ago">{relativeTime(each.at, now, language)}</span>
                        <span className="version-stamp">{stamp}</span>
                      </span>
                      {mark !== null && <span className="version-kind">{t(mark)}</span>}
                      {each.preview !== null && (
                        <span className="version-preview">
                          {plainExcerpt(each.preview, "") === ""
                            ? t("versions.blank")
                            : plainExcerpt(each.preview, "")}
                        </span>
                      )}
                    </button>
                  </li>
                );
              })}
            </ul>
            {row !== null && (
              <section
                className="versions-preview"
                aria-labelledby={`${ids}-head`}
                aria-busy={text.state === "loading"}
              >
                <h2 id={`${ids}-head`} className="versions-preview-head">
                  {t("versions.from", { time: versionStamp(row.at, language) })}
                </h2>
                <VersionView now={data.text} text={text} />
                <div className="versions-actions">
                  {writable && !data.onDesktop && !(text.state === "ready" && text.oldKey) && (
                    <>
                      <button
                        type="button"
                        className="primary-button"
                        disabled={busy || !data.enabled || text.state !== "ready"}
                        onClick={restore}
                      >
                        {t("versions.restore")}
                      </button>
                      <p className="field-hint">
                        {data.enabled ? t("versions.restoreHint") : t("versions.offError")}
                      </p>
                    </>
                  )}
                  {writable && data.onDesktop && onFromDesktop === null && (
                    <p className="field-hint">{t("versions.onDesktopShared")}</p>
                  )}
                  {writable && data.onDesktop && onFromDesktop !== null && (
                    <>
                      <p className="field-hint">{t("versions.onDesktop")}</p>
                      <button
                        type="button"
                        className="secondary-button"
                        disabled={busy}
                        onClick={fromDesktop}
                      >
                        {t("notes.backFromDesktop")}
                      </button>
                    </>
                  )}
                  {!writable && <p className="field-hint">{t("versions.readOnly")}</p>}
                </div>
              </section>
            )}
          </div>
        )}
      </div>
    </>
  );
}

/** The chosen version, read only, as it differs from the note now. */
function VersionView({ now, text }: { now: string; text: Text }) {
  const t = useT();
  if (text.state === "loading") return <div className="versions-text" />;
  if (text.state === "failed") {
    return <p className="notes-message error-text">{t("versions.readFailed")}</p>;
  }
  // A team version under an old key Hangar never learned: why it can be looked at only, in the
  // quiet line the note's page uses for Hangar's mark.
  const oldKey = text.oldKey ? <p className="shared-old-key-line">{t("versions.oldKey")}</p> : null;
  const diff = lineDiff(now, text.text);
  if (diff === null) {
    return (
      <>
        {oldKey}
        <p className="field-hint">{t("versions.noDiff")}</p>
        <pre className="versions-text">{text.text}</pre>
      </>
    );
  }
  const counts = diffCounts(diff);
  const items: DiffItem[] = foldUnchanged(diff, CONTEXT_LINES);
  return (
    <>
      {oldKey}
      <p className="versions-legend">
        {counts.back === 0 && counts.gone === 0 ? (
          <span>{t("versions.sameText")}</span>
        ) : (
          <>
            <span className="legend-back">
              {t("versions.backCount", { count: String(counts.back) })}
            </span>
            <span className="legend-gone">
              {t("versions.goneCount", { count: String(counts.gone) })}
            </span>
          </>
        )}
      </p>
      <div className="versions-text" role="document">
        {items.map((item, index) => {
          const key = String(index);
          switch (item.kind) {
            case "fold":
              return (
                <p key={key} className="diff-fold">
                  {t("versions.unchanged", { count: String(item.count) })}
                </p>
              );
            case "back":
              return (
                <ins key={key} className="diff-line diff-back">
                  {item.text === "" ? " " : item.text}
                </ins>
              );
            case "gone":
              return (
                <del key={key} className="diff-line diff-gone">
                  {item.text === "" ? " " : item.text}
                </del>
              );
            case "same":
              return (
                <span key={key} className="diff-line">
                  {item.text === "" ? " " : item.text}
                </span>
              );
          }
        })}
      </div>
    </>
  );
}
