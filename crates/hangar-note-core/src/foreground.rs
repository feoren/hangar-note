//! The name of the program in front (ADR 0017), for the heading of a note from the clipboard:
//! the description in its program file's version resource ("Notepad", "Firefox"), else the file
//! name without its extension. Never the window's title: that carries what the window shows (a
//! mail's subject, a document's name, a chat), which has no place in a heading.
//!
//! The name comes from another program's file, so it is untrusted: it passes the rule of a title
//! (`capture::validate_source`), and the heading escapes its Markdown (`capture.rs`). Windows
//! only; elsewhere there is no name and the heading names the clipboard.

use std::path::Path;

use crate::capture::validate_source;

/// The name a heading shows for a program: its `description` when that passes the rule of a
/// title, else the stem of `exe` by the same rule, else none.
pub fn display_name(description: Option<&str>, exe: &Path) -> Option<String> {
    description
        .and_then(|text| validate_source(text).ok())
        .or_else(|| {
            exe.file_stem()
                .and_then(|stem| stem.to_str())
                .and_then(|stem| validate_source(stem).ok())
        })
}

/// The name of the program whose window is in front now, `None` when there is none or it cannot
/// be read.
pub fn program_in_front() -> Option<String> {
    #[cfg(windows)]
    {
        let (exe, description) = platform::front_program()?;
        display_name(description.as_deref(), &exe)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The `FileDescription` of a program's version resource.
#[cfg(windows)]
pub(crate) fn description_of(exe: &Path) -> Option<String> {
    platform::description(exe)
}

#[cfg(windows)]
mod platform {
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
    use std::path::{Path, PathBuf};

    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };

    /// A version resource larger than this is not read (they are a few KiB).
    const MAX_VERSION_BYTES: u32 = 1024 * 1024;
    /// The longest program path read; long paths go up to 32 767 characters.
    const MAX_EXE_CHARS: u32 = 32_768;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The program file of the window in front and its version description.
    pub fn front_program() -> Option<(PathBuf, Option<String>)> {
        let exe = front_exe()?;
        let description = description(&exe);
        Some((exe, description))
    }

    fn front_exe() -> Option<PathBuf> {
        // SAFETY: `GetForegroundWindow` takes nothing and returns a handle or null.
        let window = unsafe { GetForegroundWindow() };
        if window.is_null() {
            return None;
        }
        let mut pid = 0u32;
        // SAFETY: `window` is a window handle (it may have gone meanwhile, then the call returns
        // 0); `pid` lives on this frame for the call.
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        if pid == 0 {
            return None;
        }
        // SAFETY: plain call with a process ID; a null handle means it failed.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            return None;
        }
        let mut buffer = vec![0u16; MAX_EXE_CHARS as usize];
        let mut size = MAX_EXE_CHARS;
        // SAFETY: `buffer` holds `size` UTF-16 units and outlives the call, which writes at most
        // that many and sets `size` to the characters written; `process` is the handle opened
        // above.
        let read = unsafe {
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut size)
        };
        // SAFETY: `process` was opened above and is closed exactly once.
        unsafe { CloseHandle(process) };
        if read == 0 || size == 0 || size >= MAX_EXE_CHARS {
            return None;
        }
        buffer.truncate(size as usize);
        Some(PathBuf::from(OsString::from_wide(&buffer)))
    }

    /// The version block `GetFileVersionInfoW` filled: kept as `u32` words, so its start is
    /// aligned for every value inside, and as a byte copy the values are read from by offset.
    struct Block {
        words: Vec<u32>,
        bytes: Vec<u8>,
    }

    impl Block {
        /// The bytes of the value `VerQueryValueW` answers for `name`: `len` as it counts, in
        /// bytes (`unit` bytes per counted unit), cut from the byte copy, never through the
        /// returned pointer.
        fn value(&self, name: &str, unit: usize) -> Option<&[u8]> {
            let name = wide(name);
            let mut value: *mut c_void = std::ptr::null_mut();
            let mut len = 0u32;
            // SAFETY: `words` is the whole block `GetFileVersionInfoW` filled and lives for the
            // call; `name` is a NUL-terminated wide string living for the call. `VerQueryValueW`
            // only writes the pointer and the length it is given; the pointer is never read
            // through, only compared with the block's start below.
            let found = unsafe {
                VerQueryValueW(
                    self.words.as_ptr().cast(),
                    name.as_ptr(),
                    &mut value,
                    &mut len,
                )
            };
            if found == 0 || value.is_null() || len == 0 {
                return None;
            }
            super::slice_at(
                &self.bytes,
                self.words.as_ptr() as usize,
                value as usize,
                (len as usize).saturating_mul(unit),
            )
        }
    }

    /// One string of the version block, `None` when missing, outside the block or empty.
    fn query(block: &Block, name: &str) -> Option<String> {
        // `len` counts UTF-16 units with the trailing zero.
        let text = super::utf16_text(block.value(name, 2)?);
        (!text.trim().is_empty()).then_some(text)
    }

    /// The `FileDescription` of the program's version resource, in its first listed language,
    /// else in US English.
    pub(super) fn description(exe: &Path) -> Option<String> {
        let path: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
        if path.len() > MAX_EXE_CHARS as usize || path.len() < 2 {
            return None;
        }
        let mut ignored = 0u32;
        // SAFETY: `path` is a NUL-terminated wide string living for the call.
        let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), &mut ignored) };
        if size == 0 || size > MAX_VERSION_BYTES {
            return None;
        }
        let mut words = vec![0u32; (size as usize).div_ceil(4)];
        // SAFETY: `words` holds at least `size` bytes, aligned for any value of the block, and
        // outlives the call, which writes at most `size` bytes.
        let read =
            unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, words.as_mut_ptr().cast()) };
        if read == 0 {
            return None;
        }
        let bytes = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        let block = Block { words, bytes };
        let mut languages: Vec<String> = translations(&block);
        languages.extend(["040904b0".to_owned(), "040904e4".to_owned()]);
        languages.iter().find_map(|code| {
            query(
                &block,
                &format!("\\StringFileInfo\\{code}\\FileDescription"),
            )
        })
    }

    /// The language and code page pairs the block lists, as `\StringFileInfo` names them.
    fn translations(block: &Block) -> Vec<String> {
        let Some(raw) = block.value("\\VarFileInfo\\Translation", 1) else {
            return Vec::new();
        };
        raw.as_chunks::<4>()
            .0
            .iter()
            .take(4)
            .map(|pair| {
                let language = u16::from_le_bytes([pair[0], pair[1]]);
                let code_page = u16::from_le_bytes([pair[2], pair[3]]);
                format!("{language:04x}{code_page:04x}")
            })
            .collect()
    }
}

/// The bytes of a value at address `start` with `len` bytes inside a block of `bytes` that starts
/// at address `base`: `None` before the block or at its end, cut at the block's end. Addresses
/// only, never a pointer read through.
#[cfg(any(windows, test))]
fn slice_at(bytes: &[u8], base: usize, start: usize, len: usize) -> Option<&[u8]> {
    let offset = start.checked_sub(base)?;
    if offset >= bytes.len() {
        return None;
    }
    let end = offset.saturating_add(len).min(bytes.len());
    bytes.get(offset..end)
}

/// UTF-16 little endian up to the first zero unit or the end; an odd last byte is left out.
#[cfg(any(windows, test))]
fn utf16_text(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|&unit| unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_description_wins_and_the_file_name_stands_in() {
        let exe = Path::new(if cfg!(windows) {
            r"C:\Program Files\Editor\editor_x.exe"
        } else {
            "/opt/editor/editor_x.exe"
        });
        assert_eq!(
            display_name(Some("Editor X"), exe).as_deref(),
            Some("Editor X")
        );
        // A description that breaks the rule of a title gives way to the file name.
        for broken in ["", "   ", "Line\nbreak", "\u{202E}\u{200B}"] {
            assert_eq!(
                display_name(Some(broken), exe).as_deref(),
                Some("editor_x"),
                "{broken:?}"
            );
        }
        assert_eq!(display_name(None, exe).as_deref(), Some("editor_x"));
        // Trimmed and cleaned, as a title is.
        assert_eq!(
            display_name(Some("  Editor\u{200B} X "), exe).as_deref(),
            Some("Editor X")
        );
        assert_eq!(display_name(None, Path::new("")), None);
    }

    /// Security review N1: a value is read from the block by its offset, never past either end,
    /// whatever address and length `VerQueryValueW` answers.
    #[test]
    fn a_value_is_cut_from_the_block_and_never_read_outside_it() {
        let bytes: Vec<u8> = (0u8..16).collect();
        let base = 1000;
        assert_eq!(slice_at(&bytes, base, base + 4, 4), Some(&bytes[4..8]));
        assert_eq!(slice_at(&bytes, base, base + 12, 100), Some(&bytes[12..16]));
        assert_eq!(slice_at(&bytes, base, base, 0), Some(&bytes[0..0]));
        assert_eq!(slice_at(&bytes, base, base - 1, 4), None);
        assert_eq!(slice_at(&bytes, base, base + 16, 1), None);
        assert_eq!(slice_at(&bytes, base, usize::MAX, usize::MAX), None);
        assert_eq!(
            slice_at(&bytes, base, base + 15, usize::MAX),
            Some(&bytes[15..16])
        );
        assert_eq!(slice_at(&[], base, base, 4), None);
    }

    #[test]
    fn utf16_text_ends_at_the_first_zero_or_the_end() {
        let wide =
            |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let mut bytes = wide("Notepad");
        bytes.extend([0, 0]);
        bytes.extend(wide("rest"));
        assert_eq!(utf16_text(&bytes), "Notepad");
        assert_eq!(utf16_text(&wide("Ä Ω 😀")), "Ä Ω 😀");
        // An odd byte at the end (a length cut at the block's end) is left out.
        let mut odd = wide("ab");
        odd.push(b'c');
        assert_eq!(utf16_text(&odd), "ab");
        assert_eq!(utf16_text(&[]), "");
    }

    /// Reads only this test process's own program file, never another program's: the test
    /// binary carries no version resource, so the description is none and the stem stands in.
    #[cfg(windows)]
    #[test]
    fn the_own_test_binary_has_no_description_and_a_name() {
        let exe = std::env::current_exe().unwrap();
        let description = platform::description(&exe);
        assert_eq!(description, None);
        let name = display_name(description.as_deref(), &exe).unwrap();
        assert!(name.starts_with("hangar_note_core"), "{name}");
    }
}
