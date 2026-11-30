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
//! code, in `vault.json`. Team vaults are recognized and never written. Every write below
//! `.hangar/notes` runs under the exclusive OS lock `<git common dir>/hangar-notes.lock`
//! (contract "shared-vault 1", proposed to Hangar), and a save writes only while the file still
//! holds the bytes the editor opened ([`Saved::SavedAsCopy`] otherwise). Deleting moves the
//! sealed file into Hangar Note's own data folder, `shared/<vault id>/.trash/`. Decrypted text is
//! never written to disk; contents, titles, keys and the code are never logged.

mod conflict;
pub mod format;
pub mod git;
pub mod keychain;
pub mod moves;
mod proctree;
mod store;
mod watch;

#[cfg(test)]
mod tests;

use std::io;

pub use hangar_team_crypto::notes::NotesCryptoError;
use serde::Serialize;

pub use format::{Vault, VaultFile, VaultMode};
pub use git::GitError;
pub use keychain::{KeyStore, KeychainError, MemoryKeyStore, OsKeyStore};
pub use store::{code_path_allowed, SharedNotes, CODE_FILE_EXTENSION, CODE_FILE_NAME};

use crate::fsio::{self, StorageCode};

/// What the window receives for each [`VaultError`]; nothing else of an error reaches it.
pub const NOT_REPOSITORY_CODE: &str = "not-repository";
pub const ALREADY_ON_CODE: &str = "already-on";
pub const NOT_ON_CODE: &str = "not-on";
pub const NO_SETUP_CODE: &str = "no-setup";
pub const LOCKED_CODE: &str = "locked";
pub const DAMAGED_CODE: &str = "damaged";
pub const NEWER_FORMAT_CODE: &str = "newer-format";
pub const TEAM_VAULT_CODE: &str = "team-vault";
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
    /// The lock cannot be taken (no git, git timed out, the git common dir is not local or not
    /// the one located, `HEAD` or `objects` missing): fail closed, nothing written.
    #[error("the shared notes lock cannot be taken")]
    LockUnavailable,
    /// The note file no longer holds the bytes the editor read: nothing was renamed or deleted.
    #[error("the note changed on disk since it was read")]
    Changed,
    #[error("keychain: {0}")]
    Keychain(#[from] KeychainError),
    #[error("git: {0}")]
    Git(#[from] GitError),
    #[error("encryption: {0}")]
    Crypto(#[from] NotesCryptoError),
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
            Self::Git(_) => GIT_CODE,
            Self::Crypto(NotesCryptoError::TooLarge) => StorageCode::TooLarge.as_str(),
            Self::Crypto(_) => CRYPTO_CODE,
            Self::Io { source, .. } => StorageCode::of(source).as_str(),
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
    /// `vault.json` of a newer format: nothing to do here.
    NewerFormat,
    /// A team vault: "open them in Hangar"; never written here.
    Team,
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
}
