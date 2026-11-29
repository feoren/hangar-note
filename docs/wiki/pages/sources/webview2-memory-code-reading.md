---
title: "Code reading: WebView2 memory levers in Tauri 2.12"
type: source
tags: [performance, memory, webview2, tauri, windows]
sources: ["[[webview2-memory-measurement]]"]
raw: raw/2026-11-29-webview2-memory-code-reading.md
url:
retrieved: 2026-11-29
created: 2026-11-29
updated: 2026-11-29
---

# Code reading: WebView2 memory levers in Tauri 2.12

Own reading of tauri 2.12.7, tauri-runtime-wry 2.12.5, wry 0.57.4 and webview2-com-sys 0.39.1 on
Windows 11 (WebView2 runtime 158.0.4370.45). No measurement.

## Key points
- All of Hangar Note's windows already share one WebView2 environment (same options, same data
  folder), so there is one browser and one renderer process; nothing to gain there.

  > [!warning] Contradiction
  > This reading: with one environment and the same origin, all windows share one renderer
  > process. [[webview2-memory-measurement]] (debug builds, WebView2 158.0.4370.x): one browser
  > process indeed, but one renderer per live window: two for the notes area and one sticky note,
  > five for five sticky notes. The shared browser, GPU and utility processes hold; the shared
  > renderer does not in that measurement. Open which one a release build follows
  > ([[native-ui-measurement]] counted one renderer for two windows of 0.2.0).
- Without its own `data_directory`, a webview on Windows uses the app's local data folder, so a
  debug start with only a development notes root still uses the person's real WebView2 profile.
- `Window::hide()` and minimizing leave WebView2's `IsVisible` true. Tauri's `Webview::hide()`
  and `show()` reach wry's `set_visible`, which calls `ShowWindow` on the WebView's child window
  and `ICoreWebView2Controller::SetIsVisible`.
- `ICoreWebView2_19::SetMemoryUsageTargetLevel` (low or normal) is reachable through
  `Webview::with_webview`, the controller's `CoreWebView2()` and a cast; the bindings come with
  webview2-com 0.39, which tauri-runtime-wry already uses.
- `destroy()` only posts a message; the window ends later on the main thread, so its label can
  still be taken for a moment after the call.
- The 12 dictionaries are 176 943 bytes of JSON, all imported statically into every window before
  this change.

## Significance for Hangar Note
The levers left inside Tauri are fewer live WebViews (closing the hidden notes area), telling
WebView2 when a window is not shown, and a smaller bundle per window. They are applied in the
addendum of [[0010-stay-on-tauri]].
