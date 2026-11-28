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
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;

use hangar_note_core::meta::{Bounds, NoteColor, NoteLook};
use hangar_note_core::notes::NoteFolder;
use hangar_note_core::service::{Editor, NoteKey, NotesService, OpenedNote, ServiceError};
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
    /// The scopes another program changed since the last look.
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
    Polled {
        scopes: BTreeSet<String>,
    },
    Barrier,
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
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (outbox, done) = mpsc::channel::<Done>();
        // A window handle is a plain value; posting to it from another thread is what
        // PostMessageW is for.
        let target = notify.0 as isize;
        let thread = std::thread::Builder::new()
            .name("hangar-note-files".into())
            .spawn(move || {
                for job in inbox {
                    let answer = run(&service, job);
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

fn run(service: &NotesService, job: Job) -> Done {
    match job {
        Job::Read { key, purpose } => {
            let result = read(service, &key, purpose);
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
        Job::Poll => Done::Polled {
            scopes: service.outside_changes(),
        },
        Job::Barrier => Done::Barrier,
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
