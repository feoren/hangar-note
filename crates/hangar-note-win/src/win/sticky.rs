//! The sticky note window: one frameless window per note on the desktop, the native counterpart
//! of `src/NoteWindow.tsx` and the sticky parts of `src-tauri/src/windows.rs`.
//!
//! - **Frame.** A pop-up with a sizing frame whose non-client area is taken away
//!   (`WM_NCCALCSIZE`), so the whole window is the note; `WM_NCHITTEST` gives the resize edges, the
//!   head as drag area (with the move cursor and the tooltip "Drag to move") and the buttons
//!   (`sticky_view::hit_test`). DWM keeps its shadow and rounds the corners on Windows 11.
//! - **Head.** 36 px (Paper 40 px) in the note's head tone: title and checklist progress (Hangar),
//!   +, the compact Hangar Drive sign while Drive is installed, "…" with the menu
//!   (`win::sticky_menu`), close.
//! - **Body.** The editor (`win::editor`), under it the message area (`sticky_messages`), the
//!   formatting bar (`win::sticky_bar`) and the 23 px status line (`sticky_bottom`), each drawn
//!   here except the bar and the menu, which are child windows over the editor.
//! - **Saving.** `ui::saver` 500 ms after the last keystroke on the window's timer, at once on blur
//!   and close; the version of `ui::note_file` goes with every write and a refusal blocks further
//!   saves until the person reloads. Every file call runs on the worker (`win::worker`); the
//!   answers come back through the app.
//!
//! State lives in `RefCell`s that are never borrowed across a call into the editor, Windows or the
//! app: each of them may call back into this window.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::{Rc, Weak};

use hangar_note_core::bounds;
use hangar_note_core::drive::{drive_sign, is_note_synced, DriveSign};
use hangar_note_core::i18n::Key;
use hangar_note_core::meta::{NoteColor, NoteLook, MAX_SIDE};
use hangar_note_core::notes::{NoteFolder, CHANGED_CODE, MAX_NOTE_BYTES};
use hangar_note_core::service::{NoteKey, OpenedNote, ServiceError};
use hangar_note_core::settings::Look;
use hangar_note_core::ui::colors::{color_label_key, note_tone, own_color_name, NoteTone, Scheme};
use hangar_note_core::ui::cursor_stats::CursorStats;
use hangar_note_core::ui::footer::footer_text;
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
    GetFocus, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetCursorPos, GetForegroundWindow, IsChild, IsIconic, IsZoomed, LoadCursorW,
    SetCursor, SetForegroundWindow, SetWindowPos, SetWindowTextW, WindowFromPoint, GA_ROOT,
    HTCAPTION, HTCLIENT, HWND_NOTOPMOST, HWND_TOPMOST, IDC_SIZEALL, MINMAXINFO, SC_MAXIMIZE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, SW_SHOWNORMAL,
    WA_INACTIVE, WINDOW_STYLE, WM_ACTIVATE, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_DPICHANGED,
    WM_ENDSESSION, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK,
    WM_NCLBUTTONDOWN, WM_NCMOUSEMOVE, WM_NOTIFY, WM_PAINT, WM_QUERYENDSESSION, WM_SETCURSOR,
    WM_SETFOCUS, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCOMMAND, WM_TIMER, WM_WINDOWPOSCHANGED,
    WS_CLIPCHILDREN, WS_EX_APPWINDOW, WS_EX_TOPMOST, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
    WS_THICKFRAME,
};

use super::app::App;
use super::clipboard::copy_text;
use super::editor::{key_press, Editor, EditorEvents, EditorSetup};
use super::icons::{draw_icon, draw_logo, BadgeTone};
use super::monitors::monitors;
use super::paint::{Font, Paint, TextLayout};
use super::sticky_bar::{BarInfo, FormatBar};
use super::sticky_menu::{MenuInfo, MenuPopup};
use super::tooltip::Tooltips;
use super::uia::{self, AccessibleHost, Action, ControlType, Element, Live};
use super::window::{self, Window, WindowClass, WindowHandler, WindowSpec};
use super::worker::Job;
use super::{system, wide};
use crate::dpi::{sticky_min_size, Dpi};
use crate::icons::{Badge, Icon};
use crate::shortcuts::{head_key, shortcut_label, HeadKey, NoteAction};
use crate::sticky_bottom::{
    body_layout, footer_layout, saved_text, Body, BodyInput, FooterLayout, FooterWidths,
    FormatButton, FOOTER_FONT_PX, SEP_HEIGHT, SWITCH_RADIUS,
};
use crate::sticky_menu::{menu_items, stays_open, MenuItem, MenuSetup};
use crate::sticky_messages::{
    all_actions, button_element_id, layout_messages, messages, messages_height, save_error_text,
    Conflict, Copied, Measure, Message, MessageAction, MessageBox, MessageKind, MessageState, Role,
    COPIED_ELEMENT_ID, FONT_PX as MESSAGE_FONT_PX,
};
use crate::sticky_view::{
    areas, close_step, default_position, edge_at, focus_ring, head_layout, hit_test,
    look_after_reload, next_focus, to_device, to_logical, CloseInput, CloseStep, Edge, FocusSpot,
    HeadButton, HeadLayout, HeadParts, Hit, Rect,
};
use crate::theme::{metrics, Color, SchemeExt, FACES_REGULAR, FACES_SEMIBOLD};

/// The class of every sticky note window.
pub const CLASS: &str = "com.feoren.hangar-note.win.sticky";
const EDITOR_ID: u16 = 100;
const SAVE_TIMER: usize = 1;
const PLACE_TIMER: usize = 2;
const PROGRESS_TIMER: usize = 3;
/// Looks whether the pointer is still over the note while its tools show for the hover.
const HOVER_TIMER: usize = 4;
const HOVER_CHECK_MS: u32 = 100;
/// `BOUNDS_DELAY` of the Tauri app: a place is kept 500 ms after the last move.
const PLACE_DELAY_MS: u32 = 500;
/// `PROGRESS_DELAY_MS` of `src/NoteWindow.tsx`.
const PROGRESS_DELAY_MS: u32 = 250;
/// `WM_MOUSELEAVE`, in the Controls part of the bindings.
const WM_MOUSELEAVE: u32 = 0x02a3;
/// `DWMWCP_ROUND`.
const CORNER_ROUND: u32 = 2;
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
/// The 16 px line icons of the head and the status line's 14 px switch, 13 px cloud.
const HEAD_ICON: i32 = 16;
const SWITCH_ICON: i32 = 14;
const CLOUD_ICON: i32 = 13;
/// `.drive-sign.compact`: the logo at 14 px.
const DRIVE_LOGO: i32 = 14;
/// The head's tooltip ("Drag to move"); after the buttons' tools, which win where they overlap.
const DRAG_TOOL: u32 = 50;
const DRIVE_TOOL: u32 = 51;
const SWITCH_TOOL: u32 = 52;
const FOOTER_TOOL: u32 = 53;
/// UI Automation ids of the parts drawn here besides the head buttons and the messages.
const DRIVE_ELEMENT: u32 = 10;
const SWITCH_ELEMENT: u32 = 11;
const FOOTER_ELEMENT: u32 = 12;

/// Where a close stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Closing {
    No,
    /// Waits for the running write.
    Waiting,
    /// The last job went to the worker; the window goes with its answer.
    Finishing,
}

/// A part of the window the mouse can press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Head(HeadButton),
    /// A button of the message area, counted from the top.
    Message(usize),
    LineNumbers,
}

struct Fonts {
    title: Option<Font>,
    progress: Option<Font>,
    icon: Option<Font>,
    close_icon: Option<Font>,
    message: Option<Font>,
    footer: Option<Font>,
}

impl Fonts {
    fn new(dpi: Dpi) -> Fonts {
        Fonts {
            title: Font::first_installed(
                &FACES_SEMIBOLD,
                dpi.font_height(metrics::FONT_STICKY),
                600,
            ),
            progress: Font::first_installed(&FACES_MONO, dpi.font_height(PROGRESS_FONT), 400),
            icon: Font::first_installed(&FACES_ICONS, dpi.font_height(ICON_FONT), 400),
            close_icon: Font::first_installed(&FACES_ICONS, dpi.font_height(CLOSE_ICON_FONT), 400),
            message: Font::first_installed(&FACES_REGULAR, dpi.font_height(MESSAGE_FONT_PX), 400),
            footer: Font::first_installed(&FACES_REGULAR, dpi.font_height(FOOTER_FONT_PX), 400),
        }
    }
}

/// The message font as the layout measures it.
struct FontMeasure<'a>(Option<&'a Font>);

impl Measure for FontMeasure<'_> {
    fn height(&self, text: &str, width: i32) -> i32 {
        self.0.map_or(16, |f| f.measure(text, Some(width)).1)
    }

    fn width(&self, text: &str) -> i32 {
        self.0
            .map_or(6 * text.chars().count() as i32, |f| f.measure(text, None).0)
    }
}

/// Everything laid out for the window's size and state.
struct Parts {
    head: HeadLayout,
    body: Body,
    messages: Vec<Message>,
    boxes: Vec<MessageBox>,
    footer: FooterLayout,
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
    msg: MessageState,
    /// The messages a screen reader was told of, to announce only new ones.
    announced: Vec<MessageKind>,
    closing: Closing,
    /// "Delete note" waits for the save before the note goes to the trash.
    deleting: bool,
    dpi: Dpi,
    scheme: Scheme,
    look: Look,
    fonts: Option<Rc<Fonts>>,
    hover: Option<Part>,
    pressed: Option<Part>,
    /// The part that has the focus while the window itself has it (not the editor).
    focused: Option<FocusSpot>,
    /// Where the focus goes back to when the window is activated again.
    restore: Option<FocusSpot>,
    /// Show the focus ring: after keyboard use, not after a click (`:focus-visible`).
    cues: bool,
    shown: bool,
    place_pending: bool,
    /// Set while the editor takes a text from the file, so that text is not saved back.
    loading: bool,
    stats: Option<CursorStats>,
    line_numbers: bool,
    /// The pointer is over the note: its tools show, as they do with the focus.
    hovered: bool,
    drive: Option<DriveSign>,
    synced: bool,
}

/// One sticky note window.
pub struct Sticky {
    app: Weak<App>,
    me: RefCell<Weak<Sticky>>,
    key: NoteKey,
    folder: NoteFolder,
    writable: Cell<bool>,
    /// The note was read; a window whose note could not be read only says so.
    loaded: bool,
    window: Cell<Option<Window>>,
    editor: RefCell<Option<Editor>>,
    tips: RefCell<Option<Tooltips>>,
    menu: RefCell<Option<Rc<MenuPopup>>>,
    bar: RefCell<Option<Rc<FormatBar>>>,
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

    fn cursor_moved(&self, stats: CursorStats) {
        if let Some(sticky) = self.0.upgrade() {
            sticky.s.borrow_mut().stats = Some(stats);
            sticky.invalidate_footer();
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
            let next = next_focus(FocusSpot::Editor, backward, &sticky.ring());
            sticky.focus_spot(Some(next), true);
        }
    }

    fn focus_changed(&self, focused: bool) {
        if let Some(sticky) = self.0.upgrade() {
            if !focused {
                sticky.on_blur();
            }
            sticky.update_tools();
        }
    }

    fn is_resize_edge(&self, screen_x: i32, screen_y: i32) -> bool {
        self.0
            .upgrade()
            .is_some_and(|sticky| sticky.edge_at_screen(screen_x, screen_y).is_some())
    }

    fn pointer_moved(&self) {
        if let Some(sticky) = self.0.upgrade() {
            sticky.pointer_over();
        }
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

fn centered(r: RECT, size: i32) -> RECT {
    let left = (r.left + r.right - size) / 2;
    let top = (r.top + r.bottom - size) / 2;
    RECT {
        left,
        top,
        right: left + size,
        bottom: top + size,
    }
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
        Hit::Button(_) | Hit::Drive | Hit::Client => HTCLIENT,
    }
}

fn badge_of(sign: DriveSign) -> Option<Badge> {
    match sign {
        DriveSign::Syncing => None,
        DriveSign::Synced => Some(Badge::Synced),
        DriveSign::Quiet => Some(Badge::Quiet),
        DriveSign::Problem => Some(Badge::Problem),
    }
}

impl Sticky {
    /// Opens the sticky note of `note` at the place `look` keeps (moved onto a visible monitor),
    /// or at a default place; shown once it has painted. `index` counts the windows already open,
    /// so new ones without a place cascade. `loaded: false` opens a window for a note that could
    /// not be read: it says so and offers nothing to edit.
    pub fn open(
        app: &Rc<App>,
        class: &WindowClass,
        note: OpenedNote,
        look: NoteLook,
        index: usize,
        loaded: bool,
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
        let view = app.drive_view();
        let sticky = Rc::new(Sticky {
            app: Rc::downgrade(app),
            me: RefCell::new(Weak::new()),
            key: key.clone(),
            folder,
            writable: Cell::new(writable),
            loaded,
            window: Cell::new(None),
            editor: RefCell::new(None),
            tips: RefCell::new(None),
            menu: RefCell::new(None),
            bar: RefCell::new(None),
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
                msg: MessageState {
                    read_only: !writable,
                    load_failed: !loaded,
                    ..MessageState::default()
                },
                announced: Vec::new(),
                closing: Closing::No,
                deleting: false,
                dpi: place_dpi,
                scheme,
                look: app.look(),
                fonts: None,
                hover: None,
                pressed: None,
                focused: None,
                restore: (note.text.is_empty() && writable && loaded).then_some(FocusSpot::Editor),
                cues: false,
                shown: false,
                place_pending: false,
                loading: false,
                stats: None,
                line_numbers: app.line_numbers(),
                hovered: false,
                drive: drive_sign(&view),
                synced: is_note_synced(&view, &key.scope, &key.id),
            }),
        });
        *sticky.me.borrow_mut() = Rc::downgrade(&sticky);
        if loaded {
            sticky.s.borrow_mut().file.read(note.version.clone());
        }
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
                read_only: !writable || !loaded,
                color: note.color,
                scheme,
                dpi,
            },
            Rc::new(Events(Rc::downgrade(&sticky))),
        )?;
        editor.set_line_numbers(app.line_numbers());
        *sticky.editor.borrow_mut() = Some(editor.clone());
        if let Ok(tips) = Tooltips::create(window) {
            *sticky.tips.borrow_mut() = Some(tips);
        }
        sticky.add_tools();
        sticky.ensure_bar();
        sticky.layout();
        sticky.s.borrow_mut().loading = true;
        editor.load(&note.text);
        sticky.s.borrow_mut().loading = false;
        sticky.show(app.background());
        sticky.announce();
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

    /// The messages the window shows, for the developer probe.
    pub fn message_kinds(&self) -> Vec<MessageKind> {
        messages(&self.s.borrow().msg)
            .iter()
            .map(|m| m.kind)
            .collect()
    }

    pub fn tooltip_count(&self) -> usize {
        self.tips.borrow().as_ref().map_or(0, Tooltips::count)
    }

    /// Whether the + button can be pressed.
    pub fn new_enabled(&self) -> bool {
        self.writable.get()
    }

    pub fn color(&self) -> NoteColor {
        self.s.borrow().color
    }

    pub fn on_top(&self) -> bool {
        self.s.borrow().on_top
    }

    /// The open menu, for the developer probe.
    pub fn menu(&self) -> Option<Rc<MenuPopup>> {
        self.menu.borrow().clone()
    }

    /// The formatting bar, for the developer probe.
    pub fn bar(&self) -> Option<Rc<FormatBar>> {
        self.bar.borrow().clone()
    }

    pub fn line_numbers(&self) -> bool {
        self.s.borrow().line_numbers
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

    fn me(&self) -> Option<Rc<Sticky>> {
        self.me.borrow().upgrade()
    }

    fn tone(&self) -> NoteTone {
        let s = self.s.borrow();
        note_tone(s.color, s.scheme)
    }

    fn fonts(&self) -> Rc<Fonts> {
        let mut s = self.s.borrow_mut();
        let dpi = s.dpi;
        s.fonts
            .get_or_insert_with(|| Rc::new(Fonts::new(dpi)))
            .clone()
    }

    fn with_keys(&self, label: Key, action: NoteAction) -> String {
        let Some(app) = self.app() else {
            return String::new();
        };
        let t = app.translator();
        let label = t.t(label);
        match shortcut_label(action, t) {
            Some(keys) => t.t_with(
                Key::CommonWithShortcut,
                &[("label", &label), ("keys", &keys)],
            ),
            None => label.to_owned(),
        }
    }

    fn tooltip_text(&self, button: HeadButton) -> String {
        match button {
            HeadButton::New => self.with_keys(button.label(), NoteAction::NewNote),
            _ => self
                .app()
                .map(|app| app.translator().t(button.label()).to_owned())
                .unwrap_or_default(),
        }
    }

    // Layout.

    /// Every part laid out for the window as it is now.
    fn parts(&self) -> Parts {
        let client = self
            .window
            .get()
            .map_or(RECT::default(), |w| w.client_rect());
        let fonts = self.fonts();
        let (dpi, look, progress, drive, writable_bar) = {
            let s = self.s.borrow();
            (
                s.dpi,
                s.look,
                s.progress,
                s.drive.is_some(),
                self.writable.get() && self.loaded,
            )
        };
        let progress_width = if progress.total > 0 && look == Look::Hangar {
            fonts.progress.as_ref().map_or(0, |f| {
                f.measure(&format!("{}/{}", progress.done, progress.total), None)
                    .0
            })
        } else {
            0
        };
        let head = head_layout(
            client.right,
            dpi,
            HeadParts {
                look,
                progress_width,
                drive,
            },
        );
        let list = messages(&self.s.borrow().msg);
        let t = self.app().map(|a| a.translator());
        let measure = FontMeasure(fonts.message.as_ref());
        let sizes = t.map_or_else(Vec::new, |t| {
            layout_messages(&list, t, &measure, client.right, 0, dpi)
        });
        let body = body_layout(
            BodyInput {
                look,
                width: client.right,
                height: client.bottom,
                messages: messages_height(&sizes),
                bar: writable_bar,
            },
            dpi,
        );
        let boxes = t.map_or_else(Vec::new, |t| {
            layout_messages(&list, t, &measure, client.right, body.messages_top, dpi)
        });
        let footer = self.footer_parts(&fonts, body.footer);
        Parts {
            head,
            body,
            messages: list,
            boxes,
            footer,
        }
    }

    fn footer_strings(&self) -> Option<hangar_note_core::ui::footer::FooterText> {
        let app = self.app()?;
        let stats = self.s.borrow().stats?;
        Some(footer_text(stats, app.translator(), true))
    }

    fn footer_parts(&self, fonts: &Fonts, rect: Rect) -> FooterLayout {
        let (synced, dpi) = {
            let s = self.s.borrow();
            (s.synced, s.dpi)
        };
        let texts = self.footer_strings();
        let width = |text: &str| fonts.footer.as_ref().map_or(0, |f| f.measure(text, None).0);
        let synced_words = self
            .app()
            .map(|a| a.translator().t(Key::DriveSynced))
            .unwrap_or_default();
        let widths = match &texts {
            Some(t) => FooterWidths {
                position: t.position.as_deref().map_or(0, width),
                selected: t.selected.as_deref().map_or(0, width),
                chars: width(&t.chars),
                space: width(" "),
                synced_text: width(synced_words),
            },
            None => FooterWidths::default(),
        };
        let has_selection = texts.as_ref().is_some_and(|t| t.selected.is_some());
        footer_layout(rect, has_selection, synced, widths, dpi)
    }

    /// Puts the editor, the bar and the tooltips where the layout says.
    fn layout(&self) {
        let Some(window) = self.window.get() else {
            return;
        };
        let parts = self.parts();
        if let Some(editor) = self.editor() {
            editor.set_bounds(rect_of(parts.body.editor));
        }
        self.place_bar(&parts);
        if let Some(tips) = self.tips.borrow().as_ref() {
            for button in HeadButton::ALL {
                tips.set_rect(button.element_id(), rect_of(parts.head.button(button)));
            }
            tips.set_rect(DRAG_TOOL, rect_of(parts.head.head));
            tips.set_rect(
                DRIVE_TOOL,
                parts.head.drive.map_or(RECT::default(), rect_of),
            );
            tips.set_rect(SWITCH_TOOL, rect_of(parts.footer.switch));
            let mut text_area = rect_of(parts.footer.rect);
            text_area.left = parts.footer.switch.right;
            tips.set_rect(FOOTER_TOOL, text_area);
        }
        if let Some(menu) = self.menu() {
            if let Some(info) = self.menu_info() {
                menu.update(info);
            }
        }
        window.invalidate();
    }

    fn add_tools(&self) {
        let tips = self.tips.borrow();
        let Some(tips) = tips.as_ref() else {
            return;
        };
        let Some(app) = self.app() else {
            return;
        };
        let t = app.translator();
        let empty = RECT::default();
        for button in HeadButton::ALL {
            tips.add(button.element_id(), empty, &self.tooltip_text(button));
        }
        tips.add(DRIVE_TOOL, empty, &self.drive_name());
        tips.add(SWITCH_TOOL, empty, t.t(Key::FooterLineNumbers));
        tips.add(FOOTER_TOOL, empty, &self.footer_full());
        // Last, so the buttons' own tips win over the drag area.
        tips.add(DRAG_TOOL, empty, t.t(Key::NoteDrag));
    }

    fn drive_name(&self) -> String {
        let sign = self.s.borrow().drive;
        match (sign, self.app()) {
            (Some(sign), Some(app)) => app.translator().t(sign.name()).to_owned(),
            _ => String::new(),
        }
    }

    fn footer_full(&self) -> String {
        self.footer_strings().map(|t| t.full).unwrap_or_default()
    }

    /// Gives every tooltip its words again (a new language, a new count).
    fn retext_tools(&self) {
        let tips = self.tips.borrow();
        let (Some(tips), Some(app)) = (tips.as_ref(), self.app()) else {
            return;
        };
        let t = app.translator();
        for button in HeadButton::ALL {
            tips.set_text(button.element_id(), &self.tooltip_text(button));
        }
        tips.set_text(DRIVE_TOOL, &self.drive_name());
        tips.set_text(SWITCH_TOOL, t.t(Key::FooterLineNumbers));
        tips.set_text(FOOTER_TOOL, &self.footer_full());
        tips.set_text(DRAG_TOOL, t.t(Key::NoteDrag));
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
        if empty && self.writable.get() && self.loaded {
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

    // The messages.

    /// Changes what the messages say, lays the window out again and tells a screen reader of a
    /// message that appeared.
    fn change_messages(&self, change: impl FnOnce(&mut MessageState)) {
        let changed = {
            let mut s = self.s.borrow_mut();
            let before = s.msg;
            change(&mut s.msg);
            before != s.msg
        };
        if changed {
            self.layout();
            self.announce();
        }
    }

    /// Raises a notification for every message that was not there before: an alert interrupts,
    /// a status waits (`role="alert"` and `role="status"`).
    fn announce(&self) {
        let (Some(window), Some(app)) = (self.window.get(), self.app()) else {
            return;
        };
        let list = messages(&self.s.borrow().msg);
        let fresh: Vec<&Message> = {
            let s = self.s.borrow();
            list.iter()
                .filter(|m| !s.announced.contains(&m.kind))
                .collect()
        };
        let t = app.translator();
        for message in &fresh {
            uia::raise_notification(
                window,
                message.kind.element_id(),
                t.t(message.text),
                message.role == Role::Alert,
            );
        }
        self.s.borrow_mut().announced = list.iter().map(|m| m.kind).collect();
    }

    fn message_action(&self, index: usize) {
        let action = {
            let list = messages(&self.s.borrow().msg);
            all_actions(&list).get(index).copied()
        };
        let Some(action) = action else {
            return;
        };
        if let Some(window) = self.window.get() {
            uia::raise_invoked(window, button_element_id(index));
        }
        match action {
            MessageAction::CopyMarkdown => {
                let (Some(window), text) = (self.window.get(), self.s.borrow().text.clone()) else {
                    return;
                };
                let copied = match copy_text(window, &text) {
                    Ok(()) => Copied::Done,
                    Err(error) => {
                        if let Some(app) = self.app() {
                            app.log(&format!("copy_failed error={error}"));
                        }
                        Copied::Failed
                    }
                };
                self.change_messages(|m| m.copied = Some(copied));
                if let Some(window) = self.window.get() {
                    uia::raise_notification(
                        window,
                        COPIED_ELEMENT_ID,
                        self.app()
                            .map(|a| {
                                a.translator().t(match copied {
                                    Copied::Done => Key::NotesCopied,
                                    Copied::Failed => Key::NotesCopyFailed,
                                })
                            })
                            .unwrap_or_default(),
                        false,
                    );
                }
            }
            MessageAction::Reload => self.change_messages(|m| {
                m.copied = None;
                m.conflict = Some(Conflict::Confirm);
            }),
            MessageAction::CancelReload => {
                self.change_messages(|m| m.conflict = Some(Conflict::Changed))
            }
            MessageAction::ConfirmReload => {
                if let Some(app) = self.app() {
                    app.submit(Job::Read {
                        key: self.key.clone(),
                        purpose: super::worker::ReadFor::Fresh,
                    });
                }
            }
        }
        // The focus stays on a button that still exists, or goes to the editor.
        let still = {
            let list = messages(&self.s.borrow().msg);
            all_actions(&list).len()
        };
        let focused = self.s.borrow().focused;
        if let Some(FocusSpot::Message(i)) = focused {
            if i >= still {
                self.focus_spot(Some(FocusSpot::Editor), false);
            }
        }
    }

    /// Presses the first message button doing `action`, as a click would (developer probe).
    pub fn press_message(&self, action: MessageAction) -> bool {
        let index = {
            let list = messages(&self.s.borrow().msg);
            all_actions(&list).iter().position(|&a| a == action)
        };
        match index {
            Some(index) => {
                self.message_action(index);
                true
            }
            None => false,
        }
    }

    // Text and saving.

    fn now(&self) -> u64 {
        self.app().map_or(0, |app| app.now_ms())
    }

    fn on_text(&self, text: &str) {
        let now = self.now();
        let (arm, large_changed) = {
            let mut s = self.s.borrow_mut();
            s.text = text.to_owned();
            let large = text.len() > MAX_NOTE_BYTES;
            let changed = large != s.msg.too_large;
            // The core refuses it anyway; the last version that fits stays on disk.
            let arm = !s.loading && !large && self.writable.get() && self.loaded;
            if arm {
                s.saver.change(text, now);
            }
            (arm, changed.then_some(large))
        };
        if let Some(window) = self.window.get() {
            if arm {
                window.set_timer(SAVE_TIMER, SAVE_DELAY_MS as u32);
            }
            window.set_timer(PROGRESS_TIMER, PROGRESS_DELAY_MS);
        }
        if let Some(large) = large_changed {
            self.change_messages(|m| m.too_large = large);
        }
        self.update_bar();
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
        self.update_bar();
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
                // A flush during the last write asks for one more try; that one is refused too.
                let mut again = s.saver.finished(text, false);
                while let Some(text) = again {
                    again = s.saver.finished(text, false);
                }
                drop(s);
                self.change_messages(|m| {
                    m.conflict.get_or_insert(Conflict::Changed);
                });
                return;
            }
            s.file.version().map(str::to_owned)
        };
        app.submit(Job::Write {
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
        self.update_bar();
    }

    /// Everything typed is on disk and no write runs.
    pub fn is_saved(&self) -> bool {
        self.s.borrow().saver.is_saved()
    }

    /// The last write failed and no other runs: its text waits for the next try.
    pub fn save_failed(&self) -> bool {
        let s = self.s.borrow();
        !s.saver.is_saved() && s.saver.state() == SaveState::Failed
    }

    pub fn on_written(&self, text: String, result: std::result::Result<String, ServiceError>) {
        let (next, saved) = {
            let mut s = self.s.borrow_mut();
            match result {
                Ok(version) => {
                    s.file.read(version);
                    let next = s.saver.finished(text, true);
                    if s.saver.state() == SaveState::Saved {
                        s.leave.reset();
                    }
                    (next, Ok(()))
                }
                Err(error) => {
                    let code = error.code();
                    if code == CHANGED_CODE {
                        s.file.refused();
                    }
                    if let Some(app) = self.app.upgrade() {
                        app.log(&format!("save_failed code={code}"));
                    }
                    (s.saver.finished(text, false), Err(code))
                }
            }
        };
        match saved {
            Ok(()) => {
                let all_saved = self.s.borrow().saver.state() == SaveState::Saved;
                self.change_messages(|m| {
                    m.save_error = None;
                    if all_saved {
                        m.stuck = false;
                        m.copied = None;
                    }
                });
            }
            Err(code) if code == CHANGED_CODE => self.change_messages(|m| {
                m.conflict.get_or_insert(Conflict::Changed);
            }),
            Err(code) => self.change_messages(|m| m.save_error = Some(save_error_text(code))),
        }
        if let Some(text) = next {
            self.start_write(text);
        }
        self.update_bar();
        let (closing, deleting) = {
            let s = self.s.borrow();
            (s.closing, s.deleting)
        };
        if closing == Closing::Waiting {
            self.continue_close();
        } else if deleting {
            self.continue_delete();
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
        if !self.writable.get() || !self.loaded {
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
            app.submit(Job::Rename {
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
        self.invalidate();
    }

    /// The file changed outside: shown as it is now without a click while nothing typed here
    /// waits; a note deleted outside keeps its text and says so.
    pub fn on_reload(&self, result: std::result::Result<(OpenedNote, NoteLook), ServiceError>) {
        if !self.loaded {
            return;
        }
        let (note, look) = match result {
            Ok(found) => found,
            Err(error) => {
                if error.code() == "not-found" {
                    self.change_messages(|m| m.gone = true);
                }
                return;
            }
        };
        let (take, recolor, retopped, retitled) = {
            let mut s = self.s.borrow_mut();
            let saved = s.saver.is_saved();
            let take = s.file.follows_outside(&note.version, saved);
            let (color, on_top) = look_after_reload(
                self.writable.get(),
                (s.color, s.on_top),
                (look.color, look.on_top),
            );
            let recolor = s.color != color;
            s.color = color;
            let retopped = s.on_top != on_top;
            s.on_top = on_top;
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
        self.change_messages(|m| m.gone = false);
        if take {
            self.load_text(&note.text);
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

    /// "Discard and reload": the note as its file is now, the typed text dropped.
    pub fn on_fresh(&self, result: std::result::Result<(OpenedNote, NoteLook), ServiceError>) {
        let (note, _) = match result {
            Ok(found) => found,
            Err(error) => {
                if let Some(app) = self.app() {
                    app.log(&format!("reload_failed code={}", error.code()));
                }
                self.change_messages(|m| {
                    m.conflict = Some(Conflict::Changed);
                    m.copied = None;
                });
                return;
            }
        };
        {
            let mut s = self.s.borrow_mut();
            s.saver.reloaded();
            s.file.read(note.version.clone());
            s.text = note.text.clone();
            s.title = note.title.clone();
            s.auto_titled = note.auto_titled;
            s.progress = checklist_progress(&note.text);
            s.leave.reset();
        }
        if let Some(window) = self.window.get() {
            window.kill_timer(SAVE_TIMER);
        }
        self.load_text(&note.text);
        self.change_messages(|m| {
            m.too_large = false;
            m.save_error = None;
            m.conflict = None;
            m.stuck = false;
            m.copied = None;
            m.gone = false;
        });
        self.set_window_title();
        self.update_bar();
        self.focus_spot(Some(FocusSpot::Editor), false);
    }

    fn load_text(&self, text: &str) {
        if let Some(editor) = self.editor() {
            self.s.borrow_mut().loading = true;
            editor.load(text);
            self.s.borrow_mut().loading = false;
        }
    }

    fn retone(&self) {
        let (color, scheme) = {
            let s = self.s.borrow();
            (s.color, s.scheme)
        };
        if let Some(editor) = self.editor() {
            editor.set_look(color, scheme);
        }
        self.update_bar();
        self.refresh_menu();
        self.invalidate();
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
        self.refresh_menu();
    }

    // Changes from the app.

    /// The other writer ended and the lock is this app's now: the note can be written.
    pub fn became_writable(&self) {
        if self.writable.replace(true) {
            return;
        }
        if let Some(editor) = self.editor() {
            editor.set_read_only(!self.loaded);
        }
        self.ensure_bar();
        self.change_messages(|m| m.read_only = false);
        self.refresh_menu();
        self.layout();
    }

    /// A new language or new color names.
    pub fn relabel(&self) {
        let Some(app) = self.app() else {
            return;
        };
        let t = app.translator();
        if let Some(editor) = self.editor() {
            editor.set_texts(t.t(Key::NoteEditorLabel), t.t(Key::NotePlaceholder));
        }
        self.set_window_title();
        self.retext_tools();
        self.update_bar();
        self.refresh_menu();
        self.layout();
    }

    /// The settings name another look: the head, the bar and the menu change, the editor keeps
    /// its text, its caret and what waits to be saved.
    pub fn set_look(&self, look: Look) {
        self.s.borrow_mut().look = look;
        self.close_menu(false);
        if let Some(bar) = self.bar.borrow_mut().take() {
            bar.destroy();
        }
        self.ensure_bar();
        self.layout();
    }

    pub fn set_scheme(&self, scheme: Scheme) {
        if self.s.borrow().scheme == scheme {
            return;
        }
        self.s.borrow_mut().scheme = scheme;
        self.retone();
    }

    pub fn set_line_numbers(&self, on: bool) {
        self.s.borrow_mut().line_numbers = on;
        if let Some(editor) = self.editor() {
            editor.set_line_numbers(on);
        }
        if let Some(window) = self.window.get() {
            uia::raise_toggled(window, SWITCH_ELEMENT, on);
        }
        self.invalidate_footer();
    }

    /// Hangar Drive's view changed: the sign and the status line's cloud follow.
    pub fn drive_changed(&self) {
        let Some(app) = self.app() else {
            return;
        };
        let view = app.drive_view();
        let changed = {
            let mut s = self.s.borrow_mut();
            let sign = drive_sign(&view);
            let synced = is_note_synced(&view, &self.key.scope, &self.key.id);
            let changed = (
                sign.is_some() != s.drive.is_some(),
                sign != s.drive || synced != s.synced,
            );
            s.drive = sign;
            s.synced = synced;
            changed
        };
        if changed.1 {
            self.retext_tools();
            self.layout();
        }
    }

    pub fn on_recolored(&self, color: Option<NoteColor>) {
        if let Some(color) = color {
            self.s.borrow_mut().color = color;
            self.retone();
        }
    }

    pub fn on_topped(&self, on_top: Option<bool>) {
        if let Some(on_top) = on_top {
            self.s.borrow_mut().on_top = on_top;
            self.apply_on_top();
        }
    }

    // The place.

    fn on_moved(&self) {
        let ready = {
            let s = self.s.borrow();
            s.shown && s.closing == Closing::No && self.writable.get()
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
        app.submit(Job::Place {
            key: self.key.clone(),
            bounds,
        });
    }

    // New note.

    fn new_note(&self) {
        if !self.writable.get() {
            return;
        }
        if let Some(app) = self.app() {
            app.create_new(Some(self));
        }
    }

    // The menu.

    fn menu_setup(&self) -> MenuSetup {
        MenuSetup {
            writable: self.writable.get(),
            loaded: self.loaded,
            notes_area: false,
        }
    }

    fn menu_info(&self) -> Option<MenuInfo> {
        let app = self.app()?;
        let window = self.window.get()?;
        let t = app.translator();
        let names = app.color_names();
        let setup = self.menu_setup();
        let labels = menu_items(setup)
            .into_iter()
            .map(|item| match item {
                MenuItem::Swatch(color) => own_color_name(color, &names)
                    .map_or_else(|| t.t(color_label_key(color)).to_owned(), str::to_owned),
                other => other.label().map(|k| t.t(k).to_owned()).unwrap_or_default(),
            })
            .collect();
        let s = self.s.borrow();
        Some(MenuInfo {
            setup,
            color: s.color,
            on_top: s.on_top,
            labels,
            heading: t.t(Key::NoteColor).to_owned(),
            name: t.t(Key::NoteMenu).to_owned(),
            look: s.look,
            scheme: s.scheme,
            dpi: s.dpi,
            width: window.client_rect().right,
        })
    }

    fn refresh_menu(&self) {
        if let (Some(menu), Some(info)) = (self.menu(), self.menu_info()) {
            menu.update(info);
        }
    }

    /// Opens the menu, or closes it when it is open; `keyboard` puts the focus ring on the first
    /// (or with `last`, the last) entry.
    pub fn toggle_menu(&self, keyboard: Option<bool>) {
        if self.menu().is_some() {
            self.close_menu(keyboard.is_some());
            return;
        }
        let (Some(me), Some(app), Some(window), Some(info)) =
            (self.me(), self.app(), self.window.get(), self.menu_info())
        else {
            return;
        };
        match MenuPopup::open(&me, app.menu_class(), window, info, keyboard) {
            Ok(menu) => {
                *self.menu.borrow_mut() = Some(menu);
                self.s.borrow_mut().focused = None;
                self.invalidate();
            }
            Err(error) => app.log(&format!("menu_failed error={error}")),
        }
    }

    /// Closes the menu; `to_button` gives the focus back to "…" (Escape, a second press).
    fn close_menu(&self, to_button: bool) {
        let Some(menu) = self.menu.borrow_mut().take() else {
            return;
        };
        menu.destroy();
        if to_button {
            self.focus_spot(Some(FocusSpot::Button(HeadButton::Menu)), true);
        }
        self.invalidate();
    }

    /// The menu asks to close: Escape (`to_button`), or its focus went elsewhere.
    pub fn menu_closed(&self, to_button: bool) {
        self.close_menu(to_button);
    }

    /// Tab in the menu: closed, and the focus moves on from its button.
    pub fn menu_leave(&self, backward: bool) {
        self.close_menu(false);
        let next = next_focus(FocusSpot::Button(HeadButton::Menu), backward, &self.ring());
        self.focus_spot(Some(next), true);
    }

    /// What an entry of the menu does. Read only, a color and "Keep on top" change this window
    /// for this run and nothing is written (ADR 0009).
    pub fn menu_choose(&self, item: MenuItem) {
        if !self.loaded {
            return;
        }
        let app = self.app();
        let writable = self.writable.get();
        match item {
            MenuItem::Swatch(color) => match (&app, writable) {
                (Some(app), true) => app.submit(Job::SetColor {
                    key: self.key.clone(),
                    folder: self.folder.clone(),
                    color,
                }),
                _ => self.on_recolored(Some(color)),
            },
            MenuItem::OnTop => {
                let on_top = !self.s.borrow().on_top;
                match (&app, writable) {
                    (Some(app), true) => app.submit(Job::SetOnTop {
                        key: self.key.clone(),
                        on_top,
                    }),
                    _ => self.on_topped(Some(on_top)),
                }
            }
            MenuItem::AllNotes => {}
            MenuItem::Delete => self.delete(),
        }
        if !stays_open(item) {
            self.close_menu(false);
        }
    }

    /// "Delete note": saved first, so nothing typed is lost, then into the trash.
    fn delete(&self) {
        if !self.writable.get() || !self.loaded {
            return;
        }
        self.s.borrow_mut().deleting = true;
        self.flush();
        self.continue_delete();
    }

    fn continue_delete(&self) {
        let state = self.s.borrow().saver.state();
        match state {
            SaveState::Saving | SaveState::Pending => {}
            SaveState::Failed => {
                // A failed write keeps the note, as on close: its text exists only here.
                self.s.borrow_mut().deleting = false;
            }
            SaveState::Saved => {
                let Some(app) = self.app() else {
                    return;
                };
                {
                    let mut s = self.s.borrow_mut();
                    s.deleting = false;
                    s.saver.dispose();
                    s.closing = Closing::Finishing;
                }
                app.submit(Job::Trash {
                    key: self.key.clone(),
                    folder: self.folder.clone(),
                });
            }
        }
    }

    // The formatting bar.

    fn bar_info(&self) -> Option<BarInfo> {
        let app = self.app()?;
        let t = app.translator();
        let s = self.s.borrow();
        let state = s.saver.state();
        let unsaved = state == SaveState::Failed || s.msg.too_large;
        drop(s);
        let names = FormatButton::ALL
            .iter()
            .map(|b| t.t(b.label()).to_owned())
            .collect();
        let tips = FormatButton::ALL
            .iter()
            .map(|b| self.with_keys(b.label(), b.action()))
            .collect();
        let s = self.s.borrow();
        Some(BarInfo {
            look: s.look,
            tone: note_tone(s.color, s.scheme),
            dpi: s.dpi,
            names,
            tips,
            name: t.t(Key::FormatBar).to_owned(),
            saved: t.t(saved_text(state, s.msg.too_large)).to_owned(),
            unsaved,
        })
    }

    /// Creates the bar while the note can be written; read only, there is none.
    fn ensure_bar(&self) {
        if !(self.writable.get() && self.loaded) || self.bar.borrow().is_some() {
            return;
        }
        let (Some(me), Some(app), Some(window), Some(info)) =
            (self.me(), self.app(), self.window.get(), self.bar_info())
        else {
            return;
        };
        match FormatBar::create(&me, app.bar_class(), window, RECT::default(), info) {
            Ok(bar) => *self.bar.borrow_mut() = Some(bar),
            Err(error) => app.log(&format!("bar_failed error={error}")),
        }
    }

    fn update_bar(&self) {
        let bar = self.bar();
        if let (Some(bar), Some(info)) = (bar, self.bar_info()) {
            bar.update(info);
        }
    }

    /// Whether the focus is in this note (its editor, its menu, a button of it) while it is the
    /// active window.
    fn has_focus_within(&self) -> bool {
        let Some(window) = self.window.get() else {
            return false;
        };
        // SAFETY: no arguments, and plain handles.
        unsafe {
            let focus = GetFocus();
            GetForegroundWindow() == window.hwnd()
                && (focus == window.hwnd() || IsChild(window.hwnd(), focus).as_bool())
        }
    }

    fn place_bar(&self, parts: &Parts) {
        let Some(bar) = self.bar() else {
            return;
        };
        let shown = {
            let s = self.s.borrow();
            s.hovered
        } || self.has_focus_within();
        match parts.body.bar {
            Some(rect) => bar.place(rect_of(rect), shown),
            None => bar.place(RECT::default(), false),
        }
    }

    /// The bar shows while the note has the focus or the pointer (`toolsShown`).
    fn update_tools(&self) {
        let parts = self.parts();
        self.place_bar(&parts);
        self.invalidate();
    }

    /// The pointer is over the note: its tools show until it leaves.
    pub fn pointer_over(&self) {
        let was = std::mem::replace(&mut self.s.borrow_mut().hovered, true);
        if !was {
            if let Some(window) = self.window.get() {
                window.set_timer(HOVER_TIMER, HOVER_CHECK_MS);
            }
            self.update_tools();
        }
    }

    fn check_hover(&self) {
        let Some(window) = self.window.get() else {
            return;
        };
        let mut point = POINT::default();
        // SAFETY: `point` is a local the call fills; the other calls take plain values.
        let inside = unsafe {
            let _ = GetCursorPos(&mut point);
            let under = WindowFromPoint(point);
            !under.is_invalid() && GetAncestor(under, GA_ROOT) == window.hwnd()
        };
        if !inside {
            window.kill_timer(HOVER_TIMER);
            self.s.borrow_mut().hovered = false;
            self.update_tools();
        }
    }

    /// A formatting toggle from the bar, on the editor's selection; the focus stays where it is.
    pub fn format(&self, action: NoteAction) {
        if let Some(editor) = self.editor() {
            editor.format(action);
        }
    }

    /// Switches the line numbers of every sticky note (the status line's switch).
    pub fn toggle_line_numbers(&self) {
        let on = !self.s.borrow().line_numbers;
        match self.app() {
            Some(app) => app.set_line_numbers(on),
            None => self.set_line_numbers(on),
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
        self.close_menu(false);
        self.flush();
        self.continue_close();
    }

    fn continue_close(&self) {
        let Some(app) = self.app() else {
            return;
        };
        let now = app.now_ms();
        let writable = self.writable.get() && self.loaded;
        let step = {
            let mut s = self.s.borrow_mut();
            let s = &mut *s;
            let input = CloseInput {
                writing: s.saver.state() == SaveState::Saving,
                saved: s.saver.state() == SaveState::Saved,
                too_large: s.msg.too_large,
                writable,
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
                self.s.borrow_mut().closing = Closing::No;
                app.log("close_unsaved");
                self.change_messages(|m| {
                    m.stuck = true;
                    m.copied = None;
                });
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
                app.submit(Job::Trash {
                    key: self.key.clone(),
                    folder: self.folder.clone(),
                });
            }
            CloseStep::Close { retitle } => {
                if let Some(title) = retitle {
                    app.submit(Job::Rename {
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
        if self.writable.get() {
            app.submit(Job::Close {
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
                }
                self.change_messages(|m| m.save_error = Some(save_error_text(error.code())));
            }
        }
    }

    fn destroy(&self) {
        if let Some(window) = self.window.get() {
            let _ = window.destroy();
        }
    }

    // Focus and the buttons.

    fn message_buttons(&self) -> usize {
        all_actions(&messages(&self.s.borrow().msg)).len()
    }

    fn ring(&self) -> Vec<FocusSpot> {
        focus_ring(self.writable.get(), self.message_buttons())
    }

    /// Moves the focus to the editor, a button, or (`None`) the window itself; `keyboard` shows
    /// the focus ring.
    fn focus_spot(&self, spot: Option<FocusSpot>, keyboard: bool) {
        let Some(window) = self.window.get() else {
            return;
        };
        {
            let mut s = self.s.borrow_mut();
            s.cues = keyboard;
            s.focused = spot.filter(|&f| f != FocusSpot::Editor);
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
                if let Some(id) = spot.and_then(spot_element) {
                    uia::raise_focus_changed(window, id);
                }
            }
        }
        self.invalidate();
    }

    fn press_part(&self, part: Part, keyboard: bool) {
        match part {
            Part::Head(button) => self.invoke(button, keyboard),
            Part::Message(index) => self.message_action(index),
            Part::LineNumbers => self.toggle_line_numbers(),
        }
    }

    fn invoke(&self, button: HeadButton, keyboard: bool) {
        if let Some(window) = self.window.get() {
            uia::raise_invoked(window, button.element_id());
        }
        match button {
            HeadButton::New => self.new_note(),
            HeadButton::Menu => self.toggle_menu(keyboard.then_some(false)),
            HeadButton::Close => self.request_close(),
        }
    }

    /// Presses a head button as a click would, for the developer probe.
    pub fn press(&self, button: HeadButton) {
        if button == HeadButton::New && !self.writable.get() {
            return;
        }
        self.invoke(button, false);
    }

    fn invalidate(&self) {
        if let Some(window) = self.window.get() {
            window.invalidate();
        }
    }

    fn invalidate_footer(&self) {
        if let Some(tips) = self.tips.borrow().as_ref() {
            tips.set_text(FOOTER_TOOL, &self.footer_full());
        }
        self.invalidate();
    }

    fn part_at(&self, parts: &Parts, x: i32, y: i32) -> Option<Part> {
        if let Some(button) = parts.head.button_at(x, y) {
            return Some(Part::Head(button));
        }
        let mut index = 0;
        for b in &parts.boxes {
            for &(_, rect) in &b.buttons {
                if rect.contains(x, y) {
                    return Some(Part::Message(index));
                }
                index += 1;
            }
        }
        parts
            .footer
            .switch
            .contains(x, y)
            .then_some(Part::LineNumbers)
    }

    fn part_enabled(&self, part: Part) -> bool {
        part != Part::Head(HeadButton::New) || self.writable.get()
    }

    fn on_key(&self, vk: u16) -> bool {
        let focused = self.s.borrow().focused;
        let key = head_key(&key_press(vk));
        match key {
            HeadKey::Next | HeadKey::Previous => {
                let backward = key == HeadKey::Previous;
                let from = focused.unwrap_or(FocusSpot::Editor);
                // From the window itself (after Escape) Tab starts at the first part after the
                // editor, Shift+Tab at the last.
                let next = next_focus(from, backward, &self.ring());
                self.focus_spot(Some(next), true);
                true
            }
            HeadKey::Activate | HeadKey::Open { .. } => {
                let part = match focused {
                    Some(FocusSpot::Button(b)) => Part::Head(b),
                    Some(FocusSpot::Message(i)) => Part::Message(i),
                    Some(FocusSpot::LineNumbers) => Part::LineNumbers,
                    Some(FocusSpot::Editor) | None => return false,
                };
                if let HeadKey::Open { last } = key {
                    if part != Part::Head(HeadButton::Menu) {
                        return false;
                    }
                    self.toggle_menu(Some(last));
                    return true;
                }
                self.s.borrow_mut().cues = true;
                if self.part_enabled(part) {
                    self.press_part(part, true);
                }
                true
            }
            HeadKey::Note(NoteAction::NewNote) => {
                self.new_note();
                true
            }
            HeadKey::Note(NoteAction::Leave) => {
                if self.menu().is_some() {
                    self.close_menu(true);
                } else {
                    self.focus_spot(None, true);
                }
                true
            }
            HeadKey::Note(_) | HeadKey::Pass => false,
        }
    }

    fn on_mouse_move(&self, window: Window, lparam: LPARAM) {
        let (x, y) = point_of(lparam);
        let parts = self.parts();
        let hit = self.part_at(&parts, x, y);
        let changed = {
            let mut s = self.s.borrow_mut();
            let changed = s.hover != hit;
            s.hover = hit;
            changed
        };
        self.pointer_over();
        if changed {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: window.hwnd(),
                dwHoverTime: 0,
            };
            // SAFETY: a filled local.
            let _ = unsafe { TrackMouseEvent(&mut track) };
            self.invalidate();
        }
    }

    // Painting.

    fn paint(&self, window: Window) {
        let fonts = self.fonts();
        let parts = self.parts();
        let client = window.client_rect();
        let tone = self.tone();
        let app = self.app();
        let t = app.as_ref().map(|a| a.translator());
        let footer_texts = self.footer_strings();
        let has_menu = self.menu().is_some();
        let paint = Paint::begin(window);
        let canvas = paint.canvas();
        let s = self.s.borrow();
        let dpi = s.dpi;
        let tokens = s.scheme.tokens();
        let background: Color = tone.background.into();
        let header: Color = tone.header.into();
        let text: Color = tone.text.into();
        let muted: Color = tone.muted.into();
        let accent: Color = tone.accent.into();
        let has_focus = window.has_focus();
        let radius = dpi.px(6);
        let ring_for = |rect: RECT, radius: i32| {
            let gap = dpi.px(metrics::FOCUS_OFFSET);
            let ring = dpi.line(metrics::FOCUS_RING);
            let outer = RECT {
                left: rect.left - gap - ring,
                top: rect.top - gap - ring,
                right: rect.right + gap + ring,
                bottom: rect.bottom + gap + ring,
            };
            canvas.stroke_round_rect(outer, radius + gap + ring, ring, accent);
        };
        let focused_here = |spot: FocusSpot| s.cues && has_focus && s.focused == Some(spot);

        canvas.fill_rect(client, background);
        // The head.
        let head = &parts.head;
        canvas.fill_rect(rect_of(head.head), header);
        if let (Some(rect), Some(font)) = (head.title, fonts.title.as_ref()) {
            canvas.text(&s.title, rect_of(rect), font, text, TextLayout::Left);
        }
        if let (Some(rect), Some(font)) = (head.progress, fonts.progress.as_ref()) {
            let digits = format!("{}/{}", s.progress.done, s.progress.total);
            canvas.text(&digits, rect_of(rect), font, muted, TextLayout::Center);
        }
        for button in HeadButton::ALL {
            let rect = rect_of(head.button(button));
            let part = Part::Head(button);
            let enabled = self.part_enabled(part);
            let open = button == HeadButton::Menu && has_menu;
            let hot = enabled && (s.hover == Some(part) || s.pressed == Some(part) || open);
            if hot {
                let percent = if s.pressed == Some(part) { 20 } else { 12 };
                canvas.fill_round_rect(rect, radius, mix(text, percent, header));
            }
            let color = if !enabled {
                mix(muted, 45, header)
            } else if hot {
                text
            } else {
                muted
            };
            match button {
                HeadButton::New => {
                    if let Some(font) = fonts.icon.as_ref() {
                        canvas.text(ADD_GLYPH, rect, font, color, TextLayout::Center);
                    }
                }
                HeadButton::Close => {
                    if let Some(font) = fonts.close_icon.as_ref() {
                        canvas.text(CLOSE_GLYPH, rect, font, color, TextLayout::Center);
                    }
                }
                HeadButton::Menu => draw_icon(
                    &canvas,
                    Icon::More,
                    centered(rect, dpi.px(HEAD_ICON)),
                    color,
                ),
            }
            if focused_here(FocusSpot::Button(button)) {
                ring_for(rect, radius);
            }
        }
        if let (Some(rect), Some(sign)) = (head.drive, s.drive) {
            let badge = badge_of(sign).map(|badge| {
                let (fill, sign_color) = match badge {
                    Badge::Synced => (tokens.drive, tokens.on_drive),
                    Badge::Quiet => (tokens.muted, tokens.panel),
                    Badge::Problem => (tokens.warn, tokens.on_warn),
                };
                (
                    badge,
                    BadgeTone {
                        fill,
                        sign: sign_color,
                        ground: header,
                    },
                )
            });
            draw_logo(
                &canvas,
                centered(rect_of(rect), dpi.px(DRIVE_LOGO)),
                badge,
                dpi.get() as f32 / 96.0,
            );
        }

        // The messages.
        let mut button_index = 0;
        for (message, b) in parts.messages.iter().zip(&parts.boxes) {
            if message.tinted {
                canvas.fill_rect(rect_of(b.rect), mix(header, 70, background));
            }
            if let (Some(font), Some(t)) = (fonts.message.as_ref(), t) {
                canvas.text(
                    t.t(message.text),
                    rect_of(b.text),
                    font,
                    text,
                    TextLayout::Wrap,
                );
                for &(action, rect) in &b.buttons {
                    let r = rect_of(rect);
                    let part = Part::Message(button_index);
                    let hot = s.hover == Some(part) || s.pressed == Some(part);
                    let under = if message.tinted {
                        mix(header, 70, background)
                    } else {
                        background
                    };
                    if hot {
                        canvas.fill_round_rect(r, radius, mix(text, 10, under));
                    }
                    canvas.stroke_round_rect(r, radius, dpi.line(1), mix(text, 25, under));
                    canvas.text(t.t(action.label()), r, font, text, TextLayout::Center);
                    if focused_here(FocusSpot::Message(button_index)) {
                        ring_for(r, radius);
                    }
                    button_index += 1;
                }
                if let (Some(rect), Some(key)) = (b.copied, message.copied) {
                    canvas.text(t.t(key), rect_of(rect), font, text, TextLayout::Wrap);
                }
            }
        }

        // The status line.
        let footer = &parts.footer;
        let f = rect_of(footer.rect);
        canvas.fill_rect(f, mix(header, 60, background));
        canvas.fill_rect(
            RECT {
                bottom: f.top + dpi.line(1),
                ..f
            },
            mix(text, 10, mix(header, 60, background)),
        );
        let ground = mix(header, 60, background);
        let switch = rect_of(footer.switch);
        let switch_hot = s.hover == Some(Part::LineNumbers);
        if s.line_numbers {
            canvas.fill_round_rect(switch, dpi.px(SWITCH_RADIUS), mix(text, 12, ground));
        }
        let switch_color = if s.line_numbers || switch_hot {
            text
        } else {
            muted
        };
        draw_icon(
            &canvas,
            Icon::LineNumbers,
            centered(switch, dpi.px(SWITCH_ICON)),
            switch_color,
        );
        if focused_here(FocusSpot::LineNumbers) {
            ring_for(switch, dpi.px(SWITCH_RADIUS));
        }
        if let Some(cloud) = footer.cloud {
            draw_icon(
                &canvas,
                Icon::CloudCheck,
                centered(rect_of(cloud), dpi.px(CLOUD_ICON)),
                muted,
            );
        }
        if let Some(font) = fonts.footer.as_ref() {
            if let (Some(rect), Some(t)) = (footer.synced_text, t) {
                canvas.text(
                    t.t(Key::DriveSynced),
                    rect_of(rect),
                    font,
                    muted,
                    TextLayout::Left,
                );
            }
            if let Some(texts) = &footer_texts {
                if let (Some(rect), Some(words)) = (footer.position, texts.position.as_deref()) {
                    canvas.text(words, rect_of(rect), font, muted, TextLayout::Right);
                }
                if let (Some(rect), Some(words)) = (footer.selected, texts.selected.as_deref()) {
                    canvas.text(words, rect_of(rect), font, muted, TextLayout::Right);
                }
                canvas.text(
                    &texts.chars,
                    rect_of(footer.chars),
                    font,
                    muted,
                    TextLayout::Right,
                );
            }
        }
        if let Some(sep) = footer.separator {
            let r = rect_of(sep);
            let _ = SEP_HEIGHT;
            canvas.fill_rect(r, mix(muted, 45, ground));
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
            let parts = self.parts();
            editor.set_dpi(dpi, rect_of(parts.body.editor));
        }
        self.update_bar();
        self.layout();
    }

    fn on_setting_change(&self, lparam: LPARAM) {
        let area = PCWSTR(lparam.0 as *const u16);
        // SAFETY: for WM_SETTINGCHANGE a non-null lParam is a NUL-terminated string that lives
        // while the message is handled.
        let color_set =
            !area.is_null() && crate::theme::is_color_set_change(unsafe { area.as_wide() });
        if let (true, Some(app)) = (color_set, self.app()) {
            self.set_scheme(app.scheme());
        }
    }
}

/// The UI Automation id of a focus spot drawn in the window.
fn spot_element(spot: FocusSpot) -> Option<u32> {
    match spot {
        FocusSpot::Editor => None,
        FocusSpot::Button(b) => Some(b.element_id()),
        FocusSpot::Message(i) => Some(button_element_id(i)),
        FocusSpot::LineNumbers => Some(SWITCH_ELEMENT),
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
                    &self.parts().head,
                    resizable,
                );
                Some(LRESULT(hit_code(hit) as isize))
            }
            // The drag area moves the window: the move cursor says so (Windows has no "grab").
            WM_SETCURSOR if (lparam.0 & 0xffff) as u32 == HTCAPTION => {
                // SAFETY: a system cursor; SetCursor takes any valid cursor handle.
                if let Ok(cursor) = unsafe { LoadCursorW(None, IDC_SIZEALL) } {
                    // SAFETY: as above.
                    unsafe { SetCursor(Some(cursor)) };
                    return Some(LRESULT(1));
                }
                None
            }
            // Over the drag area the tooltip control sees no client mouse moves; they are
            // relayed, so "Drag to move" shows there too.
            WM_NCMOUSEMOVE | WM_NCLBUTTONDOWN => {
                if wparam.0 == HTCAPTION as usize {
                    let (x, y) = point_of(lparam);
                    let point = window.screen_to_client(x, y);
                    if let Some(tips) = self.tips.borrow().as_ref() {
                        tips.relay(point.x, point.y, msg == WM_NCLBUTTONDOWN);
                    }
                    if msg == WM_NCMOUSEMOVE {
                        self.pointer_over();
                    } else {
                        self.close_menu(false);
                    }
                }
                None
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
                    HOVER_TIMER => self.check_hover(),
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
                            self.invalidate();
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
                self.invalidate();
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point_of(lparam);
                let parts = self.parts();
                let hit = self.part_at(&parts, x, y);
                if hit != Some(Part::Head(HeadButton::Menu)) {
                    self.close_menu(false);
                }
                if let Some(part) = hit {
                    self.s.borrow_mut().pressed = Some(part);
                    // SAFETY: our own window takes the mouse until the button goes up.
                    unsafe { SetCapture(window.hwnd()) };
                    self.invalidate();
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let pressed = self.s.borrow_mut().pressed.take();
                // SAFETY: no arguments; harmless if the capture is not ours.
                let _ = unsafe { ReleaseCapture() };
                if let Some(part) = pressed {
                    self.invalidate();
                    let (x, y) = point_of(lparam);
                    let parts = self.parts();
                    if self.part_enabled(part) && self.part_at(&parts, x, y) == Some(part) {
                        self.s.borrow_mut().cues = false;
                        self.press_part(part, false);
                    }
                }
                Some(LRESULT(0))
            }
            WM_KEYDOWN => self.on_key(wparam.0 as u16).then_some(LRESULT(0)),
            WM_SETFOCUS | WM_KILLFOCUS => {
                self.update_tools();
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
                    // Leaving the window closes the menu.
                    self.close_menu(false);
                    self.update_tools();
                    return None;
                }
                // Coming back may be the moment the other writer has ended.
                if let Some(app) = self.app() {
                    app.check_access();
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
                self.update_tools();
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
                for timer in [SAVE_TIMER, PLACE_TIMER, PROGRESS_TIMER, HOVER_TIMER] {
                    window.kill_timer(timer);
                }
                if let Some(menu) = self.menu.borrow_mut().take() {
                    menu.destroy();
                }
                if let Some(bar) = self.bar.borrow_mut().take() {
                    bar.destroy();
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
        // `parts` borrows the state mutably for its fonts; a query that arrives while it is
        // borrowed answers nothing instead of panicking in the window procedure.
        if self.s.try_borrow_mut().is_err() {
            return Vec::new();
        }
        let parts = self.parts();
        let full = self.footer_full();
        let drive_name = self.drive_name();
        let Ok(s) = self.s.try_borrow() else {
            return Vec::new();
        };
        let has_focus = window.has_focus();
        let t = app.translator();
        let focused = |spot: FocusSpot| has_focus && s.focused == Some(spot);
        let mut list: Vec<Element> = HeadButton::ALL
            .into_iter()
            .map(|button| Element {
                enabled: button != HeadButton::New || self.writable.get(),
                focused: focused(FocusSpot::Button(button)),
                ..Element::button(
                    button.element_id(),
                    t.t(button.label()).to_owned(),
                    button.automation_id().to_owned(),
                    rect_of(parts.head.button(button)),
                )
            })
            .collect();
        if let Some(rect) = parts.head.drive {
            list.insert(
                1,
                Element {
                    control: ControlType::Image,
                    action: Action::None,
                    focusable: false,
                    ..Element::button(
                        DRIVE_ELEMENT,
                        drive_name,
                        "sticky.drive".to_owned(),
                        rect_of(rect),
                    )
                },
            );
        }
        let mut index = 0;
        for (message, b) in parts.messages.iter().zip(&parts.boxes) {
            list.push(Element {
                control: ControlType::Text,
                action: Action::None,
                focusable: false,
                live: Some(match message.role {
                    Role::Status => Live::Polite,
                    Role::Alert => Live::Assertive,
                }),
                ..Element::button(
                    message.kind.element_id(),
                    t.t(message.text).to_owned(),
                    message.kind.automation_id().to_owned(),
                    rect_of(b.text),
                )
            });
            for &(action, rect) in &b.buttons {
                list.push(Element {
                    focused: focused(FocusSpot::Message(index)),
                    ..Element::button(
                        button_element_id(index),
                        t.t(action.label()).to_owned(),
                        action.automation_id().to_owned(),
                        rect_of(rect),
                    )
                });
                index += 1;
            }
            if let (Some(rect), Some(key)) = (b.copied, message.copied) {
                list.push(Element {
                    control: ControlType::Text,
                    action: Action::None,
                    focusable: false,
                    live: Some(Live::Polite),
                    ..Element::button(
                        COPIED_ELEMENT_ID,
                        t.t(key).to_owned(),
                        "sticky.message.copied".to_owned(),
                        rect_of(rect),
                    )
                });
            }
        }
        list.push(Element {
            action: Action::Toggle(s.line_numbers),
            focused: focused(FocusSpot::LineNumbers),
            ..Element::button(
                SWITCH_ELEMENT,
                t.t(Key::FooterLineNumbers).to_owned(),
                "sticky.lineNumbers".to_owned(),
                rect_of(parts.footer.switch),
            )
        });
        if !full.is_empty() {
            let mut rect = rect_of(parts.footer.rect);
            rect.left = parts.footer.switch.right;
            list.push(Element {
                control: ControlType::Group,
                action: Action::None,
                focusable: false,
                ..Element::button(FOOTER_ELEMENT, full, "sticky.status".to_owned(), rect)
            });
        }
        list
    }

    fn invoke(&self, _window: Window, id: u32) -> bool {
        if self.s.try_borrow_mut().is_err() {
            return false;
        }
        if let Some(button) = HeadButton::from_element_id(id) {
            if button == HeadButton::New && !self.writable.get() {
                return false;
            }
            Sticky::invoke(self, button, false);
            return true;
        }
        if id == SWITCH_ELEMENT {
            self.toggle_line_numbers();
            return true;
        }
        let buttons = self.message_buttons();
        match (0..buttons).find(|&i| button_element_id(i) == id) {
            Some(index) => {
                self.message_action(index);
                true
            }
            None => false,
        }
    }

    fn focus(&self, _window: Window, id: u32) -> bool {
        if self.s.try_borrow_mut().is_err() {
            return false;
        }
        let spot = self
            .ring()
            .into_iter()
            .find(|&spot| spot_element(spot) == Some(id));
        match spot {
            Some(spot) => {
                self.focus_spot(Some(spot), true);
                true
            }
            None => false,
        }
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
