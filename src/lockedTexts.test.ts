// Every code and every state of the locked notes has its sentence, in every language (ADR 0053).
import { describe, expect, it } from "vitest";

import { DICTIONARIES } from "./allDictionaries";
import { LANGUAGES } from "./i18n";
import { closed, FORMER, HOME, news, opened, vault } from "./lockedFake.testing";
import type { LockedNews, LockedStatus, Move, MoveOutcome, Moves, Remains } from "./lockedNotes";
import {
  closedText,
  codeText,
  KNOWN_CODES,
  listLines,
  lockedNotices,
  needsLook,
  type Line,
} from "./lockedTexts";

/** Every code the backend's contract names. */
const CODES = [
  "late",
  "locked",
  "busy",
  "session-not-watched",
  "wrong-code",
  "code-typo",
  "groups-differ",
  "waits-for-other-vault",
  "no-set-up",
  "other-key",
  "access-changed",
  "unconfirmed",
  "no-device-slot",
  "device-slot-outdated",
  "device-not-set-up",
  "device-key-gone",
  "device-failed",
  "device-not-verified",
  "device-hardware-unconfirmed",
  "data-folder-synced",
  "no-vault",
  "exists",
  "damaged",
  "unreadable",
  "newer-format",
  "read-only",
  "changed",
  "open-elsewhere",
  "not-saved-yet",
  "not-saved",
  "has-images",
  "versions-off",
  "invalid-title",
];

const everywhere = (key: string) => {
  for (const language of LANGUAGES) {
    const words: Readonly<Record<string, string | undefined>> = DICTIONARIES[language];
    expect(words[key], `${key} in ${language}`).toBeTruthy();
  }
};
const said = (line: Line) => {
  if ("key" in line) everywhere(line.key);
  else for (const form of ["one", "other"]) everywhere(`${line.plural}.${form}`);
};

const move = (outcome: MoveOutcome, patch: Partial<Move> = {}): Move => ({
  journal: "journal",
  way: "lock",
  scope: "general",
  note: "plain",
  locked: "locked",
  vault: HOME,
  outcome,
  ...patch,
});
const moves = (patch: Partial<Moves>): LockedNews => news({ moves: { ...news().moves, ...patch } });

const notices = (
  status: LockedStatus,
  outcome: Move | null = null,
  remains: Remains | null = null,
) => lockedNotices({ status, open: status.session !== null, outcome, remains });
const keys = (all: ReturnType<typeof notices>) =>
  all.flatMap((notice) => notice.lines.map((line) => ("key" in line ? line.key : line.plural)));
const actions = (all: ReturnType<typeof notices>) =>
  all.flatMap((notice) => notice.actions.map((action) => action.is));

describe("the codes", () => {
  it("each have a sentence in every language", () => {
    for (const code of CODES) {
      expect(KNOWN_CODES, code).toContain(code);
      const key = codeText(code);
      expect(key, code).not.toBeNull();
      everywhere(key ?? "");
    }
  });

  it("stay silent after a no, and have one general sentence for the rest", () => {
    expect(codeText("device-cancelled")).toBeNull();
    expect(codeText("no-view")).toBeNull();
    expect(codeText("constructor")).toBe("error.failed");
    expect(codeText("too-many")).toBe("error.failed");
  });

  it("ask for the drive when a folder is gone, and never say that nothing is set up", () => {
    expect(codeText("no-vault")).toBe("locked.folderMissing");
  });

  it("speak of writing in a former place and of the code in an unknown one", () => {
    expect(codeText("unconfirmed", true)).toBe("locked.errFormer");
    expect(codeText("unconfirmed")).toBe("locked.errUnconfirmed");
    everywhere("locked.errFormer");
  });
});

describe("a place that does not open", () => {
  it("may only be away", () => {
    expect(closedText(closed({ home: { is: "trouble", code: "no-vault" }, vaults: [] }))).toBe(
      "locked.folderMissing",
    );
    expect(closedText(closed({ vaults: [vault({ state: "missing" })] }))).toBe(
      "locked.folderMissing",
    );
  });

  it("is damaged or too new", () => {
    expect(closedText(closed({ vaults: [vault({ state: "damaged" })] }))).toBe("locked.errDamaged");
    expect(closedText(closed({ vaults: [vault({ state: "newer-format" })] }))).toBe(
      "locked.errNewer",
    );
  });
});

describe("the notices", () => {
  it("are none while nothing needs a look", () => {
    expect(notices(closed())).toEqual([]);
    expect(notices(opened())).toEqual([]);
  });

  it("call only a plain success done", () => {
    const left = { links: 0, images: 0, unclearTrash: 0, setAside: 0, versions: 0 };
    const done = (outcome: MoveOutcome, patch: Partial<Move> = {}) =>
      notices(opened(), move(outcome, patch)).map((notice) => notice.done);
    expect(done({ is: "done", left })).toEqual([true]);
    expect(done({ is: "done", left }, { way: "unlock" })).toEqual([true]);
    expect(done({ is: "done", left: { ...left, versions: 1 } })).toEqual([undefined]);
    expect(done({ is: "both-kept" })).toEqual([undefined]);
  });

  it("keep a warning that comes together with a plain success", () => {
    const left = { links: 0, images: 0, unclearTrash: 0, setAside: 0, versions: 0 };
    const locked = move({ is: "done", left }, { journal: "a" });
    const looks = (more: Move[], rest: Partial<LockedNews> = {}, open: Move[] = []) =>
      needsLook(
        notices(
          opened({
            news: news({ moves: { ...news().moves, ended: [locked, ...more], open }, ...rest }),
          }),
        ),
      );
    expect(looks([move({ is: "done", left }, { journal: "b", way: "unlock" })])).toBe(false);
    expect(looks([move({ is: "done", left: { ...left, images: 1 } }, { journal: "b" })])).toBe(
      true,
    );
    expect(looks([move({ is: "both-kept" }, { journal: "b" })])).toBe(true);
    expect(looks([], { textsLost: 1 })).toBe(true);
    const stopped = move({ is: "stopped", code: "unreadable" }, { journal: "b" });
    expect(looks([], {}, [stopped])).toBe(true);
  });

  it("say every state of a move, with a way on", () => {
    const left = { links: 1, images: 1, unclearTrash: 1, setAside: 1, versions: 1 };
    const ended: MoveOutcome[] = [{ is: "done", left }, { is: "both-kept" }];
    const open: MoveOutcome[] = [
      { is: "not-finished" },
      { is: "waiting" },
      { is: "stopped", code: "unreadable" },
    ];
    const outcomes = [...ended, ...open];
    for (const outcome of outcomes) {
      const all = ended.includes(outcome)
        ? notices(opened(), move(outcome))
        : notices(opened({ news: moves({ open: [move(outcome)] }) }));
      expect(all.length, outcome.is).toBeGreaterThan(0);
      // One that waits for these very notes goes on by itself once they are open.
      if (outcome.is !== "waiting") expect(actions(all).length, outcome.is).toBeGreaterThan(0);
      for (const notice of all) notice.lines.forEach(said);
    }
  });

  it("offer to give up a move that waits for a former place's code", () => {
    for (const outcome of [{ is: "waiting" }, { is: "stopped", code: "unconfirmed" }] as const) {
      const waiting = opened({ news: moves({ open: [move(outcome, { vault: FORMER })] }) });
      const all = notices(waiting);
      expect(keys(all)).toEqual(["locked.moveWaitingFormer", "locked.plainStays"]);
      expect(actions(all)).toEqual(["giveUp"]);
      for (const notice of all) notice.lines.forEach(said);
    }
    const back = move({ is: "waiting" }, { vault: FORMER, way: "unlock" });
    expect(keys(notices(opened({ news: moves({ open: [back] }) })))).toEqual([
      "locked.moveWaitingFormer",
      "locked.gaveUpFormer",
    ]);
  });

  it("say everything that is told once", () => {
    const all = notices(
      opened({
        news: news({
          charactersMissing: true,
          textsLost: 2,
          waitingForDisk: true,
          recovered: 1,
          vaultFileChanged: true,
          rescuedWaiting: true,
          moves: {
            open: [],
            ended: [],
            damaged: 1,
            stranded: [{ scope: "general", files: 2 }],
            reappeared: [{ scope: "general", id: "plain" }],
            error: "unreadable",
          },
        }),
      }),
      null,
      { versions: 1, trash: 2, temps: 3 },
    );
    const told = keys(all);
    for (const key of [
      "locked.charactersMissing",
      "locked.textsLost",
      "locked.waitingForDisk",
      "locked.recovered",
      "locked.accessFile",
      "locked.rescuedWaiting",
      "locked.records",
      "locked.stranded",
      "locked.reappeared",
      "locked.movesUnread",
      "locked.remains",
    ]) {
      expect(told, key).toContain(key);
    }
    for (const notice of all) notice.lines.forEach(said);
    // Records go only once every text without one was brought back.
    expect(actions(all)).toContain("bringBack");
    expect(actions(all)).not.toContain("discardRecords");
    expect(actions(notices(opened({ news: moves({ damaged: 1 }) })))).toContain("discardRecords");
  });
});

it("counts what the list leaves out", () => {
  const lines = listLines({ rows: [], damaged: 1, newer: 2, foreign: 3, misplaced: ["x"] });
  expect(lines).toHaveLength(4);
  lines.forEach(said);
  expect(listLines({ rows: [], damaged: 0, newer: 0, foreign: 0, misplaced: [] })).toEqual([]);
});
