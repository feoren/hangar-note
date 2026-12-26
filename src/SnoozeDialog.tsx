// "Show again later" (ADR 0074): tomorrow, next week, in a month or a chosen day, each one click.
// For a note that is away already it also offers to bring it back now.

import { useEffect, useRef, useState } from "react";

import type { Snooze } from "./api";
import { useT, type Language, type MessageKey } from "./i18n";
import { CloseIcon } from "./icons";
import { isAway, snoozeDate, snoozeDays } from "./snooze";

export interface SnoozeDialogProps {
  title: string;
  snooze: Snooze | null;
  language: Language;
  today: string;
  /** A day to put the note away until, or `null` to bring it back now. */
  onChoose: (day: string | null) => void;
  onClose: () => void;
}

export function SnoozeDialog(props: SnoozeDialogProps) {
  const { title, snooze, language, today, onChoose, onClose } = props;
  const t = useT();
  const dialog = useRef<HTMLDialogElement>(null);
  const first = useRef<HTMLButtonElement>(null);
  const [now] = useState(() => new Date());
  const days = snoozeDays(now, language);
  const away = isAway(snooze, today);
  const [day, setDay] = useState(() => (away && snooze !== null ? snooze.until : ""));

  useEffect(() => {
    const element = dialog.current;
    if (element === null) return;
    const before = document.activeElement;
    if (typeof element.showModal === "function" && !element.open) element.showModal();
    // `showModal` takes the first control, the close button; the first day is what one wants.
    first.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);

  const choices: [MessageKey, string][] = [
    ["snooze.tomorrow", days.tomorrow],
    ["snooze.week", days.week],
    ["snooze.month", days.month],
  ];

  return (
    <dialog
      ref={dialog}
      className="keys-dialog sets-dialog snooze-dialog"
      aria-labelledby="snooze-title"
      onClose={onClose}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className="keys-box">
        <header className="keys-head">
          <h2 id="snooze-title">{t("snooze.title")}</h2>
          <button
            type="button"
            className="icon-button"
            aria-label={t("notes.closeSheet")}
            title={t("notes.closeSheet")}
            onClick={onClose}
          >
            <CloseIcon />
          </button>
        </header>
        <p className="snooze-note">{title}</p>
        <div className="snooze-choices">
          {choices.map(([name, value], index) => (
            <button
              key={name}
              type="button"
              className="secondary-button snooze-choice"
              ref={index === 0 ? first : undefined}
              onClick={() => {
                onChoose(value);
              }}
            >
              <span>{t(name)}</span>
              <span className="snooze-day">{snoozeDate(value, language, today)}</span>
            </button>
          ))}
        </div>
        <form
          className="template-row"
          onSubmit={(event) => {
            event.preventDefault();
            if (day > today) onChoose(day);
          }}
        >
          <input
            type="date"
            aria-label={t("snooze.date")}
            value={day}
            min={days.tomorrow}
            max="9999-12-31"
            onChange={(event) => {
              setDay(event.target.value);
            }}
          />
          <button type="submit" className="secondary-button" disabled={!(day > today)}>
            {t("snooze.apply")}
          </button>
        </form>
        {away && (
          <button
            type="button"
            className="secondary-button"
            onClick={() => {
              onChoose(null);
            }}
          >
            {t("snooze.bringBack")}
          </button>
        )}
      </div>
    </dialog>
  );
}
