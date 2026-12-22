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

import { useCallback, useEffect, useRef, useState } from "react";

import {
  addStickyImage,
  closeNote,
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
  showVersions,
  printSticky,
  storageError,
  utf8Bytes,
  windowReady,
  readStickyImage,
  writeSticky,
  type NoteFolder,
  type OpenedNote,
} from "./api";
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
import { useNoteSynced } from "./driveSync";
import { DriveSign } from "./DriveSign";
import { readStickyLineNumbers, useStickyLineNumbers } from "./stickyLineNumbers";
import { createCursorStore } from "./cursorStats";
import { editorDue } from "./dueDates";
import { createNoteEditor, type NoteEditor } from "./editor";
import type { Format } from "./editorFormat";
import { formatBarWords } from "./editorFormatBar";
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
import type { Look } from "./looks";
import { HangarSendDialog } from "./HangarSendDialog";
import { isWaiting } from "./hangarSend";
import { focusFirstItem, moveMenuFocus } from "./menuKeys";
import { nextAutoTitle } from "./notes";
import { checklistProgress, type ChecklistProgress } from "./noteText";
import { hasTrouble, isRollGesture, noticeKey, useRollUp } from "./rollUp";
import { createSaver, type SaveState } from "./saver";
import { fadeVariables, isFaded } from "./stickyFade";
import {
  currentPlatform,
  matchNoteShortcut,
  matchPrintShortcut,
  shortcutLabel,
  type NoteAction,
} from "./shortcuts";
import { useHangarInstalled, useHangarWaiting } from "./useHangar";
import { createImageCache } from "./noteImages";
import { useImageNotice } from "./useImageNotice";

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

/**
 * The version of the note's file as this window last read or wrote it, and whether a save was
 * refused because the file was changed outside since. Reading a version ends that refusal.
 */
function createFileState() {
  let version: string | undefined;
  let conflicted = false;
  return {
    version: () => version,
    conflicted: () => conflicted,
    read: (next: string) => {
      version = next;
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
  // Opening the menu asks again, so the item follows an installation of Hangar.
  const refreshHangar = hangar.refresh;
  useEffect(() => {
    if (menuOpen) refreshHangar();
  }, [menuOpen, refreshHangar]);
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
  const synced = useNoteSynced(note?.folderKey ?? null, note?.id ?? null);
  /** The note's images (ADR 0038); the backend knows their scope by the window. */
  const [images] = useState(() =>
    createImageCache().scope("", { read: readStickyImage, add: addStickyImage }),
  );
  /** Why a pasted image was not taken. */
  const imageNotice = useImageNotice();
  const { show: showImageNotice, clear: clearImageNotice } = imageNotice;
  /** The cursor's numbers for the status line; only the status line renders when they change. */
  const [cursor] = useState(createCursorStore);
  const progressTimer = useRef<number | null>(null);
  const [leaveAnyway] = useState(() => createLeaveAnyway());
  const host = useRef<HTMLDivElement>(null);
  const editor = useRef<NoteEditor | null>(null);
  /** One choice for every sticky note; the editor reads it once at its start, then follows. */
  const [lineNumbers, setLineNumbers] = useStickyLineNumbers();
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
  const [saver] = useState(() =>
    createSaver({
      save: async (text) => {
        // Every save would be refused the same way; the text stays pending, the note says why.
        if (file.conflicted()) throw new Error("The note was changed outside; reload it first");
        file.read(await writeSticky(text, file.version()));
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
    }),
  );
  // The editor gets its callbacks once; they read the current values through this.
  const latest = useRef({ t });
  useEffect(() => {
    latest.current = { t };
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
        file.read(content.version);
        setNote(content);
        setWritable(canWrite);
        setProgress(checklistProgress(content.text));
        editor.current = createNoteEditor(element, {
          text: content.text,
          label: latest.current.t("note.editorLabel"),
          placeholder: latest.current.t("note.placeholder"),
          taskLabel: latest.current.t("note.task"),
          readOnly: !canWrite,
          lineNumbers: readStickyLineNumbers(),
          onCursor: cursor.set,
          onChange: (text) => {
            textRef.current = text;
            clearImageNotice();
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
          formatBar: { ...formatBarWords(latest.current.t, PLATFORM), onShown: setSelecting },
          images: {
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
      })
      .catch(() => {
        if (!cancelled) setLoadFailed(true);
      })
      .finally(() => {
        if (!cancelled) void windowReady().catch(() => null);
      });
    return () => {
      cancelled = true;
      if (progressTimer.current !== null) window.clearTimeout(progressTimer.current);
      editor.current?.destroy();
      editor.current = null;
    };
  }, [saver, retitle, file, cursor, images, showImageNotice, clearImageNotice]);

  // Not disposed on unmount: StrictMode unmounts once in development, and the window's end is a
  // destroy anyway. What is still pending goes out right away.
  useEffect(
    () => () => {
      void saver.flush();
    },
    [saver],
  );

  const close = useCallback(async () => {
    if (closing.current) return;
    closing.current = true;
    // An image on its way into the note: waited for, or it would be lost with the window, and a new
    // note would be dropped as empty.
    const images = editor.current?.pendingImages();
    if (images) await images;
    // A failed write (full disk, folder gone) or a text over the limit keeps the window: closing
    // it would throw away the text that only exists here. The note offers to copy it; closing
    // again within 10 s closes anyway (leaveAnyway.ts), so the note cannot trap the person.
    const saved = (await saver.flush()) && utf8Bytes(textRef.current) <= MAX_NOTE_BYTES;
    if (!saved) {
      if (!leaveAnyway.refused()) {
        setStuck(true);
        closing.current = false;
        return;
      }
      saver.dispose();
      try {
        await closeNote();
      } catch {
        closing.current = false;
      }
      return;
    }
    leaveAnyway.reset();
    setStuck(false);
    const open = noteRef.current;
    try {
      if (open && writable && open.autoTitled && textRef.current.trim() === "") {
        // A new note left empty is not kept (Hangar's quick note).
        await deleteNote(folder(open), open.id);
        saver.dispose();
        return;
      }
      await retitle();
      await closeNote();
    } catch {
      closing.current = false;
    }
  }, [saver, retitle, writable, leaveAnyway]);

  const copyUnsaved = async () => {
    setCopyResult((await copyText(textRef.current)) ? "copied" : "failed");
  };

  /** The note as its file is now; only after the person confirmed that the typed text goes. */
  const reloadChanged = async () => {
    try {
      const fresh = await getSticky();
      saver.discard();
      file.read(fresh.version);
      noteRef.current = fresh;
      textRef.current = fresh.text;
      setNote(fresh);
      editor.current?.load(fresh.text);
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
    let fresh: OpenedNote;
    try {
      fresh = await getSticky();
    } catch (error) {
      if (storageError(error) === "not-found") setGone(true);
      return;
    }
    setGone(false);
    if (fresh.version === file.version() || file.conflicted()) return;
    if (saveNow.state !== "saved") return;
    file.read(fresh.version);
    noteRef.current = fresh;
    textRef.current = fresh.text;
    setNote(fresh);
    editor.current?.load(fresh.text);
    setProgress(checklistProgress(fresh.text));
  }, [file, saveNow]);

  const remove = useCallback(async () => {
    setMenuOpen(false);
    // Saved first, so "Undo" in the notes area brings back every word. A failed write keeps the
    // note, as on close: its text exists only here. The notes area, if it asked, learns why.
    if (!(await saver.flush())) {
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
        void saver
          .flush()
          .then((saved) => noteFlushed(saved))
          .catch(() => null);
      }),
      onChangedOutside(label, () => {
        void followOutside();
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
    void newSticky(t("notes.untitled")).catch(() => null);
  }, [t, writable]);

  // Shortcuts (shortcuts.ts) in the capture phase, before CodeMirror sees them: its default
  // keymap binds Mod-i to "select parent syntax".
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      // The dialog has the keys while it is open; its Escape closes only it.
      if (hangarOpen || picking) return;
      if (matchPrintShortcut(event, PLATFORM)) {
        // Never the WebView's print of this small window, also in development where the guard
        // lets the key through (browserGuard.ts).
        event.preventDefault();
        event.stopPropagation();
        print();
        return;
      }
      const action = matchNoteShortcut(event, PLATFORM);
      if (action === null) return;
      if (action === "leave") {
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
  }, [menuOpen, createNew, hangarOpen, picking, print]);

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
  } = useRollUp({
    ask: setNoteRolledUp,
    query: noteRolledUp,
    flush: flushText,
    onRolled: rolledFocus,
    trouble: hasTrouble({
      saveFailed: saveState === "failed",
      tooLarge,
      conflict: conflict !== null,
      stuck,
      gone,
      loadFailed,
    }),
  });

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
  const formatLabel = (format: Format) => t(`format.${format}`);

  const toolsShown = focused || hovered;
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

  // Every part has a key and the same parent in every look: React keeps the editor's element
  // (`body`) when the look changes, and with it the editor and its text.
  return (
    <div
      className={["note", hovered && "hovered", faded && "faded", rolledUp && "rolled"]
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
              {rollNotice !== null && rolledUp ? t(noticeKey(rollNotice)) : (note?.title ?? "")}
            </span>
            {progress.total > 0 && (
              <span className="note-head-progress" title={progressText} data-tauri-drag-region>
                <span aria-hidden="true">
                  {progress.done}/{progress.total}
                </span>
                <span className="sr-only">{progressText}</span>
              </span>
            )}
            {!rolledUp && newButton}
          </>
        ) : (
          <>
            {newButton}
            <span className="note-head-fill" data-tauri-drag-region />
          </>
        )}
        <DriveSign language={language} compact />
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
        )}
        <button
          type="button"
          className="icon-button"
          title={t("note.close")}
          aria-label={t("note.close")}
          onClick={() => {
            void close();
          }}
        >
          <CloseIcon />
        </button>
      </header>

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
            aria-checked={note?.onTop === true}
            className="menu-item"
            onClick={toggleOnTop}
          >
            <span className="menu-check">{note?.onTop === true && <CheckIcon size={14} />}</span>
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
          {/*
            Only a project's note has a project to follow, and only Hangar names the active one
            (ADR 0028); once on, the option stays reachable to switch it off.
          */}
          {note !== null &&
            note.path !== null &&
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

      <div key="body" className="note-body" ref={host}>
        {loadFailed && <p className="note-message">{t("note.loadFailed")}</p>}
        {!note && !loadFailed && <p className="note-message muted">{t("note.loading")}</p>}
      </div>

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
        <p key="imageNotice" className="note-message note-error" role="status">
          {t(imageNotice.key)}
        </p>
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
