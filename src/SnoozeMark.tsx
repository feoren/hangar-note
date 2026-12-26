// A row's or card's mark for a note that is away until a day or back from that (ADR 0074).

import type { Snooze } from "./api";
import type { Language, Translate } from "./i18n";
import { LaterIcon } from "./icons";
import { awayOrBack, snoozeDate } from "./snooze";
import { localDay } from "./templates";

export function SnoozeMark({
  t,
  language,
  now,
  snooze,
}: {
  t: Translate;
  language: Language;
  now: number;
  snooze: Snooze | null | undefined;
}) {
  const today = localDay(new Date(now));
  const state = awayOrBack(snooze, today);
  if (state === null || snooze == null) return null;
  const text =
    state === "back"
      ? t("snooze.isBack")
      : t("snooze.until", { date: snoozeDate(snooze.until, language, today) });
  return (
    <span className={`note-row-mark note-row-later ${state}`} title={text}>
      <LaterIcon size={14} />
      <span className="sr-only">{text}</span>
    </span>
  );
}
