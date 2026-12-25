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

import { useCallback, useEffect, useId, useRef, useState } from "react";

import { openTasks, type NoteFolder } from "./api";
import type { AppSettings } from "./appSettings";
import { noteTone } from "./colors";
import { dueLabel, formatDue, repeatLabel, weekStartOf, withTime } from "./dueDates";
import { useT, type Language } from "./i18n";
import { BackIcon } from "./icons";
import type { NoteRef } from "./notes";
import {
  dueSections,
  groupKey,
  openCount,
  readyFrom,
  taskLabel,
  withTask,
  withVersion,
  type TaskGroup,
  type TaskItem,
  type TasksLoad,
} from "./openTasks";
import { useToday } from "./useToday";

/**
 * What a tick came to: written with the new version, written with the next turn of a repeating
 * task (the list loads again), refused as changed, or failed otherwise.
 */
export type TickResult =
  | { kind: "done"; version: string }
  | { kind: "repeated" }
  | { kind: "changed" }
  | { kind: "failed" };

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
  onTick: (group: TaskGroup, line: number, done: boolean) => Promise<TickResult>;
  onBack: () => void;
}

export function TasksPage(props: TasksPageProps) {
  const { folders, scopeLabel, mixed, language, theme, writable, refresh, projectLabel } = props;
  const { onOpen, onTick, onBack } = props;
  const t = useT();
  const ids = useId();
  const [load, setLoad] = useState<TasksLoad>({ state: "loading" });
  const [attempt, setAttempt] = useState(0);
  const today = useToday();
  /** Ticks one after the other, so each sends the version the one before it brought back. */
  const queue = useRef<Promise<void>>(Promise.resolve());
  /** The versions our own ticks wrote, by note and the version written over. */
  const written = useRef(new Map<string, string>());
  /** A load is on its way: a write that ends meanwhile may be missing in its answer. */
  const loading = useRef(false);
  const back = useRef<HTMLButtonElement>(null);
  const retryButton = useRef<HTMLButtonElement>(null);
  const key = folders.map((folder) => folder.path ?? "").join("|");

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      event.preventDefault();
      onBack();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, [onBack]);

  useEffect(() => {
    let live = true;
    loading.current = true;
    openTasks([...folders])
      .then((answer) => {
        if (!live) return;
        loading.current = false;
        // A version the list has just read is the note as it is: it leads nowhere further.
        for (const note of answer.notes)
          written.current.delete(`${groupKey(note)}\n${note.version}`);
        setLoad(readyFrom(answer));
      })
      .catch(() => {
        if (!live) return;
        loading.current = false;
        setLoad({ state: "failed" });
      });
    return () => {
      live = false;
    };
    // `key` names the folders.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, attempt, refresh]);

  useEffect(() => {
    back.current?.focus();
  }, []);

  useEffect(() => {
    if (load.state === "failed") retryButton.current?.focus();
  }, [load.state]);

  const retry = useCallback(() => {
    setLoad({ state: "loading" });
    setAttempt((n) => n + 1);
  }, []);

  const tick = (group: TaskGroup, task: TaskItem) => {
    const noteKey = groupKey(group);
    const done = !task.done;
    setLoad((old) => withTask(old, noteKey, task.line, { busy: true }));
    queue.current = queue.current.then(async () => {
      // The clicked list's version, followed only through our own ticks: a list loaded meanwhile
      // may have other lines, and its version with this line number would tick a wrong task.
      let { version } = group;
      const seen = new Set([version]);
      for (;;) {
        const next = written.current.get(`${noteKey}\n${version}`);
        // Versions are hashes of the text, so a tick and its untick lead back to the first one.
        if (next === undefined || seen.has(next)) break;
        version = next;
        seen.add(next);
      }
      const result = await onTick({ ...group, version }, task.line, done);
      if (result.kind === "done") {
        written.current.set(`${noteKey}\n${version}`, result.version);
        written.current.delete(`${noteKey}\n${result.version}`);
        setLoad((old) =>
          old.state === "ready" &&
          old.groups.some((each) => groupKey(each) === noteKey && each.version === version)
            ? withVersion(
                withTask(old, noteKey, task.line, { busy: false, done }),
                noteKey,
                result.version,
              )
            : old,
        );
        if (loading.current) setAttempt((n) => n + 1);
      } else if (result.kind === "changed" || result.kind === "repeated") {
        // Changed meanwhile, or a new turn of the task: the list shows the note as it is now.
        setAttempt((n) => n + 1);
      } else {
        setLoad((old) => withTask(old, noteKey, task.line, { busy: false }));
      }
    });
  };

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
