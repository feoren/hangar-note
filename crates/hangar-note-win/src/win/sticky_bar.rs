//! The formatting bar of a sticky note ("Formatting"): B, I, S, bulleted list and checklist, a
//! window of its own over the bottom of the note, so the Paper pill can float over the text (the
//! editor clips itself against it). Its buttons never take the focus: a click formats the
//! editor's selection and the caret stays where it was. UI Automation sees a ToolBar of Buttons;
//! each button has a tooltip with its shortcut. The layout is `crate::sticky_bottom`.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use hangar_note_core::settings::Look;
use hangar_note_core::ui::colors::NoteTone;
use windows::core::Result;
use windows::Win32::Foundation::{LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, HWND_TOP, MA_NOACTIVATE, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    WINDOW_EX_STYLE, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_PAINT, WS_CHILD, WS_CLIPSIBLINGS,
};

use super::icons::draw_icon;
use super::paint::{Font, Paint, TextLayout};
use super::sticky::Sticky;
use super::tooltip::Tooltips;
use super::uia::{self, AccessibleHost, ControlType, Element, RootInfo};
use super::window::{self, Window, WindowClass, WindowHandler, WindowSpec};
use crate::dpi::Dpi;
use crate::icons::Icon;
use crate::sticky_bottom::{bar_layout, BarLayout, FormatButton, SAVED_FONT_PX, SAVED_PAD_X};
use crate::theme::{Color, FACES_REGULAR, FACES_SEMIBOLD};

pub const CLASS: &str = "com.feoren.hangar-note.win.sticky-bar";
const WM_MOUSELEAVE: u32 = 0x02a3;
/// `.format-bar b, i, s { font-size: 14px }`; the list icons are 16 px.
const LETTER_FONT: f32 = 14.0;
const ICON: i32 = 16;
const RADIUS: i32 = 6;

/// What the bar shows, from its sticky note.
#[derive(Clone, Debug, PartialEq)]
pub struct BarInfo {
    pub look: Look,
    pub tone: NoteTone,
    pub dpi: Dpi,
    /// The buttons' names, in [`FormatButton::ALL`] order.
    pub names: Vec<String>,
    /// Their tooltips, with the shortcut.
    pub tips: Vec<String>,
    /// "Formatting".
    pub name: String,
    /// The save state's words (Hangar look) and whether they say "Not saved".
    pub saved: String,
    pub unsaved: bool,
}

struct Fonts {
    bold: Option<Font>,
    italic: Option<Font>,
    regular: Option<Font>,
    saved: Option<Font>,
    unsaved: Option<Font>,
}

struct State {
    info: BarInfo,
    layout: BarLayout,
    hover: Option<FormatButton>,
    pressed: Option<FormatButton>,
    fonts: Option<Rc<Fonts>>,
    shown: bool,
}

pub struct FormatBar {
    sticky: Weak<Sticky>,
    window: Cell<Option<Window>>,
    tips: RefCell<Option<Tooltips>>,
    s: RefCell<State>,
}

fn rect_of(r: crate::editor_view::Rect) -> RECT {
    RECT {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn point_of(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam.0 & 0xffff) as i16 as i32,
        ((lparam.0 >> 16) & 0xffff) as i16 as i32,
    )
}

fn mix(top: Color, percent: u8, base: Color) -> Color {
    Color::rgba(top.r, top.g, top.b, percent).over(base)
}

impl FormatBar {
    /// Creates the bar, hidden, as a child of `parent` at `rect`.
    pub fn create(
        sticky: &Rc<Sticky>,
        class: &WindowClass,
        parent: Window,
        rect: RECT,
        info: BarInfo,
    ) -> Result<Rc<FormatBar>> {
        let layout = bar_layout(
            info.look,
            rect.right - rect.left,
            rect.bottom - rect.top,
            info.dpi,
        );
        let bar = Rc::new(FormatBar {
            sticky: Rc::downgrade(sticky),
            window: Cell::new(None),
            tips: RefCell::new(None),
            s: RefCell::new(State {
                info,
                layout,
                hover: None,
                pressed: None,
                fonts: None,
                shown: false,
            }),
        });
        let window = window::create(
            class,
            &WindowSpec {
                title: "",
                style: WS_CHILD | WS_CLIPSIBLINGS,
                ex_style: WINDOW_EX_STYLE(0),
                parent: Some(parent.hwnd()),
                bounds: Some(rect),
            },
            bar.clone(),
        )?;
        bar.window.set(Some(window));
        if let Ok(tips) = Tooltips::create(window) {
            let s = bar.s.borrow();
            for (index, &(button, r)) in s.layout.buttons.iter().enumerate() {
                tips.add(
                    button.element_id(),
                    rect_of(r),
                    s.info.tips.get(index).map_or("", String::as_str),
                );
            }
            drop(s);
            *bar.tips.borrow_mut() = Some(tips);
        }
        bar.shape(rect);
        Ok(bar)
    }

    pub fn window(&self) -> Option<Window> {
        self.window.get()
    }

    pub fn is_shown(&self) -> bool {
        self.s.borrow().shown
    }

    /// The Paper pill is round: a window region makes its corners show what lies under it.
    fn shape(&self, rect: RECT) {
        let Some(window) = self.window.get() else {
            return;
        };
        let (look, dpi) = {
            let s = self.s.borrow();
            (s.info.look, s.info.dpi)
        };
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        // SAFETY: a live child window; the region belongs to the window once set, and `None`
        // takes a region away.
        unsafe {
            match look {
                Look::Paper => {
                    let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, h, h);
                    SetWindowRgn(window.hwnd(), Some(region), true);
                }
                Look::Hangar => {
                    SetWindowRgn(window.hwnd(), None, true);
                }
            }
        }
        let _ = dpi;
    }

    /// Moves the bar and shows or hides it, above the editor.
    pub fn place(&self, rect: RECT, shown: bool) {
        let Some(window) = self.window.get() else {
            return;
        };
        let resized = {
            let mut s = self.s.borrow_mut();
            let layout = bar_layout(
                s.info.look,
                rect.right - rect.left,
                rect.bottom - rect.top,
                s.info.dpi,
            );
            let changed = layout != s.layout;
            s.layout = layout;
            s.shown = shown;
            if !shown {
                s.hover = None;
                s.pressed = None;
            }
            changed
        };
        let flags = SWP_NOACTIVATE
            | if shown {
                SWP_SHOWWINDOW
            } else {
                SWP_HIDEWINDOW
            };
        // SAFETY: plain values on a live child window of this thread.
        let _ = unsafe {
            SetWindowPos(
                window.hwnd(),
                Some(HWND_TOP),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                flags,
            )
        };
        if resized {
            self.shape(rect);
            if let Some(tips) = self.tips.borrow().as_ref() {
                for &(button, r) in &self.s.borrow().layout.buttons {
                    tips.set_rect(button.element_id(), rect_of(r));
                }
            }
        }
        window.invalidate();
    }

    /// New words, tones or size from the sticky note.
    pub fn update(&self, info: BarInfo) {
        let tips_changed = {
            let mut s = self.s.borrow_mut();
            if s.info.dpi != info.dpi {
                s.fonts = None;
            }
            let changed = s.info.tips != info.tips;
            s.info = info;
            changed
        };
        if tips_changed {
            if let Some(tips) = self.tips.borrow().as_ref() {
                let s = self.s.borrow();
                for (index, button) in FormatButton::ALL.into_iter().enumerate() {
                    tips.set_text(
                        button.element_id(),
                        s.info.tips.get(index).map_or("", String::as_str),
                    );
                }
            }
        }
        if let Some(window) = self.window.get() {
            window.invalidate();
        }
    }

    pub fn destroy(&self) {
        self.tips.borrow_mut().take();
        if let Some(window) = self.window.take() {
            let _ = window.destroy();
        }
    }

    fn fonts(&self) -> Rc<Fonts> {
        let mut s = self.s.borrow_mut();
        let dpi = s.info.dpi;
        s.fonts
            .get_or_insert_with(|| {
                let h = dpi.font_height(LETTER_FONT);
                Rc::new(Fonts {
                    bold: Font::first_installed(&FACES_SEMIBOLD, h, 700),
                    italic: Font::first_installed_styled(&FACES_REGULAR, h, 400, true),
                    regular: Font::first_installed(&FACES_REGULAR, h, 400),
                    saved: Font::first_installed(
                        &FACES_REGULAR,
                        dpi.font_height(SAVED_FONT_PX),
                        400,
                    ),
                    unsaved: Font::first_installed(
                        &FACES_SEMIBOLD,
                        dpi.font_height(SAVED_FONT_PX),
                        600,
                    ),
                })
            })
            .clone()
    }

    fn press(&self, button: FormatButton) {
        if let Some(window) = self.window.get() {
            uia::raise_invoked(window, button.element_id());
        }
        if let Some(sticky) = self.sticky.upgrade() {
            sticky.format(button.action());
        }
    }

    /// Presses a button as a click would, for the developer probe.
    pub fn click(&self, button: FormatButton) {
        self.press(button);
    }

    fn paint(&self, window: Window) {
        let fonts = self.fonts();
        let paint = Paint::begin(window);
        let canvas = paint.canvas();
        let s = self.s.borrow();
        let dpi = s.info.dpi;
        let tone = s.info.tone;
        let header: Color = tone.header.into();
        let text: Color = tone.text.into();
        let muted: Color = tone.muted.into();
        let client = window.client_rect();
        canvas.fill_rect(client, header);
        for &(button, rect) in &s.layout.buttons {
            let r = rect_of(rect);
            let hot = s.hover == Some(button) || s.pressed == Some(button);
            if hot {
                let percent = if s.pressed == Some(button) { 20 } else { 12 };
                let radius = match s.info.look {
                    Look::Hangar => dpi.px(RADIUS),
                    Look::Paper => (r.right - r.left) / 2,
                };
                canvas.fill_round_rect(r, radius, mix(text, percent, header));
            }
            let color = if hot { text } else { muted };
            let icon = |icon: Icon| {
                let size = dpi.px(ICON);
                let left = (r.left + r.right - size) / 2;
                let top = (r.top + r.bottom - size) / 2;
                draw_icon(
                    &canvas,
                    icon,
                    RECT {
                        left,
                        top,
                        right: left + size,
                        bottom: top + size,
                    },
                    color,
                );
            };
            match button {
                FormatButton::Bold => {
                    if let Some(font) = fonts.bold.as_ref() {
                        canvas.text("B", r, font, color, TextLayout::Center);
                    }
                }
                FormatButton::Italic => {
                    if let Some(font) = fonts.italic.as_ref() {
                        canvas.text("I", r, font, color, TextLayout::Center);
                    }
                }
                FormatButton::Strike => {
                    if let Some(font) = fonts.regular.as_ref() {
                        canvas.text("S", r, font, color, TextLayout::Center);
                        let (w, _) = font.measure("S", None);
                        let mid = ((r.top + r.bottom) / 2) as f32 + dpi.px(1) as f32 * 0.5;
                        let cx = (r.left + r.right) as f32 / 2.0;
                        let half = w as f32 / 2.0 + dpi.px(1) as f32;
                        canvas.line(
                            (cx - half, mid),
                            (cx + half, mid),
                            dpi.line(1) as f32,
                            color,
                        );
                    }
                }
                FormatButton::Bullet => icon(Icon::Bullet),
                FormatButton::Task => icon(Icon::Task),
            }
        }
        if let Some(saved) = s.layout.saved {
            let r = rect_of(saved);
            let inner = RECT {
                left: r.left + dpi.px(SAVED_PAD_X),
                right: r.right - dpi.px(SAVED_PAD_X),
                ..r
            };
            let (font, color) = if s.info.unsaved {
                (fonts.unsaved.as_ref(), text)
            } else {
                (fonts.saved.as_ref(), muted)
            };
            if let Some(font) = font {
                canvas.text(&s.info.saved, inner, font, color, TextLayout::Right);
            }
        }
    }
}

impl WindowHandler for FormatBar {
    fn on_message(
        &self,
        window: Window,
        msg: u32,
        _wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match msg {
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_PAINT => {
                self.paint(window);
                Some(LRESULT(0))
            }
            // A click never activates through the bar; the note's own activation keeps the
            // editor's focus.
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_MOUSEMOVE => {
                let (x, y) = point_of(lparam);
                let hit = self.s.borrow().layout.button_at(x, y);
                self.s.borrow_mut().hover = hit;
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: window.hwnd(),
                    dwHoverTime: 0,
                };
                // SAFETY: a filled local.
                let _ = unsafe { TrackMouseEvent(&mut track) };
                if let Some(sticky) = self.sticky.upgrade() {
                    sticky.pointer_over();
                }
                window.invalidate();
                Some(LRESULT(0))
            }
            WM_MOUSELEAVE => {
                self.s.borrow_mut().hover = None;
                window.invalidate();
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point_of(lparam);
                let hit = self.s.borrow().layout.button_at(x, y);
                self.s.borrow_mut().pressed = hit;
                if hit.is_some() {
                    // SAFETY: our own window takes the mouse until the button goes up.
                    unsafe { SetCapture(window.hwnd()) };
                }
                window.invalidate();
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let pressed = self.s.borrow_mut().pressed.take();
                // SAFETY: no arguments; harmless if the capture is not ours.
                let _ = unsafe { ReleaseCapture() };
                window.invalidate();
                let (x, y) = point_of(lparam);
                if let Some(button) = pressed {
                    if self.s.borrow().layout.button_at(x, y) == Some(button) {
                        self.press(button);
                    }
                }
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    fn accessible(&self) -> Option<&dyn AccessibleHost> {
        Some(self)
    }
}

impl AccessibleHost for FormatBar {
    fn elements(&self, _window: Window) -> Vec<Element> {
        let Ok(s) = self.s.try_borrow() else {
            return Vec::new();
        };
        s.layout
            .buttons
            .iter()
            .enumerate()
            .map(|(index, &(button, rect))| Element {
                focusable: false,
                ..Element::button(
                    button.element_id(),
                    s.info.names.get(index).cloned().unwrap_or_default(),
                    button.automation_id().to_owned(),
                    rect_of(rect),
                )
            })
            .collect()
    }

    fn invoke(&self, _window: Window, id: u32) -> bool {
        match FormatButton::from_element_id(id) {
            Some(button) if self.s.try_borrow_mut().is_ok() => {
                self.press(button);
                true
            }
            _ => false,
        }
    }

    fn focus(&self, _window: Window, _id: u32) -> bool {
        // The buttons never take the focus; the selection stays in the editor.
        false
    }

    fn root(&self, _window: Window) -> Option<RootInfo> {
        let s = self.s.try_borrow().ok()?;
        Some(RootInfo {
            control: ControlType::ToolBar,
            name: s.info.name.clone(),
        })
    }
}

pub fn register() -> Result<WindowClass> {
    WindowClass::register(CLASS)
}
