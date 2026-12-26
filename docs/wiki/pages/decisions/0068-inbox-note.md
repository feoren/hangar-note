---
title: "ADR 0068: An inbox note for copied text"
type: decision
status: accepted
superseded_by:
tags: [clipboard, shortcuts, notes, tray]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0068: An inbox note for copied text

## Context
A note from the clipboard ([[0017-quick-search-and-clipboard-note]]) makes a new note each time.
Collecting several things in one place needed copy, switch, paste.

## Options

| Question | Option | For | Against |
| --- | --- | --- | --- |
| Key | off by default (chosen) | takes no system-wide combination unasked | has to be switched on |
| Chosen inbox gone, archived, locked or full | a new inbox in General (chosen) | no text is lost, nothing lands in a wrong note | a second "Inbox" can appear |
| Chosen inbox gone, archived, locked or full | only the warning sound | no surprise note | the copied text stays nowhere |
| Open note with typed text | windows save first, a later save merges a pure append (chosen) | no lost words, no conflict | one more read on a refused save |
| Open note with typed text | append inside the editor | no file round trip | works only while a window shows the note |

## Decision
- One private note is the inbox, marked in `marks.json` (per computer). "Use as inbox note" in
  the note's menu; a mark in the list. Without one the first call makes "Inbox" in the language
  of the interface.
- The clipboard is read only on the key or the tray item, with the same privacy marks and limits
  as for a note from it, and never logged. There is no command for it: a window could then have
  the clipboard read at any time. Presses closer than 250 ms are one.
- The backend appends below a blank line through the versioned write under its lock; the text
  before is kept as an earlier version.
- The notes area and the inbox's sticky note save first. A save refused as `changed` reads the
  file: if it only got text below a blank line, the editor gets both, the file's text becomes the
  base and the merged text replaces what waits to be saved (`src/appendMerge.ts`), at most four
  times a save. Any other change stays the person's to decide. This also holds for an append by
  another writer.
- Feedback, always, with the note's title and, for a new inbox, why it was made: a quiet notice
  when the notes area is in front, else a notification; the note also peeks unless it is on the
  desktop. The notification is silent; a click opens the note, or only the notes area once the
  note is gone. It names the note, so it is taken down when a note is locked, when the inbox note
  is deleted and when another or none becomes the inbox.
- The title of a chosen note that was still empty may later be derived from the first text
  appended to it, and then stands in the message.
- Without a clipboard whose privacy mark can be checked there is no key and no tray item.
- Commands `set_note_inbox` and `set_inbox_shortcut` belong to the notes area only.
