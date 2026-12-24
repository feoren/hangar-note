import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import en from "../i18n/en.json";
import { DICTIONARIES } from "./allDictionaries";
import { LANGUAGES, UNTITLED_TITLES, type MessageKey } from "./i18n";
import { titleFromText } from "./notes";
import {
  afterSave,
  filterShared,
  hitsOfRows,
  folderOfKey,
  parseSharedHits,
  withSharedColor,
  asksBeforeMoveOut,
  codeGroups,
  copyLabel,
  createSharedSession,
  editingOf,
  failedSave,
  asksOnFocus,
  followsTeam,
  isOpen,
  isCopyLabel,
  NO_SAVE_FAILURES,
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
  parseSharedVersions,
  parseTeamOverview,
  parseUnlock,
  parseVersion,
  parseVersionText,
  pendingOpenStep,
  saveRetry,
  sharedErrorKey,
  sharedVersionErrorKey,
  sharedFolderKey,
  sharedHints,
  sharedLine,
  sharedTitleShown,
  SLOW_RETRY_MS,
  stickyBody,
  stickyLetsGo,
  teamLine,
  unlockHint,
  viewOfError,
  viewOfStatus,
  type SavedOutcome,
  type SharedEditing,
  type SharedNote,
  type SharedView,
  type TeamReason,
  type TeamUnlockedStatus,
  type UnlockedStatus,
} from "./sharedNotes";

const ID = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
const COPY_ID = "0b7f6a0e-3c1d-4c5e-9a8b-1f2e3d4c5b6a";
const VAULT = "0a".repeat(16);
const V1 = "a".repeat(64);
const V2 = "b".repeat(64);
const V3 = "c".repeat(64);
const V4 = "d".repeat(64);

describe("earlier versions of shared notes (ADR 0023)", () => {
  const row = {
    id: "1764400000000-c",
    at: 1_764_400_000_000,
    kind: "cut",
    bytes: 900,
    preview: null,
    same: false,
  };
  const answer = {
    title: "Plan",
    text: "Hallo",
    version: V1,
    onDesktop: false,
    enabled: true,
    versions: [row, { ...row, id: "5-e", kind: "edit", preview: "Alt" }],
  };

  it("checks the versions field by field and leaves out a row it cannot trust", () => {
    expect(parseSharedVersions(answer)).toEqual(answer);
    const parsed = parseSharedVersions({
      ...answer,
      versions: [
        row,
        { ...row, id: "../5-e" },
        { ...row, id: "5-x" },
        { ...row, kind: "later" },
        { ...row, preview: 3 },
        { ...row, same: "no" },
        { ...row, at: -1 },
      ],
    });
    expect(parsed?.versions).toEqual([row]);
    expect(parseSharedVersions({ ...answer, version: "v1" })).toBeNull();
    expect(parseSharedVersions({ ...answer, onDesktop: "no" })).toBeNull();
    expect(parseSharedVersions({ ...answer, versions: null })).toBeNull();
    expect(parseSharedVersions("x")).toBeNull();
  });

  it("checks one version's text and its old-key mark", () => {
    expect(parseVersionText({ text: "Alt", oldKey: true })).toEqual({ text: "Alt", oldKey: true });
    expect(parseVersionText({ text: "Alt" })).toBeNull();
    expect(parseVersionText({ text: 1, oldKey: false })).toBeNull();
  });

  it("says why a version did not come back in the page's own words", () => {
    expect(sharedVersionErrorKey("old-key")).toBe("versions.oldKey");
    expect(sharedVersionErrorKey("on-desktop")).toBe("versions.onDesktopShared");
    expect(sharedVersionErrorKey("versions-off")).toBe("versions.offError");
    expect(sharedVersionErrorKey("renewing")).toBe(sharedErrorKey("renewing"));
    expect(sharedVersionErrorKey("locked")).toBe(sharedErrorKey("locked"));
  });
});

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

function teamOpen(extra: Partial<TeamUnlockedStatus> = {}): TeamUnlockedStatus {
  return {
    state: "teamUnlocked",
    save: "ok",
    uncommitted: 0,
    ignored: false,
    unreadable: 0,
    resolved: [],
    ...extra,
  };
}

/** Every reason a team's notes do not open here, as the backend sends it. */
const TEAM_REASONS: TeamReason[] = [
  "hangarNotRunning",
  "hangarOutdated",
  "unknownFolder",
  "notMember",
  "notLinked",
  "waiting",
  "oldServer",
  "hangarBusy",
  "changed",
];

describe("parsing the backend's answers", () => {
  it("reads every state of a folder's shared notes", () => {
    expect(parseSharedStatus({ state: "unavailable" })).toEqual({ state: "unavailable" });
    expect(parseSharedStatus({ state: "off" })).toEqual({ state: "off" });
    expect(parseSharedStatus({ state: "newerFormat" })).toEqual({ state: "newerFormat" });
    for (const reason of TEAM_REASONS) {
      expect(parseSharedStatus({ state: "team", reason }), reason).toEqual({
        state: "team",
        reason,
      });
    }
    expect(parseSharedStatus({ state: "locked", reason: "needsCode" })).toEqual({
      state: "locked",
      reason: "needsCode",
    });
    expect(parseSharedStatus({ state: "locked", reason: "damaged" })).toEqual({
      state: "locked",
      reason: "damaged",
    });
    expect(parseSharedStatus({ state: "locked", reason: "downgraded" })).toEqual({
      state: "locked",
      reason: "downgraded",
    });
    expect(parseSharedStatus({ state: "locked", reason: "other" })).toBeNull();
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

  it("reads a team's open notes with whether saving goes through", () => {
    expect(
      parseSharedStatus({
        state: "teamUnlocked",
        save: "renewing",
        uncommitted: 1,
        ignored: false,
        unreadable: 2,
        resolved: [{ title: "Plan", copy: null }],
      }),
    ).toEqual(
      teamOpen({
        save: "renewing",
        uncommitted: 1,
        unreadable: 2,
        resolved: [{ title: "Plan", copy: null }],
      }),
    );
    expect(parseSharedStatus({ state: "teamUnlocked", save: "stale" })).toEqual(
      teamOpen({ save: "stale" }),
    );
    expect(parseSharedStatus({ state: "teamUnlocked", save: "ok", uncommitted: -3 })).toEqual(
      teamOpen(),
    );
  });

  it("refuses a team's state without a reason or a save it knows", () => {
    expect(parseSharedStatus({ state: "team" })).toBeNull();
    expect(parseSharedStatus({ state: "team", reason: "sleeping" })).toBeNull();
    expect(parseSharedStatus({ state: "team", reason: "toString" })).toBeNull();
    expect(parseSharedStatus({ state: "teamUnlocked" })).toBeNull();
    expect(parseSharedStatus({ state: "teamUnlocked", save: "paused" })).toBeNull();
    expect(parseUnlock({ outcome: "unlocked", status: { state: "team" } })).toBeNull();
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

  it('reads the Team level\'s overview of a folder (ADR 0022, "Team level")', () => {
    const row = {
      id: "5e6f7a8b-0000-4000-8000-000000000001",
      title: "Plan",
      createdAt: 1,
      updatedAt: 2,
      oldKey: true,
      color: "sky",
      onDesktop: true,
    };
    expect(parseTeamOverview({ state: "notTeam" })).toEqual({ state: "notTeam" });
    expect(parseTeamOverview({ state: "team", reason: "notLinked" })).toEqual({
      state: "team",
      reason: "notLinked",
    });
    expect(
      parseTeamOverview({
        state: "teamUnlocked",
        save: "renewing",
        unreadable: 2,
        notes: [row, { id: "../x", title: "bad", createdAt: 1, updatedAt: 1 }],
      }),
    ).toEqual({ state: "teamUnlocked", save: "renewing", unreadable: 2, notes: [row] });
    expect(parseTeamOverview({ state: "teamFailed", error: "io" })).toEqual({
      state: "teamFailed",
      error: "io",
    });
    // Anything the backend does not promise is no answer.
    expect(parseTeamOverview(null)).toBeNull();
    expect(parseTeamOverview({ state: "unlocked" })).toBeNull();
    expect(parseTeamOverview({ state: "team", reason: "sleeping" })).toBeNull();
    expect(parseTeamOverview({ state: "teamUnlocked", save: "ok" })).toBeNull();
    expect(parseTeamOverview({ state: "teamUnlocked", save: "paused", notes: [] })).toBeNull();
    expect(parseTeamOverview({ state: "teamFailed", error: "C:\\x" })).toBeNull();
    expect(parseTeamOverview({ state: "teamFailed", error: "x".repeat(65) })).toBeNull();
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
    const row = {
      id: ID,
      title: "Plan",
      createdAt: 1,
      updatedAt: 2,
      oldKey: false,
      color: "mint",
      onDesktop: false,
    };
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
        { id: ID, title: "Gone", deletedAt: 5, color: "rose" },
        { id: ID, title: "Gone", deletedAt: "now" },
      ]),
    ).toEqual([{ id: ID, title: "Gone", deletedAt: 5, color: "rose" }]);
    // An older backend sends no color, a broken one an unknown color: the default.
    expect(parseSharedRows([{ ...row, color: "neon" }])).toEqual([{ ...row, color: "lemon" }]);
    expect(parseSharedTrash([{ id: ID, title: "Gone", deletedAt: 5 }])).toEqual([
      { id: ID, title: "Gone", deletedAt: 5, color: "lemon" },
    ]);
  });

  it("keeps the well formed search hits only, never a path", () => {
    const hit = {
      folderKey: "0123456789abcdef0123456789abcdef",
      id: ID,
      title: "Plan",
      project: "atlas-web",
      excerpt: "the plan",
      updatedAt: 3,
      color: "sky",
      onDesktop: true,
    };
    const hits = parseSharedHits([
      { ...hit, path: "/secret/path" },
      { ...hit, folderKey: "general" },
      { ...hit, id: "../x" },
      { ...hit, project: null },
      { ...hit, updatedAt: "soon" },
      { ...hit, excerpt: 5, color: "neon", onDesktop: "yes" },
      null,
    ]);
    expect(hits).toEqual([hit, { ...hit, excerpt: "", color: "lemon", onDesktop: false }]);
    expect(Object.keys(hits[0] ?? {})).not.toContain("path");
    expect(parseSharedHits({ hits: [hit] })).toEqual([]);
  });

  it("marks a note with an old key only when the backend says so, never by default", () => {
    const row = { id: ID, title: "Plan", createdAt: 1, updatedAt: 2 };
    const colored = { ...row, color: "lemon", onDesktop: false };
    expect(parseSharedRows([{ ...row, oldKey: true }])).toEqual([{ ...colored, oldKey: true }]);
    // An older backend sends no field; anything but `true` is no mark.
    expect(parseSharedRows([row])).toEqual([{ ...colored, oldKey: false }]);
    expect(parseSharedRows([{ ...row, oldKey: "yes" }])).toEqual([{ ...colored, oldKey: false }]);
    const note = { ...row, text: "Hi", version: V1 };
    expect(parseSharedNote({ ...note, oldKey: true })).toEqual({ ...note, oldKey: true });
    expect(parseSharedNote(note)).toEqual({ ...note, oldKey: false });
  });

  it("reads a note only with its text and a version of 64 hex digits", () => {
    const note = {
      id: ID,
      title: "Plan",
      text: "Hello",
      version: V1,
      createdAt: 1,
      updatedAt: 2,
      oldKey: false,
    };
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

  it("falls back to the English label where a dictionary has one the backend refuses", () => {
    expect(copyLabel("  andere Version  ")).toBe("andere Version");
    expect(copyLabel("other (version)")).toBe("other version");
    expect(copyLabel("")).toBe("other version");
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
    { kind: "downgraded" },
    { kind: "changed", vault: VAULT },
    { kind: "newerFormat" },
    { kind: "team", reason: "notMember" },
    { kind: "unsafeFolder" },
    { kind: "lockUnavailable" },
    { kind: "keychainUnusable" },
    { kind: "failed", key: "sharedNotes.errorGit" },
    { kind: "open", status: unlocked() },
  ];

  it("shows a team's notes that do not open here with their reason, and open ones as notes", () => {
    for (const reason of TEAM_REASONS) {
      expect(viewOfStatus({ state: "team", reason }), reason).toEqual({ kind: "team", reason });
    }
    expect(viewOfStatus(teamOpen({ save: "stale" }))).toEqual({
      kind: "open",
      status: teamOpen({ save: "stale" }),
    });
  });

  it("says in one line why a team's notes do not open here, as Hangar words it", () => {
    const lines = TEAM_REASONS.map((reason) => [reason, sharedLine({ kind: "team", reason })]);
    expect(lines).toEqual([
      ["hangarNotRunning", { text: "sharedNotes.teamStartHangar", action: null }],
      ["hangarOutdated", { text: "sharedNotes.teamUpdateHangar", action: null }],
      ["unknownFolder", { text: "sharedNotes.teamUnknownFolder", action: null }],
      ["notMember", { text: "sharedNotes.teamLocked", action: null }],
      ["notLinked", { text: "sharedNotes.teamNotLinked", action: null }],
      ["waiting", { text: "sharedNotes.teamWaiting", action: null }],
      ["oldServer", { text: "sharedNotes.oldServer", action: null }],
      ["hangarBusy", { text: "sharedNotes.teamHangarBusy", action: "retry" }],
      ["changed", { text: "sharedNotes.teamChanged", action: "retry" }],
    ]);
    const keys = Object.keys(en);
    for (const reason of TEAM_REASONS) expect(keys).toContain(teamLine(reason).text);
  });

  it("follows Hangar's team state only for a team's notes", () => {
    expect(followsTeam({ kind: "team", reason: "hangarNotRunning" })).toBe(true);
    expect(followsTeam({ kind: "open", status: teamOpen() })).toBe(true);
    expect(followsTeam({ kind: "open", status: unlocked() })).toBe(false);
    expect(followsTeam({ kind: "off" })).toBe(false);
    expect(followsTeam({ kind: "locked" })).toBe(false);
    expect(followsTeam({ kind: "hidden" })).toBe(false);
  });

  it("asks again on the focus while a note of the list sits on the desktop", () => {
    const solo: SharedView = { kind: "open", status: unlocked() };
    const away = [{ onDesktop: false }, { onDesktop: true }];
    // A sticky note's saves are the app's own, which the watch leaves out: the focus brings the
    // row's time and old-key mark up to date.
    expect(asksOnFocus(solo, away)).toBe(true);
    expect(asksOnFocus(solo, [{ onDesktop: false }])).toBe(false);
    expect(asksOnFocus(solo, null)).toBe(false);
    // As before: no vault, and a team's notes.
    expect(asksOnFocus({ kind: "off" }, null)).toBe(true);
    expect(asksOnFocus({ kind: "open", status: teamOpen() }, [])).toBe(true);
    expect(asksOnFocus({ kind: "locked" }, away)).toBe(false);
  });

  it("says first that saving a team's notes waits, then the rest", () => {
    expect(sharedHints(teamOpen())).toEqual([]);
    expect(sharedHints(teamOpen({ save: "renewing", uncommitted: 2 }))).toEqual([
      { kind: "text", key: "sharedNotes.renewing" },
      { kind: "plural", base: "sharedNotes.uncommitted", count: 2 },
    ]);
    expect(sharedHints(teamOpen({ save: "stale" }))).toEqual([
      { kind: "text", key: "sharedNotes.stale" },
    ]);
  });

  it("shows each state of the backend as its own view", () => {
    expect(viewOfStatus({ state: "unavailable" })).toEqual({ kind: "hidden" });
    expect(viewOfStatus({ state: "off" })).toEqual({ kind: "off" });
    expect(viewOfStatus({ state: "locked", reason: "needsCode" })).toEqual({ kind: "locked" });
    expect(viewOfStatus({ state: "locked", reason: "damaged" })).toEqual({ kind: "damaged" });
    expect(viewOfStatus({ state: "locked", reason: "downgraded" })).toEqual({
      kind: "downgraded",
    });
    expect(viewOfStatus({ state: "newerFormat" })).toEqual({ kind: "newerFormat" });
    expect(viewOfStatus({ state: "team", reason: "waiting" })).toEqual({
      kind: "team",
      reason: "waiting",
    });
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
    expect(viewOfError("downgraded")).toEqual({ kind: "downgraded" });
    expect(viewOfError("team-vault")).toEqual({ kind: "team", reason: "changed" });
    expect(viewOfError("vault-changed")).toEqual({ kind: "team", reason: "changed" });
    expect(viewOfError("hangar-not-running")).toEqual({ kind: "team", reason: "hangarNotRunning" });
    expect(viewOfError("hangar-outdated")).toEqual({ kind: "team", reason: "hangarOutdated" });
    expect(viewOfError("hangar-busy")).toEqual({ kind: "team", reason: "hangarBusy" });
    expect(viewOfError("not-delivered")).toEqual({ kind: "team", reason: "hangarBusy" });
    expect(viewOfError("unknown-folder")).toEqual({ kind: "team", reason: "unknownFolder" });
    expect(viewOfError("team-locked")).toEqual({ kind: "team", reason: "changed" });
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
      ["downgraded", null],
      ["changed", "accept"],
      ["newerFormat", null],
      ["team", null],
      ["unsafeFolder", null],
      ["lockUnavailable", "retry"],
      ["keychainUnusable", null],
      ["failed", "retry"],
      ["open", null],
    ]);
    expect(sharedLine({ kind: "off" })?.text).toBe("sharedNotes.offLine");
    // Locked with no way out in the app: the team's file has to come back.
    expect(sharedLine({ kind: "downgraded" })).toEqual({
      text: "sharedNotes.downgraded",
      action: null,
    });
  });

  it("shows other shared notes than the confirmed ones as changed, until the person says yes", () => {
    const status = { state: "changed", vault: VAULT } as const;
    expect(parseSharedStatus(status)).toEqual(status);
    for (const vault of [undefined, "", "../x", VAULT.toUpperCase(), `${VAULT}0`]) {
      expect(parseSharedStatus({ state: "changed", vault }), String(vault)).toBeNull();
    }
    const view = viewOfStatus(status);
    expect(view).toEqual({ kind: "changed", vault: VAULT });
    expect(isOpen(view)).toBe(false);
    expect(sharedLine(view)).toEqual({ text: "sharedNotes.changed", action: "accept" });
    // The error names no vault: the status, asked again, does.
    expect(viewOfError("vault-unconfirmed")).toEqual({ kind: "team", reason: "changed" });
    // A pull can bring the confirmed ones back.
    expect(asksOnFocus(view, null)).toBe(true);
    // A sticky note asks nothing itself, it leads to the notes area.
    expect(stickyBody(view, false, false)).toEqual({
      kind: "line",
      line: { text: "sharedNotes.changed", action: "hub" },
      withText: false,
    });
    expect(stickyLetsGo(view, false)).toBe(true);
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
    "downgraded",
    "vault-unconfirmed",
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
    // A team's notes through Hangar (Hangar's ADR 0036).
    "hangar-not-running",
    "hangar-busy",
    "not-delivered",
    "hangar-outdated",
    "renewing",
    "stale",
    "unknown-folder",
    "vault-changed",
    "team-locked",
    "old-key",
    "hangar-refused",
  ];

  it("has its own sentence for every code, never the general one", () => {
    const keys = Object.keys(en);
    for (const code of CODES) {
      for (const step of ["save", "other"] as const) {
        const key = sharedErrorKey(code, step);
        expect(key, code).not.toBe("error.failed");
        expect(keys, code).toContain(key);
      }
    }
  });

  it("words the refusals of a team's saves as Hangar does", () => {
    expect(sharedErrorKey("renewing", "save")).toBe("sharedNotes.renewing");
    expect(sharedErrorKey("stale", "save")).toBe("sharedNotes.stale");
    expect(sharedErrorKey("hangar-not-running", "save")).toBe("sharedNotes.errorStartHangarSave");
    expect(sharedErrorKey("hangar-busy", "save")).toBe("sharedNotes.errorHangarBusy");
    expect(sharedErrorKey("not-delivered", "save")).toBe("sharedNotes.errorNotDelivered");
    expect(sharedErrorKey("old-key")).toBe("sharedNotes.restoreOldKey");
    expect(sharedErrorKey("hangar-refused")).toBe("sharedNotes.errorRefused");
    expect(sharedErrorKey("team-locked")).toBe("sharedNotes.teamChanged");
    expect(sharedErrorKey("team-vault")).toBe("sharedNotes.teamChanged");
  });

  it("promises a second save only for a save, never for a step that is not tried again", () => {
    expect(sharedErrorKey("hangar-busy")).toBe("sharedNotes.teamHangarBusy");
    expect(sharedErrorKey("not-delivered")).toBe("sharedNotes.errorNotConfirmed");
    // The others read the same either way.
    expect(sharedErrorKey("renewing")).toBe(sharedErrorKey("renewing", "save"));
    expect(sharedErrorKey("io")).toBe(sharedErrorKey("io", "save"));
  });

  it("says for a save that waits for Hangar that the text stays and is saved once it runs", () => {
    expect(sharedErrorKey("hangar-not-running", "save")).toBe("sharedNotes.errorStartHangarSave");
    // Any other step only asks to start Hangar, as the team area's line does.
    expect(sharedErrorKey("hangar-not-running")).toBe("sharedNotes.teamStartHangar");
  });

  it("says for a save that the lock or git held up that the text stays and is saved again", () => {
    expect(sharedErrorKey("busy", "save")).toBe("sharedNotes.errorBusySave");
    expect(sharedErrorKey("git", "save")).toBe("sharedNotes.errorGitSave");
    // Any other step is not tried again by itself, so it still asks to try again.
    expect(sharedErrorKey("busy")).toBe("sharedNotes.errorBusy");
    expect(sharedErrorKey("git")).toBe("sharedNotes.errorGit");
    expect(failedSave(NO_SAVE_FAILURES, "git").retry).toEqual({
      delayMs: 1000,
      onTeamChange: false,
    });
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

describe("saving a team note again", () => {
  it("tries again after 1, 2, 4, 8 and 16 s when Hangar was busy, then every 30 s", () => {
    for (const code of ["hangar-busy", "not-delivered", "busy", "git"]) {
      const waits = [0, 1, 2, 3, 4, 5, 6, 20].map((failed) => saveRetry(code, failed)?.delayMs);
      expect(waits, code).toEqual([1000, 2000, 4000, 8000, 16000, 30000, 30000, 30000]);
      expect(saveRetry(code, 0)?.onTeamChange, code).toBe(false);
    }
  });

  it("tries every 30 s and at once on Hangar's word while the save waits for the team", () => {
    for (const code of ["renewing", "stale", "hangar-not-running"]) {
      expect(saveRetry(code, 0), code).toEqual({ delayMs: SLOW_RETRY_MS, onTeamChange: true });
      expect(saveRetry(code, 9), code).toEqual({ delayMs: SLOW_RETRY_MS, onTeamChange: true });
    }
    expect(SLOW_RETRY_MS).toBe(30_000);
  });

  it("does not try again what waiting does not mend", () => {
    for (const code of ["io", "changed", "hangar-refused", "team-locked", "old-key", undefined]) {
      expect(saveRetry(code, 0), String(code)).toBeNull();
    }
    expect(saveRetry(new Error("hangar-busy"), 0)).toBeNull();
  });

  it("speaks once for a row of the same failure, again when the reason changes", () => {
    const first = failedSave(NO_SAVE_FAILURES, "hangar-busy");
    expect(first).toEqual({
      failures: { count: 1, key: "sharedNotes.errorHangarBusy" },
      report: true,
      key: "sharedNotes.errorHangarBusy",
      retry: { delayMs: 1000, onTeamChange: false },
    });
    const second = failedSave(first.failures, "hangar-busy");
    expect(second.report).toBe(false);
    expect(second.retry?.delayMs).toBe(2000);
    const third = failedSave(second.failures, "renewing");
    expect(third.report).toBe(true);
    expect(third.key).toBe("sharedNotes.renewing");
    expect(third.retry).toEqual({ delayMs: SLOW_RETRY_MS, onTeamChange: true });
    expect(failedSave(third.failures, "renewing").report).toBe(false);
  });
});

describe("a note with an old key", () => {
  const note: SharedNote = {
    id: ID,
    title: "Plan",
    text: "x",
    version: V1,
    createdAt: 1,
    updatedAt: 2,
    oldKey: true,
  };

  it("asks before it moves to this computer, and only then", () => {
    expect(asksBeforeMoveOut(editingOf(note))).toBe(true);
    expect(asksBeforeMoveOut(editingOf({ ...note, oldKey: false }))).toBe(false);
  });

  it("loses its mark once saved, also as a copy", () => {
    const editing = editingOf(note);
    expect(editing).toEqual({ id: ID, title: "Plan", version: V1, oldKey: true });
    expect(afterSave(editing, { outcome: "saved", version: V2 }).editing.oldKey).toBe(false);
    expect(
      afterSave(editing, { outcome: "savedAsCopy", id: COPY_ID, title: "Plan (x)", version: V3 })
        .editing.oldKey,
    ).toBe(false);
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
    const editing: SharedEditing = { id: ID, title: "Plan", version: V1, oldKey: false };
    expect(afterSave(editing, { outcome: "saved", version: V2 })).toEqual({
      editing: { id: ID, title: "Plan", version: V2, oldKey: false },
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
      editing: { id: COPY_ID, title: "Plan (other version)", version: V3, oldKey: false },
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

    function session(answers: SavedOutcome[], title = "Plan", oldKey = false) {
      const saves: { id: string; text: string; version: string }[] = [];
      const renames: { id: string; title: string; version: string }[] = [];
      const copied: string[] = [];
      const states: string[] = [];
      const started = createSharedSession({
        start: { id: ID, title, version: V1, oldKey },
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

    it("answers the text in the editor, saved or not, for Copy as Markdown", async () => {
      const opened = createSharedSession({
        start: { id: ID, title: "Plan", version: V1, oldKey: false },
        text: "Hallo",
        save: () => Promise.reject(new Error("io")),
        rename: () => Promise.resolve(V4),
        untitledBases: ["Note"],
        onEditing: () => undefined,
        onCopied: () => undefined,
        onState: () => undefined,
        delayMs: 100,
      });
      expect(opened.text()).toBe("Hallo");
      opened.change("Hallo Welt");
      expect(await opened.flush()).toBe(false);
      expect(opened.text()).toBe("Hallo Welt");
      opened.dispose();
    });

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
      expect(s.started.current()).toEqual({ id: ID, title: "Plan", version: V3, oldKey: false });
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
      expect(s.started.current()).toEqual({
        id: ID,
        title: "Release plan",
        version: V4,
        oldKey: false,
      });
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
      return { id: ID, title: "Plan", text, version, createdAt: 1, updatedAt: 3, oldKey: false };
    }

    it("reads the note again while nothing waits, and saves against the version read", async () => {
      const s = session([{ outcome: "saved", version: V4 }]);
      const read = vi.fn(() => Promise.resolve(fresh(V3)));
      expect(await s.started.refresh(read)).toEqual(fresh(V3));
      expect(read).toHaveBeenCalledWith(ID);
      expect(s.started.current()).toEqual({ id: ID, title: "Plan", version: V3, oldKey: false });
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

    it("keeps a refused save's text for the next try, which writes it", async () => {
      const s = session([]);
      s.started.change("my text");
      expect(await s.started.flush()).toBe(false);
      // The try a refusal plans is a flush: the same text, against the same version.
      expect(await s.started.flush()).toBe(false);
      expect(s.saves.map((save) => save.text)).toEqual(["my text", "my text"]);
      expect(s.saves.every((save) => save.version === V1)).toBe(true);
    });

    it("keeps the old key's mark until a save or a rename seals the note anew", async () => {
      const saved = session([{ outcome: "saved", version: V2 }], "Plan", true);
      expect(saved.started.current().oldKey).toBe(true);
      saved.started.change("checked");
      await saved.started.flush();
      expect(saved.started.current().oldKey).toBe(false);

      const renamed = session([], "Plan", true);
      await renamed.started.renameTo("Plan B");
      expect(renamed.started.current()).toEqual({
        id: ID,
        title: "Plan B",
        version: V4,
        oldKey: false,
      });

      const failed = session([], "Plan", true);
      failed.started.change("x");
      await failed.started.flush();
      expect(failed.started.current().oldKey).toBe(true);
    });

    it("takes the mark of the note as read again", async () => {
      const s = session([]);
      const read = () => Promise.resolve({ ...fresh(V3), oldKey: true });
      expect((await s.started.refresh(read))?.oldKey).toBe(true);
      expect(s.started.current().oldKey).toBe(true);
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
      { kind: "team", reason: "waiting" },
      { kind: "damaged" },
      { kind: "downgraded" },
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

describe("search and colors of shared notes", () => {
  const KEY = "0123456789abcdef0123456789abcdef";
  const OTHER = "fedcba9876543210fedcba9876543210";
  const folders = [
    { path: "/work/atlas", folderKey: KEY },
    { path: null, folderKey: "general" },
  ];

  it("finds the folder of a hit's scope key: This project first, else the folders list", () => {
    const status = { project: "/here", projectKey: OTHER };
    expect(folderOfKey(OTHER, status, folders)).toBe("/here");
    expect(folderOfKey(KEY, status, folders)).toBe("/work/atlas");
    expect(folderOfKey(KEY, null, folders)).toBe("/work/atlas");
    expect(folderOfKey("general", null, folders)).toBeNull();
    expect(folderOfKey(OTHER, { project: null, projectKey: OTHER }, folders)).toBeNull();
    expect(folderOfKey(OTHER, { project: "/here", projectKey: "bad" }, folders)).toBeNull();
  });

  it("turns the listed shared notes into hits for filters without a text (ADR 0025)", () => {
    const row = {
      id: "a",
      title: "Plan",
      createdAt: 1,
      updatedAt: 2,
      oldKey: false,
      color: "rose" as const,
      onDesktop: true,
    };
    expect(hitsOfRows([row], KEY, "atlas")).toEqual([
      {
        folderKey: KEY,
        id: "a",
        title: "Plan",
        project: "atlas",
        excerpt: "",
        updatedAt: 2,
        color: "rose",
        onDesktop: true,
      },
    ]);
  });

  it("lets the color filter act on shared notes, and a chosen category leaves none", () => {
    const rows = [
      { id: "a", color: "mint" as const },
      { id: "b", color: "rose" as const },
    ];
    expect(filterShared(rows, new Set(), new Set())).toEqual(rows);
    expect(filterShared(rows, new Set(["rose" as const]), new Set())).toEqual([rows[1]]);
    expect(filterShared(rows, new Set(), new Set(["c1"]))).toEqual([]);
  });

  it("changes the color of the one note only", () => {
    const rows = [
      { id: "a", color: "mint" as const },
      { id: "b", color: "rose" as const },
    ];
    expect(withSharedColor(rows, "b", "sky")).toEqual([rows[0], { id: "b", color: "sky" }]);
    expect(rows[1]?.color).toBe("rose");
  });
});
