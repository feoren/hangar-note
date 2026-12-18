---
title: "ADR 0031: Importing notes from Windows Sticky Notes"
type: decision
status: accepted
superseded_by:
tags: [notes, import, security, windows, sqlite]
sources: ["[[rusqlite-binary-size]]"]
created: 2026-12-18
updated: 2026-12-18
---

# ADR 0031: Importing notes from Windows Sticky Notes

## Context
[[0029-markdown-import]] left Windows Sticky Notes out of scope: its store is a SQLite database of
the Microsoft Store app, not a folder of files. Many people who come to Hangar Note have their
short notes there. The database lies in the other app's package folder, is in WAL mode while that
app runs, and is foreign data: any schema version, any text. The import must never change it, must
not make SQLite create or alter files beside it, and must make notes the way every other note is
made ([[0005-shared-notes-folder]]).

Out of scope: formatting (bold and the like), images, the position and size of the sticky windows,
and any write back into Sticky Notes.

## Options

### How the database is read

| Option | For | Against |
| --- | --- | --- |
| Copy the files into a private folder, open the copy read only, delete the folder | the original is only read as a plain file: no `-shm` or `-wal` created or changed beside it, no checkpoint, no lock held on it | a copy of up to a few hundred MB while it runs; a copy made while Sticky Notes writes can be torn |
| Open the original read only (`mode=ro` URI) | no copy | a WAL database needs its `-shm`, which SQLite creates or writes next to the original; the data often sits in the log |
| Open the original with `immutable=1` | no files created | ignores the log, so a database whose data is still in the log looks empty or old |

### The log and the index file

| Option | For | Against |
| --- | --- | --- |
| Copy the database and its `-wal`, not the `-shm` | the `-shm` is an index SQLite rebuilds from the log on the first connection, so a copy of a live one cannot mislead it | relies on SQLite's recovery |
| Copy all three | as the brief said | a copied index of a running database may not match the copied log |

### The reader

| Option | For | Against |
| --- | --- | --- |
| `rusqlite` with `bundled` and `limits`, default features off | maintained, MIT, SQLite is public domain; the engine ships with the app, so the version is known | about 1.1 MB more in the binary ([[rusqlite-binary-size]]); a C build step |
| A hand-written reader of the file format and the log | no dependency | a second implementation of what SQLite maintains, with a format that has WAL frames, checksums and salts |
| The SQLite of Windows | no size | not reachable from Rust without a binding to a system library whose version varies |

### Where it starts

| Option | For | Against |
| --- | --- | --- |
| A second File menu entry beside "Import notes", Windows only, reading the usual place at once and, when nothing is there, offering to choose the file | few controls, one click for the common case | a second entry |
| One dialog with a source switch | one entry | more controls before the person sees anything |

### Colors and times

| Option | For | Against |
| --- | --- | --- |
| The theme to the nearest of the eight colors, saved in `meta.json` once per batch | the note keeps its look | a change of `meta.json` per batch, not none as for the Markdown import |
| Ignore the theme | no `meta.json` write | every note comes in lemon |
| Keep the creation and change times | notes sort as before | the store has no creation time (the list time is the file's modification time), and setting a file's time after creating it is a second write that Hangar's poll would see |

## Decision

### Core (`crates/hangar-note-core/src/import/sticky.rs`)
- **Never the original.** `read_database` checks the file (`check_file`: absolute, not a share,
  not a cloud placeholder, a plain file), makes a private folder `sticky-import-<token>` below the
  app's data folder (`Scratch`, removed on drop, so after a result, an error and a stop alike; a
  folder a crash left is removed before the next one is made), copies the database and its `-wal`
  with `fsio::open_regular` (no link followed, read only, shared as std shares) in 1 MiB pieces
  with a look at `cancel` between them, at most 512 MiB each, and opens only the copy read only.
  A copy during which either file's size or time changed is made again (three tries). The
  `-shm` is not copied (see Options).
- **Schema, defensively.** `PRAGMA table_info(Note)` decides what is read. Without `Id` or `Text`
  (or without the table) the answer is `unsupported`; every other column (`Theme`, `DeletedAt`,
  `CreatedAt`) may be missing. The select list is built from a fixed list, never from the file.
  A file that is no database is `unsupported`, a damaged one `sticky-unreadable`, a missing one
  `sticky-not-found`. Rows are read one at a time; at most as many as a scope holds
  (`Limits::files`), 64 MiB of text and 50000 rows looked at, as the folder import.
- **Text.** Plain text only. The marker `\id=<36 hex digits and hyphens>` and one space after it
  are removed from the start of every line; a line that merely looks similar stays as it is
  (nothing is guessed). CRLF and a lone CR become LF, control characters (except tab) are removed
  and counted per note (`cleaned`), blank lines at the start and white space at the end go. The
  title is the first non-empty line, cleaned like every title (`text::clean_title`). A note over
  1 MiB is `too-large`, one without text `empty`, one without a usable title `no-title`.
- **Skipped and counted.** A note with `DeletedAt` set (not NULL, not 0) is counted as deleted
  and not listed. Notes that have a row in `Media` (by `ParentId`) are counted as `withImages`;
  their text comes in without the image. A problem is named by the note's place among the notes
  that are not deleted, `#3`, never by its text.
- **Duplicates, room, batches** are the folder import's own code: `settle` (the former tail of
  `plan_folder`: duplicates by title and text, the scope's room, the size of `folder.json`) and
  `make_notes` (batches of 32 under the scope lock through `NotesStore::create_notes`, 25 ms of
  pause after each for Hangar, cancel before each batch). One code path, so the two imports cannot
  drift apart.
- **Color.** `color_of(theme)`, case-insensitive: Yellow to lemon (the default, so no entry),
  Orange to peach, Green to mint, Blue to sky, Purple to lilac, Pink to rose, Gray and Charcoal to
  slate; anything else is the default color. After each batch the colors of its notes are saved
  with one read-modify-write of `meta.json` under its lock file (`MetaStore::update_colors`,
  `NotesService::set_colors`), which replaces only those notes' colors. A failed save is logged;
  the notes stay, in the default color.
- **Times.** Not taken over: `NotesStore` has no creation time, and a note's time in the list is its
  file's modification time, which an import must not set after the fact (a second write Hangar
  would see). Imported notes carry the time of the import.

### Hardening (security review 2026-12-18)
The database is foreign data and SQLite runs queries of its own for views and virtual tables, so
the copy is read as cautiously as SQLite allows:
- Only an ordinary table counts (`is_plain_table`: `sqlite_master` type `table`, and its SQL does
  not start with `CREATE VIRTUAL`). A `Note` that is a view or a virtual table is `unsupported`; a
  `Media` that is one is taken as absent. The check runs before any query on the table.
- `harden`: `SQLITE_DBCONFIG_DEFENSIVE` on, `SQLITE_DBCONFIG_TRUSTED_SCHEMA` off (no function of the
  file's own), `SQLITE_LIMIT_LENGTH` 16 MiB, `SQLITE_LIMIT_ATTACHED` 0, `temp_store` memory,
  `cache_size` 8 MiB.
- `guarded`: every statement runs under a guard thread (`std::thread::scope`, looks every 50 ms)
  that calls `InterruptHandle::interrupt` once `cancel` is set or `Limits::query_time` (60 s) has
  passed, repeatedly so a later statement is stopped too. An interrupted read is `Cancelled` when
  the person stopped it, otherwise `sticky-unreadable`; the copy folder goes either way.
- The note query has `LIMIT limits.entries + 1`, the `Media` query `LIMIT 100000` without
  `DISTINCT`.
- rusqlite is built with `default-features = false` and `bundled` plus `limits`: no statement
  cache and no wasm backend, which the app does not use.
- The log is checked for a cloud placeholder like the database (`not-downloaded`, attributes only)
  before anything is copied.
- Leftover copies are removed by `remove_leftovers`, before each copy and once in the background
  when the app starts (`import-scratch` below the data folder; only folders named
  `sticky-import-*`, links never followed).
- Problems named `#N` are sorted by number (`by_path`), so `#5` comes before `#12`.

### Backend (`src-tauri/src/import.rs`)
- No new command and no new permission. `import_preview` takes an optional `source`: `folder`
  (default, as before), `sticky` or `stickyFile`. The window never gives a path: `sticky` uses
  `sticky::default_database()` (`%LOCALAPPDATA%\Packages\Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe\LocalState\plum.sqlite`,
  `None` off Windows), `stickyFile` opens the backend's own file dialog (filter `sqlite`,
  `sqlite3`, `db`). The same token, session phases (`Previewing`, `Ready`, `Running`), cancel,
  10 minute expiry and progress event serve both sources; the prepared import remembers its kind
  and `import_run` takes the matching path. The copies go to `<data folder>/import-scratch/`.
- New error codes `sticky-not-found`, `unsupported`, `sticky-unreadable`.

### Window
- File > "Import from Sticky Notes …", on Windows only, greyed out where "Import notes" is. It opens
  the same dialog: "Reading Sticky Notes …", then the preview (source, target, notes, duplicates,
  deleted ones skipped, notes with images, notes with control characters removed, problems), then
  "Import". When nothing is at the usual place the dialog says so and offers "Choose file …".
- `importFlow.ts` reads the optional `sticky` counts field by field; `useImport.ts` has
  `openSticky` and `openStickyFile` beside `open`.

## Consequences
- Sticky Notes itself is never opened, written, locked or checkpointed; a test compares the bytes
  and times of the files and the folder's entries before and after (no `-shm` or `-wal` appears).
- Formatting and images are lost; the preview counts notes with images. Notes from before a
  change of Sticky Notes' text format may carry markers this import does not know; they stay as
  text.
- The release binary grows by about 1.1 MB ([[rusqlite-binary-size]]) and the build needs a C
  compiler, which the Windows build of Tauri has anyway.
- An imported note's color is saved in `meta.json` (the Markdown import writes none).
- Imported again, a database makes no second note (duplicates), unless a note was edited.

## Evidence
- Own test with synthetic databases (rusqlite 0.44.0, WAL mode, auto-checkpoint off, the
  connection kept open): data only in the log is read; the originals' bytes, times and folder
  entries are unchanged; the copy is gone after a result, an error, a cancel and a stop; a missing
  required column, a missing table and a text file are `unsupported`; colors, counts, umlauts,
  emoji, CRLF and a marker lookalike come out as described.
- Own measurement of the size ([[rusqlite-binary-size]]).
- References named for this decision and not re-read in this session; everything taken from them
  is marked below: the forensic write-up of the database
  (https://0xdf.gitlab.io/2021/07/17/htb-breadcrumbs.html), SQLite's documentation of WAL mode and
  URI filenames (https://sqlite.org/wal.html, https://sqlite.org/uri.html), the MIT licensed
  StickyParser (https://github.com/dingtoffee/StickyParser) and a forum script for converting
  .NET ticks.

> [!question] Unverified
> About the database, from public sources and not checked against a real file (the owner's own
> database was not opened): the path above; that the table is `Note` with `Id`, `Text`, `Theme`,
> `CreatedAt`, `UpdatedAt`, `DeletedAt`, `ParentId`; that `Theme` is a color name (only "Yellow"
> is documented; the others are guessed from the app's palette); that `DeletedAt` is NULL (or 0)
> for a note that exists; that every line starts with `\id=<GUID> `; that `Media.ParentId` names
> the note an image belongs to (if the column differs, notes with images are simply not counted);
> that formatting is stored in the text in a form this import would show as plain text or
> markers; that times are .NET ticks (unused, since times are not imported).
> About SQLite: that the `-shm` is rebuilt from the log on the first connection and need not be
> copied, and that a read only connection can open a WAL database whose `-shm` it may create in
> its own folder (the own test passes on a copy in a writable folder).
> About behavior: that the files can be copied while Sticky Notes runs (shared read access; the
> size and time check is the guard), and that the file dialog of the Windows build offers the
> database file (never run: the app was not started).
