---
title: "Measurement: time from `hangar-note new` to the visible sticky note"
type: source
tags: [performance, windows, focus, cli, jump-list, global-shortcut, installer]
sources: []
raw: raw/2026-11-29-new-note-measurement.md
url:
retrieved: 2026-11-29
created: 2026-11-29
updated: 2026-11-29
---

# Measurement: time from `hangar-note new` to the visible sticky note

Own measurement with `tools/new_note_probe.py` on Windows 11 Pro 10.0.26300, WebView2 runtime
158.0.4370.45, debug build with the frontend inside, five runs per case, each in an isolated notes
root and data folder under `tests/.tmp/new-note/` (raw: `raw/2026-11-29-new-note-measurement.md`).
For [[0012-one-click-note]].

## Summary
| Case | Median | Min | Max |
| --- | --- | --- | --- |
| cold: no app runs, `hangar-note new` becomes the app | 693 ms | 642 ms | 718 ms |
| warm: the app runs, a second `hangar-note new` hands over | 518 ms | 474 ms | 542 ms |

The time runs from just before the process starts to the sticky note's window being visible. The
window stays hidden until its view has loaded the note and reported ready (`window_ready`), so
most of both figures is building the WebView and loading the page; the forwarding itself is a
`WM_COPYDATA` the first instance answers at once. The first cold start of the session took
1793 ms (an earlier run of the same probe); later cold starts stayed under 720 ms.

## Key points
- In all twenty runs of both series the new window was the foreground window 500 ms after it
  showed, and the keyboard focus was in CodeMirror's editor in that window (UI Automation: `Edit`,
  class `cm-content`, name "Notiztext"). The probe ran as a background process, so the foreground
  came from the app's own means (see [[0012-one-click-note]], "Focus"), not from a click.
- The cold note was titled "Note 1" (English): no language was set and no window had sent its
  texts yet. With a language in `settings.json` the backend now takes the title from it
  (`tray::untitled_label`); with "system language" a cold note starts English and takes its first
  line as title once typed in.
- While the isolated app ran, `RegisterHotKey` of Win+Alt+N from another process failed with
  `ERROR_HOTKEY_ALREADY_REGISTERED` (1409): the app holds the combination.
- The app wrote its jump list for the debug AppUserModelID with "Neue Notiz" (`new`) and "Alle
  Notizen" (no argument). How the taskbar shows it was not looked at.
- The installer built with the hook; a separate NSIS script showed the hook's macro gives a
  shortcut target, arguments `new` and AppUserModelID `com.feoren.hangar-note.new`. The installer
  itself was not run.

> [!question] Unverified
> Release builds were not measured (they ignore the isolation variables and would use the real
> notes); they are expected to be somewhat faster, since the frontend is the same and only the
> Rust side is optimized. A start from Explorer (the Start menu shortcut, the pinned button) was
> not measured either.

## Significance for Hangar Note
Half a second to a writable note when the app runs, about 0.7 s when it does not, with the cursor
in the editor in both cases. A faster warm path would need a sticky window built ahead of time,
which costs a WebView2 renderer (about 74 MB working set, [[webview2-memory-measurement]]) all the
time; not done.
