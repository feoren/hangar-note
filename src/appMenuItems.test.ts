import { describe, expect, it, vi } from "vitest";

import type { AppMenuItem } from "./AppMenu";
import { helpItems, type HelpActions } from "./appMenuItems";
import { createTranslator } from "./i18n";

const t = createTranslator("en");

function actions(updates: boolean): HelpActions {
  return {
    showIntro: vi.fn(),
    showKeys: vi.fn(),
    showLicenses: vi.fn(),
    updates,
    checkUpdates: vi.fn(),
  };
}

/** The entries as the menu shows them, a separator as "---". */
function shown(items: readonly AppMenuItem[]): string[] {
  return items.map((item) => (item.type === "separator" ? "---" : item.label));
}

describe("Help in the app menu", () => {
  it("offers Check for updates between the shortcuts and the licenses where the build updates itself", () => {
    const help = actions(true);
    const items = helpItems(t, help);
    expect(shown(items)).toEqual([
      t("intro.title"),
      t("menu.keys"),
      "---",
      t("update.check"),
      "---",
      t("menu.licenses"),
    ]);
    const check = items.find((item) => item.type === "action" && item.label === t("update.check"));
    if (check?.type !== "action") throw new Error("no Check for updates");
    // Never greyed out: while a check runs it still leads to the settings, without a second one.
    expect(check.disabled).toBeUndefined();
    check.run();
    expect(help.checkUpdates).toHaveBeenCalledTimes(1);
  });

  it("leaves it away in a build that does not update itself", () => {
    expect(shown(helpItems(t, actions(false)))).toEqual([
      t("intro.title"),
      t("menu.keys"),
      "---",
      t("menu.licenses"),
    ]);
  });

  it("keeps every separator's key unique", () => {
    const keys = helpItems(t, actions(true)).flatMap((item) =>
      item.type === "separator" ? [item.key] : [],
    );
    expect(new Set(keys).size).toBe(keys.length);
  });
});
