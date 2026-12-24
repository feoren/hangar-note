// The window's dictation: one Dictation (dictation.ts) fed by the backend, the hold key and the
// notes that register as its targets. DictationHost.tsx runs it, once per window.

import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";

import {
  cancelDictation,
  dictationPrefs,
  onDictationPrefs,
  startDictation,
  stopDictation,
  takeDictation,
} from "./api";
import {
  Dictation,
  parseLevel,
  type DictationProblem,
  type DictationView,
  type TargetProvider,
} from "./dictation";
import { KeyHold } from "./shortcuts";

export const dictation = new Dictation({
  start: startDictation,
  stop: stopDictation,
  cancel: cancelDictation,
  take: takeDictation,
});

export function useDictationView(): DictationView {
  return useSyncExternalStore(dictation.subscribe, dictation.get);
}

/** Offers a note to dictate into for as long as the component lives. */
export function useDictationTarget(provider: TargetProvider): void {
  const latest = useRef(provider);
  useEffect(() => {
    latest.current = provider;
  });
  useEffect(() => dictation.register(() => latest.current()), []);
}

/** A backend event sent to this window alone; no-op outside Tauri. */
function listenHere(event: string, handler: (payload: unknown) => void): () => void {
  let stop: (() => void) | null = null;
  let disposed = false;
  try {
    const label = getCurrentWindow().label;
    void listen(
      event,
      (got) => {
        handler(got.payload);
      },
      { target: { kind: "WebviewWindow", label } },
    )
      .then((unlisten) => {
        if (disposed) unlisten();
        else stop = unlisten;
      })
      .catch(() => undefined);
  } catch {
    // Outside Tauri (browser preview) there are no backend events.
  }
  return () => {
    disposed = true;
    stop?.();
  };
}

/** The input level while recording; only the meter re-renders for it. */
export function useDictationLevel(): number {
  const [level, setLevel] = useState(0);
  useEffect(
    () =>
      listenHere("dictation-level", (payload) => {
        setLevel(parseLevel(payload));
      }),
    [],
  );
  return level;
}

/** Keys typed into a field that is no note (search, title, settings) start nothing. */
function elsewhere(target: EventTarget | null): boolean {
  if (document.querySelector("dialog[open]") !== null) return true;
  return target instanceof Element && target.closest("input, textarea, select") !== null;
}

/**
 * Connects the window's dictation to the backend and the hold key. The key listens in the capture
 * phase: right Ctrl must also notice the keys and clicks the editor handles, since those make it
 * a shortcut. Letting go of the focus always ends a recording, so no microphone stays open in a
 * window that was left.
 */
export function useDictationWindow(): void {
  const { prefs } = useDictationView();

  useEffect(() => {
    let mounted = true;
    const read = () => {
      dictationPrefs().then(
        (stored) => {
          if (mounted) dictation.setPrefs(stored);
        },
        () => undefined,
      );
    };
    read();
    const listening = onDictationPrefs(read).catch(() => null);
    const stopOutcome = listenHere("dictation-outcome", () => {
      void dictation.collect();
    });
    const stopStopped = listenHere("dictation-stopped", (id) => {
      if (typeof id === "number") void dictation.stopped(id);
    });
    // Loaded anew: whatever the backend still records for this window belongs to nothing here.
    void cancelDictation().catch(() => undefined);
    return () => {
      mounted = false;
      stopOutcome();
      stopStopped();
      void listening.then((stop) => stop?.());
    };
  }, []);

  const { enabled, key } = prefs;
  useEffect(() => {
    if (!enabled) return;
    /** Whether the running recording is this key's: it never ends the button's. */
    let own = false;
    const hold = new KeyHold(key, {
      onStart: () => {
        own = dictation.press();
      },
      onEnd: () => {
        if (own) dictation.release();
        own = false;
      },
      onDiscard: () => {
        if (own) dictation.discard();
        own = false;
      },
    });
    const onKeyDown = (event: KeyboardEvent) => {
      if (!hold.active && elsewhere(event.target)) return;
      if (hold.keydown(event)) event.preventDefault();
    };
    const onKeyUp = (event: KeyboardEvent) => {
      if (hold.keyup(event)) event.preventDefault();
    };
    const onPointer = () => {
      hold.pointer();
    };
    const onBlur = () => {
      hold.release();
      dictation.release();
    };
    const capture = { capture: true } as const;
    window.addEventListener("keydown", onKeyDown, capture);
    window.addEventListener("keyup", onKeyUp, capture);
    window.addEventListener("pointerdown", onPointer, capture);
    window.addEventListener("wheel", onPointer, { capture: true, passive: true });
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown, capture);
      window.removeEventListener("keyup", onKeyUp, capture);
      window.removeEventListener("pointerdown", onPointer, capture);
      window.removeEventListener("wheel", onPointer, capture);
      window.removeEventListener("blur", onBlur);
      // Turned off or another key chosen while held: the microphone closes.
      hold.release();
    };
  }, [enabled, key]);
}

/** How long a short notice stays. */
const PROBLEM_MS = 6000;

export function useProblemTimeout(problem: DictationProblem | null): void {
  useEffect(() => {
    if (problem === null) return;
    const timer = window.setTimeout(() => {
      dictation.dismissProblem();
    }, PROBLEM_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [problem]);
}
