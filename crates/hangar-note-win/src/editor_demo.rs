//! The developer window with the note editor (`hangar-note-win --editor-demo [file]`): the
//! RichEdit editor of milestone M1a on a lemon note in the system's scheme, without the sticky
//! note's head and status line (M1b). With `--probe` it first checks itself (undo free of
//! styling, toggles and list keys as one undo step, the line pitch, the timing of a 1 MiB note)
//! and writes the results to the `--log` file; `--read-only` opens it read-only.
//!
//! Its own texts are a developer check and stay in English; the editor's label and placeholder
//! come from the shared i18n files.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use hangar_note_core::i18n::{resolve_language, Key, Translator};
use hangar_note_core::meta::NoteColor;
use hangar_note_core::ui::colors::{note_tone, Scheme};
use hangar_note_core::ui::cursor_stats::CursorStats;
use windows::core::{Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::UpdateWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_BACK, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    SendMessageW, MINMAXINFO, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, WINDOW_EX_STYLE, WM_CHAR,
    WM_COMMAND, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_NOTIFY,
    WM_PAINT, WM_SETFOCUS, WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WS_CLIPCHILDREN,
    WS_OVERLAPPEDWINDOW,
};

use crate::cli::Options;
use crate::demo::{bring_to_front, Log, Ole};
use crate::dpi::{sticky_min_size, Dpi};
use crate::shortcuts::NoteAction;
use crate::win::editor::{Editor, EditorEvents, EditorSetup};
use crate::win::paint::Paint;
use crate::win::system;
use crate::win::window::{self, frame_size, Window, WindowClass, WindowHandler, WindowSpec};

const CLASS: &str = "com.feoren.hangar-note.win.editor-demo";
const TITLE: &str = "Hangar Note editor demo";
/// The sticky note's default size (`crates/hangar-note-core/src/bounds.rs`), a little taller.
const CLIENT: (i32, i32) = (360, 460);
const EXIT_TIMER: usize = 1;
const EDITOR_ID: u16 = 100;
const COLOR: NoteColor = NoteColor::Lemon;

const SAMPLE: &str = "# Shopping for Saturday\n\
\n\
Grüße, Jörg! This is **bold**, *italic*, ~~struck~~ and `code` \u{1f34e}.\n\
\n\
- [ ] Milk\n\
- [x] Bread and butter\n\
- Apples\n  - green ones\n\
1. one\n\
2. two\n\
\n\
## Links\n\
See [the page](https://example.com) or https://example.org.\n\
\n\
> A quote, *slanted*.\n\
\n\
```\nlet x = 1;\n```\n\
---\n\
### Small\n\
日本語 · Ελληνικά · Русский\n";

struct Events {
    log: Rc<Log>,
    window: Cell<Option<Window>>,
    reported: Cell<u32>,
}

impl EditorEvents for Events {
    fn cursor_moved(&self, stats: CursorStats) {
        // Enough lines to see the numbers follow, without one line per keystroke for ever.
        if self.reported.get() < 40 {
            self.reported.set(self.reported.get() + 1);
            self.log.line(&format!(
                "cursor line={} column={} selected={} length={}",
                stats.line, stats.column, stats.selected, stats.length
            ));
        }
    }

    fn action(&self, action: NoteAction) {
        self.log.line(&format!("action={action:?}"));
        if action == NoteAction::Leave {
            self.leave();
        }
    }

    fn tab_out(&self, backward: bool) {
        self.log.line(&format!("tab_out backward={backward}"));
        self.leave();
    }
}

impl Events {
    /// The window has no other control: leaving the editor focuses the window itself.
    fn leave(&self) {
        if let Some(window) = self.window.get() {
            // SAFETY: plain handle of this thread's window.
            let _ = unsafe { SetFocus(Some(window.hwnd())) };
        }
    }
}

struct EditorDemo {
    log: Rc<Log>,
    created: Option<u64>,
    painted: Cell<bool>,
    dpi: Cell<Dpi>,
    scheme: Cell<Scheme>,
    editor: RefCell<Option<Editor>>,
}

impl EditorDemo {
    fn editor(&self) -> Option<Editor> {
        self.editor.borrow().clone()
    }

    fn paint(&self, window: Window) {
        let tone = note_tone(COLOR, self.scheme.get());
        {
            let paint = Paint::begin(window);
            paint
                .canvas()
                .fill_rect(window.client_rect(), tone.background.into());
        }
        if !self.painted.replace(true) {
            if let Some(editor) = self.editor() {
                // The editor is the window's content: the first paint counts once it is drawn.
                // SAFETY: plain handle of a child window of this thread.
                let _ = unsafe { UpdateWindow(editor.hwnd()) };
            }
            if let Some(created) = self.created {
                let ms = system::filetime_now().saturating_sub(created) as f64 / 10_000.0;
                self.log.line(&format!("t_first_paint_ms={ms:.2}"));
            }
        }
    }
}

impl WindowHandler for EditorDemo {
    fn on_message(
        &self,
        window: Window,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match msg {
            WM_COMMAND | WM_NOTIFY => {
                let handled = self
                    .editor()
                    .is_some_and(|e| e.on_parent_message(msg, wparam, lparam));
                handled.then_some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_PAINT => {
                self.paint(window);
                Some(LRESULT(0))
            }
            WM_SIZE => {
                if let Some(editor) = self.editor() {
                    editor.set_bounds(window.client_rect());
                }
                Some(LRESULT(0))
            }
            WM_SETFOCUS => {
                // Focus comes back to the editor only when asked for (a click, Tab into it);
                // after Escape the window keeps it.
                None
            }
            WM_GETMINMAXINFO => {
                if lparam.0 != 0 {
                    let (w, h) = sticky_min_size(self.dpi.get());
                    // SAFETY: for WM_GETMINMAXINFO, lParam points to a MINMAXINFO that Windows
                    // owns for the length of this message.
                    let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                    info.ptMinTrackSize = POINT { x: w, y: h };
                }
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                let dpi = Dpi::from_dpichanged_wparam(wparam.0);
                self.dpi.set(dpi);
                if lparam.0 != 0 {
                    // SAFETY: for WM_DPICHANGED, lParam points to the suggested window rectangle.
                    let suggested = unsafe { *(lparam.0 as *const RECT) };
                    let _ = window.set_bounds(&suggested);
                }
                if let Some(editor) = self.editor() {
                    editor.set_dpi(dpi, window.client_rect());
                }
                self.log.line(&format!("dpi_changed={}", dpi.get()));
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
                    self.scheme.set(scheme);
                    system::set_dark_title_bar(window, scheme == Scheme::Dark);
                    if let Some(editor) = self.editor() {
                        editor.set_look(COLOR, scheme);
                    }
                    window.invalidate();
                }
                None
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
}

/// Opens the editor window and runs until it closes.
pub fn run(options: &Options) -> Result<i32> {
    let _ole = Ole::init()?;
    let log = Rc::new(Log(options.log.clone()));
    let text = match &options.editor_file {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) => {
                log.line(&format!("file_error={e}"));
                return Ok(2);
            }
        },
        None => SAMPLE.to_owned(),
    };
    let class = WindowClass::register(CLASS)?;
    let scheme = system::system_scheme();
    let demo = Rc::new(EditorDemo {
        log: log.clone(),
        created: system::process_created(),
        painted: Cell::new(false),
        dpi: Cell::new(Dpi::BASE),
        scheme: Cell::new(scheme),
        editor: RefCell::new(None),
    });
    let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
    let window = window::create(
        &class,
        &WindowSpec {
            title: TITLE,
            style,
            ex_style: WINDOW_EX_STYLE(0),
            parent: None,
            bounds: None,
        },
        demo.clone(),
    )?;
    let dpi = window.dpi();
    demo.dpi.set(dpi);
    let (w, h) = frame_size(CLIENT.0, CLIENT.1, style, WINDOW_EX_STYLE(0), dpi);
    let place = window.window_rect();
    let _ = window.set_bounds(&RECT {
        left: place.left,
        top: place.top,
        right: place.left + w,
        bottom: place.top + h,
    });
    system::set_dark_title_bar(window, scheme == Scheme::Dark);

    let language = resolve_language(None, system::ui_language_tag().as_deref());
    let t = Translator::new(language);
    let events = Rc::new(Events {
        log: log.clone(),
        window: Cell::new(Some(window)),
        reported: Cell::new(0),
    });
    let editor = Editor::create(
        window,
        EDITOR_ID,
        &EditorSetup {
            label: t.t(Key::NoteEditorLabel),
            placeholder: t.t(Key::NotePlaceholder),
            read_only: false,
            color: COLOR,
            scheme,
            dpi,
        },
        events,
    )?;
    editor.set_bounds(window.client_rect());
    *demo.editor.borrow_mut() = Some(editor.clone());
    log.line(&format!(
        "hwnd={} richedit_hwnd={} dpi={} scheme={:?} language={}",
        window.hwnd().0 as isize,
        editor.hwnd().0 as isize,
        dpi.get(),
        scheme,
        language
    ));
    if options.probe {
        probe(&editor, &log);
    }
    let started = Instant::now();
    editor.load(&text);
    if options.read_only {
        editor.set_read_only(true);
        if let Some(task) = editor.tasks().first().copied() {
            editor.toggle_task(task);
        }
        log.line(&format!(
            "read_only tick_ignored={}",
            editor.text()
                == crate::editor_view::from_richedit(&crate::editor_view::to_richedit(&text))
        ));
    }
    let timing = editor.timing();
    log.line(&format!(
        "load_ms={:.2} units={} runs={} style_ms={:.2} apply_ms={:.2}",
        started.elapsed().as_secs_f64() * 1000.0,
        timing.units,
        timing.runs,
        timing.style_ms,
        timing.apply_ms
    ));
    if options.background {
        window.show(SW_SHOWNOACTIVATE);
    } else {
        window.show(SW_SHOWNORMAL);
        editor.focus();
    }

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

fn send(hwnd: HWND, msg: u32, wparam: usize) {
    // SAFETY: key and character messages carry plain values; the control is this thread's.
    unsafe { SendMessageW(hwnd, msg, Some(WPARAM(wparam)), Some(LPARAM(1))) };
}

/// The editor's self-check: each line names what it checks and what came out.
fn probe(editor: &Editor, log: &Log) {
    let hwnd = editor.hwnd();
    let quote = |s: &str| format!("{s:?}");

    editor.load("**bold** text");
    log.line(&format!(
        "probe undo_after_load_and_styling can_undo={}",
        editor.can_undo()
    ));
    send(hwnd, WM_CHAR, usize::from(b'x'));
    editor.refresh();
    let typed = editor.text();
    editor.undo();
    editor.refresh();
    log.line(&format!(
        "probe typing_then_one_undo typed={} after_undo={} can_undo={}",
        quote(&typed),
        quote(&editor.text()),
        editor.can_undo()
    ));

    editor.load("one word here");
    editor.select(4, 8);
    editor.format(NoteAction::Bold);
    let bold = editor.text();
    editor.undo();
    editor.refresh();
    log.line(&format!(
        "probe bold_toggle_one_undo bold={} after_undo={}",
        quote(&bold),
        quote(&editor.text())
    ));

    editor.load("- [ ] Milk\n- [x] Bread");
    let tasks = editor.tasks();
    if let Some(first) = tasks.first().copied() {
        editor.toggle_task(first);
    }
    let ticked = editor.text();
    editor.undo();
    editor.refresh();
    log.line(&format!(
        "probe task_toggle_one_undo tasks={} ticked={} after_undo={}",
        tasks.len(),
        quote(&ticked),
        quote(&editor.text())
    ));

    editor.load("- Milk");
    send(hwnd, WM_KEYDOWN, usize::from(VK_RETURN.0));
    let continued = editor.text();
    send(hwnd, WM_KEYDOWN, usize::from(VK_BACK.0));
    let backspaced = editor.text();
    editor.undo();
    editor.refresh();
    log.line(&format!(
        "probe enter_and_backspace continued={} backspaced={} after_undo={}",
        quote(&continued),
        quote(&backspaced),
        quote(&editor.text())
    ));

    editor.load("  indented");
    send(hwnd, WM_KEYDOWN, usize::from(VK_RETURN.0));
    let indented = editor.text();
    send(hwnd, WM_KEYDOWN, usize::from(VK_BACK.0));
    log.line(&format!(
        "probe enter_keeps_indent entered={} backspaced={}",
        quote(&indented),
        quote(&editor.text())
    ));

    editor.load("one\ntwo\nthree");
    let first = editor.pos_of(0);
    let second = editor.pos_of(4);
    log.line(&format!(
        "probe line_pitch_px={} first_y={} second_y={}",
        second.y - first.y,
        first.y,
        second.y
    ));

    editor.load("line\r\ntwo\rthree");
    log.line(&format!(
        "probe crlf_in_lf_out text={}",
        quote(&editor.text())
    ));

    let big = SAMPLE.repeat(1_048_576 / SAMPLE.len());
    let started = Instant::now();
    editor.load(&big);
    let load_ms = started.elapsed().as_secs_f64() * 1000.0;
    let first = editor.timing();
    let started = Instant::now();
    editor.finish_styling();
    log.line(&format!(
        "probe load_1mib units={} load_ms={load_ms:.1} style_ms={:.1} first_pass_apply_ms={:.1} first_pass_runs={} waiting_runs={} rest_ms={:.1}",
        first.units,
        first.style_ms,
        first.apply_ms,
        first.runs,
        first.pending,
        started.elapsed().as_secs_f64() * 1000.0
    ));
    // The second keystroke at the end shows what is RichEdit's one-time layout of the whole text.
    for (name, at_end) in [("end", true), ("end_again", true), ("start", false)] {
        if !at_end {
            editor.select(0, 0);
        }
        let started = Instant::now();
        send(hwnd, WM_CHAR, usize::from(b'x'));
        editor.refresh();
        let keystroke_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        editor.finish_styling();
        let paused = editor.timing();
        log.line(&format!(
            "probe keystroke_1mib_{name} keystroke_ms={keystroke_ms:.1} restyle_after_pause_ms={:.1} style_ms={:.1} apply_ms={:.1} runs={}",
            started.elapsed().as_secs_f64() * 1000.0,
            paused.style_ms,
            paused.apply_ms,
            paused.runs
        ));
    }
}
