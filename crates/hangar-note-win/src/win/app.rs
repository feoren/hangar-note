//! The native app of milestone M1b: the notes folder through the core, its sticky notes on one UI
//! thread, the file worker, the poll for changes made outside, a second start's requests, and the
//! end of the app with its last sticky note (until the tray of M2 keeps it running).
//!
//! The app owns the sticky notes; each one holds the app only weakly. A message-only window of
//! its own receives the worker's answers ([`WM_WORKER_DONE`]) and carries the app's timers.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hangar_note_core::access::{Access, RootKind};
use hangar_note_core::bounds;
use hangar_note_core::i18n::{resolve_language, text, Key, Language, Translator};
use hangar_note_core::meta::{NoteColor, NoteLook, WhileReadOnly};
use hangar_note_core::notes::NoteFolder;
use hangar_note_core::service::{NoteKey, NotesService, OpenedNote};
use hangar_note_core::settings::{Look, SettingsStore, Theme};
use hangar_note_core::ui::colors::Scheme;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_TIMER,
};

use super::instance;
use super::monitors::monitors;
use super::sticky::{self, Sticky};
use super::system;
use super::window::{self, Window, WindowClass, WindowHandler, WindowSpec};
use super::worker::{Done, Job, ReadFor, Worker, WM_WORKER_DONE};
use crate::cli::Options;
use crate::demo::{Log, Ole};
use crate::launch::{plan_forward, plan_start, root_policy, should_quit, Forwarded, Request};
use crate::sticky_view::areas;

const MESSAGE_CLASS: &str = "com.feoren.hangar-note.win.app";
const POLL_TIMER: usize = 1;
const EXIT_TIMER: usize = 2;
const TICK_TIMER: usize = 3;
/// How often a developer probe looks at the windows.
pub const TICK_MS: u32 = 50;

/// What a developer probe runs on every tick of the app.
pub type Ticker = Rc<dyn Fn(&Rc<App>)>;

pub struct App {
    service: Arc<NotesService>,
    access: Access,
    root_kind: RootKind,
    translator: Translator,
    untitled_bases: Vec<&'static str>,
    look: Look,
    theme: Theme,
    new_color: NoteColor,
    background: bool,
    log: Log,
    started: Instant,
    class: WindowClass,
    worker: RefCell<Worker>,
    stickies: RefCell<Vec<Rc<Sticky>>>,
    /// Sticky notes being read or created on the worker.
    on_the_way: Cell<usize>,
    polling: Cell<bool>,
    /// Set once the app ends: windows that go then neither save nor end the app again.
    quitting: Cell<bool>,
    exit_code: Cell<i32>,
    ticker: RefCell<Option<Ticker>>,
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
            WM_TIMER => {
                match wparam.0 {
                    POLL_TIMER => app.poll(),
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
        let access = gate.current();
        // A development root keeps its settings beside its notes, so a check never reads or
        // changes the person's own settings.
        let settings = SettingsStore::open(&data_dir).get();
        let language = resolve_language(
            settings.language.as_deref(),
            system::ui_language_tag().as_deref(),
        );
        let translator = Translator::new(language);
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
        let worker = Worker::start(service.clone(), message_window.hwnd())?;
        let app = Rc::new(App {
            service: service.clone(),
            access,
            root_kind: root.kind,
            translator,
            untitled_bases,
            look: settings.look,
            theme: settings.theme,
            new_color: settings.new_note_color,
            background: options.background || options.isolated(),
            log,
            started: Instant::now(),
            class: sticky::register()?,
            worker: RefCell::new(worker),
            stickies: RefCell::new(Vec::new()),
            on_the_way: Cell::new(0),
            polling: Cell::new(false),
            quitting: Cell::new(false),
            exit_code: Cell::new(0),
            ticker: RefCell::new(ticker),
        });
        *port.0.borrow_mut() = Rc::downgrade(&app);
        app.log(&format!(
            "start root={:?} access={:?} language={} scheme={:?} look={:?}",
            app.root_kind,
            app.access,
            language,
            app.scheme(),
            app.look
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
        self.access
    }

    pub fn writable(&self) -> bool {
        self.access == Access::Writable
    }

    pub fn translator(&self) -> Translator {
        self.translator
    }

    /// "Note" in the person's language, the base of a new note's title.
    pub fn untitled(&self) -> &'static str {
        self.translator.t(Key::NotesUntitled)
    }

    pub fn untitled_bases(&self) -> &[&'static str] {
        &self.untitled_bases
    }

    pub fn look(&self) -> Look {
        self.look
    }

    pub fn scheme(&self) -> Scheme {
        sticky::scheme_for(self.theme)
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
            color: self.new_color,
            place,
        });
    }

    fn open_window(self: &Rc<Self>, note: OpenedNote, look: NoteLook) {
        let key = NoteKey {
            scope: note.folder_key.clone(),
            id: note.id.clone(),
        };
        if let Some(open) = self.sticky(&key) {
            open.bring_to_front();
            return;
        }
        let index = self.stickies.borrow().len();
        match Sticky::open(self, &self.class, note, look, index) {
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
                    Ok((note, look)) => self.open_window(note, look),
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
            Done::Read {
                key,
                purpose: ReadFor::Reload,
                result,
            } => {
                if let Some(sticky) = self.sticky(&key) {
                    sticky.on_reload(result);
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
                    Ok((note, look)) => self.open_window(note, look),
                    Err(error) => {
                        self.log(&format!("create_failed code={}", error.code()));
                        self.check_quit();
                    }
                }
            }
            Done::Polled { scopes } => {
                self.polling.set(false);
                for sticky in self.stickies() {
                    if scopes.contains(&sticky.key().scope) {
                        self.submit(Job::Read {
                            key: sticky.key().clone(),
                            purpose: ReadFor::Reload,
                        });
                    }
                }
            }
            Done::Barrier => {}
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
    /// newer text starts the next one.
    pub fn drain(&self, budget: Duration) {
        let deadline = Instant::now() + budget;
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
            Done::Read {
                purpose: ReadFor::Open { .. },
                ..
            }
            | Done::Created { .. } => {
                self.on_the_way.set(self.on_the_way.get().saturating_sub(1));
            }
            _ => {}
        }
    }

    /// Lets the probe see the answers it waits for at once.
    pub fn pump_answers(self: &Rc<Self>) {
        self.take_answers();
    }
}
