import { beforeEach, describe, expect, it, vi } from "vitest";

import { NO_UPDATES, parseUpdateView, UPDATE_ERRORS, type UpdateView } from "./api";
import { COMMAND_ERROR_TEXTS } from "./errors";
import {
  canCheck,
  checkForUpdates,
  noticeKey,
  offeredVersion,
  UPDATE_ERROR_TEXTS,
  updateNotice,
  updateStatusText,
} from "./update";

// Hoisted above the imports: "Check for updates" reaches no backend here.
const api = vi.hoisted(() => ({ checkUpdate: vi.fn<() => Promise<UpdateView>>() }));
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  checkUpdate: api.checkUpdate,
}));

const BASE = { enabled: true, current: "0.4.0-60" } as const;

const AVAILABLE: UpdateView = { ...BASE, phase: "available", version: "0.5.0-70" };
const INSTALL_FAILED: UpdateView = {
  ...BASE,
  phase: "failed",
  code: "update-offline",
  step: "install",
  version: "0.5.0-70",
};
const CHECK_FAILED: UpdateView = {
  ...BASE,
  phase: "failed",
  code: "update-offline",
  step: "check",
  version: null,
};

describe("parseUpdateView", () => {
  it("reads every phase the backend sends", () => {
    expect(parseUpdateView({ ...BASE, phase: "idle" })).toEqual({ ...BASE, phase: "idle" });
    expect(parseUpdateView({ ...BASE, phase: "upToDate" })).toEqual({ ...BASE, phase: "upToDate" });
    expect(parseUpdateView({ ...AVAILABLE })).toEqual(AVAILABLE);
    expect(parseUpdateView({ ...BASE, phase: "installing", version: "0.5.0-70" })).toEqual({
      ...BASE,
      phase: "installing",
      version: "0.5.0-70",
    });
    expect(parseUpdateView({ ...INSTALL_FAILED })).toEqual(INSTALL_FAILED);
    expect(parseUpdateView({ ...CHECK_FAILED })).toEqual(CHECK_FAILED);
    // The last check that went through, only as a positive whole number of ms.
    expect(parseUpdateView({ ...AVAILABLE, lastCheckMs: 1_800_000_000_000 })).toEqual({
      ...AVAILABLE,
      lastCheckMs: 1_800_000_000_000,
    });
    for (const bad of [null, 0, -5, 1.5, "1800000000000", Number.MAX_VALUE]) {
      expect(parseUpdateView({ ...AVAILABLE, lastCheckMs: bad })).toEqual(AVAILABLE);
    }
    // A development build has no build number.
    expect(parseUpdateView({ enabled: true, current: "0.4.0", phase: "idle" }).current).toBe(
      "0.4.0",
    );
  });

  it("shows nothing for anything unknown or malformed", () => {
    for (const bad of [
      null,
      "available",
      [],
      { ...AVAILABLE, enabled: false },
      { ...AVAILABLE, enabled: "true" },
      { ...BASE, phase: "downloading" },
      { ...BASE, phase: "available" },
      { ...BASE, phase: "available", version: "0.5.0+70" },
      { ...BASE, phase: "available", version: "<b>0.5.0</b>" },
      { ...BASE, phase: "available", version: 5 },
      { ...INSTALL_FAILED, code: "update-exploded" },
      { ...INSTALL_FAILED, step: "later" },
    ]) {
      expect(parseUpdateView(bad), JSON.stringify(bad)).toEqual(NO_UPDATES);
    }
    // A package that is updated by hand (ADR 0035): no update, but the settings say so.
    expect(
      parseUpdateView({ enabled: false, manual: true, current: "0.9.0-300", phase: "idle" }),
    ).toEqual({ enabled: false, manual: true, current: "0.9.0-300", phase: "idle" });
    expect(
      parseUpdateView({ enabled: false, manual: "yes", current: "0.9.0", phase: "idle" }),
    ).toEqual(NO_UPDATES);
    expect(parseUpdateView({ enabled: false, current: "0.9.0", phase: "idle" })).toEqual(
      NO_UPDATES,
    );
    // A malformed version of this build is left out, the state stays.
    expect(parseUpdateView({ enabled: true, current: "x", phase: "upToDate" })).toEqual({
      enabled: true,
      current: "",
      phase: "upToDate",
    });
  });
});

describe("the update texts", () => {
  it("have a sentence for every code, the same in the settings and for command errors", () => {
    for (const code of UPDATE_ERRORS) {
      expect(UPDATE_ERROR_TEXTS[code]).toMatch(/^update\./u);
      if (code !== "not-saved") expect(COMMAND_ERROR_TEXTS[code]).toBe(UPDATE_ERROR_TEXTS[code]);
    }
  });

  it("say one sentence per state and nothing before the first check", () => {
    expect(updateStatusText({ ...BASE, phase: "idle" })).toBeNull();
    expect(updateStatusText({ ...BASE, phase: "checking" })).toBe("update.checking");
    expect(updateStatusText({ ...BASE, phase: "upToDate" })).toBe("update.upToDate");
    expect(updateStatusText(AVAILABLE)).toBe("update.available");
    expect(updateStatusText({ ...BASE, phase: "installing", version: "0.5.0-70" })).toBe(
      "update.installing",
    );
    expect(updateStatusText(INSTALL_FAILED)).toBe("update.offline");
    expect(updateStatusText({ ...CHECK_FAILED, code: "not-saved" })).toBe("update.notSaved");
  });

  it("keep the offer after a failed attempt and allow no check while one runs", () => {
    expect(offeredVersion(AVAILABLE)).toBe("0.5.0-70");
    expect(offeredVersion(INSTALL_FAILED)).toBe("0.5.0-70");
    expect(offeredVersion(CHECK_FAILED)).toBeNull();
    expect(offeredVersion({ ...BASE, phase: "installing", version: "0.5.0-70" })).toBeNull();
    expect(canCheck({ ...BASE, phase: "idle" })).toBe(true);
    expect(canCheck({ ...BASE, phase: "checking" })).toBe(false);
    expect(canCheck({ ...BASE, phase: "installing", version: "0.5.0-70" })).toBe(false);
    expect(canCheck(NO_UPDATES)).toBe(false);
  });
});

describe("checkForUpdates", () => {
  beforeEach(() => {
    api.checkUpdate.mockReset();
  });

  it("asks the backend once, from the settings' button and Help's entry alike", async () => {
    api.checkUpdate.mockResolvedValue({ ...BASE, phase: "upToDate" });
    const running = checkForUpdates({ ...BASE, phase: "idle" });
    expect(running).not.toBeNull();
    await running;
    expect(api.checkUpdate).toHaveBeenCalledTimes(1);
    // After a check and after a failed one it may ask again.
    expect(checkForUpdates({ ...BASE, phase: "upToDate" })).not.toBeNull();
    expect(checkForUpdates(CHECK_FAILED)).not.toBeNull();
    expect(checkForUpdates(AVAILABLE)).not.toBeNull();
    expect(api.checkUpdate).toHaveBeenCalledTimes(4);
  });

  it("starts nothing while a check or an installation runs, nor in a build without updates", () => {
    expect(checkForUpdates({ ...BASE, phase: "checking" })).toBeNull();
    expect(checkForUpdates({ ...BASE, phase: "installing", version: "0.5.0-70" })).toBeNull();
    expect(checkForUpdates(NO_UPDATES)).toBeNull();
    expect(api.checkUpdate).not.toHaveBeenCalled();
  });

  it("never rejects when the backend refuses", async () => {
    api.checkUpdate.mockRejectedValue("update-off");
    await expect(checkForUpdates({ ...BASE, phase: "idle" })).resolves.toBeUndefined();
  });
});

describe("updateNotice", () => {
  it("tells a found update once, and again only for another version", () => {
    expect(updateNotice(null, AVAILABLE)).toEqual({
      kind: "info",
      key: "update.ready",
      version: "0.5.0-70",
    });
    expect(updateNotice(noticeKey(AVAILABLE), AVAILABLE)).toBeNull();
    const newer: UpdateView = { ...AVAILABLE, version: "0.6.0-80" };
    expect(updateNotice(noticeKey(AVAILABLE), newer)?.version).toBe("0.6.0-80");
  });

  it("tells each failed installation as an error, never a failed check", () => {
    const installing: UpdateView = { ...BASE, phase: "installing", version: "0.5.0-70" };
    expect(updateNotice(noticeKey(installing), INSTALL_FAILED)).toEqual({
      kind: "error",
      key: "update.offline",
      version: "0.5.0-70",
    });
    expect(updateNotice(noticeKey(INSTALL_FAILED), INSTALL_FAILED)).toBeNull();
    // The second try in between gives the same failure a notice again.
    expect(updateNotice(noticeKey(installing), INSTALL_FAILED)).not.toBeNull();
    expect(updateNotice(null, CHECK_FAILED)).toBeNull();
    expect(updateNotice(null, { ...BASE, phase: "upToDate" })).toBeNull();
    expect(updateNotice(null, { ...BASE, phase: "checking" })).toBeNull();
    expect(updateNotice(null, installing)).toBeNull();
    expect(updateNotice(null, { ...AVAILABLE, enabled: false })).toBeNull();
  });
});
