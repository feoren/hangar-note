// A shared project note on the desktop (ADR 0021 and 0022, "Sticky notes and sending"), in its own
// frameless window like a private sticky note (NoteWindow.tsx, ADR 0001 and 0018): a header in the
// note's color that moves the window, the text in the same editor, the formatting bar while you
// write or point at it. Its color, "Keep on top" and "See-through" are the person's own, kept in
// Hangar Note's meta.json under its vault, never in the repository.
//
// The text is written as on the shared note's page: 500 ms after the last keystroke, against the
// version it read, never over another app's (sharedNotes.ts `createSharedSession`). A save kept as
// a copy goes on in the copy, and one calm line says so. A save refused for now (Hangar busy, the
// lock held, git slow) keeps the text and is tried again (`failedSave`); nothing typed is ever dropped without the person's word,
// and closing while a save fails asks first (leaveAnyway.ts), as a private sticky note does.
//
// Whenever the vault does not open now (locked, a team's without Hangar, changed), the note shows
// one calm line instead of its text (sharedNotes.ts `stickyBody`); text that waits for its save
// stays under the line. It asks for its state again when the backend says it may have changed
// (`shared-sticky-changed`) and, while it shows a line or a team's note, when it gets the focus.
//
// "Send to Hangar" saves first, then asks Hangar's question for a team note under an old key (the
// focus on "Cancel"), then lists the agent sessions (HangarSendDialog.tsx). The window never names
// its note: every command takes it from the window's label in the backend.

import { useCallback, useEffect, useId, useRef, useState } from "react";

import {
  addOwnColor,
  noteFlushed,
  onCloseRequested,
  onFlushRequested,
  openHub,
  windowReady,
} from "./api";

import { copyText } from "./clipboard";
import { checklistProgress } from "./noteText";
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
import { ColorPicker } from "./ColorPicker";
import { editorDue } from "./dueDates";
import { createNoteEditor, type NoteEditor } from "./editor";
import { editorCalc } from "./editorCalc";
import type { Format } from "./editorFormat";
import { formatBarWords } from "./editorFormatBar";
import { takeFindKey } from "./findKeys";
import { HangarSendDialog } from "./HangarSendDialog";
import { isWaiting } from "./hangarSend";
import { pluralKey, UNTITLED_TITLES, useT, type Language, type MessageKey } from "./i18n";
import {
  BulletIcon,
  CheckIcon,
  ChevronDownIcon,
  CloseIcon,
  MoreIcon,
  SendIcon,
  TaskIcon,
  PlusIcon,
} from "./icons";
import { createLeaveAnyway } from "./leaveAnyway";
import type { Look } from "./looks";
import { focusFirstItem, moveMenuFocus } from "./menuKeys";
import { isRollGesture, noticeKey, useRollUp } from "./rollUp";
import type { SaveState } from "./saver";
import {
  onSharedStickyChanged,
  sendSharedStickyToHangar,
  sharedStickyClose,
  sharedStickyRead,
  sharedStickyRename,
  sharedStickyRoll,
  sharedStickyRolled,
  sharedStickySave,
  sharedStickySetLook,
  sharedStickyStatus,
} from "./sharedApi";
import {
  createSharedSession,
  failedSave,
  isCopyLabel,
  NO_SAVE_FAILURES,
  oldKeyQuestion,
  sharedHints,
  stickyAsksOnFocus,
  stickyBody,
  stickyLetsGo,
  viewOfError,
  viewOfStatus,
  type SharedEditing,
  type SharedSession,
  type SharedView,
  type StickyLook,
  type StickyLookChange,
  type StickyNote,
} from "./sharedNotes";
import { useStickyCalm } from "./stickyCalm";
import { UnsavedMark } from "./UnsavedMark";
import { fadeVariables, isFaded } from "./stickyFade";
import {
  currentPlatform,
  endsComposition,
  findShortcutLabel,
  matchNoteShortcut,
  shortcutLabel,
  type NoteAction,
} from "./shortcuts";
import { dictation, useDictationTarget, useDictationView } from "./useDictation";
import { ChatButton, NoteChat } from "./NoteChat";
import { inChat } from "./chatRules";
import { useHangarInstalled, useHangarWaiting } from "./useHangar";
import { useImageNotice } from "./useImageNotice";
import { DictationButton } from "./DictationButton";

interface Props {
  /** The window's label (`shared-note-<n>`); requests to this window carry it. */
  label: string;
  theme: Theme;
  colorNames: Partial<Record<NoteColor, string>>;
  ownColors?: readonly OwnColor[];
  look: Look;
  language: Language;
}

const PLATFORM = currentPlatform();
const FORMATS: readonly (Format & Exclude<NoteAction, "leave" | "newNote">)[] = [
  "bold",
  "italic",
  "strike",
  "bullet",
  "task",
];
/** The copy label if a dictionary ever had one the backend refuses (as useSharedNotes.tsx). */
const FALLBACK_LABEL = "other version";
const LOADING: SharedView = { kind: "loading" };
const DEFAULT_LOOK: StickyLook = { color: "lemon", onTop: false, seeThrough: false };

export function SharedNoteWindow({
  label,
  theme,
  colorNames,
  ownColors = [],
  look,
  language,
}: Props) {
  const t = useT();
  const [view, setView] = useState<SharedView>(LOADING);
  const [gone, setGone] = useState(false);
  const [editing, setEditing] = useState<SharedEditing | null>(null);
  const [folderKey, setFolderKey] = useState<string | null>(null);
  const [stickyLook, setStickyLook] = useState<StickyLook>(DEFAULT_LOOK);
  const [saveState, setSaveState] = useState<SaveState>("saved");
  const [saveError, setSaveError] = useState<MessageKey | null>(null);
  const [copied, setCopied] = useState<string | null>(null);
  /** An image was pasted: images work in private notes only (ADR 0038). */
  const imageNotice = useImageNotice();
  const { show: showImageNotice, clear: clearImageNotice } = imageNotice;
  const [stuck, setStuck] = useState(false);
  const [copyResult, setCopyResult] = useState<"copied" | "failed" | null>(null);
  const [focused, setFocused] = useState(false);
  const [hovered, setHovered] = useState(false);
  /** The bar over a selection is open; the fixed one puts its buttons away meanwhile. */
  const [selecting, setSelecting] = useState(false);
  const [windowFocused, setWindowFocused] = useState(() => document.hasFocus());
  const [menuOpen, setMenuOpen] = useState(false);
  /** The picker of an own color is open. */
  const [picking, setPicking] = useState(false);
  /** The note had a ticked task when its menu opened: the menu offers "Untick all". */
  const [canUntick, setCanUntick] = useState(false);
  /** Hangar's question about an old key waits for the person's answer. */
  const [asking, setAsking] = useState(false);
  /** "Send to Hangar": its dialog is open; `confirmed` once the person answered the question. */
  const [sending, setSending] = useState<{ confirmed: boolean } | null>(null);
  const hangar = useHangarInstalled();
  const hangarNotes = useHangarWaiting();
  /** The chat at the foot of the note (ADR 0050). */
  const [chatOpen, setChatOpen] = useState(false);
  const refreshHangar = hangar.refresh;
  useEffect(() => {
    if (menuOpen) refreshHangar();
  }, [menuOpen, refreshHangar]);

  const host = useRef<HTMLDivElement>(null);
  const editor = useRef<NoteEditor | null>(null);
  const session = useRef<SharedSession | null>(null);
  const menu = useRef<HTMLDivElement>(null);
  const menuButton = useRef<HTMLButtonElement>(null);
  const rollOutButton = useRef<HTMLButtonElement>(null);
  const askCancel = useRef<HTMLButtonElement>(null);
  const askId = useId();
  const closing = useRef(false);
  /** Typed text waits for its save (the session's last state was not "saved"). */
  const pendingRef = useRef(false);
  const viewRef = useRef(view);
  useEffect(() => {
    viewRef.current = view;
  });
  /** A planned retry of a refused save, and whether Hangar's word should try it at once. */
  const retry = useRef<{ timer: number | null; onChange: boolean }>({
    timer: null,
    onChange: false,
  });
  const [leaveAnyway] = useState(() => createLeaveAnyway());
  const latest = useRef({ t });
  useEffect(() => {
    latest.current = { t };
  });

  const copyLabel = () => {
    const given = latest.current.t("sharedNotes.otherVersion");
    return isCopyLabel(given) ? given.trim() : FALLBACK_LABEL;
  };

  const stopRetry = () => {
    if (retry.current.timer !== null) window.clearTimeout(retry.current.timer);
    retry.current = { timer: null, onChange: false };
  };

  /** The note once its vault opened: the session that saves it and the editor that shows it. */
  const openNote = useCallback(async () => {
    let read: StickyNote;
    try {
      read = await sharedStickyRead();
    } catch (error) {
      if (error === "not-found") setGone(true);
      else setView(viewOfError(error));
      return;
    }
    const element = host.current;
    if (element === null || session.current !== null) return;
    setGone(false);
    setFolderKey(read.folderKey);
    setStickyLook(read.look);
    let failures = NO_SAVE_FAILURES;
    const started = createSharedSession({
      start: {
        id: read.note.id,
        title: read.note.title,
        version: read.note.version,
        oldKey: read.note.oldKey,
      },
      text: read.note.text,
      save: (id, text, version) => sharedStickySave(id, text, version, copyLabel()),
      rename: (id, title, version) => sharedStickyRename(id, title, version),
      untitledBases: UNTITLED_TITLES,
      onEditing: setEditing,
      onCopied: (title) => {
        setCopied(title);
      },
      onState: (state, error) => {
        pendingRef.current = state !== "saved";
        setSaveState(state);
        if (state === "saved") {
          failures = NO_SAVE_FAILURES;
          setSaveError(null);
          setStuck(false);
          setCopyResult(null);
          leaveAnyway.reset();
          stopRetry();
          return;
        }
        if (state !== "failed") {
          stopRetry();
          return;
        }
        if (error === "not-found") setGone(true);
        const step = failedSave(failures, error);
        failures = step.failures;
        setSaveError(step.key);
        stopRetry();
        if (step.retry === null) return;
        retry.current = {
          timer: window.setTimeout(() => {
            stopRetry();
            void session.current?.flush();
          }, step.retry.delayMs),
          onChange: step.retry.onTeamChange,
        };
      },
    });
    session.current = started;
    setEditing(started.current());
    editor.current = createNoteEditor(element, {
      text: read.note.text,
      label: latest.current.t("sharedNotes.editorLabel"),
      placeholder: latest.current.t("note.placeholder"),
      taskLabel: latest.current.t("note.task"),
      onChange: (text) => {
        setCopied(null);
        clearImageNotice();
        started.change(text);
      },
      onFocus: (has) => {
        if (!has) void started.flush();
      },
      codeCopy: {
        label: latest.current.t("code.copy"),
        copied: latest.current.t("code.copied"),
        copy: copyText,
      },
      hiddenChar: (code) => latest.current.t("code.hiddenChar", { code }),
      due: editorDue(latest.current.t),
      calc: editorCalc(latest.current.t),
      formatBar: { ...formatBarWords(latest.current.t, PLATFORM), onShown: setSelecting },
      onImageRefused: () => {
        showImageNotice("image.privateOnly");
      },
    });
  }, [leaveAnyway, showImageNotice, clearImageNotice]);

  /** The state of the vault; open, the note (first time) or the note as it is now (later). */
  const check = useCallback(async () => {
    let next: SharedView;
    try {
      next = viewOfStatus(
        await sharedStickyStatus(copyLabel(), latest.current.t("notes.untitled")),
      );
    } catch (error) {
      next = viewOfError(error);
    }
    setView(next);
    if (next.kind !== "open") {
      // Nothing waits: the text leaves memory and the session ends until the vault opens again.
      if (session.current !== null && stickyLetsGo(next, pendingRef.current)) {
        stopRetry();
        session.current.dispose();
        session.current = null;
        editor.current?.destroy();
        editor.current = null;
        setEditing(null);
        setCopied(null);
      }
      return;
    }
    const started = session.current;
    if (started === null) {
      await openNote();
      return;
    }
    const fresh = await started.refresh((id) =>
      sharedStickyRead().then((read) => {
        if (read.note.id !== id) throw new Error("Another note");
        setStickyLook(read.look);
        return read.note;
      }),
    );
    // In place: the cursor, the search bar and the focus stay.
    if (fresh !== null && session.current === started) editor.current?.update(fresh.text);
  }, [openNote]);

  useEffect(() => {
    void check().finally(() => {
      void windowReady().catch(() => null);
    });
    return () => {
      stopRetry();
      editor.current?.destroy();
      editor.current = null;
    };
  }, [check]);

  // Its vault may have changed (another app, Hangar's team state, the notes area's status): its
  // state again, and a save that waits for Hangar is tried at once.
  useEffect(() => {
    const listening = onSharedStickyChanged(label, () => {
      void check();
      if (retry.current.onChange) {
        stopRetry();
        void session.current?.flush();
      }
    }).catch(() => null);
    return () => {
      void listening.then((stop) => stop?.());
    };
  }, [label, check]);

  const close = useCallback(async () => {
    if (closing.current) return;
    closing.current = true;
    const asked = Date.now();
    const spoken = dictation.mayClose();
    if (!(typeof spoken === "boolean" ? spoken : await spoken)) {
      closing.current = false;
      return;
    }
    const started = session.current;
    const saved = started === null ? true : await started.flush();
    if (!saved && !leaveAnyway.refused(asked)) {
      setStuck(true);
      closing.current = false;
      return;
    }
    // Only "close anyway" ends the session first: its text is given up. After a save the backend
    // destroys the window; should closing fail, the session stays alive, so what is typed next is
    // still saved.
    if (saved) leaveAnyway.reset();
    else {
      stopRetry();
      started?.dispose();
    }
    try {
      await sharedStickyClose();
    } catch {
      closing.current = false;
    }
  }, [leaveAnyway]);

  useEffect(() => {
    const listeners = [
      onCloseRequested(label, () => {
        void close();
      }),
      onFlushRequested(label, () => {
        void (async () => {
          const spoken = dictation.settle();
          const said = typeof spoken === "boolean" ? spoken : await spoken;
          const saved = (await session.current?.flush()) ?? true;
          await noteFlushed(saved && said);
        })().catch(() => null);
      }),
    ].map((listening) => listening.catch(() => null));
    return () => {
      for (const listening of listeners) void listening.then((stop) => stop?.());
    };
  }, [label, close]);

  // A line or a team's note: the state again when the window gets the focus back (Hangar may
  // have started, the person may have linked the folder there).
  useEffect(() => {
    const onFocus = () => {
      setWindowFocused(true);
      if (stickyAsksOnFocus(viewRef.current)) void check();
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
  }, [check]);

  // The note's keys (shortcuts.ts) before the editor sees them; no new note from here.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (sending !== null || asking || picking) return;
      if (takeFindKey(event, host.current, editor.current)) {
        setMenuOpen(false);
        return;
      }
      if (inChat(event.target)) return;
      const action = matchNoteShortcut(event, PLATFORM);
      if (action === null || action === "newNote") return;
      if (action === "leave") {
        // This Escape ends a composition (Japanese, Chinese), nothing else.
        if (endsComposition(event)) return;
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
          document.activeElement.blur();
        }
        event.preventDefault();
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      editor.current?.format(action);
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
    };
  }, [menuOpen, sending, asking, picking]);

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

  // The question takes the focus on its safe answer, so Enter never sends by accident.
  useEffect(() => {
    if (asking) askCancel.current?.focus();
  }, [asking]);

  const changeLook = (change: StickyLookChange) => {
    void sharedStickySetLook(change)
      .then(setStickyLook)
      .catch(() => null);
  };

  /** "Send to Hangar": saved first (a failed save sends nothing), then the question, then the list. */
  const startSend = () => {
    setMenuOpen(false);
    const started = session.current;
    if (started === null) return;
    void started.flush().then((saved) => {
      if (!saved) return;
      if (oldKeyQuestion(started.current().oldKey, "send") !== null) setAsking(true);
      else setSending({ confirmed: false });
    });
  };

  const copyUnsaved = async () => {
    setCopyResult((await copyText(session.current?.text() ?? "")) ? "copied" : "failed");
  };

  const pending = saveState !== "saved";
  const body = stickyBody(view, gone, pending);
  const textShown = body.kind !== "line" || body.withText;
  const open = view.kind === "open" && !gone && editing !== null;
  const hints = view.kind === "open" ? sharedHints(view.status) : [];
  const question = oldKeyQuestion(editing?.oldKey === true, "send");
  const flushText = useCallback(async () => {
    const started = session.current;
    return started === null ? true : started.flush();
  }, []);
  const rolledFocus = useCallback(
    (rolled: boolean) => {
      if (rolled) rollOutButton.current?.focus();
      else if (open) editor.current?.focus();
    },
    [open],
  );
  // A rolled-up note hides its lines and notices, so any of them rolls it out (rollUp.ts): every
  // state of the vault but open (and the first moment of loading), a failed save, a refused
  // close, Hangar's question.
  const {
    rolledUp,
    notice: rollNotice,
    roll,
  } = useRollUp({
    ask: sharedStickyRoll,
    query: sharedStickyRolled,
    flush: flushText,
    onRolled: rolledFocus,
    trouble:
      (view.kind !== "open" && view.kind !== "loading") ||
      body.kind === "line" ||
      saveState === "failed" ||
      stuck ||
      asking,
  });
  // Dictation writes into the note this session shows: a session that ended takes no text.
  const dictationView = useDictationView();
  const dictationOn = dictationView.prefs.enabled;
  const dictating = dictationView.mode !== "idle";
  useDictationTarget(() => {
    const started = session.current;
    if (editor.current === null || started === null || !open || rolledUp) return null;
    return {
      insert: (text) => session.current === started && (editor.current?.dictate(text) ?? false),
      anchor: () => host.current,
    };
  });
  const faded = isFaded({
    seeThrough: stickyLook.seeThrough,
    pointerInside: hovered,
    windowFocused,
    menuOpen,
  });
  const style = { ...toneVariables(noteTone(stickyLook.color, theme)), ...fadeVariables() };
  const formatLabel = (format: (typeof FORMATS)[number]) => t(`format.${format}`);
  const withKeys = (text: string, action: (typeof FORMATS)[number]) =>
    t("common.withShortcut", { label: text, keys: shortcutLabel(action, PLATFORM, t) });
  const toolsShown = (focused || hovered) && open;
  const { calm, footRest, overlay, unsaved } = useStickyCalm({
    busy: menuOpen || picking || asking || sending !== null || dictating,
    saving: saveState === "pending" || saveState === "saving",
  });
  const chatOffered = hangar.installed && textShown && editing !== null;
  const savedText =
    saveState === "failed"
      ? t("notes.unsaved")
      : saveState === "saved"
        ? t("notes.saved")
        : t("notes.saving");

  return (
    <div
      className={[
        "note",
        "shared-sticky",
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
          <span
            className={
              rollNotice !== null && rolledUp ? "note-head-title error" : "note-head-title"
            }
            role={rollNotice !== null && rolledUp ? "status" : undefined}
            data-tauri-drag-region
          >
            {rollNotice !== null && rolledUp ? t(noticeKey(rollNotice)) : (editing?.title ?? "")}
          </span>
        ) : (
          <span className="note-head-fill" data-tauri-drag-region />
        )}
        <span className="shared-badge" data-tauri-drag-region>
          {t("sharedNotes.group")}
        </span>
        {(look === "hangar" || rolledUp) && (
          <span className="note-head-fill" data-tauri-drag-region />
        )}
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
                  setChatOpen((shown) => !shown);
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
                setCanUntick(checklistProgress(session.current?.text() ?? "").done > 0);
                setMenuOpen((value) => !value);
              }}
            >
              <MoreIcon />
            </button>
          </>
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

      {picking && (
        <ColorPicker
          returnFocus={() => menuButton.current}
          onSave={async (picked) => {
            await addOwnColor(picked);
            changeLook({ kind: "color", color: picked });
          }}
          onClose={() => {
            setPicking(false);
          }}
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
            {paletteColors(ownColors, [stickyLook.color]).map((option) => (
              <button
                key={option}
                type="button"
                role="menuitemradio"
                aria-checked={option === stickyLook.color}
                className={option === stickyLook.color ? "menu-swatch on" : "menu-swatch"}
                title={colorName(option, colorNames, t)}
                aria-label={colorName(option, colorNames, t)}
                onClick={() => {
                  changeLook({ kind: "color", color: option });
                }}
              >
                <span className="swatch-dot" style={dotStyle(option)}>
                  {option === stickyLook.color && <CheckIcon size={12} />}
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
            aria-checked={stickyLook.onTop}
            className="menu-item"
            onClick={() => {
              changeLook({ kind: "onTop", on: !stickyLook.onTop });
            }}
          >
            <span className="menu-check">{stickyLook.onTop && <CheckIcon size={14} />}</span>
            {t("note.keepOnTop")}
          </button>
          <button
            type="button"
            role="menuitemcheckbox"
            aria-checked={stickyLook.seeThrough}
            className="menu-item"
            onClick={() => {
              changeLook({ kind: "seeThrough", on: !stickyLook.seeThrough });
            }}
          >
            <span className="menu-check">{stickyLook.seeThrough && <CheckIcon size={14} />}</span>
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
          {open && (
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
          {open && canUntick && (
            <button
              type="button"
              role="menuitem"
              className="menu-item"
              data-menu-key="untickAll"
              onClick={() => {
                // One change in the editor (ADR 0024): Ctrl+Z brings every tick back.
                setMenuOpen(false);
                editor.current?.untickAll();
                editor.current?.focus();
              }}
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
          {hangar.installed && open && (
            <button
              type="button"
              role="menuitem"
              className="menu-item"
              data-menu-key="hangar"
              onClick={startSend}
            >
              <span className="menu-check" />
              {t("hangar.send")}
            </button>
          )}
        </div>
      )}

      {body.kind === "line" && (
        <div key="line" className="note-message shared-sticky-line" role="status">
          <p>{t(body.line.text)}</p>
          {body.line.action === "retry" && (
            <button
              type="button"
              className="secondary-button"
              onClick={() => {
                void check();
              }}
            >
              {t("notes.retry")}
            </button>
          )}
          {body.line.action === "hub" && (
            <button
              type="button"
              className="secondary-button"
              onClick={() => {
                void openHub().catch(() => null);
              }}
            >
              {t("note.allNotes")}
            </button>
          )}
        </div>
      )}

      {open && editing.oldKey && (
        <p key="oldKey" className="note-message shared-old-key-line">
          {t("sharedNotes.oldKey")}
        </p>
      )}

      {open && hints.length > 0 && (
        <p key="hints" className="note-message muted">
          {hints
            .map((hint) =>
              hint.kind === "text"
                ? t(hint.key, hint.params)
                : t(pluralKey(language, hint.base, hint.count), { count: hint.count }),
            )
            .join(" ")}
        </p>
      )}

      <div key="body" className="note-body" ref={host} hidden={!textShown}>
        {body.kind === "loading" && <p className="note-message muted">{t("note.loading")}</p>}
      </div>

      {editing !== null && (
        <NoteChat
          key="chat"
          host={{
            editor: () => editor.current,
            flush: flushText,
            note: () => null,
          }}
          shared
          offered={chatOffered}
          hidden={rolledUp}
          open={chatOpen}
          onOpenChange={setChatOpen}
        />
      )}

      {copied !== null && (
        <p key="copied" className="note-message" role="status">
          {t("sharedNotes.savedAsCopy", { title: copied })}
        </p>
      )}

      {open && folderKey !== null && isWaiting(hangarNotes.waiting, folderKey, editing.id) && (
        <p key="hangarWaiting" className="note-message note-waiting" role="status">
          <SendIcon size={14} />
          {t("hangar.waiting")}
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

      {saveState === "failed" && saveError !== null && !stuck && (
        <p key="saveError" className="note-message note-error" role="status">
          {t(saveError)}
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

      {asking && question !== null && (
        <div
          key="ask"
          className="note-message note-error note-stuck note-ask"
          role="alertdialog"
          aria-label={t("hangar.send")}
          aria-describedby={askId}
          onKeyDown={(event) => {
            if (event.key !== "Escape") return;
            event.preventDefault();
            event.stopPropagation();
            setAsking(false);
            menuButton.current?.focus();
          }}
        >
          <p id={askId}>{t(question.text)}</p>
          <button
            ref={askCancel}
            type="button"
            className="secondary-button"
            onClick={() => {
              setAsking(false);
              menuButton.current?.focus();
            }}
          >
            {t("sharedNotes.cancel")}
          </button>
          <button
            type="button"
            className="secondary-button"
            onClick={() => {
              setAsking(false);
              setSending({ confirmed: true });
            }}
          >
            {t(question.confirm)}
          </button>
        </div>
      )}

      {sending !== null && (
        <HangarSendDialog
          key="hangar"
          t={t}
          send={(id) => sendSharedStickyToHangar(id, sending.confirmed)}
          onSent={() => {
            if (folderKey !== null && editing !== null) {
              hangarNotes.add({ folderKey, id: editing.id });
            }
            setSending(null);
          }}
          onClose={() => {
            setSending(null);
          }}
          returnFocus={() => menuButton.current}
        />
      )}

      {/* At the foot, as in a private sticky note: the format bar has no room for one more
          button when the window is at its narrowest. */}
      {open && dictationOn && (
        <div key="dictation" className="cursor-footer">
          <DictationButton />
        </div>
      )}

      {open && (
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
                <span className={saveState === "failed" ? "format-saved unsaved" : "format-saved"}>
                  {savedText}
                </span>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

/** The color dot of a swatch as a custom property (styles.css draws the dot). */
function dotStyle(color: NoteColor): Record<string, string> {
  return { "--dot": swatchColor(color) };
}
