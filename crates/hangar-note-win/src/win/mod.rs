//! Everything that talks to Windows: windows and the message loop, drawing, the system's theme
//! and DPI setup, the single instance and UI Automation.

pub mod editor;
pub mod instance;
pub mod paint;
pub mod richedit;
pub mod system;
pub mod uia;
pub mod window;

/// A NUL-terminated UTF-16 copy of `s` for the `W` functions.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
