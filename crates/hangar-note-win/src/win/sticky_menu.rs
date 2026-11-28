//! The menu of a sticky note as a window of its own: a child of the sticky note over its editor
//! (the editor clips itself against it), drawn with GDI, with the keys of the WAI-ARIA menu and a
//! UI Automation tree of its own (a Menu with RadioButton entries for the colors and MenuItem
//! entries for the rest). Its layout and keys are `crate::sticky_menu`; what an entry does is the
//! sticky note's ([`Sticky::menu_choose`]).
//!
//! A child window keeps the sticky note active while the menu has the keyboard, so the note
//! neither loses its focus ring nor saves on a blur; the menu closes when its focus goes anywhere
//! else (a click outside, Alt+Tab), as the Tauri menu does on a click outside.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use hangar_note_core::meta::NoteColor;
use hangar_note_core::settings::Look;
use hangar_note_core::ui::colors::{swatch_color, Scheme};
use windows::core::Result;
use windows::Win32::Foundation::{LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, HWND_TOP, SWP_NOACTIVATE, WINDOW_EX_STYLE, WM_APP, WM_ERASEBKGND, WM_GETDLGCODE,
    WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WS_CHILD,
    WS_CLIPSIBLINGS, WS_VISIBLE,
};

use super::editor::key_press;
use super::icons::draw_icon;
use super::paint::{Font, Paint, TextLayout};
use super::sticky::Sticky;
use super::uia::{self, AccessibleHost, Action, ControlType, Element, RootInfo};
use super::window::{self, Window, WindowClass, WindowHandler, WindowSpec};
use crate::dpi::Dpi;
use crate::editor_view::Rect;
use crate::icons::Icon;
use crate::shortcuts::menu_key;
use crate::sticky_menu::{
    item_enabled, menu_layout, menu_step, MenuItem, MenuLayout, MenuSetup, MenuStep, CHECK_WIDTH,
    DOT, ITEM_GAP, ITEM_PAD_X, ITEM_RADIUS, MENU_RADIUS,
};
use crate::theme::{Color, SchemeExt, FACES_REGULAR};

pub const CLASS: &str = "com.feoren.hangar-note.win.sticky-menu";
/// `WM_MOUSELEAVE`, in the Controls part of the bindings.
const WM_MOUSELEAVE: u32 = 0x02a3;
/// `DLGC_WANTALLKEYS`: Tab and Escape reach the menu.
const DLGC_WANTALLKEYS: isize = 0x0004;
/// Posted to itself when the focus left, so the menu is not destroyed inside `WM_KILLFOCUS`.
const WM_MENU_LEFT: u32 = WM_APP + 0x3d0;
/// `.menu-item` and `.menu-heading` text sizes in the sticky note: 14 px, 12 px.
const ITEM_FONT: f32 = 14.0;
const HEADING_FONT: f32 = 12.0;

/// What the menu shows, from its sticky note.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuInfo {
    pub setup: MenuSetup,
    pub color: NoteColor,
    pub on_top: bool,
    /// The entries' names, in the order of [`crate::sticky_menu::menu_items`].
    pub labels: Vec<String>,
    pub heading: String,
    pub name: String,
    pub look: Look,
    pub scheme: Scheme,
    pub dpi: Dpi,
    /// The sticky note's client width.
    pub width: i32,
}

struct Fonts {
    item: Option<Font>,
    heading: Option<Font>,
}

struct State {
    info: MenuInfo,
    items: Vec<MenuItem>,
    layout: MenuLayout,
    focused: Option<usize>,
    hover: Option<usize>,
    pressed: Option<usize>,
    /// The focus ring shows after keyboard use.
    cues: bool,
    fonts: Option<Rc<Fonts>>,
}

pub struct MenuPopup {
    sticky: Weak<Sticky>,
    window: Cell<Option<Window>>,
    s: RefCell<State>,
}

fn rect_of(r: Rect) -> RECT {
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

/// `top` at `percent` over the opaque `base`, as `color-mix` gives it.
fn mix(top: Color, percent: u8, base: Color) -> Color {
    Color::rgba(top.r, top.g, top.b, percent).over(base)
}

impl MenuPopup {
    /// Opens the menu over `parent`; `focus` puts the keyboard on the first (`Some(false)`) or the
    /// last (`Some(true)`) entry, `None` leaves it for the mouse (the first entry still takes
    /// the system focus, so the keys work at once, as `focusFirstItem` does).
    pub fn open(
        sticky: &Rc<Sticky>,
        class: &WindowClass,
        parent: Window,
        info: MenuInfo,
        focus_last: Option<bool>,
    ) -> Result<Rc<MenuPopup>> {
        let items = crate::sticky_menu::menu_items(info.setup);
        let layout = menu_layout(&items, info.width, info.look, info.dpi);
        let first = items.iter().position(|&i| item_enabled(i, info.setup));
        let last = items.iter().rposition(|&i| item_enabled(i, info.setup));
        let focused = if focus_last == Some(true) {
            last
        } else {
            first
        };
        let popup = Rc::new(MenuPopup {
            sticky: Rc::downgrade(sticky),
            window: Cell::new(None),
            s: RefCell::new(State {
                info,
                items,
                layout,
                focused,
                hover: None,
                pressed: None,
                cues: focus_last.is_some(),
                fonts: None,
            }),
        });
        let bounds = rect_of(popup.s.borrow().layout.window);
        let window = window::create(
            class,
            &WindowSpec {
                title: "",
                style: WS_CHILD | WS_CLIPSIBLINGS | WS_VISIBLE,
                ex_style: WINDOW_EX_STYLE(0),
                parent: Some(parent.hwnd()),
                bounds: Some(bounds),
            },
            popup.clone(),
        )?;
        popup.window.set(Some(window));
        popup.place();
        // SAFETY: a live child window of this thread.
        let _ = unsafe { SetFocus(Some(window.hwnd())) };
        if let Some(index) = popup.s.borrow().focused {
            let id = popup.s.borrow().items[index].element_id();
            uia::raise_focus_changed(window, id);
        }
        Ok(popup)
    }

    pub fn window(&self) -> Option<Window> {
        self.window.get()
    }

    /// Moves the window to its layout, rounds its corners and keeps it above the editor.
    fn place(&self) {
        let Some(window) = self.window.get() else {
            return;
        };
        let (rect, radius) = {
            let s = self.s.borrow();
            (rect_of(s.layout.window), s.info.dpi.px(MENU_RADIUS))
        };
        // SAFETY: plain values on a live child window; the region belongs to the window once set.
        unsafe {
            let _ = SetWindowPos(
                window.hwnd(),
                Some(HWND_TOP),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOACTIVATE,
            );
            let region = CreateRoundRectRgn(
                0,
                0,
                rect.right - rect.left + 1,
                rect.bottom - rect.top + 1,
                2 * radius,
                2 * radius,
            );
            SetWindowRgn(window.hwnd(), Some(region), true);
        }
        window.invalidate();
    }

    /// The sticky note changed what the menu shows (a color, "Keep on top", a language, a size).
    pub fn update(&self, info: MenuInfo) {
        {
            let mut s = self.s.borrow_mut();
            if s.info.dpi != info.dpi {
                s.fonts = None;
            }
            s.items = crate::sticky_menu::menu_items(info.setup);
            s.layout = menu_layout(&s.items, info.width, info.look, info.dpi);
            if s.focused.is_some_and(|f| f >= s.items.len()) {
                s.focused = None;
            }
            s.info = info;
        }
        self.place();
    }

    pub fn destroy(&self) {
        if let Some(window) = self.window.take() {
            let _ = window.destroy();
        }
    }

    /// The entry with the keyboard focus, for the developer probe.
    pub fn focused(&self) -> Option<MenuItem> {
        let s = self.s.borrow();
        s.focused.and_then(|i| s.items.get(i).copied())
    }

    pub fn items(&self) -> Vec<MenuItem> {
        self.s.borrow().items.clone()
    }

    fn fonts(&self) -> Rc<Fonts> {
        let mut s = self.s.borrow_mut();
        let dpi = s.info.dpi;
        s.fonts
            .get_or_insert_with(|| {
                Rc::new(Fonts {
                    item: Font::first_installed(&FACES_REGULAR, dpi.font_height(ITEM_FONT), 400),
                    heading: Font::first_installed(
                        &FACES_REGULAR,
                        dpi.font_height(HEADING_FONT),
                        400,
                    ),
                })
            })
            .clone()
    }

    fn choose(&self, index: usize) {
        let (item, enabled) = {
            let s = self.s.borrow();
            match s.items.get(index) {
                Some(&item) => (item, item_enabled(item, s.info.setup)),
                None => return,
            }
        };
        if !enabled {
            return;
        }
        if let Some(window) = self.window.get() {
            uia::raise_invoked(window, item.element_id());
        }
        if let Some(sticky) = self.sticky.upgrade() {
            sticky.menu_choose(item);
        }
    }

    fn on_key(&self, vk: u16) {
        let press = key_press(vk);
        let (key, mods) = menu_key(&press);
        let step = {
            let s = self.s.borrow();
            menu_step(key, mods, &s.items, &s.info.labels, s.info.setup, s.focused)
        };
        match step {
            MenuStep::Focus(index) => {
                let id = {
                    let mut s = self.s.borrow_mut();
                    s.focused = Some(index);
                    s.cues = true;
                    s.items[index].element_id()
                };
                if let Some(window) = self.window.get() {
                    uia::raise_focus_changed(window, id);
                    window.invalidate();
                }
            }
            MenuStep::Choose => {
                self.s.borrow_mut().cues = true;
                let focused = self.s.borrow().focused;
                if let Some(index) = focused {
                    self.choose(index);
                }
            }
            MenuStep::Close => {
                if let Some(sticky) = self.sticky.upgrade() {
                    sticky.menu_closed(true);
                }
            }
            MenuStep::Leave { backward } => {
                if let Some(sticky) = self.sticky.upgrade() {
                    sticky.menu_leave(backward);
                }
            }
            MenuStep::None => {}
        }
    }

    fn paint(&self, window: Window) {
        let fonts = self.fonts();
        let paint = Paint::begin(window);
        let canvas = paint.canvas();
        let s = self.s.borrow();
        let tokens = s.info.scheme.tokens();
        let dpi = s.info.dpi;
        let client = window.client_rect();
        let border = dpi.line(1);
        let radius = dpi.px(MENU_RADIUS);
        canvas.fill_rect(client, tokens.panel_raised);
        canvas.stroke_round_rect(client, radius, border, tokens.border);
        if let Some(font) = fonts.heading.as_ref() {
            canvas.text(
                &s.info.heading,
                rect_of(s.layout.heading),
                font,
                tokens.muted,
                TextLayout::Left,
            );
        }
        for line in &s.layout.separators {
            canvas.fill_rect(rect_of(*line), tokens.border);
        }
        let has_focus = window.has_focus();
        for (index, &(item, rect)) in s.layout.items.iter().enumerate() {
            let enabled = item_enabled(item, s.info.setup);
            let hot = enabled && (s.hover == Some(index) || s.pressed == Some(index));
            let ring = s.cues && has_focus && s.focused == Some(index);
            let r = rect_of(rect);
            match item {
                MenuItem::Swatch(color) => {
                    let center = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                    let circle = |d: i32| RECT {
                        left: center.0 - d / 2,
                        top: center.1 - d / 2,
                        right: center.0 - d / 2 + d,
                        bottom: center.1 - d / 2 + d,
                    };
                    let chosen = color == s.info.color;
                    if chosen {
                        // Rings of 2 px in the menu's tone and 2 px in the text color.
                        canvas.fill_ellipse(circle(dpi.px(DOT + 8)), tokens.text);
                        canvas.fill_ellipse(circle(dpi.px(DOT + 4)), tokens.panel_raised);
                    }
                    let grow = if hot { dpi.px(2) } else { 0 };
                    let dot = circle(dpi.px(DOT) + grow);
                    let fill: Color = swatch_color(color).into();
                    let fill = if enabled {
                        fill
                    } else {
                        mix(fill, 50, tokens.panel_raised)
                    };
                    canvas.fill_ellipse(dot, tokens.swatch_border);
                    let inner = RECT {
                        left: dot.left + border,
                        top: dot.top + border,
                        right: dot.right - border,
                        bottom: dot.bottom - border,
                    };
                    canvas.fill_ellipse(inner, fill);
                    if chosen {
                        // The dots show the light tone in both themes: a dark check mark.
                        let check = circle(dpi.px(12));
                        draw_icon(&canvas, Icon::Check, check, Color::hex(0x1f2328));
                    }
                    if ring {
                        canvas.stroke_round_rect(
                            r,
                            (r.right - r.left) / 2,
                            dpi.line(2),
                            tokens.accent,
                        );
                    }
                }
                _ => {
                    if hot {
                        canvas.fill_round_rect(r, dpi.px(ITEM_RADIUS), tokens.hover);
                    }
                    let text_color = match (item, enabled) {
                        (_, false) => mix(tokens.text, 50, tokens.panel_raised),
                        (MenuItem::Delete, true) => tokens.danger,
                        _ => tokens.text,
                    };
                    let check_left = r.left + dpi.px(ITEM_PAD_X);
                    let check = RECT {
                        left: check_left,
                        top: r.top,
                        right: check_left + dpi.px(CHECK_WIDTH),
                        bottom: r.bottom,
                    };
                    if item == MenuItem::OnTop && s.info.on_top {
                        let size = dpi.px(14);
                        let mid = (check.top + check.bottom) / 2;
                        let icon = RECT {
                            left: check.left + (dpi.px(CHECK_WIDTH) - size) / 2,
                            top: mid - size / 2,
                            right: check.left + (dpi.px(CHECK_WIDTH) - size) / 2 + size,
                            bottom: mid - size / 2 + size,
                        };
                        draw_icon(&canvas, Icon::Check, icon, tokens.accent);
                    }
                    let label = RECT {
                        left: check.right + dpi.px(ITEM_GAP),
                        top: r.top,
                        right: r.right - dpi.px(ITEM_PAD_X),
                        bottom: r.bottom,
                    };
                    if let (Some(font), Some(text)) =
                        (fonts.item.as_ref(), s.info.labels.get(index))
                    {
                        canvas.text(text, label, font, text_color, TextLayout::Left);
                    }
                    if ring {
                        canvas.stroke_round_rect(
                            r,
                            dpi.px(ITEM_RADIUS),
                            dpi.line(2),
                            tokens.accent,
                        );
                    }
                }
            }
        }
    }
}

impl WindowHandler for MenuPopup {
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
            WM_GETDLGCODE => Some(LRESULT(DLGC_WANTALLKEYS)),
            WM_KEYDOWN => {
                self.on_key(wparam.0 as u16);
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                let (x, y) = point_of(lparam);
                let hit = self.s.borrow().layout.item_at(x, y);
                self.s.borrow_mut().hover = hit;
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: window.hwnd(),
                    dwHoverTime: 0,
                };
                // SAFETY: a filled local.
                let _ = unsafe { TrackMouseEvent(&mut track) };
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
                let hit = self.s.borrow().layout.item_at(x, y);
                self.s.borrow_mut().pressed = hit;
                window.invalidate();
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let (x, y) = point_of(lparam);
                let pressed = self.s.borrow_mut().pressed.take();
                window.invalidate();
                let hit = self.s.borrow().layout.item_at(x, y);
                if let (Some(index), true) = (pressed, pressed == hit) {
                    {
                        let mut s = self.s.borrow_mut();
                        s.cues = false;
                        s.focused = Some(index);
                    }
                    self.choose(index);
                }
                Some(LRESULT(0))
            }
            WM_KILLFOCUS => {
                let _ = window.post(WM_MENU_LEFT, WPARAM(0), LPARAM(0));
                window.invalidate();
                None
            }
            WM_MENU_LEFT => {
                if !window.has_focus() {
                    if let Some(sticky) = self.sticky.upgrade() {
                        sticky.menu_closed(false);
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

impl AccessibleHost for MenuPopup {
    fn elements(&self, window: Window) -> Vec<Element> {
        let Ok(s) = self.s.try_borrow() else {
            return Vec::new();
        };
        let has_focus = window.has_focus();
        s.layout
            .items
            .iter()
            .enumerate()
            .map(|(index, &(item, rect))| {
                let (control, action) = match item {
                    MenuItem::Swatch(color) => (
                        ControlType::RadioButton,
                        Action::Select(color == s.info.color),
                    ),
                    MenuItem::OnTop => (ControlType::MenuItem, Action::Toggle(s.info.on_top)),
                    MenuItem::AllNotes | MenuItem::Delete => {
                        (ControlType::MenuItem, Action::Invoke)
                    }
                };
                Element {
                    id: item.element_id(),
                    control,
                    action,
                    name: s.info.labels.get(index).cloned().unwrap_or_default(),
                    automation_id: item.automation_id(),
                    rect: rect_of(rect),
                    enabled: item_enabled(item, s.info.setup),
                    focused: has_focus && s.focused == Some(index),
                    focusable: true,
                    live: None,
                }
            })
            .collect()
    }

    fn invoke(&self, _window: Window, id: u32) -> bool {
        let index = {
            let Ok(s) = self.s.try_borrow() else {
                return false;
            };
            match s.items.iter().position(|i| i.element_id() == id) {
                Some(index) if item_enabled(s.items[index], s.info.setup) => index,
                _ => return false,
            }
        };
        self.choose(index);
        true
    }

    fn focus(&self, window: Window, id: u32) -> bool {
        let Ok(mut s) = self.s.try_borrow_mut() else {
            return false;
        };
        let Some(index) = s.items.iter().position(|i| i.element_id() == id) else {
            return false;
        };
        s.focused = Some(index);
        s.cues = true;
        drop(s);
        // SAFETY: plain handle of this thread's window.
        let _ = unsafe { SetFocus(Some(window.hwnd())) };
        uia::raise_focus_changed(window, id);
        window.invalidate();
        true
    }

    fn root(&self, _window: Window) -> Option<RootInfo> {
        let s = self.s.try_borrow().ok()?;
        Some(RootInfo {
            control: ControlType::Menu,
            name: s.info.name.clone(),
        })
    }
}

pub fn register() -> Result<WindowClass> {
    WindowClass::register(CLASS)
}
