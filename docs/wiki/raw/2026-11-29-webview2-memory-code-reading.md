# Own code reading: where Hangar Note's WebView2 memory sits and what Tauri lets us change

Date: 2026-11-29. Platform: Windows 11 Pro 10.0.26300, WebView2 runtime 158.0.4370.45.
Versions from `src-tauri/Cargo.lock`: tauri 2.12.7, tauri-runtime-wry 2.12.5, wry 0.57.4,
tao 0.37.3, webview2-com 0.39.1, webview2-com-sys 0.39.1, windows-core 0.62.2.
Method: reading the crates' sources in the local Cargo registry; no measurement in this file.

## One environment for all windows
- Every window of the app is built through the same `with_navigation_filter` and gets the same
  WebView options (`src-tauri/src/windows.rs`, before this change line 226), so all windows share
  one WebView2 environment: one browser process and, with the same origin, one renderer process.
- tauri 2.12.7 `src/manager/webview.rs:559-576`: on Windows and Linux a webview without its own
  `data_directory` gets `app_local_data_dir()`; the folder is created if missing. So the WebView2
  profile of Hangar Note is `<local data>/com.feoren.hangar-note/EBWebView` and a debug start with
  only `HANGAR_NOTE_NOTES_ROOT` uses the person's real profile.
- tauri 2.12.7 `src/webview/mod.rs:1028`: webviews with different browser arguments need
  different data directories (so all windows must keep the same arguments to share one).

## Hiding a window does not tell WebView2
- tauri 2.12.7 `src/webview/mod.rs:1681-1688`: `Webview::hide()` and `Webview::show()` send
  `WebviewMessage::Hide` and `Show`.
- tauri-runtime-wry 2.12.5 `src/lib.rs:3703-3712`: they call wry's `set_visible(false|true)`.
- wry 0.57.4 `src/webview2/mod.rs:1703-1717`: `set_visible` calls `ShowWindow(SW_HIDE|SW_SHOW)` on
  the WebView's own child window and `ICoreWebView2Controller::SetIsVisible`.
- `Window::hide()` and minimizing go through tao and do not reach the controller, so
  `IsVisible` stays true for a hidden or minimized window. (Reading of the call paths; not traced
  at runtime.)
- `WebviewWindow` reaches its `Webview` through `as_ref()`.

## Memory target level
- webview2-com-sys 0.39.1 `src/bindings.rs:41220-41300`: `ICoreWebView2_19` with
  `MemoryUsageTargetLevel` and `SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL)`;
  constants `COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW` and `_NORMAL` at lines 377 and 379.
- tauri 2.12.7 `src/webview/mod.rs:1857-1866`: `Webview::with_webview` hands the platform
  webview to a closure on the main thread; `PlatformWebview::controller()` (line 184) returns the
  `ICoreWebView2Controller`, whose `CoreWebView2()` can be cast to `ICoreWebView2_19`.
- tauri-runtime-wry 2.12.5 `Cargo.toml:138-139`: depends on webview2-com 0.39 on Windows.

## Destroying a window
- tauri-runtime-wry 2.12.5 `src/lib.rs:2132-2139`: `destroy()` only sends `WindowMessage::Destroy`
  to the event loop and returns; the window ends later on the main thread.
- tauri 2.12.7 `src/app.rs:2709-2715` and `src/manager/mod.rs:655-668`: on the runtime's
  `Destroyed` event the manager removes the window (`on_window_close`) before the app's own
  `RunEvent` handling. Whether a `WindowEvent::Destroyed` handler registered on the builder runs
  before or after that removal was not settled from the code.

## The dictionaries
- `src/i18n.ts:14-25` (before this change) imported all 12 dictionaries statically; the JSON
  files in `i18n/` are 12 666 to 20 378 bytes each, 176 943 bytes together (`du -b i18n/*.json`).
