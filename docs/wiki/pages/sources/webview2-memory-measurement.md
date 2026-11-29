---
title: "Measurement: WebView2 memory before and after the levers inside Tauri"
type: source
tags: [performance, memory, webview2, tauri, windows]
sources: ["[[webview2-memory-code-reading]]", "[[native-ui-measurement]]"]
raw: raw/2026-11-29-webview2-memory-measurement.md
url:
retrieved: 2026-11-29
created: 2026-11-29
updated: 2026-11-29
---

# Measurement: WebView2 memory before and after the levers inside Tauri

Own measurement with `tools/memory_probe.py` on Windows 11 Pro 10.0.26300, WebView2 runtime
158.0.4370.x, one run per scenario. Both builds are debug builds: `before` is commit 2056498 with
only the isolation for checks, `after` is f30d4ed with the levers of the addendum of
[[0010-stay-on-tauri]]. The Rust process of a debug build is larger than in a release build.

## Summary
Totals in MB (2^20 bytes), working set / private bytes / private working set:

| Scenario | before | after |
| --- | --- | --- |
| S2 notes area + 1 sticky note | 453.7 / 238.5 / 116.4 | 453.6 / 231.2 / 114.9 |
| S3 1 sticky note, notes area hidden | 477.9 / 239.3 / 122.8 | 405.8 / 226.7 / 101.0 |
| S7 tray only, wait run out | 404.3 / 213.9 / 105.3 (7 processes) | 37.4 / 6.8 / 4.8 (1 process) |
| S5 5 sticky notes | 682.0 / 339.6 / 194.4 (11 processes) | 676.2 / 329.4 / 187.4 (11 processes) |

## Key points
- **Tray only:** once the hidden notes area has closed for real and no sticky note is open, the
  whole WebView2 block ends: 404.3 MB working set and 213.9 MB private bytes in seven processes
  become 37.4 MB and 6.8 MB in `hangar-note.exe` alone.
- **Hidden notes area, still alive (S3):** with its WebView invisible and the memory target low,
  the two renderers drop from 164.3 to 99.5 MB working set and from 52.5 to 33.9 MB private
  working set; private bytes fall only from 74.0 to 64.1 MB. The total falls by 72.1 MB working
  set and 12.6 MB private bytes.
- **Visible windows (S2, S5):** 7.3 and 10.1 MB less private bytes, working set nearly equal. The
  levers there are only the smaller bundle per window (one dictionary). One run per scenario, so
  differences of this size are not separated from run to run noise.
- **One renderer per live window.** Renderers: S2 two for two windows, S3 two for two (one
  hidden), S7 one for the hidden notes area before and none after, S5 five for five sticky notes
  (a start with notes on the desktop and no command opens no notes area,
  `src-tauri/src/windows.rs:1112`). The other WebView2 processes stay fixed: one `browser`, one
  `gpu-process`, two `utility`, one `crashpad-handler`.
- **Cost per window, conclusion from the figures:** a renderer at normal level holds about 76 to
  82 MB working set and 34 to 37 MB private bytes (the notes area's renderer alone in S7 before:
  96.6 MB and 46.3 MB). From S2 to S5 (after) three more windows add
  222.6 MB working set and 98.2 MB private bytes, about 74 MB and 33 MB each. The fixed block of
  browser, GPU, utility and crashpad processes is about 250 to 280 MB working set and 150 to
  165 MB private bytes.

> [!warning] Contradiction
> [[webview2-memory-code-reading]] concluded from the code that all windows share one renderer
> process, and [[native-ui-measurement]] counted one renderer for two windows of the 0.2.0
> release build. This measurement counts one renderer per live window in both debug builds.
> Not settled: whether the build type, the version or WebView2's process model makes the
> difference; the per window figures here are what the debug builds measured.

## Significance for Hangar Note
The evidence for the addendum of [[0010-stay-on-tauri]]: closing the hidden notes area is the
lever that pays, down to the Rust process alone when only the tray is left. Making a hidden
WebView invisible and low saves working set, little commit. Every further window costs about one
renderer, so many sticky notes stay the expensive case; whether renderers can be shared is the
open question this measurement raises.
