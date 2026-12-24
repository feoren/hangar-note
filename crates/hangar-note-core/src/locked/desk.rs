//! Which locked notes lie on the desktop, and where (`locked-desk.json` in the data folder). In a
//! file of its own, since older versions of Hangar Note drop what `meta.json` says about a scope
//! they do not know. Random ids and places only.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use hangar_team_crypto::notes::VaultId;
use serde::{Deserialize, Serialize};

use super::datafile::DataFile;
use super::LockedError;
use crate::fsio::lock;
use crate::meta::Bounds;

pub const DESK_FILE: &str = "locked-desk.json";
/// The windows' labels: `locked-note-<number>`, given out per run. A window never says which note
/// it shows; only this module knows.
pub const STICKY_PREFIX: &str = "locked-note-";
/// Whether a window of this label shows a locked note. Which one, and whether it is on the desktop
/// at all, only [`Desk`] knows.
pub fn is_sticky_label(label: &str) -> bool {
    label
        .strip_prefix(STICKY_PREFIX)
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// More is a file somebody else wrote.
const MAX_STICKIES: usize = 200;

#[derive(Debug, Default, Serialize, Deserialize)]
struct DeskFile {
    #[serde(default)]
    notes: Vec<DeskNote>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct DeskNote {
    vault: String,
    id: String,
    #[serde(default)]
    bounds: Option<Bounds>,
}

/// A sticky note's window.
#[derive(Debug, Clone, PartialEq)]
pub struct Sticky {
    pub label: String,
    pub vault: VaultId,
    pub id: String,
    pub bounds: Option<Bounds>,
}

#[derive(Debug, Default)]
struct Windows {
    next: u64,
    by_label: BTreeMap<String, Sticky>,
}

#[derive(Debug)]
pub(super) struct Desk {
    file: DataFile<DeskFile>,
    windows: Mutex<Windows>,
}

impl Desk {
    /// With the notes that lay on the desktop when the app ended.
    pub(super) fn open(data_dir: &Path) -> Self {
        let file: DataFile<DeskFile> = DataFile::new(
            data_dir.join(DESK_FILE),
            "list of locked notes on the desktop",
        );
        let stored = file.load().unwrap_or_else(|error| {
            eprintln!("hangar-note: {error}");
            DeskFile::default()
        });
        let desk = Self {
            file,
            windows: Mutex::default(),
        };
        for note in stored.notes.into_iter().take(MAX_STICKIES) {
            let id = crate::vault::format::check_id(&note.id);
            if let (Some(vault), Ok(id)) = (VaultId::from_hex(&note.vault), id) {
                desk.enter(vault, id, note.bounds.filter(Bounds::plausible));
            }
        }
        desk
    }

    /// The window of the note, the one it has or a new one.
    fn enter(&self, vault: VaultId, id: String, bounds: Option<Bounds>) -> Sticky {
        let mut windows = lock(&self.windows);
        if let Some(there) = windows
            .by_label
            .values()
            .find(|sticky| sticky.vault == vault && sticky.id == id)
        {
            return there.clone();
        }
        windows.next += 1;
        let sticky = Sticky {
            label: format!("{STICKY_PREFIX}{}", windows.next),
            vault,
            id,
            bounds,
        };
        windows
            .by_label
            .insert(sticky.label.clone(), sticky.clone());
        sticky
    }

    pub(super) fn add(&self, vault: VaultId, id: &str) -> Sticky {
        let sticky = self.enter(vault, id.to_owned(), None);
        self.write();
        sticky
    }

    pub(super) fn all(&self) -> Vec<Sticky> {
        lock(&self.windows).by_label.values().cloned().collect()
    }

    pub(super) fn of(&self, label: &str) -> Option<Sticky> {
        lock(&self.windows).by_label.get(label).cloned()
    }

    pub(super) fn label_of(&self, vault: &VaultId, id: &str) -> Option<String> {
        lock(&self.windows)
            .by_label
            .values()
            .find(|sticky| sticky.vault == *vault && sticky.id == id)
            .map(|sticky| sticky.label.clone())
    }

    /// The window goes on with another note: the second one a save made.
    pub(super) fn change(&self, label: &str, id: &str) {
        if let Some(sticky) = lock(&self.windows).by_label.get_mut(label) {
            id.clone_into(&mut sticky.id);
        }
        self.write();
    }

    pub(super) fn remove(&self, label: &str) -> bool {
        let gone = lock(&self.windows).by_label.remove(label).is_some();
        if gone {
            self.write();
        }
        gone
    }

    /// Remembers where the windows are.
    pub(super) fn place(&self, places: &[(String, Bounds)]) {
        let mut changed = false;
        {
            let mut windows = lock(&self.windows);
            for (label, bounds) in places.iter().filter(|(_, bounds)| bounds.plausible()) {
                if let Some(sticky) = windows.by_label.get_mut(label) {
                    changed |= sticky.bounds != Some(*bounds);
                    sticky.bounds = Some(*bounds);
                }
            }
        }
        if changed {
            self.write();
        }
    }

    /// A failure costs a place on the desktop, never a note.
    fn write(&self) {
        let notes = self
            .all()
            .into_iter()
            .map(|sticky| DeskNote {
                vault: sticky.vault.to_hex(),
                id: sticky.id,
                bounds: sticky.bounds,
            })
            .collect();
        let written: Result<(), LockedError> = self.file.change(|file| {
            file.notes = notes;
            Ok(())
        });
        if let Err(error) = written {
            eprintln!("hangar-note: {error}");
        }
    }
}
