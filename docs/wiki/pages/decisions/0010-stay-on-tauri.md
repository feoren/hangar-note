---
title: "ADR 0010: Hangar Note stays on Tauri 2"
type: decision
status: accepted
superseded_by:
tags: [ui, architecture, tauri, webview2, performance, native]
sources: ["[[native-ui-measurement]]", "[[native-sticky-finish-measurement]]", "[[webview2-memory-code-reading]]", "[[webview2-memory-measurement]]"]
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
- [[webview2-memory-measurement]] (raw: `raw/2026-11-29-webview2-memory-measurement.md`): the
  memory saved by the addendum, debug builds.
- Code: `crates/hangar-note-core/src/ui/titles.rs`, `meta.rs`, `settings.rs`, `fsio.rs`,
  `access.rs`, `lib.rs` (`open_notes`), `i18n.rs`, `capture.rs`.

## Addendum 2026-11-29: less WebView2 memory inside Tauri
The candidates named under Consequences were checked in the code of tauri 2.12.7, wry 0.57.4 and
webview2-com 0.39.1 ([[webview2-memory-code-reading]]). The shared environment already exists;
the other levers are built, without changing the looks or any function:

- **The hidden notes area closes for real.** Closing "All notes" hides it as before. Hidden for
  five minutes, it is asked to save (`note-flush-requested`, as "Back into the list" asks a
  sticky note) and its window is destroyed only on `saved` or when no window answers the ask;
  on `not saved` or no answer it stays hidden and asks again after the next five minutes. Shown
  again before, the wait ends. All waits run on one thread (`HubTimer`): a new hiding replaces
  the pending wait, and showing leaves it to fire into nothing (its token is no longer due; a
  cancel outside the cycle's lock could drop the wait of a hiding in between). A request for
  "All notes" while the destroy is on its way waits and
  builds a new notes area once the old one has gone; requests then wait in the queue for the new
  one. The phases are the enum `HubPhase` with a token per hiding
  (`crates/hangar-note-core/src/ui/hub_life.rs`, tested as pure logic); the window code is in
  `src-tauri/src/windows.rs` (`hide_hub`, `close_hidden_hub`, `hub_gone`, `may_show`).
- **What a new notes area finds.** Level, chosen project, color and category filters, previews
  and the open note go to the backend's memory on every change (`remember_hub`, at most 16 KiB,
  never on disk) and come back before the first render (`hub_memory`, `src/hubSession.ts`); the
  open note reopens quietly unless a request says what to show. The search text, the trash or
  settings page, a quick note without text and the cursor are not kept.
- **Hidden or minimized means invisible and low (Windows only).** On hiding or minimizing a
  window, Tauri's `Webview::hide()` makes WebView2 invisible and the memory target goes to low
  (`ICoreWebView2_19::SetMemoryUsageTargetLevel`); on showing (`show_and_focus`, the fallback
  show) or restoring (`Resized`, `Focused`) the target goes back to normal and the WebView is
  shown. The steps come in pairs through `Presences` (`ui/presence.rs`, tested), since a shown
  window with an invisible WebView would stay empty. Sticky notes that are visible but not
  focused stay at normal. No browser arguments, no `TrySuspend`, no `--disable-gpu`.
- **One dictionary per window.** English stays in the main bundle as the text of any key not yet
  loaded; each other language is a chunk of its own, loaded once chosen (`loadDictionary`), and a
  window renders only after its language has loaded. `UNTITLED_TITLES` keeps "Note" of every
  language for the automatic titles without loading them.
- **Isolated checks.** A debug build honors `HANGAR_NOTE_DATA_DIR` (`access::resolve_data_dir`)
  for `settings.json`, `install.json`, `endpoint.json` and the WebView2 profile (`meta.json`
  and `categories.json` of a development root lie in that root already). Refused with an error,
  never a fallback: a relative path, a share or a mapped network drive, anything in Hangar's or
  Hangar Note's own data folder, use without a development root, and any folder with content
  that does not hold the marker `.hangar-note-test-data`; a missing or empty folder is created
  and marked on first use (security review N3).
  `HANGAR_NOTE_HUB_CLOSE_AFTER_SECS` shortens the five minutes in a debug build.
  `tools/memory_probe.py` measures the scenarios in such an environment.

**Measured (debug build).** `tools/memory_probe.py` on Windows 11 Pro 10.0.26300 with WebView2
158.0.4370.x, before (commit 2056498 with only the isolation) against after (f30d4ed), both
debug builds, one run per scenario ([[webview2-memory-measurement]]). Totals in MB, working set /
private bytes / private working set:

| Scenario | before | after |
| --- | --- | --- |
| S2 notes area + 1 sticky note | 453.7 / 238.5 / 116.4 | 453.6 / 231.2 / 114.9 |
| S3 1 sticky note, notes area hidden | 477.9 / 239.3 / 122.8 | 405.8 / 226.7 / 101.0 |
| S7 tray only, wait run out | 404.3 / 213.9 / 105.3 (7 processes) | 37.4 / 6.8 / 4.8 (1 process) |
| S5 5 sticky notes | 682.0 / 339.6 / 194.4 (11 processes) | 676.2 / 329.4 / 187.4 (11 processes) |

- With no WebView left the whole WebView2 block ends, as expected: tray only falls from
  404.3 MB working set and 213.9 MB private bytes to the Rust process alone.
- A hidden notes area that has not closed yet costs less with its WebView invisible and low:
  72.1 MB working set and 12.6 MB private bytes less in total, mostly in the renderers.
- With visible windows only the smaller bundle acts: 7.3 MB (S2) and 10.1 MB (S5) private bytes
  less, within what a single run can tell apart.
- The figures are from debug builds, whose Rust process is larger than a release build's; a
  release build is not measured.

> [!question] Open: one renderer per window
> The measurement counts one renderer per live window (S2 two, S3 two, S5 five, S7 before one
> for the hidden notes area), about 74 MB working set and 33 MB private bytes for every window
> more, while [[webview2-memory-code-reading]] expected one shared renderer and the 0.2.0
> release build showed one renderer for two windows ([[native-ui-measurement]]). Open: why the
> windows do not share a renderer here, whether a release build behaves like 0.2.0, and whether
> Tauri or WebView2 lets several windows of the same origin share one.
