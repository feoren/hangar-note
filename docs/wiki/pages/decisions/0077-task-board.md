---
title: "ADR 0077: A note's tasks as a board"
type: decision
status: accepted
superseded_by:
tags: [notes, tasks, ui, contract]
sources: []
created: 2026-12-26
updated: 2026-12-26
---

# ADR 0077: A note's tasks as a board

## Context
A checklist should also be seen as columns "To do", "In progress" and "Done". The note stays plain
Markdown that Hangar reads and writes; Markdown knows only open and ticked.

## Options for "In progress"

| Option | For | Against |
| --- | --- | --- |
| `#doing` in the task line, written at its end (chosen) | one line changes; stays an ordinary open task for Hangar, reminders, due dates and every other editor; readable and typed by hand | the word shows in the text |
| `- [/]` | short | no task any more for Hangar and for most Markdown; counts and reminders lose it |
| A heading "In progress" | plain Markdown | moving a card moves lines, mixes up the note's own order |
| An HTML comment | invisible | invisible: copied, typed over or lost without anyone noticing |
| A file of our own | nothing in the text | goes stale with every edit elsewhere; breaks "the note is the truth" |

## Decision
- Cards are the tasks outside code that lie under no other task; their tasks below are subtasks.
  Tasks in quotes and callouts are not on the board, and a task's continuation lines do not show
  there.
- Columns: ticked is "Done" whatever the line says; open with `#doing` is "In progress"; else
  "To do". Cards keep the text's order; moving changes only the column.
- A move removes or adds the word and ticks or unticks through the same code as a click, so a
  repeating task gets its next turn.
- The board writes through the editor, one step of the history each, and only if the text is still
  the one the board was drawn from; otherwise nothing is written and the board is drawn again.
  Saving and the conflict check are the ordinary ones. Ctrl+Z works on the board.
- The board replaces the editor like the preview (one of the two), in the notes area only; notes on
  the desktop, locked and shared notes have their own windows and no board.

## Consequences
- `src/taskBoard.ts` (pure), `src/TaskBoardView.tsx`; moving reuses `calendarMove.ts` (ADR 0062).
- Which notes show the board is kept with the window's session, like the preview.
- No new command, permission or file format.
