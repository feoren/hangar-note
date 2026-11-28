//! Window classes, a typed window handle, the window procedure that routes messages to a
//! handler object, and the message loop.
//!
//! Each window owns an `Rc<WindowState>` stored in `GWLP_USERDATA` from `WM_NCCREATE` to
//! `WM_NCDESTROY`. The window procedure holds its own reference for the length of every call, so
//! a handler that destroys its window (or triggers nested messages through `SetWindowPos`,
//! `DestroyWindow` and the like) never sees its state freed under it. Handlers take `&self` and
//! keep their mutable state in cells, because Win32 delivers nested messages while an outer one is
//! still being handled.

use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;

use windows::core::{Error, Result, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{InvalidateRect, MapWindowPoints, ScreenToClient};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::IRawElementProviderSimple;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetWindowLongPtrW, GetWindowRect, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage,
    RegisterClassExW, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
    UnregisterClassW, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, GWLP_USERDATA,
    IDC_ARROW, MSG, SHOW_WINDOW_CMD, SWP_NOACTIVATE, SWP_NOZORDER, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_DESTROY, WM_GETOBJECT, WM_NCCREATE, WM_NCDESTROY, WNDCLASSEXW,
};

use super::{uia, wide};
use crate::dpi::Dpi;

/// The behavior of one window.
pub trait WindowHandler {
    /// Handles a message; `None` passes it on to `DefWindowProcW`.
    fn on_message(
        &self,
        window: Window,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT>;

    /// The self-drawn controls of this window for UI Automation, `None` for a window without any.
    fn accessible(&self) -> Option<&dyn uia::AccessibleHost> {
        None
    }
}

pub(crate) struct WindowState {
    pub(crate) handler: Rc<dyn WindowHandler>,
    /// The UI Automation root, created on the first `WM_GETOBJECT` and disconnected on
    /// `WM_DESTROY`.
    pub(crate) uia_root: RefCell<Option<IRawElementProviderSimple>>,
}

/// A window handle. Calls on a handle whose window is gone fail inside Windows without harm, so
/// the methods are safe; they are meant for the thread that created the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window(HWND);

impl Window {
    pub fn from_hwnd(hwnd: HWND) -> Self {
        Window(hwnd)
    }

    pub fn hwnd(self) -> HWND {
        self.0
    }

    /// The DPI of the monitor the window is on (Per-Monitor v2).
    pub fn dpi(self) -> Dpi {
        // SAFETY: takes any handle value; returns 0 for one that is not a window.
        Dpi::new(unsafe { GetDpiForWindow(self.0) })
    }

    pub fn client_rect(self) -> RECT {
        let mut rc = RECT::default();
        // SAFETY: `rc` is a local the call writes; an invalid handle only makes it fail.
        let _ = unsafe { GetClientRect(self.0, &mut rc) };
        rc
    }

    /// The window's outer rectangle in screen coordinates.
    pub fn window_rect(self) -> RECT {
        let mut rc = RECT::default();
        // SAFETY: `rc` is a local the call writes; an invalid handle only makes it fail.
        let _ = unsafe { GetWindowRect(self.0, &mut rc) };
        rc
    }

    /// Marks the whole client area for repainting, without erasing (the paint covers it all).
    pub fn invalidate(self) {
        // SAFETY: no pointers besides the handle; a null rectangle means the whole client area.
        let _ = unsafe { InvalidateRect(Some(self.0), None, false) };
    }

    pub fn show(self, cmd: SHOW_WINDOW_CMD) {
        // SAFETY: plain handle and command value.
        let _ = unsafe { ShowWindow(self.0, cmd) };
    }

    /// Moves and sizes the window in device pixels without activating it or changing its place
    /// in the z-order.
    pub fn set_bounds(self, rect: &RECT) -> Result<()> {
        // SAFETY: plain values.
        unsafe {
            SetWindowPos(
                self.0,
                None,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
    }

    pub fn destroy(self) -> Result<()> {
        // SAFETY: plain handle; the state is released in WM_NCDESTROY, which the window
        // procedure guards against nested use (module docs).
        unsafe { DestroyWindow(self.0) }
    }

    pub fn post(self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Result<()> {
        // SAFETY: plain values; posted messages carry no pointers in this crate.
        unsafe { PostMessageW(Some(self.0), msg, wparam, lparam) }
    }

    /// Whether this window has the keyboard focus of its thread.
    pub fn has_focus(self) -> bool {
        // SAFETY: no arguments.
        let focus = unsafe { GetFocus() };
        focus == self.0
    }

    /// A client rectangle in screen coordinates, for UI Automation.
    pub fn client_to_screen(self, rect: RECT) -> RECT {
        let mut points = [
            POINT {
                x: rect.left,
                y: rect.top,
            },
            POINT {
                x: rect.right,
                y: rect.bottom,
            },
        ];
        // SAFETY: `points` is a local array of two points, the length the call is given.
        unsafe { MapWindowPoints(Some(self.0), None, &mut points) };
        RECT {
            left: points[0].x,
            top: points[0].y,
            right: points[1].x,
            bottom: points[1].y,
        }
    }

    /// A screen point in client coordinates.
    pub fn screen_to_client(self, x: i32, y: i32) -> POINT {
        let mut point = POINT { x, y };
        // SAFETY: `point` is a local the call rewrites.
        let _ = unsafe { ScreenToClient(self.0, &mut point) };
        point
    }

    pub fn set_timer(self, id: usize, ms: u32) {
        // SAFETY: no callback; the timer arrives as WM_TIMER on this window.
        unsafe { SetTimer(Some(self.0), id, ms, None) };
    }

    pub fn kill_timer(self, id: usize) {
        // SAFETY: plain values.
        let _ = unsafe { KillTimer(Some(self.0), id) };
    }
}

/// The outer size in device pixels of a framed window whose client area is `width` × `height`
/// logical pixels at `dpi` (the frame and caption are scaled for that DPI too).
pub fn frame_size(
    width: i32,
    height: i32,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    dpi: Dpi,
) -> (i32, i32) {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: dpi.px(width),
        bottom: dpi.px(height),
    };
    // SAFETY: `rect` is a local the call widens by the frame.
    let _ = unsafe { AdjustWindowRectExForDpi(&mut rect, style, false, ex_style, dpi.get()) };
    (rect.right - rect.left, rect.bottom - rect.top)
}

/// A registered window class whose window procedure routes to `WindowHandler`s.
pub struct WindowClass {
    name: Vec<u16>,
    hinstance: HINSTANCE,
}

impl WindowClass {
    pub fn register(name: &str) -> Result<Self> {
        // SAFETY: a null name returns the handle of the executable itself.
        let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None) }?.into();
        let name = wide(name);
        // SAFETY: a system cursor, no module handle.
        let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            // The layout depends on the size, so a resize repaints everything; the paint is
            // double buffered and erases nothing, so it does not flicker.
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: hinstance,
            hCursor: cursor,
            lpszClassName: PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        // SAFETY: `class` and the name it points to live through the call; Windows copies them.
        if unsafe { RegisterClassExW(&class) } == 0 {
            return Err(Error::from_thread());
        }
        Ok(WindowClass { name, hinstance })
    }

    fn name(&self) -> PCWSTR {
        PCWSTR(self.name.as_ptr())
    }
}

impl Drop for WindowClass {
    fn drop(&mut self) {
        // SAFETY: the name buffer is still alive; fails harmlessly while windows of the class
        // exist, and the process end removes the class then.
        let _ = unsafe { UnregisterClassW(self.name(), Some(self.hinstance)) };
    }
}

/// How a window is created. `bounds` in device pixels; `None` lets Windows place it.
pub struct WindowSpec<'a> {
    pub title: &'a str,
    pub style: WINDOW_STYLE,
    pub ex_style: WINDOW_EX_STYLE,
    pub parent: Option<HWND>,
    pub bounds: Option<RECT>,
}

type Slot = RefCell<Option<Rc<WindowState>>>;

/// Creates a window of `class` driven by `handler`. The window starts hidden unless `spec.style`
/// contains `WS_VISIBLE`.
pub fn create(
    class: &WindowClass,
    spec: &WindowSpec<'_>,
    handler: Rc<dyn WindowHandler>,
) -> Result<Window> {
    let state = Rc::new(WindowState {
        handler,
        uia_root: RefCell::new(None),
    });
    // WM_NCCREATE takes the state out of this slot. If creation fails before that, the state is
    // dropped with the slot; after it, WM_NCDESTROY releases it.
    let slot: Slot = RefCell::new(Some(state));
    let title = wide(spec.title);
    let (x, y, w, h) = match spec.bounds {
        Some(r) => (r.left, r.top, r.right - r.left, r.bottom - r.top),
        None => (CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT),
    };
    // SAFETY: the class name, the title and `slot` outlive the call; `slot` is read only by
    // `window_proc` during WM_NCCREATE, which runs inside this call on this thread.
    let hwnd = unsafe {
        CreateWindowExW(
            spec.ex_style,
            class.name(),
            PCWSTR(title.as_ptr()),
            spec.style,
            x,
            y,
            w,
            h,
            spec.parent,
            None,
            Some(class.hinstance),
            Some(&slot as *const Slot as *const c_void),
        )
    }?;
    Ok(Window(hwnd))
}

/// The UI Automation root of a window of this module, if a client asked for it already.
pub(crate) fn uia_root(window: Window) -> Option<IRawElementProviderSimple> {
    // SAFETY: reads the window's user data; a foreign or dead handle returns 0.
    let ptr = unsafe { GetWindowLongPtrW(window.0, GWLP_USERDATA) } as *const WindowState;
    if ptr.is_null() {
        return None;
    }
    // SAFETY: a non-null value was stored by `window_proc` from `Rc::into_raw` and stays valid
    // until WM_NCDESTROY clears it; this runs on the window's thread, so that cannot happen
    // during this short borrow.
    let state = unsafe { &*ptr };
    state.uia_root.borrow().clone()
}

/// Runs the message loop until `WM_QUIT` and returns its exit code.
pub fn run_message_loop() -> Result<i32> {
    let mut msg = MSG::default();
    loop {
        // SAFETY: `msg` is a local the call fills.
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        match got.0 {
            0 => return Ok(msg.wParam.0 as i32),
            -1 => return Err(Error::from_thread()),
            _ => {
                // SAFETY: `msg` was filled by GetMessageW above.
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

/// Ends the message loop of this thread with `code`.
pub fn quit(code: i32) {
    // SAFETY: plain value.
    unsafe { PostQuitMessage(code) };
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        // SAFETY: for WM_NCCREATE, lParam points to the CREATESTRUCTW of the running
        // CreateWindowExW call, and its lpCreateParams is the `Slot` that `create` keeps alive
        // across that call (or null for a window created elsewhere).
        let slot = unsafe { (*(lparam.0 as *const CREATESTRUCTW)).lpCreateParams } as *const Slot;
        if !slot.is_null() {
            // SAFETY: see above; the slot is only touched on this thread.
            if let Some(state) = unsafe { &*slot }.borrow_mut().take() {
                // SAFETY: stores the pointer; it is released exactly once in WM_NCDESTROY.
                unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(state) as isize) };
            }
        }
        // SAFETY: the arguments are the ones this procedure received.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: reads the user data of the window this procedure was called for.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WindowState;
    if ptr.is_null() {
        // Messages before WM_NCCREATE (WM_GETMINMAXINFO) and after WM_NCDESTROY.
        // SAFETY: the arguments are the ones this procedure received.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` came from `Rc::into_raw` in WM_NCCREATE and the stored reference is released
    // only in WM_NCDESTROY below. Taking a reference of our own first keeps the state alive for
    // this call even if a nested message reaches WM_NCDESTROY meanwhile.
    let state = unsafe {
        Rc::increment_strong_count(ptr);
        Rc::from_raw(ptr)
    };
    let window = Window(hwnd);
    let result = dispatch(&state, window, msg, wparam, lparam);
    if msg == WM_NCDESTROY {
        // SAFETY: clears the stored pointer first, so no later message finds it, then releases
        // the reference stored in WM_NCCREATE exactly once.
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            Rc::decrement_strong_count(ptr);
        }
    }
    result
}

fn dispatch(
    state: &WindowState,
    window: Window,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_GETOBJECT {
        if let Some(result) = uia::on_get_object(state, window, wparam, lparam) {
            return result;
        }
    } else if msg == uia::WM_UIA_QUERY {
        if let Some(result) = uia::on_query(state.handler.accessible(), window, wparam, lparam) {
            return result;
        }
    }
    let handled = state.handler.on_message(window, msg, wparam, lparam);
    if msg == WM_DESTROY {
        uia::on_destroy(state, window);
    }
    match handled {
        Some(result) => result,
        // SAFETY: the arguments are the ones the window procedure received.
        None => unsafe { DefWindowProcW(window.0, msg, wparam, lparam) },
    }
}
