// The "Shared" group under the project's private notes (ADR 0021, "Where shared notes show"), the
// same in every look: a small heading, then either the shared notes as rows with "+" for a new
// one, or one calm line with at most one action ("Share notes through Git", "Enter code", "Try
// again"); a team's notes that do not open here say why in that line. A team note still sealed
// with an old key says so under its title. Under the notes, one quiet line says that saving waits,
// what is not committed, kept out of Git, unreadable here or was resolved. A folder that is no Git
// repository shows nothing at all. It renders what useSharedNotes.tsx offers and holds no logic of
// its own.

import { useId } from "react";

import { relativeTime } from "./format";
import { LockIcon, PlusIcon } from "./icons";
import { sharedLine, type SharedAction } from "./sharedNotes";
import type { NotesModel } from "./useNotesArea";

/** The label of a line's action. */
function actionKey(action: SharedAction) {
  switch (action) {
    case "turnOn":
      return "sharedNotes.shareThroughGit" as const;
    case "unlock":
      return "sharedNotes.unlock" as const;
    case "retry":
      return "notes.retry" as const;
  }
}

export function SharedGroup({ m }: { m: NotesModel }) {
  const { t, shared } = m;
  const headingId = useId();
  const view = shared.view;
  if (m.shownScope.kind !== "project" || view.kind === "hidden" || view.kind === "loading") {
    return null;
  }
  const line = sharedLine(view);
  const open = view.kind === "open";
  const rows = shared.rows ?? [];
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
      {open && shared.rows !== null && rows.length === 0 && (
        <p className="shared-line muted">{t("sharedNotes.empty")}</p>
      )}
      {open && rows.length > 0 && (
        <ul className="note-list shared-list" aria-labelledby={headingId}>
          {rows.map((row) => {
            const time = relativeTime(row.updatedAt, m.now, m.language);
            return (
              <li key={row.id} className="note-item shared-item">
                <button
                  type="button"
                  className="note-row"
                  data-focus-id={shared.openedId === row.id ? "shared" : undefined}
                  title={row.title}
                  onClick={() => {
                    shared.openNote(row.id);
                  }}
                >
                  <span className="note-row-head">
                    <span className="note-row-title">{row.title}</span>
                    <span className="note-row-meta">{time}</span>
                  </span>
                  {row.oldKey && (
                    <span className="note-row-excerpt shared-old-key">
                      {t("sharedNotes.oldKeyLabel")}
                    </span>
                  )}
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
