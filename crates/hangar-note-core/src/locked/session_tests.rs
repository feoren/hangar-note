use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hangar_team_crypto::notes::VaultId;
use sha2_for_hkdf::{Digest as _, Sha256};
use zeroize::Zeroizing;

use super::desk::DESK_FILE;
use super::steps::with_hook;
use super::store::scope_of;
use super::tests::snapshot;
use super::views::*;
use super::*;
use crate::categories::{CategoryStore, CATEGORIES_FILE};
use crate::color::NoteColor;
use crate::fsio::lock;
use crate::history::{HistoryStore, HISTORY_DIR};
use crate::meta::{Bounds, MetaStore, MetaWrites, META_FILE};
use crate::notes::{NoteFolder, NotesStore};
use crate::reminders::{StateStore, STATE_FILE};
use crate::service::{NoteKey, NotesService};
use crate::sets::{SetStore, SETS_FILE};
use crate::test_support::{own_stores, TempDir};

const TITLE: &str = "Marker-Title-7f3a";
const TEXT: &str = "marker-body-91c4";
const HUB: &str = "hub";
const MINUTE: u64 = 60_000;
const COLOR: NoteColor = NoteColor::Own([1, 2, 3]);

type Hook = Box<dyn Fn() + Send + Sync>;
type TimeHook = Box<dyn Fn() -> bool + Send + Sync>;

/// The windows and the device, as a list of what was asked of them.
#[derive(Default)]
struct FakeShell {
    calls: Mutex<Vec<String>>,
    unwatched: AtomicBool,
    keys: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    unconfirmed: bool,
    /// Runs while the device makes its key or its prompt is open.
    prompt: Arc<Mutex<Option<Hook>>>,
    /// Runs when the windows are told to show text again.
    uncovering: Mutex<Option<Hook>>,
    /// Runs the first time the windows are told to cover their text.
    covering: Mutex<Option<Hook>>,
    /// Runs the first time prompts are cancelled.
    cancelling: Mutex<Option<Hook>>,
    projects: Mutex<Vec<VaultId>>,
}

impl FakeShell {
    fn call(&self, name: &str) {
        lock(&self.calls).push(name.to_owned());
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.calls))
    }
}

impl Places for FakeShell {
    fn forget(&self, _note: &NoteKey, _reminders: &[String]) -> io::Result<()> {
        self.call("forget");
        Ok(())
    }

    fn forget_title(&self, _title: &str) -> io::Result<()> {
        Ok(())
    }
}

impl Shell for FakeShell {
    fn cover(&self) {
        self.call("cover");
        let hook = lock(&self.covering).take();
        if let Some(hook) = hook {
            hook();
        }
    }
    fn uncover(&self) {
        self.call("uncover");
        let hook = lock(&self.uncovering).take();
        if let Some(hook) = hook {
            hook();
        }
    }
    fn cancel_prompts(&self) {
        self.call("cancel");
        let hook = lock(&self.cancelling).take();
        if let Some(hook) = hook {
            hook();
        }
    }
    fn clear_clipboard(&self) {
        self.call("clipboard");
    }
    fn destroy(&self, views: &[String]) {
        for view in views {
            self.call(&format!("destroy {view}"));
        }
    }
    fn changed(&self) {}
    fn may_unlock(&self) -> bool {
        !self.unwatched.load(Ordering::SeqCst)
    }
    fn device(&self) -> Option<Box<dyn DeviceUnlock>> {
        Some(Box::new(FakeDevice {
            keys: self.keys.clone(),
            prompt: self.prompt.clone(),
            unconfirmed: self.unconfirmed,
        }))
    }
    fn is_project_vault(&self, vault: &VaultId) -> bool {
        lock(&self.projects).contains(vault)
    }
}

struct FakeDevice {
    keys: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    prompt: Arc<Mutex<Option<Hook>>>,
    unconfirmed: bool,
}

fn hash(parts: &[&[u8]]) -> Vec<u8> {
    Sha256::digest(parts.concat()).to_vec()
}

impl DeviceUnlock for FakeDevice {
    fn create(&self, name: &str) -> Result<Vec<u8>, DeviceError> {
        let hook = lock(&self.prompt).take();
        if let Some(hook) = hook {
            hook();
        }
        let secret = name.as_bytes().to_vec();
        let public = hash(&[b"public", &secret]);
        lock(&self.keys).insert(name.to_owned(), secret);
        Ok(public)
    }

    fn hardware(&self, _name: &str) -> Hardware {
        if self.unconfirmed {
            Hardware::Unconfirmed
        } else {
            Hardware::Confirmed
        }
    }

    fn sign(&self, name: &str, message: &[u8]) -> Result<Zeroizing<Vec<u8>>, DeviceError> {
        let hook = lock(&self.prompt).take();
        if let Some(hook) = hook {
            hook();
        }
        let keys = lock(&self.keys);
        let secret = keys.get(name).ok_or(DeviceError::KeyGone)?;
        Ok(Zeroizing::new(hash(&[b"sign", secret, message]).repeat(8)))
    }

    fn verify(&self, public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
        lock(&self.keys).values().any(|secret| {
            hash(&[b"public", secret]) == public_key
                && hash(&[b"sign", secret, message]).repeat(8) == signature
        })
    }

    fn forget(&self, name: &str) {
        lock(&self.keys).remove(name);
    }
}

/// One running app on a data folder.
struct App {
    shell: Arc<FakeShell>,
    time: Arc<AtomicU64>,
    /// Runs whenever the notes ask what time it is, until it says it is done.
    asked_time: Arc<Mutex<Option<TimeHook>>>,
    writable: Arc<AtomicBool>,
    notes: Arc<LockedNotes>,
    service: Arc<NotesService>,
}

struct World {
    dir: TempDir,
    app: App,
    code: Zeroizing<String>,
    session: u64,
    vault: VaultId,
}

fn start(dir: &TempDir, shell: FakeShell) -> App {
    start_with(dir, "data", shell)
}

/// Another data folder is another computer.
fn start_with(dir: &TempDir, data: &str, shell: FakeShell) -> App {
    let (root, data) = (dir.path().join("notes"), dir.path().join(data));
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&data).unwrap();
    let writes = MetaWrites::Allowed;
    let writable = Arc::new(AtomicBool::new(true));
    let (marks, templates) = own_stores(&data);
    let service = Arc::new(
        NotesService::new(
            NotesStore::new(&root, writable.clone()),
            MetaStore::open(&data.join(META_FILE), writes),
            CategoryStore::open(&data.join(CATEGORIES_FILE), writes),
            marks,
            templates,
        )
        .with_history(HistoryStore::open(&data.join(HISTORY_DIR))),
    );
    let store = LockedStore::new(&root, &data, writable.clone())
        .with_history(service.history_handle())
        .with_lock_wait(Duration::from_millis(50));
    let plain = PlainSide {
        service: service.clone(),
        sets: Arc::new(SetStore::open(&data.join(SETS_FILE), writes)),
        reminders: Arc::new(StateStore::open(&data.join(STATE_FILE), writes)),
    };
    let shell = Arc::new(shell);
    let time = Arc::new(AtomicU64::new(0));
    let clock = time.clone();
    let asked_time: Arc<Mutex<Option<TimeHook>>> = Arc::default();
    let asked = asked_time.clone();
    let notes = LockedNotes::new(store, plain, &root, &data, IdleLimit::Five, shell.clone())
        .with_clock(move || {
            // Taken out while it runs: it may ask for the time itself.
            let hook = lock(&asked).take();
            if let Some(hook) = hook {
                if !hook() {
                    *lock(&asked) = Some(hook);
                }
            }
            let monotonic = clock.load(Ordering::SeqCst);
            Now {
                monotonic,
                wall: 1_700_000_000_000 + monotonic,
            }
        });
    notes.set_names("Conflict", "Untitled");
    notes.start();
    App {
        shell,
        time,
        asked_time,
        writable,
        notes: Arc::new(notes),
        service,
    }
}

/// The groups a set-up asks for.
fn groups(set_up: &SetUp) -> [String; 2] {
    let groups: Vec<&str> = set_up.code.split('-').collect();
    set_up.asked.map(|at| groups[at].to_owned())
}

fn typed(groups: &[String; 2]) -> [&str; 2] {
    [&groups[0], &groups[1]]
}

impl World {
    /// Set up and unlocked.
    fn new(name: &str) -> Self {
        Self::with(name, FakeShell::default())
    }

    fn with(name: &str, shell: FakeShell) -> Self {
        let dir = TempDir::new(name);
        let app = start(&dir, shell);
        let set_up = app.notes.begin_set_up(false).unwrap();
        let open = app.notes.finish_set_up(typed(&groups(&set_up))).unwrap();
        app.shell.take();
        Self {
            dir,
            app,
            session: open.session,
            vault: VaultId::from_hex(&open.vault).unwrap(),
            code: set_up.code,
        }
    }

    fn notes(&self) -> &LockedNotes {
        &self.app.notes
    }

    fn unlock(&mut self) -> Unlocked {
        let open = self.notes().unlock_with_code(None, &self.code).unwrap();
        self.session = open.session;
        open
    }

    fn lock(&self) {
        assert!(self.lock_for(LockReason::Quit));
        assert_eq!(self.status().phase, Phase::Locked);
    }

    /// The time stands still in these tests, so every window answers.
    fn lock_for(&self, reason: LockReason) -> bool {
        self.notes().lock(reason);
        let stickies = self.notes().stickies();
        let labels = stickies.iter().map(|sticky| sticky.label.as_str());
        for label in labels.chain([HUB]) {
            self.notes()
                .handed_over(
                    self.session,
                    label,
                    Some(self.notes().opening_of(label)),
                    None,
                )
                .unwrap();
        }
        self.notes().lock_and_wait(reason)
    }

    fn file(&self, id: &str) -> std::path::PathBuf {
        let vault = self.dir.path().join("notes").join(LOCKED_DIR);
        vault.join(self.vault.to_hex()).join(format!("{id}.note"))
    }

    /// Another computer on the same folder, its notes open.
    fn other_pc(&self) -> (App, u64) {
        let app = start_with(&self.dir, "other-data", FakeShell::default());
        let vault = self.vault.to_hex();
        let open = app
            .notes
            .unlock_with_code(Some(&vault), &self.code)
            .unwrap();
        app.notes.allow_writing(open.session).unwrap();
        (app, open.session)
    }

    fn status(&self) -> Status {
        self.notes().status().unwrap()
    }

    /// A note open in the notes area.
    fn note(&self) -> String {
        let id = self
            .notes()
            .create(self.session, TITLE, TEXT, COLOR)
            .unwrap();
        self.notes().open(self.session, HUB, &id).unwrap();
        id
    }

    fn text(&self, id: &str) -> String {
        let note = self.notes().open(self.session, HUB, id).unwrap();
        note.text.to_string()
    }

    /// Titles and texts of all notes, sorted.
    fn all(&self) -> Vec<(String, String)> {
        let list = self.notes().list(self.session).unwrap();
        let mut all: Vec<_> = list
            .rows
            .iter()
            .map(|row| (row.title.to_string(), self.text(&row.id)))
            .collect();
        all.sort();
        all
    }

    fn data(&self) -> std::path::PathBuf {
        self.dir.path().join("data")
    }

    fn rescue_dir(&self) -> std::path::PathBuf {
        self.data().join(RESCUE_DIR).join(self.vault.to_hex())
    }

    /// Neither the vault nor the rescue folder takes a text.
    fn no_disk(&self) {
        self.app.writable.store(false, Ordering::SeqCst);
        fs::create_dir_all(self.data().join(RESCUE_DIR)).unwrap();
        fs::write(self.rescue_dir(), b"in the way").unwrap();
    }

    fn disk_again(&self) {
        self.app.writable.store(true, Ordering::SeqCst);
        fs::remove_file(self.rescue_dir()).unwrap();
    }

    fn at(&self, millis: u64) {
        self.app.time.store(millis, Ordering::SeqCst);
    }

    fn assert_no_plaintext(&self) {
        for (path, bytes) in snapshot(self.dir.path()) {
            let text = String::from_utf8_lossy(&bytes).to_lowercase();
            assert!(!text.contains("marker"), "{path:?}");
        }
    }
}

fn code<T>(answer: Result<T, SessionError>) -> &'static str {
    match answer {
        Ok(_) => "ok",
        Err(error) => error.code(),
    }
}

// ----- Set-up ----------------------------------------------------------------------------------

#[test]
fn a_set_up_ends_open_and_the_code_opens_the_notes_again() {
    let mut w = World::new("session-set-up");
    let status = w.status();
    assert_eq!(status.phase, Phase::Unlocked);
    assert_eq!(status.session, Some(w.session));
    let vault = w.vault.to_hex();
    assert_eq!(status.home, Home::Ready { vault });
    assert!(!status.setting_up);
    assert_eq!(code(w.notes().set_up_code()), NO_SET_UP_CODE);
    let id = w.note();
    let before = w.session;
    w.lock();
    let status = w.status();
    assert_eq!((status.session, status.notes), (None, 1));
    w.unlock();
    assert_ne!(w.session, before);
    assert_eq!(w.text(&id), TEXT);
    w.assert_no_plaintext();
    assert_eq!(code(w.notes().begin_set_up(false)), BUSY_CODE);
    w.lock();
    assert_eq!(code(w.notes().begin_set_up(false)), EXISTS_CODE);
}

#[test]
fn a_wrong_group_keeps_the_set_up_and_a_lock_ends_it() {
    let dir = TempDir::new("session-set-up-lock");
    let app = start(&dir, FakeShell::default());
    let set_up = app.notes.begin_set_up(false).unwrap();
    let wrong = app.notes.finish_set_up(["0000", "0000"]);
    assert_eq!(code(wrong), slots::GROUPS_DIFFER);
    assert_eq!(*app.notes.set_up_code().unwrap(), *set_up.code);
    assert!(app.notes.status().unwrap().setting_up);
    app.shell.take();
    app.notes.lock(LockReason::Session);
    assert_eq!(
        app.shell.take(),
        ["cover", "cancel", "cancel", "clipboard", "cover"]
    );
    let right = groups(&set_up);
    assert_eq!(code(app.notes.finish_set_up(typed(&right))), NO_SET_UP_CODE);
    assert_eq!(app.notes.status().unwrap().home, Home::None);
}

#[test]
fn nothing_unlocks_while_windows_does_not_say_when_the_screen_is_locked() {
    let w = World::new("session-unwatched");
    w.lock();
    w.app.shell.unwatched.store(true, Ordering::SeqCst);
    let answer = w.notes().unlock_with_code(None, &w.code);
    assert_eq!(code(answer), NOT_WATCHED_CODE);
    assert_eq!(code(w.notes().begin_set_up(false)), NOT_WATCHED_CODE);
    assert_eq!(w.status().phase, Phase::Locked);
    assert!(!w.status().watched);
}

#[test]
fn the_code_of_project_notes_is_no_key_to_locked_ones() {
    let w = World::new("session-project");
    w.lock();
    let fresh = TempDir::new("session-project-other");
    let locked = LOCKED_DIR;
    let (from, to) = (
        w.dir.path().join("notes").join(locked),
        fresh.path().join("notes").join(locked),
    );
    let vault = w.vault.to_hex();
    fs::create_dir_all(to.join(&vault)).unwrap();
    fs::copy(
        from.join(&vault).join("vault.json"),
        to.join(&vault).join("vault.json"),
    )
    .unwrap();
    let shell = FakeShell::default();
    lock(&shell.projects).push(w.vault);
    let app = start(&fresh, shell);
    let answer = app.notes.unlock_with_code(Some(&vault), &w.code);
    assert_eq!(code(answer), FOREIGN_CODE);
    lock(&app.shell.projects).clear();
    app.notes.unlock_with_code(Some(&vault), &w.code).unwrap();
}

// ----- Unlocking and locking -----------------------------------------------------------------------

#[test]
fn a_wrong_code_leaves_everything_locked() {
    let w = World::new("session-wrong-code");
    w.lock();
    let other = NewVault::generate().unwrap().code();
    let answer = w.notes().unlock_with_code(None, &other);
    assert_eq!(code(answer), slots::WRONG_CODE);
    assert_eq!(w.status().phase, Phase::Locked);
    w.notes().unlock_with_code(None, &w.code).unwrap();
    let again = w.notes().unlock_with_code(None, &w.code);
    assert_eq!(code(again), BUSY_CODE);
}

#[test]
fn the_device_opens_the_notes_and_is_warned_about_first() {
    let shell = FakeShell {
        unconfirmed: true,
        ..FakeShell::default()
    };
    let mut w = World::with("session-device", shell);
    let answer = w.notes().unlock_with_device(None);
    assert_eq!(code(answer), "no-device-slot");
    let offer = w.notes().prepare_device(w.session).unwrap();
    assert_eq!(offer.hardware, Hardware::Unconfirmed);
    let refused = w.notes().add_device(w.session, false);
    assert_eq!(code(refused), "device-hardware-unconfirmed");
    w.notes().prepare_device(w.session).unwrap();
    w.notes().add_device(w.session, true).unwrap();
    assert!(w.status().vaults[0].device);
    w.lock();
    w.session = w.notes().unlock_with_device(None).unwrap().session;
    w.note();
    w.notes().remove_device(w.session).unwrap();
    assert!(!w.status().vaults[0].device);
    assert!(lock(&w.app.shell.keys).is_empty());
}

#[test]
fn a_lock_during_the_prompt_wins() {
    let w = World::new("session-prompt");
    w.notes().prepare_device(w.session).unwrap();
    w.notes().add_device(w.session, false).unwrap();
    w.lock();
    w.app.shell.take();
    let notes = w.app.notes.clone();
    *lock(&w.app.shell.prompt) = Some(Box::new(move || notes.lock(LockReason::Session)));
    assert_eq!(code(w.notes().unlock_with_device(None)), LATE_CODE);
    assert_eq!(w.status().phase, Phase::Locked);
    assert_eq!(w.app.shell.take().last().unwrap(), "cover");
}

/// T3: the windows show text again only together with the state's change, and whoever locks covers
/// them once more after the state is locked.
#[test]
fn a_lock_while_the_windows_uncover_wins() {
    let w = World::new("session-uncover");
    w.lock();
    let locking = hold_uncover(&w);
    let answer = w.notes().unlock_with_code(None, &w.code);
    locking.lock().unwrap().take().unwrap().join().unwrap();
    w.notes().tick();
    assert_eq!(w.status().phase, Phase::Locked);
    if let Ok(open) = answer {
        assert_eq!(code(w.notes().list(open.session)), LATE_CODE);
    }
    assert_eq!(covering(&w), ["uncover", "cover", "cover"]);
}

#[test]
fn a_lock_while_a_set_up_uncovers_wins() {
    let dir = TempDir::new("session-set-up-uncover");
    let app = start(&dir, FakeShell::default());
    let w = World {
        dir,
        app,
        session: 0,
        vault: VaultId::generate(&mut hangar_team_crypto::OsEntropy).unwrap(),
        code: Zeroizing::default(),
    };
    let locking = hold_uncover(&w);
    let answer = w.notes().begin_set_up(false);
    locking.lock().unwrap().take().unwrap().join().unwrap();
    assert!(!w.status().setting_up);
    if let Ok(set_up) = answer {
        assert!(w.notes().finish_set_up(typed(&groups(&set_up))).is_err());
    }
    assert_eq!(covering(&w), ["uncover", "cover", "cover"]);
}

/// The other order: covered, unlocked, locked. The cover from before does not count any more.
#[test]
fn an_unlock_between_the_cover_and_the_lock_is_covered_again() {
    let w = World::new("session-cover-unlock");
    w.lock();
    w.app.shell.take();
    let (notes, code) = (w.app.notes.clone(), w.code.clone());
    *lock(&w.app.shell.covering) = Some(Box::new(move || {
        notes.unlock_with_code(None, &code).unwrap();
    }));
    w.notes().lock(LockReason::Session);
    assert_eq!(covering(&w), ["cover", "uncover", "cover"]);
    // And a set-up in between, for which the state has nothing to lock.
    w.app.shell.take();
    let dir = TempDir::new("session-cover-set-up");
    let app = start(&dir, FakeShell::default());
    let notes = app.notes.clone();
    *lock(&app.shell.covering) = Some(Box::new(move || {
        notes.begin_set_up(false).unwrap();
    }));
    app.notes.lock(LockReason::Session);
    assert_eq!(app.shell.take().last().unwrap(), "cover");
    assert!(!app.notes.status().unwrap().setting_up);
}

/// While the windows are told to show text again, somebody locks on another thread, and cannot get
/// past the state before they were told.
fn hold_uncover(w: &World) -> Arc<Mutex<Option<std::thread::JoinHandle<()>>>> {
    w.app.shell.take();
    let running = Arc::new(Mutex::new(None));
    let (notes, handle) = (w.app.notes.clone(), running.clone());
    *lock(&w.app.shell.uncovering) = Some(Box::new(move || {
        let (tell, told) = std::sync::mpsc::channel();
        let notes = notes.clone();
        *lock(&handle) = Some(std::thread::spawn(move || {
            notes.lock(LockReason::Session);
            let _ = tell.send(());
        }));
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err());
    }));
    running
}

/// What the windows were told about their cover, in order.
fn covering(w: &World) -> Vec<String> {
    let mut calls = w.app.shell.take();
    calls.retain(|call| call == "cover" || call == "uncover");
    calls
}

#[test]
fn locking_covers_first_and_writes_what_was_typed() {
    let mut w = World::new("session-lock-order");
    let id = w.note();
    w.notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), "typed")
        .unwrap();
    w.app.shell.take();
    w.notes().lock(LockReason::Person);
    assert_eq!(
        w.app.shell.take(),
        ["cover", "cancel", "cover", "cancel", "clipboard"]
    );
    assert_eq!(w.status().phase, Phase::Locking);
    assert_eq!(code(w.notes().list(w.session)), LATE_CODE);
    // The page hands over what was typed since.
    w.notes()
        .handed_over(
            w.session,
            HUB,
            Some(w.notes().opening_of(HUB)),
            Some("typed last"),
        )
        .unwrap();
    w.notes().tick();
    assert_eq!(w.status().phase, Phase::Locked);
    assert_eq!(w.status().news, News::default());
    assert!(w.app.shell.take().is_empty());
    w.unlock();
    assert_eq!(w.text(&id), "typed last");
}

#[test]
fn a_window_that_does_not_answer_is_destroyed_and_it_is_told() {
    let mut w = World::new("session-unanswered");
    let id = w.note();
    w.notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), "typed")
        .unwrap();
    w.notes().lock(LockReason::Person);
    w.at(2_100);
    w.notes().tick();
    assert_eq!(w.status().phase, Phase::Locked);
    assert_eq!(w.app.shell.take().last().unwrap(), "destroy hub");
    assert!(w.status().news.characters_missing);
    let late = w
        .notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), "too late");
    assert_eq!(code(late), LATE_CODE);
    w.unlock();
    assert_eq!(w.text(&id), "typed");
    w.notes().news_read();
    assert!(!w.status().news.characters_missing);
}

#[test]
fn the_time_limit_loses_no_text_and_only_the_person_moves_it() {
    let mut w = World::new("session-idle");
    let id = w.note();
    w.at(4 * MINUTE);
    w.notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), "still here")
        .unwrap();
    w.at(8 * MINUTE);
    // Neither the list, which the app may ask for itself, nor the state counts as the person.
    w.notes().list(w.session).unwrap();
    w.status();
    w.at(9 * MINUTE + 1);
    let late = w.notes().draft(
        w.session,
        HUB,
        w.notes().opening_of(HUB),
        "right after the limit",
    );
    assert_eq!(code(late), LATE_CODE);
    assert_eq!(w.app.shell.take()[0], "cover");
    w.notes()
        .handed_over(w.session, HUB, Some(w.notes().opening_of(HUB)), None)
        .unwrap();
    w.notes().tick();
    assert_eq!(w.status().phase, Phase::Locked);
    w.unlock();
    assert_eq!(w.text(&id), "right after the limit");
    assert!(!w.status().news.characters_missing);
}

#[test]
fn whoever_waits_for_a_lock_also_waits_for_the_disk() {
    let mut w = World::new("session-wait");
    let id = w.note();
    w.notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), "typed")
        .unwrap();
    std::thread::scope(|scope| {
        let notes = w.notes();
        let session = w.session;
        let time = &w.app.time;
        let ticker = scope.spawn(move || notes.wait_and_tick());
        scope.spawn(move || {
            // On and on: how late the lock begins is the machine's matter.
            while notes.is_open(session) || notes.status().unwrap().phase != Phase::Locked {
                std::thread::sleep(Duration::from_millis(20));
                time.fetch_add(100, Ordering::SeqCst);
            }
            // Too late, or just in time: both are fine.
            let _ = notes.handed_over(session, HUB, Some(notes.opening_of(HUB)), None);
        });
        assert!(notes.lock_and_wait(LockReason::Standby));
        ticker.join().unwrap();
    });
    assert_eq!(w.status().phase, Phase::Locked);
    w.unlock();
    assert_eq!(w.text(&id), "typed");
}

// ----- No disk ---------------------------------------------------------------------------------------

#[test]
fn a_text_no_disk_takes_waits_sealed_and_comes_back() {
    let mut w = World::new("session-no-disk");
    let id = w.note();
    w.notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), "marker typed")
        .unwrap();
    w.no_disk();
    assert!(!w.lock_for(LockReason::Person));
    assert!(w.status().news.waiting_for_disk);
    w.notes().do_chores();
    assert!(w.status().news.waiting_for_disk);
    // The vault cannot be written, but the data folder can: a rescue file.
    fs::remove_file(w.rescue_dir()).unwrap();
    w.notes().do_chores();
    assert!(!w.status().news.waiting_for_disk);
    w.assert_no_plaintext();
    let trouble = w.unlock();
    assert_eq!(trouble.trouble, Some(crate::notes::READ_ONLY_CODE));
    w.app.writable.store(true, Ordering::SeqCst);
    w.notes().do_chores();
    assert_eq!(w.status().news.recovered, 1);
    assert_eq!(w.text(&id), TEXT);
    let texts: Vec<_> = w.all().into_iter().map(|(_, text)| text).collect();
    assert_eq!(texts.len(), 2);
    assert!(texts.contains(&"marker typed".to_owned()));
}

#[test]
fn a_note_whose_text_still_waits_does_not_open_or_leave() {
    let w = World::new("session-waits");
    let id = w.note();
    w.no_disk();
    w.notes()
        .close(
            w.session,
            HUB,
            w.notes().opening_of(HUB),
            Some("marker typed"),
        )
        .unwrap();
    assert!(w.status().news.waiting_for_disk);
    assert_eq!(code(w.notes().open(w.session, HUB, &id)), UNSAVED_CODE);
    assert_eq!(code(w.notes().remove_lock(w.session, &id)), UNSAVED_CODE);
    w.disk_again();
    assert_eq!(w.text(&id), "marker typed");
}

#[test]
fn a_save_that_fails_keeps_the_text_in_the_window() {
    let w = World::new("session-save-fails");
    let id = w.note();
    w.app.writable.store(false, Ordering::SeqCst);
    let failed = w
        .notes()
        .save(w.session, HUB, w.notes().opening_of(HUB), Some("typed"));
    assert_eq!(code(failed), crate::notes::READ_ONLY_CODE);
    assert!(!w.rescue_dir().exists());
    w.app.writable.store(true, Ordering::SeqCst);
    let saved = w
        .notes()
        .save(w.session, HUB, w.notes().opening_of(HUB), None)
        .unwrap();
    assert_eq!(saved, SaveView::Saved);
    assert_eq!(w.text(&id), "typed");
}

#[test]
fn a_lock_while_a_save_writes_loses_no_text() {
    for fails in [false, true] {
        let mut w = World::new("session-lock-in-save");
        let id = w.note();
        let notes = w.app.notes.clone();
        let session = w.session;
        let mut first = true;
        let hook = move |name: &'static str, _: &std::path::Path| {
            if name == "over-write" && std::mem::take(&mut first) {
                notes.lock(LockReason::Session);
                notes
                    .handed_over(session, HUB, Some(notes.opening_of(HUB)), None)
                    .unwrap();
                notes.tick();
                if fails {
                    return Err(LockedError::Busy);
                }
            }
            Ok(())
        };
        let answer = with_hook(hook, || {
            w.notes()
                .save(session, HUB, w.notes().opening_of(HUB), Some("typed"))
        });
        assert_eq!(answer.is_err(), fails);
        assert_eq!(w.status().phase, Phase::Locked);
        assert!(!w.status().news.waiting_for_disk);
        w.unlock();
        assert_eq!(w.text(&id), "typed", "{fails}");
        assert_eq!(w.all().len(), 1);
    }
}

// ----- Texts -------------------------------------------------------------------------------------------

#[test]
fn saving_goes_on_with_the_newest_file() {
    let w = World::new("session-saves");
    let id = w.note();
    for text in ["one", "two", "three"] {
        let saved = w
            .notes()
            .save(w.session, HUB, w.notes().opening_of(HUB), Some(text))
            .unwrap();
        assert_eq!(saved, SaveView::Saved);
    }
    w.notes().rename(w.session, &id, "Other").unwrap();
    w.notes()
        .set_color(w.session, &id, NoteColor::default())
        .unwrap();
    // The same view goes on without a second note.
    let saved = w
        .notes()
        .save(w.session, HUB, w.notes().opening_of(HUB), Some("four"))
        .unwrap();
    assert_eq!(saved, SaveView::Saved);
    assert_eq!(w.all(), [("Other".to_owned(), "four".to_owned())]);
}

#[test]
fn a_rename_keeps_what_was_typed_meanwhile() {
    let w = World::new("session-rename");
    let id = w.note();
    w.notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), "typed")
        .unwrap();
    w.notes().rename(w.session, &id, "Other").unwrap();
    assert_eq!(w.all(), [("Other".to_owned(), "typed".to_owned())]);
}

#[test]
fn after_a_change_from_outside_the_window_goes_on_with_the_second_note() {
    let w = World::new("session-copy");
    let id = w.note();
    let file = w
        .dir
        .path()
        .join("notes")
        .join(LOCKED_DIR)
        .join(w.vault.to_hex())
        .join(format!("{id}.note"));
    let first = fs::read(&file).unwrap();
    w.notes()
        .save(w.session, HUB, w.notes().opening_of(HUB), Some("newer"))
        .unwrap();
    // A sync brings the older file back.
    fs::write(&file, first).unwrap();
    let saved = w
        .notes()
        .save(w.session, HUB, w.notes().opening_of(HUB), Some("typed"))
        .unwrap();
    let SaveView::SavedAsCopy { id: copy } = saved else {
        panic!("saved over the other text");
    };
    assert_ne!(copy, id);
    let saved = w
        .notes()
        .save(w.session, HUB, w.notes().opening_of(HUB), Some("typed on"))
        .unwrap();
    assert_eq!(saved, SaveView::Saved);
    assert_eq!(w.text(&copy), "typed on");
    let old = w.notes().open(w.session, HUB, &id).unwrap();
    assert_eq!(old.freshness, Freshness::Older);
    w.notes().accept(w.session, &id, &old.version).unwrap();
    let now = w.notes().open(w.session, HUB, &id).unwrap();
    assert_eq!(now.freshness, Freshness::Current);
}

#[test]
fn a_search_finds_titles_and_texts_and_nothing_once_locked() {
    let w = World::new("session-search");
    let id = w.note();
    w.notes().create(w.session, "Other", "else", COLOR).unwrap();
    for query in ["MARKER-title", "body-91C4"] {
        assert_eq!(
            w.notes().search(w.session, query).unwrap(),
            std::slice::from_ref(&id)
        );
    }
    assert!(w.notes().search(w.session, "  ").unwrap().is_empty());
    assert!(w.notes().search(w.session, "nowhere").unwrap().is_empty());
    w.lock();
    assert_eq!(code(w.notes().search(w.session, "marker")), LATE_CODE);
    w.assert_no_plaintext();
}

#[test]
fn earlier_versions_are_listed_read_and_brought_back() {
    let w = World::new("session-versions");
    let id = w.note();
    w.notes()
        .save(w.session, HUB, w.notes().opening_of(HUB), Some("second"))
        .unwrap();
    let view = w.notes().versions(w.session, &id).unwrap();
    assert!(view.enabled);
    assert_eq!(view.versions.len(), 1);
    assert!(!view.versions[0].same);
    let old = view.versions[0].id.clone();
    let text = w.notes().read_version(w.session, &id, &old).unwrap();
    assert_eq!(*text.text, TEXT);
    let saved = w.notes().restore_version(w.session, &id, &old).unwrap();
    assert_eq!(saved, SaveView::Saved);
    assert_eq!(w.text(&id), TEXT);
    let after = w.notes().versions(w.session, &id).unwrap().versions;
    assert_eq!(after.len(), 2);
    // Versions of a note, and only while unlocked.
    assert_eq!(
        code(w.notes().read_version(w.session, &id, "../other")),
        crate::fsio::StorageCode::NotFound.as_str()
    );
    w.lock();
    assert_eq!(code(w.notes().versions(w.session, &id)), LATE_CODE);
    w.assert_no_plaintext();
}

#[test]
fn the_trash_takes_gives_back_and_deletes() {
    let w = World::new("session-trash");
    let id = w.note();
    w.notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), "typed")
        .unwrap();
    w.notes().delete(w.session, &id).unwrap();
    assert!(w.all().is_empty());
    let trash = w.notes().trash(w.session).unwrap();
    assert_eq!(*trash[0].title, TITLE);
    let back = w.notes().restore(w.session, &id).unwrap();
    assert_eq!(w.text(&back), "typed");
    w.notes().delete(w.session, &back).unwrap();
    w.notes().purge(w.session, &back).unwrap();
    assert!(w.notes().trash(w.session).unwrap().is_empty());
}

// ----- Refused --------------------------------------------------------------------------------------------

/// Every call that needs the key, with another session, a session that ended, and none at all.
#[test]
fn a_call_from_another_session_is_refused() {
    let mut w = World::new("session-refused");
    let id = w.note();
    let ended = w.session;
    let refused = |n: &LockedNotes, session: u64| {
        let general = NoteFolder::general();
        let answers = [
            code(n.input(session)),
            code(n.list(session)),
            code(n.search(session, "x")),
            code(n.open(session, HUB, &id)),
            code(n.draft(session, HUB, n.opening_of(HUB), "x")),
            code(n.save(session, HUB, n.opening_of(HUB), Some("x"))),
            code(n.close(session, HUB, n.opening_of(HUB), Some("x"))),
            code(n.create(session, "x", "x", COLOR)),
            code(n.rename(session, &id, "x")),
            code(n.set_color(session, &id, COLOR)),
            code(n.accept(session, &id, "x")),
            code(n.delete(session, &id)),
            code(n.trash(session)),
            code(n.restore(session, &id)),
            code(n.purge(session, &id)),
            code(n.versions(session, &id)),
            code(n.read_version(session, &id, "x")),
            code(n.restore_version(session, &id, "x")),
            code(n.to_desktop(session, &id)),
            code(n.lock_note(session, &general, &id)),
            code(n.remove_lock(session, &id)),
            code(n.allow_writing(session)),
            code(n.reinstate(session)),
            code(n.prepare_device(session)),
            code(n.add_device(session, true)),
            code(n.remove_device(session)),
        ];
        for (at, answer) in answers.iter().enumerate() {
            assert!(
                [LATE_CODE, crate::vault::LOCKED_CODE].contains(answer),
                "{at}: {answer}"
            );
        }
        assert!(!n.is_open(session));
    };
    refused(w.notes(), ended + 1);
    w.lock();
    refused(w.notes(), ended);
    w.unlock();
    refused(w.notes(), ended);
    assert_eq!(w.all(), [(TITLE.to_owned(), TEXT.to_owned())]);
}

#[test]
fn answers_and_errors_show_nothing_when_printed() {
    let w = World::new("session-debug");
    w.note();
    let printed = format!("{:?} {:?}", w.notes(), w.status());
    assert!(!printed.to_lowercase().contains("marker"));
    assert!(!printed.contains(&*w.code));
}

// ----- On the desktop -----------------------------------------------------------------------------------------

#[test]
fn a_sticky_note_opens_its_own_note_only_and_comes_back_covered() {
    let mut w = World::new("session-sticky");
    let id = w.note();
    let other = w.notes().create(w.session, "Other", "else", COLOR).unwrap();
    w.notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), "typed")
        .unwrap();
    let sticky = w.notes().to_desktop(w.session, &id).unwrap();
    assert_eq!(w.notes().to_desktop(w.session, &id).unwrap(), sticky);
    let note = w.notes().open_sticky(w.session, &sticky.label).unwrap();
    assert_eq!(
        (note.id.as_str(), note.text.as_str()),
        (id.as_str(), "typed")
    );
    // One window per note.
    assert_eq!(code(w.notes().open(w.session, HUB, &id)), ELSEWHERE_CODE);
    w.notes().open(w.session, HUB, &other).unwrap();
    // A label nobody gave out shows nothing.
    assert_eq!(
        code(w.notes().open_sticky(w.session, "locked-note-99")),
        crate::fsio::StorageCode::NotFound.as_str()
    );
    let bounds = Bounds {
        x: 1.0,
        y: 2.0,
        width: 300.0,
        height: 200.0,
    };
    w.notes().place_stickies(&[(sticky.label.clone(), bounds)]);
    w.notes()
        .save(
            w.session,
            &sticky.label,
            w.notes().opening_of(&sticky.label),
            Some("on the desktop"),
        )
        .unwrap();
    w.lock();
    w.assert_no_plaintext();
    assert_eq!(
        w.notes().sticky_status(&sticky.label).unwrap().session,
        None
    );
    assert_eq!(
        code(w.notes().open_sticky(w.session, &sticky.label)),
        LATE_CODE
    );

    w.app = start(&w.dir, FakeShell::default());
    let [back] = &w.notes().stickies()[..] else {
        panic!("not one sticky note");
    };
    assert_eq!(back.bounds, Some(bounds));
    let label = back.label.clone();
    w.unlock();
    let note = w.notes().open_sticky(w.session, &label).unwrap();
    assert_eq!(note.text.as_str(), "on the desktop");
    w.notes()
        .close_sticky(
            Some(w.session),
            &label,
            Some(w.notes().opening_of(&label)),
            Some("closed"),
        )
        .unwrap();
    assert!(w.notes().stickies().is_empty());
    assert_eq!(w.text(&id), "closed");
}

#[test]
fn a_damaged_list_of_the_desktop_costs_no_start() {
    let w = World::new("session-desk-damaged");
    let entry = |vault: &str, id: &str| serde_json::json!({ "vault": vault, "id": id });
    let vault = w.vault.to_hex();
    let good = "0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d";
    let notes = [entry("x", good), entry(&vault, "../x"), entry(&vault, good)];
    let text = serde_json::json!({ "v": 1, "notes": notes }).to_string();
    for (text, count) in [(text.as_str(), 1), ("no json", 0)] {
        fs::write(w.data().join(DESK_FILE), text).unwrap();
        let app = start(&w.dir, FakeShell::default());
        assert_eq!(app.notes.stickies().len(), count);
    }
}

#[test]
fn deleting_a_note_takes_its_window_away() {
    let w = World::new("session-sticky-delete");
    let id = w.note();
    let sticky = w.notes().to_desktop(w.session, &id).unwrap();
    w.notes().open_sticky(w.session, &sticky.label).unwrap();
    w.notes().delete(w.session, &id).unwrap();
    assert!(w.notes().stickies().is_empty());
    let destroyed = format!("destroy {}", sticky.label);
    assert!(w.app.shell.take().contains(&destroyed));
}

// ----- Starting over ----------------------------------------------------------------------------

/// The person has neither the code nor the device's sign-in any more.
impl World {
    fn old_folder(&self) -> std::path::PathBuf {
        let locked = self.dir.path().join("notes").join(LOCKED_DIR);
        locked.join(self.vault.to_hex())
    }

    fn start_over(&self) -> (SetUp, Unlocked) {
        let set_up = self.notes().begin_set_up(true).unwrap();
        let open = self.notes().finish_set_up(typed(&groups(&set_up)));
        (set_up, open.unwrap())
    }

    fn trust(&self, vault: &str) -> Trust {
        let status = self.status();
        let row = status.vaults.iter().find(|row| row.vault == vault);
        row.unwrap().trust
    }
}

fn home_of(notes: &LockedNotes) -> Home {
    notes.status().unwrap().home
}

fn ready(vault: &VaultId) -> Home {
    Home::Ready {
        vault: vault.to_hex(),
    }
}

#[test]
fn starting_over_leaves_the_old_notes_where_they_are_for_their_code() {
    let w = World::new("session-over");
    w.note();
    assert_eq!(code(w.notes().begin_set_up(true)), BUSY_CODE);
    w.lock();
    let old = w.vault.to_hex();
    let before = snapshot(&w.old_folder());
    assert_eq!(code(w.notes().begin_set_up(false)), EXISTS_CODE);

    let (set_up, open) = w.start_over();
    assert_ne!(open.vault, old);
    let new = VaultId::from_hex(&open.vault).unwrap();
    assert_eq!(home_of(w.notes()), ready(&new));
    assert_eq!((w.trust(&old), w.status().notes), (Trust::ReadOnly, 0));
    w.notes().create(open.session, "new", "new", COLOR).unwrap();
    assert!(w.notes().lock_and_wait(LockReason::Quit));

    // The old code turns up: its notes can be read, and new ones still go to the new place.
    let old_open = w.notes().unlock_with_code(Some(&old), &w.code).unwrap();
    let list = w.notes().list(old_open.session).unwrap();
    assert_eq!(list.rows.len(), 1);
    let id = &list.rows[0].id;
    let note = w.notes().open(old_open.session, HUB, id).unwrap();
    assert_eq!(*note.text, *TEXT);
    let refused = w.notes().create(old_open.session, "no", "no", COLOR);
    assert_eq!(code(refused), LockedError::Unconfirmed.code());
    assert_eq!(home_of(w.notes()), ready(&new));
    assert_eq!(snapshot(&w.old_folder()), before);
    // Only the person's word makes the old place the one for new notes again; the new one stays.
    w.notes().allow_writing(old_open.session).unwrap();
    assert_eq!(home_of(w.notes()), ready(&w.vault));
    assert_eq!(w.trust(&open.vault), Trust::Writable);
    w.notes()
        .close(old_open.session, HUB, w.notes().opening_of(HUB), None)
        .unwrap();
    w.notes().lock(LockReason::Quit);
    w.notes()
        .handed_over(old_open.session, HUB, Some(w.notes().opening_of(HUB)), None)
        .unwrap();
    assert!(w.notes().lock_and_wait(LockReason::Quit));
    let vault = Some(open.vault.as_str());
    let new_open = w.notes().unlock_with_code(vault, &set_up.code).unwrap();
    assert_eq!(w.notes().list(new_open.session).unwrap().rows.len(), 1);
}

#[test]
fn starting_over_without_finishing_changes_nothing() {
    let mut w = World::new("session-over-cancel");
    let id = w.note();
    w.lock();
    let before = snapshot(w.dir.path());
    for cancel in [true, false] {
        w.notes().begin_set_up(true).unwrap();
        let wrong = w.notes().finish_set_up(["0000", "0000"]);
        assert_eq!(code(wrong), slots::GROUPS_DIFFER);
        assert_eq!(home_of(w.notes()), ready(&w.vault));
        if cancel {
            w.notes().cancel_set_up();
        } else {
            w.notes().lock(LockReason::Session);
        }
        assert!(!w.status().setting_up);
        assert_eq!(snapshot(w.dir.path()), before);
    }
    w.unlock();
    assert_eq!(w.text(&id), TEXT);
}

#[test]
fn a_crash_while_starting_over_keeps_the_old_place() {
    let mut crashes = 0;
    loop {
        let w = World::new("session-over-crash");
        w.note();
        w.lock();
        let before = snapshot(&w.old_folder());
        let set_up = w.notes().begin_set_up(true).unwrap();
        let mut left = crashes;
        let hook = move |_: &'static str, _: &std::path::Path| {
            assert!(left > 0, "crash");
            left -= 1;
            Ok(())
        };
        let finish = || w.notes().finish_set_up(typed(&groups(&set_up)));
        let run = std::panic::AssertUnwindSafe(|| with_hook(hook, finish));
        let ended = std::panic::catch_unwind(run).is_ok();
        // Started again: nothing in memory is left.
        let app = start(&w.dir, FakeShell::default());
        assert_eq!(snapshot(&w.old_folder()), before);
        if ended {
            assert_ne!(home_of(&app.notes), ready(&w.vault));
            break;
        }
        assert_eq!(home_of(&app.notes), ready(&w.vault), "{crashes}");
        let open = app.notes.unlock_with_code(None, &w.code).unwrap();
        assert_eq!(open.vault, w.vault.to_hex());
        app.notes.create(open.session, "a", "b", COLOR).unwrap();
        assert!(app.notes.lock_and_wait(LockReason::Quit));
        // And it can be started anew.
        let set_up = app.notes.begin_set_up(true).unwrap();
        app.notes.finish_set_up(typed(&groups(&set_up))).unwrap();
        assert_ne!(home_of(&app.notes), ready(&w.vault));
        crashes += 1;
    }
    // Before the file, before the trust and before the entry.
    assert_eq!(crashes, 3);
}

#[test]
fn a_place_that_is_gone_or_a_list_nobody_can_read_can_be_started_over() {
    for damage in ["folder", "vault.json", "list"] {
        let w = World::new("session-over-damaged");
        w.note();
        w.lock();
        match damage {
            "folder" => fs::remove_dir_all(w.old_folder()).unwrap(),
            "vault.json" => fs::write(w.old_folder().join("vault.json"), b"{").unwrap(),
            _ => fs::write(w.data().join("locked-vaults.json"), b"{").unwrap(),
        }
        assert!(matches!(home_of(w.notes()), Home::Trouble { .. }));
        assert_ne!(code(w.notes().begin_set_up(false)), "ok", "{damage}");
        let (_, open) = w.start_over();
        let new = VaultId::from_hex(&open.vault).unwrap();
        assert_eq!(home_of(w.notes()), ready(&new), "{damage}");
    }
}

/// Wherever a move stopped, there is one note in the end, and none is out of reach on the way.
#[test]
fn moves_under_way_wait_for_the_old_place() {
    for removing in [false, true] {
        let mut waited = 0;
        for crash in 0.. {
            let w = World::new("session-over-moves");
            let general = NoteFolder::general();
            let id = w
                .app
                .service
                .create_with_text(&general, TITLE, TEXT, COLOR)
                .unwrap();
            let mut left = crash;
            let hook = move |_: &'static str, _: &std::path::Path| {
                assert!(left > 0, "crash");
                left -= 1;
                Ok(())
            };
            let run = std::panic::AssertUnwindSafe(|| {
                if removing {
                    let done = w.notes().lock_note(w.session, &general, &id).unwrap();
                    let locked = done.moved.unwrap().locked;
                    with_hook(hook, || w.notes().remove_lock(w.session, &locked))
                } else {
                    with_hook(hook, || w.notes().lock_note(w.session, &general, &id))
                }
            });
            if std::panic::catch_unwind(run).is_ok() {
                break;
            }

            let app = start(&w.dir, FakeShell::default());
            let before = snapshot(&w.old_folder());
            let set_up = app.notes.begin_set_up(true).unwrap();
            let open = app.notes.finish_set_up(typed(&groups(&set_up))).unwrap();
            let waiting = open.news.moves.open;
            assert!(waiting
                .iter()
                .all(|moved| moved.outcome == Outcome::Waiting));
            waited += waiting.len();
            assert_eq!(snapshot(&w.old_folder()), before);
            assert!(app.notes.lock_and_wait(LockReason::Quit));

            let old = w.vault.to_hex();
            let open = app.notes.unlock_with_code(Some(&old), &w.code).unwrap();
            let count = || {
                let plain = app.service.list_notes(&general).unwrap().len();
                let sealed = app.notes.list(open.session).unwrap().rows.len();
                plain + sealed
            };
            assert!(count() >= 1, "{removing} {crash}");
            app.notes.allow_writing(open.session).unwrap();
            let moves = app.notes.resume_moves();
            assert!(moves.open.is_empty(), "{removing} {crash}: {moves:?}");
            assert_eq!(count(), 1, "{removing} {crash}");
        }
        assert!(waited > 0, "{removing}");
    }
}

// ----- Fifth security review ----------------------------------------------------------------------

/// The page repeats a save the disk refuses; that is not the person.
#[test]
fn repeated_saves_of_the_same_text_do_not_keep_the_notes_open() {
    for again in [Some("typed"), None] {
        let w = World::new("session-idle-save");
        w.note();
        w.notes()
            .draft(w.session, HUB, w.notes().opening_of(HUB), "typed")
            .unwrap();
        w.app.writable.store(false, Ordering::SeqCst);
        for minute in 1..5 {
            w.at(minute * MINUTE);
            let refused = w
                .notes()
                .save(w.session, HUB, w.notes().opening_of(HUB), again);
            assert_eq!(code(refused), crate::notes::READ_ONLY_CODE);
        }
        w.at(5 * MINUTE);
        assert_eq!(
            code(
                w.notes()
                    .save(w.session, HUB, w.notes().opening_of(HUB), again)
            ),
            LATE_CODE
        );
        assert_eq!(w.status().phase, Phase::Locking);
    }
    // The text the note had when it was opened is no input either.
    let w = World::new("session-idle-same");
    w.note();
    w.at(4 * MINUTE);
    w.notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), TEXT)
        .unwrap();
    w.at(5 * MINUTE);
    assert_eq!(
        code(
            w.notes()
                .draft(w.session, HUB, w.notes().opening_of(HUB), TEXT)
        ),
        LATE_CODE
    );
    assert!(!w.notes().is_unlocked());
}

/// A move that waits for the old vault, with its plaintext in the list.
fn stuck(name: &str) -> (World, String, u64) {
    let mut w = World::new(name);
    let general = NoteFolder::general();
    let service = &w.app.service;
    let id = service
        .create_with_text(&general, TITLE, TEXT, COLOR)
        .unwrap();
    let hook = |name: &'static str, _: &std::path::Path| {
        assert!(name != "sealed-written", "crash");
        Ok(())
    };
    let run = std::panic::AssertUnwindSafe(|| {
        with_hook(hook, || w.notes().lock_note(w.session, &general, &id))
    });
    assert!(std::panic::catch_unwind(run).is_err());
    w.app = start(&w.dir, FakeShell::default());
    let (_, open) = w.start_over();
    (w, id, open.session)
}

#[test]
fn a_move_that_waits_for_an_old_vault_can_be_given_up_for_the_new_one() {
    let (w, id, session) = stuck("session-other-vault");
    let general = NoteFolder::general();
    let view = w.notes().lock_note(session, &general, &id).unwrap();
    assert_eq!(view.error, Some(WAITS_FOR_OTHER_VAULT_CODE));
    let [waiting] = &view.moves.open[..] else {
        panic!("not one move");
    };
    assert_eq!(waiting.outcome, Outcome::Waiting);
    assert_eq!(waiting.vault, w.vault.to_hex());
    let before = snapshot(&w.old_folder());
    w.notes().discard(&waiting.journal).unwrap();
    assert_eq!(snapshot(&w.old_folder()), before);
    assert_eq!(w.app.service.list_notes(&general).unwrap().len(), 1);
    let done = w.notes().lock_note(session, &general, &id).unwrap();
    assert!(matches!(done.moved.unwrap().outcome, Outcome::Done { .. }));
    assert_eq!(w.notes().list(session).unwrap().rows.len(), 1);
}

/// "Remove lock" stopped at `step` in a vault that is an old one by now, and is missing or read only.
fn stuck_unlock(at: &'static str, missing: bool) -> (World, String) {
    let mut w = World::new("session-other-unlock");
    let id = w.note();
    let hook = move |name: &'static str, _: &std::path::Path| {
        assert!(name != at, "crash");
        Ok(())
    };
    let run =
        std::panic::AssertUnwindSafe(|| with_hook(hook, || w.notes().remove_lock(w.session, &id)));
    assert!(std::panic::catch_unwind(run).is_err());
    let aside = w.dir.path().join("away");
    fs::rename(w.old_folder(), &aside).unwrap();
    w.app = start(&w.dir, FakeShell::default());
    w.start_over();
    if !missing {
        fs::rename(&aside, w.old_folder()).unwrap();
    }
    let moves = w.notes().resume_moves();
    let [stopped] = &moves.open[..] else {
        panic!("not one move: {moves:?}");
    };
    assert!(matches!(stopped.outcome, Outcome::Stopped { .. }));
    let journal = stopped.journal.clone();
    (w, journal)
}

/// Its sealed copy cannot be reached or changed; giving up leaves it as it is, also after the plain
/// note was edited or renamed.
#[test]
fn removing_a_lock_in_an_old_vault_can_be_given_up() {
    let general = NoteFolder::general();
    for at in ["sealed-hide", "sealed-check"] {
        for missing in [false, true] {
            for change in ["none", "edited", "renamed"] {
                let (w, journal) = stuck_unlock(at, missing);
                let service = &w.app.service;
                let id = service.list_notes(&general).unwrap()[0].id.clone();
                match change {
                    "edited" => {
                        service
                            .write(crate::service::Editor::Hub, &general, &id, "edited", None)
                            .unwrap();
                    }
                    "renamed" => {
                        service.rename(&general, &id, "Other", true).unwrap();
                    }
                    _ => {}
                }
                let old = w.old_folder();
                let before = (!missing).then(|| snapshot(&old));
                w.notes().discard(&journal).unwrap();
                assert_eq!((!missing).then(|| snapshot(&old)), before);
                assert!(w.status().news.moves.open.is_empty());
                assert_eq!(service.list_notes(&general).unwrap().len(), 1);
                // The note can be locked into the new place.
                let session = w.status().session.unwrap();
                let moved = w.notes().lock_note(session, &general, &id).unwrap();
                assert!(matches!(moved.moved.unwrap().outcome, Outcome::Done { .. }));
            }
        }
    }
}

/// Without the plain note the sealed one may be the last: hidden, or nobody can tell.
#[test]
fn removing_a_lock_is_not_given_up_when_the_plain_note_is_gone() {
    let general = NoteFolder::general();
    for missing in [false, true] {
        let (w, journal) = stuck_unlock("sealed-check", missing);
        let service = &w.app.service;
        let id = service.list_notes(&general).unwrap()[0].id.clone();
        service.delete(&general, &id).unwrap();
        let refused = w.notes().discard(&journal);
        let expected = if missing { "no-vault" } else { "unconfirmed" };
        assert_eq!(code(refused), expected);
        assert_eq!(w.status().news.moves.open.len(), 1);
    }
    // In its place under its own name it is safe: nothing is lost by giving up.
    let (w, journal) = stuck_unlock("sealed-hide", false);
    let service = &w.app.service;
    let id = service.list_notes(&general).unwrap()[0].id.clone();
    service.delete(&general, &id).unwrap();
    let before = snapshot(&w.old_folder());
    w.notes().discard(&journal).unwrap();
    assert_eq!(snapshot(&w.old_folder()), before);
}

/// Another computer's place whose notes have not arrived yet: hidden, a second place would be set
/// up beside it unnoticed.
#[test]
fn an_empty_vault_shows_while_there_is_no_place_for_new_notes() {
    let w = World::new("session-empty-first");
    fs::remove_dir_all(w.data()).unwrap();
    let app = start(&w.dir, FakeShell::default());
    let status = app.notes.status().unwrap();
    assert_eq!(status.home, Home::None);
    let [found] = &status.vaults[..] else {
        panic!("not one vault");
    };
    assert_eq!((found.trust, found.notes), (Trust::Unknown, 0));
    app.notes.unlock_with_code(None, &w.code).unwrap();
}

/// The last step went through, and only then a lock or the end of the watch came.
#[test]
fn a_set_up_that_went_through_is_not_called_failed() {
    for over in [false, true] {
        for lock_it in [false, true] {
            let dir = TempDir::new("session-late-set-up");
            let app = start(&dir, FakeShell::default());
            if over {
                let first = app.notes.begin_set_up(false).unwrap();
                app.notes.finish_set_up(typed(&groups(&first))).unwrap();
                assert!(app.notes.lock_and_wait(LockReason::Quit));
            }
            let set_up = app.notes.begin_set_up(over).unwrap();
            let (notes, shell) = (app.notes.clone(), app.shell.clone());
            let hook = move |name: &'static str, _: &std::path::Path| {
                if name == "vault-home" {
                    if lock_it {
                        notes.lock(LockReason::Session);
                    } else {
                        shell.unwatched.store(true, Ordering::SeqCst);
                    }
                }
                Ok(())
            };
            let groups = groups(&set_up);
            let first = with_hook(hook, || app.notes.finish_set_up(typed(&groups)));
            let expected = if lock_it { LATE_CODE } else { NOT_WATCHED_CODE };
            assert_eq!(code(first), expected);
            app.shell.unwatched.store(false, Ordering::SeqCst);
            // How the page can tell.
            let home = home_of(&app.notes);
            let vault = set_up.vault.clone();
            assert_eq!(home, Home::Ready { vault });
            let again = app.notes.finish_set_up(typed(&groups));
            if lock_it {
                assert_eq!(code(again), NO_SET_UP_CODE);
                app.notes.unlock_with_code(None, &set_up.code).unwrap();
            } else {
                assert_eq!(again.unwrap().vault, set_up.vault);
                assert_eq!(code(app.notes.set_up_code()), NO_SET_UP_CODE);
            }
        }
    }
}

#[test]
fn a_sticky_note_whose_window_never_answered_lies_there_again_after_a_start() {
    let mut w = World::new("session-sticky-ending");
    let id = w.note();
    let label = w.notes().to_desktop(w.session, &id).unwrap().label;
    w.notes().open_sticky(w.session, &label).unwrap();
    w.notes()
        .draft(w.session, &label, w.notes().opening_of(&label), "typed")
        .unwrap();
    w.notes().lock(LockReason::Ending);
    w.at(2_100);
    w.notes().tick();
    assert_eq!(w.status().phase, Phase::Locked);
    let destroyed = format!("destroy {label}");
    assert_eq!(w.app.shell.take().last(), Some(&destroyed));

    let next = start(&w.dir, FakeShell::default());
    let [back] = &next.notes.stickies()[..] else {
        panic!("not one sticky note");
    };
    assert_eq!(back.id, id);
    // Without a start: its window is gone, so the notes area may open it, or bring it back.
    w.unlock();
    let on_desktop = |w: &World| w.notes().list(w.session).unwrap().rows[0].on_desktop;
    assert!(!on_desktop(&w));
    assert_eq!(w.text(&id), "typed");
    assert_eq!(w.notes().to_desktop(w.session, &id).unwrap().label, label);
    assert!(on_desktop(&w));
    w.notes().open_sticky(w.session, &label).unwrap();
}

#[test]
fn deleting_a_note_whose_window_is_gone_takes_it_off_the_desktop() {
    let mut w = World::new("session-sticky-gone-delete");
    let id = w.note();
    let label = w.notes().to_desktop(w.session, &id).unwrap().label;
    w.notes().open_sticky(w.session, &label).unwrap();
    w.notes().lock(LockReason::Person);
    w.at(2_100);
    w.notes().tick();
    assert_eq!(w.notes().stickies().len(), 1);
    w.unlock();
    w.notes().delete(w.session, &id).unwrap();
    assert!(w.notes().stickies().is_empty());
}

#[test]
fn rescued_text_of_an_old_vault_comes_back_with_the_yes_to_writing() {
    let w = World::new("session-over-rescued");
    let id = w.note();
    w.notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), "marker typed")
        .unwrap();
    w.app.writable.store(false, Ordering::SeqCst);
    assert!(w.lock_for(LockReason::Person));
    w.app.writable.store(true, Ordering::SeqCst);
    let (_, open) = w.start_over();
    assert!(!open.news.rescued_waiting);
    assert!(w.notes().lock_and_wait(LockReason::Quit));
    let old = w.vault.to_hex();
    let open = w.notes().unlock_with_code(Some(&old), &w.code).unwrap();
    assert_eq!(open.trouble, None);
    assert!(open.news.rescued_waiting);
    assert!(w.status().news.rescued_waiting);
    w.notes().do_chores();
    assert_eq!(w.status().news.recovered, 0);
    w.notes().allow_writing(open.session).unwrap();
    w.notes().do_chores();
    let news = w.status().news;
    assert_eq!((news.recovered, news.rescued_waiting), (1, false));
    assert_eq!(w.notes().list(open.session).unwrap().rows.len(), 2);
    let note = w.notes().open(open.session, HUB, &id).unwrap();
    assert_eq!(*note.text, *TEXT);
}

#[test]
fn an_unknown_vault_shows_only_with_notes() {
    let w = World::new("session-empty-vault");
    w.note();
    w.lock();
    let locked = w.old_folder().parent().unwrap().to_path_buf();
    let empty = locked.join("00ff".repeat(8));
    fs::create_dir_all(&empty).unwrap();
    let slot = w.old_folder().join("vault.json");
    fs::copy(slot, empty.join("vault.json")).unwrap();
    assert_eq!(w.status().vaults.len(), 1);
    let id = "0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d";
    fs::write(empty.join(format!("{id}.note")), "x").unwrap();
    assert_eq!(w.status().vaults.len(), 2);
}

/// The unlock begins after the prompts were cancelled and before the state is locked.
#[test]
fn a_prompt_that_opens_while_the_notes_lock_is_cancelled_too() {
    let w = World::new("session-late-prompt");
    w.notes().prepare_device(w.session).unwrap();
    w.notes().add_device(w.session, false).unwrap();
    w.lock();
    w.app.shell.take();
    let (tell, told) = std::sync::mpsc::channel();
    let (tell, told) = (Mutex::new(tell), Mutex::new(told));
    let shell = w.app.shell.clone();
    let stuck = Arc::new(AtomicBool::new(false));
    let waited = stuck.clone();
    *lock(&w.app.shell.prompt) = Some(Box::new(move || {
        lock(&tell).send(()).unwrap();
        let start = std::time::Instant::now();
        let cancels = || lock(&shell.calls).iter().filter(|c| *c == "cancel").count();
        while cancels() < 2 {
            if start.elapsed() > Duration::from_secs(3) {
                waited.store(true, Ordering::SeqCst);
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }));
    let unlocking = Arc::new(Mutex::new(None));
    let (notes, handle) = (w.app.notes.clone(), unlocking.clone());
    *lock(&w.app.shell.cancelling) = Some(Box::new(move || {
        let notes = notes.clone();
        let run = move || code(notes.unlock_with_device(None));
        *lock(&handle) = Some(std::thread::spawn(run));
        lock(&told).recv().unwrap();
    }));
    w.notes().lock(LockReason::Session);
    let unlocking = lock(&unlocking).take().unwrap();
    assert_eq!(unlocking.join().unwrap(), LATE_CODE);
    assert!(!stuck.load(Ordering::SeqCst));
    assert_eq!(w.status().phase, Phase::Locked);
}

/// `flush` of the local channel.
#[test]
fn saving_everything_says_whether_every_text_is_on_a_disk() {
    let mut w = World::new("session-save-all");
    assert!(w.notes().save_all());
    let id = w.note();
    let other = w.notes().create(w.session, "Other", "else", COLOR).unwrap();
    let label = w.notes().to_desktop(w.session, &other).unwrap().label;
    w.notes().open_sticky(w.session, &label).unwrap();
    w.notes()
        .draft(
            w.session,
            &label,
            w.notes().opening_of(&label),
            "sticky typed",
        )
        .unwrap();
    w.no_disk();
    assert!(!w.notes().save_all());
    // The outbox alone, with nothing open.
    assert!(!w.lock_for(LockReason::Person));
    assert!(!w.notes().save_all());
    w.disk_again();
    assert!(w.notes().save_all());
    w.unlock();
    w.notes().open(w.session, HUB, &id).unwrap();
    w.at(4 * MINUTE);
    w.notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), "typed")
        .unwrap();
    w.at(8 * MINUTE);
    assert!(w.notes().save_all());
    assert_eq!(
        code(
            w.notes()
                .draft(w.session, HUB, w.notes().opening_of(HUB), "typed")
        ),
        "ok"
    );
    // Another program asked, not the person.
    w.at(9 * MINUTE);
    assert!(!w.notes().is_unlocked());
    // The windows still have to hand over.
    assert!(!w.notes().save_all());
    w.lock();
    w.unlock();
    assert_eq!(w.text(&id), "typed");
}

// Checks nothing noticed when they were switched off.

#[test]
fn quitting_waits_for_a_save_that_still_writes() {
    let w = World::new("session-quit-in-save");
    w.note();
    let (tell, told) = std::sync::mpsc::channel();
    let written = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut first = true;
            let hook = move |name: &'static str, _: &std::path::Path| {
                if name == "over-write" && std::mem::take(&mut first) {
                    tell.send(()).unwrap();
                    std::thread::sleep(Duration::from_millis(300));
                }
                Ok(())
            };
            let save = || {
                w.notes()
                    .save(w.session, HUB, w.notes().opening_of(HUB), Some("typed"))
            };
            with_hook(hook, save).unwrap();
            written.store(true, Ordering::SeqCst);
        });
        told.recv().unwrap();
        w.notes().lock(LockReason::Quit);
        w.notes()
            .handed_over(w.session, HUB, Some(w.notes().opening_of(HUB)), None)
            .unwrap();
        assert!(w.notes().lock_and_wait(LockReason::Quit));
        // The save lets go of its work right before it ends.
        std::thread::sleep(Duration::from_millis(50));
        assert!(written.load(Ordering::SeqCst));
    });
}

#[test]
fn a_set_up_that_was_ended_does_not_come_back() {
    // While its last step fails.
    let dir = TempDir::new("session-set-up-ended");
    let app = start(&dir, FakeShell::default());
    let set_up = app.notes.begin_set_up(false).unwrap();
    let notes = app.notes.clone();
    let hook = move |name: &'static str, _: &std::path::Path| {
        if name == "vault-file" {
            notes.cancel_set_up();
            return Err(LockedError::Busy);
        }
        Ok(())
    };
    let groups = groups(&set_up);
    let failed = with_hook(hook, || app.notes.finish_set_up(typed(&groups)));
    assert!(failed.is_err());
    assert_eq!(code(app.notes.set_up_code()), NO_SET_UP_CODE);
    // Right after its code was made, before the windows show anything.
    app.shell.take();
    let notes = app.notes.clone();
    *lock(&app.asked_time) = Some(Box::new(move || {
        let there = notes.set_up_code().is_ok();
        if there {
            notes.lock(LockReason::Session);
        }
        there
    }));
    assert_eq!(code(app.notes.begin_set_up(false)), LATE_CODE);
    assert!(lock(&app.asked_time).is_none());
    assert!(!app.shell.take().contains(&"uncover".to_owned()));
}

#[test]
fn a_code_nobody_typed_back_goes_after_twenty_minutes() {
    let dir = TempDir::new("session-set-up-old");
    let app = start(&dir, FakeShell::default());
    app.notes.begin_set_up(false).unwrap();
    app.time.store(20 * MINUTE - 1, Ordering::SeqCst);
    app.notes.tick();
    assert!(app.notes.status().unwrap().setting_up);
    app.time.store(20 * MINUTE, Ordering::SeqCst);
    app.notes.tick();
    assert!(!app.notes.status().unwrap().setting_up);
    assert_eq!(code(app.notes.set_up_code()), NO_SET_UP_CODE);
}

#[test]
fn a_finished_set_up_takes_its_code_off_the_clipboard() {
    let dir = TempDir::new("session-set-up-clipboard");
    let app = start(&dir, FakeShell::default());
    let set_up = app.notes.begin_set_up(false).unwrap();
    app.shell.take();
    app.notes.finish_set_up(typed(&groups(&set_up))).unwrap();
    assert_eq!(app.shell.take(), ["uncover", "clipboard"]);
}

#[test]
fn a_device_key_made_across_a_lock_is_thrown_away() {
    let w = World::new("session-device-late");
    let notes = w.app.notes.clone();
    *lock(&w.app.shell.prompt) = Some(Box::new(move || notes.lock(LockReason::Session)));
    let answer = w.notes().prepare_device(w.session);
    assert_eq!(answer.unwrap_err().code(), LATE_CODE);
    assert!(lock(&w.app.shell.keys).is_empty());
}

#[test]
fn a_sticky_note_stays_while_its_text_is_not_handed_over() {
    let w = World::new("session-sticky-close");
    let id = w.note();
    let label = w.notes().to_desktop(w.session, &id).unwrap().label;
    w.notes().open_sticky(w.session, &label).unwrap();
    w.notes().lock(LockReason::Person);
    assert_eq!(
        code(
            w.notes()
                .close_sticky(None, &label, Some(w.notes().opening_of(&label)), None)
        ),
        UNSAVED_CODE
    );
    assert!(w.notes().is_sticky(&label));
    w.lock();
    w.notes()
        .close_sticky(None, &label, Some(w.notes().opening_of(&label)), None)
        .unwrap();
    assert!(!w.notes().is_sticky(&label));
}

#[test]
fn nothing_read_goes_out_once_the_notes_are_locked() {
    let mut w = World::new("session-read-late");
    let id = w.note();
    w.notes()
        .save(w.session, HUB, w.notes().opening_of(HUB), Some("newer"))
        .unwrap();
    let gone = w.notes().create(w.session, "Other", "else", COLOR).unwrap();
    w.notes().delete(w.session, &gone).unwrap();
    let version = w.notes().versions(w.session, &id).unwrap().versions[0]
        .id
        .clone();
    for read in ["trash", "version"] {
        let notes = w.app.notes.clone();
        let hook = move |name: &'static str, _: &std::path::Path| {
            if name == "read-ends" {
                notes.lock(LockReason::Session);
            }
            Ok(())
        };
        let answer = with_hook(hook, || match read {
            "trash" => code(w.notes().trash(w.session)),
            _ => code(w.notes().read_version(w.session, &id, &version)),
        });
        assert_eq!(answer, LATE_CODE, "{read}");
        w.lock();
        w.unlock();
    }
}

// ----- Moves -----------------------------------------------------------------------------------------------------

#[test]
fn a_note_is_locked_and_the_lock_removed_again() {
    let w = World::new("session-moves");
    let general = NoteFolder::general();
    let service = &w.app.service;
    let id = service
        .create_with_text(&general, TITLE, TEXT, COLOR)
        .unwrap();
    let done = w.notes().lock_note(w.session, &general, &id).unwrap();
    assert_eq!((done.error, &done.moves), (None, &MovesView::default()));
    let locked = done.moved.unwrap().locked;
    assert!(service.list_notes(&general).unwrap().is_empty());
    assert_eq!(w.text(&locked), TEXT);
    w.assert_no_plaintext();
    // What was typed last goes along.
    w.notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), "typed")
        .unwrap();
    let done = w.notes().remove_lock(w.session, &locked).unwrap();
    assert!(matches!(done.moved.unwrap().outcome, Outcome::Done { .. }));
    assert!(w.all().is_empty());
    let rows = service.list_notes(&general).unwrap();
    assert_eq!(rows.len(), 1);
    let read = service.store().read_note_versioned(&general, &rows[0].id);
    assert_eq!(read.unwrap().0, "typed");
}

#[test]
fn a_refused_move_answers_with_how_things_stand() {
    let w = World::new("session-move-refused");
    let general = NoteFolder::general();
    let missing = "0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d";
    let view = w.notes().lock_note(w.session, &general, missing).unwrap();
    assert!(view.moved.is_none());
    assert!(view.error.is_some());
    assert_eq!(view.moves, MovesView::default());
}

#[test]
fn a_move_that_waits_goes_on_at_the_next_unlock() {
    let mut w = World::new("session-move-waits");
    let general = NoteFolder::general();
    let id = w
        .app
        .service
        .create_with_text(&general, TITLE, TEXT, COLOR)
        .unwrap();
    let notes = w.app.notes.clone();
    let session = w.session;
    let hook = move |name: &'static str, _: &std::path::Path| {
        if name == "sealed-written" {
            notes.lock(LockReason::Session);
            notes.tick();
        }
        Ok(())
    };
    let view = with_hook(hook, || w.notes().lock_note(session, &general, &id)).unwrap();
    assert_eq!(view.moves.open.len(), 1);
    assert_eq!(view.moves.open[0].outcome, Outcome::Waiting);
    w.app.shell.take();
    let open = w.unlock();
    assert!(open.news.moves.open.is_empty());
    assert_eq!(open.news.moves.ended.len(), 1);
    assert_eq!(w.all(), [(TITLE.to_owned(), TEXT.to_owned())]);
    w.assert_no_plaintext();
    w.notes().news_read();
    assert_eq!(w.status().news, News::default());
}

#[test]
fn plaintext_that_comes_back_is_told_and_only_that_can_be_taken() {
    let w = World::new("session-reappeared");
    let general = NoteFolder::general();
    let service = &w.app.service;
    let id = service
        .create_with_text(&general, TITLE, TEXT, COLOR)
        .unwrap();
    let scope = w.dir.path().join("notes").join("general");
    let before = snapshot(&scope);
    w.notes().lock_note(w.session, &general, &id).unwrap();
    for (path, bytes) in before {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    w.notes().changed_outside();
    let found = w.status().news.moves.reappeared;
    assert_eq!(found.len(), 1);
    let other = NoteKey {
        scope: scope_of(&w.vault),
        id: id.clone(),
    };
    assert!(w.notes().accept_plain(&other).is_err());
    w.notes().accept_plain(&found[0]).unwrap();
    assert!(w.status().news.moves.reappeared.is_empty());
}

// ----- For the app's windows --------------------------------------------------------------------------

#[test]
fn a_windows_label_is_a_prefix_and_a_number() {
    for label in ["locked-note-1", "locked-note-42"] {
        assert!(is_sticky_label(label), "{label}");
    }
    for label in [
        "locked-note-",
        "locked-note-x",
        "locked-note-1x",
        "locked-note-+1",
        "note-1",
        "shared-note-1",
        "xlocked-note-1",
        "hub",
        "",
    ] {
        assert!(!is_sticky_label(label), "{label}");
    }
}

/// "Unlock" on a sticky note names its window, never a vault or a note.
#[test]
fn a_sticky_note_unlocks_with_the_device() {
    let mut w = World::new("session-sticky-unlock");
    let id = w.note();
    let label = w.notes().to_desktop(w.session, &id).unwrap().label;
    w.lock();
    assert!(!w.notes().is_unlocked());
    assert_eq!(code(w.notes().unlock_sticky(&label)), "no-device-slot");
    w.unlock();
    w.notes().prepare_device(w.session).unwrap();
    w.notes().add_device(w.session, false).unwrap();
    assert_eq!(code(w.notes().unlock_sticky(&label)), BUSY_CODE);
    w.lock();
    assert_eq!(code(w.notes().unlock_sticky("locked-note-99")), "not-found");
    w.notes().unlock_sticky(&label).unwrap();
    assert!(w.notes().is_unlocked());
    let session = w.notes().sticky_status(&label).unwrap().session.unwrap();
    let note = w.notes().open_sticky(session, &label).unwrap();
    assert_eq!(*note.text, *TEXT);
}

#[test]
fn a_window_that_goes_leaves_its_text_on_disk() {
    let w = World::new("session-gone");
    let id = w.note();
    w.notes()
        .draft(w.session, HUB, w.notes().opening_of(HUB), "marker typed")
        .unwrap();
    w.notes().window_gone(HUB);
    assert_eq!(
        code(
            w.notes()
                .save(w.session, HUB, w.notes().opening_of(HUB), None)
        ),
        NO_VIEW_CODE
    );
    assert_eq!(w.text(&id), "marker typed");
    w.notes().window_gone("locked-note-99");
    w.lock();
    w.notes().window_gone(HUB);
}

#[test]
fn the_code_is_written_only_during_a_set_up_and_only_where_it_may_lie() {
    let dir = TempDir::new("session-code-file");
    let elsewhere = TempDir::new("session-code-elsewhere");
    let app = start(&dir, FakeShell::default());
    let file = elsewhere.path().join("code.txt");
    assert_eq!(
        code(app.notes.save_code_file(&file, "Marker")),
        NO_SET_UP_CODE
    );
    let set_up = app.notes.begin_set_up(false).unwrap();
    let beside = dir.path().join("notes").join("code.txt");
    fs::create_dir_all(beside.parent().unwrap()).unwrap();
    let refused = app.notes.save_code_file(&beside, "Marker").unwrap();
    assert_eq!(refused, CodeFile::NotThere);
    assert!(!beside.exists());
    assert_eq!(
        code(app.notes.save_code_file(&file, "two\nlines")),
        crate::notes::INVALID_TITLE_CODE
    );
    // The tests' folders lie in a Git work tree, so nothing may be written there either.
    let refused = app.notes.save_code_file(&file, "Marker").unwrap();
    assert_eq!(refused, CodeFile::NotThere);
    assert!(!file.exists());
    let text = super::session::code_file_text("Marker", &set_up.code).unwrap();
    assert_eq!(*text, format!("Marker\n\n{}\n", *set_up.code));
    assert!(!format!("{refused:?}").contains(&*set_up.code));
}

/// The ways of the local channel, a chat, the search and "Send to Hangar" into the notes: each
/// goes through the plain notes' service, which knows none of the locked ones, open or not.
#[test]
fn the_plain_notes_side_never_sees_a_locked_note() {
    let mut w = World::new("session-other-ways");
    let general = NoteFolder::general();
    let id = w
        .app
        .service
        .create_with_text(&general, TITLE, TEXT, COLOR)
        .unwrap();
    let source = w.app.service.open_note(&general, &id).unwrap();
    assert_eq!(source.title, TITLE);
    let moved = w.notes().lock_note(w.session, &general, &id).unwrap();
    assert_eq!(moved.error, None);
    let locked = w.notes().list(w.session).unwrap().rows[0].id.clone();
    for open in [true, false] {
        if !open {
            w.lock();
        }
        for query in ["Marker-Title-7f3a", "marker-body-91c4", &locked] {
            assert!(w.app.service.search(query).unwrap().is_empty(), "{query}");
        }
        assert!(w.app.service.excerpts(&general, 50).unwrap().is_empty());
        for id in [&id, &locked] {
            assert!(w.app.service.open_note(&general, id).is_err());
            assert!(w.app.service.store().read_note(&general, id).is_err());
        }
        let hex = w.vault.to_hex();
        for scope in ["locked", &hex, &scope_of(&w.vault)] {
            assert!(
                w.app.service.store().folder_for_key(scope).is_none(),
                "{scope}"
            );
        }
        assert!(w.app.service.list_trash(&general).unwrap().is_empty());
    }
    w.unlock();
}

// ----- The text a page shows and the one it was opened with --------------------------------------------

/// Writes the note on the other computer.
fn write_there((app, session): &(App, u64), id: &str, text: &str) {
    let opening = app.notes.open(*session, HUB, id).unwrap().opening;
    let saved = app.notes.save(*session, HUB, opening, Some(text)).unwrap();
    assert_eq!(saved, SaveView::Saved);
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hands {
    Save,
    Close,
    Lock,
    Draft,
}

/// The page still has the editor of an earlier opening, whatever was read since.
#[test]
fn a_text_typed_into_an_earlier_opening_never_replaces_what_was_read_since() {
    let every = [Hands::Save, Hands::Close, Hands::Lock, Hands::Draft];
    for (versions, times) in [("on", 1), ("off", 1), ("thinned", 1), ("off", 3)] {
        for hands in every {
            for typed in [true, false] {
                let name = format!("{versions} {times} {hands:?} {typed}");
                let mut w = World::new("session-openings");
                let there = w.other_pc();
                w.app.service.history().set_enabled(versions != "off");
                let id = w.note();
                let mut base = TEXT;
                if versions == "thinned" {
                    // The earlier version of right now is there already.
                    let opening = w.notes().opening_of(HUB);
                    w.notes()
                        .save(w.session, HUB, opening, Some("mine"))
                        .unwrap();
                    base = "mine";
                }
                let page = w.notes().opening_of(HUB);
                for time in 0..times {
                    write_there(&there, &id, &format!("theirs {time}"));
                    let read = w.notes().open(w.session, HUB, &id).unwrap();
                    assert_eq!(*read.text, format!("theirs {time}"));
                    assert_ne!(read.opening, page);
                }
                let theirs = fs::read(w.file(&id)).unwrap();
                let text = if typed { "typed here" } else { base };
                match hands {
                    Hands::Save => {
                        let saved = w.notes().save(w.session, HUB, page, Some(text)).unwrap();
                        assert_eq!(saved != SaveView::Saved, typed, "{name}");
                    }
                    Hands::Close => w.notes().close(w.session, HUB, page, Some(text)).unwrap(),
                    Hands::Lock => {
                        w.notes().lock(LockReason::Person);
                        w.notes()
                            .handed_over(w.session, HUB, Some(page), Some(text))
                            .unwrap();
                        assert!(w.notes().lock_and_wait(LockReason::Person));
                        w.unlock();
                    }
                    Hands::Draft => {
                        w.notes().draft(w.session, HUB, page, text).unwrap();
                        assert!(w.notes().save_all());
                    }
                }
                assert_eq!(fs::read(w.file(&id)).unwrap(), theirs, "{name}");
                let mut texts: Vec<_> = w.all().into_iter().map(|(_, text)| text).collect();
                texts.sort();
                let mut wanted = vec![format!("theirs {}", times - 1)];
                if typed {
                    wanted.push(text.to_owned());
                }
                assert_eq!(texts, wanted, "{name}");
                assert!(!w.status().news.characters_missing, "{name}");
            }
        }
    }
}

#[test]
fn a_sticky_note_with_an_earlier_text_goes_on_with_its_copy() {
    let w = World::new("session-openings-sticky");
    let there = w.other_pc();
    let id = w.note();
    let label = w.notes().to_desktop(w.session, &id).unwrap().label;
    let page = w.notes().open_sticky(w.session, &label).unwrap().opening;
    write_there(&there, &id, "theirs");
    w.notes().open_sticky(w.session, &label).unwrap();
    w.notes().draft(w.session, &label, page, "typed").unwrap();
    // Read once more while the text is not saved yet: it is, and the window keeps its second note.
    let read = w.notes().open_sticky(w.session, &label).unwrap();
    assert_eq!(*read.text, "typed");
    assert_ne!(read.id, id);
    let (session, opening) = (Some(w.session), Some(read.opening));
    w.notes()
        .close_sticky(session, &label, opening, Some("typed on"))
        .unwrap();
    let texts: Vec<_> = w.all().into_iter().map(|(_, text)| text).collect();
    assert_eq!(texts, ["theirs", "typed on"]);
}

/// The first word under a new number says which text the page has: from then on that counts.
#[test]
fn a_page_that_took_the_new_text_writes_over_it() {
    let w = World::new("session-openings-new");
    let there = w.other_pc();
    let id = w.note();
    let before = w.notes().opening_of(HUB);
    write_there(&there, &id, "theirs");
    let read = w.notes().open(w.session, HUB, &id).unwrap();
    // On its way when the answer came: the text as it was opened says nothing.
    w.notes().draft(w.session, HUB, before, TEXT).unwrap();
    let saved = w
        .notes()
        .save(w.session, HUB, read.opening, Some("theirs and mine"))
        .unwrap();
    assert_eq!(saved, SaveView::Saved);
    // Nothing of the earlier opening is left, and a text for it is told as missing.
    let late = w.notes().draft(w.session, HUB, before, "other");
    assert_eq!(code(late), NO_VIEW_CODE);
    assert!(w.status().news.characters_missing);
    assert_eq!(w.all(), [(TITLE.to_owned(), "theirs and mine".to_owned())]);
}

#[test]
fn a_rename_does_not_make_the_text_of_another_computer_the_base() {
    let w = World::new("session-openings-rename");
    let there = w.other_pc();
    let id = w.note();
    let page = w.notes().opening_of(HUB);
    write_there(&there, &id, "theirs");
    w.notes().rename(w.session, &id, "Other").unwrap();
    let saved = w.notes().save(w.session, HUB, page, Some("typed")).unwrap();
    assert!(matches!(saved, SaveView::SavedAsCopy { .. }));
    let texts: Vec<_> = w.all().into_iter().map(|(_, text)| text).collect();
    assert_eq!(texts, ["typed", "theirs"]);
}

#[test]
fn a_lock_right_after_an_earlier_version_came_back_leaves_it_there() {
    let mut w = World::new("session-openings-version");
    let id = w.note();
    let page = w.notes().opening_of(HUB);
    w.notes()
        .save(w.session, HUB, page, Some("second"))
        .unwrap();
    let old = w.notes().versions(w.session, &id).unwrap().versions[0]
        .id
        .clone();
    w.notes().restore_version(w.session, &id, &old).unwrap();
    // The page still shows the text from before, and hands it over as it is.
    w.notes().lock(LockReason::Person);
    w.notes()
        .handed_over(w.session, HUB, Some(page), Some("second"))
        .unwrap();
    assert!(w.notes().lock_and_wait(LockReason::Person));
    w.unlock();
    assert_eq!(w.all(), [(TITLE.to_owned(), TEXT.to_owned())]);
}

// ----- A note that cannot be read again --------------------------------------------------------------------

#[test]
fn a_note_that_cannot_be_read_again_keeps_its_window() {
    let w = World::new("session-reopen-fails");
    let id = w.note();
    let page = w.notes().opening_of(HUB);
    w.notes().draft(w.session, HUB, page, "typed").unwrap();
    let whole = Arc::new(Mutex::new(Vec::new()));
    // The text is saved first; then a sync has brought only half of the file.
    let file = w.file(&id);
    let (broken, kept) = (file.clone(), whole.clone());
    let hook = move |name: &'static str, _: &std::path::Path| {
        if name == "reopen-read" {
            let bytes = fs::read(&broken).unwrap();
            fs::write(&broken, &bytes[..bytes.len() / 2]).unwrap();
            *lock(&kept) = bytes;
        }
        Ok(())
    };
    let failed = with_hook(hook, || w.notes().open(w.session, HUB, &id));
    assert_ne!(code(failed), "ok");
    fs::write(&file, &*lock(&whole)).unwrap();
    let saved = w
        .notes()
        .save(w.session, HUB, page, Some("typed on"))
        .unwrap();
    assert_eq!(saved, SaveView::Saved);
    assert_eq!(w.all(), [(TITLE.to_owned(), "typed on".to_owned())]);
}

#[test]
fn a_text_for_a_window_without_its_note_is_told_as_missing() {
    let w = World::new("session-no-view");
    let id = w.note();
    let page = w.notes().opening_of(HUB);
    // The page closed the note itself: what still comes of it is on disk already.
    w.notes()
        .close(w.session, HUB, page, Some("typed"))
        .unwrap();
    for text in ["typ", "typed"] {
        let late = w
            .notes()
            .handed_over(w.session, HUB, Some(page), Some(text));
        assert_eq!(code(late), NO_VIEW_CODE);
    }
    assert!(!w.status().news.characters_missing);
    let page = w.notes().open(w.session, HUB, &id).unwrap().opening;
    w.notes().window_gone(HUB);
    let late = w
        .notes()
        .handed_over(w.session, HUB, Some(page), Some("lost"));
    assert_eq!(code(late), NO_VIEW_CODE);
    assert!(w.status().news.characters_missing);
}

// ----- A new note nobody wrote in ------------------------------------------------------------------------------

#[test]
fn only_a_new_note_nobody_wrote_in_is_discarded() {
    let w = World::new("session-discard");
    let there = w.other_pc();
    let blank = || w.notes().create(w.session, TITLE, "", COLOR).unwrap();
    let discard = |id: &str| w.notes().discard_blank(w.session, id).unwrap();
    let gone = blank();
    assert!(discard(&gone));
    assert!(!w.file(&gone).exists());
    assert!(w.notes().trash(w.session).unwrap().is_empty());

    // Written on another computer, there and back again to nothing too.
    let written = blank();
    write_there(&there, &written, "theirs");
    let emptied = blank();
    write_there(&there, &emptied, "theirs");
    write_there(&there, &emptied, "");
    let renamed = blank();
    w.notes().rename(w.session, &renamed, "Other").unwrap();
    // Never written over, but with a text from the start.
    let full = w.notes().create(w.session, TITLE, TEXT, COLOR).unwrap();
    let open = blank();
    w.notes().open(w.session, HUB, &open).unwrap();
    let on_desktop = blank();
    w.notes().to_desktop(w.session, &on_desktop).unwrap();
    // Half of a file says nothing about its text.
    let broken = blank();
    let bytes = fs::read(w.file(&broken)).unwrap();
    fs::write(w.file(&broken), &bytes[..bytes.len() / 2]).unwrap();
    let kept = [written, emptied, renamed, full, open, on_desktop];
    let before = kept.each_ref().map(|id| fs::read(w.file(id)).unwrap());
    for id in &kept {
        assert!(!discard(id));
    }
    assert_ne!(code(w.notes().discard_blank(w.session, &broken)), "ok");
    assert!(w.file(&broken).exists());
    assert_eq!(
        kept.each_ref().map(|id| fs::read(w.file(id)).unwrap()),
        before
    );
    assert!(w.notes().trash(w.session).unwrap().is_empty());
}

/// Another program does not ask for the lock: what it writes in the last moment stays too.
#[test]
fn a_text_that_comes_while_a_blank_note_is_discarded_stays() {
    let w = World::new("session-discard-late");
    let there = w.other_pc();
    let id = w.notes().create(w.session, TITLE, "", COLOR).unwrap();
    let file = w.file(&id);
    let empty = fs::read(&file).unwrap();
    write_there(&there, &id, "theirs");
    let theirs = fs::read(&file).unwrap();
    fs::write(&file, empty).unwrap();
    let (at, late) = (file.clone(), theirs.clone());
    let hook = move |name: &'static str, _: &std::path::Path| {
        if name == "discard" {
            fs::write(&at, &late).unwrap();
        }
        Ok(())
    };
    let gone = with_hook(hook, || w.notes().discard_blank(w.session, &id));
    assert!(!gone.unwrap());
    assert_eq!(fs::read(&file).unwrap(), theirs);
    // Locked, nothing goes.
    let id = w.notes().create(w.session, TITLE, "", COLOR).unwrap();
    w.lock();
    let late = w.notes().discard_blank(w.session, &id);
    assert_eq!(code(late), LATE_CODE);
    assert!(w.file(&id).exists());
}

/// Only the color changed there: the text is the one the page has, so nothing stands against it.
#[test]
fn the_same_text_read_again_makes_no_second_note() {
    let w = World::new("session-openings-same");
    let (there, session) = w.other_pc();
    let id = w.note();
    let page = w.notes().opening_of(HUB);
    there
        .notes
        .set_color(session, &id, NoteColor::default())
        .unwrap();
    w.notes().open(w.session, HUB, &id).unwrap();
    for text in ["typed", "typed on"] {
        let saved = w.notes().save(w.session, HUB, page, Some(text)).unwrap();
        assert_eq!(saved, SaveView::Saved);
    }
    assert_eq!(w.all(), [(TITLE.to_owned(), "typed on".to_owned())]);
}

#[test]
fn what_is_typed_while_the_note_is_read_again_is_saved() {
    let w = World::new("session-openings-typing");
    let id = w.note();
    let page = w.notes().opening_of(HUB);
    let (notes, session) = (w.app.notes.clone(), w.session);
    let mut first = true;
    let hook = move |name: &'static str, _: &std::path::Path| {
        if name == "reopen-read" && std::mem::take(&mut first) {
            notes.draft(session, HUB, page, "typed meanwhile").unwrap();
        }
        Ok(())
    };
    let read = with_hook(hook, || w.notes().open(w.session, HUB, &id)).unwrap();
    assert_eq!(*read.text, "typed meanwhile");
    // The page types on in its own editor.
    let saved = w.notes().save(w.session, HUB, page, Some("typed on"));
    assert_eq!(saved.unwrap(), SaveView::Saved);
    assert_eq!(w.all().len(), 1);
}

/// Closed while its note was still being read: the window has no number yet.
#[test]
fn a_sticky_note_closed_before_it_had_its_text_leaves_no_window_behind() {
    let w = World::new("session-sticky-early");
    let id = w.note();
    let label = w.notes().to_desktop(w.session, &id).unwrap().label;
    w.notes().open_sticky(w.session, &label).unwrap();
    w.notes()
        .close_sticky(Some(w.session), &label, None, None)
        .unwrap();
    assert_eq!(w.text(&id), TEXT);
}

#[test]
fn a_text_too_large_to_hand_over_is_told_as_missing() {
    let mut w = World::new("session-handover-large");
    let id = w.note();
    let page = w.notes().opening_of(HUB);
    w.notes().draft(w.session, HUB, page, "typed").unwrap();
    let large = "x".repeat(crate::notes::MAX_NOTE_BYTES + 1);
    // While the notes are open the window shows the error itself.
    let refused = w.notes().draft(w.session, HUB, page, &large);
    assert_ne!(code(refused), "ok");
    assert!(!w.status().news.characters_missing);
    w.notes().lock(LockReason::Person);
    let refused = w
        .notes()
        .handed_over(w.session, HUB, Some(page), Some(&large));
    assert_ne!(code(refused), "ok");
    assert!(w.status().news.characters_missing);
    assert!(w.notes().lock_and_wait(LockReason::Person));
    w.unlock();
    assert_eq!(w.text(&id), "typed");
}

/// Saved as a second note behind the page's back: its next save says which one, once.
#[test]
fn a_page_learns_that_its_text_went_into_a_copy() {
    for how in ["read again", "flush"] {
        let w = World::new("session-copy-told");
        let there = w.other_pc();
        let id = w.note();
        let page = w.notes().opening_of(HUB);
        write_there(&there, &id, "theirs");
        let theirs = fs::read(w.file(&id)).unwrap();
        if how == "flush" {
            w.notes().draft(w.session, HUB, page, "typed").unwrap();
            assert!(w.notes().save_all());
        } else {
            let (notes, session) = (w.app.notes.clone(), w.session);
            let mut first = true;
            let hook = move |name: &'static str, _: &std::path::Path| {
                if name == "reopen-read" && std::mem::take(&mut first) {
                    notes.draft(session, HUB, page, "typed").unwrap();
                }
                Ok(())
            };
            let read = with_hook(hook, || w.notes().open(w.session, HUB, &id)).unwrap();
            assert_eq!(*read.text, "theirs");
        }
        let save = |text| w.notes().save(w.session, HUB, page, Some(text)).unwrap();
        let SaveView::SavedAsCopy { id: copy } = save("typed") else {
            panic!("{how}: the page takes its text for saved in the other note");
        };
        assert_ne!(copy, id);
        assert_eq!(save("typed"), SaveView::Saved, "{how}");
        // From here on the page's note is the copy, whatever it does to it.
        w.notes().rename(w.session, &copy, "Mine").unwrap();
        assert_eq!(save("typed on"), SaveView::Saved, "{how}");
        assert_eq!(fs::read(w.file(&id)).unwrap(), theirs, "{how}");
        let mut all = w.all();
        all.sort();
        let wanted = [(TITLE, "theirs"), ("Mine", "typed on")];
        let wanted = wanted.map(|(title, text)| (title.to_owned(), text.to_owned()));
        assert_eq!(all, wanted, "{how}");
    }
}
