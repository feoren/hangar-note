---
title: "ADR 0066: A note from a part of the screen (Windows)"
type: decision
status: accepted
superseded_by:
tags: [notes, images, windows, hotkey, privacy]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0066: A note from a part of the screen (Windows)

## Context
A person wants to cut a part of the screen straight into a note, searchable by the text in it
([[0051-text-in-images]]), from any program ([[0017-quick-search]]).

## Options

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| Own selection window over a still picture of the screen (chosen) | the clipboard stays untouched, a clear end (chosen or cancelled), no picture leaves the process | Win32 code of our own |
| Windows' own tool (`ms-screenclip:`) | no code for the selection | overwrites the person's clipboard and gives no signal when or whether it finished |

## Decision
- **Trigger.** Tray menu, _File_ menu, command search and an optional system wide key, off by
  default (`Win+Alt+S` or `Win+Shift+Alt+S`). Nothing is read without one of these.
- **Capture.** Hangar Note's own windows are cloaked (not hidden, so what the app shows or hides
  meanwhile stays that way), then the whole virtual screen is copied with
  GDI in physical pixels (per monitor DPI aware), so negative coordinates and mixed scaling work.
- **Selection.** A native window, not a web view: the picture never reaches the page. Drag a
  rectangle, `Enter` takes the monitor under the pointer, `Escape`, a right click or losing the
  focus cancels. A line on the picture says so. A held key does not repeat. If Windows refuses the
  window the foreground, `Escape` is asked for by a timer, and after two minutes it closes itself. The states and coordinate math are pure code with tests (core `screen_clip.rs`).
- **Result.** Only the chosen part is encoded (PNG, JPEG when PNG exceeds the image limit) and
  stored as a note image ([[0038-paste-images]]) in a new note in General, shown briefly as a sticky
  note. Nothing else is written, nothing goes to the clipboard or the network.
  The note is made before the picture is stored, so a failure leaves no picture without a note. A
  failure is said in the notes area while it is open, else by the quiet sound.
- **Platforms.** Windows only. Elsewhere the entries are not shown and the build stays the same.

## Consequences
- On HDR screens GDI returns a tone mapped or washed out picture `[UNVERIFIED]`; the Windows
  Graphics Capture API would be the next step if that matters.
- Whether another program already holds the key is only known when it is registered; the settings
  say so calmly, as for the other keys.
- Windows that protect their content from capture appear black.
