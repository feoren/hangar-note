---
title: "ADR 0018: See-through sticky notes, arranging them and finding lost ones"
type: decision
status: accepted
superseded_by:
tags: [sticky-notes, windows, transparency, monitors, dpi, tray, capabilities, i18n]
sources: []
created: 2026-11-29
updated: 2026-11-29
---

# ADR 0018: See-through sticky notes, arranging them and finding lost ones

## Context
The owner asked for two functions on 2026-11-29:

1. **"Haftnotiz durchsichtig und immer im Vordergrund"**: per sticky note, it can stay above every
   window and turn half transparent while the pointer is not on it. "Keep on top" exists since
   [[0001-foundation]] (`onTop` in `meta.json`, `set_note_on_top`); the transparency is new. It
   applies only while the pointer is elsewhere and the note has no focus, and never so far that the
   note cannot be found again.
2. **"Haftnotizen aufräumen und wiederfinden"**: one command lays out every sticky note neatly or
   brings back windows that are lost (after a monitor was unplugged, or the resolution or scaling
   changed); lost ones come back at the start by themselves as well.

Both settings of a note must survive a restart where its place is kept: `meta.json`, Hangar Note's
own file, changed only by a read, modify, write under `.meta.json.lock` ([[0010-stay-on-tauri]]).
Nothing goes into Hangar's notes files ([[0005-shared-notes-folder]]).

## Options

| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| How a note turns see-through | `WS_EX_LAYERED` and `SetLayeredWindowAttributes(LWA_ALPHA)` on the window | switches at runtime on any window; no change for notes without the setting | `unsafe` Win32 code; WebView2 hosts its content in a child window of another process drawn through DirectComposition, and whether a layered parent fades it (or shows it black) was not established; the hover state would have to travel to the backend over a new command |
| | a transparent window (`WebviewWindowBuilder::transparent`) and the note's own CSS opacity (chosen) | Tauri's own option, no `unsafe`; the hover and focus are known where they happen, in the view; the fade can wait and ease in CSS; checkable in the browser harness | every sticky window is built transparent, also for notes without the setting; transparency needs the window from its start, so it cannot be switched on later for one window alone |
| | rebuild one window transparent when the setting is switched on | only see-through notes are transparent | the note saves, closes and opens again on every switch; cursor and undo are lost |
| Controls | a pin button in the header | one click | a fourth button in a header kept small on purpose; "Keep on top" already sits in the menu |
| | an item in the note's menu, next to "Keep on top" (chosen) | the two settings side by side, nothing new in the header | one click more |
| Pointer and focus | the backend polls the pointer against the window | independent of the view | a timer per note |
| | the view's own `mouseenter`/`mouseleave` and the window's `focus`/`blur` (chosen) | no IPC, no timer; the note already tracks its hover for its tools | a missed `mouseleave` leaves the note solid (harmless: it stays findable) |
| Where lost windows are recognized | in logical pixels before the window is built (as since [[0001-foundation]]) | known before anything shows | on monitors of different scaling a logical coordinate names a different place per monitor |
| | in physical pixels on the built window, each monitor with its own scale (chosen, in addition) | the place the system really chose, exact on mixed DPI | one move after building (the window is still hidden then) |
| Arranging | a grid from the top left of the primary monitor | familiar | the desktop's icons sit at the top left |
| | columns from the right edge of the primary monitor, top to bottom (chosen) | stays clear of the icons, reads like a stack of notes beside the work | none found |
| Further ways in | the jump list, `hangar-note arrange` on the command line | reachable from outside | a rare tidying up is no start of work, and no caller (Hangar) needs it; the local channel's contract would grow. Left out |
| Where `seeThrough` is kept | `marks.json` beside the pins ([[0015-pin-today-templates]]) | no older build ever touches it | splits one window's look over two files; its entries would need their own clean up when a note goes |
| | `meta.json` beside `onTop` (chosen) | one entry per note for its window (place, size, open, on top, see-through), cleaned up with it | an older build that writes `meta.json` drops the field. That is accepted here, unlike for pins: it is one note's look, visible at once on that note and back with one click, while lost pins would silently reorder the whole list. No released build (0.1.0 to 0.3.0) rejects unknown fields in `meta.json` (`deny_unknown_fields` absent, checked 2026-11-29), so an older build never sets the file aside over it |

## Decision

### See-through when not in use
- **Setting:** `seeThrough` per note in `meta.json` (`NoteLook::see_through`), written only while on
  (`skip_serializing_if`), so the entries of all other notes stay byte for byte as they were. An
  entry without it reads as off. `OpenedNote` carries it to the sticky view as `seeThrough`.
- **Command:** `set_note_see_through(seeThrough)` (`commands.rs`), sticky notes only: the label must
  be a sticky label, the note is the window's own (`sticky_of`), as `set_note_on_top`. It changes
  only the meta entry and answers the stored value. Capability `note.json` gets
  `allow-set-note-see-through` and nothing else; no `core:window` permission was added.
- **Window:** every sticky window is built with `transparent(true)` (`windows.rs`, `build_sticky`).
  The view's root and body paint nothing (`:root[data-window="note"]` transparent in
  `styles.css`; before, `:root` painted `--bg`, which the browser harness showed through a faded
  note); the note paints its whole window in its color, so an opaque note looks as before.
- **When it fades (`src/stickyFade.ts`, `isFaded`):** the setting is on, the pointer is not over the
  note, its window is not the active one (`window` `focus`/`blur`, first `document.hasFocus()`)
  and its menu is closed. Then `.note.faded` sets `opacity: 0.6` (`FADED_OPACITY`, tested to stay
  at least 0.5): text and color stay readable and the note stays a normal window under the
  pointer, never click-through, so pointing at it brings it back.
- **Timing (`styles.css`):** fading waits 400 ms and takes 240 ms, so crossing the note's edge does
  not make it flicker; coming back takes 120 ms. With reduced motion there is no easing, the wait
  stays.
- **Menu:** "See-through when not in use" as a checkbox item right below "Keep on top"; both are
  independent, so a note can fade on the desktop without staying on top.

### Arranging and finding lost sticky notes
- **Pure logic (`crates/hangar-note-core/src/bounds.rs`):** monitors as `Screen` (work area in
  physical pixels plus scale factor), windows as `Note` (outer frame in physical pixels, size in
  logical pixels). A window's size never changes; only its place does.
  - `frame_visible`: the header strip (32 logical px high, 48 logical px of it, 16 px of height)
    lies on some monitor, each measured with that monitor's scale; a frame with a non-finite
    value is never visible (`f64::min` and `max` pass over NaN).
  - `rescue`: `None` for a visible window; else the primary monitor (else the first one), the size
    in its scale, the position as close to the old one as fits within a 16 logical px margin
    (`ARRANGE_MARGIN`); larger than the work area, its header goes to the top left margin.
  - `arrange`: columns from the right edge of the work area, each note right-aligned in its
    column, 12 logical px apart (`ARRANGE_GAP`), 16 from the edges. Once the columns reach the left
    edge, a new round starts at the right, one cascade step (32 logical px) further down and to the
    left, so every header stays reachable on a full screen; a note wider than the screen sits at
    the left margin.
  - `reading_order`: right edge descending, then top, then left; the window code sorts by it (and
    by label), so notes arranged once come back in the same order and arranging again moves
    nothing (tested).
- **Window code (`src-tauri/src/windows.rs`):** `screens` reads every monitor's `work_area` and
  `scale_factor`, `tidy_note` a window's `outer_position`, `outer_size` and `scale_factor`.
  `arrange_stickies` restores minimized sticky notes, lays all of them out on the primary monitor,
  moves each with `set_position(PhysicalPosition)` and brings them to the front
  (`show_and_focus`). `bring_back` moves a lost window with `rescue`. The moves come back as
  `WindowEvent::Moved`, and the existing `BoundsSaver` writes the places into `meta.json` 500 ms
  later, through the same read, modify, write under `.meta.json.lock` as a drag.
- **Automatically:** every sticky window, once built and still hidden, passes `bring_back`
  (restore at the start, a note put on the desktop, a new one), after the logical placement of
  [[0001-foundation]] that stays as it is. "Show all notes" in the tray brings lost ones back too
  before it raises them.
- **Ways in:** "Arrange sticky notes" in the tray menu after "Show all notes" (`tray.rs`, new field
  `arrange` of `TrayLabels`, `set_tray_labels` takes it like the others) and in the notes area's
  View menu after "Keep on top" (`arrange_stickies`, notes area only, `hub_only`; capability
  `hub.json` gets `allow-arrange-stickies`). No key combination, no jump list entry, no command
  line.

### Texts
`note.seeThrough` and `tray.arrange` in all twelve languages; two changelog entries for 0.4.0.

## Consequences
- Every sticky window is transparent from now on. A note without the setting paints its whole
  window, so it should look as before; checked in the browser harness, not in the app.
- **Release gate and fallback:** the hand check "a note without the setting looks exactly as
  before" passes before 0.4.0 ships. If it shows any difference on an opaque note (a border, a
  lost shadow or rounded corner, a flash when opening or resizing, a dark edge), the fallback is
  the third option above, limited to the notes that use the feature: `build_sticky` sets
  `transparent(note.see_through)`, and switching the setting on for an open, opaque window saves
  the note and builds its window again at the same place (switching it off needs no rebuild,
  since a transparent window paints an opaque note in full). Every other note is then untouched
  by transparency.
- An older build that changes a note's entry in `meta.json` drops `seeThrough` from it; the note is
  solid again until it is switched on anew.
- macOS needs Tauri's `macos-private-api` for transparent windows; without it a sticky note there
  stays solid. On Linux without a compositor a transparent window shows black where it is
  transparent, so a faded note would darken instead. Both platforms are planned, not shipped.
- With monitors of different scaling, Windows rescales a window that a move puts onto another
  monitor (`WM_DPICHANGED`); the arrangement computes each size in the target monitor's scale for
  that reason.
- Arranging raises every sticky note and gives the focus to the last one, as "Show all notes" does.
  A note that peeks ([[0017-quick-search-and-clipboard-note]]) is touched by that and stays.
- **`meta.json` that cannot be read (security review N1, found in this work, older than it):** a
  change used to write the entries in memory over a file whose read failed (rights, a disk error,
  a folder in its place), which could drop what another process wrote. Now `MetaStore::update`
  (and `rename`) fails with `MetaError::Io` and writes nothing, as `docfile.rs` does; memory keeps
  what was written last (test `a_file_that_cannot_be_read_fails_the_change_and_stays`). A missing
  file is still written from memory, an unreadable one still set aside first. The callers already
  handle the error: the `BoundsSaver` logs "window place not saved"; `set_note_on_top`,
  `set_note_see_through` and `set_note_color` answer the code (`denied`, `io`), and the menu item
  stays as it was; putting a note on the desktop fails with the notes area's error notice and is
  undone; closing a sticky note fails and its window stays; a restore brings the note back but
  answers the error, and its color may not follow a new ID; the start's cleanup of a vanished note
  ignores it as before.
- **Known risk (security review H1):** should the WebView2 renderer of a sticky note crash, its
  transparent window may stay as an invisible rectangle, above everything when "Keep on top" is
  on, that takes the clicks meant for the windows below it. Remedy: the tray's "Show all notes"
  or "Arrange sticky notes" brings the window back into view where it can be closed, or "Quit".
  > [!question] Unverified
  > What such a window shows after a renderer crash (nothing, or WebView2's error page or a
  > frozen last frame, which tao's transparent window would or would not draw) was not observed.
- Hand checks after building (no app was started in this work):
  - A note without the setting: looks exactly as before (color to the edges, rounded corners and
    shadow of Windows 11, no dark or white border, no flash when opening or resizing).
  - "See-through when not in use" on: with the pointer elsewhere and another program active the
    note fades after a moment and the window behind shows through; pointing at it, clicking it or
    Alt+Tab onto it brings it back at once; the menu open keeps it solid. A restart keeps the
    setting, and "Keep on top" together with it keeps the faded note above other windows.
  - "Arrange sticky notes" from the tray and from the View menu: all notes in columns at the right
    of the primary monitor, sizes unchanged, a minimized one restored; again: nothing moves; after
    a restart they stand where they were arranged.
  - Lost windows: put a note on a second monitor, quit, unplug it (or change the main monitor's
    resolution or scaling), start: the note is on the primary monitor. With the app running,
    unplug the monitor and choose "Show all notes" or "Arrange sticky notes".
  - Mixed DPI (100 % and 150 %): arranging onto the primary monitor from a note on the other one
    keeps its logical size and its column place.
  - Renderer crash (H1), only where it can be done without touching the owner's work, in an
    isolated debug start: end the `msedgewebview2.exe` renderer process of one sticky note (Task
    Manager, "Details", the renderer whose command line names the app's isolated data folder) and
    look whether an invisible rectangle stays and takes clicks; then "Show all notes" and "Quit".
  > [!question] Unverified
  > Not observed, as no app was started: that a transparent WebView2 window built by tao 0.37.3
  > (`DwmEnableBlurBehindWindow` with an empty region in `on_create`, wry's transparent default
  > background) draws an opaque note exactly as before and keeps the Windows 11 shadow; that
  > WebView2 delivers `mouseleave` to the page and `blur` to the window while the window is
  > inactive; and that a `set_position` onto a monitor of another scale ends at the given
  > position after Windows' `WM_DPICHANGED` resize.

## Evidence
- tao 0.37.3 `platform_impl/windows/window.rs`: `init` picks the monitor for a logical position by
  converting it with each monitor's own scale (`position_on_monitor`, closest to that monitor's
  origin), falls back to `CW_USEDEFAULT` when no monitor contains it, and `on_create` makes a
  transparent window with `DwmEnableBlurBehindWindow`; `set_outer_position` converts with the
  window's own scale. `window_state.rs`: the `TRANSPARENT` flag adds no window style.
- wry 0.57.4 `webview2/mod.rs`: a transparent webview gets the default background (0, 0, 0, 0)
  (`set_background_color`).
- tauri 2.12.7 `webview/webview_window.rs`: `WebviewWindowBuilder::transparent` sets both the
  window and the webview transparent.
- tauri-runtime-wry 2.12.5 `lib.rs`: `send_user_message` handles a message at once on the main
  thread and posts it otherwise, so the tray's handler can read window places synchronously.
- Microsoft Learn, `SetLayeredWindowAttributes` (found by search, 2026-11-29): `LWA_ALPHA` sets one
  opacity for the whole layered window; nothing found on how WebView2's content behaves in one.
- Browser harness: the check scene `see-through` of `tools/readme-shots`
  (`--scene see-through --out <dir under tests/.tmp>`) showed the faded note over text behind it,
  its own text legible, in both schemes; the scene `sticky` showed the opaque note unchanged.
- Code: `crates/hangar-note-core/src/bounds.rs`, `meta.rs`, `service.rs`;
  `src-tauri/src/windows.rs`, `commands.rs`, `tray.rs`, `build.rs`,
  `src-tauri/capabilities/note.json`, `hub.json`; `src/stickyFade.ts`, `src/NoteWindow.tsx`,
  `src/styles.css`, `src/appMenuItems.ts`, `src/useNotesArea.tsx`, `src/api.ts`,
  `src/appSettings.ts`; `src/securityConfig.test.ts`.
