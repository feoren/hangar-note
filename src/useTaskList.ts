// The open tasks of the shown scopes, loaded and written one after the other (ADR 0016), for the
// pages that show them: the list of open tasks, "Today" and the calendar (ADR 0062). The writes go
// through the notes area against the version that was read.

import { useCallback, useEffect, useRef, useState } from "react";

import { openTasks, type NoteFolder } from "./api";
import {
  groupKey,
  readyFrom,
  withTask,
  withVersion,
  type TaskGroup,
  type TaskItem,
  type TasksLoad,
} from "./openTasks";

/**
 * What a tick came to: written with the new version, written with the next turn of a repeating
 * task (the list loads again), refused as changed, or failed otherwise.
 */
export type TickResult =
  | { kind: "done"; version: string }
  | { kind: "repeated" }
  | { kind: "changed" }
  | { kind: "failed" };

export type TickTask = (group: TaskGroup, line: number, done: boolean) => Promise<TickResult>;
/** What a move wrote: the note's new version, `null` when nothing was written. */
export type MoveTask = (group: TaskGroup, task: TaskItem, day: string) => Promise<string | null>;

export function useTaskList(
  folders: readonly NoteFolder[],
  refresh: number,
  onTick: TickTask,
  onMove?: MoveTask,
) {
  const [load, setLoad] = useState<TasksLoad>({ state: "loading" });
  const [attempt, setAttempt] = useState(0);
  /** Writes one after the other, so each sends the version the one before it brought back. */
  const queue = useRef<Promise<void>>(Promise.resolve());
  /**
   * Our own writes that left every line where it was (a tick, a move; never a repeating task's next
   * turn): the version written by the one it was written over, by note. Versions are hashes of the
   * content, so a write and its undo lead back to an old one: a new write ends what led on from it.
   */
  const written = useRef(new Map<string, string>());
  /** A load is on its way: a write that ends meanwhile may be missing in its answer. */
  const loading = useRef(false);
  const key = folders.map((folder) => folder.path ?? "").join("|");

  useEffect(() => {
    let live = true;
    loading.current = true;
    openTasks([...folders])
      .then((answer) => {
        if (!live) return;
        loading.current = false;
        // A version the list has just read is the note as it is: it leads nowhere further.
        for (const note of answer.notes) {
          written.current.delete(`${groupKey(note)}\n${note.version}`);
        }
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

  const retry = useCallback(() => {
    setLoad({ state: "loading" });
    setAttempt((n) => n + 1);
  }, []);

  /**
   * `group` as it was clicked, on the version our own writes made of it since. Never the version of
   * a list loaded meanwhile: its lines may have moved, and `group`'s line numbers are the old ones.
   */
  const current = (group: TaskGroup): TaskGroup => {
    const noteKey = groupKey(group);
    let { version } = group;
    const seen = new Set([version]);
    for (;;) {
      const next = written.current.get(`${noteKey}\n${version}`);
      if (next === undefined || seen.has(next)) return { ...group, version };
      version = next;
      seen.add(next);
    }
  };

  /**
   * Remembers a write that moved no line, and brings the list up to it (`mark`: what else changed)
   * if it still shows the version written over. A list loaded meanwhile is left as it was read.
   */
  const advance = (
    noteKey: string,
    from: string,
    to: string,
    mark: (load: TasksLoad) => TasksLoad = (load) => load,
  ) => {
    written.current.set(`${noteKey}\n${from}`, to);
    written.current.delete(`${noteKey}\n${to}`);
    setLoad((old) =>
      old.state === "ready" &&
      old.groups.some((each) => groupKey(each) === noteKey && each.version === from)
        ? withVersion(mark(old), noteKey, to)
        : old,
    );
    if (loading.current) setAttempt((n) => n + 1);
  };

  const tick = (group: TaskGroup, task: TaskItem) => {
    const noteKey = groupKey(group);
    const done = !task.done;
    setLoad((old) => withTask(old, noteKey, task.line, { busy: true }));
    queue.current = queue.current.then(async () => {
      const used = current(group);
      const result = await onTick(used, task.line, done);
      if (result.kind === "done") {
        advance(noteKey, used.version, result.version, (old) =>
          withTask(old, noteKey, task.line, { busy: false, done }),
        );
      } else if (result.kind === "changed" || result.kind === "repeated") {
        // Changed meanwhile, or a new turn of the task: the list shows the note as it is now.
        setAttempt((n) => n + 1);
      } else {
        setLoad((old) => withTask(old, noteKey, task.line, { busy: false }));
      }
    });
  };

  /** Moves a task as it was picked up to `day`, on the same rule of versions as a tick. */
  const move = (group: TaskGroup, task: TaskItem, day: string) => {
    if (onMove === undefined) return;
    const noteKey = groupKey(group);
    setLoad((old) => withTask(old, noteKey, task.line, { busy: true }));
    queue.current = queue.current.then(async () => {
      const used = current(group);
      const version = await onMove(used, task, day);
      if (version !== null) advance(noteKey, used.version, version);
      setAttempt((n) => n + 1);
    });
  };

  return { load, retry, tick, move };
}
