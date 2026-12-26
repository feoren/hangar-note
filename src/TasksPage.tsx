// "Open tasks" (ADR 0016): every unticked task of the notes the list shows, grouped by note,
// newest note first. A click on a task's text opens its note at that line; its box ticks it in the
// note through the backend, against the version the list read, so a note changed meanwhile is never
// written over: the notes area says so calmly and the list loads again. A ticked task stays,
// struck through, until the list loads again, so a second click undoes it. A note on the desktop
// is ticked in its sticky note, read only nothing is ticked; both say why. Escape goes back,
// wherever the focus is, as in the trash.
//
// Once one task has a due date (ADR 0036) the page is grouped by it: overdue, today, this week,
// later and without a date, an empty group left out, each with its notes and their tasks of that
// group. A date shows as a small badge with the day in words; a past day says so in its text, not
// only in its color. The groups are made again when the local day changes.

import { useEffect, useId, useRef } from "react";

import type { NoteFolder } from "./api";
import type { AppSettings } from "./appSettings";
import { noteTone } from "./colors";
import { dueLabel, formatDue, repeatLabel, weekStartOf, withTime } from "./dueDates";
import { useT, type Language } from "./i18n";
import { BackIcon } from "./icons";
import type { NoteRef } from "./notes";
import { dueSections, groupKey, openCount, taskLabel, type TaskGroup } from "./openTasks";
import { useTaskList, type TickTask } from "./useTaskList";
import { useToday } from "./useToday";
import { SymbolMark } from "./symbolIcons";
import { leavesPage } from "./shortcuts";

export interface TasksPageProps {
  folders: readonly NoteFolder[];
  /** What the list shows ("Private", a project, "All notes"). */
  scopeLabel: string;
  mixed: boolean;
  /** The UI language: the words of the dates and where the week starts. */
  language: Language;
  theme: AppSettings["theme"];
  writable: boolean;
  /** Changes when notes changed outside: the list loads again. */
  refresh: number;
  projectLabel: (folder: NoteFolder) => string;
  onOpen: (ref: NoteRef, line: number) => void;
  onTick: TickTask;
  onBack: () => void;
}

export function TasksPage(props: TasksPageProps) {
  const { folders, scopeLabel, mixed, language, theme, writable, refresh, projectLabel } = props;
  const { onOpen, onTick, onBack } = props;
  const t = useT();
  const ids = useId();
  const today = useToday();
  const { load, retry, tick } = useTaskList(folders, refresh, onTick);
  const back = useRef<HTMLButtonElement>(null);
  const retryButton = useRef<HTMLButtonElement>(null);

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

  useEffect(() => {
    if (load.state === "failed") retryButton.current?.focus();
  }, [load.state]);

  const groups = load.state === "ready" ? load.groups : [];
  const sections = dueSections(groups, today, weekStartOf(language));

  const renderGroup = (group: TaskGroup, headId: string, scope: string) => {
    const ref: NoteRef = { folder: { path: group.path }, id: group.id };
    // The note's color as the same 3 px edge its row has in the list.
    const edge: Record<string, string> = {
      "--note-edge": noteTone(group.color, theme).edge,
    };
    const blocked = !writable || group.onDesktop;
    return (
      <li
        key={`${scope}${groupKey(group)}`}
        className="task-group"
        style={edge}
        aria-labelledby={headId}
      >
        <div className="task-group-head">
          <button
            type="button"
            id={headId}
            className="task-note"
            title={t("links.open", { title: group.title })}
            onClick={() => {
              onOpen(ref, group.tasks[0]?.line ?? 0);
            }}
          >
            <SymbolMark symbol={group.symbol} />
            {group.title}
          </button>
          <span className="note-row-meta">
            {mixed && (
              <span className="note-row-project">{projectLabel({ path: group.path })}</span>
            )}
            <span>{t("tasks.count", { count: String(openCount(group)) })}</span>
          </span>
        </div>
        <ul className="task-items">
          {group.tasks.map((task) => {
            const textId = `${headId}-t${String(task.line)}`;
            const label = taskLabel(task.text);
            return (
              <li key={task.line} className={task.done ? "task-item is-done" : "task-item"}>
                <input
                  type="checkbox"
                  className="task-box"
                  checked={task.done}
                  disabled={blocked || task.busy}
                  aria-labelledby={textId}
                  title={group.onDesktop ? t("tasks.onDesktop") : undefined}
                  onChange={() => {
                    tick(group, task);
                  }}
                />
                <button
                  type="button"
                  id={textId}
                  className="task-text"
                  title={t("tasks.openIn", { title: group.title })}
                  onClick={() => {
                    onOpen(ref, task.line);
                  }}
                >
                  {label === "" ? t("tasks.noText") : label}
                </button>
                {task.due !== null && (
                  <time
                    className={task.due < today ? "due-badge is-overdue" : "due-badge"}
                    dateTime={task.due}
                    title={t("tasks.due.title", {
                      date: withTime(formatDue(task.due, language, today), task.time, language, t),
                    })}
                  >
                    {withTime(dueLabel(task.due, today, language, t), task.time, language, t)}
                  </time>
                )}
                {task.repeat !== null && (
                  <span className="due-badge">{repeatLabel(task.repeat, t)}</span>
                )}
              </li>
            );
          })}
        </ul>
        {group.onDesktop && writable && <p className="task-hint">{t("tasks.onDesktop")}</p>}
      </li>
    );
  };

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
        <h1>{t("tasks.title")}</h1>
      </header>
      <div className="list-wrap single-wrap tasks-wrap" aria-busy={load.state === "loading"}>
        <p className="tasks-scope">{t("tasks.scope", { scope: scopeLabel })}</p>
        {!writable && groups.length > 0 && <p className="notes-message">{t("tasks.readOnly")}</p>}
        {load.state === "ready" && load.cut && <p className="notes-message">{t("tasks.cut")}</p>}
        {load.state === "failed" && (
          <div className="notes-empty" role="alert">
            <p>{t("tasks.failed")}</p>
            <button ref={retryButton} type="button" className="secondary-button" onClick={retry}>
              {t("notes.retry")}
            </button>
          </div>
        )}
        {load.state === "ready" && groups.length === 0 && (
          <div className="notes-empty">
            <p>{t("tasks.empty")}</p>
            <button type="button" className="secondary-button" onClick={onBack}>
              {t("notes.backToNotes")}
            </button>
          </div>
        )}
        {sections === null ? (
          <ul className="task-groups">
            {groups.map((group, groupIndex) =>
              renderGroup(group, `${ids}-g${String(groupIndex)}`, ""),
            )}
          </ul>
        ) : (
          sections.map((section) => {
            const sectionId = `${ids}-s-${section.bucket}`;
            return (
              <section key={section.bucket} className="due-section" aria-labelledby={sectionId}>
                <h2 id={sectionId} className="due-heading">
                  {t(`tasks.group.${section.bucket}`)}
                </h2>
                <ul className="task-groups">
                  {section.groups.map((group, groupIndex) =>
                    renderGroup(group, `${sectionId}-g${String(groupIndex)}`, section.bucket),
                  )}
                </ul>
              </section>
            );
          })
        )}
      </div>
    </>
  );
}
