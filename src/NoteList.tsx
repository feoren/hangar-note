// The notes list of the look "hangar" with its group headings (ADR 0061). One flat list: a row that
// moves to another group keeps its element and its focus, and the arrow keys and Shift ranges run
// over the headings as if they were not there. The first heading's line holds the order's button.

import { useId } from "react";

import { groupHeading, groupRows } from "./listGroups";
import { noteKey } from "./notes";
import { NoteRowItem } from "./NoteParts";
import { SortButton } from "./SortButton";
import type { NotesModel } from "./useNotesArea";

export function NoteList({ m, tools }: { m: NotesModel; tools: boolean }) {
  const id = useId();
  const groups = groupRows(m.visible, m.listSort, m.now, m.language);
  return (
    <ul className="note-list">
      {groups.flatMap((group, at) => {
        const headingId = `${id}-${group.key}`;
        const end = groups[at + 1]?.start ?? m.visible.length;
        const heading = (
          <li key={group.key} className="note-group" role="presentation">
            <h2 className="note-group-head" id={headingId}>
              {groupHeading(group.key, m.t, m.now, m.language)}
            </h2>
            {at === 0 && <SortButton m={m} />}
          </li>
        );
        const rows = m.visible
          .slice(group.start, end)
          .map((row, offset) => (
            <NoteRowItem
              key={noteKey(row)}
              m={m}
              row={row}
              index={group.start + offset}
              tools={tools}
              describedBy={headingId}
            />
          ));
        return [heading, ...rows];
      })}
    </ul>
  );
}
