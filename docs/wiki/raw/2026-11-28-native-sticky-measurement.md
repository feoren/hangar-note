# Measurement: the native sticky note window (2026-11-28)

Own measurement. Machine: Windows 11 Pro 10.0.26300, four monitors at 1920x1080 and 96 DPI, dark
app scheme, display language German. Rust 1.100.0 (0ef1bc386 2026-11-09), crate `windows` 0.62.2.
Build: the working tree of milestone M1b on top of commit c36198c.

## What runs
`hangar-note-win.exe` is the app: it opens every note that `meta.json` keeps on the desktop as a
sticky note, creates a new one when nothing else would open, and ends with its last sticky note.
All windows live on one UI thread; every notes service call runs on one worker thread whose
answers come back as a posted message.

The checks run isolated: `--probe`, `--probe-read-only` and `--measure <n>` take no single
instance, never forward to a running one, and refuse to start unless the notes root is a
development root (`HANGAR_NOTE_NOTES_ROOT`). Every run below used a fresh folder under
`tests/.tmp/`, deleted afterwards. The Tauri app of the owner was running at the same time on
Hangar's own folder; nothing of it was touched.

## Memory with 1 and 10 sticky notes
Release build into its own target folder, deleted afterwards:
`CARGO_TARGET_DIR=tests/.tmp/target-m1b cargo build --release --features dev-root --manifest-path crates/hangar-note-win/Cargo.toml`.
The `dev-root` feature makes a release build honor `HANGAR_NOTE_NOTES_ROOT` and refuse every
other root.

`hangar-note-win.exe --measure <n> --log <file> --exit-after 6000` opens `n` sticky notes on a
test folder (creating the missing ones and typing "Measurement note k" and one task into each),
shown without activation. Per count six runs on the same folder, the first dropped (it creates
the notes); memory read 3000 ms after the start with the method of
`raw/2026-11-28-native-demo-measurement.md` (`WorkingSet64`, `PrivateMemorySize64`,
`Win32_PerfFormattedData_PerfProc_Process.WorkingSetPrivate`); median of five. `all_shown_ms` is
the app's own clock (from `App::run`, not from the process start) when the probe ticker, which
looks every 50 ms, first saw every window shown.

```
count=1

run stickies ws_mb private_mb private_ws_mb all_shown_ms exit
--- -------- ----- ---------- ------------- ------------ ----
  1 1        19,90       3,30          2,50 88              0
  2 1        19,90       3,30          2,50 71              0
  3 1        19,90       3,30          2,50 87              0
  4 1        19,90       3,30          2,50 86              0
  5 1        19,90       3,30          2,50 56              0
median_ws_mb=19.9 median_private_mb=3.3 median_private_ws_mb=2.5 median_all_shown_ms=86

count=10

run stickies ws_mb private_mb private_ws_mb all_shown_ms exit
--- -------- ----- ---------- ------------- ------------ ----
  1 10       20,50       3,70          2,90 221             0
  2 10       20,30       3,50          2,70 264             0
  3 10       20,60       3,70          2,90 188             0
  4 10       20,50       3,70          2,80 212             0
  5 10       20,40       3,60          2,80 183             0
median_ws_mb=20.5 median_private_mb=3.7 median_private_ws_mb=2.8 median_all_shown_ms=212

exe_bytes=1647104
```

## Probe
Debug build, `hangar-note-win.exe --probe --log <file>` on a fresh folder. The probe drives the
real app through its windows: characters and Enter go to the RichEdit control as `WM_CHAR` and
`WM_KEYDOWN`, buttons are pressed through the window's own invoke path (the one UI Automation
uses), the read-only half runs as a second process (`--probe-read-only`) while the first one
holds the writer lock, and the last window is closed with `WM_CLOSE` (Alt+F4's message).

```
start root=Development access=Writable language=de scheme=Dark look=Hangar
opened stickies=1 t_ms=66
probe open_new ok=true editor_focused=true title="Notiz 1 · Hangar Note" tooltips=2 access=Writable
opened stickies=2 t_ms=119
probe new_beside ok=true offset=Some((32.0, 32.0)) same_scope=true
probe not_saved_before_500ms ok=true after_ms=300 on_disk=Some("")
probe saved_after_500ms ok=true found_after_ms<=546
probe close_with_title ok=true title=Some("Groceries for Monday") on_desktop=false
opened stickies=2 t_ms=787
probe empty_to_trash ok=true in_trash=true still_listed=false
probe keep_place ok=true dpi=96 kept=Some(Bounds { x: 872.0, y: 299.0, width: 360.0, height: 300.0 }) after_ms<=590
probe save_kept ok=true 
child start root=Development access=ReadOnly(OtherWriter) language=de scheme=Dark look=Hangar
child opened stickies=1 t_ms=35
child probe open_read_only ok=true access=ReadOnly(OtherWriter) editor_read_only=true new_enabled=false notice=Some(ReadOnly)
child probe read_only_writes_nothing ok=true unchanged=true before=Some("Kept for the read-only check") on_disk=Some("Kept for the read-only check") shown="Kept for the read-only check" stickies=1
child probe_ro result failed=0
probe read_only ok=true child_exit=Some(0)
probe outside_change ok=true after_ms<=564
probe alt_f4 ok=true after=Some(("Changed outside", false))
probe result passed=11 failed=0
```

What each line checks:
- `open_new`: a start with `--new` on an empty folder opens one empty note, its editor has the
  focus, the window title is "<title> · Hangar Note", the window has two tooltips (+ and close).
- `new_beside`: the + button opens a new note in the same scope, 32 px to the right and down.
- `not_saved_before_500ms`, `saved_after_500ms`: the typed text is not on disk 300 ms after the
  last key and is there by 546 ms.
- `close_with_title`: the close button gives the note the title of its first line and takes it
  off the desktop.
- `empty_to_trash`: a new note closed empty is in the trash and no longer listed.
- `keep_place`: a window moved and sized to 360 x 300 px at 96 DPI is kept as those logical
  pixels in `meta.json` about 500 ms later.
- `read_only`: the second process sees `ReadOnly(OtherWriter)`, its editor has `ES_READONLY`, +
  is disabled, the read-only notice shows, the note shows its text, and typing and + change
  nothing on disk.
- `outside_change`: the note's file, rewritten outside the store, shows in the open window within
  about one poll interval, without a click.
- `alt_f4`: `WM_CLOSE` took the same path: titled after its new first line, off the desktop.

A first run of the probe failed `read_only` with `shown=""`: a RichEdit control set read-only
before its text is put in refuses `ITextRange::SetText`, so the read-only note opened empty. The
editor now lifts the read-only flag around its own changes (`Editor::as_program`).

## UI Automation
`UIAutomationClient` (Windows PowerShell 5.1) on the sticky window of a `--measure 1` run:

```
window name='Measurement note 1 · Hangar Note' class=com.feoren.hangar-note.win.sticky
child name='Notiztext' type=ControlType.Document id=100 enabled=True focusable=True patterns=ValuePatternIdentifiers.Pattern,TextPatternIdentifiers.Pattern rect=800,273,320,284
child name='Neue Notiz' type=ControlType.Button id=sticky.new enabled=True focusable=True patterns=InvokePatternIdentifiers.Pattern rect=1018,239,32,32
child name='Notiz schließen' type=ControlType.Button id=sticky.close enabled=True focusable=True patterns=InvokePatternIdentifiers.Pattern rect=1086,239,32,32
```

## Looked at
Two `PrintWindow` captures (`PW_RENDERFULLCONTENT`) of the sticky window only, deleted after
viewing. A writable note: the head in the lemon head tone of the dark scheme with the title
"Notiz 1" in semibold, the progress "0/2" in the mono face, + and the close cross in the muted
tone, a free slot before the cross (kept for the menu), the editor below with a task box; a
1 px frame around the window. A read-only note (a second process on the same folder): + dimmed,
the notice "Nur lesbar: Die Notizen lassen sich gerade nicht schreiben." in a band of the head
tone under the editor. Unlike the M1a captures, these showed the drawn task box.
