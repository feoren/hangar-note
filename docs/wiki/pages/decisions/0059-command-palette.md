---
title: "ADR 0059: A command search in the main window"
type: decision
status: accepted
superseded_by:
tags: [notes, ui, shortcuts, accessibility]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0059: A command search in the main window

## Context
The commands live in the app menu, the note's menu, the toolbar, the format bar and the settings.
Who does not know the place has to look through all of them. `Ctrl+K` is what people know from other
programs, but in the note it already makes a link.

## Options
| Option | For | Against |
| --- | --- | --- |
| A library such as `cmdk` | ready made list and search | a dependency with styles and keys of its own, no keywords in our 12 languages |
| Widen the search of the notes | one field for everything | notes and commands mix, "print" finds notes about printing |
| Own dialog over the existing menus (chosen) | one list, our texts, keys and tokens | own code to keep |

## Decision
- **One list, nothing built twice.** `paletteCommands.tsx` collects the entries of the app menu and
  of the note's menu with their own handlers and adds formats, colors, templates and places. A
  command that does not work right now is left out.
- **Search without React** (`commandSearch.ts`): case and accents do not matter. The start of the
  name comes first, then words in the name, then keywords (`palette.words.*`), then the inside of a
  word. "blue" finds the color "Sky".
- **Keys:** with words selected in the open private note, `Ctrl+K` stays the link; otherwise it
  opens the search. Shared and locked notes have no links to other notes, so on their pages it
  always opens the search. `Ctrl+Shift+P` opens it everywhere in the main window. The windows of
  the sticky notes have no command search.
- **It says which note it means.** The heading reads "This note:" and the title. The group is
  missing while the selection bar shows, because the person is then acting on other notes, and on
  the page of a shared or locked note, whose own search stands under "General".
- **A native modal dialog** with a combobox and a listbox. The focus stays in the field, so nothing
  typed reaches the note, and keys of an input method are left alone. On closing the focus goes
  back to where it was, and only then the command runs, so a format lands at the cursor. The
  repeats of the closing key are held back until it is let go (`heldKey.ts`), or a held Enter would
  write lines into the note.
- **It closes when its ground goes away:** another note, no note, another view, or a selection of
  several notes. It then runs nothing and leaves the focus alone, so the rest of what is being
  typed reaches no note and no button. The one exception is a note the app opens for writing, for
  example on a request from Hangar: it takes the cursor, as from every other field. A draft that
  only becomes a note is no change, and the choice stays on its command.
- **Deleting** means the trash with its undo, as in the menu. Deleting for good is not offered, and
  deleting never shows up among the last used commands.
- **The last five commands** stand on top of the empty field, in memory until the window closes.

## Consequences
- A new entry in the app menu or the note's menu appears in the search by itself; it needs an icon
  and keywords in `DRESS` only to look and be found better.
- The keywords are one more text to keep in all languages.
- `Ctrl+K` without a selection no longer starts an empty link in the main window; the
  command "Link" still does.
