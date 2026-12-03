// The app's own updates (ADR 0014), for the notes area: the backend checks, downloads and installs;
// this module only decides what a window says about it. One subscription per window follows the
// `update-changed` event, as driveSync.ts does for Hangar Drive. Pure where it decides, so every
// sentence and every notice is tested.

import { useSyncExternalStore } from "react";

import {
  checkUpdate,
  getUpdateStatus,
  NO_UPDATES,
  onUpdateChanged,
  type UpdateError,
  type UpdateView,
} from "./api";
import type { MessageKey } from "./i18n";

/** The sentence for each failure, the same in the settings and in the notice place. */
export const UPDATE_ERROR_TEXTS: Readonly<Record<UpdateError, MessageKey>> = {
  "update-offline": "update.offline",
  "update-failed": "update.failed",
  "update-signature": "update.signature",
  "update-none": "update.none",
  "update-off": "update.off",
  "not-saved": "update.notSaved",
};

/** The update on offer, also after a failed attempt to install it; `null` without one. */
export function offeredVersion(view: UpdateView): string | null {
  if (view.phase === "available") return view.version;
  if (view.phase === "failed") return view.version;
  return null;
}

/** The settings' one sentence about updates, `null` while there is nothing to say. */
export function updateStatusText(view: UpdateView): MessageKey | null {
  switch (view.phase) {
    case "idle":
      return null;
    case "checking":
      return "update.checking";
    case "upToDate":
      return "update.upToDate";
    case "available":
      return "update.available";
    case "installing":
      return "update.installing";
    case "failed":
      return UPDATE_ERROR_TEXTS[view.code];
  }
}

/** Whether "Check for updates" can be pressed: not while a check or an installation runs. */
export function canCheck(view: UpdateView): boolean {
  return view.enabled && view.phase !== "checking" && view.phase !== "installing";
}

/** What the notes area's notice place says about an update, if anything. */
export type UpdateNotice =
  | { kind: "info"; key: "update.ready"; version: string }
  | { kind: "error"; key: MessageKey; version: string };

/**
 * A key per state that may deserve a notice; each is told once per window, when it is new. So a
 * found update is told once (again only for another version), and a failed installation once per
 * failure: the attempt in between ("installing") has a key of its own.
 */
export function noticeKey(view: UpdateView): string {
  switch (view.phase) {
    case "available":
    case "installing":
      return `${view.phase}:${view.version}`;
    case "failed":
      return `failed:${view.step}:${view.code}:${view.version ?? ""}`;
    default:
      return view.phase;
  }
}

/**
 * The notice for `view` when its key differs from the last one this window saw (`seen`, `null`
 * when it saw none): an info with "Install" for an update found, an error for an installation
 * that did not happen. A failed check is told where the person asked (the settings), never here.
 */
export function updateNotice(seen: string | null, view: UpdateView): UpdateNotice | null {
  if (!view.enabled || noticeKey(view) === seen) return null;
  if (view.phase === "available") {
    return { kind: "info", key: "update.ready", version: view.version };
  }
  if (view.phase === "failed" && view.step === "install" && view.version !== null) {
    return { kind: "error", key: UPDATE_ERROR_TEXTS[view.code], version: view.version };
  }
  return null;
}

let current: UpdateView = NO_UPDATES;
const listeners = new Set<() => void>();
let stop: (() => void) | null = null;

function publish(view: UpdateView): void {
  current = view;
  for (const listener of listeners) listener();
}

function start(): () => void {
  let live = true;
  /** An event came first: the answer to the first question is older and must not replace it. */
  let heard = false;
  getUpdateStatus()
    .then((view) => {
      if (live && !heard) publish(view);
    })
    .catch(() => {
      // No backend, one without updates, or a window that may not ask: nothing to show.
    });
  const unlisten = onUpdateChanged((view) => {
    heard = true;
    if (live) publish(view);
  }).catch(() => null);
  return () => {
    live = false;
    void unlisten.then((off) => off?.());
  };
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  stop ??= start();
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0 && stop !== null) {
      stop();
      stop = null;
      current = NO_UPDATES;
    }
  };
}

function snapshot(): UpdateView {
  return current;
}

/** Takes the view a command answered (a check), before its event arrives. */
export function applyUpdateView(view: UpdateView): void {
  publish(view);
}

/**
 * "Check for updates", from the settings' button and from Help's entry alike: asks the backend
 * unless a check or an installation runs already (`canCheck` of `view`, the state this window
 * shows), and shows its answer at once, before its event. `null` when no check started; the
 * promise settles once the answer is shown and never rejects.
 */
export function checkForUpdates(view: UpdateView): Promise<void> | null {
  if (!canCheck(view)) return null;
  return checkUpdate()
    .then(applyUpdateView)
    .catch(() => {
      // The state arrives through its event; a refused call has nothing more to say.
    });
}

/** The state of the app's updates, kept up to date in this window. */
export function useUpdate(): UpdateView {
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}
