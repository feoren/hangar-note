import { describe, expect, it } from "vitest";

import type { OpenTasks } from "./api";
import {
  dueSections,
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

describe("the list by due date (ADR 0036)", () => {
  // Wednesday 2026-12-23, weeks starting on Monday: the week ends on Sunday 2026-12-27.
  const today = "2026-12-23";
  const dated: OpenTasks = {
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
          { line: 1, text: "milk", due: "2026-12-30" },
          { line: 2, text: "eggs" },
          { line: 3, text: "bread", due: "2026-12-22" },
          { line: 4, text: "butter", due: "2026-12-23" },
        ],
      },
      {
        folderKey: "general",
        path: null,
        id: "b",
        title: "Work",
        version: "v2",
        updatedAt: 5,
        color: "sky",
        onDesktop: false,
        tasks: [
          { line: 0, text: "report", due: "2026-12-25" },
          { line: 1, text: "mail", due: "2026-12-21" },
          { line: 2, text: "call", due: "2026-12-21" },
          { line: 5, text: "plan" },
        ],
      },
    ],
  };

  function sections(answer: OpenTasks) {
    const load = readyFrom(answer);
    if (load.state !== "ready") throw new Error("not ready");
    return dueSections(load.groups, today, 1);
  }

  it("keeps the page as it was without a single date", () => {
    const plain: OpenTasks = {
      cut: false,
      notes: dated.notes.map((note) => ({
        ...note,
        tasks: note.tasks.map(({ line, text }) => ({ line, text })),
      })),
    };
    expect(sections(plain)).toBeNull();
  });

  it("reads a missing date as none", () => {
    const load = readyFrom(dated);
    if (load.state !== "ready") throw new Error("not ready");
    expect(load.groups[0]?.tasks.map((task) => task.due)).toEqual([
      "2026-12-30",
      null,
      "2026-12-22",
      "2026-12-23",
    ]);
  });

  it("groups by overdue, today, this week, later and no date", () => {
    const found = sections(dated) ?? [];
    expect(
      found.map((section) => [
        section.bucket,
        section.groups.map((group) => [group.title, group.tasks.map((task) => task.text)]),
      ]),
    ).toEqual([
      [
        "overdue",
        [
          ["Work", ["mail", "call"]],
          ["Shopping", ["bread"]],
        ],
      ],
      ["today", [["Shopping", ["butter"]]]],
      ["week", [["Work", ["report"]]]],
      ["later", [["Shopping", ["milk"]]]],
      [
        "none",
        [
          ["Shopping", ["eggs"]],
          ["Work", ["plan"]],
        ],
      ],
    ]);
  });

  it("drops the groups nothing falls into", () => {
    const first = dated.notes[0];
    if (first === undefined) throw new Error("no note");
    const only: OpenTasks = {
      cut: false,
      notes: [{ ...first, tasks: [{ line: 1, text: "milk", due: "2026-12-30" }] }],
    };
    expect((sections(only) ?? []).map((section) => section.bucket)).toEqual(["later"]);
  });

  it("orders the tasks of a group by date, then by line", () => {
    const found = sections(dated) ?? [];
    const overdue = found[0]?.groups.find((group) => group.id === "b");
    expect(overdue?.tasks.map((task) => task.line)).toEqual([1, 2]);
  });

  it("keeps the note's own order for tasks without a date", () => {
    const none = (sections(dated) ?? []).find((section) => section.bucket === "none");
    expect(none?.groups[1]?.tasks.map((task) => task.line)).toEqual([5]);
  });

  it("keeps a task in its group after it was ticked here, and counts only open ones", () => {
    const key = groupKey({ folderKey: "general", id: "a" });
    const ticked = withTask(readyFrom(dated), key, 3, { done: true });
    if (ticked.state !== "ready") throw new Error("not ready");
    const overdue = dueSections(ticked.groups, today, 1)?.[0];
    const shopping = overdue?.groups.find((group) => group.id === "a");
    expect(shopping?.tasks.map((task) => [task.line, task.done])).toEqual([[3, true]]);
    expect(shopping === undefined ? -1 : openCount(shopping)).toBe(0);
  });

  it("moves a task when the day changes", () => {
    const load = readyFrom(dated);
    if (load.state !== "ready") throw new Error("not ready");
    const next = dueSections(load.groups, "2026-12-24", 1) ?? [];
    expect(next[0]?.groups.flatMap((group) => group.tasks.map((task) => task.text))).toEqual([
      "mail",
      "call",
      "bread",
      "butter",
    ]);
  });

  it("strips the date out of a task's label", () => {
    expect(taskLabel("Angebot schicken @2026-12-24")).toBe("Angebot schicken");
    expect(taskLabel("**send** 📅 2026-12-24 now")).toBe("send now");
  });
});

describe("a task with an image (ADR 0038)", () => {
  it("shows the alternative text only", () => {
    const path = `assets/${"a".repeat(64)}.png`;
    expect(taskLabel(`Call ![Ann](${path}) back`)).toBe("Call Ann back");
    expect(taskLabel(`![](${path})`)).toBe("");
  });
});
