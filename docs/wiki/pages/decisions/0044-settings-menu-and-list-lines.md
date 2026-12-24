---
title: "ADR 0044: Settings with a menu, and the lines of a note in the list"
type: decision
status: accepted
superseded_by:
tags: [settings, notes-list, ui, accessibility]
sources: []
created: 2026-12-24
updated: 2026-12-24
---

# ADR 0044: Settings with a menu, and the lines of a note in the list

## Context
The settings had grown into one long column. The owner asked for a menu on the left and its content
on the right, as in Hangar's settings, on the page itself and over its full width. The owner also
asked to choose how many lines a note takes in the notes list.

## Options
1. One long page with headings and jump links: everything stays in reach of the browser's search,
   but the page stays as long as it was.
2. A dialog as in Hangar: another layer over the notes, which the owner ruled out ("without a new
   window").
3. A menu of sections on the settings page, one section shown at a time.

## Decision
- **Option 3.** Six sections: General, Appearance, Notes, Colors, Shortcuts, Sync and apps.
  Shortcuts is left out with a backend that knows no key combinations. The page always opens on
  General; Help's "Check for updates" leads there too, since the updates stand in it.
- **A tab list for assistive technology** (`src/SettingsTabs.tsx`): the arrows, Home and End move and
  choose at once, only the chosen tab is in the Tab order. In a narrow window the menu stands in rows
  above the content, so both pairs of arrows work.
- **One card per setting.** Small ones (a choice, a switch) stand two in a row where both fit; large
  ones (look, font, colors, templates, versions, updates) take the whole row.
- **Lines per note** (`listLines` in `settings.json`): 1 is the title with the time, 2 adds the start
  of the text run on in one line (the look so far, and the default), 3 adds the first two lines with
  text as they are. Any other value reads as 2 and leaves the other settings alone.

## Consequences
- With one line, "All" does not show a note's project in the row.
- A search hit has only one line of text around what was found, so it takes two lines at most.
- Cards of the paper look and shared notes are not affected; the choice is hidden in the paper look.
- An older build drops `listLines` when it writes the file, and the default applies again.

## Evidence
Checked in the README harness (scenes `settings`, `settings-general`, `settings-appearance`,
`tabs-settings`, `list-lines-1`, `list-lines-3`) and by the tests in `src/settingsSections.test.ts`,
`src/NotesArea.test.tsx`, `src/noteText.test.ts` and `crates/hangar-note-core/src/settings.rs`.
