import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { beforeEach, describe, expect, it, vi } from "vitest";

interface Backend {
  answer: unknown;
  calls: { command: string; args: unknown }[];
  listeners: { event: string; options: unknown }[];
}

const backend = vi.hoisted((): Backend => ({ answer: null, calls: [], listeners: [] }));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (command: string, args: unknown) => {
    backend.calls.push({ command, args });
    return Promise.resolve(backend.answer);
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (event: string, _handler: () => void, options: unknown) => {
    backend.listeners.push({ event, options });
    return Promise.resolve(() => undefined);
  },
}));

import * as api from "./lockedApi";
import { parseLockedStatus, parseMoveAnswer, parseSetUp } from "./lockedNotes";

const ID = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
const VERSION = "ab".repeat(32);
const VAULT = "00ff".repeat(8);

const move = (outcome: unknown) => ({
  journal: "marker",
  way: "lock",
  scope: "general",
  note: ID,
  locked: ID,
  vault: VAULT,
  outcome,
});
const moves = {
  open: [],
  ended: [],
  damaged: 0,
  stranded: [{ scope: "general", files: 2 }],
  reappeared: [{ scope: "general", id: ID }],
  error: null,
};
const news = {
  charactersMissing: false,
  textsLost: 0,
  waitingForDisk: false,
  recovered: 0,
  vaultFileChanged: true,
  rescuedWaiting: false,
  moves,
};
const status = {
  phase: "unlocked",
  session: 3,
  open: VAULT,
  home: { is: "ready", vault: VAULT },
  vaults: [{ vault: VAULT, state: "usable", trust: "home", notes: 2, device: true }],
  notes: 2,
  minutes: 5,
  watched: true,
  settingUp: false,
  news,
};
const note = {
  session: 3,
  opening: 4,
  id: ID,
  title: "marker-title",
  text: "marker-body",
  color: "lemon",
  created: 1,
  updated: 2,
  version: VERSION,
  freshness: "current",
};

beforeEach(() => {
  backend.answer = null;
  backend.calls = [];
  backend.listeners = [];
});

describe("the answers", () => {
  it("reads a whole status and nothing the backend never says", () => {
    expect(parseLockedStatus(status)).toEqual(status);
    expect(parseLockedStatus({ ...status, home: { is: "none" } })?.home).toEqual({ is: "none" });
    for (const wrong of [
      { phase: "open" },
      { session: -1 },
      { session: "3" },
      { open: "../marker" },
      { home: { is: "ready" } },
      { notes: null },
      { vaults: [{}] },
      { news: { ...news, moves: null } },
    ]) {
      expect(parseLockedStatus({ ...status, ...wrong }), JSON.stringify(wrong)).toBeNull();
    }
    expect(parseLockedStatus(null)).toBeNull();
    expect(parseLockedStatus([status])).toBeNull();
  });

  it("knows every end of a move", () => {
    const left = { links: 1, images: 0, unclearTrash: 2, setAside: 0, versions: 3 };
    const outcomes = [
      { is: "done", left },
      { is: "not-finished" },
      { is: "both-kept" },
      { is: "called-off" },
      { is: "waiting" },
      { is: "stopped", code: "unreadable" },
    ];
    for (const outcome of outcomes) {
      const answer = parseMoveAnswer({ moved: move(outcome), error: null, moves });
      expect(answer?.moved?.outcome).toEqual(outcome);
    }
    for (const outcome of [{ is: "done" }, { is: "stopped" }, { is: "gone" }, null]) {
      expect(parseMoveAnswer({ moved: move(outcome), error: null, moves })).toBeNull();
    }
    expect(parseMoveAnswer({ moved: null, error: "has-images", moves })?.error).toBe("has-images");
  });

  it("wants two different groups of the code", () => {
    expect(parseSetUp({ code: "marker", asked: [1, 6], vault: VAULT })).toEqual({
      code: "marker",
      asked: [1, 6],
      vault: VAULT,
    });
    for (const asked of [[1], [1, 1], [1, 2, 3], [1, -2], "12"]) {
      expect(parseSetUp({ code: "marker", asked, vault: VAULT })).toBeNull();
    }
    expect(parseSetUp({ code: "marker", asked: [1, 6], vault: "../x" })).toBeNull();
  });
});

describe("the commands", () => {
  it("name their session and never a note where the backend knows it", async () => {
    backend.answer = note;
    await expect(api.lockedStickyOpen(3)).resolves.toEqual(note);
    await expect(api.lockedOpen(3, ID)).resolves.toEqual(note);
    expect(backend.calls).toEqual([
      { command: "locked_sticky_open", args: { session: 3 } },
      { command: "locked_open", args: { session: 3, id: ID } },
    ]);
  });

  it("start over only when told to", async () => {
    const setUp = { code: "marker", asked: [1, 6], vault: VAULT };
    backend.answer = setUp;
    for (const startOver of [false, true]) {
      await expect(api.lockedBeginSetUp(startOver)).resolves.toEqual(setUp);
      expect(backend.calls.at(-1)).toEqual({ command: "locked_begin_set_up", args: { startOver } });
    }
  });

  it("reject an answer that is not one, without repeating it", async () => {
    backend.answer = { ...note, freshness: "marker" };
    const refused = await api.lockedOpen(3, ID).catch((error: unknown) => error);
    expect(refused).toBeInstanceOf(Error);
    expect(String(refused)).not.toContain("marker");
  });

  it("hear only what is sent to their own window", async () => {
    await api.onLockedCover("locked-note-1", () => undefined);
    await api.onLockedChanged("hub", () => undefined);
    expect(backend.listeners).toEqual([
      { event: "locked-cover", options: { target: "locked-note-1" } },
      { event: "locked-changed", options: { target: "hub" } },
    ]);
  });
});

const tauri = join(import.meta.dirname, "..", "src-tauri");

/** The `allow-…` permissions of a capability file and the windows that get them. */
function capability(name: string): { windows: string[]; permissions: string[] } {
  const parsed: unknown = JSON.parse(
    readFileSync(join(tauri, "capabilities", `${name}.json`), "utf8"),
  );
  const strings = (key: string): string[] => {
    const found = typeof parsed === "object" && parsed !== null ? Object.entries(parsed) : [];
    const value: unknown = found.find(([name]) => name === key)?.[1];
    if (!Array.isArray(value)) throw new Error(`${key} missing in ${name}`);
    return value.map((each) => String(each));
  };
  return { windows: strings("windows"), permissions: strings("permissions") };
}

describe("the backend", () => {
  const source = readFileSync(join(import.meta.dirname, "lockedApi.ts"), "utf8");
  const used = [...source.matchAll(/"(locked_\w+)"/g)].map((match) => match[1] ?? "");

  it("has every command named here, and no other of this kind", () => {
    const build = readFileSync(join(tauri, "build.rs"), "utf8");
    const offered = [...build.matchAll(/"(locked_\w+)"/g)].map((match) => match[1] ?? "");
    expect([...new Set(used)].sort()).toEqual(offered.sort());
  });

  it("lets only the notes area and a locked note itself at them", () => {
    const hub = capability("locked-notes");
    const sticky = capability("locked-note");
    expect(hub.windows).toEqual(["hub"]);
    expect(sticky.windows).toEqual(["locked-note-*"]);
    const permission = (command: string) => `allow-${command.replaceAll("_", "-")}`;
    const own = used.filter((command) => command.startsWith("locked_sticky_")).map(permission);
    expect(hub.permissions.filter((each) => own.includes(each))).toEqual([]);
    expect([...hub.permissions, ...own].sort()).toEqual([...new Set(used.map(permission))].sort());
    expect(sticky.permissions.filter((each) => each.startsWith("allow-")).sort()).toEqual(
      [
        ...own,
        "allow-get-settings",
        // Reading the text snippets (ADR 0072).
        "allow-list-snippets",
        "allow-locked-cancel-prompt",
        "allow-locked-copy",
        "allow-locked-draft",
        "allow-locked-drawn",
        "allow-locked-handed-over",
        "allow-locked-input",
        "allow-locked-lock",
        "allow-locked-save",
        "allow-locked-set-names",
        "allow-open-hub",
        "allow-window-ready",
      ].sort(),
    );
  });

  it("gives no other window a command of the locked notes", () => {
    const names = readdirSync(join(tauri, "capabilities")).map((file) =>
      file.replace(/\.json$/, ""),
    );
    expect(names).toContain("note");
    for (const name of names.filter((each) => !["locked-notes", "locked-note"].includes(each))) {
      const { permissions } = capability(name);
      expect(permissions.filter((each) => each.startsWith("allow-locked"))).toEqual([]);
    }
  });
});
