//! Earlier versions of the shared notes (ADR 0023, after ADR 0019 for the private notes): a save
//! keeps the sealed file it replaced, exactly as it was, in Hangar Note's own history tree under
//! the scope `shared-<vault id>` (`history.rs`); the plaintext of a version is never written
//! anywhere. When a version is kept follows ADR 0019 (the replaced file at most every ten minutes,
//! always before a large deletion and before bringing one back, a change from outside when read),
//! so do the limits, the switch and "Delete all".
//!
//! - **Opening** a version happens in memory only: a solo vault with the ring this run holds
//!   (never read from the keychain for a version), a team vault through Hangar's `team/open`,
//!   one file per call, as Hangar allows each note id once per call. Hangar's seen ledger keeps
//!   one digest per note id and learns every file of the newest key it opens, so a team version
//!   is followed by one more `team/open` of the note's file as it is now ([`read`]): the last file
//!   Hangar learned for the note is again the one in the folder.
//! - **Bringing one back** is a save of the person's: the text now is kept first (`r`), then the
//!   version's text is sealed with the newest key (a solo ring here, a team `write` seal through
//!   Hangar) and written under `hangar-notes.lock` only while the file still has the version the
//!   page read (contract "shared-vault 1"); a file changed meanwhile is `changed`, nothing written.
//!   A team version Hangar marks as sealed with an old key whose bytes it never learned is shown,
//!   never brought back (`old-key`), as Hangar's own restore refuses it.

use std::path::Path;

use serde::{Serialize, Serializer};
use zeroize::Zeroizing;

use super::format::check_id;
use super::looks::scope_of;
use super::store::{note_file, read_file, require_notes_dir, touch, write_file, Open};
use super::team::{open_batch, Opened};
use super::{SharedNote, SharedNotes, VaultError};
use crate::fsio::now_ms;
use crate::history::{
    distinct_line, HistoryError, HistoryStore, VersionId, VersionKind, VersionRow,
};
use crate::meta::MetaStore;
use crate::notes::{content_version, MAX_NOTE_BYTES};
use crate::service::ON_DESKTOP_CODE;

/// A failed step of the earlier versions of a shared note.
#[derive(Debug, thiserror::Error)]
pub enum VersionsError {
    #[error(transparent)]
    Vault(#[from] VaultError),
    #[error(transparent)]
    History(#[from] HistoryError),
    /// The note sits on the desktop: its sticky note is its one editor.
    #[error("the note sits on the desktop")]
    OnDesktop,
}

impl VersionsError {
    /// The fixed code the window gets, never a path or a text.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Vault(error) => error.code(),
            Self::History(error) => error.code(),
            Self::OnDesktop => ON_DESKTOP_CODE,
        }
    }
}

impl Serialize for VersionsError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// Plaintext out of wiped memory into an answer to the window.
fn wiped<S: Serializer>(text: &Zeroizing<String>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(text)
}

/// A shared note's earlier versions with its text now, in the shape of the private notes' page
/// (`NoteVersions`). `Debug` leaves the text out.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedVersions {
    pub title: String,
    #[serde(serialize_with = "wiped")]
    pub text: Zeroizing<String>,
    /// The note's version now, handed back as `expected` to bring one back.
    pub version: String,
    pub on_desktop: bool,
    /// New versions are kept (the setting, and a data folder that allows it).
    pub enabled: bool,
    /// Newest first. A solo vault's carry their distinct line; a team's carry none (`preview`
    /// `None`), since each would cost Hangar a call.
    pub versions: Vec<VersionRow>,
}

impl std::fmt::Debug for SharedVersions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedVersions")
            .field("version", &self.version)
            .field("versions", &self.versions.len())
            .finish_non_exhaustive()
    }
}

/// One version's text, opened in memory. `Debug` leaves the text out.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionText {
    #[serde(serialize_with = "wiped")]
    pub text: Zeroizing<String>,
    /// A team version Hangar marks as sealed with an old key and whose bytes it never learned: its
    /// origin is uncertain, so it is shown but cannot be brought back.
    pub old_key: bool,
}

impl std::fmt::Debug for VersionText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VersionText")
            .field("old_key", &self.old_key)
            .finish_non_exhaustive()
    }
}

impl SharedNotes {
    /// The store of earlier versions, while one is attached.
    fn versions(&self) -> Option<&HistoryStore> {
        self.history.as_deref()
    }

    /// This app wrote `file` as the note `id`: a later read of exactly it is no change from
    /// outside.
    pub(super) fn wrote(&self, open: &Open, id: &str, file: &[u8]) {
        if let Some(history) = self.versions() {
            history.wrote(&scope_of(&open.vault.vault), id, &content_version(file));
        }
    }

    /// This app read `file` as the note `id`: a file another program wrote since this app last
    /// read or wrote the note is kept as it is (`o`), at most every ten minutes. Logged on failure.
    pub(super) fn noticed(&self, open: &Open, id: &str, file: &[u8]) {
        let Some(history) = self.versions() else {
            return;
        };
        if let Err(error) =
            history.read_sealed_note(&scope_of(&open.vault.vault), id, file, now_ms())
        {
            eprintln!("hangar-note: earlier version of a shared note not kept: {error}");
        }
    }

    /// A save replaced `old`: kept when the plan of ADR 0019 says so (`nothing`: the old text was
    /// blank; `cut`: a large deletion). The save already went through, so a failure is logged.
    pub(super) fn kept_before_save(
        &self,
        open: &Open,
        id: &str,
        old: &[u8],
        nothing: bool,
        cut: bool,
    ) {
        let Some(history) = self.versions() else {
            return;
        };
        let scope = scope_of(&open.vault.vault);
        if let Err(error) = history.before_sealed_save(&scope, id, old, nothing, cut, now_ms()) {
            eprintln!("hangar-note: earlier version of a shared note not kept: {error}");
        }
    }
}

/// The one result of opening one file, or why it did not open.
fn open_one(open: &Open, id: &str, file: &[u8]) -> Result<Opened, VaultError> {
    open_batch(open, &[(id, file)])?
        .pop()
        .unwrap_or(Err(VaultError::Unreadable))
}

/// A row of the list: a solo version opened here for its line and whether it holds the text now
/// (one that does not open with the ring is left out, it could not be shown); a team version only
/// by its file, since opening it would cost Hangar a call.
fn row(
    open: &Open,
    id: &str,
    kept: VersionId,
    file: &[u8],
    text_now: &str,
    version_now: &str,
) -> Option<VersionRow> {
    let same_file = content_version(file) == version_now;
    let (preview, same) = match open.ring() {
        Some(_) => {
            let plain = SharedNotes::decrypt(open, id, file).ok()?;
            let same = same_file || plain.body.as_str() == text_now;
            (Some(distinct_line(&plain.body, text_now)), same)
        }
        None => (None, same_file),
    };
    Some(VersionRow {
        id: kept.to_string(),
        at: kept.at,
        kind: kept.kind,
        bytes: file.len() as u64,
        preview,
        same,
    })
}

/// The earlier versions of the shared note `id` of `folder` with its text now. Also while keeping
/// versions is off: what is kept can still be looked at.
pub fn list(
    shared: &SharedNotes,
    meta: &MetaStore,
    folder: &Path,
    id: &str,
) -> Result<SharedVersions, VersionsError> {
    let open = shared.open_cached(folder)?;
    let id = check_id(id)?;
    let scope = scope_of(&open.vault.vault);
    let file = read_file(&note_file(&open.project.dir, &id))?.ok_or(VaultError::UnknownNote)?;
    let version = content_version(&file);
    let now = SharedNotes::decrypt(&open, &id, &file)?;
    let mut versions = Vec::new();
    let enabled = match shared.versions() {
        Some(history) => {
            history.sealed(&scope, &id, |kept, kept_file| {
                versions.extend(row(&open, &id, kept, kept_file, &now.body, &version));
            })?;
            history.enabled()
        }
        None => false,
    };
    Ok(SharedVersions {
        title: now.meta.title.clone(),
        text: now.body,
        version,
        on_desktop: meta.get(&scope, &id).open,
        enabled,
        versions,
    })
}

/// One earlier version of the shared note `id`, opened in memory. A team version is followed by
/// one more `team/open` of the note as it is now (see the module), whose failure is only logged.
pub fn read(
    shared: &SharedNotes,
    folder: &Path,
    id: &str,
    version: &str,
) -> Result<VersionText, VersionsError> {
    let open = shared.open_cached(folder)?;
    let id = check_id(id)?;
    let history = shared.versions().ok_or(HistoryError::Off)?;
    let file = history.read_sealed(&scope_of(&open.vault.vault), &id, version)?;
    let opened = open_one(&open, &id, &file)?;
    if open.team().is_some() && !opened.old_key {
        relearn(&open, &id);
    }
    Ok(VersionText {
        text: opened.plain.body,
        old_key: opened.old_key && !opened.seen,
    })
}

/// The note's file as it is now through `team/open` once more, so the last file of the newest key
/// Hangar learned for the note is this one, not an earlier version just opened.
fn relearn(open: &Open, id: &str) {
    if let Ok(Some(file)) = read_file(&note_file(&open.project.dir, id)) {
        if let Err(error) = open_one(open, id, &file) {
            eprintln!("hangar-note: a shared note was not opened again after a version: {error}");
        }
    }
}

/// Brings the version `version` of the shared note `id` back, only while the note's file still
/// has `expected` (the version the page read). The file now is checked against `expected` before
/// anything goes to Hangar; then the version is opened and the text now after it (in a team vault
/// that also leaves Hangar's ledger with the file now). A version longer than a note may be is
/// [`VaultError::TooLarge`], as for a save. The file now is kept
/// as a version (`r`) before anything is written, and a failure there writes nothing. Then the
/// version's text is sealed with the newest key, outside the lock, and written under it against
/// `expected`. Its title stays the note's title now. Answers the note as it is afterwards.
pub fn restore(
    shared: &SharedNotes,
    meta: &MetaStore,
    folder: &Path,
    id: &str,
    version: &str,
    expected: &str,
) -> Result<SharedNote, VersionsError> {
    let history = shared.versions().ok_or(HistoryError::Off)?;
    if !history.enabled() {
        return Err(HistoryError::Off.into());
    }
    let open = shared.open_cached(folder)?;
    let id = check_id(id)?;
    let scope = scope_of(&open.vault.vault);
    let kept = history.read_sealed(&scope, &id, version)?;
    if meta.get(&scope, &id).open {
        return Err(VersionsError::OnDesktop);
    }
    // The file now is checked before anything goes to Hangar: a note changed or gone meanwhile
    // costs no `team/open` and leaves Hangar's ledger as it is.
    let path = note_file(&open.project.dir, &id);
    let file = read_file(&path)?.ok_or(VaultError::UnknownNote)?;
    if content_version(&file) != expected {
        return Err(VaultError::Changed.into());
    }
    let back = open_one(&open, &id, &kept)?;
    if back.old_key && !back.seen {
        return Err(VaultError::OldKey.into());
    }
    // A version is written back the way a save writes, so it meets a save's limit.
    if back.plain.body.len() > MAX_NOTE_BYTES {
        return Err(VaultError::TooLarge.into());
    }
    // Opened after the version: in a team vault this leaves Hangar's ledger with the file now.
    let (mut plain, old_key) = SharedNotes::decrypt_marked(&open, &id, &file)?;
    if plain.body == back.plain.body {
        return Ok(SharedNotes::opened(id, plain, &file, old_key));
    }
    history.keep_sealed(&scope, &id, &file, VersionKind::Restore, now_ms())?;
    plain.body = back.plain.body;
    touch(&mut plain.meta);
    let (sealed, _) = SharedNotes::seal_by(&open, &id, &plain)?;
    shared.locked(&open.project, || {
        require_notes_dir(&open.project.root)?;
        SharedNotes::checked_bytes(&path, expected)?;
        write_file(&path, sealed.as_bytes())
    })?;
    shared.wrote(&open, &id, sealed.as_bytes());
    Ok(SharedNotes::opened(id, plain, sealed.as_bytes(), false))
}
