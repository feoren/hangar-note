// The page of one shared note (ADR 0021), in place of the notes as the earlier versions are: "Back",
// the project and "Shared" at the top, its save state and "…" (Rename, Move to this computer,
// Delete) beside it, the text below in the editor of the private notes, with their line numbers,
// saved the same way 500 ms after the last keystroke. The palette beside "…" gives the note one of
// the fixed colors or one of the person's own (kept in Hangar Note's data, never in the
// repository). The title shows as a heading by the private notes' rule (sharedNotes.ts `sharedTitleShown`): not where the first line already reads as it.
// A click on the heading, "Rename" or F2 renames it (Enter keeps it, Escape leaves it). When
// another program changes the note, it is read again while nothing typed here waits for its save.
// A team note still sealed with an old key says so in a quiet line above the text until it is
// saved, and "Move to this computer" asks first for it, as in Hangar (sharedNotes.ts
// `oldKeyQuestion`). "On the desktop" puts the note into a sticky note of its own
// (SharedNoteWindow.tsx), which is then its editor. "Send to Hangar" (while Hangar is installed)
// saves first, asks Hangar's question for a team note under an old key with the focus on "Cancel",
// then lists the agent sessions (ADR 0020). "Earlier versions" saves and shows the versions Hangar
// Note kept of the note, sealed (ADR 0023). What the page does goes through useSharedNotes.tsx,
// which writes every change against the version it read.

import { useEffect, useId, useRef, useState } from "react";

import { editorDue } from "./dueDates";
import { CursorFooter } from "./CursorFooter";
import { createCursorStore } from "./cursorStats";
import { createNoteEditor, type NoteEditor } from "./editor";
import { editorCalc } from "./editorCalc";
import { DictationButton } from "./DictationButton";
import { followRoom } from "./pageRoom";
import { useDictationTarget } from "./useDictation";
import { formatBarWords } from "./editorFormatBar";
import { foldWords } from "./editorFold";
import { useFindKeys, usePageFind } from "./findKeys";
import { FocusLeave } from "./FocusLeave";
import { HangarSendDialog } from "./HangarSendDialog";
import { sessionLabel } from "./hangarSend";
import { BackIcon, HistoryIcon, MoreIcon, PaletteIcon, SearchIcon } from "./icons";
import { PopupMenu, type MenuItem } from "./PopupMenu";
import type { SaveState } from "./saver";
import { UNTITLED_TITLES } from "./i18n";
import { AREA_LINE_NUMBERS, readLineNumbers, useLineNumbers } from "./lineNumbersChoice";
import { NoteOutline } from "./NoteOutline";
import { titleFromText } from "./notes";
import { checklistProgress } from "./noteText";
import { copyText } from "./clipboard";
import { createOutlineStore, editorSections } from "./outline";
import {
  oldKeyQuestion,
  sharedErrorKey,
  sharedTitleShown,
  type OldKeyAction,
  type SharedEditing,
  type SharedSession,
} from "./sharedNotes";
import {
  findShortcutLabel,
  matchHubShortcut,
  matchNoteShortcut,
  endsComposition,
} from "./shortcuts";
import { ChatButton, NoteChat } from "./NoteChat";
import { useHangarInstalled } from "./useHangar";
import { PLATFORM } from "./useNotesArea";
import type { NotesModel } from "./useNotesArea";

type Load = { state: "loading" } | { state: "failed"; message: string } | { state: "ready" };

export function SharedPage({ m }: { m: NotesModel }) {
  const { t, shared } = m;
  const id = shared.openedId;
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const [editing, setEditing] = useState<SharedEditing | null>(null);
  const [saveState, setSaveState] = useState<SaveState>("saved");
  const [renaming, setRenaming] = useState(false);
  /** The title the first line of the text reads as (`titleFromText`), for the heading's rule. */
  const [firstTitle, setFirstTitle] = useState<string | null>(null);
  /** The title field was finished (Enter, Escape); its blur afterwards changes nothing more. */
  const renameDone = useRef(false);
  const [menu, setMenu] = useState<HTMLElement | null>(null);
  /** A step that waits for the person's answer about the old key: moving here or sending. */
  const [ask, setAsk] = useState<OldKeyAction | null>(null);
  /** "Send to Hangar": its dialog is open; `confirmed` once the person answered the question. */
  const [sending, setSending] = useState<{ id: string; confirmed: boolean } | null>(null);
  const hangar = useHangarInstalled();
  /** The chat at the foot of the note (ADR 0050). */
  const [chatOpen, setChatOpen] = useState(false);
  const [cursor] = useState(createCursorStore);
  const [outline] = useState(createOutlineStore);
  const [lineNumbers, setLineNumbers] = useLineNumbers(AREA_LINE_NUMBERS);
  useEffect(() => {
    editor.current?.setLineNumbers(lineNumbers);
  }, [lineNumbers]);
  const askId = useId();
  const askCancel = useRef<HTMLButtonElement>(null);
  const host = useRef<HTMLDivElement>(null);
  const session = useRef<SharedSession | null>(null);
  const editor = useRef<NoteEditor | null>(null);
  const back = useRef<HTMLButtonElement>(null);
  const sharedRef = useRef(shared);
  useEffect(() => {
    sharedRef.current = shared;
  });

  // Dictation writes into the note of this page's session, while the page shows it.
  useDictationTarget(() => {
    const started = session.current;
    if (started === null || editor.current === null) return null;
    return {
      insert: (text) => session.current === started && (editor.current?.dictate(text) ?? false),
      anchor: () => host.current,
    };
  });

  useEffect(() => {
    if (id === null) return;
    let live = true;
    sharedRef.current
      .read(id)
      .then((note) => {
        const element = host.current;
        if (!live || element === null) return;
        const started = sharedRef.current.startSession(note, {
          onEditing: setEditing,
          onState: setSaveState,
        });
        session.current = started;
        setEditing(started.current());
        setFirstTitle(titleFromText(note.text));
        editor.current = createNoteEditor(element, {
          text: note.text,
          label: t("sharedNotes.editorLabel"),
          placeholder: t("note.placeholder"),
          taskLabel: t("note.task"),
          onChange: (text) => {
            started.change(text);
            setFirstTitle(titleFromText(text));
          },
          onFocus: () => undefined,
          // As the private notes have them in the notes area (useNotesArea.tsx).
          lineNumbers: readLineNumbers(AREA_LINE_NUMBERS),
          onCursor: cursor.set,
          codeCopy: { label: t("code.copy"), copied: t("code.copied"), copy: copyText },
          hiddenChar: (code) => t("code.hiddenChar", { code }),
          due: editorDue(t),
          calc: editorCalc(t),
          formatBar: formatBarWords(t, PLATFORM),
          sections: { words: foldWords(t), store: outline },
          onImageRefused: m.imagesOnlyPrivate,
        });
        setLoad({ state: "ready" });
        editor.current.focus();
      })
      .catch((error: unknown) => {
        if (live) setLoad({ state: "failed", message: t(sharedErrorKey(error)) });
      });
    return () => {
      live = false;
      const started = session.current;
      session.current = null;
      if (started !== null) sharedRef.current.endSession(started);
      editor.current?.destroy();
      editor.current = null;
    };
    // The page opens one note; the language of its labels does not reopen it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  // Another program changed the shared notes: the note as it is now, unless text typed here waits
  // for its save; that text is never thrown away (its save becomes a copy beside the other one).
  const seenChange = useRef(shared.changed);
  useEffect(() => {
    if (shared.changed === seenChange.current) return;
    seenChange.current = shared.changed;
    const started = session.current;
    if (started === null) return;
    void started.refresh(sharedRef.current.reread).then((fresh) => {
      if (fresh === null || session.current !== started) return;
      // In place: the cursor, the search bar and the focus stay.
      editor.current?.update(fresh.text);
      setFirstTitle(titleFromText(fresh.text));
    });
  }, [shared.changed]);

  useEffect(() => {
    if (load.state === "failed") back.current?.focus();
  }, [load.state]);

  // The question takes the focus on its safe answer, so Enter never moves or sends by accident.
  useEffect(() => {
    if (ask !== null) askCancel.current?.focus();
  }, [ask]);

  // Opening the menu asks again whether Hangar is installed, as a private note's menu does.
  const refreshHangar = hangar.refresh;
  const menuShown = menu !== null;
  useEffect(() => {
    if (menuShown) refreshHangar();
  }, [menuShown, refreshHangar]);

  const closeAsk = () => {
    setAsk(null);
    editor.current?.focus();
  };

  const moveOut = () => {
    const started = session.current;
    if (started === null) return;
    if (oldKeyQuestion(started.current().oldKey, "move") !== null) setAsk("move");
    else void shared.moveOut(started);
  };

  /** "Send to Hangar": saved first (a failed save sends nothing), then the question, the list. */
  const startSend = () => {
    const started = session.current;
    if (started === null) return;
    void started.flush().then((saved) => {
      if (!saved) return;
      const { id, oldKey } = started.current();
      if (oldKeyQuestion(oldKey, "send") !== null) setAsk("send");
      else setSending({ id, confirmed: false });
    });
  };

  /** The person answered the question with its second button. */
  const goAhead = () => {
    const step = ask;
    setAsk(null);
    const started = session.current;
    if (started === null || step === null) return;
    if (step === "move") void shared.moveOut(started);
    else setSending({ id: started.current().id, confirmed: true });
  };
  const question = ask === null ? null : oldKeyQuestion(true, ask);

  const startRename = () => {
    renameDone.current = false;
    setRenaming(true);
  };
  const ready = load.state === "ready";

  // F2 renames the open shared note, as it renames a private one (shortcuts.ts).
  useEffect(() => {
    if (!ready) return;
    const onKey = (event: KeyboardEvent) => {
      if (matchHubShortcut(event, PLATFORM) !== "rename" || event.defaultPrevented) return;
      event.preventDefault();
      renameDone.current = false;
      setRenaming(true);
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, [ready]);

  const title = editing?.title ?? "";
  const chatOffered = ready && hangar.installed && m.writable;
  const stateText =
    saveState === "failed"
      ? t("notes.unsaved")
      : saveState === "saved"
        ? t("notes.saved")
        : t("notes.saving");

  const commitRename = (typed: string) => {
    if (renameDone.current) return;
    renameDone.current = true;
    const current = session.current;
    setRenaming(false);
    if (current === null || typed.trim() === title) return;
    void shared.rename(current, typed);
  };

  useFindKeys(host, editor);
  usePageFind(m.setPageFind, editor, { shown: ready, writable: true, outline });

  const menuItems = (): MenuItem[] => [
    {
      type: "action",
      key: "rename",
      label: t("notes.rename"),
      shortcut: "F2",
      run: startRename,
    },
    // One change in the editor (ADR 0024): Ctrl+Z brings every tick back.
    ...(checklistProgress(session.current?.text() ?? "").done > 0
      ? [
          {
            type: "action" as const,
            key: "untickAll",
            label: t("tasks.untickAll"),
            run: () => {
              editor.current?.untickAll();
              editor.current?.focus();
            },
          },
        ]
      : []),
    {
      type: "action",
      key: "find",
      label: t("find.menu"),
      icon: <SearchIcon size={14} />,
      shortcut: findShortcutLabel("find", PLATFORM, t),
      run: () => {
        editor.current?.find("find");
      },
    },
    {
      type: "action",
      key: "versions",
      label: t("versions.open"),
      icon: <HistoryIcon size={14} />,
      run: () => {
        if (session.current !== null) shared.openVersions(session.current);
      },
    },
    {
      type: "action",
      key: "toDesktop",
      label: t("notes.toDesktop"),
      run: () => {
        if (session.current !== null) void shared.toDesktop(session.current);
      },
    },
    ...(hangar.installed
      ? [
          {
            type: "action" as const,
            key: "hangar",
            label: t("hangar.send"),
            run: startSend,
          },
        ]
      : []),
    {
      type: "action",
      key: "moveOut",
      label: t("sharedNotes.moveToLocal"),
      run: moveOut,
    },
    { type: "separator", key: "sep-delete" },
    {
      type: "action",
      key: "delete",
      label: t("notes.delete"),
      danger: true,
      run: () => {
        if (session.current !== null) void shared.remove(session.current);
      },
    },
  ];

  return (
    <div className="shared-page">
      <header className="pane-head shared-page-head">
        <button
          ref={back}
          type="button"
          className="icon-button"
          aria-label={t("notes.backToNotes")}
          title={t("notes.backToNotes")}
          onClick={m.backToNotes}
        >
          <BackIcon />
        </button>
        <h1 className="shared-page-place">{m.shownScopeLabel}</h1>
        <span className="shared-badge">{t("sharedNotes.group")}</span>
        <span className="shared-page-gap" aria-hidden="true" />
        {load.state === "ready" && (
          <>
            <span className="shared-save-state" role="status">
              {stateText}
            </span>
            <DictationButton className="icon-button" />
            {chatOffered && (
              <ChatButton
                open={chatOpen}
                onToggle={() => {
                  setChatOpen((open) => !open);
                }}
              />
            )}
            {editing !== null && (
              <button
                type="button"
                className="icon-button"
                aria-label={t("notes.color")}
                title={t("notes.color")}
                aria-haspopup="menu"
                onClick={(event) => {
                  m.openSharedColors(editing.id, shared.colorOf(editing.id), event.currentTarget);
                }}
              >
                <PaletteIcon />
              </button>
            )}
            <button
              type="button"
              className="icon-button"
              aria-label={t("notes.more")}
              title={t("notes.more")}
              aria-haspopup="menu"
              aria-expanded={menu !== null}
              onClick={(event) => {
                setMenu(menu === null ? event.currentTarget : null);
              }}
            >
              <MoreIcon />
            </button>
          </>
        )}
        <FocusLeave m={m} />
      </header>
      {question !== null && load.state === "ready" && (
        <div
          className="shared-ask"
          role="alertdialog"
          aria-label={ask === "send" ? t("hangar.send") : t("sharedNotes.moveToLocal")}
          aria-describedby={askId}
          onKeyDown={(event) => {
            if (event.key !== "Escape") return;
            event.preventDefault();
            event.stopPropagation();
            closeAsk();
          }}
        >
          <p id={askId}>{t(question.text)}</p>
          <div className="shared-ask-actions">
            <button ref={askCancel} type="button" className="secondary-button" onClick={closeAsk}>
              {t("sharedNotes.cancel")}
            </button>
            <button type="button" className="secondary-button" onClick={goAhead}>
              {t(question.confirm)}
            </button>
          </div>
        </div>
      )}
      {sending !== null && (
        <HangarSendDialog
          t={t}
          send={(to) => shared.send(sending.id, to, sending.confirmed)}
          onSent={(to) => {
            setSending(null);
            shared.sent(sessionLabel(to).name);
          }}
          onClose={() => {
            setSending(null);
          }}
          returnFocus={() => back.current}
        />
      )}
      {load.state === "failed" && (
        <div className="notes-empty single-wrap" role="alert">
          <p>{load.message}</p>
          <button type="button" className="secondary-button" onClick={m.backToNotes}>
            {t("notes.backToNotes")}
          </button>
        </div>
      )}
      <section
        className="note-pane shared-note"
        aria-label={title === "" ? t("sharedNotes.noteLabel") : title}
        hidden={load.state === "failed"}
      >
        <div className="note-body" ref={followRoom}>
          <div className="note-page">
            {load.state === "ready" &&
              (renaming ? (
                <input
                  className="note-rename"
                  aria-label={t("notes.newTitle")}
                  defaultValue={title}
                  maxLength={200}
                  autoFocus
                  onFocus={(event) => {
                    event.currentTarget.select();
                  }}
                  onKeyDown={(event) => {
                    if (endsComposition(event.nativeEvent)) return;
                    if (event.key === "Enter") {
                      event.preventDefault();
                      commitRename(event.currentTarget.value);
                      editor.current?.focus();
                    } else if (event.key === "Escape") {
                      event.preventDefault();
                      event.stopPropagation();
                      renameDone.current = true;
                      setRenaming(false);
                      editor.current?.focus();
                    }
                  }}
                  onBlur={(event) => {
                    commitRename(event.currentTarget.value);
                  }}
                />
              ) : (
                sharedTitleShown(title, firstTitle, UNTITLED_TITLES) && (
                  <h2 className="note-heading">
                    <button
                      type="button"
                      className="note-title"
                      title={`${title}\n${t("sharedNotes.renameHint")}`}
                      onClick={startRename}
                    >
                      <span>{title}</span>
                    </button>
                  </h2>
                )
              ))}
            {load.state === "ready" && editing?.oldKey === true && (
              <p className="shared-old-key-line">{t("sharedNotes.oldKey")}</p>
            )}
            {load.state === "loading" && <p className="muted">{t("note.loading")}</p>}
            <div
              className="note-editor"
              ref={host}
              // The note keys (bold, italic, lists) format this editor's text, as in a private
              // note; caught before the editor's own keys, as the notes area does.
              onKeyDownCapture={(event) => {
                const action = matchNoteShortcut(event.nativeEvent, PLATFORM);
                if (action === null || action === "leave" || action === "newNote") return;
                // No links to other notes here: Ctrl+K is left to the command search (ADR 0059).
                if (action === "link") return;
                event.preventDefault();
                event.stopPropagation();
                editor.current?.format(action);
              }}
            />
            {ready && <NoteOutline t={t} sections={editorSections(outline)} />}
          </div>
        </div>
        {id !== null && (
          <NoteChat
            key={id}
            host={{
              editor: () => editor.current,
              flush: () => session.current?.flush() ?? Promise.resolve(false),
              note: () => {
                const folderKey = m.shared.folderKey;
                return folderKey === null ? null : { folderKey, id };
              },
            }}
            shared
            offered={chatOffered}
            open={chatOpen}
            onOpenChange={setChatOpen}
          />
        )}
        {ready && (
          <CursorFooter
            store={cursor}
            language={m.language}
            lineNumbers={{
              on: lineNumbers,
              onToggle: () => {
                setLineNumbers(!lineNumbers);
              },
            }}
          />
        )}
      </section>
      {menu !== null && (
        <PopupMenu
          items={menuItems}
          label={t("notes.more")}
          anchor={menu}
          onClose={() => {
            setMenu(null);
          }}
        />
      )}
    </div>
  );
}
