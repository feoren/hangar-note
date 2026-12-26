---
title: "ADR 0061: Groups and order in the note list, and saved searches"
type: decision
status: accepted
superseded_by:
tags: [notes, ui, search, storage, accessibility]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0061: Groups and order in the note list, and saved searches

## Context
A long list sorted by the last change gives no hold: where does "last week" end? And a search with
filters (ADR 0025) has to be typed again every time.

## Options
| Question | Option | For | Against |
| --- | --- | --- | --- |
| Order | last change and title (chosen) | both are stored reliably | no order by creation |
| Order | also by creation | people know it | nothing stores a creation date; a file's creation time is lost by copies and syncs |
| Headings | one flat list with heading items (chosen) | a row keeps its element and focus, arrow keys and Shift ranges need no change | headings are linked to rows by `aria-describedby` instead of a nested list |
| Headings | one list per group | nested semantics | rows move between lists and lose focus |
| Storage | own `searches.json` (chosen) | own limits and versioning, settings stay small | one more file |
| Storage | a field in `settings.json` | no new file | an older build rewrites settings and could drop it |

## Decision
- **Groups** (`listGroups.ts`): pinned, today, yesterday, this week, this month, then months. Days
  are compared by calendar date, so clock changes do not shift them; the start of the week and the
  month names follow the app's language. The row's relative time counts days the same way.
- **Order:** last change (default) or title, stored as `listSort` in `settings.json`. By title there
  are no date groups. Pinned notes always come first.
- **Cards** (look "paper") have no groups. The order's button stands above the board, not in the
  head, where it would take the search's room. The order applies to cards without a place of their own;
  placed cards stay where they were put.
- **Progress:** an open task list shows a small bar beside "3/5", a finished one a check mark, so
  the state does not rest on color.
- **Saved searches** (`saved_searches.rs`): `searches.json` in the app data folder, every change by
  read, modify, write under its lock. At most 30, names up to 40 and texts up to 200 characters.
  Entries and fields this build does not know are written back unchanged; a file of a newer format
  is only read. Deleting can be undone while the app runs. Hangar's notes files are not touched.
- **Only the list's search can be saved.** Searches inside a note, among locked notes and in the
  command search are never stored.
- **Opening a saved search** clears the sidebar's color and category filters, so it shows all its
  text finds. Saving while a filter is set says that only the text is saved.
- **Undo never fails on the limit:** a restored search may stand past 30. A file is read with up to
  50 searches (30 and the 20 that can be undone).
- **For later formats too:** the file stays at most 256 KiB and `version` stays a whole number.
  An older build reads such a file as newer and never writes it; a file that breaks either rule
  counts as damaged and is set aside.

## Consequences
- The search text is stored in plain text in Hangar Note's data folder.
- The list's search includes shared notes. A search of filters alone finds shared project notes
  only on the project level.
- A saved search holds the text only, not the sidebar's color or category filters. Names of colors
  and categories in a text depend on their current names and the language.
