//! The day each note was last opened (ADR 0073), for the clean-up page's "not opened for a long
//! time". Kept in `opened.json` in Hangar Note's data folder, never in Hangar's files:
//!
//! ```json
//! { "version": 1, "opened": { "general": { "<note id>": "2026-12-26" } } }
//! ```
//!
//! Only the day, so a note opened again and again writes at most once a day. A file of another
//! version or shape is set aside before the next write; losing it only means notes are judged by
//! their last change again.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde_json::{Map, Value};

use crate::docfile::{DocIo, DocStore, Document};
use crate::marks::valid_day;
use crate::notes::{check_id, is_folder_key};

pub const OPENED_FILE: &str = "opened.json";
const OPENED_VERSION: u64 = 1;
/// Room for about sixty thousand notes.
const MAX_OPENED_BYTES: usize = 3 * 1024 * 1024;

pub type OpenedStore = DocStore<Opened>;

/// Scope key, then note ID, then the day.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Opened {
    days: BTreeMap<String, BTreeMap<String, String>>,
    extra: Map<String, Value>,
}

impl Document for Opened {
    const MAX_BYTES: usize = MAX_OPENED_BYTES;

    fn parse(bytes: &[u8]) -> Option<Self> {
        let Value::Object(mut top) = serde_json::from_slice::<Value>(bytes).ok()? else {
            return None;
        };
        if top.remove("version")?.as_u64()? != OPENED_VERSION {
            return None;
        }
        let Value::Object(scopes) = top.remove("opened")? else {
            return None;
        };
        let mut opened = Self {
            extra: top,
            ..Self::default()
        };
        for (scope, notes) in scopes {
            let Value::Object(notes) = notes else {
                continue;
            };
            for (note, day) in notes {
                if let Value::String(day) = day {
                    // A bad entry is dropped, the others stay.
                    let _ = opened.touch(&scope, &note, &day);
                }
            }
        }
        Some(opened)
    }

    fn to_bytes(&self) -> serde_json::Result<Vec<u8>> {
        let mut top = self.extra.clone();
        top.insert("version".into(), OPENED_VERSION.into());
        top.insert("opened".into(), serde_json::to_value(&self.days)?);
        serde_json::to_vec(&top)
    }
}

impl Opened {
    pub fn day(&self, scope: &str, note: &str) -> Option<&str> {
        self.days.get(scope)?.get(note).map(String::as_str)
    }

    /// Records that `note` was opened on `day`; an invalid scope, ID or day changes nothing and
    /// answers `false`.
    pub fn touch(&mut self, scope: &str, note: &str, day: &str) -> bool {
        let ok = is_folder_key(scope)
            && check_id(note).is_ok_and(|checked| checked == note)
            && valid_day(day);
        if ok {
            self.days
                .entry(scope.to_owned())
                .or_default()
                .insert(note.to_owned(), day.to_owned());
        }
        ok
    }

    pub fn forget(&mut self, scope: &str, note: &str) {
        if let Some(notes) = self.days.get_mut(scope) {
            notes.remove(note);
            if notes.is_empty() {
                self.days.remove(scope);
            }
        }
    }

    pub fn carry_over(&mut self, scope: &str, from: &str, to: &str) {
        if let Some(notes) = self.days.get_mut(scope) {
            if let Some(day) = notes.remove(from) {
                notes.insert(to.to_owned(), day);
            }
        }
    }

    pub fn has_others(&self, scope: &str, listed: &HashSet<&str>) -> bool {
        self.days
            .get(scope)
            .is_some_and(|notes| notes.keys().any(|note| !listed.contains(note.as_str())))
    }

    pub fn prune(&mut self, scope: &str, keep: &BTreeSet<String>) {
        if let Some(notes) = self.days.get_mut(scope) {
            notes.retain(|note, _| keep.contains(note));
            if notes.is_empty() {
                self.days.remove(scope);
            }
        }
    }
}

/// Records an opening, writing only when the day differs from the one held: no write on every
/// click. A failure is only logged, as nothing a person does depends on it.
pub fn record(store: &OpenedStore, scope: &str, note: &str, day: &str) {
    if store.with(|opened| opened.day(scope, note) == Some(day)) {
        return;
    }
    let written = store.change(|opened| {
        opened.touch(scope, note, day);
        Ok::<_, DocIo>(())
    });
    if let Err(error) = written {
        eprintln!("hangar-note: opening not recorded: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::MetaWrites;
    use crate::test_support::TempDir;
    use std::fs;

    const N1: &str = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
    const N2: &str = "2d3e4f5a-6b7c-4d8e-9fa0-b1c2d3e4f5a6";

    #[test]
    fn days_follow_the_note_and_bad_entries_go() {
        let json = serde_json::json!({"version":1,"opened":{"general":{N1:"2026-12-01",N2:"x"}},"later":1});
        let mut opened = Opened::parse(json.to_string().as_bytes()).unwrap();
        assert_eq!(opened.day("general", N1), Some("2026-12-01"));
        assert_eq!(opened.day("general", N2), None);
        opened.carry_over("general", N1, N2);
        assert_eq!(opened.day("general", N2), Some("2026-12-01"));
        assert!(opened.has_others("general", &HashSet::new()));
        opened.prune("general", &BTreeSet::new());
        assert_eq!(opened.day("general", N2), None);
        assert_eq!(opened.extra["later"], 1);
    }

    #[test]
    fn the_same_day_is_written_once() {
        let dir = TempDir::new("opened-once");
        let path = dir.path().join(OPENED_FILE);
        let store = OpenedStore::open(&path, MetaWrites::Allowed);
        record(&store, "general", N1, "2026-12-01");
        fs::remove_file(&path).unwrap();
        record(&store, "general", N1, "2026-12-01");
        assert!(!path.exists());
        record(&store, "general", N1, "2026-12-02");
        assert!(path.exists());
    }
}
