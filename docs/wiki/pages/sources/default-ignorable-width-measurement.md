---
title: "Measurement: drawn width of default ignorable code points in Edge"
type: source
tags: [unicode, hidden-characters, webview2, security]
sources: []
raw: raw/2026-12-01-default-ignorable-width-measurement.md
url:
retrieved: 2026-12-01
created: 2026-12-01
updated: 2026-12-01
---

# Measurement: drawn width of default ignorable code points in Edge

Own measurement in headless Microsoft Edge 158.0.4370.45 on Windows 11 Pro 10.0.26300.

## Summary
The unassigned code points Unicode reserves as default ignorable (U+2065, U+FFF0 to U+FFF8,
U+E0080 to U+E00FF, U+E01F0 to U+E0FFF) add a width of 0 between two letters in Consolas,
Segoe UI and the default monospace font, as the assigned tags, U+180B, U+034F and U+FE0F do.

## Significance for Hangar Note
They draw as nothing in the editor and the preview (WebView2 is Chromium), and a copy carries
them, so they are a channel for hidden text; [[0024-checklist-reset-backlinks-code-blocks]] marks
them (security finding L1).
