// The locked notes while they are open (ADR 0053): the list on the left, the note on the right, one
// at a time where the room is narrow. Everything beyond writing waits in the note's own menu.
// Nothing here can print, export, chat about or send a note, and no image goes into one.

import { useEffect, useRef, useState, type RefObject } from "react";

import {
  colorName,
  noteTone,
  paletteColors,
  rowToneVariables,
  type NoteColor,
  type Theme,
} from "./colors";
import { DictationButton } from "./DictationButton";
import type { NoteEditor } from "./editor";
import { relativeTime } from "./format";
import { UNTITLED_TITLES, useT, type Language } from "./i18n";
import {
  AlertIcon,
  BackIcon,
  CheckIcon,
  DesktopIcon,
  HistoryIcon,
  LockIcon,
  MoreIcon,
  PlusIcon,
  SearchIcon,
  CloseIcon,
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
import type { LockedRow, LockedTrashRow } from "./lockedNotes";
import { LockedProblem, useLine } from "./LockedNotices";
import { listLines } from "./lockedTexts";
import { PopupMenu, type MenuItem } from "./PopupMenu";
import { sharedTitleShown } from "./sharedNotes";
import { titleFromText } from "./notes";
import { useDictationTarget } from "./useDictation";
import { dotStyle } from "./useNotesArea";

export interface OpenLook {
  language: Language;
  now: number;
  theme: Theme;
  newColor: NoteColor;
  colorNames: Partial<Record<NoteColor, string>>;
  ownColors: Parameters<typeof paletteColors>[0];
}

interface Props {
  area: LockedArea;
  view: LockedView;
  look: OpenLook;
}

export function LockedOpen({ area, view, look }: Props) {
  const t = useT();
  const { opened, panel } = view;
  if (panel !== null && panel !== "versions") {
    return <TrashList area={area} view={view} rows={panel.rows} look={look} />;
  }
  return (
    <div className="locked-open" data-showing={opened === null ? "list" : "note"}>
      <List area={area} view={view} look={look} />
      {opened === null ? (
        <div className="note-placeholder locked-placeholder">
          {(view.list?.rows.length ?? 0) > 0 && (
            <p>{t(writableHere(view.status) ? "notes.pick" : "notes.pickReadOnly")}</p>
          )}
        </div>
      ) : (
        <Note key={opened.key} area={area} view={view} opened={opened} look={look} />
      )}
    </div>
  );
}

function List({ area, view, look }: Props) {
  const t = useT();
  const say = useLine(look.language);
  const field = useRef<HTMLInputElement>(null);
  const { list, hits, query, status, opened } = view;
  const writable = writableHere(status);
  const rows = (list?.rows ?? []).filter((row) => hits === null || hits.includes(row.id));
  const elsewhere = status === null ? 0 : notesElsewhere(status);
  const empty = list !== null && list.rows.length === 0;
  return (
    <section className="locked-list" aria-label={t("locked.title")} aria-busy={list === null}>
      <div className="locked-list-top">
        <label className="search">
          <SearchIcon />
          <input
            ref={field}
            type="search"
            value={query}
            placeholder={t("notes.searchShort")}
            aria-label={t("locked.search")}
            maxLength={200}
            autoComplete="off"
            autoCorrect="off"
            spellCheck={false}
            onChange={(event) => {
              area.search(event.currentTarget.value);
            }}
            onKeyDown={(event) => {
              if (event.key !== "Escape" || query === "") return;
              event.preventDefault();
              area.search("");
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
              <CloseIcon />
            </button>
          )}
        </label>
        {writable && (
          <button
            type="button"
            className="icon-button"
            aria-label={t("notes.new")}
            title={t("notes.new")}
            data-locked-focus={rows.length === 0 ? "" : undefined}
            disabled={view.busy !== null}
            onClick={() => void area.create(t("notes.untitled"), look.newColor)}
          >
            <PlusIcon />
          </button>
        )}
      </div>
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
      <div className="locked-rows">
        {empty && writable && <p className="shared-line muted">{t("locked.empty")}</p>}
        {!empty && hits !== null && rows.length === 0 && (
          <p className="shared-line muted" role="status">
            {t("notes.noHits", { query: query.trim() })}
          </p>
        )}
        <ul className="note-list">
          {rows.map((row, index) => (
            <Row
              key={row.id}
              row={row}
              first={index === 0}
              active={opened?.note.id === row.id}
              look={look}
              onOpen={() => void (row.onDesktop ? area.toDesktop(row.id) : area.open(row.id))}
            />
          ))}
        </ul>
        {list !== null &&
          listLines(list).map((line, index) => (
            <p key={index} className="shared-hints">
              {say(line)}
            </p>
          ))}
        {elsewhere > 0 && (
          <p className="shared-hints">{say({ plural: "locked.former", count: elsewhere })}</p>
        )}
      </div>
    </section>
  );
}

function Row(props: {
  row: LockedRow;
  first: boolean;
  active: boolean;
  look: OpenLook;
  onOpen: () => void;
}) {
  const t = useT();
  const { row, first, active, look, onOpen } = props;
  return (
    <li
      className={active ? "note-item active" : "note-item"}
      style={rowToneVariables(noteTone(row.color, look.theme))}
    >
      <button
        type="button"
        className="note-row locked-note-row"
        data-locked-focus={first ? "" : undefined}
        aria-current={active ? "true" : undefined}
        title={row.onDesktop ? t("notes.bringToFront") : undefined}
        onClick={onOpen}
      >
        <span className="note-row-head">
          <span className="note-row-title">{row.title}</span>
          <span className="note-row-meta">
            {row.freshness !== "current" && (
              <span className="locked-row-look">
                <AlertIcon size={14} />
                <span className="sr-only">{t("locked.rowLook")}</span>
              </span>
            )}
            {relativeTime(row.updated, look.now, look.language)}
          </span>
        </span>
        {row.onDesktop && <span className="note-row-excerpt">{t("notes.onDesktop")}</span>}
      </button>
    </li>
  );
}

function Note({ area, view, opened, look }: Props & { opened: LockedOpened }) {
  const t = useT();
  const { note } = opened;
  const editor = useRef<NoteEditor | null>(null);
  const host = useRef<HTMLDivElement>(null);
  const [firstTitle, setFirstTitle] = useState(() => titleFromText(note.text));
  const [renaming, setRenaming] = useState(false);
  const [menu, setMenu] = useState<HTMLElement | null>(null);
  const renameDone = useRef(false);
  const placeWritable = writableHere(view.status);
  const writable = placeWritable && note.freshness === "current";
  // The text alone: buttons that vanished for a moment would only flicker.
  const typing = writable && !view.closing;

  useEffect(() => {
    editor.current?.focus();
  }, []);
  useDictationTarget(() =>
    editor.current === null || !typing
      ? null
      : {
          insert: (text) => editor.current?.dictate(text) ?? false,
          anchor: () => host.current,
        },
  );

  const startRename = () => {
    renameDone.current = false;
    setRenaming(true);
  };
  const commitRename = (typed: string) => {
    if (renameDone.current) return;
    renameDone.current = true;
    setRenaming(false);
    const title = typed.trim();
    if (title !== "" && title !== note.title) void area.rename(note.id, title);
  };

  const items = (): MenuItem[] => [
    ...(writable
      ? [
          {
            type: "custom" as const,
            key: "colors",
            content: (
              <Colors
                chosen={note.color}
                look={look}
                onPick={(color) => {
                  setMenu(null);
                  void area.recolor(note.id, color);
                }}
              />
            ),
          },
          { type: "separator" as const, key: "sep-colors" },
          {
            type: "action" as const,
            key: "rename",
            label: t("notes.rename"),
            shortcut: "F2",
            run: startRename,
          },
        ]
      : []),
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
            key: "desktop",
            label: t("notes.toDesktop"),
            icon: <DesktopIcon size={14} />,
            run: () => void area.toDesktop(note.id),
          },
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

  return (
    <section
      className="note-pane shared-note locked-note"
      aria-label={note.title}
      onKeyDown={(event) => {
        if (event.key !== "F2" || !writable || event.defaultPrevented) return;
        event.preventDefault();
        startRename();
      }}
    >
      <div className="locked-note-bar">
        <button
          type="button"
          className="icon-button locked-back"
          aria-label={t("notes.backToList")}
          title={t("notes.backToList")}
          onClick={() => void area.closeNote()}
        >
          <BackIcon />
        </button>
        <span className="shared-page-gap" aria-hidden="true" />
        <span className="shared-save-state" role="status">
          {t(
            view.save === "failed"
              ? "notes.unsaved"
              : view.save === "saved"
                ? "notes.saved"
                : "notes.saving",
          )}
        </span>
        {writable && <DictationButton className="icon-button" />}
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
      </div>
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
      <div className="note-body">
        <div className="note-page" ref={host}>
          {renaming ? (
            <input
              className="note-rename"
              aria-label={t("notes.newTitle")}
              defaultValue={note.title}
              maxLength={200}
              autoFocus
              autoComplete="off"
              spellCheck={false}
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
            sharedTitleShown(note.title, firstTitle, UNTITLED_TITLES) && (
              <h2 className="note-heading">
                <button
                  type="button"
                  className="note-title"
                  disabled={!writable}
                  onClick={startRename}
                >
                  <span>{note.title}</span>
                </button>
              </h2>
            )
          )}
          <TextOf
            area={area}
            editor={editor}
            writable={typing}
            onText={(text) => {
              setFirstTitle(titleFromText(text));
            }}
          />
        </div>
      </div>
      {menu !== null && (
        <PopupMenu
          items={items}
          label={t("notes.more")}
          anchor={menu}
          onClose={() => {
            setMenu(null);
          }}
        />
      )}
    </section>
  );
}

function TextOf(props: {
  area: LockedArea;
  editor: RefObject<NoteEditor | null>;
  writable: boolean;
  onText: (text: string) => void;
}) {
  const { area, editor, writable, onText } = props;
  return (
    <LockedEditor
      className="note-editor"
      text={area.text}
      readOnly={!writable}
      lineNumbers
      editorRef={editor}
      onChange={(text) => {
        area.change(text);
        onText(text);
      }}
      copy={(text) => area.copy(text)}
      onImageRefused={() => {
        area.imagesRefused();
      }}
    />
  );
}

function Colors({
  chosen,
  look,
  onPick,
}: {
  chosen: NoteColor;
  look: OpenLook;
  onPick: (color: NoteColor) => void;
}) {
  const t = useT();
  return (
    <div className="menu-colors">
      <p className="menu-heading" aria-hidden="true">
        {t("notes.color")}
      </p>
      <div className="menu-swatches" role="group" aria-label={t("notes.color")}>
        {paletteColors(look.ownColors, [chosen]).map((color) => {
          const name = colorName(color, look.colorNames, t);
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

function TrashList({ area, view, rows, look }: Props & { rows: LockedTrashRow[] | null }) {
  const t = useT();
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
            "--note-edge": noteTone(row.color, look.theme).edge,
          };
          return (
            <li key={row.id} className="trash-row locked-trash-row" style={edge}>
              <span className="trash-text">
                <span className="note-row-title">{row.title}</span>
                <span className="note-row-meta">
                  {row.moved
                    ? t("locked.trashMoved")
                    : t("notes.deletedAgo", {
                        time: relativeTime(row.deletedAt, look.now, look.language),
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
