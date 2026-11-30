// The page of one shared note (ADR 0021), in place of the notes as the earlier versions are: "Back",
// the project and "Shared" at the top, its save state and "…" (Rename, Move to this computer,
// Delete) beside it, the text below in the editor of the private notes, with their line numbers,
// saved the same way 500 ms after the last keystroke. The palette beside "…" gives the note one of
// the eight colors, the person's own (kept in Hangar Note's data, never in the repository). The
// title shows as a heading by the private notes' rule (sharedNotes.ts `sharedTitleShown`): not where the first line already reads as it.
// A click on the heading, "Rename" or F2 renames it (Enter keeps it, Escape leaves it). When
// another program changes the note, it is read again while nothing typed here waits for its save.
// A team note still sealed with an old key says so in a quiet line above the text until it is
// saved, and "Move to this computer" asks first for it, as in Hangar (sharedNotes.ts
// `asksBeforeMoveOut`). What the page does goes through useSharedNotes.tsx, which writes every
// change against the version it read.

import { useEffect, useId, useRef, useState } from "react";

import { createNoteEditor, type NoteEditor } from "./editor";
import { BackIcon, MoreIcon, PaletteIcon } from "./icons";
import { PopupMenu, type MenuItem } from "./PopupMenu";
import type { SaveState } from "./saver";
import { UNTITLED_TITLES } from "./i18n";
import { titleFromText } from "./notes";
import {
  asksBeforeMoveOut,
  sharedErrorKey,
  sharedTitleShown,
  type SharedEditing,
  type SharedSession,
} from "./sharedNotes";
import { matchHubShortcut, matchNoteShortcut } from "./shortcuts";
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
  /** "Move to this computer" waits for the person's answer about the old key. */
  const [askMove, setAskMove] = useState(false);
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
          lineNumbers: true,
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
      editor.current?.load(fresh.text);
      setFirstTitle(titleFromText(fresh.text));
    });
  }, [shared.changed]);

  useEffect(() => {
    if (load.state === "failed") back.current?.focus();
  }, [load.state]);

  // The question takes the focus on its safe answer, so Enter never moves by accident.
  useEffect(() => {
    if (askMove) askCancel.current?.focus();
  }, [askMove]);

  const closeAsk = () => {
    setAskMove(false);
    editor.current?.focus();
  };

  const moveOut = () => {
    const started = session.current;
    if (started === null) return;
    if (asksBeforeMoveOut(started.current())) setAskMove(true);
    else void shared.moveOut(started);
  };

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

  const menuItems = (): MenuItem[] => [
    {
      type: "action",
      key: "rename",
      label: t("notes.rename"),
      shortcut: "F2",
      run: startRename,
    },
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
      </header>
      {askMove && load.state === "ready" && (
        <div
          className="shared-ask"
          role="alertdialog"
          aria-label={t("sharedNotes.moveToLocal")}
          aria-describedby={askId}
          onKeyDown={(event) => {
            if (event.key !== "Escape") return;
            event.preventDefault();
            event.stopPropagation();
            closeAsk();
          }}
        >
          <p id={askId}>{t("sharedNotes.oldKeyMove")}</p>
          <div className="shared-ask-actions">
            <button ref={askCancel} type="button" className="secondary-button" onClick={closeAsk}>
              {t("sharedNotes.cancel")}
            </button>
            <button
              type="button"
              className="secondary-button"
              onClick={() => {
                setAskMove(false);
                if (session.current !== null) void shared.moveOut(session.current);
              }}
            >
              {t("sharedNotes.moveAnyway")}
            </button>
          </div>
        </div>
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
        <div className="note-body">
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
                event.preventDefault();
                event.stopPropagation();
                editor.current?.format(action);
              }}
            />
          </div>
        </div>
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
