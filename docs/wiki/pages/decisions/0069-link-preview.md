---
title: "ADR 0069: A preview of links between notes"
type: decision
status: accepted
superseded_by:
tags: [links, editor, accessibility]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0069: A preview of links between notes

## Context
To see what `[[Title]]` ([[0016-open-tasks-and-links]]) holds, the note had to be opened.

## Options

| Question | Option | For | Against |
| --- | --- | --- | --- |
| Sticky notes | no preview (chosen) | no window gets the right to read other notes | the preview is missing there |
| Sticky notes | a read command for linked notes | same everywhere | a sticky window could read any private note by its title |
| Locked notes | shown like a missing note (chosen) | their titles stay secret | no word that it is locked |
| Locked notes | "Locked" | says why | tells that a note of that title exists |

## Decision
- One box in the notes area, for links in the editor and the preview, after 400 ms of rest or
  with Alt+Shift+Enter; Escape, typing, scrolling and a press elsewhere close it.
- Title, the first lines in the existing quiet Markdown preview (no HTML, no images, nothing
  from the network) and the progress of its tasks. Web links get none.
- It reads with the existing `read_note`; no new right. Only the newest request is shown.
- Locked notes are not among the titles the window knows, so a link to one says that there is no
  such note.
