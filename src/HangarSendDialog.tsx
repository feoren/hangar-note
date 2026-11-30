// "Send to Hangar": a small modal dialog (the native <dialog>: Escape closes it and the focus stays
// inside) with the agent sessions running in Hangar. A click on a session sends the note, which
// then waits there as a card; the dialog closes and the note says "Waiting in Hangar". Anything
// else is one calm line: Hangar not running, busy, no session, or why the note did not go. The
// list follows `hangar-sessions-changed` while the dialog is open. The caller saves the note
// first, since Hangar gets the note as it is saved. It fits a sticky note of the smallest size
// and scrolls there. What it says comes from hangarSend.ts.

import { useCallback, useEffect, useId, useRef, useState } from "react";

import {
  hangarSessions,
  onHangarSessionsChanged,
  type HangarSendResult,
  type HangarSession,
  type HangarSessions,
} from "./api";
import {
  canRetry,
  HANGAR_STATE_TEXTS,
  HANGAR_UNAVAILABLE_TEXTS,
  sendErrorText,
  sendResultText,
  sessionLabel,
  type HangarText,
} from "./hangarSend";
import type { Translate } from "./i18n";
import { CloseIcon } from "./icons";
import { menuStep } from "./menuKeys";

interface Props {
  t: Translate;
  /** Sends the saved note to the session `id`; the answer as the backend gave it. */
  send: (id: number) => Promise<HangarSendResult>;
  /** Hangar took the note; the caller closes the dialog and shows it as waiting. */
  onSent: (session: HangarSession) => void;
  onClose: () => void;
  /** Where the focus goes when the element that had it before is gone (a closed menu's item). */
  returnFocus?: () => HTMLElement | null;
}

type Sessions = { status: "loading" } | HangarSessions;

const ROWS = "button.to-hangar-session";

export function HangarSendDialog({ t, send, onSent, onClose, returnFocus }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const titleId = useId();
  const [sessions, setSessions] = useState<Sessions>({ status: "loading" });
  /** The session the note is on its way to; every row waits meanwhile. */
  const [sending, setSending] = useState<number | null>(null);
  const [problem, setProblem] = useState<HangarText | null>(null);
  const asked = useRef(0);
  const live = useRef(true);
  /** The focus moved onto the first session once; later lists leave it where it is. */
  const focusedList = useRef(false);
  const returnRef = useRef(returnFocus);
  useEffect(() => {
    returnRef.current = returnFocus;
  });

  const load = useCallback(() => {
    const ask = ++asked.current;
    void hangarSessions()
      .catch((): HangarSessions => ({ status: "refused" }))
      .then((answer) => {
        if (live.current && ask === asked.current) setSessions(answer);
      });
  }, []);

  useEffect(() => {
    live.current = true;
    load();
    const listening = onHangarSessionsChanged(load).catch(() => null);
    return () => {
      live.current = false;
      void listening.then((stop) => stop?.());
    };
  }, [load]);

  useEffect(() => {
    const element = dialog.current;
    if (element === null) return;
    const before = document.activeElement;
    if (typeof element.showModal === "function" && !element.open) element.showModal();
    return () => {
      const back =
        before instanceof HTMLElement && before.isConnected && before !== document.body
          ? before
          : (returnRef.current?.() ?? null);
      back?.focus();
    };
  }, []);

  // The first list takes the focus onto its first session, so Enter sends at once.
  const count = sessions.status === "ok" ? sessions.sessions.length : 0;
  useEffect(() => {
    if (focusedList.current || count === 0) return;
    focusedList.current = true;
    list.current?.querySelector<HTMLElement>(ROWS)?.focus();
  }, [count]);

  const choose = async (session: HangarSession) => {
    if (sending !== null) return;
    setSending(session.id);
    setProblem(null);
    let answer: HangarSendResult;
    try {
      answer = await send(session.id);
    } catch (error) {
      if (live.current) {
        setSending(null);
        setProblem(sendErrorText(error));
      }
      return;
    }
    if (!live.current) return;
    setSending(null);
    const text = sendResultText(answer);
    if (text === null) {
      onSent(session);
      return;
    }
    setProblem(text);
    // The session ended meanwhile: the list as it is now.
    if (answer.result === "gone") load();
  };

  const onListKey = (event: React.KeyboardEvent<HTMLUListElement>) => {
    const rows = Array.from(event.currentTarget.querySelectorAll<HTMLElement>(ROWS));
    const next = menuStep(
      event.key,
      rows.findIndex((row) => row === document.activeElement),
      rows.length,
    );
    if (next === null) return;
    event.preventDefault();
    rows[next]?.focus();
  };

  return (
    <dialog
      ref={dialog}
      className="to-hangar-dialog"
      aria-labelledby={titleId}
      aria-busy={sending !== null}
      onClose={onClose}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onKeyDown={(event) => {
        // Escape closes this dialog only, not the note or the sheet behind it.
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        onClose();
      }}
      onClick={(event) => {
        // A click on the backdrop (outside the box) closes it.
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className="to-hangar-box">
        <header className="to-hangar-head">
          <h2 id={titleId}>{t("hangar.send")}</h2>
          <button
            type="button"
            className="icon-button"
            aria-label={t("notes.closeSheet")}
            title={t("notes.closeSheet")}
            onClick={onClose}
          >
            <CloseIcon />
          </button>
        </header>

        {sessions.status === "loading" && (
          <p className="to-hangar-line muted" role="status">
            {t("hangar.loading")}
          </p>
        )}

        {sessions.status !== "loading" && sessions.status !== "ok" && (
          <div className="to-hangar-line" role="status">
            <p>{t(HANGAR_UNAVAILABLE_TEXTS[sessions.status])}</p>
            {canRetry(sessions.status) && (
              <button type="button" className="secondary-button" onClick={load}>
                {t("notes.retry")}
              </button>
            )}
          </div>
        )}

        {sessions.status === "ok" && sessions.sessions.length === 0 && (
          <p className="to-hangar-line" role="status">
            {t("hangar.noSessions")}
          </p>
        )}

        {sessions.status === "ok" && sessions.sessions.length > 0 && (
          <>
            <p className="to-hangar-hint muted">{t("hangar.hint")}</p>
            <ul
              ref={list}
              className="to-hangar-sessions"
              aria-label={t("hangar.sessions")}
              onKeyDown={onListKey}
            >
              {sessions.sessions.map((session) => (
                <SessionRow
                  key={session.id}
                  t={t}
                  session={session}
                  sending={sending}
                  onChoose={() => void choose(session)}
                />
              ))}
            </ul>
          </>
        )}

        {/* Always there, so a screen reader hears the line when it comes. */}
        <div className="to-hangar-problem" role="status">
          {problem !== null && <p>{t(problem.key, problem.params)}</p>}
        </div>
      </div>
    </dialog>
  );
}

function SessionRow({
  t,
  session,
  sending,
  onChoose,
}: {
  t: Translate;
  session: HangarSession;
  sending: number | null;
  onChoose: () => void;
}) {
  const { name, program, folder } = sessionLabel(session);
  const busy = sending === session.id;
  const details = [program, folder].filter((part): part is string => part !== null);
  return (
    <li>
      <button
        type="button"
        className={session.active ? "to-hangar-session active" : "to-hangar-session"}
        // Not `disabled`: a disabled button loses the focus, and the keyboard with it.
        aria-disabled={sending !== null}
        title={[name, ...details].join("\n")}
        onClick={onChoose}
      >
        <span className="to-hangar-session-name">{name}</span>
        <span className="to-hangar-session-meta">
          <span className={`to-hangar-state state-${session.state}`}>
            {busy ? t("hangar.sending") : t(HANGAR_STATE_TEXTS[session.state])}
          </span>
          {details.map((part, index) => (
            <span key={index} className="to-hangar-session-detail">
              <span aria-hidden="true"> · </span>
              {part}
            </span>
          ))}
        </span>
      </button>
    </li>
  );
}
