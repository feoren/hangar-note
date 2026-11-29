---
title: "ADR 0010: Hangar Note stays on Tauri 2"
type: decision
status: accepted
superseded_by:
tags: [ui, architecture, tauri, webview2, performance, native]
sources: ["[[native-ui-measurement]]", "[[native-sticky-finish-measurement]]"]
created: 2026-11-29
updated: 2026-11-29
---

# ADR 0010: Hangar Note stays on Tauri 2

Supersedes [[0007-native-windows-ui]] and [[0008-native-editor-on-richedit]]. Supersedes the
native window part of [[0009-native-sticky-window]]; its rules for writing `meta.json` and
`settings.json` stay valid (see Decision).

## Context
[[0007-native-windows-ui]] chose a native Windows interface in Rust (Win32, RichEdit, GDI and
DirectWrite) to replace the WebView2 windows, for memory: two windows of 0.2.0 used 386 MB working
set and 211 MB private bytes, almost all of it WebView2 ([[native-ui-measurement]]). Milestones
M0 to M1c of [[native-parity]] were built as the separate program `crates/hangar-note-win`, up to
a finished native sticky note at about 20 MB working set for one to ten notes
([[native-sticky-finish-measurement]]). The Tauri app stayed the shipped one and was not changed
in its looks during that time.

On 2026-11-29 the owner looked at the native sticky note and decided against it: it looks far
worse than the Tauri one, and Hangar Note is to stay a Rust and Tauri 2 app, not a fully native
one.

## Options

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| Go on with the native interface (M2 to M7) | an order of magnitude less memory | every control drawn by hand with GDI, and the result already looks worse than the WebView; weeks of work per milestone before the notes area exists |
| Native sticky notes beside the Tauri notes area | the many sticky notes are the heavy part | two interfaces to keep alike, and the native one is the one the owner rejected |
| Stay on Tauri 2 (chosen) | one interface, the one that looks right; all features stay; macOS and Linux remain reachable through Tauri | the WebView2 memory stays |

## Decision
Hangar Note stays a Tauri 2 app (Rust backend, React frontend), as the project profile already
names it. All functions of the Tauri app stay as they are.

- **The native program is removed:** `crates/hangar-note-win` with its spikes and check modes
  (`--probe`, `--probe-read-only`, `--measure`, the `dev-root` cargo feature).
- **The core crate keeps only what the Tauri app uses.** Gone are the ported window logic of
  `crates/hangar-note-core/src/ui/` except `ui::titles` (`APP_NAME`, `WINDOW_TITLE_CHARS`,
  `sticky_window_title`), the Drive sign of the native windows (`drive/sign.rs`) and the
  dependencies only they needed (`pulldown-cmark`, `regex-syntax`, `unicode-segmentation`).
  `crates/hangar-note-core` stays a crate of its own without Tauri.
- **The dictionaries stay in `i18n/<language>.json`.** `src/i18n.ts` imports them, and the core's
  `i18n.rs` reads them for the heading of a captured text (`capture.rs`), so that wording comes
  from one place. Its tests still check that every language has the English keys, no empty text
  and the same placeholders; plural forms and language detection are gone with the native windows.
- **Only the native app's core APIs go as well:** `MetaWrites::Refused` with `WhileReadOnly`,
  `MetaError::ReadOnly` and `MetaStore::allow_writes` (a store that writes nothing while read only
  and becomes writable at runtime), `SettingsStore::reload`, and the `stickyLineNumbers` field of
  `settings.json`, which only the native app wrote; the Tauri app keeps its sticky line numbers in
  the webview's storage (`src/stickyLineNumbers.ts`). `open_notes_with` becomes `open_notes` without
  the read-only choice.
- **What the native work brought to the core and the Tauri app uses stays valid**, from
  [[0009-native-sticky-window]] and the amendment of [[0005-shared-notes-folder]]:
  - read-only rules for `meta.json`: `MetaWrites` (`Allowed` while writable, `Deferred` while
    read only, chosen by `open_notes` from the writer gate), so a read-only start keeps writing
    its places and desktop flags and sets an unreadable file aside only on its first real write;
  - read, modify, write of `settings.json` and `meta.json` under `.settings.json.lock` and
    `.meta.json.lock` (`fsio::take_lock`), so no process writes back a stale copy over another
    one's change;
  - the refusal of a development root inside Hangar Note's own data folder (`access.rs`);
  - temporary names of at most 64 bytes of the target's name, U+2028 and U+2029 as title control
    characters;
  - the writer lock `notes/.writer.lock` and its read-only state.

## Consequences
- The memory use stays: about 386 MB working set and 211 MB private bytes for two windows with
  0.2.0 on Windows 11, one WebView2 per window ([[native-ui-measurement]]). An optimization later
  happens inside Tauri, not by leaving it.

  > [!question] Unverified
  > Conclusion, not measured: candidates are fewer live WebViews (closing or reusing windows
  > that are not shown) and one shared WebView2 environment for all windows.
- The measurements of the native spikes stay in the wiki as knowledge
  ([[native-ui-measurement]], [[native-demo-measurement]], [[native-editor-measurement]],
  [[native-sticky-measurement]], [[native-sticky-finish-measurement]]): they show what a native
  window costs on Windows, should the question come back.
- [[native-parity]] is kept as a record, no longer as a plan. The frontend tests (Vitest), the
  README screenshots of the browser harness and the npm toolchain stay.
- macOS and Linux remain planned through Tauri, as in the project profile.
- A `settings.json` that still carries `stickyLineNumbers` from the native app reads as before;
  the unknown field is ignored and dropped on the next write. The Tauri app's choice in the
  webview's storage is untouched.

## Evidence
- Owner decision of 2026-11-29 (this page).
- [[native-ui-measurement]] (raw: `raw/2026-11-28-native-ui-measurement.md`): the WebView2 memory
  that stays.
- [[native-sticky-finish-measurement]] (raw: `raw/2026-11-28-native-sticky-finish-measurement.md`):
  the state the native app reached.
- Code: `crates/hangar-note-core/src/ui/titles.rs`, `meta.rs`, `settings.rs`, `fsio.rs`,
  `access.rs`, `lib.rs` (`open_notes`), `i18n.rs`, `capture.rs`.
