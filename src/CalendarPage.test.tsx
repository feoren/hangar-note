// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { OpenTasks } from "./api";
import { createTranslator, I18nContext } from "./i18n";
import { localNoon } from "./dayViews";
import { todayTitle } from "./templates";

const api = vi.hoisted(() => ({ openTasks: vi.fn(), listNotes: vi.fn() }));
vi.mock("./api", () => ({ openTasks: api.openTasks, listNotes: api.listNotes }));

const { CalendarPage } = await import("./CalendarPage");
const { TodayPage } = await import("./TodayPage");

const t = createTranslator("de");
let root: Root;
let container: HTMLDivElement;
const onTick = vi.fn();
const onMove = vi.fn();
const onOpen = vi.fn();
const onBack = vi.fn();
const onOpenToday = vi.fn();
const onOpenNote = vi.fn();

function answer(dues: string[], onDesktop = false): OpenTasks {
  return {
    cut: false,
    notes: [
      {
        folderKey: "general",
        path: null,
        id: "a",
        title: "Plan",
        version: "v-a",
        updatedAt: 1,
        color: "mint",
        onDesktop,
        tasks: dues.map((due, line) => ({ line, text: `task ${String(line)} @${due}`, due })),
      },
    ],
  };
}

async function settle() {
  await act(async () => {
    for (let i = 0; i < 10; i++) await Promise.resolve();
  });
}

async function render(page: "calendar" | "today", writable = true) {
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  const shared = {
    folders: [{ path: null }],
    scopeLabel: "Privat",
    mixed: false,
    language: "de" as const,
    theme: "light" as const,
    writable,
    refresh: 0,
    projectLabel: () => "Allgemein",
    onOpen,
    onOpenNote,
    onOpenToday,
    onTick,
    onBack,
  };
  act(() => {
    root.render(
      <I18nContext.Provider value={t}>
        {page === "calendar" ? (
          <CalendarPage {...shared} onMove={onMove} />
        ) : (
          <TodayPage {...shared} now={Date.now()} />
        )}
      </I18nContext.Provider>,
    );
  });
  await settle();
}

const cell = (day: string) => {
  const found = container.querySelector<HTMLElement>(`[data-day="${day}"]`);
  if (!found) throw new Error(`no cell ${day}`);
  return found;
};
const listTask = () => {
  const found = container.querySelector<HTMLButtonElement>(".cal-list .task-text");
  if (!found) throw new Error("no task in the list");
  return found;
};

async function key(target: EventTarget, name: string, repeat = false) {
  act(() => {
    target.dispatchEvent(
      new KeyboardEvent("keydown", { key: name, repeat, bubbles: true, cancelable: true }),
    );
  });
  await settle();
}

async function pointer(target: EventTarget, type: string, x: number, y: number) {
  act(() => {
    target.dispatchEvent(
      new PointerEvent(type, { bubbles: true, button: 0, clientX: x, clientY: y }),
    );
  });
  await settle();
}

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  vi.setSystemTime(new Date(2026, 11, 23, 12, 0, 0));
  api.listNotes.mockResolvedValue([]);
  api.openTasks.mockResolvedValue(answer(["2026-12-23"]));
  onTick.mockResolvedValue({ kind: "done", version: "v-ticked" });
  onMove.mockResolvedValue(undefined);
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  vi.useRealTimers();
  vi.clearAllMocks();
  vi.restoreAllMocks();
});

describe("calendar (ADR 0062)", () => {
  it("starts the German week on Monday and counts what a full day leaves out", async () => {
    api.openTasks.mockResolvedValue(answer(Array<string>(5).fill("2026-12-24")));
    await render("calendar");
    expect(container.querySelector("[data-day]")?.getAttribute("data-day")).toBe("2026-11-30");
    expect(cell("2026-12-24").querySelectorAll(".cal-task")).toHaveLength(2);
    expect(cell("2026-12-24").querySelector(".cal-more")?.textContent).toBe(
      t("calendar.more", { count: "3" }),
    );
  });

  it("moves a task with the keyboard by the version it was picked up with", async () => {
    await render("calendar");
    await key(listTask(), " ");
    await key(window, "ArrowRight");
    await key(window, "ArrowDown");
    expect(cell("2026-12-31").className).toContain("is-target");
    expect(onMove).not.toHaveBeenCalled();
    await key(window, "Enter");
    expect(onMove).toHaveBeenCalledWith(
      expect.objectContaining({ version: "v-a" }),
      expect.objectContaining({ line: 0, due: "2026-12-23" }),
      "2026-12-31",
    );
  });

  it("neither picks up nor drops while Space or Enter is held down", async () => {
    await render("calendar");
    await key(listTask(), " ", true);
    expect(container.querySelector(".is-target")).toBeNull();
    await key(listTask(), " ");
    await key(window, "ArrowRight", true);
    await key(window, " ", true);
    await key(window, "Enter", true);
    expect(onMove).not.toHaveBeenCalled();
    expect(cell("2026-12-24").className).toContain("is-target");
  });

  it("ends a keyboard move with Escape without leaving the page", async () => {
    await render("calendar");
    await key(listTask(), " ");
    await key(window, "ArrowRight");
    await key(window, "Escape");
    expect(container.querySelector(".is-target")).toBeNull();
    expect(onMove).not.toHaveBeenCalled();
    expect(onBack).not.toHaveBeenCalled();
    await key(window, "Escape");
    expect(onBack).toHaveBeenCalledTimes(1);
  });

  it("drags a task onto another day, and Escape ends a drag", async () => {
    await render("calendar");
    const target = cell("2026-12-28");
    document.elementFromPoint = () => target;
    const chip = () => cell("2026-12-23").querySelector<HTMLButtonElement>(".cal-task");
    const start = chip();
    if (!start) throw new Error("no chip");
    await pointer(start, "pointerdown", 0, 0);
    await pointer(window, "pointermove", 40, 0);
    await key(window, "Escape");
    await pointer(window, "pointerup", 40, 0);
    expect(onMove).not.toHaveBeenCalled();
    await pointer(start, "pointerdown", 0, 0);
    await pointer(window, "pointermove", 40, 0);
    await pointer(window, "pointerup", 40, 0);
    expect(onMove).toHaveBeenCalledWith(expect.anything(), expect.anything(), "2026-12-28");
    expect(onOpen).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(target.querySelector(".cal-day"));
  });

  it.each([
    ["read only notes", false, false],
    ["a note on the desktop", true, true],
  ])("moves and ticks nothing in %s", async (_, writable, onDesktop) => {
    api.openTasks.mockResolvedValue(answer(["2026-12-23"], onDesktop));
    await render("calendar", writable);
    await key(listTask(), " ");
    await key(window, "ArrowRight");
    await key(window, "Enter");
    expect(onMove).not.toHaveBeenCalled();
    expect(container.querySelector<HTMLInputElement>(".task-box")?.disabled).toBe(true);
  });

  it("opens the note of a past day without making one", async () => {
    const title = todayTitle(localNoon("2026-12-21"), "de");
    api.listNotes.mockResolvedValue([
      { folderKey: "general", path: null, id: "d", title, updatedAt: 1, color: "sky" },
    ]);
    await render("calendar");
    act(() => {
      cell("2026-12-21").querySelector<HTMLButtonElement>(".cal-daily")?.click();
    });
    expect(onOpenNote).toHaveBeenCalledWith({ folder: { path: null }, id: "d" });
    expect(onOpenToday).not.toHaveBeenCalled();
  });
});

describe("today (ADR 0062)", () => {
  it("lists overdue and today's tasks, ticks them and opens at the line", async () => {
    api.openTasks.mockResolvedValue(answer(["2026-12-23", "2026-12-20", "2027-01-05"]));
    await render("today");
    const texts = () => Array.from(container.querySelectorAll(".task-text"), (e) => e.textContent);
    expect(texts()).toEqual(["task 1", "task 0"]);
    act(() => {
      container.querySelector<HTMLButtonElement>(".task-text")?.click();
    });
    expect(onOpen).toHaveBeenCalledWith({ folder: { path: null }, id: "a" }, 1);
    act(() => {
      container.querySelector<HTMLInputElement>(".task-box")?.click();
    });
    await settle();
    expect(onTick).toHaveBeenCalledWith(expect.objectContaining({ version: "v-a" }), 1, true);
    expect(container.querySelector(".task-item.is-done")).not.toBeNull();
  });

  it("says kindly that nothing is due, and regroups after midnight", async () => {
    api.openTasks.mockResolvedValue(answer(["2026-12-24"]));
    await render("today");
    expect(container.querySelector(".day-free")?.textContent).toBe(t("day.nothing"));
    act(() => {
      vi.advanceTimersByTime(13 * 60 * 60 * 1000);
    });
    expect(container.querySelector(".day-free")).toBeNull();
    expect(container.querySelectorAll(".task-text")).toHaveLength(1);
  });
});
