---
title: "ADR 0079: A symbol per note"
type: decision
status: accepted
superseded_by:
tags: [notes, list, design, data]
sources: []
created: 2026-12-26
updated: 2026-12-26
---

# ADR 0079: A symbol per note

## Context
A list of notes is found faster by shape than by reading titles. Color already groups; a sign
before the title tells single notes apart. Hangar shows the same files and must not see anything
new in them ([[0005-shared-notes-folder]]).

## Options
| Option | For | Against |
| --- | --- | --- |
| A fixed set of own drawn signs, kept in `marks.json` (chosen) | same style as the app, takes the theme's color, readable at 14 px, Hangar unaffected | a limited choice |
| Emoji chosen in the app | many, drawn by the system | looks differ per system, color competes with the note color; a title can already carry any emoji, which Hangar shows as well |
| A symbol font | many signs | a new dependency and a foreign style |

## Decision
- 24 signs in four themes of six (Work, Everyday, Marks, Things) plus "No symbol". No emoji
  picker: who wants an emoji types it into the title.
- Stored as a name in `marks.json` (`symbols`: scope, note, name), read, changed and written under
  its lock. A name a newer version wrote is kept and not shown. The names are listed once in
  `src/symbols.json`; a test holds the backend's list to it.
- The sign follows the note through rename and the trash, and goes when the note is locked or gone
  for good. Archived notes keep it.
- Chosen from the note's menu and the list's context menu ("Symbol …", a grid moved with the arrow
  keys) and, by name, from the command search. Sticky notes show it but do not offer the choice.
- Shown before the title in the list, on Paper cards, in the archive, the notes for later, Today,
  tasks, calendar, the quick search, the note's head, tabs and sticky notes. An image with the
  sign's name, so screen readers read it with the title.
- Private notes only. Team notes have no own data here, locked notes must not leave a trace
  outside their seal.

## Consequences
- An older build keeps `symbols` as an unknown field of `marks.json` and shows none.
- The sign does not travel with an export or to another computer unless `marks.json` does.
