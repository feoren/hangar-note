//! Notes from Windows Sticky Notes (ADR 0031): the Microsoft Store app's database `plum.sqlite`.
//! Two steps like the folder import, both reading the database anew: [`preview`] says what an
//! import would make and leave out, [`run`] makes the notes. Copying only: the original files are
//! never opened for writing, never locked and never touched by SQLite.
//!
//! - **Never the original.** The database and its write-ahead log are copied as plain files into
//!   a fresh private folder ([`Scratch`], removed again whatever happens), and only that copy is
//!   opened, read only. Opening the original in WAL mode would create or change `-shm` and `-wal`
//!   beside it, and could checkpoint it, in the app's own package folder. The `-shm` file is not
//!   copied: it is an index SQLite rebuilds from the log on the first connection. A copy made
//!   while Sticky Notes writes is detected by the files' size and time before and after, and
//!   made again.
//! - **Defensive about the schema.** `PRAGMA table_info(Note)` decides which columns are read; a
//!   missing `Id` or `Text` is [`ImportError::Unsupported`], every other column is optional.
//!   The columns that are selected come from a fixed list, never from the file.
//! - **Plain text only.** The `\id=<GUID> ` prefix every line starts with is removed, line
//!   breaks become `\n`, control characters are removed and counted. Formatting and images are
//!   not imported; notes with images are counted for the preview.
//! - **The rest** (title, duplicates, the room of the scope, the batches under the scope lock) is
//!   the folder import's own code (`plan.rs`, `mod.rs`); a note's color is the nearest of the
//!   app's eight ([`color_of`]), saved once per batch.
//!
//! Limits as the folder import: [`Limits::files`] notes, [`Limits::bytes`] of text and
//! [`Limits::entries`] rows looked at, 1 MiB per note; the files copied are at most
//! [`MAX_STICKY_FILE_BYTES`] each.

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use rusqlite::config::DbConfig;
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

use crate::access::on_network_drive;
use crate::fsio::{create_private_dir, is_cloud_placeholder, is_link_meta, is_regular_dir};
use crate::images::without_images;
use crate::meta::NoteColor;
use crate::notes::{NoteFolder, NotesError, MAX_NOTE_BYTES};
use crate::service::NotesService;
use crate::vault::git::is_remote;

use super::plan::Draft;
use super::text::clean_title;
use super::{
    listed, make_notes, settle, ImportError, Limits, Outcome, Planned, Preview, Problem, Progress,
    SkipReason,
};

/// The Store package of Sticky Notes 3.x and later.
pub const STICKY_PACKAGE: &str = "Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe";
/// The database and the write-ahead log are each copied up to this size; a bigger file is not a
/// notes database the import reads (a person with hundreds of images stays far below).
pub const MAX_STICKY_FILE_BYTES: u64 = 512 * 1024 * 1024;
/// The files are copied in pieces this size, looking at `cancel` between them.
const COPY_CHUNK: usize = 1024 * 1024;
/// A copy made while Sticky Notes writes is made again at most this often.
const COPY_TRIES: usize = 3;
/// The Media rows read to find the notes with images.
const MAX_MEDIA_ROWS: usize = 100_000;
/// Folders of earlier runs, left by a crash, are removed by this name before a new one is made.
const SCRATCH_PREFIX: &str = "sticky-import-";
/// The folder below the app's data folder where the copies are made.
pub const SCRATCH_DIR: &str = "import-scratch";

/// Where the copies of a database are made below the app's data folder `data_dir`.
pub fn scratch_parent(data_dir: &Path) -> PathBuf {
    data_dir.join(SCRATCH_DIR)
}

/// Removes the copies an earlier run left behind (a crash, a power cut) from `parent`, and only
/// folders of this module's own name. Called before each copy and once when the app starts. Never
/// follows a link and creates nothing.
pub fn remove_leftovers(parent: &Path) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let ours = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(SCRATCH_PREFIX));
        if ours && is_regular_dir(&entry.path()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// What only an import from Sticky Notes has to say, for the preview.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StickyCounts {
    /// Notes Sticky Notes marks as deleted: not imported.
    pub deleted: usize,
    /// Notes to import that hold images in Sticky Notes: the images are not imported.
    pub with_images: usize,
    /// Notes to import from which control characters were removed.
    pub cleaned: usize,
}

/// The usual place of the database: `%LOCALAPPDATA%\Packages\<package>\LocalState\plum.sqlite`.
/// `None` off Windows, where there is no Sticky Notes.
pub fn default_database() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        Some(
            dirs::data_local_dir()?
                .join("Packages")
                .join(STICKY_PACKAGE)
                .join("LocalState")
                .join("plum.sqlite"),
        )
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The nearest of the app's eight colors for a Sticky Notes theme (`Note.Theme`, a color name,
/// any case); an unknown or missing theme is the default color. Yellow is the default theme.
pub fn color_of(theme: &str) -> NoteColor {
    match theme.trim().to_ascii_lowercase().as_str() {
        "yellow" => NoteColor::Lemon,
        "orange" => NoteColor::Peach,
        "green" => NoteColor::Mint,
        "blue" => NoteColor::Sky,
        "purple" => NoteColor::Lilac,
        "pink" => NoteColor::Rose,
        "gray" | "grey" | "charcoal" => NoteColor::Slate,
        _ => NoteColor::default(),
    }
}

/// A note's text as the app takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shaped {
    pub text: String,
    /// Control characters were removed.
    pub cleaned: bool,
}

/// The line without the `\id=<GUID>` marker Sticky Notes starts every line with, and the one space
/// after it. A line that merely looks similar (no 36 hex digits and hyphens) stays as it is: an
/// unknown marker is text, never guessed at.
fn without_marker(line: &str) -> &str {
    let Some(rest) = line.strip_prefix("\\id=") else {
        return line;
    };
    match rest.get(..36) {
        Some(guid) if guid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') => {
            let after = &rest[36..];
            after.strip_prefix(' ').unwrap_or(after)
        }
        _ => line,
    }
}

/// Sticky Notes' text as a note's text: the markers removed from every line, `\r\n` and a lone
/// `\r` as `\n`, control characters (except tab) removed, blank lines at the start and white
/// space at the end dropped.
pub fn shape_text(raw: &str) -> Shaped {
    let normalized;
    let raw = if raw.contains('\r') {
        normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
        normalized.as_str()
    } else {
        raw
    };
    let mut out = String::with_capacity(raw.len());
    let mut cleaned = false;
    for (index, line) in raw.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        for c in without_marker(line).chars() {
            if c.is_control() && c != '\t' {
                cleaned = true;
            } else {
                out.push(c);
            }
        }
    }
    let mut rest = out.trim_end();
    while let Some((first, tail)) = rest.split_once('\n') {
        if first.trim().is_empty() {
            rest = tail;
        } else {
            break;
        }
    }
    Shaped {
        text: rest.to_owned(),
        cleaned,
    }
}

/// A note of the database, in the order it was made.
#[derive(Debug, PartialEq, Eq)]
pub struct StickyNote {
    /// Its place among the notes that are not deleted, from 1: how a problem names it.
    pub number: usize,
    pub text: Result<String, SkipReason>,
    pub color: NoteColor,
    pub images: bool,
}

/// What reading the database found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Database {
    pub notes: Vec<StickyNote>,
    /// Rows marked as deleted.
    pub deleted: usize,
    /// A limit was reached: not every row was read.
    pub cut: bool,
}

/// A fresh private folder for the copy, removed with everything in it when it goes out of scope:
/// after a result, an error and a stopped run alike.
struct Scratch(PathBuf);

impl Scratch {
    /// A new folder below `parent`. Folders of earlier runs that a crash left are removed first
    /// (one import runs at a time, and the app runs once).
    fn create(parent: &Path) -> Result<Self, ImportError> {
        create_private_dir(parent).map_err(|_| ImportError::StickyUnreadable)?;
        remove_leftovers(parent);
        let path = parent.join(format!("{SCRATCH_PREFIX}{}", super::new_token()));
        create_private_dir(&path).map_err(|_| ImportError::StickyUnreadable)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if fs::remove_dir_all(&self.0).is_err() {
            eprintln!("hangar-note: sticky notes copy not removed");
        }
    }
}

/// The write-ahead log beside a database: its path with `-wal` added.
fn wal_of(db: &Path) -> PathBuf {
    let mut name = db.as_os_str().to_owned();
    name.push("-wal");
    PathBuf::from(name)
}

/// The database may be read: absolute, local, not cloud storage's placeholder, a plain file.
fn check_file(db: &Path) -> Result<(), ImportError> {
    if !db.is_absolute() || is_remote(db) || on_network_drive(db) {
        return Err(ImportError::NotLocal);
    }
    // Attributes only: a look that opens nothing and downloads nothing.
    let meta = match fs::symlink_metadata(db) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ImportError::StickyNotFound)
        }
        Err(_) => return Err(ImportError::StickyUnreadable),
    };
    if is_cloud_placeholder(&meta) {
        return Err(ImportError::NotDownloaded);
    }
    if !meta.is_file() || is_link_meta(&meta) {
        return Err(ImportError::StickyUnreadable);
    }
    Ok(())
}

/// Size and modification time of the two files, `None` for one that is not there.
type Stamp = (Option<(u64, SystemTime)>, Option<(u64, SystemTime)>);

fn stamp(db: &Path, wal: &Path) -> Stamp {
    let look = |path: &Path| {
        fs::symlink_metadata(path)
            .ok()
            .and_then(|meta| Some((meta.len(), meta.modified().ok()?)))
    };
    (look(db), look(wal))
}

/// Copies `source` to the new file `target`, in pieces, at most [`MAX_STICKY_FILE_BYTES`]. The
/// source is opened for reading only, without following a link (`fsio::open_regular`), and shared
/// as std shares every file, so Sticky Notes is never kept from writing.
fn copy_file(source: &Path, target: &Path, cancel: &AtomicBool) -> Result<(), ImportError> {
    let mut input = crate::fsio::open_regular(source).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            ImportError::StickyNotFound
        } else {
            ImportError::StickyUnreadable
        }
    })?;
    let len = input
        .metadata()
        .map_err(|_| ImportError::StickyUnreadable)?
        .len();
    if len > MAX_STICKY_FILE_BYTES {
        return Err(ImportError::Unsupported);
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
        .map_err(|_| ImportError::StickyUnreadable)?;
    let mut buffer = vec![0u8; COPY_CHUNK];
    let mut total = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(ImportError::Cancelled);
        }
        let read = input
            .read(&mut buffer)
            .map_err(|_| ImportError::StickyUnreadable)?;
        if read == 0 {
            break;
        }
        total += read as u64;
        if total > MAX_STICKY_FILE_BYTES {
            return Err(ImportError::Unsupported);
        }
        output
            .write_all(&buffer[..read])
            .map_err(|_| ImportError::StickyUnreadable)?;
    }
    output.sync_all().map_err(|_| ImportError::StickyUnreadable)
}

/// The database and its log copied into `scratch`; answers the copy of the database. A copy
/// during which either file changed is made again, so the two belong together.
fn copy_database(db: &Path, scratch: &Path, cancel: &AtomicBool) -> Result<PathBuf, ImportError> {
    let wal = wal_of(db);
    // Attributes only: the log of a cloud placeholder is never opened, so never downloaded.
    if fs::symlink_metadata(&wal).is_ok_and(|meta| is_cloud_placeholder(&meta)) {
        return Err(ImportError::NotDownloaded);
    }
    let copy = scratch.join("plum.sqlite");
    let copy_wal = wal_of(&copy);
    for _ in 0..COPY_TRIES {
        let before = stamp(db, &wal);
        for path in [&copy, &copy_wal] {
            let _ = fs::remove_file(path);
        }
        copy_file(db, &copy, cancel)?;
        match copy_file(&wal, &copy_wal, cancel) {
            Ok(()) => {}
            // No log: everything is in the database file.
            Err(ImportError::StickyNotFound) => {}
            Err(error) => return Err(error),
        }
        if stamp(db, &wal) == before {
            return Ok(copy);
        }
    }
    Err(ImportError::StickyUnreadable)
}

/// What a failed query means: a file that is no database is not a Sticky Notes database; anything
/// else (a damaged page, a full disk) could not be read. The log never gets a path or a text.
fn database_error(error: &rusqlite::Error) -> ImportError {
    eprintln!("hangar-note: sticky notes database not read: {error}");
    match error {
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.code == rusqlite::ErrorCode::NotADatabase =>
        {
            ImportError::Unsupported
        }
        _ => ImportError::StickyUnreadable,
    }
}

/// The column names (lowercased) of a table; empty when there is no such table. `table` is one of
/// this module's own constants.
fn columns_of(conn: &Connection, table: &str) -> Result<HashSet<String>, ImportError> {
    let mut statement = conn
        .prepare(&format!("PRAGMA table_info(\"{table}\")"))
        .map_err(|error| database_error(&error))?;
    let names = statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|error| database_error(&error))?;
    let mut found = HashSet::new();
    for name in names.take(256) {
        found.insert(
            name.map_err(|error| database_error(&error))?
                .to_ascii_lowercase(),
        );
    }
    Ok(found)
}

/// The note IDs (lowercased) that have a row in `Media`, by its `ParentId`. A database without
/// that table or column has none.
fn notes_with_images(conn: &Connection) -> HashSet<String> {
    let mut found = HashSet::new();
    if !matches!(is_plain_table(conn, "Media"), Ok(true)) {
        return found;
    }
    let Ok(columns) = columns_of(conn, "Media") else {
        return found;
    };
    if !columns.contains("parentid") {
        return found;
    }
    let Ok(mut statement) = conn.prepare(&format!(
        "SELECT \"ParentId\" FROM \"Media\" LIMIT {MAX_MEDIA_ROWS}"
    )) else {
        return found;
    };
    let Ok(mut rows) = statement.query([]) else {
        return found;
    };
    while let Ok(Some(row)) = rows.next() {
        if found.len() >= MAX_MEDIA_ROWS {
            break;
        }
        if let Ok(ValueRef::Text(bytes)) = row.get_ref(0) {
            if let Ok(id) = std::str::from_utf8(bytes) {
                found.insert(id.to_ascii_lowercase());
            }
        }
    }
    found
}

/// A text column's value: `None` for NULL, an error for anything but text.
fn text_of(value: ValueRef<'_>) -> Result<Option<&str>, SkipReason> {
    match value {
        ValueRef::Null => Ok(None),
        ValueRef::Text(bytes) => std::str::from_utf8(bytes)
            .map(Some)
            .map_err(|_| SkipReason::NotUtf8),
        _ => Err(SkipReason::Unreadable),
    }
}

/// The notes of the copy through `conn`, which [`harden`] made cautious.
fn query_notes(
    conn: &Connection,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<Database, ImportError> {
    // A view or a virtual table named Note could run any query of its own: only a real table is
    // read (security review).
    if !is_plain_table(conn, "Note")? {
        return Err(ImportError::Unsupported);
    }
    let columns = columns_of(conn, "Note")?;
    if !columns.contains("id") || !columns.contains("text") {
        return Err(ImportError::Unsupported);
    }
    // Which optional column sits where in the select list; the names are this list's own.
    let mut select = vec!["\"Id\"", "\"Text\""];
    let mut optional = |name: &str, column: &'static str| {
        columns.contains(name).then(|| {
            select.push(column);
            select.len() - 1
        })
    };
    let theme_at = optional("theme", "\"Theme\"");
    let deleted_at = optional("deletedat", "\"DeletedAt\"");
    let ordered = columns.contains("createdat");
    let sql = format!(
        "SELECT {} FROM \"Note\"{}",
        select.join(", "),
        if ordered {
            " ORDER BY \"CreatedAt\" LIMIT ?1"
        } else {
            " LIMIT ?1"
        }
    );
    let mut statement = conn.prepare(&sql).map_err(|error| database_error(&error))?;
    // One more than may be looked at, so that a longer table is noticed and called cut.
    let wanted = i64::try_from(limits.entries.saturating_add(1)).unwrap_or(i64::MAX);
    let mut rows = statement
        .query([wanted])
        .map_err(|error| database_error(&error))?;
    let images = notes_with_images(conn);
    let mut database = Database::default();
    let mut looked_at = 0usize;
    let mut bytes = 0usize;
    while let Some(row) = rows.next().map_err(|error| database_error(&error))? {
        if cancel.load(Ordering::Relaxed) {
            return Err(ImportError::Cancelled);
        }
        looked_at += 1;
        if looked_at > limits.entries {
            database.cut = true;
            break;
        }
        let deleted = match deleted_at {
            None => false,
            Some(at) => !matches!(
                row.get_ref(at).map_err(|error| database_error(&error))?,
                ValueRef::Null | ValueRef::Integer(0)
            ),
        };
        if deleted {
            database.deleted += 1;
            continue;
        }
        if database.notes.len() >= limits.files {
            database.cut = true;
            break;
        }
        let id = match row.get_ref(0).map_err(|error| database_error(&error))? {
            ValueRef::Text(raw) => std::str::from_utf8(raw)
                .map(str::to_ascii_lowercase)
                .unwrap_or_default(),
            _ => String::new(),
        };
        let theme = match theme_at {
            Some(at) => text_of(row.get_ref(at).map_err(|error| database_error(&error))?)
                .ok()
                .flatten()
                .map_or(NoteColor::default(), color_of),
            None => NoteColor::default(),
        };
        let text = match text_of(row.get_ref(1).map_err(|error| database_error(&error))?) {
            Ok(text) => {
                let text = text.unwrap_or("");
                bytes = bytes.saturating_add(text.len());
                if bytes > limits.bytes {
                    database.cut = true;
                    break;
                }
                Ok(text.to_owned())
            }
            Err(reason) => Err(reason),
        };
        database.notes.push(StickyNote {
            number: database.notes.len() + 1,
            text,
            color: theme,
            images: !id.is_empty() && images.contains(&id),
        });
    }
    Ok(database)
}

/// Whether `name` is an ordinary table of the main database: SQLite's own parsed type
/// (`pragma_table_list`) is `table`, not `view`, `virtual` or `shadow`. The type is never guessed
/// from the SQL text, which comments and spacing can disguise.
fn is_plain_table(conn: &Connection, name: &str) -> Result<bool, ImportError> {
    let mut statement = conn
        .prepare(
            "SELECT type FROM pragma_table_list WHERE schema = 'main' AND name = ?1 COLLATE NOCASE",
        )
        .map_err(|error| database_error(&error))?;
    let mut rows = statement
        .query([name])
        .map_err(|error| database_error(&error))?;
    let Some(row) = rows.next().map_err(|error| database_error(&error))? else {
        return Ok(false);
    };
    let kind: String = row.get(0).map_err(|error| database_error(&error))?;
    Ok(kind == "table")
}

/// The most the copy's engine may hold of one value, of the page cache and of temporary files: a
/// hostile database cannot make one query allocate without bound.
const MAX_VALUE_BYTES: i32 = 16 * 1024 * 1024;
/// Page cache of the copy in KiB (a negative `cache_size` counts KiB).
const CACHE_KIB: i64 = 8 * 1024;
/// How often the guard looks at `cancel` and the clock.
const GUARD_EVERY: Duration = Duration::from_millis(50);

/// The copy's connection made as cautious as SQLite allows: the schema is not trusted (no function
/// of the file's own is run), defensive mode, no attached database, values and cache bounded,
/// temporary data in memory only.
fn harden(conn: &Connection) -> Result<(), ImportError> {
    let fail = |error: rusqlite::Error| database_error(&error);
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)
        .map_err(fail)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)
        .map_err(fail)?;
    conn.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_VALUE_BYTES)
        .map_err(fail)?;
    conn.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)
        .map_err(fail)?;
    conn.pragma_update(None, "temp_store", "MEMORY")
        .map_err(fail)?;
    conn.pragma_update(None, "cache_size", -CACHE_KIB)
        .map_err(fail)?;
    Ok(())
}

/// Runs `work` on `conn` while a guard thread interrupts whatever statement runs once `cancel` is
/// set or `limit` has passed (a crafted database can make a single query run for hours). The
/// interrupted statement fails, which `work` hands on; the guard ends with `work`.
fn guarded<T>(
    conn: &Connection,
    cancel: &AtomicBool,
    limit: Duration,
    work: impl FnOnce() -> Result<T, ImportError>,
) -> Result<T, ImportError> {
    let handle = conn.get_interrupt_handle();
    let done = AtomicBool::new(false);
    /// Ends the guard when `work` ends, also when it panics, so the scope never waits for it.
    struct Finish<'a>(&'a AtomicBool, &'a std::thread::Thread);
    impl Drop for Finish<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
            self.1.unpark();
        }
    }
    std::thread::scope(|scope| {
        let guard = scope.spawn(|| {
            let start = Instant::now();
            while !done.load(Ordering::Relaxed) {
                if cancel.load(Ordering::Relaxed) || start.elapsed() > limit {
                    // Repeated each round: a statement started after the first call needs it too.
                    handle.interrupt();
                }
                std::thread::park_timeout(GUARD_EVERY);
            }
        });
        let _finish = Finish(&done, guard.thread());
        work()
    })
}

/// The notes of the copy at `path`, read only, hardened and guarded.
fn read_copy(path: &Path, limits: &Limits, cancel: &AtomicBool) -> Result<Database, ImportError> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| database_error(&error))?;
    harden(&conn)?;
    guarded(&conn, cancel, limits.query_time, || {
        query_notes(&conn, limits, cancel)
    })
    .map_err(|error| match error {
        // An interrupted statement is a stopped reading when the person stopped it.
        ImportError::StickyUnreadable if cancel.load(Ordering::Relaxed) => ImportError::Cancelled,
        other => other,
    })
}

/// The notes of the database `db`: copied into a private folder below `scratch_parent`, read
/// from the copy, the copy removed. The original is only read as a plain file.
pub fn read_database(
    db: &Path,
    scratch_parent: &Path,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<Database, ImportError> {
    check_file(db)?;
    let scratch = Scratch::create(scratch_parent)?;
    let copy = copy_database(db, &scratch.0, cancel)?;
    // The connection is closed when `read_copy` returns, before `scratch` removes its folder.
    read_copy(&copy, limits, cancel)
}

/// Everything a run would do, worked out from the database as it is now.
fn plan_database(
    service: &NotesService,
    folder: &NoteFolder,
    db: &Path,
    scratch_parent: &Path,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<Planned, ImportError> {
    if !service.store().writable() {
        return Err(NotesError::ReadOnly.into());
    }
    let database = read_database(db, scratch_parent, limits, cancel)?;
    let mut counts = StickyCounts {
        deleted: database.deleted,
        ..StickyCounts::default()
    };
    let mut drafts = Vec::new();
    let mut problems = Vec::new();
    let mut colors = HashMap::new();
    for note in database.notes {
        let shown = format!("#{}", note.number);
        let raw = match note.text {
            Ok(raw) => raw,
            Err(reason) => {
                problems.push(Problem {
                    path: shown,
                    reason,
                });
                continue;
            }
        };
        let shaped = shape_text(&raw);
        let first = shaped
            .text
            .lines()
            .find(|line| !without_images(line).trim().is_empty());
        let (title, reason) = match first {
            None => (None, SkipReason::Empty),
            Some(line) => (clean_title(line), SkipReason::NoTitle),
        };
        let Some(title) = title else {
            problems.push(Problem {
                path: shown,
                reason,
            });
            continue;
        };
        if shaped.text.len() > MAX_NOTE_BYTES {
            problems.push(Problem {
                path: shown,
                reason: SkipReason::TooLarge,
            });
            continue;
        }
        counts.with_images += usize::from(note.images);
        counts.cleaned += usize::from(shaped.cleaned);
        if note.color != NoteColor::default() {
            colors.insert(shown.clone(), note.color);
        }
        drafts.push(Draft {
            shown,
            key: String::new(),
            stem: String::new(),
            title,
            text: shaped.text,
            cleared: false,
        });
    }
    let (items, duplicates) = settle(service, folder, drafts, &mut problems)?;
    problems.sort_by(super::by_path);
    Ok(Planned {
        items,
        duplicates,
        problems,
        hints: Default::default(),
        other_files: 0,
        cut: database.cut,
        colors,
        sticky: Some(counts),
    })
}

/// What importing the Sticky Notes database `db` into `folder` would do, read from a copy of it
/// as it is now. Writes no note and touches no original file. Once `cancel` is set it stops with
/// [`ImportError::Cancelled`].
pub fn preview(
    service: &NotesService,
    folder: &NoteFolder,
    db: &Path,
    scratch_parent: &Path,
    cancel: &AtomicBool,
) -> Result<Preview, ImportError> {
    preview_within(
        service,
        folder,
        db,
        scratch_parent,
        &Limits::default(),
        cancel,
    )
}

pub(crate) fn preview_within(
    service: &NotesService,
    folder: &NoteFolder,
    db: &Path,
    scratch_parent: &Path,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<Preview, ImportError> {
    let planned = plan_database(service, folder, db, scratch_parent, limits, cancel)?;
    let (problems, problem_count) = listed(planned.problems);
    Ok(Preview {
        notes: planned.items.len(),
        duplicates: planned.duplicates,
        other_files: 0,
        cut: planned.cut,
        hints: planned.hints,
        sticky: planned.sticky,
        problems,
        problem_count,
    })
}

/// Imports the Sticky Notes database `db` into `folder`: copied and planned as [`preview`] does,
/// then the notes are made a batch at a time as the folder import makes them (`progress` and
/// `cancel` as there).
pub fn run(
    service: &NotesService,
    folder: &NoteFolder,
    db: &Path,
    scratch_parent: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Outcome, ImportError> {
    run_within(
        service,
        folder,
        db,
        scratch_parent,
        &Limits::default(),
        cancel,
        progress,
    )
}

pub(crate) fn run_within(
    service: &NotesService,
    folder: &NoteFolder,
    db: &Path,
    scratch_parent: &Path,
    limits: &Limits,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Outcome, ImportError> {
    let planned = match plan_database(service, folder, db, scratch_parent, limits, cancel) {
        Ok(planned) => planned,
        Err(ImportError::Cancelled) => {
            return Ok(Outcome {
                created: 0,
                total: 0,
                duplicates: 0,
                cancelled: true,
                problems: Vec::new(),
                problem_count: 0,
            })
        }
        Err(error) => return Err(error),
    };
    Ok(make_notes(
        service, folder, planned, limits, cancel, progress,
    ))
}

#[cfg(test)]
mod tests;
