---
title: "ADR 0034: Docking sticky notes while they are dragged, and rolling them up to the title bar"
type: decision
status: accepted
superseded_by:
tags: [sticky-notes, windows, dpi, monitors, win32, accessibility, i18n]
sources: []
created: 2026-12-20
updated: 2026-12-20
---

# ADR 0034: Docking sticky notes while they are dragged, and rolling them up to the title bar

## Context
Two requests for the sticky notes on the desktop ([[0001-foundation]], [[0018-see-through-and-arranged-sticky-notes]]):

1. **Docking:** a note dragged with the mouse snaps to the edges of the work area (the screen
   without the taskbar) and to the edges of other visible notes, about 10 logical pixels away, scaled
   per monitor, also with mixed DPI. Holding Alt switches it off for that drag. No trembling and no
   fight with Windows Snap.
2. **Rolling up:** a double click on the title bar shrinks the note to its title bar and back. The
   full height is remembered, the state survives a restart, a rolled-up note never remembers its
   small height as its size, its height cannot be dragged while its width can. Errors and
   conflicts must stay visible. Arranging, hiding by project ([[0028-project-sticky]]),
   see-through and DPI changes must still work. Reduced motion means no animation. Shared sticky
   notes get both where their window logic is the same.

Stays as in [[0010-stay-on-tauri]]: the windows are Tauri windows, the Rust side owns every window
operation, the view asks through commands, `meta.json` is changed only by read, modify, write
under its lock.

## Options

### Docking
| Option | Advantage | Disadvantage |
| --- | --- | --- |
| Move the window again after the drag ends (snap on release) | no Win32 code | the note visibly jumps at the end; no feedback while dragging |
| Move it while dragging from `WindowEvent::Moved` | no `unsafe` | every correction is a second `SetWindowPos` fighting the system's move loop, which sets the position again from the pointer on the next mouse move: visible trembling at an edge |
| Subclass the window and answer `WM_MOVING` (chosen) | the system's move loop hands over the rectangle it is about to apply; changing it in place makes the window follow the edge from the first frame, with one move and nothing to fight. The proposal is not docked itself, see below | Windows only, a little `unsafe`, needs `comctl32`'s subclassing |

Why it does not fight Windows Snap: a sticky window is `maximizable(false)`, so it has no
`WS_MAXIMIZEBOX`, and Aero Snap (drag to a screen edge) needs that style. The sticky windows are
also moved by `start_dragging`, which hands the drag to the system's own move loop, the loop that
sends `WM_MOVING`.

### Rolling up
| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| What shrinks | the window to the header's height (chosen) | the note is really small: it takes the desktop space of a title bar and the windows below show | needs the window's limits changed |
| | only the content, the window stays tall | no window code | a tall empty window still takes clicks and space |
| Height not draggable | min and max inner size both 36 logical pixels, width range unchanged (chosen) | the system enforces it (`WM_GETMINMAXINFO`), also for resizing from the edges, DPI aware because tao keeps the limits logical | none found |
| | `set_resizable(false)` | simple | the width is locked too |
| Where the full height lives | the existing `bounds` entry of `meta.json`, never replaced by a rolled-up height (chosen) | an older build that drops the new field still has the full height; nothing to migrate | the saver needs to know that a window is rolled up |
| | a second field `fullHeight` | explicit | two heights to keep consistent, and an older build writes a small one into `bounds` |
| How the saver knows | the event carries a `rolled` flag read from `RolledNotes` when it is seen (chosen) | no race with the order of the `meta.json` write and the window resize | one more managed state |
| | the saver reads `rolledUp` from `meta.json` when it writes | no state | an event seen before the flag flipped could be written after it |
| Way out for the keyboard | a menu item "Roll up" in the note's menu, and a button in the rolled-up header that rolls out (chosen) | the menu would not fit a window 36 pixels high, so rolling out has a focusable button of its own | one more icon |
| | a key combination | | the project rule is never Ctrl+letter alone where a text field needs it, and no other combination is worth teaching for a rare action |

### Where the state is stored
`rolledUp` in `meta.json` beside `seeThrough` and `projectOnly`, written only while on.

- **Older builds drop unknown fields.** `NoteLook` is deserialized and written again as a whole
  when a build changes an entry (a drag, the color). A build before 0.9.0 therefore removes
  `rolledUp` from the entries it touches. `meta.rs` never had `deny_unknown_fields` (checked with
  `git log -S` over the file's history, 2026-12-20), so no build refuses a file that has the field.
- **Accepted:** the cost of the loss is that the note opens at its full height instead of rolled
  up, which is the safe direction: all of its text is visible, the full height was never lost
  (`bounds` is not touched by rolling), and one double click rolls it up again. This differs from
  pins ([[0015-pin-today-templates]]), whose loss silently reorders a list; it is the same
  reasoning as for `seeThrough` in [[0018-see-through-and-arranged-sticky-notes]].

## Decision

### Docking
- **Pure rule** (`crates/hangar-note-core/src/snap.rs`): `snap_move(moving, work, others, reach)`
  takes the rectangle wanted for the moving window, the work area of its monitor and the
  rectangles of the other visible notes, all in physical pixels, and returns the top left corner
  to use. Each axis is pulled by at most `reach` to the closest candidate edge: the work
  area's two edges, and for every note that lies next to it on the other axis (within the reach)
  its left edge to the other's right edge (side by side) or left edge (aligned), and alike for the
  other three. Ties go to the work area. `reach(scale)` is `SNAP_DISTANCE` (10 logical pixels)
  times the scale of the monitor. Non finite input leaves the place as proposed.
- **Why the proposal is not docked (review finding, 2026-12-20):** `snap_move` itself keeps
  nothing between calls, but the system builds the next `WM_MOVING` rectangle on the one the
  handler changed last (Wine `dlls/win32u/defwnd.c`, ReactOS `nonclient.c`, read by the review, not
  re-read here; Microsoft's page for `WM_MOVING` says only that lParam is the window's current
  position in screen coordinates and that TRUE is returned when the message is processed). Docking
  the proposal would therefore pull a slowly dragged note back by one step at a time and never let
  it go. `Grip` fixes that: at `WM_ENTERSIZEMOVE` the offset from the window's corner to the
  pointer is taken, and every `WM_MOVING` docks `pointer minus offset` (`Grip::wanted`), which
  depends on nothing the docking did before, and writes it also when nothing docks and while Alt is
  held (Alt switches the docking off, not the rewriting). Test: the pure
  `the_pointer_decides_not_the_proposal_so_a_slow_drag_gets_free` runs 1 pixel steps and shows the
  proposal based way stuck at the edge while the pointer based one is free after more than 10 px.
  A drag by keyboard (`WM_SYSCOMMAND` `SC_MOVE` with a zero hit test nibble) is left as the system
  proposes; `WM_DPICHANGED` in a drag takes the offset anew from the next proposal; the state is
  dropped at `WM_EXITSIZEMOVE` and `WM_NCDESTROY`.
- **Invisible borders (review finding):** the window rectangle (`GetWindowRect`) may include
  invisible resize borders since Windows Vista; the visible bounds are DWM's
  `DWMWA_EXTENDED_FRAME_BOUNDS`, which are not adjusted for DPI (Microsoft Learn, `GetWindowRect`,
  read 2026-12-20). The window code takes the margins as the difference of the two rectangles of
  the moving window as it is now (`Margins::between`), uses the other notes' visible rectangles
  (fallback: the whole one) and docks visible edges (`snap::dock`), so notes meet without a gap.
  Tests with margins 8/1/8/8 at the screen edge and between two notes. Mixed DPI: margins are
  physical pixels of the window's current scale, so for the moment between crossing a monitor
  border and `WM_DPICHANGED` they may be off by the scale ratio.
  `bounds::arrange` and `bounds::unrolled_place` work on the whole outer rectangle
  (`outer_position` and `outer_size`) and keep doing so: arranging leaves its 16 px margin plus
  the border to the edge, and rolling out stays within the work area by at most the border.
- **Window code** (`src-tauri/src/snap.rs`, Windows): `SetWindowSubclass` with its own id on every
  sticky window after it is built (on the main thread, `run_on_main_thread`; a window closed in the
  meantime makes the call fail, which is logged), `WM_MOVING` changes the `RECT` in place and
  answers TRUE, `WM_NCDESTROY` removes the subclass. The work area comes
  from `GetMonitorInfoW` for `MonitorFromRect(..., NEAREST)` of the proposed rectangle, its scale
  from `GetDpiForMonitor(MDT_EFFECTIVE_DPI)`, so mixed DPI uses the monitor the note is on at
  that moment. Other notes are the registered sticky windows that are visible, not minimized and
  not cloaked (`DWMWA_CLOAKED`, other virtual desktops), their visible rectangle (DWM extended
  frame bounds, not `GetWindowRect`, which may include invisible borders). Alt is read with
  `GetAsyncKeyState(VK_MENU)`. Notes hidden by their project ([[0028-project-sticky]]) are hidden
  windows and so no target.
- **Elsewhere:** `snap::attach` is empty; the crate compiles without any Win32 code.
- **`unsafe`:** only in `src-tauri/src/snap.rs`, every block with a `// SAFETY:` comment:
  `SetWindowSubclass`, the `RECT` pointer of `WM_MOVING`, `DefSubclassProc` and
  `RemoveWindowSubclass`, and the plain Win32 queries (`GetAsyncKeyState`, `MonitorFromRect`,
  `GetMonitorInfoW`, `GetDpiForMonitor`, the window queries). New features of the `windows` crate already in the tree: `Win32_Graphics_Dwm`,
  `Win32_Graphics_Gdi`, `Win32_UI_HiDpi`, `Win32_UI_Input_KeyboardAndMouse`,
  `Win32_UI_WindowsAndMessaging`; no new crate.

### Rolling up
- **State:** `NoteLook::rolled_up` (`rolledUp`) in `meta.json`. The views do not read it from the
  note or the look: they ask the window's own state, `RolledNotes`, through `note_rolled_up` and
  `shared_sticky_rolled` when they start (review finding), so it is known even when reading the
  note fails, and neither a reload of the note nor a change of color, keep on top, see-through or
  project can write an old roll state back. `bounds::ROLLED_HEIGHT` is 36 logical pixels,
  the header's height in `styles.css`.
- **Unknown state (review finding):** the view's start question may fail or stay unanswered (1.5
  seconds). The state is then unknown, and with a notice on the view asks to roll out. Asking to
  roll out a window that is not rolled up changes nothing (`windows::roll_plan`), so asking in
  doubt is safe. A late start answer never overwrites the answer of a roll request the backend
  gave; a request that failed or was refused answers nothing and leaves the start answer alone.
- **What is written for a rolled-up window** (`bounds::remember`): place and width as seen, the
  height of the entry as it was (the default height if none is usable, never below the minimum).
  A window that is not rolled up is written as seen. `bounds::full_height` is the height rolling
  out restores, `bounds::unrolled_place` lifts a window that would leave its monitor when it grows
  back (measured with that monitor's scale, never above the work area's top edge, and a lost
  window is left to `rescue`). `bounds::arrange` measures a rolled-up note with its small height.
- **Commands:** `set_note_rolled_up` and `note_rolled_up` (capability `note.json`),
  `shared_sticky_roll` and `shared_sticky_rolled` (`shared-note.json`), each for the window's own note only (`sticky_of`, the desk's target), both
  answering `RollAnswer { rolledUp, saved }`. No `core:window` permission was added.
- **Rolling up** writes `rolledUp` and the full height to `meta.json` first and only then shrinks
  the window (min, size, max, in that order so every size is inside the limits set at that
  moment). When the write fails, the note stays open and the command fails; when the window call
  fails, the window and the entry are put back and the command fails.
- **Rolling out** changes the window first (max, min, size) and writes afterwards: a failed write
  must never keep the text of a note hidden, so it answers `saved: false` and the note says that
  the state could not be saved (`note.rollNotSaved`). A refused command says `note.rollFailed`.
- **Saving:** rolling up flushes the editor first and does not roll when the save failed (the
  note's own line says why). A rolled-up note hides all its notices, so any of them (failed save,
  text too large, a file changed outside, a refused close, a note deleted outside, a note that
  could not be read, and for a shared note every state of the vault but open, any line or the
  old-key question) rolls it out by itself (`useRollUp`). A note that is only read-only does not:
  its line says nothing that hiding could lose, and forcing the note open would fight a person who
  rolled it up on purpose.
- **Window state:** `RolledNotes` (set of labels) is entered before the window is built or shrunk
  and left when it is destroyed; `on_window_event` reads it for every `Moved` or `Resized` and
  passes the flag to the saver. `BoundsMessage::Moved` carries it, so what is written depends on
  what was seen, not on when the write runs.
- **Starting rolled up:** `build_sticky` builds the window at 36 pixels with the same limits; the
  place is still checked against the full remembered height and `bring_back` rescues a lost
  window.
- **DPI changes:** the limits are logical (tao converts them with the current scale), the stored
  height stays the full logical height, so a window moved to a monitor of another scale stays
  title bar high there and rolls out to the same logical height.
- **Header height:** the window is 36 px high in both looks, so the rolled header is 36 px with its
  own padding in both (`.note.rolled[data-look] .note-head`); the paper look's header is 40 px
  otherwise. The check scenes `rolled-up` and `rolled-up-paper` measure it.
- **View** (`src/rollUp.ts`, `NoteWindow.tsx`, `SharedNoteWindow.tsx`): a `mousedown` with
  `detail === 2` on an element that carries `data-tauri-drag-region` (the header, its title and its
  filler, never its buttons or the Drive sign) rolls; `.note.rolled` hides everything but the
  header (`display: none`, so also out of the tab order) while the editor stays mounted and keeps
  its text, cursor and undo. A paper note shows its title in the rolled header. The focus moves to
  the roll out button after rolling up and back to the editor after rolling out, never at the
  start. The fade back in (160 ms) is inside `prefers-reduced-motion: no-preference`; the window
  itself changes at once in both cases.

### Double click on the title bar before this change
Checked in the code and in Tauri 2.12.7: a sticky note's header is a `data-tauri-drag-region`, and
Tauri's own script turns the second mouse press there into `internal_toggle_maximize`, which does
nothing for a window that is not maximizable (`is_maximizable` is false: `maximizable(false)` in
`build_sticky`). There is no rename on a double click (a sticky note's title follows its first line
and is changed in the notes area). So **no conflict**: the double click did nothing. The first press
of the pair still starts the system's drag through `start_dragging`; the second one arrives as
`detail === 2`, which both Tauri's script and the new handler see (React's handler runs first), and
Tauri's call stays a no-op.

## Consequences
- A build before 0.9.0 that changes the entry of a rolled-up note unrolls it for good (see above).
- A rolled-up window is 36 pixels high on every monitor scale as long as the scale is a whole
  physical pixel count; between scales the rounding may differ by one pixel, which the equal
  minimum and maximum absorb.
- Docking is checked by tests of the pure rules and of the message path (a real `WM_MOVING` to a
  window of the system's `STATIC` class), not on the real move loop of a tao window.
  > [!question] Unverified
  > Not observed on real Windows, as no app was started in this work: that `WM_MOVING` arrives
  > during `start_dragging`'s loop with the behavior Wine and ReactOS show; the size of the
  > invisible border of tao's windows (the coordinator reports about 8 px left, right and bottom at
  > 100 %); that the second press of the double click reaches the page after the first press's drag
  > loop; the feel on a mixed DPI setup.
- Hand checks after building:
  - Drag a note to the work area's edges (not the taskbar), to another note's edges, side by side
    and aligned; it should slide on without trembling and let go when pulled away; Alt held:
    free. A note on a 150 % monitor docks from about 15 physical pixels.
  - Double click the title bar: the note shrinks to its title bar, the buttons stay, the height
    cannot be dragged, the width can; again: it grows back to the height it had, a note near the
    bottom edge grows upwards as far as needed.
  - Roll up, quit, start: still rolled up; edit `meta.json` by hand, `bounds.height` is the full
    height. With the app running as 0.8.0 on the same file: the note opens unrolled.
  - Rolled up with "Arrange sticky notes": the columns use the small height; "Show only with the
    active project" hides and shows a rolled-up note as small as before; a see-through note
    fades rolled up too.
  - Make a save fail (read-only copy of the folder in the isolated root) while a note is rolled
    up: it rolls out and shows the notice.
  - Windows' reduced motion setting ("Show animations in Windows" off): no fade when rolling out.

## Evidence
- Tauri 2.12.7: `src/window/scripts/drag.js` (`detail === 2` calls `internal_toggle_maximize`),
  `src/window/plugin.rs` (`internal_toggle_maximize` maximizes only when `is_resizable()` and
  `is_maximizable()`).
- Microsoft Learn, `WM_MOVING` (lParam: pointer to a RECT with the window's current position in
  screen coordinates, change its members to change the drag rectangle, return TRUE when processed)
  and `GetWindowRect` (may include invisible resize borders since Windows Vista; DWM extended frame
  bounds for the visible ones, not adjusted for DPI); both pages read 2026-12-20. Wine
  `dlls/win32u/defwnd.c` and ReactOS `nonclient.c` for the proposal built on the changed rectangle:
  from the review's reading, not re-read in this work. `SetWindowSubclass` must be called from the
  window's thread: documentation not re-read.
- `windows` 0.62.2 sources in the Cargo registry for the signatures used.
- Tests: `snap::imp::tests::the_subclass_follows_the_pointer_and_not_the_proposal` sends
  `WM_ENTERSIZEMOVE` and a real `WM_MOVING` to a window of the system's `STATIC` class that carries
  the subclass and reads the rewritten rectangle back against the monitor's own work area; further
  tests for the keyboard move, `WM_DPICHANGED` and the end of the move.
- Code: `crates/hangar-note-core/src/snap.rs`, `bounds.rs`, `meta.rs`; `src-tauri/src/snap.rs`, `windows.rs`, `commands.rs`, `shared_desk.rs`,
  `src-tauri/capabilities/note.json`, `shared-note.json`; `src/rollUp.ts`, `src/NoteWindow.tsx`,
  `src/SharedNoteWindow.tsx`, `src/styles.css`; check scene `rolled-up` of `tools/readme-shots`
  (`--scene rolled-up --out <dir under tests/.tmp>`).
