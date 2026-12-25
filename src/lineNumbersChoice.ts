// Whether the notes show line numbers: one choice for every sticky note and one for the notes area
// (ADR 0057), both kept across restarts. They live in the webview's localStorage (all windows share
// the app's origin), so no backend setting is needed; the other open windows follow through the
// `storage` event. Storage can be missing or refuse access; then the default applies and a change
// holds for this window only.

import { useCallback, useSyncExternalStore } from "react";

/** Off: a small note has little width to spare, and a page of prose reads calmer without them. */
export const LINE_NUMBERS_DEFAULT = false;

interface LineNumbersChoice {
  readonly key: string;
  /** What this window chose while storage refused to keep it. */
  unsaved: boolean | null;
  readonly listeners: Set<() => void>;
}

const choice = (key: string): LineNumbersChoice => ({ key, unsaved: null, listeners: new Set() });

export const STICKY_LINE_NUMBERS = choice("hangar-note.sticky.lineNumbers");
/** Private, shared and locked notes open in the notes area. */
export const AREA_LINE_NUMBERS = choice("hangar-note.area.lineNumbers");

/** The choice as stored ("1" or "0"); anything else is the default. */
export function parseLineNumbers(value: string | null): boolean {
  if (value === "1") return true;
  if (value === "0") return false;
  return LINE_NUMBERS_DEFAULT;
}

export function readLineNumbers(of: LineNumbersChoice): boolean {
  if (of.unsaved !== null) return of.unsaved;
  try {
    return parseLineNumbers(window.localStorage.getItem(of.key));
  } catch {
    return LINE_NUMBERS_DEFAULT;
  }
}

export function writeLineNumbers(of: LineNumbersChoice, on: boolean): void {
  try {
    window.localStorage.setItem(of.key, on ? "1" : "0");
    of.unsaved = null;
  } catch {
    of.unsaved = on;
  }
  // The `storage` event reaches only the other windows; this one is told here.
  for (const listener of of.listeners) listener();
}

/** The choice, kept up to date across windows, and how to change it. */
export function useLineNumbers(of: LineNumbersChoice): [boolean, (on: boolean) => void] {
  const subscribe = useCallback(
    (listener: () => void) => {
      of.listeners.add(listener);
      const fromOtherWindow = (event: StorageEvent) => {
        // `key === null`: the storage was cleared.
        if (event.key === of.key || event.key === null) listener();
      };
      window.addEventListener("storage", fromOtherWindow);
      return () => {
        of.listeners.delete(listener);
        window.removeEventListener("storage", fromOtherWindow);
      };
    },
    [of],
  );
  const read = () => readLineNumbers(of);
  const on = useSyncExternalStore(subscribe, read, read);
  const set = useCallback(
    (next: boolean) => {
      writeLineNumbers(of, next);
    },
    [of],
  );
  return [on, set];
}

/** Forgets a choice storage refused, for tests. */
export function forgetUnsavedLineNumbers(): void {
  STICKY_LINE_NUMBERS.unsaved = null;
  AREA_LINE_NUMBERS.unsaved = null;
}
