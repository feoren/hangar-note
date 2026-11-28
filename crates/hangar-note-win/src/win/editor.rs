//! The note editor: RichEdit with the live Markdown styling, task boxes that a click ticks, the
//! formatting toggles, the list keys, a placeholder and the cursor's numbers for the status line.
//! The native counterpart of `src/editor.ts`; the text stays plain Markdown with LF line ends.
//!
//! How it fits together:
//! - The text is the single source. After every change (`EN_CHANGE`) and selection move
//!   (`EN_SELCHANGE`, both forwarded by the parent through [`Editor::on_parent_message`]) the
//!   editor posts itself one refresh: it reads the text, styles it with
//!   `hangar_note_core::ui::markdown_style` and applies only the runs whose look changed, through
//!   the Text Object Model with the undo history suspended and the drawing frozen, so neither
//!   undo nor the screen sees the styling.
//! - A task's `[ ]` (and the bullet before it) is drawn in the background color and a box is
//!   drawn over it after RichEdit paints; a click on it flips the character in the text, one undo
//!   step. Screen readers read the text, `- [ ] Milch`.
//! - Keys are caught before RichEdit sees them (`crate::shortcuts::editor_key`): the note's
//!   shortcuts, RichEdit's formatting keys (swallowed), Tab, Enter and Backspace for lists.
//! - Line numbers (off by default in a sticky note) stand in a column of their own left of the
//!   text, drawn over RichEdit's margin after it paints, like the boxes: a number on the first
//!   visual line of each paragraph, the caret's line stronger while the editor has the focus,
//!   and a faint rule. They follow scrolling and every change through the same redraw.
//!
//! State lives in a `RefCell` that is never borrowed across a call into RichEdit: RichEdit sends
//! messages back (to this subclass and to the parent) from inside many of its calls.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use hangar_note_core::meta::NoteColor;
use hangar_note_core::ui::colors::{contrast_ratio, note_tone, NoteTone, Rgb, Scheme};
use hangar_note_core::ui::cursor_stats::{
    count_chars, cursor_stats_with_length, CursorStats, CursorStore, RECOUNT_DELAY_MS,
};
use hangar_note_core::ui::list_edit::{
    continue_markup, delete_indent_backward, delete_markup_backward, indent_list,
    newline_and_indent,
};
use hangar_note_core::ui::markdown_style::{
    runs_to_apply, shift_runs, shift_tasks, style, text_change, without, Change, Style, Styled,
    TaskBox, Tone,
};
use hangar_note_core::ui::note_text::{toggle_wrap, LinePrefix, TextEdit};
use windows::core::{Result, BSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::UI::Controls::RichEdit::{
    tomFalse, tomLineSpaceMultiple, tomNone, tomSingle, tomTrue, ITextFont, EN_SELCHANGE,
};
use windows::Win32::UI::Controls::NMHDR;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, MapVirtualKeyW, SetFocus, MAPVK_VK_TO_CHAR, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN,
    VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GetCursorPos, GetWindowLongPtrW, HideCaret, LoadCursorW,
    PeekMessageW, SetCursor, SetWindowLongPtrW, ShowCaret, EN_CHANGE, GWLP_USERDATA, GWLP_WNDPROC,
    HTCLIENT, IDC_HAND, MSG, PM_REMOVE, WM_APP, WM_CHAR, WM_COMMAND, WM_DESTROY,
    WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY,
    WM_NCHITTEST, WM_NOTIFY, WM_PAINT, WM_SETCURSOR, WM_SETFOCUS, WM_SIZE, WM_TIMER, WM_VSCROLL,
    WNDPROC,
};

use super::paint::{Font, TextLayout, WindowDc};
use super::richedit::RichEdit;
use super::window::Window;
use crate::dpi::Dpi;
use crate::editor_view::{
    box_place, caret_outside_boxes, from_richedit, line_prefix_edit, line_spacing, points, run_px,
    to_richedit, LengthCount, LengthNeed, FONT_PX, LINE_HEIGHT, PADDING_SIDE, PADDING_TOP,
    RESTYLE_AT_ONCE, TASK_BOX, TASK_RADIUS, TEXT_LIMIT,
};
use crate::shortcuts::{editor_key, EditorKey, KeyPress, Modifiers, NoteAction};
use crate::theme::{Color, FACES_REGULAR};

/// The editor's posted refresh, coalescing a burst of notifications into one pass.
const WM_EDITOR_REFRESH: u32 = WM_APP + 0x3b0;
/// The timer of the length recount of a long text, on the control.
const COUNT_TIMER: usize = 0x484e_0001;
/// The timer that styles a long text once typing pauses.
const RESTYLE_TIMER: usize = 0x484e_0002;
const RESTYLE_DELAY_MS: u32 = 150;
/// The timer that applies waiting runs in idle time; timers come after input and painting, so
/// typing stays ahead of it.
const STYLE_TIMER: usize = 0x484e_0003;
/// Time for applying runs off screen: in the pass after a change, and per idle tick.
const FIRST_PASS: Duration = Duration::from_millis(12);
const IDLE_PASS: Duration = Duration::from_millis(8);
/// `MK_LBUTTON` in a mouse message's `wParam`.
const MK_LBUTTON: usize = 0x0001;
/// The faces of `--mono` that Windows can have.
const FACES_MONO: [&str; 3] = ["Cascadia Mono", "Cascadia Code", "Consolas"];
/// The check mark of the Windows icon fonts (CheckMark, U+E73E in both).
const CHECK_GLYPH: &str = "\u{e73e}";
const FACES_ICONS: [&str; 2] = ["Segoe Fluent Icons", "Segoe MDL2 Assets"];

/// What the editor tells its window.
pub trait EditorEvents {
    /// The text changed (typing, a toggle, a tick); LF line ends.
    fn text_changed(&self, _text: &str) {}
    /// The cursor's numbers for the status line changed.
    fn cursor_moved(&self, _stats: CursorStats) {}
    /// A shortcut the window handles: a new note, or leaving the editor (Escape).
    fn action(&self, _action: NoteAction) {}
    /// Tab outside a list: the focus should move on (`backward` for Shift+Tab).
    fn tab_out(&self, _backward: bool) {}
    /// The editor got or lost the keyboard focus.
    fn focus_changed(&self, _focused: bool) {}
    /// Whether a screen point over the editor belongs to its window's resize edge: the mouse then
    /// passes through to the window (`HTTRANSPARENT`), which resizes. A frameless window's edges
    /// lie over its content.
    fn is_resize_edge(&self, _screen_x: i32, _screen_y: i32) -> bool {
        false
    }
    /// The mouse moved over the editor (its window shows its tools while pointed at).
    fn pointer_moved(&self) {}
}

/// How an editor starts.
pub struct EditorSetup<'a> {
    /// The accessible name (`note.editorLabel`).
    pub label: &'a str,
    /// Shown while the note is empty (`note.placeholder`).
    pub placeholder: &'a str,
    pub read_only: bool,
    pub color: NoteColor,
    pub scheme: Scheme,
    pub dpi: Dpi,
}

/// The timings of the last refresh, for the developer log.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RefreshTiming {
    /// Reading the text out of RichEdit.
    pub read_ms: f64,
    /// Parsing and comparing the runs.
    pub style_ms: f64,
    /// Applying the changed runs.
    pub apply_ms: f64,
    /// How many runs were applied.
    pub runs: usize,
    /// How many runs still wait for idle time.
    pub pending: usize,
    /// The text's length in UTF-16 units.
    pub units: usize,
}

/// The fonts of the box and the placeholder, per DPI.
struct OverlayFonts {
    check: Option<Font>,
    placeholder: Option<Font>,
}

struct State {
    /// The text as last styled, in RichEdit's units and as the note's LF text.
    units: Vec<u16>,
    text: String,
    version: u64,
    styled: Styled,
    /// The runs the control shows once `pending` is applied; a gap is a span whose look is not
    /// known (just typed), which the next styling applies.
    shown: Vec<Run>,
    /// Runs still to apply, sorted.
    pending: Vec<Run>,
    fonts: HashMap<Style, ITextFont>,
    tone: NoteTone,
    dpi: Dpi,
    control_dpi: u32,
    body_face: String,
    mono_face: String,
    /// RichEdit's multiple line spacing for `line-height: 1.5`.
    spacing: f32,
    overlay: Option<OverlayFonts>,
    read_only: bool,
    placeholder: String,
    line_numbers: bool,
    /// Where each paragraph starts, for the text of `line_starts_version`.
    line_starts: Vec<usize>,
    line_starts_version: Option<u64>,
    /// The gutter's width in device pixels while line numbers show: the numbers' column with
    /// its gap, without the rule.
    gutter: i32,
    /// The client rectangle the editor last got, to lay the text out again.
    bounds: Option<RECT>,
    /// The caret after the last refresh, to tell which way it moved into a box.
    caret: usize,
    length: LengthCount,
    stats: CursorStore,
    timing: RefreshTiming,
}

type Run = hangar_note_core::ui::markdown_style::Run;

struct Shared {
    edit: RichEdit,
    events: Rc<dyn EditorEvents>,
    /// RichEdit's own window procedure, called for everything this subclass passes on.
    original: Cell<isize>,
    state: RefCell<State>,
    /// Set while the editor applies styles, so the notifications that causes are ignored.
    styling: Cell<bool>,
    refresh_posted: Cell<bool>,
}

/// The editor of one window; cheap to clone, all clones are the same editor.
#[derive(Clone)]
pub struct Editor(Rc<Shared>);

impl Editor {
    /// Creates the editor as a child of `parent` with control id `id`, empty; [`Editor::load`]
    /// puts a note in.
    pub fn create(
        parent: Window,
        id: u16,
        setup: &EditorSetup<'_>,
        events: Rc<dyn EditorEvents>,
    ) -> Result<Editor> {
        let mut edit = RichEdit::create(parent, id, TEXT_LIMIT)?;
        // A missing name is a loss for screen readers, not a reason to have no editor.
        let _ = edit.set_accessible_name(setup.label);
        let tone = note_tone(setup.color, setup.scheme);
        edit.set_background(tone.background.into());
        edit.set_read_only(setup.read_only);
        let control_dpi = edit.control_dpi();
        let state = State {
            units: Vec::new(),
            text: String::new(),
            version: 0,
            styled: Styled::default(),
            shown: Vec::new(),
            pending: Vec::new(),
            fonts: HashMap::new(),
            tone,
            dpi: setup.dpi,
            control_dpi,
            body_face: installed_face(&FACES_REGULAR),
            mono_face: installed_face(&FACES_MONO),
            spacing: 1.0,
            overlay: None,
            read_only: setup.read_only,
            placeholder: setup.placeholder.to_owned(),
            line_numbers: false,
            line_starts: vec![0],
            line_starts_version: None,
            gutter: 0,
            bounds: None,
            caret: 0,
            length: LengthCount::default(),
            stats: CursorStore::default(),
            timing: RefreshTiming::default(),
        };
        let shared = Rc::new(Shared {
            edit,
            events,
            original: Cell::new(0),
            state: RefCell::new(state),
            styling: Cell::new(false),
            refresh_posted: Cell::new(false),
        });
        let editor = Editor(shared);
        editor.subclass();
        editor.update_spacing();
        Ok(editor)
    }

    fn subclass(&self) {
        let hwnd = self.0.edit.hwnd();
        let raw = Rc::into_raw(self.0.clone());
        // SAFETY: stores the reference taken above in the control's user data (free for the
        // application, RichEdit keeps its data elsewhere) and swaps in `edit_proc`; WM_NCDESTROY
        // puts the original procedure back and releases the reference exactly once.
        let original = unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, edit_proc as *const () as isize)
        };
        self.0.original.set(original);
    }

    /// The control's handle, for focus and for the developer log.
    pub fn hwnd(&self) -> HWND {
        self.0.edit.hwnd()
    }

    /// Runs a change the program makes (a load, the styling) also on a read-only note: RichEdit's
    /// Text Object Model refuses every change while the control is read-only, its own as well as
    /// the person's, so a read-only note would open empty.
    fn as_program<R>(&self, change: impl FnOnce() -> R) -> R {
        let read_only = self.0.state.borrow().read_only;
        if read_only {
            self.0.edit.set_read_only(false);
        }
        let result = change();
        if read_only {
            self.0.edit.set_read_only(true);
        }
        result
    }

    /// Puts `text` in (any line ends) with an empty undo history and the cursor at the end, as
    /// `load` in `src/editor.ts` does.
    pub fn load(&self, text: &str) {
        self.as_program(|| self.load_text(text));
    }

    fn load_text(&self, text: &str) {
        let shared = &self.0;
        let units = to_richedit(text);
        shared.styling.set(true);
        let _ = shared.edit.replace(0, usize::MAX >> 1, &units);
        shared.styling.set(false);
        shared.edit.empty_undo();
        {
            let mut state = shared.state.borrow_mut();
            state.units.clear();
            state.shown.clear();
            state.length.reset();
            state.caret = units.len();
        }
        self.restyle_all();
        shared.edit.set_selection(units.len(), units.len());
        self.refresh();
    }

    /// The text as the note keeps it, LF line ends.
    pub fn text(&self) -> String {
        from_richedit(&self.0.edit.text_units())
    }

    pub fn focus(&self) {
        // SAFETY: plain handle of this thread's control.
        let _ = unsafe { SetFocus(Some(self.hwnd())) };
    }

    pub fn timing(&self) -> RefreshTiming {
        self.0.state.borrow().timing
    }

    pub fn tasks(&self) -> Vec<TaskBox> {
        self.0.state.borrow().styled.tasks.clone()
    }

    /// Moves the editor in its parent's client pixels and lays the text out with the padding of
    /// `.cm-content` (8 px above, 14 px at the sides), right of the line numbers where they show.
    pub fn set_bounds(&self, rect: RECT) {
        let shared = &self.0;
        shared.state.borrow_mut().bounds = Some(rect);
        shared.edit.set_bounds(rect);
        self.update_format_rect();
    }

    fn update_format_rect(&self) {
        let shared = &self.0;
        let (dpi, numbers, gutter) = {
            let state = shared.state.borrow();
            (state.dpi, state.line_numbers, state.gutter)
        };
        let client = shared.edit.window().client_rect();
        let left = if numbers {
            gutter + dpi.line(1) + dpi.px(GUTTER_TEXT_GAP) + dpi.px(PADDING_SIDE)
        } else {
            dpi.px(PADDING_SIDE)
        };
        shared.edit.set_format_rect(RECT {
            left,
            top: dpi.px(PADDING_TOP),
            right: (client.right - dpi.px(PADDING_SIDE)).max(left + 1),
            bottom: client.bottom,
        });
    }

    /// Shows or hides the line numbers.
    pub fn set_line_numbers(&self, on: bool) {
        {
            let mut state = self.0.state.borrow_mut();
            if state.line_numbers == on {
                return;
            }
            state.line_numbers = on;
        }
        self.update_gutter(true);
        // The text moves sideways; RichEdit repaints, the overlay follows.
        self.0.edit.window().invalidate();
        self.draw_overlay();
    }

    pub fn line_numbers(&self) -> bool {
        self.0.state.borrow().line_numbers
    }

    /// The gutter's width for the text's line count; lays the text out again when it changed, or
    /// at once with `force`.
    fn update_gutter(&self, force: bool) {
        self.ensure_overlay_fonts();
        let (on, lines, dpi) = {
            let mut state = self.0.state.borrow_mut();
            let version = state.version;
            if state.line_starts_version != Some(version) {
                state.line_starts = line_starts(&state.units);
                state.line_starts_version = Some(version);
            }
            (state.line_numbers, state.line_starts.len(), state.dpi)
        };
        let digit = self
            .0
            .state
            .borrow()
            .overlay
            .as_ref()
            .and_then(|f| f.placeholder.as_ref().map(|font| font.measure("0", None).0))
            .unwrap_or_else(|| dpi.px(8));
        let width = if on {
            gutter_width(lines, digit, dpi.px(GUTTER_NUMBER_GAP))
        } else {
            0
        };
        let changed = {
            let mut state = self.0.state.borrow_mut();
            let changed = state.gutter != width;
            state.gutter = width;
            changed
        };
        if changed || force {
            self.update_format_rect();
        }
    }

    /// Gives the editor its texts again (the language changed).
    pub fn set_texts(&self, label: &str, placeholder: &str) {
        let _ = self.0.edit.rename_accessible(label);
        self.0.state.borrow_mut().placeholder = placeholder.to_owned();
        self.0.edit.window().invalidate();
        self.draw_overlay();
    }

    /// A new DPI (the window moved to another monitor): sizes, spacing and fonts anew.
    pub fn set_dpi(&self, dpi: Dpi, bounds: RECT) {
        {
            let mut state = self.0.state.borrow_mut();
            state.dpi = dpi;
            state.fonts.clear();
            state.overlay = None;
        }
        self.0.state.borrow_mut().control_dpi = self.0.edit.control_dpi();
        self.set_bounds(bounds);
        self.update_spacing();
        self.as_program(|| self.restyle_all());
    }

    /// Another note color or color scheme.
    pub fn set_look(&self, color: NoteColor, scheme: Scheme) {
        let tone = note_tone(color, scheme);
        {
            let mut state = self.0.state.borrow_mut();
            state.tone = tone;
            state.fonts.clear();
        }
        self.0.edit.set_background(tone.background.into());
        self.as_program(|| self.restyle_all());
    }

    pub fn set_read_only(&self, read_only: bool) {
        self.0.state.borrow_mut().read_only = read_only;
        self.0.edit.set_read_only(read_only);
        self.draw_overlay();
    }

    pub fn undo(&self) {
        self.0.edit.undo();
    }

    pub fn redo(&self) {
        self.0.edit.redo();
    }

    pub fn can_undo(&self) -> bool {
        self.0.edit.can_undo()
    }

    /// Selects `anchor..head` (the caret at `head`).
    pub fn select(&self, anchor: usize, head: usize) {
        self.0.edit.set_selection(anchor, head);
    }

    /// The top left of the character at `cp` in the control's client pixels.
    pub fn pos_of(&self, cp: usize) -> POINT {
        self.0.edit.pos_from_char(cp)
    }

    /// Selects the whole text as the control holds it now, also before a posted refresh has
    /// read a change; RichEdit clamps the end to the text's length.
    pub fn select_all(&self) {
        self.0.edit.set_selection(0, usize::MAX);
    }

    /// A formatting toggle on the selection or its lines (`format` in `src/editor.ts`); ignored
    /// for actions that are no formatting and while read-only.
    pub fn format(&self, action: NoteAction) {
        if self.0.state.borrow().read_only {
            return;
        }
        let text = self.text();
        let (anchor, head) = self.0.edit.selection();
        let (from, to) = (anchor.min(head), anchor.max(head));
        let edit = match action {
            NoteAction::Bold => toggle_wrap(&text, from, to, "**"),
            NoteAction::Italic => toggle_wrap(&text, from, to, "*"),
            NoteAction::Strike => toggle_wrap(&text, from, to, "~~"),
            NoteAction::Bullet => line_prefix_edit(&text, from, to, LinePrefix::Bullet),
            NoteAction::Task => line_prefix_edit(&text, from, to, LinePrefix::Task),
            NoteAction::NewNote | NoteAction::Leave => return,
        };
        self.apply(&edit);
    }

    /// Ticks or unticks a task, one undo step; nothing while read-only.
    pub fn toggle_task(&self, task: TaskBox) {
        if self.0.state.borrow().read_only {
            return;
        }
        let mark = if task.checked { b' ' } else { b'x' };
        let edit = &self.0.edit;
        edit.stop_group_typing();
        let _ = edit.replace(task.mark, task.mark + 1, &[u16::from(mark)]);
        edit.stop_group_typing();
        self.refresh();
    }

    /// Applies an edit of the core's text logic as one undo step and selects what it says.
    fn apply(&self, change: &TextEdit) {
        let edit = &self.0.edit;
        edit.stop_group_typing();
        let _ = edit.replace(change.from, change.to, &to_richedit(&change.insert));
        edit.set_selection(change.selection.anchor, change.selection.head);
        edit.stop_group_typing();
        self.refresh();
    }

    /// Handles the parent's `WM_COMMAND` and `WM_NOTIFY` for this control; `true` when it was
    /// one of its notifications.
    pub fn on_parent_message(&self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
        let hwnd = self.hwnd();
        let ours = match msg {
            WM_COMMAND => {
                lparam.0 == hwnd.0 as isize && ((wparam.0 >> 16) & 0xffff) as u32 == EN_CHANGE
            }
            WM_NOTIFY if lparam.0 != 0 => {
                // SAFETY: for WM_NOTIFY, lParam points to an NMHDR the sender owns for the
                // length of the message.
                let header = unsafe { &*(lparam.0 as *const NMHDR) };
                header.hwndFrom == hwnd && header.code == EN_SELCHANGE
            }
            _ => false,
        };
        if ours && !self.0.styling.get() {
            self.post_refresh();
        }
        ours
    }

    fn post_refresh(&self) {
        if !self.0.refresh_posted.replace(true) {
            let _ = self
                .0
                .edit
                .window()
                .post(WM_EDITOR_REFRESH, WPARAM(0), LPARAM(0));
        }
    }

    /// Brings styling, caret and the cursor's numbers up to the control's text. A long text is
    /// only followed on each keystroke (runs and boxes move with the change) and styled anew once
    /// typing pauses.
    pub fn refresh(&self) {
        let shared = &self.0;
        shared.refresh_posted.set(false);
        let started = Instant::now();
        let units = shared.edit.text_units();
        let read_ms = ms_since(started);
        let change = text_change(&shared.state.borrow().units, &units);
        if let Some(change) = change {
            if units.len() > RESTYLE_AT_ONCE {
                self.follow(units, change);
                shared
                    .edit
                    .window()
                    .set_timer(RESTYLE_TIMER, RESTYLE_DELAY_MS);
            } else {
                self.restyle(units, read_ms);
            }
            let text = shared.state.borrow().text.clone();
            shared.events.text_changed(&text);
        }
        self.keep_caret_outside_boxes();
        self.report_cursor(false);
        if self.0.state.borrow().line_numbers {
            self.update_gutter(false);
        }
        self.draw_overlay();
    }

    /// Takes a change in without styling: what is shown, what waits and the boxes move with it;
    /// the changed span is restyled with the next styling.
    fn follow(&self, units: Vec<u16>, change: Change) {
        let text = from_richedit(&units);
        {
            let mut state = self.0.state.borrow_mut();
            state.shown = shift_runs(&state.shown, change);
            state.pending = shift_runs(&state.pending, change);
            state.styled.tasks = shift_tasks(&state.styled.tasks, change);
            state.units = units;
            state.text = text;
            state.version += 1;
        }
        if change.inserted > 0 {
            self.set_spacing(change.at, change.at + change.inserted);
        }
    }

    /// Everything styled anew: after a load, a new look or DPI. The whole text gets the plain
    /// look in one call first, so only the styled runs remain, and those on screen come first.
    fn restyle_all(&self) {
        let shared = &self.0;
        let units = shared.edit.text_units();
        let len = units.len();
        let plain = Run {
            from: 0,
            to: len,
            style: Style::default(),
        };
        let fonts = self.fonts_for(&[plain]);
        if let (Some(font), Ok(range)) = (fonts.get(&plain.style), shared.edit.range(0, len)) {
            shared.styling.set(true);
            shared.edit.suspend_undo(true);
            // SAFETY: a live range and font of this control.
            let _ = unsafe { range.SetFont(font) };
            shared.edit.suspend_undo(false);
            shared.styling.set(false);
        }
        self.set_spacing(0, len);
        {
            let mut state = shared.state.borrow_mut();
            state.shown = if len > 0 { vec![plain] } else { Vec::new() };
            state.pending.clear();
            state.units = units.clone();
        }
        self.restyle(units, 0.0);
    }

    /// Styles the text anew and applies what changed, within the time budget of one pass; the
    /// rest follows in idle time ([`Editor::apply_pending`]).
    fn restyle(&self, units: Vec<u16>, read_ms: f64) {
        let shared = &self.0;
        let started = Instant::now();
        let text = from_richedit(&units);
        let styled = style(&text);
        let (apply, change) = {
            let state = shared.state.borrow();
            let change = text_change(&state.units, &units);
            let (shown, pending) = match change {
                Some(c) => (shift_runs(&state.shown, c), shift_runs(&state.pending, c)),
                None => (state.shown.clone(), state.pending.clone()),
            };
            (
                runs_to_apply(&without(&shown, &pending), None, &styled.runs),
                change,
            )
        };
        if let Some(c) = change {
            if c.inserted > 0 {
                self.set_spacing(c.at, c.at + c.inserted);
            }
        }
        let style_ms = ms_since(started);
        {
            let mut state = shared.state.borrow_mut();
            state.timing = RefreshTiming {
                read_ms,
                style_ms,
                units: units.len(),
                ..RefreshTiming::default()
            };
            state.units = units;
            state.text = text;
            state.version += 1;
            state.shown = styled.runs.clone();
            state.styled = styled;
            state.pending = apply;
        }
        self.apply_pending(FIRST_PASS);
    }

    /// Applies waiting runs: those on screen at once, the others until `budget` is spent; what is
    /// left goes on with the next idle tick.
    fn apply_pending(&self, budget: Duration) {
        let shared = &self.0;
        let window = shared.edit.window();
        window.kill_timer(STYLE_TIMER);
        let frame = shared.edit.format_rect();
        let first = shared.edit.char_from_pos(frame.left, frame.top);
        let last = shared.edit.char_from_pos(frame.right, frame.bottom) + 1;
        let pending = std::mem::take(&mut shared.state.borrow_mut().pending);
        if pending.is_empty() {
            shared.state.borrow_mut().timing.pending = 0;
            return;
        }
        let fonts = self.fonts_for(&pending);
        let started = Instant::now();
        let mut done = vec![false; pending.len()];
        let on_screen = |r: &Run| r.from < last && r.to > first;
        shared.styling.set(true);
        shared.edit.suspend_undo(true);
        shared.edit.freeze(true);
        let order = pending
            .iter()
            .enumerate()
            .filter(|(_, r)| on_screen(r))
            .chain(pending.iter().enumerate().filter(|(_, r)| !on_screen(r)));
        let mut applied = 0;
        for (index, run) in order {
            if !on_screen(run) && started.elapsed() >= budget {
                break;
            }
            if let (Some(font), Ok(range)) =
                (fonts.get(&run.style), shared.edit.range(run.from, run.to))
            {
                // SAFETY: a live range and font of this control.
                let _ = unsafe { range.SetFont(font) };
            }
            done[index] = true;
            applied += 1;
        }
        shared.edit.freeze(false);
        shared.edit.suspend_undo(false);
        shared.styling.set(false);
        let left: Vec<Run> = pending
            .into_iter()
            .zip(done)
            .filter_map(|(run, done)| (!done).then_some(run))
            .collect();
        let waiting = !left.is_empty();
        {
            let mut state = shared.state.borrow_mut();
            state.timing.apply_ms += ms_since(started);
            state.timing.runs += applied;
            state.timing.pending = left.len();
            state.pending = left;
        }
        if waiting {
            window.set_timer(STYLE_TIMER, 1);
        }
    }

    /// Finishes a styling that waits for a pause or for idle time, at once (developer probe).
    pub fn finish_styling(&self) {
        self.0.edit.window().kill_timer(RESTYLE_TIMER);
        let units = self.0.edit.text_units();
        self.restyle(units, 0.0);
        while self.0.state.borrow().timing.pending > 0 {
            self.apply_pending(Duration::MAX);
        }
    }

    /// The prepared fonts for every style in `runs`, made where missing.
    fn fonts_for(&self, runs: &[Run]) -> HashMap<Style, ITextFont> {
        let mut out = HashMap::new();
        for run in runs {
            if out.contains_key(&run.style) {
                continue;
            }
            let cached = self.0.state.borrow().fonts.get(&run.style).cloned();
            let font = match cached {
                Some(font) => font,
                None => match self.make_font(run.style) {
                    Ok(font) => {
                        self.0
                            .state
                            .borrow_mut()
                            .fonts
                            .insert(run.style, font.clone());
                        font
                    }
                    Err(_) => continue,
                },
            };
            out.insert(run.style, font);
        }
        out
    }

    fn make_font(&self, look: Style) -> Result<ITextFont> {
        let (face, size, color) = {
            let state = self.0.state.borrow();
            let face = if look.mono {
                state.mono_face.clone()
            } else {
                state.body_face.clone()
            };
            let size = points(run_px(look.size), state.dpi.get(), state.control_dpi);
            (face, size, tone_color(&state.tone, look.tone))
        };
        let font = self.0.edit.blank_font()?;
        let flag = |on: bool| if on { tomTrue.0 } else { tomFalse.0 };
        // SAFETY: calls on a font object of this control.
        unsafe {
            font.SetName(&BSTR::from(face.as_str()))?;
            font.SetSize(size)?;
            font.SetBold(flag(look.bold))?;
            font.SetItalic(flag(look.italic))?;
            font.SetStrikeThrough(flag(look.strike))?;
            font.SetUnderline(if look.underline {
                tomSingle.0
            } else {
                tomNone.0
            })?;
            font.SetForeColor(color.colorref() as i32)?;
        }
        Ok(font)
    }

    /// Measures the body face's natural line height at this DPI for RichEdit's line spacing.
    fn update_spacing(&self) {
        let (face, dpi) = {
            let state = self.0.state.borrow();
            (state.body_face.clone(), state.dpi)
        };
        let px = dpi.px_f(FONT_PX);
        let natural = Font::first_installed(&[face.as_str()], dpi.font_height(FONT_PX), 400)
            .and_then(|f| f.natural_line_height())
            .unwrap_or(px);
        self.0.state.borrow_mut().spacing = line_spacing(px as f32, natural as f32);
    }

    /// Sets the line spacing on the paragraphs of `from..to`, outside the undo history.
    fn set_spacing(&self, from: usize, to: usize) {
        let spacing = self.0.state.borrow().spacing;
        let edit = &self.0.edit;
        if let Ok(range) = edit.range(from, to) {
            self.0.styling.set(true);
            edit.suspend_undo(true);
            // SAFETY: a live range of this control and the paragraph object it returns.
            let _ = unsafe {
                range
                    .GetPara()
                    .and_then(|para| para.SetLineSpacing(tomLineSpaceMultiple.0, spacing))
            };
            edit.suspend_undo(false);
            self.0.styling.set(false);
        }
    }

    /// A caret that landed inside a task box goes to the box's edge.
    fn keep_caret_outside_boxes(&self) {
        let (anchor, head) = self.0.edit.selection();
        let target = {
            let mut state = self.0.state.borrow_mut();
            let previous = state.caret;
            state.caret = head;
            if anchor != head {
                return;
            }
            let near = state.styled.tasks_in(head, head + 1);
            caret_outside_boxes(near, previous, head)
        };
        if let Some(pos) = target {
            self.0.state.borrow_mut().caret = pos;
            self.0.edit.set_selection(pos, pos);
        }
    }

    /// Reports the cursor's numbers when they changed; a long text's length is recounted only
    /// after typing pauses.
    fn report_cursor(&self, now: bool) {
        let (anchor, head) = self.0.edit.selection();
        let (stats, later) = {
            let mut state = self.0.state.borrow_mut();
            let (version, units) = (state.version, state.units.len());
            let (length, later) = match state.length.request(version, units, now) {
                LengthNeed::Known(length) => (length, false),
                LengthNeed::CountNow => {
                    let length = count_chars(&state.text);
                    state.length.store(version, length);
                    (length, false)
                }
                LengthNeed::Later(length) => (length, true),
            };
            let stats = cursor_stats_with_length(&state.text, anchor, head, length);
            (state.stats.set(Some(stats)).then_some(stats), later)
        };
        if later {
            self.0
                .edit
                .window()
                .set_timer(COUNT_TIMER, RECOUNT_DELAY_MS as u32);
        }
        if let Some(stats) = stats {
            self.0.events.cursor_moved(stats);
        }
    }

    /// The task boxes on screen and where they are, in the control's client pixels.
    fn visible_boxes(&self) -> Vec<(TaskBox, crate::editor_view::BoxPlace)> {
        let edit = &self.0.edit;
        let frame = edit.format_rect();
        let first = edit.char_from_pos(frame.left, frame.top);
        let last = edit.char_from_pos(frame.right, frame.bottom);
        let (tasks, dpi) = {
            let state = self.0.state.borrow();
            (state.styled.tasks_in(first, last + 1).to_vec(), state.dpi)
        };
        let line = dpi.px_f(FONT_PX * LINE_HEIGHT);
        let size = dpi.px(TASK_BOX);
        tasks
            .into_iter()
            .map(|task| {
                let start = edit.pos_from_char(task.from);
                let end = edit.pos_from_char(task.to);
                let end_x = if end.y == start.y {
                    end.x
                } else {
                    start.x + size
                };
                (task, box_place(start.x, end_x, start.y, line, size))
            })
            .collect()
    }

    fn box_at(&self, x: i32, y: i32) -> Option<TaskBox> {
        self.visible_boxes()
            .into_iter()
            .find(|(_, place)| place.hit.contains(x, y))
            .map(|(task, _)| task)
    }

    /// Draws the line numbers beside the text: the gutter painted over in the note's background,
    /// a number on the first visual line of each paragraph on screen, the rule.
    fn draw_gutter(&self) {
        let edit = &self.0.edit;
        let (gutter, tone, dpi, focused_line) = {
            let state = self.0.state.borrow();
            if !state.line_numbers {
                return;
            }
            let (_, head) = edit.selection();
            let line = state.line_starts.partition_point(|&s| s <= head).max(1) - 1;
            (state.gutter, state.tone, state.dpi, line)
        };
        self.ensure_overlay_fonts();
        let Some(target) = WindowDc::get(edit.window()) else {
            return;
        };
        let client = edit.window().client_rect();
        let canvas = target.canvas();
        let background: Color = tone.background.into();
        let muted: Color = tone.muted.into();
        let rule = dpi.line(1);
        canvas.fill_rect(
            RECT {
                left: 0,
                top: 0,
                right: gutter + rule,
                bottom: client.bottom,
            },
            background,
        );
        canvas.fill_rect(
            RECT {
                left: gutter,
                top: 0,
                right: gutter + rule,
                bottom: client.bottom,
            },
            Color::rgba(muted.r, muted.g, muted.b, GUTTER_RULE_PERCENT).over(background),
        );
        let has_focus = edit.window().has_focus();
        let frame = edit.format_rect();
        let first = edit.char_from_pos(frame.left, frame.top);
        let line_height = dpi.px_f(FONT_PX * LINE_HEIGHT);
        let state = self.0.state.borrow();
        let Some(font) = state.overlay.as_ref().and_then(|f| f.placeholder.as_ref()) else {
            return;
        };
        let starts = &state.line_starts;
        let from = starts.partition_point(|&s| s <= first).max(1) - 1;
        let number_right = gutter - dpi.px(GUTTER_NUMBER_GAP);
        for (index, &start) in starts.iter().enumerate().skip(from) {
            let y = edit.pos_from_char(start).y;
            if y >= client.bottom {
                break;
            }
            if y + line_height <= 0 {
                continue;
            }
            let strong = has_focus && index == focused_line;
            let percent = if strong {
                GUTTER_ACTIVE_PERCENT
            } else {
                GUTTER_NUMBER_PERCENT
            };
            canvas.text(
                &(index + 1).to_string(),
                RECT {
                    left: 0,
                    top: y,
                    right: number_right,
                    bottom: y + line_height,
                },
                font,
                Color::rgba(muted.r, muted.g, muted.b, percent).over(background),
                TextLayout::Right,
            );
        }
    }

    /// Draws the task boxes and, for an empty note, the placeholder over what RichEdit painted.
    fn draw_overlay(&self) {
        self.draw_gutter();
        let boxes = self.visible_boxes();
        let edit = &self.0.edit;
        let frame = edit.format_rect();
        let (empty, read_only, tone, dpi) = {
            let state = self.0.state.borrow();
            (
                state.units.is_empty(),
                state.read_only,
                state.tone,
                state.dpi,
            )
        };
        if boxes.is_empty() && !empty {
            return;
        }
        self.ensure_overlay_fonts();
        let Some(target) = WindowDc::get(edit.window()) else {
            return;
        };
        target.clip(frame);
        let canvas = target.canvas();
        // SAFETY: the control owns the caret on this thread; shown again below.
        let hidden = unsafe { HideCaret(Some(edit.hwnd())) }.is_ok();
        let state = self.0.state.borrow();
        let fonts = state.overlay.as_ref();
        let background: Color = tone.background.into();
        let radius = dpi.px(TASK_RADIUS);
        let line = dpi.line(1);
        for (task, place) in &boxes {
            let square = rect_of(place.square);
            canvas.fill_rect(rect_of(place.hit), background);
            if task.checked {
                let accent: Color = tone.accent.into();
                canvas.fill_round_rect(square, radius, accent);
                if let Some(font) = fonts.and_then(|f| f.check.as_ref()) {
                    canvas.text(
                        CHECK_GLYPH,
                        square,
                        font,
                        check_color(tone.accent),
                        TextLayout::Center,
                    );
                }
            } else {
                canvas.fill_round_rect(square, radius, background);
                let border: Color = if read_only {
                    tone.muted.into()
                } else {
                    tone.text.into()
                };
                canvas.stroke_round_rect(square, radius, line, border);
            }
        }
        if empty {
            if let Some(font) = fonts.and_then(|f| f.placeholder.as_ref()) {
                let height = dpi.px_f(FONT_PX * LINE_HEIGHT);
                let place = RECT {
                    left: frame.left,
                    top: frame.top,
                    right: frame.right,
                    bottom: frame.top + height,
                };
                canvas.text(
                    &state.placeholder,
                    place,
                    font,
                    tone.muted.into(),
                    TextLayout::Left,
                );
            }
        }
        drop(state);
        if hidden {
            // SAFETY: pairs the HideCaret above.
            let _ = unsafe { ShowCaret(Some(edit.hwnd())) };
        }
    }

    fn ensure_overlay_fonts(&self) {
        if self.0.state.borrow().overlay.is_some() {
            return;
        }
        let (dpi, body) = {
            let state = self.0.state.borrow();
            (state.dpi, state.body_face.clone())
        };
        let fonts = OverlayFonts {
            check: Font::first_installed(&FACES_ICONS, dpi.font_height(10.0), 400),
            placeholder: Font::first_installed(&[body.as_str()], dpi.font_height(FONT_PX), 400),
        };
        self.0.state.borrow_mut().overlay = Some(fonts);
    }

    /// A key press the editor handles itself; `true` when RichEdit must not see it.
    fn on_key_down(&self, vk: u16) -> bool {
        let read_only = self.0.state.borrow().read_only;
        let press = key_press(vk);
        let key = editor_key(&press, read_only);
        match key {
            EditorKey::Note(action @ (NoteAction::NewNote | NoteAction::Leave)) => {
                self.0.events.action(action);
                true
            }
            EditorKey::Note(action) => {
                self.format(action);
                true
            }
            EditorKey::Indent { outdent } => {
                let text = self.text();
                let (anchor, head) = self.0.edit.selection();
                // A read-only note indents nothing, so Tab moves on there, as in CodeMirror.
                match indent_list(&text, anchor, head, !outdent) {
                    Some(edit) if !read_only => self.apply(&edit),
                    _ => self.0.events.tab_out(outdent),
                }
                true
            }
            // Enter continues a list or quote; elsewhere, and with Shift, a new line keeps the
            // indentation (`insertNewlineAndIndent`), never RichEdit's bare paragraph break.
            EditorKey::Enter | EditorKey::LineBreak => {
                let (anchor, head) = self.0.edit.selection();
                let text = self.text();
                let continued = (key == EditorKey::Enter && anchor == head)
                    .then(|| continue_markup(&text, head))
                    .flatten();
                let edit = continued.unwrap_or_else(|| newline_and_indent(&text, anchor, head));
                self.apply(&edit);
                true
            }
            EditorKey::Backspace => {
                let (anchor, head) = self.0.edit.selection();
                if anchor != head {
                    return false;
                }
                let text = self.text();
                match delete_markup_backward(&text, head)
                    .or_else(|| delete_indent_backward(&text, head))
                {
                    Some(edit) => {
                        self.apply(&edit);
                        true
                    }
                    None => false,
                }
            }
            EditorKey::Redo => {
                self.0.edit.redo();
                true
            }
            EditorKey::Swallow => true,
            EditorKey::Pass => false,
        }
    }

    /// The subclass: every message of the RichEdit control passes here first.
    fn on_edit_message(&self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_KEYDOWN => {
                if self.on_key_down(wparam.0 as u16) {
                    drop_typed_char(hwnd);
                    return LRESULT(0);
                }
            }
            WM_CHAR => {
                // Control characters other than backspace, Enter and Ctrl+Backspace's DEL would
                // land in the text as invisible characters (Ctrl+K, Ctrl+Enter's LF).
                let unit = wparam.0 as u32;
                if unit < 0x20 && unit != 0x08 && unit != 0x0d {
                    return LRESULT(0);
                }
            }
            WM_MOUSEMOVE => self.0.events.pointer_moved(),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let (x, y) = point_of(lparam);
                if let Some(task) = self.box_at(x, y) {
                    // As in the Tauri editor, the box takes the click without moving the caret
                    // or the focus.
                    self.toggle_task(task);
                    return LRESULT(0);
                }
            }
            WM_NCHITTEST => {
                let (x, y) = point_of(lparam);
                if self.0.events.is_resize_edge(x, y) {
                    // HTTRANSPARENT: the window below on this thread, the sticky note, answers.
                    return LRESULT(-1);
                }
            }
            WM_SETCURSOR if (lparam.0 & 0xffff) as u32 == HTCLIENT => {
                let mut point = POINT::default();
                // SAFETY: `point` is a local the call fills.
                let _ = unsafe { GetCursorPos(&mut point) };
                let client = self.0.edit.window().screen_to_client(point.x, point.y);
                if self.box_at(client.x, client.y).is_some() {
                    // SAFETY: a system cursor; SetCursor takes any valid cursor handle.
                    if let Ok(hand) = unsafe { LoadCursorW(None, IDC_HAND) } {
                        // SAFETY: as above.
                        unsafe { SetCursor(Some(hand)) };
                        return LRESULT(1);
                    }
                }
            }
            WM_DESTROY => {
                // The window is still valid here; nothing of the editor outlives it there.
                for timer in [COUNT_TIMER, RESTYLE_TIMER, STYLE_TIMER] {
                    self.0.edit.window().kill_timer(timer);
                }
                self.0.edit.clear_accessible_name();
            }
            WM_EDITOR_REFRESH => {
                self.refresh();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == RESTYLE_TIMER => {
                self.0.edit.window().kill_timer(RESTYLE_TIMER);
                let units = self.0.edit.text_units();
                self.as_program(|| self.restyle(units, 0.0));
                self.draw_overlay();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == STYLE_TIMER => {
                self.as_program(|| self.apply_pending(IDLE_PASS));
                self.draw_overlay();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == COUNT_TIMER => {
                self.0.edit.window().kill_timer(COUNT_TIMER);
                self.report_cursor(true);
                return LRESULT(0);
            }
            _ => {}
        }
        let result = self.call_original(hwnd, msg, wparam, lparam);
        if msg == WM_SETFOCUS || msg == WM_KILLFOCUS {
            self.0.events.focus_changed(msg == WM_SETFOCUS);
        }
        let may_have_drawn = match msg {
            WM_PAINT
            | WM_CHAR
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_LBUTTONUP
            | WM_MOUSEWHEEL
            | WM_VSCROLL
            | WM_SIZE
            | WM_IME_COMPOSITION
            | WM_IME_ENDCOMPOSITION
            // RichEdit's own timers scroll smoothly and while a selection is dragged.
            | WM_TIMER => true,
            WM_MOUSEMOVE => wparam.0 & MK_LBUTTON != 0,
            _ => false,
        };
        if may_have_drawn {
            self.draw_overlay();
        }
        result
    }

    fn call_original(&self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: `original` is the value SetWindowLongPtrW returned for GWLP_WNDPROC, RichEdit's
        // window procedure (never 0 for a created window); an isize and an
        // `Option<extern "system" fn>` have the same size, and 0 would read as `None`.
        unsafe {
            let proc: WNDPROC = std::mem::transmute::<isize, WNDPROC>(self.0.original.get());
            CallWindowProcW(proc, hwnd, msg, wparam, lparam)
        }
    }
}

unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: reads the user data of the control this procedure was installed on.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Shared;
    if ptr.is_null() {
        // SAFETY: the arguments are the ones this procedure received.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` came from `Rc::into_raw` in `subclass` and is released only in WM_NCDESTROY
    // below; a reference of our own keeps the editor alive for this call even if a nested
    // message reaches WM_NCDESTROY.
    let shared = unsafe {
        Rc::increment_strong_count(ptr);
        Rc::from_raw(ptr)
    };
    let editor = Editor(shared);
    let result = editor.on_edit_message(hwnd, msg, wparam, lparam);
    if msg == WM_NCDESTROY {
        let original = editor.0.original.get();
        // SAFETY: puts RichEdit's procedure back and clears the pointer before releasing the
        // reference stored in `subclass`, exactly once.
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, original);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            Rc::decrement_strong_count(ptr);
        }
    }
    result
}

/// Takes the `WM_CHAR` that `TranslateMessage` queued for a key the editor handled already
/// (Ctrl+B's U+0002, Ctrl+I's tab, Shift+Enter's `\r`), so RichEdit never types it.
fn drop_typed_char(hwnd: HWND) {
    let mut msg = MSG::default();
    // SAFETY: `msg` is a local the call fills; only this control's queued characters are taken.
    let _ = unsafe { PeekMessageW(&mut msg, Some(hwnd), WM_CHAR, WM_CHAR, PM_REMOVE) };
}

/// The key press of a `WM_KEYDOWN` as the shortcut rules read it.
pub(crate) fn key_press(vk: u16) -> KeyPress {
    let down = |key: u16| -> bool {
        // SAFETY: plain key code; the high bit tells whether the key is down.
        unsafe { GetKeyState(i32::from(key)) < 0 }
    };
    // SAFETY: plain values; MAPVK_VK_TO_CHAR reads the thread's keyboard layout. The high bit
    // marks a dead key.
    let mapped = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_CHAR) } & 0x7fff_ffff;
    KeyPress {
        vk,
        layout_char: char::from_u32(mapped).filter(|&c| c != '\0'),
        mods: Modifiers {
            shift: down(VK_SHIFT.0),
            ctrl: down(VK_CONTROL.0),
            alt: down(VK_MENU.0),
            meta: down(VK_LWIN.0) || down(VK_RWIN.0),
        },
    }
}

fn point_of(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam.0 & 0xffff) as i16 as i32,
        ((lparam.0 >> 16) & 0xffff) as i16 as i32,
    )
}

fn rect_of(r: crate::editor_view::Rect) -> RECT {
    RECT {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn tone_color(tone: &NoteTone, which: Tone) -> Color {
    match which {
        Tone::Text => tone.text,
        Tone::Muted => tone.muted,
        Tone::Accent => tone.accent,
        Tone::Hidden => tone.background,
    }
    .into()
}

/// The check mark's color on the accent fill: white or the dark text, whichever reads better.
fn check_color(accent: Rgb) -> Color {
    let white = Rgb::hex(0xffffff);
    let dark = Rgb::hex(0x1f2328);
    if contrast_ratio(accent, white) >= contrast_ratio(accent, dark) {
        white.into()
    } else {
        dark.into()
    }
}

/// The first of `faces` that is installed, as GDI names it; the first one when none is.
fn installed_face(faces: &[&str]) -> String {
    Font::first_installed(faces, -14, 400)
        .map(|f| f.face().to_owned())
        .filter(|face| !face.is_empty())
        .unwrap_or_else(|| faces.first().copied().unwrap_or("Segoe UI").to_owned())
}

fn ms_since(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

/// The gutter of the line numbers (`lineNumberTheme` in `src/editor.ts`): at least two digits
/// wide plus 10 px before the rule, 8 px between the rule and the text; the numbers in the
/// muted tone at 55 %, the caret's line at 85 % while focused, the rule at 12 %.
const GUTTER_NUMBER_GAP: i32 = 10;
const GUTTER_TEXT_GAP: i32 = 8;
const GUTTER_NUMBER_PERCENT: u8 = 55;
const GUTTER_ACTIVE_PERCENT: u8 = 85;
const GUTTER_RULE_PERCENT: u8 = 12;

/// Where each paragraph of RichEdit's text starts (after each `\r`), the first at 0.
fn line_starts(units: &[u16]) -> Vec<usize> {
    std::iter::once(0)
        .chain(
            units
                .iter()
                .enumerate()
                .filter(|&(_, &u)| u == u16::from(b'\r'))
                .map(|(i, _)| i + 1),
        )
        .collect()
}

/// The numbers' column for `lines` lines with digits `digit` px wide: the widest number, at
/// least two digits, and `gap` before the rule.
fn gutter_width(lines: usize, digit: i32, gap: i32) -> i32 {
    let digits = lines.max(1).to_string().len().max(2) as i32;
    digits * digit + gap
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraphs_start_after_each_return() {
        let units: Vec<u16> = "a\rbc\r\rd".encode_utf16().collect();
        assert_eq!(line_starts(&units), [0, 2, 5, 6]);
        assert_eq!(line_starts(&[]), [0]);
        let trailing: Vec<u16> = "x\r".encode_utf16().collect();
        assert_eq!(line_starts(&trailing), [0, 2]);
    }

    #[test]
    fn the_gutter_holds_two_digits_at_least_and_grows_with_the_count() {
        assert_eq!(gutter_width(1, 8, 10), 26);
        assert_eq!(gutter_width(99, 8, 10), 26);
        assert_eq!(gutter_width(100, 8, 10), 34);
        assert_eq!(gutter_width(0, 8, 10), 26);
    }
}
