// The settings' section on the app's own updates (ADR 0014): the version, one sentence on where
// the updates stand, "Check for updates", "Install update X.Y.Z-B" while one is on offer, and the
// switch for the automatic check. The backend does the work; installing saves every open note
// first and ends the app, so the button is only ever a click away, never a question. Away
// entirely in a build that does not update itself (a debug build, a platform without updates).
// Help's "Check for updates" leads here (`reveal`): the section scrolls to the top (and stays
// there while the settings fill in, revealAtTop.ts), takes the focus and starts a check as its
// button does, unless one or an installation runs already.

import { useCallback, useEffect, useId, useRef, useState } from "react";

import { installUpdate, setUpdateChecks, type SettingsView, type UpdateView } from "./api";
import { relativeTime } from "./format";
import { useT, type Language } from "./i18n";
import { revealAtTop } from "./revealAtTop";
import { canCheck, checkForUpdates, offeredVersion, updateStatusText, useUpdate } from "./update";

/** How often "Last checked" is told again, as for Hangar Drive's "Last synced". */
const CHECK_TIME_REFRESH_MS = 30_000;

interface Props {
  settings: SettingsView;
  language: Language;
  /** The switch as the backend stored it. */
  onUpdateChecks: (enabled: boolean) => void;
  /** A change of the switch failed. */
  onFailed: (error: unknown) => void;
  /** Help's "Check for updates" asks for this section; `onRevealed` takes the request back. */
  reveal: boolean;
  onRevealed: () => void;
}

export function UpdateSection({
  settings,
  language,
  onUpdateChecks,
  onFailed,
  reveal,
  onRevealed,
}: Props) {
  const t = useT();
  const titleId = useId();
  const view = useUpdate();
  /** A click is on its way to the backend; the buttons wait for it. */
  const [busy, setBusy] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  const lastCheck = view.lastCheckMs ?? null;
  const section = useRef<HTMLElement>(null);
  /** The state shown last, for a request that arrives between two renders. */
  const shown = useRef(view);
  /** The request was handled: StrictMode runs the effect twice, a check runs once. */
  const handled = useRef(false);
  /**
   * Ends keeping the section at the top (revealAtTop.ts) for the next request. Not on unmount:
   * StrictMode's trial unmount would end it at once, and it ends by itself once the section is
   * gone.
   */
  const release = useRef<(() => void) | null>(null);

  const check = useCallback((from: UpdateView) => {
    const running = checkForUpdates(from);
    if (running === null) return;
    setBusy(true);
    void running.finally(() => {
      setBusy(false);
    });
  }, []);

  useEffect(() => {
    shown.current = view;
  });

  useEffect(() => {
    if (!reveal) {
      handled.current = false;
      return;
    }
    if (handled.current) return;
    handled.current = true;
    onRevealed();
    const element = section.current;
    if (element === null) return;
    release.current?.();
    release.current = revealAtTop(element);
    // The section, not its button: the button is greyed out while the check runs and would
    // drop the focus. The sentence below is a live region and tells the answer.
    element.focus({ preventScroll: true });
    check(shown.current);
  }, [reveal, onRevealed, check]);

  useEffect(() => {
    // A check newer than `now` reads as "now" until the next tick (relativeTime clamps it).
    if (lastCheck === null) return;
    const timer = window.setInterval(() => {
      setNow(Date.now());
    }, CHECK_TIME_REFRESH_MS);
    return () => {
      window.clearInterval(timer);
    };
  }, [lastCheck]);

  // A package updated by hand (a Linux .deb): nothing to check or install, only the honest word.
  if (!view.enabled && view.manual === true) {
    return (
      <section ref={section} className="field updates" aria-labelledby={titleId} tabIndex={-1}>
        <span id={titleId}>{t("settings.updates")}</span>
        <p className="update-status">
          {view.current !== "" && (
            <span className="update-current">{t("update.current", { version: view.current })}</span>
          )}
          <span className="update-line">{t("update.manual")}</span>
        </p>
      </section>
    );
  }
  if (!view.enabled) return null;

  const offered = offeredVersion(view);
  const sentence = updateStatusText(view);
  const installing = view.phase === "installing";

  const install = () => {
    setBusy(true);
    // Answers only when nothing was installed; the state and its sentence come with the event.
    installUpdate()
      .catch(() => null)
      .finally(() => {
        setBusy(false);
      });
  };

  return (
    <section ref={section} className="field updates" aria-labelledby={titleId} tabIndex={-1}>
      <span id={titleId}>{t("settings.updates")}</span>
      <p className="update-status">
        {view.current !== "" && (
          <span className="update-current">{t("update.current", { version: view.current })}</span>
        )}
        {/* The one live sentence: a check's answer is read out, the version is not. */}
        <span
          role="status"
          className={view.phase === "failed" ? "update-line update-problem" : "update-line"}
        >
          {sentence !== null && t(sentence, { version: offered ?? "" })}
        </span>
        {lastCheck !== null && (
          <span className="update-current">
            {t("update.lastCheck", { time: relativeTime(lastCheck, now, language) })}
          </span>
        )}
      </p>
      <div className="update-actions">
        {offered !== null && (
          <button
            type="button"
            className="primary-button"
            disabled={busy || installing}
            onClick={install}
          >
            {t("update.install", { version: offered })}
          </button>
        )}
        <button
          type="button"
          className="secondary-button"
          disabled={busy || !canCheck(view)}
          onClick={() => {
            check(view);
          }}
        >
          {t("update.check")}
        </button>
      </div>
      <label className="check-field">
        <input
          type="checkbox"
          checked={settings.updateChecks ?? true}
          onChange={(event) => {
            setUpdateChecks(event.target.checked).then(onUpdateChecks).catch(onFailed);
          }}
        />
        {t("update.auto")}
      </label>
    </section>
  );
}
