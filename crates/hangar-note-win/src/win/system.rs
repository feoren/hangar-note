//! What the app reads from and sets on the system: the light or dark choice, the dark title bar,
//! the DPI awareness and the process start time.

use std::ffi::c_void;

use windows::core::{w, BOOL};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::HiDpi::{
    AreDpiAwarenessContextsEqual, GetThreadDpiAwarenessContext, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

use super::window::Window;
use crate::theme::{scheme_from_apps_use_light_theme, Scheme};

/// The color scheme Windows uses for apps right now.
pub fn system_scheme() -> Scheme {
    scheme_from_apps_use_light_theme(read_apps_use_light_theme())
}

fn read_apps_use_light_theme() -> Option<u32> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: `value` and `size` are locals of the sizes the call is told; RRF_RT_REG_DWORD makes
    // it fail rather than write anything that is not a DWORD.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(value)
}

/// `DWMWA_USE_IMMERSIVE_DARK_MODE` from Windows 10 20H1 on; the same switch had the number 19
/// before (1809 to 1909), undocumented.
const DARK_MODE_ATTRIBUTES: [DWMWINDOWATTRIBUTE; 2] =
    [DWMWINDOWATTRIBUTE(20), DWMWINDOWATTRIBUTE(19)];

/// Draws the window's title bar and frame dark or light, to match the window's content. Windows
/// draws them light for every app unless asked.
pub fn set_dark_title_bar(window: Window, dark: bool) -> bool {
    let value = BOOL::from(dark);
    DARK_MODE_ATTRIBUTES.iter().any(|&attribute| {
        // SAFETY: `value` is a local BOOL, the size the attribute expects.
        unsafe {
            DwmSetWindowAttribute(
                window.hwnd(),
                attribute,
                &value as *const BOOL as *const c_void,
                size_of::<BOOL>() as u32,
            )
        }
        .is_ok()
    })
}

/// Where the process's Per-Monitor v2 awareness comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpiSetup {
    /// The embedded manifest set it before `main` (the normal case).
    Manifest,
    /// No manifest (a non-MSVC build); set at runtime before the first window.
    Runtime,
    /// Neither worked; windows are scaled by the system and look blurred.
    Unavailable,
}

/// Makes sure the process is Per-Monitor v2 aware. Call before the first window is created.
pub fn ensure_per_monitor_v2() -> DpiSetup {
    // SAFETY: no pointers; both values are DPI awareness context handles.
    let already = unsafe {
        AreDpiAwarenessContextsEqual(
            GetThreadDpiAwarenessContext(),
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        )
    }
    .as_bool();
    if already {
        return DpiSetup::Manifest;
    }
    // SAFETY: a predefined context value.
    match unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } {
        Ok(()) => DpiSetup::Runtime,
        Err(_) => DpiSetup::Unavailable,
    }
}

/// When this process was created, in 100 ns units since 1601 (FILETIME), for start-up timing.
pub fn process_created() -> Option<u64> {
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: the pseudo handle of this process and four locals the call fills.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    Some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

/// Now as a FILETIME value. `SystemTime` reads the precise system time on Windows.
pub fn filetime_now() -> u64 {
    const UNIX_EPOCH_AS_FILETIME: u64 = 116_444_736_000_000_000;
    let since_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    UNIX_EPOCH_AS_FILETIME + (since_unix.as_nanos() / 100) as u64
}

/// The system's first display language as a BCP 47 tag (`de-DE`), for the texts while no setting
/// names one, as the Tauri app reads `navigator.language`.
pub fn ui_language_tag() -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let (mut count, mut size) = (0u32, 0u32);
    // SAFETY: the first call only reports the buffer size into the two locals.
    unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut size) }.ok()?;
    let mut buffer = vec![0u16; size as usize];
    // SAFETY: `buffer` has the `size` units the first call asked for, and the call is told so.
    unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(PWSTR(buffer.as_mut_ptr())),
            &mut size,
        )
    }
    .ok()?;
    // A double-NUL-terminated list; the first entry is the preferred language.
    let end = buffer.iter().position(|&u| u == 0).unwrap_or(buffer.len());
    (end > 0).then(|| String::from_utf16_lossy(&buffer[..end]))
}
