import { describe, expect, it } from "vitest";

import { createTranslator } from "./i18n";
import {
  BUILT_IN_TEMPLATES,
  localDay,
  ownTemplates,
  templateText,
  todayText,
  todayTitle,
} from "./templates";

const t = createTranslator("en");
/** A line break, a no-break space or a narrow no-break space, built from their codes. */
const SPECIAL_SPACE = new RegExp(`[${String.fromCharCode(0x0a, 0xa0, 0x202f)}]`, "u");

describe("the note of the day", () => {
  it("is named by the local day, never the UTC one", () => {
    // Late in the evening and just after midnight, local time.
    expect(localDay(new Date(2026, 10, 29, 23, 59))).toBe("2026-11-29");
    expect(localDay(new Date(2026, 10, 30, 0, 1))).toBe("2026-11-30");
    expect(localDay(new Date(2027, 0, 5, 12))).toBe("2027-01-05");
  });

  it("is titled with the weekday and the date in the app's language", () => {
    const day = new Date(2026, 10, 29, 9);
    expect(todayTitle(day, "de")).toBe("Sonntag, 29. November 2026");
    expect(todayTitle(day, "en")).toBe("Sunday, November 29, 2026");
    for (const language of ["el", "es", "fr", "it", "ja", "pl", "pt", "ru", "tr", "zh"]) {
      const title = todayTitle(day, language);
      expect(title, language).toContain("2026");
      // One line of plain text, the same every time.
      expect(title, language).not.toMatch(SPECIAL_SPACE);
      expect(todayTitle(new Date(2026, 10, 29, 22), language)).toBe(title);
    }
  });

  it("starts blank unless the day plan is chosen", () => {
    expect(todayText(undefined, t)).toBe("");
    expect(todayText("blank", t)).toBe("");
    expect(todayText("day-plan", t)).toBe(t("templates.dayPlanText"));
  });
});

describe("templates", () => {
  it("are blank, checklist, meeting and day plan, each with its text but the blank one", () => {
    expect(BUILT_IN_TEMPLATES.map((each) => each.id)).toEqual([
      "blank",
      "checklist",
      "meeting",
      "day-plan",
    ]);
    const [blank, checklist] = BUILT_IN_TEMPLATES;
    if (blank === undefined || checklist === undefined) throw new Error("missing");
    expect(templateText({ kind: "builtIn", template: blank }, t)).toBe("");
    expect(templateText({ kind: "builtIn", template: checklist }, t)).toContain("- [ ] ");
    expect(
      templateText({ kind: "own", template: { id: "x", name: "Week", text: "# Week" } }, t),
    ).toBe("# Week");
  });

  it("take only well-formed answers of the backend", () => {
    const good = { id: "1", name: "Week", text: "" };
    expect(ownTemplates([good, { id: "2", name: "No text" }, null, "x"])).toEqual([good]);
    expect(ownTemplates({ templates: [] })).toEqual([]);
    expect(ownTemplates(undefined)).toEqual([]);
  });
});
