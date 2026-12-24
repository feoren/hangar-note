//! The overview behind the notes area's "Team" level (ADR 0022, "Team level"): for one project
//! folder, whether its shared notes are a team's and, while they open through Hangar, their rows.
//! It only reads. Unlike a status ([`SharedNotes::status`]) it never resolves or stages a Git
//! conflict, never re-encrypts a note, never runs `git status` (which may refresh the index),
//! never asks the keychain, and never enters the folder into the watch list or the search; the
//! backend's command brings no sticky note back onto the desktop either.
//!
//! What it shares with a status, and why that is safe:
//! - the project located for the folder (`State::projects`): git's answer about where the main
//!   worktree and the git common dir are, the same for every caller; every write asks git for the
//!   common dir again under the lock (`SharedNotes::lock_path`);
//! - the verdicts of the scan (`State::meta`), keyed by the file's stamp, the vault and the count
//!   of Hangar's team changes: a later status of the same folder takes from it exactly what
//!   Hangar answered for the same bytes in the same team state, and asks Hangar for any other;
//! - Hangar's interest in the team state (`TeamClient::status`) and a `busy` hold-back, which are
//!   about Hangar, not about the folder.

use std::path::Path;

use serde::Serialize;

use super::format::{Vault, VaultFile};
use super::looks::with_looks;
use super::store::{folder_path, title_error, Keys, Open, TeamKeys};
use super::{SaveRule, SharedNoteRow, SharedNotes, TeamReason, VaultError};
use crate::meta::MetaStore;
use crate::notes;

/// What the "Team" level shows of one project folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TeamOverview {
    /// The folder's shared notes are no team's: no repository, no `vault.json`, a solo vault, a
    /// damaged one or one of a newer format. Nothing past `vault.json` was read.
    NotTeam,
    /// A team's notes that do not open here now: the "Shared" group's line, by `reason`.
    Team { reason: TeamReason },
    /// A team's notes, open through Hangar: the rows of the "Shared" group, and Hangar's save
    /// rule and the count of files that do not open, as in the status.
    TeamUnlocked {
        save: SaveRule,
        unreadable: usize,
        notes: Vec<SharedNoteRow>,
    },
    /// A team's notes whose files could not be read for a reason other than Hangar: the code of
    /// that error, as a list that fails gives it.
    TeamFailed { error: &'static str },
}

impl SharedNotes {
    /// The overview of `folder` for the "Team" level, reading only (module documentation).
    /// `untitled` is the title shown for a note whose own one the app would refuse; it is used
    /// for this answer only: it never becomes the store's, and the scan cache keeps no title for
    /// such a note, only the mark (`CachedMeta::untitled`), so no later reader or copy takes it.
    pub fn team_overview(
        &self,
        meta: &MetaStore,
        folder: &Path,
        untitled: &str,
    ) -> Result<TeamOverview, VaultError> {
        let untitled = notes::validate_title(untitled).map_err(title_error)?;
        let folder = folder_path(folder)?;
        let Some(project) = self.locate(folder)? else {
            return Ok(TeamOverview::NotTeam);
        };
        // The checks of every other read: the folder real and inside the main worktree, the file
        // regular and of bounded size; the mode decides before anything else is asked.
        let vault: Vault = match Self::read_vault(&project)? {
            Some(VaultFile::Known(vault)) if vault.is_team() => vault,
            _ => return Ok(TeamOverview::NotTeam),
        };
        let line = |reason| Ok(TeamOverview::Team { reason });
        // The overview records nothing, so a first vault opens without becoming the repository's,
        // under the same condition as there: it opens every note (`bound.rs`).
        let first = !self.is_confirmed(&project, &vault.vault);
        if first && !self.is_first(&project) {
            return line(TeamReason::Changed);
        }
        let (client, save) = match self.team_gate(folder, &vault) {
            Ok(gate) => gate,
            Err(reason) => return line(reason),
        };
        let open = Open {
            vault,
            keys: Keys::Team(TeamKeys {
                client,
                folder: folder.to_path_buf(),
                record: None,
            }),
            project,
            untitled,
        };
        let (scanned, unreadable) = match self.scan(&open) {
            Ok(scan) => scan,
            Err(VaultError::Hangar(error)) => return line(TeamReason::of(&error)),
            Err(error) => {
                return Ok(TeamOverview::TeamFailed {
                    error: error.code(),
                })
            }
        };
        if first && unreadable > 0 {
            return line(TeamReason::Changed);
        }
        let mut rows = Self::rows(scanned);
        with_looks(meta, &open.vault.vault, &mut rows);
        Ok(TeamOverview::TeamUnlocked {
            save,
            unreadable,
            notes: rows,
        })
    }
}
