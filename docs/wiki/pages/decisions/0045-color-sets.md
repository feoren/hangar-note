---
title: "ADR 0045: Color sets and accent"
type: decision
status: accepted
superseded_by:
tags: [settings, theme, ui, accessibility]
sources: []
created: 2026-12-24
updated: 2026-12-24
---

# ADR 0045: Color sets and accent

## Context
The app knew light and dark. The owner asked for several color themes, chosen as in Hangar's
settings.

## Options
1. One stored name for everything, as Hangar has it (`theme: "paper"`). A build without color sets
   reads `theme` strictly and would lose the whole `settings.json` over such a name.
2. A fixed set beside the mode, plus a pair for "Same as system": three fields that can contradict
   each other, and the sun and moon in the sidebar would not know which set to return to.
3. The mode in `theme` as before, plus one set per mode.

## Decision
- **Option 3.** `theme` stays system, light or dark; `lightAppearance` and `darkAppearance` hold the
  set of each mode, `accent` the accent. Choosing a tile stores the set for its mode and fixes that
  mode. Unlike in Hangar, a chosen set is therefore also what "Same as system" shows for its mode.
- **Hangar's twelve sets** with its surfaces (`src/appearance.ts`); light and dark stay this app's
  own two and repeat the blocks of `styles.css`. Unknown names, or a set of the other mode, read as
  plain light or dark.
- **Five accents**, the logo's orange first and by default. On dark sets a button is the accent
  under dark text, as this app's orange always was, not Hangar's deeper fill under white.
- `data-theme` keeps the two modes for the note colors and the native title bar. The sets put their
  tokens on the root element of every window; print keeps its own colors.
- Links and ticked boxes in notes follow the accent (`--note-accent: var(--accent)`).
- `--edge-shade` darkens the edges of the note colors on the tinted light sets, where they would
  fall below 3 : 1.

## Consequences
- An older build drops the three fields when it writes the file; the defaults apply again.
- Every set with every accent is measured in `src/appearance.test.ts`: text 4.5 : 1 (7 : 1 in high
  contrast), marks and note edges 3 : 1, over the fixed and own note colors.

## Evidence
`src/appearance.test.ts`, `color_sets_read_tolerantly_and_keep_to_their_mode` in
`crates/hangar-note-core/src/settings.rs`.
