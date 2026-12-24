---
title: "ADR 0036: Due dates for tasks"
type: decision
status: accepted
superseded_by:
tags: [tasks, editor, i18n, search, hangar-compat]
sources: []
created: 2026-12-20
updated: 2026-12-24
---

# ADR 0036: Due dates for tasks

## Context
Open tasks ([[0016-open-tasks-and-links]]) have no notion of time: the page "All open tasks" lists
them by note. People want to say when a task is due and see what is overdue or comes today.

Constraints:

- **Reminders stayed out** when this was decided ([[0001-foundation]]): a date was a label, not an
  alarm. [[0046-reminders-and-repeating-tasks]] added times, repeats and notifications.
- **The note is the only store** ([[0005-shared-notes-folder]]): Hangar reads and writes the same
  `.md` files, the notes can be exported and are synced through Git, the Hangar relay and Hangar
  Drive ([[0006-sync-through-hangar-drive]]). Whatever marks a date must survive all of them as
  plain text, with no new field in `meta.json`, `marks.json` or any index.
- The core owns the rule; the editor needs it too, so both must provably agree.
- Parallel work on the notes area (multi-select) and on the search filters (`has:tasks` reads
  `tasks.rs`) must not break: existing signatures in `tasks.rs` stay.

## Options

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| A field per task in a side file | no change to the text | lost in Hangar, export and sync; a line moved or edited outside leaves the date behind |
| Front matter or a date per note | one place | a note has many tasks; Hangar shows front matter as text |
| A date as a word in the task's text (chosen) | survives every path a note takes; readable and editable by hand; Hangar shows it as text | the text carries a marker; it needs a strict rule so that ordinary text is never taken for a date |
| Only Obsidian Tasks' emoji form | already used by Obsidian users | an emoji is hard to type; no gain for the others |

## Decision

### The rule
A task line (the editor's own rule, `TASK_LINE` and `tasks.rs`: a list marker, then `[ ]`, `[x]` or
`[X]`, any indentation, outside fenced code) may hold a due date:

- **`@YYYY-MM-DD`** as a word of its own: white space or the edge of the text before and after it.
  The date must exist (Gregorian, year 1 to 9999, leap years as the calendar has them); `@2026-02-30`
  and `@2026-12-24.` are no dates.
- **Obsidian Tasks' form** is read and never written: the calendar emoji U+1F4C5, an optional
  variation selector U+FE0F, spaces or tabs, the date, then white space or the end of the line.
- With **several dates the last one counts**, by position.
- A date inside an **inline code span** does not count (a run of backticks closes at the next run
  of the same length; a run without one is plain text).
- A ticked task keeps its date: ticking changes the box and nothing else, from the editor, the
  preview and the list.
- No time of day, no repeat, no notification.

The rule lives once in the core (`due_date` in `crates/hangar-note-core/src/tasks.rs`; `Task.due`
and `TaskRow.due` carry `YYYY-MM-DD`, computed on the whole line, also when the text sent to a
window is cut at 300 characters). The editor needs it while typing and cannot ask the backend, so
`src/dueDates.ts` repeats it, and both read the same table of cases,
`src/dueDates.cases.json` (one line of a note and the date it holds), in `tasks.rs` and in
`src/dueDates.test.ts`. The cases name the rule's edges: glued words, trailing punctuation, wide
digits, invalid days, several dates, both forms in one line, code spans, lines that are no tasks.

### Typing a date
After `@` in a task line the editor offers **today**, **tomorrow**, **next Monday** and **Pick a
date** (the labels and the date beside each), narrowed by the letters typed after the `@`. It
builds on the `autocompletion` that suggests titles after `[[` (one `autocompletion` per editor
state, so both sources go into one configuration). Nothing is offered outside a task line, in code
(also at the end of an unclosed fenced block), while the note is read only, after anything but
white space before the `@` (an address such as `me@host`), or once a digit follows (a date being
typed). A bare `@name` offers the list until a letter rules every suggestion out. "Next Monday" is
the first Monday after today, a week away on a Monday.

"Pick a date" opens the system's `input type="date"` in a small field under the cursor and calls
`showPicker()`; the day chosen is written after the `@`, Escape or leaving the field writes
nothing. If the WebView does not open the calendar by itself the field still takes typed digits.
It is a plain element the editor adds to its own DOM, its position set through the CSSOM, so the
Content Security Policy needs no change.

In the editor the date is a mark (`.cm-due`) over the text, which stays as typed and edited; in the
preview it is a badge with the day in words (the source text as its tooltip), badged only on a
task's first line and only for the date that counts. Neither marks code, plain lines or invalid
days.

### The page
"All open tasks" groups by due date once at least one task has one: **Overdue**, **Today**, **This
week**, **Later**, **No date**; empty groups are left out. Inside a group the notes come in the
order of their earliest day, the tasks of a note by day then by line, and undated tasks keep the
page's own order. Without a single date the page looks as it did. A task ticked on the page stays
where it is, struck through, until the list loads again (as before).

- **The day** is the local day of the machine, read again at the next local midnight (plus a
  second), when the window comes into view and when it gets the focus, so the groups change while
  the page is open (`src/useToday.ts`).
- **The week** is the calendar week of the UI language: it starts on Sunday for English, Japanese,
  Chinese and Portuguese and on Monday for the other seven languages (CLDR's week data; a fixed
  table, not the system's region, so the result follows the language the person chose). "This
  week" is the days after today up to the end of that week; on the last day of a week tomorrow is
  therefore "Later".
- All day arithmetic is on `YYYY-MM-DD` strings counted in whole days on the UTC calendar, so no
  change between summer and winter time moves a day.
- **The badge** on an entry shows the day short in the UI language (`Intl.DateTimeFormat`: weekday,
  day, month, the year only outside this year), "Today" and "Tomorrow" in words, and a past day as
  "Overdue: <day>" in words, so the color (the danger color, with a border and weight) is never the
  only sign. The date is taken out of the entry's text, since the badge says it.

No new command, no change in Tauri capabilities, no new dependency, no change to the notes folder's
format. A build before 0.9.0 shows the date as text in the task and lists the task without a date.

## Consequences
- Dates travel with the note through Hangar, Git, export and every sync; nothing to migrate.
- A text that happens to hold `@2026-12-24` as a word in a task line now counts as a due date. The
  rule is strict on purpose (a real date, own word) to keep this rare.
- Two implementations of one rule must stay equal: the shared cases are the guard, and every change
  to the rule starts in `src/dueDates.cases.json`.
- The search filters may build on `Task.due` later (`due:` or `overdue`); not part of this decision.
- A calendar view remains out of scope. Reminders, times and repeats came later with
  [[0046-reminders-and-repeating-tasks]].

## Evidence
- `crates/hangar-note-core/src/tasks.rs` (`due_date`, tests `due_dates_follow_the_shared_cases`),
  `src/dueDates.ts`, `src/dueDates.cases.json`, `src/dueDates.test.ts`.
- The Obsidian Tasks form (`📅 YYYY-MM-DD`) is taken from its public documentation as known to the
  author. > [!question] Unverified: not re-checked against the plugin's current release.
- CLDR first day of week: Sunday for `en`, `ja`, `zh` and `pt` (Brazil), Monday for the others.
  > [!question] Unverified: from memory of CLDR's supplemental week data, not re-read.
- "Pick a date" with `showPicker()` in WebView2: the field and the write-back are tested in the
  DOM; the calendar popup itself has not been seen in a real WebView2.
  > [!question] Unverified.
