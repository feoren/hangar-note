---
title: "ADR 0007: A native Windows interface in Rust instead of WebView2"
type: decision
status: accepted
superseded_by:
tags: [ui, performance, win32, richedit, windows, architecture]
sources: ["[[native-ui-measurement]]"]
created: 2026-11-28
updated: 2026-11-28
---

# ADR 0007: A native Windows interface in Rust instead of WebView2

## Context
Hangar Note opens one window per sticky note ([[0001-foundation]]). Under Tauri 2 every window is
a WebView2 view. With two windows the app uses 386 MB working set and 211 MB private bytes; the
Rust process is 29 MB and 7 MB of it ([[native-ui-measurement]]). The owner decided on
2026-11-28 that Hangar Note becomes a Windows client written in Rust only, without a WebView, for
performance. macOS and Linux are not planned for now; the core stays platform neutral, so that a
native interface for them remains possible later.

## Options

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| Keep Tauri and WebView2 | nothing to rebuild | 200 MB and more for a few notes, the cost the owner wants gone |
| Native sticky notes, the notes area in WebView2 | fast to ship, the heavy part is the many sticky notes | a WebView stays, against the owner's decision |
| C# with WinUI 3 or WPF, Rust core through FFI | Fluent controls ready to use | a .NET runtime in memory and at start, two languages, the Windows App SDK to ship; not measured (no SDK on the machine) |
| Rust UI framework (Slint, gpui, egui) | one language, GPU drawing | text input (IME) and UI Automation weaker than the system's controls, APIs still moving |
| Rust with Win32, RichEdit and GDI/DirectWrite (chosen) | 15 MB and 2.5 MB private for one window, almost nothing per further window, first paint under 100 ms, a 180 KB exe; RichEdit brings IME, undo, clipboard, spell checking and UI Automation | the Markdown editing, every self-drawn control with its UI Automation provider and the DPI handling are hand work; Windows only |

## Decision
Hangar Note gets a native Windows interface in Rust: Win32 windows through the `windows` crate,
RichEdit (`Msftedit.dll`) as the editor, drawing with GDI and DirectWrite on a GDI target. No
Direct2D for ordinary windows: its device costs about 50 MB private bytes and 200 ms per process
([[native-ui-measurement]]).

- **The core is its own crate** without Tauri (`crates/hangar-note-core`): notes store, files,
  Hangar's folder and lock, the local channel, the Hangar Drive client, settings. The Tauri app
  and the native app both use it while both exist; it never depends on Win32 either, except in
  modules that are Windows only today (`winsec`).
- **The Tauri version stays the shipped one** until the native app does everything it does
  (the parity list in [[native-parity]]). Then the release switches, and `src/`, the Tauri crate
  and the npm toolchain are removed in one step.
- **Order of milestones:** each one usable on its own, starting with the sticky note window, the
  part that costs the most memory today.
- **Accessibility is part of every milestone:** every self-drawn control gets a UI Automation
  provider in the same milestone, not later.
- **The texts stay in the 12 languages**; the source of truth moves out of `src/i18n.ts` into a
  format both apps can read while both exist.

## Consequences
- Memory and start time of Hangar Note drop by an order of magnitude; ten sticky notes cost about
  as much as one.
- The Markdown editing of today (live styling, checkboxes, lists that continue, links, preview) is
  rebuilt on RichEdit by hand; it is the largest single piece of work (estimated several weeks).
- The README screenshots, the browser harness (`tools/readme-shots`) and the frontend tests
  (Vitest) are replaced by screenshots of the app's own windows and Rust tests; until the switch
  both exist.
- The project profile changes its stack once the native app ships; until then CLAUDE.md keeps
  Tauri as the shipped stack and names this ADR.
- macOS and Linux would need their own native interface on the same core.

## Evidence
- [[native-ui-measurement]] (raw: `raw/2026-11-28-native-ui-measurement.md`).
- Spike code, not tracked: `tests/.tmp/native-spike/` (`src/main.rs`, `measure.ps1`, `uia.ps1`).
- Open checks, by hand: spell checking squiggle, IME input, 125 and 150 % scaling and moving a
  window between monitors of different scale.
