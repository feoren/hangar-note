---
title: "ADR 0032: The archive for finished notes"
type: decision
status: accepted
superseded_by:
tags: [notes, storage, marks, ui, i18n, search]
sources: []
created: 2026-12-20
updated: 2026-12-20
---

# ADR 0032: The archive for finished notes

## Context
Finished private notes crowd the list, yet deleting them is wrong: they may be needed again, and the
trash empties itself. The owner asked (0.9.0 plan, 2026-12-20) for a place where finished notes
leave the list without being deleted and come back with one click. Multi-select and an `is:archived`
filter follow later; this change keeps the core ready for both and builds neither.

What holds already: Hangar Note writes Hangar's private notes folder together with Hangar
(contract "notes-shared 1", [[0005-shared-notes-folder]]), and Hangar parses `folder.json` and
`trash.json` with `deny_unknown_fields`, so nothing of Hangar Note's goes into Hangar's files.
Pins, the note of the day and the notes of branches already live in Hangar Note's `marks.json`, each
change one read, modify, write under `.marks.json.lock` ([[0015-pin-today-templates]]); categories
and colors follow notes by scope key and ID, also through the trash and a new ID on restore
([[0011-categories]]).

## Options

### Where the archived state is kept

| Where | Advantage | Disadvantage |
| --- | --- | --- |
| A field in `folder.json` or a folder of its own | travels with the notes | Hangar's `deny_unknown_fields` re-adopts every note under new IDs, and Hangar would show an archive it does not know; ruled out by the contract |
| A field per note in `meta.json` | one file | its types keep no unknown fields, so an older build writing it erases every archived state without a trace (the reason of [[0011-categories]] and [[0015-pin-today-templates]]) |
| **A field `archived` in `marks.json` (chosen)** | no older build touches it for its own sake; unknown top fields are kept and written back, so an older build keeps `archived` untouched; same lock, same cleanup, same carry-over as pins; format version stays 1 | a note archived on one PC stays in the list on another (marks are local, as pins are) |

### What an archived note still does

| Question | Option | Result |
| --- | --- | --- |
| The list and the counts | **leave it out (chosen)** | the point of the feature |
| "All open tasks" | **leave it out (chosen)** | finished notes' tasks are not open work |
| Search, quick search | **find it, with a mark (chosen)** | hiding it would make the archive a trash |
| `[[Title]]` links, backlinks | **unchanged (chosen)** | a link names a note, not a list |
| The notes shown for an empty quick search | **leave it out (chosen)** | those are the list's "changed last", not a search |
| A note on the desktop | **archiving takes it off the desktop first, after its sticky note saved (chosen)** | the sticky note is that note's only editor while it is there |

## Decision

### Storage
- `marks.json` gets a top field **`archived`**: `{ "<scope key>": ["<note id>"] }`, the shape of
  `pinned`. Version stays 1. Unknown fields at the top are kept (`Marks::extra`), so a build without
  `archived` writes it back as it found it; a file with no archived note is written without the field,
  as an older build wrote it. `marks.rs` parses `pinned` and `archived` with one checked routine:
  scope keys that are none and IDs that are not canonical UUIDs are dropped on read; a value of the
  wrong shape sets the file aside like the other fields. The 2 MiB limit holds room for about
  fifty thousand pinned or archived notes.
- Pin, color and categories are other marks and stay when a note is archived or brought back.
- **Delete and restore keep the state**, also under a new ID (`Marks::carry_over`). **Orphans** go
  with the other marks: a scope listed while its notes can be written drops the archived IDs of notes
  neither listed nor in the trash (`has_others`, `prune`).

### Rules (`NotesService`)
- `set_archived(folder, id, archived)`: refused while the notes are read only (`read-only`) and, for
  archiving, for a note that does not exist or sits on the desktop (`on-desktop`); the check and
  the mark are one step under the editor lock. Bringing a note back needs a writable folder and a note that exists (one only in the trash keeps its mark until it is restored).
- `list_notes` leaves archived notes out; `list_archive` answers only them (`NoteRow.archived`);
  both run the same cleanup. `search` and `quick_search` carry `archived` (`HitRow`, `QuickHit`);
  `OpenedNote.archived` says it for the note in the editor.
- `list_folders` moves archived notes out of `note_count` into `archived_count` (a trashed archived
  note counts in neither), and a scope with only archived notes stays in the answer, so the sidebar
  counts what the list shows and the window with only archived notes is not the empty start window.
  It does this in the store's read-only overview pass (`NotesStore::list_folders_marked`, which
  never writes an index); a scope that cannot be read is left out, never an error for the rest.
  The pages that list notes of every scope (the archive, the trash, the search by filter alone)
  take the scopes with `withArchived`, so a project that holds only archived notes is not missing.
- `open_tasks` skips archived notes. The empty quick search skips them.
- **A note put on the desktop leaves the archive**: `set_open_with` clears the mark in the same
  step under the editor lock, so no note is both (an archived note can be opened from the archive,
  a search hit or a link and then sent to the desktop). The notes area reloads the list and the
  counts afterwards. While the notes are read only the mark stays, as no write is allowed.
- **The buttons that find a note bring it out of the archive**: the note of today and the note of a
  branch (`find_today`, `branch_note`, so `create_today` and `create_branch` too) clear the mark of
  the note they found, while the notes can be written. A lookup that writes, as recording the day's
  note is ([[0015-pin-today-templates]], review N2); never a second note, since the lookups list
  all notes, archived or not. Following a `[[link]]` or opening a search hit opens an archived
  note and leaves it archived.
- Shared project notes and team notes have no archive: their menus do not offer it, no command
  reaches them.

### Interface
- A place "Archive" in the sidebar's bottom row beside "Recently deleted", in every look (one
  `Sidebar`, also as the narrow overlay). `ArchivePage.tsx` lists the archived notes of the shown
  scopes, newest change first: a click opens the note, "Bring back" and a delete button per row. It
  keeps Escape for "back", puts the focus on the next row (else "Back") after "Bring back" or a
  delete, keeps a row whose deletion failed, says why when read only, and has an empty state. Deleting from it goes to
  the trash and the "Undo" returns to the page, not into an opened note.
- "Move to archive" in the row's menu and the open note's "..." menu (and "Bring back" for an
  archived note there and on a search hit), then the usual notice with "Undo". Archiving the open
  note saves it, closes it and shows the list. A note on the desktop is taken off it by the command
  (`set_note_archived` first asks `check_archivable`: writable notes and a note that exists, then
  its sticky note to save and close through `windows::return_sticky`, then the mark) and stays out
  of the archive when that save fails. The open note is left like any note (`leave`: saved, a new
  note titled from its first line, an empty new note dropped and not archived) and closes only
  after the mark was set; a failing save or mark leaves it open.
- Search rows and the quick search show a small archive mark with its name for screen readers. No
  new shortcut.
- Commands, hub only, each with its `allow-*` permission in `capabilities/hub.json`:
  `list_archive` and `set_note_archived`.

### For the next steps
- **Multi-select** needs only `set_archived` per note; a bulk call may wrap `MarkStore::change` once.
- **`is:archived`** needs `FilterRow` to carry `archived` (rows of search and quick search have it)
  and the filter vocabulary a word; the search with filters but without text already lists the
  archived notes with the others (`listArchive` beside `listNotes`) so the filter can narrow to them.

## Consequences
- The archive is local, as pins and colors are; another PC keeps those notes in its list until they
  are archived there. Hangar Drive syncs Hangar's notes folder only.
- An older Hangar Note ignores `archived` and keeps it; there the archived notes show in the list
  again, and a note archived by the newer build and deleted by the older one loses its mark only
  when the newer build cleans up.
- Hangar shows archived notes as ordinary notes: the archive is Hangar Note's own view.
- The owner's hand checks after installing a build: archive a note on the desktop (its sticky note
  closes, the text is kept), archive and bring back from the row's menu and the "..." menu, the
  note of today and the branch's note found in the archive, search and quick search marks, the
  archive in the paper look and in a narrow window.

## Evidence
- Owner request of 2026-12-20 (quoted in the context).
- Code: `crates/hangar-note-core/src/marks.rs` (`archived`, `set_archived`), `service.rs`
  (`set_archived`, `list_archive`, `bring_back`, `list_folders`, `open_tasks`), `quick_search.rs`,
  `notes.rs` (`FolderInfo.archived_count`); `src-tauri/src/commands.rs` (`list_archive`,
  `set_note_archived`); `src/ArchivePage.tsx`, `src/useNotesArea.tsx` (`changeArchive`),
  `src/Sidebar.tsx`, `src/NoteParts.tsx`, `src/SearchWindow.tsx`.
- Tests: `marks.rs` (set, carry-over, orphans, the field an older build keeps),
  `service.rs` (list, counts, marks kept through rename, trash and new ID, cleanup, read only and
  desktop, open tasks, the two buttons without a duplicate), `quick_search.rs`,
  `src/NotesArea.test.tsx` (archive in the three looks), `src/SearchWindow.test.tsx`.
- Checked on 2026-12-20 in the README harness (`tools/readme-shots`, check scene `archive`, headless
  Edge): the archive's page with the sidebar's bottom row in the hangar look, light and dark,
  German and English, and in the paper look at 760 px.

  > [!question] Unverified
  > Archiving a note that is on the desktop was not run in the real app (no app start during the work);
  > it reuses `windows::return_sticky`, which "back into the list" uses.
