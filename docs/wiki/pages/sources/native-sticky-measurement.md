---
title: "Measurement: the native sticky note window"
type: source
tags: [performance, memory, win32, sticky-note, process-model, accessibility]
sources: []
raw: raw/2026-11-28-native-sticky-measurement.md
url:
retrieved: 2026-11-28
created: 2026-11-28
updated: 2026-11-28
---

# Measurement: the native sticky note window

Own measurement of milestone M1b on Windows 11 Pro 10.0.26300 at 96 DPI, Rust 1.100.0, `windows`
0.62.2: the app `hangar-note-win` with its sticky notes, release build with the `dev-root`
feature on a test folder, and its probe in the debug build.

## Key points
- One sticky note: 19.9 MB working set, 3.3 MB private bytes, 2.5 MB private working set. Ten
  sticky notes in the same process: 20.5 MB, 3.7 MB and 2.8 MB, so each further note costs well
  under 0.1 MB. All windows were shown 86 ms (one) and 212 ms (ten) after the app started.
- The release exe is 1,647,104 bytes, the core (notes store, JSON, Markdown parser) included.
- The probe passed 11 checks against the real windows: an empty new note gets the editor focus;
  + opens the next note in the same scope 32 px further; the text is on disk after 500 ms and
  not before; closing titles the note after its first line and takes it off the desktop; an empty
  new note goes to the trash; a moved window keeps its place in logical pixels; a second process
  on the same folder is read-only (`otherWriter`) and writes nothing; a change made outside shows
  without a click; `WM_CLOSE` takes the close path.
- A RichEdit control set read-only before its text is put in refuses `ITextRange::SetText`; the
  editor lifts the flag around its own changes.
- UI Automation sees the editor as a Document and the head's + and close as Buttons with Invoke,
  named from i18n, with stable automation ids.

## Significance for Hangar Note
The evidence of [[0009-native-sticky-window]] and of the M1b rows in [[native-parity]]. It
confirms the claim of [[0007-native-windows-ui]] that ten sticky notes cost about as much as one:
the editor window of [[native-editor-measurement]] (17.7 MB) grows by 2.2 MB with the core, the
worker and the head, and every further note adds almost nothing.
