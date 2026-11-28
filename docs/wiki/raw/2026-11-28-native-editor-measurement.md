# Measurement: the native note editor on RichEdit (2026-11-28)

Own measurement. Machine: Windows 11 Pro 10.0.26300, four monitors at 1920x1080 and 96 DPI, dark
app scheme, display language German. Rust 1.100.0 (0ef1bc386 2026-11-09), crate `windows` 0.62.2,
`pulldown-cmark` 0.13.6, `Msftedit.dll` 10.0.26100.9949. Build: the working tree of milestone M1a
on top of commit a9a0c0e, `cargo build --release --manifest-path crates/hangar-note-win/Cargo.toml`.

## What runs
`hangar-note-win.exe --editor-demo [file] --background --log <file> --exit-after <ms>`: one
window with the note editor (`crates/hangar-note-win/src/win/editor.rs`) on a lemon note, a
built-in sample of 317 UTF-16 units (headings, bold, italic, strike, code, two tasks, lists, links,
a quote, a code block, a rule, three scripts). Shown without activation. `t_first_paint_ms` is
written once the window and the editor have painted, counted from the process start.

`--probe` runs a self-check first, through the editor's own API and `SendMessageW` to the RichEdit
control (`WM_CHAR`, `WM_KEYDOWN`), and logs each result. `--read-only` opens the note read-only and
tries to tick its first task.

## Memory and first paint
The script of [[native-demo-measurement]] with `--editor-demo` in place of `--demo`: six runs, the
first dropped, memory read after 3000 ms of rest, median of five.

```
run ws_mb private_mb private_ws_mb first_paint_ms
--- ----- ---------- ------------- --------------
  1 17,70       2,90          2,10          53,57
  2 17,70       3,00          2,10          63,99
  3 17,70       2,90          2,10          61,91
  4 17,70       2,90          2,10          61,73
  5 17,70       2,90          2,10          52,50

median_ws_mb=17.7
median_private_mb=2.9
median_private_ws_mb=2.1
median_first_paint_ms=61.73
exe_bytes=880128
```

A run of the same script an hour earlier, on the code before the last review fixes, gave a median
first paint of 54.3 ms and 51.1 ms with the same memory figures.

## Probe

```
dpi=96 scheme=Dark language=de
probe undo_after_load_and_styling can_undo=false
probe typing_then_one_undo typed="**bold** textx" after_undo="**bold** text" can_undo=false
probe bold_toggle_one_undo bold="one **word** here" after_undo="one word here"
probe task_toggle_one_undo tasks=2 ticked="- [x] Milk\n- [x] Bread" after_undo="- [ ] Milk\n- [x] Bread"
probe enter_and_backspace continued="- Milk\n- " backspaced="- Milk\n  " after_undo="- Milk\n- "
probe line_pitch_px=21 first_y=8 second_y=29
probe crlf_in_lf_out text="line\ntwo\nthree"
probe load_1mib units=963363 load_ms=711.6 style_ms=33.7 first_pass_apply_ms=13.7 first_pass_runs=3204 waiting_runs=121395 rest_ms=3226.1
probe keystroke_1mib_end keystroke_ms=290.9 restyle_after_pause_ms=31.6 style_ms=28.6 apply_ms=0.2 runs=1
probe keystroke_1mib_end_again keystroke_ms=8.6 restyle_after_pause_ms=32.1 style_ms=29.0 apply_ms=0.0 runs=1
probe keystroke_1mib_start keystroke_ms=6.1 restyle_after_pause_ms=31.9 style_ms=28.7 apply_ms=0.4 runs=1
load_ms=26.75 units=317 runs=41 style_ms=0.08 apply_ms=0.31
```

What each line checks:
- `undo_after_load_and_styling`: after loading and styling a text (fonts set through
  `ITextRange::SetFont` between `ITextDocument::Undo(tomSuspend)` and `Undo(tomResume)`),
  `EM_CANUNDO` is false: the styling left nothing in the undo history.
- `typing_then_one_undo`: one typed character, restyled, then one `EM_UNDO`: the text is back and
  nothing else can be undone.
- `bold_toggle_one_undo`, `task_toggle_one_undo`, `enter_and_backspace`: the formatting toggle,
  the click on a box and the list keys each change the text as one undo step
  (`ITextRange::SetText`, framed by `EM_STOPGROUPTYPING`).
- `line_pitch_px`: the distance of two lines (`EM_POSFROMCHAR`) with the multiple line spacing
  the editor computes from the face's natural line height: 21 px, CSS's `14px * 1.5`.
- `crlf_in_lf_out`: CRLF and CR in, LF out.
- `load_1mib`: the sample repeated to 963,363 units, 124,599 styled runs. The text and its first
  screen are styled after 712 ms (parsing 34 ms, the runs on screen and 14 ms of others); the
  remaining 121,395 runs follow in idle time, 3.2 s in total when applied in one go.
- `keystroke_1mib_*`: one typed character in that text. The first one at the end costs 291 ms, the
  second one 8.6 ms: RichEdit lays out the whole text once when the caret first goes to its end.
  Above 200,000 units the editor styles anew only after a pause of 150 ms; that pass took 32 ms.
- `load_ms` (last line): the sample note, 41 runs, styled in 0.31 ms.

The same probe in the debug build applied all 175,230 runs of a 1 MiB text in one pass, before
runs were applied by budget: 5.9 s to apply, 485 ms to parse.

## UI Automation and read-only
`uia-editor.ps1` (Windows PowerShell 5.1, `UIAutomationClient`) on the RichEdit window:

```
name='Notiztext' type=ControlType.Document framework=Win32 class=RICHEDIT50W focusable=True
patterns=ValuePatternIdentifiers.Pattern, TextPatternIdentifiers.Pattern
value.isReadOnly=False
text.start=# Shopping for Saturday\r\rGrüße, Jörg! This is **bold**, *italic*, ~~struck~~ and `code` 🍎.\r\r- [ ] Milk\r- [x] Bread and butter\r- Apples\r  - green ones\r1. one\r2. two\r\r## Links\rSee [the page](https://ex
parent='Hangar Note editor demo' ControlType.Window
```

The name is `note.editorLabel` in German, set through `IAccPropServices::SetHwndPropStr` with
`Name_Property_GUID` and `PROPID_ACC_NAME`. With `--read-only`:

```
read_only tick_ignored=true
value.isReadOnly=True
```

## Looked at
Two captures of the window, deleted after viewing. `PrintWindow` with `PW_RENDERFULLCONTENT`
showed the styled text but no task boxes: it renders the controls again through `WM_PRINT`, which
does not run the editor's drawing after `WM_PAINT`. A copy of the editor window's own surface
(`GetDC` and `BitBlt` of that window only) showed the boxes: an empty one with a 1 px frame in the
text color, a ticked one filled with the accent and a check mark (U+E73E of Segoe Fluent Icons),
both centred on their lines; the text after a ticked box struck through and muted; headings large
and bold with muted `#`; links in the accent and underlined; code in Cascadia Mono; the empty note
showing the placeholder "Notiz schreiben …" in the muted tone.
