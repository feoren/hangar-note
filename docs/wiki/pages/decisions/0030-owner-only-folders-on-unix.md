---
title: "ADR 0030: Owner-only folders on Linux and macOS"
type: decision
status: accepted
superseded_by:
tags: [security, unix, hangar-drive, notes]
sources: []
created: 2026-12-06
updated: 2026-12-06
---

# ADR 0030: Owner-only folders on Linux and macOS

## Context
Hangar Drive backs up the notes folder only when no level of its path is writable by group or
others. Hangar Note already creates its folders with 0700 (`fsio::create_private_dir`), but the
webview's data folder is created by Tauri with `create_dir_all`, so under `umask 002` it is 0775,
and folders of earlier versions or of Hangar may be as open. Hangar made the same change for its
own folders (its commit 9f9c8df, `private_dir.rs`); Hangar Drive agreed that Hangar Note pulls
existing `com.feoren.hangar` and `notes` to 0700 as well.

## Options
1. **A Tauri plugin as in Hangar** (`private_dir::plugin`, registered after the single instance
   plugin). Works, but puts the logic in the app crate, and this app's notes root and data
   folder are only known after `access::resolve_root` and `access::resolve_data_dir` in the
   setup hook, so a plugin would have to resolve both, and the debug overrides, a second time.
2. **Only the own data folder**, leaving Hangar's folders to Hangar. Hangar pulls them to 0700
   only from its own next start, so a person who updates Hangar Note first keeps an open notes
   path until then.
3. **The own data folder and Hangar's existing folders, from the core crate, in the setup hook
   after both paths are resolved** (chosen): the logic is testable without Tauri, and the
   resolved paths carry the debug overrides.

## Decision
At start, in the setup hook before `windows::restore` (the configuration lists no window, so none
exists yet), `private_dirs::secure_start_dirs` of the core crate runs on Unix only:

- Hangar Note's own data folder `<local data>/com.feoren.hangar-note` is created with 0700 or
  pulled to 0700. The system's data folder above it is only created as the system would, never
  changed.
- Hangar's `com.feoren.hangar` and `notes` are pulled to 0700 when they exist. They are never
  created here; the writer lock creates the notes folder with 0700 as before.
- An existing folder is changed only through a handle opened with `O_NOFOLLOW | O_DIRECTORY` and
  judged again on that handle. Links, files and folders of another user are left as they are and
  logged; a level that is absent, skipped or fails ends the walk below it. No failure stops the
  start.
- A debug start with `HANGAR_NOTE_NOTES_ROOT` (a development root) changes none of Hangar's
  folders and not the overridden notes folder either: a mistaken value such as the home folder
  must never be set to 0700, and Hangar Drive checks only the real path. If `HANGAR_NOTE_DATA_DIR`
  is not set as well, `resolve_data_dir` yields the real data folder, which is then left alone
  too. Only a folder named by `HANGAR_NOTE_DATA_DIR` (test data, claimed before) is created and
  tightened.
- The process's effective uid (`geteuid`, as Hangar Drive) decides which folders are "the
  user's". Where a start finds a link by `ENOTDIR` (Linux, `O_DIRECTORY` with `O_NOFOLLOW`), the
  log still says "Link".

Windows is unchanged: the folders inherit the user profile's ACL.

## Consequences
- A person who shares a notes folder with a group on purpose (a link, a foreign owner) keeps it;
  Hangar Drive then refuses to back it up and the log says why.
- Hangar Drive also checks the system's data folder itself (`<local data>`, no write right for
  group or others). Hangar Note never changes that folder, so a group-writable
  `~/.local/share` still makes Hangar Drive refuse the notes path.
- Hangar writes the same folders; a mode of 0700 never blocks the owner's own programs.
- The logic is tested in `crates/hangar-note-core/src/private_dirs.rs` (Unix tests under
  `tests/.tmp/`); the plugin-free call sits in `src-tauri/src/lib.rs`.

## Evidence
Hangar's commit 9f9c8df and Hangar Drive's commit 4817ea8 (`roots/notes.rs`) read in full on
2026-12-06; Hangar Drive's check opens `<local data>`, `com.feoren.hangar` and `notes` without
following links and refuses a level with `mode & 0o022 != 0`. Tauri 2.12.7
`src/manager/webview.rs` (read 2026-12-06): on Linux and Windows a webview without its own data
folder gets `app_local_data_dir`, which is created with `create_dir_all` when missing.

The Unix tests were compiled for `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin` from
Windows, and the eleven tests of `private_dirs` ran on 2026-12-06 in WSL Ubuntu (kernel
6.18.58.1-microsoft-standard-WSL2, ext4 home folder, uid 1000, `umask 002`, cargo 1.100.0) with
`cargo test private_dirs`: 11 passed. In the same place, `open` of a link with
`O_NOFOLLOW | O_DIRECTORY` failed with `ENOTDIR` and with `O_NOFOLLOW` alone with `ELOOP`, which
is why `ENOTDIR` is checked again for a link. macOS is not run before CI.
