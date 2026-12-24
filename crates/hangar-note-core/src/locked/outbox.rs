//! What becomes of open texts when the notes lock: sealed while the key is still there, then
//! written without it, tried again until a disk takes them.

use std::sync::Mutex;

use hangar_team_crypto::notes::{KeyRing, VaultId};
use zeroize::Zeroizing;

use super::draft::Metas;
use super::known::Freshness;
use super::store::{Kept, LockedNote, LockedStore, Saved};
use super::{CopyNames, LockedError, SealedDraft};
use crate::fsio::lock;
use crate::notes::MAX_NOTE_BYTES;

/// What a view holds of a locked note.
#[derive(Clone)]
pub struct OpenNote {
    note: LockedNote,
    /// The latest text the view passed on, while it is not known to be saved.
    draft: Option<Zeroizing<String>>,
    /// The text a save is writing: until that ends, neither it nor the note's old text is known
    /// to be the one on disk.
    writing: Option<Writing>,
}

#[derive(Clone)]
struct Writing {
    text: Zeroizing<String>,
    metas: Metas,
}

/// Neither title nor text.
impl std::fmt::Debug for OpenNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenNote")
            .field("id", &self.note.id)
            .finish_non_exhaustive()
    }
}

impl OpenNote {
    pub fn new(note: LockedNote) -> Self {
        Self {
            note,
            draft: None,
            writing: None,
        }
    }

    pub fn note(&self) -> &LockedNote {
        &self.note
    }

    /// Takes the view's text. One that is too large is refused here, while the person types, so
    /// that sealing it at locking cannot fail for its size; the draft before it stays. Whether the
    /// text is another one than the view had.
    pub fn set_draft(&mut self, text: &str) -> Result<bool, LockedError> {
        if text.len() > MAX_NOTE_BYTES {
            return Err(LockedError::TooLarge);
        }
        let writing = self.writing.as_ref().map(|writing| &writing.text);
        let before = self.draft.as_ref().or(writing);
        let changed = before.unwrap_or(&self.note.plain.body).as_str() != text;
        // Kept also when it is the note's own text: a save of another one may be on its way.
        self.draft = Some(Zeroizing::new(text.into()));
        Ok(changed)
    }

    /// The text nobody has sealed yet, if any.
    pub fn draft(&self) -> Option<&str> {
        let writing = self.writing.as_ref().map(|writing| &writing.text);
        let known = writing.unwrap_or(&self.note.plain.body);
        let draft = self.draft.as_ref().filter(|draft| *draft != known)?;
        Some(draft.as_str())
    }

    /// Seals the unsaved text for a save. `None` when there is nothing to save or a save still
    /// runs. From here on the text is the caller's: written, or put into the [`Outbox`], also when
    /// the notes lock meanwhile. Then [`Self::written`], [`Self::given_away`] or
    /// [`Self::save_ended`].
    pub fn begin_save(
        &mut self,
        ring: &KeyRing,
        names: CopyNames<'_>,
    ) -> Result<Option<SealedDraft>, LockedError> {
        if self.writing.is_some() {
            return Ok(None);
        }
        let Some(text) = self.draft() else {
            return Ok(None);
        };
        let (sealed, metas) = SealedDraft::seal_with_metas(ring, &self.note, text, names)?;
        let text = Zeroizing::new(text.to_owned());
        self.writing = Some(Writing { text, metas });
        Ok(Some(sealed))
    }

    /// The save got through: the view goes on with the note as it is on disk now, or with the
    /// second one the save made.
    pub fn written(&mut self, saved: &Saved) {
        let Some(Writing { text, metas }) = self.writing.take() else {
            return;
        };
        let mut note = self.note.clone();
        note.freshness = Freshness::Current;
        note.plain.body = text;
        match saved {
            Saved::Saved { version } => {
                note.version.clone_from(version);
                note.plain.meta = metas.over;
            }
            Saved::SavedAsCopy { id, version } => {
                note.id.clone_from(id);
                note.version.clone_from(version);
                note.plain.meta = metas.copy;
            }
        }
        self.saved(note);
    }

    /// The text went elsewhere, as a rescue file or into the [`Outbox`]: the view, which closes,
    /// holds it no more.
    pub fn given_away(&mut self) {
        if let Some(writing) = self.writing.take() {
            self.note.plain.body = writing.text;
            if self.draft().is_none() {
                self.draft = None;
            }
        }
    }

    /// The note as it is on disk after a save, or the second note the save made; a text typed
    /// meanwhile stays.
    pub fn saved(&mut self, note: LockedNote) {
        self.writing = None;
        self.note = note;
        if self.draft().is_none() {
            self.draft = None;
        }
    }

    /// The save did not reach the note: its text waits in the outbox. What was typed since stays
    /// a draft of the note as it was; the same text is sealed again by the next save.
    pub fn save_ended(&mut self) {
        self.writing = None;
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
    /// Held while writing, so two tries at once never write one text twice. Apart from
    /// `waiting`: whoever locks adds its texts at once, however long a disk takes.
    writing: Mutex<()>,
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
        let _one_try = lock(&self.writing);
        let waiting = lock(&self.waiting).clone();
        let mut done = Vec::new();
        for draft in &waiting {
            match store.keep(draft) {
                Ok(kept) => {
                    lock(&self.waiting).retain(|other| other.copy_id != draft.copy_id);
                    done.push((draft.note_id().to_owned(), kept));
                }
                Err(error) => {
                    eprintln!("hangar-note: a locked note still waits in memory: {error}");
                }
            }
        }
        done
    }

    /// Whether a text typed into the note waits here.
    pub fn holds(&self, vault: &VaultId, id: &str) -> bool {
        lock(&self.waiting)
            .iter()
            .any(|draft| draft.vault() == vault && draft.note_id() == id)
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
