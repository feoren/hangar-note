import { describe, expect, it } from "vitest";

import { DICTIONARIES } from "./allDictionaries";
import { FAMILY_APPS, parseFamilyApps } from "./api";
import hangarBackupSvg from "./assets/hangar-backup/hangar-backup.svg?raw";
import hangarSvg from "./assets/hangar/hangar.svg?raw";
import { FAMILY, FAMILY_ACTION_LABELS, familyAction, familyRows } from "./family";
import { shapesOf } from "./FamilyLogo";
import { LANGUAGES } from "./i18n";

describe("the Hangar family", () => {
  it("lists every app the backend knows, once, in its order", () => {
    expect(FAMILY.map((entry) => entry.app)).toEqual([...FAMILY_APPS]);
  });

  it("offers Open for an installed app and Learn more otherwise", () => {
    expect(familyAction(true)).toBe("open");
    expect(familyAction(false)).toBe("learnMore");
    expect(FAMILY_ACTION_LABELS).toEqual({ open: "family.open", learnMore: "family.learnMore" });
    expect(
      familyRows([
        { app: "hangar", installed: false },
        { app: "hangar-drive", installed: true },
      ]).map((row) => [row.app, row.action]),
    ).toEqual([
      ["hangar", "learnMore"],
      ["hangar-drive", "open"],
      ["hangar-backup", "learnMore"],
    ]);
    expect(familyRows([]).map((row) => row.action)).toEqual([
      "learnMore",
      "learnMore",
      "learnMore",
    ]);
  });

  it("takes only a plain true as installed and ignores what it does not know", () => {
    expect(
      parseFamilyApps([
        { app: "hangar", installed: true, exe: "C:\\x\\hangar.exe" },
        { app: "hangar-drive", installed: "yes" },
        { app: "hangar-note", installed: true },
        null,
      ]),
    ).toEqual([
      { app: "hangar", installed: true },
      { app: "hangar-drive", installed: false },
      { app: "hangar-backup", installed: false },
    ]);
    for (const value of [null, undefined, {}, "x", [1, 2]]) {
      expect(parseFamilyApps(value)).toEqual([
        { app: "hangar", installed: false },
        { app: "hangar-drive", installed: false },
        { app: "hangar-backup", installed: false },
      ]);
    }
  });

  it("has a name and a translated sentence in every language", () => {
    for (const language of LANGUAGES) {
      for (const entry of FAMILY) {
        expect(DICTIONARIES[language][entry.name], `${language} ${entry.app}`).not.toBe("");
        expect(DICTIONARIES[language][entry.sentence], `${language} ${entry.app}`).not.toBe("");
        if (language !== "en") {
          expect(DICTIONARIES[language][entry.sentence], `${language} ${entry.app}`).not.toBe(
            DICTIONARIES.en[entry.sentence],
          );
        }
      }
    }
  });

  it("draws Hangar's logo from the bundled file with its own shapes and colors", () => {
    const shapes = shapesOf(hangarSvg);
    expect(shapes.map((shape) => shape.kind)).toEqual(["rect", "path", "path"]);
    expect(shapes[0]?.attributes).toMatchObject({ width: "256", rx: "56", fill: "#141a24" });
    expect(shapes[1]?.attributes.fill).toBe("#5aa9ff");
    expect(shapes[2]?.attributes.fill).toBe("#f2e3c6");
  });

  it("draws Hangar Backup's logo from the bundled file with its own shapes and colors", () => {
    const shapes = shapesOf(hangarBackupSvg);
    expect(shapes.map((shape) => shape.kind)).toEqual(["rect", "path", "path"]);
    expect(shapes[0]?.attributes).toMatchObject({ width: "256", rx: "56", fill: "#141a24" });
    expect(shapes[1]?.attributes).toMatchObject({ fill: "#ff6b6b", "fill-rule": "evenodd" });
    expect(shapes[2]?.attributes.fill).toBe("#f2e3c6");
  });
});
