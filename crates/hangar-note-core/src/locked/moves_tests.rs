use std::cell::RefCell;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use hangar_team_crypto::notes::{KeyRing, VaultId};
use hangar_team_crypto::OsEntropy;

use super::away::LockedAway;
use super::moves::*;
use super::steps::with_hook;
use super::tests::{confirm, slot, snapshot};
use super::{LockedError, LockedNote, LockedStore};
use crate::categories::{CategoryStore, CATEGORIES_FILE};
use crate::color::NoteColor;
use crate::history::{HistoryStore, HISTORY_DIR};
use crate::meta::{MetaStore, MetaWrites, META_FILE};
use crate::notes::{NoteFolder, NotesStore};
use crate::reminders::{self, StateStore, STATE_FILE};
use crate::service::{Editor, NoteKey, NotesService};
use crate::sets::{SetNote, SetStore, SETS_FILE};
use crate::test_support::{own_stores, TempDir};
use crate::thumbs::{ThumbStore, THUMBS_DIR};

const TITLE: &str = "Marker-Title-7f3a";
const FILE: &str = "Marker-Title-7f3a.md";
const TEXT: &str = "marker-body-91c4\n\n- [ ] marker-body call @2026-01-02\n";
const COLOR: NoteColor = NoteColor::Own([1, 2, 3]);

#[derive(Default)]
struct AppPlaces {
    refuse: AtomicBool,
    asked: AtomicUsize,
    titles: std::sync::Mutex<Vec<String>>,
}

impl Places for AppPlaces {
    fn forget(&self, _note: &NoteKey, _reminders: &[String]) -> std::io::Result<()> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.refuse.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("refused"));
        }
        Ok(())
    }

    fn forget_title(&self, title: &str) -> std::io::Result<()> {
        self.titles.lock().unwrap().push(title.to_owned());
        Ok(())
    }
}

/// One running program: every store opened anew, as after a start.
struct App {
    service: NotesService,
    locked: LockedStore,
    sets: SetStore,
    reminders: StateStore,
    places: AppPlaces,
    data: PathBuf,
}

impl App {
    fn open(dir: &Path) -> Self {
        let (notes, data) = (dir.join("notes"), dir.join("data"));
        fs::create_dir_all(&notes).unwrap();
        fs::create_dir_all(&data).unwrap();
        let writes = MetaWrites::Allowed;
        let writable = Arc::new(AtomicBool::new(true));
        let (marks, templates) = own_stores(&data);
        let service = NotesService::new(
            NotesStore::new(&notes, writable.clone()),
            MetaStore::open(&data.join(META_FILE), writes),
            CategoryStore::open(&data.join(CATEGORIES_FILE), writes),
            marks,
            templates,
        )
        .with_history(HistoryStore::open(&data.join(HISTORY_DIR)))
        .with_thumbnails(ThumbStore::new(data.join(THUMBS_DIR)));
        let locked = LockedStore::new(&notes, &data, writable)
            .with_history(service.history_handle())
            .with_lock_wait(Duration::from_millis(50));
        Self {
            service,
            locked,
            sets: SetStore::open(&data.join(SETS_FILE), writes),
            reminders: StateStore::open(&data.join(STATE_FILE), writes),
            places: AppPlaces::default(),
            data,
        }
    }

    fn moves(&self) -> Moves<'_> {
        Moves {
            service: &self.service,
            locked: &self.locked,
            sets: &self.sets,
            reminders: &self.reminders,
            places: &self.places,
            data_dir: &self.data,
        }
    }

    fn lock(&self, w: &World) -> Result<Moved, MoveError> {
        self.moves()
            .lock_away(&w.ring, &w.vault, &NoteFolder::general(), &w.id)
    }

    fn unlock(&self, w: &World) -> Result<Moved, MoveError> {
        self.moves().remove_lock(&w.ring, &self.locked_note(w))
    }

    fn locked_note(&self, w: &World) -> LockedNote {
        self.locked_notes(w).pop().unwrap()
    }

    fn locked_notes(&self, w: &World) -> Vec<LockedNote> {
        let list = self.locked.list(&w.ring, &w.vault, "Untitled").unwrap();
        list.rows
            .iter()
            .map(|row| {
                self.locked
                    .read(&w.ring, &w.vault, &row.id, "Untitled")
                    .unwrap()
            })
            .collect()
    }

    /// The texts of the plain notes under the title.
    fn plain_texts(&self) -> Vec<String> {
        let general = NoteFolder::general();
        self.service
            .list_notes(&general)
            .unwrap()
            .iter()
            .filter(|row| row.title == TITLE)
            .map(|row| {
                self.service
                    .store()
                    .read_note_versioned(&general, &row.id)
                    .unwrap()
                    .0
            })
            .collect()
    }

    fn versions(&self, w: &World) -> usize {
        self.service
            .history()
            .list("general", &w.id, "")
            .unwrap()
            .len()
    }
}

struct World {
    dir: TempDir,
    ring: KeyRing,
    vault: VaultId,
    id: String,
}

impl World {
    /// A note with a trace in every place Hangar Note keeps something about one.
    fn new(name: &str) -> (Self, App) {
        let dir = TempDir::new(name);
        let app = App::open(dir.path());
        let ring = KeyRing::generate(&mut OsEntropy).unwrap();
        let vault = VaultId::generate(&mut OsEntropy).unwrap();
        app.locked
            .create_vault(&vault, &slot(&ring, &vault))
            .unwrap();
        confirm(&app.locked, &vault, &ring).unwrap();
        app.locked.allow_writing(&vault).unwrap();

        let general = NoteFolder::general();
        let service = &app.service;
        let deleted = service
            .create_with_text(&general, TITLE, TEXT, COLOR)
            .unwrap();
        service.delete(&general, &deleted).unwrap();
        let id = service
            .create_with_text(&general, TITLE, "marker-body-first", COLOR)
            .unwrap();
        service
            .write(Editor::Hub, &general, &id, TEXT, None)
            .unwrap();
        let w = Self {
            dir,
            ring,
            vault,
            id,
        };
        // A deleted copy with its text under the note's own id, as after a restore that left it.
        let index = w.scope().join(".trash").join("trash.json");
        let text = fs::read_to_string(&index).unwrap();
        fs::write(&index, text.replace(&deleted, &w.id)).unwrap();
        fs::write(w.scope().join(format!(".{FILE}.123.4.tmp")), TEXT).unwrap();
        let versions = w
            .dir
            .path()
            .join("data")
            .join(HISTORY_DIR)
            .join("general")
            .join(&w.id);
        fs::write(versions.join(".1700000000000-e.txt.12.3.tmp"), TEXT).unwrap();
        assert_eq!(app.versions(&w), 1);

        service.set_pinned(&general, &w.id, true).unwrap();
        let category = service.create_category("Work", None).unwrap();
        service
            .categories()
            .set_member("general", &w.id, &category.id, true)
            .unwrap();
        let held = SetNote {
            scope: "general".to_owned(),
            note: w.id.clone(),
            bounds: None,
            on_top: false,
            rolled_up: false,
            tabs: None,
        };
        app.sets.save("Morning", vec![held]).unwrap();
        for term in reminders::terms_in("general", &w.id, TEXT) {
            reminders::snooze(&app.reminders, &format!("{term}:00:0"), 1).unwrap();
        }
        (w, app)
    }

    fn scope(&self) -> PathBuf {
        self.dir.path().join("notes").join("general")
    }

    fn file(&self) -> PathBuf {
        self.scope().join(FILE)
    }

    /// Every file, or its name, that tells the title or the text.
    fn telling(&self) -> Vec<PathBuf> {
        let tells = |text: &str| {
            let text = text.to_lowercase();
            text.contains("marker-title") || text.contains("marker-body")
        };
        snapshot(self.dir.path())
            .into_iter()
            .filter(|(path, bytes)| {
                tells(&path.file_name().unwrap().to_string_lossy())
                    || tells(&String::from_utf8_lossy(bytes))
            })
            .map(|(path, _)| path)
            .collect()
    }

    /// Every file that names the note's id.
    fn naming(&self) -> Vec<PathBuf> {
        snapshot(self.dir.path())
            .into_iter()
            .filter(|(path, bytes)| {
                path.to_string_lossy().contains(&self.id)
                    || String::from_utf8_lossy(bytes).contains(&self.id)
            })
            .map(|(path, _)| path)
            .collect()
    }

    fn journals(&self) -> usize {
        fs::read_dir(self.dir.path().join("data").join("locked-moves")).map_or(0, |dir| {
            dir.flatten()
                .filter(|entry| entry.file_name() != ".lock")
                .count()
        })
    }

    fn assert_locked(&self, app: &App) {
        assert_eq!(self.telling(), Vec::<PathBuf>::new());
        assert_eq!(self.naming(), Vec::<PathBuf>::new());
        assert_eq!(self.journals(), 0);
        assert!(app.plain_texts().is_empty());
        let notes = app.locked_notes(self);
        assert_eq!(notes.len(), 1);
        let meta = &notes[0].plain.meta;
        assert_eq!(notes[0].plain.body.as_str(), TEXT);
        assert_eq!((meta.title.as_str(), meta.color), (TITLE, COLOR));
        assert_eq!(meta.source.as_deref(), Some(self.id.as_str()));
        assert_ne!(notes[0].id, self.id);
    }

    /// Whatever happened, somebody finds the text.
    fn assert_readable(&self, app: &App) {
        let plain = app.plain_texts();
        let sealed = app.locked_notes(self);
        assert!(
            plain.iter().any(|text| text == TEXT)
                || sealed.iter().any(|note| note.plain.body.as_str() == TEXT)
        );
        assert!(plain.len() <= 1 && sealed.len() <= 1);
    }
}

fn is_done(moved: &Moved) -> bool {
    matches!(moved.outcome, Outcome::Done { .. })
}

fn nothing_left(moved: &Moved) -> bool {
    moved.outcome
        == Outcome::Done {
            left: Left::default(),
        }
}

/// Runs `work` and changes something at the first step called `at`.
fn at_step<T>(at: &'static str, act: impl FnOnce() + 'static, work: impl FnOnce() -> T) -> T {
    let mut act = Some(act);
    let done = Rc::new(RefCell::new(false));
    let seen = done.clone();
    let result = with_hook(
        move |name, _| {
            if name == at {
                if let Some(act) = act.take() {
                    act();
                    *seen.borrow_mut() = true;
                }
            }
            Ok(())
        },
        work,
    );
    assert!(*done.borrow(), "no step {at}");
    result
}

fn steps_of(work: impl FnOnce()) -> Vec<&'static str> {
    let steps = Rc::new(RefCell::new(Vec::new()));
    let seen = steps.clone();
    with_hook(
        move |name, _| {
            seen.borrow_mut().push(name);
            Ok(())
        },
        work,
    );
    steps.take()
}

/// The program dies at the step number `n`; whether there was one.
fn crash_at(n: usize, work: impl FnOnce()) -> bool {
    let mut left = n;
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_hook(
            move |_, _| {
                assert!(left > 0, "crash");
                left -= 1;
                Ok(())
            },
            work,
        );
    }));
    result.is_err()
}

#[test]
fn a_locked_note_leaves_no_trace_of_its_plaintext() {
    let (w, app) = World::new("moves-lock");
    let other = App::open(w.dir.path());
    assert!(!w.telling().is_empty());
    let moved = app.lock(&w).unwrap();
    assert!(nothing_left(&moved));
    w.assert_locked(&app);
    assert_eq!(app.places.asked.load(Ordering::SeqCst), 1);
    // A second program that has been running all the while brings nothing back.
    assert!(other.plain_texts().is_empty());
    other
        .service
        .meta()
        .update("general", "0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d", |look| {
            look.color = COLOR;
        })
        .unwrap();
    w.assert_locked(&other);
}

#[test]
fn a_crash_at_any_step_of_locking_loses_and_leaves_nothing() {
    let (w, app) = World::new("moves-steps");
    let steps = steps_of(|| assert!(is_done(&app.lock(&w).unwrap())));
    for step in [
        "journal-write",
        "prepared-write",
        "mark",
        "plain-hide",
        "plain-delete",
        "plain-index",
        "trash-file",
        "trash-index",
        "temp-file",
        "versions",
        "version-file",
        "looks-meta",
        "looks-marks",
        "looks-categories",
        "places",
        "journal-delete",
        "journal-deleted",
    ] {
        assert!(steps.contains(&step), "{step} in {steps:?}");
    }
    for (n, name) in steps.iter().enumerate() {
        let (w, app) = World::new("moves-crash");
        assert!(crash_at(n, || {
            let _ = app.lock(&w);
        }));
        drop(app);
        let at = format!("step {n}, {name}");

        // Started again with the notes still locked, then with the ring.
        let app = App::open(w.dir.path());
        w.assert_readable(&app);
        let first = app.moves().resume(None).unwrap();
        assert_eq!(first.damaged, 0);
        w.assert_readable(&app);
        for moved in &first.moves {
            assert!(
                is_done(moved) || matches!(moved.outcome, Outcome::Waiting | Outcome::CalledOff),
                "{at}: {:?}",
                moved.outcome
            );
        }
        let second = app.moves().resume(Some(&w.ring)).unwrap();
        assert!(second.moves.iter().all(is_done), "{at}");
        assert_eq!(w.journals(), 0, "{at}");
        if app.plain_texts().is_empty() {
            w.assert_locked(&app);
        } else {
            // Nothing was sealed: the note is as it was, and in no other place than before.
            assert_eq!(app.plain_texts(), [TEXT], "{at}");
            assert!(app.locked_notes(&w).is_empty(), "{at}");
            assert!(app.moves().reappeared().unwrap().is_empty());
            assert!(is_done(&app.lock(&w).unwrap()), "{at}");
            w.assert_locked(&app);
        }
    }
}

#[test]
fn a_crash_while_carrying_on_is_no_different() {
    let count = {
        let (w, app) = World::new("moves-again-steps");
        // Right after the sealed file was compared.
        assert!(crash_at(6, || {
            let _ = app.lock(&w);
        }));
        steps_of(|| {
            app.moves().resume(Some(&w.ring)).unwrap();
        })
        .len()
    };
    for n in 0..count {
        let (w, app) = World::new("moves-again");
        assert!(crash_at(6, || {
            let _ = app.lock(&w);
        }));
        let app = App::open(w.dir.path());
        assert!(crash_at(n, || {
            let _ = app.moves().resume(Some(&w.ring));
        }));
        let app = App::open(w.dir.path());
        w.assert_readable(&app);
        app.moves().resume(Some(&w.ring)).unwrap();
        w.assert_locked(&app);
    }
}

#[test]
fn a_note_changed_while_it_is_locked_stays() {
    for step in ["sealed-written", "plain-hide", "plain-check"] {
        let (w, app) = World::new("moves-changed");
        let file = w.file();
        let scope = w.scope();
        let moved = at_step(
            step,
            move || {
                // At `plain-check` the file has its hidden name already.
                let hidden = fs::read_dir(&scope)
                    .unwrap()
                    .flatten()
                    .map(|entry| entry.path())
                    .find(|path| path.to_string_lossy().contains(".locking-"));
                fs::write(hidden.unwrap_or(file), "marker-body of another program").unwrap();
            },
            || app.lock(&w).unwrap(),
        );
        assert_eq!(moved.outcome, Outcome::BothKept, "{step}");
        assert_eq!(app.plain_texts(), ["marker-body of another program"]);
        assert_eq!(app.locked_note(&w).plain.body.as_str(), TEXT);
        assert_eq!(app.versions(&w), 1, "{step}");
        assert_eq!(w.journals(), 0);
        assert!(app.moves().reappeared().unwrap().is_empty());
    }
}

#[test]
fn nothing_goes_when_the_way_in_changed_since_it_was_sealed() {
    let (w, app) = World::new("moves-exchanged");
    let vault = w
        .dir
        .path()
        .join("notes/locked")
        .join(w.vault.to_hex())
        .join("vault.json");
    let before = fs::read_to_string(&vault).unwrap();
    let foreign = crate::vault::format::vault_json(&crate::vault::format::Vault {
        vault: w.vault,
        mode: crate::vault::format::VaultMode::Solo {
            code_slot: slot(&KeyRing::generate(&mut OsEntropy).unwrap(), &w.vault),
        },
    });
    let exchanged = vault.clone();
    let moved = at_step(
        "mark",
        move || fs::write(exchanged, foreign).unwrap(),
        || app.lock(&w).unwrap(),
    );
    assert_eq!(
        moved.outcome,
        Outcome::Stopped {
            code: super::ACCESS_CHANGED_CODE
        }
    );
    assert_eq!(app.plain_texts(), [TEXT]);
    assert_eq!(app.versions(&w), 1);
    // The right file is back: it goes on by itself.
    fs::write(&vault, before).unwrap();
    let resumed = app.moves().resume(None).unwrap();
    assert!(resumed.moves.iter().all(is_done));
    w.assert_locked(&app);
}

#[test]
fn a_hidden_file_comes_back_when_the_sealed_copy_is_gone() {
    let (w, app) = World::new("moves-lost");
    let steps = steps_of(|| assert!(is_done(&app.lock(&w).unwrap())));
    let hidden = steps.iter().position(|s| *s == "plain-delete").unwrap();
    let (w, app) = World::new("moves-lost");
    assert!(crash_at(hidden, || {
        let _ = app.lock(&w);
    }));
    assert!(!w.file().exists());
    let sealed = app.locked_note(&w).id;
    let vault = w.dir.path().join("notes/locked").join(w.vault.to_hex());
    fs::remove_file(vault.join(format!("{sealed}.note"))).unwrap();
    let app = App::open(w.dir.path());
    let resumed = app.moves().resume(None).unwrap();
    assert_eq!(resumed.moves[0].outcome, Outcome::CalledOff);
    assert_eq!(fs::read_to_string(w.file()).unwrap(), TEXT);
    let listed = app.service.list_notes(&NoteFolder::general()).unwrap();
    assert_eq!(listed[0].id, w.id);
    assert_eq!(app.versions(&w), 1);
    assert_eq!(w.journals(), 0);
}

#[test]
fn cleaning_stops_when_the_sealed_copy_is_gone_and_goes_on_after_an_edit() {
    let crash_before_cleaning = |name| {
        let (w, app) = World::new(name);
        let steps = steps_of(|| assert!(is_done(&app.lock(&w).unwrap())));
        let n = steps.iter().position(|s| *s == "versions").unwrap();
        let (w, app) = World::new(name);
        assert!(crash_at(n, || {
            let _ = app.lock(&w);
        }));
        let app = App::open(w.dir.path());
        (w, app)
    };
    let (w, app) = crash_before_cleaning("moves-clean-lost");
    let sealed = app.locked_note(&w).id;
    let vault = w.dir.path().join("notes/locked").join(w.vault.to_hex());
    fs::remove_file(vault.join(format!("{sealed}.note"))).unwrap();
    let resumed = app.moves().resume(None).unwrap();
    assert!(matches!(
        resumed.moves[0].outcome,
        Outcome::Stopped { code: "not-found" }
    ));
    // The earlier version is the last text there is.
    assert_eq!(app.versions(&w), 1);

    let (w, app) = crash_before_cleaning("moves-clean-edited");
    let note = app.locked_note(&w);
    let names = super::CopyNames {
        label: "Conflict",
        untitled: "Untitled",
    };
    app.locked.save(&w.ring, &note, "edited", names).unwrap();
    let resumed = app.moves().resume(None).unwrap();
    assert!(is_done(&resumed.moves[0]));
    assert!(w.telling().is_empty());
    assert_eq!(app.locked_note(&w).plain.body.as_str(), "edited");
}

#[test]
fn a_save_under_way_keeps_no_version_after_the_note_was_locked() {
    let (w, app) = World::new("moves-late-version");
    // Its deleted copy has the text before this save, so it would stay.
    fs::remove_dir_all(w.scope().join(".trash")).unwrap();
    let app = Rc::new(app);
    let w = Rc::new(w);
    let (inner, world) = (app.clone(), w.clone());
    // Between the write of the note and the earlier version of it, the note is locked.
    let general = NoteFolder::general();
    at_step(
        "note-saved",
        move || {
            assert!(is_done(&inner.lock(&world).unwrap()));
        },
        || {
            app.service
                .write(
                    Editor::Hub,
                    &general,
                    &w.id,
                    "marker-body quite another",
                    None,
                )
                .unwrap()
        },
    );
    assert_eq!(app.versions(&w), 0);
    assert!(w.telling().is_empty());
}

#[cfg(windows)]
#[test]
fn a_file_another_program_holds_is_tried_again() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let (w, app) = World::new("moves-held");
    // Reading and writing are shared, deleting is not.
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(w.file())
        .unwrap();
    assert_eq!(app.lock(&w).unwrap().outcome, Outcome::NotFinished);
    assert_eq!(fs::read_to_string(w.file()).unwrap(), TEXT);
    w.assert_readable(&app);
    assert_eq!(app.versions(&w), 1);
    assert!(matches!(app.lock(&w), Err(MoveError::Moving)));
    drop(held);
    let resumed = app.moves().resume(None).unwrap();
    assert!(is_done(&resumed.moves[0]));
    w.assert_locked(&app);
}

/// A thumbnail left of an image that was taken out of the note before it was locked.
fn left_thumbnail(w: &World, app: &App) -> PathBuf {
    let dir = app.data.join(THUMBS_DIR);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("general~{}~{}.png", w.id, "ab".repeat(32)));
    fs::write(&file, "x").unwrap();
    file
}

#[test]
fn locking_removes_a_thumbnail_that_was_left() {
    let (w, app) = World::new("moves-thumbnail");
    let file = left_thumbnail(&w, &app);
    assert!(is_done(&app.lock(&w).unwrap()));
    assert!(!file.exists());
}

#[cfg(windows)]
#[test]
fn a_held_thumbnail_is_tried_again() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let (w, app) = World::new("moves-thumbnail-held");
    let file = left_thumbnail(&w, &app);
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file)
        .unwrap();
    assert_eq!(app.lock(&w).unwrap().outcome, Outcome::NotFinished);
    assert_eq!(
        app.moves().resume(None).unwrap().moves[0].outcome,
        Outcome::NotFinished
    );
    drop(held);
    assert!(is_done(&app.moves().resume(None).unwrap().moves[0]));
    assert!(!file.exists());
    w.assert_locked(&app);
}

#[test]
fn it_is_not_done_before_the_app_forgot_the_note_and_young_leftovers_are_gone() {
    let (w, app) = World::new("moves-places");
    app.places.refuse.store(true, Ordering::SeqCst);
    assert_eq!(app.lock(&w).unwrap().outcome, Outcome::NotFinished);
    assert_eq!(w.journals(), 1);
    // All else is gone already, and nobody has to wait for the app's own places.
    assert_eq!(app.versions(&w), 0);
    app.places.refuse.store(false, Ordering::SeqCst);
    // A crashed write of an index, which may hold the title.
    let temp = w.scope().join(".folder.json.7.8.tmp");
    fs::write(&temp, TITLE).unwrap();
    let journal = app.data.join("locked-moves").join(".a.json.7.8.tmp");
    fs::write(&journal, TITLE).unwrap();
    let resume = || app.moves().resume(None).unwrap().moves.remove(0);
    assert_eq!(resume().outcome, Outcome::NotFinished);
    assert!(!journal.exists());
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&temp)
        .unwrap()
        .set_modified(old)
        .unwrap();
    assert!(nothing_left(&resume()));
    w.assert_locked(&app);
}

#[test]
fn what_cannot_be_told_is_counted_and_stays() {
    let (w, app) = World::new("moves-left");
    let general = NoteFolder::general();
    let links = format!("See [[{TITLE}]].");
    app.service
        .create_with_text(&general, "Index", &links, COLOR)
        .unwrap();
    fs::write(w.scope().join("folder.json.broken-1"), TITLE).unwrap();
    // The deleted copy belongs to another note after all.
    let index = w.scope().join(".trash").join("trash.json");
    let text = fs::read_to_string(&index).unwrap();
    let other = "1c5b9f3e-4d2e-4f60-9bac-2d3e4f5a6b7c";
    fs::write(&index, text.replace(&w.id, other)).unwrap();
    let Outcome::Done { left } = app.lock(&w).unwrap().outcome else {
        panic!("not done");
    };
    assert_eq!(
        left,
        Left {
            links: 1,
            images: 0,
            unclear_trash: 1,
            set_aside: 1,
            versions: 0,
        }
    );
    let telling = w.telling();
    assert_eq!(telling.len(), 4, "{telling:?}");
}

#[test]
fn a_note_with_images_or_on_the_desktop_is_refused() {
    let (w, app) = World::new("moves-refused");
    let before = snapshot(&w.scope());
    app.service
        .meta()
        .update("general", &w.id, |look| look.open = true)
        .unwrap();
    assert!(matches!(
        app.lock(&w),
        Err(MoveError::Service(crate::service::ServiceError::OnDesktop))
    ));
    app.service
        .meta()
        .update("general", &w.id, |look| look.open = false)
        .unwrap();
    assert_eq!(snapshot(&w.scope()), before);
    let general = NoteFolder::general();
    let mut png = Vec::new();
    image_png(&mut png);
    let address = crate::images::add(
        app.service.store(),
        &general,
        &data_encoding::BASE64.encode(&png),
    )
    .unwrap();
    let text = format!("marker-body ![]({address})");
    app.service
        .write(Editor::Hub, &general, &w.id, &text, None)
        .unwrap();
    assert!(matches!(app.lock(&w), Err(MoveError::HasImages)));
    // An attached file is as little encrypted as an image.
    let file =
        crate::attachments::add_bytes(app.service.store(), &general, "a.txt", b"marker").unwrap();
    app.service
        .write(
            Editor::Hub,
            &general,
            &w.id,
            &format!("marker-body [a.txt]({})", file.address),
            None,
        )
        .unwrap();
    assert!(matches!(app.lock(&w), Err(MoveError::HasImages)));
    assert!(app.locked_notes(&w).is_empty());
    assert_eq!(w.journals(), 0);
    // Only an earlier version names it now: said, not refused.
    app.service
        .write(Editor::Hub, &general, &w.id, TEXT, None)
        .unwrap();
    // The version with the image is kept by hand: saves in quick succession keep one version.
    app.service
        .history()
        .keep(
            "general",
            &w.id,
            &text,
            crate::history::VersionKind::Edit,
            crate::fsio::now_ms(),
        )
        .unwrap();
    let Outcome::Done { left } = app.lock(&w).unwrap().outcome else {
        panic!("not done");
    };
    assert_eq!(left.images, 1);
}

/// The smallest picture the image rules take.
fn image_png(out: &mut Vec<u8>) {
    out.extend_from_slice(
        &data_encoding::BASE64
            .decode(b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==")
            .unwrap(),
    );
}

#[test]
fn plaintext_that_comes_back_is_reported_and_never_deleted() {
    let (w, app) = World::new("moves-reappears");
    let index = w.scope().join("folder.json");
    let old_index = fs::read(&index).unwrap();
    assert!(is_done(&app.lock(&w).unwrap()));
    assert!(app.moves().reappeared().unwrap().is_empty());
    // Another computer's sync brings the file and the index back.
    fs::write(w.file(), TEXT).unwrap();
    fs::write(&index, old_index).unwrap();
    let app = App::open(w.dir.path());
    let key = NoteKey {
        scope: "general".to_owned(),
        id: w.id.clone(),
    };
    assert_eq!(
        app.moves().reappeared().unwrap(),
        std::slice::from_ref(&key)
    );
    assert_eq!(app.plain_texts(), [TEXT]);
    let general = NoteFolder::general();
    let write = |text: &str| {
        app.service
            .write(Editor::Hub, &general, &w.id, text, None)
            .unwrap();
    };
    write("marker-body again");
    assert_eq!(app.versions(&w), 0);
    app.moves().accept_plain(&key).unwrap();
    assert!(app.moves().reappeared().unwrap().is_empty());
    write("marker-body once more");
    assert_eq!(app.versions(&w), 1);
}

#[test]
fn a_journal_that_is_damaged_or_points_elsewhere_deletes_nothing() {
    let (w, app) = World::new("moves-damaged");
    assert!(crash_at(6, || {
        let _ = app.lock(&w);
    }));
    let dir = w.dir.path().join("data").join("locked-moves");
    let journal = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|e| e == "json"))
        .unwrap();
    let good = fs::read_to_string(&journal).unwrap();
    let before = snapshot(&w.dir.path().join("notes"));
    for bad in [
        "{".to_owned(),
        good.replace(FILE, "../elsewhere.md"),
        good.replace("\"general\"", "\"../data\""),
        good.replace(".locking-", "../"),
        good.replace("\"v\":1", "\"v\":2"),
        good.replace(
            &format!("\"entry\":{{\"id\":\"{}\"", w.id),
            "\"entry\":{\"id\":\"1c5b9f3e-4d2e-4f60-9bac-2d3e4f5a6b7c\"",
        ),
    ] {
        assert_ne!(bad, good);
        fs::write(&journal, &bad).unwrap();
        let resumed = app.moves().resume(Some(&w.ring)).unwrap();
        assert_eq!((resumed.moves.len(), resumed.damaged), (0, 1));
        assert_eq!(fs::read_to_string(&journal).unwrap(), bad);
    }
    assert_eq!(snapshot(&w.dir.path().join("notes")), before);
    // Given up: the note is a plain one, the sealed copy stays beside it.
    fs::write(&journal, &good).unwrap();
    let name = journal.file_stem().unwrap().to_str().unwrap();
    app.moves().discard(name).unwrap();
    assert_eq!(app.plain_texts(), [TEXT]);
    assert_eq!(app.locked_notes(&w).len(), 1);
    assert_eq!(w.journals(), 0);
}

// ----- Remove lock -----------------------------------------------------------------------------

#[test]
fn removing_the_lock_brings_the_note_back_with_its_id_and_color() {
    let (w, app) = World::new("moves-unlock");
    assert!(is_done(&app.lock(&w).unwrap()));
    let locked = app.locked_note(&w);
    app.service
        .history()
        .keep_sealed(
            &super::store::scope_of(&w.vault),
            &locked.id,
            b"sealed",
            crate::history::VersionKind::Edit,
            1,
        )
        .unwrap();
    let moved = app.unlock(&w).unwrap();
    assert!(is_done(&moved));
    assert_eq!(moved.note, w.id);
    assert_eq!(app.plain_texts(), [TEXT]);
    assert!(app.locked_notes(&w).is_empty());
    assert_eq!(w.journals(), 0);
    let general = NoteFolder::general();
    assert_eq!(app.service.look(&general, &w.id).unwrap().color, COLOR);
    assert!(app.moves().reappeared().unwrap().is_empty());
    assert!(!snapshot(w.dir.path())
        .keys()
        .any(|path| path.to_string_lossy().contains(&locked.id)));
    // Versions are kept again.
    app.service
        .write(Editor::Hub, &general, &w.id, "marker-body next", None)
        .unwrap();
    assert_eq!(app.versions(&w), 1);
}

#[test]
fn a_crash_at_any_step_of_removing_the_lock_loses_nothing() {
    let (w, app) = World::new("moves-unlock-steps");
    assert!(is_done(&app.lock(&w).unwrap()));
    let steps = steps_of(|| assert!(is_done(&app.unlock(&w).unwrap())));
    for step in ["back-write", "back-index", "sealed-hide", "sealed-delete"] {
        assert!(steps.contains(&step), "{step} in {steps:?}");
    }
    for (n, name) in steps.iter().enumerate() {
        let (w, app) = World::new("moves-unlock-crash");
        assert!(is_done(&app.lock(&w).unwrap()));
        assert!(crash_at(n, || {
            let _ = app.unlock(&w);
        }));
        let app = App::open(w.dir.path());
        let at = format!("step {n}, {name}");
        w.assert_readable(&app);
        app.moves().resume(None).unwrap();
        w.assert_readable(&app);
        app.moves().resume(Some(&w.ring)).unwrap();
        assert_eq!(w.journals(), 0, "{at}");
        if app.plain_texts().is_empty() {
            w.assert_locked(&app);
            assert_eq!(n, 0, "{at}");
        } else {
            assert_eq!(app.plain_texts(), [TEXT], "{at}");
            assert!(app.locked_notes(&w).is_empty(), "{at}");
            let general = NoteFolder::general();
            let rows = app.service.list_notes(&general).unwrap();
            assert_eq!((rows[0].id.as_str(), rows[0].color), (w.id.as_str(), COLOR));
            assert!(app.moves().reappeared().unwrap().is_empty(), "{at}");
        }
    }
}

#[test]
fn removing_the_lock_replaces_nothing_and_needs_what_was_read() {
    let (w, app) = World::new("moves-unlock-taken");
    assert!(is_done(&app.lock(&w).unwrap()));
    let general = NoteFolder::general();
    app.service
        .create_with_text(&general, TITLE, "marker-body of a new one", COLOR)
        .unwrap();
    // Another program takes the next free name right before the write.
    let taken = w.scope().join("Marker-Title-7f3a (2).md");
    let path = taken.clone();
    let moved = at_step(
        "back-write",
        move || fs::write(path, "marker-body in the way").unwrap(),
        || app.unlock(&w).unwrap(),
    );
    assert!(is_done(&moved));
    assert_eq!(
        fs::read_to_string(&taken).unwrap(),
        "marker-body in the way"
    );
    assert!(app.plain_texts().iter().any(|text| text == TEXT));

    let (w, app) = World::new("moves-unlock-changed");
    assert!(is_done(&app.lock(&w).unwrap()));
    let read = app.locked_note(&w);
    let names = super::CopyNames {
        label: "Conflict",
        untitled: "Untitled",
    };
    app.locked.save(&w.ring, &read, "edited", names).unwrap();
    assert!(matches!(
        app.moves().remove_lock(&w.ring, &read),
        Err(MoveError::Locked(LockedError::Changed))
    ));
    assert!(app.plain_texts().is_empty());
}

#[test]
fn a_sealed_or_plain_file_changed_while_the_lock_is_removed_stays() {
    for step in ["sealed-hide", "sealed-check"] {
        let (w, app) = World::new("moves-unlock-late");
        assert!(is_done(&app.lock(&w).unwrap()));
        let folder = w.dir.path().join("notes/locked").join(w.vault.to_hex());
        let id = app.locked_note(&w).id;
        let file = folder.join(format!("{id}.note"));
        let (at, live) = (folder.clone(), file.clone());
        let moved = at_step(
            step,
            move || {
                let hidden = fs::read_dir(&at)
                    .unwrap()
                    .flatten()
                    .map(|entry| entry.path())
                    .find(|path| path.to_string_lossy().contains(".locking-"));
                fs::write(hidden.unwrap_or(live), "a newer sealed state").unwrap();
            },
            || app.unlock(&w).unwrap(),
        );
        assert_eq!(moved.outcome, Outcome::BothKept);
        assert_eq!(fs::read(&file).unwrap(), b"a newer sealed state");
        assert_eq!(app.plain_texts(), [TEXT]);
    }
    let (w, app) = World::new("moves-unlock-plain");
    assert!(is_done(&app.lock(&w).unwrap()));
    let file = w.file();
    let moved = at_step(
        "unmark",
        move || fs::write(file, "marker-body changed").unwrap(),
        || app.unlock(&w).unwrap(),
    );
    assert_eq!(moved.outcome, Outcome::BothKept);
    assert_eq!(app.locked_note(&w).plain.body.as_str(), TEXT);
}

#[test]
fn a_mark_names_no_note_and_belongs_to_one_only() {
    let dir = TempDir::new("moves-mark");
    let away = LockedAway::new(dir.path());
    away.mark("general", "a").unwrap();
    assert!(away.is_marked("general", "a"));
    assert!(!away.is_marked("general", "b") && !away.is_marked("generala", ""));
    away.unmark("general", "a").unwrap();
    away.unmark("general", "a").unwrap();
    assert!(!away.is_marked("general", "a"));
}

#[test]
fn a_prepared_note_is_written_once_and_its_plaintext_needs_a_confirmed_key() {
    let (w, app) = World::new("moves-prepared");
    let plain = super::LockedPlain {
        meta: super::LockedMeta::new(TITLE).unwrap(),
        body: zeroize::Zeroizing::new(TEXT.to_owned()),
    };
    let prepare = |id: &str| {
        app.locked
            .prepare_new(&w.ring, &w.vault, id, &plain)
            .unwrap()
    };
    let (first, second) = (prepare(&w.id), prepare(&w.id));
    assert!(!app.locked.holds(&w.vault, &first.id, first.hash()).unwrap());
    app.locked.write_prepared(&first).unwrap();
    app.locked.write_prepared(&first).unwrap();
    assert!(matches!(
        app.locked.write_prepared(&second),
        Err(LockedError::Exists)
    ));
    // Taken by now: another id.
    assert_ne!(prepare(&w.id).id, w.id);

    let work = |key: &str, id: &str, hash: &str| {
        app.locked
            .with_confirmed_access(&w.vault, key, id, hash, || Ok::<_, LockedError>(()))
    };
    work(&first.key, &first.id, first.hash()).unwrap();
    assert!(matches!(
        work("another", &first.id, first.hash()),
        Err(LockedError::AccessChanged)
    ));
    assert!(matches!(
        work(
            &first.key,
            "0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d",
            first.hash()
        ),
        Err(LockedError::UnknownNote)
    ));
    let file = w
        .dir
        .path()
        .join("notes/locked")
        .join(w.vault.to_hex())
        .join(format!("{}.note", first.id));
    fs::write(file, "something else").unwrap();
    assert!(matches!(
        work(&first.key, &first.id, first.hash()),
        Err(LockedError::Changed)
    ));
}

#[test]
fn undo_brings_no_set_back_that_holds_a_locked_note() {
    let (w, app) = World::new("moves-sets");
    let id = app.sets.list()[0].id.clone();
    app.sets.delete(&id).unwrap();
    assert!(is_done(&app.lock(&w).unwrap()));
    assert!(app.sets.restore(&id).is_err());
    w.assert_locked(&app);
}

#[test]
fn versions_are_not_carried_over_to_a_locked_note() {
    let (w, app) = World::new("moves-carry-over");
    let other = "1c5b9f3e-4d2e-4f60-9bac-2d3e4f5a6b7c";
    LockedAway::new(&app.data).mark("general", other).unwrap();
    let history = app.service.history();
    history.carry_over("general", &w.id, other).unwrap();
    assert!(history.list("general", other, "").unwrap().is_empty());
    assert_eq!(app.versions(&w), 1);
}

#[test]
fn a_version_an_older_program_keeps_meanwhile_goes_as_well() {
    let (w, app) = World::new("moves-older-program");
    let versions = app.data.join(HISTORY_DIR).join("general").join(&w.id);
    let moved = at_step(
        "places",
        move || {
            assert!(!versions.exists());
            fs::create_dir_all(&versions).unwrap();
            fs::write(versions.join("1700000000001-e.txt"), TEXT).unwrap();
        },
        || app.lock(&w).unwrap(),
    );
    assert!(is_done(&moved));
    w.assert_locked(&app);
}

#[test]
fn a_note_renamed_while_it_is_locked_stays() {
    let (w, app) = World::new("moves-renamed");
    let (dir, id) = (w.dir.path().to_owned(), w.id.clone());
    let moved = at_step(
        "mark",
        move || {
            App::open(&dir)
                .service
                .rename(&NoteFolder::general(), &id, "Another title", true)
                .unwrap();
        },
        || app.lock(&w).unwrap(),
    );
    assert_eq!(moved.outcome, Outcome::BothKept);
    let general = NoteFolder::general();
    let rows = app.service.list_notes(&general).unwrap();
    assert_eq!(rows[0].title, "Another title");
    assert_eq!(app.locked_note(&w).plain.body.as_str(), TEXT);
}

#[test]
fn a_name_taken_right_after_it_was_picked_is_left_alone() {
    let (w, app) = World::new("moves-unlock-picked");
    assert!(is_done(&app.lock(&w).unwrap()));
    let taken = w.file();
    let path = taken.clone();
    let moved = at_step(
        "journal-written",
        move || fs::write(path, "marker-body in the way").unwrap(),
        || app.unlock(&w).unwrap(),
    );
    assert!(is_done(&moved));
    assert_eq!(
        fs::read_to_string(&taken).unwrap(),
        "marker-body in the way"
    );
    assert!(app.locked_notes(&w).is_empty());
    assert!(app
        .service
        .list_notes(&NoteFolder::general())
        .unwrap()
        .iter()
        .any(|row| row.id == w.id));
}

/// A full disk or a refused access instead of a crash: the program goes on running.
#[test]
fn an_error_at_any_step_loses_nothing_and_is_made_up_for() {
    let failing = |n: usize, work: &dyn Fn()| {
        let mut at = 0;
        with_hook(
            move |_, _| {
                at += 1;
                if at == n + 1 {
                    let full = std::io::Error::from(std::io::ErrorKind::StorageFull);
                    return Err(LockedError::Io {
                        what: "test file",
                        source: full,
                    });
                }
                Ok(())
            },
            work,
        );
    };
    let (w, app) = World::new("moves-error-steps");
    let locking = steps_of(|| assert!(is_done(&app.lock(&w).unwrap()))).len();
    let unlocking = steps_of(|| assert!(is_done(&app.unlock(&w).unwrap()))).len();
    for n in 0..locking {
        let (w, app) = World::new("moves-error");
        failing(n, &|| {
            let _ = app.lock(&w);
        });
        w.assert_readable(&app);
        app.moves().resume(Some(&w.ring)).unwrap();
        assert_eq!(w.journals(), 0, "step {n}");
        if !app.plain_texts().is_empty() {
            assert_eq!(app.plain_texts(), [TEXT], "step {n}");
            assert!(app.locked_notes(&w).is_empty(), "step {n}");
            assert!(is_done(&app.lock(&w).unwrap()), "step {n}");
        }
        w.assert_locked(&app);
    }
    for n in 0..unlocking {
        let (w, app) = World::new("moves-unlock-error");
        assert!(is_done(&app.lock(&w).unwrap()));
        failing(n, &|| {
            let _ = app.unlock(&w);
        });
        w.assert_readable(&app);
        app.moves().resume(Some(&w.ring)).unwrap();
        assert_eq!(w.journals(), 0, "step {n}");
        w.assert_readable(&app);
        assert_ne!(
            app.plain_texts().is_empty(),
            app.locked_notes(&w).is_empty(),
            "step {n}"
        );
    }
}

// ----- What a move must leave alone (security review of step 4, S1 to S3) ----------------------

/// A file from outside, as the list shows it: its id comes from the file's name.
fn drop_in(app: &App, w: &World, text: &str) -> String {
    // The young leftover of the world's own note would keep every other move from its end.
    let _ = fs::remove_file(w.scope().join(format!(".{FILE}.123.4.tmp")));
    fs::write(w.scope().join("Ideas.md"), text).unwrap();
    app.service
        .list_notes(&NoteFolder::general())
        .unwrap()
        .iter()
        .find(|row| row.title == "Ideas")
        .unwrap()
        .id
        .clone()
}

/// How many files hold `text`.
fn holding(w: &World, text: &str) -> usize {
    snapshot(w.dir.path())
        .values()
        .filter(|bytes| String::from_utf8_lossy(bytes).contains(text))
        .count()
}

#[test]
fn another_deleted_note_with_the_same_id_stays_in_the_trash() {
    for renamed in ["none", "the deleted one", "the locked one", "both"] {
        let (mut w, app) = World::new("moves-same-id");
        let general = NoteFolder::general();
        let rename = |id: &str, title: &str| {
            app.service.rename(&general, id, title, true).unwrap();
        };
        let older = drop_in(&app, &w, "the older note of that name");
        if ["the deleted one", "both"].contains(&renamed) {
            rename(&older, "Other");
        }
        app.service.delete(&general, &older).unwrap();
        w.id = drop_in(&app, &w, "quite another note");
        assert_eq!(w.id, older);
        if ["the locked one", "both"].contains(&renamed) {
            rename(&w.id, "Third");
        }
        let Outcome::Done { left } = app.lock(&w).unwrap().outcome else {
            panic!("not done");
        };
        assert_eq!(left.unclear_trash, 1, "{renamed}");
        assert_eq!(holding(&w, "the older note of that name"), 1, "{renamed}");
        assert_eq!(holding(&w, "quite another note"), 0, "{renamed}");
    }
}

#[test]
fn a_deleted_copy_with_the_text_goes_and_one_with_an_earlier_text_may_be_another_note() {
    let (mut w, app) = World::new("moves-same-text");
    let general = NoteFolder::general();
    for edited in [false, true] {
        let id = drop_in(&app, &w, "ideas, first text");
        app.service.delete(&general, &id).unwrap();
        w.id = drop_in(&app, &w, "ideas, first text");
        assert_eq!(w.id, id);
        if edited {
            // The id was locked in the round before; versions are kept again.
            app.moves()
                .accept_plain(&NotesService::key(&general, &w.id).unwrap())
                .unwrap();
            app.service
                .write(Editor::Hub, &general, &w.id, "ideas, second text", None)
                .unwrap();
        }
        assert_eq!(app.versions(&w), usize::from(edited));
        let Outcome::Done { left } = app.lock(&w).unwrap().outcome else {
            panic!("not done");
        };
        // The ID comes from the name: with an earlier text only, the copy may be another note.
        assert_eq!(left.unclear_trash, usize::from(edited));
        assert_eq!(holding(&w, "ideas, "), usize::from(edited));
    }
}

/// T2 of the fourth security review: the second note of the name inherits the first one's
/// earlier versions with its ID.
#[test]
fn a_shared_history_makes_no_other_note_a_copy_of_this_one() {
    let (mut w, app) = World::new("moves-shared-history");
    let general = NoteFolder::general();
    let first = drop_in(&app, &w, "first note, draft");
    for text in ["first note, longer", "first note, draft"] {
        app.service
            .write(Editor::Hub, &general, &first, text, None)
            .unwrap();
    }
    app.service.delete(&general, &first).unwrap();
    w.id = drop_in(&app, &w, "second note");
    assert_eq!(w.id, first);
    assert!(app.versions(&w) > 0);
    let Outcome::Done { left } = app.lock(&w).unwrap().outcome else {
        panic!("not done");
    };
    assert_eq!(left.unclear_trash, 1);
    assert_eq!(holding(&w, "first note, draft"), 1);
}

#[test]
fn a_note_deleted_under_the_id_after_the_move_began_stays_in_the_trash() {
    let (mut w, app) = World::new("moves-later-id");
    let general = NoteFolder::general();
    w.id = drop_in(&app, &w, "the note that is locked");
    app.places.refuse.store(true, Ordering::SeqCst);
    assert_eq!(app.lock(&w).unwrap().outcome, Outcome::NotFinished);
    let later = drop_in(&app, &w, "written long after");
    assert_eq!(later, w.id);
    app.service.delete(&general, &later).unwrap();
    app.places.refuse.store(false, Ordering::SeqCst);
    let resumed = app.moves().resume(None).unwrap();
    let Outcome::Done { left } = resumed.moves[0].outcome else {
        panic!("not done");
    };
    assert_eq!(left.unclear_trash, 1);
    assert_eq!(holding(&w, "written long after"), 1);
}

/// The program dies at the first step called `at`.
fn crash_before(at: &'static str, work: impl FnOnce()) {
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_hook(
            move |name, _| {
                assert!(name != at, "crash");
                Ok(())
            },
            work,
        );
    }));
    assert!(result.is_err(), "no step {at}");
}

/// Locking died right before `at`; the program is started again.
fn crashed_before(at: &'static str, name: &str) -> (World, App) {
    let (w, app) = World::new(name);
    // With a copy in the trash the list knows the id anyway.
    fs::remove_dir_all(w.scope().join(".trash")).unwrap();
    crash_before(at, || {
        let _ = app.lock(&w);
    });
    let app = App::open(w.dir.path());
    (w, app)
}

fn remove_sealed(w: &World, id: &str) {
    let vault = w.dir.path().join("notes/locked").join(w.vault.to_hex());
    fs::remove_file(vault.join(format!("{id}.note"))).unwrap();
}

fn journal_files(w: &World) -> Vec<PathBuf> {
    fs::read_dir(w.dir.path().join("data/locked-moves"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .collect()
}

#[test]
fn a_look_at_the_list_takes_nothing_from_a_note_on_its_way() {
    let general = NoteFolder::general();
    for (at, damaged) in [
        ("plain-delete", false),
        ("versions", false),
        ("plain-delete", true),
    ] {
        let (w, app) = crashed_before(at, "moves-prune");
        let sealed = app.locked_note(&w).id;
        let journal = journal_files(&w).remove(0);
        let good = fs::read(&journal).unwrap();
        if damaged {
            fs::write(&journal, "{").unwrap();
        }
        assert!(app.plain_texts().is_empty());
        assert_eq!(app.versions(&w), 1, "{at}");
        fs::write(&journal, good).unwrap();
        remove_sealed(&w, &sealed);
        let outcome = app.moves().resume(None).unwrap().moves[0].outcome;
        assert_eq!(app.versions(&w), 1, "{at}");
        if at == "versions" {
            // The earlier version is the last text there is.
            assert!(matches!(outcome, Outcome::Stopped { code: "not-found" }));
            continue;
        }
        assert_eq!(outcome, Outcome::CalledOff);
        assert_eq!(app.plain_texts(), [TEXT]);
        let rows = app.service.list_notes(&general).unwrap();
        assert!(rows[0].pinned && rows[0].categories.len() == 1, "{at}");
    }
}

#[test]
fn a_note_that_is_put_back_keeps_its_title_and_its_place() {
    let (mut w, app) = World::new("moves-put-back");
    let general = NoteFolder::general();
    let title = "Plan: Q4/2026";
    w.id = app
        .service
        .create_with_text(&general, title, "the plan", COLOR)
        .unwrap();
    app.service
        .create_with_text(&general, "After it", "text", COLOR)
        .unwrap();
    let index = w.scope().join("folder.json");
    let known = fs::read_to_string(&index).unwrap();
    // A field of a newer version of either app.
    let known = known.replacen(
        &format!("\"id\": \"{}\",", w.id),
        &format!("\"id\": \"{}\", \"newer\": 7,", w.id),
        1,
    );
    assert!(known.contains("newer"));
    fs::write(&index, &known).unwrap();
    let place = |app: &App| {
        let rows = app.service.list_notes(&general).unwrap();
        let row = rows.iter().find(|row| row.id == w.id).unwrap();
        (row.title.clone(), row.order, row.color)
    };
    let before = place(&app);
    assert_eq!(before.0, title);
    crash_before("plain-delete", || {
        let _ = app.lock(&w);
    });
    let sealed = app.locked_note(&w).id;
    let app = App::open(w.dir.path());
    // The entry goes with this look.
    assert_eq!(app.service.list_notes(&general).unwrap().len(), 2);
    remove_sealed(&w, &sealed);
    let resumed = app.moves().resume(None).unwrap();
    assert_eq!(resumed.moves[0].outcome, Outcome::CalledOff);
    assert_eq!(place(&app), before);
    assert!(fs::read_to_string(&index).unwrap().contains("newer"));
}

#[test]
fn a_crash_while_a_note_is_put_back_is_made_up_for() {
    let general = NoteFolder::general();
    let ready = || {
        let (w, app) = crashed_before("plain-delete", "moves-put-back-crash");
        let sealed = app.locked_note(&w).id;
        remove_sealed(&w, &sealed);
        assert!(app.plain_texts().is_empty());
        (w, app)
    };
    let (_w, app) = ready();
    let steps = steps_of(|| {
        app.moves().resume(None).unwrap();
    });
    for step in ["plain-back", "plain-back-index", "unmark"] {
        assert!(steps.contains(&step), "{step} in {steps:?}");
    }
    for (n, name) in steps.iter().enumerate() {
        let (w, app) = ready();
        assert!(crash_at(n, || {
            let _ = app.moves().resume(None);
        }));
        let app = App::open(w.dir.path());
        // Takes a file that is back without its record for a new note.
        app.service.list_notes(&general).unwrap();
        app.moves().resume(None).unwrap();
        assert_eq!(w.journals(), 0, "{name}");
        assert_eq!(app.plain_texts(), [TEXT], "{name}");
        let rows = app.service.list_notes(&general).unwrap();
        assert_eq!(rows[0].id, w.id, "{name}");
        assert!(rows[0].pinned, "{name}");
        assert_eq!(app.versions(&w), 1, "{name}");
        assert!(app.moves().reappeared().unwrap().is_empty(), "{name}");
    }
}

#[test]
fn plaintext_left_by_a_damaged_journal_is_reported_and_comes_back_as_a_note() {
    let general = NoteFolder::general();
    let (w, app) = crashed_before("plain-delete", "moves-stranded");
    fs::write(journal_files(&w).remove(0), "{").unwrap();
    // Named alike, but no file of a move.
    fs::write(w.scope().join(".locking-notes"), "x").unwrap();
    let resumed = app.moves().resume(Some(&w.ring)).unwrap();
    assert_eq!((resumed.moves.len(), resumed.damaged), (0, 1));
    let found = [Stranded {
        scope: "general".to_owned(),
        files: 1,
    }];
    assert_eq!(resumed.stranded, found);
    assert!(app.plain_texts().is_empty());
    // The record may only go once its plaintext is out of hiding.
    assert!(matches!(
        app.moves().discard_damaged(),
        Err(MoveError::Moving)
    ));

    let back = app.moves().bring_back("general", TITLE).unwrap();
    assert_eq!(app.plain_texts(), [TEXT]);
    let rows = app.service.list_notes(&general).unwrap();
    assert_eq!(back.len(), 1);
    assert!(rows.iter().any(|row| row.id == back[0].id));
    let resumed = app.moves().resume(None).unwrap();
    assert_eq!((resumed.damaged, resumed.stranded.len()), (1, 0));
    assert_eq!(app.moves().discard_damaged().unwrap(), 1);
    assert_eq!(app.moves().resume(None).unwrap(), Resumed::default());

    // With its journal the hidden file belongs to the move.
    let (w, app) = crashed_before("plain-delete", "moves-not-stranded");
    assert!(app.moves().bring_back("general", TITLE).unwrap().is_empty());
    let resumed = app.moves().resume(None).unwrap();
    assert!(resumed.stranded.is_empty() && resumed.moves.len() == 1);
    assert!(app.plain_texts().is_empty());
    assert_eq!(w.journals(), usize::from(!is_done(&resumed.moves[0])));
}

#[test]
fn a_locked_note_is_not_deleted_for_good_while_its_plaintext_is_cleaned_up() {
    let (w, app) = crashed_before("versions", "moves-purge");
    let note = app.locked_note(&w);
    app.locked.delete(&w.ring, &note).unwrap();
    assert!(matches!(
        app.locked.purge(&w.vault, &note.id),
        Err(LockedError::Moving)
    ));
    let resumed = app.moves().resume(None).unwrap();
    assert!(resumed.moves.iter().all(is_done));
    assert_eq!(w.telling(), Vec::<PathBuf>::new());
    app.locked.purge(&w.vault, &note.id).unwrap();
}

#[test]
fn giving_a_move_up_says_what_stays() {
    let (w, app) = World::new("moves-give-up");
    crash_before("versions", || {
        let _ = app.lock(&w);
    });
    let app = App::open(w.dir.path());
    // Another program took the sealed file.
    remove_sealed(&w, &app.locked_note(&w).id);
    let stopped = app.moves().resume(None).unwrap().moves.remove(0);
    assert!(matches!(stopped.outcome, Outcome::Stopped { .. }));
    let remains = app.moves().discard(&stopped.journal).unwrap();
    assert_eq!(
        remains,
        Remains {
            versions: 1,
            trash: 1,
            temps: 1
        }
    );
    assert_eq!(w.journals(), 0);
    assert_eq!(app.versions(&w), 1);
    assert_eq!(*app.places.titles.lock().unwrap(), [TITLE]);

    let (w, app) = crashed_before("plain-delete", "moves-give-up-early");
    let open = journal_files(&w).remove(0);
    let name = open.file_stem().unwrap().to_str().unwrap();
    assert_eq!(app.moves().discard(name).unwrap(), Remains::default());
    assert_eq!(app.plain_texts(), [TEXT]);
}

/// The lock state as the app would lend its ring from: refuses once the notes are locked.
struct Session {
    state: std::cell::RefCell<super::LockState<KeyRing, ()>>,
    session: u64,
    lent: std::cell::Cell<usize>,
}

const NOW: super::Now = super::Now {
    monotonic: 1,
    wall: 1,
};

impl Session {
    fn open(ring: &KeyRing) -> Self {
        let mut state = super::LockState::new(super::IdleLimit::Five);
        let session = state.begin_unlock().unwrap();
        state.unlocked(session, ring.clone(), NOW).unwrap();
        Self {
            state: RefCell::new(state),
            session,
            lent: std::cell::Cell::new(0),
        }
    }
}

impl super::RingAccess for Session {
    fn lend(&self, work: &mut dyn FnMut(&KeyRing)) -> Result<(), super::Refused> {
        self.lent.set(self.lent.get() + 1);
        let mut state = self.state.borrow_mut();
        work(state.keys(self.session, NOW)?);
        Ok(())
    }
}

/// The notes are locked right before the step `at` of `work`.
fn locked_before<T>(at: &'static str, keys: &Rc<Session>, work: impl FnOnce() -> T) -> T {
    let keys = keys.clone();
    at_step(
        at,
        move || {
            let _ = keys.state.borrow_mut().lock(super::LockReason::Person, NOW);
        },
        work,
    )
}

#[test]
fn a_move_waits_when_the_notes_are_locked_in_the_middle() {
    let general = NoteFolder::general();
    // Before anything is written: nothing happened.
    let (w, app) = World::new("moves-session-over");
    let keys = Session::open(&w.ring);
    let _ = keys.state.borrow_mut().lock(super::LockReason::Person, NOW);
    let before = snapshot(&w.scope());
    assert!(matches!(
        app.moves().lock_away(&keys, &w.vault, &general, &w.id),
        Err(MoveError::Locked(LockedError::Refused(_)))
    ));
    assert_eq!((snapshot(&w.scope()), w.journals()), (before, 0));

    // Sealed, but not read back yet.
    let (w, app) = World::new("moves-session");
    let keys = Rc::new(Session::open(&w.ring));
    let moved = locked_before("sealed-written", &keys, || {
        app.moves()
            .lock_away(&*keys, &w.vault, &general, &w.id)
            .unwrap()
    });
    assert_eq!(moved.outcome, Outcome::Waiting);
    assert_eq!(app.plain_texts(), [TEXT]);
    // Carrying on with a session that is over waits as well.
    let resumed = app.moves().resume(Some(&*keys)).unwrap();
    assert_eq!(resumed.moves[0].outcome, Outcome::Waiting);
    assert_eq!(app.plain_texts(), [TEXT]);
    // Once it was compared, no key is needed any more.
    let keys = Rc::new(Session::open(&w.ring));
    let resumed = locked_before("plain-hide", &keys, || {
        app.moves().resume(Some(&*keys)).unwrap()
    });
    assert!(resumed.moves.iter().all(is_done));
    w.assert_locked(&app);

    // The way back: the key is asked for once, before anything is written.
    let note = app.locked_note(&w);
    assert!(matches!(
        app.moves().remove_lock(&*keys, &note),
        Err(MoveError::Locked(LockedError::Refused(_)))
    ));
    assert_eq!(w.journals(), 0);
    let keys = Session::open(&w.ring);
    crash_before("back-write", || {
        let _ = app.moves().remove_lock(&keys, &note);
    });
    let _ = keys.state.borrow_mut().lock(super::LockReason::Person, NOW);
    let resumed = app.moves().resume(Some(&keys)).unwrap();
    assert_eq!(resumed.moves[0].outcome, Outcome::Waiting);
    assert!(app.plain_texts().is_empty());
    let resumed = app.moves().resume(Some(&Session::open(&w.ring))).unwrap();
    assert!(resumed.moves.iter().all(is_done));
    assert_eq!(app.plain_texts(), [TEXT]);
}

#[test]
fn locking_borrows_the_ring_twice_and_no_file_is_touched_meanwhile() {
    let (w, app) = World::new("moves-lent");
    let keys = Session::open(&w.ring);
    let general = NoteFolder::general();
    // `touches_disk` panics in between.
    let moved = app
        .moves()
        .lock_away(&keys, &w.vault, &general, &w.id)
        .unwrap();
    assert!(is_done(&moved));
    assert_eq!(keys.lent.get(), 2);
    app.moves()
        .remove_lock(&keys, &app.locked_note(&w))
        .unwrap();
    assert_eq!(keys.lent.get(), 3);
}

#[cfg(windows)]
#[test]
fn nobody_can_write_between_the_check_and_the_delete() {
    fn kept_out<T>(work: impl FnOnce() -> T) -> (T, Vec<&'static str>) {
        let tried = Rc::new(RefCell::new(Vec::new()));
        let seen = tried.clone();
        let done = with_hook(
            move |name, path| {
                if ["trash-file", "plain-delete", "sealed-delete"].contains(&name) {
                    assert!(fs::write(path, "last words").is_err(), "{name}");
                    assert!(fs::rename(path, path.with_extension("x")).is_err());
                    seen.borrow_mut().push(name);
                }
                Ok(())
            },
            work,
        );
        let tried = tried.borrow().clone();
        (done, tried)
    }
    let (w, app) = World::new("moves-exclusive");
    let (moved, tried) = kept_out(|| app.lock(&w).unwrap());
    assert!(is_done(&moved));
    assert_eq!(tried, ["plain-delete", "trash-file"]);
    w.assert_locked(&app);
    let note = app.locked_note(&w);
    let (moved, tried) = kept_out(|| app.moves().remove_lock(&w.ring, &note).unwrap());
    assert!(is_done(&moved));
    assert_eq!(tried, ["sealed-delete"]);
}

#[cfg(windows)]
#[test]
fn a_program_that_can_still_write_the_hidden_file_makes_the_delete_wait() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let (w, app) = World::new("moves-writer");
    // Everything is shared, so the file can be renamed below it.
    let mut held = fs::OpenOptions::new()
        .append(true)
        .share_mode(7)
        .open(w.file())
        .unwrap();
    assert_eq!(app.lock(&w).unwrap().outcome, Outcome::NotFinished);
    std::io::Write::write_all(&mut held, b"last words").unwrap();
    drop(held);
    let resumed = app.moves().resume(None).unwrap();
    assert_eq!(resumed.moves[0].outcome, Outcome::BothKept);
    assert_eq!(app.plain_texts(), [format!("{TEXT}last words")]);
}

#[test]
fn a_read_only_note_is_deleted_as_well() {
    let (w, app) = World::new("moves-readonly");
    let mut rights = fs::metadata(w.file()).unwrap().permissions();
    rights.set_readonly(true);
    fs::set_permissions(w.file(), rights).unwrap();
    assert!(is_done(&app.lock(&w).unwrap()));
    w.assert_locked(&app);
}

/// Without the earlier version first: two edits within minutes make one version.
fn assert_versions_are_kept(w: &World, app: &App) {
    app.service.history().forget("general", &w.id).unwrap();
    let general = NoteFolder::general();
    app.service
        .write(Editor::Hub, &general, &w.id, "marker-body later", None)
        .unwrap();
    assert_eq!(app.versions(w), 1);
}

fn put_on_the_desktop(app: &App, id: &str, open: bool) {
    app.service
        .meta()
        .update("general", id, |look| look.open = open)
        .unwrap();
}

#[test]
fn a_note_put_on_the_desktop_in_the_middle_stays_and_keeps_its_versions() {
    let (w, app) = World::new("moves-opened");
    let (w, app) = (Rc::new(w), Rc::new(app));
    let (world, inner) = (w.clone(), app.clone());
    let error = at_step(
        "mark",
        move || put_on_the_desktop(&inner, &world.id, true),
        || app.lock(&w).unwrap_err(),
    );
    assert_eq!(error.code(), "on-desktop");
    assert_eq!(app.plain_texts(), [TEXT]);
    assert!(w.file().is_file());
    assert_eq!(app.versions(&w), 1);
    put_on_the_desktop(&app, &w.id, false);
    assert_versions_are_kept(&w, &app);
    let resumed = app.moves().resume(Some(&w.ring)).unwrap();
    assert_eq!(resumed.moves[0].outcome, Outcome::BothKept);
    assert_eq!(app.versions(&w), 1);
}

#[cfg(windows)]
#[test]
fn a_note_that_cannot_be_hidden_yet_keeps_its_versions() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let (w, app) = World::new("moves-held-versions");
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(w.file())
        .unwrap();
    assert_eq!(app.lock(&w).unwrap().outcome, Outcome::NotFinished);
    drop(held);
    assert_versions_are_kept(&w, &app);
}

#[test]
fn only_the_confirmed_ring_carries_a_move_on() {
    let (w, app) = World::new("moves-other-ring");
    crash_before("sealed-written", || {
        let _ = app.lock(&w);
    });
    let app = App::open(w.dir.path());
    let other = KeyRing::generate(&mut OsEntropy).unwrap();
    let resumed = app.moves().resume(Some(&other)).unwrap();
    assert_eq!(resumed.moves[0].outcome, Outcome::Waiting);
    assert_eq!(app.plain_texts(), [TEXT]);
}

#[test]
fn the_lock_is_removed_from_the_newest_state_only() {
    let (w, app) = World::new("moves-older");
    assert!(is_done(&app.lock(&w).unwrap()));
    for freshness in [super::Freshness::Older, super::Freshness::Conflict] {
        let mut note = app.locked_note(&w);
        note.freshness = freshness;
        assert!(matches!(
            app.moves().remove_lock(&w.ring, &note),
            Err(MoveError::Locked(LockedError::Changed))
        ));
    }
    assert_eq!(w.journals(), 0);
    w.assert_locked(&app);
}

#[test]
fn the_text_written_back_is_compared_before_the_sealed_one_goes() {
    let (w, app) = World::new("moves-back-compared");
    assert!(is_done(&app.lock(&w).unwrap()));
    let file = w.file();
    let steps = Rc::new(RefCell::new(Vec::new()));
    let seen = steps.clone();
    let moved = with_hook(
        move |name, _| {
            if name == "back-index" {
                fs::write(&file, "marker-body cut").unwrap();
            }
            seen.borrow_mut().push(name);
            Ok(())
        },
        || app.unlock(&w).unwrap(),
    );
    assert_eq!(moved.outcome, Outcome::BothKept);
    assert!(!steps.borrow().contains(&"color") && !steps.borrow().contains(&"sealed-hide"));
    assert_eq!(app.locked_note(&w).plain.body.as_str(), TEXT);
    assert_eq!(app.plain_texts(), ["marker-body cut"]);
}

#[test]
fn the_id_of_a_deleted_note_is_not_given_again() {
    let (w, app) = World::new("moves-back-id");
    assert!(is_done(&app.lock(&w).unwrap()));
    let general = NoteFolder::general();
    let deleted = app
        .service
        .create_with_text(&general, "Other", "marker-body-other", COLOR)
        .unwrap();
    app.service.delete(&general, &deleted).unwrap();
    let index = w.scope().join(".trash").join("trash.json");
    let text = fs::read_to_string(&index).unwrap();
    fs::write(&index, text.replace(&deleted, &w.id)).unwrap();
    let moved = app.unlock(&w).unwrap();
    assert!(is_done(&moved));
    assert_ne!(moved.note, w.id);
    let rows = app.service.list_notes(&general).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, moved.note);
}

#[test]
fn a_locked_note_leaves_its_window_of_tabs() {
    let (w, app) = World::new("moves-tabs");
    let general = NoteFolder::general();
    let beside = app
        .service
        .create_with_text(&general, "Other", "beside", COLOR)
        .unwrap();
    let key = |id: &str| NoteKey {
        scope: "general".to_owned(),
        id: id.to_owned(),
    };
    put_on_the_desktop(&app, &beside, true);
    put_on_the_desktop(&app, &w.id, true);
    let meta = app.service.meta();
    assert!(crate::ui::tabs::join(meta, &key(&beside), &key(&w.id), None).unwrap());
    put_on_the_desktop(&app, &w.id, false);
    // An older Hangar Note running beside this one opens it once more when its file is gone.
    let (w, app) = (Rc::new(w), Rc::new(app));
    let (world, inner) = (w.clone(), app.clone());
    let moved = at_step(
        "looks",
        move || put_on_the_desktop(&inner, &world.id, true),
        || app.lock(&w).unwrap(),
    );
    assert!(is_done(&moved));
    let look = app.service.meta().get("general", &beside);
    assert!(look.open && look.tabs.is_none());
    w.assert_locked(&app);
}

#[cfg(windows)]
#[test]
fn a_store_that_cannot_be_written_is_cleaned_up_later() {
    for name in [
        "meta.json",
        "marks.json",
        "categories.json",
        "sets.json",
        "reminders.json",
    ] {
        let (w, app) = World::new("moves-store-refused");
        let path = app.data.join(name);
        let rights = fs::metadata(&path).unwrap().permissions();
        let mut read_only = rights.clone();
        read_only.set_readonly(true);
        fs::set_permissions(&path, read_only).unwrap();
        assert!(app.lock(&w).is_err(), "{name}");
        assert_eq!(w.journals(), 1, "{name}");
        fs::set_permissions(&path, rights).unwrap();
        let resumed = app.moves().resume(None).unwrap();
        assert!(is_done(&resumed.moves[0]), "{name}");
        w.assert_locked(&app);
    }
}

#[test]
fn a_file_changed_after_it_was_put_back_is_not_taken_for_the_note() {
    let (w, app) = crashed_before("plain-delete", "moves-put-back-changed");
    remove_sealed(&w, &app.locked_note(&w).id);
    crash_before("plain-back-index", || {
        let _ = app.moves().resume(None);
    });
    let app = App::open(w.dir.path());
    fs::write(w.file(), "marker-body of another").unwrap();
    app.moves().resume(None).unwrap();
    let general = NoteFolder::general();
    let rows = app.service.list_notes(&general).unwrap();
    assert_eq!(rows.len(), 1);
    app.moves().resume(None).unwrap();
    let rows = app.service.list_notes(&general).unwrap();
    assert_eq!(rows.len(), 1);
    assert_ne!(rows[0].id, w.id);
    assert_eq!(
        fs::read_to_string(w.file()).unwrap(),
        "marker-body of another"
    );
}

/// T1: until the move ends, another note may get the ID, which comes from the name.
#[test]
fn a_new_note_under_the_id_keeps_what_is_its_own() {
    let general = NoteFolder::general();
    // Before the first full clean-up, and after it.
    for (cleaned, accepted) in [(false, false), (true, false), (true, true)] {
        let (mut w, app) = World::new("moves-new-note");
        w.id = drop_in(&app, &w, "the locked note");
        if cleaned {
            app.places.refuse.store(true, Ordering::SeqCst);
            assert_eq!(app.lock(&w).unwrap().outcome, Outcome::NotFinished);
            app.places.refuse.store(false, Ordering::SeqCst);
        } else {
            crash_before("versions", || {
                let _ = app.lock(&w);
            });
        }
        let app = App::open(w.dir.path());
        let new = drop_in(&app, &w, "a new note");
        assert_eq!(new, w.id);
        let key = NotesService::key(&general, &new).unwrap();
        // It is told although the move is still under way.
        assert_eq!(
            app.moves().reappeared().unwrap(),
            std::slice::from_ref(&key)
        );
        if accepted {
            app.moves().accept_plain(&key).unwrap();
        }
        app.service.set_color(&general, &new, COLOR).unwrap();
        app.service.set_pinned(&general, &new, true).unwrap();
        app.service
            .write(Editor::Hub, &general, &new, "a new note, longer", None)
            .unwrap();
        let versions = app.versions(&w);
        let resumed = app.moves().resume(None).unwrap();
        let Outcome::Done { left } = resumed.moves[0].outcome else {
            panic!("not done: {:?}", resumed.moves[0].outcome);
        };
        let row = app
            .service
            .list_notes(&general)
            .unwrap()
            .into_iter()
            .find(|row| row.id == new)
            .unwrap();
        assert_eq!((row.color, row.pinned), (COLOR, true));
        assert_eq!(app.versions(&w), versions);
        assert_eq!(versions, usize::from(accepted));
        assert_eq!(left.versions, 0);
        assert_eq!(
            app.moves().reappeared().unwrap().len(),
            usize::from(!accepted)
        );
    }
}

/// The locked note's own earlier versions cannot be told from the new note's then: counted.
#[test]
fn versions_that_stay_for_a_new_note_are_counted() {
    let (mut w, app) = World::new("moves-versions-stay");
    let general = NoteFolder::general();
    w.id = drop_in(&app, &w, "the locked note");
    app.service
        .write(
            Editor::Hub,
            &general,
            &w.id,
            "the locked note, longer",
            None,
        )
        .unwrap();
    assert_eq!(app.versions(&w), 1);
    crash_before("versions", || {
        let _ = app.lock(&w);
    });
    let app = App::open(w.dir.path());
    drop_in(&app, &w, "a new note");
    let resumed = app.moves().resume(None).unwrap();
    let Outcome::Done { left } = resumed.moves[0].outcome else {
        panic!("not done");
    };
    assert_eq!((left.versions, app.versions(&w)), (1, 1));
}

/// T4: what stands in the file is what counts, not that a sealed file is there.
#[test]
fn a_note_goes_only_when_its_sealed_file_holds_this_very_note() {
    let changes: [fn(&mut super::LockedPlain); 2] = [
        |plain| *plain.body = "marker-body of another".to_owned(),
        |plain| plain.meta.title = "Marker-Title-other".to_owned(),
    ];
    for change in changes {
        let (w, app) = World::new("moves-sealed-other");
        let (dir, ring, vault) = (w.dir.path().to_path_buf(), w.ring.clone(), w.vault);
        let moved = at_step(
            "sealed-written",
            move || {
                let app = App::open(&dir);
                let listed = app.locked.list(&ring, &vault, "").unwrap();
                let id = &listed.rows[0].id;
                let mut plain = app.locked.read(&ring, &vault, id, "").unwrap().plain;
                change(&mut plain);
                let sealed = super::store::seal(&ring, &vault, id, &plain).unwrap();
                let (path, _) = snapshot(&dir.join("notes"))
                    .into_iter()
                    .find(|(path, _)| path.to_string_lossy().contains(id.as_str()))
                    .unwrap();
                fs::write(path, sealed).unwrap();
            },
            || app.lock(&w).unwrap(),
        );
        assert_eq!(moved.outcome, Outcome::BothKept);
        assert_eq!(app.plain_texts(), [TEXT]);
        assert_eq!((app.locked_notes(&w).len(), w.journals()), (1, 0));
    }
}

/// The way back asks for the confirmed ring as well.
#[test]
fn only_the_confirmed_ring_carries_removing_a_lock_on() {
    let (w, app) = World::new("moves-back-other-ring");
    assert!(is_done(&app.lock(&w).unwrap()));
    // Dies once the plain note stands and the locked one still does.
    let died = catch_unwind(AssertUnwindSafe(|| {
        with_hook(
            |name, _| {
                assert_ne!(name, "color", "crash");
                Ok(())
            },
            || app.unlock(&w),
        )
    }));
    assert!(died.is_err());
    assert_eq!(w.journals(), 1);
    let app = App::open(w.dir.path());
    let before = snapshot(w.dir.path());
    let other = KeyRing::generate(&mut OsEntropy).unwrap();
    let resumed = app.moves().resume(Some(&other)).unwrap();
    assert_eq!(resumed.moves[0].outcome, Outcome::Waiting);
    assert_eq!(snapshot(w.dir.path()), before);
    let resumed = app.moves().resume(Some(&w.ring)).unwrap();
    assert!(is_done(&resumed.moves[0]));
    assert_eq!(app.plain_texts(), [TEXT]);
}

/// The first of the fifth review: both notes got other names, and the text of the deleted one is
/// among the earlier versions the two share.
#[test]
fn a_copy_that_reads_like_an_earlier_version_stays_whatever_the_names_are() {
    let (mut w, app) = World::new("moves-renamed-both");
    let general = NoteFolder::general();
    let first = drop_in(&app, &w, "first note, draft");
    for text in ["first note, longer", "first note, draft"] {
        app.service
            .write(Editor::Hub, &general, &first, text, None)
            .unwrap();
    }
    app.service.rename(&general, &first, "Other", true).unwrap();
    app.service.delete(&general, &first).unwrap();
    w.id = drop_in(&app, &w, "second note");
    assert_eq!(w.id, first);
    app.service.rename(&general, &w.id, "Third", true).unwrap();
    let Outcome::Done { left } = app.lock(&w).unwrap().outcome else {
        panic!("not done");
    };
    assert_eq!(left.unclear_trash, 1);
    assert_eq!(holding(&w, "first note, draft"), 1);
}

/// Titles whose file name is cut to the bytes Hangar allows (security audit M2): the note comes
/// back under its whole title, with its id and its text.
#[test]
fn a_long_title_of_wide_characters_comes_back_whole() {
    for (name, title) in [
        ("locked-title-cjk", "\u{6F22}".repeat(80)),
        ("locked-title-emoji", "\u{1F600}".repeat(80)),
    ] {
        let (mut w, app) = World::new(name);
        let general = NoteFolder::general();
        // A young temporary file of another note, which would keep this move unfinished.
        fs::remove_file(w.scope().join(format!(".{FILE}.123.4.tmp"))).unwrap();
        w.id = app
            .service
            .create_with_text(&general, &title, TEXT, COLOR)
            .unwrap();
        let moved = app.lock(&w).unwrap();
        assert!(is_done(&moved), "{:?}", moved.outcome);
        assert_eq!(app.locked_note(&w).plain.meta.title, title);
        let moved = app.unlock(&w).unwrap();
        assert!(nothing_left(&moved), "{:?}", moved.outcome);
        assert_eq!(moved.note, w.id);
        // Opened anew, as after a start: what counts is what lies on disk.
        let app = App::open(w.dir.path());
        assert_eq!(app.service.store().title(&general, &w.id).unwrap(), title);
        let (text, _) = app
            .service
            .store()
            .read_note_versioned(&general, &w.id)
            .unwrap();
        assert_eq!(text, TEXT);
        assert!(app.locked_notes(&w).is_empty());
    }
}

#[test]
fn locking_tells_the_title_to_forget_also_after_a_restart() {
    let (w, app) = World::new("moves-title");
    app.places.refuse.store(true, Ordering::SeqCst);
    app.lock(&w).unwrap();
    let again = App::open(w.dir.path());
    again.moves().resume(None).unwrap();
    assert_eq!(*again.places.titles.lock().unwrap(), [TITLE]);
}

#[test]
fn locking_waits_while_a_note_is_split_or_merged() {
    let (w, app) = World::new("moves-waits");
    std::thread::scope(|scope| {
        let held = app.service.restructure_guard();
        let work = scope.spawn(|| app.lock(&w).map(drop));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!work.is_finished());
        drop(held);
        work.join().unwrap().unwrap();
    });
}
