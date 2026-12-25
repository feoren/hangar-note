//! Saved searches of the notes area (ADR 0061): a name and the text of the search field. Kept in
//! `searches.json` in Hangar Note's data folder, never in Hangar's files:
//!
//! ```json
//! { "version": 1,
//!   "searches": [ { "id": "<uuid>", "name": "Open work", "query": "has:tasks work" } ] }
//! ```
//!
//! The file is untrusted, and nothing in it is thrown away for being unknown: fields of a newer
//! build (at the top and in each search) are written back, and an entry this build cannot use stays
//! where it is, unseen. A file of a newer version is only read; every change is refused, so an
//! older build cannot rewrite what it does not understand.
//!
//! The rules live in [`Searches`], pure; [`crate::docfile::DocStore`] applies one change at a time
//! to the file as it is on disk, under `.searches.json.lock`.

use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use crate::docfile::{DocIo, DocStore, Document};
use crate::notes::{check_id, validate_title, INVALID_ID_CODE};

pub const SEARCHES_FILE: &str = "searches.json";
pub const SEARCHES_VERSION: u32 = 1;
/// Enough for anyone's searches, few enough for the sidebar.
pub const MAX_SEARCHES: usize = 30;
/// Deleted searches that stay undoable while the app runs.
pub const MAX_UNDO: usize = 20;
/// "Undo" never fails on the limit, so a file may hold this many more than [`MAX_SEARCHES`].
const MAX_LISTED: usize = MAX_SEARCHES + MAX_UNDO;
/// The limit of a category's name (ADR 0011), so a search stays one line of the sidebar.
pub const MAX_SEARCH_NAME_CHARS: usize = 40;
/// The limit of the search field (`MAX_SEARCH_CHARS` in `src/quickSearch.ts`).
pub const MAX_QUERY_CHARS: usize = 200;
/// Room for the entries, their unknown fields and those of a newer build.
const MAX_SEARCHES_FILE_BYTES: usize = 256 * 1024;

/// The name of a search is empty, too long or has control characters.
pub const SEARCH_NAME_CODE: &str = "search-name-invalid";
/// The same for its text, with its own limit.
pub const SEARCH_QUERY_CODE: &str = "search-query-invalid";
/// Another search has that name already (without regard to case).
pub const SEARCH_EXISTS_CODE: &str = "search-exists";
/// [`MAX_SEARCHES`] exist already.
pub const SEARCH_LIMIT_CODE: &str = "search-limit";
/// The file comes from a newer version and is only read.
pub const SEARCH_NEWER_CODE: &str = "search-newer";

pub type SearchStore = DocStore<Searches>;

/// One saved search, as a window sees it: never the fields of a newer build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedSearch {
    pub id: String,
    pub name: String,
    pub query: String,
}

/// An entry of the file: one this build can use, or one it keeps as it found it.
#[derive(Debug, Clone, PartialEq)]
enum Entry {
    Known {
        search: SavedSearch,
        extra: Map<String, Value>,
    },
    Kept(Value),
}

/// What a delete took away, so "Undo" can put it back as it was, its unknown fields included.
#[derive(Debug, Clone, PartialEq)]
pub struct DeletedSearch {
    search: SavedSearch,
    extra: Map<String, Value>,
    /// Its place among all entries of the file.
    position: usize,
}

impl DeletedSearch {
    pub fn id(&self) -> &str {
        &self.search.id
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error("Invalid search name: {0}")]
    InvalidName(&'static str),
    #[error("Invalid search text: {0}")]
    InvalidQuery(&'static str),
    #[error("A saved search with that name exists already")]
    Exists,
    #[error("No more saved searches allowed")]
    Limit,
    #[error("The saved searches come from a newer version")]
    Newer,
    #[error("Unknown saved search")]
    Unknown,
    #[error("Invalid search ID")]
    InvalidId,
    #[error(transparent)]
    Io(#[from] DocIo),
}

impl SearchError {
    /// The fixed code of every variant (security review B4).
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidName(_) => SEARCH_NAME_CODE,
            Self::InvalidQuery(_) => SEARCH_QUERY_CODE,
            Self::Exists => SEARCH_EXISTS_CODE,
            Self::Limit => SEARCH_LIMIT_CODE,
            Self::Newer => SEARCH_NEWER_CODE,
            Self::Unknown => crate::fsio::StorageCode::NotFound.as_str(),
            Self::InvalidId => INVALID_ID_CODE,
            Self::Io(error) => error.code().as_str(),
        }
    }
}

impl Serialize for SearchError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// A name by the rules of note titles, at most [`MAX_SEARCH_NAME_CHARS`] characters.
pub fn validate_search_name(name: &str) -> Result<String, SearchError> {
    let name = validate_title(name).map_err(|_| SearchError::InvalidName("not a name"))?;
    if name.chars().count() > MAX_SEARCH_NAME_CHARS {
        return Err(SearchError::InvalidName("too long"));
    }
    Ok(name)
}

/// The text of a search: trimmed, one line, not empty, at most [`MAX_QUERY_CHARS`] characters.
pub fn validate_query(query: &str) -> Result<String, SearchError> {
    let query = query.trim();
    if query.is_empty() {
        return Err(SearchError::InvalidQuery("empty"));
    }
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(SearchError::InvalidQuery("too long"));
    }
    if query
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err(SearchError::InvalidQuery("control character"));
    }
    Ok(query.to_owned())
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn checked_id(id: &str) -> Result<String, SearchError> {
    check_id(id).map_err(|_| SearchError::InvalidId)
}

/// All entries in the order of the file. Pure.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Searches {
    entries: Vec<Entry>,
    /// Fields of a newer build at the top of the file.
    extra: Map<String, Value>,
    /// The version of a newer build; such a file is never written.
    newer: Option<u64>,
}

#[derive(Serialize)]
struct OnDisk<'a> {
    version: u64,
    searches: Vec<Value>,
    #[serde(flatten)]
    extra: &'a Map<String, Value>,
}

impl Document for Searches {
    const MAX_BYTES: usize = MAX_SEARCHES_FILE_BYTES;

    /// `None` only for something that is no file of saved searches at all.
    fn parse(bytes: &[u8]) -> Option<Self> {
        let Value::Object(mut top) = serde_json::from_slice::<Value>(bytes).ok()? else {
            return None;
        };
        let version = top.remove("version")?.as_u64()?;
        let current = u64::from(SEARCHES_VERSION);
        if version < current {
            return None;
        }
        let newer = (version > current).then_some(version);
        let list = match top.remove("searches") {
            None => Vec::new(),
            Some(Value::Array(list)) => list,
            // A newer build may hold them otherwise: nothing to show, nothing to write.
            Some(_) if newer.is_some() => Vec::new(),
            Some(_) => return None,
        };
        let mut parsed = Self {
            entries: Vec::new(),
            extra: top,
            newer,
        };
        for value in list {
            let entry = parsed.usable(&value).unwrap_or(Entry::Kept(value));
            parsed.entries.push(entry);
        }
        Some(parsed)
    }

    fn to_bytes(&self) -> serde_json::Result<Vec<u8>> {
        let searches = self
            .entries
            .iter()
            .map(|entry| match entry {
                Entry::Kept(value) => value.clone(),
                Entry::Known { search, extra } => {
                    let mut fields = extra.clone();
                    fields.insert("id".into(), search.id.clone().into());
                    fields.insert("name".into(), search.name.clone().into());
                    fields.insert("query".into(), search.query.clone().into());
                    Value::Object(fields)
                }
            })
            .collect();
        serde_json::to_vec_pretty(&OnDisk {
            version: self.newer.unwrap_or_else(|| u64::from(SEARCHES_VERSION)),
            searches,
            extra: &self.extra,
        })
    }
}

impl Searches {
    /// The entry as a search, `None` when it breaks a rule, repeats an ID or a name, or is past
    /// the limit: such an entry is kept as it is.
    fn usable(&self, value: &Value) -> Option<Entry> {
        let mut fields = value.as_object()?.clone();
        let mut text = |key: &str| match fields.remove(key)? {
            Value::String(text) => Some(text),
            _ => None,
        };
        let (id, name, query) = (text("id")?, text("name")?, text("query")?);
        if !check_id(&id).is_ok_and(|checked| checked == id) {
            return None;
        }
        let name = validate_search_name(&name).ok()?;
        let query = validate_query(&query).ok()?;
        let taken = self
            .known()
            .any(|other| other.id == id || same_name(&other.name, &name));
        if taken || self.known().count() >= MAX_LISTED {
            return None;
        }
        Some(Entry::Known {
            search: SavedSearch { id, name, query },
            extra: fields,
        })
    }

    fn known(&self) -> impl Iterator<Item = &SavedSearch> {
        self.entries.iter().filter_map(|entry| match entry {
            Entry::Known { search, .. } => Some(search),
            Entry::Kept(_) => None,
        })
    }

    /// The searches in their order.
    pub fn list(&self) -> Vec<SavedSearch> {
        self.known().cloned().collect()
    }

    fn writable(&self) -> Result<(), SearchError> {
        match self.newer {
            Some(_) => Err(SearchError::Newer),
            None => Ok(()),
        }
    }

    fn position(&self, id: &str) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| matches!(entry, Entry::Known { search, .. } if search.id == id))
    }

    fn known_position(&self, id: &str) -> Result<usize, SearchError> {
        let id = checked_id(id)?;
        self.position(&id).ok_or(SearchError::Unknown)
    }

    fn taken(&self, name: &str, except: Option<&str>) -> bool {
        self.known()
            .any(|other| Some(other.id.as_str()) != except && same_name(&other.name, name))
    }

    /// `base`, else "`base` 2" and so on, cut so the whole stays within the limit.
    fn free_name(&self, base: &str) -> Result<String, SearchError> {
        let base = validate_search_name(base)?;
        if !self.taken(&base, None) {
            return Ok(base);
        }
        for n in 2..=MAX_LISTED + 1 {
            let suffix = format!(" {n}");
            let room = MAX_SEARCH_NAME_CHARS - suffix.chars().count();
            let head: String = base.chars().take(room).collect();
            let name = format!("{}{suffix}", head.trim_end());
            if !self.taken(&name, None) {
                return Ok(name);
            }
        }
        Err(SearchError::Exists)
    }

    /// A new search at the end under the ID given (the caller makes a fresh one).
    pub fn create(
        &mut self,
        id: &str,
        name: &str,
        query: &str,
    ) -> Result<SavedSearch, SearchError> {
        self.writable()?;
        let id = checked_id(id)?;
        if self.known().count() >= MAX_SEARCHES {
            return Err(SearchError::Limit);
        }
        if self.position(&id).is_some() {
            return Err(SearchError::InvalidId);
        }
        let search = SavedSearch {
            id,
            name: self.free_name(name)?,
            query: validate_query(query)?,
        };
        self.entries.push(Entry::Known {
            search: search.clone(),
            extra: Map::new(),
        });
        Ok(search)
    }

    /// A new name; another search's name is refused.
    pub fn rename(&mut self, id: &str, name: &str) -> Result<SavedSearch, SearchError> {
        self.writable()?;
        let at = self.known_position(id)?;
        let name = validate_search_name(name)?;
        let own = checked_id(id)?;
        if self.taken(&name, Some(&own)) {
            return Err(SearchError::Exists);
        }
        match &mut self.entries[at] {
            Entry::Known { search, .. } => {
                search.name = name;
                Ok(search.clone())
            }
            Entry::Kept(_) => Err(SearchError::Unknown),
        }
    }

    pub fn delete(&mut self, id: &str) -> Result<DeletedSearch, SearchError> {
        self.writable()?;
        let position = self.known_position(id)?;
        match self.entries.remove(position) {
            Entry::Known { search, extra } => Ok(DeletedSearch {
                search,
                extra,
                position,
            }),
            Entry::Kept(_) => Err(SearchError::Unknown),
        }
    }

    /// Puts a deleted search back at its place ("Undo"); back already: as it is. A name taken
    /// meanwhile gets the next free number.
    pub fn restore(&mut self, deleted: &DeletedSearch) -> Result<SavedSearch, SearchError> {
        self.writable()?;
        if let Some(search) = self.known().find(|other| other.id == deleted.search.id) {
            return Ok(search.clone());
        }
        let mut search = deleted.search.clone();
        search.name = self.free_name(&search.name)?;
        let to = deleted.position.min(self.entries.len());
        self.entries.insert(
            to,
            Entry::Known {
                search: search.clone(),
                extra: deleted.extra.clone(),
            },
        );
        Ok(search)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::MetaWrites;
    use crate::test_support::TempDir;
    use std::fs;

    const S1: &str = "11111111-1111-4111-8111-111111111111";
    const S2: &str = "22222222-2222-4222-8222-222222222222";
    const S3: &str = "33333333-3333-4333-8333-333333333333";

    fn names(data: &Searches) -> Vec<String> {
        data.list().into_iter().map(|s| s.name).collect()
    }

    fn parsed(text: &str) -> Searches {
        Searches::parse(text.as_bytes()).unwrap()
    }

    fn written(data: &Searches) -> Value {
        serde_json::from_slice(&data.to_bytes().unwrap()).unwrap()
    }

    #[test]
    fn names_and_texts_are_bounded() {
        let mut data = Searches::default();
        assert_eq!(data.create(S1, " Work ", "  milk  ").unwrap().query, "milk");
        assert_eq!(data.create(S2, "work", "x").unwrap().name, "work 2");
        for bad in ["", "   ", "a\nb", &"q".repeat(MAX_QUERY_CHARS + 1)] {
            assert!(
                matches!(data.create(S3, "n", bad), Err(SearchError::InvalidQuery(_))),
                "{bad:?}"
            );
        }
        assert!(matches!(
            data.create(S3, &"n".repeat(MAX_SEARCH_NAME_CHARS + 1), "q"),
            Err(SearchError::InvalidName(_))
        ));
        assert!(matches!(data.rename(S2, "WORK"), Err(SearchError::Exists)));
        assert!(matches!(data.rename(S3, "x"), Err(SearchError::Unknown)));
        assert!(matches!(
            data.rename("no", "x"),
            Err(SearchError::InvalidId)
        ));
    }

    #[test]
    fn the_number_of_searches_is_limited() {
        let mut data = Searches::default();
        for n in 0..MAX_SEARCHES {
            let id = format!("00000000-0000-4000-8000-{n:012}");
            data.create(&id, &format!("n{n}"), "q").unwrap();
        }
        assert!(matches!(
            data.create(S1, "more", "q"),
            Err(SearchError::Limit)
        ));
    }

    #[test]
    fn a_refused_name_and_a_refused_text_have_codes_of_their_own() {
        let mut data = Searches::default();
        let name = data.create(S1, &"n".repeat(41), "q").unwrap_err();
        assert_eq!(name.code(), "search-name-invalid");
        assert_eq!(
            data.create(S1, "a\tb", "q").unwrap_err().code(),
            "search-name-invalid"
        );
        let text = data.create(S1, "n", &"q".repeat(201)).unwrap_err();
        assert_eq!(text.code(), "search-query-invalid");
    }

    #[test]
    fn direction_marks_leave_a_search_name() {
        let mut data = Searches::default();
        let made = data.create(S1, "\u{202E}Wo\u{2066}rk", "q").unwrap();
        assert_eq!(made.name, "Work");
    }

    #[test]
    fn undo_never_fails_on_the_limit_and_the_search_stays_listed() {
        let mut data = Searches::default();
        for n in 0..MAX_SEARCHES {
            let id = format!("00000000-0000-4000-8000-{n:012}");
            data.create(&id, &format!("n{n}"), "q").unwrap();
        }
        let deleted = data.delete("00000000-0000-4000-8000-000000000000").unwrap();
        data.create(S1, "more", "q").unwrap();
        data.restore(&deleted).unwrap();
        assert_eq!(data.list().len(), MAX_SEARCHES + 1);
        let read = Searches::parse(&data.to_bytes().unwrap()).unwrap();
        assert_eq!(read.list(), data.list());
    }

    #[test]
    fn delete_and_restore_keep_place_and_unknown_fields() {
        let mut data = parsed(&format!(
            r#"{{"version":1,"searches":[
                {{"id":"{S1}","name":"a","query":"q"}},
                {{"id":"{S2}","name":"b","query":"r","icon":"star"}},
                {{"id":"{S3}","name":"c","query":"s"}}]}}"#
        ));
        let deleted = data.delete(S2).unwrap();
        assert_eq!(names(&data), ["a", "c"]);
        data.restore(&deleted).unwrap();
        assert_eq!(names(&data), ["a", "b", "c"]);
        assert_eq!(written(&data)["searches"][1]["icon"], "star");
        // Restoring twice changes nothing.
        data.restore(&deleted).unwrap();
        assert_eq!(names(&data).len(), 3);
    }

    #[test]
    fn unknown_and_broken_entries_survive_a_change() {
        let mut data = parsed(&format!(
            r#"{{"version":1,"theme":"later","searches":[
                7, {{"id":"nope","name":"x","query":"y"}},
                {{"id":"{S1}","name":"a","query":"q"}},
                {{"id":"{S2}","kind":"smart","name":"b"}}]}}"#
        ));
        assert_eq!(names(&data), ["a"]);
        data.create(S3, "new", "z").unwrap();
        let out = written(&data);
        assert_eq!(out["theme"], "later");
        assert_eq!(out["searches"].as_array().unwrap().len(), 5);
        assert_eq!(out["searches"][0], 7);
        assert_eq!(out["searches"][3]["kind"], "smart");
    }

    #[test]
    fn a_newer_file_is_read_and_never_written() {
        let dir = TempDir::new("searches-newer");
        let path = dir.path().join(SEARCHES_FILE);
        let text =
            format!(r#"{{"version":2,"searches":[{{"id":"{S1}","name":"a","query":"q"}}]}}"#);
        fs::write(&path, &text).unwrap();
        let store = SearchStore::open(&path, MetaWrites::Allowed);
        assert_eq!(store.refresh().list().len(), 1);
        let refused = store.change(|data| data.create(S2, "b", "r"));
        assert!(matches!(refused, Err(SearchError::Newer)));
        assert!(matches!(
            store.change(|data| data.delete(S1)),
            Err(SearchError::Newer)
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn two_stores_on_one_file_keep_each_others_searches() {
        let dir = TempDir::new("searches-two");
        let path = dir.path().join(SEARCHES_FILE);
        let a = SearchStore::open(&path, MetaWrites::Allowed);
        let b = SearchStore::open(&path, MetaWrites::Allowed);
        a.change(|data| data.create(S1, "one", "q")).unwrap();
        b.change(|data| data.create(S2, "two", "r")).unwrap();
        assert_eq!(names(&a.refresh()), ["one", "two"]);
    }
}
