---
title: "Measurement: time of a Markdown import"
type: source
tags: [import, performance, notes]
sources: []
raw: raw/2026-12-03-import-timing.md, raw/2026-12-03-import-timing-pause.md
url:
retrieved: 2026-12-03
created: 2026-12-03
updated: 2026-12-03
---

# Measurement: time of a Markdown import

Own measurement in a release build on Windows 11 Pro 10.0.26300 with rustc 1.100.0.

## Summary
Making the imported notes one at a time (`create_note` and `write_note`, each a hold of the scope
lock and a rewrite of `folder.json`) took 20.9 s for 1000 notes and 145.8 s for 3000: quadratic.
Batches of 32 notes under one hold with one index write (`NotesStore::create_notes`) took 2.6 s for
1000 notes and 13.2 s for 5000, a scope's limit. With a 25 ms pause after each batch, which lets
Hangar take the lock in between, 5000 notes took 16.5 s.

## Significance for Hangar Note
[[0029-markdown-import]] makes the notes in batches; a batch keeps the lock far below the 2 s
Hangar waits for it ([[0005-shared-notes-folder]]).
