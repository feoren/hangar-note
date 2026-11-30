//! The parts of a team vault that differ from a solo vault (ADR 0022): its notes open and seal
//! through Hangar's team routes (`to_hangar::team`), never with a ring of this process. Hangar
//! Note still reads and writes every `.note` file itself, under `hangar-notes.lock` with the
//! version check of contract "shared-vault 1"; a seal always happens before the lock is taken.
//!
//! - Opening goes in batches of at most 64 files and 2 MiB (`team/open`), each with Hangar's
//!   verdict: the old-key mark and whether the bytes are in the seen ledger.
//! - Every write of the person is a `write` seal (`by` sent empty, set by Hangar); a trashed note
//!   whose id is taken again comes back by a `restore` seal; a conflict's copy by a `copy` seal;
//!   only a known note under an old key is moved to the newest key without an edit (`reseal`),
//!   a few per status and never more than
//!   [`MAX_RESEALS`](crate::to_hangar::team::MAX_RESEALS) a minute.
//! - A refusal by Hangar's save rule (`renewing`, `stale`) or `busy` writes nothing; the window
//!   keeps its text and saves again later. There is never a fallback to another key.

use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::sync::Arc;

use super::format::{check_id, decode_plain_marked, encode_plain, Plain, Vault};
use super::store::{note_file, read_file, require_notes_dir, write_file, Open, Scanned};
use super::{SharedNotes, TeamReason, VaultError};
use crate::fsio;
use crate::to_hangar::team::{
    EntryError, Opened as Answer, SaveRule, Seal, TeamClient, TeamCode, TeamError, TeamState,
};
use hangar_team_crypto::notes::MAX_FILE_LEN;

/// Re-encryptions one status makes at most, so a status after a key change stays quick.
pub(super) const RESEALS_PER_STATUS: usize = 8;
/// Entries of one `team/open` (Hangar's limit).
const BATCH_ENTRIES: usize = crate::to_hangar::team::MAX_OPEN_ENTRIES;

/// A note opened with its verdict. `Debug` shows nothing of the plaintext ([`Plain`]'s own).
#[derive(Debug)]
pub(super) struct Opened {
    pub plain: Plain,
    pub old_key: bool,
    pub seen: bool,
    /// The note's own title was refused: `plain` carries the caller's `untitled` instead.
    pub untitled: bool,
}

/// Opens note files, each with its own result in the order given: with the solo ring here, or in
/// batches through Hangar. A batch Hangar does not answer fails the whole call.
pub(super) fn open_many(
    open: &Open,
    files: &[(String, Vec<u8>)],
) -> Result<Vec<Result<Opened, VaultError>>, VaultError> {
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(id, bytes)| (id.as_str(), bytes.as_slice()))
        .collect();
    open_batch(open, &refs)
}

/// Opens the note files at `paths` (id, path) one call's worth at a time and hands each result to
/// `keep` with its id: a solo vault one file at a time, a team vault one `team/open` batch (64
/// files, 2 MiB). Bytes and plaintexts of a batch are dropped before the next is read, so a scan
/// never holds more than one call's files in memory. A file that is gone or cannot be read is
/// skipped (no result).
pub(super) fn open_paths(
    open: &Open,
    paths: &[(String, std::path::PathBuf)],
    mut keep: impl FnMut(&str, Result<Opened, VaultError>),
) -> Result<(), VaultError> {
    let (max_entries, max_bytes) = match open.team() {
        None => (1, usize::MAX),
        Some(_) => (BATCH_ENTRIES, MAX_FILE_LEN),
    };
    let mut batch: Vec<(String, Vec<u8>)> = Vec::new();
    let mut bytes = 0usize;
    let mut flush = |batch: &mut Vec<(String, Vec<u8>)>| -> Result<(), VaultError> {
        if batch.is_empty() {
            return Ok(());
        }
        for ((id, _), result) in batch.iter().zip(open_many(open, batch)?) {
            keep(id, result);
        }
        batch.clear();
        Ok(())
    };
    for (id, path) in paths {
        let Ok(Some(file)) = read_file(path) else {
            continue;
        };
        let full = batch.len() >= max_entries
            || bytes.saturating_add(file.len()) > max_bytes
            || batch.iter().any(|(held, _)| held == id);
        if full {
            flush(&mut batch)?;
            bytes = 0;
        }
        bytes = bytes.saturating_add(file.len());
        batch.push((id.clone(), file));
    }
    flush(&mut batch)
}

/// [`open_many`] over borrowed files.
pub(super) fn open_batch(
    open: &Open,
    files: &[(&str, &[u8])],
) -> Result<Vec<Result<Opened, VaultError>>, VaultError> {
    let Some(team) = open.team() else {
        return Ok(files
            .iter()
            .map(|(id, bytes)| {
                SharedNotes::decrypt_solo(open, id, bytes).map(|(plain, untitled)| Opened {
                    plain,
                    old_key: false,
                    seen: false,
                    untitled,
                })
            })
            .collect());
    };
    let mut results = Vec::with_capacity(files.len());
    let mut start = 0;
    while start < files.len() {
        // As many files as one call takes: 64 entries and 2 MiB of bytes, each id once.
        let mut end = start;
        let mut bytes = 0usize;
        let mut ids = HashSet::new();
        while end < files.len()
            && end - start < BATCH_ENTRIES
            && bytes + files[end].1.len() <= MAX_FILE_LEN
            && !ids.contains(files[end].0)
        {
            bytes += files[end].1.len();
            ids.insert(files[end].0);
            end += 1;
        }
        if end == start {
            // A single file above the limit never opens.
            results.push(Err(VaultError::Unreadable));
            start += 1;
            continue;
        }
        let answers = team
            .client
            .open(&team.folder, &open.vault.vault, &files[start..end])?;
        for answer in answers {
            results.push(match answer {
                Answer::Plain {
                    plain,
                    old_key,
                    seen,
                } => decode_plain_marked(&plain, &open.untitled).map(|(plain, untitled)| Opened {
                    plain,
                    old_key,
                    seen,
                    untitled,
                }),
                Answer::Failed(EntryError::NewerFormat) => Err(VaultError::NewerFormat),
                Answer::Failed(EntryError::Unreadable | EntryError::UnknownKey) => {
                    Err(VaultError::Unreadable)
                }
            });
        }
        start = end;
    }
    Ok(results)
}

/// The text of a sealed file Hangar answered (checked as a `.note` file by the client, so ASCII).
fn file_text(file: Vec<u8>) -> Result<String, VaultError> {
    String::from_utf8(file).map_err(|_| VaultError::Hangar(TeamError::Invalid))
}

/// A `write` seal of `plain` under `id`: the person's own write, `by` sent empty and set by
/// Hangar. Returns the file's text and that `by`.
pub(super) fn seal_write(
    open: &Open,
    id: &str,
    plain: &Plain,
) -> Result<(String, String), VaultError> {
    let team = open.team().ok_or(TeamError::NotRunning)?;
    let mut own = plain.clone();
    own.meta.by = String::new();
    let encoded = encode_plain(&own)?;
    let sealed = team.client.seal(
        &team.folder,
        &open.vault.vault,
        Seal::Write {
            note: id,
            plain: &encoded,
        },
    )?;
    Ok((file_text(sealed.file)?, sealed.by))
}

/// A `copy` seal: the other side of a conflict, `from` (its id and exact bytes), under the new id
/// `note`, titled `title`; Hangar keeps its times and sets `by`.
pub(super) fn seal_copy(
    open: &Open,
    note: &str,
    from: (&str, &[u8]),
    title: &str,
) -> Result<String, VaultError> {
    let team = open.team().ok_or(TeamError::NotRunning)?;
    let sealed = team.client.seal(
        &team.folder,
        &open.vault.vault,
        Seal::Copy { note, from, title },
    )?;
    file_text(sealed.file)
}

/// A trashed team note back into the folder: under its own id with its exact bytes while the
/// name is free (its mark stays, nothing is sealed), else under a new id by a `restore` seal made
/// outside the lock. Returns the id and the file written.
pub(super) fn restore(
    notes: &SharedNotes,
    open: &Open,
    id: &str,
    bytes: &[u8],
) -> Result<(String, Vec<u8>), VaultError> {
    let team = open.team().ok_or(TeamError::NotRunning)?;
    let back = notes.locked(&open.project, || {
        require_notes_dir(&open.project.root)?;
        match fsio::write_atomic_new(&note_file(&open.project.dir, id), bytes) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
            Err(error) => Err(VaultError::io("note file")(error)),
        }
    })?;
    if back {
        return Ok((id.to_owned(), bytes.to_vec()));
    }
    let fresh = uuid::Uuid::new_v4().to_string();
    let sealed = team.client.seal(
        &team.folder,
        &open.vault.vault,
        Seal::Restore {
            note: &fresh,
            from: (id, bytes),
        },
    )?;
    let file = file_text(sealed.file)?;
    notes.locked(&open.project, || {
        SharedNotes::write_new(open, &fresh, &file)
    })?;
    Ok((fresh, file.into_bytes()))
}

impl SharedNotes {
    /// Hangar's `team/status` for `folder` as the window named it, held against the vault this
    /// app read in `vault.json`: the client and Hangar's save rule while Hangar opens that very
    /// vault here, else the one line the area shows. Asking counts as interest in the team state
    /// (`TeamClient::status`).
    pub(super) fn team_gate(
        &self,
        folder: &Path,
        vault: &Vault,
    ) -> Result<(Arc<TeamClient>, SaveRule), TeamReason> {
        let client = self.team.clone().ok_or(TeamReason::HangarNotRunning)?;
        let answer = client
            .status(folder)
            .map_err(|error| TeamReason::of(&error))?;
        match answer.state {
            TeamState::Unlocked {
                vault: id, save, ..
            } if id == vault.vault => Ok((client, save)),
            TeamState::Locked { reason, vault: id } if id == vault.vault => {
                Err(TeamReason::locked(reason))
            }
            _ => Err(TeamReason::Changed),
        }
    }

    /// Moves known notes off an old key (Hangar's `reseal_known`, ADR 0036 "Old keys stay
    /// marked"): only notes Hangar marked `oldKey` whose bytes are in its seen ledger, never one
    /// in a conflict, at most [`RESEALS_PER_STATUS`] per call and the client's pace a minute. Each
    /// is sealed outside the lock and written in a hold of its own only while its file still holds
    /// the bytes that were sealed from. A refusal by the save rule or `busy` stops the round; a
    /// note Hangar no longer counts as old or known is left as it is. Returns how many moved.
    pub(super) fn reseal_known(
        &self,
        open: &Open,
        scanned: &[Scanned],
        left: &HashSet<String>,
    ) -> Result<usize, VaultError> {
        let Some(team) = open.team() else {
            return Ok(0);
        };
        let mut moved = 0;
        for note in scanned
            .iter()
            .filter(|note| note.old_key && note.seen && !left.contains(&note.id))
            .take(RESEALS_PER_STATUS)
        {
            let Ok(id) = check_id(&note.id) else {
                continue;
            };
            let path = note_file(&open.project.dir, &id);
            let Ok(Some(bytes)) = read_file(&path) else {
                continue;
            };
            if !team.client.take_reseal() {
                break;
            }
            let sealed = match team.client.seal(
                &team.folder,
                &open.vault.vault,
                Seal::Reseal {
                    from: (&id, &bytes),
                },
            ) {
                Ok(sealed) => sealed,
                Err(error)
                    if error.refused(TeamCode::NotSeen)
                        || error.refused(TeamCode::NotOld)
                        || error.refused(TeamCode::Unreadable)
                        || error.refused(TeamCode::UnknownKey) =>
                {
                    continue
                }
                Err(error) => {
                    eprintln!("hangar-note: team notes are not re-encrypted now: {error}");
                    break;
                }
            };
            let file = file_text(sealed.file)?;
            let written = self.locked(&open.project, || {
                if !matches!(read_file(&path), Ok(Some(now)) if now == bytes) {
                    return Ok(false);
                }
                require_notes_dir(&open.project.root)?;
                write_file(&path, file.as_bytes()).map(|()| true)
            })?;
            if written {
                self.wrote(open, &id, file.as_bytes());
                moved += 1;
            }
        }
        Ok(moved)
    }
}
