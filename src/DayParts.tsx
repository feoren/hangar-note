// What "Today" and the calendar share (ADR 0062): the page around them, with its messages, "Back"
// and Escape as on the list of open tasks, and one task's row with its box, text and badges.

import { useEffect, useId, useRef, type ButtonHTMLAttributes, type ReactNode } from "react";

import { noteTone } from "./colors";
import type { AppSettings } from "./appSettings";
import type { DueItem } from "./dayViews";
import { dueLabel, formatDue, formatTime, repeatLabel, withTime } from "./dueDates";
import { useT, type Language } from "./i18n";
import { BackIcon } from "./icons";
import { taskLabel, type TasksLoad } from "./openTasks";
import { SymbolMark } from "./symbolIcons";
import { leavesPage } from "./shortcuts";

export function DayPage({
  title,
  scopeLabel,
  writable,
  load,
  onRetry,
  onBack,
  children,
}: {
  title: string;
  scopeLabel: string;
  writable: boolean;
  load: TasksLoad;
  onRetry: () => void;
  onBack: () => void;
  children: ReactNode;
}) {
  const t = useT();
  const back = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!leavesPage(event)) return;
      event.preventDefault();
      onBack();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, [onBack]);

  useEffect(() => {
    back.current?.focus();
  }, []);

  return (
    <>
      <header className="pane-head">
        <button
          ref={back}
          type="button"
          className="icon-button"
          aria-label={t("notes.back")}
          title={t("notes.back")}
          onClick={onBack}
        >
          <BackIcon />
        </button>
        <h1>{title}</h1>
      </header>
      <div className="list-wrap single-wrap day-wrap" aria-busy={load.state === "loading"}>
        <p className="tasks-scope">{t("tasks.scope", { scope: scopeLabel })}</p>
        {!writable && <p className="notes-message">{t("tasks.readOnly")}</p>}
        {load.state === "ready" && load.cut && <p className="notes-message">{t("tasks.cut")}</p>}
        {load.state === "failed" && (
          <div className="notes-empty" role="alert">
            <p>{t("tasks.failed")}</p>
            <button type="button" className="secondary-button" onClick={onRetry}>
              {t("notes.retry")}
            </button>
          </div>
        )}
        {children}
      </div>
    </>
  );
}

export function TaskRow({
  item,
  language,
  theme,
  today,
  writable,
  /** The day is in the badge; else only the time, where the day stands above. */
  showDate,
  project,
  onTick,
  textProps,
}: {
  item: DueItem;
  language: Language;
  theme: AppSettings["theme"];
  today: string;
  writable: boolean;
  showDate: boolean;
  project: string | null;
  onTick: () => void;
  textProps: ButtonHTMLAttributes<HTMLButtonElement>;
}) {
  const t = useT();
  const textId = useId();
  const { group, task } = item;
  const label = taskLabel(task.text);
  const edge: Record<string, string> = { "--note-edge": noteTone(group.color, theme).edge };
  const due = task.due;
  return (
    <li className={task.done ? "task-item day-item is-done" : "task-item day-item"} style={edge}>
      <input
        type="checkbox"
        className="task-box"
        checked={task.done}
        disabled={!writable || group.onDesktop || task.busy}
        aria-labelledby={textId}
        title={group.onDesktop ? t("tasks.onDesktop") : undefined}
        onChange={onTick}
      />
      <span className="day-item-main">
        <button
          type="button"
          id={textId}
          className="task-text"
          title={t("tasks.openIn", { title: group.title })}
          {...textProps}
        >
          {label === "" ? t("tasks.noText") : label}
        </button>
        <span className="day-item-note">
          <SymbolMark symbol={group.symbol} size={12} />
          {project === null ? group.title : `${group.title} · ${project}`}
        </span>
      </span>
      {due !== null && showDate && (
        <time
          className={due < today ? "due-badge is-overdue" : "due-badge"}
          dateTime={due}
          title={t("tasks.due.title", {
            date: withTime(formatDue(due, language, today), task.time, language, t),
          })}
        >
          {withTime(dueLabel(due, today, language, t), task.time, language, t)}
        </time>
      )}
      {!showDate && task.time !== null && (
        <span className="due-badge">{formatTime(task.time, language)}</span>
      )}
      {task.repeat !== null && <span className="due-badge">{repeatLabel(task.repeat, t)}</span>}
    </li>
  );
}
