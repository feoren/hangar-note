---
title: "ADR 0029: Importing notes from a Markdown folder"
type: decision
status: accepted
superseded_by:
tags: [notes, import, security, ui, performance]
sources: ["[[import-timing-measurement]]"]
created: 2026-12-03
updated: 2026-12-18
---

# ADR 0029: Importing notes from a Markdown folder

## Context
People who come to Hangar Note keep their notes elsewhere, most often as a folder of Markdown
files (an Obsidian vault, a notes folder of another app, a docs folder). Without an import they
copy note by note. The folder is foreign data: any file name, any size, any encoding, links and
junctions, network shares and cloud placeholders. The import must never change it, must make the
notes the way every other note is made ([[0005-shared-notes-folder]]: Hangar writes the same
folder, under the scope lock), and must stay within the limits the app already has (1 MiB per note,
5000 notes per scope).

Out of scope: importing Windows Sticky Notes (their store is a SQLite database of the Microsoft
Store app, a format of its own; decided later in [[0031-sticky-notes-import]]), images and attachments (a non-goal of
[[0001-foundation]]), and anything that syncs.

## Options

### Who chooses and keeps the folder

| Option | For | Against |
| --- | --- | --- |
| The backend opens the folder dialog and keeps the chosen folder; the window gets a token | the window never names a path, so a compromised page can import nothing it was not given; the run imports exactly what the preview showed | one small session state in the backend |
| The window gets a dialog permission and passes the path to both commands | fewer lines | a `dialog:` permission for the hub, and a path from the window that each command must distrust |
| The run takes the path again and re-validates it | stateless | the window could swap the folder between preview and run |

### Front matter

| Option | For | Against |
| --- | --- | --- |
| Remove it only when every key is a known one (`title`, `tags`, `aliases`, `date`); keep it otherwise | the common Obsidian block goes, anything that may matter to the person stays as text | `tags` are lost when removed (no tags in Hangar Note) |
| Always remove | clean notes | loses data the app cannot represent |
| Always keep | nothing lost | every Obsidian note starts with a YAML block |
| A YAML parser dependency | exact | a dependency for a few lines of `key: value`; the reader needed is tiny and bounded |

### Links

| Option | For | Against |
| --- | --- | --- |
| Rewrite `[[target]]`, `[[target|alias]]` and `[[target#heading]]` to `[[Title]]` when the target names exactly one imported file (by its path, or by a unique file name); keep everything else and count it | links keep working in the app's format | alias and heading are lost (the app's links have neither) |
| Keep all links as written | nothing changes | links to a file name that is not the title do not resolve |

### Duplicates

| Option | For | Against |
| --- | --- | --- |
| Same title (any case) and same text up to trailing white space, against the scope and within the import | a second import adds only what is new, no new file | an edited note comes in again beside the old one |
| A record of imported files | exact | a new file format for a one-time step |

### Categories from subfolders

| Option | For | Against |
| --- | --- | --- |
| No | categories are few, global and flat ([[0011-categories]]); a vault has dozens of nested folders | the folder structure is not kept |
| One category per top folder | some structure | dozens of categories at once, the 50 limit, names that clash with existing ones |

### Speed

| Option | For | Against |
| --- | --- | --- |
| `NotesStore::create_notes`: up to 32 notes (and at most 4 MiB of text) under one hold of the scope lock, `folder.json` written once per batch | linear; 1000 notes in 2.6 s, 5000 in 13 s | one more store method |
| `create_note` plus `write_note` per note | no new store code | `folder.json` rewritten per note, so quadratic: 3000 notes took 146 s |

## Decision

### Core (`crates/hangar-note-core/src/import/`)
- `check_source(root, notes_root)`: absolute, not remote by its text (`vault::git::is_remote`),
  not on a drive letter mapped to a share (`access::on_network_drive`, `GetDriveTypeW`, which
  opens nothing), not a cloud placeholder by its attributes (`not-downloaded`), a plain folder
  (`fsio::is_regular_dir`, no link or junction), local once resolved (`vault::git::is_local_dir`,
  the helper `branch.rs` now uses as well), and neither the notes folder nor inside or around it.
  Checked in the preview and again in the run; it answers the folder as resolved.
- `walk::scan`: recursive, `.md` and `.markdown` only, each folder listed in full and sorted by
  name. Hidden entries (a leading dot; on Windows the hidden or system attribute) are skipped
  silently. Cloud placeholders (`FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`, `RECALL_ON_OPEN`,
  `OFFLINE` on the listing's entry, checked before the link check since a placeholder is a reparse
  point too) are named `not-downloaded` and never opened or listed, so nothing is downloaded.
  Links, junctions and reparse points are never followed and are named as a problem. A file named
  like a Windows device (`CON.md`, `naming::is_reserved_on_windows`) is named `reserved-name` and
  never opened. Limits: depth 16 (`MAX_IMPORT_DEPTH`), 5000 files (`MAX_IMPORT_FILES`, one scope's
  notes), 64 MiB of Markdown (`MAX_IMPORT_BYTES`, what one search reads at most), 50000 entries
  looked at (`MAX_IMPORT_ENTRIES`, ten per note, so a drive chosen by mistake ends soon). A file
  over 1 MiB is skipped with a reason.
- Reading a file (`walk::read_within`): `fsio::open_regular` (no reparse point once opened), then
  on the open handle one name only (`fsio::name_count`, as for the scope's lock file: a hard link
  could name a file outside the folder) and, on Windows, the path the handle resolves to
  (`fsio::final_path`, `GetFinalPathNameByHandleW`) below the resolved chosen folder; otherwise
  the file is named `link`. A subfolder swapped for a junction between its listing and the read
  therefore leads nowhere (security review L1).
- Memory: the texts read (at most 64 MiB), the notes made from them, and at most as much again of
  the scope's notes that share a title with one of them; duplicates within the import are found
  by a SHA-256 of the text, not a second copy.
- Cancelling: the walk checks the flag before each entry, `plan::prepare` before each file;
  a stopped preview answers nothing, a run stopped while it still reads makes nothing.
- `text`: UTF-8 with or without BOM; invalid UTF-8 is skipped (`not-utf8`), never converted
  lossily; CRLF and a lone CR become LF, as captured notes do. Title: front matter `title:`, else
  the first `# ` heading outside fenced code, else the file name without extension; cleaned like
  every title (invisible characters out, control characters to spaces, 200 characters,
  `validate_title`). Front matter is read by a bounded line reader (200 lines, plain, quoted and
  double quoted scalars) and removed only when every key is a known one.
- `plan`: empty files are skipped; links converted as above; duplicates as above; once the scope's
  room (5000 minus its notes) is used up, every further note is named `scope-full`. The preview
  also estimates `folder.json`: `NotesStore::index_room` (bytes left below the 4 MiB it is read
  back with) against `NotesStore::new_entry_bytes` per note (the entry with the longest file name
  it could get); notes beyond are named `scope-full` before the run. In the run a batch whose
  index save fails as too large ends it with `scope-full` as well.
- Every line scanner reads a line once (security review M1): `markdown_images` takes the line's
  last `](` instead of searching the rest of the line again for every `![`; the link pass is the
  one of `links.rs`, front matter is bounded to 200 lines, the heading search is linear. A test
  times six hostile 1 MiB lines.
- `run`: the folder is scanned and planned again, then the notes are made in batches through
  `NotesService::create_imported` (`NotesStore::create_notes`: under the scope lock, a free file
  name created with `create_new`, the text written and synced, an index entry at the end of the
  order; a failed index save removes the files of the batch). No `meta.json` entry: imported notes
  show in the default color. The cancel flag is read before each batch; what was made stays and is
  counted. A full or read only scope, or a batch that failed as a whole, ends the run, the rest
  named as problems. After each batch the lock stays free for 25 ms (`BATCH_PAUSE`): Hangar asks
  for it every 10 ms and gives up after 2 s with "busy" (`notes_lock.rs` in Hangar: `LOCK_PAUSE`,
  `LOCK_TIMEOUT`), so it always gets a try between two batches (about 80 ms each); the pauses add
  about 4 s to 5000 notes (security review L2).
- Progress to the window at most every 200 ms (`ProgressGate`), and always the first and last
  step. At most 200 problems by name, the rest as a number.

### Backend (`src-tauri/src/import.rs`)
- One import at a time as an explicit phase (`Sessions`: `Previewing`, `Ready`, `Running`).
- `import_preview(folder)`: General or a project the app knows (`shared::project_folder`); opens
  the folder dialog on a blocking thread, titled in the app's language; scans on a blocking thread;
  keeps `{token, root, target}` and answers the preview with the token and the folder's last part
  (`import::shown_folder_name`: invisible and bidirectional controls out). `null` when the dialog
  was cancelled or the reading stopped. A preview while another reads or runs is `busy`.
- `import_run(token)`: only the token of the prepared import (`unknown-import` otherwise, also
  once it is older than 10 minutes, `SESSION_TTL`), one run at a time; runs on a blocking thread,
  sends `import-progress` to the hub, ends the session and tells the hub the notes changed.
- `import_cancel(token?)`: without a token it stops the reading of the preview under way (the
  window has no token before the preview answers; only the hub may call it, and there is one
  preview at a time, so no other command or state was needed); with a token it stops that run
  before its next batch, or drops that prepared import, which the window does when the dialog
  closes (security review L3).
- All three are hub-only (`capabilities/hub.json`, `hub_only`); no dialog or file system
  permission for any window. Errors reach the window as fixed codes (`not-local`, `not-a-folder`,
  `notes-folder`, `not-downloaded`, `busy`, `unknown-import`, the storage codes).

### Window
- File > "Import notes …", greyed out where nothing can be written; in the empty notes area a
  quiet link under "New note". The notes go where "New note" writes: the private notes, or the
  project at the Project level.
- `src/importFlow.ts`: the states `idle`, `previewing`, `ready`, `importing`, `done`, `failed` as a
  pure reducer, and the answers checked field by field. `src/ImportDialog.tsx`: a modal dialog with
  the counts, the target, the files left out (folded) and "Your folder stays as it is"; while the
  folder is read or notes are made, "Cancel" only, so the result is never lost. Names from the
  folder are isolated for bidirectional text (`<bdi>`, `unicode-bidi: isolate`).

## Consequences
- The source folder is only read: no write, rename or delete reaches it (tests compare its bytes
  and modification times before and after).
- A converted link loses its alias and heading, and removed front matter loses its tags, aliases
  and date. The preview counts both before the run ("Of these, without their display text or
  section", "Tags, aliases or dates removed from the front matter", from `Hints::trimmed_links`
  and `Hints::cleared_front_matter`), not per note.
- An edited note imported again comes in as a second note beside the first.
- On Windows a folder swapped for a junction after it was listed leads nowhere: entries are
  looked at without following links, and each file read must resolve below the chosen folder by
  its open handle. On Unix (not shipped yet) only the file itself is checked (`lstat` and the
  handle's device and inode); a folder on the way swapped for a symbolic link is not caught. To
  close before macOS or Linux ship: walk with `openat` and `O_NOFOLLOW | O_DIRECTORY` per folder.
- A file with a second name (hard link) is not imported. Tools that keep Markdown files as hard
  links (a package store's `node_modules`) are no notes vault; copying the folder helps.
- Files of cloud storage that are on the server only are named "not downloaded"; downloaded ones
  are still reparse points with a cloud tag, which `fsio::is_link_meta` refuses without reading
  the tag, so they are named "link" as well. Telling the tags apart is left for later. The window
  names the way out: the reasons read "a link or cloud file" and "only in the cloud", a preview or
  result with such a file adds "Is the folder in OneDrive or another cloud folder? Then copy it to
  a place outside it and import the copy." (`showsCloudHint`), and `not-a-folder` and
  `not-downloaded` for the chosen folder itself say the same. A folder in a cloud folder whose own
  entry is a reparse point is refused as a whole (`not-a-folder`).
- Imported notes appear in the list after the run; Hangar sees them through its own poll like any
  note made here.

## Evidence
- Own measurement ([[import-timing-measurement]]), release build on Windows 11: one note at a time
  200 notes 1.98 s, 1000 notes 20.9 s, 3000 notes 145.8 s; in batches of 32, 1000 notes 2.6 s,
  5000 notes 13.2 s; with the 25 ms pause after each batch, 5000 notes 16.5 s.
- `tauri-plugin-dialog` 2.8.4 provides `FileDialogBuilder::blocking_pick_folder` (the build
  compiles against it).
- `attrib +o` sets `FILE_ATTRIBUTE_OFFLINE` on a plain file on Windows 11 (own check), which the
  test of the `not-downloaded` reason uses.
  > [!question] Unverified
  > That the Windows folder dialog never offers a placeholder of a cloud folder as a resolved
  > local path; the core's checks hold either way. That reading the attributes of a listing never
  > recalls a placeholder (the cloud files documentation says only an open of the data does), and
  > that a downloaded OneDrive file or folder keeps its reparse point.

## Amendments

**Amendment 2026-12-18: Windows Sticky Notes.** The exclusion of Windows Sticky Notes above is
lifted by [[0031-sticky-notes-import]]: a second menu entry opens this dialog for a copy of the
Sticky Notes database. The two imports share the planning of duplicates and room (`settle`) and the
making of notes in batches (`make_notes`); the commands are the same (`import_preview` takes an
optional `source`).
