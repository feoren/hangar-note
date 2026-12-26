// The one logic of the notes area (ADR 0002 phase 1, ADR 0004): state, saving, leaving, notices,
// errors, menus and keyboard handling exist once here; each layout (HangarLayout,
// HangarNarrowLayout, PaperLayout) only lays out what this hook offers. The flow (quick note that
// exists only once you type, automatic title, saving 500 ms after the last keystroke and on leaving a note, trash
// with undo) follows Hangar's src/NotesPanel.tsx (MIT, same owner).
//
// One editor per note: a note on the desktop is edited in its sticky note; here it shows
// "On the desktop" with "Bring to front" and "Edit here".
//
// Links between notes and the open tasks (ADR 0016): the notes area holds every note's title
// (`noteTitles`) to mark, complete and follow `[[Title]]`; a link without its note offers
// "Create note". The page of open tasks ticks through the backend against the version it read.

import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";

import {
  addNoteFile,
  addNoteImage,
  openNoteFile,
  pickNoteFiles,
  readNoteFile,
  takeScreenClip,
  arrangeStickies,
  copyNote,
  createBranchNote,
  createCategory,
  createLinkedNote,
  createNote,
  createTodayNote,
  deleteCategory,
  deleteEmptyNote,
  deleteNote,
  exportNote,
  findBranchNote,
  findTodayNote,
  fromDesktop,
  getStatus,
  installUpdate,
  isChanged,
  isReadOnly,
  listArchive,
  listCategories,
  listNoteFolders,
  listNotes,
  listTemplates,
  MAX_NOTE_BYTES,
  noteFlushed,
  onFlushRequested,
  onHubRequests,
  onInboxAppended,
  setNoteInbox,
  storageError,
  onNotesChanged,
  onScreenClipFailed,
  moveCategory,
  ignoreLinkTitle,
  noteTitles,
  noteBacklinks,
  projectBranch,
  readNote,
  readNoteImage,
  readNoteImageText,
  imageTextStatus,
  showNoteAlways,
  renameNote,
  restoreCategory,
  restoreNote,
  restoreVersion,
  revealNote,
  revealNotesFolder,
  saveTemplate,
  sendNoteToHangar,
  notesWithOpenTasks,
  searchNotes,
  setCardMode,
  setHubOnTop,
  setLastProject,
  setListSort,
  setNoteArchived,
  setNoteCategory,
  setNoteColor,
  addOwnColor,
  updateOwnColor,
  setNotePinned,
  setSettings,
  setTaskDone,
  takeHubRequests,
  toDesktop,
  attachTab,
  updateCategory,
  utf8Bytes,
  windowReady,
  writeNote,
  type BranchLookup,
  type Category,
  type SavedSearch,
  type FolderInfo,
  type HubRequest,
  type LinkTarget,
  type NoteFolder,
  type NoteRow,
  type ListLines,
  type NoteTint,
  type OpenedNote,
  type ProjectBranch,
  type Status,
  type Template,
  type TodayNote,
} from "./api";
import { APPEND_TRIES, mergeAppend } from "./appendMerge";
import { installLinkPreview } from "./linkPreview";
import { settingsWith, toggledTheme, type AppSettings } from "./appSettings";
import {
  categoryCounts,
  filterByCategories,
  liveChoice,
  movedTo,
  withMembership,
} from "./categories";
import { dragsWith, dropTargetOf, ghostPlace, passedThreshold, type Point } from "./categoryDrag";
import type { CardMode, CardPlace, Direction } from "./cardLayout";
import type { BoardDrag, BoardHandle } from "./CardBoard";
import { copyText } from "./clipboard";
import {
  colorName,
  allColorNames,
  isCustomColor,
  MAX_OWN_COLORS,
  paletteColors,
  type CustomColor,
  swatchColor,
  swatchVariables,
  withColorName,
  type NoteColor,
} from "./colors";
import { createCursorStore } from "./cursorStats";
import { createDeleteGuard } from "./deleteGuard";
import { editorDue, localIso } from "./dueDates";
import { tickAtLine } from "./recur";
import { dictation, useDictationTarget } from "./useDictation";
import { dateHintWords } from "./editorDateHint";
import { createNoteEditor, type EditCommand, type NoteEditor } from "./editor";
import type { TextCommand } from "./editorFormat";
import { editorCalc } from "./editorCalc";
import { formatBarWords } from "./editorFormatBar";
import { foldWords } from "./editorFold";
import { inNote, type PageFind } from "./findKeys";
import { createOutlineStore, editorSections, type NoteSections } from "./outline";
import { errorActionLabel, errorMessage, type ErrorAction, type ErrorMessage } from "./errors";
import type { Passage, Source } from "./askApi";
import { findLine } from "./askRules";
import { captureStamp } from "./format";
import { pluralKey, UNTITLED_TITLES, useT, type MessageKey } from "./i18n";
import { HangarSendDialog } from "./HangarSendDialog";
import { ImportDialog } from "./ImportDialog";
import { useImport } from "./useImport";
import { isWaiting, sessionLabel } from "./hangarSend";
import {
  ArchiveIcon,
  CheckIcon,
  DesktopIcon,
  GearIcon,
  HistoryIcon,
  InboxIcon,
  LockIcon,
  PinIcon,
  SearchIcon,
  SendIcon,
  TemplateIcon,
  PlusIcon,
} from "./icons";
import { hasReminders, writableHere } from "./lockedArea";
import { createLeaveAnyway, leaveStep } from "./leaveAnyway";
import { AREA_LINE_NUMBERS, readLineNumbers, useLineNumbers } from "./lineNumbersChoice";
import { backlinkPlaces, linkable, linkSuggestions, normalizeTitle, resolveLink } from "./links";
import {
  byLastChange,
  cleanTitle,
  colorCounts,
  filterByColors,
  folderId,
  folderName,
  GENERAL_FOLDER,
  isUntitled,
  nextAutoTitle,
  noteKey,
  mergedDraft,
  pinnedFirst,
  sameFolder,
  sameNote,
  typedBase,
  titleFromText,
  type NoteRef,
} from "./notes";
import { introOver, introShown } from "./introState";
import {
  activeProject,
  isProject,
  levelOf,
  LEVELS,
  mixesScopes,
  newNoteFolder,
  scopeFolders,
  withArchived,
  scopeForFolder,
  scopeOfLevel,
  startScope,
  type Level,
  type NotesScope,
} from "./notesScope";
import { clearNotice, noNotices, putNotice, shownNotice, type NoticeSlots } from "./notices";
import { contextKey } from "./selection";
import { sortRows, type ListSort } from "./listGroups";
import { useCardPlaces } from "./useCardPlaces";
import { useSavedSearches } from "./useSavedSearches";
import { useLinkIndex } from "./useLinkIndex";
import type { TaskBoardProps } from "./TaskBoardView";
import { useRestructure } from "./useRestructure";
import { useSelection } from "./useSelection";
import { NoticeSlot, type Notice } from "./NoticeSlot";
import {
  appendCapture,
  checklistProgress,
  noteExcerpt,
  noteLines,
  plainExcerpt,
  toggleTaskAtLine,
  type ChecklistProgress,
} from "./noteText";
import { gatedRead } from "./gatedRead";
import { fileWords } from "./fileCardView";
import { fileScope, type FileRefusal, type FileScope } from "./noteFiles";
import { createImageCache, withoutImages } from "./noteImages";
import type { EditorImageWords } from "./editorImages";
import type { Look } from "./looks";
import type { TaskGroup, TaskItem } from "./openTasks";
import { lookToHold, opensOnlyByChoice } from "./paperSheet";
import { PopupMenu, type MenuItem } from "./PopupMenu";
import { ColorPicker } from "./ColorPicker";
import type { PrintableNote, PrintWords } from "./printNote";
import { rememberSession, resetSession, session } from "./hubSession";
import {
  matchesFilters,
  parseSearch,
  searchVocabulary,
  taskNoteKey,
  type FilterRow,
  type SearchFilters,
} from "./searchFilters";
import { sharedSearch } from "./sharedApi";
import {
  filterShared,
  hitsOfRows,
  folderOfKey,
  parseProjectKey,
  sharedFolderKey,
  type SharedHit,
} from "./sharedNotes";
import { teamCandidates } from "./teamOverview";
import { useLocked } from "./useLocked";
import { useLockedLook } from "./useLockedLook";
import { useSharedNotes } from "./useSharedNotes";
import { useTeamLevel } from "./useTeamLevel";
import {
  branchPlaceholder,
  BUILT_IN_TEMPLATES,
  fillPlaceholders,
  localDay,
  ownTemplates,
  placeholderValues,
  projectPlaceholder,
  templateText,
  todayText,
  todayTitle,
  type TemplateChoice,
} from "./templates";
import { noticeKey, updateNotice, useUpdate } from "./update";
import { hiddenSticky, isHiddenSticky } from "./projectSticky";
import { useHangarInstalled, useHangarWaiting, useHiddenStickies } from "./useHangar";
import { moveDue } from "./moveDue";
import type { TickResult } from "./useTaskList";
import type { RestoreResult } from "./VersionsPage";
import { versionStamp, type VersionRow } from "./versions";
import {
  arrowDirection,
  currentPlatform,
  findShortcutLabel,
  hubShortcutLabel,
  levelShortcutLabel,
  matchFindShortcut,
  matchHubShortcut,
  matchLevelShortcut,
  matchNoteShortcut,
  matchPrintShortcut,
  matchRowShortcut,
  printShortcutLabel,
  type FindAction,
} from "./shortcuts";

const SAVE_DELAY_MS = 500;
/** Word count, progress and preview follow the text after a short pause. */
const STATS_DELAY_MS = 250;
/** How long a copy button of the preview says "Copied" (ADR 0024), as the editor's does. */
const COPIED_MS = 1500;
/** The running "Copied" moment of each copy button in the preview. */
const copiedTimers = new WeakMap<HTMLButtonElement, number>();
const SEARCH_DELAY_MS = 200;
/** The project's branch is read at most this often (ADR 0027). */
const BRANCH_READ_GAP_MS = 1000;
/** "Links to this note" are asked once another note stayed open this long (ADR 0024). */
export const BACKLINKS_DELAY_MS = 200;
const HUB_LABEL = "hub";
export const PLATFORM = currentPlatform();

/** "Note" in every language: a title created in another language also counts as new. */
const UNTITLED_BASES = UNTITLED_TITLES;

// The level, project, filters, previews and open note are remembered while the app runs, also
// across a notes area that closed for real after a while hidden (hubSession.ts).
const previewNotes = session.previews;
const boardNotes = session.boards;

/**
 * Forgets what this run remembered (the level, the chosen project, the colors, the previews), as
 * a new start does. For tests, which render many notes areas in one run.
 */
export function forgetSession(): void {
  resetSession();
}

/** The note in the editor. `id === null`: a new quick note that exists only once you type. */
export interface Current {
  folder: NoteFolder;
  /** The backend's key of the folder (`general` or 32 hex digits), `null` for a new quick note. */
  folderKey: string | null;
  id: string | null;
  title: string;
  autoTitled: boolean;
  onDesktop: boolean;
  /** In the archive (ADR 0032); absent for a note that is not. */
  archived?: boolean;
  color: NoteColor;
  /**
   * The note of this day (`YYYY-MM-DD`, ADR 0015): as a draft it is made as that day's note once
   * you type; left empty it goes, as a quick note does. Absent for every other note.
   */
  today?: string;
  /**
   * The note of this branch of its project (ADR 0027): as a draft it is made as that branch's note
   * once you type; left empty it goes, as a quick note does. Absent for every other note.
   */
  branch?: string;
}

/**
 * What a new draft starts with: a template's text, and for the note of the day its day and title,
 * for the note of a branch the branch and its title.
 */
interface DraftStart {
  text: string;
  today?: { day: string; title: string };
  branch?: ProjectBranch;
}

export interface Stats {
  progress: ChecklistProgress;
  /** Title the note gets on leaving (automatic title), `null` if it keeps its own. */
  autoTitle: string | null;
  /** The title the first line gives (`titleFromText`), `null` without such a line. */
  firstTitle: string | null;
}

export interface Row extends NoteRef {
  /** The backend's key of the folder, as the sync through Hangar Drive names it. */
  folderKey: string;
  title: string;
  updatedAt: number | null;
  color: NoteColor;
  onDesktop: boolean;
  /** The IDs of its categories, in their order (ADR 0011). */
  categories: string[];
  /** Pinned to the top of the list (ADR 0015). */
  pinned: boolean;
  /** In the archive (ADR 0032): only a search hit or the archive's own list has such rows. */
  archived: boolean;
  /** The inbox note (ADR 0068). */
  inbox?: boolean;
  excerpt: string;
  /** The first two lines of the text, for a list with three lines a note. */
  lines: string[];
  progress: ChecklistProgress | null;
  /** Where its card lies on the free board (ADR 0039); `null` for a card in the columns. */
  card: CardPlace | null;
  /** A search hit found in the text of one of its images (ADR 0051). */
  fromImage?: boolean;
  /** The start of the content for a card; `null` for a search hit, which has only its excerpt. */
  preview: string | null;
}

/** The rows of listed notes: pinned ones on top, each group by its last change (ADR 0015). */
function listedRows(listed: readonly NoteRow[]): Row[] {
  return pinnedFirst(
    byLastChange(
      listed.map((row): Row => ({
        folder: { path: row.path },
        folderKey: row.folderKey,
        id: row.id,
        title: row.title,
        updatedAt: row.updatedAt,
        color: row.color,
        onDesktop: row.onDesktop,
        categories: row.categories ?? [],
        pinned: row.pinned ?? false,
        archived: row.archived ?? false,
        inbox: row.inbox ?? false,
        excerpt: noteExcerpt(row.preview, row.title),
        lines: noteLines(row.preview, row.title, 2),
        progress: checklistProgress(row.preview),
        card: row.card ?? null,
        preview: row.preview,
      })),
    ),
  );
}

/** The rows the search's filters let through (ADR 0025); all of them without filters. */
function filteredRows<T>(
  rows: readonly T[],
  filters: SearchFilters | null,
  look: (row: T) => FilterRow,
): T[] {
  return filters === null ? [...rows] : rows.filter((row) => matchesFilters(look(row), filters));
}

/**
 * "shared": the page of one shared project note (ADR 0021, SharedPage.tsx); "sharedVersions" its
 * earlier versions (ADR 0023), on the page the private notes' versions use. "locked": the locked
 * private notes (ADR 0053, LockedPage.tsx).
 */
export type View =
  | "browse"
  | "trash"
  | "archive"
  | "settings"
  | "tasks"
  | "day"
  | "calendar"
  | "ask"
  | "versions"
  | "shared"
  | "sharedVersions"
  | "locked";

/**
 * The open menu: the project tab's project switch ("project"), the open note's "…" with or
 * without its colors ("note", "noteActions"), the open note's colors alone ("noteColor"),
 * a row's color tool, a row's context menu (right click, the menu key or Shift+F10), or the
 * context menu of a color in the sidebar ("navColor": rename it), or of a category in the sidebar
 * ("navCategory": its color, name, place and delete). The selection bar's color and categories
 * ("selectionColor", "selectionCategories", ADR 0033).
 */
export type MenuState =
  | {
      kind:
        | "note"
        | "noteActions"
        | "noteColor"
        | "project"
        | "newFrom"
        | "selectionColor"
        | "selectionCategories"
        | "sort";
      anchor: HTMLElement;
    }
  | { kind: "row" | "rowColor"; anchor: HTMLElement; row: Row; at?: { x: number; y: number } }
  | { kind: "navColor"; anchor: HTMLElement; color: NoteColor; at?: { x: number; y: number } }
  /** The colors of a shared note (ADR 0021), from its row or its page. */
  | {
      kind: "sharedColor";
      anchor: HTMLElement;
      id: string;
      color: NoteColor;
      at?: { x: number; y: number };
    }
  | { kind: "navCategory"; anchor: HTMLElement; id: string; at?: { x: number; y: number } }
  | { kind: "navSearch"; anchor: HTMLElement; id: string; at?: { x: number; y: number } };

export type MenuKind = MenuState["kind"];

/** Where the focus goes back to after the trash, the settings or the open tasks (`data-focus-id`). */
export type ReturnFocus =
  | "trash"
  | "archive"
  | "settings"
  | "tasks"
  | "day"
  | "calendar"
  | "ask"
  | "versions"
  | "shared"
  | "locked";

/** An entry of the sidebar: "All notes" or one project (which the "Project" level then shows). */
export interface ScopeEntry {
  key: string;
  scope: NotesScope;
  /** "main" for All, "project" for a working folder. */
  group: "main" | "project";
  /** The project's folder, `null` for All. */
  path: string | null;
  label: string;
  /** The tooltip: what the entry holds (a project's full path). */
  title: string;
  count: number | undefined;
}

/** One of the three level tabs above the notes. */
export interface LevelTab {
  level: Level;
  label: string;
  /** The tab's own short name ("Project" without its project, which the sidebar names below). */
  short: string;
  /** The tooltip: what the level holds (for "Project" its full path) and its shortcut. */
  title: string;
}

/** The sidebar entry shown as the current place besides the areas. */
export type Place =
  "trash" | "archive" | "settings" | "tasks" | "day" | "calendar" | "ask" | "locked" | null;

function current(note: OpenedNote): Current {
  return {
    folder: { path: note.path },
    folderKey: note.folderKey,
    id: note.id,
    title: note.title,
    autoTitled: note.autoTitled,
    onDesktop: note.onDesktop,
    ...(note.archived === true ? { archived: true } : {}),
    color: note.color,
  };
}

/** The sentence for a new inbox, by why it was made (ADR 0068; `inbox.rs` picks the same). */
const INBOX_NEW = {
  nonechosen: "inbox.newNone",
  archived: "inbox.newArchived",
  full: "inbox.newFull",
} as const;

/** Typed text that waits for its save, against the version it was typed on. */
type PendingSave = { folder: NoteFolder; id: string; text: string; base: string };

/** The color dot of a swatch or the filter as a custom property (styles.css draws the dot). */
export function dotStyle(color: NoteColor): Record<string, string> {
  return { "--dot": swatchColor(color) };
}

export function revealKey(): MessageKey {
  if (PLATFORM === "windows") return "notes.revealExplorer";
  if (PLATFORM === "mac") return "notes.revealFinder";
  return "notes.revealFileManager";
}

export function useNotesArea(app: AppSettings) {
  const t = useT();
  const { theme, language, settings } = app;
  const { ownColors, colorNames } = useMemo(() => {
    const own = settings?.ownColors ?? [];
    return { ownColors: own, colorNames: allColorNames(settings?.colorNames ?? {}, own) };
  }, [settings?.colorNames, settings?.ownColors]);
  const [status, setStatus] = useState<Status | null>(null);
  const [folders, setFolders] = useState<FolderInfo[]>([]);
  const [scope, setScope] = useState<NotesScope | null>(session.scope);
  const [chosen, setChosen] = useState<string | null>(session.chosen);
  const [colors, setColors] = useState<ReadonlySet<NoteColor>>(session.colors);
  const [categories, setCategories] = useState<Category[]>([]);
  /** The person's own templates (ADR 0015), read on start, on focus and after a change. */
  const [templates, setTemplates] = useState<Template[]>([]);
  /**
   * Every note's title for links (ADR 0016), `null` until the first answer: before it no link is
   * marked as missing.
   */
  const [targets, setTargets] = useState<LinkTarget[] | null>(null);
  /**
   * The notes that link to the open note (ADR 0024), with the note they were asked for, so a
   * list asked for another note is never shown under this one.
   */
  const [backlinks, setBacklinks] = useState<{ key: string; notes: LinkTarget[] } | null>(null);
  /** Counts changes from outside, so the page of open tasks loads again. */
  const [outsideChanges, setOutsideChanges] = useState(0);
  const [chosenCategories, setChosenCategories] = useState<ReadonlySet<string>>(session.categories);
  /** The category whose name is edited in place, `"new"` for the field of a new one. */
  const [editingCategory, setEditingCategory] = useState<string | null>(null);
  /**
   * A row dragged onto the categories: where the pointer is and the category under it. `onBoard`: a
   * card moving over the paper look's free board, which shows itself and needs no label (`at` is
   * then where it came onto the board).
   */
  const [drag, setDrag] = useState<{
    row: Row;
    at: Point;
    over: string | null;
    onBoard: boolean;
  } | null>(null);
  const [view, setView] = useState<View>("browse");
  /** The view now, for the steps that leave it after an await (`leaveShared`). */
  const viewRef = useRef(view);
  useEffect(() => {
    viewRef.current = view;
  });
  /** The note whose earlier versions the page shows (ADR 0019). */
  const [versionsOf, setVersionsOf] = useState<NoteRef | null>(null);
  /** The note "Send to Hangar" sends, `null` while its dialog is closed. */
  const [hangarTarget, setHangarTarget] = useState<(NoteRef & { folderKey: string | null }) | null>(
    null,
  );
  const hangar = useHangarInstalled();
  const hangarNotes = useHangarWaiting();
  const hiddenStickies = useHiddenStickies();
  const [pane, setPane] = useState<"list" | "note">("list");
  const [list, setList] = useState<Row[] | null>(null);
  const [query, setQuery] = useState("");
  /** The `listKey` of the folders whose notes are in `list`. */
  const [loadedKey, setLoadedKey] = useState("");
  const [hits, setHits] = useState<{
    query: string;
    rows: Row[];
    /** The notes with an open task (`has:tasks`), as `taskNoteKey` names them; else `null`. */
    withTasks: ReadonlySet<string> | null;
    /** The words the rows were found for: a changed vocabulary makes them stale at once. */
    text: string;
    wantsTasks: boolean;
    /** The task look did not read every note (`has:tasks`). */
    cut: boolean;
  } | null>(null);
  /** The shared notes the same search found (ADR 0021), in projects opened in this run. */
  const [sharedHits, setSharedHits] = useState<{ query: string; rows: SharedHit[] } | null>(null);
  const [note, setNote] = useState<Current | null>(null);
  const [stats, setStats] = useState<Stats>({
    progress: { done: 0, total: 0 },
    autoTitle: null,
    firstTitle: null,
  });
  const [previewHtml, setPreviewHtml] = useState<string | null>(null);
  /** The images of the notes shown here (ADR 0038), each asked for in its note's folder. */
  const [imageCache] = useState(createImageCache);
  const imagesOf = useCallback(
    (folder: NoteFolder) =>
      imageCache.scope(folderId(folder), {
        read: (path) => readNoteImage(folder, path),
        add: (data) => addNoteImage(folder, data),
      }),
    [imageCache],
  );
  const imageWords = useMemo<EditorImageWords>(
    () => ({
      image: t("image.name"),
      unavailable: t("image.unavailable"),
      size: t("image.size"),
      sizeHint: t("image.sizeHint"),
    }),
    [t],
  );
  /** The files attached to the notes shown here (ADR 0065), reached in their note's folder. */
  const [fileScopes] = useState(() => new Map<string, FileScope>());
  const filesOf = useCallback(
    (folder: NoteFolder) => {
      // One per folder, kept: a new one would draw the preview's cards again and lose the focus.
      const key = folderId(folder);
      const kept = fileScopes.get(key);
      if (kept !== undefined) return kept;
      const made = fileScope({
        read: (path) => readNoteFile(folder, path),
        open: (path, wish) => openNoteFile(folder, path, wish),
        add: (name, bytes) => addNoteFile(folder, name, bytes),
        pick: (copying) => pickNoteFiles(folder, copying),
      });
      fileScopes.set(key, made);
      return made;
    },
    [fileScopes],
  );
  const cardWords = useMemo(() => fileWords(t, language), [t, language]);
  /** The language of the sizes on the cards, current after a change of language. */
  const languageRef = useRef(language);
  useEffect(() => {
    languageRef.current = language;
  });
  /** Whether text can be recognized in images here (ADR 0051). */
  const [textOffered] = useState(() =>
    imageTextStatus()
      .then((status) => status !== "unsupported")
      .catch(() => false),
  );
  const [previewTick, setPreviewTick] = useState(0);
  const [renaming, setRenaming] = useState(false);
  const [menu, setMenu] = useState<MenuState | null>(null);
  /** The sidebar color whose name is being edited in place. */
  const [renamingColor, setRenamingColor] = useState<NoteColor | null>(null);
  /**
   * The picker of an own color is open: `pick` gets the color once it is in the palette, `anchor`
   * opened the color menu and gets the focus back.
   */
  const [picking, setPicking] = useState<{
    pick: (color: NoteColor) => void;
    anchor: HTMLElement | null;
  } | null>(null);
  /**
   * The one notice place (notices.ts). "Not saved" there means leaving was refused because the
   * open note is not saved: it warns and offers to copy the text.
   */
  const [notices, setNotices] = useState<NoticeSlots<Notice>>(noNotices);
  const [listFailed, setListFailed] = useState(false);
  /** Typed text waits for its save (the footer says "Saving…" instead of "Saved"). */
  const [dirty, setDirty] = useState(false);
  /** The row that takes the Tab stop of the list (roving tab index); arrows move it. */
  const [focusKey, setFocusKey] = useState<string | null>(null);
  /** The open draft has text that could not become a note (read only): offer to copy it. */
  const [held, setHeld] = useState(false);
  /** The open note's last save failed; it stays open until a save works. */
  const [unsaved, setUnsaved] = useState(false);
  /** The switch as set in this window, until the settings bring the stored state. */
  const [onTopSet, setOnTopSet] = useState<boolean | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const [clickDeletes] = useState(() => createDeleteGuard());
  /**
   * The look as the settings name it, once they were read. A change to a look whose note opens
   * only by choice (paper, paperSheet.ts) keeps the old look drawn (`heldLook`) until the open
   * note is saved and closed, so its sheet never shows by itself, not even for a moment.
   */
  const knownLook = settings === null ? null : app.look;
  const [seenLook, setSeenLook] = useState(knownLook);
  const [heldLook, setHeldLook] = useState<Look | null>(null);
  if (seenLook !== knownLook) {
    setSeenLook(knownLook);
    setHeldLook(lookToHold(seenLook, knownLook, note !== null));
  }
  /** The look the notes area draws. */
  const look = heldLook ?? app.look;
  const lookRef = useRef(look);
  useEffect(() => {
    lookRef.current = look;
  });

  const noteRef = useRef<Current | null>(null);
  const textRef = useRef("");
  /** Saves what was typed into shared notes (ADR 0021); set once a shared note's page opened. */
  const sharedFlush = useRef<() => Promise<boolean>>(() => Promise.resolve(true));
  /**
   * The open shared note's text and the way to leave it without that text (useSharedNotes.tsx);
   * filled once the hook below exists.
   */
  const sharedLeaving = useRef<{ text: () => string; letGo: () => void }>({
    text: () => "",
    letGo: () => undefined,
  });
  /** "Leave anyway" for a shared note's page, apart from the private note's (leaveAnyway.ts). */
  const sharedLeaveAnyway = useRef(createLeaveAnyway());
  /** The warning in the notices is a shared note's that cannot be saved, cleared when it goes. */
  const sharedWarned = useRef(false);
  /**
   * Typed text on its way to its file, with the version it was typed on (`base`, sent as
   * `expected`). It carries that version itself: a reading of the note meanwhile, by whatever
   * path, never makes the save pass over a text that came from outside.
   */
  const pending = useRef<PendingSave | null>(null);
  /**
   * The version the text in the editor rests on: as it was read, or as its last save left it.
   * `text` is that version's text: what an append outside is told apart by (ADR 0068).
   */
  const base = useRef<{ key: string; version: string; text: string } | null>(null);
  /**
   * The note whose file was changed outside (`noteKey`): nothing more is written to it until the
   * person reloads it or leaves it, since every save would be refused the same way.
   */
  const conflict = useRef<string | null>(null);
  /** Saves run one after the other, so each sends the version the one before it brought back. */
  const saving = useRef<Promise<boolean>>(Promise.resolve(true));
  const saveTimer = useRef<number | null>(null);
  const statsTimer = useRef<number | null>(null);
  const creating = useRef<Promise<boolean> | null>(null);
  const generation = useRef(0);
  /** Counts the notes shown, so a dictation knows whether its note is still the open one. */
  const shownNotes = useRef(0);
  /** The same count for what renders: a draft that becomes a note is still the note shown. */
  const [shownCount, setShownCount] = useState(0);
  const editorHost = useRef<HTMLDivElement>(null);
  /** The cursor's numbers for the status line; only the status line renders when they change. */
  const [cursor] = useState(createCursorStore);
  /** The open note's headings, for its outline and the command search (ADR 0063). */
  const [outline] = useState(createOutlineStore);
  /** Everything but the open note is out of sight (ADR 0063); NotesArea.tsx ends it with the note. */
  const [focusMode, setFocusMode] = useState(false);
  const editor = useRef<NoteEditor | null>(null);
  /** The element the editor lives in, to notice when React replaced it. */
  const editorOn = useRef<HTMLElement | null>(null);
  /** The editor had the focus: a new one (another look, back from the trash) takes it over. */
  const editorFocused = useRef(false);
  /** A note was opened to be written in before its editor had an element (paper's sheet). */
  const focusWanted = useRef(false);
  const searchInput = useRef<HTMLInputElement>(null);
  const shown = useRef(false);
  const rows = useRef(new Map<string, HTMLElement>());
  const leaveAnyway = useRef(createLeaveAnyway());
  /** Ticks on cards, one after the other, so two quick ticks never overwrite each other. */
  const taskQueue = useRef<Promise<void>>(Promise.resolve());
  const reloadRef = useRef<() => Promise<void>>(() => Promise.resolve());
  /**
   * An action on selected notes runs (ADR 0033): every command it sends would announce a change,
   * and the notes area would load the list once per note. Held back, they load once at its end.
   */
  const reloadsHeld = useRef(false);
  /** The control the trash or the settings were opened from, to give the focus back to. */
  const returnFocus = useRef<ReturnFocus>("trash");
  /** What the one button of an error does; filled once the actions below exist. */
  const errorActions = useRef<Record<ErrorAction, () => void>>({
    openFolder: () => undefined,
    reload: () => undefined,
    retry: () => undefined,
  });
  /** The notice for a note changed outside; filled once the actions below exist. */
  const changedNotice = useRef<() => Notice>(() => ({ message: "" }));
  /** The titles for links as the editor's callbacks read them (ADR 0016). */
  const targetsRef = useRef<LinkTarget[] | null>(null);
  /** Follows a link; filled once the actions below exist, read by the editor. */
  const followLinkRef = useRef<(title: string) => void>(() => undefined);
  /** Follows a link from a given folder (a sticky note's request); filled below. */
  const followLinkFromRef = useRef<
    (title: string, from: NoteFolder, byPerson: boolean) => Promise<void>
  >(() => Promise.resolve());
  /** Shows a note's earlier versions (a sticky note's request); filled below. */
  const openVersionsRef = useRef<(ref: NoteRef) => void>(() => undefined);
  const openTasksPageRef = useRef<() => void>(() => undefined);
  /** Prints a note (a sticky note's request, ADR 0037); filled below. */
  const printRef = useRef<(ref: NoteRef) => void>(() => undefined);
  /** Prints the open note (Ctrl+P); `null` while none is shown. Filled below. */
  const printOpenRef = useRef<(() => void) | null>(null);
  const findOpenRef = useRef<((action: FindAction) => void) | null>(null);
  /** The search of a shared or a locked note, while the page of one shows it. */
  const [pageFind, setPageFind] = useState<PageFind | null>(null);
  /** Opens a shared note once its project shows (`open --shared`); filled below. */
  const openSharedRef = useRef<(folderKey: string, id: string) => void>(() => undefined);
  /** The translation the editor's link tooltips use, current after a change of language. */
  const tRef = useRef(t);
  /** A line to show once the note opened from the open tasks is in the editor. */
  const pendingLine = useRef<{ key: string; line: number } | null>(null);

  const writable = status?.access.state === "writable";
  const writableRef = useRef(writable);
  useEffect(() => {
    writableRef.current = writable;
  });
  /** The folder Hangar Note was opened for (`--folder`), `null` without one. */
  const opened = status?.project ?? null;
  const project = activeProject({
    chosen,
    opened,
    last: settings?.lastProject ?? null,
    folders,
  });
  const privateCount =
    folders.length === 0 ? undefined : (folders.find((info) => info.path === null)?.noteCount ?? 0);
  const shownScope = scope ?? startScope(opened, privateCount, project);
  const listFolders = scopeFolders(shownScope, project, folders);
  // General and "no folder at all" (a level without notes here) must not share a key.
  const listKey = listFolders
    .map((folder) => (folder.path === null ? "general" : `path:${folder.path}`))
    .join("|");
  /** Where "New note" writes; `null` where nothing can be written (Team, or no project). */
  const newFolder = newNoteFolder(shownScope, project);
  const canCreate = writable && newFolder !== null;
  /** The introduction was skipped or is over, until the settings say so too. */
  const [introEnded, setIntroEnded] = useState(false);
  const mixed = mixesScopes(shownScope);
  const level = levelOf(shownScope);
  const general = t("notes.general");
  const viewKey = note?.id == null || note.onDesktop ? null : noteKey({ ...note, id: note.id });
  const previewShown = viewKey !== null && previewNotes.has(viewKey);
  const boardShown = viewKey !== null && boardNotes.has(viewKey);
  /** The editor is out of sight: the preview or the task board (ADR 0077) is shown instead. */
  const preview = previewShown || boardShown;
  const [boardText, setBoardText] = useState("");

  const openFolder = note?.id == null ? undefined : note.folder.path;
  const openId = note?.id ?? null;
  useEffect(() => {
    session.scope = scope;
    session.chosen = chosen;
    session.colors = colors;
    session.categories = chosenCategories;
    session.note =
      openId === null || openFolder === undefined
        ? null
        : {
            folder: { path: openFolder },
            id: openId,
          };
    rememberSession();
  }, [scope, chosen, colors, chosenCategories, openFolder, openId]);

  /** The project last sent to `settings.json`, so the same one is not written again. */
  const rememberedProject = useRef<string | null | undefined>(undefined);
  /**
   * The project the "Project" level shows, remembered for the next start without a folder. A
   * backend that does not know the setting yet (before a restart) answers an error: the choice
   * still holds while the app runs, and nothing needs saying.
   */
  const rememberProject = useCallback(
    (path: string) => {
      const known = rememberedProject.current ?? settings?.lastProject ?? null;
      if (known === path) return;
      rememberedProject.current = path;
      void setLastProject(path).catch(() => null);
    },
    [settings?.lastProject],
  );
  const foldersRef = useRef(listFolders);
  useEffect(() => {
    foldersRef.current = listFolders;
  });

  /**
   * The search's words (ADR 0025): the text the backend searches for, and the filters that narrow
   * what it finds. `in:` knows the projects the notes folder knows, as the sidebar names them.
   */
  const projectNames = [
    ...folders.flatMap((info) => (info.path === null ? [] : [info.name ?? folderName(info.path)])),
    ...[opened, project?.path ?? null].flatMap((path) => (path === null ? [] : [folderName(path)])),
  ];
  /** The names the filter suggestions complete (ADR 0025). */
  const filterNames = { categories: categories.map((each) => each.name), projects: projectNames };
  const searched = parseSearch(query, searchVocabulary(t, colorNames, projectNames, categories));
  const searchText = searched.text.trim();
  /** The search holds `has:tasks`: the backend tells which notes have an open task. */
  const wantsTasks = searched.filters?.hasTasks === true;
  const projectPath = project?.path ?? null;

  /**
   * The branch the project has checked out (ADR 0027), with the project it was read for: read anew
   * when the project changes and whenever the window gets the focus, since a branch is switched
   * in a terminal or in Hangar, never here. An older backend answers nothing, so no branch.
   */
  const [branchRead, setBranchRead] = useState<{
    path: string;
    branch: ProjectBranch | null;
  } | null>(null);
  useEffect(() => {
    if (projectPath === null) return;
    const path = projectPath;
    let live = true;
    // The same answer as before keeps the state as it is: a focus without a branch switch must
    // not render the whole notes area again.
    const keep = (branch: ProjectBranch | null) => {
      if (!live) return;
      setBranchRead((before) =>
        before !== null &&
        before.path === path &&
        before.branch?.branch === branch?.branch &&
        before.branch?.title === branch?.title
          ? before
          : { path, branch },
      );
    };
    // One read at a time and at most one a second: focus events come in bursts, and each read
    // takes a blocking thread in the backend.
    const reads = gatedRead(
      () =>
        projectBranch({ path })
          .then(keep)
          .catch(() => {
            keep(null);
          }),
      BRANCH_READ_GAP_MS,
    );
    reads.request();
    window.addEventListener("focus", reads.request);
    return () => {
      live = false;
      reads.stop();
      window.removeEventListener("focus", reads.request);
    };
  }, [projectPath]);
  /** The branch of the project shown now; an answer for another project counts as none. */
  const branch = branchRead !== null && branchRead.path === projectPath ? branchRead.branch : null;
  /**
   * The branch `folder` has checked out, as far as this window knows: only the project's, as the
   * backend's title of it, whose invisible and direction characters are gone (ADR 0027).
   */
  const branchOfFolder = (folder: NoteFolder): string | null =>
    folder.path !== null && folder.path === projectPath ? (branch?.title ?? null) : null;

  /** A quiet info, e.g. "Deleted" with "Undo"; it goes after a few seconds. */
  const inform = useCallback((notice: Notice) => {
    setNotices((slots) => putNotice(slots, "info", notice));
  }, []);

  /** An error; it stays until it is fixed or dismissed. */
  const report = useCallback((notice: Notice) => {
    setNotices((slots) => putNotice(slots, "error", notice));
  }, []);

  /** The sentence of an error (errors.ts) with its one helpful button. */
  const toNotice = useCallback(
    (message: ErrorMessage, source?: "save"): Notice => {
      const action = message.action;
      return {
        message: t(message.key),
        source,
        action:
          action === null
            ? undefined
            : {
                label: t(errorActionLabel(action)),
                run: () => {
                  errorActions.current[action]();
                },
              },
      };
    },
    [t],
  );

  /** An error from the backend as a plain sentence; "read only" has its own quiet line already. */
  const fail = useCallback(
    (e: unknown) => {
      const message = errorMessage(e, "action");
      if (message === null) {
        void getStatus()
          .then(setStatus)
          .catch(() => null);
        return;
      }
      report(toNotice(message));
    },
    [report, toNotice],
  );

  /** A file that was not opened (ADR 0065): why, with the ways on; a button answers it. */
  const refuseFile = useCallback(
    ({ message, actions }: FileRefusal) => {
      const notice: Notice = { message: t(message) };
      const [first, second] = actions.map((action) => ({
        label: t(action.label),
        run: () => {
          setNotices((slots) => clearNotice(slots, "error", notice));
          action.run();
        },
      }));
      notice.action = first;
      notice.secondAction = second;
      report(notice);
    },
    [report, t],
  );
  /** Large files being copied at the moment (ADR 0065). */
  const [copying, setCopying] = useState(0);
  const startCopying = useCallback(() => {
    setCopying((count) => count + 1);
    return () => {
      setCopying((count) => count - 1);
    };
  }, []);

  // The app's own updates (ADR 0014): an update found is told once, as a quiet info with
  // "Install"; an installation that did not happen as an error with "Try again". Never a dialog,
  // and nothing installs without a click. The notice of an update goes once it is being
  // installed or no longer on offer.
  const updateView = useUpdate();
  const updateSeen = useRef<string | null>(null);
  const updateShown = useRef<Notice | null>(null);
  useEffect(() => {
    const next = updateNotice(updateSeen.current, updateView);
    const key = noticeKey(updateView);
    if (key === updateSeen.current) return;
    updateSeen.current = key;
    const previous = updateShown.current;
    if (previous !== null) {
      updateShown.current = null;
      setNotices((slots) => clearNotice(clearNotice(slots, "info", previous), "error", previous));
    }
    if (next === null) return;
    const install = () => {
      void installUpdate().catch(() => null);
    };
    const notice: Notice = {
      message: t(next.key, { version: next.version }),
      action: {
        label: t(next.kind === "info" ? "update.installShort" : "notes.retry"),
        run: install,
      },
    };
    updateShown.current = notice;
    if (next.kind === "info") inform(notice);
    else report(notice);
  }, [updateView, t, inform, report]);

  /** The first answer about the folder (or its failure) has come: the start level is known. */
  const [statusAsked, setStatusAsked] = useState(false);
  const loadStatus = useCallback(() => {
    void getStatus()
      .then(setStatus)
      .catch(() => null)
      .finally(() => {
        setStatusAsked(true);
      });
  }, []);

  /** The categories as the backend reads them now; an older backend has none. */
  const reloadCategories = useCallback(() => {
    void listCategories()
      .then((list) => {
        setCategories(Array.isArray(list) ? list : []);
      })
      .catch(() => null);
  }, []);

  /** The person's templates as the backend reads them now; an older backend has none. */
  const reloadTemplates = useCallback(() => {
    void listTemplates()
      .then((list) => {
        setTemplates(ownTemplates(list));
      })
      .catch(() => null);
  }, []);

  /** The text a draft began with (a template's, or nothing), to tell what was typed into it. */
  const draftStart = useRef("");
  /** The draft that may not become a note: its note of the day sits on the desktop. */
  const heldDraft = useRef<Current | null>(null);

  const reloadFolders = useCallback(() => {
    void listNoteFolders()
      .then(setFolders)
      .catch(() => null);
  }, []);

  /** Every note's title, for links; an older backend has none and links stay unmarked. */
  const reloadTargets = useCallback(() => {
    void noteTitles()
      .then((list) => {
        const next = Array.isArray(list) ? list : [];
        targetsRef.current = next;
        setTargets(next);
      })
      .catch(() => null);
  }, []);

  useEffect(() => {
    tRef.current = t;
    editor.current?.refreshLinks();
  }, [t, targets]);

  // Words naming another note are offered as links (ADR 0076).
  const linkIndex = useLinkIndex(targets, settings);

  // "Links to this note" (ADR 0024): asked a moment after another note opens and with every list
  // load (the titles are read anew then), never while typing; the backend reads only changed notes.
  const openKey = note?.id == null ? null : noteKey({ folder: note.folder, id: note.id });
  const backlinkFolder = note?.folder;
  const backlinkId = note?.id ?? null;
  useEffect(() => {
    if (openKey === null || backlinkFolder === undefined || backlinkId === null) return;
    let live = true;
    // Asked only once the open note stays a moment: holding an arrow key in the list would
    // otherwise start a scan of every note for each note passed on the way.
    const timer = setTimeout(() => {
      void noteBacklinks(backlinkFolder, backlinkId)
        .then((list) => {
          if (live) setBacklinks({ key: openKey, notes: Array.isArray(list) ? list : [] });
        })
        // An older backend has none: nothing is shown.
        .catch(() => null);
    }, BACKLINKS_DELAY_MS);
    return () => {
      live = false;
      clearTimeout(timer);
    };
    // The folder object changes with every note it is part of; its key names it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openKey, targets]);
  const shownBacklinks =
    backlinks !== null && backlinks.key === openKey && note?.onDesktop !== true
      ? backlinks.notes
      : [];

  const foldersSeen = useRef(folders);
  useEffect(() => {
    foldersSeen.current = folders;
  });
  /** The backend's key of a folder as the folders list names it, `null` before it is known. */
  const keyOfFolder = useCallback((folder: NoteFolder): string | null => {
    if (folder.path === null) return "general";
    return foldersSeen.current.find((info) => info.path === folder.path)?.folderKey ?? null;
  }, []);
  /** The scope a link in the open note is seen from. */
  const linkScope = useCallback((): string | null => {
    const open = noteRef.current;
    if (open === null) return null;
    return open.folderKey ?? keyOfFolder(open.folder);
  }, [keyOfFolder]);

  const computeStats = useCallback((content: string, open: Current | null) => {
    setStats({
      progress: checklistProgress(content),
      autoTitle:
        open === null
          ? null
          : open.id === null && open.autoTitled
            ? nextAutoTitle({ title: "", autoTitled: true }, content, UNTITLED_BASES)
            : nextAutoTitle(open, content, UNTITLED_BASES),
      firstTitle: titleFromText(content),
    });
  }, []);

  // ---- Saving ----------------------------------------------------------------------------------

  const typed = useCallback(() => pending.current, []);
  const hasPending = useCallback(() => pending.current !== null, []);

  /**
   * The refused save's note was only appended to outside (the inbox, ADR 0068): puts both into
   * the editor and the pending save. `false` for every other change.
   */
  const takeAppended = useCallback(
    async (job: PendingSave): Promise<boolean> => {
      const key = noteKey(job);
      const stored = base.current;
      // Only the text the refused save was typed on tells an append apart.
      if (stored?.key !== key || stored.version !== job.base) return false;
      let fresh: OpenedNote;
      try {
        fresh = await readNote(job.folder, job.id);
      } catch (error) {
        // Gone: the refusal stands. A failed reading is a failed save, tried again later.
        if (storageError(error) === "not-found") return false;
        throw error;
      }
      const open = noteRef.current;
      const shown = open?.id != null && noteKey({ folder: open.folder, id: open.id }) === key;
      const waiting = typed();
      const newest = shown
        ? textRef.current
        : waiting !== null && noteKey(waiting) === key
          ? waiting.text
          : job.text;
      const merged = mergeAppend(stored.text, newest, fresh.text);
      if (merged === null) return false;
      base.current = { key, version: fresh.version, text: fresh.text };
      pending.current = { ...job, text: merged, base: fresh.version };
      if (shown) {
        textRef.current = merged;
        editor.current?.update(merged);
        computeStats(merged, open);
        setPreviewTick((tick) => tick + 1);
      }
      return true;
    },
    [computeStats, typed],
  );

  const flushNow = useCallback(async (): Promise<boolean> => {
    const first = pending.current;
    if (!first) return true;
    let job = first;
    const key = noteKey(job);
    // Changed outside: the text stays pending, the notice already says what to do.
    if (conflict.current === key) return false;
    pending.current = null;
    if (utf8Bytes(job.text) > MAX_NOTE_BYTES) {
      pending.current = job;
      setUnsaved(true);
      report({ message: t("notes.tooLarge"), source: "save" });
      return false;
    }
    try {
      let version: string;
      for (let tries = 1; ; tries += 1) {
        try {
          version = await writeNote(job.folder, job.id, job.text, job.base);
          break;
        } catch (e) {
          if (!isChanged(e) || tries >= APPEND_TRIES || !(await takeAppended(job))) throw e;
          const merged = typed();
          if (merged === null) throw e;
          job = merged;
          pending.current = null;
        }
      }
      // What was typed meanwhile, and what is typed next, continues the text just saved.
      if (base.current?.key === key) base.current = { key, version, text: job.text };
      const newer = typed();
      if (newer !== null && noteKey(newer) === key) newer.base = version;
      setUnsaved(false);
      setNotices((slots) => clearNotice(slots, "unsaved"));
      // Typed meanwhile: that text is still on its way. Read through a call, since the await above
      // may have changed it.
      if (!hasPending()) setDirty(false);
      // A save error is fixed once a save works again.
      setNotices((slots) => (slots.error?.source === "save" ? clearNotice(slots, "error") : slots));
      leaveAnyway.current.reset();
      // The row follows the saved text at once; reading every note again after each save would
      // cost more than it shows.
      setList((rows) =>
        rows === null
          ? rows
          : rows.map((row) =>
              sameNote(row, job)
                ? {
                    ...row,
                    excerpt: noteExcerpt(job.text, row.title),
                    lines: noteLines(job.text, row.title, 2),
                    progress: checklistProgress(job.text),
                    preview: job.text,
                    updatedAt: Date.now(),
                  }
                : row,
            ),
      );
      return true;
    } catch (e) {
      // Kept for the next attempt, unless newer text replaced it meanwhile.
      pending.current ??= job;
      setUnsaved(true);
      if (isChanged(e)) {
        conflict.current = key;
        report(changedNotice.current());
        // The row still shows the last save, which the change outside replaced on disk.
        void reloadRef.current();
        return false;
      }
      const message = errorMessage(e, "save");
      if (message === null) fail(e);
      else report(toNotice(message, "save"));
      return false;
    }
  }, [fail, hasPending, report, takeAppended, toNotice, typed, t]);

  const flush = useCallback((): Promise<boolean> => {
    if (saveTimer.current !== null) {
      window.clearTimeout(saveTimer.current);
      saveTimer.current = null;
    }
    const run = saving.current.then(flushNow, flushNow);
    saving.current = run;
    return run;
  }, [flushNow]);

  /**
   * Creates the quick note in the backend as soon as it has content. `true` when the open draft
   * is a note now (or needs none yet). The list shows the new note at once.
   */
  const ensureCreated = useCallback(async (): Promise<boolean> => {
    if (creating.current) return creating.current;
    const draft = noteRef.current;
    if (!draft || draft.id !== null || textRef.current.trim() === "") return true;
    // A draft held because its note sits on the desktop: its text stays here to be copied.
    if (draft === heldDraft.current) return true;
    const work = (async () => {
      try {
        let made: OpenedNote;
        let existed = false;
        if (draft.today !== undefined) {
          const answer = await createTodayNote(draft.today, draft.title);
          made = answer.note;
          existed = answer.existed;
        } else if (draft.branch !== undefined) {
          const answer = await createBranchNote(draft.folder, draft.branch);
          made = answer.note;
          existed = answer.existed;
        } else {
          made = await createNote(draft.folder, t("notes.untitled"));
        }
        if (existed && made.onDesktop) {
          // The note of the day or of the branch sits on the desktop, where its sticky note is
          // its only editor: a save here would be refused. It comes to the front there, and what
          // was typed stays in this draft, held with "Copy as Markdown", never lost (ADR 0015).
          heldDraft.current = draft;
          if (noteRef.current === draft) setHeld(true);
          void toDesktop(made.path === null ? GENERAL_FOLDER : { path: made.path }, made.id).catch(
            fail,
          );
          return false;
        }
        // A note of the day or of the branch that was there already (made elsewhere meanwhile,
        // or found by its title) keeps its text: what was typed here goes below it, and it is no
        // new note, so emptying it never deletes it (ADR 0015, ADR 0027).
        const text = existed
          ? mergedDraft(made.text, textRef.current, draftStart.current)
          : textRef.current;
        const created: Current = {
          ...current(made),
          ...(existed || draft.today === undefined ? {} : { today: draft.today }),
          ...(existed || draft.branch === undefined ? {} : { branch: draft.branch }),
        };
        // The window may already show another note; then the new one is only saved.
        if (noteRef.current === draft) {
          noteRef.current = created;
          base.current = {
            key: noteKey({ folder: created.folder, id: made.id }),
            version: made.version,
            text: made.text,
          };
          setNote(created);
          setHeld(false);
          if (existed) {
            textRef.current = text;
            editor.current?.update(text);
          }
        }
        if (existed && text === made.text) return true;
        pending.current = { folder: created.folder, id: made.id, text, base: made.version };
        const saved = await flush();
        // Creating a note is not announced by the backend (the notes area made it itself).
        reloadFolders();
        void reloadRef.current();
        return saved;
      } catch (e) {
        if (isReadOnly(e)) writableRef.current = false;
        if (noteRef.current === draft) setHeld(true);
        fail(e);
        return false;
      }
    })();
    creating.current = work;
    const made = await work;
    creating.current = null;
    return made;
  }, [fail, flush, reloadFolders, t]);

  /**
   * Leaving the open note: save, give a new note its title from the first line, and drop a new
   * note that ended up empty. `false` when the text could not be saved.
   */
  const leave = useCallback(async (): Promise<boolean> => {
    // Words typed on a card are written when their field is left; a shortcut leaves it open.
    const typed = document.activeElement;
    if (typed instanceof HTMLElement && typed.matches(".board-field")) typed.blur();
    // An image on its way into a new or empty note: waited for, or the note would be dropped as
    // empty and the image with it.
    const empty = noteRef.current?.id === null || textRef.current.trim() === "";
    const images = empty ? editor.current?.pendingImages() : null;
    if (images) await images;
    // The same for words still being spoken or recognized.
    const spoken = empty ? dictation.finishing() : null;
    if (spoken) await spoken;
    await (creating.current ?? Promise.resolve(true));
    const saved = await flush();
    const open = noteRef.current;
    if (!saved || !open || open.id === null || open.onDesktop || !writableRef.current) {
      return saved;
    }
    const content = textRef.current;
    try {
      // A new note of the day or of a branch left empty goes as well: it held nothing.
      if (
        content.trim() === "" &&
        (open.autoTitled || open.today !== undefined || open.branch !== undefined)
      ) {
        // Only while its file is still empty: another computer may have written into it, and this
        // window has not read that yet.
        if (!(await deleteEmptyNote(open.folder, open.id))) void reloadRef.current();
        return true;
      }
      const title = nextAutoTitle(open, content, UNTITLED_BASES);
      if (title !== null) {
        await renameNote(open.folder, open.id, title, false);
        const renamed = { ...open, title };
        if (noteRef.current === open) {
          noteRef.current = renamed;
          setNote(renamed);
        }
      }
    } catch {
      // The note keeps its title; the next leave tries again.
    }
    return true;
  }, [flush]);

  /**
   * Leaving because the person asked to (another note, the list, the trash, the settings, a new
   * note). A note that cannot save stays open with a warning and "Copy as Markdown"; a second
   * try within 10 s leaves it without the unsaved text (leaveAnyway.ts). Requests from the
   * command line or Hangar use `leave` and never drop text.
   */
  /**
   * The open note cannot be saved: it stays, with a warning and "Copy as Markdown", which copies
   * `text()`: the private note's text, unless a shared note's page asks.
   */
  const warnUnsaved = useCallback(
    (text: () => string = () => textRef.current) => {
      const warning: Notice = {
        message: t("notes.leaveUnsaved"),
        action: {
          label: t("notes.copyMarkdown"),
          run: () => {
            // The result shows inside the warning itself; an info would wait behind it.
            void copyText(text()).then((copied) => {
              setNotices((slots) =>
                slots.unsaved === null
                  ? slots
                  : {
                      ...slots,
                      unsaved: {
                        ...slots.unsaved,
                        detail: t(copied ? "notes.copied" : "notes.copyFailed"),
                      },
                    },
              );
            });
          },
        },
      };
      setNotices((slots) => putNotice(slots, "unsaved", warning));
    },
    [t],
  );

  const leaveByPerson = useCallback(async (): Promise<boolean> => {
    const step = leaveStep(await leave(), true, leaveAnyway.current);
    if (step === "leave") {
      setNotices((slots) => clearNotice(slots, "unsaved"));
      return true;
    }
    if (step === "stay") {
      warnUnsaved();
      return false;
    }
    if (saveTimer.current !== null) {
      window.clearTimeout(saveTimer.current);
      saveTimer.current = null;
    }
    pending.current = null;
    // Left without the text after a change outside: the row shows the note as its file is now.
    if (conflict.current !== null) void reloadRef.current();
    conflict.current = null;
    setUnsaved(false);
    setDirty(false);
    setNotices((slots) => clearNotice(clearNotice(slots, "unsaved"), "error"));
    return true;
  }, [leave, warnUnsaved]);

  /**
   * Before the page of a shared note goes (ADR 0021): everything typed there is saved first. One
   * that cannot be saved keeps the page with the warning and "Copy as Markdown", its save tried
   * on; the person's second try within 10 s leaves without the text (leaveAnyway.ts). `byPerson`
   * `false`, a request from the command line or Hangar, never drops text. `true` at once on any
   * other view.
   */
  const leaveShared = useCallback(
    async (byPerson: boolean): Promise<boolean> => {
      if (viewRef.current !== "shared") return true;
      const step = leaveStep(await sharedFlush.current(), byPerson, sharedLeaveAnyway.current);
      const warned = sharedWarned.current;
      if (step === "stay") {
        warnUnsaved(() => sharedLeaving.current.text());
        sharedWarned.current = true;
        return false;
      }
      if (step === "drop") sharedLeaving.current.letGo();
      sharedWarned.current = false;
      if (warned) {
        setNotices((slots) => {
          const cleared = clearNotice(slots, "unsaved");
          // Left without the text: the failed save's error goes with it.
          return step === "drop" && cleared.error?.source === "save"
            ? clearNotice(cleared, "error")
            : cleared;
        });
      }
      return true;
    },
    [warnUnsaved],
  );

  // ---- The editor ------------------------------------------------------------------------------

  const onEditorChange = useCallback(
    (next: string) => {
      const open = noteRef.current;
      if (!open || open.onDesktop) return;
      textRef.current = next;
      if (statsTimer.current !== null) window.clearTimeout(statsTimer.current);
      statsTimer.current = window.setTimeout(() => {
        statsTimer.current = null;
        computeStats(textRef.current, noteRef.current);
        setPreviewTick((tick) => tick + 1);
      }, STATS_DELAY_MS);
      if (open.id === null) {
        void ensureCreated();
        return;
      }
      const key = noteKey({ folder: open.folder, id: open.id });
      const waiting = pending.current;
      const version = typedBase(
        key,
        waiting === null ? null : { key: noteKey(waiting), version: waiting.base },
        base.current,
      );
      pending.current = { folder: open.folder, id: open.id, text: next, base: version };
      setDirty(true);
      if (saveTimer.current !== null) window.clearTimeout(saveTimer.current);
      saveTimer.current = window.setTimeout(() => void flush(), SAVE_DELAY_MS);
    },
    [computeStats, ensureCreated, flush],
  );
  const [lineNumbers, setLineNumbers] = useLineNumbers(AREA_LINE_NUMBERS);
  useEffect(() => {
    editor.current?.setLineNumbers(lineNumbers);
  }, [lineNumbers]);
  const toggleLineNumbers = () => {
    setLineNumbers(!lineNumbers);
  };

  /** "Move into its own note" for the bar over a selection, set once the notes area has it. */
  const splitRef = useRef<() => void>(() => undefined);
  const onEditorChangeRef = useRef(onEditorChange);
  useEffect(() => {
    onEditorChangeRef.current = onEditorChange;
  });

  /**
   * The editor, created on first use and kept for every note after that. The trash, the settings
   * and a change of the look replace the element it lives in; then it is made again in the new
   * one, with the open text (nothing typed is lost: the text and its pending save live here).
   */
  const ensureEditor = useCallback((): NoteEditor | null => {
    const host = editorHost.current;
    if (editor.current && editorOn.current === host) return editor.current;
    if (!host) return null;
    editor.current?.destroy();
    editorOn.current = host;
    editor.current = createNoteEditor(host, {
      text: "",
      label: t("note.editorLabel"),
      placeholder: t("notes.placeholder"),
      taskLabel: t("notes.task"),
      lineNumbers: readLineNumbers(AREA_LINE_NUMBERS),
      onCursor: cursor.set,
      onChange: (text) => {
        onEditorChangeRef.current(text);
      },
      onFocus: (has) => {
        editorFocused.current = has;
        if (!has) void flush();
      },
      links: {
        exists: (title) => {
          const known = targetsRef.current;
          if (known === null) return null;
          const wanted = normalizeTitle(title);
          return known.some((target) => normalizeTitle(target.title) === wanted);
        },
        follow: (title) => {
          followLinkRef.current(title);
        },
        suggest: (typed) => linkSuggestions(targetsRef.current ?? [], typed, linkScope()),
        hint: (title, exists) =>
          tRef.current(exists === false ? "links.missing" : "links.open", { title }),
        platform: PLATFORM,
      },
      codeCopy: { label: t("code.copy"), copied: t("code.copied"), copy: copyText },
      hiddenChar: (code) => tRef.current("code.hiddenChar", { code }),
      due: editorDue(t),
      dateHint: dateHintWords(t),
      calc: editorCalc(t),
      formatBar: {
        ...formatBarWords(t, PLATFORM),
        split: {
          name: t("restructure.splitItem"),
          run: () => {
            splitRef.current();
          },
        },
      },
      files: {
        scope: () => filesOf(noteRef.current?.folder ?? GENERAL_FOLDER),
        words: fileWords(t, languageRef.current),
        onFailed: fail,
        onDropped: () => {
          report({ message: t("files.dropped") });
        },
        onCopying: startCopying,
        onRefused: refuseFile,
        takes: () => noteRef.current !== null && !noteRef.current.onDesktop,
      },
      sections: { words: foldWords(t), store: outline },
      images: {
        text: {
          bind: () => {
            const folder = noteRef.current?.folder ?? GENERAL_FOLDER;
            return {
              words: { copy: t("imageText.copy"), insert: t("imageText.insert") },
              offered: textOffered,
              read: (path) => readNoteImageText(folder, path),
              copy: copyText,
              notify: (notice) => {
                const told = { message: t(notice) };
                if (notice === "imageText.copied") inform(told);
                else report(told);
              },
            };
          },
        },
        scope: () => imagesOf(noteRef.current?.folder ?? GENERAL_FOLDER),
        words: imageWords,
        onFailed: fail,
        onDropped: () => {
          report({ message: t("image.dropped") });
        },
        onShrunk: () => {
          inform({ message: t("image.shrunk") });
        },
        // A note deleted or gone to the desktop leaves the editor as it was.
        takes: () => noteRef.current !== null && !noteRef.current.onDesktop,
      },
    });
    return editor.current;
  }, [
    flush,
    t,
    cursor,
    linkScope,
    imagesOf,
    filesOf,
    imageWords,
    textOffered,
    fail,
    inform,
    report,
    startCopying,
    refuseFile,
    outline,
  ]);

  useEffect(
    () => () => {
      editor.current?.destroy();
      editor.current = null;
    },
    [],
  );

  /** Puts `content` into the editor for `open`. */
  const show = useCallback(
    (open: Current | null, content: string, focus: boolean) => {
      const same = open?.id != null && noteRef.current?.id === open.id;
      if (!same) {
        shownNotes.current += 1;
        setShownCount(shownNotes.current);
      }
      // The note the editor shows already is changed in place: its cursor, its search bar and the
      // focus stay.
      const before = noteRef.current;
      const inPlace =
        before?.id != null &&
        open?.id != null &&
        !before.onDesktop &&
        noteKey({ folder: before.folder, id: before.id }) ===
          noteKey({ folder: open.folder, id: open.id }) &&
        editor.current !== null &&
        editorOn.current === editorHost.current;
      noteRef.current = open;
      textRef.current = content;
      // A new text in the editor: whatever was refused for the old one is over.
      conflict.current = null;
      setNote(open);
      setRenaming(false);
      setHeld(false);
      setUnsaved(false);
      setDirty(false);
      setPreviewHtml(null);
      computeStats(content, open);
      focusWanted.current = false;
      if (open !== null && !open.onDesktop) {
        const view = ensureEditor();
        if (inPlace) view?.update(content);
        else view?.load(content);
        view?.setReadOnly(!writableRef.current);
        if (focus && view) {
          requestAnimationFrame(() => {
            view.focus();
          });
        } else if (focus) {
          focusWanted.current = true;
        }
      }
    },
    [computeStats, ensureEditor],
  );

  /** Puts a note into the editor as it was just read; its next save goes against that version. */
  const showNote = useCallback(
    (fresh: OpenedNote, focus: boolean) => {
      const open = current(fresh);
      base.current = {
        key: noteKey({ folder: open.folder, id: fresh.id }),
        version: fresh.version,
        text: fresh.text,
      };
      show(open, fresh.text, focus);
    },
    [show],
  );

  /** Typed text waits for its save, or a save was refused: the text here wins over a reading. */
  const textWaits = useCallback(() => pending.current !== null || conflict.current !== null, []);

  /**
   * The open note's text could not be saved, so what was asked for does not happen and the text
   * stays. After a change outside nothing is sent again, so nothing else says why: the notice
   * comes back in case it was closed.
   */
  const textStays = useCallback(() => {
    if (conflict.current !== null) report(changedNotice.current());
  }, [report]);

  useEffect(() => {
    editor.current?.setReadOnly(!writable);
  }, [writable]);

  // A new element for the editor (back from the trash or the settings, another look, the sheet of
  // the paper look): it gets its editor again, with the open text and, if it had it, the focus.
  useEffect(() => {
    if (view !== "browse") return;
    const open = noteRef.current;
    if (open === null || open.onDesktop) return;
    /** A task's line from the open tasks, once its note is in the editor (ADR 0016). */
    const revealPending = () => {
      const wanted = pendingLine.current;
      if (wanted === null || !editor.current) return;
      pendingLine.current = null;
      if (open.id !== null && wanted.key === noteKey({ folder: open.folder, id: open.id })) {
        editor.current.revealLine(wanted.line);
      }
    };
    if (editor.current && editorOn.current === editorHost.current) {
      revealPending();
      return;
    }
    const focused = editorFocused.current || focusWanted.current;
    focusWanted.current = false;
    const fresh = ensureEditor();
    fresh?.load(textRef.current);
    fresh?.setReadOnly(!writableRef.current);
    if (focused) fresh?.focus();
    revealPending();
  });

  // The words offered as links, for whichever editor shows the note now.
  const suggested = useRef<readonly unknown[]>([]);
  useEffect(() => {
    const now = [editor.current, linkIndex, t] as const;
    if (now.every((each, at) => each === suggested.current[at])) return;
    suggested.current = now;
    editor.current?.suggestLinks(
      linkIndex === null
        ? null
        : {
            index: linkIndex,
            own: () => noteRef.current?.title ?? "",
            words: {
              link: (title) => tRef.current("linkHints.link", { title }),
              ignore: tRef.current("linkHints.ignore"),
              hint: tRef.current("linkHints.hint"),
            },
            ignore: (title) => {
              ignoreLinkTitle(title).catch(fail);
            },
          },
    );
  });

  // Dictation writes into the note open here, and only while it is still that one (ADR 0049).
  useDictationTarget(() => {
    const open = noteRef.current;
    if (view !== "browse" || preview || !writable || open === null || open.onDesktop) return null;
    if (editor.current === null || editorHost.current?.isConnected !== true) return null;
    const shownAt = shownNotes.current;
    return {
      insert: (text) =>
        shownNotes.current === shownAt &&
        noteRef.current?.onDesktop === false &&
        (editor.current?.dictate(text) ?? false),
      anchor: () => editorHost.current,
    };
  });

  // ---- Loading ---------------------------------------------------------------------------------

  /** The places of the cards on the paper look's free board (ADR 0039). */
  const cards = useCardPlaces({
    t,
    inform,
    report,
    dismiss: (notice) => {
      setNotices((slots) => clearNotice(slots, "info", notice));
    },
    fail,
    store: (places) => {
      const placed = (row: Row): Row => {
        const card = places.get(noteKey(row));
        return card === undefined ? row : { ...row, card };
      };
      setList((old) => old?.map(placed) ?? old);
      setHits((old) => (old === null ? old : { ...old, rows: old.rows.map(placed) }));
    },
    reload: () => void reloadRef.current(),
  });
  const { loading: cardsLoading, loaded: cardsLoaded } = cards;
  /**
   * How the cards behave when moved: what this window chose wins over what the settings brought. A
   * choice the backend could not store holds while the app runs, as with the sidebar.
   */
  const [cardModeSet, setCardModeSet] = useState<CardMode | null>(null);
  const cardMode = cardModeSet ?? settings?.cardMode ?? "free";
  const chooseCardMode = (mode: CardMode) => {
    setCardModeSet(mode);
    void setCardMode(mode).catch(() => null);
  };

  /** The list's order (ADR 0061), chosen as the cards' behavior is. */
  const [listSortSet, setListSortSet] = useState<ListSort | null>(null);
  const listSort = listSortSet ?? settings?.listSort ?? "changed";
  const chooseSort = (sort: ListSort) => {
    setListSortSet(sort);
    void setListSort(sort).catch(() => null);
  };
  const savedSearches = useSavedSearches({ t, writable, inform, fail });

  const reloadList = useCallback(async () => {
    const load = cardsLoading();
    try {
      const lists = await Promise.all(foldersRef.current.map((folder) => listNotes(folder)));
      const next = listedRows(lists.flat());
      setList(next);
      setLoadedKey(listKey);
      cardsLoaded(load);
      setListFailed(false);
      // The titles for links follow every list (ADR 0016): made, renamed, deleted notes.
      reloadTargets();
      // The open note's sticky note was closed elsewhere: edit it here again, fresh from disk, once
      // a save on its way has landed.
      const run = saving.current;
      await run;
      const open = noteRef.current;
      if (open?.id != null) {
        const row = next.find((r) => sameNote(r, { folder: open.folder, id: open.id ?? "" }));
        // Never over text that waits or was refused: the next list after it settled shows it.
        if (row && row.onDesktop !== open.onDesktop && !textWaits()) {
          const fresh = await readNote(open.folder, open.id);
          if (noteRef.current === open && !textWaits() && saving.current === run) {
            showNote(fresh, false);
          }
        }
      }
    } catch (e) {
      // An empty list here would read as "no notes yet"; the list says it could not load instead.
      if (isReadOnly(e)) fail(e);
      else setListFailed(true);
      setList((old) => old ?? []);
    } finally {
      if (!shown.current) {
        shown.current = true;
        void windowReady().catch(() => null);
      }
    }
    // `listKey` names the folders in `foldersRef`.
  }, [listKey, fail, showNote, textWaits, reloadTargets, cardsLoading, cardsLoaded]);

  useEffect(() => {
    reloadRef.current = reloadList;
  });

  /**
   * The open note again as its file is now, after a change outside (Hangar, a sync), without a
   * click: only while nothing typed here waits for its save and no save is on its way. With
   * unsaved text the next save is refused as `changed`, and that notice asks first.
   */
  const refreshOpen = useCallback(async () => {
    const run = saving.current;
    await run;
    const open = noteRef.current;
    if (open?.id == null || open.onDesktop || creating.current !== null || textWaits()) return;
    const key = noteKey({ folder: open.folder, id: open.id });
    const known = base.current?.version;
    let fresh: OpenedNote;
    try {
      fresh = await readNote(open.folder, open.id);
    } catch {
      // Deleted or unreadable: the list shows what is left, the next save says why.
      return;
    }
    // A save that started while the note was read has taken its text out of `pending`; the text
    // in the editor is newer than the file read here.
    if (noteRef.current !== open || textWaits() || saving.current !== run) return;
    // Another reading was taken meanwhile: this one may be older.
    if (base.current?.version !== known) return;
    if (base.current?.key === key && base.current.version === fresh.version) return;
    // The focus stays where it is, as the editor does.
    showNote(fresh, false);
  }, [showNote, textWaits]);
  const refreshRef = useRef(refreshOpen);
  useEffect(() => {
    refreshRef.current = refreshOpen;
  });

  // The first list waits for the status: before it, the start level could still change from
  // "Private" to Hangar's project, and the window, shown once its first list is there, would
  // show the wrong level for a moment.
  useEffect(() => {
    if (!statusAsked) return;
    void Promise.resolve().then(reloadList);
  }, [reloadList, statusAsked]);

  useEffect(() => {
    loadStatus();
    reloadFolders();
    reloadCategories();
    reloadTemplates();
    // Another Hangar Note may have changed the categories and templates meanwhile (ADR 0011,
    // ADR 0015).
    const onFocus = () => {
      loadStatus();
      reloadCategories();
      reloadTemplates();
    };
    window.addEventListener("focus", onFocus);
    const appended = onInboxAppended((said) => {
      const key = said.new === null ? "inbox.appended" : INBOX_NEW[said.new];
      inform({ message: tRef.current(key, { title: said.title }) });
    }).catch(() => null);
    const unlisten = onNotesChanged(() => {
      if (reloadsHeld.current) return;
      reloadFolders();
      reloadCategories();
      setOutsideChanges((n) => n + 1);
      void reloadRef.current();
      void refreshRef.current();
    }).catch(() => null);
    const tick = window.setInterval(() => {
      setNow(Date.now());
    }, 30_000);
    return () => {
      window.removeEventListener("focus", onFocus);
      window.clearInterval(tick);
      void unlisten.then((stop) => stop?.());
      void appended.then((stop) => stop?.());
    };
  }, [loadStatus, reloadFolders, reloadCategories, reloadTemplates, inform]);

  useEffect(() => {
    const unlisten = onScreenClipFailed(fail).catch(() => null);
    return () => {
      void unlisten.then((stop) => stop?.());
    };
  }, [fail]);

  // Search across all notes, shortly after the last keystroke. Filters without a text (ADR 0025)
  // look through every private note, as "All notes" lists them; the rows show filtered.
  useEffect(() => {
    const trimmed = query.trim();
    if (trimmed === "") return;
    let live = true;
    const timer = window.setTimeout(() => {
      // Every scope with notes, as "All notes" lists them.
      const every = scopeFolders(
        { kind: "all" },
        projectPath === null ? null : { path: projectPath },
        withArchived(folders),
      );
      const found: Promise<Row[]> =
        searchText === ""
          ? // The archive's notes are found like the others, and marked (ADR 0032).
            Promise.all(every.flatMap((folder) => [listNotes(folder), listArchive(folder)])).then(
              (lists) => listedRows(lists.flat()),
            )
          : searchNotes(searchText, wantsTasks).then((rows) =>
              rows.map((hit) => ({
                folder: { path: hit.path },
                folderKey: hit.folderKey,
                id: hit.id,
                title: hit.title,
                updatedAt: hit.updatedAt,
                color: hit.color,
                onDesktop: hit.onDesktop,
                categories: hit.categories ?? [],
                pinned: hit.pinned ?? false,
                archived: hit.archived ?? false,
                fromImage: hit.fromImage ?? false,
                excerpt: plainExcerpt(hit.excerpt, hit.title),
                // A hit comes as one line, cut around what was found.
                lines: [plainExcerpt(hit.excerpt, hit.title)].filter((line) => line !== ""),
                progress: null,
                card: hit.card ?? null,
                preview: null,
              })),
            );
      // `has:tasks`: with a text the search itself keeps only notes with an open task (decided
      // before its hits are cut), so every row found has one; without a text the notes of the
      // scopes searched that have an open task are asked for.
      const withTasks: Promise<{ keys: ReadonlySet<string>; cut: boolean } | null> = !wantsTasks
        ? Promise.resolve(null)
        : searchText !== ""
          ? found.then((rows) => ({
              keys: new Set(rows.map((row) => taskNoteKey(row.folderKey, row.id))),
              cut: false,
            }))
          : notesWithOpenTasks(every).then((answer) => ({
              keys: new Set(answer.notes.map((note) => taskNoteKey(note.folderKey, note.id))),
              cut: answer.cut,
            }));
      Promise.all([found, withTasks])
        .then(([rows, tasked]) => {
          if (live) {
            setHits({
              query: trimmed,
              rows,
              withTasks: tasked?.keys ?? null,
              text: searchText,
              wantsTasks,
              cut: tasked?.cut ?? false,
            });
          }
        })
        .catch((e: unknown) => {
          if (live) fail(e);
        });
    }, SEARCH_DELAY_MS);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [query, searchText, wantsTasks, folders, projectPath, fail, list]);

  // The shared notes beside them: a search that fails finds none here, as the private search
  // already says what went wrong with the text.
  // Filters without a text ask for none: they look through the shared rows listed already.
  useEffect(() => {
    const trimmed = query.trim();
    if (searchText === "") return;
    let live = true;
    const timer = window.setTimeout(() => {
      void sharedSearch(searchText)
        .catch((): SharedHit[] => [])
        .then((found) => {
          if (live) setSharedHits({ query: trimmed, rows: found });
        });
    }, SEARCH_DELAY_MS);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [query, searchText, list]);

  // ---- Opening and creating --------------------------------------------------------------------

  const openNote = useCallback(
    /** `quiet`: a note reopened from the session that is gone meanwhile says nothing. */
    async (ref: NoteRef, focus: boolean, byPerson = true, quiet = false) => {
      generation.current += 1;
      const mine = generation.current;
      // A shared note's page first: its text is saved before another note shows.
      if (!(await leaveShared(byPerson)) || mine !== generation.current) return;
      const open = noteRef.current;
      const same = open?.id != null && sameNote({ folder: open.folder, id: open.id }, ref);
      if (same) {
        if (!(await flush())) {
          // Not saved: reading the note again would put another text over the one typed here.
          if (mine !== generation.current) return;
          textStays();
          setPane("note");
          setView("browse");
          return;
        }
      } else if (!(await (byPerson ? leaveByPerson() : leave()))) {
        // Not saved: switching would lose the text. The note stays open and says so.
        return;
      }
      // A tick on a card may still be on its way to this note: read the text with it.
      await taskQueue.current;
      if (mine !== generation.current) return;
      try {
        const run = saving.current;
        const opened = await readNote(ref.folder, ref.id);
        if (mine !== generation.current) return;
        // Typed into the open note while it was read: that text stays and is saved as usual.
        const typedOn = same && noteRef.current === open && (textWaits() || saving.current !== run);
        if (!typedOn) showNote(opened, focus);
        setPane("note");
        setView("browse");
      } catch (e) {
        if (mine === generation.current && !quiet) fail(e);
      }
    },
    [fail, flush, leave, leaveByPerson, leaveShared, showNote, textStays, textWaits],
  );

  /**
   * A new quick note in `folder`; it is created once it has content. "stayed": the open note
   * could not be saved, so nothing changed. With `held`, a text the backend could not store waits
   * in the draft to be copied. With `start`, the draft starts with a template's text, and for the
   * note of the day with its title (ADR 0015); it is still made only once you type, so a draft
   * left as it began leaves nothing behind.
   */
  const startDraft = useCallback(
    async (
      folder: NoteFolder,
      focus: boolean,
      byPerson = false,
      held = "",
      start?: DraftStart,
    ): Promise<"draft" | "stayed"> => {
      generation.current += 1;
      const mine = generation.current;
      if (!(await leaveShared(byPerson)) || mine !== generation.current) return "stayed";
      const left = await (byPerson ? leaveByPerson() : leave());
      if (!left || mine !== generation.current) return "stayed";
      setView("browse");
      setPane("note");
      const today = start?.today;
      const branch = start?.branch;
      draftStart.current = held !== "" ? held : (start?.text ?? "");
      show(
        {
          folder,
          folderKey: null,
          id: null,
          title: today?.title ?? branch?.title ?? "",
          autoTitled: today === undefined && branch === undefined,
          onDesktop: false,
          color: settings?.newNoteColor ?? "lemon",
          ...(today === undefined ? {} : { today: today.day }),
          ...(branch === undefined ? {} : { branch: branch.branch }),
        },
        held !== "" ? held : (start?.text ?? ""),
        focus,
      );
      if (held !== "") setHeld(true);
      return "draft";
    },
    [leave, leaveByPerson, leaveShared, settings?.newNoteColor, show],
  );

  /**
   * The note of today (ADR 0015): the one the backend finds for this local day in General, or a
   * new draft titled with the date, which becomes that day's note once you type. A note of the day
   * on the desktop comes to the front there. Tomorrow is another day, so another note.
   */
  const openToday = useCallback(
    async (byPerson: boolean) => {
      const now = new Date();
      const day = localDay(now);
      const title = todayTitle(now, language);
      let found: TodayNote | null;
      try {
        found = await findTodayNote(day, title);
      } catch (e) {
        fail(e);
        return;
      }
      setQuery("");
      setScope(scopeForFolder(GENERAL_FOLDER));
      if (found !== null) {
        // Found in the archive, it is out of it now (ADR 0032): the list shows it again.
        void reloadRef.current();
        reloadFolders();
        if (found.onDesktop) void toDesktop(GENERAL_FOLDER, found.id).catch(fail);
        await openNote({ folder: GENERAL_FOLDER, id: found.id }, !found.onDesktop, byPerson);
        return;
      }
      if (!writableRef.current) {
        inform({ message: t("today.readOnly") });
        return;
      }
      await startDraft(GENERAL_FOLDER, true, byPerson, "", {
        text: fillPlaceholders(
          todayText(settings?.todayTemplate, t),
          placeholderValues(now, projectPlaceholder(GENERAL_FOLDER), branchPlaceholder(null)),
          MAX_NOTE_BYTES,
        ),
        today: { day, title },
      });
    },
    [fail, inform, language, openNote, reloadFolders, settings?.todayTemplate, startDraft, t],
  );
  const openTodayRef = useRef(openToday);
  useEffect(() => {
    openTodayRef.current = openToday;
  });

  /**
   * The note of the branch the shown project has checked out (ADR 0027): the one the backend
   * finds for that branch of the repository, in whichever of its worktrees' projects it was made,
   * or a new draft titled with the branch, which becomes the branch's note once you type. Another
   * branch checked out leads to another note; without a branch a quiet line says so. A branch's
   * note on the desktop comes to the front there.
   */
  const openBranch = async (byPerson: boolean) => {
    if (projectPath === null) return;
    const path = projectPath;
    const folder: NoteFolder = { path };
    let found: BranchLookup | null;
    try {
      found = await findBranchNote(folder);
    } catch (e) {
      fail(e);
      return;
    }
    setBranchRead({
      path,
      branch: found === null ? null : { branch: found.branch, title: found.title },
    });
    if (found === null) {
      inform({ message: t("branch.none") });
      return;
    }
    setQuery("");
    setScope({ kind: "project" });
    const note = found.note;
    if (note !== null) {
      const at: NoteFolder = { path: note.path };
      // Made in another worktree of the repository: its project shows, where the note lives.
      if (!sameFolder(at, folder)) {
        setChosen(note.path);
        rememberProject(note.path);
      }
      // Found in the archive, it is out of it now (ADR 0032): the list shows it again.
      void reloadRef.current();
      reloadFolders();
      if (note.onDesktop) void toDesktop(at, note.id).catch(fail);
      await openNote({ folder: at, id: note.id }, !note.onDesktop, byPerson);
      return;
    }
    if (!writableRef.current) {
      inform({ message: t("branch.readOnly") });
      return;
    }
    await startDraft(folder, true, byPerson, "", {
      text: "",
      branch: { branch: found.branch, title: found.title },
    });
  };

  /** The focus onto a row, else onto the search, else onto "New note". */
  const focusRow = (key: string | null) => {
    const row = key === null ? undefined : rows.current.get(key);
    if (row?.isConnected) {
      row.focus();
      return;
    }
    const search = searchInput.current;
    if (search?.isConnected) {
      search.focus();
      return;
    }
    document.querySelector<HTMLElement>('[data-focus-id="new"]')?.focus();
  };

  const backToList = useCallback(async () => {
    const open = noteRef.current;
    generation.current += 1;
    // Not saved: the note stays open and says so, instead of losing the text.
    if (!(await leaveByPerson())) return;
    show(null, "", false);
    setPane("list");
    await reloadRef.current();
    requestAnimationFrame(() => {
      focusRow(open?.id != null ? noteKey({ ...open, id: open.id }) : null);
    });
  }, [leaveByPerson, show]);

  /**
   * Saves and closes the open note where the look opens notes only by choice (paperSheet.ts), so
   * the list shows; `false` when it could not be saved and stays open. `byPerson`: the person
   * asked for the step (see `leaveByPerson`); otherwise no text is ever dropped. `still`: whether
   * the step is still wanted once the note is saved.
   */
  const closeForList = useCallback(
    async (byPerson: boolean, still: () => boolean = () => true): Promise<boolean> => {
      const open = noteRef.current;
      if (open === null) return true;
      generation.current += 1;
      const mine = generation.current;
      if (!(await (byPerson ? leaveByPerson() : leave()))) return false;
      // Another note opened meanwhile, or the step is no longer wanted.
      if (mine !== generation.current || !still()) return true;
      show(null, "", false);
      setPane("list");
      requestAnimationFrame(() => {
        const active = document.activeElement;
        if (active === null || active === document.body) {
          focusRow(open.id != null ? noteKey({ ...open, id: open.id }) : null);
        }
      });
      return true;
    },
    [leave, leaveByPerson, show],
  );

  // The look turned to paper with a note open: saved and closed first, then paper shows its
  // cards. A note that cannot be saved stays open in its sheet, its notice says why.
  useEffect(() => {
    if (heldLook === null) return;
    let live = true;
    void Promise.resolve()
      .then(() => closeForList(false, () => live))
      .then(() => {
        if (live) setHeldLook(null);
      });
    return () => {
      live = false;
    };
  }, [heldLook, closeForList]);

  /**
   * A new, empty note straight on the desktop (ADR 0064): a sticky note needs its file, and closed
   * empty it goes again (ADR 0012).
   */
  const makingSticky = useRef(false);
  const newStickyNote = () => {
    // The second click of a double click, or one while the first note is still on its way.
    if (!writable || newFolder === null || makingSticky.current) return;
    makingSticky.current = true;
    void (async () => {
      try {
        const made = await createNote(newFolder, t("notes.untitled"));
        const at = made.path === null ? GENERAL_FOLDER : { path: made.path };
        try {
          await toDesktop(at, made.id);
        } catch (error) {
          // Without its window nobody would write into it.
          await deleteEmptyNote(at, made.id).catch(() => null);
          throw error;
        }
        await reloadRef.current();
        // With the new count the introduction goes, and its button with it.
        await listNoteFolders()
          .then(setFolders)
          .catch(() => null);
        setOutsideChanges((n) => n + 1);
      } catch (error) {
        fail(error);
      } finally {
        makingSticky.current = false;
      }
    })();
  };

  const newNote = () => {
    if (!writable || newFolder === null) return;
    setQuery("");
    void startDraft(newFolder, true, true);
  };

  /**
   * "New note from template": a draft with the template's text, its placeholders filled for now
   * and the area it goes to (ADR 0025), made once you type.
   */
  const newNoteFrom = (choice: TemplateChoice) => {
    if (!writable || newFolder === null) return;
    setQuery("");
    const values = placeholderValues(
      new Date(),
      projectPlaceholder(newFolder),
      branchPlaceholder(branchOfFolder(newFolder)),
    );
    const text = fillPlaceholders(templateText(choice, t), values, MAX_NOTE_BYTES);
    void startDraft(newFolder, true, true, "", { text });
  };

  // Requests from the command line and from Hangar: quick note, open a note, and a captured text
  // the backend could not store. A capture over the channel arrives as "open a note": the backend
  // has written it already, so nothing is created here.
  const handleRequests = useCallback(
    async (requests: HubRequest[], fresh: Status) => {
      /** Hangar named its working folder: the "Project" level shows it from now on. */
      const followHangar = (path: string) => {
        setChosen(path);
        rememberProject(path);
        setScope({ kind: "project" });
      };
      for (const request of requests) {
        switch (request.kind) {
          case "showProject":
            // Hangar shows its project, not a note: paper shows the project's cards.
            if (opensOnlyByChoice(lookRef.current)) await closeForList(false);
            if (fresh.project !== null) followHangar(fresh.project);
            setQuery("");
            break;
          case "openNote": {
            // A shared note's page that cannot save stays, and so does the level it shows.
            if (!(await leaveShared(false))) break;
            const folder = { path: request.folder };
            if (request.folder === null) setScope(scopeForFolder(folder));
            else followHangar(request.folder);
            setQuery("");
            await openNote({ folder, id: request.id }, true, false);
            // A captured note is new: the list and the counts show it, even if it could not open.
            reloadFolders();
            void reloadRef.current();
            break;
          }
          case "quick": {
            if (!(await leaveShared(false))) break;
            setQuery("");
            // Into Hangar's project, else into the level shown; the team level has no notes to
            // write here, so the quick note goes to the private ones.
            let folder: NoteFolder = GENERAL_FOLDER;
            if (fresh.project !== null) {
              followHangar(fresh.project);
              folder = { path: fresh.project };
            } else if (newFolder !== null) {
              folder = newFolder;
            } else {
              setScope({ kind: "general" });
            }
            // Read only: no draft that could never be saved; the "Read only" chip says why.
            if (writableRef.current) await startDraft(folder, true);
            break;
          }
          case "today":
            if (!(await leaveShared(false))) break;
            if (opensOnlyByChoice(lookRef.current)) await closeForList(false);
            await openTodayRef.current(false);
            break;
          case "link":
            // A link followed in a sticky note: resolved from that note's scope (ADR 0016).
            if (!(await leaveShared(false))) break;
            setQuery("");
            await followLinkFromRef.current(request.title, { path: request.folder }, false);
            break;
          case "tasks":
            if (!(await leaveShared(false))) break;
            // The summary names tasks of every level, so the page shows them all.
            setScope({ kind: "all" });
            openTasksPageRef.current();
            break;
          case "versions":
            // "Earlier versions" in a sticky note (ADR 0019): that note's page here.
            openVersionsRef.current({ folder: { path: request.folder }, id: request.id });
            break;
          case "print":
            // "Print" in a sticky note (ADR 0037): its window is too small for the dialog, so it
            // opens here, over whatever the notes area shows.
            printRef.current({ folder: { path: request.folder }, id: request.id });
            break;
          case "capture": {
            // A text the backend could not store (read only): never created here, only held in
            // a draft with "Copy as Markdown", so it is not lost. The heading names the source,
            // else the folder, else General, as the backend's note would (`capture.rs`).
            const origin =
              request.source ??
              (request.folder === null ? t("notes.general") : folderName(request.folder));
            const content = appendCapture(
              "",
              request.text,
              captureStamp(new Date(), language),
              origin,
              (time, source) => t("notes.capturedFrom", { source, time }),
            );
            const result = await startDraft({ path: request.folder }, false, false, content);
            if (result === "stayed") {
              report({
                message: t("notes.heldHint"),
                action: {
                  label: t("notes.copyMarkdown"),
                  run: () => {
                    void copyText(content).then((copied) => {
                      if (copied) setNotices((slots) => clearNotice(slots, "error"));
                    });
                  },
                },
              });
            }
            break;
          }
          case "sharedUnavailable":
            inform({ message: t("notes.sharedUnavailable") });
            break;
          case "openShared":
            // A shared note Hangar named (ADR 0021): its project shows, and its page opens once
            // the project's shared notes are open; locked, off or a team's, the project shows
            // with the group's line instead. An open shared note that cannot save stays.
            if (!(await leaveShared(false))) break;
            if (opensOnlyByChoice(lookRef.current)) await closeForList(false);
            if (fresh.project !== null) followHangar(fresh.project);
            setQuery("");
            setPane("list");
            setView("browse");
            // The backend made the request's folder "This project": its key is the status's.
            if (parseProjectKey(fresh.projectKey) === request.folderKey) {
              openSharedRef.current(request.folderKey, request.id);
            }
            break;
        }
      }
    },
    // `newFolder` is rebuilt every render; its path says when it changed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [
      newFolder?.path,
      closeForList,
      language,
      openNote,
      inform,
      leaveShared,
      rememberProject,
      reloadFolders,
      report,
      startDraft,
      t,
    ],
  );
  const requestsRef = useRef(handleRequests);
  useEffect(() => {
    requestsRef.current = handleRequests;
  });

  /** The note an earlier notes area of this run had open, reopened once on mount. */
  const [rememberedNote] = useState(() => session.note);
  const reopenRef = useRef((ref: NoteRef) => openNote(ref, false, false, true));
  useEffect(() => {
    reopenRef.current = (ref) => openNote(ref, false, false, true);
  });

  useEffect(() => {
    let reopen = rememberedNote;
    const take = () => {
      void getStatus()
        .then((next) => {
          setStatus(next);
          // The requests run before the next render, so they read the fresh state here.
          writableRef.current = next.access.state === "writable";
          return takeHubRequests().then(async (requests) => {
            await requestsRef.current(requests, next);
            // A request (Hangar's project, a quick note, a capture) says what to show instead.
            const note = reopen;
            reopen = null;
            if (note !== null && requests.length === 0 && noteRef.current === null) {
              await reopenRef.current(note);
            }
          });
        })
        .catch(() => null);
    };
    take();
    const unlisten = onHubRequests(take).catch(() => null);
    return () => {
      void unlisten.then((stop) => stop?.());
    };
    // Mount only: `rememberedNote` is a state that never changes, so the note is read once.
  }, [rememberedNote]);

  // Quitting and Hangar's `flush`: everything typed goes to disk first.
  useEffect(() => {
    const unlisten = onFlushRequested(HUB_LABEL, () => {
      void (async () => {
        const spoken = dictation.settle();
        const said = typeof spoken === "boolean" ? spoken : await spoken;
        await (creating.current ?? Promise.resolve(true));
        const saved = await flush();
        const sharedSaved = await sharedFlush.current();
        await noteFlushed(said && saved && sharedSaved).catch(() => null);
      })();
    }).catch(() => null);
    return () => {
      void unlisten.then((stop) => stop?.());
    };
  }, [flush]);

  useEffect(
    () => () => {
      void flush();
      for (const timer of [saveTimer, statsTimer]) {
        if (timer.current !== null) window.clearTimeout(timer.current);
      }
    },
    [flush],
  );

  // The preview of a link to another note (ADR 0069), in the editor and the preview alike.
  useEffect(
    () =>
      installLinkPreview({
        read: async (title) => {
          const open = noteRef.current;
          const known = targetsRef.current;
          if (open === null || known === null) throw new Error("The titles are not read yet");
          const found = resolveLink(known, keyOfFolder(open.folder), title);
          if (found === null) return null;
          const note = await readNote({ path: found.path }, found.id);
          return { title: note.title, text: note.text };
        },
        render: async (markdown) => {
          const { renderMarkdown } = await import("./markdownPreview");
          return renderMarkdown(markdown, true);
        },
        words: {
          label: (title) => tRef.current("preview.label", { title }),
          get missing() {
            return tRef.current("preview.missing");
          },
          get failed() {
            return tRef.current("preview.failed");
          },
          get empty() {
            return tRef.current("preview.empty");
          },
          progress: (done, total) => tRef.current("notes.progress", { done, total }),
        },
      }),
    [keyOfFolder],
  );

  // The task board shows the text as it stands, after every change.
  useEffect(() => {
    if (!boardShown) return;
    let live = true;
    void Promise.resolve().then(() => {
      if (live) setBoardText(editor.current?.text() ?? "");
    });
    return () => {
      live = false;
    };
  }, [boardShown, previewTick, note]);

  // Preview: rendered from the text, again after each pause while typing.
  useEffect(() => {
    if (!previewShown) return;
    let live = true;
    import("./markdownPreview")
      .then(({ renderMarkdown }) => {
        if (!live) return;
        const known = targetsRef.current;
        setPreviewHtml(
          renderMarkdown(
            textRef.current,
            !writable,
            {
              exists: (title) =>
                known === null
                  ? null
                  : known.some((target) => normalizeTitle(target.title) === normalizeTitle(title)),
              hint: (title, exists) =>
                t(exists === false ? "links.missing" : "links.open", { title }),
            },
            t("code.copy"),
            (code) => t("code.hiddenChar", { code }),
            editorDue(t).format,
            editorDue(t).repeat?.label,
          ),
        );
      })
      .catch(() => {
        if (live) report({ message: t("notes.editorFailed") });
      });
    return () => {
      live = false;
    };
  }, [previewShown, previewTick, note, writable, report, t, targets]);

  // ---- Actions on the open note ----------------------------------------------------------------

  const commitRename = async (value: string) => {
    setRenaming(false);
    const open = noteRef.current;
    if (open?.id == null || value.trim() === open.title) return;
    const title = cleanTitle(value);
    if (title === null) {
      report({ message: t("notes.invalidTitle") });
      return;
    }
    try {
      // Saved first: following the links may rewrite this note too, against its saved version.
      // Unsaved, the note keeps its title; the failed save says why.
      if (!(await flush())) return;
      const relinked = await renameNote(open.folder, open.id, title, true);
      const renamed = { ...open, title, autoTitled: false };
      noteRef.current = renamed;
      setNote(renamed);
      computeStats(textRef.current, renamed);
      void reloadRef.current();
      // Links were rewritten, maybe a link to itself (security review N2): the editor takes the
      // note as it is now, text and version, while nothing typed waits, so the next save after F2
      // is no needless conflict.
      if (relinked !== null && relinked.relinked > 0) await refreshRef.current();
      if (relinked !== null && relinked.skipped > 0) {
        // A title with brackets cannot stand in a link: that, not a change, is why.
        const key = linkable(title) ? "links.relinkSkipped" : "links.relinkUnlinkable";
        inform({ message: t(key, { count: relinked.skipped }) });
      }
    } catch (e) {
      fail(e);
    }
  };

  const restore = async (folder: NoteFolder, id: string, title: string) => {
    try {
      const restored = await restoreNote(folder, id);
      inform({ message: t("notes.restored", { title }) });
      void reloadRef.current();
      reloadFolders();
      return restored;
    } catch (e) {
      fail(e);
      return undefined;
    }
  };

  /** The key of the row beside `ref`'s in the list, where the focus goes once that row is gone. */
  const neighbourKey = (ref: NoteRef): string | null => {
    const keys = [...rows.current.entries()]
      .filter(([, element]) => element.isConnected)
      .sort(([, a], [, b]) =>
        a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1,
      )
      .map(([key]) => key);
    const index = keys.indexOf(noteKey(ref));
    return index < 0 ? null : (keys[index + 1] ?? keys[index - 1] ?? null);
  };

  /** Answers whether the note went into the trash. */
  const deleteRef = async (ref: NoteRef, title: string): Promise<boolean> => {
    try {
      if (
        noteRef.current?.id != null &&
        sameNote(ref, { ...noteRef.current, id: noteRef.current.id })
      ) {
        // The trash would hold the note without the text that could not be saved.
        if (!(await flush())) {
          textStays();
          return false;
        }
        show(null, "", false);
        setPane("list");
      }
      // The focus goes to the row that takes the deleted one's place, else to the search.
      const nextKey = neighbourKey(ref);
      // A tick on its card lands before the note goes to the trash, not after it.
      await taskQueue.current;
      await deleteNote(ref.folder, ref.id);
      await reloadRef.current();
      reloadFolders();
      const notice: Notice = {
        message: t("notes.deleted", { title }),
        action: {
          label: t("notes.undo"),
          run: () => {
            setNotices((slots) => clearNotice(slots, "info", notice));
            void restore(ref.folder, ref.id, title).then((restored) => {
              if (restored === undefined) return;
              // Deleted from the archive's page: it stays there, with the note back in it.
              if (viewRef.current === "archive") {
                setOutsideChanges((n) => n + 1);
                return;
              }
              // Paper opens a note only by choice: its card is back, with the focus on it.
              if (!opensOnlyByChoice(lookRef.current)) {
                void openNote({ folder: ref.folder, id: restored }, true);
                return;
              }
              void reloadRef.current().then(() => {
                requestAnimationFrame(() => {
                  focusRow(noteKey({ folder: ref.folder, id: restored }));
                });
              });
            });
          },
        },
      };
      inform(notice);
      requestAnimationFrame(() => {
        focusRow(nextKey);
      });
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  };

  /** `deleteRef` for a trash button in a list, where the next row moves up under the pointer. */
  const deleteByClick = async (ref: NoteRef, title: string): Promise<boolean> => {
    if (!clickDeletes.begin()) return false;
    try {
      return await deleteRef(ref, title);
    } finally {
      clickDeletes.end();
    }
  };

  const deleteCurrent = () => {
    const open = noteRef.current;
    if (!open) return;
    if (open.id === null) {
      show(null, "", false);
      setPane("list");
      return;
    }
    void deleteRef({ folder: open.folder, id: open.id }, open.title);
  };

  /** `place`: onto the desktop as its own window or as the settings say, or as a tab (ADR 0043). */
  const putOnDesktop = async (place = toDesktop) => {
    const open = noteRef.current;
    if (open?.id == null) return;
    const id = open.id;
    try {
      // Words still on their way belong into the note before its sticky note takes it over.
      const shownAt = shownNotes.current;
      const spoken = dictation.finishing();
      const how = spoken ? await spoken : "nothing";
      if (how === "failed" || how === "timeout" || shownNotes.current !== shownAt) return;
      // Saved and titled first: the sticky note reads the note from disk.
      if (!(await leave())) return;
      await place(open.folder, id);
      const placed = { ...(noteRef.current ?? open), onDesktop: true, archived: false };
      show(placed, "", false);
      void reloadRef.current();
      afterDesktop();
    } catch (e) {
      fail(e);
    }
  };

  const bringToFront = () => {
    const open = noteRef.current;
    if (open?.id == null) return;
    void toDesktop(open.folder, open.id).catch(fail);
  };

  const backFromDesktop = async () => {
    const open = noteRef.current;
    if (open?.id == null) return;
    try {
      await fromDesktop(open.folder, open.id);
      await openNote({ folder: open.folder, id: open.id }, true);
      void reloadRef.current();
    } catch (e) {
      fail(e);
    }
  };

  /** Is `ref` the note in the editor? */
  const isOpen = (ref: NoteRef) => {
    const open = noteRef.current;
    return open?.id != null && sameNote({ folder: open.folder, id: open.id }, ref);
  };

  /** A color for any note: the open one from its menu, others from their row. */
  const pickColor = (ref: NoteRef, color: NoteColor) => {
    void setNoteColor(ref.folder, ref.id, color)
      .then((saved) => {
        const open = noteRef.current;
        if (open?.id != null && sameNote({ folder: open.folder, id: open.id }, ref)) {
          const next = { ...open, color: saved };
          noteRef.current = next;
          setNote(next);
        }
        void reloadRef.current();
      })
      .catch(fail);
  };

  /** The open note's color, from wherever the look offers it. */
  const pickOpenColor = (color: NoteColor) => {
    const open = noteRef.current;
    if (open?.id != null) pickColor({ folder: open.folder, id: open.id }, color);
  };

  /** An action on a note's file; the open note is saved first, so the file has every word. */
  const withSaved = (ref: NoteRef, action: (folder: NoteFolder, id: string) => Promise<void>) => {
    void (isOpen(ref) ? flush() : taskQueue.current)
      .then(() => action(ref.folder, ref.id))
      .catch(fail);
  };

  /** The open text to the clipboard (a held draft), so it survives. */
  const copyOpenText = async () => {
    if (await copyText(textRef.current)) inform({ message: t("notes.copied") });
    else report({ message: t("notes.copyFailed") });
  };

  /** Shows the open note as `view`; "text" is the editor. One view at a time. */
  const showAs = (view: "text" | "preview" | "board") => {
    const open = noteRef.current;
    if (open?.id == null) return;
    const key = noteKey({ folder: open.folder, id: open.id });
    previewNotes.delete(key);
    boardNotes.delete(key);
    if (view === "preview") previewNotes.add(key);
    if (view === "board") boardNotes.add(key);
    rememberSession();
    setPreviewTick((tick) => tick + 1);
  };

  const inView = (set: ReadonlySet<string>) => {
    const open = noteRef.current;
    return open?.id != null && set.has(noteKey({ folder: open.folder, id: open.id }));
  };
  const togglePreview = () => {
    showAs(inView(previewNotes) ? "text" : "preview");
  };
  const toggleBoard = () => {
    showAs(inView(boardNotes) ? "text" : "board");
  };

  /** What the task board needs, while it is shown. */
  const taskBoard: TaskBoardProps | null = !boardShown
    ? null
    : {
        t,
        platform: PLATFORM,
        text: boardText,
        writable,
        due: editorDue(t).format,
        onChange: (text, next) => {
          const applied = editor.current?.apply(text, next) === true;
          if (!applied) inform({ message: t("board.changed") });
          setBoardText(editor.current?.text() ?? "");
          return applied;
        },
        onRepeated: (date) => {
          inform({ message: t("board.repeated", { date: editorDue(t).format(date) }) });
        },
        onHistory: (step) => {
          editor.current?.history(step);
          setBoardText(editor.current?.text() ?? "");
        },
        onClose: () => {
          showAs("text");
          window.requestAnimationFrame(() => editor.current?.focus());
        },
      };

  /** A copy button of the preview says "Copied" for a moment, then its label again. */
  const showCopied = (button: HTMLButtonElement, label: string, copied: string) => {
    const said = button.querySelector("span");
    const set = (done: boolean) => {
      button.classList.toggle("md-code-copied", done);
      button.title = done ? copied : label;
      button.setAttribute("aria-label", done ? copied : label);
      if (said !== null) said.textContent = done ? copied : "";
    };
    set(true);
    // A second click within the moment starts the moment again, as the editor's button does.
    const running = copiedTimers.get(button);
    if (running !== undefined) window.clearTimeout(running);
    copiedTimers.set(
      button,
      window.setTimeout(() => {
        copiedTimers.delete(button);
        set(false);
      }, COPIED_MS),
    );
  };

  /** The link of the preview an event landed on (ADR 0016), `null` for anything else. */
  const previewLink = (target: EventTarget): string | null => {
    if (!(target instanceof Element)) return null;
    const link = target.closest<HTMLElement>(".md-note-link");
    return link?.dataset["noteLink"] ?? null;
  };

  /** Enter or Space on a link of the preview follows it, as a click does. */
  const onPreviewKeyDown = (event: React.KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== "Enter" && event.key !== " ") return;
    const title = previewLink(event.target);
    if (title === null) return;
    event.preventDefault();
    followLinkRef.current(title);
  };

  /**
   * A click on a checkbox in the preview ticks the task in the text, through the editor; one on a
   * code block's copy button copies the block (ADR 0024) and says "Copied" on the button a moment.
   */
  const onPreviewClick = (event: React.MouseEvent<HTMLDivElement>) => {
    const title = previewLink(event.target);
    if (title !== null) {
      event.preventDefault();
      followLinkRef.current(title);
      return;
    }
    const copy = event.target instanceof Element ? event.target.closest(".md-code-copy") : null;
    if (copy instanceof HTMLButtonElement) {
      event.preventDefault();
      const code = copy.parentElement?.querySelector("pre code")?.textContent ?? "";
      void copyText(code.endsWith("\n") ? code.slice(0, -1) : code).then((done) => {
        if (done) showCopied(copy, t("code.copy"), t("code.copied"));
      });
      return;
    }
    const target = event.target;
    if (!(target instanceof HTMLInputElement) || !target.classList.contains("md-task")) return;
    const line = Number(target.dataset["line"]);
    if (!Number.isInteger(line) || !writable) {
      event.preventDefault();
      return;
    }
    if (toggleTaskAtLine(textRef.current, line) === textRef.current) return;
    tickOpenNote(line);
    setPreviewTick((tick) => tick + 1);
  };

  /** "Ticked, next on …" with a way back, after a repeating task got its next turn (ADR 0046). */
  const sayRepeated = (next: string, undo: () => void) => {
    const notice: Notice = {
      message: t("reminder.next", { date: editorDue(t).format(next) }),
      action: {
        label: t("notes.undo"),
        run: () => {
          setNotices((slots) => clearNotice(slots, "info", notice));
          undo();
        },
      },
    };
    inform(notice);
  };

  /** A tick in the open note, through its editor, so one undo takes it back. */
  const tickOpenNote = (line: number) => {
    const open = editor.current;
    const next = open?.toggleTask(line) ?? null;
    computeStats(textRef.current, noteRef.current);
    if (open === null || next === null) return;
    const after = textRef.current;
    sayRepeated(next, () => {
      // Only the tick itself: anything typed since stays as it is.
      if (editor.current !== open || textRef.current !== after) {
        // Changed since: the same words as on a card and the tasks page.
        const message = errorMessage("changed", "save");
        if (message !== null) report(toNotice(message));
        return;
      }
      open.edit("undo");
      computeStats(textRef.current, noteRef.current);
      setPreviewTick((tick) => tick + 1);
    });
  };

  /** The text before a tick back, only while nothing changed the note since. */
  const takeBack = (ref: NoteRef, previous: string, version: string) => {
    void (async () => {
      // What was typed into the open note since goes to disk first: the write back is then refused
      // as changed, instead of putting the old text under it. Not saved: nothing is taken back.
      if (isOpen(ref) && !(await flush())) return;
      try {
        await writeNote(ref.folder, ref.id, previous, version);
      } catch (e) {
        const message = errorMessage(e, "save");
        if (message === null) fail(e);
        else report(toNotice(message, "save"));
      }
      setOutsideChanges((n) => n + 1);
      if (isOpen(ref)) void refreshRef.current();
      await reloadRef.current();
    })();
  };

  /**
   * A tick on a card (paper look). The open note ticks through its editor, like the preview, and
   * saves on its usual way. Any other note is read whole from disk (a card holds only its start),
   * and written only if the line still reads as the card showed it; a note on the desktop belongs
   * to its sticky note and is never written from here. Failures say why, as a failed save does.
   */
  const toggleRowTask = (row: Row, line: number, source: string) => {
    if (!writableRef.current || row.onDesktop) return;
    if (isOpen(row)) {
      tickOpenNote(line);
      return;
    }
    taskQueue.current = taskQueue.current.then(async () => {
      try {
        const fresh = await readNote(row.folder, row.id);
        const lines = fresh.text.split(/\r?\n/);
        // The card's line has no image addresses (the backend's preview), or all of them (after a
        // tick here); the file's line has them.
        const now = lines[line];
        if (fresh.onDesktop || now === undefined || withoutImages(now) !== withoutImages(source)) {
          await reloadRef.current();
          return;
        }
        const ticked = tickAtLine(fresh.text, line, localIso(new Date()));
        const next = ticked.text;
        if (next === fresh.text) return;
        setList((old) =>
          old === null
            ? old
            : old.map((item) =>
                sameNote(item, row)
                  ? {
                      ...item,
                      preview: next,
                      progress: checklistProgress(next),
                      excerpt: noteExcerpt(next, item.title),
                      lines: noteLines(next, item.title, 2),
                      updatedAt: Date.now(),
                    }
                  : item,
              ),
        );
        // Sent with the version it was read with: changed outside since, it is refused, the list
        // shows the note as it is now, and the tick is not set.
        const version = await writeNote(row.folder, row.id, next, fresh.version);
        setNotices((slots) =>
          slots.error?.source === "save" ? clearNotice(slots, "error") : slots,
        );
        if (ticked.next !== null) {
          sayRepeated(ticked.next, () => {
            takeBack(row, fresh.text, version);
          });
        }
      } catch (e) {
        const message = errorMessage(e, "save");
        if (message === null) fail(e);
        else report(toNotice(message, "save"));
        await reloadRef.current();
      }
    });
  };

  // ---- Links and open tasks (ADR 0016) ------------------------------------------------------

  /** The note a link's "Create note" made (or found), opened in its level. */
  const createLinked = async (folder: NoteFolder, title: string) => {
    try {
      const made = await createLinkedNote(folder, title);
      reloadFolders();
      await openNote({ folder: { path: made.note.path }, id: made.note.id }, true);
      void reloadRef.current();
    } catch (e) {
      fail(e);
    }
  };

  /** A note a link names, opened in its level (the list of all notes stays as it is). */
  const openInLevel = async (found: LinkTarget, byPerson: boolean) => {
    if (shownScope.kind !== "all") {
      if (found.path === null) {
        setScope({ kind: "general" });
      } else {
        setChosen(found.path);
        rememberProject(found.path);
        setScope({ kind: "project" });
      }
    }
    await openNote({ folder: { path: found.path }, id: found.id }, true, byPerson);
  };

  /** A note under "Links to this note" (ADR 0024): it opens as a followed link does. */
  const openBacklink = (found: LinkTarget) => {
    void openInLevel(found, true);
  };

  /**
   * Follows a link from a note in `from`: the note it names opens in its level (the list of all
   * notes stays as it is), with the titles read anew so a note made a moment ago elsewhere counts.
   * Without one, a calm notice offers "Create note" in the linking note's folder; read only it only
   * says so. `byPerson`: a click here, which may leave unsaved text as `leaveByPerson` does.
   */
  const followLinkFrom = async (title: string, from: NoteFolder, byPerson: boolean) => {
    let known = targetsRef.current ?? [];
    try {
      const fresh = await noteTitles();
      if (Array.isArray(fresh)) {
        known = fresh;
        targetsRef.current = fresh;
        setTargets(fresh);
      }
    } catch {
      // The list held here still answers.
    }
    const found = resolveLink(known, keyOfFolder(from), title);
    if (found !== null) {
      await openInLevel(found, byPerson);
      return;
    }
    if (!writableRef.current || !linkable(title)) {
      inform({ message: t("links.notFound", { title }) });
      return;
    }
    const notice: Notice = {
      message: t("links.notFound", { title }),
      action: {
        label: t("links.create"),
        run: () => {
          setNotices((slots) => clearNotice(slots, "info", notice));
          void createLinked(from, title);
        },
      },
    };
    inform(notice);
  };
  useEffect(() => {
    followLinkFromRef.current = followLinkFrom;
    followLinkRef.current = (title) => {
      const open = noteRef.current;
      const from = open?.folder ?? newFolder ?? GENERAL_FOLDER;
      // A link is followed the way that never drops text (security review N1): a click on a link
      // never counts as the second try of "leave anyway", so two clicks while saving fails keep
      // the note open with its text; the warning with "Copy as Markdown" still says why.
      void (async () => {
        if (!(await leave())) {
          warnUnsaved();
          return;
        }
        await followLinkFrom(title, from, false);
      })();
    };
  });

  /** A task's text in the open tasks: its note opens with the cursor on that line. */
  const openNoteAt = (ref: NoteRef, line: number) => {
    pendingLine.current = { key: noteKey(ref), line };
    void openNote(ref, true);
  };

  /** A source of an answer: its note at the passage, where that stands now. */
  const openSource = async (source: Source, passage: Passage) => {
    const ref: NoteRef = { folder: { path: source.path }, id: source.id };
    try {
      const { text } = await readNote(ref.folder, ref.id);
      openNoteAt(ref, findLine(text, passage));
    } catch (e) {
      fail(e);
    }
  };

  /** An answer of "Ask your notes" as a new private note, by the person's click (ADR 0070). */
  const saveAnswer = async (text: string, title: string) => {
    if (!writable) return;
    const folder = GENERAL_FOLDER;
    try {
      const made = await createNote(folder, title);
      try {
        await writeNote(folder, made.id, text);
      } catch (e) {
        // The answer stays on its page; no empty note stays behind.
        await deleteEmptyNote(folder, made.id).catch(() => null);
        throw e;
      }
      await renameNote(folder, made.id, title, true).catch(fail);
      reloadFolders();
      setQuery("");
      setScope(scopeForFolder(folder));
      await openNote({ folder, id: made.id }, true);
      void reloadRef.current();
    } catch (e) {
      fail(e);
    }
  };

  /**
   * A tick in the open tasks: written by the backend only while the note is at the version the
   * page read (ADR 0016). A note changed meanwhile says so calmly and the page loads again; the
   * open note, saved before the page opened, shows the new text at once.
   */
  const tickTask = async (group: TaskGroup, line: number, done: boolean): Promise<TickResult> => {
    const ref: NoteRef = { folder: { path: group.path }, id: group.id };
    try {
      const written = await setTaskDone(ref.folder, ref.id, line, done, group.version);
      if (isOpen(ref)) void refreshRef.current();
      const { version, previous, next } = written;
      if (next === null || previous === null) return { kind: "done", version };
      sayRepeated(next, () => {
        takeBack(ref, previous, version);
      });
      return { kind: "repeated" };
    } catch (e) {
      if (isChanged(e)) {
        inform({ message: t("tasks.changed", { title: group.title }) });
        return { kind: "changed" };
      }
      const message = errorMessage(e, "action");
      if (message === null) fail(e);
      else report(toNotice(message));
      return { kind: "failed" };
    }
  };

  /**
   * A task moved to another day on the calendar (ADR 0062): the note is read again and written
   * only while it is still at the version the page read, so a note changed meanwhile is never
   * written over and no other line is ever changed. "Undo" brings the old date back.
   */
  const moveTaskDue = async (
    group: TaskGroup,
    task: TaskItem,
    day: string,
  ): Promise<string | null> => {
    if (!writableRef.current || group.onDesktop) return null;
    const ref: NoteRef = { folder: { path: group.path }, id: group.id };
    const changed = () => {
      inform({ message: t("calendar.changed", { title: group.title }) });
    };
    try {
      const fresh = await readNote(ref.folder, ref.id);
      if (fresh.onDesktop) {
        inform({ message: t("calendar.onDesktop") });
        return null;
      }
      const next = fresh.version === group.version && moveDue(fresh.text, task.line, task, day);
      if (next === false || next === null) {
        changed();
        return null;
      }
      const version = await writeNote(ref.folder, ref.id, next, fresh.version);
      setOutsideChanges((n) => n + 1);
      if (isOpen(ref)) void refreshRef.current();
      void reloadRef.current();
      const notice: Notice = {
        message: t("calendar.moved", { date: editorDue(t).format(day) }),
        action: {
          label: t("notes.undo"),
          run: () => {
            setNotices((slots) => clearNotice(slots, "info", notice));
            takeBack(ref, fresh.text, version);
          },
        },
      };
      inform(notice);
      return version;
    } catch (e) {
      if (isChanged(e)) {
        changed();
        return null;
      }
      const message = errorMessage(e, "action");
      if (message === null) fail(e);
      else report(toNotice(message));
      return null;
    }
  };

  const newLockedRef = useRef<() => void>(() => undefined);
  // Shortcuts: Ctrl+Shift+N quick note, F2 rename, and the formatting keys inside the editor.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      // While the command search is open the keys are its own: nothing happens behind it. Printing
      // stays caught, so the WebView never prints the window.
      if (event.target instanceof Element && event.target.closest(".command-palette") !== null) {
        if (matchPrintShortcut(event, PLATFORM)) event.preventDefault();
        return;
      }
      const hub = matchHubShortcut(event, PLATFORM);
      if (hub === "quickNote") {
        event.preventDefault();
        // On the page of the locked notes a new note is a locked one, never a readable file.
        if (view === "locked") {
          newLockedRef.current();
          return;
        }
        // The team level has nowhere to write a note: team notes are written in their project.
        if (writableRef.current && newFolder !== null) {
          setQuery("");
          void startDraft(newFolder, true, true);
        }
        return;
      }
      if (hub === "rename") {
        const open = noteRef.current;
        if (view === "browse" && open?.id != null && !open.onDesktop && writableRef.current) {
          event.preventDefault();
          setRenaming(true);
        }
        return;
      }
      if (matchPrintShortcut(event, PLATFORM)) {
        // Never the WebView's print of the whole window, also in development where the guard
        // lets the key through (browserGuard.ts).
        event.preventDefault();
        // A modal dialog (the shortcuts, the licenses, an import, "Send to Hangar") has the keys
        // while it is open: the note behind it is not what the person looks at. The native
        // <dialog> is the only modal of the notes area; the paper look's open note is a sheet,
        // not a dialog, and prints.
        if (document.querySelector("dialog[open]") !== null) return;
        printOpenRef.current?.();
        return;
      }
      // Searches where the focus is: in the open note. In the list or a search field the keys
      // stay without effect, as they were.
      const find = matchFindShortcut(event, PLATFORM);
      if (find !== null) {
        const run = findOpenRef.current;
        if (run === null || !inNote(editorHost.current, event.target)) return;
        event.preventDefault();
        event.stopPropagation();
        run(find);
        return;
      }
      const target = event.target;
      // Only keys typed into this area's own editor: the page of a shared note has an editor of
      // its own, and the private one behind it must never take its keys (ADR 0021).
      if (!(target instanceof HTMLElement) || !target.closest(".note-editor")) return;
      if (!(editorHost.current?.contains(target) ?? false)) return;
      const action = matchNoteShortcut(event, PLATFORM);
      if (action === null || action === "leave" || action === "newNote") return;
      // Without a selected text Ctrl+K is the command search's (NotesArea.tsx, ADR 0059).
      if (action === "link" && editor.current?.linksSelection() !== true) return;
      event.preventDefault();
      event.stopPropagation();
      editor.current?.format(action);
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
    };
  }, [newFolder, startDraft, view]);

  /**
   * The open note again as its file is now, after the person confirmed in the notice that their
   * change goes. Never without that confirmation.
   */
  const reloadChanged = async () => {
    const open = noteRef.current;
    if (open?.id == null) return;
    try {
      const fresh = await readNote(open.folder, open.id);
      if (noteRef.current !== open) return;
      if (saveTimer.current !== null) {
        window.clearTimeout(saveTimer.current);
        saveTimer.current = null;
      }
      pending.current = null;
      leaveAnyway.current.reset();
      setNotices((slots) => clearNotice(clearNotice(slots, "unsaved"), "error"));
      showNote(fresh, true);
      void reloadRef.current();
    } catch (e) {
      fail(e);
    }
  };

  /** "Changed outside" with "Reload" (asks first) and "Copy as Markdown". */
  const conflictNotice = (): Notice => ({
    message: t("error.changed"),
    source: "save",
    action: {
      label: t("notes.reloadNote"),
      run: () => {
        report({
          message: t("notes.reloadDiscards"),
          source: "save",
          action: {
            label: t("notes.reloadConfirm"),
            run: () => {
              void reloadChanged();
            },
          },
          secondAction: {
            label: t("notes.reloadCancel"),
            run: () => {
              report(conflictNotice());
            },
          },
        });
      },
    },
    secondAction: {
      label: t("notes.copyMarkdown"),
      run: () => {
        // The result shows inside the notice itself, as in the warning on leaving.
        void copyText(textRef.current).then((copied) => {
          setNotices((slots) =>
            slots.error === null
              ? slots
              : {
                  ...slots,
                  error: {
                    ...slots.error,
                    detail: t(copied ? "notes.copied" : "notes.copyFailed"),
                  },
                },
          );
        });
      },
    },
  });

  // The one helpful button of an error (errors.ts) does what its label says.
  useEffect(() => {
    changedNotice.current = conflictNotice;
    errorActions.current = {
      openFolder: () => {
        void revealNotesFolder(noteRef.current?.folder ?? newFolder ?? GENERAL_FOLDER).catch(fail);
      },
      reload: () => {
        setNotices((slots) => clearNotice(slots, "error"));
        reloadFolders();
        void reloadRef.current();
        // The archive's page loads again too (a note gone from it, `not-found`).
        setOutsideChanges((n) => n + 1);
      },
      retry: () => {
        void flush();
      },
    };
  });

  // ---- What the list shows ---------------------------------------------------------------------

  const sortedList = useMemo(
    () => (list === null ? null : sortRows(list, listSort, language)),
    [list, listSort, language],
  );
  const sortedHits = useMemo(
    () => (hits === null ? null : sortRows(hits.rows, listSort, language)),
    [hits, listSort, language],
  );
  const searching = query.trim() !== "";
  /** The search holds filters (ADR 0025): "nothing found" then says "matches", not "contains". */
  const searchFiltered = searched.filters !== null;
  const shownHits =
    searching &&
    sortedHits !== null &&
    hits?.query === query.trim() &&
    hits.text === searchText &&
    hits.wantsTasks === wantsTasks
      ? filteredRows(sortedHits, searched.filters, (row) => ({
          color: row.color,
          onDesktop: row.onDesktop,
          project: row.folder.path === null ? null : folderName(row.folder.path),
          categories: row.categories,
          pinned: row.pinned,
          archived: row.archived,
          hasTasks: hits.withTasks?.has(taskNoteKey(row.folderKey, row.id)) ?? false,
        }))
      : null;
  /** `has:tasks` could not read every note: the list may miss some (said once the answer is in). */
  const tasksCut = shownHits !== null && wantsTasks && hits?.cut === true;
  const allRows = cards.shown(shownHits ?? (searching ? [] : (sortedList ?? [])));
  /** The chosen categories that still exist. */
  const shownCategories = liveChoice(chosenCategories, categories);
  // Any chosen color and any chosen category; each count says what a click on it would show.
  const visible = filterByCategories(filterByColors(allRows, colors), shownCategories);
  const categoryNotes = categoryCounts(filterByColors(allRows, colors));
  const filtered = colors.size > 0 || shownCategories.size > 0;
  /** Names what `visible` shows (area, search, filters); a list loaded again keeps the name. */
  const shownView = JSON.stringify([
    loadedKey,
    searching ? [shownHits === null, query.trim()] : null,
    [...colors].sort(),
    [...shownCategories].sort(),
  ]);
  /** Rows name their project only where notes of several projects meet: All, and the search. */
  const listLines: ListLines = settings?.listLines ?? 2;
  const noteTint: NoteTint = settings?.noteTint ?? "calm";
  const showProject = shownScope.kind === "all" || searching;

  /** How many notes a scope holds, once the folders are known. */
  const knownCount = (folder: NoteFolder): number | undefined =>
    folders.length === 0
      ? undefined
      : (folders.find((info) => sameFolder({ path: info.path }, folder))?.noteCount ?? 0);
  const allCount =
    folders.length === 0 ? undefined : folders.reduce((sum, info) => sum + info.noteCount, 0);
  /** Notes in the archive, in every scope: a window holding only those is not empty (ADR 0032). */
  const archivedCount = folders.reduce((sum, info) => sum + (info.archivedCount ?? 0), 0);
  /** The shown scope's folders, with those that hold only archived notes (archive, trash). */
  const fullFolders = scopeFolders(shownScope, project, withArchived(folders));

  /**
   * Nothing written anywhere yet: the window shows one invitation to write and nothing else (no
   * search, no filter, no second "New note"). An empty area while other areas hold notes is not
   * this; its list says so and offers "New note" there.
   */
  const emptyMode =
    view === "browse" &&
    !searching &&
    !filtered &&
    !listFailed &&
    list !== null &&
    list.length === 0 &&
    note === null &&
    archivedCount === 0 &&
    (allCount === undefined || allCount === 0);

  /** The introduction (ADR 0064), in place of the empty state of a person new to the app. */
  const introState = {
    waits: settings?.intro === true,
    ended: introEnded,
    writable,
    notes: allCount,
    archived: archivedCount,
  };
  const introShows = introShown(introState, emptyMode && canCreate);
  const storeIntroEnd = (onError: (error: unknown) => void) => {
    setIntroEnded(true);
    if (settings === null) return;
    setSettings(settingsWith(settings, app.look, { intro: false }))
      .then(app.applySaved)
      .catch(onError);
  };
  const introIsOver = introOver(introState);
  const endIntroRef = useRef(storeIntroEnd);
  useEffect(() => {
    endIntroRef.current = storeIntroEnd;
  });
  useEffect(() => {
    // Nobody asked for this, so a failed save stays quiet; the next start tries again.
    if (introIsOver) endIntroRef.current(() => undefined);
  }, [introIsOver]);
  const skipIntro = () => {
    storeIntroEnd(fail);
    // The button goes with the introduction; "New note" stands where it stood.
    requestAnimationFrame(() => {
      document.querySelector<HTMLElement>('[data-focus-id="new"]')?.focus();
    });
  };

  /**
   * The projects of the sidebar and of the project menu: every working folder with notes, the one
   * Hangar Note was opened for and the one the "Project" level shows (even while they have none,
   * so their empty level can be reached), by name.
   */
  const projectFolders = folders
    .flatMap((info): { path: string; name: string | null; count: number | undefined }[] =>
      info.path === null || info.noteCount === 0
        ? []
        : [{ path: info.path, name: info.name, count: info.noteCount }],
    )
    .concat(
      [opened, project?.path ?? null].flatMap((path) =>
        path === null ||
        folders.some(
          (info) =>
            info.path !== null && info.noteCount > 0 && sameFolder({ path: info.path }, { path }),
        )
          ? []
          : [{ path, name: null, count: knownCount({ path }) }],
      ),
    )
    .filter(
      (entry, index, all) =>
        all.findIndex((other) => sameFolder({ path: other.path }, { path: entry.path })) === index,
    )
    .map((entry) => ({ ...entry, label: entry.name ?? folderName(entry.path) }))
    .sort((a, b) => a.label.localeCompare(b.label, language));

  /** The sidebar's entries in its order: "All notes", then the projects. */
  const scopeEntries: ScopeEntry[] = [
    {
      key: "all",
      scope: { kind: "all" },
      group: "main",
      path: null,
      label: t("note.allNotes"),
      title: t("notes.scopeAllTip"),
      count: allCount,
    },
    ...projectFolders.map((entry) => ({
      key: `folder:${entry.path}`,
      scope: { kind: "project" } as const,
      group: "project" as const,
      path: entry.path,
      label: entry.label,
      title: entry.path,
      count: entry.count,
    })),
  ];
  /**
   * The team level: every project of the sidebar asked for its team notes while it shows
   * (teamOverview.ts), by the scope key the "Shared" group would use for it.
   */
  const team = useTeamLevel({
    shown: shownScope.kind === "team",
    candidates: teamCandidates(projectFolders, (path) =>
      sharedFolderKey({ path }, status, folders),
    ),
    t,
  });
  const projectName =
    project === null
      ? null
      : (projectFolders.find((entry) => sameFolder({ path: entry.path }, project))?.label ??
        folderName(project.path ?? ""));
  const shownScopeLabel =
    shownScope.kind === "all"
      ? t("note.allNotes")
      : shownScope.kind === "general"
        ? t("level.privateTitle")
        : shownScope.kind === "team"
          ? t("team.title")
          : (projectName ?? t("level.project"));
  /** Is `entry` what the notes show now? A project only while the "Project" level shows it. */
  const isShownScope = (entry: ScopeEntry) =>
    entry.path === null
      ? shownScope.kind === "all"
      : shownScope.kind === "project" && isProject({ path: entry.path }, project);

  /** The three level tabs, the project one named after its project. */
  const levelTabs: LevelTab[] = LEVELS.map((each, index) => {
    const keys = levelShortcutLabel(index + 1, PLATFORM, t);
    switch (each) {
      case "private":
        return {
          level: each,
          label: t("level.private"),
          short: t("level.private"),
          title: `${t("notes.scopeGeneralTip")}\n${keys}`,
        };
      case "project":
        return {
          level: each,
          label:
            projectName === null
              ? t("level.project")
              : t("level.projectNamed", { name: projectName }),
          short: t("level.project"),
          title: `${project?.path ?? t("level.projectTip")}\n${keys}`,
        };
      case "team":
        return {
          level: each,
          label: t("level.team"),
          short: t("level.team"),
          title: `${t("level.teamTip")}\n${keys}`,
        };
    }
  });

  const projectLabel = (folder: NoteFolder) =>
    folder.path === null ? general : folderName(folder.path);
  const progressText = (progress: ChecklistProgress) =>
    t("notes.progress", { done: progress.done, total: progress.total });
  const shownTitle =
    note === null
      ? ""
      : note.id === null
        ? // A draft of the note of the day has its date as its title from the start.
          (stats.autoTitle ?? (note.title === "" ? t("notes.quickNote") : note.title))
        : (stats.autoTitle ?? note.title);
  /**
   * The large title is left out where it would only repeat the first line: a note whose title
   * follows its first line (a new one, "Note 3", a title taken from the text) or whose first line
   * reads as its title. F2 and "Rename" still show the title field.
   */
  const titleShown =
    note !== null &&
    (renaming ||
      !(
        (note.id === null && note.title === "") ||
        note.autoTitled ||
        isUntitled(note.title, UNTITLED_BASES) ||
        stats.autoTitle !== null ||
        stats.firstTitle === note.title
      ));
  const quickKeys = hubShortcutLabel("quickNote", PLATFORM, t);

  const visibleKeys = visible.map((row) => noteKey(row));
  const activeKey = note?.id != null ? noteKey({ folder: note.folder, id: note.id }) : null;
  /** The row that is reached with Tab; the others are reached with the arrow keys. */
  const rovingKey =
    focusKey !== null && visibleKeys.includes(focusKey)
      ? focusKey
      : activeKey !== null && visibleKeys.includes(activeKey)
        ? activeKey
        : (visibleKeys[0] ?? null);

  /** The rows as they stand on the page, in reading order. */
  const orderedRows = () =>
    [...rows.current.values()]
      .filter((row) => row.isConnected)
      .sort((a, b) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1));

  const moveRowFocus = (index: number, step: number) => {
    const ordered = orderedRows();
    const next = ordered[index + step];
    if (next) next.focus();
    else if (index + step < 0) searchInput.current?.focus();
  };

  /** The element of a row that opens it, for the roving focus and the menus' anchor. */
  const registerRow = (key: string) => (element: HTMLElement | null) => {
    if (element) rows.current.set(key, element);
    else rows.current.delete(key);
  };

  /**
   * Arrow keys, Delete and the menu key on a row (or a card's title), in every look. `nearest` comes
   * from the paper look's cards, where Home and End go to the first and the last one: the nearest
   * card in a direction on the free board, `null` while they stand in one column.
   */
  const onRowKeyDown = (
    row: Row,
    index: number,
    event: React.KeyboardEvent<HTMLElement>,
    nearest?: ((direction: Direction) => string | null) | null,
  ) => {
    // Shift and an arrow extend the selection instead of only moving the focus (ADR 0033).
    if (selection.onKey(row, index, event, nearest)) return;
    const direction = arrowDirection(event);
    if (nearest && direction !== null) {
      event.preventDefault();
      const next = nearest(direction);
      if (next !== null) focusRow(next);
      // Up from the top of the board into the search, as from the first row of a list.
      else if (direction === "up") searchInput.current?.focus();
      return;
    }
    const step =
      event.key === "ArrowRight"
        ? 1
        : event.key === "ArrowLeft"
          ? -1
          : event.key === "ArrowDown"
            ? 1
            : event.key === "ArrowUp"
              ? -1
              : 0;
    if (step !== 0) {
      event.preventDefault();
      moveRowFocus(index, step);
      return;
    }
    if (nearest !== undefined && (event.key === "Home" || event.key === "End")) {
      event.preventDefault();
      const ordered = orderedRows();
      (event.key === "Home" ? ordered[0] : ordered[ordered.length - 1])?.focus();
      return;
    }
    const action = matchRowShortcut(event);
    if (action === "delete" && writable) {
      event.preventDefault();
      // On one of several selected notes Delete takes them all, with one "Undo".
      if (selection.covers(row)) selection.remove();
      else void deleteRef(row, row.title);
    } else if (action === "menu") {
      event.preventDefault();
      setMenu({ kind: "row", anchor: event.currentTarget, row });
    }
  };

  /** A right click anywhere on a row opens its menu at the pointer. */
  const onRowContextMenu = (row: Row, event: React.MouseEvent<HTMLElement>) => {
    event.preventDefault();
    const anchor = rows.current.get(noteKey(row));
    if (!anchor) return;
    anchor.focus();
    setMenu({ kind: "row", anchor, row, at: { x: event.clientX, y: event.clientY } });
  };

  /** Opens a menu at its button, or closes it when that one is open already. */
  const toggleMenu = (
    kind: Exclude<
      MenuKind,
      "row" | "rowColor" | "navColor" | "navCategory" | "navSearch" | "sharedColor"
    >,
    event: React.MouseEvent<HTMLElement>,
  ) => {
    const anchor = event.currentTarget;
    setMenu((open) => (open?.kind === kind ? null : { kind, anchor }));
  };

  /** Opens a menu at `anchor` from the keyboard (the project tab's Down and Enter). */
  const openMenu = (
    kind: Exclude<
      MenuKind,
      "row" | "rowColor" | "navColor" | "navCategory" | "navSearch" | "sharedColor"
    >,
    anchor: HTMLElement,
  ) => {
    setMenu({ kind, anchor });
  };

  /** A sidebar color's menu: at the pointer for a right click, else below its row. */
  const openColorMenu = (color: NoteColor, anchor: HTMLElement, at?: { x: number; y: number }) => {
    if (!renamable(color)) return;
    setMenu({ kind: "navColor", anchor, color, ...(at === undefined ? {} : { at }) });
  };

  const openRowColors = (row: Row, anchor: HTMLElement) => {
    setMenu({ kind: "rowColor", anchor, row });
  };

  /** A row's whole menu at its "…" button (a card of the paper look). */
  const openRowMenu = (row: Row, anchor: HTMLElement) => {
    setMenu({ kind: "row", anchor, row });
  };

  const menuOpen = (kind: MenuKind, row?: Row) =>
    menu?.kind === kind && (row === undefined || ("row" in menu && menu.row === row));

  /**
   * The focus after something that held it went away (a notice and its buttons): the editor of
   * the open note, else its row, else the search or "New note".
   */
  const restoreFocus = () => {
    const open = noteRef.current;
    if (open !== null && !open.onDesktop && editor.current && editorHost.current?.isConnected) {
      editor.current.focus();
      return;
    }
    focusRow(activeKey ?? rovingKey);
  };

  const closeMenu = (reason: "done" | "dismiss") => {
    const open = menu;
    setMenu(null);
    if (open === null) return;
    if (reason === "dismiss") {
      open.anchor.focus();
      return;
    }
    // After a choice the focus goes back to where the menu came from, unless the choice moved it
    // somewhere on purpose (the rename field, the trash).
    requestAnimationFrame(() => {
      const active = document.activeElement;
      if (active !== null && active !== document.body) return;
      if (open.anchor.isConnected) open.anchor.focus();
      else restoreFocus();
    });
  };

  /**
   * The colors as rows of 32 px targets, the chosen one with a ring and a check mark;
   * none is chosen where the notes it acts on differ (a selection, ADR 0033).
   */
  const swatchGroup = (chosen: NoteColor | null, onPick: (color: NoteColor) => void) => (
    <div className="menu-colors">
      <p className="menu-heading" aria-hidden="true">
        {t("notes.color")}
      </p>
      <div className="menu-swatches" role="group" aria-label={t("notes.color")}>
        {paletteColors(ownColors, chosen === null ? [] : [chosen]).map((color) => {
          const name = colorName(color, colorNames, t);
          const on = color === chosen;
          return (
            <button
              key={color}
              type="button"
              role="menuitemradio"
              aria-checked={on}
              className={on ? "menu-swatch on" : "menu-swatch"}
              title={name}
              aria-label={name}
              onClick={() => {
                closeMenu("done");
                onPick(color);
              }}
            >
              <span className="swatch-dot" style={dotStyle(color)}>
                {on && <CheckIcon size={12} />}
              </span>
            </button>
          );
        })}
        {ownColors.length < MAX_OWN_COLORS && (
          <button
            type="button"
            role="menuitem"
            className="menu-swatch"
            title={t("colorPicker.new")}
            aria-label={t("colorPicker.new")}
            aria-haspopup="dialog"
            onClick={() => {
              closeMenu("done");
              setPicking({ pick: onPick, anchor: menu?.anchor ?? null });
            }}
          >
            <span className="swatch-dot add">
              <PlusIcon size={12} />
            </span>
          </button>
        )}
      </div>
    </div>
  );

  /** Stores the picked color in the palette, then gives it to what the menu was opened for. */
  const savePicked = async (color: CustomColor) => {
    const saved = await addOwnColor(color);
    if (saved) app.applySaved(saved);
    picking?.pick(color);
  };

  /** Whether a color can be renamed: a fixed one, or an own one still in the palette. */
  const renamable = (color: NoteColor) =>
    !isCustomColor(color) || ownColors.some((own) => own.color === color);

  // ---- Moving a part into its own note, merging notes (ADR 0075) ------------------------------

  const restructure = useRestructure({
    t,
    language,
    writable: () => writableRef.current,
    editor: () => editor.current,
    open: () => {
      const open = noteRef.current;
      return open?.id == null || open.onDesktop ? null : { folder: open.folder, id: open.id };
    },
    flush,
    version: (ref) => (base.current?.key === noteKey(ref) ? base.current.version : null),
    release: async (refs) => (await releaseOpen(refs, "delete")).ok,
    reload: async () => {
      reloadFolders();
      reloadCategories();
      setOutsideChanges((n) => n + 1);
      await reloadRef.current();
      await refreshRef.current();
    },
    openNote: async (ref) => {
      await openNote(ref, true);
    },
    inform,
    report,
    dismiss: (notice) => {
      setNotices((slots) => clearNotice(slots, "info", notice));
    },
    fail,
    place: projectLabel,
  });
  useEffect(() => {
    splitRef.current = restructure.split;
  });

  // ---- The selection of notes (ADR 0033) -----------------------------------------------------

  /**
   * Before notes go into the archive or the trash: a card's tick on its way lands first, and the
   * open note, when it is among `refs`, is saved. Archiving leaves it as `changeArchive` does (a
   * new note titled from its first line, an empty new one dropped); deleting closes it, as
   * `deleteRef` does. `ok` is false when it could not be saved: then nothing may change.
   */
  const releaseOpen = async (
    refs: readonly NoteRef[],
    mode: "archive" | "delete",
  ): Promise<{ ok: boolean; gone: NoteRef[] }> => {
    await taskQueue.current;
    const before = noteRef.current;
    if (before?.id == null || !refs.some((ref) => isOpen(ref))) return { ok: true, gone: [] };
    const ref: NoteRef = { folder: before.folder, id: before.id };
    if (mode === "delete") {
      if (!(await flush())) return { ok: false, gone: [] };
      show(null, "", false);
      setPane("list");
      return { ok: true, gone: [] };
    }
    const goes =
      !before.onDesktop &&
      textRef.current.trim() === "" &&
      (before.autoTitled || before.today !== undefined || before.branch !== undefined);
    if (!(await leave())) return { ok: false, gone: [] };
    if (goes) {
      // It held nothing and is gone: nothing to archive.
      show(null, "", false);
      setPane("list");
      return { ok: true, gone: [ref] };
    }
    return { ok: true, gone: [] };
  };

  /** The open note, archived with the others, closes once what was typed meanwhile is saved. */
  const closeOpen = async (refs: readonly NoteRef[]) => {
    if (!refs.some((ref) => isOpen(ref))) return;
    if ((await flush()) && refs.some((ref) => isOpen(ref))) {
      show(null, "", false);
      setPane("list");
    }
  };

  /** The open note's color follows a color set from the selection. */
  const setOpenColor = (ref: NoteRef, color: NoteColor) => {
    const open = noteRef.current;
    if (open?.id == null || !sameNote({ folder: open.folder, id: open.id }, ref)) return;
    const next = { ...open, color };
    noteRef.current = next;
    setNote(next);
  };

  const selection = useSelection({
    t,
    language,
    theme,
    writable,
    writableRef,
    rows: visible,
    context: contextKey({
      view,
      scope: shownScope.kind === "project" ? `project:${projectPath ?? ""}` : shownScope.kind,
      query,
      colors,
      categories: shownCategories,
    }),
    categories,
    inform,
    report,
    dismiss: (kind, notice) => {
      setNotices((slots) => clearNotice(slots, kind, notice));
    },
    fail,
    releaseOpen,
    closeOpen,
    setOpenColor,
    holdReloads: () => {
      reloadsHeld.current = true;
    },
    afterBulk: async () => {
      reloadsHeld.current = false;
      reloadFolders();
      reloadCategories();
      setOutsideChanges((n) => n + 1);
      await reloadRef.current();
    },
    focusRow,
    merge: restructure.askMerge,
  });

  /** A click on a row: with Ctrl or Shift it chooses the note, else it opens it. */
  const onRowClick = (row: Row, event: React.MouseEvent<HTMLElement>) => {
    if (selection.onClick(row, event)) return;
    void openNote(row, !row.onDesktop);
  };

  /** A note on the desktop is not in the archive (ADR 0032): the list and the counts follow. */
  const afterDesktop = () => {
    reloadFolders();
    setOutsideChanges((n) => n + 1);
  };

  const rowToDesktop = (row: Row, place = toDesktop) => {
    if (isOpen(row) && !row.onDesktop) {
      void putOnDesktop(place);
      return;
    }
    // A tick on its card is written first; the sticky note then reads the note with it.
    void taskQueue.current
      .then(() => place(row.folder, row.id))
      .then(() => reloadRef.current())
      .then(afterDesktop)
      .catch(fail);
  };

  const renameRow = (row: Row) => {
    void (isOpen(row) ? Promise.resolve() : openNote(row, false)).then(() => {
      if (isOpen(row) && writableRef.current) setRenaming(true);
    });
  };

  /**
   * Pins a row's note to the top or lets it go (ADR 0015): shown at once, the list sorted again,
   * then the stored state.
   */
  const setRowPinned = (row: Row, pinned: boolean) => {
    if (!writableRef.current) return;
    const shown = (other: Row) => (sameNote(other, row) ? { ...other, pinned } : other);
    setList((old) => (old === null ? old : pinnedFirst(byLastChange(old.map(shown)))));
    setHits((old) => (old === null ? old : { ...old, rows: old.rows.map(shown) }));
    void setNotePinned(row.folder, row.id, pinned)
      .catch(fail)
      .finally(() => void reloadRef.current());
  };

  /**
   * Moves a note into the archive or brings it back (ADR 0032), then the notice with "Undo" for
   * the opposite step. The open note is saved first and closed when it goes: a note the list does
   * not show is not left in the editor. Answers whether the state changed.
   */
  const changeArchive = async (
    ref: NoteRef,
    title: string,
    archived: boolean,
    undoable = true,
  ): Promise<boolean> => {
    if (!writableRef.current) return false;
    try {
      let shownTitle = title;
      if (archived && isOpen(ref)) {
        // As on leaving: saved, a new note titled from its first line, an empty new note dropped.
        const before = noteRef.current;
        const goes =
          before !== null &&
          !before.onDesktop &&
          textRef.current.trim() === "" &&
          (before.autoTitled || before.today !== undefined || before.branch !== undefined);
        if (!(await leave())) return false;
        if (goes) {
          // It held nothing and is gone: nothing to archive.
          show(null, "", false);
          setPane("list");
          void reloadRef.current();
          reloadFolders();
          return false;
        }
        shownTitle = noteRef.current?.title ?? title;
      }
      const nextKey = archived ? neighbourKey(ref) : null;
      // A tick on its card lands before the note leaves the list, not after it.
      await taskQueue.current;
      // What was typed while this waited is saved before the note changes places.
      if (archived && isOpen(ref) && !(await flush())) return false;
      await setNoteArchived(ref.folder, ref.id, archived);
      const open = noteRef.current;
      if (open?.id != null && isOpen(ref)) {
        const next = { ...open, archived };
        noteRef.current = next;
        setNote(next);
        // Closed only now that it is archived, and only if it is still the open note and what
        // was typed meanwhile is saved too.
        if (archived && (await flush()) && isOpen(ref)) {
          show(null, "", false);
          setPane("list");
        }
      }
      await reloadRef.current();
      reloadFolders();
      setOutsideChanges((n) => n + 1);
      const notice: Notice = {
        message: t(archived ? "archive.archived" : "archive.restored", { title: shownTitle }),
        ...(undoable
          ? {
              action: {
                label: t("notes.undo"),
                run: () => {
                  setNotices((slots) => clearNotice(slots, "info", notice));
                  void changeArchive(ref, shownTitle, !archived, false).then(() => {
                    requestAnimationFrame(() => {
                      focusRow(noteKey(ref));
                    });
                  });
                },
              },
            }
          : {}),
      };
      inform(notice);
      if (archived) {
        requestAnimationFrame(() => {
          focusRow(nextKey);
        });
      }
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  };

  /** "Move to archive" or "Bring back" in a menu: private notes only, and only while writable. */
  const archiveItem = (ref: NoteRef, title: string, archived: boolean): MenuItem[] =>
    !writable
      ? []
      : [
          {
            type: "action",
            key: archived ? "unarchive" : "archive",
            label: t(archived ? "archive.restore" : "archive.move"),
            icon: <ArchiveIcon size={14} />,
            run: () => {
              void changeArchive(ref, title, !archived);
            },
          },
        ];

  const pinItem = (row: Row | undefined): MenuItem[] =>
    row === undefined || !writable
      ? []
      : [
          {
            type: "action",
            key: "pin",
            label: t(row.pinned ? "pin.unpin" : "pin.pin"),
            icon: <PinIcon size={14} />,
            run: () => {
              setRowPinned(row, !row.pinned);
            },
          },
        ];

  /** "Use as inbox note" (ADR 0068): one private note that the clipboard is appended to. */
  const inboxItem = (row: Row | undefined): MenuItem[] =>
    row === undefined || !writable || row.archived
      ? []
      : [
          {
            type: "action",
            key: "inbox",
            label: t(row.inbox === true ? "inbox.stop" : "inbox.use"),
            icon: <InboxIcon size={14} />,
            run: () => {
              void setNoteInbox(row.folder, row.id, row.inbox !== true)
                .catch(fail)
                .finally(() => void reloadRef.current());
            },
          },
        ];

  /** "Save as template": the note as it is saved, under its title (ADR 0015). */
  const saveAsTemplate = (ref: NoteRef) => {
    withSaved(ref, async (folder, id) => {
      const made = await saveTemplate(folder, id);
      setTemplates((old) => [...old.filter((each) => each.id !== made.id), made]);
      inform({ message: t("templates.saved", { name: made.name }) });
    });
  };

  /** "Earlier versions" of a note (ADR 0019); also while read only, to look at them. */
  const versionsItem = (ref: NoteRef): MenuItem[] => [
    {
      type: "action",
      key: "versions",
      label: t("versions.open"),
      icon: <HistoryIcon size={14} />,
      run: () => {
        openVersions(ref);
      },
    },
  ];

  /**
   * "Send to Hangar": only while Hangar is installed, also read only (it only reads the note).
   * Saved first, as Hangar gets the note as it is saved; a note that could not be saved stays
   * here, its notice says why.
   */
  const hangarItem = (ref: NoteRef, folderKey: string | null): MenuItem[] =>
    hangar.installed
      ? [
          {
            type: "action",
            key: "hangar",
            label: t("hangar.send"),
            icon: <SendIcon size={14} />,
            run: () => {
              void (isOpen(ref) ? flush() : taskQueue.current.then(() => true))
                .then((saved) => {
                  if (saved) setHangarTarget({ ...ref, folderKey });
                })
                .catch(fail);
            },
          },
        ]
      : [];

  const templateItem = (ref: NoteRef): MenuItem[] =>
    writable
      ? [
          {
            type: "action",
            key: "saveTemplate",
            label: t("templates.save"),
            icon: <TemplateIcon size={14} />,
            run: () => {
              saveAsTemplate(ref);
            },
          },
        ]
      : [];

  /** The arrow beside "New note": the built-in templates, the person's own, and where to manage them. */
  const newFromItems = (): MenuItem[] => [
    ...BUILT_IN_TEMPLATES.map((template): MenuItem => ({
      type: "action",
      key: `builtIn:${template.id}`,
      label: t(template.name),
      run: () => {
        newNoteFrom({ kind: "builtIn", template });
      },
    })),
    ...(templates.length === 0
      ? []
      : [
          { type: "separator" as const, key: "sep-own" },
          {
            type: "custom" as const,
            key: "own-heading",
            content: (
              <p className="menu-heading" aria-hidden="true">
                {t("templates.own")}
              </p>
            ),
          },
          ...templates.map((template): MenuItem => ({
            type: "action",
            key: `own:${template.id}`,
            label: template.name,
            run: () => {
              newNoteFrom({ kind: "own", template });
            },
          })),
        ]),
    { type: "separator", key: "sep-manage" },
    {
      type: "action",
      key: "manage",
      label: t("templates.manage"),
      icon: <GearIcon size={14} />,
      run: () => {
        openPlace("settings");
      },
    },
  ];

  /** What can be done with a note's file, the open one from its "…", any one from its row. */
  const fileItems = (ref: NoteRef): MenuItem[] => [
    {
      type: "action",
      key: "copy",
      label: t("notes.copyMarkdown"),
      run: () => {
        withSaved(ref, async (folder, id) => {
          await copyNote(folder, id);
          inform({ message: t("notes.copied") });
        });
      },
    },
    {
      type: "action",
      key: "export",
      label: t("notes.export"),
      run: () => {
        withSaved(ref, async (folder, id) => {
          const exported = await exportNote(folder, id);
          if (exported === null) return;
          const { path, missingImages: count } = exported;
          const missing = pluralKey(language, "image.exportMissing", count);
          inform({
            message: t("notes.exported", { path }),
            ...(count > 0 ? { detail: t(missing, { count }) } : {}),
          });
        });
      },
    },
    {
      type: "action",
      key: "print",
      label: t("notes.print"),
      // Ctrl+P prints the open note only, so only its entry names the key.
      ...(isOpen(ref) ? { shortcut: printShortcutLabel(PLATFORM, t) } : {}),
      run: () => {
        printNote(ref);
      },
    },
    {
      type: "action",
      key: "reveal",
      label: t(revealKey()),
      run: () => {
        withSaved(ref, (folder, id) => revealNote(folder, id).then(() => undefined));
      },
    },
  ];

  /**
   * "Move to shared notes": a private note of the project shown, while its shared notes are open
   * and the note is edited here (a note on the desktop has its sticky note as its editor).
   */
  const sharedMoveItem = (ref: NoteRef, title: string, onDesktop: boolean): MenuItem[] =>
    shared.canMoveIn &&
    writable &&
    !onDesktop &&
    ref.folder.path !== null &&
    isProject(ref.folder, project)
      ? [
          {
            type: "action",
            key: "moveToShared",
            label: t("sharedNotes.moveToShared"),
            run: () => {
              void shared.moveIn(ref, title);
            },
          },
        ]
      : [];

  /** "Lock note" (ADR 0053): over to the locked notes, which ask first, once they are open. */
  const lockItem = (ref: NoteRef, title: string): MenuItem[] =>
    writable
      ? [
          {
            type: "action",
            key: "lock",
            label: t("locked.lockNote"),
            icon: <LockIcon size={14} />,
            run: () => {
              void (async () => {
                if (isOpen(ref) && !(await flush())) return;
                const { text } = await readNote(ref.folder, ref.id);
                const reminders = hasReminders(text);
                openPlace("locked", () => {
                  locked.aim({ folder: ref.folder, id: ref.id, title, reminders });
                });
              })().catch(fail);
            },
          },
        ]
      : [];

  const deleteItem = (run: () => void): MenuItem[] =>
    writable
      ? [
          { type: "separator", key: "sep-delete" },
          {
            type: "action",
            key: "delete",
            label: t("notes.delete"),
            shortcut: t("key.delete"),
            danger: true,
            run,
          },
        ]
      : [];

  const openColorItems = (): MenuItem[] =>
    note?.id == null
      ? []
      : [{ type: "custom", key: "colors", content: swatchGroup(note.color, pickOpenColor) }];

  /** The open note's row, for its categories. */
  const openRow = (): Row | undefined =>
    note?.id == null
      ? undefined
      : allRows.find((row) => sameNote(row, { folder: note.folder, id: note.id ?? "" }));

  /**
   * "Untick all" (ADR 0024): only while the open note can be written here and has a ticked task.
   * The editor makes it one change, so Ctrl+Z (or "Undo" in the notice) brings every tick back.
   */
  const untickItem = (): MenuItem[] =>
    writable &&
    note?.id != null &&
    !note.onDesktop &&
    editor.current !== null &&
    checklistProgress(textRef.current).done > 0
      ? [
          {
            type: "action",
            key: "untickAll",
            label: t("tasks.untickAll"),
            run: () => {
              const open = editor.current;
              if (open === null || open.untickAll() === 0) return;
              const after = textRef.current;
              computeStats(after, noteRef.current);
              setPreviewTick((tick) => tick + 1);
              const notice: Notice = {
                message: t("tasks.unticked"),
                action: {
                  label: t("notes.undo"),
                  run: () => {
                    setNotices((slots) => clearNotice(slots, "info", notice));
                    // Only the untick itself: anything typed since stays as it is.
                    if (editor.current === open && textRef.current === after) open.edit("undo");
                  },
                },
              };
              inform(notice);
            },
          },
        ]
      : [];

  const noteMenu = (withColors: boolean): MenuItem[] =>
    note?.id == null
      ? []
      : [
          ...(withColors
            ? [...openColorItems(), { type: "separator" as const, key: "sep-colors" }]
            : []),
          ...(withColors ? categoryItems(openRow()) : []),
          {
            type: "action",
            key: "attach",
            label: t("notes.attachAsTab"),
            run: () => {
              const open = noteRef.current;
              if (open?.id == null) return;
              if (open.onDesktop) void attachTab(open.folder, open.id).catch(fail);
              else void putOnDesktop(attachTab);
            },
          },
          ...pinItem(openRow()),
          ...inboxItem(openRow()),
          ...archiveItem({ folder: note.folder, id: note.id }, note.title, note.archived ?? false),
          ...(writable && !note.onDesktop
            ? [
                {
                  type: "action" as const,
                  key: "rename",
                  label: t("notes.rename"),
                  shortcut: "F2",
                  run: () => {
                    setRenaming(true);
                  },
                },
              ]
            : []),
          ...(note.onDesktop
            ? []
            : [
                {
                  type: "action" as const,
                  key: "find",
                  label: t("find.menu"),
                  icon: <SearchIcon size={14} />,
                  shortcut: findShortcutLabel("find", PLATFORM, t),
                  run: () => {
                    findOpenRef.current?.("find");
                  },
                },
              ]),
          ...untickItem(),
          ...versionsItem({ folder: note.folder, id: note.id }),
          ...hangarItem(
            { folder: note.folder, id: note.id },
            note.folderKey ?? keyOfFolder(note.folder),
          ),
          ...(canEdit && !preview
            ? [
                {
                  type: "action" as const,
                  key: "attachFile",
                  label: t("files.attach"),
                  run: () => {
                    editor.current?.attachFile();
                  },
                },
              ]
            : []),
          ...(canEdit && !preview
            ? [
                {
                  type: "action" as const,
                  key: "split",
                  label: t("restructure.splitItem"),
                  run: restructure.split,
                },
              ]
            : []),
          ...templateItem({ folder: note.folder, id: note.id }),
          ...sharedMoveItem({ folder: note.folder, id: note.id }, note.title, note.onDesktop),
          ...lockItem({ folder: note.folder, id: note.id }, note.title),
          ...fileItems({ folder: note.folder, id: note.id }),
          ...deleteItem(deleteCurrent),
        ];

  const rowMenu = (row: Row): MenuItem[] => [
    {
      type: "custom",
      key: "colors",
      content: swatchGroup(row.color, (color) => {
        pickColor(row, color);
      }),
    },
    { type: "separator", key: "sep-colors" },
    ...categoryItems(row),
    {
      type: "action",
      key: "desktop",
      label: t(row.onDesktop ? "notes.bringToFront" : "notes.toDesktop"),
      icon: <DesktopIcon size={14} />,
      run: () => {
        rowToDesktop(row);
      },
    },
    {
      type: "action",
      key: "attach",
      label: t("notes.attachAsTab"),
      run: () => {
        rowToDesktop(row, attachTab);
      },
    },
    ...pinItem(row),
    ...inboxItem(row),
    ...archiveItem(row, row.title, row.archived),
    ...(writable && !row.onDesktop
      ? [
          {
            type: "action" as const,
            key: "rename",
            label: t("notes.rename"),
            shortcut: "F2",
            run: () => {
              renameRow(row);
            },
          },
        ]
      : []),
    ...hangarItem({ folder: row.folder, id: row.id }, row.folderKey),
    ...templateItem(row),
    ...sharedMoveItem(row, row.title, row.onDesktop),
    ...lockItem({ folder: row.folder, id: row.id }, row.title),
    ...fileItems(row),
    ...deleteItem(() => {
      void deleteRef(row, row.title);
    }),
  ];

  // ---- Categories (ADR 0011) -------------------------------------------------------------------

  /** Says why categories cannot change right now. */
  const categoriesReadOnly = () => {
    inform({ message: t("categories.readOnly") });
  };

  /**
   * Files a row's note in a category or takes it out. `announce`: a drop, which says what
   * happened (and that nothing did when the note was in it already); the menu shows its check.
   */
  const setRowCategory = (row: Row, id: string, member: boolean, announce: boolean) => {
    const category = categories.find((each) => each.id === id);
    if (category === undefined) return;
    if (!writableRef.current) {
      categoriesReadOnly();
      return;
    }
    if (announce && member && row.categories.includes(id)) {
      inform({ message: t("categories.already", { title: row.title, name: category.name }) });
      return;
    }
    const same = (other: Row) => sameNote(other, row);
    const shown = (ids: string[]) => (other: Row) =>
      same(other) ? { ...other, categories: ids } : other;
    // Shown at once, so the menu's check follows the click; the answer brings the stored state.
    const expected = withMembership(row.categories, id, member, categories);
    setList((old) => old?.map(shown(expected)) ?? old);
    setHits((old) => (old === null ? old : { ...old, rows: old.rows.map(shown(expected)) }));
    void setNoteCategory(row.folder, row.id, id, member)
      .then((ids) => {
        setList((old) => old?.map(shown(ids)) ?? old);
        setHits((old) => (old === null ? old : { ...old, rows: old.rows.map(shown(ids)) }));
        if (announce) {
          inform({ message: t("categories.added", { title: row.title, name: category.name }) });
        }
      })
      .catch((e: unknown) => {
        fail(e);
        void reloadRef.current();
      });
  };

  /** The categories as check boxes in a note's menu: the keyboard's way to file a note. */
  const categoryItems = (row: Row | undefined): MenuItem[] =>
    row === undefined || categories.length === 0
      ? []
      : [
          {
            type: "custom",
            key: "categories-heading",
            content: (
              <p className="menu-heading" aria-hidden="true">
                {t("categories.heading")}
              </p>
            ),
          },
          ...categories.map((category): MenuItem => {
            const member = row.categories.includes(category.id);
            return {
              type: "action",
              key: `category:${category.id}`,
              label: category.name,
              ariaLabel: t("categories.of", { names: category.name }),
              checked: member,
              keepOpen: true,
              disabled: !writable,
              title: writable ? undefined : t("categories.readOnly"),
              leading: (
                <span
                  className="menu-dot"
                  style={swatchVariables(category.color, theme)}
                  aria-hidden="true"
                />
              ),
              run: () => {
                setRowCategory(row, category.id, !member, false);
              },
            };
          }),
          { type: "separator", key: "sep-categories" },
        ];

  const toggleCategory = (id: string) => {
    setChosenCategories((old) => {
      const next = new Set(liveChoice(old, categories));
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };
  const clearCategories = () => {
    setChosenCategories(new Set());
  };
  /** Both filters off ("No note matches the chosen filter"). */
  const clearFilters = () => {
    setColors(new Set());
    setChosenCategories(new Set());
  };

  /** The "+" of the categories: the field for a new one, or why there is none while read only. */
  const startNewCategory = () => {
    if (!writable) categoriesReadOnly();
    else setEditingCategory("new");
  };
  const startRenameCategory = (id: string) => {
    if (!writable) categoriesReadOnly();
    else setEditingCategory(id);
  };

  /** A new category under `name`, in the next free color. */
  const addCategory = (name: string) => {
    void createCategory(name)
      .then((category) => {
        setCategories((old) => [...old.filter((each) => each.id !== category.id), category]);
      })
      .catch(fail);
  };

  /** Replaces a category in the list with the backend's answer. */
  const putCategory = (category: Category) => {
    setCategories((old) => old.map((each) => (each.id === category.id ? category : each)));
  };

  const renameCategory = (id: string, name: string) => {
    const old = categories.find((each) => each.id === id);
    if (old === undefined || old.name === name.trim()) return;
    void updateCategory(id, name, null).then(putCategory).catch(fail);
  };

  const recolorCategory = (id: string, color: NoteColor) => {
    void updateCategory(id, null, color).then(putCategory).catch(fail);
  };

  const moveCategoryTo = (id: string, to: number) => {
    void moveCategory(id, to).then(setCategories).catch(fail);
  };

  /** Deletes a category, never a note; the notice offers to undo it. */
  const removeCategory = (id: string) => {
    const category = categories.find((each) => each.id === id);
    if (category === undefined) return;
    void deleteCategory(id)
      .then((deleted) => {
        setCategories((old) => old.filter((each) => each.id !== id));
        void reloadRef.current();
        inform({
          message: t("categories.deleted", { name: category.name }),
          action: {
            label: t("notes.undo"),
            run: () => {
              void restoreCategory(deleted)
                .then(() => {
                  reloadCategories();
                  void reloadRef.current();
                })
                .catch(fail);
            },
          },
        });
      })
      .catch(fail);
  };

  /** A category's menu: at the pointer for a right click, else below its pill. */
  const openCategoryMenu = (id: string, anchor: HTMLElement, at?: { x: number; y: number }) => {
    if (!writable) {
      categoriesReadOnly();
      return;
    }
    setMenu({ kind: "navCategory", anchor, id, ...(at === undefined ? {} : { at }) });
  };

  const categoryMenu = (id: string): MenuItem[] => {
    const category = categories.find((each) => each.id === id);
    if (category === undefined) return [];
    const left = movedTo(categories, id, -1);
    const right = movedTo(categories, id, 1);
    return [
      {
        type: "custom",
        key: "colors",
        content: swatchGroup(category.color, (color) => {
          recolorCategory(id, color);
        }),
      },
      { type: "separator", key: "sep-colors" },
      {
        type: "action",
        key: "rename",
        label: t("notes.rename"),
        shortcut: "F2",
        run: () => {
          setEditingCategory(id);
        },
      },
      {
        type: "action",
        key: "left",
        label: t("categories.moveLeft"),
        disabled: left === null,
        run: () => {
          if (left !== null) moveCategoryTo(id, left);
        },
      },
      {
        type: "action",
        key: "right",
        label: t("categories.moveRight"),
        disabled: right === null,
        run: () => {
          if (right !== null) moveCategoryTo(id, right);
        },
      },
      { type: "separator", key: "sep-delete" },
      {
        type: "action",
        key: "delete",
        label: t("categories.delete"),
        danger: true,
        run: () => {
          removeCategory(id);
        },
      },
    ];
  };

  // One gesture (ADR 0039): a row is dragged onto a category, a card of the paper look also to
  // another place on its board. The press listens on the window until the button is released;
  // only a move past the threshold makes it a drag, and the click after a drag opens nothing.
  const dragEnd = useRef<(() => void) | null>(null);
  useEffect(
    () => () => {
      dragEnd.current?.();
    },
    [],
  );
  const dropRef = useRef<(row: Row, id: string) => void>(() => undefined);
  useEffect(() => {
    dropRef.current = (row, id) => {
      // A selected note takes the other selected notes along (ADR 0033).
      if (selection.drop(row, id)) return;
      setRowCategory(row, id, true, true);
    };
  });
  const refusedRef = useRef(categoriesReadOnly);
  useEffect(() => {
    refusedRef.current = categoriesReadOnly;
  });

  /** The paper look's free board while it shows one. */
  const board = useRef<BoardHandle | null>(null);
  const registerBoard = useCallback((next: BoardHandle | null) => {
    board.current = next;
  }, []);

  const startRowDrag = (row: Row, event: React.PointerEvent<HTMLElement>) => {
    if (!dragsWith(event.pointerType, event.button) || dragEnd.current !== null) return;
    if (categories.length === 0 && board.current === null) return;
    const start: Point = { x: event.clientX, y: event.clientY };
    const pointer = event.pointerId;
    let moved = false;
    let dragging = false;
    /** The cards that move with the pointer, on the free board. */
    let held: BoardDrag | null = null;
    let onBoard = false;
    const root = document.documentElement;
    const under = (at: Point) =>
      typeof document.elementFromPoint === "function"
        ? dropTargetOf(document.elementFromPoint(at.x, at.y))
        : null;
    function swallowClick(click: MouseEvent) {
      click.preventDefault();
      click.stopPropagation();
    }
    function end() {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", end);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("blur", end);
      root.classList.remove("row-dragging");
      dragEnd.current = null;
      setDrag(null);
      // After a drop there is nothing left to take back.
      held?.cancel();
      if (moved) {
        // The click that follows the release would open the note.
        window.addEventListener("click", swallowClick, { capture: true, once: true });
        window.setTimeout(() => {
          window.removeEventListener("click", swallowClick, true);
        }, 0);
      }
    }
    function move(next: PointerEvent) {
      if (next.pointerId !== pointer) return;
      const at = { x: next.clientX, y: next.clientY };
      if (!dragging) {
        if (!passedThreshold(start, at)) return;
        moved = true;
        // A card's place is Hangar Note's own: it moves also while the notes are read only.
        held = board.current?.grab(row, start) ?? null;
        if (held === null && !writableRef.current) {
          refusedRef.current();
          end();
          return;
        }
        dragging = true;
        root.classList.add("row-dragging");
      }
      const wasOnBoard = onBoard;
      onBoard = held?.move(at) ?? false;
      if (onBoard && wasOnBoard) return;
      setDrag({ row, at, over: onBoard ? null : under(at), onBoard });
    }
    function up(next: PointerEvent) {
      if (next.pointerId !== pointer) return;
      const at = { x: next.clientX, y: next.clientY };
      if (dragging && held?.move(at) === true) {
        held.drop();
        end();
        return;
      }
      const target = dragging ? under(at) : null;
      end();
      if (target === null) return;
      if (writableRef.current) dropRef.current(row, target);
      else refusedRef.current();
    }
    function key(next: KeyboardEvent) {
      if (next.key !== "Escape" || !dragging) return;
      next.preventDefault();
      next.stopPropagation();
      end();
    }
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", end);
    window.addEventListener("keydown", key, true);
    window.addEventListener("blur", end);
    dragEnd.current = end;
  };

  /** What a row or a card passes on, so it can be dragged onto a category. */
  const rowDragProps = (row: Row) => ({
    onPointerDown: (event: React.PointerEvent<HTMLElement>) => {
      startRowDrag(row, event);
    },
  });

  /** The note's title beside the pointer while it is dragged. */
  const dragGhost: ReactNode =
    drag === null || drag.onBoard ? null : (
      <div
        className={drag.over === null ? "drag-ghost" : "drag-ghost over"}
        aria-hidden="true"
        style={(() => {
          const place = ghostPlace(
            drag.at,
            { x: 240, y: 32 },
            { x: window.innerWidth, y: window.innerHeight },
          );
          return { left: `${String(place.x)}px`, top: `${String(place.y)}px` };
        })()}
      >
        <span className="drag-ghost-dot" style={swatchVariables(drag.row.color, theme)} />
        <span className="drag-ghost-title">{drag.row.title}</span>
        {selection.covers(drag.row) && (
          <span className="drag-ghost-more">+{selection.count - 1}</span>
        )}
      </div>
    );

  const onTop = onTopSet ?? settings?.hubOnTop ?? false;
  const toggleOnTop = () => {
    const next = !onTop;
    setOnTopSet(next);
    setHubOnTop(next)
      .then(setOnTopSet)
      .catch((e: unknown) => {
        setOnTopSet(!next);
        fail(e);
      });
  };

  /** Every sticky note in columns on the primary monitor (ADR 0018). */
  const arrangeStickyNotes = () => {
    arrangeStickies().catch(fail);
  };

  /**
   * The trash and the settings replace the notes; an unsaved note keeps the window where it is.
   * `from` names the control the focus returns to on the way back; `shown` runs once `next`
   * shows, never when the window stayed.
   */
  const leaveFor = (next: Exclude<View, "browse">, from: ReturnFocus, shown?: () => void) => {
    returnFocus.current = from;
    void (async () => {
      const left = (await leaveShared(true)) && (await leaveByPerson());
      if (!left) return;
      // Paper opens a note only by choice: on the way back it shows the cards.
      if (opensOnlyByChoice(lookRef.current) && noteRef.current !== null) {
        generation.current += 1;
        show(null, "", false);
        setPane("list");
      }
      setView(next);
      shown?.();
    })();
  };

  /**
   * Where the layouts put the search field and the editor's element: a part announces its
   * element when it appears and takes it back when it goes (`EditorHost`, `SearchField`).
   */
  const attachSearch = useCallback((element: HTMLInputElement | null, gone?: HTMLElement) => {
    if (element !== null || searchInput.current === gone) searchInput.current = element;
  }, []);
  const attachEditorHost = useCallback((element: HTMLDivElement | null, gone?: HTMLElement) => {
    if (element !== null || editorHost.current === gone) editorHost.current = element;
  }, []);
  const focusSearch = () => {
    if (!focusMode) {
      searchInput.current?.focus();
      return;
    }
    // The list's search is back only once the focus mode is over.
    setFocusMode(false);
    requestAnimationFrame(() => {
      searchInput.current?.focus();
    });
  };
  const focusEditor = () => {
    editor.current?.focus();
  };

  /** The list and the scopes' counts again, from disk ("Try again" after a failed load). */
  const reloadAll = () => {
    reloadFolders();
    void reloadRef.current();
  };

  /** Back from the trash, the settings or the open tasks: the focus goes where they were opened from. */
  const backToNotes = () => {
    // A shared note's page saves first and stays while it cannot (`leaveShared`).
    if (viewRef.current === "shared") {
      void leaveShared(true).then((left) => {
        if (left) backToNotesNow();
      });
      return;
    }
    backToNotesNow();
  };
  const backToNotesNow = () => {
    setView("browse");
    void reloadRef.current();
    reloadTemplates();
    requestAnimationFrame(() => {
      const target = document.querySelector<HTMLElement>(
        `[data-focus-id="${returnFocus.current}"]`,
      );
      target?.focus();
      // Hidden (a narrow window showing the note) or behind the paper look's sheet: the focus
      // goes to the open note or its row instead.
      if (target === null || document.activeElement !== target) restoreFocus();
    });
  };

  /**
   * An area of the sidebar: its notes in the list, from the trash or the settings too. A search
   * ends (it spans all notes, the area would not show), and a narrow window shows the list.
   */
  const goTo = (next: NotesScope, before?: () => void, search = "") => {
    const go = () => {
      before?.();
      goToNowRef.current(next, search);
    };
    // A shared note's page saves first and stays, with its level and project, while it cannot.
    if (viewRef.current === "shared") {
      void leaveShared(true).then((left) => {
        if (left) go();
      });
      return;
    }
    go();
  };
  const goToNow = (next: NotesScope, search: string) => {
    // Paper opens a note only by choice: another area shows its cards, the open note is saved and
    // closed first, and stays open if it cannot be saved.
    if (opensOnlyByChoice(lookRef.current) && noteRef.current !== null) {
      void closeForList(true).then((closed) => {
        if (closed && noteRef.current === null) goToRef.current(next, undefined, search);
      });
      return;
    }
    // The person asked for this list: the focus mode would hide it (ADR 0063).
    setFocusMode(false);
    setScope(next);
    setQuery(search);
    setPane("list");
    if (view !== "browse") {
      setView("browse");
      void reloadRef.current();
    }
  };
  /** A saved search in the list, from any place (ADR 0061); the team level has no list. */
  const openSavedSearch = (search: SavedSearch) => {
    // A saved search is its text alone: a filter left on would hide some of what it finds.
    clearFilters();
    goTo(shownScope.kind === "team" ? { kind: "all" } : shownScope, undefined, search.query);
  };
  /** A saved search's menu: at the pointer for a right click, else below its entry. */
  const openSearchMenu = (id: string, anchor: HTMLElement, at?: { x: number; y: number }) => {
    if (!savedSearches.writable()) return;
    setMenu({ kind: "navSearch", anchor, id, ...(at === undefined ? {} : { at }) });
  };
  const searchMenu = (id: string): MenuItem[] => [
    {
      type: "action",
      key: "rename",
      label: t("notes.rename"),
      shortcut: "F2",
      run: () => {
        savedSearches.startRename(id);
      },
    },
    { type: "separator", key: "sep-delete" },
    {
      type: "action",
      key: "delete",
      label: t("savedSearch.delete"),
      danger: true,
      run: () => {
        savedSearches.remove(id);
      },
    },
  ];
  /** The list's two orders; the chosen one is checked. */
  const sortMenu = (): MenuItem[] =>
    (["changed", "title"] as const).map((sort) => ({
      type: "action",
      key: sort,
      label: t(sort === "changed" ? "list.sortChanged" : "list.sortTitle"),
      radio: true,
      checked: listSort === sort,
      run: () => {
        chooseSort(sort);
      },
    }));

  /** A level tab: its notes in the list. */
  const chooseLevel = (next: Level) => {
    goTo(scopeOfLevel(next));
  };
  /** A project from the project menu or the sidebar: the "Project" level shows it from now on. */
  const chooseProject = (path: string) => {
    goTo({ kind: "project" }, () => {
      setChosen(path);
      rememberProject(path);
    });
  };
  /** A sidebar entry: "All notes", or a project in the "Project" level. */
  const goToEntry = (entry: ScopeEntry) => {
    if (entry.path === null) goTo(entry.scope);
    else chooseProject(entry.path);
  };
  const goToRef = useRef(goTo);
  const goToNowRef = useRef(goToNow);
  useEffect(() => {
    goToRef.current = goTo;
    goToNowRef.current = goToNow;
  });

  // Ctrl+1 to Ctrl+3 (Cmd on macOS): the levels in the order of their tabs, from anywhere.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const position = matchLevelShortcut(event, PLATFORM);
      const next = position === null ? undefined : LEVELS[position - 1];
      if (next === undefined) return;
      event.preventDefault();
      goToRef.current(scopeOfLevel(next));
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  /**
   * The trash, the settings or the open tasks, from the sidebar; the focus comes back to that
   * entry. `shown` runs once the place shows (at once when it shows already), as Help's "Check
   * for updates" needs to lead into the settings' section on updates.
   */
  const openPlace = (next: ReturnFocus, shown?: () => void) => {
    if (view !== next) leaveFor(next, next, shown);
    else shown?.();
  };
  useEffect(() => {
    openTasksPageRef.current = () => {
      openPlace("tasks");
    };
  });
  // The earlier versions belong to a note, not to a place of the sidebar.
  const place: Place =
    view === "browse" || view === "versions" || view === "shared" || view === "sharedVersions"
      ? null
      : view;

  // ---- Shared project notes (ADR 0021) ---------------------------------------------------------

  /**
   * The scope key of the project the "Project" level shows: for "This project" the one the status
   * names (it has one before it has private notes), else the folders list's.
   */
  const projectKey = sharedFolderKey(project, status, folders);
  /** Closes the private note where this window shows it, so that another way can take it. */
  const releasePrivate = async (ref: NoteRef): Promise<boolean> => {
    if (!isOpen(ref)) return true;
    if (!(await flush())) return false;
    show(null, "", false);
    setPane("list");
    return true;
  };
  const shared = useSharedNotes({
    folderKey: shownScope.kind === "project" ? projectKey : null,
    projectName: projectName ?? "",
    t,
    language,
    inform,
    report,
    showPage: () => {
      if (view !== "shared") leaveFor("shared", "shared");
    },
    showVersions: () => {
      if (view !== "sharedVersions") leaveFor("sharedVersions", "shared");
    },
    leavePage: () => {
      backToNotes();
    },
    privateChanged: () => {
      void reloadRef.current();
      reloadFolders();
    },
    openPrivate: (id) => {
      if (project !== null) void openNote({ folder: project, id }, true);
    },
    releasePrivate,
    flushRef: sharedFlush,
    saveWorks: () => {
      // A shared note's save went through again (Hangar answered): its error goes, as here, and
      // so does the warning that leaving it would lose text.
      const warned = sharedWarned.current;
      sharedWarned.current = false;
      sharedLeaveAnyway.current.reset();
      setNotices((slots) => {
        const cleared = warned ? clearNotice(slots, "unsaved") : slots;
        return cleared.error?.source === "save" ? clearNotice(cleared, "error") : cleared;
      });
    },
  });
  useEffect(() => {
    sharedLeaving.current = { text: shared.text, letGo: shared.letGo };
  });
  useEffect(() => {
    openSharedRef.current = shared.openOnRequest;
  });

  // ---- Locked notes (ADR 0053) ------------------------------------------------------------------

  const locked = useLocked({
    t,
    shown: view === "locked",
    onPlainChanged: () => {
      void reloadRef.current();
      reloadFolders();
      // A note locked just now: an answer quoting it leaves the screen before it is shown again.
      setOutsideChanges((n) => n + 1);
    },
    releasePlain: (folder, id) => releasePrivate({ folder, id }),
  });
  const lockedLook = useLockedLook(locked, knownLook);
  /** The settings as they are once a locked note made way for another look. */
  const appRef = useRef(app);
  useEffect(() => {
    appRef.current = app;
  });
  const newNoteColor = settings?.newNoteColor ?? "lemon";
  useEffect(() => {
    newLockedRef.current = () => {
      if (writableHere(locked.get().status)) void locked.create(t("notes.untitled"), newNoteColor);
    };
  });
  /** The folder a move's scope names; `null` when nobody knows it here. */
  const folderOfScope = (key: string): NoteFolder | null => {
    if (key === "general") return { path: null };
    const path = folderOfKey(key, status, folders);
    return path === null ? null : { path };
  };

  /**
   * The shared notes the search found, while it searches; none otherwise. Filters without a text
   * (ADR 0025) look through the shared notes this window has listed already (the open project's),
   * as no search for a text runs then. A shared note is never a private one.
   */
  const noSharedHits: SharedHit[] = [];
  const foundShared =
    searching && searchText === ""
      ? shared.view.kind === "open" && projectKey !== null
        ? hitsOfRows(shared.rows ?? [], projectKey, projectName ?? "")
        : noSharedHits
      : searching && sharedHits?.query === query.trim()
        ? sharedHits.rows
        : noSharedHits;
  const shownSharedHits = filteredRows(foundShared, searched.filters, (hit) => ({
    color: hit.color,
    onDesktop: hit.onDesktop,
    project: hit.project,
    // A shared note has no categories, pin, archive or task state: those filters never match it.
    categories: [],
    pinned: false,
    archived: false,
    hasTasks: false,
  }));
  /** The shared notes of the project shown, while they are listed (not while searching). */
  const listedShared =
    !searching && shownScope.kind === "project" && shared.view.kind === "open"
      ? (shared.rows ?? [])
      : [];
  // The color and category filters act on shared notes as on private ones (`filterShared`); each
  // color's count says what a click on it would show, shared notes included.
  const sharedVisibleHits = filterShared(shownSharedHits, colors, shownCategories);
  const sharedVisibleRows = filterShared(listedShared, colors, shownCategories);
  const counts = colorCounts([
    ...filterByCategories(allRows, shownCategories),
    ...filterShared<{ color: NoteColor }>(
      searching ? shownSharedHits : listedShared,
      new Set(),
      shownCategories,
    ),
  ]);

  /**
   * A shared note the search found: its project shows in the "Project" level, and its page opens
   * once the project's shared notes are open there (sharedNotes.ts `pendingOpenStep`).
   */
  const openSharedHit = (hit: SharedHit) => {
    openSharedNote(hit.folderKey, hit.id);
  };
  /**
   * The shared note `id` of the project `folderKey` (a search hit, a row of the team level): the
   * project shows in the "Project" level, and the note's page opens there as its group allows.
   */
  const openSharedNote = (folderKey: string, id: string) => {
    const path = folderOfKey(folderKey, status, folders);
    if (path === null) return;
    goTo({ kind: "project" }, () => {
      setChosen(path);
      rememberProject(path);
      openSharedRef.current(folderKey, id);
    });
  };

  /** A shared note's colors: at the pointer for a right click, else below `anchor`. */
  const openSharedColors = (
    id: string,
    color: NoteColor,
    anchor: HTMLElement,
    at?: { x: number; y: number },
  ) => {
    setMenu({ kind: "sharedColor", anchor, id, color, ...(at === undefined ? {} : { at }) });
  };

  // ---- Earlier versions (ADR 0019) -------------------------------------------------------------

  /**
   * The page of a note's earlier versions. The open note is saved first, as for the trash; one
   * that cannot be saved keeps the window where it is. Already on the page, it shows that note.
   */
  const openVersions = (ref: NoteRef) => {
    setVersionsOf(ref);
    if (view !== "versions") leaveFor("versions", "versions");
  };
  useEffect(() => {
    openVersionsRef.current = openVersions;
  });

  // ---- Printing (ADR 0037) ---------------------------------------------------------------------

  /**
   * Opens the print dialog for a note: the open one as the editor shows it, saved or not, so the
   * paper has every word; any other, and a note on the desktop (its sticky note is its editor), as
   * it is saved. Nothing is saved for it, and the notes area stays where it is.
   */
  const printNote = (ref: NoteRef) => {
    const open = noteRef.current;
    const here = open !== null && isOpen(ref) && !open.onDesktop;
    const words: PrintWords = {
      hiddenChar: (code) => t("code.hiddenChar", { code }),
      due: editorDue(t).format,
      repeat: editorDue(t).repeat?.label,
      untitled: t("notes.untitled"),
    };
    void (async () => {
      const printed: PrintableNote = here
        ? { title: open.title, text: textRef.current }
        : await readNote(ref.folder, ref.id);
      const sheet = await import("./printNote");
      sheet.printNote(window, { title: printed.title, text: printed.text }, words, {
        source: imagesOf(here ? open.folder : ref.folder),
        words: imageWords,
        files: {
          source: filesOf(here ? open.folder : ref.folder),
          words: fileWords(t, language),
        },
      });
    })().catch(fail);
  };
  useEffect(() => {
    printRef.current = printNote;
  });

  /**
   * Brings a version back, against the version the page read: the backend keeps the text now as a
   * version first. Done, the note opens with the text brought back and says how to undo it; a note
   * changed meanwhile says so calmly and the page loads again.
   */
  const restoreVersionOf = async (
    ref: NoteRef,
    row: VersionRow,
    expected: string,
  ): Promise<RestoreResult> => {
    try {
      // Text typed here goes first, so the backend keeps it as a version; refused, it stays.
      if (isOpen(ref) && !(await flush())) {
        textStays();
        return "failed";
      }
      const fresh = await restoreVersion(ref.folder, ref.id, row.id, expected);
      if (isOpen(ref)) {
        showNote(fresh, true);
        setPane("note");
        setView("browse");
      } else {
        // Paper closed it for the page: opened again, as the backend has it now.
        await openNote(ref, true);
      }
      void reloadRef.current();
      inform({ message: t("versions.restored", { time: versionStamp(row.at, language) }) });
      return "done";
    } catch (e) {
      if (isChanged(e)) {
        inform({ message: t("versions.changed") });
        return "changed";
      }
      const message = errorMessage(e, "action");
      if (message === null) fail(e);
      else report(toNotice(message));
      return "failed";
    }
  };

  /** Takes a note off the desktop from its versions' page, its sticky note saved first. */
  const takeOffDesktop = async (ref: NoteRef): Promise<boolean> => {
    try {
      await fromDesktop(ref.folder, ref.id);
      void reloadRef.current();
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  };

  /** "Open notes folder" from the app menu: the folder new notes go to. */
  const revealFolder = () => {
    void revealNotesFolder(newFolder ?? GENERAL_FOLDER).catch(fail);
  };
  const toggleColor = (color: NoteColor) => {
    setColors((old) => {
      const next = new Set(old);
      if (next.has(color)) next.delete(color);
      else next.add(color);
      return next;
    });
  };
  const clearColors = () => {
    setColors(new Set());
  };

  /**
   * Saves a color's own name, as the settings page does; a blank name gives the color its own name
   * in the UI language back. Every window follows (`settings-changed`).
   */
  const renameColor = (color: NoteColor, name: string) => {
    if (!settings) return;
    if (isCustomColor(color)) {
      if (!renamable(color) || name.trim() === (colorNames[color] ?? "")) return;
      updateOwnColor(color, color, name.trim()).then(app.applySaved).catch(fail);
      return;
    }
    const names = withColorName(settings.colorNames, color, name);
    if (names[color] === settings.colorNames[color]) return;
    setSettings(settingsWith(settings, app.look, { colorNames: names }))
      .then(app.applySaved)
      .catch(fail);
  };

  const colorMenu = (color: NoteColor): MenuItem[] => [
    {
      type: "action",
      key: "rename",
      label: t("notes.rename"),
      shortcut: "F2",
      run: () => {
        setRenamingColor(color);
      },
    },
    ...(colorNames[color] === undefined
      ? []
      : [
          {
            type: "action" as const,
            key: "resetName",
            label: t("nav.colorResetName"),
            run: () => {
              renameColor(color, "");
            },
          },
        ]),
  ];

  /** The look of every window, from the app menu (the settings page has the same choice). */
  const storeLook = (next: Look) => {
    const { settings, look, applySaved } = appRef.current;
    if (!settings || next === look) return;
    setSettings(settingsWith(settings, next, {}))
      .then(applySaved)
      .catch(fail);
  };
  /** An open locked note is saved and closed before paper comes, or the look stays (ADR 0053). */
  const chooseLook = (next: Look) => {
    const way = lockedLook.makeWay(next);
    if (way === true) storeLook(next);
    else
      void way.then((free) => {
        if (free) storeLook(next);
      });
  };

  /** Light or dark for every window, from the sidebar's switch: the opposite of the shown theme. */
  const toggleTheme = () => {
    if (!settings) return;
    setSettings(settingsWith(settings, app.look, { theme: toggledTheme(theme) }))
      .then(app.applySaved)
      .catch(fail);
  };

  /** Undo, redo or select all in the open note, from the app menu. */
  const formatOpen = (format: TextCommand) => {
    if (!canEdit) return;
    editor.current?.focus();
    editor.current?.format(format);
  };
  /**
   * Whether Ctrl+K typed at `target` belongs to a text there and not to the command search
   * (ADR 0059): words selected in the open note become a link. Shared and locked notes have no
   * links to other notes, so on their pages the key is the search's.
   */
  const takesLinkKey = (target: EventTarget | null): boolean => {
    if (!(target instanceof Node) || editorHost.current?.contains(target) !== true) return false;
    return editor.current?.linksSelection() === true;
  };

  const canEdit = writable && note !== null && !note.onDesktop && view === "browse";
  const editNote = (command: EditCommand) => {
    if (canEdit) editor.current?.edit(command);
  };

  /**
   * Searches in the open note, from its menu, the app menu and Ctrl+F. The preview has no text to
   * mark, so the editor comes back first.
   */
  const searchHere = (action: FindAction) => {
    if (!preview) {
      editor.current?.find(action);
      return;
    }
    const open = noteRef.current;
    showAs("text");
    // Once the editor shows again: a hidden field takes no focus.
    window.requestAnimationFrame(() => {
      if (noteRef.current === open) editor.current?.find(action);
    });
  };
  /** The preview's heading on `line` to the top, and the reading place of screen readers with it. */
  const jumpInPreview = (line: number) => {
    const heading = editorHost.current?.parentElement?.querySelector<HTMLElement>(
      `.note-preview [data-line="${String(line)}"]`,
    );
    if (heading == null) return;
    heading.tabIndex = -1;
    heading.focus({ preventScroll: true });
    heading.scrollIntoView({ block: "start" });
  };
  const searchable = note !== null && !note.onDesktop && view === "browse";
  useEffect(() => {
    findOpenRef.current = searchable ? searchHere : null;
  });
  /** The app menu's search: in the note open here, or in the one a page of its own shows. */
  const findOpen = (action: FindAction) => {
    if (searchable) searchHere(action);
    else pageFind?.run(action);
  };
  const ownSections = editorSections(outline);
  /** The board shows no headings: the text comes back first, then the heading is gone to. */
  const jumpFromBoard = (line: number) => {
    const open = noteRef.current;
    showAs("text");
    window.requestAnimationFrame(() => {
      if (noteRef.current === open) ownSections.jump(line);
    });
  };
  /** The headings of the note in sight and folding its sections; the preview folds nothing. */
  const sections: NoteSections | null = !searchable
    ? (pageFind?.sections ?? null)
    : boardShown
      ? { ...ownSections, jump: jumpFromBoard, fold: null }
      : previewShown
        ? { ...ownSections, jump: jumpInPreview, fold: null }
        : ownSections;
  const canFind = searchable || pageFind !== null;
  const canReplace = searchable ? canEdit : pageFind?.writable === true;

  /**
   * "Print …" of the open note, from the app menu and Ctrl+P; `null` while no saved note shows.
   * Also a note on the desktop: the notes area prints it as it is saved.
   */
  const printOpen =
    note?.id == null || view !== "browse"
      ? null
      : () => {
          printNote({ folder: note.folder, id: note.id ?? "" });
        };
  useEffect(() => {
    printOpenRef.current = printOpen;
  });

  /** "Export …" of the open note, from the app menu; `null` while no saved note is open. */
  const exportOpen =
    note?.id == null || note.onDesktop
      ? null
      : () => {
          const item = fileItems({ folder: note.folder, id: note.id ?? "" }).find(
            (each) => each.type === "action" && each.key === "export",
          );
          if (item?.type === "action") item.run();
        };

  const menuItems = (open: MenuState): MenuItem[] => {
    switch (open.kind) {
      case "project":
        return scopeEntries
          .filter((entry) => entry.path !== null)
          .map((entry) => ({
            type: "action" as const,
            key: entry.key,
            label: entry.label,
            title: entry.title,
            count: entry.count,
            radio: true,
            checked: entry.path !== null && isProject({ path: entry.path }, project),
            run: () => {
              if (entry.path !== null) chooseProject(entry.path);
            },
          }));
      case "note":
        return noteMenu(true);
      case "noteActions":
        return noteMenu(false);
      case "noteColor":
        return openColorItems();
      case "newFrom":
        return newFromItems();
      case "rowColor":
        return [
          {
            type: "custom",
            key: "colors",
            content: swatchGroup(open.row.color, (color) => {
              pickColor(open.row, color);
            }),
          },
        ];
      case "row": {
        // The row as the list holds it now: a category ticked in the open menu shows its check.
        const shown = allRows.find((row) => sameNote(row, open.row)) ?? open.row;
        // On one of several selected notes the menu acts on all of them (ADR 0033).
        return selection.covers(shown) ? selection.menu(swatchGroup) : rowMenu(shown);
      }
      case "selectionColor":
        return selection.colorItems(swatchGroup);
      case "selectionCategories":
        return selection.categoryItems();
      case "navColor":
        return colorMenu(open.color);
      case "navCategory":
        return categoryMenu(open.id);
      case "navSearch":
        return searchMenu(open.id);
      case "sort":
        return sortMenu();
      case "sharedColor":
        return [
          {
            type: "custom",
            key: "colors",
            content: swatchGroup(open.color, (color) => {
              shared.setColor(open.id, color);
            }),
          },
        ];
    }
  };

  const menuLabel = (open: MenuState): string => {
    switch (open.kind) {
      case "note":
      case "noteActions":
        return t("notes.more");
      case "project":
        return t("level.switchProject");
      case "newFrom":
        return t("templates.newFrom");
      case "noteColor":
      case "rowColor":
      case "sharedColor":
      case "selectionColor":
        return t("notes.color");
      case "selectionCategories":
        return t("categories.heading");
      case "row":
        return selection.covers(open.row)
          ? t("selection.bar")
          : t("notes.actionsFor", { title: open.row.title });
      case "navColor":
        return colorName(open.color, colorNames, t);
      case "navSearch":
        return savedSearches.list.find((each) => each.id === open.id)?.name ?? "";
      case "sort":
        return t("list.sort");
      case "navCategory":
        return categories.find((each) => each.id === open.id)?.name ?? t("categories.heading");
    }
  };

  // A note's menu asks again whether Hangar is installed, so the item follows an installation
  // without a restart; the answer before stays shown meanwhile.
  const menuKind = menu?.kind ?? null;
  const refreshHangar = hangar.refresh;
  useEffect(() => {
    if (menuKind === "note" || menuKind === "noteActions" || menuKind === "row") refreshHangar();
  }, [menuKind, refreshHangar]);

  const hangarDialog: ReactNode =
    hangarTarget === null ? null : (
      <HangarSendDialog
        t={t}
        send={(session) => sendNoteToHangar(hangarTarget.folder, hangarTarget.id, session)}
        onSent={(session) => {
          if (hangarTarget.folderKey !== null) {
            hangarNotes.add({ folderKey: hangarTarget.folderKey, id: hangarTarget.id });
          }
          setHangarTarget(null);
          inform({ message: t("hangar.sent", { name: sessionLabel(session).name }) });
        }}
        onClose={() => {
          setHangarTarget(null);
        }}
        returnFocus={() => {
          restoreFocus();
          return null;
        }}
      />
    );

  // "Import notes" (ADR 0029): into where "New note" writes, General or the project.
  const importer = useImport(canCreate ? newFolder : null, reloadAll);
  const openImport = importer.open;
  const openImportSticky = importer.openSticky;
  const importDialog: ReactNode =
    importer.state.kind === "idle" ? null : (
      <ImportDialog
        t={t}
        importer={importer}
        target={
          newFolder === null || newFolder.path === null
            ? t("level.private")
            : t("level.projectNamed", { name: projectName ?? folderName(newFolder.path) })
        }
      />
    );

  /** Whether a note waits in Hangar as a card. */
  const rowWaiting = (row: Row): boolean => isWaiting(hangarNotes.waiting, row.folderKey, row.id);
  /** The open note's scope key, `null` before the folders are known. */
  const openScopeKey =
    note === null
      ? null
      : (note.folderKey ??
        (note.folder.path === null
          ? "general"
          : (folders.find((info) => info.path === note.folder.path)?.folderKey ?? null)));
  const openWaiting = note?.id != null && isWaiting(hangarNotes.waiting, openScopeKey, note.id);
  /** Whether a note's sticky note is hidden now because another project is active (ADR 0028). */
  const rowHidden = (row: Row): boolean =>
    row.onDesktop && isHiddenSticky(hiddenStickies, row.folderKey, row.id);
  const openHidden =
    note?.onDesktop === true && isHiddenSticky(hiddenStickies, openScopeKey, note.id);
  /** The program that hides a row's or the open note's sticky note (ADR 0052), if one does. */
  const rowHiddenBy = (row: Row): string | null =>
    hiddenSticky(hiddenStickies, row.folderKey, row.id)?.program ?? null;
  const openHiddenBy = openHidden
    ? (hiddenSticky(hiddenStickies, openScopeKey, note.id)?.program ?? null)
    : null;
  const showAlways = () => {
    if (note?.id == null) return;
    void showNoteAlways(note.folder, note.id).catch(fail);
  };

  const popup: ReactNode =
    menu !== null ? (
      <PopupMenu
        // Built while the menu renders, so the items always show the current state.
        items={() => menuItems(menu)}
        label={menuLabel(menu)}
        anchor={menu.anchor}
        align={
          menu.kind === "row" ||
          menu.kind === "project" ||
          menu.kind === "navColor" ||
          menu.kind === "navCategory" ||
          menu.kind === "navSearch" ||
          menu.kind === "sharedColor"
            ? "start"
            : "end"
        }
        at={
          menu.kind === "row" ||
          menu.kind === "navColor" ||
          menu.kind === "navCategory" ||
          menu.kind === "navSearch" ||
          menu.kind === "sharedColor"
            ? menu.at
            : undefined
        }
        onClose={closeMenu}
      />
    ) : null;

  /**
   * Why the notes are read only, as one sentence for the small "Read only" chip, `null` while
   * they can be written. A reason this version does not know reads as another writer.
   */
  const readOnlyReason: MessageKey | null =
    status?.access.state !== "readOnly"
      ? null
      : status.access.reason === "lockFailed"
        ? "notes.lockFailed"
        : "notes.otherWriter";

  const slotNotice = shownNotice(notices);
  const noticeSlot: ReactNode = (
    <NoticeSlot
      shown={slotNotice}
      busy={copying > 0 ? t("files.copying") : null}
      onDismiss={(kind, notice) => {
        setNotices((slots) => clearNotice(slots, kind, notice));
      }}
      onFocusLost={restoreFocus}
    />
  );

  /** The open note while it is edited here (not on the desktop): its save state and preview. */
  const openText = note !== null && !note.onDesktop ? note : null;

  // The chat at the foot of the note (ADR 0050); the preview has no editor to write into.
  const [chatOpen, setChatOpen] = useState(false);
  const chatOffered = hangar.installed && writable && openText !== null && openText.id !== null;
  const setChat = (open: boolean) => {
    if (open && preview) showAs("text");
    setChatOpen(open);
  };
  const chat = {
    offered: chatOffered,
    open: chatOpen,
    // The preview has no editor to write into: the chat waits out of sight.
    hidden: preview,
    setOpen: setChat,
    toggle: () => {
      setChat(!(chatOpen && !preview));
    },
    host: {
      editor: () => editor.current,
      flush,
      note: () => {
        const open = noteRef.current;
        return open?.id == null ? null : { folder: open.folder, id: open.id };
      },
    },
  };

  return {
    chat,
    locked,
    folderOfScope,
    newNoteColor,
    t,
    theme,
    language,
    colorNames,
    renamable,
    now,
    writable,
    view,
    pane,
    list,
    listFailed,
    emptyMode,
    introShown: introShows,
    skipIntro,
    readOnlyReason,
    popup,
    colorPicker:
      picking === null ? null : (
        <ColorPicker
          onSave={savePicked}
          returnFocus={() => {
            if (picking.anchor?.isConnected) return picking.anchor;
            restoreFocus();
            return null;
          }}
          onClose={() => {
            setPicking(null);
          }}
        />
      ),
    noticeSlot,
    // "Send to Hangar": its dialog, and which notes wait there
    hangarDialog,
    // "Import notes" (ADR 0029)
    openImport,
    takeScreenClip: () => {
      void takeScreenClip().catch(fail);
    },
    openImportSticky,
    importDialog,
    mergeDialog: restructure.dialog,
    rowWaiting,
    openWaiting,
    // Sticky notes hidden by their project (ADR 0028)
    rowHidden,
    openHidden,
    rowHiddenBy,
    openHiddenBy,
    showAlways,
    // Levels, scopes and colors
    level,
    levelTabs,
    chooseLevel,
    project,
    projectName,
    projectEntries: scopeEntries.filter((entry) => entry.group === "project"),
    chooseProject,
    team,
    canCreate,
    scopeEntries,
    shownScope,
    shownScopeLabel,
    isShownScope,
    goTo,
    goToEntry,
    place,
    openPlace,
    mixed,
    listFolders,
    fullFolders,
    changeArchive,
    showProject,
    listLines,
    noteTint,
    lineNumbers,
    toggleLineNumbers,
    projectLabel,
    colors,
    counts,
    toggleColor,
    clearColors,
    clearFilters,
    filtered,
    // Categories (ADR 0011)
    categories,
    chosenCategories: shownCategories,
    categoryNotes,
    toggleCategory,
    clearCategories,
    editingCategory,
    setEditingCategory,
    startNewCategory,
    startRenameCategory,
    addCategory,
    renameCategory,
    openCategoryMenu,
    // Sorting and saved searches (ADR 0061)
    listSort,
    savedSearches,
    openSavedSearch,
    openSearchMenu,
    rowDragProps,
    registerBoard,
    cards,
    cardMode,
    chooseCardMode,
    /** The focus onto the card (or row) that Tab reaches. */
    focusCurrentRow: () => {
      focusRow(rovingKey);
    },
    drag,
    dragGhost,
    renamingColor,
    setRenamingColor: (color: NoteColor | null) => {
      if (color === null || renamable(color)) setRenamingColor(color);
    },
    ownColors,
    renameColor,
    openColorMenu,
    // The look and the app menu
    look: lockedLook.held ?? look,
    chooseLook,
    toggleTheme,
    canEdit,
    editNote,
    exportOpen,
    printOpen,
    findOpen,
    sections,
    focusMode,
    setFocusMode,
    canFind,
    canReplace,
    setPageFind,
    revealFolder,
    onTop,
    toggleOnTop,
    arrangeStickyNotes,
    // Search and rows
    query,
    setQuery,
    searching,
    searchFiltered,
    tasksCut,
    filterNames,
    shownHits,
    shownView,
    attachSearch,
    focusSearch,
    allRows,
    visible,
    activeKey,
    rovingKey,
    setFocusKey,
    registerRow,
    moveRowFocus,
    reloadAll,
    onRowKeyDown,
    onRowContextMenu,
    openRowColors,
    openRowMenu,
    rowToDesktop,
    deleteByClick,
    toggleRowTask,
    // The selection of notes (ADR 0033)
    selection,
    onRowClick,
    // The open note
    note,
    stats,
    shownTitle,
    titleShown,
    renaming,
    setRenaming,
    commitRename,
    preview,
    previewHtml,
    /** The open note's images and their words, for the preview's image slots (ADR 0038). */
    previewImages: note === null ? null : imagesOf(note.folder),
    imageWords,
    previewFiles: note === null ? null : filesOf(note.folder),
    refuseFile,
    fileWords: cardWords,
    fail,
    onPreviewClick,
    onPreviewKeyDown,
    togglePreview,
    toggleBoard,
    taskBoard,
    /** The preview itself; `preview` also covers the task board. */
    previewShown,
    attachEditorHost,
    focusEditor,
    restoreFocus,
    takesLinkKey,
    shownCount,
    formatOpen,
    /** The open note's own menu and the templates, for the command search (ADR 0059). */
    noteCommands: () => noteMenu(true),
    newFromItems,
    cursor,
    held,
    copyOpenText,
    unsaved,
    dirty,
    openText,
    progressText,
    quickKeys,
    /** The combination for a new sticky note anywhere, `undefined` with a backend that has none. */
    newNoteShortcut: settings?.newNoteShortcut,
    /** Whether the system took that combination ("taken": another program holds it). */
    newNoteShortcutState: settings?.newNoteShortcutState,
    /** The quick search's and the clipboard note's combinations (ADR 0017), as above. */
    quickSearchShortcut: settings?.quickSearchShortcut,
    quickSearchShortcutState: settings?.quickSearchShortcutState,
    clipboardNoteShortcut: settings?.clipboardNoteShortcut,
    clipboardNoteShortcutState: settings?.clipboardNoteShortcutState,
    screenClipShortcut: settings?.screenClipShortcut,
    screenClipShortcutState: settings?.screenClipShortcutState,
    inboxShortcut: settings?.inboxShortcut,
    inboxShortcutState: settings?.inboxShortcutState,
    // Actions
    openNote,
    newNote,
    newStickyNote,
    // Pins, the note of the day and templates (ADR 0015)
    templates,
    newNoteFrom,
    openToday: () => void openToday(true),
    /** The title the note of the day has now, in the app's language. */
    todayLabel: todayTitle(new Date(now), language),
    // The note of the project's branch (ADR 0027)
    openBranch: () => void openBranch(true),
    /** The branch the project has checked out, as its note's title; `null` without one. */
    branchLabel: branch?.title ?? null,
    setRowPinned,
    saveAsTemplate,
    // Links and open tasks (ADR 0016), links to the open note (ADR 0024)
    outsideChanges,
    // A note from another project or level names it, so two notes of one title stay apart.
    backlinks: backlinkPlaces(
      shownBacklinks,
      {
        key: openScopeKey,
        path: note?.folder.path ?? null,
      },
      (path) => projectLabel({ path }),
    ),
    openBacklink,
    openNoteAt,
    saveAnswer,
    openSource,
    tickTask,
    moveTaskDue,
    // Shared project notes (ADR 0021)
    shared,
    sharedDialog: shared.dialog,
    sharedVisibleHits,
    sharedVisibleRows,
    openSharedHit,
    openSharedNote,
    openSharedColors,
    /** An image pasted into a shared note: they take none (ADR 0038). */
    imagesOnlyPrivate: () => {
      inform({ message: t("image.privateOnly") });
    },
    // Earlier versions (ADR 0019)
    versionsOf,
    restoreVersionOf,
    takeOffDesktop,
    backToList,
    putOnDesktop,
    bringToFront,
    backFromDesktop,
    pickOpenColor,
    restore,
    // Menus and views
    menu,
    menuOpen,
    toggleMenu,
    openMenu,
    leaveFor,
    backToNotes,
  };
}

export type NotesModel = ReturnType<typeof useNotesArea>;
