---
title: "ADR 0073: A page to clean up notes"
type: decision
status: accepted
superseded_by:
tags: [notes, trash, archive]
sources: []
created: 2026-12-26
updated: 2026-12-26
---

# ADR 0073: A page to clean up notes

## Context
Empty, doubled and forgotten notes pile up and nobody looks for them by hand.

## Options

| Question | Option | For | Against |
| --- | --- | --- | --- |
| Equal notes | same text apart from blank space (chosen) | no false alarm | misses near copies |
| Equal notes | similarity measure | finds more | invites deleting notes that differ |
| Last opened | own `opened.json`, the day only (chosen) | at most one write a day and note, Hangar's files untouched | starts empty |
| Last opened | file access time | nothing to store | unreliable on Windows, changed by sync and scanners |
| Delete | only chosen notes, into the trash, with their file version (chosen) | a note changed meanwhile stays | a new look may be needed |

## Decision
- Three groups: empty, same text, neither opened nor changed for 180 days. A note without a
  recorded opening is judged by its last change and says so.
- "Same text" ignores line ends, blanks at line ends, runs of blank lines and runs of blanks within
  a line. Indentation counts. A text that may hold code (a backtick, `~~~`, a line beginning with a
  tab or four spaces) is compared as written, apart from line ends and blank lines at its end: in
  doubt two notes differ.
- Nothing is chosen beforehand. Chosen notes can go into the archive or the trash, with "Undo".
  The trash takes a note only while its file is as the page read it. The archive does not check the
  version: it moves no file, nothing is lost and the note comes back with one click.
- Pinned, inbox, put away, open tasks, reminders, images or attached files and links from other notes are named on
  the row. A note on the desktop cannot be chosen.
- Only the notes folder is read, so locked, shared and team notes never appear. Archived notes are
  left out.
- The look runs on a thread of its own with the limits of the search, can be stopped, and a newer
  look ends an older one. It looks again when the notes change, so a note locked
  elsewhere leaves with its title and text. The page shows a group 100 rows at a time.
