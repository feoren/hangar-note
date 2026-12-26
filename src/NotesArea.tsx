// The notes area (ADR 0002, phase 1) in the look the settings name (ADR 0004). Its logic lives
// once in useNotesArea.tsx; this file lays out the one sidebar (Sidebar.tsx: the app menu, the
// levels "Private", "Project", "Team", the places and the colors) beside the view (notes, team,
// trash, settings, open tasks) in the layout of the look: hangar (HangarLayout, or HangarNarrowLayout where
// its two columns do not fit) or paper (PaperLayout). Each layout
// shows the look switch (LookSwitch.tsx) at the top right of the notes. Beside the
// sidebar there is no bar: the notes and the note, nothing else; notices float at the bottom. The
// sidebar can be folded away (a small button at the top left brings it back) and widened by
// dragging its edge; both are stored in settings.json. A narrow window folds it away always and
// opens it over the notes instead. Switching the look keeps the open note, its unsaved text and
// its pending save; only the editor's element changes, and the editor follows it. Paper is the one
// exception: its sheet opens only by choice, so the open note is saved and closed first
// (useNotesArea.tsx, `m.look`).

import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import { setListWidth, setSidebarOpen, setSidebarWidth } from "./api";
import type { AppSettings } from "./appSettings";
import { HangarLayout, LIST_ID } from "./HangarLayout";
import { HangarNarrowLayout } from "./HangarNarrowLayout";
import type { AppMenuGroup, AppMenuItem } from "./AppMenu";
import { appMenuGroups } from "./appMenuItems";
import { ColumnResize } from "./ColumnResize";
import { CommandPalette } from "./CommandPalette";
import {
  clampColumnWidth,
  LIST_COLUMN,
  SIDEBAR_COLUMN,
  SIDEBAR_WIDTH_DEFAULT,
} from "./columnWidth";
import { ArchivePage } from "./ArchivePage";
import { askBackend } from "./askApi";
import { createAskController, type AskController } from "./askController";
import { lookAtNote } from "./askNotes";
import { AskPage } from "./AskPage";
import { chatBackend } from "./chatApi";
import { DeskSetsDialog } from "./DeskSetsDialog";
import { IntroDialog } from "./Intro";
import { KeysDialog } from "./KeysDialog";
import { LEVEL_PANEL_ID, levelTabId } from "./LevelBar";
import { layoutFor, narrowRoom, navFolded, type Layout } from "./looks";
import { swallowRepeats } from "./heldKey";
import { lockedNoteShown } from "./lockedArea";
import { LockedPage } from "./LockedPage";
import { LookSwitch } from "./LookSwitch";
import { NotesSettings } from "./NotesSettings";
import { paletteCommands } from "./paletteCommands";
import { PaperLayout } from "./PaperLayout";
import { SharedPage } from "./SharedPage";
import {
  endsComposition,
  matchFocusShortcut,
  matchPaletteShortcut,
  matchSidebarShortcut,
  sidebarShortcutLabel,
} from "./shortcuts";
import { EdgeToggle, Sidebar } from "./Sidebar";
import { CalendarPage } from "./CalendarPage";
import { CleanupPage } from "./CleanupPage";
import { LaterPage } from "./LaterPage";
import { SnoozeDialog } from "./SnoozeDialog";
import { localDay } from "./templates";
import { TasksPage } from "./TasksPage";
import { TodayPage } from "./TodayPage";
import { TeamLevel } from "./TeamLevel";
import { Trash } from "./Trash";
import { useUpdate } from "./update";
import { UpdatePlaceContext } from "./updatePlace";
import { privateVersions, VersionsPage } from "./VersionsPage";
import { PLATFORM, useNotesArea, type NotesModel } from "./useNotesArea";

const SIDEBAR_ID = "notes-sidebar";
/** "Third-party licenses" (ADR 0026): its own chunk, loaded when the dialog first opens. */
const LicensesDialog = lazy(() =>
  import("./LicensesDialog").then((module) => ({ default: module.LicensesDialog })),
);

function useWindowWidth(): number {
  const [width, setWidth] = useState(() => window.innerWidth);
  useEffect(() => {
    const follow = () => {
      setWidth(window.innerWidth);
    };
    window.addEventListener("resize", follow);
    return () => {
      window.removeEventListener("resize", follow);
    };
  }, []);
  return width;
}

/**
 * Whether the sidebar is shown: what this window set wins over what the settings brought. Each
 * change is stored at once; a backend that does not know the setting yet (before a restart)
 * answers an error, the change then holds while the app runs, and nothing needs saying.
 */
function useSidebarOpen(app: AppSettings) {
  const [openSet, setOpenSet] = useState<boolean | null>(null);
  const open = openSet ?? app.settings?.sidebarOpen ?? true;
  return {
    open,
    setOpen: (next: boolean) => {
      setOpenSet(next);
      void setSidebarOpen(next).catch(() => null);
    },
  };
}

/**
 * A column's chosen width (`null`: none, the column's natural width): what this window set wins
 * over what the settings brought, and a drag in progress over both. The wish is kept as chosen;
 * the shown width is brought into the window's range where it is used, so a smaller window
 * narrows the column without forgetting the wish. Stored only when a drag ends, a key moves the
 * edge or it is reset; an older backend's error is ignored as for the open state.
 */
function useColumnWish<T extends number | null>(stored: T, save: (width: T) => Promise<unknown>) {
  const [chosen, setChosen] = useState<{ width: T } | null>(null);
  const [dragged, setDragged] = useState<number | null>(null);
  return {
    wish: dragged ?? (chosen === null ? stored : chosen.width),
    /** While dragging: shown at once, not stored. */
    show: setDragged,
    store: (next: T) => {
      setDragged(null);
      setChosen({ width: next });
      void save(next).catch(() => null);
    },
    cancel: () => {
      setDragged(null);
    },
  };
}

export function NotesArea({ app }: { app: AppSettings }) {
  const m = useNotesArea(app);
  // Held here, so that the answers stay while one of their notes is open.
  const [ask] = useState(() => createAskController(askBackend, chatBackend));
  // A note of an answer deleted or locked leaves the page too, wherever that happened.
  useEffect(() => {
    void ask.check(lookAtNote);
  }, [ask, m.view, m.outsideChanges]);
  const windowWidth = useWindowWidth();
  const folded = navFolded(windowWidth);
  const side = useSidebarOpen(app);
  const sideWish = useColumnWish(
    app.settings?.sidebarWidth ?? SIDEBAR_WIDTH_DEFAULT,
    setSidebarWidth,
  );
  const listWish = useColumnWish(app.settings?.listWidth ?? null, setListWidth);
  const sideShown = !folded && side.open;
  const sideWidth = clampColumnWidth(SIDEBAR_COLUMN, sideWish.wish, windowWidth);
  const layout = layoutFor(m.look, windowWidth, sideShown ? sideWidth : 0);
  const narrow = narrowRoom(windowWidth, sideShown ? sideWidth : 0);
  // Notes stand side by side only in hangar's look with its list beside them (ADR 0071). Elsewhere
  // the focused note shows as the only one, and the others wait as they are.
  const besides = layout === "hangar";
  const { setOffered, setAlone } = m.side;
  useLayoutEffect(() => {
    setOffered(besides);
    if (!besides) setAlone(true);
  }, [besides, setOffered, setAlone]);
  /** The room beside the sidebar, where hangar's list and note share the width. */
  const listRoom = windowWidth - (sideShown ? sideWidth : 0);
  const listWidth = clampColumnWidth(LIST_COLUMN, listWish.wish, listRoom);
  const [overlay, setOverlay] = useState(false);
  const shownOverlay = folded && overlay;
  const opener = useRef<HTMLElement | null>(null);

  const [keysShown, setKeysShown] = useState(false);
  const [setsShown, setSetsShown] = useState(false);
  const [licensesShown, setLicensesShown] = useState(false);
  const [paletteShown, setPaletteShown] = useState(false);
  const openPalette = () => {
    setPaletteShown(true);
  };
  /** Help's "First steps" (ADR 0064). */
  const [stepsShown, setStepsShown] = useState(false);
  const updates = useUpdate();
  /**
   * Help's "Check for updates" waits here until the settings show its section, which takes the
   * request back (UpdateSection.tsx). Set only once the settings show: an unsaved note that keeps
   * the window where it is leaves nothing behind for a later visit.
   */
  const [updatesAsked, setUpdatesAsked] = useState(false);
  const updatesRevealed = useCallback(() => {
    setUpdatesAsked(false);
  }, []);
  /**
   * Whether the round edge button takes the focus once the sidebar opened or folded away: a focus
   * inside the folded sidebar would otherwise fall to the page.
   */
  const refocus = useRef(false);

  const closeOverlay = () => {
    setOverlay(false);
  };
  const sideRef = useRef<HTMLDivElement>(null);
  const toggle = (from: HTMLElement | null) => {
    // Out of the focus mode the sidebar comes back as it was.
    if (m.focusMode) {
      m.setFocusMode(false);
      if (!folded && side.open) return;
    }
    if (folded) {
      opener.current = from;
      setOverlay((shown) => !shown);
      return;
    }
    // The edge button stays where it is in both states and keeps its focus; a focus inside the
    // sidebar moves onto it, and so does one on "Update", which changes its place.
    const active = document.activeElement;
    refocus.current =
      active instanceof HTMLElement &&
      (sideRef.current?.contains(active) === true ||
        active.dataset.focusId === "nav" ||
        active.dataset.focusId === "update");
    side.setOpen(!side.open);
  };
  const toggleRef = useRef(toggle);
  useEffect(() => {
    toggleRef.current = toggle;
  });

  useEffect(() => {
    if (!refocus.current) return;
    refocus.current = false;
    document.querySelector<HTMLElement>('[data-focus-id="nav"]')?.focus();
  }, [side.open]);

  // Ctrl+Shift+S from anywhere in the window, the editor too (it has no use for it).
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!matchSidebarShortcut(event, PLATFORM)) return;
      event.preventDefault();
      toggleRef.current(document.querySelector<HTMLElement>('[data-focus-id="nav"]'));
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  // The focus mode (ADR 0063): its key from anywhere, and Escape once nothing else wanted it. The
  // search, a menu, the chat or a selection take Escape before it gets here and mark it as used.
  const focusRef = useRef<{ on: boolean; toggle: () => void }>({ on: false, toggle: () => {} });
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const own = matchFocusShortcut(event, PLATFORM);
      const leave =
        focusRef.current.on &&
        event.key === "Escape" &&
        !event.defaultPrevented &&
        !endsComposition(event);
      if (!own && !leave) return;
      if (document.querySelector("dialog[open], .menu-panel, .popup-menu") !== null) return;
      event.preventDefault();
      if (!event.repeat) focusRef.current.toggle();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  // What had the focus may be out of sight now, or the button that left the mode is gone.
  const { focusMode } = m;
  const restoreFocusRef = useRef(m.restoreFocus);
  useEffect(() => {
    restoreFocusRef.current = m.restoreFocus;
  });
  const focusModeBefore = useRef(focusMode);
  useEffect(() => {
    if (focusModeBefore.current === focusMode) return;
    focusModeBefore.current = focusMode;
    const active = document.activeElement;
    if (active instanceof HTMLElement && active !== document.body && active.offsetParent !== null) {
      return;
    }
    const inside = ".note-page .note-preview, .note-page .task-board, .note-page .cm-content";
    // Of several notes side by side the focused one (ADR 0071).
    const page =
      document.querySelector(".note-pane[data-active]")?.querySelector<HTMLElement>(inside) ??
      document.querySelector<HTMLElement>(inside);
    if (page === null) restoreFocusRef.current();
    else page.focus({ preventScroll: true });
  }, [focusMode]);

  // The command search (ADR 0059): Ctrl+K unless a selected text becomes a link with it, and
  // Ctrl+Shift+P from everywhere. The same keys close it. Not over another dialog or a menu: they
  // have the keys while they are open.
  const paletteKey = (event: KeyboardEvent) => {
    const key = matchPaletteShortcut(event, PLATFORM);
    if (key === null || endsComposition(event)) return;
    // `defaultPrevented`: the key has just made a link. Not asked for Ctrl+Shift+P, which the
    // browser guard marks as well (browserGuard.ts).
    if (key === "unlessLink" && (event.defaultPrevented || m.takesLinkKey(event.target))) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.repeat) return;
    if (paletteShown) {
      // With Ctrl let go first, the letter alone would go on into the note.
      swallowRepeats(event);
      setPaletteShown(false);
      return;
    }
    if (document.querySelector("dialog[open], .menu-panel, .popup-menu") !== null) return;
    if (!shownOverlay) {
      setPaletteShown(true);
      return;
    }
    // From the sidebar over the notes: that closes first, its commands run in the notes.
    closeOverlay();
    requestAnimationFrame(() => {
      setPaletteShown(true);
    });
  };
  const paletteKeyRef = useRef(paletteKey);
  useEffect(() => {
    paletteKeyRef.current = paletteKey;
  });
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      paletteKeyRef.current(event);
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
    };
  }, []);

  // Closed: the focus goes back to the button that opened it, once the notes are no longer inert,
  // unless the choice put it somewhere on purpose (the trash's "Back").
  useEffect(() => {
    if (overlay) return;
    const from = opener.current;
    opener.current = null;
    const active = document.activeElement;
    if (from?.isConnected && (active === null || active === document.body)) from.focus();
  }, [overlay]);
  const lockedOpen = useSyncExternalStore(m.locked.subscribe, () =>
    lockedNoteShown(m.locked.get()),
  );
  const lockedKey = useSyncExternalStore(
    m.locked.subscribe,
    () => m.locked.get().opened?.key ?? null,
  );
  /** The paper look's open note is a modal sheet: the sidebar waits behind it. */
  const behindSheet =
    layout === "paper" &&
    ((m.view === "browse" && m.note !== null) || (m.view === "locked" && lockedOpen));

  /**
   * The sidebar's width for styles.css (`--side-width`), and the list's once one is chosen
   * (`--list-width`); without a choice styles.css lets the list grow with the room.
   */
  const shellStyle: Record<string, string> = { "--side-width": `${String(sideWidth)}px` };
  if (listWish.wish !== null) shellStyle["--list-width"] = `${String(listWidth)}px`;
  const listResize = (
    <ColumnResize
      spec={LIST_COLUMN}
      className="list-resize"
      label={m.t("notes.listResize")}
      hint={m.t("nav.resizeHint")}
      controls={LIST_ID}
      width={listWidth}
      room={listRoom}
      onShow={listWish.show}
      onStore={listWish.store}
      onCancel={listWish.cancel}
      onReset={() => {
        listWish.store(null);
      }}
    />
  );
  const toggleSide = () => {
    toggle(document.querySelector<HTMLElement>('[data-focus-id="nav"]'));
  };
  /**
   * An app menu choice made in the sidebar over the notes closes it first: what it does (a new
   * note, the search) happens in the notes, which are inert while it is open. The choice runs once
   * the notes are back, after the focus returned to the opener. The sidebar's own toggle is left
   * as it is, it closes the sidebar itself.
   */
  const fromOverlay = (groups: AppMenuGroup[]): AppMenuGroup[] => {
    if (!shownOverlay) return groups;
    const wrap = (item: AppMenuItem): AppMenuItem => {
      if (item.type === "submenu") return { ...item, items: item.items.map(wrap) };
      if (item.type !== "action" || item.run === toggleSide) return item;
      const run = item.run;
      return {
        ...item,
        run: () => {
          closeOverlay();
          requestAnimationFrame(run);
        },
      };
    };
    return groups.map((group) => ({ ...group, items: group.items.map(wrap) }));
  };
  /** Built when the menu opens, so it always shows the current state. */
  const menu = () => fromOverlay(menuGroups());
  const menuGroups = (): AppMenuGroup[] =>
    appMenuGroups(
      m,
      { shown: folded ? shownOverlay : side.open, toggle: toggleSide },
      m.look,
      {
        showKeys: () => {
          setKeysShown(true);
        },
        showIntro: () => {
          setStepsShown(true);
        },
        showLicenses: () => {
          setLicensesShown(true);
        },
        updates: updates.enabled,
        checkUpdates: () => {
          m.openPlace("settings", () => {
            setUpdatesAsked(true);
          });
        },
      },
      () => {
        setSetsShown(true);
      },
      openPalette,
      { on: focused, offered: focusOffered, toggle: toggleFocus },
    );
  /**
   * Whether the open note is on the screen and meant by "this note": not on other pages, nor behind
   * a narrow list, nor while the selection bar acts on other notes.
   */
  const noteShown =
    m.view === "browse" &&
    m.shownScope.kind !== "team" &&
    m.note !== null &&
    !m.selection.barShown &&
    (layout === "paper" || !narrow || m.pane === "note");
  /** A note in sight on whichever page: what the focus mode shows alone (ADR 0063). */
  const focusOffered =
    (noteShown && m.note?.onDesktop !== true) ||
    (m.view === "shared" && m.shared.openedId !== null) ||
    (m.view === "locked" && lockedOpen);
  // It ends with its note, so the list or another page is never missing.
  if (m.focusMode && !focusOffered) m.setFocusMode(false);
  const focused = m.focusMode && focusOffered;
  const toggleFocus = () => {
    if (!focused && !focusOffered) return;
    setOverlay(false);
    m.setFocusMode(!focused);
  };
  useEffect(() => {
    focusRef.current = { on: focused, toggle: toggleFocus };
  });
  /** What the command search was opened for; it closes when this changes (ADR 0059). */
  const paletteSubject = JSON.stringify([
    m.view,
    m.shownScope,
    noteShown,
    m.note === null ? null : m.shownCount,
    m.shared.openedId,
    lockedKey,
  ]);
  /** Whether the sidebar is shown beside the notes, where the edge button folds it away. */
  const besideShown = !folded && side.open;

  return (
    <UpdatePlaceContext value={sideShown || shownOverlay ? "sidebar" : "notes"}>
      <div
        className={
          m.selection.barShown
            ? `notes-shell look-${layout} has-selection-bar`
            : `notes-shell look-${layout}`
        }
        data-nav={folded ? "folded" : "open"}
        data-side={sideShown ? "open" : "closed"}
        data-focus={focused ? "" : undefined}
        style={shellStyle}
      >
        {!folded && (
          <div className="shell-side" ref={sideRef} inert={behindSheet || !side.open}>
            <Sidebar m={m} id={SIDEBAR_ID} menu={menu} />
            <ColumnResize
              spec={SIDEBAR_COLUMN}
              className="side-resize"
              label={m.t("nav.resize")}
              hint={m.t("nav.resizeHint")}
              controls={SIDEBAR_ID}
              width={sideWidth}
              room={windowWidth}
              onShow={sideWish.show}
              onStore={sideWish.store}
              onCancel={sideWish.cancel}
              onReset={() => {
                sideWish.store(SIDEBAR_WIDTH_DEFAULT);
              }}
            />
          </div>
        )}
        {/* One button in one place: on the sidebar's edge, at the window's edge while it is away. */}
        <EdgeToggle
          open={besideShown}
          label={m.t(besideShown ? "nav.hide" : "nav.show")}
          keys={sidebarShortcutLabel(PLATFORM, m.t)}
          controls={folded ? undefined : SIDEBAR_ID}
          dialog={folded}
          expanded={folded ? shownOverlay : side.open}
          focusId="nav"
          inert={behindSheet || shownOverlay}
          onToggle={toggle}
        />
        <main className="shell-main" inert={shownOverlay}>
          <div
            className="level-panel"
            id={LEVEL_PANEL_ID}
            role={m.level === null || m.view !== "browse" || !sideShown ? undefined : "tabpanel"}
            aria-labelledby={m.level === null || !sideShown ? undefined : levelTabId(m.level)}
          >
            <View
              m={m}
              app={app}
              ask={ask}
              layout={layout}
              narrow={narrow}
              listResize={listResize}
              openPalette={openPalette}
              revealUpdates={updatesAsked}
              onUpdatesRevealed={updatesRevealed}
            />
          </div>
          {/* The one notice place, floating at the bottom; the paper look's sheet holds its own. */}
          {!behindSheet && <div className="notice-float">{m.noticeSlot}</div>}
        </main>
        {shownOverlay && (
          <div className="nav-layer">
            <div className="nav-scrim" aria-hidden="true" onClick={closeOverlay} />
            <div
              className="nav-dialog"
              role="dialog"
              aria-modal="true"
              aria-label={m.t("notes.scopes")}
            >
              <Sidebar m={m} menu={menu} overlay onClose={closeOverlay} />
            </div>
          </div>
        )}
        <p className="sr-only" role="status">
          {focused ? m.t("focus.on") : ""}
        </p>
        {keysShown && (
          <KeysDialog
            m={m}
            onClose={() => {
              setKeysShown(false);
            }}
          />
        )}
        {stepsShown && (
          <IntroDialog
            m={m}
            openPalette={openPalette}
            onClose={() => {
              setStepsShown(false);
            }}
          />
        )}
        {paletteShown && (
          <CommandPalette
            t={m.t}
            look={m.look}
            subject={paletteSubject}
            noteTitle={m.note?.title || m.t("notes.untitled")}
            commands={() => paletteCommands({ m, groups: menuGroups(), noteShown })}
            restoreFocus={m.restoreFocus}
            onClose={() => {
              setPaletteShown(false);
            }}
          />
        )}
        {setsShown && (
          <DeskSetsDialog
            onClose={() => {
              setSetsShown(false);
            }}
          />
        )}
        {m.snooze.target !== null && (
          <SnoozeDialog
            title={m.snooze.target.title}
            snooze={m.snooze.target.snooze}
            language={m.language}
            today={localDay(new Date(m.now))}
            onChoose={m.snooze.choose}
            onClose={m.snooze.closeDialog}
          />
        )}
        {licensesShown && (
          <Suspense fallback={null}>
            <LicensesDialog
              m={m}
              onClose={() => {
                setLicensesShown(false);
              }}
            />
          </Suspense>
        )}
        {m.hangarDialog}
        {m.importDialog}
        {m.mergeDialog}
        {m.sharedDialog}
        {m.popup}
        {m.colorPicker}
        {m.dragGhost}
      </div>
    </UpdatePlaceContext>
  );
}

/**
 * The notes in the look's layout, the team level, or the trash, the settings, the open tasks, "Today"
 * or the calendar in their place. Those keep their "Back" in a narrow window, where the sidebar is folded away.
 */
function View({
  m,
  app,
  ask,
  layout,
  narrow,
  listResize,
  openPalette,
  revealUpdates,
  onUpdatesRevealed,
}: {
  m: NotesModel;
  app: AppSettings;
  ask: AskController;
  layout: Layout;
  narrow: boolean;
  /** The list's edge in hangar's two columns; the other layouts have no such edge. */
  listResize: ReactNode;
  openPalette: () => void;
  /** Help's "Check for updates" asks the settings for their section on updates. */
  revealUpdates: boolean;
  onUpdatesRevealed: () => void;
}) {
  // The locked private notes (ADR 0053), with their own list and editor.
  if (m.view === "locked") {
    return <LockedPage m={m} layout={layout} narrow={narrow} listResize={listResize} />;
  }
  // A shared project note (ADR 0021) on its own page, as the earlier versions are.
  if (m.view === "shared") {
    return (
      <div className={layout === "paper" ? "notes-area single on-table" : "notes-area single"}>
        <div className="single-main">
          {m.shared.openedId !== null && <SharedPage key={m.shared.openedId} m={m} />}
        </div>
      </div>
    );
  }
  // A shared note's earlier versions (ADR 0023): the same page from the shared note's source; back
  // leads to the note's page.
  const sharedVersions = m.view === "sharedVersions" ? m.shared.versionsPage : null;
  if (
    m.view === "settings" ||
    m.view === "trash" ||
    m.view === "archive" ||
    m.view === "tasks" ||
    m.view === "day" ||
    m.view === "calendar" ||
    m.view === "ask" ||
    m.view === "later" ||
    m.view === "cleanup" ||
    m.view === "versions" ||
    m.view === "sharedVersions"
  ) {
    const target = m.versionsOf;
    return (
      <div className={layout === "paper" ? "notes-area single on-table" : "notes-area single"}>
        <div className="single-main">
          {m.view === "settings" ? (
            <NotesSettings
              app={app}
              onBack={m.backToNotes}
              revealUpdates={revealUpdates}
              onUpdatesRevealed={onUpdatesRevealed}
            />
          ) : m.view === "sharedVersions" ? (
            sharedVersions !== null && (
              <VersionsPage
                key={sharedVersions.source.key}
                source={sharedVersions.source}
                language={m.language}
                now={m.now}
                writable
                onRestore={sharedVersions.onRestore}
                onFromDesktop={null}
                onBack={sharedVersions.onBack}
              />
            )
          ) : m.view === "versions" ? (
            target !== null && (
              <VersionsPage
                key={`${target.folder.path ?? ""}
${target.id}`}
                source={privateVersions(target)}
                language={m.language}
                now={m.now}
                writable={m.writable}
                onRestore={(row, expected) => m.restoreVersionOf(target, row, expected)}
                onFromDesktop={() => m.takeOffDesktop(target)}
                onBack={m.backToNotes}
              />
            )
          ) : m.view === "tasks" ? (
            <TasksPage
              folders={m.listFolders}
              scopeLabel={m.shownScopeLabel}
              mixed={m.mixed}
              language={m.language}
              theme={m.theme}
              writable={m.writable}
              refresh={m.outsideChanges}
              projectLabel={m.projectLabel}
              onOpen={m.openNoteAt}
              onTick={m.tickTask}
              onBack={m.backToNotes}
            />
          ) : m.view === "day" ? (
            <TodayPage
              folders={m.listFolders}
              scopeLabel={m.shownScopeLabel}
              mixed={m.mixed}
              language={m.language}
              theme={m.theme}
              writable={m.writable}
              refresh={m.outsideChanges}
              now={m.now}
              projectLabel={m.projectLabel}
              onOpen={m.openNoteAt}
              onOpenNote={(ref) => void m.openNote(ref, true)}
              onOpenToday={m.openToday}
              onTick={m.tickTask}
              onBack={m.backToNotes}
            />
          ) : m.view === "calendar" ? (
            <CalendarPage
              folders={m.listFolders}
              scopeLabel={m.shownScopeLabel}
              mixed={m.mixed}
              language={m.language}
              theme={m.theme}
              writable={m.writable}
              refresh={m.outsideChanges}
              projectLabel={m.projectLabel}
              onOpen={m.openNoteAt}
              onOpenNote={(ref) => void m.openNote(ref, true)}
              onOpenToday={m.openToday}
              onTick={m.tickTask}
              onMove={m.moveTaskDue}
              onBack={m.backToNotes}
            />
          ) : m.view === "ask" ? (
            <AskPage
              controller={ask}
              canSave={m.writable}
              onOpen={(source, passage) => void m.openSource(source, passage)}
              onSave={(text, title) => void m.saveAnswer(text, title)}
              onBack={m.backToNotes}
            />
          ) : m.view === "later" ? (
            <LaterPage
              folders={m.fullFolders}
              mixed={m.mixed}
              language={m.language}
              theme={m.theme}
              writable={m.writable}
              refresh={m.outsideChanges + m.snooze.changes}
              projectLabel={m.projectLabel}
              onOpen={(ref) => void m.openNote(ref, true)}
              onBringBack={(ref, title) => void m.snooze.put(ref, title, null)}
              onChangeDay={(row) => {
                m.snooze.openDialog({
                  ref: { folder: { path: row.path }, id: row.id },
                  title: row.title,
                  snooze: row.snooze ?? null,
                });
              }}
              onBack={m.backToNotes}
            />
          ) : m.view === "cleanup" ? (
            <CleanupPage
              folders={m.allFolders}
              language={m.language}
              theme={m.theme}
              writable={m.writable}
              projectLabel={m.projectLabel}
              onOpen={(ref) => void m.openNote(ref, true)}
              release={m.releaseNotes}
              refresh={m.outsideChanges + m.snooze.changes}
              onChanged={m.notesLeftOrCameBack}
              onBack={m.backToNotes}
            />
          ) : m.view === "archive" ? (
            <ArchivePage
              folders={m.fullFolders}
              mixed={m.mixed}
              language={m.language}
              now={m.now}
              theme={m.theme}
              writable={m.writable}
              refresh={m.outsideChanges}
              projectLabel={m.projectLabel}
              onOpen={(ref) => void m.openNote(ref, true)}
              onRestore={(ref, title) => m.changeArchive(ref, title, false)}
              onDelete={(ref, title) => m.deleteByClick(ref, title)}
              onBack={m.backToNotes}
            />
          ) : (
            <Trash
              folders={m.fullFolders}
              mixed={m.mixed}
              language={m.language}
              now={m.now}
              theme={m.theme}
              writable={m.writable}
              projectLabel={m.projectLabel}
              onRestore={m.restore}
              shared={m.shownScope.kind === "project" ? m.shared.trash : null}
              onBack={m.backToNotes}
            />
          )}
        </div>
      </div>
    );
  }
  // The team level in place of the notes. An open note waits with its text and its pending save,
  // as behind the trash, and is there again on the way back.
  if (m.shownScope.kind === "team") {
    return (
      <div className={layout === "paper" ? "notes-area single on-table" : "notes-area single"}>
        <div className="single-main">
          <div className="pane-tools">
            <LookSwitch m={m} />
          </div>
          <TeamLevel m={m} />
        </div>
      </div>
    );
  }
  if (layout === "paper") return <PaperLayout m={m} openPalette={openPalette} />;
  if (layout === "hangar")
    return <HangarLayout m={m} openPalette={openPalette} listResize={listResize} />;
  return <HangarNarrowLayout m={m} openPalette={openPalette} narrow={narrow} />;
}
