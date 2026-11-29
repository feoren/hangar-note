// The settings' section on the Hangar family (ADR 0013): Hangar and Hangar Drive, each with its
// logo, its name, one sentence and one button (family.ts decides which). Whether an app is
// installed is asked anew when the settings open and whenever the window gets the focus back, so
// an app installed meanwhile reads "Open" without a restart. A failure is said calmly under its
// row; nothing else changes.

import { useCallback, useEffect, useId, useState } from "react";

import {
  getFamilyApps,
  openFamilyApp,
  openFamilyPage,
  type FamilyApp,
  type FamilyAppView,
} from "./api";
import { errorMessage } from "./errors";
import { FAMILY_ACTION_LABELS, familyRows, type FamilyAction } from "./family";
import { FamilyLogo } from "./FamilyLogo";
import { useT, type MessageKey } from "./i18n";

export function FamilySection() {
  const t = useT();
  const titleId = useId();
  const rowId = useId();
  /** `null` until the backend answered; the section waits for it rather than guess a button. */
  const [views, setViews] = useState<FamilyAppView[] | null>(null);
  const [busy, setBusy] = useState<FamilyApp | null>(null);
  const [problem, setProblem] = useState<{ app: FamilyApp; key: MessageKey } | null>(null);

  const refresh = useCallback(() => {
    getFamilyApps()
      .then(setViews)
      .catch(() => {
        // An older backend without the command: the section stays away.
        setViews(null);
      });
  }, []);

  useEffect(() => {
    refresh();
    window.addEventListener("focus", refresh);
    return () => {
      window.removeEventListener("focus", refresh);
    };
  }, [refresh]);

  if (views === null) return null;

  const run = (app: FamilyApp, action: FamilyAction) => {
    setBusy(app);
    setProblem(null);
    const call = action === "open" ? openFamilyApp(app) : openFamilyPage(app);
    call
      .catch((error: unknown) => {
        setProblem({ app, key: errorMessage(error, "action")?.key ?? "error.failed" });
        // Uninstalled since the settings opened: the button turns into "Learn more".
        if (error === "not-installed") refresh();
      })
      .finally(() => {
        setBusy(null);
      });
  };

  return (
    <section className="field family" aria-labelledby={titleId}>
      <span id={titleId}>{t("family.title")}</span>
      <ul className="family-list">
        {familyRows(views).map(({ app, name, sentence, action }) => (
          <li key={app} className="family-row">
            <FamilyLogo app={app} size={32} />
            <span className="family-text">
              <span className="family-name" id={`${rowId}-${app}`}>
                {t(name)}
              </span>
              <span className="family-line">{t(sentence)}</span>
              {problem?.app === app && (
                <span className="family-problem" role="status">
                  {t(problem.key)}
                </span>
              )}
            </span>
            <button
              type="button"
              className="secondary-button family-button"
              aria-describedby={`${rowId}-${app}`}
              disabled={busy === app}
              onClick={() => {
                run(app, action);
              }}
            >
              {t(FAMILY_ACTION_LABELS[action])}
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
