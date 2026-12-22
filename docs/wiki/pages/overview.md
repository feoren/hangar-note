---
title: Overview
type: overview
tags: [overview]
sources: ["[[llm-wiki-pattern]]", "[[version-number-wikipedia]]", "[[native-ui-measurement]]", "[[native-editor-measurement]]", "[[native-sticky-measurement]]", "[[native-sticky-finish-measurement]]", "[[nested-window-hang]]", "[[webview2-memory-code-reading]]", "[[webview2-memory-measurement]]", "[[new-note-measurement]]", "[[onenote-shortcuts]]", "[[windows-shortcuts]]", "[[linux-ci-dry-run]]", "[[rusqlite-binary-size]]"]
created: 2026-11-25
updated: 2026-12-22
---

# Overview

## State of knowledge
- The wiki was set up on 2026-11-25 following [[llm-wiki-pattern]].
- [[0001-foundation]] settles window model and editor: sticky notes on the desktop.
- [[0002-hangar-notes-takeover]] makes Hangar Note the owner of Hangar's notes, private and team, with
  a contract between both apps. Phase 1 is built: Hangar's private notes in place
  ([[hangar-notes-format]]), and the local channel ([[local-channel]]).
- [[0005-shared-notes-folder]] replaces the handover: Hangar and Hangar Note write Hangar's private
  notes at the same time, with a scope lock, version checks and a one-second poll.
- [[0003-version-scheme]] takes over Hangar's version scheme `X.Y.Z-B` ([[version-number-wikipedia]]):
  the code carries the upcoming version 0.1.0, which heads `src/changelog.json`, and
  `src/versionSync.test.ts` keeps both in step. The release script follows with the first release.
- [[0010-stay-on-tauri]] keeps Hangar Note on Tauri 2. It supersedes the native Windows interface
  of [[0007-native-windows-ui]] and [[0008-native-editor-on-richedit]] and the window part of
  [[0009-native-sticky-window]]; the native program built up to M1c ([[native-parity]], now a
  record) is removed because it looked far worse than the Tauri app. Its measurements stay as
  knowledge ([[native-ui-measurement]], [[native-editor-measurement]], [[native-sticky-measurement]],
  [[native-sticky-finish-measurement]]), and its rules for writing `meta.json` and `settings.json`
  (read only, read, modify, write under a lock beside the file) stay in force for the Tauri app.
- [[0011-categories]] adds the person's own categories: `categories.json` beside `meta.json`, the
  same locked read, modify, write, nothing for Hangar to know; pills above the colors, filing by
  dragging a row or from the row's menu.
- [[0012-one-click-note]] opens a new note in one click: `hangar-note new` behind a Start menu
  shortcut to pin, a jump list with "New note" and "All notes", Win+Alt+N for the whole system and
  a left click on the tray icon. In a debug build the sticky note shows 0.5 s after the command
  with the app running and 0.7 s without, in front with the cursor in the editor
  ([[new-note-measurement]]).
- [[0029-markdown-import]] and [[0031-sticky-notes-import]] bring in notes from a folder of Markdown
  files and from Windows Sticky Notes, one dialog, one planning and one batch writer. The second
  reads a copy of the Store app's database, never the original; the size of its dependency is
  measured ([[rusqlite-binary-size]]).
- GitHub Actions runs the check suite on Windows, macOS and Linux ([[release-process]], section
  Continuous integration); the Linux job was run under WSL first ([[linux-ci-dry-run]]).
- A window built inside a window procedure hangs the app ([[webview2-nested-windows]]); second starts
  and key combinations therefore act on a thread of their own.

## Open questions
- Whether the updater and the NSIS bundler treat `X.Y.Z+B` in Hangar Note's own build as in
  Hangar's (comparison by `X.Y.Z`, Windows file version `X.Y.Z.B`), unmeasured until the first
  release build.
- Memory use with many open note windows: the levers found by [[webview2-memory-code-reading]]
  are built and measured in debug builds ([[webview2-memory-measurement]], addendum 2026-11-29 of
  [[0010-stay-on-tauri]]). Tray only falls from 404 MB working set and 214 MB private bytes to
  37 MB and 7 MB, a hidden notes area costs 72 MB working set less; visible windows stay as they
  were. Every live window has a renderer of its own, about 74 MB working set and 33 MB private
  bytes each, against the one shared renderer the code reading expected and 0.2.0 showed
  ([[native-ui-measurement]]). Open: why, how a release build behaves, and whether windows can
  share one.
- Frameless windows on Linux compositors, unmeasured.
- Whether the pinned "New note" shortcut, its jump list and Win+Alt+N behave on the installed app
  as built ([[0012-one-click-note]]): checked only by building the installer and by isolated debug
  runs, not by a click on the desktop.
- Whether the CI workflow passes on macOS: no GitHub Actions run yet, and macOS was never built.
- macOS keychain access to `hangar-notes` entries from a second app, unmeasured.
- Whether a GUI-subsystem release build reads a piped stdin for `capture` on Windows, unmeasured
  (the debug build, a console program, was measured).

## Open risks
- The Sticky Notes import ([[0031-sticky-notes-import]]) rests on a database schema known from public
  sources only: table and column names, theme names and the link of images to notes were never
  checked against a real file. Until the owner has run it on real data, a schema that differs
  ends in `unsupported` or in notes without color, not in a changed file.
- Hangar follows contract "notes-shared 1" since 0.18.0 (private notes) and "shared-vault 1" since
  0.19.0 (encrypted project notes), read in its code on 2026-12-18. Next to an older Hangar a change
  of both apps at the same moment can still lose an index entry (the note comes back under a new
  ID) and Hangar can overwrite a note open in both apps; Hangar's unchecked `write_note` in the
  move of a note is a negligible gap up to 0.22.x, closed in Hangar's main by `fa7d01a9`
  ([[0005-shared-notes-folder]], amendment 2026-12-18).
