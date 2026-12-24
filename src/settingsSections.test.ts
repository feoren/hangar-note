import { describe, expect, it } from "vitest";

import { sectionForKey, settingsSections } from "./settingsSections";

describe("the sections of the settings", () => {
  it("leaves the shortcuts out when there are none", () => {
    expect(settingsSections(true)).toContain("shortcuts");
    expect(settingsSections(false)).not.toContain("shortcuts");
  });

  it("moves with the arrows, round the ends, and with Home and End", () => {
    const all = settingsSections(true);
    expect(sectionForKey(all, "general", "ArrowDown")).toBe("appearance");
    expect(sectionForKey(all, "appearance", "ArrowLeft")).toBe("general");
    expect(sectionForKey(all, "general", "ArrowUp")).toBe("connections");
    expect(sectionForKey(all, "connections", "ArrowRight")).toBe("general");
    expect(sectionForKey(all, "colors", "Home")).toBe("general");
    expect(sectionForKey(all, "colors", "End")).toBe("connections");
    expect(sectionForKey(all, "colors", "a")).toBeNull();
  });
});
