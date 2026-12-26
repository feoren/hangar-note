import { describe, expect, it } from "vitest";

import cases from "./dueDates.cases.json";
import {
  addDays,
  dueBucket,
  dueLabel,
  dueSuggestions,
  formatDue,
  isoOf,
  lineDue,
  localIso,
  msUntilNextDay,
  nextWeekday,
  parseIso,
  stripDue,
  typedDue,
  weekEnd,
  weekStartOf,
} from "./dueDates";
import { LANGUAGES, type Translate } from "./i18n";

describe("lineDue (shared cases with the core)", () => {
  it.each(cases.lines.map((entry) => [entry.line, entry.due] as const))("%s", (line, due) => {
    expect(lineDue(line)?.date ?? null).toBe(due);
  });

  it("names the range of the token the date came from", () => {
    const line = "- [ ] Angebot schicken @2026-12-24 bald";
    const mark = lineDue(line);
    expect(mark).not.toBeNull();
    expect(line.slice(mark?.from, mark?.to)).toBe("@2026-12-24");
  });

  it("covers the whole Obsidian form, the emoji and the selector included", () => {
    const line = "- [ ] send 📅\uFE0F 2026-12-24 now";
    const mark = lineDue(line);
    expect(line.slice(mark?.from, mark?.to)).toBe("📅\uFE0F 2026-12-24");
  });

  it("counts positions in UTF-16 units of the line", () => {
    const line = "- [ ] 🍎🍎 @2026-12-24";
    const mark = lineDue(line);
    expect(line.slice(mark?.from, mark?.to)).toBe("@2026-12-24");
  });

  it("stays linear on a long line of backticks", () => {
    const line = `- [ ] ${"`a``b```c".repeat(20_000)} @2026-12-24`;
    expect(lineDue(line)?.date).toBe("2026-12-24");
  });
});

describe("stripDue", () => {
  it("takes the counting date out of a task's text", () => {
    expect(stripDue("Angebot schicken @2026-12-24")).toBe("Angebot schicken");
    expect(stripDue("@2026-12-24 Angebot schicken")).toBe("Angebot schicken");
    expect(stripDue("a @2026-12-24 b")).toBe("a b");
    expect(stripDue("a 📅 2026-12-24 b")).toBe("a b");
  });

  it("keeps an earlier date that does not count, and everything else", () => {
    expect(stripDue("a @2026-12-24 b @2026-12-25")).toBe("a @2026-12-24 b");
    expect(stripDue("no date")).toBe("no date");
    expect(stripDue("only @2026-02-30")).toBe("only @2026-02-30");
  });
});

describe("date arithmetic", () => {
  it("reads and writes ISO dates", () => {
    expect(parseIso("2026-12-24")).toEqual({ year: 2026, month: 12, day: 24 });
    expect(parseIso("2026-02-30")).toBeNull();
    expect(parseIso("tomorrow")).toBeNull();
    expect(isoOf(2026, 1, 5)).toBe("2026-01-05");
  });

  it("takes the local day of a moment", () => {
    expect(localIso(new Date(2026, 11, 24, 23, 59, 59))).toBe("2026-12-24");
    expect(localIso(new Date(2026, 0, 1, 0, 0, 0))).toBe("2026-01-01");
  });

  it("adds days across months, years and leap days", () => {
    expect(addDays("2026-12-31", 1)).toBe("2027-01-01");
    expect(addDays("2024-02-28", 1)).toBe("2024-02-29");
    expect(addDays("2023-02-28", 1)).toBe("2023-03-01");
    expect(addDays("2026-01-01", -1)).toBe("2025-12-31");
    expect(addDays("2026-03-29", 1)).toBe("2026-03-30");
  });

  it("finds the next weekday strictly after a day", () => {
    // 2026-12-20 is a Sunday.
    expect(nextWeekday("2026-12-20", 1)).toBe("2026-12-21");
    expect(nextWeekday("2026-12-21", 1)).toBe("2026-12-28");
    expect(nextWeekday("2026-12-26", 1)).toBe("2026-12-28");
  });

  it("counts the time to the next local midnight", () => {
    expect(msUntilNextDay(new Date(2026, 11, 24, 23, 59, 0))).toBe(60_000);
    expect(msUntilNextDay(new Date(2026, 11, 24, 0, 0, 0))).toBe(86_400_000);
  });
});

describe("weeks", () => {
  it("starts the week by the language", () => {
    expect(weekStartOf("de")).toBe(1);
    expect(weekStartOf("fr")).toBe(1);
    expect(weekStartOf("en")).toBe(0);
    expect(weekStartOf("ja")).toBe(0);
    expect(weekStartOf("zh")).toBe(1);
  });

  it("matches what Intl knows about each language's main region", () => {
    for (const language of LANGUAGES) {
      const locale = new Intl.Locale(language).maximize();
      const info: unknown = Reflect.get(locale, "weekInfo") ?? callWeekInfo(locale);
      if (typeof info !== "object" || info === null || !("firstDay" in info)) continue;
      expect(weekStartOf(language), language).toBe(info.firstDay === 7 ? 0 : 1);
    }
    for (const language of LANGUAGES) expect([0, 1]).toContain(weekStartOf(language));
  });

  it("ends the week of a day", () => {
    // Monday 2026-12-21 to Sunday 2026-12-27; Sunday 2026-12-20 starts the Sunday week.
    expect(weekEnd("2026-12-21", 1)).toBe("2026-12-27");
    expect(weekEnd("2026-12-27", 1)).toBe("2026-12-27");
    expect(weekEnd("2026-12-20", 1)).toBe("2026-12-20");
    expect(weekEnd("2026-12-20", 0)).toBe("2026-12-26");
    expect(weekEnd("2026-12-26", 0)).toBe("2026-12-26");
  });
});

describe("dueBucket", () => {
  const today = "2026-12-23"; // a Wednesday

  it("sorts a day against today and the week", () => {
    expect(dueBucket("2026-12-22", today, 1)).toBe("overdue");
    expect(dueBucket("2025-01-01", today, 1)).toBe("overdue");
    expect(dueBucket("2026-12-23", today, 1)).toBe("today");
    expect(dueBucket("2026-12-24", today, 1)).toBe("week");
    expect(dueBucket("2026-12-27", today, 1)).toBe("week");
    expect(dueBucket("2026-12-28", today, 1)).toBe("later");
    expect(dueBucket(null, today, 1)).toBe("none");
  });

  it("moves the end of the week with the first day", () => {
    expect(dueBucket("2026-12-26", today, 0)).toBe("week");
    expect(dueBucket("2026-12-27", today, 0)).toBe("later");
  });

  it("puts tomorrow into the next week on the last day of a week", () => {
    expect(dueBucket("2026-12-28", "2026-12-27", 1)).toBe("later");
  });
});

describe("suggestions", () => {
  it("offers today, tomorrow and the next Monday", () => {
    expect(dueSuggestions("2026-12-23")).toEqual([
      { kind: "today", date: "2026-12-23" },
      { kind: "tomorrow", date: "2026-12-24" },
      { kind: "nextMonday", date: "2026-12-28" },
    ]);
    // On a Monday the next one is a week away.
    expect(dueSuggestions("2026-12-21")[2]).toEqual({ kind: "nextMonday", date: "2026-12-28" });
  });
});

describe("typedDue", () => {
  it("finds the typed start after an at sign in a task line", () => {
    expect(typedDue("- [ ] send @")).toEqual({ typed: "" });
    expect(typedDue("- [ ] send @mo")).toEqual({ typed: "mo" });
    expect(typedDue("  1. [ ] @")).toEqual({ typed: "" });
    expect(typedDue("- [x] done @mor")).toEqual({ typed: "mor" });
  });

  it("offers nothing outside task lines or where the at sign is no start", () => {
    expect(typedDue("send @")).toBeNull();
    expect(typedDue("- list item @")).toBeNull();
    expect(typedDue("- [ ] me@")).toBeNull();
    expect(typedDue("- [ ] mail me@example")).toBeNull();
    expect(typedDue("- [ ] @@")).toBeNull();
    expect(typedDue("- [ ] send @2026-12")).toBeNull();
    expect(typedDue("- [ ] send @mo re")).toBeNull();
    expect(typedDue("- [ ] send")).toBeNull();
    expect(typedDue("- [ ]@")).toBeNull();
  });
});

describe("formatting", () => {
  it("writes a day short, with the year only outside the current one", () => {
    const inYear = formatDue("2026-12-24", "en", "2026-12-20");
    expect(inYear).toContain("24");
    expect(inYear).not.toContain("2026");
    expect(formatDue("2027-01-02", "en", "2026-12-20")).toContain("2027");
    expect(formatDue("2026-12-24", "de", "2026-12-20")).toContain("24.");
  });

  it("formats in every language without throwing", () => {
    for (const language of LANGUAGES) {
      expect(formatDue("2026-12-24", language, "2026-12-20")).toMatch(/24/);
    }
  });

  it("says in a label whether the day is past", () => {
    const text: Translate = (key, params) => `${key}:${String(params?.["date"] ?? "")}`;
    expect(dueLabel("2026-12-19", "2026-12-20", "en", text)).toMatch(/^tasks\.due\.overdue:/);
    expect(dueLabel("2026-12-20", "2026-12-20", "en", text)).toMatch(/^tasks\.due\.today/);
    expect(dueLabel("2026-12-21", "2026-12-20", "en", text)).toMatch(/^tasks\.due\.tomorrow/);
    expect(dueLabel("2026-12-24", "2026-12-20", "en", text)).not.toMatch(/overdue/);
  });
});

function callWeekInfo(locale: Intl.Locale): unknown {
  const read: unknown = Reflect.get(locale, "getWeekInfo");
  return typeof read === "function" ? Reflect.apply(read, locale, []) : undefined;
}
