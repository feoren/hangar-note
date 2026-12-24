//! Sticky notes as tabs of one window (ADR 0043). A group is an ordered list of private notes with
//! exactly one active note; only the active note's window is visible. The rules are pure
//! ([`Group`]); the rest applies them to `meta.json`, where each member carries a [`TabPlace`].
//! A group of one does not exist: that note is an ordinary sticky note.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use crate::bounds;
use crate::fsio::lock;
use crate::meta::{Bounds, MetaError, MetaStore, NoteLook, TabPlace};
use crate::service::NoteKey;
use crate::vault::desk::is_shared_scope;

/// The ordered tabs of one window and which of them is active. Holds at least one item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group<T> {
    tabs: Vec<T>,
    active: usize,
}

impl<T: Clone + PartialEq> Group<T> {
    pub fn new(first: T) -> Self {
        Self {
            tabs: vec![first],
            active: 0,
        }
    }

    /// A group as it was stored: items in the order of their number, the first one marked active
    /// (else the first one) active. `None` for fewer than two, which is no group.
    pub fn restore(mut stored: Vec<(u32, bool, T)>) -> Option<Self> {
        if stored.len() < 2 {
            return None;
        }
        stored.sort_by_key(|(order, _, _)| *order);
        let active = stored
            .iter()
            .position(|(_, active, _)| *active)
            .unwrap_or(0);
        Some(Self {
            tabs: stored.into_iter().map(|(_, _, item)| item).collect(),
            active,
        })
    }

    pub fn tabs(&self) -> &[T] {
        &self.tabs
    }

    pub fn active(&self) -> &T {
        &self.tabs[self.active]
    }

    /// Adds `item` right after the active tab and makes it active. One that is there already is
    /// only made active.
    pub fn add(&mut self, item: T) {
        if !self.activate(&item) {
            self.active += 1;
            self.tabs.insert(self.active, item);
        }
    }

    /// Makes `item` the active tab; `false` when it is no tab of this group.
    pub fn activate(&mut self, item: &T) -> bool {
        match self.tabs.iter().position(|tab| tab == item) {
            Some(at) => {
                self.active = at;
                true
            }
            None => false,
        }
    }

    /// Puts `item` at the place `to` (the last one for a greater number); which tab is active stays
    /// the same. `false` when it is no tab of this group or stands there already.
    pub fn move_to(&mut self, item: &T, to: usize) -> bool {
        let Some(at) = self.tabs.iter().position(|tab| tab == item) else {
            return false;
        };
        let to = to.min(self.tabs.len() - 1);
        if at == to {
            return false;
        }
        let active = self.active().clone();
        let item = self.tabs.remove(at);
        self.tabs.insert(to, item);
        self.activate(&active)
    }

    /// Takes `item` out (closed, detached, deleted). If it was active, the right neighbor becomes
    /// active, else the left one. `false` when it is no tab of this group or the only one.
    pub fn remove(&mut self, item: &T) -> bool {
        let Some(at) = self.tabs.iter().position(|tab| tab == item) else {
            return false;
        };
        if self.tabs.len() == 1 {
            return false;
        }
        self.tabs.remove(at);
        if at < self.active || self.active == self.tabs.len() {
            self.active -= 1;
        }
        true
    }
}

/// One tab as stored: its note and the number a window names it by. The number says nothing about
/// the note, so a view can be told it (ADR 0043, security).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub key: NoteKey,
    pub tab: u32,
}

type Looks = BTreeMap<String, BTreeMap<String, NoteLook>>;

fn stored_group(looks: &Looks, group: u32) -> Option<Group<Member>> {
    let mut members = Vec::new();
    // Only private notes are tabs, whatever the file says (ADR 0043).
    for (scope, notes) in looks.iter().filter(|(scope, _)| !is_shared_scope(scope)) {
        for (id, look) in notes {
            let Some(place) = look.tabs.filter(|place| look.open && place.group == group) else {
                continue;
            };
            let key = NoteKey {
                scope: scope.clone(),
                id: id.clone(),
            };
            members.push((
                place.order,
                place.active,
                Member {
                    key,
                    tab: place.tab,
                },
            ));
        }
    }
    // A view names a tab by its number, so no two share one: a repeated one is given out anew, in
    // the order of the tabs, the same on every read.
    members.sort_by_key(|(order, _, _)| *order);
    let taken: BTreeSet<u32> = members.iter().map(|(_, _, member)| member.tab).collect();
    // One counter that only moves on, so a file full of one number costs no more than any other.
    let mut spare = (1u32..).filter(|number| !taken.contains(number));
    let mut used = BTreeSet::new();
    for (_, _, member) in &mut members {
        if !used.insert(member.tab) {
            if let Some(free) = spare.next() {
                member.tab = free;
            }
        }
    }
    Group::restore(members)
}

fn look_of<'a>(looks: &'a mut Looks, key: &NoteKey) -> &'a mut NoteLook {
    looks
        .entry(key.scope.clone())
        .or_default()
        .entry(key.id.clone())
        .or_default()
}

fn get<'a>(looks: &'a Looks, key: &NoteKey) -> Option<&'a NoteLook> {
    looks.get(&key.scope).and_then(|notes| notes.get(&key.id))
}

fn group_id(looks: &Looks, key: &NoteKey) -> Option<u32> {
    if is_shared_scope(&key.scope) {
        return None;
    }
    get(looks, key)
        .filter(|look| look.open)
        .and_then(|look| look.tabs)
        .map(|place| place.group)
        .filter(|group| stored_group(looks, *group).is_some())
}

/// Writes `group` back under `id`; a group of one loses its entry.
fn store(looks: &mut Looks, id: u32, group: &Group<Member>) {
    let single = group.tabs().len() < 2;
    let active = group.active().clone();
    for (order, member) in (0u32..).zip(group.tabs()) {
        look_of(looks, &member.key).tabs = (!single).then_some(TabPlace {
            group: id,
            order,
            tab: member.tab,
            active: *member == active,
        });
    }
}

/// What a window keeps wherever its tabs are switched: place and size, "keep on top", rolled up.
fn hand_over(looks: &mut Looks, from: &NoteKey, to: &NoteKey) {
    let Some(from) = get(looks, from).copied() else {
        return;
    };
    let to = look_of(looks, to);
    to.bounds = from.bounds.or(to.bounds);
    to.on_top = from.on_top;
    to.rolled_up = from.rolled_up;
}

/// Notes where the window of `key` is now, so it is what gets handed over.
fn seen_at(looks: &mut Looks, key: &NoteKey, seen: Option<Bounds>) {
    if let Some(seen) = seen.filter(Bounds::plausible) {
        let look = look_of(looks, key);
        look.bounds = Some(bounds::remember(look.bounds, seen, look.rolled_up));
    }
}

/// The group `key` is a tab of; `None` for an ordinary sticky note.
pub fn group_of(meta: &MetaStore, key: &NoteKey) -> Option<Group<Member>> {
    meta.with_looks(|looks| group_id(looks, key).and_then(|id| stored_group(looks, id)))
}

/// Whether the window of `key` stays hidden: a tab that is not the active one.
pub fn is_behind(meta: &MetaStore, key: &NoteKey) -> bool {
    group_of(meta, key).is_some_and(|group| group.active().key != *key)
}

/// The note whose window stands for the group of `key`: its active tab, or `key` itself.
pub fn front_of(meta: &MetaStore, key: &NoteKey) -> NoteKey {
    group_of(meta, key).map_or_else(|| key.clone(), |group| group.active().key.clone())
}

/// The note a view of `caller` names by the number `tab`: only ever a tab of the caller's own
/// group (ADR 0043, security), `None` for anything else.
pub fn member_for(meta: &MetaStore, caller: &NoteKey, tab: u32) -> Option<NoteKey> {
    group_of(meta, caller)?
        .tabs()
        .iter()
        .find(|member| member.tab == tab)
        .map(|member| member.key.clone())
}

/// The other tabs of the window of `key`; empty for an ordinary sticky note.
pub fn others_of(meta: &MetaStore, key: &NoteKey) -> Vec<NoteKey> {
    group_of(meta, key).map_or_else(Vec::new, |group| {
        group
            .tabs()
            .iter()
            .map(|member| member.key.clone())
            .filter(|other| other != key)
            .collect()
    })
}

/// The smallest group number no entry of the file uses.
fn free_group(looks: &Looks) -> u32 {
    let used: BTreeSet<u32> = looks
        .values()
        .flat_map(BTreeMap::values)
        .filter_map(|look| look.tabs.map(|place| place.group))
        .collect();
    (1u32..).find(|n| !used.contains(n)).unwrap_or(u32::MAX)
}

/// The tab `tab` of the group of `caller`, if it is still the note `expected`.
fn member_in(looks: &Looks, caller: &NoteKey, tab: u32, expected: &NoteKey) -> bool {
    group_id(looks, caller)
        .and_then(|id| stored_group(looks, id))
        .is_some_and(|group| {
            group
                .tabs()
                .iter()
                .any(|member| member.tab == tab && member.key == *expected)
        })
}

/// Attaches `joining`, a note on the desktop, after the active tab of the window of `target` (also
/// on the desktop) and makes it active; it takes the window's place. `seen` is where that window
/// is now. A note that was in another group leaves it first. Nothing happens for the same note.
/// `false`: `joining` is not the shown tab now, since one of the two left the desktop.
pub fn join(
    meta: &MetaStore,
    target: &NoteKey,
    joining: &NoteKey,
    seen: Option<Bounds>,
) -> Result<bool, MetaError> {
    if target == joining {
        return Ok(false);
    }
    let mut joined = false;
    meta.edit_looks(|looks| {
        let open = |looks: &Looks, key: &NoteKey| {
            !is_shared_scope(&key.scope) && get(looks, key).is_some_and(|look| look.open)
        };
        if !open(looks, target) || !open(looks, joining) {
            return false;
        }
        let existing = group_id(looks, target);
        if existing.is_some() && existing == group_id(looks, joining) {
            joined = true;
            return activate_in(looks, joining, seen);
        }
        take_out(looks, joining, None);
        // Read again: taking `joining` out never touches the target's group, which differs.
        let existing = group_id(looks, target);
        let (id, mut group) = match existing.and_then(|id| Some((id, stored_group(looks, id)?))) {
            Some(found) => found,
            None => {
                let next = free_group(looks);
                let first = Member {
                    key: target.clone(),
                    tab: 1,
                };
                (next, Group::new(first))
            }
        };
        let former = group.active().key.clone();
        let tab = group
            .tabs()
            .iter()
            .map(|member| member.tab)
            .max()
            .map_or(1, |tab| tab.saturating_add(1));
        group.add(Member {
            key: joining.clone(),
            tab,
        });
        seen_at(looks, &former, seen);
        hand_over(looks, &former, joining);
        store(looks, id, &group);
        joined = true;
        true
    })?;
    Ok(joined)
}

fn activate_in(looks: &mut Looks, key: &NoteKey, seen: Option<Bounds>) -> bool {
    let Some(id) = group_id(looks, key) else {
        return false;
    };
    let Some(mut group) = stored_group(looks, id) else {
        return false;
    };
    let former = group.active().key.clone();
    let Some(member) = group.tabs().iter().find(|m| m.key == *key).cloned() else {
        return false;
    };
    if former == *key {
        return false;
    }
    group.activate(&member);
    seen_at(looks, &former, seen);
    hand_over(looks, &former, key);
    store(looks, id, &group);
    true
}

/// Makes `key` the active tab of its group; it takes the window's place, "keep on top" and
/// rolled-up state. `seen` is where the window is now. `false`: the note is no tab (any more).
pub fn activate(meta: &MetaStore, key: &NoteKey, seen: Option<Bounds>) -> Result<bool, MetaError> {
    let mut active = false;
    meta.edit_looks(|looks| {
        let changed = activate_in(looks, key, seen);
        active = group_id(looks, key)
            .and_then(|id| stored_group(looks, id))
            .is_some_and(|group| group.active().key == *key);
        changed
    })?;
    Ok(active)
}

/// [`activate`] for a view that named the tab `tab` of its own window: checked and done in one
/// step, so a tab moved elsewhere while something was waited for is refused (`false`).
pub fn activate_member(
    meta: &MetaStore,
    caller: &NoteKey,
    tab: u32,
    expected: &NoteKey,
    seen: Option<Bounds>,
) -> Result<bool, MetaError> {
    let mut there = false;
    meta.edit_looks(|looks| {
        there = member_in(looks, caller, tab, expected);
        there && activate_in(looks, expected, seen)
    })?;
    Ok(there)
}

/// Puts the tab a view of `caller` names by the number `tab` at the place `to` of its strip.
/// `false`: not a tab of the caller's window (any more).
pub fn move_member(
    meta: &MetaStore,
    caller: &NoteKey,
    tab: u32,
    to: usize,
) -> Result<bool, MetaError> {
    let mut there = false;
    meta.edit_looks(|looks| {
        let Some(id) = group_id(looks, caller) else {
            return false;
        };
        let Some(mut group) = stored_group(looks, id) else {
            return false;
        };
        let Some(member) = group.tabs().iter().find(|m| m.tab == tab).cloned() else {
            return false;
        };
        there = true;
        let changed = group.move_to(&member, to);
        if changed {
            store(looks, id, &group);
        }
        changed
    })?;
    Ok(there)
}

/// [`leave`] for a tab a view named, checked in the same step (`false`: not its tab any more).
pub fn leave_member(
    meta: &MetaStore,
    caller: &NoteKey,
    tab: u32,
    expected: &NoteKey,
    seen: Option<Bounds>,
) -> Result<bool, MetaError> {
    let mut there = false;
    meta.edit_looks(|looks| {
        there = member_in(looks, caller, tab, expected);
        there && take_out(looks, expected, seen)
    })?;
    Ok(there)
}

fn take_off(looks: &mut Looks, key: &NoteKey) {
    take_out(looks, key, None);
    look_of(looks, key).open = false;
}

/// The cross on a tab: it leaves its window and the desktop in one write, so a failed write
/// changes nothing. `false`: not a tab of the caller's window (any more).
pub fn close_member(
    meta: &MetaStore,
    caller: &NoteKey,
    tab: u32,
    expected: &NoteKey,
) -> Result<bool, MetaError> {
    let mut there = false;
    meta.edit_looks(|looks| {
        there = member_in(looks, caller, tab, expected);
        if there {
            take_off(looks, expected);
        }
        there
    })?;
    Ok(there)
}

/// The cross of a window: every tab leaves the desktop in one write. `false`, and nothing done,
/// when the other tabs of `caller` are not `others` (any more).
pub fn close_group(
    meta: &MetaStore,
    caller: &NoteKey,
    others: &[NoteKey],
) -> Result<bool, MetaError> {
    let mut there = false;
    meta.edit_looks(|looks| {
        let now: Vec<NoteKey> = group_id(looks, caller)
            .and_then(|id| stored_group(looks, id))
            .map(|group| group.tabs().iter().map(|m| m.key.clone()).collect())
            .unwrap_or_default();
        there = now.iter().filter(|key| *key != caller).eq(others);
        if there {
            for key in others.iter().chain([caller]) {
                take_off(looks, key);
            }
        }
        there
    })?;
    Ok(there)
}

/// Takes back a [`join`] whose window did not come: `front` is shown again, `joining` stands alone.
pub fn undo_join(meta: &MetaStore, front: &NoteKey, joining: &NoteKey) -> Result<(), MetaError> {
    meta.edit_looks(|looks| {
        if group_id(looks, front).is_none() || group_id(looks, front) != group_id(looks, joining) {
            return false;
        }
        activate_in(looks, front, None);
        take_out(looks, joining, None)
    })
}

/// Takes notes that are gone off the desktop and out of their windows, all in one write.
pub fn drop_gone(meta: &MetaStore, gone: &[NoteKey]) -> Result<(), MetaError> {
    meta.edit_looks(|looks| {
        let mut changed = false;
        for key in gone {
            changed |= take_out(looks, key, None);
            if get(looks, key).is_some_and(|look| look.open) {
                look_of(looks, key).open = false;
                changed = true;
            }
        }
        changed
    })
}

/// The shown tab of the window of `key` and the ones behind it; `None` for an ordinary note.
pub fn front_and_behind(meta: &MetaStore, key: &NoteKey) -> Option<(NoteKey, Vec<NoteKey>)> {
    let group = group_of(meta, key)?;
    let front = group.active().key.clone();
    let behind = group
        .tabs()
        .iter()
        .map(|member| member.key.clone())
        .filter(|other| *other != front)
        .collect();
    Some((front, behind))
}

/// Where a new tab goes: the first of `recent` (newest first) whose shown note is on the desktop
/// and `usable`, never the window of `joining` itself.
pub fn pick_target(
    meta: &MetaStore,
    recent: impl IntoIterator<Item = NoteKey>,
    joining: Option<&NoteKey>,
    usable: impl Fn(&NoteKey) -> bool,
) -> Option<NoteKey> {
    recent
        .into_iter()
        .map(|key| front_of(meta, &key))
        .find(|front| {
            joining != Some(front)
                && !is_shared_scope(&front.scope)
                && meta.get(&front.scope, &front.id).open
                && usable(front)
        })
}

/// The place a tab takes over from the window before it, in physical pixels. Only a normal
/// window has one: Windows puts a minimized window at -32000, and a maximized one is no place to
/// keep; the stored place counts then.
pub fn take_over_position(
    minimized: bool,
    maximized: bool,
    at: Option<(i32, i32)>,
) -> Option<(i32, i32)> {
    at.filter(|_| !minimized && !maximized)
}

fn take_out(looks: &mut Looks, key: &NoteKey, seen: Option<Bounds>) -> bool {
    let Some(id) = get(looks, key)
        .and_then(|look| look.tabs)
        .map(|place| place.group)
    else {
        return false;
    };
    if let Some(mut group) = stored_group(looks, id) {
        if let Some(member) = group.tabs().iter().find(|m| m.key == *key).cloned() {
            let was_active = *group.active() == member;
            group.remove(&member);
            if was_active {
                seen_at(looks, key, seen);
                hand_over(looks, key, &group.active().key.clone());
            }
            store(looks, id, &group);
        }
    }
    look_of(looks, key).tabs = None;
    true
}

/// Takes `key` out of its group. If it was active, the neighbor takes its place; a group left with
/// one note is gone. `seen` is where the window is now.
pub fn leave(meta: &MetaStore, key: &NoteKey, seen: Option<Bounds>) -> Result<(), MetaError> {
    meta.edit_looks(|looks| take_out(looks, key, seen))
}

/// The sticky windows by when they were last used, newest first: where a new tab goes.
#[derive(Debug, Default)]
pub struct Recent(Mutex<Vec<String>>);

impl Recent {
    /// The window `label` has the focus now.
    pub fn used(&self, label: &str) {
        let mut all = lock(&self.0);
        all.retain(|other| other != label);
        all.insert(0, label.to_owned());
    }

    /// The window `label` was built and not used yet: behind every used one.
    pub fn built(&self, label: &str) {
        let mut all = lock(&self.0);
        if !all.iter().any(|other| other == label) {
            all.push(label.to_owned());
        }
    }

    pub fn forget(&self, label: &str) {
        lock(&self.0).retain(|other| other != label);
    }

    pub fn newest_first(&self) -> Vec<String> {
        lock(&self.0).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::{MetaWrites, META_FILE};
    use crate::test_support::TempDir;

    fn group(items: &[u8], active: u8) -> Group<u8> {
        let stored = (0u32..)
            .zip(items)
            .map(|(order, item)| (order, *item == active, *item))
            .collect();
        Group::restore(stored).expect("a group")
    }

    #[test]
    fn a_tab_is_added_after_the_active_one_and_becomes_active() {
        let mut tabs = group(&[1, 2, 3], 2);
        tabs.add(9);
        assert_eq!(tabs, group(&[1, 2, 9, 3], 9));
        tabs.add(1);
        assert_eq!(tabs, group(&[1, 2, 9, 3], 1));
        assert!(!tabs.activate(&7));
        assert_eq!(*tabs.active(), 1);
    }

    #[test]
    fn closing_the_active_tab_takes_the_right_neighbor_else_the_left_one() {
        let mut tabs = group(&[1, 2, 3], 2);
        assert!(tabs.remove(&2));
        assert_eq!((tabs.tabs(), *tabs.active()), (&[1, 3][..], 3));
        assert!(tabs.remove(&3));
        assert_eq!((tabs.tabs(), *tabs.active()), (&[1][..], 1));
        assert!(!tabs.remove(&1), "the last one stays");
        let mut tabs = group(&[1, 2, 3], 3);
        assert!(tabs.remove(&1));
        assert_eq!(*tabs.active(), 3);
    }

    #[test]
    fn a_moved_tab_leaves_the_active_one_active() {
        let mut tabs = group(&[1, 2, 3], 2);
        assert!(tabs.move_to(&1, 2));
        assert_eq!(tabs, group(&[2, 3, 1], 2));
        assert!(tabs.move_to(&2, 1));
        assert_eq!(tabs, group(&[3, 2, 1], 2));
        assert!(tabs.move_to(&3, usize::MAX), "past the end is the end");
        assert_eq!(tabs, group(&[2, 1, 3], 2));
        assert!(!tabs.move_to(&3, 2), "there already");
        assert!(!tabs.move_to(&7, 0));
    }

    #[test]
    fn a_window_moves_only_its_own_tabs_and_the_order_is_kept() {
        let dir = TempDir::new("tabs-order");
        let meta = open(&dir, &["a", "b", "c", "x", "y"]);
        join(&meta, &key("a"), &key("b"), None).unwrap();
        join(&meta, &key("b"), &key("c"), None).unwrap();
        join(&meta, &key("x"), &key("y"), None).unwrap();
        // Numbers: a 1, b 2, c 3; the other window has no third tab.
        assert!(move_member(&meta, &key("a"), 3, 0).unwrap());
        assert!(!move_member(&meta, &key("x"), 3, 0).unwrap());
        let again = MetaStore::open(&dir.path().join(META_FILE), MetaWrites::Allowed);
        assert_eq!(ids(&again, "a"), ["c", "a", "b"]);
        assert_eq!(front_of(&again, &key("a")), key("c"));
        assert_eq!(ids(&again, "x"), ["x", "y"]);
        assert!(!move_member(&meta, &key("nobody"), 1, 0).unwrap());
    }

    #[test]
    fn a_stored_group_needs_two_tabs_and_has_exactly_one_active() {
        assert_eq!(Group::<u8>::restore(vec![(0, true, 1)]), None);
        let none = Group::restore(vec![(5, false, 2), (1, false, 1)]).unwrap();
        assert_eq!((none.tabs(), *none.active()), (&[1, 2][..], 1));
        let two = Group::restore(vec![(0, true, 1), (1, true, 2)]).unwrap();
        assert_eq!(*two.active(), 1);
    }

    fn key(id: &str) -> NoteKey {
        NoteKey {
            scope: "general".into(),
            id: id.into(),
        }
    }

    fn open(dir: &TempDir, ids: &[&str]) -> MetaStore {
        let meta = MetaStore::open(&dir.path().join(META_FILE), MetaWrites::Allowed);
        for id in ids {
            meta.update("general", id, |look| look.open = true).unwrap();
        }
        meta
    }

    fn ids(meta: &MetaStore, id: &str) -> Vec<String> {
        group_of(meta, &key(id))
            .map(|g| g.tabs().iter().map(|m| m.key.id.clone()).collect())
            .unwrap_or_default()
    }

    const AT: Bounds = Bounds {
        x: 40.0,
        y: 50.0,
        width: 300.0,
        height: 260.0,
    };

    #[test]
    fn joining_and_switching_keep_the_window_where_it_is() {
        let dir = TempDir::new("tabs-join");
        let meta = open(&dir, &["a", "b", "c"]);
        meta.update("general", "a", |look| {
            look.on_top = true;
            look.rolled_up = true;
            look.bounds = Some(AT);
        })
        .unwrap();
        join(&meta, &key("a"), &key("b"), None).unwrap();
        let b = meta.get("general", "b");
        assert_eq!((b.bounds, b.on_top, b.rolled_up), (Some(AT), true, true));
        assert_eq!(front_of(&meta, &key("a")), key("b"));
        assert!(is_behind(&meta, &key("a")));
        // Added after the active tab, whichever tab of the window is named as the target.
        activate(&meta, &key("a"), None).unwrap();
        join(&meta, &key("b"), &key("c"), None).unwrap();
        assert_eq!(ids(&meta, "a"), ["a", "c", "b"]);
        // The window moved: the next active tab comes to where it is now, full height kept.
        let moved = Bounds {
            x: 90.0,
            height: 34.0,
            ..AT
        };
        activate(&meta, &key("b"), Some(moved)).unwrap();
        let b = meta.get("general", "b").bounds.unwrap();
        assert_eq!((b.x, b.height), (90.0, 260.0));
    }

    #[test]
    fn each_tab_has_its_own_number_and_a_group_survives_a_restart() {
        let dir = TempDir::new("tabs-restart");
        let meta = open(&dir, &["a", "b", "c"]);
        join(&meta, &key("a"), &key("b"), None).unwrap();
        join(&meta, &key("a"), &key("c"), None).unwrap();
        let again = MetaStore::open(&dir.path().join(META_FILE), MetaWrites::Allowed);
        let group = group_of(&again, &key("b")).unwrap();
        assert_eq!(group.active().key, key("c"));
        let mut numbers: Vec<u32> = group.tabs().iter().map(|m| m.tab).collect();
        numbers.sort_unstable();
        assert_eq!(numbers, [1, 2, 3]);
    }

    #[test]
    fn leaving_hands_the_place_on_and_the_last_one_is_an_ordinary_note() {
        let dir = TempDir::new("tabs-leave");
        let meta = open(&dir, &["a", "b", "c"]);
        join(&meta, &key("a"), &key("b"), None).unwrap();
        join(&meta, &key("a"), &key("c"), None).unwrap();
        leave(&meta, &key("c"), Some(AT)).unwrap();
        assert_eq!(front_of(&meta, &key("a")), key("b"));
        assert_eq!(meta.get("general", "b").bounds, Some(AT));
        assert_eq!(meta.get("general", "c").tabs, None);
        leave(&meta, &key("b"), None).unwrap();
        assert_eq!(group_of(&meta, &key("a")), None);
        assert_eq!(meta.get("general", "a").tabs, None);
        assert!(!is_behind(&meta, &key("a")));
    }

    #[test]
    fn a_note_moves_between_groups_and_a_closed_one_never_joins() {
        let dir = TempDir::new("tabs-move");
        let meta = open(&dir, &["a", "b", "c", "d"]);
        join(&meta, &key("a"), &key("b"), None).unwrap();
        join(&meta, &key("c"), &key("d"), None).unwrap();
        join(&meta, &key("c"), &key("b"), None).unwrap();
        assert_eq!(group_of(&meta, &key("a")), None);
        assert_eq!(ids(&meta, "c"), ["c", "d", "b"]);
        meta.update("general", "a", |look| look.open = false)
            .unwrap();
        join(&meta, &key("c"), &key("a"), None).unwrap();
        assert_eq!(meta.get("general", "a").tabs, None);
    }

    #[test]
    fn a_window_names_only_tabs_of_its_own_group() {
        let dir = TempDir::new("tabs-rights");
        let meta = open(&dir, &["a", "b", "c", "d", "e"]);
        join(&meta, &key("a"), &key("b"), None).unwrap();
        join(&meta, &key("c"), &key("d"), None).unwrap();
        assert_eq!(member_for(&meta, &key("a"), 1), Some(key("a")));
        assert_eq!(member_for(&meta, &key("a"), 2), Some(key("b")));
        assert_eq!(member_for(&meta, &key("c"), 2), Some(key("d")));
        for tab in [0, 3, u32::MAX] {
            assert_eq!(member_for(&meta, &key("a"), tab), None);
        }
        // An ordinary sticky note has no tabs at all to name.
        assert_eq!(member_for(&meta, &key("e"), 1), None);
        assert_eq!(others_of(&meta, &key("b")), [key("a")]);
        assert!(others_of(&meta, &key("e")).is_empty());
    }

    #[test]
    fn a_closed_note_is_neither_activated_nor_joined() {
        let dir = TempDir::new("tabs-closed");
        let meta = open(&dir, &["a", "b", "c"]);
        join(&meta, &key("a"), &key("b"), None).unwrap();
        meta.update("general", "c", |look| look.open = false)
            .unwrap();
        assert!(!join(&meta, &key("a"), &key("c"), None).unwrap());
        leave(&meta, &key("b"), None).unwrap();
        meta.update("general", "b", |look| look.open = false)
            .unwrap();
        assert!(!activate(&meta, &key("b"), None).unwrap());
        assert!(join(&meta, &key("a"), &key("a"), None).is_ok_and(|joined| !joined));
    }

    #[test]
    fn a_tab_moved_between_the_check_and_the_use_is_refused() {
        let dir = TempDir::new("tabs-moved");
        let meta = open(&dir, &["a", "b", "c", "d"]);
        join(&meta, &key("a"), &key("b"), None).unwrap();
        join(&meta, &key("a"), &key("c"), None).unwrap();
        let tab = 2;
        assert_eq!(member_for(&meta, &key("a"), tab), Some(key("b")));
        // Attached to another window while the command waited.
        join(&meta, &key("d"), &key("b"), None).unwrap();
        assert!(!activate_member(&meta, &key("a"), tab, &key("b"), None).unwrap());
        assert!(!leave_member(&meta, &key("a"), tab, &key("b"), None).unwrap());
        assert_eq!(ids(&meta, "d"), ["d", "b"]);
        assert_eq!(front_of(&meta, &key("a")), key("c"));
        // And one that stayed is served.
        assert!(activate_member(&meta, &key("c"), 1, &key("a"), None).unwrap());
        assert!(leave_member(&meta, &key("c"), 3, &key("c"), None).unwrap());
    }

    #[test]
    fn a_join_taken_back_leaves_the_window_as_it_was() {
        let dir = TempDir::new("tabs-undo");
        let meta = open(&dir, &["a", "b", "c"]);
        join(&meta, &key("a"), &key("b"), None).unwrap();
        join(&meta, &key("a"), &key("c"), None).unwrap();
        undo_join(&meta, &key("b"), &key("c")).unwrap();
        assert_eq!(
            (ids(&meta, "a"), front_of(&meta, &key("a"))),
            (vec!["a".into(), "b".into()], key("b"))
        );
        undo_join(&meta, &key("a"), &key("b")).unwrap();
        assert_eq!(group_of(&meta, &key("a")), None);
        assert!(!is_behind(&meta, &key("a")));
    }

    #[test]
    fn closing_takes_tabs_off_the_desktop_in_one_write() {
        let dir = TempDir::new("tabs-close");
        let meta = open(&dir, &["a", "b", "c"]);
        join(&meta, &key("a"), &key("b"), None).unwrap();
        join(&meta, &key("a"), &key("c"), None).unwrap();
        assert!(!close_group(&meta, &key("a"), &[key("b")]).unwrap());
        assert!(close_member(&meta, &key("a"), 2, &key("b")).unwrap());
        let b = meta.get("general", "b");
        assert_eq!((b.open, b.tabs), (false, None));
        assert!(!close_member(&meta, &key("a"), 2, &key("b")).unwrap());
        assert!(close_group(&meta, &key("a"), &[key("c")]).unwrap());
        for id in ["a", "c"] {
            let look = meta.get("general", id);
            assert_eq!((look.open, look.tabs), (false, None));
        }
    }

    #[test]
    fn a_failed_write_closes_no_tab() {
        let dir = TempDir::new("tabs-close-fails");
        let meta = open(&dir, &["a", "b"]);
        join(&meta, &key("a"), &key("b"), None).unwrap();
        // A folder in the file's place: it can be neither read nor written.
        let path = dir.path().join(META_FILE);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(close_member(&meta, &key("a"), 2, &key("b")).is_err());
        assert!(close_group(&meta, &key("b"), &[key("a")]).is_err());
        assert_eq!(ids(&meta, "a"), ["a", "b"]);
        for id in ["a", "b"] {
            assert!(meta.get("general", id).open);
        }
    }

    #[test]
    fn gone_notes_leave_the_desktop_in_one_go() {
        let dir = TempDir::new("tabs-gone");
        let meta = open(&dir, &["a", "b", "c", "d"]);
        join(&meta, &key("a"), &key("b"), None).unwrap();
        join(&meta, &key("a"), &key("c"), None).unwrap();
        drop_gone(&meta, &[key("c"), key("d")]).unwrap();
        assert_eq!(ids(&meta, "a"), ["a", "b"]);
        for id in ["c", "d"] {
            let look = meta.get("general", id);
            assert_eq!((look.open, look.tabs), (false, None));
        }
        assert_eq!(
            front_and_behind(&meta, &key("a")),
            Some((key("b"), vec![key("a")]))
        );
    }

    #[test]
    fn a_new_tab_goes_to_the_last_used_window_in_sight() {
        let dir = TempDir::new("tabs-target");
        let meta = open(&dir, &["a", "b", "c", "d"]);
        join(&meta, &key("a"), &key("b"), None).unwrap();
        let recent = || ["x", "c", "a", "d"].map(key);
        let pick = |joining: Option<&str>, hidden: &str| {
            let joining = joining.map(key);
            pick_target(&meta, recent(), joining.as_ref(), |front| {
                front.id != hidden
            })
        };
        assert_eq!(pick(None, ""), Some(key("c")));
        // A used window stands for the tab it shows.
        assert_eq!(pick(Some("c"), ""), Some(key("b")));
        assert_eq!(pick(None, "c"), Some(key("b")));
        assert_eq!(pick_target(&meta, recent(), None, |_| false), None);
    }

    #[test]
    fn only_a_normal_window_hands_its_screen_position_on() {
        let at = Some((120, -40));
        assert_eq!(take_over_position(false, false, at), at);
        assert_eq!(
            take_over_position(true, false, Some((-32000, -32000))),
            None
        );
        assert_eq!(take_over_position(false, true, at), None);
        assert_eq!(take_over_position(false, false, None), None);
    }

    #[test]
    fn the_window_used_last_comes_first() {
        let recent = Recent::default();
        recent.built("x");
        recent.built("y");
        recent.used("y");
        recent.built("z");
        recent.used("x");
        assert_eq!(recent.newest_first(), ["x", "y", "z"]);
        recent.forget("x");
        assert_eq!(recent.newest_first(), ["y", "z"]);
    }
    fn place(meta: &MetaStore, scope: &str, id: &str, group: u32, order: u32, tab: u32) {
        meta.update(scope, id, |look| {
            look.open = true;
            look.tabs = Some(TabPlace {
                group,
                order,
                tab,
                active: order == 0,
            });
        })
        .unwrap();
    }

    #[test]
    fn a_stored_tab_number_used_twice_is_given_out_anew() {
        let dir = TempDir::new("tabs-numbers");
        let meta = open(&dir, &[]);
        for (order, id) in (0..).zip(["a", "b", "c"]) {
            place(&meta, "general", id, 1, order, 7);
        }
        let group = group_of(&meta, &key("a")).unwrap();
        let numbers: Vec<u32> = group.tabs().iter().map(|m| m.tab).collect();
        assert_eq!(numbers, [7, 1, 2]);
        assert_eq!(member_for(&meta, &key("a"), 2), Some(key("c")));
        for (order, id) in (0..).zip(["d", "e", "f"]) {
            let tab = if order == 0 { 1 } else { u32::MAX };
            place(&meta, "general", id, 2, order, tab);
        }
        let group = group_of(&meta, &key("d")).unwrap();
        let numbers: Vec<u32> = group.tabs().iter().map(|m| m.tab).collect();
        assert_eq!(numbers, [1, u32::MAX, 2]);
    }

    #[test]
    fn a_shared_note_in_the_file_is_no_tab() {
        let dir = TempDir::new("tabs-shared");
        let meta = open(&dir, &[]);
        place(&meta, "general", "a", 1, 0, 1);
        place(&meta, "shared-x", "s", 1, 1, 2);
        assert_eq!(group_of(&meta, &key("a")), None);
        let shared = NoteKey {
            scope: "shared-x".into(),
            id: "s".into(),
        };
        assert_eq!(group_of(&meta, &shared), None);
        place(&meta, "general", "b", 1, 2, 3);
        assert_eq!(group_of(&meta, &shared), None);
        assert_eq!(ids(&meta, "a"), ["a", "b"]);
    }

    #[test]
    fn a_new_group_takes_a_free_number_also_beside_the_largest_one() {
        let dir = TempDir::new("tabs-free");
        let meta = open(&dir, &["a", "b"]);
        place(&meta, "general", "c", u32::MAX, 0, 1);
        place(&meta, "general", "d", u32::MAX, 1, 2);
        join(&meta, &key("a"), &key("b"), None).unwrap();
        assert_eq!(ids(&meta, "a"), ["a", "b"]);
        assert_eq!(ids(&meta, "c"), ["c", "d"]);
    }
}
