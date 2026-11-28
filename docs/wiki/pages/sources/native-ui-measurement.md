---
title: "Measurement: WebView2 app vs. native sticky note spike"
type: source
tags: [performance, memory, win32, richedit, webview2, direct2d]
sources: []
raw: raw/2026-11-28-native-ui-measurement.md
url:
retrieved: 2026-11-28
created: 2026-11-28
updated: 2026-11-28
---

# Measurement: WebView2 app vs. native sticky note spike

Own measurement on Windows 11 Pro 10.0.26300, Rust 1.100.0, `windows` 0.62.2, WebView2 runtime
158.0.4370.45.

## Key points
- Hangar Note 0.2.0 with two windows uses 386 MB working set and 211 MB private bytes; the Rust
  process is 29 MB and 7 MB of it, the six WebView2 processes the rest.
- A native sticky note (Win32 window, RichEdit, GDI header, all windows in one process) uses
  15.0 MB working set and 2.5 MB private bytes for one window and 15.4 MB and 2.6 MB for ten; the
  first window is painted 79 ms after the process starts; the exe is 180 KB.
- A Direct2D header adds about 33 MB working set, 52 MB private bytes (mostly the GPU driver's
  commit) and about 200 ms start, because the D3D device is created on the first paint.
- RichEdit brings umlauts, undo, clipboard, spell checking (flags and API verified) and UI
  Automation text access; self-drawn controls are invisible to UI Automation until they get a
  provider.
- Not verified: the spell checking squiggle on screen, IME, 125 and 150 % scaling.

## Significance for Hangar Note
The memory of today's app is almost all WebView2. The basis of [[0007-native-windows-ui]].
