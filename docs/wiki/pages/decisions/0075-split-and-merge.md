---
title: "ADR 0075: Splitting and merging notes"
type: decision
status: accepted
superseded_by:
tags: [notes, data-loss, ui]
sources: []
created: 2026-12-26
updated: 2026-12-26
---

# ADR 0075: Splitting and merging notes

## Context
A long note grows a part of its own, and several short ones belong together. Both mean writing
several files that Hangar may write at the same time.

## Options

| Question | Option | For | Against |
| --- | --- | --- | --- |
| Where the writes live | the core (chosen) | one order, tested step by step | three new commands |
| Where the writes live | the window, with the existing commands | no new command | the order is spread over the UI and cannot be crash tested |
| Text menu | a button in the bar over a selection (chosen) | keeps the native menu with paste and spelling | not the right-click menu |
| Text menu | an own right-click menu | as asked | loses paste and spelling suggestions, needs a clipboard permission |

## Decision
- **The one rule:** whatever stops in between, text is at most there twice, never missing. The new
  note is written first and whole; only then is text taken from an old one, each time only while
  its file is at the version that was read; old notes go into the trash, never for good.
  `restructure_tests.rs` stops every step with an error and as a crash.
- **Splitting:** the selection, or without one the section under the heading above the cursor,
  becomes a note beside the old one (same folder and color), a `[[Title]]` in its place. The window
  sends the whole text in three parts; the core takes nothing unless they are the file's text.
  The title is the first heading or line, without brackets, numbered if taken.
- **Merging:** the notes chosen in the list, in its order, each under `## Title`; an unclosed code
  fence is closed so it cannot swallow the next note. The new note lies beside the first, takes
  its color, a pin if one was pinned and every category. Links naming a source name the new note.
  A source changed meanwhile stays; if none could go, the new note goes again. A heading in a
  source's first line that says its title is not repeated; a `#tag` there stays. At most 100 notes
  at once.
- **Refused:** a note on the desktop (its sticky note is its editor), and merging across projects
  when a note of another project links images or files (they lie in that project's folder).
  Shared and locked notes are not in these lists.
- **Undo** is kept by the core for the last ten steps of this run. It first checks that the notes
  are as it left them and writes nothing otherwise; then the old text comes back before the new
  note goes. A source that came back with another text than the one that went keeps the new note.
- **Locking** a note drops all that "Undo" keeps, since a chain of steps can hold its text under
  other notes; "Undo" then says that something changed. It also takes the title out of the link titles
  turned down. Splitting, merging, undo and locking never run at once.

## Consequences
- Commands `split_note`, `merge_notes`, `undo_restructure`, for the notes area only.
- Reminders follow the tasks: what was shown and put off moves to the task's new key on splitting,
  merging and undo (`reminders::carry`).
- An archived note that is merged becomes part of a note that is not archived.
- Locking a note does not reach the earlier versions of the note it was split off from, nor the
  trashed sources of a merge; the dialog says so.
- Links to a split note keep naming it; a link to a part of it cannot exist.
