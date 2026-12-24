// The shared project notes of the project the "Project" level shows (ADR 0021): the state of its
// "Shared" group, its notes, the dialogs that turn them on and unlock them, and the actions of the
// page a shared note opens on (SharedPage.tsx). The notes area (useNotesArea.tsx) owns this hook
// and lends it the ways to switch views and to speak (its notices). Every decision lives in
// sharedNotes.ts; this hook only calls the backend in the right order and keeps the answers.
//
// The state is asked again whenever the project changes and whenever the backend says another
// program changed the shared notes (`shared-changed`); a project without them yet also when the
// window gets the focus back, since a `git pull` can bring them unannounced. A team's notes, open
// or not, are asked again on the focus too and whenever Hangar's team state changed
// (`team-changed`), which also tries a save again that waits for Hangar (sharedNotes.ts
// `saveRetry`); this hook only plans those tries.
//
// A shared note can go onto the desktop as a sticky note of its own (SharedNoteWindow.tsx), which is
// then its editor: its row brings that one to the front instead of opening the page. Its saved text
// can go to an agent session in Hangar (ADR 0020), a team note under an old key only after Hangar's
// question (sharedNotes.ts `oldKeyQuestion`).
//
// "Earlier versions" of a shared note (ADR 0023) open on the private notes' page (VersionsPage.tsx)
// after the note's text is saved; "Back" returns to the note's page, and a version brought back
// opens there with the text it holds.
//
// Text is never dropped without the person's word (leaveAnyway.ts): the notes area flushes before
// it leaves the page and stays while that fails. A page that goes anyway keeps its session alive
// with its tries until a save works; only `letGo`, the person's second try to leave, ends it
// without the text.

import { useCallback, useEffect, useRef, useState, type ReactNode, type RefObject } from "react";

import type { HangarSendResult } from "./api";
import { pluralKey, type Language, type Translate } from "./i18n";
import type { Notice } from "./NoticeSlot";
import { cleanTitle, type NoteRef } from "./notes";
import type { NoteColor } from "./colors";
import type { SaveState } from "./saver";
import { versionStamp, type VersionRow } from "./versions";
import type { RestoreResult, VersionsSource } from "./VersionsPage";
import {
  sendSharedToHangar,
  sharedAccept,
  sharedCreate,
  sharedDelete,
  onSharedChanged,
  onTeamChanged,
  sharedList,
  sharedMoveIn,
  sharedMoveOut,
  sharedRead,
  sharedReadVersion,
  sharedRename,
  sharedRestore,
  sharedRestoreVersion,
  sharedSave,
  sharedSetColor,
  sharedStatus,
  sharedToDesktop,
  sharedTrash,
  sharedVersions,
} from "./sharedApi";
import { SharedCodeDialog, type CodeDialogMode } from "./SharedCodeDialog";
import {
  asksOnFocus,
  copyLabel,
  createSharedSession,
  editingOf,
  failedSave,
  followsTeam,
  isOpen,
  newSharedTitle,
  NO_SAVE_FAILURES,
  pendingOpenStep,
  sharedErrorKey,
  sharedHints,
  sharedVersionErrorKey,
  viewOfError,
  viewOfStatus,
  withSharedColor,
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
  /** Shows the earlier versions of a shared note (the view "sharedVersions"), saved first. */
  showVersions: () => void;
  /** Back from that page to the notes. */
  leavePage: () => void;
  /** The private notes changed (a move): the list and the counts again. */
  privateChanged: () => void;
  /** Opens a private note of the project (after moving a shared one there). */
  openPrivate: (id: string) => void;
  /** Saves and closes the private note `ref` if the editor holds it; `false` if it could not. */
  releasePrivate: (ref: NoteRef) => Promise<boolean>;
  /**
   * Where the notes area asks the shared notes to save everything (leaving the page, quitting):
   * the open note's and every one whose page went before it saved.
   */
  flushRef: RefObject<() => Promise<boolean>>;
  /** A save works again: the error a failed one left in the notices goes. */
  saveWorks: () => void;
}

/** What the page of a shared note's earlier versions gets (VersionsPage.tsx). */
export interface SharedVersionsPage {
  source: VersionsSource;
  onRestore: (row: VersionRow, expected: string) => Promise<RestoreResult>;
  onBack: () => void;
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
  /** The shared note the page shows, by its id; `note` once it was created or restored here. */
  const [opened, setOpened] = useState<{ id: string; note: SharedNote | null } | null>(null);
  /** The shared note whose earlier versions show, by its id. */
  const [versionsOf, setVersionsOf] = useState<string | null>(null);
  const asked = useRef(0);
  /** The session of the page shown, `null` without one. */
  const active = useRef<SharedSession | null>(null);
  /** The session the person chose to leave without its text (`letGo`); never saved again. */
  const dropped = useRef<SharedSession | null>(null);
  /** Sessions whose page went before their text was saved: tried on until a save works. */
  const lingering = useRef(new Set<SharedSession>());

  // What the group shows: what the backend answered for this very project, else "loading".
  const view: SharedView =
    folderKey === null ? HIDDEN : loaded.key === folderKey ? loaded.view : LOADING;
  const rows = loaded.key === folderKey ? loaded.rows : null;

  const label = (): string => copyLabel(optionsRef.current.t("sharedNotes.otherVersion"));
  const untitled = () => optionsRef.current.t("notes.untitled");

  /** The state and, while open, the notes of the project shown, from the backend. */
  const load = useCallback(async () => {
    const key = optionsRef.current.folderKey;
    const ask = ++asked.current;
    if (key === null) return;
    let next: SharedView;
    try {
      next = viewOfStatus(
        await sharedStatus(
          key,
          copyLabel(optionsRef.current.t("sharedNotes.otherVersion")),
          optionsRef.current.t("notes.untitled"),
        ),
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

  // Hangar's team state changed, or Hangar started or quit: a team's notes are asked for again, and
  // every save that waits for Hangar is tried at once.
  const teamWaiters = useRef(new Set<() => void>());
  const viewRef = useRef(view);
  const rowsRef = useRef(rows);
  useEffect(() => {
    viewRef.current = view;
    rowsRef.current = rows;
  });
  useEffect(() => {
    const stop = onTeamChanged(() => {
      if (followsTeam(viewRef.current)) void load();
      for (const again of [...teamWaiters.current]) again();
    }).catch(() => null);
    return () => {
      void stop.then((unlisten) => unlisten?.());
    };
  }, [load]);

  // Without a vault nothing is watched, and one can arrive with a pull: asked again when the
  // window gets the focus back, which the backend answers without running Git. A team's notes
  // too, since the person may have started Hangar or linked the folder there meanwhile, and a
  // project with a note on the desktop, whose saves never reach this list otherwise.
  const unwatched = asksOnFocus(view, rows);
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

  /** The project and vault the question before the yes was asked about; it covers no other. */
  const askedAbout = useRef<{ key: string; vault: string } | null>(null);

  /** The person's yes to the shared notes that are not the ones confirmed for this repository. */
  const accept = async () => {
    setDialog(null);
    const about = askedAbout.current;
    askedAbout.current = null;
    // Another project shows by now: the person no longer sees what the yes was about.
    if (about === null || about.key !== optionsRef.current.folderKey) return;
    try {
      await sharedAccept(about.key, about.vault, label(), untitled());
    } catch (error) {
      fail(error);
    }
    void load();
  };

  /** The one action of the group's line. */
  const act = (action: SharedAction) => {
    if (action === "retry") void load();
    else if (action === "accept") {
      if (view.kind !== "changed" || folderKey === null) return;
      askedAbout.current = { key: folderKey, vault: view.vault };
      setDialog("accept");
    } else setDialog(action === "turnOn" ? "setup" : "unlock");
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

  /** The note on the desktop, or its sticky note to the front. */
  const showOnDesktop = async (id: string) => {
    const key = optionsRef.current.folderKey;
    if (key === null) return;
    try {
      await sharedToDesktop(key, id);
      void load();
    } catch (error) {
      fail(error);
    }
  };

  /** Its page, unless it sits on the desktop: its sticky note is its editor then. */
  const openNote = (id: string) => {
    if (rowsRef.current?.some((row) => row.id === id && row.onDesktop) === true) {
      void showOnDesktop(id);
      return;
    }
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

  /**
   * "Earlier versions" of the open note: its page saves first as it goes (the notes area's
   * `leaveFor`), then the versions show.
   */
  const openVersions = (session: SharedSession) => {
    setVersionsOf(session.current().id);
    optionsRef.current.showVersions();
  };

  /**
   * Brings a version back against the version the page read: the backend keeps the text now as a
   * version first. Done, the note's page opens with the text brought back and says how to undo
   * it; a note changed meanwhile says so calmly and the versions load again.
   */
  const restoreVersion = async (
    id: string,
    row: VersionRow,
    expected: string,
  ): Promise<RestoreResult> => {
    const key = optionsRef.current.folderKey;
    if (key === null) return "failed";
    const { t: say, language: lang } = optionsRef.current;
    try {
      const note = await sharedRestoreVersion(key, id, row.id, expected);
      setOpened({ id, note });
      optionsRef.current.showPage();
      void load();
      optionsRef.current.inform({
        message: say("versions.restored", { time: versionStamp(row.at, lang) }),
      });
      return "done";
    } catch (error) {
      if (error === "changed") {
        optionsRef.current.inform({ message: say("versions.changed") });
        return "changed";
      }
      optionsRef.current.report({ message: say(sharedVersionErrorKey(error)) });
      return "failed";
    }
  };

  const versionsPage: SharedVersionsPage | null =
    versionsOf === null || folderKey === null
      ? null
      : {
          source: {
            key: `${folderKey}\n${versionsOf}`,
            list: () => sharedVersions(folderKey, versionsOf),
            read: (version) => sharedReadVersion(folderKey, versionsOf, version),
          },
          onRestore: (row, expected) => restoreVersion(versionsOf, row, expected),
          onBack: () => {
            openNote(versionsOf);
          },
        };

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
   * read. Registered as what the notes area flushes when the app quits. A save refused for now
   * (Hangar busy, the lock held, git slow) keeps its text and is tried again as `failedSave` plans it; only the first failure of a
   * row (or one with another sentence) speaks.
   */
  const startSession = (note: SharedNote, handlers: SharedPageHandlers): SharedSession => {
    const key = optionsRef.current.folderKey ?? "";
    // Set below; the state callback needs it to end a session that went on after its page.
    let wrapped: SharedSession | null = null;
    let failures = NO_SAVE_FAILURES;
    let timer: number | null = null;
    let waiter: (() => void) | null = null;
    let ended = false;
    const stopRetry = () => {
      if (timer !== null) window.clearTimeout(timer);
      timer = null;
      if (waiter !== null) teamWaiters.current.delete(waiter);
      waiter = null;
    };
    const tryAgain = () => {
      stopRetry();
      if (!ended) void session.flush();
    };
    const session = createSharedSession({
      start: editingOf(note),
      text: note.text,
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
        if (state === "saved") {
          if (failures.count > 0) optionsRef.current.saveWorks();
          failures = NO_SAVE_FAILURES;
          stopRetry();
          // Its page went before it saved: now that everything is on disk, it ends.
          if (wrapped !== null && lingering.current.has(wrapped)) {
            lingering.current.delete(wrapped);
            wrapped.dispose();
            void load();
          }
          return;
        }
        // A keystroke or a flush writes now anyway; a planned try would only come twice.
        if (state !== "failed") {
          stopRetry();
          return;
        }
        const step = failedSave(failures, error);
        failures = step.failures;
        if (step.report) {
          optionsRef.current.report({ message: optionsRef.current.t(step.key), source: "save" });
        }
        stopRetry();
        if (step.retry === null || ended) return;
        timer = window.setTimeout(tryAgain, step.retry.delayMs);
        if (step.retry.onTeamChange) {
          waiter = tryAgain;
          teamWaiters.current.add(waiter);
        }
      },
    });
    wrapped = {
      ...session,
      change: (text) => {
        // Typed again after the person let it go but stayed (another note held the window):
        // this text counts again.
        if (dropped.current === wrapped) dropped.current = null;
        session.change(text);
      },
      dispose: () => {
        ended = true;
        stopRetry();
        session.dispose();
      },
    };
    active.current = wrapped;
    optionsRef.current.flushRef.current = flushAll;
    return wrapped;
  };

  /**
   * Everything typed in shared notes on disk: the open note's and that of every page that went
   * before it saved. `true` only when all of it is; the one the person let go does not count.
   */
  const flushAll = async (): Promise<boolean> => {
    const sessions = [...lingering.current];
    if (active.current !== null && active.current !== dropped.current) {
      sessions.push(active.current);
    }
    const saved = await Promise.all(sessions.map((each) => each.flush()));
    return saved.every(Boolean);
  };

  /**
   * The page went: what was typed is saved, the list follows. A save that fails never ends the
   * session unless the person let it go (`letGo`): it stays with its tries until one works, and
   * the next flush (leaving, quitting) tries it too.
   */
  const endSession = (session: SharedSession) => {
    if (active.current === session) active.current = null;
    if (dropped.current === session) {
      dropped.current = null;
      session.dispose();
      void load();
      return;
    }
    void session.flush().then(
      (saved) => {
        if (saved) {
          session.dispose();
          void load();
        } else {
          lingering.current.add(session);
        }
      },
      () => {
        lingering.current.add(session);
      },
    );
  };

  /**
   * The person left the open note a second time while it could not be saved (leaveAnyway.ts): its
   * text goes with the page, and no flush tries it again.
   */
  const letGo = () => {
    dropped.current = active.current;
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

  /** The open note onto the desktop, after everything typed is saved; the page goes. */
  const toDesktop = async (session: SharedSession) => {
    if (!(await session.flush())) return;
    const { id } = session.current();
    optionsRef.current.leavePage();
    await showOnDesktop(id);
  };

  /**
   * Sends the saved text of the shared note `id` to the agent session `session`; a team note under
   * an old key goes only `confirmed` (the page asked first).
   */
  const send = (id: string, session: number, confirmed: boolean): Promise<HangarSendResult> => {
    const key = optionsRef.current.folderKey;
    return key === null
      ? Promise.resolve({ result: "refused" })
      : sendSharedToHangar(key, id, session, confirmed);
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
      // Encrypted there, but the plain text is still in the private trash and versions.
      optionsRef.current.inform({
        message: optionsRef.current.t(
          moved.sourceKept ? "sharedNotes.movedKept" : "sharedNotes.movedIn",
          { title },
        ),
      });
    } catch (error) {
      fail(error);
    }
  };

  /** A color for a shared note of the project, kept in Hangar Note's own data. */
  const setColor = async (id: string, color: NoteColor) => {
    const key = optionsRef.current.folderKey;
    if (key === null) return;
    try {
      const saved = await sharedSetColor(key, id, color);
      setLoaded((old) =>
        old.key === key && old.rows !== null
          ? { ...old, rows: withSharedColor(old.rows, id, saved) }
          : old,
      );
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
        label={copyLabel(t("sharedNotes.otherVersion"))}
        untitled={t("notes.untitled")}
        onDone={(status) => {
          onOpened(status, dialog === "setup");
        }}
        onAccept={() => void accept()}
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
    openVersions,
    /** The page of a shared note's earlier versions; `null` while none was asked for. */
    versionsPage,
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
    toDesktop,
    send,
    /** Hangar took a note: one sentence says where it waits. */
    sent: (name: string) => {
      optionsRef.current.inform({ message: optionsRef.current.t("hangar.sent", { name }) });
    },
    setColor: (id: string, color: NoteColor) => void setColor(id, color),
    /** The color of a listed shared note; the default for one not listed (yet). */
    colorOf: (id: string): NoteColor => rows?.find((row) => row.id === id)?.color ?? "lemon",
    trash,
    /** Whether a private note of the project can move into its shared notes now. */
    canMoveIn: isOpen(view),
    reload: () => void load(),
    /** The open note's text now, saved or not; empty without one ("Copy as Markdown"). */
    text: (): string => active.current?.text() ?? "",
    letGo,
  };
}

export type SharedModel = ReturnType<typeof useSharedNotes>;
