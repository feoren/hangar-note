// The look while a locked note is open (ADR 0053): paper opens a note only by choice
// (paperSheet.ts), so an open one is saved and closed before paper is drawn. One that cannot be
// saved stays open, and the look stays with it. Of the locked notes only whether one is open comes
// in here, never which one.

import { useEffect, useState, useSyncExternalStore } from "react";

import type { LockedArea } from "./lockedArea";
import type { Look } from "./looks";
import { lookToHold, opensOnlyByChoice } from "./paperSheet";

interface LockedLook {
  /** The look to go on drawing instead of the settings' one; `null` when nothing is in the way. */
  held: Look | null;
  /** Before `next` is stored: `true` once no locked note is in its way. */
  makeWay: (next: Look) => Promise<boolean> | true;
}

/** `wanted`: the look the settings name, `null` until they were read. */
export function useLockedLook(area: LockedArea, wanted: Look | null): LockedLook {
  const open = useSyncExternalStore(area.subscribe, () => area.get().opened !== null);
  const [seen, setSeen] = useState(wanted);
  const [held, setHeld] = useState<Look | null>(null);
  if (seen !== wanted) {
    setSeen(wanted);
    setHeld(lookToHold(held ?? seen, wanted, open));
  } else if (held !== null && !open) setHeld(null);

  // The settings changed elsewhere: the same way out. Not saved, the look stays held until the
  // note is closed after all. Not right in the effect: closing draws anew at once (flushSync), which
  // React refuses there.
  useEffect(() => {
    if (held === null) return;
    let live = true;
    void Promise.resolve().then(() => {
      if (live) void area.closeNote();
    });
    return () => {
      live = false;
    };
  }, [held, area]);

  return {
    held,
    makeWay: (next) => (open && opensOnlyByChoice(next) ? area.closeNote() : true),
  };
}
