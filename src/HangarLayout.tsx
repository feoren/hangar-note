// Look "hangar" (direction C, ADR 0004): Hangar's own window. Beside the sidebar (Sidebar.tsx) two
// columns: the dense list with the search and "+" at its top; on the right the note in its color,
// its title and tools in a slim header that ends with the look switch (alone there while no note
// is open). No status bar across the window: notices float at the bottom (NotesArea.tsx), the keys
// live in the app menu's Help, and only the open note has its thin status line (NoteFooter) for the
// cursor and the length. The list's right edge can be dragged (`listResize`, NotesArea.tsx). Where
// the two columns do not fit, the window shows hangar's narrow layout instead
// (HangarNarrowLayout.tsx, looks.ts).

import { colorName, noteTone, openNoteVariables } from "./colors";
import { DesktopIcon, MoreIcon, PlusIcon, TaskIcon } from "./icons";
import { Intro } from "./Intro";
import { KeysList } from "./KeysDialog";
import { FocusLeave } from "./FocusLeave";
import { LookSwitch } from "./LookSwitch";
import {
  emptyAreaText,
  HeldPanel,
  ListMessages,
  ListTop,
  NoteFooter,
  NotePage,
  OnDesktopPanel,
  PreviewToggle,
  Progress,
  RenameField,
  SelectionBar,
  HangarWaitingMark,
  UnsavedMark,
} from "./NoteParts";
import { NoteList } from "./NoteList";
import { followRoom } from "./pageRoom";
import { SharedGroup } from "./SharedGroup";
import type { NotesModel } from "./useNotesArea";
import { SymbolMark } from "./symbolIcons";

/** The list, the column its edge sizes (`aria-controls`). */
export const LIST_ID = "notes-list";

export function HangarLayout({
  m,
  openPalette,
  listResize,
}: {
  m: NotesModel;
  openPalette: () => void;
  /** The list's right edge (NotesArea.tsx), between the list and the note. */
  listResize: React.ReactNode;
}) {
  const { t, note, writable, emptyMode, stats } = m;
  const noteColorName = note === null ? "" : colorName(note.color, m.colorNames, t);
  const tone = note === null ? null : openNoteVariables(noteTone(note.color, m.theme), m.noteTint);
  return (
    <div className={emptyMode ? "notes-area layout-hangar is-empty" : "notes-area layout-hangar"}>
      <section id={LIST_ID} className="list-pane hangar-list" aria-label={t("notes.list")}>
        <ListTop m={m} className="hangar-list-top" />
        {emptyMode ? (
          <div className="hangar-empty">
            <p className="hangar-empty-title">{t("notes.emptyTitle")}</p>
            {(writable || m.shownScope.kind !== "all") && <p>{emptyAreaText(m)}</p>}
            {m.canCreate && !m.introShown && (
              <button
                type="button"
                className="primary-button"
                data-focus-id="new"
                onClick={m.newNote}
              >
                <PlusIcon />
                {t("notes.new")}
              </button>
            )}
            {/* Notes kept elsewhere so far come in as a folder of Markdown files (ADR 0029). */}
            {m.canCreate && (
              <button type="button" className="link-button import-hint" onClick={m.openImport}>
                {t("import.hint")}
              </button>
            )}
            {/* A project without private notes yet can still hold shared ones (ADR 0021). */}
            <SharedGroup m={m} />
          </div>
        ) : (
          <div className="list-wrap">
            <ListMessages m={m} />
            <NoteList m={m} tools={false} />
            <SharedGroup m={m} />
          </div>
        )}
        {!emptyMode && <SelectionBar m={m} />}
      </section>
      {listResize}

      <section
        className="note-pane hangar-editor"
        aria-label={m.shownTitle === "" ? t("notes.noteLabel") : m.shownTitle}
        style={tone?.pane}
        data-tint={note === null ? undefined : m.noteTint}
      >
        {note === null && (
          <div className="pane-tools">
            <LookSwitch m={m} />
          </div>
        )}
        {note === null &&
          (m.introShown ? (
            <Intro m={m} openPalette={openPalette} extras={false} />
          ) : emptyMode && writable ? (
            <div className="hangar-keys">
              <h2>{t("menu.keys")}</h2>
              <KeysList m={m} />
            </div>
          ) : (
            <div className="note-placeholder">
              <p>{t(writable ? "notes.pick" : "notes.pickReadOnly")}</p>
            </div>
          ))}
        {note !== null && (
          <div className="hangar-head" style={tone?.head}>
            {m.renaming ? (
              <RenameField m={m} className="hangar-rename" />
            ) : (
              <h2 className="hangar-title" data-own={m.titleShown ? "" : undefined}>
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
                    <SymbolMark symbol={note.symbol} size={16} />
                    {m.shownTitle}
                  </span>
                </button>
              </h2>
            )}
            {stats.progress.total > 0 && !note.onDesktop && (
              <span className="hangar-progress">
                <TaskIcon size={14} />
                <Progress m={m} done={stats.progress.done} total={stats.progress.total} />
              </span>
            )}
            {note.id !== null && (
              <button
                type="button"
                className="icon-button"
                aria-label={t("notes.color")}
                title={noteColorName}
                aria-haspopup="menu"
                aria-expanded={m.menuOpen("noteColor")}
                onClick={(event) => {
                  m.toggleMenu("noteColor", event);
                }}
              >
                {/* The edge tone: the swatch tone would vanish on the header, which is its own tone. */}
                <span className="color-dot" style={edgeDot(noteTone(note.color, m.theme).edge)} />
              </button>
            )}
            <HangarWaitingMark m={m} />
            <UnsavedMark m={m} />
            <PreviewToggle m={m} />
            {note.id !== null && !note.onDesktop && (
              <button
                type="button"
                className="secondary-button hangar-desktop"
                aria-label={t("notes.toDesktop")}
                title={t("notes.toDesktopHint")}
                onClick={() => void m.putOnDesktop()}
              >
                <DesktopIcon size={14} />
                <span className="ghost-label">{t("notes.toDesktop")}</span>
              </button>
            )}
            <button
              type="button"
              className="icon-button"
              aria-label={t("notes.more")}
              title={t("notes.more")}
              aria-haspopup="menu"
              aria-expanded={m.menuOpen("noteActions")}
              disabled={note.id === null}
              onClick={(event) => {
                m.toggleMenu("noteActions", event);
              }}
            >
              <MoreIcon />
            </button>
            <span className="bar-divider" aria-hidden="true" />
            <LookSwitch m={m} />
            <FocusLeave m={m} />
          </div>
        )}
        <HeldPanel m={m} />
        <OnDesktopPanel m={m} />
        <div className="note-body" ref={followRoom} hidden={note === null || note.onDesktop}>
          <NotePage m={m} heading={false} />
        </div>
        <NoteFooter m={m} />
      </section>
    </div>
  );
}

/** The color dot of the open note, in the note's edge tone (styles.css draws the dot). */
export function edgeDot(edge: string): Record<string, string> {
  return { "--dot": `color-mix(in srgb, #000 var(--edge-shade), ${edge})` };
}
