---
title: "Measurement: size of rusqlite with the bundled SQLite"
type: source
tags: [import, dependencies, size]
sources: []
raw: raw/2026-12-18-rusqlite-binary-size.md
url:
retrieved: 2026-12-18
created: 2026-12-18
updated: 2026-12-18
---

# Measurement: size of rusqlite with the bundled SQLite

Own measurement on Windows 11 Pro 10.0.26300 with rustc 1.100.0, rusqlite 0.44.0 (`bundled`).

## Summary
A program that opens a database through rusqlite is 1.23 MB, the same program without it 0.11 MB:
the bundled SQLite and the wrapper add about 1.1 MB to a size-optimized release binary.

## Significance for Hangar Note
The size of the new dependency of [[0031-sticky-notes-import]]. The app's own release profile
differs, so the figure is an estimate for its installer.
