---
title: "ADR 0064: Calm sticky notes and the introduction"
type: decision
status: accepted
superseded_by:
tags: [sticky-notes, onboarding, settings, ui, accessibility]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0064: Calm sticky notes and the introduction

## Context
A sticky note ([[0001-foundation]]) showed its buttons, formatting bar and status line all
the time, so on a small note the tools took more room than the text. A new person met an empty
list that did not say what the app is for.

## Options

| Question | Option | For | Against |
| --- | --- | --- | --- |
| Tools at rest | out of sight, room and tab order kept (chosen) | nothing moves, keyboard and screen reader unchanged | the first look shows no buttons |
| Tools at rest | removed from the page | less markup | the text jumps, the keyboard cannot reach them |
| Tools at rest | an app setting | both tastes | one more setting for something the pointer solves |
| Bars at the foot | over the text's end, for the mouse only where no text is below them (chosen) | a small note is used down to its edge, nothing slides under the pointer | in a long note the mouse finds them at the end of the text |
| Bars at the foot | over the text's end, whenever pointed at | always at hand | a click on a line there hits the bar: a task box became bold marks |
| Bars at the foot | room of their own | never cover anything | a small note loses up to 59 px at rest |
| While typing | only the text (chosen) | calm where a person looks | the save state needs a place of its own |
| Introduction | three steps in place of the empty state (chosen) | not in the way, each can be done at once | none in a window that has notes |
| Introduction | a dialog or a tour | seen by all | forced on people |
| Who is new | the settings store looks for signs of use (chosen) | old files need no migration | a list of files to keep current |

## Decision
- **Calm** is one rule for private, shared and locked sticky notes (`stickyCalm.ts`): the tools show
  when the pointer is over the note, when the keyboard reaches one of them, or while a menu, a
  dialog or a dictation is open. Typing or moving the cursor puts them away until the mouse moves
  by 3 px. The active window alone shows none.
- **The bars at the foot** (`footRests`, `footCoversNothing`, `footOpens`): what was readable and
  clickable at rest stays so under the mouse. A movement of the mouse brings them only where they
  cover no text: the note is short, or scrolled to its end, which has their room below it. Text
  that comes below them by scrolling, typing or another size takes them away; none of these, nor a
  click, ever brings them. The keyboard reaches them anywhere. Over a selection the bar at the text
  has the same formats.
- **Always there:** with a finger or a pen, where nothing hovers, and in high contrast. A first
  press on a tool out of sight only shows the tools, with the mouse too, so nobody closes a note by
  an unseen button. What is in sight works at once, and so does a quick click right after the
  pointer came in. A bar at the foot takes clicks 0.3 s after the mouse brought it.
- **Always in sight:** title, progress, tabs, "Shared", the lock, an open chat, trouble of Hangar
  Drive, search, every notice. "Not saved" stands in the header once text waits 2 s for its save,
  for as long as it does, beside the buttons too, in a narrow note as a sign with that name; a
  failed save has its notice as before.
- Moving works at once, as the header is where it was; closing too, since the pointer that comes to
  the corner shows the button. Rolling up ([[0034-snap-and-roll-up]]) and fading ([[0018-see-through-and-arranged-sticky-notes]]) are
  unchanged: the fade follows the window, the calm the tools.
- Above a notice, the chat or the search the bars keep room of their own.
- A long title takes the room of the hidden buttons in the header, never while a button stays
  there, so that one does not move under the pointer.
- **Introduction** (`introState.ts`, `Intro.tsx`): write a note, put one on the desktop, find
  any command with Ctrl+K. It stands where the empty state stands, creates nothing unasked, and ends
  with "Skip" or the first note, an archived one too. "First steps" in Help and in the command
  search opens the same steps again.
- **Setting `intro`** in `settings.json`: true while it waits. A file without the field counts as
  known; only a data folder with no settings and none of the app's own files starts with true. It
  can be ended, never started again, by a write. Not shown when notes are read-only or did not
  load, or when Hangar's folder already holds notes.
- Settings a version does not know are kept when the file is written, up to its size limit.

## Consequences
- A new installation without app data whose folder holds only locked or shared notes still shows the
  introduction until "Skip": the list does not count them, and the app does not look for them.
- No new IPC command, no new setting on the settings page.
- A new file that shows use of the app belongs in `SIGNS_OF_USE` (`settings.rs`).
- The harness has scenes for all of it (`calm-*`, `shared-sticky-calm*`, `locked-sticky-open-calm*`,
  `intro*`, `first-steps*`).
