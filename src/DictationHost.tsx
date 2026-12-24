// Dictation of one window (ADR 0049), beside its view: the hold key, the indicator over the note
// while it records or recognizes, a short notice when it could not, and a text kept for copying
// when its note was gone.

import { useEffect, useRef, useState } from "react";

import { copyText } from "./clipboard";
import type { DictationProblem } from "./dictation";
import { useT, type MessageKey } from "./i18n";
import { guardSecret, secretCopy } from "./lockedCopy";
import {
  dictation,
  useDictationLevel,
  useDictationView,
  useDictationWindow,
  useProblemTimeout,
} from "./useDictation";

const PROBLEM_TEXT: Record<DictationProblem, MessageKey> = {
  notInstalled: "dictation.setUp",
  noMicrophone: "dictation.noMicrophone",
  permissionDenied: "dictation.permissionDenied",
  microphone: "dictation.microphoneFailed",
  recognition: "dictation.failed",
  busy: "dictation.busy",
  unsupported: "dictation.unsupported",
};

function Level() {
  const level = useDictationLevel();
  return (
    <span className="dictation-level" aria-hidden="true">
      <span style={{ transform: `scaleX(${String(Math.max(0.04, level))})` }} />
    </span>
  );
}

/**
 * Above the bottom edge of the note's text, where it covers no title and rarely any words; the
 * window's top without one.
 */
function place(anchor: Element | null): React.CSSProperties {
  const box = anchor?.getBoundingClientRect();
  if (box === undefined || box.width === 0) return {};
  const bottom = Math.min(box.bottom, window.innerHeight);
  return { top: Math.max(box.top + 8, bottom - 40), left: box.left + box.width / 2 };
}

export function DictationHost() {
  useDictationWindow();
  const { mode, anchor, problem, kept } = useDictationView();
  useProblemTimeout(problem);
  const t = useT();
  return (
    <>
      {/* Always there, so a screen reader hears each change. */}
      <div className="dictation-live" role="status" style={place(anchor)}>
        {mode === "recording" && (
          <span className="dictation-indicator recording">
            <span className="dictation-dot" aria-hidden="true" />
            <span>{t("dictation.recording")}</span>
            <Level />
          </span>
        )}
        {mode === "transcribing" && (
          <span className="dictation-indicator">
            <span className="dictation-spinner" aria-hidden="true" />
            <span>{t("dictation.transcribing")}</span>
            <button
              type="button"
              className="dictation-cancel"
              // The focus stays in the note.
              onMouseDown={(event) => {
                event.preventDefault();
              }}
              onClick={() => {
                dictation.discard();
              }}
            >
              {t("dictation.cancel")}
            </button>
          </span>
        )}
        {mode === "idle" && problem !== null && (
          <span className="dictation-indicator problem">{t(PROBLEM_TEXT[problem])}</span>
        )}
      </div>
      {kept !== null && <Kept text={kept} />}
    </>
  );
}

/** Words whose note was gone. Beside open locked notes they are copied the way of those. */
function Kept({ text }: { text: string }) {
  const t = useT();
  const box = useRef<HTMLDivElement>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => (box.current === null ? undefined : guardSecret(box.current, secretCopy)), []);
  return (
    <div ref={box} className="dictation-kept" role="alert">
      <p>{t("dictation.kept")}</p>
      <p className="dictation-kept-text">{text}</p>
      {failed && <p className="error-text">{t("error.clipboard")}</p>}
      <div>
        <button
          type="button"
          className="secondary-button"
          onClick={() => {
            setFailed(false);
            void (secretCopy() ?? copyText)(text).then((copied) => {
              if (copied) dictation.dismissKept();
              else setFailed(true);
            });
          }}
        >
          {t("dictation.copy")}
        </button>
        <button
          type="button"
          className="secondary-button"
          onClick={() => {
            dictation.dismissKept();
          }}
        >
          {t("dictation.discard")}
        </button>
      </div>
    </div>
  );
}
