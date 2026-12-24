---
title: "ADR 0048: Desktop sets"
type: decision
status: accepted
superseded_by:
tags: [sticky-notes, windows, tray, storage, security]
sources: []
created: 2026-12-24
updated: 2026-12-24
---

# ADR 0048: Desktop sets

## Context
The owner wants to keep the sticky notes on the desktop, with their places, under a name ("Work",
"Private") and to switch between them with one click. Switching must never lose a note or typed
text.

## Options
| Option | Advantage | Disadvantage |
| --- | --- | --- |
| A set field per note in `meta.json` | no new file | a note could be in one set only; older builds drop the field |
| Only hide and show windows | nothing to save | one WebView per note of every set stays alive ([[0010-stay-on-tauri]]) |
| A file of its own, windows closed and built on a switch (chosen) | sets are independent of each other; no resources for notes away | a switch builds windows |

## Decision
- **Storage:** `sets.json` in Hangar Note's data folder, changed by read, modify, write under its
  lock ([[0005-shared-notes-folder]]), read tolerantly, at most 20 sets of 100 notes, names up to
  40 characters. Per note: scope, ID, place and size, "keep on top", rolled up, tab group. Colors,
  see-through, "only with its project" and "only with one program"
  ([[0052-pinned-to-a-program]]) belong to the note, not to a set. A switch keeps them; a note it
  puts on the desktop shows until its context changes, and one of another program then steps aside.
- **Core** (`sets.rs`): pure rules for the list, `snapshot` of the desktop, and `apply`, one write
  of `meta.json` for a whole switch. Tabs of one window share the shown tab's place.
- **Switch** (`desk_sets.rs`, order in `sets::save_leaving`): every sticky note about to leave
  and the notes area save first, with no lock held; the leaving windows are then hidden, so nothing
  more is typed into them, and are asked once more. A view that has still not rendered holds
  nothing typed and may leave; one that rendered meanwhile is asked. A sticky note that cannot
  save or does not answer comes back; if the notes area cannot, in either round, nothing changes
  and all windows come back. While a window is marked as leaving, nothing else shows it; the windows that go keep the mark until they are destroyed. Then
  `meta.json` changes and the windows follow under the tabs' lock ([[0043-sticky-note-tabs]]):
  new windows first, only the last one with the focus, then the old ones are destroyed. Switches
  do not overlap; a panic in one does not block the next.
- **What is not there:** deleted or archived notes of a set are skipped and counted; if none is
  left, nothing changes. A window that cannot be built takes its note off the desktop again and is
  counted. The notes area says each number.
- **Limits:** a desktop with more than 100 sticky notes is refused when saving, never cut.
- **Undo** of an update gives the former notes back, never a former name.
- **Places** that no screen shows are brought back by the rules that exist ([[0018-see-through-and-arranged-sticky-notes]]).
- **Where:** "Desktop sets" in the View menu of the notes area (save, show, update, rename, delete,
  with "Undo" for update and delete in this run); in the notification area a submenu with the sets,
  once there is one.
- **Security:** the commands answer only to the notes area (capability `hub`); it learns a set's
  ID, name and number of notes, never its notes. A sticky note learns nothing about sets.

## Non-goals
- Shared (team) sticky notes: they need their vault open; a switch leaves them as they are.
- A current set that follows later changes; a set changes only by "Update".

## Consequences
- > [!question] Unverified
  > Flicker and stacking order of a switch with many notes, mixed-DPI places and the tray submenu on
  > real Windows: hand checks. The window flows need real windows and have no tests.
