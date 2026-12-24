//! The store of the shared project notes: locating a project's vault, the keychain, turning on
//! and unlocking, and the notes themselves. Conflict resolution and the status live in
//! `conflict.rs`.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use hangar_team_crypto::notes::{
    self as crypto, KeyRing, NotesCryptoError, NotesRecoveryCode, VaultId, MAX_FILE_LEN,
};
use hangar_team_crypto::recovery::RecoveryError;
use hangar_team_crypto::OsEntropy;
use zeroize::Zeroizing;

use super::format::{
    self, check_id, check_label, copy_title, decode_plain_marked, encode_plain, note_id_of,
    NoteMeta, Plain, Vault, VaultFile, VaultMode, ATTRIBUTES, ATTRIBUTES_FILE, META_VERSION,
    NOTE_EXTENSION, README, README_FILE, VAULT_FILE,
};
use super::git::{self, Git, GitError};
use super::keychain::{KeyStore, ACCOUNT_PREFIX, MAX_VALUE_UNITS};
use super::{
    SaveCode, Saved, SharedNote, SharedNoteRow, SharedStatus, SharedTrashRow, Unlock, VaultError,
};
use crate::fsio::{self, lock, now_ms};
use crate::history::HistoryStore;
use crate::meta::NoteColor;
use crate::notes::{self, content_version, MAX_NOTE_BYTES};
use crate::to_hangar::team::{TeamClient, TeamError};

/// The OS lock of contract "shared-vault 1", in the repository's git common dir: never inside a
/// worktree, never tracked, one per repository for all its worktrees.
pub const LOCK_FILE: &str = "hangar-notes.lock";
/// How long a write waits for the other app's lock, in steps of [`LOCK_RETRY`] (Hangar's
/// `LOCK_TIMEOUT` and `LOCK_PAUSE`, contract "shared-vault 1").
pub const LOCK_WAIT: Duration = Duration::from_secs(2);
pub const LOCK_RETRY: Duration = Duration::from_millis(10);
/// Below Hangar Note's data folder: per vault, the trash of deleted shared notes.
pub const SHARED_DIR: &str = "shared";
/// Hangar's notes folder in its data folder, which holds its own `shared/` (Hangar's
/// `notes::NOTES_DIR`).
const HANGAR_NOTES_DIR: &str = "notes";
const TRASH_DIR: &str = ".trash";
/// Suggested name and type of the file the recovery code is saved to (Hangar's).
pub const CODE_FILE_NAME: &str = "hangar-notes-recovery-code.txt";
pub const CODE_FILE_EXTENSION: &str = "txt";
/// Notes a vault lists at most; a folder with more files is not read further.
pub(super) const MAX_NOTES: usize = 5000;
/// The record of the vaults a vault absorbed (`shared/<vault>/absorbed.json`).
pub const ABSORBED_FILE: &str = "absorbed.json";
const ABSORBED_VERSION: u64 = 1;
/// Vaults one record names at most; the file is read up to this many bytes.
const MAX_ABSORBED: usize = 64;
const MAX_ABSORBED_BYTES: usize = 64 * 1024;
/// How long a change of the record waits for its lock (it is this app's own data).
const ABSORBED_LOCK_WAIT: Duration = Duration::from_secs(2);

/// Folder entries one listing reads at most (as the private store's `MAX_DIR_ENTRIES`).
const MAX_DIR_ENTRIES: usize = 4 * MAX_NOTES;
/// Bytes one scan of a vault reads at most; beyond that, files count as unreadable.
pub(super) const MAX_SCAN_BYTES: u64 = 256 * 1024 * 1024;
/// A prepared setup whose dialog was left open longer than this starts again.
pub(super) const PENDING_TTL: Duration = Duration::from_secs(15 * 60);
/// Title of a note whose own title the app would refuse, until the window names one.
const FALLBACK_TITLE: &str = "Note";
/// The first line of a note file is read up to this many bytes before the whole file.
const HEADER_BYTES: usize = 128;

/// Where the shared notes of a working folder live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Project {
    /// The main worktree (or the folder's own work tree as a fallback).
    pub root: PathBuf,
    pub dir: PathBuf,
    /// The repository's git common dir as found when the project was located (canonical). Every
    /// write asks git again and must get the same one ([`SharedNotes::lock_path`]).
    pub common: PathBuf,
}

pub(super) struct Pending {
    pub vault: VaultId,
    pub ring: KeyRing,
    pub code: NotesRecoveryCode,
    pub created: Instant,
}

impl Pending {
    fn expired(&self) -> bool {
        self.created.elapsed() > PENDING_TTL
    }
}

/// How the notes of an open vault are opened and sealed.
pub(super) enum Keys {
    /// A solo vault: its key ring, from the keychain or the recovery code.
    Solo(KeyRing),
    /// A team vault: through Hangar's team routes for this working folder (ADR 0022).
    Team(TeamKeys),
}

pub(super) struct TeamKeys {
    pub client: Arc<TeamClient>,
    /// The working folder as the window named it: what Hangar knows, not the main worktree.
    pub folder: PathBuf,
    /// Where this app records the vault as a team's once Hangar answers a call for it
    /// (`team.rs`); `None` records nothing (the read-only team overview, the search).
    pub record: Option<PathBuf>,
}

/// An open vault: how its notes open and where its files are.
pub(super) struct Open {
    pub vault: Vault,
    pub keys: Keys,
    pub project: Project,
    pub untitled: String,
}

impl Open {
    /// The key ring of a solo vault; `None` for a team vault, whose ring stays in Hangar.
    pub fn ring(&self) -> Option<&KeyRing> {
        match &self.keys {
            Keys::Solo(ring) => Some(ring),
            Keys::Team(_) => None,
        }
    }

    pub fn team(&self) -> Option<&TeamKeys> {
        match &self.keys {
            Keys::Solo(_) => None,
            Keys::Team(team) => Some(team),
        }
    }
}

/// One readable note of a scan: its metadata and, in a team vault, Hangar's verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Scanned {
    pub id: String,
    pub meta: NoteMeta,
    /// Sealed with an old team key.
    pub old_key: bool,
    /// Its bytes are in the team vault's seen ledger.
    pub seen: bool,
}

/// A cache entry: file stamp, the vault and key ids it was decrypted with, and its metadata
/// (`None` for a file that did not open, so it is not read again until it changes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CachedMeta {
    modified: Option<SystemTime>,
    len: u64,
    context: String,
    meta: Option<NoteMeta>,
    old_key: bool,
    seen: bool,
    /// The note's own title was refused; `meta.title` is then empty, and each reader puts in its
    /// own `untitled` (security review H1: no window's text stays in the cache).
    untitled: bool,
}

impl CachedMeta {
    /// The cached metadata with the reader's `untitled` for a refused title.
    fn meta_for(&self, untitled: &str) -> Option<NoteMeta> {
        let mut meta = self.meta.clone()?;
        if self.untitled {
            meta.title = untitled.to_owned();
        }
        Some(meta)
    }
}

#[derive(Default)]
pub(super) struct State {
    /// Key rings of this run, per vault.
    pub rings: HashMap<VaultId, KeyRing>,
    /// Working folder key to its project; only positive answers are kept.
    projects: HashMap<String, Project>,
    /// Setups waiting for "I saved the code", per notes folder.
    pub pending: HashMap<PathBuf, Pending>,
    meta: HashMap<PathBuf, CachedMeta>,
    /// The window's title for notes without a usable one (set by every status call).
    pub untitled: Option<String>,
    /// The working folders whose last status opened their shared notes in this run, oldest
    /// first, as `(scope key, folder)`: what the search may look into (`search.rs`).
    pub searchable: Vec<(String, PathBuf)>,
}

/// What the keychain holds for a vault.
enum Stored {
    Nothing,
    Ring(KeyRing),
    /// Unreadable or of a newer format: never overwritten.
    Unusable,
}

/// The shared notes of every project. One per app; `Debug` shows no keys.
pub struct SharedNotes {
    pub(super) keys: Arc<dyn KeyStore>,
    pub(super) trash_root: PathBuf,
    /// Hangar's `notes/shared/` in its data folder, where it records the vaults it knew as a
    /// team's (`team.rs`, [`SharedNotes::team_marked`]); only read. `None` reads none.
    pub(super) hangar_records: Option<PathBuf>,
    pub(super) state: Mutex<State>,
    /// Held for every write below `.hangar/notes` of this process, around the OS lock: on
    /// Windows two handles of one process exclude each other too, so threads queue here first.
    pub(super) io: Mutex<()>,
    /// Held for a whole status, so two calls never resolve the same conflict twice. Taken before
    /// `io`, never while it is held.
    pub(super) resolving: Mutex<()>,
    /// The shown projects with a vault, watched for changes from outside.
    pub(super) watches: Mutex<super::watch::Watches>,
    /// The client of Hangar's team routes; `None` opens no team vault (tests, no Hangar).
    pub(super) team: Option<Arc<TeamClient>>,
    /// Earlier versions (ADR 0023): the private notes' store, so one tree, one switch and one
    /// "Delete all" hold both; `None` keeps none (tests without it).
    pub(super) history: Option<Arc<HistoryStore>>,
}

impl std::fmt::Debug for SharedNotes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedNotes")
            .field("trash_root", &self.trash_root)
            .finish_non_exhaustive()
    }
}

fn keychain_account(vault: &VaultId) -> String {
    format!("{ACCOUNT_PREFIX}{}", vault.to_hex())
}

pub(super) fn note_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}{NOTE_EXTENSION}"))
}

/// A note file: only a regular file, checked on the open handle (`fsio::open_regular`), at most
/// [`MAX_FILE_LEN`]. `Ok(None)` when it does not exist.
pub(super) fn read_file(path: &Path) -> Result<Option<Vec<u8>>, VaultError> {
    match fsio::read_capped(path, MAX_FILE_LEN) {
        Ok(Some(bytes)) => Ok(Some(bytes)),
        Ok(None) => Err(VaultError::Unreadable),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => Err(VaultError::Unreadable),
        Err(error) => Err(VaultError::io("note file")(error)),
    }
}

pub(super) fn write_file(path: &Path, bytes: &[u8]) -> Result<(), VaultError> {
    fsio::write_atomic(path, bytes).map_err(VaultError::io("note file"))
}

/// `.hangar` and `.hangar/notes` are real folders inside `root`, not links or junctions that lead
/// elsewhere. `Ok(false)` while the notes folder does not exist yet.
pub(super) fn check_notes_dir(root: &Path) -> Result<bool, VaultError> {
    let hangar = root.join(".hangar");
    for dir in [hangar.clone(), hangar.join("notes")] {
        match fs::symlink_metadata(&dir) {
            Ok(meta) if fsio::is_link_meta(&meta) || !meta.is_dir() => {
                return Err(VaultError::UnsafeFolder)
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(VaultError::io("notes folder")(error)),
        }
    }
    // A junction or mount point the metadata does not report still resolves elsewhere.
    let real_root = fs::canonicalize(root).map_err(VaultError::io("notes folder"))?;
    let real_dir =
        fs::canonicalize(hangar.join("notes")).map_err(VaultError::io("notes folder"))?;
    if !real_dir.starts_with(&real_root) {
        return Err(VaultError::UnsafeFolder);
    }
    Ok(true)
}

/// Writing below `.hangar/notes` needs the folder as it is: real, inside `root`, and present.
/// A missing folder is never made again by a write (security review H1): [`VaultError::NotOn`].
pub(super) fn require_notes_dir(root: &Path) -> Result<(), VaultError> {
    if check_notes_dir(root)? {
        Ok(())
    } else {
        Err(VaultError::NotOn)
    }
}

/// Makes `.hangar/notes` below `root` (security review N5): checked first, then each level made
/// on its own with `fs::create_dir` (never `create_dir_all`, which follows a link on the way) and
/// looked at without following a link right after, then checked again as a whole.
pub(super) fn ensure_notes_dir(root: &Path) -> Result<(), VaultError> {
    check_notes_dir(root)?;
    let hangar = root.join(".hangar");
    for dir in [hangar.clone(), hangar.join("notes")] {
        match fs::create_dir(&dir) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(VaultError::io("notes folder")(error)),
        }
        if !fsio::is_regular_dir(&dir) {
            return Err(VaultError::UnsafeFolder);
        }
    }
    if check_notes_dir(root)? {
        Ok(())
    } else {
        Err(VaultError::UnsafeFolder)
    }
}

/// Modification time and size of a file.
type Stamp = (Option<SystemTime>, u64);

/// Modification time and size of a regular note file, without following a link.
pub(super) fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::symlink_metadata(path).ok()?;
    (meta.is_file() && !fsio::is_link_meta(&meta)).then(|| (meta.modified().ok(), meta.len()))
}

/// What a cached verdict depends on, as one comparable text: the vault id and the ring's key
/// ids; for a team vault the count of Hangar's team changes, so a new key or a new run of Hangar
/// reads every file again.
pub(super) fn cache_context(open: &Open) -> String {
    let mut text = open.vault.vault.to_hex();
    match &open.keys {
        Keys::Solo(ring) => {
            for id in ring.ids() {
                text.push(':');
                text.push_str(&id.to_hex());
            }
        }
        Keys::Team(team) => {
            text.push_str(":team:");
            text.push_str(&team.client.generation().to_string());
        }
    }
    text
}

/// Whether a recovery code may be saved at `path`: not inside the repository `root` and not
/// inside any other Git work tree, where it could be committed by accident (Hangar's rule).
pub fn code_path_allowed(root: &Path, path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let Ok(real_parent) = fs::canonicalize(parent) else {
        return false;
    };
    if let Ok(real_root) = fs::canonicalize(root) {
        if real_parent.starts_with(real_root) {
            return false;
        }
    }
    // Git may refuse a repository it does not trust (`safe.directory`) and then report none; a
    // `.git` entry on the way up counts as a work tree whatever git says.
    if real_parent
        .ancestors()
        .any(|dir| fs::symlink_metadata(dir.join(".git")).is_ok())
    {
        return false;
    }
    match Git::locate() {
        Ok(git) => !matches!(
            git::toplevel(&git, &real_parent, Instant::now() + git::TIMEOUT),
            Ok(Some(_)) | Err(_)
        ),
        // Without git no work tree can be found; the repository itself is excluded above.
        Err(_) => true,
    }
}

/// A folder named by the backend: absolute and not a share or device path by its text, refused
/// before anything touches it.
pub(super) fn folder_path(folder: &Path) -> Result<&Path, VaultError> {
    if folder.is_absolute() && !git::is_remote(folder) {
        Ok(folder)
    } else {
        Err(VaultError::NotRepository)
    }
}

impl SharedNotes {
    /// `data_dir` is Hangar Note's local data folder; the trash goes to `shared/` below it.
    pub fn new(data_dir: &Path, keys: Arc<dyn KeyStore>) -> Self {
        Self {
            keys,
            trash_root: data_dir.join(SHARED_DIR),
            hangar_records: None,
            state: Mutex::default(),
            io: Mutex::default(),
            resolving: Mutex::default(),
            watches: Mutex::default(),
            team: None,
            history: None,
        }
    }

    /// Opens team vaults through `client` (Hangar's team routes).
    pub fn with_team(mut self, client: Arc<TeamClient>) -> Self {
        self.team = Some(client);
        self
    }

    /// Also honors the records of the vaults Hangar knew as a team's, below Hangar's data folder
    /// `hangar_dir` (`notes/shared/<vault id>/team`), which are only read: a vault either app
    /// opened as a team's is never opened here as solo again.
    pub fn with_hangar_dir(mut self, hangar_dir: Option<PathBuf>) -> Self {
        self.hangar_records = hangar_dir.map(|dir| dir.join(HANGAR_NOTES_DIR).join(SHARED_DIR));
        self
    }

    /// Keeps earlier versions of the shared notes, sealed, in `history` (ADR 0023).
    pub fn with_history(mut self, history: Arc<HistoryStore>) -> Self {
        self.history = Some(history);
        self
    }

    // ----- Locating the project ----------------------------------------------------------------

    /// The project of a working folder: its clone's main worktree, so every task worktree sees
    /// the same notes. A bare clone, a missing main worktree or one of another repository falls
    /// back to the folder's own work tree. `None` outside a repository, without git, or without a
    /// git common dir the lock can live in; [`VaultError::Git`] when git ran but failed or did not
    /// answer in time, which is passing and says nothing about the folder.
    pub(super) fn locate(&self, folder: &Path) -> Result<Option<Project>, VaultError> {
        // Each call gets the whole timeout of its own (as in the status).
        self.locate_by(folder, &|| Instant::now() + git::TIMEOUT)
    }

    /// [`Self::locate`] with the deadline of each git call from `deadline`, so a test can let one
    /// particular call run out of time.
    pub(super) fn locate_by(
        &self,
        folder: &Path,
        deadline: &dyn Fn() -> Instant,
    ) -> Result<Option<Project>, VaultError> {
        let key = git::path_key(folder);
        if let Some(project) = lock(&self.state).projects.get(&key) {
            if project.root.is_dir() {
                return Ok(Some(project.clone()));
            }
        }
        let git = match Git::locate() {
            Ok(git) => git,
            Err(GitError::NotFound) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if git::check_folder(folder).is_err() {
            return Ok(None);
        }
        let Some(top) = git::toplevel(&git, folder, deadline())? else {
            return Ok(None);
        };
        let list = git.run(
            &top,
            ["worktree", "list", "--porcelain"],
            deadline(),
            1 << 20,
        )?;
        let Some(own) = git::common_dir(&git, &top, deadline())? else {
            return Ok(None);
        };
        // The main worktree counts only if it is a real checkout of the same repository. A git
        // that fails while asked about it is an error: falling back to `top` would make a task
        // worktree a project of its own, and remember it.
        let main = list
            .success
            .then(|| git::main_worktree(&list.stdout))
            .flatten()
            .filter(|main| {
                // The text first: `is_dir` on a share would already contact its host.
                git::gitdir_allowed(folder, main)
                    && main.is_dir()
                    && fs::symlink_metadata(main.join(".git")).is_ok()
            });
        let root = match main {
            Some(main) if git::common_dir(&git, &main, deadline())?.as_ref() == Some(&own) => main,
            _ => top,
        };
        let project = Project {
            dir: root.join(".hangar").join("notes"),
            root,
            common: own,
        };
        lock(&self.state).projects.insert(key, project.clone());
        Ok(Some(project))
    }

    pub(super) fn project(&self, folder: &Path) -> Result<Project, VaultError> {
        self.locate(folder_path(folder)?)?
            .ok_or(VaultError::NotRepository)
    }

    /// The project root, for checking where the recovery code may be saved.
    pub fn root(&self, folder: &Path) -> Result<PathBuf, VaultError> {
        Ok(self.project(folder)?.root)
    }

    /// `<git common dir>/hangar-notes.lock`, asked of git again for every write (contract
    /// "shared-vault 1", fail closed as Hangar's ADR 0036): git must be found and answer in time,
    /// the common dir must stay local (`gitdir_allowed`), be the one the project was located with,
    /// and hold `HEAD` and `objects`. Otherwise [`VaultError::LockUnavailable`] and nothing is
    /// written; a git that was found but failed to run or timed out is [`VaultError::Git`], and
    /// nothing is written either.
    pub(super) fn lock_path(project: &Project) -> Result<PathBuf, VaultError> {
        Self::lock_path_by(project, Instant::now() + git::TIMEOUT)
    }

    /// [`Self::lock_path`] with git asked until `deadline`.
    pub(super) fn lock_path_by(
        project: &Project,
        deadline: Instant,
    ) -> Result<PathBuf, VaultError> {
        let git = Git::locate().map_err(|_| VaultError::LockUnavailable)?;
        // A git that does not answer in time is still fail closed, but reported as such
        // ("try again"), not as a repository whose git folder is unusable.
        let common =
            git::common_dir(&git, &project.root, deadline)?.ok_or(VaultError::LockUnavailable)?;
        let complete = fs::symlink_metadata(common.join("HEAD")).is_ok_and(|m| m.is_file())
            && fsio::is_regular_dir(&common.join("objects"));
        if common != project.common || !complete {
            return Err(VaultError::LockUnavailable);
        }
        Ok(common.join(LOCK_FILE))
    }

    /// The exclusive OS lock of contract "shared-vault 1" (`fsio::take_lock`: never through a
    /// link, a regular file with one name). [`VaultError::Busy`] after [`LOCK_WAIT`].
    pub(super) fn lock_repo(project: &Project) -> Result<fsio::HeldLock, VaultError> {
        let path = Self::lock_path(project)?;
        fsio::take_lock(&path, LOCK_WAIT, LOCK_RETRY).map_err(|error| {
            if error.kind() == io::ErrorKind::TimedOut {
                VaultError::Busy
            } else {
                VaultError::LockUnavailable
            }
        })
    }

    /// Runs `write` under this process's write mutex and the repository's OS lock. One hold
    /// covers exactly one note: read, version check, write. Sealing happens before, outside.
    pub(super) fn locked<T>(
        &self,
        project: &Project,
        write: impl FnOnce() -> Result<T, VaultError>,
    ) -> Result<T, VaultError> {
        let _io = lock(&self.io);
        let _held = Self::lock_repo(project)?;
        // A watched folder is looked at around the write, under the lock, so the poll knows
        // which changes are this app's own (`watch.rs`).
        let before = lock(&self.watches)
            .is_watched(&project.dir)
            .then(|| super::watch::snapshot(&project.dir));
        let result = write();
        if let Some(before) = before {
            let after = super::watch::snapshot(&project.dir);
            lock(&self.watches).own(&project.dir, &before, &after);
        }
        result
    }

    /// One poll of the watched projects (`watch.rs`): the scope keys of those whose shared notes
    /// another program changed, debounced, for the event `shared-changed`.
    pub fn poll_changes(&self) -> Vec<String> {
        let _io = lock(&self.io);
        lock(&self.watches).poll()
    }

    pub(super) fn read_vault(project: &Project) -> Result<Option<VaultFile>, VaultError> {
        if !check_notes_dir(&project.root)? {
            return Ok(None);
        }
        match read_file(&project.dir.join(VAULT_FILE)) {
            Ok(Some(bytes)) => Ok(Some(format::parse_vault(&bytes))),
            Ok(None) => Ok(None),
            Err(VaultError::Unreadable) => Ok(Some(VaultFile::Damaged)),
            Err(error) => Err(error),
        }
    }

    // ----- Keychain ----------------------------------------------------------------------------

    /// The key ring of a vault: from this run's cache, else from the keychain. A keychain that
    /// fails counts as "no key" (the code still unlocks for this run); the kind goes to the log.
    pub(super) fn ring(&self, vault: &VaultId) -> Option<KeyRing> {
        if let Some(ring) = lock(&self.state).rings.get(vault) {
            return Some(ring.clone());
        }
        match self.stored(vault) {
            Ok(Stored::Ring(ring)) => {
                lock(&self.state).rings.insert(*vault, ring.clone());
                Some(ring)
            }
            Ok(Stored::Nothing | Stored::Unusable) => None,
            Err(error) => {
                eprintln!("hangar-note: notes key not read from the keychain: {error}");
                None
            }
        }
    }

    /// The keychain entry of a vault; a read error is an error, not "nothing".
    fn stored(&self, vault: &VaultId) -> Result<Stored, VaultError> {
        let Some(text) = self.keys.get(&keychain_account(vault))? else {
            return Ok(Stored::Nothing);
        };
        Ok(match KeyRing::from_keychain(&text) {
            Ok(ring) => Stored::Ring(ring),
            Err(_) => Stored::Unusable,
        })
    }

    /// Keeps the union of the stored, the cached and the new keys in the keychain, then in the
    /// cache. Refuses to overwrite an entry it cannot read or one of a newer format, stops on a
    /// keychain read error, and refuses a ring that does not fit one keychain entry.
    pub(super) fn remember(&self, vault: &VaultId, ring: &KeyRing) -> Result<(), VaultError> {
        let mut merged = match self.stored(vault)? {
            Stored::Unusable => return Err(VaultError::KeychainUnusable),
            Stored::Ring(stored) => stored,
            Stored::Nothing => ring.clone(),
        };
        if let Some(cached) = lock(&self.state).rings.get(vault).cloned() {
            merged.merge(&cached)?;
        }
        merged.merge(ring)?;
        let text = merged.to_keychain();
        if text.encode_utf16().count() > MAX_VALUE_UNITS {
            return Err(VaultError::TooManyKeys);
        }
        self.keys.set(&keychain_account(vault), &text)?;
        lock(&self.state).rings.insert(*vault, merged);
        Ok(())
    }

    pub(super) fn untitled(&self) -> String {
        lock(&self.state)
            .untitled
            .clone()
            .unwrap_or_else(|| FALLBACK_TITLE.to_owned())
    }

    /// An open vault: a solo vault with its ring, or a team vault through Hangar's team routes
    /// (without a client every call answers [`TeamError::NotRunning`]).
    pub(super) fn open(&self, folder: &Path) -> Result<Open, VaultError> {
        self.open_by(folder, false)
    }

    /// [`Self::open`] with a solo vault's ring only as this run holds it, never read from the
    /// keychain (the earlier versions, ADR 0023): a vault not unlocked in this run is
    /// [`VaultError::Locked`].
    pub(super) fn open_cached(&self, folder: &Path) -> Result<Open, VaultError> {
        self.open_by(folder, true)
    }

    fn open_by(&self, folder: &Path, cached_only: bool) -> Result<Open, VaultError> {
        let project = self.project(folder)?;
        let vault = match Self::read_vault(&project)? {
            None => return Err(VaultError::NotOn),
            Some(VaultFile::Newer) => return Err(VaultError::NewerFormat),
            Some(VaultFile::Damaged) => return Err(VaultError::Damaged),
            Some(VaultFile::Known(vault)) => vault,
        };
        // Before any key is asked for: holding a vault's key does not make it this project's.
        self.require_confirmed(folder, &project, &vault, cached_only)?;
        let keys = if vault.is_team() {
            let client = self.team.clone().ok_or(TeamError::NotRunning)?;
            Keys::Team(TeamKeys {
                client,
                folder: folder.to_path_buf(),
                record: Some(self.team_record(&vault.vault)),
            })
        } else if self.team_marked(&vault.vault)? {
            // A vault known here as a team's that now says solo (`team.rs`): no list, read or
            // write, and no ring is asked for.
            return Err(VaultError::Downgraded);
        } else if cached_only {
            Keys::Solo(self.cached_ring(&vault.vault).ok_or(VaultError::Locked)?)
        } else {
            Keys::Solo(self.ring(&vault.vault).ok_or(VaultError::Locked)?)
        };
        Ok(Open {
            vault,
            keys,
            project,
            untitled: self.untitled(),
        })
    }

    // ----- Turning on, unlocking ---------------------------------------------------------------

    /// First step of turning shared notes on: a new vault, key ring and recovery code, kept in
    /// memory for [`PENDING_TTL`] until [`Self::enable`]. Returns the code to show once. A setup
    /// already waiting keeps its code, so a second dialog never shows a code `enable` does not
    /// seal.
    pub fn prepare(&self, folder: &Path) -> Result<Zeroizing<String>, VaultError> {
        let project = self.project(folder)?;
        if Self::read_vault(&project)?.is_some() {
            return Err(VaultError::AlreadyOn);
        }
        let mut state = lock(&self.state);
        state.pending.retain(|_, pending| !pending.expired());
        if let Some(pending) = state.pending.get(&project.dir) {
            return Ok(pending.code.reveal());
        }
        let pending = Pending {
            vault: VaultId::generate(&mut OsEntropy).map_err(NotesCryptoError::from)?,
            ring: KeyRing::generate(&mut OsEntropy).map_err(NotesCryptoError::from)?,
            code: NotesRecoveryCode::generate(&mut OsEntropy).map_err(NotesCryptoError::from)?,
            created: Instant::now(),
        };
        let code = pending.code.reveal();
        state.pending.insert(project.dir, pending);
        Ok(code)
    }

    fn absorbed_path(&self, vault: &VaultId) -> PathBuf {
        self.trash_root.join(vault.to_hex()).join(ABSORBED_FILE)
    }

    /// The vaults that lost a `vault.json` conflict to `vault` in this computer's resolution
    /// (security review F1): only their notes are ever sealed anew into `vault`. Kept in Hangar
    /// Note's data folder, so a later run (a restart) finishes the work.
    pub(super) fn absorbed(&self, vault: &VaultId) -> Vec<VaultId> {
        let Ok(Some(bytes)) = fsio::read_capped(&self.absorbed_path(vault), MAX_ABSORBED_BYTES)
        else {
            return Vec::new();
        };
        let Ok(serde_json::Value::Object(map)) = serde_json::from_slice(&bytes) else {
            return Vec::new();
        };
        if map.get("version").and_then(serde_json::Value::as_u64) != Some(ABSORBED_VERSION) {
            return Vec::new();
        }
        let mut ids: Vec<VaultId> = map
            .get("absorbed")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .filter_map(VaultId::from_hex)
                    .filter(|id| id != vault)
                    .take(MAX_ABSORBED)
                    .collect()
            })
            .unwrap_or_default();
        ids.sort();
        ids.dedup();
        ids
    }

    /// Changes the record of `vault` by a read, modify, write under its own lock
    /// (`.absorbed.json.lock`, as every file of this app's data). An empty record is removed.
    pub(super) fn change_absorbed(
        &self,
        vault: &VaultId,
        change: impl FnOnce(&mut Vec<VaultId>),
    ) -> Result<(), VaultError> {
        let path = self.absorbed_path(vault);
        if let Some(dir) = path.parent() {
            fsio::create_private_dir(dir).map_err(VaultError::io("absorbed.json"))?;
        }
        let _held = fsio::take_lock(
            &fsio::lock_path_beside(&path),
            ABSORBED_LOCK_WAIT,
            LOCK_RETRY,
        )
        .map_err(|error| {
            if error.kind() == io::ErrorKind::TimedOut {
                VaultError::Busy
            } else {
                VaultError::io("absorbed.json")(error)
            }
        })?;
        let mut ids = self.absorbed(vault);
        change(&mut ids);
        ids.retain(|id| id != vault);
        ids.sort();
        ids.dedup();
        ids.truncate(MAX_ABSORBED);
        if ids.is_empty() {
            return match fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(VaultError::io("absorbed.json")(error)),
            };
        }
        let hex: Vec<String> = ids.iter().map(VaultId::to_hex).collect();
        let text = serde_json::json!({ "version": ABSORBED_VERSION, "absorbed": hex });
        let mut bytes = serde_json::to_vec_pretty(&text).map_err(|_| VaultError::Damaged)?;
        bytes.push(b'\n');
        fsio::write_atomic(&path, &bytes).map_err(VaultError::io("absorbed.json"))
    }

    /// The prepared code, for copying it or saving it as a file.
    pub fn pending_code(&self, folder: &Path) -> Result<Zeroizing<String>, VaultError> {
        let project = self.project(folder)?;
        lock(&self.state)
            .pending
            .get(&project.dir)
            .filter(|pending| !pending.expired())
            .map(|pending| pending.code.reveal())
            .ok_or(VaultError::NoSetup)
    }

    /// The setup dialog closed without turning notes on: the prepared key and code are dropped.
    pub fn cancel(&self, folder: &Path) -> Result<(), VaultError> {
        let project = self.project(folder)?;
        lock(&self.state).pending.remove(&project.dir);
        Ok(())
    }

    /// Writes the prepared code to `path` the person chose: `"{heading}\n\n{code}\n"`, readable
    /// by the owner only, and never inside the repository or any other Git work tree.
    pub fn save_code_file(
        &self,
        folder: &Path,
        path: &Path,
        heading: &str,
    ) -> Result<SaveCode, VaultError> {
        let heading = notes::validate_title(heading).map_err(|_| VaultError::InvalidLabel)?;
        let root = self.root(folder)?;
        let code = self.pending_code(folder)?;
        if !code_path_allowed(&root, path) {
            return Ok(SaveCode::InsideRepository);
        }
        let text = Zeroizing::new(format!("{heading}\n\n{}\n", code.as_str()));
        fsio::write_atomic_owner_only(path, text.as_bytes())
            .map_err(VaultError::io("recovery code file"))?;
        Ok(SaveCode::Saved {
            path: path.display().to_string(),
        })
    }

    /// Second step, after "I have saved the code": the key ring goes into the keychain, then the
    /// files are written under the lock. Nothing is staged or committed.
    pub fn enable(
        &self,
        folder: &Path,
        label: &str,
        untitled: &str,
    ) -> Result<SharedStatus, VaultError> {
        let project = self.project(folder)?;
        let pending = lock(&self.state)
            .pending
            .remove(&project.dir)
            .filter(|pending| !pending.expired())
            .ok_or(VaultError::NoSetup)?;
        // Until a file is written, a failure keeps the setup, so the dialog can try again with
        // the code the person already saved.
        let keep = |pending: Pending, error: VaultError| {
            lock(&self.state)
                .pending
                .insert(project.dir.clone(), pending);
            Err(error)
        };
        match Self::read_vault(&project) {
            Ok(None) => {}
            Ok(Some(_)) => return Err(VaultError::AlreadyOn),
            Err(error) => return keep(pending, error),
        }
        let code_slot = match crypto::seal_code_slot(
            &pending.ring,
            &pending.vault,
            &pending.code,
            &mut OsEntropy,
        ) {
            Ok(slot) => slot,
            Err(error) => return keep(pending, error.into()),
        };
        let vault = Vault {
            vault: pending.vault,
            mode: VaultMode::Solo { code_slot },
        };
        if let Err(error) = self.remember(&pending.vault, &pending.ring) {
            return keep(pending, error);
        }
        let written = self.locked(&project, || {
            ensure_notes_dir(&project.root)?;
            for (name, content) in [(ATTRIBUTES_FILE, ATTRIBUTES), (README_FILE, README)] {
                let path = project.dir.join(name);
                if fs::symlink_metadata(&path).is_err() {
                    fsio::write_atomic(&path, content.as_bytes())
                        .map_err(VaultError::io("notes folder file"))?;
                }
            }
            let path = project.dir.join(VAULT_FILE);
            // create_new: another app that turned notes on meanwhile keeps its vault.
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|error| match error.kind() {
                    io::ErrorKind::AlreadyExists => VaultError::AlreadyOn,
                    _ => VaultError::io("vault.json")(error),
                })?;
            use std::io::Write as _;
            file.write_all(format::vault_json(&vault).as_bytes())
                .and_then(|()| file.sync_all())
                .map_err(VaultError::io("vault.json"))
        });
        match written {
            Ok(()) => {}
            Err(VaultError::AlreadyOn) => return Err(VaultError::AlreadyOn),
            // No vault.json yet (the lock was unavailable, a folder could not be made): the
            // setup stays, so the dialog can try again with the code already saved.
            Err(error) => return keep(pending, error),
        }
        self.confirm(&project, &vault.vault)?;
        self.status(folder, label, untitled)
    }

    /// The person says yes to the vault `vault.json` names now ([`SharedStatus::Changed`]). `seen`
    /// is the id that status showed: another one meanwhile is not covered by that yes, and the
    /// fresh status says so again. The yes is for this vault instead of the earlier ones.
    pub fn accept(
        &self,
        folder: &Path,
        seen: &str,
        label: &str,
        untitled: &str,
    ) -> Result<SharedStatus, VaultError> {
        let project = self.project(folder)?;
        if let Some(VaultFile::Known(vault)) = Self::read_vault(&project)? {
            if VaultId::from_hex(seen) == Some(vault.vault) {
                self.confirm_only(&project, &vault.vault)?;
            }
        }
        self.status(folder, label, untitled)
    }

    /// Unlocks a solo vault with its notes recovery code; the ring is kept in the keychain. A
    /// wrong code, a typo and a team code are answers, not errors.
    pub fn unlock(
        &self,
        folder: &Path,
        code: &str,
        label: &str,
        untitled: &str,
    ) -> Result<Unlock, VaultError> {
        let code = match NotesRecoveryCode::parse(code) {
            Ok(code) => code,
            Err(RecoveryError::Version(1)) => return Ok(Unlock::TeamCode),
            Err(RecoveryError::Checksum) => return Ok(Unlock::Typo),
            Err(_) => return Ok(Unlock::WrongCode),
        };
        let project = self.project(folder)?;
        let vault = match Self::read_vault(&project)? {
            None => return Err(VaultError::NotOn),
            Some(VaultFile::Newer) => return Err(VaultError::NewerFormat),
            Some(VaultFile::Damaged) => return Err(VaultError::Damaged),
            Some(VaultFile::Known(vault)) => vault,
        };
        let VaultMode::Solo { code_slot } = &vault.mode else {
            return Err(VaultError::TeamVault);
        };
        // No code opens a vault known here as a team's, so no ring of it reaches the keychain.
        if self.team_marked(&vault.vault)? {
            return Err(VaultError::Downgraded);
        }
        let ring = match crypto::open_code_slot(code_slot, &vault.vault, &code) {
            Ok(ring) => ring,
            Err(NotesCryptoError::NewerFormat(_)) => return Err(VaultError::NewerFormat),
            Err(_) => return Ok(Unlock::WrongCode),
        };
        // The right code is the person's yes to this vault.
        self.confirm(&project, &vault.vault)?;
        if let Err(error) = self.remember(&vault.vault, &ring) {
            // Unlocked for this run anyway; the next start asks for the code again. Keys already
            // cached stay: the code's ring joins them by the same rules as in the keychain.
            eprintln!("hangar-note: notes key not stored in the keychain: {error}");
            let mut state = lock(&self.state);
            match state.rings.get_mut(&vault.vault) {
                Some(cached) => {
                    cached.merge(&ring)?;
                }
                None => {
                    state.rings.insert(vault.vault, ring);
                }
            }
        }
        Ok(Unlock::Unlocked {
            status: self.status(folder, label, untitled)?,
        })
    }

    // ----- Notes -------------------------------------------------------------------------------

    /// `(id, path)` of every note file, sorted by id, at most [`MAX_NOTES`].
    pub(super) fn note_files(dir: &Path) -> Result<Vec<(String, PathBuf)>, VaultError> {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(VaultError::io("notes folder")(error)),
        };
        // At most this many entries are read at all, so a flooded folder costs bounded memory.
        let mut files: Vec<(String, PathBuf)> = entries
            .take(MAX_DIR_ENTRIES)
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let id = note_id_of(&name)?.to_owned();
                Some((id, e.path()))
            })
            .collect();
        // Sorted first, so the cap always keeps the same files.
        files.sort();
        files.truncate(MAX_NOTES);
        Ok(files)
    }

    pub(super) fn decrypt(open: &Open, id: &str, bytes: &[u8]) -> Result<Plain, VaultError> {
        Self::decrypt_marked(open, id, bytes).map(|(plain, _)| plain)
    }

    /// A note with its old-key mark: with the solo ring here, or one `team/open` through Hangar.
    pub(super) fn decrypt_marked(
        open: &Open,
        id: &str,
        bytes: &[u8],
    ) -> Result<(Plain, bool), VaultError> {
        match &open.keys {
            Keys::Solo(_) => Self::decrypt_solo(open, id, bytes).map(|(plain, _)| (plain, false)),
            Keys::Team(_) => match super::team::open_batch(open, &[(id, bytes)])?.pop() {
                Some(Ok(note)) => Ok((note.plain, note.old_key)),
                Some(Err(error)) => Err(error),
                None => Err(VaultError::Unreadable),
            },
        }
    }

    /// A solo vault's note with the ring here, and whether its own title was refused
    /// (`decode_plain_marked`). A team vault has no ring here: [`VaultError::Locked`].
    pub(super) fn decrypt_solo(
        open: &Open,
        id: &str,
        bytes: &[u8],
    ) -> Result<(Plain, bool), VaultError> {
        let ring = open.ring().ok_or(VaultError::Locked)?;
        let plain =
            crypto::open_note(ring, &open.vault.vault, id, bytes).map_err(|error| match error {
                NotesCryptoError::NewerFormat(_) => VaultError::NewerFormat,
                _ => VaultError::Unreadable,
            })?;
        decode_plain_marked(&plain, &open.untitled)
    }

    /// The first line of a note file names format 1 and a key of the ring (a team vault: format
    /// 1; whether Hangar holds the key only Hangar can say).
    pub(super) fn header_usable(open: &Open, path: &Path) -> bool {
        let Ok(mut line) = fsio::read_prefix(path, HEADER_BYTES) else {
            return false;
        };
        let Some(end) = line.iter().position(|b| *b == b'\n') else {
            return false;
        };
        line.truncate(end + 1);
        // `note_header` wants two lines; the second is checked when the whole file is read.
        line.extend_from_slice(b"A\n");
        crypto::note_header(&line).is_ok_and(|header| match &open.keys {
            Keys::Solo(ring) => ring.get(header.key).is_some(),
            Keys::Team(_) => true,
        })
    }

    /// Readable notes with their metadata, and the number of files that do not open. One scan
    /// reads at most [`MAX_SCAN_BYTES`]; a file whose header names a format or key this computer
    /// cannot use is not read further. A team vault's files go to Hangar in batches
    /// (`team/open`); a batch Hangar does not answer fails the whole scan.
    pub(super) fn scan(&self, open: &Open) -> Result<(Vec<Scanned>, usize), VaultError> {
        let context = cache_context(open);
        let files: Vec<(String, PathBuf, Option<Stamp>)> = Self::note_files(&open.project.dir)?
            .into_iter()
            .map(|(id, path)| {
                let stamp = stamp(&path);
                (id, path, stamp)
            })
            .collect();
        // A snapshot of the cache under the mutex; reading and decrypting happen without it
        // (security review N7), the results are entered afterwards.
        let cached: HashMap<PathBuf, CachedMeta> = {
            let state = lock(&self.state);
            files
                .iter()
                .filter_map(|(_, path, stamp)| {
                    let (modified, len) = (*stamp)?;
                    let entry = state.meta.get(path)?;
                    (entry.modified == modified && entry.len == len && entry.context == context)
                        .then(|| (path.clone(), entry.clone()))
                })
                .collect()
        };
        let mut budget = MAX_SCAN_BYTES;
        // Each file in its order: a cached verdict, or a file to open, or nothing usable.
        let mut found: Vec<(String, PathBuf, Stamp, Option<CachedMeta>)> = Vec::new();
        let mut to_open: Vec<(String, PathBuf)> = Vec::new();
        let mut unreadable = 0;
        for (id, path, stamp) in files {
            let Some((modified, len)) = stamp else {
                continue;
            };
            if let Some(entry) = cached.get(&path) {
                found.push((id, path, (modified, len), Some(entry.clone())));
                continue;
            }
            if len > budget {
                unreadable += 1;
                continue;
            }
            budget -= len;
            if Self::header_usable(open, &path) {
                to_open.push((id.clone(), path.clone()));
            }
            found.push((id, path, (modified, len), None));
        }
        // Opened one call's worth at a time; only the verdicts are kept, never a plaintext.
        let mut opened: HashMap<String, (NoteMeta, bool, bool, bool)> = HashMap::new();
        super::team::open_paths(open, &to_open, |id, result| {
            if let Ok(note) = result {
                let mut meta = note.plain.meta;
                if note.untitled {
                    // Kept without a title; `meta_for` puts in each reader's own.
                    meta.title = String::new();
                }
                opened.insert(
                    id.to_owned(),
                    (meta, note.old_key, note.seen, note.untitled),
                );
            }
        })?;
        let mut notes = Vec::new();
        let mut fresh = Vec::new();
        for (id, path, (modified, len), entry) in found {
            let entry = entry.unwrap_or_else(|| {
                let verdict = opened.remove(&id);
                let entry = CachedMeta {
                    modified,
                    len,
                    context: context.clone(),
                    old_key: verdict.as_ref().is_some_and(|v| v.1),
                    seen: verdict.as_ref().is_some_and(|v| v.2),
                    untitled: verdict.as_ref().is_some_and(|v| v.3),
                    meta: verdict.map(|v| v.0),
                };
                fresh.push((path, entry.clone()));
                entry
            });
            match entry.meta_for(&open.untitled) {
                Some(meta) => notes.push(Scanned {
                    id,
                    meta,
                    old_key: entry.old_key,
                    seen: entry.seen,
                }),
                None => unreadable += 1,
            }
        }
        lock(&self.state).meta.extend(fresh);
        Ok((notes, unreadable))
    }

    /// The notes an earlier scan of `open` read, as far as their files have not changed since and
    /// the cache holds them for the same vault, keys and (in a team vault) run of Hangar: titles
    /// and times only, without opening a file, so without a call to Hangar.
    pub(super) fn cached_scan(&self, open: &Open) -> Result<Vec<Scanned>, VaultError> {
        let context = cache_context(open);
        let files = Self::note_files(&open.project.dir)?;
        let stamped: Vec<(String, PathBuf, Stamp)> = files
            .into_iter()
            .filter_map(|(id, path)| {
                let stamp = stamp(&path)?;
                Some((id, path, stamp))
            })
            .collect();
        let state = lock(&self.state);
        Ok(stamped
            .into_iter()
            .filter_map(|(id, path, (modified, len))| {
                let entry = state.meta.get(&path)?;
                if entry.modified != modified || entry.len != len || entry.context != context {
                    return None;
                }
                Some(Scanned {
                    id,
                    meta: entry.meta_for(&open.untitled)?,
                    old_key: entry.old_key,
                    seen: entry.seen,
                })
            })
            .collect())
    }

    /// The project located for `folder` earlier in this run, without asking git again.
    pub(super) fn cached_project(&self, folder: &Path) -> Option<Project> {
        lock(&self.state)
            .projects
            .get(&git::path_key(folder))
            .cloned()
    }

    /// Whether `vault` belongs to project notes this computer opened: other people may know its
    /// code, so it never becomes a vault of locked notes (ADR 0053). Reads no project folder.
    pub fn is_project_vault(&self, vault: &VaultId) -> bool {
        if lock(&self.state).rings.contains_key(vault) {
            return true;
        }
        match self.stored(vault) {
            Ok(stored) => !matches!(stored, Stored::Nothing),
            Err(error) => {
                eprintln!("hangar-note: not known whether a vault is a project's: {error}");
                false
            }
        }
    }

    /// The key ring of a vault as this run holds it already; never read from the keychain.
    pub(super) fn cached_ring(&self, vault: &VaultId) -> Option<KeyRing> {
        lock(&self.state).rings.get(vault).cloned()
    }

    /// The title a cached scan saw for a file, for a copy whose original is gone; `None` for a
    /// note whose own title was refused, so the caller names it by its own `untitled`.
    pub(super) fn cached_title(&self, path: &Path) -> Option<String> {
        lock(&self.state)
            .meta
            .get(path)
            .filter(|cached| !cached.untitled)
            .and_then(|cached| cached.meta.as_ref())
            .map(|meta| meta.title.clone())
    }

    /// Seals `plain` under the ring's newest key: the file's text. Never called under the
    /// repository lock.
    pub(super) fn seal(open: &Open, id: &str, plain: &Plain) -> Result<String, VaultError> {
        Self::seal_by(open, id, plain).map(|(file, _)| file)
    }

    /// [`Self::seal`] and the name the sealed plaintext carries as its last editor: the solo
    /// ring here (`by` as given), or a `write` seal of Hangar's (`by` sent empty, set by Hangar
    /// to the person).
    pub(super) fn seal_by(
        open: &Open,
        id: &str,
        plain: &Plain,
    ) -> Result<(String, String), VaultError> {
        match &open.keys {
            Keys::Solo(ring) => {
                let encoded = encode_plain(plain)?;
                let file =
                    crypto::seal_note(ring, &open.vault.vault, id, &encoded, &mut OsEntropy)?;
                Ok((file, plain.meta.by.clone()))
            }
            Keys::Team(_) => super::team::seal_write(open, id, plain),
        }
    }

    /// Writes a new note file under the lock the caller holds: never over an existing file.
    pub(super) fn write_new(open: &Open, id: &str, sealed: &str) -> Result<(), VaultError> {
        require_notes_dir(&open.project.root)?;
        // The temporary file is renamed only while the name is free (`rename_no_replace`).
        fsio::write_atomic_new(&note_file(&open.project.dir, id), sealed.as_bytes())
            .map_err(VaultError::io("note file"))
    }

    /// The note file at `path` as it is now, under the lock the caller holds, checked against
    /// the version the editor read: [`VaultError::Changed`] when it differs or is gone.
    pub(super) fn checked_bytes(path: &Path, expected: &str) -> Result<Vec<u8>, VaultError> {
        match read_file(path) {
            Ok(Some(bytes)) if content_version(&bytes) == expected => Ok(bytes),
            Ok(_) | Err(VaultError::Unreadable) => Err(VaultError::Changed),
            Err(error) => Err(error),
        }
    }

    /// The notes of a vault, changed last first, then by title.
    pub fn list(&self, folder: &Path) -> Result<Vec<SharedNoteRow>, VaultError> {
        let open = self.open(folder)?;
        let (notes, _) = self.scan(&open)?;
        Ok(Self::rows(notes))
    }

    /// The rows of scanned notes, changed last first, then by title; colors and the desktop
    /// mark left at their defaults for `looks::with_looks`.
    pub(super) fn rows(mut notes: Vec<Scanned>) -> Vec<SharedNoteRow> {
        notes.sort_by(|a, b| {
            b.meta
                .updated
                .cmp(&a.meta.updated)
                .then_with(|| a.meta.title.cmp(&b.meta.title))
        });
        notes
            .into_iter()
            .map(|note| SharedNoteRow {
                id: note.id,
                title: note.meta.title,
                created_at: note.meta.created,
                updated_at: note.meta.updated,
                old_key: note.old_key,
                color: NoteColor::default(),
                on_desktop: false,
            })
            .collect()
    }

    pub(super) fn opened(id: String, plain: Plain, bytes: &[u8], old_key: bool) -> SharedNote {
        SharedNote {
            id,
            title: plain.meta.title,
            text: plain.body.to_string(),
            version: content_version(bytes),
            created_at: plain.meta.created,
            updated_at: plain.meta.updated,
            old_key,
        }
    }

    /// A note with the version of the sealed bytes it came from (SHA-256 of the whole file, 64
    /// lower case hex digits), which a save, rename or delete hands back.
    pub fn read(&self, folder: &Path, id: &str) -> Result<SharedNote, VaultError> {
        let open = self.open(folder)?;
        let id = check_id(id)?;
        let bytes =
            read_file(&note_file(&open.project.dir, &id))?.ok_or(VaultError::UnknownNote)?;
        let (plain, old_key) = Self::decrypt_marked(&open, &id, &bytes)?;
        // Another program's text, read here for the first time, is kept as it is (ADR 0023).
        self.noticed(&open, &id, &bytes);
        Ok(Self::opened(id, plain, &bytes, old_key))
    }

    /// A new empty note (UUID v4, `created = updated = now`, `by` empty).
    pub fn create(&self, folder: &Path, title: &str) -> Result<SharedNote, VaultError> {
        self.create_with(folder, title, "")
    }

    /// A new note with a body (moving a private note in).
    pub fn create_with(
        &self,
        folder: &Path,
        title: &str,
        body: &str,
    ) -> Result<SharedNote, VaultError> {
        let title = notes::validate_title(title).map_err(title_error)?;
        if body.len() > MAX_NOTE_BYTES {
            return Err(VaultError::TooLarge);
        }
        let open = self.open(folder)?;
        let id = uuid::Uuid::new_v4().to_string();
        let now = now_ms();
        let plain = Plain {
            meta: NoteMeta {
                v: META_VERSION,
                title,
                created: now,
                updated: now,
                by: String::new(),
            },
            body: Zeroizing::new(body.to_owned()),
        };
        let sealed = Self::seal(&open, &id, &plain)?;
        self.locked(&open.project, || Self::write_new(&open, &id, &sealed))?;
        self.wrote(&open, &id, sealed.as_bytes());
        Ok(Self::opened(id, plain, sealed.as_bytes(), false))
    }

    /// Saves the editor's text (contract "shared-vault 1"): the new file is sealed first; then,
    /// under the lock, the file is read again and replaced only while it still holds the bytes the
    /// editor opened (`expected`, its version). Unchanged text writes nothing. Otherwise the other
    /// app's version stays and the text becomes a new note `copy_title(title, label, by)`, a new
    /// file that never replaces an existing one.
    pub fn save(
        &self,
        folder: &Path,
        id: &str,
        text: &str,
        expected: &str,
        label: &str,
    ) -> Result<Saved, VaultError> {
        if text.len() > MAX_NOTE_BYTES {
            return Err(VaultError::TooLarge);
        }
        let label = check_label(label)?;
        let open = self.open(folder)?;
        let id = check_id(id)?;
        let path = note_file(&open.project.dir, &id);
        let current = match read_file(&path) {
            Ok(bytes) => bytes,
            // Not readable as a note file here: kept as it is, the text goes into a copy.
            Err(VaultError::Unreadable) => None,
            Err(error) => return Err(error),
        };
        let opened = match current.as_deref() {
            None => None,
            Some(bytes) => Some((
                content_version(bytes),
                match Self::decrypt(&open, &id, bytes) {
                    // Hangar gave no answer at all: nothing is decided, the text stays.
                    Err(VaultError::Hangar(error)) => return Err(error.into()),
                    other => other,
                },
            )),
        };
        // A team note's copy is named after the person who saves (Hangar's ADR 0036, "Writing
        // next to Hangar Note", point 7): the `by` Hangar answered for this text.
        let mut person: Option<String> = None;
        // The title and editor the copy is named after, if it comes to one.
        let named = match opened {
            Some((version, Ok(mut plain))) if version == expected => {
                if plain.body.as_str() == text {
                    return Ok(Saved::Saved { version });
                }
                // What the earlier versions need of the text this save replaces (ADR 0023).
                let nothing = plain.body.trim().is_empty();
                let cut = crate::history::big_cut(&plain.body, text);
                let named = (plain.meta.title.clone(), plain.meta.by.clone());
                plain.body = Zeroizing::new(text.to_owned());
                touch(&mut plain.meta);
                let (sealed, by) = Self::seal_by(&open, &id, &plain)?;
                person = Some(by);
                let written = self.locked(&open.project, || {
                    require_notes_dir(&open.project.root)?;
                    match Self::checked_bytes(&path, expected) {
                        Ok(_) => write_file(&path, sealed.as_bytes()).map(|()| true),
                        Err(VaultError::Changed) => Ok(false),
                        Err(error) => Err(error),
                    }
                })?;
                if written {
                    // The replaced file held `expected`, checked under the lock: it is `current`.
                    if let Some(old) = current.as_deref() {
                        self.kept_before_save(&open, &id, old, nothing, cut);
                    }
                    self.wrote(&open, &id, sealed.as_bytes());
                    return Ok(Saved::Saved {
                        version: content_version(sealed.as_bytes()),
                    });
                }
                named
            }
            // Changed elsewhere to the very same text: nothing to keep apart.
            Some((version, Ok(plain))) if plain.body.as_str() == text => {
                return Ok(Saved::Saved { version })
            }
            Some((_, Ok(plain))) => (plain.meta.title, plain.meta.by),
            _ => (
                self.cached_title(&path).unwrap_or_else(|| self.untitled()),
                String::new(),
            ),
        };
        let (title, named_by) = named;
        let copy_id = uuid::Uuid::new_v4().to_string();
        let now = now_ms();
        let guessed = match open.team() {
            None => Some(named_by),
            Some(team) => person.or_else(|| team.client.person()),
        };
        let mut copy = Plain {
            meta: NoteMeta {
                v: META_VERSION,
                title: copy_title(&title, label, guessed.as_deref().unwrap_or("")),
                created: now,
                updated: now,
                by: String::new(),
            },
            body: Zeroizing::new(text.to_owned()),
        };
        let (mut sealed, by) = Self::seal_by(&open, &copy_id, &copy)?;
        if guessed.is_none() && !by.trim().is_empty() {
            // The person's name was not known before this seal: sealed again under its title.
            copy.meta.title = copy_title(&title, label, &by);
            sealed = Self::seal(&open, &copy_id, &copy)?;
        }
        self.locked(&open.project, || Self::write_new(&open, &copy_id, &sealed))?;
        self.wrote(&open, &copy_id, sealed.as_bytes());
        Ok(Saved::SavedAsCopy {
            id: copy_id,
            title: copy.meta.title,
            version: content_version(sealed.as_bytes()),
        })
    }

    /// A new title, only while the file still holds the bytes the editor read (`expected`;
    /// [`VaultError::Changed`] otherwise, nothing written). The same title writes nothing.
    /// Returns the file's version now, which the editor keeps for its next save.
    pub fn rename(
        &self,
        folder: &Path,
        id: &str,
        title: &str,
        expected: &str,
    ) -> Result<String, VaultError> {
        let title = notes::validate_title(title).map_err(title_error)?;
        let open = self.open(folder)?;
        let id = check_id(id)?;
        let path = note_file(&open.project.dir, &id);
        let bytes = read_file(&path)?.ok_or(VaultError::UnknownNote)?;
        if content_version(&bytes) != expected {
            return Err(VaultError::Changed);
        }
        let mut plain = Self::decrypt(&open, &id, &bytes)?;
        if plain.meta.title == title {
            return Ok(content_version(&bytes));
        }
        plain.meta.title = title;
        touch(&mut plain.meta);
        let sealed = Self::seal(&open, &id, &plain)?;
        self.locked(&open.project, || {
            require_notes_dir(&open.project.root)?;
            Self::checked_bytes(&path, expected)?;
            write_file(&path, sealed.as_bytes())
        })?;
        self.wrote(&open, &id, sealed.as_bytes());
        Ok(content_version(sealed.as_bytes()))
    }

    fn trash_dir(&self, vault: &VaultId) -> PathBuf {
        self.trash_root.join(vault.to_hex()).join(TRASH_DIR)
    }

    /// Moves the sealed file out of the repository into Hangar Note's own trash, only while it
    /// still holds the bytes the editor read (`expected`; [`VaultError::Changed`] otherwise).
    pub fn delete(&self, folder: &Path, id: &str, expected: &str) -> Result<(), VaultError> {
        let open = self.open(folder)?;
        let id = check_id(id)?;
        let from = note_file(&open.project.dir, &id);
        if fs::symlink_metadata(&from).is_err() {
            return Err(VaultError::UnknownNote);
        }
        let trash = self.trash_dir(&open.vault.vault);
        self.locked(&open.project, || {
            require_notes_dir(&open.project.root)?;
            let bytes = Self::checked_bytes(&from, expected)?;
            fsio::create_private_dir(&trash).map_err(VaultError::io("trash"))?;
            // Copy and remove: the repository and the data folder usually lie on other drives.
            let to = trash.join(format!("{}-{id}{NOTE_EXTENSION}", now_ms()));
            fsio::write_atomic(&to, &bytes).map_err(VaultError::io("trash"))?;
            fs::remove_file(&from).map_err(VaultError::io("note file"))
        })
    }

    /// `(deleted at, id, path)` of the trash files, newest first, one per note id.
    fn trash_files(trash: &Path) -> Vec<(u64, String, PathBuf)> {
        let Ok(entries) = fs::read_dir(trash) else {
            return Vec::new();
        };
        let mut files: Vec<(u64, String, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let (stamp, rest) = name.split_once('-')?;
                let stamp: u64 = stamp.parse().ok()?;
                Some((stamp, note_id_of(rest)?.to_owned(), e.path()))
            })
            .collect();
        files.sort_by_key(|file| std::cmp::Reverse(file.0));
        let mut seen = std::collections::HashSet::new();
        files.retain(|(_, id, _)| seen.insert(id.clone()));
        files
    }

    pub fn list_trash(&self, folder: &Path) -> Result<Vec<SharedTrashRow>, VaultError> {
        let open = self.open(folder)?;
        let mut budget = MAX_SCAN_BYTES;
        let mut rows = Vec::new();
        let mut paths = Vec::new();
        for (deleted_at, id, path) in Self::trash_files(&self.trash_dir(&open.vault.vault)) {
            let Some(len) = stamp(&path).map(|(_, len)| len) else {
                continue;
            };
            let Some(rest) = budget.checked_sub(len) else {
                break;
            };
            budget = rest;
            rows.push((deleted_at, id.clone()));
            paths.push((id, path));
        }
        // One call's worth at a time (one trash file per id); only the titles are kept.
        let mut titles: HashMap<String, String> = HashMap::new();
        super::team::open_paths(&open, &paths, |id, result| {
            if let Ok(note) = result {
                titles.insert(id.to_owned(), note.plain.meta.title);
            }
        })?;
        Ok(rows
            .into_iter()
            .filter_map(|(deleted_at, id)| {
                let title = titles.remove(&id)?;
                Some(SharedTrashRow {
                    id,
                    title,
                    deleted_at,
                    color: NoteColor::default(),
                })
            })
            .collect())
    }

    /// Back into the repository with its exact bytes; under a new id and a new seal (made
    /// before the lock is taken) when the old id is taken again. Returns the id.
    pub fn restore(&self, folder: &Path, id: &str) -> Result<String, VaultError> {
        let open = self.open(folder)?;
        let id = check_id(id)?;
        let (_, _, from) = Self::trash_files(&self.trash_dir(&open.vault.vault))
            .into_iter()
            .find(|(_, trashed, _)| *trashed == id)
            .ok_or(VaultError::UnknownNote)?;
        let bytes = read_file(&from)?.ok_or(VaultError::UnknownNote)?;
        if open.team().is_some() {
            let (restored, file) = super::team::restore(self, &open, &id, &bytes)?;
            fs::remove_file(&from).map_err(VaultError::io("trash"))?;
            self.wrote(&open, &restored, &file);
            return Ok(restored);
        }
        // The id is bound into the ciphertext: a new id means a new encryption.
        let plain = Self::decrypt(&open, &id, &bytes)?;
        let fresh = uuid::Uuid::new_v4().to_string();
        let resealed = Self::seal(&open, &fresh, &plain)?;
        let restored = self.locked(&open.project, || {
            // As every write: a notes folder that went meanwhile is never made again (H1).
            require_notes_dir(&open.project.root)?;
            let target = note_file(&open.project.dir, &id);
            // Under its own id only while the name is free, never over a file another program
            // wrote there; else under the new id.
            match fsio::write_atomic_new(&target, &bytes) {
                Ok(()) => Ok(id.clone()),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    Self::write_new(&open, &fresh, &resealed)?;
                    Ok(fresh.clone())
                }
                Err(error) => Err(VaultError::io("note file")(error)),
            }
        })?;
        fs::remove_file(&from).map_err(VaultError::io("trash"))?;
        let file = if restored == id {
            bytes.as_slice()
        } else {
            resealed.as_bytes()
        };
        self.wrote(&open, &restored, file);
        Ok(restored)
    }

    /// Title, Markdown and version, for moving a note out.
    pub fn note_for_move(
        &self,
        folder: &Path,
        id: &str,
    ) -> Result<(String, String, String), VaultError> {
        let note = self.read(folder, id)?;
        Ok((note.title, note.text, note.version))
    }
}

/// The times of an edit (security review S-F2): `updated` becomes now, never a time in the
/// future another computer's clock wrote (Hangar seals a write only with
/// `created <= updated <= now + 24 h`, and a future `updated` would win every Git conflict), and
/// `created` is never later than it.
pub(super) fn touch(meta: &mut NoteMeta) {
    let now = now_ms();
    meta.updated = now.max(meta.updated.min(now));
    meta.created = meta.created.min(meta.updated);
}

pub(super) fn title_error(error: notes::NotesError) -> VaultError {
    match error {
        notes::NotesError::InvalidTitle(reason) => VaultError::InvalidTitle(reason),
        _ => VaultError::InvalidTitle("invalid"),
    }
}
