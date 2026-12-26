//! Text snippets (ADR 0072): a short key such as `;hi` that the editor turns into a longer text
//! after the person confirms it. Kept in `snippets.json` in Hangar Note's data folder, never in
//! the notes folder:
//!
//! ```json
//! { "version": 1,
//!   "snippets": [ { "id": "<uuid>", "key": "hi", "text": "Hello {cursor}" } ] }
//! ```
//!
//! The file is untrusted and follows the rules of `searches.json` (ADR 0061): unknown fields and
//! entries this build cannot use are written back, a file of a newer version is only read, and a
//! file that is no file of snippets at all is set aside before the next write, never overwritten.
//!
//! The rules live in [`Snippets`], pure; [`crate::docfile::DocStore`] applies one change at a time
//! to the file as it is on disk, under `.snippets.json.lock`.

use std::collections::HashSet;

use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use crate::docfile::{DocIo, DocStore, Document};
use crate::notes::{check_id, INVALID_ID_CODE};

pub const SNIPPETS_FILE: &str = "snippets.json";
pub const SNIPPETS_VERSION: u32 = 1;
pub const MAX_SNIPPETS: usize = 100;
/// Deleted snippets that stay undoable while the app runs.
pub const MAX_UNDO: usize = 20;
/// "Undo" never fails on the limit, so a file may hold this many more than [`MAX_SNIPPETS`].
const MAX_LISTED: usize = MAX_SNIPPETS + MAX_UNDO;
pub const MAX_KEY_CHARS: usize = 32;
pub const MAX_TEXT_CHARS: usize = 10_000;
/// Every snippet at its longest, four bytes a character, and room for escapes and unknown fields.
const MAX_SNIPPETS_FILE_BYTES: usize = 6 * 1024 * 1024;

pub const SNIPPET_KEY_CODE: &str = "snippet-key-invalid";
pub const SNIPPET_TEXT_CODE: &str = "snippet-text-invalid";
pub const SNIPPET_EXISTS_CODE: &str = "snippet-exists";
pub const SNIPPET_LIMIT_CODE: &str = "snippet-limit";
pub const SNIPPET_NEWER_CODE: &str = "snippet-newer";

pub type SnippetStore = DocStore<Snippets>;

/// One snippet, as a window sees it: never the fields of a newer build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snippet {
    pub id: String,
    /// Without the `;` in front.
    pub key: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
enum Entry {
    Known {
        snippet: Snippet,
        extra: Map<String, Value>,
    },
    Kept(Value),
}

/// What a delete took away, so "Undo" can put it back as it was.
#[derive(Debug, Clone, PartialEq)]
pub struct DeletedSnippet {
    snippet: Snippet,
    extra: Map<String, Value>,
    position: usize,
}

impl DeletedSnippet {
    pub fn id(&self) -> &str {
        &self.snippet.id
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SnippetError {
    #[error("Invalid snippet key")]
    InvalidKey,
    #[error("Invalid snippet text")]
    InvalidText,
    #[error("A snippet with that key exists already")]
    Exists,
    #[error("No more snippets allowed")]
    Limit,
    #[error("The snippets come from a newer version")]
    Newer,
    #[error("Unknown snippet")]
    Unknown,
    #[error("Invalid snippet ID")]
    InvalidId,
    #[error(transparent)]
    Io(#[from] DocIo),
}

impl SnippetError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidKey => SNIPPET_KEY_CODE,
            Self::InvalidText => SNIPPET_TEXT_CODE,
            Self::Exists => SNIPPET_EXISTS_CODE,
            Self::Limit => SNIPPET_LIMIT_CODE,
            Self::Newer => SNIPPET_NEWER_CODE,
            Self::Unknown => crate::fsio::StorageCode::NotFound.as_str(),
            Self::InvalidId => INVALID_ID_CODE,
            Self::Io(error) => error.code().as_str(),
        }
    }
}

impl Serialize for SnippetError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// A key: letters, digits, `_` and `-`, one to [`MAX_KEY_CHARS`]; a `;` typed in front is taken
/// off. The same rule as `validKey` in `src/snippets.ts`.
pub fn validate_key(key: &str) -> Result<String, SnippetError> {
    let key = key.trim();
    let key = key.strip_prefix(';').unwrap_or(key);
    let ok = !key.is_empty()
        && key.chars().count() <= MAX_KEY_CHARS
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-' || is_mark(c));
    if ok {
        Ok(key.to_owned())
    } else {
        Err(SnippetError::InvalidKey)
    }
}

/// The combining accents a decomposed letter carries.
fn is_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036F}')
}

/// A text: not only blanks, LF line ends, no control characters but tab and line break, at most
/// [`MAX_TEXT_CHARS`].
pub fn validate_text(text: &str) -> Result<String, SnippetError> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let ok = !text.trim().is_empty()
        && text.chars().count() <= MAX_TEXT_CHARS
        && text
            .chars()
            .all(|c| c == '\n' || c == '\t' || !c.is_control());
    if ok {
        Ok(text)
    } else {
        Err(SnippetError::InvalidText)
    }
}

fn same_key(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// A fresh ID for a new snippet.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// All entries in the order of the file. Pure.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snippets {
    entries: Vec<Entry>,
    extra: Map<String, Value>,
    newer: Option<u64>,
}

/// The snippet an entry of the file holds, with its unknown fields, if this build can use it.
fn usable(value: &Value) -> Option<(Snippet, Map<String, Value>)> {
    let mut fields = value.as_object()?.clone();
    let mut string = |name: &str| match fields.remove(name)? {
        Value::String(text) => Some(text),
        _ => None,
    };
    let (id, key, text) = (string("id")?, string("key")?, string("text")?);
    if !check_id(&id).is_ok_and(|checked| checked == id) {
        return None;
    }
    let key = validate_key(&key).ok()?;
    let text = validate_text(&text).ok()?;
    Some((Snippet { id, key, text }, fields))
}

#[derive(Serialize)]
struct OnDisk<'a> {
    version: u64,
    snippets: Vec<Value>,
    #[serde(flatten)]
    extra: &'a Map<String, Value>,
}

impl Document for Snippets {
    const MAX_BYTES: usize = MAX_SNIPPETS_FILE_BYTES;

    fn parse(bytes: &[u8]) -> Option<Self> {
        let Value::Object(mut top) = serde_json::from_slice::<Value>(bytes).ok()? else {
            return None;
        };
        let version = top.remove("version")?.as_u64()?;
        let current = u64::from(SNIPPETS_VERSION);
        if version < current {
            return None;
        }
        let newer = (version > current).then_some(version);
        let list = match top.remove("snippets") {
            None => Vec::new(),
            Some(Value::Array(list)) => list,
            Some(_) if newer.is_some() => Vec::new(),
            Some(_) => return None,
        };
        let mut parsed = Self {
            entries: Vec::new(),
            extra: top,
            newer,
        };
        // What is taken already, so a huge file is read in one pass.
        let mut ids = HashSet::new();
        let mut keys = HashSet::new();
        for value in list {
            let entry = match (ids.len() < MAX_LISTED).then(|| usable(&value)).flatten() {
                Some((snippet, extra))
                    if !ids.contains(&snippet.id)
                        && !keys.contains(&snippet.key.to_lowercase()) =>
                {
                    ids.insert(snippet.id.clone());
                    keys.insert(snippet.key.to_lowercase());
                    Entry::Known { snippet, extra }
                }
                _ => Entry::Kept(value),
            };
            parsed.entries.push(entry);
        }
        Some(parsed)
    }

    fn to_bytes(&self) -> serde_json::Result<Vec<u8>> {
        let snippets = self
            .entries
            .iter()
            .map(|entry| match entry {
                Entry::Kept(value) => value.clone(),
                Entry::Known { snippet, extra } => {
                    let mut fields = extra.clone();
                    fields.insert("id".into(), snippet.id.clone().into());
                    fields.insert("key".into(), snippet.key.clone().into());
                    fields.insert("text".into(), snippet.text.clone().into());
                    Value::Object(fields)
                }
            })
            .collect();
        serde_json::to_vec_pretty(&OnDisk {
            version: self.newer.unwrap_or_else(|| u64::from(SNIPPETS_VERSION)),
            snippets,
            extra: &self.extra,
        })
    }
}

impl Snippets {
    fn known(&self) -> impl Iterator<Item = &Snippet> {
        self.entries.iter().filter_map(|entry| match entry {
            Entry::Known { snippet, .. } => Some(snippet),
            Entry::Kept(_) => None,
        })
    }

    pub fn list(&self) -> Vec<Snippet> {
        self.known().cloned().collect()
    }

    /// Whether changes are refused because a newer build wrote the file.
    pub fn is_newer(&self) -> bool {
        self.newer.is_some()
    }

    fn writable(&self) -> Result<(), SnippetError> {
        match self.newer {
            Some(_) => Err(SnippetError::Newer),
            None => Ok(()),
        }
    }

    fn position(&self, id: &str) -> Result<usize, SnippetError> {
        let id = check_id(id).map_err(|_| SnippetError::InvalidId)?;
        self.entries
            .iter()
            .position(|entry| matches!(entry, Entry::Known { snippet, .. } if snippet.id == id))
            .ok_or(SnippetError::Unknown)
    }

    fn taken(&self, key: &str, except: Option<&str>) -> bool {
        self.known()
            .any(|other| Some(other.id.as_str()) != except && same_key(&other.key, key))
    }

    /// A new snippet at the end under the ID given (the caller makes a fresh one).
    pub fn create(&mut self, id: &str, key: &str, text: &str) -> Result<Snippet, SnippetError> {
        self.writable()?;
        if !matches!(self.position(id), Err(SnippetError::Unknown)) {
            return Err(SnippetError::InvalidId);
        }
        if self.known().count() >= MAX_SNIPPETS {
            return Err(SnippetError::Limit);
        }
        let key = validate_key(key)?;
        if self.taken(&key, None) {
            return Err(SnippetError::Exists);
        }
        let snippet = Snippet {
            id: id.to_owned(),
            key,
            text: validate_text(text)?,
        };
        self.entries.push(Entry::Known {
            snippet: snippet.clone(),
            extra: Map::new(),
        });
        Ok(snippet)
    }

    pub fn update(&mut self, id: &str, key: &str, text: &str) -> Result<Snippet, SnippetError> {
        self.writable()?;
        let at = self.position(id)?;
        let key = validate_key(key)?;
        let text = validate_text(text)?;
        if self.taken(&key, Some(id)) {
            return Err(SnippetError::Exists);
        }
        match &mut self.entries[at] {
            Entry::Known { snippet, .. } => {
                snippet.key = key;
                snippet.text = text;
                Ok(snippet.clone())
            }
            Entry::Kept(_) => Err(SnippetError::Unknown),
        }
    }

    pub fn delete(&mut self, id: &str) -> Result<DeletedSnippet, SnippetError> {
        self.writable()?;
        let position = self.position(id)?;
        match self.entries.remove(position) {
            Entry::Known { snippet, extra } => Ok(DeletedSnippet {
                snippet,
                extra,
                position,
            }),
            Entry::Kept(_) => Err(SnippetError::Unknown),
        }
    }

    /// "Undo": back at its place; a key taken meanwhile is refused (the person renames that one).
    pub fn restore(&mut self, deleted: &DeletedSnippet) -> Result<Snippet, SnippetError> {
        self.writable()?;
        if let Some(back) = self.known().find(|other| other.id == deleted.snippet.id) {
            return Ok(back.clone());
        }
        if self.taken(&deleted.snippet.key, None) {
            return Err(SnippetError::Exists);
        }
        let to = deleted.position.min(self.entries.len());
        self.entries.insert(
            to,
            Entry::Known {
                snippet: deleted.snippet.clone(),
                extra: deleted.extra.clone(),
            },
        );
        Ok(deleted.snippet.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::MetaWrites;
    use crate::test_support::TempDir;
    use std::fs;

    const A: &str = "11111111-1111-4111-8111-111111111111";
    const B: &str = "22222222-2222-4222-8222-222222222222";

    #[test]
    fn keys_and_texts_are_checked() {
        for good in ["hi", ";hi", "Gruß", "a_b-2", "имя", "挨拶"] {
            assert!(validate_key(good).is_ok(), "{good}");
        }
        for bad in ["", ";", "a b", "a;b", "a.b", ";;a", &"k".repeat(33)] {
            assert!(validate_key(bad).is_err(), "{bad}");
        }
        assert_eq!(validate_text("a\r\n\tb").unwrap(), "a\n\tb");
        for bad in ["", " \n ", "a\u{7}b", &"x".repeat(MAX_TEXT_CHARS + 1)] {
            assert!(validate_text(bad).is_err(), "{bad:.20}");
        }
    }

    #[test]
    fn a_key_is_used_once_without_regard_to_case() {
        let mut data = Snippets::default();
        data.create(A, "Hi", "x").unwrap();
        assert!(matches!(
            data.create(B, "hI", "y"),
            Err(SnippetError::Exists)
        ));
        data.create(B, "ho", "y").unwrap();
        assert!(matches!(
            data.update(B, "HI", "y"),
            Err(SnippetError::Exists)
        ));
        assert_eq!(data.update(A, "hi", "new").unwrap().text, "new");
        assert!(matches!(
            data.create(A, "z", "z"),
            Err(SnippetError::InvalidId)
        ));
    }

    #[test]
    fn the_number_is_limited_and_undo_never_fails_on_it() {
        let mut data = Snippets::default();
        let id = |n: usize| format!("00000000-0000-4000-8000-{n:012}");
        for n in 0..MAX_SNIPPETS {
            data.create(&id(n), &format!("k{n}"), "t").unwrap();
        }
        assert!(matches!(
            data.create(A, "more", "t"),
            Err(SnippetError::Limit)
        ));
        let gone = data.delete(&id(0)).unwrap();
        data.create(A, "more", "t").unwrap();
        data.restore(&gone).unwrap();
        assert_eq!(data.list().len(), MAX_SNIPPETS + 1);
        assert_eq!(data.list()[0].key, "k0");
        let read = Snippets::parse(&data.to_bytes().unwrap()).unwrap();
        assert_eq!(read.list(), data.list());
    }

    #[test]
    fn a_huge_file_is_read_up_to_the_limit_and_keeps_the_rest() {
        let id = |n: usize| format!("00000000-0000-4000-8000-{n:012}");
        let entry =
            |n: usize, key: String| serde_json::json!({ "id": id(n), "key": key, "text": "t" });
        let mut list = vec![
            entry(0, "a".into()),
            entry(0, "b".into()),
            entry(1, "A".into()),
        ];
        list.extend((2..20_000).map(|n| entry(n, format!("k{n}"))));
        let text = serde_json::json!({ "version": 1, "snippets": list }).to_string();
        let data = Snippets::parse(text.as_bytes()).unwrap();
        assert_eq!(data.list().len(), MAX_LISTED);
        assert_eq!(data.list()[0].key, "a");
        assert_eq!(data.list()[1].key, "k2");
        let out: Value = serde_json::from_slice(&data.to_bytes().unwrap()).unwrap();
        assert_eq!(out["snippets"].as_array().unwrap().len(), 20_001);
    }

    #[test]
    fn undo_refuses_a_key_taken_meanwhile() {
        let mut data = Snippets::default();
        data.create(A, "hi", "one").unwrap();
        let gone = data.delete(A).unwrap();
        data.create(B, "hi", "two").unwrap();
        assert!(matches!(data.restore(&gone), Err(SnippetError::Exists)));
    }

    #[test]
    fn unknown_fields_and_broken_entries_survive() {
        let text = format!(
            r#"{{"version":1,"later":true,"snippets":[7,{{"id":"{A}","key":"a","text":"t","icon":"x"}}]}}"#
        );
        let mut data = Snippets::parse(text.as_bytes()).unwrap();
        data.create(B, "b", "u").unwrap();
        let out: Value = serde_json::from_slice(&data.to_bytes().unwrap()).unwrap();
        assert_eq!(out["later"], true);
        assert_eq!(out["snippets"][0], 7);
        assert_eq!(out["snippets"][1]["icon"], "x");
    }

    #[test]
    fn a_newer_file_is_never_written() {
        let dir = TempDir::new("snippets-newer");
        let path = dir.path().join(SNIPPETS_FILE);
        let text = r#"{"version":2,"snippets":{"other":"shape"}}"#;
        fs::write(&path, text).unwrap();
        let store = SnippetStore::open(&path, MetaWrites::Allowed);
        let refused = store.change(|data| data.create(A, "a", "t"));
        assert!(matches!(refused, Err(SnippetError::Newer)));
        assert!(store.refresh().is_newer());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn a_broken_file_is_kept_aside_and_never_overwritten() {
        let dir = TempDir::new("snippets-broken");
        let path = dir.path().join(SNIPPETS_FILE);
        fs::write(&path, b"{ marker-snip").unwrap();
        let store = SnippetStore::open(&path, MetaWrites::Deferred);
        assert_eq!(fs::read(&path).unwrap(), b"{ marker-snip");
        store.change(|data| data.create(A, "a", "t")).unwrap();
        let aside = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .find(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("snippets.json.broken-")
            })
            .unwrap();
        assert_eq!(fs::read(aside.path()).unwrap(), b"{ marker-snip");
    }

    #[test]
    fn two_stores_on_one_file_keep_each_others_snippets() {
        let dir = TempDir::new("snippets-two");
        let path = dir.path().join(SNIPPETS_FILE);
        let a = SnippetStore::open(&path, MetaWrites::Allowed);
        let b = SnippetStore::open(&path, MetaWrites::Allowed);
        std::thread::scope(|scope| {
            for (store, prefix) in [(&a, "a"), (&b, "b")] {
                scope.spawn(move || {
                    for n in 0..10 {
                        let id = uuid::Uuid::new_v4().to_string();
                        store
                            .change(|data| data.create(&id, &format!("{prefix}{n}"), "t"))
                            .unwrap();
                    }
                });
            }
        });
        assert_eq!(a.refresh().list().len(), 20);
    }
}
