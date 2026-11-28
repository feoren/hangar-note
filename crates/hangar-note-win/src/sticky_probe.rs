//! The sticky note's developer check (`hangar-note-win --probe --log <file>`), run against a test
//! folder only (`HANGAR_NOTE_NOTES_ROOT` under `tests/.tmp/`, refused otherwise): it drives the
//! real app through its windows and the editor's messages and writes one line per check:
//!
//! - a new empty note opens with the editor focused, its title, two tooltips;
//! - typed text is on disk 500 ms after the last key and not before;
//! - closing gives the note its title from the first line and takes it off the desktop;
//! - an empty new note goes to the trash on close;
//! - a moved and resized window keeps its place in logical pixels;
//! - a second process on the same folder opens read-only (`--probe-read-only`, started by this
//!   one while it holds the writer lock) and changes no file in the folder, `meta.json` and
//!   `folder.json` included, not even 1 s after a move;
//! - a change made outside reaches the open note without a click;
//! - the menu opens from "…", walks with the arrow keys, closes with Escape back to its button,
//!   and a color chosen in it lands in `meta.json`;
//! - the line numbers switch writes `settings.json` and every sticky note follows;
//! - text typed while the file changes outside ends in the conflict message, whose "Reload" asks
//!   first and then shows the file;
//! - the formatting bar is there while writable and formats the selection;
//! - "Delete note" saves first and puts the note in the trash;
//! - the read-only half shows the read-only message, no formatting bar and no "Delete note";
//! - a third process opens a note read only, keeps the color chosen in its menu when the file
//!   changes outside, and becomes writable at most 5 s after this one ended and freed the writer
//!   lock: editor, +, bar, "Delete note", no read-only message, and its typing reaches the disk;
//! - Alt+F4 (`WM_CLOSE`) closes through the same path.
//!
//! `--measure <n>` opens `n` sticky notes on the test folder and waits, for the memory
//! measurement. Its own texts are a developer check and stay in English.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::rc::Rc;

use hangar_note_core::access::{Access, ReadOnlyReason, RootKind, WRITER_LOCK_FILE};
use hangar_note_core::meta::{Bounds, NoteColor};
use hangar_note_core::notes::{NoteFolder, SCOPE_LOCK_FILE};
use hangar_note_core::service::NoteKey;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, VK_DOWN, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, GetWindowTextW, SendMessageW, SetWindowPos, GWL_STYLE, SWP_NOACTIVATE,
    SWP_NOSIZE, SWP_NOZORDER, WM_CHAR, WM_CLOSE, WM_KEYDOWN,
};

use crate::cli::Options;
use crate::demo::Log;
use crate::sticky_bottom::FormatButton;
use crate::sticky_menu::MenuItem;
use crate::sticky_messages::{MessageAction, MessageKind};
use crate::sticky_view::HeadButton;
use crate::win::app::{App, StartError, Ticker, TICK_MS};
use crate::win::sticky::Sticky;

/// `ES_READONLY`.
const ES_READONLY: isize = 0x0800;
const FIRST_TEXT: &str = "Groceries for Monday\n- [ ] milk";
const KEPT_TEXT: &str = "Kept for the read-only check";
const OUTSIDE_TEXT: &str = "Changed outside\n";
const TYPED_TEXT: &str = "typed here";
/// The file as another program leaves it while text typed here waits.
const CONFLICT_TEXT: &str = "Changed outside\nagain";
const DELETE_TEXT: &str = "Delete me";
/// What the third process writes into the note from outside while it is read only; the first
/// line stays the title the Alt+F4 check expects.
const RW_OUTSIDE_TEXT: &str = "Changed outside
seen read only";
const RW_TYPED_TEXT: &str = " now writable";
/// The color the third process picks in its menu while read only: neither the note's color in
/// `meta.json` (Sky, from the menu check) nor the default.
const RW_COLOR: NoteColor = NoteColor::Rose;
/// Names the marker file to the third process (`--probe-read-only` with this set): the writing
/// process creates it once it ended and its writer lock is free, with the time of the release
/// in milliseconds since the Unix epoch.
const RELEASE_ENV: &str = "HANGAR_NOTE_PROBE_RELEASE";
/// How soon a read-only app must be writable after the lock is free: its look every 5 s.
const BECOME_WRITABLE_MS: u64 = 5000;
/// The tooltips of a sticky note without Drive: +, "…", close, the switch, the status line and
/// the drag area (the Drive tool exists without a rectangle).
const TOOLTIPS: usize = 7;

/// The settings file of the test folder as it is on disk.
fn settings_text() -> String {
    test_root()
        .and_then(|root| std::fs::read_to_string(root.join("settings.json")).ok())
        .unwrap_or_default()
}

fn send(hwnd: HWND, msg: u32, wparam: usize) {
    // SAFETY: key and character messages carry plain values; the control is this thread's.
    unsafe { SendMessageW(hwnd, msg, Some(WPARAM(wparam)), Some(LPARAM(1))) };
}

/// Types `text` into a sticky note's editor as keys would: characters, and Enter for a line end.
fn type_into(sticky: &Sticky, text: &str) {
    let Some(editor) = sticky.editor() else {
        return;
    };
    let hwnd = editor.hwnd();
    for c in text.chars() {
        if c == '\n' {
            send(hwnd, WM_KEYDOWN, usize::from(VK_RETURN.0));
        } else {
            let mut units = [0u16; 2];
            for unit in c.encode_utf16(&mut units) {
                send(hwnd, WM_CHAR, usize::from(*unit));
            }
        }
    }
    editor.refresh();
}

fn window_title(sticky: &Sticky) -> String {
    let Some(window) = sticky.window() else {
        return String::new();
    };
    let mut buffer = [0u16; 256];
    // SAFETY: a local buffer whose length the call is given.
    let len = unsafe { GetWindowTextW(window.hwnd(), &mut buffer) };
    String::from_utf16_lossy(&buffer[..usize::try_from(len).unwrap_or(0)])
}

fn note_text(app: &App, key: &NoteKey) -> Option<String> {
    let folder = app.service().store().folder_for_key(&key.scope)?;
    app.service().store().read_note(&folder, &key.id).ok()
}

/// One check's outcome, counted for the exit code.
struct Results {
    log: Log,
    passed: Cell<u32>,
    failed: Cell<u32>,
}

impl Results {
    fn check(&self, name: &str, ok: bool, details: &str) {
        self.log.line(&format!("probe {name} ok={ok} {details}"));
        let counter = if ok { &self.passed } else { &self.failed };
        counter.set(counter.get() + 1);
    }
}

/// What the full probe remembers between its ticks.
#[derive(Default)]
struct Notes {
    first: Option<NoteKey>,
    kept: Option<NoteKey>,
    empty: Option<NoteKey>,
    typed_at: u64,
    early_checked: bool,
    expected: Option<Bounds>,
    child: Option<Child>,
    child_log: PathBuf,
    /// Where a step with several phases stands.
    phase: u32,
    doomed: Option<NoteKey>,
    /// The third process, which becomes writable once this one ended.
    writable_child: Option<Child>,
    writable_log: PathBuf,
    release_marker: PathBuf,
}

struct Script {
    results: Results,
    step: Cell<usize>,
    since: Cell<u64>,
    notes: RefCell<Notes>,
}

/// What a step says after one tick.
enum Next {
    Wait,
    Done,
}

impl Script {
    fn elapsed(&self, app: &App) -> u64 {
        app.now_ms().saturating_sub(self.since.get())
    }

    /// Waits up to `ms` for `ready`; a timeout fails the check `name` and moves on.
    fn wait_for(&self, app: &App, ms: u64, name: &str, ready: bool) -> Option<Next> {
        if ready {
            return None;
        }
        if self.elapsed(app) > ms {
            self.results.check(name, false, "timeout");
            return Some(Next::Done);
        }
        Some(Next::Wait)
    }

    fn tick(&self, app: &Rc<App>) {
        let next = match self.step.get() {
            0 => self.open_new(app),
            1 => self.open_second(app),
            2 => self.type_and_save(app),
            3 => self.close_with_title(app),
            4 => self.empty_to_trash(app),
            5 => self.keep_place(app),
            6 => self.save_kept(app),
            7 => self.read_only_child(app),
            8 => self.outside_change(app),
            9 => self.menu_color(app),
            10 => self.line_numbers(app),
            11 => self.conflict(app),
            12 => self.format_and_delete(app),
            13 => self.start_writable_child(app),
            14 => self.alt_f4(app),
            _ => Next::Wait,
        };
        if let Next::Done = next {
            self.step.set(self.step.get() + 1);
            self.since.set(app.now_ms());
            self.notes.borrow_mut().phase = 0;
        }
    }

    fn phase(&self) -> u32 {
        self.notes.borrow().phase
    }

    fn next_phase(&self, app: &App) -> Next {
        self.notes.borrow_mut().phase += 1;
        self.since.set(app.now_ms());
        Next::Wait
    }

    fn kept(&self, app: &App) -> Option<Rc<Sticky>> {
        let kept = self.notes.borrow().kept.clone();
        self.sticky(app, &kept)
    }

    /// "…" opens the menu with the focus on its first color; Down moves on, Escape closes it
    /// with the focus back on "…"; a color chosen in it lands in `meta.json`.
    fn menu_color(&self, app: &Rc<App>) -> Next {
        let Some(sticky) = self.kept(app) else {
            self.results.check("menu", false, "no window");
            return Next::Done;
        };
        match self.phase() {
            0 => {
                sticky.press(HeadButton::Menu);
                let Some(menu) = sticky.menu() else {
                    self.results.check("menu_keys", false, "no menu");
                    return Next::Done;
                };
                let first = menu.focused();
                if let Some(window) = menu.window() {
                    send(window.hwnd(), WM_KEYDOWN, usize::from(VK_DOWN.0));
                }
                let second = menu.focused();
                let items = menu.items();
                if let Some(window) = menu.window() {
                    send(window.hwnd(), WM_KEYDOWN, usize::from(VK_ESCAPE.0));
                }
                // SAFETY: no arguments.
                let focus = unsafe { GetFocus() };
                let back = sticky.window().is_some_and(|w| w.hwnd() == focus);
                self.results.check(
                    "menu_keys",
                    first == Some(MenuItem::Swatch(NoteColor::Lemon))
                        && second == Some(MenuItem::Swatch(NoteColor::Peach))
                        && items.contains(&MenuItem::Delete)
                        && sticky.menu().is_none()
                        && back,
                    &format!(
                        "first={first:?} after_down={second:?} entries={} closed={} focus_on_window={back}",
                        items.len(),
                        sticky.menu().is_none()
                    ),
                );
                sticky.press(HeadButton::Menu);
                sticky.menu_choose(MenuItem::Swatch(NoteColor::Sky));
                self.next_phase(app)
            }
            _ => {
                let key = sticky.key().clone();
                let kept = app.service().meta().get(&key.scope, &key.id).color;
                let on_disk = hangar_note_core::meta::MetaStore::open(
                    app.service().meta().path(),
                    hangar_note_core::meta::MetaWrites::Refused,
                )
                .get(&key.scope, &key.id)
                .color;
                let ready = on_disk == NoteColor::Sky && sticky.color() == NoteColor::Sky;
                if let Some(next) = self.wait_for(app, 3000, "menu_color", ready) {
                    return next;
                }
                // A color leaves the menu open, as in the Tauri app.
                let open = sticky.menu().is_some();
                self.results.check(
                    "menu_color",
                    open,
                    &format!("meta={kept:?} window={:?} menu_open={open}", sticky.color()),
                );
                sticky.menu_closed(false);
                Next::Done
            }
        }
    }

    /// The status line's switch writes `settings.json`; every open sticky note follows.
    fn line_numbers(&self, app: &Rc<App>) -> Next {
        let Some(sticky) = self.kept(app) else {
            return Next::Done;
        };
        match self.phase() {
            0 => {
                sticky.toggle_line_numbers();
                self.next_phase(app)
            }
            1 => {
                let on = settings_text().contains("\"stickyLineNumbers\": true");
                if let Some(next) = self.wait_for(app, 3000, "line_numbers", on) {
                    return next;
                }
                let all = app.stickies().iter().all(|s| s.line_numbers());
                let editor = sticky.editor().is_some_and(|e| e.line_numbers());
                self.results.check(
                    "line_numbers",
                    all && editor,
                    &format!("settings_on={on} all_windows={all} editor={editor}"),
                );
                sticky.toggle_line_numbers();
                self.next_phase(app)
            }
            _ => {
                let off = settings_text().contains("\"stickyLineNumbers\": false");
                if let Some(next) = self.wait_for(app, 3000, "line_numbers_off", off) {
                    return next;
                }
                self.results.check("line_numbers_off", true, "");
                Next::Done
            }
        }
    }

    /// Text typed here while the file changes outside: the save is refused and the conflict
    /// message asks; "Reload" asks once more, "Discard and reload" shows the file.
    fn conflict(&self, app: &Rc<App>) -> Next {
        let Some(sticky) = self.kept(app) else {
            return Next::Done;
        };
        match self.phase() {
            0 => {
                if let Some(editor) = sticky.editor() {
                    editor.select_all();
                }
                type_into(&sticky, TYPED_TEXT);
                if outside_write_text(app, sticky.key(), CONFLICT_TEXT).is_none() {
                    self.results.check("conflict", false, "file not found");
                    return Next::Done;
                }
                self.next_phase(app)
            }
            1 => {
                let kinds = sticky.message_kinds();
                let shown = kinds.contains(&MessageKind::Conflict);
                if let Some(next) = self.wait_for(app, 5000, "conflict", shown) {
                    return next;
                }
                let kept = note_text(app, sticky.key());
                self.results.check(
                    "conflict",
                    kept.as_deref() == Some(CONFLICT_TEXT),
                    &format!("messages={kinds:?} on_disk={kept:?}"),
                );
                let asked = sticky.press_message(MessageAction::Reload);
                let confirm = sticky.press_message(MessageAction::ConfirmReload);
                self.results.check(
                    "conflict_reload_asks",
                    asked && confirm,
                    &format!("reload={asked} confirm={confirm}"),
                );
                self.next_phase(app)
            }
            _ => {
                let shown = sticky.editor().map(|e| e.text()).unwrap_or_default();
                let ready = shown == CONFLICT_TEXT && sticky.message_kinds().is_empty();
                if let Some(next) = self.wait_for(app, 3000, "conflict_reloaded", ready) {
                    return next;
                }
                self.results.check(
                    "conflict_reloaded",
                    true,
                    &format!("after_ms<={}", self.elapsed(app)),
                );
                Next::Done
            }
        }
    }

    /// The bar formats the selection of a new note; "Delete note" saves it and puts it in the
    /// trash.
    fn format_and_delete(&self, app: &Rc<App>) -> Next {
        match self.phase() {
            0 => {
                app.create_new(None);
                self.next_phase(app)
            }
            1 => {
                let kept = self.notes.borrow().kept.clone();
                let new = app
                    .stickies()
                    .into_iter()
                    .find(|s| Some(s.key()) != kept.as_ref() && s.is_shown());
                if let Some(next) = self.wait_for(app, 8000, "format_bar", new.is_some()) {
                    return next;
                }
                let Some(sticky) = new else {
                    return Next::Done;
                };
                type_into(&sticky, DELETE_TEXT);
                if let Some(editor) = sticky.editor() {
                    editor.select_all();
                }
                sticky.pointer_over();
                let bar = sticky.bar();
                let shown = bar.as_ref().is_some_and(|b| b.is_shown());
                if let Some(bar) = &bar {
                    bar.click(FormatButton::Bold);
                }
                let text = sticky.editor().map(|e| e.text()).unwrap_or_default();
                self.results.check(
                    "format_bar",
                    shown && text == format!("**{DELETE_TEXT}**"),
                    &format!("bar_shown={shown} text={text:?}"),
                );
                self.notes.borrow_mut().doomed = Some(sticky.key().clone());
                // At once, before the saver's 500 ms: the delete saves first.
                sticky.menu_choose(MenuItem::Delete);
                self.next_phase(app)
            }
            _ => {
                let doomed = self.notes.borrow().doomed.clone();
                let Some(key) = doomed else {
                    return Next::Done;
                };
                let gone = app.sticky(&key).is_none();
                if let Some(next) = self.wait_for(app, 6000, "delete_note", gone) {
                    return next;
                }
                let folder = NoteFolder::general();
                let in_trash = app
                    .service()
                    .list_trash(&folder)
                    .is_ok_and(|rows| rows.iter().any(|r| r.id == key.id));
                let listed = app
                    .service()
                    .list_notes(&folder)
                    .is_ok_and(|rows| rows.iter().any(|r| r.id == key.id));
                self.results.check(
                    "delete_note",
                    in_trash && !listed,
                    &format!("in_trash={in_trash} still_listed={listed}"),
                );
                Next::Done
            }
        }
    }

    /// Starts the third process on the kept note while this one holds the writer lock and waits
    /// until it reports its read-only part done; it then waits for the release (`run`).
    fn start_writable_child(&self, app: &Rc<App>) -> Next {
        match self.phase() {
            0 => {
                let kept = self.notes.borrow().kept.clone();
                let Some(key) = kept else {
                    self.results
                        .check("becomes_writable", false, "no kept note");
                    return Next::Done;
                };
                let base = self.results.log.0.clone();
                let log = base.as_ref().map_or_else(
                    || PathBuf::from("probe-writable.log"),
                    |p| p.with_extension("writable.log"),
                );
                let marker = base.as_ref().map_or_else(
                    || PathBuf::from("probe-release.marker"),
                    |p| p.with_extension("release.marker"),
                );
                let _ = std::fs::remove_file(&log);
                let _ = std::fs::remove_file(&marker);
                let child = std::env::current_exe().and_then(|exe| {
                    Command::new(exe)
                        .arg("--probe-read-only")
                        .arg("--log")
                        .arg(&log)
                        .arg("--sticky")
                        .arg(format!("{}/{}", key.scope, key.id))
                        .arg("--exit-after")
                        .arg("60000")
                        .env(RELEASE_ENV, &marker)
                        .spawn()
                });
                let mut notes = self.notes.borrow_mut();
                notes.writable_log = log;
                notes.release_marker = marker;
                match child {
                    Ok(child) => notes.writable_child = Some(child),
                    Err(error) => {
                        drop(notes);
                        self.results.check(
                            "becomes_writable",
                            false,
                            &format!("not started: {error}"),
                        );
                        return Next::Done;
                    }
                }
                drop(notes);
                self.next_phase(app)
            }
            _ => {
                let (waiting, exited) = {
                    let mut notes = self.notes.borrow_mut();
                    let lines = std::fs::read_to_string(&notes.writable_log).unwrap_or_default();
                    let exited = notes
                        .writable_child
                        .as_mut()
                        .is_none_or(|c| !matches!(c.try_wait(), Ok(None)));
                    (lines.contains("probe_rw waiting"), exited)
                };
                if let Some(next) =
                    self.wait_for(app, 20_000, "writable_child_waits", waiting || exited)
                {
                    return next;
                }
                if !waiting {
                    self.results.check(
                        "writable_child_waits",
                        false,
                        "ended before its read-only part",
                    );
                }
                Next::Done
            }
        }
    }

    fn sticky(&self, app: &App, key: &Option<NoteKey>) -> Option<Rc<Sticky>> {
        key.as_ref().and_then(|k| app.sticky(k))
    }

    fn open_new(&self, app: &Rc<App>) -> Next {
        let first = app.stickies().first().cloned();
        let shown = first.as_ref().is_some_and(|s| s.is_shown());
        if let Some(next) = self.wait_for(app, 8000, "open_new", shown) {
            return next;
        }
        let Some(sticky) = first else {
            return Next::Done;
        };
        // SAFETY: no arguments.
        let focus = unsafe { GetFocus() };
        let focused = sticky.editor().is_some_and(|e| e.hwnd() == focus);
        let title = window_title(&sticky);
        self.results.check(
            "open_new",
            focused
                && title.ends_with(" · Hangar Note")
                && sticky.tooltip_count() == TOOLTIPS
                && sticky.bar().is_some()
                && sticky.message_kinds().is_empty(),
            &format!(
                "editor_focused={focused} title={title:?} tooltips={} access={:?}",
                sticky.tooltip_count(),
                app.access()
            ),
        );
        self.notes.borrow_mut().first = Some(sticky.key().clone());
        // "+" opens the next note beside this one.
        sticky.press(HeadButton::New);
        Next::Done
    }

    fn open_second(&self, app: &Rc<App>) -> Next {
        let ready = app.stickies().len() == 2 && app.stickies().iter().all(|s| s.is_shown());
        if let Some(next) = self.wait_for(app, 8000, "open_second", ready) {
            return next;
        }
        let stickies = app.stickies();
        let kept = stickies.get(1).map(|s| s.key().clone());
        let first = stickies.first().and_then(|s| s.logical_bounds());
        let second = stickies.get(1).and_then(|s| s.logical_bounds());
        let offset = first.zip(second).map(|(a, b)| (b.x - a.x, b.y - a.y));
        let same_scope = stickies.get(1).map(|s| s.key().scope.clone())
            == stickies.first().map(|s| s.key().scope.clone());
        self.results.check(
            "new_beside",
            offset == Some((32.0, 32.0)) && same_scope,
            &format!("offset={offset:?} same_scope={same_scope}"),
        );
        let mut notes = self.notes.borrow_mut();
        notes.kept = kept;
        if let Some(sticky) = self.sticky(app, &notes.first) {
            type_into(&sticky, FIRST_TEXT);
            notes.typed_at = app.now_ms();
        }
        Next::Done
    }

    fn type_and_save(&self, app: &Rc<App>) -> Next {
        let (key, typed_at, early) = {
            let n = self.notes.borrow();
            (n.first.clone(), n.typed_at, n.early_checked)
        };
        let Some(key) = key else {
            return Next::Done;
        };
        let on_disk = note_text(app, &key);
        let since = app.now_ms().saturating_sub(typed_at);
        if !early && since >= 250 {
            self.notes.borrow_mut().early_checked = true;
            self.results.check(
                "not_saved_before_500ms",
                on_disk.as_deref() == Some(""),
                &format!("after_ms={since} on_disk={on_disk:?}"),
            );
        }
        let saved = on_disk.as_deref() == Some(FIRST_TEXT);
        if let Some(next) = self.wait_for(app, 3000, "saved_after_500ms", saved && since >= 250) {
            return next;
        }
        self.results.check(
            "saved_after_500ms",
            since >= 500,
            &format!("found_after_ms<={since}"),
        );
        if let Some(sticky) = app.sticky(&key) {
            sticky.press(HeadButton::Close);
        }
        Next::Done
    }

    fn close_with_title(&self, app: &Rc<App>) -> Next {
        let key = self.notes.borrow().first.clone();
        let Some(key) = key else {
            return Next::Done;
        };
        let gone = app.sticky(&key).is_none();
        if let Some(next) = self.wait_for(app, 4000, "close_with_title", gone) {
            return next;
        }
        let folder = app.service().store().folder_for_key(&key.scope);
        let title = folder
            .as_ref()
            .and_then(|f| app.service().store().title(f, &key.id).ok());
        let open = app.service().meta().get(&key.scope, &key.id).open;
        self.results.check(
            "close_with_title",
            title.as_deref() == Some("Groceries for Monday") && !open,
            &format!("title={title:?} on_desktop={open}"),
        );
        app.create_new(None);
        Next::Done
    }

    fn empty_to_trash(&self, app: &Rc<App>) -> Next {
        let kept = self.notes.borrow().kept.clone();
        let empty_key = self.notes.borrow().empty.clone();
        match empty_key {
            None => {
                let new = app
                    .stickies()
                    .into_iter()
                    .find(|s| Some(s.key()) != kept.as_ref() && s.is_shown());
                if let Some(next) = self.wait_for(app, 8000, "empty_to_trash", new.is_some()) {
                    return next;
                }
                if let Some(sticky) = new {
                    self.notes.borrow_mut().empty = Some(sticky.key().clone());
                    sticky.press(HeadButton::Close);
                }
                Next::Wait
            }
            Some(key) => {
                let gone = app.sticky(&key).is_none();
                if let Some(next) = self.wait_for(app, 12000, "empty_to_trash", gone) {
                    return next;
                }
                let folder = NoteFolder::general();
                let in_trash = app
                    .service()
                    .list_trash(&folder)
                    .is_ok_and(|rows| rows.iter().any(|r| r.id == key.id));
                let listed = app
                    .service()
                    .list_notes(&folder)
                    .is_ok_and(|rows| rows.iter().any(|r| r.id == key.id));
                self.results.check(
                    "empty_to_trash",
                    in_trash && !listed,
                    &format!("in_trash={in_trash} still_listed={listed}"),
                );
                Next::Done
            }
        }
    }

    fn keep_place(&self, app: &Rc<App>) -> Next {
        let kept = self.notes.borrow().kept.clone();
        let Some(sticky) = self.sticky(app, &kept) else {
            self.results.check("keep_place", false, "no window");
            return Next::Done;
        };
        let expected = self.notes.borrow().expected;
        match expected {
            None => {
                let Some(window) = sticky.window() else {
                    return Next::Done;
                };
                let dpi = window.dpi();
                let rect = window.window_rect();
                let (x, y, w, h) = (rect.left + 40, rect.top + 30, dpi.px(360), dpi.px(300));
                // SAFETY: plain values on a live window of this thread.
                let _ = unsafe {
                    SetWindowPos(
                        window.hwnd(),
                        None,
                        x,
                        y,
                        w,
                        h,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                };
                self.notes.borrow_mut().expected = sticky.logical_bounds();
                Next::Wait
            }
            Some(expected) => {
                let key = sticky.key().clone();
                let stored = app.service().meta().get(&key.scope, &key.id).bounds;
                let same = stored.is_some_and(|b| {
                    (b.x - expected.x).abs() < 0.01
                        && (b.y - expected.y).abs() < 0.01
                        && (b.width - expected.width).abs() < 0.01
                        && (b.height - expected.height).abs() < 0.01
                });
                if let Some(next) = self.wait_for(app, 3000, "keep_place", same) {
                    return next;
                }
                let dpi = sticky.window().map_or(96, |w| w.dpi().get());
                self.results.check(
                    "keep_place",
                    expected.width == 360.0 && expected.height == 300.0,
                    &format!("dpi={dpi} kept={stored:?} after_ms<={}", self.elapsed(app)),
                );
                type_into(&sticky, KEPT_TEXT);
                Next::Done
            }
        }
    }

    fn save_kept(&self, app: &Rc<App>) -> Next {
        let kept = self.notes.borrow().kept.clone();
        let Some(key) = kept else {
            return Next::Done;
        };
        let saved = note_text(app, &key).as_deref() == Some(KEPT_TEXT);
        if let Some(next) = self.wait_for(app, 3000, "save_kept", saved) {
            return next;
        }
        self.results.check("save_kept", true, "");
        // The read-only half runs as a second process while this one holds the writer lock.
        let child_log = self.results.log.0.clone().map_or_else(
            || PathBuf::from("probe-read-only.log"),
            |p| p.with_extension("read-only.log"),
        );
        let _ = std::fs::remove_file(&child_log);
        let child = std::env::current_exe().and_then(|exe| {
            Command::new(exe)
                .arg("--probe-read-only")
                .arg("--log")
                .arg(&child_log)
                .arg("--exit-after")
                .arg("8000")
                .spawn()
        });
        let mut notes = self.notes.borrow_mut();
        notes.child_log = child_log;
        match child {
            Ok(child) => notes.child = Some(child),
            Err(error) => self
                .results
                .check("read_only", false, &format!("not started: {error}")),
        }
        Next::Done
    }

    fn read_only_child(&self, app: &Rc<App>) -> Next {
        let mut notes = self.notes.borrow_mut();
        let Some(child) = notes.child.as_mut() else {
            return Next::Done;
        };
        let status = match child.try_wait() {
            Ok(Some(status)) => Some(status),
            Ok(None) if self.elapsed(app) < 20_000 => return Next::Wait,
            _ => None,
        };
        if status.is_none() {
            let _ = child.kill();
        }
        let lines = std::fs::read_to_string(&notes.child_log).unwrap_or_default();
        for line in lines.lines() {
            self.results.log.line(&format!("child {line}"));
        }
        let passed = status.is_some_and(|s| s.success())
            && lines.contains("probe_ro result failed=0")
            && !lines.contains("ok=false");
        self.results.check(
            "read_only",
            passed,
            &format!("child_exit={:?}", status.and_then(|s| s.code())),
        );
        let _ = std::fs::remove_file(&notes.child_log);
        notes.child = None;
        // A change made outside: written straight into the note's file, as Hangar would.
        let kept = notes.kept.clone();
        drop(notes);
        let written = kept.as_ref().and_then(|key| outside_write(app, key));
        if written.is_none() {
            self.results
                .check("outside_change", false, "file not found");
        }
        Next::Done
    }

    fn outside_change(&self, app: &Rc<App>) -> Next {
        let kept = self.notes.borrow().kept.clone();
        let Some(sticky) = self.sticky(app, &kept) else {
            return Next::Done;
        };
        let shown = sticky.editor().map(|e| e.text()).unwrap_or_default();
        if let Some(next) = self.wait_for(app, 5000, "outside_change", shown == OUTSIDE_TEXT) {
            return next;
        }
        self.results.check(
            "outside_change",
            true,
            &format!("after_ms<={}", self.elapsed(app)),
        );
        Next::Done
    }

    fn alt_f4(&self, app: &Rc<App>) -> Next {
        if self.phase() == 0 {
            if let Some(window) = self.kept(app).and_then(|s| s.window()) {
                let _ = window.post(WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            self.notes.borrow_mut().phase = 1;
        }
        // The last window closed through WM_CLOSE ends the app; the check after the run reads
        // the result from the folder (`run`).
        let _ = self.wait_for(app, 4000, "alt_f4", false);
        if self.elapsed(app) > 4000 {
            app.end(1);
            return Next::Done;
        }
        Next::Wait
    }
}

/// Rewrites the file of `key` from outside the store, as another program would.
fn outside_write(app: &App, key: &NoteKey) -> Option<()> {
    outside_write_text(app, key, OUTSIDE_TEXT)
}

fn outside_write_text(app: &App, key: &NoteKey, text: &str) -> Option<()> {
    let folder = app.service().store().folder_for_key(&key.scope)?;
    let path = app.service().store().note_path(&folder, &key.id).ok()?;
    // A later modification time than the app's own write, also on coarse file systems.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(path, text).ok()
}

/// The full probe; exit code 0 when every check passed.
pub fn run(options: &Options) -> Result<i32, StartError> {
    let script = Rc::new(Script {
        results: Results {
            log: Log(options.log.clone()),
            passed: Cell::new(0),
            failed: Cell::new(0),
        },
        step: Cell::new(0),
        since: Cell::new(0),
        notes: RefCell::new(Notes::default()),
    });
    let mut start = options.clone();
    start.new_note = true;
    let ticking = script.clone();
    let ticker: Ticker = Rc::new(move |app: &Rc<App>| ticking.tick(app));
    App::run(&start, Some(ticker))?;
    // After the app: the note closed with Alt+F4 is titled and off the desktop.
    let kept = script.notes.borrow().kept.clone();
    if let Some(key) = kept {
        let after = after_run(&key);
        script.results.check(
            "alt_f4",
            after
                .as_ref()
                .is_some_and(|(title, open)| title == "Changed outside" && !open),
            &format!("after={after:?}"),
        );
        // The writer lock went with the app: the third process may become writable now.
        finish_writable_child(&script.results, &mut script.notes.borrow_mut());
    }
    let (passed, failed) = (script.results.passed.get(), script.results.failed.get());
    script
        .results
        .log
        .line(&format!("probe result passed={passed} failed={failed}"));
    Ok(if failed == 0 { 0 } else { 1 })
}

/// Title and desktop flag of a note, read anew after the app ended.
fn after_run(key: &NoteKey) -> Option<(String, bool)> {
    let root = hangar_note_core::resolve_start_root(true).ok()?;
    // The app checked the root before it ran; this second look never opens Hangar's own folder.
    if root.kind != hangar_note_core::access::RootKind::Development {
        return None;
    }
    let data_dir = root.path.clone();
    let (_gate, service) = hangar_note_core::open_notes(&root, &data_dir);
    let folder = service.store().folder_for_key(&key.scope)?;
    let title = service.store().title(&folder, &key.id).ok()?;
    Some((title, service.meta().get(&key.scope, &key.id).open))
}

/// After the app ended: frees the third process (the marker file with the time of the release)
/// and reads its outcome.
fn finish_writable_child(results: &Results, notes: &mut Notes) {
    let Some(mut child) = notes.writable_child.take() else {
        return;
    };
    // Alt+F4 took the note off the desktop; the third process puts its open window back there
    // once it is writable, or its typing could not be saved (`writable_saves`).
    let released = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    if let Err(error) = std::fs::write(&notes.release_marker, released.to_string()) {
        results.check("becomes_writable", false, &format!("no marker: {error}"));
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let lines = std::fs::read_to_string(&notes.writable_log).unwrap_or_default();
    for line in lines.lines() {
        results.log.line(&format!("child_rw {line}"));
    }
    results.check(
        "becomes_writable",
        status.is_some_and(|s| s.success())
            && lines.contains("probe_rw result failed=0")
            && !lines.contains("ok=false"),
        &format!("child_exit={:?}", status.and_then(|s| s.code())),
    );
    let _ = std::fs::remove_file(&notes.writable_log);
    let _ = std::fs::remove_file(&notes.release_marker);
}

/// Every file under a folder with its content, by path relative to it.
type Snapshot = BTreeMap<PathBuf, Vec<u8>>;

/// How long the read-only half waits after its move, its key and its "+" before it looks at the
/// folder again: twice the 500 ms after which a writable sticky note keeps its place, and longer
/// than the 500 ms of the saver.
const READ_ONLY_SETTLE_MS: u64 = 1000;

/// The test folder, read anew: the same root the app checked before it ran, or none.
fn test_root() -> Option<PathBuf> {
    let root = hangar_note_core::resolve_start_root(true).ok()?;
    (root.kind == RootKind::Development).then_some(root.path)
}

/// Every file under `root` with its content, the notes as well as `.hangar-note-meta.json`,
/// `settings.json` and every scope's `folder.json`.
///
/// The lock files are left out. The writer lock (`.writer.lock`) belongs to the writing process
/// that runs beside this one while the check runs, and a scope lock (`.lock`) appears and goes
/// with every write of that process; neither tells whether the read-only process wrote, and a
/// read-only store never takes either of them (`notes.rs`, `a_read_only_store_takes_no_scope_lock`).
fn snapshot(root: &Path) -> Snapshot {
    fn walk(root: &Path, dir: &Path, into: &mut Snapshot) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                walk(root, &path, into);
                continue;
            }
            let name = entry.file_name();
            if name == WRITER_LOCK_FILE || name == SCOPE_LOCK_FILE {
                continue;
            }
            let relative = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            // A file that vanished between the listing and the read counts as empty, so it shows
            // as changed.
            into.insert(relative, std::fs::read(&path).unwrap_or_default());
        }
    }
    let mut files = Snapshot::new();
    walk(root, root, &mut files);
    files
}

/// The paths that differ between two snapshots: added, removed or with another content.
fn changed_files(before: &Snapshot, after: &Snapshot) -> Vec<String> {
    let mut changed: Vec<String> = Vec::new();
    for (path, content) in before {
        match after.get(path) {
            None => changed.push(format!("removed:{}", path.display())),
            Some(now) if now != content => changed.push(format!("changed:{}", path.display())),
            Some(_) => {}
        }
    }
    for path in after.keys().filter(|p| !before.contains_key(*p)) {
        changed.push(format!("added:{}", path.display()));
    }
    changed
}

/// Checks that the folder under `root` is as `before` and logs what differs.
fn check_files(results: &Results, name: &str, root: Option<&Path>, before: Option<&Snapshot>) {
    let (Some(root), Some(before)) = (root, before) else {
        results.check(name, false, "no test folder");
        return;
    };
    let after = snapshot(root);
    let changed = changed_files(before, &after);
    let meta_seen = before
        .keys()
        .any(|p| p.file_name().is_some_and(|n| n == ".hangar-note-meta.json"));
    let folder_index_seen = before
        .keys()
        .any(|p| p.file_name().is_some_and(|n| n == "folder.json"));
    results.check(
        name,
        changed.is_empty() && meta_seen && folder_index_seen,
        &format!(
            "files={} meta_seen={meta_seen} folder_index_seen={folder_index_seen} changed={changed:?}",
            before.len()
        ),
    );
}

/// The read-only half, started by [`run`] as a second process; with [`RELEASE_ENV`] set, the
/// third process that becomes writable ([`run_becomes_writable`]).
pub fn run_read_only(options: &Options) -> Result<i32, StartError> {
    if let Some(marker) = std::env::var_os(RELEASE_ENV) {
        return run_becomes_writable(options, PathBuf::from(marker));
    }
    let results = Rc::new(Results {
        log: Log(options.log.clone()),
        passed: Cell::new(0),
        failed: Cell::new(0),
    });
    // The folder before this process opened it: nothing may change from here on, the start
    // included.
    let root = test_root();
    let at_start = root.as_deref().map(snapshot);
    let at_open: Rc<RefCell<Option<Snapshot>>> = Rc::new(RefCell::new(None));
    let step = Rc::new(Cell::new(0u32));
    let before: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let typed_at = Rc::new(Cell::new(0u64));
    let (r, st, b, t, opened) = (
        results.clone(),
        step.clone(),
        before.clone(),
        typed_at.clone(),
        at_open.clone(),
    );
    let ticker: Ticker = Rc::new(move |app: &Rc<App>| match st.get() {
        0 => {
            let first = app.stickies().first().cloned();
            match first {
                Some(sticky) if sticky.is_shown() => {
                    let editor = sticky.editor();
                    let style = editor.as_ref().map_or(0, |e| {
                        // SAFETY: reads the style of this thread's control.
                        unsafe { GetWindowLongPtrW(e.hwnd(), GWL_STYLE) }
                    });
                    r.check(
                        "open_read_only",
                        app.access() == Access::ReadOnly(ReadOnlyReason::OtherWriter)
                            && style & ES_READONLY != 0
                            && !sticky.new_enabled()
                            && sticky.message_kinds() == [MessageKind::ReadOnly],
                        &format!(
                            "access={:?} editor_read_only={} new_enabled={} messages={:?}",
                            app.access(),
                            style & ES_READONLY != 0,
                            sticky.new_enabled(),
                            sticky.message_kinds()
                        ),
                    );
                    *b.borrow_mut() = note_text(app, sticky.key());
                    // Opening a note read-only writes nothing either.
                    check_files(
                        &r,
                        "read_only_open_writes_nothing",
                        root.as_deref(),
                        at_start.as_ref(),
                    );
                    *opened.borrow_mut() = root.as_deref().map(snapshot);
                    // A move that a writable note would keep 500 ms later (a Place job).
                    if let Some(window) = sticky.window() {
                        let rect = window.window_rect();
                        // SAFETY: plain values on a live window of this thread.
                        let _ = unsafe {
                            SetWindowPos(
                                window.hwnd(),
                                None,
                                rect.left + 40,
                                rect.top + 30,
                                0,
                                0,
                                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE,
                            )
                        };
                    }
                    let moved = sticky.logical_bounds();
                    r.log.line(&format!("probe_ro moved_to={moved:?}"));
                    // The switch holds for this run and writes nothing.
                    sticky.toggle_line_numbers();
                    type_into(&sticky, "x");
                    sticky.press(HeadButton::New);
                    t.set(app.now_ms());
                    st.set(1);
                }
                _ if app.now_ms() > 8000 => {
                    r.check("open_read_only", false, "timeout");
                    app.end(1);
                }
                _ => {}
            }
        }
        1 if app.now_ms().saturating_sub(t.get()) > READ_ONLY_SETTLE_MS => {
            let sticky = app.stickies().first().cloned();
            let after = sticky.as_ref().and_then(|s| note_text(app, s.key()));
            let shown = sticky
                .as_ref()
                .and_then(|s| s.editor())
                .map(|e| e.text())
                .unwrap_or_default();
            let before = b.borrow().clone();
            let unchanged = after == before && Some(&shown) == before.as_ref();
            r.check(
                "read_only_writes_nothing",
                unchanged && app.stickies().len() == 1 && app.on_the_way() == 0,
                &format!(
                    "unchanged={unchanged} before={before:?} on_disk={after:?} shown={shown:?} stickies={}",
                    app.stickies().len()
                ),
            );
            // Every file as it was after the open: the move, the key and "+" changed nothing on
            // disk, `meta.json` and `folder.json` included.
            check_files(
                &r,
                "read_only_files_unchanged",
                root.as_deref(),
                opened.borrow().as_ref(),
            );
            // Nor did a write reach the worker: the core refuses `meta.json` while read-only too,
            // so a Place job sent anyway would leave the files as they are and show only here,
            // as the app's `place_failed` line.
            let logged = r
                .log
                .0
                .as_ref()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .unwrap_or_default();
            let attempts: Vec<&str> = logged
                .lines()
                .filter(|l| {
                    [
                        "place_failed",
                        "save_failed",
                        "close_failed",
                        "trash_failed",
                        "create_failed",
                    ]
                    .iter()
                    .any(|w| l.starts_with(w))
                })
                .collect();
            r.check(
                "read_only_sends_no_write",
                r.log.0.is_some() && attempts.is_empty(),
                &format!("attempts={attempts:?}"),
            );
            // No formatting bar and no "Delete note" while read only. Last: opening the menu
            // takes the focus, which makes the writing process's note save on its blur.
            if let Some(sticky) = app.stickies().first().cloned() {
                sticky.press(HeadButton::Menu);
                let entries = sticky.menu().map(|m| m.items()).unwrap_or_default();
                r.check(
                    "read_only_no_bar_no_delete",
                    sticky.bar().is_none()
                        && !entries.is_empty()
                        && !entries.contains(&MenuItem::Delete),
                    &format!("bar={} entries={}", sticky.bar().is_some(), entries.len()),
                );
                sticky.menu_closed(false);
            }
            r.log
                .line(&format!("probe_ro result failed={}", r.failed.get()));
            st.set(2);
            app.end(if r.failed.get() == 0 { 0 } else { 1 });
        }
        _ => {}
    });
    let code = App::run(options, Some(ticker))?;
    Ok(if results.failed.get() == 0 { code } else { 1 })
}

/// Where the third process stands.
#[derive(Default)]
struct Becoming {
    step: u32,
    /// When the current step began, on the app's clock.
    since: u64,
    /// The release's own time from the marker, in milliseconds since the Unix epoch.
    released_ms: Option<u128>,
    /// The editor's text after the typing, which must reach the disk.
    typed: String,
}

/// The step after the last: nothing more to do.
const BECOMING_DONE: u32 = 9;

/// The note's color in `meta.json` as the file holds it.
fn color_on_disk(app: &App, key: &NoteKey) -> NoteColor {
    hangar_note_core::meta::MetaStore::open(
        app.service().meta().path(),
        hangar_note_core::meta::MetaWrites::Refused,
    )
    .get(&key.scope, &key.id)
    .color
}

fn unix_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

/// The third process: opens the kept note read only while the full probe holds the writer
/// lock, picks a color in the menu and changes the file from outside (the color stays, nothing
/// is written), then waits for the marker of the release and must be writable within
/// [`BECOME_WRITABLE_MS`]: editor, +, bar, "Delete note", no read-only message, and typing
/// reaches the disk.
pub fn run_becomes_writable(options: &Options, marker: PathBuf) -> Result<i32, StartError> {
    let results = Rc::new(Results {
        log: Log(options.log.clone()),
        passed: Cell::new(0),
        failed: Cell::new(0),
    });
    let state = Rc::new(RefCell::new(Becoming::default()));
    let (r, st) = (results.clone(), state.clone());
    let ticker: Ticker = Rc::new(move |app: &Rc<App>| {
        let step = st.borrow().step;
        let elapsed = app.now_ms().saturating_sub(st.borrow().since);
        let finish = |r: &Results| {
            st.borrow_mut().step = BECOMING_DONE;
            r.log
                .line(&format!("probe_rw result failed={}", r.failed.get()));
            app.end(if r.failed.get() == 0 { 0 } else { 1 });
        };
        let advance = || {
            let mut s = st.borrow_mut();
            s.step += 1;
            s.since = app.now_ms();
        };
        if step == BECOMING_DONE {
            return;
        }
        let Some(sticky) = app.stickies().first().cloned() else {
            if app.now_ms() > 8000 {
                r.check("rw_sticky", false, "no window");
                finish(&r);
            }
            return;
        };
        match step {
            0 if sticky.is_shown() => {
                let read_only = editor_read_only(&sticky);
                r.check(
                    "rw_open_read_only",
                    app.access() == Access::ReadOnly(ReadOnlyReason::OtherWriter) && read_only,
                    &format!("access={:?} editor_read_only={read_only}", app.access()),
                );
                // A color from the menu holds for this window and this run.
                sticky.press(HeadButton::Menu);
                sticky.menu_choose(MenuItem::Swatch(RW_COLOR));
                sticky.menu_closed(false);
                r.log.line(&format!(
                    "probe_rw chosen={RW_COLOR:?} window={:?} meta_on_disk={:?}",
                    sticky.color(),
                    color_on_disk(app, sticky.key())
                ));
                if outside_write_text(app, sticky.key(), RW_OUTSIDE_TEXT).is_none() {
                    r.check("read_only_color_kept_on_reload", false, "file not found");
                }
                advance();
            }
            0 if app.now_ms() > 8000 => {
                r.check("rw_open_read_only", false, "timeout");
                finish(&r);
            }
            1 => {
                let shown = sticky.editor().map(|e| e.text()).unwrap_or_default();
                let reloaded = shown == RW_OUTSIDE_TEXT;
                if !reloaded && elapsed <= 5000 {
                    return;
                }
                let on_disk = color_on_disk(app, sticky.key());
                r.check(
                    "read_only_color_kept_on_reload",
                    reloaded && sticky.color() == RW_COLOR && on_disk != RW_COLOR,
                    &format!(
                        "reloaded={reloaded} window={:?} meta_on_disk={on_disk:?} shown={shown:?}",
                        sticky.color()
                    ),
                );
                r.log.line("probe_rw waiting");
                advance();
            }
            2 => {
                if marker.exists() {
                    let released_ms = std::fs::read_to_string(&marker)
                        .ok()
                        .and_then(|t| t.trim().parse::<u128>().ok());
                    st.borrow_mut().released_ms = released_ms;
                    advance();
                } else if elapsed > 40_000 {
                    r.check("becomes_writable_in_5s", false, "no release");
                    finish(&r);
                }
            }
            3 => {
                let ready = app.writable() && sticky.new_enabled();
                if !ready && elapsed <= BECOME_WRITABLE_MS {
                    return;
                }
                let since_release = st
                    .borrow()
                    .released_ms
                    .map(|at| unix_ms().saturating_sub(at));
                r.check(
                    "becomes_writable_in_5s",
                    ready,
                    &format!(
                        "after_seen_ms={elapsed} after_release_ms={since_release:?} access={:?}",
                        app.access()
                    ),
                );
                let read_only = editor_read_only(&sticky);
                sticky.press(HeadButton::Menu);
                let entries = sticky.menu().map(|m| m.items()).unwrap_or_default();
                sticky.menu_closed(false);
                let messages = sticky.message_kinds();
                let bar = sticky.bar().is_some();
                let delete = entries.contains(&MenuItem::Delete);
                r.check(
                    "writable_in_place",
                    !read_only
                        && sticky.new_enabled()
                        && bar
                        && delete
                        && !messages.contains(&MessageKind::ReadOnly),
                    &format!(
                        "editor_read_only={read_only} new_enabled={} bar={bar} delete={delete} messages={messages:?} color={:?}",
                        sticky.new_enabled(),
                        sticky.color()
                    ),
                );
                type_into(&sticky, RW_TYPED_TEXT);
                st.borrow_mut().typed = sticky.editor().map(|e| e.text()).unwrap_or_default();
                advance();
            }
            4 => {
                let typed = st.borrow().typed.clone();
                let on_disk = note_text(app, sticky.key());
                let saved = typed != RW_OUTSIDE_TEXT
                    && typed.contains(RW_TYPED_TEXT)
                    && on_disk.as_deref() == Some(typed.as_str());
                if !saved && elapsed <= 3000 {
                    return;
                }
                r.check(
                    "writable_saves",
                    saved,
                    &format!(
                        "typed={typed:?} on_disk={on_disk:?} messages={:?}",
                        sticky.message_kinds()
                    ),
                );
                finish(&r);
            }
            _ => {}
        }
    });
    let code = App::run(options, Some(ticker))?;
    Ok(if results.failed.get() == 0 { code } else { 1 })
}

/// Whether a sticky note's editor carries `ES_READONLY`.
fn editor_read_only(sticky: &Sticky) -> bool {
    sticky.editor().is_some_and(|e| {
        // SAFETY: reads the style of this thread's control.
        let style = unsafe { GetWindowLongPtrW(e.hwnd(), GWL_STYLE) };
        style & ES_READONLY != 0
    })
}

/// `--measure <n>`: `n` sticky notes on the test folder, each with a little text, then idle until
/// `--exit-after`.
pub fn run_measure(options: &Options) -> Result<i32, StartError> {
    let count = options.measure.unwrap_or(1) as usize;
    let log = Rc::new(Log(options.log.clone()));
    let reported = Rc::new(Cell::new(false));
    let (l, done) = (log.clone(), reported.clone());
    let ticker: Ticker = Rc::new(move |app: &Rc<App>| {
        if done.get() {
            return;
        }
        let stickies = app.stickies();
        if stickies.len() < count || !stickies.iter().all(|s| s.is_shown()) {
            return;
        }
        for (n, sticky) in stickies.iter().enumerate() {
            if sticky.editor().is_some_and(|e| e.text().is_empty()) {
                // Enter continues the list, so one task line is all that is typed.
                type_into(sticky, &format!("Measurement note {}\n- [ ] one", n + 1));
            }
        }
        done.set(true);
        l.line(&format!(
            "measure stickies={} t_all_shown_ms={} tick_ms={TICK_MS}",
            stickies.len(),
            app.now_ms()
        ));
    });
    App::run(options, Some(ticker))
}
