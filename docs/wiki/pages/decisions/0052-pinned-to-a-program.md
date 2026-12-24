---
title: "ADR 0052: Sticky notes pinned to a program"
type: decision
status: accepted
superseded_by:
tags: [sticky-notes, windows, programs, security]
sources: []
created: 2026-12-24
updated: 2026-12-24
---

# ADR 0052: Sticky notes pinned to a program

## Context
A note often belongs to one program: shortcuts for an editor, a reminder for the bookkeeping
program. The owner asked that such a note shows only while that program is in front. The states
for "shown only in a context" exist since [[0028-project-sticky]].

## Options
| Option | Advantage | Disadvantage |
| --- | --- | --- |
| The gate of ADR 0028 made generic over its rule (chosen) | settle, holds, focus and race handling once, tested once | the core type carries a type parameter |
| A second gate of its own | no change to existing code | the same subtle states twice |
| Poll the window in front | simple | constant load |
| Match the window title | finer | titles are private content and change all the time |

## Decision
- **Kept with the note:** only the program file's name, lowercase, as `onlyProgram` in the note's `meta.json`
  entry (under its lock, read tolerantly, at most 96 bytes, so `NoteLook` stays `Copy`). No path,
  no title, nothing in a log.
- **Name shown:** the program's own description ("Microsoft Excel") is remembered in
  `program-names.json` in the data folder when a note is pinned, so it is named also while the
  program is not running. A name no pinned note uses any more is removed (after a rule changes and
  at the start; read, modify, write under the file's lock, against `meta.json` as it is on disk). A
  note in the trash still uses it, one deleted for good does not; a note whose folder cannot be told
  counts as using it.
- **Gone:** when only Hangar Note or the shell is in front and the program last in front has no
  visible window that is not minimized, its notes hide; a note brought forward stays.
- **Store apps at first:** a frame without its app is looked at again, ten times at most.
- **A dead watch hides nothing:** ending without being asked, or not starting at all, it says that
  nothing is known.
- **Watch** (core `program`): `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)`, out of context, on a
  thread of its own that exists only while some note is pinned. A change is read once it held for
  `SETTLE` (300 ms), so a quick Alt+Tab changes nothing.
- **Front:** `Program(name)`; `Desktop` hides; `Keep` (a window of Hangar Note, the task switcher,
  task bar, start menu, search) changes nothing, so a shown note stays when clicked and a hidden
  one stays hidden behind the notes area; `Unknown` (program not readable) shows every note.
- **Store apps:** the program is that of the frame's child window from another process; while
  there is none the front is unknown, and the app is not offered in the list.
- **Offered:** programs with a visible, uncloaked, titled top-level window that the task bar would
  show; only the title's length is asked. Named by their file description.
- **"Always show"** from the notes area also tells the note's window, which unchecks the rule.
- **One rule at a time:** pinning ends "only with its project" and the other way round. Both
  together would show a note only while a program is in front and another one (Hangar) was last
  on a project, which nobody can predict.
- **Above the program:** a pinned note is kept on top while pinned, else the program's window would
  cover it at once; "Keep on top" is shown checked and disabled. Unpinning restores the person's
  own choice. It shows without taking the focus.
- **Holds and tabs:** as in ADR 0028: "Bring to front", "Show all" and choosing the program hold
  the note until another program comes; a note in a tab group rests the rule; "Arrange" leaves
  hidden notes alone.
- **Start:** the window in front is noted before the first sticky window is built, so restored
  notes follow it at once.
- **Notes area:** a hidden note says which program hides it, with "Always show"
  (`show_note_always`).
- **Permissions:** `open_programs` and `set_note_program` for private sticky notes only (the note
  comes from the window), `show_note_always` for the notes area only. Shared sticky notes are left
  out, as in ADR 0028. Windows only.

## Consequences
- Two programs with one file name (two installations) count as one.
- A program that runs as administrator is read with limited query rights; if Windows refuses, all
  pinned notes show while it is in front.

> [!question] Unverified
> On a real desktop: the order of a shown note above the program's window, Store apps, programs
> run as administrator, and whether the classes of the task switcher cover every Windows version.

## Evidence
`program::tests`, the unchanged `project_sticky::tests`, `meta::tests`,
`src/ProgramMenu.test.tsx`, harness scenes `program-menu` and `program-hidden`.
