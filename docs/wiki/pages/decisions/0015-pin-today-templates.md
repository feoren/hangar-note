---
title: "ADR 0015: Pinned notes, the note of today and templates"
type: decision
status: accepted
superseded_by:
tags: [notes, storage, locking, cli, tray, jump-list, ui, i18n]
sources: []
created: 2026-11-29
updated: 2026-11-29
---

# ADR 0015: Pinned notes, the note of today and templates

## Context
The owner ordered three functions on 2026-11-29 ("bau alles ein"):

1. **Pin notes to the top:** important notes stay at the top of the list, whatever their last
   change; pinned and let go from the row's menu or a button on the row; pinned ones on top,
   among themselves by their last change.
2. **Note for today:** one click opens the note of the local day, titled with the date in the
   app's language; tomorrow there is a new one automatically. Ways in: a button in the notes area,
   the tray, the jump list and `hangar-note today`. A new note of today left empty leaves nothing
   behind ([[0012-one-click-note]]).
3. **Templates for new notes:** blank, checklist, meeting and day plan built in, in all twelve
   languages; the person's own saved from a note ("Save as template"), renamed and deleted. A new
   note stays one click without a question; the choice comes through a small arrow beside "+".

What holds already: Hangar Note writes Hangar's private notes folder together with Hangar
(contract "notes-shared 1", [[0005-shared-notes-folder]]), and Hangar parses `folder.json` and
`trash.json` with `deny_unknown_fields`, so nothing of Hangar Note's goes into Hangar's files.
Hangar Note's own data about notes lives in its data folder, each change a read, modify, write
under `.<file>.lock` (`fsio::take_lock`), never written from a copy in memory
([[0011-categories]], [[0009-native-sticky-window]]). The notes area makes a quick note only once
something is typed (a draft with `id: null`, `useNotesArea.tsx`).

## Options

### Where pins and the note of today are kept

| Where | Advantage | Disadvantage |
| --- | --- | --- |
| A field in `folder.json` | travels with the notes | Hangar's `deny_unknown_fields` re-adopts every note under new IDs; ruled out by the contract |
| A field per note in `meta.json` (as `pinned`) | one file, already locked | `MetaFile` and `NoteLook` keep no unknown fields, so any older build of Hangar Note writing `meta.json` (an installed 0.3.0 beside 0.4.0, a step back) erases every pin without a trace; the same reason that took categories out of it ([[0011-categories]]) |
| A field in `categories.json` | locked, keeps unknown top fields | mixes two features in one file; an older build keeps the field but never cleans it up |
| **`marks.json` of its own (chosen)** | no older build touches it; unknown fields kept; the same lock and write pattern; pins and the record of today's note are both "marks on a note by scope key and ID", cleaned up together | one more small file |

### How the note of today is found again

| Rule | Advantage | Disadvantage |
| --- | --- | --- |
| By its title alone | needs no record | a renamed note of today is lost and a second one made; a note the person titled like a date by hand is taken over |
| By a record alone (day and note ID) | survives any rename | the record is local: on a second PC (notes synced by Hangar Drive, [[0006-sync-through-hangar-drive]]) or after a lost `marks.json` a second note of the same day appears |
| **The record first, the exact title only without one (chosen)** | a renamed note is found by its ID; a note another PC made today is found by its title and then recorded | a note titled exactly like today's date in the app's language, made by hand, counts as today's; harmless, it is what that title says |

### Where the note of today opens

| Where | Advantage | Disadvantage |
| --- | --- | --- |
| A sticky note, as `new` | lighter window | a note open in the notes area would change its editor under the person's typing; an empty or untouched new note needs the backend's blank tracking extended to template texts |
| **The notes area (chosen)** | one place for the whole rule; the draft model makes a note only once something is typed, so an untouched note of today, blank or with the day plan, leaves nothing; the person sees it among the notes | the notes area's window is heavier ([[0010-stay-on-tauri]]); a note of today that sits on the desktop is brought to the front there instead |

### Templates

| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| Built-in texts | in the twelve dictionaries (`templates.*Text`) | translated with every other UI text; no file to keep | a text change needs a release |
| | in `templates.json` | editable | twelve languages per template in a data file; an older build cannot add new ones |
| Own templates | **`templates.json` of its own (chosen)**, same pattern | Hangar never sees it; older builds never touch it | none worth naming |
| Saving from a note | **the backend reads the saved note** (`save_template`) | no 64 KiB text over IPC; the template is the note as it is on disk (the open note is saved first) | none |
| A taken name | **the next free number ("Weekly 2")** | saving twice never fails | two similar names; renaming fixes that |
| Day plan for the note of today | **a setting, blank by default** | a fresh day starts empty, as "New note" does; the day plan when the person wants it | one more setting |

## Decision

### Storage
- **`marks.json`** and **`templates.json`** in Hangar Note's local data folder beside
  `meta.json`; with a development root (`HANGAR_NOTE_NOTES_ROOT`) inside that root as
  `.hangar-note-marks.json` and `.hangar-note-templates.json` (`lib.rs`, `open_notes`). Hangar and
  Hangar Drive never read or write them.
- Format version 1, pretty JSON:

  ```json
  { "version": 1,
    "pinned": { "<scope key>": ["<note id>"] },
    "today": { "day": "2026-11-29", "note": "<note id>" } }
  ```

  ```json
  { "version": 1,
    "templates": [ { "id": "<uuid v4>", "name": "Weekly review", "text": "# Week\n..." } ] }
  ```

  Unknown fields at the top (and in each template) are kept and written back.
- **Every change is one read, modify, write under `.marks.json.lock` or `.templates.json.lock`**
  (`docfile::DocStore`, the pattern of `categories.rs` made generic for the two new files; 2 s
  wait, then `io`). Reading needs no lock (atomic writes). The marks are read anew when the
  note of today is looked for, and every change starts from the file as it is; the list shows
  the copy last read or written (only this app's single instance writes the file), as the
  categories do. The templates are read on start, on window focus and after each change.
- Both files are untrusted: scope keys that are not one (`notes::is_folder_key`), IDs that are not
  canonical lowercase UUIDs, a day that is not `YYYY-MM-DD` of the calendar (years 2000 to 9999),
  template names that break the rules below, duplicate template IDs or names and texts over the
  limit are dropped on read. A file that is not JSON, of another version or shape, or past its
  read limit (`marks.json` 2 MiB, `templates.json` 24 MiB, room for fifty full templates escaped
  at worst) is set aside as `<name>.broken-<millis>` before the next write, never overwritten
  unseen; while read only it stays where it is. A change that would write more than the read
  limit is refused with `too-large`. A file that cannot be read at all (rights, a disk error)
  ends a change with its code instead of being written over from the copy in memory, which may be
  older than the file (`DocStore::change`, review finding of 2026-11-29; `categories.rs` keeps its
  own behavior).

### Read only
While another Hangar Note holds the writer lock or the folder cannot be locked, pinning, saving,
renaming, deleting and restoring templates and making a note of today are refused with
`read-only` before any file is touched (`NotesService::check_writable`). Finding the note of today
works, but a note found by its title is not recorded. The pin menu item and the row's pin button
are not offered; "Save as template" neither.

### Pinned notes
- A pin names a note by **scope key and note ID**; a rename keeps the ID, so the pin stays.
  Deleted into the trash the pin stays, so a restored note is pinned again; restored under a new ID
  it goes along (`NotesService::restore`, `Marks::carry_over`).
- **Orphans** are cleaned up exactly as the categories' ([[0011-categories]], "Notes that change"):
  when a scope is listed while the notes can be written and both of its indexes are usable, the
  pins of notes neither listed nor in the trash go (`NotesService::prune_own_data`, which now
  serves categories and marks, looked at closer only when an entry names a note the list does not
  show).
- `NoteRow` and the search hits carry `pinned`. The list shows pinned notes first, each group by
  its last change (`notes.ts`, `pinnedFirst` after `byLastChange`); the search keeps its order and
  shows the mark. A pinned row carries a small pushpin beside the desktop mark, named for screen
  readers and in its tooltip.
- Pinning and letting go: the row's context menu and the open note's "…" menu ("Pin to top",
  "Unpin"), and a toggle button among the row tools of hangar's narrow layout (the dense list of
  the wide layout leaves its tools to the menu, as for every other action). No new shortcut: the
  menu keys reach the item.

### The note of today
- The **day** is the window's local day (`templates.ts`, `localDay`), the **title** the weekday and
  the full date in the app's language (`todayTitle`, `Intl.DateTimeFormat` with `weekday: long,
  day: numeric, month: long, year: numeric`, white space made plain spaces): "Sonntag, 29.
  November 2026". It lives in **General**.
- **Finding it** (`NotesService::find_today`): the note recorded for that day in `marks.json` when
  it is still listed in General (not in the trash), found however it was renamed; else the newest
  note in General titled exactly with today's title, which is then recorded. Only one day's record
  is kept: tomorrow the record names nobody, so tomorrow's click makes a new note; the earlier
  day's note is an ordinary note from then on.
- **Looking writes (security review N2)**: `find_today_note` is a lookup, yet it may write
  `marks.json`: a note found by its title is recorded for that day. Accepted, because the write is
  the same read, modify, write under the lock as every change of the file, happens only while the
  notes can be written, changes nothing but the one record of the day (never a note, never
  Hangar's files), names only a note that is listed in General, and is idempotent (a second
  lookup finds the record and writes nothing). The command is the notes area's alone; a window
  that calls it in a loop rewrites at most that one small record. Without the write, every click
  on a second PC would search by title again and a renamed note would be lost there.
- **Opening it**: the notes area shows General and opens it; one on the desktop comes to the front
  there as well. Without one, a **draft** titled with the date opens, its text blank or the day
  plan (setting below). The draft becomes a note only once something is typed: the first change
  calls `create_today_note`, which makes it in General in the color of new notes and records it,
  or answers the one that exists meanwhile (made elsewhere, found by its title) with `existed:
  true` (review finding M1, 2026-11-29). A note that existed is never written over: the notes area
  shows it, puts what was typed into the draft below its text after a blank line (only when that
  is more than the draft's start, `notes.ts` `mergedDraft`) and saves that with the version it
  read, so a change made meanwhile is refused as `changed`; it does not count as a new note, so
  emptying and leaving it never deletes it. A draft left as it began leaves nothing; a note of
  today made here and emptied again goes when it is left, as a quick note does. Its title stays
  the date: it is not "auto titled".
- **Ways in**: the calendar button left of "+" in the list's top (tooltip "Open the note for today:
  <date>"), "Note for today" in the app menu's File, the tray's "Note for today", the jump list's
  "Note for today" (`hangar-note today`), and `hangar-note today` itself. The tray, the jump list
  and the command line send `HubRequest::Today` to the notes area (`requests::plan`,
  `windows::open_today`); the notes area works out the day and the title, so all ways agree.
  Contract: [[local-channel]], "Command line".
- **Setting**: "A new note for today starts" blank (default) or with the day plan
  (`todayTemplate` in `settings.json`, `blank` or `day-plan`, anything else reads as blank; sent by
  the settings page with the other settings). Blank by default: a new day starts as "New note"
  does, and structure is the person's choice.

### Templates
- **Built in**: blank, checklist, meeting and day plan, their names and texts UI texts in the
  twelve languages (`templates.*`); each text starts with a heading, so a note made from it takes
  that heading as its title once it is left, as every quick note takes its first line.
- **Own**: at most 50, a name by the rules of note titles at most 40 characters and unique without
  regard to case (`template-exists` on a rename), a text of at most 64 KiB UTF-8
  (`template-too-large`), `template-limit` past 50. "Save as template" in the row's menu and the
  open note's "…" menu saves the note as it is on disk (the open note is saved first) under its
  title cut to 40 characters, a taken name getting the next free number.
- **Choosing**: "+" stays one click for a blank note. The small arrow beside it opens "New note
  from template": the four built-in ones, the person's own under "Your templates", and "Manage
  templates", which opens the settings. A choice starts a draft with the template's text in the
  shown level's folder; it becomes a note only once something is typed, so a template opened and
  left unchanged leaves nothing.
- **Managing**: the settings list the own templates as fields to rename in place (Enter or leaving
  the field saves, Escape restores) with a delete button each; a delete offers "Undo" beside the
  list (`restore_template`, back at its place, a name taken meanwhile numbered).
- **What a window sees (security review N1)**: templates go to the notes area as `TemplateView`
  (ID, name, text), never with the fields of a newer build. A delete answers only the template's
  ID and place; the backend keeps the deleted template with those fields in memory (the last 20,
  for this run), and "Undo" names the ID, so no window ever hands a template, or fields of its
  own, back to be written.

### Commands
Eight, the notes area (`hub`) only, each with its `allow-*` permission in `capabilities/hub.json`,
nothing for the sticky notes (`note.json` unchanged): `set_note_pinned`, `find_today_note`,
`create_today_note`, `list_templates`, `save_template`, `rename_template`, `delete_template`,
`restore_template` (by ID). Errors are fixed codes as every command's; new ones: `template-exists`,
`template-limit`, `template-too-large`. The tray's texts gain `today` (`TrayLabels`, sent by the
notes area in its language).

## Consequences
- Pins, the record of today's note and own templates stay on this PC, as colors and categories
  do; Hangar Drive syncs Hangar's notes folder only. On a second PC the note of today is found by
  its title.
- An older Hangar Note ignores `marks.json` and `templates.json` and keeps them; one that writes
  `settings.json` drops `todayTemplate`, and the default (blank) applies again.
- A note of today made in this run and left empty when the app quits goes, as an empty new note
  does ([[0012-one-click-note]], R1): `create_today` puts only a note it made into a set in memory
  (`new_today`, apart from the auto titled ones, since its title stays the date), and
  `remove_empty_new_notes` checks that set by the same rule (under the editor lock, empty once
  trimmed). Deleting it or a rename by the person takes it out of the set; a note of today found
  rather than made, or one left from an earlier run, stays even when empty.
- A note of today that existed and sits on the desktop is not written from the notes area (its
  sticky note is its only editor): it comes to the front there, and what was typed into the draft
  stays held in the notes area with "Copy as Markdown" (security follow-up, 2026-11-29).
- A race between processes can give two notes of today without losing a word: should Hangar
  Drive bring another PC's note of today into General exactly between this app's lookup and its
  creation (`find_today` and `create_note` are not one step under the scope lock), both notes
  exist with the same title; the record names this app's one, the other stays an ordinary note.
- If the app's language changes during the day and the record is lost, today's note is no longer
  found by its title and a second one is made.
- To check by hand after installing a build: the tray's and the jump list's "Note for today",
  `hangar-note today` with and without a running app, a note of today on the desktop, a note
  pinned and restored from the trash, a template saved, renamed, deleted and undone.

## Evidence
- Owner request of 2026-11-29 (quoted in the context).
- Code: `crates/hangar-note-core/src/docfile.rs`, `marks.rs`, `templates.rs`, `service.rs`
  (`set_pinned`, `find_today`, `create_today`, templates, `prune_own_data`), `settings.rs`
  (`TodayTemplate`), `cli.rs` and `requests.rs` (`today`); `src-tauri/src/commands.rs`, `tray.rs`,
  `jumplist.rs`, `windows.rs` (`open_today`); `src/templates.ts`, `src/notes.ts` (`pinnedFirst`),
  `src/useNotesArea.tsx`, `src/NoteParts.tsx`, `src/TemplatesSection.tsx`.
- Checked on 2026-11-29 in the README harness (`tools/readme-shots/mock.ts`, headless Edge): the
  pinned row in the hangar look and the pin on a paper card, the calendar and the split "+" in the
  list's top at 1296 and 760 px, light and dark, German; the settings with the start of today's
  note and the own templates.

  > [!question] Unverified
  > The tray item, the jump list task and `hangar-note today` were not run in the real app (no app
  > start during the work); they reuse `deliver` and the jump list writer of
  > [[0012-one-click-note]], which were measured there.
