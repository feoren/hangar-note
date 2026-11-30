// The shared project notes of the project the "Project" level shows (ADR 0021): the state of its
// "Shared" group, its notes, the dialogs that turn them on and unlock them, and the actions of the
// page a shared note opens on (SharedPage.tsx). The notes area (useNotesArea.tsx) owns this hook
// and lends it the ways to switch views and to speak (its notices). Every decision lives in
// sharedNotes.ts; this hook only calls the backend in the right order and keeps the answers.
//
// The state is asked again whenever the project changes and whenever the backend says another
// program changed the shared notes (`shared-changed`); a project without them yet also when the
// window gets the focus back, since a `git pull` can bring them unannounced.

import { useCallback, useEffect, useRef, useState, type ReactNode, type RefObject } from "react";

import { pluralKey, type Language, type Translate } from "./i18n";
import type { Notice } from "./NoticeSlot";
import { cleanTitle, type NoteRef } from "./notes";
import type { SaveState } from "./saver";
import {
  sharedCreate,
  sharedDelete,
  onSharedChanged,
  sharedList,
  sharedMoveIn,
  sharedMoveOut,
  sharedRead,
  sharedRename,
  sharedRestore,
  sharedSave,
  sharedStatus,
  sharedTrash,
} from "./sharedApi";
import { SharedCodeDialog, type CodeDialogMode } from "./SharedCodeDialog";
import {
  createSharedSession,
  isCopyLabel,
  isOpen,
  newSharedTitle,
  pendingOpenStep,
  sharedErrorKey,
  sharedHints,
  viewOfError,
  viewOfStatus,
  type SharedAction,
  type SharedEditing,
  type SharedNote,
  type PendingOpen,
  type SharedNoteRow,
  type SharedSession,
  type SharedStatus,
  type SharedTrashRow,
  type SharedView,
} from "./sharedNotes";

const HIDDEN: SharedView = { kind: "hidden" };
const LOADING: SharedView = { kind: "loading" };
/** The copy label if a dictionary ever had one the backend refuses (i18n.test.ts checks them). */
const FALLBACK_LABEL = "other version";

export interface SharedNotesOptions {
  /** The scope key of the project the "Project" level shows; `null` shows no group. */
  folderKey: string | null;
  /** The project's name, for the heading of the recovery code file. */
  projectName: string;
  t: Translate;
  language: Language;
  inform: (notice: Notice) => void;
  report: (notice: Notice) => void;
  /** Shows the page of the opened shared note (the view "shared"). */
  showPage: () => void;
  /** Back from that page to the notes. */
  leavePage: () => void;
  /** The private notes changed (a move): the list and the counts again. */
  privateChanged: () => void;
  /** Opens a private note of the project (after moving a shared one there). */
  openPrivate: (id: string) => void;
  /** Saves and closes the private note `ref` if the editor holds it; `false` if it could not. */
  releasePrivate: (ref: NoteRef) => Promise<boolean>;
  /** Where the notes area asks the open shared note to save everything (quitting). */
  flushRef: RefObject<() => Promise<boolean>>;
}

/** What the page of an open shared note gets: the note to open and what it can do. */
export interface SharedPageHandlers {
  onEditing: (editing: SharedEditing) => void;
  onState: (state: SaveState) => void;
}

interface Loaded {
  key: string | null;
  view: SharedView;
  rows: SharedNoteRow[] | null;
}

export function useSharedNotes(options: SharedNotesOptions) {
  const { folderKey, t, language } = options;
  const optionsRef = useRef(options);
  useEffect(() => {
    optionsRef.current = options;
  });
  const [loaded, setLoaded] = useState<Loaded>({ key: null, view: HIDDEN, rows: null });
  const [dialog, setDialog] = useState<CodeDialogMode | null>(null);
  /** The shared note the page shows, by its id; `note` once it was created here. */
  const [opened, setOpened] = useState<{ id: string; note: SharedNote | null } | null>(null);
  const asked = useRef(0);

  // What the group shows: what the backend answered for this very project, else "loading".
  const view: SharedView =
    folderKey === null ? HIDDEN : loaded.key === folderKey ? loaded.view : LOADING;
  const rows = loaded.key === folderKey ? loaded.rows : null;

  const label = (): string => {
    const given = optionsRef.current.t("sharedNotes.otherVersion");
    return isCopyLabel(given) ? given.trim() : FALLBACK_LABEL;
  };
  const untitled = () => optionsRef.current.t("notes.untitled");

  /** The state and, while open, the notes of the project shown, from the backend. */
  const load = useCallback(async () => {
    const key = optionsRef.current.folderKey;
    const ask = ++asked.current;
    if (key === null) return;
    const given = optionsRef.current.t("sharedNotes.otherVersion");
    const copyLabel = isCopyLabel(given) ? given.trim() : FALLBACK_LABEL;
    let next: SharedView;
    try {
      next = viewOfStatus(
        await sharedStatus(key, copyLabel, optionsRef.current.t("notes.untitled")),
      );
    } catch (error) {
      next = viewOfError(error);
    }
    if (ask !== asked.current) return;
    if (!isOpen(next)) {
      setLoaded({ key, view: next, rows: null });
      return;
    }
    let list: SharedNoteRow[] | null = null;
    try {
      list = await sharedList(key);
    } catch (error) {
      next = viewOfError(error);
    }
    if (ask === asked.current) setLoaded({ key, view: next, rows: list });
  }, []);

  useEffect(() => {
    if (folderKey === null) return;
    void load();
  }, [folderKey, load]);

  // A project with a vault is watched by the backend, which says when another program changed
  // its shared notes; the open note's page reads its note again on the same count.
  const [changed, setChanged] = useState(0);
  useEffect(() => {
    const stop = onSharedChanged((key) => {
      if (key !== optionsRef.current.folderKey) return;
      setChanged((count) => count + 1);
      void load();
    }).catch(() => null);
    return () => {
      void stop.then((unlisten) => unlisten?.());
    };
  }, [load]);

  // Without a vault nothing is watched, and one can arrive with a pull: asked again when the
  // window gets the focus back, which the backend answers without running Git.
  const unwatched = view.kind === "off";
  useEffect(() => {
    if (!unwatched) return;
    const again = () => {
      void load();
    };
    window.addEventListener("focus", again);
    return () => {
      window.removeEventListener("focus", again);
    };
  }, [load, unwatched]);

  const fail = (error: unknown) => {
    optionsRef.current.report({ message: optionsRef.current.t(sharedErrorKey(error)) });
  };

  /** The one action of the group's line. */
  const act = (action: SharedAction) => {
    if (action === "retry") void load();
    else setDialog(action === "turnOn" ? "setup" : "unlock");
  };

  /** Turned on or unlocked: the notes at once, then the list from the backend. */
  const onOpened = (status: SharedStatus, turnedOn: boolean) => {
    setDialog(null);
    const key = optionsRef.current.folderKey;
    if (key === null) return;
    setLoaded({ key, view: viewOfStatus(status), rows: [] });
    if (turnedOn) {
      optionsRef.current.inform({ message: optionsRef.current.t("sharedNotes.turnedOn") });
    }
    void load();
  };

  const newNote = async () => {
    const key = optionsRef.current.folderKey;
    if (key === null || !isOpen(view)) return;
    try {
      const note = await sharedCreate(key, newSharedTitle(untitled(), rows ?? []));
      setOpened({ id: note.id, note });
      optionsRef.current.showPage();
      void load();
    } catch (error) {
      fail(error);
    }
  };

  const openNote = (id: string) => {
    setOpened({ id, note: null });
    optionsRef.current.showPage();
  };

  // A shared note Hangar asked for (`open --shared`): opened once its project shows with its
  // shared notes open, else the project shows with its line (sharedNotes.ts `pendingOpenStep`).
  // The waiting request lives in a ref: only the effect below reads and ends it; `requested`
  // counts the requests, so a new one is looked at even while the project and its view stay.
  const pending = useRef<PendingOpen | null>(null);
  const [requested, setRequested] = useState(0);
  const openNoteRef = useRef(openNote);
  useEffect(() => {
    openNoteRef.current = openNote;
  });
  useEffect(() => {
    if (pending.current === null) return;
    const step = pendingOpenStep(pending.current, folderKey, view);
    pending.current = step.kind === "wait" ? step.pending : null;
    if (step.kind === "open") openNoteRef.current(step.id);
  }, [requested, folderKey, view]);

  /** The note the page opens: the one just created, else read from the backend. */
  const read = async (id: string): Promise<SharedNote> => {
    const key = optionsRef.current.folderKey;
    if (opened?.id === id && opened.note !== null) return opened.note;
    if (key === null) throw new Error("No project");
    return sharedRead(key, id);
  };

  /** The note as it is on disk now, never the one created here (after a change elsewhere). */
  const reread = (id: string): Promise<SharedNote> => {
    const key = optionsRef.current.folderKey;
    return key === null ? Promise.reject(new Error("No project")) : sharedRead(key, id);
  };

  /**
   * The editing of an opened note: saved as private notes are, each write against the version it
   * read. Registered as what the notes area flushes when the app quits.
   */
  const startSession = (note: SharedNote, handlers: SharedPageHandlers): SharedSession => {
    const key = optionsRef.current.folderKey ?? "";
    const session = createSharedSession({
      start: { id: note.id, title: note.title, version: note.version },
      save: (id, text, version) => sharedSave(key, id, text, version, label()),
      rename: (id, title, version) => sharedRename(key, id, title, version),
      untitledBases: [untitled()],
      onEditing: handlers.onEditing,
      onCopied: (title) => {
        optionsRef.current.inform({
          message: optionsRef.current.t("sharedNotes.savedAsCopy", { title }),
        });
        void load();
      },
      onState: (state, error) => {
        handlers.onState(state);
        if (state === "failed") {
          optionsRef.current.report({
            message: optionsRef.current.t(sharedErrorKey(error)),
            source: "save",
          });
        }
      },
    });
    optionsRef.current.flushRef.current = session.flush;
    return session;
  };

  /** The page went: what was typed is saved, the list follows. */
  const endSession = (session: SharedSession) => {
    void session.flush().finally(() => {
      session.dispose();
      void load();
    });
    optionsRef.current.flushRef.current = () => Promise.resolve(true);
  };

  /** A title the person typed; `false` when it was refused (the field stays). */
  const rename = async (session: SharedSession, typed: string): Promise<boolean> => {
    const title = cleanTitle(typed);
    if (title === null) {
      optionsRef.current.report({ message: optionsRef.current.t("notes.invalidTitle") });
      return false;
    }
    try {
      await session.renameTo(title);
      void load();
      return true;
    } catch (error) {
      fail(error);
      return false;
    }
  };

  /** Brings a deleted shared note back; its id, or `undefined` when it failed. */
  const restore = async (id: string, title: string): Promise<string | undefined> => {
    const key = optionsRef.current.folderKey;
    if (key === null) return undefined;
    try {
      const back = await sharedRestore(key, id);
      optionsRef.current.inform({ message: optionsRef.current.t("notes.restored", { title }) });
      void load();
      return back;
    } catch (error) {
      fail(error);
      return undefined;
    }
  };

  /** The open note into the trash, after everything typed is saved; "Undo" brings it back. */
  const remove = async (session: SharedSession) => {
    const key = optionsRef.current.folderKey;
    if (key === null) return;
    try {
      if (!(await session.flush())) return;
      const { id, title, version } = session.current();
      await sharedDelete(key, id, version);
      optionsRef.current.leavePage();
      void load();
      const notice: Notice = {
        message: optionsRef.current.t("notes.deleted", { title }),
        action: {
          label: optionsRef.current.t("notes.undo"),
          run: () => {
            void restore(id, title).then((back) => {
              if (back !== undefined) openNote(back);
            });
          },
        },
      };
      optionsRef.current.inform(notice);
    } catch (error) {
      fail(error);
    }
  };

  /** The open note into the project's private notes, which then open it. */
  const moveOut = async (session: SharedSession) => {
    const key = optionsRef.current.folderKey;
    if (key === null) return;
    try {
      if (!(await session.flush())) return;
      const { id, title } = session.current();
      const moved = await sharedMoveOut(key, id);
      optionsRef.current.leavePage();
      optionsRef.current.privateChanged();
      void load();
      optionsRef.current.openPrivate(moved.id);
      optionsRef.current.inform({
        message: optionsRef.current.t(
          moved.sourceKept ? "sharedNotes.movedKept" : "sharedNotes.moved",
          { title },
        ),
      });
    } catch (error) {
      fail(error);
    }
  };

  /** A private note of the project into its shared notes. */
  const moveIn = async (ref: NoteRef, title: string) => {
    const key = optionsRef.current.folderKey;
    if (key === null || !isOpen(view)) return;
    try {
      if (!(await optionsRef.current.releasePrivate(ref))) return;
      const moved = await sharedMoveIn(key, ref.id);
      optionsRef.current.privateChanged();
      void load();
      optionsRef.current.inform({
        message: optionsRef.current.t(
          moved.sourceKept ? "sharedNotes.movedKept" : "sharedNotes.moved",
          { title },
        ),
      });
    } catch (error) {
      fail(error);
    }
  };

  /** The deleted shared notes of the project, for "Recently deleted"; `null` while closed. */
  const trash = isOpen(view)
    ? {
        list: (): Promise<SharedTrashRow[]> =>
          folderKey === null ? Promise.resolve([]) : sharedTrash(folderKey),
        restore,
      }
    : null;

  const hints = isOpen(view)
    ? sharedHints(view.status).map((hint) =>
        hint.kind === "text"
          ? t(hint.key, hint.params)
          : t(pluralKey(language, hint.base, hint.count), { count: hint.count }),
      )
    : [];

  const dialogNode: ReactNode =
    dialog !== null && folderKey !== null ? (
      <SharedCodeDialog
        mode={dialog}
        folderKey={folderKey}
        project={options.projectName}
        t={t}
        label={
          isCopyLabel(t("sharedNotes.otherVersion"))
            ? t("sharedNotes.otherVersion").trim()
            : FALLBACK_LABEL
        }
        untitled={t("notes.untitled")}
        onDone={(status) => {
          onOpened(status, dialog === "setup");
        }}
        onClose={() => {
          setDialog(null);
        }}
      />
    ) : null;

  return {
    folderKey,
    view,
    rows,
    hints,
    act,
    dialog: dialogNode,
    newNote: () => void newNote(),
    openNote,
    /** Opens the shared note `id` of the project `key` once the notes area shows it (a request). */
    openOnRequest: (key: string, id: string) => {
      pending.current = { folderKey: key, id, reached: false };
      setRequested((count) => count + 1);
    },
    openedId: opened?.id ?? null,
    /** Counts the changes another program made to the project's shared notes. */
    changed,
    read,
    reread,
    startSession,
    endSession,
    rename,
    remove,
    moveOut,
    moveIn,
    trash,
    /** Whether a private note of the project can move into its shared notes now. */
    canMoveIn: isOpen(view),
    reload: () => void load(),
  };
}

export type SharedModel = ReturnType<typeof useSharedNotes>;
