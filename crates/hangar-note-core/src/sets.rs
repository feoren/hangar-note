//! Desk sets (ADR 0048): the sticky notes on the desktop, with their places and tabs, saved under
//! a name and brought back with one click. Kept in `sets.json` in Hangar Note's data folder, never
//! in Hangar's files:
//!
//! ```json
//! { "version": 1, "sets": [ { "id": "<uuid>", "name": "Work", "notes": [
//!   { "scope": "general", "note": "<uuid>", "bounds": { "x": 0, "y": 0, "width": 320,
//!     "height": 320 }, "onTop": false, "rolledUp": false,
//!     "tabs": { "group": 1, "order": 0, "active": true } } ] } ] }
//! ```
//!
//! A set holds private notes only; shared notes need their vault open and stay as they are. The
//! file is untrusted and read tolerantly: whatever breaks a rule is dropped, the rest counts.
//! Changes go through [`DocStore`], so two processes never write back a stale copy.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

use crate::docfile::{DocIo, DocStore, Document};
use crate::fsio::{lock, StorageCode};
use crate::meta::{Bounds, MetaError, MetaStore, MetaWrites, NoteLook, TabPlace};
use crate::notes::{check_id, is_folder_key, validate_title, NotesError, INVALID_ID_CODE};
use crate::service::NoteKey;
use crate::ui::tabs;
use crate::vault::desk::is_shared_scope;

pub const SETS_FILE: &str = "sets.json";
const SETS_VERSION: u32 = 1;
pub const MAX_SETS: usize = 20;
pub const MAX_SET_NOTES: usize = 100;
pub const MAX_SET_NAME_CHARS: usize = 40;
const MAX_SETS_BYTES: usize = 1024 * 1024;
/// Changes "Undo" can still take back in this run.
const MAX_UNDO: usize = 10;

pub const SET_EXISTS_CODE: &str = "set-exists";
pub const SET_LIMIT_CODE: &str = "set-limit";
/// No sticky note is on the desktop, or more than a set holds.
pub const SET_EMPTY_CODE: &str = "set-empty";

/// A note's place among the tabs of one window, within its set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetTab {
    pub group: u32,
    pub order: u32,
    pub active: bool,
}

/// One sticky note as a set keeps it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetNote {
    pub scope: String,
    pub note: String,
    pub bounds: Option<Bounds>,
    pub on_top: bool,
    pub rolled_up: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tabs: Option<SetTab>,
}

impl SetNote {
    pub fn key(&self) -> NoteKey {
        NoteKey {
            scope: self.scope.clone(),
            id: self.note.clone(),
        }
    }

    /// `None` for anything that names no private note; a broken place or tab entry is forgotten.
    fn parse(value: &Value) -> Option<Self> {
        let scope = value.get("scope")?.as_str()?;
        let note = value.get("note")?.as_str()?;
        if !is_folder_key(scope)
            || is_shared_scope(scope)
            || !check_id(note).is_ok_and(|n| n == note)
        {
            return None;
        }
        let flag = |name: &str| value.get(name).and_then(Value::as_bool).unwrap_or(false);
        let field = |name: &str| value.get(name).cloned().unwrap_or(Value::Null);
        Some(Self {
            scope: scope.to_owned(),
            note: note.to_owned(),
            bounds: serde_json::from_value::<Bounds>(field("bounds"))
                .ok()
                .filter(Bounds::plausible),
            on_top: flag("onTop"),
            rolled_up: flag("rolledUp"),
            tabs: serde_json::from_value(field("tabs")).ok(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeskSet {
    pub id: String,
    pub name: String,
    pub notes: Vec<SetNote>,
}

impl DeskSet {
    fn parse(value: &Value) -> Option<Self> {
        let id = value.get("id")?.as_str()?;
        if !check_id(id).is_ok_and(|checked| checked == id) {
            return None;
        }
        let name = validate_set_name(value.get("name")?.as_str()?).ok()?;
        let mut seen = HashSet::new();
        let notes = value
            .get("notes")?
            .as_array()?
            .iter()
            .filter_map(SetNote::parse)
            .filter(|note| seen.insert(note.key()))
            .take(MAX_SET_NOTES)
            .collect();
        Some(Self {
            id: id.to_owned(),
            name,
            notes,
        })
    }
}

/// A set as a window and the tray learn it: never which notes it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetRow {
    pub id: String,
    pub name: String,
    /// How many sticky notes it holds.
    pub count: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum SetError {
    #[error("Invalid set name: {0}")]
    InvalidName(&'static str),
    #[error("A set with that name exists already")]
    Exists,
    #[error("No more sets allowed")]
    Limit,
    #[error("No sticky notes to save, or too many")]
    Empty,
    #[error("Unknown set")]
    Unknown,
    #[error("Invalid set ID")]
    InvalidId,
    #[error(transparent)]
    Meta(#[from] MetaError),
    #[error(transparent)]
    Io(#[from] DocIo),
}

impl SetError {
    /// The fixed code of every variant (security review B4).
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidName(_) => crate::notes::INVALID_TITLE_CODE,
            Self::Exists => SET_EXISTS_CODE,
            Self::Limit => SET_LIMIT_CODE,
            Self::Empty => SET_EMPTY_CODE,
            Self::Unknown => StorageCode::NotFound.as_str(),
            Self::InvalidId => INVALID_ID_CODE,
            Self::Meta(error) => error.code(),
            Self::Io(error) => error.code().as_str(),
        }
    }
}

impl Serialize for SetError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// A set's name by the rules of note titles, at most [`MAX_SET_NAME_CHARS`] characters.
pub fn validate_set_name(name: &str) -> Result<String, SetError> {
    let name = validate_title(name).map_err(|error| match error {
        NotesError::InvalidTitle(reason) => SetError::InvalidName(reason),
        _ => SetError::InvalidName("invalid"),
    })?;
    if name.chars().count() > MAX_SET_NAME_CHARS {
        return Err(SetError::InvalidName("too long"));
    }
    Ok(name)
}

/// All sets in the order they were made. Pure.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DeskSets {
    list: Vec<DeskSet>,
}

impl DeskSets {
    pub fn list(&self) -> &[DeskSet] {
        &self.list
    }

    fn position(&self, id: &str) -> Result<usize, SetError> {
        let id = check_id(id).map_err(|_| SetError::InvalidId)?;
        self.list
            .iter()
            .position(|set| set.id == id)
            .ok_or(SetError::Unknown)
    }

    fn free_name(&self, name: &str, except: Option<&str>) -> Result<String, SetError> {
        let name = validate_set_name(name)?;
        let taken = self.list.iter().any(|set| {
            Some(set.id.as_str()) != except && set.name.to_lowercase() == name.to_lowercase()
        });
        if taken {
            Err(SetError::Exists)
        } else {
            Ok(name)
        }
    }

    fn holdable(notes: &[SetNote]) -> Result<(), SetError> {
        if notes.is_empty() || notes.len() > MAX_SET_NOTES {
            Err(SetError::Empty)
        } else {
            Ok(())
        }
    }

    pub fn create(&mut self, id: &str, name: &str, notes: Vec<SetNote>) -> Result<(), SetError> {
        Self::holdable(&notes)?;
        if self.list.len() >= MAX_SETS {
            return Err(SetError::Limit);
        }
        let name = self.free_name(name, None)?;
        let id = check_id(id).map_err(|_| SetError::InvalidId)?;
        self.list.push(DeskSet { id, name, notes });
        Ok(())
    }

    /// The set holds `notes` now; returns it as it was.
    pub fn replace(&mut self, id: &str, notes: Vec<SetNote>) -> Result<DeskSet, SetError> {
        Self::holdable(&notes)?;
        let at = self.position(id)?;
        let before = self.list[at].clone();
        self.list[at].notes = notes;
        Ok(before)
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<(), SetError> {
        let at = self.position(id)?;
        let name = self.free_name(name, Some(&self.list[at].id))?;
        self.list[at].name = name;
        Ok(())
    }

    pub fn delete(&mut self, id: &str) -> Result<(usize, DeskSet), SetError> {
        let at = self.position(id)?;
        Ok((at, self.list.remove(at)))
    }

    /// "Undo": the notes the set held before, or the deleted set back where it stood. A set that
    /// is still there keeps the name it has now.
    pub fn put_back(&mut self, position: usize, set: DeskSet) -> Result<(), SetError> {
        if let Some(current) = self.list.iter_mut().find(|each| each.id == set.id) {
            current.notes = set.notes;
            return Ok(());
        }
        if self.list.len() >= MAX_SETS {
            return Err(SetError::Limit);
        }
        self.free_name(&set.name, None)?;
        self.list.insert(position.min(self.list.len()), set);
        Ok(())
    }
}

impl Document for DeskSets {
    const MAX_BYTES: usize = MAX_SETS_BYTES;

    fn parse(bytes: &[u8]) -> Option<Self> {
        let top: Value = serde_json::from_slice(bytes).ok()?;
        if top.get("version")?.as_u64()? != u64::from(SETS_VERSION) {
            return None;
        }
        let mut parsed = Self::default();
        for set in top
            .get("sets")?
            .as_array()?
            .iter()
            .filter_map(DeskSet::parse)
        {
            let new = parsed.list.len() < MAX_SETS
                && parsed.position(&set.id).is_err()
                && parsed.free_name(&set.name, None).is_ok();
            if new {
                parsed.list.push(set);
            }
        }
        Some(parsed)
    }

    fn to_bytes(&self) -> serde_json::Result<Vec<u8>> {
        #[derive(Serialize)]
        struct OnDisk<'a> {
            version: u32,
            sets: &'a [DeskSet],
        }
        serde_json::to_vec_pretty(&OnDisk {
            version: SETS_VERSION,
            sets: &self.list,
        })
    }
}

/// The sets on disk, and what "Undo" can still take back.
#[derive(Debug)]
pub struct SetStore {
    doc: DocStore<DeskSets>,
    undo: Mutex<Vec<(usize, DeskSet)>>,
}

impl SetStore {
    pub fn open(path: &Path, writes: MetaWrites) -> Self {
        Self {
            doc: DocStore::open(path, writes),
            undo: Mutex::default(),
        }
    }

    /// The sets as the file holds them now.
    pub fn list(&self) -> Vec<SetRow> {
        self.doc
            .refresh()
            .list()
            .iter()
            .map(|set| SetRow {
                id: set.id.clone(),
                name: set.name.clone(),
                count: set.notes.len(),
            })
            .collect()
    }

    /// The notes of the set `id`.
    pub fn notes(&self, id: &str) -> Result<Vec<SetNote>, SetError> {
        let sets = self.doc.refresh();
        let at = sets.position(id)?;
        Ok(sets.list()[at].notes.clone())
    }

    pub fn save(&self, name: &str, notes: Vec<SetNote>) -> Result<(), SetError> {
        let id = uuid::Uuid::new_v4().to_string();
        self.doc.change(|sets| sets.create(&id, name, notes))
    }

    pub fn update(&self, id: &str, notes: Vec<SetNote>) -> Result<(), SetError> {
        let before = self.doc.change(|sets| {
            let at = sets.position(id)?;
            sets.replace(id, notes).map(|before| (at, before))
        })?;
        self.keep(before);
        Ok(())
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<(), SetError> {
        self.doc.change(|sets| sets.rename(id, name))
    }

    pub fn delete(&self, id: &str) -> Result<(), SetError> {
        let before = self.doc.change(|sets| sets.delete(id))?;
        self.keep(before);
        Ok(())
    }

    /// Takes a locked note out of every set, also of those "Undo" would bring back. A set left
    /// without notes goes.
    pub(crate) fn forget_note(&self, note: &NoteKey) -> Result<(), SetError> {
        let is_it = |held: &SetNote| held.scope == note.scope && held.note == note.id;
        self.doc.change(|sets| {
            for set in &mut sets.list {
                set.notes.retain(|held| !is_it(held));
            }
            sets.list.retain(|set| !set.notes.is_empty());
            Ok::<_, SetError>(())
        })?;
        let mut undo = lock(&self.undo);
        for (_, set) in undo.iter_mut() {
            set.notes.retain(|held| !is_it(held));
        }
        undo.retain(|(_, set)| !set.notes.is_empty());
        Ok(())
    }

    /// Takes back the last update or delete of the set `id`: the window names it, never hands
    /// its content back.
    pub fn restore(&self, id: &str) -> Result<(), SetError> {
        let (position, set) = lock(&self.undo)
            .iter()
            .rev()
            .find(|(_, set)| set.id == id)
            .cloned()
            .ok_or(SetError::Unknown)?;
        self.doc.change(|sets| sets.put_back(position, set))?;
        lock(&self.undo).retain(|(_, set)| set.id != id);
        Ok(())
    }

    fn keep(&self, before: (usize, DeskSet)) {
        let mut undo = lock(&self.undo);
        if undo.len() >= MAX_UNDO {
            undo.remove(0);
        }
        undo.push(before);
    }
}

// ---- The desktop ------------------------------------------------------------------------------

fn private_open(meta: &MetaStore) -> impl Iterator<Item = (NoteKey, NoteLook)> {
    meta.open_notes()
        .into_iter()
        .filter(|(scope, _, _)| !is_shared_scope(scope))
        .map(|(scope, id, look)| (NoteKey { scope, id }, look))
}

/// The private sticky notes on the desktop as a set keeps them. The tabs of a window share its
/// place, "keep on top" and rolled-up state: those of the shown one. `skip` leaves out what is
/// not the person's arrangement, such as a note that only peeks.
pub fn snapshot(meta: &MetaStore, skip: impl Fn(&NoteKey) -> bool) -> Vec<SetNote> {
    let mut groups: BTreeMap<NoteKey, (u32, u32, bool, NoteKey)> = BTreeMap::new();
    let mut next_group = 0;
    for (key, _) in private_open(meta) {
        if groups.contains_key(&key) {
            continue;
        }
        let Some(group) = tabs::group_of(meta, &key) else {
            continue;
        };
        next_group += 1;
        let front = group.active().key.clone();
        for (order, member) in (0u32..).zip(group.tabs()) {
            let active = member.key == front;
            groups.insert(
                member.key.clone(),
                (next_group, order, active, front.clone()),
            );
        }
    }
    private_open(meta)
        .filter(|(key, _)| !skip(key))
        .map(|(key, look)| {
            let place = groups.get(&key);
            let shown = place.map_or(look, |(_, _, _, front)| meta.get(&front.scope, &front.id));
            SetNote {
                tabs: place.map(|&(group, order, active, _)| SetTab {
                    group,
                    order,
                    active,
                }),
                bounds: shown.bounds,
                on_top: shown.on_top,
                rolled_up: shown.rolled_up,
                scope: key.scope,
                note: key.id,
            }
        })
        .collect()
}

/// How many notes of the set are gone: deleted, archived, or never a private note.
pub fn missing(notes: &[SetNote], usable: impl Fn(&NoteKey) -> bool) -> usize {
    notes.iter().filter(|note| !usable(&note.key())).count()
}

/// The sticky notes on the desktop that a switch to `notes` sends back into the list. `usable`
/// tells whether a note of the set is still there to be shown.
pub fn leaving(
    meta: &MetaStore,
    notes: &[SetNote],
    usable: impl Fn(&NoteKey) -> bool,
) -> Vec<NoteKey> {
    let staying: HashSet<NoteKey> = notes
        .iter()
        .map(SetNote::key)
        .filter(|key| usable(key))
        .collect();
    private_open(meta)
        .map(|(key, _)| key)
        .filter(|key| !staying.contains(key))
        .collect()
}

/// Who saved, of those a switch asked.
#[derive(Debug, Clone, Default)]
pub struct Saved {
    pub notes: HashSet<NoteKey>,
    /// The notes area saved, or has no window.
    pub hub: bool,
}

/// The windows a switch talks to.
pub trait LeavingViews {
    /// Whether the view of `key` has not rendered yet, so nothing was typed into it.
    fn loading(&self, key: &NoteKey) -> bool;
    /// Asks the views of `keys`, and the notes area, to save.
    fn save(&self, keys: &[NoteKey]) -> Saved;
    /// Takes the windows of `keys` off the screen, so nothing more is typed into them.
    fn hide(&self, keys: &[NoteKey]);
}

/// Which of the notes about to leave the desktop may: saved, then hidden, then saved once more,
/// so nothing typed in between is lost with the window. A view that still has not rendered
/// holds nothing typed. `None`: the notes area did not save, and the switch must not happen.
pub fn save_leaving(views: &impl LeavingViews, leaving: &[NoteKey]) -> Option<HashSet<NoteKey>> {
    let (loading, ready): (Vec<NoteKey>, Vec<NoteKey>) =
        leaving.iter().cloned().partition(|key| views.loading(key));
    let first = views.save(&ready);
    if !first.hub {
        return None;
    }
    views.hide(leaving);
    let still: HashSet<&NoteKey> = leaving.iter().filter(|key| views.loading(key)).collect();
    // Those that saved, and those that have rendered since they were found loading.
    let again: Vec<NoteKey> = leaving
        .iter()
        .filter(|key| !still.contains(key) && (loading.contains(key) || first.notes.contains(key)))
        .cloned()
        .collect();
    let second = views.save(&again);
    if !second.hub {
        return None;
    }
    Some(
        leaving
            .iter()
            .filter(|key| still.contains(key) || second.notes.contains(key))
            .cloned()
            .collect(),
    )
}

/// What a switch did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    /// The notes of the set that are on the desktop now.
    pub shown: Vec<NoteKey>,
    /// Notes that left the desktop.
    pub left: Vec<NoteKey>,
    /// Notes that are not in the set but stay, since they are not known to be saved.
    pub stuck: Vec<NoteKey>,
}

/// Puts the desktop as `notes` says, in one write of `meta.json`: the set's notes onto it with
/// their places and tabs, every other note in `saved` off it. A note not in `saved` stays on the
/// desktop in a window of its own. Notes that are not `usable` (deleted, archived) are skipped.
pub fn apply(
    meta: &MetaStore,
    notes: &[SetNote],
    usable: impl Fn(&NoteKey) -> bool,
    saved: &HashSet<NoteKey>,
) -> Result<Applied, MetaError> {
    let mut wanted: BTreeMap<NoteKey, &SetNote> = BTreeMap::new();
    for note in notes {
        let key = note.key();
        if !is_shared_scope(&key.scope) && usable(&key) {
            wanted.insert(key, note);
        }
    }
    // Tab groups that still have at least two notes, numbered anew.
    let mut groups: BTreeMap<u32, Vec<(u32, bool, &NoteKey)>> = BTreeMap::new();
    for (key, note) in &wanted {
        if let Some(tab) = note.tabs {
            groups
                .entry(tab.group)
                .or_default()
                .push((tab.order, tab.active, key));
        }
    }
    let mut places: BTreeMap<&NoteKey, TabPlace> = BTreeMap::new();
    let kept = groups.values_mut().filter(|members| members.len() > 1);
    for (group, members) in (1u32..).zip(kept) {
        members.sort_by_key(|(order, _, _)| *order);
        let active = members
            .iter()
            .position(|(_, active, _)| *active)
            .unwrap_or(0);
        for (order, (_, _, key)) in (0u32..).zip(members.iter()) {
            let place = TabPlace {
                group,
                order,
                tab: order + 1,
                active: order as usize == active,
            };
            places.insert(key, place);
        }
    }
    let mut applied = Applied::default();
    meta.edit_looks(|looks| {
        applied = Applied::default();
        for (scope, entries) in looks.iter_mut() {
            if is_shared_scope(scope) {
                continue;
            }
            for (id, look) in entries.iter_mut() {
                let key = NoteKey {
                    scope: scope.clone(),
                    id: id.clone(),
                };
                if wanted.contains_key(&key) {
                    continue;
                }
                look.tabs = None;
                if !look.open {
                    continue;
                }
                if saved.contains(&key) {
                    look.open = false;
                    applied.left.push(key);
                } else {
                    applied.stuck.push(key);
                }
            }
        }
        for (key, note) in &wanted {
            let look = looks
                .entry(key.scope.clone())
                .or_default()
                .entry(key.id.clone())
                .or_default();
            look.open = true;
            look.bounds = note.bounds.or(look.bounds);
            look.on_top = note.on_top;
            look.rolled_up = note.rolled_up;
            look.tabs = places.get(key).copied();
            applied.shown.push(key.clone());
        }
        true
    })?;
    Ok(applied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    const A: &str = "11111111-1111-4111-8111-111111111111";
    const B: &str = "22222222-2222-4222-8222-222222222222";
    const C: &str = "33333333-3333-4333-8333-333333333333";
    const SET: &str = "44444444-4444-4444-8444-444444444444";

    fn key(id: &str) -> NoteKey {
        NoteKey {
            scope: "general".to_owned(),
            id: id.to_owned(),
        }
    }

    fn place(x: f64) -> Bounds {
        Bounds {
            x,
            y: 10.0,
            width: 300.0,
            height: 200.0,
        }
    }

    fn note(id: &str, x: f64, tabs: Option<(u32, bool)>) -> SetNote {
        SetNote {
            scope: "general".to_owned(),
            note: id.to_owned(),
            bounds: Some(place(x)),
            on_top: false,
            rolled_up: false,
            tabs: tabs.map(|(order, active)| SetTab {
                group: 7,
                order,
                active,
            }),
        }
    }

    fn open(meta: &MetaStore, id: &str, x: f64) {
        meta.update("general", id, |look| {
            look.open = true;
            look.bounds = Some(place(x));
        })
        .unwrap();
    }

    fn meta(dir: &TempDir) -> MetaStore {
        MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed)
    }

    #[test]
    fn a_set_is_saved_renamed_deleted_and_brought_back() {
        let dir = TempDir::new("sets");
        let store = SetStore::open(&dir.path().join(SETS_FILE), MetaWrites::Allowed);
        store.save(" Work ", vec![note(A, 1.0, None)]).unwrap();
        assert!(matches!(
            store.save("work", vec![note(A, 1.0, None)]),
            Err(SetError::Exists)
        ));
        assert!(matches!(
            store.save("Home", Vec::new()),
            Err(SetError::Empty)
        ));
        let id = store.list()[0].id.clone();
        store.rename(&id, "Office").unwrap();
        store
            .update(&id, vec![note(A, 1.0, None), note(B, 2.0, None)])
            .unwrap();
        assert_eq!(store.list()[0].count, 2);
        // Undo of the update gives the notes back, never the former name.
        store.rename(&id, "Study").unwrap();
        store.restore(&id).unwrap();
        assert_eq!(store.list()[0].count, 1);
        assert_eq!(store.list()[0].name, "Study");
        store.rename(&id, "Office").unwrap();
        store.delete(&id).unwrap();
        assert!(store.list().is_empty());
        store.restore(&id).unwrap();
        assert_eq!(store.list()[0].name, "Office");
        assert!(matches!(store.restore(&id), Err(SetError::Unknown)));
        assert!(matches!(store.notes("nonsense"), Err(SetError::InvalidId)));
    }

    #[test]
    fn the_number_of_sets_is_limited() {
        let mut sets = DeskSets::default();
        for n in 0..MAX_SETS {
            let id = uuid::Uuid::new_v4().to_string();
            sets.create(&id, &format!("Set {n}"), vec![note(A, 1.0, None)])
                .unwrap();
        }
        assert!(matches!(
            sets.create(SET, "One more", vec![note(A, 1.0, None)]),
            Err(SetError::Limit)
        ));
        let long = "x".repeat(MAX_SET_NAME_CHARS + 1);
        assert!(validate_set_name(&long).is_err());
    }

    #[test]
    fn a_broken_entry_costs_only_itself() {
        let text = serde_json::json!({ "version": 1, "sets": [
            { "id": SET, "name": "Work", "notes": [
                { "scope": "general", "note": A, "bounds": { "x": 1e99, "y": 0, "width": 1, "height": 1 },
                  "tabs": "no" },
                { "scope": "general", "note": A },
                { "scope": "../x", "note": B },
                { "scope": "general", "note": "no id" },
                7
            ] },
            { "id": "no id", "name": "Lost", "notes": [] },
            { "id": A, "name": "work", "notes": [] },
            "rubbish"
        ] });
        let sets = DeskSets::parse(text.to_string().as_bytes()).unwrap();
        assert_eq!(sets.list().len(), 1);
        let notes = &sets.list()[0].notes;
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].bounds, None);
        assert_eq!(notes[0].tabs, None);
        assert!(DeskSets::parse(b"{\"version\":2,\"sets\":[]}").is_none());
    }

    #[test]
    fn a_snapshot_gives_all_tabs_of_a_window_its_place() {
        let dir = TempDir::new("sets");
        let meta = meta(&dir);
        open(&meta, A, 1.0);
        open(&meta, B, 2.0);
        tabs::join(&meta, &key(A), &key(B), None).unwrap();
        open(&meta, C, 3.0);
        let notes = snapshot(&meta, |key| key.id == C);
        assert_eq!(notes.len(), 2);
        // B is shown and took over A's place.
        assert!(notes.iter().all(|note| note.bounds == Some(place(1.0))));
        let tab = |id: &str| notes.iter().find(|n| n.note == id).unwrap().tabs.unwrap();
        assert_eq!((tab(A).order, tab(A).active), (0, false));
        assert_eq!((tab(B).order, tab(B).active), (1, true));
    }

    #[test]
    fn a_switch_shows_the_set_and_keeps_what_is_not_saved() {
        let dir = TempDir::new("sets");
        let meta = meta(&dir);
        open(&meta, A, 1.0);
        open(&meta, B, 2.0);
        let gone = "55555555-5555-4555-8555-555555555555";
        let notes = vec![
            note(C, 30.0, Some((0, false))),
            note(B, 20.0, Some((1, true))),
            note(gone, 40.0, Some((2, false))),
        ];
        let usable = |key: &NoteKey| key.id != gone;
        assert_eq!(leaving(&meta, &notes, usable), vec![key(A)]);
        // Not saved: A stays.
        let applied = apply(&meta, &notes, usable, &HashSet::new()).unwrap();
        assert_eq!(applied.stuck, vec![key(A)]);
        assert!(applied.left.is_empty());
        assert!(meta.get("general", A).open);
        assert_eq!(meta.get("general", C).bounds, Some(place(30.0)));
        let group = tabs::group_of(&meta, &key(C)).unwrap();
        assert_eq!(group.tabs().len(), 2);
        assert_eq!(group.active().key, key(B));
        assert!(!meta.get("general", gone).open);
        // Saved: A leaves.
        let applied = apply(&meta, &notes, usable, &HashSet::from([key(A)])).unwrap();
        assert_eq!(applied.left, vec![key(A)]);
        assert!(!meta.get("general", A).open);
    }

    /// ADR 0048, 0052: the program is the note's own, so a switch keeps it.
    #[test]
    fn a_switch_leaves_a_notes_program_alone() {
        let dir = TempDir::new("sets-program");
        let meta = meta(&dir);
        let excel = crate::program::ProgramName::parse("excel.exe");
        open(&meta, A, 1.0);
        meta.update("general", A, |look| look.pin_to(excel))
            .unwrap();
        for notes in [vec![note(B, 2.0, None)], vec![note(A, 3.0, None)]] {
            apply(&meta, &notes, |_| true, &HashSet::from([key(A), key(B)])).unwrap();
            assert_eq!(meta.get("general", A).only_program, excel);
        }
    }

    #[test]
    fn a_group_left_with_one_note_is_an_ordinary_sticky_note() {
        let dir = TempDir::new("sets");
        let meta = meta(&dir);
        let notes = vec![
            note(A, 1.0, Some((0, true))),
            note(B, 2.0, Some((1, false))),
        ];
        apply(&meta, &notes, |key| key.id == A, &HashSet::new()).unwrap();
        assert_eq!(meta.get("general", A).tabs, None);
        assert!(meta.get("general", A).open);
    }

    #[test]
    fn a_desktop_with_too_many_notes_is_refused_not_cut() {
        let dir = TempDir::new("sets");
        let meta = meta(&dir);
        for n in 0..=MAX_SET_NOTES {
            open(&meta, &format!("00000000-0000-4000-8000-{n:012}"), 1.0);
        }
        let notes = snapshot(&meta, |_| false);
        assert_eq!(notes.len(), MAX_SET_NOTES + 1);
        assert!(matches!(
            DeskSets::default().create(SET, "All", notes),
            Err(SetError::Empty)
        ));
    }

    #[test]
    fn missing_notes_of_a_set_are_counted() {
        let notes = vec![note(A, 1.0, None), note(B, 2.0, None)];
        assert_eq!(missing(&notes, |key| key.id == A), 1);
        assert_eq!(missing(&notes, |_| false), 2);
        assert_eq!(missing(&notes, |_| true), 0);
    }

    /// Views for `save_leaving`: who is loading before and after they are hidden, and who saves
    /// in each of the two rounds.
    #[derive(Default)]
    struct Views {
        loading: [Vec<&'static str>; 2],
        saves: [Vec<&'static str>; 2],
        hub_saves: [bool; 2],
        round: std::cell::Cell<usize>,
        hidden: std::cell::Cell<bool>,
        asked: std::cell::RefCell<Vec<Vec<String>>>,
    }

    impl LeavingViews for Views {
        fn loading(&self, key: &NoteKey) -> bool {
            self.loading[usize::from(self.hidden.get())].contains(&key.id.as_str())
        }

        fn save(&self, keys: &[NoteKey]) -> Saved {
            let round = self.round.replace(self.round.get() + 1);
            assert_eq!(self.hidden.get(), round == 1, "hidden between the rounds");
            self.asked
                .borrow_mut()
                .push(keys.iter().map(|key| key.id.clone()).collect());
            Saved {
                notes: keys
                    .iter()
                    .filter(|key| self.saves[round].contains(&key.id.as_str()))
                    .cloned()
                    .collect(),
                hub: self.hub_saves[round],
            }
        }

        fn hide(&self, _: &[NoteKey]) {
            self.hidden.set(true);
        }
    }

    #[test]
    fn only_what_saved_after_it_was_hidden_may_leave() {
        // A saves twice, B fails the second round, C does not answer at all.
        let views = Views {
            saves: [vec![A, B], vec![A]],
            hub_saves: [true, true],
            ..Views::default()
        };
        let may = save_leaving(&views, &[key(A), key(B), key(C)]).unwrap();
        assert_eq!(may, HashSet::from([key(A)]));
        assert_eq!(views.asked.borrow()[1], [A, B]);
    }

    #[test]
    fn a_view_that_renders_meanwhile_is_asked_again() {
        // A renders between the rounds and does not save; B still loads at the end; C renders
        // and saves.
        let views = Views {
            loading: [vec![A, B, C], vec![B]],
            saves: [Vec::new(), vec![C]],
            hub_saves: [true, true],
            ..Views::default()
        };
        let may = save_leaving(&views, &[key(A), key(B), key(C)]).unwrap();
        assert_eq!(may, HashSet::from([key(B), key(C)]));
        assert!(views.asked.borrow()[0].is_empty());
        assert_eq!(views.asked.borrow()[1], [A, C]);
    }

    #[test]
    fn a_notes_area_that_cannot_save_ends_the_switch() {
        for hub_saves in [[false, true], [true, false]] {
            let views = Views {
                saves: [vec![A], vec![A]],
                hub_saves,
                ..Views::default()
            };
            assert_eq!(save_leaving(&views, &[key(A)]), None);
            // Nothing is hidden before the notes area saved once.
            assert_eq!(views.hidden.get(), hub_saves[0]);
        }
    }
}
