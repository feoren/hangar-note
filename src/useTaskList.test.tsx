// @vitest-environment happy-dom
import { act, useEffect } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { OpenTasks } from "./api";
import type { TaskGroup, TaskItem } from "./openTasks";

const api = vi.hoisted(() => ({ openTasks: vi.fn() }));
vi.mock("./api", () => ({ openTasks: api.openTasks }));

const { useTaskList } = await import("./useTaskList");

let root: Root;
let list: ReturnType<typeof useTaskList>;
const onTick = vi.fn();
const onMove = vi.fn();
const FOLDERS = [{ path: null }];

function answer(version: string): OpenTasks {
  return {
    cut: false,
    notes: [
      {
        folderKey: "general",
        path: null,
        id: "a",
        title: "Plan",
        version,
        updatedAt: 1,
        color: "mint",
        onDesktop: false,
        tasks: [
          { line: 0, text: "one", due: "2026-12-01" },
          { line: 1, text: "two", due: "2026-12-01" },
        ],
      },
    ],
  };
}

function Probe({ refresh }: { refresh: number }) {
  const now = useTaskList(FOLDERS, refresh, onTick, onMove);
  useEffect(() => {
    list = now;
  });
  return null;
}

async function settle(run: () => void = () => undefined) {
  await act(async () => {
    run();
    for (let i = 0; i < 20; i++) await Promise.resolve();
  });
}

const show = (refresh: number) =>
  settle(() => {
    root.render(<Probe refresh={refresh} />);
  });

/** The note and its task `at` as the list shows them now. */
function shown(at: number): [TaskGroup, TaskItem] {
  const group = list.load.state === "ready" ? list.load.groups[0] : undefined;
  const task = group?.tasks[at];
  if (!group || !task) throw new Error("no task");
  return [group, task];
}

beforeEach(async () => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  api.openTasks.mockResolvedValue(answer("A"));
  root = createRoot(document.createElement("div"));
  await show(0);
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  vi.clearAllMocks();
  vi.restoreAllMocks();
});

describe("writes one after the other", () => {
  it("moves after a tick and its untick brought the note back to its old content", async () => {
    onTick.mockResolvedValueOnce({ kind: "done", version: "B" });
    onTick.mockResolvedValueOnce({ kind: "done", version: "A" });
    const stale = shown(1);
    await settle(() => {
      list.tick(...shown(0));
    });
    await settle(() => {
      list.tick(...shown(0));
    });
    await settle(() => {
      list.move(...stale, "2026-12-02");
    });
    expect(onMove).toHaveBeenCalledWith(
      expect.objectContaining({ version: "A" }),
      stale[1],
      "2026-12-02",
    );
  });

  it("sends a second quick move with the version the first one wrote", async () => {
    onMove.mockResolvedValueOnce("B").mockResolvedValueOnce("C");
    const first = shown(0);
    const second = shown(1);
    await settle(() => {
      list.move(...first, "2026-12-02");
      list.move(...second, "2026-12-03");
    });
    expect(onMove.mock.calls[1]?.[0]).toMatchObject({ version: "B" });
  });

  it("knows the written version before the list has loaded again", async () => {
    onMove.mockResolvedValue("B");
    await settle(() => {
      api.openTasks.mockReturnValue(new Promise(() => undefined));
      list.move(...shown(0), "2026-12-02");
    });
    await settle(() => {
      list.move(...shown(1), "2026-12-03");
    });
    expect(onMove.mock.calls[1]?.[0]).toMatchObject({ version: "B" });
  });

  it("takes a list loaded with old content at its word again", async () => {
    onMove.mockResolvedValue("B");
    await settle(() => {
      list.move(...shown(0), "2026-12-02");
    });
    // Another window wrote the old content back.
    await show(1);
    await settle(() => {
      list.move(...shown(0), "2026-12-02");
    });
    expect(onMove.mock.calls[1]?.[0]).toMatchObject({ version: "A" });
  });

  it("follows no write whose lines it does not know: a repeated tick", async () => {
    onTick.mockResolvedValueOnce({ kind: "repeated" }).mockResolvedValue({ kind: "changed" });
    const first = shown(0);
    const second = shown(1);
    await settle(() => {
      list.tick(...first);
      list.tick(...second);
    });
    expect(onTick.mock.calls[1]?.[0]).toMatchObject({ version: "A" });
  });
});
