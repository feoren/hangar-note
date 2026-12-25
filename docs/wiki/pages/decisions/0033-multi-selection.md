---
title: "ADR 0033: Selecting several notes in the list"
type: decision
status: accepted
superseded_by:
tags: [notes, ui, accessibility, shortcuts, i18n]
sources: []
created: 2026-12-20
updated: 2026-12-25
---

# ADR 0033: Selecting several notes in the list

## Context
Filing, pinning, archiving or deleting twenty notes took twenty trips through a row menu. The
archive (ADR 0032) made this worse, because finished notes are now moved in bulk. The owner asked
(0.9.0 plan, 2026-12-20) for a multi-selection in the list of private notes.

What holds already: every action on a note is a single backend command (`set_note_color`,
`set_note_pinned`, `set_note_category`, `set_note_archived`, `delete_note`, `restore_note`); each
one takes the folder's lock, changes one note and announces `notes-changed`. The notes area reloads
the folders, the categories and the list on every such event. `useNotesArea.tsx` is already very
large, so new logic must not grow it.

## Options
- **A. Selection in the frontend over the existing commands** (chosen): pure functions in
  `selection.ts`, a hook `useSelection.tsx`, the commands run one after another.
- **B. New bulk commands in the backend** (`set_archived_many` and the like): one lock for the
  whole batch, one event. More Rust surface, one more place where "all or some" must be told, and
  the single commands already hold every rule (sticky notes, read only, marks).
- **C. `role="listbox"` with `aria-selected` for the rows**: the standard pattern for a selection.
  Rejected: a row is a button that opens the note and carries nested tools; options may not
  contain interactive content, and the plain click must keep opening.

## Decision
**Marking.** Ctrl+click (Cmd on macOS) toggles one note, Shift+click selects the range from the
anchor, Ctrl+Shift+click adds a range. On a focused row (never in a text field): Shift+arrow
extends, Ctrl+Space (Cmd+Return on macOS, see below) toggles, Ctrl+A selects everything shown, Escape clears. A plain click opens
a note as before and ends the selection. All keys live in `shortcuts.ts` with tests and in the
shortcuts dialog. Only private notes can be selected; shared and team rows cannot. A change of
view, scope, search or filter ends the selection; after a reload only notes still shown stay
selected. Archived notes found by a search are selectable; "Move to archive" skips them and is
hidden when all selected are archived. Bringing back in bulk is not offered.

**Acting.** From two selected notes a bar at the foot of the list shows the count and: color,
categories, pin or unpin, move to archive, delete, clear. The row menu of a selected row, a drag
of a selected row onto a category, and the Delete key on a selected row act on all selected notes;
a row outside the selection keeps its own single menu and drag. While the notes are read only the
bar offers only the count and "Clear selection".

**Commands.** Since [[0055-bulk-commands]] the actions no longer run the single commands one by
one; the rules below hold as written.

**One step, one undo.** Actions and their "Undo" queue: one asked for while another runs
waits its turn and starts from the list as the one before left it; none is dropped. Each action runs the single commands one after another in the list's
order, and ends in one notice with one "Undo" that reverts exactly the notes the action changed.
A read-only error stops the run (the rest is reported as not done). A partial failure says so
honestly ("3 of 5 ..."), names the first reason, and the notes that failed stay selected and
unchanged. If nothing went through, the plain error shows. A drag onto a category counts only the
notes it really added; when all were in it already it says so ("already in") and changes nothing.

**Open note and desktop.** Before notes are archived or deleted, a tick on a card on its way
lands and the open note, if among them, is saved first; an archived open note closes as in the
single flow, an empty new one is dropped. Notes on the desktop go through the same single commands
as one action (they take the sticky note back).

**No bulk command, but a held reload.** The cost of the single commands is one reload burst per
note (folders, categories, list, open note), which would flicker the list and make 200 notes
slow. Instead of a backend command the notes area ignores `notes-changed` while an action runs and
loads once at its end (`reloadsHeld`, `afterBulk`). A bulk command stays an option if the lock
itself proves to hurt: sequential commands take and release the lock per note, so another writer
may interleave between two of them, which is acceptable because each note is changed independently.
The timing at 200 notes was not measured here (the app must not run in this environment)
[UNVERIFIED].

**Accessibility.** The state is not in color alone: a check mark in the row and an off-screen
"Selected" inside the row's button, so the accessible name carries it. A persistent
`role="status"` region announces the count whenever it changes. The bar is a `role="group"` with a
label (not a toolbar, so no roving arrow keys are promised). Ctrl+Space is prevented on key down
and key up, so the button's own Space click does not open the note.

**macOS.** Cmd+Space opens Spotlight and Ctrl+Space switches the input source, so neither reaches
the app. The Mac toggles with Cmd+Return instead: Cmd stays the key that toggles, as with
Cmd+click, and Return on a focused row is the row's own key; the key press is prevented, so the
button's Return click does not open the note. Option+Space was rejected: global launchers often
claim it, and it types a no-break space in text. Whether no system or common app claims Cmd+Return
was not checked on a Mac [UNVERIFIED].

## Consequences
- No change to `marks.json`, Hangar's files or the contract notes-shared 1; no new backend code.
- Between two commands of a bulk run another writer may change the notes; a command that fails
  then is counted as failed, not hidden.
- An Undo after a partial failure only takes back what was done.
- Texts: `selection.*` and `keys.select*` in all 12 languages, with `.one`/`.other` pairs.
- Hand checks left for the owner: the real app with 200 notes (timing, flicker), a screen reader
  reading the count and "Selected", Cmd+Return on macOS, dragging with a selection onto a category.

## Evidence
- `src/selection.test.ts`, `src/shortcuts.test.ts`, and the block "selecting several notes" in
  `src/NotesArea.test.tsx` (all three looks).
- The check scenes `selection` and `selection-paper` of `tools/readme-shots` (Ctrl+click and
  Shift+click, the marks and the bar, dark and light), looked at 2026-12-22: a card showed its
  check mark twice (beside the title and in its marks), now only in its marks, with "Selected"
  once inside its button.
- ADR 0032 ("For the next steps": multi-select needs only `set_archived` per note).
