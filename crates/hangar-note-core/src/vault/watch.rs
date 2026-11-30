//! Changes another program makes to the shared notes of a shown project (ADR 0021, event
//! `shared-changed`): Hangar saves a note, `git pull` or a checkout replaces files. The same light
//! poll as for the private notes (`crate::watch`): once per [`crate::watch::POLL_INTERVAL`] the
//! state (modification time and length) of `vault.json` and every note file of each watched
//! project is taken and compared with the last look.
//!
//! - Only projects with a `vault.json` that a status call showed are watched, at most
//!   [`MAX_WATCHED_PROJECTS`]; a project whose status is off or unavailable is dropped.
//! - Own writes are not news: every hold of the repository lock compares the folder before and
//!   after the write and records the states it left; a difference matching them is skipped.
//! - Debounced: a project is reported once a poll finds no further change after one that did, or
//!   after [`MAX_PENDING_POLLS`] polls of steady change (a long checkout), so a pull that writes
//!   many files gives one event, not one per file.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use super::format::{note_id_of, VAULT_FILE};
use super::store::MAX_NOTES;
use crate::watch::state_of;

/// Projects watched at most; the one shown longest ago goes first.
pub const MAX_WATCHED_PROJECTS: usize = 32;
/// A project changing on every poll is reported after this many polls anyway.
pub const MAX_PENDING_POLLS: u8 = 3;
/// Folder entries one look reads at most.
const MAX_ENTRIES: usize = 4 * MAX_NOTES;

/// The state of every watched file of a notes folder.
pub(super) type Snapshot = BTreeMap<PathBuf, String>;

/// One watched project.
#[derive(Debug)]
pub(super) struct Watched {
    /// The scope key the window knows the project by.
    pub key: String,
    files: Snapshot,
    /// States this app's own writes left, per file (`None`: it removed the file).
    own: HashMap<PathBuf, Option<String>>,
    /// Polls since a change was seen and not reported yet.
    pending: u8,
    /// Order of the last status, for dropping the oldest.
    shown: u64,
}

/// `vault.json` and the note files of `dir`: regular files only, never a link, at most
/// [`MAX_NOTES`] notes from at most [`MAX_ENTRIES`] entries.
pub(super) fn snapshot(dir: &Path) -> Snapshot {
    let mut files = Snapshot::new();
    let vault = dir.join(VAULT_FILE);
    if let Some(state) = state_of(&vault) {
        files.insert(vault, state);
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return files;
    };
    let mut notes: Vec<PathBuf> = entries
        .take(MAX_ENTRIES)
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| note_id_of(name).is_some())
        })
        .map(|entry| entry.path())
        .collect();
    notes.sort();
    notes.truncate(MAX_NOTES);
    for path in notes {
        if let Some(state) = state_of(&path) {
            files.insert(path, state);
        }
    }
    files
}

/// The files whose state differs between two looks, with the state now.
fn differences(before: &Snapshot, after: &Snapshot) -> Vec<(PathBuf, Option<String>)> {
    let mut changed: Vec<(PathBuf, Option<String>)> = after
        .iter()
        .filter(|(path, state)| before.get(*path) != Some(*state))
        .map(|(path, state)| (path.clone(), Some(state.clone())))
        .collect();
    changed.extend(
        before
            .keys()
            .filter(|path| !after.contains_key(*path))
            .map(|path| (path.clone(), None)),
    );
    changed
}

/// The watched projects of one store, by notes folder.
#[derive(Debug, Default)]
pub(super) struct Watches {
    projects: HashMap<PathBuf, Watched>,
    counter: u64,
}

impl Watches {
    /// A status showed the project with a vault: watched from now on, its state taken as the
    /// starting point when new.
    pub fn show(&mut self, dir: &Path, key: String) {
        self.counter += 1;
        let shown = self.counter;
        if let Some(watched) = self.projects.get_mut(dir) {
            watched.key = key;
            watched.shown = shown;
            return;
        }
        if self.projects.len() >= MAX_WATCHED_PROJECTS {
            if let Some(oldest) = self
                .projects
                .iter()
                .min_by_key(|(_, watched)| watched.shown)
                .map(|(dir, _)| dir.clone())
            {
                self.projects.remove(&oldest);
            }
        }
        self.projects.insert(
            dir.to_path_buf(),
            Watched {
                key,
                files: snapshot(dir),
                own: HashMap::new(),
                pending: 0,
                shown,
            },
        );
    }

    /// A status found no vault (or no repository): not watched any more.
    pub fn hide(&mut self, dir: &Path) {
        self.projects.remove(dir);
    }

    pub fn is_watched(&self, dir: &Path) -> bool {
        self.projects.contains_key(dir)
    }

    /// Records what an own write changed between `before` and `after` (both taken under the
    /// repository lock, around the write).
    pub fn own(&mut self, dir: &Path, before: &Snapshot, after: &Snapshot) {
        if let Some(watched) = self.projects.get_mut(dir) {
            watched.own.extend(differences(before, after));
        }
    }

    /// One poll: the keys of the projects to report now (debounced).
    pub fn poll(&mut self) -> Vec<String> {
        let mut report = Vec::new();
        for (dir, watched) in &mut self.projects {
            let now = snapshot(dir);
            let mut news = false;
            for (path, state) in differences(&watched.files, &now) {
                match watched.own.remove(&path) {
                    Some(own) if own == state => {}
                    _ => news = true,
                }
            }
            watched.files = now;
            if news {
                watched.pending = watched.pending.saturating_add(1);
                if watched.pending >= MAX_PENDING_POLLS {
                    watched.pending = 0;
                    report.push(watched.key.clone());
                }
            } else if watched.pending > 0 {
                watched.pending = 0;
                report.push(watched.key.clone());
            }
        }
        report.sort();
        report
    }
}
