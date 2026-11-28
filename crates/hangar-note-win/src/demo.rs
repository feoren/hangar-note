//! The developer window (`hangar-note-win --demo`) that checks the foundation: a head, text and a
//! button in both color schemes side by side, the system's scheme on the frame and the title
//! bar, DPI changes, keyboard focus, and UI Automation on the self-drawn buttons.
//!
//! Its texts are a developer check, not product UI, and stay in English; product windows take
//! theirs from the shared i18n file.

use std::cell::{Cell, RefCell};
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::PathBuf;
use std::rc::Rc;

use windows::core::{Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    IsIconic, SetForegroundWindow, MINMAXINFO, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE,
    SW_SHOWNORMAL, WINDOW_EX_STYLE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO,
    WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SETFOCUS,
    WM_SETTINGCHANGE, WM_TIMER, WS_OVERLAPPEDWINDOW,
};

use crate::cli::Options;
use crate::dpi::Dpi;
use crate::theme::{metrics, Scheme, SchemeExt, FACES_REGULAR, FACES_SEMIBOLD};
use crate::win::paint::{Canvas, Font, Paint, TextLayout};
use crate::win::system::{self, DpiSetup};
use crate::win::uia::{self, AccessibleHost, ControlType, Element};
use crate::win::window::{self, frame_size, Window, WindowClass, WindowHandler, WindowSpec};

const CLASS: &str = "com.feoren.hangar-note.win.demo";
const TITLE: &str = "Hangar Note native demo";
/// Client size in logical pixels: the default and the smallest.
const CLIENT: (i32, i32) = (720, 340);
const CLIENT_MIN: (i32, i32) = (560, 340);
const EXIT_TIMER: usize = 1;
/// Defined in the Controls part of the bindings, which this crate does not otherwise need.
const WM_MOUSELEAVE: u32 = 0x02a3;

const SAMPLE: &str =
    "Sample text: Grüße, Jörg! Ελληνικά · Русский · 日本語 · 한국어 · 中文, wrapped when narrow.";
const SCHEMES: [Scheme; 2] = [Scheme::Dark, Scheme::Light];

/// Appends measurement and setup lines to the `--log` file.
pub(crate) struct Log(pub(crate) Option<PathBuf>);

impl Log {
    pub(crate) fn line(&self, text: &str) {
        if let Some(path) = &self.0 {
            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
                let _ = writeln!(f, "{text}");
            }
        }
    }
}

struct Fonts {
    title: Font,
    body: Font,
    label: Font,
}

impl Fonts {
    fn new(dpi: Dpi) -> Option<Fonts> {
        let size = dpi.font_height(metrics::FONT_BASE);
        Some(Fonts {
            title: Font::first_installed(&FACES_SEMIBOLD, size, 600)?,
            body: Font::first_installed(&FACES_REGULAR, size, 400)?,
            label: Font::first_installed(&FACES_SEMIBOLD, size, 600)?,
        })
    }
}

struct State {
    dpi: Dpi,
    system: Scheme,
    fonts: Option<Rc<Fonts>>,
    hover: Option<usize>,
    pressed: Option<usize>,
    focus: usize,
    /// Show the focus ring: after keyboard use, not after a click (`:focus-visible`).
    cues: bool,
    counts: [u32; 2],
}

struct Demo {
    log: Log,
    created: Option<u64>,
    dpi_setup: DpiSetup,
    painted: Cell<bool>,
    state: RefCell<State>,
}

/// Where the parts of one panel go, in client device pixels.
struct PanelLayout {
    frame: RECT,
    head: RECT,
    title: RECT,
    tag: RECT,
    text: RECT,
    muted: RECT,
    swatches: [RECT; 5],
    button: RECT,
}

struct Layout {
    strip: RECT,
    panels: [PanelLayout; 2],
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

fn inflate(r: RECT, by: i32) -> RECT {
    rect(r.left - by, r.top - by, r.right + by, r.bottom + by)
}

fn contains(r: &RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

fn layout(client: RECT, dpi: Dpi) -> Layout {
    let px = |v: i32| dpi.px(v);
    let margin = px(metrics::SPACE_2);
    let strip = rect(0, 0, client.right, px(40));
    let top = strip.bottom;
    let bottom = (client.bottom - margin).max(top + px(200));
    let inner = (client.right - 2 * margin - margin).max(px(200));
    let half = inner / 2;
    let panel = |i: i32| -> PanelLayout {
        let left = margin + i * (half + margin);
        let frame = rect(left, top, left + half, bottom);
        let pad = px(metrics::SPACE_2);
        let head = rect(
            frame.left,
            frame.top,
            frame.right,
            frame.top + px(metrics::SIDE_HEAD),
        );
        let tag_w = px(64);
        let title = rect(
            head.left + pad,
            head.top,
            head.right - pad - tag_w,
            head.bottom,
        );
        let tag = rect(
            head.right - pad - tag_w,
            head.top,
            head.right - pad,
            head.bottom,
        );
        let text_top = head.bottom + pad;
        let text = rect(
            frame.left + pad,
            text_top,
            frame.right - pad,
            text_top + px(54),
        );
        let muted = rect(
            text.left,
            text.bottom + px(4),
            text.right,
            text.bottom + px(24),
        );
        let dot = px(12);
        let dots_top = muted.bottom + px(metrics::SPACE_2);
        let swatches = std::array::from_fn(|k| {
            let x = text.left + k as i32 * (dot + px(metrics::SPACE_1));
            rect(x, dots_top, x + dot, dots_top + dot)
        });
        let button_top = dots_top + dot + px(metrics::SPACE_3);
        let button = rect(
            text.left,
            button_top,
            (text.left + px(168)).min(text.right),
            button_top + px(32),
        );
        PanelLayout {
            frame,
            head,
            title,
            tag,
            text,
            muted,
            swatches,
            button,
        }
    };
    Layout {
        strip,
        panels: [panel(0), panel(1)],
    }
}

fn label(count: u32) -> String {
    match count {
        0 => "Press me".to_string(),
        1 => "Pressed once".to_string(),
        n => format!("Pressed {n} times"),
    }
}

impl Demo {
    fn fonts(&self) -> Option<Rc<Fonts>> {
        let mut s = self.state.borrow_mut();
        if s.fonts.is_none() {
            s.fonts = Fonts::new(s.dpi).map(Rc::new);
        }
        s.fonts.clone()
    }

    fn hit(&self, window: Window, lparam: LPARAM) -> Option<usize> {
        let p = POINT {
            x: (lparam.0 & 0xffff) as i16 as i32,
            y: ((lparam.0 >> 16) & 0xffff) as i16 as i32,
        };
        let dpi = self.state.borrow().dpi;
        let l = layout(window.client_rect(), dpi);
        l.panels.iter().position(|panel| contains(&panel.button, p))
    }

    fn press(&self, window: Window, index: usize) {
        let (old, new) = {
            let mut s = self.state.borrow_mut();
            let old = label(s.counts[index]);
            s.counts[index] += 1;
            (old, label(s.counts[index]))
        };
        window.invalidate();
        // Raised after the borrow ends: a client may call back into `elements` right away.
        let id = index as u32 + 1;
        uia::raise_invoked(window, id);
        uia::raise_name_changed(window, id, &old, &new);
    }

    fn paint(&self, window: Window) {
        let fonts = self.fonts();
        let paint = Paint::begin(window);
        let canvas = paint.canvas();
        let s = self.state.borrow();
        let client = window.client_rect();
        let l = layout(client, s.dpi);
        let sys = s.system.tokens();
        canvas.fill_rect(client, sys.bg);
        if let Some(fonts) = &fonts {
            let setup = match self.dpi_setup {
                DpiSetup::Manifest => "PerMonitorV2 (manifest)",
                DpiSetup::Runtime => "PerMonitorV2 (runtime)",
                DpiSetup::Unavailable => "system scaled",
            };
            let line = format!(
                "System scheme: {} · {} DPI ({} %) · {}",
                s.system.name(),
                s.dpi.get(),
                s.dpi.percent(),
                setup
            );
            let strip = rect(
                l.strip.left + s.dpi.px(metrics::SPACE_2),
                l.strip.top,
                l.strip.right - s.dpi.px(metrics::SPACE_2),
                l.strip.bottom,
            );
            canvas.text(&line, strip, &fonts.body, sys.muted, TextLayout::Left);
            for (i, (panel, scheme)) in l.panels.iter().zip(SCHEMES).enumerate() {
                self.paint_panel(&canvas, window, &s, fonts, panel, scheme, i);
            }
        }
        drop(s);
        drop(paint);
        if !self.painted.replace(true) {
            if let Some(created) = self.created {
                let ms = system::filetime_now().saturating_sub(created) as f64 / 10_000.0;
                self.log.line(&format!("t_first_paint_ms={ms:.2}"));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_panel(
        &self,
        canvas: &Canvas<'_>,
        window: Window,
        s: &State,
        fonts: &Fonts,
        p: &PanelLayout,
        scheme: Scheme,
        index: usize,
    ) {
        let t = scheme.tokens();
        let dpi = s.dpi;
        let radius = dpi.px(metrics::RADIUS);
        let line = dpi.line(1);
        canvas.fill_round_rect(p.frame, radius, t.bg);
        // The head: a rounded rectangle in the panel color whose lower corners are covered
        // again by the body, then the line under it.
        let head_ext = rect(
            p.head.left,
            p.head.top,
            p.head.right,
            p.head.bottom + radius,
        );
        canvas.fill_round_rect(head_ext, radius, t.panel);
        canvas.fill_rect(
            rect(
                p.head.left,
                p.head.bottom,
                p.head.right,
                p.head.bottom + radius,
            ),
            t.bg,
        );
        canvas.fill_rect(
            rect(
                p.head.left,
                p.head.bottom - line,
                p.head.right,
                p.head.bottom,
            ),
            t.border,
        );
        canvas.stroke_round_rect(p.frame, radius, line, t.border);
        canvas.text(
            "Hangar Note",
            p.title,
            &fonts.title,
            t.text,
            TextLayout::Left,
        );
        canvas.text(
            scheme.name(),
            p.tag,
            &fonts.body,
            t.muted,
            TextLayout::Center,
        );
        canvas.text(SAMPLE, p.text, &fonts.body, t.text, TextLayout::Wrap);
        canvas.text(
            "Muted text, then accent, ok, drive, warn and danger:",
            p.muted,
            &fonts.body,
            t.muted,
            TextLayout::Left,
        );
        for (dot, color) in p
            .swatches
            .iter()
            .zip([t.accent, t.ok, t.drive, t.warn, t.danger])
        {
            canvas.fill_ellipse(*dot, color);
        }
        let hot = s.hover == Some(index) || s.pressed == Some(index);
        let fill = if hot { t.primary_hover } else { t.primary };
        canvas.fill_round_rect(p.button, radius, fill);
        canvas.text(
            &label(s.counts[index]),
            p.button,
            &fonts.label,
            t.on_primary,
            TextLayout::Center,
        );
        if s.cues && s.focus == index && window.has_focus() {
            let gap = dpi.px(metrics::FOCUS_OFFSET);
            let ring = dpi.line(metrics::FOCUS_RING);
            canvas.stroke_round_rect(
                inflate(p.button, gap + ring),
                radius + gap + ring,
                ring,
                t.accent,
            );
        }
    }

    fn on_key(&self, window: Window, key: u16) -> bool {
        if key == VK_TAB.0 {
            // SAFETY: plain key code; the high bit tells whether Shift is down.
            let shift = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
            let focus = {
                let mut s = self.state.borrow_mut();
                let n = SCHEMES.len();
                s.focus = if shift {
                    (s.focus + n - 1) % n
                } else {
                    (s.focus + 1) % n
                };
                s.cues = true;
                s.focus
            };
            window.invalidate();
            uia::raise_focus_changed(window, focus as u32 + 1);
            return true;
        }
        if key == VK_SPACE.0 || key == VK_RETURN.0 {
            let focus = {
                let mut s = self.state.borrow_mut();
                s.cues = true;
                s.focus
            };
            self.press(window, focus);
            return true;
        }
        false
    }
}

impl WindowHandler for Demo {
    fn on_message(
        &self,
        window: Window,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match msg {
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_PAINT => {
                self.paint(window);
                Some(LRESULT(0))
            }
            WM_GETMINMAXINFO => {
                if lparam.0 != 0 {
                    let dpi = self.state.borrow().dpi;
                    let (w, h) = frame_size(
                        CLIENT_MIN.0,
                        CLIENT_MIN.1,
                        WS_OVERLAPPEDWINDOW,
                        WINDOW_EX_STYLE(0),
                        dpi,
                    );
                    // SAFETY: for WM_GETMINMAXINFO, lParam points to a MINMAXINFO that Windows
                    // owns for the length of this message.
                    let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                    info.ptMinTrackSize = POINT { x: w, y: h };
                }
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                {
                    let mut s = self.state.borrow_mut();
                    s.dpi = Dpi::from_dpichanged_wparam(wparam.0);
                    s.fonts = None;
                }
                if lparam.0 != 0 {
                    // SAFETY: for WM_DPICHANGED, lParam points to the suggested window rectangle.
                    let suggested = unsafe { *(lparam.0 as *const RECT) };
                    let _ = window.set_bounds(&suggested);
                }
                self.log
                    .line(&format!("dpi_changed={}", self.state.borrow().dpi.get()));
                window.invalidate();
                Some(LRESULT(0))
            }
            WM_SETTINGCHANGE => {
                let area = PCWSTR(lparam.0 as *const u16);
                // SAFETY: for WM_SETTINGCHANGE a non-null lParam is a NUL-terminated string that
                // lives while the message is handled.
                let color_set =
                    !area.is_null() && crate::theme::is_color_set_change(unsafe { area.as_wide() });
                if color_set {
                    let scheme = system::system_scheme();
                    self.state.borrow_mut().system = scheme;
                    system::set_dark_title_bar(window, scheme == Scheme::Dark);
                    self.log.line(&format!("scheme_changed={}", scheme.name()));
                    window.invalidate();
                }
                None
            }
            WM_MOUSEMOVE => {
                let hit = self.hit(window, lparam);
                let changed = {
                    let mut s = self.state.borrow_mut();
                    let changed = s.hover != hit;
                    s.hover = hit;
                    changed
                };
                if changed {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: window.hwnd(),
                        dwHoverTime: 0,
                    };
                    // SAFETY: `track` is a filled local.
                    let _ = unsafe { TrackMouseEvent(&mut track) };
                    window.invalidate();
                }
                Some(LRESULT(0))
            }
            WM_MOUSELEAVE => {
                self.state.borrow_mut().hover = None;
                window.invalidate();
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                if let Some(i) = self.hit(window, lparam) {
                    {
                        let mut s = self.state.borrow_mut();
                        s.pressed = Some(i);
                        s.focus = i;
                        s.cues = false;
                    }
                    // SAFETY: our own window takes the mouse until the button goes up.
                    unsafe { SetCapture(window.hwnd()) };
                    window.invalidate();
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let pressed = self.state.borrow_mut().pressed.take();
                // SAFETY: no arguments; harmless if the capture is not ours.
                let _ = unsafe { ReleaseCapture() };
                if let Some(i) = pressed {
                    if self.hit(window, lparam) == Some(i) {
                        self.press(window, i);
                    }
                    window.invalidate();
                }
                Some(LRESULT(0))
            }
            WM_KEYDOWN => self.on_key(window, wparam.0 as u16).then_some(LRESULT(0)),
            WM_SETFOCUS => {
                window.invalidate();
                let focus = self.state.borrow().focus;
                uia::raise_focus_changed(window, focus as u32 + 1);
                Some(LRESULT(0))
            }
            WM_KILLFOCUS => {
                window.invalidate();
                Some(LRESULT(0))
            }
            WM_TIMER if wparam.0 == EXIT_TIMER => {
                window.kill_timer(EXIT_TIMER);
                let _ = window.destroy();
                Some(LRESULT(0))
            }
            WM_DESTROY => {
                window::quit(0);
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    fn accessible(&self) -> Option<&dyn AccessibleHost> {
        Some(self)
    }
}

impl AccessibleHost for Demo {
    fn elements(&self, window: Window) -> Vec<Element> {
        let Ok(s) = self.state.try_borrow() else {
            return Vec::new();
        };
        let l = layout(window.client_rect(), s.dpi);
        let has_focus = window.has_focus();
        l.panels
            .iter()
            .zip(SCHEMES)
            .enumerate()
            .map(|(i, (panel, scheme))| Element {
                id: i as u32 + 1,
                control: ControlType::Button,
                name: label(s.counts[i]),
                automation_id: format!("demo.button.{}", scheme.name()),
                rect: panel.button,
                enabled: true,
                focused: has_focus && s.focus == i,
            })
            .collect()
    }

    fn invoke(&self, window: Window, id: u32) -> bool {
        let index = id as usize;
        if !(1..=2).contains(&index) || self.state.try_borrow_mut().is_err() {
            return false;
        }
        self.press(window, index - 1);
        true
    }

    fn focus(&self, window: Window, id: u32) -> bool {
        let index = id as usize;
        let Ok(mut s) = self.state.try_borrow_mut() else {
            return false;
        };
        if !(1..=2).contains(&index) {
            return false;
        }
        s.focus = index - 1;
        s.cues = true;
        drop(s);
        window.invalidate();
        true
    }
}

/// `OleInitialize` for the UI thread (UI Automation and, from M1 on, RichEdit's drag and drop);
/// undone when dropped.
pub(crate) struct Ole;

impl Ole {
    pub(crate) fn init() -> Result<Ole> {
        // SAFETY: called once on this thread before any window; undone in `drop`.
        unsafe { OleInitialize(None) }?;
        Ok(Ole)
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: pairs the successful OleInitialize of `init` on the same thread.
        unsafe { OleUninitialize() };
    }
}

/// Opens the demo window and runs until it closes.
pub fn run(options: &Options, dpi_setup: DpiSetup) -> Result<i32> {
    let _ole = Ole::init()?;
    let log = Log(options.log.clone());
    log.line(&format!("dpi_setup={dpi_setup:?}"));
    let class = WindowClass::register(CLASS)?;
    let scheme = system::system_scheme();
    let demo = Rc::new(Demo {
        log,
        created: system::process_created(),
        dpi_setup,
        painted: Cell::new(false),
        state: RefCell::new(State {
            dpi: Dpi::BASE,
            system: scheme,
            fonts: None,
            hover: None,
            pressed: None,
            focus: 0,
            cues: false,
            counts: [0, 0],
        }),
    });
    let window = window::create(
        &class,
        &WindowSpec {
            title: TITLE,
            style: WS_OVERLAPPEDWINDOW,
            ex_style: WINDOW_EX_STYLE(0),
            parent: None,
            bounds: None,
        },
        demo.clone(),
    )?;
    // The window was created on the monitor Windows chose; size it for that monitor's DPI.
    let dpi = window.dpi();
    demo.state.borrow_mut().dpi = dpi;
    let (w, h) = frame_size(
        CLIENT.0,
        CLIENT.1,
        WS_OVERLAPPEDWINDOW,
        WINDOW_EX_STYLE(0),
        dpi,
    );
    // Keeps the place Windows chose (its default cascade), only the size changes.
    let place = window.window_rect();
    let _ = window.set_bounds(&rect(place.left, place.top, place.left + w, place.top + h));
    let dark_bar = system::set_dark_title_bar(window, scheme == Scheme::Dark);
    if let Some(fonts) = demo.fonts() {
        demo.log.line(&format!(
            "faces regular={:?} semibold={:?}",
            fonts.body.face(),
            fonts.title.face()
        ));
    }
    demo.log.line(&format!(
        "hwnd={} dpi={} scheme={} dark_title_bar={dark_bar}",
        window.hwnd().0 as isize,
        dpi.get(),
        scheme.name()
    ));
    window.show(if options.background {
        SW_SHOWNOACTIVATE
    } else {
        SW_SHOWNORMAL
    });

    let receiver_log = Log(options.log.clone());
    let (_receiver_class, _receiver) =
        crate::win::instance::create_receiver(Box::new(move |args: Vec<String>| {
            receiver_log.line(&format!("forwarded={args:?}"));
            if args.iter().any(|a| a == "--background") {
                return;
            }
            bring_to_front(window.hwnd());
        }))?;

    if let Some(ms) = options.exit_after_ms {
        window.set_timer(EXIT_TIMER, ms);
    }
    window::run_message_loop()
}

pub(crate) fn bring_to_front(hwnd: HWND) {
    let window = Window::from_hwnd(hwnd);
    // SAFETY: plain handle.
    let minimized = unsafe { IsIconic(hwnd) }.as_bool();
    window.show(if minimized { SW_RESTORE } else { SW_SHOW });
    // SAFETY: plain handle; allowed because the second start called AllowSetForegroundWindow.
    let _ = unsafe { SetForegroundWindow(hwnd) };
}
