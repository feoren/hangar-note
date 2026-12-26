// The calendar (ADR 0062): one month with the open tasks on their due days and the notes of the
// day, the chosen day's list below. A task moves to another day by dragging it, or with Space and
// the arrow keys; only its date changes. In a narrow window the days show dots and the list does
// the rest.

import { useCallback, useEffect, useId, useRef, useState } from "react";
import type { KeyboardEvent as ReactKeyboardEvent, PointerEvent } from "react";

import type { NoteFolder } from "./api";
import type { AppSettings } from "./appSettings";
import { carryBy, dropOf, IDLE, pickUp, pointerAt, press, type CalendarMove } from "./calendarMove";
import { noteTone } from "./colors";
import { DayPage, TaskRow } from "./DayParts";
import {
  dailyNotes,
  itemsByDay,
  localNoon,
  monthGrid,
  monthOf,
  shiftMonth,
  type DueItem,
} from "./dayViews";
import { addDays, formatTime, weekdayOf, weekStartOf } from "./dueDates";
import { useT, type Language } from "./i18n";
import { BackIcon, CalendarIcon, NoteIcon } from "./icons";
import { GENERAL_FOLDER, type NoteRef } from "./notes";
import { taskLabel } from "./openTasks";
import { matchCalendarKey, matchCarryKey, matchPickUpKey } from "./shortcuts";
import { todayTitle } from "./templates";
import { useNoteRows } from "./useNoteRows";
import { useTaskList, type MoveTask, type TickTask } from "./useTaskList";
import { useToday } from "./useToday";

/** How many tasks a day's cell shows before "+ n more". */
const CHIPS = 3;

const GENERAL = [GENERAL_FOLDER];

export interface CalendarPageProps {
  folders: readonly NoteFolder[];
  scopeLabel: string;
  mixed: boolean;
  language: Language;
  theme: AppSettings["theme"];
  writable: boolean;
  refresh: number;
  projectLabel: (folder: NoteFolder) => string;
  onOpen: (ref: NoteRef, line: number) => void;
  onOpenNote: (ref: NoteRef) => void;
  onOpenToday: () => void;
  onTick: TickTask;
  onMove: MoveTask;
  onBack: () => void;
}

const itemKey = ({ group, task }: DueItem) =>
  `${group.folderKey}\n${group.id}\n${String(task.line)}`;

export function CalendarPage(props: CalendarPageProps) {
  const { folders, scopeLabel, mixed, language, theme, writable, refresh } = props;
  const { projectLabel, onOpen, onOpenNote, onOpenToday, onTick, onMove, onBack } = props;
  const t = useT();
  const ids = useId();
  const today = useToday();
  const { load, retry, tick, move: moveTask } = useTaskList(folders, refresh, onTick, onMove);
  // The notes of the day live in General, whatever the list shows (ADR 0015).
  const rows = useNoteRows(GENERAL, refresh);
  const [selected, setSelected] = useState(today);
  const [move, setMoveState] = useState<CalendarMove<DueItem>>(IDLE);
  const moveRef = useRef(move);
  const setMove = useCallback((next: CalendarMove<DueItem>) => {
    moveRef.current = next;
    setMoveState(next);
  }, []);
  /** The click that ends a drag opens nothing. */
  const dragged = useRef(false);
  /** The day whose button takes the focus once it shows. */
  const focusDay = useRef<string | null>(null);
  const grid = useRef<HTMLDivElement>(null);

  const start = weekStartOf(language);
  const shown = move.kind === "carrying" ? move.target : selected;
  const month = monthOf(shown);
  const weeks = monthGrid(month, start);
  const byDay = itemsByDay(load.state === "ready" ? load.groups : []);
  const daily = dailyNotes([...weeks.flat(), selected], rows, language);
  const monthName = new Intl.DateTimeFormat(language, { month: "long", year: "numeric" }).format(
    localNoon(`${month}-01`),
  );
  const weekdays = new Intl.DateTimeFormat(language, { weekday: "short" });
  const longDay = (day: string) => todayTitle(localNoon(day), language);
  const movable = ({ group, task }: DueItem) =>
    writable && !group.onDesktop && !task.busy && !task.done;

  useEffect(() => {
    const day = focusDay.current;
    if (day === null) return;
    const button = grid.current?.querySelector<HTMLElement>(`[data-day="${day}"] .cal-day`);
    if (button) {
      focusDay.current = null;
      button.focus();
    }
  });

  const drop = useCallback(
    (state: CalendarMove<DueItem>) => {
      const dropped = dropOf(state);
      setMove(IDLE);
      if (dropped === null) return;
      setSelected(dropped.day);
      // The task's button goes with the reload: the focus moves to the day it was dropped on.
      focusDay.current = dropped.day;
      moveTask(dropped.item.group, dropped.item.task, dropped.day);
    },
    [moveTask, setMove],
  );
  const dropRef = useRef(drop);
  useEffect(() => {
    dropRef.current = drop;
  });

  // While a task is held: the pointer's and the keys' moves, wherever they happen. The keys are
  // taken before the page's Escape, so Escape only ends the move.
  const holding = move.kind !== "idle";
  useEffect(() => {
    if (!holding) return;
    const dayAt = (x: number, y: number) => {
      const found = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-day]");
      return found && grid.current?.contains(found) ? (found.dataset.day ?? null) : null;
    };
    const onPointerMove = (event: globalThis.PointerEvent) => {
      const now = moveRef.current;
      if (now.kind !== "pressed" && now.kind !== "dragging") return;
      const { clientX: x, clientY: y } = event;
      const next = pointerAt(now, x, y, dayAt(x, y));
      if (next !== now) setMove(next);
    };
    const onPointerUp = () => {
      const now = moveRef.current;
      if (now.kind === "dragging") dragged.current = true;
      if (now.kind === "pressed" || now.kind === "dragging") dropRef.current(now);
    };
    const cancel = () => {
      if (moveRef.current.kind === "dragging") dragged.current = true;
      setMove(IDLE);
    };
    const onPointerDown = () => {
      if (moveRef.current.kind === "carrying") setMove(IDLE);
    };
    const onKey = (event: KeyboardEvent) => {
      const now = moveRef.current;
      const key = matchCarryKey(event);
      if (key === null) return;
      if (key.kind === "leave") {
        cancel();
        return;
      }
      if (key.kind !== "cancel" && now.kind !== "carrying") return;
      event.preventDefault();
      event.stopPropagation();
      if (key.kind === "cancel") cancel();
      else if (key.kind === "drop") {
        // A key still held down from the pick up drops nothing.
        if (!event.repeat) dropRef.current(now);
      } else setMove(carryBy(now, key.days));
    };
    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", onPointerUp);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("blur", cancel);
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", onPointerUp);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("blur", cancel);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [holding, setMove]);

  /** What a task's button does, in a cell and in the list: open, drag, or be picked up. */
  const taskProps = (item: DueItem, day: string) => ({
    onPointerDown: (event: PointerEvent<HTMLButtonElement>) => {
      dragged.current = false;
      if (event.button !== 0 || !movable(item)) return;
      event.currentTarget.setPointerCapture(event.pointerId);
      setMove(press(item, day, event.clientX, event.clientY));
    },
    onClick: (event: { detail: number }) => {
      // `detail` 0 is a click from the keyboard, which no drag made.
      if (dragged.current && event.detail !== 0) return;
      onOpen({ folder: { path: item.group.path }, id: item.group.id }, item.task.line);
    },
    onKeyDown: (event: ReactKeyboardEvent) => {
      // A held Space or Enter neither picks up nor, after a drop, opens the note.
      if (event.repeat && matchCarryKey(event)?.kind === "drop") {
        event.preventDefault();
        return;
      }
      if (!matchPickUpKey(event) || !movable(item)) return;
      event.preventDefault();
      setSelected(day);
      setMove(pickUp(item, day));
    },
    onKeyUp: (event: ReactKeyboardEvent) => {
      // Space presses a button when it is let go: here it picks the task up instead.
      if (matchPickUpKey(event) && movable(item)) event.preventDefault();
    },
  });

  const choose = (day: string, focus: boolean) => {
    if (focus) focusDay.current = day;
    setSelected(day);
  };

  const onDayKey = (event: ReactKeyboardEvent, day: string) => {
    if (move.kind !== "idle") return;
    const key = matchCalendarKey(event);
    if (key === null) return;
    event.preventDefault();
    const into = (weekdayOf(day) - start + 7) % 7;
    const next =
      key.kind === "days"
        ? addDays(day, key.days)
        : key.kind === "month"
          ? shiftMonth(day, key.step)
          : addDays(day, key.kind === "weekStart" ? -into : 6 - into);
    choose(next, true);
  };

  const openDaily = (day: string) => {
    const row = daily.get(day);
    if (day === today) onOpenToday();
    else if (row !== undefined) onOpenNote({ folder: { path: row.path }, id: row.id });
  };

  const cell = (day: string) => {
    const items = byDay.get(day) ?? [];
    const open = items.filter((item) => !item.task.done).length;
    const visible = items.length > CHIPS ? items.slice(0, CHIPS - 1) : items;
    const classes = ["cal-cell"];
    if (monthOf(day) !== month) classes.push("is-outside");
    if (day === today) classes.push("is-today");
    if (day === selected) classes.push("is-selected");
    if ((move.kind === "dragging" || move.kind === "carrying") && move.target === day) {
      classes.push("is-target");
    }
    const count = open > 0 ? `, ${t("tasks.count", { count: String(open) })}` : "";
    const note = daily.has(day) ? `, ${t("calendar.dailyNote")}` : "";
    return (
      <div
        key={day}
        role="gridcell"
        aria-selected={day === selected}
        className={classes.join(" ")}
        data-day={day}
        onClick={(event) => {
          if (event.target instanceof Element && event.target.closest(".cal-chip") === null) {
            choose(day, false);
          }
        }}
      >
        <div className="cal-cell-head">
          <button
            type="button"
            className="cal-day"
            tabIndex={day === shown ? 0 : -1}
            aria-current={day === today ? "date" : undefined}
            aria-label={`${longDay(day)}${count}${note}`}
            onKeyDown={(event) => {
              onDayKey(event, day);
            }}
          >
            {Number(day.slice(8))}
          </button>
          {daily.has(day) && (
            <button
              type="button"
              className="cal-daily cal-chip"
              tabIndex={-1}
              title={t("calendar.dailyNote")}
              aria-label={`${t("calendar.dailyNote")}: ${longDay(day)}`}
              onClick={() => {
                openDaily(day);
              }}
            >
              <NoteIcon size={12} />
            </button>
          )}
        </div>
        {visible.map((item) => {
          const label = taskLabel(item.task.text) || t("tasks.noText");
          const edge: Record<string, string> = {
            "--note-edge": noteTone(item.group.color, theme).edge,
          };
          const chip = ["cal-chip", "cal-task"];
          if (item.task.done) chip.push("is-done");
          if (day < today && !item.task.done) chip.push("is-overdue");
          return (
            <button
              key={itemKey(item)}
              type="button"
              tabIndex={-1}
              className={chip.join(" ")}
              style={edge}
              title={`${label}\n${t("tasks.openIn", { title: item.group.title })}`}
              {...taskProps(item, day)}
            >
              {item.task.time !== null && (
                <span className="cal-time">{formatTime(item.task.time, language)}</span>
              )}
              {label}
            </button>
          );
        })}
        {items.length > visible.length && (
          <button
            type="button"
            className="cal-chip cal-more"
            tabIndex={-1}
            onClick={() => {
              choose(day, false);
            }}
          >
            {t("calendar.more", { count: String(items.length - visible.length) })}
          </button>
        )}
        {(items.length > 0 || daily.has(day)) && (
          <span className="cal-dots" aria-hidden="true">
            {daily.has(day) && <span className="cal-dot is-note" />}
            {items.slice(0, CHIPS).map((item) => (
              <span
                key={itemKey(item)}
                className={day < today && !item.task.done ? "cal-dot is-overdue" : "cal-dot"}
              />
            ))}
          </span>
        )}
      </div>
    );
  };

  const chosen = byDay.get(selected) ?? [];
  const carried = move.kind === "carrying" ? move : null;

  return (
    <DayPage
      title={t("calendar.title")}
      scopeLabel={scopeLabel}
      writable={writable}
      load={load}
      onRetry={retry}
      onBack={onBack}
    >
      <div className="cal-bar">
        <h2 id={`${ids}-month`} className="cal-month" aria-live="polite">
          {monthName}
        </h2>
        <button
          type="button"
          className="secondary-button cal-today"
          onClick={() => {
            choose(today, false);
          }}
        >
          {t("tasks.due.today")}
        </button>
        <button
          type="button"
          className="icon-button"
          aria-label={t("calendar.prev")}
          title={t("calendar.prev")}
          onClick={() => {
            choose(shiftMonth(selected, -1), false);
          }}
        >
          <BackIcon />
        </button>
        <button
          type="button"
          className="icon-button cal-next"
          aria-label={t("calendar.next")}
          title={t("calendar.next")}
          onClick={() => {
            choose(shiftMonth(selected, 1), false);
          }}
        >
          <BackIcon />
        </button>
      </div>
      <div
        ref={grid}
        role="grid"
        className={holding && move.kind !== "pressed" ? "cal-grid is-moving" : "cal-grid"}
        aria-labelledby={`${ids}-month`}
      >
        <div role="row" className="cal-week">
          {(weeks[0] ?? []).map((day) => (
            <span key={day} role="columnheader" className="cal-weekday">
              {weekdays.format(localNoon(day))}
            </span>
          ))}
        </div>
        {weeks.map((week) => (
          <div key={week[0]} role="row" className="cal-week">
            {week.map(cell)}
          </div>
        ))}
      </div>
      <p className="cal-carry" role="status">
        {carried === null ? "" : t("calendar.carry", { date: longDay(carried.target) })}
      </p>
      <section className="due-section cal-list" aria-labelledby={`${ids}-day`}>
        <div className="day-head">
          <h2 id={`${ids}-day`} className="day-date">
            {longDay(selected)}
          </h2>
          {(daily.has(selected) || selected === today) && (
            <button
              type="button"
              className="secondary-button day-daily"
              onClick={() => {
                openDaily(selected);
              }}
            >
              <CalendarIcon size={14} />
              {selected === today ? t("tray.today") : t("calendar.dailyNote")}
            </button>
          )}
        </div>
        {chosen.length === 0 ? (
          load.state === "ready" && <p className="day-free">{t("calendar.dayEmpty")}</p>
        ) : (
          <>
            <ul className="task-items">
              {chosen.map((item) => (
                <TaskRow
                  key={itemKey(item)}
                  item={item}
                  language={language}
                  theme={theme}
                  today={today}
                  writable={writable}
                  showDate={false}
                  project={mixed ? projectLabel({ path: item.group.path }) : null}
                  onTick={() => {
                    tick(item.group, item.task);
                  }}
                  textProps={taskProps(item, selected)}
                />
              ))}
            </ul>
            {writable && <p className="cal-hint">{t("calendar.hint")}</p>}
          </>
        )}
      </section>
    </DayPage>
  );
}
