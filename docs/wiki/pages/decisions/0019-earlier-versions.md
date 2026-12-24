---
title: "ADR 0019: Earlier versions of a note"
type: decision
status: accepted
superseded_by:
tags: [notes, history, storage, privacy, locking, capabilities, ui, i18n]
sources: []
created: 2026-11-29
updated: 2026-12-24
---

# ADR 0019: Earlier versions of a note

## Context
The owner asked on 2026-11-29: "Frühere Fassungen einer Notiz: Hangar Note behält die letzten Stände
einer Notiz; aus Versehen gelöschter Text lässt sich mit einem Klick zurückholen."

What holds already: Hangar's notes are plain files in Hangar's notes folder, written by both apps
under contract "notes-shared 1" ([[0005-shared-notes-folder]]): every note write takes the scope
lock, reads the file again and writes only while it is at the version the editor read (`changed`
otherwise); a note on the desktop is written only by its sticky note (`on-desktop`, B2); nothing of
Hangar Note's goes into Hangar's files, and Hangar Drive syncs that folder
([[0006-sync-through-hangar-drive]]). Hangar Note's own data lives in its local data folder and is
changed only by a read, modify, write under a lock, never written from a copy in memory
([[0015-pin-today-templates]], [[0018-see-through-and-arranged-sticky-notes]]). Earlier versions
are note contents, so they carry the same privacy weight as the notes themselves, also of notes the
person deleted.

## Options

| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| Where | beside the notes (a hidden folder in a scope, `.trash` style) | travels with the notes | Hangar Drive and every other sync would carry every old text to every PC and server; Hangar would see foreign folders in its tree; ruled out by the owner |
| | Hangar Note's local data folder (chosen) | never synced by Hangar Drive or Git, never seen by Hangar; the platform's usual place; a debug build's isolated `HANGAR_NOTE_DATA_DIR` keeps test data apart | versions stay on this PC (wanted: they are a safety net, not a sync) |
| Format | one JSON or index file with every version | one file to read | every save rewrites a large file under a lock; one broken byte loses all versions of all notes |
| | one file per version, written once atomically, never changed (chosen) | a reader needs no lock; a broken file loses one version; removing old ones is deleting files | many small files (bounded below) |
| | a diff chain (store only changes) | smaller | a broken link loses every later version; restoring needs the whole chain; much more code |
| Key | the note's title or file name | readable | a rename would cut a note off from its versions; titles are content that must not show in paths |
| | scope key and note ID (chosen) | survives every rename; both are checked strings (`general` or 32 hex digits, a canonical lowercase UUID) and safe as folder names | an ID change (restore under a new ID, a rebuilt index) needs handling, below |
| When | on every save | complete | a version per pause in typing, hundreds per hour |
| | the text a save replaces, at most every 10 minutes, always before a large deletion and before a restore, and a change from outside when read (chosen) | one version per ten minutes of writing; select all and delete, or a paste over the text, is always undoable; restoring is always undoable; Hangar's changes are kept as Hangar Note sees them | typing away a few words within ten minutes of the last version is not kept |
| Diff in the preview | a dependency (`similar`, MIT/Apache-2.0) | proven algorithms | a new dependency for one view, in the Rust side while the view lives in the window |
| | an own line LCS in the window, bounded (chosen) | about 60 lines in a pure, tested module; common start and end are set aside first, the rest compared only up to 2 000 000 cells | quadratic in the differing middle; past the bound the version is shown without marks |
| Restore on the desktop | write as the sticky note on its behalf | one click | breaks "one editor per note" (B2) |
| | refuse with `on-desktop`, offer "Edit here" to take it off the desktop first (chosen) | every write rule stays as it is | two clicks for a note on the desktop |

## Decision

### Storage
- **Place:** `<data folder>/history/` (`history::HISTORY_DIR`): the data folder `open_notes` gets,
  the platform's local data path (`%LOCALAPPDATA%\com.feoren.hangar-note` on Windows), in a debug
  build `HANGAR_NOTE_DATA_DIR`. A development root (`HANGAR_NOTE_NOTES_ROOT`) gets
  `history-dev-<16 hex of SHA-256 of its normalized path>/` in the same data folder
  (`lib.rs`, `history_dir`), so a test run neither mixes its notes into the versions of Hangar's
  notes nor removes those as orphans of its own scopes. Never in Hangar's notes folder.
- **Synced folders:** a data folder that lies inside a folder Hangar Drive syncs
  (`sync_root::in_sync_root`, the walk from the folder that holds `history/` up to the drive's
  root) keeps no versions at all (`HistoryStore::open`, logged once; test
  `no_versions_in_a_synced_folder`). Git is not checked: the local data folder is no repository,
  and a debug data folder under `tests/.tmp/` is ignored by Git.
- **Layout:** `history/<scope key>/<note id>/<millis>-<k>.txt`, the note's bytes as they were,
  `<k>` the kind: `e` saving, `c` before a large deletion, `r` before a restore, `o` a change from
  outside. A version's name (`<millis>-<k>`, `VersionId`) is all a window ever learns; a second
  version in the same millisecond takes the next one.
- **Writes:** each version is written once with `fsio::write_atomic` (private file, `sync_all`,
  rename) and never changed. Creating, trimming, carrying over and removing versions happen under
  `history/.lock` (`fsio::take_lock`); reading needs no lock. Only while the notes can be written:
  a read-only Hangar Note (another one holds the writer lock) keeps nothing.
- **Never under a lock of the notes (security review M1):** `history/.lock` is never taken while
  the scope lock of "notes-shared 1", the store's mutex or the editor lock is held, so Hangar never
  waits for Hangar Note's history. Under the scope lock a save only copies the bytes it replaces
  (`NotesStore::write_note_replacing`); the version is written after the note, with every lock of
  the notes free. The tree's lock is held for one note folder at a time: a version, the clean up
  of one note, one removal of the size limit. Waiting for it: a version from typing or from
  outside tries once and is skipped (logged) while the tree is busy; a version before a large
  deletion waits at most 50 ms (`SHORT_WAIT`), since every holder keeps it a few milliseconds;
  restoring, clean ups and "Delete all" wait up to 2 s, then `io`. Test
  `a_held_history_never_holds_up_a_save_or_the_scope_lock`: with the tree held by another thread a
  save answers in far less than 100 ms, and Hangar's scope lock can be taken while a large
  deletion's version still waits.
- **Untrusted on read:** only names that are exactly a version are read or removed
  (`VersionId::parse`: 1 to 20 digits that fit a `u64`, a dash, one known letter, `.txt`); links,
  junctions and reparse points are never followed (`is_link_meta`), a file in place of a folder is
  an error; the folders between (`history/<scope>`, `history/<scope>/<id>`) are checked as plain
  folders before anything is made, written, read or removed in them, and made one level at a time
  and looked at again afterwards (security review N1, test
  `a_link_in_place_of_a_scope_folder_is_refused` with a junction); at most 2000 entries of a folder are looked at, 20 000 note folders per sweep, no file
  over the note limit (1 MiB) is read; a version that is not UTF-8 is `invalid`. Foreign files in
  the tree stay untouched (test `foreign_files_are_never_read_or_removed`).

### When a version is made
- **Saving** (`NotesService::write`, every editor's way: the notes area, a sticky note, ticking a
  task, a link rewritten after a rename): the bytes the write replaces are copied under the scope
  lock and after the version check (`NotesStore::write_note_replacing`), so they are exactly what
  goes, and kept after the write (above). It is kept when `history::plan` says so: not when blank; always when the save
  removes at least 1000 bytes, or at least 100 bytes and half of the note (`big_cut`, between the
  common start and the common end, so a rewrite counts); else when 10 minutes passed since the
  note's newest version (or the clock went back). A failure to keep is logged and the save goes on:
  the person's text is never refused for a safety copy.
- **Restoring:** the text now is always kept first (`r`); when that fails, nothing is written.
  It is read and checked against `expected` without the scope lock, kept with no lock of the notes
  held, and only then written against that same `expected`, checked again under the scope lock.
  Chosen over keeping it inside the scope lock (M1: a 2 s wait there would stall Hangar) and over
  writing first (the text now would be gone before it is safe). A change landing between the
  keeping and the write is `changed`; the version kept then is the text Hangar Note read, an extra
  version but no loss.
- **Changes from outside** (Hangar, a sync): Hangar Note notes the content version it last read or
  wrote per note in this run; a read (`open_note`: opening, the notes area's refresh after an
  outside change, a sticky note's reload) that finds another version keeps that text (`o`), at
  most every 10 minutes. Hangar's text is also kept before Hangar Note writes over it, by the
  saving rule.
- The newest version is never kept twice: a text whose SHA-256 equals the newest version's is
  skipped.

### Limits
Per note at most 50 versions and 16 MiB, each at most 60 days old; at most 256 MiB in all, the
oldest of every note going first. A note's limits are enforced on every new version (the newest
always stays); the whole tree's at the start (a thread of its own) and after every 50 new versions
on a background thread (`versions-sweep`, one at a time), both taking the tree's lock for one note
folder at a time.
A version older than 60 days goes even when it is a note's only one.

**A clock that jumps** (amendment 2026-12-24): a computer whose clock runs far ahead by mistake
would make every version look older than 60 days and lose them all in one clean up. So the tree
remembers the time it last saw (`history/clock.json`, under the tree's lock, written about once an
hour at most). Nothing is removed by its age for 3 days when there is no such record yet or it
cannot be read, when the time lies more than 30 days after the last one, or more than a day before
it. The limits by number and size hold all the time. The price: after a long pause of the app old
versions stay a few days longer, and an app that never runs for 3 days within a month removes
nothing by age. A clock that stays wrong for more than 3 days still removes them.

### IDs, rename, trash, restore, deleting
- **Rename:** the ID stays, so do the versions.
- **Trash:** deleting a note keeps its versions, as the trash keeps its text; the page is not
  offered for a note in the trash.
- **Restore from the trash under a new ID:** the versions move along (`HistoryStore::carry_over`,
  `rename_no_replace`, never over a file there).
- **Gone for good** (out of the list and the trash: Hangar empties its trash, a file removed by
  hand): the versions go with the next list of that scope (`prune_own_data`, at most once a minute
  per scope) and at the next start (`clean_up_versions` over every scope this run can name). Only
  while both indexes of the scope are usable, as for categories and pins: under a set aside index
  the real IDs live only in the broken copy, and nothing is removed then. Hangar Note itself has no
  "delete for good"; the trash is Hangar's, and its emptying reaches the versions this way.
- **ID change by a rebuilt index** (derived IDs, [[0005-shared-notes-folder]]): the old ID's
  versions are orphans and go once the index is usable again, as the categories' entries do.

### Privacy
- Versions stay on this PC, under the user's profile (the data folder inherits its ACL on Windows,
  0700 folders and 0600 files on Unix), and never travel: not in the notes folder, not in a synced
  folder, not over IPC beyond the page of one note in the notes area.
- **Team notes:** the notes this service writes are Hangar's private notes, general and per project
  ([[0002-hangar-notes-takeover]]). Shared, encrypted team notes are not written by Hangar Note yet;
  when they come, they must get no plaintext versions unless sealed like the notes themselves.
  Done by [[0023-earlier-versions-of-shared-notes]] (2026-11-30): their versions are the sealed
  files themselves, in this tree under `shared-<vault id>`, with the same rules, limits, switch and
  "Delete all".
- **Switching off** (settings) keeps no new versions and leaves the kept ones; "Delete all earlier
  versions" in the same section removes every version of every note after one question
  (`delete_versions`), also while switched off.

### Bringing a version back
- `restore_version(folder, id, version, expected)`, the notes area only: read only refuses with
  `read-only`, switched off with the new code `versions-off`; the version is read (`not-found`,
  `invalid-id`, `invalid`); a note on the desktop is `on-desktop`; the text now is read, checked
  against `expected` (`changed`) and kept as `r` (above); then `NotesService::write` as the notes
  area (`Editor::Hub`) with `expected`, the version the page showed: `changed` when the note
  changed meanwhile, `on-desktop` when it went onto the desktop meanwhile. The answer is the note
  as it is afterwards (`OpenedNote`), so the notes area's next save carries the new version.
- **No unsaved text is lost:** the page opens like the trash, after the open note was saved
  (`leaveFor`); a note that cannot be saved keeps the window where it is. A sticky note asks for its
  page only after its own save (`saver.flush`). Its note is on the desktop, where the notes area
  never writes; the page offers "Edit here" (`from_desktop`, the sticky note saves and closes
  first), then the restore. A change made meanwhile anywhere is refused as `changed`, the page says
  so calmly and loads again.

### Interface
- **Notes area:** "Earlier versions" with a clock icon in the open note's "…" menu (also while read
  only, to look). A page like the trash (Escape and "Back" return; `View` `versions`, no sidebar
  place): the note's title, the versions newest first, each with its time relative and in full,
  a mark for the unusual kinds ("Before a large deletion", "Before restoring", "Changed in another
  app") and its first line the note lacks now (`history::distinct_line`). A version holding exactly
  the text now is left out. The chosen one shows read only beside the list (stacked below 720 px):
  lines that come back marked in green (`ins`), lines that would go struck through in red (`del`),
  unchanged runs folded to three lines of context, counts above (`src/versions.ts`, `lineDiff`,
  `foldUnchanged`). One button "Restore this version" with the sentence that the text now is kept.
  Done, the note shows the restored text and the notice "The version from … is back. What was
  there before is under Earlier versions."
- **Sticky note:** "Earlier versions" in its menu: it saves, then `show_versions` hands
  `HubRequest::Versions { folder, id }` to the notes area, which opens that note's page. The note
  comes from the window's label, never from the window's word; `LinkGate` limits it as a link.
- **Settings:** "Earlier versions": the switch "Keep earlier versions of notes" (on by default,
  `keepVersions` in `settings.json`, own command `set_keep_versions`, kept by the settings page's
  save) with one sentence on what and where, the count and size kept, and "Delete all earlier
  versions" with one question.
- No key combination: the menu keys reach the item, and no Ctrl+letter is free in a text field.

### Commands and rights
| Command | Window | Why |
| --- | --- | --- |
| `list_versions(folder, id)` | notes area | the page; names, times, kinds, sizes, a line, the note's text and version; never a path |
| `read_version(folder, id, version)` | notes area | the preview |
| `restore_version(folder, id, version, expected)` | notes area | the notes area is the editor of notes not on the desktop |
| `delete_versions()`, `versions_summary()`, `set_keep_versions(enabled)` | notes area | the settings live there |
| `show_versions()` | sticky note | its one way to the page; it carries nothing, the note comes from the label |

Each command checks its window (`hub_only`, `sticky_of`), the scope key and the ID
(`NotesService::key`, `history` checks both again before a path is built), and the version's
name. Capabilities: `hub.json` gets the six `allow-*`, `note.json` `allow-show-versions`
(`src/securityConfig.test.ts`).

### Texts
`versions.*` and `settings.*Versions*` in the twelve languages; one changelog entry for 0.4.0.

## Consequences
- A save reads the replaced file once more under the scope lock (at most 1 MiB, copied in memory)
  and, about every ten minutes per note and after the scope lock is free, writes one more file to
  the data folder. While the tree is busy that version is skipped: rarely, since every holder keeps
  the lock for one note folder only. The list of a note's versions
  reads up to 50 files (at most 50 MiB in the worst case) on a blocking thread.
- **Known limit (security review H1):** at most 2000 entries of a note folder are looked at. More
  than 2000 foreign files in one note's folder (nothing Hangar Note makes) can hide versions from
  "Delete all", the removal of a note gone for good and the 60 day limit. The count and size in the
  settings look at no more than 20 000 note folders, as a sweep (H2).
- **Known gap (second security review H1):** a version kept just after its save can land after
  "Delete all", after the note left for good or after its versions moved to a new ID; it then
  stays under the old ID until the next sweep, listing or start removes it as an orphan, at the
  latest after 60 days.
- **Known gap (second security review H2):** should the app end between a save and the keeping of
  its version, that one version is missing; the new text is on disk. This is the price of never
  keeping a version under the scope lock.
- `NotesStore::write_note_replacing` is the one write path with a hook; `write_note_checked` keeps
  its behavior (without `expected`, a replaced file that cannot be read stops nothing).
- An older build ignores `history/` and drops `keepVersions` from `settings.json` when it writes it
  (the default, on, applies again).
- Typing away a few words within ten minutes of the last version and saving is not kept; neither is
  Hangar Note's own last text when Hangar replaces it before Hangar Note reads or writes the note
  again (the editor that held it still shows it with "changed", [[0005-shared-notes-folder]]).
- A note restored from the trash under a new ID in a scope whose index is set aside keeps its
  versions under the old ID until the index is usable; they are orphans then and go.
- Hand checks after building (no app was started in this work):
  - Type in a note for more than ten minutes: one version per ten minutes; select all and delete,
    save: the page shows "Before a large deletion" and brings the text back with one click; the
    page then offers the version "Before restoring", which undoes it.
  - A sticky note's "Earlier versions": the notes area opens the page; "Edit here" closes the
    sticky note after saving; restore works.
  - Change the note in Hangar while Hangar Note shows it: after the reload a version "Changed in
    another app" appears (at most one per ten minutes).
  - Restore while Hangar changed the note a moment before: the calm notice, the page loads again,
    nothing written.
  - Settings: switch off (no new versions, the old ones stay listed), "Delete all earlier versions"
    (the question, then none); after a restart the switch stays off.
  - Delete a note, empty Hangar's trash: its versions go at the next list of that scope or start.
  - The folder `%LOCALAPPDATA%\com.feoren.hangar-note\history` holds only `<scope>/<id>/<ms>-<k>.txt`
    and `.lock`; Hangar's notes folder holds nothing new.
  > [!question] Unverified
  > Not run in the real app (no app start during this work): the page, the sticky note's request,
  > `from_desktop` from the page, and the timing of the start's clean up on a large tree.

## Evidence
- Owner request of 2026-11-29 (quoted in the context).
- Code: `crates/hangar-note-core/src/history.rs` (store, `plan`, `big_cut`, `distinct_line`,
  limits, tests), `notes.rs` (`write_note_replacing`), `service.rs` (`write`, `noticed`,
  `list_versions`, `read_version`, `restore_version`, `delete_all_versions`, `versions_summary`,
  `clean_up_versions`, `prune_own_data`, `restore`), `settings.rs` (`keep_versions`),
  `requests.rs` (`HubRequest::Versions`), `lib.rs` (`history_dir`), `channel/mod.rs`;
  `src-tauri/src/commands.rs`, `lib.rs`, `windows.rs`, `build.rs`, `capabilities/hub.json`,
  `capabilities/note.json`; `src/versions.ts`, `src/VersionsPage.tsx`, `src/VersionsSection.tsx`,
  `src/useNotesArea.tsx`, `src/NotesArea.tsx`, `src/NoteWindow.tsx`, `src/NotesSettings.tsx`,
  `src/api.ts`, `src/errors.ts`, `src/PopupMenu.tsx` (`data-menu-key`), `src/styles.css`.
- Checked on 2026-11-29 in the README harness (`tools/readme-shots`, check scene `versions`,
  `--scene versions --out <dir under tests/.tmp>`, headless Edge, 1296 px): the page of the
  release checklist, light and dark, English and German; the list with the kind marks and the
  distinct lines, the comparison with two lines coming back and one going, the folded run and the
  button. Images deleted after viewing.
