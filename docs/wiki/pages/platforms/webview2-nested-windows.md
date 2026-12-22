---
title: "Windows: never build a window inside a window procedure"
type: platform
tags: [windows, webview2, tauri, start]
sources: ["[[nested-window-hang]]"]
created: 2026-12-22
updated: 2026-12-22
---

# Windows: never build a window inside a window procedure

Creating a WebView2 pumps messages on the main thread. tauri-runtime-wry 2.12.5 holds the lock of
its web contexts meanwhile (`create_webview`, `web_context.lock()`). A window procedure that runs
in that pump and builds another window waits for the lock its own thread holds: the app hangs for
good, without a window. Measured with a second start during the first one's start
([[nested-window-hang]]).

Two callbacks run directly in such a window procedure: the one of tauri-plugin-single-instance
2.5.5 (`WM_COPYDATA`) and the handlers of tauri-plugin-global-shortcut (`WM_HOTKEY`). Both leave
their work to a thread of its own that begins once the app has started
(`crates/hangar-note-core/src/after_start.rs`, `from_outside` in `src-tauri/src/lib.rs`). A window
built from another thread waits for the event loop instead.

Clicks in the notification area and its menu are safe: Tauri 2.12.7 passes them on through the
event loop (`src/app.rs`, `proxy.send_event`), and tao 0.37.3 holds events back while a window is
being built (`event_loop/runner.rs`, `should_buffer`). Read in the code, not measured.

Tauri checks a window's label before it builds and registers it only afterwards, so two threads can
build the same window twice. `open_hub` therefore marks its build
(`crates/hangar-note-core/src/ui/building.rs`); the mark never waits, since a lock held while the
main thread builds would be the next hang.
