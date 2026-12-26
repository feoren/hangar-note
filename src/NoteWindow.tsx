// One sticky note in its own frameless window (ADR 0001), in the look the settings name
// (ADR 0004). In both looks a header in the note's color is always there and moves the window:
// - hangar: the header names the note and its checklist progress; the formatting bar at the
//   bottom says whether the text is saved and keeps its place while hidden, so the text never
//   moves.
// - paper: the header holds only the buttons; the formatting bar floats over the text's bottom
//   edge while you write or point at the note.
// The editor's element is the same in every look, so switching keeps the text, the cursor and
// what waits to be saved. Typing is saved 500 ms after the last keystroke, at once on blur and
// close, and before the backend deletes the note from the notes area, quits or flushes.
//
// Any note can sit on the desktop (ADR 0002); while it does, this window is its only editor. Its
// title follows the first line as in the notes area, and a new note closed empty goes to the trash.
// The header also carries Hangar Drive's sign (DriveSign.tsx, the compact one) while Hangar Drive
// is installed.
// A note can turn see-through while it is not in use (ADR 0018, stickyFade.ts); its window is
// built transparent for that. A double click on the header, or "Roll up" in the menu, rolls the
// note up to its header (ADR 0034, rollUp.ts); the editor stays mounted, only the window shrinks.
// Several notes can be tabs of one window (ADR 0043, NoteTabs.tsx). Each still has its own window
// and view, of which only the active one shows, so before switching, closing or moving a tab
// this view saves, and stays in front when it cannot.

import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import {
  activateTab,
  moveTab,
  addStickyFile,
  addStickyImage,
  openStickyFile,
  pickStickyFiles,
  readStickyFile,
  closeNote,
  closeTab,
  closeTabs,
  detachTab,
  NO_ANSWER_ERROR,
  noteTabs,
  onTabsChanged,
  deleteEmptyNote,
  deleteNote,
  followLink,
  getStatus,
  getSticky,
  isChanged,
  MAX_NOTE_BYTES,
  newSticky,
  noteFlushed,
  onChangedOutside,
  onCloseRequested,
  onDeleteRequested,
  onFlushRequested,
  onLookChanged,
  onRuleCleared,
  openHub,
  renameNote,
  sendStickyToHangar,
  setNoteColor,
  addOwnColor,
  setNoteOnTop,
  noteRolledUp,
  setNoteRolledUp,
  setNoteSeeThrough,
  setNoteProjectOnly,
  setNoteProgram,
  imageTextStatus,
  readStickyImageText,
  showVersions,
  printSticky,
  storageError,
  utf8Bytes,
  windowReady,
  readStickyImage,
  writeSticky,
  type NoteFolder,
  type OpenedNote,
  type TabRow,
} from "./api";
import { APPEND_TRIES, mergeAppend } from "./appendMerge";
import {
  colorName,
  MAX_OWN_COLORS,
  paletteColors,
  type OwnColor,
  noteTone,
  swatchColor,
  toneVariables,
  type NoteColor,
  type Theme,
} from "./colors";
import { copyText } from "./clipboard";
import { ColorPicker } from "./ColorPicker";
import { CursorFooter } from "./CursorFooter";
import { dictation, useDictationTarget, useDictationView } from "./useDictation";
import { useNoteSynced } from "./driveSync";
import { DriveSign } from "./DriveSign";
import { createCursorStore } from "./cursorStats";
import { editorDue } from "./dueDates";
import { dateHintWords } from "./editorDateHint";
import { createNoteEditor, type NoteEditor } from "./editor";
import { editorCalc } from "./editorCalc";
import type { Format } from "./editorFormat";
import { formatBarWords } from "./editorFormatBar";
import { takeFindKey } from "./findKeys";
import { errorMessage } from "./errors";
import { UNTITLED_TITLES, useT, type Language, type MessageKey } from "./i18n";
import {
  BulletIcon,
  CheckIcon,
  ChevronDownIcon,
  CloseIcon,
  MoreIcon,
  PlusIcon,
  SendIcon,
  TaskIcon,
} from "./icons";
import { createLeaveAnyway } from "./leaveAnyway";
import { readLineNumbers, STICKY_LINE_NUMBERS, useLineNumbers } from "./lineNumbersChoice";
import type { Look } from "./looks";
import { NoteTabs, PANEL_ID, tabId } from "./NoteTabs";
import { movedTo } from "./tabDrag";
import { HangarSendDialog } from "./HangarSendDialog";
import { isWaiting } from "./hangarSend";
import { focusFirstItem, moveMenuFocus } from "./menuKeys";
import { nextAutoTitle } from "./notes";
import { loadNoteFont } from "./noteTextStyle";
import { checklistProgress, type ChecklistProgress } from "./noteText";
import { hasTrouble, isRollGesture, noticeKey, useRollUp } from "./rollUp";
import { createSaver, type Saver, type SaveState } from "./saver";
import { useStickyCalm } from "./stickyCalm";
import { UnsavedMark } from "./UnsavedMark";
import { fadeVariables, isFaded } from "./stickyFade";
import {
  currentPlatform,
  endsComposition,
  findShortcutLabel,
  matchNoteShortcut,
  matchPrintShortcut,
  matchTabShortcut,
  shortcutLabel,
  type NoteAction,
} from "./shortcuts";
import { ChatButton, NoteChat } from "./NoteChat";
import { inChat } from "./chatRules";
import { useHangarInstalled, useHangarWaiting } from "./useHangar";
import { fileWords } from "./fileCardView";
import { fileScope, type FileRefusal } from "./noteFiles";
import { createImageCache } from "./noteImages";
import { useImageNotice } from "./useImageNotice";
import { ProgramMenu } from "./ProgramMenu";
import { SymbolMark } from "./symbolIcons";

interface Props {
  /** The window's label (`note-<scope>-<id>`); requests to this window carry it. */
  label: string;
  theme: Theme;
  colorNames: Partial<Record<NoteColor, string>>;
  ownColors?: readonly OwnColor[];
  look: Look;
  /** The UI language, for the numbers of the status line. */
  language: Language;
}

const PLATFORM = currentPlatform();
const UNTITLED_BASES = UNTITLED_TITLES;

type KeyedAction = Exclude<NoteAction, "leave">;

const FORMATS: readonly (Format & KeyedAction)[] = ["bold", "italic", "strike", "bullet", "task"];
/** The checklist progress in the hangar look's header follows the text after a short pause. */
const PROGRESS_DELAY_MS = 250;
/** The backend's time for a second try (`QUIT_ANYWAY_WITHIN`). */
const UNANSWERED_MS = 10_000;
/** How long, and how often at most, a refused request for the tabs waits before it asks again. */
const TABS_RETRY_MS = 100;
const TABS_RETRIES = 50;
/** The longest the window stays hidden for the notes' chosen font. */
const FONT_WAIT_MS = 300;

/** Once the chosen font can draw `text`, so it does not swap in front of the person. */
async function noteFontReady(text: string): Promise<void> {
  const loading = loadNoteFont(document, text);
  if (loading === null) return;
  await Promise.race([loading, new Promise((resolve) => window.setTimeout(resolve, FONT_WAIT_MS))]);
}

/**
 * The version of the note's file as this window last read or wrote it, and whether a save was
 * refused because the file was changed outside since. Reading a version ends that refusal.
 */
function createFileState() {
  let version: string | undefined;
  /** The text of that version: what an append outside is told apart by (ADR 0068). */
  let stored = "";
  let conflicted = false;
  /** Set by the window: takes an append outside into the editor and answers the text of both. */
  let appended = (): Promise<string | null> => Promise.resolve(null);
  return {
    takeAppended: () => appended(),
    onAppended: (handler: () => Promise<string | null>) => {
      appended = handler;
    },
    version: () => version,
    conflicted: () => conflicted,
    text: () => stored,
    read: (next: string, text: string) => {
      version = next;
      stored = text;
      conflicted = false;
    },
    refused: () => {
      conflicted = true;
    },
  };
}

export function NoteWindow({ label, theme, colorNames, ownColors = [], look, language }: Props) {
  const t = useT();
  const [note, setNote] = useState<OpenedNote | null>(null);
  const [writable, setWritable] = useState(true);
  const [loadFailed, setLoadFailed] = useState(false);
  /** The note, or that it cannot be read, is drawn in its font. */
  const [textReady, setTextReady] = useState(false);
  /** The first request for the tabs is answered, so the strip is there if there is one. */
  const [tabsReady, setTabsReady] = useState(false);
  const [saveState, setSaveState] = useState<SaveState>("saved");
  /** The sentence for the last failed save (errors.ts), never the backend's own text. */
  const [saveError, setSaveError] = useState<MessageKey>("note.saveFailed");
  const [tooLarge, setTooLarge] = useState(false);
  const [focused, setFocused] = useState(false);
  /** The pointer is over the note: its tools show, as they do with the focus. */
  const [hovered, setHovered] = useState(false);
  /** The bar over a selection is open; the fixed one puts its buttons away meanwhile. */
  const [selecting, setSelecting] = useState(false);
  /** The window is the active one; a see-through note stays solid while it is (ADR 0018). */
  const [windowFocused, setWindowFocused] = useState(() => document.hasFocus());
  const [menuOpen, setMenuOpen] = useState(false);
  /** The picker of an own color is open. */
  const [picking, setPicking] = useState(false);
  /** "Send to Hangar": its dialog is open. */
  const [hangarOpen, setHangarOpen] = useState(false);
  const hangar = useHangarInstalled();
  const hangarNotes = useHangarWaiting();
  /** The chat at the foot of the note (ADR 0050). */
  const [chatOpen, setChatOpen] = useState(false);
  // Opening the menu asks again, so the item follows an installation of Hangar.
  const refreshHangar = hangar.refresh;
  useEffect(() => {
    if (menuOpen) refreshHangar();
  }, [menuOpen, refreshHangar]);
  /** A tab to be closed did not answer: says so for as long as closing again counts. */
  const [unanswered, setUnanswered] = useState(false);
  useEffect(() => {
    if (!unanswered) return;
    const timer = window.setTimeout(() => {
      setUnanswered(false);
    }, UNANSWERED_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [unanswered]);
  /** Closes tabs through `ask` and shows, or takes back, that one did not answer. */
  const closingTabs = useCallback(async (ask: () => Promise<unknown>) => {
    setUnanswered(false);
    try {
      await ask();
    } catch (error) {
      if (error === NO_ANSWER_ERROR) setUnanswered(true);
      throw error;
    }
  }, []);
  /** Closing was refused because the text is not saved: offer to copy it. */
  const [stuck, setStuck] = useState(false);
  const [copyResult, setCopyResult] = useState<"copied" | "failed" | null>(null);
  /**
   * The file was changed outside: "changed" offers to reload or copy, "confirm" asks before the
   * reload drops the typed text.
   */
  const [conflict, setConflict] = useState<"changed" | "confirm" | null>(null);
  /** The note's file was deleted outside (in Hangar); its text is still here to be copied. */
  const [gone, setGone] = useState(false);
  /**
   * What the saver needs to know about the file, kept outside React's state (the saver reads it
   * while it writes): `version`, the version the note was read or last saved with, sent as
   * `expected`; `conflicted`, set once a save was refused as changed, so nothing more is sent
   * until the note is reloaded.
   */
  const [file] = useState(createFileState);
  const [progress, setProgress] = useState<ChecklistProgress>({ done: 0, total: 0 });
  /** The note had a ticked task when its menu opened: the menu offers "Untick all". */
  const [canUntick, setCanUntick] = useState(false);
  /** The tabs of this window; empty for an ordinary sticky note. */
  const [tabs, setTabs] = useState<readonly TabRow[]>([]);
  const tabsRef = useRef<readonly TabRow[]>([]);
  const synced = useNoteSynced(note?.folderKey ?? null, note?.id ?? null);
  /** The note's images (ADR 0038); the backend knows their scope by the window. */
  const [images] = useState(() =>
    createImageCache().scope("", { read: readStickyImage, add: addStickyImage }),
  );
  /** The note's attached files (ADR 0065), as the images. */
  const [files] = useState(() =>
    fileScope({
      read: readStickyFile,
      open: openStickyFile,
      add: addStickyFile,
      pick: pickStickyFiles,
    }),
  );
  /** Whether text can be recognized in images here (ADR 0051). */
  const [textOffered] = useState(() =>
    imageTextStatus()
      .then((status) => status !== "unsupported")
      .catch(() => false),
  );
  /** Why a pasted image was not taken, or what became of its text. */
  const imageNotice = useImageNotice();
  const { show: showImageNotice, clear: clearImageNotice } = imageNotice;
  /** A file that was not opened (ADR 0065), with the ways on. */
  const [refusal, setRefusal] = useState<FileRefusal | null>(null);
  /** Large files being copied at the moment. */
  const [copying, setCopying] = useState(0);
  /** The cursor's numbers for the status line; only the status line renders when they change. */
  const [cursor] = useState(createCursorStore);
  const progressTimer = useRef<number | null>(null);
  const [leaveAnyway] = useState(() => createLeaveAnyway());
  const host = useRef<HTMLDivElement>(null);
  const editor = useRef<NoteEditor | null>(null);
  /** One choice for every sticky note; the editor reads it once at its start, then follows. */
  const [lineNumbers, setLineNumbers] = useLineNumbers(STICKY_LINE_NUMBERS);
  useEffect(() => {
    editor.current?.setLineNumbers(lineNumbers);
  }, [lineNumbers]);
  const menu = useRef<HTMLDivElement>(null);
  const menuButton = useRef<HTMLButtonElement>(null);
  const rollOutButton = useRef<HTMLButtonElement>(null);
  const closing = useRef(false);
  const noteRef = useRef<OpenedNote | null>(null);
  const textRef = useRef("");
  /** The save state as a ref, for the change outside, which arrives between renders. */
  const [saveNow] = useState<{ state: SaveState }>(() => ({ state: "saved" }));
  const [saver] = useState(() => {
    const made: Saver = createSaver({
      save: async (text) => {
        // Every save would be refused the same way; the text stays pending, the note says why.
        if (file.conflicted()) throw new Error("The note was changed outside; reload it first");
        let writing = text;
        for (let tries = 1; ; tries += 1) {
          try {
            file.read(await writeSticky(writing, file.version()), writing);
            return;
          } catch (error) {
            if (!isChanged(error) || tries >= APPEND_TRIES) throw error;
            // Only appended to outside (the inbox, ADR 0068): the text of both is written.
            const merged = await file.takeAppended();
            if (merged === null) throw error;
            made.replace(merged);
            writing = merged;
          }
        }
      },
      onState: (state, error) => {
        saveNow.state = state;
        setSaveState(state);
        if (state === "failed" && isChanged(error)) {
          file.refused();
          setConflict((open) => open ?? "changed");
        }
        if (state === "failed") setSaveError(errorMessage(error, "save")?.key ?? "note.saveFailed");
        if (state === "saved") {
          leaveAnyway.reset();
          setStuck(false);
          setCopyResult(null);
        }
      },
    });
    return made;
  });
  // The note was appended to outside: the editor takes both and the file's new text is the base.
  useEffect(() => {
    file.onAppended(async () => {
      let fresh: OpenedNote;
      try {
        fresh = await getSticky();
      } catch (error) {
        // Gone: the refusal stands. A failed reading is a failed save, tried again later.
        if (storageError(error) === "not-found") return null;
        throw error;
      }
      const merged = mergeAppend(file.text(), textRef.current, fresh.text);
      if (merged === null) return null;
      file.read(fresh.version, fresh.text);
      textRef.current = merged;
      editor.current?.update(merged);
      setProgress(checklistProgress(merged));
      return merged;
    });
  }, [file]);
  // The editor gets its callbacks once; they read the current values through this.
  const latest = useRef({ t, language });
  useEffect(() => {
    latest.current = { t, language };
  });

  const folder = (open: OpenedNote): NoteFolder => ({ path: open.path });

  /** The title follows the first line while the note has a provisional one. */
  const retitle = useCallback(async () => {
    const open = noteRef.current;
    if (!open) return;
    const title = nextAutoTitle(open, textRef.current, UNTITLED_BASES);
    if (title === null) return;
    try {
      await renameNote(folder(open), open.id, title, false);
      const renamed = { ...open, title };
      noteRef.current = renamed;
      setNote(renamed);
    } catch {
      // It keeps its title; the next blur tries again.
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    Promise.all([getSticky(), getStatus()])
      .then(([content, status]) => {
        const element = host.current;
        if (cancelled || !element) return;
        const canWrite = status.access.state === "writable";
        noteRef.current = content;
        textRef.current = content.text;
        file.read(content.version, content.text);
        setNote(content);
        setWritable(canWrite);
        setProgress(checklistProgress(content.text));
        editor.current = createNoteEditor(element, {
          text: content.text,
          label: latest.current.t("note.editorLabel"),
          placeholder: latest.current.t("note.placeholder"),
          taskLabel: latest.current.t("note.task"),
          readOnly: !canWrite,
          lineNumbers: readLineNumbers(STICKY_LINE_NUMBERS),
          onCursor: cursor.set,
          onChange: (text) => {
            textRef.current = text;
            clearImageNotice();
            setRefusal(null);
            if (progressTimer.current !== null) window.clearTimeout(progressTimer.current);
            progressTimer.current = window.setTimeout(() => {
              progressTimer.current = null;
              setProgress(checklistProgress(textRef.current));
            }, PROGRESS_DELAY_MS);
            const large = utf8Bytes(text) > MAX_NOTE_BYTES;
            setTooLarge(large);
            // The backend refuses it anyway; the last version that fits stays on disk.
            if (!large) saver.change(text);
          },
          onFocus: (has) => {
            if (!has) void saver.flush().then(retitle);
          },
          // Links to other notes (ADR 0016): this window knows no other note, so every link looks
          // alike; following one saves first and leaves the rest to the notes area, which opens
          // the note or offers to create it.
          links: {
            exists: () => null,
            follow: (title) => {
              void saver
                .flush()
                .then(() => followLink(title))
                .catch(() => null);
            },
            hint: (title) => latest.current.t("links.open", { title }),
            platform: PLATFORM,
          },
          codeCopy: {
            label: latest.current.t("code.copy"),
            copied: latest.current.t("code.copied"),
            copy: copyText,
          },
          hiddenChar: (code) => latest.current.t("code.hiddenChar", { code }),
          due: editorDue(latest.current.t),
          dateHint: dateHintWords(latest.current.t),
          calc: editorCalc(latest.current.t),
          formatBar: { ...formatBarWords(latest.current.t, PLATFORM), onShown: setSelecting },
          files: {
            scope: () => files,
            words: fileWords(latest.current.t, latest.current.language),
            onFailed: (error) => {
              const message = errorMessage(error, "action");
              if (message !== null) showImageNotice(message.key);
            },
            onDropped: () => {
              showImageNotice("files.dropped");
            },
            onCopying: () => {
              setCopying((count) => count + 1);
              return () => {
                setCopying((count) => count - 1);
              };
            },
            onRefused: setRefusal,
          },
          images: {
            text: {
              bind: () => ({
                words: {
                  copy: latest.current.t("imageText.copy"),
                  insert: latest.current.t("imageText.insert"),
                },
                offered: textOffered,
                read: readStickyImageText,
                copy: copyText,
                notify: showImageNotice,
              }),
            },
            scope: () => images,
            words: {
              image: latest.current.t("image.name"),
              unavailable: latest.current.t("image.unavailable"),
              size: latest.current.t("image.size"),
              sizeHint: latest.current.t("image.sizeHint"),
            },
            onFailed: (error) => {
              const message = errorMessage(error, "action");
              // Read only has its own line.
              if (message !== null) showImageNotice(message.key);
            },
            onDropped: () => {
              showImageNotice("image.dropped");
            },
            onShrunk: () => {
              showImageNotice("image.shrunk");
            },
          },
        });
        // An empty note is there to be written in.
        if (content.text === "" && canWrite) editor.current.focus();
        return noteFontReady(`${content.title}\n${content.text}`);
      })
      .catch(() => {
        if (!cancelled) setLoadFailed(true);
      })
      .finally(() => {
        if (!cancelled) setTextReady(true);
      });
    return () => {
      cancelled = true;
      if (progressTimer.current !== null) window.clearTimeout(progressTimer.current);
      editor.current?.destroy();
      editor.current = null;
    };
  }, [saver, retitle, file, cursor, images, files, textOffered, showImageNotice, clearImageNotice]);

  // The window is hidden until this says so. An effect, so what it waited for is on the page.
  useEffect(() => {
    if (textReady && tabsReady) void windowReady().catch(() => null);
  }, [textReady, tabsReady]);

  // Not disposed on unmount: StrictMode unmounts once in development, and the window's end is a
  // destroy anyway. What is still pending goes out right away.
  useEffect(
    () => () => {
      void saver.flush();
    },
    [saver],
  );

  /**
   * The window's cross: the note goes back into the list, with tabs all of them (ADR 0043).
   * `tab`: the cross on this window's own tab, which puts back this note alone.
   */
  const close = useCallback(
    async (tab?: number) => {
      if (closing.current) return;
      closing.current = true;
      const asked = Date.now();
      // What the backend closes: it removes an empty new note itself, and refuses while another
      // tab cannot save, which then comes to the front.
      const tabbed =
        tab !== undefined
          ? () => closingTabs(() => closeTab(tab))
          : tabsRef.current.length > 1
            ? () => closingTabs(closeTabs)
            : null;
      // An image on its way into the note: waited for, or it would be lost with the window, and a
      // new note would be dropped as empty.
      // A running dictation ends and is written first, or its words would go with the window. A
      // failed one and words only kept hold the window once; the note says why.
      const spoken = dictation.mayClose();
      if (!(typeof spoken === "boolean" ? spoken : await spoken)) {
        closing.current = false;
        return;
      }
      const images = editor.current?.pendingImages();
      if (images) await images;
      // A failed write (full disk, folder gone) or a text over the limit keeps the window: closing
      // it would throw away the text that only exists here. The note offers to copy it; closing
      // again within 10 s closes anyway (leaveAnyway.ts), so the note cannot trap the person.
      const saved = (await saver.flush()) && utf8Bytes(textRef.current) <= MAX_NOTE_BYTES;
      if (!saved) {
        if (!leaveAnyway.refused(asked)) {
          setStuck(true);
          closing.current = false;
          return;
        }
        // Another tab may still refuse, and this window then goes on saving what is typed.
        if (tabbed === null) saver.dispose();
        try {
          await (tabbed ?? closeNote)();
          saver.dispose();
        } catch {
          closing.current = false;
        }
        return;
      }
      leaveAnyway.reset();
      setStuck(false);
      const open = noteRef.current;
      // The backend asks the other tabs one after another, which can take seconds; a word typed
      // here meanwhile would go with the window.
      editor.current?.setReadOnly(true);
      try {
        if (
          tabbed === null &&
          open &&
          writable &&
          open.autoTitled &&
          textRef.current.trim() === ""
        ) {
          // A new note left empty is not kept (Hangar's quick note), unless another computer
          // wrote into it meanwhile: then only the window closes.
          if (!(await deleteEmptyNote(folder(open), open.id))) await closeNote();
          saver.dispose();
          return;
        }
        await retitle();
        await (tabbed ?? closeNote)();
      } catch {
        editor.current?.setReadOnly(!writable);
        closing.current = false;
      }
    },
    [saver, retitle, writable, leaveAnyway, closingTabs],
  );

  /** Saves and titles the note before the window shows another one; false when it cannot. */
  const settleText = useCallback(async () => {
    // Another tab only hides this one: kept words stay with it, a failed recognition is shown.
    const spoken = dictation.finishing();
    const how = spoken ? await spoken : "nothing";
    if (how === "failed" || how === "timeout") return false;
    const images = editor.current?.pendingImages();
    if (images) await images;
    const saved = (await saver.flush()) && utf8Bytes(textRef.current) <= MAX_NOTE_BYTES;
    if (saved) await retitle();
    return saved;
  }, [saver, retitle]);

  /** A switch is under way: the backend takes one at a time. */
  const switching = useRef(false);
  const switchTab = useCallback(
    (tab: number) => {
      if (switching.current) return;
      if (tabsRef.current.some((row) => row.tab === tab && row.own)) return;
      switching.current = true;
      void settleText()
        .then((saved) => (saved ? activateTab(tab) : null))
        .catch(() => null)
        .finally(() => {
          switching.current = false;
        });
    },
    [settleText],
  );

  /** Another tab being closed, whose button holds the focus, and the tab that takes it over. */
  const focusAfter = useRef<{ tab: number; next: number | undefined } | null>(null);
  useLayoutEffect(() => {
    const closed = focusAfter.current;
    if (closed === null || tabs.some((row) => row.tab === closed.tab)) return;
    focusAfter.current = null;
    const at = document.activeElement;
    if (at !== null && at !== document.body) return;
    const next = closed.next === undefined ? null : document.getElementById(tabId(closed.next));
    // The strip goes with the last but one tab; what is typed next then goes into the text.
    if (next) next.focus();
    else editor.current?.focus();
  }, [tabs]);

  const closeOneTab = useCallback(
    (tab: number, next?: number) => {
      if (tabsRef.current.some((row) => row.tab === tab && row.own)) {
        void close(tab);
        return;
      }
      const asked = { tab, next };
      focusAfter.current = asked;
      // Another tab's view saves when the backend asks it.
      void closingTabs(() => closeTab(tab)).catch(() => {
        if (focusAfter.current === asked) focusAfter.current = null;
      });
    },
    [close, closingTabs],
  );

  const toOwnWindow = () => {
    setMenuOpen(false);
    const own = tabsRef.current.find((row) => row.own);
    if (!own) return;
    void settleText()
      .then((saved) => (saved ? detachTab(own.tab) : null))
      .catch(() => null);
  };

  const copyUnsaved = async () => {
    setCopyResult((await copyText(textRef.current)) ? "copied" : "failed");
  };

  /** The note as its file is now; only after the person confirmed that the typed text goes. */
  const reloadChanged = async () => {
    try {
      const fresh = await getSticky();
      saver.discard();
      file.read(fresh.version, fresh.text);
      noteRef.current = fresh;
      textRef.current = fresh.text;
      setNote(fresh);
      editor.current?.update(fresh.text);
      setProgress(checklistProgress(fresh.text));
      setTooLarge(false);
      setSaveState("saved");
      setConflict(null);
      setStuck(false);
      setCopyResult(null);
      leaveAnyway.reset();
      editor.current?.focus();
    } catch {
      setConflict("changed");
      setCopyResult(null);
    }
  };

  /**
   * The file was changed outside: the note shows it as it is now, without a click, while nothing
   * typed here waits for its save. With unsaved text the next save is refused as `changed`, and
   * that notice asks before anything is replaced. A note deleted outside keeps its text here and
   * says so, with a way to copy it.
   */
  const followOutside = useCallback(async () => {
    const known = file.version();
    const shown = textRef.current;
    let fresh: OpenedNote;
    try {
      fresh = await getSticky();
    } catch (error) {
      if (storageError(error) === "not-found") setGone(true);
      return;
    }
    setGone(false);
    // Saved or typed while it was read: this reading may be older than what the window holds.
    if (file.version() !== known || textRef.current !== shown) return;
    if (fresh.version === file.version() || file.conflicted()) return;
    // A text over the limit never reached the saver, so its state says nothing about it.
    if (saveNow.state !== "saved" || utf8Bytes(textRef.current) > MAX_NOTE_BYTES) return;
    file.read(fresh.version, fresh.text);
    noteRef.current = fresh;
    textRef.current = fresh.text;
    setNote(fresh);
    // The same note: in place, so the cursor and the scroll position stay.
    editor.current?.update(fresh.text);
    setProgress(checklistProgress(fresh.text));
  }, [file, saveNow]);

  const remove = useCallback(async () => {
    setMenuOpen(false);
    // Words still being recognized go into the note first: the trash keeps them with it.
    const spoken = dictation.mayClose();
    if (!(typeof spoken === "boolean" ? spoken : await spoken)) {
      void noteFlushed(false).catch(() => null);
      return;
    }
    // Saved first, so "Undo" in the notes area brings back every word. A failed write, or a text
    // over the limit that was never sent, keeps the note, as on close: its text exists only here.
    // The notes area, if it asked, learns why.
    if (!(await saver.flush()) || utf8Bytes(textRef.current) > MAX_NOTE_BYTES) {
      void noteFlushed(false).catch(() => null);
      return;
    }
    const open = noteRef.current;
    if (!open) return;
    try {
      await deleteNote(folder(open), open.id);
      // The window is gone now; a late blur must not write to a note in the trash.
      saver.dispose();
    } catch {
      // Not deleted: the note stays, and so does saving what is typed next.
    }
  }, [saver]);

  // Requests from the backend (windows.rs): Alt+F4, a delete from the notes area, quitting, and a
  // color chosen in the notes area.
  useEffect(() => {
    const listeners = [
      onCloseRequested(label, () => {
        void close();
      }),
      onDeleteRequested(label, () => {
        void remove();
      }),
      onFlushRequested(label, () => {
        void (async () => {
          const spoken = dictation.settle();
          const said = typeof spoken === "boolean" ? spoken : await spoken;
          const images = editor.current?.pendingImages();
          if (images) await images;
          // A text over the limit was never sent: it is not saved, so whoever asks must wait.
          const saved = (await saver.flush()) && utf8Bytes(textRef.current) <= MAX_NOTE_BYTES;
          await noteFlushed(saved && said);
        })().catch(() => null);
      }),
      onChangedOutside(label, () => {
        void followOutside();
      }),
      onRuleCleared(label, () => {
        const open = noteRef.current;
        if (!open) return;
        const next = { ...open, projectOnly: false };
        delete next.onlyProgram;
        noteRef.current = next;
        setNote(next);
      }),
      onLookChanged(label, (look) => {
        const open = noteRef.current;
        if (!open) return;
        const next = { ...open, color: look.color };
        noteRef.current = next;
        setNote(next);
      }),
    ].map((listening) => listening.catch(() => null));
    return () => {
      for (const listening of listeners) void listening.then((stop) => stop?.());
    };
  }, [label, close, remove, saver, followOutside]);

  /**
   * "Print" (ADR 0037): the notes area prints this note, as this window is too small for the print
   * dialog. Saved first, as the notes area prints the note as it is saved; a failed save keeps the
   * dialog away, and the note's own line says why.
   */
  const print = useCallback(() => {
    setMenuOpen(false);
    void saver
      .flush()
      .then((saved) => (saved ? printSticky() : null))
      .catch(() => null);
  }, [saver]);

  const createNew = useCallback(() => {
    if (!writable) return;
    // With tabs the new note takes this window's place, so this one saves first (ADR 0043).
    void settleText()
      .then(() => newSticky(t("notes.untitled")))
      .catch(() => null);
  }, [t, writable, settleText]);

  // Shortcuts (shortcuts.ts) in the capture phase, before CodeMirror sees them: its default
  // keymap binds Mod-i to "select parent syntax".
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      // The dialog has the keys while it is open; its Escape closes only it.
      if (hangarOpen || picking) return;
      if (takeFindKey(event, host.current, editor.current)) {
        setMenuOpen(false);
        return;
      }
      if (inChat(event.target)) return;
      if (matchPrintShortcut(event, PLATFORM)) {
        // Never the WebView's print of this small window, also in development where the guard
        // lets the key through (browserGuard.ts).
        event.preventDefault();
        event.stopPropagation();
        print();
        return;
      }
      const step = matchTabShortcut(event);
      const shown = tabsRef.current;
      if (step !== null && shown.length > 1) {
        event.preventDefault();
        event.stopPropagation();
        const at = shown.findIndex((row) => row.own);
        const next = shown[(at + step + shown.length) % shown.length];
        if (next) switchTab(next.tab);
        return;
      }
      const action = matchNoteShortcut(event, PLATFORM);
      if (action === null) return;
      if (action === "leave") {
        // This Escape ends a composition (Japanese, Chinese), nothing else.
        if (endsComposition(event)) return;
        // A size being changed at an image is taken back first (ADR 0038).
        if (!menuOpen && editor.current?.cancelImageSize() === true) {
          event.preventDefault();
          event.stopPropagation();
          return;
        }
        // The bar over a selection closes first; the next Escape leaves the editor.
        if (!menuOpen && editor.current?.closeFormatBar() === true) {
          event.preventDefault();
          return;
        }
        // Then the search of the note; the cursor stays at its place.
        if (!menuOpen && editor.current?.closeFind() === true) {
          event.preventDefault();
          event.stopPropagation();
          return;
        }
        if (menuOpen) {
          setMenuOpen(false);
          menuButton.current?.focus();
        } else if (document.activeElement instanceof HTMLElement) {
          // Out of the editor or the formatting bar alike; the bar goes with the focus.
          document.activeElement.blur();
        }
        event.preventDefault();
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      if (action === "newNote") createNew();
      else editor.current?.format(action);
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
    };
  }, [menuOpen, createNew, hangarOpen, picking, print, switchTab]);

  useEffect(() => {
    if (!menuOpen) return;
    const onDown = (event: MouseEvent) => {
      const target = event.target;
      if (
        target instanceof Node &&
        !menu.current?.contains(target) &&
        !menuButton.current?.contains(target)
      ) {
        setMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", onDown);
    if (menu.current) focusFirstItem(menu.current);
    return () => {
      window.removeEventListener("mousedown", onDown);
    };
  }, [menuOpen]);

  const pickColor = (color: NoteColor) => {
    const open = noteRef.current;
    if (!open) return;
    void setNoteColor(folder(open), open.id, color)
      .then((saved) => {
        const next = { ...open, color: saved };
        noteRef.current = next;
        setNote(next);
      })
      .catch(() => null);
  };

  const toggleOnTop = () => {
    const open = noteRef.current;
    if (!open) return;
    void setNoteOnTop(!open.onTop)
      .then((onTop) => {
        const next = { ...open, onTop };
        noteRef.current = next;
        setNote(next);
      })
      .catch(() => null);
  };

  const toggleSeeThrough = () => {
    const open = noteRef.current;
    if (!open) return;
    void setNoteSeeThrough(open.seeThrough !== true)
      .then((seeThrough) => {
        const next = { ...open, seeThrough };
        noteRef.current = next;
        setNote(next);
      })
      .catch(() => null);
  };

  const toggleProjectOnly = () => {
    const open = noteRef.current;
    if (!open) return;
    void setNoteProjectOnly(open.projectOnly !== true)
      .then((projectOnly) => {
        const next = { ...open, projectOnly };
        // One rule at a time: following the project ends a pinned program (ADR 0052).
        if (projectOnly) delete next.onlyProgram;
        noteRef.current = next;
        setNote(next);
      })
      .catch(() => null);
  };

  const pickProgram = (file: string | null) => {
    const open = noteRef.current;
    if (!open) return;
    void setNoteProgram(file)
      .then((stored) => {
        const next = { ...open };
        if (stored === null) delete next.onlyProgram;
        else {
          next.onlyProgram = stored;
          next.projectOnly = false;
        }
        noteRef.current = next;
        setNote(next);
      })
      .catch(() => null);
  };

  // Whether the window is the active one, for a see-through note (ADR 0018).
  useEffect(() => {
    const onFocus = () => {
      setWindowFocused(true);
    };
    const onBlur = () => {
      setWindowFocused(false);
    };
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
    };
  }, []);

  const flushText = useCallback(() => saver.flush(), [saver]);
  const rolledFocus = useCallback(
    (rolled: boolean) => {
      if (rolled) rollOutButton.current?.focus();
      else if (writable) editor.current?.focus();
    },
    [writable],
  );
  // A rolled-up note hides its notices, so any of them rolls it out (rollUp.ts). Not being able
  // to read the note counts too; a read-only note does not, as nothing is lost by hiding its line.
  const {
    rolledUp,
    notice: rollNotice,
    roll,
    refresh: refreshRolled,
  } = useRollUp({
    ask: setNoteRolledUp,
    query: noteRolledUp,
    flush: flushText,
    onRolled: rolledFocus,
    trouble: hasTrouble({
      saveFailed: saveState === "failed",
      tooLarge,
      conflict: conflict !== null,
      // Also a tab that did not answer: its notice is one of those.
      stuck: stuck || unanswered,
      gone,
      loadFailed,
    }),
  });
  // Dictation writes into this note: the window shows no other (a tab is a window of its own).
  useDictationTarget(() =>
    editor.current === null || noteRef.current === null || !writable || rolledUp
      ? null
      : {
          insert: (text) => editor.current?.dictate(text) ?? false,
          anchor: () => host.current,
        },
  );

  /** The tabs, and what another tab's window handed to this one (ADR 0043). */
  const applyTabs = useCallback(async () => {
    const view = await noteTabs();
    // The backend still reads for this window's last request.
    if (!view) return false;
    const shownHere = (rows: readonly TabRow[]) => rows.some((row) => row.own && row.active);
    const had = tabsRef.current.length;
    const was = shownHere(tabsRef.current);
    tabsRef.current = view.tabs;
    setTabs(view.tabs);
    const open = noteRef.current;
    if (open && (open.onTop !== view.onTop || open.symbol !== view.symbol)) {
      noteRef.current = { ...open, onTop: view.onTop, symbol: view.symbol };
      setNote(noteRef.current);
    }
    // A desk set may have rolled an ordinary sticky note up or out (ADR 0048).
    refreshRolled();
    if (had < 2 && view.tabs.length < 2) return true;
    // Just switched to: the keys go to the text, not to the strip left behind. Anything else
    // that changes the tabs leaves the focus where it is.
    const at = document.activeElement;
    if (
      !was &&
      shownHere(view.tabs) &&
      (at === null || at === document.body || at.closest(".note-tabs") !== null)
    ) {
      editor.current?.focus();
    }
    return true;
  }, [refreshRolled]);

  // One request under way and at most one waiting, however often the backend says "changed".
  const fetching = useRef({ busy: false, again: false });
  const loadTabs = useCallback(async () => {
    const state = fetching.current;
    if (state.busy) {
      state.again = true;
      return;
    }
    state.busy = true;
    const askedAgain = () => state.again;
    let retries = TABS_RETRIES;
    do {
      state.again = false;
      const answered = await applyTabs().catch(() => true);
      if (!answered && retries > 0) {
        retries -= 1;
        await new Promise((resolve) => window.setTimeout(resolve, TABS_RETRY_MS));
        state.again = true;
      } else {
        // Answered, refused or given up: the window does not wait for the tabs any longer.
        setTabsReady(true);
      }
    } while (askedAgain());
    state.busy = false;
  }, [applyTabs]);

  const moveOneTab = (tab: number, to: number) => {
    const from = tabsRef.current.findIndex((row) => row.tab === tab);
    if (from < 0) return;
    // Shown at once; a refused move brings the backend's order back.
    tabsRef.current = movedTo(tabsRef.current, from, to);
    setTabs(tabsRef.current);
    moveTab(tab, to).catch(() => loadTabs());
  };

  // Apart from the note's own loading: a note that cannot be read keeps its strip.
  useEffect(() => {
    const load = () => {
      void loadTabs();
    };
    load();
    const listening = onTabsChanged(label, load).catch(() => null);
    return () => {
      void listening.then((stop) => stop?.());
    };
  }, [label, loadTabs]);

  // The window's first focus is the text's: the note may load after its tabs.
  const loaded = note !== null;
  useEffect(() => {
    const rows = tabsRef.current;
    if (loaded && rows.length > 1 && rows.some((row) => row.own && row.active)) {
      editor.current?.focus();
    }
  }, [loaded]);

  const faded = isFaded({
    seeThrough: note?.seeThrough === true,
    pointerInside: hovered,
    windowFocused,
    menuOpen,
  });
  const color = note?.color ?? "lemon";
  const style = { ...toneVariables(noteTone(color, theme)), ...fadeVariables() };
  const withKeys = (text: string, action: KeyedAction) =>
    t("common.withShortcut", { label: text, keys: shortcutLabel(action, PLATFORM, t) });
  const formatLabel = (format: (typeof FORMATS)[number]) => t(`format.${format}`);

  const toolsShown = focused || hovered;
  const dictating = useDictationView().mode !== "idle";
  const { calm, footRest, overlay, unsaved } = useStickyCalm({
    busy: menuOpen || picking || hangarOpen || dictating,
    saving: saveState === "pending" || saveState === "saving",
  });
  const chatOffered = hangar.installed && writable && note !== null;
  const savedText =
    saveState === "failed" || tooLarge
      ? t("notes.unsaved")
      : saveState === "saved"
        ? t("notes.saved")
        : t("notes.saving");
  const progressText = t("notes.progress", { done: progress.done, total: progress.total });

  /** "Untick all" (ADR 0024): one change in the editor, so Ctrl+Z brings every tick back. */
  const untickAll = () => {
    setMenuOpen(false);
    const open = editor.current;
    if (open === null) return;
    open.untickAll();
    setProgress(checklistProgress(textRef.current));
    open.focus();
  };
  const newButton = (
    <button
      key="new"
      type="button"
      className="icon-button"
      title={withKeys(t("note.new"), "newNote")}
      aria-label={t("note.new")}
      disabled={!writable}
      onClick={createNew}
    >
      <PlusIcon />
    </button>
  );

  // This window is in sight only while its own tab is the shown one, so it marks that one, also
  // with rows from before the last switch.
  const shownTabs = tabs.map((row) => ({ ...row, active: row.own }));

  // Every part has a key and the same parent in every look: React keeps the editor's element
  // (`body`) when the look changes, and with it the editor and its text.
  // Tabs rest the pinning (ADR 0043, ADR 0052).
  const pinned = note?.onlyProgram !== undefined && tabs.length < 2;

  return (
    <div
      className={[
        "note",
        hovered && "hovered",
        faded && "faded",
        rolledUp && "rolled",
        overlay && "overlay",
        calm && "calm",
        footRest && "foot-rest",
      ]
        .filter(Boolean)
        .join(" ")}
      data-look={look}
      style={style}
      onMouseEnter={() => {
        setHovered(true);
      }}
      onMouseLeave={() => {
        setHovered(false);
      }}
      // React's focus and blur bubble (focusin and focusout): the bar stays while the focus moves
      // between the editor, the bar and the header, and goes when it leaves the window.
      onFocus={() => {
        setFocused(true);
      }}
      onBlur={(event) => {
        const next = event.relatedTarget;
        if (!(next instanceof Node && event.currentTarget.contains(next))) setFocused(false);
      }}
    >
      <header
        key="head"
        className="note-head"
        data-tauri-drag-region
        title={t("note.drag")}
        onMouseDown={(event) => {
          if (isRollGesture(event)) void roll(!rolledUp);
        }}
      >
        {look === "hangar" || rolledUp ? (
          <>
            <span
              className={
                rollNotice !== null && rolledUp ? "note-head-title error" : "note-head-title"
              }
              role={rollNotice !== null && rolledUp ? "status" : undefined}
              data-tauri-drag-region
            >
              {rollNotice !== null && rolledUp ? (
                t(noticeKey(rollNotice))
              ) : (
                <>
                  <SymbolMark symbol={note?.symbol} />
                  {note?.title ?? ""}
                </>
              )}
            </span>
            {progress.total > 0 && (
              <span className="note-head-progress" title={progressText} data-tauri-drag-region>
                <span aria-hidden="true">
                  {progress.done}/{progress.total}
                </span>
                <span className="sr-only">{progressText}</span>
              </span>
            )}
            <span className="note-head-fill" data-tauri-drag-region />
            {!rolledUp && tabs.length < 2 && newButton}
          </>
        ) : (
          <>
            {tabs.length < 2 && newButton}
            <span className="note-head-fill" data-tauri-drag-region />
          </>
        )}
        <DriveSign language={language} compact />
        {unsaved && <UnsavedMark />}
        {rolledUp ? (
          // The menu would not fit a rolled-up window, so rolling out has a button of its own.
          <button
            ref={rollOutButton}
            type="button"
            className="icon-button"
            title={t("note.rollOut")}
            aria-label={t("note.rollOut")}
            onClick={() => {
              void roll(false);
            }}
          >
            <ChevronDownIcon />
          </button>
        ) : (
          <>
            {chatOffered && (
              <ChatButton
                open={chatOpen}
                onToggle={() => {
                  setChatOpen((open) => !open);
                }}
              />
            )}
            <button
              ref={menuButton}
              type="button"
              className="icon-button"
              title={t("note.menu")}
              aria-label={t("note.menu")}
              aria-haspopup="menu"
              aria-expanded={menuOpen}
              onClick={() => {
                // Read now, not while drawing: whether "Untick all" has anything to do (ADR 0024).
                setCanUntick(checklistProgress(textRef.current).done > 0);
                setMenuOpen((open) => !open);
              }}
            >
              <MoreIcon />
            </button>
          </>
        )}
        <button
          type="button"
          className="icon-button"
          title={t(tabs.length > 1 ? "note.closeAll" : "note.close")}
          aria-label={t(tabs.length > 1 ? "note.closeAll" : "note.close")}
          onClick={() => {
            void close();
          }}
        >
          <CloseIcon />
        </button>
      </header>

      {tabs.length > 1 && (
        <NoteTabs
          key="tabs"
          tabs={shownTabs}
          theme={theme}
          onSwitch={switchTab}
          onClose={closeOneTab}
          onMove={moveOneTab}
          newButton={newButton}
        />
      )}

      {menuOpen && (
        <div
          key="menu"
          ref={menu}
          className="note-menu"
          role="menu"
          aria-label={t("note.menu")}
          onKeyDown={(event) => {
            if (moveMenuFocus(event.currentTarget, event.key)) event.preventDefault();
          }}
        >
          <p className="menu-heading" aria-hidden="true">
            {t("note.color")}
          </p>
          <div className="menu-swatches" role="group" aria-label={t("note.color")}>
            {paletteColors(ownColors, [color]).map((option) => (
              <button
                key={option}
                type="button"
                role="menuitemradio"
                aria-checked={option === color}
                className={option === color ? "menu-swatch on" : "menu-swatch"}
                title={colorName(option, colorNames, t)}
                aria-label={colorName(option, colorNames, t)}
                onClick={() => {
                  pickColor(option);
                }}
              >
                <span className="swatch-dot" style={dotStyle(option)}>
                  {option === color && <CheckIcon size={12} />}
                </span>
              </button>
            ))}
            {ownColors.length < MAX_OWN_COLORS && (
              <button
                type="button"
                role="menuitem"
                className="menu-swatch"
                title={t("colorPicker.new")}
                aria-label={t("colorPicker.new")}
                aria-haspopup="dialog"
                onClick={() => {
                  setMenuOpen(false);
                  setPicking(true);
                }}
              >
                <span className="swatch-dot add">
                  <PlusIcon size={12} />
                </span>
              </button>
            )}
          </div>
          <div className="menu-separator" role="separator" />
          <button
            type="button"
            role="menuitemcheckbox"
            aria-checked={note?.onTop === true || pinned}
            className="menu-item"
            // A note pinned to a program stays in front while it shows (ADR 0052).
            disabled={pinned}
            title={pinned ? t("program.onTop") : undefined}
            onClick={toggleOnTop}
          >
            <span className="menu-check">
              {(note?.onTop === true || pinned) && <CheckIcon size={14} />}
            </span>
            {t("note.keepOnTop")}
          </button>
          <button
            type="button"
            role="menuitemcheckbox"
            aria-checked={note?.seeThrough === true}
            className="menu-item"
            onClick={toggleSeeThrough}
          >
            <span className="menu-check">
              {note?.seeThrough === true && <CheckIcon size={14} />}
            </span>
            {t("note.seeThrough")}
          </button>
          <button
            type="button"
            role="menuitem"
            className="menu-item"
            onClick={() => {
              setMenuOpen(false);
              void roll(true);
            }}
          >
            <span className="menu-check" />
            {t("note.rollUp")}
          </button>
          {note !== null && (
            <button
              type="button"
              role="menuitem"
              className="menu-item"
              data-menu-key="find"
              onClick={() => {
                setMenuOpen(false);
                editor.current?.find("find");
              }}
            >
              <span className="menu-check" />
              <span className="menu-label">{t("find.menu")}</span>
              <kbd className="menu-shortcut">{findShortcutLabel("find", PLATFORM, t)}</kbd>
            </button>
          )}
          {tabs.length > 1 && (
            <button type="button" role="menuitem" className="menu-item" onClick={toOwnWindow}>
              <span className="menu-check" />
              {t("note.toOwnWindow")}
            </button>
          )}
          {/*
            Only a project's note has a project to follow, and only Hangar names the active one
            (ADR 0028); once on, the option stays reachable to switch it off.
          */}
          {note !== null &&
            note.path !== null &&
            // It rests while the note is a tab (ADR 0028, ADR 0043).
            tabs.length < 2 &&
            (hangar.installed || note.projectOnly === true) && (
              <button
                type="button"
                role="menuitemcheckbox"
                aria-checked={note.projectOnly === true}
                className="menu-item"
                title={t("note.projectOnlyHint")}
                onClick={toggleProjectOnly}
              >
                <span className="menu-check">
                  {note.projectOnly === true && <CheckIcon size={14} />}
                </span>
                {t("note.projectOnly")}
              </button>
            )}
          {PLATFORM === "windows" && note !== null && tabs.length < 2 && (
            <ProgramMenu t={t} pinned={note.onlyProgram ?? null} onPick={pickProgram} />
          )}
          {writable && canUntick && (
            <button
              type="button"
              role="menuitem"
              className="menu-item"
              data-menu-key="untickAll"
              onClick={untickAll}
            >
              <span className="menu-check" />
              {t("tasks.untickAll")}
            </button>
          )}
          <button
            type="button"
            role="menuitem"
            className="menu-item"
            onClick={() => {
              setMenuOpen(false);
              void openHub().catch(() => null);
            }}
          >
            <span className="menu-check" />
            {t("note.allNotes")}
          </button>
          <button
            type="button"
            role="menuitem"
            className="menu-item"
            onClick={() => {
              setMenuOpen(false);
              // Saved first, so the page compares with what was typed (ADR 0019).
              void saver
                .flush()
                .then(() => showVersions())
                .catch(() => null);
            }}
          >
            <span className="menu-check" />
            {t("versions.open")}
          </button>
          <button type="button" role="menuitem" className="menu-item" onClick={print}>
            <span className="menu-check" />
            {t("notes.print")}
          </button>
          {hangar.installed && (
            <button
              type="button"
              role="menuitem"
              className="menu-item"
              data-menu-key="hangar"
              onClick={() => {
                setMenuOpen(false);
                // Saved first: Hangar gets the note as it is saved. A failed save keeps the
                // dialog away; the note's own line says why.
                void saver
                  .flush()
                  .then((saved) => {
                    if (saved) setHangarOpen(true);
                  })
                  .catch(() => null);
              }}
            >
              <span className="menu-check" />
              {t("hangar.send")}
            </button>
          )}
          {writable && (
            <>
              <div className="menu-separator" role="separator" />
              <button
                type="button"
                role="menuitem"
                className="menu-item danger"
                onClick={() => {
                  void remove();
                }}
              >
                <span className="menu-check" />
                {t("note.delete")}
              </button>
            </>
          )}
        </div>
      )}

      <div
        key="body"
        className="note-body"
        ref={host}
        // The text is the panel of the shown tab (ADR 0043).
        {...(tabs.length > 1 && {
          id: PANEL_ID,
          role: "tabpanel",
          "aria-labelledby": tabId(tabs.find((row) => row.own)?.tab),
        })}
      >
        {loadFailed && <p className="note-message">{t("note.loadFailed")}</p>}
        {!note && !loadFailed && <p className="note-message muted">{t("note.loading")}</p>}
      </div>

      {note !== null && (
        <NoteChat
          key="chat"
          host={{
            editor: () => editor.current,
            flush: () => saver.flush(),
            note: () => null,
          }}
          shared={false}
          offered={chatOffered}
          hidden={rolledUp}
          open={chatOpen}
          onOpenChange={setChatOpen}
        />
      )}

      {note !== null && isWaiting(hangarNotes.waiting, note.folderKey, note.id) && (
        <p key="hangarWaiting" className="note-message note-waiting" role="status">
          <SendIcon size={14} />
          {t("hangar.waiting")}
        </p>
      )}

      {picking && (
        <ColorPicker
          returnFocus={() => menuButton.current}
          onSave={async (picked) => {
            await addOwnColor(picked);
            pickColor(picked);
          }}
          onClose={() => {
            setPicking(false);
          }}
        />
      )}

      {hangarOpen && (
        <HangarSendDialog
          key="hangar"
          t={t}
          send={sendStickyToHangar}
          onSent={() => {
            const open = noteRef.current;
            if (open) hangarNotes.add({ folderKey: open.folderKey, id: open.id });
            setHangarOpen(false);
          }}
          onClose={() => {
            setHangarOpen(false);
          }}
          returnFocus={() => menuButton.current}
        />
      )}

      {!writable && (
        <p key="readOnly" className="note-message note-error" role="status">
          {t("note.readOnly")}
        </p>
      )}

      {(tooLarge || saveState === "failed") && !stuck && conflict === null && (
        <p key="saveError" className="note-message note-error" role="status">
          {tooLarge ? t("note.tooLarge") : t(saveError)}
        </p>
      )}

      {imageNotice.key !== null && (
        <p
          key="imageNotice"
          className={
            imageNotice.key === "imageText.copied" ? "note-message" : "note-message note-error"
          }
          role="status"
        >
          {t(imageNotice.key)}
        </p>
      )}

      {copying > 0 && (
        <p key="copying" className="note-message" role="status">
          {t("files.copying")}
        </p>
      )}

      {refusal !== null && !rolledUp && (
        <div key="refusal" className="note-message note-stuck note-ask" role="alert">
          <p>{t(refusal.message)}</p>
          {refusal.actions.map((action) => (
            <button
              key={action.label}
              type="button"
              className="secondary-button"
              onClick={() => {
                setRefusal(null);
                action.run();
              }}
            >
              {t(action.label)}
            </button>
          ))}
          <button
            type="button"
            className="secondary-button"
            onClick={() => {
              setRefusal(null);
            }}
          >
            {t("notes.dismiss")}
          </button>
        </div>
      )}

      {rollNotice !== null && !rolledUp && (
        <p key="rollNotice" className="note-message note-error" role="status">
          {t(noticeKey(rollNotice))}
        </p>
      )}

      {gone && !stuck && (
        <div key="gone" className="note-message note-stuck" role="status">
          <p>{t("note.deletedOutside")}</p>
          <button
            type="button"
            className="secondary-button"
            onClick={() => {
              void copyUnsaved();
            }}
          >
            {t("notes.copyMarkdown")}
          </button>
          {copyResult !== null && (
            <p role="status">
              {copyResult === "copied" ? t("notes.copied") : t("notes.copyFailed")}
            </p>
          )}
        </div>
      )}

      {conflict !== null && !stuck && !gone && (
        <div key="changed" className="note-message note-error note-stuck" role="alert">
          <p>{conflict === "confirm" ? t("notes.reloadDiscards") : t("error.changed")}</p>
          {conflict === "confirm" ? (
            <>
              <button
                type="button"
                className="secondary-button"
                onClick={() => {
                  void reloadChanged();
                }}
              >
                {t("notes.reloadConfirm")}
              </button>
              <button
                type="button"
                className="secondary-button"
                onClick={() => {
                  setConflict("changed");
                }}
              >
                {t("notes.reloadCancel")}
              </button>
            </>
          ) : (
            <>
              <button
                type="button"
                className="secondary-button"
                onClick={() => {
                  setCopyResult(null);
                  setConflict("confirm");
                }}
              >
                {t("notes.reloadNote")}
              </button>
              <button
                type="button"
                className="secondary-button"
                onClick={() => {
                  void copyUnsaved();
                }}
              >
                {t("notes.copyMarkdown")}
              </button>
            </>
          )}
          {copyResult !== null && (
            <p role="status">
              {copyResult === "copied" ? t("notes.copied") : t("notes.copyFailed")}
            </p>
          )}
        </div>
      )}

      {unanswered && (
        <p key="unanswered" className="note-message note-error" role="alert">
          {t("note.tabUnanswered")}
        </p>
      )}

      {stuck && (
        <div key="stuck" className="note-message note-error note-stuck" role="alert">
          <p>{t("note.closeUnsaved")}</p>
          <button
            type="button"
            className="secondary-button"
            onClick={() => {
              void copyUnsaved();
            }}
          >
            {t("notes.copyMarkdown")}
          </button>
          {copyResult !== null && (
            <p role="status">
              {copyResult === "copied" ? t("notes.copied") : t("notes.copyFailed")}
            </p>
          )}
        </div>
      )}

      {writable && (
        // hangar keeps the bar's place while it is hidden, so the text does not jump when it shows;
        // paper's bar floats over the text, which keeps room for it at its end.
        <div key="format" className="format-slot">
          {/* One bar at a time: over a selection the same buttons stand at the text itself. */}
          {toolsShown && !(selecting && look === "paper") && (
            <div className="format-bar" role="toolbar" aria-label={t("format.bar")}>
              {!selecting &&
                FORMATS.map((format) => (
                  <button
                    key={format}
                    type="button"
                    className={`icon-button format-${format}`}
                    title={withKeys(formatLabel(format), format)}
                    aria-label={formatLabel(format)}
                    // Keeps the focus (and the selection) in the editor.
                    onMouseDown={(event) => {
                      event.preventDefault();
                    }}
                    onClick={() => {
                      editor.current?.format(format);
                    }}
                  >
                    {format === "bold" && <b>B</b>}
                    {format === "italic" && <i>I</i>}
                    {format === "strike" && <s>S</s>}
                    {format === "bullet" && <BulletIcon />}
                    {format === "task" && <TaskIcon />}
                  </button>
                ))}
              {look === "hangar" && (
                <span
                  className={
                    saveState === "failed" || tooLarge ? "format-saved unsaved" : "format-saved"
                  }
                >
                  {savedText}
                </span>
              )}
            </div>
          )}
        </div>
      )}

      {/* Under everything, so a notice or the formatting bar never pushes it out of place. */}
      <CursorFooter
        key="footer"
        store={cursor}
        language={language}
        synced={synced}
        dictation={writable}
        lineNumbers={{
          on: lineNumbers,
          onToggle: () => {
            setLineNumbers(!lineNumbers);
          },
        }}
      />
    </div>
  );
}

/** The color dot of a swatch as a custom property (styles.css draws the dot). */
function dotStyle(color: NoteColor): Record<string, string> {
  return { "--dot": swatchColor(color) };
}
