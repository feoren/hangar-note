// Look "hangar" (direction C, ADR 0004): Hangar's own window. Beside the sidebar (Sidebar.tsx) two
// columns: the dense list with the search and "+" at its top; on the right the open note in its
// color, or up to four side by side (NotePanes.tsx, ADR 0071). No status bar across the window: notices float at the bottom (NotesArea.tsx), the keys
// live in the app menu's Help, and only the open note has its thin status line (NoteFooter) for the
// cursor and the length. The list's right edge can be dragged (`listResize`, NotesArea.tsx). Where
// the two columns do not fit, the window shows hangar's narrow layout instead
// (HangarNarrowLayout.tsx, looks.ts).

import { PlusIcon } from "./icons";
import { NoteList } from "./NoteList";
import { NotePanes } from "./NotePanes";
import { emptyAreaText, ListMessages, ListTop, SelectionBar } from "./NoteParts";
import { SharedGroup } from "./SharedGroup";
import type { NotesModel } from "./useNotesArea";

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
  const { t, writable, emptyMode } = m;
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

      <NotePanes m={m} openPalette={openPalette} />
    </div>
  );
}
