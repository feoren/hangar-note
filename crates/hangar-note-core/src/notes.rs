//! Hangar's private notes, in place (ADR 0002, storage option 1). Ported from Hangar's
//! `src-tauri/src/notes.rs` (MIT, same owner; Hangar ADR 0004 and its notes contract), so the
//! files stay byte for byte what Hangar reads and writes:
//!
//! ```text
//! notes/
//!   general/                   the General area, without a folder
//!   <32 hex from SHA-256>/     per working folder, key from the normalized path
//!     folder.json              original path, title, order and stable IDs
//!     <title>.md               the notes, readable in Explorer as well
//!     assets/                  images the notes link (Hangar Note only, `images.rs`)
//!     files/<hash>/            attached files (Hangar Note only, `attachments.rs`)
//!     .trash/                  deleted notes (moved, not deleted)
//!       trash.json             ID, title and time of each deleted note, for restoring
//! ```
//!
//! A note's ID is stored only in `folder.json`, so the file name can follow the title. If a file
//! is missing, its entry is dropped; a `.md` file added from outside is adopted with an ID derived
//! from its scope and name (`stable_id`), the same whether the store may write or not.
//! The store never follows a symbolic link, junction or other reparse point in the notes tree: a
//! linked scope folder or trash counts as missing, a linked note file is not a note, and the
//! migration leaves links where they are.
//!
//! **The folder is shared and untrusted.** Hangar Note never adds a field to `folder.json` or
//! `trash.json`, but it parses both tolerantly and keeps every field it does not know, at the top
//! and in each entry (`extra`), so a rewrite loses nothing a newer Hangar wrote. An entry that does
//! not parse, or whose ID or file name is unsafe ([`plain_markdown_name`]), is skipped with a log
//! line that names no title, and is never followed. An index that is valid JSON of an unknown
//! version or shape, or that cannot be read (too large, a link, unreadable), is left byte for
//! byte: the scope's notes are listed from the files under IDs derived from their names, their
//! text can be read and saved, and changes to the index (create, rename, delete, restore) are
//! refused with the storage code `io` until the file is fixed. Only an index that is not JSON at
//! all is set aside, under the scope lock, as `<name>.broken-<millis>` in its folder (never over
//! an existing file), so the scope works again with a new index built from the same files under
//! the same derived IDs. Contents are never logged.
//!
//! **Shared with Hangar** (ADR 0005, contract "notes-shared 1"). Hangar writes the same folder at
//! the same time. Every read-modify-write of a scope's `folder.json` or `.trash/trash.json`, and
//! every write of a note's text, holds the scope lock, an exclusive OS file lock on
//! `<scope>/.lock` ([`SCOPE_LOCK_FILE`]), waits for it at most [`SCOPE_LOCK_WAIT`], re-reads the
//! file from disk under it and writes it atomically. Nothing is written from a copy kept in
//! memory. The lock file is opened without following a link, must be a plain file with one name,
//! cannot be deleted or renamed while held on Windows, and is checked by identity once locked
//! ([`lock_scope_with`]). Opening a scope for writing also removes stale temporary files of
//! crashed atomic writes ([`sweep_temps_in`]). A note's version is the SHA-256 of its bytes
//! ([`content_version`]); its text is written only while the file still hashes to the version the
//! editor read ([`NotesStore::write_note_checked`]); new files are created without replacing one
//! that appeared meanwhile, and moves never replace a file.
//!
//! **Read only** (another Hangar Note holds the writer lock, `access.rs`): the store writes
//! nothing at all, no sync, no set-aside metadata, no migration, not even the scope lock file.
//! Reading still syncs in memory; a file without an entry then gets an ID derived from its scope
//! and name, so the same note keeps the same ID between two calls without anything being written.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read as _};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

pub(crate) mod away;
mod bulk;

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::fsio::{
    create_private_dir, is_atomic_temp_name, is_hidden_or_temp, is_link_meta, is_regular_file,
    lock, log_cause, millis, open_regular, read_capped, read_prefix, rename_no_replace,
    storage_log, storage_log_io, take_lock_with, try_set_aside, utf8_prefix, write_atomic,
    write_atomic_versioned, HeldLock, StorageCode,
};
use crate::images::{without_images, IMAGES_DIR};
use crate::naming::{
    cut_name, is_reserved_on_windows, is_title_control, without_invisible, FORBIDDEN_CHARS, JOINERS,
};
use crate::watch::{stat_version, state_of, Watch};
use zeroize::Zeroizing;

pub const GENERAL_KEY: &str = "general";
const META_FILE: &str = "folder.json";
pub const TRASH_DIR: &str = ".trash";
/// Folder names before Hangar's English localization; [`NotesStore::migrate_legacy_layout`]
/// moves them, as Hangar does on every start.
const LEGACY_GENERAL_KEY: &str = "allgemein";
const LEGACY_TRASH_DIR: &str = ".papierkorb";
const META_VERSION: u32 = 1;
pub const MAX_NOTE_BYTES: usize = 1024 * 1024;
const MAX_META_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_TITLE_CHARS: usize = 200;
/// Short enough that even deep profile paths on Windows stay below 260 characters.
const MAX_STEM_CHARS: usize = 80;
/// A stem's longest form in UTF-8 bytes, as Hangar limits it: with ` (n).md` and the trash's
/// `<millis>-` in front a name stays within the 255 bytes Linux, macOS and Hangar allow.
const MAX_STEM_BYTES: usize = 200;
const FALLBACK_STEM: &str = "Note";
const TRASH_META_FILE: &str = "trash.json";
const TRASH_META_VERSION: u32 = 1;
/// The scope lock of contract "notes-shared 1" (ADR 0005): held by Hangar and Hangar Note around
/// every read-modify-write of the scope's `folder.json` and `.trash/trash.json`. Never a note.
pub const SCOPE_LOCK_FILE: &str = ".lock";
/// How long a write waits for the scope lock before it gives up with the storage code `io`.
pub const SCOPE_LOCK_WAIT: Duration = Duration::from_secs(2);
/// The pause between two tries while the other program holds the lock.
const SCOPE_LOCK_RETRY: Duration = Duration::from_millis(10);
/// At most this many hits per search; title hits first, then the newest notes.
pub const MAX_SEARCH_RESULTS: usize = 50;
pub const MAX_QUERY_CHARS: usize = 200;
/// A search reads at most this many note files, so a huge notes folder cannot stall it.
const MAX_SEARCH_FILES: usize = 5000;
/// A search reads at most this many bytes of note content in total.
const MAX_SEARCH_BYTES: usize = 64 * 1024 * 1024;
/// At most this many notes in one scope's `folder.json` (and records in its `trash.json`): files
/// beyond it are not adopted and a new note is refused with `too-large`. Matches the watcher's
/// budget (`watch::MAX_WATCHED_FILES`), and keeps a rewritten index well below
/// [`MAX_META_BYTES`] for ordinary titles (security review N2).
pub const MAX_SCOPE_NOTES: usize = 5000;
/// At most this many scope folders are listed, searched and watched; the rest are left out
/// (security review H1). General always counts; the others are the first by name among the
/// [`MAX_DIR_ENTRIES`] entries the listing looked at, which are taken in the order the file system
/// returns them, so the same ones only while the root folder does not change.
pub const MAX_SCOPES: usize = 1000;
/// At most this many entries of one folder listing are looked at before sorting, so a folder
/// flooded with files cannot make a listing unbounded (security review H1).
pub const MAX_DIR_ENTRIES: usize = 4 * MAX_SCOPE_NOTES;
/// Characters of context before a hit in the excerpt.
const EXCERPT_CONTEXT: usize = 60;
const EXCERPT_MAX_CHARS: usize = 160;

/// A scope: `{ "path": "C:\\..." }` or `{ "path": null }` for the General area.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NoteFolder {
    #[serde(default)]
    pub path: Option<PathBuf>,
}

impl NoteFolder {
    pub fn general() -> Self {
        Self { path: None }
    }

    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            path: Some(path.into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInfo {
    pub folder_key: String,
    /// `null` for the General area.
    pub path: Option<PathBuf>,
    /// The last segment of `path` (the project folder's name), or the whole path where it has
    /// none (a drive root); `null` for the General area, whose name the window translates.
    pub name: Option<String>,
    pub note_count: usize,
    /// How many notes are archived (ADR 0032): they are not in `note_count`.
    pub archived_count: usize,
    /// Unix time in milliseconds of the newest note; `null` without notes.
    pub updated_at: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteInfo {
    pub id: String,
    pub title: String,
    /// Unix time in milliseconds (modification time of the file).
    pub updated_at: Option<u64>,
    pub order: u32,
}

/// An active note's file, by [`NotesStore::note_files`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteFile {
    /// The folder key, as in [`FolderInfo`].
    pub scope: String,
    pub id: String,
    /// The file name inside the scope folder, as the index names it.
    pub file: String,
}

/// A listed note as [`NotesStore::note_titles`] and [`NotesStore::scan_texts`] see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedNote {
    /// The folder key, as in [`FolderInfo`].
    pub scope: String,
    /// The scope's working folder, `None` for the General area.
    pub path: Option<PathBuf>,
    pub id: String,
    pub title: String,
    pub updated_at: Option<u64>,
}

/// What reading one note's file within a scan's byte budget gave ([`NotesStore::scan_stamped`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanRead {
    Text(String),
    /// The file, as it is now, can never be read as a note: larger than [`MAX_NOTE_BYTES`] or not
    /// UTF-8. Only a change of the file can make it readable, so a caller may remember this per
    /// file state and not read it again.
    Unreadable,
    /// Not read this time, and worth another try: an I/O error (another program holds the file,
    /// it went away meanwhile), the file changed while it was read, or it does not fit the bytes
    /// left of the scan's budget.
    Skipped,
}

/// A scope with its listed notes, read only.
struct ListedScope {
    key: String,
    dir: PathBuf,
    path: Option<PathBuf>,
    notes: Vec<NoteEntry>,
}

/// A hit of [`NotesStore::search`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub folder_key: String,
    /// The scope's working folder, `null` for the General area.
    pub path: Option<PathBuf>,
    pub id: String,
    pub title: String,
    /// Text around the first hit in the content (whitespace collapsed), or the start of the
    /// content when only the title matches.
    pub excerpt: String,
    pub updated_at: Option<u64>,
    /// Found only in the text of one of its images (ADR 0051), which `excerpt` then shows.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub from_image: bool,
}

/// Where a search gets the text of an image from (ADR 0051).
pub type ImageTexts = Arc<crate::image_text::ImageTextStore>;

/// A deleted note in the scope's trash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashInfo {
    pub id: String,
    pub title: String,
    /// Unix time in milliseconds of the deletion.
    pub deleted_at: Option<u64>,
}

/// `trash.json` as written back. Fields Hangar Note does not know are kept in `extra` and written
/// after the known ones (amendment 3: tolerant parsing, nothing lost on a rewrite).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct TrashMeta {
    version: u32,
    items: Vec<TrashEntry>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

/// The top of `trash.json` as read: the items stay raw until each one is checked on its own, so
/// one bad item does not make the whole file unreadable.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrashHead {
    version: u32,
    items: Vec<Value>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrashEntry {
    id: String,
    title: String,
    /// File name inside `.trash/`.
    file: String,
    deleted_at: Option<u64>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FolderMeta {
    version: u32,
    path: Option<PathBuf>,
    notes: Vec<NoteEntry>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl FolderMeta {
    fn empty(path: Option<PathBuf>) -> Self {
        Self {
            version: META_VERSION,
            path,
            notes: Vec::new(),
            extra: Map::new(),
        }
    }
}

/// The top of `folder.json` as read; see [`TrashHead`].
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FolderHead {
    version: u32,
    #[serde(default)]
    path: Option<PathBuf>,
    notes: Vec<Value>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NoteEntry {
    id: String,
    title: String,
    /// Only the file name, without folder.
    file: String,
    order: u32,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl NoteEntry {
    fn new(id: String, title: String, file: String, order: u32) -> Self {
        Self {
            id,
            title,
            file,
            order,
            extra: Map::new(),
        }
    }
}

/// What reading `folder.json` found.
#[derive(Debug)]
enum MetaRead {
    /// No file: a new scope, or one Hangar has not indexed yet. Written on the next save.
    Absent,
    /// A file that is JSON but cannot be used (unknown version or shape), or that cannot be read
    /// (too large, a link, unreadable). Never rewritten, never set aside. `path` is the working
    /// folder if the JSON at least names one.
    Broken {
        path: Option<PathBuf>,
    },
    /// A file that is not JSON at all. Under the scope lock of a writable store it is set aside as
    /// `folder.json.broken-<millis>` ([`try_set_aside`]) and the scope starts a new index from its
    /// files; until then, and read only, it counts as [`MetaRead::Broken`].
    NotJson,
    Read(FolderMeta),
}

/// `trash.json` as read, with what a rewrite must keep.
#[derive(Debug, Clone, Default)]
struct TrashIndex {
    items: Vec<TrashEntry>,
    extra: Map<String, Value>,
    /// The file exists but cannot be used: it is never rewritten.
    broken: bool,
    /// The file is not JSON at all (so also `broken`): set aside under the scope lock while the
    /// store may write ([`NotesStore::read_trash_locked`]).
    not_json: bool,
}

/// What the frontend receives for [`NotesError::ReadOnly`], so it can show its quiet hint.
pub const READ_ONLY_CODE: &str = "read-only";

#[derive(Debug, thiserror::Error)]
pub enum NotesError {
    #[error("Invalid title: {0}")]
    InvalidTitle(&'static str),
    #[error("Invalid note ID: expected a UUID")]
    InvalidId,
    #[error("Note not found")]
    UnknownNote,
    #[error("Invalid folder: {0}")]
    InvalidFolder(&'static str),
    #[error("Note too large: {size} bytes, at most {max} allowed")]
    TooLarge { size: usize, max: usize },
    #[error("The note file is not UTF-8 text")]
    NotText,
    #[error("Invalid search: {0}")]
    InvalidQuery(&'static str),
    /// Another Hangar Note holds the writer lock, or the folder cannot be locked (`access.rs`).
    #[error("{READ_ONLY_CODE}")]
    ReadOnly,
    /// The file is no longer at the version the editor read (another program changed it).
    #[error("The note changed on disk since it was read")]
    Changed,
    /// The scope holds [`MAX_SCOPE_NOTES`] notes already, or its index would grow larger than
    /// the store reads back; nothing was written. Reaches the window as `too-large`.
    #[error("The scope index is full: {0}")]
    IndexFull(&'static str),
    /// Shown and logged as scope key, kind of file and cause only (security review B3): the file
    /// name of a note is its title.
    #[error("{}", crate::fsio::storage_log_io(path, source))]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl NotesError {
    /// The fixed code a storage failure reaches the window with (ADR 0002, "Errors for people"):
    /// never the OS text or the path, which only the log gets. `None` for the errors that are not
    /// about storage (titles, IDs, queries; read only has a code of its own).
    pub fn storage_code(&self) -> Option<StorageCode> {
        match self {
            Self::Io { source, .. } => Some(StorageCode::of(source)),
            Self::TooLarge { .. } | Self::IndexFull(_) => Some(StorageCode::TooLarge),
            Self::UnknownNote => Some(StorageCode::NotFound),
            _ => None,
        }
    }

    /// The fixed code of every variant (security review B4); the text goes to the log only.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidTitle(_) => INVALID_TITLE_CODE,
            Self::InvalidId => INVALID_ID_CODE,
            Self::InvalidFolder(_) | Self::InvalidQuery(_) | Self::NotText => INVALID_CODE,
            Self::ReadOnly => READ_ONLY_CODE,
            Self::Changed => CHANGED_CODE,
            Self::UnknownNote | Self::TooLarge { .. } | Self::IndexFull(_) | Self::Io { .. } => {
                self.storage_code()
                    .map_or(INVALID_CODE, StorageCode::as_str)
            }
        }
    }
}

pub const INVALID_TITLE_CODE: &str = "invalid-title";
pub const INVALID_ID_CODE: &str = "invalid-id";
/// A folder, a query or a file that is not text: nothing the person can fix by retrying.
pub const INVALID_CODE: &str = "invalid";
pub const CHANGED_CODE: &str = "changed";

impl Serialize for NotesError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// The version of a note as an editor holds it (security review B8, contract "notes-shared 1"
/// amendment 3): the SHA-256 of the file's bytes in lowercase hex, opaque to the window. Unlike
/// modification time and length it sees every change of the content, also one of the same length
/// within the same clock tick, and a rename or a copy that keeps the bytes keeps it.
pub fn content_version(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> NotesError + '_ {
    move |source| NotesError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Path in comparison form: separators unified, `.` and doubled separators removed, no
/// trailing separator, `\\?\C:\` like `C:\`. On Windows also lowercased, because NTFS is
/// case-insensitive by default and dialogs, shells and user input spell the same folder
/// differently. `..` stays as is (no resolving without the file system, symbolic links would make
/// it wrong), and nothing is canonicalized either, because the folder may be missing or sit on a
/// slow network drive. Identical to Hangar's: the scope key depends on it.
pub fn normalize_path(path: &Path) -> String {
    let windows = cfg!(windows);
    let separator = if windows { "\\" } else { "/" };
    let mut prefix = String::new();
    let mut rooted = false;
    let mut parts: Vec<String> = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(p) => {
                prefix = match p.kind() {
                    Prefix::Disk(d) | Prefix::VerbatimDisk(d) => format!("{}:", char::from(d)),
                    Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => format!(
                        "\\\\{}\\{}",
                        server.to_string_lossy(),
                        share.to_string_lossy()
                    ),
                    _ => p.as_os_str().to_string_lossy().into_owned(),
                }
            }
            Component::RootDir => rooted = true,
            Component::CurDir => {}
            Component::ParentDir => parts.push("..".into()),
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
        }
    }
    let mut text = prefix;
    if rooted {
        text.push_str(separator);
    }
    text.push_str(&parts.join(separator));
    if windows {
        text.to_lowercase()
    } else {
        text
    }
}

/// Folder key: `general` or 32 hex digits (128 bits) from SHA-256 of the normalized path.
/// Stable across versions and machines, without path parts in the folder name.
pub fn folder_key(folder: &NoteFolder) -> Result<String, NotesError> {
    let Some(path) = &folder.path else {
        return Ok(GENERAL_KEY.to_owned());
    };
    if path.as_os_str().is_empty() || !path.is_absolute() {
        return Err(NotesError::InvalidFolder("path must be absolute"));
    }
    let digest = Sha256::digest(normalize_path(path).as_bytes());
    Ok(digest.iter().take(16).map(|b| format!("{b:02x}")).collect())
}

pub fn is_folder_key(name: &str) -> bool {
    name == GENERAL_KEY || (name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The scope folder names under `root` for listing, searching and watching: General first if
/// present, then the other keys sorted, at most [`MAX_SCOPES`] in all, from at most
/// [`MAX_DIR_ENTRIES`] entries of the listing (security review H1). Names only; callers still
/// check that each one is a plain folder.
pub fn scope_keys(root: &Path) -> io::Result<Vec<String>> {
    scope_keys_capped(root, MAX_DIR_ENTRIES, MAX_SCOPES)
}

fn scope_keys_capped(
    root: &Path,
    max_entries: usize,
    max_scopes: usize,
) -> io::Result<Vec<String>> {
    let mut keys: Vec<String> = fs::read_dir(root)?
        .take(max_entries)
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|key| key != GENERAL_KEY && is_folder_key(key))
        .collect();
    keys.sort();
    // Looked up by name, so a flooded listing never pushes the General area out.
    if fs::symlink_metadata(root.join(GENERAL_KEY)).is_ok() {
        keys.insert(0, GENERAL_KEY.to_owned());
    }
    keys.truncate(max_scopes);
    Ok(keys)
}

/// Check and clean up a display title: invisible characters (`naming::without_invisible`, the
/// direction marks among them, while emoji sequences and Persian or Indic spelling keep their
/// joiners) and outer white space are dropped, as typed or pasted titles carry them by accident
/// and they could reorder or hide what the list shows (security review L2). A control character
/// inside, the line and paragraph separators among them (`naming::is_title_control`), refuses it.
/// Titles of files already on disk go through here as well, so such a file is still listed, under
/// its visible name.
pub fn validate_title(title: &str) -> Result<String, NotesError> {
    let visible = without_invisible(title);
    let title = visible.trim();
    if title.is_empty() {
        return Err(NotesError::InvalidTitle("must not be empty"));
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(NotesError::InvalidTitle("too long"));
    }
    if title.chars().any(is_title_control) {
        return Err(NotesError::InvalidTitle("contains control characters"));
    }
    Ok(title.to_owned())
}

/// File name (without `.md`) from a title, safe on all platforms by the shared naming rule
/// (`naming.rs`): no path parts, forbidden or invisible characters, no dot or space at the end
/// (Windows strips them), no dot at the start (hidden, and `.trash` stays unambiguous), no
/// reserved device names, limited length in characters and in bytes, with emoji of several
/// characters left whole ([`cut_name`]). Sanitized rather than refused: the title stays as
/// given, only its file name differs.
pub fn file_stem(title: &str) -> String {
    let cleaned: String = without_invisible(title)
        .chars()
        .map(|c| {
            if is_title_control(c) || FORBIDDEN_CHARS.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cut_name(&cleaned, MAX_STEM_CHARS, MAX_STEM_BYTES);
    // A joiner the length limit cut off from its second character would end the name unseen.
    let mut stem = cleaned
        .trim_start()
        .trim_end_matches(|c: char| c == '.' || c == ' ' || JOINERS.contains(&c))
        .to_owned();
    if stem.starts_with('.') {
        stem.insert(0, '_');
    }
    if stem.is_empty() {
        return FALLBACK_STEM.to_owned();
    }
    if is_reserved_on_windows(&stem) {
        stem.insert(0, '_');
    }
    stem
}

/// "Note 1", "Note 2" …: the smallest free number after `base`, compared without case, so new
/// titles do not repeat (Hangar's `untitledTitle`).
pub fn untitled_title(base: &str, existing: &[String]) -> String {
    let taken: HashSet<String> = existing
        .iter()
        .map(|title| title.trim().to_lowercase())
        .collect();
    (1u32..)
        .map(|number| format!("{} {number}", base.trim()))
        .find(|title| !taken.contains(&title.to_lowercase()))
        .unwrap_or_else(|| base.to_owned())
}

/// The longest file name the store writes, in bytes: what Linux and macOS allow, and what Hangar
/// takes up from the folder (contract "notes-shared 1").
const MAX_ENTRY_NAME_BYTES: usize = 255;
/// The longest file name taken from the folder or an index, in UTF-16 units: what Windows allows.
/// Longer in bytes than the store writes on purpose. Names of up to 80 emoji were made before the
/// limit in bytes; refusing those here hid the notes, and their earlier versions went with them.
const MAX_READ_NAME_UNITS: usize = 255;

/// A plain `.md` file name: a single path component, no folder, no `..`, no root or drive, none
/// of the characters Windows refuses in a name, no control character, no leading dot (hidden and
/// temporary files, [`is_hidden_or_temp`]), at most [`MAX_READ_NAME_UNITS`] and no device name
/// Windows reserves (`CON.md`, `COM1.md`).
/// Metadata on disk (`folder.json`, `trash.json`) comes from a shared folder and is untrusted; an
/// entry naming anything else must never make the store read, rename or write outside its folder,
/// and `:` would name an NTFS alternate data stream (`x.md:hidden`) of a file instead of the file.
/// The lister adopts only names that pass this too, so an adopted file is never dropped on the
/// next read.
pub(crate) fn plain_markdown_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    let single = matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(part)), None) if part == name
    );
    let clean = !name
        .chars()
        .any(|c| c.is_control() || FORBIDDEN_CHARS.contains(c));
    let stem = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    single
        && clean
        && name.encode_utf16().count() <= MAX_READ_NAME_UNITS
        && !is_hidden_or_temp(name)
        && !stem.is_empty()
        && !is_reserved_on_windows(stem)
        && is_markdown(name)
}

/// Whether `path` is a symbolic link, a junction or another reparse point (`symlink_metadata`
/// does not follow it, [`is_link_meta`]). Logged by path only: the notes tree never follows one,
/// so a link placed in it cannot make the store read or move files elsewhere.
fn is_link(path: &Path) -> bool {
    let link = fs::symlink_metadata(path).is_ok_and(|meta| is_link_meta(&meta));
    if link {
        log_link(path);
    }
    link
}

fn log_link(path: &Path) {
    eprintln!(
        "hangar-note: skipping a link: {}",
        storage_log(path, "a link, not a folder")
    );
}

/// Whether `dir` holds a copy of `index` set aside as `<index>.broken-*` ([`try_set_aside`]).
/// Bounded like every listing of the folder; an unreadable folder counts as holding one, so the
/// caller keeps what it would otherwise drop.
fn has_set_aside(dir: &Path, index: &str) -> bool {
    let prefix = format!("{index}.broken-");
    match fs::read_dir(dir) {
        Ok(entries) => entries
            .take(MAX_DIR_ENTRIES)
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().starts_with(&prefix)),
        Err(_) => true,
    }
}

/// A folder of the notes tree itself, not a link or junction to one.
fn is_plain_dir(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) if is_link_meta(&meta) => {
            log_link(path);
            false
        }
        Ok(meta) => meta.is_dir(),
        Err(_) => false,
    }
}

fn is_markdown(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

fn modified(path: &Path) -> Option<u64> {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(millis)
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// The ID of an adopted file (one without an entry): the same for the same scope and file name,
/// whether the store may write or not, so a note keeps its ID when Hangar hands the folder over.
/// A UUID v4 in form (version nibble 4, RFC 4122 variant), which is all Hangar checks.
fn stable_id(scope: &str, file: &str) -> String {
    let digest = Sha256::digest(format!("{scope}\n{}", file.to_lowercase()).as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    uuid::Builder::from_random_bytes(bytes)
        .into_uuid()
        .to_string()
}

/// [`stable_id`], unless an entry already holds it (a note adopted under this name was renamed
/// and a new file took the name): then the first free one of a fixed sequence, so the result
/// still depends on the folder's contents only.
fn free_stable_id(scope: &str, file: &str, taken: &HashSet<String>) -> String {
    let first = stable_id(scope, file);
    if !taken.contains(&first) {
        return first;
    }
    (1u32..)
        .map(|n| stable_id(scope, &format!("{file}\n{n}")))
        .find(|id| !taken.contains(id))
        .unwrap_or_else(new_id)
}

/// Canonical UUID (8-4-4-4-12 hex digits), upper or lower case, returned in lowercase because
/// file names on Windows and macOS ignore case.
pub fn check_id(id: &str) -> Result<String, NotesError> {
    let bytes = id.as_bytes();
    let valid = bytes.len() == 36
        && bytes.iter().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => *b == b'-',
            _ => b.is_ascii_hexdigit(),
        });
    if valid {
        Ok(id.to_ascii_lowercase())
    } else {
        Err(NotesError::InvalidId)
    }
}

/// The working folder an unusable `folder.json` still names, if it is JSON with a string `path`,
/// so the scope keeps its place in the overview. Only a hint: the caller checks that the path
/// gives the same scope key again.
fn path_hint(bytes: &[u8]) -> Option<PathBuf> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    value.get("path")?.as_str().map(PathBuf::from)
}

/// Reads a regular file of at most `max` bytes. `Ok(None)`: file missing. `Err`: reason without
/// content (larger, a link, a folder).
fn read_limited(path: &Path, max: usize) -> Result<Option<Vec<u8>>, String> {
    match read_capped(path, max) {
        Ok(Some(bytes)) => Ok(Some(bytes)),
        Ok(None) => Err(format!("larger than {max} bytes")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        // The number, not the OS text (security review B3).
        Err(error) => Err(log_cause(&error)),
    }
}

/// Whether `bytes` are JSON at all, of whatever shape. The index contract of "notes-shared 1"
/// tells the two apart: valid JSON of an unknown version or shape may be a newer Hangar's and is
/// left byte for byte; anything else (cut off, binary, empty, not UTF-8) is set aside.
fn is_json(bytes: &[u8]) -> bool {
    serde_json::from_slice::<serde::de::IgnoredAny>(bytes).is_ok()
}

/// Sets an index file that is not JSON aside as `<name>.broken-<millis>` in its folder, never over
/// an existing file. The caller holds the scope lock, so the other app cannot write the file in
/// between. Logs the file kind and scope, never content. `None` when the move failed; the file
/// then stays and counts as broken.
fn set_aside_logged(path: &Path) -> Option<PathBuf> {
    match try_set_aside(path) {
        Ok(moved) => {
            eprintln!("hangar-note: set aside {}", storage_log(path, "not JSON"));
            Some(moved)
        }
        Err(error) => {
            eprintln!(
                "hangar-note: not set aside, not rewriting {}",
                storage_log_io(path, &error)
            );
            None
        }
    }
}

/// How old a temporary file of an atomic write must be before a sweep removes it: far longer than
/// any write takes, so only the leftovers of a crash go.
const STALE_TEMP_AGE: Duration = Duration::from_secs(10 * 60);

/// Removes the leftovers of crashed atomic writes in `dir`: regular files (no link, no reparse
/// point, no folder) named exactly `.<name>.<pid>.<n>.tmp` ([`is_atomic_temp_name`]) and last
/// changed more than [`STALE_TEMP_AGE`] ago. Nothing else is ever removed. Looks at no more than
/// [`MAX_DIR_ENTRIES`] entries, as every listing. Returns how many went.
pub(crate) fn sweep_temps_in(dir: &Path, now: SystemTime) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.take(MAX_DIR_ENTRIES).flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !is_atomic_temp_name(&name) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() || is_link_meta(&meta) {
            continue;
        }
        let stale = meta
            .modified()
            .ok()
            .and_then(|changed| now.duration_since(changed).ok())
            .is_some_and(|age| age >= STALE_TEMP_AGE);
        if stale && fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Storage of all private notes. A lock keeps reading, changing and writing `folder.json`
/// together. Clones share the lock and the write permission.
#[derive(Debug, Clone)]
pub struct NotesStore {
    root: PathBuf,
    guard: Arc<Mutex<()>>,
    writable: Arc<AtomicBool>,
    watch: Arc<Watch>,
    lock_wait: Duration,
    /// At most this many notes per scope ([`MAX_SCOPE_NOTES`], smaller in tests).
    max_notes: usize,
    /// At most this many bytes per written index file ([`MAX_META_BYTES`], smaller in tests).
    max_index_bytes: usize,
    /// When each scope's stale temporary files were last swept ([`NotesStore::sweep_stale_temps`]).
    swept: Arc<Mutex<HashMap<String, Instant>>>,
    /// The recognized text of the images (ADR 0051), once the app has given it.
    image_texts: Arc<OnceLock<ImageTexts>>,
}

/// The held scope lock; dropping it releases the lock (and closing the handle does on a crash).
#[derive(Debug)]
struct ScopeLock {
    _lock: HeldLock,
}

/// Takes `<dir>/.lock` exclusively, trying again every [`SCOPE_LOCK_RETRY`] for at most `wait`.
/// On timeout [`io::ErrorKind::TimedOut`], which reaches the window as the storage code `io`.
fn lock_scope(dir: &Path, wait: Duration) -> io::Result<ScopeLock> {
    lock_scope_with(dir, wait, &mut || {})
}

/// [`lock_scope`] with a step run right after each successful `try_lock`, before the identity
/// check, so a test can delete or rename the lock file in that moment ([`take_lock_with`]).
fn lock_scope_with(
    dir: &Path,
    wait: Duration,
    after_lock: &mut dyn FnMut(),
) -> io::Result<ScopeLock> {
    let path = dir.join(SCOPE_LOCK_FILE);
    take_lock_with(&path, wait, SCOPE_LOCK_RETRY, after_lock).map(|held| ScopeLock { _lock: held })
}

/// How [`NotesStore::open`] treats the scope lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    /// Reading: the lock is taken only if the sync has to save, and released again.
    WhileSyncing,
    /// Writing a note's text: the lock is held from the read until the returned [`Folder`] drops.
    /// An unreadable `folder.json` does not stop it; the index is not changed.
    ForText,
    /// Changing the index: as [`Hold::ForText`], and refused while `folder.json` is unreadable,
    /// since the change could not be saved without replacing that file.
    ForIndex,
}

struct Folder {
    key: String,
    dir: PathBuf,
    meta: FolderMeta,
    /// `folder.json` exists but cannot be used ([`MetaRead::Broken`]): it is never saved over.
    index_broken: bool,
    /// At most this many entries ([`MAX_SCOPE_NOTES`], smaller in tests).
    max_notes: usize,
    /// At most this many bytes of `folder.json` ([`MAX_META_BYTES`], smaller in tests).
    max_index_bytes: usize,
    /// Held while the scope is being changed ([`Hold::ForText`], [`Hold::ForIndex`]).
    _lock: Option<ScopeLock>,
}

/// Whether there is certainly nothing at `path`. A look that fails for any other reason says
/// nothing about it.
fn surely_missing(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(error) if error.kind() == io::ErrorKind::NotFound)
}

/// Drops the records without a file of the notes about to be deleted (`going`, checked IDs), as a
/// delete or restore cut off part way leaves them: beside one of them, the new record would be the
/// second of one ID, which every reader skips. Records of other notes stay, their file may still be
/// on its way from another computer (ADR 0055).
fn drop_dead_records(trash: &Path, index: &mut TrashIndex, going: &HashSet<String>) {
    index
        .items
        .retain(|item| !going.contains(&item.id) || !surely_missing(&trash.join(&item.file)));
}

/// The error of a change that would have to rewrite an unreadable index: storage code `io`,
/// nothing written.
fn broken_index(path: &Path) -> NotesError {
    NotesError::Io {
        path: path.to_path_buf(),
        source: io::Error::new(
            io::ErrorKind::InvalidData,
            "the index cannot be read and is not rewritten",
        ),
    }
}

/// Whether a folder entry may be followed: a canonical lowercase UUID and a plain `.md` name.
/// The title is not checked here: an unusable one is replaced on reading
/// ([`normalize_entry_titles`]), so the note keeps its ID.
fn trusted_note_entry(entry: &NoteEntry) -> bool {
    plain_markdown_name(&entry.file) && check_id(&entry.id).is_ok_and(|id| id == entry.id)
}

/// The title a note entry from `folder.json` is shown with: its own one cleaned up like a typed
/// title ([`validate_title`]), else the file's stem cleaned up the same way, else
/// [`FALLBACK_STEM`], the rule for adopted files. So no direction override, control character or
/// overlong title from the shared folder reaches the list, the search or a trash record.
fn shown_title(title: &str, file: &str) -> String {
    validate_title(title).unwrap_or_else(|_| {
        let stem = Path::new(file)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        validate_title(&stem).unwrap_or_else(|_| FALLBACK_STEM.to_owned())
    })
}

/// Replaces every unusable title of `entries` (one [`validate_title`] changes or refuses) by the
/// entry's own title cleaned up, else the one its file name gives ([`IndexEntry::title_from_file`]),
/// in memory only: the file is not rewritten for this alone, a later save of the index writes the
/// cleaned titles. Logs the number changed against `path`, never a title.
fn normalize_entry_titles<T: IndexEntry>(path: &Path, entries: &mut [T]) {
    let mut changed = 0usize;
    for entry in entries.iter_mut() {
        let shown = validate_title(entry.title()).unwrap_or_else(|_| entry.title_from_file());
        if shown != entry.title() {
            *entry.title_mut() = shown;
            changed += 1;
        }
    }
    if changed > 0 {
        let cause = format!("{changed} unusable titles replaced");
        log_once(path, "titles", &cause);
    }
}

/// An entry of `folder.json` or a record of `trash.json`: what [`checked_entries`] compares to
/// find two entries for the same note, and what [`normalize_entry_titles`] cleans up.
trait IndexEntry {
    fn id(&self) -> &str;
    fn file(&self) -> &str;
    fn title(&self) -> &str;
    fn title_mut(&mut self) -> &mut String;
    /// The title the entry's file would be adopted with, for an unusable own title.
    fn title_from_file(&self) -> String;
}

impl IndexEntry for NoteEntry {
    fn id(&self) -> &str {
        &self.id
    }
    fn file(&self) -> &str {
        &self.file
    }
    fn title(&self) -> &str {
        &self.title
    }
    fn title_mut(&mut self) -> &mut String {
        &mut self.title
    }
    fn title_from_file(&self) -> String {
        shown_title("", &self.file)
    }
}

impl IndexEntry for TrashEntry {
    fn id(&self) -> &str {
        &self.id
    }
    fn file(&self) -> &str {
        &self.file
    }
    fn title(&self) -> &str {
        &self.title
    }
    fn title_mut(&mut self) -> &mut String {
        &mut self.title
    }
    fn title_from_file(&self) -> String {
        trash_title(&self.file).0
    }
}

/// Each raw entry as `T` if it parses and `trusted` accepts it, and if no earlier entry has the
/// same ID or names the same file (compared without case, as Windows and macOS do): two entries
/// for one note would give it two editors. The first entry wins. The rest are skipped, and their
/// number is logged against `path` (the index file), never their content.
fn checked_entries<T: serde::de::DeserializeOwned + IndexEntry>(
    path: &Path,
    raw: Vec<Value>,
    trusted: impl Fn(&T) -> bool,
) -> Vec<T> {
    let total = raw.len();
    let mut ids: HashSet<String> = HashSet::new();
    let mut files: HashSet<String> = HashSet::new();
    let kept: Vec<T> = raw
        .into_iter()
        .filter_map(|value| serde_json::from_value::<T>(value).ok())
        .filter(|entry| trusted(entry))
        .filter(|entry| {
            let new_id = !ids.contains(entry.id());
            let new_file = !files.contains(&entry.file().to_lowercase());
            if new_id && new_file {
                ids.insert(entry.id().to_owned());
                files.insert(entry.file().to_lowercase());
            }
            new_id && new_file
        })
        .collect();
    if kept.len() < total {
        let cause = format!(
            "{} malformed, unsafe or duplicate entries skipped",
            total - kept.len()
        );
        log_once(path, "entries", &cause);
    }
    kept
}

/// The JSON of an index file as it is written, refused when it is larger than the store reads
/// back ([`MAX_META_BYTES`]): written, it would lock the scope out of every index change from the
/// next read on (security review N2). Nothing is written then.
/// `max` is [`MAX_META_BYTES`] outside of tests.
fn index_json<T: Serialize>(path: &Path, value: &T, max: usize) -> Result<Vec<u8>, NotesError> {
    let json = serde_json::to_vec_pretty(value)
        .map_err(|e| io_error(path)(io::Error::new(io::ErrorKind::InvalidData, e)))?;
    if json.len() > max {
        eprintln!(
            "hangar-note: not written, {}",
            storage_log(
                path,
                &format!("{} bytes, larger than the read limit", json.len())
            )
        );
        return Err(NotesError::IndexFull("larger than the read limit"));
    }
    Ok(json)
}

/// Bytes kept free in an index on top of the estimates of [`entry_bytes`]: the brackets of a
/// list that was empty, and a ` (n)` suffix a free name may add to a trash file.
const INDEX_SLACK: usize = 32;

/// The bytes of `value` written pretty, as [`index_json`] writes it.
fn pretty_len<T: Serialize>(value: &T) -> usize {
    serde_json::to_vec_pretty(value).map_or(usize::MAX, |json| json.len())
}

/// An upper bound of the bytes `entry` adds to its index written pretty: the entry on its own,
/// each of its lines indented four more (it sits two levels deep), and the separator. One entry
/// is serialized, never the whole index again, so adopting n files stays linear.
fn entry_bytes<T: Serialize>(entry: &T) -> usize {
    serde_json::to_vec_pretty(entry).map_or(usize::MAX, |json| {
        let lines = json.iter().filter(|b| **b == b'\n').count() + 1;
        json.len() + 4 * lines + 2
    })
}

/// `trash.json` as written, borrowed from a [`TrashIndex`], to measure it without a copy.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TrashMetaRef<'a> {
    version: u32,
    items: &'a [TrashEntry],
    #[serde(flatten)]
    extra: &'a Map<String, Value>,
}

impl<'a> TrashMetaRef<'a> {
    fn of(index: &'a TrashIndex) -> Self {
        Self {
            version: TRASH_META_VERSION,
            items: &index.items,
            extra: &index.extra,
        }
    }
}

/// Logs a finding about an index file ([`storage_log`]: kind of file, scope key and `cause`,
/// never a title or path) once per index file, `kind` of finding and process: the index is read
/// on every list, and the same finding would otherwise fill the log every second. Returns
/// whether it logged.
fn log_once(index: &Path, kind: &'static str, cause: &str) -> bool {
    static LOGGED: Mutex<Option<HashSet<(PathBuf, &'static str)>>> = Mutex::new(None);
    let mut logged = lock(&LOGGED);
    let first = logged
        .get_or_insert_with(HashSet::new)
        .insert((index.to_path_buf(), kind));
    if first {
        eprintln!("hangar-note: {}", storage_log(index, cause));
    }
    first
}

/// Logs that an index is full and `left_out` files were not adopted into it, once ([`log_once`]).
fn log_index_full(index: &Path, left_out: usize) {
    let cause = format!("full, {left_out} note files not adopted");
    log_once(index, "full", &cause);
}

/// Whether a directory entry is a note file the lister may adopt: a regular file (no link, no
/// reparse point) under a name an entry may carry, so hidden and temporary files of either app
/// never show up as notes.
fn is_note_file(entry: &fs::DirEntry, name: &str) -> bool {
    plain_markdown_name(name)
        && entry
            .metadata()
            .is_ok_and(|meta| meta.is_file() && !is_link_meta(&meta))
}

impl Folder {
    fn entry(&self, id: &str) -> Result<&NoteEntry, NotesError> {
        let id = check_id(id)?;
        self.meta
            .notes
            .iter()
            .find(|n| n.id == id)
            .ok_or(NotesError::UnknownNote)
    }

    fn file(&self, entry: &NoteEntry) -> PathBuf {
        self.dir.join(&entry.file)
    }

    /// Free file name for `title`; `except` is the note's own name when renaming.
    fn free_file_name(&self, title: &str, except: Option<&str>) -> String {
        let stem = file_stem(title);
        let taken: HashSet<String> = self
            .meta
            .notes
            .iter()
            .map(|n| n.file.to_lowercase())
            .filter(|f| except.is_none_or(|e| e.to_lowercase() != *f))
            .collect();
        let is_free = |name: &str| {
            let lower = name.to_lowercase();
            if except.is_some_and(|e| e.to_lowercase() == lower) {
                return true;
            }
            !taken.contains(&lower) && !present(&self.dir.join(name))
        };
        let mut candidate = format!("{stem}.md");
        let mut n = 2;
        while !is_free(&candidate) {
            candidate = format!("{stem} ({n}).md");
            n += 1;
        }
        candidate
    }

    fn next_order(&self) -> u32 {
        self.meta
            .notes
            .iter()
            .map(|n| n.order.saturating_add(1))
            .max()
            .unwrap_or(0)
    }

    /// Refuses a new entry once the scope holds [`MAX_SCOPE_NOTES`] (`too-large`).
    fn check_room(&self) -> Result<(), NotesError> {
        if self.meta.notes.len() >= self.max_notes {
            return Err(NotesError::IndexFull("too many notes"));
        }
        Ok(())
    }

    fn save(&self) -> Result<(), NotesError> {
        let path = self.dir.join(META_FILE);
        if self.index_broken {
            return Err(broken_index(&path));
        }
        let json = index_json(&path, &self.meta, self.max_index_bytes)?;
        write_atomic(&path, &json).map_err(io_error(&path))
    }

    /// Sync with the folder: missing files are dropped, foreign `.md` files are added under their
    /// [`stable_id`], read only or not, until the scope holds [`MAX_SCOPE_NOTES`] or its index
    /// would grow too large to write. The files left out are the last by name among the
    /// [`MAX_DIR_ENTRIES`] entries looked at (taken in the file system's order before sorting, so
    /// stable only while the folder holds fewer, or does not change), logged once by number.
    fn sync(&mut self) -> Result<bool, NotesError> {
        let before = self.meta.notes.len();
        let dir = self.dir.clone();
        self.meta
            .notes
            .retain(|n| is_regular_file(&dir.join(&n.file)));
        let mut changed = self.meta.notes.len() != before;
        let known: HashSet<String> = self
            .meta
            .notes
            .iter()
            .map(|n| n.file.to_lowercase())
            .collect();
        let mut found: Vec<String> = Vec::new();
        let listing = fs::read_dir(&self.dir).map_err(io_error(&self.dir))?;
        for entry in listing.take(MAX_DIR_ENTRIES) {
            let Ok(entry) = entry else { continue };
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if !known.contains(&name.to_lowercase()) && is_note_file(&entry, &name) {
                found.push(name);
            }
        }
        found.sort();
        let room = self.max_notes.saturating_sub(self.meta.notes.len());
        if found.len() > room {
            log_index_full(&self.dir.join(META_FILE), found.len() - room);
            found.truncate(room);
        }
        if found.is_empty() {
            return Ok(changed);
        }
        // The byte budget (review of N2): adopted only while the index written back stays below
        // its limit, so the save that follows a read never fails for size, and deleting a note
        // can always shrink the scope again.
        let mut bytes = pretty_len(&self.meta);
        let mut ids: HashSet<String> = self.meta.notes.iter().map(|n| n.id.clone()).collect();
        let mut order = self.next_order();
        let total = found.len();
        for (adopted, name) in found.into_iter().enumerate() {
            let title = shown_title("", &name);
            let id = free_stable_id(&self.key, &name, &ids);
            let entry = NoteEntry::new(id, title, name, order);
            let size = entry_bytes(&entry);
            if bytes.saturating_add(size).saturating_add(INDEX_SLACK) > self.max_index_bytes {
                log_index_full(&self.dir.join(META_FILE), total - adopted);
                break;
            }
            bytes += size;
            ids.insert(entry.id.clone());
            self.meta.notes.push(entry);
            order = order.saturating_add(1);
            changed = true;
        }
        Ok(changed)
    }
}

/// The name a scope is shown with: the last segment of its working folder, or the whole path
/// where it has none (`C:\`, `/`).
pub fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Creates an empty file in `dir` under the name `pick` returns, never over a file that is
/// already there: a name found free can be taken by Hangar before the file is made, and an atomic
/// write would replace that note. On [`io::ErrorKind::AlreadyExists`] `pick` runs again.
fn create_free_file(dir: &Path, pick: impl FnMut() -> String) -> io::Result<String> {
    create_free_file_with(dir, pick, |file| file.sync_all())
}

/// [`create_free_file`] that hands the new file to `fill` before it returns (the import writes
/// the note's text into it, ADR 0029). When `fill` fails, the file made for it is removed again:
/// no entry names it yet, so nobody else wrote into it.
fn create_free_file_with(
    dir: &Path,
    mut pick: impl FnMut() -> String,
    mut fill: impl FnMut(&mut fs::File) -> io::Result<()>,
) -> io::Result<String> {
    let mut last = None;
    for _ in 0..MAX_MOVE_ATTEMPTS {
        let name = pick();
        check_new_name(&name)?;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let path = dir.join(&name);
        match options.open(&path) {
            Ok(mut file) => {
                if let Err(error) = fill(&mut file) {
                    drop(file);
                    let _ = fs::remove_file(&path);
                    return Err(error);
                }
                return Ok(name);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last = Some(error),
            Err(error) => return Err(error),
        }
    }
    Err(last.unwrap_or_else(|| io::ErrorKind::AlreadyExists.into()))
}

fn log_migration_error(path: &Path, error: &io::Error) {
    eprintln!(
        "hangar-note: notes not moved to the new folder names: {}",
        storage_log_io(path, error)
    );
}

/// How often a move looks for another free name after the one it found was taken in between.
const MAX_MOVE_ATTEMPTS: usize = 16;

/// Moves `from` into `dir` under the name `pick` returns, never over a file that is already there
/// (security review L3): a name found free can be taken before the rename, by Hangar or another
/// program, and `fs::rename` would replace that file. On [`io::ErrorKind::AlreadyExists`] `pick`
/// is asked again (it sees the new file), at most [`MAX_MOVE_ATTEMPTS`] times. For a note file: a
/// name [`check_new_name`] refuses moves nothing.
fn move_to_free_name(
    from: &Path,
    dir: &Path,
    mut pick: impl FnMut() -> String,
) -> io::Result<String> {
    move_any_to_free_name(from, dir, || {
        let name = pick();
        check_new_name(&name)?;
        Ok(name)
    })
}

/// A note file is written only under a name every reader takes up again, this app and Hangar: any
/// other would hide the note, and its marks and earlier versions would go as those of a note that
/// is gone.
fn check_new_name(name: &str) -> io::Result<()> {
    if plain_markdown_name(name) && name.len() <= MAX_ENTRY_NAME_BYTES {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a note file name",
        ))
    }
}

/// [`move_to_free_name`] for any file, whatever its name (the old layout's migration).
fn move_any_to_free_name(
    from: &Path,
    dir: &Path,
    mut pick: impl FnMut() -> io::Result<String>,
) -> io::Result<String> {
    for _ in 0..MAX_MOVE_ATTEMPTS {
        let name = pick()?;
        match rename_no_replace(from, &dir.join(&name)) {
            Ok(()) => return Ok(name),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free file name",
    ))
}

/// The name a note's file gets in the trash: `<millis>-<file>`, its stem cut where the name would
/// grow beyond [`MAX_ENTRY_NAME_BYTES`] with a ` (nn)` that [`free_name`] may add.
fn trash_file_name(stamp: u64, file: &str) -> String {
    let prefix = format!("{stamp}-");
    let path = Path::new(file);
    let stem = path
        .file_stem()
        .map_or_else(|| file.to_owned(), |s| s.to_string_lossy().into_owned());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let room = MAX_ENTRY_NAME_BYTES.saturating_sub(prefix.len() + ext.len() + 8);
    let cut = cut_name(&stem, usize::MAX, room);
    if cut.len() == stem.len() {
        return format!("{prefix}{file}");
    }
    format!("{prefix}{}{ext}", cut.trim_end_matches(['.', ' ']))
}

/// `name` in `dir` if free, otherwise `stem (2).ext`, `stem (3).ext` and so on; the stem is cut
/// where the number would make the name too long.
fn free_name(dir: &Path, name: &str) -> String {
    if !present(&dir.join(name)) {
        return name.to_owned();
    }
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map_or_else(|| name.to_owned(), |s| s.to_string_lossy().into_owned());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    // Room for a ` (9999)`.
    let room = MAX_ENTRY_NAME_BYTES.saturating_sub(ext.len() + 7);
    let stem = cut_name(&stem, usize::MAX, room);
    (2u32..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|candidate| !present(&dir.join(candidate)))
        .unwrap_or_else(|| name.to_owned())
}

/// Moves the entries of `old` into the existing folder `new` without overwriting anything.
/// Subfolders are merged the same way. Returns the moved files as (old name, new name). Names
/// that are not valid UTF-8 and the names in `skip` stay in `old`.
fn merge_dir(old: &Path, new: &Path, skip: &[&str]) -> io::Result<Vec<(String, String)>> {
    let mut names: Vec<String> = fs::read_dir(old)?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !skip.contains(&n.as_str()))
        .collect();
    names.sort();
    let mut moved = Vec::new();
    for name in names {
        let from = old.join(&name);
        // Without following links: a link stays where it is, its target is never touched.
        let meta = fs::symlink_metadata(&from)?;
        if is_link_meta(&meta) {
            log_link(&from);
            continue;
        }
        if meta.is_dir() {
            move_dir(&from, &new.join(&name))?;
            continue;
        }
        let target = move_any_to_free_name(&from, new, || Ok(free_name(new, &name)))?;
        moved.push((name, target));
    }
    Ok(moved)
}

/// Whether `old` may be moved to `new` at all: `old` is a plain folder and `new` is not a link.
/// A link on either side is skipped (and logged), so the migration never follows one.
fn movable(old: &Path, new: &Path) -> bool {
    is_plain_dir(old) && !is_link(new)
}

/// Whether `path` exists, without following a link.
fn present(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Renames `old` to `new`, or merges it into `new` if that already exists. Missing `old` is not
/// an error. `old` is removed only once it is empty; `remove_dir` never deletes contents.
fn move_dir(old: &Path, new: &Path) -> io::Result<()> {
    if !movable(old, new) {
        return Ok(());
    }
    if !present(new) {
        return fs::rename(old, new);
    }
    merge_dir(old, new, &[])?;
    let _ = fs::remove_dir(old);
    Ok(())
}

/// Like [`move_dir`], but on a merge the entries of the old `folder.json` move along, so the
/// moved notes keep their IDs, titles and relative order. An unreadable old `folder.json`, or an
/// unreadable one in `new`, stays untouched; the moved `.md` files are then adopted with a new ID
/// on the next sync, as for files added from outside.
///
/// A merge reads and rewrites the new `folder.json`, so it runs under the scope lock of `new`
/// (contract "notes-shared 1"), taken by `lock` before anything moves and held until the old
/// index is gone. When the lock cannot be had, its error is returned and nothing is changed; the
/// next start tries again.
fn migrate_general(
    old: &Path,
    new: &Path,
    lock: impl FnOnce(&Path) -> io::Result<ScopeLock>,
) -> io::Result<()> {
    if !movable(old, new) {
        return Ok(());
    }
    if !present(new) {
        return fs::rename(old, new);
    }
    let _held = lock(new)?;
    let moved = merge_dir(old, new, &[META_FILE])?;
    let old_meta_path = old.join(META_FILE);
    let new_meta_path = new.join(META_FILE);
    let old_meta = match NotesStore::read_meta(old) {
        MetaRead::Read(meta) => Some(meta),
        MetaRead::Absent | MetaRead::Broken { .. } | MetaRead::NotJson => None,
    };
    let new_meta = match NotesStore::read_meta(new) {
        MetaRead::Read(meta) => Some(meta),
        MetaRead::Absent => Some(FolderMeta::empty(None)),
        MetaRead::Broken { .. } | MetaRead::NotJson => None,
    };
    if let (Some(mut old_meta), Some(mut meta)) = (old_meta, new_meta) {
        let mut ids: HashSet<String> = meta.notes.iter().map(|n| n.id.clone()).collect();
        let mut order = meta
            .notes
            .iter()
            .map(|n| n.order.saturating_add(1))
            .max()
            .unwrap_or(0);
        old_meta.notes.sort_by_key(|n| n.order);
        for entry in old_meta.notes {
            let Some((_, file)) = moved.iter().find(|(from, _)| *from == entry.file) else {
                continue;
            };
            let id = if ids.insert(entry.id.clone()) {
                entry.id
            } else {
                let id = new_id();
                ids.insert(id.clone());
                id
            };
            meta.notes.push(NoteEntry {
                id,
                file: file.clone(),
                order,
                ..entry
            });
            order = order.saturating_add(1);
        }
        // Too large to read back: not written; the moved files are adopted on the next sync.
        let json = index_json(&new_meta_path, &meta, MAX_META_BYTES)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        write_atomic(&new_meta_path, &json)?;
        // Everything it described is now in the new folder.json.
        fs::remove_file(&old_meta_path)?;
    }
    let _ = fs::remove_dir(old);
    Ok(())
}

/// Search text: trimmed, not longer than [`MAX_QUERY_CHARS`], no control characters. `None` for
/// an empty query, which finds nothing.
pub fn validate_query(query: &str) -> Result<Option<String>, NotesError> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(None);
    }
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(NotesError::InvalidQuery("too long"));
    }
    if query.chars().any(char::is_control) {
        return Err(NotesError::InvalidQuery("contains control characters"));
    }
    Ok(Some(query.to_lowercase()))
}

/// Byte offset in `text` of the character at which `lower_pos` (an offset in
/// `text.to_lowercase()`) starts. Lowercasing can change byte lengths, so offsets differ.
fn original_offset(text: &str, lower_pos: usize) -> usize {
    let mut lowered = 0;
    for (index, c) in text.char_indices() {
        if lowered >= lower_pos {
            return index;
        }
        lowered += c.to_lowercase().map(char::len_utf8).sum::<usize>();
    }
    text.len()
}

/// Reads the note `file` for a scan (search, open tasks, backlinks) that may still read `budget`
/// bytes, and takes what it read off the budget. A file whose length is above [`MAX_NOTE_BYTES`]
/// is answered from the opened file's length without reading a byte of it; one that does not fit
/// the budget left is not read either, so a later smaller note still can be.
///
/// With a `stamp` (the file's [`state_of`] the caller keeps the answer under), the opened file
/// must still be in that state, before and after the read; otherwise it is skipped. A file
/// swapped or rewritten after the caller took the stamp would else leave the answer for a
/// foreign content (links, or "unreadable") under a state it never had (security review H1).
fn read_within(file: &Path, stamp: Option<&str>, budget: &mut usize) -> ScanRead {
    let Ok(handle) = open_regular(file) else {
        return ScanRead::Skipped;
    };
    let in_stamp = |meta: &fs::Metadata| stamp.is_none_or(|stamp| stat_version(meta) == stamp);
    let Ok(meta) = handle.metadata() else {
        return ScanRead::Skipped;
    };
    if !in_stamp(&meta) {
        return ScanRead::Skipped;
    }
    let read = read_counted(&handle, meta.len(), budget);
    // Written to while it was read, at the same length: what was read may mix two contents.
    if stamp.is_some()
        && read != ScanRead::Skipped
        && !handle.metadata().is_ok_and(|meta| in_stamp(&meta))
    {
        return ScanRead::Skipped;
    }
    read
}

/// [`read_within`] once the file is open: `len` is its length when opened, `source` its content.
/// Every byte read counts against `budget`, also those of a file that turned out larger than it
/// was (it grew meanwhile), so no file read up to its cap is ever free.
fn read_counted(source: impl io::Read, len: u64, budget: &mut usize) -> ScanRead {
    if len > MAX_NOTE_BYTES as u64 {
        return ScanRead::Unreadable;
    }
    let cap = MAX_NOTE_BYTES.min(*budget);
    if len > cap as u64 {
        return ScanRead::Skipped;
    }
    let mut bytes = Vec::new();
    let read = source
        .take(u64::try_from(cap).unwrap_or(u64::MAX).saturating_add(1))
        .read_to_end(&mut bytes);
    *budget = budget.saturating_sub(bytes.len());
    // A file longer or shorter than its length said changed while it was read: what was read
    // belongs to no state the caller saw, so it is tried again rather than taken as "too large"
    // or as a text for good.
    if read.is_err() || bytes.len() as u64 != len {
        return ScanRead::Skipped;
    }
    match String::from_utf8(bytes) {
        Ok(text) => ScanRead::Text(text),
        Err(_) => ScanRead::Unreadable,
    }
}

/// The characters of `text` as an excerpt shows them: runs of whitespace as one space, none at
/// either end, and no control character (ESC, line and paragraph separators). Lazy, so a long text
/// is never copied whole.
fn excerpt_chars(text: &str) -> impl Iterator<Item = char> + '_ {
    text.split_whitespace()
        .enumerate()
        .flat_map(|(index, word)| (index > 0).then_some(' ').into_iter().chain(word.chars()))
        .filter(|c| *c == ' ' || !is_title_control(*c))
}

/// Up to [`EXCERPT_MAX_CHARS`] characters around the first match of `query_lower` in `content`,
/// whitespace collapsed, without control or invisible characters (`naming::without_invisible`
/// keeps the joiners an emoji or a script needs); `…` marks a cut. Without a match the start of
/// the content. An image shows as its alternative text ([`without_images`]).
pub fn excerpt(content: &str, query_lower: &str) -> String {
    let shown = without_images(content);
    excerpt_in(&shown, &shown.to_lowercase(), query_lower)
}

/// [`excerpt`] with the lower case copy of `content` given (`lower` must be
/// `content.to_lowercase()`) and `content` already [`without_images`]: a caller that holds a wiped copy already (the shared notes' search)
/// makes no other one. Only the returned excerpt is a plain `String`; what is built on the way is
/// wiped.
pub fn excerpt_in(content: &str, lower: &str, query_lower: &str) -> String {
    let start = if query_lower.is_empty() {
        0
    } else {
        lower.find(query_lower).map_or(0, |pos| {
            let at = original_offset(content, pos);
            content[..at]
                .char_indices()
                .rev()
                .nth(EXCERPT_CONTEXT.saturating_sub(1))
                .map_or(0, |(index, _)| index)
        })
    };
    let limit = EXCERPT_MAX_CHARS * 2;
    let mut chars = excerpt_chars(&content[start..]);
    // Room for `limit` characters of four bytes, so the buffer never grows and leaves no copy.
    let mut window = Zeroizing::new(String::with_capacity(limit * 4));
    window.extend(chars.by_ref().take(limit));
    let more = chars.next().is_some();
    let shown = Zeroizing::new(without_invisible(&window));
    let mut text: String = shown.chars().take(EXCERPT_MAX_CHARS).collect();
    if more || shown.chars().count() > EXCERPT_MAX_CHARS {
        text.push('…');
    }
    if start > 0 && !content[..start].trim().is_empty() {
        text.insert(0, '…');
    }
    text
}

/// Title of a trash file without a record: `<millis>-<file>.md` back to `<file>`.
fn trash_title(file: &str) -> (String, Option<u64>) {
    let stem = Path::new(file)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (stamp, rest) = match stem.split_once('-') {
        Some((digits, rest))
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) =>
        {
            (digits.parse().ok(), rest.to_owned())
        }
        _ => (None, stem.clone()),
    };
    let title = validate_title(&rest).unwrap_or_else(|_| FALLBACK_STEM.to_owned());
    (title, stamp)
}

impl NotesStore {
    /// `root` is the notes folder itself (`<Hangar local data>/notes` or the development root).
    /// `writable` is shared with the access gate, which turns it on once the writer lock is held.
    pub fn new(root: &Path, writable: Arc<AtomicBool>) -> Self {
        Self {
            root: root.to_path_buf(),
            guard: Arc::default(),
            writable,
            watch: Arc::new(Watch::new(root)),
            lock_wait: SCOPE_LOCK_WAIT,
            max_notes: MAX_SCOPE_NOTES,
            max_index_bytes: MAX_META_BYTES,
            swept: Arc::default(),
            image_texts: Arc::default(),
        }
    }

    /// Removes stale temporary files of crashed atomic writes in the scope, its trash and its images
    /// ([`sweep_temps_in`]), at most once per [`STALE_TEMP_AGE`] per scope, since a younger file
    /// could not be stale yet. Called while the scope is opened for writing, with its lock held.
    fn sweep_stale_temps(&self, key: &str, dir: &Path) {
        {
            let mut swept = lock(&self.swept);
            if swept
                .get(key)
                .is_some_and(|last| last.elapsed() < STALE_TEMP_AGE)
            {
                return;
            }
            swept.insert(key.to_owned(), Instant::now());
        }
        let now = SystemTime::now();
        let mut removed = sweep_temps_in(dir, now);
        for below in [TRASH_DIR, IMAGES_DIR, crate::attachments::FILES_DIR] {
            let below = dir.join(below);
            if is_plain_dir(&below) {
                removed += sweep_temps_in(&below, now);
            }
        }
        if removed > 0 {
            let cause = format!("{removed} stale temporary files removed");
            eprintln!("hangar-note: {}", storage_log(dir, &cause));
        }
    }

    /// The same store with another wait for the scope lock, so a test of the timeout is quick.
    #[cfg(test)]
    fn with_lock_wait(mut self, wait: Duration) -> Self {
        self.lock_wait = wait;
        self
    }

    /// The same store with another limit of notes per scope, so a test of it stays small.
    #[cfg(test)]
    pub(crate) fn with_max_notes(mut self, max: usize) -> Self {
        self.max_notes = max;
        self
    }

    /// The same store with another size limit of written index files, so a test of it stays
    /// small. Reading keeps [`MAX_META_BYTES`].
    #[cfg(test)]
    pub(crate) fn with_max_index_bytes(mut self, max: usize) -> Self {
        self.max_index_bytes = max;
        self
    }

    /// Lets every search look into the images' text too (ADR 0051).
    pub fn search_images(&self, texts: ImageTexts) {
        // Set once at the start; a second one changes nothing.
        let _ = self.image_texts.set(texts);
    }

    /// The folders of all scopes.
    pub(crate) fn scope_dirs(&self) -> io::Result<Vec<PathBuf>> {
        Ok(scope_keys(&self.root)?
            .into_iter()
            .map(|key| self.root.join(key))
            .filter(|dir| is_plain_dir(dir))
            .collect())
    }

    /// The first image of `content` whose text holds `query` (lowercase): the excerpt around it.
    /// Only an image that the scope folder `scope` holds: a kept text never crosses a scope.
    fn image_excerpt(&self, scope: &Path, content: &str, query: &str) -> Option<String> {
        let texts = self.image_texts.get()?;
        crate::images::named_in(content).iter().find_map(|name| {
            let excerpt = texts
                .with(name.hash(), |text| {
                    let lower = text.to_lowercase();
                    lower
                        .contains(query)
                        .then(|| excerpt_in(text, &lower, query))
                })
                .flatten()?;
            crate::images::read_in(scope, name).ok()?;
            Some(excerpt)
        })
    }

    /// Tells `observer` about every file this store writes or moves away (`watch::OwnObserver`).
    pub fn observe_own_writes(&self, observer: crate::watch::OwnObserver) {
        self.watch.observe_own(observer);
    }

    /// The scopes another program (Hangar) changed since the last call; the first call names
    /// none. For the app's poll (`src-tauri/src/lib.rs`); see `watch.rs`.
    pub fn outside_changes(&self) -> std::collections::BTreeSet<String> {
        self.watch.poll()
    }

    /// Records files this store just wrote or moved away, so the poll does not report them.
    fn own(&self, paths: &[&Path]) {
        for path in paths {
            self.watch.own(path);
        }
    }

    fn lock_scope(&self, dir: &Path) -> Result<ScopeLock, NotesError> {
        lock_scope(dir, self.lock_wait).map_err(io_error(&dir.join(SCOPE_LOCK_FILE)))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn writable(&self) -> bool {
        self.writable.load(Ordering::SeqCst)
    }

    fn check_writable(&self) -> Result<(), NotesError> {
        if self.writable() {
            Ok(())
        } else {
            Err(NotesError::ReadOnly)
        }
    }

    /// Reads `folder.json` from a shared, untrusted folder. Entries that do not parse or name an
    /// unsafe file are skipped ([`checked_entries`]); a plain `.md` file of the folder behind one
    /// comes back on the next sync under an ID derived from its name. Unknown fields are kept.
    fn read_meta(dir: &Path) -> MetaRead {
        let path = dir.join(META_FILE);
        let broken = |cause: &str, path_hint: Option<PathBuf>| {
            eprintln!(
                "hangar-note: not rewriting unreadable {}",
                storage_log(&path, cause)
            );
            MetaRead::Broken { path: path_hint }
        };
        let bytes = match read_limited(&path, MAX_META_BYTES) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return MetaRead::Absent,
            Err(reason) => return broken(&reason, None),
        };
        match serde_json::from_slice::<FolderHead>(&bytes) {
            Ok(head) if head.version == META_VERSION => {
                let mut notes = checked_entries(&path, head.notes, trusted_note_entry);
                normalize_entry_titles(&path, &mut notes);
                MetaRead::Read(FolderMeta {
                    version: head.version,
                    path: head.path,
                    notes,
                    extra: head.extra,
                })
            }
            Ok(head) => broken("unknown version", head.path),
            Err(_) if !is_json(&bytes) => MetaRead::NotJson,
            Err(error) => {
                let cause = format!("JSON error {:?} on line {}", error.classify(), error.line());
                broken(&cause, path_hint(&bytes))
            }
        }
    }

    /// Sets a `folder.json` that is not JSON aside (the caller holds the scope lock) and reads
    /// again what is there then: normally nothing, so the scope starts a new index from its files.
    /// If the move fails, the file counts as broken and stays.
    fn set_aside_index(&self, dir: &Path) -> MetaRead {
        let path = dir.join(META_FILE);
        match set_aside_logged(&path) {
            Some(moved) => {
                self.own(&[&path, &moved]);
                Self::read_meta(dir)
            }
            None => MetaRead::Broken { path: None },
        }
    }

    /// Opens the scope. With `create` it is created; otherwise the result is `None` if it is
    /// missing. An unusable `folder.json` is left as it is: the notes come from the files, nothing
    /// is saved over it, and [`Hold::ForIndex`] is refused. Read only, nothing is created,
    /// locked or saved.
    ///
    /// While writable, `folder.json` is read again under the scope lock before anything is saved
    /// ([`Hold`]): with [`Hold::ForText`] and [`Hold::ForIndex`] the lock stays with the returned
    /// folder, so the caller's change and its save see no write of Hangar in between.
    fn open(
        &self,
        folder: &NoteFolder,
        create: bool,
        hold: Hold,
    ) -> Result<Option<Folder>, NotesError> {
        let key = folder_key(folder)?;
        let dir = self.root.join(&key);
        let writable = self.writable();
        if is_link(&dir) {
            return if create {
                Err(NotesError::InvalidFolder("a link, not a folder"))
            } else {
                Ok(None)
            };
        }
        if !dir.is_dir() {
            if !create || !writable {
                return Ok(None);
            }
            create_private_dir(&dir).map_err(io_error(&dir))?;
        }
        if !writable {
            return self
                .load(key, dir, folder, false)
                .map(|(opened, _)| Some(opened));
        }
        if hold == Hold::WhileSyncing {
            let (opened, changed) = self.load(key.clone(), dir.clone(), folder, false)?;
            if !changed {
                return Ok(Some(opened));
            }
            // A read must not fail because its sync cannot be saved (security review N3): the
            // scope is then read as synced in memory, as a read-only store reads it, and saved by
            // a later read or change.
            return match self.synced_and_saved(key, dir, folder) {
                Ok(saved) => Ok(Some(saved)),
                Err(error) => {
                    eprintln!("hangar-note: sync of a read not saved: {error}");
                    Ok(Some(opened))
                }
            };
        }
        let held = self.lock_scope(&dir)?;
        self.sweep_stale_temps(&key, &dir);
        let (mut opened, changed) = self.load(key, dir, folder, true)?;
        if hold == Hold::ForIndex && opened.index_broken {
            return Err(broken_index(&opened.dir.join(META_FILE)));
        }
        if changed {
            opened.save()?;
        }
        opened._lock = Some(held);
        Ok(Some(opened))
    }

    /// For a read whose sync found something to save: takes the scope lock, reads and syncs again
    /// under it, saves and releases the lock. Any failure is the caller's to log.
    fn synced_and_saved(
        &self,
        key: String,
        dir: PathBuf,
        folder: &NoteFolder,
    ) -> Result<Folder, NotesError> {
        let _held = self.lock_scope(&dir)?;
        self.sweep_stale_temps(&key, &dir);
        let (opened, changed) = self.load(key, dir, folder, true)?;
        if changed {
            opened.save()?;
        }
        Ok(opened)
    }

    /// Reads `folder.json` from disk and syncs it with the files. Returns whether it needs saving,
    /// which an unusable `folder.json` never does: it is not replaced. A `folder.json` that is not
    /// JSON is set aside when `locked` (the writable store, holding the scope lock) is given;
    /// without it, it counts as broken but asks for the lock (`true`), so a writable store comes
    /// back with the lock and sets it aside.
    fn load(
        &self,
        key: String,
        dir: PathBuf,
        folder: &NoteFolder,
        locked: bool,
    ) -> Result<(Folder, bool), NotesError> {
        let read = match Self::read_meta(&dir) {
            MetaRead::NotJson if locked => self.set_aside_index(&dir),
            read => read,
        };
        let not_json = matches!(read, MetaRead::NotJson);
        let (meta, mut changed, index_broken) = match read {
            MetaRead::Read(meta) => (meta, false, false),
            MetaRead::Absent => (FolderMeta::empty(folder.path.clone()), true, false),
            MetaRead::Broken { .. } | MetaRead::NotJson => {
                (FolderMeta::empty(folder.path.clone()), false, true)
            }
        };
        let mut opened = Folder {
            key,
            dir,
            meta,
            index_broken,
            max_notes: self.max_notes,
            max_index_bytes: self.max_index_bytes,
            _lock: None,
        };
        changed |= opened.sync()?;
        Ok((opened, not_json || (changed && !index_broken)))
    }

    /// The notes of a scope for the overview and the search, read only: `folder.json`'s path and
    /// entries, or, where it is unusable, the files under IDs derived from their names. `None`
    /// without a `folder.json` (the scope shows up once it is opened) or with a broken one that
    /// names no working folder of this key (its scope is unknown).
    fn scope_notes(&self, key: &str, dir: &Path) -> Option<(Option<PathBuf>, Vec<NoteEntry>)> {
        match Self::read_meta(dir) {
            MetaRead::Read(meta) => Some((meta.path, meta.notes)),
            MetaRead::Absent => None,
            read @ (MetaRead::Broken { .. } | MetaRead::NotJson) => {
                let path = match read {
                    MetaRead::Broken { path } => path,
                    _ => None,
                };
                let path = if key == GENERAL_KEY {
                    None
                } else {
                    let path = path?;
                    let folder = NoteFolder::at(path.clone());
                    if folder_key(&folder).ok()? != key {
                        return None;
                    }
                    Some(path)
                };
                let mut opened = Folder {
                    key: key.to_owned(),
                    dir: dir.to_path_buf(),
                    meta: FolderMeta::empty(path.clone()),
                    index_broken: true,
                    max_notes: self.max_notes,
                    max_index_bytes: self.max_index_bytes,
                    _lock: None,
                };
                opened.sync().ok()?;
                Some((path, opened.meta.notes))
            }
        }
    }

    fn opened(&self, folder: &NoteFolder) -> Result<Folder, NotesError> {
        self.open(folder, false, Hold::WhileSyncing)?
            .ok_or(NotesError::UnknownNote)
    }

    /// The scope for a change of its index, with its lock held until the folder drops.
    fn opened_for_change(&self, folder: &NoteFolder) -> Result<Folder, NotesError> {
        self.open(folder, false, Hold::ForIndex)?
            .ok_or(NotesError::UnknownNote)
    }

    /// The scope a folder key belongs to: General, or the path its `folder.json` records, if that
    /// path gives the same key again. For reopening sticky notes, which remember only the key.
    pub fn folder_for_key(&self, key: &str) -> Option<NoteFolder> {
        if key == GENERAL_KEY {
            return Some(NoteFolder::general());
        }
        if !is_folder_key(key) {
            return None;
        }
        let _guard = lock(&self.guard);
        let dir = self.root.join(key);
        if !is_plain_dir(&dir) {
            return None;
        }
        let path = match Self::read_meta(&dir) {
            MetaRead::Read(meta) => meta.path?,
            MetaRead::Broken { path } => path?,
            MetaRead::NotJson => return None,
            MetaRead::Absent => return None,
        };
        let folder = NoteFolder { path: Some(path) };
        (folder_key(&folder).ok()? == key).then_some(folder)
    }

    /// All scopes with notes; the General area always comes first, even without notes.
    pub fn list_folders(&self) -> Result<Vec<FolderInfo>, NotesError> {
        self.list_folders_marked(|_, _| false)
    }

    /// [`Self::list_folders`] where `archived(scope key, note id)` names the notes the list leaves
    /// out (ADR 0032): they move from `note_count` to `archived_count`. Read only, as the overview
    /// is; a scope that cannot be read is left out, never an error for the rest.
    pub fn list_folders_marked(
        &self,
        archived: impl Fn(&str, &str) -> bool,
    ) -> Result<Vec<FolderInfo>, NotesError> {
        let _guard = lock(&self.guard);
        let mut general = FolderInfo {
            folder_key: GENERAL_KEY.to_owned(),
            path: None,
            name: None,
            note_count: 0,
            archived_count: 0,
            updated_at: None,
        };
        let mut others = Vec::new();
        let keys = match scope_keys(&self.root) {
            Ok(keys) => keys,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(vec![general]),
            Err(error) => return Err(io_error(&self.root)(error)),
        };
        for key in keys {
            let dir = self.root.join(&key);
            if !is_plain_dir(&dir) {
                continue;
            }
            // Read only: an overview must not rewrite anything. Without a folder.json, or with a
            // broken one that names no path, the original path is unknown; the scope shows up as
            // soon as it is opened again.
            let Some((path, notes)) = self.scope_notes(&key, &dir) else {
                continue;
            };
            let present: Vec<(&NoteEntry, PathBuf)> = notes
                .iter()
                .map(|n| (n, dir.join(&n.file)))
                .filter(|(_, p)| is_regular_file(p))
                .collect();
            let hidden = present
                .iter()
                .filter(|(n, _)| archived(&key, &n.id))
                .count();
            let files: Vec<PathBuf> = present.into_iter().map(|(_, p)| p).collect();
            let info = FolderInfo {
                folder_key: key.clone(),
                name: path.as_deref().map(display_name),
                path,
                note_count: files.len() - hidden,
                archived_count: hidden,
                updated_at: files.iter().filter_map(|p| modified(p)).max(),
            };
            if key == GENERAL_KEY {
                general = FolderInfo {
                    path: None,
                    name: None,
                    ..info
                };
            } else if info.note_count + info.archived_count > 0 {
                others.push(info);
            }
        }
        others.sort_by_key(|info| std::cmp::Reverse(info.updated_at));
        let mut list = vec![general];
        list.extend(others);
        Ok(list)
    }

    pub fn list_notes(&self, folder: &NoteFolder) -> Result<Vec<NoteInfo>, NotesError> {
        Ok(self
            .list_with_previews(folder, 0)?
            .into_iter()
            .map(|(info, _)| info)
            .collect())
    }

    /// The notes of a scope sorted by their order, each with the first `preview` bytes of its
    /// content (cut at a character), under one lock, for the notes list.
    pub fn list_with_previews(
        &self,
        folder: &NoteFolder,
        preview: usize,
    ) -> Result<Vec<(NoteInfo, String)>, NotesError> {
        let _guard = lock(&self.guard);
        let Some(opened) = self.open(folder, false, Hold::WhileSyncing)? else {
            return Ok(Vec::new());
        };
        let mut notes: Vec<(NoteInfo, String)> = opened
            .meta
            .notes
            .iter()
            .map(|n| {
                let path = opened.file(n);
                let text = if preview == 0 {
                    String::new()
                } else {
                    read_prefix(&path, preview)
                        .map(|bytes| utf8_prefix(&bytes, preview))
                        .unwrap_or_default()
                };
                let info = NoteInfo {
                    id: n.id.clone(),
                    title: n.title.clone(),
                    updated_at: modified(&path),
                    order: n.order,
                };
                (info, text)
            })
            .collect();
        notes.sort_by(|(a, _), (b, _)| a.order.cmp(&b.order).then_with(|| a.title.cmp(&b.title)));
        Ok(notes)
    }

    /// Every title of a scope by note ID, from one read of its index.
    pub fn titles(&self, folder: &NoteFolder) -> Result<HashMap<String, String>, NotesError> {
        let _guard = lock(&self.guard);
        let opened = self.opened(folder)?;
        Ok(opened
            .meta
            .notes
            .iter()
            .map(|note| (note.id.clone(), note.title.clone()))
            .collect())
    }

    /// The title of a note.
    pub fn title(&self, folder: &NoteFolder, id: &str) -> Result<String, NotesError> {
        let _guard = lock(&self.guard);
        let opened = self.opened(folder)?;
        Ok(opened.entry(id)?.title.clone())
    }

    pub fn read_note(&self, folder: &NoteFolder, id: &str) -> Result<String, NotesError> {
        self.read_note_versioned(folder, id).map(|(text, _)| text)
    }

    /// The text of a note with the [`content_version`] of the bytes it came from, so an editor can
    /// tell later whether something else changed the file meanwhile (security review B8).
    pub fn read_note_versioned(
        &self,
        folder: &NoteFolder,
        id: &str,
    ) -> Result<(String, String), NotesError> {
        let _guard = lock(&self.guard);
        let opened = self.opened(folder)?;
        let path = opened.file(opened.entry(id)?);
        let read = read_capped(&path, MAX_NOTE_BYTES).map_err(io_error(&path))?;
        let Some(bytes) = read else {
            // The size only names the problem; the content was never read past the limit.
            let size = fs::metadata(&path)
                .ok()
                .and_then(|m| usize::try_from(m.len()).ok())
                .unwrap_or(MAX_NOTE_BYTES + 1);
            return Err(NotesError::TooLarge {
                size,
                max: MAX_NOTE_BYTES,
            });
        };
        let version = content_version(&bytes);
        let text = String::from_utf8(bytes).map_err(|_| NotesError::NotText)?;
        Ok((text, version))
    }

    pub fn write_note(
        &self,
        folder: &NoteFolder,
        id: &str,
        content: &str,
    ) -> Result<(), NotesError> {
        self.write_note_checked(folder, id, content, None).map(drop)
    }

    /// Writes a note under the scope lock (contract "notes-shared 1", amendment 3): the lock is
    /// taken, the file is read again and hashed, and with `expected` the text is written only
    /// while that hash is still `expected` ([`NotesError::Changed`] otherwise, and nothing is
    /// written). The atomic write happens while the lock is still held, so a writer that takes the
    /// same lock (Hangar under the contract) cannot land between the check and the rename.
    /// Returns the [`content_version`] of the bytes written, which is what the next read gives.
    /// An unreadable `folder.json` does not stop it: the index is not touched.
    pub fn write_note_checked(
        &self,
        folder: &NoteFolder,
        id: &str,
        content: &str,
        expected: Option<&str>,
    ) -> Result<String, NotesError> {
        self.write_note_replacing(folder, id, content, expected, |_| Ok::<_, NotesError>(()))
    }

    /// [`Self::write_note_checked`] that hands the bytes it is about to replace to `before`, under
    /// the scope lock and after the version check (ADR 0019: the earlier version of the note), so
    /// they are exactly what the write replaces. `None` when they could not be read or are above
    /// the note limit; without `expected` a failed read does not stop the write, as before. An
    /// error of `before` ends the write, and nothing is written.
    pub fn write_note_replacing<E: From<NotesError>>(
        &self,
        folder: &NoteFolder,
        id: &str,
        content: &str,
        expected: Option<&str>,
        before: impl FnOnce(Option<&[u8]>) -> Result<(), E>,
    ) -> Result<String, E> {
        if content.len() > MAX_NOTE_BYTES {
            return Err(NotesError::TooLarge {
                size: content.len(),
                max: MAX_NOTE_BYTES,
            }
            .into());
        }
        self.check_writable()?;
        let _guard = lock(&self.guard);
        // The scope lock stays with `opened` until this returns.
        let opened = self
            .open(folder, false, Hold::ForText)?
            .ok_or(NotesError::UnknownNote)?;
        let path = opened.file(opened.entry(id)?);
        let replaced = match expected {
            Some(expected) => {
                // A file above the limit was never read by an editor, so it is never at `expected`.
                let current = read_capped(&path, MAX_NOTE_BYTES).map_err(io_error(&path))?;
                if current.as_deref().map(content_version).as_deref() != Some(expected) {
                    return Err(NotesError::Changed.into());
                }
                current
            }
            None => read_capped(&path, MAX_NOTE_BYTES).ok().flatten(),
        };
        before(replaced.as_deref())?;
        let bytes = content.as_bytes();
        // For the poll only: the state comes from the written file's own handle, not from a look
        // at the path after the rename, which could already see a file Hangar saved in between.
        let written = write_atomic_versioned(&path, bytes).map_err(io_error(&path))?;
        self.watch.own_as(&path, Some(stat_version(&written)));
        Ok(content_version(bytes))
    }

    /// Creates an empty note and returns its ID.
    pub fn create_note(&self, folder: &NoteFolder, title: &str) -> Result<String, NotesError> {
        let title = validate_title(title)?;
        self.check_writable()?;
        let _guard = lock(&self.guard);
        let mut opened = self
            .open(folder, true, Hold::ForIndex)?
            .ok_or(NotesError::InvalidFolder("cannot be created"))?;
        opened.check_room()?;
        let file = create_free_file(&opened.dir, || opened.free_file_name(&title, None))
            .map_err(io_error(&opened.dir))?;
        let path = opened.dir.join(&file);
        let id = new_id();
        let order = opened.next_order();
        opened
            .meta
            .notes
            .push(NoteEntry::new(id.clone(), title, file, order));
        if let Err(error) = opened.save() {
            // The empty file made above has no entry now; while it is still empty nobody wrote
            // into it, so it goes again instead of showing up as an adopted note.
            if fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() == 0) {
                let _ = fs::remove_file(&path);
            }
            return Err(error);
        }
        self.own(&[&path, &opened.dir.join(META_FILE)]);
        Ok(id)
    }

    /// Bytes `folder.json` of `folder` can still grow by before it reaches the limit it is read
    /// back with ([`MAX_META_BYTES`]), for the Markdown import's preview (ADR 0029): with
    /// [`Self::new_entry_bytes`] it finds the notes an index could not take before any is made.
    /// The full limit for a scope that does not exist yet.
    pub fn index_room(&self, folder: &NoteFolder) -> Result<usize, NotesError> {
        let _guard = lock(&self.guard);
        let used = match self.open(folder, false, Hold::WhileSyncing)? {
            Some(opened) => pretty_len(&opened.meta),
            None => 0,
        };
        Ok(self
            .max_index_bytes
            .saturating_sub(used)
            .saturating_sub(INDEX_SLACK))
    }

    /// An upper bound of the bytes a new note titled `title` adds to its `folder.json`: its entry
    /// with the longest file name [`Self::create_note`] could give it (a ` (n)` suffix up to four
    /// digits) and the largest order.
    pub fn new_entry_bytes(title: &str) -> usize {
        let file = format!("{} (9999).md", file_stem(title));
        entry_bytes(&NoteEntry::new(new_id(), title.to_owned(), file, u32::MAX))
    }

    /// Several new notes with their texts under one hold of the scope lock, for the Markdown
    /// import (ADR 0029): each one as [`Self::create_note`] makes it (a free file name, never over
    /// a file that is there, an entry at the end of the order), its text written into the file it
    /// just created and synced, and `folder.json` saved once for all of them instead of once per
    /// note, which made a large import grow with the square of its size. The caller keeps a batch
    /// small, so Hangar never waits long for the lock.
    ///
    /// Answers one result per note in order: its ID, or why it was not made. Once the scope is
    /// full ([`NotesError::IndexFull`]) the rest get that error too. A failure to save the index
    /// removes the files of this call again, so none of them comes back as an adopted note, and is
    /// the error of the whole call.
    pub fn create_notes(
        &self,
        folder: &NoteFolder,
        notes: &[(String, String)],
    ) -> Result<Vec<Result<String, NotesError>>, NotesError> {
        use std::io::Write as _;
        self.check_writable()?;
        let _guard = lock(&self.guard);
        let mut opened = self
            .open(folder, true, Hold::ForIndex)?
            .ok_or(NotesError::InvalidFolder("cannot be created"))?;
        let mut results = Vec::with_capacity(notes.len());
        let mut made: Vec<PathBuf> = Vec::new();
        for (title, text) in notes {
            let title = match validate_title(title) {
                Ok(title) => title,
                Err(error) => {
                    results.push(Err(error));
                    continue;
                }
            };
            if text.len() > MAX_NOTE_BYTES {
                results.push(Err(NotesError::TooLarge {
                    size: text.len(),
                    max: MAX_NOTE_BYTES,
                }));
                continue;
            }
            if let Err(error) = opened.check_room() {
                results.push(Err(error));
                continue;
            }
            let written = create_free_file_with(
                &opened.dir,
                || opened.free_file_name(&title, None),
                |file| {
                    file.write_all(text.as_bytes())?;
                    file.sync_all()
                },
            );
            let file = match written {
                Ok(file) => file,
                Err(error) => {
                    results.push(Err(io_error(&opened.dir)(error)));
                    continue;
                }
            };
            made.push(opened.dir.join(&file));
            let id = new_id();
            let order = opened.next_order();
            opened
                .meta
                .notes
                .push(NoteEntry::new(id.clone(), title, file, order));
            results.push(Ok(id));
        }
        if made.is_empty() {
            return Ok(results);
        }
        if let Err(error) = opened.save() {
            // No entry names them: they would come back as adopted notes under their file names.
            for path in &made {
                let _ = fs::remove_file(path);
            }
            return Err(error);
        }
        let index = opened.dir.join(META_FILE);
        let mut owned: Vec<&Path> = made.iter().map(PathBuf::as_path).collect();
        owned.push(&index);
        self.own(&owned);
        Ok(results)
    }

    /// Creates an empty note titled "`base` N" with the smallest free N; returns ID and title.
    pub fn create_untitled(
        &self,
        folder: &NoteFolder,
        base: &str,
    ) -> Result<(String, String), NotesError> {
        let base = validate_title(base)?;
        let existing: Vec<String> = self
            .list_notes(folder)?
            .into_iter()
            .map(|n| n.title)
            .collect();
        let title = untitled_title(&base, &existing);
        let id = self.create_note(folder, &title)?;
        Ok((id, title))
    }

    /// New title; the file is renamed along with it, the ID stays.
    pub fn rename_note(
        &self,
        folder: &NoteFolder,
        id: &str,
        title: &str,
    ) -> Result<(), NotesError> {
        let title = validate_title(title)?;
        self.check_writable()?;
        let _guard = lock(&self.guard);
        let mut opened = self.opened_for_change(folder)?;
        let entry = opened.entry(id)?.clone();
        let first = opened.free_file_name(&title, Some(&entry.file));
        let file = if first == entry.file {
            first
        } else {
            let from = opened.dir.join(&entry.file);
            let mut pick = Some(first);
            // After a clash the note's own name no longer counts as free: on a case-sensitive
            // file system another file may sit under the new spelling of it.
            move_to_free_name(&from, &opened.dir, || {
                pick.take()
                    .unwrap_or_else(|| opened.free_file_name(&title, None))
            })
            .map_err(io_error(&from))?
        };
        if let Some(note) = opened.meta.notes.iter_mut().find(|n| n.id == entry.id) {
            note.title = title;
            note.file.clone_from(&file);
        }
        opened.save()?;
        self.own(&[
            &opened.dir.join(&entry.file),
            &opened.dir.join(&file),
            &opened.dir.join(META_FILE),
        ]);
        Ok(())
    }

    /// Removes a note that was never written to, file and entry, without the trash (ADR 0012): a
    /// new note closed before a word was typed leaves nothing behind. Only while its file is still
    /// empty, checked under the scope lock, so a text another writer saved a moment ago is never
    /// lost; `Ok(false)` then, and nothing changed (the caller uses [`Self::delete_note`]).
    pub fn discard_empty_note(&self, folder: &NoteFolder, id: &str) -> Result<bool, NotesError> {
        self.check_writable()?;
        let _guard = lock(&self.guard);
        let mut opened = self.opened_for_change(folder)?;
        let entry = opened.entry(id)?.clone();
        let path = opened.file(&entry);
        let empty = fs::symlink_metadata(&path)
            .is_ok_and(|meta| meta.is_file() && !is_link_meta(&meta) && meta.len() == 0);
        if !empty {
            return Ok(false);
        }
        opened.meta.notes.retain(|n| n.id != entry.id);
        opened.save()?;
        // The entry is gone; an empty file left behind would come back as an adopted note.
        if let Err(error) = fs::remove_file(&path) {
            eprintln!(
                "hangar-note: empty note file left: {}",
                crate::fsio::storage_log_io(&path, &error)
            );
        }
        self.own(&[&path, &opened.dir.join(META_FILE)]);
        Ok(true)
    }

    /// Moves the file to `.trash/`; nothing that was ever written to is deleted for good.
    pub fn delete_note(&self, folder: &NoteFolder, id: &str) -> Result<(), NotesError> {
        self.delete_note_checked(folder, id, None).map(drop)
    }

    /// [`Self::delete_note`] that, with `expected`, moves the note only while its file still
    /// hashes to that [`content_version`], checked under the scope lock the move holds: the end
    /// of moving a note into the shared notes (ADR 0021), so a text Hangar saved meanwhile is
    /// never taken away. `Ok(false)` when the file changed: nothing moved.
    pub fn delete_note_checked(
        &self,
        folder: &NoteFolder,
        id: &str,
        expected: Option<&str>,
    ) -> Result<bool, NotesError> {
        self.check_writable()?;
        let _guard = lock(&self.guard);
        let mut opened = self.opened_for_change(folder)?;
        let entry = opened.entry(id)?.clone();
        if let Some(expected) = expected {
            let path = opened.file(&entry);
            let current = read_capped(&path, MAX_NOTE_BYTES).map_err(io_error(&path))?;
            if current.as_deref().map(content_version).as_deref() != Some(expected) {
                return Ok(false);
            }
        }
        let trash = opened.dir.join(TRASH_DIR);
        if is_link(&trash) {
            return Err(NotesError::InvalidFolder(
                "the trash is a link, not a folder",
            ));
        }
        create_private_dir(&trash).map_err(io_error(&trash))?;
        let stamp = millis(SystemTime::now()).unwrap_or(0);
        // Whatever the file holds now goes to the trash, also a text Hangar saved a moment ago:
        // nothing is lost, and restoring brings that text back.
        let from = opened.file(&entry);
        let wanted = trash_file_name(stamp, &entry.file);
        // Read here, under the scope lock that `opened` holds, and checked before anything moves
        // (review of N2): a record the trash cannot take refuses the delete with `too-large`, so
        // the note stays in its list instead of going without a record. An unreadable trash.json
        // is left as it is, so the deleted note goes without a record.
        let mut index = self.read_trash_locked(&trash);
        drop_dead_records(&trash, &mut index, &HashSet::from([entry.id.clone()]));
        let mut record = TrashEntry {
            id: entry.id.clone(),
            title: entry.title.clone(),
            file: wanted.clone(),
            deleted_at: Some(stamp),
            extra: Map::new(),
        };
        if !index.broken {
            let bytes = pretty_len(&TrashMetaRef::of(&index))
                .saturating_add(entry_bytes(&record))
                .saturating_add(INDEX_SLACK);
            if index.items.len() >= self.max_notes || bytes > self.max_index_bytes {
                return Err(NotesError::IndexFull("the trash is full"));
            }
        }
        let file = move_to_free_name(&from, &trash, || free_name(&trash, &wanted))
            .map_err(io_error(&from))?;
        opened.meta.notes.retain(|n| n.id != entry.id);
        opened.save()?;
        // Without the record the file is still adopted by `list_trash`, only under a new ID.
        if !index.broken {
            record.file = file;
            index.items.push(record);
            if let Err(error) = self.save_trash(&trash, index) {
                eprintln!("hangar-note: trash record not saved: {error}");
            }
        }
        self.own(&[
            &from,
            &opened.dir.join(META_FILE),
            &trash.join(TRASH_META_FILE),
        ]);
        Ok(true)
    }

    /// A record names a plain `.md` file inside `.trash/` and carries a valid ID. `trash.json` is
    /// a file on disk like any other: a record pointing elsewhere (`../x.md`) must never move a
    /// foreign file into the notes. A dropped record's file is adopted again by
    /// [`Self::synced_trash`] under a new ID. The title is not checked here: an unusable one is
    /// replaced on reading ([`normalize_entry_titles`]), so the record keeps its ID (security
    /// review N1).
    fn trusted_entry(entry: &TrashEntry) -> bool {
        plain_markdown_name(&entry.file) && check_id(&entry.id).is_ok_and(|id| id == entry.id)
    }

    /// Reads `trash.json` from a shared, untrusted folder: items that do not parse or are not
    /// [`Self::trusted_entry`] are skipped, unknown fields are kept, and an unusable file is marked
    /// `broken` so nobody rewrites it.
    fn read_trash(trash: &Path) -> TrashIndex {
        let path = trash.join(TRASH_META_FILE);
        let broken = |cause: &str| {
            eprintln!(
                "hangar-note: not rewriting unreadable {}",
                storage_log(&path, cause)
            );
            TrashIndex {
                broken: true,
                ..TrashIndex::default()
            }
        };
        // Not logged here when it is not JSON: a writable store sets it aside and logs that.
        match read_limited(&path, MAX_META_BYTES) {
            Ok(Some(bytes)) => match serde_json::from_slice::<TrashHead>(&bytes) {
                Ok(head) if head.version == TRASH_META_VERSION => {
                    let mut items = checked_entries(&path, head.items, Self::trusted_entry);
                    normalize_entry_titles(&path, &mut items);
                    TrashIndex {
                        items,
                        extra: head.extra,
                        broken: false,
                        not_json: false,
                    }
                }
                Ok(_) => broken("unknown version"),
                Err(_) if !is_json(&bytes) => TrashIndex {
                    broken: true,
                    not_json: true,
                    ..TrashIndex::default()
                },
                Err(error) => broken(&format!(
                    "JSON error {:?} on line {}",
                    error.classify(),
                    error.line()
                )),
            },
            Ok(None) => TrashIndex::default(),
            Err(reason) => broken(&reason),
        }
    }

    /// [`Self::read_trash`] for a change, with the scope lock held by the caller: a `trash.json`
    /// that is not JSON is set aside first ([`set_aside_logged`]), so the trash starts a new record
    /// from its files. JSON of an unknown version or shape stays broken and untouched.
    fn read_trash_locked(&self, trash: &Path) -> TrashIndex {
        let index = Self::read_trash(trash);
        if !index.not_json {
            return index;
        }
        let path = trash.join(TRASH_META_FILE);
        let index = match set_aside_logged(&path) {
            Some(moved) => {
                self.own(&[&path, &moved]);
                Self::read_trash(trash)
            }
            None => index,
        };
        // Set aside once per call: whatever is there now (normally nothing) is taken as read, a
        // file that is still not JSON stays broken and untouched.
        TrashIndex {
            not_json: false,
            ..index
        }
    }

    /// Writes `trash.json` with the index's items and the unknown fields it was read with. Never
    /// called for a broken index.
    fn save_trash(&self, trash: &Path, index: TrashIndex) -> Result<(), NotesError> {
        let path = trash.join(TRASH_META_FILE);
        if index.broken {
            return Err(broken_index(&path));
        }
        let meta = TrashMeta {
            version: TRASH_META_VERSION,
            items: index.items,
            extra: index.extra,
        };
        let json = index_json(&path, &meta, self.max_index_bytes)?;
        write_atomic(&path, &json).map_err(io_error(&path))
    }

    /// The trash records matched with the files: records without a file are dropped, `.md` files
    /// without a record (deleted before records existed) are adopted under their [`stable_id`].
    /// Returns whether the records differ from `trash.json`; the caller saves under the lock,
    /// unless the index is broken. With `locked` (the writable store, holding the scope lock) a
    /// `trash.json` that is not JSON is set aside first; without it, such a file asks for the
    /// lock (`true`) but is not saved over. As in a scope, files are adopted only until the trash
    /// holds [`MAX_SCOPE_NOTES`] records.
    fn synced_trash(
        &self,
        key: &str,
        trash: &Path,
        locked: bool,
    ) -> Result<(TrashIndex, bool), NotesError> {
        let mut index = if locked {
            self.read_trash_locked(trash)
        } else {
            Self::read_trash(trash)
        };
        let items = &mut index.items;
        let before = items.clone();
        items.retain(|item| is_regular_file(&trash.join(&item.file)));
        let known: HashSet<String> = items.iter().map(|i| i.file.to_lowercase()).collect();
        let mut found: Vec<String> = fs::read_dir(trash)
            .map_err(io_error(trash))?
            .take(MAX_DIR_ENTRIES)
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                is_note_file(&e, &name).then_some(name)
            })
            .filter(|name| !known.contains(&name.to_lowercase()))
            .collect();
        found.sort();
        let room = self.max_notes.saturating_sub(items.len());
        if found.len() > room {
            log_index_full(&trash.join(TRASH_META_FILE), found.len() - room);
            found.truncate(room);
        }
        let scope = format!("{key}/{TRASH_DIR}");
        // The same byte budget as in a scope.
        let mut bytes = if found.is_empty() {
            0
        } else {
            pretty_len(&TrashMetaRef::of(&index))
        };
        let items = &mut index.items;
        let mut ids: HashSet<String> = items.iter().map(|item| item.id.clone()).collect();
        let total = found.len();
        for (adopted, file) in found.into_iter().enumerate() {
            let (title, stamp) = trash_title(&file);
            let deleted_at = stamp.or_else(|| modified(&trash.join(&file)));
            let id = free_stable_id(&scope, &file, &ids);
            let item = TrashEntry {
                id,
                title,
                file,
                deleted_at,
                extra: Map::new(),
            };
            let size = entry_bytes(&item);
            if bytes.saturating_add(size).saturating_add(INDEX_SLACK) > self.max_index_bytes {
                log_index_full(&trash.join(TRASH_META_FILE), total - adopted);
                break;
            }
            bytes += size;
            ids.insert(item.id.clone());
            items.push(item);
        }
        let items = &index.items;
        let changed = index.not_json || (*items != before && !index.broken);
        Ok((index, changed))
    }

    /// The IDs of the scope's notes and of its deleted notes, for cleaning up data kept by note ID
    /// (ADR 0011). `None` while `folder.json` or `trash.json` cannot be used, while a copy of one
    /// set aside (`folder.json.broken-*`, `.trash/trash.json.broken-*`) lies beside it, or
    /// without the scope: the notes are then listed under derived IDs, the real ones are only in
    /// the broken copy, and data under them must stay until the person sorts it out.
    ///
    /// Both are read under one hold of the scope lock: a note restored between the two reads, here
    /// or in Hangar, would be in neither, and its data would be cleaned up for good.
    pub fn indexed_ids(
        &self,
        folder: &NoteFolder,
    ) -> Result<Option<std::collections::BTreeSet<String>>, NotesError> {
        let key = folder_key(folder)?;
        let _guard = lock(&self.guard);
        // Holds the scope lock until the end of this function.
        let Some(opened) = self.open(folder, false, Hold::ForText)? else {
            return Ok(None);
        };
        if opened.index_broken || has_set_aside(&opened.dir, META_FILE) {
            return Ok(None);
        }
        let mut ids: std::collections::BTreeSet<_> = opened
            .meta
            .notes
            .iter()
            .map(|note| note.id.clone())
            .collect();
        let trash = opened.dir.join(TRASH_DIR);
        if is_plain_dir(&trash) {
            let (index, _) = self.synced_trash(&key, &trash, false)?;
            if index.broken || has_set_aside(&trash, TRASH_META_FILE) {
                return Ok(None);
            }
            ids.extend(index.items.into_iter().map(|item| item.id));
        }
        Ok(Some(ids))
    }

    /// Deleted notes of the scope, the most recently deleted first; `[]` without a trash.
    pub fn list_trash(&self, folder: &NoteFolder) -> Result<Vec<TrashInfo>, NotesError> {
        let key = folder_key(folder)?;
        let dir = self.root.join(&key);
        let trash = dir.join(TRASH_DIR);
        let _guard = lock(&self.guard);
        if !is_plain_dir(&dir) || !is_plain_dir(&trash) {
            return Ok(Vec::new());
        }
        let (mut index, changed) = self.synced_trash(&key, &trash, false)?;
        if changed && self.writable() {
            // Read again under the scope lock, so a record Hangar added meanwhile stays. A sync
            // that cannot be saved does not fail the read (security review N3).
            match self.synced_trash_saved(&key, &dir, &trash) {
                Ok(fresh) => index = fresh,
                Err(error) => eprintln!("hangar-note: sync of the trash not saved: {error}"),
            }
        }
        let mut list: Vec<TrashInfo> = index
            .items
            .into_iter()
            .map(|item| TrashInfo {
                id: item.id,
                title: item.title,
                deleted_at: item.deleted_at,
            })
            .collect();
        list.sort_by_key(|item| std::cmp::Reverse(item.deleted_at));
        Ok(list)
    }

    /// [`Self::synced_trash`] under the scope lock, saved if it changed.
    fn synced_trash_saved(
        &self,
        key: &str,
        dir: &Path,
        trash: &Path,
    ) -> Result<TrashIndex, NotesError> {
        let _held = self.lock_scope(dir)?;
        let (fresh, changed) = self.synced_trash(key, trash, true)?;
        if changed {
            self.save_trash(trash, fresh.clone())?;
        }
        Ok(fresh)
    }

    /// Moves a deleted note back to the end of the scope's list and returns its ID: the old one,
    /// unless a note with that ID exists again.
    pub fn restore_note(&self, folder: &NoteFolder, id: &str) -> Result<String, NotesError> {
        let id = check_id(id)?;
        self.check_writable()?;
        let _guard = lock(&self.guard);
        let mut opened = self.opened_for_change(folder)?;
        let trash = opened.dir.join(TRASH_DIR);
        if !is_plain_dir(&trash) {
            return Err(NotesError::UnknownNote);
        }
        opened.check_room()?;
        let (mut index, _) = self.synced_trash(&opened.key, &trash, true)?;
        let position = index
            .items
            .iter()
            .position(|item| item.id == id)
            .ok_or(NotesError::UnknownNote)?;
        let item = index.items.remove(position);
        let from = trash.join(&item.file);
        let file = move_to_free_name(&from, &opened.dir, || {
            opened.free_file_name(&item.title, None)
        })
        .map_err(io_error(&from))?;
        let restored = if opened.meta.notes.iter().any(|n| n.id == item.id) {
            new_id()
        } else {
            item.id
        };
        let order = opened.next_order();
        let path = opened.dir.join(&file);
        opened
            .meta
            .notes
            .push(NoteEntry::new(restored.clone(), item.title, file, order));
        opened.save()?;
        // An unreadable trash.json is left as it is; the restored file is simply gone from it.
        if !index.broken {
            self.save_trash(&trash, index)?;
        }
        self.own(&[
            &from,
            &path,
            &opened.dir.join(META_FILE),
            &trash.join(TRASH_META_FILE),
        ]);
        Ok(restored)
    }

    /// Title and content of a note, for exporting it.
    pub fn note_for_export(
        &self,
        folder: &NoteFolder,
        id: &str,
    ) -> Result<(String, String), NotesError> {
        let content = self.read_note(folder, id)?;
        let title = self.title(folder, id)?;
        Ok((title, content))
    }

    /// Full path of the note's file, for showing it in the file manager.
    pub fn note_path(&self, folder: &NoteFolder, id: &str) -> Result<PathBuf, NotesError> {
        let _guard = lock(&self.guard);
        let opened = self.opened(folder)?;
        Ok(opened.file(opened.entry(id)?))
    }

    /// The active notes (not the trash) of every listed scope, or only of `scope`, read only as
    /// [`NotesStore::search`] reads: no folder is synced or rewritten, at most [`MAX_SCOPES`]
    /// scopes. For Hangar Drive's per note status (`drive/`). File names come from the scope's
    /// index, which another program or device may have written; the caller checks them.
    pub fn note_files(&self, scope: Option<&str>) -> Vec<NoteFile> {
        let _guard = lock(&self.guard);
        let keys = match scope {
            Some(key) if is_folder_key(key) => vec![key.to_owned()],
            Some(_) => return Vec::new(),
            None => scope_keys(&self.root).unwrap_or_default(),
        };
        let mut files = Vec::new();
        for key in keys {
            let dir = self.root.join(&key);
            if !is_plain_dir(&dir) {
                continue;
            }
            let Some((_, notes)) = self.scope_notes(&key, &dir) else {
                continue;
            };
            files.extend(notes.into_iter().map(|note| NoteFile {
                scope: key.clone(),
                id: note.id,
                file: note.file,
            }));
        }
        files
    }

    /// The scopes with their listed notes, read only as [`NotesStore::search`] reads: every
    /// listed scope, or only those of `only`. A scope whose index names a working folder of
    /// another key, or none outside General, is left out: a window could not address its notes.
    /// The lock is held only while the indexes are read.
    fn listed_scopes(&self, only: Option<&[String]>) -> Result<Vec<ListedScope>, NotesError> {
        let _guard = lock(&self.guard);
        let keys = match scope_keys(&self.root) {
            Ok(keys) => keys,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(io_error(&self.root)(error)),
        };
        Ok(keys
            .into_iter()
            .filter(|key| only.is_none_or(|wanted| wanted.iter().any(|w| w == key)))
            .filter_map(|key| {
                let dir = self.root.join(&key);
                if !is_plain_dir(&dir) {
                    return None;
                }
                let (path, notes) = self.scope_notes(&key, &dir)?;
                let path = if key == GENERAL_KEY {
                    None
                } else {
                    let path = path?;
                    if folder_key(&NoteFolder::at(path.clone())).ok()? != key {
                        return None;
                    }
                    Some(path)
                };
                Some(ListedScope {
                    key,
                    dir,
                    path,
                    notes,
                })
            })
            .collect())
    }

    /// Every listed note of every scope by title, for links (ADR 0016): indexes and file times
    /// only, no content, at most `max` notes.
    pub fn note_titles(&self, max: usize) -> Result<Vec<ListedNote>, NotesError> {
        let mut titles = Vec::new();
        for scope in self.listed_scopes(None)? {
            for note in scope.notes {
                if titles.len() >= max {
                    return Ok(titles);
                }
                titles.push(ListedNote {
                    updated_at: modified(&scope.dir.join(&note.file)),
                    scope: scope.key.clone(),
                    path: scope.path.clone(),
                    id: note.id,
                    title: note.title,
                });
            }
        }
        Ok(titles)
    }

    /// The notes changed last with their texts, newest first (a note without a time last, ties by
    /// scope and ID): of the first `max` listed notes, the first `count` that `keep` accepts and
    /// whose file can be read. Read only, as [`Self::search`] reads: the indexes as they were last
    /// written, the files outside every lock and within the search's byte budget, so a scope lock
    /// another program holds delays nothing and a file the index does not know is neither shown
    /// nor adopted (the quick search's empty field, ADR 0017). A file that cannot be read right
    /// now (removed meanwhile, too large, not UTF-8) is left out.
    pub fn recent_texts(
        &self,
        max: usize,
        count: usize,
        mut keep: impl FnMut(&ListedNote) -> bool,
    ) -> Result<Vec<(ListedNote, String)>, NotesError> {
        let mut listed: Vec<(ListedNote, PathBuf)> = Vec::new();
        'scopes: for scope in self.listed_scopes(None)? {
            for note in scope.notes {
                if listed.len() >= max {
                    break 'scopes;
                }
                let file = scope.dir.join(&note.file);
                listed.push((
                    ListedNote {
                        updated_at: modified(&file),
                        scope: scope.key.clone(),
                        path: scope.path.clone(),
                        id: note.id,
                        title: note.title,
                    },
                    file,
                ));
            }
        }
        listed.sort_by(|(a, _), (b, _)| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.scope.cmp(&b.scope))
                .then_with(|| a.id.cmp(&b.id))
        });
        let mut budget = MAX_SEARCH_BYTES;
        let mut found = Vec::with_capacity(count.min(listed.len()));
        for (note, file) in listed {
            if found.len() >= count || budget == 0 {
                break;
            }
            if !keep(&note) {
                continue;
            }
            if let ScanRead::Text(text) = read_within(&file, None, &mut budget) {
                found.push((note, text));
            }
        }
        Ok(found)
    }

    /// Reads the listed notes of `only` (or of every scope) one after the other, outside the lock,
    /// as the search does, and hands each one's text and [`content_version`] to `visit` until it
    /// answers `false`. At most as many files and bytes as a search reads; files above
    /// [`MAX_NOTE_BYTES`] or not UTF-8 are skipped ([`read_within`]). Answers whether every note
    /// was read.
    pub fn scan_texts(
        &self,
        only: Option<&[String]>,
        visit: impl FnMut(&ListedNote, &str, String) -> bool,
    ) -> Result<bool, NotesError> {
        self.scan_texts_until(only, || false, visit)
    }

    /// As [`Self::scan_texts`], but `cancelled` is asked before every file is read, also before
    /// one that would be skipped, so a scan that was replaced stops at once. A cancelled scan
    /// answers `true` like one `visit` ended.
    pub fn scan_texts_until(
        &self,
        only: Option<&[String]>,
        cancelled: impl Fn() -> bool,
        mut visit: impl FnMut(&ListedNote, &str, String) -> bool,
    ) -> Result<bool, NotesError> {
        let mut files = 0usize;
        let mut budget = MAX_SEARCH_BYTES;
        for scope in self.listed_scopes(only)? {
            for note in scope.notes {
                if cancelled() {
                    return Ok(true);
                }
                if files >= MAX_SEARCH_FILES || budget == 0 {
                    return Ok(false);
                }
                files += 1;
                let file = scope.dir.join(&note.file);
                let ScanRead::Text(text) = read_within(&file, None, &mut budget) else {
                    continue;
                };
                let version = content_version(text.as_bytes());
                let listed = ListedNote {
                    updated_at: modified(&file),
                    scope: scope.key.clone(),
                    path: scope.path.clone(),
                    id: note.id,
                    title: note.title,
                };
                if !visit(&listed, &text, version) {
                    return Ok(true);
                }
            }
        }
        Ok(true)
    }

    /// The scope and ID of every note listed now, also of one whose file is not there; `None`
    /// while the notes folder itself is missing.
    pub fn listed_ids(&self) -> Result<Option<HashSet<(String, String)>>, NotesError> {
        if !self.root.is_dir() {
            return Ok(None);
        }
        Ok(Some(
            self.listed_scopes(None)?
                .into_iter()
                .flat_map(|scope| {
                    let key = scope.key;
                    scope
                        .notes
                        .into_iter()
                        .map(move |note| (key.clone(), note.id))
                })
                .collect(),
        ))
    }

    /// As [`Self::scan_texts`] over every scope, but a note's text is read only when `visit` asks
    /// for it (ADR 0024): `visit` gets the note, the cheap state of its file ([`state_of`]: its
    /// modification time and length) and a way to read its text, so a caller that keeps what it
    /// learned per state reads only the files changed since. The byte budget counts the bytes
    /// read ([`read_within`]); a file too large or not UTF-8 reads as [`ScanRead::Unreadable`],
    /// one that could not be read this time, or is no longer in the state handed to `visit`, as
    /// [`ScanRead::Skipped`]. So whatever the read answers belongs to that state. Answers whether
    /// every note was looked at.
    pub fn scan_stamped(
        &self,
        visit: impl FnMut(&ListedNote, &str, &mut dyn FnMut() -> ScanRead) -> bool,
    ) -> Result<bool, NotesError> {
        self.scan_stamped_within(None, visit)
    }

    /// [`Self::scan_stamped`] with its byte budget given, for a test of what lies beyond it.
    pub(crate) fn scan_stamped_within(
        &self,
        budget: Option<usize>,
        mut visit: impl FnMut(&ListedNote, &str, &mut dyn FnMut() -> ScanRead) -> bool,
    ) -> Result<bool, NotesError> {
        let mut files = 0usize;
        let mut budget = budget.unwrap_or(MAX_SEARCH_BYTES);
        for scope in self.listed_scopes(None)? {
            for note in scope.notes {
                if files >= MAX_SEARCH_FILES || budget == 0 {
                    return Ok(false);
                }
                files += 1;
                let file = scope.dir.join(&note.file);
                let Some(stamp) = state_of(&file) else {
                    continue;
                };
                let listed = ListedNote {
                    updated_at: modified(&file),
                    scope: scope.key.clone(),
                    path: scope.path.clone(),
                    id: note.id,
                    title: note.title,
                };
                let mut read = || read_within(&file, Some(&stamp), &mut budget);
                if !visit(&listed, &stamp, &mut read) {
                    return Ok(true);
                }
            }
        }
        Ok(true)
    }

    /// Case-insensitive substring search in titles and contents of all scopes, read only (no
    /// folder is synced or rewritten). Files above [`MAX_NOTE_BYTES`] or not UTF-8 are skipped
    /// ([`read_within`]). Title hits come first, then by modification time, newest first. An image
    /// is found by its alternative text, never by its address (ADR 0038).
    pub fn search(&self, query: &str) -> Result<Vec<SearchHit>, NotesError> {
        self.search_where(query, || false, |_| true)
    }

    /// As [`Self::search`], but a note that matches the text is kept only when `keep` says so for
    /// its content, and that before the hits are cut to [`MAX_SEARCH_RESULTS`], so a note that
    /// passes is found however many others hold the text. `cancelled` is asked before every file
    /// is read; a cancelled search answers no hits. The content is read where the search reads
    /// it, bounded and outside the lock (the `has:tasks` filter, ADR 0025).
    pub fn search_where(
        &self,
        query: &str,
        cancelled: impl Fn() -> bool,
        keep: impl FnMut(&str) -> bool,
    ) -> Result<Vec<SearchHit>, NotesError> {
        self.search_in(query, true, cancelled, keep)
    }

    /// As [`Self::search`] without the text of images: what leaves the app (the local channel,
    /// ADR 0051).
    pub fn search_written(&self, query: &str) -> Result<Vec<SearchHit>, NotesError> {
        self.search_in(query, false, || false, |_| true)
    }

    fn search_in(
        &self,
        query: &str,
        images: bool,
        cancelled: impl Fn() -> bool,
        mut keep: impl FnMut(&str) -> bool,
    ) -> Result<Vec<SearchHit>, NotesError> {
        let Some(query) = validate_query(query)? else {
            return Ok(Vec::new());
        };
        // Only the metadata is read under the lock; the files are read afterwards, so a long
        // search never blocks saving a note.
        let scopes = {
            let _guard = lock(&self.guard);
            let keys = match scope_keys(&self.root) {
                Ok(keys) => keys,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
                Err(error) => return Err(io_error(&self.root)(error)),
            };
            keys.into_iter()
                .filter_map(|key| {
                    let dir = self.root.join(&key);
                    if !is_plain_dir(&dir) {
                        return None;
                    }
                    let (path, notes) = self.scope_notes(&key, &dir)?;
                    let path = if key == GENERAL_KEY { None } else { path };
                    Some((key, dir, path, notes))
                })
                .collect::<Vec<_>>()
        };
        let mut hits: Vec<(bool, SearchHit)> = Vec::new();
        let mut files = 0usize;
        let mut budget = MAX_SEARCH_BYTES;
        'scopes: for (key, dir, path, notes) in scopes {
            for note in notes {
                if cancelled() {
                    return Ok(Vec::new());
                }
                if files >= MAX_SEARCH_FILES || budget == 0 {
                    break 'scopes;
                }
                files += 1;
                let file = dir.join(&note.file);
                let ScanRead::Text(content) = read_within(&file, None, &mut budget) else {
                    continue;
                };
                let in_title = note.title.to_lowercase().contains(&query);
                // What is searched is what the excerpt is cut from, so its place is right.
                let shown = without_images(&content);
                let lower = shown.to_lowercase();
                let mut image = None;
                if !in_title && !lower.contains(&query) {
                    if images {
                        image = self.image_excerpt(&dir, &content, &query);
                    }
                    if image.is_none() {
                        continue;
                    }
                }
                if !keep(&content) {
                    continue;
                }
                hits.push((
                    in_title,
                    SearchHit {
                        folder_key: key.clone(),
                        path: path.clone(),
                        id: note.id,
                        title: note.title,
                        from_image: image.is_some(),
                        excerpt: image.unwrap_or_else(|| excerpt_in(&shown, &lower, &query)),
                        updated_at: modified(&file),
                    },
                ));
            }
        }
        hits.sort_by(|(a_title, a), (b_title, b)| {
            b_title
                .cmp(a_title)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
        Ok(hits
            .into_iter()
            .take(MAX_SEARCH_RESULTS)
            .map(|(_, hit)| hit)
            .collect())
    }

    /// Folder of the scope, for opening it in the file manager: created if needed while the store
    /// may write; read only, the scope's folder if it exists, else the notes root.
    pub fn folder_dir(&self, folder: &NoteFolder) -> Result<PathBuf, NotesError> {
        let _guard = lock(&self.guard);
        if !self.writable() {
            let dir = self.root.join(folder_key(folder)?);
            return Ok(if is_plain_dir(&dir) {
                dir
            } else {
                self.root.clone()
            });
        }
        let opened = self
            .open(folder, true, Hold::WhileSyncing)?
            .ok_or(NotesError::InvalidFolder("cannot be created"))?;
        Ok(opened.dir.clone())
    }

    /// The folder of an existing scope, for reading a file beside its notes (`images.rs`): nothing
    /// is synced, made or locked. `None` when it does not exist or is a link.
    pub(crate) fn scope_dir(&self, folder: &NoteFolder) -> Result<Option<PathBuf>, NotesError> {
        let dir = self.root.join(folder_key(folder)?);
        Ok(is_plain_dir(&dir).then_some(dir))
    }

    /// Runs `write` with the folder of the scope while its lock is held, for a file beside the notes
    /// (`images.rs`). The scope is made if needed, as for a new note; an unreadable `folder.json`
    /// does not stop it, since the index is not touched. [`NotesError::ReadOnly`] while read only.
    pub(crate) fn with_scope_locked<T, E: From<NotesError>>(
        &self,
        folder: &NoteFolder,
        write: impl FnOnce(&Path) -> Result<T, E>,
    ) -> Result<T, E> {
        self.check_writable()?;
        let _guard = lock(&self.guard);
        // The scope lock stays with `opened` until this returns.
        let opened = self
            .open(folder, true, Hold::ForText)?
            .ok_or(NotesError::InvalidFolder("cannot be created"))?;
        write(&opened.dir)
    }

    /// One-time move from the German folder names (`allgemein/`, `.papierkorb/`) to the current
    /// ones, exactly as Hangar does it on startup; idempotent. Every step is a rename within the
    /// notes folder, nothing is overwritten, and only folders that are empty afterwards are
    /// removed. Errors are logged and never stop the app. Does nothing while read only.
    pub fn migrate_legacy_layout(&self) {
        if !self.writable() {
            return;
        }
        let _guard = lock(&self.guard);
        let Ok(entries) = fs::read_dir(&self.root) else {
            return;
        };
        let dirs: Vec<PathBuf> = entries
            .take(MAX_DIR_ENTRIES)
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| is_folder_key(n) || n == LEGACY_GENERAL_KEY)
            })
            .map(|e| e.path())
            .filter(|p| is_plain_dir(p))
            .collect();
        let take_lock = |dir: &Path| lock_scope(dir, self.lock_wait);
        // Trash first, so that merging the General area below already finds `.trash` on both sides.
        // A scope's trash moves under that scope's lock (contract "notes-shared 1"); a scope whose
        // lock cannot be had is skipped and tried again on the next start. The legacy General
        // folder is no scope of the contract: nobody but a migration writes there.
        for dir in dirs {
            let old = dir.join(LEGACY_TRASH_DIR);
            if !present(&old) {
                continue;
            }
            let is_scope = dir
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(is_folder_key);
            let held = if is_scope {
                match take_lock(&dir) {
                    Ok(held) => Some(held),
                    Err(error) => {
                        log_migration_error(&dir.join(SCOPE_LOCK_FILE), &error);
                        continue;
                    }
                }
            } else {
                None
            };
            if let Err(error) = move_dir(&old, &dir.join(TRASH_DIR)) {
                log_migration_error(&old, &error);
            }
            drop(held);
        }
        let old = self.root.join(LEGACY_GENERAL_KEY);
        if let Err(error) = migrate_general(&old, &self.root.join(GENERAL_KEY), take_lock) {
            log_migration_error(&old, &error);
        }
    }
}

#[cfg(test)]
mod tests {
    //! Hangar's tests of `notes.rs`, ported (the cases and expected values unchanged), plus the
    //! read-only mode and the byte format.
    use super::*;

    struct TempNotes(NotesStore, crate::test_support::TempDir);

    impl TempNotes {
        fn new(name: &str) -> Self {
            let dir = crate::test_support::TempDir::new(&format!("notes-{name}"));
            let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
            Self(store, dir)
        }

        fn read_only(&self) -> NotesStore {
            NotesStore::new(self.0.root(), Arc::new(AtomicBool::new(false)))
        }
    }

    fn project() -> NoteFolder {
        let path = if cfg!(windows) {
            r"C:\Users\Test User\Project"
        } else {
            "/home/test/Project"
        };
        NoteFolder::at(path)
    }

    fn general() -> NoteFolder {
        NoteFolder::general()
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Every file below `dir` with its bytes, to prove that nothing changed.
    fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        snapshot_except(dir, &[])
    }

    /// [`snapshot`] without the files named in `skip` (a held lock file cannot be read on
    /// Windows).
    fn snapshot_except(dir: &Path, skip: &[&str]) -> Vec<(PathBuf, Vec<u8>)> {
        let mut all = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(next) = stack.pop() {
            for entry in fs::read_dir(&next).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if !skip.iter().any(|name| entry.file_name() == *name) {
                    all.push((path.clone(), fs::read(&path).unwrap()));
                }
            }
        }
        all.sort();
        all
    }

    /// ADR 0038: the hash in an image's address is no text of the person.
    #[test]
    fn a_search_never_finds_or_shows_an_image_address() {
        let notes = TempNotes::new("image-search");
        let id = notes.0.create_note(&general(), "Trip").unwrap();
        let link = format!("![Ålesund harbor](assets/{}.png)", "a3f0".repeat(16));
        let text = format!(
            "{}{link}{} marker-end",
            "İ word ".repeat(30),
            link.repeat(20)
        );
        notes.0.write_note(&general(), &id, &text).unwrap();
        for query in ["a3f", "assets", ".png", "assets/a3f0"] {
            assert!(notes.0.search(query).unwrap().is_empty(), "{query}");
        }
        for query in ["ÅLESUND", "marker-end", "trip"] {
            let hits = notes.0.search(query).unwrap();
            assert_eq!(hits.len(), 1, "{query}");
            let excerpt = &hits[0].excerpt;
            assert!(
                !excerpt.contains("a3f") && !excerpt.contains("assets"),
                "{excerpt}"
            );
            if query != "trip" {
                assert!(
                    excerpt.to_lowercase().contains(&query.to_lowercase()),
                    "{excerpt}"
                );
            }
        }
        assert_eq!(excerpt(&link, ""), "Ålesund harbor");
    }

    #[test]
    fn folder_key_is_stable_and_normalized() {
        assert_eq!(folder_key(&general()).unwrap(), GENERAL_KEY);
        let key = folder_key(&project()).unwrap();
        assert_eq!(key.len(), 32);
        assert!(key.bytes().all(|b| b.is_ascii_hexdigit()));
        let same = |p: &str| folder_key(&NoteFolder::at(p)).unwrap();
        if cfg!(windows) {
            let base = same(r"C:\Users\Test User\Project");
            for variant in [
                r"c:\users\test user\project",
                r"C:\Users\Test User\Project\",
                "C:/Users/Test User/Project",
                r"C:\Users\.\Test User\\Project",
                r"\\?\C:\Users\Test User\Project",
            ] {
                assert_eq!(same(variant), base, "{variant}");
            }
            assert_ne!(same(r"C:\Users\Test User\Project2"), base);
            assert_ne!(same(r"D:\Users\Test User\Project"), base);
            assert_eq!(same(r"\\Server\Share\x"), same(r"\\?\UNC\server\share\X"));
            // Known value, computed independently (Python hashlib): SHA-256 of "c:\x", 16 bytes.
            assert_eq!(same(r"C:\x"), "6e6ef9e1f001ea8d5164e716aaf511bf");
        } else {
            let base = same("/home/test/Project");
            assert_eq!(same("/home/test/Project/"), base);
            assert_eq!(same("/home//test/./Project"), base);
            // Unix is case-sensitive.
            assert_ne!(same("/home/test/project"), base);
        }
        // Known value: the key must never change between versions.
        let fixed = if cfg!(windows) { r"C:\x" } else { "/x" };
        let expected: String = Sha256::digest(normalize_path(Path::new(fixed)).as_bytes())
            .iter()
            .take(16)
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(same(fixed), expected);
        assert_eq!(
            normalize_path(Path::new(fixed)),
            if cfg!(windows) { r"c:\x" } else { "/x" }
        );
        for bad in ["", "relative\\folder", "relative/folder"] {
            assert!(matches!(
                folder_key(&NoteFolder::at(bad)),
                Err(NotesError::InvalidFolder(_))
            ));
        }
    }

    #[test]
    fn titles_become_safe_file_names() {
        assert_eq!(file_stem("Ideas"), "Ideas");
        assert_eq!(file_stem("a/b\\c:d*e?f\"g<h>i|j"), "a_b_c_d_e_f_g_h_i_j");
        assert_eq!(file_stem("../../etc/passwd"), "_.._.._etc_passwd");
        assert_eq!(file_stem("..."), FALLBACK_STEM);
        assert_eq!(file_stem("End. . "), "End");
        assert_eq!(file_stem(".hidden"), "_.hidden");
        assert_eq!(file_stem("CON"), "_CON");
        assert_eq!(file_stem("nul.txt"), "_nul.txt");
        assert_eq!(file_stem("Com1 "), "_Com1");
        assert_eq!(file_stem("CONSOLE"), "CONSOLE");
        assert_eq!(file_stem("line\ttwo"), "line_two");
        assert_eq!(file_stem(&"ä".repeat(300)).chars().count(), MAX_STEM_CHARS);
        assert_eq!(file_stem("Café äöü 😀"), "Café äöü 😀");
        assert!(validate_title("  ").is_err());
        assert!(validate_title("a\nb").is_err());
        assert!(validate_title(&"x".repeat(MAX_TITLE_CHARS + 1)).is_err());
        assert_eq!(validate_title("  Title ").unwrap(), "Title");
    }

    /// One naming rule for notes and export (security review L2): invisible characters never
    /// reach a file name or a new title, and every name Windows reserves for a device gets a `_`
    /// in front, superscript digits and the console names included.
    #[test]
    fn names_follow_the_shared_rule() {
        for (title, stem) in [
            ("a\u{202E}dm", "adm"),
            ("\u{200B}CON", "_CON"),
            ("Plan\u{FEFF}\u{2066}", "Plan"),
            ("\u{200B}\u{200D}", FALLBACK_STEM),
            ("COM\u{B9}", "_COM\u{B9}"),
            ("com\u{B2}.txt", "_com\u{B2}.txt"),
            ("LPT\u{B3}. .", "_LPT\u{B3}"),
            ("conin$", "_conin$"),
            ("CONOUT$ .log", "_CONOUT$ .log"),
            ("CONOUT$x", "CONOUT$x"),
            ("COM\u{B9}0", "COM\u{B9}0"),
        ] {
            assert_eq!(file_stem(title), stem, "{title:?}");
        }
        // A new title loses its invisible characters the way it loses its outer white space;
        // nothing left is no title.
        assert_eq!(validate_title(" a\u{202E}b\u{200B} ").unwrap(), "ab");
        assert!(validate_title("\u{200B}\u{FEFF}").is_err());
        // An emoji sequence is a title and a file name of its own, not three loose emoji.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(validate_title(family).unwrap(), family);
        assert_eq!(file_stem(&format!("{family}\u{202E}")), family);
        assert_eq!(file_stem("ad\u{200D}min"), "admin");
        // A cut at the length limit never leaves a joiner at the end of the name.
        let start = "a".repeat(MAX_STEM_CHARS - 2);
        let cut = format!("{start}\u{1F468}\u{200D}\u{1F4BB}");
        // Nor half of an emoji made of several characters.
        assert_eq!(file_stem(&cut), start);
        assert_eq!(validate_title("COM\u{B9}").unwrap(), "COM\u{B9}");
    }

    /// A file Hangar wrote under a name the rule would never create stays listed and readable;
    /// only the title shown drops the invisible characters.
    #[test]
    fn existing_files_with_invisible_names_stay_readable() {
        let t = TempNotes::new("invisible");
        let folder = project();
        t.0.create_note(&folder, "own").unwrap();
        let dir = t.0.root().join(folder_key(&folder).unwrap());
        let name = "a\u{200B}b\u{202E}c.md";
        fs::write(dir.join(name), "marker-kept-81e").unwrap();
        let notes = t.0.list_notes(&folder).unwrap();
        let adopted = notes.iter().find(|n| n.title == "abc").unwrap();
        assert_eq!(
            t.0.read_note(&folder, &adopted.id).unwrap(),
            "marker-kept-81e"
        );
        assert!(dir.join(name).is_file());
        // Renaming it gives a file name without them.
        t.0.rename_note(&folder, &adopted.id, "x\u{200B}y").unwrap();
        assert!(dir.join("xy.md").is_file());
        assert!(!dir.join(name).exists());
    }

    #[test]
    fn untitled_titles_take_the_smallest_free_number() {
        let existing = vec![
            "Notiz 1".to_owned(),
            "notiz 3".to_owned(),
            "Plan".to_owned(),
        ];
        assert_eq!(untitled_title("Notiz", &existing), "Notiz 2");
        assert_eq!(untitled_title("Note", &[]), "Note 1");
    }

    #[test]
    fn create_write_read_rename_delete() {
        let t = TempNotes::new("crud");
        let folder = project();
        assert!(t.0.list_notes(&folder).unwrap().is_empty());
        let id = t.0.create_note(&folder, "Ideas").unwrap();
        assert!(check_id(&id).is_ok());
        let text = "# Ideas\n\n- äöü 😀\r\n";
        t.0.write_note(&folder, &id, text).unwrap();
        assert_eq!(t.0.read_note(&folder, &id).unwrap(), text);

        let dir = t.0.root().join(folder_key(&folder).unwrap());
        assert_eq!(fs::read_to_string(dir.join("Ideas.md")).unwrap(), text);

        // The same title gets its own file name, even with different casing.
        let second = t.0.create_note(&folder, "ideas").unwrap();
        assert!(dir.join("ideas (2).md").is_file());

        t.0.rename_note(&folder, &id, "Plan: Q4/2026").unwrap();
        assert!(!dir.join("Ideas.md").exists());
        assert!(dir.join("Plan_ Q4_2026.md").is_file());
        assert_eq!(t.0.read_note(&folder, &id).unwrap(), text);
        // Changing only the case works on Windows as well.
        t.0.rename_note(&folder, &second, "IDEAS (2)").unwrap();

        let notes = t.0.list_notes(&folder).unwrap();
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].id, id);
        assert_eq!(notes[0].title, "Plan: Q4/2026");
        assert_eq!(notes[1].title, "IDEAS (2)");
        assert!(notes[0].updated_at.is_some());

        t.0.delete_note(&folder, &id).unwrap();
        assert!(matches!(
            t.0.read_note(&folder, &id),
            Err(NotesError::UnknownNote)
        ));
        let trash: Vec<_> = names(&dir.join(TRASH_DIR))
            .into_iter()
            .filter(|name| name != TRASH_META_FILE)
            .collect();
        assert_eq!(trash.len(), 1);
        assert!(trash[0].ends_with("-Plan_ Q4_2026.md"));
        // The trash does not show up as a note.
        assert_eq!(t.0.list_notes(&folder).unwrap().len(), 1);
    }

    #[test]
    fn the_files_are_byte_for_byte_hangars_format() {
        let t = TempNotes::new("format");
        let folder = project();
        let id = t.0.create_note(&folder, "Plan").unwrap();
        let dir = t.0.root().join(folder_key(&folder).unwrap());
        let path = serde_json::to_string(folder.path.as_ref().unwrap()).unwrap();
        let expected = format!(
            "{{\n  \"version\": 1,\n  \"path\": {path},\n  \"notes\": [\n    {{\n      \"id\": \"{id}\",\n      \"title\": \"Plan\",\n      \"file\": \"Plan.md\",\n      \"order\": 0\n    }}\n  ]\n}}"
        );
        assert_eq!(fs::read_to_string(dir.join(META_FILE)).unwrap(), expected);
        t.0.delete_note(&folder, &id).unwrap();
        let trash: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join(TRASH_DIR).join(TRASH_META_FILE)).unwrap())
                .unwrap();
        let item = &trash["items"][0];
        let mut fields: Vec<&str> = item
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        fields.sort_unstable();
        assert_eq!(fields, ["deletedAt", "file", "id", "title"]);
        assert_eq!(trash["version"], 1);
        // The General area records `null` as its path.
        t.0.create_note(&general(), "x").unwrap();
        let general_meta: serde_json::Value = serde_json::from_slice(
            &fs::read(t.0.root().join(GENERAL_KEY).join(META_FILE)).unwrap(),
        )
        .unwrap();
        assert!(general_meta["path"].is_null());
    }

    /// Amendment: fields Hangar Note does not know survive every rewrite, at the top of both
    /// index files and in their entries, and the note keeps its ID.
    #[test]
    fn unknown_fields_survive_a_rewrite() {
        let t = TempNotes::new("unknown-field");
        let folder = general();
        let id = t.0.create_note(&folder, "a").unwrap();
        let gone = t.0.create_note(&folder, "gone").unwrap();
        t.0.delete_note(&folder, &gone).unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let meta_path = dir.join(META_FILE);
        let trash_path = dir.join(TRASH_DIR).join(TRASH_META_FILE);
        let read =
            |path: &Path| -> Value { serde_json::from_slice(&fs::read(path).unwrap()).unwrap() };
        let mut meta = read(&meta_path);
        meta["notes"][0]["color"] = "mint".into();
        meta["notes"][0]["pinned"] = serde_json::json!({ "since": 3 });
        meta["sortMode"] = "manual".into();
        fs::write(&meta_path, serde_json::to_vec_pretty(&meta).unwrap()).unwrap();
        let mut trash = read(&trash_path);
        trash["items"][0]["reason"] = "marker-reason-3e1".into();
        trash["retentionDays"] = 30.into();
        fs::write(&trash_path, serde_json::to_vec_pretty(&trash).unwrap()).unwrap();

        // Every change that rewrites the files: a new note, a rename, a delete and a restore.
        let notes = t.0.list_notes(&folder).unwrap();
        assert_eq!(notes[0].id, id, "the ID stays");
        t.0.create_note(&folder, "b").unwrap();
        t.0.rename_note(&folder, &id, "a renamed").unwrap();
        let other = t.0.create_note(&folder, "c").unwrap();
        t.0.delete_note(&folder, &other).unwrap();
        t.0.restore_note(&folder, &other).unwrap();

        let meta = read(&meta_path);
        assert_eq!(meta["sortMode"], "manual");
        let entry = meta["notes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id.as_str())
            .unwrap();
        assert_eq!(entry["title"], "a renamed");
        assert_eq!(entry["color"], "mint");
        assert_eq!(entry["pinned"]["since"], 3);
        let trash = read(&trash_path);
        assert_eq!(trash["retentionDays"], 30);
        assert_eq!(trash["items"][0]["id"], gone.as_str());
        assert_eq!(trash["items"][0]["reason"], "marker-reason-3e1");
        // The known fields still come first, in Hangar's order.
        let text = fs::read_to_string(&meta_path).unwrap();
        let at = |key: &str| text.find(&format!("\"{key}\"")).unwrap();
        assert!(
            at("version") < at("path") && at("path") < at("notes") && at("notes") < at("sortMode")
        );
    }

    #[test]
    fn limits_and_errors() {
        let t = TempNotes::new("limits");
        let folder = general();
        let id = t.0.create_note(&folder, "a").unwrap();
        let max = "x".repeat(MAX_NOTE_BYTES);
        t.0.write_note(&folder, &id, &max).unwrap();
        assert!(matches!(
            t.0.write_note(&folder, &id, &format!("{max}x")),
            Err(NotesError::TooLarge { .. })
        ));
        assert_eq!(t.0.read_note(&folder, &id).unwrap().len(), MAX_NOTE_BYTES);
        for bad in ["", "../folder", "x"] {
            assert!(matches!(
                t.0.read_note(&folder, bad),
                Err(NotesError::InvalidId)
            ));
        }
        let unknown = new_id();
        assert!(matches!(
            t.0.write_note(&folder, &unknown, "x"),
            Err(NotesError::UnknownNote)
        ));
        // Scope without notes: reading reports "not found", listing returns nothing.
        assert!(t.0.list_notes(&project()).unwrap().is_empty());
        assert!(matches!(
            t.0.read_note(&project(), &unknown),
            Err(NotesError::UnknownNote)
        ));
        assert!(matches!(
            t.0.create_note(&folder, " "),
            Err(NotesError::InvalidTitle(_))
        ));
        // Error texts never contain the content.
        let secret = "marker-secret-71b";
        let error =
            t.0.write_note(&folder, &id, &format!("{secret}{max}"))
                .unwrap_err();
        assert!(!error.to_string().contains(secret));
    }

    #[test]
    fn sync_with_files_added_from_outside() {
        let t = TempNotes::new("sync");
        let folder = project();
        let id = t.0.create_note(&folder, "own").unwrap();
        let dir = t.0.root().join(folder_key(&folder).unwrap());
        fs::write(dir.join("From outside.md"), "hello").unwrap();
        fs::write(dir.join("not-markdown.txt"), "x").unwrap();
        fs::remove_file(dir.join("own.md")).unwrap();
        let notes = t.0.list_notes(&folder).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title, "From outside");
        assert_ne!(notes[0].id, id);
        // The adopted ID stays stable.
        assert_eq!(t.0.list_notes(&folder).unwrap()[0].id, notes[0].id);
        assert_eq!(t.0.read_note(&folder, &notes[0].id).unwrap(), "hello");
    }

    /// A target that appears between the free-name check and the rename is never replaced: the
    /// move takes the next free name (security review L3).
    #[test]
    fn a_name_taken_during_the_move_is_skipped() {
        let t = TempNotes::new("race");
        let dir = t.1.path().join("race");
        fs::create_dir_all(&dir).unwrap();
        let from = dir.join("source.md");
        fs::write(&from, "marker-source-a17").unwrap();
        let mut picks = 0;
        let moved = move_to_free_name(&from, &dir, || {
            picks += 1;
            if picks == 1 {
                // Someone else writes the name right after it was found free.
                fs::write(dir.join("x.md"), "marker-other-3c5").unwrap();
                "x.md".to_owned()
            } else {
                free_name(&dir, "x.md")
            }
        })
        .unwrap();
        assert_eq!(moved, "x (2).md");
        assert_eq!(picks, 2);
        assert_eq!(
            fs::read_to_string(dir.join("x.md")).unwrap(),
            "marker-other-3c5"
        );
        assert_eq!(
            fs::read_to_string(dir.join("x (2).md")).unwrap(),
            "marker-source-a17"
        );
        // Bounded: a name that is always taken ends in an error, with the source untouched.
        fs::write(&from, "marker-source-a17").unwrap();
        let error = move_to_free_name(&from, &dir, || "x.md".to_owned()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&from).unwrap(), "marker-source-a17");
        assert_eq!(
            fs::read_to_string(dir.join("x.md")).unwrap(),
            "marker-other-3c5"
        );
    }

    /// Rename, delete and restore go through the move that never replaces and still carry the
    /// note's text.
    #[test]
    fn rename_delete_and_restore_still_move_the_file() {
        let t = TempNotes::new("noreplace");
        let folder = project();
        let id = t.0.create_note(&folder, "first").unwrap();
        t.0.write_note(&folder, &id, "marker-first-77a").unwrap();
        let dir = t.0.root().join(folder_key(&folder).unwrap());
        t.0.rename_note(&folder, &id, "Plan").unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("Plan.md")).unwrap(),
            "marker-first-77a"
        );
        t.0.delete_note(&folder, &id).unwrap();
        let restored = t.0.restore_note(&folder, &id).unwrap();
        assert_eq!(
            t.0.read_note(&folder, &restored).unwrap(),
            "marker-first-77a"
        );
    }

    #[test]
    fn broken_metadata_loses_no_notes() {
        let t = TempNotes::new("broken");
        let folder = project();
        let id = t.0.create_note(&folder, "important").unwrap();
        t.0.write_note(&folder, &id, "content").unwrap();
        let dir = t.0.root().join(folder_key(&folder).unwrap());
        // Valid JSON of an unknown version or shape (a newer Hangar's, perhaps) and a file far too
        // large: none is ever rewritten or set aside. (Content that is not JSON at all is set
        // aside: `an_index_that_is_not_json_is_set_aside_and_the_scope_works_again`.)
        for broken in [
            br#"{"version":2,"path":null,"notes":[]}"#.to_vec(),
            br#"{"notes":"marker-shape-5e1"}"#.to_vec(),
            b"[1, 2, 3]".to_vec(),
            vec![b' '; MAX_META_BYTES + 1],
        ] {
            fs::write(dir.join(META_FILE), &broken).unwrap();
            let notes = t.0.list_notes(&folder).unwrap();
            assert_eq!(notes.len(), 1);
            assert_eq!(notes[0].title, "important");
            let (text, version) = t.0.read_note_versioned(&folder, &notes[0].id).unwrap();
            assert_eq!(text, "content");
            // The text can still be saved; the index cannot be changed.
            t.0.write_note_checked(&folder, &notes[0].id, "content", Some(&version))
                .unwrap();
            for refused in [
                t.0.create_note(&folder, "new").map(drop),
                t.0.rename_note(&folder, &notes[0].id, "other"),
                t.0.delete_note(&folder, &notes[0].id),
            ] {
                assert_eq!(refused.unwrap_err().code(), "io");
            }
            assert_eq!(fs::read(dir.join(META_FILE)).unwrap(), broken);
            assert_eq!(names(&dir), [SCOPE_LOCK_FILE, META_FILE, "important.md"]);
            // None of these names the working folder, so the overview and the search cannot
            // place the scope; it still opens by its path.
            assert!(t.0.search("content").unwrap().is_empty());
        }
        // The broken JSON still names the path: the scope keeps its place in the overview.
        let path = serde_json::to_string(folder.path.as_ref().unwrap()).unwrap();
        fs::write(
            dir.join(META_FILE),
            format!("{{\"version\":1,\"path\":{path},\"notes\":7}}"),
        )
        .unwrap();
        let listed = t.0.list_folders().unwrap();
        assert_eq!(listed[1].path, folder.path);
        assert_eq!(listed[1].note_count, 1);
        assert_eq!(t.0.search("content").unwrap().len(), 1);
        // Once fixed, everything works again.
        fs::remove_file(dir.join(META_FILE)).unwrap();
        t.0.create_note(&folder, "new").unwrap();
    }

    /// A trash.json that is valid JSON of an unknown version or shape is never emptied: deleting
    /// and restoring still move the files, the list comes from the files, and the file keeps its
    /// bytes.
    #[test]
    fn a_broken_trash_index_is_not_rewritten() {
        for broken in [
            &br#"{"version":2,"items":[]}"#[..],
            &br#"{"items":"marker-shape-9d4"}"#[..],
        ] {
            let t = TempNotes::new("broken-trash");
            let folder = general();
            let gone = t.0.create_note(&folder, "gone").unwrap();
            t.0.delete_note(&folder, &gone).unwrap();
            let trash = t.0.root().join(GENERAL_KEY).join(TRASH_DIR);
            fs::write(trash.join(TRASH_META_FILE), broken).unwrap();
            let other = t.0.create_note(&folder, "other").unwrap();
            t.0.delete_note(&folder, &other).unwrap();
            let listed = t.0.list_trash(&folder).unwrap();
            assert_eq!(listed.len(), 2);
            let restored = t.0.restore_note(&folder, &listed[0].id).unwrap();
            assert!(t.0.read_note(&folder, &restored).is_ok());
            assert_eq!(t.0.list_trash(&folder).unwrap().len(), 1);
            assert_eq!(fs::read(trash.join(TRASH_META_FILE)).unwrap(), broken);
            assert!(!names(&trash).iter().any(|n| n.contains(".broken-")));
        }
    }

    /// Index contract of "notes-shared 1": a folder.json that is not JSON at all is set aside as
    /// `folder.json.broken-<millis>` under the scope lock, its notes stay listed from disk under
    /// the same IDs as before, a new index is written and the scope can be changed again. An
    /// existing `.broken-` file is never replaced.
    #[test]
    fn an_index_that_is_not_json_is_set_aside_and_the_scope_works_again() {
        let t = TempNotes::new("not-json");
        let folder = project();
        let id = t.0.create_note(&folder, "important").unwrap();
        t.0.write_note(&folder, &id, "content").unwrap();
        let dir = t.0.root().join(folder_key(&folder).unwrap());
        for (round, junk) in [&b"{ cut off"[..], b"", &[0xff, 0xfe, 0x00]]
            .iter()
            .enumerate()
        {
            fs::write(dir.join(META_FILE), junk).unwrap();
            // The read-only view and the overview see the notes from disk, under derived IDs.
            let seen = t.read_only().list_notes(&folder).unwrap();
            assert_eq!(seen.len(), round + 1);
            assert_eq!(fs::read(dir.join(META_FILE)).unwrap(), *junk);
            // The writable store sets the file aside and writes a new index with the same IDs.
            let notes = t.0.list_notes(&folder).unwrap();
            assert_eq!(notes, seen);
            let aside: Vec<String> = names(&dir)
                .into_iter()
                .filter(|n| n.starts_with("folder.json.broken-"))
                .collect();
            assert_eq!(aside.len(), round + 1, "{aside:?}");
            let kept: Vec<Vec<u8>> = aside
                .iter()
                .map(|n| fs::read(dir.join(n)).unwrap())
                .collect();
            assert!(kept.contains(&junk.to_vec()));
            assert!(matches!(
                NotesStore::read_meta(&dir),
                MetaRead::Read(meta) if meta.notes.len() == round + 1
                    && meta.path == folder.path
            ));
            // The index can be changed again.
            t.0.create_note(&folder, &format!("new {round}")).unwrap();
            assert_eq!(t.0.read_note(&folder, &notes[0].id).unwrap(), "content");
        }
    }

    /// The same for trash.json: not JSON is set aside, the deleted notes stay listed and can be
    /// restored, and a new record is written.
    #[test]
    fn a_trash_index_that_is_not_json_is_set_aside() {
        let t = TempNotes::new("not-json-trash");
        let folder = general();
        let gone = t.0.create_note(&folder, "gone").unwrap();
        t.0.write_note(&folder, &gone, "marker-trash-41c").unwrap();
        t.0.delete_note(&folder, &gone).unwrap();
        let trash = t.0.root().join(GENERAL_KEY).join(TRASH_DIR);
        fs::write(trash.join(TRASH_META_FILE), "{ broken").unwrap();
        // Read only: listed from the files, nothing moved.
        assert_eq!(t.read_only().list_trash(&folder).unwrap().len(), 1);
        assert_eq!(fs::read(trash.join(TRASH_META_FILE)).unwrap(), b"{ broken");

        let listed = t.0.list_trash(&folder).unwrap();
        assert_eq!(listed.len(), 1);
        let aside: Vec<String> = names(&trash)
            .into_iter()
            .filter(|n| n.starts_with("trash.json.broken-"))
            .collect();
        assert_eq!(aside.len(), 1);
        assert_eq!(fs::read(trash.join(&aside[0])).unwrap(), b"{ broken");
        assert!(!NotesStore::read_trash(&trash).broken);
        // A delete under the lock sets aside a new piece of junk as well, without replacing the
        // first copy, and records the note.
        fs::write(trash.join(TRASH_META_FILE), "not json either").unwrap();
        let other = t.0.create_note(&folder, "other").unwrap();
        t.0.delete_note(&folder, &other).unwrap();
        assert_eq!(
            names(&trash)
                .iter()
                .filter(|n| n.starts_with("trash.json.broken-"))
                .count(),
            2
        );
        assert_eq!(NotesStore::read_trash(&trash).items.len(), 1);
        // The earlier note's file is adopted again under the same derived ID.
        let both = t.0.list_trash(&folder).unwrap();
        assert_eq!(both.len(), 2);
        assert!(both.iter().any(|item| item.id == listed[0].id));
        let restored = t.0.restore_note(&folder, &listed[0].id).unwrap();
        assert_eq!(
            t.0.read_note(&folder, &restored).unwrap(),
            "marker-trash-41c"
        );
    }

    #[test]
    fn folder_overview() {
        let t = TempNotes::new("folders");
        let list = t.0.list_folders().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].folder_key, GENERAL_KEY);
        assert_eq!(list[0].path, None);
        assert_eq!(list[0].note_count, 0);

        t.0.create_note(&project(), "x").unwrap();
        t.0.create_note(&project(), "y").unwrap();
        t.0.create_note(&general(), "z").unwrap();
        // A scope without notes does not show up.
        let empty = NoteFolder::at(t.1.path().join("empty"));
        let gone = t.0.create_note(&empty, "gone").unwrap();
        t.0.delete_note(&empty, &gone).unwrap();

        let list = t.0.list_folders().unwrap();
        assert_eq!(list.len(), 2, "{list:?}");
        assert_eq!(list[0].folder_key, GENERAL_KEY);
        assert_eq!(list[0].note_count, 1);
        assert_eq!(list[1].path, project().path);
        assert_eq!(list[1].name.as_deref(), Some("Project"));
        assert_eq!(list[0].name, None);
        assert_eq!(list[1].note_count, 2);
        assert!(list[1].updated_at.is_some());
        let json = serde_json::to_value(&list[1]).unwrap();
        assert!(json["folderKey"].is_string());
        assert_eq!(json["name"], "Project");
        assert!(json["noteCount"].is_number());
        assert!(json.get("updatedAt").is_some());
        assert!(serde_json::to_value(&list[0]).unwrap()["name"].is_null());
        // The key of a scope leads back to its folder.
        assert_eq!(t.0.folder_for_key(&list[1].folder_key), Some(project()));
        assert_eq!(t.0.folder_for_key(GENERAL_KEY), Some(general()));
        assert_eq!(t.0.folder_for_key("../x"), None);
    }

    #[test]
    fn a_scope_is_named_after_its_folder() {
        let (project, root) = if cfg!(windows) {
            (r"C:\Users\Test User\My Project", r"C:\")
        } else {
            ("/home/test/My Project", "/")
        };
        assert_eq!(display_name(Path::new(project)), "My Project");
        assert_eq!(display_name(Path::new(root)), root);
    }

    // Contract "notes-shared 1" (ADR 0005): Hangar writes the same folder at the same time.

    /// What Hangar does under the contract: takes the scope lock, reads `folder.json`, changes it
    /// and writes it back. Here it holds the lock for a while in between.
    fn hangar_adds_an_entry(
        dir: &Path,
        file: &str,
        hold: Duration,
        locked: Option<std::sync::mpsc::Sender<()>>,
    ) {
        let _held = lock_scope(dir, SCOPE_LOCK_WAIT).unwrap();
        let path = dir.join(META_FILE);
        let mut meta: FolderMeta = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        if let Some(locked) = locked {
            locked.send(()).unwrap();
        }
        std::thread::sleep(hold);
        fs::write(dir.join(file), "from Hangar").unwrap();
        let order = meta.notes.iter().map(|n| n.order + 1).max().unwrap_or(0);
        meta.notes.push(NoteEntry::new(
            new_id(),
            file.trim_end_matches(".md").to_owned(),
            file.to_owned(),
            order,
        ));
        write_atomic(&path, &serde_json::to_vec_pretty(&meta).unwrap()).unwrap();
    }

    #[test]
    fn a_change_waits_for_hangars_lock_and_keeps_its_entry() {
        let t = TempNotes::new("shared-wait");
        t.0.create_note(&project(), "First").unwrap();
        let dir = t.0.root().join(folder_key(&project()).unwrap());
        let (taken, wait_taken) = std::sync::mpsc::channel();
        let hangar = {
            let dir = dir.clone();
            std::thread::spawn(move || {
                hangar_adds_an_entry(
                    &dir,
                    "From Hangar.md",
                    Duration::from_millis(300),
                    Some(taken),
                );
            })
        };
        // Hangar holds the lock and has read folder.json; this change must wait and read again.
        wait_taken.recv().unwrap();
        let started = Instant::now();
        let second = t.0.create_note(&project(), "Second").unwrap();
        hangar.join().unwrap();
        let notes = t.0.list_notes(&project()).unwrap();
        let titles: Vec<&str> = notes.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, ["First", "From Hangar", "Second"], "no entry lost");
        // The entry itself survived, not only its file (which would come back under a new ID).
        assert_eq!(notes[2].id, second);
        assert!(started.elapsed() >= Duration::from_millis(100), "it waited");
        assert!(dir.join(SCOPE_LOCK_FILE).is_file());
    }

    /// Two writers, each with a store of its own (as two programs), change the same scope at the
    /// same time: the scope lock serialises them, so no entry is lost.
    #[test]
    fn the_scope_lock_serialises_two_writers() {
        let t = TempNotes::new("shared-two");
        t.0.create_note(&project(), "Start").unwrap();
        let other = NotesStore::new(t.0.root(), Arc::new(AtomicBool::new(true)));
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let writers: Vec<_> = [("a", t.0.clone()), ("b", other)]
            .into_iter()
            .map(|(name, store)| {
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    for n in 0..15 {
                        let id = store
                            .create_note(&project(), &format!("{name} {n}"))
                            .unwrap();
                        if n % 5 == 0 {
                            store
                                .rename_note(&project(), &id, &format!("{name} {n} renamed"))
                                .unwrap();
                        }
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let notes = t.0.list_notes(&project()).unwrap();
        assert_eq!(notes.len(), 31, "{notes:?}");
        let dir = t.0.root().join(folder_key(&project()).unwrap());
        let files = names(&dir).into_iter().filter(|n| is_markdown(n)).count();
        assert_eq!(files, 31, "every file has its entry");
        for name in ["a", "b"] {
            assert!(notes
                .iter()
                .any(|n| n.title == format!("{name} 10 renamed")));
        }
    }

    #[test]
    fn a_held_lock_ends_in_a_storage_error_after_the_wait() {
        let t = TempNotes::new("shared-timeout");
        let id = t.0.create_note(&project(), "Kept").unwrap();
        let dir = t.0.root().join(folder_key(&project()).unwrap());
        let before = fs::read(dir.join(META_FILE)).unwrap();
        let quick = t.0.clone().with_lock_wait(Duration::from_millis(150));
        let held = lock_scope(&dir, SCOPE_LOCK_WAIT).unwrap();

        let started = Instant::now();
        let refused = quick.create_note(&project(), "New").unwrap_err();
        assert!(started.elapsed() >= Duration::from_millis(150));
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(refused.code(), "io", "{refused}");
        assert!(matches!(
            &refused,
            NotesError::Io { source, .. } if source.kind() == io::ErrorKind::TimedOut
        ));
        assert_eq!(
            quick
                .rename_note(&project(), &id, "Other")
                .unwrap_err()
                .code(),
            "io"
        );
        assert_eq!(quick.delete_note(&project(), &id).unwrap_err().code(), "io");
        // Writing a note's text takes the lock too (amendment 3); reading needs none.
        assert_eq!(
            quick
                .write_note(&project(), &id, "text")
                .unwrap_err()
                .code(),
            "io"
        );
        assert_eq!(quick.list_notes(&project()).unwrap().len(), 1);
        assert_eq!(quick.read_note(&project(), &id).unwrap(), "");
        assert_eq!(fs::read(dir.join(META_FILE)).unwrap(), before);
        assert!(!dir.join("New.md").exists());

        drop(held);
        quick.create_note(&project(), "New").unwrap();
        quick.write_note(&project(), &id, "text").unwrap();
    }

    #[test]
    fn a_read_only_store_takes_no_scope_lock() {
        let t = TempNotes::new("shared-read-only");
        t.0.create_note(&project(), "x").unwrap();
        let dir = t.0.root().join(folder_key(&project()).unwrap());
        fs::remove_file(dir.join(SCOPE_LOCK_FILE)).unwrap();
        // A file without an entry would make a writable store save.
        fs::write(dir.join("from outside.md"), "y").unwrap();
        assert_eq!(t.read_only().list_notes(&project()).unwrap().len(), 2);
        assert!(!dir.join(SCOPE_LOCK_FILE).exists());
    }

    /// Security review L1: a held scope lock cannot be deleted or renamed on Windows (no
    /// `FILE_SHARE_DELETE`). Where it can be (Unix), the lock notices that the path names another
    /// file now, drops the old one and takes the new one within the same wait, so two programs
    /// never both hold "the" lock.
    #[test]
    fn a_held_scope_lock_cannot_be_swapped_away() {
        let t = TempNotes::new("lock-identity");
        t.0.create_note(&general(), "x").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let path = dir.join(SCOPE_LOCK_FILE);
        let old = dir.join("lock-old");
        let mut tries = 0;
        let mut renamed = None;
        let held = lock_scope_with(&dir, SCOPE_LOCK_WAIT, &mut || {
            tries += 1;
            if tries == 1 {
                let removed = fs::remove_file(&path);
                renamed = Some(fs::rename(&path, &old));
                if cfg!(windows) {
                    assert!(removed.is_err(), "deleted while held");
                }
            }
        })
        .unwrap();
        let renamed = renamed.unwrap();
        if cfg!(windows) {
            assert!(renamed.is_err(), "renamed while held");
            assert_eq!(tries, 1);
        } else {
            // Deleted by the first step, so the rename found nothing: the lock was taken again
            // on the new file.
            assert_eq!(tries, 2);
        }
        assert!(crate::fsio::lock_file_matches(held._lock.file(), &path).unwrap());
        // The lock really is on the file the path names: nobody else gets it.
        let quick = lock_scope(&dir, Duration::from_millis(50)).unwrap_err();
        assert_eq!(quick.kind(), io::ErrorKind::TimedOut);
        drop(held);
        lock_scope(&dir, Duration::from_millis(50)).unwrap();
    }

    /// Security review L2: a scope lock with a second name (a hard link to a file elsewhere) is
    /// refused as a lock failure, storage code `io`; the other file is not touched.
    #[test]
    fn a_scope_lock_with_a_second_name_is_refused() {
        let t = TempNotes::new("lock-hardlink");
        t.0.create_note(&general(), "x").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        fs::remove_file(dir.join(SCOPE_LOCK_FILE)).unwrap();
        let foreign = t.1.path().join("foreign.txt");
        fs::write(&foreign, "marker-foreign-6f2").unwrap();
        fs::hard_link(&foreign, dir.join(SCOPE_LOCK_FILE)).unwrap();
        let refused = t.0.create_note(&general(), "y").unwrap_err();
        assert_eq!(refused.code(), "io", "{refused}");
        assert!(matches!(
            &refused,
            NotesError::Io { source, .. } if source.kind() == io::ErrorKind::InvalidData
        ));
        assert_eq!(fs::read(&foreign).unwrap(), b"marker-foreign-6f2");
        assert!(!dir.join("y.md").exists());
    }

    /// A scope lock that is a link (a symbolic link, also a dangling one, or a junction) is
    /// refused, and the open never creates the link's target.
    #[test]
    fn a_linked_scope_lock_is_never_followed() {
        let t = TempNotes::new("lock-link");
        t.0.create_note(&general(), "x").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let lock_path = dir.join(SCOPE_LOCK_FILE);
        fs::remove_file(&lock_path).unwrap();
        let target = t.1.path().join("target.txt");
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&target, &lock_path).is_ok();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&target, &lock_path).is_ok();
        if linked {
            // Dangling: following it would create the target.
            assert_eq!(t.0.create_note(&general(), "y").unwrap_err().code(), "io");
            assert!(!target.exists());
            fs::write(&target, "marker-target-0b7").unwrap();
            assert_eq!(t.0.create_note(&general(), "y").unwrap_err().code(), "io");
            assert_eq!(fs::read(&target).unwrap(), b"marker-target-0b7");
            fs::remove_file(&lock_path).unwrap();
        } else {
            eprintln!("no file symlinks without a privilege here; that half skipped");
        }
        let elsewhere = t.1.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        assert!(crate::test_support::make_dir_link(&elsewhere, &lock_path));
        assert_eq!(t.0.create_note(&general(), "y").unwrap_err().code(), "io");
        assert!(names(&elsewhere).is_empty());
        assert!(!dir.join("y.md").exists());
    }

    /// Opening a scope for writing removes stale temporary files of crashed atomic writes,
    /// exactly `.<name>.<pid>.<n>.tmp`, older than 10 minutes, regular files only, in the scope
    /// and its trash; nothing else.
    #[test]
    fn stale_temporary_files_are_swept_and_nothing_else() {
        let t = TempNotes::new("sweep");
        let folder = general();
        let gone = t.0.create_note(&folder, "gone").unwrap();
        t.0.delete_note(&folder, &gone).unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let trash = dir.join(TRASH_DIR);
        let old = SystemTime::now() - Duration::from_secs(11 * 60);
        let write_aged = |path: &Path, aged: bool| {
            fs::write(path, "marker-temp-c3a").unwrap();
            if aged {
                fs::File::options()
                    .write(true)
                    .open(path)
                    .unwrap()
                    .set_modified(old)
                    .unwrap();
            }
        };
        let swept = [
            dir.join(".gone.md.4711.3.tmp"),
            dir.join(".folder.json.1.22.tmp"),
            trash.join(".trash.json.99.0.tmp"),
        ];
        let kept = [
            dir.join(".young.md.4711.4.tmp"),
            dir.join(".x.md.pid.3.tmp"),
            dir.join(".x.md.1.tmp"),
            dir.join("..1.2.tmp"),
            dir.join("x.md.1.2.tmp"),
            dir.join("Old.tmp"),
            dir.join("keep.md"),
            dir.join(".x.md.1.2.tmp.bak"),
        ];
        for path in &swept {
            write_aged(path, true);
        }
        for path in &kept {
            write_aged(path, !path.ends_with(".young.md.4711.4.tmp"));
        }
        let folder_named_like_one = dir.join(".d.md.1.2.tmp");
        fs::create_dir_all(&folder_named_like_one).unwrap();
        // Read only, nothing goes.
        t.read_only().list_notes(&folder).unwrap();
        assert!(swept.iter().all(|p| p.exists()));

        // A fresh store, as after a start: this one swept the scope already when it was created
        // and does so at most once per ten minutes.
        let fresh = NotesStore::new(t.0.root(), Arc::new(AtomicBool::new(true)));
        fresh.create_note(&folder, "trigger").unwrap();
        for path in &swept {
            assert!(!path.exists(), "{path:?}");
        }
        for path in &kept {
            assert!(path.exists(), "{path:?}");
        }
        assert!(folder_named_like_one.is_dir());
    }

    #[test]
    fn a_write_with_a_stale_version_is_refused() {
        let t = TempNotes::new("shared-stale");
        let id = t.0.create_note(&project(), "Note").unwrap();
        let (_, read) = t.0.read_note_versioned(&project(), &id).unwrap();
        let path = t.0.note_path(&project(), &id).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        fs::write(&path, "Hangar's text").unwrap();
        let refused = t.0.write_note_checked(&project(), &id, "mine", Some(&read));
        assert!(matches!(refused, Err(NotesError::Changed)));
        assert_eq!(fs::read_to_string(&path).unwrap(), "Hangar's text");
        let (_, fresh) = t.0.read_note_versioned(&project(), &id).unwrap();
        t.0.write_note_checked(&project(), &id, "mine", Some(&fresh))
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
    }

    /// Amendment 3: the version is the content's hash, so a change of the same length that keeps
    /// the modification time (a coarse clock, a restored time stamp) is still a conflict, and a
    /// rewrite with the same bytes is none.
    #[test]
    fn the_version_is_the_hash_of_the_content() {
        let t = TempNotes::new("shared-hash");
        let id = t.0.create_note(&project(), "Note").unwrap();
        t.0.write_note(&project(), &id, "marker-aaaa").unwrap();
        let (_, read) = t.0.read_note_versioned(&project(), &id).unwrap();
        assert_eq!(read, content_version(b"marker-aaaa"));
        // Known value, computed independently (Python hashlib): SHA-256 of "abc".
        assert_eq!(
            content_version(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let path = t.0.note_path(&project(), &id).unwrap();
        let stamp = fs::metadata(&path).unwrap().modified().unwrap();
        fs::write(&path, "marker-bbbb").unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), stamp);
        let refused = t.0.write_note_checked(&project(), &id, "mine", Some(&read));
        assert!(matches!(refused, Err(NotesError::Changed)), "{refused:?}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "marker-bbbb");
        // The same bytes again (another program saved without a change): no conflict.
        fs::write(&path, "marker-aaaa").unwrap();
        t.0.write_note_checked(&project(), &id, "mine", Some(&read))
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
        // A file grown past the limit was never read by an editor: always a conflict.
        let (_, now) = t.0.read_note_versioned(&project(), &id).unwrap();
        fs::write(&path, "x".repeat(MAX_NOTE_BYTES + 1)).unwrap();
        assert!(matches!(
            t.0.write_note_checked(&project(), &id, "mine", Some(&now)),
            Err(NotesError::Changed)
        ));
    }

    /// Amendment 3: a note write waits for the scope lock and checks the hash only once it holds
    /// it, so Hangar's save under the lock is seen and not replaced.
    #[test]
    fn a_note_write_waits_for_hangars_lock_and_sees_its_save() {
        let t = TempNotes::new("shared-text-lock");
        let id = t.0.create_note(&project(), "Note").unwrap();
        let (_, read) = t.0.read_note_versioned(&project(), &id).unwrap();
        let dir = t.0.root().join(folder_key(&project()).unwrap());
        let path = t.0.note_path(&project(), &id).unwrap();
        let (taken, wait_taken) = std::sync::mpsc::channel();
        let hangar = {
            let (dir, path) = (dir.clone(), path.clone());
            std::thread::spawn(move || {
                let _held = lock_scope(&dir, SCOPE_LOCK_WAIT).unwrap();
                taken.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(250));
                write_atomic(&path, b"marker-hangar-6f2").unwrap();
            })
        };
        wait_taken.recv().unwrap();
        let started = Instant::now();
        let refused = t.0.write_note_checked(&project(), &id, "mine", Some(&read));
        assert!(started.elapsed() >= Duration::from_millis(100), "it waited");
        hangar.join().unwrap();
        assert!(matches!(refused, Err(NotesError::Changed)), "{refused:?}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "marker-hangar-6f2");
    }

    /// The notes area sends an empty version when it knows none (`typedBase` in `notes.ts`): that
    /// is refused like any wrong one, also for an empty file, never taken as "no version given".
    #[test]
    fn an_empty_expected_version_is_refused() {
        let t = TempNotes::new("shared-empty-version");
        for text in ["", "first"] {
            let id = t.0.create_note(&project(), "Note").unwrap();
            t.0.write_note(&project(), &id, text).unwrap();
            assert!(matches!(
                t.0.write_note_checked(&project(), &id, "other", Some("")),
                Err(NotesError::Changed)
            ));
            assert_eq!(t.0.read_note_versioned(&project(), &id).unwrap().0, text);
        }
    }

    /// The version a write returns is the hash of the bytes it wrote, and it is what the next read
    /// gives.
    #[test]
    fn a_write_returns_the_version_of_the_file_it_wrote() {
        let t = TempNotes::new("shared-written-version");
        let id = t.0.create_note(&project(), "Note").unwrap();
        let path = t.0.note_path(&project(), &id).unwrap();
        let mut expected = None;
        for text in ["first", "second, longer", "", "äöü 😀\r\n"] {
            let written =
                t.0.write_note_checked(&project(), &id, text, expected.as_deref())
                    .unwrap();
            assert_eq!(
                written,
                content_version(&fs::read(&path).unwrap()),
                "{text:?}"
            );
            assert_eq!(written.len(), 64);
            assert!(written
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
            let (read_text, read) = t.0.read_note_versioned(&project(), &id).unwrap();
            assert_eq!(
                (read_text.as_str(), read.as_str()),
                (text, written.as_str())
            );
            expected = Some(written);
        }
        // Its own write is no news for the poll.
        assert!(t.0.outside_changes().is_empty());
    }

    #[test]
    fn a_new_note_never_replaces_a_file_that_appeared() {
        let t = TempNotes::new("shared-create");
        let dir = t.1.path().join("scope");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Taken.md"), "Hangar's note").unwrap();
        let mut picks = vec!["Free.md".to_owned(), "Taken.md".to_owned()];
        let made = create_free_file(&dir, || picks.pop().unwrap()).unwrap();
        assert_eq!(made, "Free.md");
        assert_eq!(
            fs::read_to_string(dir.join("Taken.md")).unwrap(),
            "Hangar's note"
        );
        assert_eq!(fs::read(dir.join("Free.md")).unwrap(), b"");
    }

    #[test]
    fn a_delete_moves_the_text_hangar_saved_last() {
        let t = TempNotes::new("shared-delete");
        let id = t.0.create_note(&project(), "Note").unwrap();
        let path = t.0.note_path(&project(), &id).unwrap();
        fs::write(&path, "saved by Hangar a moment ago").unwrap();
        t.0.delete_note(&project(), &id).unwrap();
        let restored = t.0.restore_note(&project(), &id).unwrap();
        assert_eq!(
            t.0.read_note(&project(), &restored).unwrap(),
            "saved by Hangar a moment ago"
        );
    }

    #[test]
    fn hangars_changes_are_seen_and_own_changes_are_not() {
        let t = TempNotes::new("shared-watch");
        let id = t.0.create_note(&project(), "Note").unwrap();
        let key = folder_key(&project()).unwrap();
        let dir = t.0.root().join(&key);
        assert!(
            t.0.outside_changes().is_empty(),
            "the first look names nothing"
        );

        // Own changes: a write, a new note, a rename, a delete and a restore.
        t.0.write_note(&project(), &id, "typed here").unwrap();
        let other = t.0.create_note(&project(), "Other").unwrap();
        t.0.rename_note(&project(), &other, "Renamed").unwrap();
        t.0.delete_note(&project(), &other).unwrap();
        t.0.restore_note(&project(), &other).unwrap();
        assert!(t.0.outside_changes().is_empty());

        // Hangar edits a note.
        std::thread::sleep(Duration::from_millis(20));
        fs::write(dir.join("Note.md"), "typed in Hangar").unwrap();
        assert_eq!(t.0.outside_changes(), [key.clone()].into());
        // Hangar adds a note with its entry, under the lock.
        hangar_adds_an_entry(&dir, "Hangar's.md", Duration::ZERO, None);
        assert_eq!(t.0.outside_changes(), [key.clone()].into());
        // Hangar writes into General.
        let general_dir = t.0.root().join(GENERAL_KEY);
        fs::create_dir_all(&general_dir).unwrap();
        fs::write(general_dir.join("Quick.md"), "x").unwrap();
        assert_eq!(t.0.outside_changes(), [GENERAL_KEY.to_owned()].into());
        assert!(t.0.outside_changes().is_empty());
    }

    /// Turns the current layout into the one written before the English folder names.
    fn make_legacy(root: &Path) {
        for entry in fs::read_dir(root).unwrap() {
            let dir = entry.unwrap().path();
            if dir.join(TRASH_DIR).is_dir() {
                fs::rename(dir.join(TRASH_DIR), dir.join(LEGACY_TRASH_DIR)).unwrap();
            }
        }
        fs::rename(root.join(GENERAL_KEY), root.join(LEGACY_GENERAL_KEY)).unwrap();
    }

    #[test]
    fn migration_on_fresh_install_changes_nothing() {
        let t = TempNotes::new("migrate-fresh");
        t.0.migrate_legacy_layout();
        assert!(!t.0.root().exists());
        let id = t.0.create_note(&general(), "x").unwrap();
        t.0.migrate_legacy_layout();
        assert_eq!(names(t.0.root()), [GENERAL_KEY]);
        assert_eq!(t.0.list_notes(&general()).unwrap()[0].id, id);
    }

    #[test]
    fn migration_moves_the_old_layout() {
        let t = TempNotes::new("migrate-old");
        let id = t.0.create_note(&general(), "Plan: Q4/2026").unwrap();
        t.0.write_note(&general(), &id, "content").unwrap();
        let gone = t.0.create_note(&general(), "gone").unwrap();
        t.0.delete_note(&general(), &gone).unwrap();
        let project_id = t.0.create_note(&project(), "p").unwrap();
        let gone = t.0.create_note(&project(), "q").unwrap();
        t.0.delete_note(&project(), &gone).unwrap();
        make_legacy(t.0.root());
        let project_key = folder_key(&project()).unwrap();
        assert!(t.0.root().join(LEGACY_GENERAL_KEY).is_dir());

        t.0.migrate_legacy_layout();

        let mut expected = vec![GENERAL_KEY.to_owned(), project_key.clone()];
        expected.sort();
        assert_eq!(names(t.0.root()), expected);
        let notes = t.0.list_notes(&general()).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].id, id);
        assert_eq!(notes[0].title, "Plan: Q4/2026");
        assert_eq!(t.0.read_note(&general(), &id).unwrap(), "content");
        for key in [GENERAL_KEY, project_key.as_str()] {
            let dir = t.0.root().join(key);
            let notes: Vec<String> = names(&dir.join(TRASH_DIR))
                .into_iter()
                .filter(|name| is_markdown(name))
                .collect();
            assert_eq!(notes.len(), 1, "{key}");
            assert!(!dir.join(LEGACY_TRASH_DIR).exists(), "{key}");
        }
        assert_eq!(t.0.list_notes(&project()).unwrap()[0].id, project_id);
    }

    #[test]
    fn migration_merges_both_layouts_without_losing_notes() {
        let t = TempNotes::new("migrate-both");
        let old_id = t.0.create_note(&general(), "same").unwrap();
        t.0.write_note(&general(), &old_id, "old").unwrap();
        let titled = t.0.create_note(&general(), "Plan: A").unwrap();
        make_legacy(t.0.root());
        let legacy = t.0.root().join(LEGACY_GENERAL_KEY);
        fs::create_dir_all(legacy.join(LEGACY_TRASH_DIR)).unwrap();
        fs::write(legacy.join(LEGACY_TRASH_DIR).join("1-x.md"), "old trash").unwrap();

        let new_id = t.0.create_note(&general(), "same").unwrap();
        t.0.write_note(&general(), &new_id, "new").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        fs::create_dir_all(dir.join(TRASH_DIR)).unwrap();
        fs::write(dir.join(TRASH_DIR).join("1-x.md"), "new trash").unwrap();

        t.0.migrate_legacy_layout();

        assert!(!legacy.exists());
        let notes = t.0.list_notes(&general()).unwrap();
        assert_eq!(notes.len(), 3, "{notes:?}");
        assert_eq!(notes[0].id, new_id);
        assert_eq!(t.0.read_note(&general(), &new_id).unwrap(), "new");
        assert_eq!(t.0.read_note(&general(), &old_id).unwrap(), "old");
        assert_eq!(fs::read_to_string(dir.join("same.md")).unwrap(), "new");
        assert_eq!(fs::read_to_string(dir.join("same (2).md")).unwrap(), "old");
        assert!(notes.iter().any(|n| n.id == old_id && n.title == "same"));
        assert!(notes.iter().any(|n| n.id == titled && n.title == "Plan: A"));
        let trash = dir.join(TRASH_DIR);
        assert_eq!(names(&trash), ["1-x (2).md", "1-x.md"]);
        assert_eq!(
            fs::read_to_string(trash.join("1-x.md")).unwrap(),
            "new trash"
        );
        assert_eq!(
            fs::read_to_string(trash.join("1-x (2).md")).unwrap(),
            "old trash"
        );
    }

    #[test]
    fn migration_keeps_unreadable_legacy_metadata() {
        let t = TempNotes::new("migrate-broken");
        t.0.create_note(&general(), "a").unwrap();
        make_legacy(t.0.root());
        let legacy = t.0.root().join(LEGACY_GENERAL_KEY);
        fs::write(legacy.join(META_FILE), "{ broken").unwrap();
        t.0.create_note(&general(), "b").unwrap();

        t.0.migrate_legacy_layout();

        assert_eq!(names(&legacy), [META_FILE]);
        let titles: Vec<String> =
            t.0.list_notes(&general())
                .unwrap()
                .into_iter()
                .map(|n| n.title)
                .collect();
        assert_eq!(titles, ["b", "a"]);
    }

    #[test]
    fn migration_is_idempotent() {
        let t = TempNotes::new("migrate-repeat");
        let id = t.0.create_note(&general(), "x").unwrap();
        let gone = t.0.create_note(&general(), "y").unwrap();
        t.0.delete_note(&general(), &gone).unwrap();
        make_legacy(t.0.root());

        t.0.migrate_legacy_layout();
        let first = t.0.list_notes(&general()).unwrap();
        let trash = names(&t.0.root().join(GENERAL_KEY).join(TRASH_DIR));
        t.0.migrate_legacy_layout();

        assert_eq!(t.0.list_notes(&general()).unwrap(), first);
        assert_eq!(first[0].id, id);
        assert_eq!(names(t.0.root()), [GENERAL_KEY]);
        assert_eq!(names(&t.0.root().join(GENERAL_KEY).join(TRASH_DIR)), trash);
    }

    /// ADR 0051: a note is found by the text of an image it links, and says so.
    #[test]
    fn a_search_finds_a_note_by_the_text_of_its_image() {
        let t = TempNotes::new("search-image-text");
        let data = crate::test_support::TempDir::new("search-image-text-data");
        let texts = Arc::new(crate::image_text::ImageTextStore::open(data.path()));
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(4u32.to_be_bytes());
        png.extend(4u32.to_be_bytes());
        png.extend([8, 0, 0, 0, 0]);
        t.0.create_note(&general(), "First").unwrap();
        let address =
            crate::images::add(&t.0, &general(), &data_encoding::BASE64.encode(&png)).unwrap();
        let name = crate::images::ImageName::parse(&address).unwrap();
        texts.put(name.hash(), "Invoice marker-q4 total").unwrap();
        // Another scope that links the same content but does not hold it.
        let other = t.0.create_note(&project(), "Elsewhere").unwrap();
        t.0.write_note(&project(), &other, &format!("![scan]({address})"))
            .unwrap();
        let id = t.0.create_note(&general(), "Receipts").unwrap();
        t.0.write_note(&general(), &id, &format!("See ![scan]({address})"))
            .unwrap();
        assert!(t.0.search("marker-q4").unwrap().is_empty());
        t.0.search_images(texts);
        let hits = t.0.search("MARKER-q4").unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].from_image);
        assert!(
            hits[0].excerpt.contains("Invoice marker-q4"),
            "{:?}",
            hits[0]
        );
        assert!(t.0.search_written("marker-q4").unwrap().is_empty());
        let own = t.0.search("see").unwrap();
        assert!(!own[0].from_image);
        assert!(serde_json::to_value(&own[0])
            .unwrap()
            .get("fromImage")
            .is_none());
    }

    #[test]
    fn search_across_folders() {
        let t = TempNotes::new("search");
        let a = t.0.create_note(&project(), "Deploy plan").unwrap();
        t.0.write_note(&project(), &a, "Steps:\n\n1. Build\n2. Ship it")
            .unwrap();
        let b = t.0.create_note(&general(), "Groceries").unwrap();
        t.0.write_note(&general(), &b, "Milk, bread\nand the DEPLOY checklist")
            .unwrap();
        let c = t.0.create_note(&general(), "Other").unwrap();
        t.0.write_note(&general(), &c, "nothing here").unwrap();

        let hits = t.0.search("deploy").unwrap();
        assert_eq!(hits.len(), 2, "{hits:?}");
        // The title hit comes first.
        assert_eq!(hits[0].id, a);
        assert_eq!(hits[0].path, project().path);
        assert_eq!(hits[0].folder_key, folder_key(&project()).unwrap());
        assert!(
            hits[0].excerpt.starts_with("Steps: 1. Build"),
            "{:?}",
            hits[0].excerpt
        );
        assert_eq!(hits[1].id, b);
        assert_eq!(hits[1].path, None);
        assert_eq!(hits[1].folder_key, GENERAL_KEY);
        assert!(hits[1].excerpt.contains("the DEPLOY checklist"));
        assert!(hits[1].updated_at.is_some());
        let json = serde_json::to_value(&hits[1]).unwrap();
        for field in ["folderKey", "path", "id", "title", "excerpt", "updatedAt"] {
            assert!(json.get(field).is_some(), "{field}");
        }

        // Case-insensitive beyond ASCII; regex characters are plain text.
        t.0.write_note(&general(), &c, "Größe ÄRGER (a+b)*")
            .unwrap();
        assert_eq!(t.0.search("ärger").unwrap()[0].id, c);
        assert_eq!(t.0.search("(a+b)*").unwrap()[0].id, c);
        assert!(t.0.search(".*").unwrap().is_empty());
        // Empty finds nothing; too long or with control characters is an error.
        assert!(t.0.search("   ").unwrap().is_empty());
        assert!(matches!(
            t.0.search(&"x".repeat(MAX_QUERY_CHARS + 1)),
            Err(NotesError::InvalidQuery(_))
        ));
        assert!(matches!(
            t.0.search("a\nb"),
            Err(NotesError::InvalidQuery(_))
        ));
        // A file above the size limit is skipped, not an error.
        let dir = t.0.root().join(GENERAL_KEY);
        fs::write(
            dir.join("Groceries.md"),
            "deploy ".repeat(MAX_NOTE_BYTES / 6),
        )
        .unwrap();
        let hits = t.0.search("deploy").unwrap();
        assert_eq!(hits.len(), 1);
        // A search changes nothing on disk.
        assert!(!dir.join(TRASH_DIR).exists());
    }

    /// `has:tasks` decides inside the search, before the cut to [`MAX_SEARCH_RESULTS`]; a search
    /// asked to stop reads no further file and answers nothing.
    #[test]
    fn a_search_can_keep_by_content_before_the_cut_and_be_cancelled() {
        let t = TempNotes::new("search-where");
        let folder = general();
        for n in 0..(MAX_SEARCH_RESULTS + 3) {
            let id = t.0.create_note(&folder, &format!("Plain {n}")).unwrap();
            t.0.write_note(&folder, &id, "marker-w1 plain").unwrap();
        }
        let wanted = t.0.create_note(&folder, "Wanted").unwrap();
        t.0.write_note(&folder, &wanted, "marker-w1 wanted")
            .unwrap();
        assert_eq!(t.0.search("marker-w1").unwrap().len(), MAX_SEARCH_RESULTS);
        let kept =
            t.0.search_where("marker-w1", || false, |text| text.contains("wanted"))
                .unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, wanted);
        // Cancelled before the first file: nothing is read, nothing answered.
        let mut read = 0;
        let none =
            t.0.search_where(
                "marker-w1",
                || true,
                |_| {
                    read += 1;
                    true
                },
            )
            .unwrap();
        assert!(none.is_empty());
        assert_eq!(read, 0);
    }

    /// The scan asks to stop before every file, also before one it would skip.
    #[test]
    fn a_text_scan_stops_before_the_next_file_even_a_skipped_one() {
        let t = TempNotes::new("scan-cancel");
        let folder = general();
        let first = t.0.create_note(&folder, "A first").unwrap();
        t.0.write_note(&folder, &first, "text").unwrap();
        let big = t.0.create_note(&folder, "B big").unwrap();
        t.0.write_note(&folder, &big, "x").unwrap();
        let last = t.0.create_note(&folder, "C last").unwrap();
        t.0.write_note(&folder, &last, "text").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        fs::write(dir.join("B big.md"), "y".repeat(MAX_NOTE_BYTES + 1)).unwrap();
        let asked = std::cell::Cell::new(0);
        let mut visited = Vec::new();
        t.0.scan_texts_until(
            None,
            || {
                asked.set(asked.get() + 1);
                // Replaced while the second file (the skipped one) is next.
                asked.get() >= 2
            },
            |note, _, _| {
                visited.push(note.id.clone());
                true
            },
        )
        .unwrap();
        assert_eq!(visited.len(), 1);
        assert_eq!(asked.get(), 2);
    }

    #[test]
    fn metadata_naming_other_files_is_not_trusted() {
        let t = TempNotes::new("trusted");
        let folder = general();
        let id = t.0.create_note(&folder, "own").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        fs::write(t.0.root().join("outside.md"), "foreign").unwrap();
        let mut meta: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(dir.join(META_FILE)).unwrap()).unwrap();
        let notes = meta["notes"].as_array_mut().unwrap();
        for (n, file) in ["../outside.md", "sub/x.md", "x.txt", "C:\\x.md"]
            .iter()
            .enumerate()
        {
            notes.push(serde_json::json!({
                "id": format!("00000000-0000-4000-8000-00000000000{n}"),
                "title": "evil",
                "file": file,
                "order": 9
            }));
        }
        fs::write(dir.join(META_FILE), meta.to_string()).unwrap();
        let listed = t.0.list_notes(&folder).unwrap();
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].id, id);
        for n in 0..4 {
            let foreign = format!("00000000-0000-4000-8000-00000000000{n}");
            assert!(t.0.read_note(&folder, &foreign).is_err());
        }
        assert!(t.0.search("foreign").unwrap().is_empty());
        assert!(plain_markdown_name("a b.md"));
        assert!(!plain_markdown_name(".."));
        assert!(!plain_markdown_name("a/b.md"));
        assert!(!plain_markdown_name("a\\b.md"));
    }

    /// The shared folder is untrusted: every entry of folder.json and trash.json with a path,
    /// a root, a drive, a device name, a hidden or temporary name, an overlong name or a forged ID
    /// is skipped and never followed; the rest of the file still counts.
    #[test]
    fn unsafe_index_entries_are_skipped_and_never_followed() {
        let unsafe_names = [
            "../outside.md",
            "..\\outside.md",
            "sub/x.md",
            "/abs.md",
            "\\abs.md",
            "\\\\server\\share\\x.md",
            "C:x.md",
            "C:\\x.md",
            "CON.md",
            "nul.md",
            "COM1.md",
            "lpt9.MD",
            ".hidden.md",
            ".x.md.12.0.tmp",
            "x.md.tmp",
            ".md",
            "",
        ];
        let long = format!("{}.md", "a".repeat(MAX_ENTRY_NAME_BYTES));
        for name in unsafe_names.iter().copied().chain([long.as_str()]) {
            assert!(!plain_markdown_name(name), "{name:?}");
        }
        for name in ["Plan.md", "Con tract.md", "CONSOLE.md", "a.b.md", "x.MD"] {
            assert!(plain_markdown_name(name), "{name:?}");
        }

        let t = TempNotes::new("untrusted-entries");
        let folder = general();
        let id = t.0.create_note(&folder, "own").unwrap();
        let gone = t.0.create_note(&folder, "gone").unwrap();
        t.0.delete_note(&folder, &gone).unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let trash = dir.join(TRASH_DIR);
        fs::write(t.0.root().join("outside.md"), "marker-foreign-5a2").unwrap();
        let read =
            |path: &Path| -> Value { serde_json::from_slice(&fs::read(path).unwrap()).unwrap() };
        let forged = |n: usize| format!("00000000-0000-4000-8000-{n:012}");
        let mut meta = read(&dir.join(META_FILE));
        let mut record = read(&trash.join(TRASH_META_FILE));
        for (n, name) in unsafe_names.iter().enumerate() {
            let entry =
                serde_json::json!({ "id": forged(n), "title": "x", "file": name, "order": 9 });
            meta["notes"].as_array_mut().unwrap().push(entry);
            let item =
                serde_json::json!({ "id": forged(n), "title": "x", "file": name, "deletedAt": 1 });
            record["items"].as_array_mut().unwrap().push(item);
        }
        // Forged IDs on a plain name, and an entry that does not even have the right shape.
        meta["notes"].as_array_mut().unwrap().extend([
            serde_json::json!({ "id": "../x", "title": "x", "file": "own.md", "order": 1 }),
            serde_json::json!({ "id": id.to_uppercase(), "title": "x", "file": "own.md", "order": 1 }),
            serde_json::json!({ "id": forged(98), "title": "x", "file": "own.md", "order": -1 }),
            serde_json::json!("marker-not-an-object"),
        ]);
        record["items"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({ "id": forged(99), "file": 3 }));
        fs::write(dir.join(META_FILE), meta.to_string()).unwrap();
        fs::write(trash.join(TRASH_META_FILE), record.to_string()).unwrap();

        let listed = t.0.list_notes(&folder).unwrap();
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].id, id, "the good entry still counts");
        let trashed = t.0.list_trash(&folder).unwrap();
        assert_eq!(trashed.len(), 1, "{trashed:?}");
        assert_eq!(trashed[0].id, gone);
        for n in (0..unsafe_names.len()).chain([98, 99]) {
            assert!(t.0.read_note(&folder, &forged(n)).is_err());
            assert!(t.0.restore_note(&folder, &forged(n)).is_err());
        }
        assert!(t.0.search("marker-foreign").unwrap().is_empty());
        assert_eq!(
            fs::read_to_string(t.0.root().join("outside.md")).unwrap(),
            "marker-foreign-5a2"
        );
        // A rewrite keeps the good entries only; the files around are untouched.
        t.0.create_note(&folder, "next").unwrap();
        let rewritten = read(&dir.join(META_FILE));
        assert_eq!(rewritten["notes"].as_array().unwrap().len(), 2);
        assert!(t.0.root().join("outside.md").is_file());
    }

    /// A note file or trash file that is a link to a file elsewhere is not a note: not listed, not
    /// read, not moved. File symlinks need rights on Windows; without them the test is skipped.
    #[test]
    fn linked_note_files_are_never_followed() {
        let t = TempNotes::new("file-links");
        let folder = general();
        t.0.create_note(&folder, "own").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let outside = t.1.path().join("outside.md");
        fs::write(&outside, "marker-linked-8d4").unwrap();
        #[cfg(windows)]
        let link = |at: &Path| std::os::windows::fs::symlink_file(&outside, at);
        #[cfg(unix)]
        let link = |at: &Path| std::os::unix::fs::symlink(&outside, at);
        if let Err(error) = link(&dir.join("Linked.md")) {
            eprintln!("no file symlinks here ({error}); skipped");
            return;
        }
        fs::create_dir_all(dir.join(TRASH_DIR)).unwrap();
        link(&dir.join(TRASH_DIR).join("1-Linked.md")).unwrap();
        // An entry naming the link is dropped as well.
        let mut meta: Value =
            serde_json::from_slice(&fs::read(dir.join(META_FILE)).unwrap()).unwrap();
        let forged = "00000000-0000-4000-8000-000000000042";
        meta["notes"].as_array_mut().unwrap().push(
            serde_json::json!({ "id": forged, "title": "x", "file": "Linked.md", "order": 5 }),
        );
        fs::write(dir.join(META_FILE), meta.to_string()).unwrap();

        let notes = t.0.list_notes(&folder).unwrap();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(t.0.read_note(&folder, forged).is_err());
        assert!(t.0.list_trash(&folder).unwrap().is_empty());
        assert!(t.0.search("marker-linked").unwrap().is_empty());
        assert_eq!(fs::read_to_string(&outside).unwrap(), "marker-linked-8d4");
    }

    /// `:` names an NTFS alternate data stream of a file, and Windows refuses the other
    /// characters in names: an entry with any of them is not trusted (security review N2).
    #[test]
    fn entries_with_forbidden_or_control_characters_are_not_trusted() {
        for name in [
            "note.md:hidden.md",
            "a:b.md",
            "a<b.md",
            "a>b.md",
            "a\"b.md",
            "a|b.md",
            "a?b.md",
            "a*b.md",
            "a\tb.md",
            "a\nb.md",
            "a\u{7f}b.md",
        ] {
            assert!(!plain_markdown_name(name), "{name:?}");
        }
        assert!(plain_markdown_name("Café äöü (2).md"));
        let t = TempNotes::new("forbidden-names");
        let folder = general();
        let id = t.0.create_note(&folder, "own").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let mut meta: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(dir.join(META_FILE)).unwrap()).unwrap();
        meta["notes"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "id": "00000000-0000-4000-8000-000000000009",
                "title": "stream",
                "file": "own.md:marker",
                "order": 9
            }));
        fs::write(dir.join(META_FILE), meta.to_string()).unwrap();
        let listed = t.0.list_notes(&folder).unwrap();
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].id, id);
        assert!(matches!(
            t.0.read_note(&folder, "00000000-0000-4000-8000-000000000009"),
            Err(NotesError::UnknownNote)
        ));
    }

    /// Abnahme: a file Hangar wrote without an entry keeps its ID when the folder turns writable.
    #[test]
    fn an_adopted_note_keeps_its_id_from_read_only_to_writable() {
        let t = TempNotes::new("stable-handover");
        let folder = project();
        t.0.create_note(&folder, "own").unwrap();
        let dir = t.0.root().join(folder_key(&folder).unwrap());
        fs::write(dir.join("From Hangar.md"), "fresh").unwrap();
        let trash = t.0.root().join(GENERAL_KEY).join(TRASH_DIR);
        fs::create_dir_all(&trash).unwrap();
        fs::write(trash.join("1-Old.md"), "old").unwrap();

        let ro = t.read_only();
        let seen = ro.list_notes(&folder).unwrap();
        let read_only_id = seen
            .iter()
            .find(|n| n.title == "From Hangar")
            .unwrap()
            .id
            .clone();
        let read_only_trash = ro.list_trash(&general()).unwrap()[0].id.clone();

        let listed = t.0.list_notes(&folder).unwrap();
        let writable_id = &listed.iter().find(|n| n.title == "From Hangar").unwrap().id;
        assert_eq!(*writable_id, read_only_id);
        assert_eq!(t.0.list_trash(&general()).unwrap()[0].id, read_only_trash);
        // Written down now, and still the same on the next look.
        assert!(fs::read_to_string(dir.join(META_FILE))
            .unwrap()
            .contains(&read_only_id));
        assert_eq!(
            t.0.list_notes(&folder).unwrap(),
            listed,
            "the ID stays once written"
        );
        // A UUID v4 in form, which is what Hangar assumes of every ID.
        for id in [&read_only_id, &read_only_trash] {
            let parsed = uuid::Uuid::parse_str(id).unwrap();
            assert_eq!(parsed.get_version_num(), 4, "{id}");
            assert_eq!(parsed.get_variant(), uuid::Variant::RFC4122, "{id}");
            assert_eq!(check_id(id).unwrap(), *id);
        }
    }

    /// The shared test vector of Hangar's ADR 0022: both apps must derive the same ID for an
    /// adopted file, or the two would list one note under two IDs after an index is rebuilt.
    #[test]
    fn stable_ids_match_the_shared_test_vector() {
        assert_eq!(
            stable_id("general", "Idea.md"),
            "ac27f523-b8fe-4881-8d5d-7d91b6d8f214"
        );
        assert_eq!(
            stable_id("0123456789abcdef0123456789abcdef", "Plan (2).md"),
            "4d02da19-af23-46b3-ae54-9be992402315"
        );
        assert_eq!(
            stable_id("general/.trash", "1700000000000-Old idea.md"),
            "f73a68fe-c535-43ce-871c-cdb806e41527"
        );
        // The trash scope the store derives from is exactly `<scope>/.trash`.
        assert_eq!(format!("{GENERAL_KEY}/{TRASH_DIR}"), "general/.trash");
    }

    /// Round trip through a set-aside index: the rebuilt folder.json holds only canonical
    /// lowercase UUIDs that pass the entry check (Hangar's and ours), the IDs are the shared
    /// derived ones, and a fresh store reading the rebuilt file lists the same notes again.
    #[test]
    fn a_rebuilt_index_holds_ids_both_apps_accept() {
        let t = TempNotes::new("rebuilt-ids");
        let folder = general();
        let dir = t.0.root().join(GENERAL_KEY);
        t.0.create_note(&folder, "keep").unwrap();
        fs::write(dir.join("Idea.md"), "marker-idea-2a9").unwrap();
        fs::write(dir.join(META_FILE), b"\x00 not json").unwrap();
        let rebuilt = t.0.list_notes(&folder).unwrap();
        let MetaRead::Read(meta) = NotesStore::read_meta(&dir) else {
            panic!("no new index was written");
        };
        assert_eq!(meta.notes.len(), 2);
        for entry in &meta.notes {
            assert!(trusted_note_entry(entry), "{}", entry.id);
            let parsed = uuid::Uuid::parse_str(&entry.id).unwrap();
            assert_eq!(parsed.get_version_num(), 4);
            assert_eq!(parsed.get_variant(), uuid::Variant::RFC4122);
            assert_eq!(entry.id, stable_id(GENERAL_KEY, &entry.file));
        }
        let idea = rebuilt.iter().find(|n| n.title == "Idea").unwrap();
        assert_eq!(idea.id, "ac27f523-b8fe-4881-8d5d-7d91b6d8f214");
        let fresh = NotesStore::new(t.0.root(), Arc::new(AtomicBool::new(true)));
        assert_eq!(fresh.list_notes(&folder).unwrap(), rebuilt);
        assert_eq!(
            fresh.read_note(&folder, &idea.id).unwrap(),
            "marker-idea-2a9"
        );
    }

    #[test]
    fn a_new_file_under_an_adopted_name_gets_its_own_id() {
        let t = TempNotes::new("stable-collision");
        let folder = general();
        t.0.create_note(&folder, "keep").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        fs::write(dir.join("Adopted.md"), "first").unwrap();
        let first = t.0.list_notes(&folder).unwrap();
        let adopted = first
            .iter()
            .find(|n| n.title == "Adopted")
            .unwrap()
            .id
            .clone();
        t.0.rename_note(&folder, &adopted, "Renamed").unwrap();
        fs::write(dir.join("Adopted.md"), "second").unwrap();
        let ro = t.read_only();
        let ro_ids: Vec<String> = ro
            .list_notes(&folder)
            .unwrap()
            .into_iter()
            .map(|n| n.id)
            .collect();
        let notes = t.0.list_notes(&folder).unwrap();
        let ids: HashSet<&str> = notes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids.len(), 3, "{notes:?}");
        let newcomer = notes.iter().find(|n| n.title == "Adopted").unwrap();
        assert_ne!(newcomer.id, adopted);
        assert!(
            ro_ids.contains(&newcomer.id),
            "read only and writable agree"
        );
        assert_eq!(t.0.read_note(&folder, &newcomer.id).unwrap(), "second");
        assert_eq!(t.0.read_note(&folder, &adopted).unwrap(), "first");
    }

    /// Security review N3: neither the scopes nor the migration follow a link or junction.
    #[test]
    fn links_in_the_notes_tree_are_never_followed() {
        use crate::test_support::make_dir_link;
        let t = TempNotes::new("links");
        // Hangar Note's notes, and a folder elsewhere with notes of its own.
        t.0.create_note(&general(), "own").unwrap();
        let elsewhere = t.1.path().join("elsewhere");
        fs::create_dir_all(elsewhere.join(LEGACY_TRASH_DIR)).unwrap();
        fs::write(elsewhere.join("Foreign.md"), "marker-foreign-2b8").unwrap();
        fs::write(elsewhere.join(LEGACY_TRASH_DIR).join("1-x.md"), "x").unwrap();
        let before = snapshot(&elsewhere);

        // A scope folder that is a link, a legacy General area that is a link, and a legacy
        // trash inside a real scope that is a link.
        let linked_key = folder_key(&project()).unwrap();
        if !make_dir_link(&elsewhere, &t.0.root().join(&linked_key)) {
            eprintln!("no links on this system; skipped");
            return;
        }
        assert!(make_dir_link(
            &elsewhere,
            &t.0.root().join(LEGACY_GENERAL_KEY)
        ));
        assert!(make_dir_link(
            &elsewhere.join(LEGACY_TRASH_DIR),
            &t.0.root().join(GENERAL_KEY).join(LEGACY_TRASH_DIR)
        ));

        t.0.migrate_legacy_layout();
        assert!(t.0.list_notes(&project()).unwrap().is_empty());
        assert!(matches!(
            t.0.create_note(&project(), "x"),
            Err(NotesError::InvalidFolder(_))
        ));
        assert!(t.0.list_trash(&project()).unwrap().is_empty());
        assert!(t.0.search("marker-foreign").unwrap().is_empty());
        let keys: Vec<String> =
            t.0.list_folders()
                .unwrap()
                .into_iter()
                .map(|f| f.folder_key)
                .collect();
        assert_eq!(keys, [GENERAL_KEY]);
        assert_eq!(t.0.folder_for_key(&linked_key), None);
        // The General area kept its own note only; the links are still there, untouched.
        let general_notes = t.0.list_notes(&general()).unwrap();
        assert_eq!(general_notes.len(), 1);
        assert_eq!(general_notes[0].title, "own");
        assert!(!t.0.root().join(GENERAL_KEY).join(TRASH_DIR).exists());
        assert!(fs::symlink_metadata(t.0.root().join(LEGACY_GENERAL_KEY))
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(snapshot(&elsewhere), before);
    }

    #[test]
    fn capped_read_never_reads_past_the_limit() {
        let t = TempNotes::new("capped");
        let id = t.0.create_note(&general(), "big").unwrap();
        let path = t.0.note_path(&general(), &id).unwrap();
        fs::write(&path, "x".repeat(MAX_NOTE_BYTES + 1)).unwrap();
        assert!(matches!(
            t.0.read_note(&general(), &id),
            Err(NotesError::TooLarge { .. })
        ));
        // A large note is still previewed from its start.
        let listed = t.0.list_with_previews(&general(), 16).unwrap();
        assert_eq!(listed[0].1, "x".repeat(16));
    }

    #[test]
    fn search_limits_results() {
        let t = TempNotes::new("search-limit");
        for n in 0..(MAX_SEARCH_RESULTS + 5) {
            t.0.create_note(&general(), &format!("hit {n}")).unwrap();
        }
        assert_eq!(t.0.search("HIT").unwrap().len(), MAX_SEARCH_RESULTS);
        assert!(t.0.search("hit").is_ok());
        let missing = NotesStore::new(&t.1.path().join("missing"), Arc::default());
        assert!(missing.search("x").unwrap().is_empty());
    }

    #[test]
    fn excerpts_cut_on_characters() {
        let long = format!("{}needle{}", "ä ".repeat(100), "ö".repeat(400));
        let text = excerpt(&long, "needle");
        assert!(text.starts_with('…'));
        assert!(text.ends_with('…'));
        assert!(text.contains("needle"));
        assert!(text.chars().count() <= EXCERPT_MAX_CHARS + 2);
        // Lowercasing that changes byte lengths does not shift the cut (İ lowercases to two chars).
        let tricky = format!("{}Needle", "İ".repeat(80));
        assert!(excerpt(&tricky, "needle").contains("Needle"));
        assert_eq!(excerpt("short\n\ttext", "zzz"), "short text");
        assert_eq!(excerpt("start of\nit", ""), "start of it");
    }

    /// An excerpt shows no control or direction character, private or shared alike; the joiners
    /// an emoji needs stay.
    #[test]
    fn excerpts_leave_control_and_invisible_characters_out() {
        let text = excerpt(
            "a\u{202E}b\u{200B}c \u{1B}[31mred\u{2028}x \u{1F468}\u{200D}\u{1F469}",
            "",
        );
        assert_eq!(text, "abc [31mred x \u{1F468}\u{200D}\u{1F469}");
        // The same with the caller's lower case copy.
        let content = "Some TEXT with a Needle\u{202E} inside";
        let lower = content.to_lowercase();
        assert_eq!(
            excerpt_in(content, &lower, "needle"),
            excerpt(content, "needle")
        );
        assert!(!excerpt_in(content, &lower, "needle").contains('\u{202E}'));
    }

    #[test]
    fn trash_lists_and_restores() {
        let t = TempNotes::new("trash");
        let folder = project();
        assert!(t.0.list_trash(&folder).unwrap().is_empty());
        let id = t.0.create_note(&folder, "Plan: Q4/2026").unwrap();
        t.0.write_note(&folder, &id, "content").unwrap();
        let other = t.0.create_note(&folder, "stays").unwrap();
        t.0.delete_note(&folder, &id).unwrap();

        let trash = t.0.list_trash(&folder).unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].id, id);
        assert_eq!(trash[0].title, "Plan: Q4/2026");
        assert!(trash[0].deleted_at.is_some());
        let json = serde_json::to_value(&trash[0]).unwrap();
        assert!(json.get("deletedAt").is_some());

        // A new note took the file name meanwhile: the restored one gets its own.
        let squatter = t.0.create_note(&folder, "Plan: Q4/2026").unwrap();
        let restored = t.0.restore_note(&folder, &id).unwrap();
        assert_eq!(restored, id);
        assert_eq!(t.0.read_note(&folder, &id).unwrap(), "content");
        let notes = t.0.list_notes(&folder).unwrap();
        let ids: Vec<&str> = notes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, [other.as_str(), squatter.as_str(), id.as_str()]);
        assert!(t.0.list_trash(&folder).unwrap().is_empty());
        assert!(matches!(
            t.0.restore_note(&folder, &id),
            Err(NotesError::UnknownNote)
        ));
        assert!(matches!(
            t.0.restore_note(&folder, "../x"),
            Err(NotesError::InvalidId)
        ));
    }

    #[test]
    fn trash_adopts_files_without_record() {
        let t = TempNotes::new("trash-adopt");
        let folder = general();
        t.0.create_note(&folder, "keep").unwrap();
        let trash = t.0.root().join(GENERAL_KEY).join(TRASH_DIR);
        fs::create_dir_all(&trash).unwrap();
        // As written before trash.json existed.
        fs::write(trash.join("1700000000000-Old idea.md"), "old").unwrap();
        fs::write(trash.join("not a note.txt"), "x").unwrap();
        let list = t.0.list_trash(&folder).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "Old idea");
        assert_eq!(list[0].deleted_at, Some(1_700_000_000_000));
        // The adopted ID stays stable and can be restored.
        assert_eq!(t.0.list_trash(&folder).unwrap()[0].id, list[0].id);
        let id = t.0.restore_note(&folder, &list[0].id).unwrap();
        assert_eq!(t.0.read_note(&folder, &id).unwrap(), "old");
        assert!(t.0.root().join(GENERAL_KEY).join("Old idea.md").is_file());
        // A record of an unknown version does not hide the files.
        let gone = t.0.create_note(&folder, "gone").unwrap();
        t.0.delete_note(&folder, &gone).unwrap();
        let unknown = br#"{"version":2,"items":[]}"#;
        fs::write(trash.join(TRASH_META_FILE), unknown).unwrap();
        assert_eq!(t.0.list_trash(&folder).unwrap()[0].title, "gone");
        assert_eq!(fs::read(trash.join(TRASH_META_FILE)).unwrap(), unknown);
    }

    /// Amendment 2: the temporary files of an atomic write (either app's) and any other dotfile
    /// or `*.tmp` never show up as notes, in a scope or in its trash, and are not adopted.
    #[test]
    fn hidden_and_temporary_files_are_not_notes() {
        let t = TempNotes::new("hidden-temp");
        let folder = project();
        t.0.create_note(&folder, "own").unwrap();
        let dir = t.0.root().join(folder_key(&folder).unwrap());
        let trash = dir.join(TRASH_DIR);
        fs::create_dir_all(&trash).unwrap();
        for place in [&dir, &trash] {
            for name in [".own.md.4711.0.tmp", ".Hidden.md", "half.md.tmp", "x.TMP"] {
                fs::write(place.join(name), "marker-temp-0b7").unwrap();
            }
        }
        let notes = t.0.list_notes(&folder).unwrap();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(t.0.list_trash(&folder).unwrap().is_empty());
        assert!(t.0.search("marker-temp").unwrap().is_empty());
        assert!(!fs::read_to_string(dir.join(META_FILE))
            .unwrap()
            .contains("Hidden"));
        assert!(t.0.outside_changes().is_empty());
    }

    #[test]
    fn trash_records_pointing_elsewhere_are_ignored() {
        let t = TempNotes::new("trash-outside");
        let folder = general();
        t.0.create_note(&folder, "keep").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let trash = dir.join(TRASH_DIR);
        fs::create_dir_all(&trash).unwrap();
        fs::write(t.0.root().join("outside.md"), "foreign").unwrap();
        let forged = new_id();
        let sep = std::path::MAIN_SEPARATOR;
        let record = serde_json::json!({
            "version": TRASH_META_VERSION,
            "items": [
                { "id": forged, "title": "x", "file": format!("..{sep}..{sep}outside.md"), "deletedAt": 1 },
                { "id": "not-an-id", "title": "y", "file": "y.md", "deletedAt": 2 },
            ]
        });
        fs::write(trash.join(TRASH_META_FILE), record.to_string()).unwrap();
        fs::write(trash.join("y.md"), "kept").unwrap();
        let list = t.0.list_trash(&folder).unwrap();
        assert_eq!(list.len(), 1, "{list:?}");
        assert_ne!(list[0].id, "not-an-id");
        assert!(matches!(
            t.0.restore_note(&folder, &forged),
            Err(NotesError::UnknownNote)
        ));
        assert!(t.0.root().join("outside.md").is_file());
    }

    #[test]
    fn export_and_path_of_a_note() {
        let t = TempNotes::new("export");
        let id = t.0.create_note(&general(), "a/b").unwrap();
        t.0.write_note(&general(), &id, "text").unwrap();
        assert_eq!(
            t.0.note_for_export(&general(), &id).unwrap(),
            ("a/b".to_owned(), "text".to_owned())
        );
        let path = t.0.note_path(&general(), &id).unwrap();
        assert!(path.is_file());
        assert!(path.starts_with(t.0.root()));
        assert!(matches!(
            t.0.note_path(&general(), &new_id()),
            Err(NotesError::UnknownNote)
        ));
    }

    #[test]
    fn read_only_reads_everything_and_writes_nothing() {
        let t = TempNotes::new("read-only");
        let id = t.0.create_note(&project(), "Plan").unwrap();
        t.0.write_note(&project(), &id, "content").unwrap();
        let gone = t.0.create_note(&general(), "gone").unwrap();
        t.0.delete_note(&general(), &gone).unwrap();
        let dir = t.0.root().join(folder_key(&project()).unwrap());
        // What Hangar could leave behind: a file without an entry, a trash file without a record,
        // a broken index elsewhere and the old folder names.
        fs::write(dir.join("From Hangar.md"), "fresh").unwrap();
        fs::write(
            t.0.root()
                .join(GENERAL_KEY)
                .join(TRASH_DIR)
                .join("1-Old.md"),
            "old",
        )
        .unwrap();
        fs::create_dir_all(t.0.root().join(LEGACY_GENERAL_KEY)).unwrap();
        let broken = NoteFolder::at(t.1.path().join("broken"));
        let broken_dir = t.0.root().join(folder_key(&broken).unwrap());
        fs::create_dir_all(&broken_dir).unwrap();
        fs::write(broken_dir.join(META_FILE), "{ broken").unwrap();
        fs::write(broken_dir.join("kept.md"), "kept").unwrap();
        let before = snapshot(t.0.root());

        let ro = t.read_only();
        ro.migrate_legacy_layout();
        let notes = ro.list_notes(&project()).unwrap();
        assert_eq!(notes.len(), 2);
        let adopted = notes.iter().find(|n| n.title == "From Hangar").unwrap();
        // The same ID twice, though nothing was written down.
        assert_eq!(ro.list_notes(&project()).unwrap(), notes);
        assert_eq!(ro.read_note(&project(), &adopted.id).unwrap(), "fresh");
        assert_eq!(ro.read_note(&project(), &id).unwrap(), "content");
        assert_eq!(ro.list_notes(&broken).unwrap().len(), 1);
        let trash = ro.list_trash(&general()).unwrap();
        assert_eq!(trash.len(), 2);
        assert_eq!(ro.list_trash(&general()).unwrap(), trash);
        assert_eq!(
            ro.search("fresh").unwrap().len(),
            0,
            "unlisted files are not indexed"
        );
        assert_eq!(ro.search("plan").unwrap().len(), 1);
        assert!(ro.list_folders().is_ok());
        assert!(ro
            .folder_dir(&NoteFolder::at(t.1.path().join("none")))
            .is_ok());

        for result in [
            ro.write_note(&project(), &id, "x").map(|_| ()),
            ro.create_note(&general(), "x").map(|_| ()),
            ro.rename_note(&project(), &id, "x"),
            ro.delete_note(&project(), &id),
            ro.restore_note(&general(), &trash[0].id).map(|_| ()),
        ] {
            let error = result.unwrap_err();
            assert!(matches!(error, NotesError::ReadOnly), "{error}");
            assert_eq!(serde_json::to_value(&error).unwrap(), READ_ONLY_CODE);
        }
        assert_eq!(snapshot(t.0.root()), before);
    }

    /// Adds raw entries to a scope's `folder.json`, as another program could write them.
    fn push_entries(dir: &Path, entries: &[Value]) {
        let path = dir.join(META_FILE);
        let mut meta: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        meta["notes"]
            .as_array_mut()
            .unwrap()
            .extend(entries.iter().cloned());
        fs::write(&path, meta.to_string()).unwrap();
    }

    /// Contract "notes-shared 1", amendment of 2026-11-28 (H1): the line and paragraph separators
    /// U+2028 and U+2029 count as control characters on every way a title takes. A typed title or
    /// a rename with one is refused, a new file name gets `_` for it, an index entry with one is
    /// shown under its file's name, and a file name with one gives the fallback title.
    #[test]
    fn line_and_paragraph_separators_never_reach_a_title() {
        for separator in ['\u{2028}', '\u{2029}'] {
            let title = format!("Plan{separator}B");
            assert!(validate_title(&title).is_err(), "{title:?}");
            assert_eq!(file_stem(&title), "Plan_B");
            // At the ends they are white space and trimmed away, as a line break is.
            assert_eq!(
                validate_title(&format!("{separator}Plan{separator}")).unwrap(),
                "Plan"
            );
        }

        let t = TempNotes::new("title-separators");
        let folder = general();
        let own = t.0.create_note(&folder, "own").unwrap();
        assert!(matches!(
            t.0.rename_note(&folder, &own, "a\u{2029}b"),
            Err(NotesError::InvalidTitle(_))
        ));
        assert!(matches!(
            t.0.create_note(&folder, "a\u{2028}b"),
            Err(NotesError::InvalidTitle(_))
        ));
        assert_eq!(t.0.title(&folder, &own).unwrap(), "own");

        let dir = t.0.root().join(GENERAL_KEY);
        fs::write(dir.join("Line\u{2028}Break.md"), "marker-zl-3b1").unwrap();
        fs::write(dir.join("Entry.md"), "marker-zp-8d2").unwrap();
        let entry = "00000000-0000-4000-8000-000000000301";
        push_entries(
            &dir,
            &[
                serde_json::json!({ "id": entry, "title": "x\u{2029}y", "file": "Entry.md", "order": 1 }),
            ],
        );
        let listed = t.0.list_notes(&folder).unwrap();
        let by_text = |marker: &str| {
            listed
                .iter()
                .find(|n| t.0.read_note(&folder, &n.id).unwrap() == marker)
                .unwrap()
                .title
                .clone()
        };
        assert_eq!(by_text("marker-zl-3b1"), FALLBACK_STEM);
        assert_eq!(
            by_text("marker-zp-8d2"),
            "Entry",
            "the file's stem stands in"
        );
        for note in &listed {
            assert!(
                !note.title.chars().any(is_title_control),
                "{:?}",
                note.title
            );
        }
    }

    /// Contract "notes-shared 1", amendment of 2026-11-28 (N5): a note whose file name is close
    /// to 255 bytes, written by another program with umlauts and emoji, is adopted and saved.
    #[test]
    fn a_note_with_a_name_close_to_255_bytes_saves() {
        let t = TempNotes::new("long-file-name");
        let folder = general();
        t.0.create_note(&folder, "own").unwrap();
        // Mostly ASCII, so the name is close to 255 in UTF-16 units too, which Windows counts.
        let stem = format!("Gr\u{F6}\u{DF}e \u{1F600} {}", "z".repeat(239));
        let name = format!("{stem}.md");
        assert_eq!(name.len(), MAX_ENTRY_NAME_BYTES);
        assert_eq!(name.encode_utf16().count(), 251);
        let dir = t.0.root().join(GENERAL_KEY);
        fs::write(dir.join(&name), "marker-long-name-1").unwrap();
        let listed = t.0.list_notes(&folder).unwrap();
        // Longer than a title may be, so it is listed under the fallback title.
        let note = listed
            .iter()
            .find(|n| t.0.read_note(&folder, &n.id).unwrap() == "marker-long-name-1")
            .unwrap();
        assert_eq!(note.title, FALLBACK_STEM);
        t.0.write_note(&folder, &note.id, "marker-long-name-2")
            .unwrap();
        assert_eq!(
            t.0.read_note(&folder, &note.id).unwrap(),
            "marker-long-name-2"
        );
        assert_eq!(
            fs::read_to_string(dir.join(&name)).unwrap(),
            "marker-long-name-2"
        );
        let left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }

    /// Security review N1: a title from `folder.json` is cleaned up on reading like a typed one,
    /// so no direction override or overlong title reaches the list or the search, and deleting the
    /// note keeps its ID in the trash record instead of losing it there.
    #[test]
    fn foreign_titles_are_normalized_and_the_note_keeps_its_id() {
        let t = TempNotes::new("foreign-titles");
        let folder = general();
        t.0.create_note(&folder, "own").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        fs::write(dir.join("Bidi.md"), "marker-bidi-1e4").unwrap();
        fs::write(dir.join("Long.md"), "marker-long-7c9").unwrap();
        let bidi = "00000000-0000-4000-8000-000000000201";
        let long = "00000000-0000-4000-8000-000000000202";
        let overlong = "x".repeat(MAX_TITLE_CHARS + 1);
        push_entries(
            &dir,
            &[
                serde_json::json!({ "id": bidi, "title": "abc\u{202E}gpj.md", "file": "Bidi.md", "order": 1 }),
                serde_json::json!({ "id": long, "title": overlong, "file": "Long.md", "order": 2 }),
            ],
        );
        let before = fs::read(dir.join(META_FILE)).unwrap();

        let listed = t.0.list_notes(&folder).unwrap();
        let title = |id: &str| listed.iter().find(|n| n.id == id).unwrap().title.clone();
        assert_eq!(title(bidi), "abcgpj.md");
        assert_eq!(title(long), "Long", "the file's stem stands in");
        for note in &listed {
            assert!(validate_title(&note.title).is_ok_and(|ok| ok == note.title));
        }
        let hits = t.0.search("marker-bidi").unwrap();
        assert_eq!(hits[0].title, "abcgpj.md");
        assert_eq!(
            fs::read(dir.join(META_FILE)).unwrap(),
            before,
            "reading alone rewrites nothing"
        );

        t.0.delete_note(&folder, bidi).unwrap();
        t.0.delete_note(&folder, long).unwrap();
        // A trash record another program wrote with such a title keeps its ID too.
        let trash_meta = dir.join(TRASH_DIR).join(TRASH_META_FILE);
        let mut records: Value = serde_json::from_slice(&fs::read(&trash_meta).unwrap()).unwrap();
        for item in records["items"].as_array_mut().unwrap() {
            if item["id"] == bidi {
                item["title"] = Value::from("x\u{202E}y\u{7}");
            }
        }
        fs::write(&trash_meta, records.to_string()).unwrap();
        let trashed = t.0.list_trash(&folder).unwrap();
        let ids: HashSet<&str> = trashed.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, HashSet::from([bidi, long]), "{trashed:?}");
        for record in &trashed {
            assert!(validate_title(&record.title).is_ok_and(|ok| ok == record.title));
        }
        assert_eq!(t.0.restore_note(&folder, bidi).unwrap(), bidi);
    }

    /// Security review H2: two entries for one note (the same ID, or the same file in another
    /// case) would give it two editors; the first entry wins, the others are dropped.
    #[test]
    fn duplicate_index_entries_are_dropped_and_the_first_wins() {
        let t = TempNotes::new("duplicate-entries");
        let folder = general();
        let own = t.0.create_note(&folder, "own").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        fs::write(dir.join("other.md"), "marker-other-3d1").unwrap();
        let second = "00000000-0000-4000-8000-000000000301";
        push_entries(
            &dir,
            &[
                serde_json::json!({ "id": second, "title": "again", "file": "OWN.md", "order": 5 }),
                serde_json::json!({ "id": own, "title": "same id", "file": "other.md", "order": 6 }),
            ],
        );
        let listed = t.0.list_notes(&folder).unwrap();
        assert_eq!(listed.len(), 2, "{listed:?}");
        assert_eq!(listed[0].id, own);
        assert_eq!(listed[0].title, "own");
        // The duplicate ID's file comes back as a note of its own, under its derived ID.
        assert_eq!(listed[1].id, stable_id(GENERAL_KEY, "other.md"));
        assert!(matches!(
            t.0.read_note(&folder, second),
            Err(NotesError::UnknownNote)
        ));
        assert_eq!(t.0.read_note(&folder, &own).unwrap(), "");
    }

    /// Security review N2: an index whose rewrite would be larger than the store reads back is
    /// refused with `too-large` and left as it is, so the scope does not lock itself out.
    #[test]
    fn an_index_too_large_to_read_back_is_not_written() {
        let t = TempNotes::new("index-too-large");
        let folder = general();
        t.0.create_note(&folder, "own").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let path = dir.join(META_FILE);
        let mut meta: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        // Compact this is below the read limit; written back pretty it is far above it.
        meta["marker-padding"] = Value::Array(vec![Value::from(1); MAX_META_BYTES / 3]);
        let compact = serde_json::to_vec(&meta).unwrap();
        assert!(compact.len() < MAX_META_BYTES);
        fs::write(&path, &compact).unwrap();

        assert_eq!(t.0.list_notes(&folder).unwrap().len(), 1);
        let refused = t.0.create_note(&folder, "next").unwrap_err();
        assert_eq!(refused.code(), "too-large", "{refused}");
        assert_eq!(fs::read(&path).unwrap(), compact);
        assert_eq!(t.0.list_notes(&folder).unwrap().len(), 1, "still readable");
    }

    /// Security review N2: a scope adopts files only up to its limit, the same ones on every
    /// read of a folder below the listing limit (the first by name); a new note or a restore at
    /// the limit is refused with `too-large`, and the index stays readable.
    #[test]
    fn a_full_scope_adopts_no_more_files_and_refuses_new_notes() {
        let t = TempNotes::new("scope-full");
        let store = t.0.clone().with_max_notes(3);
        let folder = general();
        let gone = store.create_note(&folder, "gone").unwrap();
        store.delete_note(&folder, &gone).unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        for name in ["d.md", "a.md", "c.md", "b.md"] {
            fs::write(dir.join(name), "marker-flood-5f0").unwrap();
        }
        let titles = |store: &NotesStore| -> Vec<String> {
            store
                .list_notes(&folder)
                .unwrap()
                .into_iter()
                .map(|n| n.title)
                .collect()
        };
        assert_eq!(titles(&store), ["a", "b", "c"]);
        assert_eq!(titles(&store), ["a", "b", "c"], "the same ones again");
        let refused = store.create_note(&folder, "new").unwrap_err();
        assert_eq!(refused.code(), "too-large", "{refused}");
        assert!(!dir.join("new.md").exists());
        assert_eq!(
            store.restore_note(&folder, &gone).unwrap_err().code(),
            "too-large"
        );
        let orders: Vec<u32> = store
            .list_notes(&folder)
            .unwrap()
            .iter()
            .map(|n| n.order)
            .collect();
        assert_eq!(orders, [0, 1, 2]);
        // Below the limit again, the next file is adopted.
        let first = store.list_notes(&folder).unwrap()[0].id.clone();
        store.delete_note(&folder, &first).unwrap();
        assert_eq!(titles(&store), ["b", "c", "d"]);
    }

    /// Security review H1: the scopes listed, searched and watched are bounded and the same on
    /// every pass; General is never pushed out.
    #[test]
    fn scope_listings_are_bounded_and_keep_general() {
        let t = TempNotes::new("scope-cap");
        let root = t.0.root();
        let keys: Vec<String> = (0..5).map(|n| format!("{n:032x}")).collect();
        for key in keys.iter().rev().chain([&GENERAL_KEY.to_owned()]) {
            fs::create_dir_all(root.join(key)).unwrap();
        }
        fs::create_dir_all(root.join("not a scope")).unwrap();
        let capped = scope_keys_capped(root, 100, 3).unwrap();
        assert_eq!(capped, [GENERAL_KEY, keys[0].as_str(), keys[1].as_str()]);
        assert_eq!(scope_keys_capped(root, 100, 3).unwrap(), capped);
        // A listing cut short still finds General by its name.
        let cut = scope_keys_capped(root, 1, 10).unwrap();
        assert_eq!(cut[0], GENERAL_KEY);
        assert!(cut.len() <= 2, "{cut:?}");
        assert_eq!(scope_keys(root).unwrap().len(), 6);
    }

    /// Review of N2: files are adopted only while the index stays below its byte limit, so a
    /// scope of long names never locks itself out: deleting a note still works, and the room it
    /// frees takes the next file.
    #[test]
    fn adoption_keeps_the_index_below_its_byte_limit() {
        let t = TempNotes::new("index-bytes");
        let folder = general();
        t.0.create_note(&folder, "own").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let base = fs::metadata(dir.join(META_FILE)).unwrap().len() as usize;
        let limit = base + 1200;
        let store = t.0.clone().with_max_index_bytes(limit);
        let names: Vec<String> = (0..6)
            .map(|n| format!("{n}{}.md", "x".repeat(200)))
            .collect();
        for name in &names {
            fs::write(dir.join(name), "marker-long-6a2").unwrap();
        }
        let files = |store: &NotesStore| -> Vec<String> {
            let meta: Value =
                serde_json::from_slice(&fs::read(dir.join(META_FILE)).unwrap()).unwrap();
            assert_eq!(
                store.list_notes(&folder).unwrap().len(),
                meta["notes"].as_array().unwrap().len()
            );
            meta["notes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n["file"].as_str().unwrap().to_owned())
                .collect()
        };
        store.list_notes(&folder).unwrap();
        let adopted = files(&store);
        let long = adopted.len() - 1;
        assert!(long >= 1 && long < names.len(), "{adopted:?}");
        assert!(fs::metadata(dir.join(META_FILE)).unwrap().len() as usize <= limit);
        assert_eq!(adopted[1..], names[..long], "the first by name");

        let first = store.list_notes(&folder).unwrap()[1].id.clone();
        store.delete_note(&folder, &first).unwrap();
        store.list_notes(&folder).unwrap();
        let after = files(&store);
        assert_eq!(
            after.len(),
            adopted.len(),
            "the freed room took the next file"
        );
        assert!(after.contains(&names[long]), "{after:?}");
    }

    /// ADR 0029: a batch holds every note to `create_note`'s rules one by one (title, size, room
    /// of the scope) and makes the others; once the scope is full the rest is refused alike.
    #[test]
    fn create_notes_holds_each_note_to_the_rules_of_a_new_note() {
        let t = TempNotes::new("batch-rules");
        let store = t.0.clone().with_max_notes(3);
        let folder = general();
        let first = store.create_note(&folder, "Kept").unwrap();
        let too_big = "x".repeat(MAX_NOTE_BYTES + 1);
        let results = store
            .create_notes(
                &folder,
                &[
                    ("A".to_owned(), "a".to_owned()),
                    (" ".to_owned(), "no title".to_owned()),
                    ("Big".to_owned(), too_big),
                    ("B".to_owned(), "b".to_owned()),
                    ("C".to_owned(), "c".to_owned()),
                ],
            )
            .unwrap();
        let codes: Vec<Option<&str>> = results
            .iter()
            .map(|result| result.as_ref().err().map(NotesError::code))
            .collect();
        assert_eq!(
            codes,
            [
                None,
                Some("invalid-title"),
                Some("too-large"),
                None,
                Some("too-large")
            ]
        );
        let mut titles: Vec<String> = store
            .list_notes(&folder)
            .unwrap()
            .into_iter()
            .map(|note| note.title)
            .collect();
        titles.sort();
        assert_eq!(titles, ["A", "B", "Kept"]);
        let a = results[0].as_ref().unwrap();
        assert_eq!(store.read_note(&folder, a).unwrap(), "a");
        assert_eq!(store.read_note(&folder, &first).unwrap(), "");
        let dir = t.0.root().join(GENERAL_KEY);
        assert!(!names(&dir).iter().any(|name| name.starts_with("Big")));
    }

    /// ADR 0029: when `folder.json` cannot be saved, the files the batch made go again, so none of
    /// them comes back as an adopted note, and the call fails as a whole.
    #[test]
    fn create_notes_removes_its_files_when_the_index_cannot_be_saved() {
        let t = TempNotes::new("batch-rollback");
        let folder = general();
        t.0.create_note(&folder, "own").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let limit = fs::metadata(dir.join(META_FILE)).unwrap().len() as usize + 10;
        let store = t.0.clone().with_max_index_bytes(limit);
        let before = snapshot_except(&dir, &[SCOPE_LOCK_FILE]);
        let notes: Vec<(String, String)> = (0..3)
            .map(|n| (format!("Imported {n}"), format!("text {n}")))
            .collect();
        let refused = store.create_notes(&folder, &notes).unwrap_err();
        assert_eq!(refused.code(), "too-large", "{refused}");
        assert_eq!(snapshot_except(&dir, &[SCOPE_LOCK_FILE]), before);
        assert_eq!(t.0.list_notes(&folder).unwrap().len(), 1);
    }

    /// Review of N2: a delete whose trash record would not fit (too many records, or too many
    /// bytes) is refused with `too-large` before anything moves; the note stays.
    #[test]
    fn a_delete_into_a_full_trash_is_refused_and_moves_nothing() {
        let t = TempNotes::new("trash-full");
        let store = t.0.clone().with_max_notes(2);
        let folder = general();
        let a = store.create_note(&folder, "a").unwrap();
        let b = store.create_note(&folder, "b").unwrap();
        store.delete_note(&folder, &a).unwrap();
        store.delete_note(&folder, &b).unwrap();
        let c = store.create_note(&folder, "c").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let before = snapshot_except(&dir, &[SCOPE_LOCK_FILE]);
        let refused = store.delete_note(&folder, &c).unwrap_err();
        assert_eq!(refused.code(), "too-large", "{refused}");
        assert_eq!(snapshot_except(&dir, &[SCOPE_LOCK_FILE]), before);
        assert_eq!(store.list_notes(&folder).unwrap()[0].id, c);
        assert_eq!(store.list_trash(&folder).unwrap().len(), 2);

        // The same when the record would make trash.json too large.
        let t = TempNotes::new("trash-bytes");
        let id = t.0.create_note(&folder, "d").unwrap();
        let gone = t.0.create_note(&folder, "e").unwrap();
        t.0.delete_note(&folder, &gone).unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let trash_index = dir.join(TRASH_DIR).join(TRASH_META_FILE);
        let mut record: Value = serde_json::from_slice(&fs::read(&trash_index).unwrap()).unwrap();
        record["marker-padding"] = Value::from("p".repeat(2000));
        fs::write(&trash_index, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
        let limit = fs::metadata(&trash_index).unwrap().len() as usize + 50;
        let store = t.0.clone().with_max_index_bytes(limit);
        let before = snapshot_except(&dir, &[SCOPE_LOCK_FILE]);
        let refused = store.delete_note(&folder, &id).unwrap_err();
        assert_eq!(refused.code(), "too-large", "{refused}");
        assert_eq!(snapshot_except(&dir, &[SCOPE_LOCK_FILE]), before);
    }

    /// Review of N2: a skipped, unsafe or replaced entry is logged once per index file and
    /// process, not on every read.
    #[test]
    fn index_findings_are_logged_once_per_file() {
        let t = TempNotes::new("log-once");
        let path = t.1.path().join(META_FILE);
        assert!(log_once(&path, "marker-kind", "x"));
        assert!(!log_once(&path, "marker-kind", "x"));
        assert!(log_once(&path, "marker-other", "x"));
        assert!(log_once(&t.1.path().join("other.json"), "marker-kind", "x"));
    }

    /// Security review N3: a scope whose lock cannot be taken (here a folder named `.lock`) can
    /// still be read, also when the read finds a file to adopt; only writes fail.
    #[test]
    fn a_scope_without_its_lock_can_still_be_read() {
        let t = TempNotes::new("lock-unavailable");
        let folder = general();
        let id = t.0.create_note(&folder, "own").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        fs::remove_file(dir.join(SCOPE_LOCK_FILE)).unwrap();
        fs::create_dir_all(dir.join(SCOPE_LOCK_FILE)).unwrap();
        fs::write(dir.join("from outside.md"), "marker-outside-2a8").unwrap();
        let before = fs::read(dir.join(META_FILE)).unwrap();

        let listed = t.0.list_notes(&folder).unwrap();
        assert_eq!(listed.len(), 2, "{listed:?}");
        let adopted = stable_id(GENERAL_KEY, "from outside.md");
        assert!(listed.iter().any(|n| n.id == adopted));
        assert_eq!(
            t.0.read_note(&folder, &adopted).unwrap(),
            "marker-outside-2a8"
        );
        assert_eq!(t.0.title(&folder, &id).unwrap(), "own");
        assert_eq!(fs::read(dir.join(META_FILE)).unwrap(), before);
        // The trash is read the same way.
        fs::create_dir_all(dir.join(TRASH_DIR)).unwrap();
        fs::write(dir.join(TRASH_DIR).join("1-gone.md"), "x").unwrap();
        assert_eq!(t.0.list_trash(&folder).unwrap().len(), 1);

        assert_eq!(t.0.write_note(&folder, &id, "x").unwrap_err().code(), "io");
        assert_eq!(t.0.create_note(&folder, "new").unwrap_err().code(), "io");
        assert_eq!(t.0.delete_note(&folder, &id).unwrap_err().code(), "io");
    }

    /// Security review N4: the legacy migration changes `folder.json` and the trash only under
    /// the scope lock; a scope whose lock is held is skipped and migrated on a later start.
    #[test]
    fn migration_skips_a_scope_whose_lock_is_held() {
        let t = TempNotes::new("migrate-locked");
        let old_id = t.0.create_note(&general(), "old").unwrap();
        let gone = t.0.create_note(&project(), "gone").unwrap();
        t.0.delete_note(&project(), &gone).unwrap();
        make_legacy(t.0.root());
        t.0.create_note(&general(), "new").unwrap();
        let general_dir = t.0.root().join(GENERAL_KEY);
        let project_dir = t.0.root().join(folder_key(&project()).unwrap());
        let legacy = t.0.root().join(LEGACY_GENERAL_KEY);
        let quick = t.0.clone().with_lock_wait(Duration::from_millis(50));

        let held = (
            lock_scope(&general_dir, SCOPE_LOCK_WAIT).unwrap(),
            lock_scope(&project_dir, SCOPE_LOCK_WAIT).unwrap(),
        );
        let before = snapshot_except(t.0.root(), &[SCOPE_LOCK_FILE]);
        quick.migrate_legacy_layout();
        let after = snapshot_except(t.0.root(), &[SCOPE_LOCK_FILE]);
        assert_eq!(after, before, "nothing moved under a held lock");
        assert!(project_dir.join(LEGACY_TRASH_DIR).is_dir());
        assert!(legacy.is_dir());

        drop(held);
        quick.migrate_legacy_layout();
        assert!(!legacy.exists());
        assert!(!project_dir.join(LEGACY_TRASH_DIR).exists());
        assert!(project_dir.join(TRASH_DIR).is_dir());
        let notes = t.0.list_notes(&general()).unwrap();
        assert!(notes.iter().any(|n| n.id == old_id), "{notes:?}");
    }

    #[cfg(unix)]
    #[test]
    fn unix_permissions_only_for_owner() {
        use std::os::unix::fs::PermissionsExt;
        let t = TempNotes::new("mode");
        let id = t.0.create_note(&general(), "x").unwrap();
        t.0.write_note(&general(), &id, "y").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join("x.md")), 0o600);
        assert_eq!(mode(&dir.join(META_FILE)), 0o600);
    }

    /// A scan's read counts every byte it reads against the budget, reads no file it can tell is
    /// too large or does not fit, and tells "never readable in this state" (too large, not UTF-8)
    /// apart from "not this time" (no room left, changed while read).
    #[test]
    fn scan_reads_count_against_the_budget() {
        let read = |content: &[u8], len: usize, budget: usize| {
            let mut left = budget;
            let answer = read_counted(content, len as u64, &mut left);
            (answer, budget - left)
        };
        assert_eq!(read(b"note", 4, 100), (ScanRead::Text("note".into()), 4));
        assert_eq!(read(b"note", 4, 4), (ScanRead::Text("note".into()), 4));
        assert_eq!(read(&[b'a', 0xff, 0xfe], 3, 100), (ScanRead::Unreadable, 3));
        // Too large by its length: not a byte read, nothing taken off.
        let big = vec![b'x'; MAX_NOTE_BYTES + 1];
        assert_eq!(read(&big, big.len(), usize::MAX), (ScanRead::Unreadable, 0));
        // A note that does not fit the budget left is not read; a smaller one later still is.
        assert_eq!(read(b"note", 4, 3), (ScanRead::Skipped, 0));
        // A file that grew past its length while read: what was read up to the cap counts, and
        // it is tried again rather than taken as too large for this state.
        assert_eq!(
            read(&big, 4, usize::MAX),
            (ScanRead::Skipped, MAX_NOTE_BYTES + 1)
        );
        assert_eq!(read(b"a longer note", 4, 6), (ScanRead::Skipped, 6));
        // A file that shrank below its length while read is tried again as well: its text is
        // not the one of the state it was opened in (security review H1).
        assert_eq!(read(b"no", 4, 100), (ScanRead::Skipped, 2));
        assert_eq!(read(b"", 4, 100), (ScanRead::Skipped, 0));
    }

    /// The file side of [`read_within`]: a file above the limit is answered from its length (the
    /// budget is untouched, so not a byte was read), one that is gone or no file is skipped.
    #[test]
    fn scan_reads_skip_large_files_unread() {
        let dir = crate::test_support::TempDir::new("notes-read-within");
        let large = dir.path().join("large.md");
        fs::write(&large, vec![b'x'; MAX_NOTE_BYTES + 1]).unwrap();
        let mut budget = 10;
        assert_eq!(read_within(&large, None, &mut budget), ScanRead::Unreadable);
        assert_eq!(budget, 10);
        let small = dir.path().join("small.md");
        fs::write(&small, "small").unwrap();
        assert_eq!(
            read_within(&small, None, &mut budget),
            ScanRead::Text("small".into())
        );
        assert_eq!(budget, 5);
        assert_eq!(
            read_within(&dir.path().join("gone.md"), None, &mut budget),
            ScanRead::Skipped
        );
        assert_eq!(
            read_within(dir.path(), None, &mut budget),
            ScanRead::Skipped
        );
        assert_eq!(budget, 5);
    }

    /// Security review H1: with a stamp, only a file still in that state is read. One in another
    /// state (swapped or rewritten since the stamp was taken) is skipped before a byte is read, so
    /// neither its text nor "unreadable" is answered for a state it does not have.
    #[test]
    fn scan_reads_only_the_stamped_state() {
        let dir = crate::test_support::TempDir::new("notes-read-stamped");
        let note = dir.path().join("note.md");
        fs::write(&note, "[[Ideas]]").unwrap();
        let stamp = state_of(&note).unwrap();
        let mut budget = 100;
        assert_eq!(
            read_within(&note, Some(&stamp), &mut budget),
            ScanRead::Text("[[Ideas]]".into())
        );
        assert_eq!(budget, 91);

        // Rewritten after the stamp: another length, so another state on any file clock.
        fs::write(&note, "something else").unwrap();
        assert_eq!(
            read_within(&note, Some(&stamp), &mut budget),
            ScanRead::Skipped
        );
        assert_eq!(budget, 91);
        // Too large now: not answered as unreadable for the stamp of the small file.
        fs::write(&note, vec![b'x'; MAX_NOTE_BYTES + 1]).unwrap();
        assert_eq!(
            read_within(&note, Some(&stamp), &mut budget),
            ScanRead::Skipped
        );
        // Swapped for another file by a rename: skipped as well.
        let other = dir.path().join("other.md");
        fs::write(&other, "foreign").unwrap();
        fs::rename(&other, &note).unwrap();
        assert_eq!(
            read_within(&note, Some(&stamp), &mut budget),
            ScanRead::Skipped
        );
        assert_eq!(budget, 91);
        // Its own state reads it.
        let stamp = state_of(&note).unwrap();
        assert_eq!(
            read_within(&note, Some(&stamp), &mut budget),
            ScanRead::Text("foreign".into())
        );
        assert_eq!(budget, 84);
    }

    /// Titles in scripts of three and four bytes per character, and emoji of several characters:
    /// a file name counts in bytes on Linux and macOS, and the trash adds its time stamp.
    fn long_titles() -> [String; 4] {
        [
            "\u{6F22}".repeat(MAX_TITLE_CHARS),
            "\u{1F600}".repeat(MAX_TITLE_CHARS),
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}".repeat(40),
            format!("a{}", "\u{1F1E9}\u{1F1EA}".repeat(99)),
        ]
    }

    #[test]
    fn a_note_with_a_long_title_of_wide_characters_stays_through_its_whole_life() {
        let folder = general();
        for title in long_titles() {
            let t = TempNotes::new("wide-titles");
            let dir = t.0.root().join(GENERAL_KEY);
            let ids = || -> Vec<String> {
                let listed = t.0.list_notes(&folder).unwrap();
                listed.into_iter().map(|note| note.id).collect()
            };
            // Twice, so the second gets a ` (2)`.
            let id = t.0.create_note(&folder, &title).unwrap();
            let second = t.0.create_note(&folder, &title).unwrap();
            t.0.write_note(&folder, &id, "marker-wide").unwrap();
            assert_eq!(ids(), [id.clone(), second.clone()], "{title}");
            let made =
                t.0.create_notes(&folder, &[(title.clone(), "imported".to_owned())])
                    .unwrap();
            let third = made[0].as_ref().unwrap().clone();
            assert!(ids().contains(&third));
            t.0.rename_note(&folder, &id, "Plan").unwrap();
            t.0.rename_note(&folder, &id, &title).unwrap();
            assert!(ids().contains(&id));
            t.0.delete_note(&folder, &id).unwrap();
            let trash = t.0.list_trash(&folder).unwrap();
            assert_eq!(trash.len(), 1, "{title}");
            assert_eq!(trash[0].id, id);
            for name in names(&dir).iter().chain(&names(&dir.join(TRASH_DIR))) {
                assert!(name.len() <= 255, "{} bytes", name.len());
            }
            assert_eq!(t.0.restore_note(&folder, &id).unwrap(), id);
            assert_eq!(t.0.read_note(&folder, &id).unwrap(), "marker-wide");
        }
    }

    /// A file the app made before names were limited in bytes: it shows up again under its ID and
    /// title, and can be deleted, restored and renamed.
    #[cfg(windows)]
    #[test]
    fn a_long_file_from_before_the_byte_limit_shows_up_again() {
        let t = TempNotes::new("wide-existing");
        let folder = general();
        let id = t.0.create_note(&folder, "Plan").unwrap();
        t.0.write_note(&folder, &id, "marker-old-wide").unwrap();
        let dir = t.0.root().join(GENERAL_KEY);
        let old = format!("{}.md", "\u{1F600}".repeat(MAX_STEM_CHARS));
        assert!(old.len() > 255);
        fs::rename(dir.join("Plan.md"), dir.join(&old)).unwrap();
        let index = fs::read_to_string(dir.join(META_FILE)).unwrap();
        fs::write(dir.join(META_FILE), index.replace("Plan.md", &old)).unwrap();
        let listed = t.0.list_notes(&folder).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(
            (listed[0].id.as_str(), listed[0].title.as_str()),
            (&*id, "Plan")
        );
        // Reading renames nothing: Hangar may have the file open.
        assert!(dir.join(&old).is_file());
        t.0.delete_note(&folder, &id).unwrap();
        assert_eq!(t.0.list_trash(&folder).unwrap()[0].id, id);
        assert!(names(&dir.join(TRASH_DIR))
            .iter()
            .all(|name| name.len() <= 255));
        t.0.restore_note(&folder, &id).unwrap();
        assert_eq!(t.0.read_note(&folder, &id).unwrap(), "marker-old-wide");
        assert!(dir.join("Plan.md").is_file());
    }

    /// Data kept by note ID is cleaned up by this answer, so it must not come from a moment in
    /// which a note is on its way between the list and the trash.
    #[test]
    fn the_ids_are_not_told_while_another_program_changes_the_folder() {
        let dir = crate::test_support::TempDir::new("indexed-ids-held");
        let mut store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
        store.lock_wait = Duration::from_millis(50);
        let general = NoteFolder::general();
        let id = store.create_note(&general, "Kept").unwrap();
        let held = store
            .lock_scope(&store.folder_dir(&general).unwrap())
            .unwrap();
        assert!(store.indexed_ids(&general).is_err());
        drop(held);
        assert!(store.indexed_ids(&general).unwrap().unwrap().contains(&id));
    }
}
