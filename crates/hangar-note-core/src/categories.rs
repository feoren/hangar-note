//! The person's own categories (ADR 0011): named, in a note color, in an order of
//! their own, each note in any number of them. Kept in `categories.json` in Hangar Note's data
//! folder, never in Hangar's files, the memberships keyed by scope key and note ID:
//!
//! ```json
//! { "version": 1,
//!   "categories": [ { "id": "<uuid>", "name": "Work", "color": "sky" } ],
//!   "notes": { "general": { "<note id>": ["<category id>"] } } }
//! ```
//!
//! A color newer than the eight of ADR 0001 lies in `shade` beside `color` (ADR 0041, `color.rs`).
//!
//! Not in `meta.json`: its types keep no unknown fields, so any older build writing it would erase
//! the categories. This file is one no older build touches, and it keeps unknown fields itself (at
//! the top and in each category), so a newer build's additions survive this one's writes.
//!
//! The rules live in [`Categories`], pure and without files. [`CategoryStore`] applies one change at
//! a time to the file as it is on disk, read again under `.categories.json.lock` beside it (the
//! pattern of `meta.rs`): no process writes back a stale copy over another one's change. Whether a
//! change may happen at all (the notes read only) is the service's to decide.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::fsio::{
    lock, lock_path_beside, read_capped, set_aside, take_lock, try_set_aside, write_atomic,
    StorageCode,
};
use crate::meta::{MetaWrites, NoteColor};
use crate::notes::{
    check_id, is_folder_key, validate_title, NotesError, INVALID_ID_CODE, INVALID_TITLE_CODE,
};

pub const CATEGORIES_FILE: &str = "categories.json";
pub const CATEGORIES_VERSION: u32 = 1;
/// Enough for any person's own categories, few enough for one row of pills to stay readable.
pub const MAX_CATEGORIES: usize = 50;
/// The color names' limit (`src/colors.ts`), so a category stays a pill.
pub const MAX_CATEGORY_NAME_CHARS: usize = 40;
/// Room for hundreds of thousands of memberships.
const MAX_CATEGORIES_BYTES: usize = 8 * 1024 * 1024;
/// As `meta.rs`: a read-modify-write takes milliseconds, so running out means the other process
/// hangs, and the change fails with `io`.
pub const CATEGORIES_LOCK_WAIT: Duration = Duration::from_secs(2);
const CATEGORIES_LOCK_RETRY: Duration = Duration::from_millis(5);

/// Another category has that name already (without regard to case).
pub const CATEGORY_EXISTS_CODE: &str = "category-exists";
/// [`MAX_CATEGORIES`] exist already.
pub const CATEGORY_LIMIT_CODE: &str = "category-limit";

/// One category. `extra`: fields of a newer build, written back as they were.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub color: NoteColor,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl Category {
    pub fn new(id: String, name: String, color: NoteColor) -> Self {
        Self {
            id,
            name,
            color,
            extra: Map::new(),
        }
    }
}

/// A note in a category: its scope key and ID.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub scope: String,
    pub note: String,
}

/// What a delete took away, so "Undo" can put it back as it was.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletedCategory {
    pub category: Category,
    /// Its place in the order.
    pub position: usize,
    pub members: Vec<Member>,
}

#[derive(Debug, thiserror::Error)]
pub enum CategoryError {
    #[error("Invalid category name: {0}")]
    InvalidName(&'static str),
    #[error("A category with that name exists already")]
    Exists,
    #[error("No more categories allowed")]
    Limit,
    #[error("Unknown category")]
    Unknown,
    #[error("Invalid category or note ID")]
    InvalidId,
    /// Shown and logged without the path (security review B3).
    #[error("{}", crate::fsio::storage_log_io(path, source))]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl CategoryError {
    /// The fixed code of a storage failure, `None` for a refused change.
    pub fn storage_code(&self) -> Option<StorageCode> {
        match self {
            Self::Io { source, .. } => Some(StorageCode::of(source)),
            Self::Unknown => Some(StorageCode::NotFound),
            _ => None,
        }
    }

    /// The fixed code of every variant (security review B4).
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidName(_) => INVALID_TITLE_CODE,
            Self::Exists => CATEGORY_EXISTS_CODE,
            Self::Limit => CATEGORY_LIMIT_CODE,
            Self::InvalidId => INVALID_ID_CODE,
            Self::Unknown | Self::Io { .. } => self
                .storage_code()
                .map_or(crate::notes::INVALID_CODE, StorageCode::as_str),
        }
    }
}

impl Serialize for CategoryError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// A category's name by the rules of note titles (`notes::validate_title`), at most
/// [`MAX_CATEGORY_NAME_CHARS`] characters.
pub fn validate_category_name(name: &str) -> Result<String, CategoryError> {
    let name = validate_title(name).map_err(|error| match error {
        NotesError::InvalidTitle(reason) => CategoryError::InvalidName(reason),
        _ => CategoryError::InvalidName("invalid"),
    })?;
    if name.chars().count() > MAX_CATEGORY_NAME_CHARS {
        return Err(CategoryError::InvalidName("too long"));
    }
    Ok(name)
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// A category ID as given by a window: a canonical UUID, else [`CategoryError::InvalidId`].
fn checked_id(id: &str) -> Result<String, CategoryError> {
    check_id(id).map_err(|_| CategoryError::InvalidId)
}

fn canonical_id(id: &str) -> bool {
    check_id(id).is_ok_and(|checked| checked == id)
}

/// All categories and memberships, as the file holds them. Pure: every rule of ADR 0011 that is no
/// file handling.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Categories {
    list: Vec<Category>,
    /// Scope key, then note ID, then the IDs of its categories (each known, sorted, none twice).
    notes: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    /// Fields of a newer build at the top of the file.
    extra: Map<String, Value>,
}

/// The file's layout for writing.
#[derive(Serialize)]
struct OnDisk<'a> {
    version: u32,
    categories: &'a [Category],
    notes: &'a BTreeMap<String, BTreeMap<String, Vec<String>>>,
    #[serde(flatten)]
    extra: &'a Map<String, Value>,
}

impl Categories {
    /// The file's content, cleaned: `None` for anything that is not version 1 of this layout.
    /// Entries that break a rule are dropped one by one (the file is untrusted), the rest counts.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let Value::Object(mut top) = serde_json::from_slice::<Value>(bytes).ok()? else {
            return None;
        };
        if top.remove("version")?.as_u64()? != u64::from(CATEGORIES_VERSION) {
            return None;
        }
        let list = match top.remove("categories") {
            None => Vec::new(),
            Some(Value::Array(list)) => list,
            Some(_) => return None,
        };
        let notes = match top.remove("notes") {
            None => Map::new(),
            Some(Value::Object(notes)) => notes,
            Some(_) => return None,
        };
        let mut parsed = Self {
            extra: top,
            ..Self::default()
        };
        for value in list {
            if parsed.list.len() >= MAX_CATEGORIES {
                break;
            }
            if let Some(category) = Self::parse_category(value) {
                if parsed.position(&category.id).is_none()
                    && !parsed
                        .list
                        .iter()
                        .any(|c| same_name(&c.name, &category.name))
                {
                    parsed.list.push(category);
                }
            }
        }
        for (scope, entries) in notes {
            let Value::Object(entries) = entries else {
                continue;
            };
            if !is_folder_key(&scope) {
                continue;
            }
            for (note, ids) in entries {
                let Value::Array(ids) = ids else {
                    continue;
                };
                if !canonical_id(&note) {
                    continue;
                }
                for id in ids {
                    if let Value::String(id) = id {
                        if parsed.position(&id).is_some() {
                            parsed.add_member(&scope, &note, &id);
                        }
                    }
                }
            }
        }
        Some(parsed)
    }

    /// One category of the file, or `None` if it breaks a rule. A color this build does not know
    /// (a newer one) reads as the first color rather than losing the category.
    fn parse_category(value: Value) -> Option<Category> {
        let Value::Object(mut fields) = value else {
            return None;
        };
        let Value::String(id) = fields.remove("id")? else {
            return None;
        };
        let Value::String(name) = fields.remove("name")? else {
            return None;
        };
        if !canonical_id(&id) {
            return None;
        }
        let name = validate_category_name(&name).ok()?;
        let base = fields
            .remove("color")
            .and_then(|color| color.as_str().and_then(NoteColor::parse))
            .unwrap_or_default();
        let shade = fields.remove("shade");
        let color = NoteColor::restored(base, shade.as_ref().and_then(Value::as_str));
        Some(Category {
            id,
            name,
            color,
            extra: fields,
        })
    }

    /// The file's bytes: pretty JSON, as Hangar Note writes its other files.
    pub fn to_bytes(&self) -> serde_json::Result<Vec<u8>> {
        // Older builds read `color` and keep `shade` as an unknown field (`color.rs`).
        let categories: Vec<Category> = self
            .list
            .iter()
            .map(|category| {
                let mut stored = category.clone();
                let (base, shade) = category.color.stored();
                stored.color = base;
                if let Some(shade) = shade {
                    stored.extra.insert("shade".to_owned(), Value::from(shade));
                }
                stored
            })
            .collect();
        serde_json::to_vec_pretty(&OnDisk {
            version: CATEGORIES_VERSION,
            categories: &categories,
            notes: &self.notes,
            extra: &self.extra,
        })
    }

    /// The categories in their order.
    pub fn list(&self) -> &[Category] {
        &self.list
    }

    fn position(&self, id: &str) -> Option<usize> {
        self.list.iter().position(|category| category.id == id)
    }

    fn known(&self, id: &str) -> Result<usize, CategoryError> {
        let id = checked_id(id)?;
        self.position(&id).ok_or(CategoryError::Unknown)
    }

    /// The name, unless another category than `except` has it already.
    fn free_name(&self, name: &str, except: Option<&str>) -> Result<String, CategoryError> {
        let name = validate_category_name(name)?;
        let taken = self
            .list
            .iter()
            .any(|other| Some(other.id.as_str()) != except && same_name(&other.name, &name));
        if taken {
            return Err(CategoryError::Exists);
        }
        Ok(name)
    }

    /// The color a new category gets: the first no category uses, else the one after the last
    /// category's, so neighbors differ.
    pub fn next_color(&self) -> NoteColor {
        let used: HashSet<NoteColor> = self.list.iter().map(|c| c.color).collect();
        if let Some(free) = NoteColor::CLASSIC
            .iter()
            .find(|color| !used.contains(color))
        {
            return *free;
        }
        let last = self
            .list
            .last()
            .map_or(NoteColor::default(), |c| c.color.base());
        let at = NoteColor::CLASSIC
            .iter()
            .position(|c| *c == last)
            .unwrap_or(0);
        NoteColor::CLASSIC[(at + 1) % NoteColor::CLASSIC.len()]
    }

    /// A new category at the end, under the ID given (the caller makes a fresh one).
    pub fn create(
        &mut self,
        id: &str,
        name: &str,
        color: Option<NoteColor>,
    ) -> Result<Category, CategoryError> {
        let id = checked_id(id)?;
        if self.list.len() >= MAX_CATEGORIES {
            return Err(CategoryError::Limit);
        }
        if self.position(&id).is_some() {
            return Err(CategoryError::InvalidId);
        }
        let name = self.free_name(name, None)?;
        let category = Category::new(id, name, color.unwrap_or_else(|| self.next_color()));
        self.list.push(category.clone());
        Ok(category)
    }

    /// A new name and or a new color.
    pub fn update(
        &mut self,
        id: &str,
        name: Option<&str>,
        color: Option<NoteColor>,
    ) -> Result<Category, CategoryError> {
        let at = self.known(id)?;
        let name = match name {
            Some(name) => Some(self.free_name(name, Some(&self.list[at].id))?),
            None => None,
        };
        let category = &mut self.list[at];
        if let Some(name) = name {
            category.name = name;
        }
        if let Some(color) = color {
            category.color = color;
        }
        Ok(category.clone())
    }

    /// Moves a category to `to` in the order (past the end: the end).
    pub fn move_to(&mut self, id: &str, to: usize) -> Result<(), CategoryError> {
        let at = self.known(id)?;
        let category = self.list.remove(at);
        let to = to.min(self.list.len());
        self.list.insert(to, category);
        Ok(())
    }

    /// Takes the category and every membership in it away; the notes stay.
    pub fn delete(&mut self, id: &str) -> Result<DeletedCategory, CategoryError> {
        let position = self.known(id)?;
        let category = self.list.remove(position);
        let mut members = Vec::new();
        for (scope, notes) in &mut self.notes {
            for (note, ids) in notes.iter_mut() {
                let before = ids.len();
                ids.retain(|other| *other != category.id);
                if ids.len() != before {
                    members.push(Member {
                        scope: scope.clone(),
                        note: note.clone(),
                    });
                }
            }
        }
        self.drop_empty();
        members.sort();
        Ok(DeletedCategory {
            category,
            position,
            members,
        })
    }

    /// Puts a deleted category back at its place with its memberships ("Undo"). Back already: as
    /// it is. The memberships are checked as a window's input; a note that is gone meanwhile is
    /// cleaned up by the next [`Categories::prune`] of its scope.
    pub fn restore(&mut self, deleted: &DeletedCategory) -> Result<Category, CategoryError> {
        let id = checked_id(&deleted.category.id)?;
        if let Some(at) = self.position(&id) {
            return Ok(self.list[at].clone());
        }
        for member in &deleted.members {
            if !is_folder_key(&member.scope) || !canonical_id(&member.note) {
                return Err(CategoryError::InvalidId);
            }
        }
        let category = self.create(&id, &deleted.category.name, Some(deleted.category.color))?;
        self.move_to(&id, deleted.position)?;
        for member in &deleted.members {
            self.add_member(&member.scope, &member.note, &id);
        }
        Ok(category)
    }

    fn add_member(&mut self, scope: &str, note: &str, id: &str) {
        let ids = self
            .notes
            .entry(scope.to_owned())
            .or_default()
            .entry(note.to_owned())
            .or_default();
        // Sorted, so the same memberships are always the same bytes ([`Categories::of`] gives the
        // categories' order).
        if let Err(at) = ids.binary_search_by(|other| other.as_str().cmp(id)) {
            ids.insert(at, id.to_owned());
        }
    }

    fn drop_empty(&mut self) {
        for notes in self.notes.values_mut() {
            notes.retain(|_, ids| !ids.is_empty());
        }
        self.notes.retain(|_, notes| !notes.is_empty());
    }

    /// Files a note in a category or takes it out; answers the note's categories afterwards.
    /// `note` is a checked note ID (`notes::check_id`), `scope` a scope key.
    pub fn set_member(
        &mut self,
        scope: &str,
        note: &str,
        id: &str,
        member: bool,
    ) -> Result<Vec<String>, CategoryError> {
        let at = self.known(id)?;
        if !is_folder_key(scope) || !canonical_id(note) {
            return Err(CategoryError::InvalidId);
        }
        let id = self.list[at].id.clone();
        if member {
            self.add_member(scope, note, &id);
        } else if let Some(ids) = self.notes.get_mut(scope).and_then(|n| n.get_mut(note)) {
            ids.retain(|other| *other != id);
            self.drop_empty();
        }
        Ok(self.of(scope, note))
    }

    /// The IDs of a note's categories, in the categories' order.
    pub fn of(&self, scope: &str, note: &str) -> Vec<String> {
        let Some(ids) = self.notes.get(scope).and_then(|notes| notes.get(note)) else {
            return Vec::new();
        };
        self.list
            .iter()
            .filter(|category| ids.contains(&category.id))
            .map(|category| category.id.clone())
            .collect()
    }

    /// The memberships of a note restored under a new ID go along with it.
    pub fn carry_over(&mut self, scope: &str, from: &str, to: &str) {
        if from == to {
            return;
        }
        let Some(ids) = self
            .notes
            .get_mut(scope)
            .and_then(|notes| notes.remove(from))
        else {
            return;
        };
        for id in ids {
            self.add_member(scope, to, &id);
        }
    }

    /// Whether the scope has memberships of a note outside `listed`: only then can
    /// [`Categories::prune`] find something, so the caller looks closer only then.
    pub fn has_others(&self, scope: &str, listed: &HashSet<&str>) -> bool {
        self.notes
            .get(scope)
            .is_some_and(|notes| notes.keys().any(|note| !listed.contains(note.as_str())))
    }

    /// Drops the memberships of the scope's notes that are not in `keep` (its notes and its trash).
    pub fn prune(&mut self, scope: &str, keep: &BTreeSet<String>) {
        if let Some(notes) = self.notes.get_mut(scope) {
            notes.retain(|note, _| keep.contains(note));
        }
        self.drop_empty();
    }
}

/// What a read of the file found.
enum Read {
    Valid(Categories),
    Missing,
    /// Not JSON, another version or shape, or oversized: never written over unseen.
    Unreadable,
    /// The read itself failed (rights, a disk error); logged.
    Failed,
}

fn read_disk(path: &Path) -> Read {
    match read_capped(path, MAX_CATEGORIES_BYTES) {
        Ok(Some(bytes)) => Categories::parse(&bytes).map_or(Read::Unreadable, Read::Valid),
        Ok(None) => Read::Unreadable,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Read::Missing,
        Err(error) => {
            eprintln!(
                "hangar-note: not read: {}",
                crate::fsio::storage_log_io(path, &error)
            );
            Read::Failed
        }
    }
}

/// The categories in memory, written through on every change over the file as it is then.
#[derive(Debug)]
pub struct CategoryStore {
    path: PathBuf,
    lock_path: PathBuf,
    data: Mutex<Categories>,
}

impl CategoryStore {
    /// Opens `path` (normally `<data>/categories.json`). An unreadable file is set aside only with
    /// [`MetaWrites::Allowed`]; otherwise it stays untouched until a change finds it.
    pub fn open(path: &Path, writes: MetaWrites) -> Self {
        let data = match read_disk(path) {
            Read::Valid(data) => data,
            Read::Unreadable => {
                if writes == MetaWrites::Allowed {
                    set_aside(path);
                } else {
                    eprintln!(
                        "hangar-note: categories.json unreadable; left in place while read only"
                    );
                }
                Categories::default()
            }
            Read::Missing | Read::Failed => Categories::default(),
        };
        Self {
            path: path.to_path_buf(),
            lock_path: lock_path_beside(path),
            data: Mutex::new(data),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the file again (another process may have changed it) and answers the categories. An
    /// unreadable or missing file reads as none; a failed read keeps what memory holds.
    pub fn refresh(&self) -> Vec<Category> {
        let mut data = lock(&self.data);
        match read_disk(&self.path) {
            Read::Valid(fresh) => *data = fresh,
            Read::Missing | Read::Unreadable => *data = Categories::default(),
            Read::Failed => {}
        }
        data.list().to_vec()
    }

    /// The categories as last read or written.
    pub fn list(&self) -> Vec<Category> {
        lock(&self.data).list().to_vec()
    }

    /// The IDs of a note's categories, in their order.
    pub fn of(&self, scope: &str, note: &str) -> Vec<String> {
        lock(&self.data).of(scope, note)
    }

    pub fn has_others(&self, scope: &str, listed: &HashSet<&str>) -> bool {
        lock(&self.data).has_others(scope, listed)
    }

    /// Applies one change to the file as it is now, under the lock file, and writes it when
    /// something changed. A missing file or a failed read takes the categories in memory; an
    /// unreadable file is set aside first. A refused change writes nothing.
    fn change<T>(
        &self,
        apply: impl FnOnce(&mut Categories) -> Result<T, CategoryError>,
    ) -> Result<T, CategoryError> {
        let io_error = |path: &Path, source| CategoryError::Io {
            path: path.to_path_buf(),
            source,
        };
        let _held = take_lock(&self.lock_path, CATEGORIES_LOCK_WAIT, CATEGORIES_LOCK_RETRY)
            .map_err(|source| io_error(&self.lock_path, source))?;
        let mut data = lock(&self.data);
        let (current, unreadable) = match read_disk(&self.path) {
            Read::Valid(fresh) => (fresh, false),
            Read::Missing | Read::Failed => (data.clone(), false),
            Read::Unreadable => (data.clone(), true),
        };
        let mut next = current.clone();
        let answer = match apply(&mut next) {
            Ok(answer) => answer,
            Err(error) => {
                if !unreadable {
                    *data = current;
                }
                return Err(error);
            }
        };
        if next == current {
            *data = next;
            return Ok(answer);
        }
        if unreadable {
            try_set_aside(&self.path).map_err(|source| io_error(&self.path, source))?;
        }
        let bytes = next
            .to_bytes()
            .map_err(|error| io_error(&self.path, io::Error::other(error)))?;
        // A file past the read limit would read as unreadable and be set aside on the next change,
        // taking every category with it: such a change is refused instead (`too-large`).
        if bytes.len() > MAX_CATEGORIES_BYTES {
            let error = io::Error::new(io::ErrorKind::FileTooLarge, "categories.json too large");
            return Err(io_error(&self.path, error));
        }
        write_atomic(&self.path, &bytes).map_err(|source| io_error(&self.path, source))?;
        *data = next;
        Ok(answer)
    }

    /// A new category with a fresh ID, in `color` or the next free one.
    pub fn create(&self, name: &str, color: Option<NoteColor>) -> Result<Category, CategoryError> {
        let id = uuid::Uuid::new_v4().to_string();
        self.change(|data| data.create(&id, name, color))
    }

    pub fn update(
        &self,
        id: &str,
        name: Option<&str>,
        color: Option<NoteColor>,
    ) -> Result<Category, CategoryError> {
        self.change(|data| data.update(id, name, color))
    }

    /// Moves a category and answers all of them in their new order.
    pub fn move_to(&self, id: &str, to: usize) -> Result<Vec<Category>, CategoryError> {
        self.change(|data| {
            data.move_to(id, to)?;
            Ok(data.list().to_vec())
        })
    }

    pub fn delete(&self, id: &str) -> Result<DeletedCategory, CategoryError> {
        self.change(|data| data.delete(id))
    }

    pub fn restore(&self, deleted: &DeletedCategory) -> Result<Category, CategoryError> {
        self.change(|data| data.restore(deleted))
    }

    pub fn set_member(
        &self,
        scope: &str,
        note: &str,
        id: &str,
        member: bool,
    ) -> Result<Vec<String>, CategoryError> {
        self.change(|data| data.set_member(scope, note, id, member))
    }

    /// [`CategoryStore::set_member`] for several notes, given as scope key and note ID, in one
    /// write of the file.
    pub(crate) fn set_members(
        &self,
        notes: &[(&str, &str)],
        id: &str,
        member: bool,
    ) -> Result<(), CategoryError> {
        self.change(|data| {
            for (scope, note) in notes {
                data.set_member(scope, note, id, member)?;
            }
            Ok(())
        })
    }

    pub fn carry_over(&self, scope: &str, from: &str, to: &str) -> Result<(), CategoryError> {
        self.change(|data| {
            data.carry_over(scope, from, to);
            Ok(())
        })
    }

    /// Drops the memberships of one note: it is locked.
    pub(crate) fn forget_note(&self, scope: &str, note: &str) -> Result<(), CategoryError> {
        self.change(|data| {
            if let Some(notes) = data.notes.get_mut(scope) {
                notes.remove(note);
            }
            data.drop_empty();
            Ok(())
        })
    }

    pub fn prune(&self, scope: &str, keep: &BTreeSet<String>) -> Result<(), CategoryError> {
        self.change(|data| {
            data.prune(scope, keep);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::fs;

    const C1: &str = "11111111-1111-4111-8111-111111111111";
    const C2: &str = "22222222-2222-4222-8222-222222222222";
    const C3: &str = "33333333-3333-4333-8333-333333333333";
    const N1: &str = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
    const N2: &str = "2d3e4f5a-6b7c-4d8e-9fa0-b1c2d3e4f5a6";
    const SCOPE: &str = "0123456789abcdef0123456789abcdef";

    fn three() -> Categories {
        let mut data = Categories::default();
        data.create(C1, "Work", None).unwrap();
        data.create(C2, "Home", None).unwrap();
        data.create(C3, "Ideas", Some(NoteColor::Rose)).unwrap();
        data
    }

    fn names(data: &Categories) -> Vec<&str> {
        data.list().iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn names_follow_the_title_rules_and_stay_unique() {
        let mut data = three();
        assert_eq!(validate_category_name("  Work \u{200B}").unwrap(), "Work");
        for bad in ["", "   ", "a\nb", "a\u{2028}b", &"x".repeat(41)] {
            assert!(
                matches!(
                    data.create(N1, bad, None),
                    Err(CategoryError::InvalidName(_))
                ),
                "{bad:?}"
            );
        }
        assert!(validate_category_name(&"ü".repeat(40)).is_ok());
        assert!(matches!(
            data.create(N1, "wORK", None),
            Err(CategoryError::Exists)
        ));
        // Renaming to itself in another case is fine, to another's name is not.
        assert_eq!(data.update(C1, Some("WORK"), None).unwrap().name, "WORK");
        assert!(matches!(
            data.update(C2, Some("work"), None),
            Err(CategoryError::Exists)
        ));
        assert_eq!(CategoryError::Exists.code(), "category-exists");
        assert_eq!(CategoryError::InvalidName("x").code(), "invalid-title");
    }

    #[test]
    fn new_categories_take_the_next_free_color() {
        let data = three();
        let colors: Vec<_> = data.list().iter().map(|c| c.color).collect();
        assert_eq!(
            colors,
            [NoteColor::Lemon, NoteColor::Peach, NoteColor::Rose]
        );
        assert_eq!(data.next_color(), NoteColor::Mint);
        let mut full = Categories::default();
        for (n, color) in NoteColor::CLASSIC.iter().enumerate() {
            let id = format!("{n:08}-1111-4111-8111-111111111111");
            full.create(&id, &format!("c{n}"), Some(*color)).unwrap();
        }
        // All used: the one after the last.
        assert_eq!(full.next_color(), NoteColor::Lemon);
    }

    #[test]
    fn at_most_fifty_categories() {
        let mut data = Categories::default();
        for n in 0..MAX_CATEGORIES {
            let id = format!("{n:08}-1111-4111-8111-111111111111");
            data.create(&id, &format!("c{n}"), None).unwrap();
        }
        let refused = data.create(C1, "one more", None);
        assert!(matches!(refused, Err(CategoryError::Limit)));
        assert_eq!(CategoryError::Limit.code(), "category-limit");
    }

    #[test]
    fn the_order_changes_by_moving() {
        let mut data = three();
        data.move_to(C3, 0).unwrap();
        assert_eq!(names(&data), ["Ideas", "Work", "Home"]);
        data.move_to(C3, 99).unwrap();
        assert_eq!(names(&data), ["Work", "Home", "Ideas"]);
        assert!(matches!(data.move_to(N1, 0), Err(CategoryError::Unknown)));
        assert!(matches!(
            data.move_to("not-an-id", 0),
            Err(CategoryError::InvalidId)
        ));
        assert_eq!(CategoryError::Unknown.code(), "not-found");
    }

    #[test]
    fn a_note_is_in_many_categories_in_their_order() {
        let mut data = three();
        data.set_member("general", N1, C3, true).unwrap();
        let ids = data.set_member("general", N1, C1, true).unwrap();
        assert_eq!(ids, [C1, C3]);
        // Twice is once.
        assert_eq!(data.set_member("general", N1, C1, true).unwrap(), [C1, C3]);
        // Another scope with the same ID is another note.
        assert!(data.of(SCOPE, N1).is_empty());
        assert_eq!(data.set_member("general", N1, C1, false).unwrap(), [C3]);
        data.set_member("general", N1, C3, false).unwrap();
        assert!(data.notes.is_empty());
        assert!(matches!(
            data.set_member("../x", N1, C1, true),
            Err(CategoryError::InvalidId)
        ));
        assert!(matches!(
            data.set_member("general", N1, N2, true),
            Err(CategoryError::Unknown)
        ));
    }

    #[test]
    fn deleting_a_category_with_notes_can_be_undone() {
        let mut data = three();
        data.set_member("general", N1, C2, true).unwrap();
        data.set_member(SCOPE, N2, C2, true).unwrap();
        data.set_member(SCOPE, N2, C1, true).unwrap();
        let before = data.clone();
        let deleted = data.delete(C2).unwrap();
        assert_eq!(deleted.position, 1);
        assert_eq!(deleted.members.len(), 2);
        assert_eq!(names(&data), ["Work", "Ideas"]);
        assert!(data.of("general", N1).is_empty());
        assert_eq!(data.of(SCOPE, N2), [C1]);
        data.restore(&deleted).unwrap();
        assert_eq!(data, before);
        // Undo twice changes nothing more.
        data.restore(&deleted).unwrap();
        assert_eq!(data, before);
        // Restoring checks what a window sends.
        let mut forged = deleted.clone();
        forged.category.id = N2.to_owned();
        forged.members.push(Member {
            scope: "..".into(),
            note: N1.into(),
        });
        assert!(matches!(
            data.restore(&forged),
            Err(CategoryError::InvalidId)
        ));
    }

    #[test]
    fn memberships_follow_a_new_id_and_orphans_go() {
        let mut data = three();
        data.set_member("general", N1, C1, true).unwrap();
        data.set_member("general", N2, C2, true).unwrap();
        data.set_member(SCOPE, N1, C3, true).unwrap();
        data.carry_over("general", N1, C3);
        assert!(data.of("general", N1).is_empty());
        assert_eq!(data.of("general", C3), [C1]);
        let listed: HashSet<&str> = [C3].into();
        assert!(data.has_others("general", &listed));
        data.prune("general", &[C3.to_owned()].into());
        assert!(data.of("general", N2).is_empty());
        assert_eq!(data.of("general", C3), [C1]);
        // Other scopes stay.
        assert_eq!(data.of(SCOPE, N1), [C3]);
        assert!(!data.has_others("general", &listed));
    }

    #[test]
    fn the_file_is_untrusted_and_unknown_fields_survive() {
        let json = serde_json::json!({
            "version": 1,
            "future": { "x": 1 },
            "categories": [
                { "id": C1, "name": "Work", "color": "sky", "icon": "star" },
                { "id": C1, "name": "Twice", "color": "mint" },
                { "id": C2, "name": "work", "color": "mint" },
                { "id": "C3", "name": "Upper", "color": "mint" },
                { "id": C3, "name": "Neon", "color": "neon" },
                { "id": N1, "name": "bad\nname", "color": "mint" },
                { "name": "no id" },
                "garbage"
            ],
            "notes": {
                "general": { N1: [C1, C1, C2, C3], "nope": [C1], N2: "x" },
                "../evil": { N1: [C1] },
                SCOPE: []
            }
        });
        let data = Categories::parse(json.to_string().as_bytes()).unwrap();
        assert_eq!(names(&data), ["Work", "Neon"]);
        assert_eq!(data.list()[1].color, NoteColor::Lemon);
        assert_eq!(data.of("general", N1), [C1, C3]);
        assert_eq!(data.notes.len(), 1);
        let written: Value = serde_json::from_slice(&data.to_bytes().unwrap()).unwrap();
        assert_eq!(written["future"], serde_json::json!({ "x": 1 }));
        assert_eq!(written["categories"][0]["icon"], "star");
        assert_eq!(written["version"], 1);
        for bad in [
            &b"{ cut"[..],
            br#"{"version":2,"categories":[]}"#,
            br#"{"categories":[]}"#,
            br#"{"version":1,"categories":{}}"#,
            b"[]",
        ] {
            assert!(Categories::parse(bad).is_none());
        }
    }

    #[test]
    fn two_stores_on_one_file_keep_each_others_changes() {
        let dir = TempDir::new("categories-two");
        let path = dir.path().join(CATEGORIES_FILE);
        let a = CategoryStore::open(&path, MetaWrites::Allowed);
        let b = CategoryStore::open(&path, MetaWrites::Allowed);
        let work = a.create("Work", None).unwrap();
        // B's copy is stale, its change applies to the file as it is now.
        let home = b.create("Home", None).unwrap();
        assert_eq!(home.color, NoteColor::Peach);
        assert!(matches!(a.create("home", None), Err(CategoryError::Exists)));
        a.set_member("general", N1, &home.id, true).unwrap();
        b.set_member("general", N1, &work.id, true).unwrap();
        let fresh = CategoryStore::open(&path, MetaWrites::Deferred);
        assert_eq!(fresh.of("general", N1), [work.id.clone(), home.id.clone()]);
        assert_eq!(a.refresh().len(), 2);
        assert_eq!(a.of("general", N1).len(), 2);
        assert!(dir.path().join(".categories.json.lock").is_file());
        // Pretty JSON of version 1.
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("{\n  \"version\": 1,"), "{text}");
    }

    #[test]
    fn a_broken_file_is_set_aside_before_a_write_and_never_overwritten_unseen() {
        let dir = TempDir::new("categories-broken");
        let path = dir.path().join(CATEGORIES_FILE);
        fs::write(&path, b"{ broken marker-cat-4a1").unwrap();
        let reader = CategoryStore::open(&path, MetaWrites::Deferred);
        assert!(reader.list().is_empty());
        assert_eq!(fs::read(&path).unwrap(), b"{ broken marker-cat-4a1");
        reader.create("Work", None).unwrap();
        let broken: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("categories.json.broken-")
            })
            .collect();
        assert_eq!(broken.len(), 1);
        assert_eq!(
            fs::read(broken[0].path()).unwrap(),
            b"{ broken marker-cat-4a1"
        );
        assert_eq!(
            CategoryStore::open(&path, MetaWrites::Allowed).list()[0].name,
            "Work"
        );
    }

    #[test]
    fn a_refused_change_writes_nothing() {
        let dir = TempDir::new("categories-refused");
        let path = dir.path().join(CATEGORIES_FILE);
        let store = CategoryStore::open(&path, MetaWrites::Allowed);
        assert!(store.create("", None).is_err());
        assert!(!path.exists());
        assert!(store.update(C1, Some("x"), None).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn a_change_that_would_outgrow_the_read_limit_is_refused() {
        let dir = TempDir::new("categories-too-large");
        let path = dir.path().join(CATEGORIES_FILE);
        let store = CategoryStore::open(&path, MetaWrites::Allowed);
        let work = store.create("Work", None).unwrap();
        let before = fs::read(&path).unwrap();
        let deleted = store.delete(&work.id).unwrap();
        let before_restore = fs::read(&path).unwrap();
        assert_ne!(before, before_restore);
        // An undo handed back with far more memberships than any file may hold.
        let forged = DeletedCategory {
            members: (0..120_000u32)
                .map(|n| Member {
                    scope: "general".into(),
                    note: format!("{n:08x}-0000-4000-8000-000000000000"),
                })
                .collect(),
            ..deleted
        };
        let refused = store.restore(&forged).unwrap_err();
        assert_eq!(refused.code(), "too-large");
        assert_eq!(fs::read(&path).unwrap(), before_restore);
        assert!(store.list().is_empty());
    }

    #[test]
    fn a_newer_color_keeps_a_classic_one_in_the_old_field() {
        let mut data = Categories::default();
        data.create(C3, "Ideas", Some(NoteColor::Teal)).unwrap();
        let bytes = data.to_bytes().unwrap();
        let file: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(file["categories"][0]["color"], "mint");
        assert_eq!(file["categories"][0]["shade"], "teal");
        let read = Categories::parse(&bytes).unwrap();
        assert_eq!(read.list()[0].color, NoteColor::Teal);
        assert_eq!(read, data);

        // An older build recolors the category and keeps the field it does not know.
        let mut file = file;
        file["categories"][0]["color"] = "rose".into();
        let read = Categories::parse(&serde_json::to_vec(&file).unwrap()).unwrap();
        assert_eq!(read.list()[0].color, NoteColor::Rose);
    }
}
