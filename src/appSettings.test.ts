import { describe, expect, it } from "vitest";

import {
  resolveLanguage,
  resolveTheme,
  settingsWith,
  toggledTheme,
  trayLabels,
  withSaved,
} from "./appSettings";
import { createTranslator } from "./i18n";

describe("settings", () => {
  it("follow the system unless chosen", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
    expect(resolveTheme("light", true)).toBe("light");
    expect(resolveLanguage(null, "fr-CA")).toBe("fr");
    expect(resolveLanguage("ja", "fr-CA")).toBe("ja");
    expect(resolveLanguage(null, undefined)).toBe("en");
  });

  it("give the tray its texts in the UI language", () => {
    expect(trayLabels(createTranslator("de"))).toEqual({
      allNotes: "Alle Notizen",
      newNote: "Neue Notiz",
      today: "Notiz für heute",
      screenClip: "Notiz aus Bildschirmausschnitt",
      inbox: "Zwischenablage in den Eingang",
      showAll: "Alle Notizen anzeigen",
      arrange: "Haftnotizen ordnen",
      deskSets: "Schreibtisch-Sets",
      quit: "Beenden",
      tooltip: "Hangar Note",
      untitled: "Notiz",
      installUpdate: "Update auf {version} installieren",
    });
  });
});

describe("toggledTheme", () => {
  it("chooses the opposite of the shown theme outright, never the system", () => {
    expect(toggledTheme("light")).toBe("dark");
    expect(toggledTheme("dark")).toBe("light");
    // Shown dark because the system is dark: the switch makes it light for good.
    expect(toggledTheme(resolveTheme("system", true))).toBe("light");
  });
});

describe("settingsWith", () => {
  it("keeps every shown setting and applies the change and the look", () => {
    const view = {
      language: "de" as const,
      theme: "dark" as const,
      newNoteColor: "mint" as const,
      colorNames: { sky: "Arbeit" },
      look: "hangar" as const,
    };
    expect(settingsWith(view, "paper", { colorNames: {} })).toEqual({
      language: "de",
      theme: "dark",
      newNoteColor: "mint",
      colorNames: {},
      look: "paper",
    });
  });

  it("hands on where the introduction stands, and nothing when the backend does not say", () => {
    const view = {
      language: null,
      theme: "system" as const,
      newNoteColor: "mint" as const,
      colorNames: {},
      look: "hangar" as const,
    };
    expect(settingsWith({ ...view, intro: true }, "hangar", {}).intro).toBe(true);
    expect(settingsWith({ ...view, intro: true }, "hangar", { intro: false }).intro).toBe(false);
    expect(settingsWith(view, "hangar", {})).not.toHaveProperty("intro");
  });
});

describe("saved settings", () => {
  it("empty the palette when the backend leaves it out", () => {
    const view = {
      language: null,
      theme: "system" as const,
      newNoteColor: "mint" as const,
      colorNames: {},
      look: "hangar" as const,
      autostart: true,
      ownColors: [{ color: "#1188aa" as const, name: "" }],
    };
    const { autostart, ownColors, ...saved } = view;
    expect(withSaved(view, saved)).toEqual({ ...saved, autostart, ownColors: [] });
    expect(withSaved(view, { ...saved, ownColors }).ownColors).toEqual(ownColors);
  });
});

describe("settingsWith and where sticky notes open (ADR 0043)", () => {
  const view = {
    language: null,
    theme: "system" as const,
    newNoteColor: "lemon" as const,
    colorNames: {},
    look: "hangar" as const,
  };

  it("keeps the choice through another change, and sends none an older backend lacks", () => {
    expect(settingsWith({ ...view, openStickies: "tabs" }, "paper", {}).openStickies).toBe("tabs");
    expect(settingsWith(view, "paper", {})).not.toHaveProperty("openStickies");
    expect(settingsWith({ ...view, listLines: 3 }, "paper", {}).listLines).toBe(3);
    expect(settingsWith(view, "paper", {})).not.toHaveProperty("listLines");
    expect(settingsWith({ ...view, listPictures: false }, "paper", {}).listPictures).toBe(false);
    expect(settingsWith({ ...view, noteTint: "full" }, "paper", {}).noteTint).toBe("full");
    expect(settingsWith(view, "paper", {})).not.toHaveProperty("noteTint");
    expect(settingsWith({ ...view, density: "airy" }, "paper", {}).density).toBe("airy");
    expect(settingsWith(view, "paper", {})).not.toHaveProperty("density");
    const colors = { lightAppearance: "sage", darkAppearance: "ocean", accent: "pink" } as const;
    expect(settingsWith({ ...view, ...colors }, "paper", {})).toMatchObject(colors);
    expect(settingsWith(view, "paper", {})).not.toHaveProperty("accent");
  });
});
