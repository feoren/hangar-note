---
title: "ADR 0012: A new note in one click"
type: decision
status: accepted
superseded_by:
tags: [cli, windows, taskbar, jump-list, global-shortcut, tray, installer, focus]
sources: ["[[new-note-measurement]]", "[[onenote-shortcuts]]", "[[windows-shortcuts]]"]
created: 2026-11-29
updated: 2026-12-20
---

# ADR 0012: A new note in one click

## Context
The owner wants a note to open with one click, "as if you opened Windows' Notepad and could start
right away. It must be absolutely simple." (2026-11-29). The owner confirmed the plan: a Start menu
shortcut "New note" to pin to the taskbar, a jump list with "New note" and "All notes", a key
combination for the whole system, and a left click on the tray icon for a new note.

What already held: the tray's "New note" makes an empty sticky note in General
(`windows::create_sticky`); the sticky note focuses an empty editor, saves 500 ms after typing,
takes its title from the first line while it has a provisional one, and a new note closed empty
goes to the trash (`src/NoteWindow.tsx`). That path is reused, not built again.

## Options

| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| How a click reaches the app | `hangar-note new`, handed over by the single-instance plugin | one path for the shortcut, the jump list and Hangar; the plugin already does the forwarding | a second process starts each time (exits after the hand-over) |
| | a URL scheme or a second exe | none | more to install and to secure |
| Start menu shortcut | Tauri's NSIS hook `installerHooks` (`NSIS_HOOK_POSTINSTALL`, `NSIS_HOOK_POSTUNINSTALL`, tauri-utils 2.10.4 `NsisConfig::installer_hooks`) | no own template; survives Tauri updates | NSIS script, verified only by building |
| | an own NSIS template | full control | every template change of Tauri to follow by hand |
| Global key combination | tauri-plugin-global-shortcut 2.4.1 | official, per platform (RegisterHotKey, X11, Carbon) | adds global-hotkey 0.8.0, keyboard-types, windows-sys 0.59 (bindings), x11rb on Linux |
| | `RegisterHotKey` through `windows` ourselves | no new crate on Windows | a message window and per-platform code of our own |
| Default combination | Ctrl+Alt+N (first idea) | short | Ctrl+Alt is AltGr on Windows: AltGr+N types "ń" on the Polish layout, AltGr+Shift+N "Ń"; registered globally it would swallow them |
| | Win+Alt+N | never AltGr; OneNote desktop's quick note key | taken while OneNote's tray part runs |
| Changing it | a recorder field | any combination | Win combinations reach the page only in part, AltGr ones type characters, the registered one fires while recording |
| | a choice of three | nothing to get wrong | fewer combinations |
| Tray left click | new note | the most frequent wish in one click | "All notes" moves to the menu |
| | new note on click, notes area on double click | both on the icon | a double click sends two clicks first; telling them apart delays every click by the double-click time |

## Decision
1. **`hangar-note new`** (`cli::CliCommand::New`, no options until the amendment of 2026-11-30
   below): a new, empty sticky note in General
   through the existing `windows::create_sticky`, wrapped as `windows::new_sticky`. A cold start
   with `new` restores the sticky notes that were on the desktop and shows no notes area
   (`requests::hub_at_start` gives `Never`); a forwarded `new` leaves the notes area as it is
   (`lib.rs` `act_on_forwarded`). Contract: [[local-channel]], "Command line".
   Every way in (tray, jump list, Start menu shortcut, forwarding, key combination) passes one
   gate (`ui::new_note`, review finding L1): at most one note per 500 ms, and while a new note
   nobody wrote in is open on the desktop, that one comes to the front instead of another, so
   `new` started in a loop makes one note.
2. **Start menu shortcut** through `src-tauri/windows/installer-hooks.nsh`: "Neue Notiz (Hangar
   Note)" or "New note (Hangar Note)" by the installer's language (the installer knows German and
   English), target `hangar-note.exe new`, icon the exe. Created on every install and once by the
   first update that brings it (the updater runs the installer with `/UPDATE`), never with `/NS`;
   the value `NewNoteShortcutOffered` under the product's registry key remembers that, so one the
   person deleted stays deleted across later updates (decided in review, 2026-11-29); a file of that name that
   starts another program is left alone; one under the other language's name that starts this
   installation is updated in place, never doubled; removed on uninstall (both names, only when it
   starts this installation, and the registry value with them). It gets the AppUserModelID
   `com.feoren.hangar-note.new`, so the taskbar keeps it as a launcher of its own and does not take
   it for a second pin of the app.
3. **AppUserModelID of the process**: `main` sets `com.feoren.hangar-note` first thing
   (`jumplist::set_process_app_id`), the ID Tauri's template gives the app's own shortcut, so the
   windows belong to the app's pin however the app was started; a debug build uses
   `com.feoren.hangar-note.dev`.
4. **Jump list**: `ICustomDestinationList` with two user tasks, "New note" (`new`) and "All notes"
   (no argument, which opens the notes area in the running app), titled with the tray menu's
   texts and rewritten on a worker thread whenever they change (`jumplist.rs`). Through the
   `windows` crate 0.62 already in the tree, with two more binding features.
5. **Key combination for the whole system**: Win+Alt+N by default; Win+Shift+Alt+N or off in the
   settings (`hotkey::NewNoteShortcut`, `newNoteShortcut` in `settings.json`, own command
   `set_new_note_shortcut`). The command takes the three values strictly (`off`, `win-alt-n`,
   `win-shift-alt-n`; anything else is `invalid args`); only `settings.json` reads an unknown value
   as the default (`hotkey::tolerant`). No choice is Ctrl+Alt without Win. Win+Shift+N was left out: OneNote
   desktop opens itself with it. A combination the system refuses shows "Another program already
   uses this combination. Choose another one." in place of the hint, never a dialog
   (`ShortcutState::Taken`).
6. **Tray**: a left click opens a new sticky note; the gate of decision 1 makes a double click one
   note. "All notes" stays first in the menu.
7. **An empty new note leaves nothing behind** (the owner asked that an empty note disappears; the rest decided in review, 2026-11-29, findings R1 and R3):
   - A new note nothing was ever written into is removed without the trash when it is closed,
     deleted or quit empty (`NotesStore::discard_empty_note`, only while its file is still empty
     under the scope lock): there is nothing to lose, and the trash does not fill with empty
     notes. Once it had text, it goes into the trash as every note does, also when emptied again.
   - The editor asks for that with `delete_note` and `onlyEmpty` (2026-12-24): the backend reads the
     file once more, and a note another computer wrote into meanwhile stays.
   - Quitting removes notes that are empty and still auto titled, after every editor saved
     (`NotesService::remove_empty_new_notes` before `app.exit`), so a one-click note left open
     and empty does not stay for good: "auto titled" lives only in memory.
   - For a crash, the start takes up a note on the desktop with an empty file and a provisional
     title ("Notiz 1" in any of the twelve languages, `i18n::is_untitled_title`) as auto titled
     and never written again (`NotesService::readopt_blank`).
8. **Title of a cold `new`**: before a window sent its texts, the provisional title comes from the
   language in `settings.json`; while that follows the system, from Windows' UI language
   (`GetUserDefaultUILanguage`, `i18n::Language::from_windows_langid` by the primary language),
   English for a language the app does not speak.
9. **Texts**: settings texts and the key names `key.alt` and `key.win` in all twelve languages; a
   changelog entry for 0.3.0.

## Focus
Windows lets a process take the foreground only under conditions (`SetForegroundWindow`). The
single-instance plugin 2.5.5 calls `AllowSetForegroundWindow(pid)` for the first instance before it
sends `WM_COPYDATA` (`platform_impl/windows.rs`), so the right of the started process (started by
Explorer from a click, so allowed) passes to the running app. The window shows itself through
`set_focus`, which in tao 0.37.3 calls `SetForegroundWindow` and, should that fail, injects an Alt
press and release through `SendInput` and tries again (`force_window_active`). The measurement,
started from a background process, found the new window in front with the cursor in the editor in
all runs ([[new-note-measurement]]).

> [!question] Unverified
> That a click on the pinned shortcut or the jump list brings the note to the front without tao's
> Alt fallback, and that the global shortcut's `WM_HOTKEY` gives the app the foreground right,
> was not observed (no input on the desktop during the checks). Either way the fallback applies.

## Amendment 2026-11-30: `new --folder`
`new` takes one option, `--folder P`, for Hangar's notes panel (Hangar's ADR 0037);
`cli::CliCommand::New { folder }`. Without it nothing above changes: the sticky note in General,
the gate, no notes area at a cold start. With it, `new` is the notes area's quick note of that
project (`requests::plan` gives the same request as `quick --folder P`): P becomes "This project",
the notes area comes to the front with an empty private draft of that project and the cursor in
its text, made a note on disk once something is typed, as "New note" in the notes area does. So
an untouched draft leaves no empty file behind; `new --folder` does not pass the sticky note gate
(`ui::new_note`), the notes area's draft rules apply instead. P must be absolute and on this computer (a share or device path
is exit 2, `cli::local_folder`). `install.json` names the form `new-folder` in `commands`, so
Hangar starts it only on builds that take it. Contract: [[local-channel]], "Command line".

## Consequences
- Half a second from the command to a writable note with the app running, about 0.7 s without
  (debug build, [[new-note-measurement]]).
- An older build that writes `settings.json` drops `newNoteShortcut`; the default applies again.
- An installation of 0.2.0 or older gets the "New note" shortcut once, with the first update
  that brings it; after that, an update never brings back one the person deleted.
- A note titled like a provisional one ("Note 3") and left without text is taken for a new note
  after a crash and goes without the trash when closed; it held nothing.
- On macOS and Linux the cold title falls back to English while the settings follow the system.
- Shortcut names in the Start menu exist in German and English only, like the installer.
- Win+Alt+N is taken on machines where OneNote desktop's tray part runs; the settings say so.
- On macOS (Cmd+Option+N) and Linux (Super+Alt+N, X11 only in global-hotkey 0.8) the combination is
  untested; on Wayland it shows as taken.
- To check by hand after installing a build: pin the shortcut and click it, the jump list of the
  pinned app, the key combination, the tray click.

## Evidence
- tauri-utils 2.10.4 `config.rs`: `installer_hooks` and the four hook macros; tauri-cli 2.12.6
  NSIS template: the hooks are included after the template's includes, `NSIS_HOOK_POSTINSTALL`
  after the shortcuts, `SetLnkAppUserModelId` uses `BUNDLEID`, the uninstaller deletes the jump
  list of `BUNDLEID`.
- tauri-plugin-single-instance 2.5.5 `platform_impl/windows.rs`: `AllowSetForegroundWindow` before
  `SendMessageTimeoutW(WM_COPYDATA)`.
- tao 0.37.3 `platform_impl/windows/window.rs`: `set_focus`, `force_window_active`.
- tauri-plugin-global-shortcut 2.4.1 `lib.rs`: register on the main thread; global-hotkey 0.8.0
  `platform_impl/windows/mod.rs`: `RegisterHotKey` with `MOD_NOREPEAT`, `AlreadyRegistered` for
  error 1409; tauri-runtime-wry 2.12.5: `run_on_main_thread` on the main thread runs at once.
- [[onenote-shortcuts]]: OneNote for Windows desktop: Alt+Windows logo key+N creates a Quick
  Note, Windows logo key+Shift+N opens OneNote.
- [[windows-shortcuts]]: Windows' own documented Win+Alt shortcuts use B, D, H, K, Up, Down,
  Enter and the digits; neither Win+Alt+N nor Win+Shift+Alt+N is one of them.
- [[new-note-measurement]].

## Amendment 2026-12-20: Wayland
The consequence above that Wayland "shows as taken" was wrong. In global-hotkey 0.8.0 the Linux manager is X11 only and `register` answers `Ok` even where no X server can be reached; under XWayland the grab sees a key press only while an X11 program has the focus. Such a session now shows the state `unreliable` with its own sentence in the settings; see [[0035-linux-release]], decision 6.
