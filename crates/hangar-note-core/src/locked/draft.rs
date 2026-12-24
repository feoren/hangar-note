//! A text on its way to disk, already sealed. Sealing needs the key and no disk; writing needs
//! the disk and no key. So locking can drop the key at once and still lose nothing, however long
//! the disk is full or gone (ADR 0053, "Lock state").

use hangar_team_crypto::notes::{KeyRing, VaultId};
use zeroize::Zeroizing;

use super::format::{self, LockedMeta, LockedPlain};
use super::known::writing_print;
use super::store::{open, seal, LockedNote};
use super::LockedError;
use crate::fsio::now_ms;
use crate::notes::{content_version, MAX_NOTE_BYTES};
use crate::vault::format::{check_label, copy_title};

/// The texts a second note is named with, in the person's language.
#[derive(Debug, Clone, Copy)]
pub struct CopyNames<'a> {
    /// "Title (label)".
    pub label: &'a str,
    /// For a note whose title cannot be read.
    pub untitled: &'a str,
}

/// The metadata inside the two sealed files of a [`SealedDraft`].
#[derive(Debug, Clone)]
pub(super) struct Metas {
    pub(super) over: LockedMeta,
    pub(super) copy: LockedMeta,
}

/// An edited text, sealed twice: over the version it was made from, and as a second note in case
/// that version is no longer there.
#[derive(Clone)]
pub struct SealedDraft {
    pub(super) vault: VaultId,
    pub(super) id: String,
    /// The version of the file the text was made from, and its number.
    pub(super) expected: String,
    /// The fingerprint of the key it is sealed with.
    pub(super) key: String,
    pub(super) base_rev: u64,
    pub(super) rev: u64,
    pub(super) over: String,
    pub(super) copy_id: String,
    pub(super) copy: String,
    /// For the earlier versions: the old text was blank; much of it is gone.
    pub(super) blank: bool,
    pub(super) cut: bool,
}

impl std::fmt::Debug for SealedDraft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SealedDraft")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl SealedDraft {
    /// Seals `text`, typed into `note`. Touches no disk.
    pub fn seal(
        ring: &KeyRing,
        note: &LockedNote,
        text: &str,
        names: CopyNames<'_>,
    ) -> Result<Self, LockedError> {
        Self::seal_with_metas(ring, note, text, names).map(|(draft, _)| draft)
    }

    /// Also what the note, or the second one, says about itself once the draft is written: for
    /// the view that goes on with it, never kept with the draft.
    pub(super) fn seal_with_metas(
        ring: &KeyRing,
        note: &LockedNote,
        text: &str,
        names: CopyNames<'_>,
    ) -> Result<(Self, Metas), LockedError> {
        if text.len() > MAX_NOTE_BYTES {
            return Err(LockedError::TooLarge);
        }
        // A bad label never costs the text.
        let label = check_label(names.label).unwrap_or("2");
        let now = now_ms();
        let mut next = LockedPlain {
            meta: note.plain.meta.clone(),
            body: Zeroizing::new(text.to_owned()),
        };
        next.meta.touch(now);
        next.meta.rev = note.plain.meta.rev.saturating_add(1);
        let rev = next.meta.rev;
        format::fit(&mut next);
        let over = seal(ring, &note.vault, &note.id, &next)?;
        let over_meta = next.meta.clone();
        let copy_id = uuid::Uuid::new_v4().to_string();
        next.meta.title = copy_title(&note.plain.meta.title, label, "");
        next.meta.created = now;
        next.meta.rev = 1;
        next.meta.copy_of = Some(note.id.clone());
        next.meta.source = None;
        format::fit(&mut next);
        let copy = seal(ring, &note.vault, &copy_id, &next)?;
        let metas = Metas {
            over: over_meta,
            copy: next.meta.clone(),
        };
        let draft = Self {
            vault: note.vault,
            id: note.id.clone(),
            expected: note.version.clone(),
            key: writing_print(&note.vault, ring),
            base_rev: note.plain.meta.rev,
            rev,
            over,
            copy_id,
            copy,
            blank: note.plain.body.trim().is_empty(),
            cut: crate::history::big_cut(&note.plain.body, text),
        };
        Ok((draft, metas))
    }

    pub fn vault(&self) -> &VaultId {
        &self.vault
    }

    /// The note the text was typed into.
    pub fn note_id(&self) -> &str {
        &self.id
    }

    /// The version the note has once this is written over it.
    pub(super) fn version(&self) -> String {
        content_version(self.over.as_bytes())
    }

    /// The text again, after the next unlock, while it is still on no disk.
    pub fn open(&self, ring: &KeyRing, untitled: &str) -> Result<LockedPlain, LockedError> {
        open(ring, &self.vault, &self.id, self.over.as_bytes(), untitled)
    }
}
