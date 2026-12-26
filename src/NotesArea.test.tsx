// @vitest-environment happy-dom
import { EditorView } from "@codemirror/view";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { seeded, slowDisk, timesIn } from "./appendDisk";
import { ENDED_BEFORE } from "./compositionTesting";
import type {
  BulkChange,
  DriveSyncView,
  HubRequest,
  NoteFolder,
  NoteRow,
  NoteTarget,
  OpenedNote,
  InboxAppended,
  OpenTasks,
  Status,
  UpdateView,
} from "./api";
import type { SettingsSection } from "./settingsSections";
import type { AppSettings } from "./appSettings";
import type { CardPlace } from "./cardLayout";
import { NOTE_TONES } from "./colors";
import { DICTATION_OFF } from "./dictation";
import type { EditorOptions, NoteEditor } from "./editor";
import { HANGAR_MIN_WIDTH, type Look } from "./looks";
import type { Notice } from "./NoticeSlot";
import { useCardPlaces } from "./useCardPlaces";
import { PROGRESS_DELAY_MS } from "./useSelection";
import { versionStamp } from "./versions";
import { createTranslator, I18nContext } from "./i18n";
import {
  currentPlatform,
  dictationKeyName,
  matchFocusShortcut,
  matchHubShortcut,
  matchLevelShortcut,
  matchFindShortcut,
  matchPaletteShortcut,
  matchPrintShortcut,
  matchSidebarShortcut,
  newNoteShortcutLabel,
  quickSearchShortcutLabel,
} from "./shortcuts";

const A = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
const B = "0b7f6a0e-3c1d-4c5e-9a8b-1f2e3d4c5b6a";
const GENERAL = { path: null };

function row(id: string, title: string, color: NoteRow["color"], extra: Partial<NoteRow> = {}) {
  return {
    folderKey: "general",
    path: null,
    id,
    title,
    updatedAt: 1,
    order: 0,
    color,
    onDesktop: false,
    preview: `${title}\n- [x] eins\n- [ ] zwei`,
    ...extra,
  } satisfies NoteRow;
}

function opened(id: string, title: string, extra: Partial<OpenedNote> = {}): OpenedNote {
  return {
    folderKey: "general",
    path: null,
    id,
    title,
    text: `${title}\nText`,
    color: "lemon",
    onDesktop: false,
    onTop: false,
    autoTitled: false,
    version: `v-${id}`,
    ...extra,
  };
}

const writable: Status = { access: { state: "writable" }, rootKind: "development", project: null };

const api = vi.hoisted(() => ({
  exportNote: vi.fn(),
  handlers: new Map<string, () => void>(),
  inbox: new Set<(said: InboxAppended) => void>(),
  getStatus: vi.fn(),
  takeHubRequests: vi.fn(),
  rememberHub: vi.fn<(memory: string) => Promise<null>>(() => Promise.resolve(null)),
  listNoteFolders: vi.fn(),
  listNotes: vi.fn(),
  readNote: vi.fn(),
  readNoteImage: vi.fn(),
  readNoteFile: vi.fn(),
  openNoteFile: vi.fn(),
  writeNote: vi.fn(),
  createNote: vi.fn(),
  renameNote: vi.fn(),
  deleteNote: vi.fn(),
  deleteEmptyNote: vi.fn(),
  fromDesktop: vi.fn(),
  toDesktop: vi.fn(),
  attachTab: vi.fn(),
  noteFlushed: vi.fn(),
  setHubOnTop: vi.fn(),
  arrangeStickies: vi.fn(),
  copyText: vi.fn(),
  restoreNote: vi.fn(),
  changeNotes: vi.fn<(notes: readonly NoteTarget[], change: BulkChange) => Promise<unknown[]>>(),
  setSettings: vi.fn(),
  setAutostart: vi.fn(),
  setNewNoteShortcut: vi.fn(),
  setQuickSearchShortcut: vi.fn(),
  setClipboardNoteShortcut: vi.fn(),
  setSidebarOpen: vi.fn(),
  setCardMode: vi.fn(),
  setSidebarWidth: vi.fn(),
  setListWidth: vi.fn(),
  setLastProject: vi.fn(),
  getDriveSyncStatus: vi.fn(),
  listCategories: vi.fn(),
  createCategory: vi.fn(),
  updateCategory: vi.fn(),
  moveCategory: vi.fn(),
  deleteCategory: vi.fn(),
  restoreCategory: vi.fn(),
  setNoteCategory: vi.fn(),
  getFamilyApps: vi.fn(),
  openFamilyApp: vi.fn(),
  openFamilyPage: vi.fn(),
  getUpdateStatus: vi.fn(),
  checkUpdate: vi.fn(),
  installUpdate: vi.fn(),
  setUpdateChecks: vi.fn(),
  getThirdPartyNotices: vi.fn<() => Promise<string>>(),
  setNotePinned: vi.fn(),
  setNoteInbox: vi.fn(() => Promise.resolve(true)),
  setNoteSymbol: vi.fn<(...args: unknown[]) => Promise<string | null>>(),
  readNoteThumbnail: vi.fn<(...args: unknown[]) => Promise<unknown>>(),
  setNoteCards:
    vi.fn<
      (
        cards: readonly { folder: NoteFolder; id: string; card: CardPlace | null }[],
      ) => Promise<null>
    >(),
  setNoteColor: vi.fn(),
  addOwnColor: vi.fn(),
  updateOwnColor: vi.fn(),
  removeOwnColor: vi.fn(),
  setNoteTextSize: vi.fn(),
  listArchive: vi.fn(),
  setNoteArchived: vi.fn(),
  setNoteSnooze: vi.fn(),
  seeNoteSnooze: vi.fn(),
  listTrash: vi.fn(),
  findTodayNote: vi.fn<(day: string, title: string) => Promise<unknown>>(),
  createTodayNote: vi.fn(),
  projectBranch: vi.fn(),
  findBranchNote: vi.fn(),
  createBranchNote: vi.fn(),
  listTemplates: vi.fn(),
  saveTemplate: vi.fn(),
  noteTitles: vi.fn(),
  noteBacklinks: vi.fn(),
  openTasks: vi.fn(),
  notesWithOpenTasks: vi.fn(),
  setTaskDone: vi.fn(),
  createLinkedNote: vi.fn(),
  hangarInstalled: vi.fn(),
  hangarSessions: vi.fn(),
  sendNoteToHangar: vi.fn(),
  hangarWaiting: vi.fn(),
  hiddenStickies: vi.fn(),
  showNoteAlways: vi.fn(() => Promise.resolve(null)),
  listVersions: vi.fn(),
  readVersion: vi.fn(),
  restoreVersion: vi.fn(),
  setListSort: vi.fn(),
  listSavedSearches: vi.fn(),
  createSavedSearch: vi.fn(),
  renameSavedSearch: vi.fn(),
  deleteSavedSearch: vi.fn(),
  restoreSavedSearch: vi.fn(),
}));

/** Every tint asked for, to see which rows were drawn again. */
const tints = vi.hoisted((): string[] => []);
vi.mock("./colors", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./colors")>();
  return {
    ...actual,
    noteTone: (...args: Parameters<typeof actual.noteTone>) => {
      tints.push(args[0]);
      return actual.noteTone(...args);
    },
  };
});

/** A build that does not update itself, as most tests have it. */
const NO_UPDATE_VIEW: UpdateView = { enabled: false, current: "", phase: "idle" };

/** The handler the notes area gave for the `update-changed` event. */
const updates = vi.hoisted((): { handler: ((view: UpdateView) => void) | null } => ({
  handler: null,
}));

/** The handler the notes area gave for the `drive-sync-changed` event. */
const drive = vi.hoisted((): { handler: (() => void) | null } => ({
  handler: null,
}));

/** The sync changed: the event says so, and the window asks for its view again. */
function driveChanged(view: DriveSyncView) {
  api.getDriveSyncStatus.mockResolvedValue(view);
  drive.handler?.();
}

/**
 * `change_notes` as the backend answers it, told to the single commands' mocks: what one of them
 * refuses is that note's answer, and read only is every further note's.
 */
async function changeOneByOne(
  notes: readonly NoteTarget[],
  change: BulkChange,
): Promise<unknown[]> {
  const answers: unknown[] = [];
  const one = ({ folder, id, color }: NoteTarget): unknown => {
    switch (change.kind) {
      case "color":
        return api.setNoteColor(folder, id, color);
      case "pin":
        return api.setNotePinned(folder, id, change.pinned);
      case "category":
        return api.setNoteCategory(folder, id, change.category, change.member);
      case "archive":
        return api.setNoteArchived(folder, id, change.archived);
      case "delete":
        return api.deleteNote(folder, id);
      case "restore":
        return api.restoreNote(folder, id);
    }
  };
  for (const note of notes) {
    if (answers.includes("read-only")) {
      answers.push("read-only");
      continue;
    }
    try {
      await one(note);
      answers.push(null);
    } catch (error) {
      answers.push(error);
    }
  }
  return answers;
}

// The real error codes and their helpers (errors.ts reads them); the commands are mocked.
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  MAX_NOTE_BYTES: 1024 * 1024,
  utf8Bytes: (text: string) => new TextEncoder().encode(text).length,
  isNotSaved: (error: unknown) => error === "not-saved",
  isReadOnly: (error: unknown) => error === "read-only",
  getStatus: api.getStatus,
  takeHubRequests: api.takeHubRequests,
  rememberHub: api.rememberHub,
  hubMemory: vi.fn(() => Promise.resolve(null)),
  listNoteFolders: api.listNoteFolders,
  listNotes: api.listNotes,
  setListSort: api.setListSort,
  listSavedSearches: api.listSavedSearches,
  createSavedSearch: api.createSavedSearch,
  renameSavedSearch: api.renameSavedSearch,
  deleteSavedSearch: api.deleteSavedSearch,
  restoreSavedSearch: api.restoreSavedSearch,
  searchNotes: vi.fn(() => Promise.resolve([])),
  readNote: api.readNote,
  readNoteImage: api.readNoteImage,
  readNoteFile: api.readNoteFile,
  openNoteFile: api.openNoteFile,
  writeNote: api.writeNote,
  createNote: api.createNote,
  renameNote: api.renameNote,
  deleteNote: api.deleteNote,
  changeNotes: api.changeNotes,
  deleteEmptyNote: api.deleteEmptyNote,
  restoreNote: api.restoreNote,
  listTrash: api.listTrash,
  setNoteColor: api.setNoteColor,
  addOwnColor: api.addOwnColor,
  updateOwnColor: api.updateOwnColor,
  removeOwnColor: api.removeOwnColor,
  setNoteTextSize: api.setNoteTextSize,
  toDesktop: api.toDesktop,
  attachTab: api.attachTab,
  fromDesktop: api.fromDesktop,
  copyNote: vi.fn(),
  exportNote: api.exportNote,
  revealNote: vi.fn(),
  revealNotesFolder: vi.fn(),
  noteFlushed: api.noteFlushed,
  onScreenClipFailed: vi.fn(() => Promise.resolve(() => undefined)),
  onInboxAppended: vi.fn((handler: (said: InboxAppended) => void) => {
    api.inbox.add(handler);
    return Promise.resolve(() => undefined);
  }),
  onNotesChanged: vi.fn((handler: () => void) => {
    api.handlers.set("notes-changed", handler);
    return Promise.resolve(() => undefined);
  }),
  onHubRequests: vi.fn((handler: () => void) => {
    api.handlers.set("hub-requests", handler);
    return Promise.resolve(() => undefined);
  }),
  onFlushRequested: vi.fn((label: string, handler: () => void) => {
    api.handlers.set(`flush:${label}`, handler);
    return Promise.resolve(() => undefined);
  }),
  windowReady: vi.fn(() => Promise.resolve(null)),
  setSettings: api.setSettings,
  setAutostart: api.setAutostart,
  setNewNoteShortcut: api.setNewNoteShortcut,
  setQuickSearchShortcut: api.setQuickSearchShortcut,
  setClipboardNoteShortcut: api.setClipboardNoteShortcut,
  setHubOnTop: api.setHubOnTop,
  arrangeStickies: api.arrangeStickies,
  setSidebarOpen: api.setSidebarOpen,
  setCardMode: api.setCardMode,
  setSidebarWidth: api.setSidebarWidth,
  setListWidth: api.setListWidth,
  setLastProject: api.setLastProject,
  getDriveSyncStatus: api.getDriveSyncStatus,
  listCategories: api.listCategories,
  createCategory: api.createCategory,
  updateCategory: api.updateCategory,
  moveCategory: api.moveCategory,
  deleteCategory: api.deleteCategory,
  restoreCategory: api.restoreCategory,
  setNoteCategory: api.setNoteCategory,
  getFamilyApps: api.getFamilyApps,
  openFamilyApp: api.openFamilyApp,
  openFamilyPage: api.openFamilyPage,
  getUpdateStatus: api.getUpdateStatus,
  checkUpdate: api.checkUpdate,
  installUpdate: api.installUpdate,
  setUpdateChecks: api.setUpdateChecks,
  getThirdPartyNotices: api.getThirdPartyNotices,
  setNotePinned: api.setNotePinned,
  setNoteInbox: api.setNoteInbox,
  setNoteSymbol: api.setNoteSymbol,
  readNoteThumbnail: api.readNoteThumbnail,
  setNoteCards: api.setNoteCards,
  listArchive: api.listArchive,
  setNoteArchived: api.setNoteArchived,
  setNoteSnooze: api.setNoteSnooze,
  seeNoteSnooze: api.seeNoteSnooze,
  findTodayNote: api.findTodayNote,
  createTodayNote: api.createTodayNote,
  projectBranch: api.projectBranch,
  findBranchNote: api.findBranchNote,
  createBranchNote: api.createBranchNote,
  listTemplates: api.listTemplates,
  saveTemplate: api.saveTemplate,
  noteTitles: api.noteTitles,
  noteBacklinks: api.noteBacklinks,
  openTasks: api.openTasks,
  notesWithOpenTasks: api.notesWithOpenTasks,
  setTaskDone: api.setTaskDone,
  createLinkedNote: api.createLinkedNote,
  hangarInstalled: api.hangarInstalled,
  hangarSessions: api.hangarSessions,
  sendNoteToHangar: api.sendNoteToHangar,
  hangarWaiting: api.hangarWaiting,
  hiddenStickies: api.hiddenStickies,
  showNoteAlways: api.showNoteAlways,
  onStickyHiddenChanged: vi.fn((handler: () => void) => {
    api.handlers.set("sticky-hidden-changed", handler);
    return Promise.resolve(() => undefined);
  }),
  onHangarSessionsChanged: vi.fn((handler: () => void) => {
    api.handlers.set("hangar-sessions-changed", handler);
    return Promise.resolve(() => undefined);
  }),
  onHangarWaitingChanged: vi.fn((handler: () => void) => {
    api.handlers.set("hangar-waiting-changed", handler);
    return Promise.resolve(() => undefined);
  }),
  listVersions: api.listVersions,
  readVersion: api.readVersion,
  restoreVersion: api.restoreVersion,
  onUpdateChanged: vi.fn((handler: (view: UpdateView) => void) => {
    updates.handler = handler;
    return Promise.resolve(() => undefined);
  }),
  onDriveSyncChanged: vi.fn((handler: () => void) => {
    drive.handler = handler;
    return Promise.resolve(() => undefined);
  }),
  ...(await import("./dictationTestMic")).microphone,
}));

vi.mock("./clipboard", () => ({ copyText: api.copyText }));

/** The commands of the shared project notes (ADR 0021): a folder without Git unless a test says. */
const shared = vi.hoisted(() => {
  /** The notes area's listener of `shared-changed`, once it listens. */
  const changed: { handler: ((folderKey: string) => void) | null } = { handler: null };
  /** The notes area's listener of `team-changed`, once it listens. */
  const team: { handler: (() => void) | null } = { handler: null };
  return {
    sharedStatus: vi.fn(),
    sharedTeamOverview: vi.fn(),
    sharedTeamLevel: vi.fn(),
    sharedPrepare: vi.fn(),
    sharedCancel: vi.fn(),
    sharedCopyCode: vi.fn(),
    sharedSaveCode: vi.fn(),
    sharedEnable: vi.fn(),
    sharedAccept: vi.fn(),
    sharedUnlock: vi.fn(),
    sharedList: vi.fn(),
    sharedRead: vi.fn(),
    sharedCreate: vi.fn(),
    sharedSave: vi.fn(),
    sharedRename: vi.fn(),
    sharedDelete: vi.fn(),
    sharedTrash: vi.fn(),
    sharedRestore: vi.fn(),
    sharedMoveIn: vi.fn(),
    sharedMoveOut: vi.fn(),
    sharedSetColor: vi.fn(),
    sharedSearch: vi.fn(),
    sharedToDesktop: vi.fn(),
    sendSharedToHangar: vi.fn(),
    sharedVersions: vi.fn(),
    sharedReadVersion: vi.fn(),
    sharedRestoreVersion: vi.fn(),
    changed,
    onSharedChanged: vi.fn(),
    team,
    onTeamChanged: vi.fn(),
  };
});

vi.mock("./sharedApi", () => shared);

/** The commands of the locked notes (ADR 0053): none answer unless a test puts a backend here. */
const lockedNotes = vi.hoisted((): { backend: Record<string, unknown> | null } => ({
  backend: null,
}));

vi.mock("./lockedApi", async (importOriginal) => {
  const real: Record<string, unknown> = {
    ...(await importOriginal<typeof import("./lockedApi")>()),
  };
  const command = (name: string, own: unknown) =>
    typeof own !== "function"
      ? own
      : (...given: unknown[]): unknown => {
          const stand = lockedNotes.backend?.[name];
          return Reflect.apply(typeof stand === "function" ? stand : own, undefined, given);
        };
  return Object.fromEntries(Object.entries(real).map(([name, own]) => [name, command(name, own)]));
});

const editor = vi.hoisted(
  (): {
    options: EditorOptions | null;
    text: string;
    revealed: number | null;
    /** What `toggleTask` answers: the next date of a repeating task. */
    next: string | null;
    /** Every `format` call, with the element of the editor it went to. */
    formatted: { parent: HTMLElement; format: unknown }[];
    /** Every `edit` call (undo, redo, select all). */
    edits: unknown[];
    /** The pasted image on its way, as the real editor answers it. */
    pending: Promise<void> | null;
    /** What was dictated, each with the note's text it went into. */
    spoken: string[];
    /** Every call of the search, with the element of the editor it went to. */
    found: { parent: HTMLElement; action: string }[];
    /** The real editor, for the tests that need it in place of the stand-in. */
    real: ((parent: HTMLElement, options: EditorOptions) => NoteEditor) | null;
    /** Whether a text that Ctrl+K can link is selected. */
    selected: boolean;
    /** The switch for the line numbers, as the area asked for it. */
    numbers: (on: boolean) => void;
  } => ({
    options: null,
    real: null,
    text: "",
    revealed: null,
    next: null,
    formatted: [],
    edits: [],
    pending: null,
    spoken: [],
    found: [],
    selected: false,
    numbers: vi.fn(),
  }),
);

vi.mock("./chatApi", async () => (await import("./chatTesting")).waitingChat);
// "Ask your notes" (ADR 0070) with a model on this computer.
const asking = vi.hoisted(() => ({
  prepare: vi.fn(),
  exclude: vi.fn(),
  start: vi.fn(),
  reset: vi.fn(() => Promise.resolve()),
  next: vi.fn(),
  cancel: vi.fn(() => Promise.resolve()),
  consent: vi.fn(() => Promise.resolve()),
}));
vi.mock("./askApi", () => ({ askBackend: asking }));
vi.mock("./editor", () => ({
  createNoteEditor: (parent: HTMLElement, options: EditorOptions) => {
    if (editor.real !== null) return editor.real(parent, options);
    editor.options = options;
    const content = document.createElement("div");
    content.className = "cm-content";
    content.tabIndex = 0;
    parent.append(content);
    return {
      ...chatStandIn,
      focus: () => {
        content.focus();
      },
      format: (format: unknown) => {
        editor.formatted.push({ parent, format });
      },
      find: (action: string) => {
        editor.found.push({ parent, action });
      },
      load: (text: string) => {
        editor.text = text;
        content.textContent = text;
      },
      update: (text: string) => {
        editor.text = text;
        content.textContent = text;
      },
      toggleTask: vi.fn(() => editor.next),
      setReadOnly: vi.fn(),
      setLineNumbers: editor.numbers,
      linksSelection: () => editor.selected,
      pendingImages: () => editor.pending,
      dictate: (text: string) => {
        editor.text = `${editor.text}${text}`;
        editor.spoken.push(editor.text);
        options.onChange(editor.text);
        return true;
      },
      refreshLinks: vi.fn(),
      suggestLinks: vi.fn(),
      revealLine: (line: number) => {
        editor.revealed = line;
      },
      edit: (command: unknown) => {
        editor.edits.push(command);
      },
      // As the real editor: every ticked box unticked in one change.
      untickAll: () => {
        const next = editor.text.replace(/\[[xX]\]/g, "[ ]");
        const count = (editor.text.match(/\[[xX]\]/g) ?? []).length;
        if (count === 0) return 0;
        editor.text = next;
        options.onChange(next);
        return count;
      },
      destroy: () => {
        content.remove();
      },
    };
  },
}));

const { askChat, chatStandIn } = await import("./chatTesting");
const { NotesArea } = await import("./NotesArea");
const { forgetDictation, heard, speak } = await import("./dictationTesting");
const { dictation } = await import("./useDictation");
const { BACKLINKS_DELAY_MS, forgetSession } = await import("./useNotesArea");
const { restoreSession } = await import("./hubSession");
const { hubMemory, searchNotes } = await import("./api");
const { fakeBackend } = await import("./lockedFake.testing");

const t = createTranslator("de");
const baseApp: AppSettings = {
  settings: {
    language: "de",
    theme: "light",
    newNoteColor: "mint",
    colorNames: { sky: "Arbeit" },
    look: "hangar",
    autostart: false,
  },
  ready: true,
  theme: "light",
  look: "hangar",
  language: "de",
  t,
  applySaved: () => undefined,
  applyAutostart: () => undefined,
  applyShortcut: () => undefined,
  applyUpdateChecks: () => undefined,
  applyKeepVersions: () => undefined,
  applyLockedMinutes: () => undefined,
  applyTextSize: () => undefined,
};

let app: AppSettings = baseApp;
/** Stored settings beyond the defaults for the next render (sidebar, last project). */
let stored: Partial<NonNullable<AppSettings["settings"]>> = {};
let root: Root;
let container: HTMLDivElement;

/** The app settings with another look, as the backend's settings-changed event brings them. */
function withLook(look: Look): AppSettings {
  return {
    ...baseApp,
    look,
    settings: baseApp.settings === null ? null : { ...baseApp.settings, ...stored, look },
  };
}

async function settle() {
  await act(async () => {
    for (let i = 0; i < 10; i++) await Promise.resolve();
  });
}

/**
 * What a test window shows: a look, or "hangarNarrow", the hangar look in a window where its two
 * columns do not fit beside the sidebar (its narrow layout, list and note still side by side).
 */
type Variant = Look | "hangarNarrow";

/** A window width where hangar shows its narrow layout beside a sidebar of the default width. */
const NARROW_HANGAR_WIDTH = HANGAR_MIN_WIDTH - 4;
/** jsdom's own window width, where hangar shows its two columns. */
const WIDE_WIDTH = 1024;
let windowWidth = WIDE_WIDTH;

/** `extra`: app settings beyond the look, such as the shown theme. */
async function render(variant: Variant = "hangarNarrow", extra: Partial<AppSettings> = {}) {
  windowWidth = variant === "hangarNarrow" ? NARROW_HANGAR_WIDTH : WIDE_WIDTH;
  app = { ...withLook(variant === "hangarNarrow" ? "hangar" : variant), ...extra };
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <NotesArea app={app} />
      </I18nContext.Provider>,
    );
    await Promise.resolve();
  });
  await settle();
}

/** The same window with another look: the hook keeps its state, the layout changes. */
async function rerender(look: Look) {
  app = withLook(look);
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <NotesArea app={app} />
      </I18nContext.Provider>,
    );
    await Promise.resolve();
  });
  await settle();
}

/** The settings, opened from the sidebar, with one of their sections chosen. */
async function openSettings(section: SettingsSection) {
  await click(navItem(t("notes.settings")));
  await click(settingsTab(section));
}

function settingsTab(section: SettingsSection): HTMLButtonElement {
  const tab = container.querySelector<HTMLButtonElement>(`[data-section="${section}"]`);
  if (!tab) throw new Error(`no section ${section}`);
  return tab;
}

/** Waits for the frame callbacks (focus moves) to run. */
async function frames() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 40));
  });
  await settle();
}

function titles(): string[] {
  return Array.from(container.querySelectorAll(".note-row-title")).map((e) => e.textContent);
}

/** A menu item by its visible label (counts and check marks aside). */
function menuItem(label: string): HTMLButtonElement {
  const found = Array.from(
    container.ownerDocument.querySelectorAll<HTMLButtonElement>(".popup-menu button"),
  ).find(
    (element) =>
      element.querySelector(".menu-label")?.textContent === label ||
      element.getAttribute("aria-label") === label,
  );
  if (!found) throw new Error(`menu item ${label} missing`);
  return found;
}

/** An entry of the sidebar by its visible name (the count aside). */
function navItem(label: string): HTMLButtonElement {
  const found = Array.from(container.querySelectorAll<HTMLButtonElement>(".nav button")).find(
    // The bottom row's icon buttons carry their name as their label only.
    (element) =>
      (element.querySelector(".nav-label")?.textContent ?? element.getAttribute("aria-label")) ===
      label,
  );
  if (!found) throw new Error(`sidebar entry ${label} missing`);
  return found;
}

/** A color's name and count as its dot tells them, without the filter's state. */
function colorTold(dot: Element): string {
  return (dot.getAttribute("title") ?? "").split("\n")[0] ?? "";
}

/** A color of the sidebar's row of dots by its name. */
function navColor(name: string): HTMLButtonElement {
  const found = Array.from(container.querySelectorAll<HTMLButtonElement>(".nav-color")).find(
    (element) => colorTold(element).startsWith(`${name},`),
  );
  if (!found) throw new Error(`color ${name} missing`);
  return found;
}

/** The app menu's button (the three lines at the top of the sidebar). */
function menuButton(): HTMLButtonElement {
  const found = container.querySelector<HTMLButtonElement>(".nav-head .menu-button");
  if (!found) throw new Error("app menu button missing");
  return found;
}

/** An entry of the open app menu (any level) by its name. */
function appMenuItem(label: string): HTMLButtonElement {
  const found = Array.from(
    container.querySelectorAll<HTMLButtonElement>(".menu-panel button"),
  ).find((element) => element.querySelector(".menu-label")?.textContent === label);
  if (!found) throw new Error(`app menu item ${label} missing`);
  return found;
}

/** Opens the app menu and, with `group`, that submenu. */
async function openAppMenu(group?: string) {
  await click(menuButton());
  await frames();
  if (group !== undefined) await click(appMenuItem(group));
}

/** The sidebar's colors that shown notes use as [name, count], in their order. */
function usedColors(): [string, string][] {
  return Array.from(container.querySelectorAll(".nav-color:not(.unused)")).map((element) => {
    const told = colorTold(element);
    const name = told.slice(0, told.lastIndexOf(","));
    return [name, told.replace(/^.*\D/, "")];
  });
}

/** The area heading of the notes (the shown area's name). */
function heading(): string {
  return container.querySelector(".area-heading h1")?.textContent ?? "";
}

/** A level tab by its level. */
function tab(level: "private" | "project" | "team"): HTMLButtonElement {
  const found = container.querySelector<HTMLButtonElement>(`#level-tab-${level}`);
  if (!found) throw new Error(`tab ${level} missing`);
  return found;
}

/** The levels whose tab is chosen. */
function chosenTabs(): string[] {
  return Array.from(container.querySelectorAll('[role="tab"][aria-selected="true"]')).map(
    (element) => element.id.replace("level-tab-", ""),
  );
}

/** The sidebar entries marked as the current place. */
function currentPlaces(): string[] {
  return Array.from(container.querySelectorAll('.nav [aria-current="page"]')).map(
    (element) =>
      element.querySelector(".nav-label")?.textContent ?? element.getAttribute("aria-label") ?? "",
  );
}

function button(text: string): HTMLButtonElement {
  const found = Array.from(container.querySelectorAll("button")).find(
    (element) => element.textContent === text || element.getAttribute("aria-label") === text,
  );
  if (!found) throw new Error(`button ${text} missing`);
  return found;
}

async function click(element: HTMLElement) {
  await act(async () => {
    element.click();
    await Promise.resolve();
  });
  await settle();
}

beforeEach(() => {
  editor.spoken = [];
  forgetDictation();
});

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  editor.pending = null;
  editor.next = null;
  // The choice of line numbers is kept in storage, and belongs to one test alone.
  localStorage.removeItem("hangar-note.area.lineNumbers");
  // A test that needs another width mocks it again; `render` sets the one of its variant.
  vi.spyOn(window, "innerWidth", "get").mockImplementation(() => windowWidth);
  api.getStatus.mockResolvedValue(writable);
  api.takeHubRequests.mockResolvedValue([]);
  shared.sharedStatus.mockResolvedValue({ state: "unavailable" });
  shared.sharedTeamOverview.mockResolvedValue({ state: "notTeam" });
  shared.sharedTeamLevel.mockResolvedValue(null);
  shared.sharedList.mockResolvedValue([]);
  shared.sharedSearch.mockResolvedValue([]);
  shared.sharedTrash.mockResolvedValue([]);
  shared.sharedCancel.mockResolvedValue(null);
  // Every part of the notes area that listens hears the event, as with Tauri's `listen`.
  const changedHandlers = new Set<(folderKey: string) => void>();
  shared.changed.handler = (folderKey) => {
    for (const handler of [...changedHandlers]) handler(folderKey);
  };
  shared.onSharedChanged.mockImplementation((handler: (folderKey: string) => void) => {
    changedHandlers.add(handler);
    return Promise.resolve(() => {
      changedHandlers.delete(handler);
    });
  });
  const teamHandlers = new Set<() => void>();
  shared.team.handler = () => {
    for (const handler of [...teamHandlers]) handler();
  };
  shared.onTeamChanged.mockImplementation((handler: () => void) => {
    teamHandlers.add(handler);
    return Promise.resolve(() => {
      teamHandlers.delete(handler);
    });
  });
  api.listNoteFolders.mockResolvedValue([]);
  api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint"), row(B, "Projekt", "sky")]);
  api.readNote.mockImplementation((_folder: unknown, id: string) =>
    Promise.resolve(opened(id, id === A ? "Einkaufen" : "Projekt")),
  );
  api.writeNote.mockResolvedValue("v-saved");
  api.renameNote.mockResolvedValue(null);
  api.deleteNote.mockResolvedValue(null);
  api.deleteEmptyNote.mockResolvedValue(true);
  api.fromDesktop.mockResolvedValue(null);
  api.toDesktop.mockResolvedValue(null);
  api.attachTab.mockResolvedValue(null);
  api.noteFlushed.mockResolvedValue(null);
  api.setHubOnTop.mockImplementation((onTop: boolean) => Promise.resolve(onTop));
  api.arrangeStickies.mockResolvedValue(null);
  api.copyText.mockResolvedValue(true);
  api.createNote.mockResolvedValue(opened(A, "Notiz 1", { autoTitled: true, text: "" }));
  api.restoreNote.mockImplementation((_folder: unknown, id: string) => Promise.resolve(id));
  api.changeNotes.mockImplementation(changeOneByOne);
  api.setSettings.mockImplementation((value: unknown) => Promise.resolve(value));
  api.setSidebarOpen.mockImplementation((open: boolean) => Promise.resolve(open));
  api.setCardMode.mockImplementation((mode: string) => Promise.resolve(mode));
  api.setSidebarWidth.mockImplementation((width: number) => Promise.resolve(width));
  api.setListWidth.mockImplementation((width: number | null) => Promise.resolve(width));
  api.setLastProject.mockImplementation((folder: string | null) => Promise.resolve(folder));
  api.getDriveSyncStatus.mockResolvedValue({ phase: "absent", synced: {} });
  api.listCategories.mockResolvedValue([]);
  api.listSavedSearches.mockResolvedValue([]);
  api.setListSort.mockImplementation((sort: string) => Promise.resolve(sort));
  api.deleteSavedSearch.mockResolvedValue(null);
  api.getFamilyApps.mockResolvedValue([
    { app: "hangar", installed: true },
    { app: "hangar-drive", installed: false },
    { app: "hangar-backup", installed: false },
  ]);
  api.openFamilyApp.mockResolvedValue(null);
  api.openFamilyPage.mockResolvedValue(null);
  api.getUpdateStatus.mockResolvedValue(NO_UPDATE_VIEW);
  api.getThirdPartyNotices.mockResolvedValue(
    "# Third-party notices\n\n### serde 1.0.229\n\n- License: MIT\n",
  );
  api.checkUpdate.mockResolvedValue(NO_UPDATE_VIEW);
  api.installUpdate.mockResolvedValue(null);
  api.setUpdateChecks.mockImplementation((enabled: boolean) => Promise.resolve(enabled));
  api.setNoteCards.mockResolvedValue(null);
  api.setNotePinned.mockImplementation((_folder: unknown, _id: string, pinned: boolean) =>
    Promise.resolve(pinned),
  );
  api.listArchive.mockResolvedValue([]);
  api.listTrash.mockResolvedValue([]);
  api.setNoteArchived.mockImplementation((_folder: unknown, _id: string, archived: boolean) =>
    Promise.resolve(archived),
  );
  api.findTodayNote.mockResolvedValue(null);
  api.createTodayNote.mockImplementation((_day: string, title: string) =>
    Promise.resolve({ note: opened(A, title, { text: "" }), existed: false }),
  );
  // No project folder is a repository unless a test says so (ADR 0027).
  api.projectBranch.mockResolvedValue(null);
  api.findBranchNote.mockResolvedValue(null);
  api.createBranchNote.mockImplementation((folder: { path: string | null }, branch: string) =>
    Promise.resolve({
      note: opened(C, branch, { text: "", path: folder.path, folderKey: "s" }),
      existed: false,
    }),
  );
  api.listTemplates.mockResolvedValue([]);
  api.saveTemplate.mockResolvedValue({ id: "t1", name: "Einkaufen", text: "x" });
  api.noteTitles.mockResolvedValue([
    { folderKey: "general", path: null, id: A, title: "Einkaufen", updatedAt: 1 },
    { folderKey: "general", path: null, id: B, title: "Projekt", updatedAt: 1 },
  ]);
  api.noteBacklinks.mockResolvedValue([]);
  editor.edits = [];
  api.openTasks.mockResolvedValue({ notes: [], cut: false } satisfies OpenTasks);
  api.notesWithOpenTasks.mockResolvedValue({ notes: [], cut: false });
  api.setTaskDone.mockResolvedValue({ version: "v-ticked", previous: null, next: null });
  api.createLinkedNote.mockImplementation((_folder: unknown, title: string) =>
    Promise.resolve({ note: opened(B, title, { text: "" }), existed: false }),
  );
  api.listVersions.mockResolvedValue({
    title: "Einkaufen",
    text: "Einkaufen\nText",
    version: "v-page",
    onDesktop: false,
    enabled: true,
    versions: [
      {
        id: "1764400000000-c",
        at: 1_764_400_000_000,
        kind: "cut",
        bytes: 30,
        preview: "Einkaufen",
        same: false,
      },
    ],
  });
  api.readVersion.mockResolvedValue("Einkaufen\nText\nMilch und Eier");
  api.restoreVersion.mockResolvedValue(
    opened(A, "Einkaufen", { text: "Einkaufen\nText\nMilch und Eier", version: "v-restored" }),
  );
  // Hangar is not installed unless a test says so: the menus stay as they were.
  api.hangarInstalled.mockResolvedValue(false);
  api.hangarSessions.mockResolvedValue({ status: "ok", sessions: [] });
  api.sendNoteToHangar.mockResolvedValue({ result: "waiting" });
  api.hangarWaiting.mockResolvedValue([]);
  api.hiddenStickies.mockResolvedValue([]);
  editor.revealed = null;
  drive.handler = null;
  updates.handler = null;
  stored = {};
  forgetSession();
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  api.handlers.clear();
  vi.clearAllMocks();
});

describe("notes area", () => {
  it("tints the chosen row in its note's color and leaves the others plain", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    const items = Array.from(container.querySelectorAll<HTMLElement>(".note-item"));
    const chosen = items.find((item) => item.classList.contains("active"));
    expect(chosen?.textContent).toContain("Einkaufen");
    // Every row carries its tone; styles.css tints only the chosen one with it.
    const mint = NOTE_TONES.light.mint;
    expect(chosen?.style.getPropertyValue("--row-bg")).toBe(mint.background);
    expect(chosen?.style.getPropertyValue("--row-text")).toBe(mint.text);
    expect(chosen?.style.getPropertyValue("--note-edge")).toBe(mint.edge);
    const other = items.find((item) => !item.classList.contains("active"));
    expect(other?.style.getPropertyValue("--row-bg")).toBe(NOTE_TONES.light.sky.background);
  });

  it("lists the notes with their checklist progress", async () => {
    await render();
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
    expect(container.querySelector(".note-progress")?.textContent).toContain("1/2");
  });

  it("filters by one or more colors and names a color by its own name", async () => {
    await render();
    // The colors the notes use, each by its own name, with how many notes have it.
    expect(usedColors()).toEqual([
      [t("color.mint"), "1"],
      ["Arbeit", "1"],
    ]);
    expect(navColor("Arbeit").getAttribute("aria-label")).toBe(
      t("nav.colorNotes", { name: "Arbeit", count: 1 }),
    );
    await click(navColor("Arbeit"));
    expect(titles()).toEqual(["Projekt"]);
    expect(navColor("Arbeit").getAttribute("aria-pressed")).toBe("true");
    expect(navColor("Arbeit").getAttribute("aria-label")).toBe(
      `${t("nav.colorNotes", { name: "Arbeit", count: 1 })}, ${t("nav.colorFilterOn")}`,
    );
    await click(navColor(t("color.mint")));
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
    // "Clear filter" keeps its place and shows once a color is chosen.
    const clear = button(t("nav.colorsClear"));
    expect(clear.hidden).toBe(false);
    await click(clear);
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
    expect(container.querySelector('.nav-color[aria-pressed="true"]')).toBeNull();
    expect(button(t("nav.colorsClear")).hidden).toBe(true);
  });

  it("shows a small read-only chip with its reason and offers no new note", async () => {
    api.getStatus.mockResolvedValue({
      ...writable,
      access: { state: "readOnly", reason: "otherWriter" },
    });
    await render();
    expect(container.querySelector(".ro-chip")?.textContent).toBe(t("notes.readOnlyChip"));
    expect(container.textContent).toContain(t("notes.otherWriter"));
    expect(button(t("notes.new")).disabled).toBe(true);
    // The empty note pane does not suggest starting a note that cannot be written.
    expect(container.textContent).toContain(t("notes.pickReadOnly"));
    expect(container.textContent).not.toContain(t("notes.pick"));
  });

  it("shows line numbers beside the open note only once they are switched on", async () => {
    await render();
    const first = container.querySelector(".note-row");
    if (!(first instanceof HTMLButtonElement)) throw new Error("row missing");
    await click(first);
    expect(editor.options?.lineNumbers).toBe(false);
    const numbers = container.querySelector<HTMLButtonElement>('.cursor-footer [role="switch"]');
    if (numbers === null) throw new Error("switch missing");
    expect(numbers.getAttribute("aria-checked")).toBe("false");
    await click(numbers);
    expect(numbers.getAttribute("aria-checked")).toBe("true");
    expect(editor.numbers).toHaveBeenLastCalledWith(true);
    // Kept for the next start, apart from the sticky notes' own choice.
    expect(localStorage.getItem("hangar-note.area.lineNumbers")).toBe("1");
    expect(localStorage.getItem("hangar-note.sticky.lineNumbers")).toBeNull();
  });

  it("shows a note that sits on the desktop instead of a second editor", async () => {
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint", { onDesktop: true })]);
    api.readNote.mockResolvedValue(opened(A, "Einkaufen", { onDesktop: true }));
    await render();
    const first = container.querySelector(".note-row");
    if (!(first instanceof HTMLButtonElement)) throw new Error("row missing");
    await click(first);
    expect(container.textContent).toContain(t("notes.onDesktop"));
    expect(container.querySelector<HTMLElement>(".note-body")?.hidden).toBe(true);
    api.readNote.mockResolvedValue(opened(A, "Einkaufen"));
    await click(button(t("notes.backFromDesktop")));
    expect(api.fromDesktop).toHaveBeenCalledWith(GENERAL, A);
    expect(container.querySelector<HTMLElement>(".note-body")?.hidden).toBe(false);
  });

  it("marks a hit found only in an image's text (ADR 0051)", async () => {
    vi.mocked(searchNotes).mockResolvedValue([
      {
        path: null,
        folderKey: "general",
        id: A,
        title: "Einkaufen",
        updatedAt: 1,
        color: "mint",
        onDesktop: false,
        excerpt: "marker-s3",
        fromImage: true,
      },
    ]);
    try {
      await render();
      await searchForText("marker-s3");
      const mark = container.querySelector(".note-row .note-row-mark");
      expect(mark?.getAttribute("title")).toBe(t("imageText.found"));
    } finally {
      vi.mocked(searchNotes).mockResolvedValue([]);
    }
  });

  it("names the program that hides a sticky note and shows it always again (ADR 0052)", async () => {
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint", { onDesktop: true })]);
    api.readNote.mockResolvedValue(opened(A, "Einkaufen", { onDesktop: true }));
    api.hiddenStickies.mockResolvedValue([{ folderKey: "general", id: A, program: "excel" }]);
    await render();
    const first = container.querySelector(".note-row");
    if (!(first instanceof HTMLButtonElement)) throw new Error("row missing");
    expect(first.querySelector(".note-row-mark")?.getAttribute("title")).toBe(
      t("program.hidden", { name: "excel" }),
    );
    await click(first);
    expect(container.textContent).toContain(t("program.hiddenHint", { name: "excel" }));
    await click(button(t("program.always")));
    expect(api.showNoteAlways).toHaveBeenCalledWith(GENERAL, A);
  });

  it("says when a note's sticky note is hidden because another project is active (ADR 0028)", async () => {
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint", { onDesktop: true })]);
    api.readNote.mockResolvedValue(opened(A, "Einkaufen", { onDesktop: true }));
    api.hiddenStickies.mockResolvedValue([{ folderKey: "general", id: A }]);
    await render();
    const first = container.querySelector(".note-row");
    if (!(first instanceof HTMLButtonElement)) throw new Error("row missing");
    expect(first.querySelector(".note-row-mark")?.getAttribute("title")).toBe(
      t("notes.onDesktopHidden"),
    );
    await click(first);
    expect(container.textContent).toContain(t("notes.onDesktopHidden"));
    expect(container.textContent).toContain(t("notes.hiddenByProjectHint"));
    // The project became active again: the event takes the mark away.
    api.hiddenStickies.mockResolvedValue([]);
    await act(async () => {
      api.handlers.get("sticky-hidden-changed")?.();
      await Promise.resolve();
    });
    await settle();
    expect(container.textContent).not.toContain(t("notes.onDesktopHidden"));
    expect(container.textContent).toContain(t("notes.onDesktopHint"));
    expect(first.querySelector(".note-row-mark")?.getAttribute("title")).toBe(t("notes.onDesktop"));
    // "Bring to front" goes the usual way; the backend shows a hidden sticky note for it.
    await click(button(t("notes.bringToFront")));
    expect(api.toDesktop).toHaveBeenCalledWith(GENERAL, A);
  });

  it("creates a quick note only once something is typed, with its first line as title", async () => {
    const quick: HubRequest[] = [{ kind: "quick" }];
    api.takeHubRequests.mockResolvedValue(quick);
    await render();
    expect(api.createNote).not.toHaveBeenCalled();
    await act(async () => {
      editor.options?.onChange("# Einkaufsliste\n- Milch");
      await Promise.resolve();
    });
    await settle();
    expect(api.createNote).toHaveBeenCalledWith(GENERAL, "Notiz");
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, A, "# Einkaufsliste\n- Milch", `v-${A}`);
    // Leaving the note gives it the first line as its title.
    await click(button(t("notes.backToList")));
    expect(api.renameNote).toHaveBeenCalledWith(GENERAL, A, "Einkaufsliste", false);
  });

  it("waits for an image on its way into a new empty note instead of dropping it", async () => {
    api.takeHubRequests.mockResolvedValue([{ kind: "quick" }]);
    await render();
    await act(async () => {
      editor.options?.onChange("x");
      await Promise.resolve();
    });
    await settle();
    await act(async () => {
      editor.options?.onChange("");
      await Promise.resolve();
    });
    let stored: () => void = () => undefined;
    editor.pending = new Promise<void>((resolve) => {
      stored = resolve;
    });
    await click(button(t("notes.backToList")));
    expect(api.deleteNote).not.toHaveBeenCalled();
    const link = `![](assets/${"a3f0".repeat(16)}.png)`;
    await act(async () => {
      editor.options?.onChange(link);
      editor.pending = null;
      stored();
      await Promise.resolve();
    });
    await settle();
    expect(api.deleteNote).not.toHaveBeenCalled();
    expect(api.writeNote).toHaveBeenLastCalledWith(GENERAL, A, link, expect.anything());
  });

  it("says that an image was not pasted", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await act(async () => {
      editor.options?.images?.onDropped();
      await Promise.resolve();
    });
    expect(container.textContent).toContain(t("image.dropped"));
  });

  it.each([
    [0, false],
    [1, true],
    [3, true],
  ])("tells after an export that %i images are missing beside the file", async (count, told) => {
    api.exportNote.mockResolvedValue({ path: "Einkaufen.md", missingImages: count });
    await render("hangar");
    const item = rowButton("Einkaufen").closest("li");
    await act(async () => {
      item?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      await Promise.resolve();
    });
    await click(menuItem(t("notes.export")));
    expect(container.textContent).toContain(t("notes.exported", { path: "Einkaufen.md" }));
    const key = count === 1 ? "image.exportMissing.one" : "image.exportMissing.other";
    expect(container.textContent.includes(t(key, { count }))).toBe(told);
  });

  it("drops a new note left empty and answers a flush request with the save result", async () => {
    api.takeHubRequests.mockResolvedValue([{ kind: "quick" }]);
    await render();
    await act(async () => {
      editor.options?.onChange("x");
      await Promise.resolve();
    });
    await settle();
    await act(async () => {
      editor.options?.onChange("");
      await Promise.resolve();
    });
    const flush = api.handlers.get("flush:hub");
    expect(flush).toBeDefined();
    await act(async () => {
      flush?.();
      await Promise.resolve();
    });
    await settle();
    expect(api.noteFlushed).toHaveBeenCalledWith(true);
    await click(button(t("notes.backToList")));
    // Checked by the backend: only while the file is still empty.
    expect(api.deleteEmptyNote).toHaveBeenCalledWith(GENERAL, A);
    expect(api.deleteNote).not.toHaveBeenCalled();
  });

  it("keeps a new empty note another computer wrote into meanwhile", async () => {
    api.takeHubRequests.mockResolvedValue([{ kind: "quick" }]);
    await render();
    await act(async () => {
      editor.options?.onChange("x");
      await Promise.resolve();
    });
    await settle();
    await act(async () => {
      editor.options?.onChange("");
      await Promise.resolve();
    });
    await settle();
    // The backend finds the other text and leaves the note alone.
    api.deleteEmptyNote.mockResolvedValue(false);
    api.listNotes.mockResolvedValue([row(A, "Notiz 1", "mint", { preview: "fremder Text" })]);
    await click(button(t("notes.backToList")));
    await frames();
    expect(api.deleteNote).not.toHaveBeenCalled();
    expect(api.renameNote).not.toHaveBeenCalled();
    expect(titles()).toEqual(["Notiz 1"]);
  });
});

const readOnly: Status = { ...writable, access: { state: "readOnly", reason: "otherWriter" } };
const capture: HubRequest = {
  kind: "capture",
  folder: "C:/p/Demo Projekt",
  source: null,
  text: "Ausgabe",
};

function rowButton(title: string): HTMLButtonElement {
  const found = Array.from(container.querySelectorAll<HTMLButtonElement>(".note-row")).find(
    (element) => element.querySelector(".note-row-title")?.textContent === title,
  );
  if (!found) throw new Error(`row ${title} missing`);
  return found;
}

async function type(text: string) {
  await act(async () => {
    editor.options?.onChange(text);
    await Promise.resolve();
  });
  await settle();
}

describe("notes area: pins, the note of the day and templates (ADR 0015)", () => {
  it("keeps pinned notes on top and pins from the row's menu", async () => {
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { updatedAt: 5 }),
      row(B, "Projekt", "sky", { updatedAt: 1, pinned: true }),
    ]);
    await render("hangar");
    expect(titles()).toEqual(["Projekt", "Einkaufen"]);
    expect(rowButton("Projekt").querySelector(".note-row-pin")?.textContent).toBe(t("pin.pinned"));
    const item = rowButton("Einkaufen").closest("li");
    if (!item) throw new Error("row missing");
    await act(async () => {
      item.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      await Promise.resolve();
    });
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { updatedAt: 5, pinned: true }),
      row(B, "Projekt", "sky", { updatedAt: 1, pinned: true }),
    ]);
    await click(menuItem(t("pin.pin")));
    expect(api.setNotePinned).toHaveBeenCalledWith(GENERAL, A, true);
    // Both pinned now: the newer one first, at once.
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
    // The inbox note (ADR 0068) is chosen in the same menu.
    const again = rowButton("Einkaufen").closest("li");
    await act(async () => {
      again?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      await Promise.resolve();
    });
    await click(menuItem(t("inbox.use")));
    expect(api.setNoteInbox).toHaveBeenCalledWith(GENERAL, A, true);
  });

  it("says which note took the clipboard, and why a new inbox was made (ADR 0068)", async () => {
    api.inbox.clear();
    await render();
    const say = async (said: InboxAppended) => {
      await act(async () => {
        for (const handler of api.inbox) handler(said);
        await Promise.resolve();
      });
      return document.body.textContent;
    };
    expect(await say({ title: "Sammlung", new: null })).toContain(
      t("inbox.appended", { title: "Sammlung" }),
    );
    expect(await say({ title: "Eingang", new: "full" })).toContain(
      t("inbox.newFull", { title: "Eingang" }),
    );
  });

  it("starts the note of today as a draft titled with the date and makes it once you type", async () => {
    await render();
    const today = new Date();
    const title = new Intl.DateTimeFormat("de", {
      weekday: "long",
      day: "numeric",
      month: "long",
      year: "numeric",
    }).format(today);
    await click(button(t("tray.today")));
    const day: unknown = api.findTodayNote.mock.calls.at(-1)?.at(0);
    expect(day).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    expect(api.findTodayNote).toHaveBeenCalledWith(day, title);
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe(title);
    // Left as it began, nothing is made.
    await click(button(t("notes.backToList")));
    expect(api.createTodayNote).not.toHaveBeenCalled();
    expect(api.createNote).not.toHaveBeenCalled();
    // Typed into, it is made as the day's note and keeps its date as title.
    await click(button(t("tray.today")));
    await type("Zahnarzt um 10");
    expect(api.createTodayNote).toHaveBeenCalledWith(day, title);
    expect(api.createNote).not.toHaveBeenCalled();
    await click(button(t("notes.backToList")));
    expect(api.renameNote).not.toHaveBeenCalled();
  });

  it("opens the note of today that exists, from the tray's request too", async () => {
    api.findTodayNote.mockResolvedValue({ id: B, onDesktop: false });
    api.takeHubRequests.mockResolvedValue([{ kind: "today" }]);
    await render("hangar");
    expect(api.readNote).toHaveBeenCalledWith(GENERAL, B);
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Projekt");
    expect(api.createTodayNote).not.toHaveBeenCalled();
  });

  it("never writes a draft over a note of today that was there already", async () => {
    api.createTodayNote.mockImplementation((_day: string, title: string) =>
      Promise.resolve({ note: opened(B, title, { text: "Bestehend" }), existed: true }),
    );
    await render();
    await click(button(t("tray.today")));
    await type("Neu");
    await click(button(t("notes.backToList")));
    // Its own text stays, what was typed goes below it, saved against the version read.
    const writes = api.writeNote.mock.calls.filter(([, id]) => id === B);
    expect(writes.length).toBeGreaterThan(0);
    for (const [, , text] of writes) expect(text).toBe("Bestehend\n\nNeu");
    expect(writes[0]?.[3]).toBe(`v-${B}`);
    expect(api.deleteNote).not.toHaveBeenCalled();
  });

  it("deletes nothing when a note of today that was there is emptied and left", async () => {
    api.createTodayNote.mockImplementation((_day: string, title: string) =>
      Promise.resolve({ note: opened(B, title, { text: "Bestehend" }), existed: true }),
    );
    await render();
    await click(button(t("tray.today")));
    await type("Neu");
    await type("");
    await click(button(t("notes.backToList")));
    expect(api.deleteNote).not.toHaveBeenCalled();
    for (const [, id, text] of api.writeNote.mock.calls) {
      expect(id === B && text === "Neu").toBe(false);
    }
  });

  it("keeps what was typed when the note of today that was there sits on the desktop", async () => {
    api.createTodayNote.mockImplementation((_day: string, title: string) =>
      Promise.resolve({
        note: opened(B, title, { text: "Bestehend", onDesktop: true }),
        existed: true,
      }),
    );
    await render();
    await click(button(t("tray.today")));
    await type("Neu");
    await type("Neu und mehr");
    // Brought to the front there, once; nothing saved here, the text held to be copied.
    expect(api.toDesktop).toHaveBeenCalledTimes(1);
    expect(api.toDesktop).toHaveBeenCalledWith(GENERAL, B);
    expect(api.createTodayNote).toHaveBeenCalledTimes(1);
    expect(api.writeNote).not.toHaveBeenCalled();
    expect(container.textContent).toContain(t("notes.heldHint"));
    await click(button(t("notes.copyMarkdown")));
    expect(api.copyText).toHaveBeenCalledWith("Neu und mehr");
    // Leaving it would lose the text, which is nowhere on disk: it asks for the note once more,
    // without bringing the sticky note up again, and warns.
    await click(button(t("notes.backToList")));
    expect(api.deleteNote).not.toHaveBeenCalled();
    expect(api.createTodayNote).toHaveBeenCalledTimes(2);
    expect(api.toDesktop).toHaveBeenCalledTimes(1);
    expect(container.querySelector(".notes-stuck")?.textContent).toContain(t("notes.leaveUnsaved"));
    // Its sticky note was closed meanwhile: the words go below the note's own.
    api.createTodayNote.mockImplementation((_day: string, title: string) =>
      Promise.resolve({ note: opened(B, title, { text: "Bestehend" }), existed: true }),
    );
    await click(button(t("notes.backToList")));
    expect(api.writeNote.mock.calls.at(-1)?.slice(0, 3)).toEqual([
      GENERAL,
      B,
      "Bestehend\n\nNeu und mehr",
    ]);
    expect(container.querySelector(".notes-stuck")).toBeNull();
  });

  it("starts a new note of today with the day plan when the settings say so", async () => {
    stored = { todayTemplate: "day-plan" };
    await render("hangar");
    await click(button(t("tray.today")));
    expect(editor.text).toBe(t("templates.dayPlanText"));
  });

  it("offers templates beside the plus and starts a draft with the template's text", async () => {
    api.listTemplates.mockResolvedValue([{ id: "t1", name: "Wochenrückblick", text: "# Woche" }]);
    await render("hangar");
    await click(button(t("templates.newFrom")));
    const labels = Array.from(
      container.ownerDocument.querySelectorAll(".popup-menu .menu-label"),
    ).map((element) => element.textContent);
    expect(labels).toEqual([
      t("templates.blank"),
      t("templates.checklist"),
      t("templates.meeting"),
      t("templates.dayPlan"),
      "Wochenrückblick",
      t("templates.manage"),
    ]);
    await click(menuItem(t("templates.checklist")));
    expect(editor.text).toBe(t("templates.checklistText"));
    expect(api.createNote).not.toHaveBeenCalled();
    await type(`${t("templates.checklistText")}Milch`);
    expect(api.createNote).toHaveBeenCalledWith(GENERAL, "Notiz");
  });

  it("fills the placeholders of a template as its draft starts (ADR 0025)", async () => {
    api.listTemplates.mockResolvedValue([
      {
        id: "t1",
        name: "Stand",
        text: "# Stand {{date}}\n\n{{time}} {{project}}{{branch}}{{weather}}",
      },
    ]);
    await render("hangar");
    await click(button(t("templates.newFrom")));
    await click(menuItem("Stand"));
    // The private notes of no project or branch fill nothing in; an unknown name stays as written.
    expect(editor.text).toMatch(/^# Stand \d{4}-\d{2}-\d{2}\n\n\d{2}:\d{2} \{\{weather\}\}$/);
    expect(api.createNote).not.toHaveBeenCalled();
  });

  it("saves a note as a template from its row's menu", async () => {
    await render("hangar");
    const item = rowButton("Einkaufen").closest("li");
    if (!item) throw new Error("row missing");
    await act(async () => {
      item.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      await Promise.resolve();
    });
    await click(menuItem(t("templates.save")));
    expect(api.saveTemplate).toHaveBeenCalledWith(GENERAL, A);
    expect(container.querySelector(".notice-float")?.textContent).toContain(
      t("templates.saved", { name: "Einkaufen" }),
    );
  });
});

describe("notes area: requests and quick note", () => {
  it("opens the note a capture made in the backend without creating one", async () => {
    const folder = "C:/p/Demo Projekt";
    api.takeHubRequests.mockResolvedValue([{ kind: "openNote", folder, id: B }]);
    api.readNote.mockResolvedValue(
      opened(B, "Ausgabe", {
        path: folder,
        folderKey: "demo",
        text: "_Aus Demo Projekt_\nAusgabe",
      }),
    );
    await render();
    expect(api.readNote).toHaveBeenCalledWith({ path: folder }, B);
    expect(api.createNote).not.toHaveBeenCalled();
    expect(api.writeNote).not.toHaveBeenCalled();
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Ausgabe");
    expect(editor.text).toBe("_Aus Demo Projekt_\nAusgabe");
    // The list is read again, so the new note shows there too.
    expect(api.listNotes.mock.calls.length).toBeGreaterThan(1);
  });

  it("opens a captured note read only, without a draft, while the notes are read only", async () => {
    api.getStatus.mockResolvedValue(readOnly);
    api.takeHubRequests.mockResolvedValue([{ kind: "openNote", folder: null, id: A }]);
    await render();
    expect(api.createNote).not.toHaveBeenCalled();
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Einkaufen");
    expect(container.textContent).not.toContain(t("notes.heldHint"));
  });

  it("keeps an unsaved open note when a captured note asks to be shown", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    api.writeNote.mockRejectedValue("disk full");
    api.takeHubRequests.mockResolvedValue([{ kind: "openNote", folder: null, id: B }]);
    await act(async () => {
      api.handlers.get("hub-requests")?.();
      await Promise.resolve();
    });
    await settle();
    expect(api.createNote).not.toHaveBeenCalled();
    expect(api.readNote).toHaveBeenCalledTimes(1);
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Einkaufen");
    expect(editor.text).toBe("Einkaufen\nText");
  });

  it("opens a new notes area as the closed one left it, from the backend's memory", async () => {
    await render();
    await click(navColor("Arbeit"));
    await click(rowButton("Projekt"));
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Projekt");
    const memory = api.rememberHub.mock.calls.at(-1)?.at(0);
    expect(typeof memory).toBe("string");
    // The window closes for real: its module memory goes with its WebView.
    act(() => {
      root.unmount();
    });
    container.remove();
    forgetSession();
    vi.mocked(hubMemory).mockResolvedValueOnce(memory ?? null);
    await restoreSession();
    api.readNote.mockClear();
    await render();
    expect(navColor("Arbeit").getAttribute("aria-pressed")).toBe("true");
    expect(titles()).toEqual(["Projekt"]);
    expect(api.readNote).toHaveBeenCalledTimes(1);
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Projekt");
  });

  it("reopens no note when a request says what to show, nor one that is gone", async () => {
    await render();
    await click(rowButton("Projekt"));
    const memory = api.rememberHub.mock.calls.at(-1)?.at(0) ?? null;
    act(() => {
      root.unmount();
    });
    container.remove();
    forgetSession();
    vi.mocked(hubMemory).mockResolvedValueOnce(memory);
    await restoreSession();
    api.readNote.mockClear();
    api.takeHubRequests.mockResolvedValueOnce([{ kind: "quick" }]);
    await render();
    expect(api.readNote).not.toHaveBeenCalled();
    act(() => {
      root.unmount();
    });
    container.remove();
    // Gone meanwhile: the list shows, without an error.
    vi.mocked(hubMemory).mockResolvedValueOnce(memory);
    await restoreSession();
    api.readNote.mockRejectedValueOnce("not-found");
    await render();
    expect(api.readNote).toHaveBeenCalledTimes(1);
    expect(container.querySelector(".notice-text")).toBeNull();
  });

  it("keeps a capture in a draft to copy while the notes are read only", async () => {
    api.getStatus.mockResolvedValue(readOnly);
    api.takeHubRequests.mockResolvedValue([capture]);
    await render();
    expect(api.createNote).not.toHaveBeenCalled();
    expect(container.textContent).toContain(t("notes.heldHint"));
    expect(editor.text).toContain("Ausgabe");
    expect(editor.text).toMatch(/^_Aus Demo Projekt, /);
    await click(button(t("notes.copyMarkdown")));
    expect(api.copyText).toHaveBeenCalledWith(editor.text);
    expect(container.textContent).toContain(t("notes.copied"));
  });

  it("does not let a held capture go when another note is clicked", async () => {
    api.getStatus.mockResolvedValue(readOnly);
    api.takeHubRequests.mockResolvedValue([capture]);
    api.createNote.mockRejectedValue("read-only");
    await render();
    const held = editor.text;
    const asked = api.createNote.mock.calls.length;
    await click(rowButton("Einkaufen"));
    expect(editor.text).toBe(held);
    // It is only held: no note is made of it here.
    expect(api.createNote).toHaveBeenCalledTimes(asked);
    expect(container.querySelector(".notes-stuck")?.textContent).toContain(t("notes.leaveUnsaved"));
  });

  it("names the source of a held capture instead of its folder", async () => {
    api.getStatus.mockResolvedValue(readOnly);
    api.takeHubRequests.mockResolvedValue([
      { kind: "capture", folder: "C:/p/Demo Projekt", source: "Daily_review", text: "Ausgabe" },
    ]);
    await render();
    expect(editor.text.startsWith("_Aus Daily\\_review, ")).toBe(true);
    expect(api.createNote).not.toHaveBeenCalled();
  });

  it("names General in a held capture without folder and source", async () => {
    api.getStatus.mockResolvedValue(readOnly);
    api.takeHubRequests.mockResolvedValue([
      { kind: "capture", folder: null, source: null, text: "Ausgabe" },
    ]);
    await render();
    expect(editor.text.startsWith(`_Aus ${t("notes.general")}, `)).toBe(true);
    expect(editor.text).toContain("Ausgabe");
    expect(api.createNote).not.toHaveBeenCalled();
  });

  it("never creates a note for a capture the backend could not store", async () => {
    api.takeHubRequests.mockResolvedValue([capture]);
    await render();
    expect(api.createNote).not.toHaveBeenCalled();
    expect(api.writeNote).not.toHaveBeenCalled();
    expect(container.textContent).toContain(t("notes.heldHint"));
  });

  it("opens no draft for a quick note while the notes are read only", async () => {
    api.getStatus.mockResolvedValue(readOnly);
    api.takeHubRequests.mockResolvedValue([{ kind: "quick" }]);
    await render();
    expect(container.querySelector('.note-bar [data-action="back"]')).toBeNull();
    expect(container.textContent).toContain(t("notes.pickReadOnly"));
  });
});

describe("notes area: leaving an unsaved note", () => {
  it("keeps the note open and says it is not saved instead of switching", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    api.writeNote.mockRejectedValue("disk full");
    const now = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
    await click(rowButton("Projekt"));
    expect(api.readNote).toHaveBeenCalledTimes(1);
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Einkaufen");
    expect(container.querySelector(".note-unsaved")?.textContent).toBe(t("notes.unsaved"));
    expect(container.querySelector(".notes-stuck")?.textContent).toContain(t("notes.leaveUnsaved"));
    // After 10 s a try counts as a first one again.
    now.mockReturnValue(1_010_000);
    await click(button(t("notes.backToList")));
    expect(container.querySelector('.note-bar [data-action="back"]')).not.toBeNull();
    // Once a save works again, leaving works and the warning is gone.
    api.writeNote.mockResolvedValue("v-saved");
    await click(button(t("notes.backToList")));
    expect(container.querySelector('.note-bar [data-action="back"]')).toBeNull();
    expect(container.querySelector(".notes-stuck")).toBeNull();
    now.mockRestore();
  });

  it("offers the text to copy and leaves without it on a second try within 10 s", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    api.writeNote.mockRejectedValue("disk full");
    const now = vi.spyOn(Date, "now").mockReturnValue(2_000_000);
    await click(rowButton("Projekt"));
    expect(api.readNote).toHaveBeenCalledTimes(1);
    const warning = container.querySelector<HTMLElement>(".notes-stuck");
    expect(warning?.getAttribute("role")).toBe("alert");
    const copy = Array.from(warning?.querySelectorAll("button") ?? []).find(
      (element) => element.textContent === t("notes.copyMarkdown"),
    );
    if (!copy) throw new Error("copy button missing");
    await click(copy);
    expect(api.copyText).toHaveBeenCalledWith("Einkaufen\nneu");
    now.mockReturnValue(2_009_999);
    await click(rowButton("Projekt"));
    // The second try saved once more, failed again and left.
    const writes = api.writeNote.mock.calls.length;
    expect(api.readNote).toHaveBeenCalledTimes(2);
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Projekt");
    expect(container.querySelector(".notes-stuck")).toBeNull();
    expect(container.querySelector(".note-unsaved")).toBeNull();
    // The dropped text is never written later, not even by the flush before quitting.
    api.writeNote.mockResolvedValue("v-saved");
    await act(async () => {
      api.handlers.get("flush:hub")?.();
      await Promise.resolve();
    });
    await settle();
    expect(api.writeNote.mock.calls.slice(writes)).toEqual([]);
    expect(api.noteFlushed).toHaveBeenLastCalledWith(true);
    now.mockRestore();
  });

  it("never drops unsaved text for a request from the command line or Hangar", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    api.writeNote.mockRejectedValue("disk full");
    const now = vi.spyOn(Date, "now").mockReturnValue(3_000_000);
    await click(rowButton("Projekt"));
    api.takeHubRequests.mockResolvedValue([{ kind: "quick" }]);
    await act(async () => {
      api.handlers.get("hub-requests")?.();
      await Promise.resolve();
    });
    await settle();
    expect(api.readNote).toHaveBeenCalledTimes(1);
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Einkaufen");
    now.mockRestore();
  });
});

describe("notes area: trash and back", () => {
  it("gives the open note its editor and text again after the trash", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    await click(navItem(t("notes.trash")));
    expect(container.querySelector(".note-editor")).toBeNull();
    await click(button(t("notes.back")));
    const content = container.querySelector(".note-editor .cm-content");
    expect(content?.textContent).toBe("Einkaufen\nneu");
    // Typing goes on in the new editor and is saved for the same note.
    await type("Einkaufen\nneu\nmehr");
    await act(async () => {
      api.handlers.get("flush:hub")?.();
      await Promise.resolve();
    });
    await settle();
    expect(api.writeNote).toHaveBeenLastCalledWith(GENERAL, A, "Einkaufen\nneu\nmehr", "v-saved");
  });
});

describe("notes area: list", () => {
  it("starts on Private without a project, and new notes go there", async () => {
    await render();
    expect(heading()).toBe(t("level.privateTitle"));
    expect(chosenTabs()).toEqual(["private"]);
    expect(currentPlaces()).toEqual([]);
    await click(button(t("notes.new")));
    await type("Neu");
    expect(api.createNote).toHaveBeenCalledWith(GENERAL, "Notiz");
  });

  it("switches the window on top from the app menu", async () => {
    await render();
    await openAppMenu(t("menu.view"));
    const item = appMenuItem(t("note.keepOnTop"));
    expect(item.getAttribute("role")).toBe("menuitemcheckbox");
    expect(item.getAttribute("aria-checked")).toBe("false");
    await click(item);
    expect(api.setHubOnTop).toHaveBeenCalledWith(true);
    expect(container.querySelector(".menu-panel")).toBeNull();
    await openAppMenu(t("menu.view"));
    expect(appMenuItem(t("note.keepOnTop")).getAttribute("aria-checked")).toBe("true");
  });

  it("arranges the sticky notes from the app menu (ADR 0018)", async () => {
    await render();
    await openAppMenu(t("menu.view"));
    await click(appMenuItem(t("tray.arrange")));
    expect(api.arrangeStickies).toHaveBeenCalledTimes(1);
    expect(container.querySelector(".menu-panel")).toBeNull();
  });

  it("offers On the desktop once in the open note, at its top", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    expect(container.querySelector(".note-bar")?.textContent).toContain(t("notes.toDesktop"));
    await click(button(t("notes.more")));
    expect(container.querySelector(".popup-menu")?.textContent).not.toContain(t("notes.toDesktop"));
  });

  it("offers a way out of an empty search", async () => {
    await render();
    const search = container.querySelector<HTMLInputElement>('input[type="search"]');
    if (!search) throw new Error("search missing");
    await act(async () => {
      // The prototype's setter, so React's value tracking sees a change (as typing would).
      Reflect.set(HTMLInputElement.prototype, "value", "zzz", search);
      search.dispatchEvent(new Event("input", { bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 250));
    });
    await settle();
    expect(container.textContent).toContain(t("notes.noHits", { query: "zzz" }));
    await click(button(t("notes.searchClear")));
    expect(search.value).toBe("");
  });

  it("says the list could not load and loads it again on request", async () => {
    api.listNotes.mockRejectedValueOnce("broken");
    await render();
    expect(container.textContent).toContain(t("notes.loadFailed"));
    expect(container.textContent).not.toContain(t("notes.emptyLead"));
    await click(button(t("notes.retry")));
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
  });
});

describe("notes area: direction A", () => {
  it("shows one invitation and nothing else while there are no notes", async () => {
    api.listNotes.mockResolvedValue([]);
    await render();
    const news = Array.from(container.querySelectorAll("button")).filter(
      (element) => element.textContent === t("notes.new"),
    );
    expect(news).toHaveLength(1);
    expect(container.querySelector('input[type="search"]')).toBeNull();
    expect(container.querySelector(".nav-color")).toBeNull();
    expect(container.textContent).toContain(t("notes.emptyTitle"));
  });

  describe("the introduction (ADR 0064)", () => {
    const folders = (noteCount: number, archivedCount = 0) => [
      { folderKey: "general", path: null, name: null, noteCount, archivedCount },
    ];
    const intro = () => container.querySelector(".intro");

    beforeEach(() => {
      stored = { intro: true };
      api.listNotes.mockResolvedValue([]);
      api.listNoteFolders.mockResolvedValue(folders(0));
    });

    it.each(["hangar", "hangarNarrow", "paper"] as const)(
      "stands in the empty state's place for a new person (%s)",
      async (variant) => {
        await render(variant);
        expect(intro()?.querySelectorAll("li")).toHaveLength(3);
        expect(intro()?.closest("dialog")).toBeNull();
        const news = Array.from(container.querySelectorAll("button")).filter(
          (element) => element.textContent === t("notes.new"),
        );
        expect(news).toHaveLength(1);
        // Nothing is made or stored unasked.
        expect(api.createNote).not.toHaveBeenCalled();
        expect(api.setSettings).not.toHaveBeenCalled();
      },
    );

    it("goes for good with one click", async () => {
      await render();
      await click(button(t("intro.skip")));
      expect(api.setSettings).toHaveBeenCalledExactlyOnceWith(
        expect.objectContaining({ intro: false }),
      );
      expect(intro()).toBeNull();
      expect(container.textContent).toContain(t("notes.emptyTitle"));
      await frames();
      expect(document.activeElement?.textContent).toBe(t("notes.new"));
    });

    it("starts the first note", async () => {
      await render();
      await click(button(t("notes.new")));
      expect(intro()).toBeNull();
      expect(api.createNote).not.toHaveBeenCalled();
    });

    it("puts a new note on the desktop when asked to", async () => {
      await render();
      await click(button(t("intro.desktopDo")));
      expect(api.createNote).toHaveBeenCalledWith(GENERAL, t("notes.untitled"));
      expect(api.toDesktop).toHaveBeenCalledWith(GENERAL, A);
      expect(api.deleteEmptyNote).not.toHaveBeenCalled();
    });

    it("makes one sticky note of a double click, and another one only when asked again", async () => {
      let arrive: (note: unknown) => void = () => undefined;
      const slow = () =>
        new Promise((resolve) => {
          arrive = resolve;
        });
      api.createNote.mockImplementation(slow);
      await render();
      const make = button(t("intro.desktopDo"));
      await click(make);
      await click(make);
      expect(api.createNote).toHaveBeenCalledTimes(1);
      // Made already, but the introduction still stands there until the counts are back.
      let count: (list: unknown) => void = () => undefined;
      api.listNoteFolders.mockReturnValueOnce(
        new Promise((resolve) => {
          count = resolve;
        }),
      );
      arrive(opened(A, "Notiz 1", { autoTitled: true, text: "" }));
      await settle();
      expect(api.toDesktop).toHaveBeenCalledTimes(1);
      await click(make);
      expect(api.createNote).toHaveBeenCalledTimes(1);
      count(folders(0));
      await settle();
      await click(button(t("intro.desktopDo")));
      expect(api.createNote).toHaveBeenCalledTimes(2);
    });

    it("can be asked again after making a sticky note failed", async () => {
      api.createNote.mockRejectedValueOnce("broken");
      await render();
      await click(button(t("intro.desktopDo")));
      expect(api.toDesktop).not.toHaveBeenCalled();
      await click(button(t("intro.desktopDo")));
      expect(api.toDesktop).toHaveBeenCalledTimes(1);
    });

    it("makes one note of a double click on New note, once something is typed", async () => {
      await render();
      const make = button(t("notes.new"));
      await click(make);
      await click(make);
      expect(api.createNote).not.toHaveBeenCalled();
      await type("Milch");
      await settle();
      expect(api.createNote).toHaveBeenCalledTimes(1);
    });

    it("leaves no empty note behind when its window does not open", async () => {
      api.toDesktop.mockRejectedValue("broken");
      await render();
      await click(button(t("intro.desktopDo")));
      expect(api.deleteEmptyNote).toHaveBeenCalledWith(GENERAL, A);
    });

    it("opens the command search", async () => {
      await render();
      await click(button(t("palette.open")));
      expect(container.querySelector(".command-palette")).not.toBeNull();
    });

    it("is over, unseen, once there are notes, archived ones too", async () => {
      api.listNoteFolders.mockResolvedValue(folders(0, 1));
      await render();
      expect(intro()).toBeNull();
      expect(api.setSettings).toHaveBeenCalledExactlyOnceWith(
        expect.objectContaining({ intro: false }),
      );
    });

    it("stays away after an update, read-only and when the notes did not load", async () => {
      stored = {};
      await render();
      expect(intro()).toBeNull();
      act(() => {
        root.unmount();
      });
      container.remove();
      stored = { intro: true };
      api.getStatus.mockResolvedValue({
        ...writable,
        access: { state: "readOnly", reason: "otherWriter" },
      });
      await render();
      expect(intro()).toBeNull();
      act(() => {
        root.unmount();
      });
      container.remove();
      api.getStatus.mockResolvedValue(writable);
      api.listNotes.mockRejectedValue("broken");
      await render();
      expect(intro()).toBeNull();
      expect(api.setSettings).not.toHaveBeenCalled();
    });

    it("comes back from Help, in a dialog", async () => {
      stored = {};
      api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint")]);
      await render();
      await openAppMenu(t("menu.help"));
      await click(appMenuItem(t("intro.title")));
      await frames();
      const dialog = container.querySelector("dialog");
      expect(dialog?.querySelectorAll(".intro-step")).toHaveLength(3);
      expect(dialog?.textContent).not.toContain(t("intro.skip"));
      await click(button(t("intro.desktopDo")));
      await frames();
      await settle();
      expect(container.querySelector("dialog")).toBeNull();
      expect(api.toDesktop).toHaveBeenCalledWith(GENERAL, A);
    });
  });

  it("opens a row's menu with Shift+F10 and puts the note on the desktop from it", async () => {
    await render();
    const row = rowButton("Projekt");
    await act(async () => {
      row.dispatchEvent(
        new KeyboardEvent("keydown", { key: "F10", shiftKey: true, bubbles: true }),
      );
      await Promise.resolve();
    });
    const menu = container.querySelector(".popup-menu");
    expect(menu?.getAttribute("aria-label")).toBe(t("notes.actionsFor", { title: "Projekt" }));
    await click(menuItem(t("notes.toDesktop")));
    expect(api.toDesktop).toHaveBeenCalledWith(GENERAL, B);
    expect(container.querySelector(".popup-menu")).toBeNull();
  });

  it("opens the same menu on a right click and deletes from the row's tools", async () => {
    await render();
    const item = rowButton("Projekt").closest("li");
    if (!item) throw new Error("row item missing");
    await act(async () => {
      item.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      await Promise.resolve();
    });
    expect(container.querySelector(".popup-menu")).not.toBeNull();
    const tools = Array.from(item.querySelectorAll<HTMLButtonElement>(".row-tools button"));
    expect(tools.map((tool) => tool.getAttribute("aria-label"))).toEqual([
      t("notes.color"),
      t("pin.pin"),
      t("notes.toDesktop"),
      t("notes.delete"),
    ]);
    await click(tools[3] ?? item);
    expect(api.deleteNote).toHaveBeenCalledWith(GENERAL, B);
    expect(container.querySelector(".notice-float")?.textContent).toContain(
      t("notes.deleted", { title: "Projekt" }),
    );
  });

  it("deletes one note with a double click on the row's trash, not the next one too", async () => {
    await render();
    const trash = (title: string) => {
      const found = rowButton(title)
        .closest("li")
        ?.querySelector<HTMLButtonElement>(`[aria-label="${t("notes.delete")}"]`);
      if (!found) throw new Error("trash missing");
      return found;
    };
    api.listNotes.mockResolvedValue([row(B, "Projekt", "sky")]);
    await click(trash("Einkaufen"));
    expect(() => rowButton("Einkaufen")).toThrow();
    await click(trash("Projekt"));
    expect(api.deleteNote.mock.calls).toEqual([[GENERAL, A]]);
  });

  it("gives only the current row a Tab stop and moves it with the arrow keys", async () => {
    await render();
    expect(rowButton("Einkaufen").tabIndex).toBe(0);
    expect(rowButton("Projekt").tabIndex).toBe(-1);
    await act(async () => {
      rowButton("Einkaufen").focus();
      rowButton("Einkaufen").dispatchEvent(
        new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }),
      );
      await Promise.resolve();
    });
    expect(document.activeElement).toBe(rowButton("Projekt"));
    expect(rowButton("Projekt").tabIndex).toBe(0);
    expect(rowButton("Einkaufen").tabIndex).toBe(-1);
  });

  it("says a failed save in one plain sentence in the floating notice, never the backend's text", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    api.writeNote.mockRejectedValue("C:/Users/x/notes/Einkaufen.md: Access denied");
    await type("Einkaufen\nneu");
    await act(async () => {
      api.handlers.get("flush:hub")?.();
      await Promise.resolve();
    });
    await settle();
    const foot = container.querySelector(".notice-float");
    expect(foot?.querySelector('[role="alert"]')?.textContent).toContain(t("note.saveFailed"));
    expect(container.textContent).not.toContain("Access denied");
    // A storage code gets its own sentence and replaces the first notice: never two at once.
    api.writeNote.mockRejectedValue("disk-full");
    await click(button(t("notes.retry")));
    expect(foot?.querySelectorAll('[role="alert"]')).toHaveLength(1);
    expect(foot?.textContent).toContain(t("storage.diskFull"));
    // Once a save works, the error is fixed and goes.
    api.writeNote.mockResolvedValue("v-saved");
    await type("Einkaufen\nneu\nmehr");
    await act(async () => {
      api.handlers.get("flush:hub")?.();
      await Promise.resolve();
    });
    await settle();
    expect(foot?.querySelector('[role="alert"]')).toBeNull();
  });
});

function noteHeading(): Element | null {
  return container.querySelector(".note-heading");
}

async function press(element: Element, key: string, init: KeyboardEventInit = {}) {
  await act(async () => {
    element.dispatchEvent(
      new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }),
    );
    await Promise.resolve();
  });
  await settle();
}

describe("notes area: hangar's narrow layout", () => {
  it("no second title when the first line is the title", async () => {
    // "Einkaufen" starts with the line "Einkaufen": the page shows the text only.
    await render();
    await click(rowButton("Einkaufen"));
    expect(noteHeading()).toBeNull();
    // A note named on its own, with another first line, keeps its large title.
    api.readNote.mockResolvedValueOnce(opened(B, "Projekt", { text: "Erste Zeile\nmehr" }));
    await click(rowButton("Projekt"));
    expect(noteHeading()?.textContent).toBe("Projekt");
    // A note that is still named after its first line shows no title either.
    api.readNote.mockResolvedValueOnce(
      opened(B, "Projekt", { text: "Ganz anders\nmehr", autoTitled: true }),
    );
    await click(rowButton("Einkaufen"));
    await click(rowButton("Projekt"));
    expect(noteHeading()).toBeNull();
    // F2 and "Rename" still show the title field.
    await press(document.body, "F2");
    expect(container.querySelector<HTMLInputElement>(".note-rename")?.value).toBe("Projekt");
  });

  it("gives the focus back to the sidebar's entry after the trash and the settings", async () => {
    await render();
    await click(navItem(t("notes.trash")));
    await click(button(t("notes.back")));
    await frames();
    expect(document.activeElement).toBe(navItem(t("notes.trash")));
    await click(navItem(t("notes.settings")));
    await click(button(t("notes.back")));
    await frames();
    expect(document.activeElement).toBe(navItem(t("notes.settings")));
  });

  it("moves the focus to the editor when a notice goes while its button has it", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    api.writeNote.mockRejectedValue("disk-full");
    await type("Einkaufen\nneu");
    await act(async () => {
      api.handlers.get("flush:hub")?.();
      await Promise.resolve();
    });
    await settle();
    const dismiss = Array.from(
      container.querySelectorAll<HTMLButtonElement>(".notice-float button"),
    ).find((element) => element.getAttribute("aria-label") === t("notes.dismiss"));
    if (!dismiss) throw new Error("dismiss button missing");
    await act(async () => {
      dismiss.focus();
      await Promise.resolve();
    });
    expect(document.activeElement).toBe(dismiss);
    await click(dismiss);
    expect(container.querySelector(".notice-float [role='alert']")).toBeNull();
    expect(document.activeElement).toBe(container.querySelector(".note-editor .cm-content"));
  });

  it("names a note on the desktop, with no footer or status bar beside the notes", async () => {
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint", { onDesktop: true })]);
    api.readNote.mockResolvedValue(opened(A, "Einkaufen", { onDesktop: true }));
    await render();
    await click(rowButton("Einkaufen"));
    expect(container.querySelector(".on-desktop-heading")?.textContent).toBe("Einkaufen");
    expect(container.querySelector("footer")).toBeNull();
  });

  it("lists a new note as soon as it exists", async () => {
    await render();
    await click(button(t("notes.new")));
    api.listNotes.mockResolvedValue([
      row(A, "Notiz 1", "lemon", { updatedAt: 9 }),
      row(B, "Projekt", "sky"),
    ]);
    const loads = api.listNotes.mock.calls.length;
    await type("Neu");
    expect(api.createNote).toHaveBeenCalledTimes(1);
    expect(api.listNotes.mock.calls.length).toBeGreaterThan(loads);
    expect(titles()).toContain("Notiz 1");
  });

  it("names each row's project only in All notes", async () => {
    await render();
    expect(container.querySelector(".note-row-project")).toBeNull();
    await click(navItem(t("note.allNotes")));
    expect(heading()).toBe(t("note.allNotes"));
    expect(chosenTabs()).toEqual([]);
    expect(
      Array.from(container.querySelectorAll(".note-row-project")).map((e) => e.textContent),
    ).toEqual([t("notes.general"), t("notes.general")]);
    await click(tab("private"));
    expect(container.querySelector(".note-row-project")).toBeNull();
  });
});

/** How a person leaves the open note in each look: back to the list, close the sheet, next row. */
async function leaveNote(look: Variant) {
  if (look === "hangarNarrow") {
    await click(button(t("notes.backToList")));
  } else if (look === "paper") {
    const sheet = container.querySelector(".paper-sheet");
    if (!sheet) throw new Error("sheet missing");
    await press(sheet, "Escape");
  } else {
    await click(rowButton("Projekt"));
  }
}

const ALL_LOOKS: readonly Variant[] = ["hangarNarrow", "paper", "hangar"];

describe.each(ALL_LOOKS)("notes area, shared behaviour in the look %s", (look) => {
  it("shows the cursor and the length in a status line below the scrolling page", async () => {
    await render(look);
    await click(rowButton("Einkaufen"));
    await act(async () => {
      editor.options?.onCursor?.({ line: 2, column: 5, selected: 0, length: 1234 });
      await Promise.resolve();
    });
    const footer = container.querySelector<HTMLElement>(".note-pane .cursor-footer");
    if (!footer) throw new Error("status line missing");
    expect(footer.textContent).toContain("Ze 2, Sp 5");
    expect(footer.textContent).toContain("1.234 Zeichen");
    expect(footer.title).toBe("Zeile 2, Spalte 5, 1.234 Zeichen");
    expect(footer.getAttribute("role")).toBe("group");
    expect(footer.getAttribute("aria-label")).toBe(t("footer.label"));
    // Information only: no Tab stop, nothing read aloud on every keystroke. Its one control is
    // the switch for the line numbers.
    expect(footer.querySelector("[tabindex], button:not([role=switch]), [aria-live]")).toBeNull();
    expect(footer.querySelector("[role=switch]")?.getAttribute("aria-label")).toBe(
      t("footer.lineNumbers"),
    );
    expect(footer.hasAttribute("aria-live")).toBe(false);
    // Outside the page that scrolls, so it stays in place.
    expect(footer.closest(".note-body")).toBeNull();
    await act(async () => {
      editor.options?.onCursor?.({ line: 2, column: 9, selected: 4, length: 1234 });
      await Promise.resolve();
    });
    expect(footer.textContent).toContain("(4 ausgewählt)");
  });

  it("saves the open note before it switches to another", async () => {
    await render(look);
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    expect(api.writeNote).not.toHaveBeenCalled();
    await leaveNote(look);
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, A, "Einkaufen\nneu", `v-${A}`);
    if (look === "hangar") {
      const written = api.writeNote.mock.invocationCallOrder[0] ?? Infinity;
      const read = api.readNote.mock.invocationCallOrder[1] ?? -Infinity;
      expect(written).toBeLessThan(read);
    }
  });

  it("leaves an unsaved note only on the second try, after a warning", async () => {
    await render(look);
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    api.writeNote.mockRejectedValue("disk full");
    const now = vi.spyOn(Date, "now").mockReturnValue(5_000_000);
    await leaveNote(look);
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Einkaufen");
    expect(container.querySelector(".note-unsaved")?.textContent).toBe(t("notes.unsaved"));
    expect(container.querySelector(".notes-stuck")?.textContent).toContain(t("notes.leaveUnsaved"));
    now.mockReturnValue(5_005_000);
    await leaveNote(look);
    expect(container.querySelector(".notes-stuck")).toBeNull();
    expect(container.querySelector(".note-unsaved")).toBeNull();
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).not.toBe("Einkaufen");
    now.mockRestore();
  });

  it("offers no new note and says why while the notes are read only", async () => {
    api.getStatus.mockResolvedValue(readOnly);
    await render(look);
    expect(container.querySelector(".ro-chip")?.textContent).toBe(t("notes.readOnlyChip"));
    expect(container.textContent).toContain(t("notes.otherWriter"));
    const create = container.querySelector<HTMLButtonElement>('[data-focus-id="new"]');
    expect(create?.disabled).toBe(true);
  });

  it("keeps one editor per note: a note on the desktop is not edited here", async () => {
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint", { onDesktop: true })]);
    api.readNote.mockResolvedValue(opened(A, "Einkaufen", { onDesktop: true }));
    await render(look);
    await click(rowButton("Einkaufen"));
    expect(container.textContent).toContain(t("notes.onDesktopHint"));
    expect(container.querySelector<HTMLElement>(".note-body")?.hidden).toBe(true);
    expect(container.querySelector(".cm-content")).toBeNull();
    expect(container.querySelector(".cursor-footer")).toBeNull();
  });

  it("deletes from the row's menu and brings the note back with Undo", async () => {
    await render(look);
    const item = rowButton("Projekt").closest("li");
    if (!item) throw new Error("row item missing");
    await act(async () => {
      item.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      await Promise.resolve();
    });
    await click(menuItem(t("notes.delete")));
    expect(api.deleteNote).toHaveBeenCalledWith(GENERAL, B);
    expect(container.textContent).toContain(t("notes.deleted", { title: "Projekt" }));
    await click(button(t("notes.undo")));
    expect(api.restoreNote).toHaveBeenCalledWith(GENERAL, B);
  });
});

/** Opens the right-click menu of a row. */
async function openRowMenu(title: string) {
  const item = rowButton(title).closest("li");
  if (!item) throw new Error("row item missing");
  await act(async () => {
    item.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    await Promise.resolve();
  });
}

describe.each(ALL_LOOKS)("notes area, the archive in the look %s (ADR 0032)", (look) => {
  it("archives from the row's menu, says so and takes it back with Undo", async () => {
    await render(look);
    await openRowMenu("Projekt");
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint")]);
    await click(menuItem(t("archive.move")));
    expect(api.setNoteArchived).toHaveBeenCalledWith(GENERAL, B, true);
    expect(titles()).toEqual(["Einkaufen"]);
    expect(container.textContent).toContain(t("archive.archived", { title: "Projekt" }));
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint"), row(B, "Projekt", "sky")]);
    await click(button(t("notes.undo")));
    expect(api.setNoteArchived).toHaveBeenLastCalledWith(GENERAL, B, false);
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
    // The undo is not undoable again: its notice has no button.
    expect(container.querySelector(".notice-float")?.textContent).toContain(
      t("archive.restored", { title: "Projekt" }),
    );
    expect(() => button(t("notes.undo"))).toThrow();
  });

  it("offers no archive while the notes are read only", async () => {
    api.getStatus.mockResolvedValue(readOnly);
    await render(look);
    await openRowMenu("Projekt");
    expect(() => menuItem(t("archive.move"))).toThrow();
    expect(() => menuItem(t("archive.restore"))).toThrow();
  });

  it("lists the archive in its own place, opens a note and brings one back", async () => {
    api.listArchive.mockResolvedValue([row(B, "Erledigt", "sky", { archived: true })]);
    await render(look);
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
    const opener = navItem(t("archive.title"));
    await click(opener);
    expect(currentPlaces()).toEqual([t("archive.title")]);
    expect(titles()).toEqual(["Erledigt"]);
    api.listArchive.mockResolvedValue([]);
    await click(button(t("archive.restoreNamed", { title: "Erledigt" })));
    expect(api.setNoteArchived).toHaveBeenCalledWith(GENERAL, B, false);
    expect(titles()).toEqual([]);
    expect(container.textContent).toContain(t("archive.empty"));
    // Escape goes back to the list and the focus to the entry that opened the archive.
    const active = document.activeElement ?? document.body;
    await press(active, "Escape");
    await frames();
    expect(container.querySelector(".archive-list")).toBeNull();
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
    expect(document.activeElement).toBe(opener);
  });

  it("deletes one archived note with a double click, not the next one too", async () => {
    api.listArchive.mockResolvedValue([
      row(A, "Einkaufen", "mint", { archived: true, updatedAt: 2 }),
      row(B, "Erledigt", "sky", { archived: true, updatedAt: 1 }),
    ]);
    await render(look);
    await click(navItem(t("archive.title")));
    const trash = (title: string) => {
      const found = container.querySelector<HTMLButtonElement>(
        `[aria-label="${t("archive.deleteNamed", { title })}"]`,
      );
      if (!found) throw new Error("trash missing");
      return found;
    };
    await click(trash("Einkaufen"));
    expect(() => trash("Einkaufen")).toThrow();
    await click(trash("Erledigt"));
    expect(api.deleteNote.mock.calls).toEqual([[GENERAL, A]]);
  });

  it("opens an archived note from the archive without taking it out", async () => {
    api.listArchive.mockResolvedValue([row(B, "Erledigt", "sky", { archived: true })]);
    api.readNote.mockImplementation((_folder: unknown, id: string) =>
      Promise.resolve(opened(id, "Erledigt", { archived: true })),
    );
    await render(look);
    await click(navItem(t("archive.title")));
    const open = container.querySelector<HTMLButtonElement>(".archive-open");
    if (!open) throw new Error("archived row missing");
    await click(open);
    expect(api.readNote).toHaveBeenCalledWith(GENERAL, B);
    expect(api.setNoteArchived).not.toHaveBeenCalled();
    expect(container.querySelector(".archive-list")).toBeNull();
  });

  it("says why the archive is empty and offers the way back", async () => {
    await render(look);
    await click(navItem(t("archive.title")));
    expect(container.textContent).toContain(t("archive.empty"));
    await click(button(t("notes.backToNotes")));
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
  });

  it("deletes from the archive into the trash and keeps the archive's page", async () => {
    api.listArchive.mockResolvedValue([row(B, "Erledigt", "sky", { archived: true })]);
    await render(look);
    await click(navItem(t("archive.title")));
    await click(button(t("archive.deleteNamed", { title: "Erledigt" })));
    expect(api.deleteNote).toHaveBeenCalledWith(GENERAL, B);
    expect(container.querySelector(".archive-list")).not.toBeNull();
    api.listArchive.mockResolvedValue([row(B, "Erledigt", "sky", { archived: true })]);
    await click(button(t("notes.undo")));
    expect(api.restoreNote).toHaveBeenCalledWith(GENERAL, B);
    // Still the archive's page, not an opened note.
    expect(container.querySelector(".archive-list")).not.toBeNull();
    expect(api.readNote).not.toHaveBeenCalled();
  });

  it("brings an archived note out of the archive from its own menu", async () => {
    api.readNote.mockImplementation((_folder: unknown, id: string) =>
      Promise.resolve(opened(id, "Einkaufen", { archived: true })),
    );
    await render(look);
    await click(rowButton("Einkaufen"));
    await click(button(t("notes.more")));
    await click(menuItem(t("archive.restore")));
    expect(api.setNoteArchived).toHaveBeenCalledWith(GENERAL, A, false);
  });

  it("shows a note found in the archive by the button of today again", async () => {
    api.findTodayNote.mockResolvedValue({ id: B, onDesktop: false });
    await render(look);
    const calls = api.listNotes.mock.calls.length;
    await click(button(t("tray.today")));
    expect(api.readNote).toHaveBeenCalledWith(GENERAL, B);
    expect(api.listNotes.mock.calls.length).toBeGreaterThan(calls);
  });
});

/** Types into the notes area's search field and waits for the search. */
async function searchForText(text: string) {
  const search = container.querySelector<HTMLInputElement>('input[type="search"]');
  if (!search) throw new Error("search missing");
  await act(async () => {
    Reflect.set(HTMLInputElement.prototype, "value", text, search);
    search.dispatchEvent(new Event("input", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 250));
  });
  await settle();
}

/** Opens a note from the list and its "..." menu. */
async function openNoteMenu(title: string) {
  await click(rowButton(title));
  await click(button(t("notes.more")));
}

const WORK = { path: "C:\\work" };
/** A project that holds only archived notes: the list counts 0, the archive 1. */
function onlyArchivedProject() {
  api.listNoteFolders.mockResolvedValue([
    { folderKey: "general", path: null, name: null, noteCount: 2, archivedCount: 0, updatedAt: 1 },
    {
      folderKey: "w".repeat(32),
      path: WORK.path,
      name: "work",
      noteCount: 0,
      archivedCount: 1,
      updatedAt: 1,
    },
  ]);
}

describe("notes area, the archive (ADR 0032), follow-up of the review", () => {
  it("keeps a row of the archive when its deletion fails", async () => {
    api.listArchive.mockResolvedValue([row(B, "Erledigt", "sky", { archived: true })]);
    api.deleteNote.mockRejectedValue("io");
    await render("hangar");
    await click(navItem(t("archive.title")));
    await click(button(t("archive.deleteNamed", { title: "Erledigt" })));
    expect(api.deleteNote).toHaveBeenCalledWith(GENERAL, B);
    expect(titles()).toEqual(["Erledigt"]);
  });

  it("titles a fresh quick note from its first line before it is archived", async () => {
    api.readNote.mockResolvedValue(
      opened(B, "Notiz 1", { text: "Ganz anders\nmehr", autoTitled: true }),
    );
    await render("hangar");
    await openNoteMenu("Projekt");
    await click(menuItem(t("archive.move")));
    expect(api.renameNote).toHaveBeenCalledWith(GENERAL, B, "Ganz anders", false);
    expect(api.setNoteArchived).toHaveBeenCalledWith(GENERAL, B, true);
    const renamed = api.renameNote.mock.invocationCallOrder[0] ?? Infinity;
    const archived = api.setNoteArchived.mock.invocationCallOrder[0] ?? 0;
    expect(renamed).toBeLessThan(archived);
    expect(container.querySelector(".notice-float")?.textContent).toContain(
      t("archive.archived", { title: "Ganz anders" }),
    );
    // "Undo" names the note by its new title, too.
    await click(button(t("notes.undo")));
    expect(api.setNoteArchived).toHaveBeenLastCalledWith(GENERAL, B, false);
    expect(container.querySelector(".notice-float")?.textContent).toContain(
      t("archive.restored", { title: "Ganz anders" }),
    );
  });

  it("does not archive a new note that ended up empty: it goes, as on leaving", async () => {
    api.readNote.mockResolvedValue(opened(B, "Notiz 1", { text: "", autoTitled: true }));
    await render("hangar");
    await openNoteMenu("Projekt");
    await click(menuItem(t("archive.move")));
    expect(api.deleteEmptyNote).toHaveBeenCalledWith(GENERAL, B);
    expect(api.setNoteArchived).not.toHaveBeenCalled();
    expect(container.textContent).not.toContain(t("archive.archived", { title: "Notiz 1" }));
  });

  it("saves what was typed before the note is archived", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu getippt");
    await click(button(t("notes.more")));
    await click(menuItem(t("archive.move")));
    const written = api.writeNote.mock.invocationCallOrder[0] ?? Infinity;
    const archived = api.setNoteArchived.mock.invocationCallOrder[0] ?? 0;
    expect(written).toBeLessThan(archived);
  });

  it("keeps the note open and archives nothing when the text cannot be saved", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu getippt");
    api.writeNote.mockRejectedValue("disk full");
    await click(button(t("notes.more")));
    await click(menuItem(t("archive.move")));
    expect(api.setNoteArchived).not.toHaveBeenCalled();
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Einkaufen");
  });

  it("loads the archive's page again with the error's \"Reload list\" button", async () => {
    api.listArchive.mockResolvedValue([row(B, "Erledigt", "sky", { archived: true })]);
    api.setNoteArchived.mockRejectedValue("not-found");
    await render("hangar");
    await click(navItem(t("archive.title")));
    await click(button(t("archive.restoreNamed", { title: "Erledigt" })));
    expect(titles()).toEqual(["Erledigt"]);
    // The note is gone meanwhile; the next listing says so.
    api.listArchive.mockResolvedValue([]);
    const asked = api.listArchive.mock.calls.length;
    await click(button(t("notes.reloadList")));
    expect(api.listArchive.mock.calls.length).toBeGreaterThan(asked);
    expect(titles()).toEqual([]);
  });

  it("saves what is typed while the archiving runs, then closes the note", async () => {
    let finish: (value: boolean) => void = () => undefined;
    api.setNoteArchived.mockImplementation(
      () =>
        new Promise<boolean>((resolve) => {
          finish = resolve;
        }),
    );
    await render("hangar");
    await openNoteMenu("Einkaufen");
    await click(menuItem(t("archive.move")));
    await type("Einkaufen\nwaehrend des Wartens");
    await act(async () => {
      finish(true);
      await Promise.resolve();
    });
    await settle();
    expect(api.writeNote).toHaveBeenLastCalledWith(
      GENERAL,
      A,
      "Einkaufen\nwaehrend des Wartens",
      expect.anything(),
    );
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).not.toBe("Einkaufen");
  });

  it("leaves another note open that was opened while the archiving runs", async () => {
    let finish: (value: boolean) => void = () => undefined;
    api.setNoteArchived.mockImplementation(
      () =>
        new Promise<boolean>((resolve) => {
          finish = resolve;
        }),
    );
    await render("hangar");
    await openNoteMenu("Einkaufen");
    await click(menuItem(t("archive.move")));
    await click(rowButton("Projekt"));
    await act(async () => {
      finish(true);
      await Promise.resolve();
    });
    await settle();
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Projekt");
  });

  it("keeps the note open when the archiving itself fails", async () => {
    api.setNoteArchived.mockRejectedValue("io");
    await render("hangar");
    await openNoteMenu("Einkaufen");
    await click(menuItem(t("archive.move")));
    expect(api.setNoteArchived).toHaveBeenCalledWith(GENERAL, A, true);
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Einkaufen");
    expect(container.textContent).not.toContain(t("archive.archived", { title: "Einkaufen" }));
  });

  it("finds a project of only archived notes in a filter search and in the trash of All notes", async () => {
    onlyArchivedProject();
    await render("hangar");
    await click(navItem(t("note.allNotes")));
    await searchForText("color:sky");
    expect(api.listArchive).toHaveBeenCalledWith(WORK);
    expect(api.listNotes).toHaveBeenCalledWith(WORK);
    await click(navItem(t("notes.trash")));
    expect(api.listTrash).toHaveBeenCalledWith(WORK);
  });

  it("lists the archived notes of a project that has no other note in All notes", async () => {
    onlyArchivedProject();
    await render("hangar");
    await click(navItem(t("note.allNotes")));
    await click(navItem(t("archive.title")));
    expect(api.listArchive).toHaveBeenCalledWith(WORK);
  });

  it("takes an archived note out of the archive when it goes onto the desktop", async () => {
    api.readNote.mockResolvedValue(opened(A, "Einkaufen", { archived: true }));
    await render("hangar");
    await click(rowButton("Einkaufen"));
    const folders = api.listNoteFolders.mock.calls.length;
    // The backend takes the note out of the archive when it goes onto the desktop.
    api.toDesktop.mockImplementation(() => {
      api.readNote.mockResolvedValue(opened(A, "Einkaufen", { onDesktop: true }));
      return Promise.resolve(null);
    });
    await click(button(t("notes.toDesktop")));
    expect(api.toDesktop).toHaveBeenCalledWith(GENERAL, A);
    expect(api.listNoteFolders.mock.calls.length).toBeGreaterThan(folders);
    await click(button(t("notes.more")));
    expect(() => menuItem(t("archive.restore"))).toThrow();
    expect(menuItem(t("archive.move"))).toBeDefined();
  });

  it("puts the focus on the next row after bringing a note back, then on Back", async () => {
    api.listArchive.mockResolvedValue([
      row(A, "Erste", "mint", { archived: true, updatedAt: 9 }),
      row(B, "Zweite", "sky", { archived: true, updatedAt: 5 }),
    ]);
    await render("hangar");
    await click(navItem(t("archive.title")));
    api.listArchive.mockResolvedValue([row(B, "Zweite", "sky", { archived: true, updatedAt: 5 })]);
    await click(button(t("archive.restoreNamed", { title: "Erste" })));
    await frames();
    expect(document.activeElement?.textContent).toContain("Zweite");
    api.listArchive.mockResolvedValue([]);
    await click(button(t("archive.restoreNamed", { title: "Zweite" })));
    await frames();
    expect(document.activeElement).toBe(button(t("notes.back")));
  });

  it("says why nothing can change when the archive's page is read only", async () => {
    api.getStatus.mockResolvedValue(readOnly);
    api.listArchive.mockResolvedValue([row(B, "Erledigt", "sky", { archived: true })]);
    await render("hangar");
    await click(navItem(t("archive.title")));
    expect(container.textContent).toContain(t("archive.readOnly"));
    expect(() => button(t("archive.restoreNamed", { title: "Erledigt" }))).toThrow();
    expect(() => button(t("archive.deleteNamed", { title: "Erledigt" }))).toThrow();
    expect(titles()).toEqual(["Erledigt"]);
  });
});

/** Opens the trash from the sidebar, the same in every look; returns that entry. */
async function openTrash(): Promise<HTMLElement> {
  const entry = navItem(t("notes.trash"));
  await click(entry);
  return entry;
}

describe.each(ALL_LOOKS)("notes area, the trash in the look %s", (look) => {
  it("leaves the trash with Escape and gives the focus back to where it was opened", async () => {
    await render(look);
    const opener = await openTrash();
    expect(container.querySelector(".trash-list")).not.toBeNull();
    const active = document.activeElement ?? document.body;
    await press(active, "Escape");
    await frames();
    expect(container.querySelector(".trash-list")).toBeNull();
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
    expect(document.activeElement).toBe(
      container.querySelector(`[data-focus-id="${opener.dataset.focusId ?? ""}"]`),
    );
  });
});

describe("notes area: switching the look", () => {
  it("keeps the open note and its unsaved text between hangar's layouts", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nnoch nicht gespeichert");
    expect(api.writeNote).not.toHaveBeenCalled();
    expect(container.querySelector(".layout-hangar-narrow")).not.toBeNull();
    windowWidth = WIDE_WIDTH;
    await act(async () => {
      window.dispatchEvent(new Event("resize"));
      await Promise.resolve();
    });
    await settle();
    expect(container.querySelector(".hangar-editor")?.getAttribute("aria-label")).toBe("Einkaufen");
    expect(container.querySelector(".note-editor .cm-content")?.textContent).toBe(
      "Einkaufen\nnoch nicht gespeichert",
    );
    // Typing goes on in the new editor, and everything reaches the same note.
    await type("Einkaufen\nnoch nicht gespeichert\nmehr");
    await act(async () => {
      api.handlers.get("flush:hub")?.();
      await Promise.resolve();
    });
    await settle();
    expect(api.writeNote).toHaveBeenCalledTimes(1);
    expect(api.writeNote).toHaveBeenCalledWith(
      GENERAL,
      A,
      "Einkaufen\nnoch nicht gespeichert\nmehr",
      `v-${A}`,
    );
  });

  it("saves and closes the open note when the look turns to paper, which shows its cards", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nnoch nicht gespeichert");
    expect(api.writeNote).not.toHaveBeenCalled();
    await rerender("paper");
    expect(api.writeNote).toHaveBeenCalledWith(
      GENERAL,
      A,
      "Einkaufen\nnoch nicht gespeichert",
      `v-${A}`,
    );
    expect(container.querySelector(".paper-sheet")).toBeNull();
    expect(container.querySelector(".paper-room")?.hasAttribute("inert")).toBe(false);
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
    // Only a click on a card opens its sheet.
    await click(rowButton("Einkaufen"));
    expect(container.querySelector(".paper-sheet")?.getAttribute("aria-label")).toBe("Einkaufen");
  });

  it("keeps the note open when the look turns back before its save for paper ends", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nunterwegs");
    let finish: (version: string) => void = () => undefined;
    api.writeNote.mockImplementationOnce(
      () =>
        new Promise<string>((resolve) => {
          finish = resolve;
        }),
    );
    await rerender("paper");
    // The save runs; hangar stays drawn with the note until it ends.
    expect(api.writeNote).toHaveBeenCalledTimes(1);
    expect(container.querySelector(".paper-sheet")).toBeNull();
    await rerender("hangar");
    await act(async () => {
      finish(`v2-${A}`);
      await Promise.resolve();
    });
    await settle();
    // Back in hangar, nothing waits to close the note: it stays open, its text saved once.
    expect(container.querySelector(".layout-hangar")).not.toBeNull();
    expect(container.querySelector(".hangar-editor")?.getAttribute("aria-label")).toBe("Einkaufen");
    expect(container.querySelector(".paper-sheet")).toBeNull();
    expect(api.writeNote).toHaveBeenCalledTimes(1);
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, A, "Einkaufen\nunterwegs", `v-${A}`);
    // Typing goes on in the same note.
    await type("Einkaufen\nunterwegs\nweiter");
    await act(async () => {
      api.handlers.get("flush:hub")?.();
      await Promise.resolve();
    });
    await settle();
    expect(api.writeNote).toHaveBeenLastCalledWith(
      GENERAL,
      A,
      "Einkaufen\nunterwegs\nweiter",
      `v2-${A}`,
    );
  });

  it("keeps a note that cannot be saved open when the look turns to paper", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    api.writeNote.mockRejectedValue("disk full");
    await rerender("paper");
    expect(container.querySelector(".paper-sheet")?.getAttribute("aria-label")).toBe("Einkaufen");
    expect(container.querySelector(".note-editor .cm-content")?.textContent).toBe("Einkaufen\nneu");
    expect(container.querySelector(".note-unsaved")?.textContent).toBe(t("notes.unsaved"));
  });

  it("offers the two looks as a radio group and saves the choice at once", async () => {
    await render();
    await openSettings("appearance");
    const radios = Array.from(
      container.querySelectorAll<HTMLInputElement>('input[type="radio"][name="look"]'),
    );
    expect(radios.map((radio) => radio.getAttribute("aria-label"))).toEqual([
      t("look.hangar"),
      t("look.paper"),
    ]);
    expect(radios[0]?.checked).toBe(true);
    await click(radios[1] ?? container);
    expect(api.setSettings).toHaveBeenCalledWith(expect.objectContaining({ look: "paper" }));
  });
});

/** The look switch's radios, in their order. */
function lookRadios(): HTMLButtonElement[] {
  const groups = container.querySelectorAll('.look-switch[role="radiogroup"]');
  expect(groups).toHaveLength(1);
  expect(groups[0]?.getAttribute("aria-label")).toBe(t("settings.look"));
  return Array.from(groups[0]?.querySelectorAll<HTMLButtonElement>('[role="radio"]') ?? []);
}

describe.each(ALL_LOOKS)("notes area, the look switch in the variant %s", (variant) => {
  it("sits once at the top of the notes, names both looks and marks the chosen one", async () => {
    await render(variant);
    const radios = lookRadios();
    expect(radios.map((radio) => radio.getAttribute("aria-label"))).toEqual([
      t("look.hangar"),
      t("look.paper"),
    ]);
    expect(radios.map((radio) => radio.title)).toEqual([t("look.hangar"), t("look.paper")]);
    const chosen = radios.filter((radio) => radio.getAttribute("aria-checked") === "true");
    expect(chosen.map((radio) => radio.dataset.look)).toEqual([
      variant === "paper" ? "paper" : "hangar",
    ]);
    // One Tab stop: the chosen look.
    expect(radios.filter((radio) => radio.tabIndex === 0)).toEqual(chosen);
  });

  it("stays there with a note open", async () => {
    await render(variant);
    await click(rowButton("Einkaufen"));
    if (variant === "paper") {
      // The paper look's sheet is modal: its switch waits behind it, out of reach.
      expect(container.querySelector(".paper-room")?.hasAttribute("inert")).toBe(true);
      expect(container.querySelector(".paper-room .look-switch")).not.toBeNull();
    } else {
      expect(lookRadios()).toHaveLength(2);
    }
  });
});

describe("notes area: the look switch", () => {
  it("chooses paper with a click, saves the open note and shows the cards", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nnoch offen");
    const paper = lookRadios()[1];
    if (!paper) throw new Error("paper radio missing");
    await click(paper);
    expect(api.setSettings).toHaveBeenCalledWith(expect.objectContaining({ look: "paper" }));
    await rerender("paper");
    await frames();
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, A, "Einkaufen\nnoch offen", `v-${A}`);
    expect(container.querySelector(".paper-sheet")).toBeNull();
    const chosen = lookRadios()[1];
    expect(chosen?.getAttribute("aria-checked")).toBe("true");
    expect(document.activeElement).toBe(chosen);
  });

  it("moves the choice with the arrow keys and keeps the focus on the switch", async () => {
    await render();
    const hangar = lookRadios()[0];
    if (!hangar) throw new Error("hangar radio missing");
    hangar.focus();
    await press(hangar, "ArrowRight");
    expect(api.setSettings).toHaveBeenLastCalledWith(expect.objectContaining({ look: "paper" }));
    await rerender("paper");
    const paper = lookRadios()[1];
    expect(paper?.getAttribute("aria-checked")).toBe("true");
    expect(document.activeElement).toBe(paper);
    if (!paper) throw new Error("paper radio missing");
    // Two looks: the arrows wrap around, Home goes to the first.
    await press(paper, "ArrowRight");
    expect(api.setSettings).toHaveBeenLastCalledWith(expect.objectContaining({ look: "hangar" }));
    await press(paper, "Home");
    expect(api.setSettings).toHaveBeenLastCalledWith(expect.objectContaining({ look: "hangar" }));
  });

  it("does nothing when the chosen look is chosen again", async () => {
    await render();
    const hangar = lookRadios()[0];
    if (!hangar) throw new Error("hangar radio missing");
    await click(hangar);
    expect(api.setSettings).not.toHaveBeenCalled();
  });
});

describe("notes area: paper opens a note only by choice", () => {
  it("opens no sheet at the start", async () => {
    await render("paper");
    expect(container.querySelector(".paper-sheet")).toBeNull();
    expect(container.querySelector(".paper-room")?.hasAttribute("inert")).toBe(false);
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
  });

  it("opens the sheet on a click on a card, a native button that Enter clicks too", async () => {
    await render("paper");
    await click(rowButton("Projekt"));
    expect(container.querySelector(".paper-sheet")?.getAttribute("aria-label")).toBe("Projekt");
    const sheet = container.querySelector(".paper-sheet");
    if (!sheet) throw new Error("sheet missing");
    await press(sheet, "Escape");
    expect(container.querySelector(".paper-sheet")).toBeNull();
    const card = rowButton("Einkaufen");
    expect(card.tagName).toBe("BUTTON");
    await click(card);
    expect(container.querySelector(".paper-sheet")?.getAttribute("aria-label")).toBe("Einkaufen");
  });

  it("opens the sheet of a new note to write in", async () => {
    await render("paper");
    await click(button(t("notes.new")));
    expect(container.querySelector(".paper-sheet")).not.toBeNull();
  });

  it("opens the sheet of a note Hangar asks for", async () => {
    api.takeHubRequests.mockResolvedValue([{ kind: "openNote", folder: null, id: B }]);
    await render("paper");
    expect(container.querySelector(".paper-sheet")?.getAttribute("aria-label")).toBe("Projekt");
  });

  it("shows the cards when Hangar shows its project", async () => {
    await render("paper");
    await click(rowButton("Einkaufen"));
    expect(container.querySelector(".paper-sheet")).not.toBeNull();
    api.takeHubRequests.mockResolvedValue([{ kind: "showProject" }]);
    await act(async () => {
      api.handlers.get("hub-requests")?.();
      await Promise.resolve();
    });
    await settle();
    expect(container.querySelector(".paper-sheet")).toBeNull();
  });

  it("shows the cards on the way back from the settings", async () => {
    await render("paper");
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    await openAppMenu(t("menu.file"));
    await click(appMenuItem(t("notes.settings")));
    await frames();
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, A, "Einkaufen\nneu", `v-${A}`);
    await click(button(t("notes.back")));
    await frames();
    expect(container.querySelector(".paper-sheet")).toBeNull();
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
  });

  it("saves and closes the sheet for another level", async () => {
    await render("paper");
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    await pressWindow("1", { code: "Digit1", ctrlKey: true });
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, A, "Einkaufen\nneu", `v-${A}`);
    expect(container.querySelector(".paper-sheet")).toBeNull();
  });

  it("brings a deleted card back with Undo without opening its sheet", async () => {
    await render("paper");
    const item = rowButton("Projekt").closest("li");
    if (!item) throw new Error("card missing");
    await act(async () => {
      item.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      await Promise.resolve();
    });
    await click(menuItem(t("notes.delete")));
    await click(button(t("notes.undo")));
    await frames();
    expect(api.restoreNote).toHaveBeenCalledWith(GENERAL, B);
    expect(api.readNote).not.toHaveBeenCalled();
    expect(container.querySelector(".paper-sheet")).toBeNull();
  });
});

describe("notes area: paper look", () => {
  it("ticks a checklist on its card through the note's whole text", async () => {
    api.readNote.mockResolvedValue(
      opened(A, "Einkaufen", { text: "Einkaufen\n- [x] eins\n- [ ] zwei\nRest" }),
    );
    await render("paper");
    const card = rowButton("Einkaufen").closest(".card");
    const boxes = Array.from(card?.querySelectorAll<HTMLInputElement>(".card-task input") ?? []);
    expect(boxes.map((box) => box.checked)).toEqual([true, false]);
    await click(boxes[1] ?? container);
    expect(api.writeNote).toHaveBeenCalledWith(
      GENERAL,
      A,
      "Einkaufen\n- [x] eins\n- [x] zwei\nRest",
      `v-${A}`,
    );
  });

  const image = `assets/${"a3f0".repeat(16)}.png`;

  // The card shows the backend's preview, which has no image address (`without_images`); the file
  // has the link.
  it.each([
    ["a link without an alternative text", `- [ ] zwei ![](${image})`, "- [ ] zwei "],
    ["a link with an alternative text", `- [ ] ![Plan](${image}) zwei`, "- [ ] Plan zwei"],
    ["a bare address", `- [ ] zwei [y](${image})`, "- [ ] zwei [y]()"],
  ])("ticks a task with %s on its card", async (_name, line, shown) => {
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { preview: `Einkaufen\n${shown}` }),
    ]);
    api.readNote.mockResolvedValue(opened(A, "Einkaufen", { text: `Einkaufen\n${line}` }));
    await render("paper");
    const card = rowButton("Einkaufen").closest(".card");
    await click(card?.querySelector<HTMLInputElement>(".card-task input") ?? container);
    const ticked = line.replace("[ ]", "[x]");
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, A, `Einkaufen\n${ticked}`, `v-${A}`);
  });

  it("ticks two tasks with images one after the other", async () => {
    const lines = (first: string, second: string) =>
      `Einkaufen\n- [${first}] eins ![](${image})\n- [${second}] zwei ![](${image})`;
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { preview: "Einkaufen\n- [ ] eins \n- [ ] zwei " }),
    ]);
    api.readNote.mockResolvedValueOnce(opened(A, "Einkaufen", { text: lines(" ", " ") }));
    api.readNote.mockResolvedValueOnce(opened(A, "Einkaufen", { text: lines("x", " ") }));
    await render("paper");
    const box = (at: number) => {
      const card = rowButton("Einkaufen").closest(".card");
      return card?.querySelectorAll<HTMLInputElement>(".card-task input")[at] ?? container;
    };
    await click(box(0));
    await click(box(1));
    expect(api.writeNote).toHaveBeenLastCalledWith(GENERAL, A, lines("x", "x"), `v-${A}`);
    // The card now holds the full text; its line with the link must still be tickable.
    api.readNote.mockResolvedValueOnce(opened(A, "Einkaufen", { text: lines("x", "x") }));
    await click(box(0));
    expect(api.writeNote).toHaveBeenLastCalledWith(GENERAL, A, lines(" ", "x"), `v-${A}`);
  });

  it("does not write a tick when the line changed meanwhile", async () => {
    api.readNote.mockResolvedValue(
      opened(A, "Einkaufen", { text: "Einkaufen\n- [x] eins\n- [ ] anders" }),
    );
    await render("paper");
    const card = rowButton("Einkaufen").closest(".card");
    const boxes = Array.from(card?.querySelectorAll<HTMLInputElement>(".card-task input") ?? []);
    await click(boxes[1] ?? container);
    expect(api.writeNote).not.toHaveBeenCalled();
  });

  it("opens a note only after a tick on its card is written, so the sheet shows the tick", async () => {
    api.readNote.mockResolvedValue(
      opened(A, "Einkaufen", { text: "Einkaufen\n- [x] eins\n- [ ] zwei" }),
    );
    let release: () => void = () => undefined;
    api.writeNote.mockImplementationOnce(
      () =>
        new Promise<null>((resolve) => {
          release = () => {
            resolve(null);
          };
        }),
    );
    await render("paper");
    const card = rowButton("Einkaufen").closest(".card");
    const boxes = Array.from(card?.querySelectorAll<HTMLInputElement>(".card-task input") ?? []);
    await click(boxes[1] ?? container);
    expect(api.writeNote).toHaveBeenCalledTimes(1);
    const reads = api.readNote.mock.calls.length;
    await click(rowButton("Einkaufen"));
    // The tick is still on its way: opening waits for it instead of reading the old text.
    expect(api.readNote.mock.calls.length).toBe(reads);
    await act(async () => {
      release();
      await Promise.resolve();
    });
    await settle();
    expect(api.readNote.mock.calls.length).toBe(reads + 1);
    expect(container.querySelector(".paper-sheet")).not.toBeNull();
  });

  it("fades a card out only when its lines overflow, and leaves the cut lines out of Tab", async () => {
    const tasks = (count: number) =>
      Array.from({ length: count }, (_, at) => `- [ ] Punkt ${String(at + 1)}`).join("\n");
    api.listNotes.mockResolvedValue([
      row(B, "Projekt", "sky", { preview: `Projekt\n${tasks(8)}` }),
      row(A, "Einkaufen", "mint", { preview: `Einkaufen\n${tasks(6)}` }),
    ]);
    // Layout as the stylesheet makes it: 32 px per checklist line, a body of at most 200 px.
    const LINE = 32;
    const linesOf = (element: Element) =>
      element.classList.contains("card-body") ? element.children.length * LINE : 0;
    const scroll = vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(function (
      this: Element,
    ) {
      return linesOf(this);
    });
    const client = vi
      .spyOn(HTMLElement.prototype, "clientHeight", "get")
      .mockImplementation(function (this: Element) {
        return Math.min(linesOf(this), 200);
      });
    const top = vi.spyOn(HTMLElement.prototype, "offsetTop", "get").mockImplementation(function (
      this: HTMLElement,
    ) {
      const parent = this.parentElement;
      return parent?.classList.contains("card-body") === true
        ? Array.from(parent.children).indexOf(this) * LINE
        : 0;
    });
    const height = vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(LINE);
    try {
      await render("paper");
      const body = (title: string) =>
        rowButton(title).closest(".card")?.querySelector(".card-body");
      // Six lines fit: every one is shown in full, nothing fades.
      expect(body("Einkaufen")?.classList.contains("is-cut")).toBe(false);
      // Eight do not: the body fades out, and the lines in the fade or below it are no Tab stops.
      expect(body("Projekt")?.classList.contains("is-cut")).toBe(true);
      await act(async () => {
        rowButton("Projekt").focus();
        await Promise.resolve();
      });
      expect(rowButton("Projekt").tabIndex).toBe(0);
      const stops = Array.from(
        body("Projekt")?.querySelectorAll<HTMLInputElement>(".card-task input") ?? [],
      ).map((box) => box.tabIndex);
      expect(stops).toEqual([0, 0, 0, 0, 0, -1, -1, -1]);
    } finally {
      scroll.mockRestore();
      client.mockRestore();
      top.mockRestore();
      height.mockRestore();
    }
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });
  /** The backend says the notes changed, so the list loads again. */
  const changed = async () => {
    await act(async () => {
      api.handlers.get("notes-changed")?.();
      await Promise.resolve();
    });
    await settle();
  };

  /** A room of 1000 px with cards 100 px high; jsdom lays nothing out itself. */
  function withBoard(width = 1000) {
    const sizes = {
      offsetWidth: vi.spyOn(HTMLElement.prototype, "offsetWidth", "get"),
      clientWidth: vi.spyOn(HTMLElement.prototype, "clientWidth", "get"),
      offsetHeight: vi.spyOn(HTMLElement.prototype, "offsetHeight", "get"),
    };
    sizes.offsetWidth.mockReturnValue(width);
    sizes.clientWidth.mockReturnValue(width - 20);
    sizes.offsetHeight.mockReturnValue(100);
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(700);
    // The board from 0 to its width; whatever lies left of it is the sidebar.
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(
      new DOMRect(0, 0, width, 700),
    );
  }
  const seatOf = (name: string) => {
    const card = rowButton(name).closest<HTMLElement>(".card");
    if (!card) throw new Error("card missing");
    return card.style.getPropertyValue("translate");
  };
  const pointer = (type: string, x: number, y: number, on: EventTarget = window) =>
    act(async () => {
      on.dispatchEvent(
        new PointerEvent(type, {
          bubbles: true,
          pointerId: 1,
          pointerType: "mouse",
          button: 0,
          clientX: x,
          clientY: y,
        }),
      );
      await Promise.resolve();
    });
  const drag = async (name: string, by: { x: number; y: number }) => {
    await pointer("pointerdown", 100, 100, rowButton(name));
    await pointer("pointermove", 100 + by.x, 100 + by.y);
    await pointer("pointerup", 100 + by.x, 100 + by.y);
    await settle();
  };

  it("moves the focus to the nearest card, and to the ends with Home and End", async () => {
    withBoard();
    const ids = Array.from(
      { length: 7 },
      (_, at) => `00000000-0000-4000-8000-00000000000${String(at + 1)}`,
    );
    api.listNotes.mockResolvedValue(
      ids.map((id, at) => row(id, `Karte ${String(at + 1)}`, "mint")),
    );
    await render("paper");
    const card = (n: number) => rowButton(`Karte ${String(n)}`);
    const step = async (key: string) => {
      await press(document.activeElement ?? document.body, key);
    };
    await act(async () => {
      card(1).focus();
      await Promise.resolve();
    });
    await step("ArrowDown");
    expect(document.activeElement).toBe(card(4));
    await step("ArrowDown");
    expect(document.activeElement).toBe(card(7));
    // Nothing lies below the last one.
    await step("ArrowDown");
    expect(document.activeElement).toBe(card(7));
    await step("ArrowUp");
    expect(document.activeElement).toBe(card(4));
    await step("ArrowRight");
    expect(document.activeElement).toBe(card(5));
    await step("Home");
    expect(document.activeElement).toBe(card(1));
    await step("End");
    expect(document.activeElement).toBe(card(7));
    await step("Home");
    await step("ArrowUp");
    expect(document.activeElement).toBe(container.querySelector(".search input"));
  });

  it("goes through one column in a narrow room, where no card moves", async () => {
    withBoard(500);
    await render("paper");
    expect(container.querySelector(".paper-grid.free")).toBeNull();
    const first = rowButton("Einkaufen");
    first.focus();
    await press(first, "ArrowRight", { altKey: true });
    await drag("Einkaufen", { x: 50, y: 50 });
    expect(api.setNoteCards).not.toHaveBeenCalled();
    await press(first, "ArrowDown");
    expect(document.activeElement).toBe(rowButton("Projekt"));
  });

  it("lays a dragged card where it was dropped, saves the place and opens nothing", async () => {
    withBoard();
    await render("paper");
    expect(seatOf("Einkaufen")).toBe("0px 0px");
    await drag("Einkaufen", { x: 40, y: 200 });
    expect(seatOf("Einkaufen")).toBe("40px 200px");
    expect(api.setNoteCards).toHaveBeenCalledTimes(1);
    const cards = api.setNoteCards.mock.calls[0]?.[0];
    expect(cards).toHaveLength(1);
    expect(cards).toMatchObject([{ folder: GENERAL, id: A, card: { x: 40, y: 200 } }]);
    expect(cards?.[0]?.card?.z).toBeGreaterThan(1_000_000_000);
    expect(container.querySelector(".paper-sheet")).toBeNull();
    expect(container.querySelector(".drag-ghost")).toBeNull();
  });

  it("keeps the new place when an older list arrives, and nothing jumps during a drag", async () => {
    withBoard();
    await render("paper");
    // The list loads again while the card is held: another note comes in before it.
    api.listNotes.mockResolvedValue([
      row(C, "Ideen", "rose"),
      row(A, "Einkaufen", "mint"),
      row(B, "Projekt", "sky"),
    ]);
    const before = seatOf("Projekt");
    await pointer("pointerdown", 100, 100, rowButton("Einkaufen"));
    await pointer("pointermove", 140, 300);
    await changed();
    expect(rowButton("Ideen")).toBeTruthy();
    expect(seatOf("Projekt")).toBe(before);
    // The answer of a load that began before the write ended has the old place.
    let answer: () => void = () => undefined;
    api.setNoteCards.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answer = () => {
            resolve(null);
          };
        }),
    );
    await pointer("pointerup", 140, 300);
    await changed();
    expect(seatOf("Einkaufen")).toBe("40px 200px");
    await act(async () => {
      answer();
      await Promise.resolve();
    });
    await settle();
    expect(seatOf("Einkaufen")).toBe("40px 200px");
  });

  it("puts the card back and says so when the place cannot be saved", async () => {
    withBoard();
    api.setNoteCards.mockRejectedValueOnce("io");
    await render("paper");
    await drag("Einkaufen", { x: 40, y: 200 });
    expect(seatOf("Einkaufen")).toBe("0px 0px");
    expect(container.textContent).toContain(t("cards.notSaved"));
  });

  it("goes back on Escape and outside the board", async () => {
    withBoard();
    await render("paper");
    await pointer("pointerdown", 100, 100, rowButton("Einkaufen"));
    await pointer("pointermove", 300, 300);
    await press(document.body, "Escape");
    await pointer("pointerup", 300, 300);
    await drag("Einkaufen", { x: -300, y: 40 });
    expect(seatOf("Einkaufen")).toBe("0px 0px");
    expect(api.setNoteCards).not.toHaveBeenCalled();
  });

  it("files a card dropped on a category and leaves its place alone", async () => {
    withBoard();
    const work = { id: "c-work", name: "Beruf", color: "sky" };
    api.listCategories.mockResolvedValue([work]);
    api.setNoteCategory.mockResolvedValue([work.id]);
    await render("paper");
    const pill = container.querySelector(".nav-pill");
    if (!pill) throw new Error("pill missing");
    Reflect.set(document, "elementFromPoint", () => pill);
    try {
      await pointer("pointerdown", 100, 100, rowButton("Einkaufen"));
      await pointer("pointermove", 120, 120);
      // Over the board the card shows itself; the label comes with the way to the sidebar.
      expect(container.querySelector(".drag-ghost")).toBeNull();
      await pointer("pointermove", -50, 120);
      expect(container.querySelector(".drag-ghost.over")?.textContent).toBe("Einkaufen");
      await pointer("pointerup", -50, 120);
      await settle();
    } finally {
      Reflect.deleteProperty(document, "elementFromPoint");
    }
    expect(api.setNoteCategory).toHaveBeenCalledWith(GENERAL, A, work.id, true);
    expect(api.setNoteCards).not.toHaveBeenCalled();
    expect(seatOf("Einkaufen")).toBe("0px 0px");
  });

  it("moves the focused card with Alt and the arrows, several steps in one write", async () => {
    withBoard();
    await render("paper");
    vi.useFakeTimers();
    try {
      const card = rowButton("Einkaufen");
      const step = (key: string) =>
        act(async () => {
          const event = new KeyboardEvent("keydown", {
            key,
            altKey: true,
            bubbles: true,
            cancelable: true,
          });
          card.dispatchEvent(event);
          // Alt+Left would leave the page.
          expect(event.defaultPrevented).toBe(true);
          await Promise.resolve();
        });
      await step("ArrowRight");
      await step("ArrowRight");
      await step("ArrowDown");
      expect(seatOf("Einkaufen")).toBe("40px 20px");
      expect(container.textContent).toContain(t("cards.position", { x: 40, y: 20 }));
      expect(api.setNoteCards).not.toHaveBeenCalled();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(500);
      });
      expect(api.setNoteCards).toHaveBeenCalledTimes(1);
      expect(api.setNoteCards.mock.calls[0]?.[0]).toMatchObject([
        { id: A, card: { x: 40, y: 20 } },
      ]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("moves every selected card together", async () => {
    withBoard();
    await render("paper");
    await clickWith(rowButton("Einkaufen"), COMMAND);
    await clickWith(rowButton("Projekt"), COMMAND);
    const from = seatOf("Projekt");
    expect(from).toBe("290px 28px");
    await drag("Einkaufen", { x: 30, y: 50 });
    expect(seatOf("Einkaufen")).toBe("30px 50px");
    expect(seatOf("Projekt")).toBe("320px 78px");
    expect(api.setNoteCards.mock.calls[0]?.[0]).toHaveLength(2);
    expect(selectedTitles()).toHaveLength(2);
  });

  describe("the choice of how cards move", () => {
    const mode = (name: "fixed" | "snap" | "free") => {
      const radio = container.querySelector<HTMLElement>(`[data-card-mode="${name}"]`);
      if (!radio) throw new Error("switch missing");
      return radio;
    };
    const landings = () =>
      Array.from(container.querySelectorAll<HTMLElement>(".card-landing")).map((each) =>
        each.style.getPropertyValue("translate"),
      );

    it("is a radio group for mouse and arrow keys, free at first, away in a narrow room", async () => {
      withBoard();
      await render("paper");
      expect(mode("free").getAttribute("aria-checked")).toBe("true");
      expect(mode("free").tabIndex).toBe(0);
      expect(mode("snap").tabIndex).toBe(-1);
      expect(mode("snap").getAttribute("aria-label")).toBe(t("cards.snap"));
      expect(mode("snap").title).toContain(t("cards.snapHint"));
      await press(mode("free"), "ArrowLeft");
      expect(document.activeElement).toBe(mode("snap"));
      expect(api.setCardMode).toHaveBeenLastCalledWith("snap");
      await press(mode("snap"), "Home");
      expect(mode("fixed").getAttribute("aria-checked")).toBe("true");
      expect(api.setCardMode).toHaveBeenLastCalledWith("fixed");
    });

    it("is away in a narrow room", async () => {
      withBoard(500);
      await render("paper");
      expect(container.querySelector(".card-modes")).toBeNull();
    });

    it("moves nothing on a fixed board and still files a card in a category", async () => {
      withBoard();
      const work = { id: "c-work", name: "Beruf", color: "sky" };
      api.listCategories.mockResolvedValue([work]);
      api.setNoteCategory.mockResolvedValue([work.id]);
      await render("paper");
      await drag("Projekt", { x: 300, y: 200 });
      const places = [seatOf("Einkaufen"), seatOf("Projekt")];
      expect(container.querySelector(".cards-tidy")).not.toBeNull();
      api.setNoteCards.mockClear();
      await click(mode("fixed"));
      expect([seatOf("Einkaufen"), seatOf("Projekt")]).toEqual(places);
      expect(container.querySelector(".cards-tidy")).toBeNull();
      await drag("Einkaufen", { x: 40, y: 200 });
      await press(rowButton("Einkaufen"), "ArrowRight", { altKey: true });
      expect([seatOf("Einkaufen"), seatOf("Projekt")]).toEqual(places);
      expect(api.setNoteCards).not.toHaveBeenCalled();

      const pill = container.querySelector(".nav-pill");
      if (!pill) throw new Error("pill missing");
      Reflect.set(document, "elementFromPoint", () => pill);
      try {
        await drag("Einkaufen", { x: -150, y: 20 });
      } finally {
        Reflect.deleteProperty(document, "elementFromPoint");
      }
      expect(api.setNoteCategory).toHaveBeenCalledWith(GENERAL, A, work.id, true);
      expect(api.setNoteCards).not.toHaveBeenCalled();
    });

    it("outlines where a card snaps to and lays it there", async () => {
      withBoard();
      await render("paper");
      await click(mode("snap"));
      expect(api.setNoteCards).not.toHaveBeenCalled();
      await pointer("pointerdown", 100, 100, rowButton("Einkaufen"));
      await pointer("pointermove", 100 + 250, 100 + 211);
      expect(landings()).toEqual(["290px 220px"]);
      // Outside the board nothing is laid down.
      await pointer("pointermove", -50, 311);
      expect(landings()).toEqual([]);
      await pointer("pointermove", 100 + 250, 100 + 211);
      await pointer("pointerup", 100 + 250, 100 + 211);
      await settle();
      expect(landings()).toEqual([]);
      expect(seatOf("Einkaufen")).toBe("290px 220px");
      expect(api.setNoteCards).toHaveBeenCalledTimes(1);
      // Onto the placed card: the nearest free place in its column.
      await drag("Projekt", { x: 295, y: 240 });
      const [x, y] = seatOf("Projekt").split(" ").map(parseFloat);
      expect(x).toBe(290);
      expect(Math.abs((y ?? 0) - 220)).toBeGreaterThanOrEqual(110);
      await press(rowButton("Einkaufen"), "ArrowRight", { altKey: true });
      expect(seatOf("Einkaufen")).toBe("580px 220px");
    });

    it("points to an outline out of sight and scrolls to the card once it is dropped", async () => {
      withBoard();
      api.listNotes.mockResolvedValue([
        row(A, "Einkaufen", "mint", { card: { x: 0, y: 0, z: 1 } }),
        // The second column is full far below the 700 px in sight.
        ...Array.from({ length: 12 }, (_, n) =>
          row(
            `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`,
            `Karte ${String(n)}`,
            "sky",
            { card: { x: 290, y: n * 120, z: n + 2 } },
          ),
        ),
      ]);
      await render("paper");
      await click(mode("snap"));
      const room = container.querySelector(".paper-board");
      if (!room) throw new Error("board missing");
      room.scrollTop = 0;
      await pointer("pointerdown", 100, 100, rowButton("Einkaufen"));
      await pointer("pointermove", 390, 600);
      // The middle of the column: the free place is above or below, both out of sight.
      expect(landings()).toEqual(["290px 1440px"]);
      const hint = container.querySelector(".landing-way");
      expect(hint?.classList.contains("down")).toBe(true);
      expect(hint?.getAttribute("aria-hidden")).toBe("true");
      await pointer("pointermove", 110, 110);
      expect(container.querySelector(".landing-way")).toBeNull();
      await pointer("pointermove", 390, 600);
      await pointer("pointerup", 390, 600);
      await settle();
      expect(container.querySelector(".landing-way")).toBeNull();
      expect(seatOf("Einkaufen")).toBe("290px 1440px");
      expect(room.scrollTop).toBe(1440 + 100 + 10 - 700);
    });

    it("keeps the choice while the app runs when it could not be stored", async () => {
      withBoard();
      api.setCardMode.mockRejectedValue("io");
      await render("paper");
      await click(mode("snap"));
      expect(mode("snap").getAttribute("aria-checked")).toBe("true");
    });
  });

  /** The hook alone, with `count` placed cards: a board of thousands is slow to draw here. */
  async function withPlaces(count: number) {
    const place = (at: number) => ({ x: at % 700, y: at * 3, z: at });
    const listed = Array.from({ length: count }, (_, at) =>
      row(
        `00000000-0000-4000-8000-${String(at).padStart(12, "0")}`,
        `Karte ${String(at)}`,
        "mint",
        { card: place(at) },
      ),
    );
    const env = {
      t,
      inform: vi.fn<(notice: Notice) => void>(),
      report: vi.fn<(notice: Notice) => void>(),
      dismiss: vi.fn<(notice: Notice) => void>(),
      fail: vi.fn<(error: unknown) => void>(),
      store: vi.fn<(places: ReadonlyMap<string, CardPlace | null>) => void>(),
      reload: vi.fn<() => void>(),
    };
    let run: () => void = () => undefined;
    let shownPlaces: () => (CardPlace | null)[] = () => [];
    function Probe() {
      const places = useCardPlaces(env);
      const rows = listed.map((each) => ({
        folder: GENERAL,
        id: each.id,
        card: each.card ?? null,
      }));
      run = () => {
        places.tidy(rows);
      };
      shownPlaces = () => places.shown(rows).map(({ card }) => card);
      return null;
    }
    const root = createRoot(document.createElement("div"));
    const step = async (action: () => void) => {
      await act(async () => {
        action();
        await Promise.resolve();
      });
      await settle();
    };
    await step(() => {
      root.render(<Probe />);
    });
    return {
      env,
      listed,
      place,
      tidy: () =>
        step(() => {
          run();
        }),
      undo: () =>
        step(() => {
          env.inform.mock.calls[0]?.[0].action?.run();
        }),
      shown: () => shownPlaces(),
      sent: () => api.setNoteCards.mock.calls.map(([cards]) => cards),
      end: () =>
        step(() => {
          root.unmount();
        }),
    };
  }

  it("tidies up in parts of 5000 cards, and Undo lays them back", async () => {
    const { place, tidy, undo, sent, end } = await withPlaces(5002);
    await tidy();
    expect(sent().map((cards) => cards.length)).toEqual([5000, 2]);
    expect(
      sent()
        .flat()
        .every(({ card }) => card === null),
    ).toBe(true);
    await undo();
    expect(sent().map((cards) => cards.length)).toEqual([5000, 2, 5000, 2]);
    expect(sent()[3]?.[1]?.card).toEqual(place(5001));
    await end();
  });

  it("says that only a part was saved, and loads what is there now", async () => {
    const { env, place, tidy, shown, end } = await withPlaces(5002);
    api.setNoteCards.mockResolvedValueOnce(null).mockRejectedValueOnce("io");
    await tidy();
    expect(env.report).toHaveBeenCalledTimes(1);
    expect(env.report.mock.calls[0]?.[0].message).toBe(t("cards.partlySaved"));
    expect(env.reload).toHaveBeenCalledTimes(1);
    // The first part stays at its new place, the rest is back.
    expect(env.store.mock.calls[0]?.[0].size).toBe(5000);
    expect(shown()[0]).toBeNull();
    expect(shown()[5001]).toEqual(place(5001));
    await end();
  });

  it("lays the others back on Undo when one of the notes was deleted meanwhile", async () => {
    const { env, listed, place, tidy, undo, sent, shown, end } = await withPlaces(3);
    await tidy();
    // One of the two left is in the archive, which is not gone.
    api.listNotes.mockResolvedValue(listed.slice(2));
    api.listArchive.mockResolvedValue(listed.slice(0, 1));
    api.setNoteCards.mockRejectedValueOnce("not-found");
    await undo();
    expect(sent().map((cards) => cards.length)).toEqual([3, 3, 2]);
    expect(sent()[2]?.map(({ card }) => card)).toEqual([place(0), place(2)]);
    expect(shown()[2]).toEqual(place(2));
    expect(env.report).not.toHaveBeenCalled();
    await end();
  });

  /** A board far taller than its room, with the card "Projekt" alone at its lower end. */
  async function withFarCard() {
    withBoard();
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint"),
      row(B, "Projekt", "sky", { card: { x: 300, y: 2400, z: 5 } }),
    ]);
    await render("paper");
    const room = container.querySelector(".paper-board");
    if (!room) throw new Error("board missing");
    expect(room.scrollTop).toBe(0);
    return room;
  }

  it("scrolls to a card far below that a search leaves alone", async () => {
    const room = await withFarCard();
    vi.mocked(searchNotes).mockResolvedValue([
      {
        path: null,
        folderKey: "general",
        id: B,
        title: "Projekt",
        updatedAt: 1,
        color: "sky",
        onDesktop: false,
        excerpt: "",
        card: { x: 300, y: 2400, z: 5 },
      },
    ]);
    try {
      await searchForText("Projekt");
      expect(seatOf("Projekt")).toBe("300px 2400px");
      // The room is 700 px high; the card ends 10 px above its lower edge.
      expect(room.scrollTop).toBe(2400 + 100 + 10 - 700);
    } finally {
      vi.mocked(searchNotes).mockResolvedValue([]);
    }
  });

  it("scrolls to a card far below that a filter leaves alone, not when the list loads again", async () => {
    const room = await withFarCard();
    await click(navColor("Arbeit"));
    expect(room.scrollTop).toBe(2400 + 100 + 10 - 700);
    room.scrollTop = 0;
    await changed();
    expect(room.scrollTop).toBe(0);
    await click(button(t("nav.colorsClear")));
    expect(room.scrollTop).toBe(0);
  });

  it("offers to tidy up only while a card has its own place", async () => {
    withBoard();
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { card: { x: 400, y: 300, z: 2 } }),
      row(B, "Projekt", "sky"),
    ]);
    await render("paper");
    expect(seatOf("Einkaufen")).toBe("400px 300px");
    await click(button(t("cards.tidy")));
    expect(api.setNoteCards).toHaveBeenLastCalledWith([{ folder: GENERAL, id: A, card: null }]);
    expect(seatOf("Einkaufen")).toBe("0px 0px");
    expect(container.querySelector(".cards-tidy")).toBeNull();
    // The button is gone, so the focus is on a card.
    expect(document.activeElement?.classList.contains("card-open")).toBe(true);
    await click(button(t("notes.undo")));
    expect(seatOf("Einkaufen")).toBe("400px 300px");
  });

  it("lays the trash on the table", async () => {
    await render("paper");
    await openTrash();
    expect(container.querySelector(".notes-area.single.on-table .trash-list")).not.toBeNull();
  });

  it("closes the sheet with Escape and gives the focus back to the card", async () => {
    await render("paper");
    await click(rowButton("Projekt"));
    const sheet = container.querySelector(".paper-sheet");
    expect(sheet?.getAttribute("role")).toBe("dialog");
    expect(sheet?.getAttribute("aria-modal")).toBe("true");
    if (!sheet) throw new Error("sheet missing");
    await press(sheet, "Escape");
    await frames();
    expect(container.querySelector(".paper-sheet")).toBeNull();
    expect(document.activeElement).toBe(rowButton("Projekt"));
  });
});

describe("notes area: hangar look", () => {
  it("filters by the colors of the sidebar and says notices in the floating notice", async () => {
    await render("hangar");
    const sky = navColor("Arbeit");
    await click(sky);
    expect(sky.getAttribute("aria-pressed")).toBe("true");
    expect(titles()).toEqual(["Projekt"]);
    await press(rowButton("Projekt"), "Delete");
    expect(api.deleteNote).toHaveBeenCalledWith(GENERAL, B);
    expect(container.querySelector(".notice-float")?.textContent).toContain(
      t("notes.deleted", { title: "Projekt" }),
    );
  });

  it("shows the progress once, in the note's header, at any note column width", async () => {
    api.readNote.mockResolvedValue(
      opened(B, "Projekt", { text: "Projekt\n- [x] eins\n- [ ] zwei" }),
    );
    // "Projekt" is shown with or without the color the tests before may have left chosen.
    await render("hangar");
    await click(rowButton("Projekt"));
    expect(container.querySelectorAll(".hangar-head .note-progress")).toHaveLength(1);
    expect(container.querySelectorAll(".notice-float .note-progress")).toHaveLength(0);
  });

  it("shows the trash beside the sidebar, and a color there leads back to the notes", async () => {
    await render("hangar");
    // The chosen colors outlive a window; start without one.
    if (navColor("Arbeit").getAttribute("aria-pressed") === "true") await click(navColor("Arbeit"));
    const area = currentPlaces();
    await openTrash();
    expect(container.querySelector(".notes-shell .shell-main .trash-list")).not.toBeNull();
    expect(container.querySelector(".hangar-list")).toBeNull();
    expect(currentPlaces()).toEqual([t("notes.trash")]);
    await click(navColor("Arbeit"));
    expect(container.querySelector(".trash-list")).toBeNull();
    expect(titles()).toEqual(["Projekt"]);
    expect(currentPlaces()).toEqual(area);
    await click(navColor("Arbeit"));
  });
});

async function flushHub() {
  await act(async () => {
    api.handlers.get("flush:hub")?.();
    await Promise.resolve();
  });
  await settle();
}

function alertText(): string {
  return container.querySelector("[role='alert']")?.textContent ?? "";
}

describe("notes area: a note changed outside", () => {
  it("saves with the version it was read with, then with the one each save answers", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    api.writeNote.mockResolvedValueOnce("v-1").mockResolvedValueOnce("v-2");
    await type("Einkaufen\neins");
    await flushHub();
    await type("Einkaufen\nzwei");
    await flushHub();
    expect(api.writeNote.mock.calls).toEqual([
      [GENERAL, A, "Einkaufen\neins", `v-${A}`],
      [GENERAL, A, "Einkaufen\nzwei", "v-1"],
    ]);
  });

  it("has every typed and appended text on disk exactly once, in any order (ADR 0068)", async () => {
    for (let seed = 1; seed <= 25; seed++) {
      const random = seeded(seed);
      const start = opened(A, "Einkaufen");
      const disk = slowDisk(start.text, start.version);
      api.readNote.mockResolvedValue(start);
      await render();
      await click(rowButton("Einkaufen"));
      api.readNote.mockImplementation(async () => ({ ...start, ...(await disk.read()) }));
      api.writeNote.mockImplementation(
        (_folder: unknown, _id: string, text: string, base: string) => disk.write(text, base),
      );
      const step = async (fail = false) => {
        const next = disk.next();
        if (next === null) return false;
        await act(async () => {
          next(fail);
          await Promise.resolve();
        });
        await settle();
        return true;
      };
      const drain = async () => {
        for (let round = 0; round < 4; round++) {
          await flushHub();
          while (await step());
        }
      };
      const outside = async () => {
        await act(async () => {
          api.handlers.get("notes-changed")?.();
          await Promise.resolve();
        });
        await settle();
      };
      const written: string[] = [];
      let appends = 0;
      for (let move = 0; move < 40; move++) {
        const what = random(10);
        if (what < 3) {
          const token = `t${String(move)}`;
          written.push(token);
          const lines = editor.text.split("\n");
          const at = random(lines.length);
          editor.text = lines
            .map((line, index) => (index === at ? `${line} ${token}` : line))
            .join("\n");
          await type(editor.text);
        } else if (what === 3 && appends < 3) {
          appends += 1;
          written.push(`a${String(move)}`);
          disk.append(`a${String(move)}`);
        } else if (what === 4) {
          await flushHub();
        } else if (what === 5) {
          await outside();
        } else {
          await step(random(6) === 0);
        }
      }
      await drain();
      await outside();
      await drain();
      for (const token of written) {
        expect(timesIn(disk.text(), token), `seed ${String(seed)}: ${token}`).toBe(1);
      }
      act(() => {
        root.unmount();
      });
      container.remove();
    }
  }, 120_000);

  it("keeps the typed text and one appended outside without asking (ADR 0068)", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    const shown = editor.text;
    api.writeNote.mockRejectedValueOnce("changed").mockResolvedValue("v-10");
    api.readNote.mockResolvedValue(
      opened(A, "Einkaufen", { text: `${shown}\n\nclip\n`, version: "v-9" }),
    );
    await type("Einkaufen\nmeine Fassung");
    await flushHub();
    const merged = "Einkaufen\nmeine Fassung\n\nclip\n";
    expect(api.writeNote).toHaveBeenLastCalledWith(GENERAL, A, merged, "v-9");
    expect(editor.text).toBe(merged);
    expect(container.querySelector(".note-unsaved")).toBeNull();
  });

  it("keeps the text, offers reload and copy, and reloads only after asking", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    api.writeNote.mockRejectedValue("changed");
    await type("Einkaufen\nmeine Fassung");
    await flushHub();
    expect(alertText()).toContain(t("error.changed"));
    expect(alertText()).not.toContain("changed");
    expect(container.querySelector(".note-unsaved")?.textContent).toBe(t("notes.unsaved"));
    expect(api.noteFlushed).toHaveBeenLastCalledWith(false);
    await click(button(t("notes.copyMarkdown")));
    expect(api.copyText).toHaveBeenCalledWith("Einkaufen\nmeine Fassung");
    expect(alertText()).toContain(t("notes.copied"));
    // Nothing more is sent: every save would be refused the same way.
    await type("Einkaufen\nmeine Fassung, mehr");
    await flushHub();
    expect(api.writeNote).toHaveBeenCalledTimes(1);
    // "Reload" asks in the notice first; going back changes nothing.
    await click(button(t("notes.reloadNote")));
    expect(alertText()).toContain(t("notes.reloadDiscards"));
    // The start, and the look whether the file was only appended to (ADR 0068).
    expect(api.readNote).toHaveBeenCalledTimes(2);
    await click(button(t("notes.reloadCancel")));
    expect(alertText()).toContain(t("error.changed"));
    // The start, and the look whether the file was only appended to (ADR 0068).
    expect(api.readNote).toHaveBeenCalledTimes(2);
    // Confirmed: the note as its file is now, and saving goes on with that version.
    api.readNote.mockResolvedValue(opened(A, "Einkaufen", { text: "Von außen", version: "v-9" }));
    api.writeNote.mockResolvedValue("v-10");
    await click(button(t("notes.reloadNote")));
    await click(button(t("notes.reloadConfirm")));
    expect(api.readNote).toHaveBeenCalledTimes(3);
    expect(editor.text).toBe("Von außen");
    expect(container.querySelector(".notice-float [role='alert']")).toBeNull();
    expect(container.querySelector(".note-unsaved")).toBeNull();
    await type("Von außen\nweiter");
    await flushHub();
    expect(api.writeNote).toHaveBeenLastCalledWith(GENERAL, A, "Von außen\nweiter", "v-9");
    expect(api.noteFlushed).toHaveBeenLastCalledWith(true);
  });

  it("leaves a note changed outside only on the second try, as after any failed save", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    api.writeNote.mockRejectedValue("changed");
    await type("Einkaufen\nmeine Fassung");
    const now = vi.spyOn(Date, "now").mockReturnValue(8_000_000);
    await click(rowButton("Projekt"));
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Einkaufen");
    expect(container.querySelector(".notes-stuck")?.textContent).toContain(t("notes.leaveUnsaved"));
    now.mockReturnValue(8_004_000);
    await click(rowButton("Projekt"));
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Projekt");
    expect(container.querySelector(".notes-stuck")).toBeNull();
    now.mockRestore();
    // Back on the note, it saves again with the version it is read with now.
    api.writeNote.mockResolvedValue("v-saved");
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    await flushHub();
    expect(api.writeNote).toHaveBeenLastCalledWith(GENERAL, A, "Einkaufen\nneu", `v-${A}`);
  });

  /** Types this person's text; the stand-in editor is told that it holds it. */
  async function typeMine() {
    editor.text = "Einkaufen\nmeine Fassung";
    await type(editor.text);
  }

  /** The note as another program left it: every reading answers this text and version. */
  function changedByOthers() {
    api.readNote.mockResolvedValue(
      opened(A, "Einkaufen", { text: "Einkaufen\nfremder Text", version: "v-9" }),
    );
    api.writeNote.mockRejectedValue("changed");
  }

  /** The person's text still stands with its warning, and nothing went over the other text. */
  async function keepsTheText(writes: number) {
    expect(editor.text).toBe("Einkaufen\nmeine Fassung");
    expect(alertText()).toContain(t("error.changed"));
    expect(container.querySelector(".note-unsaved")).not.toBeNull();
    // Even a backend that took a save now would get none: the text rests on the old version.
    api.writeNote.mockResolvedValue("v-10");
    await flushHub();
    expect(api.writeNote).toHaveBeenCalledTimes(writes);
    for (const call of api.writeNote.mock.calls) expect(call[3]).toBe(`v-${A}`);
  }

  it("keeps the refused text when the open note's row is clicked again", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    changedByOthers();
    await typeMine();
    await flushHub();
    expect(alertText()).toContain(t("error.changed"));
    await click(rowButton("Einkaufen"));
    await keepsTheText(1);
  });

  it("keeps the text when only the click on the open note's row finds the change", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    changedByOthers();
    await typeMine();
    expect(api.writeNote).not.toHaveBeenCalled();
    await click(rowButton("Einkaufen"));
    await keepsTheText(1);
  });

  it("keeps words typed while the click on the open note reads it again", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    let answer: (note: OpenedNote) => void = () => undefined;
    api.readNote.mockReturnValue(
      new Promise<OpenedNote>((resolve) => {
        answer = resolve;
      }),
    );
    await click(rowButton("Einkaufen"));
    await typeMine();
    api.writeNote.mockRejectedValue("changed");
    await act(async () => {
      answer(opened(A, "Einkaufen", { text: "Einkaufen\nfremder Text", version: "v-9" }));
      await Promise.resolve();
    });
    await flushHub();
    await keepsTheText(1);
  });

  it("keeps the refused text when the list says the note is on the desktop now", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    changedByOthers();
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { onDesktop: true }),
      row(B, "Projekt", "sky"),
    ]);
    // The refused save loads the list again, which shows the note as opened elsewhere.
    await typeMine();
    await flushHub();
    await frames();
    await keepsTheText(1);
  });

  it("deletes no note whose text could not be saved", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    changedByOthers();
    await typeMine();
    await openRowMenu("Einkaufen");
    await click(menuItem(t("notes.delete")));
    expect(api.deleteNote).not.toHaveBeenCalled();
    await keepsTheText(1);
  });

  it("does not set a tick on a card whose note changed outside, and shows it as it is now", async () => {
    api.readNote.mockResolvedValue(
      opened(A, "Einkaufen", { text: "Einkaufen\n- [x] eins\n- [ ] zwei", version: "v-3" }),
    );
    api.writeNote.mockRejectedValue("changed");
    await render("paper");
    const loads = api.listNotes.mock.calls.length;
    const boxes = () =>
      Array.from(
        rowButton("Einkaufen")
          .closest(".card")
          ?.querySelectorAll<HTMLInputElement>(".card-task input") ?? [],
      );
    await click(boxes()[1] ?? container);
    expect(api.writeNote).toHaveBeenCalledWith(
      GENERAL,
      A,
      "Einkaufen\n- [x] eins\n- [x] zwei",
      "v-3",
    );
    expect(api.listNotes.mock.calls.length).toBeGreaterThan(loads);
    expect(boxes().map((box) => box.checked)).toEqual([true, false]);
    expect(alertText()).toContain(t("error.changed"));
  });
});

describe.each(ALL_LOOKS)("notes area, a row after a change outside in the look %s", (look) => {
  /** The text of a note's row, or its card in the paper look. */
  const rowText = (title: string) =>
    rowButton(title).closest("li, .card")?.textContent ?? rowButton(title).textContent;

  /** Saves one version of Einkaufen, then has the next save refused as changed outside. */
  async function changeOutside() {
    await render(look);
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nmeine Fassung eins");
    await flushHub();
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { preview: "Einkaufen\nVon der Platte" }),
      row(B, "Projekt", "sky"),
    ]);
    api.writeNote.mockRejectedValue("changed");
    await type("Einkaufen\nmeine Fassung zwei");
    await flushHub();
    expect(alertText()).toContain(t("error.changed"));
  }

  it("shows the text on disk once the save is refused and after the second switch", async () => {
    await changeOutside();
    expect(rowText("Einkaufen")).toContain("Von der Platte");
    const now = vi.spyOn(Date, "now").mockReturnValue(9_000_000);
    await leaveNote(look);
    now.mockReturnValue(9_004_000);
    await leaveNote(look);
    now.mockRestore();
    expect(container.querySelector(".notes-stuck")).toBeNull();
    expect(rowText("Einkaufen")).toContain("Von der Platte");
    expect(rowText("Einkaufen")).not.toContain("meine Fassung");
  });

  it("shows the text on disk after Reload", async () => {
    await changeOutside();
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { preview: "Einkaufen\nNeu geladen" }),
      row(B, "Projekt", "sky"),
    ]);
    api.readNote.mockResolvedValue(opened(A, "Einkaufen", { text: "Einkaufen\nNeu geladen" }));
    await click(button(t("notes.reloadNote")));
    await click(button(t("notes.reloadConfirm")));
    expect(editor.text).toBe("Einkaufen\nNeu geladen");
    expect(rowText("Einkaufen")).toContain("Neu geladen");
  });
});

describe("notes area: small fixes", () => {
  it("says why start with the system could not be changed, in its own sentence", async () => {
    api.setAutostart.mockRejectedValue("autostart");
    await render();
    await click(navItem(t("notes.settings")));
    const box = Array.from(container.querySelectorAll<HTMLLabelElement>("label")).find((label) =>
      label.textContent.includes(t("settings.autostart")),
    );
    const input = box?.querySelector("input");
    if (!input) throw new Error("autostart switch missing");
    await click(input);
    expect(container.textContent).toContain(t("error.autostart"));
    expect(container.textContent).not.toContain(t("settings.failed"));
  });

  /** ADR 0012: the key combination is a choice of three; one another program holds is a hint. */
  it("offers the key combination for a new note and says calmly when it is taken", async () => {
    stored = { newNoteShortcut: "win-alt-n", newNoteShortcutState: "active" };
    const applyShortcut = vi.fn();
    api.setNewNoteShortcut.mockResolvedValue({
      newNoteShortcut: "win-shift-alt-n",
      newNoteShortcutState: "taken",
    });
    await render("hangarNarrow", { applyShortcut });
    await openSettings("shortcuts");
    const field = Array.from(container.querySelectorAll<HTMLLabelElement>("label")).find((label) =>
      label.textContent.includes(t("settings.newNoteShortcut")),
    );
    const select = field?.querySelector("select");
    if (!field || !select) throw new Error("key combination missing");
    expect(select.value).toBe("win-alt-n");
    expect(Array.from(select.options, (option) => option.value)).toEqual([
      "win-alt-n",
      "win-shift-alt-n",
      "off",
    ]);
    expect(select.options[2]?.textContent).toBe(t("settings.newNoteShortcutOff"));
    expect(field.textContent).toContain(t("settings.newNoteShortcutHint"));
    // Named by its title alone; the hint is its description, not part of the name.
    const name = document.getElementById(select.getAttribute("aria-labelledby") ?? "");
    expect(name?.textContent).toBe(t("settings.newNoteShortcut"));
    const hint = document.getElementById(select.getAttribute("aria-describedby") ?? "");
    expect(hint?.textContent).toBe(t("settings.newNoteShortcutHint"));
    await act(async () => {
      select.value = "win-shift-alt-n";
      select.dispatchEvent(new Event("change", { bubbles: true }));
      await Promise.resolve();
    });
    await settle();
    expect(api.setNewNoteShortcut).toHaveBeenCalledWith("win-shift-alt-n");
    expect(applyShortcut).toHaveBeenCalledWith({
      newNoteShortcut: "win-shift-alt-n",
      newNoteShortcutState: "taken",
    });
    expect(container.querySelector(".error-text")).toBeNull();
  });

  it("shows the hint for a taken combination in place of the usual one", async () => {
    stored = { newNoteShortcut: "win-alt-n", newNoteShortcutState: "taken" };
    await render();
    await openSettings("shortcuts");
    expect(container.textContent).toContain(t("settings.newNoteShortcutTaken"));
    expect(container.textContent).not.toContain(t("settings.newNoteShortcutHint"));
  });

  /** ADR 0035: Wayland delivers global keys unreliably; the clipboard note is off on Linux. */
  it("says honestly where a combination is unreliable or not available", async () => {
    stored = {
      newNoteShortcut: "win-alt-n",
      newNoteShortcutState: "unreliable",
      clipboardNoteShortcut: "win-alt-v",
      clipboardNoteShortcutState: "unavailable",
    };
    await render();
    await openSettings("shortcuts");
    const fieldOf = (title: string) => {
      const label = Array.from(container.querySelectorAll<HTMLLabelElement>("label")).find(
        (each) => each.querySelector("span")?.textContent === title,
      );
      const select = label?.querySelector("select");
      if (!label || !select) throw new Error(`${title} missing`);
      return { label, select };
    };
    const note = fieldOf(t("settings.newNoteShortcut"));
    expect(note.label.textContent).toContain(t("settings.shortcutUnreliable"));
    expect(note.label.textContent).not.toContain(t("settings.newNoteShortcutHint"));
    // Still registered, so still choosable.
    expect(note.select.disabled).toBe(false);
    const clip = fieldOf(t("settings.clipboardNoteShortcut"));
    expect(clip.label.textContent).toContain(t("settings.clipboardNoteUnavailable"));
    expect(clip.select.disabled).toBe(true);
  });

  it("leaves the key combination out with a backend that has none", async () => {
    await render();
    await click(navItem(t("notes.settings")));
    expect(container.querySelector('[data-section="shortcuts"]')).toBeNull();
    expect(container.textContent).not.toContain(t("settings.newNoteShortcut"));
    expect(container.textContent).not.toContain(t("settings.quickSearchShortcut"));
    expect(container.textContent).not.toContain(t("settings.clipboardNoteShortcut"));
  });

  /** ADR 0017: the quick search and the note from the clipboard have choices of their own. */
  it("offers the combinations of the quick search and of a note from the clipboard", async () => {
    stored = {
      quickSearchShortcut: "win-alt-f",
      quickSearchShortcutState: "active",
      clipboardNoteShortcut: "win-alt-v",
      clipboardNoteShortcutState: "taken",
    };
    const applyShortcut = vi.fn();
    api.setQuickSearchShortcut.mockResolvedValue({
      quickSearchShortcut: "off",
      quickSearchShortcutState: "off",
    });
    api.setClipboardNoteShortcut.mockResolvedValue({
      clipboardNoteShortcut: "win-shift-alt-v",
      clipboardNoteShortcutState: "active",
    });
    await render("hangarNarrow", { applyShortcut });
    await openSettings("shortcuts");
    const fieldOf = (title: string) => {
      const label = Array.from(container.querySelectorAll<HTMLLabelElement>("label")).find(
        (each) => each.querySelector("span")?.textContent === title,
      );
      const select = label?.querySelector("select");
      if (!label || !select) throw new Error(`${title} missing`);
      return { label, select };
    };
    const search = fieldOf(t("settings.quickSearchShortcut"));
    expect(Array.from(search.select.options, (option) => option.value)).toEqual([
      "win-alt-f",
      "win-shift-alt-f",
      "off",
    ]);
    expect(search.label.textContent).toContain(t("settings.quickSearchShortcutHint"));
    const clip = fieldOf(t("settings.clipboardNoteShortcut"));
    expect(Array.from(clip.select.options, (option) => option.value)).toEqual([
      "win-alt-v",
      "win-shift-alt-v",
      "off",
    ]);
    // Held by another program: the calm sentence instead of the hint.
    expect(clip.label.textContent).toContain(t("settings.newNoteShortcutTaken"));
    expect(clip.label.textContent).not.toContain(t("settings.clipboardNoteShortcutHint"));
    const choose = async (select: HTMLSelectElement, value: string) => {
      await act(async () => {
        select.value = value;
        select.dispatchEvent(new Event("change", { bubbles: true }));
        await Promise.resolve();
      });
      await settle();
    };
    await choose(search.select, "off");
    expect(api.setQuickSearchShortcut).toHaveBeenCalledWith("off");
    await choose(clip.select, "win-shift-alt-v");
    expect(api.setClipboardNoteShortcut).toHaveBeenCalledWith("win-shift-alt-v");
    expect(applyShortcut).toHaveBeenCalledWith({
      quickSearchShortcut: "off",
      quickSearchShortcutState: "off",
    });
    expect(applyShortcut).toHaveBeenCalledWith({
      clipboardNoteShortcut: "win-shift-alt-v",
      clipboardNoteShortcutState: "active",
    });
    expect(container.querySelector(".error-text")).toBeNull();
  });
});

const ARCHIVED = "c3d4e5f6-0000-4000-8000-000000000009";
const SHOP = "C:\\Projekte\\shop";
const WEB = "C:\\Projekte\\homepage";
const IDEAS = "c3d4e5f6-0000-4000-8000-000000000001";

/** General with two notes and the project "shop" with one; empty projects are not listed. */
function withProjects() {
  api.listNoteFolders.mockResolvedValue([
    { folderKey: "general", path: null, name: null, noteCount: 2, updatedAt: 3 },
    { folderKey: "s", path: SHOP, name: "shop", noteCount: 1, updatedAt: 2 },
  ]);
  api.listNotes.mockImplementation((folder: { path: string | null }) =>
    Promise.resolve(
      folder.path === null
        ? [row(A, "Einkaufen", "mint"), row(IDEAS, "Ideen", "sky")]
        : folder.path === SHOP
          ? [row(B, "Kunden", "rose", { path: SHOP, folderKey: "s" })]
          : [],
    ),
  );
}

/** Presses a key on the window, as a person does from anywhere in it. */
async function pressWindow(key: string, init: KeyboardEventInit = {}) {
  await press(document.body, key, init);
}

describe("notes area: the sidebar's sections", () => {
  it("names the project list apart from the Project level, with one heading style for all", async () => {
    withProjects();
    await render();
    const list = container.querySelector('[aria-labelledby="nav-projects"]');
    expect(list).not.toBeNull();
    const heading = container.querySelector("#nav-projects");
    expect(heading?.textContent).toBe(t("nav.projects"));
    expect(heading?.textContent).not.toBe(t("level.project"));
    // Every section heading carries the same label element, so they all look alike.
    const labels = Array.from(container.querySelectorAll(".nav-section .nav-section-label")).map(
      (label) => label.textContent,
    );
    expect(labels).toEqual([t("nav.projects"), t("categories.heading"), t("notes.colors")]);
    // Each level tab shows its mark beside its name.
    for (const tab of container.querySelectorAll('[role="tab"]')) {
      expect(tab.querySelector("svg")).not.toBeNull();
    }
  });

  it("marks the project folders with Hangar's logo, named for a screen reader", async () => {
    withProjects();
    await render();
    const logo = container.querySelector(".nav-section .family-logo-wrap");
    expect(logo?.getAttribute("role")).toBe("img");
    expect(logo?.getAttribute("aria-label")).toBe(t("nav.fromHangar"));
    expect(logo?.getAttribute("title")).toBe(t("nav.fromHangar"));
    expect(logo?.querySelector("svg")?.getAttribute("aria-hidden")).toBe("true");
    // The list is named by the heading's text alone, the logo sits beside it.
    const label = container.querySelector("#nav-projects");
    expect(label?.classList).toContain("nav-section-label");
    expect(label?.closest(".nav-section")).toBe(logo?.closest(".nav-section"));
  });
});

describe("notes area: the Hangar family in the settings", () => {
  /** The rows of the section, each with its name, its sentence and its buttons. */
  function familyRows() {
    return Array.from(container.querySelectorAll<HTMLElement>(".family .family-row")).map(
      (row) => ({
        name: row.querySelector(".family-name")?.textContent,
        line: row.querySelector(".family-line")?.textContent,
        buttons: Array.from(row.querySelectorAll<HTMLButtonElement>("button")),
      }),
    );
  }

  function button(row: number): HTMLButtonElement {
    const found = familyRows()[row]?.buttons[0];
    if (!found) throw new Error(`no button in row ${String(row)}`);
    return found;
  }

  it("lists every sister app with one button each: open or learn more", async () => {
    await render("hangar");
    await openSettings("connections");
    const section = container.querySelector(".family");
    expect(section?.textContent).toContain(t("family.title"));
    const rows = familyRows();
    expect(rows.map((each) => each.name)).toEqual(["Hangar", "Hangar Drive", "Hangar Backup"]);
    expect(rows.map((each) => each.line)).toEqual([
      t("family.hangarLine"),
      t("family.hangarDriveLine"),
      t("family.hangarBackupLine"),
    ]);
    expect(rows.map((each) => each.buttons.map((one) => one.textContent))).toEqual([
      [t("family.open")],
      [t("family.learnMore")],
      [t("family.learnMore")],
    ]);
    await click(button(0));
    expect(api.openFamilyApp).toHaveBeenCalledWith("hangar");
    await click(button(1));
    expect(api.openFamilyPage).toHaveBeenCalledWith("hangar-drive");
    await click(button(2));
    expect(api.openFamilyPage).toHaveBeenLastCalledWith("hangar-backup");
    expect(api.openFamilyApp).toHaveBeenCalledTimes(1);
    expect(api.openFamilyPage).toHaveBeenCalledTimes(2);
  });

  it("says calmly when an app is gone and offers its page instead", async () => {
    await render("hangar");
    await openSettings("connections");
    api.openFamilyApp.mockRejectedValueOnce("not-installed");
    api.getFamilyApps.mockResolvedValue([
      { app: "hangar", installed: false },
      { app: "hangar-drive", installed: false },
      { app: "hangar-backup", installed: false },
    ]);
    await click(button(0));
    const problem = container.querySelector(".family-row .family-problem");
    expect(problem?.getAttribute("role")).toBe("status");
    expect(problem?.textContent).toBe(t("error.notInstalled"));
    expect(familyRows()[0]?.buttons.map((one) => one.textContent)).toEqual([t("family.learnMore")]);
  });

  it("leaves the section away without a backend that knows the family", async () => {
    api.getFamilyApps.mockRejectedValue("unknown command");
    await render("hangar");
    await openSettings("connections");
    expect(container.querySelector(".family")).toBeNull();
  });
});

describe("notes area: the app's own updates", () => {
  const AVAILABLE: UpdateView = {
    enabled: true,
    current: "0.4.0-60",
    phase: "available",
    version: "0.5.0-70",
  };

  /** Sends the backend's `update-changed` event. */
  async function updateChanged(view: UpdateView) {
    await act(async () => {
      updates.handler?.(view);
      await Promise.resolve();
    });
  }

  /** Where "Update" is drawn; it must never be there twice. */
  function updatePlaces(): string[] {
    return Array.from(container.querySelectorAll(".update-pill")).map((pill) =>
      pill.closest(".nav-head") === null ? "notes" : "sidebar",
    );
  }

  it.each(ALL_LOOKS)(
    "has Update in the sidebar's head, at the top right while that is away, in the look %s",
    async (look) => {
      await render(look);
      expect(updatePlaces()).toEqual([]);
      await updateChanged(AVAILABLE);
      expect(updatePlaces()).toEqual(["sidebar"]);
      expect(container.querySelector(".nav-head")?.lastElementChild?.className).toContain(
        "update-pill",
      );
      await click(edgeToggle());
      expect(updatePlaces()).toEqual(["notes"]);
      await click(edgeToggle());
      expect(updatePlaces()).toEqual(["sidebar"]);
    },
  );

  it("moves the focus onto the edge button when Update changes its place", async () => {
    await render();
    await updateChanged(AVAILABLE);
    for (const side of ["closed", "open"]) {
      container.querySelector<HTMLElement>(".update-pill")?.focus();
      await pressWindow("S", { code: "KeyS", ctrlKey: true, shiftKey: true });
      expect(container.querySelector(".notes-shell")?.getAttribute("data-side")).toBe(side);
      expect(document.activeElement).toBe(edgeToggle());
    }
  });

  it("follows the sidebar that opens over the notes in a narrow window", async () => {
    const width = vi.spyOn(window, "innerWidth", "get").mockReturnValue(500);
    try {
      await render();
      await updateChanged(AVAILABLE);
      expect(updatePlaces()).toEqual(["notes"]);
      await click(edgeToggle());
      expect(updatePlaces()).toEqual(["sidebar"]);
      expect(container.querySelector(".nav-dialog .update-pill")).not.toBeNull();
      await press(container.querySelector(".nav-dialog .nav") ?? document.body, "Escape");
      expect(updatePlaces()).toEqual(["notes"]);
    } finally {
      width.mockRestore();
    }
  });

  function updateSection(): HTMLElement | null {
    return container.querySelector<HTMLElement>(".updates");
  }

  it("tells a found update once in the notice place, installing only on a click", async () => {
    await render("hangar");
    expect(container.querySelector(".notice-slot")?.textContent).not.toContain("0.5.0-70");
    await updateChanged(AVAILABLE);
    const slot = container.querySelector<HTMLElement>(".notice-slot");
    expect(slot?.textContent).toContain(t("update.ready", { version: "0.5.0-70" }));
    expect(api.installUpdate).not.toHaveBeenCalled();
    const install = Array.from(slot?.querySelectorAll("button") ?? []).find(
      (button) => button.textContent === t("update.installShort"),
    );
    if (!install) throw new Error("no install button in the notice");
    await click(install);
    expect(api.installUpdate).toHaveBeenCalledTimes(1);
    // The attempt runs: the notice goes; the same offer again later is not told twice.
    await updateChanged({ ...AVAILABLE, phase: "installing" });
    expect(slot?.textContent).not.toContain(t("update.ready", { version: "0.5.0-70" }));
  });

  it("says why an installation did not happen, as an error with a second try", async () => {
    await render("hangar");
    await updateChanged({
      enabled: true,
      current: "0.4.0-60",
      phase: "failed",
      code: "update-offline",
      step: "install",
      version: "0.5.0-70",
    });
    const alert = container.querySelector<HTMLElement>(".notice-slot [role=alert]");
    expect(alert?.textContent).toContain(t("update.offline"));
    const retry = Array.from(alert?.querySelectorAll("button") ?? []).find(
      (button) => button.textContent === t("notes.retry"),
    );
    if (!retry) throw new Error("no retry button");
    await click(retry);
    expect(api.installUpdate).toHaveBeenCalledTimes(1);
  });

  it("never tells a failed check in the notice place", async () => {
    await render("hangar");
    await updateChanged({
      enabled: true,
      current: "0.4.0-60",
      phase: "failed",
      code: "update-offline",
      step: "check",
      version: null,
    });
    expect(container.querySelector(".notice-slot [role=alert]")).toBeNull();
  });

  it("offers checking, installing and the switch in the settings", async () => {
    api.getUpdateStatus.mockResolvedValue({
      enabled: true,
      current: "0.4.0-60",
      lastCheckMs: Date.now() - 3 * 60 * 60 * 1000,
      phase: "upToDate",
    });
    const applyUpdateChecks = vi.fn();
    await render("hangar", { applyUpdateChecks });
    await click(navItem(t("notes.settings")));
    const section = updateSection();
    expect(section?.textContent).toContain(t("settings.updates"));
    expect(section?.textContent).toContain(t("update.current", { version: "0.4.0-60" }));
    expect(section?.textContent).toContain(t("update.lastCheck", { time: "vor 3 Stunden" }));
    expect(section?.querySelector("[role=status]")?.textContent).toBe(t("update.upToDate"));
    const buttons = () =>
      Array.from(updateSection()?.querySelectorAll<HTMLButtonElement>("button") ?? []);
    expect(buttons().map((button) => button.textContent)).toEqual([t("update.check")]);

    api.checkUpdate.mockResolvedValue(AVAILABLE);
    const check = buttons()[0];
    if (!check) throw new Error("no check button");
    await click(check);
    expect(api.checkUpdate).toHaveBeenCalledTimes(1);
    expect(updateSection()?.querySelector("[role=status]")?.textContent).toBe(
      t("update.available", { version: "0.5.0-70" }),
    );
    const install = buttons().find(
      (button) => button.textContent === t("update.install", { version: "0.5.0-70" }),
    );
    if (!install) throw new Error("no install button");
    await click(install);
    expect(api.installUpdate).toHaveBeenCalledTimes(1);

    const auto = updateSection()?.querySelector<HTMLInputElement>("input[type=checkbox]");
    expect(auto?.checked).toBe(true);
    if (!auto) throw new Error("no switch");
    await click(auto);
    expect(api.setUpdateChecks).toHaveBeenCalledWith(false);
    expect(applyUpdateChecks).toHaveBeenCalledWith(false);
  });

  it("leaves the section away in a build that does not update itself", async () => {
    await render("hangar");
    await click(navItem(t("notes.settings")));
    expect(updateSection()).toBeNull();
  });
});

describe("notes area: Help's Check for updates", () => {
  const BASE = { enabled: true, current: "0.4.0-60" } as const;
  const UP_TO_DATE: UpdateView = { ...BASE, phase: "upToDate" };
  const AVAILABLE: UpdateView = { ...BASE, phase: "available", version: "0.5.0-70" };

  function updateSection(): HTMLElement | null {
    return container.querySelector<HTMLElement>(".updates");
  }

  /** ADR 0035: a package updated by hand (a Linux .deb) says so and offers nothing to press. */
  it("tells honestly that a hand-updated installation updates through the download page", async () => {
    api.getUpdateStatus.mockResolvedValue({
      enabled: false,
      manual: true,
      current: "0.9.0-300",
      phase: "idle",
    });
    await render("hangar");
    await click(navItem(t("notes.settings")));
    const section = updateSection();
    expect(section?.textContent).toContain(t("settings.updates"));
    expect(section?.textContent).toContain(t("update.current", { version: "0.9.0-300" }));
    expect(section?.textContent).toContain(t("update.manual"));
    expect(section?.querySelector("button")).toBeNull();
  });

  it("leaves the updates out where an installation neither updates nor says so", async () => {
    api.getUpdateStatus.mockResolvedValue({ enabled: false, current: "0.9.0-300", phase: "idle" });
    await render("hangar");
    await click(navItem(t("notes.settings")));
    expect(updateSection()).toBeNull();
  });

  function helpLabels(): string[] {
    return Array.from(container.querySelectorAll(".menu-panel .menu-panel .menu-label")).map(
      (element) => element.textContent,
    );
  }

  /** Runs `body` with `scrollIntoView` (missing in jsdom) recorded; answers the scrolled elements. */
  async function scrolling(body: (scrolled: () => unknown[]) => Promise<void>) {
    const scroll = vi
      .spyOn(HTMLElement.prototype, "scrollIntoView")
      .mockImplementation(() => undefined);
    try {
      await body(() => scroll.mock.contexts);
    } finally {
      scroll.mockRestore();
    }
  }

  async function chooseCheck() {
    await openAppMenu(t("menu.help"));
    await click(appMenuItem(t("update.check")));
    await frames();
  }

  it("is not in Help in a build that does not update itself", async () => {
    await render("hangar");
    await openAppMenu(t("menu.help"));
    expect(helpLabels()).toEqual([t("intro.title"), t("menu.keys"), t("menu.licenses")]);
  });

  it.each(ALL_LOOKS)(
    "opens the settings at the updates and checks once, in the look %s",
    async (look) => {
      api.getUpdateStatus.mockResolvedValue(UP_TO_DATE);
      api.checkUpdate.mockResolvedValue(AVAILABLE);
      await scrolling(async (scrolled) => {
        await render(look);
        await openAppMenu(t("menu.help"));
        expect(helpLabels()).toEqual([
          t("intro.title"),
          t("menu.keys"),
          t("update.check"),
          t("menu.licenses"),
        ]);
        await click(appMenuItem(t("update.check")));
        await frames();
        expect(currentPlaces()).toEqual([t("notes.settings")]);
        const section = updateSection();
        if (!section) throw new Error("no section on updates");
        expect(new Set(scrolled())).toEqual(new Set([section]));
        expect(document.activeElement).toBe(section);
        expect(api.checkUpdate).toHaveBeenCalledTimes(1);
        // The answer stands where the settings' button puts it, with its "Install".
        expect(section.querySelector("[role=status]")?.textContent).toBe(
          t("update.available", { version: "0.5.0-70" }),
        );
        expect(
          Array.from(section.querySelectorAll("button")).map((button) => button.textContent),
        ).toEqual([t("update.install", { version: "0.5.0-70" }), t("update.check")]);
      });
    },
  );

  it("checks again from settings that are open already, and not on a later visit", async () => {
    api.getUpdateStatus.mockResolvedValue(UP_TO_DATE);
    api.checkUpdate.mockResolvedValue(UP_TO_DATE);
    await scrolling(async (scrolled) => {
      await render("hangar");
      await click(navItem(t("notes.settings")));
      expect(scrolled()).toEqual([]);
      await chooseCheck();
      expect(api.checkUpdate).toHaveBeenCalledTimes(1);
      await chooseCheck();
      expect(api.checkUpdate).toHaveBeenCalledTimes(2);
      expect(new Set(scrolled())).toEqual(new Set([updateSection()]));
      expect(document.activeElement).toBe(updateSection());
      // Back to the notes and into the settings by hand: nothing scrolls (the section is no
      // longer kept at the top once the settings go), nothing is checked.
      const back = container.querySelector<HTMLButtonElement>(".pane-head button");
      if (!back) throw new Error("no back button");
      await click(back);
      const before = scrolled().length;
      await frames();
      await click(navItem(t("notes.settings")));
      await frames();
      expect(scrolled()).toHaveLength(before);
      expect(api.checkUpdate).toHaveBeenCalledTimes(2);
    });
  });

  const RUNNING: readonly UpdateView[] = [
    { ...BASE, phase: "checking" },
    { ...BASE, phase: "installing", version: "0.5.0-70" },
  ];

  it.each(RUNNING)("only opens the section while one runs ($phase)", async (running) => {
    api.getUpdateStatus.mockResolvedValue(running);
    await scrolling(async () => {
      await render("hangar");
      await chooseCheck();
      expect(currentPlaces()).toEqual([t("notes.settings")]);
      expect(document.activeElement).toBe(updateSection());
      expect(api.checkUpdate).not.toHaveBeenCalled();
    });
  });

  it("stays with an unsaved note and leaves no request behind for a later visit", async () => {
    api.getUpdateStatus.mockResolvedValue(UP_TO_DATE);
    api.checkUpdate.mockResolvedValue(UP_TO_DATE);
    const now = vi.spyOn(Date, "now").mockReturnValue(3_000_000);
    try {
      await scrolling(async (scrolled) => {
        await render("hangar");
        await click(rowButton("Einkaufen"));
        await type("Einkaufen\nneu");
        api.writeNote.mockRejectedValue("disk full");
        await chooseCheck();
        expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Einkaufen");
        expect(container.querySelector(".notes-stuck")?.textContent).toContain(
          t("notes.leaveUnsaved"),
        );
        expect(updateSection()).toBeNull();
        expect(api.checkUpdate).not.toHaveBeenCalled();
        // Saving works again: the settings by hand neither scroll nor check.
        now.mockReturnValue(3_020_000);
        api.writeNote.mockResolvedValue("v-saved");
        await click(navItem(t("notes.settings")));
        await frames();
        expect(currentPlaces()).toEqual([t("notes.settings")]);
        expect(scrolled()).toEqual([]);
        expect(api.checkUpdate).not.toHaveBeenCalled();
      });
    } finally {
      now.mockRestore();
    }
  });

  it("closes a narrow window's sidebar first and leads to the section", async () => {
    const width = vi.spyOn(window, "innerWidth", "get").mockReturnValue(500);
    api.getUpdateStatus.mockResolvedValue(UP_TO_DATE);
    api.checkUpdate.mockResolvedValue(UP_TO_DATE);
    try {
      await scrolling(async (scrolled) => {
        await render();
        await click(edgeToggle());
        await chooseCheck();
        await frames();
        expect(container.querySelector('[role="dialog"]')).toBeNull();
        expect(container.querySelector(".shell-main")?.hasAttribute("inert")).toBe(false);
        const section = updateSection();
        expect(new Set(scrolled())).toEqual(new Set([section]));
        expect(document.activeElement).toBe(section);
        expect(api.checkUpdate).toHaveBeenCalledTimes(1);
      });
    } finally {
      width.mockRestore();
    }
  });
});

describe.each(ALL_LOOKS)("notes area, the sidebar in the look %s", (look) => {
  it("lists All and every project by its name, with counts, and marks the place", async () => {
    withProjects();
    await render(look);
    const nav = container.querySelector("nav.nav");
    expect(nav?.getAttribute("aria-label")).toBe(t("notes.scopes"));
    expect(
      Array.from(container.querySelectorAll(".nav-list .nav-item")).map((item) => [
        item.querySelector(".nav-label")?.textContent,
        item.querySelector(".nav-count")?.textContent ?? null,
      ]),
    ).toEqual([
      [t("note.allNotes"), "3"],
      // "Today" and the calendar (ADR 0062), places without a count.
      [t("day.today"), null],
      [t("calendar.title"), null],
      // The open tasks of what the list shows (ADR 0016), a place without a count.
      [t("tasks.title"), null],
      // Questions over all notes (ADR 0070).
      [t("ask.title"), null],
      // The locked notes (ADR 0053), counted once there are any.
      [t("locked.title"), null],
      ["shop", "1"],
    ]);
    // The tooltip names the full path.
    expect(navItem("shop").title).toBe(SHOP);
    await click(navItem(t("note.allNotes")));
    expect(currentPlaces()).toEqual([t("note.allNotes")]);
    expect(heading()).toBe(t("note.allNotes"));
    // A project from the sidebar shows in the Project level.
    await click(navItem("shop"));
    expect(currentPlaces()).toEqual(["shop"]);
    expect(chosenTabs()).toEqual(["project"]);
    expect(heading()).toBe("shop");
    expect(titles()).toEqual(["Kunden"]);
    expect(api.listNotes).toHaveBeenLastCalledWith({ path: SHOP });
  });

  it("moves through the entries with the arrow keys, one Tab stop for all of them", async () => {
    withProjects();
    await render(look);
    await click(navItem(t("note.allNotes")));
    const stops = Array.from(container.querySelectorAll<HTMLElement>(".nav [data-nav]")).filter(
      (element) => element.tabIndex === 0,
    );
    expect(stops).toEqual([navItem(t("note.allNotes"))]);
    await press(navItem(t("note.allNotes")), "ArrowDown");
    expect(document.activeElement).toBe(navItem(t("day.today")));
    await press(navItem(t("day.today")), "ArrowDown");
    await press(navItem(t("calendar.title")), "ArrowDown");
    expect(document.activeElement).toBe(navItem(t("tasks.title")));
    await press(navItem(t("tasks.title")), "ArrowDown");
    expect(document.activeElement).toBe(navItem(t("ask.title")));
    await press(navItem(t("ask.title")), "ArrowDown");
    expect(document.activeElement).toBe(navItem(t("locked.title")));
    await press(navItem(t("locked.title")), "ArrowDown");
    expect(document.activeElement).toBe(navItem("shop"));
    await press(navItem("shop"), "End");
    expect(document.activeElement).toBe(navItem(t("nav.darkTheme")));
    // The bottom row lies left to right: Left goes back along it, Right goes on.
    await press(navItem(t("nav.darkTheme")), "ArrowLeft");
    expect(document.activeElement).toBe(navItem(t("notes.settings")));
    await press(navItem(t("notes.settings")), "ArrowLeft");
    expect(document.activeElement).toBe(navItem(t("notes.trash")));
    await press(navItem(t("notes.trash")), "ArrowRight");
    expect(document.activeElement).toBe(navItem(t("notes.settings")));
    await press(navItem(t("notes.settings")), "End");
    await press(navItem(t("nav.darkTheme")), "ArrowDown");
    expect(document.activeElement).toBe(navItem(t("note.allNotes")));
  });

  it("ends in a row of named icon buttons, the current place marked", async () => {
    await render(look);
    const row = Array.from(container.querySelectorAll<HTMLButtonElement>(".nav-foot button"));
    expect(row.map((item) => [item.getAttribute("aria-label"), item.title])).toEqual([
      [t("later.title"), t("later.title")],
      [t("archive.title"), t("archive.title")],
      [t("notes.trash"), t("notes.trash")],
      [t("notes.settings"), t("notes.settings")],
      [t("nav.darkTheme"), t("nav.darkTheme")],
    ]);
    // Icons only: no visible text.
    expect(row.map((item) => item.textContent)).toEqual(["", "", "", "", ""]);
    await click(navItem(t("notes.settings")));
    expect(currentPlaces()).toEqual([t("notes.settings")]);
    expect(navItem(t("notes.settings")).getAttribute("aria-current")).toBe("page");
  });

  it("switches between light and dark from the sidebar and saves the choice outright", async () => {
    await render(look);
    const toggle = navItem(t("nav.darkTheme"));
    expect(toggle.getAttribute("role")).toBe("switch");
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    await click(toggle);
    expect(api.setSettings).toHaveBeenLastCalledWith(expect.objectContaining({ theme: "dark" }));
  });

  /** A radio button of the settings, by its group and value. */
  function radio(name: string, value: string): HTMLInputElement {
    const found = container.querySelector<HTMLInputElement>(
      `input[name="${name}"][value="${value}"]`,
    );
    if (!found) throw new Error(`no ${name} ${value}`);
    return found;
  }

  it("chooses a color set for its mode, and the accent", async () => {
    await render(look);
    await openSettings("appearance");
    expect(radio("appearance", "light").checked).toBe(true);
    await click(radio("appearance", "ocean"));
    expect(api.setSettings).toHaveBeenLastCalledWith(
      expect.objectContaining({ theme: "dark", darkAppearance: "ocean" }),
    );
    await click(radio("accent", "pink"));
    expect(api.setSettings).toHaveBeenLastCalledWith(expect.objectContaining({ accent: "pink" }));
    expect(container.textContent).not.toContain(t("settings.systemDark"));
  });

  it("offers the color set of each mode while it follows the system", async () => {
    const settings =
      baseApp.settings === null
        ? null
        : { ...baseApp.settings, theme: "system" as const, darkAppearance: "plum" as const };
    await render(look, { settings });
    await openSettings("appearance");
    expect(radio("appearance", "system").checked).toBe(true);
    const chosen = Array.from(container.querySelectorAll("select"), (each) => each.value);
    expect(chosen).toEqual(["light", "plum"]);
  });

  it("switches a dark window to light, also over the system setting", async () => {
    // The system is dark and the settings follow it.
    const settings =
      baseApp.settings === null ? null : { ...baseApp.settings, theme: "system" as const };
    await render(look, { theme: "dark", settings });
    const toggle = navItem(t("nav.darkTheme"));
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    await click(toggle);
    expect(api.setSettings).toHaveBeenLastCalledWith(
      expect.objectContaining({ theme: "light", look: app.look }),
    );
  });

  it("chooses a level with Ctrl+1 to Ctrl+3, from the trash too", async () => {
    withProjects();
    await render(look);
    await pressWindow("2", { code: "Digit2", ctrlKey: true });
    expect(chosenTabs()).toEqual(["project"]);
    expect(heading()).toBe("shop");
    await click(navItem(t("notes.trash")));
    await pressWindow("1", { code: "Digit1", ctrlKey: true });
    expect(container.querySelector(".trash-list")).toBeNull();
    expect(heading()).toBe(t("level.privateTitle"));
    await pressWindow("3", { code: "Digit3", ctrlKey: true });
    expect(chosenTabs()).toEqual(["team"]);
    // Ctrl+Shift+9 stays the editor's checklist; Ctrl+4 and up choose nothing.
    await pressWindow("(", { code: "Digit9", ctrlKey: true, shiftKey: true });
    await pressWindow("4", { code: "Digit4", ctrlKey: true });
    expect(chosenTabs()).toEqual(["team"]);
  });
});

describe("notes area: start and empty areas", () => {
  it("starts on the project Hangar Note was opened for, listed even without notes", async () => {
    withProjects();
    api.getStatus.mockResolvedValue({ ...writable, project: WEB });
    api.takeHubRequests.mockResolvedValue([{ kind: "showProject" }]);
    await render();
    expect(heading()).toBe("homepage");
    expect(navItem("homepage").getAttribute("aria-current")).toBe("page");
    expect(navItem("homepage").querySelector(".nav-count")?.textContent).toBe("0");
    // An empty area with notes elsewhere: one sentence and "New note", which writes here.
    expect(container.textContent).toContain(t("notes.emptyProject", { folder: "homepage" }));
    expect(container.querySelector('input[type="search"]')).not.toBeNull();
    const create = Array.from(
      container.querySelectorAll<HTMLButtonElement>(".notes-empty button"),
    ).find((element) => element.textContent === t("notes.new"));
    if (!create) throw new Error("new note in the empty area missing");
    await click(create);
    await type("Neu");
    expect(api.createNote).toHaveBeenCalledWith({ path: WEB }, "Notiz");
  });
});

describe("notes area: the read-only chip", () => {
  it("names its reason as description and opens it on a click, Escape closes it", async () => {
    api.getStatus.mockResolvedValue({
      ...writable,
      access: { state: "readOnly", reason: "lockFailed" },
    });
    await render();
    const chip = container.querySelector<HTMLButtonElement>(".ro-chip");
    if (!chip) throw new Error("chip missing");
    const reason = document.getElementById(chip.getAttribute("aria-describedby") ?? "");
    expect(reason?.textContent).toBe(t("notes.lockFailed"));
    expect(chip.title).toBe(t("notes.lockFailed"));
    expect(chip.getAttribute("aria-expanded")).toBe("false");
    await click(chip);
    expect(chip.getAttribute("aria-expanded")).toBe("true");
    expect(reason?.classList.contains("open")).toBe(true);
    await press(chip, "Escape");
    expect(chip.getAttribute("aria-expanded")).toBe("false");
  });

  // A narrow list top shows only the lock (styles.css), so the name must not hang on the text.
  it("keeps its name when only the lock is shown", async () => {
    api.getStatus.mockResolvedValue({
      ...writable,
      access: { state: "readOnly", reason: "lockFailed" },
    });
    await render();
    const chip = container.querySelector<HTMLButtonElement>(".ro-chip");
    expect(chip?.getAttribute("aria-label")).toBe(t("notes.readOnlyChip"));
    expect(chip?.querySelector(".ro-chip-text")?.textContent).toBe(t("notes.readOnlyChip"));
  });

  it("is not there while the notes can be written", async () => {
    await render();
    expect(container.querySelector(".ro-chip")).toBeNull();
  });
});

describe("notes area: a narrow window", () => {
  it("folds the sidebar behind a button and closes it after a choice", async () => {
    const width = vi.spyOn(window, "innerWidth", "get").mockReturnValue(500);
    try {
      withProjects();
      await render();
      expect(container.querySelector(".nav")).toBeNull();
      const opener = edgeToggle();
      expect(opener.getAttribute("aria-label")).toBe(t("nav.show"));
      expect(opener.getAttribute("aria-expanded")).toBe("false");
      expect(opener.getAttribute("aria-haspopup")).toBe("dialog");
      await click(opener);
      const dialog = container.querySelector('[role="dialog"]');
      expect(dialog?.getAttribute("aria-modal")).toBe("true");
      expect(container.querySelector(".shell-main")?.hasAttribute("inert")).toBe(true);
      // Behind the sidebar its button waits too; the sidebar brings its own at its edge.
      expect(opener.hasAttribute("inert")).toBe(true);
      const close = dialog?.querySelector<HTMLButtonElement>(".edge-toggle");
      expect(close?.getAttribute("aria-label")).toBe(t("nav.close"));
      expect(close?.getAttribute("aria-expanded")).toBe("true");
      await click(navItem("shop"));
      expect(container.querySelector(".nav")).toBeNull();
      expect(heading()).toBe("shop");
      expect(document.activeElement).toBe(opener);
      // Its round button closes it and gives the focus back.
      await click(opener);
      const closeButton = container.querySelector<HTMLButtonElement>(".nav-dialog .edge-toggle");
      if (!closeButton) throw new Error("close button missing");
      await click(closeButton);
      expect(container.querySelector(".nav")).toBeNull();
      expect(document.activeElement).toBe(opener);
      // Escape closes it as well, and so does Ctrl+Shift+S.
      await click(opener);
      const nav = container.querySelector(".nav");
      if (!nav) throw new Error("sidebar missing");
      await press(nav, "Escape");
      expect(container.querySelector(".nav")).toBeNull();
      await pressWindow("S", { code: "KeyS", ctrlKey: true, shiftKey: true });
      expect(container.querySelector(".nav")).not.toBeNull();
      // A narrow window never stores the folded state: it is the window's, not the person's.
      expect(api.setSidebarOpen).not.toHaveBeenCalled();
    } finally {
      width.mockRestore();
    }
  });

  it("keeps the sidebar open for the Escape that ends a composition in a name", async () => {
    const width = vi.spyOn(window, "innerWidth", "get").mockReturnValue(500);
    try {
      withProjects();
      await render();
      await click(edgeToggle());
      const color = container.querySelector(".nav-dialog .nav-color");
      if (!color) throw new Error("color missing");
      await press(color, "F2");
      const name = container.querySelector(".nav-dialog input");
      if (!name) throw new Error("name field missing");
      await press(name, "Escape", { isComposing: true });
      expect(container.querySelector(".nav-dialog input")).not.toBeNull();
    } finally {
      width.mockRestore();
    }
  });

  it("closes the sidebar over the notes for an app menu choice and then carries it out", async () => {
    const width = vi.spyOn(window, "innerWidth", "get").mockReturnValue(500);
    try {
      withProjects();
      await render();
      const opener = edgeToggle();
      await click(opener);
      await openAppMenu(t("menu.edit"));
      await click(appMenuItem(t("menu.find")));
      await frames();
      expect(container.querySelector(".nav")).toBeNull();
      expect(container.querySelector(".shell-main")?.hasAttribute("inert")).toBe(false);
      expect(document.activeElement).toBe(container.querySelector(".list-top input"));
      // The sidebar's own toggle still just closes it.
      await click(opener);
      await openAppMenu(t("menu.view"));
      await click(appMenuItem(t("nav.toggle")));
      await frames();
      expect(container.querySelector(".nav")).toBeNull();
    } finally {
      width.mockRestore();
    }
  });
});

async function notesChanged() {
  await act(async () => {
    api.handlers.get("notes-changed")?.();
    await Promise.resolve();
  });
  await settle();
}

describe("notes area: a change outside", () => {
  it("leaves the open search as it is, with its words and the focus", async () => {
    editor.real = (await vi.importActual<typeof import("./editor")>("./editor")).createNoteEditor;
    try {
      await render();
      await click(rowButton("Einkaufen"));
      const content = container.querySelector(".note-pane .cm-content");
      if (!content) throw new Error("no editor");
      await press(content, "h", { code: "KeyH", ...COMMAND });
      const [query, insert] = container.querySelectorAll<HTMLInputElement>(".cm-find input");
      if (!query || !insert) throw new Error("no search bar");
      query.value = "hangar";
      query.dispatchEvent(new Event("input", { bubbles: true }));
      insert.value = "Tee";
      for (const [index, field] of [query, insert].entries()) {
        field.focus();
        const text = `Einkaufen\n${"von Hangar ".repeat(index + 1)}`;
        api.readNote.mockResolvedValue(
          opened(A, "Einkaufen", { text, version: `v-outside-${String(index)}` }),
        );
        await notesChanged();
        await frames();
        expect(document.activeElement).toBe(field);
        expect([query.value, insert.value]).toEqual(["hangar", "Tee"]);
        expect(container.querySelector(".cm-find-count")?.textContent).toMatch(
          new RegExp(`${String(index + 1)}$`),
        );
      }
      // Another note closes it.
      api.readNote.mockResolvedValue(opened(B, "Projekt", { text: "Hangar" }));
      await click(rowButton("Projekt"));
      expect(container.querySelector(".cm-find")).toBeNull();
    } finally {
      editor.real = null;
    }
  });

  it("shows the open note's new text without a click while nothing waits for its save", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    api.readNote.mockResolvedValue(
      opened(A, "Einkaufen", { text: "Einkaufen\nvon Hangar", version: "v-outside" }),
    );
    await notesChanged();
    expect(editor.text).toBe("Einkaufen\nvon Hangar");
    // The next save sends the version it now shows.
    await type("Einkaufen\nvon Hangar\nund hier");
    await flushHub();
    expect(api.writeNote).toHaveBeenLastCalledWith(
      GENERAL,
      A,
      "Einkaufen\nvon Hangar\nund hier",
      "v-outside",
    );
  });

  it("keeps typed text that waits for its save", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    const shown = editor.text;
    await type("Einkaufen\nmeins");
    api.readNote.mockResolvedValue(
      opened(A, "Einkaufen", { text: "Einkaufen\nvon Hangar", version: "v-outside" }),
    );
    await notesChanged();
    expect(editor.text).toBe(shown);
  });

  it("keeps typed text whose save is still on its way", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    const shown = editor.text;
    let refuse: (reason: unknown) => void = () => undefined;
    api.writeNote.mockReturnValueOnce(
      new Promise<string>((_, reject) => {
        refuse = reject;
      }),
    );
    await type("Einkaufen\nmeins");
    // The save starts and waits for the disk; meanwhile Hangar's change arrives.
    await act(async () => {
      api.handlers.get("flush:hub")?.();
      await Promise.resolve();
    });
    await settle();
    expect(api.writeNote).toHaveBeenCalledTimes(1);
    api.readNote.mockResolvedValue(
      opened(A, "Einkaufen", { text: "Einkaufen\nvon Hangar", version: "v-outside" }),
    );
    await notesChanged();
    expect(editor.text).toBe(shown);
    await act(async () => {
      refuse("changed");
      await Promise.resolve();
    });
    await settle();
    expect(editor.text).toBe(shown);
  });

  it("does nothing when the version did not change (its own save)", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    const shown = editor.text;
    api.readNote.mockResolvedValue(opened(A, "Einkaufen", { text: "anders", version: `v-${A}` }));
    await notesChanged();
    expect(editor.text).toBe(shown);
  });
});

/** General, "shop" and "homepage", whose note is the newest. */
function withTwoProjects() {
  api.listNoteFolders.mockResolvedValue([
    { folderKey: "general", path: null, name: null, noteCount: 2, updatedAt: 3 },
    { folderKey: "s", path: SHOP, name: "shop", noteCount: 1, updatedAt: 2 },
    { folderKey: "w", path: WEB, name: "homepage", noteCount: 1, updatedAt: 5 },
  ]);
  api.listNotes.mockImplementation((folder: { path: string | null }) =>
    Promise.resolve(
      folder.path === null
        ? [row(A, "Einkaufen", "mint"), row(IDEAS, "Ideen", "sky")]
        : folder.path === SHOP
          ? [row(B, "Kunden", "rose", { path: SHOP, folderKey: "s" })]
          : [row(C, "Release", "lemon", { path: WEB, folderKey: "w" })],
    ),
  );
}

const C = "d4e5f6a7-0000-4000-8000-000000000002";

/**
 * The project the "Project" level shows: the current entry in the sidebar's project folders (the
 * tab itself just says "Project", and nothing under the tabs repeats the name); empty while there
 * is no project.
 */
function projectTabLabel(): string {
  expect(tab("project").querySelector(".level-label")?.textContent).toBe(t("level.project"));
  expect(container.querySelector(".level-project-name")).toBeNull();
  return container.querySelector('.nav-item[aria-current="page"] .nav-label')?.textContent ?? "";
}

/** The one round button on the sidebar's edge (at the window's edge while it is away). */
function edgeToggle(): HTMLButtonElement {
  const found = container.querySelectorAll<HTMLButtonElement>(".notes-shell > .edge-toggle");
  expect(found).toHaveLength(1);
  const button = found[0];
  if (!button) throw new Error("edge button missing");
  return button;
}

function separator(): HTMLElement {
  const found = container.querySelector<HTMLElement>('[role="separator"]');
  if (!found) throw new Error("sidebar edge missing");
  return found;
}

describe("notes area: folding the sidebar away", () => {
  it("folds and shows it with its button and Ctrl+Shift+S, and stores the choice", async () => {
    await render();
    const fold = edgeToggle();
    const side = document.getElementById(fold.getAttribute("aria-controls") ?? "");
    expect(side?.tagName).toBe("NAV");
    expect(fold.getAttribute("aria-label")).toBe(t("nav.hide"));
    expect(fold.getAttribute("aria-expanded")).toBe("true");
    expect(fold.title).toBe(`${t("nav.hide")} (Strg+Umschalt+S)`);
    // The sidebar's head has no button of its own beside the app menu any more.
    expect(container.querySelectorAll(".nav-head button")).toHaveLength(1);
    await act(async () => {
      fold.focus();
      await Promise.resolve();
    });
    await click(fold);
    expect(container.querySelector(".notes-shell")?.getAttribute("data-side")).toBe("closed");
    expect(container.querySelector(".shell-side")?.hasAttribute("inert")).toBe(true);
    expect(api.setSidebarOpen).toHaveBeenLastCalledWith(false);
    // The same button brings it back: it stays, turned around, and keeps the focus.
    const opener = edgeToggle();
    expect(opener).toBe(fold);
    expect(opener.classList.contains("collapsed")).toBe(true);
    expect(opener.getAttribute("aria-expanded")).toBe("false");
    expect(opener.title).toBe(`${t("nav.show")} (Strg+Umschalt+S)`);
    expect(document.activeElement).toBe(opener);
    await click(opener);
    expect(container.querySelector(".notes-shell")?.getAttribute("data-side")).toBe("open");
    expect(document.activeElement).toBe(edgeToggle());
    // From the editor too: the key is none of the editor's.
    await click(button(t("notes.new")));
    await pressWindow("S", { code: "KeyS", ctrlKey: true, shiftKey: true });
    expect(container.querySelector(".notes-shell")?.getAttribute("data-side")).toBe("closed");
    expect(api.setSidebarOpen).toHaveBeenLastCalledWith(false);
    await pressWindow("S", { code: "KeyS", ctrlKey: true, shiftKey: true });
    expect(container.querySelector(".notes-shell")?.getAttribute("data-side")).toBe("open");
    // Folded from inside the sidebar: the focus goes to the edge button, not to the page.
    const entry = container.querySelector<HTMLElement>(".shell-side nav .nav-item");
    entry?.focus();
    expect(document.activeElement).toBe(entry);
    await pressWindow("S", { code: "KeyS", ctrlKey: true, shiftKey: true });
    expect(container.querySelector(".notes-shell")?.getAttribute("data-side")).toBe("closed");
    expect(document.activeElement).toBe(edgeToggle());
  });

  it("starts folded when the settings say so, and keeps working without the stored setting", async () => {
    stored = { sidebarOpen: false };
    api.setSidebarOpen.mockRejectedValue("Command set_sidebar_open not found");
    await render();
    expect(edgeToggle().getAttribute("aria-expanded")).toBe("false");
    await click(edgeToggle());
    expect(edgeToggle().getAttribute("aria-expanded")).toBe("true");
    expect(container.querySelector(".notes-shell")?.getAttribute("data-side")).toBe("open");
    // An older backend (before a restart) refuses to store it: nothing alarming is said.
    expect(container.querySelector(".notice")).toBeNull();
  });
});

describe("notes area: the sidebar's width", () => {
  it("is a separator with its range, moved with the arrow keys and reset with a double click", async () => {
    await render("hangar");
    const edge = separator();
    expect(edge.getAttribute("aria-valuenow")).toBe("248");
    expect(edge.getAttribute("aria-valuemin")).toBe("180");
    // 40 % of the 1024 px test window is wider than the maximum.
    expect(edge.getAttribute("aria-valuemax")).toBe("400");
    expect(edge.tabIndex).toBe(0);
    await press(edge, "ArrowRight");
    expect(api.setSidebarWidth).toHaveBeenLastCalledWith(256);
    expect(separator().getAttribute("aria-valuenow")).toBe("256");
    await press(separator(), "ArrowRight", { shiftKey: true });
    expect(api.setSidebarWidth).toHaveBeenLastCalledWith(288);
    await press(separator(), "Home");
    expect(api.setSidebarWidth).toHaveBeenLastCalledWith(180);
    await press(separator(), "ArrowLeft");
    // Already at the minimum: nothing new to store.
    expect(api.setSidebarWidth).toHaveBeenCalledTimes(3);
    await act(async () => {
      separator().dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
      await Promise.resolve();
    });
    expect(api.setSidebarWidth).toHaveBeenLastCalledWith(248);
    const shell = container.querySelector<HTMLElement>(".notes-shell");
    expect(shell?.style.getPropertyValue("--side-width")).toBe("248px");
    // Enter resets it too, for the keyboard.
    await press(separator(), "End");
    await press(separator(), "Enter");
    expect(api.setSidebarWidth).toHaveBeenLastCalledWith(248);
    expect(separator().getAttribute("aria-valuenow")).toBe("248");
  });

  it("follows a drag within its range and stores it when the drag ends", async () => {
    await render("hangar");
    const edge = separator();
    const pointer = (type: string, clientX: number) =>
      act(async () => {
        edge.dispatchEvent(
          new PointerEvent(type, { bubbles: true, clientX, pointerId: 1, button: 0 }),
        );
        await Promise.resolve();
      });
    await pointer("pointerdown", 248);
    await pointer("pointermove", 300);
    expect(separator().getAttribute("aria-valuenow")).toBe("300");
    expect(api.setSidebarWidth).not.toHaveBeenCalled();
    await pointer("pointermove", 900);
    expect(separator().getAttribute("aria-valuenow")).toBe("400");
    await pointer("pointerup", 900);
    expect(api.setSidebarWidth).toHaveBeenCalledTimes(1);
    expect(api.setSidebarWidth).toHaveBeenLastCalledWith(400);
  });

  it("starts at the stored width, brought into the window's range", async () => {
    stored = { sidebarWidth: 300 };
    await render("hangar");
    expect(separator().getAttribute("aria-valuenow")).toBe("300");
    act(() => {
      root.unmount();
    });
    container.remove();
    stored = { sidebarWidth: 5000 };
    await render("hangar");
    expect(separator().getAttribute("aria-valuenow")).toBe("400");
  });
});

function listEdge(): HTMLElement {
  const found = container.querySelectorAll<HTMLElement>('.list-resize[role="separator"]');
  expect(found).toHaveLength(1);
  const edge = found[0];
  if (!edge) throw new Error("list edge missing");
  return edge;
}

function listWidthStyle(): string {
  const shell = container.querySelector<HTMLElement>(".notes-shell");
  return shell?.style.getPropertyValue("--list-width") ?? "";
}

async function resizeWindow(width: number) {
  windowWidth = width;
  await act(async () => {
    window.dispatchEvent(new Event("resize"));
    await Promise.resolve();
  });
}

describe("notes area: the note list's width", () => {
  it("is a separator beside the list, moved with the keys and reset to its natural width", async () => {
    await render("hangar");
    const edge = listEdge();
    expect(edge.getAttribute("aria-label")).toBe(t("notes.listResize"));
    expect(edge.title).toBe(t("nav.resizeHint"));
    expect(edge.tabIndex).toBe(0);
    const list = document.getElementById(edge.getAttribute("aria-controls") ?? "");
    expect(list?.classList.contains("list-pane")).toBe(true);
    // Between the list and the note: the next Tab stop after the list.
    expect(list?.nextElementSibling).toBe(edge);
    // 776 px beside the default sidebar: 30 % is less than 280 px; the note keeps 328 px.
    expect(edge.getAttribute("aria-valuenow")).toBe("280");
    expect(edge.getAttribute("aria-valuemin")).toBe("240");
    expect(edge.getAttribute("aria-valuemax")).toBe("448");
    // Without a choice styles.css lets the list grow with the window.
    expect(listWidthStyle()).toBe("");
    await press(edge, "ArrowRight");
    expect(api.setListWidth).toHaveBeenLastCalledWith(288);
    expect(listEdge().getAttribute("aria-valuenow")).toBe("288");
    expect(listWidthStyle()).toBe("288px");
    await press(listEdge(), "ArrowLeft", { shiftKey: true });
    expect(api.setListWidth).toHaveBeenLastCalledWith(256);
    await press(listEdge(), "Home");
    expect(api.setListWidth).toHaveBeenLastCalledWith(240);
    await press(listEdge(), "ArrowLeft");
    // Already at the minimum: nothing new to store.
    expect(api.setListWidth).toHaveBeenCalledTimes(3);
    await press(listEdge(), "End");
    expect(api.setListWidth).toHaveBeenLastCalledWith(448);
    await press(listEdge(), "Enter");
    expect(api.setListWidth).toHaveBeenLastCalledWith(null);
    expect(listWidthStyle()).toBe("");
    expect(listEdge().getAttribute("aria-valuenow")).toBe("280");
    await press(listEdge(), "ArrowRight");
    await act(async () => {
      listEdge().dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
      await Promise.resolve();
    });
    expect(api.setListWidth).toHaveBeenLastCalledWith(null);
    expect(listWidthStyle()).toBe("");
    // The sidebar's width is not touched by any of it.
    expect(api.setSidebarWidth).not.toHaveBeenCalled();
  });

  it("follows a drag at once and stores it only when the drag ends", async () => {
    await render("hangar");
    const edge = listEdge();
    const pointer = (type: string, clientX: number) =>
      act(async () => {
        edge.dispatchEvent(
          new PointerEvent(type, { bubbles: true, clientX, pointerId: 1, button: 0 }),
        );
        await Promise.resolve();
      });
    await pointer("pointerdown", 528);
    expect(edge.classList.contains("dragging")).toBe(true);
    await pointer("pointermove", 600);
    expect(listEdge().getAttribute("aria-valuenow")).toBe("352");
    expect(listWidthStyle()).toBe("352px");
    await pointer("pointermove", 900);
    expect(listEdge().getAttribute("aria-valuenow")).toBe("448");
    expect(api.setListWidth).not.toHaveBeenCalled();
    await pointer("pointerup", 900);
    expect(edge.classList.contains("dragging")).toBe(false);
    expect(api.setListWidth).toHaveBeenCalledTimes(1);
    expect(api.setListWidth).toHaveBeenLastCalledWith(448);
    // A cancelled drag shows the width from before it again and stores nothing.
    await pointer("pointerdown", 900);
    await pointer("pointermove", 700);
    expect(listEdge().getAttribute("aria-valuenow")).toBe("248");
    await pointer("pointercancel", 700);
    expect(listEdge().getAttribute("aria-valuenow")).toBe("448");
    // A drag that ends where it started stores nothing either.
    await pointer("pointerdown", 900);
    await pointer("pointermove", 800);
    await pointer("pointermove", 900);
    await pointer("pointerup", 900);
    expect(api.setListWidth).toHaveBeenCalledTimes(1);
    expect(listEdge().getAttribute("aria-valuenow")).toBe("448");
  });

  it("is narrowed by a smaller window and keeps the stored wish for a wider one", async () => {
    stored = { listWidth: 600 };
    await render("hangar");
    expect(listEdge().getAttribute("aria-valuenow")).toBe("448");
    expect(listWidthStyle()).toBe("448px");
    await resizeWindow(1400);
    expect(listEdge().getAttribute("aria-valuenow")).toBe("600");
    expect(listEdge().getAttribute("aria-valuemax")).toBe("640");
    expect(listWidthStyle()).toBe("600px");
    await resizeWindow(900);
    // 652 px beside the sidebar: the note keeps its 328 px.
    expect(listEdge().getAttribute("aria-valuenow")).toBe("324");
    await resizeWindow(1400);
    expect(listEdge().getAttribute("aria-valuenow")).toBe("600");
    // Only following the window: nothing is stored.
    expect(api.setListWidth).not.toHaveBeenCalled();
  });

  it("gets the room of a sidebar folded away", async () => {
    stored = { listWidth: 600 };
    await render("hangar");
    expect(listEdge().getAttribute("aria-valuemax")).toBe("448");
    await click(edgeToggle());
    expect(container.querySelector(".notes-shell")?.getAttribute("data-side")).toBe("closed");
    expect(listEdge().getAttribute("aria-valuemax")).toBe("640");
    expect(listEdge().getAttribute("aria-valuenow")).toBe("600");
  });

  it("keeps working when an older backend cannot store it", async () => {
    api.setListWidth.mockRejectedValue("Command set_list_width not found");
    await render("hangar");
    await press(listEdge(), "ArrowRight");
    expect(listEdge().getAttribute("aria-valuenow")).toBe("288");
    expect(container.querySelector(".notice")).toBeNull();
  });

  it.each(["paper", "hangarNarrow"] as const)("has no edge in the %s layout", async (variant) => {
    stored = { listWidth: 400 };
    await render(variant);
    expect(container.querySelector(".list-resize")).toBeNull();
    expect(container.querySelectorAll('[role="separator"]')).toHaveLength(1);
  });

  it("goes away when the window becomes too narrow for both columns and comes back", async () => {
    await render("hangar");
    listEdge();
    await resizeWindow(NARROW_HANGAR_WIDTH);
    expect(container.querySelector(".list-resize")).toBeNull();
    await resizeWindow(WIDE_WIDTH);
    expect(listEdge().getAttribute("aria-valuenow")).toBe("280");
  });
});

describe.each(ALL_LOOKS)("notes area, the level tabs in the look %s", (look) => {
  it("are one Tab stop, and the arrow keys, Home and End choose", async () => {
    withProjects();
    await render(look);
    const list = container.querySelector('[role="tablist"]');
    expect(list?.getAttribute("aria-label")).toBe(t("level.tabs"));
    const stops = Array.from(container.querySelectorAll<HTMLElement>('[role="tab"]')).filter(
      (element) => element.tabIndex === 0,
    );
    expect(stops).toEqual([tab("private")]);
    expect(tab("private").getAttribute("aria-controls")).toBe("level-panel");
    expect(container.querySelector('[role="tabpanel"]')?.getAttribute("aria-labelledby")).toBe(
      "level-tab-private",
    );
    tab("private").focus();
    await press(tab("private"), "ArrowRight");
    expect(document.activeElement).toBe(tab("project"));
    expect(chosenTabs()).toEqual(["project"]);
    expect(heading()).toBe("shop");
    await press(tab("project"), "End");
    expect(document.activeElement).toBe(tab("team"));
    expect(chosenTabs()).toEqual(["team"]);
    await press(tab("team"), "ArrowRight");
    expect(document.activeElement).toBe(tab("private"));
    await press(tab("private"), "ArrowLeft");
    expect(chosenTabs()).toEqual(["team"]);
    await press(tab("team"), "Home");
    expect(chosenTabs()).toEqual(["private"]);
    expect(tab("private").title).toBe(`${t("notes.scopeGeneralTip")}\nStrg+1`);
  });

  it("show the Team level without team notes as one plain sentence and no new note", async () => {
    withProjects();
    await render(look);
    await click(tab("team"));
    await settle();
    // The project was asked; its notes are no team's, so the level says how to get some.
    expect(shared.sharedTeamOverview).toHaveBeenCalledWith("s", "Notiz");
    expect(container.querySelector(".team-level")?.textContent).toContain(t("team.empty"));
    expect(container.querySelector(".ro-chip")).toBeNull();
    expect(container.querySelector('input[type="search"]')).toBeNull();
    expect(container.querySelector('[data-focus-id="new"]')).toBeNull();
    expect(container.textContent).not.toContain(t("notes.readOnlyChip"));
    // Ctrl+Shift+N has nowhere to write in Team: no draft opens.
    await pressWindow("N", { code: "KeyN", ctrlKey: true, shiftKey: true });
    expect(container.querySelector(".cm-content")).toBeNull();
    expect(chosenTabs()).toEqual(["team"]);
  });

  it("write a new note into the level shown, with the cursor in the text", async () => {
    withProjects();
    await render(look);
    expect(container.querySelector(".ro-chip")).toBeNull();
    const create = container.querySelector<HTMLButtonElement>('[data-focus-id="new"]');
    expect(create?.disabled).toBe(false);
    await click(button(t("notes.new")));
    await frames();
    expect(document.activeElement?.classList.contains("cm-content")).toBe(true);
    await type("Privat notiert");
    expect(api.createNote).toHaveBeenLastCalledWith(GENERAL, "Notiz");
    // The tab is reachable with the note open; the next new note saves this one first.
    await click(tab("project"));
    await click(button(t("notes.new")));
    await frames();
    expect(document.activeElement?.classList.contains("cm-content")).toBe(true);
    await type("Im Projekt");
    expect(api.createNote).toHaveBeenLastCalledWith({ path: SHOP }, "Notiz");
    expect(api.writeNote).toHaveBeenCalled();
  });

  it("start a quick note with Ctrl+Shift+N in the level shown", async () => {
    withProjects();
    await render(look);
    await click(tab("project"));
    await pressWindow("N", { code: "KeyN", ctrlKey: true, shiftKey: true });
    await type("Schnell");
    expect(api.createNote).toHaveBeenLastCalledWith({ path: SHOP }, "Notiz");
  });
});

describe("notes area: the project of the Project level", () => {
  it("is the folder Hangar opened it for, before the last one shown", async () => {
    withTwoProjects();
    stored = { lastProject: SHOP };
    api.getStatus.mockResolvedValue({ ...writable, project: WEB });
    api.takeHubRequests.mockResolvedValue([{ kind: "showProject" }]);
    await render();
    expect(chosenTabs()).toEqual(["project"]);
    expect(projectTabLabel()).toBe("homepage");
    expect(tab("project").title).toBe(`${WEB}\nStrg+2`);
    expect(api.setLastProject).toHaveBeenLastCalledWith(WEB);
  });

  it("is the last one shown without a folder, before the newest", async () => {
    withTwoProjects();
    stored = { lastProject: SHOP };
    await render();
    // Not chosen yet: the tab's tooltip names the project; chosen, the sidebar marks it.
    expect(tab("project").title).toBe(`${SHOP}\nStrg+2`);
    await click(tab("project"));
    expect(projectTabLabel()).toBe("shop");
  });

  it("is the project with the newest note without either", async () => {
    withTwoProjects();
    await render();
    expect(tab("project").title).toBe(`${WEB}\nStrg+2`);
    await click(tab("project"));
    expect(projectTabLabel()).toBe("homepage");
  });

  it("says how to get one while there is no project at all, without a new note", async () => {
    api.listNoteFolders.mockResolvedValue([
      { folderKey: "general", path: null, name: null, noteCount: 2, updatedAt: 3 },
    ]);
    await render();
    await click(tab("project"));
    expect(projectTabLabel()).toBe("");
    expect(tab("project").getAttribute("aria-haspopup")).toBeNull();
    expect(container.textContent).toContain(t("level.noProject"));
    expect(container.querySelector<HTMLButtonElement>('[data-focus-id="new"]')?.disabled).toBe(
      true,
    );
  });

  it("switches from the tab's menu, by mouse and keyboard, and remembers the choice", async () => {
    withTwoProjects();
    await render();
    await click(tab("project"));
    expect(heading()).toBe("homepage");
    expect(tab("project").getAttribute("aria-haspopup")).toBe("menu");
    expect(tab("project").getAttribute("aria-expanded")).toBe("false");
    // A click on the chosen tab opens the menu; the project shown is checked.
    await click(tab("project"));
    expect(tab("project").getAttribute("aria-expanded")).toBe("true");
    const radios = Array.from(
      document.querySelectorAll<HTMLButtonElement>('.popup-menu [role="menuitemradio"]'),
    );
    expect(radios.map((item) => item.getAttribute("aria-checked"))).toEqual(["true", "false"]);
    await click(menuItem("shop"));
    expect(heading()).toBe("shop");
    expect(projectTabLabel()).toBe("shop");
    expect(titles()).toEqual(["Kunden"]);
    expect(api.setLastProject).toHaveBeenLastCalledWith(SHOP);
    // Down on the tab opens it as well.
    await press(tab("project"), "ArrowDown");
    expect(tab("project").getAttribute("aria-expanded")).toBe("true");
    await click(menuItem("homepage"));
    expect(heading()).toBe("homepage");
  });

  it("follows a folder Hangar forwards while the app runs", async () => {
    withTwoProjects();
    await render();
    await click(tab("project"));
    await click(tab("project"));
    await click(menuItem("shop"));
    expect(heading()).toBe("shop");
    api.getStatus.mockResolvedValue({ ...writable, project: WEB });
    api.takeHubRequests.mockResolvedValue([{ kind: "showProject" }]);
    await act(async () => {
      api.handlers.get("hub-requests")?.();
      await Promise.resolve();
    });
    await settle();
    expect(chosenTabs()).toEqual(["project"]);
    expect(heading()).toBe("homepage");
    expect(api.setLastProject).toHaveBeenLastCalledWith(WEB);
  });
});

/**
 * The window gets the focus again a while after the last read of the project's branch, which is
 * read at most once a second (ADR 0027).
 */
async function refocusLater(afterMs = 2000) {
  const later = Date.now() + afterMs;
  const clock = vi.spyOn(Date, "now").mockReturnValue(later);
  await act(async () => {
    window.dispatchEvent(new Event("focus"));
    await Promise.resolve();
  });
  await settle();
  clock.mockRestore();
}

describe("notes area: the note of a branch (ADR 0027)", () => {
  const BRANCH = { branch: "feature/login", title: "feature/login" };

  /** The project "shop" has `feature/login` checked out; no other folder is a repository. */
  function shopOnBranch() {
    withProjects();
    api.projectBranch.mockImplementation((folder: { path: string | null }) =>
      Promise.resolve(folder.path === SHOP ? BRANCH : null),
    );
    api.findBranchNote.mockImplementation((folder: { path: string | null }) =>
      Promise.resolve(folder.path === SHOP ? { ...BRANCH, note: null } : null),
    );
  }

  function branchButton(): HTMLButtonElement | null {
    return container.querySelector<HTMLButtonElement>(".list-branch");
  }

  it("is offered beside Today only in a project with a branch checked out", async () => {
    withProjects();
    await render();
    await click(tab("project"));
    expect(api.projectBranch).toHaveBeenCalledWith({ path: SHOP });
    expect(branchButton()).toBeNull();
    shopOnBranch();
    // The branch is switched outside, so the window reads it again when it gets the focus.
    await refocusLater();
    expect(branchButton()?.getAttribute("aria-label")).toBe(t("branch.open"));
    expect(branchButton()?.title).toBe(t("branch.hint", { branch: "feature/login" }));
    await click(tab("private"));
    expect(branchButton()).toBeNull();
  });

  it("reads the branch once at a time and at most once a second, however often focused", async () => {
    shopOnBranch();
    await render();
    const reads = () => api.projectBranch.mock.calls.length;
    const first = reads();
    expect(first).toBeGreaterThan(0);
    for (let each = 0; each < 5; each += 1) {
      await act(async () => {
        window.dispatchEvent(new Event("focus"));
        await Promise.resolve();
      });
    }
    await settle();
    // Within the second: none of the five started a read of their own.
    expect(reads()).toBe(first);
    await refocusLater();
    expect(reads()).toBe(first + 1);
  });

  it("starts the branch's note as a draft titled with the branch and makes it once you type", async () => {
    shopOnBranch();
    await render();
    await click(tab("project"));
    const open = branchButton();
    if (!open) throw new Error("branch button missing");
    await click(open);
    expect(api.findBranchNote).toHaveBeenCalledWith({ path: SHOP });
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("feature/login");
    // Left as it began, nothing is made.
    await click(button(t("notes.backToList")));
    expect(api.createBranchNote).not.toHaveBeenCalled();
    // Typed into, it is made as the branch's note and keeps the branch as title.
    await click(open);
    await type("Check the login");
    expect(api.createBranchNote).toHaveBeenCalledWith({ path: SHOP }, "feature/login");
    expect(api.createNote).not.toHaveBeenCalled();
    // Emptied again and left, the new note held nothing and goes.
    await type("");
    await click(button(t("notes.backToList")));
    expect(api.deleteEmptyNote).toHaveBeenCalledWith({ path: SHOP }, C);
    expect(api.renameNote).not.toHaveBeenCalled();
  });

  it("opens the branch's note that exists, in the worktree's project where it was made", async () => {
    withTwoProjects();
    api.getStatus.mockResolvedValue({ ...writable, project: WEB });
    api.takeHubRequests.mockResolvedValue([{ kind: "showProject" }]);
    api.projectBranch.mockResolvedValue(BRANCH);
    api.findBranchNote.mockResolvedValue({
      ...BRANCH,
      note: { path: SHOP, id: B, onDesktop: false },
    });
    await render();
    expect(heading()).toBe("homepage");
    const open = branchButton();
    if (!open) throw new Error("branch button missing");
    await click(open);
    expect(api.findBranchNote).toHaveBeenCalledWith({ path: WEB });
    expect(api.readNote).toHaveBeenCalledWith({ path: SHOP }, B);
    expect(projectTabLabel()).toBe("shop");
    expect(api.createBranchNote).not.toHaveBeenCalled();
  });

  it("says so calmly when the branch is gone meanwhile, and stops offering it", async () => {
    shopOnBranch();
    await render();
    await click(tab("project"));
    const open = branchButton();
    if (!open) throw new Error("branch button missing");
    api.findBranchNote.mockResolvedValue(null);
    await click(open);
    expect(container.querySelector(".notice-float")?.textContent).toContain(t("branch.none"));
    expect(container.querySelector(".cm-content")).toBeNull();
    expect(branchButton()).toBeNull();
  });

  it("starts no draft while the notes are read only and the branch has no note yet", async () => {
    shopOnBranch();
    api.getStatus.mockResolvedValue(readOnly);
    await render();
    await click(tab("project"));
    const open = branchButton();
    if (!open) throw new Error("branch button missing");
    await click(open);
    expect(container.querySelector(".notice-float")?.textContent).toContain(t("branch.readOnly"));
    expect(container.querySelector(".cm-content")).toBeNull();
    expect(api.createBranchNote).not.toHaveBeenCalled();
  });

  it("is in the File menu while there is a branch, and fills {{branch}} in templates", async () => {
    withProjects();
    api.listTemplates.mockResolvedValue([{ id: "t1", name: "Review", text: "# {{branch}}" }]);
    await render();
    await openAppMenu(t("menu.file"));
    expect(container.querySelector(".menu-panel")?.textContent).not.toContain(t("branch.open"));
    await click(menuButton());
    shopOnBranch();
    await refocusLater();
    // From any level: the item opens the note of the branch of the project the Project level
    // shows, and goes there.
    await openAppMenu(t("menu.file"));
    await click(appMenuItem(t("branch.open")));
    expect(api.findBranchNote).toHaveBeenCalledWith({ path: SHOP });
    expect(chosenTabs()).toEqual(["project"]);
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("feature/login");
    await click(button(t("notes.backToList")));
    await click(button(t("templates.newFrom")));
    await click(menuItem("Review"));
    expect(editor.text).toBe("# feature/login");
  });
});

/** Types into the color name field and presses a key there. */
async function renameTo(text: string, key: string) {
  const field = container.querySelector<HTMLInputElement>(".nav-rename");
  if (!field) throw new Error("color name field missing");
  await act(async () => {
    Reflect.set(HTMLInputElement.prototype, "value", text, field);
    field.dispatchEvent(new Event("input", { bubbles: true }));
    await Promise.resolve();
  });
  await press(field, key);
}

describe("notes area: the sidebar's colors", () => {
  it("shows the colors that notes have, each with its name and count", async () => {
    await render();
    const dots = Array.from(container.querySelectorAll<HTMLElement>(".nav-color"));
    const told = (name: string, count: number) => t("nav.colorNotes", { name, count });
    const expected = [told(t("color.mint"), 1), told("Arbeit", 1)];
    expect(dots.map((dot) => dot.getAttribute("aria-label"))).toEqual(expected);
    // The tooltip says the same, and how to rename.
    expect(dots.map((dot) => dot.title)).toEqual(
      expected.map((each) => `${each}\n${t("nav.colorRenameHint")}`),
    );
    expect(usedColors()).toEqual([
      [t("color.mint"), "1"],
      ["Arbeit", "1"],
    ]);
    // Chosen it carries a check mark, so it never depends on seeing the color.
    expect(navColor("Arbeit").querySelector("svg")).toBeNull();
    await click(navColor("Arbeit"));
    expect(navColor("Arbeit").querySelector("svg")).not.toBeNull();
    await click(button(t("nav.colorsClear")));
  });

  it("counts the notes of the shown list, and has nothing to filter in an empty level", async () => {
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint"),
      row(B, "Projekt", "mint"),
      row("c0000000-0000-4000-8000-000000000003", "Drei", "sky"),
    ]);
    await render();
    expect(usedColors()).toEqual([
      [t("color.mint"), "2"],
      ["Arbeit", "1"],
    ]);
    // The team level lists no notes: no colors to filter there.
    await click(tab("team"));
    expect(container.querySelector(".nav-color")).toBeNull();
  });

  it("renames a color in place: double click or F2, Enter saves, Escape keeps the name", async () => {
    await render();
    await act(async () => {
      navColor("Arbeit").dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
      await Promise.resolve();
    });
    const field = container.querySelector<HTMLInputElement>(".nav-rename");
    expect(field?.value).toBe("Arbeit");
    expect(field?.getAttribute("aria-label")).toBe(
      t("settings.colorNameOf", { color: t("color.sky") }),
    );
    expect(document.activeElement).toBe(field);
    await renameTo("Büro", "Enter");
    expect(api.setSettings).toHaveBeenLastCalledWith(
      expect.objectContaining({ colorNames: { sky: "Büro" }, look: "hangar" }),
    );
    await frames();
    expect(container.querySelector(".nav-rename")).toBeNull();
    expect(document.activeElement).toBe(navColor("Arbeit"));
    // F2 from the keyboard; Escape keeps the old name and writes nothing.
    api.setSettings.mockClear();
    await press(navColor(t("color.mint")), "F2");
    await renameTo("Garten", "Escape");
    expect(api.setSettings).not.toHaveBeenCalled();
    await frames();
    expect(document.activeElement).toBe(navColor(t("color.mint")));
    // The color's own name in the UI language, or a blank name, gives that name back.
    await press(navColor("Arbeit"), "F2");
    await renameTo(t("color.sky"), "Enter");
    expect(api.setSettings).toHaveBeenLastCalledWith(expect.objectContaining({ colorNames: {} }));
  });

  it("offers Rename and the original name in a color's context menu", async () => {
    await render();
    await act(async () => {
      navColor("Arbeit").dispatchEvent(
        new MouseEvent("contextmenu", {
          bubbles: true,
          cancelable: true,
          clientX: 20,
          clientY: 30,
        }),
      );
      await Promise.resolve();
    });
    expect(container.ownerDocument.querySelector(".popup-menu")?.getAttribute("aria-label")).toBe(
      "Arbeit",
    );
    await click(menuItem(t("nav.colorResetName")));
    expect(api.setSettings).toHaveBeenLastCalledWith(expect.objectContaining({ colorNames: {} }));
    // A color without an own name offers only Rename; Shift+F10 opens it too.
    await press(navColor(t("color.mint")), "F10", { shiftKey: true });
    const labels = Array.from(document.querySelectorAll(".popup-menu .menu-label")).map(
      (element) => element.textContent,
    );
    expect(labels).toEqual([t("notes.rename")]);
    await click(menuItem(t("notes.rename")));
    expect(container.querySelector(".nav-rename")).not.toBeNull();
  });

  it("puts the colors into the sidebar's arrow-key order", async () => {
    await render();
    await click(navItem(t("note.allNotes")));
    const order = () =>
      Array.from(container.querySelectorAll<HTMLElement>(".nav [data-nav]")).map(
        (element) => element.dataset.nav,
      );
    expect(order()).toEqual([
      "all",
      "day",
      "calendar",
      "tasks",
      "ask",
      "locked",
      "categories-new",
      "color:mint",
      "color:sky",
      "later",
      "archive",
      "trash",
      "settings",
      "theme",
    ]);
    await press(navItem(t("note.allNotes")), "ArrowDown");
    expect(document.activeElement).toBe(navItem(t("day.today")));
    await press(navItem(t("day.today")), "ArrowDown");
    await press(navItem(t("calendar.title")), "ArrowDown");
    expect(document.activeElement).toBe(navItem(t("tasks.title")));
    await press(navItem(t("tasks.title")), "ArrowDown");
    await press(navItem(t("ask.title")), "ArrowDown");
    await press(navItem(t("locked.title")), "ArrowDown");
    const add = container.querySelector<HTMLElement>('[data-nav="categories-new"]');
    expect(document.activeElement).toBe(add);
    if (!add) throw new Error("new category button missing");
    await press(add, "ArrowDown");
    expect(document.activeElement).toBe(navColor(t("color.mint")));
    await press(navColor(t("color.mint")), "ArrowRight");
    expect(document.activeElement).toBe(navColor("Arbeit"));
    await press(navColor("Arbeit"), "ArrowLeft");
    expect(document.activeElement).toBe(navColor(t("color.mint")));
    // Space or Enter on a color is its click: the filter toggles.
    await click(navColor(t("color.mint")));
    expect(navColor(t("color.mint")).getAttribute("aria-pressed")).toBe("true");
    await click(navColor(t("color.mint")));
  });
});

describe("notes area: own colors (ADR 0041)", () => {
  it("adds a color from a row's menu and gives it to the note", async () => {
    api.addOwnColor.mockResolvedValue({ ...app.settings, ownColors: [] });
    api.setNoteColor.mockResolvedValue("#aa3366");
    await render();
    await openRowMenu("Einkaufen");
    const add = document.querySelector<HTMLButtonElement>(
      `.menu-swatch[aria-label="${t("colorPicker.new")}"]`,
    );
    if (!add) throw new Error("tile for a new color missing");
    await click(add);
    const field = container.querySelector<HTMLInputElement>(".color-picker input[type='text']");
    if (!field) throw new Error("picker missing");
    await act(async () => {
      Reflect.set(HTMLInputElement.prototype, "value", "#aa3366", field);
      field.dispatchEvent(new Event("input", { bubbles: true }));
      await Promise.resolve();
    });
    await act(async () => {
      field.form?.requestSubmit();
      await Promise.resolve();
    });
    await settle();
    expect(api.addOwnColor).toHaveBeenCalledWith("#aa3366");
    expect(api.setNoteColor).toHaveBeenCalledWith(expect.anything(), A, "#aa3366");
    expect(container.querySelector(".color-picker")).toBeNull();
  });
});

describe("notes area: a color that left the palette (ADR 0041)", () => {
  it("offers to rename only what can be renamed", async () => {
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "#123456"), row(B, "Projekt", "sky")]);
    await render("hangar");
    const gone = navColor(t("color.custom", { hex: "#123456" }));
    expect(gone.title).not.toContain(t("nav.colorRenameHint"));
    const others = Array.from(container.querySelectorAll<HTMLElement>(".nav-color"));
    expect(others.filter((dot) => dot.title.includes(t("nav.colorRenameHint")))).toHaveLength(1);
  });
});

describe("notes area: the focus after the color picker (ADR 0041)", () => {
  beforeEach(() => {
    api.addOwnColor.mockResolvedValue({ ...baseApp.settings, ownColors: [] });
    api.setNoteColor.mockResolvedValue("#aa3366");
  });

  /** Picks `#aa3366` through the plus tile of the open color menu. */
  async function pickOwn(opener?: HTMLElement) {
    if (opener) await click(opener);
    const add = document.querySelector<HTMLButtonElement>(
      `.menu-swatch[aria-label="${t("colorPicker.new")}"]`,
    );
    if (!add) throw new Error("tile for a new color missing");
    await click(add);
    await submitColor("#aa3366");
  }

  async function submitColor(color: string) {
    const field = container.querySelector<HTMLInputElement>(".color-picker input[type='text']");
    if (!field) throw new Error("picker missing");
    await act(async () => {
      Reflect.set(HTMLInputElement.prototype, "value", color, field);
      field.dispatchEvent(new Event("input", { bubbles: true }));
      await Promise.resolve();
    });
    await act(async () => {
      field.form?.requestSubmit();
      await Promise.resolve();
    });
    await settle();
  }

  function colorButton(): HTMLButtonElement {
    const found = container.querySelector<HTMLButtonElement>(
      `button[aria-haspopup="menu"][aria-label="${t("notes.color")}"]`,
    );
    if (!found) throw new Error("color button of the note missing");
    return found;
  }

  async function contextMenu(element: Element) {
    await act(async () => {
      element.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      await Promise.resolve();
    });
  }

  it("returns to the open note's color button", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    const opener = colorButton();
    await pickOwn(opener);
    expect(document.activeElement).toBe(opener);
  });

  it("returns to the color button of the paper sheet, after saving and after Escape", async () => {
    await render("paper");
    await click(rowButton("Einkaufen"));
    const opener = colorButton();
    await pickOwn(opener);
    expect(document.activeElement).toBe(opener);
    await click(opener);
    const add = document.querySelector<HTMLButtonElement>(
      `.menu-swatch[aria-label="${t("colorPicker.new")}"]`,
    );
    if (!add) throw new Error("tile for a new color missing");
    await click(add);
    const dialog = container.querySelector<HTMLElement>(".color-picker");
    if (!dialog) throw new Error("picker missing");
    await press(dialog, "Escape");
    expect(document.activeElement).toBe(opener);
  });

  it("returns to the row whose menu opened it", async () => {
    await render();
    const row = rowButton("Einkaufen");
    await contextMenu(row);
    await pickOwn();
    expect(document.activeElement).toBe(row);
  });

  it("returns to the category whose menu opened it", async () => {
    api.listCategories.mockResolvedValue([{ id: "c-work", name: "Beruf", color: "sky" }]);
    await render("hangar");
    api.updateCategory.mockResolvedValue({ id: "c-work", name: "Beruf", color: "#aa3366" });
    const entry = container.querySelector<HTMLElement>(".nav-pill");
    if (!entry) throw new Error("category missing");
    await contextMenu(entry);
    await pickOwn();
    expect(document.activeElement).toBe(entry);
  });

  it("returns to the selection bar, or into the list when the bar is gone", async () => {
    threeNotes();
    await render();
    await chooseRows("Einkaufen", "Projekt");
    await pickOwn(barButton(t("notes.color")));
    expect(api.setNoteColor).toHaveBeenCalledTimes(2);
    expect(document.activeElement).not.toBe(document.body);
    expect(document.activeElement).not.toBe(menuButton());
  });

  it("returns to the changed color's row, and after removing to the next one", async () => {
    stored = {
      ownColors: [
        { color: "#112233", name: "" },
        { color: "#445566", name: "" },
      ],
    };
    const applySaved: AppSettings["applySaved"] = (saved) => {
      app = { ...app, settings: { ...saved, autostart: false } };
      root.render(
        <I18nContext.Provider value={t}>
          <NotesArea app={app} />
        </I18nContext.Provider>,
      );
    };
    const palette = (...colors: string[]) => ({
      ...app.settings,
      ownColors: colors.map((color) => ({ color, name: "" })),
    });
    await render("hangar", { applySaved });
    await openSettings("colors");
    const field = (color: string) =>
      container.querySelector<HTMLButtonElement>(`.own-color [data-own-color="${color}"]`);

    api.updateOwnColor.mockResolvedValue(palette("#778899", "#445566"));
    const first = field("#112233");
    if (!first) throw new Error("own color missing");
    await click(first);
    await submitColor("#778899");
    expect(document.activeElement).toBe(field("#778899"));

    api.removeOwnColor.mockResolvedValue(palette("#445566"));
    await click(removeButton("#778899"));
    await nextFrame();
    expect(document.activeElement).toBe(field("#445566"));

    api.removeOwnColor.mockResolvedValue(palette());
    await click(removeButton("#445566"));
    await nextFrame();
    expect(document.activeElement).toBe(container.querySelector(".swatch.add"));

    function removeButton(color: string): HTMLButtonElement {
      const found = field(color)?.parentElement?.querySelector<HTMLButtonElement>(".icon-button");
      if (!found) throw new Error("remove button missing");
      return found;
    }
    async function nextFrame() {
      await act(async () => {
        await new Promise((resolve) => requestAnimationFrame(resolve));
      });
    }
  });
});

describe("notes area: the notes' font and size in the settings (ADR 0042)", () => {
  function byLabel(label: string): HTMLButtonElement {
    const found = container.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`);
    if (!found) throw new Error(`${label} missing`);
    return found;
  }

  it("offers each font as a radio button and saves the choice", async () => {
    await render("hangar");
    await openSettings("appearance");
    const fonts = Array.from(
      container.querySelectorAll<HTMLInputElement>(".font-choice input[type='radio']"),
    );
    expect(fonts).toHaveLength(10);
    expect(fonts.find((font) => font.checked)?.value).toBe("system");
    const mono = fonts.find((font) => font.value === "jetbrains-mono");
    if (!mono) throw new Error("JetBrains Mono missing");
    await click(mono);
    expect(api.setSettings).toHaveBeenLastCalledWith(
      expect.objectContaining({ noteFont: "jetbrains-mono" }),
    );
  });

  it.each([
    [70, "smaller"],
    [250, "larger"],
    [100, "reset"],
  ] as const)("keeps the focus on the button with nothing to do at %i", async (size, name) => {
    stored = { textSize: size };
    await render("hangar");
    await openSettings("appearance");
    const stuck = name === "reset" ? button(t("textSize.reset")) : byLabel(t(`textSize.${name}`));
    api.setNoteTextSize.mockClear();
    stuck.focus();
    await click(stuck);
    expect(api.setNoteTextSize).not.toHaveBeenCalled();
    expect(stuck.getAttribute("aria-disabled")).toBe("true");
    expect(stuck.hasAttribute("disabled")).toBe(false);
    expect(document.activeElement).toBe(stuck);
  });

  it("changes the text size a step at a time and back to normal", async () => {
    api.setNoteTextSize.mockImplementation((size: number) => Promise.resolve(size));
    stored = { textSize: 150 };
    await render("hangar");
    await openSettings("appearance");
    expect(container.querySelector(".text-size output")?.textContent).toBe("150\u00a0%");
    await click(byLabel(t("textSize.larger")));
    expect(api.setNoteTextSize).toHaveBeenLastCalledWith(175);
    await click(byLabel(t("textSize.smaller")));
    expect(api.setNoteTextSize).toHaveBeenLastCalledWith(125);
    await click(button(t("textSize.reset")));
    expect(api.setNoteTextSize).toHaveBeenLastCalledWith(100);
  });
});

describe("notes area: the app menu", () => {
  it("has the logo, the name and the version with beta", async () => {
    await render();
    const head = container.querySelector(".nav-head");
    expect(head?.firstElementChild?.classList.contains("app-menu")).toBe(true);
    expect(head?.lastElementChild?.classList.contains("brand")).toBe(true);
    expect(head?.querySelector(".brand-name")?.textContent).toBe("Hangar Note");
    expect(head?.querySelector(".brand-version")?.textContent).toMatch(
      new RegExp(`^\\d+\\.\\d+\\.\\d+(-\\d+)?${t("version.beta")}$`),
    );
    expect(head?.querySelector("svg.logo")).not.toBeNull();
    // The levels sit in the sidebar under its head; nothing above the notes.
    expect(container.querySelector(".nav .level-tabs")).not.toBeNull();
    expect(container.querySelector(".shell-main .level-tabs")).toBeNull();
  });

  it("is operated with the keyboard: Right opens a group, Left and Escape close", async () => {
    await render();
    const opener = menuButton();
    expect(opener.getAttribute("aria-haspopup")).toBe("menu");
    await act(async () => {
      opener.focus();
      await Promise.resolve();
    });
    await press(opener, "ArrowDown");
    await frames();
    expect(opener.getAttribute("aria-expanded")).toBe("true");
    const groups = Array.from(
      container.querySelectorAll<HTMLButtonElement>(".menu-root > .menu-entry > .menu-item"),
    );
    expect(groups.map((element) => element.querySelector(".menu-label")?.textContent)).toEqual([
      t("menu.file"),
      t("menu.edit"),
      t("menu.view"),
      t("menu.help"),
    ]);
    expect(document.activeElement).toBe(groups[0]);
    await press(groups[0] ?? opener, "ArrowDown");
    expect(document.activeElement).toBe(groups[1]);
    await press(groups[1] ?? opener, "ArrowRight");
    await frames();
    expect(groups[1]?.getAttribute("aria-expanded")).toBe("true");
    // Nothing open to edit: undo is greyed out, the focus starts on the first usable entry.
    expect(appMenuItem(t("menu.undo")).disabled).toBe(true);
    expect(document.activeElement).toBe(appMenuItem(t("menu.find")));
    await press(document.activeElement ?? opener, "ArrowLeft");
    expect(groups[1]?.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(groups[1]);
    await press(groups[1] ?? opener, "Escape");
    await frames();
    expect(container.querySelector(".menu-panel")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });

  it("chooses a level, a look and the keyboard shortcuts from its groups", async () => {
    withProjects();
    await render();
    await openAppMenu(t("menu.view"));
    // The shortcuts stand at the right of their entries.
    expect(appMenuItem(t("level.project")).querySelector(".menu-hint")?.textContent).toBe("Strg+2");
    await click(appMenuItem(t("level.project")));
    expect(chosenTabs()).toEqual(["project"]);
    await openAppMenu(t("menu.view"));
    expect(appMenuItem(t("look.hangar")).getAttribute("aria-checked")).toBe("true");
    expect(appMenuItem(t("look.paper")).getAttribute("aria-checked")).toBe("false");
    await click(appMenuItem(t("look.paper")));
    expect(api.setSettings).toHaveBeenLastCalledWith(expect.objectContaining({ look: "paper" }));
    await openAppMenu(t("menu.file"));
    await click(appMenuItem(t("notes.settings")));
    await frames();
    expect(currentPlaces()).toEqual([t("notes.settings")]);
    await openAppMenu(t("menu.help"));
    await click(appMenuItem(t("menu.keys")));
    const dialog = container.querySelector(".keys-dialog");
    expect(dialog?.textContent).toContain(t("format.bold"));
    const close = dialog?.querySelector<HTMLButtonElement>(".keys-head button");
    if (!close) throw new Error("close button missing");
    await click(close);
    expect(container.querySelector(".keys-dialog")).toBeNull();
  });

  /** ADR 0026: Help's "Third-party licenses" loads the shipped notices only when it opens. */
  it("shows the third-party licenses from the Help menu, loaded on request", async () => {
    await render();
    expect(api.getThirdPartyNotices).not.toHaveBeenCalled();
    await openAppMenu(t("menu.help"));
    await click(appMenuItem(t("menu.licenses")));
    await vi.waitFor(() => {
      expect(container.querySelector(".licenses-text h3")?.textContent).toBe("serde 1.0.229");
    });
    expect(api.getThirdPartyNotices).toHaveBeenCalledTimes(1);
    const dialog = container.querySelector(".licenses-dialog");
    expect(dialog?.querySelector("h2")?.textContent).toBe(t("menu.licenses"));
    const close = dialog?.querySelector<HTMLButtonElement>(".licenses-head button");
    if (!close) throw new Error("close button missing");
    await click(close);
    expect(container.querySelector(".licenses-dialog")).toBeNull();
  });

  it("says so when the third-party licenses cannot be read", async () => {
    api.getThirdPartyNotices.mockRejectedValue("notices-unreadable");
    await render();
    await openAppMenu(t("menu.help"));
    await click(appMenuItem(t("menu.licenses")));
    await vi.waitFor(() => {
      expect(container.querySelector(".licenses-dialog [role='alert']")?.textContent).toBe(
        t("licenses.unreadable"),
      );
    });
    expect(container.querySelector(".licenses-text")).toBeNull();
  });

  /** A package's reference to its license text scrolls there inside the dialog, nothing navigates. */
  it("leads from a package's reference to its license text", async () => {
    api.getThirdPartyNotices.mockResolvedValue(
      [
        "# Third-party notices",
        "",
        "### serde 1.0.229",
        "",
        "- Source: <https://github.com/serde-rs/serde>",
        "- License text: [MIT 10](#mit-10)",
        "",
        "## License texts",
        "",
        "### MIT 10",
        "",
        "Used by: serde 1.0.229",
      ].join("\n"),
    );
    const scroll = vi
      .spyOn(HTMLElement.prototype, "scrollIntoView")
      .mockImplementation(() => undefined);
    try {
      await render();
      await openAppMenu(t("menu.help"));
      await click(appMenuItem(t("menu.licenses")));
      const reference = await vi.waitFor(() => {
        const found = container.querySelector<HTMLButtonElement>(
          ".licenses-text button.licenses-jump",
        );
        if (!found) throw new Error("reference not linked yet");
        return found;
      });
      expect(reference.textContent).toBe("MIT 10");
      // The source address stays plain text.
      expect(container.querySelector(".licenses-text span.md-link")?.textContent).toBe(
        "https://github.com/serde-rs/serde",
      );
      await click(reference);
      const heading = document.activeElement;
      expect(heading?.tagName).toBe("H3");
      expect(heading?.textContent).toBe("MIT 10");
      expect(scroll).toHaveBeenCalledTimes(1);
      expect(scroll.mock.contexts[0]).toBe(heading);
      expect(window.location.hash).toBe("");
      expect(container.querySelector(".licenses-dialog")).not.toBeNull();
    } finally {
      scroll.mockRestore();
    }
  });

  /**
   * A combination the menu names is one the notes area answers to: "Strg+N" beside "New note"
   * while only Ctrl+Shift+N starts one promised a key that does nothing. Undo, redo and select
   * all are the editor's own keys (CodeMirror binds them), so they are left out.
   */
  it("names only combinations the notes area answers to", async () => {
    withProjects();
    await render();
    const editorKeys = [t("menu.undo"), t("menu.redo"), t("menu.selectAll")];
    const named: [string, string][] = [];
    for (const group of [t("menu.file"), t("menu.edit"), t("menu.view"), t("menu.help")]) {
      await openAppMenu(group);
      for (const item of container.querySelectorAll(".menu-panel:not(.menu-root) .menu-item")) {
        const label = item.querySelector(".menu-label")?.textContent ?? "";
        const hint = item.querySelector(".menu-hint")?.textContent ?? "";
        if (hint !== "" && !editorKeys.includes(label)) named.push([label, hint]);
      }
      await click(menuButton());
    }
    expect(named.map(([label]) => label)).toContain(t("notes.new"));
    const platform = currentPlatform();
    for (const [label, hint] of named) {
      const parts = hint.split("+");
      const key = parts.at(-1) ?? "";
      const shift = parts.includes(t("key.shift"));
      const event = {
        key: shift || /^F\d+$/.test(key) ? key.toUpperCase() : key.toLowerCase(),
        code: /^\d$/.test(key) ? `Digit${key}` : `Key${key.toUpperCase()}`,
        ctrlKey: parts.includes(t("key.ctrl")),
        shiftKey: shift,
        altKey: false,
        metaKey: false,
      };
      const answered =
        matchHubShortcut(event, platform) !== null ||
        matchLevelShortcut(event, platform) !== null ||
        matchSidebarShortcut(event, platform) ||
        matchFocusShortcut(event, platform) ||
        matchPrintShortcut(event, platform) ||
        matchPaletteShortcut(event, platform) !== null ||
        matchFindShortcut(event, platform) !== null;
      expect(answered, `${label}: ${hint}`).toBe(true);
    }
    await openAppMenu(t("menu.file"));
    expect(appMenuItem(t("notes.new")).querySelector(".menu-hint")?.textContent).toBe(
      "Strg+Umschalt+N",
    );
  });

  /** ADR 0012: the combination for a new sticky note anywhere, as the settings have it. */
  it("lists the combination for a new note anywhere among the keyboard shortcuts", async () => {
    stored = { newNoteShortcut: "win-shift-alt-n", newNoteShortcutState: "active" };
    await render();
    await openAppMenu(t("menu.help"));
    await click(appMenuItem(t("menu.keys")));
    const entry = (): string | null => {
      const terms = Array.from(container.querySelectorAll(".keys-dialog .keys-list > div"));
      const found = terms.find(
        (term) => term.querySelector("dd")?.textContent === t("keys.newAnywhere"),
      );
      return found?.querySelector("dt")?.textContent ?? null;
    };
    expect(entry()).toBe(newNoteShortcutLabel("win-shift-alt-n", currentPlatform(), t));
    // Right after the notes area's own "New note".
    const labels = Array.from(
      container.querySelectorAll(".keys-dialog dd"),
      (dd) => dd.textContent,
    );
    expect(labels.slice(0, 2)).toEqual([t("notes.new"), t("keys.newAnywhere")]);
  });

  it("says the combination for a new note anywhere is off, without a key to press", async () => {
    stored = { newNoteShortcut: "off", newNoteShortcutState: "active" };
    await render();
    await openAppMenu(t("menu.help"));
    await click(appMenuItem(t("menu.keys")));
    const term = Array.from(container.querySelectorAll(".keys-dialog .keys-list > div")).find(
      (entry) => entry.querySelector("dd")?.textContent === t("keys.newAnywhere"),
    );
    expect(term?.querySelector("dt")?.textContent).toBe(t("settings.newNoteShortcutOff"));
    expect(term?.querySelector("kbd")).toBeNull();
  });

  it("says the combination for a new note anywhere is taken, without a key to press", async () => {
    stored = { newNoteShortcut: "win-alt-n", newNoteShortcutState: "taken" };
    await render();
    await openAppMenu(t("menu.help"));
    await click(appMenuItem(t("menu.keys")));
    const entries = Array.from(container.querySelectorAll(".keys-dialog .keys-list > div"));
    const term = entries.find((entry) =>
      entry.querySelector("dd")?.textContent.startsWith(t("keys.newAnywhere")),
    );
    // Still right after "New note", the combination named but as a state, not as a key.
    expect(entries.indexOf(term ?? entries[0] ?? container)).toBe(1);
    expect(term?.querySelector("dt")?.textContent).toBe(
      newNoteShortcutLabel("win-alt-n", currentPlatform(), t),
    );
    expect(term?.querySelector("dd")?.textContent).toContain(t("keys.newAnywhereTaken"));
    expect(term?.querySelector("kbd")).toBeNull();
  });

  /** ADR 0035: a combination the desktop may not deliver is named as such in the list too. */
  it("says the combination for a new note anywhere is unreliable on this desktop", async () => {
    stored = { newNoteShortcut: "win-alt-n", newNoteShortcutState: "unreliable" };
    await render();
    await openAppMenu(t("menu.help"));
    await click(appMenuItem(t("menu.keys")));
    const entries = Array.from(container.querySelectorAll(".keys-dialog .keys-list > div"));
    const term = entries.find((entry) =>
      entry.querySelector("dd")?.textContent.startsWith(t("keys.newAnywhere")),
    );
    expect(term?.querySelector("dd")?.textContent).toContain(t("keys.unreliable"));
    expect(term?.querySelector("kbd")).toBeNull();
  });

  /** ADR 0017: the quick search and the note from the clipboard among the keyboard shortcuts. */
  it("lists the quick search and the note from the clipboard as the settings have them", async () => {
    stored = {
      newNoteShortcut: "win-alt-n",
      newNoteShortcutState: "active",
      quickSearchShortcut: "win-alt-f",
      quickSearchShortcutState: "active",
      clipboardNoteShortcut: "off",
      clipboardNoteShortcutState: "off",
    };
    await render();
    await openAppMenu(t("menu.help"));
    await click(appMenuItem(t("menu.keys")));
    const entries = Array.from(container.querySelectorAll(".keys-dialog .keys-list > div"));
    const term = (label: string) =>
      entries.find((entry) => entry.querySelector("dd")?.textContent === label);
    expect(term(t("keys.quickSearch"))?.querySelector("kbd")?.textContent).toBe(
      quickSearchShortcutLabel("win-alt-f", currentPlatform(), t),
    );
    expect(term(t("keys.clipboardNote"))?.querySelector("dt")?.textContent).toBe(
      t("settings.newNoteShortcutOff"),
    );
    const labels = entries.map((entry) => entry.querySelector("dd")?.textContent);
    expect(labels.slice(0, 4)).toEqual([
      t("notes.new"),
      t("keys.newAnywhere"),
      t("keys.quickSearch"),
      t("keys.clipboardNote"),
    ]);
  });

  it("leaves the combination for a new note anywhere out with a backend that has none", async () => {
    await render();
    await openAppMenu(t("menu.help"));
    await click(appMenuItem(t("menu.keys")));
    expect(container.querySelector(".keys-dialog")?.textContent).not.toContain(
      t("keys.newAnywhere"),
    );
  });

  it("undoes in the open note and starts a new note from its groups", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await openAppMenu(t("menu.edit"));
    expect(appMenuItem(t("menu.undo")).disabled).toBe(false);
    await click(menuButton());
    await openAppMenu(t("menu.file"));
    await click(appMenuItem(t("notes.new")));
    await type("Neu");
    expect(api.createNote).toHaveBeenCalledTimes(1);
  });
});

describe("notes area: notes synced through Hangar Drive", () => {
  const syncedA: DriveSyncView = {
    phase: "active",
    lastSyncMs: Date.now(),
    synced: { general: [A] },
    pending: 0,
    paused: 0,
    conflicts: 0,
  };

  /** The sync mark of a row (or card), `null` without one. */
  function syncMark(title: string): Element | null {
    return rowButton(title).closest("li")?.querySelector(".note-row-synced") ?? null;
  }

  function footerSynced(): Element | null {
    return container.querySelector(".cursor-footer .cursor-synced");
  }

  it.each(ALL_LOOKS)("marks only the synced note's row in %s, with its words", async (variant) => {
    api.getDriveSyncStatus.mockResolvedValue(syncedA);
    await render(variant);
    const mark = syncMark("Einkaufen");
    expect(mark?.getAttribute("title")).toBe(t("drive.synced"));
    // Screen readers hear it with the row, sighted people see the cloud.
    expect(mark?.querySelector(".sr-only")?.textContent).toBe(t("drive.synced"));
    expect(mark?.querySelector("svg")).not.toBeNull();
    expect(syncMark("Projekt")).toBeNull();
    // The title and the row's own marks stay.
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
  });

  it.each(ALL_LOOKS)(
    "says so in the status line of the open synced note in %s",
    async (variant) => {
      api.getDriveSyncStatus.mockResolvedValue(syncedA);
      await render(variant);
      await click(rowButton("Einkaufen"));
      expect(footerSynced()?.textContent).toBe(t("drive.synced"));
      expect(footerSynced()?.closest('[aria-hidden="true"]')).toBeNull();
    },
  );

  it("leaves the status line of a note that is not synced alone", async () => {
    api.getDriveSyncStatus.mockResolvedValue(syncedA);
    await render("hangar");
    await click(rowButton("Projekt"));
    expect(container.querySelector(".cursor-footer")).not.toBeNull();
    expect(footerSynced()).toBeNull();
  });

  it("marks nothing while the sync is not active, even for listed notes", async () => {
    api.getDriveSyncStatus.mockResolvedValue({ ...syncedA, phase: "attention" });
    await render("hangar");
    await click(rowButton("Einkaufen"));
    expect(container.querySelector(".note-row-synced")).toBeNull();
    expect(footerSynced()).toBeNull();
  });

  it("follows the backend's event without a reload", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    expect(syncMark("Einkaufen")).toBeNull();
    await act(async () => {
      driveChanged(syncedA);
      await Promise.resolve();
    });
    expect(syncMark("Einkaufen")).not.toBeNull();
    expect(footerSynced()).not.toBeNull();
    await act(async () => {
      driveChanged({ phase: "declined", synced: {}, pending: 0, paused: 0, conflicts: 0 });
      await Promise.resolve();
    });
    expect(syncMark("Einkaufen")).toBeNull();
    expect(footerSynced()).toBeNull();
  });

  it("shows where the sync stands in the settings, without any control", async () => {
    api.getDriveSyncStatus.mockResolvedValue(syncedA);
    await render("hangar");
    await openSettings("connections");
    const section = container.querySelector(".drive-sync");
    expect(section?.getAttribute("role")).toBe("group");
    expect(section?.textContent).toContain(t("drive.title"));
    expect(section?.querySelector('[role="status"]')?.textContent).toBe(t("drive.active"));
    expect(section?.querySelector(".drive-status-when")?.textContent).toMatch(
      /^Zuletzt synchronisiert: /,
    );
    expect(section?.querySelector("button, input, select, a")).toBeNull();
  });

  /** Hangar Drive's sign in the title area, `null` without one. */
  function driveSign(): HTMLButtonElement | null {
    return container.querySelector<HTMLButtonElement>(".drive-sign");
  }

  it.each(ALL_LOOKS)("shows Hangar Drive's sign right before the look switch in %s", async (v) => {
    api.getDriveSyncStatus.mockResolvedValue(syncedA);
    await render(v);
    const sign = driveSign();
    expect(sign?.closest(".drive-sign-wrap")?.nextElementSibling?.classList).toContain(
      "look-switch",
    );
    expect(sign?.dataset.sign).toBe("synced");
    expect(sign?.getAttribute("aria-label")).toBe(t("drive.signSynced"));
    expect(sign?.title).toBe(t("drive.signSynced"));
    // With a note open it moves along with the switch into the note's bar.
    await click(rowButton("Einkaufen"));
    expect(container.querySelectorAll(".drive-sign")).toHaveLength(
      container.querySelectorAll(".look-switch").length,
    );
    expect(driveSign()?.closest(".drive-sign-wrap")?.nextElementSibling?.classList).toContain(
      "look-switch",
    );
  });

  it.each(ALL_LOOKS)("shows no sign without Hangar Drive in %s", async (variant) => {
    await render(variant);
    expect(container.querySelector(".look-switch")).not.toBeNull();
    expect(driveSign()).toBeNull();
    expect(container.querySelector(".hangar-drive-logo")).toBeNull();
  });

  it("opens its sentence and the last sync on a click or Enter, Escape and leaving close it", async () => {
    api.getDriveSyncStatus.mockResolvedValue(syncedA);
    await render("hangar");
    const sign = driveSign();
    if (!sign) throw new Error("sign missing");
    const bubble = document.getElementById(sign.getAttribute("aria-describedby") ?? "");
    expect(bubble?.querySelector(".drive-bubble-text")?.textContent).toBe(t("drive.active"));
    expect(bubble?.querySelector(".drive-bubble-when")?.textContent).toMatch(
      /^Zuletzt synchronisiert: /,
    );
    expect(sign.getAttribute("aria-expanded")).toBe("false");
    expect(bubble?.classList.contains("open")).toBe(false);
    await click(sign);
    expect(sign.getAttribute("aria-expanded")).toBe("true");
    expect(bubble?.classList.contains("open")).toBe(true);
    await press(sign, "Escape");
    expect(sign.getAttribute("aria-expanded")).toBe("false");
    // A button: Enter clicks it in the browser; here the click stands for it.
    expect(sign.type).toBe("button");
    await click(sign);
    expect(bubble?.classList.contains("open")).toBe(true);
    await act(async () => {
      sign.dispatchEvent(new FocusEvent("focusout", { bubbles: true }));
      await Promise.resolve();
    });
    expect(sign.getAttribute("aria-expanded")).toBe("false");
    expect(bubble?.classList.contains("open")).toBe(false);
  });

  it("runs while notes are on their way, then pops the check once", async () => {
    api.getDriveSyncStatus.mockResolvedValue({ ...syncedA, pending: 2, paused: 0, conflicts: 0 });
    await render("hangar");
    let sign = driveSign();
    expect(sign?.dataset.sign).toBe("syncing");
    expect(sign?.getAttribute("aria-label")).toBe(t("drive.signSyncing"));
    expect(sign?.querySelector(".drive-flow")).not.toBeNull();
    expect(sign?.querySelector(".drive-badge")).toBeNull();
    expect(sign?.classList.contains("settle")).toBe(false);
    const bubble = () =>
      document.getElementById(driveSign()?.getAttribute("aria-describedby") ?? "");
    expect(bubble()?.querySelector(".drive-bubble-text")?.textContent).toBe(
      "Wird gesichert: 2 Notizen",
    );
    await act(async () => {
      driveChanged({ ...syncedA, pending: 1, paused: 0, conflicts: 0 });
      await Promise.resolve();
    });
    expect(bubble()?.querySelector(".drive-bubble-text")?.textContent).toBe(
      "Wird gesichert: 1 Notiz",
    );
    await act(async () => {
      driveChanged({ ...syncedA, pending: 0, paused: 0, conflicts: 0 });
      await Promise.resolve();
    });
    sign = driveSign();
    expect(sign?.dataset.sign).toBe("synced");
    expect(sign?.querySelector(".drive-flow")).toBeNull();
    expect(sign?.querySelector(".drive-badge.synced")).not.toBeNull();
    expect(sign?.classList.contains("settle")).toBe(true);
    // Once: the end of the pop takes it away, and a newer view that stays synced keeps it away.
    await act(async () => {
      sign
        ?.querySelector(".drive-badge")
        ?.dispatchEvent(new Event("animationend", { bubbles: true }));
      await Promise.resolve();
    });
    expect(driveSign()?.classList.contains("settle")).toBe(false);
    await act(async () => {
      driveChanged({
        ...syncedA,
        lastSyncMs: Date.now() + 1,
        pending: 0,
        paused: 0,
        conflicts: 0,
      });
      await Promise.resolve();
    });
    expect(driveSign()?.classList.contains("settle")).toBe(false);
  });

  it("shows a conflict as the orange sign and a pause as the quiet one", async () => {
    api.getDriveSyncStatus.mockResolvedValue({ ...syncedA, pending: 2, conflicts: 1 });
    await render("hangar");
    expect(driveSign()?.dataset.sign).toBe("problem");
    expect(driveSign()?.querySelector(".drive-badge.problem")).not.toBeNull();
    expect(driveSign()?.getAttribute("aria-label")).toBe(t("drive.signProblem"));
    const bubble = () =>
      document.getElementById(driveSign()?.getAttribute("aria-describedby") ?? "");
    expect(bubble()?.querySelector(".drive-bubble-text")?.textContent).toBe(
      "Hangar Drive meldet einen Konflikt bei 1 Notiz. Schau dort kurz nach.",
    );
    await act(async () => {
      driveChanged({ ...syncedA, paused: 3 });
      await Promise.resolve();
    });
    expect(driveSign()?.dataset.sign).toBe("quiet");
    expect(driveSign()?.querySelector(".drive-badge.quiet")).not.toBeNull();
    expect(bubble()?.querySelector(".drive-bubble-text")?.textContent).toBe(t("drive.paused"));
    // The note rows keep their own marks: the synced one stays marked.
    expect(syncMark("Einkaufen")).not.toBeNull();
  });

  it("does not pop the check when a window opens on all synced", async () => {
    api.getDriveSyncStatus.mockResolvedValue(syncedA);
    await render("hangar");
    expect(driveSign()?.dataset.sign).toBe("synced");
    expect(driveSign()?.classList.contains("settle")).toBe(false);
  });

  it("goes quiet for a step in Hangar Drive and orange for a problem, never a control", async () => {
    await render("hangar");
    for (const [view, sign, name] of [
      [
        { phase: "asked", synced: {}, pending: 0, paused: 0, conflicts: 0 },
        "quiet",
        "drive.signQuiet",
      ],
      [
        { phase: "notRunning", synced: {}, pending: 0, paused: 0, conflicts: 0 },
        "quiet",
        "drive.signQuiet",
      ],
      [
        { phase: "attention", synced: {}, pending: 0, paused: 0, conflicts: 0 },
        "problem",
        "drive.signProblem",
      ],
      [
        { phase: "unavailable", synced: {}, pending: 0, paused: 0, conflicts: 0 },
        "problem",
        "drive.signProblem",
      ],
    ] as const) {
      await act(async () => {
        driveChanged(view);
        await Promise.resolve();
      });
      expect(driveSign()?.dataset.sign, view.phase).toBe(sign);
      expect(driveSign()?.querySelector(`.drive-badge.${sign}`), view.phase).not.toBeNull();
      expect(driveSign()?.getAttribute("aria-label")).toBe(t(name));
    }
    await click(driveSign() ?? document.body);
    const bubble = document.getElementById(driveSign()?.getAttribute("aria-describedby") ?? "");
    expect(bubble?.querySelector(".drive-bubble-text")?.textContent).toBe(t("drive.unavailable"));
    expect(bubble?.querySelector(".drive-bubble-when")).toBeNull();
    expect(bubble?.querySelector("button, a, input")).toBeNull();
    // Hangar Drive goes away: no sign, and no bubble left open for its return.
    await act(async () => {
      driveChanged({ phase: "absent", synced: {}, pending: 0, paused: 0, conflicts: 0 });
      await Promise.resolve();
    });
    expect(driveSign()).toBeNull();
  });

  it("leaves the settings without the section when there is no Hangar Drive", async () => {
    await render("hangar");
    await openSettings("connections");
    expect(container.querySelector(".drive-sync")).toBeNull();
    await act(async () => {
      driveChanged({ phase: "asked", synced: {}, pending: 0, paused: 0, conflicts: 0 });
      await Promise.resolve();
    });
    expect(container.querySelector('.drive-sync [role="status"]')?.textContent).toBe(
      t("drive.asked"),
    );
  });
});

describe("notes area: categories (ADR 0011)", () => {
  const WORK = { id: "c-work", name: "Beruf", color: "sky" as const };
  const HOME = { id: "c-home", name: "Zuhause", color: "mint" as const };

  function withCategories() {
    api.listCategories.mockResolvedValue([WORK, HOME]);
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { categories: [HOME.id] }),
      row(B, "Projekt", "sky", { categories: [WORK.id, HOME.id] }),
    ]);
  }

  /** A menu item by its role and accessible name (its `aria-label`, else its text). */
  function byRole(role: string, name: string): HTMLButtonElement {
    const found = Array.from(
      container.ownerDocument.querySelectorAll<HTMLButtonElement>(`[role="${role}"]`),
    ).find((element) => (element.getAttribute("aria-label") ?? element.textContent) === name);
    if (!found) throw new Error(`${role} ${name} missing`);
    return found;
  }

  function pill(name: string): HTMLButtonElement {
    const found = Array.from(container.querySelectorAll<HTMLButtonElement>(".nav-pill")).find(
      (element) => element.querySelector(".nav-pill-label")?.textContent === name,
    );
    if (!found) throw new Error(`category ${name} missing`);
    return found;
  }

  async function rightClick(element: Element) {
    await act(async () => {
      element.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      await Promise.resolve();
    });
    await settle();
  }

  it("shows the categories above the colors, filters by them and combines with the colors", async () => {
    withCategories();
    await render("hangar");
    const labels = Array.from(container.querySelectorAll(".nav-section-label")).map(
      (element) => element.textContent,
    );
    expect(labels.indexOf(t("categories.heading"))).toBeLessThan(labels.indexOf(t("notes.colors")));
    expect(pill("Beruf").querySelector(".nav-pill-count")?.textContent).toBe("1");
    expect(pill("Zuhause").querySelector(".nav-pill-count")?.textContent).toBe("2");
    // The rows show their categories quietly, named in full.
    const dots = rowButton("Projekt").querySelector(".note-row-cats");
    expect(dots?.querySelectorAll(".note-row-cat")).toHaveLength(2);
    expect(dots?.getAttribute("title")).toBe(t("categories.of", { names: "Beruf, Zuhause" }));

    await click(pill("Beruf"));
    expect(pill("Beruf").getAttribute("aria-pressed")).toBe("true");
    expect(titles()).toEqual(["Projekt"]);
    // Any chosen category.
    await click(pill("Zuhause"));
    expect(titles().sort()).toEqual(["Einkaufen", "Projekt"]);
    // And a color on top: both have to fit.
    await click(navColor(t("color.mint")));
    expect(titles()).toEqual(["Einkaufen"]);
    await click(pill("Zuhause"));
    expect(titles()).toEqual([]);
    expect(container.textContent).toContain(t("notes.noFilterMatches"));
    const clear = container.querySelector<HTMLButtonElement>(".notes-empty button");
    if (!clear) throw new Error("clear filter missing");
    expect(clear.textContent).toBe(t("nav.colorsClear"));
    await click(clear);
    expect(titles().sort()).toEqual(["Einkaufen", "Projekt"]);
  });

  it("files a note from its menu without a mouse, and takes it out again", async () => {
    withCategories();
    api.setNoteCategory.mockResolvedValueOnce([WORK.id, HOME.id]);
    await render();
    const item = rowButton("Einkaufen").closest("li");
    if (!item) throw new Error("row item missing");
    await rightClick(item);
    // A screen reader hears what the item is, not the name alone (the heading is hidden).
    const work = byRole("menuitemcheckbox", t("categories.of", { names: "Beruf" }));
    expect(work.getAttribute("aria-checked")).toBe("false");
    expect(menuItem("Zuhause").getAttribute("aria-checked")).toBe("true");
    await click(work);
    expect(api.setNoteCategory).toHaveBeenCalledWith(GENERAL, A, WORK.id, true);
    // The menu stays open for the next one and shows the check at once.
    expect(menuItem("Beruf").getAttribute("aria-checked")).toBe("true");
    api.setNoteCategory.mockResolvedValueOnce([WORK.id]);
    await click(menuItem("Zuhause"));
    expect(api.setNoteCategory).toHaveBeenLastCalledWith(GENERAL, A, HOME.id, false);
    expect(menuItem("Zuhause").getAttribute("aria-checked")).toBe("false");
  });

  it("files a note by dragging its row onto a category", async () => {
    withCategories();
    api.setNoteCategory.mockResolvedValue([WORK.id, HOME.id]);
    await render("hangar");
    const item = rowButton("Einkaufen").closest("li");
    if (!item) throw new Error("row item missing");
    const target = pill("Beruf");
    const fromPoint = vi.fn((): Element => target);
    Reflect.set(document, "elementFromPoint", fromPoint);
    const pointer = (type: string, x: number, on: EventTarget = window) =>
      act(async () => {
        on.dispatchEvent(
          new PointerEvent(type, {
            bubbles: true,
            pointerId: 1,
            pointerType: "mouse",
            button: 0,
            clientX: x,
            clientY: 10,
          }),
        );
        await Promise.resolve();
      });
    await pointer("pointerdown", 10, item);
    await pointer("pointermove", 12);
    // A wobble is still a click: nothing shows yet.
    expect(container.ownerDocument.querySelector(".drag-ghost")).toBeNull();
    await pointer("pointermove", 60);
    expect(container.ownerDocument.querySelector(".drag-ghost")?.textContent).toBe("Einkaufen");
    expect(pill("Beruf").classList.contains("drop-over")).toBe(true);
    expect(pill("Zuhause").classList.contains("drop-ready")).toBe(true);
    await pointer("pointerup", 60);
    await settle();
    expect(api.setNoteCategory).toHaveBeenCalledWith(GENERAL, A, WORK.id, true);
    expect(container.ownerDocument.querySelector(".drag-ghost")).toBeNull();
    expect(container.textContent).toContain(
      t("categories.added", { title: "Einkaufen", name: "Beruf" }),
    );
    Reflect.deleteProperty(document, "elementFromPoint");
  });

  it("creates a category from the +, and keeps a name in use in the field", async () => {
    withCategories();
    api.createCategory.mockResolvedValue({ id: "c-new", name: "Reisen", color: "lilac" });
    await render();
    await click(button(t("categories.new")));
    const field = container.querySelector<HTMLInputElement>(".nav-pill-input");
    if (!field) throw new Error("name field missing");
    expect(document.activeElement).toBe(field);
    field.value = "beruf";
    await press(field, "Enter");
    expect(api.createCategory).not.toHaveBeenCalled();
    expect(container.querySelector(".nav-field-error")?.textContent).toBe(t("categories.exists"));
    field.value = "Reisen";
    await press(field, "Enter");
    expect(api.createCategory).toHaveBeenCalledWith("Reisen");
    expect(pill("Reisen")).toBeTruthy();
  });

  it("deletes a category with notes and brings it back on Undo", async () => {
    withCategories();
    const deleted = {
      category: WORK,
      position: 0,
      members: [{ scope: "general", note: B }],
    };
    api.deleteCategory.mockResolvedValue(deleted);
    api.restoreCategory.mockResolvedValue(WORK);
    await render();
    await rightClick(pill("Beruf"));
    await click(menuItem(t("categories.delete")));
    expect(api.deleteCategory).toHaveBeenCalledWith(WORK.id);
    expect(container.querySelectorAll(".nav-pill")).toHaveLength(1);
    expect(container.textContent).toContain(t("categories.deleted", { name: "Beruf" }));
    await click(button(t("notes.undo")));
    expect(api.restoreCategory).toHaveBeenCalledWith(deleted);
    expect(api.listCategories.mock.calls.length).toBeGreaterThan(1);
  });

  it("shows everything but changes nothing while read only, and says why", async () => {
    withCategories();
    api.getStatus.mockResolvedValue(readOnly);
    await render();
    const add = button(t("categories.new"));
    expect(add.getAttribute("aria-disabled")).toBe("true");
    expect(add.title).toBe(t("categories.readOnly"));
    await click(add);
    expect(container.querySelector(".nav-pill-input")).toBeNull();
    expect(container.textContent).toContain(t("categories.readOnly"));
    // The pill opens no menu; the row's menu shows the checks, disabled.
    await rightClick(pill("Beruf"));
    expect(container.ownerDocument.querySelector(".popup-menu")).toBeNull();
    const item = rowButton("Projekt").closest("li");
    if (!item) throw new Error("row item missing");
    await rightClick(item);
    expect(menuItem("Beruf").disabled).toBe(true);
    expect(menuItem("Beruf").getAttribute("aria-checked")).toBe("true");
    expect(api.setNoteCategory).not.toHaveBeenCalled();
    // Filtering still works.
    await click(pill("Beruf"));
    expect(titles()).toEqual(["Projekt"]);
  });
});

describe("notes area: moving a task on the calendar (ADR 0062)", () => {
  const TEXT = "Einkaufen\r\n\r\n- [ ] Milch @2026-12-23 09:00 @weekly\r\n";
  const found = (): OpenTasks => ({
    cut: false,
    notes: [
      {
        folderKey: "general",
        path: null,
        id: A,
        title: "Einkaufen",
        version: "v-read",
        updatedAt: 1,
        color: "mint",
        onDesktop: false,
        tasks: [{ line: 2, text: "Milch", due: "2026-12-23", time: "09:00", repeat: "weekly" }],
      },
    ],
  });

  it("gives the focus back to the sidebar entry, not to the button of the note of today", async () => {
    await render("hangar");
    await click(navItem(t("day.today")));
    expect(currentPlaces()).toEqual([t("day.today")]);
    await act(async () => {
      button(t("notes.back")).click();
      await new Promise((resolve) => setTimeout(resolve, 50));
    });
    expect(document.activeElement).toBe(navItem(t("day.today")));
  });

  async function moveOneDay() {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 11, 23, 12, 0, 0));
    api.openTasks.mockResolvedValue(found());
    await render("hangar");
    await click(navItem(t("calendar.title")));
    const task = container.querySelector<HTMLElement>(".cal-list .task-text");
    if (!task) throw new Error("task missing");
    await press(task, " ");
    await press(document.body, "ArrowRight");
    await press(document.body, "Enter");
    vi.useRealTimers();
  }

  it("changes only the date, against the version read, and undoes it", async () => {
    api.readNote.mockResolvedValue(opened(A, "Einkaufen", { text: TEXT, version: "v-read" }));
    api.writeNote.mockResolvedValue("v-moved");
    await moveOneDay();
    expect(api.writeNote).toHaveBeenCalledWith(
      GENERAL,
      A,
      TEXT.replace("2026-12-23", "2026-12-24"),
      "v-read",
    );
    await click(button(t("notes.undo")));
    expect(api.writeNote).toHaveBeenLastCalledWith(GENERAL, A, TEXT, "v-moved");
  });

  it("saves what was typed before Undo, which then leaves the text alone", async () => {
    // A file as the backend keeps it: a write against another version is refused.
    let file = { text: TEXT, version: "v-read" };
    api.readNote.mockImplementation(() => Promise.resolve(opened(A, "Einkaufen", file)));
    api.writeNote.mockImplementation(
      (_folder: unknown, _id: string, text: string, expected: string) => {
        if (expected !== file.version) {
          // The backend answers with a bare code.
          // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
          return Promise.reject("changed");
        }
        file = { text, version: `${file.version}+` };
        return Promise.resolve(file.version);
      },
    );
    await moveOneDay();
    await click(button(t("notes.back")));
    await click(rowButton("Einkaufen"));
    const typed = `${file.text}Brot\r\n`;
    await act(async () => {
      editor.text = typed;
      editor.options?.onChange(typed);
      await Promise.resolve();
    });
    await click(button(t("notes.undo")));
    expect(file.text).toBe(typed);
  });

  it("writes nothing into a note changed since it was read, and says so", async () => {
    api.readNote.mockResolvedValue(
      opened(A, "Einkaufen", { text: `new\n${TEXT}`, version: "v-other" }),
    );
    await moveOneDay();
    expect(api.writeNote).not.toHaveBeenCalled();
    expect(container.textContent).toContain(t("calendar.changed", { title: "Einkaufen" }));
  });
});

describe("notes area: open tasks and links between notes (ADR 0016)", () => {
  const tasks = (extra: Partial<OpenTasks["notes"][number]> = {}): OpenTasks => ({
    cut: false,
    notes: [
      {
        folderKey: "general",
        path: null,
        id: A,
        title: "Einkaufen",
        version: "v-read",
        updatedAt: 1,
        color: "mint",
        onDesktop: false,
        tasks: [{ line: 2, text: "**zwei** mit [[Projekt]]" }],
        ...extra,
      },
    ],
  });

  function taskBox(): HTMLInputElement {
    const box = container.querySelector<HTMLInputElement>(".task-box");
    if (!box) throw new Error("task box missing");
    return box;
  }

  it("lists the open tasks of the shown level and ticks one against the version read", async () => {
    api.openTasks.mockResolvedValue(tasks());
    await render("hangar");
    await click(navItem(t("tasks.title")));
    expect(api.openTasks).toHaveBeenCalledWith([GENERAL]);
    expect(currentPlaces()).toEqual([t("tasks.title")]);
    expect(container.querySelector(".pane-head h1")?.textContent).toBe(t("tasks.title"));
    expect(container.querySelector(".task-note")?.textContent).toBe("Einkaufen");
    // Plain words, never Markdown or brackets.
    expect(container.querySelector(".task-text")?.textContent).toBe("zwei mit Projekt");
    await click(taskBox());
    expect(api.setTaskDone).toHaveBeenCalledWith(GENERAL, A, 2, true, "v-read");
    expect(taskBox().checked).toBe(true);
    expect(container.querySelector(".task-item.is-done")).not.toBeNull();
    // A second click undoes it, with the version the first tick brought back.
    await click(taskBox());
    expect(api.setTaskDone).toHaveBeenLastCalledWith(GENERAL, A, 2, false, "v-ticked");
  });

  it("offers the way back after a tick wrote the next turn of a repeating task", async () => {
    api.openTasks.mockResolvedValue(tasks());
    api.setTaskDone.mockResolvedValue({
      version: "v-next",
      previous: "before",
      next: "2030-01-02",
    });
    await render("hangar");
    await click(navItem(t("tasks.title")));
    await click(taskBox());
    const notice = container.querySelector(".notice-float");
    expect(api.openTasks).toHaveBeenCalledTimes(2);
    const undo = Array.from(notice?.querySelectorAll("button") ?? []).find(
      (button) => button.textContent === t("notes.undo"),
    );
    if (!undo) throw new Error("no undo");
    await click(undo);
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, A, "before", "v-next");
  });

  it("saves what was typed before that way back, which then leaves the text alone", async () => {
    // A file as the backend keeps it: a write against another version is refused.
    let file = { text: "Einkaufen\n- [x] eins", version: "v-next" };
    api.openTasks.mockResolvedValue(tasks());
    api.setTaskDone.mockResolvedValue({
      version: "v-next",
      previous: "before",
      next: "2030-01-02",
    });
    api.readNote.mockImplementation(() => Promise.resolve(opened(A, "Einkaufen", file)));
    api.writeNote.mockImplementation(
      (_folder: unknown, _id: string, text: string, expected: string) => {
        if (expected !== file.version) {
          // The backend answers with a bare code.
          // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
          return Promise.reject("changed");
        }
        file = { text, version: `${file.version}+` };
        return Promise.resolve(file.version);
      },
    );
    await render("hangar");
    await click(navItem(t("tasks.title")));
    await click(taskBox());
    await click(button(t("notes.back")));
    await click(rowButton("Einkaufen"));
    const typed = `${file.text}\nBrot`;
    await act(async () => {
      editor.text = typed;
      editor.options?.onChange(typed);
      await Promise.resolve();
    });
    await click(button(t("notes.undo")));
    expect(file.text).toBe(typed);
  });

  it("shows every level's tasks after a click on the reminders' summary (ADR 0046)", async () => {
    api.listNoteFolders.mockResolvedValue([
      {
        folderKey: "general",
        path: null,
        name: null,
        noteCount: 1,
        archivedCount: 0,
        updatedAt: 1,
      },
      {
        folderKey: "w".repeat(32),
        path: "C:\\work",
        name: "work",
        noteCount: 1,
        archivedCount: 0,
        updatedAt: 1,
      },
    ]);
    api.openTasks.mockResolvedValue(tasks());
    await render("hangar");
    await click(tab("private"));
    api.takeHubRequests.mockResolvedValue([{ kind: "tasks" }]);
    await act(async () => {
      api.handlers.get("hub-requests")?.();
      await Promise.resolve();
    });
    await settle();
    expect(currentPlaces()).toEqual([t("tasks.title")]);
    expect(api.openTasks).toHaveBeenLastCalledWith([GENERAL, { path: "C:\\work" }]);
  });

  it("searches in the open note, but not from the list or its search field", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    const content = container.querySelector(".note-pane .cm-content");
    const list = container.querySelector(".notes-list input, input[type=search]");
    if (!content || !list) throw new Error("no note or no search field");
    editor.found = [];
    await press(list, "f", { code: "KeyF", ...COMMAND });
    await press(rowButton("Einkaufen"), "F3");
    expect(editor.found).toEqual([]);
    await press(content, "f", { code: "KeyF", ...COMMAND });
    await press(content, "F3");
    expect(editor.found.map(({ action }) => action)).toEqual(["find", "next"]);
  });

  it("searches from the menus, and nowhere without a note", async () => {
    await render();
    await openAppMenu(t("menu.edit"));
    expect(appMenuItem(t("find.menu")).disabled).toBe(true);
    expect(appMenuItem(t("find.replaceMenu")).disabled).toBe(true);
    await click(menuButton());
    await click(rowButton("Einkaufen"));
    editor.found = [];
    await openAppMenu(t("menu.edit"));
    await click(appMenuItem(t("find.replaceMenu")));
    await click(button(t("notes.more")));
    await click(menuItem(t("find.menu")));
    expect(editor.found.map(({ action }) => action)).toEqual(["replace", "find"]);
  });

  it("leaves the preview for a search", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await click(button(t("notes.preview")));
    expect(container.querySelector(".note-editor")?.closest("[hidden]")).not.toBeNull();
    editor.found = [];
    await pressWindow("f", { code: "KeyF", ...COMMAND });
    expect(container.querySelector(".note-editor")?.closest("[hidden]")).toBeNull();
    await vi.waitFor(() => {
      expect(editor.found.map(({ action }) => action)).toEqual(["find"]);
    });
  });

  it("keeps the cards of the preview, and the focus on one, when the window renders again", async () => {
    const path = `files/${"1".repeat(32)}/a.txt`;
    api.readNoteFile.mockResolvedValue({ name: "a.txt", size: 3, action: "open" });
    api.readNote.mockImplementation((_folder: unknown, id: string) =>
      Promise.resolve(opened(id, "Einkaufen", { text: `[a.txt](${path})` })),
    );
    await render();
    await click(rowButton("Einkaufen"));
    await click(button(t("notes.preview")));
    await act(async () => {
      await import("./markdownPreview");
    });
    await settle();
    const card = container.querySelector<HTMLButtonElement>(".note-preview button.note-file-card");
    if (!card) throw new Error("no card");
    card.focus();
    await rerender("hangar");
    await rerender("hangar");
    await pressWindow("Shift", {});
    await settle();
    expect(container.querySelector(".note-preview button.note-file-card")).toBe(card);
    expect(document.activeElement).toBe(card);
  });

  it("asks about a changed file, and opens it only on Open anyway", async () => {
    const path = `files/${"1".repeat(32)}/a.txt`;
    api.readNoteFile.mockResolvedValue({ name: "a.txt", size: 3, action: "open" });
    api.openNoteFile.mockRejectedValueOnce("file-changed").mockResolvedValue("open");
    api.readNote.mockImplementation((_folder: unknown, id: string) =>
      Promise.resolve(opened(id, "Einkaufen", { text: `[a.txt](${path})` })),
    );
    await render();
    await click(rowButton("Einkaufen"));
    await click(button(t("notes.preview")));
    await act(async () => {
      await import("./markdownPreview");
    });
    await settle();
    const card = container.querySelector<HTMLButtonElement>(".note-preview button.note-file-card");
    if (!card) throw new Error("no card");
    await click(card);
    expect(alertText()).toContain(t("files.changed"));
    expect(alertText()).toContain(t("files.reveal"));
    await click(button(t("files.openAnyway")));
    expect(api.openNoteFile.mock.calls.map((call: unknown[]) => call[2])).toEqual([
      "open",
      "anyway",
    ]);
    expect(container.textContent).not.toContain(t("files.changed"));
  });

  it("says so when a repeating task's tick can no longer be undone", async () => {
    api.readNote.mockImplementation((_folder: unknown, id: string) =>
      Promise.resolve(opened(id, "Einkaufen", { text: "- [ ] a @2030-01-01 @daily" })),
    );
    await render();
    await click(rowButton("Einkaufen"));
    await click(button(t("notes.preview")));
    await act(async () => {
      await import("./markdownPreview");
    });
    await settle();
    editor.next = "2030-01-02";
    const box = container.querySelector<HTMLInputElement>(".note-preview .md-task");
    if (!box) throw new Error("no box");
    await click(box);
    await type("- [ ] a @2030-01-02 @daily\n- [x] a @2030-01-01\nmehr");
    const undo = Array.from(container.querySelectorAll(".notice-float button")).find(
      (each) => each.textContent === t("notes.undo"),
    );
    if (!(undo instanceof HTMLButtonElement)) throw new Error("no undo");
    await click(undo);
    expect(editor.edits).toEqual([]);
    expect(container.textContent).toContain(t("error.changed"));
  });

  it("writes nothing over a note changed meanwhile: it says so and loads again", async () => {
    api.openTasks.mockResolvedValue(tasks());
    api.setTaskDone.mockRejectedValue("changed");
    await render("hangar");
    await click(navItem(t("tasks.title")));
    expect(api.openTasks).toHaveBeenCalledTimes(1);
    await click(taskBox());
    expect(container.querySelector(".notice-float")?.textContent).toContain(
      t("tasks.changed", { title: "Einkaufen" }),
    );
    expect(api.openTasks).toHaveBeenCalledTimes(2);
    expect(api.writeNote).not.toHaveBeenCalled();
  });

  it("leaves a note on the desktop and read only notes to be ticked elsewhere", async () => {
    api.openTasks.mockResolvedValue(tasks({ onDesktop: true }));
    await render("hangar");
    await click(navItem(t("tasks.title")));
    expect(taskBox().disabled).toBe(true);
    expect(container.textContent).toContain(t("tasks.onDesktop"));
    await click(taskBox());
    expect(api.setTaskDone).not.toHaveBeenCalled();
  });

  it("opens a task's note with the cursor on its line", async () => {
    api.openTasks.mockResolvedValue(tasks());
    await render("hangar");
    await click(navItem(t("tasks.title")));
    const text = container.querySelector<HTMLButtonElement>(".task-text");
    if (!text) throw new Error("task text missing");
    await click(text);
    await frames();
    expect(api.readNote).toHaveBeenLastCalledWith(GENERAL, A);
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Einkaufen");
    expect(editor.revealed).toBe(2);
  });

  it("says when there are no open tasks, and goes back with Escape", async () => {
    await render("hangar");
    await click(navItem(t("tasks.title")));
    expect(container.textContent).toContain(t("tasks.empty"));
    await pressWindow("Escape");
    expect(currentPlaces()).toEqual([]);
  });

  it("follows a link to the note it names and marks and completes titles", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    const links = editor.options?.links;
    if (!links) throw new Error("the editor has no links");
    expect(links.exists("projekt")).toBe(true);
    expect(links.exists("Gibt es nicht")).toBe(false);
    expect(links.suggest?.("Pro")).toEqual(["Projekt"]);
    expect(links.hint("Projekt", true)).toContain(t("links.open", { title: "Projekt" }));
    await act(async () => {
      links.follow("projekt");
      await Promise.resolve();
    });
    await settle();
    expect(api.readNote).toHaveBeenLastCalledWith(GENERAL, B);
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Projekt");
  });

  it("offers to create the note a link names when there is none", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    await act(async () => {
      editor.options?.links?.follow("Neue Idee");
      await Promise.resolve();
    });
    await settle();
    expect(container.querySelector(".notice-float")?.textContent).toContain(
      t("links.notFound", { title: "Neue Idee" }),
    );
    expect(api.createLinkedNote).not.toHaveBeenCalled();
    await click(button(t("links.create")));
    expect(api.createLinkedNote).toHaveBeenCalledWith(GENERAL, "Neue Idee");
    expect(api.readNote).toHaveBeenLastCalledWith(GENERAL, B);
  });

  it("never drops unsaved text when links are clicked while saving fails", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    api.writeNote.mockRejectedValue("disk-full");
    await type("Einkaufen\nungespeichert");
    const reads = api.readNote.mock.calls.length;
    for (let i = 0; i < 2; i++) {
      await act(async () => {
        editor.options?.links?.follow("Projekt");
        await Promise.resolve();
      });
      await settle();
    }
    // Still the same note, its text kept, the target never read; the warning says why.
    expect(api.readNote.mock.calls.length).toBe(reads);
    expect(container.querySelector(".note-pane")?.getAttribute("aria-label")).toBe("Einkaufen");
    expect(editor.text).not.toBe("");
    expect(container.querySelector(".notice-float")?.textContent).toContain(
      t("notes.leaveUnsaved"),
    );
    const last = api.writeNote.mock.calls.at(-1);
    expect(last?.[2]).toBe("Einkaufen\nungespeichert");
  });

  it("follows a link a sticky note sent, from that note's scope", async () => {
    api.takeHubRequests.mockResolvedValue([{ kind: "link", folder: null, title: "Projekt" }]);
    await render("hangar");
    expect(api.readNote).toHaveBeenCalledWith(GENERAL, B);
  });

  it("says why links kept the old title when the new one has brackets", async () => {
    api.renameNote.mockResolvedValue({ relinked: 0, skipped: 2 });
    await render();
    await click(rowButton("Einkaufen"));
    await press(document.body, "F2");
    const field = container.querySelector<HTMLInputElement>(".note-rename");
    if (!field) throw new Error("rename field missing");
    field.value = "Plan [x]";
    await press(field, "Enter");
    expect(api.renameNote).toHaveBeenCalledWith(GENERAL, A, "Plan [x]", true);
    const shown = container.querySelector(".notice-float")?.textContent ?? "";
    expect(shown).toContain(t("links.relinkUnlinkable", { count: 2 }));
    expect(shown).not.toContain(t("links.relinkSkipped", { count: 2 }));
  });

  it("takes the open note anew after its links were rewritten, so the next save fits", async () => {
    api.renameNote.mockResolvedValue({ relinked: 1, skipped: 0 });
    await render();
    await click(rowButton("Einkaufen"));
    api.readNote.mockResolvedValue(
      opened(A, "Wocheneinkauf", { text: "Siehe [[Wocheneinkauf]]", version: "v-relinked" }),
    );
    await press(document.body, "F2");
    const field = container.querySelector<HTMLInputElement>(".note-rename");
    if (!field) throw new Error("rename field missing");
    field.value = "Wocheneinkauf";
    await press(field, "Enter");
    expect(editor.text).toBe("Siehe [[Wocheneinkauf]]");
    await type("Siehe [[Wocheneinkauf]] und mehr");
    await act(async () => {
      api.handlers.get("flush:hub")?.();
      await Promise.resolve();
    });
    await settle();
    expect(api.writeNote).toHaveBeenLastCalledWith(
      GENERAL,
      A,
      "Siehe [[Wocheneinkauf]] und mehr",
      "v-relinked",
    );
  });

  it("saves before a rename and says when links kept the old title", async () => {
    api.renameNote.mockResolvedValue({ relinked: 1, skipped: 2 });
    await render();
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    await press(document.body, "F2");
    const field = container.querySelector<HTMLInputElement>(".note-rename");
    if (!field) throw new Error("rename field missing");
    field.value = "Wocheneinkauf";
    await press(field, "Enter");
    expect(api.renameNote).toHaveBeenCalledWith(GENERAL, A, "Wocheneinkauf", true);
    // Saved first, so the rewrite of links works on what was typed.
    const saved = api.writeNote.mock.invocationCallOrder.at(-1) ?? Infinity;
    const renamed = api.renameNote.mock.invocationCallOrder.at(-1) ?? -Infinity;
    expect(saved).toBeLessThan(renamed);
    expect(container.querySelector(".notice-float")?.textContent).toContain(
      t("links.relinkSkipped", { count: 2 }),
    );
  });
});

describe("notes area: untick all and links to this note (ADR 0024)", () => {
  it("unticks every task from the note's menu, as one change with Undo beside it", async () => {
    api.readNote.mockImplementation((_folder: unknown, id: string) =>
      Promise.resolve(opened(id, "Einkaufen", { text: "Einkaufen\n- [x] Milch\n- [ ] Brot" })),
    );
    await render();
    await click(rowButton("Einkaufen"));
    await click(button(t("notes.more")));
    await click(menuItem(t("tasks.untickAll")));
    expect(editor.text).toBe("Einkaufen\n- [ ] Milch\n- [ ] Brot");
    const notice = container.querySelector(".notice-float");
    expect(notice?.textContent).toContain(t("tasks.unticked"));
    // Nothing is ticked any more, so the menu no longer offers it.
    await click(button(t("notes.more")));
    expect(
      Array.from(document.querySelectorAll(".popup-menu .menu-label")).map((e) => e.textContent),
    ).not.toContain(t("tasks.untickAll"));
    await press(document.body, "Escape");
    await click(button(t("notes.undo")));
    expect(editor.edits).toEqual(["undo"]);
  });

  it("copies a code block from the preview and says so on its button", async () => {
    api.readNote.mockImplementation((_folder: unknown, id: string) =>
      Promise.resolve(opened(id, "Einkaufen", { text: "Einkaufen\n\n```sh\npnpm build\n```" })),
    );
    await render();
    await click(rowButton("Einkaufen"));
    await click(button(t("notes.preview")));
    await act(async () => {
      await import("./markdownPreview");
    });
    await settle();
    const copy = container.querySelector<HTMLButtonElement>(".note-preview .md-code-copy");
    if (!copy) throw new Error("no copy button");
    expect(copy.getAttribute("aria-label")).toBe(t("code.copy"));
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      await click(copy);
      expect(api.copyText).toHaveBeenLastCalledWith("pnpm build");
      expect(copy.getAttribute("aria-label")).toBe(t("code.copied"));
      expect(copy.textContent).toBe(t("code.copied"));
      // A second click within the moment starts it again: "Copied" stays 1.5 s from there.
      act(() => {
        vi.advanceTimersByTime(1000);
      });
      await click(copy);
      act(() => {
        vi.advanceTimersByTime(1000);
      });
      expect(copy.getAttribute("aria-label")).toBe(t("code.copied"));
      act(() => {
        vi.advanceTimersByTime(600);
      });
      expect(copy.getAttribute("aria-label")).toBe(t("code.copy"));
      expect(copy.textContent).toBe("");
    } finally {
      vi.useRealTimers();
    }
  });

  it("offers no untick without a ticked task", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await click(button(t("notes.more")));
    const labels = Array.from(document.querySelectorAll(".popup-menu .menu-label")).map(
      (element) => element.textContent,
    );
    expect(labels).toContain(t("versions.open"));
    expect(labels).not.toContain(t("tasks.untickAll"));
  });

  /** Waits until the open note stayed long enough for the notes linking to it to be asked. */
  async function backlinksAsked() {
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, BACKLINKS_DELAY_MS + 20));
    });
    await settle();
  }

  it("lists the notes linking here under the text, and a click opens one", async () => {
    api.noteBacklinks.mockImplementation((_folder: unknown, id: string) =>
      Promise.resolve(
        id === A
          ? [{ folderKey: "general", path: null, id: B, title: "Projekt", updatedAt: 2 }]
          : [],
      ),
    );
    await render();
    await click(rowButton("Einkaufen"));
    await backlinksAsked();
    expect(api.noteBacklinks).toHaveBeenCalledWith(GENERAL, A);
    const region = container.querySelector<HTMLElement>(".note-backlinks");
    expect(region?.textContent).toContain(t("links.backlinks"));
    const link = container.querySelector<HTMLButtonElement>(".note-backlink");
    expect(link?.textContent).toBe("Projekt");
    expect(link?.title).toBe(t("links.open", { title: "Projekt" }));
    if (!link) throw new Error("no link");
    await click(link);
    expect(api.readNote).toHaveBeenLastCalledWith(GENERAL, B);
    // "Projekt" has no notes linking to it: nothing is shown, not even the heading.
    expect(container.querySelector(".note-backlinks")).toBeNull();
  });

  it("names the project of a note linking here from elsewhere, quietly after its title", async () => {
    api.noteBacklinks.mockImplementation((_folder: unknown, id: string) =>
      Promise.resolve(
        id === A
          ? [
              { folderKey: "general", path: null, id: B, title: "Plan", updatedAt: 2 },
              { folderKey: "s", path: SHOP, id: C, title: "Plan", updatedAt: 3 },
            ]
          : [],
      ),
    );
    await render();
    await click(rowButton("Einkaufen"));
    await backlinksAsked();
    const links = Array.from(container.querySelectorAll<HTMLButtonElement>(".note-backlink"));
    expect(links.map((link) => link.textContent)).toEqual(["Plan", "Plan, shop"]);
    expect(links[0]?.querySelector(".note-backlink-place")).toBeNull();
    expect(links[1]?.querySelector(".note-backlink-place")?.textContent).toBe(", shop");
    expect(links[1]?.title).toBe(`${t("links.open", { title: "Plan" })}\n${SHOP}`);
  });

  it("asks for the notes linking here once, after quick moves from note to note", async () => {
    await render();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      for (const title of ["Einkaufen", "Projekt", "Einkaufen", "Projekt"]) {
        await click(rowButton(title));
        act(() => {
          vi.advanceTimersByTime(BACKLINKS_DELAY_MS / 4);
        });
      }
      expect(api.noteBacklinks).not.toHaveBeenCalled();
      act(() => {
        vi.advanceTimersByTime(BACKLINKS_DELAY_MS);
      });
      await settle();
      expect(api.noteBacklinks).toHaveBeenCalledTimes(1);
      expect(api.noteBacklinks).toHaveBeenCalledWith(GENERAL, B);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("notes area: earlier versions (ADR 0019)", () => {
  async function openVersions() {
    await click(rowButton("Einkaufen"));
    await click(button(t("notes.more")));
    await click(menuItem(t("versions.open")));
    await frames();
  }

  it("opens a note's earlier versions from its menu, the note saved first", async () => {
    await render("hangar");
    await openVersions();
    expect(container.querySelector(".pane-head h1")?.textContent).toBe(t("versions.title"));
    expect(api.listVersions).toHaveBeenCalledWith(GENERAL, A);
    expect(container.querySelector("ins.diff-back")?.textContent).toBe("Milch und Eier");
    // Escape goes back to the note.
    await pressWindow("Escape");
    expect(container.querySelector(".pane-head h1")).toBeNull();
  });

  it("restores a version against the page's version and opens the note with that text", async () => {
    await render("hangar");
    await openVersions();
    await click(button(t("versions.restore")));
    await frames();
    expect(api.restoreVersion).toHaveBeenCalledWith(GENERAL, A, "1764400000000-c", "v-page");
    expect(api.writeNote).not.toHaveBeenCalled();
    expect(editor.text).toBe("Einkaufen\nText\nMilch und Eier");
    expect(container.querySelector(".notice-float")?.textContent).toContain(
      t("versions.restored", { time: versionStamp(1_764_400_000_000, "de") }),
    );
    // The next save carries the version the restore brought back.
    await type("!");
    await flushHub();
    expect(api.writeNote).toHaveBeenLastCalledWith(GENERAL, A, expect.any(String), "v-restored");
  });

  it("brings no version back over a text that could not be saved", async () => {
    await render("hangar");
    await openVersions();
    api.writeNote.mockRejectedValue("changed");
    await type("Einkaufen\nmeine Fassung");
    await click(button(t("versions.restore")));
    await frames();
    expect(api.restoreVersion).not.toHaveBeenCalled();
    expect(editor.text).not.toContain("Milch und Eier");
    expect(alertText()).toContain(t("error.changed"));
    api.writeNote.mockResolvedValue("v-10");
    await flushHub();
    expect(api.writeNote).toHaveBeenCalledTimes(1);
    expect(api.writeNote).toHaveBeenCalledWith(
      GENERAL,
      A,
      "Einkaufen\nmeine Fassung",
      expect.not.stringContaining("restored"),
    );
  });

  it("says calmly when the note changed meanwhile and loads the page again", async () => {
    api.restoreVersion.mockRejectedValue("changed");
    await render("hangar");
    await openVersions();
    await click(button(t("versions.restore")));
    expect(container.querySelector(".notice-float")?.textContent).toContain(t("versions.changed"));
    expect(api.listVersions).toHaveBeenCalledTimes(2);
  });

  it("shows a sticky note's versions on its request", async () => {
    api.takeHubRequests.mockResolvedValue([{ kind: "versions", folder: null, id: A }]);
    await render("hangar");
    await frames();
    expect(api.listVersions).toHaveBeenCalledWith(GENERAL, A);
    expect(container.querySelector(".pane-head h1")?.textContent).toBe(t("versions.title"));
  });
});

describe("notes area: send to Hangar", () => {
  const sessions = [
    {
      id: 7,
      title: "Fix the login",
      program: "claude",
      folderName: "atlas-web",
      state: "waiting",
      active: true,
    },
    { id: 8, title: "", program: "codex", folderName: null, state: "working", active: false },
  ];

  function sendDialog(): HTMLDialogElement | null {
    return container.querySelector<HTMLDialogElement>("dialog.to-hangar-dialog");
  }

  function sessionRows(): HTMLButtonElement[] {
    return Array.from(container.querySelectorAll<HTMLButtonElement>(".to-hangar-session"));
  }

  async function openSendDialog() {
    await click(button(t("notes.more")));
    await click(menuItem(t("hangar.send")));
    await frames();
  }

  function waitingMark(): string | null {
    return container.querySelector(".note-hangar-waiting")?.textContent ?? null;
  }

  it("offers the item only while Hangar is installed, asked again when the menu opens", async () => {
    await render("hangar");
    await click(rowButton("Einkaufen"));
    await click(button(t("notes.more")));
    expect(() => menuItem(t("hangar.send"))).toThrow();
    await click(button(t("notes.more")));
    // Hangar was installed meanwhile: the next menu has the item.
    api.hangarInstalled.mockResolvedValue(true);
    await click(button(t("notes.more")));
    await settle();
    expect(menuItem(t("hangar.send"))).toBeDefined();
  });

  it("lists the sessions, saves first and sends the note to the one clicked", async () => {
    api.hangarInstalled.mockResolvedValue(true);
    api.hangarSessions.mockResolvedValue({ status: "ok", sessions });
    await render("hangar");
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nMilch");
    await openSendDialog();
    // What was typed is saved before the dialog opens: Hangar gets the saved note.
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, A, "Einkaufen\nMilch", `v-${A}`);
    expect(sendDialog()?.getAttribute("aria-labelledby")).toBeTruthy();
    const rows = sessionRows();
    expect(rows.map((each) => each.querySelector(".to-hangar-session-name")?.textContent)).toEqual([
      "Fix the login",
      "codex",
    ]);
    expect(rows[0]?.textContent).toContain(t("hangar.state.waiting"));
    expect(rows[0]?.textContent).toContain("atlas-web");
    expect(rows[1]?.textContent).toContain(t("hangar.state.working"));
    // The first session has the focus, so Enter sends at once.
    expect(document.activeElement).toBe(rows[0]);
    const second = rows[1];
    if (!second) throw new Error("second session missing");
    await click(second);
    expect(api.sendNoteToHangar).toHaveBeenCalledWith(GENERAL, A, 8);
    expect(sendDialog()).toBeNull();
    expect(waitingMark()).toBe(t("hangar.waiting"));
    expect(rowButton("Einkaufen").querySelector(".note-row-hangar")).not.toBeNull();
    // Hangar used the card: the event takes the mark away.
    await act(async () => {
      api.handlers.get("hangar-waiting-changed")?.();
      await Promise.resolve();
    });
    await settle();
    expect(waitingMark()).toBeNull();
    expect(rowButton("Einkaufen").querySelector(".note-row-hangar")).toBeNull();
  });

  it("shows a note waiting in Hangar from the start", async () => {
    api.hangarWaiting.mockResolvedValue([{ folderKey: "general", id: A }]);
    await render("hangar");
    expect(rowButton("Einkaufen").querySelector(".note-row-hangar")).not.toBeNull();
    expect(rowButton("Projekt").querySelector(".note-row-hangar")).toBeNull();
    await click(rowButton("Einkaufen"));
    expect(waitingMark()).toBe(t("hangar.waiting"));
  });

  it("says calmly how long the note is when Hangar takes less, and keeps the dialog", async () => {
    api.hangarInstalled.mockResolvedValue(true);
    api.hangarSessions.mockResolvedValue({ status: "ok", sessions });
    api.sendNoteToHangar.mockResolvedValue({ result: "too-long", chars: 8123, max: 8000 });
    await render("hangar");
    await click(rowButton("Einkaufen"));
    await openSendDialog();
    const first = sessionRows()[0];
    if (!first) throw new Error("session missing");
    await click(first);
    expect(sendDialog()).not.toBeNull();
    expect(container.querySelector(".to-hangar-problem")?.textContent).toBe(
      t("hangar.tooLong", { chars: 8123, max: 8000 }),
    );
    expect(waitingMark()).toBeNull();
  });

  it("says Hangar cannot be reached instead of a list, and Escape closes the dialog", async () => {
    api.hangarInstalled.mockResolvedValue(true);
    api.hangarSessions.mockResolvedValue({ status: "unreachable" });
    await render("hangar");
    await click(rowButton("Einkaufen"));
    await openSendDialog();
    expect(sessionRows()).toEqual([]);
    expect(container.querySelector(".to-hangar-line")?.textContent).toContain(
      t("hangar.unreachable"),
    );
    // Asking again finds Hangar running.
    api.hangarSessions.mockResolvedValue({ status: "ok", sessions });
    await click(button(t("notes.retry")));
    expect(sessionRows()).toHaveLength(2);
    const dialog = sendDialog();
    if (!dialog) throw new Error("dialog missing");
    await act(async () => {
      dialog.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      await Promise.resolve();
    });
    await settle();
    expect(sendDialog()).toBeNull();
    // The note is still open behind it.
    expect(container.querySelector(".note-body .cm-content")).not.toBeNull();
  });

  it("says there is no session to send to", async () => {
    api.hangarInstalled.mockResolvedValue(true);
    await render("hangar");
    await click(rowButton("Einkaufen"));
    await openSendDialog();
    expect(container.querySelector(".to-hangar-line")?.textContent).toBe(t("hangar.noSessions"));
  });
});

describe("notes area: shared project notes (ADR 0021)", () => {
  const SHARED_ID = "5e6f7a8b-0000-4000-8000-000000000001";
  const SHARED_DESK_ID = "5e6f7a8b-0000-4000-8000-000000000002";
  const V1 = "1".repeat(64);
  const V2 = "2".repeat(64);
  const CODE = "N7QK-3M2D-ZX8P-4RTW-9HJA-B6CE-5FGV-1YS0";
  const OPEN = { state: "unlocked", uncommitted: 2, ignored: false, unreadable: 0, resolved: [] };

  /** The project "shop" in the "Project" level. */
  async function showShop(variant: Variant = "hangar") {
    withProjects();
    await render(variant);
    await click(navItem("shop"));
  }

  function group(): HTMLElement | null {
    return container.querySelector(".shared-group");
  }

  function dialog(): HTMLDialogElement {
    const found = container.querySelector<HTMLDialogElement>(".shared-dialog");
    if (!found) throw new Error("dialog missing");
    return found;
  }

  /** The "Copy as Markdown" button of the warning that leaving would lose text. */
  function copyButton(): HTMLButtonElement {
    const warning = container.querySelector<HTMLElement>(".notes-stuck");
    const found = Array.from(warning?.querySelectorAll("button") ?? []).find(
      (element) => element.textContent === t("notes.copyMarkdown"),
    );
    if (!found) throw new Error("copy button missing");
    return found;
  }

  async function openRowMenu(title: string) {
    const item = rowButton(title).closest("li");
    if (!item) throw new Error("row missing");
    await act(async () => {
      item.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      await Promise.resolve();
    });
  }

  /** Types `text` into the notes area's search and waits for both searches. */
  async function searchFor(text: string) {
    const search = container.querySelector<HTMLInputElement>('input[type="search"]');
    if (!search) throw new Error("search missing");
    await act(async () => {
      Reflect.set(HTMLInputElement.prototype, "value", text, search);
      search.dispatchEvent(new Event("input", { bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 250));
    });
    await settle();
  }

  it("finds shared notes of opened projects in the search and opens one on its page", async () => {
    withProjects();
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedSearch.mockResolvedValue([
      {
        folderKey: "s",
        id: SHARED_ID,
        title: "Plan",
        project: "shop",
        excerpt: "the **plan** for Monday",
        updatedAt: 2,
        color: "rose",
      },
    ]);
    shared.sharedRead.mockResolvedValue({
      id: SHARED_ID,
      title: "Plan",
      text: "Hallo",
      version: V1,
      createdAt: 1,
      updatedAt: 2,
      oldKey: false,
    });
    vi.mocked(searchNotes).mockResolvedValueOnce([
      {
        folderKey: "general",
        path: null,
        id: A,
        title: "Einkaufen",
        excerpt: "plan",
        updatedAt: 1,
        color: "mint",
        onDesktop: false,
        categories: [],
        pinned: false,
      },
    ]);
    await render();
    await searchFor("plan");
    expect(shared.sharedSearch).toHaveBeenCalledWith("plan");
    const hits = group();
    expect(hits?.querySelector(".shared-group-title")?.textContent).toBe(t("sharedNotes.group"));
    expect(hits?.querySelector(".note-row-project")?.textContent).toBe("shop");
    expect(hits?.querySelector(".note-row-excerpt")?.textContent).toContain("the plan for Monday");
    // Under a private hit the group keeps its dividing line (styles.css drops it only for this
    // selector: nothing private and no message above the group).
    const leading = ":is(.note-list, .paper-grid):empty:first-child + .shared-group";
    expect(container.querySelector(leading)).toBeNull();
    // A color filter acts on them too.
    await click(navColor(t("color.mint")));
    expect(group()).toBeNull();
    await click(navColor(t("color.mint")));
    await click(navColor(t("color.rose")));
    expect(titles()).toEqual(["Plan"]);
    // No private hit left: the group starts the list, without a line above it.
    expect(container.querySelector(leading)).toBe(group());
    const hit = group()?.querySelector<HTMLButtonElement>(".note-row");
    if (!hit) throw new Error("hit missing");
    await click(hit);
    await settle();
    expect(shared.sharedRead).toHaveBeenCalledWith("s", SHARED_ID);
    expect(container.querySelector(".shared-page")).not.toBeNull();
  });

  it("narrows the search with filters and lists every note by filters alone (ADR 0025)", async () => {
    withProjects();
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedSearch.mockResolvedValue([
      {
        folderKey: "s",
        id: SHARED_ID,
        title: "Plan",
        project: "shop",
        excerpt: "plan",
        updatedAt: 2,
        color: "rose",
        onDesktop: false,
      },
      {
        folderKey: "s",
        id: SHARED_DESK_ID,
        title: "Plan am Desktop",
        project: "shop",
        excerpt: "plan",
        updatedAt: 1,
        color: "lemon",
        onDesktop: true,
      },
    ]);
    vi.mocked(searchNotes).mockResolvedValue([
      {
        folderKey: "general",
        path: null,
        id: A,
        title: "Einkaufen",
        excerpt: "plan",
        updatedAt: 1,
        color: "mint",
        onDesktop: false,
        categories: [],
        pinned: false,
      },
    ]);
    await render();
    // The filter's word is not searched for; the shared rose note does not pass "mint".
    await searchFor("plan color:minze");
    expect(searchNotes).toHaveBeenLastCalledWith("plan", false);
    expect(shared.sharedSearch).toHaveBeenLastCalledWith("plan");
    expect(titles()).toEqual(["Einkaufen"]);
    // A shared note is never private.
    await searchFor("plan in:privat");
    expect(titles()).toEqual(["Einkaufen"]);
    await searchFor("plan in:sh");
    expect(titles()).toEqual(["Plan", "Plan am Desktop"]);
    // A shared sticky note on the desktop passes "open:" as a private one does.
    await searchFor("plan open:");
    expect(titles()).toEqual(["Plan am Desktop"]);
    // Nothing passes: "matches", not "contains".
    await searchFor("plan open: color:minze");
    expect(titles()).toEqual([]);
    expect(container.textContent).toContain(
      t("notes.noFilterHits", { query: "plan open: color:minze" }),
    );
    // Filters alone list the private notes that pass them, without a text search.
    vi.mocked(searchNotes).mockClear();
    await searchFor("color:sky");
    expect(searchNotes).not.toHaveBeenCalled();
    expect(titles()).toEqual(["Ideen"]);
    await searchFor("in:SHOP");
    expect(titles()).toEqual(["Kunden"]);
    // An unknown color is plain text.
    await searchFor("color:beige");
    expect(searchNotes).toHaveBeenLastCalledWith("color:beige", false);
    expect(shared.sharedSearch).toHaveBeenLastCalledWith("color:beige");
    expect(titles()).toEqual(["Einkaufen", "Plan", "Plan am Desktop"]);
  });

  it("filters by category, pin, archive and open tasks, with a text and alone (ADR 0025)", async () => {
    withProjects();
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedSearch.mockResolvedValue([
      {
        folderKey: "s",
        id: SHARED_ID,
        title: "Plan",
        project: "shop",
        excerpt: "plan",
        updatedAt: 2,
        color: "rose",
        onDesktop: false,
      },
    ]);
    api.listCategories.mockResolvedValue([
      { id: "c-work", name: "Beruf", color: "sky" },
      { id: "c-home", name: "Zuhause", color: "mint" },
    ]);
    api.listNotes.mockImplementation((folder: { path: string | null }) =>
      Promise.resolve(
        folder.path === null
          ? [
              row(A, "Einkaufen", "mint", { pinned: true, categories: ["c-work"] }),
              row(IDEAS, "Ideen", "sky", { categories: ["c-home"] }),
            ]
          : folder.path === SHOP
            ? [row(B, "Kunden", "rose", { path: SHOP, folderKey: "s" })]
            : [],
      ),
    );
    api.listArchive.mockImplementation((folder: { path: string | null }) =>
      Promise.resolve(
        folder.path === null
          ? [row(ARCHIVED, "Alt", "lemon", { archived: true, categories: ["c-work"] })]
          : [],
      ),
    );
    api.notesWithOpenTasks.mockResolvedValue({
      notes: [
        { folderKey: "general", id: IDEAS },
        { folderKey: "general", id: ARCHIVED },
      ],
      cut: false,
    });
    const planHits: Awaited<ReturnType<typeof searchNotes>> = [
      {
        folderKey: "general",
        path: null,
        id: A,
        title: "Einkaufen",
        excerpt: "plan",
        updatedAt: 1,
        color: "mint",
        onDesktop: false,
        categories: ["c-work"],
        pinned: true,
      },
      {
        folderKey: "general",
        path: null,
        id: IDEAS,
        title: "Ideen",
        excerpt: "plan",
        updatedAt: 1,
        color: "sky",
        onDesktop: false,
        categories: ["c-home"],
        pinned: false,
      },
    ];
    // With `hasTasks` the backend keeps only the notes with an open task, before it cuts the hits.
    vi.mocked(searchNotes).mockImplementation((_query, hasTasks) =>
      Promise.resolve(planHits.filter((hit) => !hasTasks || hit.id === IDEAS)),
    );
    await render();
    // Alone, over every note of "All notes", the archive's included: the start of a category's
    // name in any case.
    await searchFor("category:beru");
    expect(titles()).toEqual(["Einkaufen", "Alt"]);
    expect(api.notesWithOpenTasks).not.toHaveBeenCalled();
    await searchFor("CATEGORY:Zuhause");
    expect(titles()).toEqual(["Ideen"]);
    await searchFor("is:pinned");
    expect(titles()).toEqual(["Einkaufen"]);
    await searchFor("is:archived");
    expect(titles()).toEqual(["Alt"]);
    // `has:tasks` asks the backend which notes have an open task, over the scopes searched.
    await searchFor("has:tasks");
    expect(api.notesWithOpenTasks).toHaveBeenCalledWith(
      expect.arrayContaining([{ path: null }, { path: SHOP }]),
    );
    expect(titles()).toEqual(["Alt", "Ideen"]);
    await searchFor("has:tasks is:archived");
    expect(titles()).toEqual(["Alt"]);
    // With a text, the hits are filtered; the shared note has none of these and never passes.
    await searchFor("plan category:beruf");
    expect(searchNotes).toHaveBeenLastCalledWith("plan", false);
    expect(titles()).toEqual(["Einkaufen"]);
    api.notesWithOpenTasks.mockClear();
    await searchFor("plan has:tasks");
    // The search itself keeps the notes with a task; no second look through the folders.
    expect(searchNotes).toHaveBeenLastCalledWith("plan", true);
    expect(api.notesWithOpenTasks).not.toHaveBeenCalled();
    expect(titles()).toEqual(["Ideen"]);
    await searchFor("plan is:pinned");
    expect(titles()).toEqual(["Einkaufen"]);
    await searchFor("plan is:archived");
    expect(titles()).toEqual([]);
    // Without a filter word an unknown value is text.
    await searchFor("plan is:done");
    expect(searchNotes).toHaveBeenLastCalledWith("plan is:done", false);
    await searchFor("plan category:nowhere");
    expect(searchNotes).toHaveBeenLastCalledWith("plan category:nowhere", false);
    // No such filter, no task look.
    api.notesWithOpenTasks.mockClear();
    await searchFor("plan is:pinned");
    expect(api.notesWithOpenTasks).not.toHaveBeenCalled();
  });

  it("suggests filter words under the field, with the person's categories (ADR 0025)", async () => {
    filterFixtures();
    await render();
    const field = () => {
      const input = container.querySelector<HTMLInputElement>('input[type="search"]');
      if (!input) throw new Error("search missing");
      return input;
    };
    const words = () =>
      [...container.querySelectorAll(".filter-suggestion-word")].map((el) => el.textContent);
    const key = async (name: string) => {
      await act(async () => {
        field().dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true }));
        await Promise.resolve();
      });
    };
    await searchFor("category:b");
    expect(words()).toEqual(["category:Beruf"]);
    expect(field().getAttribute("role")).toBe("combobox");
    expect(field().getAttribute("aria-expanded")).toBe("true");
    // Nothing chosen: Escape closes the list, and only then clears the text.
    await key("Escape");
    expect(words()).toEqual([]);
    expect(field().value).toBe("category:b");
    await searchFor("has");
    expect(words()).toEqual(["has:tasks"]);
    await key("ArrowDown");
    expect(field().getAttribute("aria-activedescendant")).not.toBeNull();
    await key("Enter");
    await settle();
    expect(field().value).toBe("has:tasks ");
    expect(words()).toEqual([]);
    // The help is reachable as the field's description, not only as a tooltip.
    const describedBy = field().getAttribute("aria-describedby") ?? "";
    expect(container.querySelector(`[id="${describedBy}"]`)?.textContent).toBe(
      t("search.filtersTip"),
    );
  });

  /** The fixtures the next three tests share: two categories, notes with and without tasks. */
  function filterFixtures() {
    withProjects();
    api.listCategories.mockResolvedValue([{ id: "c-work", name: "Beruf", color: "sky" }]);
    api.listNotes.mockImplementation((folder: { path: string | null }) =>
      Promise.resolve(
        folder.path === null
          ? [row(A, "Einkaufen", "mint", { categories: ["c-work"] }), row(IDEAS, "Ideen", "sky")]
          : [],
      ),
    );
    api.listArchive.mockResolvedValue([]);
  }

  it("says calmly that not every note was checked for open tasks, with and without hits (ADR 0025)", async () => {
    filterFixtures();
    await render();
    const hint = t("search.tasksCut");
    api.notesWithOpenTasks.mockResolvedValue({
      notes: [{ folderKey: "general", id: IDEAS }],
      cut: true,
    });
    await searchFor("has:tasks");
    expect(titles()).toEqual(["Ideen"]);
    expect(container.textContent).toContain(hint);
    // Also when nothing is left.
    api.notesWithOpenTasks.mockResolvedValue({ notes: [], cut: true });
    await searchFor("has:tasks color:lilac");
    expect(titles()).toEqual([]);
    expect(container.textContent).toContain(hint);
    // A complete look, or no look at all, says nothing.
    api.notesWithOpenTasks.mockResolvedValue({ notes: [], cut: false });
    await searchFor("has:tasks");
    expect(container.textContent).not.toContain(hint);
    api.notesWithOpenTasks.mockResolvedValue({ notes: [], cut: true });
    await searchFor("is:pinned");
    expect(container.textContent).not.toContain(hint);
  });

  it("shows no stale rows when a deleted category turns its filter into text (ADR 0025)", async () => {
    filterFixtures();
    await render();
    await searchFor("category:beruf");
    expect(titles()).toEqual(["Einkaufen"]);
    // The category goes (another window, or a rename): the same query now means something else.
    api.listCategories.mockResolvedValue([]);
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
      await Promise.resolve();
    });
    await settle();
    // Until the new answer is in, no list of every note, archive and all, shows, and no
    // "nothing found" either.
    expect(titles()).toEqual([]);
    expect(container.querySelector(".notes-empty")).toBeNull();
  });

  it("drops a late has:tasks answer of a search that was left (ADR 0025)", async () => {
    filterFixtures();
    await render();
    let late: (value: {
      notes: { folderKey: string; id: string }[];
      cut: boolean;
    }) => void = () => {
      throw new Error("not asked");
    };
    api.notesWithOpenTasks.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          late = resolve;
        }),
    );
    await searchFor("has:tasks");
    expect(titles()).toEqual([]);
    await searchFor("category:beruf");
    expect(titles()).toEqual(["Einkaufen"]);
    await act(async () => {
      late({ notes: [{ folderKey: "general", id: IDEAS }], cut: true });
      await Promise.resolve();
    });
    await settle();
    expect(titles()).toEqual(["Einkaufen"]);
    expect(container.textContent).not.toContain(t("search.tasksCut"));
  });

  it("lists the open project's shared notes too for filters alone (ADR 0025)", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedList.mockResolvedValue([
      {
        id: SHARED_ID,
        title: "Geteilter Plan",
        createdAt: 1,
        updatedAt: 2,
        oldKey: false,
        color: "rose",
      },
    ]);
    await showShop();
    vi.mocked(searchNotes).mockClear();
    shared.sharedSearch.mockClear();
    await searchFor("in:shop");
    expect(searchNotes).not.toHaveBeenCalled();
    expect(shared.sharedSearch).not.toHaveBeenCalled();
    expect(titles()).toEqual(["Kunden", "Geteilter Plan"]);
    expect(group()?.querySelector(".note-row-project")?.textContent).toBe("shop");
    // Its filters hold for them as for private notes.
    await searchFor("in:shop color:sky");
    expect(group()).toBeNull();
  });

  it("gives a shared note a color from its row and filters the group by it", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedList.mockResolvedValue([
      { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, oldKey: false, color: "lemon" },
    ]);
    shared.sharedSetColor.mockResolvedValue("lilac");
    await showShop();
    await openRowMenu("Plan");
    const lilac = document.querySelector<HTMLButtonElement>(
      `.menu-swatch[aria-label="${t("color.lilac")}"]`,
    );
    if (!lilac) throw new Error("swatch missing");
    await click(lilac);
    expect(shared.sharedSetColor).toHaveBeenCalledWith("s", SHARED_ID, "lilac");
    await click(navColor(t("color.rose")));
    expect(group()?.querySelector(".note-row-title")).toBeNull();
    await click(navColor(t("color.rose")));
    await click(navColor(t("color.lilac")));
    expect(group()?.querySelector(".note-row-title")?.textContent).toBe("Plan");
  });

  it("opens a shared note's colors with the row keys of shortcuts.ts only", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedList.mockResolvedValue([
      { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, oldKey: false, color: "lemon" },
    ]);
    await showShop();
    const swatch = () => document.querySelector(`.menu-swatch[aria-label="${t("color.lilac")}"]`);
    const keyOnRow = async (init: KeyboardEventInit) => {
      await act(async () => {
        rowButton("Plan").dispatchEvent(
          new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }),
        );
        await Promise.resolve();
      });
    };
    await keyOnRow({ key: "F10", ctrlKey: true, shiftKey: true });
    expect(swatch()).toBeNull();
    await keyOnRow({ key: "F10", shiftKey: true });
    expect(swatch()).not.toBeNull();
  });

  it("shows nothing for a folder that is not a Git repository", async () => {
    await showShop();
    expect(shared.sharedStatus).toHaveBeenCalledWith("s", t("sharedNotes.otherVersion"), "Notiz");
    expect(group()).toBeNull();
  });

  it("offers to share the notes of a repository and turns them on after the code is saved", async () => {
    shared.sharedStatus.mockResolvedValue({ state: "off" });
    await showShop();
    expect(group()?.textContent).toContain(t("sharedNotes.offLine"));
    await click(button(t("sharedNotes.shareThroughGit")));
    // Step 1: what turning on does; no code exists yet.
    expect(dialog().textContent).toContain(t("sharedNotes.setupBody"));
    expect(shared.sharedPrepare).not.toHaveBeenCalled();
    shared.sharedPrepare.mockResolvedValue(CODE);
    await click(button(t("sharedNotes.continue")));
    // Step 2: the code once, in its 8 groups; "Turn on" waits for the tick.
    const groups = Array.from(dialog().querySelectorAll(".shared-code-group")).map(
      (each) => each.textContent,
    );
    expect(groups).toEqual(CODE.split("-"));
    const turnOn = button(t("sharedNotes.turnOn"));
    expect(turnOn.disabled).toBe(true);
    shared.sharedCopyCode.mockResolvedValue(null);
    await click(button(t("sharedNotes.copyCode")));
    expect(shared.sharedCopyCode).toHaveBeenCalledWith("s");
    expect(dialog().textContent).toContain(t("sharedNotes.codeCopied"));
    const tick = dialog().querySelector<HTMLInputElement>(".shared-confirm input");
    if (!tick) throw new Error("tick missing");
    await click(tick);
    expect(turnOn.disabled).toBe(false);
    shared.sharedEnable.mockResolvedValue(OPEN);
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedList.mockResolvedValue([
      { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" },
    ]);
    await click(turnOn);
    expect(shared.sharedEnable).toHaveBeenCalledWith("s", t("sharedNotes.otherVersion"), "Notiz");
    expect(container.querySelector(".shared-dialog")).toBeNull();
    expect(shared.sharedCancel).not.toHaveBeenCalled();
    expect(group()?.querySelector(".note-row-title")?.textContent).toBe("Plan");
    expect(group()?.querySelector(".shared-hints")?.textContent).toBe(
      t("sharedNotes.uncommitted.other", { count: 2 }),
    );
  });

  it("drops the waiting setup when the dialog closes before turning on", async () => {
    shared.sharedStatus.mockResolvedValue({ state: "off" });
    shared.sharedPrepare.mockResolvedValue(CODE);
    await showShop();
    await click(button(t("sharedNotes.shareThroughGit")));
    await click(button(t("sharedNotes.continue")));
    await click(button(t("sharedNotes.cancel")));
    expect(shared.sharedCancel).toHaveBeenCalledWith("s");
    expect(shared.sharedEnable).not.toHaveBeenCalled();
    expect(container.querySelector(".shared-dialog")).toBeNull();
  });

  function inDialog(label: string): HTMLButtonElement {
    const found = Array.from(dialog().querySelectorAll("button")).find(
      (one) => one.textContent === label,
    );
    if (!found) throw new Error(`button ${label} missing in the dialog`);
    return found;
  }

  it("confirms nothing once another project shows, even with the same shared notes", async () => {
    withProjects();
    api.listNoteFolders.mockResolvedValue([
      { folderKey: "general", path: null, name: null, noteCount: 2, updatedAt: 3 },
      { folderKey: "s", path: SHOP, name: "shop", noteCount: 1, updatedAt: 2 },
      { folderKey: "o", path: "C:\\Projekte\\other", name: "other", noteCount: 1, updatedAt: 1 },
    ]);
    shared.sharedStatus.mockResolvedValue({ state: "changed", vault: "0a".repeat(16) });
    await render("hangar");
    await click(navItem("shop"));
    await click(button(t("sharedNotes.useThese")));
    const yes = inDialog(t("sharedNotes.useThese"));
    await click(navItem("other"));
    expect(shared.sharedStatus).toHaveBeenLastCalledWith("o", expect.anything(), expect.anything());
    await click(yes);
    expect(shared.sharedAccept).not.toHaveBeenCalled();
    expect(container.querySelector("dialog.shared-dialog")).toBeNull();
  });

  it("asks before it goes on with other shared notes than before, and opens them on a yes", async () => {
    const vault = "0a".repeat(16);
    shared.sharedStatus.mockResolvedValue({ state: "changed", vault });
    await showShop();
    expect(group()?.textContent).toContain(t("sharedNotes.changed"));
    expect(shared.sharedList).not.toHaveBeenCalled();
    shared.sharedAccept.mockImplementation(() => {
      shared.sharedStatus.mockResolvedValue({ state: "locked", reason: "needsCode" });
      return Promise.resolve({ state: "locked", reason: "needsCode" });
    });
    // The first click only asks: who can read along, before anything is confirmed.
    await click(button(t("sharedNotes.useThese")));
    expect(shared.sharedAccept).not.toHaveBeenCalled();
    expect(dialog().textContent).toContain(t("sharedNotes.acceptBody"));
    await click(inDialog(t("sharedNotes.cancel")));
    expect(shared.sharedAccept).not.toHaveBeenCalled();
    expect(container.querySelector("dialog.shared-dialog")).toBeNull();
    // Other notes put there while the question stands: the yes was not for them.
    await click(button(t("sharedNotes.useThese")));
    shared.sharedStatus.mockResolvedValue({ state: "changed", vault: "0b".repeat(16) });
    await act(async () => {
      shared.changed.handler?.("s");
      await Promise.resolve();
    });
    await settle();
    expect(shared.sharedStatus).toHaveBeenCalledTimes(2);
    await click(inDialog(t("sharedNotes.useThese")));
    // The yes covers the notes that were shown, and no others.
    expect(shared.sharedAccept).toHaveBeenCalledWith(
      "s",
      vault,
      t("sharedNotes.otherVersion"),
      "Notiz",
    );
    expect(group()?.textContent).toContain(t("sharedNotes.lockedLine"));
  });

  it("answers a code that does not open calmly below the field, never as an error", async () => {
    shared.sharedStatus.mockResolvedValue({ state: "locked", reason: "needsCode" });
    await showShop();
    expect(group()?.textContent).toContain(t("sharedNotes.lockedLine"));
    await click(button(t("sharedNotes.unlock")));
    const field = dialog().querySelector<HTMLInputElement>(".shared-code-input");
    if (!field) throw new Error("field missing");
    await act(async () => {
      Reflect.set(HTMLInputElement.prototype, "value", "N7QK-0000", field);
      field.dispatchEvent(new Event("input", { bubbles: true }));
      await Promise.resolve();
    });
    shared.sharedUnlock.mockResolvedValue({ outcome: "typo" });
    await click(button(t("sharedNotes.unlockButton")));
    expect(shared.sharedUnlock).toHaveBeenCalledWith(
      "s",
      "N7QK-0000",
      t("sharedNotes.otherVersion"),
      "Notiz",
    );
    expect(dialog().querySelector("[role='status']")?.textContent).toBe(t("sharedNotes.typo"));
    expect(dialog().querySelector("[role='alert']")?.textContent).toBe("");
  });

  it("says why a team's notes do not open here, and offers nothing else", async () => {
    shared.sharedStatus.mockResolvedValue({ state: "team", reason: "hangarNotRunning" });
    await showShop();
    expect(group()?.textContent).toContain(t("sharedNotes.teamStartHangar"));
    expect(group()?.querySelectorAll("button")).toHaveLength(0);
  });

  it("opens a shared note on its own page and saves against the version it read", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedList.mockResolvedValue([
      { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" },
    ]);
    shared.sharedRead.mockResolvedValue({
      id: SHARED_ID,
      title: "Plan",
      text: "Hallo",
      version: V1,
      createdAt: 1,
      updatedAt: 2,
    });
    shared.sharedSave.mockResolvedValue({ outcome: "saved", version: V2 });
    await showShop();
    await click(rowButton("Plan"));
    expect(shared.sharedRead).toHaveBeenCalledWith("s", SHARED_ID);
    expect(container.querySelector(".shared-page .note-title")?.textContent).toBe("Plan");
    await type("Hallo Welt");
    // Back to the notes: what was typed is saved on the way, against the version it read.
    await click(button(t("notes.backToNotes")));
    expect(shared.sharedSave).toHaveBeenCalledWith(
      "s",
      SHARED_ID,
      "Hallo Welt",
      V1,
      t("sharedNotes.otherVersion"),
    );
    expect(container.querySelector(".shared-page")).toBeNull();
  });

  it("shows a shared note alone, and Escape goes step by step (ADR 0063)", async () => {
    const actual = await vi.importActual<typeof import("./editor")>("./editor");
    editor.real = actual.createNoteEditor;
    try {
      shared.sharedStatus.mockResolvedValue(OPEN);
      shared.sharedList.mockResolvedValue([
        { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" },
      ]);
      shared.sharedRead.mockResolvedValue({
        id: SHARED_ID,
        title: "Plan",
        text: "Hallo",
        version: V1,
        createdAt: 1,
        updatedAt: 2,
      });
      await showShop();
      await pressWindow("F11");
      const focused = () =>
        container.querySelector(".notes-shell")?.hasAttribute("data-focus") === true;
      expect(focused()).toBe(false);
      await click(rowButton("Plan"));
      const content = container.querySelector<HTMLElement>(".shared-page .cm-content");
      if (content === null) throw new Error("no editor");

      await pressWindow("F11");
      expect(focused()).toBe(true);
      await press(content, "f", { code: "KeyF", ctrlKey: true });
      const field = container.querySelector<HTMLInputElement>(".cm-find input");
      if (field === null) throw new Error("no search");
      await press(field, "Escape");
      expect(container.querySelector(".cm-find")).toBeNull();
      expect(focused()).toBe(true);
      await press(content, "Escape");
      expect(focused()).toBe(false);
      expect(container.querySelector(".shared-page .cm-content")).toBe(content);

      // The level's key saves and leaves the note, and the mode goes with it.
      await pressWindow("F11");
      expect(focused()).toBe(true);
      await pressWindow("1", { code: "Digit1", ctrlKey: true });
      await settle();
      expect(container.querySelector(".shared-page")).toBeNull();
      expect(focused()).toBe(false);
    } finally {
      editor.real = null;
    }
  });

  it("shows a shared note's earlier versions after saving and brings one back (ADR 0023)", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedList.mockResolvedValue([
      { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" },
    ]);
    const note = {
      id: SHARED_ID,
      title: "Plan",
      text: "Hallo",
      version: V1,
      createdAt: 1,
      updatedAt: 2,
      oldKey: false,
    };
    shared.sharedRead.mockResolvedValue(note);
    shared.sharedSave.mockResolvedValue({ outcome: "saved", version: V2 });
    shared.sharedVersions.mockResolvedValue({
      title: "Plan",
      text: "Hallo Welt",
      version: V2,
      onDesktop: false,
      enabled: true,
      versions: [
        {
          id: "1764400000000-c",
          at: 1_764_400_000_000,
          kind: "cut",
          bytes: 300,
          preview: "Alter Plan",
          same: false,
        },
      ],
    });
    shared.sharedReadVersion.mockResolvedValue({ text: "Alter Plan\nmit Eiern", oldKey: false });
    shared.sharedRestoreVersion.mockResolvedValue({
      ...note,
      text: "Alter Plan\nmit Eiern",
      version: "3".repeat(64),
    });
    await showShop();
    await click(rowButton("Plan"));
    await type("Hallo Welt");
    const more = container.querySelector<HTMLButtonElement>(
      `.shared-page .pane-head button[aria-haspopup="menu"][aria-label="${t("notes.more")}"]`,
    );
    if (!more) throw new Error("menu button missing");
    await click(more);
    await click(menuItem(t("versions.open")));
    // Saved first, then the page of its versions.
    expect(shared.sharedSave).toHaveBeenCalledWith(
      "s",
      SHARED_ID,
      "Hallo Welt",
      V1,
      t("sharedNotes.otherVersion"),
    );
    expect(container.querySelector(".shared-page")).toBeNull();
    expect(shared.sharedVersions).toHaveBeenCalledWith("s", SHARED_ID);
    expect(shared.sharedReadVersion).toHaveBeenCalledWith("s", SHARED_ID, "1764400000000-c");
    expect(container.querySelector(".versions-preview")?.textContent).toContain("mit Eiern");
    await click(button(t("versions.restore")));
    expect(shared.sharedRestoreVersion).toHaveBeenCalledWith("s", SHARED_ID, "1764400000000-c", V2);
    // Back on the note's page with the text brought back, which is not read again.
    expect(container.querySelector(".shared-page")).not.toBeNull();
    expect(editor.options?.text).toBe("Alter Plan\nmit Eiern");
    expect(container.querySelector(".notice-float")?.textContent).toContain(
      t("versions.restored", { time: versionStamp(1_764_400_000_000, "de") }),
    );
  });

  it("goes back from a shared note's versions to its page and says why one cannot come back", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedList.mockResolvedValue([
      { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" },
    ]);
    shared.sharedRead.mockResolvedValue({
      id: SHARED_ID,
      title: "Plan",
      text: "Hallo",
      version: V1,
      createdAt: 1,
      updatedAt: 2,
      oldKey: false,
    });
    shared.sharedVersions.mockResolvedValue({
      title: "Plan",
      text: "Hallo",
      version: V1,
      onDesktop: false,
      enabled: true,
      versions: [{ id: "5-e", at: 5, kind: "edit", bytes: 300, preview: null, same: false }],
    });
    shared.sharedReadVersion.mockResolvedValue({ text: "Alt", oldKey: false });
    shared.sharedRestoreVersion.mockRejectedValue("renewing");
    await showShop();
    await click(rowButton("Plan"));
    const more = container.querySelector<HTMLButtonElement>(
      `.shared-page .pane-head button[aria-haspopup="menu"][aria-label="${t("notes.more")}"]`,
    );
    if (!more) throw new Error("menu button missing");
    await click(more);
    await click(menuItem(t("versions.open")));
    await click(button(t("versions.restore")));
    expect(alertText()).toContain(t("sharedNotes.renewing"));
    expect(container.querySelector(".versions-preview")).not.toBeNull();
    const reads = shared.sharedRead.mock.calls.length;
    await click(button(t("notes.back")));
    expect(container.querySelector(".shared-page")).not.toBeNull();
    expect(shared.sharedRead.mock.calls.length).toBe(reads + 1);
  });

  it("keeps the page of a solo note that cannot be saved, until a second try within 10 s", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedList.mockResolvedValue([
      { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" },
    ]);
    shared.sharedRead.mockResolvedValue({
      id: SHARED_ID,
      title: "Plan",
      text: "Hallo",
      version: V1,
      createdAt: 1,
      updatedAt: 2,
    });
    shared.sharedSave.mockRejectedValue("io");
    const now = vi.spyOn(Date, "now").mockReturnValue(5_000_000);
    await showShop();
    await click(rowButton("Plan"));
    await type("Hallo Welt");
    await click(button(t("notes.backToNotes")));
    expect(container.querySelector(".shared-page")).not.toBeNull();
    expect(container.querySelector(".notes-stuck")?.textContent).toContain(t("notes.leaveUnsaved"));
    await click(copyButton());
    expect(api.copyText).toHaveBeenCalledWith("Hallo Welt");
    // The session lives on: what is typed now is saved as before.
    const saves = shared.sharedSave.mock.calls.length;
    await type("Hallo Welt und mehr");
    await flushHub();
    expect(shared.sharedSave.mock.calls.length).toBeGreaterThan(saves);
    expect(shared.sharedSave).toHaveBeenLastCalledWith(
      "s",
      SHARED_ID,
      "Hallo Welt und mehr",
      V1,
      t("sharedNotes.otherVersion"),
    );
    // A request from Hangar never leaves it, and does not count as a try either.
    api.takeHubRequests.mockResolvedValue([{ kind: "quick" }]);
    await act(async () => {
      api.handlers.get("hub-requests")?.();
      await Promise.resolve();
    });
    await settle();
    expect(container.querySelector(".shared-page")).not.toBeNull();
    // The second click of a double click came before the warning could be seen.
    now.mockReturnValue(5_000_300);
    await click(button(t("notes.backToNotes")));
    expect(container.querySelector(".shared-page")).not.toBeNull();
    // The person's second try within 10 s leaves.
    now.mockReturnValue(5_009_999);
    await click(button(t("notes.backToNotes")));
    expect(container.querySelector(".shared-page")).toBeNull();
    expect(container.querySelector(".notes-stuck")).toBeNull();
    now.mockRestore();
  });

  it("leaves the page of a shared note at once when the save works again", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedList.mockResolvedValue([
      { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" },
    ]);
    shared.sharedRead.mockResolvedValue({
      id: SHARED_ID,
      title: "Plan",
      text: "Hallo",
      version: V1,
      createdAt: 1,
      updatedAt: 2,
    });
    shared.sharedSave.mockRejectedValue("io");
    const now = vi.spyOn(Date, "now").mockReturnValue(6_000_000);
    await showShop();
    await click(rowButton("Plan"));
    await type("Hallo Welt");
    // Another project from the sidebar is a way out too: it stays, and so does the project.
    await click(navItem("shop"));
    expect(container.querySelector(".shared-page")).not.toBeNull();
    expect(shared.sharedSave).toHaveBeenCalled();
    expect(container.querySelector(".shared-page")).not.toBeNull();
    // After 10 s a try counts as a first one again; once a save works, leaving works.
    now.mockReturnValue(6_010_000);
    shared.sharedSave.mockResolvedValue({ outcome: "saved", version: V2 });
    await click(button(t("notes.backToNotes")));
    expect(container.querySelector(".shared-page")).toBeNull();
    expect(container.querySelector(".notes-stuck")).toBeNull();
    now.mockRestore();
  });

  describe("a team's shared notes (Hangar's ADR 0036)", () => {
    const TEAM_OPEN = { ...OPEN, state: "teamUnlocked", save: "ok" };
    const OTHER_ID = "5e6f7a8b-0000-4000-8000-000000000002";

    function teamNote(oldKey: boolean) {
      return {
        id: SHARED_ID,
        title: "Plan",
        text: "Hallo",
        version: V1,
        createdAt: 1,
        updatedAt: 2,
        oldKey,
      };
    }

    async function teamChanged() {
      await act(async () => {
        shared.team.handler?.();
        await Promise.resolve();
      });
      await settle();
    }

    it("lists them as a solo vault's, marks an old key and says that saving waits", async () => {
      shared.sharedStatus.mockResolvedValue({ ...TEAM_OPEN, save: "renewing" });
      shared.sharedList.mockResolvedValue([
        { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, oldKey: true, color: "lemon" },
        { id: OTHER_ID, title: "Ideen", createdAt: 1, updatedAt: 2, oldKey: false, color: "lemon" },
      ]);
      await showShop();
      expect(rowButton("Plan").textContent).toContain(t("sharedNotes.oldKeyLabel"));
      expect(rowButton("Ideen").textContent).not.toContain(t("sharedNotes.oldKeyLabel"));
      expect(group()?.querySelector(".shared-hints")?.textContent).toContain(
        t("sharedNotes.renewing"),
      );
      expect(button(t("sharedNotes.new"))).not.toBeNull();
    });

    it("asks again on Hangar's word and on the focus, until the notes open", async () => {
      shared.sharedStatus.mockResolvedValue({ state: "team", reason: "hangarNotRunning" });
      await showShop();
      expect(group()?.textContent).toContain(t("sharedNotes.teamStartHangar"));
      shared.sharedStatus.mockResolvedValue({ state: "team", reason: "waiting" });
      await act(async () => {
        window.dispatchEvent(new Event("focus"));
        await Promise.resolve();
      });
      await settle();
      expect(group()?.textContent).toContain(t("sharedNotes.teamWaiting"));
      shared.sharedStatus.mockResolvedValue(TEAM_OPEN);
      shared.sharedList.mockResolvedValue([
        { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, oldKey: false, color: "lemon" },
      ]);
      await teamChanged();
      expect(rowButton("Plan")).not.toBeNull();
    });

    it("offers Try again only where Hangar did not answer", async () => {
      shared.sharedStatus.mockResolvedValue({ state: "team", reason: "hangarBusy" });
      await showShop();
      expect(group()?.textContent).toContain(t("sharedNotes.teamHangarBusy"));
      shared.sharedStatus.mockResolvedValue(TEAM_OPEN);
      await click(button(t("notes.retry")));
      expect(group()?.textContent).toContain(t("sharedNotes.empty"));
    });

    it("leaves a solo vault alone when Hangar's team state changes", async () => {
      shared.sharedStatus.mockResolvedValue(OPEN);
      await showShop();
      const asked = shared.sharedStatus.mock.calls.length;
      await teamChanged();
      expect(shared.sharedStatus.mock.calls.length).toBe(asked);
    });

    it("keeps the text of a refused save and saves it again on Hangar's word", async () => {
      shared.sharedStatus.mockResolvedValue(TEAM_OPEN);
      shared.sharedList.mockResolvedValue([
        { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, oldKey: false, color: "lemon" },
      ]);
      shared.sharedRead.mockResolvedValue(teamNote(false));
      shared.sharedSave
        .mockRejectedValueOnce("renewing")
        .mockResolvedValueOnce({ outcome: "saved", version: V2 });
      await showShop();
      await click(rowButton("Plan"));
      await type("Hallo Team");
      await flushHub();
      expect(alertText()).toContain(t("sharedNotes.renewing"));
      expect(container.querySelector(".shared-save-state")?.textContent).toBe(t("notes.unsaved"));
      await teamChanged();
      expect(shared.sharedSave).toHaveBeenCalledTimes(2);
      expect(shared.sharedSave).toHaveBeenLastCalledWith(
        "s",
        SHARED_ID,
        "Hallo Team",
        V1,
        t("sharedNotes.otherVersion"),
      );
      expect(container.querySelector(".shared-save-state")?.textContent).toBe(t("notes.saved"));
      expect(alertText()).not.toContain(t("sharedNotes.renewing"));
    });

    it("keeps the page while its save waits, and leaves on a second try within 10 s", async () => {
      shared.sharedStatus.mockResolvedValue(TEAM_OPEN);
      shared.sharedList.mockResolvedValue([
        { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, oldKey: false, color: "lemon" },
      ]);
      shared.sharedRead.mockResolvedValue(teamNote(false));
      shared.sharedSave.mockRejectedValue("renewing");
      const now = vi.spyOn(Date, "now").mockReturnValue(4_000_000);
      await showShop();
      await click(rowButton("Plan"));
      await type("Hallo Team");
      await click(button(t("notes.backToNotes")));
      // The first try: the page stays with its text, and says so with "Copy as Markdown".
      expect(container.querySelector(".shared-page")).not.toBeNull();
      expect(container.querySelector(".notes-stuck")?.textContent).toContain(
        t("notes.leaveUnsaved"),
      );
      await click(copyButton());
      expect(api.copyText).toHaveBeenCalledWith("Hallo Team");
      // Its tries go on: Hangar's word saves it again.
      const saves = shared.sharedSave.mock.calls.length;
      await teamChanged();
      expect(shared.sharedSave.mock.calls.length).toBeGreaterThan(saves);
      expect(shared.sharedSave).toHaveBeenLastCalledWith(
        "s",
        SHARED_ID,
        "Hallo Team",
        V1,
        t("sharedNotes.otherVersion"),
      );
      // The second try within 10 s leaves without the text, and the warning goes.
      now.mockReturnValue(4_009_999);
      await click(button(t("notes.backToNotes")));
      expect(container.querySelector(".shared-page")).toBeNull();
      expect(container.querySelector(".notes-stuck")).toBeNull();
      // The text the person let go is never written later, not even before quitting.
      const left = shared.sharedSave.mock.calls.length;
      await teamChanged();
      await flushHub();
      expect(shared.sharedSave).toHaveBeenCalledTimes(left);
      expect(api.noteFlushed).toHaveBeenLastCalledWith(true);
      now.mockRestore();
    });

    it("says that a save waits for Hangar to start, and that the text stays", async () => {
      shared.sharedStatus.mockResolvedValue(TEAM_OPEN);
      shared.sharedList.mockResolvedValue([
        { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, oldKey: false, color: "lemon" },
      ]);
      shared.sharedRead.mockResolvedValue(teamNote(false));
      shared.sharedSave.mockRejectedValue("hangar-not-running");
      await showShop();
      await click(rowButton("Plan"));
      await type("Hallo Team");
      await flushHub();
      expect(alertText()).toContain(t("sharedNotes.errorStartHangarSave"));
    });

    it("says on the page that a note has an old key, and asks before moving it", async () => {
      shared.sharedStatus.mockResolvedValue(TEAM_OPEN);
      shared.sharedList.mockResolvedValue([
        { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, oldKey: true, color: "lemon" },
      ]);
      shared.sharedRead.mockResolvedValue(teamNote(true));
      shared.sharedMoveOut.mockResolvedValue({ id: A, sourceKept: false });
      await showShop();
      await click(rowButton("Plan"));
      const page = container.querySelector(".shared-page");
      expect(page?.textContent).toContain(t("sharedNotes.oldKey"));
      const more = page?.querySelector<HTMLButtonElement>(
        `.pane-head button[aria-haspopup="menu"][aria-label="${t("notes.more")}"]`,
      );
      if (!more) throw new Error("menu button missing");
      await click(more);
      await click(menuItem(t("sharedNotes.moveToLocal")));
      const ask = container.querySelector("[role='alertdialog']");
      expect(ask?.textContent).toContain(t("sharedNotes.oldKeyMove"));
      expect(document.activeElement?.textContent).toBe(t("sharedNotes.cancel"));
      expect(shared.sharedMoveOut).not.toHaveBeenCalled();
      await click(button(t("sharedNotes.cancel")));
      expect(container.querySelector("[role='alertdialog']")).toBeNull();
      expect(shared.sharedMoveOut).not.toHaveBeenCalled();
      await click(more);
      await click(menuItem(t("sharedNotes.moveToLocal")));
      await click(button(t("sharedNotes.moveAnyway")));
      expect(shared.sharedMoveOut).toHaveBeenCalledWith("s", SHARED_ID);
    });

    it("asks Hangar's question before sending a note with an old key, after saving it", async () => {
      api.hangarInstalled.mockResolvedValue(true);
      api.hangarSessions.mockResolvedValue({
        status: "ok",
        sessions: [{ id: 7, title: "Claude", program: "claude", folderName: null, state: "idle" }],
      });
      shared.sharedStatus.mockResolvedValue(TEAM_OPEN);
      shared.sharedList.mockResolvedValue([
        { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, oldKey: true, color: "lemon" },
      ]);
      shared.sharedRead.mockResolvedValue(teamNote(true));
      shared.sharedSave.mockResolvedValue({ outcome: "saved", version: V1 });
      shared.sendSharedToHangar.mockResolvedValue({ result: "waiting" });
      await showShop();
      await click(rowButton("Plan"));
      const more = container.querySelector<HTMLButtonElement>(
        `.shared-page .pane-head button[aria-haspopup="menu"][aria-label="${t("notes.more")}"]`,
      );
      if (!more) throw new Error("menu button missing");
      await click(more);
      await click(menuItem(t("hangar.send")));
      const ask = container.querySelector("[role='alertdialog']");
      expect(ask?.textContent).toContain(t("sharedNotes.oldKeySend"));
      expect(document.activeElement?.textContent).toBe(t("sharedNotes.cancel"));
      await click(button(t("sharedNotes.cancel")));
      expect(container.querySelector(".to-hangar-dialog")).toBeNull();
      await click(more);
      await click(menuItem(t("hangar.send")));
      await click(button(t("sharedNotes.sendAnyway")));
      const row = container.querySelector<HTMLButtonElement>(".to-hangar-session");
      if (!row) throw new Error("session missing");
      await click(row);
      expect(shared.sendSharedToHangar).toHaveBeenCalledWith("s", SHARED_ID, 7, true);
    });

    it("puts a shared note onto the desktop and then brings its sticky note forward", async () => {
      shared.sharedStatus.mockResolvedValue(OPEN);
      shared.sharedList.mockResolvedValue([
        { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" },
      ]);
      shared.sharedRead.mockResolvedValue(teamNote(false));
      shared.sharedToDesktop.mockResolvedValue(null);
      await showShop();
      await click(rowButton("Plan"));
      const more = container.querySelector<HTMLButtonElement>(
        `.shared-page .pane-head button[aria-haspopup="menu"][aria-label="${t("notes.more")}"]`,
      );
      if (!more) throw new Error("menu button missing");
      await click(more);
      await click(menuItem(t("notes.toDesktop")));
      expect(shared.sharedToDesktop).toHaveBeenCalledWith("s", SHARED_ID);
      expect(container.querySelector(".shared-page")).toBeNull();
      // Listed as on the desktop: a click brings the sticky note forward, no page opens.
      shared.sharedList.mockResolvedValue([
        {
          id: SHARED_ID,
          title: "Plan",
          createdAt: 1,
          updatedAt: 2,
          color: "lemon",
          onDesktop: true,
        },
      ]);
      shared.changed.handler?.("s");
      await settle();
      expect(container.textContent).toContain(t("notes.onDesktop"));
      shared.sharedToDesktop.mockClear();
      await click(rowButton("Plan"));
      expect(shared.sharedToDesktop).toHaveBeenCalledWith("s", SHARED_ID);
      expect(container.querySelector(".shared-page")).toBeNull();
    });

    it("moves a note without an old key at once", async () => {
      shared.sharedStatus.mockResolvedValue(TEAM_OPEN);
      shared.sharedList.mockResolvedValue([
        { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, oldKey: false, color: "lemon" },
      ]);
      shared.sharedRead.mockResolvedValue(teamNote(false));
      shared.sharedMoveOut.mockResolvedValue({ id: A, sourceKept: false });
      await showShop();
      await click(rowButton("Plan"));
      expect(container.querySelector(".shared-page")?.textContent).not.toContain(
        t("sharedNotes.oldKey"),
      );
      const more = container.querySelector<HTMLButtonElement>(
        `.shared-page .pane-head button[aria-haspopup="menu"][aria-label="${t("notes.more")}"]`,
      );
      if (!more) throw new Error("menu button missing");
      await click(more);
      await click(menuItem(t("sharedNotes.moveToLocal")));
      expect(container.querySelector("[role='alertdialog']")).toBeNull();
      expect(shared.sharedMoveOut).toHaveBeenCalledWith("s", SHARED_ID);
    });

    describe("on the Team level", () => {
      const DOCS = "C:\\Projekte\\docs";
      const PLAN = {
        id: SHARED_ID,
        title: "Plan",
        createdAt: 1,
        updatedAt: 2,
        oldKey: true,
        color: "sky",
      };

      /** shop and docs as projects: shop's team notes open, docs' wait for Hangar. */
      function withTeamProjects() {
        withProjects();
        api.listNoteFolders.mockResolvedValue([
          { folderKey: "general", path: null, name: null, noteCount: 2, updatedAt: 3 },
          { folderKey: "s", path: SHOP, name: "shop", noteCount: 1, updatedAt: 2 },
          { folderKey: "d", path: DOCS, name: "docs", noteCount: 1, updatedAt: 1 },
        ]);
        shared.sharedTeamOverview.mockImplementation((key: string) =>
          Promise.resolve(
            key === "s"
              ? { state: "teamUnlocked", save: "ok", unreadable: 0, notes: [PLAN] }
              : key === "d"
                ? { state: "team", reason: "hangarNotRunning" }
                : { state: "notTeam" },
          ),
        );
        // The project's own "Shared" group, which a note opens through.
        shared.sharedStatus.mockImplementation((key: string) =>
          Promise.resolve(key === "s" ? TEAM_OPEN : { state: "unavailable" }),
        );
        shared.sharedList.mockResolvedValue([PLAN]);
      }

      function teamLevel(): HTMLElement {
        const found = container.querySelector<HTMLElement>("[data-team]");
        if (!found) throw new Error("team level missing");
        return found;
      }

      function folderGroups(): string[] {
        return Array.from(container.querySelectorAll(".team-folder h2")).map(
          (heading) => heading.textContent,
        );
      }

      /** Lets every status that waits answer, round after round, until none waits. */
      async function answerAll(waiting: (() => void)[]) {
        while (waiting.length > 0) {
          await act(async () => {
            waiting.shift()?.();
            await Promise.resolve();
          });
          await settle();
        }
      }

      it("shows each project's team notes, or the line why they do not open", async () => {
        withTeamProjects();
        await render("hangar");
        await click(tab("team"));
        await settle();
        expect(teamLevel().dataset.team).toBe("folders");
        expect(folderGroups()).toEqual(["docs", "shop"]);
        const [docs, shop] = Array.from(container.querySelectorAll<HTMLElement>(".team-folder"));
        expect(docs?.textContent).toContain(t("sharedNotes.teamStartHangar"));
        expect(docs?.querySelector(".note-row")).toBeNull();
        expect(shop?.querySelector(".note-row-title")?.textContent).toBe("Plan");
        expect(shop?.textContent).toContain(t("sharedNotes.oldKeyLabel"));
        // Read only: no status (which resolves, re-encrypts, watches and brings sticky notes
        // back) and no list for the level, nothing to write, no button but the note.
        expect(shared.sharedStatus).not.toHaveBeenCalled();
        expect(shared.sharedList).not.toHaveBeenCalled();
        expect(container.querySelector('[data-focus-id="new"]')).toBeNull();
        expect(teamLevel().querySelectorAll("button")).toHaveLength(1);
      });

      it("opens a team note on its project's page, through the project's group", async () => {
        withTeamProjects();
        shared.sharedRead.mockResolvedValue(teamNote(true));
        await render("hangar");
        await click(tab("team"));
        await settle();
        await click(rowButton("Plan"));
        await settle();
        expect(chosenTabs()).toEqual(["project"]);
        expect(container.querySelector(".shared-page")).not.toBeNull();
        expect(shared.sharedRead).toHaveBeenCalledWith("s", SHARED_ID);
        await click(button(t("notes.backToNotes")));
        expect(currentPlaces()).toContain("shop");
      });

      it("stays blank until the first answers, then says that none is there", async () => {
        withProjects();
        const waiting: (() => void)[] = [];
        shared.sharedTeamOverview.mockImplementation(
          () =>
            new Promise((resolve) => {
              waiting.push(() => {
                resolve({ state: "notTeam" });
              });
            }),
        );
        await render("hangar");
        await click(tab("team"));
        await settle();
        expect(teamLevel().dataset.team).toBe("loading");
        expect(teamLevel().getAttribute("aria-busy")).toBe("true");
        expect(teamLevel().textContent).toBe("");
        await answerAll(waiting);
        expect(teamLevel().dataset.team).toBe("empty");
        expect(teamLevel().textContent).toContain(t("team.empty"));
      });

      it("asks at most three projects at once, and again on Hangar's word while shown", async () => {
        withProjects();
        const keys = ["k1", "k2", "k3", "k4", "k5"];
        api.listNoteFolders.mockResolvedValue([
          { folderKey: "general", path: null, name: null, noteCount: 2, updatedAt: 3 },
          ...keys.map((key) => ({
            folderKey: key,
            path: `C:\\Projekte\\${key}`,
            name: key,
            noteCount: 1,
            updatedAt: 1,
          })),
        ]);
        let running = 0;
        let most = 0;
        const waiting: (() => void)[] = [];
        shared.sharedTeamOverview.mockImplementation(() => {
          running += 1;
          most = Math.max(most, running);
          return new Promise((resolve) => {
            waiting.push(() => {
              running -= 1;
              resolve({ state: "team", reason: "notLinked" });
            });
          });
        });
        await render("hangar");
        const before = shared.sharedTeamOverview.mock.calls.length;
        await click(tab("team"));
        await settle();
        expect(shared.sharedTeamOverview.mock.calls.length - before).toBe(3);
        await answerAll(waiting);
        expect(most).toBe(3);
        expect(shared.sharedTeamOverview.mock.calls.length - before).toBe(5);
        expect(folderGroups()).toEqual(keys);
        // Hangar's word asks every project again; the folders stay meanwhile.
        await teamChanged();
        expect(folderGroups()).toEqual(keys);
        await answerAll(waiting);
        expect(shared.sharedTeamOverview.mock.calls.length - before).toBe(10);
        // Another level shows: nothing is asked for the team level.
        await click(tab("private"));
        await teamChanged();
        expect(shared.sharedTeamOverview.mock.calls.length - before).toBe(10);
      });

      it("keeps Hangar's team poll running only while it shows a team's folder", async () => {
        withTeamProjects();
        await render("hangar");
        expect(shared.sharedTeamLevel).toHaveBeenLastCalledWith(false);
        await click(tab("team"));
        await settle();
        expect(shared.sharedTeamLevel).toHaveBeenLastCalledWith(true);
        await click(tab("private"));
        await settle();
        expect(shared.sharedTeamLevel).toHaveBeenLastCalledWith(false);
        // Shown again, its folders no team's any more: no poll is kept for it.
        shared.sharedTeamOverview.mockResolvedValue({ state: "notTeam" });
        await click(tab("team"));
        await settle();
        expect(teamLevel().dataset.team).toBe("empty");
        expect(shared.sharedTeamLevel).toHaveBeenLastCalledWith(false);
      });

      it("asks one project again when another program changed its shared notes", async () => {
        withTeamProjects();
        await render("hangar");
        await click(tab("team"));
        await settle();
        shared.sharedTeamOverview.mockClear();
        await changedElsewhere("d");
        expect(shared.sharedTeamOverview).toHaveBeenCalledTimes(1);
        expect(shared.sharedTeamOverview).toHaveBeenCalledWith("d", "Notiz");
      });

      it("says how many team notes do not open here, as the group does", async () => {
        withTeamProjects();
        shared.sharedTeamOverview.mockImplementation((key: string) =>
          Promise.resolve(
            key === "s"
              ? { state: "teamUnlocked", save: "ok", unreadable: 2, notes: [] }
              : { state: "notTeam" },
          ),
        );
        await render("hangar");
        await click(tab("team"));
        await settle();
        const [shop] = Array.from(container.querySelectorAll<HTMLElement>(".team-folder"));
        expect(shop?.textContent).toContain(t("sharedNotes.empty"));
        expect(shop?.querySelector(".shared-hints")?.textContent).toBe(
          t("sharedNotes.unreadable.other", { count: 2 }),
        );
      });
    });
  });

  it("names a shared note once: no heading where its first line is the title", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedList.mockResolvedValue([
      { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" },
    ]);
    shared.sharedRead.mockResolvedValue({
      id: SHARED_ID,
      title: "Plan",
      text: "# Plan\nFreitag",
      version: V1,
      createdAt: 1,
      updatedAt: 2,
    });
    await showShop();
    await click(rowButton("Plan"));
    const page = container.querySelector(".shared-page");
    expect(page?.querySelector(".note-heading")).toBeNull();
    expect(page?.querySelector(".pane-head .shared-badge")?.textContent).toBe(
      t("sharedNotes.group"),
    );
    expect(editor.options?.lineNumbers).toBe(false);
    // "Rename" from the "…" menu shows the title field.
    const more = page?.querySelector<HTMLButtonElement>(
      `.pane-head button[aria-haspopup="menu"][aria-label="${t("notes.more")}"]`,
    );
    if (!more) throw new Error("menu button missing");
    await click(more);
    await click(menuItem(t("notes.rename")));
    const field = page?.querySelector<HTMLInputElement>(".note-rename");
    expect(field?.value).toBe("Plan");
    // Escape leaves it as it was; F2 shows it again.
    await press(field ?? document.body, "Escape");
    expect(page?.querySelector(".note-rename")).toBeNull();
    await pressWindow("F2");
    expect(page?.querySelector(".note-rename")).not.toBeNull();
    expect(shared.sharedRename).not.toHaveBeenCalled();
  });

  it("formats the shared note's text with the note keys, never the private note behind it", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedList.mockResolvedValue([
      { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" },
    ]);
    shared.sharedRead.mockResolvedValue({
      id: SHARED_ID,
      title: "Plan",
      text: "Hallo",
      version: V1,
      createdAt: 1,
      updatedAt: 2,
    });
    await showShop();
    // A private note open first: its editor stays alive while the shared page shows.
    await click(rowButton("Kunden"));
    await click(rowButton("Plan"));
    const content = container.querySelector(".shared-page .cm-content");
    if (!content) throw new Error("shared editor missing");
    editor.formatted = [];
    await press(content, "b", { code: "KeyB", ctrlKey: true });
    expect(editor.formatted).toHaveLength(1);
    expect(editor.formatted[0]?.format).toBe("bold");
    expect(editor.formatted[0]?.parent.closest(".shared-page")).not.toBeNull();
  });

  it("searches in the shared note with Ctrl+F, never in the private one behind it", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedList.mockResolvedValue([
      { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" },
    ]);
    shared.sharedRead.mockResolvedValue({
      id: SHARED_ID,
      title: "Plan",
      text: "Hallo",
      version: V1,
      createdAt: 1,
      updatedAt: 2,
    });
    await showShop();
    await click(rowButton("Kunden"));
    await click(rowButton("Plan"));
    const content = container.querySelector(".shared-page .cm-content");
    if (!content) throw new Error("shared editor missing");
    editor.found = [];
    await press(content, "f", { code: "KeyF", ...COMMAND });
    expect(editor.found.map(({ action }) => action)).toEqual(["find"]);
    expect(editor.found[0]?.parent.closest(".shared-page")).not.toBeNull();
    // The app menu leads to the same search, and to none once the page is left.
    await openAppMenu(t("menu.edit"));
    await click(appMenuItem(t("find.replaceMenu")));
    expect(editor.found.map(({ action }) => action)).toEqual(["find", "replace"]);
    expect(editor.found[1]?.parent.closest(".shared-page")).not.toBeNull();
  });

  it("moves a private note of the project into its shared notes from its menu", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedMoveIn.mockResolvedValue({ id: SHARED_ID, sourceKept: false });
    await showShop();
    await openRowMenu("Kunden");
    await click(menuItem(t("sharedNotes.moveToShared")));
    expect(shared.sharedMoveIn).toHaveBeenCalledWith("s", B);
    // Where its unencrypted text still is.
    expect(container.textContent).toContain(t("sharedNotes.movedIn", { title: "Kunden" }));
  });

  /** The backend says another program changed the shared notes of `folderKey`. */
  async function changedElsewhere(folderKey: string) {
    await act(async () => {
      shared.changed.handler?.(folderKey);
      await Promise.resolve();
    });
    await settle();
  }

  it("takes the status's key for This project, which has no private notes yet", async () => {
    const KEY = "0123456789abcdef0123456789abcdef";
    api.getStatus.mockResolvedValue({ ...writable, project: SHOP, projectKey: KEY });
    // Nothing written privately anywhere: the window shows its invitation, and the group below.
    api.listNoteFolders.mockResolvedValue([
      { folderKey: "general", path: null, name: null, noteCount: 0, updatedAt: null },
    ]);
    api.listNotes.mockResolvedValue([]);
    shared.sharedStatus.mockResolvedValue({ state: "off" });
    await render("hangar");
    expect(shared.sharedStatus).toHaveBeenCalledWith(KEY, t("sharedNotes.otherVersion"), "Notiz");
    expect(container.querySelector(".hangar-empty .shared-group")?.textContent).toContain(
      t("sharedNotes.offLine"),
    );
    await rerender("paper");
    expect(container.querySelector(".notes-welcome .shared-group")).not.toBeNull();
  });

  it("loads the group again when another program changed its shared notes, only for it", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    await showShop();
    const asked = shared.sharedStatus.mock.calls.length;
    const listed = shared.sharedList.mock.calls.length;
    await changedElsewhere("f".repeat(32));
    expect(shared.sharedStatus).toHaveBeenCalledTimes(asked);
    shared.sharedList.mockResolvedValue([
      { id: SHARED_ID, title: "Von Hangar", createdAt: 1, updatedAt: 3, color: "lemon" },
    ]);
    await changedElsewhere("s");
    expect(shared.sharedStatus).toHaveBeenCalledTimes(asked + 1);
    expect(shared.sharedList).toHaveBeenCalledTimes(listed + 1);
    expect(group()?.querySelector(".note-row-title")?.textContent).toBe("Von Hangar");
  });

  it("reads the open shared note again after a change elsewhere, never over typed text", async () => {
    shared.sharedStatus.mockResolvedValue(OPEN);
    shared.sharedList.mockResolvedValue([
      { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" },
    ]);
    const note = { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" };
    shared.sharedRead.mockResolvedValue({ ...note, text: "Hallo", version: V1 });
    shared.sharedSave.mockResolvedValue({ outcome: "saved", version: V2 });
    await showShop();
    await click(rowButton("Plan"));
    // Nothing typed: the note as Hangar left it.
    shared.sharedRead.mockResolvedValue({ ...note, text: "Hallo von Hangar", version: V2 });
    await changedElsewhere("s");
    expect(editor.text).toBe("Hallo von Hangar");
    // Typed text waits for its save: it stays, the note is not read over it.
    await type("Meins");
    const reads = shared.sharedRead.mock.calls.length;
    await changedElsewhere("s");
    expect(shared.sharedRead).toHaveBeenCalledTimes(reads);
    expect(editor.text).toBe("Hallo von Hangar");
    await click(button(t("notes.backToNotes")));
    expect(shared.sharedSave).toHaveBeenCalledWith(
      "s",
      SHARED_ID,
      "Meins",
      V2,
      t("sharedNotes.otherVersion"),
    );
  });

  describe("a shared note asked for by Hangar (open --shared)", () => {
    const KEY = "0123456789abcdef0123456789abcdef";
    const request: HubRequest = { kind: "openShared", folderKey: KEY, id: SHARED_ID };
    const note = {
      id: SHARED_ID,
      title: "Plan",
      text: "Hallo",
      version: V1,
      createdAt: 1,
      updatedAt: 2,
    };

    /** The backend made the request's folder "This project" (`set_project`) before it asked. */
    function asked() {
      withProjects();
      api.getStatus.mockResolvedValue({ ...writable, project: SHOP, projectKey: KEY });
      shared.sharedList.mockResolvedValue([
        { id: SHARED_ID, title: "Plan", createdAt: 1, updatedAt: 2, color: "lemon" },
      ]);
      shared.sharedRead.mockResolvedValue(note);
    }

    it("opens the note on its page when the project's shared notes are open", async () => {
      asked();
      shared.sharedStatus.mockResolvedValue(OPEN);
      api.takeHubRequests.mockResolvedValue([request]);
      await render("hangar");
      expect(shared.sharedStatus).toHaveBeenCalledWith(KEY, t("sharedNotes.otherVersion"), "Notiz");
      expect(shared.sharedRead).toHaveBeenCalledWith(KEY, SHARED_ID);
      expect(container.querySelector(".shared-page .note-title")?.textContent).toBe("Plan");
    });

    it("opens it the same way when a second start hands the request to the running app", async () => {
      asked();
      shared.sharedStatus.mockResolvedValue(OPEN);
      await render("hangar");
      await click(rowButton("Kunden"));
      expect(container.querySelector(".shared-page")).toBeNull();
      api.takeHubRequests.mockResolvedValue([request]);
      await act(async () => {
        api.handlers.get("hub-requests")?.();
        await Promise.resolve();
      });
      await settle();
      expect(shared.sharedRead).toHaveBeenCalledWith(KEY, SHARED_ID);
      expect(container.querySelector(".shared-page .note-title")?.textContent).toBe("Plan");
    });

    it("shows the project with its code line while the shared notes are locked, then opens the note", async () => {
      asked();
      shared.sharedStatus.mockResolvedValue({ state: "locked", reason: "needsCode" });
      api.takeHubRequests.mockResolvedValue([request]);
      await render("hangar");
      expect(container.querySelector(".shared-page")).toBeNull();
      expect(shared.sharedRead).not.toHaveBeenCalled();
      expect(group()?.textContent).toContain(t("sharedNotes.lockedLine"));
      // The person types the code there: the note Hangar asked for opens.
      await click(button(t("sharedNotes.unlock")));
      const field = dialog().querySelector<HTMLInputElement>(".shared-code-input");
      if (!field) throw new Error("field missing");
      await act(async () => {
        Reflect.set(HTMLInputElement.prototype, "value", CODE, field);
        field.dispatchEvent(new Event("input", { bubbles: true }));
        await Promise.resolve();
      });
      shared.sharedUnlock.mockResolvedValue({ outcome: "unlocked", status: OPEN });
      shared.sharedStatus.mockResolvedValue(OPEN);
      await click(button(t("sharedNotes.unlockButton")));
      expect(shared.sharedRead).toHaveBeenCalledWith(KEY, SHARED_ID);
      expect(container.querySelector(".shared-page .note-title")?.textContent).toBe("Plan");
    });

    it("shows the project with its line while the shared notes are off, without a page", async () => {
      asked();
      shared.sharedStatus.mockResolvedValue({ state: "off" });
      api.takeHubRequests.mockResolvedValue([request]);
      await render("hangar");
      expect(container.querySelector(".shared-page")).toBeNull();
      expect(shared.sharedRead).not.toHaveBeenCalled();
      expect(group()?.textContent).toContain(t("sharedNotes.offLine"));
      // Turned on later by the person, the old request does not open anything.
      shared.sharedStatus.mockResolvedValue(OPEN);
      await changedElsewhere(KEY);
      expect(shared.sharedRead).not.toHaveBeenCalled();
      expect(container.querySelector(".shared-page")).toBeNull();
    });

    it("shows a team's project with its line, and nothing opens", async () => {
      asked();
      shared.sharedStatus.mockResolvedValue({ state: "team", reason: "notLinked" });
      api.takeHubRequests.mockResolvedValue([request]);
      await render("hangar");
      expect(group()?.textContent).toContain(t("sharedNotes.teamNotLinked"));
      expect(shared.sharedRead).not.toHaveBeenCalled();
      expect(container.querySelector(".shared-page")).toBeNull();
    });
  });

  it("offers no move while the shared notes are locked", async () => {
    shared.sharedStatus.mockResolvedValue({ state: "locked", reason: "needsCode" });
    await showShop();
    await openRowMenu("Kunden");
    expect(() => menuItem(t("sharedNotes.moveToShared"))).toThrow();
  });
});

// ---- Selecting several notes (ADR 0033) ----------------------------------------------------------

const { pluralKey } = await import("./i18n");

/** The modifier of a "add to the selection" click on this platform. */
const COMMAND: Pick<MouseEventInit, "ctrlKey" | "metaKey"> =
  currentPlatform() === "mac" ? { metaKey: true } : { ctrlKey: true };
const COMMAND_KEY: Pick<KeyboardEventInit, "ctrlKey" | "metaKey"> = COMMAND;

/** A click with modifiers on a row's button. */
async function clickWith(element: HTMLElement, init: MouseEventInit) {
  await act(async () => {
    element.dispatchEvent(
      new MouseEvent("click", { bubbles: true, cancelable: true, button: 0, ...init }),
    );
    await Promise.resolve();
  });
  await settle();
}

/** The titles of the selected rows or cards, in the list's order. */
function selectedTitles(): string[] {
  return Array.from(container.querySelectorAll(".note-item.selected, .card.selected")).map(
    (element) => element.querySelector(".note-row-title")?.textContent ?? "",
  );
}

/** A button of the selection bar by its name. */
function barButton(name: string): HTMLButtonElement {
  const found = container.querySelector<HTMLButtonElement>(
    `.selection-bar button[aria-label="${name}"]`,
  );
  if (!found) throw new Error(`selection bar button ${name} missing`);
  return found;
}

function countText(count: number): string {
  return t(pluralKey("de", "selection.count", count), { count });
}

function doneText(base: Parameters<typeof pluralKey>[1], count: number, extra = {}): string {
  return t(pluralKey("de", base, count), { count, ...extra });
}

function threeNotes() {
  api.listNotes.mockResolvedValue([
    row(A, "Einkaufen", "mint"),
    row(B, "Projekt", "sky"),
    row(C, "Ideen", "rose"),
  ]);
}

/** Ctrl+click the rows named, in that order. */
async function chooseRows(...names: string[]) {
  for (const name of names) await clickWith(rowButton(name), COMMAND);
}

describe.each(ALL_LOOKS)(
  "notes area, selecting several notes in the look %s (ADR 0033)",
  (look) => {
    beforeEach(() => {
      threeNotes();
      api.setNoteColor.mockImplementation((_folder: unknown, _id: string, color: string) =>
        Promise.resolve(color),
      );
    });

    it("chooses with Ctrl+click without opening, and shows the bar from two notes on", async () => {
      await render(look);
      await clickWith(rowButton("Einkaufen"), COMMAND);
      expect(selectedTitles()).toEqual(["Einkaufen"]);
      // One note is not yet a group: no bar, but the count is told.
      expect(container.querySelector(".selection-bar")).toBeNull();
      expect(container.querySelector('[role="status"]')?.textContent).toBe(countText(1));
      await clickWith(rowButton("Projekt"), COMMAND);
      expect(selectedTitles()).toEqual(["Einkaufen", "Projekt"]);
      const bar = container.querySelector(".selection-bar");
      expect(bar?.getAttribute("role")).toBe("group");
      expect(bar?.getAttribute("aria-label")).toBe(t("selection.bar"));
      expect(bar?.textContent).toContain(countText(2));
      expect(container.querySelector('[role="status"]')?.textContent).toBe(countText(2));
      // The state is in the row's own name too, not in a color alone.
      expect(rowButton("Einkaufen").textContent).toContain(t("selection.selected"));
      expect(rowButton("Ideen").textContent).not.toContain(t("selection.selected"));
      // One check mark and one "Selected" per note, so the card's layout never shifts twice and a
      // screen reader hears it once.
      const item = rowButton("Einkaufen").closest("li");
      expect(item?.querySelectorAll(".note-row-selected")).toHaveLength(1);
      expect((item?.textContent ?? "").split(t("selection.selected"))).toHaveLength(2);
      expect(api.readNote).not.toHaveBeenCalled();
      // Ctrl+click again takes a note out.
      await clickWith(rowButton("Einkaufen"), COMMAND);
      expect(selectedTitles()).toEqual(["Projekt"]);
      expect(container.querySelector(".selection-bar")).toBeNull();
    });

    it("chooses a range with Shift+click and adds one with Ctrl+Shift+click", async () => {
      await render(look);
      await clickWith(rowButton("Einkaufen"), COMMAND);
      await clickWith(rowButton("Projekt"), { shiftKey: true });
      expect(selectedTitles()).toEqual(["Einkaufen", "Ideen", "Projekt"]);
      await clickWith(rowButton("Ideen"), COMMAND);
      await clickWith(rowButton("Einkaufen"), { shiftKey: true });
      // The anchor is the last Ctrl+click: Ideen and Einkaufen.
      expect(selectedTitles()).toEqual(["Einkaufen", "Ideen"]);
      await clickWith(rowButton("Projekt"), { ...COMMAND, shiftKey: true });
      expect(selectedTitles()).toEqual(["Einkaufen", "Ideen", "Projekt"]);
    });

    it("opens a note with a plain click and ends the selection", async () => {
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      await click(rowButton("Ideen"));
      expect(selectedTitles()).toEqual([]);
      expect(container.querySelector(".selection-bar")).toBeNull();
      expect(api.readNote).toHaveBeenCalledWith(GENERAL, C);
    });

    it("chooses with the keyboard: Shift+arrow, Ctrl+Space, Ctrl+A and Escape", async () => {
      await render(look);
      const first = rowButton("Einkaufen");
      first.focus();
      await press(first, "ArrowDown", { shiftKey: true });
      expect(selectedTitles()).toEqual(["Einkaufen", "Ideen"]);
      expect(document.activeElement).toBe(rowButton("Ideen"));
      await press(rowButton("Ideen"), "ArrowDown", { shiftKey: true });
      expect(selectedTitles()).toEqual(["Einkaufen", "Ideen", "Projekt"]);
      // Back towards the anchor it shrinks again.
      await press(rowButton("Projekt"), "ArrowUp", { shiftKey: true });
      expect(selectedTitles()).toEqual(["Einkaufen", "Ideen"]);
      await press(rowButton("Ideen"), "Escape");
      expect(selectedTitles()).toEqual([]);
      // Ctrl+Space toggles the note under the focus, whatever else is chosen.
      await press(rowButton("Ideen"), " ", { ...COMMAND_KEY, code: "Space" });
      await press(rowButton("Projekt"), " ", { ...COMMAND_KEY, code: "Space" });
      expect(selectedTitles()).toEqual(["Ideen", "Projekt"]);
      await press(rowButton("Projekt"), " ", { ...COMMAND_KEY, code: "Space" });
      expect(selectedTitles()).toEqual(["Ideen"]);
      await press(rowButton("Ideen"), "a", { ...COMMAND_KEY, code: "KeyA" });
      expect(selectedTitles()).toEqual(["Einkaufen", "Ideen", "Projekt"]);
      expect(api.readNote).not.toHaveBeenCalled();
    });

    it("leaves Ctrl+A and Escape to the search field", async () => {
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      const search = container.querySelector<HTMLInputElement>('input[type="search"]');
      if (!search) throw new Error("search field missing");
      search.focus();
      await press(search, "a", { ...COMMAND_KEY, code: "KeyA" });
      expect(selectedTitles()).toEqual(["Einkaufen", "Projekt"]);
      await press(search, "Escape");
      expect(selectedTitles()).toEqual(["Einkaufen", "Projekt"]);
    });

    it("ends the selection when a filter or the area changes", async () => {
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      await click(navColor(t("color.mint")));
      await click(navColor(t("color.mint")));
      expect(selectedTitles()).toEqual([]);
      expect(container.querySelector(".selection-bar")).toBeNull();
      await chooseRows("Einkaufen", "Projekt");
      api.listArchive.mockResolvedValue([row(B, "Erledigt", "sky", { archived: true })]);
      await click(navItem(t("archive.title")));
      expect(selectedTitles()).toEqual([]);
      expect(container.querySelector(".selection-bar")).toBeNull();
    });

    it("keeps only notes that are still there after the list loads again", async () => {
      await render(look);
      await chooseRows("Einkaufen", "Projekt", "Ideen");
      api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint"), row(C, "Ideen", "rose")]);
      await act(async () => {
        api.handlers.get("notes-changed")?.();
        await Promise.resolve();
      });
      await settle();
      expect(selectedTitles()).toEqual(["Einkaufen", "Ideen"]);
    });

    it("sets a color on all of them in one step with one Undo", async () => {
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      await click(barButton(t("notes.color")));
      await click(menuItem(t("color.lilac")));
      expect(api.setNoteColor.mock.calls).toEqual([
        [GENERAL, A, "lilac"],
        [GENERAL, B, "lilac"],
      ]);
      expect(container.textContent).toContain(doneText("selection.done.color", 2));
      // Still chosen, so the next action is one click.
      expect(selectedTitles()).toEqual(["Einkaufen", "Projekt"]);
      await click(button(t("notes.undo")));
      // Each note gets its own color back, by the one Undo.
      expect(api.setNoteColor.mock.calls.slice(2)).toEqual([
        [GENERAL, A, "mint"],
        [GENERAL, B, "sky"],
      ]);
      expect(container.textContent).toContain(doneText("selection.done.undo", 2));
      expect(container.textContent).not.toContain(t("notes.undo"));
    });

    it("tells the toast how far the bar reaches up, and forgets it with the bar", async () => {
      await render(look);
      const main = container.querySelector<HTMLElement>(".shell-main");
      if (!main) throw new Error("shell-main missing");
      expect(main.style.getPropertyValue("--selection-bar-space")).toBe("");
      await chooseRows("Einkaufen", "Projekt");
      // jsdom lays nothing out, so the measured reach is 0; a real window measures the bar.
      expect(main.style.getPropertyValue("--selection-bar-space")).toBe("0px");
      await click(barButton(t("selection.clear")));
      expect(main.style.getPropertyValue("--selection-bar-space")).toBe("");
    });

    it("starts a queued action from what the one before left, so its Undo goes back there", async () => {
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      // The first color hangs on its first note, so the second waits in the queue behind it.
      let release: () => void = () => undefined;
      api.setNoteColor.mockImplementationOnce(
        (_folder: unknown, _id: string, color: string) =>
          new Promise<string>((resolve) => {
            release = () => {
              resolve(color);
            };
          }),
      );
      await click(barButton(t("notes.color")));
      await click(menuItem(t("color.lilac")));
      await click(barButton(t("notes.color")));
      await click(menuItem(t("color.rose")));
      await act(async () => {
        release();
        await Promise.resolve();
      });
      await settle();
      expect(api.setNoteColor.mock.calls).toEqual([
        [GENERAL, A, "lilac"],
        [GENERAL, B, "lilac"],
        [GENERAL, A, "rose"],
        [GENERAL, B, "rose"],
      ]);
      // The second color's Undo brings back the first one's, not the colors from before both.
      await click(button(t("notes.undo")));
      expect(api.setNoteColor.mock.calls.slice(4)).toEqual([
        [GENERAL, A, "lilac"],
        [GENERAL, B, "lilac"],
      ]);
    });

    it("never drops an Undo asked for while another action runs: it waits its turn", async () => {
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      await click(barButton(t("notes.color")));
      await click(menuItem(t("color.lilac")));
      expect(container.textContent).toContain(doneText("selection.done.color", 2));
      // The next action hangs on its first note.
      let release: () => void = () => undefined;
      api.setNotePinned.mockImplementationOnce(
        () =>
          new Promise<void>((resolve) => {
            release = resolve;
          }),
      );
      await click(barButton(t("pin.pin")));
      expect(api.setNotePinned).toHaveBeenCalledTimes(1);
      // The color's Undo, clicked meanwhile, is queued, not lost.
      await click(button(t("notes.undo")));
      expect(api.setNoteColor).toHaveBeenCalledTimes(2);
      await act(async () => {
        release();
        await Promise.resolve();
      });
      await settle();
      expect(api.setNotePinned.mock.calls).toEqual([
        [GENERAL, A, true],
        [GENERAL, B, true],
      ]);
      expect(api.setNoteColor.mock.calls.slice(2)).toEqual([
        [GENERAL, A, "mint"],
        [GENERAL, B, "sky"],
      ]);
      expect(container.textContent).toContain(doneText("selection.done.undo", 2));
    });

    it("pins every selected note, and unpins when all of them are pinned", async () => {
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      await click(barButton(t("pin.pin")));
      expect(api.setNotePinned.mock.calls).toEqual([
        [GENERAL, A, true],
        [GENERAL, B, true],
      ]);
      expect(container.textContent).toContain(doneText("selection.done.pin", 2));
      api.listNotes.mockResolvedValue([
        row(A, "Einkaufen", "mint", { pinned: true }),
        row(B, "Projekt", "sky", { pinned: true }),
        row(C, "Ideen", "rose"),
      ]);
      await act(async () => {
        api.handlers.get("notes-changed")?.();
        await Promise.resolve();
      });
      await settle();
      expect(barButton(t("pin.pin")).getAttribute("aria-pressed")).toBe("true");
      await click(barButton(t("pin.pin")));
      expect(api.setNotePinned.mock.calls.slice(2)).toEqual([
        [GENERAL, A, false],
        [GENERAL, B, false],
      ]);
    });

    it("moves them into the archive together and brings them back with one Undo", async () => {
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      await click(barButton(t("archive.move")));
      expect(api.setNoteArchived.mock.calls).toEqual([
        [GENERAL, A, true],
        [GENERAL, B, true],
      ]);
      expect(container.textContent).toContain(doneText("selection.done.archive", 2));
      await click(button(t("notes.undo")));
      expect(api.setNoteArchived.mock.calls.slice(2)).toEqual([
        [GENERAL, A, false],
        [GENERAL, B, false],
      ]);
      expect(container.textContent).toContain(doneText("selection.done.undo", 2));
    });

    it("deletes them with the Delete key on a selected row and restores them with one Undo", async () => {
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      await press(rowButton("Projekt"), "Delete");
      expect(api.deleteNote.mock.calls).toEqual([
        [GENERAL, A],
        [GENERAL, B],
      ]);
      expect(container.textContent).toContain(doneText("selection.done.delete", 2));
      await click(button(t("notes.undo")));
      expect(api.restoreNote.mock.calls).toEqual([
        [GENERAL, A],
        [GENERAL, B],
      ]);
    });

    it("deletes only the row under the focus when it is not selected", async () => {
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      await press(rowButton("Ideen"), "Delete");
      expect(api.deleteNote.mock.calls).toEqual([[GENERAL, C]]);
    });

    it("takes the whole selection through a row's menu", async () => {
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      await openRowMenu("Projekt");
      expect(container.ownerDocument.querySelector(".popup-menu")?.getAttribute("aria-label")).toBe(
        t("selection.bar"),
      );
      // The single-note items are not here; the delete item names the selection.
      expect(() => menuItem(t("notes.rename"))).toThrow();
      await click(menuItem(t("archive.move")));
      expect(api.setNoteArchived.mock.calls).toEqual([
        [GENERAL, A, true],
        [GENERAL, B, true],
      ]);
    });

    it("keeps the single menu on a row outside the selection", async () => {
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      await openRowMenu("Ideen");
      await click(menuItem(t("archive.move")));
      expect(api.setNoteArchived.mock.calls).toEqual([[GENERAL, C, true]]);
    });

    it("says how many it reached when one fails, keeps that one chosen and undoes only the rest", async () => {
      api.setNoteArchived.mockResolvedValueOnce(true).mockRejectedValueOnce("not-found");
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      await click(barButton(t("archive.move")));
      expect(container.textContent).toContain(
        t("selection.partial.archive", { done: 1, total: 2 }),
      );
      // The note that stayed is still chosen; the one that went is not.
      expect(selectedTitles()).toEqual(["Projekt"]);
      await click(button(t("notes.undo")));
      expect(api.setNoteArchived.mock.calls.slice(2)).toEqual([[GENERAL, A, false]]);
    });

    it("reports the plain error when nothing went through", async () => {
      api.deleteNote.mockRejectedValue("not-found");
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      await press(rowButton("Projekt"), "Delete");
      expect(container.textContent).not.toContain(
        t("selection.partial.delete", { done: 0, total: 2 }),
      );
      expect(container.querySelector('[role="alert"]')).not.toBeNull();
      expect(selectedTitles()).toEqual(["Einkaufen", "Projekt"]);
    });

    it("stops at the first read-only error and leaves the others unchanged", async () => {
      api.setNoteArchived.mockResolvedValueOnce(true).mockRejectedValueOnce("read-only");
      api.listNotes.mockResolvedValue([
        row(A, "Einkaufen", "mint"),
        row(B, "Projekt", "sky"),
        row(C, "Ideen", "rose"),
      ]);
      await render(look);
      await chooseRows("Einkaufen", "Projekt", "Ideen");
      await click(barButton(t("archive.move")));
      // Projekt fails as read only: Ideen is not even tried.
      expect(api.setNoteArchived).toHaveBeenCalledTimes(2);
      expect(container.textContent).toContain(
        t("selection.partial.archive", { done: 1, total: 3 }),
      );
    });

    it("saves the open note before it is archived with the others, and closes it", async () => {
      await render(look);
      await click(rowButton("Einkaufen"));
      await type("Einkaufen\nneuer Text");
      await clickWith(rowButton("Einkaufen"), COMMAND);
      await clickWith(rowButton("Projekt"), COMMAND);
      await click(barButton(t("archive.move")));
      const saved = api.writeNote.mock.invocationCallOrder[0] ?? Infinity;
      const archived = api.setNoteArchived.mock.invocationCallOrder[0] ?? 0;
      expect(api.writeNote).toHaveBeenCalledWith(GENERAL, A, "Einkaufen\nneuer Text", "v-" + A);
      expect(saved).toBeLessThan(archived);
      // The note is closed: no body at all (the paper sheet) or a hidden one.
      expect(container.querySelector<HTMLElement>(".note-body")?.hidden ?? true).toBe(true);
    });

    it("loads the list once for the whole action, not once per note", async () => {
      // Every command announces a change, as the backend does.
      api.setNoteColor.mockImplementation((_folder: unknown, _id: string, color: string) => {
        api.handlers.get("notes-changed")?.();
        return Promise.resolve(color);
      });
      await render(look);
      await chooseRows("Einkaufen", "Projekt", "Ideen");
      const before = api.listNotes.mock.calls.length;
      await click(barButton(t("notes.color")));
      await click(menuItem(t("color.lilac")));
      expect(api.setNoteColor).toHaveBeenCalledTimes(3);
      expect(api.listNotes.mock.calls.length - before).toBe(1);
    });

    it("offers nothing to change while the notes are read only, only the count and Clear", async () => {
      api.getStatus.mockResolvedValue(readOnly);
      await render(look);
      await chooseRows("Einkaufen", "Projekt");
      const labels = Array.from(container.querySelectorAll(".selection-bar button")).map(
        (element) => element.getAttribute("aria-label"),
      );
      expect(labels).toEqual([t("selection.clear")]);
      await click(barButton(t("selection.clear")));
      expect(container.querySelector(".selection-bar")).toBeNull();
      expect(selectedTitles()).toEqual([]);
    });

    it("names the selection's keys in the shortcuts dialog", async () => {
      await render(look);
      await openAppMenu(t("menu.help"));
      await click(appMenuItem(t("menu.keys")));
      const text = container.querySelector(".keys-dialog")?.textContent ?? "";
      expect(text).toContain(t("keys.selectToggle"));
      expect(text).toContain(t("keys.selectRange"));
      expect(text).toContain(t("keys.selectAll"));
      expect(text).toContain(t("keys.selectClear"));
    });
  },
);

describe("notes area, selecting several notes: categories and the drag (ADR 0033)", () => {
  const WORK = { id: "c-work", name: "Beruf", color: "sky" as const };
  const HOME = { id: "c-home", name: "Zuhause", color: "mint" as const };

  beforeEach(() => {
    threeNotes();
    api.listCategories.mockResolvedValue([WORK, HOME]);
    api.setNoteCategory.mockImplementation(
      (_folder: unknown, _id: string, category: string, member: boolean) =>
        Promise.resolve(member ? [category] : []),
    );
  });

  function pill(name: string): HTMLButtonElement {
    const found = Array.from(container.querySelectorAll<HTMLButtonElement>(".nav-pill")).find(
      (element) => element.querySelector(".nav-pill-label")?.textContent === name,
    );
    if (!found) throw new Error(`category ${name} missing`);
    return found;
  }

  it("files every selected note in a category from the bar, and takes them out again", async () => {
    await render("hangar");
    await chooseRows("Einkaufen", "Projekt");
    await click(barButton(t("categories.heading")));
    await click(menuItem("Beruf"));
    expect(api.setNoteCategory.mock.calls).toEqual([
      [GENERAL, A, WORK.id, true],
      [GENERAL, B, WORK.id, true],
    ]);
    expect(container.textContent).toContain(
      doneText("selection.done.categoryAdd", 2, { name: "Beruf" }),
    );
    // Undo takes only those back out that the action put in.
    await click(button(t("notes.undo")));
    expect(api.setNoteCategory.mock.calls.slice(2)).toEqual([
      [GENERAL, A, WORK.id, false],
      [GENERAL, B, WORK.id, false],
    ]);
  });

  it("files only the notes that are not in the category yet", async () => {
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { categories: [WORK.id] }),
      row(B, "Projekt", "sky"),
      row(C, "Ideen", "rose"),
    ]);
    await render("hangar");
    await chooseRows("Einkaufen", "Projekt");
    await click(barButton(t("categories.heading")));
    await click(menuItem("Beruf"));
    expect(api.setNoteCategory.mock.calls).toEqual([[GENERAL, B, WORK.id, true]]);
    expect(container.textContent).toContain(
      doneText("selection.done.categoryAdd", 1, { name: "Beruf" }),
    );
  });

  it("files every selected note when one of them is dragged onto a category", async () => {
    await render("hangar");
    await chooseRows("Einkaufen", "Projekt");
    const item = rowButton("Einkaufen").closest("li");
    if (!item) throw new Error("row item missing");
    const target = pill("Beruf");
    Reflect.set(
      document,
      "elementFromPoint",
      vi.fn((): Element => target),
    );
    const pointer = (type: string, x: number, on: EventTarget = window) =>
      act(async () => {
        on.dispatchEvent(
          new PointerEvent(type, {
            bubbles: true,
            pointerId: 1,
            pointerType: "mouse",
            button: 0,
            clientX: x,
            clientY: 10,
          }),
        );
        await Promise.resolve();
      });
    await pointer("pointerdown", 10, item);
    await pointer("pointermove", 60);
    // The ghost says how many travel with it.
    expect(container.ownerDocument.querySelector(".drag-ghost-more")?.textContent).toBe("+1");
    await pointer("pointerup", 60);
    await settle();
    expect(api.setNoteCategory.mock.calls).toEqual([
      [GENERAL, A, WORK.id, true],
      [GENERAL, B, WORK.id, true],
    ]);
    expect(container.textContent).toContain(
      doneText("selection.done.categoryAdd", 2, { name: "Beruf" }),
    );
    Reflect.deleteProperty(document, "elementFromPoint");
  });

  it("files only the dragged note when it is not part of the selection", async () => {
    await render("hangar");
    await chooseRows("Einkaufen", "Projekt");
    const item = rowButton("Ideen").closest("li");
    if (!item) throw new Error("row item missing");
    const target = pill("Beruf");
    Reflect.set(
      document,
      "elementFromPoint",
      vi.fn((): Element => target),
    );
    const pointer = (type: string, x: number, on: EventTarget = window) =>
      act(async () => {
        on.dispatchEvent(
          new PointerEvent(type, {
            bubbles: true,
            pointerId: 1,
            pointerType: "mouse",
            button: 0,
            clientX: x,
            clientY: 10,
          }),
        );
        await Promise.resolve();
      });
    await pointer("pointerdown", 10, item);
    await pointer("pointermove", 60);
    await pointer("pointerup", 60);
    await settle();
    expect(api.setNoteCategory.mock.calls).toEqual([[GENERAL, C, WORK.id, true]]);
    Reflect.deleteProperty(document, "elementFromPoint");
  });

  /** Drags the row named `name` by the mouse onto the category pill named `category`. */
  async function dragOnto(name: string, category: string) {
    const item = rowButton(name).closest("li");
    if (!item) throw new Error("row item missing");
    const target = pill(category);
    Reflect.set(
      document,
      "elementFromPoint",
      vi.fn((): Element => target),
    );
    const pointer = (type: string, x: number, on: EventTarget = window) =>
      act(async () => {
        on.dispatchEvent(
          new PointerEvent(type, {
            bubbles: true,
            pointerId: 1,
            pointerType: "mouse",
            button: 0,
            clientX: x,
            clientY: 10,
          }),
        );
        await Promise.resolve();
      });
    await pointer("pointerdown", 10, item);
    await pointer("pointermove", 60);
    await pointer("pointerup", 60);
    await settle();
    Reflect.deleteProperty(document, "elementFromPoint");
  }

  it("says so honestly when every dragged note is in the category already", async () => {
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { categories: [WORK.id] }),
      row(B, "Projekt", "sky", { categories: [WORK.id] }),
      row(C, "Ideen", "rose"),
    ]);
    await render("hangar");
    await chooseRows("Einkaufen", "Projekt");
    await dragOnto("Einkaufen", "Beruf");
    expect(api.setNoteCategory).not.toHaveBeenCalled();
    expect(container.textContent).toContain(t("selection.alreadyIn", { name: "Beruf" }));
    expect(container.textContent).not.toContain(
      doneText("selection.done.categoryAdd", 2, { name: "Beruf" }),
    );
  });

  it("counts only the notes a drag really added", async () => {
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { categories: [WORK.id] }),
      row(B, "Projekt", "sky"),
      row(C, "Ideen", "rose"),
    ]);
    await render("hangar");
    await chooseRows("Einkaufen", "Projekt");
    await dragOnto("Einkaufen", "Beruf");
    expect(api.setNoteCategory.mock.calls).toEqual([[GENERAL, B, WORK.id, true]]);
    expect(container.textContent).toContain(
      doneText("selection.done.categoryAdd", 1, { name: "Beruf" }),
    );
  });
});

describe("notes area: printing (ADR 0037)", () => {
  const PLATFORM = currentPlatform();

  /** happy-dom has no print dialog: a stand-in that keeps what the paper would show. */
  function stubPrint() {
    const paper: string[] = [];
    const print = vi.fn(() => {
      paper.push(document.querySelector(".print-sheet")?.textContent ?? "");
    });
    Object.defineProperty(window, "print", { value: print, configurable: true, writable: true });
    return { print, paper };
  }

  function ctrlP(): KeyboardEvent {
    const event = new KeyboardEvent("keydown", {
      key: "p",
      code: "KeyP",
      ctrlKey: PLATFORM !== "mac",
      metaKey: PLATFORM === "mac",
      bubbles: true,
      cancelable: true,
    });
    act(() => {
      window.dispatchEvent(event);
    });
    return event;
  }

  it("prints the open note as the editor shows it with Ctrl+P, without saving it", async () => {
    const { print, paper } = stubPrint();
    await render();
    await click(rowButton("Einkaufen"));
    api.writeNote.mockClear();
    await act(async () => {
      editor.options?.onChange("Einkaufen\n- [ ] Milch neu");
      await Promise.resolve();
    });
    const event = ctrlP();
    expect(event.defaultPrevented).toBe(true);
    await vi.waitFor(() => {
      expect(print).toHaveBeenCalledTimes(1);
    });
    expect(paper[0]).toContain("Milch neu");
    expect(api.writeNote).not.toHaveBeenCalled();
    // The sheet goes once the dialog closes.
    window.dispatchEvent(new Event("afterprint"));
    expect(document.querySelector(".print-sheet")).toBeNull();
  });

  it("prints nothing while a modal dialog is open over the note", async () => {
    const { print } = stubPrint();
    await render();
    await click(rowButton("Einkaufen"));
    await openAppMenu(t("menu.help"));
    await click(appMenuItem(t("menu.keys")));
    const dialog = container.querySelector<HTMLDialogElement>("dialog.keys-dialog");
    if (!dialog) throw new Error("shortcuts dialog missing");
    // The dialog shows modally in the app; the test's DOM may not, so it is marked open here.
    dialog.setAttribute("open", "");
    const event = ctrlP();
    expect(event.defaultPrevented).toBe(true);
    // Long enough for the sheet's module to load, had the key printed.
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 100));
    });
    await settle();
    expect(print).not.toHaveBeenCalled();
    // Closed again, the key prints the note.
    dialog.removeAttribute("open");
    ctrlP();
    await vi.waitFor(() => {
      expect(print).toHaveBeenCalledTimes(1);
    });
    window.dispatchEvent(new Event("afterprint"));
  });

  it("keeps the WebView's print away while no note is open", async () => {
    const { print } = stubPrint();
    await render();
    const event = ctrlP();
    expect(event.defaultPrevented).toBe(true);
    await settle();
    expect(print).not.toHaveBeenCalled();
  });

  it("prints a note from its row's menu as it is saved", async () => {
    const { print, paper } = stubPrint();
    api.readNote.mockImplementation((_folder: unknown, id: string) =>
      Promise.resolve(
        opened(id, id === A ? "Einkaufen" : "Projekt", {
          text: id === A ? "Einkaufen\nText" : "Projekt\nmarker-saved-4b1",
        }),
      ),
    );
    await render();
    const item = rowButton("Projekt").closest("li");
    if (!item) throw new Error("row missing");
    await act(async () => {
      item.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      await Promise.resolve();
    });
    const entry = Array.from(document.querySelectorAll<HTMLButtonElement>(".menu-item")).find(
      (each) => each.textContent.startsWith(t("notes.print")),
    );
    if (!entry) throw new Error("Print missing");
    // Not the open note: Ctrl+P would print another one, so this entry names no key.
    expect(entry.textContent).toBe(t("notes.print"));
    await click(entry);
    await vi.waitFor(() => {
      expect(print).toHaveBeenCalledTimes(1);
    });
    expect(api.readNote).toHaveBeenCalledWith(GENERAL, B);
    expect(paper[0]).toContain("marker-saved-4b1");
    window.dispatchEvent(new Event("afterprint"));
  });

  it("prints the note a sticky note asks for", async () => {
    const { print, paper } = stubPrint();
    api.takeHubRequests.mockResolvedValue([{ kind: "print", folder: null, id: B }]);
    await render();
    await vi.waitFor(() => {
      expect(print).toHaveBeenCalledTimes(1);
    });
    expect(api.readNote).toHaveBeenCalledWith(GENERAL, B);
    expect(paper[0]).toContain("Text");
    window.dispatchEvent(new Event("afterprint"));
  });
});

describe("notes area: images (ADR 0038)", () => {
  const path = `assets/${"a".repeat(64)}.png`;

  it("fills the preview from the note's own folder", async () => {
    api.readNote.mockResolvedValue({ ...opened(A, "Einkaufen"), text: `![Liste](${path})` });
    api.readNoteImage.mockResolvedValue({ mime: "image/png", data: "AAAA" });
    await render();
    await click(rowButton("Einkaufen"));
    await click(button(t("notes.preview")));
    await vi.waitFor(() => {
      expect(container.querySelector(".note-preview img")?.getAttribute("alt")).toBe("Liste");
    });
    expect(api.readNoteImage).toHaveBeenCalledWith(expect.objectContaining({ path: null }), path);
  });

  it("says why an image was not pasted", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    act(() => {
      editor.options?.images?.onFailed("image-type");
    });
    expect(container.textContent).toContain(t("image.type"));
  });
});

describe("notes area: the menu of the settings", () => {
  const panel = () => container.querySelector('[role="tabpanel"]');

  it("shows one section at a time, named by its tab", async () => {
    await render("hangar");
    await click(navItem(t("notes.settings")));
    expect(settingsTab("general").getAttribute("aria-selected")).toBe("true");
    expect(panel()?.textContent).toContain(t("settings.language"));
    await click(settingsTab("colors"));
    expect(panel()?.textContent).toContain(t("settings.newNoteColor"));
    expect(panel()?.textContent).not.toContain(t("settings.language"));
    expect(panel()?.getAttribute("aria-labelledby")).toBe(settingsTab("colors").id);
    expect(settingsTab("colors").getAttribute("aria-controls")).toBe(panel()?.id);
  });

  it("moves with the arrow keys, the focus with the choice", async () => {
    await render("hangar");
    await click(navItem(t("notes.settings")));
    settingsTab("general").focus();
    await press(settingsTab("general"), "ArrowDown");
    expect(document.activeElement).toBe(settingsTab("appearance"));
    expect(settingsTab("appearance").tabIndex).toBe(0);
    expect(settingsTab("general").tabIndex).toBe(-1);
    expect(panel()?.textContent).toContain(t("settings.theme"));
  });

  it("saves the lines of a note in the list", async () => {
    await render("hangar");
    await openSettings("appearance");
    const three = container.querySelector<HTMLInputElement>('input[name="listLines"][value="3"]');
    await click(three ?? container);
    expect(api.setSettings).toHaveBeenCalledWith(expect.objectContaining({ listLines: 3 }));
  });
});

describe("notes area: how much of an open note is colored (ADR 0057)", () => {
  const style = (selector: string) =>
    container.querySelector(selector)?.getAttribute("style") ?? "";

  it("colors the head and the edge alone unless the whole note is chosen", async () => {
    await render("hangar");
    await click(container.querySelector(".note-row") ?? container);
    expect(style(".hangar-head")).toContain("--note-bg");
    expect(style(".hangar-editor")).toContain("--note-edge");
    expect(style(".hangar-editor")).not.toContain("--note-bg");
    expect(style(".cursor-footer")).toBe("");
    expect(style(".note-chat-tone")).toBe("");
  });

  it("colors all of it when the whole note is chosen", async () => {
    stored = { noteTint: "full" };
    await render("hangar");
    await click(container.querySelector(".note-row") ?? container);
    for (const place of [".hangar-editor", ".hangar-head", ".cursor-footer", ".note-chat-tone"]) {
      expect(style(place), place).toContain("--note-bg");
    }
  });

  it("keeps the sheet of the paper look in its whole color, and offers no choice there", async () => {
    await render("paper");
    await click(container.querySelector(".card-open") ?? container);
    expect(style(".paper-sheet")).toContain("--note-bg");
    await openSettings("appearance");
    expect(container.querySelector('input[name="noteTint"]')).toBeNull();
  });

  it("saves the choice, and the line numbers' beside it", async () => {
    await render("hangar");
    await openSettings("appearance");
    const calm = container.querySelector<HTMLInputElement>('input[name="noteTint"][value="calm"]');
    expect(calm?.checked).toBe(true);
    await click(container.querySelector('input[name="noteTint"][value="full"]') ?? container);
    expect(api.setSettings).toHaveBeenCalledWith(expect.objectContaining({ noteTint: "full" }));
    const numbers = container.querySelector<HTMLInputElement>('input[name="lineNumbers"]');
    expect(numbers?.checked).toBe(false);
    await click(numbers ?? container);
    expect(numbers?.checked).toBe(true);
    expect(localStorage.getItem("hangar-note.area.lineNumbers")).toBe("1");
  });
});

describe("notes area: the lines of a note in the list", () => {
  const TEXT = "Einkaufen\n- [ ] Milch\n- [ ] Brot\n- [ ] Eier";
  const shown = () =>
    [...rowButton("Einkaufen").querySelectorAll(".note-row-excerpt")].map((el) => el.textContent);

  it.each([
    [undefined, ["Milch · Brot · Eier"]],
    [1, []],
    [3, ["Milch", "Brot"]],
  ] as const)("shows %s", async (listLines, lines) => {
    stored = listLines === undefined ? {} : { listLines };
    api.listNotes.mockResolvedValue([row("a", "Einkaufen", "lemon", { preview: TEXT })]);
    await render("hangar");
    expect(shown()).toEqual(lines);
    expect(rowButton("Einkaufen").querySelector(".note-row-time")).not.toBeNull();
  });
});

describe("notes area: sticky notes as tabs (ADR 0043)", () => {
  it("offers where sticky notes open, a window each unless chosen", async () => {
    await render("hangar");
    await openSettings("notes");
    const radios = Array.from(
      container.querySelectorAll<HTMLInputElement>("input[name='openStickies']"),
    );
    expect(radios.map((radio) => [radio.value, radio.checked])).toEqual([
      ["window", true],
      ["tabs", false],
    ]);
    const [, asTabs] = radios;
    if (!asTabs) throw new Error("no radio for tabs");
    await click(asTabs);
    expect(api.setSettings).toHaveBeenLastCalledWith(
      expect.objectContaining({ openStickies: "tabs" }),
    );
  });

  it("attaches a note as a tab from its row's menu", async () => {
    await render();
    const item = container.querySelector<HTMLElement>(".note-row");
    if (!item) throw new Error("no note row");
    await act(async () => {
      item.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      await Promise.resolve();
    });
    await settle();
    await click(menuItem(t("notes.attachAsTab")));
    expect(api.attachTab).toHaveBeenCalledTimes(1);
    expect(api.toDesktop).not.toHaveBeenCalled();
  });
});

describe("notes area and dictation", () => {
  const words = { kind: "text", id: 1, text: " gesagt" } as const;

  async function openFirst() {
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint"), row(B, "Zweite", "mint")]);
    api.readNote.mockImplementation((_folder: unknown, id: string) =>
      Promise.resolve(opened(id, id === A ? "Einkaufen" : "Zweite", { text: "Text" })),
    );
    await render();
    await click(rowButton("Einkaufen"));
  }

  it("lists the dictation key among the shortcuts only while dictation is on", async () => {
    await render();
    await openAppMenu(t("menu.help"));
    await click(appMenuItem(t("menu.keys")));
    const listed = () =>
      Array.from(container.querySelectorAll(".keys-dialog .keys-list > div"))
        .filter((entry) => entry.querySelector("dd")?.textContent === t("dictation.button"))
        .map((entry) => entry.querySelector("kbd")?.textContent);
    const turn = (enabled: boolean) => {
      act(() => {
        dictation.setPrefs({ ...DICTATION_OFF, enabled });
      });
    };
    turn(true);
    expect(listed()).toEqual([dictationKeyName(DICTATION_OFF.key, t)]);
    turn(false);
    expect(listed()).toEqual([]);
  });

  it("answers the flush before quitting only once the words are on disk", async () => {
    await openFirst();
    await speak();
    await act(async () => {
      api.handlers.get("flush:hub")?.();
      await Promise.resolve();
    });
    await settle();
    expect(api.noteFlushed).not.toHaveBeenCalled();
    await heard(words);
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, A, "Text gesagt", expect.anything());
    expect(api.noteFlushed).toHaveBeenCalledWith(true);
  });

  it("keeps the words instead of writing them into the note switched to", async () => {
    await openFirst();
    await speak();
    await click(rowButton("Zweite"));
    await heard(words);
    expect(editor.spoken).toEqual([]);
    expect(dictation.get().kept).toBe(words.text);
  });

  it("puts a note on the desktop only once the words are in it", async () => {
    await openFirst();
    await speak();
    await click(button(t("notes.toDesktop")));
    expect(api.toDesktop).not.toHaveBeenCalled();
    await heard(words);
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, A, "Text gesagt", expect.anything());
    expect(api.toDesktop).toHaveBeenCalledWith(GENERAL, A);
  });

  it("writes into a new note that got its identity while the words were spoken", async () => {
    api.createNote.mockResolvedValue(opened(A, "Notiz 1", { autoTitled: true, text: "" }));
    await render();
    await click(button(t("notes.new")));
    await speak();
    await type("Neu");
    expect(api.createNote).toHaveBeenCalled();
    await heard(words);
    expect(editor.spoken).toHaveLength(1);
    expect(dictation.get().kept).toBeNull();
  });
});

describe("notes area: a question of the chat that waits", () => {
  it("stays in sight when the notes become read only", async () => {
    api.hangarInstalled.mockResolvedValue(true);
    await render("hangar");
    await click(rowButton("Einkaufen"));
    await click(button(t("chat.title")));
    await askChat(container, act);
    expect(container.querySelector(".note-chat .chat-consent")).not.toBeNull();
    api.getStatus.mockResolvedValue(readOnly);
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
      await Promise.resolve();
    });
    await settle();
    expect(container.querySelector(".ro-chip")).not.toBeNull();
    expect(container.querySelector(".note-chat .chat-consent")).not.toBeNull();
  });
});

describe("notes area: the look while a locked note is open (ADR 0053)", () => {
  afterEach(() => {
    lockedNotes.backend = null;
  });

  /** A locked note open in the look Hangar, in a window that takes a saved look over. */
  async function openLocked() {
    const backend = fakeBackend();
    lockedNotes.backend = backend;
    api.setSettings.mockImplementation((saved: NonNullable<AppSettings["settings"]>) =>
      Promise.resolve(saved),
    );
    const applySaved: AppSettings["applySaved"] = (saved) => {
      app = { ...app, look: saved.look, settings: { ...saved, autostart: false } };
      root.render(
        <I18nContext.Provider value={t}>
          <NotesArea app={app} />
        </I18nContext.Provider>,
      );
    };
    await render("hangar", { applySaved });
    await click(navItem(t("locked.title")));
    await settle();
    const first = container.querySelector<HTMLElement>(".locked-list .note-row");
    if (!first) throw new Error("no locked note");
    await click(first);
    await settle();
    expect(container.querySelector(".locked-note.hangar-editor")).not.toBeNull();
    return backend;
  }
  it("is searched from the app menu while it is open", async () => {
    await openLocked();
    editor.found = [];
    await openAppMenu(t("menu.edit"));
    await click(appMenuItem(t("find.menu")));
    expect(editor.found.map(({ action }) => action)).toEqual(["find"]);
    expect(editor.found[0]?.parent.closest(".locked-note")).not.toBeNull();
    await click(navItem(t("note.allNotes")));
    await settle();
    await openAppMenu(t("menu.edit"));
    expect(appMenuItem(t("find.menu")).disabled).toBe(true);
  });

  const ways: [string, () => Promise<void>][] = [
    [
      "the switch",
      async () => {
        const option = container.querySelector<HTMLElement>('.look-option[data-look="paper"]');
        if (!option) throw new Error("no switch");
        await click(option);
      },
    ],
    [
      "the app menu",
      async () => {
        await openAppMenu(t("menu.view"));
        await click(appMenuItem(t("look.paper")));
      },
    ],
  ];

  it.each(ways)(
    "saves and closes it before %s turns to paper, or keeps the look",
    async (_, way) => {
      const backend = await openLocked();
      backend.lockedClose.mockRejectedValueOnce("not-saved");
      await way();
      await settle();
      expect(backend.lockedClose).toHaveBeenCalledTimes(1);
      expect(api.setSettings).not.toHaveBeenCalled();
      expect(container.querySelector(".locked-note.hangar-editor")).not.toBeNull();

      await way();
      await settle();
      expect(backend.lockedClose).toHaveBeenCalledTimes(2);
      expect(api.setSettings).toHaveBeenCalledTimes(1);
      expect(container.querySelector(".locked-note")).toBeNull();
      expect(container.querySelector(".layout-paper .locked-cards .card")).not.toBeNull();
    },
  );

  it("holds the look too when paper comes from the settings, until the note is closed", async () => {
    const backend = await openLocked();
    backend.lockedClose.mockRejectedValueOnce("not-saved");
    await rerender("paper");
    expect(backend.lockedClose).toHaveBeenCalledTimes(1);
    expect(container.querySelector(".locked-note.hangar-editor")).not.toBeNull();
    expect(container.querySelector(".paper-sheet")).toBeNull();

    // Chosen once more: the settings say paper already, only the note was in the way.
    const [first] = ways;
    await first?.[1]();
    await settle();
    expect(backend.lockedClose).toHaveBeenCalledTimes(2);
    expect(api.setSettings).not.toHaveBeenCalled();
    expect(container.querySelector(".locked-note")).toBeNull();
    expect(container.querySelector(".layout-paper .locked-cards .card")).not.toBeNull();
  });
});

describe("notes area, many notes at once (ADR 0055)", () => {
  const MANY = 120;
  const manyNotes = () => {
    api.listNotes.mockResolvedValue(
      Array.from({ length: MANY }, (_, n) =>
        row(
          `00000000-0000-4000-8000-${n.toString(16).padStart(12, "0")}`,
          `Note ${String(n)}`,
          "mint",
          {
            order: n,
          },
        ),
      ),
    );
  };
  const chooseAll = async () => {
    const first = container.querySelector<HTMLElement>(".note-row");
    if (!first) throw new Error("no row");
    first.focus();
    await press(first, "a", { ...COMMAND_KEY, code: "KeyA" });
  };
  const spoken = () =>
    Array.from(container.querySelectorAll('.list-top [role="status"]'))
      .map((status) => status.textContent)
      .join("|");
  const barText = () => container.querySelector(".selection-count")?.textContent;
  const progressText = (done: number) => t("selection.progress", { done, total: MANY });

  it("sends the notes in calls of fifty", async () => {
    manyNotes();
    await render();
    await chooseAll();
    await click(barButton(t("pin.pin")));
    expect(api.changeNotes.mock.calls.map(([notes, change]) => [notes.length, change])).toEqual([
      [50, { kind: "pin", pinned: true }],
      [50, { kind: "pin", pinned: true }],
      [20, { kind: "pin", pinned: true }],
    ]);
    expect(container.textContent).toContain(doneText("selection.done.pin", MANY));
  });

  it("shows how far a longer action is, and says it without counting every note", async () => {
    manyNotes();
    await render();
    await chooseAll();
    let release: () => void = () => undefined;
    api.changeNotes.mockImplementation((notes: readonly NoteTarget[], change: BulkChange) => {
      const answer = changeOneByOne(notes, change);
      // The second call of the three hangs.
      return api.changeNotes.mock.calls.length === 2
        ? new Promise<unknown[]>((resolve) => {
            release = () => {
              resolve(answer);
            };
          })
        : answer;
    });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      await click(barButton(t("pin.pin")));
      await act(async () => {
        for (let i = 0; i < 300; i++) await Promise.resolve();
      });
      // Not before the action has lasted a moment.
      expect(barText()).toBe(countText(MANY));
      expect(spoken()).not.toContain(progressText(50));
      act(() => {
        vi.advanceTimersByTime(PROGRESS_DELAY_MS);
      });
      expect(barText()).toBe(progressText(50));
      expect(spoken()).toContain(progressText(50));
      await act(async () => {
        release();
        for (let i = 0; i < 300; i++) await Promise.resolve();
      });
      expect(barText()).toBe(countText(MANY));
      expect(spoken()).not.toContain(progressText(50));
    } finally {
      vi.useRealTimers();
    }
  });

  it("draws only the rows a click changes, not every row", async () => {
    threeNotes();
    await render();
    tints.length = 0;
    await clickWith(rowButton("Einkaufen"), COMMAND);
    expect(tints).toEqual(["mint"]);
    // What a row shows still follows: the list loaded again, the look of the app.
    api.listNotes.mockResolvedValue([row(A, "Einkauf", "rose"), row(B, "Projekt", "sky")]);
    await act(async () => {
      api.handlers.get("notes-changed")?.();
      await Promise.resolve();
    });
    await settle();
    expect(rowButton("Einkauf").closest("li")?.classList.contains("selected")).toBe(true);
  });

  it("draws every row anew for another theme and another language", async () => {
    threeNotes();
    await render();
    await clickWith(rowButton("Einkaufen"), COMMAND);
    const rowStyle = () => rowButton("Projekt").closest("li")?.getAttribute("style");
    const light = rowStyle();
    const show = async (next: AppSettings) => {
      app = next;
      await act(async () => {
        root.render(
          <I18nContext.Provider value={next.t}>
            <NotesArea app={next} />
          </I18nContext.Provider>,
        );
        await Promise.resolve();
      });
      await settle();
    };
    await show({ ...app, theme: "dark" });
    expect(rowStyle()).not.toBe(light);
    const english = createTranslator("en");
    await show({ ...app, language: "en", t: english });
    expect(rowButton("Einkaufen").textContent).toContain(english("selection.selected"));
    expect(rowButton("Einkaufen").textContent).not.toContain(t("selection.selected"));
  });
});

describe("notes area: the command search (ADR 0059)", () => {
  beforeEach(() => {
    editor.selected = false;
    editor.formatted = [];
    editor.edits = [];
  });
  afterEach(() => {
    lockedNotes.backend = null;
  });

  const palette = () => container.querySelector<HTMLDialogElement>(".command-palette");
  function field(): HTMLInputElement {
    const found = container.querySelector<HTMLInputElement>(".command-field input");
    if (!found) throw new Error("the command search is closed");
    return found;
  }
  const names = () =>
    Array.from(container.querySelectorAll(".command-label")).map((each) => each.textContent);
  const chosen = () =>
    container.querySelector('.command-row[aria-selected="true"] .command-label')?.textContent;
  const text = () => {
    const found = container.querySelector<HTMLElement>(".note-editor .cm-content");
    if (!found) throw new Error("no editor");
    return found;
  };
  const ctrlK = (at: Element = document.body) => press(at, "k", { code: "KeyK", ctrlKey: true });
  const ctrlShiftP = (at: Element = document.body) =>
    press(at, "P", { code: "KeyP", ctrlKey: true, shiftKey: true });
  async function search(query: string) {
    await act(async () => {
      Reflect.set(HTMLInputElement.prototype, "value", query, field());
      field().dispatchEvent(new Event("input", { bubbles: true }));
      await Promise.resolve();
    });
  }
  /** Chooses with Enter, then waits for the command, which runs after the search is gone. */
  async function enter() {
    await press(field(), "Enter");
    await frames();
  }
  async function openEinkaufen(variant: Variant = "hangar") {
    await render(variant);
    await click(rowButton("Einkaufen"));
  }

  it("opens with Ctrl+K and with Ctrl+Shift+P, and the same keys close it", async () => {
    await render("hangar");
    await ctrlK();
    expect(palette()).not.toBeNull();
    expect(document.activeElement).toBe(field());
    await ctrlK(field());
    expect(palette()).toBeNull();
    await ctrlShiftP();
    expect(palette()).not.toBeNull();
    await ctrlShiftP(field());
    expect(palette()).toBeNull();
  });

  it("leaves the keys of a composition to the input method", async () => {
    await openEinkaufen();
    await ctrlK();
    // WebKit tells the end of the composition before the key that ended it.
    for (const init of [{ isComposing: true }, ENDED_BEFORE]) {
      await press(field(), "Escape", init);
      await press(field(), "Enter", init);
      await frames();
      expect(palette()).not.toBeNull();
    }
    await press(field(), "Escape");
    expect(palette()).toBeNull();
  });

  it("offers each spacing of list and sidebar and saves the chosen one", async () => {
    api.setSettings.mockImplementation((settings) => Promise.resolve(settings));
    await render("hangar");
    for (const [density, key] of [
      ["compact", "settings.densityCompact"],
      ["airy", "settings.densityAiry"],
      ["normal", "settings.densityNormal"],
    ] as const) {
      const name = t("palette.density", { name: t(key) });
      await ctrlK();
      await search(name);
      expect(chosen()).toBe(name);
      await enter();
      expect(api.setSettings).toHaveBeenLastCalledWith(expect.objectContaining({ density }));
    }
  });

  it("finds a symbol for the open note by its name", async () => {
    api.setNoteSymbol.mockResolvedValue("star");
    await openEinkaufen();
    await ctrlK();
    expect(names()).not.toContain(t("palette.symbol", { name: t("symbol.star") }));
    await search(t("symbol.star"));
    expect(chosen()).toBe(t("palette.symbol", { name: t("symbol.star") }));
    await enter();
    expect(api.setNoteSymbol).toHaveBeenCalledWith(GENERAL, A, "star");
    expect(container.querySelector(".note-title .note-symbol")).not.toBeNull();
  });

  it("opens from the menu View, with its key", async () => {
    await render("hangar");
    await openAppMenu(t("menu.view"));
    const item = appMenuItem(t("palette.open"));
    expect(item.querySelector(".menu-hint")?.textContent).toBe("Strg+K");
    await click(item);
    await frames();
    expect(document.activeElement).toBe(field());
    // It does not offer itself.
    expect(names()).not.toContain(t("palette.open"));
  });

  it("leaves Ctrl+K to the link while words are selected in the note", async () => {
    await openEinkaufen();
    text().focus();
    editor.selected = true;
    await ctrlK(text());
    expect(palette()).toBeNull();
    expect(editor.formatted.map(({ format }) => format)).toEqual(["link"]);
    // Ctrl+Shift+P is always the search's, and without a selection Ctrl+K is as well.
    await ctrlShiftP(text());
    expect(palette()).not.toBeNull();
    await press(field(), "Escape");
    editor.selected = false;
    await ctrlK(text());
    expect(palette()).not.toBeNull();
    expect(editor.formatted).toHaveLength(1);
  });

  it("gives the focus back to the text on Escape, and before a command runs", async () => {
    await openEinkaufen();
    text().focus();
    await ctrlK(text());
    await press(field(), "Escape");
    expect(palette()).toBeNull();
    expect(document.activeElement).toBe(text());

    await ctrlK(text());
    await search("fett");
    expect(chosen()).toBe(t("format.bold"));
    await enter();
    expect(palette()).toBeNull();
    expect(document.activeElement).toBe(text());
    expect(editor.formatted.map(({ format }) => format)).toEqual(["bold"]);
  });

  it("puts a table into the note", async () => {
    await openEinkaufen();
    text().focus();
    await ctrlK(text());
    await search("tabelle");
    expect(chosen()).toBe(t("table.insert"));
    await enter();
    expect(editor.formatted.map(({ format }) => format)).toEqual(["table"]);
  });

  it("finds a color by its word and gives it to the note", async () => {
    api.setNoteColor.mockResolvedValue("sky");
    await openEinkaufen();
    await ctrlK();
    await search("blau");
    // "Himmel" is called "Arbeit" here and is still found as a blue.
    expect(names()).toContain(t("palette.color", { name: "Arbeit" }));
    await search("arbeit");
    expect(chosen()).toBe(t("palette.color", { name: "Arbeit" }));
    await enter();
    expect(api.setNoteColor).toHaveBeenCalledWith(expect.anything(), A, "sky");
  });

  it("puts the note on the desktop and prints it with the menus' own handlers", async () => {
    await openEinkaufen();
    await ctrlK();
    await search("drucken");
    expect(names()).toEqual([t("notes.print")]);
    await press(field(), "Escape");
    await ctrlK();
    await search("auf den desktop");
    expect(chosen()).toBe(t("notes.toDesktop"));
    await enter();
    expect(api.toDesktop).toHaveBeenCalledTimes(1);
  });

  it("offers nothing of a note while none is open, and nothing that deletes for good", async () => {
    await render("hangar");
    await click(navItem(t("notes.trash")));
    await ctrlK();
    expect(headings()).toEqual([t("palette.general")]);
    expect(names()).not.toContain(t("notes.delete"));
    expect(names().filter((name) => /endgültig|leeren/i.test(name))).toEqual([]);
    expect(names()).toContain(t("notes.new"));
  });

  it("deletes into the trash only, and never lists that under the last commands", async () => {
    await openEinkaufen();
    await ctrlK();
    await search("löschen");
    expect(chosen()).toBe(t("notes.delete"));
    await enter();
    expect(api.deleteNote).toHaveBeenCalledTimes(1);
    expect(container.querySelector(".notice-text")?.textContent).toContain("Einkaufen");
    await ctrlK();
    expect(container.querySelector(".command-heading")?.textContent).not.toBe(t("palette.recent"));
  });

  it("lists the last commands on top of the empty field", async () => {
    await render("hangar");
    await ctrlK();
    await search("tastenkürzel");
    await enter();
    const close = container.querySelector<HTMLButtonElement>(".keys-head button");
    if (!close) throw new Error("the shortcuts did not open");
    // Not over another dialog.
    await ctrlK();
    expect(palette()).toBeNull();
    await click(close);
    await ctrlK();
    expect(container.querySelector(".command-heading")?.textContent).toBe(t("palette.recent"));
    expect(names()[0]).toBe(t("menu.keys"));
    expect(names().filter((name) => name === t("menu.keys"))).toHaveLength(1);
  });

  it("chooses with the arrows, Home and End, and names the choice to a screen reader", async () => {
    await render("hangar");
    await ctrlK();
    const all = names();
    const told = () => {
      const id = field().getAttribute("aria-activedescendant") ?? "";
      return document.getElementById(id)?.querySelector(".command-label")?.textContent;
    };
    expect(told()).toBe(all[0]);
    await press(field(), "ArrowDown");
    expect(told()).toBe(all[1]);
    await press(field(), "End");
    expect(told()).toBe(all.at(-1));
    await press(field(), "ArrowDown");
    expect(told()).toBe(all[0]);
    await press(field(), "ArrowUp");
    expect(told()).toBe(all.at(-1));
    await press(field(), "Home");
    expect(chosen()).toBe(all[0]);
    // Tab does not leave the search.
    await press(field(), "Tab");
    expect(document.activeElement).toBe(field());
  });

  it("leaves Enter and the arrows to a word being composed", async () => {
    await render("hangar");
    await ctrlK();
    const first = chosen();
    await press(field(), "ArrowDown", { isComposing: true });
    expect(chosen()).toBe(first);
    await press(field(), "Enter", { isComposing: true });
    expect(palette()).not.toBeNull();
  });

  it("says so when nothing fits, and Enter does nothing then", async () => {
    await render("hangar");
    await ctrlK();
    await search("qqq");
    expect(container.querySelector(".command-none")?.textContent).toBe(
      t("palette.none", { query: "qqq" }),
    );
    expect(field().getAttribute("aria-expanded")).toBe("false");
    await press(field(), "Enter");
    expect(palette()).not.toBeNull();
  });

  it("keeps the window's keys away from the notes behind it", async () => {
    withProjects();
    await openEinkaufen();
    const saved = editor.text;
    await ctrlK();
    const before = chosenTabs();
    api.createNote.mockClear();
    await press(field(), "2", { code: "Digit2", ctrlKey: true });
    await press(field(), "N", { code: "KeyN", ctrlKey: true, shiftKey: true });
    await press(field(), "F2");
    await press(field(), "f", { code: "KeyF", ctrlKey: true });
    await press(field(), "b", { code: "KeyB", ctrlKey: true });
    await search("ein Text");
    expect(chosenTabs()).toEqual(before);
    expect(api.createNote).not.toHaveBeenCalled();
    expect(editor.formatted).toEqual([]);
    expect(editor.text).toBe(saved);
    expect(palette()).not.toBeNull();
    expect(document.activeElement).toBe(field());
  });

  const headings = () =>
    Array.from(container.querySelectorAll(".command-heading")).map((each) => each.textContent);
  const noteHeadingOf = (title: string) => t("palette.noteNamed", { title });
  const ids = () =>
    Array.from(container.querySelectorAll(".command-row")).map((each) =>
      each.getAttribute("data-command"),
    );

  it("names the open note, and offers nothing for it while several others are selected", async () => {
    threeNotes();
    await openEinkaufen();
    await clickWith(rowButton("Projekt"), COMMAND);
    await ctrlK();
    // One selected note is no group yet: the heading says which note is meant.
    expect(headings()).toContain(noteHeadingOf("Einkaufen"));
    await press(field(), "Escape");

    await clickWith(rowButton("Ideen"), COMMAND);
    expect(container.querySelector(".selection-bar")).not.toBeNull();
    await ctrlK();
    expect(headings()).toEqual([t("palette.general")]);
    expect(ids()).not.toContain("undo");
    expect(ids()).not.toContain("find");
    await search("löschen");
    expect(names()).not.toContain(t("notes.delete"));
    await enter();
    expect(api.deleteNote).not.toHaveBeenCalled();
  });

  it("closes when several notes get selected behind it", async () => {
    threeNotes();
    await openEinkaufen();
    await clickWith(rowButton("Projekt"), COMMAND);
    await ctrlK();
    await clickWith(rowButton("Ideen"), COMMAND);
    expect(palette()).toBeNull();
  });

  it("closes when another note opens behind it, and does not take the focus back", async () => {
    await openEinkaufen();
    const before = button(t("tray.today"));
    before.focus();
    await ctrlK(before);
    await search("löschen");
    await click(rowButton("Projekt"));
    expect(palette()).toBeNull();
    // What is still being typed presses nothing: a space on that button would.
    expect(document.activeElement).not.toBe(before);
    await frames();
    expect(document.activeElement).not.toBe(before);
    expect(api.deleteNote).not.toHaveBeenCalled();
  });

  it("closes when the open note goes away, and when the view changes", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await ctrlK();
    await click(button(t("notes.backToList")));
    expect(palette()).toBeNull();

    await ctrlK();
    expect(palette()).not.toBeNull();
    await click(navItem(t("notes.trash")));
    expect(palette()).toBeNull();
  });

  it("stays, with its choice, when a draft only becomes a note", async () => {
    await render("hangar");
    await click(button(t("tray.today")));
    await ctrlK();
    const before = chosen();
    expect(ids()).not.toContain("delete");
    await type("Zahnarzt um 10");
    expect(api.createTodayNote).toHaveBeenCalledTimes(1);
    expect(palette()).not.toBeNull();
    expect(ids()).toContain("delete");
    expect(chosen()).toBe(before);
  });

  /** A key as it comes to the page's text; `true` when something held it back. */
  const heldBack = (key: string, repeat: boolean) => {
    const event = new KeyboardEvent("keydown", {
      key,
      code: key,
      repeat,
      bubbles: true,
      cancelable: true,
    });
    text().dispatchEvent(event);
    return event.defaultPrevented;
  };
  const release = (key: string) =>
    window.dispatchEvent(new KeyboardEvent("keyup", { key, code: key }));

  it.each(["Enter", "Escape"])(
    "keeps a held %s out of the note until it is let go",
    async (key) => {
      await openEinkaufen();
      text().focus();
      const close = async () => {
        await ctrlK(text());
        await search("fett");
        await press(field(), key, { code: key });
        expect(palette()).toBeNull();
      };
      await close();
      expect(heldBack(key, true)).toBe(true);
      await frames();
      expect(heldBack(key, true)).toBe(true);
      // Another key is not held back meanwhile.
      expect(heldBack("x", true)).toBe(false);
      release(key);
      expect(heldBack(key, true)).toBe(false);

      // Let go while another window had the keys: nothing stays behind.
      await close();
      window.dispatchEvent(new Event("blur"));
      expect(heldBack(key, true)).toBe(false);
      // Neither does it when the key comes down anew.
      await close();
      expect(heldBack(key, false)).toBe(false);
      expect(heldBack(key, true)).toBe(false);
    },
  );

  it("keeps the focus in the field on a press anywhere else in the box", async () => {
    await render("hangar");
    await ctrlK();
    const pressed = (selector: string) => {
      const target = container.querySelector(selector);
      if (!target) throw new Error(`${selector} missing`);
      const event = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
      target.dispatchEvent(event);
      return event.defaultPrevented;
    };
    for (const part of [".command-heading", ".command-foot", ".command-list", ".command-row"]) {
      expect(pressed(part), part).toBe(true);
    }
    // In the field a press sets the cursor.
    expect(pressed(".command-field input")).toBe(false);
  });

  it("opens with Ctrl+K on the page of a shared note, selected words or not", async () => {
    withProjects();
    const note = {
      id: "5e6f7a8b-0000-4000-8000-000000000001",
      title: "Plan",
      createdAt: 1,
      updatedAt: 2,
      color: "lemon",
    };
    shared.sharedStatus.mockResolvedValue({
      state: "unlocked",
      uncommitted: 0,
      ignored: false,
      unreadable: 0,
      resolved: [],
    });
    shared.sharedList.mockResolvedValue([note]);
    shared.sharedRead.mockResolvedValue({ ...note, text: "Hallo", version: "1".repeat(64) });
    await render("hangar");
    await click(navItem("shop"));
    await click(rowButton("Plan"));
    editor.selected = true;
    await ctrlK(text());
    expect(palette()).not.toBeNull();
    expect(headings()).toEqual([t("palette.general")]);
    expect(editor.formatted).toEqual([]);
  });

  it("opens with Ctrl+K on the page of a locked note, selected words or not", async () => {
    lockedNotes.backend = fakeBackend();
    await render("hangar");
    await click(navItem(t("locked.title")));
    await settle();
    const first = container.querySelector<HTMLElement>(".locked-list .note-row");
    if (!first) throw new Error("no locked note");
    await click(first);
    await settle();
    editor.selected = true;
    await ctrlK(text());
    expect(palette()).not.toBeNull();
    // Neither this note nor the one of the private list behind it is "this note".
    expect(headings()).toEqual([t("palette.general")]);
    expect(names()).not.toContain(t("notes.toDesktop"));
    // Its own search is still found.
    expect(ids()).toContain("find");
    await press(field(), "Escape");
    await ctrlShiftP(text());
    expect(palette()).not.toBeNull();
  });

  it("shows the state of a switch, and the other theme as the way to go", async () => {
    await openEinkaufen("paper");
    await ctrlK();
    const checked = Array.from(container.querySelectorAll('.command-row[aria-checked="true"]')).map(
      (each) => each.getAttribute("data-command"),
    );
    expect(checked).toContain("look:paper");
    expect(checked).toContain("color:lemon");
    expect(names()).toContain(t("nav.darkTheme"));
    expect(names()).not.toContain(t("palette.light"));
  });

  it("names every command once and gives each an icon", async () => {
    withProjects();
    await openEinkaufen();
    await ctrlK();
    const ids = Array.from(container.querySelectorAll(".command-row")).map((each) =>
      each.getAttribute("data-command"),
    );
    expect(new Set(ids).size).toBe(ids.length);
    expect(new Set(names()).size).toBe(names().length);
    expect(container.querySelectorAll(".command-icon:empty")).toHaveLength(0);
  });
});

describe("notes area: groups, order and saved searches (ADR 0061)", () => {
  const headings = () =>
    Array.from(container.querySelectorAll(".note-group-head")).map((each) => each.textContent);
  const WORK = { id: "9a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d", name: "Milch", query: "milch" };

  async function type(value: string) {
    const field = container.querySelector<HTMLInputElement>(".search input");
    if (!field) throw new Error("no search field");
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(field, value);
      field.dispatchEvent(new Event("input", { bubbles: true }));
      await Promise.resolve();
    });
    await settle();
  }

  it("groups the list by date, pinned notes first, and tells each row its group", async () => {
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { updatedAt: Date.now() }),
      row(B, "Projekt", "sky", { updatedAt: 1, pinned: true }),
    ]);
    await render("hangar");
    expect(headings()).toEqual([t("list.pinned"), t("list.today")]);
    const described = rowButton("Einkaufen").getAttribute("aria-describedby") ?? "";
    expect(container.ownerDocument.getElementById(described)?.textContent).toBe(t("list.today"));
  });

  it("moves the focus with the arrow keys across a group heading", async () => {
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { updatedAt: Date.now() }),
      row(B, "Projekt", "sky", { updatedAt: 1, pinned: true }),
    ]);
    await render("hangar");
    await act(async () => {
      rowButton("Projekt").focus();
      rowButton("Projekt").dispatchEvent(
        new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }),
      );
      await Promise.resolve();
    });
    expect(container.ownerDocument.activeElement).toBe(rowButton("Einkaufen"));
  });

  it("sorts by title without date groups and stores the choice", async () => {
    api.listNotes.mockResolvedValue([
      row(B, "Projekt", "sky", { updatedAt: 5 }),
      row(A, "Einkaufen", "mint", { updatedAt: 1 }),
    ]);
    await render("hangar");
    expect(titles()).toEqual(["Projekt", "Einkaufen"]);
    await click(button(`${t("list.sort")}: ${t("list.sortChanged")}`));
    await click(menuItem(t("list.sortTitle")));
    expect(api.setListSort).toHaveBeenCalledWith("title");
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
    expect(headings()).toEqual([t("list.titles")]);
  });

  it("starts with the stored order", async () => {
    stored = { listSort: "title" };
    api.listNotes.mockResolvedValue([
      row(B, "Projekt", "sky", { updatedAt: 5 }),
      row(A, "Einkaufen", "mint", { updatedAt: 1 }),
    ]);
    await render("paper");
    expect(
      Array.from(container.querySelectorAll(".card-open"), (each) => each.textContent),
    ).toEqual(["Einkaufen", "Projekt"]);
    expect(headings()).toEqual([]);
  });

  it("saves the search's text under the proposed name", async () => {
    api.createSavedSearch.mockResolvedValue(WORK);
    await render("hangar");
    expect(container.querySelector(".search-save")).toBeNull();
    expect(container.textContent).not.toContain(t("savedSearch.heading"));
    await type("milch");
    await click(button(t("savedSearch.save")));
    const name = container.querySelector<HTMLInputElement>(".save-search input");
    expect(name?.value).toBe("milch");
    await click(button(t("savedSearch.confirm")));
    expect(api.createSavedSearch).toHaveBeenCalledWith("milch", "milch");
    expect(navItem("Milch").getAttribute("aria-current")).toBe("true");
  });

  it("opens a saved search and deletes it with undo", async () => {
    api.listSavedSearches.mockResolvedValue([WORK]);
    api.restoreSavedSearch.mockResolvedValue(WORK);
    await render("hangar");
    await click(navItem("Milch"));
    expect(container.querySelector<HTMLInputElement>(".search input")?.value).toBe("milch");
    await act(async () => {
      navItem("Milch").dispatchEvent(
        new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
      );
      await Promise.resolve();
    });
    await click(menuItem(t("savedSearch.delete")));
    expect(api.deleteSavedSearch).toHaveBeenCalledWith(WORK.id);
    expect(container.textContent).not.toContain(t("savedSearch.heading"));
    await click(button(t("notes.undo")));
    expect(api.restoreSavedSearch).toHaveBeenCalledWith(WORK.id);
    expect(navItem("Milch")).toBeDefined();
  });

  const searchInput = () => {
    const field = container.querySelector<HTMLInputElement>(".search input");
    if (!field) throw new Error("no search field");
    return field;
  };
  const CAT = { id: "c-work", name: "Beruf", color: "sky" as const };

  /** Both sidebar filters set, so that nothing of "Einkaufen" is shown. */
  async function filterToProject() {
    api.listCategories.mockResolvedValue([CAT]);
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint"),
      row(B, "Projekt", "sky", { categories: [CAT.id] }),
    ]);
    api.listSavedSearches.mockResolvedValue([WORK]);
    await render("hangar");
    await click(navColor("Arbeit"));
    const pill = container.querySelector<HTMLButtonElement>(".nav-pill");
    if (!pill) throw new Error("no category");
    await click(pill);
    expect(titles()).toEqual(["Projekt"]);
  }
  const noFilter = () => {
    expect(container.querySelector('.nav-color[aria-pressed="true"]')).toBeNull();
    expect(container.querySelector('.nav-pill[aria-pressed="true"]')).toBeNull();
  };

  it("clears the color and category filters when a saved search is opened", async () => {
    await filterToProject();
    await click(navItem("Milch"));
    noFilter();
  });

  it("clears the filters too when the search is opened from the command search", async () => {
    await filterToProject();
    await press(document.body, "k", { code: "KeyK", ctrlKey: true });
    const option = container.querySelector<HTMLElement>(`[data-command="search:${WORK.id}"]`);
    if (!option) throw new Error("command missing");
    await click(option);
    await frames();
    expect(searchInput().value).toBe("milch");
    noFilter();
  });

  it("says while naming that only the search text is saved, only with a filter set", async () => {
    await render("hangar");
    await type("e");
    await click(button(t("savedSearch.save")));
    expect(container.textContent).not.toContain(t("savedSearch.textOnly"));
    await click(button(t("savedSearch.cancel")));
    await click(navColor("Arbeit"));
    await click(button(t("savedSearch.save")));
    expect(container.querySelector(".save-search")?.textContent).toContain(
      t("savedSearch.textOnly"),
    );
  });

  it("tells at the field that a name of blanks is none", async () => {
    await render("hangar");
    await type("milch");
    await click(button(t("savedSearch.save")));
    const name = container.querySelector<HTMLInputElement>(".save-search input");
    if (!name) throw new Error("no name field");
    name.value = "   ";
    await click(button(t("savedSearch.confirm")));
    expect(api.createSavedSearch).not.toHaveBeenCalled();
    expect(name.getAttribute("aria-invalid")).toBe("true");
    const told = name.getAttribute("aria-describedby") ?? "";
    expect(container.ownerDocument.getElementById(told)?.textContent).toBe(
      t("savedSearch.invalidName"),
    );
  });

  it("names the search first in the tooltip and keeps direction marks out of it", async () => {
    api.listSavedSearches.mockResolvedValue([{ ...WORK, query: "\u202Emilch\u2066" }]);
    await render("hangar");
    expect(navItem("Milch").title).toBe(`Milch\nmilch\n${t("savedSearch.hint")}`);
  });

  it("turns a tab typed or pasted into the search into a blank", async () => {
    api.createSavedSearch.mockResolvedValue({ ...WORK, query: "a b" });
    await render("hangar");
    await type("a\tb");
    expect(searchInput().value).toBe("a b");
    await click(button(t("savedSearch.save")));
    await click(button(t("savedSearch.confirm")));
    expect(api.createSavedSearch).toHaveBeenCalledWith("a b", "a b");
  });

  it("selects a range with Shift+click across group headings, both ways", async () => {
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { updatedAt: 1, pinned: true }),
      row(B, "Projekt", "sky", { updatedAt: Date.now() }),
      row(C, "Ideen", "rose", { updatedAt: 1 }),
    ]);
    await render("hangar");
    expect(headings()).toHaveLength(3);
    await clickWith(rowButton("Einkaufen"), COMMAND);
    await clickWith(rowButton("Ideen"), { shiftKey: true });
    expect(selectedTitles()).toEqual(["Einkaufen", "Projekt", "Ideen"]);
    await press(rowButton("Ideen"), "Escape");
    await clickWith(rowButton("Ideen"), COMMAND);
    await clickWith(rowButton("Einkaufen"), { shiftKey: true });
    expect(selectedTitles()).toEqual(["Einkaufen", "Projekt", "Ideen"]);
  });

  it("moves a note to yesterday when the day changes while the window is open", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"] });
    try {
      vi.setSystemTime(new Date(2026, 10, 10, 23, 59, 50));
      api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint", { updatedAt: Date.now() })]);
      await render("hangar");
      expect(headings()).toEqual([t("list.today")]);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(30_000);
      });
      expect(headings()).toEqual([t("list.yesterday")]);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe.each(ALL_LOOKS)("notes area, note symbols in the look %s (ADR 0079)", (look) => {
  const marks = () =>
    Array.from(rowButton("Einkaufen").querySelectorAll(".note-symbol"), (mark) =>
      mark.getAttribute("aria-label"),
    );
  const choice = (name: string) => {
    const found = container.ownerDocument.querySelector<HTMLButtonElement>(
      `.popup-menu [data-symbol="${name}"]`,
    );
    if (!found) throw new Error(`no symbol ${name}`);
    return found;
  };

  it("chooses a symbol from the row's menu, by keyboard too, and takes it away", async () => {
    api.setNoteSymbol.mockImplementation((_folder, _id, symbol) =>
      Promise.resolve(typeof symbol === "string" ? symbol : null),
    );
    await render(look);
    expect(marks()).toEqual([]);
    await openRowMenu("Einkaufen");
    await click(menuItem(t("symbol.menu")));
    choice("briefcase").focus();
    await press(choice("briefcase"), "ArrowDown");
    expect(document.activeElement).toBe(choice("home"));
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint", { symbol: "star" })]);
    await click(choice("star"));
    expect(api.setNoteSymbol).toHaveBeenCalledWith(GENERAL, A, "star");
    expect(marks()).toEqual([t("symbol.star")]);
    expect(container.querySelector(".popup-menu")).toBeNull();

    await openRowMenu("Einkaufen");
    await click(menuItem(t("symbol.menu")));
    expect(choice("star").getAttribute("aria-checked")).toBe("true");
    expect(document.activeElement).toBe(choice("star"));
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint")]);
    const none = container.ownerDocument.querySelector<HTMLElement>(".popup-menu .symbol-none");
    if (!none) throw new Error("no entry for no symbol");
    await click(none);
    expect(api.setNoteSymbol).toHaveBeenLastCalledWith(GENERAL, A, null);
    expect(marks()).toEqual([]);
  });

  it("shows no symbol it does not know", async () => {
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint", { symbol: "rocket" })]);
    await render(look);
    expect(marks()).toEqual([]);
  });
});

describe.each(ALL_LOOKS)("notes area, pictures in the look %s (ADR 0080)", (look) => {
  const picture = `assets/${"ab".repeat(32)}.png`;
  const images = () =>
    Array.from(rowButton("Einkaufen").closest("li")?.querySelectorAll("img") ?? []);

  // happy-dom's observer never reports: without one every row counts as in sight.
  beforeEach(() => {
    vi.stubGlobal("IntersectionObserver", undefined);
  });
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("shows the small picture of a note that has one", async () => {
    api.readNoteThumbnail.mockResolvedValue({ mime: "image/png", data: "AAAA" });
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { picture, updatedAt: 10 + ALL_LOOKS.indexOf(look) }),
      row(B, "Projekt", "sky"),
    ]);
    await render(look);
    expect(api.readNoteThumbnail).toHaveBeenCalledTimes(1);
    expect(api.readNoteThumbnail).toHaveBeenCalledWith(GENERAL, A, picture);
    expect(images().map((image) => image.getAttribute("src"))).toEqual([
      "data:image/png;base64,AAAA",
    ]);
    expect(images()[0]?.closest("[aria-hidden]")).not.toBeNull();
  });

  it("leaves the place empty for an image that cannot be read", async () => {
    api.readNoteThumbnail.mockResolvedValue(null);
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint", { picture, updatedAt: 20 + ALL_LOOKS.indexOf(look) }),
    ]);
    await render(look);
    expect(images()).toEqual([]);
  });
});

describe("notes area: ask your notes", () => {
  function askField(): HTMLTextAreaElement {
    const field = container.querySelector<HTMLTextAreaElement>(".ask-page .chat-input");
    if (!field) throw new Error("no question field");
    return field;
  }

  /** A question answered from note A, its passage being the note's third line. */
  async function answered() {
    const { askAnswer, askPreview, askSource } = await import("./askTesting");
    const { chatBackend } = await import("./chatApi");
    vi.mocked(chatBackend.models).mockResolvedValue({
      status: "ok",
      models: [
        {
          id: "here",
          name: "m",
          source: "Ollama",
          provider: "p",
          place: "local",
          network: false,
          target: "t",
          recommended: true,
          efforts: [],
        },
      ],
      complete: true,
      chosen: "here",
      consents: [],
      providers: [],
      efforts: {},
    });
    const source = askSource(1, A, { passages: [{ line: 1, text: "Butter" }] });
    asking.prepare.mockResolvedValue({
      status: "ready",
      ...askPreview(1, false),
      sources: [source],
    });
    asking.start.mockResolvedValue({ status: "started" });
    asking.next.mockResolvedValue(askAnswer("Friday [1]"));
    api.readNote.mockResolvedValue(opened(A, "Einkaufen", { text: "Milch\n\nButter" }));
    await render("hangar");
    await click(navItem(t("ask.title")));
    await act(async () => {
      Reflect.set(HTMLTextAreaElement.prototype, "value", "When is it due?", askField());
      askField().dispatchEvent(new Event("input", { bubbles: true }));
      await Promise.resolve();
    });
    await press(askField(), "Enter");
    await settle();
  }

  const askButtons = () => [...container.querySelectorAll<HTMLButtonElement>(".ask-turn button")];
  const saveButton = () => askButtons().find((each) => each.textContent === t("ask.saveNote"));
  async function save() {
    const button = saveButton();
    if (!button) throw new Error("no button to save the answer");
    await click(button);
  }

  it("opens a source at the line its passage stands on now", async () => {
    await answered();
    const cite = container.querySelector<HTMLElement>(".ask-cite");
    if (!cite) throw new Error("no citation");
    await click(cite);
    expect(api.readNote).toHaveBeenCalledWith({ path: null }, A);
    expect(container.querySelector(".ask-page")).toBeNull();
    expect(editor.revealed).toBe(2);
    await click(navItem(t("ask.title")));
    expect(container.querySelector(".ask-reply")?.textContent).toContain("Friday");
  });

  it("saves an answer as a note named after the question", async () => {
    await answered();
    api.createNote.mockResolvedValue(opened(C, "Antwort", { text: "" }));
    api.writeNote.mockResolvedValue("v2");
    api.renameNote.mockResolvedValue({ title: "When is it due?", updated: 0, skipped: 0 });
    await save();
    expect(api.createNote).toHaveBeenCalledWith({ path: null }, "When is it due?");
    expect(api.writeNote).toHaveBeenCalledWith(
      { path: null },
      C,
      expect.stringContaining("Friday [1]"),
    );
    expect(api.renameNote).toHaveBeenCalledWith({ path: null }, C, "When is it due?", true);
  });

  it("leaves no empty note when the text cannot be written", async () => {
    await answered();
    api.createNote.mockResolvedValue(opened(C, "Antwort", { text: "" }));
    api.writeNote.mockRejectedValue("io");
    api.deleteEmptyNote.mockResolvedValue(true);
    await save();
    expect(api.deleteEmptyNote).toHaveBeenCalledWith({ path: null }, C);
    expect(container.querySelector(".ask-reply")).not.toBeNull();
  });

  it("keeps the answer when no note can be made", async () => {
    await answered();
    api.createNote.mockRejectedValue("io");
    await save();
    expect(api.writeNote).not.toHaveBeenCalled();
    expect(container.querySelector(".ask-reply")).not.toBeNull();
  });

  it("empties the page when a note of it is locked", async () => {
    await answered();
    api.readNote.mockRejectedValue("not-found");
    api.listTrash.mockResolvedValue([]);
    await click(navItem(t("notes.settings")));
    await click(navItem(t("ask.title")));
    await settle();
    expect(container.querySelector(".ask-turn")).toBeNull();
    expect(container.textContent).toContain(t("ask.emptied"));
  });

  it("looks right after a note was locked, before the page is shown again", async () => {
    const { LockedArea } = await import("./lockedArea");
    const connect = vi.spyOn(LockedArea.prototype, "connect");
    await answered();
    const plain = connect.mock.lastCall?.[0];
    api.readNote.mockRejectedValue("not-found");
    api.listTrash.mockResolvedValue([]);
    await act(async () => {
      plain?.onPlainChanged();
      await Promise.resolve();
    });
    await settle();
    expect(container.textContent).toContain(t("ask.emptied"));
    connect.mockRestore();
  });

  it("empties the shown page at once when a note of it is locked elsewhere", async () => {
    await answered();
    api.readNote.mockRejectedValue("not-found");
    api.listTrash.mockResolvedValue([]);
    await act(async () => {
      api.handlers.get("notes-changed")?.();
      await Promise.resolve();
    });
    await settle();
    expect(container.querySelector(".ask-turn")).toBeNull();
    expect(container.textContent).toContain(t("ask.emptied"));
  });

  it("offers no note while nothing can be written", async () => {
    api.getStatus.mockResolvedValue(readOnly);
    await answered();
    expect(saveButton()).toBeUndefined();
  });
});

describe("notes area: focus mode, outline and folding (ADR 0063)", () => {
  const LONG = [
    "# Einkaufen",
    "## Obst",
    ...Array.from({ length: 20 }, (_, at) => `Zeile ${String(at)}`),
    "## Brot",
    ...Array.from({ length: 20 }, (_, at) => `Mehr ${String(at)}`),
  ].join("\n");

  beforeEach(async () => {
    const actual = await vi.importActual<typeof import("./editor")>("./editor");
    editor.real = actual.createNoteEditor;
  });
  afterEach(() => {
    editor.real = null;
    lockedNotes.backend = null;
  });

  const shell = () => container.querySelector(".notes-shell");
  const focused = () => shell()?.hasAttribute("data-focus") === true;
  const leaveButton = () => container.querySelector<HTMLButtonElement>(".focus-leave");
  const outline = () => container.querySelector(".note-outline");
  const items = () =>
    Array.from(container.querySelectorAll<HTMLButtonElement>(".note-outline button"));
  const content = () => {
    const found = container.querySelector<HTMLElement>(".note-editor .cm-content");
    if (!found) throw new Error("no editor");
    return found;
  };
  async function openLong(variant: Variant = "hangar") {
    api.readNote.mockResolvedValueOnce(opened(A, "Einkaufen", { text: LONG }));
    await render(variant);
    await click(rowButton("Einkaufen"));
    await frames();
  }
  async function command(query: string) {
    await pressWindow("k", { code: "KeyK", ctrlKey: true });
    const field = container.querySelector<HTMLInputElement>(".command-field input");
    if (!field) throw new Error("the command search is closed");
    await act(async () => {
      Reflect.set(HTMLInputElement.prototype, "value", query, field);
      field.dispatchEvent(new Event("input", { bubbles: true }));
      await Promise.resolve();
    });
    await press(field, "Enter");
    await frames();
  }

  it.each<Variant>(["hangar", "hangarNarrow", "paper"])(
    "shows the note alone with F11 and everything again with F11, Escape or the button in %s",
    async (variant) => {
      await openLong(variant);
      expect(focused()).toBe(false);
      expect(leaveButton()).toBeNull();
      await pressWindow("F11");
      expect(focused()).toBe(true);
      expect(container.querySelector(".notes-shell > [role=status]")?.textContent).toBe(
        t("focus.on"),
      );
      await pressWindow("F11");
      expect(focused()).toBe(false);

      await pressWindow("F11");
      await press(content(), "Escape");
      expect(focused()).toBe(false);
      // The note is still open, in the paper look too.
      expect(content().textContent).toContain("Obst");

      await pressWindow("F11");
      const button = leaveButton();
      expect(button?.getAttribute("aria-label")).toBe(t("focus.leave"));
      if (button) await click(button);
      expect(focused()).toBe(false);
      expect(document.activeElement).toBe(content());
    },
  );

  it("has nothing to show alone without an open note", async () => {
    await render("hangar");
    await pressWindow("F11");
    expect(focused()).toBe(false);
    await openAppMenu(t("menu.view"));
    expect(appMenuItem(t("focus.mode")).disabled).toBe(true);
  });

  it("leaves Escape to the search in the note first", async () => {
    await openLong();
    await pressWindow("F11");
    await press(content(), "f", { code: "KeyF", ctrlKey: true });
    const field = container.querySelector<HTMLInputElement>(".cm-find input");
    if (!field) throw new Error("no search");
    await press(field, "Escape");
    expect(container.querySelector(".cm-find")).toBeNull();
    expect(focused()).toBe(true);
    await press(content(), "Escape");
    expect(focused()).toBe(false);
  });

  it("leaves an Escape that ends a composition alone, and takes the next one", async () => {
    await openLong();
    await pressWindow("F11");
    await press(content(), "Escape", { isComposing: true });
    expect(focused()).toBe(true);
    await act(async () => {
      content().dispatchEvent(new CompositionEvent("compositionend", { bubbles: true }));
      await Promise.resolve();
    });
    await press(content(), "Escape", ENDED_BEFORE);
    expect(focused()).toBe(true);
    await press(content(), "Escape");
    expect(focused()).toBe(false);
  });

  it("leaves the paper sheet open for an Escape that ends a composition", async () => {
    await openLong("paper");
    await press(content(), "Escape", { isComposing: true });
    await press(content(), "Escape", ENDED_BEFORE);
    await settle();
    expect(container.querySelector(".note-editor .cm-content")).not.toBeNull();
    await press(content(), "Escape");
    await settle();
    expect(container.querySelector(".paper-sheet")).toBeNull();
  });

  it.each<Variant>(["hangar", "hangarNarrow", "paper"])(
    "ends when a level is chosen, however, in %s",
    async (variant) => {
      const reopen = async () => {
        if (container.querySelector(".note-editor .cm-content") === null) {
          await click(rowButton("Einkaufen"));
          await frames();
        }
        await pressWindow("F11");
        expect(focused()).toBe(true);
      };
      await openLong(variant);
      await reopen();
      await command(t("palette.goTo", { name: t("level.private") }));
      expect(focused()).toBe(false);
      await reopen();
      await pressWindow("1", { code: "Digit1", ctrlKey: true });
      await frames();
      expect(focused()).toBe(false);
    },
  );

  it("does nothing behind an open dialog", async () => {
    await openLong();
    await pressWindow("k", { code: "KeyK", ctrlKey: true });
    await pressWindow("F11");
    expect(focused()).toBe(false);
  });

  it("starts from the command search and the menu, and ends when the list is asked for", async () => {
    await openLong();
    await command("fokus");
    expect(focused()).toBe(true);
    await pressWindow("F11");
    await openAppMenu(t("menu.view"));
    const item = appMenuItem(t("focus.mode"));
    expect(item.querySelector(".menu-hint")?.textContent).toBe("F11");
    await click(item);
    expect(focused()).toBe(true);
    // "Offene Aufgaben" is another page: the note is gone and with it the mode.
    await command("offene aufgaben");
    expect(focused()).toBe(false);
  });

  it.each<Variant>(["hangar", "hangarNarrow", "paper"])(
    "says that the text is not saved, in the strip that stays in %s",
    async (variant) => {
      editor.real = null;
      await render(variant);
      await click(rowButton("Einkaufen"));
      await pressWindow("F11");
      await type("Einkaufen\nneu");
      const now = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
      api.writeNote.mockRejectedValue("disk full");
      // Leaving saves first: a cheap way to a failed save.
      await command("offene aufgaben");
      now.mockRestore();
      const strip = leaveButton()?.parentElement;
      expect(strip?.querySelector(":scope > .note-unsaved")?.textContent).toBe(t("notes.unsaved"));
      expect(container.querySelector(".notes-stuck")).not.toBeNull();
    },
  );

  it("lists the headings beside a long note and goes to them", async () => {
    await openLong();
    expect(outline()?.getAttribute("aria-label")).toBe(t("outline.title"));
    expect(items().map((each) => each.textContent)).toEqual(["Einkaufen", "Obst", "Brot"]);
    expect(items().map((each) => each.dataset["depth"])).toEqual(["0", "1", "1"]);
    // One stop for Tab, the arrows go on.
    expect(items().filter((each) => each.tabIndex === 0)).toHaveLength(1);
    items()[0]?.focus();
    const [first, , last] = items();
    if (first) await press(first, "ArrowDown");
    expect(document.activeElement).toBe(items()[1]);
    if (last) await click(last);
    expect(document.activeElement).toBe(content());
  });

  it("needs no outline for a short note", async () => {
    api.readNote.mockResolvedValueOnce(opened(A, "Einkaufen", { text: "# A\n# B\n# C" }));
    await render("hangar");
    await click(rowButton("Einkaufen"));
    expect(outline()).toBeNull();
  });

  it("goes from the task board to the text at the chosen heading", async () => {
    await openLong();
    await openAppMenu(t("menu.view"));
    await click(appMenuItem(t("board.title")));
    await frames();
    expect(container.querySelector(".task-board")).not.toBeNull();
    const last = items().at(-1);
    if (last) await click(last);
    await frames();
    expect(container.querySelector(".task-board")).toBeNull();
    expect(document.activeElement).toBe(content());
    const view = EditorView.findFromDOM(content());
    const head = view?.state.doc.lineAt(view.state.selection.main.head);
    expect(head?.text).toBe("## Brot");
  });

  it("saves what is typed on a card when another note is opened without leaving it", async () => {
    api.readNote.mockResolvedValueOnce(opened(A, "Einkaufen", { text: "- [ ] Milch" }));
    await render("hangar");
    await click(rowButton("Einkaufen"));
    await openAppMenu(t("menu.view"));
    await click(appMenuItem(t("board.title")));
    await frames();
    await click(container.querySelector<HTMLElement>(".board-card-main") ?? container);
    const field = container.querySelector<HTMLInputElement>(".board-field");
    if (!field) throw new Error("no field");
    field.value = "Milch und Brot";
    // A click sent by a script moves no focus, as a shortcut or a reminder does not.
    await click(rowButton("Projekt"));
    await frames();
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, A, "- [ ] Milch und Brot", `v-${A}`);
  });

  it("goes to a heading of the preview, which folds nothing", async () => {
    await openLong();
    const toggle = container.querySelector<HTMLElement>(
      `button[aria-label="${t("notes.preview")}"]`,
    );
    if (!toggle) throw new Error("no preview button");
    await click(toggle);
    // Opening the preview takes the focus to it.
    await frames();
    const last = items()[2];
    if (!last) throw new Error("no outline");
    await click(last);
    expect(document.activeElement?.textContent).toBe("Brot");
    expect(document.activeElement?.tagName).toBe("H2");
  });

  it("finds folding and the headings in the command search", async () => {
    editor.real = null;
    await render("hangar");
    await click(rowButton("Einkaufen"));
    const store = editor.options?.sections?.store;
    if (store === undefined) throw new Error("no outline store");
    const own = { sectionLine: () => 0, revealHeading: vi.fn(), foldSections: vi.fn(() => true) };
    await act(async () => {
      store.attach(own);
      store.set({ entries: [{ line: 7, depth: 0, text: "Brot" }], lines: 9 });
      await Promise.resolve();
    });
    await command("alle abschnitte einklappen");
    expect(own.foldSections).toHaveBeenLastCalledWith("foldAll");
    await command("alle abschnitte aufklappen");
    expect(own.foldSections).toHaveBeenLastCalledWith("openAll");
    await command("gehe zu brot");
    expect(own.revealHeading).toHaveBeenCalledExactlyOnceWith(7);
  });

  it("holds for a locked note too", async () => {
    lockedNotes.backend = fakeBackend();
    await render("hangar");
    await click(navItem(t("locked.title")));
    await settle();
    const first = container.querySelector<HTMLElement>(".locked-list .note-row");
    if (!first) throw new Error("no locked note");
    await pressWindow("F11");
    expect(focused()).toBe(false);
    await click(first);
    await settle();
    await pressWindow("F11");
    expect(focused()).toBe(true);
    expect(leaveButton()).not.toBeNull();
    await press(content(), "f", { code: "KeyF", ctrlKey: true });
    const field = container.querySelector<HTMLInputElement>(".cm-find input");
    if (!field) throw new Error("no search");
    await press(field, "Escape");
    expect(container.querySelector(".cm-find")).toBeNull();
    expect(focused()).toBe(true);
    await press(content(), "Escape");
    expect(focused()).toBe(false);
    expect(container.querySelector(".locked-note")).not.toBeNull();
    // The level's key leads to the notes, and the locked note is closed with the mode.
    await pressWindow("F11");
    expect(focused()).toBe(true);
    await pressWindow("1", { code: "Digit1", ctrlKey: true });
    await settle();
    expect(focused()).toBe(false);
    expect(container.querySelector(".locked-note")).toBeNull();
  });
});

describe("notes area: no text lost on the way out", () => {
  const C = "7a1c2e3f-4b5d-4e6f-8a9b-0c1d2e3f4a5b";

  function paneName() {
    return container.querySelector(".note-pane")?.getAttribute("aria-label");
  }

  async function newNote(text: string) {
    api.createNote.mockRejectedValue("disk full");
    await render();
    await click(button(t("notes.new")));
    await type(text);
  }

  function creates() {
    api.createNote.mockResolvedValue(opened(C, "Notiz 1", { autoTitled: true, text: "" }));
  }

  it("keeps the note on a second click that came before the warning could be seen", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    api.writeNote.mockRejectedValue("disk full");
    const now = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
    await click(rowButton("Projekt"));
    now.mockReturnValue(1_000_300);
    await click(rowButton("Projekt"));
    expect(paneName()).toBe("Einkaufen");
    expect(api.readNote).toHaveBeenCalledTimes(1);
    now.mockReturnValue(1_001_000);
    await click(rowButton("Projekt"));
    expect(paneName()).toBe("Projekt");
    now.mockRestore();
  });

  it("keeps the note on a second click while the first save is still on its way", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    await type("Einkaufen\nneu");
    let refuse: (reason: string) => void = () => undefined;
    api.writeNote.mockImplementationOnce(
      () =>
        new Promise((_resolve, reject) => {
          refuse = reject;
        }),
    );
    api.writeNote.mockRejectedValue("disk full");
    const now = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
    await click(rowButton("Projekt"));
    now.mockReturnValue(1_000_200);
    await click(rowButton("Projekt"));
    now.mockReturnValue(1_002_000);
    await act(async () => {
      refuse("disk full");
      await Promise.resolve();
    });
    await settle();
    expect(paneName()).toBe("Einkaufen");
    expect(api.readNote).toHaveBeenCalledTimes(1);
    now.mockRestore();
  });

  it("warns instead of dropping a new note that cannot be created", async () => {
    await newNote("Nur hier");
    await click(rowButton("Einkaufen"));
    expect(api.readNote).not.toHaveBeenCalled();
    expect(container.querySelector(".notes-stuck")?.textContent).toContain(t("notes.leaveUnsaved"));
    await flushHub();
    expect(api.noteFlushed).toHaveBeenLastCalledWith(false);
  });

  it("creates the new note after all on leaving", async () => {
    await newNote("Nur hier");
    creates();
    await click(rowButton("Einkaufen"));
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, C, "Nur hier", `v-${C}`);
    expect(paneName()).toBe("Einkaufen");
    expect(container.querySelector(".notes-stuck")).toBeNull();
  });

  it("creates the new note after all before quitting", async () => {
    await newNote("Nur hier");
    creates();
    await flushHub();
    expect(api.writeNote).toHaveBeenCalledWith(GENERAL, C, "Nur hier", `v-${C}`);
    expect(api.noteFlushed).toHaveBeenLastCalledWith(true);
  });

  it("leaves a new note that cannot be created on a second try, and forgets it", async () => {
    const now = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
    await newNote("Nur hier");
    await click(rowButton("Einkaufen"));
    now.mockReturnValue(1_005_000);
    await click(rowButton("Einkaufen"));
    expect(paneName()).toBe("Einkaufen");
    creates();
    api.createNote.mockClear();
    await flushHub();
    expect(api.createNote).not.toHaveBeenCalled();
    expect(api.noteFlushed).toHaveBeenLastCalledWith(true);
    now.mockRestore();
  });

  it("lets an empty new note and an untouched template go quietly", async () => {
    await newNote("   ");
    await click(rowButton("Einkaufen"));
    expect(paneName()).toBe("Einkaufen");
    await click(button(t("templates.newFrom")));
    await click(menuItem(t("templates.checklist")));
    await click(rowButton("Projekt"));
    expect(paneName()).toBe("Projekt");
    expect(container.querySelector(".notes-stuck")).toBeNull();
    expect(api.createNote).not.toHaveBeenCalled();
  });

  it("keeps what is typed while the open note is renamed and read again", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    let answer: (note: OpenedNote) => void = () => undefined;
    api.readNote.mockImplementationOnce(
      () =>
        new Promise<OpenedNote>((resolve) => {
          answer = resolve;
        }),
    );
    await click(rowButton("Einkaufen"));
    await press(document.body, "F2");
    const field = container.querySelector<HTMLInputElement>(".note-rename");
    if (!field) throw new Error("rename field missing");
    field.value = "Liste";
    await press(field, "Enter");
    await type("Einkaufen\nneu");
    await act(async () => {
      answer(opened(A, "Einkaufen", { text: "Gelesen" }));
      await Promise.resolve();
    });
    await settle();
    expect(editor.text).not.toBe("Gelesen");
    await flushHub();
    expect(api.writeNote).toHaveBeenLastCalledWith(GENERAL, A, "Einkaufen\nneu", `v-${A}`);
  });

  it("never writes into the renamed note what is typed in the next one", async () => {
    await render();
    await click(rowButton("Einkaufen"));
    let renamed: (value: null) => void = () => undefined;
    api.renameNote.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          renamed = resolve;
        }),
    );
    await press(document.body, "F2");
    const field = container.querySelector<HTMLInputElement>(".note-rename");
    if (!field) throw new Error("rename field missing");
    field.value = "Liste";
    await press(field, "Enter");
    await click(rowButton("Projekt"));
    await act(async () => {
      renamed(null);
      await Promise.resolve();
    });
    await settle();
    await type("Projekt\nneu");
    await flushHub();
    expect(api.writeNote).toHaveBeenLastCalledWith(GENERAL, B, "Projekt\nneu", `v-${B}`);
  });
});

describe.each(ALL_LOOKS)("notes area, show again later in the look %s (ADR 0074)", (look) => {
  it("puts a note away from the row's menu and takes it back with Undo", async () => {
    api.setNoteSnooze.mockResolvedValue(null);
    await render(look);
    await openRowMenu("Projekt");
    await click(menuItem(t("snooze.menu")));
    const tomorrow = container.querySelector<HTMLButtonElement>(".snooze-choice");
    if (!tomorrow) throw new Error("no choice");
    api.listNotes.mockResolvedValue([
      row(A, "Einkaufen", "mint"),
      row(B, "Projekt", "sky", { snooze: { until: "9999-12-31" } }),
    ]);
    await click(tomorrow);
    expect(JSON.stringify(api.setNoteSnooze.mock.calls.at(-1))).toMatch(
      /"until":"\d{4}-\d{2}-\d{2}"/,
    );
    expect(titles()).toEqual(["Einkaufen"]);
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint"), row(B, "Projekt", "sky")]);
    await click(button(t("notes.undo")));
    expect(api.setNoteSnooze).toHaveBeenLastCalledWith(GENERAL, B, null);
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
  });

  it("keeps the note and says so when it cannot be put away", async () => {
    api.setNoteSnooze.mockRejectedValue("read-only");
    await render(look);
    await openRowMenu("Projekt");
    await click(menuItem(t("snooze.menu")));
    const tomorrow = container.querySelector<HTMLButtonElement>(".snooze-choice");
    if (!tomorrow) throw new Error("no choice");
    await click(tomorrow);
    expect(titles()).toEqual(["Einkaufen", "Projekt"]);
    expect(() => button(t("notes.undo"))).toThrow();
  });
});

describe.each(ALL_LOOKS)("notes area, a note put away elsewhere in the look %s", (look) => {
  const back = { until: "2000-01-01" };
  const rows = () => [
    row(A, "Einkaufen", "mint"),
    row(B, "Projekt", "sky", { snooze: back }),
    row(C, "Ideen", "rose", { snooze: back }),
  ];

  beforeEach(() => {
    api.setNoteSnooze.mockResolvedValue(null);
    api.seeNoteSnooze.mockResolvedValue(null);
    api.listNotes.mockResolvedValue(rows());
  });

  it("gets its day back with Undo after the archive (ADR 0074)", async () => {
    await render(look);
    await openRowMenu("Projekt");
    await click(menuItem(t("archive.move")));
    await click(button(t("notes.undo")));
    expect(api.setNoteArchived).toHaveBeenLastCalledWith(GENERAL, B, false);
    expect(api.setNoteSnooze).toHaveBeenCalledWith(GENERAL, B, back);
  });

  it("gets its day back with Undo after several were archived", async () => {
    await render(look);
    await chooseRows("Projekt", "Ideen");
    await click(barButton(t("archive.move")));
    await click(button(t("notes.undo")));
    expect(api.setNoteSnooze).toHaveBeenCalledWith(GENERAL, B, back);
    expect(api.setNoteSnooze).toHaveBeenCalledWith(GENERAL, C, back);
  });

  it("gets the other days back when one cannot be set again", async () => {
    await render(look);
    await chooseRows("Projekt", "Ideen");
    await click(barButton(t("archive.move")));
    api.setNoteSnooze.mockRejectedValueOnce("read-only");
    await click(button(t("notes.undo")));
    expect(api.setNoteSnooze).toHaveBeenCalledTimes(2);
  });

  it("is known when the note is opened from outside the list", async () => {
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint")]);
    api.readNote.mockImplementation((_folder: unknown, id: string) =>
      Promise.resolve(opened(id, "Fern", { snooze: { until: "9999-12-31" } })),
    );
    api.takeHubRequests.mockResolvedValueOnce([{ kind: "openNote", folder: null, id: C }]);
    await render(look);
    await click(button(t("notes.more")));
    expect(menuItem(t("snooze.change"))).toBeDefined();
  });

  it("is marked as seen when a returned one is opened from outside the list", async () => {
    api.listNotes.mockResolvedValue([row(A, "Einkaufen", "mint")]);
    api.readNote.mockImplementation((_folder: unknown, id: string) =>
      Promise.resolve(opened(id, "Fern", { snooze: back })),
    );
    api.takeHubRequests.mockResolvedValueOnce([{ kind: "openNote", folder: null, id: C }]);
    await render(look);
    expect(api.seeNoteSnooze).toHaveBeenCalledWith(GENERAL, C);
  });
});
