---
title: "Measurement: Hangar Note hangs at the start, a window built inside another"
type: source
tags: [windows, webview2, tauri, start]
sources: []
raw: raw/2026-12-22-nested-window-hang.md
retrieved: 2026-12-22
created: 2026-12-22
updated: 2026-12-22
---

# Measurement: Hangar Note hangs at the start, a window built inside another

## Summary
The main thread of 0.10.0-258 waited for a mutex while building the notes area for a second start,
called from the message pump of the same build for the first start.

## Significance for Hangar Note
No window may be built directly in a window procedure ([[webview2-nested-windows]]).
