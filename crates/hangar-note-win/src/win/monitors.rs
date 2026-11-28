//! The monitors with their work areas and their own DPI, for placing sticky notes
//! (`sticky_view::Monitor`): exact per monitor, where the Tauri app divides by one scale per
//! monitor that its window library reports.

use windows::core::BOOL;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

use crate::sticky_view::{Monitor, Rect};

/// `MONITORINFOF_PRIMARY`.
const PRIMARY: u32 = 1;

/// Every monitor, in the order Windows lists them.
pub fn monitors() -> Vec<Monitor> {
    let mut found: Vec<Monitor> = Vec::new();
    // SAFETY: the callback runs inside this call on this thread and only pushes onto `found`,
    // whose address it gets through `lparam` and which outlives the call.
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&mut found as *mut Vec<Monitor> as isize),
        );
    }
    found
}

unsafe extern "system" fn collect(
    monitor: HMONITOR,
    _dc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    // SAFETY: `data` is the `Vec` that `monitors` passed and keeps alive during the enumeration.
    let found = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: a monitor handle from the enumeration and a local of the size it is told.
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return BOOL::from(true);
    }
    let (mut x, mut y) = (0u32, 0u32);
    // SAFETY: as above, two locals the call fills.
    let dpi = match unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) } {
        Ok(()) if y > 0 => y,
        _ => crate::dpi::BASE_DPI,
    };
    let w = info.rcWork;
    found.push(Monitor {
        work: Rect {
            left: w.left,
            top: w.top,
            right: w.right,
            bottom: w.bottom,
        },
        dpi,
        primary: info.dwFlags & PRIMARY != 0,
    });
    BOOL::from(true)
}
