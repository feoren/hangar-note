// The settings' section on earlier versions (ADR 0019): the switch (on by default) with one
// sentence on what it keeps and where, how many versions are kept now, and "Delete all earlier
// versions", which asks once before it removes them. Switching off keeps what is there; deleting
// is its own, clear step.

import { useCallback, useEffect, useId, useState } from "react";

import { deleteVersions, setKeepVersions, versionsSummary } from "./api";
import { useT } from "./i18n";
import { formatBytes, type VersionsSummary } from "./versions";

interface Props {
  /** The switch as the backend stored it; `undefined` with a backend that has no versions. */
  keepVersions: boolean | undefined;
  language: string;
  onKeepVersions: (enabled: boolean) => void;
  onFailed: (error: unknown) => void;
}

export function VersionsSection({ keepVersions, language, onKeepVersions, onFailed }: Props) {
  const t = useT();
  const titleId = useId();
  const hintId = useId();
  const [summary, setSummary] = useState<VersionsSummary | null>(null);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [deleted, setDeleted] = useState(false);

  const reload = useCallback(() => {
    versionsSummary()
      .then(setSummary)
      .catch(() => {
        setSummary(null);
      });
  }, []);

  useEffect(() => {
    if (keepVersions !== undefined) reload();
  }, [keepVersions, reload]);

  if (keepVersions === undefined) return null;

  const remove = () => {
    setBusy(true);
    deleteVersions()
      .then(() => {
        setAsking(false);
        setDeleted(true);
        reload();
      })
      .catch(onFailed)
      .finally(() => {
        setBusy(false);
      });
  };

  const count = summary?.count ?? 0;

  return (
    <section className="field versions-settings" aria-labelledby={titleId}>
      <span id={titleId}>{t("settings.versions")}</span>
      <label className="check-field">
        <input
          type="checkbox"
          checked={keepVersions}
          aria-describedby={hintId}
          onChange={(event) => {
            setKeepVersions(event.target.checked).then(onKeepVersions).catch(onFailed);
          }}
        />
        {t("settings.keepVersions")}
      </label>
      <span className="field-hint" id={hintId}>
        {t("settings.keepVersionsHint")}
      </span>
      <p className="field-hint" role="status">
        {summary === null
          ? ""
          : count === 0
            ? t(deleted ? "settings.versionsDeleted" : "settings.versionsNone")
            : t("settings.versionsKept", {
                count: String(count),
                size: formatBytes(summary.bytes, language),
              })}
      </p>
      {count > 0 && !asking && (
        <div className="versions-delete">
          <button
            type="button"
            className="secondary-button"
            onClick={() => {
              setAsking(true);
            }}
          >
            {t("settings.deleteVersions")}
          </button>
        </div>
      )}
      {count > 0 && asking && (
        <div className="versions-delete" role="group" aria-labelledby={`${titleId}-ask`}>
          <p id={`${titleId}-ask`} className="versions-ask">
            {t("settings.deleteVersionsAsk", { count: String(count) })}
          </p>
          <button type="button" className="primary-button" disabled={busy} onClick={remove}>
            {t("settings.deleteVersionsYes")}
          </button>
          <button
            type="button"
            className="secondary-button"
            disabled={busy}
            onClick={() => {
              setAsking(false);
            }}
          >
            {t("settings.deleteVersionsNo")}
          </button>
        </div>
      )}
    </section>
  );
}
