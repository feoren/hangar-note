---
title: "ADR 0013: The Hangar family in Hangar Note"
type: decision
status: accepted
superseded_by:
tags: [family, hangar, hangar-drive, hangar-backup, install-json, settings, sidebar, logo, security]
sources: []
created: 2026-11-29
updated: 2026-12-18
---

# ADR 0013: The Hangar family in Hangar Note

## Context
The owner (2026-11-29): the project folders should carry Hangar's logo where that makes sense, and
every app of the Hangar family should present Hangar and Hangar Drive. Hangar and Hangar Drive
build the same pattern.

What already held: Hangar Drive's logo is bundled in `src/assets/hangar-drive/` with a NOTICE and
drawn inline from its shapes; `drive::discovery` reads Hangar Drive's `install.json` for the sync
(contract "drive-local 1", [[0006-sync-through-hangar-drive]], whose list of what Hangar Note never
does said it never runs Drive's `exe`); Hangar finds Hangar Note through Hangar Note's own
`install.json` ([[0002-hangar-notes-takeover]], [[local-channel]]).

Where the sisters stand on `install.json` (2026-11-29):

- **Hangar** writes no `install.json` of its own today; it only reads Hangar Note's (Hangar's
  repository, `src-tauri/src/hangar_note.rs`). Hangar confirmed the format of this ADR:
  `<data_local_dir>/com.feoren.hangar/install.json` with `{"version": 1, "exe": "<current exe>"}`,
  written at start atomically (temporary file and rename) and only when its content changed, by
  release builds only (development and preview runs overwrite nothing). The file stays after an
  uninstall, which is why Hangar Note checks that `exe` exists. The writing is being built and
  comes with Hangar's next release; it is not shipped. Hangar shows Hangar Note and Hangar Drive in
  a family row of its own.
- **Hangar Drive** specifies `install.json` in its ADR 0003 ("drive-local 1"), but no code writes
  it yet; Hangar Drive is building release builds that write it on every start, in the format of
  that ADR. Hangar Drive itself recognizes Hangar through the registry.

> [!warning] Contradiction
> Hangar Drive's ADR 0003 says "Hangar Note never runs `exe`." This ADR lets Hangar Note run it,
> on the person's click in the settings only.
> - Hangar Drive's position (2026-11-29): no contradiction in substance to a start on click
>   without arguments, without a shell, detached, with stdio on null and Hangar Note's debug
>   variables removed, as long as the sync never starts Drive. Their ADR 0003 is an open draft of
>   Hangar Drive's owner, and the sentence is put to that owner for a decision: **pending with
>   Hangar Drive's owner**.
> - Hangar Note's position: the sync never starts Drive ([[0006-sync-through-hangar-drive]],
>   amended 2026-11-29); only the family row does, so the person can open an app they installed.

## Options

| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| Where Hangar's logo shows | beside the heading "Project folders" | the folders are Hangar's projects; one small mark, once | not on the level tab |
| | also as the "Project" level tab's mark | seen on every start | a colored tile among three line icons; louder, and the tab's tooltip already names Hangar |
| How "installed" is known | the sister's own `install.json` with an existing program | the same on every platform, written by the app itself | works only once the sisters write it |
| | registry, Start menu or program folders | works with today's builds | guessing, per platform, and wrong after a move |
| How a page opens | `ShellExecuteW` (Windows), `open` (macOS), `xdg-open` (Linux) with a fixed address | no new crate; Hangar does the same | Windows code of our own (one call and COM) |
| | tauri-plugin-opener | one call on every platform | a new plugin for two fixed addresses |
| A second click within a moment | a quiet no-op | a double click starts once, nothing to read | a real second wish inside a second is dropped |
| | a fixed error code | the window knows | a sentence for something that is not a problem |

## Decision

**Where.** Hangar's app icon (`src/assets/hangar/hangar.svg`, unchanged shapes and colors, MIT,
same owner, NOTICE beside it) stands at 14 px after the sidebar's heading "Project folders", as an
image named "From Hangar" (i18n `nav.fromHangar`), with the same name as its tooltip. The list is
still named by the heading's text alone. The level tabs keep their line icons. One component
(`src/FamilyLogo.tsx`) draws every sister's logo, Hangar Drive's sign included.

**Settings.** The last section, "Hangar family", has one row per sister app: logo (32 px), name,
one sentence, exactly one button. The button reads "Open" when the app is installed, otherwise
"Learn more". Whether an app is installed is asked when the settings open and whenever the window
gets the focus back. A failure is one calm sentence under its row (codes below); after
`not-installed` the row turns into "Learn more". Until the sisters write `install.json` (Hangar:
with its next release), both rows read "Learn more"; "Open" appears only then.

**Detection** (`crates/hangar-note-core/src/family.rs`). For Hangar (`com.feoren.hangar`) and
Hangar Drive (`com.feoren.hangar-drive`) Hangar Note reads
`<dirs::data_local_dir()>/<identifier>/install.json`:

```json
{ "version": 1, "exe": "C:\\Users\\someone\\AppData\\Local\\Hangar\\hangar.exe" }
```

- The file is a regular file, no link (opened without following one), of at most 16 KiB (the
  limit `drive::discovery` uses for the same file); a larger one is not read.
- It parses, `version` is exactly 1, and `exe` is an absolute path whose file name is `hangar.exe`
  or `hangar-drive.exe` (the sisters' Cargo package names), compared without case on Windows. On
  macOS and Linux the name is `hangar` or `hangar-drive`, compared exactly. Amendment
  2026-11-29: on Linux either sister may also name its AppImage (both write `$APPIMAGE` there),
  any file name ending in `.AppImage` (exactly that case, with something before it), which must
  then also be an executable regular file; a `.deb` or `.rpm` install keeps exactly `hangar` or
  `hangar-drive` (`family::names_program`, tests `on_linux_an_appimage_is_a_sisters_program` and,
  on Linux only, `an_appimage_is_installed_only_when_executable`).
- On Windows `exe` starts with a drive letter (`C:\`, `\\?\C:\`): a share (`\\server\share`,
  `\\?\UNC\...`), the device namespace (`\\.\`) and every other prefix are refused, by an
  allowlist (`access::on_local_disk`). A drive letter mapped to a share, which the text does not
  show, is refused by its drive type (`access::on_network_drive`, as for `HANGAR_NOTE_NOTES_ROOT`).
- `exe` is a regular file, looked at with `symlink_metadata` without following a link; on Windows
  any reparse point is refused (`fsio::is_regular_file`).
- Unknown fields are ignored (Hangar Drive's file also carries `contracts` and `appVersion`).
- Anything else means "not installed". No registry, no search in program folders, no guess.
- Hangar Drive's folder is the one `drive::discovery` reads for the sync: one identifier, one file
  name, one size limit. The sync asks which contracts Drive serves, this asks whether its program
  is there.

**Commands** (hub only, capability `hub.json`):

- `family_apps` answers `[{ "app": "hangar", "installed": bool }, { "app": "hangar-drive", ... }]`
  and nothing else, never a path.
- `open_family_app(app)` takes the strict enum `"hangar" | "hangar-drive"`. It checks the
  installation again right before, then starts `exe` as an argv array without arguments and
  without a shell, in the program's folder, with stdin, stdout and stderr on null, without Hangar
  Note's own debug variables (`HANGAR_NOTE_NOTES_ROOT`, `HANGAR_NOTE_DATA_DIR`), detached: on
  Windows `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB` (no console
  window, out of a job Hangar Note runs in), and when that start is refused with access denied
  once more without `CREATE_BREAKAWAY_FROM_JOB` (`family::with_breakaway`); on Unix its own
  process group with a thread that reaps it.
- `open_family_page(app)` opens the app's product page in the default browser. The backend holds
  the only list of allowed addresses, and `desktop::open_web_page` refuses any other:
  - Hangar: `https://hangar.feoren.com/`
  - Hangar Drive: `https://hangar.feoren.com/products/drive`
  - (Hangar Note's own page, for the sisters: `https://hangar.feoren.com/products/note`.)
  On Windows the call runs `CoInitializeEx(NULL, COINIT_APARTMENTTHREADED |
  COINIT_DISABLE_OLE1DDE)` first and `CoUninitialize` after it, the latter only when the former
  answered `S_OK` or `S_FALSE` (`desktop::ComApartment`).
- Both start and page go through one gate (`family::FamilyGate`): at most one call per app within
  `family::MIN_PAUSE` (1 s). A call inside the pause is a quiet no-op that answers success, since
  the first one is already on its way; a refused call does not move the pause on.
- Fixed error codes: `not-installed`, `start-failed`, `page-failed`; the window shows one sentence
  per code (`error.notInstalled`, `error.startFailed`, `error.pageFailed`).

## Consequences
- The sync never starts Drive ([[0006-sync-through-hangar-drive]], amended 2026-11-29); only the
  family row does, on the person's click. The line of Hangar Drive's ADR 0003 that says otherwise
  is pending with Hangar Drive's owner (see the contradiction above).
- `install.json` is information, never a permission: any program of the same user can write it.
  Only a program on a local drive with the app's own file name starts, without arguments, so the
  file can never make Hangar Note pass options, start another tool by name or load a program from
  a share. A program placed under that name by another program of the same user would start; that
  user can run it directly anyway.
- Started from a terminal of Hangar, Hangar Note runs inside that session's job, which ends every
  process in it when it closes (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`; Hangar's repository,
  `src-tauri/src/proctree.rs`, some of those jobs allow breakaway). A sister started from there
  leaves the job where the job allows it; where it does not, it starts inside the job and ends
  with it, as Hangar Note itself does.
- Until a sister writes `install.json`, its row shows "Learn more"; nothing breaks.
- The window never learns a path, and it can name only the two apps.
- `windows-sys` in the core gains the features `Win32_UI_Shell`, `Win32_UI_WindowsAndMessaging`
  and `Win32_System_Com` (bindings only) for `ShellExecuteW` and COM.

> [!question] Unverified
> - The program names on macOS and Linux (`hangar`, `hangar-drive`) follow the Windows names
>   without the extension; they are to be confirmed once the sisters write `install.json` there.
> - That `CreateProcess` fails with access denied when the job forbids breakaway: Microsoft's
>   page on the flag only says the job must set `JOB_OBJECT_LIMIT_BREAKAWAY_OK`. The retry covers
>   exactly that error; any other error is the answer.

## Addendum 2026-11-29: no programs from synced folders, a fresh environment
Raised by Hangar Drive and agreed for all three apps:
- **No sister from a sync root.** A folder Hangar Drive syncs can be changed from another
  computer, so a program there is never started. `sync_root::in_sync_root` resolves the program's
  path (`canonicalize`), then looks at its folder and every folder above it up to the drive's
  root; one that holds a *folder* (or a link) named `.hangar-drive` is a sync root, a file of that
  name is not. Whatever cannot be checked counts as a sync root. Such a sister counts as not
  installed (`family::installed_program`), so its row shows "Learn more".
- **Our own `install.json` is not written from a sync root** either (`install::write` answers
  `InSyncRoot` and leaves an older file as it is), since Hangar would start what it names. This
  includes a debug build in a synced checkout ([[local-channel]]). An older file is not deleted
  either: a debug start without its own data folder shares the installed app's, and deleting
  would remove the installed app's entry.
- **A fresh environment for the sister.** It starts with the person's own environment, not Hangar
  Note's (which may carry a terminal's or debugger's variables, Hangar Note's debug variables or a
  token): on Windows a block from `CreateEnvironmentBlock(token, FALSE)` of the own process's
  token (`OpenProcessToken`, `DestroyEnvironmentBlock` afterwards) replaces the inherited one
  (`env_clear`); entries with a leading `=` (the per-drive folders `=C:=C:\`) are left out
  (`parse_environment_block`). Should Windows refuse, the inherited one without every
  `HANGAR_NOTE_…` variable (`own_variables`) is used. Unix has no such call: there only the variables of a desktop
  session are kept (`HOME`, `USER`, `LOGNAME`, `SHELL`, `PATH`, `LANG`, `LANGUAGE`, `LC_*`, `TZ`,
  `TMPDIR`, `DISPLAY`, `WAYLAND_DISPLAY`, `XAUTHORITY`, `XDG_*`, `DBUS_SESSION_BUS_ADDRESS`).
- Tests: `sync_root.rs` (marker folder above, in the own folder and at the top, a marker file,
  an unresolvable path, `..` and a folder link), `family.rs`
  (`a_program_in_a_sync_root_counts_as_not_installed`, `a_sister_starts_with_a_fresh_environment`
  with a marker variable set in the test process that does not arrive,
  `on_unix_only_the_sessions_variables_are_kept`), `install.rs`
  (`a_program_in_a_sync_root_is_not_named`). Test folders lie in a synced checkout here, so each
  `test_support::TempDir` stops the walk of its test thread at its own folder.

> [!question] Unverified
> That `CreateEnvironmentBlock` with `bInherit` false yields the user's variables from the profile
> and the registry (Microsoft Learn, "CreateEnvironmentBlock") is checked here only by the test on
> this machine (`SystemRoot`, `Path`, `USERPROFILE` present, the marker absent).

## Addendum 2026-12-18: Hangar Backup joins the family
The owner asked for Hangar Backup everywhere the family is shown. The settings list it third, with
its logo (`src/assets/hangar-backup/`, same owner, NOTICE beside it), name and one sentence.

- **The logos are not MIT.** Hangar's and Hangar Backup's `TRADEMARKS.md` keep name and logo with
  the project; MIT covers only the code. This corrects the "MIT" the decision above gives for
  Hangar's icon. Both are shown unchanged, to name the app, and the NOTICE files say so.
- **Only "Learn more".** Hangar Backup is managed in its server's web interface, whose address
  Hangar Note does not know; on the computer there is only a background agent and an icon beside
  the clock with a small status window. It has no release and writes no `install.json` (its
  repository, read 2026-12-18), so Hangar Note cannot tell whether it is installed. So
  `FamilyApp::HangarBackup` has no data folder and no program name (`program_name` answers
  `Option`): nothing on disk can make it count as installed, and `open_family_app` always answers `not-installed` for it.
- **Page:** `https://hangar.feoren.com/products/backup`, added to the fixed list.
- Should Hangar Note open that status window one day, Hangar Backup needs its
  `install.json` in the format above, a data folder and a program name here, and a security review.
- Tests: `hangar_backup_never_counts_as_installed` in `family.rs`, the third row in
  `src/family.test.ts` and `src/NotesArea.test.tsx`.

## Evidence
- `crates/hangar-note-core/src/family.rs`: tests for the enum's words, the folders, the program
  name rule, `install.json` (version, absolute path, unknown fields, wrong app), local drives only
  (shares, `\\?\UNC`, `\\.\`, `\\?\GLOBALROOT` and drive-relative paths refused), a missing,
  removed or linked program, the size limit, the views, the start's argv, folder and environment,
  the retry without breakaway, the gate, and a real start of a small system program copied under
  Hangar's program name.
- `crates/hangar-note-core/src/desktop.rs`: any address outside the list is refused before
  anything starts; COM is entered and left in pairs and left alone on a thread already in the
  multithreaded apartment.
- `src/family.test.ts`, `src/NotesArea.test.tsx` ("the Hangar family in the settings", the sidebar
  logo): the buttons, the calls, the calm sentence, the logo's name.
- Microsoft Learn, "ShellExecuteW function", Remarks (read 2026-11-29): COM should be initialized
  before `ShellExecute`, as `CoInitializeEx(NULL, COINIT_APARTMENTTHREADED |
  COINIT_DISABLE_OLE1DDE)`, since it may delegate to shell extensions activated through COM.
- Microsoft Learn, "Process Creation Flags" (read 2026-11-29): with `CREATE_BREAKAWAY_FROM_JOB` a
  child of a process in a job is not associated with the job; the job must set
  `JOB_OBJECT_LIMIT_BREAKAWAY_OK`; without a job the flag has no effect.
- Hangar's repository, `src-tauri/src/hangar_note.rs` (reads Hangar Note's `install.json`, writes
  none of its own as of 2026-11-29), `src-tauri/src/proctree.rs` (session jobs with
  `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, some with `JOB_OBJECT_LIMIT_BREAKAWAY_OK`) and
  `src-tauri/Cargo.toml` (package `hangar`); Hangar's answer of 2026-11-29 confirming the format.
- Hangar Drive's repository, ADR 0003 "Local app contract drive-local 1" (`install.json`, "Hangar
  Note never runs `exe`") and `src-tauri/Cargo.toml` (package `hangar-drive`); Hangar Drive's
  answer of 2026-11-29.
