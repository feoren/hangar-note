//! Hangar Note's own marks on notes (ADR 0015): which notes are pinned to the top of the list, and
//! which note is the note of the day. Kept in `marks.json` in Hangar Note's data folder, never in
//! Hangar's files, the notes named by scope key and note ID:
//!
//! ```json
//! { "version": 1,
//!   "pinned": { "general": ["<note id>"] },
//!   "today": { "day": "2026-11-29", "note": "<note id>" } }
//! ```
//!
//! Not in `meta.json`: its types keep no unknown fields, so any older build writing it would erase
//! the pins (the reason of ADR 0011 for `categories.json`). This file keeps unknown fields at its
//! top, so a newer build's additions survive this one's writes. The note of the day lives in
//! General; only the one of the latest day is kept, an older day's note is an ordinary note.
//!
//! The rules live in [`Marks`], pure; [`crate::docfile::DocStore`] applies one change at a time to
//! the file as it is on disk, under `.marks.json.lock`.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use crate::docfile::{DocIo, DocStore, Document};
use crate::notes::{check_id, is_folder_key, INVALID_CODE, INVALID_ID_CODE};

pub const MARKS_FILE: &str = "marks.json";
pub const MARKS_VERSION: u32 = 1;
/// Room for every note of a thousand scopes to be pinned, far beyond any use.
const MAX_MARKS_BYTES: usize = 2 * 1024 * 1024;

pub type MarkStore = DocStore<Marks>;

#[derive(Debug, thiserror::Error)]
pub enum MarkError {
    #[error("Invalid scope or note ID")]
    InvalidId,
    /// A day that is not `YYYY-MM-DD` of the calendar.
    #[error("Invalid day")]
    InvalidDay,
    #[error(transparent)]
    Io(#[from] DocIo),
}

impl MarkError {
    /// The fixed code of every variant (security review B4).
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidId => INVALID_ID_CODE,
            Self::InvalidDay => INVALID_CODE,
            Self::Io(error) => error.code().as_str(),
        }
    }
}

impl Serialize for MarkError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// A day of the calendar as `YYYY-MM-DD` (years 2000 to 9999): the local day a window names.
pub fn valid_day(day: &str) -> bool {
    let bytes = day.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let number = |range: std::ops::Range<usize>| -> Option<u32> {
        let part = day.get(range)?;
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse().ok())
            .flatten()
    };
    let (Some(year), Some(month), Some(date)) = (number(0..4), number(5..7), number(8..10)) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (2000..=9999).contains(&year) && (1..=days).contains(&date)
}

fn canonical_id(id: &str) -> bool {
    check_id(id).is_ok_and(|checked| checked == id)
}

/// The note of a day, in General.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TodayRecord {
    pub day: String,
    pub note: String,
}

/// All marks, as the file holds them. Pure.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Marks {
    /// Scope key, then the IDs of its pinned notes.
    pinned: BTreeMap<String, BTreeSet<String>>,
    today: Option<TodayRecord>,
    /// Fields of a newer build at the top of the file.
    extra: Map<String, Value>,
}

#[derive(Serialize)]
struct OnDisk<'a> {
    version: u32,
    pinned: &'a BTreeMap<String, BTreeSet<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    today: &'a Option<TodayRecord>,
    #[serde(flatten)]
    extra: &'a Map<String, Value>,
}

impl Document for Marks {
    const MAX_BYTES: usize = MAX_MARKS_BYTES;

    /// `None` for anything that is not version 1 of this layout; entries that break a rule are
    /// dropped one by one (the file is untrusted).
    fn parse(bytes: &[u8]) -> Option<Self> {
        let Value::Object(mut top) = serde_json::from_slice::<Value>(bytes).ok()? else {
            return None;
        };
        if top.remove("version")?.as_u64()? != u64::from(MARKS_VERSION) {
            return None;
        }
        let pinned = match top.remove("pinned") {
            None => Map::new(),
            Some(Value::Object(pinned)) => pinned,
            Some(_) => return None,
        };
        let today = top.remove("today");
        let mut marks = Self {
            extra: top,
            ..Self::default()
        };
        for (scope, notes) in pinned {
            let Value::Array(notes) = notes else {
                continue;
            };
            if !is_folder_key(&scope) {
                continue;
            }
            for note in notes {
                if let Value::String(note) = note {
                    if canonical_id(&note) {
                        marks.pinned.entry(scope.clone()).or_default().insert(note);
                    }
                }
            }
        }
        marks.pinned.retain(|_, notes| !notes.is_empty());
        if let Some(Value::Object(today)) = today {
            let text = |name: &str| today.get(name).and_then(Value::as_str).map(str::to_owned);
            if let (Some(day), Some(note)) = (text("day"), text("note")) {
                if valid_day(&day) && canonical_id(&note) {
                    marks.today = Some(TodayRecord { day, note });
                }
            }
        }
        Some(marks)
    }

    fn to_bytes(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec_pretty(&OnDisk {
            version: MARKS_VERSION,
            pinned: &self.pinned,
            today: &self.today,
            extra: &self.extra,
        })
    }
}

impl Marks {
    pub fn is_pinned(&self, scope: &str, note: &str) -> bool {
        self.pinned
            .get(scope)
            .is_some_and(|notes| notes.contains(note))
    }

    /// Pins a note or lets it go; answers whether it is pinned afterwards. `scope` is a scope key,
    /// `note` a checked note ID.
    pub fn set_pinned(&mut self, scope: &str, note: &str, pinned: bool) -> Result<bool, MarkError> {
        if !is_folder_key(scope) || !canonical_id(note) {
            return Err(MarkError::InvalidId);
        }
        if pinned {
            self.pinned
                .entry(scope.to_owned())
                .or_default()
                .insert(note.to_owned());
        } else if let Some(notes) = self.pinned.get_mut(scope) {
            notes.remove(note);
            if notes.is_empty() {
                self.pinned.remove(scope);
            }
        }
        Ok(pinned)
    }

    /// The note of `day`, if one was recorded for it.
    pub fn today(&self, day: &str) -> Option<&str> {
        self.today
            .as_ref()
            .filter(|record| record.day == day)
            .map(|record| record.note.as_str())
    }

    /// Records the note of `day`, in place of any earlier day's.
    pub fn set_today(&mut self, day: &str, note: &str) -> Result<(), MarkError> {
        if !valid_day(day) {
            return Err(MarkError::InvalidDay);
        }
        if !canonical_id(note) {
            return Err(MarkError::InvalidId);
        }
        self.today = Some(TodayRecord {
            day: day.to_owned(),
            note: note.to_owned(),
        });
        Ok(())
    }

    /// The marks of a note restored under a new ID go along with it.
    pub fn carry_over(&mut self, scope: &str, from: &str, to: &str) {
        if from == to {
            return;
        }
        if let Some(notes) = self.pinned.get_mut(scope) {
            if notes.remove(from) {
                notes.insert(to.to_owned());
            }
        }
        if scope == crate::notes::GENERAL_KEY {
            if let Some(record) = self.today.as_mut().filter(|record| record.note == from) {
                to.clone_into(&mut record.note);
            }
        }
    }

    /// Whether the scope has marks of a note outside `listed`: only then can [`Marks::prune`] find
    /// something, so the caller looks closer only then.
    pub fn has_others(&self, scope: &str, listed: &HashSet<&str>) -> bool {
        let pinned = self
            .pinned
            .get(scope)
            .is_some_and(|notes| notes.iter().any(|note| !listed.contains(note.as_str())));
        let today = scope == crate::notes::GENERAL_KEY
            && self
                .today
                .as_ref()
                .is_some_and(|record| !listed.contains(record.note.as_str()));
        pinned || today
    }

    /// Drops the marks of the scope's notes that are not in `keep` (its notes and its trash).
    pub fn prune(&mut self, scope: &str, keep: &BTreeSet<String>) {
        if let Some(notes) = self.pinned.get_mut(scope) {
            notes.retain(|note| keep.contains(note));
            if notes.is_empty() {
                self.pinned.remove(scope);
            }
        }
        if scope == crate::notes::GENERAL_KEY
            && self
                .today
                .as_ref()
                .is_some_and(|record| !keep.contains(&record.note))
        {
            self.today = None;
        }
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
    const SCOPE: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn days_are_days_of_the_calendar() {
        for good in ["2026-11-29", "2024-02-29", "2000-01-01", "9999-12-31"] {
            assert!(valid_day(good), "{good}");
        }
        for bad in [
            "2026-11-31",
            "2025-02-29",
            "1900-02-28",
            "2026-13-01",
            "2026-00-10",
            "2026-1-29",
            "2026/11/29",
            "+026-11-29",
            "2026-11-29 ",
            "",
        ] {
            assert!(!valid_day(bad), "{bad}");
        }
    }

    #[test]
    fn pins_are_per_scope_and_note() {
        let mut marks = Marks::default();
        assert!(marks.set_pinned("general", N1, true).unwrap());
        assert!(marks.is_pinned("general", N1));
        assert!(!marks.is_pinned(SCOPE, N1));
        // Twice is once.
        marks.set_pinned("general", N1, true).unwrap();
        assert!(!marks.set_pinned("general", N1, false).unwrap());
        assert!(marks.pinned.is_empty());
        assert!(matches!(
            marks.set_pinned("../x", N1, true),
            Err(MarkError::InvalidId)
        ));
        assert!(matches!(
            marks.set_pinned("general", "N1", true),
            Err(MarkError::InvalidId)
        ));
    }

    #[test]
    fn the_note_of_the_day_is_only_that_day_s() {
        let mut marks = Marks::default();
        marks.set_today("2026-11-29", N1).unwrap();
        assert_eq!(marks.today("2026-11-29"), Some(N1));
        assert_eq!(marks.today("2026-11-30"), None);
        marks.set_today("2026-11-30", N2).unwrap();
        assert_eq!(marks.today("2026-11-29"), None);
        assert!(matches!(
            marks.set_today("2026-11-31", N1),
            Err(MarkError::InvalidDay)
        ));
    }

    #[test]
    fn marks_follow_a_new_id_and_orphans_go() {
        let mut marks = Marks::default();
        marks.set_pinned("general", N1, true).unwrap();
        marks.set_pinned(SCOPE, N1, true).unwrap();
        marks.set_today("2026-11-29", N1).unwrap();
        marks.carry_over("general", N1, N2);
        assert!(marks.is_pinned("general", N2));
        assert!(!marks.is_pinned("general", N1));
        assert_eq!(marks.today("2026-11-29"), Some(N2));
        // Other scopes stay.
        assert!(marks.is_pinned(SCOPE, N1));
        let listed: HashSet<&str> = [N1].into();
        assert!(marks.has_others("general", &listed));
        marks.prune("general", &[N1.to_owned()].into());
        assert!(!marks.is_pinned("general", N2));
        assert_eq!(marks.today("2026-11-29"), None);
        assert!(marks.is_pinned(SCOPE, N1));
        assert!(!marks.has_others("general", &listed));
    }

    #[test]
    fn the_file_is_untrusted_and_unknown_fields_survive() {
        let json = serde_json::json!({
            "version": 1,
            "future": [1, 2],
            "pinned": { "general": [N1, N1, "nope", 3], "../evil": [N1], SCOPE: [] },
            "today": { "day": "2026-11-29", "note": N2 }
        });
        let marks = Marks::parse(json.to_string().as_bytes()).unwrap();
        assert!(marks.is_pinned("general", N1));
        assert_eq!(marks.pinned.len(), 1);
        assert_eq!(marks.today("2026-11-29"), Some(N2));
        let written: Value = serde_json::from_slice(&marks.to_bytes().unwrap()).unwrap();
        assert_eq!(written["future"], serde_json::json!([1, 2]));
        assert_eq!(written["version"], 1);
        let bad_today = serde_json::json!({
            "version": 1, "today": { "day": "2026-02-30", "note": N2 }
        });
        assert_eq!(
            Marks::parse(bad_today.to_string().as_bytes())
                .unwrap()
                .today,
            None
        );
        for bad in [
            &b"{ cut"[..],
            br#"{"version":2}"#,
            br#"{"pinned":{}}"#,
            br#"{"version":1,"pinned":[]}"#,
            b"[]",
        ] {
            assert!(Marks::parse(bad).is_none());
        }
    }

    #[test]
    fn the_store_writes_pretty_json_under_its_lock() {
        let dir = TempDir::new("marks-store");
        let path = dir.path().join(MARKS_FILE);
        let a = MarkStore::open(&path, MetaWrites::Allowed);
        let b = MarkStore::open(&path, MetaWrites::Allowed);
        a.change(|marks| marks.set_pinned("general", N1, true))
            .unwrap();
        b.change(|marks| marks.set_today("2026-11-29", N2)).unwrap();
        let fresh = a.refresh();
        assert!(fresh.is_pinned("general", N1));
        assert_eq!(fresh.today("2026-11-29"), Some(N2));
        assert!(dir.path().join(".marks.json.lock").is_file());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("{\n  \"version\": 1,"), "{text}");
    }
}
