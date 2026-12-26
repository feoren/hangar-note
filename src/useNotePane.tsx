// One note pane (ADR 0071): the open note with its editor, its saving, its undo, its preview, its
// chat and its headings. The notes area has four of them for good (useNotesArea.tsx), so notes
// side by side never share a state, and a pane that moves to another zone keeps everything.
//
// What was typed leaves a pane in two ways only: into the file of the note it was typed in
// (noteSaving.ts), or because the person asked twice to leave a note that cannot be saved
// (leaveAnyway.ts). The pane itself never decides which note it shows; the notes area does.

import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type RefObject,
  type SetStateAction,
} from "react";

import {
  createBranchNote,
  createNote,
  createTodayNote,
  deleteEmptyNote,
  ignoreLinkTitle,
  isChanged,
  isReadOnly,
  MAX_NOTE_BYTES,
  noteBacklinks,
  readNote,
  readNoteImageText,
  renameNote,
  revealNotesFolder,
  storageError,
  toDesktop,
  utf8Bytes,
  writeNote,
  type LinkTarget,
  type NoteFolder,
  type OpenedNote,
  type Snooze,
} from "./api";
import { copyText } from "./clipboard";
import type { NoteColor } from "./colors";
import { createCursorStore } from "./cursorStats";
import type { DictationTarget } from "./dictation";
import { editorDue } from "./dueDates";
import { createNoteEditor, type NoteEditor } from "./editor";
import { editorCalc } from "./editorCalc";
import { dateHintWords } from "./editorDateHint";
import { foldWords } from "./editorFold";
import { formatBarWords } from "./editorFormatBar";
import type { EditorImageWords } from "./editorImages";
import { errorMessage, type ErrorAction, type ErrorMessage } from "./errors";
import { rememberSession, session } from "./hubSession";
import { UNTITLED_TITLES, type Language, type Translate } from "./i18n";
import { createLeaveAnyway } from "./leaveAnyway";
import type { LinkIndex } from "./linkSuggest";
import { AREA_LINE_NUMBERS, readLineNumbers } from "./lineNumbersChoice";
import { linkable, linkSuggestions, normalizeTitle } from "./links";
import { fileWords } from "./fileCardView";
import type { FileRefusal, FileScope } from "./noteFiles";
import type { ImageScope } from "./noteImages";
import {
  cleanTitle,
  GENERAL_FOLDER,
  isUntitled,
  mergedDraft,
  nextAutoTitle,
  noteKey,
  sameNote,
  titleFromText,
  type NoteRef,
} from "./notes";
import { createNoteSaving, type SaveOutcome, type SavePort } from "./noteSaving";
import {
  checklistProgress,
  editorText,
  noteExcerpt,
  noteLines,
  toggleTaskAtLine,
  type ChecklistProgress,
} from "./noteText";
import { clearNotice, type NoticeSlots } from "./notices";
import type { Notice } from "./NoticeSlot";
import { createOutlineStore, editorSections } from "./outline";
import { currentPlatform, type FindAction } from "./shortcuts";
import type { TaskBoardProps, TypedCards } from "./TaskBoardView";
import { dictation } from "./useDictation";
import type { Row, View } from "./useNotesArea";

const SAVE_DELAY_MS = 500;
/** Word count, progress and preview follow the text after a short pause. */
const STATS_DELAY_MS = 250;
/** How long a copy button of the preview says "Copied" (ADR 0024), as the editor's does. */
const COPIED_MS = 1500;
/** The running "Copied" moment of each copy button in the preview. */
const copiedTimers = new WeakMap<HTMLButtonElement, number>();
/** "Links to this note" are asked once another note stayed open this long (ADR 0024). */
export const BACKLINKS_DELAY_MS = 200;

const PLATFORM = currentPlatform();

/** "Note" in every language: a title created in another language also counts as new. */
export const UNTITLED_BASES = UNTITLED_TITLES;

/** The notes shown as preview, remembered while the app runs (hubSession.ts). */
const previewNotes = session.previews;
/** The same for those shown as task board (ADR 0077); a note is never in both. */
const boardNotes = session.boards;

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
  /** Put away until a day, as it was when opened or changed here (ADR 0074). */
  snooze?: Snooze | null;
  color: NoteColor;
  /** The sign before its title (ADR 0079). */
  symbol?: string | undefined;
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

export interface Stats {
  progress: ChecklistProgress;
  /** Title the note gets on leaving (automatic title), `null` if it keeps its own. */
  autoTitle: string | null;
  /** The title the first line gives (`titleFromText`), `null` without such a line. */
  firstTitle: string | null;
}

export function current(note: OpenedNote): Current {
  return {
    folder: { path: note.path },
    folderKey: note.folderKey,
    id: note.id,
    title: note.title,
    autoTitled: note.autoTitled,
    onDesktop: note.onDesktop,
    ...(note.archived === true ? { archived: true } : {}),
    ...(note.snooze == null ? {} : { snooze: note.snooze }),
    symbol: note.symbol,
    color: note.color,
  };
}

/** A note's saving with what it writes through, which changes with the language and the view. */
function connectedSaving() {
  let port: SavePort = {
    write: () => Promise.reject(new Error("not connected")),
    tooLarge: () => false,
    isChanged,
    read: () => Promise.resolve(null),
    appended: () => undefined,
    done: () => undefined,
  };
  return {
    saving: createNoteSaving(() => port),
    connect: (next: SavePort) => {
      port = next;
    },
  };
}

/** What the notes area lends its panes. */
export interface PaneEnv {
  t: Translate;
  writable: boolean;
  writableRef: RefObject<boolean>;
  view: View;
  /** Every note's title for links (ADR 0016), as state for rendering and as read now. */
  targets: LinkTarget[] | null;
  targetsRef: RefObject<LinkTarget[] | null>;
  /** The titles offered as links (ADR 0076), `null` for none. */
  linkIndex: LinkIndex | null;
  /** "Move into its own note" from the bar over a selection in a pane (ADR 0075). */
  splitRef: RefObject<(pane: number) => void>;
  lineNumbers: boolean;
  imagesOf: (folder: NoteFolder) => ImageScope;
  imageWords: EditorImageWords;
  /** The files attached to the notes of a folder (ADR 0065), and what is told about them. */
  filesOf: (folder: NoteFolder) => FileScope;
  startCopying: () => () => void;
  refuseFile: (refusal: FileRefusal) => void;
  languageRef: RefObject<Language>;
  textOffered: Promise<boolean>;
  keyOfFolder: (folder: NoteFolder) => string | null;
  inform: (notice: Notice) => void;
  report: (notice: Notice) => void;
  fail: (error: unknown) => void;
  toNotice: (
    message: ErrorMessage,
    source?: "save",
    actions?: Partial<Record<ErrorAction, () => void>>,
  ) => Notice;
  /** Warns that leaving would lose `text`, with "Copy as Markdown". */
  warnLeaving: (text: () => string, from?: Pick<Notice, "pane" | "about">) => void;
  sayRepeated: (next: string, undo: () => void) => void;
  setNotices: Dispatch<SetStateAction<NoticeSlots<Notice>>>;
  setList: Dispatch<SetStateAction<Row[] | null>>;
  reloadRef: RefObject<() => Promise<void>>;
  reloadFolders: () => void;
  /** Follows a link of this pane's note. */
  followLinkRef: RefObject<(title: string, pane: number) => void>;
  /** Whether another pane than `pane` has the note: one note never has two editors. */
  elsewhereRef: RefObject<(ref: NoteRef, pane: number) => boolean>;
  /** The focused pane: only its editor takes the focus when it is made again. */
  focusedRef: RefObject<{ readonly focus: number }>;
  /** Several notes show: a notice then names the note it is about. */
  severalRef: RefObject<boolean>;
}

export function useNotePane(index: number, env: PaneEnv) {
  const {
    t,
    writable,
    writableRef,
    view,
    targets,
    targetsRef,
    linkIndex,
    splitRef,
    lineNumbers,
    imagesOf,
    imageWords,
    filesOf,
    startCopying,
    refuseFile,
    languageRef,
    textOffered,
    keyOfFolder,
    inform,
    report,
    fail,
    toNotice,
    warnLeaving,
    sayRepeated,
    setNotices,
    setList,
    reloadRef,
    reloadFolders,
    followLinkRef,
    elsewhereRef,
    focusedRef,
    severalRef,
  } = env;
  const [note, setNote] = useState<Current | null>(null);
  const [stats, setStats] = useState<Stats>({
    progress: { done: 0, total: 0 },
    autoTitle: null,
    firstTitle: null,
  });
  const [previewHtml, setPreviewHtml] = useState<string | null>(null);
  const [previewTick, setPreviewTick] = useState(0);
  /** The text the task board shows, with the note it is of (`noteKey`). */
  const [boardText, setBoardText] = useState<{ key: string; text: string } | null>(null);
  const [renaming, setRenaming] = useState(false);
  /** Typed text waits for its save (the footer says "Saving…" instead of "Saved"). */
  const [dirty, setDirty] = useState(false);
  /** The open draft has text that could not become a note (read only): offer to copy it. */
  const [held, setHeld] = useState(false);
  /** The open note's last save failed; it stays open until a save works. */
  const [unsaved, setUnsaved] = useState(false);
  /** The chat at the foot of the note is open (ADR 0050). */
  const [chatOpen, setChatOpen] = useState(false);
  /**
   * The notes that link to the open note (ADR 0024), with the note they were asked for, so a
   * list asked for another note is never shown under this one.
   */
  const [backlinks, setBacklinks] = useState<{ key: string; notes: LinkTarget[] } | null>(null);

  const noteRef = useRef<Current | null>(null);
  const textRef = useRef("");
  /** What a save needs and what it tells is said anew with every render (`connect`). */
  const [{ saving, connect }] = useState(connectedSaving);
  const saveTimer = useRef<number | null>(null);
  const statsTimer = useRef<number | null>(null);
  const creating = useRef<Promise<boolean> | null>(null);
  /** Counts the notes asked for here: an answer for an older one is dropped. */
  const generation = useRef(0);
  /** The note on its way into this pane, so it is not opened in a second one meanwhile. */
  const opening = useRef<NoteRef | null>(null);
  /** Counts the notes shown, so a dictation knows whether its note is still the open one. */
  const shownNotes = useRef(0);
  /** The same count for what renders: a draft that becomes a note is still the note shown. */
  const [shownCount, setShownCount] = useState(0);
  const editorHost = useRef<HTMLDivElement | null>(null);
  /** The cursor's numbers for the status line; only the status line renders when they change. */
  const [cursor] = useState(createCursorStore);
  /** The open note's headings, for its outline and the command search (ADR 0063). */
  const [outline] = useState(createOutlineStore);
  const editor = useRef<NoteEditor | null>(null);
  /** The element `editor` was made in; a new one (after the trash or another look) needs its own. */
  const editorOn = useRef<HTMLDivElement | null>(null);
  /** The editor had the focus: a new one (another look, back from the trash) takes it over. */
  const editorFocused = useRef(false);
  /** A note was opened to be written in before its editor had an element (paper's sheet). */
  const focusWanted = useRef(false);
  const leaveAnyway = useRef(createLeaveAnyway());
  /** The text a draft began with (a template's, a captured one), to tell what was typed into it. */
  const draftStart = useRef("");
  /** What a draft holds that is worth nothing: a template's text, or text given up on leaving. */
  const untouched = useRef("");
  /** The draft was left without its text (`dropText`); what was `untouched` before that. */
  const givenUp = useRef<string | null>(null);
  /** A note left without its text, still in the editor: it counts again once it is on screen. */
  const leftWithout = useRef<{ key: string; text: string } | null>(null);
  /** The draft that may not become a note: its note of the day sits on the desktop. */
  const heldDraft = useRef<Current | null>(null);
  /** The draft another note took the place of, with its text, while its own note is being made. */
  const leftDraft = useRef<{ draft: Current; text: string } | null>(null);
  /** The note on its way onto the desktop (`noteKey`): it takes no more text here. */
  const frozen = useRef<string | null>(null);
  /** Notes are being merged, or that is taken back (ADR 0075): no text is taken until it is done. */
  const heldStill = useRef(false);
  /** Words typed on the task board that are not in the text yet. */
  const typedCards = useRef<TypedCards | null>(null);
  /** The translation the editor's link tooltips use, current after a change of language. */
  const tRef = useRef(t);
  /** A line to show once the note opened from the open tasks is in the editor. */
  const pendingLine = useRef<{ key: string; line: number } | null>(null);
  /** `ensureCreated` as it is now, for "Try again" in a notice; filled below. */
  const ensureCreatedRef = useRef<(again?: boolean) => Promise<boolean>>(() =>
    Promise.resolve(true),
  );
  /** The notice for a note changed outside; filled below. */
  const changedNotice = useRef<() => Notice>(() => ({ message: "" }));

  const viewKey = note?.id == null || note.onDesktop ? null : noteKey({ ...note, id: note.id });
  const previewShown = viewKey !== null && previewNotes.has(viewKey);
  const boardShown = viewKey !== null && boardNotes.has(viewKey);
  /** The editor is out of sight: the preview or the task board (ADR 0077) is shown instead. */
  const preview = previewShown || boardShown;

  /** This pane as the source of a notice, and its note's name while several notes show. */
  const from = useCallback((): Pick<Notice, "pane" | "about"> => {
    const open = noteRef.current;
    if (!severalRef.current || open === null) return { pane: index };
    const title = open.title === "" ? titleFromText(textRef.current) : open.title;
    return { pane: index, about: title ?? tRef.current("notes.quickNote") };
  }, [index, severalRef]);

  useEffect(() => {
    tRef.current = t;
    editor.current?.refreshLinks();
  }, [t, targets]);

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

  /** Whether the pane shows `ref`. */
  const holds = useCallback((ref: NoteRef): boolean => {
    const open = noteRef.current;
    return open?.id != null && sameNote({ folder: open.folder, id: open.id }, ref);
  }, []);

  // ---- Saving ----------------------------------------------------------------------------------

  const stopSaveTimer = useCallback(() => {
    if (saveTimer.current === null) return;
    window.clearTimeout(saveTimer.current);
    saveTimer.current = null;
  }, []);

  const flush = useCallback((): Promise<boolean> => {
    stopSaveTimer();
    return saving.flush();
  }, [saving, stopSaveTimer]);

  /** A text that did not reach its file says why, with the button that helps. */
  const sayNotSaved = useCallback(
    (error: unknown, folder: NoteFolder, retry: () => void) => {
      const message = errorMessage(error, "save");
      if (message === null) {
        fail(error);
        return;
      }
      report({
        ...toNotice(message, "save", {
          retry,
          openFolder: () => void revealNotesFolder(folder).catch(fail),
        }),
        ...from(),
      });
    },
    [fail, from, report, toNotice],
  );

  /** What a save that was tried means for the person: this pane's marks, notices and row. */
  const saveDone = (outcome: SaveOutcome) => {
    if (outcome.kind !== "saved") setUnsaved(true);
    switch (outcome.kind) {
      case "tooLarge":
        report({ message: t("notes.tooLarge"), source: "save", ...from() });
        return;
      case "changed":
        report(changedNotice.current());
        // The row still shows the last save, which the change outside replaced on disk.
        void reloadRef.current();
        return;
      case "failed":
        sayNotSaved(outcome.error, outcome.job.folder, () => void flush());
        return;
      case "saved": {
        const { job } = outcome;
        setUnsaved(false);
        // Typed meanwhile: that text is still on its way.
        if (!outcome.more) setDirty(false);
        // A save error is fixed once a save works again; another pane's stays.
        setNotices((slots) => {
          const mine = slots.unsaved?.pane === index ? clearNotice(slots, "unsaved") : slots;
          const error = mine.error;
          return error?.source === "save" && (error.pane === undefined || error.pane === index)
            ? clearNotice(mine, "error")
            : mine;
        });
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
      }
    }
  };
  useEffect(() => {
    connect({
      write: (job) => writeNote(job.folder, job.id, job.text, job.base),
      tooLarge: (text) => utf8Bytes(text) > MAX_NOTE_BYTES,
      isChanged,
      read: async (ref) => {
        try {
          return await readNote(ref.folder, ref.id);
        } catch (error) {
          // Gone: the refusal stands. A failed reading is a failed save, tried again later.
          if (storageError(error) === "not-found") return null;
          throw error;
        }
      },
      appended: (job) => {
        if (!holds(job)) return;
        textRef.current = job.text;
        editor.current?.update(job.text);
        computeStats(job.text, noteRef.current);
        setPreviewTick((tick) => tick + 1);
      },
      done: saveDone,
    });
  });

  /**
   * The open draft holds text of the person that is in no note: it could not be made, or not yet.
   * Such a text never counts as saved. A draft that is empty or still as its template began holds
   * nothing.
   */
  const draftAtRisk = useCallback((): boolean => {
    const text = textRef.current;
    return noteRef.current?.id === null && text.trim() !== "" && text !== untouched.current;
  }, []);

  /**
   * Creates the quick note in the backend as soon as it has content. `true` when the open draft
   * is a note now (or needs none yet). The list shows the new note at once. `again`: also a draft
   * that is held, whose note may have left the desktop meanwhile.
   */
  const ensureCreated = useCallback(
    async (again = false): Promise<boolean> => {
      if (creating.current) return creating.current;
      const draft = noteRef.current;
      if (!draft || draft.id !== null || textRef.current.trim() === "") return true;
      // A draft held because its note sits on the desktop: its text stays here to be copied.
      const heldBefore = draft === heldDraft.current;
      if (heldBefore && !again) return true;
      const start = draftStart.current;
      /** The draft's own text, also once this pane shows another note. */
      const typed = (): string => {
        const left = leftDraft.current;
        return noteRef.current !== draft && left?.draft === draft ? left.text : textRef.current;
      };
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
          const madeIn = made.path === null ? GENERAL_FOLDER : { path: made.path };
          const beside = existed && elsewhereRef.current({ folder: madeIn, id: made.id }, index);
          if (existed && (made.onDesktop || beside)) {
            // The note of the day or of the branch sits on the desktop, where its sticky note is
            // its only editor: a save here would be refused. It comes to the front there, and what
            // was typed stays in this draft, held with "Copy as Markdown", never lost (ADR 0015).
            // The same while another pane has that note open (ADR 0071): that pane is its editor.
            heldDraft.current = draft;
            if (noteRef.current === draft) setHeld(true);
            // Once is enough: leaving the draft tries again and would bring it up each time.
            if (made.onDesktop && !heldBefore) void toDesktop(madeIn, made.id).catch(fail);
            return false;
          }
          // A note of the day or of the branch that was there already (made elsewhere meanwhile,
          // or found by its title) keeps its text: what was typed here goes below it, and it is no
          // new note, so emptying it never deletes it (ADR 0015, ADR 0027).
          const text = existed ? mergedDraft(made.text, typed(), start) : typed();
          const created: Current = {
            ...current(made),
            ...(existed || draft.today === undefined ? {} : { today: draft.today }),
            ...(existed || draft.branch === undefined ? {} : { branch: draft.branch }),
          };
          // The window may already show another note; then the new one is only saved.
          if (noteRef.current === draft) {
            noteRef.current = created;
            saving.opened({ folder: created.folder, id: made.id }, made.version, made.text);
            setNote(created);
            setHeld(false);
            if (existed) {
              textRef.current = text;
              editor.current?.update(text);
            }
          }
          if (existed && text === made.text) return true;
          saving.put({
            folder: created.folder,
            id: made.id,
            text,
            base: made.version,
            stored: made.text,
          });
          const saved = await flush();
          // Creating a note is not announced by the backend (the notes area made it itself).
          reloadFolders();
          void reloadRef.current();
          return saved;
        } catch (e) {
          if (isReadOnly(e)) writableRef.current = false;
          if (noteRef.current === draft) setHeld(true);
          sayNotSaved(e, draft.folder, () => void ensureCreatedRef.current(true));
          return false;
        }
      })();
      creating.current = work;
      const made = await work;
      creating.current = null;
      return made;
    },
    [
      elsewhereRef,
      fail,
      flush,
      index,
      reloadFolders,
      reloadRef,
      sayNotSaved,
      saving,
      t,
      writableRef,
    ],
  );
  useEffect(() => {
    ensureCreatedRef.current = ensureCreated;
  });

  /** The text as the editor has it; without one (its pane is out of the page) as it will have it. */
  const shownText = useCallback(() => editor.current?.text() ?? editorText(textRef.current), []);
  /** Words typed on a card go into the text; `false`: they could not and are still on the board. */
  const takeCards = useCallback(
    () => typedCards.current === null || typedCards.current.take(shownText()),
    [shownText],
  );

  /**
   * `fresh`, just read, is on the desktop, and showing it takes the board away: words still on the
   * board go into the text, which then wins over what was read. `true`: `fresh` must not show.
   */
  const cardsKeep = useCallback(
    (fresh: OpenedNote): boolean => {
      if (!fresh.onDesktop || typedCards.current?.waiting() !== true) return false;
      takeCards();
      return true;
    },
    [takeCards],
  );

  /** Nothing typed here waits or is on its way: the pane can show something else at once. */
  const settled = useCallback(
    () =>
      creating.current === null &&
      !saving.waits() &&
      !saving.busy() &&
      !draftAtRisk() &&
      typedCards.current?.waiting() !== true,
    [draftAtRisk, saving],
  );

  /**
   * Everything typed here goes to disk; a draft that could not become a note is tried once more.
   * `false`: some of it is still only here.
   */
  const settle = useCallback(async (): Promise<boolean> => {
    // Again for what was typed while it ran.
    do {
      if (!takeCards()) return false;
      await (creating.current ?? Promise.resolve(true));
      // A captured text nobody typed into is only held: it is never made into a note here.
      if (draftAtRisk() && textRef.current !== draftStart.current) await ensureCreated(true);
      if (!(await flush()) || draftAtRisk()) return false;
    } while (!settled());
    return true;
  }, [draftAtRisk, ensureCreated, flush, settled, takeCards]);

  const leaveOnce = useCallback(async (): Promise<boolean> => {
    if (!takeCards()) return false;
    // An image on its way into a new or empty note: waited for, or the note would be dropped as
    // empty and the image with it.
    const empty = noteRef.current?.id === null || textRef.current.trim() === "";
    const images = empty ? editor.current?.pendingImages() : null;
    if (images) await images;
    // The same for words still being spoken or recognized.
    const spoken = empty ? dictation.finishing() : null;
    if (spoken) await spoken;
    const saved = await settle();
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
  }, [reloadRef, settle, takeCards, writableRef]);

  /**
   * Leaving the open note: save, give a new note its title from the first line, and drop a new
   * note that ended up empty; again for what was typed meanwhile. `false` when the text could not
   * be saved, also that of a draft that could not become a note.
   */
  const leave = useCallback(async (): Promise<boolean> => {
    do {
      if (!(await leaveOnce())) return false;
    } while (!settled());
    return true;
  }, [leaveOnce, settled]);

  /** The text shown now, for a notice that stays: never the text of another note, or of none. */
  const textToCopy = useCallback((): (() => string) => {
    const shownAt = shownNotes.current;
    const text = textRef.current;
    return () => (shownNotes.current === shownAt ? textRef.current : text);
  }, []);

  /** The open note cannot be saved: it stays, with a warning and "Copy as Markdown". */
  const warnUnsaved = useCallback(() => {
    warnLeaving(textToCopy(), from());
  }, [from, textToCopy, warnLeaving]);

  /** The warning that leaving would lose text is over, if it was about this pane. */
  const clearWarning = useCallback(() => {
    setNotices((slots) => (slots.unsaved?.pane === index ? clearNotice(slots, "unsaved") : slots));
  }, [index, setNotices]);

  /** Lets the text go that cannot be saved; only after the person asked twice to leave it. */
  const dropText = useCallback(() => {
    stopSaveTimer();
    typedCards.current?.drop();
    // Left without the text after a change outside: the row shows the note as its file is now.
    if (saving.conflicted()) void reloadRef.current();
    const open = noteRef.current;
    if (open?.id != null && saving.waits())
      leftWithout.current = {
        key: noteKey({ folder: open.folder, id: open.id }),
        text: textRef.current,
      };
    saving.drop();
    // A draft given up is not made into a note later after all.
    if (draftAtRisk()) {
      givenUp.current = untouched.current;
      untouched.current = textRef.current;
    }
    leaveAnyway.current.reset();
    setUnsaved(false);
    setDirty(false);
    setNotices((slots) => {
      const calm = slots.unsaved?.pane === index ? clearNotice(slots, "unsaved") : slots;
      const error = calm.error;
      return error === null || (error.pane !== undefined && error.pane !== index)
        ? calm
        : clearNotice(calm, "error");
    });
  }, [draftAtRisk, index, reloadRef, saving, setNotices, stopSaveTimer]);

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
      saving.typed(open.folder, open.id, next);
      setDirty(true);
      stopSaveTimer();
      saveTimer.current = window.setTimeout(() => void flush(), SAVE_DELAY_MS);
    },
    [computeStats, ensureCreated, flush, saving, stopSaveTimer],
  );
  useEffect(() => {
    editor.current?.setLineNumbers(lineNumbers);
  }, [lineNumbers]);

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
          followLinkRef.current(title, index);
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
            splitRef.current(index);
          },
        },
      },
      sections: { words: foldWords(t), store: outline },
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
    followLinkRef,
    splitRef,
    index,
    targetsRef,
    t,
    cursor,
    linkScope,
    imagesOf,
    imageWords,
    filesOf,
    languageRef,
    startCopying,
    refuseFile,
    textOffered,
    fail,
    inform,
    report,
    outline,
  ]);

  useEffect(
    () => () => {
      editor.current?.destroy();
      editor.current = null;
    },
    [],
  );

  /** Whether the open note takes no text here: read only, held still, or on its way onto the desktop. */
  const lockedNow = useCallback((): boolean => {
    const open = noteRef.current;
    return (
      !writableRef.current ||
      heldStill.current ||
      (open?.id != null && frozen.current === noteKey({ folder: open.folder, id: open.id }))
    );
  }, [writableRef]);

  /** `ref` takes no more text here until it is on the desktop; `null`: it does again. */
  const freeze = useCallback(
    (ref: NoteRef, on: boolean) => {
      if (on) frozen.current = noteKey(ref);
      else if (frozen.current === noteKey(ref)) frozen.current = null;
      editor.current?.setReadOnly(lockedNow());
    },
    [lockedNow],
  );

  /** Whatever note is here takes no text while notes are merged, until `on` is `false` again. */
  const holdStill = useCallback(
    (on: boolean) => {
      // Words still on the board count as typed before.
      if (on) takeCards();
      heldStill.current = on;
      editor.current?.setReadOnly(lockedNow());
    },
    [lockedNow, takeCards],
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
      if (before?.id === null && before !== open) {
        leftDraft.current =
          creating.current === null ? null : { draft: before, text: textRef.current };
      }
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
      saving.settle();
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
        if (view === null) {
          // Out of the page (a narrow window shows another pane): the editor of the note before
          // must not write into this one. It is made again with the element, from the text here.
          editor.current?.destroy();
          editor.current = null;
        }
        if (inPlace) view?.update(content);
        else view?.load(content);
        view?.setReadOnly(lockedNow());
        if (focus && view) {
          requestAnimationFrame(() => {
            view.focus();
          });
        } else if (focus) {
          focusWanted.current = true;
        }
      }
    },
    [computeStats, ensureEditor, lockedNow, saving],
  );

  /** Puts a note into the editor as it was just read; its next save goes against that version. */
  const showNote = useCallback(
    (fresh: OpenedNote, focus: boolean) => {
      const open = current(fresh);
      saving.opened({ folder: open.folder, id: fresh.id }, fresh.version, fresh.text);
      show(open, fresh.text, focus);
    },
    [saving, show],
  );

  /**
   * The open note's text could not be saved, so what was asked for does not happen and the text
   * stays. After a change outside nothing is sent again, so nothing else says why: the notice
   * comes back in case it was closed.
   */
  const textStays = useCallback(() => {
    if (saving.conflicted()) report(changedNotice.current());
  }, [report, saving]);

  useEffect(() => {
    editor.current?.setReadOnly(lockedNow());
  }, [lockedNow, writable]);

  // A draft given up for another page is on screen again on the way back: its text counts again.
  useEffect(() => {
    if (view !== "browse") return;
    const left = leftWithout.current;
    leftWithout.current = null;
    const open = noteRef.current;
    if (
      left !== null &&
      open?.id != null &&
      left.key === noteKey({ folder: open.folder, id: open.id }) &&
      left.text === textRef.current
    )
      onEditorChangeRef.current(left.text);
    if (givenUp.current === null) return;
    untouched.current = givenUp.current;
    givenUp.current = null;
  }, [view]);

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
    const focused =
      (editorFocused.current || focusWanted.current) && focusedRef.current.focus === index;
    editorFocused.current = false;
    focusWanted.current = false;
    const fresh = ensureEditor();
    fresh?.load(textRef.current);
    fresh?.setReadOnly(lockedNow());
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

  /** Where a dictation started now would write: the note here, only while it is still that one. */
  const dictationTarget = (): DictationTarget | null => {
    const open = noteRef.current;
    if (view !== "browse" || preview || !writable || open === null || open.onDesktop) return null;
    if (lockedNow()) return null;
    if (editor.current === null || editorHost.current?.isConnected !== true) return null;
    const shownAt = shownNotes.current;
    return {
      insert: (text) =>
        shownNotes.current === shownAt &&
        noteRef.current?.onDesktop === false &&
        (editor.current?.dictate(text) ?? false),
      anchor: () => editorHost.current,
    };
  };

  /**
   * Another note, a draft (`null`) or nothing is on its way in. The number stays `generation` until
   * the next one is asked for, so an answer for an older one is told apart.
   */
  const begin = useCallback((ref: NoteRef | null): number => {
    generation.current += 1;
    opening.current = ref;
    return generation.current;
  }, []);

  /** What `begin` numbered `mine` is here, or did not come. */
  const arrived = useCallback((mine: number) => {
    if (mine === generation.current) opening.current = null;
  }, []);

  /** `line` shows once `ref` is in the editor here. */
  const awaitLine = useCallback((ref: NoteRef, line: number) => {
    pendingLine.current = { key: noteKey(ref), line };
  }, []);

  /**
   * A draft starts with `text`, so what is typed into it is told apart. `captured`: the text is
   * the person's, not a template's; it is worth a warning from the start.
   */
  const startText = useCallback((text: string, captured: boolean) => {
    draftStart.current = text;
    untouched.current = captured ? "" : text;
    givenUp.current = null;
  }, []);

  /** Shows nothing; the caller has saved the note before. */
  const clear = useCallback(() => {
    show(null, "", false);
  }, [show]);

  /** A change of the note's own data (color, archive), already stored; never its text. */
  const patch = useCallback((change: Partial<Omit<Current, "folder" | "id">>) => {
    const open = noteRef.current;
    if (open === null) return;
    const next = { ...open, ...change };
    noteRef.current = next;
    setNote(next);
  }, []);

  /**
   * After a list load: the open note's sticky note was closed or opened elsewhere, so it is edited
   * here again, or no longer, fresh from disk, once a save on its way has landed.
   */
  const followRows = useCallback(
    async (rows: readonly Row[]) => {
      const run = saving.running();
      await run;
      const open = noteRef.current;
      if (open?.id == null) return;
      const row = rows.find((r) => sameNote(r, { folder: open.folder, id: open.id ?? "" }));
      // Never over text that waits or was refused: the next list after it settled shows it.
      if (!row || row.onDesktop === open.onDesktop || saving.waits()) return;
      const fresh = await readNote(open.folder, open.id);
      if (noteRef.current !== open || saving.waits() || saving.running() !== run) return;
      if (!cardsKeep(fresh)) showNote(fresh, false);
    },
    [cardsKeep, saving, showNote],
  );

  /**
   * The open note again as its file is now, after a change outside (Hangar, a sync), without a
   * click: only while nothing typed here waits for its save and no save is on its way. With
   * unsaved text the next save is refused as `changed`, and that notice asks first.
   */
  const refresh = useCallback(async () => {
    const run = saving.running();
    await run;
    const open = noteRef.current;
    if (open?.id == null || open.onDesktop || creating.current !== null || saving.waits()) return;
    const key = noteKey({ folder: open.folder, id: open.id });
    const known = saving.versionOf(key);
    let fresh: OpenedNote;
    try {
      fresh = await readNote(open.folder, open.id);
    } catch {
      // Deleted or unreadable: the list shows what is left, the next save says why.
      return;
    }
    // A save that started while the note was read has taken its text along; the text in the
    // editor is newer than the file read here.
    if (noteRef.current !== open || saving.waits() || saving.running() !== run) return;
    // Another reading was taken meanwhile: this one may be older.
    if (saving.versionOf(key) !== known || known === fresh.version) return;
    if (cardsKeep(fresh)) return;
    // The focus stays where it is, as the editor does.
    showNote(fresh, false);
  }, [cardsKeep, saving, showNote]);

  useEffect(
    () => () => {
      void flush();
      for (const timer of [saveTimer, statsTimer]) {
        if (timer.current !== null) window.clearTimeout(timer.current);
      }
    },
    [flush],
  );

  // The task board shows the text as it stands, after every change.
  useEffect(() => {
    if (!boardShown) return;
    let live = true;
    void Promise.resolve().then(() => {
      if (live) setBoardText({ key: viewKey, text: shownText() });
    });
    return () => {
      live = false;
    };
  }, [boardShown, viewKey, previewTick, note, shownText]);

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
  }, [previewShown, previewTick, note, writable, report, t, targets, targetsRef]);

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
      // Another note took this pane meanwhile: it keeps its own name, text and file.
      if (holds({ folder: open.folder, id: open.id })) {
        patch({ title, autoTitled: false });
        computeStats(textRef.current, noteRef.current);
      }
      void reloadRef.current();
      // Links were rewritten, maybe a link to itself (security review N2): the editor takes the
      // note as it is now, text and version, while nothing typed waits, so the next save after F2
      // is no needless conflict.
      if (relinked !== null && relinked.relinked > 0) await refresh();
      if (relinked !== null && relinked.skipped > 0) {
        // A title with brackets cannot stand in a link: that, not a change, is why.
        const key = linkable(title) ? "links.relinkSkipped" : "links.relinkUnlinkable";
        inform({ message: t(key, { count: relinked.skipped }) });
      }
    } catch (e) {
      fail(e);
    }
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

  /** Whether the pane still shows the note the board was drawn for. */
  const boardHere = () => {
    const open = noteRef.current;
    return (
      open?.id != null &&
      !open.onDesktop &&
      viewKey === noteKey({ folder: open.folder, id: open.id })
    );
  };
  /** What the task board needs, while it is shown; whether it has the focus is the area's to say. */
  const taskBoard: Omit<TaskBoardProps, "active"> | null = !boardShown
    ? null
    : {
        t,
        platform: PLATFORM,
        text: boardText?.key === viewKey ? boardText.text : "",
        writable,
        due: editorDue(t).format,
        typedRef: typedCards,
        onChange: (text, next) => {
          // Words of this board never go into the note that took its place.
          if (!boardHere()) return false;
          const applied = editor.current?.apply(text, next) === true;
          if (!applied) inform({ message: t("board.changed"), ...from() });
          setBoardText({ key: viewKey, text: shownText() });
          return applied;
        },
        onRepeated: (date) => {
          inform({ message: t("board.repeated", { date: editorDue(t).format(date) }) });
        },
        onHistory: (step) => {
          editor.current?.history(step);
          setBoardText({ key: viewKey, text: shownText() });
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
    followLinkRef.current(title, index);
  };

  /**
   * A click on a checkbox in the preview ticks the task in the text, through the editor; one on a
   * code block's copy button copies the block (ADR 0024) and says "Copied" on the button a moment.
   */
  const onPreviewClick = (event: React.MouseEvent<HTMLDivElement>) => {
    const title = previewLink(event.target);
    if (title !== null) {
      event.preventDefault();
      followLinkRef.current(title, index);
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
      dropText();
      showNote(fresh, true);
      void reloadRef.current();
    } catch (e) {
      fail(e);
    }
  };

  /** "Changed outside" with "Reload" (asks first) and "Copy as Markdown". */
  const conflictNotice = (text = textToCopy()): Notice => ({
    message: t("error.changed"),
    source: "save",
    ...from(),
    action: {
      label: t("notes.reloadNote"),
      run: () => {
        report({
          message: t("notes.reloadDiscards"),
          source: "save",
          ...from(),
          action: {
            label: t("notes.reloadConfirm"),
            run: () => {
              void reloadChanged();
            },
          },
          secondAction: {
            label: t("notes.reloadCancel"),
            run: () => {
              report(conflictNotice(text));
            },
          },
        });
      },
    },
    secondAction: {
      label: t("notes.copyMarkdown"),
      run: () => {
        // The result shows inside the notice itself, as in the warning on leaving.
        void copyText(text()).then((copied) => {
          setNotices((slots) =>
            slots.error?.pane !== index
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

  useEffect(() => {
    changedNotice.current = () => conflictNotice();
  });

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
  /** "Untick all" (ADR 0024), one change with its own "Undo". */
  const untickAll = () => {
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
  };

  const attachEditorHost = useCallback((element: HTMLDivElement | null, gone?: HTMLElement) => {
    if (element !== null || editorHost.current === gone) editorHost.current = element;
  }, []);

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

  const ownSections = editorSections(outline);
  /** The board shows no headings: the text comes back first, then the heading is gone to. */
  const jumpFromBoard = (line: number) => {
    const open = noteRef.current;
    showAs("text");
    window.requestAnimationFrame(() => {
      if (noteRef.current === open) ownSections.jump(line);
    });
  };

  return {
    index,
    // What it shows
    note,
    stats,
    shownTitle,
    titleShown,
    preview,
    previewShown,
    previewHtml,
    taskBoard,
    renaming,
    dirty,
    held,
    unsaved,
    shownCount,
    backlinks: shownBacklinks,
    chatOpen,
    cursor,
    /** The headings and folding; the preview and the board fold nothing. */
    sections: boardShown
      ? { ...ownSections, jump: jumpFromBoard, fold: null }
      : previewShown
        ? { ...ownSections, jump: jumpInPreview, fold: null }
        : ownSections,
    // Its parts, for the notes area's own steps
    noteRef,
    textRef,
    editor,
    editorHost,
    saving,
    shownNotes,
    generation,
    opening,
    leaveAnyway,
    untouched,
    // Steps
    begin,
    arrived,
    awaitLine,
    startText,
    freeze,
    holdStill,
    cardsKeep,
    setRenaming,
    setHeld,
    setChatOpen,
    setPreviewTick,
    computeStats,
    flush,
    settle,
    settled,
    leave,
    warnUnsaved,
    clearWarning,
    dropText,
    show,
    showNote,
    clear,
    holds,
    patch,
    textStays,
    followRows,
    refresh,
    commitRename,
    showAs,
    togglePreview,
    toggleBoard,
    onPreviewClick,
    onPreviewKeyDown,
    tickOpenNote,
    untickAll,
    searchHere,
    attachEditorHost,
    dictationTarget,
  };
}

export type NotePane = ReturnType<typeof useNotePane>;
