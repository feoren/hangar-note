import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import en from "../i18n/en.json";
import { DICTIONARIES } from "./allDictionaries";
import { LANGUAGES, UNTITLED_TITLES, type MessageKey } from "./i18n";
import { titleFromText } from "./notes";
import {
  afterSave,
  codeGroups,
  createSharedSession,
  isCopyLabel,
  newSharedTitle,
  parseMoved,
  parseProjectKey,
  parseSharedChanged,
  parseSaveCode,
  parseSaved,
  parseSharedNote,
  parseSharedRows,
  parseSharedStatus,
  parseSharedTrash,
  parseUnlock,
  parseVersion,
  pendingOpenStep,
  sharedErrorKey,
  sharedFolderKey,
  sharedHints,
  sharedLine,
  sharedTitleShown,
  unlockHint,
  viewOfError,
  viewOfStatus,
  type SavedOutcome,
  type SharedEditing,
  type SharedNote,
  type SharedView,
  type UnlockedStatus,
} from "./sharedNotes";

const ID = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
const COPY_ID = "0b7f6a0e-3c1d-4c5e-9a8b-1f2e3d4c5b6a";
const V1 = "a".repeat(64);
const V2 = "b".repeat(64);
const V3 = "c".repeat(64);
const V4 = "d".repeat(64);

function unlocked(extra: Partial<UnlockedStatus> = {}): UnlockedStatus {
  return {
    state: "unlocked",
    uncommitted: 0,
    ignored: false,
    unreadable: 0,
    resolved: [],
    ...extra,
  };
}

describe("parsing the backend's answers", () => {
  it("reads every state of a folder's shared notes", () => {
    expect(parseSharedStatus({ state: "unavailable" })).toEqual({ state: "unavailable" });
    expect(parseSharedStatus({ state: "off" })).toEqual({ state: "off" });
    expect(parseSharedStatus({ state: "newerFormat" })).toEqual({ state: "newerFormat" });
    expect(parseSharedStatus({ state: "team" })).toEqual({ state: "team" });
    expect(parseSharedStatus({ state: "locked", reason: "needsCode" })).toEqual({
      state: "locked",
      reason: "needsCode",
    });
    expect(parseSharedStatus({ state: "locked", reason: "damaged" })).toEqual({
      state: "locked",
      reason: "damaged",
    });
    expect(
      parseSharedStatus({
        state: "unlocked",
        uncommitted: 2,
        ignored: true,
        unreadable: 1,
        resolved: [
          { title: "Plan", copy: "Plan (other version)" },
          { title: "Ideas", copy: null },
        ],
      }),
    ).toEqual(
      unlocked({
        uncommitted: 2,
        ignored: true,
        unreadable: 1,
        resolved: [
          { title: "Plan", copy: "Plan (other version)" },
          { title: "Ideas", copy: null },
        ],
      }),
    );
  });

  it("refuses what is not one and cleans what it cannot trust", () => {
    expect(parseSharedStatus(null)).toBeNull();
    expect(parseSharedStatus("off")).toBeNull();
    expect(parseSharedStatus({ state: "open" })).toBeNull();
    expect(parseSharedStatus({ state: "locked", reason: "team" })).toBeNull();
    expect(
      parseSharedStatus({
        state: "unlocked",
        uncommitted: -1,
        ignored: "yes",
        unreadable: 1.5,
        resolved: [{ title: 3 }, "Plan", { title: "Kept", copy: 7 }],
      }),
    ).toEqual(unlocked({ resolved: [{ title: "Kept", copy: null }] }));
  });

  it("reads what typing a code did", () => {
    expect(parseUnlock({ outcome: "wrongCode" })).toEqual({ outcome: "wrongCode" });
    expect(parseUnlock({ outcome: "typo" })).toEqual({ outcome: "typo" });
    expect(parseUnlock({ outcome: "teamCode" })).toEqual({ outcome: "teamCode" });
    expect(parseUnlock({ outcome: "unlocked", status: { state: "unlocked" } })).toEqual({
      outcome: "unlocked",
      status: unlocked(),
    });
    expect(parseUnlock({ outcome: "unlocked", status: { state: "nope" } })).toBeNull();
    expect(parseUnlock({ outcome: "maybe" })).toBeNull();
  });

  it("reads what saving the code as a file did", () => {
    expect(parseSaveCode({ outcome: "saved", path: "D:\\code.txt" })).toEqual({
      outcome: "saved",
      path: "D:\\code.txt",
    });
    expect(parseSaveCode({ outcome: "cancelled" })).toEqual({ outcome: "cancelled" });
    expect(parseSaveCode({ outcome: "insideRepository" })).toEqual({
      outcome: "insideRepository",
    });
    expect(parseSaveCode({ outcome: "saved" })).toBeNull();
    expect(parseSaveCode({ outcome: "saved", path: "" })).toBeNull();
  });

  it("keeps the well formed rows of the list and of the trash only", () => {
    const row = { id: ID, title: "Plan", createdAt: 1, updatedAt: 2 };
    expect(
      parseSharedRows([
        row,
        { ...row, id: "../vault.json" },
        { ...row, id: ID.toUpperCase() },
        { ...row, title: null },
        { ...row, updatedAt: -1 },
        "x",
      ]),
    ).toEqual([row]);
    expect(parseSharedRows({ rows: [row] })).toEqual([]);
    expect(
      parseSharedTrash([
        { id: ID, title: "Gone", deletedAt: 5 },
        { id: ID, title: "Gone", deletedAt: "now" },
      ]),
    ).toEqual([{ id: ID, title: "Gone", deletedAt: 5 }]);
  });

  it("reads a note only with its text and a version of 64 hex digits", () => {
    const note = { id: ID, title: "Plan", text: "Hello", version: V1, createdAt: 1, updatedAt: 2 };
    expect(parseSharedNote(note)).toEqual(note);
    expect(parseSharedNote({ ...note, version: "v1" })).toBeNull();
    expect(parseSharedNote({ ...note, version: V1.toUpperCase() })).toBeNull();
    expect(parseSharedNote({ ...note, text: undefined })).toBeNull();
    expect(parseVersion(V2)).toBe(V2);
    expect(parseVersion(`${V2}0`)).toBeNull();
  });

  it("reads a save and a save kept as a copy", () => {
    expect(parseSaved({ outcome: "saved", version: V2 })).toEqual({
      outcome: "saved",
      version: V2,
    });
    expect(
      parseSaved({
        outcome: "savedAsCopy",
        id: COPY_ID,
        title: "Plan (other version)",
        version: V3,
      }),
    ).toEqual({ outcome: "savedAsCopy", id: COPY_ID, title: "Plan (other version)", version: V3 });
    expect(parseSaved({ outcome: "savedAsCopy", id: "x", title: "Plan", version: V3 })).toBeNull();
    expect(parseSaved({ outcome: "saved" })).toBeNull();
  });

  it("reads a move", () => {
    expect(parseMoved({ id: ID, sourceKept: true })).toEqual({ id: ID, sourceKept: true });
    expect(parseMoved({ id: ID })).toEqual({ id: ID, sourceKept: false });
    expect(parseMoved({ id: "" })).toBeNull();
  });
});

describe("the project's key and the event of a change elsewhere", () => {
  const KEY = "0123456789abcdef0123456789abcdef";
  const SHOP = "C:\\Projekte\\shop";

  it("reads the key of This project only as 32 hex digits", () => {
    expect(parseProjectKey(KEY)).toBe(KEY);
    expect(parseProjectKey(null)).toBeNull();
    expect(parseProjectKey(undefined)).toBeNull();
    expect(parseProjectKey("general")).toBeNull();
    expect(parseProjectKey(KEY.toUpperCase())).toBeNull();
    expect(parseProjectKey(`${KEY}0`)).toBeNull();
    expect(parseProjectKey("../../etc")).toBeNull();
  });

  it("reads the folder key of a shared-changed payload, and nothing else", () => {
    expect(parseSharedChanged({ folderKey: KEY })).toBe(KEY);
    expect(parseSharedChanged({ folderKey: "C:\\repo" })).toBeNull();
    expect(parseSharedChanged({ folder: KEY })).toBeNull();
    expect(parseSharedChanged(KEY)).toBeNull();
    expect(parseSharedChanged(null)).toBeNull();
  });

  it("takes the status's key for This project, even before it has private notes", () => {
    const status = { project: SHOP, projectKey: KEY };
    expect(sharedFolderKey({ path: SHOP }, status, [])).toBe(KEY);
    // The same folder spelled otherwise (case, a slash at the end) is the same project.
    expect(sharedFolderKey({ path: "c:/projekte/shop/" }, status, [])).toBe(KEY);
  });

  it("takes the folders list's key for any other project, and none for General", () => {
    const folders = [
      { path: null, folderKey: "general" },
      { path: "C:\\Projekte\\web", folderKey: "f".repeat(32) },
    ];
    const status = { project: SHOP, projectKey: KEY };
    expect(sharedFolderKey({ path: "C:\\Projekte\\web" }, status, folders)).toBe("f".repeat(32));
    expect(sharedFolderKey({ path: "C:\\Projekte\\other" }, status, folders)).toBeNull();
    expect(sharedFolderKey({ path: null }, status, folders)).toBeNull();
    expect(sharedFolderKey(null, status, folders)).toBeNull();
  });

  it("falls back to the folders list with an older backend or a bad key", () => {
    const folders = [{ path: SHOP, folderKey: "e".repeat(32) }];
    expect(sharedFolderKey({ path: SHOP }, { project: SHOP }, folders)).toBe("e".repeat(32));
    expect(sharedFolderKey({ path: SHOP }, { project: SHOP, projectKey: 7 }, folders)).toBe(
      "e".repeat(32),
    );
    expect(sharedFolderKey({ path: SHOP }, null, [])).toBeNull();
  });
});

describe("the recovery code and the copy label", () => {
  it("splits a notes recovery code into its 8 groups of 4", () => {
    expect(codeGroups("N7QK-3M2D-ZX8P-4RTW-9HJA-B6CE-5FGV-1YS0")).toEqual([
      "N7QK",
      "3M2D",
      "ZX8P",
      "4RTW",
      "9HJA",
      "B6CE",
      "5FGV",
      "1YS0",
    ]);
  });

  it("shows nothing as a code that is not one", () => {
    expect(codeGroups("T7QK-3M2D-ZX8P-4RTW-9HJA-B6CE-5FGV-1YS0")).toBeNull();
    expect(codeGroups("N7QK-3M2D-ZX8P-4RTW-9HJA-B6CE-5FGV")).toBeNull();
    // Crockford base32 has no I, L, O or U.
    expect(codeGroups("N7QK-3M2D-ZX8P-4RTW-9HJA-B6CE-5FGV-1YSO")).toBeNull();
    expect(codeGroups("n7qk-3m2d-zx8p-4rtw-9hja-b6ce-5fgv-1ys0")).toBeNull();
  });

  it("takes a copy label the backend takes, and only that", () => {
    expect(isCopyLabel("other version")).toBe(true);
    expect(isCopyLabel("  other version  ")).toBe(true);
    expect(isCopyLabel("x".repeat(40))).toBe(true);
    expect(isCopyLabel("x".repeat(41))).toBe(false);
    expect(isCopyLabel("")).toBe(false);
    expect(isCopyLabel("   ")).toBe(false);
    expect(isCopyLabel("other (version)")).toBe(false);
    expect(isCopyLabel("other, version")).toBe(false);
    expect(isCopyLabel("other\nversion")).toBe(false);
  });

  it("has a copy label the backend takes in every language", () => {
    for (const language of LANGUAGES) {
      const label = DICTIONARIES[language]["sharedNotes.otherVersion"];
      expect(isCopyLabel(label), language).toBe(true);
    }
  });
});

describe("the Shared group", () => {
  const views: SharedView[] = [
    { kind: "hidden" },
    { kind: "loading" },
    { kind: "off" },
    { kind: "locked" },
    { kind: "damaged" },
    { kind: "newerFormat" },
    { kind: "team" },
    { kind: "unsafeFolder" },
    { kind: "lockUnavailable" },
    { kind: "keychainUnusable" },
    { kind: "failed", key: "sharedNotes.errorGit" },
    { kind: "open", status: unlocked() },
  ];

  it("shows each state of the backend as its own view", () => {
    expect(viewOfStatus({ state: "unavailable" })).toEqual({ kind: "hidden" });
    expect(viewOfStatus({ state: "off" })).toEqual({ kind: "off" });
    expect(viewOfStatus({ state: "locked", reason: "needsCode" })).toEqual({ kind: "locked" });
    expect(viewOfStatus({ state: "locked", reason: "damaged" })).toEqual({ kind: "damaged" });
    expect(viewOfStatus({ state: "newerFormat" })).toEqual({ kind: "newerFormat" });
    expect(viewOfStatus({ state: "team" })).toEqual({ kind: "team" });
    expect(viewOfStatus(unlocked({ uncommitted: 1 }))).toEqual({
      kind: "open",
      status: unlocked({ uncommitted: 1 }),
    });
  });

  it("turns the errors of the status into calm states, the rest into a line with Try again", () => {
    expect(viewOfError("not-repository")).toEqual({ kind: "hidden" });
    expect(viewOfError("unsafe-folder")).toEqual({ kind: "unsafeFolder" });
    expect(viewOfError("lock-unavailable")).toEqual({ kind: "lockUnavailable" });
    expect(viewOfError("keychain-unusable")).toEqual({ kind: "keychainUnusable" });
    expect(viewOfError("team-vault")).toEqual({ kind: "team" });
    expect(viewOfError("git")).toEqual({ kind: "failed", key: "sharedNotes.errorGit" });
    expect(viewOfError(new Error("boom"))).toEqual({ kind: "failed", key: "error.failed" });
  });

  it("offers at most one action, and the right one", () => {
    const actions = views.map((view) => [view.kind, sharedLine(view)?.action ?? null]);
    expect(actions).toEqual([
      ["hidden", null],
      ["loading", null],
      ["off", "turnOn"],
      ["locked", "unlock"],
      ["damaged", null],
      ["newerFormat", null],
      ["team", null],
      ["unsafeFolder", null],
      ["lockUnavailable", "retry"],
      ["keychainUnusable", null],
      ["failed", "retry"],
      ["open", null],
    ]);
    expect(sharedLine({ kind: "team" })?.text).toBe("sharedNotes.teamLine");
    expect(sharedLine({ kind: "off" })?.text).toBe("sharedNotes.offLine");
  });

  it("says in one quiet line what is resolved, not committed, ignored or unreadable", () => {
    expect(sharedHints(unlocked())).toEqual([]);
    expect(
      sharedHints(
        unlocked({ uncommitted: 3, unreadable: 1, resolved: [{ title: "Plan", copy: null }] }),
      ),
    ).toEqual([
      { kind: "text", key: "sharedNotes.resolved", params: { title: "Plan" } },
      { kind: "plural", base: "sharedNotes.uncommitted", count: 3 },
      { kind: "plural", base: "sharedNotes.unreadable", count: 1 },
    ]);
    // Ignored by Git: nothing is ever committed, so the count would mislead.
    expect(sharedHints(unlocked({ ignored: true, uncommitted: 4 }))).toEqual([
      { kind: "text", key: "sharedNotes.ignored" },
    ]);
    expect(
      sharedHints(
        unlocked({
          resolved: [
            { title: "A", copy: "A (x)" },
            { title: "B", copy: null },
          ],
        }),
      ),
    ).toEqual([{ kind: "text", key: "sharedNotes.resolvedMany", params: { count: 2 } }]);
  });
});

describe("errors", () => {
  /** Every code of ADR 0021, "Commands". */
  const CODES = [
    "not-allowed",
    "invalid",
    "not-repository",
    "already-on",
    "not-on",
    "no-setup",
    "locked",
    "damaged",
    "newer-format",
    "team-vault",
    "not-found",
    "unreadable",
    "invalid-id",
    "invalid-title",
    "too-large",
    "unsafe-folder",
    "keychain-unusable",
    "keychain",
    "busy",
    "lock-unavailable",
    "changed",
    "git",
    "crypto",
    "on-desktop",
    "clipboard",
    "not-a-path",
    "task",
    "denied",
    "disk-full",
    "io",
  ];

  it("has its own sentence for every code, never the general one", () => {
    const keys = Object.keys(en);
    for (const code of CODES) {
      const key = sharedErrorKey(code);
      expect(key, code).not.toBe("error.failed");
      expect(keys, code).toContain(key);
    }
  });

  it("says a general sentence for anything else, never the backend's text", () => {
    expect(sharedErrorKey("C:\\secret\\path")).toBe("error.failed");
    expect(sharedErrorKey("toString")).toBe("error.failed");
    expect(sharedErrorKey(new Error("not-found"))).toBe("error.failed");
    expect(sharedErrorKey(undefined)).toBe("error.failed");
  });

  it("answers a code that did not open calmly, and nothing when it did", () => {
    const hints: (MessageKey | null)[] = [
      unlockHint({ outcome: "wrongCode" }),
      unlockHint({ outcome: "typo" }),
      unlockHint({ outcome: "teamCode" }),
      unlockHint({ outcome: "unlocked", status: unlocked() }),
    ];
    expect(hints).toEqual([
      "sharedNotes.wrongCode",
      "sharedNotes.typo",
      "sharedNotes.teamCode",
      null,
    ]);
  });
});

describe("the title of a shared note's page", () => {
  it("shows the title as a heading only where the text does not say it already", () => {
    const shown = (title: string, text: string) =>
      sharedTitleShown(title, titleFromText(text), UNTITLED_TITLES);
    expect(shown("Plan", "Some text")).toBe(true);
    expect(shown("Plan", "# Plan\nText")).toBe(false);
    expect(shown("Plan", "- [ ] **Plan**")).toBe(false);
    expect(shown("Plan", "# Plan B")).toBe(true);
    // A new note's title follows the first line; in any language.
    expect(shown("Note 3", "Some text")).toBe(false);
    expect(shown("Notiz 1", "")).toBe(false);
    expect(shown("Note 3 (other version)", "Some text")).toBe(true);
    expect(sharedTitleShown("Plan", null, UNTITLED_TITLES)).toBe(true);
  });
});

describe("new notes and editing", () => {
  it("titles a new shared note with the smallest free number", () => {
    expect(newSharedTitle("Note", [])).toBe("Note 1");
    expect(newSharedTitle("Note", [{ title: "Note 1" }, { title: "note 2" }])).toBe("Note 3");
    expect(newSharedTitle("Note", [{ title: "Note 2" }])).toBe("Note 1");
  });

  it("goes on with the new version after a save, and with the copy after a copy", () => {
    const editing: SharedEditing = { id: ID, title: "Plan", version: V1 };
    expect(afterSave(editing, { outcome: "saved", version: V2 })).toEqual({
      editing: { id: ID, title: "Plan", version: V2 },
      copied: null,
    });
    expect(
      afterSave(editing, {
        outcome: "savedAsCopy",
        id: COPY_ID,
        title: "Plan (other version)",
        version: V3,
      }),
    ).toEqual({
      editing: { id: COPY_ID, title: "Plan (other version)", version: V3 },
      copied: "Plan (other version)",
    });
  });

  describe("a session", () => {
    beforeEach(() => {
      vi.useFakeTimers();
    });
    afterEach(() => {
      vi.useRealTimers();
    });

    function session(answers: SavedOutcome[], title = "Plan") {
      const saves: { id: string; text: string; version: string }[] = [];
      const renames: { id: string; title: string; version: string }[] = [];
      const copied: string[] = [];
      const states: string[] = [];
      const started = createSharedSession({
        start: { id: ID, title, version: V1 },
        save: (id, text, version) => {
          saves.push({ id, text, version });
          const answer = answers.shift();
          return answer === undefined ? Promise.reject(new Error("io")) : Promise.resolve(answer);
        },
        rename: (id, next, version) => {
          renames.push({ id, title: next, version });
          return Promise.resolve(V4);
        },
        untitledBases: ["Note"],
        onEditing: () => undefined,
        onCopied: (each) => copied.push(each),
        onState: (state) => states.push(state),
        delayMs: 100,
      });
      return { started, saves, renames, copied, states };
    }

    it("saves after the quiet time with the version it read, then with each new one", async () => {
      const s = session([
        { outcome: "saved", version: V2 },
        { outcome: "saved", version: V3 },
      ]);
      s.started.change("one");
      s.started.change("one two");
      expect(s.saves).toEqual([]);
      await vi.advanceTimersByTimeAsync(100);
      expect(s.saves).toEqual([{ id: ID, text: "one two", version: V1 }]);
      s.started.change("one two three");
      expect(await s.started.flush()).toBe(true);
      expect(s.saves[1]).toEqual({ id: ID, text: "one two three", version: V2 });
      expect(s.started.current()).toEqual({ id: ID, title: "Plan", version: V3 });
    });

    it("writes into the copy after a save kept as a copy, never over the other version", async () => {
      const s = session([
        { outcome: "savedAsCopy", id: COPY_ID, title: "Plan (other version)", version: V2 },
        { outcome: "saved", version: V3 },
      ]);
      s.started.change("mine");
      await s.started.flush();
      expect(s.copied).toEqual(["Plan (other version)"]);
      s.started.change("mine, more");
      await s.started.flush();
      expect(s.saves[1]).toEqual({ id: COPY_ID, text: "mine, more", version: V2 });
      expect(s.renames).toEqual([]);
    });

    it("lets a title like Note 3 follow the first line, against the version just saved", async () => {
      const s = session([{ outcome: "saved", version: V2 }], "Note 3");
      s.started.change("# Release plan\nFriday");
      await s.started.flush();
      expect(s.renames).toEqual([{ id: ID, title: "Release plan", version: V2 }]);
      expect(s.started.current()).toEqual({ id: ID, title: "Release plan", version: V4 });
    });

    it("renames after everything typed is saved, with the version that save answered", async () => {
      const s = session([{ outcome: "saved", version: V2 }]);
      s.started.change("text");
      await s.started.renameTo("Plan B");
      expect(s.saves).toHaveLength(1);
      expect(s.renames).toEqual([{ id: ID, title: "Plan B", version: V2 }]);
      expect(s.started.current().title).toBe("Plan B");
    });

    function fresh(version: string, text = "From Hangar"): SharedNote {
      return { id: ID, title: "Plan", text, version, createdAt: 1, updatedAt: 3 };
    }

    it("reads the note again while nothing waits, and saves against the version read", async () => {
      const s = session([{ outcome: "saved", version: V4 }]);
      const read = vi.fn(() => Promise.resolve(fresh(V3)));
      expect(await s.started.refresh(read)).toEqual(fresh(V3));
      expect(read).toHaveBeenCalledWith(ID);
      expect(s.started.current()).toEqual({ id: ID, title: "Plan", version: V3 });
      s.started.change("From Hangar, and me");
      await s.started.flush();
      expect(s.saves).toEqual([{ id: ID, text: "From Hangar, and me", version: V3 }]);
    });

    it("never reads over text typed here that waits for its save", async () => {
      const s = session([{ outcome: "saved", version: V2 }]);
      const read = vi.fn(() => Promise.resolve(fresh(V3)));
      s.started.change("mine");
      expect(await s.started.refresh(read)).toBeNull();
      expect(read).not.toHaveBeenCalled();
      expect(s.started.current().version).toBe(V1);
    });

    it("keeps text typed while the note was read", async () => {
      const s = session([]);
      const read = vi.fn(() => {
        s.started.change("typed meanwhile");
        return Promise.resolve(fresh(V3));
      });
      expect(await s.started.refresh(read)).toBeNull();
      expect(s.started.current().version).toBe(V1);
    });

    it("changes nothing when the note is as it was, or cannot be read", async () => {
      const s = session([]);
      expect(await s.started.refresh(() => Promise.resolve(fresh(V1)))).toBeNull();
      expect(await s.started.refresh(() => Promise.reject(new Error("not-found")))).toBeNull();
      expect(s.started.current().version).toBe(V1);
    });

    it("waits after a failed save: that text is still not on disk", async () => {
      const s = session([]);
      s.started.change("text");
      await s.started.flush();
      const read = vi.fn(() => Promise.resolve(fresh(V3)));
      expect(await s.started.refresh(read)).toBeNull();
      expect(read).not.toHaveBeenCalled();
    });

    it("keeps a failed save pending and says so", async () => {
      const s = session([]);
      s.started.change("text");
      expect(await s.started.flush()).toBe(false);
      expect(s.states).toContain("failed");
      await expect(s.started.renameTo("Other")).rejects.toThrow();
      expect(s.renames).toEqual([]);
    });
  });
});

describe("a shared note asked for by Hangar (open --shared)", () => {
  const KEY = "0123456789abcdef0123456789abcdef";
  const OTHER = "f".repeat(32);
  const waiting = { folderKey: KEY, id: ID, reached: false };
  const reached = { ...waiting, reached: true };
  const open: SharedView = {
    kind: "open",
    status: { state: "unlocked", uncommitted: 0, ignored: false, unreadable: 0, resolved: [] },
  };

  it("waits while the notes area still switches to the project", () => {
    expect(pendingOpenStep(waiting, null, { kind: "hidden" })).toEqual({
      kind: "wait",
      pending: waiting,
    });
    expect(pendingOpenStep(waiting, OTHER, open)).toEqual({ kind: "wait", pending: waiting });
  });

  it("opens the note once the project's shared notes are open", () => {
    expect(pendingOpenStep(waiting, KEY, open)).toEqual({ kind: "open", id: ID });
    expect(pendingOpenStep(reached, KEY, open)).toEqual({ kind: "open", id: ID });
  });

  it("waits while the project loads and while it is locked, for the code", () => {
    expect(pendingOpenStep(waiting, KEY, { kind: "loading" })).toEqual({
      kind: "wait",
      pending: reached,
    });
    expect(pendingOpenStep(waiting, KEY, { kind: "locked" })).toEqual({
      kind: "wait",
      pending: reached,
    });
    // Nothing changed: the same object comes back.
    const step = pendingOpenStep(reached, KEY, { kind: "locked" });
    expect(step.kind === "wait" && step.pending).toBe(reached);
  });

  it("ends without opening for every other line of the group", () => {
    const others: SharedView[] = [
      { kind: "hidden" },
      { kind: "off" },
      { kind: "team" },
      { kind: "damaged" },
      { kind: "newerFormat" },
      { kind: "unsafeFolder" },
      { kind: "lockUnavailable" },
      { kind: "keychainUnusable" },
      { kind: "failed", key: "error.failed" },
    ];
    for (const view of others) {
      expect(pendingOpenStep(waiting, KEY, view), view.kind).toEqual({ kind: "drop" });
    }
  });

  it("ends once the person moved on to another project", () => {
    expect(pendingOpenStep(reached, OTHER, open)).toEqual({ kind: "drop" });
    expect(pendingOpenStep(reached, null, { kind: "hidden" })).toEqual({ kind: "drop" });
  });
});
