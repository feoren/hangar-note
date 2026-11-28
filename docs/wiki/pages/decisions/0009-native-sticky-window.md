---
title: "ADR 0009: The native sticky note window and the app around it"
type: decision
status: accepted
superseded_by:
tags: [ui, native, win32, sticky-note, process-model, threading, dpi]
sources: ["[[native-sticky-measurement]]"]
created: 2026-11-28
updated: 2026-11-28
---

# ADR 0009: The native sticky note window and the app around it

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
