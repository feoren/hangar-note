//! The sticky note window (milestone M1b): one frameless window per note on the desktop, the
//! native counterpart of `src/NoteWindow.tsx` and the sticky parts of `src-tauri/src/windows.rs`.
//!
//! - **Frame.** A pop-up with a sizing frame whose non-client area is taken away
//!   (`WM_NCCALCSIZE`), so the whole window is the note; `WM_NCHITTEST` gives the resize edges, the
//!   head as drag area and the buttons (`sticky_view::hit_test`). DWM keeps its shadow (a frame
//!   of one pixel extended into the client area) and rounds the corners on Windows 11.
//! - **Head.** 36 px in the note's head tone: title, checklist progress, +, close, drawn with GDI;
//!   room is kept for the menu "…" and the Drive sign of M1c. The buttons have hover and press,
//!   a tooltip, keyboard focus with a ring after keyboard use, and UI Automation (`win::uia`).
//! - **Editor.** `win::editor` fills the rest; a notice line sits under it when something is wrong.
//! - **Saving.** `ui::saver` 500 ms after the last keystroke on the window's timer, at once on blur
//!   and close; the version of `ui::note_file` goes with every write and a refusal blocks further
//!   saves. Every file call runs on the worker (`win::worker`); the answers come back through the
//!   app.
//!
//! State lives in `RefCell`s that are never borrowed across a call into the editor, Windows or the
//! app: each of them may call back into this window.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::{Rc, Weak};

use hangar_note_core::bounds;
use hangar_note_core::i18n::Key;
use hangar_note_core::meta::{NoteColor, NoteLook, MAX_SIDE};
use hangar_note_core::notes::{NoteFolder, CHANGED_CODE, MAX_NOTE_BYTES};
use hangar_note_core::service::{NoteKey, OpenedNote, ServiceError};
use hangar_note_core::settings::Look;
use hangar_note_core::ui::colors::{note_tone, NoteTone, Scheme};
use hangar_note_core::ui::leave_anyway::LeaveAnyway;
use hangar_note_core::ui::note_file::NoteFile;
use hangar_note_core::ui::note_text::{checklist_progress, ChecklistProgress};
use hangar_note_core::ui::saver::{SaveState, Saver, SAVE_DELAY_MS};
use hangar_note_core::ui::titles::{next_auto_title, sticky_window_title};
use windows::core::{Result, BOOL, PCWSTR};
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_CLOAK,
    DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{RedrawWindow, RDW_ALLCHILDREN, RDW_INVALIDATE, RDW_UPDATENOW};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    IsIconic, IsZoomed, SetForegroundWindow, SetWindowPos, SetWindowTextW, HTCAPTION, HTCLIENT,
    HWND_NOTOPMOST, HWND_TOPMOST, MINMAXINFO, SC_MAXIMIZE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, WA_INACTIVE, WINDOW_STYLE, WM_ACTIVATE,
    WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_DPICHANGED, WM_ENDSESSION, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NOTIFY, WM_PAINT,
    WM_QUERYENDSESSION, WM_SETFOCUS, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCOMMAND, WM_TIMER,
    WM_WINDOWPOSCHANGED, WS_CLIPCHILDREN, WS_EX_APPWINDOW, WS_EX_TOPMOST, WS_MINIMIZEBOX, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME,
};

use super::app::App;
use super::editor::{key_press, Editor, EditorEvents, EditorSetup};
use super::monitors::monitors;
use super::paint::{Font, Paint, TextLayout};
use super::tooltip::Tooltips;
use super::uia::{self, AccessibleHost, ControlType, Element};
use super::window::{self, Window, WindowClass, WindowHandler, WindowSpec};
use super::{system, wide};
use crate::dpi::{sticky_min_size, Dpi};
use crate::shortcuts::{head_key, shortcut_label, HeadKey, NoteAction};
use crate::sticky_view::{
    areas, close_step, default_position, edge_at, head_layout, hit_test, next_focus, to_device,
    to_logical, CloseInput, CloseStep, Edge, FocusSpot, HeadButton, HeadLayout, HeadParts, Hit,
    Notice, NoticeState, Rect,
};
use crate::theme::{metrics, Color, FACES_REGULAR, FACES_SEMIBOLD};

/// The class of every sticky note window.
pub const CLASS: &str = "com.feoren.hangar-note.win.sticky";
const EDITOR_ID: u16 = 100;
const SAVE_TIMER: usize = 1;
const PLACE_TIMER: usize = 2;
const PROGRESS_TIMER: usize = 3;
/// `BOUNDS_DELAY` of the Tauri app: a place is kept 500 ms after the last move.
const PLACE_DELAY_MS: u32 = 500;
/// `PROGRESS_DELAY_MS` of `src/NoteWindow.tsx`.
const PROGRESS_DELAY_MS: u32 = 250;
/// `WM_MOUSELEAVE`, in the Controls part of the bindings.
const WM_MOUSELEAVE: u32 = 0x02a3;
/// `DWMWCP_ROUND`.
const CORNER_ROUND: u32 = 2;
/// The padding of the notice line around its sentence.
const NOTICE_PAD_X: i32 = 12;
const NOTICE_PAD_Y: i32 = 8;
const NOTICE_FONT: f32 = 13.0;
/// `.note-head-progress`: 12 px in `--mono`.
const PROGRESS_FONT: f32 = 12.0;
const FACES_MONO: [&str; 3] = ["Cascadia Mono", "Cascadia Code", "Consolas"];
/// Add (U+E710) and ChromeClose (U+E8BB) of the Windows icon fonts, the line icons of
/// `src/icons.tsx` at the size of a 16 px icon.
const FACES_ICONS: [&str; 2] = ["Segoe Fluent Icons", "Segoe MDL2 Assets"];
const ADD_GLYPH: &str = "\u{e710}";
const CLOSE_GLYPH: &str = "\u{e8bb}";
const ICON_FONT: f32 = 13.0;
const CLOSE_ICON_FONT: f32 = 10.0;

/// Where a close stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Closing {
    No,
    /// Waits for the running write.
    Waiting,
    /// The last job went to the worker; the window goes with its answer.
    Finishing,
}

struct HeadFonts {
    title: Option<Font>,
    progress: Option<Font>,
    icon: Option<Font>,
    close_icon: Option<Font>,
    notice: Option<Font>,
}

impl HeadFonts {
    fn new(dpi: Dpi) -> HeadFonts {
        HeadFonts {
            title: Font::first_installed(
                &FACES_SEMIBOLD,
                dpi.font_height(metrics::FONT_STICKY),
                600,
            ),
            progress: Font::first_installed(&FACES_MONO, dpi.font_height(PROGRESS_FONT), 400),
            icon: Font::first_installed(&FACES_ICONS, dpi.font_height(ICON_FONT), 400),
            close_icon: Font::first_installed(&FACES_ICONS, dpi.font_height(CLOSE_ICON_FONT), 400),
            notice: Font::first_installed(&FACES_REGULAR, dpi.font_height(NOTICE_FONT), 400),
        }
    }
}

struct State {
    title: String,
    auto_titled: bool,
    color: NoteColor,
    on_top: bool,
    /// The text as the editor last reported it.
    text: String,
    file: NoteFile,
    saver: Saver,
    leave: LeaveAnyway,
    progress: ChecklistProgress,
    notices: NoticeState,
    closing: Closing,
    dpi: Dpi,
    scheme: Scheme,
    look: Look,
    fonts: Option<Rc<HeadFonts>>,
    hover: Option<HeadButton>,
    pressed: Option<HeadButton>,
    /// The button that has the focus while the window itself has it.
    focused: Option<HeadButton>,
    /// Where the focus goes back to when the window is activated again.
    restore: Option<FocusSpot>,
    /// Show the focus ring: after keyboard use, not after a click (`:focus-visible`).
    cues: bool,
    shown: bool,
    place_pending: bool,
    /// Set while the editor takes a text from the file, so that text is not saved back.
    loading: bool,
}

/// One sticky note window.
pub struct Sticky {
    app: Weak<App>,
    key: NoteKey,
    folder: NoteFolder,
    writable: bool,
    window: Cell<Option<Window>>,
    editor: RefCell<Option<Editor>>,
    tips: RefCell<Option<Tooltips>>,
    s: RefCell<State>,
}

/// The editor's events for its sticky note.
struct Events(Weak<Sticky>);

impl EditorEvents for Events {
    fn text_changed(&self, text: &str) {
        if let Some(sticky) = self.0.upgrade() {
            sticky.on_text(text);
        }
    }

    fn action(&self, action: NoteAction) {
        if let Some(sticky) = self.0.upgrade() {
            match action {
                NoteAction::NewNote => sticky.new_note(),
                NoteAction::Leave => sticky.focus_spot(None, true),
                _ => {}
            }
        }
    }

    fn tab_out(&self, backward: bool) {
        if let Some(sticky) = self.0.upgrade() {
            let next = next_focus(FocusSpot::Editor, backward, sticky.writable);
            sticky.focus_spot(Some(next), true);
        }
    }

    fn focus_changed(&self, focused: bool) {
        if let Some(sticky) = self.0.upgrade() {
            if !focused {
                sticky.on_blur();
            }
        }
    }

    fn is_resize_edge(&self, screen_x: i32, screen_y: i32) -> bool {
        self.0
            .upgrade()
            .is_some_and(|sticky| sticky.edge_at_screen(screen_x, screen_y).is_some())
    }
}

/// The style of every sticky note: a pop-up with a sizing frame (taken away again in
/// `WM_NCCALCSIZE`), a system menu (Alt+Space, the taskbar's menu) and minimizing, without a
/// maximize box, so it cannot be maximized.
fn style() -> WINDOW_STYLE {
    WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN
}

fn rect_of(r: Rect) -> RECT {
    RECT {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn view_rect(r: RECT) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

/// `top` at `percent` over the opaque `base`, as `color-mix` gives it.
fn mix(top: Color, percent: u8, base: Color) -> Color {
    Color::rgba(top.r, top.g, top.b, percent).over(base)
}

fn point_of(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam.0 & 0xffff) as i16 as i32,
        ((lparam.0 >> 16) & 0xffff) as i16 as i32,
    )
}

fn hit_code(hit: Hit) -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{
        HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
    };
    match hit {
        Hit::Edge(Edge::Left) => HTLEFT,
        Hit::Edge(Edge::Right) => HTRIGHT,
        Hit::Edge(Edge::Top) => HTTOP,
        Hit::Edge(Edge::Bottom) => HTBOTTOM,
        Hit::Edge(Edge::TopLeft) => HTTOPLEFT,
        Hit::Edge(Edge::TopRight) => HTTOPRIGHT,
        Hit::Edge(Edge::BottomLeft) => HTBOTTOMLEFT,
        Hit::Edge(Edge::BottomRight) => HTBOTTOMRIGHT,
        Hit::Caption => HTCAPTION,
        Hit::Button(_) | Hit::Client => HTCLIENT,
    }
}

impl Sticky {
    /// Opens the sticky note of `note` at the place `look` keeps (moved onto a visible monitor),
    /// or at a default place; shown once it has painted. `index` counts the windows already open,
    /// so new ones without a place cascade.
    pub fn open(
        app: &Rc<App>,
        class: &WindowClass,
        note: OpenedNote,
        look: NoteLook,
        index: usize,
    ) -> Result<Rc<Sticky>> {
        let key = NoteKey {
            scope: note.folder_key.clone(),
            id: note.id.clone(),
        };
        let folder = NoteFolder {
            path: note.path.clone(),
        };
        let writable = app.writable();
        let screens = monitors();
        let (all, primary) = areas(&screens);
        let placement = bounds::place(look.bounds, &all, primary);
        let (x, y) = match placement.position {
            Some(position) => position,
            None => match primary {
                Some(area) => default_position(placement.width, placement.height, area, index),
                None => (0.0, 0.0),
            },
        };
        let logical = hangar_note_core::meta::Bounds {
            x,
            y,
            width: placement.width.min(MAX_SIDE),
            height: placement.height.min(MAX_SIDE),
        };
        let (place, place_dpi) = to_device(&logical, &screens);
        let scheme = app.scheme();
        let sticky = Rc::new(Sticky {
            app: Rc::downgrade(app),
            key,
            folder,
            writable,
            window: Cell::new(None),
            editor: RefCell::new(None),
            tips: RefCell::new(None),
            s: RefCell::new(State {
                title: note.title.clone(),
                auto_titled: note.auto_titled,
                color: note.color,
                on_top: look.on_top,
                text: note.text.clone(),
                file: NoteFile::new(),
                saver: Saver::default(),
                leave: LeaveAnyway::new(),
                progress: checklist_progress(&note.text),
                notices: NoticeState {
                    read_only: !writable,
                    ..NoticeState::default()
                },
                closing: Closing::No,
                dpi: place_dpi,
                scheme,
                look: app.look(),
                fonts: None,
                hover: None,
                pressed: None,
                focused: None,
                restore: (note.text.is_empty() && writable).then_some(FocusSpot::Editor),
                cues: false,
                shown: false,
                place_pending: false,
                loading: false,
            }),
        });
        sticky.s.borrow_mut().file.read(note.version.clone());
        let mut ex_style = WS_EX_APPWINDOW;
        if look.on_top {
            ex_style |= WS_EX_TOPMOST;
        }
        let title = sticky_window_title(&note.title, app.untitled());
        let window = window::create(
            class,
            &WindowSpec {
                title: &title,
                style: style(),
                ex_style,
                parent: None,
                bounds: Some(rect_of(place)),
            },
            sticky.clone(),
        )?;
        sticky.window.set(Some(window));
        let dpi = window.dpi();
        sticky.s.borrow_mut().dpi = dpi;
        // The frame of one pixel that DWM extends into the window keeps its shadow; Windows 11
        // rounds the corners on request, Windows 10 ignores the attribute.
        let margins = MARGINS {
            cxLeftWidth: 1,
            cxRightWidth: 1,
            cyTopHeight: 1,
            cyBottomHeight: 1,
        };
        // SAFETY: a live window of this thread and locals of the sizes the calls are told.
        unsafe {
            let _ = DwmExtendFrameIntoClientArea(window.hwnd(), &margins);
            let _ = DwmSetWindowAttribute(
                window.hwnd(),
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &CORNER_ROUND as *const u32 as *const c_void,
                size_of::<u32>() as u32,
            );
        }
        // The frame came off in WM_NCCALCSIZE; this makes Windows ask for it now.
        // SAFETY: plain values on a live window.
        let _ = unsafe {
            SetWindowPos(
                window.hwnd(),
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOACTIVATE
                    | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER
                    | windows::Win32::UI::WindowsAndMessaging::SWP_FRAMECHANGED,
            )
        };
        let t = app.translator();
        let editor = Editor::create(
            window,
            EDITOR_ID,
            &EditorSetup {
                label: t.t(Key::NoteEditorLabel),
                placeholder: t.t(Key::NotePlaceholder),
                read_only: !writable,
                color: note.color,
                scheme,
                dpi,
            },
            Rc::new(Events(Rc::downgrade(&sticky))),
        )?;
        *sticky.editor.borrow_mut() = Some(editor.clone());
        sticky.layout();
        sticky.s.borrow_mut().loading = true;
        editor.load(&note.text);
        sticky.s.borrow_mut().loading = false;
        if let Ok(tips) = Tooltips::create(window) {
            let layout = sticky.head();
            for button in HeadButton::ALL {
                tips.add(
                    button.element_id(),
                    rect_of(layout.button(button)),
                    &sticky.tooltip_text(button),
                );
            }
            *sticky.tips.borrow_mut() = Some(tips);
        }
        sticky.show(app.background());
        Ok(sticky)
    }

    pub fn key(&self) -> &NoteKey {
        &self.key
    }

    pub fn folder(&self) -> &NoteFolder {
        &self.folder
    }

    pub fn window(&self) -> Option<Window> {
        self.window.get()
    }

    pub fn editor(&self) -> Option<Editor> {
        self.editor.borrow().clone()
    }

    pub fn title(&self) -> String {
        self.s.borrow().title.clone()
    }

    pub fn is_shown(&self) -> bool {
        self.s.borrow().shown
    }

    pub fn save_state(&self) -> SaveState {
        self.s.borrow().saver.state()
    }

    /// The notice the window shows, for the developer probe.
    pub fn notice(&self) -> Option<Notice> {
        self.s.borrow().notices.shown()
    }

    pub fn tooltip_count(&self) -> usize {
        self.tips.borrow().as_ref().map_or(0, Tooltips::count)
    }

    /// Whether the + button can be pressed.
    pub fn new_enabled(&self) -> bool {
        self.writable
    }

    /// The window's place in logical pixels, as it would be kept.
    pub fn logical_bounds(&self) -> Option<hangar_note_core::meta::Bounds> {
        let window = self.window.get()?;
        // SAFETY: plain handle.
        let parked =
            unsafe { IsIconic(window.hwnd()).as_bool() || IsZoomed(window.hwnd()).as_bool() };
        if parked {
            return None;
        }
        let bounds = to_logical(view_rect(window.window_rect()), window.dpi());
        bounds.plausible().then_some(bounds)
    }

    fn app(&self) -> Option<Rc<App>> {
        self.app.upgrade()
    }

    fn tone(&self) -> NoteTone {
        let s = self.s.borrow();
        note_tone(s.color, s.scheme)
    }

    fn fonts(&self) -> Rc<HeadFonts> {
        let mut s = self.s.borrow_mut();
        let dpi = s.dpi;
        s.fonts
            .get_or_insert_with(|| Rc::new(HeadFonts::new(dpi)))
            .clone()
    }

    fn tooltip_text(&self, button: HeadButton) -> String {
        let Some(app) = self.app() else {
            return String::new();
        };
        let t = app.translator();
        let label = t.t(button.label());
        match button {
            HeadButton::New => match shortcut_label(NoteAction::NewNote, t) {
                Some(keys) => t.t_with(
                    Key::CommonWithShortcut,
                    &[("label", &label), ("keys", &keys)],
                ),
                None => label.to_owned(),
            },
            HeadButton::Close => label.to_owned(),
        }
    }

    /// The head as it is laid out now.
    fn head(&self) -> HeadLayout {
        let width = self.window.get().map_or(0, |w| w.client_rect().right);
        let fonts = self.fonts();
        let (dpi, look, progress) = {
            let s = self.s.borrow();
            (s.dpi, s.look, s.progress)
        };
        let progress_width = if progress.total > 0 && look == Look::Hangar {
            fonts.progress.as_ref().map_or(0, |f| {
                f.measure(&format!("{}/{}", progress.done, progress.total), None)
                    .0
            })
        } else {
            0
        };
        head_layout(
            width,
            dpi,
            HeadParts {
                look,
                progress_width,
                menu: true,
                drive: false,
            },
        )
    }

    /// The height of the notice line in device pixels, 0 without a notice.
    fn notice_height(&self, width: i32) -> i32 {
        let (notice, dpi) = {
            let s = self.s.borrow();
            (s.notices.shown(), s.dpi)
        };
        let (Some(notice), Some(app)) = (notice, self.app()) else {
            return 0;
        };
        let fonts = self.fonts();
        let text = app.translator().t(notice.text());
        let wrap = (width - 2 * dpi.px(NOTICE_PAD_X)).max(1);
        let height = fonts
            .notice
            .as_ref()
            .map_or(dpi.px(20), |f| f.measure(text, Some(wrap)).1);
        height + 2 * dpi.px(NOTICE_PAD_Y)
    }

    /// Puts the editor between the head and the notice line.
    fn layout(&self) {
        let Some(window) = self.window.get() else {
            return;
        };
        let client = window.client_rect();
        let head = self.s.borrow().dpi.px(crate::sticky_view::HEAD_HEIGHT);
        let notice = self.notice_height(client.right);
        if let Some(editor) = self.editor() {
            editor.set_bounds(RECT {
                left: 0,
                top: head,
                right: client.right,
                bottom: (client.bottom - notice).max(head),
            });
        }
        let layout = self.head();
        if let Some(tips) = self.tips.borrow().as_ref() {
            for button in HeadButton::ALL {
                tips.set_rect(button.element_id(), rect_of(layout.button(button)));
            }
        }
        window.invalidate();
    }

    /// Shows the window once window and editor have painted: cloaked while it is shown and drawn,
    /// so the screen never sees it half drawn.
    fn show(&self, background: bool) {
        let Some(window) = self.window.get() else {
            return;
        };
        let cloak = BOOL::from(true);
        // SAFETY: a live window of this thread and a local BOOL.
        let cloaked = unsafe {
            DwmSetWindowAttribute(
                window.hwnd(),
                DWMWA_CLOAK,
                &cloak as *const BOOL as *const c_void,
                size_of::<BOOL>() as u32,
            )
        }
        .is_ok();
        window.show(if background {
            SW_SHOWNOACTIVATE
        } else {
            SW_SHOWNORMAL
        });
        // SAFETY: a live window; paints it and its children now.
        let _ = unsafe {
            RedrawWindow(
                Some(window.hwnd()),
                None,
                None,
                RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
            )
        };
        if cloaked {
            let uncloak = BOOL::from(false);
            // SAFETY: as above.
            let _ = unsafe {
                DwmSetWindowAttribute(
                    window.hwnd(),
                    DWMWA_CLOAK,
                    &uncloak as *const BOOL as *const c_void,
                    size_of::<BOOL>() as u32,
                )
            };
        }
        let empty = {
            let mut s = self.s.borrow_mut();
            s.shown = true;
            s.text.is_empty()
        };
        // An empty note is there to be written in.
        if empty && self.writable {
            if let Some(editor) = self.editor() {
                editor.focus();
            }
        }
    }

    /// Brings the window to the front (a second start, "show all").
    pub fn bring_to_front(&self) {
        let Some(window) = self.window.get() else {
            return;
        };
        // SAFETY: plain handle.
        let minimized = unsafe { IsIconic(window.hwnd()) }.as_bool();
        window.show(if minimized { SW_RESTORE } else { SW_SHOW });
        // SAFETY: plain handle; allowed after a second start's AllowSetForegroundWindow.
        let _ = unsafe { SetForegroundWindow(window.hwnd()) };
    }

    fn set_window_title(&self) {
        let (Some(window), Some(app)) = (self.window.get(), self.app()) else {
            return;
        };
        let title = wide(&sticky_window_title(&self.s.borrow().title, app.untitled()));
        // SAFETY: a NUL-terminated local that outlives the call.
        let _ = unsafe { SetWindowTextW(window.hwnd(), PCWSTR(title.as_ptr())) };
    }

    fn edge_at_screen(&self, x: i32, y: i32) -> Option<Edge> {
        let window = self.window.get()?;
        // SAFETY: plain handle.
        if unsafe { IsIconic(window.hwnd()) }.as_bool() {
            return None;
        }
        let point = window.screen_to_client(x, y);
        let client = window.client_rect();
        edge_at(point.x, point.y, client.right, client.bottom, window.dpi())
    }

    // Text and saving.

    fn now(&self) -> u64 {
        self.app().map_or(0, |app| app.now_ms())
    }

    fn on_text(&self, text: &str) {
        let now = self.now();
        let (arm, notice_changed) = {
            let mut s = self.s.borrow_mut();
            s.text = text.to_owned();
            let before = s.notices.shown();
            s.notices.too_large = text.len() > MAX_NOTE_BYTES;
            // The core refuses it anyway; the last version that fits stays on disk.
            let arm = !s.loading && !s.notices.too_large && self.writable;
            if arm {
                s.saver.change(text, now);
            }
            (arm, before != s.notices.shown())
        };
        if let Some(window) = self.window.get() {
            if arm {
                window.set_timer(SAVE_TIMER, SAVE_DELAY_MS as u32);
            }
            window.set_timer(PROGRESS_TIMER, PROGRESS_DELAY_MS);
        }
        if notice_changed {
            self.layout();
        }
    }

    fn on_save_timer(&self) {
        let now = self.now();
        let (text, wait) = {
            let mut s = self.s.borrow_mut();
            let text = s.saver.due(now);
            (text, s.saver.deadline().map(|d| d.saturating_sub(now)))
        };
        if let Some(window) = self.window.get() {
            window.kill_timer(SAVE_TIMER);
            if let Some(wait) = wait {
                window.set_timer(SAVE_TIMER, wait.max(1) as u32);
            }
        }
        if let Some(text) = text {
            self.start_write(text);
        }
    }

    /// Sends a text the saver handed out to the worker, unless a refused save waits for the
    /// person's choice.
    fn start_write(&self, text: String) {
        let Some(app) = self.app() else {
            return;
        };
        let expected = {
            let mut s = self.s.borrow_mut();
            if !s.file.may_save() {
                s.notices.conflict = true;
                // A flush during the last write asks for one more try; that one is refused too.
                let mut again = s.saver.finished(text, false);
                while let Some(text) = again {
                    again = s.saver.finished(text, false);
                }
                return;
            }
            s.file.version().map(str::to_owned)
        };
        app.submit(super::worker::Job::Write {
            key: self.key.clone(),
            folder: self.folder.clone(),
            text,
            expected,
        });
    }

    /// Writes what waits now (blur, close, signing out).
    pub fn flush(&self) {
        if let Some(window) = self.window.get() {
            window.kill_timer(SAVE_TIMER);
        }
        let text = self.s.borrow_mut().saver.flush();
        if let Some(text) = text {
            self.start_write(text);
        }
    }

    /// Everything typed is on disk and no write runs.
    pub fn is_saved(&self) -> bool {
        self.s.borrow().saver.is_saved()
    }

    pub fn on_written(&self, text: String, result: std::result::Result<String, ServiceError>) {
        let next = {
            let mut s = self.s.borrow_mut();
            match result {
                Ok(version) => {
                    s.file.read(version);
                    s.notices.save_failed = false;
                    s.notices.close_unsaved = false;
                    s.saver.finished(text, true)
                }
                Err(error) => {
                    if error.code() == CHANGED_CODE {
                        s.file.refused();
                        s.notices.conflict = true;
                    } else {
                        s.notices.save_failed = true;
                    }
                    if let Some(app) = self.app.upgrade() {
                        app.log(&format!("save_failed code={}", error.code()));
                    }
                    s.saver.finished(text, false)
                }
            }
        };
        if let Some(text) = next {
            self.start_write(text);
        }
        self.layout();
        if self.s.borrow().closing == Closing::Waiting {
            self.continue_close();
        }
    }

    fn on_blur(&self) {
        if self.s.borrow().closing != Closing::No {
            return;
        }
        self.flush();
        self.retitle();
    }

    /// The title follows the first line while it is provisional (`ui::titles`).
    fn retitle(&self) {
        if !self.writable {
            return;
        }
        let Some(app) = self.app() else {
            return;
        };
        let title = {
            let s = self.s.borrow();
            next_auto_title(&s.title, s.auto_titled, &s.text, app.untitled_bases())
        };
        if let Some(title) = title {
            app.submit(super::worker::Job::Rename {
                key: self.key.clone(),
                folder: self.folder.clone(),
                title,
            });
        }
    }

    pub fn on_renamed(&self, title: String, result: std::result::Result<(), ServiceError>) {
        if result.is_err() {
            // It keeps its title; the next blur tries again.
            return;
        }
        self.s.borrow_mut().title = title;
        self.set_window_title();
        self.invalidate_head();
    }

    /// The file changed outside: shown as it is now without a click while nothing typed here
    /// waits; a note deleted outside keeps its text and says so.
    pub fn on_reload(&self, result: std::result::Result<(OpenedNote, NoteLook), ServiceError>) {
        let (note, look) = match result {
            Ok(found) => found,
            Err(error) => {
                if error.code() == "not-found" {
                    self.s.borrow_mut().notices.deleted_outside = true;
                    self.layout();
                }
                return;
            }
        };
        let (take, recolor, retopped, retitled) = {
            let mut s = self.s.borrow_mut();
            s.notices.deleted_outside = false;
            let saved = s.saver.is_saved();
            let take = s.file.follows_outside(&note.version, saved);
            let recolor = s.color != look.color;
            s.color = look.color;
            let retopped = s.on_top != look.on_top;
            s.on_top = look.on_top;
            let retitled = s.title != note.title;
            s.title = note.title.clone();
            s.auto_titled = note.auto_titled;
            if take {
                s.file.read(note.version.clone());
                s.text = note.text.clone();
                s.progress = checklist_progress(&note.text);
            }
            (take, recolor, retopped, retitled)
        };
        if take {
            if let Some(editor) = self.editor() {
                self.s.borrow_mut().loading = true;
                editor.load(&note.text);
                self.s.borrow_mut().loading = false;
            }
        }
        if recolor {
            self.retone();
        }
        if retopped {
            self.apply_on_top();
        }
        if retitled {
            self.set_window_title();
        }
        self.layout();
    }

    fn retone(&self) {
        let (color, scheme) = {
            let s = self.s.borrow();
            (s.color, s.scheme)
        };
        if let Some(editor) = self.editor() {
            editor.set_look(color, scheme);
        }
        if let Some(window) = self.window.get() {
            window.invalidate();
        }
    }

    fn apply_on_top(&self) {
        let Some(window) = self.window.get() else {
            return;
        };
        let after = if self.s.borrow().on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        // SAFETY: plain values on a live window.
        let _ = unsafe {
            SetWindowPos(
                window.hwnd(),
                Some(after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
    }

    // The place.

    fn on_moved(&self) {
        let ready = {
            let s = self.s.borrow();
            s.shown && s.closing == Closing::No && self.writable
        };
        if !ready {
            return;
        }
        self.s.borrow_mut().place_pending = true;
        if let Some(window) = self.window.get() {
            window.set_timer(PLACE_TIMER, PLACE_DELAY_MS);
        }
    }

    /// Keeps the place now if a move waits for it.
    pub fn flush_place(&self) {
        if let Some(window) = self.window.get() {
            window.kill_timer(PLACE_TIMER);
        }
        if !std::mem::take(&mut self.s.borrow_mut().place_pending) {
            return;
        }
        let (Some(bounds), Some(app)) = (self.logical_bounds(), self.app()) else {
            return;
        };
        app.submit(super::worker::Job::Place {
            key: self.key.clone(),
            bounds,
        });
    }

    // New note.

    fn new_note(&self) {
        if !self.writable {
            return;
        }
        if let Some(app) = self.app() {
            app.create_new(Some(self));
        }
    }

    // Closing.

    /// The close button, Alt+F4 and every other close: saved first.
    pub fn request_close(&self) {
        {
            let mut s = self.s.borrow_mut();
            if s.closing != Closing::No {
                return;
            }
            s.closing = Closing::Waiting;
        }
        self.flush();
        self.continue_close();
    }

    fn continue_close(&self) {
        let Some(app) = self.app() else {
            return;
        };
        let now = app.now_ms();
        let step = {
            let mut s = self.s.borrow_mut();
            let s = &mut *s;
            let input = CloseInput {
                writing: s.saver.state() == SaveState::Saving,
                saved: s.saver.state() == SaveState::Saved,
                too_large: s.notices.too_large,
                writable: self.writable,
                auto_titled: s.auto_titled,
                title: &s.title,
                text: &s.text,
                untitled_bases: app.untitled_bases(),
            };
            close_step(&input, &mut s.leave, now)
        };
        match step {
            CloseStep::Wait => {}
            CloseStep::Stay => {
                {
                    let mut s = self.s.borrow_mut();
                    s.closing = Closing::No;
                    s.notices.close_unsaved = true;
                }
                app.log("close_unsaved");
                self.layout();
            }
            CloseStep::CloseAnyway => {
                self.s.borrow_mut().saver.dispose();
                self.finish_close(&app);
            }
            CloseStep::Trash => {
                {
                    let mut s = self.s.borrow_mut();
                    s.saver.dispose();
                    s.closing = Closing::Finishing;
                }
                app.submit(super::worker::Job::Trash {
                    key: self.key.clone(),
                    folder: self.folder.clone(),
                });
            }
            CloseStep::Close { retitle } => {
                if let Some(title) = retitle {
                    app.submit(super::worker::Job::Rename {
                        key: self.key.clone(),
                        folder: self.folder.clone(),
                        title,
                    });
                }
                self.finish_close(&app);
            }
        }
    }

    /// Off the desktop, then the window goes; read-only, the window just goes and `meta.json` is
    /// left to the program that writes the notes.
    fn finish_close(&self, app: &App) {
        self.flush_place();
        self.s.borrow_mut().closing = Closing::Finishing;
        if self.writable {
            app.submit(super::worker::Job::Close {
                key: self.key.clone(),
            });
        } else {
            self.destroy();
        }
    }

    pub fn on_closed(&self, result: std::result::Result<(), ServiceError>) {
        if let (Err(error), Some(app)) = (&result, self.app()) {
            // The note stays on the desktop in meta.json and comes back on the next start.
            app.log(&format!("close_failed code={}", error.code()));
        }
        self.destroy();
    }

    pub fn on_trashed(&self, result: std::result::Result<(), ServiceError>) {
        match result {
            Ok(()) => self.destroy(),
            Err(error) => {
                // Not deleted: the note stays, and so does saving what is typed next.
                if let Some(app) = self.app() {
                    app.log(&format!("trash_failed code={}", error.code()));
                }
                {
                    let mut s = self.s.borrow_mut();
                    s.closing = Closing::No;
                    s.saver = Saver::default();
                    s.notices.save_failed = true;
                }
                self.layout();
            }
        }
    }

    fn destroy(&self) {
        if let Some(window) = self.window.get() {
            let _ = window.destroy();
        }
    }

    // Focus and the head's buttons.

    /// Moves the focus to the editor, a head button, or (`None`) the window itself; `keyboard`
    /// shows the focus ring.
    fn focus_spot(&self, spot: Option<FocusSpot>, keyboard: bool) {
        let Some(window) = self.window.get() else {
            return;
        };
        {
            let mut s = self.s.borrow_mut();
            s.cues = keyboard;
            s.focused = match spot {
                Some(FocusSpot::Button(b)) => Some(b),
                _ => None,
            };
            s.restore = spot;
        }
        match spot {
            Some(FocusSpot::Editor) => {
                if let Some(editor) = self.editor() {
                    editor.focus();
                }
            }
            _ => {
                // SAFETY: plain handle of this thread's window.
                let _ = unsafe { SetFocus(Some(window.hwnd())) };
                if let Some(FocusSpot::Button(b)) = spot {
                    uia::raise_focus_changed(window, b.element_id());
                }
            }
        }
        self.invalidate_head();
    }

    fn invoke(&self, button: HeadButton) {
        if let Some(window) = self.window.get() {
            uia::raise_invoked(window, button.element_id());
        }
        match button {
            HeadButton::New => self.new_note(),
            HeadButton::Close => self.request_close(),
        }
    }

    /// Presses a head button as a click would, for the developer probe.
    pub fn press(&self, button: HeadButton) {
        if button == HeadButton::New && !self.writable {
            return;
        }
        self.invoke(button);
    }

    fn invalidate_head(&self) {
        if let Some(window) = self.window.get() {
            window.invalidate();
        }
    }

    fn on_key(&self, vk: u16) -> bool {
        let focused = self.s.borrow().focused;
        let key = head_key(&key_press(vk));
        match key {
            HeadKey::Next | HeadKey::Previous => {
                let backward = key == HeadKey::Previous;
                let from = focused.map_or(FocusSpot::Editor, FocusSpot::Button);
                // From the window itself (after Escape) Tab starts at the first part after the
                // editor, Shift+Tab at the last.
                let next = next_focus(from, backward, self.writable);
                self.focus_spot(Some(next), true);
                true
            }
            HeadKey::Activate => match focused {
                Some(button) => {
                    self.s.borrow_mut().cues = true;
                    if button != HeadButton::New || self.writable {
                        self.invoke(button);
                    }
                    true
                }
                None => false,
            },
            HeadKey::Note(NoteAction::NewNote) => {
                self.new_note();
                true
            }
            HeadKey::Note(NoteAction::Leave) => {
                self.focus_spot(None, true);
                true
            }
            HeadKey::Note(_) | HeadKey::Pass => false,
        }
    }

    fn on_mouse_move(&self, window: Window, lparam: LPARAM) {
        let (x, y) = point_of(lparam);
        let hit = self.head().button_at(x, y);
        let changed = {
            let mut s = self.s.borrow_mut();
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
            // SAFETY: a filled local.
            let _ = unsafe { TrackMouseEvent(&mut track) };
            self.invalidate_head();
        }
    }

    // Painting.

    fn paint(&self, window: Window) {
        let fonts = self.fonts();
        let layout = self.head();
        let client = window.client_rect();
        let notice_height = self.notice_height(client.right);
        let tone = self.tone();
        let paint = Paint::begin(window);
        let canvas = paint.canvas();
        let s = self.s.borrow();
        let dpi = s.dpi;
        let background: Color = tone.background.into();
        let header: Color = tone.header.into();
        let text: Color = tone.text.into();
        let muted: Color = tone.muted.into();
        canvas.fill_rect(client, background);
        canvas.fill_rect(rect_of(layout.head), header);
        if let (Some(rect), Some(font)) = (layout.title, fonts.title.as_ref()) {
            canvas.text(&s.title, rect_of(rect), font, text, TextLayout::Left);
        }
        if let (Some(rect), Some(font)) = (layout.progress, fonts.progress.as_ref()) {
            let digits = format!("{}/{}", s.progress.done, s.progress.total);
            canvas.text(&digits, rect_of(rect), font, muted, TextLayout::Center);
        }
        let radius = dpi.px(6);
        for button in HeadButton::ALL {
            let rect = rect_of(layout.button(button));
            let enabled = button != HeadButton::New || self.writable;
            let hot = enabled && (s.hover == Some(button) || s.pressed == Some(button));
            if hot {
                let percent = if s.pressed == Some(button) { 20 } else { 12 };
                canvas.fill_round_rect(rect, radius, mix(text, percent, header));
            }
            let color = if !enabled {
                mix(muted, 45, header)
            } else if hot {
                text
            } else {
                muted
            };
            let (glyph, font) = match button {
                HeadButton::New => (ADD_GLYPH, fonts.icon.as_ref()),
                HeadButton::Close => (CLOSE_GLYPH, fonts.close_icon.as_ref()),
            };
            if let Some(font) = font {
                canvas.text(glyph, rect, font, color, TextLayout::Center);
            }
            if s.cues && s.focused == Some(button) && window.has_focus() {
                let gap = dpi.px(metrics::FOCUS_OFFSET);
                let ring = dpi.line(metrics::FOCUS_RING);
                let outer = RECT {
                    left: rect.left - gap - ring,
                    top: rect.top - gap - ring,
                    right: rect.right + gap + ring,
                    bottom: rect.bottom + gap + ring,
                };
                canvas.stroke_round_rect(outer, radius + gap + ring, ring, tone.accent.into());
            }
        }
        if let (Some(notice), true) = (s.notices.shown(), notice_height > 0) {
            if let Some(app) = self.app() {
                let band = RECT {
                    left: 0,
                    top: client.bottom - notice_height,
                    right: client.right,
                    bottom: client.bottom,
                };
                canvas.fill_rect(band, header);
                let inner = RECT {
                    left: band.left + dpi.px(NOTICE_PAD_X),
                    top: band.top + dpi.px(NOTICE_PAD_Y),
                    right: band.right - dpi.px(NOTICE_PAD_X),
                    bottom: band.bottom - dpi.px(NOTICE_PAD_Y),
                };
                if let Some(font) = fonts.notice.as_ref() {
                    canvas.text(
                        app.translator().t(notice.text()),
                        inner,
                        font,
                        text,
                        TextLayout::Wrap,
                    );
                }
            }
        }
    }

    fn on_dpi_changed(&self, window: Window, wparam: WPARAM, lparam: LPARAM) {
        let dpi = Dpi::from_dpichanged_wparam(wparam.0);
        {
            let mut s = self.s.borrow_mut();
            s.dpi = dpi;
            s.fonts = None;
        }
        if lparam.0 != 0 {
            // SAFETY: for WM_DPICHANGED, lParam points to the suggested window rectangle.
            let suggested = unsafe { *(lparam.0 as *const RECT) };
            let _ = window.set_bounds(&suggested);
        }
        if let Some(editor) = self.editor() {
            let client = window.client_rect();
            editor.set_dpi(dpi, client);
        }
        self.layout();
    }

    fn on_setting_change(&self, lparam: LPARAM) {
        let area = PCWSTR(lparam.0 as *const u16);
        // SAFETY: for WM_SETTINGCHANGE a non-null lParam is a NUL-terminated string that lives
        // while the message is handled.
        let color_set =
            !area.is_null() && crate::theme::is_color_set_change(unsafe { area.as_wide() });
        let Some(app) = self.app() else {
            return;
        };
        if color_set {
            let scheme = app.scheme();
            if scheme != self.s.borrow().scheme {
                self.s.borrow_mut().scheme = scheme;
                self.retone();
            }
        }
    }
}

impl WindowHandler for Sticky {
    fn on_message(
        &self,
        window: Window,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match msg {
            // The whole window is client area: the note has no frame of its own.
            WM_NCCALCSIZE if wparam.0 != 0 => Some(LRESULT(0)),
            WM_NCHITTEST => {
                let (x, y) = point_of(lparam);
                let point = window.screen_to_client(x, y);
                let client = window.client_rect();
                // SAFETY: plain handle.
                let resizable = !unsafe { IsIconic(window.hwnd()) }.as_bool();
                let hit = hit_test(
                    point.x,
                    point.y,
                    client.right,
                    client.bottom,
                    window.dpi(),
                    &self.head(),
                    resizable,
                );
                Some(LRESULT(hit_code(hit) as isize))
            }
            // A double click on the drag area would maximize; the note does not maximize.
            WM_NCLBUTTONDBLCLK if wparam.0 == HTCAPTION as usize => Some(LRESULT(0)),
            WM_SYSCOMMAND if (wparam.0 & 0xfff0) as u32 == SC_MAXIMIZE => Some(LRESULT(0)),
            WM_GETMINMAXINFO => {
                if lparam.0 != 0 {
                    let (w, h) = sticky_min_size(window.dpi());
                    // SAFETY: for WM_GETMINMAXINFO, lParam points to a MINMAXINFO that Windows
                    // owns for the length of this message.
                    let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                    info.ptMinTrackSize = POINT { x: w, y: h };
                }
                Some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_PAINT => {
                self.paint(window);
                Some(LRESULT(0))
            }
            WM_SIZE => {
                self.layout();
                Some(LRESULT(0))
            }
            WM_WINDOWPOSCHANGED => {
                self.on_moved();
                None
            }
            WM_COMMAND | WM_NOTIFY => {
                let handled = self
                    .editor()
                    .is_some_and(|e| e.on_parent_message(msg, wparam, lparam));
                handled.then_some(LRESULT(0))
            }
            WM_TIMER => {
                match wparam.0 {
                    SAVE_TIMER => self.on_save_timer(),
                    PLACE_TIMER => self.flush_place(),
                    PROGRESS_TIMER => {
                        window.kill_timer(PROGRESS_TIMER);
                        let changed = {
                            let mut s = self.s.borrow_mut();
                            let next = checklist_progress(&s.text);
                            let changed = next != s.progress;
                            s.progress = next;
                            changed
                        };
                        if changed {
                            self.invalidate_head();
                        }
                    }
                    _ => return None,
                }
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                self.on_mouse_move(window, lparam);
                Some(LRESULT(0))
            }
            WM_MOUSELEAVE => {
                self.s.borrow_mut().hover = None;
                self.invalidate_head();
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point_of(lparam);
                if let Some(button) = self.head().button_at(x, y) {
                    self.s.borrow_mut().pressed = Some(button);
                    // SAFETY: our own window takes the mouse until the button goes up.
                    unsafe { SetCapture(window.hwnd()) };
                    self.invalidate_head();
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let pressed = self.s.borrow_mut().pressed.take();
                // SAFETY: no arguments; harmless if the capture is not ours.
                let _ = unsafe { ReleaseCapture() };
                if let Some(button) = pressed {
                    self.invalidate_head();
                    let (x, y) = point_of(lparam);
                    let enabled = button != HeadButton::New || self.writable;
                    if enabled && self.head().button_at(x, y) == Some(button) {
                        self.s.borrow_mut().cues = false;
                        self.invoke(button);
                    }
                }
                Some(LRESULT(0))
            }
            WM_KEYDOWN => self.on_key(wparam.0 as u16).then_some(LRESULT(0)),
            WM_SETFOCUS | WM_KILLFOCUS => {
                self.invalidate_head();
                Some(LRESULT(0))
            }
            WM_ACTIVATE => {
                // SAFETY: plain handle.
                let minimized = unsafe { IsIconic(window.hwnd()) }.as_bool();
                if (wparam.0 & 0xffff) as u32 == WA_INACTIVE {
                    let in_editor = self
                        .editor()
                        .is_some_and(|e| Window::from_hwnd(e.hwnd()).has_focus());
                    if in_editor {
                        self.s.borrow_mut().restore = Some(FocusSpot::Editor);
                    }
                    return None;
                }
                if minimized {
                    return None;
                }
                // Where the focus was, not the window itself as DefWindowProc would put it.
                let restore = self.s.borrow().restore;
                match restore {
                    Some(FocusSpot::Editor) => {
                        if let Some(editor) = self.editor() {
                            editor.focus();
                        }
                    }
                    _ => {
                        // SAFETY: plain handle of this thread's window.
                        let _ = unsafe { SetFocus(Some(window.hwnd())) };
                    }
                }
                Some(LRESULT(0))
            }
            WM_CLOSE => {
                self.request_close();
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                self.on_dpi_changed(window, wparam, lparam);
                Some(LRESULT(0))
            }
            WM_SETTINGCHANGE => {
                self.on_setting_change(lparam);
                None
            }
            WM_QUERYENDSESSION => {
                if let Some(app) = self.app() {
                    app.save_everything();
                }
                Some(LRESULT(1))
            }
            WM_ENDSESSION => {
                if wparam.0 != 0 {
                    if let Some(app) = self.app() {
                        app.drain(std::time::Duration::from_secs(4));
                    }
                }
                Some(LRESULT(0))
            }
            WM_DESTROY => {
                for timer in [SAVE_TIMER, PLACE_TIMER, PROGRESS_TIMER] {
                    window.kill_timer(timer);
                }
                self.tips.borrow_mut().take();
                None
            }
            WM_NCDESTROY => {
                self.window.set(None);
                self.editor.borrow_mut().take();
                if let Some(app) = self.app() {
                    app.forget(&self.key);
                }
                None
            }
            _ => None,
        }
    }

    fn accessible(&self) -> Option<&dyn AccessibleHost> {
        Some(self)
    }
}

impl AccessibleHost for Sticky {
    fn elements(&self, window: Window) -> Vec<Element> {
        let Some(app) = self.app() else {
            return Vec::new();
        };
        // `head` borrows the state mutably for its fonts; a query that arrives while it is
        // borrowed answers nothing instead of panicking in the window procedure.
        if self.s.try_borrow_mut().is_err() {
            return Vec::new();
        }
        let layout = self.head();
        let Ok(s) = self.s.try_borrow() else {
            return Vec::new();
        };
        let has_focus = window.has_focus();
        let t = app.translator();
        HeadButton::ALL
            .into_iter()
            .map(|button| Element {
                id: button.element_id(),
                control: ControlType::Button,
                name: t.t(button.label()).to_owned(),
                automation_id: button.automation_id().to_owned(),
                rect: rect_of(layout.button(button)),
                enabled: button != HeadButton::New || self.writable,
                focused: has_focus && s.focused == Some(button),
            })
            .collect()
    }

    fn invoke(&self, _window: Window, id: u32) -> bool {
        let Some(button) = HeadButton::from_element_id(id) else {
            return false;
        };
        if (button == HeadButton::New && !self.writable) || self.s.try_borrow_mut().is_err() {
            return false;
        }
        Sticky::invoke(self, button);
        true
    }

    fn focus(&self, _window: Window, id: u32) -> bool {
        let Some(button) = HeadButton::from_element_id(id) else {
            return false;
        };
        if (button == HeadButton::New && !self.writable) || self.s.try_borrow_mut().is_err() {
            return false;
        }
        self.focus_spot(Some(FocusSpot::Button(button)), true);
        true
    }
}

/// Registers the class of the sticky note windows.
pub fn register() -> Result<WindowClass> {
    WindowClass::register(CLASS)
}

/// The system's scheme or the one the settings fix.
pub fn scheme_for(theme: hangar_note_core::settings::Theme) -> Scheme {
    use hangar_note_core::settings::Theme;
    match theme {
        Theme::System => system::system_scheme(),
        Theme::Light => Scheme::Light,
        Theme::Dark => Scheme::Dark,
    }
}
