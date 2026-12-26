---
title: "ADR 0081: Spacing of list and sidebar"
type: decision
status: accepted
superseded_by:
tags: [design, settings, accessibility]
sources: []
created: 2026-12-26
updated: 2026-12-26
---

# ADR 0081: Spacing of list and sidebar

## Context
Some want to see many notes at once, others want room around each. The text size and the lines per
note exist already; the air between rows was fixed.

## Options
| Option | For | Against |
| --- | --- | --- |
| Three steps as CSS variables whose fallback is today's value (chosen) | "Normal" is unchanged by construction, one place for the numbers | each affected declaration names its variable |
| A free slider | any value | more to check, little gain |
| Separate style sheets per step | no variables | rules repeated and drifting apart |

## Decision
- Compact, Normal (default) or Airy for the list, the Paper cards and the sidebar, under
  Appearance and in the command search; it applies at once. Stored as `density` in
  `settings.json`.
- `data-density` on the root element sets the variables (`src/density.css`); without it every
  declaration keeps its own value.
- Compact keeps every mouse target at 24 px or more.
- Editor, sticky notes and dialogs do not change.

## Consequences
- A new row style that should follow the setting has to use a `--d-` variable.
- An older build drops the field when it writes the settings, and Normal applies.
