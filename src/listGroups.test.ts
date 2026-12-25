import { describe, expect, it } from "vitest";

import { createTranslator, LANGUAGES } from "./i18n";
import { dateGroup, groupHeading, groupRows, sortRows, weekStart } from "./listGroups";

const at = (year: number, month: number, day: number, hour = 12, minute = 0) =>
  new Date(year, month - 1, day, hour, minute).getTime();

const row = (title: string, updatedAt: number | null, pinned = false) => ({
  title,
  updatedAt,
  pinned,
});

/** Thursday, 17 December 2026. */
const NOW = at(2026, 12, 17);

describe("weekStart", () => {
  it("matches what Intl knows about each language's main region", () => {
    for (const language of LANGUAGES) {
      const locale = new Intl.Locale(language).maximize();
      const info: unknown = Reflect.get(locale, "weekInfo") ?? callWeekInfo(locale);
      if (typeof info !== "object" || info === null || !("firstDay" in info)) continue;
      expect(weekStart(language), language).toBe(info.firstDay === 7 ? 0 : 1);
    }
  });
});

function callWeekInfo(locale: Intl.Locale): unknown {
  const read: unknown = Reflect.get(locale, "getWeekInfo");
  return typeof read === "function" ? Reflect.apply(read, locale, []) : undefined;
}

describe("dateGroup", () => {
  const group = (time: number | null, now = NOW, language: "de" | "en" = "de") =>
    dateGroup(row("a", time), now, language);

  it("sorts a note into today, yesterday, this week, this month and months", () => {
    expect(group(at(2026, 12, 17, 0, 0))).toBe("today");
    expect(group(at(2026, 12, 16, 23, 59))).toBe("yesterday");
    expect(group(at(2026, 12, 14))).toBe("week");
    expect(group(at(2026, 12, 13))).toBe("month");
    expect(group(at(2026, 12, 1))).toBe("month");
    expect(group(at(2026, 11, 30))).toBe("month:2026-11");
    expect(group(at(2025, 12, 17))).toBe("month:2025-12");
    expect(group(null)).toBe("undated");
    expect(dateGroup(row("a", null, true), NOW, "de")).toBe("pinned");
  });

  it("starts the week as the language does", () => {
    // Sunday 13 December: the first day of this week in English, last week in German.
    expect(group(at(2026, 12, 13), NOW, "en")).toBe("week");
    expect(group(at(2026, 12, 13), NOW, "de")).toBe("month");
  });

  it("keeps a week that began last month together", () => {
    // Thursday 3 December 2026: Monday was 30 November.
    expect(group(at(2026, 11, 30), at(2026, 12, 3))).toBe("week");
  });

  it("counts a time ahead of the clock as today", () => {
    expect(group(at(2026, 12, 18))).toBe("today");
  });

  it("changes at midnight and counts calendar days across a clock change", () => {
    const note = at(2026, 3, 28, 23, 30);
    expect(group(note, at(2026, 3, 28, 23, 59))).toBe("today");
    expect(group(note, at(2026, 3, 29, 0, 0))).toBe("yesterday");
    // The day of the European clock change has 23 hours, the one in October 25.
    expect(group(note, at(2026, 3, 29, 23, 30))).toBe("yesterday");
    expect(group(at(2026, 10, 25, 0, 30), at(2026, 10, 26, 23, 30))).toBe("yesterday");
  });
});

describe("sortRows and groupRows", () => {
  const rows = [
    row("Zettel 10", at(2026, 12, 17)),
    row("zettel 2", at(2026, 11, 2)),
    row("Alt", null),
    row("Pin b", at(2025, 1, 1), true),
    row("Pin a", at(2024, 1, 1), true),
  ];

  it("sorts by the last change with pinned notes on top", () => {
    expect(sortRows(rows, "changed", "de").map((each) => each.title)).toEqual([
      "Pin b",
      "Pin a",
      "Zettel 10",
      "zettel 2",
      "Alt",
    ]);
  });

  it("sorts by title with numbers in order and pinned notes on top", () => {
    expect(sortRows(rows, "title", "de").map((each) => each.title)).toEqual([
      "Pin a",
      "Pin b",
      "Alt",
      "zettel 2",
      "Zettel 10",
    ]);
  });

  it("has only the groups that have rows", () => {
    const sorted = sortRows(rows, "changed", "de");
    expect(groupRows(sorted, "changed", NOW, "de")).toEqual([
      { key: "pinned", start: 0 },
      { key: "today", start: 2 },
      { key: "month:2026-11", start: 3 },
      { key: "undated", start: 4 },
    ]);
  });

  it("has no date groups by title", () => {
    const sorted = sortRows(rows, "title", "de");
    expect(groupRows(sorted, "title", NOW, "de")).toEqual([
      { key: "pinned", start: 0 },
      { key: "others", start: 2 },
    ]);
    expect(groupRows([row("a", 1)], "title", NOW, "de")).toEqual([{ key: "titles", start: 0 }]);
    expect(groupRows([], "changed", NOW, "de")).toEqual([]);
  });
});

describe("groupHeading", () => {
  const t = createTranslator("de");
  it("names a month, with the year only for another year", () => {
    expect(groupHeading("month:2026-11", t, NOW, "de")).toBe("November");
    expect(groupHeading("month:2025-3", t, NOW, "de")).toBe("März 2025");
    expect(groupHeading("month:2026-11", t, NOW, "es")).toBe("Noviembre");
    expect(groupHeading("today", t, NOW, "de")).toBe("Heute");
  });
});
