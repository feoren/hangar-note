// Parts every look of the notes area shares (ADR 0004): the search, the messages above the list, a
// list row with its menu, the open note as a page, the note on the desktop, the held draft and
// the footer's save state. They render what useNotesArea.tsx offers and hold no logic of their own.

import { TaskBoard } from "./TaskBoardView";
import { ChatButton, NoteChat } from "./NoteChat";
import { memo, useCallback, useId, useLayoutEffect, useRef, useState } from "react";

import { LayoutGlyph } from "./LayoutGlyph";
import { rowCategories, rowDots } from "./categories";
import {
  noteTone,
  rowToneVariables,
  swatchVariables,
  toneVariables,
  type NoteColor,
  type Theme,
} from "./colors";
import { CursorFooter } from "./CursorFooter";
import { useNoteSynced } from "./driveSync";
import { relativeTime } from "./format";
import {
  ArchiveIcon,
  BranchIcon,
  CalendarIcon,
  CheckIcon,
  ChevronDownIcon,
  CloseIcon,
  CloudCheckIcon,
  DesktopHiddenIcon,
  ImageTextIcon,
  InboxIcon,
  DesktopIcon,
  EyeIcon,
  LockIcon,
  MergeIcon,
  PaletteIcon,
  PinIcon,
  PlusIcon,
  SearchIcon,
  SendIcon,
  TagIcon,
  TrashIcon,
} from "./icons";
import { FilterSuggestionList } from "./FilterSuggestions";
import { fillFiles } from "./fileCardView";
import { openFile } from "./noteFiles";
import { fillImages } from "./noteImageView";
import { noteKey } from "./notes";
import { NoteOutline } from "./NoteOutline";
import { MAX_SEARCH_CHARS } from "./quickSearch";
import { SaveSearchButton, SaveSearchForm } from "./SaveSearch";
import { SharedGroup } from "./SharedGroup";
import { useFilterSuggestions } from "./useFilterSuggestions";
import { SnoozeMark } from "./SnoozeMark";
import { PLATFORM, type NotesModel, type Row } from "./useNotesArea";
import { endsComposition } from "./shortcuts";
import { SymbolMark } from "./symbolIcons";
import { NotePicture } from "./NotePicture";

/** The note's color as a thin edge (a row, the top of the open note, a card's strip). */
export function edgeStyle(color: NoteColor, theme: Theme): Record<string, string> {
  return { "--note-edge": noteTone(color, theme).edge };
}

export function SearchField({ m, placeholder }: { m: NotesModel; placeholder?: string }) {
  const { t, query } = m;
  const suggestions = useFilterSuggestions(query, m.setQuery, m.filterNames);
  const helpId = `${suggestions.listId}-help`;
  const saved = m.savedSearches;
  return (
    <div className="search-wrap">
      <label className="search">
        <SearchIcon />
        <SearchInput
          attach={m.attachSearch}
          type="search"
          role="combobox"
          aria-expanded={suggestions.words.length > 0}
          aria-controls={suggestions.words.length > 0 ? suggestions.listId : undefined}
          aria-activedescendant={suggestions.activeId}
          aria-autocomplete="list"
          value={query}
          placeholder={placeholder ?? t("notes.searchShort")}
          aria-label={t("notes.search")}
          // The filters (ADR 0025): told once the pointer rests on the field, and to a screen
          // reader through the description.
          title={t("search.filtersTip")}
          aria-describedby={helpId}
          maxLength={MAX_SEARCH_CHARS}
          onChange={(event) => {
            // A search is one line: a pasted tab or line separator would not be saved.
            m.setQuery(event.currentTarget.value.replace(/[\p{Cc}\u2028\u2029]/gu, " "));
          }}
          onKeyDown={(event) => {
            if (endsComposition(event.nativeEvent)) return;
            if (suggestions.onKeyDown(event)) return;
            if (event.key === "Escape" && query !== "") {
              event.preventDefault();
              m.setQuery("");
            } else if (event.key === "ArrowDown") {
              event.preventDefault();
              m.moveRowFocus(-1, 1);
            }
          }}
        />
        {query.trim() !== "" && <SaveSearchButton m={m} />}
        {query !== "" && (
          <button
            type="button"
            className="icon-button search-clear"
            aria-label={t("notes.searchClear")}
            title={t("notes.searchClear")}
            onClick={() => {
              m.setQuery("");
              m.focusSearch();
            }}
          >
            <CloseIcon size={12} />
          </button>
        )}
      </label>
      <span id={helpId} className="sr-only">
        {t("search.filtersTip")}
      </span>
      {saved.naming !== null && saved.naming === query.trim() ? (
        <SaveSearchForm m={m} />
      ) : (
        <FilterSuggestionList s={suggestions} t={t} className="filter-suggestions" />
      )}
    </div>
  );
}

/** What the list says instead of rows: a failed load, no hits, nothing here, no color matches. */
export function ListMessages({ m }: { m: NotesModel }) {
  const { t, searching, shownHits, allRows, visible, list, listFailed } = m;
  return (
    <>
      {listFailed && !searching && (
        <div className="notes-empty" role="alert">
          <p>{t("notes.loadFailed")}</p>
          <button type="button" className="secondary-button" onClick={m.reloadAll}>
            {t("notes.retry")}
          </button>
        </div>
      )}
      {searching &&
        shownHits !== null &&
        allRows.length === 0 &&
        m.sharedVisibleHits.length === 0 && (
          <div className="notes-empty">
            <p>
              {t(m.searchFiltered ? "notes.noFilterHits" : "notes.noHits", {
                query: m.query.trim(),
              })}
            </p>
            <button
              type="button"
              className="secondary-button"
              onClick={() => {
                m.setQuery("");
                m.focusSearch();
              }}
            >
              {t("notes.searchClear")}
            </button>
          </div>
        )}
      {searching && m.tasksCut && (
        <p className="notes-message" role="status">
          {t("search.tasksCut")}
        </p>
      )}
      {/* An empty area while others hold notes: one sentence and the way to start one here. */}
      {!searching && !listFailed && list !== null && allRows.length === 0 && (
        <div className="notes-empty">
          <p>{m.allAway ? t("later.allAway") : emptyAreaText(m)}</p>
          {m.canCreate && (
            <button type="button" className="secondary-button" onClick={m.newNote}>
              <PlusIcon size={14} />
              {t("notes.new")}
            </button>
          )}
        </div>
      )}
      {allRows.length > 0 &&
        visible.length === 0 &&
        m.sharedVisibleRows.length === 0 &&
        m.sharedVisibleHits.length === 0 && (
          <div className="notes-empty">
            {m.chosenCategories.size === 0 ? (
              <>
                <p>{t("notes.noColorMatches")}</p>
                <button type="button" className="secondary-button" onClick={m.clearColors}>
                  {t("notes.colorFilterClear")}
                </button>
              </>
            ) : (
              <>
                <p>{t("notes.noFilterMatches")}</p>
                <button type="button" className="secondary-button" onClick={m.clearFilters}>
                  {t("nav.colorsClear")}
                </button>
              </>
            )}
          </div>
        )}
    </>
  );
}

/**
 * The one sentence of an empty level: "No private notes yet.", "No notes in shop yet.", or, in
 * the "Project" level while there is no project at all, how one gets there.
 */
export function emptyAreaText(m: NotesModel): string {
  switch (m.shownScope.kind) {
    case "all":
      return m.t("notes.emptyLead");
    case "general":
      return m.t("level.emptyPrivate");
    case "project":
      return m.project === null
        ? m.t("level.noProject")
        : m.t("notes.emptyProject", { folder: m.shownScopeLabel });
    case "team":
      return m.t("team.empty");
  }
}

/**
 * The top of the notes, inside the list itself (no bar across the window): the search, the small
 * "Read only" chip while the notes cannot be written, "Today" as a calendar (ADR 0015), in a
 * project whose folder has a branch checked out the branch's note (ADR 0027), and "New
 * note" as a "+" with a small arrow beside it for a template; the "+" itself stays one click
 * without a question. The area's name is the page's heading for screen readers; on screen the
 * sidebar marks it.
 */
export function ListTop({
  m,
  className,
  end,
}: {
  m: NotesModel;
  className?: string;
  /** What closes the row at its right end (the look switch, where the list is the top row). */
  end?: React.ReactNode;
}) {
  const { t, emptyMode } = m;
  return (
    <div
      className={
        className === undefined ? "list-top area-heading" : `list-top area-heading ${className}`
      }
    >
      <h1 className="sr-only">{m.shownScopeLabel}</h1>
      {/* The count of selected notes, told whenever it changes (ADR 0033). */}
      <span className="sr-only" role="status">
        {m.selection.announce}
      </span>
      {/* How far a longer action on them is, told at the start and at each quarter. */}
      <span className="sr-only" role="status">
        {m.selection.progressAnnounce}
      </span>
      {!emptyMode && <SearchField m={m} placeholder={t("notes.search")} />}
      <ReadOnlyChip m={m} />
      {!emptyMode && (
        <button
          type="button"
          className="icon-button list-today"
          data-focus-id="today"
          aria-label={t("tray.today")}
          title={t("today.hint", { date: m.todayLabel })}
          onClick={m.openToday}
        >
          <CalendarIcon size={16} />
        </button>
      )}
      {!emptyMode && m.level === "project" && m.branchLabel !== null && (
        <button
          type="button"
          className="icon-button list-branch"
          data-focus-id="branch"
          aria-label={t("branch.open")}
          title={t("branch.hint", { branch: m.branchLabel })}
          onClick={m.openBranch}
        >
          <BranchIcon size={16} />
        </button>
      )}
      {!emptyMode && (
        <span className="list-new-group">
          <button
            type="button"
            className="primary-button list-new"
            data-focus-id="new"
            aria-label={t("notes.new")}
            title={`${t("notes.new")} (${m.quickKeys})`}
            disabled={!m.canCreate}
            onClick={m.newNote}
          >
            <PlusIcon size={16} />
          </button>
          <button
            type="button"
            className="primary-button list-new-more"
            aria-label={t("templates.newFrom")}
            title={t("templates.newFrom")}
            aria-haspopup="menu"
            aria-expanded={m.menuOpen("newFrom")}
            disabled={!m.canCreate}
            onClick={(event) => {
              m.toggleMenu("newFrom", event);
            }}
          >
            <ChevronDownIcon size={12} />
          </button>
        </span>
      )}
      {end !== undefined && <span className="list-top-end">{end}</span>}
    </div>
  );
}

/**
 * "Read only", small and quiet, beside the heading. Its sentence says why: as the tooltip, as its
 * description for screen readers, and on a click or Enter in a small bubble below it (touch and
 * keyboard have no tooltip). Escape or leaving it closes the bubble.
 */
export function ReadOnlyChip({ m }: { m: NotesModel }) {
  const [open, setOpen] = useState(false);
  const id = useId();
  if (m.readOnlyReason === null) return null;
  const reason = m.t(m.readOnlyReason);
  return (
    <span className="ro-chip-wrap">
      <button
        type="button"
        className="ro-chip"
        aria-label={m.t("notes.readOnlyChip")}
        title={reason}
        aria-expanded={open}
        aria-describedby={id}
        onClick={() => {
          setOpen((shown) => !shown);
        }}
        onBlur={() => {
          setOpen(false);
        }}
        onKeyDown={(event) => {
          if (event.key === "Escape" && open) {
            event.preventDefault();
            event.stopPropagation();
            setOpen(false);
          }
        }}
      >
        <LockIcon size={12} />
        {/* Hidden on a narrow list top (styles.css), so the button carries the name itself. */}
        <span className="ro-chip-text">{m.t("notes.readOnlyChip")}</span>
      </button>
      <span id={id} className={open ? "ro-reason open" : "ro-reason"} role="note">
        {reason}
      </span>
    </span>
  );
}

/** Progress of a checklist ("2/5"), named in full for screen readers. */
export function Progress({
  m,
  done,
  total,
}: {
  m: Pick<NotesModel, "progressText">;
  done: number;
  total: number;
}) {
  const text = m.progressText({ done, total });
  // A full bar and an open one differ by shape too: a finished list shows a check mark instead.
  const complete = done === total;
  const bar: Record<string, string> = { "--done": `${String(Math.round((done / total) * 100))}%` };
  return (
    <span className={complete ? "note-progress complete" : "note-progress"} title={text}>
      {complete ? (
        <CheckIcon size={12} />
      ) : (
        <span className="note-progress-bar" style={bar} aria-hidden="true" />
      )}
      <span aria-hidden="true">
        {done}/{total}
      </span>
      <span className="sr-only">{text}</span>
    </span>
  );
}

/**
 * The marks of a row or a card: on the desktop, the project (in All, unless the row names it in
 * its second line), progress, time.
 */
export function RowMeta({
  m,
  row,
  project = true,
  selectedText = true,
}: {
  m: NotesModel;
  row: Row;
  project?: boolean;
  /**
   * Whether the selection's mark also says "Selected" to a screen reader. A card's marks sit
   * outside its button, which says it itself (PaperLayout), so they show only the check mark.
   */
  selectedText?: boolean;
}) {
  const { t } = m;
  const progress = row.progress !== null && row.progress.total > 0 ? row.progress : null;
  const time = row.updatedAt === null ? "" : relativeTime(row.updatedAt, m.now, m.language);
  const placement = m.side.placementOf(row);
  return (
    <>
      {placement !== null && <LayoutGlyph placement={placement} />}
      {m.selection.isSelected(row) && (
        <span className="note-row-mark note-row-selected" title={t("selection.selected")}>
          <CheckIcon size={14} />
          {selectedText && <span className="sr-only">{t("selection.selected")}</span>}
        </span>
      )}
      {row.pinned && (
        <span className="note-row-mark note-row-pin" title={t("pin.pinned")}>
          <PinIcon size={14} />
          <span className="sr-only">{t("pin.pinned")}</span>
        </span>
      )}
      {row.inbox === true && (
        <span className="note-row-mark" title={t("inbox.mark")}>
          <InboxIcon size={14} />
          <span className="sr-only">{t("inbox.mark")}</span>
        </span>
      )}
      {row.archived && (
        <span className="note-row-mark" title={t("archive.mark")}>
          <ArchiveIcon size={14} />
          <span className="sr-only">{t("archive.mark")}</span>
        </span>
      )}
      <SnoozeMark t={t} language={m.language} now={m.now} snooze={row.snooze} />
      {row.fromImage === true && (
        <span className="note-row-mark" title={t("imageText.found")}>
          <ImageTextIcon size={14} />
          <span className="sr-only">{t("imageText.found")}</span>
        </span>
      )}
      {row.onDesktop && (
        <DesktopMark t={t} hidden={m.rowHidden(row)} program={m.rowHiddenBy(row)} />
      )}
      {project && m.showProject && (
        <span className="note-row-project" title={row.folder.path ?? undefined}>
          {m.projectLabel(row.folder)}
        </span>
      )}
      {progress !== null && <Progress m={m} done={progress.done} total={progress.total} />}
      <CategoryDots m={m} row={row} />
      {m.rowWaiting(row) && (
        <span className="note-row-hangar" title={t("hangar.waiting")}>
          <SendIcon size={14} />
          <span className="sr-only">{t("hangar.waiting")}</span>
        </span>
      )}
      <SyncedMark m={m} row={row} />
      {time !== "" && <span className="note-row-time">{time}</span>}
    </>
  );
}

/**
 * "On the desktop" as a row's small mark; faded and named so while its project hides the sticky
 * note (ADR 0028).
 */
function DesktopMark({
  t,
  hidden,
  program,
}: {
  t: NotesModel["t"];
  hidden: boolean;
  /** The program it is pinned to, when that hides it (ADR 0052). */
  program: string | null;
}) {
  const label =
    program === null
      ? t(hidden ? "notes.onDesktopHidden" : "notes.onDesktop")
      : t("program.hidden", { name: program });
  return (
    <span className={hidden ? "note-row-mark note-row-hidden" : "note-row-mark"} title={label}>
      {hidden ? <DesktopHiddenIcon size={14} /> : <DesktopIcon size={14} />}
      <span className="sr-only">{label}</span>
    </span>
  );
}

/**
 * A row's categories, quiet: up to three small dots in their colors and "+n" for more, named in
 * full in the tooltip and for screen readers (ADR 0011). Nothing for a note without one.
 */
function CategoryDots({ m, row }: { m: NotesModel; row: Row }) {
  const shown = rowCategories(row, m.categories);
  if (shown.length === 0) return null;
  const { dots, more } = rowDots(shown);
  const names = m.t("categories.of", { names: shown.map((category) => category.name).join(", ") });
  return (
    <span className="note-row-cats" title={names}>
      {dots.map((category) => (
        <span
          key={category.id}
          className="note-row-cat"
          style={swatchVariables(category.color, m.theme)}
          aria-hidden="true"
        />
      ))}
      {more > 0 && (
        <span className="note-row-cat-more" aria-hidden="true">
          +{more}
        </span>
      )}
      <span className="sr-only">{names}</span>
    </span>
  );
}

/**
 * A quiet cloud with a tick on a note that Hangar Drive keeps on your server; nothing on any other
 * note or while the sync is not active. Before the time, so the times stay in one column.
 */
function SyncedMark({ m, row }: { m: NotesModel; row: Row }) {
  const synced = useNoteSynced(row.folderKey, row.id);
  if (!synced) return null;
  const label = m.t("drive.synced");
  return (
    <span className="note-row-synced" title={label}>
      <CloudCheckIcon size={14} />
      <span className="sr-only">{label}</span>
    </span>
  );
}

interface RowProps {
  m: NotesModel;
  row: Row;
  index: number;
  tools: boolean;
  /** The group heading above the row, told with its name (ADR 0061). */
  describedBy?: string | undefined;
}

/**
 * One row of the list. The model is a new object on every change in the notes area, so the row is
 * drawn again only when something it shows differs; its handlers read the latest model when the
 * event happens. Whatever `RowView` shows of the model belongs into `seen`.
 */
export function NoteRowItem(props: RowProps) {
  const { m, row, tools, describedBy } = props;
  const latest = useRef(props);
  useLayoutEffect(() => {
    latest.current = props;
  });
  const key = noteKey(row);
  const register = useCallback(
    (element: HTMLElement | null) => {
      latest.current.m.registerRow(key)(element);
    },
    [key],
  );
  const placement = m.side.placementOf(row);
  const seen = [
    row,
    tools,
    describedBy,
    key === m.activeKey,
    key === m.rovingKey,
    m.selection.isSelected(row),
    m.t,
    m.language,
    m.theme,
    m.writable,
    m.listLines,
    m.listPictures,
    m.showProject,
    m.categories,
    m.showProject ? m.projectLabel(row.folder) : "",
    row.updatedAt === null ? "" : relativeTime(row.updatedAt, m.now, m.language),
    m.rowHidden(row),
    m.rowHiddenBy(row),
    m.rowWaiting(row),
    tools && m.menuOpen("rowColor", row),
    placement?.layout,
    placement?.zone,
    placement?.ratios,
  ];
  return <RowView {...props} seen={seen} latest={latest} register={register} />;
}

/**
 * Only the current row is a Tab stop (roving tab index); arrows move it. `tools`: color, pin
 * (ADR 0015), on the desktop and delete on hover and keyboard focus (hangar's narrow layout); the
 * dense list of hangar's two columns leaves them to the context menu and the keys.
 */
const RowView = memo(
  function RowView({
    m,
    row,
    tools,
    latest,
    register,
    describedBy,
  }: RowProps & {
    seen: readonly unknown[];
    latest: { readonly current: RowProps };
    register: (element: HTMLElement | null) => void;
  }) {
    const { t, writable } = m;
    const key = noteKey(row);
    const active = key === m.activeKey;
    const tabStop = key === m.rovingKey ? 0 : -1;
    const selected = m.selection.isSelected(row);
    // Two lines run the text on in one; three show its first two lines as they are.
    const [first = "", second = ""] = row.lines;
    const below = m.listLines === 3 ? first : row.excerpt;
    const pictured = m.listPictures && row.picture !== undefined;
    return (
      <li
        className={[
          "note-item",
          ...(active ? ["active"] : []),
          ...(selected ? ["selected"] : []),
        ].join(" ")}
        style={rowToneVariables(noteTone(row.color, m.theme))}
        onContextMenu={(event) => {
          latest.current.m.onRowContextMenu(row, event);
        }}
        onPointerDown={(event) => {
          latest.current.m.rowDragProps(row).onPointerDown(event);
        }}
      >
        <button
          type="button"
          className={[
            "note-row",
            ...(active ? ["active"] : []),
            ...(m.listLines === 1 ? ["one-line"] : []),
            ...(pictured ? ["has-picture"] : []),
          ].join(" ")}
          aria-current={active ? "true" : undefined}
          aria-describedby={describedBy}
          tabIndex={tabStop}
          ref={register}
          title={row.folder.path ?? t("notes.general")}
          onFocus={() => {
            latest.current.m.setFocusKey(key);
          }}
          onClick={(event) => {
            latest.current.m.onRowClick(row, event);
          }}
          onKeyDown={(event) => {
            latest.current.m.onRowKeyDown(row, latest.current.index, event);
          }}
          onKeyUp={(event) => {
            latest.current.m.selection.onKeyUp(event);
          }}
        >
          <span className="note-row-head">
            <span className="note-row-title">
              <SymbolMark symbol={row.symbol} />
              {row.title}
            </span>
            <span className="note-row-meta">
              <RowMeta m={m} row={row} project={false} />
            </span>
          </span>
          {/* In All, the second line starts with the project, small, so the title keeps its room. */}
          {m.listLines > 1 && (below !== "" || m.showProject) && (
            <span className="note-row-excerpt">
              {m.showProject && (
                <>
                  <span className="note-row-project" title={row.folder.path ?? undefined}>
                    {m.projectLabel(row.folder)}
                  </span>
                  {below !== "" && <span aria-hidden="true"> · </span>}
                </>
              )}
              {below}
            </span>
          )}
          {m.listLines === 3 && second !== "" && <span className="note-row-excerpt">{second}</span>}
          {pictured && <NotePicture note={row} className="note-picture" />}
        </button>
        {tools && (
          <div className="row-tools">
            <button
              type="button"
              className="icon-button"
              tabIndex={tabStop}
              aria-label={t("notes.color")}
              title={t("notes.color")}
              aria-haspopup="menu"
              aria-expanded={m.menuOpen("rowColor", row)}
              onClick={(event) => {
                latest.current.m.openRowColors(row, event.currentTarget);
              }}
            >
              <PaletteIcon />
            </button>
            {writable && (
              <button
                type="button"
                className={row.pinned ? "icon-button toggle on" : "icon-button toggle"}
                tabIndex={tabStop}
                aria-pressed={row.pinned}
                aria-label={t("pin.pin")}
                title={t(row.pinned ? "pin.unpin" : "pin.pin")}
                onClick={() => {
                  latest.current.m.setRowPinned(row, !row.pinned);
                }}
              >
                <PinIcon />
              </button>
            )}
            <button
              type="button"
              className="icon-button"
              tabIndex={tabStop}
              aria-label={t(row.onDesktop ? "notes.bringToFront" : "notes.toDesktop")}
              title={t(row.onDesktop ? "notes.bringToFront" : "notes.toDesktopHint")}
              onClick={() => {
                latest.current.m.rowToDesktop(row);
              }}
            >
              <DesktopIcon />
            </button>
            {writable && (
              <button
                type="button"
                className="icon-button"
                tabIndex={tabStop}
                aria-label={t("notes.delete")}
                title={`${t("notes.delete")} (${t("key.delete")})`}
                onClick={() => void latest.current.m.deleteByClick(row, row.title)}
              >
                <TrashIcon />
              </button>
            )}
          </div>
        )}
      </li>
    );
  },
  (before, after) => before.seen.every((value, at) => Object.is(value, after.seen[at])),
);

/**
 * The bar of the selection (ADR 0033), from two selected notes on: the count and the actions on all
 * of them, at the foot of the list so the rows above it never move when it appears. While the
 * notes are read only it keeps the count and "Clear selection" and offers nothing to change.
 */
export function SelectionBar({ m }: { m: NotesModel }) {
  const { t } = m;
  const selection = m.selection;
  const bar = useBarSpace(selection.barShown);
  if (!selection.barShown) return null;
  const actions = m.writable;
  return (
    <div ref={bar} className="selection-bar" role="group" aria-label={t("selection.bar")}>
      <span className="selection-count">{selection.progress ?? selection.announce}</span>
      <span className="selection-actions">
        {actions && (
          <>
            <button
              type="button"
              className="icon-button"
              aria-label={t("notes.color")}
              title={t("notes.color")}
              aria-haspopup="menu"
              aria-expanded={m.menuOpen("selectionColor")}
              onClick={(event) => {
                m.toggleMenu("selectionColor", event);
              }}
            >
              <PaletteIcon />
            </button>
            {m.categories.length > 0 && (
              <button
                type="button"
                className="icon-button"
                aria-label={t("categories.heading")}
                title={t("categories.heading")}
                aria-haspopup="menu"
                aria-expanded={m.menuOpen("selectionCategories")}
                onClick={(event) => {
                  m.toggleMenu("selectionCategories", event);
                }}
              >
                <TagIcon />
              </button>
            )}
            <button
              type="button"
              className={selection.pinned ? "icon-button toggle on" : "icon-button toggle"}
              aria-pressed={selection.pinned}
              aria-label={t("pin.pin")}
              title={t(selection.pinned ? "pin.unpin" : "pin.pin")}
              onClick={selection.pin}
            >
              <PinIcon />
            </button>
            <button
              type="button"
              className="icon-button"
              aria-label={t("restructure.mergeItem")}
              title={t("restructure.mergeItem")}
              onClick={selection.merge}
            >
              <MergeIcon />
            </button>
            {selection.canArchive && (
              <button
                type="button"
                className="icon-button"
                aria-label={t("archive.move")}
                title={t("archive.move")}
                onClick={selection.archive}
              >
                <ArchiveIcon />
              </button>
            )}
            <button
              type="button"
              className="icon-button"
              aria-label={t("selection.delete")}
              title={`${t("selection.delete")} (${t("key.delete")})`}
              onClick={selection.remove}
            >
              <TrashIcon />
            </button>
            <span className="bar-divider" aria-hidden="true" />
          </>
        )}
        <button
          type="button"
          className="icon-button"
          aria-label={t("selection.clear")}
          title={`${t("selection.clear")} (${t("key.escape")})`}
          onClick={selection.clear}
        >
          <CloseIcon />
        </button>
      </span>
    </div>
  );
}

/**
 * How far the selection bar reaches up from the foot of the notes, as `--selection-bar-space` on
 * `.shell-main`: a toast floats above it. Measured, because the bar wraps into two lines on a
 * narrow list; kept in step while the bar or the notes change size, removed with the bar.
 */
function useBarSpace(shown: boolean) {
  const bar = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = bar.current;
    const main = element?.closest<HTMLElement>(".shell-main");
    if (!shown || !element || !main) return;
    const measure = () => {
      const space = main.getBoundingClientRect().bottom - element.getBoundingClientRect().top;
      main.style.setProperty("--selection-bar-space", `${String(Math.max(0, Math.ceil(space)))}px`);
    };
    measure();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(element);
    observer?.observe(main);
    return () => {
      observer?.disconnect();
      main.style.removeProperty("--selection-bar-space");
    };
  }, [shown]);
  return bar;
}

/** The field that renames the open note (F2, "Rename", a click on the title). */
export function RenameField({ m, className }: { m: NotesModel; className: string }) {
  const { t, note } = m;
  if (note === null) return null;
  return (
    <input
      className={className}
      aria-label={t("notes.newTitle")}
      defaultValue={note.title}
      maxLength={200}
      autoFocus
      onFocus={(event) => {
        event.currentTarget.select();
      }}
      onKeyDown={(event) => {
        if (endsComposition(event.nativeEvent)) return;
        if (event.key === "Enter") {
          event.preventDefault();
          void m.commitRename(event.currentTarget.value).then(m.focusEditor);
        } else if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          m.setRenaming(false);
          m.focusEditor();
        }
      }}
      onBlur={(event) => {
        void m.commitRename(event.currentTarget.value);
      }}
    />
  );
}

/**
 * The open note as a page: its title (left out where it would repeat the first line), then the
 * preview or the editor. `heading: false` for a look that names the note in its header instead.
 */
export function NotePage({ m, heading = true }: { m: NotesModel; heading?: boolean }) {
  const { t, note, writable, previewHtml, previewImages, imageWords } = m;
  const previewRef = useRef<HTMLDivElement>(null);
  // The preview's image slots (ADR 0038) are filled before it is painted, again after each render
  // of the Markdown, which replaces them.
  useLayoutEffect(() => {
    const root = previewRef.current;
    if (root === null || previewHtml === null || previewImages === null) return;
    fillImages(root, previewImages, imageWords);
  }, [previewHtml, previewImages, imageWords, m.previewShown]);
  // The same for the attached files (ADR 0065).
  const { previewFiles, fileWords, fail, refuseFile } = m;
  useLayoutEffect(() => {
    const root = previewRef.current;
    if (root === null || previewHtml === null || previewFiles === null) return;
    void fillFiles(root, previewFiles, fileWords, {
      open: (path) => {
        openFile(previewFiles, path, refuseFile, fail);
      },
    });
  }, [previewHtml, previewFiles, fileWords, fail, refuseFile, m.previewShown]);
  return (
    <div className="note-page">
      {note !== null && heading && m.renaming && <RenameField m={m} className="note-rename" />}
      {note !== null && heading && !m.renaming && m.titleShown && (
        <h2 className="note-heading">
          <button
            type="button"
            className="note-title"
            disabled={note.id === null || note.onDesktop || !writable}
            title={note.id === null ? undefined : `${m.shownTitle}\n${t("notes.renameHint")}`}
            onClick={() => {
              m.setRenaming(true);
            }}
          >
            <span>
              <SymbolMark symbol={note.symbol} size={18} />
              {m.shownTitle}
            </span>
          </button>
        </h2>
      )}
      {/* A board per note and pane: what is typed on one never shows on another (ADR 0077). */}
      {m.taskBoard !== null && note?.id != null && (
        <TaskBoard
          key={`${String(m.paneIndex)}:${noteKey({ folder: note.folder, id: note.id })}`}
          {...m.taskBoard}
        />
      )}
      {m.previewShown && (
        <div
          ref={previewRef}
          className="note-preview"
          role="region"
          tabIndex={0}
          aria-label={t("notes.previewOf", { title: m.shownTitle })}
          onClick={m.onPreviewClick}
          onKeyDown={m.onPreviewKeyDown}
          // Safe: markdownPreview.ts renders with html: false, without links or loaded
          // images; the only elements it adds are the task checkboxes, empty slots for the note's
          // own images (a checked address and the escaped alternative text), the spans of links to other notes,
          // whose titles it escapes, the marks of hidden characters in code (a fixed class and
          // the escaped name) and the code blocks' copy buttons (a fixed icon and the escaped
          // label).
          dangerouslySetInnerHTML={{ __html: previewHtml ?? "" }}
        />
      )}
      {/* An element per pane: in one taken over from another pane its editor would stay (ADR 0071). */}
      <EditorHost key={m.paneIndex} attach={m.attachEditorHost} hidden={m.preview} />
      <Backlinks m={m} />
      {note !== null && !note.onDesktop && m.sections !== null && (
        <NoteOutline t={t} sections={m.sections} />
      )}
    </div>
  );
}

/**
 * "Links to this note" under the open note's text (ADR 0024): the notes whose `[[...]]` name it,
 * each one click away; one from another project or level names it, small and quiet after the
 * title. Nothing at all while no note links here.
 */
function Backlinks({ m }: { m: NotesModel }) {
  const heading = useId();
  if (m.backlinks.length === 0) return null;
  return (
    <nav className="note-backlinks" aria-labelledby={heading}>
      <h3 id={heading} className="note-backlinks-heading">
        {m.t("links.backlinks")}
      </h3>
      <ul className="note-backlinks-list">
        {m.backlinks.map(({ note: found, place }) => (
          <li key={`${found.folderKey}/${found.id}`}>
            <button
              type="button"
              className="note-backlink"
              title={
                place === null
                  ? m.t("links.open", { title: found.title })
                  : `${m.t("links.open", { title: found.title })}\n${found.path ?? place}`
              }
              onClick={() => {
                m.openBacklink(found);
              }}
            >
              <span className="note-backlink-title">{found.title}</span>
              {place !== null && (
                <span className="note-backlink-place">
                  <span className="sr-only">, </span>
                  {place}
                </span>
              )}
            </button>
          </li>
        ))}
      </ul>
    </nav>
  );
}

/**
 * The status line under the open note, with the switch for the line numbers. It sits below the
 * scrolling page, so it stays in place while the text scrolls; a note on the desktop has none
 * here.
 */
export function NoteFooter({ m }: { m: NotesModel }) {
  const { note } = m;
  const synced = useNoteSynced(note?.folderKey ?? null, note?.id ?? null);
  if (note === null || note.onDesktop) return null;
  // Calm, both stand on the pane's own surfaces; paper's sheet hands its color on either way.
  const tone = m.noteTint === "full" ? toneVariables(noteTone(note.color, m.theme)) : undefined;
  return (
    <>
      <div className="note-chat-tone" style={tone}>
        <NoteChat
          key={note.id}
          host={m.chat.host}
          shared={false}
          offered={m.chat.offered}
          open={m.chat.open}
          hidden={m.chat.hidden}
          onOpenChange={m.chat.setOpen}
          keys={m.chat.keys}
        />
      </div>
      <CursorFooter
        store={m.cursor}
        language={m.language}
        position={!m.preview}
        dictation={!m.preview && m.writable}
        synced={synced}
        lineNumbers={
          // The preview has no numbers to switch.
          m.preview ? undefined : { on: m.lineNumbers, onToggle: m.toggleLineNumbers }
        }
        style={tone}
      />
    </>
  );
}

/** A note on the desktop is edited in its sticky note; here it says so, under its title. */
export function OnDesktopPanel({ m }: { m: NotesModel }) {
  const { t, note } = m;
  if (note?.onDesktop !== true) return null;
  return (
    <div className="on-desktop">
      <h2 className="on-desktop-heading">{m.shownTitle}</h2>
      {m.openHidden ? <DesktopHiddenIcon size={28} /> : <DesktopIcon size={28} />}
      <p className="on-desktop-title">
        {m.openHiddenBy !== null
          ? t("program.hidden", { name: m.openHiddenBy })
          : t(m.openHidden ? "notes.onDesktopHidden" : "notes.onDesktop")}
      </p>
      <p className="muted">
        {m.openHiddenBy !== null
          ? t("program.hiddenHint", { name: m.openHiddenBy })
          : t(m.openHidden ? "notes.hiddenByProjectHint" : "notes.onDesktopHint")}
      </p>
      <div className="on-desktop-actions">
        <button type="button" className="primary-button" onClick={m.bringToFront}>
          {t("notes.bringToFront")}
        </button>
        <button type="button" className="secondary-button" onClick={() => void m.backFromDesktop()}>
          {t("notes.backFromDesktop")}
        </button>
        {m.openHiddenBy !== null && (
          <button type="button" className="secondary-button" onClick={m.showAlways}>
            {t("program.always")}
          </button>
        )}
      </div>
    </div>
  );
}

/** A captured text that could not become a note waits in the draft, with a way to copy it. */
export function HeldPanel({ m }: { m: NotesModel }) {
  const { t } = m;
  if (!m.held || m.note?.id !== null) return null;
  return (
    <div className="note-held" role="status">
      <p>{t("notes.heldHint")}</p>
      <button type="button" className="secondary-button" onClick={() => void m.copyOpenText()}>
        {t("notes.copyMarkdown")}
      </button>
    </div>
  );
}

/** "Waiting in Hangar" beside the open note's title while Hangar holds it as a card. */
export function HangarWaitingMark({ m }: { m: NotesModel }) {
  if (!m.openWaiting) return null;
  return (
    <span className="note-hangar-waiting" role="status">
      <SendIcon size={14} />
      <span className="note-hangar-waiting-text">{m.t("hangar.waiting")}</span>
    </span>
  );
}

export function UnsavedMark({ m }: { m: NotesModel }) {
  if (m.openText === null || !m.unsaved) return null;
  return <span className="note-unsaved">{m.t("notes.unsaved")}</span>;
}

export function PreviewToggle({ m }: { m: NotesModel }) {
  const { t, openText, chat } = m;
  if (openText === null) return null;
  return (
    <>
      {chat.offered && <ChatButton open={chat.open && !chat.hidden} onToggle={chat.toggle} />}
      <button
        type="button"
        className={m.previewShown ? "icon-button toggle on" : "icon-button toggle"}
        aria-pressed={m.previewShown}
        aria-label={t("notes.preview")}
        title={t("notes.preview")}
        disabled={openText.id === null}
        onClick={m.togglePreview}
      >
        <EyeIcon />
      </button>
    </>
  );
}

/** "Ctrl+Shift+N starts a quick note", with the keys as keys. */
export function QuickHint({ m }: { m: NotesModel }) {
  const [before = "", after = ""] = m.t("notes.emptyHint").split("{keys}");
  const parts = PLATFORM === "mac" ? [m.quickKeys] : m.quickKeys.split("+");
  return (
    <p className="notes-empty-hint">
      {before}
      {parts.map((part, index) => (
        <span key={part}>
          {index > 0 && "+"}
          <kbd>{part}</kbd>
        </span>
      ))}
      {after}
    </p>
  );
}

/** Nothing written yet: one invitation to write, nothing else. `mark` draws the look's picture. */
export function Welcome({ m, mark }: { m: NotesModel; mark: React.ReactNode }) {
  const { t, writable } = m;
  return (
    <div className="notes-welcome">
      {mark}
      <h2>{t("notes.emptyTitle")}</h2>
      {(writable || m.shownScope.kind !== "all") && <p>{emptyAreaText(m)}</p>}
      {m.canCreate && (
        <>
          <button type="button" className="primary-button" data-focus-id="new" onClick={m.newNote}>
            <PlusIcon />
            {t("notes.new")}
          </button>
          <QuickHint m={m} />
          {/* Notes kept elsewhere so far come in as a folder of Markdown files (ADR 0029). */}
          <button type="button" className="link-button import-hint" onClick={m.openImport}>
            {t("import.hint")}
          </button>
        </>
      )}
      {/* A project without private notes yet can still hold shared ones (ADR 0021). */}
      <SharedGroup m={m} />
    </div>
  );
}

/** The element the editor lives in; it tells the notes area when it appears and goes. */
function EditorHost({
  attach,
  hidden,
}: {
  attach: (element: HTMLDivElement | null, gone?: HTMLElement) => void;
  hidden: boolean;
}) {
  const host = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = host.current;
    attach(element);
    return () => {
      if (element) attach(null, element);
    };
  }, [attach]);
  return <div className="note-editor" ref={host} hidden={hidden} />;
}

/** The search's input; it tells the notes area where it is, for the keys that focus it. */
function SearchInput({
  attach,
  ...props
}: {
  attach: (element: HTMLInputElement | null, gone?: HTMLElement) => void;
} & React.InputHTMLAttributes<HTMLInputElement>) {
  const input = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    const element = input.current;
    attach(element);
    return () => {
      if (element) attach(null, element);
    };
  }, [attach]);
  return <input ref={input} {...props} />;
}
