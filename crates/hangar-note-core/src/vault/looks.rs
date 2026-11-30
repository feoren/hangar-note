//! The person's own color of shared notes (ADR 0002, "Additional data"; ADR 0021): kept in Hangar
//! Note's `meta.json` like a private note's, never in `vault.json`, the inner meta line or any
//! other file Git shares. The entries live under a scope of their own per vault,
//! `shared-<vault id>` (see [`scope_of`]), keyed by note id: a vault id is the same in every
//! worktree and clone of the project, so a color follows the note wherever this computer opens it,
//! and the key can never be one of the private scopes (`general` or 32 hex digits).
//!
//! Every change goes through [`MetaStore::update`] or [`MetaStore::rename`]: a read, modify, write
//! of the file as it is on disk under `.meta.json.lock`, never a copy from memory. As for private
//! notes, an entry stays when its note goes into the trash, so a restored note keeps its color; a
//! note restored or kept as a copy under a new id carries the entry over; a move between the
//! private and the shared notes takes the color along.

use std::path::Path;

use hangar_team_crypto::notes::VaultId;
use serde::Serialize;

use super::format::check_id;
use super::store::{note_file, stamp};
use super::{Saved, SharedNoteRow, SharedNotes, SharedTrashRow, VaultError};
use crate::meta::{MetaError, MetaStore, NoteColor};

/// The start of the `meta.json` scope of a vault's notes.
pub const SHARED_SCOPE_PREFIX: &str = "shared-";

/// The `meta.json` scope of the notes of `vault`.
pub fn scope_of(vault: &VaultId) -> String {
    format!("{SHARED_SCOPE_PREFIX}{}", vault.to_hex())
}

/// A failed change of a shared note's color: the vault's error or `meta.json`'s.
#[derive(Debug, thiserror::Error)]
pub enum LookError {
    #[error(transparent)]
    Vault(#[from] VaultError),
    #[error(transparent)]
    Meta(#[from] MetaError),
}

impl LookError {
    /// The fixed code the window gets, never a path.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Vault(error) => error.code(),
            Self::Meta(error) => error.code(),
        }
    }
}

impl Serialize for LookError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

impl SharedNotes {
    /// The id of the vault of `folder`, while its notes are open (a solo vault's ring in this
    /// run, or a team vault).
    pub fn vault_id(&self, folder: &Path) -> Result<VaultId, VaultError> {
        Ok(self.open(folder)?.vault.vault)
    }
}

/// The notes of `folder`'s vault with their colors and whether each sits on the desktop.
pub fn list(
    shared: &SharedNotes,
    meta: &MetaStore,
    folder: &Path,
) -> Result<Vec<SharedNoteRow>, VaultError> {
    let vault = shared.vault_id(folder)?;
    let mut rows = shared.list(folder)?;
    with_looks(meta, &vault, &mut rows);
    Ok(rows)
}

/// Fills in each row's color and desktop mark from `meta.json` as this run holds it; reads only.
pub(super) fn with_looks(meta: &MetaStore, vault: &VaultId, rows: &mut [SharedNoteRow]) {
    let scope = scope_of(vault);
    for row in rows {
        let look = meta.get(&scope, &row.id);
        row.color = look.color;
        row.on_desktop = look.open;
    }
}

/// The deleted notes of `folder`'s vault with the colors they had.
pub fn list_trash(
    shared: &SharedNotes,
    meta: &MetaStore,
    folder: &Path,
) -> Result<Vec<SharedTrashRow>, VaultError> {
    let scope = scope_of(&shared.vault_id(folder)?);
    let mut rows = shared.list_trash(folder)?;
    for row in &mut rows {
        row.color = meta.get(&scope, &row.id).color;
    }
    Ok(rows)
}

/// Gives the shared note `id` of `folder` the color `color`; only a note that exists gets an
/// entry. Answers the color as written.
pub fn set_color(
    shared: &SharedNotes,
    meta: &MetaStore,
    folder: &Path,
    id: &str,
    color: NoteColor,
) -> Result<NoteColor, LookError> {
    let open = shared.open(folder)?;
    let id = check_id(id)?;
    if stamp(&note_file(&open.project.dir, &id)).is_none() {
        return Err(VaultError::UnknownNote.into());
    }
    let look = meta.update(&scope_of(&open.vault.vault), &id, |look| look.color = color)?;
    Ok(look.color)
}

/// Carries a note's entry over to `to`, the id it lives under now; a failure is logged only, as
/// the note itself is safe and only its color would be the default.
fn carry_over(meta: &MetaStore, scope: &str, from: &str, to: &str) {
    if from == to || !meta.known(scope, from) {
        return;
    }
    if let Err(error) = meta.rename(scope, from, to) {
        eprintln!("hangar-note: the color of a shared note was not carried over: {error}");
    }
}

/// Back from the trash with its color, also under a new id.
pub fn restore(
    shared: &SharedNotes,
    meta: &MetaStore,
    folder: &Path,
    id: &str,
) -> Result<String, VaultError> {
    let scope = scope_of(&shared.vault_id(folder)?);
    let id = check_id(id)?;
    let restored = shared.restore(folder, &id)?;
    carry_over(meta, &scope, &id, &restored);
    Ok(restored)
}

/// A save; a text kept as a new note (the file changed elsewhere) gets the note's color.
pub fn save(
    shared: &SharedNotes,
    meta: &MetaStore,
    folder: &Path,
    id: &str,
    text: &str,
    expected: &str,
    label: &str,
) -> Result<Saved, VaultError> {
    let saved = shared.save(folder, id, text, expected, label)?;
    if let Saved::SavedAsCopy { id: copy, .. } = &saved {
        if let (Ok(vault), Ok(id)) = (shared.vault_id(folder), check_id(id)) {
            carry_over(meta, &scope_of(&vault), &id, copy);
        }
    }
    Ok(saved)
}
