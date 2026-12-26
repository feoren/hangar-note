// The settings of the link suggestions (ADR 0076): one switch, and a way back for hidden titles.

import { useId } from "react";

import { resetIgnoredLinks } from "./api";
import { detectLanguage, pluralKey, type Translate } from "./i18n";

interface Props {
  t: Translate;
  on: boolean;
  /** How many titles the person said no to. */
  ignored: number;
  onChange: (on: boolean) => void;
  onFailed: (error: unknown) => void;
}

export function LinkHintsSection({ t, on, ignored, onChange, onFailed }: Props) {
  const hintId = useId();
  const language = detectLanguage(document.documentElement.lang);
  return (
    <div className="field">
      <label className="check-field">
        <input
          type="checkbox"
          name="linkHints"
          checked={on}
          aria-describedby={hintId}
          onChange={(event) => {
            onChange(event.target.checked);
          }}
        />
        {t("settings.linkHints")}
      </label>
      <p className="field-hint" id={hintId}>
        {t("settings.linkHintsHint")}
      </p>
      {on && ignored > 0 && (
        <button
          type="button"
          className="secondary-button"
          onClick={() => {
            resetIgnoredLinks().catch(onFailed);
          }}
        >
          {t(pluralKey(language, "settings.linkHintsReset", ignored), { count: ignored })}
        </button>
      )}
    </div>
  );
}
