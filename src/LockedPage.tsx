// "Locked notes" (ADR 0053): one place of the notes area for everything about them. Closed it is a
// page of its own; open it looks like every other notes (LockedOpen.tsx). What it shows follows from
// the state (lockedArea.ts); what it holds hangs under one key, the epoch, so that a
// cover takes titles, texts, the code, menus and questions away in one step.

import {
  Fragment,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";

import { useT } from "./i18n";
import { BackIcon, MoreIcon } from "./icons";
import {
  lockedScreen,
  openPlace,
  writableHere,
  type LockedArea,
  type LockedAsk,
  type LockedScreen,
  type LockedView,
} from "./lockedArea";
import { LockedClosed } from "./LockedClosed";
import { copySecret, guardSecret, offerSecretCopy } from "./lockedCopy";
import { LockedDialog } from "./LockedDialog";
import { LockedNotices, LockedProblem, LockedToldLine } from "./LockedNotices";
import { LockedOpen, LockedTrash, LockNow } from "./LockedOpen";
import { lockedNotices, type NoticeAction } from "./lockedTexts";
import type { Layout } from "./looks";
import { PopupMenu, type MenuItem } from "./PopupMenu";
import type { NotesModel } from "./useNotesArea";
import { VersionsPage } from "./VersionsPage";
import { leavesPage } from "./shortcuts";

export const useLockedView = (area: LockedArea): LockedView =>
  useSyncExternalStore(area.subscribe, area.get);

/** What the page takes from the notes area around it. */
export type LockedHost = Pick<
  NotesModel,
  | "t"
  | "locked"
  | "look"
  | "chooseLook"
  | "quickKeys"
  | "noticeSlot"
  | "progressText"
  | "language"
  | "now"
  | "theme"
  | "noteTint"
  | "newNoteColor"
  | "colorNames"
  | "ownColors"
  | "folderOfScope"
  | "openPlace"
  | "backToNotes"
  | "setPageFind"
  | "focusMode"
  | "setFocusMode"
>;

interface PageProps {
  m: LockedHost;
  /** The look's layout and room, as the notes beside the sidebar have them (NotesArea.tsx). */
  layout: Layout;
  narrow: boolean;
  listResize: ReactNode;
}

export function LockedPage({ m, layout, narrow, listResize }: PageProps) {
  const t = useT();
  const area = m.locked;
  const view = useLockedView(area);
  const screen = lockedScreen(view);
  const page = useRef<HTMLDivElement>(null);
  const trash = view.panel !== null && view.panel !== "versions";
  const open = screen === "open";
  // Open already (a sticky note opened them): nothing of the closed page flashes up on the way in.
  const opening = screen === "loading" && view.status?.session != null;

  // The focus comes along once, and then follows what the page shows, but never comes from
  // elsewhere in the window.
  const arriving = useRef(true);
  const asking = view.busy === "device";
  const listed = view.list !== null;
  const noteOpen = view.opened !== null;
  useEffect(() => {
    const place =
      page.current?.querySelector<HTMLElement>("[data-locked-focus]") ??
      page.current?.querySelector<HTMLElement>("[data-locked-back]");
    if (arriving.current) {
      if (opening || (open && !listed)) return;
      arriving.current = false;
      place?.focus();
      return;
    }
    const active = document.activeElement;
    const lost = active === null || active === document.body;
    if (!lost && page.current?.contains(active) !== true) return;
    if (!lost && active instanceof HTMLElement && active.matches("input, .cm-content")) return;
    place?.focus();
  }, [view.epoch, screen, opening, open, asking, view.hello, listed, noteOpen, trash]);

  const single = layout === "paper" ? "notes-area single on-table" : "notes-area single";
  const versions = open && view.panel === "versions" && view.opened !== null;
  return (
    <Secret area={area} page={page}>
      {/* Stays through every cover, so that a screen reader hears of it. */}
      <p className="sr-only" role="status">
        {screen === "unlock" ? t("locked.closed") : ""}
      </p>
      {opening ? (
        <div className={single} />
      ) : versions ? (
        <div key={view.epoch} className={single}>
          <div className="single-main">
            <Versions area={area} m={m} view={view} />
          </div>
        </div>
      ) : open && !trash ? (
        <Fragment key={view.epoch}>
          <LockedOpen
            area={area}
            m={m}
            view={view}
            layout={layout}
            narrow={narrow}
            listResize={listResize}
            menu={<AreaMenu area={area} view={view} />}
            notices={<Notices area={area} m={m} view={view} />}
            lines={<Lines view={view} />}
          />
          <Question area={area} view={view} />
        </Fragment>
      ) : (
        <div className={single}>
          <div className="single-main">
            <Single area={area} m={m} view={view} screen={screen} trash={trash} />
          </div>
        </div>
      )}
    </Secret>
  );
}

/** A page of its own with "Back": the notes while they are closed, and what was deleted. */
function Single({
  area,
  m,
  view,
  screen,
  trash,
}: PartProps & { screen: LockedScreen; trash: boolean }) {
  const t = useT();
  const open = screen === "open";
  const leave = () => {
    if (trash) area.closePanel();
    else m.backToNotes();
  };
  // Before there is anything to unlock, and while a code or a question has the page, they wait.
  const noticed = open || screen === "unlock" || screen === "closed";
  return (
    <div
      className="shared-page"
      onKeyDown={(event) => {
        if (!leavesPage(event.nativeEvent)) return;
        event.preventDefault();
        leave();
      }}
    >
      <header className="pane-head shared-page-head full-width">
        <button
          type="button"
          className="icon-button"
          data-locked-back=""
          aria-label={t(trash ? "notes.back" : "notes.backToNotes")}
          title={t(trash ? "notes.back" : "notes.backToNotes")}
          onClick={leave}
        >
          <BackIcon />
        </button>
        <h1 className="shared-page-place">{t(trash ? "notes.trash" : "locked.title")}</h1>
        <span className="shared-page-gap" aria-hidden="true" />
        {view.session !== null && <LockNow area={area} />}
      </header>
      <div key={view.epoch} className={open ? "locked-body" : "locked-body locked-body-card"}>
        {open && <Lines view={view} />}
        {noticed && <Notices area={area} m={m} view={view} />}
        {open ? (
          <LockedTrash area={area} view={view} m={m} />
        ) : (
          <LockedClosed area={area} view={view} screen={screen} />
        )}
        <Question area={area} view={view} />
      </div>
    </div>
  );
}

/** What copies, drags or is typed here belongs to locked notes. */
function Secret({
  area,
  page,
  children,
}: {
  area: LockedArea;
  page: RefObject<HTMLDivElement | null>;
  children: ReactNode;
}) {
  useEffect(() => {
    if (page.current === null) return;
    const copyText = (text: string) => area.copy(text);
    const stops = [
      guardSecret(page.current, () => copyText),
      // For dictated words that wait beside the page.
      offerSecretCopy(() => (area.get().session === null ? null : copyText)),
    ];
    return () => {
      for (const stop of stops) stop();
    };
  }, [area, page]);
  // What the editor leaves unanswered, such as its search bar.
  const copy = (event: React.ClipboardEvent) => {
    copySecret(event, (text) => void area.copy(text));
  };
  return (
    <div
      ref={page}
      className="locked-page"
      onCopy={copy}
      onCut={copy}
      onDragStart={(event) => {
        event.preventDefault();
      }}
      onKeyDownCapture={area.input}
      onPointerDownCapture={area.input}
      onWheelCapture={area.input}
    >
      {children}
    </div>
  );
}

interface PartProps {
  area: LockedArea;
  m: LockedHost;
  view: LockedView;
}

/** What just happened, and what did not work. */
function Lines({ view }: { view: LockedView }) {
  return (
    <div className="locked-lines">
      <LockedToldLine told={view.told} />
      <LockedProblem code={view.problem} former={openPlace(view.status)?.trust === "read-only"} />
    </div>
  );
}

function Question({ area, view }: { area: LockedArea; view: LockedView }) {
  const { ask } = view;
  if (ask === null) return null;
  return (
    <LockedDialog
      key={ask.is}
      ask={ask}
      onYes={(answer) => {
        answerYes(area, ask, answer);
      }}
      onClose={() => {
        area.ask(null);
        if (ask.is === "folderMissing") void area.refresh();
      }}
    />
  );
}

function Notices({ area, m, view }: PartProps) {
  const { status } = view;
  const notices =
    status === null
      ? []
      : lockedNotices({
          status,
          open: view.session !== null,
          outcome: view.outcome,
          remains: view.remains,
        });
  const folderOf = (scope: string) => m.folderOfScope(scope);

  const can = (action: NoticeAction): boolean =>
    action.is !== "lockAgain" || (folderOf(action.key.scope) !== null && writableHere(status));
  const act = (action: NoticeAction) => {
    switch (action.is) {
      case "newsRead":
        return void area.newsRead();
      case "resume":
        return void area.resumeMoves();
      case "giveUp":
        area.askGiveUp(action.journal);
        return;
      case "bringBack":
        area.ask(action);
        return;
      case "openTrash":
        m.openPlace("trash");
        return;
      case "discardRecords":
        return void area.discardRecords();
      case "lockAgain": {
        const folder = folderOf(action.key.scope);
        if (folder !== null) void area.lockNote(folder, action.key.id);
        return;
      }
      case "leavePlain":
        return void area.keepPlain(action.key);
      case "reinstate":
        return void area.reinstate();
    }
  };

  return (
    <LockedNotices
      notices={notices}
      language={m.language}
      busy={view.busy !== null}
      can={can}
      onAction={act}
    />
  );
}

function answerYes(area: LockedArea, ask: LockedAsk, answer: string): void {
  switch (ask.is) {
    case "lock":
      return void area.lockNote(ask.target.folder, ask.target.id);
    case "removeLock":
      return void area.removeLock(ask.id);
    case "purge":
      return void area.purge(ask.id);
    case "giveUp":
      return void area.giveUp(ask.journal);
    case "bringBack":
      return void area.bringBack(ask.scope, answer);
    case "allowWriting":
      return void area.allowWriting();
    case "removeHello":
      return void area.removeHello();
    case "folderMissing":
      area.ask({ is: "startOver" });
      return;
    case "startOver":
      return void area.startOver();
  }
}

function AreaMenu({ area, view }: { area: LockedArea; view: LockedView }) {
  const t = useT();
  const [menu, setMenu] = useState<HTMLElement | null>(null);
  const device = openPlace(view.status)?.device === true;
  const items = (): MenuItem[] => [
    {
      type: "action",
      key: "trash",
      label: t("notes.trash"),
      run: () => void area.showTrash(),
    },
    ...(writableHere(view.status)
      ? [
          {
            type: "action" as const,
            key: "hello",
            label: t(device ? "locked.helloRemove" : "locked.helloAdd"),
            run: () => {
              if (device) area.askRemoveHello();
              else area.offerHello();
            },
          },
        ]
      : []),
  ];
  return (
    <>
      <button
        type="button"
        className="icon-button"
        aria-label={t("notes.actionsFor", { title: t("locked.title") })}
        title={t("notes.more")}
        aria-haspopup="menu"
        aria-expanded={menu !== null}
        onClick={(event) => {
          setMenu(menu === null ? event.currentTarget : null);
        }}
      >
        <MoreIcon />
      </button>
      {menu !== null &&
        createPortal(
          <PopupMenu
            items={items}
            label={t("notes.actionsFor", { title: t("locked.title") })}
            anchor={menu}
            onClose={() => {
              setMenu(null);
            }}
          />,
          document.body,
        )}
    </>
  );
}

function Versions({ area, m, view }: PartProps) {
  const id = view.opened?.note.id ?? "";
  const source = useMemo(
    () => ({
      key: id,
      list: () => area.versions(),
      read: (version: string) =>
        area.versionText(version).then((text) => ({ text, oldKey: false })),
    }),
    [area, id],
  );
  return (
    <VersionsPage
      source={source}
      language={m.language}
      now={m.now}
      writable={writableHere(view.status) && view.opened?.note.freshness === "current"}
      onRestore={(row) => area.restoreVersion(row.id)}
      onFromDesktop={null}
      headEnd={<LockNow area={area} />}
      onBack={() => {
        area.closePanel();
      }}
    />
  );
}
