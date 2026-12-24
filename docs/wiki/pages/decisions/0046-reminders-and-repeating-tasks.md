---
title: "ADR 0046: Reminders and repeating tasks"
type: decision
status: accepted
superseded_by:
tags: [tasks, reminders, editor, windows, hangar-compat]
sources: []
created: 2026-12-24
updated: 2026-12-24
---

# ADR 0046: Reminders and repeating tasks

## Context
Due dates ([[0036-task-due-dates]]) were labels only. The owner asked for reminders, which lifts
that non-goal of [[0001-foundation]] and the "no time, no repeat" line of ADR 0036. The note stays
the only store ([[0005-shared-notes-folder]]): Hangar and older releases read the same files.

## Decision

### Words in the text
- `@YYYY-MM-DD` as before, optionally followed by blanks and a 24 h `HH:MM`.
- A repeat is a word of its own: `@daily`, `@weekdays`, `@weekly`, `@monthly`, `@yearly`. Without
  a counting date it means nothing. "Every Monday" is a Monday's date with `@weekly`.
- Older releases still read the date and show the rest as text.
- After `@` the editor offers times and repeats in the words of the language; editor, preview,
  tasks page and print show them in words.
- One case list, `src/repeat.cases.json`, holds the core (`recur.rs`) and `src/recur.ts` to the
  same answers.

### Month ends
A monthly or yearly series keeps its day. A shorter month takes its last day, and the app writes
`@monthly:31` or `@yearly:29` so the next turn returns to the 31st or to 29 February; without it a
series from 31 January would stay on the 28th for ever. The suffix counts only while the date is
the last day of its month, so a date changed by hand wins.

### Ticking a repeating task
The ticked line stays without its repeat word, and above it the same task opens with the next date:
the first step of the series after both the old date and today. Subtasks move to the new turn,
unticked; their own dates move by as many days as the task's, so they are not overdue at once.
Unticking the old line creates nothing, and "Untick all" leaves finished turns ticked. In
the editor it is one undo step; on the tasks page and on cards a notice offers Undo, which writes
the previous text only if nothing changed the note since.

### Reminders
- The backend scans private, project and otherwise readable notes; archived notes and shared or
  team notes are left out, so no vault is ever opened for a reminder.
- It compares local civil time and sleeps until the next moment, at most 30 seconds, so sleep,
  clock and time zone changes need no system events. Only changed files are read again.
- A task with a time reminds then, one with only a date at a time set in the settings (09:00).
- What was missed by more than five minutes, if it is more than one, and more than three at once
  come as one summary.
- Writing does not remind. A reminder is named by note, day, time and words (equal ones counted
  apart). When the words are edited while the app runs, what was shown and put off moves to the new
  name; a move happens only for a proven rename (same note, day and time, the old name gone and a
  new one there), never to another task that happens to be due at the same moment. A task seen for
  the first time is recorded without a notification only when it was provably written after its
  moment: in a note already read in this run, or in a note created after the first look that saw
  every note. Everything else counts as missed and is shown, so a note that was locked, beyond the
  read limit or in a folder that came later loses nothing. In doubt it reminds: words edited while
  the app was closed remind once more. Two tasks in one note with the same words, day and time
  cannot be told apart: once one of them is ticked or removed, what was shown or put off may count
  for the other.
- Like the search, a look reads at most 5,000 note files (`MAX_SEARCH_FILES`) and 64 MiB; notes
  beyond that do not remind.
- A reminder shows once, also after a restart: `reminders.json` in Hangar Note's own data folder,
  written under its lock, holds hashed keys; entries not seen for 30 days are dropped.
- The Windows toast has Done and Later (one hour); clicking it opens the note or brings its sticky
  note to the front. Done writes through the versioned write and says so when the line changed
  meanwhile. Reminders need the running app (tray is enough); other systems report "not
  supported". Task texts are never logged.
- The toast shows the task's text, which Windows may also show on the lock screen, depending on the
  person's notification settings; the settings page says so, and there is no switch of its own.

## Consequences
- No new dependency: three more features of the `windows` crate (`Data_Xml_Dom`, `Foundation`,
  `UI_Notifications`), as Hangar does. No new IPC command or permission.
- `set_task_done` answers the version and, for a repeating task, the previous text and next date.
- A toast kept in the notification center after the app quit does nothing.
