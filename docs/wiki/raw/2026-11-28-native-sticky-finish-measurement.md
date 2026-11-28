# Measurement: the finished native sticky note, milestone M1c (2026-11-28)

Own measurement. Machine: Windows 11 Pro 10.0.26300, four monitors at 1920x1080 and 96 DPI, dark
app scheme, display language German. Rust toolchain of the repository, crate `windows` 0.62.2,
Node 26.13.1 with ICU 78.3 and CLDR 48. Build: the working tree of milestone M1c on top of commit
e634fd7. The Tauri app of the owner ran at the same time on Hangar's own folder; nothing of it was
touched, and no `hangar-note-win` of the owner was running.

## Number format of the status line
`node -e` with `new Intl.NumberFormat(language).format(value)` for the twelve UI languages and the
values 0, 7, 999, 1234, 12345, 123456, 1234567, 4294967295 (characters above U+007F written as
`U+xxxx`):

```
de ["0","7","999","1.234","12.345","123.456","1.234.567","4.294.967.295"]
en ["0","7","999","1,234","12,345","123,456","1,234,567","4,294,967,295"]
el ["0","7","999","1.234","12.345","123.456","1.234.567","4.294.967.295"]
es ["0","7","999","1234","12.345","123.456","1.234.567","4.294.967.295"]
fr ["0","7","999","1U+202f234","12U+202f345","123U+202f456","1U+202f234U+202f567","4U+202f294U+202f967U+202f295"]
it ["0","7","999","1234","12.345","123.456","1.234.567","4.294.967.295"]
ja ["0","7","999","1,234","12,345","123,456","1,234,567","4,294,967,295"]
pl ["0","7","999","1234","12U+00a0345","123U+00a0456","1U+00a0234U+00a0567","4U+00a0294U+00a0967U+00a0295"]
pt ["0","7","999","1.234","12.345","123.456","1.234.567","4.294.967.295"]
ru ["0","7","999","1U+00a0234","12U+00a0345","123U+00a0456","1U+00a0234U+00a0567","4U+00a0294U+00a0967U+00a0295"]
tr ["0","7","999","1.234","12.345","123.456","1.234.567","4.294.967.295"]
zh ["0","7","999","1,234","12,345","123,456","1,234,567","4,294,967,295"]
node v26.13.1 icu 78.3 cldr 48.0
```

Spanish, Italian and Polish leave four digits ungrouped (CLDR `minimumGroupingDigits` 2); French
groups with U+202F, Polish and Russian with U+00A0.

## Memory with 1 and 10 sticky notes
Release build into its own target folder, deleted afterwards:
`CARGO_TARGET_DIR=tests/.tmp/target-m1c cargo build --release --features dev-root --manifest-path crates/hangar-note-win/Cargo.toml`.
Method as in `raw/2026-11-28-native-sticky-measurement.md`: `--measure <n> --log <file>
--exit-after 6000` on a fresh test folder per count, six runs, the first dropped, memory 3000 ms
after the start (`WorkingSet64`, `PrivateMemorySize64`, `WorkingSetPrivate`), median of five; a
small PowerShell script under `tests/.tmp/` (not tracked).

```
count=1

run stickies ws_mb private_mb private_ws_mb all_shown_ms exit
--- -------- ----- ---------- ------------- ------------ ----
  1        1 20,20       3,40          2,50           62    0
  2        1 20,20       3,40          2,50           50    0
  3        1 20,20       3,40          2,60           63    0
  4        1 20,20       3,40          2,50           60    0
  5        1 20,20       3,40          2,50           56    0

median_ws_mb=20.2 median_private_mb=3.4 median_private_ws_mb=2.5 median_all_shown_ms=60
count=10

run stickies ws_mb private_mb private_ws_mb all_shown_ms exit
--- -------- ----- ---------- ------------- ------------ ----
  1       10 20,80       3,60          2,80          524    0
  2       10 20,70       3,60          2,80          458    0
  3       10 20,80       3,60          2,80          248    0
  4       10 20,80       3,70          2,90          237    0
  5       10 20,80       3,70          2,90          233    0

median_ws_mb=20.8 median_private_mb=3.6 median_private_ws_mb=2.8 median_all_shown_ms=248
exe_bytes=2052608
```

## Probe
Debug build, `hangar-note-win.exe --probe --log <file>` on a fresh folder under `tests/.tmp/`
(`HANGAR_NOTE_NOTES_ROOT`). First run:

```
start root=Development access=Writable language=de scheme=Dark look=Hangar line_numbers=false
probe open_new ok=true editor_focused=true title="Notiz 1 · Hangar Note" tooltips=7 access=Writable
probe new_beside ok=true offset=Some((32.0, 32.0)) same_scope=true
probe not_saved_before_500ms ok=true after_ms=251 on_disk=Some("")
probe saved_after_500ms ok=true found_after_ms<=556
probe close_with_title ok=true title=Some("Groceries for Monday") on_desktop=false
probe empty_to_trash ok=true in_trash=true still_listed=false
probe keep_place ok=true dpi=96 kept=Some(Bounds { x: 872.0, y: 299.0, width: 360.0, height: 300.0 }) after_ms<=612
probe save_kept ok=true
child start root=Development access=ReadOnly(OtherWriter) language=de scheme=Dark look=Hangar line_numbers=false
child probe open_read_only ok=true access=ReadOnly(OtherWriter) editor_read_only=true new_enabled=false messages=[ReadOnly]
child probe read_only_no_bar_no_delete ok=true bar=false entries=9
child probe read_only_open_writes_nothing ok=false files=6 meta_seen=true folder_index_seen=true changed=["removed:general\\Notiz 2.md", "changed:general\\folder.json", "added:general\\Kept for the read-only check.md"]
child probe read_only_writes_nothing ok=true unchanged=true ...
child probe read_only_files_unchanged ok=true files=6 meta_seen=true folder_index_seen=true changed=[]
child probe read_only_sends_no_write ok=true attempts=[]
probe read_only ok=false child_exit=Some(1)
probe outside_change ok=true after_ms<=794
probe menu_keys ok=true first=Some(Swatch(Lemon)) after_down=Some(Swatch(Peach)) entries=10 closed=true focus_on_window=true
probe menu_color ok=true meta=Sky window=Sky menu_open=true
line_numbers saved=true
probe line_numbers ok=true settings_on=true all_windows=true editor=true
line_numbers saved=false
probe line_numbers_off ok=true
save_failed code=changed
probe conflict ok=true messages=[Conflict] on_disk=Some("Changed outside\nagain")
probe conflict_reload_asks ok=true reload=true confirm=true
probe conflict_reloaded ok=true after_ms<=52
probe format_bar ok=true bar_shown=true text="**Delete me**"
probe delete_note ok=true in_trash=true still_listed=false
close_unsaved
probe alt_f4 ok=false timeout
probe result passed=18 failed=3
```

Two causes, both fixed before the second run:
- `read_only_open_writes_nothing`: the read-only half opened its menu before it compared the
  folder. Opening the menu sets the focus into the menu window, `SetFocus` activates its sticky
  note, the writing process's note lost the focus and did what it does on a blur: it saved and its
  title followed its first line (the renamed file). The read-only process wrote nothing; the menu
  check now runs after the file checks.
- `alt_f4`: after "Discard and reload" the saver still reported its failed save, so the close
  found the note unsaved. `Saver::reloaded` now sets it back to saved, as the Tauri window sets its
  own state after `reloadChanged`.

Second run: every line `ok=true`, ending `probe alt_f4 ok=true after=Some(("Changed outside",
false))` and `probe result passed=20 failed=0`, exit code 0.

## UI Automation and the window
`UIAutomationClient` (Windows PowerShell 5.1) on the sticky window of a `--measure 1` run of the
release build, children of the window (the formatting bar is a hidden child window then: no hover,
no focus):

```
window name='Notiz 1 · Hangar Note'
child name='Notiztext' type=ControlType.Document id=100 enabled=True focusable=True patterns=ValuePattern,TextPattern
child name='Neue Notiz' type=ControlType.Button id=sticky.new enabled=True focusable=True patterns=InvokePattern
child name='Menü' type=ControlType.Button id=sticky.menu enabled=True focusable=True patterns=InvokePattern
child name='Notiz schließen' type=ControlType.Button id=sticky.close enabled=True focusable=True patterns=InvokePattern
child name='Zeilennummern' type=ControlType.Button id=sticky.lineNumbers enabled=True focusable=True patterns=TogglePattern
child name='Zeile 2, Spalte 10, 28 Zeichen' type=ControlType.Group id=sticky.status enabled=True focusable=False patterns=
```

A `PrintWindow` capture of the same window (deleted after viewing) showed the head with title,
progress `0/1`, +, "…" and close, the task box, and the status line with the switch on the left and
"Ze 2, Sp 10 | 28 Zeichen" on the right.

Not measured: the menu, the bar and the message area on screen (only through the probe's state),
Narrator or NVDA, the notification events, the Drive sign (Drive is absent on a test folder), 125
and 150 % scaling.
