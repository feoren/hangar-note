// The "Team" level (ADR 0022, "Team level"): the team notes of every project folder in the
// sidebar at one glance. Each folder whose shared notes belong to a team gets a small heading with
// its name, then its notes as the rows of the "Shared" group, or the group's one calm line when
// they do not open here (Hangar not running, the folder not linked ...). A click on a note shows
// its project in the "Project" level and opens the note's page there. Nothing to write here: a
// team note is written in its project. It renders what useTeamLevel.ts keeps and holds no logic.

import { useId } from "react";

import { noteTone, rowToneVariables } from "./colors";
import { pluralKey } from "./i18n";
import { FolderIcon, TeamIcon } from "./icons";
import { SharedRowBody } from "./SharedGroup";
import type { SharedNoteRow } from "./sharedNotes";
import type { TeamFolder } from "./teamOverview";
import type { NotesModel } from "./useNotesArea";

export function TeamLevel({ m }: { m: NotesModel }) {
  const { t, team } = m;
  if (team.kind !== "folders") {
    // While the first answers are out the level stays blank, so the empty state never flickers.
    return (
      <div className="team-level" data-team={team.kind} aria-busy={team.kind === "loading"}>
        {team.kind === "empty" && (
          <div className="team-empty">
            <span className="team-mark" aria-hidden="true">
              <TeamIcon size={28} />
            </span>
            <h1 className="team-title">{t("team.title")}</h1>
            <p>{t("team.empty")}</p>
          </div>
        )}
      </div>
    );
  }
  return (
    <div className="team-overview" data-team={team.kind}>
      {/* As in the other levels, the tab names the level on screen; the heading is for screen
          readers. */}
      <h1 className="sr-only">{t("team.title")}</h1>
      <div className="list-wrap single-wrap">
        {team.folders.map((folder) => (
          <TeamFolderGroup key={folder.folderKey} m={m} folder={folder} />
        ))}
      </div>
    </div>
  );
}

/** One project folder: its name, then its team notes or the line that says why they do not show. */
function TeamFolderGroup({ m, folder }: { m: NotesModel; folder: TeamFolder }) {
  const { t } = m;
  const headingId = useId();
  const { shown } = folder;
  return (
    <section className="shared-group team-folder" aria-labelledby={headingId}>
      <div className="shared-group-head">
        <FolderIcon size={14} />
        <h2 id={headingId} className="shared-group-title">
          {folder.label}
        </h2>
      </div>
      {shown.kind === "line" ? (
        <div className="shared-line">
          <p>{t(shown.text)}</p>
        </div>
      ) : (
        <TeamFolderNotes
          m={m}
          folder={folder}
          headingId={headingId}
          rows={shown.rows}
          unreadable={shown.unreadable}
        />
      )}
    </section>
  );
}

/**
 * A team folder's open notes as the "Shared" group shows them: the rows, or "No shared notes
 * yet", then how many files cannot be opened here, so a folder of only such files never reads
 * as empty.
 */
function TeamFolderNotes({
  m,
  folder,
  headingId,
  rows,
  unreadable,
}: {
  m: NotesModel;
  folder: TeamFolder;
  headingId: string;
  rows: SharedNoteRow[];
  unreadable: number;
}) {
  const { t } = m;
  return (
    <>
      {rows.length === 0 ? (
        <p className="shared-line muted">{t("sharedNotes.empty")}</p>
      ) : (
        <ul className="note-list shared-list" aria-labelledby={headingId}>
          {rows.map((row) => (
            <li
              key={row.id}
              className="note-item shared-item"
              style={rowToneVariables(noteTone(row.color, m.theme))}
            >
              <button
                type="button"
                className="note-row"
                title={row.title}
                onClick={() => {
                  m.openSharedNote(folder.folderKey, row.id);
                }}
              >
                <SharedRowBody m={m} row={row} />
              </button>
            </li>
          ))}
        </ul>
      )}
      {unreadable > 0 && (
        <p className="shared-hints">
          {t(pluralKey(m.language, "sharedNotes.unreadable", unreadable), { count: unreadable })}
        </p>
      )}
    </>
  );
}
