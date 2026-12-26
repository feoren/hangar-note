// "Today" (ADR 0062): what is overdue and due today, the note of the day and the notes changed
// last, of what the list shows. A view one opens; the app starts as before. Ticks go the way of
// the list of open tasks (ADR 0016).

import { useId } from "react";

import type { NoteFolder, NoteRow } from "./api";
import type { AppSettings } from "./appSettings";
import { noteTone } from "./colors";
import { DayPage, TaskRow } from "./DayParts";
import { localNoon, recentNotes, todayItems, type DueItem } from "./dayViews";
import { relativeTime } from "./format";
import { useT, type Language } from "./i18n";
import { isAway, isBack } from "./snooze";
import { CalendarIcon } from "./icons";
import type { NoteRef } from "./notes";
import { todayTitle } from "./templates";
import { useNoteRows } from "./useNoteRows";
import { useTaskList, type TickTask } from "./useTaskList";
import { useToday } from "./useToday";
import { SymbolMark } from "./symbolIcons";

const RECENT = 5;

export interface TodayPageProps {
  folders: readonly NoteFolder[];
  scopeLabel: string;
  mixed: boolean;
  language: Language;
  theme: AppSettings["theme"];
  writable: boolean;
  refresh: number;
  now: number;
  projectLabel: (folder: NoteFolder) => string;
  onOpen: (ref: NoteRef, line: number) => void;
  onOpenNote: (ref: NoteRef) => void;
  onOpenToday: () => void;
  onTick: TickTask;
  onBack: () => void;
}

export function TodayPage(props: TodayPageProps) {
  const { folders, scopeLabel, mixed, language, theme, writable, refresh, now } = props;
  const { projectLabel, onOpen, onOpenNote, onOpenToday, onTick, onBack } = props;
  const t = useT();
  const ids = useId();
  const today = useToday();
  const { load, retry, tick } = useTaskList(folders, refresh, onTick);
  const rows = useNoteRows(folders, refresh);
  // Notes put away stay out until their day; those back are named (ADR 0074).
  const returned = rows.filter((row) => isBack(row.snooze, today));
  const recent = recentNotes(
    rows.filter((row) => !isAway(row.snooze, today) && !returned.includes(row)),
    RECENT,
  );
  const items = todayItems(load.state === "ready" ? load.groups : [], today);

  const list = (heading: string, rows: DueItem[], id: string, showDate: boolean) =>
    rows.length > 0 && (
      <section className="due-section" aria-labelledby={id}>
        <h2 id={id} className="due-heading">
          {heading}
        </h2>
        <ul className="task-items">
          {rows.map((item) => (
            <TaskRow
              key={`${item.group.folderKey}\n${item.group.id}\n${String(item.task.line)}`}
              item={item}
              language={language}
              theme={theme}
              today={today}
              writable={writable}
              showDate={showDate}
              project={mixed ? projectLabel({ path: item.group.path }) : null}
              onTick={() => {
                tick(item.group, item.task);
              }}
              textProps={{
                onClick: () => {
                  onOpen({ folder: { path: item.group.path }, id: item.group.id }, item.task.line);
                },
              }}
            />
          ))}
        </ul>
      </section>
    );

  const note = (row: NoteRow) => {
    const edge: Record<string, string> = { "--note-edge": noteTone(row.color, theme).edge };
    return (
      <li key={`${row.folderKey}\n${row.id}`} style={edge}>
        <button
          type="button"
          className="day-note"
          onClick={() => {
            onOpenNote({ folder: { path: row.path }, id: row.id });
          }}
        >
          <span className="day-note-title">
            <SymbolMark symbol={row.symbol} />
            {row.title}
          </span>
          <span className="day-item-note">
            {mixed && `${projectLabel({ path: row.path })} · `}
            {row.updatedAt !== null && relativeTime(row.updatedAt, now, language)}
          </span>
        </button>
      </li>
    );
  };

  return (
    <DayPage
      title={t("day.today")}
      scopeLabel={scopeLabel}
      writable={writable}
      load={load}
      onRetry={retry}
      onBack={onBack}
    >
      <div className="day-head">
        <p className="day-date">{todayTitle(localNoon(today), language)}</p>
        <button type="button" className="secondary-button day-daily" onClick={onOpenToday}>
          <CalendarIcon size={14} />
          {t("tray.today")}
        </button>
      </div>
      {list(t("tasks.group.overdue"), items.overdue, `${ids}-overdue`, true)}
      {list(t("tasks.group.today"), items.today, `${ids}-today`, false)}
      {load.state === "ready" && items.overdue.length === 0 && items.today.length === 0 && (
        <p className="day-free">{t("day.nothing")}</p>
      )}
      {returned.length > 0 && (
        <section className="due-section" aria-labelledby={`${ids}-back`}>
          <h2 id={`${ids}-back`} className="due-heading">
            {t("list.back")}
          </h2>
          <ul className="day-notes">{returned.map(note)}</ul>
        </section>
      )}
      {recent.length > 0 && (
        <section className="due-section" aria-labelledby={`${ids}-recent`}>
          <h2 id={`${ids}-recent`} className="due-heading">
            {t("day.recent")}
          </h2>
          <ul className="day-notes">{recent.map(note)}</ul>
        </section>
      )}
    </DayPage>
  );
}
