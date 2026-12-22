// The text size from the keyboard and the wheel, and the chosen font and size on the page
// (ADR 0042). One per window, beside its view (main.tsx). The percentage shows for a moment after
// a change made here, and screen readers hear it.

import { useCallback, useEffect, useRef, useState } from "react";

import { setNoteTextSize, type NoteFont } from "./api";
import { useT, type Language } from "./i18n";
import { applyNoteTextStyle } from "./noteTextStyle";
import { currentPlatform, matchTextSizeShortcut } from "./shortcuts";
import { formatTextSize, stepSize, TEXT_SIZE_DEFAULT, wheelSteps } from "./textSize";

/** Where Ctrl+wheel changes the size: over a note's text, its preview included. */
const NOTE_TEXT = ".cm-editor, .note-preview, .note-page, .note > .note-body";
/** How long the percentage stays. */
const SHOWN_MS = 1200;

interface Props {
  font: NoteFont | undefined;
  size: number | undefined;
  language: Language;
  /** The size as the backend took it. */
  onSaved: (size: number) => void;
}

export function NoteTextControls({ font, size = TEXT_SIZE_DEFAULT, language, onSaved }: Props) {
  const t = useT();
  /** The size asked for and not yet answered: the next step counts from it. */
  const [wanted, setWanted] = useState<number | null>(null);
  const [shown, setShown] = useState<number | null>(null);
  const current = useRef(size);
  const pending = useRef<number | null>(null);
  const hide = useRef(0);
  const applied = wanted ?? size;

  useEffect(() => {
    current.current = pending.current ?? size;
  }, [size]);

  useEffect(() => {
    applyNoteTextStyle(document, font, applied);
  }, [font, applied]);

  const change = useCallback(
    (next: number) => {
      // Said at the ends too, so a key never seems dead.
      setShown(next);
      window.clearTimeout(hide.current);
      hide.current = window.setTimeout(() => {
        setShown(null);
      }, SHOWN_MS);
      if (next === current.current) return;
      current.current = next;
      pending.current = next;
      setWanted(next);
      const done = () => {
        if (pending.current !== next) return;
        pending.current = null;
        setWanted(null);
      };
      setNoteTextSize(next).then(
        (saved) => {
          if (pending.current === next) onSaved(saved);
          done();
        },
        () => {
          done();
          setShown(null);
        },
      );
    },
    [onSaved],
  );

  useEffect(() => {
    const platform = currentPlatform();
    const turn = wheelSteps();
    const onKey = (event: KeyboardEvent) => {
      const key = matchTextSizeShortcut(event, platform);
      if (key === null) return;
      event.preventDefault();
      event.stopPropagation();
      change(
        key === "reset" ? TEXT_SIZE_DEFAULT : stepSize(current.current, key === "larger" ? 1 : -1),
      );
    };
    const onWheel = (event: WheelEvent) => {
      if (!(event.ctrlKey || (platform === "mac" && event.metaKey))) return;
      // Never the WebView's own zoom, which would enlarge the whole window.
      event.preventDefault();
      if (!(event.target instanceof Element) || !event.target.closest(NOTE_TEXT)) return;
      const step = turn(event.deltaY, event.deltaMode, event.timeStamp);
      if (step !== 0) change(stepSize(current.current, step));
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("wheel", onWheel, { passive: false, capture: true });
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("wheel", onWheel, { capture: true });
    };
  }, [change]);

  useEffect(
    () => () => {
      window.clearTimeout(hide.current);
    },
    [],
  );

  return (
    <div className="text-size-note" role="status">
      {shown === null ? null : (
        <span>
          {t("textSize.shown", {
            percent: formatTextSize(shown, language),
          })}
        </span>
      )}
    </div>
  );
}
