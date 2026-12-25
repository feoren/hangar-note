---
title: "ADR 0062: Today view and calendar"
type: decision
status: accepted
superseded_by:
tags: [tasks, due-dates, calendar, ui, data-loss]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0062: Today view and calendar

## Context
Due dates ([[0036-task-due-dates]]), repeats ([[0046-reminders-and-repeating-tasks]]) and the note
of the day ([[0015-pin-today-templates]]) exist, but nothing shows one day or one month. The list
of open tasks ([[0016-open-tasks-and-links]]) groups by due date only.

## Options

| Question | Option | For | Against |
| --- | --- | --- | --- |
| Data | the list of open tasks and the note list (chosen) | no new IPC command, one rule for what a task is | ticked tasks are not in the calendar |
| Data | a new backend query per month | smaller answers, ticked tasks too | new command and limits to review |
| Scope | what the list shows (chosen) | as the list of open tasks | "Today" in a project shows that project only |
| Move | read, compare version, write (chosen) | the save path of the notes area, no new command | two round trips |
| Move | a backend command | one step | new write command for one view |
| Past daily note | open only, found by title (chosen) | writes nothing | a renamed note is not found on its day |
| Past daily note | `find_today_note` | finds by record | records that day as "the note of today" and loses today's record |

## Decision
- **Two places** in the sidebar and the command search, "Today" and "Calendar", opened like the
  list of open tasks. The app starts as before.
- **Today:** overdue and due today, the note of the day (the existing "Note for today"), and the
  five notes changed last. Ticks go the way of the list of open tasks (`useTaskList.ts`).
- **Calendar:** one month, the week starting by the language (`weekStartOf`, one rule with the note
  list and the list of open tasks); up to three
  tasks a day, then "+ n more"; the chosen day's list below. Under 560 px the days show dots.
- **Notes of the day** are matched by their title in the app's language. Only today's can be made.
- **Versions:** a write sends the version the clicked list was read with, followed only through
  the page's own writes that move no line; never the version of a list loaded meanwhile. "Undo"
  saves the open note first, so typed text is never put under the old one.
- **Moving a task** changes the ten characters of the date and nothing else (`moveDue.ts`), also in
  the Obsidian form, which is otherwise only read. The note is read again; if its version is not
  the one above, or the line is not that open
  task, nothing is written and a message says so. "Undo" writes the old text back, only while the
  note is unchanged.
- **Input:** drag from 5 px with pointer capture, Escape cancels; with the keyboard Space picks a
  task up in the day's list, arrows move it by days and weeks, Enter drops it.
- Read-only notes, notes on the desktop: shown, neither ticked nor moved. Locked, shared and
  archived notes are not shown, as in the list of open tasks.

## Consequences
- No new backend command; the calendar holds the open tasks only, within that list's limits.
- A task ticked in these views stays struck through until the view loads again.
- A note of the day made in another language is not marked in the calendar.
