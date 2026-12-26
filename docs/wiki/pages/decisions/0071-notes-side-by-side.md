---
title: "ADR 0071: Notes side by side"
type: decision
status: accepted
superseded_by:
tags: [notes, ui, notes-area, saving, shortcuts, accessibility]
sources: []
created: 2026-12-26
updated: 2026-12-26
---

# ADR 0071: Notes side by side

## Context
The main window showed one private note. Comparing two notes, or writing in one while reading
another, took sticky notes on the desktop. Hangar solves the same for its panes with snap layouts,
and the owner asked for the same behavior, look and words here. The risk is not the drawing: until
now one open note had one editor and one way to its file, and every rule that keeps text safe was
written for exactly one.

## Options
| Question | Options | Chosen |
| --- | --- | --- |
| State of several notes | copy the state of the open note per pane; one store that knows all notes; the state of one pane as a hook, used four times | the hook: the code that protects text exists once, and a pane cannot reach the text of another |
| Moving a note to another zone | load it there again; move its pane | move its pane: editor, undo, search and folds go with it, and no text is read or written |
| Number of panes | any; four | four, the zones of the largest layout; editors are made on first use |
| Same note twice | two editors on one file; not possible | not possible: the pane that has it gets the focus |
| Open beside by mouse | `Ctrl+click`; a drag only; `Alt+click` | `Alt+click`: `Ctrl+click` selects notes ([[0033-multi-selection]]) |
| Closing a pane | an empty place stays; the layout shrinks | shrinks: what one closes should not leave a hole |
| Shared and locked notes | in panes too; alone as before | alone, see below |
| Paper look | panes over the wall of cards; none | none, see below |

## Decision
- **Layouts** are Hangar's: one, two, three columns, one large with two stacked (60 %), four, two
  stacked. They are chosen with the button in the head of a note, in the menu View and in the
  command search, always with the same small pictures. `snapLayouts.ts`, `SnapBar.tsx`,
  `PaneSplitters.tsx`, `paneRatios.ts` and `LayoutGlyph.tsx` were taken over from Hangar and
  adapted. The projects do not depend on one another.
- **Opening.** A plain click opens in an empty pane, else in the focused one. `Alt+click`,
  `Alt+Enter` and "Open beside" take an empty pane, else the next larger layout; with four notes
  it takes the place of the last one that is not in focus. Dragging a note from the list shows the bar of layouts and marks the pane it
  would land in; the edge of the last zone splits. A row whose note shows already splits
  nothing: it swaps, as its head does, or the place it came from would stay empty. Dropping on a
  category works as before, and `Escape` cancels.
- **Arranging.** Dragging a head swaps with the pane it is dropped on, wherever on it; the edges
  never split, and over its own pane nothing changes. The bar of layouts comes once the pointer has
  left the head, below the heads, so a hand that trembles changes nothing and every head stays a
  place to drop on. A picture in the bar is the one way to another layout; its places without a note
  are empty, as after the layout button. Dragging a head moves the pane, not the note of the list, so it works
  whatever the list shows and for a note not made yet, but a category does not take it. A double click on it or `Shift+F11` shows the note alone
  and back, `F6` and `Shift+F6` go through the panes. Splitters work with the mouse and the arrow
  keys, a double click resets them.
- **The focused pane** has a frame in the accent. Menus, keys, the command search, dictation and
  the AI chat act on it. A press in another pane makes it the focused one before anything reacts.
- **Each pane keeps its text alone** (`noteSaving.ts`): the text that waits, the version it was
  typed on and the conflict of one note. Text leaves it in two ways only: written to the note it was
  typed in, or dropped by the person's word. Notices name their pane. A step that closes notes saves
  them first; if one cannot be saved, nothing changes and its pane gets the focus and the warning.
  A step repeats until nothing typed meanwhile waits, and what comes back after a wait changes a
  pane only while it still shows the note that was asked about.
  With several of them each is named in turn: a try counts only for a note whose warning was in
  sight, and texts are dropped only once all were named. Quitting writes every pane.
- **A new note that could not be made is not saved,** as long as it holds text. Leaving and quitting
  try to make it once more and warn if that fails too. An empty one goes without a word. A text left
  behind by the person's word is not made into a note later, unless it is on screen again; a
  captured text is only held: it warns, and is made into a note only once someone types in it.
  The same goes for a note that exists: back on screen from the trash or the settings, a text left
  behind there counts as unsaved again.
- **On its way onto the desktop a note takes no more text,** since the sticky note reads it from
  disk. The pane then says where the note is, if it still shows it.
- **Every pane has its own editor element** (`key` in `NoteParts.tsx`). A narrow window shows one
  pane in the place of another; with a shared element the text of one note stood under the name of
  the other. Only the focused pane takes the keyboard focus when its editor comes back. A window
  that goes narrow keeps showing the note in use, also after a restart.
- **A second try counts only once the warning could be seen** (600 ms, `leaveAnyway.ts`). "Try again
  to leave without the text" would otherwise be met by a double click, or by two notes clicked in a
  row while a save took its time.
- **Shared and locked notes open alone,** on their own pages, and the app says so once. A shared
  note holds a lock at Hangar while it is edited; several of them would hold several locks for text
  nobody is writing. A locked note is only on screen while its page is, and locking clears one
  place. Neither rule should get exceptions for a layout. The private panes stay as they are behind
  the page and are there again on the way back.
- **Paper shows one note.** Its open note is a sheet over the wall of cards, and the wall is the
  overview. When the look changes, the panes are saved and closed; the arrangement is kept for the
  way back.
- **The focus mode** (ADR 0063) shows the focused pane alone, the others stay open behind it.
- **Small windows.** A pane is never narrower than 240 px or lower than 160 px. Without that room
  only the focused note shows, the others stay open behind it, and `F6` still reaches them. The app
  says it only when the person has just chosen a layout that does not fit. In a narrow pane the head
  leaves out what its menu has as well.
- **Across a restart** the layout, the ratios, the focus and the notes come back. Stored in the
  webview are the folder's key and the note's ID, never a title, a text or a path. A note that is
  gone is left out without a word, and the others take its room.

## Consequences
- Whatever acts on "the open note" has to go through the focused pane (`paneFields.ts`), and what
  an answer comes back to, through the pane that asked.
- Four editors may be alive at once. Panes out of sight are `visibility: hidden` and `inert`, so
  their scroll positions stay.
- The version a note was read with belongs to its pane. A new way to write a note has to go through
  `noteSaving.ts`.
- One layout for the window, not one per project: the notes on screen are about what the person does
  right now.

## Evidence
- Random sequences over the whole notes area (`NotePanes.test.tsx`): open, open beside, type, swap,
  close, change outside, failing and slow saves, a window that goes narrow and wide again. After
  each step every typed word must be in its own note, on disk or in its pane, and in no other, and
  every pane in sight has exactly one editor. 750 sequences of 45 steps passed on 2026-12-26, and
  400 more once the width changes were in; 16 run with the tests. They found the second try above,
  two steps on one pane that waited for one another for ever, and the shared editor element.
- Typing in headless Edge with the README harness, short notes, from the key to the next frame: with
  four notes 4.8 ms median and 19.5 ms p95, with one 5.0 ms and 19.4 ms.
