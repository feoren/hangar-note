import { describe, expect, it } from "vitest";

import { awayOrBack, isAway, isBack, snoozeDays, withoutAway } from "./snooze";

const at = (day: string) => ({ until: day });

describe("a note put away", () => {
  it("is away until its day and back from that day on", () => {
    expect(isAway(at("2027-01-01"), "2026-12-31")).toBe(true);
    expect(isAway(at("2027-01-01"), "2027-01-01")).toBe(false);
    expect(isBack(at("2027-01-01"), "2027-01-01")).toBe(true);
    // Computer off for a week: still back, until it was opened.
    expect(isBack(at("2027-01-01"), "2027-01-08")).toBe(true);
    expect(awayOrBack(null, "2027-01-01")).toBeNull();
  });

  it("loses its mark the day after it was opened", () => {
    const seen = { until: "2027-01-01", seen: "2027-01-03" };
    expect(isBack(seen, "2027-01-03")).toBe(true);
    expect(isBack(seen, "2027-01-04")).toBe(false);
    expect(isAway(seen, "2027-01-04")).toBe(false);
  });

  it("leaves the list and marks the ones that are back", () => {
    const rows = [
      { id: "a", snooze: at("2027-02-01") },
      { id: "b", snooze: at("2027-01-01") },
      { id: "c", snooze: null },
    ];
    const shown = withoutAway(rows, "2027-01-02");
    expect(shown.map((row) => [row.id, row.back])).toEqual([
      ["b", true],
      ["c", false],
    ]);
  });
});

describe("the days offered", () => {
  it("are tomorrow, the start of next week and a month later", () => {
    // Saturday, 26 December 2026.
    const today = new Date(2026, 11, 26, 23, 59);
    expect(snoozeDays(today, "de")).toEqual({
      tomorrow: "2026-12-27",
      week: "2026-12-28",
      month: "2027-01-26",
    });
    // The week starts on Sunday in English.
    expect(snoozeDays(today, "en").week).toBe("2026-12-27");
  });

  it("are a full week ahead on the first day of a week, and keep to the month's end", () => {
    expect(snoozeDays(new Date(2026, 11, 28), "de").week).toBe("2027-01-04");
    expect(snoozeDays(new Date(2027, 0, 31), "de").month).toBe("2027-02-28");
    expect(snoozeDays(new Date(2028, 0, 31), "de").month).toBe("2028-02-29");
    // Over the change to summer time the day is still the next one.
    expect(snoozeDays(new Date(2027, 2, 27, 23, 30), "de").tomorrow).toBe("2027-03-28");
  });
});
