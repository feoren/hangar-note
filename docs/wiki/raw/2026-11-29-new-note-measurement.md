# Own measurement: time from `hangar-note new` to the visible sticky note (2026-11-29)

Own measurement. Machine: Windows 11 Pro 10.0.26300, WebView2 runtime 158.0.4370.45.

## Build
Debug build of the working tree with ADR 0012 (`pnpm tauri build --debug --no-bundle`, frontend
inside). A release build ignores `HANGAR_NOTE_NOTES_ROOT` and `HANGAR_NOTE_DATA_DIR` and would use
the real notes, so it was not measured.

## Command
```
py -3 tools/new_note_probe.py --exe src-tauri/target/debug/hangar-note.exe --runs 5
```
Each cold run and the warm series ran in their own empty notes root and data folder under
`tests/.tmp/new-note/`, removed afterwards. No other `hangar-note.exe` ran. The probe starts the
program with `CREATE_NO_WINDOW` from a background process (not from Explorer), polls
`EnumWindows` and `IsWindowVisible` every 2 ms for a new visible window of the app whose title
ends in " · Hangar Note", and 500 ms later reads `GetForegroundWindow` and UI Automation's
`FocusedElement` (with its top-level window). No mouse or keyboard input was sent.

- cold: no app runs; `hangar-note new` becomes the app and opens the sticky note.
- warm: the app runs (started with `new`, 2 s settle); a second `hangar-note new` hands the
  command over through tauri-plugin-single-instance 2.5.5 and exits; 2 s between runs.

## Run 2 (20261129-115923), the one filed
Cold: median 693 ms, min 642, max 718.
Warm: median 518 ms, min 474, max 542.
Every forwarding client exited with 0.

| Case | Run | ms | Window title | Foreground | Focus in the window | Focused element |
| --- | --- | --- | --- | --- | --- | --- |
| cold | 1 | 718.5 | Note 1 · Hangar Note | True | True | ControlType.Edit `cm-content cm-lineWrapping` "Notiztext" |
| cold | 2 | 666.9 | Note 1 · Hangar Note | True | True | ControlType.Edit `cm-content cm-lineWrapping` "Notiztext" |
| cold | 3 | 693.2 | Note 1 · Hangar Note | True | True | ControlType.Edit `cm-content cm-lineWrapping` "Notiztext" |
| cold | 4 | 642.0 | Note 1 · Hangar Note | True | True | ControlType.Edit `cm-content cm-lineWrapping` "Notiztext" |
| cold | 5 | 714.2 | Note 1 · Hangar Note | True | True | ControlType.Edit `cm-content cm-lineWrapping` "Notiztext" |
| warm | 1 | 542.2 | Notiz 1 · Hangar Note | True | True | ControlType.Edit `cm-content cm-lineWrapping` "Notiztext" |
| warm | 2 | 474.1 | Notiz 2 · Hangar Note | True | True | ControlType.Edit `cm-content cm-lineWrapping` "Notiztext" |
| warm | 3 | 518.0 | Notiz 3 · Hangar Note | True | True | ControlType.Edit `cm-content cm-lineWrapping` "Notiztext" |
| warm | 4 | 494.6 | Notiz 4 · Hangar Note | True | True | ControlType.Edit `cm-content cm-lineWrapping` "Notiztext" |
| warm | 5 | 540.1 | Notiz 5 · Hangar Note | True | True | ControlType.Edit `cm-content cm-lineWrapping` "Notiztext" |

## Run 1 (20261129-115720)
Cold: median 686 ms, min 658, max 1793 (the first
cold start of the session took 1793 ms). Warm: median 522 ms, min 476, max 551.
Foreground and focus as in run 2 in all ten runs. This run printed a `UnicodeDecodeError` from the
process snapshot it then used for the "no other app runs" check (`memory_probe.snapshot`,
PowerShell output that is not UTF-8); the probe was changed to check through `tasklist` and run 2
was taken with that version.

## Other checks in the same session
- Global shortcut: `RegisterHotKey(NULL, ..., MOD_WIN|MOD_ALT|MOD_NOREPEAT, 'N')` from a second
  process succeeded before the app started, failed with error 1409
  (`ERROR_HOTKEY_ALREADY_REGISTERED`) while the isolated debug app ran, and succeeded again after it
  ended. Win+Shift+N (the earlier second choice) stayed free throughout.
- Jump list: the isolated debug app wrote
  `%APPDATA%/Microsoft/Windows/Recent/CustomDestinations/<hash>.customDestinations-ms` for the
  debug AppUserModelID; its UTF-16 strings held the debug exe path with the argument `new` and the
  title "Neue Notiz", and the exe path without argument with the title "Alle Notizen". The file was
  deleted afterwards. How the taskbar shows it was not looked at (no input on the desktop).
- Installer hook: `pnpm tauri build --bundles nsis` (tauri-cli 2.12.6) produced the installer with
  `!include ".../src-tauri/windows/installer-hooks.nsh"` in `installer.nsi`. A separate NSIS script
  in `tests/.tmp/` with the template's `utils.nsh` and the hook created a shortcut through
  `CreateShortcut` and `HN_SET_LINK_APP_ID`; read back through `Shell.Application` and
  `WScript.Shell`: `System.AppUserModel.ID` = `com.feoren.hangar-note.new`, target the exe,
  arguments `new`, icon the exe at index 0, `IsShortcutTarget` = 1. The installer itself was not run.

## Run 2 JSON (complete)
```json
{
  "stamp": "20261129-115923",
  "exe": "src-tauri/target/debug/hangar-note.exe",
  "cold": {
    "runs": 5,
    "median_ms": 693,
    "min_ms": 642,
    "max_ms": 718
  },
  "warm": {
    "runs": 5,
    "median_ms": 518,
    "min_ms": 474,
    "max_ms": 542
  },
  "runs": [
    {
      "case": "cold",
      "run": 1,
      "ms": 718.5,
      "title": "Note 1 · Hangar Note",
      "work": "tests/.tmp/new-note/20261129-115923-cold-1",
      "foreground": true,
      "focus_in_window": true,
      "focused": {
        "name": "Notiztext",
        "control": "ControlType.Edit",
        "class": "cm-content cm-lineWrapping",
        "window": 2885224
      }
    },
    {
      "case": "cold",
      "run": 2,
      "ms": 666.9,
      "title": "Note 1 · Hangar Note",
      "work": "tests/.tmp/new-note/20261129-115923-cold-2",
      "foreground": true,
      "focus_in_window": true,
      "focused": {
        "name": "Notiztext",
        "control": "ControlType.Edit",
        "class": "cm-content cm-lineWrapping",
        "window": 2426504
      }
    },
    {
      "case": "cold",
      "run": 3,
      "ms": 693.2,
      "title": "Note 1 · Hangar Note",
      "work": "tests/.tmp/new-note/20261129-115923-cold-3",
      "foreground": true,
      "focus_in_window": true,
      "focused": {
        "name": "Notiztext",
        "control": "ControlType.Edit",
        "class": "cm-content cm-lineWrapping",
        "window": 2492040
      }
    },
    {
      "case": "cold",
      "run": 4,
      "ms": 642.0,
      "title": "Note 1 · Hangar Note",
      "work": "tests/.tmp/new-note/20261129-115923-cold-4",
      "foreground": true,
      "focus_in_window": true,
      "focused": {
        "name": "Notiztext",
        "control": "ControlType.Edit",
        "class": "cm-content cm-lineWrapping",
        "window": 2557576
      }
    },
    {
      "case": "cold",
      "run": 5,
      "ms": 714.2,
      "title": "Note 1 · Hangar Note",
      "work": "tests/.tmp/new-note/20261129-115923-cold-5",
      "foreground": true,
      "focus_in_window": true,
      "focused": {
        "name": "Notiztext",
        "control": "ControlType.Edit",
        "class": "cm-content cm-lineWrapping",
        "window": 2623112
      }
    },
    {
      "case": "warm",
      "run": 1,
      "ms": 542.2,
      "title": "Notiz 1 · Hangar Note",
      "client_exit": 0,
      "work": "tests/.tmp/new-note/20261129-115923-warm",
      "foreground": true,
      "focus_in_window": true,
      "focused": {
        "name": "Notiztext",
        "control": "ControlType.Edit",
        "class": "cm-content cm-lineWrapping",
        "window": 3409492
      }
    },
    {
      "case": "warm",
      "run": 2,
      "ms": 474.1,
      "title": "Notiz 2 · Hangar Note",
      "client_exit": 0,
      "work": "tests/.tmp/new-note/20261129-115923-warm",
      "foreground": true,
      "focus_in_window": true,
      "focused": {
        "name": "Notiztext",
        "control": "ControlType.Edit",
        "class": "cm-content cm-lineWrapping",
        "window": 2231652
      }
    },
    {
      "case": "warm",
      "run": 3,
      "ms": 518.0,
      "title": "Notiz 3 · Hangar Note",
      "client_exit": 0,
      "work": "tests/.tmp/new-note/20261129-115923-warm",
      "foreground": true,
      "focus_in_window": true,
      "focused": {
        "name": "Notiztext",
        "control": "ControlType.Edit",
        "class": "cm-content cm-lineWrapping",
        "window": 1639826
      }
    },
    {
      "case": "warm",
      "run": 4,
      "ms": 494.6,
      "title": "Notiz 4 · Hangar Note",
      "client_exit": 0,
      "work": "tests/.tmp/new-note/20261129-115923-warm",
      "foreground": true,
      "focus_in_window": true,
      "focused": {
        "name": "Notiztext",
        "control": "ControlType.Edit",
        "class": "cm-content cm-lineWrapping",
        "window": 1639518
      }
    },
    {
      "case": "warm",
      "run": 5,
      "ms": 540.1,
      "title": "Notiz 5 · Hangar Note",
      "client_exit": 0,
      "work": "tests/.tmp/new-note/20261129-115923-warm",
      "foreground": true,
      "focus_in_window": true,
      "focused": {
        "name": "Notiztext",
        "control": "ControlType.Edit",
        "class": "cm-content cm-lineWrapping",
        "window": 3083486
      }
    }
  ]
}
```
