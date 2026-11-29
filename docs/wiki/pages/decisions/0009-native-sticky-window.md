---
title: "ADR 0009: The native sticky note window and the app around it"
type: decision
status: accepted
superseded_by:
tags: [ui, native, win32, sticky-note, process-model, threading, dpi]
sources: ["[[native-sticky-measurement]]", "[[native-sticky-finish-measurement]]"]
created: 2026-11-28
updated: 2026-11-29
---

# ADR 0009: The native sticky note window and the app around it

> [!warning] Partly superseded
> The native window part is superseded on 2026-11-29 by [[0010-stay-on-tauri]]: the program
> `crates/hangar-note-win` is removed. The rules for writing `meta.json` and `settings.json` stay
> valid for the Tauri app: see the addendum "2026-11-29" at the end.

## Context
Milestone M1b of [[native-parity]] turns the editor of [[0008-native-editor-on-richedit]] into a
product window: a frameless sticky note per note on the desktop, saving, closing, places,
changes made outside, and the process that holds the windows until the tray of M2. The app is its
own program next to the Tauri app (addendum of [[0007-native-windows-ui]]) and shares only the
notes folder with its locks.

## Options

| Question | Options | Chosen |
| --- | --- | --- |
| Frame | system caption; `WS_POPUP` without sizing frame and own resizing; pop-up with sizing frame whose non-client area is taken away | the last: Windows keeps resizing, snapping and minimizing, DWM keeps shadow and corners |
| File work | on the UI thread; a thread per job; one worker thread | one worker: jobs stay in order (the last save before the close, the place before leaving the desktop) and the UI thread never waits for a scope lock |
| Read-only | write `meta.json` (places, desktop flags) as before; write nothing | write nothing |
| Checks | a test mode inside the normal start; isolated runs | isolated runs that refuse anything but a development root |

## Decision
- **Process.** `hangar-note-win` without a developer flag is the app. It opens every note
  `meta.json` keeps on the desktop and the notes named by `--sticky <scope>/<id>`, creates a new
  note in General for `--new` or when nothing else would open, and ends with its last sticky
  note (`launch::plan_start`, `plan_forward`, `should_quit`). A second start hands its arguments
  to the running instance (`win::instance`); one without a request brings every sticky note to
  the front. A debug build reads the development root of `HANGAR_NOTE_NOTES_ROOT` as the Tauri
  app does (`access.rs`).
- **Threads.** All windows run on one UI thread. Every notes service call (read, write, rename,
  place, close, trash, create, poll) is a `Job` for one worker thread, which answers with a
  `Done` and posts `WM_WORKER_DONE` to a message-only window of the app (`win::worker`,
  `win::app`). Outside changes are polled once a second through the core's `watch.rs`.
- **Frame.** `WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX`, no maximize box;
  `WM_NCCALCSIZE` makes the whole window client area, `WM_NCHITTEST` answers resize edges
  (6 px, corners 14 px), the head as `HTCAPTION` and its buttons as client
  (`sticky_view::hit_test`); the editor answers `HTTRANSPARENT` over the edges, so they resize
  over the text too. `DwmExtendFrameIntoClientArea` with one pixel keeps the shadow,
  `DWMWA_WINDOW_CORNER_PREFERENCE` asks for round corners. A double click on the head and
  `SC_MAXIMIZE` are ignored. The window is created hidden, shown cloaked (`DWMWA_CLOAK`), painted
  with its editor and uncloaked.
- **Head.** 36 px in the head tone; Hangar look: title (semibold 14 px), checklist progress
  (12 px mono), +, a kept slot for "…", close; Paper look: +, fill, kept slot, close. The icons are
  Add and ChromeClose of Segoe Fluent Icons (Segoe MDL2 Assets on Windows 10). The buttons have
  hover and press tones, a system tooltip (`win::tooltip`), keyboard focus with a ring after
  keyboard use (Tab walks editor, +, close; Enter and Space press; `shortcuts::head_key`) and UI
  Automation buttons with Invoke.
- **Saving and closing.** `ui::saver` on the window's timer, `ui::note_file` versions,
  `ui::leave_anyway`, `ui::titles`, `discard_on_close`, in the order of `src/NoteWindow.tsx`
  (`sticky_view::close_step`). A close waits for a running write. The title follows the first
  line on blur and on close. Until the message area of M1c a notice line under the editor shows
  one sentence (`sticky_view::NoticeState`).
- **Places.** Kept 500 ms after the last move in logical pixels: device pixels divided by the
  scale of the window's own monitor, the Tauri app's convention; a kept place goes back through
  the monitor that holds most of it (`sticky_view::to_logical`, `to_device`). `bounds::place`
  moves it onto a visible monitor; a note without a place opens in the middle of the primary work
  area, cascading.
- **Read-only.** While another writer holds the lock the app writes nothing, `meta.json`
  included: the other writer is most likely the Tauri app, which keeps the same `meta.json` in
  memory and would overwrite or lose changes. Its notes open read-only, + is disabled, closing
  only closes the window. The core enforces this, not only the window's discipline: the app opens
  its notes with `open_notes_with(.., WhileReadOnly::WriteNothing)`, so the `meta.json` store is
  opened with `MetaWrites::Refused` and answers every change (desktop flag, place, color, rename)
  with `MetaError::ReadOnly` (code `read-only`). An unreadable, newer or oversized `meta.json` is
  then left in place byte for byte, not set aside, and the defaults apply in memory. The Tauri app
  keeps writing its places while read only (`WhileReadOnly::KeepPlaces`, `MetaWrites::Deferred`):
  an unreadable file stays until its first change, which sets it aside before it writes. Only a
  writable start (`MetaWrites::Allowed`) sets it aside at once (`meta.rs`, `lib.rs`).
- **Two apps, one file (amended 2026-11-28).** Both apps keep `settings.json` and `meta.json` in
  memory, so writing that copy back would undo what the other app changed meanwhile (seen with
  `stickyLineNumbers`: every settings change of the Tauri app switched it back off). Every change
  of both stores therefore reads the file anew and applies only its own change to what is on disk
  (read, modify, write): `meta.json` per note entry, replacing only the fields the change sets
  (`MetaStore::update`, also `rename`), `settings.json` per field (`SettingsStore::set` takes
  only language, theme, new note color, color names and look; each own switch only its field).
  The copy in memory is then what was written. Only a file that cannot be used falls back to the
  rules before: a missing file or a failed read is written with the copy in memory, an unreadable
  `meta.json` is set aside first (`Allowed` and `Deferred`), `Refused` writes nothing, and an
  unreadable `settings.json` is written over with the copy in memory. Each sequence runs under the
  store's mutex and a short exclusive OS lock on `.settings.json.lock` or `.meta.json.lock` beside
  the file (`fsio::take_lock`, the loop of the scope lock, waiting at most 2 s): the data file
  cannot carry the lock itself, since each atomic write replaces it and an open handle on Windows
  would stop that rename. The OS releases the lock when a process ends, also by a crash. Tests:
  `each_change_keeps_what_the_other_app_wrote_meanwhile` (both stores),
  `a_deferred_store_with_a_stale_copy_keeps_a_newer_color`, `a_rename_carries_the_entry_the_file_holds`,
  `a_file_broken_meanwhile_is_set_aside_before_the_write`, `a_change_waits_for_the_lock_of_the_other_app`.
  The Tauri app up to and including 0.2.0 has neither the fresh read nor the lock: it still writes
  its copy from the start, `meta.json` while read only (`Deferred`) included.
- **Development root.** `HANGAR_NOTE_NOTES_ROOT` is ignored, as for Hangar's own notes folder,
  when it names Hangar Note's own data folder (`<local data>/com.feoren.hangar-note`) or a folder
  inside it, after resolving `.`, `..`, case on Windows and links: a development root keeps its
  `settings.json` and `meta.json` beside its notes and would otherwise read the person's real
  settings and write test notes among their data (`access::resolve_root`).
- **Settings of a development root.** A development root keeps `settings.json` beside its notes
  and `meta.json`, so a check never reads or changes the person's own settings.
- **Checks.** `--probe`, `--probe-read-only` and `--measure <n>` never take or reach the single
  instance and refuse to start without a development root. The `dev-root` cargo feature lets a
  release build honor `HANGAR_NOTE_NOTES_ROOT` for measurements and refuses Hangar's own folder
  altogether; no shipped build has it.
- **Shared title.** The window title "<title> · Hangar Note" moved into the core
  (`ui::titles::sticky_window_title`); the Tauri app calls it.

## Consequences
- Ten sticky notes cost about as much as one ([[native-sticky-measurement]]).
- The UI thread never blocks on a file; a save that waits for a scope lock delays only the
  following jobs.
- A read-only native app does not keep places or the desktop state of its notes; that is the
  writer's.
- M1c adds the menu, the formatting bar, the status line, the message area with its actions and
  the Drive sign into the slots kept for them.

## Evidence
- [[native-sticky-measurement]] (raw: `raw/2026-11-28-native-sticky-measurement.md`): memory,
  the probe, UI Automation, the read-only RichEdit finding.
- Code: `crates/hangar-note-win/src/launch.rs`, `sticky_view.rs`, `sticky_probe.rs`,
  `src/win/app.rs`, `sticky.rs`, `worker.rs`, `monitors.rs`, `tooltip.rs`.

> [!question] Unverified
> The DWM shadow and the round corners (the `PrintWindow` captures show neither, and the screen
> itself was not looked at), the frame on Windows 10, whether dragging the head to
> the top edge maximizes a window without a maximize box, moving a note between monitors of
> different scale, 125 % and 150 % scaling, Narrator and NVDA on the head buttons, and the
> session end path (`WM_QUERYENDSESSION`, `WM_ENDSESSION`) are not measured.

## Addendum 2026-11-28: the finished sticky note (M1c)
M1c fills the slots M1b kept: the menu, the formatting bar, the status line, the message area,
the Drive sign, and the runtime changes. Evidence: [[native-sticky-finish-measurement]].

| Question | Options | Chosen |
| --- | --- | --- |
| Menu and Paper bar over the editor | drawn in the sticky window; owned pop-up windows; child windows | child windows (`win::sticky_menu`, `win::sticky_bar`): the RichEdit has `WS_CLIPSIBLINGS`, so it never paints over them; a child keeps its sticky note active, so the menu takes the keyboard without a blur that would save and retitle; each has its own UI Automation root (Menu, ToolBar) |
| Messages | one notice at a time (M1b); the slots of `ui::notices`; a stack as `src/NoteWindow.tsx` shows them | a stack (`sticky_messages`): load failure, read only, save error, deleted outside, conflict, refused close, in that order with the same conditions; `ui::notices` is the notes area's toast slot with time-outs, a sticky note's messages last until resolved and can be true at once; save errors take their sentence from `ui::errors` (`save_error_text`) |
| "All notes" in the menu | disabled with a tooltip; left out | left out until the notes area of M3b, as the addendum of [[0007-native-windows-ui]] leaves the tray's "All notes" waiting; `MenuSetup::notes_area` brings it back, the layout and keys are tested with it |
| Color and "Keep on top" while read only | disabled; written; this window only | this window for this run, nothing written: the core refuses `meta.json` then (see Read-only above) and the window does not even send the job; a change of the note's file outside keeps them (`sticky_view::look_after_reload`), while a change of `settings.json` outside resets line numbers switched read only, as the file holds |
| Line numbers of sticky notes | the webview's storage (Tauri); `settings.json` | `stickyLineNumbers` in `settings.json` through the core (`SettingsStore::set_sticky_line_numbers`), off when missing or not a boolean; `SettingsStore::set` keeps it, so the Tauri app, which sends its settings without it, never changes it (test `sticky_line_numbers_are_off_by_default_and_survive_the_tauri_app`); both apps read the file anew before each write (see "Two apps, one file" above), so no other change of the Tauri app resets it either (test `each_change_keeps_what_the_other_app_wrote_meanwhile`). The Tauri app up to and including 0.2.0 does not know the field and drops it with every write of `settings.json`; until a Tauri version with the fresh read ships, the poll of the native app therefore switches the line numbers off again after any settings change of the Tauri app. The Tauri app keeps its own choice in its storage until M7. Read only, the switch holds for the run and writes nothing |
| Number format | `GetNumberFormatEx`; a table | a table of CLDR 48 (`ui::number_format`): Windows applies the person's regional overrides and its own locale data, which group four digits in Spanish, Italian and Polish where `Intl.NumberFormat` does not |
| The drag cursor | arrow; hand; move | `IDC_SIZEALL` over the drag area: Windows has no "grab" cursor; the hand means a link |
| The drag area's tooltip | none; relayed | relayed: the drag area answers `HTCAPTION`, so its mouse moves come as `WM_NCMOUSEMOVE`, which the tooltip's subclass does not see; the window hands them over (`Tooltips::relay`) |
| Becoming writable | restart; look again | look again every 5 s while read only and whenever a sticky note is activated (`App::check_access`, on the worker); once the lock is taken, `MetaStore::allow_writes` reads `meta.json` anew (the other writer changed it) and every window becomes writable in place: editor, +, bar, "Delete note", the read-only message goes; the same check puts the notes of the open windows back on the desktop where the other writer took them off (`Job::CheckAccess`), as a sticky note saves only while its note is there (`not-open`) |
| Following the settings | read once; watch the file | the poll of the worker compares the modification time and length of `settings.json` every second and reads it again on a change (`SettingsStore::reload`); language, look, scheme, color names and line numbers change in every window, which keeps its editor, caret and pending save |
| "Loading" | a message while the note is read; none | none: the window is created after its note was read and shown cloaked until painted, so a loading state is never seen; a note that cannot be read (not gone) opens a window that says so (`Done::OpenFailed`), and closing it takes the note off the desktop |
| Drive sign | live from Drive; static | static per state for now (`drive::sign`, `win::icons`): the logo drawn from the bundled SVG (`crates/hangar-note-win/assets/hangar-drive/`, MIT, NOTICE beside it) with the badge of synced, quiet or problem; the dots, the pop and the bubble come in M6. The app starts the Drive client only on Hangar's own folder, as the Tauri app does |

Further details:
- **Menu.** 232 px wide, 6 px from the right edge, 40 px (Paper 44 px) from the top, never wider
  than the window less 8 px at each side; the Tauri menu keeps its 232 px and runs out of a
  narrow window. Arrows, Home, End and the first letter walk the entries (`ui::menu`), Escape
  closes and gives the focus to "…", Tab closes and moves on, Down and Up on "…" open it at the
  first or last entry; a click outside, leaving the window and the menu's lost focus close it;
  a color and "Keep on top" leave it open. "Delete note" saves first and then puts the note in
  the trash.
- **Formatting bar.** Shown while the note has the focus or the pointer (a 100 ms look at the
  pointer while it shows); the buttons never take the focus and are no stop for Tab; Hangar: the
  fixed 36 px place with the save state, Paper: the round pill 35 px above the bottom, in the flow
  under the messages when there are some.
- **Status line.** The container rules apply to its content width (the window less 24 px): at most
  260 px a selection replaces line and column, at most 300 px the Drive words go, at most 170 px
  without a selection only the length stays (`sticky_bottom::footer_parts`).
- **Line numbers.** Drawn over RichEdit's margin after it paints, like the task boxes: the first
  visual line of each paragraph, at least two digits wide, the caret's line stronger while
  focused, a rule at 12 %; the text moves right by the column (`win::editor`).
- **Accessibility.** Messages are Text elements with their live setting (polite for status, assertive
  for alert) and raise `UiaRaiseNotificationEvent` when they appear; the line numbers switch is a
  Button with Toggle; the colors are RadioButton elements with SelectionItem, "Keep on top" a
  MenuItem with Toggle; the status line a Group named in full words.
- **Clipboard.** "Copy as Markdown" puts the text as `CF_UNICODETEXT` with CRLF line ends, at most
  1 MiB (`win::clipboard`).
- **Paper head.** 40 px as in the Tauri app (M1b had 36 px for both looks).
- **Saving at the end.** The drain that saves everything before the app or the session ends
  gives up once a round fails the same sticky notes as the round before (`launch::drain_stalled`,
  `drain_stalled` in the log), instead of sending a write that always fails until the 4 s are spent.

Known differences: GDI draws without anti-aliasing (the icons are the line icons of
`src/icons.tsx` drawn as GDI strokes); the Paper text has no 60 px of room at its end for the pill;
there is no motion (fade of the bar, menu growth, Drive animation), which is M6.

> [!question] Unverified
> Narrator and NVDA on the menu, the bar, the switch and the notification events; the menu, the bar
> and the message area seen on screen (the probe checks their state, a capture showed only the
> head and the status line); the Drive sign with Hangar Drive installed (a test folder never has
> Drive); whether the tooltip control picks the button's tool over the drag area's where both
> rectangles hold the pointer (the buttons' tools are added first); 125 % and 150 % scaling of
> the new parts.

## Addendum 2026-11-29: what stays after the native app
[[0010-stay-on-tauri]] removes the native program and with it everything on this page about its
windows, threads, frame, head, menu, formatting bar, status line, messages, line number drawing,
the drag area, the static Drive sign, the checks `--probe`, `--probe-read-only`, `--measure` and
the `dev-root` cargo feature. The code references to `crates/hangar-note-win` above no longer
exist.

Still valid, and in force for the Tauri app:
- **Read-only** for `meta.json`: `MetaWrites` in `crates/hangar-note-core/src/meta.rs`, now
  `Allowed` and `Deferred` only. `open_notes` opens a read-only start with `Deferred`: places and
  desktop flags keep being written, an unreadable file is set aside only on the first real write.
  The native app's way of writing nothing (`Refused`, `WhileReadOnly::WriteNothing`,
  `MetaError::ReadOnly`) and of becoming writable at runtime (`MetaStore::allow_writes`) are
  removed, as is the following of `settings.json` (`SettingsStore::reload`).
- **Two apps, one file**: every change of `settings.json` and `meta.json` reads the file anew and
  applies only its own fields under `.settings.json.lock` or `.meta.json.lock`
  (`fsio::take_lock`). It now guards any two processes on the same data folder, such as a
  read-only start beside the writer or a build of another version.
- **Line numbers**: `stickyLineNumbers` is no longer a field of `settings.json`; only the native
  app wrote it. The Tauri app keeps its own choice in the webview's storage
  (`src/stickyLineNumbers.ts`); a file that still carries the field reads as before and drops it on
  the next write.
- **Development root**: the refusal of a root inside Hangar Note's own data folder
  (`access::resolve_root`).
- **Shared title**: `ui::titles::sticky_window_title`, which the Tauri app calls.
