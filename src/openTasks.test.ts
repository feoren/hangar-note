import { describe, expect, it } from "vitest";

import type { OpenTasks } from "./api";
import {
  groupKey,
  openCount,
  readyFrom,
  taskLabel,
  totalOpen,
  withTask,
  withVersion,
  type TasksLoad,
} from "./openTasks";

const answer: OpenTasks = {
  cut: false,
  notes: [
    {
      folderKey: "general",
      path: null,
      id: "a",
      title: "Shopping",
      version: "v1",
      updatedAt: 10,
      color: "mint",
      onDesktop: false,
      tasks: [
        { line: 1, text: "milk" },
        { line: 3, text: "eggs" },
      ],
    },
    {
      folderKey: "0123",
      path: "C:\\work",
      id: "b",
      title: "Work",
      version: "v9",
      updatedAt: 5,
      color: "sky",
      onDesktop: true,
      tasks: [{ line: 0, text: "report" }],
    },
  ],
};

describe("the list of open tasks (ADR 0016)", () => {
  it("starts with nothing ticked", () => {
    const load = readyFrom(answer);
    expect(load.state).toBe("ready");
    expect(totalOpen(load)).toBe(3);
    if (load.state !== "ready") return;
    expect(load.groups[0]?.tasks.every((task) => !task.done && !task.busy)).toBe(true);
    expect(load.groups[1]?.onDesktop).toBe(true);
  });

  it("ticks one task of one note and keeps it in the list", () => {
    const key = groupKey({ folderKey: "general", id: "a" });
    const busy = withTask(readyFrom(answer), key, 3, { busy: true });
    const done = withVersion(withTask(busy, key, 3, { busy: false, done: true }), key, "v2");
    if (done.state !== "ready") throw new Error("not ready");
    const group = done.groups[0];
    expect(group?.version).toBe("v2");
    expect(group?.tasks.map((task) => [task.line, task.done, task.busy])).toEqual([
      [1, false, false],
      [3, true, false],
    ]);
    expect(group === undefined ? -1 : openCount(group)).toBe(1);
    expect(totalOpen(done)).toBe(2);
    // The other note is untouched.
    expect(done.groups[1]?.version).toBe("v9");
  });

  it("leaves a list that is not ready as it is", () => {
    const loading: TasksLoad = { state: "loading" };
    expect(withTask(loading, "x", 0, { done: true })).toBe(loading);
    expect(withVersion(loading, "x", "v")).toBe(loading);
    expect(totalOpen(loading)).toBe(0);
  });

  it("shows a task's text as plain words", () => {
    expect(taskLabel("call **Anna** about [[Plan B]]")).toBe("call Anna about Plan B");
    expect(taskLabel("  `code`   ~~old~~ _new_ ")).toBe("code old new");
    expect(taskLabel("<b>x</b>")).toBe("<b>x</b>");
  });
});
