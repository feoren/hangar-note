// The settings of reminders (ADR 0046): on or off, and when a task without a time reminds. Says
// plainly that reminders only come while the app runs, and where the system has none.

import { useT } from "./i18n";

const TIME = /^\d{2}:\d{2}$/;

interface Props {
  enabled: boolean;
  /** `HH:MM`. */
  time: string;
  supported: boolean;
  onChange: (change: { reminders?: boolean; reminderTime?: string }) => void;
}

export function ReminderSettings({ enabled, time, supported, onChange }: Props) {
  const t = useT();
  if (!supported) return <p className="field-hint">{t("reminder.settings.unsupported")}</p>;
  return (
    <fieldset className="field">
      <label className="check-field">
        <input
          type="checkbox"
          checked={enabled}
          onChange={(event) => {
            onChange({ reminders: event.target.checked });
          }}
        />
        {t("reminder.settings.enabled")}
      </label>
      <label className="field">
        <span>{t("reminder.settings.time")}</span>
        <input
          // Uncontrolled: a field half typed has no value yet, and must not snap back.
          key={time}
          type="time"
          defaultValue={time}
          disabled={!enabled}
          onBlur={(event) => {
            const value = event.target.value;
            if (TIME.test(value) && value !== time) onChange({ reminderTime: value });
          }}
        />
      </label>
      <p className="field-hint">{t("reminder.settings.hint")}</p>
      <p className="field-hint">{t("reminder.settings.lockScreen")}</p>
    </fieldset>
  );
}
