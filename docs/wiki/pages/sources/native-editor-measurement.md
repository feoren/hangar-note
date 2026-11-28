---
title: "Measurement: the native note editor on RichEdit"
type: source
tags: [performance, memory, win32, richedit, editor, undo, accessibility]
sources: []
raw: raw/2026-11-28-native-editor-measurement.md
url:
retrieved: 2026-11-28
created: 2026-11-28
updated: 2026-11-28
---

# Measurement: the native note editor on RichEdit

Own measurement of milestone M1a on Windows 11 Pro 10.0.26300 at 96 DPI, Rust 1.100.0, `windows`
0.62.2, `pulldown-cmark` 0.13.6, `Msftedit.dll` 10.0.26100.9949, release build of
`crates/hangar-note-win` (`--editor-demo`, `--probe`, `--read-only`).

## Key points
- The editor window uses 17.7 MB working set, 2.9 MB private bytes and 2.1 MB private working set;
  the first paint of window and editor ends 62 ms after the process start (54 ms an hour
  earlier); the release exe is 880 KB.
- Styling through `ITextRange::SetFont` between `ITextDocument::Undo(tomSuspend)` and
  `Undo(tomResume)` leaves the undo history empty; typing, a formatting toggle, a tick and the
  list keys are one undo step each.
- The line spacing computed from the face's natural line height gives 21 px between lines, CSS's
  `14px * 1.5`.
- A 1 MiB note: parsing takes about 30 ms; applying 124,599 runs takes 3.2 s, so the editor applies
  the runs on screen first and the rest in idle time (text and first screen after 712 ms); a
  keystroke then costs 6 to 9 ms, the restyle after a pause 32 ms. RichEdit lays out the whole
  text once when the caret first reaches its end (291 ms).
- UI Automation sees a Document named from i18n ("Notiztext") with Value and Text patterns; the
  text includes `- [ ]`, so a screen reader reads the box as its Markdown; read-only shows as
  `IsReadOnly`.
- `PrintWindow` captures leave out the self-drawn task boxes; the window itself shows them.

## Significance for Hangar Note
The evidence of [[0008-native-editor-on-richedit]]: the undo rule, the box drawing and the budget
for long notes. Memory stays within [[0007-native-windows-ui]]: RichEdit adds about 7 MB working
set and under 1 MB private bytes to the foundation of [[native-demo-measurement]], close to the
spike in [[native-ui-measurement]].
