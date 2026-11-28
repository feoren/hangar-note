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
use hangar_note_core::meta::Bounds;
use hangar_note_core::notes::{NoteFolder, SCOPE_LOCK_FILE};
use hangar_note_core::service::NoteKey;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, GetWindowTextW, SendMessageW, SetWindowPos, GWL_STYLE, SWP_NOACTIVATE,
    SWP_NOSIZE, SWP_NOZORDER, WM_CHAR, WM_CLOSE, WM_KEYDOWN,
};

use crate::cli::Options;
use crate::demo::Log;
use crate::sticky_view::{HeadButton, Notice};
use crate::win::app::{App, StartError, Ticker, TICK_MS};
use crate::win::sticky::Sticky;

/// `ES_READONLY`.
const ES_READONLY: isize = 0x0800;
const FIRST_TEXT: &str = "Groceries for Monday\n- [ ] milk";
const KEPT_TEXT: &str = "Kept for the read-only check";
const OUTSIDE_TEXT: &str = "Changed outside\n";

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
            9 => self.alt_f4(app),
            _ => Next::Wait,
        };
        if let Next::Done = next {
            self.step.set(self.step.get() + 1);
            self.since.set(app.now_ms());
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
            focused && title.ends_with(" · Hangar Note") && sticky.tooltip_count() == 2,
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
        if let Some(window) = sticky.window() {
            let _ = window.post(WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        Next::Done
    }

    fn alt_f4(&self, app: &Rc<App>) -> Next {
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
    let folder = app.service().store().folder_for_key(&key.scope)?;
    let path = app.service().store().note_path(&folder, &key.id).ok()?;
    // A later modification time than the app's own write, also on coarse file systems.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(path, OUTSIDE_TEXT).ok()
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

/// The read-only half, started by [`run`] as a second process.
pub fn run_read_only(options: &Options) -> Result<i32, StartError> {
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
                            && sticky.notice() == Some(Notice::ReadOnly),
                        &format!(
                            "access={:?} editor_read_only={} new_enabled={} notice={:?}",
                            app.access(),
                            style & ES_READONLY != 0,
                            sticky.new_enabled(),
                            sticky.notice()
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
