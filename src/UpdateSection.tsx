// The settings' section on the app's own updates (ADR 0014): the version, one sentence on where
// the updates stand, "Check for updates", "Install update X.Y.Z-B" while one is on offer, and the
// switch for the automatic check. The backend does the work; installing saves every open note
// first and ends the app, so the button is only ever a click away, never a question. Away
// entirely in a build that does not update itself (a debug build, a platform without updates).

import { useEffect, useId, useState } from "react";

import { checkUpdate, installUpdate, setUpdateChecks, type SettingsView } from "./api";
import { relativeTime } from "./format";
import { useT, type Language } from "./i18n";
import { applyUpdateView, canCheck, offeredVersion, updateStatusText, useUpdate } from "./update";

/** How often "Last checked" is told again, as for Hangar Drive's "Last synced". */
const CHECK_TIME_REFRESH_MS = 30_000;

interface Props {
  settings: SettingsView;
  language: Language;
  /** The switch as the backend stored it. */
  onUpdateChecks: (enabled: boolean) => void;
  /** A change of the switch failed. */
  onFailed: (error: unknown) => void;
}

export function UpdateSection({ settings, language, onUpdateChecks, onFailed }: Props) {
  const t = useT();
  const titleId = useId();
  const view = useUpdate();
  /** A click is on its way to the backend; the buttons wait for it. */
  const [busy, setBusy] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  const lastCheck = view.lastCheckMs ?? null;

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

  if (!view.enabled) return null;

  const offered = offeredVersion(view);
  const sentence = updateStatusText(view);
  const installing = view.phase === "installing";

  const check = () => {
    setBusy(true);
    checkUpdate()
      .then(applyUpdateView)
      .catch(() => {
        // The state arrives through its event; a refused call has nothing more to say.
      })
      .finally(() => {
        setBusy(false);
      });
  };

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
    <section className="field updates" aria-labelledby={titleId}>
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
          onClick={check}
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
