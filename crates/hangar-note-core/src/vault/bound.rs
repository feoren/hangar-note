//! Which vaults the person confirmed for a repository (ADR 0021, "The vault of a repository").
//!
//! `vault.json` is an ordinary file of the repository: whoever can push may put another vault's
//! file there. The keys of every vault this person ever opened lie in one keychain, so the key
//! alone says nothing about which vault belongs to which repository; a foreign vault whose key
//! is held here would open silently and take the project's notes under a key other people hold.
//! So Hangar Note remembers per repository which vault ids the person confirmed: by turning the
//! notes on, by entering the right recovery code, or by an explicit yes. The first vault ever
//! seen in a repository is taken over without a question (trust on first use: notes from before
//! this record, a new clone, a moved folder), but only when it opens every note that lies beside
//! it: a vault swapped in before the first record leaves the project's notes unreadable. Any
//! other one is [`SharedStatus::Changed`] and neither opened nor written, and a conflict about
//! `vault.json` is settled only between confirmed ones.
//!
//! The record lies in this app's own data (`shared/repositories/<hash>.json`), one per git common
//! dir, so every worktree of a clone shares it. It holds vault ids only, no path. A record that
//! cannot be read confirms nothing and is never "the first vault"; an explicit yes writes it anew.
//!
//! [`SharedStatus::Changed`]: super::SharedStatus::Changed

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hangar_team_crypto::notes::{self as crypto, KeyRing, VaultId};
use sha2::{Digest, Sha256};

use super::conflict::header_key;
use super::format::Vault;
use super::git;
use super::store::{read_file, Keys, Open, Project, TeamKeys, LOCK_RETRY, MAX_SCAN_BYTES};
use super::{SharedNotes, VaultError};
use crate::fsio;
use crate::to_hangar::team::TeamError;

/// Below `shared/` of the data folder; no vault id is spelled like this, so no vault's own folder
/// (its trash, its records) is ever this one.
pub(super) const REPOSITORIES_DIR: &str = "repositories";
const VERSION: u64 = 1;
/// Confirmed vaults one repository keeps at most; the oldest goes first.
const MAX_CONFIRMED: usize = 64;
const MAX_BYTES: usize = 64 * 1024;
const LOCK_WAIT: Duration = Duration::from_secs(2);
const WHAT: &str = "repository record";

/// What the record of one repository says.
#[derive(Debug, PartialEq, Eq)]
enum Record {
    /// No vault was seen in this repository yet.
    Missing,
    /// Oldest first.
    Confirmed(Vec<VaultId>),
    /// Damaged, of a newer version, no regular file or not readable: confirms nothing.
    Unusable,
}

fn parse(bytes: &[u8]) -> Record {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_slice(bytes) else {
        return Record::Unusable;
    };
    if map.get("version").and_then(serde_json::Value::as_u64) != Some(VERSION) {
        return Record::Unusable;
    }
    let ids: Option<Vec<VaultId>> = map
        .get("vaults")
        .and_then(serde_json::Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .map(|item| item.as_str().and_then(VaultId::from_hex))
                .collect()
        });
    match ids {
        // This app never writes an empty list; as "no vault yet" it would trust the next one.
        Some(ids) if !ids.is_empty() && ids.len() <= MAX_CONFIRMED => Record::Confirmed(ids),
        _ => Record::Unusable,
    }
}

impl SharedNotes {
    fn bound_path(&self, project: &Project) -> PathBuf {
        let digest = Sha256::digest(git::path_key(&project.common).as_bytes());
        let name: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        self.trash_root
            .join(REPOSITORIES_DIR)
            .join(format!("{name}.json"))
    }

    fn bound_record(&self, project: &Project) -> Record {
        match fsio::read_capped(&self.bound_path(project), MAX_BYTES) {
            Ok(Some(bytes)) => parse(&bytes),
            Ok(None) => Record::Unusable,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Record::Missing,
            Err(_) => Record::Unusable,
        }
    }

    /// Whether `vault` is confirmed for the repository of `project`. Records nothing: for what
    /// must not decide anything (the search, the overview, a conflict).
    pub(super) fn is_confirmed(&self, project: &Project, vault: &VaultId) -> bool {
        matches!(self.bound_record(project), Record::Confirmed(ids) if ids.contains(vault))
    }

    /// Whether nothing is recorded yet, so that the notes decide about a vault
    /// ([`Self::require_confirmed`]).
    pub(super) fn is_first(&self, project: &Project) -> bool {
        self.bound_record(project) == Record::Missing
    }

    /// Holds `vault` against the record of the repository: the first one ever seen is taken over
    /// if it opens the notes lying there, any other than a confirmed one is
    /// [`VaultError::Unconfirmed`]. A record that cannot be written is an error, so nothing goes on
    /// without one. A first vault whose notes cannot be judged now, because this computer lacks the
    /// key ([`VaultError::Locked`]) or Hangar does not answer ([`VaultError::Hangar`]), is neither
    /// recorded nor opened. `cached_only`: the keychain is not read (`open_cached`).
    pub(super) fn require_confirmed(
        &self,
        folder: &Path,
        project: &Project,
        vault: &Vault,
        cached_only: bool,
    ) -> Result<(), VaultError> {
        match self.bound_record(project) {
            Record::Confirmed(ids) if ids.contains(&vault.vault) => return Ok(()),
            Record::Confirmed(_) | Record::Unusable => return Err(VaultError::Unconfirmed),
            Record::Missing => {}
        }
        if !self.opens_every_note(folder, project, vault, cached_only)? {
            return Err(VaultError::Unconfirmed);
        }
        let vault = &vault.vault;
        // Under the lock: two windows see the first vault at once, or another run just wrote it.
        self.change_bound(project, |record| match record {
            Record::Missing => Ok(Some(vec![*vault])),
            Record::Confirmed(ids) if ids.contains(vault) => Ok(None),
            Record::Confirmed(_) | Record::Unusable => Err(VaultError::Unconfirmed),
        })
    }

    /// Whether `vault` opens every note file of the project. One that does not, be it of another
    /// vault or damaged, is enough to ask: the yes costs the rightful owner one click, once.
    fn opens_every_note(
        &self,
        folder: &Path,
        project: &Project,
        vault: &Vault,
        cached_only: bool,
    ) -> Result<bool, VaultError> {
        let files = Self::note_files(&project.dir)?;
        if files.is_empty() {
            return Ok(true);
        }
        if vault.is_team() {
            return self.team_opens(folder, project, vault);
        }
        if self.team_marked(&vault.vault)? {
            return Err(VaultError::Downgraded);
        }
        let ring = |vault: &VaultId| {
            if cached_only {
                self.cached_ring(vault)
            } else {
                self.ring(vault)
            }
        };
        let own = ring(&vault.vault).ok_or(VaultError::Locked)?;
        // Notes still sealed for a vault this one absorbed here count as its own (`conflict.rs`).
        let mut rings: Vec<(VaultId, KeyRing)> = vec![(vault.vault, own)];
        for lost in self.absorbed(&vault.vault) {
            if !self.team_marked(&lost)? {
                rings.extend(ring(&lost).map(|ring| (lost, ring)));
            }
        }
        // The headers of all notes first: another vault's notes show there, before any is opened.
        let mut own = Vec::with_capacity(files.len());
        for (id, path) in &files {
            let Some(key) = header_key(path) else {
                // Gone meanwhile, or no note this version can read.
                if path.exists() {
                    return Ok(false);
                }
                continue;
            };
            let Some(ring) = rings.iter().find(|(_, ring)| ring.get(key).is_some()) else {
                return Ok(false);
            };
            own.push((id, path, ring));
        }
        let mut budget = MAX_SCAN_BYTES;
        for (id, path, (vault, ring)) in own {
            // Beyond what one scan reads, the key a note names must do.
            let len = std::fs::metadata(path).map_or(0, |meta| meta.len());
            let Some(rest) = budget.checked_sub(len) else {
                continue;
            };
            budget = rest;
            match read_file(path) {
                Ok(None) => {}
                Ok(Some(bytes)) if crypto::open_note(ring, vault, id, &bytes).is_ok() => {}
                Ok(Some(_)) | Err(VaultError::Unreadable) => return Ok(false),
                Err(error) => return Err(error),
            }
        }
        Ok(true)
    }

    /// [`Self::opens_every_note`] of a team vault, through Hangar: the scan every list makes,
    /// whose verdicts stay in the cache, so Hangar opens each note once. Records nothing.
    fn team_opens(
        &self,
        folder: &Path,
        project: &Project,
        vault: &Vault,
    ) -> Result<bool, VaultError> {
        let open = Open {
            vault: vault.clone(),
            keys: Keys::Team(TeamKeys {
                client: self.team.clone().ok_or(TeamError::NotRunning)?,
                folder: folder.to_path_buf(),
                record: None,
            }),
            project: project.clone(),
            untitled: self.untitled(),
        };
        Ok(self.scan(&open)?.1 == 0)
    }

    /// The person said yes to `vault` in place of what was there before: it alone counts from now
    /// on. A yes given for other notes never lets the earlier ones open again, or be sealed anew,
    /// by themselves.
    pub(super) fn confirm_only(
        &self,
        project: &Project,
        vault: &VaultId,
    ) -> Result<(), VaultError> {
        self.change_bound(project, |record| {
            let same = matches!(record, Record::Confirmed(ids) if ids == [*vault]);
            Ok((!same).then(|| vec![*vault]))
        })
    }

    /// The person turned the notes on here or entered the vault's code: `vault` counts as this
    /// repository's from now on. The ones confirmed before stay: two computers that both turned
    /// the notes on need both for the conflict that follows.
    pub(super) fn confirm(&self, project: &Project, vault: &VaultId) -> Result<(), VaultError> {
        self.change_bound(project, |record| {
            let mut ids = match record {
                Record::Confirmed(ids) => ids,
                Record::Missing | Record::Unusable => Vec::new(),
            };
            if ids.last() == Some(vault) {
                return Ok(None);
            }
            ids.retain(|id| id != vault);
            ids.push(*vault);
            let extra = ids.len().saturating_sub(MAX_CONFIRMED);
            ids.drain(..extra);
            Ok(Some(ids))
        })
    }

    /// Read, modify, write under the record's own lock (as every file of this app's data).
    fn change_bound(
        &self,
        project: &Project,
        change: impl FnOnce(Record) -> Result<Option<Vec<VaultId>>, VaultError>,
    ) -> Result<(), VaultError> {
        let path = self.bound_path(project);
        if let Some(dir) = path.parent() {
            fsio::create_private_dir(dir).map_err(VaultError::io(WHAT))?;
        }
        let _held = fsio::take_lock(&fsio::lock_path_beside(&path), LOCK_WAIT, LOCK_RETRY)
            .map_err(|error| {
                if error.kind() == io::ErrorKind::TimedOut {
                    VaultError::Busy
                } else {
                    VaultError::io(WHAT)(error)
                }
            })?;
        let Some(ids) = change(self.bound_record(project))? else {
            return Ok(());
        };
        let hex: Vec<String> = ids.iter().map(VaultId::to_hex).collect();
        let text = serde_json::json!({ "version": VERSION, "vaults": hex });
        let mut bytes = serde_json::to_vec_pretty(&text).map_err(|_| VaultError::Damaged)?;
        bytes.push(b'\n');
        fsio::write_atomic(&path, &bytes).map_err(VaultError::io(WHAT))
    }

    /// The record's path, for tests that damage it.
    #[cfg(test)]
    pub(super) fn bound_path_for_test(&self, folder: &std::path::Path) -> PathBuf {
        self.bound_path(&self.project(folder).expect("a repository"))
    }
}
