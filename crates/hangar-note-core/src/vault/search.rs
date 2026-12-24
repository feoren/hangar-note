//! Searching the shared project notes (ADR 0021 and ADR 0022, "Search"): the notes area's search
//! and the quick search find shared notes too, but only of the projects whose notes a status
//! opened in this run, and without anything a search alone would start:
//!
//! - Never unlocked here: a solo vault counts only with the key ring this run holds already
//!   (never read from the keychain for a search); a team vault only while the scan cache holds
//!   its notes for the run of Hangar a status saw ([`SharedNotes::cached_scan`]).
//! - No git and no Hangar: the project comes from what a status located; `team/open` is never
//!   called. A team vault is searched by its titles only, as the scan cache holds them: its texts
//!   would need every file sent to Hangar in batches of 64 files, at most one `team/open` at a
//!   time, beside the person's saves and within Hangar's rates (its ADR 0036).
//! - A solo vault's notes are opened here, one file after the other, within [`MAX_SEARCH_FILES`]
//!   and [`MAX_SEARCH_BYTES`] for one search over all vaults. Every plaintext and its copies
//!   for the search live in wiped buffers (`Zeroizing`) only for the look at that note; nothing is written
//!   to disk and no index is kept. A hit carries its title and one excerpt, as a private one.
//!
//! Hits are ordered as private ones: title hits first, then the newest; at most
//! [`MAX_SHARED_HITS`].

use std::path::{Path, PathBuf};

use serde::Serialize;
use zeroize::Zeroizing;

use super::format::{check_id, VaultFile};
use super::git;
use super::looks::scope_of;
use super::store::{note_file, read_file, stamp, Keys, Open, TeamKeys};
use super::{SharedNotes, SharedStatus, VaultError};
use crate::fsio::lock;
use crate::images::without_images;
use crate::meta::{MetaStore, NoteColor};
use crate::notes::{self, excerpt_in, validate_query, MAX_SEARCH_RESULTS};
use crate::quick_search::project_name;

/// Projects the search remembers at most, as many as are watched; the one opened longest ago
/// goes first.
pub const MAX_SEARCHABLE: usize = super::watch::MAX_WATCHED_PROJECTS;
/// Hits one search answers at most, as for private notes.
pub const MAX_SHARED_HITS: usize = MAX_SEARCH_RESULTS;
/// Note files one search opens at most over all solo vaults.
pub const MAX_SEARCH_FILES: usize = 2000;
/// Sealed bytes one search opens at most over all solo vaults.
pub const MAX_SEARCH_BYTES: u64 = 32 * 1024 * 1024;

/// One shared note a search found. `Debug` leaves the title and the excerpt out.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedHit {
    /// The scope key of the working folder, which the window opens the note by.
    pub folder_key: String,
    pub id: String,
    pub title: String,
    /// The last part of the project's folder, never the path.
    pub project: String,
    /// Where the text matched; empty for a title found in a team vault (titles only).
    pub excerpt: String,
    pub updated_at: u64,
    pub color: NoteColor,
    /// The note lies on the desktop as a shared sticky note (ADR 0025, the filter `open:`).
    pub on_desktop: bool,
    /// The title matched: such hits come first.
    #[serde(skip)]
    pub in_title: bool,
}

impl std::fmt::Debug for SharedHit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedHit")
            .field("folder_key", &self.folder_key)
            .field("id", &self.id)
            .field("in_title", &self.in_title)
            .finish_non_exhaustive()
    }
}

/// A note that matched, before its project and color are added.
struct Found {
    id: String,
    title: String,
    excerpt: String,
    updated_at: u64,
    in_title: bool,
}

/// What one search may still open.
pub(super) struct Budget {
    pub files: usize,
    pub bytes: u64,
}

impl SharedNotes {
    /// Remembers after a status whether `folder`'s shared notes are open now, so a search may look
    /// into them, or forgets it.
    pub(super) fn note_searchable(&self, folder: &Path, status: &SharedStatus) {
        let Ok(key) = notes::folder_key(&notes::NoteFolder::at(folder)) else {
            return;
        };
        let open = matches!(
            status,
            SharedStatus::Unlocked { .. } | SharedStatus::TeamUnlocked { .. }
        );
        let mut state = lock(&self.state);
        let list = &mut state.searchable;
        list.retain(|(known, _)| *known != key);
        if open {
            list.push((key, folder.to_path_buf()));
            let extra = list.len().saturating_sub(MAX_SEARCHABLE);
            list.drain(..extra);
        }
    }

    /// The vault of `folder` opened for a search: the project located earlier in this run and the
    /// ring this run holds, or a team vault with the client; `None` for anything else.
    fn open_for_search(&self, folder: &Path) -> Option<Open> {
        let project = self.cached_project(folder)?;
        let Ok(Some(VaultFile::Known(vault))) = Self::read_vault(&project) else {
            return None;
        };
        // A search decides nothing: only what the person confirmed is looked into.
        if !self.is_confirmed(&project, &vault.vault) {
            return None;
        }
        let keys = if vault.is_team() {
            Keys::Team(TeamKeys {
                client: self.team.clone()?,
                folder: folder.to_path_buf(),
                record: None,
            })
        } else if self.team_marked(&vault.vault).unwrap_or(true) {
            // Known here as a team's (`team.rs`); a record that cannot be checked counts as one.
            return None;
        } else {
            Keys::Solo(self.cached_ring(&vault.vault)?)
        };
        Some(Open {
            vault,
            keys,
            project,
            untitled: self.untitled(),
        })
    }

    /// The shared notes that match `query` (as the private search takes it: trimmed, without
    /// regard to case) in every project whose notes are open in this run and whose scope key
    /// `resolve` still names the same folder (the window may open it). A query the private search
    /// refuses finds nothing here; a vault that cannot be read now is left out.
    pub fn search(
        &self,
        query: &str,
        meta: &MetaStore,
        resolve: impl Fn(&str) -> Option<PathBuf>,
    ) -> Vec<SharedHit> {
        let budget = Budget {
            files: MAX_SEARCH_FILES,
            bytes: MAX_SEARCH_BYTES,
        };
        self.search_within(query, meta, resolve, budget)
    }

    /// [`Self::search`] with the files and sealed bytes it may open over all solo vaults.
    pub(super) fn search_within(
        &self,
        query: &str,
        meta: &MetaStore,
        resolve: impl Fn(&str) -> Option<PathBuf>,
        mut budget: Budget,
    ) -> Vec<SharedHit> {
        let Ok(Some(query)) = validate_query(query) else {
            return Vec::new();
        };
        let searchable = lock(&self.state).searchable.clone();
        let mut hits = Vec::new();
        // The project shown last first, so a budget that runs out spares it.
        for (key, folder) in searchable.iter().rev() {
            let same = resolve(key).is_some_and(|now| git::path_key(&now) == git::path_key(folder));
            if !same {
                continue;
            }
            let Some(open) = self.open_for_search(folder) else {
                continue;
            };
            let found = match &open.keys {
                Keys::Solo(_) => self.search_texts(&open, &query, &mut budget),
                Keys::Team(_) => self.search_titles(&open, &query),
            };
            let found = match found {
                Ok(found) => found,
                Err(error) => {
                    eprintln!("hangar-note: shared notes not searched: {}", error.code());
                    continue;
                }
            };
            let scope = scope_of(&open.vault.vault);
            let project = project_name(folder);
            hits.extend(found.into_iter().map(|found| {
                let look = meta.get(&scope, &found.id);
                SharedHit {
                    color: look.color,
                    on_desktop: look.open,
                    folder_key: key.clone(),
                    id: found.id,
                    title: found.title,
                    project: project.clone(),
                    excerpt: found.excerpt,
                    updated_at: found.updated_at,
                    in_title: found.in_title,
                }
            }));
        }
        hits.sort_by(|a, b| {
            b.in_title
                .cmp(&a.in_title)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
        hits.truncate(MAX_SHARED_HITS);
        hits
    }

    /// A team vault: the titles the scan cache holds for this run of Hangar, nothing opened.
    fn search_titles(&self, open: &Open, query: &str) -> Result<Vec<Found>, VaultError> {
        Ok(self
            .cached_scan(open)?
            .into_iter()
            .filter(|note| note.meta.title.to_lowercase().contains(query))
            .map(|note| Found {
                id: note.id,
                title: note.meta.title,
                excerpt: String::new(),
                updated_at: note.meta.updated,
                in_title: true,
            })
            .collect())
    }

    /// A solo vault: each note opened with the ring of this run, looked at and wiped.
    fn search_texts(
        &self,
        open: &Open,
        query: &str,
        budget: &mut Budget,
    ) -> Result<Vec<Found>, VaultError> {
        let mut found = Vec::new();
        for (id, path) in Self::note_files(&open.project.dir)? {
            if budget.files == 0 {
                break;
            }
            let Some((_, len)) = stamp(&path) else {
                continue;
            };
            if len > budget.bytes || !Self::header_usable(open, &path) {
                continue;
            }
            budget.files -= 1;
            budget.bytes -= len;
            let Ok(Some(bytes)) = read_file(&path) else {
                continue;
            };
            let Ok(plain) = Self::decrypt(open, &id, &bytes) else {
                continue;
            };
            let in_title = Zeroizing::new(plain.meta.title.to_lowercase()).contains(query);
            // An image is found by its alternative text, never by its address (ADR 0038).
            let shown = Zeroizing::new(without_images(&plain.body).into_owned());
            let lower = Zeroizing::new(shown.to_lowercase());
            if !in_title && !lower.contains(query) {
                continue;
            }
            found.push(Found {
                excerpt: excerpt_in(&shown, &lower, query),
                id,
                title: plain.meta.title.clone(),
                updated_at: plain.meta.updated,
                in_title,
            });
        }
        Ok(found)
    }

    /// The note a search hit names, checked again before it opens: a canonical id, a project whose
    /// notes are open in this run under that scope key, and a note file there. Answers the id.
    pub fn search_target(
        &self,
        folder_key: &str,
        folder: &Path,
        id: &str,
    ) -> Result<String, VaultError> {
        let id = check_id(id)?;
        let listed = lock(&self.state)
            .searchable
            .iter()
            .any(|(key, known)| key == folder_key && git::path_key(known) == git::path_key(folder));
        if !listed {
            return Err(VaultError::UnknownNote);
        }
        let project = self.cached_project(folder).ok_or(VaultError::UnknownNote)?;
        stamp(&note_file(&project.dir, &id)).ok_or(VaultError::UnknownNote)?;
        Ok(id)
    }
}
