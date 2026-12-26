// The list of open tasks (ADR 0016) as a state with explicit steps: loading, failed, or ready with
// the notes the backend found (grouped, newest first) and what was ticked here since. Pure; the
// page (TasksPage.tsx) renders it and the notes area writes the ticks through the backend.
//
// A task ticked here stays in the list, ticked and struck through, until the list loads again: a
// tick by mistake is undone with a second click, and nothing jumps away under the pointer.

import type { NoteColor } from "./colors";
import type { OpenTasks } from "./api";
import {
  dueBucket,
  DUE_BUCKETS,
  parseRule,
  stripDue,
  type DueBucket,
  type Rule,
  type WeekStart,
} from "./dueDates";
import { withoutImageLinks } from "./noteImages";

export interface TaskItem {
  /** The 0-based line in the note's text as the backend read it. */
  line: number;
  text: string;
  /** The due date as `YYYY-MM-DD` (ADR 0036), `null` without one. */
  due: string | null;
  /** The time beside the date as `HH:MM` and the repeat word (ADR 0046). */
  time: string | null;
  repeat: Rule | null;
  /** Ticked here since the list loaded. */
  done: boolean;
  /** A tick of it is on its way to the backend. */
  busy: boolean;
}

export interface TaskGroup {
  folderKey: string;
  path: string | null;
  id: string;
  title: string;
  /** The version the tasks were read in, or the one the last tick here brought back. */
  version: string;
  updatedAt: number | null;
  color: NoteColor;
  onDesktop: boolean;
  /** The sign before the title (ADR 0079). */
  symbol?: string | undefined;
  tasks: TaskItem[];
}

export type TasksLoad =
  | { state: "loading" }
  | { state: "failed" }
  | { state: "ready"; groups: TaskGroup[]; cut: boolean };

/** The backend's answer as a ready list, nothing ticked yet. */
export function readyFrom(answer: OpenTasks): TasksLoad {
  return {
    state: "ready",
    cut: answer.cut,
    groups: answer.notes.map((note) => ({
      folderKey: note.folderKey,
      path: note.path,
      id: note.id,
      title: note.title,
      version: note.version,
      updatedAt: note.updatedAt,
      color: note.color,
      onDesktop: note.onDesktop,
      symbol: note.symbol,
      tasks: note.tasks.map((task) => ({
        line: task.line,
        text: task.text,
        due: task.due ?? null,
        time: task.time ?? null,
        repeat: task.repeat == null ? null : parseRule(task.repeat),
        done: false,
        busy: false,
      })),
    })),
  };
}

/** A note's key in the list: its scope key and ID. */
export function groupKey(group: Pick<TaskGroup, "folderKey" | "id">): string {
  return `${group.folderKey}\n${group.id}`;
}

function mapGroup(
  load: TasksLoad,
  key: string,
  change: (group: TaskGroup) => TaskGroup,
): TasksLoad {
  if (load.state !== "ready") return load;
  return {
    ...load,
    groups: load.groups.map((group) => (groupKey(group) === key ? change(group) : group)),
  };
}

/** The task on `line` of the note `key` with `change` applied. */
export function withTask(
  load: TasksLoad,
  key: string,
  line: number,
  change: Partial<Pick<TaskItem, "done" | "busy">>,
): TasksLoad {
  return mapGroup(load, key, (group) => ({
    ...group,
    tasks: group.tasks.map((task) => (task.line === line ? { ...task, ...change } : task)),
  }));
}

/** The version the note `key` has now, after a tick here. */
export function withVersion(load: TasksLoad, key: string, version: string): TasksLoad {
  return mapGroup(load, key, (group) => ({ ...group, version }));
}

/** How many of the group's tasks are still open here. */
export function openCount(group: TaskGroup): number {
  return group.tasks.filter((task) => !task.done).length;
}

/** All open tasks of the list, for its heading. */
export function totalOpen(load: TasksLoad): number {
  return load.state === "ready" ? load.groups.reduce((sum, group) => sum + openCount(group), 0) : 0;
}

/** The tasks of one due group, by the notes they lie in. */
export interface DueSection {
  bucket: DueBucket;
  groups: TaskGroup[];
}

/**
 * The list grouped by due date (ADR 0036): overdue, today, this week, later and without a date,
 * a group nothing falls into left out. Inside a group the notes come in the order of their
 * earliest day, and the tasks of a note by day, then by line; tasks without a date keep the list's
 * own order. `null` while no task has a date: the page then stays as it was, by note only.
 * A task ticked here stays in its group, so nothing jumps away under the pointer.
 */
export function dueSections(
  groups: readonly TaskGroup[],
  today: string,
  start: WeekStart,
): DueSection[] | null {
  if (!groups.some((group) => group.tasks.some((task) => task.due !== null))) return null;
  const sections: DueSection[] = [];
  for (const bucket of DUE_BUCKETS) {
    const members: { group: TaskGroup; first: string }[] = [];
    for (const group of groups) {
      const tasks = group.tasks.filter((task) => dueBucket(task.due, today, start) === bucket);
      if (tasks.length === 0) continue;
      // `sort` is stable: equal days and times keep their lines' order.
      const when = (task: TaskItem) => `${task.due ?? ""} ${task.time ?? ""}`;
      tasks.sort((a, b) => when(a).localeCompare(when(b)));
      members.push({ group: { ...group, tasks }, first: tasks[0]?.due ?? "" });
    }
    if (members.length === 0) continue;
    members.sort((a, b) => a.first.localeCompare(b.first));
    sections.push({ bucket, groups: members.map((member) => member.group) });
  }
  return sections;
}

/**
 * A task's text as plain words: the date that counts, Markdown marks and the brackets of links
 * go, an image is its alternative text, white space is one space. Only ever shown as text.
 */
export function taskLabel(text: string): string {
  return withoutImageLinks(stripDue(text))
    .replace(/\[\[([^[\]\n]+)\]\]/g, "$1")
    .replace(/[*_`~]+/g, "")
    .replace(/\s+/g, " ")
    .trim();
}
