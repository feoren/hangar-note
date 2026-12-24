//! The files of the locked notes: reading, saving, trash and rescue. The rules are those of the
//! shared notes (`vault/store.rs`): the new file is sealed first; then, under the vault's lock,
//! the old one is replaced only while it still holds the bytes the caller read. A text that lost
//! that race becomes a second sealed note, never plaintext and never nothing.
//!
//! On top of them: a vault is written to only if the person confirmed it here and its
//! `vault.json` and writing key are still the confirmed ones, and a note's file that is older
//! than what this computer has seen is never overwritten or adopted silently.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use hangar_team_crypto::notes::{self as crypto, KeyRing, NotesCryptoError, VaultId, MAX_FILE_LEN};
use hangar_team_crypto::OsEntropy;

use super::datafile::DataFile;
use super::draft::SealedDraft;
use super::format::{self, checked_title, LockedMeta, LockedPlain, NoteState};
use super::known::{
    key_prints, slot_hash, writing_print, Freshness, Known, KnownVault, Seen, SeenNote, KNOWN_FILE,
    SEEN_FILE,
};
use super::loan::{with_ring, InHand, RingAccess};
use super::steps::{io_step, step, touches_disk};
use super::{CopyNames, LockedError, LOCKED_DIR, LOCKED_SCOPE_PREFIX, RESCUE_DIR};
use crate::color::NoteColor;
use crate::fsio::{self, lock, now_ms};
use crate::history::{HistoryError, HistoryStore, VersionId, VersionKind};
use crate::notes::away::Gone;
use crate::notes::{content_version, MAX_NOTE_BYTES};
use crate::vault::format::{
    note_id_of, parse_vault, vault_json, Vault, VaultFile, VaultMode, ATTRIBUTES, ATTRIBUTES_FILE,
    MAX_VAULT_BYTES, NOTE_EXTENSION, VAULT_FILE,
};

const LOCK_FILE: &str = ".lock";
const TRASH_DIR: &str = ".trash";
const LOCK_WAIT: Duration = Duration::from_secs(2);
const LOCK_RETRY: Duration = Duration::from_millis(10);
/// Vaults looked at below `locked/`; more than one only if several PCs each started their own.
const MAX_VAULTS: usize = 64;
const MAX_NOTES: usize = 5000;
const MAX_DIR_ENTRIES: usize = 4 * MAX_NOTES;
/// Bytes one listing reads at most; files beyond that count as unread.
const MAX_SCAN_BYTES: u64 = 256 * 1024 * 1024;
/// Opened under the lock state's mutex in one go: a few milliseconds.
const MAX_BATCH_FILES: usize = 64;
const MAX_BATCH_BYTES: usize = 4 * 1024 * 1024;

/// The scope name of a vault's notes in Hangar Note's own data.
pub fn scope_of(vault: &VaultId) -> String {
    format!("{LOCKED_SCOPE_PREFIX}{}", vault.to_hex())
}

/// A vault, without any key: found in the notes folder, or remembered and gone from there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundVault {
    pub vault: VaultId,
    pub state: VaultState,
    pub trust: Trust,
    /// Its note files, readable or not.
    pub notes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultState {
    Usable {
        code_slot: String,
    },
    NewerFormat,
    Damaged,
    /// `vault.json` is gone; [`LockedStore::restore_vault_file`] brings it back.
    Missing,
}

/// A vault opened with its recovery code ([`LockedStore::confirm`]).
#[derive(Debug)]
pub struct Opened {
    pub ring: KeyRing,
    /// The code is right, but `vault.json` is damaged, exchanged or gone and the ring comes from
    /// this computer's copy: say so. Reading works, writing does not until
    /// [`LockedStore::reinstate_vault_file`].
    pub vault_file_changed: bool,
    /// Which slot the code opened ([`slot_hash`]).
    pub(super) slot: String,
}

/// What this computer knows about a vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Trust {
    /// New notes go here.
    Home,
    /// Notes may be written here.
    Writable,
    /// Opened with its code, but the person has not let notes be written here.
    ReadOnly,
    /// Never opened here. Not counted in "Locked notes (n)".
    Unknown,
}

/// One row of the open list. `Debug` leaves the title out.
#[derive(Clone, PartialEq, Eq)]
pub struct LockedRow {
    pub vault: VaultId,
    pub id: String,
    pub title: String,
    pub created: u64,
    pub updated: u64,
    pub color: NoteColor,
    pub freshness: Freshness,
}

impl std::fmt::Debug for LockedRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LockedRow")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// The notes of an open vault, the last edited first, and what did not open. Nothing here is
/// changed or removed for not opening.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    pub rows: Vec<LockedRow>,
    /// Damaged, exchanged, or sealed with a key this ring lacks.
    pub damaged: Vec<String>,
    pub newer: Vec<String>,
    /// Opens, but is no locked note.
    pub foreign: Vec<String>,
    /// A deleted note's file outside the trash; [`LockedStore::accept`] takes it back.
    pub misplaced: Vec<String>,
    /// States newer than the remembered ones ([`LockedStore::seen_in`]).
    news: Vec<(String, SeenNote)>,
}

impl Listing {
    /// Opens a batch; touches no disk.
    pub fn add(
        &mut self,
        files: &Files,
        ring: &KeyRing,
        batch: Batch,
        untitled: &str,
    ) -> Result<(), LockedError> {
        files.gate.check(&files.vault, ring)?;
        let (vault, seen) = (&files.vault, &files.seen);
        for BatchFile { id, bytes, .. } in batch.0 {
            let opened = bytes.and_then(|bytes| {
                open(ring, vault, &id, &bytes, untitled)
                    .map(|plain| (content_version(&bytes), plain))
            });
            match opened {
                Ok((_, plain)) if plain.meta.state != NoteState::Live => self.misplaced.push(id),
                Ok((version, plain)) => {
                    let found = seen_note(&plain, &version);
                    let freshness = seen.freshness(vault, &id, &found);
                    if freshness == Freshness::Current && seen.is_news(vault, &id, &found) {
                        self.news.push((id.clone(), found));
                    }
                    self.rows.push(LockedRow {
                        vault: *vault,
                        title: plain.meta.title.clone(),
                        created: plain.meta.created,
                        updated: plain.meta.updated,
                        color: plain.meta.color,
                        freshness,
                        id,
                    });
                }
                Err(LockedError::NewerFormat) => self.newer.push(id),
                Err(LockedError::Foreign) => self.foreign.push(id),
                Err(_) => self.damaged.push(id),
            }
        }
        Ok(())
    }
}

/// Who may read in a vault's folder.
#[derive(Debug)]
enum Gate {
    Open,
    /// `vault.json` is damaged or gone: only the ring confirmed on this computer.
    Confirmed {
        keys: Vec<String>,
        gone: bool,
    },
}

impl Gate {
    fn check(&self, vault: &VaultId, ring: &KeyRing) -> Result<(), LockedError> {
        match self {
            Self::Confirmed { keys, gone } if *keys != key_prints(vault, ring) => Err(if *gone {
                LockedError::NoVault
            } else {
                LockedError::Damaged
            }),
            _ => Ok(()),
        }
    }
}

/// Files of a vault still to be read, and what is known about them. Reading needs no key, so it
/// happens without the lock state's mutex.
#[derive(Debug)]
pub struct Files {
    vault: VaultId,
    gate: Gate,
    seen: Seen,
    left: std::vec::IntoIter<(PathBuf, String, u64)>,
    budget: u64,
}

/// Sealed files read together: opened under the mutex, so few enough for locking to wait.
#[derive(Debug)]
pub struct Batch(Vec<BatchFile>);

#[derive(Debug)]
struct BatchFile {
    id: String,
    at: u64,
    bytes: Result<Vec<u8>, LockedError>,
}

impl Files {
    fn new(vault: &VaultId, gate: Gate, seen: Seen, left: Vec<(PathBuf, String, u64)>) -> Self {
        Self {
            vault: *vault,
            gate,
            seen,
            left: left.into_iter(),
            budget: MAX_SCAN_BYTES,
        }
    }

    /// Reads the next files; `None` when there are no more.
    pub fn next_batch(&mut self) -> Option<Batch> {
        let mut batch = Vec::new();
        let mut size = 0;
        while batch.len() < MAX_BATCH_FILES && size < MAX_BATCH_BYTES {
            let Some((path, id, at)) = self.left.next() else {
                break;
            };
            let len = fs::symlink_metadata(&path).map_or(0, |meta| meta.len());
            let bytes = match self.budget.checked_sub(len) {
                None => Err(LockedError::TooLarge),
                Some(rest) => {
                    self.budget = rest;
                    match read_file(&path) {
                        // Gone since the folder was listed.
                        Ok(None) => continue,
                        Ok(Some(bytes)) => Ok(bytes),
                        Err(error) => Err(error),
                    }
                }
            };
            size += bytes.as_ref().map_or(0, Vec::len);
            batch.push(BatchFile { id, at, bytes });
        }
        (!batch.is_empty()).then_some(Batch(batch))
    }
}

impl Batch {
    /// The ids of the live notes whose title or text has `query` (from
    /// [`crate::notes::validate_query`], in lower case). Touches no disk.
    pub(super) fn matching(
        self,
        files: &Files,
        ring: &KeyRing,
        query: &str,
        untitled: &str,
    ) -> Result<Vec<String>, LockedError> {
        files.gate.check(&files.vault, ring)?;
        let has = |text: &str| zeroize::Zeroizing::new(text.to_lowercase()).contains(query);
        let found = self
            .0
            .into_iter()
            .filter_map(|BatchFile { id, bytes, .. }| {
                let plain = open(ring, &files.vault, &id, &bytes.ok()?, untitled).ok()?;
                let live = plain.meta.state == NoteState::Live;
                (live && (has(&plain.meta.title) || has(&plain.body))).then_some(id)
            });
        Ok(found.collect())
    }
}

/// A note's file as read; opened without touching a disk.
#[derive(Debug)]
pub struct SealedFile {
    vault: VaultId,
    id: String,
    bytes: Vec<u8>,
    gate: Gate,
    seen: Seen,
}

impl SealedFile {
    /// Remember it with [`LockedStore::seen_note`] afterwards.
    pub fn open(&self, ring: &KeyRing, untitled: &str) -> Result<LockedNote, LockedError> {
        let note = self.open_any(ring, untitled)?;
        if note.plain.meta.state == NoteState::Live {
            Ok(note)
        } else {
            Err(LockedError::Misplaced)
        }
    }

    /// Whatever the file's state says.
    fn open_any(&self, ring: &KeyRing, untitled: &str) -> Result<LockedNote, LockedError> {
        self.gate.check(&self.vault, ring)?;
        let plain = open(ring, &self.vault, &self.id, &self.bytes, untitled)?;
        let version = content_version(&self.bytes);
        let found = seen_note(&plain, &version);
        Ok(LockedNote {
            vault: self.vault,
            id: self.id.clone(),
            freshness: self.seen.freshness(&self.vault, &self.id, &found),
            plain,
            version,
        })
    }
}

/// A deleted note. `Debug` leaves the title out.
#[derive(Clone, PartialEq, Eq)]
pub struct TrashRow {
    pub id: String,
    pub title: String,
    pub deleted_at: u64,
    pub color: NoteColor,
    /// A live note's file somebody else moved into the trash, or a crash left there.
    pub moved: bool,
}

impl TrashRow {
    /// Opens a batch of deleted notes; touches no disk. What does not open has no row.
    pub fn add(
        rows: &mut Vec<Self>,
        files: &Files,
        ring: &KeyRing,
        batch: Batch,
        untitled: &str,
    ) -> Result<(), LockedError> {
        files.gate.check(&files.vault, ring)?;
        for BatchFile { id, at, bytes } in batch.0 {
            let Ok(bytes) = bytes else { continue };
            if let Ok(plain) = open(ring, &files.vault, &id, &bytes, untitled) {
                rows.push(Self {
                    title: plain.meta.title.clone(),
                    color: plain.meta.color,
                    moved: plain.meta.state != NoteState::Trash,
                    id,
                    deleted_at: at,
                });
            }
        }
        Ok(())
    }
}

impl std::fmt::Debug for TrashRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrashRow")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// An opened note; `version` is the SHA-256 of the sealed file as read.
#[derive(Debug, Clone, PartialEq)]
pub struct LockedNote {
    pub vault: VaultId,
    pub id: String,
    pub plain: LockedPlain,
    pub version: String,
    pub freshness: Freshness,
}

/// A new note, sealed but in no file yet ([`LockedStore::prepare_new`]).
pub(super) struct PreparedNote {
    pub(super) vault: VaultId,
    pub(super) id: String,
    /// The fingerprint of the key it is sealed with.
    pub(super) key: String,
    sealed: String,
    state: SeenNote,
}

impl PreparedNote {
    /// SHA-256 of the file it becomes.
    pub(super) fn hash(&self) -> &str {
        &self.state.hash
    }
}

/// What a save did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Saved {
    /// Written, or nothing to write; the file's version now.
    Saved { version: String },
    /// The file had changed, was gone or is an older state: the text is a second sealed note, the other one stays.
    SavedAsCopy { id: String, version: String },
}

/// Where a text handed over while locking went ([`LockedStore::keep`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    Saved(Saved),
    /// Sealed into the data folder; [`LockedStore::recover`] brings it back.
    Rescued,
}

/// The locked notes below a notes root. Clones are not needed: one per app.
#[derive(Debug)]
pub struct LockedStore {
    notes_root: PathBuf,
    rescue_root: PathBuf,
    /// Hangar Note's data folder, where the journals of the moves lie.
    data_dir: PathBuf,
    known: DataFile<Known>,
    seen: DataFile<Seen>,
    /// Shared with the private notes' store and its access gate.
    writable: Arc<AtomicBool>,
    history: Option<Arc<HistoryStore>>,
    /// Held around the OS lock: threads of this process queue here first.
    io: Mutex<()>,
    /// Vaults whose leftover temporary files were looked for in this run.
    swept: Mutex<HashSet<VaultId>>,
    lock_wait: Duration,
}

impl LockedStore {
    /// `notes_root` is the notes folder with the scopes, `data_dir` Hangar Note's data folder.
    pub fn new(notes_root: &Path, data_dir: &Path, writable: Arc<AtomicBool>) -> Self {
        Self {
            notes_root: notes_root.to_path_buf(),
            rescue_root: data_dir.join(RESCUE_DIR),
            data_dir: data_dir.to_path_buf(),
            known: DataFile::new(
                data_dir.join(KNOWN_FILE),
                "list of the locked notes' vaults",
            ),
            seen: DataFile::new(data_dir.join(SEEN_FILE), "list of the locked notes' states"),
            writable,
            history: None,
            io: Mutex::default(),
            swept: Mutex::default(),
            lock_wait: LOCK_WAIT,
        }
    }

    /// Keeps earlier versions, sealed (ADR 0023).
    pub fn with_history(mut self, history: Arc<HistoryStore>) -> Self {
        self.history = Some(history);
        self
    }

    #[cfg(test)]
    pub(super) fn with_lock_wait(mut self, wait: Duration) -> Self {
        self.lock_wait = wait;
        self
    }

    // ----- Folders -------------------------------------------------------------------------

    fn root(&self) -> PathBuf {
        self.notes_root.join(LOCKED_DIR)
    }

    fn check_writable(&self) -> Result<(), LockedError> {
        if self.writable.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err(LockedError::ReadOnly)
        }
    }

    /// `locked/` or a vault's folder as a real folder inside the notes root; `None` while it is
    /// missing. The notes folder is untrusted: a link there never leads a write elsewhere.
    fn real_dir(&self, vault: Option<&VaultId>) -> Result<Option<PathBuf>, LockedError> {
        let mut dir = self.root();
        let mut levels = vec![dir.clone()];
        if let Some(vault) = vault {
            dir = dir.join(vault.to_hex());
            levels.push(dir.clone());
        }
        for level in &levels {
            match fs::symlink_metadata(level) {
                Ok(meta) if fsio::is_link_meta(&meta) || !meta.is_dir() => {
                    return Err(LockedError::UnsafeFolder)
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(LockedError::io("locked notes folder")(error)),
            }
        }
        // A mount point the metadata does not report still resolves elsewhere.
        let real =
            |path: &Path| fs::canonicalize(path).map_err(LockedError::io("locked notes folder"));
        if real(&dir)?.starts_with(real(&self.notes_root)?) {
            Ok(Some(dir))
        } else {
            Err(LockedError::UnsafeFolder)
        }
    }

    /// Makes one folder level, private to the person; whatever else stands there is refused.
    fn make_dir(dir: &Path) -> Result<(), LockedError> {
        match fsio::create_private_dir(dir) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
                Err(LockedError::io("locked notes folder")(error))
            }
            _ if fsio::is_regular_dir(dir) => Ok(()),
            _ => Err(LockedError::UnsafeFolder),
        }
    }

    /// The vault's folder for reading, and who may read there. Needs no key.
    fn readable_dir(&self, vault: &VaultId) -> Result<(PathBuf, Gate), LockedError> {
        let dir = self.real_dir(Some(vault))?.ok_or(LockedError::NoVault)?;
        let reason = match Self::vault_state(&dir, vault)? {
            VaultState::Usable { .. } => return Ok((dir, Gate::Open)),
            VaultState::NewerFormat => return Err(LockedError::NewerFormat),
            VaultState::Damaged => LockedError::Damaged,
            VaultState::Missing => LockedError::NoVault,
        };
        let keys = self
            .known
            .load()?
            .vault(vault)
            .map(|entry| entry.keys.clone())
            .unwrap_or_default();
        let gone = matches!(reason, LockedError::NoVault);
        Ok((dir, Gate::Confirmed { keys, gone }))
    }

    /// What `vault.json` in `dir` says. A team vault, or one with another id than its folder, is
    /// no vault of locked notes.
    fn vault_state(dir: &Path, vault: &VaultId) -> Result<VaultState, LockedError> {
        let bytes = match fsio::read_capped(&dir.join(VAULT_FILE), MAX_VAULT_BYTES) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return Ok(VaultState::Damaged),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(VaultState::Missing)
            }
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                return Ok(VaultState::Damaged)
            }
            Err(error) => return Err(LockedError::io("vault.json")(error)),
        };
        Ok(match parse_vault(&bytes) {
            VaultFile::Known(Vault {
                vault: found,
                mode: VaultMode::Solo { code_slot },
            }) if found == *vault && slot_is_newer(&code_slot, vault) => VaultState::NewerFormat,
            VaultFile::Known(Vault {
                vault: found,
                mode: VaultMode::Solo { code_slot },
            }) if found == *vault => VaultState::Usable { code_slot },
            VaultFile::Newer => VaultState::NewerFormat,
            _ => VaultState::Damaged,
        })
    }

    /// Runs `work` in the vault's folder with its lock held; checked again under it, since the
    /// folder can go or change while the caller sealed. `key` is the fingerprint of the key the
    /// caller sealed with.
    ///
    /// Locks are taken in this order: the vault's, a scope's, then those of the history and of
    /// Hangar Note's own files. So `work` calls nothing here that takes the vault's lock again.
    fn locked<T, E: From<LockedError>>(
        &self,
        vault: &VaultId,
        key: Option<&str>,
        work: impl FnOnce(&Path) -> Result<T, E>,
    ) -> Result<T, E> {
        self.check_writable()?;
        let _queue = lock(&self.io);
        let dir = self.real_dir(Some(vault))?.ok_or(LockedError::NoVault)?;
        let _held = self.hold(&dir)?;
        self.check_access(&dir, vault, key)?;
        if lock(&self.swept).insert(*vault) {
            let now = SystemTime::now();
            crate::notes::sweep_temps_in(&dir, now);
            let trash = dir.join(TRASH_DIR);
            if fsio::is_regular_dir(&trash) {
                crate::notes::sweep_temps_in(&trash, now);
            }
        }
        work(&dir)
    }

    fn hold(&self, dir: &Path) -> Result<fsio::HeldLock, LockedError> {
        fsio::take_lock(&dir.join(LOCK_FILE), self.lock_wait, LOCK_RETRY).map_err(|error| {
            match error.kind() {
                io::ErrorKind::TimedOut => LockedError::Busy,
                _ => LockedError::io("lock file")(error),
            }
        })
    }

    /// Whether the vault may be written to: confirmed by the person, `vault.json` still the one
    /// its ring was opened from, and `key` the ring's writing key. A sync that puts an old or
    /// foreign `vault.json` there would otherwise lead to notes no known code opens.
    fn check_access(
        &self,
        dir: &Path,
        vault: &VaultId,
        key: Option<&str>,
    ) -> Result<(), LockedError> {
        let code_slot = match Self::vault_state(dir, vault)? {
            VaultState::Usable { code_slot } => code_slot,
            VaultState::NewerFormat => return Err(LockedError::NewerFormat),
            VaultState::Damaged => return Err(LockedError::Damaged),
            VaultState::Missing => return Err(LockedError::NoVault),
        };
        let known = self.known.load()?;
        let Some(entry) = known.vault(vault).filter(|entry| entry.writable) else {
            return Err(LockedError::Unconfirmed);
        };
        let same_key = key.is_none_or(|key| entry.keys.last().is_some_and(|last| last == key));
        if entry.code_slot == code_slot && same_key {
            Ok(())
        } else {
            Err(LockedError::AccessChanged)
        }
    }

    // ----- Vaults --------------------------------------------------------------------------

    /// The vaults below `locked/` and the remembered ones, by id. Needs no key, writes nothing.
    pub fn vaults(&self) -> Result<Vec<FoundVault>, LockedError> {
        // Without a readable list no vault is trusted; the code confirms one again.
        let known = self.known.load().unwrap_or_default();
        let mut ids: BTreeSet<VaultId> = known
            .vaults
            .keys()
            .filter_map(|id| VaultId::from_hex(id))
            .collect();
        if let Some(root) = self.real_dir(None)? {
            let found = fs::read_dir(&root)
                .map_err(LockedError::io("locked notes folder"))?
                .take(MAX_DIR_ENTRIES)
                .flatten()
                .filter_map(|entry| VaultId::from_hex(entry.file_name().to_str()?))
                .take(MAX_VAULTS);
            ids.extend(found);
        }
        let mut vaults = Vec::new();
        for vault in ids {
            let trust = match known.vault(&vault) {
                _ if known.is_home(&vault) => Trust::Home,
                Some(entry) if entry.writable => Trust::Writable,
                Some(_) => Trust::ReadOnly,
                None => Trust::Unknown,
            };
            let (state, notes) = match self.real_dir(Some(&vault)) {
                Ok(Some(dir)) => (Self::vault_state(&dir, &vault)?, note_ids(&dir)?.len()),
                Ok(None) => (VaultState::Missing, 0),
                Err(LockedError::UnsafeFolder) => (VaultState::Damaged, 0),
                Err(error) => return Err(error),
            };
            if trust == Trust::Unknown && state == VaultState::Missing {
                continue;
            }
            vaults.push(FoundVault {
                vault,
                state,
                trust,
                notes,
            });
        }
        Ok(vaults)
    }

    /// The vaults worth showing: a set-up that was given up leaves an empty one nobody knows. Without
    /// a home it shows all the same: it may be another computer's, whose notes are still to come,
    /// and hiding it would have the person set up a second one beside it.
    pub fn vaults_to_show(&self) -> Result<Vec<FoundVault>, LockedError> {
        let mut found = self.vaults()?;
        if !found.iter().any(|found| found.trust == Trust::Home) {
            return Ok(found);
        }
        found.retain(|found| {
            let trash = || trash_files(&self.root().join(found.vault.to_hex()).join(TRASH_DIR));
            found.trust != Trust::Unknown || found.notes > 0 || !trash().is_empty()
        });
        Ok(found)
    }

    /// How many notes the row shows while locked: those of confirmed vaults.
    pub fn count(&self) -> Result<usize, LockedError> {
        Ok(self
            .vaults()?
            .iter()
            .filter(|found| matches!(found.trust, Trust::Home | Trust::Writable))
            .map(|found| found.notes)
            .sum())
    }

    /// The vault new notes go to: `None` before the first set-up, an error while it is missing,
    /// changed or damaged. It is remembered in the data folder and never guessed from what lies
    /// in the notes folder, and no other vault silently takes its place.
    pub fn home(&self) -> Result<Option<VaultId>, LockedError> {
        let known = match self.known.load() {
            Ok(known) => known,
            Err(LockedError::Damaged) if self.vaults()?.is_empty() => return Ok(None),
            Err(error) => return Err(error),
        };
        let Some(home) = known.home.as_deref() else {
            return Ok(None);
        };
        let vault = VaultId::from_hex(home).ok_or(LockedError::Damaged)?;
        let dir = self.real_dir(Some(&vault))?.ok_or(LockedError::NoVault)?;
        self.check_access(&dir, &vault, None)?;
        Ok(Some(vault))
    }

    /// What this computer remembers as the home, whatever state that vault is in; `None` also if
    /// the list cannot be read.
    pub(super) fn home_entry(&self) -> Result<Option<String>, LockedError> {
        match self.known.load() {
            Ok(known) => Ok(known.home),
            Err(LockedError::Damaged) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// The files of a new, empty vault; [`Self::confirm`] makes it count. Refused while this
    /// computer has a home vault, even a missing one. `code_slot` is the key ring sealed under
    /// the recovery code (`hangar_team_crypto::notes::seal_code_slot`).
    #[cfg(test)]
    pub fn create_vault(&self, vault: &VaultId, code_slot: &str) -> Result<(), LockedError> {
        self.check_writable()?;
        if self.home()?.is_some() {
            return Err(LockedError::Exists);
        }
        self.make_vault(vault, code_slot)
    }

    /// [`Self::create_vault`] beside whatever home there is; [`Self::take_home`] asks about it.
    pub(super) fn make_vault(&self, vault: &VaultId, code_slot: &str) -> Result<(), LockedError> {
        self.check_writable()?;
        if code_slot.is_empty() {
            return Err(LockedError::Damaged);
        }
        self.write_vault_file(vault, code_slot, false)
    }

    /// With `replace`, what stands there is set aside first, beside it; a newer format never.
    fn write_vault_file(
        &self,
        vault: &VaultId,
        code_slot: &str,
        replace: bool,
    ) -> Result<(), LockedError> {
        let _queue = lock(&self.io);
        fsio::create_private_dir(&self.notes_root)
            .map_err(LockedError::io("locked notes folder"))?;
        Self::make_dir(&self.root())?;
        let dir = self.root().join(vault.to_hex());
        Self::make_dir(&dir)?;
        self.real_dir(Some(vault))?.ok_or(LockedError::NoVault)?;
        let _held = self.hold(&dir)?;
        let text = vault_json(&Vault {
            vault: *vault,
            mode: VaultMode::Solo {
                code_slot: code_slot.to_owned(),
            },
        });
        let path = dir.join(VAULT_FILE);
        let mut aside = None;
        if replace {
            match Self::vault_state(&dir, vault)? {
                VaultState::Usable { code_slot: found } if found == code_slot => return Ok(()),
                VaultState::NewerFormat => return Err(LockedError::NewerFormat),
                VaultState::Missing => {}
                VaultState::Usable { .. } | VaultState::Damaged => {
                    let to = dir.join(format!("{VAULT_FILE}.replaced-{}", now_ms()));
                    fsio::rename_no_replace(&path, &to).map_err(LockedError::io("vault.json"))?;
                    aside = Some(to);
                }
            }
        }
        let written = step("vault-file", &path)
            .and_then(|()| write_new(&path, text.as_bytes(), "vault.json"))
            .and_then(|()| match Self::vault_state(&dir, vault)? {
                VaultState::Usable { code_slot: found } if found == code_slot => Ok(()),
                _ => Err(LockedError::Unreadable),
            });
        if let Err(error) = written {
            if let Some(aside) = aside {
                // As it was, unless something stands there by now.
                let _ = fsio::rename_no_replace(&aside, &path);
            }
            return Err(error);
        }
        match write_new(
            &dir.join(ATTRIBUTES_FILE),
            ATTRIBUTES.as_bytes(),
            "Git file",
        ) {
            Ok(()) | Err(LockedError::Exists) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Trusts a vault whose code slot `open` opened: `open` gets the slot as `vault.json` holds
    /// it now, read from disk, and returns its ring. What is remembered is that slot and that
    /// ring's keys, so a key never gets here another way and rings are never merged (the last
    /// key added would become the writing one).
    ///
    /// If `vault.json` is damaged, exchanged or gone, `open` is tried on this computer's copy:
    /// the code is right then, the notes can be read, and [`Opened::vault_file_changed`] says
    /// what is wrong. A ring that lacks a key known here is somebody else's: it is refused with
    /// [`LockedError::OtherKey`] and changes nothing, whoever talked the person into typing its
    /// code.
    ///
    /// A new vault is read only until [`Self::allow_writing`]; one that was writable stays so.
    /// `projects` are the vaults of shared project notes known on this computer: they have the
    /// same format, and other people know their code.
    pub fn confirm<E: From<LockedError>>(
        &self,
        vault: &VaultId,
        projects: &HashSet<VaultId>,
        open: impl Fn(&str) -> Result<KeyRing, E>,
    ) -> Result<Opened, E> {
        if projects.contains(vault) {
            return Err(LockedError::Foreign.into());
        }
        let state = match self.real_dir(Some(vault))? {
            Some(dir) => Self::vault_state(&dir, vault)?,
            None => VaultState::Missing,
        };
        let known = match self.known.load() {
            // Trusted again from scratch; the change sets the file aside.
            Err(LockedError::Damaged) => Known::default(),
            known => known?,
        };
        let entry = known.vault(vault);
        let failed = match state {
            VaultState::Usable { code_slot } => match open(&code_slot) {
                Ok(ring) => return Ok(self.trust(vault, code_slot, ring)?),
                Err(error) if entry.is_some_and(|entry| entry.code_slot == code_slot) => {
                    return Err(error)
                }
                Err(error) => error,
            },
            VaultState::NewerFormat => return Err(LockedError::NewerFormat.into()),
            VaultState::Damaged => LockedError::Damaged.into(),
            VaultState::Missing => LockedError::NoVault.into(),
        };
        let Some(entry) = entry else {
            return Err(failed);
        };
        match open(&entry.code_slot) {
            Ok(ring) if entry.keys == key_prints(vault, &ring) => Ok(Opened {
                ring,
                vault_file_changed: true,
                slot: slot_hash(&entry.code_slot),
            }),
            _ => Err(failed),
        }
    }

    /// Remembers the slot and the keys it held, unless a key known here is not among them.
    fn trust(
        &self,
        vault: &VaultId,
        code_slot: String,
        ring: KeyRing,
    ) -> Result<Opened, LockedError> {
        let slot = slot_hash(&code_slot);
        step("vault-trust", &self.root())?;
        self.known.change(|known| {
            let old = known.vault(vault);
            let new = KnownVault::new(
                vault,
                &code_slot,
                &ring,
                old.is_some_and(|entry| entry.writable),
            );
            if old.is_some_and(|old| old.keys.iter().any(|key| !new.keys.contains(key))) {
                return Err(LockedError::OtherKey);
            }
            known.vaults.insert(vault.to_hex(), new);
            Ok(())
        })?;
        Ok(Opened {
            ring,
            vault_file_changed: false,
            slot,
        })
    }

    /// Puts this computer's `vault.json` back in place of a damaged, exchanged or lost one, when
    /// the person asks for it, and only with what the code just opened from that very copy: a
    /// copy no known code opens is never put anywhere. The other file is set aside beside it.
    pub fn reinstate_vault_file(
        &self,
        vault: &VaultId,
        opened: &Opened,
    ) -> Result<(), LockedError> {
        self.reinstate_lent(vault, &opened.slot, &InHand(&opened.ring))
    }

    /// [`Self::reinstate_vault_file`] with a lent ring; `slot` is [`Opened::slot`].
    pub(super) fn reinstate_lent(
        &self,
        vault: &VaultId,
        slot: &str,
        keys: &dyn RingAccess,
    ) -> Result<(), LockedError> {
        self.check_writable()?;
        let known = self.known.load()?;
        let entry = known.vault(vault).ok_or(LockedError::Unconfirmed)?;
        let prints = with_ring(keys, |ring| key_prints(vault, ring))?;
        if slot_hash(&entry.code_slot) != slot || entry.keys != prints {
            return Err(LockedError::AccessChanged);
        }
        self.write_vault_file(vault, &entry.code_slot, true)
    }

    /// The person said "put new notes here": the vault may be written to **and** becomes the
    /// home. With another vault as the home until now, the question has to say both. Only for
    /// one opened with its code before.
    pub fn allow_writing(&self, vault: &VaultId) -> Result<(), LockedError> {
        self.known.change(|known| {
            known
                .vaults
                .get_mut(&vault.to_hex())
                .ok_or(LockedError::Unconfirmed)?
                .writable = true;
            known.home = Some(vault.to_hex());
            Ok(())
        })
    }

    /// The last step of a set-up: the new vault becomes the home and the one before is read only
    /// from now on, both in one write. [`LockedError::Exists`] if the home is no longer the one the
    /// person was asked about.
    pub(super) fn take_home(
        &self,
        vault: &VaultId,
        before: Option<&str>,
    ) -> Result<(), LockedError> {
        step("vault-home", &self.root())?;
        self.known.change(|known| {
            if known.home.as_deref() != before {
                return Err(LockedError::Exists);
            }
            if let Some(old) = before.and_then(|old| known.vaults.get_mut(old)) {
                old.writable = false;
            }
            known
                .vaults
                .get_mut(&vault.to_hex())
                .ok_or(LockedError::Unconfirmed)?
                .writable = true;
            known.home = Some(vault.to_hex());
            Ok(())
        })
    }

    /// Writes a lost `vault.json` again from this computer's copy, when the person asks for it;
    /// never over one that is there.
    pub fn restore_vault_file(&self, vault: &VaultId) -> Result<(), LockedError> {
        self.check_writable()?;
        let known = self.known.load()?;
        let entry = known.vault(vault).ok_or(LockedError::Unconfirmed)?;
        self.write_vault_file(vault, &entry.code_slot, false)
    }

    /// Whether `ring` is the one its vault's confirmed code slot holds.
    pub fn is_confirmed_ring(&self, vault: &VaultId, ring: &KeyRing) -> Result<bool, LockedError> {
        self.has_confirmed_ring(vault, &InHand(ring))
    }

    /// [`Self::is_confirmed_ring`] with a lent ring.
    pub(super) fn has_confirmed_ring(
        &self,
        vault: &VaultId,
        keys: &dyn RingAccess,
    ) -> Result<bool, LockedError> {
        let known = self.known.load()?;
        let prints = with_ring(keys, |ring| key_prints(vault, ring))?;
        Ok(known.vault(vault).is_some_and(|entry| entry.keys == prints))
    }

    /// The code slot the vault's confirmed ring was opened from.
    pub(super) fn confirmed_slot(&self, vault: &VaultId) -> Result<Option<String>, LockedError> {
        let known = self.known.load()?;
        Ok(known.vault(vault).map(|entry| entry.code_slot.clone()))
    }

    // ----- Seen states ---------------------------------------------------------------------

    /// Damaged: as if nothing had been seen; the next change sets the file aside.
    fn seen(&self) -> Seen {
        self.seen.load().unwrap_or_default()
    }

    /// Remembers states as the newest. A failure costs a warning later on, never the action.
    fn remember(&self, vault: &VaultId, notes: Vec<(String, SeenNote)>) {
        if notes.is_empty() {
            return;
        }
        let result = self.seen.change(|seen| {
            for (id, note) in notes {
                seen.set(vault, &id, note);
            }
            Ok(())
        });
        if let Err(error) = result {
            eprintln!("hangar-note: the state of a locked note was not remembered: {error}");
        }
    }

    // ----- Notes ---------------------------------------------------------------------------

    /// The notes of a vault whose key ring is `ring`. All at once; with the lock state's mutex
    /// use [`Self::files`], [`Files::next_batch`], [`Listing::add`] and [`Self::seen_in`].
    pub fn list(
        &self,
        ring: &KeyRing,
        vault: &VaultId,
        untitled: &str,
    ) -> Result<Listing, LockedError> {
        let mut files = self.files(vault)?;
        files.gate.check(vault, ring)?;
        let mut listing = Listing::default();
        while let Some(batch) = files.next_batch() {
            listing.add(&files, ring, batch, untitled)?;
        }
        self.seen_in(vault, &mut listing);
        Ok(listing)
    }

    /// The vault's note files, to be read in batches. Needs no key.
    pub fn files(&self, vault: &VaultId) -> Result<Files, LockedError> {
        let (dir, gate) = self.readable_dir(vault)?;
        let left = note_ids(&dir)?
            .into_iter()
            .map(|id| (note_file(&dir, &id), id, 0))
            .collect();
        Ok(Files::new(vault, gate, self.seen(), left))
    }

    /// The vault's deleted notes' files, the newest of each, for [`TrashRow::add`].
    pub fn trash_files(&self, vault: &VaultId) -> Result<Files, LockedError> {
        let (dir, gate) = self.readable_dir(vault)?;
        let left = trash_files(&dir.join(TRASH_DIR))
            .into_iter()
            .filter_map(|(id, files)| {
                let (at, path) = files.into_iter().next()?;
                Some((path, id, at))
            })
            .collect();
        Ok(Files::new(vault, gate, Seen::default(), left))
    }

    /// Sorts a finished list and remembers the states it found.
    pub fn seen_in(&self, vault: &VaultId, listing: &mut Listing) {
        listing
            .rows
            .sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
        self.remember(vault, std::mem::take(&mut listing.news));
    }

    /// The bytes of a note; needs no key. [`SealedFile::open`] opens them.
    pub fn fetch(&self, vault: &VaultId, id: &str) -> Result<SealedFile, LockedError> {
        let id = check_id(id)?;
        let (dir, gate) = self.readable_dir(vault)?;
        let bytes = read_file(&note_file(&dir, &id))?.ok_or(LockedError::UnknownNote)?;
        Ok(SealedFile {
            vault: *vault,
            id,
            bytes,
            gate,
            seen: self.seen(),
        })
    }

    /// Remembers the state of an opened note as seen here.
    pub fn seen_note(&self, note: &LockedNote) {
        let found = seen_note(&note.plain, &note.version);
        if note.freshness == Freshness::Current
            && self.seen().is_news(&note.vault, &note.id, &found)
        {
            self.remember(&note.vault, vec![(note.id.clone(), found)]);
        }
    }

    /// [`Self::fetch`], [`SealedFile::open`] and [`Self::seen_note`] in one, for a caller that
    /// holds no mutex.
    pub fn read(
        &self,
        ring: &KeyRing,
        vault: &VaultId,
        id: &str,
        untitled: &str,
    ) -> Result<LockedNote, LockedError> {
        self.read_lent(&InHand(ring), vault, id, untitled)
    }

    /// [`Self::read`] with a lent ring.
    pub(super) fn read_lent(
        &self,
        keys: &dyn RingAccess,
        vault: &VaultId,
        id: &str,
        untitled: &str,
    ) -> Result<LockedNote, LockedError> {
        let file = self.fetch(vault, id)?;
        let note = with_ring(keys, |ring| file.open(ring, untitled))??;
        self.seen_note(&note);
        Ok(note)
    }

    /// The person takes the file as it is: an older state, one of two that conflict, or a
    /// deleted note's file in the list. It is written again as the newest state.
    pub fn accept(
        &self,
        keys: &dyn RingAccess,
        vault: &VaultId,
        id: &str,
        expected: &str,
        untitled: &str,
    ) -> Result<String, LockedError> {
        let file = self.fetch(vault, id)?;
        let note = with_ring(keys, |ring| file.open_any(ring, untitled))??;
        if note.version != expected {
            return Err(LockedError::Changed);
        }
        let mut next = note.plain.clone();
        next.meta.state = NoteState::Live;
        self.rewrite(keys, &note, next, true)
    }

    /// A new note under `id` (the one it had before it was locked), or under a new one while a
    /// file or a deleted note has that: a later note can get the id of an earlier one with the
    /// same file name. Never replaces. Returns the id and the version.
    pub fn create(
        &self,
        keys: &dyn RingAccess,
        vault: &VaultId,
        id: &str,
        plain: &LockedPlain,
    ) -> Result<(String, String), LockedError> {
        loop {
            let note = self.prepare_new(keys, vault, id, plain)?;
            match self.write_prepared(&note) {
                Ok(()) => return Ok((note.id, note.state.hash)),
                // Taken since it was prepared; the next look finds that and picks a new one.
                Err(LockedError::Exists) => {}
                Err(error) => return Err(error),
            }
        }
    }

    /// The first half of [`Self::create`]: picks the id and seals the note in memory, so that the
    /// journal of a move can name the file before it exists ([`super::moves`]).
    pub(super) fn prepare_new(
        &self,
        keys: &dyn RingAccess,
        vault: &VaultId,
        id: &str,
        plain: &LockedPlain,
    ) -> Result<PreparedNote, LockedError> {
        self.check_writable()?;
        let mut id = check_id(id)?;
        checked_title(&plain.meta.title)?;
        if plain.body.len() > MAX_NOTE_BYTES {
            return Err(LockedError::TooLarge);
        }
        let mut plain = plain.clone();
        plain.meta.state = NoteState::Live;
        format::fit(&mut plain);
        let dir = self.real_dir(Some(vault))?.ok_or(LockedError::NoVault)?;
        if taken(&dir, &id) {
            id = uuid::Uuid::new_v4().to_string();
        }
        plain.meta.rev = self.seen().rev(vault, &id).saturating_add(1);
        let (key, sealed) = with_ring(keys, |ring| {
            (writing_print(vault, ring), seal(ring, vault, &id, &plain))
        })?;
        self.check_access(&dir, vault, Some(&key))?;
        let sealed = sealed?;
        let state = seen_note(&plain, &content_version(sealed.as_bytes()));
        Ok(PreparedNote {
            vault: *vault,
            id,
            key,
            sealed,
            state,
        })
    }

    /// Writes a prepared note; writing it twice is the same as once. [`LockedError::Exists`] if
    /// something else has its id by now: prepare it again.
    pub(super) fn write_prepared(&self, note: &PreparedNote) -> Result<(), LockedError> {
        self.locked(&note.vault, Some(&note.key), |dir| {
            let path = note_file(dir, &note.id);
            if read_file(&path).ok().flatten().as_deref() == Some(note.sealed.as_bytes()) {
                return Ok(());
            }
            if taken(dir, &note.id) {
                return Err(LockedError::Exists);
            }
            if note_ids(dir)?.len() >= MAX_NOTES {
                return Err(LockedError::TooMany);
            }
            step("prepared-write", &path)?;
            write_new(&path, note.sealed.as_bytes(), "locked note")?;
            // The plaintext may go next: on Unix the new name is only safe once its folder is.
            fsio::sync_dir(dir).map_err(LockedError::io("locked notes folder"))
        })?;
        self.remember(&note.vault, vec![(note.id.clone(), note.state.clone())]);
        Ok(())
    }

    /// Runs `work`, which deletes the plaintext of the note `id`, only while that note can be
    /// opened again: with the vault's lock held, `vault.json` read now is the confirmed one, `key`
    /// (the fingerprint of the key that sealed the note) is one the recovery code opens, and the
    /// note's file read now is byte for byte the one with `sealed_hash`, or a later state of it
    /// that this computer opened with the confirmed ring.
    ///
    /// `work` must not call anything here that takes the vault's lock ([`Self::locked`]).
    pub(super) fn with_confirmed_access<T, E: From<LockedError>>(
        &self,
        vault: &VaultId,
        key: &str,
        id: &str,
        sealed_hash: &str,
        work: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        self.locked(vault, None, |dir| {
            let known = self.known.load()?;
            if !known
                .vault(vault)
                .is_some_and(|entry| entry.keys.iter().any(|known| known == key))
            {
                return Err(LockedError::AccessChanged.into());
            }
            let deleted = || {
                let (_, path) = trash_files(&dir.join(TRASH_DIR))
                    .remove(id)?
                    .into_iter()
                    .next()?;
                read_file(&path).ok().flatten()
            };
            let bytes = read_file(&note_file(dir, id))?
                .or_else(deleted)
                .ok_or(LockedError::UnknownNote)?;
            let hash = content_version(&bytes);
            if hash != sealed_hash && !self.seen().is_newest(vault, id, &hash) {
                return Err(LockedError::Changed.into());
            }
            work()
        })
    }

    /// Whether the note's file is the one with `hash`; needs no key.
    pub(super) fn holds(&self, vault: &VaultId, id: &str, hash: &str) -> Result<bool, LockedError> {
        let dir = self.real_dir(Some(vault))?.ok_or(LockedError::NoVault)?;
        Ok(read_file(&note_file(&dir, id))?.is_some_and(|bytes| content_version(&bytes) == hash))
    }

    /// Whether a note's file still has the name it gets right before it goes.
    pub(super) fn is_hidden(&self, vault: &VaultId, hidden: &str) -> Result<bool, LockedError> {
        let dir = self.real_dir(Some(vault))?.ok_or(LockedError::NoVault)?;
        Ok(fs::symlink_metadata(dir.join(hidden)).is_ok())
    }

    /// Removes a live note for good, after "Remove lock" wrote it back: only the file with `hash`,
    /// and only once `written` has confirmed the plaintext, both under the vault's lock. The file
    /// gets the name `hidden` first and its bytes are checked there, so what another program wrote
    /// in between goes back instead of being lost. Can be run again after a crash.
    pub(super) fn remove_live<E: From<LockedError>>(
        &self,
        vault: &VaultId,
        id: &str,
        hash: &str,
        hidden: &str,
        written: impl FnOnce() -> Result<bool, E>,
    ) -> Result<Gone, E> {
        self.locked(vault, None, |dir| {
            let path = note_file(dir, id);
            let aside = dir.join(hidden);
            let there = |path: &Path| fs::symlink_metadata(path).is_ok();
            let io = |what| LockedError::io(what);
            if !written()? {
                if there(&aside) && !there(&path) {
                    fsio::rename_no_replace(&aside, &path).map_err(io("locked note"))?;
                }
                return Ok(Gone::Changed);
            }
            if !there(&aside) {
                if !there(&path) {
                    return Ok(Gone::Removed);
                }
                step("sealed-hide", &path)?;
                match fsio::rename_no_replace(&path, &aside) {
                    Ok(()) => {}
                    Err(_) => return Ok(Gone::NotYet),
                }
            }
            step("sealed-check", &aside)?;
            let gone = fsio::delete_checked(&aside, MAX_FILE_LEN, |bytes| {
                if content_version(bytes) != hash {
                    return Ok(false);
                }
                io_step("sealed-delete", &aside).map(|()| true)
            });
            Ok(match gone {
                Ok(true) => Gone::Removed,
                Ok(false) => {
                    fsio::rename_no_replace(&aside, &path).map_err(io("locked note"))?;
                    Gone::Changed
                }
                Err(_) => Gone::NotYet,
            })
        })
    }

    /// Saves the editor's text over the note it was typed into. A text that is the note's own
    /// writes nothing.
    pub fn save(
        &self,
        ring: &KeyRing,
        note: &LockedNote,
        text: &str,
        names: CopyNames<'_>,
    ) -> Result<Saved, LockedError> {
        if note.plain.body.as_str() == text {
            return Ok(Saved::Saved {
                version: note.version.clone(),
            });
        }
        self.write(&SealedDraft::seal(ring, note, text, names)?)
    }

    /// Writes a sealed text; needs no key and may be tried again after any error. Over the note
    /// while its file is the one the text was made from and no older state, else beside it.
    pub fn write(&self, draft: &SealedDraft) -> Result<Saved, LockedError> {
        let (vault, id) = (&draft.vault, draft.id.as_str());
        let base = SeenNote {
            rev: draft.base_rev,
            hash: draft.expected.clone(),
        };
        let version = draft.version();
        let (saved, old) = self.locked(vault, Some(&draft.key), |dir| {
            let path = note_file(dir, id);
            let current = match read_file(&path) {
                Ok(current) => current,
                // What stands there is no note file: it stays, the text goes beside it.
                Err(LockedError::Unreadable) => None,
                Err(error) => return Err(error),
            };
            let found = current.as_deref().map(content_version);
            let done = Saved::Saved {
                version: version.clone(),
            };
            if found.as_ref() == Some(&version) {
                // An earlier try got this far.
                return Ok((done, None));
            }
            if found.as_ref() == Some(&draft.expected)
                && self.seen().freshness(vault, id, &base) == Freshness::Current
            {
                step("over-write", &path)?;
                fsio::write_atomic(&path, draft.over.as_bytes())
                    .map_err(LockedError::io("locked note"))?;
                return Ok((done, current));
            }
            let copy = note_file(dir, &draft.copy_id);
            match write_new(&copy, draft.copy.as_bytes(), "locked note") {
                Ok(()) => {}
                // An earlier try got this far; anything else under the name is not this text.
                Err(LockedError::Exists)
                    if read_file(&copy).ok().flatten().as_deref()
                        == Some(draft.copy.as_bytes()) => {}
                Err(error) => return Err(error),
            }
            Ok((
                Saved::SavedAsCopy {
                    id: draft.copy_id.clone(),
                    version: content_version(draft.copy.as_bytes()),
                },
                None,
            ))
        })?;
        match &saved {
            Saved::Saved { version } => {
                let hash = version.clone();
                let rev = draft.rev;
                self.remember(vault, vec![(id.to_owned(), SeenNote { rev, hash })]);
            }
            Saved::SavedAsCopy { id, version } => {
                let hash = version.clone();
                self.remember(vault, vec![(id.clone(), SeenNote { rev: 1, hash })]);
            }
        }
        if let Some(old) = old {
            self.kept_before_save(draft, &old);
        }
        Ok(saved)
    }

    /// Changes title, color or origin, only over the version the caller read. Returns the
    /// version now; a change that changes nothing writes nothing.
    pub fn update_meta(
        &self,
        keys: &dyn RingAccess,
        note: &LockedNote,
        change: impl FnOnce(&mut LockedMeta),
    ) -> Result<String, LockedError> {
        let mut next = note.plain.clone();
        change(&mut next.meta);
        next.meta.title = checked_title(&next.meta.title)?;
        if next == note.plain {
            return Ok(note.version.clone());
        }
        next.meta.touch(now_ms());
        self.rewrite(keys, note, next, false)
    }

    /// Writes `next` over `note` while its file is still the one read. `accepted`: the person
    /// took an older or conflicting state, which nothing else may overwrite.
    fn rewrite(
        &self,
        keys: &dyn RingAccess,
        note: &LockedNote,
        mut next: LockedPlain,
        accepted: bool,
    ) -> Result<String, LockedError> {
        let (vault, id) = (&note.vault, note.id.as_str());
        let key = with_ring(keys, |ring| writing_print(vault, ring))?;
        let version = self.locked(vault, Some(&key), |dir| {
            let path = note_file(dir, id);
            let same = match read_file(&path) {
                Ok(Some(bytes)) => content_version(&bytes) == note.version,
                Ok(None) => return Err(LockedError::UnknownNote),
                Err(error) => return Err(error),
            };
            let seen = self.seen();
            let base = seen_note(&note.plain, &note.version);
            if !same || (!accepted && seen.freshness(vault, id, &base) != Freshness::Current) {
                return Err(LockedError::Changed);
            }
            next.meta.rev = base.rev.max(seen.rev(vault, id)).saturating_add(1);
            let sealed = with_ring(keys, |ring| seal(ring, vault, id, &next))??;
            fsio::write_atomic(&path, sealed.as_bytes()).map_err(LockedError::io("locked note"))?;
            Ok(content_version(sealed.as_bytes()))
        })?;
        self.remember(vault, vec![(id.to_owned(), seen_note(&next, &version))]);
        Ok(version)
    }

    /// The replaced file as an earlier version. A failure never fails the save.
    fn kept_before_save(&self, draft: &SealedDraft, old: &[u8]) {
        let Some(history) = &self.history else {
            return;
        };
        if let Err(error) = history.before_sealed_save(
            &scope_of(&draft.vault),
            &draft.id,
            old,
            draft.blank,
            draft.cut,
            now_ms(),
        ) {
            eprintln!("hangar-note: no earlier version of a locked note was kept: {error}");
        }
    }

    // ----- Earlier versions ----------------------------------------------------------------

    /// The earlier versions of a note that open, the newest first, each beside what it says:
    /// `row` makes of it what the caller shows, with the ring lent.
    pub(super) fn versions<T>(
        &self,
        keys: &dyn RingAccess,
        vault: &VaultId,
        id: &str,
        untitled: &str,
        mut row: impl FnMut(VersionId, &[u8], &LockedPlain) -> T,
    ) -> Result<Vec<T>, LockedError> {
        let id = check_id(id)?;
        let mut files = Vec::new();
        if let Some(history) = &self.history {
            history
                .sealed(&scope_of(vault), &id, |version, bytes| {
                    files.push((version, bytes.to_vec()));
                })
                .map_err(history_error)?;
        }
        let mut rows = Vec::new();
        for (version, bytes) in files {
            // One at a time: locking never waits for a whole list.
            let made = with_ring(keys, |ring| {
                open(ring, vault, &id, &bytes, untitled)
                    .ok()
                    .map(|plain| row(version, &bytes, &plain))
            })?;
            rows.extend(made);
        }
        Ok(rows)
    }

    /// One earlier version.
    pub(super) fn version(
        &self,
        keys: &dyn RingAccess,
        vault: &VaultId,
        id: &str,
        version: &str,
        untitled: &str,
    ) -> Result<LockedPlain, LockedError> {
        let id = check_id(id)?;
        let history = self.history.as_ref().ok_or(LockedError::UnknownNote)?;
        let bytes = history
            .read_sealed(&scope_of(vault), &id, version)
            .map_err(history_error)?;
        with_ring(keys, |ring| open(ring, vault, &id, &bytes, untitled))?
    }

    /// Keeps the note's file as it is now as an earlier version, before another one takes its
    /// place. `false` with keeping switched off: then nothing may take its place.
    pub(super) fn keep_version(&self, vault: &VaultId, id: &str) -> Result<bool, LockedError> {
        let Some(history) = &self.history else {
            return Ok(false);
        };
        let file = self.fetch(vault, id)?;
        let kind = VersionKind::Restore;
        match history.keep_sealed(&scope_of(vault), &file.id, &file.bytes, kind, now_ms()) {
            Ok(_) => Ok(true),
            Err(HistoryError::Off) => Ok(false),
            Err(error) => Err(history_error(error)),
        }
    }

    // ----- Trash ---------------------------------------------------------------------------

    /// Moves the note into the vault's trash, sealed again as a deleted one, only while its file
    /// holds the version read. The move comes first: what another program wrote in between moves
    /// back instead of being lost.
    pub fn delete(&self, keys: &dyn RingAccess, note: &LockedNote) -> Result<(), LockedError> {
        let (vault, id) = (&note.vault, note.id.as_str());
        let mut next = note.plain.clone();
        next.meta.state = NoteState::Trash;
        let key = with_ring(keys, |ring| writing_print(vault, ring))?;
        let version = self.locked(vault, Some(&key), |dir| {
            let from = note_file(dir, id);
            let bytes = read_file(&from)?.ok_or(LockedError::UnknownNote)?;
            if content_version(&bytes) != note.version {
                return Err(LockedError::Changed);
            }
            let rev = next.meta.rev.max(self.seen().rev(vault, id));
            next.meta.rev = rev.saturating_add(1);
            let sealed = with_ring(keys, |ring| seal(ring, vault, id, &next))??;
            let trash = dir.join(TRASH_DIR);
            Self::make_dir(&trash)?;
            let to = trash.join(format!("{}-{id}{NOTE_EXTENSION}", now_ms()));
            step("delete-move", &from)?;
            fsio::rename_no_replace(&from, &to).map_err(LockedError::io("trash"))?;
            let moved = read_file(&to)?;
            if moved.as_deref().map(content_version).as_ref() != Some(&note.version) {
                fsio::rename_no_replace(&to, &from).map_err(LockedError::io("trash"))?;
                return Err(LockedError::Changed);
            }
            if let Err(error) = fsio::write_atomic(&to, sealed.as_bytes()) {
                // Undone; if that fails too, the trash shows the note as moved there.
                let _ = fsio::rename_no_replace(&to, &from);
                return Err(LockedError::io("trash")(error));
            }
            Ok(content_version(sealed.as_bytes()))
        })?;
        self.remember(vault, vec![(id.to_owned(), seen_note(&next, &version))]);
        Ok(())
    }

    /// Removes a note for good that is still as [`Self::create`] made it, without a text; `false`,
    /// and nothing happened, for any other. Looked at and removed under the vault's lock: a text
    /// another computer wrote into it meanwhile stays.
    pub(super) fn discard_blank(
        &self,
        keys: &dyn RingAccess,
        vault: &VaultId,
        id: &str,
    ) -> Result<bool, LockedError> {
        let id = check_id(id)?;
        let key = with_ring(keys, |ring| writing_print(vault, ring))?;
        self.locked(vault, Some(&key), |dir| {
            if super::moves::is_moving(&self.data_dir, vault, &id)? {
                return Err(LockedError::Moving);
            }
            let path = note_file(dir, &id);
            let bytes = read_file(&path)?.ok_or(LockedError::UnknownNote)?;
            let plain = with_ring(keys, |ring| open(ring, vault, &id, &bytes, ""))??;
            let version = content_version(&bytes);
            let seen = seen_note(&plain, &version);
            if plain.meta.rev != 1
                || !plain.body.is_empty()
                || self.seen().freshness(vault, &id, &seen) != Freshness::Current
            {
                return Ok(false);
            }
            step("discard", &path)?;
            // The programs of a sync do not ask for the lock: only these very bytes go.
            fsio::delete_checked(&path, MAX_FILE_LEN, |now| {
                Ok(content_version(now) == version)
            })
            .map_err(LockedError::io("locked note"))
        })
    }

    /// The deleted notes that open, the last deleted first.
    pub fn list_trash(
        &self,
        ring: &KeyRing,
        vault: &VaultId,
        untitled: &str,
    ) -> Result<Vec<TrashRow>, LockedError> {
        let mut files = self.trash_files(vault)?;
        files.gate.check(vault, ring)?;
        let mut rows = Vec::new();
        while let Some(batch) = files.next_batch() {
            TrashRow::add(&mut rows, &files, ring, batch, untitled)?;
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.deleted_at));
        Ok(rows)
    }

    /// Back into the list, under a new id if a note took the old one meanwhile. Returns the id.
    pub fn restore(
        &self,
        keys: &dyn RingAccess,
        vault: &VaultId,
        id: &str,
        untitled: &str,
    ) -> Result<String, LockedError> {
        let id = check_id(id)?;
        let key = with_ring(keys, |ring| writing_print(vault, ring))?;
        let (id, seen) = self.locked(vault, Some(&key), |dir| {
            let from = trash_files(&dir.join(TRASH_DIR))
                .remove(&id)
                .and_then(|files| files.into_iter().next())
                .map(|(_, path)| path)
                .ok_or(LockedError::UnknownNote)?;
            let bytes = read_file(&from)?.ok_or(LockedError::UnknownNote)?;
            let mut plain = with_ring(keys, |ring| open(ring, vault, &id, &bytes, untitled))??;
            plain.meta.state = NoteState::Live;
            let known = self.seen().rev(vault, &id);
            plain.meta.rev = plain.meta.rev.max(known).saturating_add(1);
            let mut id = id;
            loop {
                let sealed = with_ring(keys, |ring| seal(ring, vault, &id, &plain))??;
                match write_new(&note_file(dir, &id), sealed.as_bytes(), "locked note") {
                    Ok(()) => {
                        // The note is back. Left behind, this is a second deleted copy.
                        if let Err(error) = step("restore-clean", &from)
                            .and_then(|()| fs::remove_file(&from).map_err(LockedError::io("trash")))
                        {
                            eprintln!("hangar-note: a restored note stays in the trash: {error}");
                        }
                        let version = content_version(sealed.as_bytes());
                        return Ok((id, seen_note(&plain, &version)));
                    }
                    Err(LockedError::Exists) => id = uuid::Uuid::new_v4().to_string(),
                    Err(error) => return Err(error),
                }
            }
        })?;
        self.remember(vault, vec![(id.clone(), seen)]);
        Ok(id)
    }

    /// Removes a deleted note for good, with its earlier versions unless a note has its id. Refused
    /// while a move is open for it.
    pub fn purge(&self, vault: &VaultId, id: &str) -> Result<(), LockedError> {
        let id = check_id(id)?;
        let alone = self.locked(vault, None, |dir| {
            // Under the vault's lock: a journal is there before its sealed file.
            if super::moves::is_moving(&self.data_dir, vault, &id)? {
                return Err(LockedError::Moving);
            }
            let files = trash_files(&dir.join(TRASH_DIR))
                .remove(&id)
                .ok_or(LockedError::UnknownNote)?;
            for (_, path) in files {
                fs::remove_file(&path).map_err(LockedError::io("trash"))?;
            }
            Ok(fs::symlink_metadata(note_file(dir, &id)).is_err())
        })?;
        if let Some(history) = self.history.as_ref().filter(|_| alone) {
            if let Err(error) = history.forget(&scope_of(vault), &id) {
                eprintln!("hangar-note: earlier versions of a locked note stay: {error}");
            }
        }
        Ok(())
    }

    // ----- Rescue --------------------------------------------------------------------------

    /// Writes a sealed text, and if that fails for whatever reason, puts its second note into
    /// the data folder. After an error the text is only in `draft`: keep it and try again.
    pub fn keep(&self, draft: &SealedDraft) -> Result<Kept, LockedError> {
        match self.write(draft) {
            Ok(saved) => return Ok(Kept::Saved(saved)),
            Err(error) => eprintln!("hangar-note: a locked note could not be saved: {error}"),
        }
        let dir = self.rescue_root.join(draft.vault.to_hex());
        fsio::create_private_dir(&dir).map_err(LockedError::io("rescue folder"))?;
        let path = dir.join(format!("{}-{}{NOTE_EXTENSION}", now_ms(), draft.copy_id));
        fsio::write_atomic_new(&path, draft.copy.as_bytes())
            .map_err(LockedError::io("rescue file"))?;
        Ok(Kept::Rescued)
    }

    /// Whether rescued text waits for the next unlock; needs no key.
    pub fn has_rescued(&self, vault: &VaultId) -> bool {
        !trash_files(&self.rescue_root.join(vault.to_hex())).is_empty()
    }

    /// Brings rescued texts back as notes beside the ones they were typed into; one its note
    /// holds by now is only removed. A file goes only after its text was read back from the
    /// vault; one that does not open stays. Returns the ids of the new notes.
    pub fn recover(
        &self,
        keys: &dyn RingAccess,
        vault: &VaultId,
        untitled: &str,
    ) -> Result<Vec<String>, LockedError> {
        let rescue = self.rescue_root.join(vault.to_hex());
        if fsio::is_regular_dir(&rescue) {
            crate::notes::sweep_temps_in(&rescue, SystemTime::now());
        }
        let mut made = Vec::new();
        for (id, files) in trash_files(&rescue) {
            for (_, path) in files {
                let Ok(Some(bytes)) = read_file(&path) else {
                    continue;
                };
                let opened = with_ring(keys, |ring| open(ring, vault, &id, &bytes, untitled))?;
                let Ok(plain) = opened else {
                    eprintln!("hangar-note: a rescued locked note does not open and stays");
                    continue;
                };
                let stored = plain.meta.copy_of.as_deref().is_some_and(|source| {
                    self.read_lent(keys, vault, source, untitled)
                        .is_ok_and(|note| note.plain.body == plain.body)
                });
                if !stored {
                    if let Some((id, seen)) = self.adopt(keys, vault, &id, &plain, untitled)? {
                        self.remember(vault, vec![(id.clone(), seen)]);
                        made.push(id);
                    }
                }
                fs::remove_file(&path).map_err(LockedError::io("rescue file"))?;
            }
        }
        Ok(made)
    }

    /// Puts a rescued text into the vault and reads it back; `None` if an earlier try did, else
    /// the note's id and state. Another file under its name is no proof of that: the text then
    /// goes under a new id.
    fn adopt(
        &self,
        keys: &dyn RingAccess,
        vault: &VaultId,
        id: &str,
        plain: &LockedPlain,
        untitled: &str,
    ) -> Result<Option<(String, SeenNote)>, LockedError> {
        let key = with_ring(keys, |ring| writing_print(vault, ring))?;
        self.locked(vault, Some(&key), |dir| {
            // Locked meanwhile is "not known", never "not there": the text would come twice.
            let holds = |path: &Path| -> Result<bool, LockedError> {
                let Some(bytes) = read_file(path).ok().flatten() else {
                    return Ok(false);
                };
                let opened = with_ring(keys, |ring| open(ring, vault, id, &bytes, untitled))?;
                Ok(opened.is_ok_and(|found| found.body == plain.body))
            };
            let deleted = trash_files(&dir.join(TRASH_DIR)).remove(id);
            let path = note_file(dir, id);
            for (_, path) in deleted.iter().flatten() {
                if holds(path)? {
                    return Ok(None);
                }
            }
            if holds(&path)? {
                return Ok(None);
            }
            let mut next = plain.clone();
            let mut id = id.to_owned();
            if deleted.is_some() {
                id = uuid::Uuid::new_v4().to_string();
            }
            loop {
                next.meta.rev = self.seen().rev(vault, &id).saturating_add(1);
                let sealed = with_ring(keys, |ring| seal(ring, vault, &id, &next))??;
                let path = note_file(dir, &id);
                match write_new(&path, sealed.as_bytes(), "locked note") {
                    Ok(()) => {}
                    Err(LockedError::Exists) => {
                        id = uuid::Uuid::new_v4().to_string();
                        continue;
                    }
                    Err(error) => return Err(error),
                }
                step("adopt-check", &path)?;
                if read_file(&path)?.as_deref() != Some(sealed.as_bytes()) {
                    return Err(LockedError::Unreadable);
                }
                let version = content_version(sealed.as_bytes());
                return Ok(Some((id, seen_note(&next, &version))));
            }
        })
    }
}

fn history_error(error: HistoryError) -> LockedError {
    match error {
        HistoryError::Unknown | HistoryError::InvalidId => LockedError::UnknownNote,
        other => LockedError::io("earlier version")(io::Error::other(other)),
    }
}

fn check_id(id: &str) -> Result<String, LockedError> {
    crate::vault::format::check_id(id).map_err(|_| LockedError::InvalidId)
}

/// Whether a note, a deleted note or anything else has the id.
fn taken(dir: &Path, id: &str) -> bool {
    fs::symlink_metadata(note_file(dir, id)).is_ok()
        || trash_files(&dir.join(TRASH_DIR)).contains_key(id)
}

fn note_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}{NOTE_EXTENSION}"))
}

/// The ids of the note files in `dir`, sorted, at most [`MAX_NOTES`].
fn note_ids(dir: &Path) -> Result<Vec<String>, LockedError> {
    let mut ids: Vec<String> = fs::read_dir(dir)
        .map_err(LockedError::io("locked notes folder"))?
        .take(MAX_DIR_ENTRIES)
        .flatten()
        .filter_map(|entry| Some(note_id_of(entry.file_name().to_str()?)?.to_owned()))
        .collect();
    ids.sort();
    ids.truncate(MAX_NOTES);
    Ok(ids)
}

/// Files named `<time>-<note id>.note` in a trash or rescue folder: per note, the newest first.
/// A missing folder, or a link in its place, has none.
fn trash_files(dir: &Path) -> BTreeMap<String, Vec<(u64, PathBuf)>> {
    let mut found: BTreeMap<String, Vec<(u64, PathBuf)>> = BTreeMap::new();
    if !fsio::is_regular_dir(dir) {
        return found;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.take(MAX_DIR_ENTRIES).flatten() {
        let name = entry.file_name();
        let Some((stamp, rest)) = name.to_str().and_then(|name| name.split_once('-')) else {
            continue;
        };
        if let (Ok(stamp), Some(id)) = (stamp.parse(), note_id_of(rest)) {
            found
                .entry(id.to_owned())
                .or_default()
                .push((stamp, entry.path()));
        }
    }
    for files in found.values_mut() {
        files.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    }
    found
}

/// A regular file of at most [`MAX_FILE_LEN`]; `None` when it is missing, an error for a link, a
/// folder or a larger file.
fn read_file(path: &Path) -> Result<Option<Vec<u8>>, LockedError> {
    touches_disk();
    match fsio::read_capped(path, MAX_FILE_LEN) {
        Ok(Some(bytes)) => Ok(Some(bytes)),
        Ok(None) => Err(LockedError::Unreadable),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        // What stands under the name is no plain file. Windows refuses to open a folder with
        // "access denied", so the path is asked rather than the error.
        Err(_)
            if fs::symlink_metadata(path)
                .is_ok_and(|meta| !meta.is_file() || fsio::is_link_meta(&meta)) =>
        {
            Err(LockedError::Unreadable)
        }
        Err(error) => Err(LockedError::io("locked note")(error)),
    }
}

fn write_new(path: &Path, bytes: &[u8], what: &'static str) -> Result<(), LockedError> {
    fsio::write_atomic_new(path, bytes).map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => LockedError::Exists,
        _ => LockedError::io(what)(error),
    })
}

pub(super) fn seal(
    ring: &KeyRing,
    vault: &VaultId,
    id: &str,
    plain: &LockedPlain,
) -> Result<String, LockedError> {
    let bytes = format::encode(plain)?;
    // The nonce is random; never pass another source here.
    crypto::seal_note(ring, vault, id, &bytes, &mut OsEntropy).map_err(|error| match error {
        NotesCryptoError::TooLarge => LockedError::TooLarge,
        other => LockedError::Crypto(other),
    })
}

/// A newer format can be named; everything else (another key, another note or vault, a changed
/// byte) is one answer.
pub(super) fn open(
    ring: &KeyRing,
    vault: &VaultId,
    id: &str,
    bytes: &[u8],
    untitled: &str,
) -> Result<LockedPlain, LockedError> {
    let plain = crypto::open_note(ring, vault, id, bytes).map_err(|error| match error {
        NotesCryptoError::NewerFormat(_) => LockedError::NewerFormat,
        _ => LockedError::Unreadable,
    })?;
    format::decode(&plain, untitled)
}

/// Whether a code slot is of a later format; its version is read before any code is tried.
fn slot_is_newer(code_slot: &str, vault: &VaultId) -> bool {
    crypto::NotesRecoveryCode::generate(&mut OsEntropy).is_ok_and(|any| {
        matches!(
            crypto::open_code_slot(code_slot, vault, &any),
            Err(NotesCryptoError::NewerFormat(_))
        )
    })
}

fn seen_note(plain: &LockedPlain, version: &str) -> SeenNote {
    SeenNote {
        rev: plain.meta.rev,
        hash: version.to_owned(),
    }
}
