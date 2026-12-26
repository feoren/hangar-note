//! Moving a note between the private notes of a working folder and its shared notes, either way
//! (Hangar's `project_notes::move_note`): created at the target with title and text, then the
//! source goes into its trash. A private source goes only while it still holds the text that was
//! copied; one Hangar changed meanwhile stays, so both copies then exist. A shared source likewise
//! goes only while it holds the copied bytes. The two locks are never held together: the private
//! scope lock (inside the private store) and `hangar-notes.lock` (inside the shared store) are
//! each taken and released by their own step, so the order "scope lock, then `hangar-notes.lock`"
//! of contract "shared-vault 1" can never be broken.

use std::path::Path;

use serde::Serialize;

use super::{looks, SharedNotes, VaultError};
use crate::meta::NoteColor;
use crate::notes::NoteFolder;
use crate::service::{NotesService, ServiceError};

#[derive(Debug, thiserror::Error)]
pub enum MoveError {
    #[error(transparent)]
    Vault(#[from] VaultError),
    #[error(transparent)]
    Service(#[from] ServiceError),
    /// An attached file is not encrypted, so a note naming one never becomes a shared, sealed one.
    #[error("the note has attached files")]
    HasFiles,
    /// An image lies unencrypted beside the private notes and a shared note cannot show it.
    #[error("the note has images")]
    HasImages,
}

/// The code of [`MoveError::HasFiles`].
pub const HAS_FILES_CODE: &str = "has-files";
/// The code of [`MoveError::HasImages`].
pub const HAS_IMAGES_CODE: &str = "has-images";

impl MoveError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Vault(error) => error.code(),
            Self::Service(error) => error.code(),
            Self::HasFiles => HAS_FILES_CODE,
            Self::HasImages => HAS_IMAGES_CODE,
        }
    }
}

impl Serialize for MoveError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// A move into the shared notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovedIn {
    /// The id of the new shared note.
    pub id: String,
    /// The private note changed meanwhile and was kept.
    pub source_kept: bool,
}

/// A private note of `folder` into its shared notes. A note on the desktop is refused.
pub fn move_to_shared(
    service: &NotesService,
    shared: &SharedNotes,
    folder: &Path,
    id: &str,
) -> Result<MovedIn, MoveError> {
    let scope = NoteFolder::at(folder);
    if service.is_on_desktop(&scope, id) {
        return Err(ServiceError::OnDesktop.into());
    }
    let (text, version) = service
        .store()
        .read_note_versioned(&scope, id)
        .map_err(ServiceError::from)?;
    if !crate::attachments::named_in(&text).is_empty() {
        return Err(MoveError::HasFiles);
    }
    if !crate::images::named_in(&text).is_empty() {
        return Err(MoveError::HasImages);
    }
    let title = service
        .store()
        .title(&scope, id)
        .map_err(ServiceError::from)?;
    let created = shared.create_with(folder, &title, &text)?;
    carry_color_in(service, shared, folder, id, &created.id);
    let deleted = service.delete_unchanged(&scope, id, &version)?;
    if !deleted {
        eprintln!("hangar-note: a moved note changed elsewhere meanwhile; its source is kept");
    }
    Ok(MovedIn {
        id: created.id,
        source_kept: !deleted,
    })
}

/// A move out of the shared notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovedOut {
    /// The id of the new private note.
    pub id: String,
    /// The shared note changed meanwhile (Hangar saved it) and was kept.
    pub source_kept: bool,
}

/// The private note's own color onto the shared note made of it (`looks.rs`); a private note
/// without an entry leaves the shared one at the default. A failure is logged only: the note is
/// moved, only its color would be the default.
fn carry_color_in(
    service: &NotesService,
    shared: &SharedNotes,
    folder: &Path,
    private_id: &str,
    shared_id: &str,
) {
    let Ok(key) = NotesService::key(&NoteFolder::at(folder), private_id) else {
        return;
    };
    if !service.meta().known(&key.scope, &key.id) {
        return;
    }
    let color = service.meta().get(&key.scope, &key.id).color;
    let written = shared.vault_id(folder).map(|vault| {
        service
            .meta()
            .update(&looks::scope_of(&vault), shared_id, |look| {
                look.color = color
            })
    });
    if !matches!(written, Ok(Ok(_))) {
        eprintln!("hangar-note: the color of a note moved into the shared notes was not kept");
    }
}

/// The color the shared note `id` of `folder` has, the default without an entry.
fn shared_color(
    service: &NotesService,
    shared: &SharedNotes,
    folder: &Path,
    id: &str,
) -> NoteColor {
    shared.vault_id(folder).map_or_else(
        |_| NoteColor::default(),
        |vault| service.meta().get(&looks::scope_of(&vault), id).color,
    )
}

/// A shared note of `folder` into its private notes, with its color; the shared one goes into
/// Hangar Note's shared trash while it still holds the bytes that were copied. A note on the
/// desktop is refused, as a private one is: its sticky note is its editor.
pub fn move_to_private(
    service: &NotesService,
    shared: &SharedNotes,
    folder: &Path,
    id: &str,
) -> Result<MovedOut, MoveError> {
    let checked = super::format::check_id(id)?;
    if let Ok(vault) = shared.vault_id(folder) {
        if service.meta().get(&looks::scope_of(&vault), &checked).open {
            return Err(ServiceError::OnDesktop.into());
        }
    }
    let (title, text, version) = shared.note_for_move(folder, id)?;
    let color = shared_color(service, shared, folder, &checked);
    let new_id = service.create_with_text(&NoteFolder::at(folder), &title, &text, color)?;
    let source_kept = match shared.delete(folder, id, &version) {
        Ok(()) => false,
        Err(VaultError::Changed) => {
            eprintln!("hangar-note: a moved shared note changed elsewhere meanwhile; it is kept");
            true
        }
        Err(error) => return Err(error.into()),
    };
    Ok(MovedOut {
        id: new_id,
        source_kept,
    })
}
