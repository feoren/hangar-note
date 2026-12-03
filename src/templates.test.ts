import { describe, expect, it } from "vitest";

import { createTranslator } from "./i18n";
import {
  branchPlaceholder,
  BUILT_IN_TEMPLATES,
  fillPlaceholders,
  localDay,
  localTime,
  MAX_PROJECT_PLACEHOLDER_CHARS,
  ownTemplates,
  placeholderValues,
  projectPlaceholder,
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

describe("placeholders", () => {
  const values = placeholderValues(new Date(2026, 11, 1, 9, 5), "atlas-web", "feature/login");
  const LIMIT = 1024 * 1024;

  it("stand for the local day, the local time, the area's name and its branch", () => {
    expect(values).toEqual({
      date: "2026-12-01",
      time: "09:05",
      project: "atlas-web",
      branch: "feature/login",
    });
    expect(localTime(new Date(2026, 11, 1, 23, 59))).toBe("23:59");
    expect(localTime(new Date(2026, 11, 2, 0, 0))).toBe("00:00");
    expect(placeholderValues(new Date(2026, 11, 1), "", "").project).toBe("");
  });

  it("name the branch the backend read, and nothing without one (ADR 0027)", () => {
    expect(branchPlaceholder("feature/login")).toBe("feature/login");
    expect(branchPlaceholder(null)).toBe("");
    // Cleaned as every name from outside: one line, at most a row's length.
    expect(branchPlaceholder("fix\n\u2028x\u0007")).toBe("fix  x");
    // Nothing invisible reaches the note: no override turns its text, no isolate hides any.
    expect(branchPlaceholder("fix/\u202Etxt.exe\u202C")).toBe("fix/txt.exe");
    expect(branchPlaceholder("a\u2066b\u2069\u200Bc\u200Ed\uFEFF\u00AD")).toBe("abcd");
    // Joiners stay where emoji and scripts need them.
    expect(branchPlaceholder("👩\u200D💻")).toBe("👩\u200D💻");
    const long = "b".repeat(MAX_PROJECT_PLACEHOLDER_CHARS + 5);
    expect(branchPlaceholder(long)).toBe(`${"b".repeat(MAX_PROJECT_PLACEHOLDER_CHARS - 1)}…`);
    expect(fillPlaceholders("# Review of {{branch}} in {{project}}", values, LIMIT)).toBe(
      "# Review of feature/login in atlas-web",
    );
    // Without a branch (the private notes, no repository, a detached HEAD) it fills nothing in.
    expect(fillPlaceholders("Branch: {{branch}}.", { ...values, branch: "" }, LIMIT)).toBe(
      "Branch: .",
    );
  });

  it("name the project as the sidebar does, and nothing for the private notes", () => {
    expect(projectPlaceholder({ path: "C:\\Projects\\atlas-web\\" })).toBe("atlas-web");
    expect(projectPlaceholder({ path: "/srv/demo" })).toBe("demo");
    expect(projectPlaceholder({ path: null })).toBe("");
  });

  it("give a project's name as one clean line of at most a row's length", () => {
    // The path comes from an untrusted folder.json: breaks and control characters become spaces.
    expect(projectPlaceholder({ path: "/srv/a\nb\r\u2028c\u2029d\u0007e\u0085f" })).toBe(
      "a b  c d e f",
    );
    expect(projectPlaceholder({ path: "/srv/\nshop\t" })).toBe("shop");
    const long = "x".repeat(MAX_PROJECT_PLACEHOLDER_CHARS + 20);
    const cut = projectPlaceholder({ path: `/srv/${long}` });
    expect(Array.from(cut)).toHaveLength(MAX_PROJECT_PLACEHOLDER_CHARS);
    expect(cut).toBe(`${"x".repeat(MAX_PROJECT_PLACEHOLDER_CHARS - 1)}…`);
    // Counted in characters, not UTF-16 units.
    const wide = "😀".repeat(MAX_PROJECT_PLACEHOLDER_CHARS);
    expect(projectPlaceholder({ path: `/srv/${wide}` })).toBe(wide);
  });

  it("are filled in the title line and the text, every time they stand there", () => {
    expect(
      fillPlaceholders("# Meeting {{date}}\n\n{{time}} in {{project}}, {{date}}", values, LIMIT),
    ).toBe("# Meeting 2026-12-01\n\n09:05 in atlas-web, 2026-12-01");
    // The private notes of no project fill nothing in.
    expect(fillPlaceholders("Project: {{project}}.", { ...values, project: "" }, LIMIT)).toBe(
      "Project: .",
    );
  });

  it("leave unknown names and other spellings as written", () => {
    for (const kept of ["{{Branch}}", "{{weather}}", "{{ date }}", "{{Date}}", "{date}", "{{}}"]) {
      expect(fillPlaceholders(kept, values, LIMIT), kept).toBe(kept);
    }
    expect(fillPlaceholders("{{{date}}}", values, LIMIT)).toBe("{2026-12-01}");
  });

  it("fill in one pass, so a value is never read as a placeholder again", () => {
    expect(fillPlaceholders("{{project}}", { ...values, project: "{{time}}" }, LIMIT)).toBe(
      "{{time}}",
    );
  });

  it("never make a note longer than a note may be", () => {
    const long = "x".repeat(100);
    const text = "{{project}}".repeat(5);
    // Room for three of the five names: the rest stay as written.
    const limit = text.length + 3 * (long.length - "{{project}}".length);
    const filled = fillPlaceholders(text, { ...values, project: long }, limit);
    expect(filled).toBe(long.repeat(3) + "{{project}}".repeat(2));
    expect(new TextEncoder().encode(filled).length).toBeLessThanOrEqual(limit);
    // Counted in UTF-8 bytes, not characters.
    expect(fillPlaceholders("{{project}}", { ...values, project: "ü".repeat(6) }, 11)).toBe(
      "{{project}}",
    );
    expect(fillPlaceholders("{{project}}", { ...values, project: "ü".repeat(5) }, 11)).toBe(
      "ü".repeat(5),
    );
  });
});
