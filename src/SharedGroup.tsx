// The "Shared" group under the project's private notes (ADR 0021, "Where shared notes show"), the
// same in every look: a small heading, then either the shared notes as rows with "+" for a new
// one, or one calm line with at most one action ("Share notes through Git", "Enter code", "Use
// these notes", "Try again"); a team's notes that do not open here say why in that line. A team
// note still sealed with an old key says so under its title. Under the notes, one quiet line says
// that saving waits, what is not committed, kept out of Git, unreadable here or was resolved. A
// folder that is no Git repository shows nothing at all. It renders what useSharedNotes.tsx offers
// and holds no logic of its own.
//
// Each shared note shows its own color as private rows do; a right click or the context menu key
// offers the colors, and the notes area's color and category filters act on these rows too.
// While the notes area searches, the group lists the shared notes the search found instead, in
// every project opened in this run, each with its project; a click opens its page. A shared note on
// the desktop says so in its row, and a click brings its sticky note to the front.

import { useId, type KeyboardEvent, type MouseEvent } from "react";

import { noteTone, rowToneVariables, type NoteColor } from "./colors";
import { relativeTime } from "./format";
import { LockIcon, PlusIcon } from "./icons";
import { plainExcerpt } from "./noteText";
import { sharedLine, type SharedAction, type SharedNoteRow } from "./sharedNotes";
import { matchRowShortcut } from "./shortcuts";
import type { NotesModel } from "./useNotesArea";

/** The label of a line's action. */
function actionKey(action: SharedAction) {
  switch (action) {
    case "turnOn":
      return "sharedNotes.shareThroughGit" as const;
    case "unlock":
      return "sharedNotes.unlock" as const;
    case "accept":
      return "sharedNotes.useThese" as const;
    case "retry":
      return "notes.retry" as const;
  }
}

/** The colors of a shared note: at the pointer for a right click, else below its row. */
function colorMenu(
  m: NotesModel,
  id: string,
  color: NoteColor,
): {
  onContextMenu: (event: MouseEvent<HTMLElement>) => void;
  onKeyDown: (event: KeyboardEvent<HTMLElement>) => void;
} {
  return {
    onContextMenu: (event) => {
      event.preventDefault();
      const anchor = event.currentTarget.querySelector<HTMLElement>(".note-row");
      if (anchor === null) return;
      anchor.focus();
      m.openSharedColors(id, color, anchor, { x: event.clientX, y: event.clientY });
    },
    onKeyDown: (event) => {
      // The row keys of the private notes (shortcuts.ts); Delete stays with the page's own menu.
      if (matchRowShortcut(event) !== "menu") return;
      event.preventDefault();
      m.openSharedColors(id, color, event.currentTarget);
    },
  };
}

/**
 * What a shared note's row shows: its title and time, then whether it is still sealed with an old
 * key and whether it sits on the desktop. The "Shared" group and the team level share it.
 */
export function SharedRowBody({ m, row }: { m: NotesModel; row: SharedNoteRow }) {
  const { t } = m;
  return (
    <>
      <span className="note-row-head">
        <span className="note-row-title">{row.title}</span>
        <span className="note-row-meta">{relativeTime(row.updatedAt, m.now, m.language)}</span>
      </span>
      {row.oldKey && (
        <span className="note-row-excerpt shared-old-key">{t("sharedNotes.oldKeyLabel")}</span>
      )}
      {row.onDesktop && (
        <span className="note-row-excerpt shared-on-desktop">{t("notes.onDesktop")}</span>
      )}
    </>
  );
}

/** The shared notes the search found, in every project opened in this run. */
function SharedHits({ m }: { m: NotesModel }) {
  const { t } = m;
  const headingId = useId();
  const hits = m.sharedVisibleHits;
  if (hits.length === 0) return null;
  return (
    <section className="shared-group" aria-labelledby={headingId}>
      <div className="shared-group-head">
        <LockIcon size={14} />
        <h2 id={headingId} className="shared-group-title">
          {t("sharedNotes.group")}
        </h2>
      </div>
      <ul className="note-list shared-list" aria-labelledby={headingId}>
        {hits.map((hit) => (
          <li
            key={`${hit.folderKey}-${hit.id}`}
            className="note-item shared-item"
            style={rowToneVariables(noteTone(hit.color, m.theme))}
          >
            <button
              type="button"
              className="note-row"
              title={hit.title}
              onClick={() => {
                m.openSharedHit(hit);
              }}
            >
              <span className="note-row-head">
                <span className="note-row-title">{hit.title}</span>
                <span className="note-row-meta">
                  {relativeTime(hit.updatedAt, m.now, m.language)}
                </span>
              </span>
              <span className="note-row-excerpt">
                <span className="note-row-project">{hit.project}</span>
                {hit.excerpt !== "" && <span aria-hidden="true"> · </span>}
                {hit.excerpt !== "" && plainExcerpt(hit.excerpt, hit.title)}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function SharedGroup({ m }: { m: NotesModel }) {
  const { t, shared } = m;
  const headingId = useId();
  const view = shared.view;
  if (m.searching) return <SharedHits m={m} />;
  if (m.shownScope.kind !== "project" || view.kind === "hidden" || view.kind === "loading") {
    return null;
  }
  const line = sharedLine(view);
  const open = view.kind === "open";
  const rows = m.sharedVisibleRows;
  return (
    <section className="shared-group" aria-labelledby={headingId}>
      <div className="shared-group-head">
        <LockIcon size={14} />
        <h2 id={headingId} className="shared-group-title">
          {t("sharedNotes.group")}
        </h2>
        <span className="shared-group-hint">{t("sharedNotes.groupHint")}</span>
        {open && (
          <button
            type="button"
            className="icon-button shared-group-new"
            aria-label={t("sharedNotes.new")}
            title={t("sharedNotes.new")}
            onClick={shared.newNote}
          >
            <PlusIcon size={14} />
          </button>
        )}
      </div>
      {line !== null && (
        <div className="shared-line">
          <p>{t(line.text)}</p>
          {line.action !== null && (
            <button
              type="button"
              className="secondary-button"
              onClick={() => {
                if (line.action !== null) shared.act(line.action);
              }}
            >
              {t(actionKey(line.action))}
            </button>
          )}
        </div>
      )}
      {open && shared.rows?.length === 0 && (
        <p className="shared-line muted">{t("sharedNotes.empty")}</p>
      )}
      {open && rows.length > 0 && (
        <ul className="note-list shared-list" aria-labelledby={headingId}>
          {rows.map((row) => {
            const menu = colorMenu(m, row.id, row.color);
            return (
              <li
                key={row.id}
                className="note-item shared-item"
                style={rowToneVariables(noteTone(row.color, m.theme))}
                onContextMenu={menu.onContextMenu}
              >
                <button
                  type="button"
                  className="note-row"
                  data-focus-id={shared.openedId === row.id ? "shared" : undefined}
                  title={row.title}
                  onKeyDown={menu.onKeyDown}
                  onClick={() => {
                    shared.openNote(row.id);
                  }}
                >
                  <SharedRowBody m={m} row={row} />
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {shared.hints.length > 0 && <p className="shared-hints">{shared.hints.join(" ")}</p>}
    </section>
  );
}
