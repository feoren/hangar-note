---
title: "ADR 0039: Cards placed freely in the paper look"
type: decision
status: accepted
superseded_by:
tags: [ui, paper, cards, drag, meta]
sources: []
created: 2026-12-22
updated: 2026-12-22
---

# ADR 0039: Cards placed freely in the paper look

## Context
The paper look ([[0004-switchable-looks]]) lays its cards out in a grid: every row starts on one line,
so a short card leaves a hole below it. The owner asked on 2026-12-22 for cards that stick freely, can
be moved with the mouse and keep their place.

## Options

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| A free board: a card lies where it was dropped (chosen) | what the owner asked for | needs a rule for new cards and narrow windows |
| Columns of tightly packed cards, dragging changes the order | always tidy | the place is not free |

## Decision
- A card lies at the point it was dropped, overlapping allowed; the card moved last lies on top.
- Cards without a place of their own fill the free room in columns, each directly below the one
  above, in the list's order, around the placed cards. So nothing starts on a common line, and a
  new note never covers a placed card.
- One place per note, the same in every view: `card: { x, y, z }` in logical pixels from the board's
  corner, in the note's entry of `meta.json`, written only when set (read, modify, write under its lock,
  [[0009-native-sticky-window]]). Hangar's files stay untouched.
- Drawing keeps a card inside the board's width without changing its stored place, so a wider
  window brings it back. Below 560 px the one column stays, without moving.
- One drag gesture: dropped on the board it moves the card, dropped on a category it files the note
  as before. Several selected cards move together.
- Keyboard: Alt+arrow keys move the focused card; the plain arrow keys go to the nearest card in that
  direction. "Tidy up cards" forgets the places of the cards shown, with Undo.

## Consequences
- An older build drops the `card` of every note on its next change of `meta.json`, since it writes
  the whole file without the fields it does not know. The cards then lie in the columns again; notes,
  colors and window places stay.
