//! Locked private notes (ADR 0053, `docs/wiki/pages/decisions/0053-locked-notes.md`): a note the
//! person locks leaves its scope and lies sealed in a folder of its own beside the scopes, which
//! neither Hangar nor any older Hangar Note takes for one.
//!
//! ```text
//! <notes root>/locked/<vault id, 32 hex digits>/
//!   vault.json       as a solo vault's: format, vault id, code slot
//!   .gitattributes   keeps Git from changing line ends
//!   <note id>.note   one sealed file per note (`hangar_team_crypto::notes`)
//!   .trash/          deleted ones, `<time>-<note id>.note`, sealed as well
//!   .lock            the OS lock every change holds
//! <data folder>/
//!   locked-vaults.json      the vaults this computer trusts ([`known`])
//!   locked-seen.json        the newest state seen of every note
//!   lock-slots.json         what opens a vault with this device ([`slots`])
//!   locked-rescue/<vault>/  text that could not be saved while locking, sealed
//!   locked-moves/           "Lock" and "Remove lock" under way ([`moves`])
//!   locked-desk.json        which locked notes lie on the desktop ([`desk`])
//!   locked-away/            which plain notes were locked, one empty file each
//! ```
//!
//! The key ring is never held here: every call gets it from the lock state ([`state`]), the only
//! place that keeps one. Decrypted text and titles are never
//! written to disk, logged or put into an error or a `Debug` output.

pub(crate) mod away;
mod datafile;
mod desk;
pub mod draft;
pub mod format;
pub mod known;
pub mod loan;
pub mod moves;
pub mod outbox;
pub mod session;
pub mod slots;
pub mod state;
pub(crate) mod steps;
pub mod store;
pub mod views;

#[cfg(test)]
mod moves_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod slots_tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod tests;

use std::io;

use hangar_team_crypto::notes::NotesCryptoError;

pub use desk::{is_sticky_label, Sticky, DESK_FILE, STICKY_PREFIX};
pub use draft::{CopyNames, SealedDraft};
pub use format::{LockedMeta, LockedPlain, NoteState};
pub use known::Freshness;
pub use loan::RingAccess;
pub use moves::{Left, MoveError, Moved, Moves, Outcome, Places, Remains, Resumed, Stranded, Way};
pub use outbox::{seal_open_notes, OpenNote, Outbox};
pub use session::{LockedNotes, PlainSide, Shell};
pub use slots::{DeviceError, DeviceSlots, DeviceUnlock, Hardware, NewVault, SlotError};
pub use state::{Finished, IdleLimit, LockReason, LockState, Now, Phase, Refused, Step};
pub use store::{
    FoundVault, Kept, Listing, LockedNote, LockedRow, LockedStore, Opened, Saved, SealedFile,
    TrashRow, Trust, VaultState,
};
pub use views::CodeFile;

use crate::fsio::{self, StorageCode};
use crate::notes;
use crate::vault;

/// The folder of the locked notes in the notes root. No scope name: scopes are `general` or 32
/// hex digits (`notes::is_folder_key`), in every released Hangar and Hangar Note.
pub const LOCKED_DIR: &str = "locked";
/// Text that could not be saved while locking, below Hangar Note's data folder.
pub const RESCUE_DIR: &str = "locked-rescue";
/// The scope name of a vault's notes in Hangar Note's own data (earlier versions). Never
/// `shared-`: what tidies up project notes must not take them for its own.
pub const LOCKED_SCOPE_PREFIX: &str = "locked-";

/// No locked notes with this id on this computer.
pub const NO_VAULT_CODE: &str = "no-vault";
/// The place is taken: a vault or a note with this id exists.
pub const EXISTS_CODE: &str = "exists";
pub const TOO_MANY_CODE: &str = "too-many";
/// A sealed file that opens but is no locked note, or a vault of project notes.
pub const FOREIGN_CODE: &str = "foreign";
/// A deleted note's file in the list's place.
pub const MISPLACED_CODE: &str = "misplaced";
/// The person has not said that notes may be written into this vault.
pub const UNCONFIRMED_CODE: &str = "unconfirmed";
/// `vault.json` or the key is not the one confirmed here: the recovery code is needed.
pub const ACCESS_CHANGED_CODE: &str = "access-changed";
/// Not the vault this computer knows, though the typed code opens it.
pub const OTHER_KEY_CODE: &str = "other-key";

/// No variant carries a title, a text or a path.
#[derive(Debug, thiserror::Error)]
pub enum LockedError {
    #[error("the locked notes' folder is missing")]
    NoVault,
    #[error("the locked notes' folder or the note exists already")]
    Exists,
    #[error("a file about the locked notes is damaged")]
    Damaged,
    #[error("made with a newer version of Hangar Note")]
    NewerFormat,
    #[error("locked note not found")]
    UnknownNote,
    #[error("the locked note cannot be opened")]
    Unreadable,
    #[error("not a locked note")]
    Foreign,
    #[error("a deleted locked note lies outside the trash")]
    Misplaced,
    #[error("the vault is not confirmed for writing")]
    Unconfirmed,
    #[error("the vault's access is not the one confirmed on this computer")]
    AccessChanged,
    /// A code opened `vault.json`, but its ring lacks keys this computer knows: somebody else's.
    #[error("the code opens other keys than the ones known on this computer")]
    OtherKey,
    #[error("invalid note id")]
    InvalidId,
    #[error("invalid title: {0}")]
    InvalidTitle(&'static str),
    #[error("note too large")]
    TooLarge,
    #[error("too many locked notes")]
    TooMany,
    #[error("the locked notes' folder is a link or lies outside the notes folder")]
    UnsafeFolder,
    /// The note's plaintext is not cleaned up yet ([`moves`]): only this file proves that it may.
    #[error("the locked note is still on its way")]
    Moving,
    #[error("another program is writing the locked notes")]
    Busy,
    /// The file no longer holds the bytes the caller read: nothing was written.
    #[error("the locked note changed on disk since it was read")]
    Changed,
    #[error("the notes cannot be written now")]
    ReadOnly,
    /// The notes were locked meanwhile, or the time limit has passed.
    #[error("no key: {0}")]
    Refused(#[from] Refused),
    #[error("encryption: {0}")]
    Crypto(NotesCryptoError),
    /// `what` names the kind of file, never its path.
    #[error("{what} cannot be read or written ({})", fsio::log_cause(source))]
    Io {
        what: &'static str,
        #[source]
        source: io::Error,
    },
}

impl LockedError {
    fn io(what: &'static str) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io { what, source }
    }

    /// The fixed code of every variant (ADR 0002, "Errors for people").
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoVault => NO_VAULT_CODE,
            Self::Exists => EXISTS_CODE,
            Self::Damaged => vault::DAMAGED_CODE,
            Self::NewerFormat => vault::NEWER_FORMAT_CODE,
            Self::UnknownNote => StorageCode::NotFound.as_str(),
            Self::Unreadable => vault::UNREADABLE_CODE,
            Self::Foreign => FOREIGN_CODE,
            Self::Misplaced => MISPLACED_CODE,
            Self::Unconfirmed => UNCONFIRMED_CODE,
            Self::AccessChanged => ACCESS_CHANGED_CODE,
            Self::OtherKey => OTHER_KEY_CODE,
            Self::InvalidId => notes::INVALID_ID_CODE,
            Self::InvalidTitle(_) => notes::INVALID_TITLE_CODE,
            Self::TooLarge => StorageCode::TooLarge.as_str(),
            Self::TooMany => TOO_MANY_CODE,
            Self::UnsafeFolder => vault::UNSAFE_FOLDER_CODE,
            Self::Busy | Self::Moving => vault::BUSY_CODE,
            Self::Changed => notes::CHANGED_CODE,
            Self::ReadOnly => notes::READ_ONLY_CODE,
            Self::Refused(_) => vault::LOCKED_CODE,
            Self::Crypto(_) => vault::CRYPTO_CODE,
            Self::Io { source, .. } => StorageCode::of(source).as_str(),
        }
    }
}

/// Over the command boundary an error is its code.
impl serde::Serialize for LockedError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}
