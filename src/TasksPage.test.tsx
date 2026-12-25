// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { OpenTasks } from "./api";
import { createTranslator, I18nContext } from "./i18n";

const api = vi.hoisted(() => ({ openTasks: vi.fn() }));
vi.mock("./api", () => ({ openTasks: api.openTasks }));

const { TasksPage } = await import("./TasksPage");

const t = createTranslator("de");
let root: Root;
let container: HTMLDivElement;
const onTick = vi.fn();

function note(
  id: string,
  title: string,
  tasks: { line: number; text: string; due?: string; time?: string; repeat?: string }[],
) {
  return {
    folderKey: "general",
    path: null,
    id,
    title,
    version: `v-${id}`,
    updatedAt: 10,
    color: "mint" as const,
    onDesktop: false,
    tasks: tasks.map((task) => ({ ...task, due: task.due ?? null })),
  };
}

async function render(answer: OpenTasks, language: "de" | "en" = "de") {
  api.openTasks.mockResolvedValue(answer);
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  await show(0, language);
}

async function show(refresh: number, language: "de" | "en" = "de") {
  await act(async () => {
    root.render(
      <I18nContext.Provider value={createTranslator(language)}>
        <TasksPage
          folders={[{ path: null }]}
          scopeLabel="Privat"
          mixed={false}
          language={language}
          theme="light"
          writable
          refresh={refresh}
          projectLabel={() => "Allgemein"}
          onOpen={vi.fn()}
          onTick={onTick}
          onBack={vi.fn()}
        />
      </I18nContext.Provider>,
    );
    for (let i = 0; i < 10; i++) await Promise.resolve();
  });
}

function headings(): string[] {
  return Array.from(container.querySelectorAll(".due-heading")).map((each) => each.textContent);
}

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  // Wednesday 2026-12-23, noon, local time.
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  vi.setSystemTime(new Date(2026, 11, 23, 12, 0, 0));
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  vi.useRealTimers();
  vi.clearAllMocks();
});

describe("open tasks by due date (ADR 0036)", () => {
  const dated: OpenTasks = {
    cut: false,
    notes: [
      note("a", "Einkaufen", [
        { line: 1, text: "Milch @2026-12-22", due: "2026-12-22" },
        { line: 2, text: "Eier" },
        { line: 3, text: "Brot @2026-12-23", due: "2026-12-23" },
      ]),
      note("b", "Arbeit", [{ line: 0, text: "Angebot @2026-12-30", due: "2026-12-30" }]),
    ],
  };

  it("looks as before without a single date", async () => {
    await render({
      cut: false,
      notes: [note("a", "Einkaufen", [{ line: 1, text: "Milch" }])],
    });
    expect(headings()).toEqual([]);
    expect(container.querySelectorAll(".task-group")).toHaveLength(1);
    expect(container.querySelector(".due-badge")).toBeNull();
  });

  it("groups by overdue, today, later and no date, with the empty groups left out", async () => {
    await render(dated);
    expect(headings()).toEqual([
      t("tasks.group.overdue"),
      t("tasks.group.today"),
      t("tasks.group.later"),
      t("tasks.group.none"),
    ]);
  });

  it("shows the date as a badge without the date in the text, and says overdue in words", async () => {
    await render(dated);
    const texts = Array.from(container.querySelectorAll(".task-text")).map(
      (each) => each.textContent,
    );
    expect(texts).toEqual(["Milch", "Brot", "Angebot", "Eier"]);
    const badges = Array.from(container.querySelectorAll(".due-badge"));
    expect(badges.map((each) => each.getAttribute("datetime"))).toEqual([
      "2026-12-22",
      "2026-12-23",
      "2026-12-30",
    ]);
    expect(badges[0]?.textContent).toMatch(/^Überfällig: /);
    expect(badges[0]?.classList.contains("is-overdue")).toBe(true);
    expect(badges[1]?.textContent).toBe(t("tasks.due.today"));
    expect(badges[2]?.classList.contains("is-overdue")).toBe(false);
  });

  it("groups again when the day changes while the page is open", async () => {
    await render(dated);
    expect(container.querySelectorAll(".due-heading")).toHaveLength(4);
    await act(async () => {
      vi.setSystemTime(new Date(2026, 11, 24, 0, 0, 5));
      await vi.advanceTimersByTimeAsync(12 * 60 * 60 * 1000 + 2000);
    });
    const names = headings();
    expect(names[0]).toBe(t("tasks.group.overdue"));
    // Brot (due the 23rd) is overdue now and Today is gone.
    expect(names).not.toContain(t("tasks.group.today"));
    expect(container.querySelectorAll(".task-group")[0]?.textContent).toContain("Brot");
  });

  it("ticks a task from a group through the note's version", async () => {
    onTick.mockResolvedValue({ kind: "done", version: "v2" });
    await render(dated);
    const box = container.querySelector<HTMLInputElement>(".task-box");
    await act(async () => {
      box?.click();
      await Promise.resolve();
    });
    expect(onTick).toHaveBeenCalledTimes(1);
    const call: unknown[] = onTick.mock.calls[0] ?? [];
    const [group, line, done] = call;
    expect(group).toMatchObject({ id: "a", version: "v-a" });
    expect([line, done]).toEqual([1, true]);
  });
});

describe("times and repeating tasks on the page (ADR 0046)", () => {
  const repeating: OpenTasks = {
    cut: false,
    notes: [
      note("a", "Pflanzen", [
        {
          line: 0,
          text: "Gießen @2026-12-23 09:00 @daily",
          due: "2026-12-23",
          time: "09:00",
          repeat: "daily",
        },
      ]),
    ],
  };

  it("shows the time with the day and the repeat in words", async () => {
    await render(repeating);
    expect(container.querySelector(".task-text")?.textContent).toBe("Gießen");
    const badges = Array.from(container.querySelectorAll(".due-badge"), (b) => b.textContent);
    expect(badges).toEqual(["Heute, 09:00", "Täglich"]);
  });

  it("loads again after a tick wrote the next turn", async () => {
    await render(repeating);
    onTick.mockResolvedValue({ kind: "repeated" });
    await act(async () => {
      container.querySelector<HTMLInputElement>(".task-box")?.click();
      for (let i = 0; i < 10; i++) await Promise.resolve();
    });
    expect(api.openTasks).toHaveBeenCalledTimes(2);
  });
});

describe("ticking while the list loads again", () => {
  it("never sends a newer version with the line number of an older list", async () => {
    const before: OpenTasks = {
      cut: false,
      notes: [
        note("x", "Erste", [{ line: 0, text: "a" }]),
        note("y", "Zweite", [{ line: 2, text: "b" }]),
      ],
    };
    // Another program put a line above the task of the second note.
    const after: OpenTasks = {
      cut: false,
      notes: [
        note("x", "Erste", [{ line: 0, text: "a" }]),
        { ...note("y", "Zweite", [{ line: 3, text: "b" }]), version: "v-y-new" },
      ],
    };
    let finish: (result: unknown) => void = () => undefined;
    onTick.mockImplementationOnce(() => new Promise((resolve) => (finish = resolve)));
    onTick.mockResolvedValue({ kind: "changed" });
    await render(before);
    const boxes = () => container.querySelectorAll<HTMLInputElement>(".task-box");
    await act(async () => {
      boxes()[0]?.click();
      boxes()[1]?.click();
      await Promise.resolve();
    });
    api.openTasks.mockResolvedValue(after);
    await show(1);
    await act(async () => {
      finish({ kind: "done", version: "v-x-ticked" });
      for (let i = 0; i < 10; i++) await Promise.resolve();
    });
    expect(onTick).toHaveBeenLastCalledWith(
      expect.objectContaining({ id: "y", version: "v-y" }),
      2,
      true,
    );
  });

  it("loads again when a tick was written while the list was loading", async () => {
    const list: OpenTasks = { cut: false, notes: [note("x", "Erste", [{ line: 0, text: "a" }])] };
    await render(list);
    // This load read the note before the tick and answers after it.
    let answer: (list: OpenTasks) => void = () => undefined;
    api.openTasks.mockImplementationOnce(() => new Promise((resolve) => (answer = resolve)));
    api.openTasks.mockResolvedValue({ cut: false, notes: [] });
    await show(1);
    onTick.mockResolvedValueOnce({ kind: "done", version: "v-x-ticked" });
    await act(async () => {
      container.querySelector<HTMLInputElement>(".task-box")?.click();
      for (let i = 0; i < 10; i++) await Promise.resolve();
    });
    await act(async () => {
      answer(list);
      for (let i = 0; i < 10; i++) await Promise.resolve();
    });
    expect(container.querySelector(".task-box")).toBeNull();
  });

  it("marks nothing in a list that was loaded with moved lines meanwhile", async () => {
    let finish: (result: unknown) => void = () => undefined;
    onTick.mockImplementationOnce(() => new Promise((resolve) => (finish = resolve)));
    await render({ cut: false, notes: [note("x", "Erste", [{ line: 2, text: "a" }])] });
    await act(async () => {
      container.querySelector<HTMLInputElement>(".task-box")?.click();
      await Promise.resolve();
    });
    api.openTasks.mockResolvedValue({
      cut: false,
      notes: [
        {
          ...note("x", "Erste", [
            { line: 2, text: "new above" },
            { line: 3, text: "a" },
          ]),
          version: "v-x-new",
        },
      ],
    });
    await show(1);
    await act(async () => {
      finish({ kind: "done", version: "v-x-ticked" });
      for (let i = 0; i < 10; i++) await Promise.resolve();
    });
    const checked = Array.from(
      container.querySelectorAll<HTMLInputElement>(".task-box"),
      (box) => box.checked,
    );
    expect(checked).toEqual([false, false]);
  });
});
