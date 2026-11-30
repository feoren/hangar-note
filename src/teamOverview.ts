// The "Team" level (ADR 0022, "Team level"): an overview of the team notes of every project folder
// in the sidebar. Pure logic without React: which folders are asked, how one folder's answers
// become what the level shows, how few questions run at once and what the level shows as a whole.
// useTeamLevel.ts asks the backend; TeamLevel.tsx renders.
//
// Every folder is asked with `shared_team_overview`, which only reads: the status of the "Shared"
// group (`shared_status`) resolves Git conflicts, re-encrypts notes, watches the folder and brings
// its sticky notes back, none of which an overview of every project may do. Its answers carry the
// group's reasons, rows and error codes, and are read into the group's lines here, so the level
// and the group never disagree: a folder whose notes belong to a team (open through Hangar, or a
// team's that do not open here) shows, every other folder (no repository, no shared notes, a solo
// vault) does not.

import type { MessageKey } from "./i18n";
import {
  followsTeam,
  sharedLine,
  viewOfError,
  type SharedNoteRow,
  type SharedView,
  type TeamOverview,
} from "./sharedNotes";

/** Questions to the backend at most at once: each is git and, for a team, a call to Hangar. */
export const TEAM_PARALLEL = 3;

/** A project folder of the sidebar the level asks about. */
export interface TeamCandidate {
  folderKey: string;
  /** The folder's name as the sidebar shows it. */
  label: string;
}

/**
 * What one team folder shows: its team notes as rows (an empty list says "No shared notes yet")
 * and, as the "Shared" group says it, how many of its files cannot be opened here; or the one
 * calm line of the group when they do not open here.
 */
export type TeamFolderShown =
  { kind: "notes"; rows: SharedNoteRow[]; unreadable: number } | { kind: "line"; text: MessageKey };

export interface TeamFolder extends TeamCandidate {
  shown: TeamFolderShown;
}

/**
 * What the level shows: nothing while the first answers are out (no empty state that flickers
 * away), the calm empty state once no folder has team notes, else the team folders.
 */
export type TeamState =
  { kind: "loading" } | { kind: "empty" } | { kind: "folders"; folders: TeamFolder[] };

/** The answers per folder key: what it shows, or `null` for a folder without team notes. */
export type TeamAnswers = ReadonlyMap<string, TeamFolderShown | null>;

/**
 * The folders to ask, in the sidebar's order: each project with a scope key the backend knows,
 * once. A project without one (no private notes yet and not "This project") has no shared
 * notes the backend could name.
 */
export function teamCandidates(
  projects: readonly { path: string; label: string }[],
  keyOf: (path: string) => string | null,
): TeamCandidate[] {
  const seen = new Set<string>();
  const candidates: TeamCandidate[] = [];
  for (const project of projects) {
    const folderKey = keyOf(project.path);
    if (folderKey === null || seen.has(folderKey)) continue;
    seen.add(folderKey);
    candidates.push({ folderKey, label: project.label });
  }
  return candidates;
}

/** The command a folder is asked with (sharedApi.ts in the app, fakes in the tests). */
export interface TeamAsk {
  overview: (folderKey: string) => Promise<TeamOverview>;
}

/** The "Shared" group's line for `view` on the level, `null` when the group shows none. */
function lineOf(view: SharedView): TeamFolderShown | null {
  const line = sharedLine(view);
  return line === null ? null : { kind: "line", text: line.text };
}

/**
 * What the folder `folderKey` shows on the level, `null` when its notes are no team's. A team's
 * notes that are open are listed; a team's whose files could not be read shows the line its error
 * gives, as the "Shared" group does for a list that fails. Never rejects.
 */
export async function askTeamFolder(
  folderKey: string,
  ask: TeamAsk,
): Promise<TeamFolderShown | null> {
  let answer: TeamOverview;
  try {
    answer = await ask.overview(folderKey);
  } catch (error) {
    // Refused before the vault was known (no repository, an unsafe folder, git failing): no
    // team's notes to show, unless the code is a team's.
    const view = viewOfError(error);
    return followsTeam(view) ? lineOf(view) : null;
  }
  switch (answer.state) {
    case "notTeam":
      return null;
    case "team":
      return lineOf({ kind: "team", reason: answer.reason });
    case "teamUnlocked":
      return { kind: "notes", rows: answer.notes, unreadable: answer.unreadable };
    case "teamFailed":
      return lineOf(viewOfError(answer.error));
  }
}

/**
 * `task` for every item, at most `limit` at once, the results in the order of `items`. A task
 * that rejects rejects the whole run once the others have ended.
 */
export async function runLimited<T, R>(
  items: readonly T[],
  limit: number,
  task: (item: T) => Promise<R>,
): Promise<R[]> {
  const results = new Array<R>(items.length);
  // One iterator shared by every worker: each takes the next item once it is free.
  const queue = items.entries();
  const worker = async () => {
    for (const [index, item] of queue) results[index] = await task(item);
  };
  const workers = Array.from({ length: Math.min(Math.max(1, limit), items.length) }, worker);
  const settled = await Promise.allSettled(workers);
  const failed = settled.find((each) => each.status === "rejected");
  if (failed !== undefined) throw failed.reason;
  return results;
}

/**
 * The level from the answers so far, in the sidebar's order and with each folder's current name.
 * Team folders show as soon as one answered; "empty" only once every folder has answered.
 */
export function teamStateOf(candidates: readonly TeamCandidate[], answers: TeamAnswers): TeamState {
  const folders: TeamFolder[] = [];
  for (const candidate of candidates) {
    const shown = answers.get(candidate.folderKey);
    if (shown != null) folders.push({ ...candidate, shown });
  }
  if (folders.length > 0) return { kind: "folders", folders };
  return candidates.every((candidate) => answers.has(candidate.folderKey))
    ? { kind: "empty" }
    : { kind: "loading" };
}
