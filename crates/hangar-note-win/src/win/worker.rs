//! The file worker: every call into the notes service that can block (a write waits up to 2 s for
//! a scope lock, a read or a poll touches the disk) runs on one thread of its own, in the order it
//! was asked for, and its result comes back to the UI thread as a posted message. All windows
//! live on that one UI thread (ADR 0007), so it never waits for a file.
//!
//! One thread for all jobs keeps them in order: a note's last save always lands before its close,
//! its place before it leaves the desktop. A job is a plain description ([`Job`]); the worker runs
//! it on the service and answers with a [`Done`], both `Send`, so no window state ever crosses to
//! the worker.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::SystemTime;

use hangar_note_core::access::{Access, AccessGate};
use hangar_note_core::meta::{Bounds, NoteColor, NoteLook};
use hangar_note_core::notes::NoteFolder;
use hangar_note_core::service::{Editor, NoteKey, NotesService, OpenedNote, ServiceError};
use hangar_note_core::settings::{Settings, SettingsError, SettingsStore};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted to the app's message window when results wait.
pub const WM_WORKER_DONE: u32 = WM_APP + 0x3c0;

/// Why a note is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadFor {
    /// To open its sticky note; `put_on_desktop` marks it as on the desktop first (a note named by
    /// `--sticky` that was not there yet).
    Open { put_on_desktop: bool },
    /// The file changed outside: to show it as it is now.
    Reload,
    /// The person chose "Discard and reload" after a conflict: the file as it is now, whatever
    /// the window holds.
    Fresh,
}

/// What the UI thread asks for.
#[derive(Debug)]
pub enum Job {
    Read {
        key: NoteKey,
        purpose: ReadFor,
    },
    /// A sticky note saves its note with the version it read (`expected`).
    Write {
        key: NoteKey,
        folder: NoteFolder,
        text: String,
        expected: Option<String>,
    },
    /// The title follows the first line.
    Rename {
        key: NoteKey,
        folder: NoteFolder,
        title: String,
    },
    /// The window's place in logical pixels.
    Place {
        key: NoteKey,
        bounds: Bounds,
    },
    /// The sticky note closed: off the desktop.
    Close {
        key: NoteKey,
    },
    /// A new note left empty: into the trash (which also takes it off the desktop).
    Trash {
        key: NoteKey,
        folder: NoteFolder,
    },
    /// A new empty note on the desktop in `folder`, at `place` when known.
    Create {
        folder: NoteFolder,
        base: String,
        color: NoteColor,
        place: Option<Bounds>,
    },
    /// The note's color, kept in `meta.json`.
    SetColor {
        key: NoteKey,
        folder: NoteFolder,
        color: NoteColor,
    },
    /// "Keep on top", kept in `meta.json`.
    SetOnTop {
        key: NoteKey,
        on_top: bool,
    },
    /// The line numbers of every sticky note, kept in `settings.json`.
    SetLineNumbers(bool),
    /// Whether the writer lock is free now (the other writer ended); takes it if so, and then puts
    /// the notes of the open windows (`open`) back on the desktop: the other writer may have
    /// taken them off, and a sticky note saves only while its note is there.
    CheckAccess {
        open: Vec<NoteKey>,
    },
    /// The scopes another program changed since the last look, and the settings if their file
    /// changed.
    Poll,
    /// Answers once every job before it is done.
    Barrier,
}

/// What the worker answers.
#[derive(Debug)]
pub enum Done {
    Read {
        key: NoteKey,
        purpose: ReadFor,
        result: Result<(OpenedNote, NoteLook), ServiceError>,
    },
    Written {
        key: NoteKey,
        text: String,
        result: Result<String, ServiceError>,
    },
    Renamed {
        key: NoteKey,
        title: String,
        result: Result<(), ServiceError>,
    },
    Placed {
        result: Result<(), ServiceError>,
    },
    Closed {
        key: NoteKey,
        result: Result<(), ServiceError>,
    },
    Trashed {
        key: NoteKey,
        result: Result<(), ServiceError>,
    },
    Created {
        result: Result<(OpenedNote, NoteLook), ServiceError>,
    },
    /// A note to open could not be read (not because it is gone): its window shows so.
    OpenFailed {
        key: NoteKey,
        folder: NoteFolder,
        look: NoteLook,
        code: &'static str,
    },
    Recolored {
        key: NoteKey,
        result: Result<NoteColor, ServiceError>,
    },
    OnTop {
        key: NoteKey,
        result: Result<bool, ServiceError>,
    },
    LineNumbers {
        result: Result<Settings, SettingsError>,
    },
    Access(Access),
    Polled {
        scopes: BTreeSet<String>,
        /// The settings as their file holds them now, when it changed since the last look.
        settings: Option<Settings>,
    },
    Barrier,
}

/// What the worker needs besides the notes: the writer gate to look at again and the settings
/// to keep and follow. A test worker runs without them.
#[derive(Default, Clone)]
pub struct Extras {
    pub gate: Option<Arc<AccessGate>>,
    pub settings: Option<Arc<SettingsStore>>,
}

/// What tells that a file changed: its modification time and length.
type Signature = Option<(SystemTime, u64)>;

fn signature(path: &Path) -> Signature {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// The worker thread's own state between jobs.
struct Context {
    service: Arc<NotesService>,
    extras: Extras,
    /// The settings file as last read.
    settings_seen: Signature,
}

/// The worker thread and the two channels to and from it.
pub struct Worker {
    jobs: Option<Sender<Job>>,
    done: Receiver<Done>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    /// Starts the worker; it posts [`WM_WORKER_DONE`] to `notify` after each answer.
    pub fn start(service: Arc<NotesService>, notify: HWND) -> std::io::Result<Worker> {
        Worker::start_with(service, Extras::default(), notify)
    }

    /// [`Worker::start`] with the gate and the settings of the app.
    pub fn start_with(
        service: Arc<NotesService>,
        extras: Extras,
        notify: HWND,
    ) -> std::io::Result<Worker> {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (outbox, done) = mpsc::channel::<Done>();
        // A window handle is a plain value; posting to it from another thread is what
        // PostMessageW is for.
        let target = notify.0 as isize;
        let settings_seen = extras
            .settings
            .as_ref()
            .and_then(|store| signature(store.path()));
        let mut context = Context {
            service,
            extras,
            settings_seen,
        };
        let thread = std::thread::Builder::new()
            .name("hangar-note-files".into())
            .spawn(move || {
                for job in inbox {
                    let answer = run(&mut context, job);
                    if outbox.send(answer).is_err() {
                        return;
                    }
                    let hwnd = HWND(target as *mut std::ffi::c_void);
                    // SAFETY: plain values; a window that is gone makes the call fail harmlessly.
                    let _ =
                        unsafe { PostMessageW(Some(hwnd), WM_WORKER_DONE, WPARAM(0), LPARAM(0)) };
                }
            })?;
        Ok(Worker {
            jobs: Some(jobs),
            done,
            thread: Some(thread),
        })
    }

    pub fn submit(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            // Fails only once the worker ended, at the very end of the app.
            let _ = jobs.send(job);
        }
    }

    /// The answers that arrived, without waiting.
    pub fn take(&self) -> Vec<Done> {
        self.done.try_iter().collect()
    }

    /// Waits up to `timeout` for the next answer (saving everything when Windows signs out).
    pub fn wait(&self, timeout: std::time::Duration) -> Option<Done> {
        self.done.recv_timeout(timeout).ok()
    }

    /// Lets the worker finish every job it has, then ends it.
    pub fn finish(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.finish();
    }
}

fn run(context: &mut Context, job: Job) -> Done {
    let service = context.service.clone();
    let service = service.as_ref();
    match job {
        Job::Read { key, purpose } => {
            let result = read(service, &key, purpose);
            if let (Err(error), ReadFor::Open { .. }) = (&result, purpose) {
                if error.code() != "not-found" {
                    if let Some(folder) = service.store().folder_for_key(&key.scope) {
                        let look = service.meta().get(&key.scope, &key.id);
                        return Done::OpenFailed {
                            key,
                            folder,
                            look,
                            code: error.code(),
                        };
                    }
                }
            }
            Done::Read {
                key,
                purpose,
                result,
            }
        }
        Job::Write {
            key,
            folder,
            text,
            expected,
        } => {
            let result =
                service.write(Editor::Sticky, &folder, &key.id, &text, expected.as_deref());
            Done::Written { key, text, result }
        }
        Job::Rename { key, folder, title } => {
            let result = service.rename(&folder, &key.id, &title, false);
            Done::Renamed { key, title, result }
        }
        Job::Place { key, bounds } => {
            let result = service
                .meta()
                .update(&key.scope, &key.id, |look| look.bounds = Some(bounds))
                .map(drop)
                .map_err(ServiceError::from);
            Done::Placed { result }
        }
        Job::Close { key } => {
            let result = service.set_open(&key, false).map(drop);
            Done::Closed { key, result }
        }
        Job::Trash { key, folder } => {
            let result = service.delete(&folder, &key.id);
            Done::Trashed { key, result }
        }
        Job::Create {
            folder,
            base,
            color,
            place,
        } => {
            let result = service.create_untitled_on_desktop(&folder, &base, color, |look| {
                if place.is_some() {
                    look.bounds = place;
                }
            });
            Done::Created { result }
        }
        Job::SetColor { key, folder, color } => {
            let result = service.set_color(&folder, &key.id, color).map(|l| l.color);
            Done::Recolored { key, result }
        }
        Job::SetOnTop { key, on_top } => {
            let result = service
                .meta()
                .update(&key.scope, &key.id, |look| look.on_top = on_top)
                .map(|look| look.on_top)
                .map_err(ServiceError::from);
            Done::OnTop { key, result }
        }
        Job::SetLineNumbers(on) => {
            let result = match &context.extras.settings {
                Some(store) => {
                    // Over the file as it is now: another program may have changed it.
                    store.reload();
                    let saved = store.set_sticky_line_numbers(on);
                    context.settings_seen = signature(store.path());
                    saved
                }
                None => Ok(Settings {
                    sticky_line_numbers: on,
                    ..Settings::default()
                }),
            };
            Done::LineNumbers { result }
        }
        Job::CheckAccess { open } => {
            let access = match &context.extras.gate {
                Some(gate) => {
                    let access = gate.refresh();
                    if access == Access::Writable {
                        // `meta.json` as the other writer left it, written from now on.
                        service.meta().allow_writes();
                        put_on_desktop(service, &open);
                    }
                    access
                }
                None => Access::Writable,
            };
            Done::Access(access)
        }
        Job::Poll => {
            let scopes = service.outside_changes();
            let settings = context.extras.settings.as_ref().and_then(|store| {
                let now = signature(store.path());
                (now != context.settings_seen).then(|| {
                    context.settings_seen = now;
                    store.reload()
                })
            });
            Done::Polled { scopes, settings }
        }
        Job::Barrier => Done::Barrier,
    }
}

/// Puts the notes of `keys` on the desktop where they are not, each only while its note exists,
/// so a note gone meanwhile gets no entry. A failure leaves that window as it is: its next save
/// says why (`not-open`) and the person can close it.
fn put_on_desktop(service: &NotesService, keys: &[NoteKey]) {
    for key in keys {
        if service.meta().get(&key.scope, &key.id).open {
            continue;
        }
        let exists = service
            .store()
            .folder_for_key(&key.scope)
            .is_some_and(|folder| service.store().title(&folder, &key.id).is_ok());
        if exists {
            let _ = service.set_open(key, true);
        }
    }
}

/// The note of `key` with its look; for an open, put on the desktop first where asked.
fn read(
    service: &NotesService,
    key: &NoteKey,
    purpose: ReadFor,
) -> Result<(OpenedNote, NoteLook), ServiceError> {
    let folder = service
        .store()
        .folder_for_key(&key.scope)
        .ok_or(hangar_note_core::notes::NotesError::UnknownNote)?;
    // `Reload` and `Fresh` read the note as it is; only an open may put it on the desktop.
    if let ReadFor::Open {
        put_on_desktop: true,
    } = purpose
    {
        // Only a note that exists goes onto the desktop.
        service.store().title(&folder, &key.id)?;
        service.set_open(key, true)?;
    }
    let note = service.open_note(&folder, &key.id)?;
    Ok((note, service.meta().get(&key.scope, &key.id)))
}

// `win` is Windows-only already (`lib.rs`); the attribute says so here too.
#[cfg(test)]
#[cfg(windows)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::Duration;

    use hangar_note_core::meta::{MetaStore, MetaWrites};
    use hangar_note_core::notes::{NotesStore, READ_ONLY_CODE};

    use super::*;

    /// How long a test waits for one answer; the jobs take milliseconds.
    const ANSWER: Duration = Duration::from_secs(10);

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// A fresh folder under `<repo>/tests/.tmp/`, never in the system temp folder, removed again
    /// on drop.
    struct TestDir(PathBuf);

    impl TestDir {
        fn new(name: &str) -> TestDir {
            let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
            let repo = manifest.ancestors().nth(2).unwrap_or(manifest);
            let dir = repo.join("tests").join(".tmp").join(format!(
                "worker-{name}-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TestDir(dir)
        }

        fn meta_path(&self) -> PathBuf {
            self.0.join("meta.json")
        }

        /// The notes of this folder, writable or read-only as the access gate would set it.
        fn service(&self, writable: bool) -> Arc<NotesService> {
            let store = NotesStore::new(&self.0, Arc::new(AtomicBool::new(writable)));
            let writes = if writable {
                MetaWrites::Allowed
            } else {
                // The native app writes nothing while read-only (ADR 0009).
                MetaWrites::Refused
            };
            Arc::new(NotesService::new(
                store,
                MetaStore::open(&self.meta_path(), writes),
            ))
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A worker without a window to tell: with a null handle `PostMessageW` posts to the calling
    /// thread's own queue, which is the worker's and is never read, so the notice goes nowhere and
    /// the test takes the answers straight from the channel (`wait`, `take`).
    fn worker(service: &Arc<NotesService>) -> Worker {
        Worker::start(service.clone(), HWND::default()).unwrap()
    }

    /// A new empty note on the desktop in General, as `Job::Create` makes it.
    fn note_on_desktop(service: &NotesService) -> (NoteKey, OpenedNote) {
        let (note, look) = service
            .create_untitled_on_desktop(&NoteFolder::general(), "Note", NoteColor::Lemon, |_| {})
            .unwrap();
        assert!(look.open);
        let key = NoteKey {
            scope: note.folder_key.clone(),
            id: note.id.clone(),
        };
        (key, note)
    }

    fn next(worker: &Worker) -> Done {
        worker.wait(ANSWER).expect("an answer within the time")
    }

    #[test]
    fn write_rename_and_close_answer_in_order_and_take_the_note_off_the_desktop() {
        let dir = TestDir::new("order");
        let service = dir.service(true);
        let (key, note) = note_on_desktop(&service);
        let general = NoteFolder::general();
        let mut worker = worker(&service);
        let text = "Grüße aus Köln\n- [ ] Brot";
        worker.submit(Job::Write {
            key: key.clone(),
            folder: general.clone(),
            text: text.to_owned(),
            expected: Some(note.version.clone()),
        });
        worker.submit(Job::Rename {
            key: key.clone(),
            folder: general.clone(),
            title: "Grüße aus Köln".to_owned(),
        });
        worker.submit(Job::Close { key: key.clone() });

        match next(&worker) {
            Done::Written {
                key: k,
                text: t,
                result,
            } => {
                assert_eq!(k, key);
                assert_eq!(t, text);
                let version = result.unwrap();
                assert_ne!(version, note.version, "a write gives a new version");
            }
            other => panic!("first answer should be Written, got {other:?}"),
        }
        match next(&worker) {
            Done::Renamed {
                key: k,
                title,
                result,
            } => {
                assert_eq!(k, key);
                assert_eq!(title, "Grüße aus Köln");
                result.unwrap();
            }
            other => panic!("second answer should be Renamed, got {other:?}"),
        }
        match next(&worker) {
            Done::Closed { key: k, result } => {
                assert_eq!(k, key);
                result.unwrap();
            }
            other => panic!("third answer should be Closed, got {other:?}"),
        }
        worker.finish();
        assert!(worker.take().is_empty(), "no answer beyond the three");

        assert!(!service.meta().get(&key.scope, &key.id).open);
        // On disk too, as the next start reads it.
        let again = MetaStore::open(&dir.meta_path(), MetaWrites::Refused);
        assert!(!again.get(&key.scope, &key.id).open);
        assert!(again.open_notes().is_empty());
        assert_eq!(service.store().read_note(&general, &key.id).unwrap(), text);
        assert_eq!(
            service.store().title(&general, &key.id).unwrap(),
            "Grüße aus Köln"
        );
    }

    #[test]
    fn a_read_only_store_refuses_write_rename_and_trash() {
        let dir = TestDir::new("read-only");
        let general = NoteFolder::general();
        let (key, note) = {
            let writer = dir.service(true);
            let (key, note) = note_on_desktop(&writer);
            writer
                .write(
                    Editor::Sticky,
                    &general,
                    &key.id,
                    "Kept text",
                    Some(&note.version),
                )
                .unwrap();
            let note = writer.open_note(&general, &key.id).unwrap();
            (key, note)
        };
        let meta_before = std::fs::read(dir.meta_path()).unwrap();
        let service = dir.service(false);
        let mut worker = worker(&service);
        worker.submit(Job::Write {
            key: key.clone(),
            folder: general.clone(),
            text: "Changed".to_owned(),
            expected: Some(note.version.clone()),
        });
        worker.submit(Job::Rename {
            key: key.clone(),
            folder: general.clone(),
            title: "Renamed".to_owned(),
        });
        worker.submit(Job::Trash {
            key: key.clone(),
            folder: general.clone(),
        });

        match next(&worker) {
            Done::Written { result, .. } => {
                assert_eq!(result.unwrap_err().code(), READ_ONLY_CODE);
            }
            other => panic!("expected Written, got {other:?}"),
        }
        match next(&worker) {
            Done::Renamed { result, .. } => {
                assert_eq!(result.unwrap_err().code(), READ_ONLY_CODE);
            }
            other => panic!("expected Renamed, got {other:?}"),
        }
        match next(&worker) {
            Done::Trashed { result, .. } => {
                assert_eq!(result.unwrap_err().code(), READ_ONLY_CODE);
            }
            other => panic!("expected Trashed, got {other:?}"),
        }
        worker.finish();

        // Nothing changed: text, title, still listed, not in the trash, meta untouched.
        assert_eq!(
            service.store().read_note(&general, &key.id).unwrap(),
            "Kept text"
        );
        assert_eq!(
            service.store().title(&general, &key.id).unwrap(),
            note.title
        );
        assert!(service
            .list_notes(&general)
            .unwrap()
            .iter()
            .any(|n| n.id == key.id));
        assert!(service.list_trash(&general).unwrap().is_empty());
        assert_eq!(std::fs::read(dir.meta_path()).unwrap(), meta_before);
        assert!(service.meta().get(&key.scope, &key.id).open);
    }

    #[test]
    fn color_and_on_top_go_into_meta_json_and_a_read_only_store_refuses_them() {
        let dir = TestDir::new("look");
        let service = dir.service(true);
        let (key, _) = note_on_desktop(&service);
        let mut worker = worker(&service);
        worker.submit(Job::SetColor {
            key: key.clone(),
            folder: NoteFolder::general(),
            color: NoteColor::Sky,
        });
        worker.submit(Job::SetOnTop {
            key: key.clone(),
            on_top: true,
        });
        match next(&worker) {
            Done::Recolored { result, .. } => assert_eq!(result.unwrap(), NoteColor::Sky),
            other => panic!("expected Recolored, got {other:?}"),
        }
        match next(&worker) {
            Done::OnTop { result, .. } => assert!(result.unwrap()),
            other => panic!("expected OnTop, got {other:?}"),
        }
        worker.finish();
        let again = MetaStore::open(&dir.meta_path(), MetaWrites::Refused).get(&key.scope, &key.id);
        assert_eq!((again.color, again.on_top), (NoteColor::Sky, true));

        let before = std::fs::read(dir.meta_path()).unwrap();
        let read_only = dir.service(false);
        let mut worker = super::Worker::start(read_only.clone(), HWND::default()).unwrap();
        worker.submit(Job::SetColor {
            key: key.clone(),
            folder: NoteFolder::general(),
            color: NoteColor::Rose,
        });
        worker.submit(Job::SetOnTop {
            key: key.clone(),
            on_top: false,
        });
        match next(&worker) {
            Done::Recolored { result, .. } => {
                assert_eq!(result.unwrap_err().code(), READ_ONLY_CODE)
            }
            other => panic!("expected Recolored, got {other:?}"),
        }
        match next(&worker) {
            Done::OnTop { result, .. } => assert_eq!(result.unwrap_err().code(), READ_ONLY_CODE),
            other => panic!("expected OnTop, got {other:?}"),
        }
        worker.finish();
        assert_eq!(std::fs::read(dir.meta_path()).unwrap(), before);
    }

    #[test]
    fn the_line_numbers_go_into_settings_json_and_the_poll_follows_the_file() {
        let dir = TestDir::new("settings");
        let service = dir.service(true);
        let store = Arc::new(SettingsStore::open(&dir.0));
        let extras = Extras {
            gate: None,
            settings: Some(store.clone()),
        };
        let mut worker = Worker::start_with(service, extras, HWND::default()).unwrap();
        worker.submit(Job::Poll);
        match next(&worker) {
            Done::Polled { settings, .. } => assert_eq!(settings, None),
            other => panic!("expected Polled, got {other:?}"),
        }
        worker.submit(Job::SetLineNumbers(true));
        match next(&worker) {
            Done::LineNumbers { result } => assert!(result.unwrap().sticky_line_numbers),
            other => panic!("expected LineNumbers, got {other:?}"),
        }
        let raw = std::fs::read_to_string(store.path()).unwrap();
        assert!(raw.contains("\"stickyLineNumbers\": true"), "{raw}");
        // Its own write is no outside change.
        worker.submit(Job::Poll);
        match next(&worker) {
            Done::Polled { settings, .. } => assert_eq!(settings, None),
            other => panic!("expected Polled, got {other:?}"),
        }
        // Another program changes the look; the next poll brings it, line numbers kept.
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(
            store.path(),
            r#"{"version":1,"look":"paper","theme":"dark","stickyLineNumbers":true,"padding":"to change the length"}"#,
        )
        .unwrap();
        worker.submit(Job::Poll);
        match next(&worker) {
            Done::Polled { settings, .. } => {
                let settings = settings.expect("the changed settings");
                assert_eq!(settings.look, hangar_note_core::settings::Look::Paper);
                assert!(settings.sticky_line_numbers);
            }
            other => panic!("expected Polled, got {other:?}"),
        }
        worker.finish();
    }

    /// While another writer holds the lock, a look changes nothing and `meta.json` stays refused;
    /// once the lock is free, the worker takes it, reads `meta.json` as the other writer left it
    /// and writes from then on.
    #[test]
    fn the_access_check_takes_a_free_lock_and_reads_meta_json_anew() {
        use hangar_note_core::access::{take_writer_lock, NotesRoot, ReadOnlyReason, RootKind};
        use hangar_note_core::meta::WhileReadOnly;

        let dir = TestDir::new("access");
        let root = NotesRoot {
            path: dir.0.join("notes"),
            kind: RootKind::Development,
        };
        let other = take_writer_lock(&root.path).unwrap();
        let (gate, service) =
            hangar_note_core::open_notes_with(&root, &dir.0, WhileReadOnly::WriteNothing);
        assert_eq!(
            gate.current(),
            Access::ReadOnly(ReadOnlyReason::OtherWriter)
        );
        let meta_path = service.meta().path().to_path_buf();
        let service = Arc::new(service);
        // Held here as the app holds it: the lock lives as long as the gate.
        let gate = Arc::new(gate);
        let extras = Extras {
            gate: Some(gate.clone()),
            settings: None,
        };
        let mut worker = Worker::start_with(service.clone(), extras, HWND::default()).unwrap();
        const ID: &str = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
        // The other writer changes `meta.json` after the read-only app read it.
        MetaStore::open(&meta_path, MetaWrites::Allowed)
            .update("general", ID, |look| look.color = NoteColor::Sky)
            .unwrap();
        worker.submit(Job::CheckAccess { open: Vec::new() });
        match next(&worker) {
            Done::Access(access) => {
                assert_eq!(access, Access::ReadOnly(ReadOnlyReason::OtherWriter))
            }
            other => panic!("expected Access, got {other:?}"),
        }
        assert_eq!(service.meta().writes(), MetaWrites::Refused);
        assert_eq!(service.meta().get("general", ID).color, NoteColor::Lemon);

        drop(other);
        worker.submit(Job::CheckAccess { open: Vec::new() });
        match next(&worker) {
            Done::Access(access) => assert_eq!(access, Access::Writable),
            other => panic!("expected Access, got {other:?}"),
        }
        assert_eq!(service.meta().writes(), MetaWrites::Allowed);
        // What the other writer left is kept, and the next change is written over it.
        assert_eq!(service.meta().get("general", ID).color, NoteColor::Sky);
        worker.submit(Job::SetOnTop {
            key: NoteKey {
                scope: "general".into(),
                id: ID.into(),
            },
            on_top: true,
        });
        match next(&worker) {
            Done::OnTop { result, .. } => assert!(result.unwrap()),
            other => panic!("expected OnTop, got {other:?}"),
        }
        worker.finish();
        let again = MetaStore::open(&meta_path, MetaWrites::Refused).get("general", ID);
        assert_eq!((again.color, again.on_top), (NoteColor::Sky, true));
        // The lock is this app's now: another writer is refused.
        assert!(take_writer_lock(&root.path).is_err());
    }

    /// The other writer took a note off the desktop while this app showed it read only. Once the
    /// lock is this app's, the access check puts the open windows' notes back on the desktop, so
    /// their typing saves instead of failing with `not-open`; a note gone meanwhile gets no entry.
    #[test]
    fn the_access_check_puts_the_open_windows_back_on_the_desktop() {
        use hangar_note_core::access::{take_writer_lock, NotesRoot, RootKind};
        use hangar_note_core::meta::WhileReadOnly;
        use hangar_note_core::service::NOT_OPEN_CODE;

        let dir = TestDir::new("access-open");
        let root = NotesRoot {
            path: dir.0.join("notes"),
            kind: RootKind::Development,
        };
        let general = NoteFolder::general();
        let key = {
            let (_gate, writer) =
                hangar_note_core::open_notes_with(&root, &dir.0, WhileReadOnly::WriteNothing);
            let (key, _) = note_on_desktop(&writer);
            key
        };
        let other = take_writer_lock(&root.path).unwrap();
        let (gate, service) =
            hangar_note_core::open_notes_with(&root, &dir.0, WhileReadOnly::WriteNothing);
        let meta_path = service.meta().path().to_path_buf();
        // The other writer takes the note off the desktop after the read-only app read it.
        MetaStore::open(&meta_path, MetaWrites::Allowed)
            .update(&key.scope, &key.id, |look| look.open = false)
            .unwrap();
        drop(other);
        let gone = NoteKey {
            scope: "general".into(),
            id: "0b7f6a0e-3c1d-4c5e-9a8b-1f2e3d4c5b6a".into(),
        };
        let service = Arc::new(service);
        let extras = Extras {
            gate: Some(Arc::new(gate)),
            settings: None,
        };
        let mut worker = Worker::start_with(service.clone(), extras, HWND::default()).unwrap();
        worker.submit(Job::CheckAccess {
            open: vec![key.clone(), gone.clone()],
        });
        match next(&worker) {
            Done::Access(access) => assert_eq!(access, Access::Writable),
            other => panic!("expected Access, got {other:?}"),
        }
        worker.submit(Job::Write {
            key: key.clone(),
            folder: general.clone(),
            text: "Typed once writable".to_owned(),
            expected: None,
        });
        match next(&worker) {
            Done::Written { result, .. } => {
                let saved = result.map_err(|e| e.code());
                assert_ne!(saved, Err(NOT_OPEN_CODE));
                assert!(saved.is_ok(), "{saved:?}");
            }
            other => panic!("expected Written, got {other:?}"),
        }
        worker.finish();
        assert_eq!(
            service.store().read_note(&general, &key.id).unwrap(),
            "Typed once writable"
        );
        let again = MetaStore::open(&meta_path, MetaWrites::Refused);
        assert!(again.get(&key.scope, &key.id).open);
        assert!(!again.get(&gone.scope, &gone.id).open);
        assert_eq!(again.open_notes().len(), 1);
    }

    /// A note on the desktop whose file the store cannot read (not UTF-8, or above the size
    /// limit) opens as a window that says so: `OpenFailed` with its folder, its look and the
    /// fixed code, never `not-found`. A reload of the same file stays a plain failed `Read`, and
    /// a note that is gone stays `not-found`, which the app takes off the desktop instead.
    #[test]
    fn an_unreadable_note_answers_open_failed_with_its_code_and_look() {
        use hangar_note_core::notes::MAX_NOTE_BYTES;

        let dir = TestDir::new("open-failed");
        let service = dir.service(true);
        let general = NoteFolder::general();
        let (not_text, _) = note_on_desktop(&service);
        let (too_large, _) = note_on_desktop(&service);
        service
            .meta()
            .update(&not_text.scope, &not_text.id, |look| {
                look.color = NoteColor::Sky;
                look.on_top = true;
            })
            .unwrap();
        // Written from outside the store, as another program would leave them.
        let path = service.store().note_path(&general, &not_text.id).unwrap();
        std::fs::write(&path, [b'o', b'k', b' ', 0xff, 0xfe, b'\n']).unwrap();
        let path = service.store().note_path(&general, &too_large.id).unwrap();
        std::fs::write(&path, "x".repeat(MAX_NOTE_BYTES + 1)).unwrap();
        let gone = NoteKey {
            scope: "general".into(),
            id: "0b7f6a0e-3c1d-4c5e-9a8b-1f2e3d4c5b6a".into(),
        };

        let mut worker = worker(&service);
        for key in [&not_text, &too_large, &gone] {
            worker.submit(Job::Read {
                key: key.clone(),
                purpose: ReadFor::Open {
                    put_on_desktop: false,
                },
            });
        }
        worker.submit(Job::Read {
            key: not_text.clone(),
            purpose: ReadFor::Reload,
        });

        for (expected, code) in [(&not_text, "invalid"), (&too_large, "too-large")] {
            match next(&worker) {
                Done::OpenFailed {
                    key,
                    folder,
                    look,
                    code: got,
                } => {
                    assert_eq!(&key, expected);
                    assert_eq!(folder, general);
                    assert_eq!(got, code);
                    assert!(look.open, "still on the desktop until its window closes");
                    let kept = service.meta().get(&expected.scope, &expected.id);
                    assert_eq!((look.color, look.on_top), (kept.color, kept.on_top));
                }
                other => panic!("expected OpenFailed ({code}), got {other:?}"),
            }
        }
        match next(&worker) {
            Done::Read {
                key,
                purpose: ReadFor::Open { .. },
                result,
            } => {
                assert_eq!(key, gone);
                assert_eq!(result.unwrap_err().code(), "not-found");
            }
            other => panic!("a gone note should stay a failed Read, got {other:?}"),
        }
        match next(&worker) {
            Done::Read {
                purpose: ReadFor::Reload,
                result,
                ..
            } => assert_eq!(result.unwrap_err().code(), "invalid"),
            other => panic!("a reload should stay a failed Read, got {other:?}"),
        }
        worker.finish();
        // The look of the first one came through as kept: Sky and on top.
        let look = service.meta().get(&not_text.scope, &not_text.id);
        assert_eq!((look.color, look.on_top), (NoteColor::Sky, true));
        // Nothing was repaired or set aside: the files are as they were left.
        let path = service.store().note_path(&general, &not_text.id).unwrap();
        assert_eq!(
            std::fs::read(path).unwrap(),
            [b'o', b'k', b' ', 0xff, 0xfe, b'\n']
        );
    }

    #[test]
    fn finish_runs_every_waiting_job_before_the_worker_ends() {
        const WRITES: usize = 25;
        let dir = TestDir::new("finish");
        let service = dir.service(true);
        let (key, _) = note_on_desktop(&service);
        let general = NoteFolder::general();
        let mut worker = worker(&service);
        for n in 1..=WRITES {
            worker.submit(Job::Write {
                key: key.clone(),
                folder: general.clone(),
                text: format!("Version {n}"),
                expected: None,
            });
        }
        worker.submit(Job::Close { key: key.clone() });
        worker.submit(Job::Barrier);
        // At once, without waiting for a single answer.
        worker.finish();

        let answers = worker.take();
        assert_eq!(answers.len(), WRITES + 2, "{answers:?}");
        for (n, done) in answers.iter().take(WRITES).enumerate() {
            match done {
                Done::Written { text, result, .. } => {
                    assert_eq!(text, &format!("Version {}", n + 1));
                    assert!(result.is_ok(), "{result:?}");
                }
                other => panic!("expected Written, got {other:?}"),
            }
        }
        assert!(matches!(
            answers[WRITES],
            Done::Closed { result: Ok(()), .. }
        ));
        assert!(matches!(answers[WRITES + 1], Done::Barrier));
        assert_eq!(
            service.store().read_note(&general, &key.id).unwrap(),
            format!("Version {WRITES}")
        );
        assert!(!service.meta().get(&key.scope, &key.id).open);

        // An ended worker takes no more jobs and answers nothing; a second finish is harmless.
        worker.submit(Job::Barrier);
        worker.finish();
        assert!(worker.take().is_empty());
        assert!(worker.wait(Duration::from_millis(50)).is_none());
    }
}
