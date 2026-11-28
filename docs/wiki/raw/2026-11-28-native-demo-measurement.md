# Measurement: the native foundation's demo window (2026-11-28)

Own measurement. Machine: Windows 11 Pro 10.0.26300, four monitors at 1920x1080 and 96 DPI,
Rust 1.100.0 (0ef1bc386 2026-11-09), crate `windows` 0.62.2. Build: commit 091d04b,
`cargo build --release --manifest-path crates/hangar-note-win/Cargo.toml`.

## What runs
`hangar-note-win.exe --demo --background --log <file> --exit-after 5000`: one window of the
foundation (window base, Per-Monitor DPI v2 from the manifest, double-buffered GDI, text in
Segoe UI Variable, dark scheme with dark title bar, UI Automation fragments), shown without
activation, closing itself after 5 s. No RichEdit yet. The program writes
`t_first_paint_ms=<ms>` to the log at the end of its first `WM_PAINT`, counted from the process
start.

## Method
A PowerShell script, run six times in a row; the first run warms the file cache and is dropped.
Per run: start the process, wait 3000 ms, read `WorkingSet64` and `PrivateMemorySize64` from
`Get-Process`, the private working set from `Win32_PerfFormattedData_PerfProc_Process`
(`WorkingSetPrivate`), and the first paint from the log. The median is the middle value of the
five sorted runs.

```powershell
$p = Start-Process -FilePath $Exe -ArgumentList @('--demo','--background','--log',$log,'--exit-after','5000') -PassThru
Start-Sleep -Milliseconds 3000
$p.Refresh()
[math]::Round($p.WorkingSet64 / 1MB, 1)          # ws_mb
[math]::Round($p.PrivateMemorySize64 / 1MB, 1)   # private_mb
(Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$($p.Id)").WorkingSetPrivate / 1MB
```

## Output

```
run ws_mb private_mb private_ws_mb first_paint_ms
--- ----- ---------- ------------- --------------
  1 10,60       2,10          1,30          47,13
  2 10,60       2,00          1,30          36,34
  3 10,60       2,10          1,30          37,10
  4 10,60       2,10          1,30          33,62
  5 10,60       2,00          1,30          37,43

median_ws_mb=10.6
median_private_mb=2.1
median_private_ws_mb=1.3
median_first_paint_ms=37.1
exe_bytes=204288
```

An earlier run of the same script on the same day, before the commit, gave a median first paint
of 35 ms with the same memory figures.
