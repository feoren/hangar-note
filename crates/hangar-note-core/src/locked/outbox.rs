//! What becomes of open texts when the notes lock: sealed while the key is still there, then
//! written without it, tried again until a disk takes them.

use std::sync::Mutex;

use hangar_team_crypto::notes::{KeyRing, VaultId};
use zeroize::Zeroizing;

use super::store::{Kept, LockedNote, LockedStore};
use super::{CopyNames, LockedError, SealedDraft};
use crate::fsio::lock;
use crate::notes::MAX_NOTE_BYTES;

/// What a view holds of a locked note.
#[derive(Debug, Clone)]
pub struct OpenNote {
    note: LockedNote,
    /// The latest text the view passed on, while it is not saved.
    draft: Option<Zeroizing<String>>,
}

impl OpenNote {
    pub fn new(note: LockedNote) -> Self {
        Self { note, draft: None }
    }

    pub fn note(&self) -> &LockedNote {
        &self.note
    }

    /// Takes the view's text. One that is too large is refused here, while the person types, so
    /// that sealing it at locking cannot fail for its size; the draft before it stays.
    pub fn set_draft(&mut self, text: &str) -> Result<(), LockedError> {
        if text.len() > MAX_NOTE_BYTES {
            return Err(LockedError::TooLarge);
        }
        self.draft = (text != self.note.plain.body.as_str()).then(|| Zeroizing::new(text.into()));
        Ok(())
    }

    /// The unsaved text, if any.
    pub fn draft(&self) -> Option<&str> {
        self.draft.as_deref().map(String::as_str)
    }

    /// The note as it is on disk after a save; a draft typed meanwhile stays.
    pub fn saved(&mut self, note: LockedNote) {
        if self.draft.as_ref() == Some(&note.plain.body) {
            self.draft = None;
        }
        self.note = note;
    }
}

/// The unsaved texts of the views, sealed (`seal` of [`super::LockState::finish`]). Two views
/// with the same text of the same note give one. An error names the note whose text is lost.
pub fn seal_open_notes<'a>(
    ring_of: impl Fn(&VaultId) -> Option<&'a KeyRing>,
    views: &[(String, OpenNote)],
    names: CopyNames<'_>,
) -> (Vec<SealedDraft>, Vec<(String, LockedError)>) {
    let mut sealed = Vec::new();
    let mut lost = Vec::new();
    for (at, (_, open)) in views.iter().enumerate() {
        let Some(text) = open.draft() else { continue };
        let again = views[..at].iter().any(|(_, other)| {
            other.note.vault == open.note.vault
                && other.note.id == open.note.id
                && other.draft() == Some(text)
        });
        if again {
            continue;
        }
        let result = ring_of(&open.note.vault)
            .ok_or(LockedError::AccessChanged)
            .and_then(|ring| SealedDraft::seal(ring, &open.note, text, names));
        match result {
            Ok(draft) => sealed.push(draft),
            Err(error) => lost.push((open.note.id.clone(), error)),
        }
    }
    (sealed, lost)
}

/// Sealed texts no disk has taken yet. Quitting while it is not empty loses them: warn first.
#[derive(Debug, Default)]
pub struct Outbox {
    waiting: Mutex<Vec<SealedDraft>>,
}

impl Outbox {
    pub fn add(&self, drafts: Vec<SealedDraft>) {
        lock(&self.waiting).extend(drafts);
    }

    pub fn is_empty(&self) -> bool {
        lock(&self.waiting).is_empty()
    }

    /// Tries to write every text, into its note or as a rescue file; what fails stays for the
    /// next try. Returns the notes written and where each text went.
    pub fn flush(&self, store: &LockedStore) -> Vec<(String, Kept)> {
        // Held while writing, so two tries at once never write one text twice.
        let mut waiting = lock(&self.waiting);
        let mut done = Vec::new();
        waiting.retain(|draft| match store.keep(draft) {
            Ok(kept) => {
                done.push((draft.note_id().to_owned(), kept));
                false
            }
            Err(error) => {
                eprintln!("hangar-note: a locked note still waits in memory: {error}");
                true
            }
        });
        done
    }

    /// The waiting texts of a vault, for showing them after the next unlock.
    pub fn waiting(&self, vault: &VaultId) -> Vec<SealedDraft> {
        lock(&self.waiting)
            .iter()
            .filter(|draft| draft.vault() == vault)
            .cloned()
            .collect()
    }
}
