//! Hangar Note's own data about each note (ADR 0002): its color and, as a sticky note, its place,
//! size, whether it is on the desktop and kept on top. Kept in `meta.json` in Hangar Note's data
//! folder, never in Hangar's index files, keyed by scope key and note ID:
//!
//! ```json
//! { "version": 1, "notes": { "general": { "<id>": { "color": "mint", "bounds": null,
//!   "open": false, "onTop": false } } } }
//! ```
//!
//! `"seeThrough": true` is added only for a sticky note that turns see-through (ADR 0018), and
//! `"projectOnly": true` only for one that shows only while its project is active in Hangar
//! (ADR 0028), `"onlyProgram": "excel.exe"` only for one pinned to a program (ADR 0052).
//! `"card": { "x": 40.0, "y": 12.5, "z": 3 }` is added only for a note whose card was
//! placed by hand in the paper look (ADR 0039), and `"tabs": { "group": 1, "order": 0, "tab": 1,
//! "active": true }` only while the note is one tab of a sticky window (ADR 0043).
//!
//! `color` is always one of the eight colors of ADR 0001; a newer color of the note lies beside it
//! as `"shade": "teal"` or `"shade": "#1188aa"` (ADR 0041, `color.rs`).
//!
//! Every change is written atomically. A corrupt or newer file is set aside and the defaults
//! apply, so a broken `meta.json` costs colors and places, never a note. An entry of a note that
//! was deleted stays, so a restored note keeps its color.
//!
//! How the store treats an unreadable file is fixed when it opens ([`MetaWrites`]): while the
//! notes are read only it leaves such a file where it is until its first change, because the
//! writer of the notes most likely holds the same `meta.json` (ADR 0009, read-only).
//!
//! More than one process may keep the same file, each with its own copy in memory (a read-only
//! start beside the writer, a build of another version). So every change reads the file anew
//! under `.meta.json.lock` beside it, a short OS lock every writer takes, and replaces only the
//! one entry it changes, with the fields the change sets: no process writes back the colors,
//! places or flags another one changed meanwhile.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;

use crate::fsio::{
    lock, lock_path_beside, read_capped, set_aside, take_lock, try_set_aside, write_atomic,
    StorageCode,
};

pub const META_FILE: &str = "meta.json";
pub const META_VERSION: u32 = 1;
/// The farthest a card lies from the corner of its board, in logical pixels.
pub const MAX_CARD_POSITION: f64 = 100_000.0;
/// Larger remembered sides are taken for garbage, not for a huge screen.
pub const MAX_SIDE: f64 = 16_384.0;
/// Room for tens of thousands of entries of about 150 bytes each.
const MAX_META_BYTES: usize = 16 * 1024 * 1024;
/// How long a change waits for the other app's read-modify-write of the file; that takes a few
/// milliseconds, so running out means the other app hangs, and the change fails with `io`.
pub const META_LOCK_WAIT: Duration = Duration::from_secs(2);
const META_LOCK_RETRY: Duration = Duration::from_millis(5);

pub use crate::color::NoteColor;
use crate::program::ProgramName;

/// A window's place in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Bounds {
    /// Finite, with a size above zero and at most [`MAX_SIDE`]; anything else is garbage.
    pub fn plausible(&self) -> bool {
        let finite = [self.x, self.y, self.width, self.height]
            .iter()
            .all(|v| v.is_finite());
        finite
            && self.width > 0.0
            && self.height > 0.0
            && self.width <= MAX_SIDE
            && self.height <= MAX_SIDE
            && self.x.abs() <= 10.0 * MAX_SIDE
            && self.y.abs() <= 10.0 * MAX_SIDE
    }
}

/// Where a note's card lies in the paper look (ADR 0039): logical pixels from the corner of the
/// board, and its place in the pile, higher on top.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CardPlace {
    pub x: f64,
    pub y: f64,
    pub z: u32,
}

impl CardPlace {
    /// Both sides finite and from 0 to [`MAX_CARD_POSITION`].
    pub fn plausible(&self) -> bool {
        // A comparison with NaN is false, so this holds for finite numbers only.
        [self.x, self.y]
            .iter()
            .all(|side| (0.0..=MAX_CARD_POSITION).contains(side))
    }
}

/// A note's place among the tabs of one sticky window (ADR 0043): the window's `group`, the
/// position in it, the number the window's view names the tab by, and whether it is the shown one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabPlace {
    pub group: u32,
    pub order: u32,
    pub tab: u32,
    pub active: bool,
}

/// A stored tab place, `None` for whatever is none, as for a card: the note then simply opens as
/// its own window.
fn lenient_tabs<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<TabPlace>, D::Error> {
    let raw = Box::<RawValue>::deserialize(deserializer)?;
    Ok(serde_json::from_str(raw.get()).unwrap_or_default())
}

/// A stored program name, `None` for whatever is none, as for a card.
fn lenient_program<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ProgramName>, D::Error> {
    let raw = Box::<RawValue>::deserialize(deserializer)?;
    let name: Option<String> = serde_json::from_str(raw.get()).unwrap_or_default();
    Ok(name.as_deref().and_then(ProgramName::parse))
}

/// A stored card place, `None` for whatever is none: read apart from the rest of the entry, so a
/// broken one (even a number no float holds) never costs the note's color or window.
fn lenient_card<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<CardPlace>, D::Error> {
    let raw = Box::<RawValue>::deserialize(deserializer)?;
    let card: Option<CardPlace> = serde_json::from_str(raw.get()).unwrap_or_default();
    Ok(card.filter(CardPlace::plausible))
}

/// What Hangar Note keeps about one note. Deliberately not serializable: `meta.json` writes a
/// [`StoredLook`], whose `color` is only the classic base, and a window that got that form would
/// show the wrong color (ADR 0041). Whatever leaves the core takes the fields it needs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NoteLook {
    /// The exact color; the file keeps it in two fields (`color.rs`).
    pub color: NoteColor,
    pub bounds: Option<Bounds>,
    /// The note sits on the desktop as a sticky note; reopened on the next start.
    pub open: bool,
    pub on_top: bool,
    /// The sticky note turns see-through while the pointer is elsewhere and it has no focus
    /// (ADR 0018). Written only when on, so the entries of every other note stay as they were.
    pub see_through: bool,
    /// The sticky note of a project's note shows only while Hangar's active session works in that
    /// project (ADR 0028). Written only when on, like `seeThrough`; an older build drops it on its
    /// next change of the file, and the note then simply shows, as it did before.
    pub project_only: bool,
    /// The sticky note shows only while this program is in front (ADR 0052); never together with
    /// `project_only`. Written only when set; an older build drops it, and the note then simply
    /// shows.
    pub only_program: Option<ProgramName>,
    /// The sticky note is rolled up to its title bar (ADR 0034). Written only when on, like
    /// `seeThrough`; an older build drops it on its next change of the file, and the note then
    /// shows at its full height, which `bounds` keeps for exactly that reason.
    pub rolled_up: bool,
    /// Where the note's card lies in the paper look (ADR 0039). Written only when set; an older
    /// build drops it on its next change of the file, and the card then lies in the columns.
    pub card: Option<CardPlace>,
    /// The note is one tab of a sticky window (ADR 0043). Written only while it is; an older
    /// build drops it, and the notes open as separate windows.
    pub tabs: Option<TabPlace>,
}

/// A sticky note follows one rule at a time (ADR 0052): these set them.
impl NoteLook {
    /// Shows it only with `program`, or without that rule with `None`.
    pub fn pin_to(&mut self, program: Option<ProgramName>) {
        self.only_program = program;
        if program.is_some() {
            self.project_only = false;
        }
    }

    pub fn follow_project(&mut self, follow: bool) {
        self.project_only = follow;
        if follow {
            self.only_program = None;
        }
    }

    pub fn always_show(&mut self) {
        self.project_only = false;
        self.only_program = None;
    }
}

/// [`NoteLook`] as the file holds it; used by [`MetaFile`] alone.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredLook {
    #[serde(default, deserialize_with = "crate::color::lenient")]
    color: NoteColor,
    /// The exact color where `color` holds its classic base only; builds up to 0.9 drop it.
    #[serde(
        default,
        deserialize_with = "crate::color::lenient_exact",
        skip_serializing_if = "Option::is_none"
    )]
    shade: Option<String>,
    #[serde(default)]
    bounds: Option<Bounds>,
    #[serde(default)]
    open: bool,
    #[serde(default)]
    on_top: bool,
    #[serde(default, skip_serializing_if = "is_off")]
    see_through: bool,
    #[serde(default, skip_serializing_if = "is_off")]
    project_only: bool,
    #[serde(
        default,
        deserialize_with = "lenient_program",
        skip_serializing_if = "Option::is_none"
    )]
    only_program: Option<ProgramName>,
    #[serde(default, skip_serializing_if = "is_off")]
    rolled_up: bool,
    #[serde(
        default,
        deserialize_with = "lenient_card",
        skip_serializing_if = "Option::is_none"
    )]
    card: Option<CardPlace>,
    #[serde(
        default,
        deserialize_with = "lenient_tabs",
        skip_serializing_if = "Option::is_none"
    )]
    tabs: Option<TabPlace>,
}

impl From<StoredLook> for NoteLook {
    fn from(stored: StoredLook) -> Self {
        Self {
            color: NoteColor::restored(stored.color, stored.shade.as_deref()),
            bounds: stored.bounds,
            open: stored.open,
            on_top: stored.on_top,
            see_through: stored.see_through,
            project_only: stored.project_only,
            only_program: stored.only_program,
            rolled_up: stored.rolled_up,
            card: stored.card,
            tabs: stored.tabs,
        }
    }
}

impl From<NoteLook> for StoredLook {
    fn from(look: NoteLook) -> Self {
        let (color, shade) = look.color.stored();
        Self {
            color,
            shade,
            bounds: look.bounds,
            open: look.open,
            on_top: look.on_top,
            see_through: look.see_through,
            project_only: look.project_only,
            only_program: look.only_program,
            rolled_up: look.rolled_up,
            card: look.card,
            tabs: look.tabs,
        }
    }
}

fn is_off(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct MetaFile {
    version: u32,
    /// Scope key, then note ID.
    #[serde(default, with = "stored_looks")]
    notes: BTreeMap<String, BTreeMap<String, NoteLook>>,
}

/// The entries of [`MetaFile`], each read and written as a [`StoredLook`].
mod stored_looks {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Deserializer, Serializer};

    use super::{NoteLook, StoredLook};

    type Looks = BTreeMap<String, BTreeMap<String, NoteLook>>;

    pub fn serialize<S: Serializer>(looks: &Looks, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(looks.iter().map(|(scope, notes)| {
            let stored: BTreeMap<&String, StoredLook> = notes
                .iter()
                .map(|(id, look)| (id, StoredLook::from(*look)))
                .collect();
            (scope, stored)
        }))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Looks, D::Error> {
        let stored = BTreeMap::<String, BTreeMap<String, StoredLook>>::deserialize(deserializer)?;
        Ok(stored
            .into_iter()
            .map(|(scope, notes)| {
                let looks = notes
                    .into_iter()
                    .map(|(id, look)| (id, NoteLook::from(look)))
                    .collect();
                (scope, looks)
            })
            .collect())
    }
}

impl Default for MetaFile {
    fn default() -> Self {
        Self {
            version: META_VERSION,
            notes: BTreeMap::new(),
        }
    }
}

/// How a store treats an unreadable file, decided once when it opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetaWrites {
    /// The notes are writable: an unreadable file is set aside at once.
    Allowed,
    /// The notes are read only, but places and desktop flags are the app's own data and keep
    /// being written: an unreadable file stays until a change finds it, which sets it aside
    /// before writing.
    Deferred,
}

impl MetaWrites {
    /// The writes of a store whose notes are `writable` or not.
    pub fn for_access(writable: bool) -> Self {
        if writable {
            Self::Allowed
        } else {
            Self::Deferred
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MetaError {
    #[error("Invalid window bounds")]
    InvalidBounds,
    /// A place outside the board or none at all, or too many places in one call.
    #[error("Invalid card place")]
    InvalidCard,
    /// Shown and logged without the path (security review B3).
    #[error("{}", crate::fsio::storage_log_io(path, source))]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl MetaError {
    /// The fixed code of a failed write; the path stays in the log (`NotesError::storage_code`).
    pub fn storage_code(&self) -> Option<StorageCode> {
        match self {
            Self::Io { source, .. } => Some(StorageCode::of(source)),
            Self::InvalidBounds | Self::InvalidCard => None,
        }
    }

    /// The fixed code of every variant (security review B4).
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io { source, .. } => StorageCode::of(source).as_str(),
            Self::InvalidBounds | Self::InvalidCard => crate::notes::INVALID_CODE,
        }
    }
}

impl Serialize for MetaError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// The entries in memory, written through on every change over the file as it is then.
#[derive(Debug)]
pub struct MetaStore {
    path: PathBuf,
    /// `.meta.json.lock`: held across each read-modify-write, so the other app's change cannot
    /// fall between the read and the write.
    lock_path: PathBuf,
    /// The entries as last read or written.
    entries: Mutex<MetaFile>,
}

/// What a read of `meta.json` found.
enum OnDisk {
    Valid(MetaFile),
    Missing,
    /// Corrupt, newer, empty or oversized: never written over unseen.
    Unreadable,
    /// The read itself failed (rights, a disk error); logged. Nothing is written over such a
    /// file: its content is unknown, so a copy from memory could drop what another process wrote.
    Failed(io::Error),
}

fn read_disk(path: &Path) -> OnDisk {
    match read_capped(path, MAX_META_BYTES) {
        Ok(Some(bytes)) => match serde_json::from_slice::<MetaFile>(&bytes) {
            Ok(mut file) if file.version == META_VERSION => {
                for look in file.notes.values_mut().flat_map(|notes| notes.values_mut()) {
                    clean(look);
                }
                OnDisk::Valid(file)
            }
            _ => OnDisk::Unreadable,
        },
        Ok(None) => OnDisk::Unreadable,
        Err(error) if error.kind() == io::ErrorKind::NotFound => OnDisk::Missing,
        Err(error) => {
            eprintln!(
                "hangar-note: not read: {}",
                crate::fsio::storage_log_io(path, &error)
            );
            OnDisk::Failed(error)
        }
    }
}

fn entry(file: &MetaFile, scope: &str, id: &str) -> Option<NoteLook> {
    file.notes
        .get(scope)
        .and_then(|notes| notes.get(id))
        .copied()
}

fn put(file: &mut MetaFile, scope: &str, id: &str, look: NoteLook) {
    file.notes
        .entry(scope.to_owned())
        .or_default()
        .insert(id.to_owned(), look);
}

/// Whether the file may hold a changed entry.
fn check(look: &NoteLook) -> Result<(), MetaError> {
    if look.bounds.is_some_and(|b| !b.plausible()) {
        return Err(MetaError::InvalidBounds);
    }
    if look.card.is_some_and(|card| !card.plausible()) {
        return Err(MetaError::InvalidCard);
    }
    Ok(())
}

fn clean(look: &mut NoteLook) {
    if look.bounds.is_some_and(|b| !b.plausible()) {
        look.bounds = None;
    }
}

impl MetaStore {
    /// Opens `path` (normally `<data>/meta.json`). A corrupt, newer or oversized file is set
    /// aside only with [`MetaWrites::Allowed`]; otherwise it stays untouched and the defaults
    /// apply in memory.
    pub fn open(path: &Path, writes: MetaWrites) -> Self {
        Self {
            path: path.to_path_buf(),
            lock_path: lock_path_beside(path),
            entries: Mutex::new(Self::read(path, writes)),
        }
    }

    /// The file as it is on disk, read for a store that `writes` as given.
    fn read(path: &Path, writes: MetaWrites) -> MetaFile {
        match read_disk(path) {
            OnDisk::Valid(file) => file,
            OnDisk::Unreadable => {
                if writes == MetaWrites::Allowed {
                    set_aside(path);
                } else {
                    eprintln!("hangar-note: meta.json unreadable; left in place while read only");
                }
                MetaFile::default()
            }
            OnDisk::Missing | OnDisk::Failed(_) => MetaFile::default(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The entry of a note; the defaults for a note without one.
    pub fn get(&self, scope: &str, id: &str) -> NoteLook {
        lock(&self.entries)
            .notes
            .get(scope)
            .and_then(|notes| notes.get(id))
            .copied()
            .unwrap_or_default()
    }

    /// Whether the note has an entry (a color of its own).
    pub fn known(&self, scope: &str, id: &str) -> bool {
        lock(&self.entries)
            .notes
            .get(scope)
            .is_some_and(|notes| notes.contains_key(id))
    }

    /// Changes one entry and writes the file when something changed; a failed write changes
    /// nothing in memory either.
    ///
    /// The change applies to the entry as the file holds it now, read under the lock file, so only
    /// the fields it sets are replaced and every other entry stays as the other app wrote it.
    /// Only when the file cannot be used does the entry come from memory: a missing file is
    /// written with the entries in memory as before; a read that failed (rights, a disk error, a
    /// folder in its place) fails the change with [`MetaError::Io`] and writes nothing, since its
    /// content is unknown; an unreadable one is set aside first ([`MetaWrites::Deferred`] and [`MetaWrites::Allowed`] alike), so it is never
    /// overwritten unseen. Memory then holds what was written, or what was read for a change that
    /// changed nothing.
    pub fn update(
        &self,
        scope: &str,
        id: &str,
        change: impl FnOnce(&mut NoteLook),
    ) -> Result<NoteLook, MetaError> {
        self.update_with(scope, id, |_, look| change(look))
    }

    /// [`MetaStore::update`] with the file the change applies to, for a change that takes its
    /// value from another entry.
    fn update_with(
        &self,
        scope: &str,
        id: &str,
        change: impl FnOnce(&MetaFile, &mut NoteLook),
    ) -> Result<NoteLook, MetaError> {
        self.edit(|file| {
            let had = entry(file, scope, id);
            let mut look = had.unwrap_or_default();
            change(file, &mut look);
            check(&look)?;
            let changed = had != Some(look);
            if changed {
                put(file, scope, id, look);
            }
            Ok((look, changed))
        })
    }

    /// Reads the entries in memory as a whole, for what spans several notes (ADR 0043).
    pub(crate) fn with_looks<T>(
        &self,
        read: impl FnOnce(&BTreeMap<String, BTreeMap<String, NoteLook>>) -> T,
    ) -> T {
        read(&lock(&self.entries).notes)
    }

    /// One read, modify, write over all entries, for a change that spans several notes (ADR 0043);
    /// `change` answers whether it changed anything.
    pub(crate) fn edit_looks(
        &self,
        change: impl FnOnce(&mut BTreeMap<String, BTreeMap<String, NoteLook>>) -> bool,
    ) -> Result<(), MetaError> {
        self.edit(|file| Ok(((), change(&mut file.notes))))
    }

    /// Forgets the look of one note: it is locked.
    pub(crate) fn forget_note(&self, scope: &str, id: &str) -> Result<(), MetaError> {
        self.edit_looks(|looks| {
            let Some(notes) = looks.get_mut(scope) else {
                return false;
            };
            let known = notes.remove(id).is_some();
            if notes.is_empty() {
                looks.remove(scope);
            }
            known
        })
    }

    /// The one read, modify, write of the file, as [`MetaStore::update`] describes it. `change`
    /// answers whether it changed anything; without a change nothing is written, and an error
    /// leaves the file and memory as they are.
    fn edit<T>(
        &self,
        change: impl FnOnce(&mut MetaFile) -> Result<(T, bool), MetaError>,
    ) -> Result<T, MetaError> {
        // The lock file before the mutex: a reader of the entries in memory (`get`, on a UI
        // thread) never waits for the other app's write.
        let _held =
            take_lock(&self.lock_path, META_LOCK_WAIT, META_LOCK_RETRY).map_err(|source| {
                MetaError::Io {
                    path: self.lock_path.clone(),
                    source,
                }
            })?;
        let mut entries = lock(&self.entries);
        let io_error = |path: &Path, source| MetaError::Io {
            path: path.to_path_buf(),
            source,
        };
        let (mut next, unreadable) = match read_disk(&self.path) {
            OnDisk::Valid(file) => (file, false),
            OnDisk::Missing => (entries.clone(), false),
            // Unknown content is never written over (security review N1, as `docfile.rs`): the
            // change fails, the file and memory stay as they are.
            OnDisk::Failed(source) => return Err(io_error(&self.path, source)),
            OnDisk::Unreadable => (entries.clone(), true),
        };
        let (answer, changed) = change(&mut next)?;
        if changed {
            if unreadable {
                try_set_aside(&self.path).map_err(|source| io_error(&self.path, source))?;
            }
            self.write(&next)?;
        }
        *entries = next;
        Ok(answer)
    }

    /// Sets the color of several notes of one scope with one read and one write of the file, for
    /// an import that colors a batch of notes (ADR 0031). Like [`MetaStore::update`] it applies
    /// to the entries as the file holds them under the lock file, changes only the color of the
    /// named notes, never writes over a file it could not read, and writes nothing when no color
    /// changes.
    pub fn update_colors(
        &self,
        scope: &str,
        colors: &[(String, NoteColor)],
    ) -> Result<(), MetaError> {
        self.paint(
            colors
                .iter()
                .map(|(id, color)| (scope, id.as_str(), *color)),
        )
    }

    /// [`MetaStore::update_colors`] for notes of several scopes, given as scope key, ID and color.
    pub(crate) fn paint<'a>(
        &self,
        colors: impl IntoIterator<Item = (&'a str, &'a str, NoteColor)>,
    ) -> Result<(), MetaError> {
        self.edit(|file| {
            let mut changed = false;
            for (scope, id, color) in colors {
                let had = entry(file, scope, id);
                let mut look = had.unwrap_or_default();
                look.color = color;
                if had != Some(look) {
                    put(file, scope, id, look);
                    changed = true;
                }
            }
            Ok(((), changed))
        })
    }

    /// Sets or forgets (`None`) the card places of several notes, given as scope key, ID and place,
    /// with one read and one write of the file (ADR 0039): all of them or, on an error, none. Like
    /// [`MetaStore::update_colors`] it changes only that field. Forgetting the place of a note
    /// without an entry makes none.
    pub fn update_cards(
        &self,
        cards: &[(String, String, Option<CardPlace>)],
    ) -> Result<(), MetaError> {
        self.edit(|file| {
            let mut changed = false;
            for (scope, id, card) in cards {
                let mut look = entry(file, scope, id).unwrap_or_default();
                if look.card == *card {
                    continue;
                }
                look.card = *card;
                check(&look)?;
                put(file, scope, id, look);
                changed = true;
            }
            Ok(((), changed))
        })
    }

    /// Carries an entry over to a new ID (a restored note whose old ID was taken again), as the
    /// file holds it now.
    pub fn rename(&self, scope: &str, from: &str, to: &str) -> Result<(), MetaError> {
        if from == to {
            return Ok(());
        }
        self.update_with(scope, to, |file, next| {
            *next = entry(file, scope, from).unwrap_or_default();
        })
        .map(|_| ())
    }

    /// Every pinned note (ADR 0052) as the file holds it now, not from memory: scope key, ID and
    /// program. `None` when the file cannot be read or is none.
    pub(crate) fn pinned_on_disk(&self) -> Option<Vec<(String, String, ProgramName)>> {
        let OnDisk::Valid(file) = read_disk(&self.path) else {
            return None;
        };
        Some(
            file.notes
                .iter()
                .flat_map(|(scope, notes)| {
                    notes.iter().filter_map(|(id, look)| {
                        Some((scope.clone(), id.clone(), look.only_program?))
                    })
                })
                .collect(),
        )
    }

    /// Every note on the desktop: scope key, ID and entry.
    pub fn open_notes(&self) -> Vec<(String, String, NoteLook)> {
        lock(&self.entries)
            .notes
            .iter()
            .flat_map(|(scope, notes)| {
                notes
                    .iter()
                    .filter(|(_, look)| look.open)
                    .map(|(id, look)| (scope.clone(), id.clone(), *look))
            })
            .collect()
    }

    fn write(&self, file: &MetaFile) -> Result<(), MetaError> {
        let io_error = |source| MetaError::Io {
            path: self.path.clone(),
            source,
        };
        let bytes = serde_json::to_vec_pretty(file).map_err(|e| io_error(io::Error::other(e)))?;
        write_atomic(&self.path, &bytes).map_err(io_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::fs;

    const ID: &str = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";

    #[test]
    fn entries_persist_per_scope_and_id() {
        let dir = TempDir::new("meta-roundtrip");
        let path = dir.path().join(META_FILE);
        let meta = MetaStore::open(&path, MetaWrites::Allowed);
        assert_eq!(meta.get("general", ID), NoteLook::default());
        assert!(!meta.known("general", ID));
        let bounds = Bounds {
            x: -1200.0,
            y: 40.0,
            width: 320.0,
            height: 300.0,
        };
        meta.update("general", ID, |look| {
            look.color = NoteColor::Sky;
            look.open = true;
            look.on_top = true;
            look.bounds = Some(bounds);
        })
        .unwrap();
        let again = MetaStore::open(&path, MetaWrites::Allowed);
        let look = again.get("general", ID);
        assert_eq!(look.color, NoteColor::Sky);
        assert_eq!(look.bounds, Some(bounds));
        assert!(again.known("general", ID));
        // Another scope with the same ID is another note.
        assert_eq!(
            again.get("0123456789abcdef0123456789abcdef", ID),
            NoteLook::default()
        );
        assert_eq!(
            again.open_notes(),
            vec![("general".into(), ID.into(), look)]
        );
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["version"], 1);
        assert_eq!(
            json["notes"]["general"][ID],
            serde_json::json!({
                "color": "sky",
                "bounds": { "x": -1200.0, "y": 40.0, "width": 320.0, "height": 300.0 },
                "open": true,
                "onTop": true
            })
        );
    }

    #[test]
    fn garbage_is_refused_and_a_broken_file_set_aside() {
        let dir = TempDir::new("meta-broken");
        let path = dir.path().join(META_FILE);
        let meta = MetaStore::open(&path, MetaWrites::Allowed);
        let bad = Bounds {
            x: f64::NAN,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        };
        assert!(matches!(
            meta.update("general", ID, |look| look.bounds = Some(bad)),
            Err(MetaError::InvalidBounds)
        ));
        assert!(!path.exists(), "nothing written for a refused change");
        fs::write(&path, "{ broken").unwrap();
        let reopened = MetaStore::open(&path, MetaWrites::Allowed);
        assert_eq!(reopened.get("general", ID), NoteLook::default());
        assert!(fs::read_dir(dir.path()).unwrap().flatten().any(|e| e
            .file_name()
            .to_string_lossy()
            .starts_with("meta.json.broken-")));
        // A newer version is not overwritten either.
        fs::write(&path, r#"{"version":9,"notes":{}}"#).unwrap();
        MetaStore::open(&path, MetaWrites::Allowed);
        assert!(!path.exists());
    }

    #[test]
    fn an_entry_follows_a_new_id() {
        let dir = TempDir::new("meta-rename");
        let meta = MetaStore::open(&dir.path().join(META_FILE), MetaWrites::Allowed);
        meta.update("general", "a", |look| look.color = NoteColor::Rose)
            .unwrap();
        meta.rename("general", "a", "b").unwrap();
        assert_eq!(meta.get("general", "b").color, NoteColor::Rose);
    }

    fn broken_files(dir: &TempDir) -> usize {
        fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("meta.json.broken-")
            })
            .count()
    }

    /// The Tauri app keeps its places while the notes are read only: the unreadable file stays
    /// until its first change, which sets it aside before writing, so it is never lost.
    #[test]
    fn a_deferred_store_sets_a_broken_file_aside_on_its_first_write() {
        let dir = TempDir::new("meta-deferred");
        let path = dir.path().join(META_FILE);
        fs::write(&path, b"{ broken marker-meta-5c1").unwrap();
        let meta = MetaStore::open(&path, MetaWrites::Deferred);
        assert_eq!(fs::read(&path).unwrap(), b"{ broken marker-meta-5c1");
        assert_eq!(broken_files(&dir), 0);
        meta.update("general", ID, |look| look.open = true).unwrap();
        assert_eq!(broken_files(&dir), 1);
        meta.update("general", ID, |look| look.on_top = true)
            .unwrap();
        assert_eq!(broken_files(&dir), 1, "set aside once");
        let again = MetaStore::open(&path, MetaWrites::Allowed);
        let look = again.get("general", ID);
        assert!(look.open && look.on_top);
    }

    const OTHER: &str = "2d3e4f5a-6b7c-4d8e-9fa0-b1c2d3e4f5a6";

    fn place() -> Bounds {
        Bounds {
            x: 10.0,
            y: 20.0,
            width: 300.0,
            height: 240.0,
        }
    }

    /// Two apps on the same file, each with its own copy in memory: a change replaces only the
    /// fields it sets on the entry as the file holds it now.
    #[test]
    fn each_change_keeps_what_the_other_app_wrote_meanwhile() {
        let dir = TempDir::new("meta-two-apps");
        let path = dir.path().join(META_FILE);
        let a = MetaStore::open(&path, MetaWrites::Allowed);
        let b = MetaStore::open(&path, MetaWrites::Allowed);
        a.update("general", ID, |look| look.color = NoteColor::Mint)
            .unwrap();
        let saved = b
            .update("general", ID, |look| look.bounds = Some(place()))
            .unwrap();
        assert_eq!(
            saved.color,
            NoteColor::Mint,
            "the entry as the file holds it"
        );
        b.update("general", OTHER, |look| look.open = true).unwrap();
        let on_disk = MetaStore::open(&path, MetaWrites::Deferred);
        let x = on_disk.get("general", ID);
        assert_eq!((x.color, x.bounds), (NoteColor::Mint, Some(place())));
        assert!(on_disk.get("general", OTHER).open);
        // Memory holds what was written; the other way round, A keeps all of B's changes too.
        assert_eq!(b.get("general", ID), x);
        a.update("general", ID, |look| look.on_top = true).unwrap();
        let x = MetaStore::open(&path, MetaWrites::Deferred).get("general", ID);
        assert_eq!(
            (x.color, x.bounds, x.on_top),
            (NoteColor::Mint, Some(place()), true)
        );
        assert!(a.get("general", OTHER).open);
        assert!(dir.path().join(".meta.json.lock").is_file());
    }

    /// The Tauri app while read only: its copy is that of its start, and its places do not carry
    /// that stale copy over a color another process set meanwhile.
    #[test]
    fn a_deferred_store_with_a_stale_copy_keeps_a_newer_color() {
        let dir = TempDir::new("meta-deferred-stale");
        let path = dir.path().join(META_FILE);
        let writer = MetaStore::open(&path, MetaWrites::Allowed);
        writer
            .update("general", ID, |look| look.color = NoteColor::Sky)
            .unwrap();
        let tauri = MetaStore::open(&path, MetaWrites::Deferred);
        writer
            .update("general", ID, |look| look.color = NoteColor::Rose)
            .unwrap();
        writer
            .update("general", OTHER, |look| look.color = NoteColor::Lilac)
            .unwrap();
        assert_eq!(tauri.get("general", ID).color, NoteColor::Sky, "stale");
        let saved = tauri
            .update("general", ID, |look| look.bounds = Some(place()))
            .unwrap();
        assert_eq!(saved.color, NoteColor::Rose);
        let on_disk = MetaStore::open(&path, MetaWrites::Deferred);
        assert_eq!(on_disk.get("general", ID).color, NoteColor::Rose);
        assert_eq!(on_disk.get("general", ID).bounds, Some(place()));
        assert_eq!(on_disk.get("general", OTHER).color, NoteColor::Lilac);
        assert_eq!(broken_files(&dir), 0);
    }

    /// Colors set for several notes at once replace only those colors, over the file as the other
    /// app left it, and a repeat writes nothing.
    #[test]
    fn several_colors_are_set_in_one_write_and_keep_what_the_other_app_wrote() {
        let dir = TempDir::new("meta-colors");
        let path = dir.path().join(META_FILE);
        let mine = MetaStore::open(&path, MetaWrites::Allowed);
        let other = MetaStore::open(&path, MetaWrites::Allowed);
        other
            .update("general", ID, |look| look.bounds = Some(place()))
            .unwrap();
        // `mine` holds a stale copy without ID's place.
        mine.update_colors(
            "general",
            &[
                (ID.to_owned(), NoteColor::Mint),
                (OTHER.to_owned(), NoteColor::Rose),
            ],
        )
        .unwrap();
        let on_disk = MetaStore::open(&path, MetaWrites::Deferred);
        let look = on_disk.get("general", ID);
        assert_eq!((look.color, look.bounds), (NoteColor::Mint, Some(place())));
        assert_eq!(on_disk.get("general", OTHER).color, NoteColor::Rose);
        assert_eq!(mine.get("general", OTHER).color, NoteColor::Rose);
        // The same colors again change nothing, so the file is not rewritten.
        let stamp = fs::metadata(&path).unwrap().modified().unwrap();
        mine.update_colors("general", &[(ID.to_owned(), NoteColor::Mint)])
            .unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), stamp);
        assert_eq!(broken_files(&dir), 0);
    }

    /// A rename takes the entry as the file holds it, not the stale copy in memory.
    #[test]
    fn a_rename_carries_the_entry_the_file_holds() {
        let dir = TempDir::new("meta-rename-fresh");
        let path = dir.path().join(META_FILE);
        let a = MetaStore::open(&path, MetaWrites::Allowed);
        let b = MetaStore::open(&path, MetaWrites::Allowed);
        b.update("general", "a", |look| look.color = NoteColor::Slate)
            .unwrap();
        a.rename("general", "a", "b").unwrap();
        let on_disk = MetaStore::open(&path, MetaWrites::Deferred);
        assert_eq!(on_disk.get("general", "b").color, NoteColor::Slate);
        assert_eq!(on_disk.get("general", "a").color, NoteColor::Slate);
    }

    /// A file that broke after the store opened is set aside before the change is written, also
    /// by a writable store; a missing one is written with the entries in memory.
    #[test]
    fn a_file_broken_meanwhile_is_set_aside_before_the_write() {
        let dir = TempDir::new("meta-broken-meanwhile");
        let path = dir.path().join(META_FILE);
        let meta = MetaStore::open(&path, MetaWrites::Allowed);
        meta.update("general", ID, |look| look.color = NoteColor::Peach)
            .unwrap();
        fs::write(&path, b"{ broken marker-meta-7e3").unwrap();
        meta.update("general", ID, |look| look.open = true).unwrap();
        assert_eq!(broken_files(&dir), 1);
        let look = MetaStore::open(&path, MetaWrites::Deferred).get("general", ID);
        assert_eq!((look.color, look.open), (NoteColor::Peach, true));
        fs::remove_file(&path).unwrap();
        meta.update("general", ID, |look| look.on_top = true)
            .unwrap();
        let look = MetaStore::open(&path, MetaWrites::Deferred).get("general", ID);
        assert_eq!(
            (look.color, look.open, look.on_top),
            (NoteColor::Peach, true, true)
        );
    }

    /// ADR 0043: a tab place is written only while there is one, and a broken or unknown one
    /// costs only the grouping.
    #[test]
    fn a_tab_place_is_optional_and_a_broken_one_keeps_the_note() {
        let dir = TempDir::new("meta-tabs");
        let path = dir.path().join(META_FILE);
        for broken in [r#""later""#, r#"{"group":-1}"#, "null", "[1,2]"] {
            fs::write(
                &path,
                format!(
                    r#"{{"version":1,"notes":{{"general":{{"{ID}":{{"color":"mint","open":true,"tabs":{broken}}}}}}}}}"#
                ),
            )
            .unwrap();
            let look = MetaStore::open(&path, MetaWrites::Allowed).get("general", ID);
            assert_eq!(
                (look.color, look.open, look.tabs),
                (NoteColor::Mint, true, None),
                "{broken}"
            );
        }
        let meta = MetaStore::open(&path, MetaWrites::Allowed);
        let place = TabPlace {
            group: 1,
            order: 0,
            tab: 1,
            active: true,
        };
        meta.update("general", ID, |look| look.tabs = Some(place))
            .unwrap();
        let again = MetaStore::open(&path, MetaWrites::Allowed);
        assert_eq!(again.get("general", ID).tabs, Some(place));
        meta.update("general", ID, |look| look.tabs = None).unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains("tabs"));
    }

    /// ADR 0018: "see-through" is kept per note, written only when on, and an entry written by an
    /// older build (without the field) reads as off.
    #[test]
    fn see_through_is_kept_per_note_and_written_only_when_on() {
        let dir = TempDir::new("meta-see-through");
        let path = dir.path().join(META_FILE);
        fs::write(
            &path,
            format!(
                r#"{{"version":1,"notes":{{"general":{{"{ID}":{{"color":"mint","open":true,"onTop":true}}}}}}}}"#
            ),
        )
        .unwrap();
        let meta = MetaStore::open(&path, MetaWrites::Allowed);
        assert!(!meta.get("general", ID).see_through);
        let saved = meta
            .update("general", ID, |look| look.see_through = true)
            .unwrap();
        assert!(saved.see_through && saved.on_top && saved.open);
        assert_eq!(saved.color, NoteColor::Mint);
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["notes"]["general"][ID]["seeThrough"], true);
        assert!(
            MetaStore::open(&path, MetaWrites::Allowed)
                .get("general", ID)
                .see_through
        );
        meta.update("general", ID, |look| look.see_through = false)
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(json["notes"]["general"][ID].get("seeThrough").is_none());
    }

    /// ADR 0034: "rolled up" is kept per note beside its place and its full height, written only
    /// when on; an entry without the field reads as unrolled, and a change of another field keeps
    /// it.
    #[test]
    fn rolled_up_is_kept_per_note_and_written_only_when_on() {
        let dir = TempDir::new("meta-rolled-up");
        let path = dir.path().join(META_FILE);
        fs::write(
            &path,
            format!(
                r#"{{"version":1,"notes":{{"general":{{"{ID}":{{"color":"mint","open":true,"bounds":{{"x":10,"y":20,"width":300,"height":400}}}}}}}}}}"#
            ),
        )
        .unwrap();
        let meta = MetaStore::open(&path, MetaWrites::Allowed);
        assert!(!meta.get("general", ID).rolled_up);
        let rolled = meta
            .update("general", ID, |look| look.rolled_up = true)
            .unwrap();
        assert!(rolled.rolled_up);
        assert_eq!(rolled.bounds.map(|b| b.height), Some(400.0));
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["notes"]["general"][ID]["rolledUp"], true);
        let kept = meta
            .update("general", ID, |look| look.on_top = true)
            .unwrap();
        assert!(kept.rolled_up && kept.on_top);
        meta.update("general", ID, |look| look.rolled_up = false)
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(json["notes"]["general"][ID].get("rolledUp").is_none());
    }

    #[test]
    fn a_note_follows_one_rule_at_a_time() {
        let excel = ProgramName::parse("excel.exe");
        let mut look = NoteLook::default();
        look.follow_project(true);
        look.pin_to(excel);
        assert_eq!((look.project_only, look.only_program), (false, excel));
        look.follow_project(true);
        assert_eq!((look.project_only, look.only_program), (true, None));
        look.follow_project(false);
        look.pin_to(excel);
        look.follow_project(false);
        assert_eq!(look.only_program, excel);
        look.always_show();
        assert_eq!((look.project_only, look.only_program), (false, None));
    }

    #[test]
    fn a_pinned_program_is_kept_by_its_file_name_and_read_tolerantly() {
        let dir = TempDir::new("meta-program");
        let path = dir.path().join("meta.json");
        let meta = MetaStore::open(&path, MetaWrites::Allowed);
        let excel = ProgramName::parse("Excel.exe");
        meta.update("general", ID, |look| look.only_program = excel)
            .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains(r#""onlyProgram": "excel.exe""#)
                || text.contains(r#""onlyProgram":"excel.exe""#)
        );
        let again = MetaStore::open(&path, MetaWrites::Allowed);
        assert_eq!(again.get("general", ID).only_program, excel);
        std::fs::write(&path, text.replace("excel.exe", r"C:\\x\\excel.exe")).unwrap();
        let broken = MetaStore::open(&path, MetaWrites::Allowed);
        assert_eq!(broken.get("general", ID).only_program, None);
        meta.update("general", ID, |look| look.only_program = excel)
            .unwrap();
        meta.update("general", ID, |look| look.only_program = None)
            .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("onlyProgram"));
    }

    /// ADR 0028: "only while its project is active" is kept per note beside its place, written
    /// only when on; an entry without the field (Hangar Note before 0.5.0) reads as off, and a
    /// change of another field keeps it.
    #[test]
    fn project_only_is_kept_per_note_and_written_only_when_on() {
        let dir = TempDir::new("meta-project-only");
        let path = dir.path().join(META_FILE);
        fs::write(
            &path,
            format!(
                r#"{{"version":1,"notes":{{"0123456789abcdef0123456789abcdef":{{"{ID}":{{"color":"sky","bounds":{{"x":10.0,"y":20.0,"width":300.0,"height":240.0}},"open":true,"onTop":false}}}}}}}}"#
            ),
        )
        .unwrap();
        let scope = "0123456789abcdef0123456789abcdef";
        let meta = MetaStore::open(&path, MetaWrites::Allowed);
        assert!(!meta.get(scope, ID).project_only);
        let saved = meta
            .update(scope, ID, |look| look.project_only = true)
            .unwrap();
        assert!(saved.project_only && saved.open);
        assert_eq!(saved.bounds, Some(place()));
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["notes"][scope][ID]["projectOnly"], true);
        meta.update(scope, ID, |look| look.on_top = true).unwrap();
        let again = MetaStore::open(&path, MetaWrites::Allowed).get(scope, ID);
        assert!(again.project_only && again.on_top);
        meta.update(scope, ID, |look| look.project_only = false)
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(json["notes"][scope][ID].get("projectOnly").is_none());
    }

    /// ADR 0039: card places are set and forgotten together, written only when set, and touch no
    /// other field and no other note, also not what another process wrote meanwhile.
    #[test]
    fn card_places_are_set_in_one_write_and_keep_everything_else() {
        let dir = TempDir::new("meta-cards");
        let path = dir.path().join(META_FILE);
        let mine = MetaStore::open(&path, MetaWrites::Allowed);
        let other = MetaStore::open(&path, MetaWrites::Allowed);
        other
            .update("general", ID, |look| {
                look.bounds = Some(place());
                look.color = NoteColor::Mint;
            })
            .unwrap();
        let scope = "0123456789abcdef0123456789abcdef";
        let card = |x, y, z| Some(CardPlace { x, y, z });
        let of = |scope: &str, id: &str, card| (scope.to_owned(), id.to_owned(), card);
        mine.update_cards(&[
            of("general", ID, card(0.0, 12.5, 0)),
            of(scope, OTHER, card(100_000.0, 7.0, 3)),
        ])
        .unwrap();
        let on_disk = MetaStore::open(&path, MetaWrites::Deferred);
        let look = on_disk.get("general", ID);
        assert_eq!((look.color, look.bounds), (NoteColor::Mint, Some(place())));
        assert_eq!(look.card, card(0.0, 12.5, 0));
        assert_eq!(on_disk.get(scope, OTHER).card, card(100_000.0, 7.0, 3));
        assert_eq!(mine.get("general", ID), look);

        // Other changes keep the place, a new ID takes it along.
        other
            .update("general", ID, |look| look.open = true)
            .unwrap();
        other.rename("general", ID, OTHER).unwrap();
        assert_eq!(other.get("general", ID).card, card(0.0, 12.5, 0));
        assert_eq!(other.get("general", OTHER).card, card(0.0, 12.5, 0));

        // One place that is none: nothing is changed.
        let before = fs::read(&path).unwrap();
        for bad in [
            card(-0.5, 0.0, 0),
            card(0.0, 100_000.5, 0),
            card(f64::NAN, 0.0, 0),
            card(0.0, f64::INFINITY, 0),
        ] {
            let error = mine
                .update_cards(&[of("general", ID, card(9.0, 9.0, 9)), of(scope, OTHER, bad)])
                .unwrap_err();
            assert_eq!(error.code(), "invalid");
        }
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(mine.get("general", ID).card, card(0.0, 12.5, 0));

        // Forgotten, the field is gone and the rest stays; a note without an entry gets none.
        let unknown = "2c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
        mine.update_cards(&[of("general", ID, None), of("general", unknown, None)])
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(json["notes"]["general"][ID].get("card").is_none());
        assert_eq!(json["notes"]["general"][ID]["open"], true);
        assert_eq!(json["notes"]["general"][ID]["color"], "mint");
        assert!(json["notes"]["general"].get(unknown).is_none());
        assert_eq!(json["notes"][scope][OTHER]["card"]["z"], 3);
        // The same again writes nothing.
        let stamp = fs::metadata(&path).unwrap().modified().unwrap();
        mine.update_cards(&[of("general", ID, None)]).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), stamp);
        assert_eq!(broken_files(&dir), 0);
    }

    #[test]
    fn a_broken_card_place_costs_nothing_else() {
        let dir = TempDir::new("meta-card-broken");
        let path = dir.path().join(META_FILE);
        for (card, good) in [
            (r#"{"x":1,"y":2.5,"z":3}"#, true),
            (r#"{"x":1,"y":2,"z":3,"later":true}"#, true),
            ("null", false),
            ("7", false),
            (r#""here""#, false),
            ("[]", false),
            ("{}", false),
            (r#"{"x":1,"y":2}"#, false),
            (r#"{"x":-1,"y":2,"z":3}"#, false),
            (r#"{"x":1,"y":100001,"z":3}"#, false),
            (r#"{"x":1e999,"y":2,"z":3}"#, false),
            (r#"{"x":1,"y":2,"z":-1}"#, false),
            (r#"{"x":1,"y":2,"z":1.5}"#, false),
            (r#"{"x":1,"y":2,"z":4294967296}"#, false),
            (r#"{"x":"1","y":2,"z":3}"#, false),
        ] {
            let entry = format!(r#"{{"color":"sky","open":true,"card":{card},"onTop":true}}"#);
            fs::write(
                &path,
                format!(r#"{{"version":1,"notes":{{"general":{{"{ID}":{entry}}}}}}}"#),
            )
            .unwrap();
            let look = MetaStore::open(&path, MetaWrites::Allowed).get("general", ID);
            assert_eq!(look.card.is_some(), good, "{card}");
            assert_eq!(
                (look.color, look.open, look.on_top),
                (NoteColor::Sky, true, true),
                "{card}"
            );
        }
        assert_eq!(broken_files(&dir), 0);
    }

    /// Security review N1: a file that cannot be read (here a folder in its place) is never written
    /// over from memory; the change fails and nothing on disk or in memory changes.
    #[test]
    fn a_file_that_cannot_be_read_fails_the_change_and_stays() {
        let dir = TempDir::new("meta-read-failed");
        let path = dir.path().join(META_FILE);
        let meta = MetaStore::open(&path, MetaWrites::Allowed);
        meta.update("general", ID, |look| look.color = NoteColor::Sky)
            .unwrap();
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        fs::write(path.join("marker-inside-4b1"), b"x").unwrap();
        let error = meta
            .update("general", ID, |look| look.see_through = true)
            .unwrap_err();
        assert!(matches!(error, MetaError::Io { .. }), "{error}");
        assert!(error.storage_code().is_some());
        assert!(path.is_dir(), "left as it was");
        assert_eq!(fs::read(path.join("marker-inside-4b1")).unwrap(), b"x");
        assert_eq!(broken_files(&dir), 0);
        let kept = meta.get("general", ID);
        assert_eq!(kept.color, NoteColor::Sky);
        assert!(!kept.see_through, "memory keeps what was written last");
        assert!(meta.rename("general", ID, OTHER).is_err());
    }

    #[test]
    fn the_writes_follow_the_access() {
        assert_eq!(MetaWrites::for_access(true), MetaWrites::Allowed);
        assert_eq!(MetaWrites::for_access(false), MetaWrites::Deferred);
    }
}
