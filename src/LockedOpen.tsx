// The locked notes while they are open (ADR 0053), in the places and the clothes of every other note:
// the same columns, cards, heads and status line as HangarLayout.tsx, HangarNarrowLayout.tsx and
// PaperLayout.tsx, from the same styles. Two things tell them apart: a lock beside every title, and
// the strip over the list that names them and locks them again. What has no data here is left out:
// nothing can preview, print, export, chat about or send a locked note, and no image goes into one.

import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";

import {
  colorName,
  noteTone,
  paletteColors,
  openNoteVariables,
  rowToneVariables,
  toneVariables,
  type NoteColor,
} from "./colors";
import { CursorFooter } from "./CursorFooter";
import { createCursorStore } from "./cursorStats";
import type { NoteEditor } from "./editor";
import { relativeTime } from "./format";
import { edgeDot } from "./edgeDot";
import { LIST_ID } from "./HangarLayout";
import { UNTITLED_TITLES, useT } from "./i18n";
import {
  AlertIcon,
  BackIcon,
  CheckIcon,
  CloseIcon,
  DesktopIcon,
  HistoryIcon,
  LockIcon,
  MoreIcon,
  PlusIcon,
  SearchIcon,
  TaskIcon,
} from "./icons";
import {
  notesElsewhere,
  openPlace,
  writableHere,
  type LockedArea,
  type LockedOpened,
  type LockedView,
} from "./lockedArea";
import { LockedEditor } from "./LockedEditor";
import { AREA_LINE_NUMBERS, useLineNumbers } from "./lineNumbersChoice";
import type { LockedRow } from "./lockedNotes";
import { LockedProblem, useLine } from "./LockedNotices";
import type { LockedHost } from "./LockedPage";
import { listLines } from "./lockedTexts";
import type { Layout } from "./looks";
import { LookSwitch } from "./LookSwitch";
import { edgeStyle, Progress } from "./NoteParts";
import { titleFromText } from "./notes";
import { checklistProgress } from "./noteText";
import { followRoom } from "./pageRoom";
import { PopupMenu, type MenuItem } from "./PopupMenu";
import { sharedTitleShown } from "./sharedNotes";
import { SECRET_FIELD } from "./secretField";
import { keepTabIn } from "./sheetFocus";
import { endsComposition, findShortcutLabel } from "./shortcuts";
import { usePageFind } from "./findKeys";
import { FocusLeave } from "./FocusLeave";
import { NoteOutline } from "./NoteOutline";
import { createOutlineStore, editorSections } from "./outline";
import { useDictationTarget } from "./useDictation";
import { dotStyle, PLATFORM } from "./useNotesArea";

/** A typing pause before the checklist is counted again. */
const COUNT_DELAY_MS = 200;

interface Props {
  area: LockedArea;
  view: LockedView;
  m: LockedHost;
}

interface OpenProps extends Props {
  layout: Layout;
  narrow: boolean;
  listResize: ReactNode;
  /** The menu of the whole area: the trash and Windows Hello. */
  menu: ReactNode;
  /** What needs a look, above the list. */
  notices: ReactNode;
  /** What just happened or did not work: in the open note, or else above the list. */
  lines: ReactNode;
}

export function LockedOpen(props: OpenProps) {
  const { area, view, m, layout, narrow, listResize, lines } = props;
  const t = useT();
  const { opened, list } = view;
  const writable = writableHere(view.status);
  const empty = list?.rows.length === 0;
  // A new note opens before the list knows it, and has its place at once.
  const blank = empty && writable && opened === null;
  const paper = layout === "paper";
  const switchInList = paper || (layout === "hangarNarrow" && (blank || (narrow && !opened)));
  // Where the notes were left, for the focus once the note is closed.
  const [last, setLast] = useState<string | null>(null);
  if (opened !== null && opened.note.id !== last) setLast(opened.note.id);

  const listed = (
    <>
      <ListHead
        area={area}
        view={view}
        m={m}
        className={paper ? "paper-top" : undefined}
        blank={blank}
        end={switchInList ? <LookSwitch m={m} /> : undefined}
      />
      <div className="locked-strip">
        <h1 className="locked-strip-title">
          <LockIcon size={14} />
          <span>{t("locked.title")}</span>
        </h1>
        <LockNow area={area} />
        {props.menu}
      </div>
      {props.notices}
      {opened === null && lines}
      {blank ? (
        <Blank area={area} view={view} m={m} centered={layout !== "hangar"} />
      ) : (
        <Rows area={area} view={view} m={m} paper={paper} last={last} />
      )}
    </>
  );
  const note = opened !== null && (
    <Note
      key={opened.key}
      area={area}
      view={view}
      opened={opened}
      m={m}
      layout={layout}
      narrow={narrow}
      lines={lines}
    />
  );

  if (paper) {
    return (
      <div className={blank ? "notes-area layout-paper is-empty" : "notes-area layout-paper"}>
        <div className="paper-room locked-list" inert={opened !== null}>
          {listed}
        </div>
        {opened !== null && (
          <div className="paper-scrim" aria-hidden="true" onClick={() => void area.closeNote()} />
        )}
        {note}
      </div>
    );
  }
  const wide = layout === "hangar";
  return (
    <div
      className={`notes-area ${wide ? "layout-hangar" : "layout-hangar-narrow"}${blank ? " is-empty" : ""}`}
      data-pane={wide ? undefined : opened === null ? "list" : "note"}
    >
      <section
        id={wide ? LIST_ID : undefined}
        className="list-pane locked-list"
        aria-label={t("notes.list")}
        aria-busy={list === null}
      >
        {listed}
      </section>
      {wide && listResize}
      {opened === null ? (
        <section
          className={wide ? "note-pane hangar-editor" : "note-pane"}
          aria-label={t("notes.noteLabel")}
        >
          <div className={wide ? "pane-tools" : "note-bar"}>
            {!switchInList && (
              <span className="bar-end">
                <LookSwitch m={m} />
              </span>
            )}
          </div>
          <div className="note-placeholder">
            {list !== null && !empty && <p>{t(writable ? "notes.pick" : "notes.pickReadOnly")}</p>}
          </div>
        </section>
      ) : (
        note
      )}
    </div>
  );
}

export function LockNow({ area }: { area: LockedArea }) {
  const t = useT();
  return (
    <button
      type="button"
      className="secondary-button locked-now"
      onClick={() => {
        area.lockNow();
      }}
    >
      {t("locked.lockNow")}
    </button>
  );
}

/** The lock that marks a note as a locked one, said in words to a screen reader. */
function LockSign({ className }: { className: string }) {
  const t = useT();
  return (
    <span className={className} title={t("locked.sticky")}>
      <LockIcon size={14} />
      <span className="sr-only">{t("locked.sticky")}</span>
    </span>
  );
}

function NewNote({ area, view, m, wordy }: Props & { wordy: boolean }) {
  const t = useT();
  return (
    <button
      type="button"
      className={wordy ? "primary-button" : "primary-button list-new"}
      data-focus-id="new"
      data-locked-focus={wordy ? "" : undefined}
      aria-label={t("notes.new")}
      title={`${t("notes.new")} (${m.quickKeys})`}
      disabled={view.busy !== null}
      onClick={() => void area.create(t("notes.untitled"), m.newNoteColor)}
    >
      <PlusIcon size={16} />
      {wordy && t("notes.new")}
    </button>
  );
}

function ListHead({
  area,
  view,
  m,
  className,
  blank,
  end,
}: Props & { className: string | undefined; blank: boolean; end: ReactNode }) {
  const t = useT();
  const field = useRef<HTMLInputElement>(null);
  const { query } = view;
  return (
    <div className={className === undefined ? "list-top" : `list-top ${className}`}>
      {!blank && (
        <div className="search-wrap">
          <label className="search">
            <SearchIcon />
            <input
              ref={field}
              type="search"
              value={query}
              placeholder={t("notes.searchShort")}
              aria-label={t("locked.search")}
              maxLength={200}
              {...SECRET_FIELD}
              onChange={(event) => {
                area.search(event.currentTarget.value);
              }}
              onKeyDown={(event) => {
                if (endsComposition(event.nativeEvent)) return;
                if (event.key === "Escape" && query !== "") {
                  event.preventDefault();
                  area.search("");
                } else if (event.key === "ArrowDown") {
                  event.preventDefault();
                  event.currentTarget
                    .closest(".locked-list")
                    ?.querySelector<HTMLElement>(".note-row")
                    ?.focus();
                }
              }}
            />
            {query !== "" && (
              <button
                type="button"
                className="icon-button search-clear"
                aria-label={t("notes.searchClear")}
                title={t("notes.searchClear")}
                onClick={() => {
                  area.search("");
                  field.current?.focus();
                }}
              >
                <CloseIcon size={12} />
              </button>
            )}
          </label>
        </div>
      )}
      {!blank && writableHere(view.status) && (
        <NewNote area={area} view={view} m={m} wordy={false} />
      )}
      {end !== undefined && <span className="list-top-end">{end}</span>}
    </div>
  );
}

/** No locked note yet: how one comes here, and the way to begin. */
function Blank({ area, view, m, centered }: Props & { centered: boolean }) {
  const t = useT();
  return (
    <div className={centered ? "notes-welcome" : "hangar-empty"}>
      <p>{t("locked.empty")}</p>
      <NewNote area={area} view={view} m={m} wordy />
      <Hints view={view} m={m} />
    </div>
  );
}

function Hints({ view, m }: Pick<Props, "view" | "m">) {
  const say = useLine(m.language);
  const { list, status } = view;
  const elsewhere = status === null ? 0 : notesElsewhere(status);
  return (
    <>
      {list !== null &&
        listLines(list).map((line, index) => (
          <p key={index} className="shared-hints">
            {say(line)}
          </p>
        ))}
      {elsewhere > 0 && (
        <p className="shared-hints">{say({ plural: "locked.former", count: elsewhere })}</p>
      )}
    </>
  );
}

const STEP: Readonly<Record<string, number>> = {
  ArrowDown: 1,
  ArrowRight: 1,
  ArrowUp: -1,
  ArrowLeft: -1,
};

/** The arrow keys walk through the rows and the cards, as in the other lists. */
function walkRows(event: React.KeyboardEvent<HTMLElement>): void {
  const step = STEP[event.key];
  if (step === undefined || event.ctrlKey || event.altKey || event.metaKey) return;
  const rows = [...event.currentTarget.querySelectorAll<HTMLElement>(".note-row")];
  const at = rows.findIndex((row) => row === document.activeElement);
  if (at === -1) return;
  event.preventDefault();
  rows[at + step]?.focus();
}

function Rows({ area, view, m, paper, last }: Props & { paper: boolean; last: string | null }) {
  const t = useT();
  const { list, hits, query, status, opened } = view;
  const rows = (list?.rows ?? []).filter((row) => hits === null || hits.includes(row.id));
  const wanted = rows.find((row) => row.id === last)?.id ?? rows[0]?.id;
  const RowOf = paper ? Card : Row;
  const content = (
    <>
      {openPlace(status)?.trust === "read-only" && (
        <div className="shared-line">
          <p>{t("locked.readOnlyPlace")}</p>
          <button
            type="button"
            className="secondary-button"
            disabled={view.busy !== null}
            onClick={() => {
              area.ask({ is: "allowWriting" });
            }}
          >
            {t("locked.allowWriting")}
          </button>
        </div>
      )}
      {list?.rows.length === 0 && opened === null && (
        <p className="notes-message">{t("search.empty")}</p>
      )}
      {hits !== null && list?.rows.length !== 0 && rows.length === 0 && (
        <p className="notes-message" role="status">
          {t("notes.noHits", { query: query.trim() })}
        </p>
      )}
      <ul className={paper ? "paper-grid locked-cards" : "note-list"} onKeyDown={walkRows}>
        {rows.map((row) => (
          <RowOf
            key={row.id}
            row={row}
            focus={row.id === wanted}
            active={opened?.note.id === row.id}
            m={m}
            onOpen={() => void (row.onDesktop ? area.toDesktop(row.id) : area.open(row.id))}
          />
        ))}
      </ul>
      <Hints view={view} m={m} />
    </>
  );
  return paper ? (
    <section className="paper-board" aria-label={t("notes.list")} aria-busy={list === null}>
      {content}
    </section>
  ) : (
    <div className="list-wrap">{content}</div>
  );
}

interface RowProps {
  row: LockedRow;
  /** Takes the focus when the list comes back. */
  focus: boolean;
  active: boolean;
  m: LockedHost;
  onOpen: () => void;
}

function RowMarks({ row, m }: Pick<RowProps, "row" | "m">) {
  const t = useT();
  return (
    <>
      <LockSign className="note-row-mark" />
      {row.freshness !== "current" && (
        <span className="locked-row-look" title={t("locked.rowLook")}>
          <AlertIcon size={14} />
          <span className="sr-only">{t("locked.rowLook")}</span>
        </span>
      )}
      {row.onDesktop && (
        <span className="note-row-mark" title={t("notes.onDesktop")}>
          <DesktopIcon size={14} />
          <span className="sr-only">{t("notes.onDesktop")}</span>
        </span>
      )}
      <span className="note-row-time">{relativeTime(row.updated, m.now, m.language)}</span>
    </>
  );
}

function Row({ row, focus, active, m, onOpen }: RowProps) {
  const t = useT();
  return (
    <li
      className={active ? "note-item active" : "note-item"}
      style={rowToneVariables(noteTone(row.color, m.theme))}
    >
      <button
        type="button"
        className="note-row locked-note-row"
        data-locked-focus={focus ? "" : undefined}
        aria-current={active ? "true" : undefined}
        title={row.onDesktop ? t("notes.bringToFront") : undefined}
        onClick={onOpen}
      >
        <span className="note-row-head">
          <span className="note-row-title">{row.title}</span>
          <span className="note-row-meta">
            <RowMarks row={row} m={m} />
          </span>
        </span>
      </button>
    </li>
  );
}

function Card({ row, focus, m, onOpen }: RowProps) {
  const t = useT();
  return (
    <li className="card" style={toneVariables(noteTone(row.color, m.theme))}>
      <h2 className="card-title">
        <button
          type="button"
          className="note-row card-open"
          data-locked-focus={focus ? "" : undefined}
          title={row.onDesktop ? t("notes.bringToFront") : undefined}
          onClick={onOpen}
        >
          <span className="note-row-title">{row.title}</span>
        </button>
      </h2>
      <div className="card-meta">
        <RowMarks row={row} m={m} />
      </div>
    </li>
  );
}

interface NoteProps extends Props {
  opened: LockedOpened;
  layout: Layout;
  narrow: boolean;
  lines: ReactNode;
}

/** Everything of the open note, its cursor's numbers included, goes with this component. */
function Note({ area, view, opened, m, layout, narrow, lines }: NoteProps) {
  const t = useT();
  const { note } = opened;
  const editor = useRef<NoteEditor | null>(null);
  const page = useRef<HTMLDivElement>(null);
  const [cursor] = useState(createCursorStore);
  const [firstTitle, setFirstTitle] = useState(() => titleFromText(note.text));
  const [progress, setProgress] = useState(() => checklistProgress(note.text));
  const counting = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** The title as it is typed, `null` while nobody renames; other columns draw another field. */
  const [renaming, setRenaming] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ is: "color" | "more"; at: HTMLElement } | null>(null);
  const placeWritable = writableHere(view.status);
  const writable = placeWritable && note.freshness === "current";
  // The text alone: buttons that vanished for a moment would only flicker.
  const typing = writable && !view.closing;
  const wide = layout === "hangar";
  const paper = layout === "paper";
  const tone = noteTone(note.color, m.theme);
  const tinted = openNoteVariables(tone, paper ? "full" : m.noteTint);
  const [lineNumbers, setLineNumbers] = useLineNumbers(AREA_LINE_NUMBERS);
  const [outline] = useState(createOutlineStore);

  useEffect(() => {
    editor.current?.focus();
    return () => {
      if (counting.current !== null) clearTimeout(counting.current);
    };
  }, []);
  usePageFind(m.setPageFind, editor, { shown: true, writable: typing, outline });
  useDictationTarget(() =>
    editor.current === null || !typing
      ? null
      : {
          insert: (text) => editor.current?.dictate(text) ?? false,
          anchor: () => page.current,
        },
  );

  const onText = (text: string) => {
    area.change(text);
    setFirstTitle(titleFromText(text));
    if (counting.current !== null) clearTimeout(counting.current);
    counting.current = setTimeout(() => {
      setProgress(checklistProgress(area.text()));
    }, COUNT_DELAY_MS);
  };

  const more = (): MenuItem[] => [
    ...(writable
      ? [
          {
            type: "action" as const,
            key: "rename",
            label: t("notes.rename"),
            shortcut: "F2",
            run: () => {
              setRenaming(note.title);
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
      run: () => void area.showVersions(),
    },
    ...(writable
      ? [
          {
            type: "action" as const,
            key: "removeLock",
            label: t("locked.removeLock"),
            icon: <LockIcon size={14} />,
            run: () => {
              area.ask({ is: "removeLock", id: note.id, title: note.title });
            },
          },
        ]
      : []),
    ...(placeWritable
      ? [
          { type: "separator" as const, key: "sep-delete" },
          {
            type: "action" as const,
            key: "delete",
            label: t("notes.delete"),
            danger: true,
            run: () => void area.delete(note.id),
          },
        ]
      : []),
  ];
  const colors: MenuItem[] = [
    {
      type: "custom",
      key: "colors",
      content: (
        <Colors
          chosen={note.color}
          m={m}
          onPick={(color) => {
            setMenu(null);
            void area.recolor(note.id, color);
          }}
        />
      ),
    },
  ];
  const toggle = (is: "color" | "more", at: HTMLElement) => {
    setMenu(menu?.is === is ? null : { is, at });
  };

  const back = (
    <button
      type="button"
      className={paper ? "icon-button" : "icon-button note-back"}
      data-action="back"
      aria-label={t(paper ? "notes.closeSheet" : "notes.backToList")}
      title={t(paper ? "notes.closeSheet" : "notes.backToList")}
      onClick={() => void area.closeNote()}
    >
      {paper ? <CloseIcon /> : <BackIcon />}
    </button>
  );
  const color = writable && (
    <button
      type="button"
      className="icon-button"
      aria-label={t("notes.color")}
      title={colorName(note.color, m.colorNames, t)}
      aria-haspopup="menu"
      aria-expanded={menu?.is === "color"}
      onClick={(event) => {
        toggle("color", event.currentTarget);
      }}
    >
      <span
        className="color-dot"
        style={layout === "hangarNarrow" ? dotStyle(note.color) : edgeDot(tone.edge)}
      />
    </button>
  );
  const unsaved = view.save === "failed" && (
    <span className="note-unsaved">{t("notes.unsaved")}</span>
  );
  const desktop = writable && (
    <button
      type="button"
      className={
        wide
          ? "secondary-button hangar-desktop"
          : paper
            ? "secondary-button sheet-desktop"
            : "ghost-button"
      }
      aria-label={t("notes.toDesktop")}
      title={t("notes.toDesktopHint")}
      onClick={() => void area.toDesktop(note.id)}
    >
      <DesktopIcon size={wide ? 14 : 16} />
      <span className="ghost-label">{t("notes.toDesktop")}</span>
    </button>
  );
  const moreButton = (
    <button
      type="button"
      className="icon-button"
      aria-label={t("notes.more")}
      title={t("notes.more")}
      aria-haspopup="menu"
      aria-expanded={menu?.is === "more"}
      onClick={(event) => {
        toggle("more", event.currentTarget);
      }}
    >
      <MoreIcon />
    </button>
  );
  /** Where the note has no head of its own for the title, the lock comes with its word. */
  const kind = (
    <span className="note-crumb locked-crumb" title={t("locked.sticky")}>
      <LockIcon size={14} />
      <span>{t("locked.sticky")}</span>
    </span>
  );
  const rename = (className: string, typed: string) => (
    <Rename
      className={className}
      title={note.title}
      typed={typed}
      onType={setRenaming}
      onDone={(title) => {
        setRenaming(null);
        if (title !== null) void area.rename(note.id, title);
      }}
      onLeave={() => editor.current?.focus()}
    />
  );
  const title = (
    <button
      type="button"
      className="note-title"
      disabled={!writable}
      // Never the title itself: Windows draws a tooltip in a window of its own.
      title={writable ? t("notes.renameHint") : undefined}
      onClick={() => {
        setRenaming(note.title);
      }}
    >
      <span>{note.title}</span>
    </button>
  );

  return (
    <section
      className={`note-pane locked-note${wide ? " hangar-editor" : paper ? " paper-sheet" : ""}`}
      role={paper ? "dialog" : undefined}
      aria-modal={paper ? "true" : undefined}
      aria-label={note.title}
      style={layout === "hangarNarrow" ? edgeStyle(note.color, m.theme) : tinted.pane}
      data-tint={wide ? m.noteTint : undefined}
      onKeyDown={(event) => {
        if (event.defaultPrevented || endsComposition(event.nativeEvent)) return;
        if (event.key === "F2" && writable) {
          event.preventDefault();
          setRenaming((typed) => typed ?? note.title);
        } else if (event.key === "Escape" && m.focusMode) {
          // NotesArea.tsx leaves the focus mode; the note stays open.
          return;
        } else if (event.key === "Escape" && (paper || narrow)) {
          // Beside the list nothing closes; in the text Escape leaves only a sheet, as elsewhere.
          const target = event.target;
          if (!paper && target instanceof Element && target.closest(".cm-editor") !== null) return;
          event.preventDefault();
          void area.closeNote();
        } else if (paper) keepTabIn(event);
      }}
    >
      {wide ? (
        <div className="hangar-head" style={tinted.head}>
          <LockSign className="locked-sign" />
          {renaming !== null ? (
            rename("hangar-rename", renaming)
          ) : (
            <h2
              className="hangar-title"
              data-own={sharedTitleShown(note.title, firstTitle, UNTITLED_TITLES) ? "" : undefined}
            >
              {title}
            </h2>
          )}
          {progress.total > 0 && (
            <span className="hangar-progress">
              <TaskIcon size={14} />
              <Progress m={m} done={progress.done} total={progress.total} />
            </span>
          )}
          {color}
          {unsaved}
          {desktop}
          {moreButton}
          <span className="bar-divider" aria-hidden="true" />
          <LookSwitch m={m} />
          <FocusLeave m={m} />
        </div>
      ) : paper ? (
        <div className="sheet-head">
          {color}
          {kind}
          {unsaved}
          <LockNow area={area} />
          {desktop}
          {moreButton}
          {back}
          <FocusLeave m={m} />
        </div>
      ) : (
        <div className="note-bar">
          {back}
          {kind}
          {unsaved}
          {/* Beside the list, its strip has the button. */}
          {narrow && <LockNow area={area} />}
          {color}
          {desktop}
          {moreButton}
          {!narrow && (
            <>
              <span className="bar-divider" aria-hidden="true" />
              <span className="bar-end">
                <LookSwitch m={m} />
              </span>
            </>
          )}
          <FocusLeave m={m} />
        </div>
      )}
      {lines}
      {view.save === "failed" && (
        <div className="locked-note-line" role="alert">
          <p>{t("locked.saveFailed")}</p>
          {view.saveProblem !== null && <LockedProblem code={view.saveProblem} otherwise={null} />}
        </div>
      )}
      {note.freshness !== "current" && (
        <div className="locked-note-line">
          <p>{t(note.freshness === "older" ? "locked.older" : "locked.conflict")}</p>
          {placeWritable && (
            <button
              type="button"
              className="secondary-button"
              disabled={view.busy !== null}
              onClick={() => void area.accept()}
            >
              {t("locked.accept")}
            </button>
          )}
        </div>
      )}
      <div className="note-body" ref={followRoom}>
        <div className="note-page" ref={page}>
          {!wide &&
            (renaming !== null
              ? rename("note-rename", renaming)
              : sharedTitleShown(note.title, firstTitle, UNTITLED_TITLES) && (
                  <h2 className="note-heading">{title}</h2>
                ))}
          <LockedEditor
            className="note-editor"
            text={area.text}
            readOnly={!typing}
            lineNumbers={lineNumbers}
            editorRef={editor}
            cursor={cursor}
            outline={outline}
            onChange={onText}
            copy={(text) => area.copy(text)}
            onImageRefused={() => {
              area.imagesRefused();
            }}
          />
          <NoteOutline t={t} sections={editorSections(outline)} />
        </div>
      </div>
      <CursorFooter
        store={cursor}
        language={m.language}
        dictation={writable}
        lineNumbers={{
          on: lineNumbers,
          onToggle: () => {
            setLineNumbers(!lineNumbers);
          },
        }}
        // Calm, it stands on the pane's own surfaces; the sheet hands its color on either way.
        style={m.noteTint === "full" ? toneVariables(tone) : undefined}
      />
      {paper && <div className="notice-float sheet-notice">{m.noticeSlot}</div>}
      {/* Beside the note, which is a container and would hold the menu inside itself. */}
      {menu !== null &&
        createPortal(
          <PopupMenu
            items={menu.is === "color" ? colors : more}
            label={t(menu.is === "color" ? "notes.color" : "notes.more")}
            anchor={menu.at}
            onClose={() => {
              setMenu(null);
            }}
          />,
          document.body,
        )}
    </section>
  );
}

function Rename(props: {
  className: string;
  title: string;
  /** What the field holds; kept by the note, since the field changes with the columns. */
  typed: string;
  onType: (typed: string) => void;
  /** The new title, or `null` when it stays as it was. */
  onDone: (title: string | null) => void;
  /** After a key: the focus goes back into the text. */
  onLeave: () => void;
}) {
  const t = useT();
  const { className, title, typed, onType, onDone, onLeave } = props;
  // The field's own blur comes after its answer.
  const done = useRef(false);
  const finish = (text: string | null) => {
    if (done.current) return;
    done.current = true;
    const next = text?.trim() ?? "";
    onDone(next === "" || next === title ? null : next);
  };
  return (
    <input
      className={className}
      aria-label={t("notes.newTitle")}
      value={typed}
      onChange={(event) => {
        onType(event.currentTarget.value);
      }}
      maxLength={200}
      autoFocus
      {...SECRET_FIELD}
      onFocus={(event) => {
        const { value } = event.currentTarget;
        // All of it at first, and the end of what was typed when other columns took the field over.
        if (value === title) event.currentTarget.select();
        else event.currentTarget.setSelectionRange(value.length, value.length);
      }}
      onKeyDown={(event) => {
        if (endsComposition(event.nativeEvent)) return;
        if (event.key !== "Enter" && event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        finish(event.key === "Enter" ? event.currentTarget.value : null);
        onLeave();
      }}
      onBlur={(event) => {
        finish(event.currentTarget.value);
      }}
    />
  );
}

function Colors({
  chosen,
  m,
  onPick,
}: {
  chosen: NoteColor;
  m: LockedHost;
  onPick: (color: NoteColor) => void;
}) {
  const t = useT();
  return (
    <div className="menu-colors">
      <p className="menu-heading" aria-hidden="true">
        {t("notes.color")}
      </p>
      <div className="menu-swatches" role="group" aria-label={t("notes.color")}>
        {paletteColors(m.ownColors, [chosen]).map((color) => {
          const name = colorName(color, m.colorNames, t);
          const on = color === chosen;
          return (
            <button
              key={color}
              type="button"
              role="menuitemradio"
              aria-checked={on}
              className={on ? "menu-swatch on" : "menu-swatch"}
              title={name}
              aria-label={name}
              onClick={() => {
                onPick(color);
              }}
            >
              <span className="swatch-dot" style={dotStyle(color)}>
                {on && <CheckIcon size={12} />}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}

/** What was deleted, on a page of its own (LockedPage.tsx). */
export function LockedTrash({ area, view, m }: Props) {
  const t = useT();
  const { panel } = view;
  const rows = panel === null || panel === "versions" ? null : panel.rows;
  const writable = writableHere(view.status);
  if (rows === null) return <p className="locked-wait muted">{t("note.loading")}</p>;
  return (
    <div className="list-wrap single-wrap">
      {rows.length === 0 && (
        <div className="notes-empty">
          <p>{t("notes.trashEmpty")}</p>
        </div>
      )}
      <ul className="trash-list">
        {rows.map((row) => {
          const edge: Record<string, string> = {
            "--note-edge": noteTone(row.color, m.theme).edge,
          };
          return (
            <li key={row.id} className="trash-row locked-trash-row" style={edge}>
              <span className="trash-text">
                <span className="note-row-title">{row.title}</span>
                <span className="note-row-meta">
                  {row.moved
                    ? t("locked.trashMoved")
                    : t("notes.deletedAgo", {
                        time: relativeTime(row.deletedAt, m.now, m.language),
                      })}
                </span>
              </span>
              {writable && (
                <span className="locked-row">
                  <button
                    type="button"
                    className="secondary-button"
                    aria-label={t("notes.restoreNamed", { title: row.title })}
                    disabled={view.busy !== null}
                    onClick={() => void area.restore(row.id)}
                  >
                    {t("notes.restore")}
                  </button>
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={view.busy !== null}
                    onClick={() => {
                      area.ask({ is: "purge", id: row.id, title: row.title });
                    }}
                  >
                    {t("locked.purge")}
                  </button>
                </span>
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
