# Measurement: Hangar Note 0.10.0-258 hangs at the start (2026-12-22)

Windows 11 Pro 10.0.26300, tauri-runtime-wry 2.12.5, tauri-plugin-single-instance 2.5.5.
The process existed, used no CPU, showed no window and did not respond. The stack of its main
thread, read with the release build's symbols (names only), innermost first, shortened:

```
WaitOnAddress
std::sys::sync::mutex::futex::Mutex::lock_contended
tauri_runtime_wry::handle_user_message
tauri_runtime_wry::Context::create_window
hangar_note_lib::windows::open_hub
hangar_note_lib::windows::deliver
hangar_note_lib::act_on_forwarded
tauri_plugin_single_instance::single_instance_window_proc
GetMessage
tauri_runtime_wry::handle_user_message
tauri_runtime_wry::Context::create_window
hangar_note_lib::windows::open_hub
hangar_note_lib::windows::restore
hangar_note_lib::run (setup)
```
