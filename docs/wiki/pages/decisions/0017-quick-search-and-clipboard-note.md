---
title: "ADR 0017: Quick search and a note from the clipboard"
type: decision
status: accepted
superseded_by:
tags: [global-shortcut, search, clipboard, windows, webview2, memory, capabilities, i18n]
sources: ["[[windows-shortcuts]]", "[[webview2-memory-measurement]]", "[[webview2-memory-code-reading]]", "[[new-note-measurement]]"]
created: 2026-11-29
updated: 2026-12-22
---

# ADR 0017: Quick search and a note from the clipboard

## Context
The owner ordered two functions on 2026-11-29 ("bau alles ein"):

1. **Quick search for the whole system:** a key combination opens a small search field over every
   program; type, Enter, the note is open, like Windows' search but for notes. A small frameless
   window always on top, centered on the screen of the pointer or the active window; Escape or
   the focus elsewhere closes it; arrows choose, Enter opens the note in the notes area or brings
   its sticky note to the front; hits of every level with title, level and excerpt; an empty field
   shows the notes changed last. The window is not to be kept alive if that costs much memory
   ([[0010-stay-on-tauri]]). Its capability allows searching and opening only.
2. **A note from the clipboard:** a key combination turns the copied text into a new note at once,
   with source and time, sparing opening, pasting and naming. Never the marked text of another
   program (that would mean sending Ctrl+C into it); only text from the clipboard, at most 1 MiB
   as a capture; the source is the program in front, never a window title; into General like a
   capture without a folder, through the capture's own path; quiet feedback; nothing for an empty
   or non-text clipboard.

Both combinations are a fixed choice plus "off", as in [[0012-one-click-note]].

## Options

| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| Search window's life | built hidden at the start, shown on the key, memory target low while hidden | opens at once | one more live WebView for good; in a tray only app it keeps the whole WebView2 block alive: tray only fell from 404.3 MB working set and 213.9 MB private bytes to 37.4 MB and 6.8 MB once no WebView was left ([[webview2-memory-measurement]]) |
| | built on the key, destroyed when it closes (chosen) | costs nothing while closed | each opening builds a WebView; from tray only WebView2 starts first |
| | kept hidden for a while after closing | a second search right after is quick | a timer and a phase more; the memory question comes back for that while |
| Search default | Win+Alt+Space | Spotlight's feel | PowerToys' Command Palette opens with it (see Evidence) |
| | Win+Alt+F (chosen) | F for find; not one of Windows' documented Win+Alt keys (B, D, H, K, Up, Down, Enter, digits, [[windows-shortcuts]]) nor of the Game Bar (G, R, T, PrtScn) | Cmd+Option+F on macOS is "find and replace" in many apps |
| Clipboard default | Win+Alt+V (chosen) | V for paste, beside Windows' Win+V clipboard history | on macOS Cmd+Option+V is Finder's "move here" |
| | Win+Alt+C | C for copy | reads as "copy", while the key makes a note |
| Reading the clipboard | tauri-plugin-clipboard-manager 2.5, already in the build (arboard, clipboard-win) (chosen) | no new crate; text only (`CF_UNICODETEXT`) | reads the whole text before the 1 MiB check |
| | `windows-sys` `OpenClipboard` and `GetClipboardData` ourselves | size known before reading | per-platform code of our own, a lock to retry |
| Feedback for a note made | open its sticky note with the focus | the note at hand | takes the keyboard away from where the person types; leaves a sticky note per clip |
| | a Windows notification (tauri-plugin-notification) | familiar | a new dependency (notify-rust, zbus on Linux), unpackaged toasts need a registered AppUserModelID |
| | the sticky note peeks: shown without the focus for 5 s, then back into the list unless touched (chosen) | the person sees the note was made and keeps typing; nothing stays behind | a timer per note; the window's place in the Z order unverified |
| Feedback for nothing to make | the system's asterisk sound (`MessageBeep`) (chosen) | no window, no focus; follows the person's sound settings | silent where sounds are off |
| | open the notes area with a hint | says why | takes the focus over a non-event |

## Decision

### Key combinations (`hotkey.rs`, `shortcut.rs`)
- Two choices more, each strict for its own command and lenient in `settings.json` like
  `newNoteShortcut` ([[0012-one-click-note]], `hotkey::tolerant_choice`):
  `quickSearchShortcut` `win-alt-f` (default), `win-shift-alt-f`, `off`;
  `clipboardNoteShortcut` `win-alt-v` (default), `win-shift-alt-v`, `off`. Both are on by
  default: the owner ordered them, and neither key is Windows' own. Every choice holds the
  Windows key and none Ctrl, so none is AltGr; no two actions share a key (tested).
- Commands `set_quick_search_shortcut` and `set_clipboard_note_shortcut` (notes area only) store,
  register and answer `{ choice, state }`; `get_settings` adds `quickSearchShortcutState` and
  `clipboardNoteShortcutState`. A combination the system refuses shows "Another program already
  uses this combination. Choose another one." as for the new note.
- `shortcut.rs` registers each combination with its own handler (`on_shortcut`) keyed by
  `GlobalAction`, instead of the plugin's one handler for all; the new note behaves as before.
- Settings page: one `GlobalShortcutField` for all three; the keyboard shortcuts dialog lists all
  three right after "New note", "Off" or "taken" as a state, never as a key to press.

### Quick search
- **Window:** label `search`, 640 x 440 logical px, frameless, not resizable, always on top, not
  in the taskbar, built hidden and shown once its first rows have rendered (`window_ready`),
  focused. Placed centered across the work area of the monitor under the pointer, a third of the
  free height from the top (`quick_search::place`), else the primary monitor, else centered. The
  pointer stands for "the active window": the window in front is no longer known reliably once
  the key arrived, and the pointer is where the person works in nearly every case.
- **Life (`ui::quick_search::SearchLife`):** `Closed` or `Open { used }`. The key toggles: closed,
  it builds the window; open, it closes it. Presses within 250 ms are one. Escape
  (`close_search`), the focus elsewhere (`WindowEvent::Focused(false)`, which tauri-runtime-wry
  2.12.5 derives from WebView2's `LostFocus` on Windows) and an opened note destroy the window;
  `Destroyed` sets `Closed`.
- **Memory:** built on demand and destroyed, never kept hidden. Kept, the window would keep
  WebView2 running in a tray only app: the measured difference between tray only with and without
  a live WebView was 366.9 MB working set and 207.1 MB private bytes (debug builds,
  [[webview2-memory-measurement]]); beside open windows it would still cost its own renderer,
  measured at about 74 MB working set and 33 MB private bytes per window, of which a hidden
  window with the memory target low saves only a part. Building it costs time instead: a new
  sticky note took 518 ms from the command to a writable window with the app running
  ([[new-note-measurement]]), which bounds a search window's start with WebView2 running.
  > [!question] Unverified
  > The opening time of the search window itself, and from tray only where WebView2 starts first,
  > was not measured (no app started in this work). Should it feel slow, the middle option above
  > (kept hidden for a short while after closing) is the next step.
- **Rows (`quick_search::QuickHit`):** `folderKey`, `id`, `title`, `project` (the last part of
  the folder, at most 80 characters, `null` for private), `excerpt`, `updatedAt`, `color`,
  `onDesktop`; named one by one, no path, no category, no pin. A text searches every scope through
  the store's own search (title hits first, then newest), an empty field lists the notes changed
  last (indexes and file times, only the shown notes read); at most 8 rows. The team level has no
  notes in this app ([[0002-hangar-notes-takeover]]), so "every level" is Private and the
  projects. The frontend keeps only known fields of a row (`parseQuickHits`).
- **Opening (`open_search_hit`):** the folder key must be a key in its normal form, the ID is
  normalized, the scope known and the note there (`quick_search::target`); then each window opens
  one note at most (`SearchLife::take_open`, the speed limit for a way that brings windows to the
  front). A note on the desktop comes to the front as its sticky note (`open_sticky`), any other
  opens in the notes area through `HubRequest::OpenNote`, the capture's way, which saves the open
  note before it switches. The search closes afterwards.
- **Capability `search.json`:** `search_settings` (language, theme, look; nothing else of the
  settings), `quick_search`, `open_search_hit`, `close_search`, `window_ready`. No event, window,
  clipboard or other permission. Each command answers this window only (`search_only`). The
  window has a root of its own (`SearchRoot`) and never calls `get_settings`.
- **Keys:** Up and Down choose (wrapping), Enter opens, Escape closes, plain keys only
  (`matchSearchKey` in `src/shortcuts.ts`); a click opens; the field keeps the focus on a click.
  Typing searches 120 ms after the last key, and only the answer to the newest text is shown.

### A note from the clipboard
- **Press (`src-tauri/src/clip_note.rs`):** at most one per second (`ClipGate`). The program in
  front is named right away on the key's thread; the rest runs on a thread of its own.
- **Program name (`foreground.rs`):** `GetForegroundWindow`, `GetWindowThreadProcessId`,
  `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)`, `QueryFullProcessImageNameW`, then
  `FileDescription` of the program's version resource (first listed translation, else 0409 with
  code page 04B0 or 04E4), else the file stem; each by the rule of a title
  (`capture::validate_source`); never the window title. No name (another platform, a process that
  cannot be opened): the heading names "Clipboard" in the app's language (`notes.clipboardSource`),
  never "Private", which would read as if the text came from there. The version block is held as
  `u32` words (`size.div_ceil(4)`, aligned for every value) and read from a byte copy by offset:
  the address `VerQueryValueW` answers is only compared with the block's start, every value is cut
  from the copy within its end (`slice_at`) and decoded as UTF-16 little endian (`utf16_text`), so
  no slice is ever built from the returned pointer (security review N1).
- **A private clipboard (security review N2):** before the text is read, the clipboard's privacy
  marks are looked at (`clip_note::clipboard_privacy`, `ClipPrivacy`):
  `ExcludeClipboardContentFromMonitorProcessing` present, or `CanIncludeInClipboardHistory` with
  the DWORD 0, means a password manager or another program marked it as private: no note, the
  quiet sound, only the code `Excluded` in the log, and the text is never read (`judge` takes the
  marks and calls the reading only for an open clipboard). The formats are registered with
  `RegisterClipboardFormatW` and asked with `IsClipboardFormatAvailable`; only for the DWORD is the
  clipboard opened (`OpenClipboard`, `GetClipboardData`, `GlobalLock`, closed on every way out).
  A clipboard that cannot be opened, or a mark that cannot be read, counts as unreadable and makes
  nothing either. Elsewhere than on Windows there are no such marks to honor.
  > [!question] Unverified
  > The meaning of both formats is taken from Microsoft's documentation of clipboard formats for
  > Windows' clipboard history and cloud clipboard as known before this work, not fetched and
  > filed here; which password managers set them was not checked.

  The gap between the look at the marks and the reading is closed by the clipboard's sequence
  number (`GetClipboardSequenceNumber`), read before the marks and after the text
  (`clip_note::unchanged`): when it differs, another program replaced the clipboard meanwhile, and
  nothing is made (`ClipRefusal::Changed`, the quiet sound). A code of its own rather than
  `Excluded`: the clipboard was not marked as private, it changed, and the log should say which.
  Elsewhere than on Windows there is no sequence number and no mark, so it counts as unchanged.
- **Text (`clip_note::judge`):** read through the clipboard plugin on the Rust side; any failure
  to read (an image, files, nothing, a clipboard held open) is "no text", and the plugin's
  message is not logged. Blank text, or more than 1 MiB (`cli::MAX_CAPTURE_BYTES`), makes no
  note. Read only makes no note either. The text itself is never logged.
- **Note (`clip_note::clipboard_note`):** `capture_note` without a folder: General, the capture's
  heading "Aus {source}, {time}" with the program's name escaped, the title from that first
  line, auto titled, the color of new notes, the local time; on disk before anything shows.
- **Feedback:** the new note peeks (`ui::peek::Peeks`, `windows::peek_sticky`): its sticky window
  is built with `focused(false)` and shown with `ShowWindow(SW_SHOWNOACTIVATE)`, so the person
  keeps typing where they were; after 5 s it goes back into the list through `return_sticky`
  (asked to save first, as "Back into the list"), unless it got the focus meanwhile
  (`Focused(true)` ends the peek and it stays as any sticky note) or went otherwise. Nothing to
  make, read only, or a failed write plays `MessageBeep(MB_ICONASTERISK)` and makes nothing.

- **Excerpts as plain text:** the store's excerpt is one line with the Markdown still in it
  (`# Deploy steps 1. \`pnpm build\` ...`). `plainExcerpt` in `src/noteText.ts` drops headings,
  list and task marks, quotes and emphasis wherever they stand, reads `[[Link]]` as `Link`, drops
  a leading repeated title and keeps the ellipses; the search window and the notes area's search
  hits both use it. A number goes only with a task box (`1. [ ]`): in one line a list number and
  a date ("am 3. Dezember") read alike, and a lost date is worse than a kept list number.

### Texts
Twelve languages for the settings fields and hints, the keys dialog, the search window
(`search.*`), `key.escape` and `notes.clipboardSource`; two changelog entries for 0.4.0.

## Consequences
- Two more key combinations are taken system wide while the app runs, by default Win+Alt+F and
  Win+Alt+V. A person who uses either elsewhere switches it off or to the Shift variant; a taken
  one says so calmly.
- An older build that writes `settings.json` drops both fields; the defaults apply again.
- On macOS Cmd+Option+F and Cmd+Option+V would be swallowed in every app (find and replace,
  Finder's move). macOS is planned, not shipped; the defaults there need a look before a macOS
  release. On Linux global-hotkey 0.8 grabs on X11 only; on Wayland the states read "taken".
- The search window opens only after WebView2 has built it; from tray only that includes starting
  WebView2.
- Known: the clipboard plugin reads the whole text before the 1 MiB check, so a huge clipboard is
  held in memory once before it is refused. That is a short peak only; nothing is written, and
  the gate lets one press through per second.
- Known: should Windows' foreground lock keep the search window from getting the focus, it gets
  no `LostFocus` either and stays on top until the key is pressed again (or Escape after a click
  into it). Part of the hand check below.
- The new dependency is none; the core's `windows-sys` gains the binding features
  `Win32_System_Diagnostics_Debug` (`MessageBeep`), `Win32_System_DataExchange` and
  `Win32_System_Memory` (the clipboard's privacy marks).
- Hand checks after building (no app, no global key and no clipboard were used in this work):
  - Win+Alt+F in another program: the window on the monitor of the pointer, the cursor in the
    field, the notes changed last; typing, arrows, Enter on a private note (the notes area with
    it open), Enter on a note on the desktop (its sticky note in front), Escape, a click into
    another program (closes), the key twice (opens, closes).
  - Win+Alt+V with text copied in Notepad and in a browser: the heading names the program, the
    sticky note shows without taking the focus (typing goes on in Notepad), goes back into the
    list after five seconds; clicked meanwhile, it stays. With an image or files copied, and with
    an empty clipboard: no note, the system sound. A password copied from a password manager
    that marks the clipboard: no note, the system sound.
  - Whether the search window gets the focus from the key in every case; if not, it stays on top
    until the key is pressed again.
  - The settings: all three fields, a taken one (OneNote's Win+Alt+N, or PowerToys with a
    remapped Win+Alt+F), "Off".
  > [!question] Unverified
  > That a window shown with `SW_SHOWNOACTIVATE` over a program that has the focus stands above
  > it in the Z order (not behind), and that the `WM_HOTKEY` of the search key lets the app take
  > the foreground for the search window, were not observed. tao's `set_focus` falls back to an
  > Alt press as for a new note ([[0012-one-click-note]], "Focus").

## Evidence
- tauri-runtime-wry 2.12.5 `lib.rs` (`WindowEventWrapper::map_from_tao`,
  `add_focus_change_listeners`): on Windows `WindowEvent::Focused` comes from WebView2's
  `GotFocus` and `LostFocus`, a lost focus only after a gained one.
- tao 0.37.3 `platform_impl/windows/window_state.rs`: `SW_SHOWNOACTIVATE` only for a window
  created visible with `focused(false)`; `window.rs` clears that marker after creation, so a
  window built hidden is shown without the focus through `ShowWindow` directly.
- tauri-plugin-global-shortcut 2.4.1 `lib.rs`: `on_shortcut` keeps a handler per shortcut,
  `unregister` removes it; registering runs on the main thread.
- tauri 2.12.7 `app.rs`: `AppHandle::cursor_position`, `AppHandle::monitor_from_point`.
- windows-sys 0.61.2: `GetFileVersionInfoSizeW`, `GetFileVersionInfoW`, `VerQueryValueW` in
  `Win32_Storage_FileSystem`; `MessageBeep` in `Win32_System_Diagnostics_Debug`;
  `RegisterClipboardFormatW`, `IsClipboardFormatAvailable`, `OpenClipboard`, `GetClipboardData`,
  `CloseClipboard` in `Win32_System_DataExchange`; `GlobalLock`, `GlobalSize`, `GlobalUnlock` in
  `Win32_System_Memory`.
- Microsoft Learn, "PowerToys Command Palette" overview (retrieved 2026-11-29): the default
  activation is Win+Alt+Space. Microsoft Support, "Keyboard shortcuts for Xbox Game Bar"
  (retrieved 2026-11-29, by search): Win+Alt+R, Win+Alt+G and Win+Alt+PrtScn; Win+Alt+T from a
  secondary source. Both not filed under `raw/` yet.
- [[windows-shortcuts]], [[webview2-memory-measurement]], [[webview2-memory-code-reading]],
  [[new-note-measurement]].
- Code: `crates/hangar-note-core/src/quick_search.rs`, `clip_note.rs`, `foreground.rs`,
  `ui/quick_search.rs`, `ui/peek.rs`, `hotkey.rs`, `settings.rs`, `desktop.rs`;
  `src-tauri/src/shortcut.rs`, `clip_note.rs`, `windows.rs`, `commands.rs`,
  `src-tauri/capabilities/search.json`; `src/SearchWindow.tsx`, `src/quickSearch.ts`,
  `src/shortcuts.ts`, `src/NotesSettings.tsx`, `src/KeysDialog.tsx`; the check scene `search` of
  `tools/readme-shots` (`--scene search --out <dir under tests/.tmp>`).

## Addendum 2026-12-22: the empty field never waits for a scope lock (0.9.0)

The notes changed last used to read each shown note through `NotesStore::read_note`, which syncs
the scope with its files first. A scope with a file its index did not know (a sync writing into
the folder) then wanted to save, took the scope lock and, while another program held it, waited
up to `SCOPE_LOCK_WAIT` (2 s) per row, under the store's own guard: up to 16 s for 8 rows, and
saving a note waited as long. Measured in the test below before the fix: 8.0 s for 4 rows.

Now `quick_search::recent` reads through `NotesStore::recent_texts`, as the text search reads
(`search_where`): the indexes as they were last written, the files outside every lock and within
the search's byte budget. Nothing is synced or written, so a file the index does not know is not
listed until the notes area adopts it; the list is the last known index. Filters without a text
take the same way (`has:tasks` alone already read through `scan_texts_until`).

Evidence: `quick_search::tests::the_notes_changed_last_never_wait_for_a_scope_lock` (a foreign
scope lock held on two scopes with stray files; an empty field, a blank one, `color:` and `in:`
answer within 0.5 s, show only indexed notes, and both `folder.json` stay byte for byte).
