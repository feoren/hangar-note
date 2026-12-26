---
title: "ADR 0074: Show a note again later"
type: decision
status: accepted
superseded_by:
tags: [notes, list, marks]
sources: []
created: 2026-12-26
updated: 2026-12-26
---

# ADR 0074: Show a note again later

## Context
A note that matters next week is in the way today. The archive hides it for good, a reminder does
not take it out of the list.

## Options

| Question | Option | For | Against |
| --- | --- | --- | --- |
| Where | `marks.json` of Hangar Note (chosen) | Hangar sees the file unchanged; follows rename and restore like a pin | per computer |
| Where | a line in the note | travels with the note | changes the user's text for a view setting |
| Time | a calendar day (chosen) | midnight, clock changes and time zones need no arithmetic | no hour of the day |
| Notification | none (chosen) | a note put away should be quiet; hours belong to reminders | one has to open the app |

## Decision
- "Show again later" in the note's menu, the list's context menu and the command search: tomorrow,
  next week, in a month or a chosen day, with "Undo".
- Until that day the note is out of the list and of "recently edited", listed under "For later"
  (bring back now, change day), and still found by the search, marked.
- From that day it is in the list above the others under "Back again", named in "Today", until the
  end of the day it is opened. A computer that was off changes nothing: the day is compared, not
  awaited.
- Putting away takes a note out of the archive, archiving ends it; the archive's "Undo" (one note,
  several, the clean-up page) puts it back as it was. Locking and deleting for good drop the record.
  Sticky notes, tasks and reminders are not touched. Only the person opening a returned note
  counts: opening it in the notes area, bringing its sticky window up (from the list, a reminder or
  a search hit), attaching it as a tab or clicking its tab. Restoring the sticky windows at the start, reloading one and
  the short peek do not.
