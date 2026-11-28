//! The native app: the notes folder through the core, its sticky notes on one UI thread, the file
//! worker, the poll for changes made outside (the notes and `settings.json`), a second start's
//! requests, Hangar Drive's state, and the end of the app with its last sticky note (until the
//! tray of M2 keeps it running).
//!
//! The app owns the sticky notes; each one holds the app only weakly. A message-only window of
//! its own receives the worker's answers ([`WM_WORKER_DONE`]) and Drive's changes, and carries the
//! app's timers.
//!
//! While another writer holds the notes, the app looks again every few seconds and whenever one
//! of its windows is activated; once the lock is free it takes it and every window becomes
//! writable in place (ADR 0009, addendum M1c).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hangar_note_core::access::{Access, AccessGate, RootKind};
use hangar_note_core::bounds;
use hangar_note_core::drive::{self, DriveSync, DriveSyncView};
use hangar_note_core::i18n::{resolve_language, text, Key, Language, Translator};
use hangar_note_core::meta::{NoteColor, NoteLook, WhileReadOnly};
use hangar_note_core::notes::NoteFolder;
use hangar_note_core::service::{NoteKey, NotesService, OpenedNote};
use hangar_note_core::settings::{Look, Settings, SettingsStore, Theme};
use hangar_note_core::ui::colors::Scheme;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_TIMER,
};

use super::instance;
use super::monitors::monitors;
use super::sticky::{self, Sticky};
use super::system;
use super::window::{self, Window, WindowClass, WindowHandler, WindowSpec};
use super::worker::{Done, Extras, Job, ReadFor, Worker, WM_WORKER_DONE};
use crate::cli::Options;
use crate::demo::{Log, Ole};
use crate::launch::{
    drain_stalled, plan_forward, plan_start, root_policy, should_quit, Forwarded, Request,
};
use crate::sticky_view::areas;

const MESSAGE_CLASS: &str = "com.feoren.hangar-note.win.app";
const POLL_TIMER: usize = 1;
const EXIT_TIMER: usize = 2;
const TICK_TIMER: usize = 3;
const ACCESS_TIMER: usize = 4;
/// How often a read-only app looks whether the writer lock is free again.
const ACCESS_CHECK_MS: u32 = 5000;
/// Hangar Drive's view changed (posted by its worker thread).
const WM_DRIVE_CHANGED: u32 = WM_APP + 0x3c1;
/// How often a developer probe looks at the windows.
pub const TICK_MS: u32 = 50;

/// What a developer probe runs on every tick of the app.
pub type Ticker = Rc<dyn Fn(&Rc<App>)>;

pub struct App {
    service: Arc<NotesService>,
    gate: Arc<AccessGate>,
    access: Cell<Access>,
    root_kind: RootKind,
    translator: Cell<Translator>,
    untitled_bases: Vec<&'static str>,
    look: Cell<Look>,
    theme: Cell<Theme>,
    new_color: Cell<NoteColor>,
    color_names: RefCell<BTreeMap<NoteColor, String>>,
    line_numbers: Cell<bool>,
    background: bool,
    log: Log,
    started: Instant,
    class: WindowClass,
    menu_class: WindowClass,
    bar_class: WindowClass,
    worker: RefCell<Worker>,
    stickies: RefCell<Vec<Rc<Sticky>>>,
    /// Sticky notes being read or created on the worker.
    on_the_way: Cell<usize>,
    polling: Cell<bool>,
    checking: Cell<bool>,
    /// Set once the app ends: windows that go then neither save nor end the app again.
    quitting: Cell<bool>,
    exit_code: Cell<i32>,
    ticker: RefCell<Option<Ticker>>,
    drive: Option<DriveSync>,
}

/// The handler of the app's message-only window.
struct Port(RefCell<Weak<App>>);

impl WindowHandler for Port {
    fn on_message(&self, window: Window, msg: u32, wparam: WPARAM, _: LPARAM) -> Option<LRESULT> {
        let app = self.0.borrow().upgrade()?;
        match msg {
            WM_WORKER_DONE => {
                app.take_answers();
                Some(LRESULT(0))
            }
            WM_DRIVE_CHANGED => {
                app.drive_changed();
                Some(LRESULT(0))
            }
            WM_TIMER => {
                match wparam.0 {
                    POLL_TIMER => app.poll(),
                    ACCESS_TIMER => app.check_access(),
                    EXIT_TIMER => {
                        window.kill_timer(EXIT_TIMER);
                        app.end(0);
                    }
                    TICK_TIMER => {
                        let ticker = app.ticker.borrow().clone();
                        if let Some(ticker) = ticker {
                            ticker(&app);
                        }
                    }
                    _ => return None,
                }
                Some(LRESULT(0))
            }
            _ => None,
        }
    }
}

/// Hangar Drive's worker tells the app's message window of every new view.
struct DriveEvents(isize);

impl drive::ViewSink for DriveEvents {
    fn changed(&self, _view: &DriveSyncView) {
        let hwnd = HWND(self.0 as *mut std::ffi::c_void);
        // SAFETY: plain values; a window that is gone makes the call fail harmlessly.
        let _ = unsafe { PostMessageW(Some(hwnd), WM_DRIVE_CHANGED, WPARAM(0), LPARAM(0)) };
    }
}

/// Why the app does not start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("the notes folder cannot be resolved: {0}")]
    Root(#[from] hangar_note_core::access::RootError),
    #[error(
        "checks and measurements run only on a test folder: set {} to a folder under tests/.tmp/ in a debug build or a build with the dev-root feature",
        hangar_note_core::access::ROOT_ENV
    )]
    NotATestFolder,
    #[error("the local data folder of this user is unknown")]
    NoDataFolder,
    #[error(transparent)]
    Windows(#[from] windows::core::Error),
    #[error("the file worker did not start: {0}")]
    Worker(#[from] std::io::Error),
}

/// The language the settings name, else the system's.
fn language_of(settings: &Settings) -> Language {
    resolve_language(
        settings.language.as_deref(),
        system::ui_language_tag().as_deref(),
    )
}

impl App {
    /// Starts the app for `options`, runs until its last sticky note closes and returns the exit
    /// code. `ticker` is the developer probe's.
    pub fn run(options: &Options, ticker: Option<Ticker>) -> std::result::Result<i32, StartError> {
        let _ole = Ole::init()?;
        let log = Log(options.log.clone());
        // Before anything opens the folder: a check never runs on Hangar's own notes.
        let policy = root_policy(
            cfg!(debug_assertions),
            cfg!(feature = "dev-root"),
            options.isolated(),
        );
        let root = hangar_note_core::resolve_start_root(policy.honor_env)?;
        if !policy.allows(root.kind) {
            return Err(StartError::NotATestFolder);
        }
        let data_dir = match root.kind {
            RootKind::Hangar => hangar_note_core::data_dir().ok_or(StartError::NoDataFolder)?,
            RootKind::Development => root.path.clone(),
        };
        // Read only, the store itself refuses every write to `meta.json` (ADR 0009).
        let (gate, service) =
            hangar_note_core::open_notes_with(&root, &data_dir, WhileReadOnly::WriteNothing);
        let gate = Arc::new(gate);
        let access = gate.current();
        // A development root keeps its settings beside its notes, so a check never reads or
        // changes the person's own settings.
        let store = Arc::new(SettingsStore::open(&data_dir));
        let settings = store.get();
        let language = language_of(&settings);
        let untitled_bases = Language::ALL
            .iter()
            .map(|&l| text(l, Key::NotesUntitled))
            .collect();
        let service = Arc::new(service);

        let port = Rc::new(Port(RefCell::new(Weak::new())));
        let message_class = WindowClass::register(MESSAGE_CLASS)?;
        let message_window = window::create(
            &message_class,
            &WindowSpec {
                title: "",
                style: WINDOW_STYLE(0),
                ex_style: WINDOW_EX_STYLE(0),
                parent: Some(HWND_MESSAGE),
                bounds: None,
            },
            port.clone(),
        )?;
        let worker = Worker::start_with(
            service.clone(),
            Extras {
                gate: Some(gate.clone()),
                settings: Some(store.clone()),
            },
            message_window.hwnd(),
        )?;
        // Hangar Drive syncs only Hangar's own notes folder in place, so with a development root
        // the client never starts (as in the Tauri app, `start_drive_sync`).
        let drive = match root.kind {
            RootKind::Hangar => hangar_note_core::data_dir()
                .and_then(|own| own.parent().map(std::path::Path::to_path_buf))
                .and_then(|local| drive::discovery::drive_dir(Some(local)))
                .map(|drive_dir| {
                    let sync = DriveSync::start(
                        drive::Config::new(drive_dir),
                        Arc::new(service.store().clone()),
                        Arc::new(DriveEvents(message_window.hwnd().0 as isize)),
                    );
                    if let Some(observer) = sync.own_writes_observer() {
                        service.store().observe_own_writes(observer);
                    }
                    sync
                }),
            RootKind::Development => None,
        };
        let app = Rc::new(App {
            service: service.clone(),
            gate,
            access: Cell::new(access),
            root_kind: root.kind,
            translator: Cell::new(Translator::new(language)),
            untitled_bases,
            look: Cell::new(settings.look),
            theme: Cell::new(settings.theme),
            new_color: Cell::new(settings.new_note_color),
            color_names: RefCell::new(settings.color_names.clone()),
            line_numbers: Cell::new(settings.sticky_line_numbers),
            background: options.background || options.isolated(),
            log,
            started: Instant::now(),
            class: sticky::register()?,
            menu_class: super::sticky_menu::register()?,
            bar_class: super::sticky_bar::register()?,
            worker: RefCell::new(worker),
            stickies: RefCell::new(Vec::new()),
            on_the_way: Cell::new(0),
            polling: Cell::new(false),
            checking: Cell::new(false),
            quitting: Cell::new(false),
            exit_code: Cell::new(0),
            ticker: RefCell::new(ticker),
            drive,
        });
        *port.0.borrow_mut() = Rc::downgrade(&app);
        app.log(&format!(
            "start root={:?} access={:?} language={} scheme={:?} look={:?} line_numbers={}",
            app.root_kind,
            app.access(),
            language,
            app.scheme(),
            app.look(),
            app.line_numbers()
        ));

        // A second start hands its arguments over; a check runs beside the person's instance
        // and takes none.
        let _receiver = if options.isolated() {
            None
        } else {
            let weak = Rc::downgrade(&app);
            Some(instance::create_receiver(Box::new(
                move |args: Vec<String>| {
                    if let Some(app) = weak.upgrade() {
                        app.forwarded(args);
                    }
                },
            ))?)
        };

        let on_desktop: Vec<NoteKey> = service
            .meta()
            .open_notes()
            .into_iter()
            .map(|(scope, id, _)| NoteKey { scope, id })
            .collect();
        let request = Request {
            stickies: options.stickies.clone(),
            new_note: options.new_note,
        };
        let plan = plan_start(&on_desktop, &request, app.writable());
        for key in &plan.open {
            let put = app.writable() && !on_desktop.contains(key);
            app.request_open(key.clone(), put);
        }
        if plan.create_new {
            app.create_new(None);
        }
        if let Some(count) = options.measure {
            let missing =
                (count as usize).saturating_sub(plan.open.len() + usize::from(plan.create_new));
            for _ in 0..missing {
                app.create_new(None);
            }
        }
        if app.on_the_way.get() == 0 {
            eprintln!("hangar-note-win: nothing to open: the notes are read only and none is on the desktop");
            return Ok(0);
        }

        // The first look only takes the starting point of the outside changes.
        app.poll();
        message_window.set_timer(
            POLL_TIMER,
            hangar_note_core::watch::POLL_INTERVAL.as_millis() as u32,
        );
        message_window.set_timer(ACCESS_TIMER, ACCESS_CHECK_MS);
        if let Some(ms) = options.exit_after_ms {
            message_window.set_timer(EXIT_TIMER, ms);
        }
        if app.ticker.borrow().is_some() {
            message_window.set_timer(TICK_TIMER, TICK_MS);
        }
        let result = window::run_message_loop();
        app.quitting.set(true);
        for sticky in app.stickies() {
            if let Some(window) = sticky.window() {
                let _ = window.destroy();
            }
        }
        if let Some(drive) = &app.drive {
            drive.stop();
        }
        app.worker.borrow_mut().finish();
        let _ = message_window.destroy();
        drop(message_class);
        result?;
        Ok(app.exit_code.get())
    }

    pub fn service(&self) -> &NotesService {
        &self.service
    }

    pub fn access(&self) -> Access {
        self.access.get()
    }

    pub fn writable(&self) -> bool {
        self.access.get() == Access::Writable
    }

    pub fn translator(&self) -> Translator {
        self.translator.get()
    }

    /// "Note" in the person's language, the base of a new note's title.
    pub fn untitled(&self) -> &'static str {
        self.translator().t(Key::NotesUntitled)
    }

    pub fn untitled_bases(&self) -> &[&'static str] {
        &self.untitled_bases
    }

    pub fn look(&self) -> Look {
        self.look.get()
    }

    pub fn scheme(&self) -> Scheme {
        sticky::scheme_for(self.theme.get())
    }

    /// The person's own names of the colors.
    pub fn color_names(&self) -> BTreeMap<NoteColor, String> {
        self.color_names.borrow().clone()
    }

    /// Whether the sticky notes show line numbers.
    pub fn line_numbers(&self) -> bool {
        self.line_numbers.get()
    }

    /// Hangar Drive's view; absent without Drive.
    pub fn drive_view(&self) -> DriveSyncView {
        self.drive
            .as_ref()
            .map_or_else(DriveSyncView::absent, DriveSync::view)
    }

    pub fn menu_class(&self) -> &WindowClass {
        &self.menu_class
    }

    pub fn bar_class(&self) -> &WindowClass {
        &self.bar_class
    }

    /// Windows open without taking the keyboard (checks that run beside someone's work).
    pub fn background(&self) -> bool {
        self.background
    }

    /// Milliseconds since the app started, the clock of saving and leaving.
    pub fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    pub fn log(&self, line: &str) {
        self.log.line(line);
    }

    pub fn submit(&self, job: Job) {
        self.worker.borrow().submit(job);
    }

    /// The sticky notes, in the order they opened.
    pub fn stickies(&self) -> Vec<Rc<Sticky>> {
        self.stickies.borrow().clone()
    }

    pub fn sticky(&self, key: &NoteKey) -> Option<Rc<Sticky>> {
        self.stickies
            .borrow()
            .iter()
            .find(|s| s.key() == key)
            .cloned()
    }

    /// Sticky notes still being read or created.
    pub fn on_the_way(&self) -> usize {
        self.on_the_way.get()
    }

    /// Switches the line numbers of every sticky note: at once in every window, and in
    /// `settings.json` while the notes can be written. Read only, the choice holds for this run,
    /// as nothing is written then (ADR 0009).
    pub fn set_line_numbers(&self, on: bool) {
        self.line_numbers.set(on);
        for sticky in self.stickies() {
            sticky.set_line_numbers(on);
        }
        if self.writable() {
            self.submit(Job::SetLineNumbers(on));
        }
    }

    /// Looks whether the writer lock is free again, on the worker; nothing while writable or while
    /// a look is under way. Once taken, the notes of the open windows go back on the desktop.
    pub fn check_access(&self) {
        if self.writable() || self.quitting.get() || self.checking.replace(true) {
            return;
        }
        let open = self.stickies().iter().map(|s| s.key().clone()).collect();
        self.submit(Job::CheckAccess { open });
    }

    fn request_open(&self, key: NoteKey, put_on_desktop: bool) {
        self.on_the_way.set(self.on_the_way.get() + 1);
        self.submit(Job::Read {
            key,
            purpose: ReadFor::Open { put_on_desktop },
        });
    }

    /// A new empty sticky note: in the scope of `from` and one step beside it, or in General.
    pub fn create_new(&self, from: Option<&Sticky>) {
        if !self.writable() || self.quitting.get() {
            return;
        }
        let (folder, place) = match from {
            Some(sticky) => {
                let (all, _) = areas(&monitors());
                let place = sticky.logical_bounds().map(|b| bounds::cascade(b, &all));
                (sticky.folder().clone(), place)
            }
            None => (NoteFolder::general(), None),
        };
        self.on_the_way.set(self.on_the_way.get() + 1);
        self.submit(Job::Create {
            folder,
            base: self.untitled().to_owned(),
            color: self.new_color.get(),
            place,
        });
    }

    fn open_window(self: &Rc<Self>, note: OpenedNote, look: NoteLook, loaded: bool) {
        let key = NoteKey {
            scope: note.folder_key.clone(),
            id: note.id.clone(),
        };
        if let Some(open) = self.sticky(&key) {
            open.bring_to_front();
            return;
        }
        let index = self.stickies.borrow().len();
        match Sticky::open(self, &self.class, note, look, index, loaded) {
            Ok(sticky) => {
                self.stickies.borrow_mut().push(sticky);
                self.log(&format!(
                    "opened stickies={} t_ms={}",
                    self.stickies.borrow().len(),
                    self.now_ms()
                ));
            }
            Err(error) => {
                self.log(&format!("open_failed error={error}"));
                // Without any window left the app must not linger unseen, holding the writer lock.
                self.check_quit();
            }
        }
    }

    /// A sticky note's window is gone.
    pub fn forget(&self, key: &NoteKey) {
        self.stickies.borrow_mut().retain(|s| s.key() != key);
        self.check_quit();
    }

    fn check_quit(&self) {
        if !self.quitting.get() && should_quit(self.stickies.borrow().len(), self.on_the_way.get())
        {
            self.quitting.set(true);
            window::quit(self.exit_code.get());
        }
    }

    /// Ends the app now, keeping every sticky note on the desktop for the next start (a check's
    /// `--exit-after`, the developer probe).
    pub fn end(&self, code: i32) {
        if self.quitting.get() {
            return;
        }
        self.exit_code.set(code);
        self.drain(Duration::from_secs(4));
        self.quitting.set(true);
        window::quit(code);
    }

    pub fn set_exit_code(&self, code: i32) {
        self.exit_code.set(code);
    }

    fn take_answers(self: &Rc<Self>) {
        let answers = self.worker.borrow().take();
        for done in answers {
            self.handle(done);
        }
    }

    fn handle(self: &Rc<Self>, done: Done) {
        match done {
            Done::Read {
                key,
                purpose: ReadFor::Open { .. },
                result,
            } => {
                self.on_the_way.set(self.on_the_way.get().saturating_sub(1));
                match result {
                    Ok((note, look)) => self.open_window(note, look, true),
                    Err(error) => {
                        self.log(&format!("open_failed code={}", error.code()));
                        // Deleted or moved outside meanwhile: no longer on the desktop.
                        if error.code() == "not-found" && self.writable() {
                            self.submit(Job::Close { key });
                        }
                        self.check_quit();
                    }
                }
            }
            Done::OpenFailed {
                key,
                folder,
                look,
                code,
            } => {
                self.on_the_way.set(self.on_the_way.get().saturating_sub(1));
                self.log(&format!("open_failed code={code}"));
                // The window says so, as the Tauri app's does; closing it takes the note off the
                // desktop.
                let note = OpenedNote {
                    folder_key: key.scope.clone(),
                    path: folder.path.clone(),
                    id: key.id.clone(),
                    title: self.untitled().to_owned(),
                    text: String::new(),
                    version: String::new(),
                    color: look.color,
                    on_desktop: look.open,
                    on_top: look.on_top,
                    auto_titled: false,
                };
                self.open_window(note, look, false);
            }
            Done::Read {
                key,
                purpose: ReadFor::Reload,
                result,
            } => {
                if let Some(sticky) = self.sticky(&key) {
                    sticky.on_reload(result);
                }
            }
            Done::Read {
                key,
                purpose: ReadFor::Fresh,
                result,
            } => {
                if let Some(sticky) = self.sticky(&key) {
                    sticky.on_fresh(result);
                }
            }
            Done::Written { key, text, result } => {
                if let Some(sticky) = self.sticky(&key) {
                    sticky.on_written(text, result);
                }
            }
            Done::Renamed { key, title, result } => {
                if let Some(sticky) = self.sticky(&key) {
                    sticky.on_renamed(title, result);
                }
            }
            Done::Placed { result } => {
                if let Err(error) = result {
                    self.log(&format!("place_failed code={}", error.code()));
                }
            }
            Done::Closed { key, result } => {
                if let Some(sticky) = self.sticky(&key) {
                    sticky.on_closed(result);
                }
            }
            Done::Trashed { key, result } => {
                if let Some(sticky) = self.sticky(&key) {
                    sticky.on_trashed(result);
                }
            }
            Done::Created { result } => {
                self.on_the_way.set(self.on_the_way.get().saturating_sub(1));
                match result {
                    Ok((note, look)) => self.open_window(note, look, true),
                    Err(error) => {
                        self.log(&format!("create_failed code={}", error.code()));
                        self.check_quit();
                    }
                }
            }
            Done::Recolored { key, result } => {
                if let Err(error) = &result {
                    self.log(&format!("color_failed code={}", error.code()));
                }
                if let Some(sticky) = self.sticky(&key) {
                    sticky.on_recolored(result.ok());
                }
            }
            Done::OnTop { key, result } => {
                if let Err(error) = &result {
                    self.log(&format!("on_top_failed code={}", error.code()));
                }
                if let Some(sticky) = self.sticky(&key) {
                    sticky.on_topped(result.ok());
                }
            }
            Done::LineNumbers { result } => match result {
                Ok(settings) => {
                    self.log(&format!(
                        "line_numbers saved={}",
                        settings.sticky_line_numbers
                    ));
                    // The file as written now: a poll answered between the switch and this write
                    // may have brought the file's older state, and its own write is no outside
                    // change the next poll would report.
                    self.apply_settings(&settings);
                }
                Err(error) => self.log(&format!("settings_failed code={}", error.code())),
            },
            Done::Access(access) => {
                self.checking.set(false);
                let was = self.access.replace(access);
                if access == Access::Writable && was != Access::Writable {
                    self.log(&format!("access writable t_ms={}", self.now_ms()));
                    for sticky in self.stickies() {
                        sticky.became_writable();
                    }
                }
            }
            Done::Polled { scopes, settings } => {
                self.polling.set(false);
                if let Some(drive) = &self.drive {
                    drive.scopes_changed(&scopes);
                }
                for sticky in self.stickies() {
                    if scopes.contains(&sticky.key().scope) {
                        self.submit(Job::Read {
                            key: sticky.key().clone(),
                            purpose: ReadFor::Reload,
                        });
                    }
                }
                if let Some(settings) = settings {
                    self.apply_settings(&settings);
                }
            }
            Done::Barrier => {}
        }
    }

    /// Follows settings another program changed (the Tauri app's settings page): every window
    /// takes the new language, look, scheme, color names and line numbers in place, with its text,
    /// caret and pending save.
    fn apply_settings(&self, settings: &Settings) {
        let language = language_of(settings);
        let relabel = language != self.translator().language();
        self.translator.set(Translator::new(language));
        let look = settings.look != self.look.replace(settings.look);
        let scheme_before = self.scheme();
        self.theme.set(settings.theme);
        let scheme = self.scheme() != scheme_before;
        self.new_color.set(settings.new_note_color);
        let names = *self.color_names.borrow() != settings.color_names;
        *self.color_names.borrow_mut() = settings.color_names.clone();
        let numbers =
            settings.sticky_line_numbers != self.line_numbers.replace(settings.sticky_line_numbers);
        self.log(&format!(
            "settings language={language} look={:?} theme={:?} line_numbers={}",
            settings.look, settings.theme, settings.sticky_line_numbers
        ));
        for sticky in self.stickies() {
            if relabel || names {
                sticky.relabel();
            }
            if look {
                sticky.set_look(settings.look);
            }
            if scheme {
                sticky.set_scheme(self.scheme());
            }
            if numbers {
                sticky.set_line_numbers(settings.sticky_line_numbers);
            }
        }
    }

    fn drive_changed(&self) {
        for sticky in self.stickies() {
            sticky.drive_changed();
        }
    }

    fn poll(&self) {
        if !self.polling.replace(true) {
            self.submit(Job::Poll);
        }
    }

    /// A second start's arguments.
    fn forwarded(self: &Rc<Self>, args: Vec<String>) {
        let options = match crate::cli::parse(args) {
            Ok(options) => options,
            Err(error) => {
                self.log(&format!("forwarded_refused error={error}"));
                return;
            }
        };
        let request = Request {
            stickies: options.stickies,
            new_note: options.new_note,
        };
        let steps = plan_forward(&request, |k| self.sticky(k).is_some(), self.writable());
        for step in steps {
            match step {
                Forwarded::Focus(key) => {
                    if let Some(sticky) = self.sticky(&key) {
                        sticky.bring_to_front();
                    }
                }
                Forwarded::Open(key) => self.request_open(key, self.writable()),
                Forwarded::New => self.create_new(None),
                Forwarded::ShowAll => {
                    for sticky in self.stickies() {
                        sticky.bring_to_front();
                    }
                }
            }
        }
    }

    /// Sends every sticky note's unsaved text and pending place to the worker (Windows asks
    /// whether it may end the session).
    pub fn save_everything(&self) {
        if self.quitting.get() {
            return;
        }
        for sticky in self.stickies() {
            sticky.flush();
            sticky.flush_place();
        }
    }

    /// Saves everything and waits for it, at most `budget`: Windows ends the session, or the app
    /// ends with its notes on the desktop. Answers are handled here, so a write that hands over
    /// newer text starts the next one. A round that fails the same notes as the one before ends
    /// the wait (`drain_stalled`): a write that always fails would otherwise go out again at once
    /// until the budget is spent.
    pub fn drain(&self, budget: Duration) {
        let deadline = Instant::now() + budget;
        let mut failed_before: Vec<NoteKey> = Vec::new();
        loop {
            self.save_everything();
            if self.stickies().iter().all(|s| s.is_saved()) {
                break;
            }
            self.submit(Job::Barrier);
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    self.log("drain_timeout");
                    return;
                }
                match self.worker.borrow().wait(left) {
                    Some(Done::Barrier) => break,
                    Some(done) => {
                        // Answers for windows only; nothing new opens while the session ends.
                        self.handle_during_drain(done);
                    }
                    None => return,
                }
            }
            let stickies = self.stickies();
            let unsaved = stickies.iter().filter(|s| !s.is_saved()).count();
            let failed: Vec<NoteKey> = stickies
                .iter()
                .filter(|s| s.save_failed())
                .map(|s| s.key().clone())
                .collect();
            if drain_stalled(&failed_before, &failed, unsaved) {
                self.log(&format!("drain_stalled unsaved={unsaved}"));
                break;
            }
            failed_before = failed;
        }
        // The places and renames sent last.
        self.submit(Job::Barrier);
        let left = deadline.saturating_duration_since(Instant::now());
        while let Some(done) = self.worker.borrow().wait(left) {
            if matches!(done, Done::Barrier) {
                break;
            }
            self.handle_during_drain(done);
        }
    }

    fn handle_during_drain(&self, done: Done) {
        match done {
            Done::Written { key, text, result } => {
                if let Some(sticky) = self.sticky(&key) {
                    sticky.on_written(text, result);
                }
            }
            Done::Polled { .. } => self.polling.set(false),
            Done::Access(access) => {
                self.checking.set(false);
                // Taken now, it stays taken; the windows learn of it if the app goes on.
                if access == Access::Writable {
                    self.access.set(access);
                }
            }
            Done::Read {
                purpose: ReadFor::Open { .. },
                ..
            }
            | Done::Created { .. }
            | Done::OpenFailed { .. } => {
                self.on_the_way.set(self.on_the_way.get().saturating_sub(1));
            }
            _ => {}
        }
    }

    /// Lets the probe see the answers it waits for at once.
    pub fn pump_answers(self: &Rc<Self>) {
        self.take_answers();
    }

    /// The writer gate, for the developer probe.
    pub fn gate(&self) -> &AccessGate {
        &self.gate
    }
}
