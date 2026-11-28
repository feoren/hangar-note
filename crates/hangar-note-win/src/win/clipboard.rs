//! "Copy as Markdown": a note's text onto the system clipboard as Unicode text, at most one
//! note's size (1 MiB), as the Tauri app's `copy_text` allows (`src-tauri/src/windows.rs`,
//! `check_copy`). The text is never logged and never part of an error.

use hangar_note_core::notes::MAX_NOTE_BYTES;
use windows::Win32::Foundation::{GlobalFree, HANDLE};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;

use super::window::Window;

/// Why a copy did not happen.
#[derive(Debug, thiserror::Error)]
pub enum CopyError {
    #[error("the text is larger than a note may be")]
    TooLarge,
    #[error("the clipboard refused the text: {0}")]
    Clipboard(#[from] windows::core::Error),
}

/// The text as the clipboard keeps it: UTF-16 with CRLF line ends, as Windows programs paste
/// text, and the terminating NUL.
pub fn clipboard_units(text: &str) -> Vec<u16> {
    let mut units = Vec::with_capacity(text.len() + text.len() / 16 + 1);
    let mut previous = 0u16;
    for unit in text.encode_utf16() {
        if unit == u16::from(b'\n') && previous != u16::from(b'\r') {
            units.push(u16::from(b'\r'));
        }
        units.push(unit);
        previous = unit;
    }
    units.push(0);
    units
}

/// Puts `text` on the clipboard, owned by `owner`.
pub fn copy_text(owner: Window, text: &str) -> Result<(), CopyError> {
    if text.len() > MAX_NOTE_BYTES {
        return Err(CopyError::TooLarge);
    }
    let units = clipboard_units(text);
    let bytes = units.len() * size_of::<u16>();
    // SAFETY: a movable block of `bytes` bytes, locked only while `units` is copied into it; it
    // is handed to the clipboard, which owns it from a successful SetClipboardData on, and freed
    // here on every other path.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes)?;
        let target = GlobalLock(memory) as *mut u16;
        if target.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err(windows::core::Error::from_thread().into());
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), target, units.len());
        // Fails with "no error" once the lock count is 0, which is the expected outcome.
        let _ = GlobalUnlock(memory);
        if let Err(error) = OpenClipboard(Some(owner.hwnd())) {
            let _ = GlobalFree(Some(memory));
            return Err(error.into());
        }
        let result = EmptyClipboard()
            .and_then(|()| SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(memory.0))));
        let _ = CloseClipboard();
        if let Err(error) = result {
            let _ = GlobalFree(Some(memory));
            return Err(error.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clipboard_gets_crlf_and_a_terminating_nul() {
        let units = clipboard_units("Milch\nBrot\r\nKäse 👍");
        assert_eq!(
            String::from_utf16(&units[..units.len() - 1]).unwrap(),
            "Milch\r\nBrot\r\nKäse 👍"
        );
        assert_eq!(units.last(), Some(&0));
        assert_eq!(clipboard_units(""), [0]);
    }

    #[test]
    fn more_than_a_note_is_never_copied() {
        let large = "x".repeat(MAX_NOTE_BYTES + 1);
        assert!(matches!(
            copy_text(Window::from_hwnd(Default::default()), &large),
            Err(CopyError::TooLarge)
        ));
    }
}
