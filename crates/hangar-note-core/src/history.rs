//! Earlier versions of a note (ADR 0019): copies of a note's text that Hangar Note keeps in its own
//! local data folder, never in Hangar's notes folder and never in a folder Hangar Drive syncs.
//!
//! ```text
//! <data folder>/history/                  (a development root: history-dev-<16 hex>/)
//!   .lock                                 held around every change of the tree
//!   <scope key>/<note id>/<millis>-<k>.txt one earlier version, the note's bytes as they were
//!   shared-<vault>/<note id>/<millis>-<k>.note
//!                                         one earlier version of a shared note: the sealed file
//!                                         exactly as it was, never its plaintext (ADR 0023)
//! ```
//!
//! Each version is a file of its own, written once atomically (`fsio::write_atomic`) and never
//! changed again, so a reader needs no lock; creating and removing versions happens under
//! `.lock`, held for one note folder at a time and never taken while a lock of the notes is held
//! (security review M1). `<k>` names why it was kept ([`VersionKind`]). Nothing here holds a title or a path:
//! the folder names are the scope key and the note's ID, both checked before they become a path.
//!
//! The folder is Hangar Note's own, yet treated as untrusted: names that are not exactly a version
//! are never read or removed, links are never followed, at most [`MAX_ENTRIES_READ`] entries of a
//! folder are looked at, and no file over the note limit is read.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::fsio::{
    create_private_dir, is_link_meta, lock, read_capped, storage_log_io, take_lock, write_atomic,
    StorageCode,
};
use crate::images::without_images;
use crate::locked::away::LockedAway;
use crate::locked::LOCKED_SCOPE_PREFIX;
use crate::notes::{check_id, content_version, GENERAL_KEY, MAX_NOTE_BYTES};
use crate::vault::looks::SHARED_SCOPE_PREFIX;
use hangar_team_crypto::notes::MAX_FILE_LEN;

/// The folder in Hangar Note's data folder.
pub const HISTORY_DIR: &str = "history";
/// A new version from saving at most this often per note: a session of typing leaves one
/// version per ten minutes, not one per pause.
pub const KEEP_EVERY_MS: u64 = 10 * 60 * 1000;
/// At most this many versions per note; the oldest go first.
pub const MAX_PER_NOTE: usize = 50;
/// Versions older than this go.
pub const MAX_AGE_MS: u64 = 60 * 24 * 60 * 60 * 1000;
/// A gap between two looks at the clock from which on it may just as well have jumped: nothing is
/// removed by age then until the new time has held for [`CLOCK_PROOF_MS`].
const CLOCK_JUMP_MS: u64 = 30 * 24 * 60 * 60 * 1000;
/// How long a time after a jump has to go on before versions expire by it.
const CLOCK_PROOF_MS: u64 = 3 * 24 * 60 * 60 * 1000;
/// A clock set back by at most this much (a time server, a thread that asked a moment earlier) is
/// the same time still.
const CLOCK_SLACK_MS: u64 = 24 * 60 * 60 * 1000;
/// The time last seen is written again after this long, so a save does not write it every time.
const CLOCK_NOTE_MS: u64 = 60 * 60 * 1000;
/// The time last seen, in the tree's folder; no scope is named like this.
const CLOCK_FILE: &str = "clock.json";
/// At most this many bytes of versions per note (sixteen notes at the note limit).
pub const MAX_NOTE_HISTORY_BYTES: u64 = 16 * 1024 * 1024;
/// At most this many bytes of versions in all; the oldest of every note go first.
pub const MAX_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
/// A change that removes at least this many bytes is a large deletion, kept at once.
pub const BIG_CUT_BYTES: usize = 1000;
/// A change that removes at least this many bytes and half of the note is a large deletion too.
pub const BIG_CUT_MIN_BYTES: usize = 100;
/// At most this many entries of one folder are looked at.
pub const MAX_ENTRIES_READ: usize = 2000;
/// At most this many note folders per sweep.
const MAX_NOTES_SWEPT: usize = 20_000;
/// The characters of a version's preview line.
pub const PREVIEW_CHARS: usize = 120;
/// As every own data file: a change takes milliseconds, so running out means a hang.
pub(crate) const LOCK_WAIT: Duration = Duration::from_secs(2);
const LOCK_RETRY: Duration = Duration::from_millis(5);
/// How long a version before a large deletion waits for the tree's lock after its save; every
/// change of the tree holds it for one note folder only, a few milliseconds.
const SHORT_WAIT: Duration = Duration::from_millis(50);
/// A scope's orphaned versions are looked for at most this often.
const PRUNE_EVERY: Duration = Duration::from_secs(60);
/// After this many new versions the limits of the whole tree are enforced again.
const SWEEP_EVERY: usize = 50;
/// At most this many notes are remembered as seen in this run.
const MAX_SEEN: usize = 10_000;
const LOCK_FILE: &str = ".lock";

/// What a scope's versions hold: a private note's text, or a shared note's sealed file (ADR
/// 0023). The scope's name decides it, so one kind is never read as the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Space {
    /// `general` or 32 hex digits: the note's bytes, `.txt`, at most a note's size.
    Plain,
    /// `shared-<vault id>` and `locked-<vault id>` (ADR 0053): the sealed `.note` file as it was, at most a sealed file's size.
    Sealed,
}

impl Space {
    fn of(scope: &str) -> Option<Self> {
        if scope == GENERAL_KEY || is_hex32(scope) {
            Some(Self::Plain)
        } else if scope
            .strip_prefix(SHARED_SCOPE_PREFIX)
            .or_else(|| scope.strip_prefix(LOCKED_SCOPE_PREFIX))
            .is_some_and(is_hex32)
        {
            Some(Self::Sealed)
        } else {
            None
        }
    }

    const fn extension(self) -> &'static str {
        match self {
            Self::Plain => "txt",
            Self::Sealed => "note",
        }
    }

    const fn max_bytes(self) -> usize {
        match self {
            Self::Plain => MAX_NOTE_BYTES,
            Self::Sealed => MAX_FILE_LEN,
        }
    }

    /// Nothing worth keeping: blank text, or an empty file.
    fn blank(self, bytes: &[u8]) -> bool {
        match self {
            Self::Plain => std::str::from_utf8(bytes).is_ok_and(|text| text.trim().is_empty()),
            Self::Sealed => bytes.is_empty(),
        }
    }
}

/// Why a version was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum VersionKind {
    /// The text before a save, at most every [`KEEP_EVERY_MS`].
    Edit,
    /// The text before a save that removed much of it.
    Cut,
    /// The text before an earlier version was brought back, so that can be undone.
    Restore,
    /// A text another program (Hangar, a sync) wrote, as Hangar Note read it.
    Outside,
}

impl VersionKind {
    const ALL: [Self; 4] = [Self::Edit, Self::Cut, Self::Restore, Self::Outside];

    const fn letter(self) -> char {
        match self {
            Self::Edit => 'e',
            Self::Cut => 'c',
            Self::Restore => 'r',
            Self::Outside => 'o',
        }
    }

    fn from_letter(letter: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| letter.len() == 1 && letter.starts_with(kind.letter()))
    }
}

/// A version's name: when it was kept, in milliseconds since the epoch, and why. It is all a window
/// learns of where a version lies (`<at>-<k>`, the file name without its extension).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VersionId {
    pub at: u64,
    pub kind: VersionKind,
}

impl VersionId {
    /// Exactly `<digits>-<letter>`: 1 to 20 ASCII digits that fit a `u64`, a dash, one known letter.
    pub fn parse(text: &str) -> Option<Self> {
        let (at, letter) = text.split_once('-')?;
        if at.is_empty() || at.len() > 20 || !at.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(Self {
            at: at.parse().ok()?,
            kind: VersionKind::from_letter(letter)?,
        })
    }

    fn from_file_name(name: &str, space: Space) -> Option<Self> {
        let stem = name.strip_suffix(space.extension())?.strip_suffix('.')?;
        Self::parse(stem)
    }

    fn file_name(self, space: Space) -> String {
        format!("{self}.{}", space.extension())
    }
}

impl std::fmt::Display for VersionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}-{}", self.at, self.kind.letter())
    }
}

/// A version as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionRow {
    pub id: String,
    pub at: u64,
    pub kind: VersionKind,
    pub bytes: u64,
    /// The first line with text, at most [`PREVIEW_CHARS`] characters; `None` where it is not
    /// known without opening the version (a team note's, ADR 0023).
    pub preview: Option<String>,
    /// The version holds exactly the note's text as it is now.
    pub same: bool,
}

/// How many versions are kept and how large they are, for the settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySummary {
    pub count: usize,
    pub bytes: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    /// Shown and logged without the path (security review B3).
    #[error("{}", storage_log_io(path, source))]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// No such version (gone with the limits, or never there).
    #[error("No such earlier version")]
    Unknown,
    /// Not a version's name, or not a note's.
    #[error("Not an earlier version")]
    InvalidId,
    /// The version is no text Hangar Note could show.
    #[error("The earlier version is no text")]
    NotText,
    /// Keeping earlier versions is switched off, or not possible in this data folder.
    #[error("Earlier versions are off")]
    Off,
}

/// Restoring while keeping versions is off: nothing can be kept before the note is written.
pub const VERSIONS_OFF_CODE: &str = "versions-off";

impl HistoryError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io { source, .. } => StorageCode::of(source).as_str(),
            Self::Unknown => StorageCode::NotFound.as_str(),
            Self::InvalidId => crate::notes::INVALID_ID_CODE,
            Self::NotText => crate::notes::INVALID_CODE,
            Self::Off => VERSIONS_OFF_CODE,
        }
    }
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> HistoryError + '_ {
    move |source| HistoryError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Whether a save that replaces `old` with `new` removes much of the note: the bytes between the
/// common start and the common end that are gone, at least [`BIG_CUT_BYTES`], or at least
/// [`BIG_CUT_MIN_BYTES`] and half of `old`. A rewrite counts as well: it removes the old text.
pub fn big_cut(old: &str, new: &str) -> bool {
    let (old, new) = (old.as_bytes(), new.as_bytes());
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - start;
    let end = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    let removed = old.len() - start - end;
    removed >= BIG_CUT_BYTES || (removed >= BIG_CUT_MIN_BYTES && removed * 2 >= old.len())
}

/// Whether a save that replaces `old` with `new` at `now` keeps `old` as a version, and why;
/// `newest` is when the newest version of the note was kept. Nothing for a blank `old`; a large
/// deletion always; else once [`KEEP_EVERY_MS`] passed since the newest (or the clock went back).
pub fn plan(newest: Option<u64>, now: u64, old: &str, new: &str) -> Option<VersionKind> {
    plan_by(
        newest,
        now,
        old.trim().is_empty() || old == new,
        big_cut(old, new),
    )
}

/// [`plan`] from what the caller found: `nothing` when the old text is blank or the save changes
/// nothing, `cut` when it is a large deletion ([`big_cut`]). A shared note's save decides this
/// from the plaintexts it holds, then keeps the sealed file (ADR 0023).
pub fn plan_by(newest: Option<u64>, now: u64, nothing: bool, cut: bool) -> Option<VersionKind> {
    if nothing {
        return None;
    }
    if cut {
        return Some(VersionKind::Cut);
    }
    due(newest, now).then_some(VersionKind::Edit)
}

/// Whether [`KEEP_EVERY_MS`] passed since `newest` (or there is none, or the clock went back).
fn due(newest: Option<u64>, now: u64) -> bool {
    newest.is_none_or(|at| at > now || now - at >= KEEP_EVERY_MS)
}

/// Whether a line shows any text: one with nothing but images without a description does not.
fn shows_text(line: &str) -> bool {
    !line.trim().is_empty() && !without_images(line).trim().is_empty()
}

/// The first line with text of `text`, at most [`PREVIEW_CHARS`] characters, white space made
/// plain spaces, an image as its alternative text (ADR 0038).
pub fn preview_line(text: &str) -> String {
    let line = text.lines().find(|line| shows_text(line)).unwrap_or("");
    without_images(line)
        .trim()
        .chars()
        .map(|c| {
            if c.is_whitespace() || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .take(PREVIEW_CHARS)
        .collect()
}

/// The line a version is told apart by in the list: its first line with text that the note's
/// text now lacks (a note's versions mostly share their first line, the title), else its first
/// line with text; as [`preview_line`].
pub fn distinct_line(version: &str, current: &str) -> String {
    let now: HashSet<&str> = current.lines().map(str::trim).collect();
    let mut lines = version
        .lines()
        .map(str::trim)
        .filter(|line| shows_text(line));
    let first = lines.clone().next().unwrap_or("");
    preview_line(lines.find(|line| !now.contains(line)).unwrap_or(first))
}

/// 32 lowercase hex digits, as `notes::folder_key` and a vault id's text make them.
fn is_hex32(text: &str) -> bool {
    text.len() == 32
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether `scope` names a scope folder: `general` or 32 lowercase hex digits, as
/// `notes::folder_key` makes them, or `shared-<vault id>` for shared notes (ADR 0023).
fn is_scope_name(scope: &str) -> bool {
    Space::of(scope).is_some()
}

/// Whether `id` is a note ID in its canonical lowercase form.
fn is_note_name(id: &str) -> bool {
    check_id(id).is_ok_and(|checked| checked == id)
}

/// A version file found on disk.
#[derive(Debug, Clone)]
struct Entry {
    id: VersionId,
    path: PathBuf,
    bytes: u64,
}

/// The versions in `dir`, newest first: only names that are exactly a version of `space` and only
/// plain files, at most [`MAX_ENTRIES_READ`] entries looked at. A missing folder has none; a link
/// or a file in its place is an error.
fn entries(dir: &Path, space: Space) -> io::Result<Vec<Entry>> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.is_dir() && !is_link_meta(&meta) => {}
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a plain folder",
            ))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    }
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)?.take(MAX_ENTRIES_READ) {
        let entry = entry?;
        let name = entry.file_name();
        let Some(id) = name
            .to_str()
            .and_then(|name| VersionId::from_file_name(name, space))
        else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || is_link_meta(&meta) {
            continue;
        }
        found.push(Entry {
            id,
            path,
            bytes: meta.len(),
        });
    }
    found.sort_by(|a, b| b.id.at.cmp(&a.id.at).then(b.path.cmp(&a.path)));
    Ok(found)
}

/// The plain subfolders of `dir` whose names pass `valid`, at most [`MAX_ENTRIES_READ`].
fn subfolders(dir: &Path, valid: fn(&str) -> bool) -> io::Result<Vec<(String, PathBuf)>> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.is_dir() && !is_link_meta(&meta) => {}
        Ok(_) => return Ok(Vec::new()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    }
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)?.take(MAX_ENTRIES_READ) {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !valid(&name) {
            continue;
        }
        let path = entry.path();
        if fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_dir() && !is_link_meta(&meta)) {
            found.push((name, path));
        }
    }
    Ok(found)
}

/// Removes one version file; a file that is gone already is fine.
fn remove(entry: &Entry) -> io::Result<()> {
    match fs::remove_file(&entry.path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Removes a folder once it is empty; one that still holds anything stays.
fn remove_if_empty(dir: &Path) {
    let _ = fs::remove_dir(dir);
}

/// Whether `path` is a plain folder (`true`), missing (`false`), or something else: a link, a
/// junction or reparse point, a file (an error, never followed).
fn plain_dir(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && !is_link_meta(&meta) => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a plain folder",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// `path` as a plain folder, made when missing (one level, its parent checked before), and
/// looked at again afterwards, so a link put in its place is refused rather than written through.
fn ensure_plain_dir(path: &Path) -> io::Result<()> {
    if plain_dir(path)? {
        return Ok(());
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(path) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    if plain_dir(path)? {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::NotFound, "folder vanished"))
    }
}

/// A note named by scope key and ID, as the maps of this run hold it.
type Key = (String, String);

fn key(scope: &str, id: &str) -> Key {
    (scope.to_owned(), id.to_owned())
}

/// How long a change waits for `history/.lock` (security review M1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wait {
    /// One try: a version from saving is skipped while another change holds the tree.
    None,
    /// [`SHORT_WAIT`]: a version before a large deletion, which is worth a moment.
    Short,
    /// [`LOCK_WAIT`]: restoring, clean ups and "Delete all", none of them under a lock of the notes.
    Full,
}

impl Wait {
    fn duration(self) -> Duration {
        match self {
            Self::None => Duration::ZERO,
            Self::Short => SHORT_WAIT,
            Self::Full => LOCK_WAIT,
        }
    }
}

/// The time this app last saw while cleaning up, and since when a time after a jump is on trial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClockSeen {
    seen: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trial_since: Option<u64>,
}

impl ClockSeen {
    /// What `now` says after `before`, and whether versions may expire by it. A clock that runs
    /// ahead by mistake (an empty battery, a wrong time server) would otherwise remove every
    /// version for good in one run. So a time is on trial for [`CLOCK_PROOF_MS`] when it is the
    /// first one seen (or the record could not be read), and when it lies far from the last one.
    fn at(before: Option<Self>, now: u64) -> (Self, bool) {
        let near = before.filter(|before| {
            now <= before.seen.saturating_add(CLOCK_JUMP_MS)
                && before.seen <= now.saturating_add(CLOCK_SLACK_MS)
        });
        let Some(before) = near else {
            let on_trial = Self {
                seen: now,
                trial_since: Some(now),
            };
            return (on_trial, false);
        };
        let trial_since = before
            .trial_since
            .filter(|since| now.saturating_sub(*since) < CLOCK_PROOF_MS);
        let next = Self {
            seen: now.max(before.seen),
            trial_since,
        };
        (next, trial_since.is_none())
    }
}

/// The tree of versions on disk, shared with the thread that cleans it up.
#[derive(Debug)]
struct Tree {
    root: PathBuf,
    /// When the newest version of each note was kept and its content version, in this run, so a
    /// save does not list the note's folder every time.
    newest: Mutex<HashMap<Key, Option<(u64, String)>>>,
    /// [`MAX_TOTAL_BYTES`], smaller in tests.
    max_total: u64,
    /// A clean up runs on its thread; a second one is not started meanwhile.
    sweeping: AtomicBool,
}

impl Tree {
    /// `.lock` of the tree, the folder made again first if someone removed it while the app ran.
    fn take_lock(&self, wait: Wait) -> Result<crate::fsio::HeldLock, HistoryError> {
        ensure_plain_dir(&self.root).map_err(io_error(&self.root))?;
        let path = self.root.join(LOCK_FILE);
        take_lock(&path, wait.duration(), LOCK_RETRY).map_err(io_error(&path))
    }

    /// The folder of one note's versions: its names checked, and the scope's folder and its own
    /// plain folders or missing, never a link (security review N1).
    fn note_dir(&self, scope: &str, id: &str) -> Result<PathBuf, HistoryError> {
        space_of(scope)?;
        if !is_note_name(id) {
            return Err(HistoryError::InvalidId);
        }
        let scope_dir = self.root.join(scope);
        let dir = scope_dir.join(id);
        if plain_dir(&scope_dir).map_err(io_error(&scope_dir))? {
            plain_dir(&dir).map_err(io_error(&dir))?;
        }
        Ok(dir)
    }

    /// [`Self::note_dir`], made as plain folders, for a version to be written into it.
    fn made_note_dir(&self, scope: &str, id: &str) -> Result<PathBuf, HistoryError> {
        let dir = self.note_dir(scope, id)?;
        ensure_plain_dir(&self.root).map_err(io_error(&self.root))?;
        let scope_dir = self.root.join(scope);
        ensure_plain_dir(&scope_dir).map_err(io_error(&scope_dir))?;
        ensure_plain_dir(&dir).map_err(io_error(&dir))?;
        Ok(dir)
    }

    /// The newest version of a note: from this run's memory, else from its folder.
    fn newest(&self, scope: &str, id: &str) -> Result<Option<(u64, String)>, HistoryError> {
        if let Some(known) = lock(&self.newest).get(&key(scope, id)) {
            return Ok(known.clone());
        }
        let space = space_of(scope)?;
        let dir = self.note_dir(scope, id)?;
        let found = entries(&dir, space).map_err(io_error(&dir))?;
        let newest = found.first().map(|entry| {
            let version = read_capped(&entry.path, space.max_bytes())
                .ok()
                .flatten()
                .map(|bytes| content_version(&bytes))
                .unwrap_or_default();
            (entry.id.at, version)
        });
        lock(&self.newest).insert(key(scope, id), newest.clone());
        Ok(newest)
    }

    /// Whether the note went into the locked ones: no plaintext of it is kept any more.
    fn is_locked_away(&self, scope: &str, id: &str) -> bool {
        self.root
            .parent()
            .is_some_and(|data| LockedAway::new(data).is_marked(scope, id))
    }

    /// The versions of one note folder, without their folder once empty, all under one hold of the
    /// lock; the lock is taken anew for each folder, so a long clean up never holds the tree.
    fn forget_note_dir(&self, dir: &Path, space: Space) -> Result<usize, HistoryError> {
        let _held = self.take_lock(Wait::Full)?;
        forget_dir(dir, space).map_err(io_error(dir))
    }

    /// Whether versions may expire by age at `now` ([`ClockSeen::at`]); remembers `now`. The
    /// caller holds the tree's lock. A time that cannot be kept lets nothing expire.
    fn may_expire(&self, now: u64) -> bool {
        let path = self.root.join(CLOCK_FILE);
        let before: Option<ClockSeen> = read_capped(&path, 1024)
            .ok()
            .flatten()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let (next, expire) = ClockSeen::at(before, now);
        let known = before.is_some_and(|before| {
            before.trial_since == next.trial_since && next.seen - before.seen < CLOCK_NOTE_MS
        });
        if known {
            return expire;
        }
        let written = serde_json::to_vec(&next)
            .map_err(io::Error::from)
            .and_then(|bytes| crate::fsio::write_atomic(&path, &bytes));
        if let Err(error) = written {
            eprintln!(
                "hangar-note: no version expires: {}",
                storage_log_io(&path, &error)
            );
            return false;
        }
        expire
    }

    /// The limits of the whole tree at `now` (see [`HistoryStore::sweep`]); the lock is taken for
    /// each note folder and for each version the size limit removes, never for the whole run.
    fn sweep(&self, now: u64) {
        // Asked once for the whole run: the look itself moves the time last seen.
        let expire = match self.take_lock(Wait::Full) {
            Ok(_held) => self.may_expire(now),
            Err(error) => {
                eprintln!("hangar-note: earlier versions not cleaned up: {error}");
                return;
            }
        };
        self.sweep_by(expire.then_some(now));
    }

    /// [`Tree::sweep`] with the time versions expire by, `None` for none.
    fn sweep_by(&self, now: Option<u64>) {
        let mut left: Vec<Entry> = Vec::new();
        let mut notes = 0usize;
        'scopes: for (scope, scope_dir) in subfolders(&self.root, is_scope_name).unwrap_or_default()
        {
            let Some(space) = Space::of(&scope) else {
                continue;
            };
            for (_, note_dir) in subfolders(&scope_dir, is_note_name).unwrap_or_default() {
                notes += 1;
                if notes > MAX_NOTES_SWEPT {
                    break 'scopes;
                }
                let held = match self.take_lock(Wait::Full) {
                    Ok(held) => held,
                    Err(error) => {
                        eprintln!("hangar-note: earlier versions not cleaned up: {error}");
                        continue;
                    }
                };
                if let Ok(found) = entries(&note_dir, space) {
                    left.extend(trim_note(&found, now, space));
                }
                remove_if_empty(&note_dir);
                drop(held);
            }
            remove_if_empty(&scope_dir);
        }
        let mut total: u64 = left.iter().map(|entry| entry.bytes).sum();
        if total > self.max_total {
            left.sort_by_key(|entry| entry.id.at);
            for entry in &left {
                if total <= self.max_total {
                    break;
                }
                let Ok(_held) = self.take_lock(Wait::Full) else {
                    break;
                };
                if remove(entry).is_ok() {
                    total -= entry.bytes;
                }
            }
        }
        lock(&self.newest).clear();
    }
}

/// The earlier versions of every note. Without a folder (`off`, or a data folder inside a folder
/// Hangar Drive syncs) it keeps nothing and lists nothing.
#[derive(Debug)]
pub struct HistoryStore {
    tree: Option<Arc<Tree>>,
    /// The folder `root` lies in, Hangar Note's data folder, also when `root` cannot be used.
    data_dir: Option<PathBuf>,
    /// The person's setting (on by default); a store without a folder is off whatever it says.
    enabled: AtomicBool,
    /// The content version this app last read or wrote for each note in this run: a read that
    /// finds another one saw a change from outside.
    seen: Mutex<HashMap<Key, String>>,
    /// When each scope was last looked at for orphaned versions.
    pruned: Mutex<HashMap<String, Instant>>,
    /// New versions since the last clean up of the whole tree.
    kept: AtomicUsize,
}

impl HistoryStore {
    /// The versions in `root` (created if missing). A `root` that lies in a folder Hangar Drive
    /// syncs, that is a link, or that cannot be made, keeps nothing: versions are note contents
    /// and never travel.
    pub fn open(root: &Path) -> Self {
        let made = create_private_dir(root).and_then(|()| {
            if plain_dir(root)? {
                Ok(())
            } else {
                Err(io::Error::new(io::ErrorKind::NotFound, "folder vanished"))
            }
        });
        let usable = match made {
            // The walk starts at the folder that holds `root`, which is the data folder.
            Ok(()) if crate::sync_root::in_sync_root(root) => {
                eprintln!(
                    "hangar-note: earlier versions are off: the data folder lies in a folder Hangar Drive syncs"
                );
                false
            }
            Ok(()) => true,
            Err(error) => {
                eprintln!(
                    "hangar-note: earlier versions are off: {}",
                    storage_log_io(root, &error)
                );
                false
            }
        };
        Self {
            data_dir: root.parent().map(Path::to_path_buf),
            ..Self::with_root(usable.then(|| root.to_path_buf()), MAX_TOTAL_BYTES)
        }
    }

    /// A store that keeps nothing.
    pub fn off() -> Self {
        Self::with_root(None, MAX_TOTAL_BYTES)
    }

    fn with_root(root: Option<PathBuf>, max_total: u64) -> Self {
        Self {
            tree: root.map(|root| {
                Arc::new(Tree {
                    root,
                    newest: Mutex::default(),
                    max_total,
                    sweeping: AtomicBool::new(false),
                })
            }),
            data_dir: None,
            enabled: AtomicBool::new(true),
            seen: Mutex::default(),
            pruned: Mutex::default(),
            kept: AtomicUsize::new(0),
        }
    }

    /// Hangar Note's data folder; `None` for a store that was never given a place.
    pub(crate) fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }

    /// The person's setting.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::SeqCst);
    }

    /// Whether new versions are kept.
    pub fn enabled(&self) -> bool {
        self.tree.is_some() && self.enabled.load(Ordering::SeqCst)
    }

    fn tree(&self) -> Result<&Arc<Tree>, HistoryError> {
        self.tree.as_ref().ok_or(HistoryError::Off)
    }

    /// The versions of a note, newest first, at most [`MAX_PER_NOTE`]; `current` is the note's
    /// text now, to mark the versions that hold exactly it. A store without a folder has none.
    pub fn list(
        &self,
        scope: &str,
        id: &str,
        current: &str,
    ) -> Result<Vec<VersionRow>, HistoryError> {
        plain_scope(scope)?;
        let Ok(tree) = self.tree() else {
            return Ok(Vec::new());
        };
        let dir = tree.note_dir(scope, id)?;
        let found = entries(&dir, Space::Plain).map_err(io_error(&dir))?;
        let mut rows = Vec::new();
        for entry in found.into_iter().take(MAX_PER_NOTE) {
            if entry.bytes > MAX_NOTE_BYTES as u64 {
                continue;
            }
            let Ok(Some(bytes)) = read_capped(&entry.path, MAX_NOTE_BYTES) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            rows.push(VersionRow {
                id: entry.id.to_string(),
                at: entry.id.at,
                kind: entry.id.kind,
                bytes: entry.bytes,
                preview: Some(distinct_line(&text, current)),
                same: bytes == current.as_bytes(),
            });
        }
        Ok(rows)
    }

    /// How many versions a note has, plain or sealed.
    pub(crate) fn count(&self, scope: &str, id: &str) -> Result<usize, HistoryError> {
        let Ok(tree) = self.tree() else {
            return Ok(0);
        };
        let dir = tree.note_dir(scope, id)?;
        let found = entries(&dir, space_of(scope)?).map_err(io_error(&dir))?;
        Ok(found.len())
    }

    /// One version's text.
    pub fn read(&self, scope: &str, id: &str, version: &str) -> Result<String, HistoryError> {
        plain_scope(scope)?;
        String::from_utf8(self.read_bytes(scope, id, version)?).map_err(|_| HistoryError::NotText)
    }

    /// One version's bytes, at most its space's size.
    fn read_bytes(&self, scope: &str, id: &str, version: &str) -> Result<Vec<u8>, HistoryError> {
        let space = space_of(scope)?;
        let version = VersionId::parse(version).ok_or(HistoryError::InvalidId)?;
        let path = self
            .tree()?
            .note_dir(scope, id)?
            .join(version.file_name(space));
        match read_capped(&path, space.max_bytes()) {
            Ok(Some(bytes)) => Ok(bytes),
            Ok(None) => Err(HistoryError::NotText),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Err(HistoryError::Unknown),
            Err(error) => Err(io_error(&path)(error)),
        }
    }

    /// The versions of a shared note (a `shared-<vault id>` scope, ADR 0023), newest first, at most
    /// [`MAX_PER_NOTE`]: each one's name and sealed file, handed to `visit` one at a time, so a
    /// list never holds more than one file. A store without a folder has none.
    pub fn sealed(
        &self,
        scope: &str,
        id: &str,
        mut visit: impl FnMut(VersionId, &[u8]),
    ) -> Result<(), HistoryError> {
        sealed_scope(scope)?;
        let Ok(tree) = self.tree() else {
            return Ok(());
        };
        let dir = tree.note_dir(scope, id)?;
        let found = entries(&dir, Space::Sealed).map_err(io_error(&dir))?;
        for entry in found.into_iter().take(MAX_PER_NOTE) {
            if let Ok(Some(bytes)) = read_capped(&entry.path, MAX_FILE_LEN) {
                visit(entry.id, &bytes);
            }
        }
        Ok(())
    }

    /// One version of a shared note: the sealed file as it was kept.
    pub fn read_sealed(
        &self,
        scope: &str,
        id: &str,
        version: &str,
    ) -> Result<Vec<u8>, HistoryError> {
        sealed_scope(scope)?;
        self.read_bytes(scope, id, version)
    }

    /// Keeps `text` as a version of the note at `now`, for `kind`, unless it is blank, larger than a
    /// note may be, or exactly the newest version already. Answers the new version's ID. Only
    /// while keeping versions is on ([`HistoryError::Off`] otherwise). Waits for the tree's lock
    /// as long as any change of it ([`LOCK_WAIT`]); the caller holds no lock of the notes.
    pub fn keep(
        &self,
        scope: &str,
        id: &str,
        text: &str,
        kind: VersionKind,
        now: u64,
    ) -> Result<Option<String>, HistoryError> {
        plain_scope(scope)?;
        self.keep_waiting(scope, id, text.as_bytes(), kind, now, Wait::Full)
    }

    /// [`Self::keep`] for a shared note: its sealed file `file` as it is, never its plaintext.
    pub fn keep_sealed(
        &self,
        scope: &str,
        id: &str,
        file: &[u8],
        kind: VersionKind,
        now: u64,
    ) -> Result<Option<String>, HistoryError> {
        sealed_scope(scope)?;
        self.keep_waiting(scope, id, file, kind, now, Wait::Full)
    }

    fn keep_waiting(
        &self,
        scope: &str,
        id: &str,
        bytes: &[u8],
        kind: VersionKind,
        now: u64,
        wait: Wait,
    ) -> Result<Option<String>, HistoryError> {
        if !self.enabled() {
            return Err(HistoryError::Off);
        }
        let space = space_of(scope)?;
        if space.blank(bytes) || bytes.len() > space.max_bytes() {
            return Ok(None);
        }
        let tree = self.tree()?;
        tree.note_dir(scope, id)?;
        let held = tree.take_lock(wait)?;
        // Under the tree's lock, as `forget` is: a save that began before the note was locked
        // finds the mark, or its version is removed (ADR 0053).
        if space == Space::Plain && tree.is_locked_away(scope, id) {
            return Err(HistoryError::Off);
        }
        let version = content_version(bytes);
        if tree
            .newest(scope, id)?
            .is_some_and(|(_, newest)| newest == version)
        {
            return Ok(None);
        }
        let dir = tree.made_note_dir(scope, id)?;
        let found = entries(&dir, space).map_err(io_error(&dir))?;
        let mut at = now;
        while found.iter().any(|entry| entry.id.at == at) {
            at += 1;
        }
        let made = VersionId { at, kind };
        let path = dir.join(made.file_name(space));
        write_atomic(&path, bytes).map_err(io_error(&path))?;
        lock(&tree.newest).insert(key(scope, id), Some((at, version)));
        let mut all = found;
        all.insert(
            0,
            Entry {
                id: made,
                path,
                bytes: bytes.len() as u64,
            },
        );
        let expire = tree.may_expire(now);
        trim_note(&all, expire.then_some(now), space);
        drop(held);
        if self.kept.fetch_add(1, Ordering::SeqCst) + 1 >= SWEEP_EVERY {
            self.kept.store(0, Ordering::SeqCst);
            self.sweep_in_background(expire.then_some(now));
        }
        Ok(Some(made.to_string()))
    }

    /// The limits of the whole tree on a thread of its own, which holds only the tree's lock and
    /// that for one note folder at a time (security review M1). One at a time. `now` as the save
    /// that starts it judged it: the thread may run a good while later.
    fn sweep_in_background(&self, now: Option<u64>) {
        let Ok(tree) = self.tree() else {
            return;
        };
        if tree.sweeping.swap(true, Ordering::SeqCst) {
            return;
        }
        let worker = Arc::clone(tree);
        let started = std::thread::Builder::new()
            .name("versions-sweep".into())
            .spawn(move || {
                worker.sweep_by(now);
                worker.sweeping.store(false, Ordering::SeqCst);
            });
        if let Err(error) = started {
            tree.sweeping.store(false, Ordering::SeqCst);
            eprintln!("hangar-note: earlier versions are cleaned up later: {error}");
        }
    }

    /// After a save replaced `old` with `new`: keeps `old` when [`plan`] says so. Off, it keeps
    /// nothing and answers `None`. It never waits for the tree's lock while saving: a version from
    /// typing is skipped (and logged) while another change holds the tree, one before a large
    /// deletion waits [`SHORT_WAIT`] at most. The caller holds no lock of the notes.
    pub fn before_save(
        &self,
        scope: &str,
        id: &str,
        old: &str,
        new: &str,
        now: u64,
    ) -> Result<Option<String>, HistoryError> {
        plain_scope(scope)?;
        if !self.enabled() {
            return Ok(None);
        }
        let newest = self.tree()?.newest(scope, id)?.map(|(at, _)| at);
        let Some(kind) = plan(newest, now, old, new) else {
            return Ok(None);
        };
        self.keep_planned(scope, id, old.as_bytes(), kind, now)
    }

    /// [`Self::before_save`] for a shared note (ADR 0023): after a save replaced the sealed file
    /// `old`, keeps it when [`plan_by`] says so; `nothing` and `cut` come from the plaintexts the
    /// save held (the old text blank or unchanged; a large deletion). The same waits.
    pub fn before_sealed_save(
        &self,
        scope: &str,
        id: &str,
        old: &[u8],
        nothing: bool,
        cut: bool,
        now: u64,
    ) -> Result<Option<String>, HistoryError> {
        sealed_scope(scope)?;
        if !self.enabled() {
            return Ok(None);
        }
        let newest = self.tree()?.newest(scope, id)?.map(|(at, _)| at);
        let Some(kind) = plan_by(newest, now, nothing, cut) else {
            return Ok(None);
        };
        self.keep_planned(scope, id, old, kind, now)
    }

    /// A version from saving: one before a large deletion waits [`SHORT_WAIT`] for the tree,
    /// one from typing not at all.
    fn keep_planned(
        &self,
        scope: &str,
        id: &str,
        bytes: &[u8],
        kind: VersionKind,
        now: u64,
    ) -> Result<Option<String>, HistoryError> {
        let wait = if kind == VersionKind::Cut {
            Wait::Short
        } else {
            Wait::None
        };
        self.keep_skipping(scope, id, bytes, kind, now, wait)
    }

    /// [`Self::keep_waiting`] that answers `None` when the tree's lock stays taken.
    fn keep_skipping(
        &self,
        scope: &str,
        id: &str,
        bytes: &[u8],
        kind: VersionKind,
        now: u64,
        wait: Wait,
    ) -> Result<Option<String>, HistoryError> {
        match self.keep_waiting(scope, id, bytes, kind, now, wait) {
            Err(HistoryError::Io { source, .. }) if source.kind() == io::ErrorKind::TimedOut => {
                eprintln!("hangar-note: an earlier version was skipped: the history was busy");
                Ok(None)
            }
            other => other,
        }
    }

    /// This app wrote the note with `version` (its content version): a later read that finds
    /// another one saw a change from outside.
    pub fn wrote(&self, scope: &str, id: &str, version: &str) {
        let mut seen = lock(&self.seen);
        if seen.len() >= MAX_SEEN && !seen.contains_key(&key(scope, id)) {
            seen.clear();
        }
        seen.insert(key(scope, id), version.to_owned());
    }

    /// This app read `text` at `version`. When it last read or wrote another version of the note in
    /// this run, another program changed it: the text is kept as [`VersionKind::Outside`], at
    /// most every [`KEEP_EVERY_MS`], without waiting for the tree's lock. Answers the new
    /// version's ID, if one was kept.
    pub fn read_note(
        &self,
        scope: &str,
        id: &str,
        text: &str,
        version: &str,
        now: u64,
    ) -> Result<Option<String>, HistoryError> {
        plain_scope(scope)?;
        self.noticed(scope, id, text.as_bytes(), version, now)
    }

    /// [`Self::read_note`] for a shared note: this app read the sealed file `file` (its version is
    /// the file's SHA-256); another version than the one it last read or wrote is kept as it is.
    pub fn read_sealed_note(
        &self,
        scope: &str,
        id: &str,
        file: &[u8],
        now: u64,
    ) -> Result<Option<String>, HistoryError> {
        sealed_scope(scope)?;
        self.noticed(scope, id, file, &content_version(file), now)
    }

    fn noticed(
        &self,
        scope: &str,
        id: &str,
        bytes: &[u8],
        version: &str,
        now: u64,
    ) -> Result<Option<String>, HistoryError> {
        let before = lock(&self.seen).get(&key(scope, id)).cloned();
        self.wrote(scope, id, version);
        if !self.enabled() || before.is_none_or(|before| before == version) {
            return Ok(None);
        }
        let newest = self.tree()?.newest(scope, id)?.map(|(at, _)| at);
        if !due(newest, now) {
            return Ok(None);
        }
        self.keep_skipping(scope, id, bytes, VersionKind::Outside, now, Wait::None)
    }

    /// A note restored from the trash under a new ID keeps its versions.
    pub fn carry_over(&self, scope: &str, from: &str, to: &str) -> Result<(), HistoryError> {
        let Ok(tree) = self.tree() else {
            return Ok(());
        };
        if from == to {
            return Ok(());
        }
        // A shared note's id is bound into its encryption: its versions never open under another.
        plain_scope(scope)?;
        let source = tree.note_dir(scope, from)?;
        tree.note_dir(scope, to)?;
        let _held = tree.take_lock(Wait::Full)?;
        if tree.is_locked_away(scope, to) {
            return Ok(());
        }
        let found = entries(&source, Space::Plain).map_err(io_error(&source))?;
        if found.is_empty() {
            return Ok(());
        }
        let target = tree.made_note_dir(scope, to)?;
        let taken: HashSet<u64> = entries(&target, Space::Plain)
            .map_err(io_error(&target))?
            .iter()
            .map(|entry| entry.id.at)
            .collect();
        for entry in &found {
            if taken.contains(&entry.id.at) {
                continue;
            }
            let path = target.join(entry.id.file_name(Space::Plain));
            // Never over a file there: a name taken meanwhile keeps the one in place.
            if let Err(error) = crate::fsio::rename_no_replace(&entry.path, &path) {
                if error.kind() != io::ErrorKind::AlreadyExists {
                    return Err(io_error(&path)(error));
                }
            }
        }
        remove_if_empty(&source);
        let mut newest = lock(&tree.newest);
        newest.remove(&key(scope, from));
        newest.remove(&key(scope, to));
        Ok(())
    }

    /// Removes every version of a note; answers how many went.
    pub fn forget(&self, scope: &str, id: &str) -> Result<usize, HistoryError> {
        let Ok(tree) = self.tree() else {
            return Ok(0);
        };
        let space = space_of(scope)?;
        let dir = tree.note_dir(scope, id)?;
        let removed = tree.forget_note_dir(&dir, space)?;
        lock(&tree.newest).insert(key(scope, id), None);
        Ok(removed)
    }

    /// Whether the scope holds versions of a note not among `shown` (the notes its list shows), at
    /// most every [`PRUNE_EVERY`] per scope; then [`Self::prune`] has work to do.
    pub fn has_others(&self, scope: &str, shown: &HashSet<&str>, now: Instant) -> bool {
        let Ok(tree) = self.tree() else {
            return false;
        };
        if !is_scope_name(scope) {
            return false;
        }
        {
            let mut pruned = lock(&self.pruned);
            if pruned
                .get(scope)
                .is_some_and(|at| now.saturating_duration_since(*at) < PRUNE_EVERY)
            {
                return false;
            }
            pruned.insert(scope.to_owned(), now);
        }
        subfolders(&tree.root.join(scope), is_note_name)
            .is_ok_and(|notes| notes.iter().any(|(id, _)| !shown.contains(id.as_str())))
    }

    /// Removes the versions of every note of `scope` not in `kept` (its notes and its deleted
    /// notes): a note gone for good takes its versions along. The tree's lock is taken for each
    /// note folder, not for the whole scope. Answers how many went.
    pub fn prune(&self, scope: &str, kept: &BTreeSet<String>) -> Result<usize, HistoryError> {
        let tree = self.tree()?;
        let space = space_of(scope)?;
        let dir = tree.root.join(scope);
        let mut removed = 0;
        // A link in place of the scope's folder lists nothing (`subfolders`), so nothing is
        // removed through it.
        for (id, path) in subfolders(&dir, is_note_name).map_err(io_error(&dir))? {
            if kept.contains(&id) {
                continue;
            }
            removed += tree.forget_note_dir(&path, space)?;
            lock(&tree.newest).insert(key(scope, &id), None);
        }
        remove_if_empty(&dir);
        Ok(removed)
    }

    /// The scopes that hold versions, for the start's clean up.
    pub fn scopes(&self) -> Vec<String> {
        let Ok(tree) = self.tree() else {
            return Vec::new();
        };
        subfolders(&tree.root, is_scope_name)
            .map(|found| found.into_iter().map(|(name, _)| name).collect())
            .unwrap_or_default()
    }

    /// Enforces the limits of the whole tree at `now`: per note [`MAX_AGE_MS`] (not right after the
    /// clock jumped, [`ClockSeen::at`]), [`MAX_PER_NOTE`] and
    /// [`MAX_NOTE_HISTORY_BYTES`], then [`MAX_TOTAL_BYTES`] over all, the oldest first. The tree's
    /// lock is taken for each note folder, never for the whole run. A failure is logged; the next
    /// sweep tries again.
    pub fn sweep(&self, now: u64) {
        if let Ok(tree) = self.tree() {
            tree.sweep(now);
        }
    }

    /// Removes every version of every note (the settings' "Delete all"); answers how many went.
    /// Also while keeping versions is off. The tree's lock is taken for each note folder.
    pub fn delete_all(&self) -> Result<usize, HistoryError> {
        let Ok(tree) = self.tree() else {
            return Ok(0);
        };
        let mut removed = 0;
        for (scope, scope_dir) in
            subfolders(&tree.root, is_scope_name).map_err(io_error(&tree.root))?
        {
            let space = space_of(&scope)?;
            for (_, note_dir) in
                subfolders(&scope_dir, is_note_name).map_err(io_error(&scope_dir))?
            {
                removed += tree.forget_note_dir(&note_dir, space)?;
            }
            remove_if_empty(&scope_dir);
        }
        lock(&tree.newest).clear();
        Ok(removed)
    }

    /// How many versions are kept and their size, over at most [`MAX_NOTES_SWEPT`] note folders
    /// as a sweep looks at.
    pub fn summary(&self) -> HistorySummary {
        let Ok(tree) = self.tree() else {
            return HistorySummary::default();
        };
        let mut summary = HistorySummary::default();
        let mut notes = 0usize;
        'scopes: for (scope, scope_dir) in subfolders(&tree.root, is_scope_name).unwrap_or_default()
        {
            let Some(space) = Space::of(&scope) else {
                continue;
            };
            for (_, note_dir) in subfolders(&scope_dir, is_note_name).unwrap_or_default() {
                notes += 1;
                if notes > MAX_NOTES_SWEPT {
                    break 'scopes;
                }
                for entry in entries(&note_dir, space).unwrap_or_default() {
                    summary.count += 1;
                    summary.bytes += entry.bytes;
                }
            }
        }
        summary
    }

    /// The tree's lock, for tests that hold it from another thread.
    #[cfg(test)]
    pub(crate) fn hold_lock(&self) -> crate::fsio::HeldLock {
        self.tree()
            .and_then(|tree| tree.take_lock(Wait::Full))
            .expect("history lock")
    }
}

/// The kind of a scope's versions; any other name is no scope.
fn space_of(scope: &str) -> Result<Space, HistoryError> {
    Space::of(scope).ok_or(HistoryError::InvalidId)
}

/// A private note's scope: the calls that read or keep text take no other.
fn plain_scope(scope: &str) -> Result<(), HistoryError> {
    match space_of(scope)? {
        Space::Plain => Ok(()),
        Space::Sealed => Err(HistoryError::InvalidId),
    }
}

/// A shared note's scope: the calls that read or keep sealed files take no other.
fn sealed_scope(scope: &str) -> Result<(), HistoryError> {
    match space_of(scope)? {
        Space::Sealed => Ok(()),
        Space::Plain => Err(HistoryError::InvalidId),
    }
}

/// Removes the versions of one note that break its limits (older than [`MAX_AGE_MS`] at `now`,
/// past [`MAX_PER_NOTE`] or [`MAX_NOTE_HISTORY_BYTES`]); `found` is newest first. The newest one
/// goes only by its age, and without a `now` the clock can be trusted with, none does. Answers the
/// ones left.
fn trim_note(found: &[Entry], now: Option<u64>, space: Space) -> Vec<Entry> {
    let mut left = Vec::new();
    let mut bytes = 0u64;
    for (index, entry) in found.iter().enumerate() {
        let old = now.is_some_and(|now| now.saturating_sub(entry.id.at) > MAX_AGE_MS);
        let over = index >= MAX_PER_NOTE
            || entry.bytes > space.max_bytes() as u64
            || bytes + entry.bytes > MAX_NOTE_HISTORY_BYTES;
        if index > 0 && (old || over) {
            if let Err(error) = remove(entry) {
                eprintln!(
                    "hangar-note: an earlier version stays: {}",
                    storage_log_io(&entry.path, &error)
                );
                left.push(entry.clone());
            }
            continue;
        }
        if index == 0 && old {
            // Even the newest version expires: nothing of the note is older than the limit.
            if remove(entry).is_ok() {
                continue;
            }
        }
        bytes += entry.bytes;
        left.push(entry.clone());
    }
    left
}

/// Removes the version files of one note folder and the folder once empty; other files stay.
fn forget_dir(dir: &Path, space: Space) -> io::Result<usize> {
    let mut removed = 0;
    loop {
        let found = entries(dir, space)?;
        if found.is_empty() {
            break;
        }
        for entry in &found {
            crate::locked::steps::io_step("version-file", dir)?;
            remove(entry)?;
            removed += 1;
        }
        if found.len() < MAX_ENTRIES_READ {
            break;
        }
    }
    // The caller holds the tree's lock, so no write is under way: a temporary file is what a crash
    // left, with a whole text in it.
    if plain_dir(dir)? {
        for entry in fs::read_dir(dir)?.flatten() {
            let is_temp = entry
                .file_name()
                .to_str()
                .is_some_and(crate::fsio::is_atomic_temp_name);
            if is_temp && entry.file_type().is_ok_and(|kind| kind.is_file()) {
                crate::locked::steps::io_step("version-file", dir)?;
                fs::remove_file(entry.path())?;
            }
        }
    }
    remove_if_empty(dir);
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    const SCOPE: &str = GENERAL_KEY;
    const ID: &str = "0b4a8f2e-3c1d-4e5f-8a9b-1c2d3e4f5a6b";
    const OTHER: &str = "1c5b9f3e-4d2e-4f60-9bac-2d3e4f5a6b7c";
    const DAY: u64 = 24 * 60 * 60 * 1000;
    const T0: u64 = 1_764_400_000_000;

    fn store(dir: &TempDir) -> HistoryStore {
        HistoryStore::open(&dir.path().join(HISTORY_DIR))
    }

    /// The app runs now and then from day `from` to day `to`, as its start cleans up.
    fn pass_days(history: &HistoryStore, from: u64, to: u64) {
        for day in (from..=to).step_by(10) {
            history.sweep(T0 + day * DAY);
        }
        history.sweep(T0 + to * DAY);
    }

    fn version_files(dir: &TempDir, id: &str) -> Vec<String> {
        let mut names: Vec<String> =
            fs::read_dir(dir.path().join(HISTORY_DIR).join(SCOPE).join(id))
                .map(|read| {
                    read.flatten()
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn version_ids_parse_only_their_own_form() {
        let id = VersionId::parse("1764400000000-e").unwrap();
        assert_eq!(id.at, 1_764_400_000_000);
        assert_eq!(id.kind, VersionKind::Edit);
        assert_eq!(id.to_string(), "1764400000000-e");
        for bad in [
            "",
            "-e",
            "12-",
            "12-x",
            "12-ee",
            "a12-e",
            "12-e.txt",
            "../12-e",
            "99999999999999999999-e",
            "123456789012345678901-e",
            " 12-e",
        ] {
            assert_eq!(VersionId::parse(bad), None, "{bad}");
        }
        assert_eq!(
            VersionId::from_file_name("5-r.txt", Space::Plain).map(|id| id.kind),
            Some(VersionKind::Restore)
        );
        assert_eq!(VersionId::from_file_name("5-r.md", Space::Plain), None);
        assert_eq!(
            VersionId::from_file_name(".5-r.txt.1.2.tmp", Space::Plain),
            None
        );
    }

    #[test]
    fn a_large_deletion_is_seen_and_typing_is_not() {
        let long = "word ".repeat(400);
        assert!(big_cut(&long, ""));
        assert!(big_cut(&long, &long[..long.len() - BIG_CUT_BYTES]));
        assert!(!big_cut(&long, &long[..long.len() - 5]));
        assert!(!big_cut(&long, &format!("{long} more")));
        // Half of a short note.
        let short = "x".repeat(240);
        assert!(big_cut(&short, &short[..120]));
        assert!(!big_cut(&short, &short[..200]));
        // A rewrite removes the old text, wherever it changes.
        assert!(big_cut(&short, &"y".repeat(240)));
        // Under the minimum, never.
        assert!(!big_cut("a short note", ""));
    }

    #[test]
    fn the_plan_keeps_at_most_every_ten_minutes_and_always_before_a_cut() {
        let text = "Some text of a note.";
        assert_eq!(plan(None, T0, text, "x"), Some(VersionKind::Edit));
        assert_eq!(plan(Some(T0), T0 + 60_000, text, "x"), None);
        assert_eq!(
            plan(Some(T0), T0 + KEEP_EVERY_MS, text, "x"),
            Some(VersionKind::Edit)
        );
        // The clock went back: kept again rather than never.
        assert_eq!(plan(Some(T0), T0 - 1, text, "x"), Some(VersionKind::Edit));
        let long = "line of text\n".repeat(200);
        assert_eq!(plan(Some(T0), T0 + 1, &long, ""), Some(VersionKind::Cut));
        assert_eq!(plan(None, T0, "  \n", "x"), None);
        assert_eq!(plan(None, T0, text, text), None);
    }

    #[test]
    fn previews_take_the_first_line_with_text() {
        assert_eq!(preview_line("\n\n  # Plan\tB  \nmore"), "# Plan B");
        assert_eq!(preview_line(""), "");
        assert_eq!(
            preview_line(&"é".repeat(300)).chars().count(),
            PREVIEW_CHARS
        );
        assert_eq!(preview_line("a\u{7}b"), "a b");
        let image = |alt: &str| format!("![{alt}](assets/{}.png)", "a3f0".repeat(16));
        assert_eq!(preview_line(&format!("{}\n# Plan", image(""))), "# Plan");
        assert_eq!(preview_line(&image("cat")), "cat");
        assert_eq!(preview_line(&image("")), "");
        let version = format!("# Plan\n{}\n{}", image(""), image("cat"));
        assert_eq!(distinct_line(&version, "# Plan"), "cat");
    }

    #[test]
    fn a_version_is_told_apart_by_a_line_the_note_lacks_now() {
        let now = "# Plan\nmilk\nbread";
        assert_eq!(distinct_line("# Plan\nmilk\n  eggs  \nbread", now), "eggs");
        // Only lines the note has now: its first line.
        assert_eq!(distinct_line("\n# Plan\nmilk", now), "# Plan");
        assert_eq!(distinct_line("", now), "");
    }

    #[test]
    fn a_version_is_kept_listed_and_read() {
        let dir = TempDir::new("history-keep");
        let history = store(&dir);
        let kept = history
            .keep(
                SCOPE,
                ID,
                "marker-history-1a\nsecond",
                VersionKind::Edit,
                T0,
            )
            .unwrap()
            .unwrap();
        assert_eq!(kept, format!("{T0}-e"));
        assert_eq!(version_files(&dir, ID), [format!("{T0}-e.txt")]);
        // The same text again is no second version.
        assert_eq!(
            history
                .keep(
                    SCOPE,
                    ID,
                    "marker-history-1a\nsecond",
                    VersionKind::Cut,
                    T0 + 5
                )
                .unwrap(),
            None
        );
        history
            .keep(SCOPE, ID, "marker-history-1b", VersionKind::Restore, T0)
            .unwrap();
        let rows = history.list(SCOPE, ID, "marker-history-1b").unwrap();
        assert_eq!(rows.len(), 2);
        // Same time: the next millisecond.
        assert_eq!(rows[0].id, format!("{}-r", T0 + 1));
        assert!(rows[0].same);
        assert_eq!(rows[1].preview.as_deref(), Some("marker-history-1a"));
        assert!(!rows[1].same);
        assert_eq!(
            history.read(SCOPE, ID, &rows[1].id).unwrap(),
            "marker-history-1a\nsecond"
        );
        assert!(matches!(
            history.read(SCOPE, ID, "1-e"),
            Err(HistoryError::Unknown)
        ));
        assert!(matches!(
            history.read(SCOPE, ID, "../x"),
            Err(HistoryError::InvalidId)
        ));
        assert!(matches!(
            history.read("../general", ID, &rows[1].id),
            Err(HistoryError::InvalidId)
        ));
        assert!(matches!(
            history.read(SCOPE, &ID.to_uppercase(), &rows[1].id),
            Err(HistoryError::InvalidId)
        ));
    }

    #[test]
    fn blank_text_is_never_kept_and_off_keeps_nothing() {
        let dir = TempDir::new("history-off");
        let history = store(&dir);
        assert_eq!(
            history
                .keep(SCOPE, ID, " \n", VersionKind::Edit, T0)
                .unwrap(),
            None
        );
        history.set_enabled(false);
        assert!(matches!(
            history.keep(SCOPE, ID, "text", VersionKind::Edit, T0),
            Err(HistoryError::Off)
        ));
        assert_eq!(
            history.before_save(SCOPE, ID, "text", "", T0).unwrap(),
            None
        );
        assert!(version_files(&dir, ID).is_empty());
        let none = HistoryStore::off();
        assert!(!none.enabled());
        assert!(none.list(SCOPE, ID, "").unwrap().is_empty());
    }

    #[test]
    fn saving_keeps_the_old_text_at_most_every_ten_minutes() {
        let dir = TempDir::new("history-save");
        let history = store(&dir);
        assert!(history
            .before_save(SCOPE, ID, "one", "one two", T0)
            .unwrap()
            .is_some());
        assert!(history
            .before_save(SCOPE, ID, "one two", "one two three", T0 + 1000)
            .unwrap()
            .is_none());
        assert!(history
            .before_save(SCOPE, ID, "one two three", "x", T0 + KEEP_EVERY_MS)
            .unwrap()
            .is_some());
        // A fresh store (a restart) finds the newest on disk.
        let again = store(&dir);
        assert!(again
            .before_save(SCOPE, ID, "x", "x y", T0 + KEEP_EVERY_MS + 1000)
            .unwrap()
            .is_none());
        assert_eq!(version_files(&dir, ID).len(), 2);
    }

    #[test]
    fn a_change_from_outside_is_kept_when_read() {
        let dir = TempDir::new("history-outside");
        let history = store(&dir);
        // The first read of a run only takes note.
        assert_eq!(
            history.read_note(SCOPE, ID, "mine", "v1", T0).unwrap(),
            None
        );
        assert_eq!(
            history.read_note(SCOPE, ID, "mine", "v1", T0).unwrap(),
            None
        );
        history.wrote(SCOPE, ID, "v2");
        assert_eq!(
            history
                .read_note(SCOPE, ID, "from Hangar", "v3", T0 + 1)
                .unwrap(),
            Some(format!("{}-o", T0 + 1))
        );
        // At most every ten minutes.
        assert_eq!(
            history
                .read_note(SCOPE, ID, "from Hangar again", "v4", T0 + 2)
                .unwrap(),
            None
        );
    }

    #[test]
    fn the_limits_of_a_note_hold() {
        let dir = TempDir::new("history-limits");
        let history = store(&dir);
        for n in 0..(MAX_PER_NOTE as u64 + 5) {
            history
                .keep(SCOPE, ID, &format!("text {n}"), VersionKind::Edit, T0 + n)
                .unwrap();
        }
        let files = version_files(&dir, ID);
        assert_eq!(files.len(), MAX_PER_NOTE);
        assert!(!files.contains(&format!("{T0}-e.txt")));
        // Sixty days later the old ones go, the one kept then stays.
        pass_days(&history, 0, 60);
        history
            .keep(SCOPE, ID, "late", VersionKind::Edit, T0 + 61 * DAY)
            .unwrap();
        assert_eq!(
            version_files(&dir, ID),
            [format!("{}-e.txt", T0 + 61 * DAY)]
        );
        // Later even the newest goes.
        pass_days(&history, 61, 200);
        assert!(version_files(&dir, ID).is_empty());
    }

    #[test]
    fn foreign_files_are_never_read_or_removed() {
        let dir = TempDir::new("history-foreign");
        let history = store(&dir);
        history
            .keep(SCOPE, ID, "mine", VersionKind::Edit, T0)
            .unwrap();
        let note = dir.path().join(HISTORY_DIR).join(SCOPE).join(ID);
        fs::write(note.join("notes.md"), b"marker-foreign-9c2").unwrap();
        fs::create_dir(note.join("5-e.txt.d")).unwrap();
        assert_eq!(history.list(SCOPE, ID, "").unwrap().len(), 1);
        assert_eq!(history.forget(SCOPE, ID).unwrap(), 1);
        assert_eq!(
            fs::read(note.join("notes.md")).unwrap(),
            b"marker-foreign-9c2"
        );
        // A file in place of the note's folder is refused, never followed.
        fs::write(
            dir.path().join(HISTORY_DIR).join(SCOPE).join(OTHER),
            b"marker-foreign-9c3",
        )
        .unwrap();
        assert!(matches!(
            history.keep(SCOPE, OTHER, "text", VersionKind::Edit, T0),
            Err(HistoryError::Io { .. })
        ));
    }

    #[test]
    fn versions_follow_a_new_id_and_go_with_their_note() {
        let dir = TempDir::new("history-follow");
        let history = store(&dir);
        history
            .keep(SCOPE, ID, "first", VersionKind::Edit, T0)
            .unwrap();
        history
            .keep(SCOPE, OTHER, "other", VersionKind::Edit, T0)
            .unwrap();
        let moved = "2d6ca04f-5e3f-4071-acbd-3e4f5a6b7c8d";
        history.carry_over(SCOPE, ID, moved).unwrap();
        assert!(version_files(&dir, ID).is_empty());
        assert_eq!(
            history.read(SCOPE, moved, &format!("{T0}-e")).unwrap(),
            "first"
        );
        // A scope's notes as they are now: the one not among them loses its versions.
        let shown: HashSet<&str> = [moved].into_iter().collect();
        assert!(history.has_others(SCOPE, &shown, Instant::now()));
        let kept: BTreeSet<String> = [moved.to_owned()].into_iter().collect();
        assert_eq!(history.prune(SCOPE, &kept).unwrap(), 1);
        assert!(version_files(&dir, OTHER).is_empty());
        assert_eq!(history.summary().count, 1);
        assert_eq!(history.delete_all().unwrap(), 1);
        assert_eq!(history.summary(), HistorySummary::default());
    }

    #[test]
    fn the_whole_tree_stays_below_its_size_oldest_first() {
        let dir = TempDir::new("history-total");
        let history = HistoryStore::with_root(Some(dir.path().join(HISTORY_DIR)), 10);
        history
            .keep(SCOPE, ID, "oldest", VersionKind::Edit, T0)
            .unwrap();
        history
            .keep(SCOPE, OTHER, "middle", VersionKind::Edit, T0 + 1)
            .unwrap();
        history
            .keep(SCOPE, ID, "newer", VersionKind::Edit, T0 + 2)
            .unwrap();
        assert_eq!(
            history.summary(),
            HistorySummary {
                count: 3,
                bytes: 17
            }
        );
        history.sweep(T0 + 3);
        // 17 bytes over 10: the oldest of all goes first, then the next, until it fits.
        assert_eq!(version_files(&dir, ID), [format!("{}-e.txt", T0 + 2)]);
        assert!(version_files(&dir, OTHER).is_empty());
    }

    /// Security review M1: saving never waits for a held tree. A version from typing is skipped at
    /// once, one before a large deletion after a short wait; restoring's `keep` waits its full time.
    #[test]
    fn saving_never_waits_long_for_a_held_history() {
        let dir = TempDir::new("history-busy");
        let history = store(&dir);
        let held = history.hold_lock();
        let started = std::time::Instant::now();
        assert_eq!(
            history
                .before_save(SCOPE, ID, "typed text", "typed text!", T0)
                .unwrap(),
            None
        );
        assert!(
            started.elapsed() < Duration::from_millis(30),
            "{:?}",
            started.elapsed()
        );
        let long = "line of text\n".repeat(200);
        let started = std::time::Instant::now();
        assert_eq!(history.before_save(SCOPE, ID, &long, "", T0).unwrap(), None);
        let waited = started.elapsed();
        assert!(
            waited >= SHORT_WAIT && waited < Duration::from_millis(500),
            "{waited:?}"
        );
        drop(held);
        assert!(version_files(&dir, ID).is_empty());
        // Free again: kept as before.
        assert!(history
            .before_save(SCOPE, ID, &long, "", T0)
            .unwrap()
            .is_some());
    }

    /// Security review N1: a link in place of a scope's folder is never written through, listed or
    /// cleaned up through.
    #[test]
    fn a_link_in_place_of_a_scope_folder_is_refused() {
        let dir = TempDir::new("history-junction");
        let history = store(&dir);
        let outside = dir.path().join("outside");
        fs::create_dir_all(outside.join(ID)).unwrap();
        fs::write(
            outside.join(ID).join(format!("{T0}-e.txt")),
            b"marker-outside-4d1",
        )
        .unwrap();
        let scope_dir = dir.path().join(HISTORY_DIR).join(SCOPE);
        // A junction on Windows (no rights needed), a symbolic link on Unix.
        assert!(
            crate::test_support::make_dir_link(&outside, &scope_dir),
            "link not made"
        );
        assert!(matches!(
            history.keep(SCOPE, OTHER, "text", VersionKind::Edit, T0),
            Err(HistoryError::Io { .. })
        ));
        assert!(!outside.join(OTHER).exists());
        assert!(matches!(
            history.list(SCOPE, ID, ""),
            Err(HistoryError::Io { .. })
        ));
        assert!(matches!(
            history.read(SCOPE, ID, &format!("{T0}-e")),
            Err(HistoryError::Io { .. })
        ));
        assert_eq!(history.prune(SCOPE, &BTreeSet::new()).unwrap(), 0);
        assert_eq!(history.delete_all().unwrap(), 0);
        pass_days(&history, 0, 200);
        assert_eq!(
            fs::read(outside.join(ID).join(format!("{T0}-e.txt"))).unwrap(),
            b"marker-outside-4d1"
        );
        let _ = fs::remove_dir(&scope_dir);
    }

    const SEALED: &str = "shared-00112233445566778899aabbccddeeff";
    const FILE_A: &[u8] = b"hangar-note 1 3031323334353637\nAAAA-marker-sealed-a\n";
    const FILE_B: &[u8] = b"hangar-note 1 3031323334353637\nBBBB-marker-sealed-b\n";

    fn sealed_files(dir: &TempDir, id: &str) -> Vec<String> {
        let mut names: Vec<String> =
            fs::read_dir(dir.path().join(HISTORY_DIR).join(SEALED).join(id))
                .map(|read| {
                    read.flatten()
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
        names.sort();
        names
    }

    /// ADR 0023: a shared note's version is its sealed file, `.note`, kept and read as bytes; the
    /// calls for text and for sealed files never take the other kind of scope.
    #[test]
    fn a_shared_notes_versions_are_its_sealed_files() {
        let dir = TempDir::new("history-sealed");
        let history = store(&dir);
        assert_eq!(Space::of(SEALED), Some(Space::Sealed));
        assert_eq!(Space::of("shared-0011"), None);
        assert_eq!(
            Space::of("locked-00112233445566778899aabbccddeeff"),
            Some(Space::Sealed)
        );
        assert_eq!(Space::of("locked-0011"), None);
        assert_eq!(Space::of("locked"), None);
        assert_eq!(Space::of("shared-00112233445566778899AABBCCDDEEFF"), None);
        let kept = history
            .keep_sealed(SEALED, ID, FILE_A, VersionKind::Restore, T0)
            .unwrap()
            .unwrap();
        assert_eq!(kept, format!("{T0}-r"));
        assert_eq!(sealed_files(&dir, ID), [format!("{T0}-r.note")]);
        assert_eq!(history.read_sealed(SEALED, ID, &kept).unwrap(), FILE_A);
        let mut seen = Vec::new();
        history
            .sealed(SEALED, ID, |id, bytes| seen.push((id, bytes.to_vec())))
            .unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(
            (seen[0].0.kind, seen[0].1.as_slice()),
            (VersionKind::Restore, FILE_A)
        );
        // Each kind of call refuses the other kind of scope.
        assert!(matches!(
            history.keep(SEALED, ID, "text", VersionKind::Edit, T0),
            Err(HistoryError::InvalidId)
        ));
        assert!(matches!(
            history.list(SEALED, ID, ""),
            Err(HistoryError::InvalidId)
        ));
        assert!(matches!(
            history.read(SEALED, ID, &kept),
            Err(HistoryError::InvalidId)
        ));
        assert!(matches!(
            history.keep_sealed(SCOPE, ID, FILE_A, VersionKind::Edit, T0),
            Err(HistoryError::InvalidId)
        ));
        assert!(matches!(
            history.read_sealed(SCOPE, ID, &kept),
            Err(HistoryError::InvalidId)
        ));
        // A version's id is bound into its encryption: it never moves to another id.
        assert!(matches!(
            history.carry_over(SEALED, ID, OTHER),
            Err(HistoryError::InvalidId)
        ));
        // A `.txt` in a shared note's folder is not one of its versions.
        let note = dir.path().join(HISTORY_DIR).join(SEALED).join(ID);
        fs::write(
            note.join(format!("{}-e.txt", T0 + 1)),
            b"marker-foreign-txt",
        )
        .unwrap();
        assert!(matches!(
            history.read_sealed(SEALED, ID, &format!("{}-e", T0 + 1)),
            Err(HistoryError::Unknown)
        ));
        let mut count = 0;
        history.sealed(SEALED, ID, |_, _| count += 1).unwrap();
        assert_eq!(count, 1);
    }

    /// ADR 0023: a shared save keeps the replaced file by the plan of ADR 0019, a read of another
    /// program's file keeps it as `o`, and the limits, the summary and "Delete all" cover both
    /// kinds of scope.
    #[test]
    fn a_shared_notes_versions_follow_the_plan_and_the_limits() {
        let dir = TempDir::new("history-sealed-plan");
        let history = store(&dir);
        // Nothing to keep: the old text was blank.
        assert_eq!(
            history
                .before_sealed_save(SEALED, ID, FILE_A, true, false, T0)
                .unwrap(),
            None
        );
        assert!(history
            .before_sealed_save(SEALED, ID, FILE_A, false, false, T0)
            .unwrap()
            .is_some());
        // Within ten minutes only a large deletion counts.
        assert_eq!(
            history
                .before_sealed_save(SEALED, ID, FILE_B, false, false, T0 + 1000)
                .unwrap(),
            None
        );
        assert_eq!(
            history
                .before_sealed_save(SEALED, ID, FILE_B, false, true, T0 + 2000)
                .unwrap(),
            Some(format!("{}-c", T0 + 2000))
        );
        // A file another program wrote, read after this app wrote another one.
        history.wrote(SEALED, OTHER, &content_version(FILE_A));
        assert_eq!(
            history.read_sealed_note(SEALED, OTHER, FILE_B, T0).unwrap(),
            Some(format!("{T0}-o"))
        );
        history
            .keep(SCOPE, ID, "private text", VersionKind::Edit, T0)
            .unwrap();
        assert_eq!(history.summary().count, 4);
        // Sixty days later a sweep removes them all, sealed ones as private ones.
        pass_days(&history, 0, 200);
        assert_eq!(history.summary().count, 0);
        history
            .keep_sealed(SEALED, ID, FILE_A, VersionKind::Edit, T0)
            .unwrap();
        assert_eq!(history.delete_all().unwrap(), 1);
        assert!(sealed_files(&dir, ID).is_empty());
        // Switched off, nothing is kept and a restore's version is refused.
        history.set_enabled(false);
        assert_eq!(
            history
                .before_sealed_save(SEALED, ID, FILE_A, false, true, T0)
                .unwrap(),
            None
        );
        assert!(matches!(
            history.keep_sealed(SEALED, ID, FILE_A, VersionKind::Restore, T0),
            Err(HistoryError::Off)
        ));
    }

    /// A clock that jumps far ahead (an empty battery, a wrong time server) makes every version
    /// look old: nothing is removed by its age then, and all of it is still there once the clock
    /// is right again.
    #[test]
    fn a_clock_that_jumps_ahead_removes_nothing() {
        let dir = TempDir::new("history-clock-jump");
        let history = store(&dir);
        for n in 0..3 {
            history
                .keep(
                    SCOPE,
                    ID,
                    &format!("text {n}"),
                    VersionKind::Edit,
                    T0 + n * DAY,
                )
                .unwrap();
        }
        let wrong = T0 + 5000 * DAY;
        history.sweep(wrong);
        assert_eq!(version_files(&dir, ID).len(), 3);
        // Saving and restarting under the wrong clock the same day changes nothing about it.
        history
            .keep(SCOPE, ID, "meanwhile", VersionKind::Edit, wrong + 1000)
            .unwrap();
        store(&dir).sweep(wrong + DAY);
        assert_eq!(version_files(&dir, ID).len(), 4);
        // The clock is right again.
        history.sweep(T0 + 4 * DAY);
        history.sweep(T0 + 5 * DAY);
        assert_eq!(version_files(&dir, ID).len(), 4);
    }

    /// A long pause of the app looks like a jump, so the old versions only go a little later:
    /// once the time has gone on for some days.
    #[test]
    fn after_a_long_pause_old_versions_go_once_the_time_has_held() {
        let dir = TempDir::new("history-clock-pause");
        let history = store(&dir);
        history
            .keep(SCOPE, ID, "old", VersionKind::Edit, T0)
            .unwrap();
        history.sweep(T0 + 100 * DAY);
        history.sweep(T0 + 102 * DAY);
        assert_eq!(version_files(&dir, ID).len(), 1);
        history.sweep(T0 + 103 * DAY);
        assert!(version_files(&dir, ID).is_empty());
    }

    /// The first look (an update of the app, a damaged file) proves nothing yet.
    #[test]
    fn without_a_time_seen_before_nothing_expires_at_once() {
        let dir = TempDir::new("history-clock-first");
        let history = store(&dir);
        history
            .keep(SCOPE, ID, "old", VersionKind::Edit, T0)
            .unwrap();
        for damaged in [None, Some("{"), Some(r#"{"seen":"x"}"#)] {
            let clock = dir.path().join(HISTORY_DIR).join(CLOCK_FILE);
            match damaged {
                None => fs::remove_file(&clock).unwrap(),
                Some(text) => fs::write(&clock, text).unwrap(),
            }
            history.sweep(T0 + 100 * DAY);
            assert_eq!(version_files(&dir, ID).len(), 1, "{damaged:?}");
        }
        history.sweep(T0 + 101 * DAY);
        assert_eq!(version_files(&dir, ID).len(), 1);
        history.sweep(T0 + 103 * DAY);
        assert!(version_files(&dir, ID).is_empty());
    }

    /// Two threads, or a time server, may see a time a little earlier than the one before: that
    /// neither ends a trial nor starts one.
    #[test]
    fn a_time_a_little_earlier_changes_nothing_about_the_clock() {
        let (first, expire) = ClockSeen::at(None, T0);
        assert!(!expire);
        assert_eq!(ClockSeen::at(Some(first), T0 - 5), (first, false));
        let held = ClockSeen {
            seen: T0 + 10 * DAY,
            trial_since: None,
        };
        assert_eq!(ClockSeen::at(Some(held), held.seen - 5), (held, true));
        // Two days back is another time.
        assert!(!ClockSeen::at(Some(held), held.seen - 2 * DAY).1);
        assert!(!ClockSeen::at(Some(held), u64::MAX).1);
    }
}
