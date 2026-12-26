// Typed wrappers around the backend commands (src-tauri/src/commands.rs). The frontend has no
// file system access: every note goes through these. Each window may only call the commands its
// capability grants (src-tauri/capabilities), and a sticky note only for its own note.

import type { Density } from "./density";
import type { Accent, Appearance } from "./appearance";
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type { CardMode, CardPlace } from "./cardLayout";
import type { ListSort } from "./listGroups";
import type {
  DictationModel,
  DictationOutcome,
  DictationPrefs,
  DictationStatus,
} from "./dictation";
import { isNoteColor, type CustomColor, type NoteColor, type OwnColor } from "./colors";
import type { Language, MessageKey } from "./i18n";
import type { Look } from "./looks";
import type { RollAnswer } from "./rollUp";
import type { NoteVersions, VersionsSummary } from "./versions";
import type { FileWish } from "./noteFiles";

/** A scope: a working folder (absolute) or `null` for "General". */
export interface NoteFolder {
  path: string | null;
}

export interface FolderInfo {
  folderKey: string;
  path: string | null;
  /** The folder's name (the last part of its path), `null` for General. */
  name: string | null;
  /** The notes the list shows: the archived ones (ADR 0032) are not counted. */
  noteCount: number;
  /** How many notes are archived; left out by an older backend. */
  archivedCount?: number;
  updatedAt: number | null;
}

/** One row of the notes list (`NoteRow` in service.rs). */
export interface NoteRow {
  /** The sign before its title (ADR 0079), a name of `symbols.json`. */
  symbol?: string | undefined;
  folderKey: string;
  path: string | null;
  id: string;
  title: string;
  updatedAt: number | null;
  order: number;
  color: NoteColor;
  onDesktop: boolean;
  /** The IDs of its categories in their order (ADR 0011); left out by an older backend. */
  categories?: string[];
  /** Pinned to the top of the list (ADR 0015); left out by an older backend. */
  pinned?: boolean;
  /** In the archive (ADR 0032); left out by an older backend. */
  archived?: boolean;
  /** The inbox note (ADR 0068); left out by an older backend. */
  inbox?: boolean;
  /** Put away until a day, or back from that (ADR 0074). */
  snooze?: Snooze | null;
  /** Where its card lies in the paper look (ADR 0039); none for a card in the columns. */
  card?: CardPlace | null;
  /** The first image of the note (ADR 0080); none without one. */
  picture?: string | undefined;
  /** The start of the content (at most 16 KiB). */
  preview: string;
}

/** A note put away until the day `until`; `seen`: the day it was opened after it came back. */
export interface Snooze {
  until: string;
  seen?: string | null;
}

/** A text snippet (ADR 0072); the key without its `;`. */
export interface Snippet {
  id: string;
  key: string;
  text: string;
}

export interface SnippetList {
  snippets: Snippet[];
  /** A newer version wrote the file: it is shown, not changed. */
  newer: boolean;
}

/** One note of the clean-up page (ADR 0073). */
export interface CleanupNote {
  folderKey: string;
  path: string | null;
  id: string;
  title: string;
  updatedAt: number | null;
  /** The day it was last opened; `null` when that was not recorded yet. */
  opened: string | null;
  /** The file as the page read it: a note changed since is not deleted. */
  version: string;
  color: NoteColor;
  preview: string;
  pinned: boolean;
  onDesktop: boolean;
  inbox: boolean;
  /** Put away until a day, or back from that; an "Undo" of the archive gives it back. */
  snooze: Snooze | null;
  tasks: boolean;
  reminder: boolean;
  files: boolean;
  linked: boolean;
}

export interface CleanupScan {
  empty: CleanupNote[];
  duplicates: CleanupNote[][];
  old: CleanupNote[];
  cut: boolean;
  cancelled: boolean;
}

export interface SearchHit {
  folderKey: string;
  path: string | null;
  id: string;
  title: string;
  excerpt: string;
  updatedAt: number | null;
  color: NoteColor;
  onDesktop: boolean;
  /** As in `NoteRow`. */
  symbol?: string | undefined;
  categories?: string[];
  pinned?: boolean;
  archived?: boolean;
  inbox?: boolean;
  snooze?: Snooze | null;
  card?: CardPlace | null;
  /** Found only in the text of one of its images (ADR 0051). */
  fromImage?: boolean;
}

/** A note with everything an editor needs (`OpenedNote` in service.rs). */
export interface OpenedNote {
  /** The sign before its title (ADR 0079), a name of `symbols.json`. */
  symbol?: string | undefined;
  folderKey: string;
  path: string | null;
  id: string;
  title: string;
  text: string;
  color: NoteColor;
  onDesktop: boolean;
  /** In the archive (ADR 0032); left out by an older backend. */
  archived?: boolean;
  /** Put away until a day, or back from that (ADR 0074). */
  snooze?: Snooze | null;
  onTop: boolean;
  /** The sticky note turns see-through while not in use (ADR 0018); left out by an older backend. */
  seeThrough?: boolean;
  /**
   * The sticky note shows only while its project is active in Hangar (ADR 0028); never for a
   * private note. Left out by an older backend.
   */
  projectOnly?: boolean;
  /** The program its sticky note is pinned to (ADR 0052), by its file name. */
  onlyProgram?: string;
  /** The title still follows the first line. */
  autoTitled: boolean;
  /**
   * The state of the file as it was read. A save sends it back as `expected`; the backend refuses
   * the save with `changed` when the file was changed outside since.
   */
  version: string;
}

/** An open task of a note (`TaskRow` in service.rs, ADR 0016). */
export interface TaskRow {
  /** The 0-based line in the note's text as it was read. */
  line: number;
  text: string;
  /** The due date as `YYYY-MM-DD` (ADR 0036); the core always sends it, `null` without one. */
  due?: string | null;
  /** `HH:MM` and the repeat word without its `@` (ADR 0046). */
  time?: string | null;
  repeat?: string | null;
}

/** What ticking a task wrote (`TaskWritten`). */
export interface TaskWritten {
  version: string;
  /** The text before, for "Undo"; only when a repeating task got its next turn. */
  previous: string | null;
  /** The next turn's date. */
  next: string | null;
}

/** A note with its open tasks (`TaskNote`). */
export interface TaskNote {
  /** The sign before its title (ADR 0079), a name of `symbols.json`. */
  symbol?: string | undefined;
  folderKey: string;
  path: string | null;
  id: string;
  title: string;
  /** The version the tasks were found in; a tick sends it back as `expected`. */
  version: string;
  updatedAt: number | null;
  color: NoteColor;
  onDesktop: boolean;
  tasks: TaskRow[];
}

/** The open tasks of some scopes, newest note first; `cut` when the limits left some out. */
export interface OpenTasks {
  notes: TaskNote[];
  cut: boolean;
}

/** The notes of some scopes with an open task, for the `has:tasks` filter (`TaskNotes`). */
export interface TaskNotes {
  notes: { folderKey: string; id: string }[];
  /** Not every note was read: the limits of a search were reached. */
  cut: boolean;
}

/** A note a link can name (`LinkTarget`, ADR 0016). */
export interface LinkTarget {
  folderKey: string;
  path: string | null;
  id: string;
  title: string;
  updatedAt: number | null;
}

/** What a rename by the person did to the links naming the note (`Renamed`). */
export interface Renamed {
  relinked: number;
  skipped: number;
}

/** The note a link's "Create note" made, or the one of that title that was there already. */
export interface LinkedNote {
  note: OpenedNote;
  existed: boolean;
}

export interface TrashRow {
  folderKey: string;
  path: string | null;
  id: string;
  title: string;
  deletedAt: number | null;
  color: NoteColor;
}

/** One of the person's categories (`Category` in categories.rs, ADR 0011). */
export interface Category {
  id: string;
  name: string;
  color: NoteColor;
}

/** A saved search (`SavedSearch` in saved_searches.rs, ADR 0061). */
export interface SavedSearch {
  id: string;
  name: string;
  query: string;
}

/** One of the person's own templates (`Template` in templates.rs, ADR 0015). */
export interface Template {
  id: string;
  name: string;
  text: string;
}

/** Which template a delete took away and from where; the backend keeps it for "Undo". */
export interface DeletedTemplate {
  id: string;
  position: number;
}

/** What making the note of a day answered (`TodayCreated` in service.rs). */
export interface TodayCreated {
  note: OpenedNote;
  /** It was there already: its text is the file's, never to be written over. */
  existed: boolean;
}

/** The note of a day as the backend found it in General (`TodayNote` in service.rs). */
export interface TodayNote {
  id: string;
  onDesktop: boolean;
}

/**
 * The branch a project folder has checked out (`ProjectBranch` in service.rs, ADR 0027): the
 * name as git has it, and the title its note gets, which is also what the window shows of it.
 */
export interface ProjectBranch {
  branch: string;
  title: string;
}

/** A branch's note where it lives: the project of the worktree it was made in. */
export interface BranchNote {
  path: string;
  id: string;
  onDesktop: boolean;
}

/** The branch of a project with its note, `null` while it has none (`BranchLookup`). */
export interface BranchLookup extends ProjectBranch {
  note: BranchNote | null;
}

/** What making a branch's note answered (`BranchCreated` in service.rs). */
export interface BranchCreated {
  note: OpenedNote;
  /** It was there already: its text is the file's, never to be written over. */
  existed: boolean;
}

/** What deleting a category took away; handed back as it is to undo it. */
export interface DeletedCategory {
  category: Category;
  position: number;
  members: { scope: string; note: string }[];
}

export type Access =
  { state: "writable" } | { state: "readOnly"; reason: "otherWriter" | "lockFailed" };

export interface Status {
  access: Access;
  rootKind: "hangar" | "development";
  /** The folder "This project" stands for. */
  project: string | null;
  /**
   * The scope key of that folder (ADR 0021), also while it has no private notes; read through
   * `sharedNotes.ts` `parseProjectKey`. Left out by an older backend.
   */
  projectKey?: unknown;
}

/**
 * What the command line and Hangar ask of the notes area (`HubRequest` in requests.rs). A capture
 * over the channel arrives as `openNote`: the backend has written its note already, the notes
 * area only shows it. `capture` is left only for a text the backend could not store (a capture
 * that started the app while the notes are read only); the notes area holds it to be copied.
 */
export type HubRequest =
  | { kind: "showProject" }
  | { kind: "openNote"; folder: string | null; id: string }
  | { kind: "quick" }
  | { kind: "today" }
  /** A reminder for several tasks was clicked (ADR 0046): the open tasks. */
  | { kind: "tasks" }
  /** A link followed in a sticky note (ADR 0016), to resolve from that note's scope. */
  | { kind: "link"; folder: string | null; title: string }
  /** "Earlier versions" chosen in a sticky note (ADR 0019): the page of that note. */
  | { kind: "versions"; folder: string | null; id: string }
  /** "Print" chosen in a sticky note (ADR 0037): the notes area prints that note. */
  | { kind: "print"; folder: string | null; id: string }
  | { kind: "capture"; folder: string | null; source: string | null; text: string }
  /** `shared` on the channel's `/open`, which still shows the private notes there. */
  | { kind: "sharedUnavailable" }
  /** `open --shared` (ADR 0021): a shared note of "This project", by its scope key, no path. */
  | { kind: "openShared"; folderKey: string; id: string };

export type ThemeSetting = "system" | "light" | "dark";

/** The key combination for a new note anywhere in the system (ADR 0012). */
export type NewNoteShortcut = "off" | "win-alt-n" | "win-shift-alt-n";
/**
 * Whether that combination is registered: `taken` while another program holds it, `unreliable`
 * where the desktop does not deliver it everywhere (Linux under Wayland), `unavailable` where the
 * function does not exist (the note from the clipboard on Linux).
 */
export type ShortcutState = "off" | "active" | "taken" | "unreliable" | "unavailable";

/** The stored combination and its state, as `set_new_note_shortcut` answers. */
export interface ShortcutView {
  newNoteShortcut: NewNoteShortcut;
  newNoteShortcutState: ShortcutState;
}

/** The key combination of the quick search over every program (ADR 0017). */
export type QuickSearchShortcut = "off" | "win-alt-f" | "win-shift-alt-f";
/** The key combination of a note from the clipboard (ADR 0017). */
export type ClipboardNoteShortcut = "off" | "win-alt-v" | "win-shift-alt-v";
/** The key combination of a note from a part of the screen (ADR 0066), Windows only. */
export type ScreenClipShortcut = "off" | "win-alt-s" | "win-shift-alt-s";
/** The key combination that appends the clipboard to the inbox note (ADR 0068). */
export type InboxShortcut = "off" | "win-alt-i" | "win-shift-alt-i";

/** As `set_quick_search_shortcut` answers. */
export interface QuickSearchShortcutView {
  quickSearchShortcut: QuickSearchShortcut;
  quickSearchShortcutState: ShortcutState;
}

/** As `set_clipboard_note_shortcut` answers. */
export interface ClipboardNoteShortcutView {
  clipboardNoteShortcut: ClipboardNoteShortcut;
  clipboardNoteShortcutState: ShortcutState;
}

/** As `set_screen_clip_shortcut` answers. */
export interface ScreenClipShortcutView {
  screenClipShortcut: ScreenClipShortcut;
  screenClipShortcutState: ShortcutState;
}

/** As `set_inbox_shortcut` answers. */
export interface InboxShortcutView {
  inboxShortcut: InboxShortcut;
  inboxShortcutState: ShortcutState;
}

/** What the quick search window learns of the settings: its look, nothing else. */
export interface SearchLook {
  language: Language | null;
  theme: ThemeSetting;
  /** The color set of each mode and the accent (ADR 0045); left out by an older backend. */
  lightAppearance?: Appearance;
  darkAppearance?: Appearance;
  accent?: Accent;
  look: Look;
}

/** One row of the quick search (`QuickHit` in quick_search.rs); it carries no path. */
export interface QuickHit {
  /** The sign before its title (ADR 0079), a name of `symbols.json`. */
  symbol?: string | undefined;
  folderKey: string;
  id: string;
  title: string;
  /** The last part of the project's folder, `null` for a private note. */
  project: string | null;
  excerpt: string;
  updatedAt: number | null;
  color: NoteColor;
  onDesktop: boolean;
  /** In the archive (ADR 0032): found all the same, and marked. */
  archived: boolean;
  /** A shared project note (ADR 0021): it opens on its page in the notes area. */
  shared: boolean;
  /** Found in the text of one of its images (ADR 0051). */
  fromImage?: boolean;
}

export interface Settings {
  /** `null` follows the system language. */
  language: Language | null;
  theme: ThemeSetting;
  /** The color set of each mode and the accent (ADR 0045); left out by an older backend. */
  lightAppearance?: Appearance;
  darkAppearance?: Appearance;
  accent?: Accent;
  newNoteColor: NoteColor;
  /** The person's own names of the colors. */
  colorNames: Partial<Record<NoteColor, string>>;
  /**
   * The person's own colors (ADR 0041). Read only here: changed through `addOwnColor` and its
   * neighbors.
   */
  ownColors?: OwnColor[];
  /** The look of every window (ADR 0004); the backend reads an unknown one as `hangar`. */
  look: Look;
  /**
   * What a new note of the day starts with (ADR 0015); left out by an older backend, which
   * starts it blank.
   */
  todayTemplate?: TodayTemplate;
  /** Where a sticky note opens (ADR 0043); left out by an older backend: its own window. */
  openStickies?: StickyOpen;
  /** The lines of a note in the list; left out by an older backend: 2. */
  listLines?: ListLines;
  /** Words naming another note are offered as links (ADR 0076); left out by an older backend. */
  linkHints?: boolean;
  /** Small pictures in the list (ADR 0080). */
  listPictures?: boolean;
  /** How much of an open note shows its color (ADR 0057); left out by an older backend: calm. */
  noteTint?: NoteTint;
  /** The spacing of list and sidebar (ADR 0081); left out by an older backend: normal. */
  density?: Density;
  /** The font of the notes' text (ADR 0042); left out, the system's. */
  noteFont?: NoteFont;
  /** Whether due tasks remind (ADR 0046) and when one without a time does, `HH:MM`. */
  reminders?: boolean;
  reminderTime?: string;
  /** The size of the notes' text in percent; changed only through `setNoteTextSize`. */
  textSize?: number;
  /**
   * The introduction still waits (ADR 0064); left out by an older backend. Saving can only end it,
   * never bring it back.
   */
  intro?: boolean;
}

/** The fonts a note can be shown in; the same values as the core's `NoteFont`. */
export type NoteFont =
  | "system"
  | "inter"
  | "atkinson-hyperlegible"
  | "ibm-plex-sans"
  | "literata"
  | "lora"
  | "jetbrains-mono"
  | "fira-code"
  | "caveat"
  | "kalam";

/** A window per note, or a tab of the sticky window used last; the core's `StickyOpen`. */
export type StickyOpen = "window" | "tabs";

/** 1: the title alone; 2 and 3: the start of the text below it. */
export type ListLines = 1 | 2 | 3;

/** `calm`: the head and an edge; `full`: the whole note. The core's `NoteTint`. */
export type NoteTint = "calm" | "full";

/** The start of a new note of the day: nothing, or the built-in day plan. */
export type TodayTemplate = "blank" | "day-plan";

export interface SettingsView extends Settings {
  /** Whether this system shows reminders (ADR 0046); left out by an older backend. */
  remindersSupported?: boolean;
  /** Whether the app starts with the system (the OS state). */
  autostart: boolean;
  /** Because of an entry for all users, which only an administrator can remove (Windows). */
  autostartAllUsers?: boolean;
  /**
   * Whether the notes area stays above other windows (`settings.json`). Optional: a backend
   * without the setting leaves it out, and the switch starts off.
   */
  hubOnTop?: boolean;
  /**
   * Whether the notes area's sidebar is shown in a wide window (`settings.json`, open by default).
   * Optional for the same reason: a backend without it leaves it out, and the sidebar is open.
   */
  sidebarOpen?: boolean;
  /** Titles never offered. Changed through `ignoreLinkTitle` and `resetIgnoredLinks`. */
  ignoredLinkTitles?: string[];
  /** How the paper look's cards behave when moved (ADR 0039); left out by an older backend. */
  cardMode?: CardMode;
  /** What the list is sorted by (ADR 0061); left out by an older backend. */
  listSort?: ListSort;
  /** The sidebar's width in px as dragged (`settings.json`); left out by an older backend. */
  sidebarWidth?: number;
  /**
   * The width of hangar's note list in px as dragged (`settings.json`); `null` while none is
   * chosen (the list grows with the window), left out by an older backend.
   */
  listWidth?: number | null;
  /** The project the "Project" level showed last, `null` or left out without one. */
  lastProject?: string | null;
  /** The key combination for a new note; left out by an older backend, which has none. */
  newNoteShortcut?: NewNoteShortcut;
  newNoteShortcutState?: ShortcutState;
  /** The quick search's and the clipboard note's combinations (ADR 0017); left out by an older backend. */
  quickSearchShortcut?: QuickSearchShortcut;
  quickSearchShortcutState?: ShortcutState;
  clipboardNoteShortcut?: ClipboardNoteShortcut;
  clipboardNoteShortcutState?: ShortcutState;
  screenClipShortcut?: ScreenClipShortcut;
  screenClipShortcutState?: ShortcutState;
  /** The inbox's combination (ADR 0068); left out by an older backend. */
  inboxShortcut?: InboxShortcut;
  inboxShortcutState?: ShortcutState;
  /** Whether the app looks for updates by itself (ADR 0014); left out by an older backend. */
  updateChecks?: boolean;
  /** Whether earlier versions of the notes are kept (ADR 0019); left out by an older backend. */
  keepVersions?: boolean;
  /**
   * After how many minutes without input the locked notes lock (ADR 0053): 1, 5 or 15. Changed
   * only through `lockedSetMinutes`; left out by an older backend.
   */
  lockedMinutes?: number;
}

/**
 * What a note window gets instead: what it shows, never a path (settings_view.rs). A locked note's
 * window gets no color names and no own colors.
 */
export type WindowSettingsView = Pick<
  SettingsView,
  "language" | "theme" | "look" | "lightAppearance" | "darkAppearance" | "accent"
> &
  Pick<SettingsView, "noteFont" | "textSize"> &
  Partial<Pick<SettingsView, "colorNames" | "ownColors">>;

/** What `get_settings` answers, by the calling window. */
export type AnySettingsView = SettingsView | WindowSettingsView;

export const isNotesAreaSettings = (view: AnySettingsView): view is SettingsView =>
  "autostart" in view;

export interface TrayLabels {
  allNotes: string;
  newNote: string;
  /** "Note for today" (ADR 0015). */
  today: string;
  /** "New note from screen area" (ADR 0066); the tray shows it on Windows only. */
  screenClip: string;
  /** "Append clipboard to inbox" (ADR 0068). */
  inbox: string;
  showAll: string;
  /** "Arrange sticky notes" (ADR 0018). */
  arrange: string;
  quit: string;
  tooltip: string;
  untitled: string;
  /** The submenu of the desk sets (ADR 0048). */
  deskSets: string;
  /** "Install update {version}": the tray's item while an update is on offer (ADR 0014). */
  installUpdate: string;
}

/** The codes of a failed update check or installation (`UpdateCode` in update.rs). */
export const UPDATE_ERRORS = [
  "update-offline",
  "update-failed",
  "update-signature",
  "update-none",
  "update-off",
  "not-saved",
] as const;
export type UpdateError = (typeof UPDATE_ERRORS)[number];

/** What the app's own updates do now (`UpdateView` in update.rs); versions as shown, `X.Y.Z-B`. */
export type UpdatePhase =
  | { phase: "idle" }
  | { phase: "checking" }
  | { phase: "upToDate" }
  | { phase: "available"; version: string }
  | { phase: "installing"; version: string }
  | { phase: "failed"; code: UpdateError; step: "check" | "install"; version: string | null };

export type UpdateView = UpdatePhase & {
  /** Whether this build updates itself; the settings show nothing about updates otherwise. */
  enabled: boolean;
  /** A package the person updates by hand (a Linux .deb): the settings only say so. */
  manual?: true;
  /** This program's version as shown, `X.Y.Z-B` (`X.Y.Z` in a development build). */
  current: string;
  /** When the last check went through, in ms since the epoch; left out before the first one. */
  lastCheckMs?: number;
};

/** No backend, an older one without updates, or a build that does not update itself. */
export const NO_UPDATES: UpdateView = Object.freeze({ enabled: false, current: "", phase: "idle" });

/** A version as the backend shows it: digits, dots and one hyphen, nothing longer than a name. */
const SHOWN_VERSION = /^\d{1,9}\.\d{1,9}\.\d{1,9}(?:-\d{1,9})?$/;

function shownVersion(value: unknown): string | null {
  return typeof value === "string" && SHOWN_VERSION.test(value) ? value : null;
}

/**
 * The view from what the backend sent, checked field by field: anything unknown or malformed
 * reads as "no updates" (a newer backend shows nothing rather than something wrong), and a phase
 * that needs a version has a well-formed one.
 */
export function parseUpdateView(value: unknown): UpdateView {
  const view = parseUpdatePhase(value);
  if (
    view === NO_UPDATES ||
    !isRecord(value) ||
    typeof value.lastCheckMs !== "number" ||
    !Number.isSafeInteger(value.lastCheckMs) ||
    value.lastCheckMs <= 0
  ) {
    return view;
  }
  return { ...view, lastCheckMs: value.lastCheckMs };
}

function parseUpdatePhase(value: unknown): UpdateView {
  if (!isRecord(value)) return NO_UPDATES;
  if (value.enabled !== true) {
    return value.manual === true
      ? { enabled: false, manual: true, current: shownVersion(value.current) ?? "", phase: "idle" }
      : NO_UPDATES;
  }
  const current = shownVersion(value.current) ?? "";
  const version = shownVersion(value.version);
  switch (value.phase) {
    case "idle":
    case "checking":
    case "upToDate":
      return { enabled: true, current, phase: value.phase };
    case "available":
    case "installing":
      return version === null
        ? NO_UPDATES
        : { enabled: true, current, phase: value.phase, version };
    case "failed": {
      const code = UPDATE_ERRORS.find((known) => known === value.code);
      const step = value.step === "install" ? "install" : value.step === "check" ? "check" : null;
      if (code === undefined || step === null) return NO_UPDATES;
      return { enabled: true, current, phase: "failed", code, step, version };
    }
    default:
      return NO_UPDATES;
  }
}

/**
 * Where syncing the notes through Hangar Drive stands (`drive_sync_status`). Hangar Note only
 * shows it: the person confirms and revokes the sync in Hangar Drive.
 */
export const DRIVE_SYNC_PHASES = [
  "absent",
  "notRunning",
  "setup",
  "waiting",
  "asked",
  "active",
  "unavailable",
  "declined",
  "attention",
] as const;
export type DriveSyncPhase = (typeof DRIVE_SYNC_PHASES)[number];

/** Why the sync waits or is unavailable. */
export const DRIVE_SYNC_REASONS = ["missing", "refused", "hangarTooOld"] as const;
export type DriveSyncReason = (typeof DRIVE_SYNC_REASONS)[number];

export interface DriveSyncView {
  phase: DriveSyncPhase;
  reason?: DriveSyncReason;
  /** The name of the notes in Hangar Drive. */
  folderName?: string;
  /** When Hangar Drive last finished a sync, in ms since the epoch. */
  lastSyncMs?: number;
  /** The synced notes: note ids per folder key (`general` or 32 hex digits). */
  synced: Readonly<Record<string, readonly string[]>>;
  /**
   * How many notes of all scopes are on their way to the server; 0 unless the phase is `active`.
   * Counted by the backend, which knows every note, not only the listed ones; as the two below.
   */
  pending: number;
  /** How many wait because Hangar Drive is paused or offline; 0 unless `active`. */
  paused: number;
  /** How many are in a conflict in Hangar Drive; 0 unless `active`. */
  conflicts: number;
}

/** No Hangar Drive, no backend (a plain browser) or an older backend without the command. */
export const NO_DRIVE_SYNC: DriveSyncView = Object.freeze({
  phase: "absent",
  synced: Object.freeze({}),
  pending: 0,
  paused: 0,
  conflicts: 0,
});

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** The sister apps of the Hangar family, as the backend names them (`family.rs`). */
export const FAMILY_APPS = ["hangar", "hangar-drive", "hangar-backup"] as const;
export type FamilyApp = (typeof FAMILY_APPS)[number];

export interface FamilyAppView {
  app: FamilyApp;
  installed: boolean;
}

/**
 * The answer of `family_apps`, one entry per known app in the order of `FAMILY_APPS`: an app the
 * backend did not name, or not with a plain `true`, counts as not installed; unknown apps and
 * fields are left out.
 */
export function parseFamilyApps(value: unknown): FamilyAppView[] {
  const entries = Array.isArray(value) ? value.filter(isRecord) : [];
  return FAMILY_APPS.map((app) => ({
    app,
    installed: entries.some((entry) => entry.app === app && entry.installed === true),
  }));
}

/** What an agent session in Hangar is doing now (`hangar_sessions`). */
export const HANGAR_SESSION_STATES = ["working", "waiting", "idle", "starting"] as const;
export type HangarSessionState = (typeof HANGAR_SESSION_STATES)[number];

/**
 * One running agent session in Hangar, as the backend found it: never a plain shell. `title` and
 * `program` come from Hangar and are shown as plain text only; `folderName` is the last part of
 * the session's folder, `null` without one.
 */
export interface HangarSession {
  id: number;
  title: string;
  program: string;
  folderName: string | null;
  state: HangarSessionState;
  /** The session Hangar shows now; the backend lists those first. */
  active: boolean;
}

/** Why `hangar_sessions` has no list. */
export const HANGAR_UNAVAILABLE = [
  "not-installed",
  "unreachable",
  "busy",
  "not-delivered",
  "refused",
] as const;
export type HangarUnavailable = (typeof HANGAR_UNAVAILABLE)[number];

export type HangarSessions =
  { status: "ok"; sessions: HangarSession[] } | { status: HangarUnavailable };

/** How sending a note to Hangar can fail, apart from a note that is too long. */
export const HANGAR_SEND_FAILURES = [
  "empty",
  "not-installed",
  "unreachable",
  "busy",
  "not-delivered",
  "gone",
  "queue-full",
  "refused",
  // A shared team note under an old key that the person has not confirmed yet (ADR 0002,
  // condition 1): nothing was sent.
  "old-key",
] as const;
export type HangarSendFailure = (typeof HANGAR_SEND_FAILURES)[number];

/**
 * What sending a note to Hangar answered: `waiting`, the note waits in the session as a card;
 * `too-long`, Hangar counts `chars` characters and takes at most `max`; else why it did not go.
 */
export type HangarSendResult =
  | { result: "waiting" }
  | { result: "too-long"; chars: number; max: number }
  | { result: HangarSendFailure };

/** A note that waits in Hangar (`hangar_waiting`). */
export interface HangarWaiting {
  folderKey: string;
  id: string;
}

/**
 * A note whose sticky note is hidden now (`hidden_stickies`): by its project (ADR 0028), or by
 * the program it is pinned to (ADR 0052), then named.
 */
export interface HiddenSticky {
  folderKey: string;
  id: string;
  program?: string;
}

/** A program with an open window that a sticky note can be pinned to (ADR 0052). */
export interface OpenProgram {
  file: string;
  name: string;
}

/** The programs offered; an entry without both as non-empty strings is left out. */
export function parseOpenPrograms(value: unknown): OpenProgram[] {
  const items = Array.isArray(value) ? value.filter(isRecord) : [];
  const programs: OpenProgram[] = [];
  for (const { file, name } of items) {
    if (typeof file !== "string" || file === "") continue;
    if (typeof name !== "string" || name === "") continue;
    programs.push({ file, name });
  }
  return programs;
}

/** Whether text in images can be recognized here (ADR 0051). */
export type ImageTextStatus = "available" | "noLanguage" | "unsupported";

/** The text of one image, or why there is none. */
export type ImageTextAnswer =
  { status: "text"; text: string } | { status: "none" | "noLanguage" | "failed" };

export function parseImageTextAnswer(value: unknown): ImageTextAnswer {
  if (!isRecord(value)) return { status: "failed" };
  if (value.status === "text" && typeof value.text === "string" && value.text !== "") {
    return { status: "text", text: value.text };
  }
  if (value.status === "none" || value.status === "noLanguage") return { status: value.status };
  return { status: "failed" };
}

/** A session without one of its fields in a usable form, `null`. */
function parseHangarSession(value: unknown): HangarSession | null {
  if (!isRecord(value)) return null;
  const { id, title, program, folderName, state, active } = value;
  if (typeof id !== "number" || !Number.isSafeInteger(id) || id < 0) return null;
  if (typeof title !== "string" || typeof program !== "string") return null;
  if (folderName !== null && folderName !== undefined && typeof folderName !== "string") {
    return null;
  }
  const known = HANGAR_SESSION_STATES.find((each) => each === state);
  if (known === undefined) return null;
  return {
    id,
    title,
    program,
    folderName: typeof folderName === "string" && folderName.trim() !== "" ? folderName : null,
    state: known,
    active: active === true,
  };
}

/**
 * The answer of `hangar_sessions`, checked field by field: an unknown status or a list that is
 * not one reads as `refused` (nothing is offered that may not be there), a session with a field
 * missing or malformed is left out, and the backend's order stays.
 */
export function parseHangarSessions(value: unknown): HangarSessions {
  if (!isRecord(value)) return { status: "refused" };
  if (value.status === "ok") {
    if (!Array.isArray(value.sessions)) return { status: "refused" };
    const sessions: HangarSession[] = [];
    for (const each of value.sessions) {
      const session = parseHangarSession(each);
      if (session !== null && !sessions.some((other) => other.id === session.id)) {
        sessions.push(session);
      }
    }
    return { status: "ok", sessions };
  }
  const status = HANGAR_UNAVAILABLE.find((known) => known === value.status);
  return { status: status ?? "refused" };
}

/** A positive count as the backend sends it, `null` for anything else. */
function positiveCount(value: unknown): number | null {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0 ? value : null;
}

/**
 * The answer of a send, checked: an unknown result, or `too-long` without both counts, reads as
 * `refused`, so the note never counts as waiting by mistake.
 */
export function parseHangarSendResult(value: unknown): HangarSendResult {
  if (!isRecord(value)) return { result: "refused" };
  if (value.result === "waiting") return { result: "waiting" };
  if (value.result === "too-long") {
    const chars = positiveCount(value.chars);
    const max = positiveCount(value.max);
    return chars === null || max === null
      ? { result: "refused" }
      : { result: "too-long", chars, max };
  }
  const failure = HANGAR_SEND_FAILURES.find((known) => known === value.result);
  return { result: failure ?? "refused" };
}

/** A list of notes by folder key and id; an entry without both as non-empty strings is left out. */
function parseNoteKeys(value: unknown): { folderKey: string; id: string }[] {
  const items = Array.isArray(value) ? value.filter(isRecord) : [];
  const keys: { folderKey: string; id: string }[] = [];
  for (const { folderKey, id } of items) {
    if (typeof folderKey !== "string" || folderKey === "") continue;
    if (typeof id !== "string" || id === "") continue;
    keys.push({ folderKey, id });
  }
  return keys;
}

/** The waiting notes; an entry without a folder key and an id as non-empty strings is left out. */
export function parseHangarWaiting(value: unknown): HangarWaiting[] {
  return parseNoteKeys(value);
}

/** The notes whose sticky note is hidden now, by the same rule as the waiting ones. */
export function parseHiddenStickies(value: unknown): HiddenSticky[] {
  const items: unknown[] = Array.isArray(value) ? value : [];
  return items.flatMap((item) => {
    const [key] = parseNoteKeys([item]);
    if (key === undefined) return [];
    const program = isRecord(item) && typeof item.program === "string" ? item.program : "";
    return [program === "" ? key : { ...key, program }];
  });
}

/**
 * The view from what the backend sent, checked field by field: an unknown phase counts as
 * `absent` (a newer backend shows nothing rather than something wrong), an unknown reason and
 * malformed fields are left out, `synced` keeps only string ids under string keys, and the
 * counts (`pending`, `paused`, `conflicts`) are kept while the phase is `active` and only as
 * non-negative safe integers, else 0.
 */
export function parseDriveSyncView(value: unknown): DriveSyncView {
  if (!isRecord(value)) return NO_DRIVE_SYNC;
  const phase = DRIVE_SYNC_PHASES.find((known) => known === value.phase) ?? "absent";
  const reason = DRIVE_SYNC_REASONS.find((known) => known === value.reason);
  const entries: [string, readonly string[]][] = [];
  if (isRecord(value.synced)) {
    for (const [folderKey, ids] of Object.entries(value.synced)) {
      if (!Array.isArray(ids)) continue;
      const kept = ids.filter((id): id is string => typeof id === "string" && id !== "");
      if (kept.length > 0) entries.push([folderKey, kept]);
    }
  }
  const synced = Object.fromEntries(entries);
  const count = (field: unknown): number =>
    phase === "active" && typeof field === "number" && Number.isSafeInteger(field) && field > 0
      ? field
      : 0;
  const view: DriveSyncView = {
    phase,
    synced,
    pending: count(value.pending),
    paused: count(value.paused),
    conflicts: count(value.conflicts),
  };
  if (reason !== undefined) view.reason = reason;
  if (typeof value.folderName === "string" && value.folderName.trim() !== "") {
    view.folderName = value.folderName.trim();
  }
  if (
    typeof value.lastSyncMs === "number" &&
    Number.isFinite(value.lastSyncMs) &&
    value.lastSyncMs > 0
  ) {
    view.lastSyncMs = value.lastSyncMs;
  }
  return view;
}

/** Events the backend sends (src-tauri/src/windows.rs). */
export const NOTES_CHANGED_EVENT = "notes-changed";
export const SETTINGS_CHANGED_EVENT = "settings-changed";
export const HUB_REQUESTS_EVENT = "hub-requests";
export const CLOSE_REQUESTED_EVENT = "note-close-requested";
export const DELETE_REQUESTED_EVENT = "note-delete-requested";
export const FLUSH_REQUESTED_EVENT = "note-flush-requested";
export const LOOK_CHANGED_EVENT = "note-look-changed";
export const TABS_CHANGED_EVENT = "note-tabs-changed";
/** To one sticky note: its file was changed outside (Hangar, another program). */
export const CHANGED_OUTSIDE_EVENT = "note-changed-outside";
/** To every window, without content: the state of the sync through Hangar Drive changed. */
export const DRIVE_SYNC_CHANGED_EVENT = "drive-sync-changed";
/** To every window: the state of the app's own updates changed (`UpdateView`). */
export const UPDATE_CHANGED_EVENT = "update-changed";
/** How far an import runs (ADR 0029), to the notes area: `{ done, total }`, a few a second. */
export const IMPORT_PROGRESS_EVENT = "import-progress";
/** The agent sessions running in Hangar changed; an open dialog asks for them again. */
export const HANGAR_SESSIONS_CHANGED_EVENT = "hangar-sessions-changed";
/** The notes waiting in Hangar changed; every window asks `hangar_waiting` again. */
export const HANGAR_WAITING_CHANGED_EVENT = "hangar-waiting-changed";
/** To the notes area: a sticky note was hidden by its project or shows again (ADR 0028). */
export const STICKY_HIDDEN_CHANGED_EVENT = "sticky-hidden-changed";

/** Fixed error codes of the backend (windows.rs, notes.rs). */
export const NOT_SAVED_ERROR = "not-saved";
/** A tab to be closed did not answer (ADR 0043): closing again within 10 s drops its text. */
export const NO_ANSWER_ERROR = "no-answer";
export const READ_ONLY_ERROR = "read-only";
export const ON_DESKTOP_ERROR = "on-desktop";
/** The file was changed outside since it was read (`expected` no longer matches). */
export const CHANGED_ERROR = "changed";

/** Fixed codes of the other command failures (windows.rs); errors.ts gives each its sentence. */
export const COMMAND_ERRORS = [
  "autostart",
  "clipboard",
  "window",
  "task",
  "not-a-path",
  "invalid-title",
  "invalid-id",
  CHANGED_ERROR,
  "not-open",
  "not-allowed",
  "invalid",
  "category-exists",
  "search-name-invalid",
  "search-query-invalid",
  "search-exists",
  "search-limit",
  "search-newer",
  "snippet-key-invalid",
  "snippet-text-invalid",
  "snippet-exists",
  "snippet-limit",
  "snippet-newer",
  "category-limit",
  "set-exists",
  "set-limit",
  "set-empty",
  "template-exists",
  "template-limit",
  "template-too-large",
  "not-installed",
  "start-failed",
  "page-failed",
  "update-offline",
  "update-failed",
  "update-signature",
  "update-none",
  "update-off",
  "versions-off",
  "image-type",
  "image-too-large",
  "image-missing",
  "file-too-large",
  "file-missing",
  "file-not-plain",
  "file-too-many",
  "file-changed",
  "file-busy",
  "has-files",
  "leaves-files",
  "too-many-notes",
  "has-images",
] as const;
export type CommandError = (typeof COMMAND_ERRORS)[number];

/** The command failure an error stands for, `null` for any other error. */
export function commandError(error: unknown): CommandError | null {
  return COMMAND_ERRORS.find((code) => code === error) ?? null;
}

export function isChanged(error: unknown): boolean {
  return error === CHANGED_ERROR;
}

export function isNotSaved(error: unknown): boolean {
  return error === NOT_SAVED_ERROR;
}

export function isReadOnly(error: unknown): boolean {
  return error === READ_ONLY_ERROR;
}

/**
 * Fixed codes of storage failures (`StorageCode` in fsio.rs). The backend sends only the code,
 * never the operating system's text or a path; those go to its log.
 */
export const STORAGE_ERRORS = ["denied", "disk-full", "too-large", "not-found", "io"] as const;
export type StorageError = (typeof STORAGE_ERRORS)[number];

/** The storage failure an error of a command stands for, `null` for any other error. */
export function storageError(error: unknown): StorageError | null {
  return STORAGE_ERRORS.find((code) => code === error) ?? null;
}

/** The sentence for each storage failure, in `i18n.ts`. */
export const STORAGE_ERROR_TEXTS: Readonly<Record<StorageError, MessageKey>> = {
  denied: "storage.denied",
  "disk-full": "storage.diskFull",
  "too-large": "storage.tooLarge",
  "not-found": "storage.notFound",
  io: "storage.io",
};

/** The text key for a storage failure, `null` for any other error. */
export function storageErrorText(error: unknown): MessageKey | null {
  const code = storageError(error);
  return code === null ? null : STORAGE_ERROR_TEXTS[code];
}

/** The backend's limit per note (`MAX_NOTE_BYTES` in notes.rs). */
export const MAX_NOTE_BYTES = 1024 * 1024;

export const getStatus = () => invoke<Status>("get_status");
export const takeHubRequests = () => invoke<HubRequest[]>("take_hub_requests");
/** The notes area's memory (`hubSession.ts`), kept by the backend while the app runs. */
export const rememberHub = (memory: string) => invoke<null>("remember_hub", { memory });
export const hubMemory = () => invoke<string | null>("hub_memory");
export const listNoteFolders = () => invoke<FolderInfo[]>("list_note_folders");
export const listNotes = (folder: NoteFolder) => invoke<NoteRow[]>("list_notes", { folder });
/** The archived notes of a scope (ADR 0032); `listNotes` leaves them out. */
export const listArchive = (folder: NoteFolder) => invoke<NoteRow[]>("list_archive", { folder });
/** With `hasTasks` only notes with an open task are kept, decided before the hits are cut. */
export const searchNotes = (query: string, hasTasks = false) =>
  invoke<SearchHit[]>("search_notes", { query, hasTasks });
export const readNote = (folder: NoteFolder, id: string) =>
  invoke<OpenedNote>("read_note", { folder, id });
export const getSticky = () => invoke<OpenedNote>("get_sticky");
/**
 * Saves a note and answers its new `version`. With `expected` (the version it was read or last
 * saved with) the backend refuses with `changed` when the file was changed outside meanwhile.
 */
export const writeNote = (folder: NoteFolder, id: string, text: string, expected?: string) =>
  invoke<string>("write_note", { folder, id, text, expected });
/** A sticky note saves its own text; the backend knows the note by the window. */
export const writeSticky = (text: string, expected?: string) =>
  invoke<string>("write_sticky", { text, expected });
/**
 * Stores an image (standard Base64) for the notes of `folder` and answers its address in a note's
 * text, `assets/<sha256>.<ext>` (ADR 0038). `noteImages.ts` checks what comes back.
 */
export const addNoteImage = (folder: NoteFolder, data: string) =>
  invoke<string>("add_note_image", { folder, data });
/** An image of the notes of `folder` as `{ mime, data }`, read by `noteImages.ts`. */
export const readNoteImage = (folder: NoteFolder, path: string) =>
  invoke<unknown>("read_note_image", { folder, path });
/** The small picture of a note for the list (ADR 0080), `{ mime, data }` or `null`. */
export const readNoteThumbnail = (folder: NoteFolder, id: string, path: string) =>
  invoke<unknown>("read_note_thumbnail", { folder, id, path });
/** The same for a sticky note; the backend knows its scope by the window. */
export const addStickyImage = (data: string) => invoke<string>("add_sticky_image", { data });
export const readStickyImage = (path: string) => invoke<unknown>("read_sticky_image", { path });

// Files attached to private notes (ADR 0065). `noteFiles.ts` checks what comes back. A drop's
// bytes go as the raw body; name and folder travel percent encoded in headers.
export interface PickedFiles {
  files: { address: string; name: string }[];
  /** The code of the first chosen file that was not attached. */
  failed: string | null;
}
export const addNoteFile = (folder: NoteFolder, name: string, bytes: Uint8Array) =>
  invoke<{ address: string; name: string }>("add_note_file", bytes, {
    headers: {
      "x-folder": encodeURIComponent(JSON.stringify(folder)),
      "x-name": encodeURIComponent(name),
    },
  });
export const addStickyFile = (name: string, bytes: Uint8Array) =>
  invoke<{ address: string; name: string }>("add_sticky_file", bytes, {
    headers: { "x-name": encodeURIComponent(name) },
  });
/** `copying` is called once files are chosen, with whether copying them takes a moment. */
function copyingChannel(copying: (large: boolean) => void): Channel<boolean> {
  const channel = new Channel<boolean>();
  channel.onmessage = copying;
  return channel;
}
export const pickNoteFiles = (folder: NoteFolder, copying: (large: boolean) => void) =>
  invoke<PickedFiles>("pick_note_files", { folder, copying: copyingChannel(copying) });
export const pickStickyFiles = (copying: (large: boolean) => void) =>
  invoke<PickedFiles>("pick_sticky_files", { copying: copyingChannel(copying) });
export const readNoteFile = (folder: NoteFolder, address: string) =>
  invoke<unknown>("read_note_file", { folder, address });
export const readStickyFile = (address: string) => invoke<unknown>("read_sticky_file", { address });
export const openNoteFile = (folder: NoteFolder, address: string, wish: FileWish) =>
  invoke<unknown>("open_note_file", { folder, address, wish });
export const openStickyFile = (address: string, wish: FileWish) =>
  invoke<unknown>("open_sticky_file", { address, wish });
/** A new note titled "`base` N" (the smallest free N). */
export const createNote = (folder: NoteFolder, base: string) =>
  invoke<OpenedNote>("create_note", { folder, base });
export const newSticky = (base: string) => invoke<OpenedNote>("new_sticky", { base });
/**
 * A new title. `byPerson`: the person chose it; the links naming the note then name the new title
 * (ADR 0016), and the answer counts the notes rewritten and those left as they were.
 */
export const renameNote = (folder: NoteFolder, id: string, title: string, byPerson: boolean) =>
  invoke<Renamed | null>("rename_note", { folder, id, title, byPerson });
export const deleteNote = (folder: NoteFolder, id: string) =>
  invoke<boolean>("delete_note", { folder, id, onlyEmpty: false });
/**
 * Removes a new note that was left empty, only while its file still holds nothing: checked by the
 * backend, since another computer may have written into it. `false` when the note stays.
 */
export const deleteEmptyNote = (folder: NoteFolder, id: string) =>
  invoke<boolean>("delete_note", { folder, id, onlyEmpty: true });
/** The open tasks of the notes in `folders` (ADR 0016). */
export const openTasks = (folders: NoteFolder[]) => invoke<OpenTasks>("open_tasks", { folders });
/** The notes of `folders` that have an open task, archived ones included (ADR 0025). */
export const notesWithOpenTasks = (folders: NoteFolder[]) =>
  invoke<TaskNotes>("notes_with_open_tasks", { folders });
/**
 * Ticks (`done`) or unticks the task on `line`, only while the note is still at `expected`;
 * answers the new version, `changed` when the note changed since it was read. A repeating task
 * gets its next turn (ADR 0046).
 */
export const setTaskDone = (
  folder: NoteFolder,
  id: string,
  line: number,
  done: boolean,
  expected: string,
) => invoke<TaskWritten>("set_task_done", { folder, id, line, done, expected });
/** Every note's title for links (ADR 0016). */
export const noteTitles = () => invoke<LinkTarget[]>("note_titles");
/** The notes that link to the note `id` in `folder`, newest first (ADR 0024). */
export const noteBacklinks = (folder: NoteFolder, id: string) =>
  invoke<LinkTarget[]>("note_backlinks", { folder, id });
/** The note titled `title` in `folder` for a link without a target, made unless it exists. */
export const createLinkedNote = (folder: NoteFolder, title: string) =>
  invoke<LinkedNote>("create_linked_note", { folder, title });
/** A sticky note's link: the notes area opens the note it names, or offers to create it. */
export const followLink = (title: string) => invoke<null>("follow_link", { title });
export const listTrash = (folder: NoteFolder) => invoke<TrashRow[]>("list_trash", { folder });
export const restoreNote = (folder: NoteFolder, id: string) =>
  invoke<string>("restore_note", { folder, id });
export const setNoteColor = (folder: NoteFolder, id: string, color: NoteColor) =>
  invoke<NoteColor>("set_note_color", { folder, id, color });
export const setNoteOnTop = (onTop: boolean) => invoke<boolean>("set_note_on_top", { onTop });
/** "See-through when not in use" of the calling sticky note (ADR 0018); answers the stored value. */
export const setNoteSeeThrough = (seeThrough: boolean) =>
  invoke<boolean>("set_note_see_through", { seeThrough });
/**
 * Rolls the calling sticky note up to its title bar or out again (ADR 0034). The backend answers
 * how the window stands and whether the state is stored.
 */
export const setNoteRolledUp = (rolledUp: boolean) =>
  invoke<RollAnswer>("set_note_rolled_up", { rolledUp });
/** Whether the calling sticky note's window is rolled up now; asked without reading the note. */
export const noteRolledUp = () => invoke<boolean>("note_rolled_up");
/** "Only while its project is active" of the calling sticky note (ADR 0028); the stored value. */
export const setNoteProjectOnly = (projectOnly: boolean) =>
  invoke<boolean>("set_note_project_only", { projectOnly });
/** The programs with open windows (ADR 0052); empty where pinning is not offered. */
export const openPrograms = () => invoke<unknown>("open_programs").then(parseOpenPrograms);
/** Pins the calling sticky note to a program file, or shows it always again; the stored name. */
export const setNoteProgram = (program: string | null) =>
  invoke<string | null>("set_note_program", { program });
/** The note of `folder` follows neither a program nor its project any more (ADR 0052). */
export const showNoteAlways = (folder: NoteFolder, id: string) =>
  invoke<null>("show_note_always", { folder, id });
export const imageTextStatus = (): Promise<ImageTextStatus> =>
  invoke<unknown>("image_text_status").then((value) =>
    value === "available" || value === "noLanguage" ? value : "unsupported",
  );
/** The text of an image a note links (ADR 0051), recognized on this computer. */
export const readNoteImageText = (folder: NoteFolder, path: string) =>
  invoke<unknown>("read_note_image_text", { folder, path }).then(parseImageTextAnswer);
/** The same from a sticky note; the backend knows the note's folder by the window. */
export const readStickyImageText = (path: string) =>
  invoke<unknown>("read_sticky_image_text", { path }).then(parseImageTextAnswer);
/** Every sticky note in columns on the primary monitor, lost ones included (ADR 0018). */
export const arrangeStickies = () => invoke<null>("arrange_stickies");

/** A desk set (ADR 0048): never which notes it holds. */
export interface DeskSet {
  id: string;
  name: string;
  count: number;
}

export const listDeskSets = () => invoke<DeskSet[]>("list_desk_sets");
/** Saves the sticky notes on the desktop under `name`; this and the next ones answer all sets. */
export const saveDeskSet = (name: string) => invoke<DeskSet[]>("save_desk_set", { name });
export const updateDeskSet = (id: string) => invoke<DeskSet[]>("update_desk_set", { id });
export const renameDeskSet = (id: string, name: string) =>
  invoke<DeskSet[]>("rename_desk_set", { id, name });
export const deleteDeskSet = (id: string) => invoke<DeskSet[]>("delete_desk_set", { id });
/** "Undo" of the last update or delete of that set. */
export const restoreDeskSet = (id: string) => invoke<DeskSet[]>("restore_desk_set", { id });
/** What a switch to a set came to, in numbers of sticky notes. */
export interface SwitchReport {
  /** Notes of the set that are on the desktop now. */
  shown: number;
  /** Could not save and are still on the desktop. */
  stayed: number;
  /** Of the set, deleted or archived. */
  missing: number;
  /** Of the set, whose window could not be opened. */
  failed: number;
}
/** Shows the set. */
export const switchDeskSet = (id: string) => invoke<SwitchReport>("switch_desk_set", { id });
export const toDesktop = (folder: NoteFolder, id: string) =>
  invoke<null>("to_desktop", { folder, id });
export const fromDesktop = (folder: NoteFolder, id: string) =>
  invoke<null>("from_desktop", { folder, id });
export const closeNote = () => invoke<null>("close_note");

/** One tab of the calling sticky window (ADR 0043): never which note it is. */
export interface TabRow {
  /** The sign before its title (ADR 0079), a name of `symbols.json`. */
  symbol?: string | undefined;
  /** The number the window names the tab by. */
  tab: number;
  title: string;
  color: NoteColor;
  active: boolean;
  /** The calling window's own note. */
  own: boolean;
}

/** The tabs of the calling window; none for an ordinary sticky note. */
export interface TabsView {
  /** The symbol of the window's own note (ADR 0079). */
  symbol?: string | undefined;
  tabs: TabRow[];
  onTop: boolean;
}

export const noteTabs = () => invoke<TabsView | null>("note_tabs");
export const activateTab = (tab: number) => invoke<null>("activate_tab", { tab });
/** Puts that tab at the place `to` of the strip, counted from 0. */
export const moveTab = (tab: number, to: number) => invoke<null>("move_tab", { tab, to });
/** That tab's note goes back into the list; another tab that cannot save refuses. */
export const closeTab = (tab: number) => invoke<null>("close_tab", { tab });
/** Every tab of the calling window goes back into the list. */
export const closeTabs = () => invoke<null>("close_tabs");
export const detachTab = (tab: number) => invoke<null>("detach_tab", { tab });
/** A note of the notes area as a tab of the sticky window used last. */
export const attachTab = (folder: NoteFolder, id: string) =>
  invoke<null>("attach_tab", { folder, id });
/** What an export wrote. */
export interface ExportedNote {
  path: string;
  /** Images the note names that are not beside the file (ADR 0038). */
  missingImages: number;
}
/** `null` when the save dialog was cancelled. */
export const exportNote = (folder: NoteFolder, id: string) =>
  invoke<ExportedNote | null>("export_note", { folder, id });
export const revealNote = (folder: NoteFolder, id: string) =>
  invoke<null>("reveal_note", { folder, id });
export const revealNotesFolder = (folder: NoteFolder) =>
  invoke<null>("reveal_notes_folder", { folder });
export const copyNote = (folder: NoteFolder, id: string) =>
  invoke<null>("copy_note", { folder, id });
/** Text that exists only in this window onto the clipboard (at most one note, `MAX_NOTE_BYTES`). */
export const copyTextToClipboard = (text: string) => invoke<null>("copy_text", { text });
export const openHub = () => invoke<null>("open_hub");
export const getSettings = () => invoke<AnySettingsView>("get_settings");
export const setSettings = (value: Settings) => invoke<Settings>("set_settings", { value });
/**
 * Adds an own color to the palette. The notes area gets the settings with it back, a sticky note
 * `null`.
 */
export const addOwnColor = (color: CustomColor) =>
  invoke<Settings | null>("add_own_color", { color });
/** A new value or name for an own color; no note changes its color. */
export const updateOwnColor = (color: CustomColor, next: CustomColor, name: string) =>
  invoke<Settings>("update_own_color", { color, next, name });
export const removeOwnColor = (color: CustomColor) =>
  invoke<Settings>("remove_own_color", { color });
/**
 * Keeps the notes area (window `hub`) above other windows; the backend stores the choice in
 * `settings.json` and answers the state it applied.
 */
export const setHubOnTop = (onTop: boolean) => invoke<boolean>("set_hub_on_top", { onTop });
/** Shows or folds away the notes area's sidebar for the next start too; answers the stored state. */
export const setSidebarOpen = (open: boolean) => invoke<boolean>("set_sidebar_open", { open });
/** Stores how the paper look's cards behave when they are moved; answers the stored choice. */
export const setCardMode = (mode: CardMode) => invoke<CardMode>("set_card_mode", { mode });
/** Where syncing through Hangar Drive stands; rejects without a backend that knows it. */
export const getDriveSyncStatus = () =>
  invoke<unknown>("drive_sync_status").then(parseDriveSyncView);
/** Stores the sidebar's width in px; the backend keeps it within its range and answers it. */
export const setSidebarWidth = (width: number) => invoke<number>("set_sidebar_width", { width });
/**
 * Stores the width of hangar's note list in px, `null` for none (it grows with the window again);
 * the backend keeps it within its range and answers it.
 */
export const setListWidth = (width: number | null) =>
  invoke<number | null>("set_list_width", { width });
/** Remembers the project the "Project" level shows (`null` forgets it); answers the stored one. */
export const setLastProject = (folder: string | null) =>
  invoke<string | null>("set_last_project", { folder });
export const setAutostart = (enabled: boolean) => invoke<boolean>("set_autostart", { enabled });
/** Whether Hangar and Hangar Drive are installed (ADR 0013); never where. */
export const getFamilyApps = () => invoke<unknown>("family_apps").then(parseFamilyApps);
/** Starts a sister app; `not-installed` or `start-failed` when it could not. */
export const openFamilyApp = (app: FamilyApp) => invoke<null>("open_family_app", { app });
/** Opens a sister app's product page in the browser; `page-failed` when it could not. */
export const openFamilyPage = (app: FamilyApp) => invoke<null>("open_family_page", { app });
/** Stores and registers the key combination for a new note; answers whether it is registered. */
export const setNewNoteShortcut = (choice: NewNoteShortcut) =>
  invoke<ShortcutView>("set_new_note_shortcut", { choice });
/** The same for the quick search (ADR 0017). */
export const setQuickSearchShortcut = (choice: QuickSearchShortcut) =>
  invoke<QuickSearchShortcutView>("set_quick_search_shortcut", { choice });
/** The same for a note from the clipboard (ADR 0017). */
export const setClipboardNoteShortcut = (choice: ClipboardNoteShortcut) =>
  invoke<ClipboardNoteShortcutView>("set_clipboard_note_shortcut", { choice });
/** The same for a note from a part of the screen (ADR 0066). */
export const setScreenClipShortcut = (choice: ScreenClipShortcut) =>
  invoke<ScreenClipShortcutView>("set_screen_clip_shortcut", { choice });
/** Starts the selection of a part of the screen. */
export const takeScreenClip = () => invoke<null>("take_screen_clip");
export const setInboxShortcut = (choice: InboxShortcut) =>
  invoke<InboxShortcutView>("set_inbox_shortcut", { choice });
/** Makes a private note the inbox or lets it go (ADR 0068). */
export const setNoteInbox = (folder: NoteFolder, id: string, inbox: boolean) =>
  invoke<boolean>("set_note_inbox", { folder, id, inbox });

/**
 * The rows of the quick search as the window keeps them: each field checked, a row that lacks
 * one left out, nothing else of the answer kept.
 */
export function parseQuickHits(value: unknown): QuickHit[] {
  const items = Array.isArray(value) ? value.filter(isRecord) : [];
  const rows: QuickHit[] = [];
  for (const item of items) {
    const {
      folderKey,
      id,
      title,
      project,
      excerpt,
      updatedAt,
      color,
      onDesktop,
      archived,
      shared,
    } = item;
    if (typeof folderKey !== "string" || typeof id !== "string" || typeof title !== "string") {
      continue;
    }
    if (!isNoteColor(color)) continue;
    rows.push({
      folderKey,
      id,
      title,
      project: typeof project === "string" ? project : null,
      excerpt: typeof excerpt === "string" ? excerpt : "",
      updatedAt: typeof updatedAt === "number" && Number.isFinite(updatedAt) ? updatedAt : null,
      color,
      onDesktop: onDesktop === true,
      archived: archived === true,
      shared: shared === true,
      ...(item.fromImage === true && { fromImage: true }),
      ...(typeof item.symbol === "string" && { symbol: item.symbol }),
    });
  }
  return rows;
}

/** The quick search's look (its window only). */
export const getSearchLook = () => invoke<SearchLook>("search_settings");
/** The hits of `query` in every scope, or the notes changed last for an empty one. */
export const quickSearch = (query: string) =>
  invoke<unknown>("quick_search", { query }).then(parseQuickHits);
/** Opens the note a row names and closes the search; once per search window. */
export const openSearchHit = (hit: Pick<QuickHit, "folderKey" | "id" | "shared">) =>
  invoke<null>("open_search_hit", { folderKey: hit.folderKey, id: hit.id, shared: hit.shared });
/** Closes the quick search. */
export const closeSearch = () => invoke<null>("close_search");
/** The state of the app's own updates (ADR 0014); rejects without a backend that knows them. */
export const getUpdateStatus = () => invoke<unknown>("update_status").then(parseUpdateView);
/**
 * "Third-party licenses" (ADR 0026): the text of THIRD_PARTY_NOTICES.md that the program ships,
 * read by the backend only on request; rejects with `notices-unreadable` when it cannot be read.
 */
export const getThirdPartyNotices = () =>
  invoke<unknown>("third_party_notices").then((text) => {
    if (typeof text !== "string") throw new Error("third_party_notices answered no text");
    return text;
  });
/**
 * What an import reads (ADR 0031): a folder of Markdown files the backend's folder dialog names,
 * Windows Sticky Notes' database at its usual place, or a `plum.sqlite` the backend's file dialog
 * names. The window never gives a path.
 */
export type ImportSource = "folder" | "sticky" | "stickyFile";
/**
 * "Import notes" (ADR 0029): the backend opens the folder dialog and answers what importing the
 * chosen folder into `folder` would do, `null` when the dialog was cancelled (`importFlow.ts`
 * reads the answer). Writes nothing. With another `source` (ADR 0031) it reads a copy of Sticky
 * Notes' database instead.
 */
export const importPreview = (folder: NoteFolder, source: ImportSource = "folder") =>
  invoke<unknown>("import_preview", { folder, source });
/** Imports the folder of the preview `token` names; answers what was made (`importFlow.ts`). */
export const importRun = (token: string) => invoke<unknown>("import_run", { token });
/**
 * `null`: stops the reading of the preview under way. A token: stops that run before its next
 * batch (what it made stays), or drops that prepared import when the dialog closes.
 */
export const importCancel = (token: string | null) => invoke<null>("import_cancel", { token });
/** Looks for an update now; answers the state after it (a failure is part of it). */
export const checkUpdate = () => invoke<unknown>("check_update").then(parseUpdateView);
/**
 * Installs the update found: every open note saves first, then the installer ends the app. It
 * answers only when nothing was installed, with a code of `UPDATE_ERRORS`.
 */
export const installUpdate = () => invoke<null>("install_update");
/** Switches the automatic update check on or off; answers the stored state. */
export const setUpdateChecks = (enabled: boolean) =>
  invoke<boolean>("set_update_checks", { enabled });
/** Every note's text in another size (ADR 0042); answers the size. */
export const setNoteTextSize = (size: number) => invoke<number>("set_note_text_size", { size });
export const setTrayLabels = (labels: TrayLabels) => invoke<null>("set_tray_labels", { labels });
export const setListSort = (sort: ListSort) => invoke<ListSort>("set_list_sort", { sort });
export const listSnippets = () => invoke<SnippetList>("list_snippets");
export const createSnippet = (key: string, text: string) =>
  invoke<Snippet>("create_snippet", { key, text });
export const updateSnippet = (id: string, key: string, text: string) =>
  invoke<Snippet>("update_snippet", { id, key, text });
export const deleteSnippet = (id: string) => invoke<null>("delete_snippet", { id });
export const restoreSnippet = (id: string) => invoke<Snippet>("restore_snippet", { id });
/** Puts a note away, or back with `null` (ADR 0074); answers what it had before. */
export const setNoteSnooze = (folder: NoteFolder, id: string, snooze: Snooze | null) =>
  invoke<Snooze | null>("set_note_snooze", { folder, id, snooze });
/** The person opened a note that is back. */
export const seeNoteSnooze = (folder: NoteFolder, id: string) =>
  invoke<null>("see_note_snooze", { folder, id });
export const cleanupScan = (folders: readonly NoteFolder[]) =>
  invoke<CleanupScan>("cleanup_scan", { folders });
export const cleanupCancel = () => invoke<null>("cleanup_cancel");
export const cleanupDelete = (
  notes: readonly { folder: NoteFolder; id: string; version: string }[],
) => invoke<(string | null)[]>("cleanup_delete", { notes });
export const listSavedSearches = () => invoke<SavedSearch[]>("list_saved_searches");
export const createSavedSearch = (name: string, query: string) =>
  invoke<SavedSearch>("create_saved_search", { name, query });
export const renameSavedSearch = (id: string, name: string) =>
  invoke<SavedSearch>("rename_saved_search", { id, name });
export const deleteSavedSearch = (id: string) => invoke<null>("delete_saved_search", { id });
/** "Undo" of a delete; the backend kept what was deleted. */
export const restoreSavedSearch = (id: string) =>
  invoke<SavedSearch>("restore_saved_search", { id });
export const listCategories = () => invoke<Category[]>("list_categories");
/** A new category at the end; without `color` in the next free one. */
export const createCategory = (name: string, color: NoteColor | null = null) =>
  invoke<Category>("create_category", { name, color });
/** A new name and or a new color (`null` keeps it). */
export const updateCategory = (id: string, name: string | null, color: NoteColor | null) =>
  invoke<Category>("update_category", { id, name, color });
/** Moves a category to `to`; answers all of them in their new order. */
export const moveCategory = (id: string, to: number) =>
  invoke<Category[]>("move_category", { id, to });
export const deleteCategory = (id: string) => invoke<DeletedCategory>("delete_category", { id });
export const restoreCategory = (deleted: DeletedCategory) =>
  invoke<Category>("restore_category", { deleted });
/** Files a note in a category or takes it out; answers the note's categories. */
export const setNoteCategory = (
  folder: NoteFolder,
  id: string,
  category: string,
  member: boolean,
) => invoke<string[]>("set_note_category", { folder, id, category, member });
/** Gives a note its symbol, or takes it away with `null` (ADR 0079); answers what it has now. */
export const setNoteSymbol = (folder: NoteFolder, id: string, symbol: string | null) =>
  invoke<string | null>("set_note_symbol", { folder, id, symbol });
/** Pins a note to the top of the list or lets it go; answers whether it is pinned. */
export const setNotePinned = (folder: NoteFolder, id: string, pinned: boolean) =>
  invoke<boolean>("set_note_pinned", { folder, id, pinned });
/**
 * Sets where the cards of several notes lie in the paper look, or forgets it with `null` (ADR 0039),
 * all of them or none; at most 5000 at once.
 */
export const setNoteCards = (
  cards: readonly { folder: NoteFolder; id: string; card: CardPlace | null }[],
) => invoke<null>("set_note_cards", { cards });
/** One note of an action on many; `color`: the color it gets, for a change of color. */
export interface NoteTarget {
  folder: NoteFolder;
  id: string;
  color?: NoteColor;
}

/** What an action on many notes does to them (`change_notes`, ADR 0055). */
export type BulkChange =
  | { kind: "color" }
  | { kind: "pin"; pinned: boolean }
  | { kind: "category"; category: string; member: boolean }
  | { kind: "archive"; archived: boolean }
  | { kind: "delete" }
  | { kind: "restore" };

/** The most notes one call takes (`MAX_BULK_NOTES` in the core). */
export const MAX_BULK_NOTES = 100;

/**
 * One action on several notes, with one write per file. Answers for each note, in the order given:
 * `null`, or the error code the command for that note alone would have failed with.
 */
export const changeNotes = (notes: readonly NoteTarget[], change: BulkChange) =>
  invoke<(string | null)[]>("change_notes", { notes, change });

/**
 * Moves a note into the archive or brings it back (ADR 0032); answers whether it is archived. A
 * note on the desktop is taken off it first.
 */
export const setNoteArchived = (folder: NoteFolder, id: string, archived: boolean) =>
  invoke<boolean>("set_note_archived", { folder, id, archived });

/** The note of `day` (`YYYY-MM-DD`, local) in General, `null` while there is none. */
export const findTodayNote = (day: string, title: string) =>
  invoke<TodayNote | null>("find_today_note", { day, title });
/** The note of `day`, made unless it exists already; `existed` says which. */
export const createTodayNote = (day: string, title: string) =>
  invoke<TodayCreated>("create_today_note", { day, title });
/** The branch the project folder has checked out, `null` without one (ADR 0027). */
export const projectBranch = (folder: NoteFolder) =>
  invoke<ProjectBranch | null>("project_branch", { folder });
/** The branch of the project folder with its note, `null` without a branch. */
export const findBranchNote = (folder: NoteFolder) =>
  invoke<BranchLookup | null>("find_branch_note", { folder });
/** The note of `branch` in the project, made unless it exists already; `existed` says which. */
export const createBranchNote = (folder: NoteFolder, branch: string) =>
  invoke<BranchCreated>("create_branch_note", { folder, branch });
export const listTemplates = () => invoke<Template[]>("list_templates");
/** A note's saved text as a new template named after its title. */
export const saveTemplate = (folder: NoteFolder, id: string) =>
  invoke<Template>("save_template", { folder, id });
export const renameTemplate = (id: string, name: string) =>
  invoke<Template>("rename_template", { id, name });
export const deleteTemplate = (id: string) => invoke<DeletedTemplate>("delete_template", { id });
/** "Undo" of a delete in this run, by the template's ID. */
export const restoreTemplate = (id: string) => invoke<Template>("restore_template", { id });
/** A note's earlier versions with its text now (ADR 0019). */
export const listVersions = (folder: NoteFolder, id: string) =>
  invoke<NoteVersions>("list_versions", { folder, id });
/** One earlier version's text, for its read-only preview. */
export const readVersion = (folder: NoteFolder, id: string, version: string) =>
  invoke<string>("read_version", { folder, id, version });
/**
 * Brings an earlier version back, only while the note is still at `expected` (the version the
 * page showed); the text before it is kept as a version first. Answers the note afterwards.
 */
export const restoreVersion = (folder: NoteFolder, id: string, version: string, expected: string) =>
  invoke<OpenedNote>("restore_version", { folder, id, version, expected });
/** Removes every earlier version of every note; answers how many went. */
export const deleteVersions = () => invoke<number>("delete_versions");
/** How many earlier versions are kept and their size. */
export const versionsSummary = () => invoke<VersionsSummary>("versions_summary");
/** Switches keeping earlier versions on or off; answers the stored state. */
export const setKeepVersions = (enabled: boolean) =>
  invoke<boolean>("set_keep_versions", { enabled });
/** A sticky note asks the notes area to show its earlier versions. */
export const showVersions = () => invoke<null>("show_versions");
/**
 * "Print" in a sticky note (ADR 0037): the notes area opens the print dialog for it, as a sticky
 * window is too small for the dialog. The backend takes the note from the window.
 */
export const printSticky = () => invoke<null>("print_sticky");
/** Whether Hangar is installed (ADR 0013); "Send to Hangar" is offered only then. */
export const hangarInstalled = () =>
  invoke<unknown>("hangar_installed").then((value) => value === true);
/** The agent sessions running in Hangar, active ones first, or why there is no list. */
export const hangarSessions = () => invoke<unknown>("hangar_sessions").then(parseHangarSessions);
/** Sends a note's saved text to a session in Hangar, where it waits as a card. */
export const sendNoteToHangar = (folder: NoteFolder, id: string, session: number) =>
  invoke<unknown>("send_note_to_hangar", { folder, id, session }).then(parseHangarSendResult);
/** The same from a sticky note; the backend knows the note by the window. */
export const sendStickyToHangar = (session: number) =>
  invoke<unknown>("send_sticky_to_hangar", { session }).then(parseHangarSendResult);
/** The notes waiting in Hangar (a sticky note learns of its own only). */
export const hangarWaiting = () => invoke<unknown>("hangar_waiting").then(parseHangarWaiting);
/**
 * The notes whose sticky note is hidden now because another project is active in Hangar
 * (ADR 0028), for the notes area; the same shape as the waiting notes.
 */
export const hiddenStickies = (): Promise<HiddenSticky[]> =>
  invoke<unknown>("hidden_stickies").then(parseHiddenStickies);
export const windowReady = () => invoke<null>("window_ready");
/** An editor's answer to a delete or flush request: whether everything typed is on disk. */
export const noteFlushed = (saved: boolean) => invoke<null>("note_flushed", { saved });

function onSignal(event: string, handler: () => void): Promise<UnlistenFn> {
  return listen(event, () => {
    handler();
  });
}

export const onNotesChanged = (handler: () => void) => onSignal(NOTES_CHANGED_EVENT, handler);
export const onHubRequests = (handler: () => void) => onSignal(HUB_REQUESTS_EVENT, handler);
/** Text was appended to the inbox note `title`; `new` says why it was made just now. */
export interface InboxAppended {
  title: string;
  new: "nonechosen" | "archived" | "full" | null;
}
export const onInboxAppended = (handler: (said: InboxAppended) => void) =>
  listen<InboxAppended>("inbox-appended", ({ payload }) => {
    handler(payload);
  });
export const onHangarSessionsChanged = (handler: () => void) =>
  onSignal(HANGAR_SESSIONS_CHANGED_EVENT, handler);
export const onHangarWaitingChanged = (handler: () => void) =>
  onSignal(HANGAR_WAITING_CHANGED_EVENT, handler);
export const onStickyHiddenChanged = (handler: () => void) =>
  onSignal(STICKY_HIDDEN_CHANGED_EVENT, handler);

/** The settings changed: the event carries nothing, each window reads its own view again. */
export const onSettingsChanged = (handler: () => void) => onSignal(SETTINGS_CHANGED_EVENT, handler);

export function onUpdateChanged(handler: (view: UpdateView) => void): Promise<UnlistenFn> {
  return listen<unknown>(UPDATE_CHANGED_EVENT, (event) => {
    handler(parseUpdateView(event.payload));
  });
}

export const onDriveSyncChanged = (handler: () => void) =>
  onSignal(DRIVE_SYNC_CHANGED_EVENT, handler);

/** No note came of a screen selection (ADR 0066); the payload is the error's code. */
export function onScreenClipFailed(handler: (code: unknown) => void): Promise<UnlistenFn> {
  return listen<unknown>(
    "screen-clip-failed",
    (event) => {
      handler(event.payload);
    },
    { target: "hub" },
  );
}

/** An import's progress (ADR 0029); the notes area reads the payload (`importFlow.ts`). */
export function onImportProgress(handler: (payload: unknown) => void): Promise<UnlistenFn> {
  return listen<unknown>(
    IMPORT_PROGRESS_EVENT,
    (event) => {
      handler(event.payload);
    },
    { target: "hub" },
  );
}

// Requests to one window are sent with `emit_to` its label. A plain `listen` hears events to
// every target, so each of these listens for its own window's label only: otherwise closing or
// deleting one note would reach every open note.
function listenTo(event: string, label: string, handler: () => void): Promise<UnlistenFn> {
  return listen(
    event,
    () => {
      handler();
    },
    { target: label },
  );
}

export const onCloseRequested = (label: string, handler: () => void) =>
  listenTo(CLOSE_REQUESTED_EVENT, label, handler);
export const onDeleteRequested = (label: string, handler: () => void) =>
  listenTo(DELETE_REQUESTED_EVENT, label, handler);
export const onFlushRequested = (label: string, handler: () => void) =>
  listenTo(FLUSH_REQUESTED_EVENT, label, handler);
export const onChangedOutside = (label: string, handler: () => void) =>
  listenTo(CHANGED_OUTSIDE_EVENT, label, handler);

/** The calling window's tabs, their titles or colors, or its "keep on top" changed. */
export function onTabsChanged(label: string, handler: () => void): Promise<UnlistenFn> {
  return listen(
    TABS_CHANGED_EVENT,
    () => {
      handler();
    },
    { target: label },
  );
}

/** The notes area made this window's note show always (ADR 0052). */
export function onRuleCleared(label: string, handler: () => void): Promise<UnlistenFn> {
  return listen(
    "note-rule-cleared",
    () => {
      handler();
    },
    { target: label },
  );
}

export function onLookChanged(
  label: string,
  handler: (look: { color: NoteColor }) => void,
): Promise<UnlistenFn> {
  return listen<{ color: NoteColor }>(
    LOOK_CHANGED_EVENT,
    (event) => {
      handler(event.payload);
    },
    { target: label },
  );
}

/** UTF-8 size of a text, as the backend counts it. */
export function utf8Bytes(text: string): number {
  return new TextEncoder().encode(text).length;
}

// ---- Dictation (ADR 0049; src-tauri/src/dictation) ----------------------------------------------
// Each command acts for the calling window: it ends, drops and reads its own recording only.

export const dictationPrefs = () => invoke<DictationPrefs>("dictation_prefs");
export const setDictationPrefs = (prefs: DictationPrefs) =>
  invoke<DictationPrefs>("set_dictation_prefs", { prefs });
export const startDictation = () => invoke<number>("dictation_start");
export const stopDictation = () => invoke<null>("dictation_stop");
export const cancelDictation = () => invoke<null>("dictation_cancel");
export const takeDictation = () => invoke<DictationOutcome[]>("dictation_take");
export const dictationStatus = (model: DictationModel) =>
  invoke<DictationStatus>("dictation_status", { model });
export const installDictationModel = (model: DictationModel) =>
  invoke<null>("dictation_install_model", { model });
/** Gives up the running download (the notes area only). */
export const cancelDictationInstall = () => invoke<null>("dictation_cancel_install");
export const removeDictationModel = (model: DictationModel) =>
  invoke<null>("dictation_remove_model", { model });

export const onDictationPrefs = (handler: () => void) =>
  onSignal("dictation-prefs-changed", handler);
export const onDictationStatus = (handler: () => void) => onSignal("dictation-status", handler);

// ---- Splitting and merging notes (ADR 0075) ----------------------------------------------------

export interface SplitResult {
  /** The new note, beside the old one. */
  id: string;
  title: string;
  /** Names this split for `undoRestructure`. */
  undo: number;
}

export interface MergeResult {
  path: string | null;
  id: string;
  title: string;
  /** Sources that went into the trash. */
  trashed: number;
  /** Sources that stayed as they were: their text is there twice now. */
  kept: number;
  /** Notes whose links to a source could not be rewritten. */
  skipped: number;
  undo: number;
}

/**
 * Moves `moved` out of a note into a new note with a link in its place. `before`, `moved` and
 * `after` are the whole text at version `expected`, else the answer is `changed`.
 */
export function splitNote(request: {
  folder: NoteFolder;
  id: string;
  expected: string;
  before: string;
  moved: string;
  after: string;
  title: string;
  fallback: string;
}): Promise<SplitResult> {
  return invoke("split_note", request);
}

export function mergeNotes(
  sources: readonly { folder: NoteFolder; id: string }[],
  title: string,
  fallback: string,
): Promise<MergeResult> {
  return invoke("merge_notes", { sources, title, fallback });
}

/** Takes a split or a merge back; `changed` when a note was written since, then nothing is. */
export function undoRestructure(undo: number): Promise<number> {
  return invoke("undo_restructure", { undo });
}

export function ignoreLinkTitle(title: string): Promise<void> {
  return invoke("ignore_link_title", { title });
}

export function resetIgnoredLinks(): Promise<void> {
  return invoke("reset_ignored_links");
}
