// What the notes area remembers while the app runs: the level, the project chosen by hand, the
// color and category filters, the notes shown as preview, the open note and the last commands. A notes area that
// was hidden for a while closes for real to free its memory (windows.rs); the next one reads this
// back from the backend (`hub_memory`), so it opens as the person left it. The backend keeps the
// text in memory only and hands it back as it came, so it is checked here like any input.
//
// Not kept: the search text, the trash or settings page, a new quick note without text, and the
// cursor in the open note.

import { hubMemory, rememberHub } from "./api";
import { isNoteColor, type NoteColor } from "./colors";
import { withRecent } from "./commandSearch";
import type { NoteRef } from "./notes";
import type { NotesScope } from "./notesScope";

export interface HubSession {
  /** `null`: nothing chosen yet, the window starts where `startScope` says. */
  scope: NotesScope | null;
  /** The project chosen by hand (the project menu, the sidebar), until Hangar names another. */
  chosen: string | null;
  colors: ReadonlySet<NoteColor>;
  /** The chosen categories of the filter (ADR 0011). */
  categories: ReadonlySet<string>;
  /** Notes shown as preview, by `noteKey`. */
  previews: Set<string>;
  /** Notes shown as task board (ADR 0077), by `noteKey`; never also in `previews`. */
  boards: Set<string>;
  /** The note open in the editor, to open again in a new notes area. */
  note: NoteRef | null;
  /** The commands run last from the command search (ADR 0059), by ID, the latest first. */
  commands: readonly string[];
}

/** The longest text kept for a path, an ID or a key; the backend takes at most 16 KiB in all. */
const MAX_TEXT = 1024;
const MAX_ITEMS = 64;
const SCOPE_KINDS: readonly NotesScope["kind"][] = ["all", "general", "project", "team"];

export function freshSession(): HubSession {
  return {
    scope: null,
    chosen: null,
    colors: new Set(),
    categories: new Set(),
    previews: new Set(),
    boards: new Set(),
    note: null,
    commands: [],
  };
}

/** The one session of this window; `useNotesArea` reads it on mount and keeps it current. */
export const session: HubSession = freshSession();

/** Takes over `next`; the preview set stays the same object, which the notes area holds. */
function adopt(next: HubSession): void {
  const { previews, boards } = session;
  previews.clear();
  for (const key of next.previews) previews.add(key);
  boards.clear();
  for (const key of next.boards) boards.add(key);
  Object.assign(session, { ...next, previews, boards });
}

/** Forgets what this run remembered, as a new start does. For tests. */
export function resetSession(): void {
  adopt(freshSession());
}

export function sessionText(value: HubSession): string {
  return JSON.stringify({
    scope: value.scope?.kind ?? null,
    chosen: value.chosen,
    colors: [...value.colors],
    categories: [...value.categories],
    previews: [...value.previews].slice(-MAX_ITEMS),
    boards: [...value.boards].slice(-MAX_ITEMS),
    note: value.note,
    commands: value.commands,
  });
}

function field(value: unknown, key: string): unknown {
  if (typeof value !== "object" || value === null || !(key in value)) return undefined;
  return Object.entries(value).find(([name]) => name === key)?.[1];
}

function text(value: unknown): string | null {
  return typeof value === "string" && value.length > 0 && value.length <= MAX_TEXT ? value : null;
}

function texts(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  return value
    .slice(0, MAX_ITEMS)
    .map(text)
    .filter((item) => item !== null);
}

/** The session in `raw`; whatever is missing or malformed starts fresh. */
export function parseSession(raw: string | null): HubSession {
  const fresh = freshSession();
  if (raw === null) return fresh;
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return fresh;
  }
  const kind = SCOPE_KINDS.find((known) => known === field(value, "scope"));
  const note = field(value, "note");
  const id = text(field(note, "id"));
  const folder = field(field(note, "folder"), "path");
  const path = folder === null ? null : text(folder);
  const hasFolder = folder === null || path !== null;
  return {
    scope: kind === undefined ? null : { kind },
    chosen: text(field(value, "chosen")),
    colors: new Set(texts(field(value, "colors")).filter(isNoteColor)),
    categories: new Set(texts(field(value, "categories"))),
    previews: new Set(texts(field(value, "previews"))),
    boards: new Set(texts(field(value, "boards"))),
    note: id !== null && hasFolder ? { folder: { path }, id } : null,
    commands: texts(field(value, "commands")),
  };
}

/**
 * Reads what an earlier notes area of this run left, before the first render. Without a backend
 * (or an older one) the session starts fresh.
 */
export async function restoreSession(): Promise<void> {
  const raw = await hubMemory().catch(() => null);
  adopt(parseSession(typeof raw === "string" ? raw : null));
}

let lastSent: string | null = null;

/** Hands the current session to the backend; the same text is not sent twice. */
export function rememberSession(): void {
  const next = sessionText(session);
  if (next === lastSent) return;
  lastSent = next;
  void rememberHub(next).catch(() => {
    lastSent = null;
  });
}

/** Notes that a command was run from the command search, for its "Used last" (ADR 0059). */
export function rememberCommand(id: string): void {
  session.commands = withRecent(session.commands, id);
  rememberSession();
}
