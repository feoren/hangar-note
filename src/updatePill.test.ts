import { describe, expect, it } from "vitest";

import type { UpdateView } from "./api";
import { createTranslator } from "./i18n";
import { pillWordFits, updatePill, updatePillHint } from "./updatePill";

const BASE = { enabled: true, current: "0.6.0-200" } as const;

describe("updatePill", () => {
  it("offers an update found and one being installed", () => {
    expect(updatePill({ ...BASE, phase: "available", version: "0.7.0-210" })).toEqual({
      version: "0.7.0-210",
      installing: false,
    });
    expect(updatePill({ ...BASE, phase: "installing", version: "0.7.0-210" })).toEqual({
      version: "0.7.0-210",
      installing: true,
    });
  });

  it("offers a failed installation again, so a click tries once more", () => {
    expect(
      updatePill({
        ...BASE,
        phase: "failed",
        code: "not-saved",
        step: "install",
        version: "0.7.0-210",
      }),
    ).toEqual({ version: "0.7.0-210", installing: false });
  });

  it("offers nothing without an update to install", () => {
    const views: UpdateView[] = [
      { ...BASE, phase: "idle" },
      { ...BASE, phase: "checking" },
      { ...BASE, phase: "upToDate" },
      { ...BASE, phase: "failed", code: "update-offline", step: "check", version: null },
      { ...BASE, phase: "failed", code: "update-offline", step: "check", version: "0.7.0-210" },
      { ...BASE, phase: "failed", code: "update-failed", step: "install", version: null },
    ];
    for (const view of views) expect(updatePill(view), view.phase).toBeNull();
  });

  it("offers nothing in a build that does not update itself", () => {
    expect(
      updatePill({ ...BASE, enabled: false, phase: "available", version: "0.7.0-210" }),
    ).toBeNull();
  });
});

describe("updatePillHint", () => {
  const t = createTranslator("de");

  it("names the version and the restart before, and the running download during", () => {
    expect(updatePillHint({ version: "0.7.0-210", installing: false }, t)).toBe(
      "Hangar Note 0.7.0-210 installieren. Die App startet danach neu.",
    );
    expect(updatePillHint({ version: "0.7.0-210", installing: true }, t)).toBe(
      t("update.installing"),
    );
  });
});

describe("the pill's word in the sidebar's head", () => {
  it("stays while the app's name keeps its whole width beside it", () => {
    // 82 px for the name, 8 px between, 40 px for the word and 22 px around it.
    expect(pillWordFits(152, 81.4, 39.6)).toBe(true);
    expect(pillWordFits(151, 81.4, 39.6)).toBe(false);
    // The same room is too small for a long word such as "Mettre à jour".
    expect(pillWordFits(152, 81.4, 80)).toBe(false);
  });
});
