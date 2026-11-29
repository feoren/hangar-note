---
title: "ADR 0011: Categories of their own, beside the colors"
type: decision
status: accepted
superseded_by:
tags: [notes, categories, storage, locking, ui, accessibility]
sources: []
created: 2026-11-29
updated: 2026-11-29
---

# ADR 0011: Categories of their own, beside the colors

## Context
The owner wants categories of his own (2026-11-29): created by the person, each in one of the
eight note colors ([[0001-foundation]]), a note in any number of them ("one is expressly not
enough"), shown in the sidebar above the colors as pills that filter the list on a click as the
color filter does, and filled by dragging a note row onto a category. In the Tauri app
([[0010-stay-on-tauri]]), with the looks as they are ([[0004-switchable-looks]]: hangar, its
narrow layout, and paper; "calm" no longer exists).

Hangar Note writes Hangar's private notes folder together with Hangar (contract "notes-shared 1",
[[0005-shared-notes-folder]], [[hangar-notes-format]]): Hangar parses `folder.json` and
`trash.json` with `deny_unknown_fields`, so one extra field there makes Hangar adopt the notes again
under new IDs. Hangar Note's own data about notes lives in `meta.json` in its own data folder,
read, changed and written under `.meta.json.lock` (`fsio::take_lock`, [[0009-native-sticky-window]]).

## Options

| Where | Advantage | Disadvantage |
| --- | --- | --- |
| A field in `folder.json` | travels with the notes | Hangar's `deny_unknown_fields` re-adopts every note under new IDs; ruled out |
| A file in Hangar's notes folder | travels with the notes and Hangar Drive | Hangar and Hangar Drive would have to know and keep it; the contract says Hangar knows nothing of Hangar Note's data |
| A field per note in `meta.json` | one file, already locked | `MetaFile` and `NoteLook` drop unknown fields on every write, so any older build of Hangar Note writing `meta.json` (an installed release beside a newer one, a step back) erases every category without a trace; the list of categories itself fits no note entry |
| **`categories.json` of its own beside `meta.json` (chosen)** | Hangar never sees it; an older Hangar Note never touches it; the same lock and write pattern as `meta.json`; categories and memberships in one file, changed in one step | one more small file |

## Decision

### Storage
- **`categories.json` in Hangar Note's local data folder**, beside `meta.json`; with a
  development root (`HANGAR_NOTE_NOTES_ROOT`) inside that root as `.hangar-note-categories.json`,
  as `meta.json` is (`lib.rs`, `open_notes`). Hangar and Hangar Drive never read or write it.
- Format version 1, pretty JSON:

  ```json
  { "version": 1,
    "categories": [ { "id": "<uuid v4>", "name": "Work", "color": "sky" } ],
    "notes": { "<scope key>": { "<note id>": ["<category id>"] } } }
  ```

  The order of `categories` is the order of the pills. Unknown fields, at the top and in each
  category, are kept and written back (`serde(flatten)`), so a newer build's fields survive an
  older build's write.
- **Every change is one read, modify, write under `.categories.json.lock`** (`fsio::take_lock`,
  2 s wait, then `io`): the file is read again under the lock, only the one change is applied (a
  new category, a new name, one membership), and the result is written atomically
  (`fsio::write_atomic`). No process writes back a stale copy over another one's change. Reading
  needs no lock (atomic writes); the categories are read anew from disk each time the notes area
  asks for them (on start, on window focus, after every change of the notes).
- The file is untrusted, as Hangar's folder is: categories with an ID that is not a canonical
  lowercase UUID, a name that fails the name rules below, a duplicate ID or name, and memberships
  with a scope key that is not one (`notes::is_folder_key`), a note ID that is not a canonical UUID
  or a category that does not exist are dropped on read; at most 50 categories, at most 8 MiB
  (a change that would write more is refused with `too-large`, so the file never outgrows its own
  read limit and is set aside with every category in it).
  A file that is not JSON, of another version or of another shape is set aside as
  `categories.json.broken-<millis>` before the next write (as `meta.json`), never overwritten
  unseen; while read only it stays where it is.

### Read only
While another Hangar Note holds the writer lock (`notes/.writer.lock`) or the folder cannot be
locked (`Access::ReadOnly`), every change of categories is refused with `read-only` before the
lock file is taken: nothing is written, not even the lock file, and an unreadable file is not set
aside. Categories, pills, filter and the dots in the rows stay visible. The "+" is off with the
hint "The notes are read only right now, so categories cannot be changed." as its tooltip; a drag
does not start and says the same once in the notice place; the row menu shows each category's
check mark, disabled; a pill opens no menu and starts no rename.

### Notes that change
- A membership names a note by **scope key and note ID**, as `meta.json` does. A rename keeps the
  ID in `folder.json` (both apps), so a renamed note keeps its categories.
- **Deleted** (in the trash): the memberships stay, so a restored note has its categories again.
  A note restored under a new ID (its old one taken meanwhile) takes them along
  (`NotesService::restore`, as its color).
- **Moved** to another scope: the app has no move; a note moved outside (by hand, by another
  program) appears in the other scope under a new ID, without categories, as it would be without
  its color.
- **Orphans** are cleaned up when a scope's list is read while the notes can be written: a
  membership of that scope whose note is neither in the list nor in the trash is dropped
  (`NotesService::list_notes`, `CategoryStore::prune`). Only while both `folder.json` and
  `trash.json` of the scope are usable (`NotesStore::indexed_ids`): with an unusable index the
  notes are listed under derived IDs, and dropping then would lose the memberships of an index the
  person restores by hand. The same holds while a copy set aside lies beside an index
  (`folder.json.broken-*` in the scope, `trash.json.broken-*` in its `.trash/`): an index that was
  not JSON is set aside and rebuilt under derived IDs, so the rebuilt one is usable but no longer
  knows the IDs the memberships name; they stay until the person deals with the copy. Neither app
  ever removes such a copy, so **the cleanup of that scope pauses for as long as it lies there**,
  for the real orphans too; accepted, since orphans only cost a few bytes each and dropping
  memberships cannot be undone. Deleting or restoring the copy resumes it on the next list. That
  folder is only looked at when a membership names a note the list does not show. Scopes that are never
  listed again keep their entries; they are a few bytes each and bounded by the limits.

### Scopes
Categories are **one set for all scopes** (Private and every project): "Work" means the same in
each. Membership is per note, so a category holds notes of any scope; its filter applies to
whatever the list shows (a level, "All notes", a search). Team notes are not listed by Hangar Note
yet ([[0002-hangar-notes-takeover]], phase 2); they will follow the same rule by their scope key.

### Order, names, color, deleting
- New categories go to the end, in the first of the eight colors no category uses yet (all used:
  the color after the last category's). The color is chosen from the pill's menu, with the same
  swatches as a note's color.
- The order changes through the pill's menu, "Move left" and "Move right" (the pills run left to
  right in every UI language): keyboard friendly and with no drag that could be mistaken for
  filing a note.
- Renaming: double click, F2 or the menu, in place, as a color's name.
- **Name rules** are those of note titles (`notes::validate_title`: invisible characters and outer
  white space dropped, no control characters, U+2028 and U+2029 included, not empty), at most 40
  characters (the color names' limit, so a pill stays a pill), and unique without regard to case
  (`category-exists`). At most 50 categories (`category-limit`).
- **Deleting**, also of a category with notes: the category and all its memberships go, the notes
  stay. The notice says so and offers "Undo", which puts the category back at its place with its
  memberships (`restore_category`). No confirmation dialog: undo is the app's way (the trash).

### Filter
A click on a pill switches it on or off, as a color does. Several chosen categories show the notes
in **any** of them (as several colors do); categories and colors combine with **and**. The choice
is remembered while the app runs, as the colors are; a deleted category leaves the filter. The
counts of the colors follow the category filter and the other way round, so each number says how
many notes a click would show.

### Filing a note
- **Dragging a row** (any look: hangar's rows, its narrow layout, paper's cards) onto a pill files
  the note there. While a row is dragged, every pill shows a dashed outline, the one under the
  pointer a solid one, and a small label with the note's title follows the pointer; Escape cancels.
  The drag is built on pointer events (`categoryDrag.ts`, `useNotesArea.tsx`), not on HTML5 drag
  and drop, and only for mouse and pen; touch keeps scrolling.

  > [!question] Unverified
  > Tauri's documentation of `dragDropEnabled` says that HTML5 drag and drop in the WebView needs
  > Tauri's own drag and drop handler switched off on Windows. That is a WebView option of every
  > window, which this decision leaves alone ([[0010-stay-on-tauri]], memory work to come);
  > pointer events do not depend on it.
- **Without a mouse:** the row's context menu (right click, the menu key, Shift+F10) lists every
  category as a check box item ("Categories" heading), which adds and removes the note and stays
  open for the next one; the open note's "…" menu has the same items. No new shortcut is needed; F2 and the menu keys of a pill are those of a
  color row (`shortcuts.ts`).
- A row shows its categories quietly: up to three small dots in the categories' colors beside the
  time, "+n" for more, named in full for screen readers and in the tooltip.

### Commands
Seven, the notes area (`hub`) only, each with its `allow-*` permission in `capabilities/hub.json`,
errors as fixed codes like every other command: `list_categories`, `create_category`,
`update_category` (name and or color), `move_category`, `delete_category` (answers what undo
needs), `restore_category`, `set_note_category` (member or not). `NoteRow` and the search hits
carry `categories`, the IDs in the categories' order. New codes: `category-exists`,
`category-limit`; an unknown category answers `not-found`.

## Consequences
- Categories stay on this PC, as colors do: Hangar Drive syncs Hangar's notes folder only
  ([[0006-sync-through-hangar-drive]]). Should they ever travel, that is a new decision together
  with Hangar's lead.
- A second Hangar Note that only reads sees another one's category changes when its window gets the
  focus or the notes change, not at once; it cannot change them anyway.
- The notes service owns a third store (`categories.rs`); `NotesService::new` takes it.

## Evidence
- Owner request with his answers of 2026-11-29 (this page).
- Code: `crates/hangar-note-core/src/categories.rs` (types, rules, file, tests),
  `crates/hangar-note-core/src/service.rs` (rows, orphans, restore),
  `crates/hangar-note-core/src/notes.rs` (`indexed_ids`), `src-tauri/src/commands.rs`,
  `src/categories.ts`, `src/categoryDrag.ts`, `src/Sidebar.tsx`, `src/useNotesArea.tsx`.
- `meta.json`'s types without `flatten`: `crates/hangar-note-core/src/meta.rs` (`MetaFile`,
  `NoteLook`).
- Checked on 2026-11-29, Windows 11: the dev build on a development root read the categories, drew
  pills and row dots and dropped an orphaned membership on its first list. The looks hangar, its
  narrow layout and paper in light and dark, a drag with real mouse input onto a pill, the row and
  pill menus and the new category field were looked at in the README harness
  (`tools/readme-shots/mock.ts`, headless Chromium).

  > [!question] Unverified
  > A drag with the mouse inside the real WebView2 window was not repeated; pointer events do not
  > pass through Tauri's drag and drop handler, so it is expected to behave as in Chromium.
