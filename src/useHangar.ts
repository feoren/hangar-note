// What the notes area and a sticky note know of Hangar for "Send to Hangar": whether it is
// installed (asked at the start and whenever a menu opens, so the item comes and goes without a
// restart) and which notes wait there as cards (asked at the start and on every
// `hangar-waiting-changed`). The logic of what to show lives in hangarSend.ts. For the notes area
// also which sticky notes are hidden now because another project is active in Hangar (ADR 0028).

import { useCallback, useEffect, useRef, useState } from "react";

import {
  hangarInstalled,
  hangarWaiting,
  hiddenStickies,
  onHangarWaitingChanged,
  onStickyHiddenChanged,
  type HangarWaiting,
  type HiddenSticky,
} from "./api";
import { withWaiting } from "./hangarSend";

/**
 * Whether Hangar is installed. `refresh` asks again; the answer before it stays shown meanwhile,
 * so an open menu does not flicker. A failed question keeps the last answer (at first: not
 * installed): it says nothing about Hangar, and what hangs on it must not vanish.
 */
export function useHangarInstalled(): { installed: boolean; refresh: () => void } {
  const [installed, setInstalled] = useState(false);
  const asked = useRef(0);
  const refresh = useCallback(() => {
    const ask = ++asked.current;
    void hangarInstalled()
      .then((answer) => {
        // Only the latest question counts: an older, slower answer may be out of date.
        if (ask === asked.current) setInstalled(answer);
      })
      .catch(() => null);
  }, []);
  useEffect(() => {
    refresh();
  }, [refresh]);
  return { installed, refresh };
}

/**
 * The notes waiting in Hangar. `add` shows a note as waiting at once after Hangar took it; the
 * next answer of the backend replaces the whole list, so it also takes one away.
 */
export function useHangarWaiting(): {
  waiting: readonly HangarWaiting[];
  add: (note: HangarWaiting) => void;
} {
  const [waiting, setWaiting] = useState<readonly HangarWaiting[]>([]);
  const asked = useRef(0);
  useEffect(() => {
    let live = true;
    const load = () => {
      const ask = ++asked.current;
      void hangarWaiting()
        .then((list) => {
          if (live && ask === asked.current) setWaiting(list);
        })
        .catch(() => null);
    };
    load();
    const listening = onHangarWaitingChanged(load).catch(() => null);
    return () => {
      live = false;
      void listening.then((stop) => stop?.());
    };
  }, []);
  const add = useCallback((note: HangarWaiting) => {
    // An answer asked for before Hangar took the note would not know of it yet.
    asked.current += 1;
    setWaiting((old) => withWaiting(old, note));
  }, []);
  return { waiting, add };
}

/**
 * The notes whose sticky note is hidden now because another project is active in Hangar
 * (ADR 0028): asked at the start and on every `sticky-hidden-changed`. A backend without the
 * command answers an error: none hidden.
 */
export function useHiddenStickies(): readonly HiddenSticky[] {
  const [hidden, setHidden] = useState<readonly HiddenSticky[]>([]);
  const asked = useRef(0);
  useEffect(() => {
    let live = true;
    const load = () => {
      const ask = ++asked.current;
      void hiddenStickies()
        .then((list) => {
          if (live && ask === asked.current) setHidden(list);
        })
        .catch(() => null);
    };
    load();
    const listening = onStickyHiddenChanged(load).catch(() => null);
    return () => {
      live = false;
      void listening.then((stop) => stop?.());
    };
  }, []);
  return hidden;
}
