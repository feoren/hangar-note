// The listed notes of some scopes (ADR 0062): what "Today" and the calendar show beside the tasks.
// Read again when notes changed; a failed read keeps what was there.

import { useEffect, useState } from "react";

import { listNotes, type NoteFolder, type NoteRow } from "./api";

export function useNoteRows(folders: readonly NoteFolder[], refresh: number): readonly NoteRow[] {
  const [rows, setRows] = useState<readonly NoteRow[]>([]);
  const key = folders.map((folder) => folder.path ?? "").join("|");
  useEffect(() => {
    let live = true;
    Promise.all(folders.map((folder) => listNotes(folder)))
      .then((lists) => {
        if (live) setRows(lists.flat());
      })
      .catch(() => null);
    return () => {
      live = false;
    };
    // `key` names the folders.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, refresh]);
  return rows;
}
