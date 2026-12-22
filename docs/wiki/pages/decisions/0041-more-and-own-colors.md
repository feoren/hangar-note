---
title: "ADR 0041: More note colors, and colors of one's own"
type: decision
tags: [ui, colors, settings, notes]
sources: []
status: accepted
created: 2026-12-22
updated: 2026-12-22
---

# ADR 0041: More note colors, and colors of one's own

## Context
Notes have eight colors ([[0001-foundation]]). The owner wants more to choose from under "Color of
new notes" and wants to add colors of their own.

## Options
- **More fixed colors only:** simple, but never the one somebody misses.
- **Free colors only, through a color dialog:** every color possible, unreadable ones too.
- **More fixed colors and own ones made from one picked color:** the app derives the note's
  surfaces and texts for light and dark, so every choice stays readable.

## Decision
The third.

- **Sixteen fixed colors:** the eight stay as they are, first and in their order; eight more follow:
  coral, amber, lime, teal, indigo, violet, cocoa, snow.
- **Own colors:** a tile with a plus at the end of the swatches opens a small picker inside the
  window (hue, strength, a field for the hex value, a live preview of a note in light and dark).
  Saving adds the color to the palette and chooses it. The system's color dialog is not used: it
  takes the focus from a sticky note. An own color can be named, changed and removed; at most 24.
- **The paper sheet** shows one color button that opens the color menu, as the other layouts do,
  instead of a radio per color in its head, which sixteen colors and own ones would overflow.
- **Changing an own color** that new notes get changes that choice with it, in the same step.
  Existing notes keep the value they have.
- **One palette everywhere:** settings, a note's color menu, sticky notes, categories, the filter
  and the search (`color:`) offer the same colors.
- **Readable by construction:** background, header, text, muted text and accent of an own color are
  computed in one tested function for both themes, with the contrast the fixed colors are held to.
- **A note keeps its color itself,** not a reference to the palette: removing an own color from the
  palette recolors no note.
- **Calm sidebar:** the row of colors ([[0040-simpler-writing]]) shows the colors that notes have,
  and those chosen in the filter, instead of all of them.
- **Older versions and Hangar** must keep working on the same files and answers: a color they do
  not know may cost the exact shade there, never a note's other settings.

## Older readers (checked against 0.9.0, `7ca94f8`)

| Reader | With an unknown color value |
| --- | --- |
| `meta.json` in 0.9.0 | `NoteColor` is a strict enum inside `MetaFile`: the whole file fails to parse and is set aside; every sticky note, place and color is lost |
| `settings.json` in 0.9.0 | strict for `newNoteColor` and for the keys of `colorNames`: all settings fall back to the defaults and the next change writes them over |
| `categories.json` in 0.9.0 | lenient: the category reads as Lemon and keeps unknown fields |
| Shared notes | colors are personal, in `meta.json` under the vault's scope (`vault/looks.rs`); nothing reaches the repository or a team member |
| Hangar | `SearchHit.color` in `hangar_note_channel.rs` is a `String` and its window shows no color; any value is accepted |

So the old fields never carry a new value:

- `meta.json` and `categories.json`: `color` is one of the eight (the nearest by a fixed table for
  the eight new colors and by hue for own ones, `color.rs`), the exact one is `shade`. It counts only
  while its nearest color equals `color`; otherwise an older build changed the color and wins. 0.9.0
  drops `shade` from `meta.json` on its next write (exact shade lost, nothing else) and keeps it in
  `categories.json`.
- `settings.json`: `newNoteColor` and `newNoteShade` alike; `colorNames` holds the eight only.
- The own colors and the names of the eight new ones are in `colors.json` beside `settings.json`
  (read, modify, write under `.colors.json.lock`), because 0.9.0 rewrites `settings.json` without
  fields it does not know and would drop the palette.
- A change writes `settings.json` before `colors.json`: when either write fails, the palette still
  has the old color and the same change can be tried again.
- The channel to Hangar sends the exact value; Hangar accepts any text.
- The two fields exist in the files only: `NoteLook` cannot be serialized, so windows and answers
  always carry the exact value.

## Commands
`add_own_color` (notes area and both kinds of sticky note), `update_own_color` and
`remove_own_color` (notes area only). Each takes checked colors only.
