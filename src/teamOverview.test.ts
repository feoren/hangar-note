import { describe, expect, it, vi } from "vitest";

import type { SharedNoteRow, TeamOverview } from "./sharedNotes";
import {
  askTeamFolder,
  runLimited,
  teamCandidates,
  teamStateOf,
  type TeamAsk,
  type TeamCandidate,
  type TeamFolderShown,
} from "./teamOverview";

const ROW: SharedNoteRow = {
  id: "5e6f7a8b-0000-4000-8000-000000000001",
  title: "Plan",
  createdAt: 1,
  updatedAt: 2,
  oldKey: true,
  color: "sky",
  onDesktop: false,
};

/** A folder that answers `overview`; `{ rejects }` rejects with the backend's error code instead. */
function asking(overview: TeamOverview | { rejects: unknown }): TeamAsk {
  const ask = vi.fn<TeamAsk["overview"]>();
  if ("rejects" in overview) ask.mockRejectedValue(overview.rejects);
  else ask.mockResolvedValue(overview);
  return { overview: ask };
}

describe("the team level's folders", () => {
  it("asks each project with a scope key once, in the sidebar's order", () => {
    const keys: Record<string, string> = { "C:\\a": "ka", "C:\\b": "kb", "C:\\c": "ka" };
    expect(
      teamCandidates(
        [
          { path: "C:\\b", label: "b" },
          { path: "C:\\none", label: "none" },
          { path: "C:\\a", label: "a" },
          { path: "C:\\c", label: "c" },
        ],
        (path) => keys[path] ?? null,
      ),
    ).toEqual([
      { folderKey: "kb", label: "b" },
      { folderKey: "ka", label: "a" },
    ]);
  });
});

describe("one folder on the team level", () => {
  it("lists a team's open notes", async () => {
    const ask = asking({ state: "teamUnlocked", save: "renewing", unreadable: 0, notes: [ROW] });
    expect(await askTeamFolder("k", ask)).toEqual({ kind: "notes", rows: [ROW], unreadable: 0 });
  });

  it("keeps the count of a team's files that do not open here, as the group says it", async () => {
    const ask = asking({ state: "teamUnlocked", save: "ok", unreadable: 2, notes: [] });
    expect(await askTeamFolder("k", ask)).toEqual({ kind: "notes", rows: [], unreadable: 2 });
  });

  it("shows the Shared group's line for a team's notes that do not open here", async () => {
    expect(await askTeamFolder("k", asking({ state: "team", reason: "hangarNotRunning" }))).toEqual(
      { kind: "line", text: "sharedNotes.teamStartHangar" },
    );
    expect(await askTeamFolder("k", asking({ state: "team", reason: "notLinked" }))).toEqual({
      kind: "line",
      text: "sharedNotes.teamNotLinked",
    });
    // A refusal with a team's code reads as the group reads it.
    expect(await askTeamFolder("k", asking({ rejects: "hangar-busy" }))).toEqual({
      kind: "line",
      text: "sharedNotes.teamHangarBusy",
    });
  });

  it("leaves out every folder whose notes are no team's", async () => {
    const answers: (TeamOverview | { rejects: unknown })[] = [
      { state: "notTeam" },
      { rejects: "not-repository" },
      { rejects: "unsafe-folder" },
      { rejects: "git" },
      { rejects: "io" },
    ];
    for (const answer of answers) {
      expect(await askTeamFolder("k", asking(answer)), JSON.stringify(answer)).toBeNull();
    }
  });

  it("shows the line of a team folder whose notes could not be read", async () => {
    expect(await askTeamFolder("k", asking({ state: "teamFailed", error: "io" }))).toEqual({
      kind: "line",
      text: "storage.io",
    });
    expect(
      await askTeamFolder("k", asking({ state: "teamFailed", error: "not-repository" })),
    ).toBeNull();
  });
});

describe("asking with a limit", () => {
  it("never runs more than the limit at once and keeps the order", async () => {
    let running = 0;
    let most = 0;
    const result = await runLimited([1, 2, 3, 4, 5, 6, 7], 3, async (item) => {
      running += 1;
      most = Math.max(most, running);
      // The later items end first, so an order by finishing would show.
      await new Promise((resolve) => setTimeout(resolve, 8 - item));
      running -= 1;
      return item * 10;
    });
    expect(result).toEqual([10, 20, 30, 40, 50, 60, 70]);
    expect(most).toBe(3);
  });

  it("asks nothing for no items and runs one at a time below a limit of one", async () => {
    expect(await runLimited([], 3, () => Promise.reject(new Error("never")))).toEqual([]);
    const order: number[] = [];
    await runLimited([1, 2], 0, (item) => {
      order.push(item);
      return Promise.resolve(item);
    });
    expect(order).toEqual([1, 2]);
  });

  it("rejects once every task has ended when one fails", async () => {
    const ended: number[] = [];
    await expect(
      runLimited([1, 2, 3], 2, async (item) => {
        if (item === 1) throw new Error("one");
        await Promise.resolve();
        ended.push(item);
        return item;
      }),
    ).rejects.toThrow("one");
    expect(ended).toContain(2);
  });
});

describe("what the team level shows", () => {
  const a: TeamCandidate = { folderKey: "ka", label: "atlas" };
  const b: TeamCandidate = { folderKey: "kb", label: "beta" };
  const notes: TeamFolderShown = { kind: "notes", rows: [ROW], unreadable: 0 };
  const line: TeamFolderShown = { kind: "line", text: "sharedNotes.teamStartHangar" };

  it("waits for the first answers before it says that nothing is there", () => {
    expect(teamStateOf([a, b], new Map())).toEqual({ kind: "loading" });
    expect(teamStateOf([a, b], new Map([["ka", null]]))).toEqual({ kind: "loading" });
    expect(
      teamStateOf(
        [a, b],
        new Map([
          ["ka", null],
          ["kb", null],
        ]),
      ),
    ).toEqual({ kind: "empty" });
    expect(teamStateOf([], new Map())).toEqual({ kind: "empty" });
  });

  it("shows the team folders in the sidebar's order with their names now", () => {
    const answers = new Map<string, TeamFolderShown | null>([
      ["kb", line],
      ["ka", notes],
      ["gone", notes],
    ]);
    expect(teamStateOf([a, b], answers)).toEqual({
      kind: "folders",
      folders: [
        { ...a, shown: notes },
        { ...b, shown: line },
      ],
    });
    // A folder renamed in the sidebar keeps its answer under its new name.
    expect(teamStateOf([{ ...a, label: "atlas-web" }], answers)).toEqual({
      kind: "folders",
      folders: [{ folderKey: "ka", label: "atlas-web", shown: notes }],
    });
  });

  it("shows a team folder that answered while others still wait", () => {
    expect(teamStateOf([a, b], new Map([["kb", line]]))).toEqual({
      kind: "folders",
      folders: [{ ...b, shown: line }],
    });
  });
});
