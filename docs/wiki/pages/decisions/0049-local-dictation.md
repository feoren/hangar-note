---
title: "ADR 0049: Local dictation, as in Hangar"
type: decision
status: accepted
superseded_by:
tags: [dictation, whisper, microphone, privacy, windows, build, security]
sources: []
created: 2026-12-24
updated: 2026-12-24
---

# ADR 0049: Local dictation, as in Hangar

## Context
The owner asked for dictation "as in Hangar": hold a key, speak, and the text appears in the note
being edited, recognized on this PC only. Hangar solved this (its wiki pages `local-dictation`,
`local-dictation-research`, `dictation-measurement`); behavior, limits, models and dependency
versions are taken from there. What differs here: Hangar has one window and types into a
terminal; Hangar Note has many windows and writes into notes.

## Options
| Option | Advantage | Disadvantage |
| --- | --- | --- |
| whisper.cpp in the app, as Hangar (chosen) | offline, nothing leaves the PC, proven in Hangar | build needs CMake and libclang; CPU recognition |
| Speech recognition of the operating system or WebView2 | no model, no build tools | may send audio to a cloud service; differs per platform |
| Ask Hangar to dictate over the local channel | no second engine | needs a running Hangar and a protocol that does not exist |

## Decision
- **Engine:** `whisper-rs` 0.16.0 (whisper.cpp, built from source) and `cpal` 0.18, on the CPU, with
  Hangar's build settings (`.cargo/config.toml`: AVX2 baseline, MSVC `/O2`).
- **Layers:** state machine, limits, audio rules, model verification and stored choices are in the
  core (`dictation`, without Tauri, microphone and recognition behind traits); `src-tauri` holds
  cpal, whisper, the download and the commands; the windows' rules are pure modules
  (`src/dictation.ts`, `KeyHold` in `src/shortcuts.ts`).
- **Off by default.** Settings > Dictation holds the switch, the key (Right Ctrl, F8, F9, F10,
  Ctrl+Shift+Space, as Hangar), the language (automatic or one of the app's twelve; Hangar offers
  automatic, German, English) and the model (`base` default, `small`).
- **Microphone button** beside the format bar (click to start, click to stop): a held key is not
  found by chance. It shows only while dictation is on.
- **Model download** only after a question naming model, size and host; https to Hugging Face and
  its CDN only, pinned revision, size and SHA-256. Without a microphone the settings say so and
  offer no download. A verified model of Hangar (`com.feoren.hangar/models` under the local data
  folder) is used read only: no links or junctions are followed, the file is never changed or
  removed, and an isolated (development) data folder never looks there.
- **Ownership:** every recording belongs to the window that started it. Only that window can end,
  cancel or collect it; a destroyed window cancels it. No event carries text: the window asks for
  it. Blur ends a held recording. The permissions are split: note windows may record, only the
  notes area may set up.
- **The text goes into the note it was started in, or nowhere.** It replaces the selection, gets
  spaces where words would touch, and is one undo step.
  - Closing a sticky note, putting a note on the desktop, deleting it and quitting wait until the
    text is written, then save it.
  - Switching notes in the notes area does not wait (a long recognition must not freeze the list),
    except for an empty note that would be dropped, which waits, like a pasted picture.
  - If the note is gone when the text arrives, the text is never written elsewhere. It stays in
    that window's memory with "Copy" and "Discard"; a second one is added to it.
- **Nothing said is lost silently.** While a text is only kept, or a recognition failed, a window
  answers that it has not saved: the app stays open, the window too, and a second try within 10
  seconds goes without the words, as for any note that cannot be saved (ADR 0001). A window that
  is still dictating is waited for, at most 75 seconds, instead of the usual 2; one that then has
  not answered counts as not saved. A recognized text makes its window busy for 5 seconds at
  most: a view takes it at once, and one that hangs must not be waited for longer. However old the
  text is, while the view has not taken it, a silent window counts as not saved on the first try
  to delete its note, to take it back into the list or to quit; a try that follows within 10
  seconds goes through, so the note never becomes undeletable.
  Residual risk: if the view has taken the text and hangs right before inserting it, the backend
  no longer has the text, and the window goes as any silent one does.
- **Signing out of Windows** or shutting down does not wait: a dictation still running then is
  lost.
- **Limits.** A recording ends at 60 seconds and is recognized. Closing the microphone and
  recognizing have 60 seconds together; then whisper is told to abort and the recording counts as
  failed. A panic in either counts as failed. Opening the device has 10 seconds. The person can
  cancel while the recognition runs, and cancel a running download (which also ends after an hour).
- **The backend closes the microphone itself** when a window loses the focus or is gone, and
  when dictation is turned off, whatever the window's view does. A start is refused for an
  invisible window, not for one without the focus: on Windows the focus usually sits in the web
  view, a child window, and `is_focused()` then answers no (tao 0.37.3 takes `WM_KILLFOCUS` of
  the top window). A recording started without the focus therefore ends by the key or button, at
  the latest after its 60 seconds. A window that is hidden (by its project or program,
  [[0028-project-sticky]] and [[0052-pinned-to-a-program]], behind another tab, the notes area
  into the tray) or minimized (Windows) stops its recording, and the words are still written. The
  focus loss itself comes from WebView2's `LostFocus` (tauri-runtime-wry 2.12.5), so moving the
  focus into the window's own web view is none.
- **Cancel** is a backend command; Hangar discards in the window instead (its `DiscardGate`). With
  several windows the recording has to be freed for the others at once.
- **A missing model** is said in the note ("download one under Settings > Dictation"), the app does
  not open its settings as Hangar does: here the key is often held in a sticky note, and another
  window that takes the focus would get in the way of the note being written.
- **An x86-64 processor without AVX2, FMA, F16C or BMI2** cannot run the recognizer (it would end
  the app). It is asked before a recording, a download and in the status; the settings say so and
  offer nothing.
- **The Visual C++ runtime is linked statically** on Windows (`crt-static` in
  `.cargo/config.toml`): whisper.cpp is C++, and `MSVCP140.dll` is not part of Windows.
  `tools/release.py` reads the built program's import tables and stops if it names one.

## Consequences
- Audio is mixed to mono as it arrives, into memory reserved for the whole minute, and the app's
  own buffers are wiped after use; neither audio nor text is written or logged. What cpal, the
  operating system and whisper.cpp keep in their own buffers is not wiped by the app.
- The model is read and hashed for every recording, so the bytes checked are the bytes loaded.
  That costs time and as much memory again as the file while it runs; not measured in the app.
- On Windows the windows' pages are denied microphone and camera by `Permissions-Policy`; the
  backend's recording is not a page and is not affected.
- Building needs CMake, a C++ compiler and libclang on every platform; CI installs them and
  `tools/release.py` checks for CMake and libclang before it changes anything. Linux also needs ALSA
  (`libasound2-dev`, the deb depends on `libasound2`); macOS has `NSMicrophoneUsageDescription`
  and the audio input entitlement.
- Six more crates in the Windows and Linux builds. `whisper-rs` and `whisper-rs-sys` are under the
  Unlicense (allowed for those two only); whisper.cpp and ggml are MIT and named in
  `THIRD_PARTY_NOTICES.md`.

## Evidence
Versions, models, sizes and speed are Hangar's measurements on Windows 11 (its wiki page
`dictation-measurement`, 2026-11-12/13): about 1.2 MB binary growth, `base` 0.46 to 1.1 s and
`small` 1.5 to 2.1 s for clips of 3 to 30 s on 12 cores.

> [!question] Unverified
> In Hangar Note neither a live microphone nor recognition was run, and nothing was tried on macOS
> or Linux. The behavior on a processor without AVX2 was tested with a stand-in only, and it was
> not checked that no code of whisper.cpp runs before the check. The focus behavior above was read
> from the sources, not tried in the running app. Before the first macOS release the
> microphone entitlement, the usage text and the headers have to be tried on a Mac. The state machine, rules, download checks, shared model and windows' behavior are
> covered by tests with stand-ins.
