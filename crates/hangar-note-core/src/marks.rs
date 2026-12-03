//! Hangar Note's own marks on notes (ADR 0015): which notes are pinned to the top of the list,
//! which note is the note of the day, and which note belongs to which branch of a repository
//! (ADR 0027). Kept in `marks.json` in Hangar Note's data folder, never in Hangar's files, the notes
//! named by scope key and note ID:
//!
//! ```json
//! { "version": 1,
//!   "pinned": { "general": ["<note id>"] },
//!   "today": { "day": "2026-11-29", "note": "<note id>" },
//!   "branches": { "<repository key>": { "feature/x": { "scope": "<scope key>", "note": "<note id>" } } } }
//! ```
//!
//! Not in `meta.json`: its types keep no unknown fields, so any older build writing it would erase
//! the pins (the reason of ADR 0011 for `categories.json`). This file keeps unknown fields at its
//! top, so a newer build's additions survive this one's writes (an older build keeps `branches`
//! that way). The note of the day lives in General; only the one of the latest day is kept, an
//! older day's note is an ordinary note. A branch's note lives in a project's scope; the
//! repository is named by the key of `branch::repository_key`, so all its worktrees share it.
//!
//! The rules live in [`Marks`], pure; [`crate::docfile::DocStore`] applies one change at a time to
//! the file as it is on disk, under `.marks.json.lock`.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use crate::branch::{is_repository_key, valid_branch};
use crate::docfile::{DocIo, DocStore, Document};
use crate::fsio::StorageCode;
use crate::notes::{check_id, is_folder_key, GENERAL_KEY, INVALID_CODE, INVALID_ID_CODE};

pub const MARKS_FILE: &str = "marks.json";
pub const MARKS_VERSION: u32 = 1;
/// Room for every note of a thousand scopes to be pinned, far beyond any use.
const MAX_MARKS_BYTES: usize = 2 * 1024 * 1024;
/// At most this many notes of branches, over all repositories: with the longest branch names
/// (`branch::MAX_BRANCH_BYTES`) under 400 KiB, so pins and the rest always keep their room below
/// [`MAX_MARKS_BYTES`]. Past it a branch's note is still found by its title, only not recorded.
pub const MAX_BRANCH_RECORDS: usize = 1000;

pub type MarkStore = DocStore<Marks>;

#[derive(Debug, thiserror::Error)]
pub enum MarkError {
    #[error("Invalid scope or note ID")]
    InvalidId,
    /// A day that is not `YYYY-MM-DD` of the calendar.
    #[error("Invalid day")]
    InvalidDay,
    /// A branch name git would refuse, or a repository key of another form.
    #[error("Invalid branch")]
    InvalidBranch,
    /// [`MAX_BRANCH_RECORDS`] are recorded already.
    #[error("Too many notes of branches recorded")]
    TooManyBranches,
    #[error(transparent)]
    Io(#[from] DocIo),
}

impl MarkError {
    /// The fixed code of every variant (security review B4).
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidId => INVALID_ID_CODE,
            Self::InvalidDay | Self::InvalidBranch => INVALID_CODE,
            Self::TooManyBranches => StorageCode::TooLarge.as_str(),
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

/// The note of a branch (ADR 0027), in a project's scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BranchRecord {
    pub scope: String,
    pub note: String,
}

/// Repository key, then branch name, then its note.
type BranchRecords = BTreeMap<String, BTreeMap<String, BranchRecord>>;

/// All marks, as the file holds them. Pure.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Marks {
    /// Scope key, then the IDs of its pinned notes.
    pinned: BTreeMap<String, BTreeSet<String>>,
    today: Option<TodayRecord>,
    branches: BranchRecords,
    /// Fields of a newer build at the top of the file.
    extra: Map<String, Value>,
}

#[derive(Serialize)]
struct OnDisk<'a> {
    version: u32,
    pinned: &'a BTreeMap<String, BTreeSet<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    today: &'a Option<TodayRecord>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    branches: &'a BranchRecords,
    #[serde(flatten)]
    extra: &'a Map<String, Value>,
}

/// A project's scope key: a branch's note never lives in General.
fn project_scope(scope: &str) -> bool {
    scope != GENERAL_KEY && is_folder_key(scope)
}

/// The records of a `branches` object, each checked (the file is untrusted), at most
/// [`MAX_BRANCH_RECORDS`] in the order of their keys.
fn parse_branches(branches: Map<String, Value>) -> BranchRecords {
    let mut records = BranchRecords::new();
    let mut count = 0;
    let mut repositories: Vec<(String, Value)> = branches.into_iter().collect();
    repositories.sort_by(|a, b| a.0.cmp(&b.0));
    for (repository, notes) in repositories {
        let Value::Object(notes) = notes else {
            continue;
        };
        if !is_repository_key(&repository) {
            continue;
        }
        let mut kept = BTreeMap::new();
        let mut notes: Vec<(String, Value)> = notes.into_iter().collect();
        notes.sort_by(|a, b| a.0.cmp(&b.0));
        for (branch, record) in notes {
            if count >= MAX_BRANCH_RECORDS {
                break;
            }
            let text = |name: &str| record.get(name).and_then(Value::as_str).map(str::to_owned);
            if let (Some(scope), Some(note)) = (text("scope"), text("note")) {
                if valid_branch(&branch) && project_scope(&scope) && canonical_id(&note) {
                    kept.insert(branch, BranchRecord { scope, note });
                    count += 1;
                }
            }
        }
        if !kept.is_empty() {
            records.insert(repository, kept);
        }
    }
    records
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
        let branches = match top.remove("branches") {
            None => Map::new(),
            Some(Value::Object(branches)) => branches,
            Some(_) => return None,
        };
        let mut marks = Self {
            branches: parse_branches(branches),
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
            branches: &self.branches,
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

    /// The note recorded for `branch` of the repository `repository`, if any.
    pub fn branch(&self, repository: &str, branch: &str) -> Option<&BranchRecord> {
        self.branches.get(repository)?.get(branch)
    }

    /// Records the note of `branch` of `repository`: `note` in the project scope `scope`, in
    /// place of an earlier one. A new record past [`MAX_BRANCH_RECORDS`] is refused.
    pub fn set_branch(
        &mut self,
        repository: &str,
        branch: &str,
        scope: &str,
        note: &str,
    ) -> Result<(), MarkError> {
        if !is_repository_key(repository) || !valid_branch(branch) {
            return Err(MarkError::InvalidBranch);
        }
        if !project_scope(scope) || !canonical_id(note) {
            return Err(MarkError::InvalidId);
        }
        let count: usize = self.branches.values().map(BTreeMap::len).sum();
        if self.branch(repository, branch).is_none() && count >= MAX_BRANCH_RECORDS {
            return Err(MarkError::TooManyBranches);
        }
        self.branches
            .entry(repository.to_owned())
            .or_default()
            .insert(
                branch.to_owned(),
                BranchRecord {
                    scope: scope.to_owned(),
                    note: note.to_owned(),
                },
            );
        Ok(())
    }

    /// The branch records of a scope's notes, for a look or a change.
    fn branch_records_in<'a>(
        &'a mut self,
        scope: &'a str,
    ) -> impl Iterator<Item = &'a mut BranchRecord> + 'a {
        self.branches
            .values_mut()
            .flat_map(BTreeMap::values_mut)
            .filter(move |record| record.scope == scope)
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
        if scope == GENERAL_KEY {
            if let Some(record) = self.today.as_mut().filter(|record| record.note == from) {
                to.clone_into(&mut record.note);
            }
        }
        for record in self.branch_records_in(scope) {
            if record.note == from {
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
        let today = scope == GENERAL_KEY
            && self
                .today
                .as_ref()
                .is_some_and(|record| !listed.contains(record.note.as_str()));
        let branches = self
            .branches
            .values()
            .flat_map(BTreeMap::values)
            .any(|record| record.scope == scope && !listed.contains(record.note.as_str()));
        pinned || today || branches
    }

    /// Drops the marks of the scope's notes that are not in `keep` (its notes and its trash).
    pub fn prune(&mut self, scope: &str, keep: &BTreeSet<String>) {
        if let Some(notes) = self.pinned.get_mut(scope) {
            notes.retain(|note| keep.contains(note));
            if notes.is_empty() {
                self.pinned.remove(scope);
            }
        }
        if scope == GENERAL_KEY
            && self
                .today
                .as_ref()
                .is_some_and(|record| !keep.contains(&record.note))
        {
            self.today = None;
        }
        for records in self.branches.values_mut() {
            records.retain(|_, record| record.scope != scope || keep.contains(&record.note));
        }
        self.branches.retain(|_, records| !records.is_empty());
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

    const REPO: &str = "00112233445566778899aabbccddeeff";

    #[test]
    fn notes_of_branches_are_per_repository_and_branch() {
        let mut marks = Marks::default();
        marks.set_branch(REPO, "feature/x", SCOPE, N1).unwrap();
        assert_eq!(
            marks.branch(REPO, "feature/x"),
            Some(&BranchRecord {
                scope: SCOPE.to_owned(),
                note: N1.to_owned()
            })
        );
        assert_eq!(marks.branch(REPO, "main"), None);
        // A new note of the branch replaces the record.
        marks.set_branch(REPO, "feature/x", SCOPE, N2).unwrap();
        assert_eq!(marks.branch(REPO, "feature/x").unwrap().note, N2);
        for (repository, branch, scope, note) in [
            ("nope", "main", SCOPE, N1),
            (REPO, "a..b", SCOPE, N1),
            (REPO, "", SCOPE, N1),
        ] {
            assert!(matches!(
                marks.set_branch(repository, branch, scope, note),
                Err(MarkError::InvalidBranch)
            ));
        }
        // Never in General, never another form of ID.
        for (scope, note) in [("general", N1), ("../x", N1), (SCOPE, "N1")] {
            assert!(matches!(
                marks.set_branch(REPO, "main", scope, note),
                Err(MarkError::InvalidId)
            ));
        }
    }

    #[test]
    fn notes_of_branches_follow_a_new_id_and_orphans_go() {
        let other = "fedcba9876543210fedcba9876543210";
        let mut marks = Marks::default();
        marks.set_branch(REPO, "main", SCOPE, N1).unwrap();
        marks.set_branch(REPO, "dev", other, N1).unwrap();
        marks.carry_over(SCOPE, N1, N2);
        assert_eq!(marks.branch(REPO, "main").unwrap().note, N2);
        // Another scope's note of the same ID stays as it is.
        assert_eq!(marks.branch(REPO, "dev").unwrap().note, N1);
        let listed: HashSet<&str> = [N1].into();
        assert!(marks.has_others(SCOPE, &listed));
        assert!(!marks.has_others(other, &listed));
        marks.prune(SCOPE, &[N1.to_owned()].into());
        assert_eq!(marks.branch(REPO, "main"), None);
        assert!(marks.branch(REPO, "dev").is_some());
        marks.prune(other, &BTreeSet::new());
        assert!(marks.branches.is_empty());
    }

    #[test]
    fn notes_of_branches_are_bounded() {
        let mut marks = Marks::default();
        for index in 0..MAX_BRANCH_RECORDS {
            marks
                .set_branch(REPO, &format!("b{index}"), SCOPE, N1)
                .unwrap();
        }
        assert!(matches!(
            marks.set_branch(REPO, "one-more", SCOPE, N1),
            Err(MarkError::TooManyBranches)
        ));
        assert_eq!(MarkError::TooManyBranches.code(), "too-large");
        // A branch recorded already may still name another note.
        marks.set_branch(REPO, "b0", SCOPE, N2).unwrap();
        // The file never holds more than the limit, whatever was written into it.
        let mut many = Map::new();
        for index in 0..=MAX_BRANCH_RECORDS {
            many.insert(
                format!("b{index}"),
                serde_json::json!({ "scope": SCOPE, "note": N1 }),
            );
        }
        let json = serde_json::json!({ "version": 1, "branches": { REPO: many } });
        let parsed = Marks::parse(json.to_string().as_bytes()).unwrap();
        assert_eq!(
            parsed.branches.values().map(BTreeMap::len).sum::<usize>(),
            MAX_BRANCH_RECORDS
        );
        let written = parsed.to_bytes().unwrap();
        assert!(written.len() < MAX_MARKS_BYTES / 4, "{}", written.len());
    }

    #[test]
    fn branch_records_of_the_file_are_checked_one_by_one() {
        let json = serde_json::json!({
            "version": 1,
            "branches": {
                REPO: {
                    "feature/x": { "scope": SCOPE, "note": N1 },
                    "a..b": { "scope": SCOPE, "note": N1 },
                    "general-note": { "scope": "general", "note": N1 },
                    "bad-id": { "scope": SCOPE, "note": "x" },
                    "no-object": 3
                },
                "NOT-A-KEY": { "main": { "scope": SCOPE, "note": N1 } },
                "ffffffffffffffffffffffffffffffff": []
            }
        });
        let marks = Marks::parse(json.to_string().as_bytes()).unwrap();
        assert_eq!(marks.branches.len(), 1);
        assert_eq!(marks.branches[REPO].len(), 1);
        assert_eq!(marks.branch(REPO, "feature/x").unwrap().note, N1);
        let written: Value = serde_json::from_slice(&marks.to_bytes().unwrap()).unwrap();
        assert_eq!(
            written["branches"][REPO]["feature/x"],
            serde_json::json!({ "scope": SCOPE, "note": N1 })
        );
        // Without records the field is left out, as an older build writes the file.
        let empty: Value = serde_json::from_slice(&Marks::default().to_bytes().unwrap()).unwrap();
        assert!(empty.get("branches").is_none());
        assert!(Marks::parse(br#"{"version":1,"branches":[]}"#).is_none());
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
