//! Shared project notes in solo mode (ADR 0021, `docs/wiki/pages/decisions/0021-solo-vaults.md`):
//! the encrypted notes Hangar keeps in a repository's main worktree, read and written bit
//! identical with Hangar (format: `docs/wiki/pages/syntheses/hangar-solo-vault-format.md`).
//!
//! ```text
//! <main worktree>/.hangar/notes/
//!   .gitattributes   "* -text -diff -merge"
//!   README.md        what the folder is, no project data
//!   vault.json       format, random vault id, mode and (solo) the code slot
//!   <note id>.note   one encrypted file per note (`hangar_team_crypto::notes`)
//! ```
//!
//! The key ring lives in the OS keychain ([`keychain`]) and, sealed under the notes recovery
//! code, in `vault.json`. A team vault's ring stays in Hangar's process: its notes are opened and
//! sealed through Hangar's team routes (`to_hangar::team`, ADR 0022), and Hangar Note writes the
//! files as for a solo vault. Every write below
//! `.hangar/notes` runs under the exclusive OS lock `<git common dir>/hangar-notes.lock`
//! (contract "shared-vault 1", proposed to Hangar), and a save writes only while the file still
//! holds the bytes the editor opened ([`Saved::SavedAsCopy`] otherwise). Deleting moves the
//! sealed file into Hangar Note's own data folder, `shared/<vault id>/.trash/`. Decrypted text is
//! never written to disk; contents, titles, keys and the code are never logged.

mod bound;
mod conflict;
pub mod desk;
pub mod format;
pub mod git;
pub mod keychain;
pub mod looks;
pub mod moves;
mod overview;
pub(crate) mod proctree;
pub mod search;
mod store;
mod team;
pub mod versions;
mod watch;

#[cfg(test)]
mod bound_tests;
#[cfg(test)]
mod overview_tests;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod team_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod versions_tests;

use std::io;

pub use hangar_team_crypto::notes::{NotesCryptoError, VaultId};
use serde::Serialize;

pub use format::{Vault, VaultFile, VaultMode};
pub use git::GitError;
pub use keychain::{KeyStore, KeychainError, MemoryKeyStore, OsKeyStore};
pub use overview::TeamOverview;
pub use store::{code_path_allowed, SharedNotes, CODE_FILE_EXTENSION, CODE_FILE_NAME};

use crate::fsio::{self, StorageCode};
use crate::meta::NoteColor;
pub use crate::to_hangar::team::SaveRule;
use crate::to_hangar::team::{LockedReason, TeamCode, TeamError};

/// What the window receives for each [`VaultError`]; nothing else of an error reaches it.
pub const NOT_REPOSITORY_CODE: &str = "not-repository";
pub const ALREADY_ON_CODE: &str = "already-on";
pub const NOT_ON_CODE: &str = "not-on";
pub const NO_SETUP_CODE: &str = "no-setup";
pub const LOCKED_CODE: &str = "locked";
pub const DAMAGED_CODE: &str = "damaged";
pub const NEWER_FORMAT_CODE: &str = "newer-format";
pub const TEAM_VAULT_CODE: &str = "team-vault";
/// A vault this computer knew as a team's whose `vault.json` now says solo (Hangar's
/// `notes_downgraded`): locked, no action.
pub const DOWNGRADED_CODE: &str = "downgraded";
/// `vault.json` names a vault the person never confirmed for this repository (`bound.rs`).
pub const UNCONFIRMED_CODE: &str = "vault-unconfirmed";
pub const UNREADABLE_CODE: &str = "unreadable";
pub const UNSAFE_FOLDER_CODE: &str = "unsafe-folder";
pub const KEYCHAIN_UNUSABLE_CODE: &str = "keychain-unusable";
pub const KEYCHAIN_CODE: &str = "keychain";
pub const GIT_CODE: &str = "git";
pub const BUSY_CODE: &str = "busy";
/// Contract "shared-vault 1" fails closed (Hangar's ADR 0036): without git, a usable git common
/// dir, `HEAD` and `objects`, the lock cannot be taken and nothing is written.
pub const LOCK_UNAVAILABLE_CODE: &str = "lock-unavailable";
pub const CRYPTO_CODE: &str = "crypto";
/// Team vaults (ADR 0022): what the window gets when a call through Hangar's team routes fails.
/// No Hangar with a proven channel runs.
pub const HANGAR_NOT_RUNNING_CODE: &str = "hangar-not-running";
/// Hangar takes no team call now (a slot, its rate); the text stays and is saved later.
pub const HANGAR_BUSY_CODE: &str = "hangar-busy";
/// The request went out, but no proven answer came back: nothing was written.
pub const NOT_DELIVERED_CODE: &str = "not-delivered";
/// Hangar runs without the team routes (`unknown-route`).
pub const HANGAR_OUTDATED_CODE: &str = "hangar-outdated";
/// Hangar's save rule: an owner or admin has to renew the notes key.
pub const RENEWING_CODE: &str = "renewing";
/// Hangar's save rule: no verified team log in this run, and the stored decision refuses.
pub const STALE_CODE: &str = "stale";
/// Hangar does not know the working folder.
pub const UNKNOWN_FOLDER_CODE: &str = "unknown-folder";
/// `vault.json` names another vault for Hangar than for Hangar Note (a checkout in between).
pub const VAULT_CHANGED_CODE: &str = "vault-changed";
/// The team vault is locked in Hangar (not a member, not linked, no key yet, old relay).
pub const TEAM_LOCKED_CODE: &str = "team-locked";
/// A restore of a note under an old key whose bytes Hangar never knew.
pub const OLD_KEY_CODE: &str = "old-key";
/// Any other refusal or a broken answer of Hangar's.
pub const HANGAR_REFUSED_CODE: &str = "hangar-refused";
/// The event to the notes area when the shared notes of a shown project changed from outside,
/// with `{ "folderKey": "<scope key>" }`.
pub const SHARED_CHANGED_EVENT: &str = "shared-changed";

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("shared notes need a Git repository")]
    NotRepository,
    #[error("shared notes are already turned on in this repository")]
    AlreadyOn,
    #[error("shared notes are not turned on in this repository")]
    NotOn,
    #[error("no setup is waiting; start turning shared notes on again")]
    NoSetup,
    #[error("shared notes are locked on this computer")]
    Locked,
    #[error("vault.json is damaged")]
    Damaged,
    #[error("made with a newer version of Hangar")]
    NewerFormat,
    /// A team vault: Hangar Note never writes it, and no code opens it.
    #[error("these shared notes belong to a team")]
    TeamVault,
    /// This computer knew the vault as a team's, and `vault.json` now says solo with the same id:
    /// whoever left the team could have rewritten it, and the solo key is one that person may
    /// hold (Hangar's ADR 0006, "a team vault does not go back to solo"). Nothing is read or
    /// written until the team's file is back.
    #[error("these shared notes belonged to a team here and now say they are private")]
    Downgraded,
    /// `vault.json` names another vault than the ones the person confirmed for this repository, or
    /// the record of them cannot be read (`bound.rs`): nothing is read or written until the
    /// person says yes or enters the vault's code.
    #[error("vault.json names a vault that was not confirmed for this repository")]
    Unconfirmed,
    #[error("note not found")]
    UnknownNote,
    #[error("the note cannot be opened")]
    Unreadable,
    #[error("invalid note id")]
    InvalidId,
    #[error("invalid title: {0}")]
    InvalidTitle(&'static str),
    #[error("invalid label or heading")]
    InvalidLabel,
    #[error("note too large")]
    TooLarge,
    #[error("the notes folder is a link or lies outside the repository")]
    UnsafeFolder,
    #[error("the keychain holds notes keys this version cannot read; they were left as they are")]
    KeychainUnusable,
    #[error("too many notes keys for the keychain")]
    TooManyKeys,
    /// The OS lock `hangar-notes.lock` is held by another program (Hangar under the contract)
    /// longer than the short wait.
    #[error("another program is writing the shared notes")]
    Busy,
    /// The lock cannot be taken (no git, the git common dir is not local or not the one
    /// located, `HEAD` or `objects` missing): fail closed, nothing written. A git that timed out
    /// is [`VaultError::Git`] instead, equally with nothing written.
    #[error("the shared notes lock cannot be taken")]
    LockUnavailable,
    /// The note file no longer holds the bytes the editor read: nothing was renamed or deleted.
    #[error("the note changed on disk since it was read")]
    Changed,
    /// A team note's earlier version that Hangar marks as sealed with an old key and whose bytes
    /// it never learned: never brought back (ADR 0023), as Hangar refuses such a restore.
    #[error("sealed with an old key whose origin is uncertain")]
    OldKey,
    #[error("keychain: {0}")]
    Keychain(#[from] KeychainError),
    #[error("git: {0}")]
    Git(#[from] GitError),
    #[error("encryption: {0}")]
    Crypto(#[from] NotesCryptoError),
    /// A call through Hangar's team routes gave no usable answer (a team vault only).
    #[error("Hangar: {0}")]
    Hangar(#[from] TeamError),
    /// `what` names the kind of file, never its path; the cause is the OS error number.
    #[error("{what} cannot be read or written ({})", fsio::log_cause(source))]
    Io {
        what: &'static str,
        #[source]
        source: io::Error,
    },
}

impl VaultError {
    pub(crate) fn io(what: &'static str) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io { what, source }
    }

    /// The fixed code of every variant (ADR 0002, "Errors for people"): never an OS text or a
    /// path.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotRepository => NOT_REPOSITORY_CODE,
            Self::AlreadyOn => ALREADY_ON_CODE,
            Self::NotOn => NOT_ON_CODE,
            Self::NoSetup => NO_SETUP_CODE,
            Self::Locked => LOCKED_CODE,
            Self::Damaged => DAMAGED_CODE,
            Self::NewerFormat => NEWER_FORMAT_CODE,
            Self::TeamVault => TEAM_VAULT_CODE,
            Self::Downgraded => DOWNGRADED_CODE,
            Self::Unconfirmed => UNCONFIRMED_CODE,
            Self::UnknownNote => StorageCode::NotFound.as_str(),
            Self::Unreadable => UNREADABLE_CODE,
            Self::InvalidId => crate::notes::INVALID_ID_CODE,
            Self::InvalidTitle(_) => crate::notes::INVALID_TITLE_CODE,
            Self::InvalidLabel => crate::notes::INVALID_CODE,
            Self::TooLarge => StorageCode::TooLarge.as_str(),
            Self::UnsafeFolder => UNSAFE_FOLDER_CODE,
            Self::KeychainUnusable => KEYCHAIN_UNUSABLE_CODE,
            Self::TooManyKeys | Self::Keychain(_) => KEYCHAIN_CODE,
            Self::Busy => BUSY_CODE,
            Self::LockUnavailable => LOCK_UNAVAILABLE_CODE,
            Self::Changed => crate::notes::CHANGED_CODE,
            Self::OldKey => OLD_KEY_CODE,
            Self::Git(_) => GIT_CODE,
            Self::Crypto(NotesCryptoError::TooLarge) => StorageCode::TooLarge.as_str(),
            Self::Crypto(_) => CRYPTO_CODE,
            Self::Hangar(error) => hangar_code(error),
            Self::Io { source, .. } => StorageCode::of(source).as_str(),
        }
    }
}

/// The window's code of a failed team call (ADR 0022, "Errors"): never Hangar's text.
fn hangar_code(error: &TeamError) -> &'static str {
    match error {
        TeamError::NotRunning | TeamError::NotProven => HANGAR_NOT_RUNNING_CODE,
        TeamError::Busy { .. } => HANGAR_BUSY_CODE,
        TeamError::NotDelivered => NOT_DELIVERED_CODE,
        TeamError::TooLarge => StorageCode::TooLarge.as_str(),
        TeamError::Invalid | TeamError::Io(_) => HANGAR_REFUSED_CODE,
        TeamError::Refused(refusal) => match refusal.code {
            TeamCode::UnknownRoute => HANGAR_OUTDATED_CODE,
            TeamCode::Renewing => RENEWING_CODE,
            TeamCode::Stale => STALE_CODE,
            TeamCode::UnknownFolder => UNKNOWN_FOLDER_CODE,
            TeamCode::TooLarge => StorageCode::TooLarge.as_str(),
            TeamCode::OldKey => OLD_KEY_CODE,
            TeamCode::Unreadable | TeamCode::UnknownKey | TeamCode::NewerFormat if refusal.from => {
                UNREADABLE_CODE
            }
            TeamCode::VaultChanged | TeamCode::UnknownVault | TeamCode::NotTeam => {
                VAULT_CHANGED_CODE
            }
            TeamCode::NotMember
            | TeamCode::NotLinked
            | TeamCode::Waiting
            | TeamCode::OldServer
            | TeamCode::Damaged
            | TeamCode::NewerFormat => TEAM_LOCKED_CODE,
            TeamCode::Busy => HANGAR_BUSY_CODE,
            _ => HANGAR_REFUSED_CODE,
        },
    }
}

/// Why a team vault shows one line instead of its notes (ADR 0022).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TeamReason {
    /// "Start Hangar to open the team notes."
    HangarNotRunning,
    /// Hangar runs without the team routes.
    HangarOutdated,
    /// Hangar does not know the folder.
    UnknownFolder,
    /// A team this person is not in.
    NotMember,
    /// The clone is not linked to the team.
    NotLinked,
    /// No key on this computer yet.
    Waiting,
    /// The team's relay is too old.
    OldServer,
    /// Hangar did not answer usably now; asked again later.
    HangarBusy,
    /// Hangar sees another vault (or none) than this app read: asked again later.
    Changed,
}

impl TeamReason {
    /// The line of a team vault Hangar reports as locked.
    pub fn locked(reason: LockedReason) -> Self {
        match reason {
            LockedReason::Team => Self::NotMember,
            LockedReason::Link => Self::NotLinked,
            LockedReason::Waiting => Self::Waiting,
            LockedReason::OldServer => Self::OldServer,
        }
    }

    /// The line for a failed `team/status` (or a team call of the status that failed whole).
    pub fn of(error: &TeamError) -> Self {
        match error {
            TeamError::NotRunning | TeamError::NotProven => Self::HangarNotRunning,
            TeamError::Refused(refusal) => match refusal.code {
                TeamCode::UnknownRoute => Self::HangarOutdated,
                TeamCode::UnknownFolder => Self::UnknownFolder,
                TeamCode::NotMember => Self::NotMember,
                TeamCode::NotLinked => Self::NotLinked,
                TeamCode::Waiting => Self::Waiting,
                TeamCode::OldServer => Self::OldServer,
                TeamCode::VaultChanged
                | TeamCode::UnknownVault
                | TeamCode::NotTeam
                | TeamCode::Damaged
                | TeamCode::NewerFormat => Self::Changed,
                _ => Self::HangarBusy,
            },
            _ => Self::HangarBusy,
        }
    }
}

impl Serialize for VaultError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// Why the shared group of a folder is locked; each reason has at most one action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LockReason {
    /// A solo vault without its key on this computer: "Unlock with the recovery code".
    NeedsCode,
    /// `vault.json` cannot be read; no action.
    Damaged,
    /// A vault this computer knew as a team's now says solo ([`VaultError::Downgraded`]); no
    /// action.
    Downgraded,
}

/// A conflict that was resolved: the note kept and the copy made of the other version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedConflict {
    pub title: String,
    /// Title of the copy; `None` when the other side had deleted the note or both were equal.
    pub copy: Option<String>,
}

/// State of the shared group for one working folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SharedStatus {
    /// Not inside a Git repository (or no git): no shared group.
    Unavailable,
    /// A repository without `.hangar/notes/vault.json`: the action "Share notes through Git".
    Off,
    Locked {
        reason: LockReason,
    },
    /// `vault.json` names another vault than the ones confirmed for this repository, or the record
    /// of them cannot be read ([`VaultError::Unconfirmed`]): locked until the person says yes to
    /// `vault`, the id this status read ([`SharedNotes::accept`]).
    Changed {
        vault: String,
    },
    /// `vault.json` of a newer format: nothing to do here.
    NewerFormat,
    /// A team vault that does not open here now: one line, by `reason`.
    Team {
        reason: TeamReason,
    },
    /// A team vault whose notes open through Hangar. `save` is Hangar's save rule: while it is
    /// not `ok`, a save keeps its text and waits.
    TeamUnlocked {
        save: SaveRule,
        uncommitted: usize,
        ignored: bool,
        unreadable: usize,
        resolved: Vec<ResolvedConflict>,
    },
    Unlocked {
        /// Changes below `.hangar/notes` that are not committed yet.
        uncommitted: usize,
        /// `.gitignore` keeps the folder out of Git.
        ignored: bool,
        /// Note files that do not open here (another key, another vault, damaged, newer).
        unreadable: usize,
        /// Conflicts resolved by this call.
        resolved: Vec<ResolvedConflict>,
    },
}

/// What typing a notes recovery code did. A wrong code is an answer, not an error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum Unlock {
    Unlocked {
        status: SharedStatus,
    },
    /// Well formed, but it does not open this vault's code slot.
    WrongCode,
    /// The checksum does not match.
    Typo,
    /// A team recovery code was typed.
    TeamCode,
}

/// What saving the recovery code as a file did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum SaveCode {
    Saved {
        path: String,
    },
    Cancelled,
    /// The chosen place is inside the repository or another Git work tree; nothing was written.
    InsideRepository,
}

/// One row of the shared list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedNoteRow {
    pub id: String,
    pub title: String,
    /// Unix time in milliseconds, from inside the encryption.
    pub created_at: u64,
    pub updated_at: u64,
    /// A team note sealed with an old key (Hangar's verdict): its origin is uncertain until the
    /// person edits it. Always `false` in a solo vault.
    pub old_key: bool,
    /// The person's own color of the note, kept in Hangar Note's `meta.json` (`looks.rs`), never
    /// in the vault; the default until `looks::with_colors` fills it in.
    pub color: NoteColor,
    /// The note sits on the desktop as a sticky note (`meta.json`, `desk.rs`), which is then its
    /// editor: the notes area brings that one to the front instead of opening the page.
    pub on_desktop: bool,
}

/// An opened shared note. `version` is the SHA-256 of the sealed file as read
/// (`notes::content_version`), which a save hands back. `Debug` leaves the text out.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedNote {
    pub id: String,
    pub title: String,
    pub text: String,
    pub version: String,
    pub created_at: u64,
    pub updated_at: u64,
    /// As [`SharedNoteRow::old_key`].
    pub old_key: bool,
}

impl std::fmt::Debug for SharedNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedNote")
            .field("id", &self.id)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

/// What a save did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "outcome",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Saved {
    /// Written, or nothing to write; `version` is the file's version now.
    Saved { version: String },
    /// The file no longer held the bytes the editor opened (another app saved it meanwhile, or
    /// deleted it): the text went into a new note `<title> (<label>)` instead, and the other
    /// app's version stays as it is. The editor switches to the new note.
    SavedAsCopy {
        id: String,
        title: String,
        version: String,
    },
}

/// A deleted shared note in Hangar Note's own trash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedTrashRow {
    pub id: String,
    pub title: String,
    pub deleted_at: u64,
    /// As [`SharedNoteRow::color`]: a deleted note keeps its entry, so it shows its color here.
    pub color: NoteColor,
}
