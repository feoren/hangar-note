// Shared project notes (ADR 0021), in solo mode and as a team's through Hangar (Hangar's ADR 0036):
// the backend's answers checked field by field, the state of a project's "Shared" group as one
// explicit union, the sentence for each error code, when a refused save of a team note is tried
// again, and the editing of a shared note against the version it was opened with. Pure logic
// without React; the wording and the flows follow Hangar's src/sharedNotes.ts (MIT, same owner).
//
// The recovery code never passes through here except to be split into its groups for showing; it
// is never stored, logged or kept longer than the setup dialog that shows it.

import { STORAGE_ERROR_TEXTS, storageError } from "./api";
import { isNoteColor, type NoteColor } from "./colors";
import type { MessageKey } from "./i18n";
import { isUntitled, nextAutoTitle, sameFolder } from "./notes";
import { createSaver, type SaveState } from "./saver";
import type { NoteVersions, VersionKind, VersionRow, VersionText } from "./versions";

/**
 * Why a vault is locked: no key on this computer, `vault.json` cannot be read, or a vault this
 * computer knew as a team's now says solo (rewritten in the repository; no action).
 */
export type LockReason = "needsCode" | "damaged" | "downgraded";

export interface ResolvedConflict {
  title: string;
  /** The title of the copy of the other version; `null` when none was needed. */
  copy: string | null;
}

export interface UnlockedStatus {
  state: "unlocked";
  uncommitted: number;
  ignored: boolean;
  unreadable: number;
  resolved: ResolvedConflict[];
}

/**
 * Why a team's shared notes do not open here: Hangar is not running or too old, does not know the
 * folder, the person is not in the team, the folder is not linked to it, this computer waits to be
 * connected, the team server is too old, Hangar did not answer in time, or the vault changed
 * between two questions.
 */
export type TeamReason =
  | "hangarNotRunning"
  | "hangarOutdated"
  | "unknownFolder"
  | "notMember"
  | "notLinked"
  | "waiting"
  | "oldServer"
  | "hangarBusy"
  | "changed";

const TEAM_REASONS: readonly TeamReason[] = [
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

/** Whether a save of a team note goes through: yes, paused while the key is renewed, or waiting. */
export type TeamSave = "ok" | "renewing" | "stale";

/** A team's shared notes, open through Hangar: listed and written as a solo vault's. */
export interface TeamUnlockedStatus extends Omit<UnlockedStatus, "state"> {
  state: "teamUnlocked";
  save: TeamSave;
}

/** Shared notes that can be listed, opened and written: a solo vault's or a team's. */
export type OpenStatus = UnlockedStatus | TeamUnlockedStatus;

/** `shared_status`, `shared_enable` and the status in `shared_unlock`. */
export type SharedStatus =
  | { state: "unavailable" }
  | { state: "off" }
  | { state: "locked"; reason: LockReason }
  | { state: "newerFormat" }
  /** Another vault than the one confirmed for this repository here; `vault` is its id. */
  | { state: "changed"; vault: string }
  | { state: "team"; reason: TeamReason }
  | OpenStatus;

/** What typing a recovery code did; a code that does not open is an answer, never an error. */
export type UnlockOutcome =
  | { outcome: "unlocked"; status: SharedStatus }
  | { outcome: "wrongCode" }
  | { outcome: "typo" }
  | { outcome: "teamCode" };

/** What "Save as file" did. */
export type SaveCodeOutcome =
  { outcome: "saved"; path: string } | { outcome: "cancelled" } | { outcome: "insideRepository" };

export interface SharedNoteRow {
  id: string;
  title: string;
  createdAt: number;
  updatedAt: number;
  /**
   * A team note sealed with a key older than the newest: its origin is uncertain until someone
   * saves it again. Always `false` in solo mode.
   */
  oldKey: boolean;
  /** The person's own color, kept in Hangar Note's meta.json, never in the repository. */
  color: NoteColor;
  /**
   * The note sits on the desktop as a sticky note, which is then its editor: a click brings that
   * one to the front instead of opening the page.
   */
  onDesktop: boolean;
}

export interface SharedNote extends Omit<SharedNoteRow, "color" | "onDesktop"> {
  text: string;
  /** The SHA-256 of the sealed file the text was read from; every write sends it back. */
  version: string;
}

/** A save: written, or kept as a new note because the file changed elsewhere meanwhile. */
export type SavedOutcome =
  | { outcome: "saved"; version: string }
  | { outcome: "savedAsCopy"; id: string; title: string; version: string };

export interface SharedTrashRow {
  id: string;
  title: string;
  deletedAt: number;
  /** The color the note had; a restored note keeps it. */
  color: NoteColor;
}

/**
 * A shared note the search found (`shared_search`): in a project whose shared notes are open in
 * this run. A team's notes are found by their title only, so their excerpt is empty.
 */
export interface SharedHit {
  folderKey: string;
  id: string;
  title: string;
  /** The last part of the project's folder, never a path. */
  project: string;
  excerpt: string;
  updatedAt: number;
  color: NoteColor;
  /** The note lies on the desktop as a shared sticky note (ADR 0025, the filter `open:`). */
  onDesktop: boolean;
}

/** A move between the private and the shared notes; `sourceKept`: the source changed meanwhile. */
export interface Moved {
  id: string;
  sourceKept: boolean;
}

// ---- Parsing ----------------------------------------------------------------------------------

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function count(value: unknown): number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : 0;
}

function isTeamReason(value: unknown): value is TeamReason {
  return TEAM_REASONS.some((reason) => reason === value);
}

function isTeamSave(value: unknown): value is TeamSave {
  return value === "ok" || value === "renewing" || value === "stale";
}

/** The counts and resolved conflicts of an open status, cleaned of what cannot be trusted. */
function openParts(value: Record<string, unknown>): Omit<UnlockedStatus, "state"> {
  const resolved: ResolvedConflict[] = [];
  for (const item of Array.isArray(value.resolved) ? value.resolved : []) {
    if (!isRecord(item) || typeof item.title !== "string") continue;
    resolved.push({
      title: item.title,
      copy: typeof item.copy === "string" ? item.copy : null,
    });
  }
  return {
    uncommitted: count(value.uncommitted),
    ignored: value.ignored === true,
    unreadable: count(value.unreadable),
    resolved,
  };
}

function time(value: unknown): number | null {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : null;
}

/** A note id as the backend makes them: a UUID in lower case, nothing that could name a path. */
const NOTE_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
/** A version: the SHA-256 of the sealed file as 64 lower case hex digits. */
const VERSION = /^[0-9a-f]{64}$/;

export function isNoteId(value: unknown): value is string {
  return typeof value === "string" && NOTE_ID.test(value);
}

/** A version as the backend answers it, `null` for anything else. */
export function parseVersion(value: unknown): string | null {
  return typeof value === "string" && VERSION.test(value) ? value : null;
}

// ---- Earlier versions (ADR 0023) ---------------------------------------------------------------

const VERSION_KINDS: readonly VersionKind[] = ["edit", "cut", "restore", "outside"];
/** A version's name as the backend makes it (`VersionId` in history.rs): `<millis>-<letter>`. */
const VERSION_ID = /^\d{1,20}-[ecro]$/u;

function versionRow(value: unknown): VersionRow | null {
  if (!isRecord(value) || typeof value.id !== "string" || !VERSION_ID.test(value.id)) return null;
  const at = time(value.at);
  const bytes = time(value.bytes);
  const kind = VERSION_KINDS.find((each) => each === value.kind);
  const preview =
    value.preview === null ? null : typeof value.preview === "string" ? value.preview : undefined;
  if (at === null || bytes === null || kind === undefined || preview === undefined) return null;
  if (typeof value.same !== "boolean") return null;
  return { id: value.id, at, kind, bytes, preview, same: value.same };
}

/** The rows of a list of versions, `null` when it is none; a row that is not one is left out. */
export function parseVersionRows(value: unknown): VersionRow[] | null {
  if (!Array.isArray(value)) return null;
  return value.map(versionRow).filter((row) => row !== null);
}

/** A shared note's earlier versions with its text now; `null` when the answer is not one. */
export function parseSharedVersions(value: unknown): NoteVersions | null {
  if (!isRecord(value) || typeof value.title !== "string" || typeof value.text !== "string") {
    return null;
  }
  const version = parseVersion(value.version);
  if (version === null || typeof value.onDesktop !== "boolean") return null;
  const versions = parseVersionRows(value.versions);
  if (typeof value.enabled !== "boolean" || versions === null) return null;
  return {
    title: value.title,
    text: value.text,
    version,
    onDesktop: value.onDesktop,
    enabled: value.enabled,
    versions,
  };
}

/** One version's text as the backend opened it; `null` when the answer is not one. */
export function parseVersionText(value: unknown): VersionText | null {
  if (!isRecord(value) || typeof value.text !== "string" || typeof value.oldKey !== "boolean") {
    return null;
  }
  return { text: value.text, oldKey: value.oldKey };
}

const isVaultId = (value: unknown): value is string =>
  typeof value === "string" && /^[0-9a-f]{32}$/.test(value);

/** The backend's state of a folder's shared notes, or `null` when it is not one. */
export function parseSharedStatus(value: unknown): SharedStatus | null {
  if (!isRecord(value)) return null;
  switch (value.state) {
    case "unavailable":
    case "off":
    case "newerFormat":
      return { state: value.state };
    case "team":
      // A team's notes without a known reason say nothing the window could show.
      return isTeamReason(value.reason) ? { state: "team", reason: value.reason } : null;
    case "locked":
      return value.reason === "needsCode" ||
        value.reason === "damaged" ||
        value.reason === "downgraded"
        ? { state: "locked", reason: value.reason }
        : null;
    case "changed":
      return isVaultId(value.vault) ? { state: "changed", vault: value.vault } : null;
    case "unlocked":
      return { state: "unlocked", ...openParts(value) };
    case "teamUnlocked":
      return isTeamSave(value.save)
        ? { state: "teamUnlocked", save: value.save, ...openParts(value) }
        : null;
    default:
      return null;
  }
}

export function parseUnlock(value: unknown): UnlockOutcome | null {
  if (!isRecord(value)) return null;
  const outcome = value.outcome;
  if (outcome === "wrongCode" || outcome === "typo" || outcome === "teamCode") return { outcome };
  if (outcome !== "unlocked") return null;
  const status = parseSharedStatus(value.status);
  return status === null ? null : { outcome, status };
}

export function parseSaveCode(value: unknown): SaveCodeOutcome | null {
  if (!isRecord(value)) return null;
  const outcome = value.outcome;
  if (outcome === "cancelled" || outcome === "insideRepository") return { outcome };
  return outcome === "saved" && typeof value.path === "string" && value.path !== ""
    ? { outcome, path: value.path }
    : null;
}

function parseRow(value: unknown): SharedNoteRow | null {
  if (!isRecord(value) || !isNoteId(value.id) || typeof value.title !== "string") return null;
  const createdAt = time(value.createdAt);
  const updatedAt = time(value.updatedAt);
  if (createdAt === null || updatedAt === null) return null;
  // An older backend sends no `oldKey`, `color` or `onDesktop`: nothing is marked, the default
  // color, not on the desktop.
  return {
    id: value.id,
    title: value.title,
    createdAt,
    updatedAt,
    oldKey: value.oldKey === true,
    color: colorOf(value.color),
    onDesktop: value.onDesktop === true,
  };
}

function colorOf(value: unknown): NoteColor {
  return isNoteColor(value) ? value : "lemon";
}

/** The rows of `shared_list` that are well formed, in the backend's order. */
export function parseSharedRows(value: unknown): SharedNoteRow[] {
  const rows: SharedNoteRow[] = [];
  for (const item of Array.isArray(value) ? value : []) {
    const row = parseRow(item);
    if (row !== null) rows.push(row);
  }
  return rows;
}

/**
 * `shared_team_overview` (ADR 0022, "Team level"): one project folder as the "Team" level sees it,
 * read by the backend without writing anything. `notTeam`: its notes are no team's (no repository,
 * no shared notes, a solo vault, a damaged or newer `vault.json`); `team`: a team's that do not open
 * here, by the same reasons as the status; `teamUnlocked`: open through Hangar, with the rows of the
 * "Shared" group; `teamFailed`: a team's whose files could not be read, with the error code a list
 * that fails gives.
 */
export type TeamOverview =
  | { state: "notTeam" }
  | { state: "team"; reason: TeamReason }
  | { state: "teamUnlocked"; save: TeamSave; unreadable: number; notes: SharedNoteRow[] }
  | { state: "teamFailed"; error: string };

/** An error code as the backend sends them: lower case words joined by "-", never a text. */
const ERROR_CODE = /^[a-z0-9]+(-[a-z0-9]+)*$/;

/** The backend's overview of one folder for the "Team" level, or `null` when it is not one. */
export function parseTeamOverview(value: unknown): TeamOverview | null {
  if (!isRecord(value)) return null;
  switch (value.state) {
    case "notTeam":
      return { state: "notTeam" };
    case "team":
      return isTeamReason(value.reason) ? { state: "team", reason: value.reason } : null;
    case "teamUnlocked":
      return isTeamSave(value.save) && Array.isArray(value.notes)
        ? {
            state: "teamUnlocked",
            save: value.save,
            unreadable: count(value.unreadable),
            notes: parseSharedRows(value.notes),
          }
        : null;
    case "teamFailed":
      return typeof value.error === "string" &&
        value.error.length <= 64 &&
        ERROR_CODE.test(value.error)
        ? { state: "teamFailed", error: value.error }
        : null;
    default:
      return null;
  }
}

export function parseSharedNote(value: unknown): SharedNote | null {
  const row = parseRow(value);
  if (row === null || !isRecord(value) || typeof value.text !== "string") return null;
  const version = parseVersion(value.version);
  if (version === null) return null;
  const { id, title, createdAt, updatedAt, oldKey } = row;
  return { id, title, createdAt, updatedAt, oldKey, text: value.text, version };
}

export function parseSaved(value: unknown): SavedOutcome | null {
  if (!isRecord(value)) return null;
  const version = parseVersion(value.version);
  if (version === null) return null;
  if (value.outcome === "saved") return { outcome: "saved", version };
  if (value.outcome !== "savedAsCopy" || !isNoteId(value.id) || typeof value.title !== "string") {
    return null;
  }
  return { outcome: "savedAsCopy", id: value.id, title: value.title, version };
}

export function parseSharedTrash(value: unknown): SharedTrashRow[] {
  const rows: SharedTrashRow[] = [];
  for (const item of Array.isArray(value) ? value : []) {
    if (!isRecord(item) || !isNoteId(item.id) || typeof item.title !== "string") continue;
    const deletedAt = time(item.deletedAt);
    if (deletedAt !== null) {
      rows.push({ id: item.id, title: item.title, deletedAt, color: colorOf(item.color) });
    }
  }
  return rows;
}

/** The hits of `shared_search` that are well formed, in the backend's order. */
export function parseSharedHits(value: unknown): SharedHit[] {
  const hits: SharedHit[] = [];
  for (const item of Array.isArray(value) ? value : []) {
    if (!isRecord(item) || !isNoteId(item.id) || typeof item.title !== "string") continue;
    const folderKey = parseProjectKey(item.folderKey);
    const updatedAt = time(item.updatedAt);
    if (folderKey === null || updatedAt === null || typeof item.project !== "string") continue;
    hits.push({
      folderKey,
      id: item.id,
      title: item.title,
      project: item.project,
      excerpt: typeof item.excerpt === "string" ? item.excerpt : "",
      updatedAt,
      color: colorOf(item.color),
      // Only a backend that says so puts a hit on the desktop; an older one sends nothing.
      onDesktop: item.onDesktop === true,
    });
  }
  return hits;
}

export function parseMoved(value: unknown): Moved | null {
  if (!isRecord(value) || typeof value.id !== "string" || value.id === "") return null;
  return { id: value.id, sourceKept: value.sourceKept === true };
}

/** A folder key as the backend names a working folder: 32 hex digits (`notes::folder_key`). */
const FOLDER_KEY = /^[0-9a-f]{32}$/;

/** The key of "This project" from `get_status` (`projectKey`), `null` for none or a bad one. */
export function parseProjectKey(value: unknown): string | null {
  return typeof value === "string" && FOLDER_KEY.test(value) ? value : null;
}

/**
 * The scope key of the project the "Project" level shows: "This project" has the key the status
 * names (`projectKey`), also before it has private notes; another project the one of its entry in
 * `list_note_folders`. `null` while neither is known: the group then shows nothing.
 */
export function sharedFolderKey(
  project: { path: string | null } | null,
  status: { project: string | null; projectKey?: unknown } | null,
  folders: readonly { path: string | null; folderKey: string }[],
): string | null {
  if (project?.path == null) return null;
  const path = project.path;
  if (status?.project != null && sameFolder({ path: status.project }, { path })) {
    const key = parseProjectKey(status.projectKey);
    if (key !== null) return key;
  }
  return (
    folders.find((info) => info.path !== null && sameFolder({ path: info.path }, { path }))
      ?.folderKey ?? null
  );
}

/**
 * The folder the "Project" level shows for the scope key `key` (the way back of `sharedFolderKey`):
 * "This project" when the status names that key, else the project of the folders list with it.
 * `null` when neither knows it (a search hit of a project that went meanwhile).
 */
export function folderOfKey(
  key: string,
  status: { project: string | null; projectKey?: unknown } | null,
  folders: readonly { path: string | null; folderKey: string }[],
): string | null {
  if (status?.project != null && parseProjectKey(status.projectKey) === key) return status.project;
  return folders.find((info) => info.path !== null && info.folderKey === key)?.path ?? null;
}

/**
 * The listed shared notes of the open project as search hits, for filters without a text
 * (ADR 0025): they come from the list the window holds already, without an excerpt.
 */
export function hitsOfRows(
  rows: readonly SharedNoteRow[],
  folderKey: string,
  project: string,
): SharedHit[] {
  return rows.map((row) => ({
    folderKey,
    id: row.id,
    title: row.title,
    project,
    excerpt: "",
    updatedAt: row.updatedAt,
    color: row.color,
    onDesktop: row.onDesktop,
  }));
}

/**
 * The shared notes the notes area's filters let through: any chosen color, as for private notes;
 * a shared note is in no category (categories are kept for private notes only), so while a
 * category is chosen none of them shows.
 */
export function filterShared<T extends { color: NoteColor }>(
  rows: readonly T[],
  colors: ReadonlySet<NoteColor>,
  categories: ReadonlySet<string>,
): T[] {
  if (categories.size > 0) return [];
  return colors.size === 0 ? [...rows] : rows.filter((row) => colors.has(row.color));
}

/** A shared note's rows after its color changed. */
export function withSharedColor<T extends { id: string; color: NoteColor }>(
  rows: readonly T[],
  id: string,
  color: NoteColor,
): T[] {
  return rows.map((row) => (row.id === id ? { ...row, color } : row));
}

/** The event the backend sends when another program changed a project's shared notes. */
export const SHARED_CHANGED_EVENT = "shared-changed";

/**
 * The event the backend sends, without a payload, when Hangar's team state changed or Hangar
 * started or quit: a team's shared notes may open, close or save again.
 */
export const TEAM_CHANGED_EVENT = "team-changed";

/** The folder key of a `shared-changed` payload (`{ folderKey }`), `null` for anything else. */
export function parseSharedChanged(payload: unknown): string | null {
  return isRecord(payload) ? parseProjectKey(payload.folderKey) : null;
}

// ---- The recovery code and the copy label ------------------------------------------------------

/** The code as `shared_prepare` shows it: 8 groups of 4 Crockford characters, starting with N. */
const CODE = /^N[0-9A-HJKMNP-TV-Z]{3}(?:-[0-9A-HJKMNP-TV-Z]{4}){7}$/;

/** The code's 8 groups for showing, or `null` when it is not a notes recovery code. */
export function codeGroups(code: string): string[] | null {
  return CODE.test(code) ? code.split("-") : null;
}

/** The backend's limit of the copy label (`vault::format::MAX_LABEL_CHARS`). */
export const MAX_LABEL_CHARS = 40;

/** Whether the backend takes `label` for the title of a copy: "Title (label)". */
export function isCopyLabel(label: string): boolean {
  const trimmed = label.trim();
  const chars = Array.from(trimmed);
  if (chars.length === 0 || chars.length > MAX_LABEL_CHARS) return false;
  return chars.every((char) => {
    const code = char.codePointAt(0) ?? 0;
    const control = code < 0x20 || (code >= 0x7f && code <= 0x9f);
    return !control && char !== "(" && char !== ")" && char !== ",";
  });
}

/** The copy label if a dictionary ever had one the backend refuses (i18n.test.ts checks them). */
const FALLBACK_LABEL = "other version";

/** The label the backend gets for copies: the dictionary's `given`, else the English fallback. */
export function copyLabel(given: string): string {
  return isCopyLabel(given) ? given.trim() : FALLBACK_LABEL;
}

// ---- The "Shared" group of a project ----------------------------------------------------------

/**
 * What the "Shared" group of the project shown shows. `hidden`: no Git repository (or not known
 * yet), nothing shows; `off`: a repository without shared notes, "Share notes through Git";
 * `locked`: "Enter code"; `changed`: another vault than the one confirmed for this repository, "Use
 * these notes"; `team`: a team's notes that do not open here, one line that says why;
 * `open`: the notes, a solo vault's or a team's. The others are one calm line each, `failed` with
 * "Try again".
 */
export type SharedView =
  | { kind: "hidden" }
  | { kind: "loading" }
  | { kind: "off" }
  | { kind: "locked" }
  | { kind: "damaged" }
  | { kind: "downgraded" }
  | { kind: "changed"; vault: string }
  | { kind: "newerFormat" }
  | { kind: "team"; reason: TeamReason }
  | { kind: "unsafeFolder" }
  | { kind: "lockUnavailable" }
  | { kind: "keychainUnusable" }
  | { kind: "failed"; key: MessageKey }
  | { kind: "open"; status: OpenStatus };

export function viewOfStatus(status: SharedStatus): SharedView {
  switch (status.state) {
    case "unavailable":
      return { kind: "hidden" };
    case "off":
      return { kind: "off" };
    case "locked":
      return status.reason === "needsCode" ? { kind: "locked" } : { kind: status.reason };
    case "newerFormat":
      return { kind: "newerFormat" };
    case "changed":
      return { kind: "changed", vault: status.vault };
    case "team":
      return { kind: "team", reason: status.reason };
    case "unlocked":
    case "teamUnlocked":
      return { kind: "open", status };
  }
}

/** The group after `shared_status` failed with `error`. */
export function viewOfError(error: unknown): SharedView {
  switch (error) {
    case "not-repository":
      return { kind: "hidden" };
    case "damaged":
      return { kind: "damaged" };
    case "downgraded":
      return { kind: "downgraded" };
    case "newer-format":
      return { kind: "newerFormat" };
    // Another vault than the one confirmed here, a solo step met a team's vault, the vault changed
    // between two questions, or it was locked meanwhile (the code does not say why: not in the
    // team, not linked, waiting, an old server): asked again, the status says what it is now.
    case "vault-unconfirmed":
    case "team-vault":
    case "vault-changed":
    case "team-locked":
      return { kind: "team", reason: "changed" };
    case "hangar-not-running":
      return { kind: "team", reason: "hangarNotRunning" };
    case "hangar-outdated":
      return { kind: "team", reason: "hangarOutdated" };
    case "hangar-busy":
    case "not-delivered":
      return { kind: "team", reason: "hangarBusy" };
    case "unknown-folder":
      return { kind: "team", reason: "unknownFolder" };
    case "locked":
      return { kind: "locked" };
    case "unsafe-folder":
      return { kind: "unsafeFolder" };
    case "lock-unavailable":
      return { kind: "lockUnavailable" };
    case "keychain-unusable":
      return { kind: "keychainUnusable" };
    default:
      return { kind: "failed", key: sharedErrorKey(error) };
  }
}

/** The one action a line offers; never more than one. */
export type SharedAction = "turnOn" | "unlock" | "accept" | "retry";

export interface SharedLine {
  text: MessageKey;
  action: SharedAction | null;
}

/** The line the group shows instead of notes; `null` while it lists notes or shows nothing. */
export function sharedLine(view: SharedView): SharedLine | null {
  switch (view.kind) {
    case "hidden":
    case "loading":
    case "open":
      return null;
    case "off":
      return { text: "sharedNotes.offLine", action: "turnOn" };
    case "locked":
      return { text: "sharedNotes.lockedLine", action: "unlock" };
    case "damaged":
      return { text: "sharedNotes.damaged", action: null };
    case "downgraded":
      return { text: "sharedNotes.downgraded", action: null };
    case "changed":
      return { text: "sharedNotes.changed", action: "accept" };
    case "newerFormat":
      return { text: "sharedNotes.newerFormat", action: null };
    case "team":
      return teamLine(view.reason);
    case "unsafeFolder":
      return { text: "sharedNotes.unsafeFolder", action: null };
    case "lockUnavailable":
      return { text: "sharedNotes.lockUnavailable", action: "retry" };
    case "keychainUnusable":
      return { text: "sharedNotes.keychainUnusable", action: null };
    case "failed":
      return { text: view.key, action: "retry" };
  }
}

/**
 * The line of a team's notes that do not open here. Only Hangar not answering and a vault that
 * changed meanwhile offer "Try again"; every other reason is solved in Hangar, and the group asks
 * again by itself when the window gets the focus back or Hangar says its team state changed.
 */
export function teamLine(reason: TeamReason): SharedLine {
  switch (reason) {
    case "hangarNotRunning":
      return { text: "sharedNotes.teamStartHangar", action: null };
    case "hangarOutdated":
      return { text: "sharedNotes.teamUpdateHangar", action: null };
    case "unknownFolder":
      return { text: "sharedNotes.teamUnknownFolder", action: null };
    case "notMember":
      return { text: "sharedNotes.teamLocked", action: null };
    case "notLinked":
      return { text: "sharedNotes.teamNotLinked", action: null };
    case "waiting":
      return { text: "sharedNotes.teamWaiting", action: null };
    case "oldServer":
      return { text: "sharedNotes.oldServer", action: null };
    case "hangarBusy":
      return { text: "sharedNotes.teamHangarBusy", action: "retry" };
    case "changed":
      return { text: "sharedNotes.teamChanged", action: "retry" };
  }
}

/**
 * Whether the group shows a team's notes, open or not: Hangar's word that its team state changed
 * (`team-changed`) and the window getting the focus back then ask for the state again.
 */
export function followsTeam(view: SharedView): boolean {
  return view.kind === "team" || (view.kind === "open" && view.status.state === "teamUnlocked");
}

/**
 * Whether the group asks for its state and list again when the notes area gets the focus back:
 * without a vault or with another one than confirmed (either can change with a pull), a team's
 * notes (Hangar may have changed), and while one of its notes sits on the desktop, whose saves the
 * watch leaves out as Hangar Note's own, so its row's time and old-key mark are current again once
 * the person looks.
 */
export function asksOnFocus(view: SharedView, rows: readonly { onDesktop: boolean }[] | null) {
  return (
    view.kind === "off" ||
    view.kind === "changed" ||
    followsTeam(view) ||
    (view.kind === "open" && rows?.some((row) => row.onDesktop) === true)
  );
}

/**
 * A shared note Hangar asked to open (`open --shared`, request `openShared`), waiting until its
 * project shows. `reached`: the group has shown that project once, so leaving it ends the wait.
 */
export interface PendingOpen {
  folderKey: string;
  id: string;
  reached: boolean;
}

/** What a waiting request does now: open the note, wait on, or end without opening. */
export type PendingStep =
  { kind: "open"; id: string } | { kind: "wait"; pending: PendingOpen } | { kind: "drop" };

/**
 * The step of a waiting `openShared` once the group shows `folderKey` with `view`. Before the
 * project shows (the notes area is still switching to it) it waits; open shared notes open the
 * note; locked and changed ones wait for the person, so the note opens once they are open; off,
 * a team's, damaged and every other line end the wait, and the project simply shows with its line.
 * Once the person moves to another project the wait ends too.
 */
export function pendingOpenStep(
  pending: PendingOpen,
  folderKey: string | null,
  view: SharedView,
): PendingStep {
  if (folderKey !== pending.folderKey)
    return pending.reached ? { kind: "drop" } : { kind: "wait", pending };
  const reached = pending.reached ? pending : { ...pending, reached: true };
  switch (view.kind) {
    case "open":
      return { kind: "open", id: pending.id };
    case "loading":
    case "locked":
    case "changed":
      return { kind: "wait", pending: reached };
    default:
      return { kind: "drop" };
  }
}

/** Whether shared notes can be listed, opened and written. */
export function isOpen(view: SharedView): view is { kind: "open"; status: OpenStatus } {
  return view.kind === "open";
}

/** One part of the quiet status line; `plural` names a pair `<key>.one` / `<key>.other`. */
export type SharedHint =
  | { kind: "text"; key: MessageKey; params?: Record<string, string | number> }
  | { kind: "plural"; base: "sharedNotes.uncommitted" | "sharedNotes.unreadable"; count: number };

/**
 * The quiet line under the shared notes: that saving a team's notes waits (first, since it is what
 * matters while typing), a conflict that was resolved, what is not committed or kept out of Git,
 * what cannot be read here. Empty when there is nothing to say.
 */
export function sharedHints(status: OpenStatus): SharedHint[] {
  const hints: SharedHint[] = [];
  if (status.state === "teamUnlocked" && status.save !== "ok") {
    hints.push({
      kind: "text",
      key: status.save === "renewing" ? "sharedNotes.renewing" : "sharedNotes.stale",
    });
  }
  const first = status.resolved[0];
  if (first !== undefined) {
    hints.push(
      status.resolved.length === 1
        ? { kind: "text", key: "sharedNotes.resolved", params: { title: first.title } }
        : {
            kind: "text",
            key: "sharedNotes.resolvedMany",
            params: { count: status.resolved.length },
          },
    );
  }
  if (status.ignored) hints.push({ kind: "text", key: "sharedNotes.ignored" });
  else if (status.uncommitted > 0) {
    hints.push({ kind: "plural", base: "sharedNotes.uncommitted", count: status.uncommitted });
  }
  if (status.unreadable > 0) {
    hints.push({ kind: "plural", base: "sharedNotes.unreadable", count: status.unreadable });
  }
  return hints;
}

// ---- Errors ----------------------------------------------------------------------------------

/** The sentence of each error code a shared notes command answers (ADR 0021, "Commands"). */
export const SHARED_ERROR_TEXTS: Readonly<Record<string, MessageKey>> = {
  "not-allowed": "error.notAllowed",
  invalid: "error.invalid",
  "not-repository": "sharedNotes.errorNotRepository",
  "already-on": "sharedNotes.errorAlreadyOn",
  "not-on": "sharedNotes.errorNotOn",
  "no-setup": "sharedNotes.errorNoSetup",
  locked: "sharedNotes.lockedLine",
  damaged: "sharedNotes.damaged",
  downgraded: "sharedNotes.downgraded",
  "newer-format": "sharedNotes.newerFormat",
  "team-vault": "sharedNotes.teamChanged",
  unreadable: "sharedNotes.errorUnreadable",
  "invalid-id": "error.invalidId",
  "invalid-title": "notes.invalidTitle",
  "unsafe-folder": "sharedNotes.unsafeFolder",
  "keychain-unusable": "sharedNotes.keychainUnusable",
  keychain: "sharedNotes.errorKeychain",
  busy: "sharedNotes.errorBusy",
  "lock-unavailable": "sharedNotes.lockUnavailable",
  changed: "sharedNotes.errorChanged",
  git: "sharedNotes.errorGit",
  crypto: "sharedNotes.errorCrypto",
  "on-desktop": "error.onDesktop",
  clipboard: "error.clipboard",
  "not-a-path": "error.notAPath",
  task: "error.task",
  // A team's notes, written through Hangar (Hangar's ADR 0036).
  "hangar-not-running": "sharedNotes.teamStartHangar",
  "hangar-busy": "sharedNotes.errorHangarBusy",
  "not-delivered": "sharedNotes.errorNotDelivered",
  "hangar-outdated": "sharedNotes.teamUpdateHangar",
  renewing: "sharedNotes.renewing",
  stale: "sharedNotes.stale",
  "unknown-folder": "sharedNotes.teamUnknownFolder",
  "vault-changed": "sharedNotes.teamChanged",
  "vault-unconfirmed": "sharedNotes.teamChanged",
  "team-locked": "sharedNotes.teamChanged",
  "old-key": "sharedNotes.restoreOldKey",
  "hangar-refused": "sharedNotes.errorRefused",
};

/**
 * The codes whose save sentence promises that the text is saved again by itself. Any other step
 * (a new note, a rename, a move) is not tried again, so it says what happened in its own words.
 */
const NOT_A_SAVE_TEXTS: Readonly<Record<string, MessageKey>> = {
  "hangar-busy": "sharedNotes.teamHangarBusy",
  "not-delivered": "sharedNotes.errorNotConfirmed",
};

/**
 * The codes whose save sentence differs from the one of every other step: a save that waits for
 * Hangar keeps its text on the page and is written once Hangar runs, which the sentence promises.
 */
const SAVE_TEXTS: Readonly<Record<string, MessageKey>> = {
  "hangar-not-running": "sharedNotes.errorStartHangarSave",
  // Passing: the save is tried again by itself (`saveRetry`), so its sentence asks for nothing.
  busy: "sharedNotes.errorBusySave",
  git: "sharedNotes.errorGitSave",
};

/**
 * The sentence for an error of a shared notes command: never the backend's text, a path or a
 * code. A note that is gone says so in its own words; any other storage failure as the private
 * notes say it. `step` "save": the failure of an editor's save, which may be tried again by itself.
 */
export function sharedErrorKey(error: unknown, step: "save" | "other" = "other"): MessageKey {
  if (error === "not-found") return "sharedNotes.errorNotFound";
  if (step === "save" && typeof error === "string" && Object.hasOwn(SAVE_TEXTS, error)) {
    const key = SAVE_TEXTS[error];
    if (key !== undefined) return key;
  }
  if (step === "other" && typeof error === "string" && Object.hasOwn(NOT_A_SAVE_TEXTS, error)) {
    const key = NOT_A_SAVE_TEXTS[error];
    if (key !== undefined) return key;
  }
  const storage = storageError(error);
  if (storage !== null) return STORAGE_ERROR_TEXTS[storage];
  if (typeof error === "string" && Object.hasOwn(SHARED_ERROR_TEXTS, error)) {
    const key = SHARED_ERROR_TEXTS[error];
    if (key !== undefined) return key;
  }
  return "error.failed";
}

/**
 * The sentence for a failed step of a shared note's earlier versions (ADR 0023): a version under
 * an old key, a note on the desktop and versions switched off in the page's own words, everything
 * else as any shared notes command says it.
 */
export function sharedVersionErrorKey(error: unknown): MessageKey {
  if (error === "old-key") return "versions.oldKey";
  if (error === "on-desktop") return "versions.onDesktopShared";
  if (error === "versions-off") return "versions.offError";
  return sharedErrorKey(error);
}

// ---- Saving a team note again ------------------------------------------------------------------

/**
 * The waits after Hangar was busy or did not confirm, another program held the lock or git did
 * not answer in time: 1, 2, 4, 8 and 16 s, then every 30 s.
 */
const BUSY_RETRY_MS: readonly number[] = [1_000, 2_000, 4_000, 8_000, 16_000];
/** The wait while the key is renewed, Hangar has not reached the team or does not run. */
export const SLOW_RETRY_MS = 30_000;

/**
 * When a refused save is tried again: after `delayMs`, and at once when Hangar says its team
 * state changed (`onTeamChange`), since that is what the save waits for.
 */
export interface SaveRetry {
  delayMs: number;
  onTeamChange: boolean;
}

/**
 * The next try of a save that failed with `error`, after `failed` failures in a row before this
 * one; `null` for a failure that waiting does not mend (the note stays "Not saved" until the next
 * keystroke, as in solo mode). The text is never dropped and never written anywhere else.
 */
export function saveRetry(error: unknown, failed: number): SaveRetry | null {
  switch (error) {
    // `busy` and `git` are passing as well (ADR 0021): another program held the lock past the
    // short wait, or git was slow or could not be started. Nothing was written, so a later try is
    // safe.
    case "hangar-busy":
    case "not-delivered":
    case "busy":
    case "git":
      return { delayMs: BUSY_RETRY_MS[failed] ?? SLOW_RETRY_MS, onTeamChange: false };
    case "renewing":
    case "stale":
    case "hangar-not-running":
      return { delayMs: SLOW_RETRY_MS, onTeamChange: true };
    default:
      return null;
  }
}

/** The failed saves of an editor in a row, and the sentence the last one said. */
export interface SaveFailures {
  count: number;
  key: MessageKey | null;
}

export const NO_SAVE_FAILURES: SaveFailures = { count: 0, key: null };

/**
 * One more failed save: the new count, whether to say so (only the first failure of a row, or one
 * whose sentence differs from the last, so a save tried every 30 s does not speak every time), the
 * sentence, and when to try again.
 */
export function failedSave(
  before: SaveFailures,
  error: unknown,
): { failures: SaveFailures; report: boolean; key: MessageKey; retry: SaveRetry | null } {
  const key = sharedErrorKey(error, "save");
  return {
    failures: { count: before.count + 1, key },
    report: before.count === 0 || before.key !== key,
    key,
    retry: saveRetry(error, before.count),
  };
}

/** The answer to a recovery code that did not open the notes; `null` when it did. */
export function unlockHint(outcome: UnlockOutcome): MessageKey | null {
  switch (outcome.outcome) {
    case "unlocked":
      return null;
    case "wrongCode":
      return "sharedNotes.wrongCode";
    case "typo":
      return "sharedNotes.typo";
    case "teamCode":
      return "sharedNotes.teamCode";
  }
}

// ---- New notes and editing --------------------------------------------------------------------

/** "Note 3": the base with the smallest number no shared note of the project is titled with. */
export function newSharedTitle(base: string, rows: readonly { title: string }[]): string {
  const taken = new Set(rows.map((row) => row.title.trim().toLocaleLowerCase()));
  for (let n = 1; ; n += 1) {
    const title = `${base} ${String(n)}`;
    if (!taken.has(title.toLocaleLowerCase())) return title;
  }
}

/**
 * Whether the page of a shared note shows its title as a heading, by the rule of the private
 * notes (`titleShown` in useNotesArea.tsx): not while it is still a new note's title ("Note 3",
 * which follows the first line) and not while the first line reads as the title already
 * (`firstTitle`: `titleFromText` of the text). "Rename" and F2 still show the title field.
 */
export function sharedTitleShown(
  title: string,
  firstTitle: string | null,
  untitledBases: readonly string[],
): boolean {
  return !(isUntitled(title, untitledBases) || firstTitle === title);
}

/**
 * What the editor of a shared note writes against: the note and the version it last read, and
 * whether it is still sealed with an old key (until a save or a rename seals it anew).
 */
export interface SharedEditing {
  id: string;
  title: string;
  version: string;
  oldKey: boolean;
}

/** The editing of a note as it was read or created. */
export function editingOf(note: SharedNote): SharedEditing {
  return { id: note.id, title: note.title, version: note.version, oldKey: note.oldKey };
}

/**
 * Whether "Move to this computer" asks first: a note with an old key loses its mark there, so the
 * person checks it before, as in Hangar.
 */
export function asksBeforeMoveOut(editing: SharedEditing): boolean {
  return editing.oldKey;
}

/** What the person is about to do with a shared note's text: send it to Hangar or move it here. */
export type OldKeyAction = "send" | "move";

/**
 * The question before `action` for a team note still sealed with an old key (ADR 0002, condition
 * 1; Hangar's `oldKeyQuestion`), `null` to go ahead at once: sending puts the text in front of an
 * agent, moving it to this computer drops the mark. The focus starts on "Cancel".
 */
export function oldKeyQuestion(
  oldKey: boolean,
  action: OldKeyAction,
): { text: MessageKey; confirm: MessageKey } | null {
  if (!oldKey) return null;
  return action === "send"
    ? { text: "sharedNotes.oldKeySend", confirm: "sharedNotes.sendAnyway" }
    : { text: "sharedNotes.oldKeyMove", confirm: "sharedNotes.moveAnyway" };
}

// ---- A shared note on the desktop -------------------------------------------------------------

/** A shared sticky note's own look, kept in Hangar Note's meta.json under its vault. */
export interface StickyLook {
  color: NoteColor;
  onTop: boolean;
  seeThrough: boolean;
}

/** What a shared sticky note reads: its project's scope key, its note and its look. */
export interface StickyNote {
  folderKey: string;
  note: SharedNote;
  look: StickyLook;
}

/** A look as the backend answers it (`shared_sticky_set_look`), `null` for anything else. */
export function parseStickyLook(value: unknown): StickyLook | null {
  if (!isRecord(value) || !isNoteColor(value.color)) return null;
  if (typeof value.onTop !== "boolean" || typeof value.seeThrough !== "boolean") return null;
  return { color: value.color, onTop: value.onTop, seeThrough: value.seeThrough };
}

/** `shared_sticky_read`, checked field by field; `null` when it is not what the backend promises. */
export function parseStickyNote(value: unknown): StickyNote | null {
  if (!isRecord(value)) return null;
  const folderKey = parseProjectKey(value.folderKey);
  const note = parseSharedNote(value.note);
  const look = parseStickyLook(value);
  return folderKey === null || note === null || look === null ? null : { folderKey, note, look };
}

/** One change of a shared sticky note's look from its menu, as the backend takes it. */
export type StickyLookChange =
  | { kind: "color"; color: NoteColor }
  | { kind: "onTop"; on: boolean }
  | { kind: "seeThrough"; on: boolean };

/**
 * What a shared sticky note shows: its text, one calm line instead of it, or both. While its
 * vault is open the text; a note that is gone, a locked vault, a team's vault without Hangar and
 * every other state a line. Text typed here that waits for its save is never hidden or dropped:
 * it stays under the line until a save goes through (`pending`).
 */
export type StickyBody =
  { kind: "loading" } | { kind: "text" } | { kind: "line"; line: StickyLine; withText: boolean };

/**
 * A shared sticky note's line: "Try again" where the group offers it, and "All notes" where the
 * group's step ("Turn on", "Enter code") belongs to the notes area, so a line never ends in a
 * dead end.
 */
export interface StickyLine {
  text: MessageKey;
  action: "retry" | "hub" | null;
}

export function stickyBody(view: SharedView, gone: boolean, pending: boolean): StickyBody {
  if (gone) {
    return {
      kind: "line",
      line: { text: "sharedNotes.errorNotFound", action: null },
      withText: pending,
    };
  }
  if (view.kind === "open") return { kind: "text" };
  if (view.kind === "loading") return pending ? { kind: "text" } : { kind: "loading" };
  // A sticky note has no "Turn on" or "Enter code": those belong to the notes area, which "All
  // notes" opens instead. A vault that is no longer a repository's says so as a team's or a locked
  // one does, in one calm line.
  const line: SharedLine = sharedLine(view) ?? { text: "sharedNotes.errorNotOn", action: null };
  const action = line.action === null ? null : line.action === "retry" ? "retry" : "hub";
  return { kind: "line", line: { text: line.text, action }, withText: pending };
}

/**
 * Whether a shared sticky note lets go of its note's text now: its vault no longer opens here
 * (locked, a team's without Hangar, changed) and nothing typed waits for its save. The plaintext
 * then leaves the editor and the session ends; the note is read again once the vault opens.
 * While it loads, or while text waits, nothing is let go.
 */
export function stickyLetsGo(view: SharedView, pending: boolean): boolean {
  return !pending && view.kind !== "open" && view.kind !== "loading";
}

/**
 * Whether the sticky note asks for its state again when its window gets the focus back: while it
 * shows a line, or a team's notes that follow Hangar, as the notes area does.
 */
export function stickyAsksOnFocus(view: SharedView): boolean {
  return view.kind !== "open" || followsTeam(view);
}

/** The event to one shared sticky note: the state of its vault may have changed. */
export const SHARED_STICKY_CHANGED_EVENT = "shared-sticky-changed";

/**
 * The editing after a save. Saved: the same note at its new version. Saved as a copy: the file was
 * changed elsewhere, the text is now a new note and the editor goes on with that one; `copied` is
 * its title, for the one sentence that says so. Either way it is sealed with the newest key now.
 */
export function afterSave(
  editing: SharedEditing,
  saved: SavedOutcome,
): { editing: SharedEditing; copied: string | null } {
  if (saved.outcome === "saved") {
    return { editing: { ...editing, version: saved.version, oldKey: false }, copied: null };
  }
  return {
    editing: { id: saved.id, title: saved.title, version: saved.version, oldKey: false },
    copied: saved.title,
  };
}

export interface SharedSessionOptions {
  start: SharedEditing;
  /** The text the note was opened with; `text()` answers it until the first change. */
  text?: string;
  save: (id: string, text: string, version: string) => Promise<SavedOutcome>;
  rename: (id: string, title: string, version: string) => Promise<string>;
  /** "Note" in every language: a title like "Note 3" follows the first line, as privately. */
  untitledBases: readonly string[];
  /** The note, its title or its version changed. */
  onEditing: (editing: SharedEditing) => void;
  /** The text went into a new note titled `title` (the note was changed elsewhere). */
  onCopied: (title: string) => void;
  onState: (state: SaveState, error?: unknown) => void;
  delayMs?: number;
}

export interface SharedSession {
  /** The text changed: saved after the quiet time, as a private note. */
  change: (text: string) => void;
  /** Everything typed on disk: `true`, or `false` when the last save failed. */
  flush: () => Promise<boolean>;
  /** The note as the session writes against it now. */
  current: () => SharedEditing;
  /** The text in the editor now, saved or not ("Copy as Markdown" when it cannot be saved). */
  text: () => string;
  /** A title the person chose, after everything typed is saved. */
  renameTo: (title: string) => Promise<void>;
  /**
   * The note again as another program left it (`shared-changed`), only while nothing typed here
   * waits for its save, no save or rename is on its way and the last save went through: then the
   * session goes on with the version read and the note comes back for the editor to show. With
   * text of its own, `null`: that text is never thrown away, and its next save, refused for the
   * old version, becomes a copy beside the other app's text. `null` too when nothing changed.
   */
  refresh: (read: (id: string) => Promise<SharedNote>) => Promise<SharedNote | null>;
  dispose: () => void;
}

/**
 * The editing of one shared note: the debounced saver of the private notes, each write sent with
 * the version the last read, save or rename answered. A save the backend kept as a copy moves the
 * session onto the copy, so the next keystroke writes there and never over the other version. A
 * title still "Note 3" follows the first line after a save; a failed rename keeps the title.
 */
export function createSharedSession(options: SharedSessionOptions): SharedSession {
  let editing = options.start;
  /** What the editor holds now, saved or not. */
  let shown = options.text ?? "";
  /** The saver's last state; anything but "saved" means text of its own is not on disk. */
  let state: SaveState = "saved";
  let renaming = 0;
  const busy = () => state !== "saved" || renaming > 0;
  const set = (next: SharedEditing) => {
    editing = next;
    options.onEditing(next);
  };
  const saver = createSaver({
    ...(options.delayMs === undefined ? {} : { delayMs: options.delayMs }),
    onState: (next, error) => {
      state = next;
      options.onState(next, error);
    },
    save: async (text) => {
      const saved = await options.save(editing.id, text, editing.version);
      const step = afterSave(editing, saved);
      set(step.editing);
      if (step.copied !== null) {
        options.onCopied(step.copied);
        return;
      }
      const title = nextAutoTitle(
        { title: editing.title, autoTitled: false },
        text,
        options.untitledBases,
      );
      if (title === null) return;
      try {
        const version = await options.rename(editing.id, title, editing.version);
        set({ ...editing, title, version, oldKey: false });
      } catch {
        // The title stays "Note 3"; the text is saved, which is what matters.
      }
    },
  });
  return {
    change: (next) => {
      shown = next;
      saver.change(next);
    },
    flush: saver.flush,
    current: () => editing,
    text: () => shown,
    renameTo: async (title) => {
      renaming += 1;
      try {
        if (!(await saver.flush())) throw new Error("not-saved");
        if (title === editing.title) return;
        const version = await options.rename(editing.id, title, editing.version);
        set({ ...editing, title, version, oldKey: false });
      } finally {
        renaming -= 1;
      }
    },
    refresh: async (read) => {
      if (busy()) return null;
      const before = editing;
      let fresh: SharedNote;
      try {
        fresh = await read(before.id);
      } catch {
        // Gone or unreadable: the text stays as it is; the next save says why.
        return null;
      }
      // Typed meanwhile, or another save moved the session on: the text here wins.
      if (busy() || editing !== before || fresh.version === before.version) return null;
      set(editingOf(fresh));
      shown = fresh.text;
      return fresh;
    },
    dispose: saver.dispose,
  };
}
