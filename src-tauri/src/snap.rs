//! Docking sticky notes to edges while the person drags them (ADR 0034).
//!
//! On Windows the note's own window is subclassed and answers `WM_MOVING`, the message the system
//! sends during its move loop with the rectangle it is about to give the window. Changing that
//! rectangle in place makes the window follow the edge from the very first frame: no second move
//! afterwards, so nothing trembles. The system builds each proposal on the rectangle the handler
//! changed last (Wine's `dlls/win32u/defwnd.c`, ReactOS's `nonclient.c`), so the handler never
//! docks the proposal: at `WM_ENTERSIZEMOVE` it remembers where the pointer holds the window, and
//! at every `WM_MOVING` it docks the place `pointer minus hold` and writes that, also when nothing
//! docks and while Alt is held (Alt switches docking off for the drag, not the rewriting). A drag
//! by keyboard (`SC_MOVE` without the mouse) is left alone, and a `WM_DPICHANGED` during the drag
//! takes the hold again, since the window's size changed under the pointer. Rectangles are the
//! visible ones (DWM's extended frame bounds), so the invisible shadow border of a window does not
//! open gaps. The sums are `hangar_note_core::snap`; this module reads the monitor's work area,
//! its scale and the other notes' rectangles and writes the answer back.
//!
//! Elsewhere the call does nothing: those platforms are planned, not shipped.

use tauri::{Runtime, WebviewWindow};

/// Starts docking for a sticky note's window. A failure leaves the window as it is.
pub fn attach<R: Runtime>(window: &WebviewWindow<R>) {
    #[cfg(windows)]
    imp::attach(window);
    #[cfg(not(windows))]
    let _ = window;
}

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::sync::{Mutex, PoisonError};

    use hangar_note_core::bounds::Frame;
    use hangar_note_core::snap::{dock, reach, Grip, Margins};
    use tauri::{Runtime, WebviewWindow};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    };
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetWindowRect, IsIconic, IsWindowVisible, SC_MOVE, WM_DPICHANGED,
        WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_MOVING, WM_NCDESTROY, WM_SYSCOMMAND,
    };

    /// The subclass is ours alone; the value only has to differ from the ones tao and wry use.
    const SUBCLASS_ID: usize = 0x484E_534E;

    /// The windows that dock, as raw handles (an `HWND` is not `Send`). Entered on attach, left
    /// when the window is destroyed.
    static NOTES: Mutex<Vec<isize>> = Mutex::new(Vec::new());

    /// Where each window stands in a move.
    static DRAGS: Mutex<Option<HashMap<isize, Drag>>> = Mutex::new(None);

    /// One window's move.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Drag {
        /// `SC_MOVE` came from the keyboard: the move loop starts next and is left alone.
        Keyboard,
        /// The pointer holds the window; docking follows the pointer.
        Mouse(Grip),
        /// The window's size changed under the pointer: the next `WM_MOVING` takes the hold anew.
        Regrip,
    }

    fn notes() -> std::sync::MutexGuard<'static, Vec<isize>> {
        NOTES.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn drags<T>(then: impl FnOnce(&mut HashMap<isize, Drag>) -> T) -> T {
        let mut guard = DRAGS.lock().unwrap_or_else(PoisonError::into_inner);
        then(guard.get_or_insert_with(HashMap::new))
    }

    fn handle(raw: isize) -> HWND {
        HWND(raw as *mut c_void)
    }

    pub fn attach<R: Runtime>(window: &WebviewWindow<R>) {
        let Ok(hwnd) = window.hwnd() else {
            return;
        };
        // Tauri's `HWND` may come from another version of the `windows` crate; the raw value is
        // the same on both.
        let raw = hwnd.0 as isize;
        // A subclass can only be set on the thread that made the window.
        if let Err(error) = window.run_on_main_thread(move || install(raw)) {
            eprintln!("hangar-note: sticky note will not dock: {error}");
        }
    }

    fn install(raw: isize) {
        // SAFETY: called on the thread that created the window (`run_on_main_thread`). The
        // window may have been closed between the request and this call: the system then makes
        // the call fail (it returns FALSE), which is handled below, and nothing is changed.
        // `subclass` has the signature the system expects and lives for the whole program.
        let set = unsafe { SetWindowSubclass(handle(raw), Some(subclass), SUBCLASS_ID, 0) };
        if set.as_bool() {
            let mut all = notes();
            if !all.contains(&raw) {
                all.push(raw);
            }
        } else {
            eprintln!("hangar-note: sticky note will not dock");
        }
    }

    unsafe extern "system" fn subclass(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        let key = hwnd.0 as isize;
        match message {
            WM_SYSCOMMAND => system_command(key, wparam.0),
            WM_ENTERSIZEMOVE => {
                if let Some(grip) = grip_of(hwnd) {
                    drags(|all| {
                        if all.get(&key) != Some(&Drag::Keyboard) {
                            all.insert(key, Drag::Mouse(grip));
                        }
                    });
                }
            }
            WM_DPICHANGED => drags(|all| {
                if matches!(all.get(&key), Some(Drag::Mouse(_))) {
                    all.insert(key, Drag::Regrip);
                }
            }),
            WM_EXITSIZEMOVE => drags(|all| {
                all.remove(&key);
            }),
            WM_MOVING if lparam.0 != 0 => {
                // SAFETY: for `WM_MOVING` the system passes a pointer to a `RECT` that is valid
                // and ours to change for the duration of the call.
                let rect = unsafe { &mut *(lparam.0 as *mut RECT) };
                let written = follow(hwnd, rect);
                // SAFETY: the same window and message, handed on down the chain.
                let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
                // TRUE tells the system the rectangle was changed.
                return if written { LRESULT(1) } else { result };
            }
            WM_NCDESTROY => {
                notes().retain(|raw| *raw != key);
                drags(|all| {
                    all.remove(&key);
                });
                // SAFETY: the subclass this procedure was installed as, removed once as the
                // window ends; the message is still handed on below.
                let _ = unsafe { RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID) };
            }
            _ => {}
        }
        // SAFETY: the same window and message, handed on down the chain.
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }

    /// A move by mouse comes as `SC_MOVE` plus a hit test code (HTCAPTION) in the low nibble; from
    /// the keyboard the nibble is zero, and that move is left alone. A move by mouse also clears
    /// what an earlier move by keyboard left, should its end never have come.
    fn system_command(key: isize, wparam: usize) {
        if (wparam & 0xFFF0) != SC_MOVE as usize {
            return;
        }
        if (wparam & 0xF) == 0 {
            drags(|all| all.insert(key, Drag::Keyboard));
        } else {
            drags(|all| all.remove(&key));
        }
    }

    // The pointer and Alt as the tests make them (per thread, as the window procedure runs on
    // the thread that sends the message), so no test depends on the real mouse or keyboard.
    #[cfg(test)]
    thread_local! {
        static INPUT: std::cell::Cell<Option<((f64, f64), bool)>> =
            const { std::cell::Cell::new(None) };
    }

    /// Whether Alt is held now (the physical key, whichever window has the keyboard).
    fn alt_held() -> bool {
        #[cfg(test)]
        if let Some((_, alt)) = INPUT.with(std::cell::Cell::get) {
            return alt;
        }
        // SAFETY: a plain query of the keyboard state; the top bit of the answer means "down".
        unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) < 0 }
    }

    fn cursor() -> Option<(f64, f64)> {
        #[cfg(test)]
        if let Some((at, _)) = INPUT.with(std::cell::Cell::get) {
            return Some(at);
        }
        let mut at = POINT::default();
        // SAFETY: `at` is a valid `POINT` for the call to write.
        unsafe { GetCursorPos(&mut at) }.ok()?;
        Some((f64::from(at.x), f64::from(at.y)))
    }

    fn frame(rect: &RECT) -> Frame {
        Frame {
            x: f64::from(rect.left),
            y: f64::from(rect.top),
            width: f64::from(rect.right) - f64::from(rect.left),
            height: f64::from(rect.bottom) - f64::from(rect.top),
        }
    }

    /// The window's whole rectangle.
    fn outer_rect(hwnd: HWND) -> Option<RECT> {
        let mut rect = RECT::default();
        // SAFETY: `rect` is valid for the call to write; a window that is gone makes it fail.
        unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
        Some(rect)
    }

    /// The rectangle the eye sees: DWM's extended frame bounds, the whole rectangle without the
    /// shadow border; the whole rectangle where DWM does not answer.
    fn visible_rect(hwnd: HWND) -> Option<RECT> {
        let mut rect = RECT::default();
        // SAFETY: `rect` is a `RECT` of the size given, valid for the call to write; a failure
        // leaves it unused.
        let asked = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut rect).cast::<c_void>(),
                std::mem::size_of::<RECT>() as u32,
            )
        };
        if asked.is_ok() {
            Some(rect)
        } else {
            outer_rect(hwnd)
        }
    }

    /// Where the pointer holds the window now.
    fn grip_of(hwnd: HWND) -> Option<Grip> {
        Some(Grip::hold(cursor()?, &frame(&outer_rect(hwnd)?)))
    }

    /// The work area and the scale of the monitor that shows most of `rect`.
    fn monitor_of(rect: &RECT) -> Option<(Frame, f64)> {
        // SAFETY: `rect` is a valid rectangle; the nearest monitor is always answered while any
        // exists, and a handle of none makes the next call fail.
        let monitor = unsafe { MonitorFromRect(rect, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` is a `MONITORINFO` with its size set, as the call requires.
        if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            return None;
        }
        let (mut dpi_x, mut dpi_y) = (0_u32, 0_u32);
        // SAFETY: both out values are valid for writes; a failure leaves them zero.
        let scale =
            match unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) } {
                Ok(()) if dpi_x > 0 => f64::from(dpi_x) / 96.0,
                _ => 1.0,
            };
        Some((frame(&info.rcWork), scale))
    }

    /// The visible rectangles of the other notes that are in sight: shown, not minimized and not
    /// cloaked (on another virtual desktop).
    fn others(own: HWND) -> Vec<Frame> {
        let all: Vec<isize> = notes().clone();
        all.into_iter()
            .filter(|raw| *raw != own.0 as isize)
            .filter_map(|raw| {
                let other = handle(raw);
                // SAFETY: plain queries of a window handle; a window that is gone makes each
                // of them answer "no" or fail, never fault.
                unsafe {
                    if !IsWindowVisible(other).as_bool() || IsIconic(other).as_bool() {
                        return None;
                    }
                    let mut cloaked = 0_u32;
                    let asked = DwmGetWindowAttribute(
                        other,
                        DWMWA_CLOAKED,
                        (&raw mut cloaked).cast::<c_void>(),
                        std::mem::size_of::<u32>() as u32,
                    );
                    if asked.is_ok() && cloaked != 0 {
                        return None;
                    }
                }
                visible_rect(other).map(|rect| frame(&rect))
            })
            .collect()
    }

    // The invisible border as the tests make it (per thread, like the input above), as a hidden
    // test window has none.
    #[cfg(test)]
    thread_local! {
        static BORDER_OVERRIDE: std::cell::Cell<Option<Margins>> =
            const { std::cell::Cell::new(None) };
    }

    /// The invisible border of the window `hwnd` as it is now.
    fn margins_of(hwnd: HWND) -> Margins {
        #[cfg(test)]
        if let Some(margins) = BORDER_OVERRIDE.with(std::cell::Cell::get) {
            return margins;
        }
        match (outer_rect(hwnd), visible_rect(hwnd)) {
            (Some(outer), Some(visible)) => Margins::between(&frame(&outer), &frame(&visible)),
            _ => Margins::default(),
        }
    }

    /// The rectangle for a window of `size` whose top left corner is `at`, docked unless
    /// `docking` is off. `rect` is the proposal, used for the monitor and the size only.
    pub(super) fn placed(
        rect: &RECT,
        at: (f64, f64),
        margins: &Margins,
        work: &Frame,
        scale: f64,
        others: &[Frame],
        docking: bool,
    ) -> RECT {
        let size = frame(rect);
        let wanted = Frame {
            x: at.0,
            y: at.1,
            ..size
        };
        let (x, y) = if docking {
            dock(&wanted, margins, work, others, reach(scale))
        } else {
            at
        };
        // The sums stay within the monitors' coordinates; `as i32` saturates anyway.
        let (left, top) = (x.round() as i32, y.round() as i32);
        RECT {
            left,
            top,
            right: left.saturating_add(rect.right.saturating_sub(rect.left)),
            bottom: top.saturating_add(rect.bottom.saturating_sub(rect.top)),
        }
    }

    /// Writes the place the pointer asks for, docked, into `rect`; whether it did. A move by
    /// keyboard, or one this module did not see start, is left as the system proposes.
    fn follow(hwnd: HWND, rect: &mut RECT) -> bool {
        let key = hwnd.0 as isize;
        let state = drags(|all| all.get(&key).copied());
        let Some((cursor, grip)) = cursor().zip(match state {
            Some(Drag::Mouse(grip)) => Some(grip),
            Some(Drag::Regrip) => {
                let grip = cursor().map(|at| Grip::hold(at, &frame(rect)));
                if let Some(grip) = grip {
                    drags(|all| all.insert(key, Drag::Mouse(grip)));
                }
                grip
            }
            _ => None,
        }) else {
            return false;
        };
        let Some((work, scale)) = monitor_of(rect) else {
            return false;
        };
        let docking = !alt_held();
        let (margins, others) = if docking {
            (margins_of(hwnd), others(hwnd))
        } else {
            (Margins::default(), Vec::new())
        };
        *rect = placed(
            rect,
            grip.wanted(cursor),
            &margins,
            &work,
            scale,
            &others,
            docking,
        );
        true
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SendMessageW, WINDOW_EX_STYLE, WS_POPUP,
        };

        fn rect(left: i32, top: i32, width: i32, height: i32) -> RECT {
            RECT {
                left,
                top,
                right: left + width,
                bottom: top + height,
            }
        }

        const WORK: Frame = Frame {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1040.0,
        };
        const BORDER: Margins = Margins {
            left: 8.0,
            top: 1.0,
            right: 8.0,
            bottom: 8.0,
        };

        #[test]
        fn a_place_near_an_edge_is_docked_and_keeps_its_size() {
            let moved = placed(
                &rect(0, 0, 320, 240),
                (6.0, 400.0),
                &Margins::default(),
                &WORK,
                1.0,
                &[],
                true,
            );
            assert_eq!(moved, rect(0, 400, 320, 240));
        }

        #[test]
        fn with_docking_off_the_wanted_place_is_written_as_it_is() {
            let free = placed(
                &rect(50, 50, 320, 240),
                (6.0, 400.0),
                &Margins::default(),
                &WORK,
                1.0,
                &[],
                false,
            );
            assert_eq!(free, rect(6, 400, 320, 240));
        }

        #[test]
        fn the_reach_grows_with_the_scale_of_the_monitor() {
            let near = |scale| {
                placed(
                    &rect(0, 0, 480, 360),
                    (14.0, 400.0),
                    &Margins::default(),
                    &WORK,
                    scale,
                    &[],
                    true,
                )
            };
            assert_eq!(near(1.0).left, 14);
            assert_eq!(near(1.5).left, 0);
        }

        #[test]
        fn the_visible_edge_meets_the_screen_edge_with_an_invisible_border() {
            // Whole rectangle at -4: the visible left edge is at 4, 4 px from the screen edge.
            let moved = placed(
                &rect(0, 0, 336, 249),
                (-4.0, 300.0),
                &BORDER,
                &WORK,
                1.0,
                &[],
                true,
            );
            assert_eq!(moved.left + 8, 0);
        }

        #[test]
        fn two_notes_with_invisible_borders_meet_without_a_gap() {
            let other = Frame {
                x: 500.0,
                y: 300.0,
                width: 320.0,
                height: 240.0,
            };
            let moved = placed(
                &rect(0, 0, 336, 249),
                (818.0, 303.0),
                &BORDER,
                &WORK,
                1.0,
                &[other],
                true,
            );
            assert_eq!((moved.left + 8, moved.top + 1), (820, 300));
        }

        fn popup(left: i32, top: i32) -> HWND {
            // SAFETY: a hidden pop-up of the system's own class, made and destroyed on this
            // thread.
            unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    w!("hangar-note snap test"),
                    WS_POPUP,
                    left,
                    top,
                    100,
                    80,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .unwrap()
        }

        /// The pointer is at `(x, y)` and Alt is up for the rest of this test.
        fn pointer(x: f64, y: f64) {
            INPUT.with(|input| input.set(Some(((x, y), false))));
        }

        fn send(window: HWND, message: u32, wparam: usize, lparam: isize) -> isize {
            // SAFETY: a synchronous message to a window of this thread; lparam is a pointer to a
            // `RECT` that outlives the call or zero.
            unsafe { SendMessageW(window, message, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }.0
        }

        /// The real message path: the subclass answers `WM_MOVING` with the place the pointer
        /// asks for, whatever rectangle the system proposes, and docks it.
        #[test]
        fn the_subclass_follows_the_pointer_and_not_the_proposal() {
            let (work, _) = monitor_of(&rect(0, 0, 100, 80)).expect("a monitor");
            let (left, top) = (work.x as i32 + 3, work.y as i32 + 300);
            let window = popup(left, top);
            install(window.0 as isize);
            pointer(f64::from(left) + 40.0, f64::from(top) + 10.0);
            // The pointer has not moved since the hold was taken, so it asks for the place the
            // window has: 3 px from the work area's edge, which docks to the edge.
            send(window, WM_ENTERSIZEMOVE, 0, 0);
            // The proposal is far away and must be ignored.
            let mut proposed = rect(left + 500, top + 500, 100, 80);
            let answer = send(window, WM_MOVING, 0, &raw mut proposed as isize);
            send(window, WM_EXITSIZEMOVE, 0, 0);
            // Not in a move any more: left as proposed, nothing written.
            let mut later = rect(left + 500, top + 500, 100, 80);
            let untouched = send(window, WM_MOVING, 0, &raw mut later as isize);
            // SAFETY: the window made above, destroyed once.
            unsafe { DestroyWindow(window) }.unwrap();
            assert_eq!(answer, 1, "TRUE: the rectangle was written");
            assert_eq!(
                proposed.left, work.x as i32,
                "docked to the work area's edge"
            );
            assert_eq!(proposed.top, top);
            assert_eq!(proposed.right - proposed.left, 100);
            assert_eq!(untouched, 0);
            assert_eq!(later, rect(left + 500, top + 500, 100, 80));
            assert!(
                notes().iter().all(|raw| *raw != window.0 as isize),
                "the window left the list when it was destroyed"
            );
        }

        /// A slow drag in 1 px steps through real `WM_MOVING` messages, the system proposing the
        /// last written rectangle moved by the step (as Wine and ReactOS do): the note is held at
        /// the edge while the pointer is within the reach, and free once it asks for more.
        #[test]
        fn a_slow_drag_in_one_pixel_steps_lets_go_of_the_edge() {
            let (work, _) = monitor_of(&rect(0, 0, 100, 80)).expect("a monitor");
            let (edge, top) = (work.x as i32, work.y as i32 + 300);
            let window = popup(edge + 4, top);
            install(window.0 as isize);
            let (px, py) = (f64::from(edge) + 54.0, f64::from(top) + 10.0);
            pointer(px, py);
            send(window, WM_ENTERSIZEMOVE, 0, 0);
            let mut written = rect(edge + 4, top, 100, 80);
            let mut held = 0;
            let mut free = 0;
            for step in 1..=40 {
                pointer(px + f64::from(step), py);
                // The proposal builds on what was written last.
                let mut proposed = rect(written.left + 1, top, 100, 80);
                let answer = send(window, WM_MOVING, 0, &raw mut proposed as isize);
                assert_eq!(answer, 1, "written at every step");
                let wanted = edge + 4 + step;
                if wanted - edge <= 10 {
                    assert_eq!(proposed.left, edge, "held at the edge at step {step}");
                    held += 1;
                } else {
                    assert_eq!(proposed.left, wanted, "free at step {step}");
                    free += 1;
                }
                assert_eq!(proposed.top, top);
                written = proposed;
            }
            send(window, WM_EXITSIZEMOVE, 0, 0);
            // SAFETY: the window made above, destroyed once.
            unsafe { DestroyWindow(window) }.unwrap();
            assert_eq!((held, free), (6, 34));
        }

        #[test]
        fn alt_writes_the_wanted_place_without_docking() {
            let (work, _) = monitor_of(&rect(0, 0, 100, 80)).expect("a monitor");
            let (edge, top) = (work.x as i32, work.y as i32 + 300);
            let window = popup(edge + 4, top);
            install(window.0 as isize);
            INPUT.with(|input| input.set(Some(((f64::from(edge) + 54.0, f64::from(top)), true))));
            send(window, WM_ENTERSIZEMOVE, 0, 0);
            let mut proposed = rect(edge + 900, top + 50, 100, 80);
            let answer = send(window, WM_MOVING, 0, &raw mut proposed as isize);
            // SAFETY: the window made above, destroyed once.
            unsafe { DestroyWindow(window) }.unwrap();
            assert_eq!(answer, 1);
            assert_eq!((proposed.left, proposed.top), (edge + 4, top));
        }

        #[test]
        fn a_move_by_keyboard_is_left_alone() {
            let (work, _) = monitor_of(&rect(0, 0, 100, 80)).expect("a monitor");
            let window = popup(work.x as i32 + 3, work.y as i32 + 300);
            install(window.0 as isize);
            pointer(0.0, 0.0);
            // Not sent: the system would start its own modal move loop for a real SC_MOVE.
            system_command(window.0 as isize, SC_MOVE as usize);
            send(window, WM_ENTERSIZEMOVE, 0, 0);
            let mut proposed = rect(work.x as i32 + 700, work.y as i32 + 300, 100, 80);
            let answer = send(window, WM_MOVING, 0, &raw mut proposed as isize);
            // SAFETY: the window made above, destroyed once.
            unsafe { DestroyWindow(window) }.unwrap();
            assert_eq!(answer, 0);
            assert_eq!(proposed.left, work.x as i32 + 700);
        }

        #[test]
        fn a_change_of_scale_in_the_move_takes_the_hold_anew() {
            let (work, _) = monitor_of(&rect(0, 0, 100, 80)).expect("a monitor");
            // Places far from every edge, whatever the size of the monitor.
            let at = |fx: f64, fy: f64| {
                (
                    (work.x + work.width * fx) as i32,
                    (work.y + work.height * fy) as i32,
                )
            };
            let (left, top) = at(0.3, 0.3);
            let window = popup(left, top);
            install(window.0 as isize);
            pointer(f64::from(left) + 40.0, f64::from(top) + 10.0);
            send(window, WM_ENTERSIZEMOVE, 0, 0);
            send(window, WM_DPICHANGED, 0, 0);
            // The system proposes a rectangle of the new size at another place; the pointer holds
            // it where it is, so the place asked for is the proposal's own.
            let (new_left, new_top) = at(0.6, 0.5);
            let mut proposed = rect(new_left, new_top, 150, 120);
            send(window, WM_MOVING, 0, &raw mut proposed as isize);
            let first = proposed;
            // The pointer moves on: the window follows by the same distance.
            pointer(f64::from(left) + 65.0, f64::from(top) + 25.0);
            let mut again = rect(0, 0, 150, 120);
            send(window, WM_MOVING, 0, &raw mut again as isize);
            // SAFETY: the window made above, destroyed once.
            unsafe { DestroyWindow(window) }.unwrap();
            assert_eq!(first, rect(new_left, new_top, 150, 120));
            assert_eq!(again, rect(new_left + 25, new_top + 15, 150, 120));
        }

        /// The invisible border of Windows 10 and 11 (8 px at the sides and the bottom, 1 px on
        /// top) through the real message path: the visible edge, not the whole rectangle, docks.
        #[test]
        fn the_subclass_docks_the_visible_edge_of_a_window_with_an_invisible_border() {
            let (work, _) = monitor_of(&rect(0, 0, 100, 80)).expect("a monitor");
            let (left, top) = (work.x as i32 - 8 + 3, work.y as i32 + 300);
            let window = popup(left, top);
            install(window.0 as isize);
            BORDER_OVERRIDE.with(|border| border.set(Some(BORDER)));
            pointer(f64::from(left) + 40.0, f64::from(top) + 10.0);
            send(window, WM_ENTERSIZEMOVE, 0, 0);
            let mut proposed = rect(left, top, 100, 80);
            let answer = send(window, WM_MOVING, 0, &raw mut proposed as isize);
            BORDER_OVERRIDE.with(|border| border.set(None));
            // SAFETY: the window made above, destroyed once.
            unsafe { DestroyWindow(window) }.unwrap();
            assert_eq!(answer, 1);
            // The whole rectangle sits 8 px outside the screen edge, so the visible one meets it.
            assert_eq!(proposed.left, work.x as i32 - 8);
        }

        #[test]
        fn a_move_by_mouse_clears_what_a_move_by_keyboard_left() {
            let (work, _) = monitor_of(&rect(0, 0, 100, 80)).expect("a monitor");
            let window = popup(work.x as i32 + 3, work.y as i32 + 300);
            install(window.0 as isize);
            pointer(
                f64::from(work.x as i32 + 43),
                f64::from(work.y as i32 + 310),
            );
            let key = window.0 as isize;
            // A move by keyboard whose end never came, then one by mouse (HTCAPTION is 2).
            system_command(key, SC_MOVE as usize);
            system_command(key, SC_MOVE as usize | 2);
            send(window, WM_ENTERSIZEMOVE, 0, 0);
            let mut proposed = rect(work.x as i32 + 700, work.y as i32 + 300, 100, 80);
            let answer = send(window, WM_MOVING, 0, &raw mut proposed as isize);
            // SAFETY: the window made above, destroyed once.
            unsafe { DestroyWindow(window) }.unwrap();
            assert_eq!(answer, 1, "the mouse move is followed");
            assert_eq!(proposed.left, work.x as i32, "docked to the edge");
        }
    }
}
