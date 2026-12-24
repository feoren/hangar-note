// @vitest-environment happy-dom
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  DRIVE_SYNC_PHASES,
  DRIVE_SYNC_REASONS,
  NO_DRIVE_SYNC,
  parseDriveSyncView,
  type DriveSyncView,
} from "./api";
import {
  DRIVE_SIGN_NAMES,
  driveSign,
  driveSyncText,
  driveSyncTone,
  isNoteSynced,
  useDriveSync,
} from "./driveSync";
import { DICTIONARIES } from "./allDictionaries";
import { LANGUAGES, translate } from "./i18n";

/** The fake backend: each question's answer to give, the event handler, how often it was let go. */
interface FakeBackend {
  answers: ((view: unknown) => void)[];
  fail: (() => void) | null;
  handler: (() => void) | null;
  unlistened: number;
}

const backend = vi.hoisted((): FakeBackend => ({
  answers: [],
  fail: null,
  handler: null,
  unlistened: 0,
}));

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  getDriveSyncStatus: vi.fn(
    () =>
      new Promise((resolve, reject) => {
        backend.answers.push(resolve);
        backend.fail = () => {
          reject(new Error("no backend"));
        };
      }),
  ),
  onDriveSyncChanged: vi.fn((handler: () => void) => {
    backend.handler = handler;
    return Promise.resolve(() => {
      backend.unlistened += 1;
    });
  }),
}));

const NOTE = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
const PROJECT = "0123456789abcdef0123456789abcdef";

describe("parseDriveSyncView", () => {
  it("takes a well-formed view as it is", () => {
    expect(
      parseDriveSyncView({
        phase: "active",
        folderName: "Hangar Note",
        lastSyncMs: 1_764_240_000_000,
        synced: { general: [NOTE], [PROJECT]: ["b"] },
        pending: 3,
        paused: 0,
        conflicts: 0,
      }),
    ).toEqual({
      phase: "active",
      folderName: "Hangar Note",
      lastSyncMs: 1_764_240_000_000,
      synced: { general: [NOTE], [PROJECT]: ["b"] },
      pending: 3,
      paused: 0,
      conflicts: 0,
    });
    expect(parseDriveSyncView({ phase: "waiting", reason: "hangarTooOld", synced: {} })).toEqual({
      phase: "waiting",
      reason: "hangarTooOld",
      synced: {},
      pending: 0,
      paused: 0,
      conflicts: 0,
    });
  });

  it("knows every phase and reason of the backend", () => {
    for (const phase of DRIVE_SYNC_PHASES) {
      expect(parseDriveSyncView({ phase, synced: {} }).phase).toBe(phase);
    }
    for (const reason of DRIVE_SYNC_REASONS) {
      expect(parseDriveSyncView({ phase: "unavailable", reason, synced: {} }).reason).toBe(reason);
    }
  });

  it("reads an unknown phase as absent and leaves an unknown reason out", () => {
    expect(parseDriveSyncView({ phase: "syncing", synced: { general: [NOTE] } }).phase).toBe(
      "absent",
    );
    const view = parseDriveSyncView({ phase: "unavailable", reason: "tooBig", synced: {} });
    expect(view.phase).toBe("unavailable");
    expect("reason" in view).toBe(false);
  });

  it("gives no Hangar Drive for anything that is not a view", () => {
    for (const value of [null, undefined, "active", 3, [], true]) {
      expect(parseDriveSyncView(value)).toEqual(NO_DRIVE_SYNC);
    }
  });

  it("drops malformed fields and ids instead of failing", () => {
    const view = parseDriveSyncView({
      phase: "active",
      folderName: "   ",
      lastSyncMs: Number.NaN,
      synced: { general: [NOTE, 5, "", null], [PROJECT]: "b", other: [], list: [{}] },
    });
    expect(view).toEqual({
      phase: "active",
      synced: { general: [NOTE] },
      pending: 0,
      paused: 0,
      conflicts: 0,
    });
    expect(parseDriveSyncView({ phase: "active", synced: [NOTE] }).synced).toEqual({});
    expect(parseDriveSyncView({ phase: "active" }).synced).toEqual({});
    expect(parseDriveSyncView({ phase: "active", lastSyncMs: -1, synced: {} }).lastSyncMs).toBe(
      undefined,
    );
    expect(parseDriveSyncView({ phase: "active", lastSyncMs: "1", synced: {} }).lastSyncMs).toBe(
      undefined,
    );
  });
});

describe("isNoteSynced", () => {
  const active: DriveSyncView = parseDriveSyncView({
    phase: "active",
    synced: { general: [NOTE], [PROJECT]: ["b"] },
  });

  it("finds a note only under its own folder key", () => {
    expect(isNoteSynced(active, "general", NOTE)).toBe(true);
    expect(isNoteSynced(active, PROJECT, "b")).toBe(true);
    expect(isNoteSynced(active, PROJECT, NOTE)).toBe(false);
    expect(isNoteSynced(active, "general", "b")).toBe(false);
  });

  it("finds nothing for a new note, an inherited key or an inactive sync", () => {
    expect(isNoteSynced(active, null, NOTE)).toBe(false);
    expect(isNoteSynced(active, "general", null)).toBe(false);
    expect(isNoteSynced(active, "constructor", "length")).toBe(false);
    expect(isNoteSynced(active, "__proto__", NOTE)).toBe(false);
    for (const phase of DRIVE_SYNC_PHASES.filter((p) => p !== "active")) {
      expect(isNoteSynced({ ...active, phase }, "general", NOTE), phase).toBe(false);
    }
  });
});

describe("driveSyncText", () => {
  const view = (phase: DriveSyncView["phase"], reason?: DriveSyncView["reason"]): DriveSyncView =>
    reason === undefined
      ? { phase, synced: {}, pending: 0, paused: 0, conflicts: 0 }
      : { phase, reason, synced: {}, pending: 0, paused: 0, conflicts: 0 };

  it("gives no sentence without Hangar Drive, so the section stays away", () => {
    expect(driveSyncText(view("absent"))).toBeNull();
  });

  it("gives each phase its sentence", () => {
    expect(driveSyncText(view("notRunning"))).toBe("drive.notRunning");
    expect(driveSyncText(view("setup"))).toBe("drive.setup");
    expect(driveSyncText(view("asked"))).toBe("drive.asked");
    expect(driveSyncText(view("active"))).toBe("drive.active");
    expect(driveSyncText(view("declined"))).toBe("drive.declined");
    expect(driveSyncText(view("attention"))).toBe("drive.attention");
    expect(driveSyncText(view("waiting"))).toBe("drive.waiting");
    expect(driveSyncText(view("unavailable"))).toBe("drive.unavailable");
  });

  it("tells waiting and unavailable by their reason", () => {
    expect(driveSyncText(view("waiting", "missing"))).toBe("drive.waitingForFolder");
    expect(driveSyncText(view("unavailable", "missing"))).toBe("drive.folderMissing");
    for (const phase of ["waiting", "unavailable"] as const) {
      expect(driveSyncText(view(phase, "refused"))).toBe("drive.refused");
      expect(driveSyncText(view(phase, "hangarTooOld"))).toBe("drive.hangarTooOld");
    }
  });

  it("has a short sentence for every state in every language", () => {
    const states = DRIVE_SYNC_PHASES.flatMap((phase) => [
      view(phase),
      ...DRIVE_SYNC_REASONS.map((reason) => view(phase, reason)),
    ]);
    for (const state of states) {
      const key = driveSyncText(state);
      if (key === null) continue;
      for (const language of LANGUAGES) {
        const text = DICTIONARIES[language][key];
        expect(text.trim(), `${language} ${key}`).not.toBe("");
        expect(text.length, `${language} ${key}`).toBeLessThanOrEqual(160);
      }
    }
  });

  it("names in every language the notes that travel with Git instead of Hangar Drive", () => {
    // Hangar Drive keeps Hangar's whole notes folder, private and per project. Only the shared
    // notes in a repository (shared project notes and team notes) travel with Git (owner's
    // decision 2026-12-06), so the active sentence names them with the words the app uses for them.
    for (const language of LANGUAGES) {
      const words = DICTIONARIES[language];
      const active = words["drive.active"].toLowerCase();
      expect(active, language).toContain("git");
      expect(active, language).toContain(words["sharedNotes.group"].toLowerCase());
      expect(active, language).toContain(words["team.title"].toLowerCase());
    }
  });

  it("never narrows Hangar Drive to the private notes", () => {
    const keys = ["drive.active", "drive.asked", "drive.signSyncing", "drive.signSynced"] as const;
    for (const language of ["de", "en"] as const) {
      for (const key of keys) {
        expect(DICTIONARIES[language][key], `${language} ${key}`).not.toMatch(/privat/i);
      }
    }
  });

  it("reads as agreed in German", () => {
    expect(translate("de", "drive.synced")).toBe("Auf deinem Server");
    expect(translate("de", "drive.active")).toBe(
      "Deine Notizen werden mit Hangar Drive synchronisiert. Geteilte Notizen und Team-Notizen laufen über Git.",
    );
    expect(translate("de", "drive.asked")).toBe(
      "Bestätige in Hangar Drive, dass deine Notizen synchronisiert werden sollen.",
    );
    expect(translate("de", "drive.hangarTooOld")).toBe(
      "Aktualisiere Hangar, damit deine Notizen synchronisiert werden können.",
    );
    expect(translate("de", "drive.lastSync", { time: "vor 5 Minuten" })).toBe(
      "Zuletzt synchronisiert: vor 5 Minuten",
    );
  });
});

describe("driveSyncTone", () => {
  it("marks the active sync as done and the two dead ends as problems", () => {
    expect(
      driveSyncTone({ phase: "active", synced: {}, pending: 0, paused: 0, conflicts: 0 }),
    ).toBe("synced");
    expect(
      driveSyncTone({ phase: "attention", synced: {}, pending: 0, paused: 0, conflicts: 0 }),
    ).toBe("problem");
    expect(
      driveSyncTone({ phase: "unavailable", synced: {}, pending: 0, paused: 0, conflicts: 0 }),
    ).toBe("problem");
    for (const phase of ["notRunning", "setup", "waiting", "asked", "declined"] as const) {
      expect(driveSyncTone({ phase, synced: {}, pending: 0, paused: 0, conflicts: 0 }), phase).toBe(
        "info",
      );
    }
  });
});

describe("useDriveSync", () => {
  /** Renders a component that shows the phase it gets; answers how to read and end it. */
  async function mount() {
    Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
    const host = document.createElement("div");
    const root = createRoot(host);
    function Phase() {
      return createElement("span", null, useDriveSync().phase);
    }
    await act(async () => {
      root.render(createElement(Phase));
      await Promise.resolve();
    });
    return {
      phase: () => host.textContent,
      unmount: () => {
        act(() => {
          root.unmount();
        });
      },
    };
  }

  async function flush() {
    await act(async () => {
      for (let i = 0; i < 5; i++) await Promise.resolve();
    });
  }

  beforeEach(() => {
    backend.answers = [];
  });

  it("shows the backend's answer, then follows its events", async () => {
    const shown = await mount();
    expect(shown.phase()).toBe("absent");
    backend.answers[0]?.({ phase: "asked", synced: {}, pending: 0, paused: 0, conflicts: 0 });
    await flush();
    expect(shown.phase()).toBe("asked");
    // The event carries nothing: the window asks again.
    backend.handler?.();
    backend.answers[1]?.({ phase: "active", synced: {}, pending: 0, paused: 0, conflicts: 0 });
    await flush();
    expect(shown.phase()).toBe("active");
    shown.unmount();
    await flush();
    expect(backend.unlistened).toBeGreaterThan(0);
  });

  it("keeps the newest answer when an older one comes late", async () => {
    const shown = await mount();
    backend.handler?.();
    backend.answers[1]?.({ phase: "active", synced: {}, pending: 0, paused: 0, conflicts: 0 });
    await flush();
    backend.answers[0]?.({ phase: "setup", synced: {}, pending: 0, paused: 0, conflicts: 0 });
    await flush();
    expect(shown.phase()).toBe("active");
    shown.unmount();
  });

  it("stays absent without a backend", async () => {
    const shown = await mount();
    backend.fail?.();
    await flush();
    expect(shown.phase()).toBe("absent");
    shown.unmount();
  });
});

describe("parseDriveSyncView: pending", () => {
  it("keeps the count only while the notes sync, and only as a count", () => {
    expect(
      parseDriveSyncView({ phase: "active", synced: {}, pending: 4, paused: 0, conflicts: 0 })
        .pending,
    ).toBe(4);
    expect(parseDriveSyncView({ phase: "active", synced: {} }).pending).toBe(0);
    for (const pending of [-1, 1.5, Number.NaN, Number.MAX_VALUE, "3", null]) {
      expect(parseDriveSyncView({ phase: "active", synced: {}, pending }).pending).toBe(0);
    }
    for (const phase of DRIVE_SYNC_PHASES.filter((p) => p !== "active")) {
      expect(
        parseDriveSyncView({ phase, synced: {}, pending: 4, paused: 0, conflicts: 0 }).pending,
        phase,
      ).toBe(0);
    }
    expect(NO_DRIVE_SYNC.pending).toBe(0);
  });

  it("reads paused and conflicts as strictly as pending", () => {
    const active = parseDriveSyncView({ phase: "active", synced: {}, paused: 2, conflicts: 1 });
    expect([active.pending, active.paused, active.conflicts]).toEqual([0, 2, 1]);
    for (const bad of [-1, 0.5, Number.POSITIVE_INFINITY, "1", true, {}]) {
      const view = parseDriveSyncView({ phase: "active", synced: {}, paused: bad, conflicts: bad });
      expect([view.paused, view.conflicts]).toEqual([0, 0]);
    }
    const declined = parseDriveSyncView({ phase: "declined", synced: {}, paused: 2, conflicts: 1 });
    expect([declined.paused, declined.conflicts]).toEqual([0, 0]);
    expect([NO_DRIVE_SYNC.paused, NO_DRIVE_SYNC.conflicts]).toEqual([0, 0]);
  });
});

describe("driveSign", () => {
  const view = (
    phase: DriveSyncView["phase"],
    pending = 0,
    paused = 0,
    conflicts = 0,
  ): DriveSyncView => ({ phase, synced: {}, pending, paused, conflicts });

  it("gives no sign without Hangar Drive", () => {
    expect(driveSign(view("absent"))).toBeNull();
    expect(driveSign(NO_DRIVE_SYNC)).toBeNull();
  });

  it("runs while notes are on their way and rests once all are on the server", () => {
    expect(driveSign(view("active", 3))).toBe("syncing");
    expect(driveSign(view("active", 1))).toBe("syncing");
    expect(driveSign(view("active", 0))).toBe("synced");
  });

  it("puts a conflict first, then notes on their way, then notes waiting while paused", () => {
    expect(driveSign(view("active", 3, 2, 1))).toBe("problem");
    expect(driveSign(view("active", 0, 0, 1))).toBe("problem");
    expect(driveSign(view("active", 3, 2, 0))).toBe("syncing");
    expect(driveSign(view("active", 0, 2, 0))).toBe("quiet");
    // Outside `active` the counts mean nothing (the backend sends 0 there anyway).
    expect(driveSign(view("asked", 3, 2, 1))).toBe("quiet");
    expect(driveSign(view("absent", 3, 2, 1))).toBeNull();
  });

  it("waits quietly for a step in Hangar Drive and marks the two dead ends", () => {
    for (const phase of ["asked", "setup", "waiting", "notRunning", "declined"] as const) {
      expect(driveSign(view(phase)), phase).toBe("quiet");
    }
    expect(driveSign(view("attention"))).toBe("problem");
    expect(driveSign(view("unavailable"))).toBe("problem");
  });

  it("names every sign in every language, and the count in German as agreed", () => {
    for (const key of Object.values(DRIVE_SIGN_NAMES)) {
      for (const language of LANGUAGES) {
        expect(DICTIONARIES[language][key].trim(), `${language} ${key}`).not.toBe("");
      }
    }
    expect(translate("de", "drive.pending.one", { count: 1 })).toBe("Wird gesichert: 1 Notiz");
    expect(translate("de", "drive.pending.other", { count: 3 })).toBe("Wird gesichert: 3 Notizen");
    expect(translate("de", "drive.signSyncing")).toBe(
      "Hangar Drive: deine Notizen werden gesichert",
    );
    expect(translate("de", "drive.signSynced")).toBe(
      "Hangar Drive: deine Notizen auf deinem Server",
    );
    // Never more than the server: "synced" is not "on every device".
    for (const language of LANGUAGES) {
      expect(DICTIONARIES[language]["drive.signSynced"]).not.toMatch(/Geräte|devices/i);
    }
  });
});
