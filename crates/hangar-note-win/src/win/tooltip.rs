//! Tooltips for self-drawn buttons: one system tooltip control per window, with one rectangle
//! tool per button, so a button's name shows under the mouse after the system's hover time, as
//! `title` does in the Tauri app.
//!
//! The control subclasses its window (`TTF_SUBCLASS`) to see the mouse, so the window needs no
//! relaying. Without a Common Controls 6 manifest the tool structure is passed in the size of
//! its version 2 (without `lpReserved`), which both control versions accept.

use std::ffi::c_void;
use std::sync::Once;

use windows::core::{w, Result, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX, TTF_SUBCLASS, TTM_ADDTOOLW,
    TTM_GETTOOLCOUNT, TTM_NEWTOOLRECTW, TTM_SETMAXTIPWIDTH, TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP,
    TTS_NOPREFIX, TTTOOLINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SendMessageW, CW_USEDEFAULT, WINDOW_STYLE, WS_EX_TOPMOST,
    WS_POPUP,
};

use super::wide;
use super::window::Window;

/// The tooltip control of one window.
pub struct Tooltips {
    hwnd: HWND,
    owner: HWND,
}

/// `TTTOOLINFOW` up to `lParam`, the size Common Controls 5.8 and 6 both accept.
const TOOL_SIZE: u32 = (size_of::<TTTOOLINFOW>() - size_of::<*mut c_void>()) as u32;

fn init_common_controls() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let init = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES,
        };
        // SAFETY: a filled local; registers the classes of comctl32 for this process.
        let _ = unsafe { InitCommonControlsEx(&init) };
    });
}

impl Tooltips {
    /// The tooltip control for `owner`, which keeps it above itself and destroys it with itself.
    pub fn create(owner: Window) -> Result<Tooltips> {
        init_common_controls();
        // SAFETY: a system class name, no parameters beyond plain values; the owner is a live
        // window of this thread.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST,
                w!("tooltips_class32"),
                None,
                WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX),
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                Some(owner.hwnd()),
                None,
                None,
                None,
            )
        }?;
        let tips = Tooltips {
            hwnd,
            owner: owner.hwnd(),
        };
        // Long names wrap instead of running across the screen.
        tips.send(TTM_SETMAXTIPWIDTH, 0, 320);
        Ok(tips)
    }

    fn send(&self, msg: u32, wparam: usize, lparam: isize) -> isize {
        // SAFETY: the parameters are plain values or point to locals of the callers below that
        // outlive the call.
        unsafe { SendMessageW(self.hwnd, msg, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }.0
    }

    fn info(&self, id: u32, rect: RECT, text: &mut [u16]) -> TTTOOLINFOW {
        TTTOOLINFOW {
            cbSize: TOOL_SIZE,
            uFlags: TTF_SUBCLASS,
            hwnd: self.owner,
            uId: id as usize,
            rect,
            lpszText: PWSTR(text.as_mut_ptr()),
            ..Default::default()
        }
    }

    /// Adds a tool `id` over `rect` (client pixels of the owner) that shows `text`.
    pub fn add(&self, id: u32, rect: RECT, text: &str) {
        let mut text = wide(text);
        let info = self.info(id, rect, &mut text);
        // The control copies the text.
        self.send(TTM_ADDTOOLW, 0, &info as *const TTTOOLINFOW as isize);
    }

    /// Moves tool `id` to `rect` (after a resize or a DPI change).
    pub fn set_rect(&self, id: u32, rect: RECT) {
        let mut none = [0u16];
        let info = self.info(id, rect, &mut none);
        self.send(TTM_NEWTOOLRECTW, 0, &info as *const TTTOOLINFOW as isize);
    }

    /// Gives tool `id` a new text.
    pub fn set_text(&self, id: u32, text: &str) {
        let mut text = wide(text);
        let info = self.info(id, RECT::default(), &mut text);
        self.send(TTM_UPDATETIPTEXTW, 0, &info as *const TTTOOLINFOW as isize);
    }

    /// How many tools the control has, for the developer probe.
    pub fn count(&self) -> usize {
        usize::try_from(self.send(TTM_GETTOOLCOUNT, 0, 0)).unwrap_or(0)
    }
}

impl Drop for Tooltips {
    fn drop(&mut self) {
        // SAFETY: the control created in `create`; it may be gone with its owner already, which
        // makes the call fail harmlessly.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}
