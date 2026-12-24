// "Lock after" in the settings (ADR 0053). There is no "never" on purpose.

import { pluralKey, useT, type Language } from "./i18n";

const MINUTES = [1, 5, 15] as const;

interface Props {
  minutes: number;
  language: Language;
  onMinutes: (minutes: number) => void;
}

export function LockedSection({ minutes, language, onMinutes }: Props) {
  const t = useT();
  return (
    <fieldset className="field">
      <legend>
        {t("locked.title")}: {t("locked.after")}
      </legend>
      <div className="segmented">
        {MINUTES.map((value) => (
          <label key={value} className={value === minutes ? "selected" : ""}>
            <input
              type="radio"
              name="lockedMinutes"
              value={value}
              checked={value === minutes}
              onChange={() => {
                onMinutes(value);
              }}
            />
            {t(pluralKey(language, "locked.minutes", value), { count: value })}
          </label>
        ))}
      </div>
      <p className="field-hint">{t("locked.afterHint")}</p>
    </fieldset>
  );
}
