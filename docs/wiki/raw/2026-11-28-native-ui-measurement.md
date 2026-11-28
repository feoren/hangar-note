# Measurement: WebView2 app vs. a native sticky note spike (2026-11-28)

Own measurement. Machine: Windows 11 Pro 10.0.26300.10075, four monitors at 1920x1080 and 96 DPI,
Rust 1.100.0, crate `windows` 0.62.2. WebView2 runtime 158.0.4370.45.

## Baseline: Hangar Note 0.2.0 as installed (Tauri 2, WebView2)

Read only, on the running release with two visible windows (main window and one sticky note):
the process tree of `hangar-note.exe` walked through `Win32_Process.ParentProcessId`, working set
and private bytes per process from `Get-Process`.

| Process | Type | Working set MB | Private MB |
| --- | --- | --- | --- |
| hangar-note.exe | main | 29.4 | 7.2 |
| msedgewebview2.exe | browser | 111.7 | 32.5 |
| msedgewebview2.exe | renderer | 101.4 | 52.2 |
| msedgewebview2.exe | gpu-process | 66.9 | 97.8 |
| msedgewebview2.exe | utility | 39.4 | 10.9 |
| msedgewebview2.exe | utility | 21.9 | 7.5 |
| msedgewebview2.exe | crashpad-handler | 15.1 | 3.0 |
| **Sum** | | **386** | **211** |

Start time was not measured: a second start hands over to the running single instance.

## Spike: one sticky note per window, all windows in one process

A frameless window with its own header (title, drag, close) in the note color lemon
(`#fff7c2`, header `#fbec9a`), per-monitor DPI v2, a RichEdit control (`Msftedit.dll`,
`RICHEDIT50W`) with Markdown text (heading bold and larger through `CHARFORMAT2`, a checklist).
Header drawn with GDI, or with Direct2D for comparison. Optional spell checking
(`IMF_SPELLCHECKING`, `SES_USECTF | SES_CTFALLOWPROOFING`). Release build with `lto`,
`codegen-units=1`, `panic=abort`, `strip`; exe 183 808 bytes.

Method: one discarded warm-up run, then five runs per row, median. Times from the process creation
time (`GetProcessTimes`): `main` reached, first header paint done, message queue first idle after
all windows painted; externally the time until `MainWindowHandle` exists. Memory after 3 s idle.

| Variant | N | main ms | first paint ms | all idle ms | external window ms | WS MB | Private MB | Private WS MB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| gdi | 1 | 14.2 | 78.7 | 81.4 | 77.6 | 15.0 | 2.5 | 1.7 |
| gdi | 2 | 16.0 | 103.0 | 106.6 | 90.0 | 15.1 | 2.5 | 1.8 |
| gdi | 10 | 14.5 | 216.0 | 225.7 | 101.3 | 15.4 | 2.6 | 2.0 |
| gdi+spell | 1 | 13.8 | 94.8 | 97.4 | 94.5 | 16.1 | 2.5 | 1.8 |
| gdi+spell | 2 | 12.6 | 88.0 | 98.0 | 77.6 | 16.1 | 2.5 | 1.8 |
| gdi+spell | 10 | 13.7 | 239.6 | 252.0 | 87.2 | 16.5 | 2.8 | 2.1 |
| d2d | 1 | 13.2 | 281.4 | 292.0 | 71.5 | 48.2 | 54.6 | 12.3 |
| d2d | 2 | 14.9 | 303.2 | 308.9 | 77.4 | 48.4 | 55.6 | 12.5 |
| d2d | 10 | 14.1 | 436.5 | 460.9 | 83.2 | 49.1 | 58.6 | 13.0 |
| d2d+spell | 1 | 26.1 | 420.0 | 422.6 | 181.3 | 51.2 | 55.0 | 12.4 |
| d2d+spell | 2 | 14.6 | 302.2 | 323.9 | 79.1 | 49.5 | 56.2 | 12.6 |
| d2d+spell | 10 | 19.9 | 686.7 | 711.0 | 178.0 | 50.2 | 58.9 | 13.2 |

The first start after every rebuild took about 270 ms more until `main` (probably the virus
scanner checking the new binary; not verified).

## Function checks

- Umlauts: text set with `EM_REPLACESEL` and typed as `WM_CHAR` per UTF-16 unit
  ("äöü ÄÖÜ ß €") reads back unchanged through `WM_GETTEXT` and through UI Automation.
- Spell checking: `EM_GETLANGOPTIONS` returns `0x982` (`IMF_SPELLCHECKING` set),
  `EM_GETEDITSTYLE` returns `0x810000`; the Windows spell checker (`ISpellCheckerFactory`) supports
  de-DE and flags "Rechtschreibfeler". The red squiggle was not seen in a `PrintWindow` capture of
  a window that was never active; not verified.
- UI Automation: RichEdit appears as `ControlType.Document` with ValuePattern and TextPattern; its
  default name is "RichEdit Control". The self-drawn close button is not exposed.
- Not verified: IME input, 125 % and 150 % scaling, RichEdit rescaling on `WM_DPICHANGED`.
- WPF comparison not possible: only the .NET 10 runtime is installed, no SDK.
