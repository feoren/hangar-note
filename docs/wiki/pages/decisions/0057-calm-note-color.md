---
title: "ADR 0057: A calm note color, and line numbers on demand"
type: decision
status: accepted
superseded_by:
tags: [ui, colors, settings, editor, accessibility]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0057: A calm note color, and line numbers on demand

## Context
In the look Hangar the whole writing surface wore the note's color. On a large pane that is loud,
and a dark yellow reads as olive green. The notes area also always showed line numbers, which help
with code and distract in prose.

## Options
| Option | For | Against |
| --- | --- | --- |
| Keep the whole surface colored | nothing changes | loud, muddy yellow in dark sets |
| Weaken every tone | one place to change | sticky notes lose their nature, colors get hard to tell apart |
| Color on head and edge, the surface neutral, the old look as a choice (chosen) | the color set decides how text looks, the note is still known by its color | one more setting |

## Decision
- **`noteTint`** in `settings.json`: `calm` (default) or `full`. A missing or unknown value reads as
  `calm`; an older build drops the field when it writes the file. The settings page sends it with
  the other settings, and every window follows the change event it already listens to.
- **Variables, no rules per part.** Calm, the pane gets `--note-edge` alone and keeps the neutral
  defaults of `.note-pane`; only `.hangar-head` gets the note's whole tone (`openNoteVariables` in
  `src/colors.ts`). Status line, preview, links, code and the chat follow without rules of their
  own. An edge of 3 px runs down the pane's left side.
- **Always in full color:** sticky notes and the look Paper. The setting says so, and is shown only
  in the look Hangar, where it does something. The narrow window was already neutral with a strip.
- **Locked notes** follow the setting. **Shared notes** show no color in the page, as before.
- **Line numbers** are off in the notes area. One choice for private, shared and locked notes lives
  in localStorage (`hangar-note.area.lineNumbers`), beside the sticky notes' own choice, with a
  switch in the status line and one in the settings. The preview has no numbers and no switch.

## Consequences
- `src/appearance.test.ts` measures the calm surface in all 12 sets and with all accents: text,
  status line, column of numbers, code blocks and selection. `src/colors.test.ts` keeps measuring
  the notes' own tones, which the head still uses.
- Whoever wants the old picture back sets "Whole note" and switches the line numbers on.
- Related: [[0004-switchable-looks]], [[0045-color-sets]].
