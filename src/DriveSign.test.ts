import { describe, expect, it } from "vitest";

import logoSvg from "./assets/hangar-drive/hangar-drive.svg?raw";
import { driveSignBubble } from "./DriveSign";
import { shapesOf } from "./FamilyLogo";
import { createTranslator } from "./i18n";

const MINUTE = 60_000;
const NOW = 1_764_240_000_000;

describe("Hangar Drive's logo", () => {
  it("is read from the bundled file with its own shapes and colors", () => {
    const shapes = shapesOf(logoSvg);
    expect(shapes.map((shape) => shape.kind)).toEqual(["rect", "path", "path"]);
    expect(shapes[0]?.attributes).toMatchObject({ width: "256", height: "256", fill: "#141a24" });
    expect(shapes[1]?.attributes).toMatchObject({ fill: "#4fd1a5", "fill-rule": "evenodd" });
    expect(shapes[2]?.attributes.fill).toBe("#f2e3c6");
  });
});

describe("driveSignBubble", () => {
  const t = createTranslator("de");

  it("counts the notes on their way and tells when the last sync ended", () => {
    const bubble = driveSignBubble(
      {
        phase: "active",
        lastSyncMs: NOW - 2 * MINUTE,
        synced: {},
        pending: 3,
        paused: 0,
        conflicts: 0,
      },
      t,
      "de",
      NOW,
    );
    expect(bubble).toEqual({
      text: "Wird gesichert: 3 Notizen",
      when: "Zuletzt synchronisiert: vor 2 Minuten",
    });
  });

  it("gives the state's sentence once everything is there, and no time without one", () => {
    expect(
      driveSignBubble(
        { phase: "active", synced: {}, pending: 0, paused: 0, conflicts: 0 },
        t,
        "de",
        NOW,
      ),
    ).toEqual({
      text: t("drive.active"),
      when: null,
    });
    expect(
      driveSignBubble(
        {
          phase: "waiting",
          reason: "hangarTooOld",
          lastSyncMs: NOW,
          synced: {},
          pending: 0,
          paused: 0,
          conflicts: 0,
        },
        t,
        "de",
        NOW,
      ),
    ).toEqual({ text: t("drive.hangarTooOld"), when: null });
  });

  it("names a conflict first, then the notes on their way, then a pause", () => {
    const active = { phase: "active", synced: {}, pending: 0, paused: 0, conflicts: 0 } as const;
    expect(
      driveSignBubble({ ...active, pending: 3, paused: 1, conflicts: 2 }, t, "de", NOW)?.text,
    ).toBe("Hangar Drive meldet einen Konflikt bei 2 Notizen. Schau dort kurz nach.");
    expect(driveSignBubble({ ...active, conflicts: 1 }, t, "de", NOW)?.text).toBe(
      "Hangar Drive meldet einen Konflikt bei 1 Notiz. Schau dort kurz nach.",
    );
    expect(driveSignBubble({ ...active, pending: 1, paused: 4 }, t, "de", NOW)?.text).toBe(
      "Wird gesichert: 1 Notiz",
    );
    expect(driveSignBubble({ ...active, paused: 4 }, t, "de", NOW)?.text).toBe(
      "Hangar Drive hat das Sichern gerade pausiert oder ist offline.",
    );
  });

  it("says nothing without Hangar Drive", () => {
    expect(
      driveSignBubble(
        { phase: "absent", synced: {}, pending: 0, paused: 0, conflicts: 0 },
        t,
        "de",
        NOW,
      ),
    ).toBeNull();
  });
});
