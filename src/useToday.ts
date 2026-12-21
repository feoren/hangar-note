// The local day as `YYYY-MM-DD`, kept current while a page is open (ADR 0036): it changes at local
// midnight, and again when the window comes back after the machine slept or the clock changed.

import { useEffect, useState } from "react";

import { localIso, msUntilNextDay } from "./dueDates";

/** A moment after midnight, so the timer never fires a hair before the day has changed. */
const MIDNIGHT_SLACK_MS = 1000;

export function useToday(): string {
  const [today, setToday] = useState(() => localIso(new Date()));
  useEffect(() => {
    let timer: number | undefined;
    const check = () => {
      window.clearTimeout(timer);
      const now = new Date();
      setToday(localIso(now));
      timer = window.setTimeout(check, msUntilNextDay(now) + MIDNIGHT_SLACK_MS);
    };
    check();
    // A timer does not run while the machine sleeps: look again when the window is seen.
    const onVisible = () => {
      if (document.visibilityState === "visible") check();
    };
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("focus", check);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("focus", check);
    };
  }, []);
  return today;
}
