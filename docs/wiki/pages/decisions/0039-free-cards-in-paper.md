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

## Amendment 2026-12-22: Fixed, Snap and Free
The owner wants to choose how cards behave: fixed, free, or sticking to a grid like an anchor.

- One choice for the whole board, kept in the settings: **Fixed**, no card is moved, by mouse or by
  keyboard; dropping a card on a category still files it. **Snap**, a moved card comes to rest on the
  grid. **Free**, a card lies exactly where it is dropped, as before and the default.
- The grid has the columns of the cards without a place (card width plus gap) and even steps down.
- Switching moves no card and forgets no place: the choice applies from the next move on, so
  trying a mode never costs an arrangement. "Tidy up cards" stays the way to order everything.

How it is built:
- `cardMode` (`fixed`, `snap`, `free`; anything else reads as `free`) in `settings.json`, changed only
  by the hub command `set_card_mode`; the settings page's save keeps it.
- The switch is a radio group beside "Tidy up cards", words where the bar has room for them and icons
  below that (an anchor for Fixed, since a lock means encrypted or read only and a pin means
  pinned), away below 560 px where no card moves anyway.
  "Tidy up cards" is hidden on a fixed board: a button that moves every card would contradict it.
- The grid: columns 290 px apart, steps of 20 px (`GRID_ROW`), the step of Alt+arrow on a free board.
- Placed cards are solid: a card that would lie on one takes the nearest free place in its column, up
  or down. Cards without a place make way, as on a free board; treating them as solid too would send
  every card to the end of a full column. Only the cards shown count, so a card hidden by a search
  can lie below one snapped there.
- A place counts as taken where its card is drawn once the moving cards are gone: a card that only
  looks out from below a moving one goes back to its own place after the drop.
- The free place can be far away. After the drop the view goes to the card; while dragging, an arrow
  at the upper or lower edge shows the way to an outline out of sight.
- Several cards move as one block, their columns and rows apart kept; cards that covered each other
  end up one below the other. The whole block looks for the free place.
- Alt+arrow goes to the next free field in that direction, past any card in the way, and does nothing
  where only the edge is left. That includes a card whose column has no free room above it.
- Fixed means that cards cannot be moved, not that they stay where they are: a card without a place
  still follows the list's order, so it moves when a note changes. The texts say it that way.
- On a fixed board the drag gesture only files a note; over the board the cursor stays plain.
