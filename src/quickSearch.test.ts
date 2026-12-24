import { describe, expect, it } from "vitest";

import { parseQuickHits, type QuickHit } from "./api";
import { createTranslator } from "./i18n";
import { latestOnly, levelText, moveChoice, resolveSearchLook, viewOf } from "./quickSearch";

const HIT: QuickHit = {
  folderKey: "general",
  id: "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5",
  title: "Plan",
  project: null,
  excerpt: "the plan",
  updatedAt: 1,
  color: "mint",
  onDesktop: false,
  archived: false,
  shared: false,
};

describe("the quick search (ADR 0017)", () => {
  it("moves the choice with Up and Down and wraps at the ends", () => {
    expect(moveChoice(0, 3, "down")).toBe(1);
    expect(moveChoice(2, 3, "down")).toBe(0);
    expect(moveChoice(0, 3, "up")).toBe(2);
    expect(moveChoice(-1, 3, "down")).toBe(0);
    expect(moveChoice(-1, 3, "up")).toBe(2);
    expect(moveChoice(0, 0, "down")).toBe(-1);
  });

  it("names a row's level by its project, else Private", () => {
    const de = createTranslator("de");
    expect(levelText(HIT, de)).toBe("Privat");
    expect(levelText({ project: "atlas-web" }, de)).toBe("atlas-web");
    expect(levelText({ project: "atlas-web", shared: true }, de)).toBe("atlas-web · Geteilt");
  });

  it("shows only the answer to the newest text", () => {
    const latest = latestOnly();
    const first = latest.next();
    const second = latest.next();
    expect(latest.isLatest(first)).toBe(false);
    expect(latest.isLatest(second)).toBe(true);
  });

  it("tells an empty field from a search that found nothing", () => {
    expect(viewOf("", [])).toEqual({ kind: "empty", searched: false });
    expect(viewOf("  ", [HIT])).toEqual({ kind: "rows", rows: [HIT], searched: false });
    expect(viewOf("plan", [])).toEqual({ kind: "empty", searched: true });
  });

  it("starts in the stored look, theme and language, the system's where none is chosen", () => {
    expect(
      resolveSearchLook({ language: null, theme: "system", look: "paper" }, true, "pl-PL"),
    ).toEqual({ appearance: "dark", accent: "orange", language: "pl", look: "paper" });
    expect(
      resolveSearchLook(
        {
          language: "de",
          theme: "light",
          lightAppearance: "sage",
          darkAppearance: "plum",
          accent: "green",
          look: "hangar",
        },
        true,
        "en",
      ),
    ).toEqual({ appearance: "sage", accent: "green", language: "de", look: "hangar" });
  });

  it("keeps only the known fields of a row and drops rows that lack one", () => {
    const rows = parseQuickHits([
      { ...HIT, path: "C:\\secret", extra: 1 },
      { ...HIT, id: 7 },
      { ...HIT, color: "neon" },
      null,
      "x",
      { ...HIT, project: "atlas-web", updatedAt: "soon", onDesktop: "yes" },
      { ...HIT, archived: true },
      { ...HIT, archived: "yes" },
    ]);
    expect(rows).toEqual([
      HIT,
      { ...HIT, project: "atlas-web", updatedAt: null, onDesktop: false },
      { ...HIT, archived: true },
      HIT,
    ]);
    expect(Object.keys(rows[0] ?? {})).not.toContain("path");
    expect(parseQuickHits({ rows: [] })).toEqual([]);
  });
});
