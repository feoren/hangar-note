import { describe, expect, it } from "vitest";

import { carryBy, dropOf, IDLE, pickUp, pointerAt, press } from "./calendarMove";
import { dailyNotes, localNoon, monthGrid, recentNotes, shiftMonth, todayItems } from "./dayViews";
import type { TaskGroup } from "./openTasks";
import { matchCalendarKey, matchCarryKey, matchPickUpKey } from "./shortcuts";
import { todayTitle } from "./templates";

function group(id: string, dues: (string | null)[]): TaskGroup {
  return {
    folderKey: "general",
    path: null,
    id,
    title: id,
    version: "v",
    updatedAt: 1,
    color: "mint",
    onDesktop: false,
    tasks: dues.map((due, line) => ({
      line,
      text: `t${String(line)}`,
      due,
      time: null,
      repeat: null,
      done: false,
      busy: false,
    })),
  };
}

describe("today", () => {
  it("splits overdue from today, by day, and leaves later and undated out", () => {
    const groups = [group("a", ["2026-12-25", "2026-12-20", null]), group("b", ["2026-12-19"])];
    groups.push(group("c", ["2026-12-26"]));
    const found = todayItems(groups, "2026-12-25");
    expect(found.overdue.map((item) => item.task.due)).toEqual(["2026-12-19", "2026-12-20"]);
    expect(found.today.map((item) => item.group.id)).toEqual(["a"]);
  });

  it("lists the notes changed last first", () => {
    const rows = [{ updatedAt: 1 }, { updatedAt: null }, { updatedAt: 3 }, { updatedAt: 2 }];
    expect(recentNotes(rows, 2)).toEqual([{ updatedAt: 3 }, { updatedAt: 2 }]);
  });
});

describe("month", () => {
  it("has whole weeks from the week's start of the language", () => {
    const monday = monthGrid("2026-12", 1);
    expect(monday[0]?.[0]).toBe("2026-11-30");
    expect(monday.at(-1)?.at(-1)).toBe("2027-01-03");
    const sunday = monthGrid("2026-11", 0);
    expect(sunday[0]?.[0]).toBe("2026-11-01");
    expect(sunday.flat()).toContain("2026-11-30");
    expect(sunday.every((week) => week.length === 7)).toBe(true);
    // February 2027 starts on a Monday and takes exactly four weeks.
    expect(monthGrid("2027-02", 1)).toHaveLength(4);
  });

  it("counts every day once across the clock changes", () => {
    for (const month of ["2026-03", "2026-10"]) {
      const days = monthGrid(month, 1).flat();
      expect(new Set(days).size).toBe(days.length);
      expect(days.filter((day) => day.startsWith(month))).toHaveLength(31);
    }
  });

  it("goes a month on to the same day or the last one", () => {
    expect(shiftMonth("2027-01-31", 1)).toBe("2027-02-28");
    expect(shiftMonth("2026-12-15", 1)).toBe("2027-01-15");
    expect(shiftMonth("2027-01-15", -1)).toBe("2026-12-15");
  });

  it("finds a day's note by its title, the newest of two", () => {
    const title = todayTitle(localNoon("2026-12-24"), "de");
    const rows = [
      { title, updatedAt: 1, id: "old" },
      { title, updatedAt: 2, id: "new" },
      { title: "Other", updatedAt: 3, id: "x" },
    ];
    const found = dailyNotes(["2026-12-23", "2026-12-24"], rows, "de");
    expect([...found].map(([day, row]) => [day, row.id])).toEqual([["2026-12-24", "new"]]);
  });
});

describe("moving a task", () => {
  it("is a click until the pointer went 5 px", () => {
    const pressed = press("x", "2026-12-01", 10, 10);
    expect(pointerAt(pressed, 13, 13, "2026-12-02")).toBe(pressed);
    expect(dropOf(pressed)).toBeNull();
    const dragging = pointerAt(pressed, 15, 10, "2026-12-02");
    expect(dropOf(dragging)).toEqual({ item: "x", day: "2026-12-02" });
    expect(dropOf(pointerAt(dragging, 90, 90, null))).toBeNull();
    expect(dropOf(pointerAt(dragging, 90, 90, "2026-12-01"))).toBeNull();
  });

  it("carries by days and weeks across the month", () => {
    const carried = carryBy(carryBy(pickUp("x", "2026-12-30"), 1), 7);
    expect(dropOf(carried)).toEqual({ item: "x", day: "2027-01-07" });
    expect(carryBy(IDLE, 1)).toBe(IDLE);
  });

  it("has its keys", () => {
    const key = (name: string, extra = {}) => ({
      key: name,
      code: "",
      ctrlKey: false,
      metaKey: false,
      altKey: false,
      shiftKey: false,
      ...extra,
    });
    expect(matchPickUpKey(key(" "))).toBe(true);
    expect(matchPickUpKey(key(" ", { ctrlKey: true }))).toBe(false);
    expect(matchCarryKey(key("ArrowUp"))).toEqual({ kind: "days", days: -7 });
    expect(matchCarryKey(key("Enter"))).toEqual({ kind: "drop" });
    expect(matchCarryKey(key("Escape"))).toEqual({ kind: "cancel" });
    expect(matchCarryKey(key("Tab", { shiftKey: true }))).toEqual({ kind: "leave" });
    expect(matchCarryKey(key("a"))).toBeNull();
    expect(matchCalendarKey(key("PageDown"))).toEqual({ kind: "month", step: 1 });
    expect(matchCalendarKey(key("ArrowLeft", { altKey: true }))).toBeNull();
  });
});
