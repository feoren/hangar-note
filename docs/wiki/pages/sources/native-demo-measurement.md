---
title: "Measurement: the native foundation's demo window"
type: source
tags: [performance, memory, win32, gdi, native]
sources: []
raw: raw/2026-11-28-native-demo-measurement.md
url:
retrieved: 2026-11-28
created: 2026-11-28
updated: 2026-11-28
---

# Measurement: the native foundation's demo window

Own measurement on Windows 11 Pro 10.0.26300, Rust 1.100.0, `windows` 0.62.2, release build of
`crates/hangar-note-win` at 091d04b, median of five runs at 96 DPI.

## Key points
- The demo window (`hangar-note-win --demo`) uses 10.6 MB working set, 2.1 MB private bytes and
  1.3 MB private working set.
- The first paint ends 37 ms after the process start (35 ms in an earlier run the same day).
- The release exe is 204,288 bytes.
- No RichEdit is loaded yet; the spike in [[native-ui-measurement]] measured a window with
  RichEdit at 15 MB working set and 2.5 MB private bytes.

## Significance for Hangar Note
The foundation stays within the budget of [[0007-native-windows-ui]]: the window base, DPI, GDI
drawing, theme and UI Automation fragments cost almost nothing beyond the bare process. The
figure to watch comes with M1, when RichEdit and the note logic join ([[native-parity]]).
