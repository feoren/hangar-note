// A sticky note rolled up to its title bar (ADR 0034), shared by the private and the shared note
// window: the double click that rolls it, the rule for when it must show in full anyway, and the
// request to the backend with what can go wrong on the way. The window itself is the backend's
// (windows.rs); this keeps the view's state in step with it.

import { useCallback, useEffect, useRef, useState } from "react";

import type { MessageKey } from "./i18n";

/** What the backend answers to a roll request (`windows::RollAnswer`). */
export interface RollAnswer {
  /** How the window stands now. */
  rolledUp: boolean;
  /** Whether the state is stored; false only for a note that was rolled out anyway. */
  saved: boolean;
}

/** A roll answer as the backend sends it, `null` for anything else. */
export function parseRollAnswer(value: unknown): RollAnswer | null {
  if (typeof value !== "object" || value === null) return null;
  if (!("rolledUp" in value) || !("saved" in value)) return null;
  const { rolledUp, saved } = value;
  return typeof rolledUp === "boolean" && typeof saved === "boolean" ? { rolledUp, saved } : null;
}

/** What the person is told after a roll that did not go as asked. */
export type RollNotice = "failed" | "notSaved";

/** The sentence for a notice (`note.rollFailed`, `note.rollNotSaved` in every language). */
export function noticeKey(notice: RollNotice): MessageKey {
  return notice === "failed" ? "note.rollFailed" : "note.rollNotSaved";
}

/** The parts of a mouse press the double click rule looks at. */
interface Press {
  button: number;
  detail: number;
  target: EventTarget | null;
}

/**
 * Whether a press is the second click of a double click on the header's own surface: the header,
 * its title and its filler carry `data-tauri-drag-region`, its buttons and the Drive sign do not,
 * so a double click on them never rolls the note. Tauri's own drag script answers the same
 * double click with "maximize", which a sticky window refuses (it is not maximizable), so the
 * two never both act.
 */
export function isRollGesture(press: Press): boolean {
  return (
    press.button === 0 &&
    press.detail === 2 &&
    press.target instanceof Element &&
    press.target.hasAttribute("data-tauri-drag-region")
  );
}

/** What can keep the text or its state from view: a rolled-up note shows in full while one is on. */
export interface Trouble {
  saveFailed: boolean;
  tooLarge: boolean;
  /** The file changed outside, or the person is asked about it. */
  conflict: boolean;
  /** Closing was refused because the text is not saved. */
  stuck: boolean;
  /** The note's file was deleted outside. */
  gone: boolean;
  /** The note could not be read at all: its window says so in a line. */
  loadFailed: boolean;
}

/** Whether any of it is on: a note's notices are all hidden while it is rolled up. */
export function hasTrouble(trouble: Trouble): boolean {
  return (
    trouble.saveFailed ||
    trouble.tooLarge ||
    trouble.conflict ||
    trouble.stuck ||
    trouble.gone ||
    trouble.loadFailed
  );
}

/** How long the window's state may take before it counts as unknown. */
export const QUERY_DEADLINE_MS = 1500;

interface Options {
  /** Asks the backend; throws when it refuses. */
  ask: (rolledUp: boolean) => Promise<RollAnswer>;
  /**
   * Asks the backend how the window stands now. The window's own state, kept apart from the
   * note and its look, so it is known even when reading the note failed.
   */
  query: () => Promise<boolean>;
  /** Saves what is typed; false when that failed. */
  flush: () => Promise<boolean>;
  /** A notice is on that a rolled-up note would hide (`hasTrouble`). */
  trouble: boolean;
  /** The person rolled the note up (true) or out (false): the view is drawn, move the focus. */
  onRolled: (rolledUp: boolean) => void;
}

/**
 * The roll state and request of a note window. The state is the window's, asked from the backend
 * when the view starts and changed only by the backend's answers, never by reading a note or a
 * look. Rolling up first saves the text and stays open when that fails (the save's own line says
 * why); a refusal of the backend, which keeps the window as it was, becomes the notice "failed".
 * A note that is rolled up while a notice is on rolls out by itself, so no error stays hidden.
 */
export function useRollUp({ ask, query, flush, trouble, onRolled }: Options) {
  const [rolledUp, setRolledUp] = useState(false);
  const [notice, setNotice] = useState<RollNotice | null>(null);
  /**
   * What is known of the window's state: "pending" until the start's answer, then "known", or
   * "unknown" when the question failed or stayed unanswered for `QUERY_DEADLINE_MS`.
   */
  const [knowledge, setKnowledge] = useState<"pending" | "known" | "unknown">("pending");
  const busy = useRef(false);
  /**
   * The backend has answered a roll request: from then on its answers to those are the truth, and
   * the start's answer, which may arrive late, must not overwrite them. A request that failed
   * (the save, a refusal) answers nothing and leaves the start's answer in place.
   */
  const answered = useRef(false);
  const focusAfter = useRef(false);
  useEffect(() => {
    let cancelled = false;
    const deadline = window.setTimeout(() => {
      setKnowledge((now) => (now === "pending" ? "unknown" : now));
    }, QUERY_DEADLINE_MS);
    query()
      .then((rolled) => {
        if (cancelled || answered.current) return;
        setRolledUp(rolled);
        setKnowledge("known");
      })
      .catch(() => {
        if (!cancelled) setKnowledge((now) => (now === "pending" ? "unknown" : now));
      });
    return () => {
      cancelled = true;
      window.clearTimeout(deadline);
    };
  }, [query]);
  const roll = useCallback(
    async (rolled: boolean) => {
      if (busy.current) return;
      busy.current = true;
      setNotice(null);
      try {
        if (rolled && !(await flush())) return;
        const answer = await ask(rolled);
        answered.current = true;
        focusAfter.current = true;
        setRolledUp(answer.rolledUp);
        setKnowledge("known");
        if (!answer.saved) setNotice("notSaved");
      } catch {
        setNotice("failed");
      } finally {
        busy.current = false;
      }
    },
    [ask, flush],
  );
  const latest = useRef({ roll, onRolled });
  useEffect(() => {
    latest.current = { roll, onRolled };
  });
  useEffect(() => {
    if (!focusAfter.current) return;
    focusAfter.current = false;
    latest.current.onRolled(rolledUp);
  }, [rolledUp]);
  // A note rolled up, or of unknown state (its window may be rolled up without the view knowing),
  // rolls out while a notice is on. Rolling out an open window changes nothing (the backend's
  // `RollPlan::Nothing`), so asking in doubt is safe.
  useEffect(() => {
    if (trouble && (rolledUp || knowledge === "unknown")) void latest.current.roll(false);
  }, [rolledUp, trouble, knowledge]);
  /** Asks the window's state again, which the backend changed (another tab's, ADR 0043). */
  const refresh = useCallback(() => {
    query()
      .then((rolled) => {
        answered.current = true;
        setRolledUp(rolled);
        setKnowledge("known");
      })
      .catch(() => null);
  }, [query]);
  return { rolledUp, notice, roll, refresh };
}
