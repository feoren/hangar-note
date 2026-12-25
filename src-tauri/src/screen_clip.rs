//! A part of the screen as a note (ADR 0066), Windows only. The key combination, the tray or the
//! command search start it; the rules (geometry, states, crop, the note) are the core's
//! (`hangar_note_core::screen_clip`), this module does the Windows calls.
//!
//! The app's own windows are cloaked, the screen is copied once into memory (GDI), and a window of
//! this module over all monitors shows that still picture darkened while the person drags the
//! area. Escape, the right button or leaving the window cancel. Only the chosen area is encoded
//! and stored; the rest of the picture is dropped with the window. No picture goes to a WebView,
//! to the clipboard, to a temporary file or over the network.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::{AppHandle, Manager as _, Runtime};

/// Set while a selection is running: a second press does nothing.
#[derive(Debug, Default)]
pub struct Busy(Arc<AtomicBool>);

/// Gives the selection free again, also when the thread unwinds.
struct Running(Arc<AtomicBool>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Starts the selection on a thread of its own, so neither the thread that receives the keys nor
/// the main thread waits for the person.
pub fn take<R: Runtime>(app: &AppHandle<R>) {
    if !hangar_note_core::screen_clip::available() {
        return;
    }
    let Some(busy) = app.try_state::<Busy>() else {
        return;
    };
    if busy.0.swap(true, Ordering::SeqCst) {
        return;
    }
    let running = Running(Arc::clone(&busy.0));
    let app = app.clone();
    let started = std::thread::Builder::new()
        .name("screen-clip".into())
        .spawn(move || {
            let _running = running;
            #[cfg(windows)]
            win::run(&app);
            #[cfg(not(windows))]
            let _ = app;
        });
    if let Err(error) = started {
        eprintln!("hangar-note: no screen selection: {error}");
    }
}

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use hangar_note_core::access::{Access, AccessGate};
    use hangar_note_core::capture;
    use hangar_note_core::desktop::quiet_signal;
    use hangar_note_core::i18n::{Key, Language, Translator};
    use hangar_note_core::images::MAX_IMAGE_BYTES;
    use hangar_note_core::notes::NoteFolder;
    use hangar_note_core::screen_clip::{
        self, crop, dimmed, hint_height, Point, Rect, Selection, SelectionEvent,
    };
    use hangar_note_core::service::NotesService;
    use hangar_note_core::settings::SettingsStore;
    use tauri::{AppHandle, Emitter as _, Manager as _, Runtime};
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapEncoder, BitmapPixelFormat};
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_CLOAK};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush,
        DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect, GdiFlush, GetDC,
        GetMonitorInfoW, InvalidateRect, MonitorFromPoint, ReleaseDC, SelectObject, SetBkMode,
        SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, CLIP_DEFAULT_PRECIS,
        DEFAULT_CHARSET, DEFAULT_PITCH, DEFAULT_QUALITY, DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER,
        DT_NOPREFIX, DT_SINGLELINE, FW_NORMAL, HBITMAP, HDC, HGDIOBJ, MONITORINFO,
        MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE, VK_RETURN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
        GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IsWindow,
        LoadCursorW, PostQuitMessage, RegisterClassExW, SetForegroundWindow, SetTimer,
        SetWindowLongPtrW, ShowWindow, TranslateMessage, GWLP_USERDATA, IDC_CROSS, MSG,
        SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOW,
        WA_INACTIVE, WM_ACTIVATE, WM_DESTROY, WM_DISPLAYCHANGE, WM_ERASEBKGND, WM_KEYDOWN,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    use crate::{image_text, windows as app_windows};

    const CLASS: PCWSTR = w!("HangarNoteScreenClip");
    /// How long the desktop may take to be composed without the cloaked windows.
    const SETTLE: Duration = Duration::from_millis(250);
    /// How often the window looks whether it lost the keyboard, in milliseconds.
    const WATCH_MS: u32 = 100;
    /// A selection nobody ends goes by itself.
    const GIVE_UP: Duration = Duration::from_secs(120);
    /// The hub's event for a note that could not be made, with the error's code.
    const FAILED_EVENT: &str = "screen-clip-failed";

    /// The app's windows kept out of the copy of the screen until drop. Cloaked, not hidden: a
    /// window the app hides or shows meanwhile (a locked note, a project's sticky note) stays as
    /// the app left it.
    struct Cloaked(Vec<HWND>);

    fn cloak(hwnd: HWND, on: bool) -> bool {
        let value = windows::core::BOOL::from(on);
        // SAFETY: a window handle of this process (a gone one only makes the call fail); the
        // attribute is one BOOL, its size given.
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_CLOAK,
                std::ptr::from_ref(&value).cast(),
                size_of::<windows::core::BOOL>() as u32,
            )
        }
        .is_ok()
    }

    impl Cloaked {
        fn own_windows<R: Runtime>(app: &AppHandle<R>) -> Self {
            let cloaked = app
                .webview_windows()
                .values()
                .filter_map(|window| window.hwnd().ok())
                .map(|raw| HWND(raw.0))
                .filter(|hwnd| cloak(*hwnd, true))
                .collect();
            Self(cloaked)
        }
    }

    impl Drop for Cloaked {
        fn drop(&mut self) {
            for hwnd in &self.0 {
                if !twice(|| cloak(*hwnd, false)) {
                    eprintln!("hangar-note: a window stays invisible after the screen selection");
                }
            }
        }
    }

    /// Whether `work` succeeded, tried a second time after a failure.
    fn twice(mut work: impl FnMut() -> bool) -> bool {
        work() || work()
    }

    /// A top down 32 bit picture in memory with its device context.
    struct Picture {
        dc: HDC,
        bitmap: HBITMAP,
        before: HGDIOBJ,
        bits: *mut u8,
        length: usize,
    }

    impl Picture {
        fn new(screen: HDC, width: i32, height: i32) -> Option<Self> {
            let length = usize::try_from(width)
                .ok()?
                .checked_mul(usize::try_from(height).ok()?)?
                .checked_mul(4)?;
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    // Negative: the first row is the top one.
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            // SAFETY: `info` describes a plain 32 bit DIB; `bits` receives the pointer to its
            // memory, which lives as long as the bitmap. Every failure frees what was made.
            unsafe {
                let dc = CreateCompatibleDC(Some(screen));
                if dc.is_invalid() {
                    return None;
                }
                let Ok(bitmap) =
                    CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                else {
                    let _ = DeleteDC(dc);
                    return None;
                };
                let before = SelectObject(dc, bitmap.into());
                let picture = Self {
                    dc,
                    bitmap,
                    before,
                    bits: bits.cast(),
                    length,
                };
                (!picture.bits.is_null()).then_some(picture)
            }
        }

        fn pixels(&mut self) -> &mut [u8] {
            // SAFETY: `bits` points at `length` bytes of the DIB section owned by `self`; GDI is
            // flushed before the memory is read, and the borrow of `self` keeps it alive.
            unsafe {
                let _ = GdiFlush();
                std::slice::from_raw_parts_mut(self.bits, self.length)
            }
        }
    }

    impl Drop for Picture {
        fn drop(&mut self) {
            // SAFETY: the objects were made by `new` and are freed once, the bitmap after it was
            // taken out of its context.
            unsafe {
                SelectObject(self.dc, self.before);
                let _ = DeleteObject(self.bitmap.into());
                let _ = DeleteDC(self.dc);
            }
        }
    }

    fn virtual_screen() -> Rect {
        // SAFETY: plain reads of system metrics.
        unsafe {
            Rect::new(
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        }
    }

    /// One copy of every monitor, as the picture and its darkened twin.
    fn capture_screen(frame: Rect) -> Option<(Picture, Picture)> {
        // SAFETY: the screen's device context is released on every way out; the copy goes into a
        // picture of exactly the copied size.
        unsafe {
            let screen = GetDC(None);
            if screen.is_invalid() {
                return None;
            }
            let pictures = (|| {
                let mut bright = Picture::new(screen, frame.width(), frame.height())?;
                let mut dark = Picture::new(screen, frame.width(), frame.height())?;
                BitBlt(
                    bright.dc,
                    0,
                    0,
                    frame.width(),
                    frame.height(),
                    Some(screen),
                    frame.left,
                    frame.top,
                    SRCCOPY | CAPTUREBLT,
                )
                .ok()?;
                let darker = dimmed(bright.pixels());
                dark.pixels().copy_from_slice(&darker);
                Some((bright, dark))
            })();
            ReleaseDC(None, screen);
            pictures
        }
    }

    /// What the selection window's procedure works with.
    struct Overlay {
        frame: Rect,
        selection: Selection,
        bright: Picture,
        dark: Picture,
        buffer: Picture,
        /// The one line saying how to choose and how to leave.
        hint: Vec<u16>,
        /// The monitor the hint stands on.
        hint_on: Rect,
        since: Instant,
    }

    impl Overlay {
        /// Takes `event`; answers whether the selection is over.
        fn take(&mut self, hwnd: HWND, event: SelectionEvent) -> bool {
            self.selection = self.selection.after(event, self.frame);
            // SAFETY: our own window; the whole of it is drawn anew.
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            self.selection.is_over()
        }

        fn paint(&self, target: HDC) {
            let (width, height) = (self.frame.width(), self.frame.height());
            // SAFETY: all three pictures have the size of the window; the brushes are deleted
            // after use.
            unsafe {
                let buffer = self.buffer.dc;
                let _ = BitBlt(
                    buffer,
                    0,
                    0,
                    width,
                    height,
                    Some(self.dark.dc),
                    0,
                    0,
                    SRCCOPY,
                );
                if let Some(shown) = self.selection.shown(self.frame) {
                    let (x, y) = (shown.left - self.frame.left, shown.top - self.frame.top);
                    let _ = BitBlt(
                        buffer,
                        x,
                        y,
                        shown.width(),
                        shown.height(),
                        Some(self.bright.dc),
                        x,
                        y,
                        SRCCOPY,
                    );
                    // A light and a dark line, so the edge shows on every background.
                    for (grow, color) in [(1, 0x00ff_ffff), (2, 0x0000_0000)] {
                        let brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(color));
                        let edge = RECT {
                            left: x - grow,
                            top: y - grow,
                            right: x + shown.width() + grow,
                            bottom: y + shown.height() + grow,
                        };
                        FrameRect(buffer, &edge, brush);
                        let _ = DeleteObject(brush.into());
                    }
                }
                if self.selection == Selection::default() {
                    self.draw_hint();
                }
                let _ = BitBlt(target, 0, 0, width, height, Some(buffer), 0, 0, SRCCOPY);
            }
        }

        /// The hint near the top of its monitor, light on a dark box.
        fn draw_hint(&self) {
            let mut text = self.hint.clone();
            let (width, height) = (self.hint_on.width(), self.hint_on.height());
            // SAFETY: draws into the memory picture only; the fonts and the brush made here are
            // taken out of the context and deleted before the block ends.
            unsafe {
                let dc = self.buffer.dc;
                let make = |font_height: i32| {
                    CreateFontW(
                        -font_height,
                        0,
                        0,
                        0,
                        FW_NORMAL.0 as i32,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET,
                        OUT_DEFAULT_PRECIS,
                        CLIP_DEFAULT_PRECIS,
                        DEFAULT_QUALITY,
                        u32::from(DEFAULT_PITCH.0),
                        w!("Segoe UI"),
                    )
                };
                let measure = |text: &mut [u16]| {
                    let mut size = RECT::default();
                    DrawTextW(
                        dc,
                        text,
                        &mut size,
                        DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
                    );
                    size
                };
                // Measured at the size wished for, then made smaller if the line is too wide.
                let probe = hint_height(width, height, 0, 1);
                let mut font = make(probe);
                let before = SelectObject(dc, font.into());
                let mut size = measure(&mut text);
                let height = hint_height(width, height, size.right - size.left, probe);
                if height < probe {
                    let smaller = make(height);
                    SelectObject(dc, smaller.into());
                    let _ = DeleteObject(font.into());
                    font = smaller;
                    size = measure(&mut text);
                }
                let width = size.right - size.left;
                let left = self.hint_on.left - self.frame.left + (self.hint_on.width() - width) / 2;
                let top = self.hint_on.top - self.frame.top + height * 2;
                let mut line = RECT {
                    left,
                    top,
                    right: left + width,
                    bottom: top + size.bottom - size.top,
                };
                let back = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x0020_2020));
                let pad = height / 2;
                FillRect(
                    dc,
                    &RECT {
                        left: line.left - pad,
                        top: line.top - pad,
                        right: line.right + pad,
                        bottom: line.bottom + pad,
                    },
                    back,
                );
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, windows::Win32::Foundation::COLORREF(0x00ff_ffff));
                DrawTextW(
                    dc,
                    &mut text,
                    &mut line,
                    DT_CENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
                SelectObject(dc, before);
                let _ = DeleteObject(font.into());
                let _ = DeleteObject(back.into());
            }
        }

        /// The screen position of a mouse message: its client coordinates, which are signed.
        fn point(&self, lparam: LPARAM) -> Point {
            let low = (lparam.0 & 0xffff) as u16 as i16;
            let high = ((lparam.0 >> 16) & 0xffff) as u16 as i16;
            Point {
                x: self.frame.left + i32::from(low),
                y: self.frame.top + i32::from(high),
            }
        }
    }

    /// The monitor under the pointer, for choosing all of it with Enter.
    fn monitor_under_pointer() -> Option<Rect> {
        // SAFETY: both structures are plain out parameters with their size set.
        unsafe {
            let mut at = POINT::default();
            GetCursorPos(&mut at).ok()?;
            let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return None;
            }
            let area = info.rcMonitor;
            Some(Rect {
                left: area.left,
                top: area.top,
                right: area.right,
                bottom: area.bottom,
            })
        }
    }

    unsafe extern "system" fn procedure(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        // Before the pointer is looked at: it is already taken away when the window is destroyed.
        if message == WM_DESTROY {
            // SAFETY: ends the message loop of this thread.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        // SAFETY: null, or the `RefCell` that `select` borrows from its caller for longer than the
        // window lives; it is set to null before the window goes. Only shared references are made
        // from it, and every message arrives on the thread that owns it.
        let cell =
            unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<Overlay>).as_ref() };
        // Windows calls in here again from some calls; such a message finds the overlay in use and
        // gets the default handling.
        let Some(mut overlay) = cell.and_then(|cell| cell.try_borrow_mut().ok()) else {
            // SAFETY: the default handling of a message of our own window.
            return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        };
        let over = match message {
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                // SAFETY: paired Begin and End on our own window.
                unsafe {
                    let target = BeginPaint(hwnd, &mut paint);
                    overlay.paint(target);
                    let _ = EndPaint(hwnd, &paint);
                }
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_LBUTTONDOWN => {
                let at = overlay.point(lparam);
                let over = overlay.take(hwnd, SelectionEvent::Press(at));
                // SAFETY: keeps the mouse with this window while the button is held.
                unsafe { SetCapture(hwnd) };
                over
            }
            WM_MOUSEMOVE => {
                let at = overlay.point(lparam);
                overlay.take(hwnd, SelectionEvent::Move(at))
            }
            WM_LBUTTONUP => {
                let at = overlay.point(lparam);
                // SAFETY: gives back the capture taken above; the message this sends finds the
                // overlay in use.
                let _ = unsafe { ReleaseCapture() };
                overlay.take(hwnd, SelectionEvent::Release(at))
            }
            WM_RBUTTONUP | WM_DISPLAYCHANGE => overlay.take(hwnd, SelectionEvent::Cancel),
            WM_ACTIVATE if (wparam.0 & 0xffff) as u32 == WA_INACTIVE => {
                overlay.take(hwnd, SelectionEvent::Cancel)
            }
            // Bit 30: the key was down already. A held Enter from the menu that started the
            // selection must not choose the screen.
            WM_KEYDOWN if lparam.0 & (1 << 30) != 0 => false,
            WM_KEYDOWN if wparam.0 == usize::from(VK_ESCAPE.0) => {
                overlay.take(hwnd, SelectionEvent::Cancel)
            }
            WM_KEYDOWN if wparam.0 == usize::from(VK_RETURN.0) => monitor_under_pointer()
                .is_some_and(|monitor| overlay.take(hwnd, SelectionEvent::Whole(monitor))),
            // Windows may refuse the foreground: then no key arrives, so Escape is asked for.
            WM_TIMER => {
                // SAFETY: plain reads of the keyboard and the foreground window.
                let escaped = unsafe {
                    GetForegroundWindow() != hwnd && GetAsyncKeyState(i32::from(VK_ESCAPE.0)) < 0
                };
                (escaped || overlay.since.elapsed() > GIVE_UP)
                    && overlay.take(hwnd, SelectionEvent::Cancel)
            }
            _ => {
                drop(overlay);
                // SAFETY: the default handling of a message of our own window.
                return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
            }
        };
        drop(overlay);
        if over {
            // SAFETY: our own window on its own thread. The pointer goes first, so no message of
            // the destruction reaches the overlay.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(hwnd);
            }
        }
        LRESULT(0)
    }

    /// Shows the selection window until the person chose or gave up. `hint` is also its title,
    /// which a screen reader announces.
    fn select(overlay: &RefCell<Overlay>, hint: &str) -> windows::core::Result<()> {
        let frame = overlay.borrow().frame;
        let title = HSTRING::from(hint);
        // SAFETY: the class is registered with a procedure of this module (registering it again
        // only fails); `overlay` outlives the window, and the pointer to it is set to null before
        // the window goes, in the procedure or below.
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_CROSS)?,
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassExW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                CLASS,
                &title,
                WS_POPUP,
                frame.left,
                frame.top,
                frame.width(),
                frame.height(),
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, std::ptr::from_ref(overlay) as isize);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
            SetTimer(Some(hwnd), 1, WATCH_MS, None);
            let mut message = MSG::default();
            // 0 ends the loop (WM_QUIT), -1 is an error.
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            if IsWindow(Some(hwnd)).as_bool() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(hwnd);
            }
        }
        Ok(())
    }

    /// The BGRA picture as a PNG file, as JPEG when the PNG is too large for a note.
    pub(super) fn encode(width: u32, height: u32, pixels: &[u8]) -> windows::core::Result<Vec<u8>> {
        let png = encode_with(BitmapEncoder::PngEncoderId()?, width, height, pixels)?;
        if png.len() <= MAX_IMAGE_BYTES {
            return Ok(png);
        }
        encode_with(BitmapEncoder::JpegEncoderId()?, width, height, pixels)
    }

    fn encode_with(
        encoder: windows::core::GUID,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) -> windows::core::Result<Vec<u8>> {
        let stream = InMemoryRandomAccessStream::new()?;
        let encoder = BitmapEncoder::CreateAsync(encoder, &stream)?.join()?;
        encoder.SetPixelData(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Ignore,
            width,
            height,
            96.0,
            96.0,
            pixels,
        )?;
        encoder.FlushAsync()?.join()?;
        let size = u32::try_from(stream.Size()?).map_err(|_| windows::core::Error::empty())?;
        stream.Seek(0)?;
        let reader = DataReader::CreateDataReader(&stream)?;
        reader.LoadAsync(size)?.join()?;
        let mut bytes = vec![0; size as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok(bytes)
    }

    /// The chosen area as an image file, `None` when the person gave up.
    fn chosen<R: Runtime>(app: &AppHandle<R>) -> Result<Option<Vec<u8>>, &'static str> {
        // SAFETY: changes only this thread, which ends with the selection: every coordinate
        // below is then in physical pixels on every monitor.
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let language = crate::tray::settings_language(app).unwrap_or(Language::En);
        let hint = Translator::new(language).t(Key::ScreenClipHint);
        let cloaked = Cloaked::own_windows(app);
        // SAFETY: waits for the desktop to be composed, without preconditions.
        unsafe {
            let _ = DwmFlush();
        }
        std::thread::sleep(SETTLE);
        let frame = virtual_screen();
        let (bright, dark) = capture_screen(frame).ok_or("capture")?;
        // SAFETY: a memory picture compatible with the dark one.
        let buffer = Picture::new(dark.dc, frame.width(), frame.height()).ok_or("capture")?;
        let overlay = RefCell::new(Overlay {
            frame,
            selection: Selection::default(),
            bright,
            dark,
            buffer,
            hint: hint.encode_utf16().collect(),
            hint_on: monitor_under_pointer().unwrap_or(frame),
            since: Instant::now(),
        });
        select(&overlay, hint).map_err(|_| "window")?;
        drop(cloaked);
        let mut overlay = overlay.into_inner();
        let Selection::Chosen(area) = overlay.selection else {
            return Ok(None);
        };
        let (width, height, pixels) = crop(overlay.bright.pixels(), frame, area).ok_or("crop")?;
        // The rest of the screen goes before anything else happens.
        drop(overlay);
        encode(width, height, &pixels)
            .map(Some)
            .map_err(|_| "encode")
    }

    fn make<R: Runtime>(app: &AppHandle<R>, image: &[u8]) -> Result<String, &'static str> {
        let (Some(service), Some(settings)) = (
            app.try_state::<Arc<NotesService>>(),
            app.try_state::<SettingsStore>(),
        ) else {
            return Err(hangar_note_core::notes::INVALID_CODE);
        };
        let language = crate::tray::settings_language(app).map(|language| language.code());
        screen_clip::clip_note(
            &service,
            image,
            language,
            settings.get().new_note_color,
            capture::local_now(),
        )
        .map_err(|error| error.code())
    }

    /// Whether a message in a window would be seen; unknown counts as not.
    fn can_be_read(visible: Option<bool>, minimized: Option<bool>) -> bool {
        visible == Some(true) && minimized == Some(false)
    }

    /// Says that no note came of it: in the notes area while it can be seen, else with the
    /// quiet sound.
    fn failed<R: Runtime>(app: &AppHandle<R>, code: &str) {
        let seen = app
            .get_webview_window(app_windows::HUB_LABEL)
            .is_some_and(|hub| can_be_read(hub.is_visible().ok(), hub.is_minimized().ok()));
        let told = seen
            && app
                .emit_to(app_windows::HUB_LABEL, FAILED_EVENT, code)
                .is_ok();
        if !told {
            quiet_signal();
        }
    }

    pub(super) fn run<R: Runtime>(app: &AppHandle<R>) {
        // Said before the person drags anything, not after.
        if app
            .try_state::<AccessGate>()
            .is_none_or(|gate| gate.refresh() != Access::Writable)
        {
            eprintln!("hangar-note: no screen selection: the notes are read only");
            failed(app, "read-only");
            return;
        }
        let made = match chosen(app) {
            Ok(None) => return,
            Ok(Some(image)) => make(app, &image),
            Err(step) => Err(step),
        };
        match made {
            Ok(id) => {
                app_windows::notify_hub(app);
                image_text::images_changed(app);
                if let Err(error) = app_windows::peek_sticky(app, &NoteFolder::general(), &id) {
                    eprintln!("hangar-note: the note of the screen area is in the list: {error}");
                }
            }
            Err(code) => {
                eprintln!("hangar-note: no note of the screen area: {code}");
                failed(app, code);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use hangar_note_core::images::{check_size, ImageKind};

        /// Generated pixels only: no test ever copies the screen.
        #[test]
        fn only_a_window_that_is_seen_gets_the_message() {
            assert!(super::can_be_read(Some(true), Some(false)));
            for (visible, minimized) in [
                (Some(true), Some(true)),
                (Some(false), Some(false)),
                (None, Some(false)),
                (Some(true), None),
            ] {
                assert!(!super::can_be_read(visible, minimized));
            }
        }

        #[test]
        fn a_failed_uncloak_is_tried_once_more() {
            let mut tries = 0;
            assert!(super::twice(|| {
                tries += 1;
                tries == 2
            }));
            tries = 0;
            assert!(!super::twice(|| {
                tries += 1;
                false
            }));
            assert_eq!(tries, 2);
        }

        #[test]
        fn generated_pixels_become_a_png_a_note_takes() {
            let pixels: Vec<u8> = (0..8u8)
                .flat_map(|row| (0..16u8).flat_map(move |column| [column * 16, row * 32, 0, 255]))
                .collect();
            let png = encode(16, 8, &pixels).unwrap();
            assert_eq!(ImageKind::of(&png), Some(ImageKind::Png));
            check_size(ImageKind::Png, &png).unwrap();
        }
    }
}
