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

/// How many earlier openings of a view are kept. Far more than a page can have answers under way,
/// also with a slow disk; one that is dropped too early is told as missing, never saved over a note.
const KEPT_OPENINGS: usize = 32;

/// What a view holds of a locked note.
#[derive(Clone)]
pub struct OpenNote {
    /// The number the page was given with this note's text.
    opening: u64,
    /// The note the page takes its text for: another one once a save made a second note.
    told: String,
    note: LockedNote,
    /// The latest text the view passed on, while it is not known to be saved.
    draft: Option<Zeroizing<String>>,
    /// The text a save is writing: until that ends, neither it nor the note's old text is known
    /// to be the one on disk.
    writing: Option<Writing>,
    /// What the view held before it was opened again, the oldest first, until the page says which
    /// of them its text was typed into. They have no unsaved text.
    before: Vec<OpenNote>,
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
    pub fn new(opening: u64, note: LockedNote) -> Self {
        Self {
            opening,
            told: note.id.clone(),
            note,
            draft: None,
            writing: None,
            before: Vec::new(),
        }
    }

    pub fn note(&self) -> &LockedNote {
        &self.note
    }

    pub fn opening(&self) -> u64 {
        self.opening
    }

    /// The view was opened again. What it held so far stays beside the new note, since its page may
    /// go on with the text it has. `false`, and nothing changed, while a text is not saved.
    pub fn reopen(&mut self, opening: u64, note: LockedNote) -> bool {
        if self.writing.is_some() || self.draft().is_some() {
            return false;
        }
        self.draft = None;
        let mut held = std::mem::replace(self, Self::new(opening, note));
        self.before = std::mem::take(&mut held.before);
        self.before.push(held);
        let old = self.before.len().saturating_sub(KEPT_OPENINGS);
        self.before.drain(..old);
        true
    }

    /// A word of the page, whose text was typed into `opening`; `text` as in [`Self::set_draft`].
    /// `None` when nothing is known of that number any more: then nothing is taken.
    ///
    /// A changed text of an earlier opening belongs to the note as it was then: saved, it must not
    /// pass for one typed into what was read since. So that note counts again. An unchanged one
    /// says nothing, and nothing is saved.
    pub fn take(&mut self, opening: u64, text: Option<&str>) -> Option<Result<bool, LockedError>> {
        if opening == self.opening {
            self.before.clear();
        } else {
            let at = self.before.iter().position(|old| old.opening == opening)?;
            self.before.drain(..at);
            let base = &self.before[0].note;
            let Some(text) = text.filter(|text| *text != base.plain.body.as_str()) else {
                return Some(Ok(false));
            };
            if text.len() > MAX_NOTE_BYTES {
                return Some(Err(LockedError::TooLarge));
            }
            self.stand_on(0);
        }
        Some(text.map_or(Ok(false), |text| self.set_draft(text)))
    }

    /// The page goes on with an earlier opening, which counts again.
    fn stand_on(&mut self, at: usize) {
        let base = self.before.swap_remove(at);
        // The same note with the same text, only read again, goes on as it is now.
        if base.note.id == self.note.id && base.note.plain.body == self.note.plain.body {
            self.opening = base.opening;
            self.told = base.told;
        } else {
            *self = base;
        }
        self.before.clear();
    }

    /// The second note the text of `opening` is in by now, if its page does not know that yet: it
    /// may have been saved without the page asking, before the note was read again or for another
    /// program. The page knows it from here on, and goes on with it.
    pub fn tell_copy(&mut self, opening: u64) -> Option<String> {
        if opening != self.opening {
            let moved = |old: &Self| old.opening == opening && old.told != old.note.id;
            let at = self.before.iter().position(moved)?;
            self.stand_on(at);
        }
        if self.told == self.note.id {
            return None;
        }
        self.told.clone_from(&self.note.id);
        Some(self.told.clone())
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

    /// The note's file changed, but not from this view's text. Only with the same text it is what
    /// the view's own was typed into; another one stays apart, and the next save makes a second
    /// note.
    pub fn follow(&mut self, note: &LockedNote) {
        if note.plain.body == self.note.plain.body {
            self.saved(note.clone());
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
