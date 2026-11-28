//! Everything that talks to Windows: windows and the message loop, drawing, the system's theme
//! and DPI setup, the single instance and UI Automation, the editor, and the app with its sticky
//! notes and its file worker.

pub mod app;
pub mod clipboard;
pub mod editor;
pub mod icons;
pub mod instance;
pub mod monitors;
pub mod paint;
pub mod richedit;
pub mod sticky;
pub mod sticky_bar;
pub mod sticky_menu;
pub mod system;
pub mod tooltip;
pub mod uia;
pub mod window;
pub mod worker;

/// A NUL-terminated UTF-16 copy of `s` for the `W` functions.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
