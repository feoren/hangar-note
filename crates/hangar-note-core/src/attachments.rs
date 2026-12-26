//! Files attached to private notes (ADR 0065): a copy in `<scope>/files/<hash>/<name>`, which a
//! note links as `[name](files/<hash>/<name>)`. The note stays plain Markdown and no index knows
//! of files. `<hash>` is the start of the SHA-256 of the bytes, so the same file is stored once
//! and a changed one gets a new folder.
//!
//! - **Only the exact form** ([`FileName::parse`]) ever becomes a path: 32 lowercase hex digits
//!   and a name that [`clean_name`] leaves as it is. So no text of a note reaches another file,
//!   whoever wrote it.
//! - **Links are not followed:** the folders must be plain folders, the file a plain file, and a
//!   source that is a symbolic link or junction is refused.
//! - **Copied, never moved:** the source is only read. The copy is written to a temporary file and
//!   renamed, so a cut off copy never leaves half a file under its name.
//! - **Nothing starts a program:** only the types of [`action_of`]'s list open in their default
//!   program, and only while the bytes still hash to the folder's name unless the person chooses
//!   "Open anyway"; everything else is only shown in its folder.
//! - **The "from the internet" mark** of Windows (`Zone.Identifier`) travels with the copy; bytes
//!   without a known source (a drop) get it.
//! - **Nothing here ever deletes a file,** as for images (ADR 0038): a note in the trash, an
//!   earlier version or Hangar may still name it.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Write as _};
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, Serializer};
use sha2::{Digest as _, Sha256};

use crate::fsio::{
    create_private_dir, create_private_file, is_link_meta, is_regular_dir, is_regular_file,
    open_regular, temp_path_in,
};
use crate::naming::{cut_name, is_reserved_on_windows, without_invisible, FORBIDDEN_CHARS};
use crate::notes::{NoteFolder, NotesError, NotesStore};

/// The folder of a scope's attached files, beside its notes.
pub const FILES_DIR: &str = "files";
/// The largest file a note takes.
pub const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;
/// Hex digits of the SHA-256 that name a file's folder: 128 bits, short enough for Windows' path
/// limit.
const HASH_CHARS: usize = 32;
/// The longest name of an attached file, extension included.
const MAX_NAME_CHARS: usize = 80;
const MAX_NAME_BYTES: usize = 200;
/// The longest extension kept when a long name is cut.
const MAX_EXTENSION_CHARS: usize = 12;
const FALLBACK_NAME: &str = "file";

/// The mark of a copy whose source is unknown: the internet zone.
#[cfg(windows)]
const INTERNET_MARK: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";
#[cfg(not(windows))]
const INTERNET_MARK: &[u8] = b"";
/// A mark is a few short lines; more is not copied.
#[cfg(windows)]
const MAX_MARK_BYTES: u64 = 4096;

/// File types that open in their default program on a click. Everything else, programs, scripts,
/// shortcuts, web pages, Office files with macros or in the old formats that can hold them, is
/// only shown in its folder.
const OPENABLE: &[&str] = &[
    "7z", "avi", "bmp", "csv", "docx", "epub", "flac", "gif", "jpeg", "jpg", "log", "m4a", "md",
    "mkv", "mov", "mp3", "mp4", "odp", "ods", "odt", "ogg", "opus", "pdf", "png", "pptx", "tif",
    "tiff", "txt", "wav", "webm", "webp", "xlsx",
];

pub const FILE_TOO_LARGE_CODE: &str = "file-too-large";
pub const FILE_MISSING_CODE: &str = "file-missing";
pub const FILE_NOT_PLAIN_CODE: &str = "file-not-plain";
pub const FILE_TOO_MANY_CODE: &str = "file-too-many";
pub const FILE_CHANGED_CODE: &str = "file-changed";
pub const FILE_BUSY_CODE: &str = "file-busy";

#[derive(Debug, thiserror::Error)]
pub enum AttachError {
    #[error("File too large: at most {MAX_FILE_BYTES} bytes")]
    TooLarge,
    /// No such attachment, an address that is none, or a copy that is not what its name says.
    #[error("File not found")]
    Missing,
    /// A folder, a link or a device where a file was expected.
    #[error("Not a plain file")]
    NotPlain,
    /// More files chosen at once than one dialog takes.
    #[error("Too many files at once")]
    TooMany,
    /// Not opened: the file is not the attached one any more. The person may still want it.
    #[error("The file changed")]
    Changed,
    /// Not opened: another program holds it open for writing.
    #[error("The file is open in another program")]
    Busy,
    #[error(transparent)]
    Notes(#[from] NotesError),
}

impl AttachError {
    /// The fixed code the window gets (security review B4).
    pub fn code(&self) -> &'static str {
        match self {
            Self::TooLarge => FILE_TOO_LARGE_CODE,
            Self::Missing => FILE_MISSING_CODE,
            Self::NotPlain => FILE_NOT_PLAIN_CODE,
            Self::TooMany => FILE_TOO_MANY_CODE,
            Self::Changed => FILE_CHANGED_CODE,
            Self::Busy => FILE_BUSY_CODE,
            Self::Notes(error) => error.code(),
        }
    }
}

impl Serialize for AttachError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

fn io_error(path: &Path, source: io::Error) -> AttachError {
    NotesError::Io {
        path: path.to_path_buf(),
        source,
    }
    .into()
}

/// A file name that is safe to store on every platform and in a Markdown link: no path, no
/// character Windows refuses, no invisible or control character (a right to left override would
/// disguise the extension), no bracket, no leading or trailing dot or space, no device name, and
/// at most [`MAX_NAME_CHARS`] with the extension kept. Applying it twice changes nothing more.
pub fn clean_name(raw: &str) -> String {
    let shown: String = without_invisible(raw)
        .chars()
        .map(|c| match c {
            '[' => '(',
            ']' => ')',
            '\u{2028}' | '\u{2029}' => ' ',
            c if c.is_control() => ' ',
            c if FORBIDDEN_CHARS.contains(c) => '_',
            c => c,
        })
        .collect();
    let shown = trim_name(&shown);
    let mut name = match shown.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty()
                && !extension.is_empty()
                && extension.chars().count() <= MAX_EXTENSION_CHARS =>
        {
            let tail = extension.chars().count() + 1;
            let stem = trim_name(cut_name(
                stem,
                MAX_NAME_CHARS - tail,
                MAX_NAME_BYTES.saturating_sub(extension.len() + 1),
            ));
            let stem = if stem.is_empty() { FALLBACK_NAME } else { stem };
            format!("{stem}.{extension}")
        }
        _ => trim_name(cut_name(shown, MAX_NAME_CHARS, MAX_NAME_BYTES)).to_owned(),
    };
    if name.is_empty() {
        name = FALLBACK_NAME.to_owned();
    }
    if is_reserved_on_windows(&name) {
        name.insert(0, '_');
        // The underscore may push a full length name over the limit.
        return clean_name(&name);
    }
    name
}

fn trim_name(name: &str) -> &str {
    name.trim_matches(|c: char| c == '.' || c.is_whitespace())
}

/// The characters of a name a Markdown link destination cannot hold as they are.
fn needs_encoding(c: char) -> bool {
    matches!(c, ' ' | '(' | ')' | '#' | '%' | '<' | '>' | '`') || c.is_whitespace()
}

fn encode_name(name: &str) -> String {
    let mut encoded = String::with_capacity(name.len());
    for c in name.chars() {
        if needs_encoding(c) {
            let mut bytes = [0; 4];
            for byte in c.encode_utf8(&mut bytes).bytes() {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        } else {
            encoded.push(c);
        }
    }
    encoded
}

/// Percent decoding; `None` for a broken escape or bytes that are no UTF-8.
fn decode_name(encoded: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut rest = encoded.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let hex = [rest.next()?, rest.next()?];
            let hex = std::str::from_utf8(&hex).ok()?;
            if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

/// A percent encoded name or header value, `None` for a broken one.
pub fn decode_component(encoded: &str) -> Option<String> {
    decode_name(encoded)
}

fn is_hash_digit(b: u8) -> bool {
    matches!(b, b'0'..=b'9' | b'a'..=b'f')
}

/// Whether a click opens the file in its program or only shows it in its folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FileAction {
    Open,
    Show,
}

/// The action for a file called `name`, by its last extension and the allow list.
pub fn action_of(name: &str) -> FileAction {
    let allowed = name.rsplit_once('.').is_some_and(|(_, extension)| {
        OPENABLE
            .iter()
            .any(|allowed| extension.eq_ignore_ascii_case(allowed))
    });
    if allowed {
        FileAction::Open
    } else {
        FileAction::Show
    }
}

/// The checked address of an attached file. Only [`FileName::parse`] and the copy make one, so a
/// path built from it names a file directly in its own folder under `files`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileName {
    hash: String,
    name: String,
}

impl FileName {
    /// Reads `files/<32 lowercase hex>/<name>`, the name percent encoded or not; anything else is
    /// no address of an attachment.
    pub fn parse(address: &str) -> Option<Self> {
        let rest = address.strip_prefix(FILES_DIR)?.strip_prefix('/')?;
        let (hash, encoded) = rest.split_once('/')?;
        if hash.len() != HASH_CHARS || !hash.bytes().all(is_hash_digit) {
            return None;
        }
        let name = decode_name(encoded)?;
        (clean_name(&name) == name).then(|| Self {
            hash: hash.to_owned(),
            name,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The address a note links the file with, always with `/`.
    pub fn address(&self) -> String {
        format!("{FILES_DIR}/{}/{}", self.hash, encode_name(&self.name))
    }

    fn folder_in(&self, scope: &Path) -> PathBuf {
        scope.join(FILES_DIR).join(&self.hash)
    }

    /// The file's path in `scope`, only while it and its folders are plain.
    fn path_in(&self, scope: &Path) -> Option<PathBuf> {
        let folder = self.folder_in(scope);
        let path = folder.join(&self.name);
        (is_regular_dir(&scope.join(FILES_DIR))
            && is_regular_dir(&folder)
            && is_regular_file(&path))
        .then_some(path)
    }
}

/// Every attachment address in `text` with its place, in order: any mention of the exact form
/// that is not part of a longer path or word.
pub(crate) fn addresses(text: &str) -> impl Iterator<Item = (Range<usize>, FileName)> + '_ {
    let in_path = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '\\' | '.' | '%');
    text.match_indices(FILES_DIR)
        .filter(move |(start, _)| !text[..*start].chars().next_back().is_some_and(in_path))
        .filter_map(move |(start, _)| {
            let rest = &text[start..];
            let end = rest
                .find(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '<' | '>' | '"'))
                .unwrap_or(rest.len());
            let name = FileName::parse(&rest[..end])?;
            Some((start..start + end, name))
        })
}

/// The attachments `text` names, each once: as written, and as Markdown reads it once entities
/// and backslash escapes are resolved, so no disguised link slips past the lock or a move.
pub fn named_in(text: &str) -> Vec<FileName> {
    let mut seen = HashSet::new();
    let read = crate::images::unescaped(text);
    addresses(text)
        .chain(addresses(&read))
        .map(|(_, name)| name)
        .filter(|name| seen.insert(name.clone()))
        .collect()
}

/// The "from the internet" mark of `path` (Windows), `None` without one.
fn read_mark(path: &Path) -> Option<Vec<u8>> {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        let mut mark = Vec::new();
        fs::File::open(stream)
            .ok()?
            .take(MAX_MARK_BYTES)
            .read_to_end(&mut mark)
            .ok()?;
        Some(mark)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// Puts `mark` on `path`. A file system without streams (FAT, a network share) has no marks to
/// keep; that is not worth failing a copy for, but it is logged.
fn write_mark(path: &Path, mark: &[u8]) {
    if !cfg!(windows) || mark.is_empty() {
        return;
    }
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    if let Err(error) = fs::write(stream, mark) {
        eprintln!(
            "hangar-note: an attached file keeps no internet mark ({})",
            crate::fsio::log_cause(&error)
        );
    }
}

/// An attached file as the window is told of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Attached {
    pub address: String,
    pub name: String,
}

/// What a card shows of an attached file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileInfo {
    pub name: String,
    pub size: u64,
    pub action: FileAction,
}

/// Copies the file at `source` into `folder`'s attachments. The source must be a plain file, not
/// a link; its "from the internet" mark goes along.
pub fn add_path(
    store: &NotesStore,
    folder: &NoteFolder,
    source: &Path,
) -> Result<Attached, AttachError> {
    // Not `is_regular_file`: a file of a cloud provider is a reparse point but no link, and the
    // person chose it.
    let seen = fs::symlink_metadata(source).map_err(|_| AttachError::Missing)?;
    if seen.file_type().is_symlink() || !seen.is_file() {
        return Err(AttachError::NotPlain);
    }
    if seen.len() > MAX_FILE_BYTES {
        return Err(AttachError::TooLarge);
    }
    let file = fs::File::open(source).map_err(|_| AttachError::Missing)?;
    if !file.metadata().is_ok_and(|meta| meta.is_file()) {
        return Err(AttachError::NotPlain);
    }
    let name = source
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    add_reader(
        store,
        folder,
        &name,
        file,
        read_mark(source),
        MAX_FILE_BYTES,
    )
}

/// Stores `bytes` dropped into a window as an attachment called `name`. Where they came from is
/// unknown, so they carry the internet mark.
pub fn add_bytes(
    store: &NotesStore,
    folder: &NoteFolder,
    name: &str,
    bytes: &[u8],
) -> Result<Attached, AttachError> {
    let mark = (!INTERNET_MARK.is_empty()).then(|| INTERNET_MARK.to_vec());
    add_reader(store, folder, name, bytes, mark, MAX_FILE_BYTES)
}

fn make_plain_dir(dir: &Path) -> Result<(), AttachError> {
    if fs::symlink_metadata(dir).is_err() {
        create_private_dir(dir).map_err(|error| io_error(dir, error))?;
    }
    if is_regular_dir(dir) {
        Ok(())
    } else {
        Err(NotesError::InvalidFolder("the files folder is no plain folder").into())
    }
}

/// Copies `source` to `target` and answers the start of its hash.
fn stream_to(
    mut source: impl Read,
    target: &mut fs::File,
    max: u64,
) -> Result<String, AttachError> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let read = match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(io_error(Path::new(FILES_DIR), error)),
        };
        total += read as u64;
        if total > max {
            return Err(AttachError::TooLarge);
        }
        hasher.update(&buffer[..read]);
        target
            .write_all(&buffer[..read])
            .map_err(|error| io_error(Path::new(FILES_DIR), error))?;
    }
    target
        .sync_all()
        .map_err(|error| io_error(Path::new(FILES_DIR), error))?;
    Ok(hex_prefix(&hasher.finalize()))
}

fn hex_prefix(digest: &[u8]) -> String {
    digest
        .iter()
        .take(HASH_CHARS / 2)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The start of the hash of the file at `path`, `None` when it is no plain file or too large.
fn hash_of(path: &Path) -> Option<String> {
    hash_from(&open_regular(path).ok()?)
}

fn hash_from(open: &fs::File) -> Option<String> {
    let mut file = open.take(MAX_FILE_BYTES + 1);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                total += read as u64;
                hasher.update(&buffer[..read]);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    (total <= MAX_FILE_BYTES).then(|| hex_prefix(&hasher.finalize()))
}

/// The most copies of one file beside edited ones.
const MAX_COPIES: u32 = 100;

/// Gives the copy at `temp` a name in `dir`. A file of the same bytes is taken as it is; one with
/// other bytes, which the person has edited, is never replaced: the copy gets the next free name.
fn keep_copy(
    temp: &Path,
    dir: &Path,
    file: FileName,
    mark: Option<&[u8]>,
) -> Result<FileName, AttachError> {
    for number in 1..=MAX_COPIES {
        let candidate = FileName {
            hash: file.hash.clone(),
            name: numbered(&file.name, number),
        };
        let path = dir.join(&candidate.name);
        match fs::symlink_metadata(&path) {
            Ok(meta) if !meta.is_file() || is_link_meta(&meta) => {
                return Err(AttachError::NotPlain);
            }
            // The same file again: keep the one there, but never lose a mark.
            Ok(_) if hash_of(&path).as_deref() == Some(candidate.hash.as_str()) => {
                if let (Some(mark), None) = (mark, read_mark(&path)) {
                    write_mark(&path, mark);
                }
                return Ok(candidate);
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                crate::fsio::rename_no_replace(temp, &path)
                    .map_err(|error| io_error(&path, error))?;
                return Ok(candidate);
            }
            Err(error) => return Err(io_error(&path, error)),
        }
    }
    Err(io_error(dir, io::ErrorKind::AlreadyExists.into()))
}

/// `name` for the first copy, then "stem (2).ext" and so on, still a clean name.
fn numbered(name: &str, number: u32) -> String {
    if number == 1 {
        return name.to_owned();
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if extension.chars().count() <= MAX_EXTENSION_CHARS => {
            (stem, format!(".{extension}"))
        }
        _ => (name, String::new()),
    };
    let tail = format!(" ({number}){extension}");
    let stem = cut_name(
        stem,
        MAX_NAME_CHARS.saturating_sub(tail.chars().count()),
        MAX_NAME_BYTES.saturating_sub(tail.len()),
    );
    clean_name(&format!("{stem}{tail}"))
}

fn add_reader(
    store: &NotesStore,
    folder: &NoteFolder,
    name: &str,
    source: impl Read,
    mark: Option<Vec<u8>>,
    max: u64,
) -> Result<Attached, AttachError> {
    let name = clean_name(name);
    // The scope lock is not held while the bytes are copied, only while the copy gets its name.
    let files = store.with_scope_locked(folder, |scope| {
        let files = scope.join(FILES_DIR);
        make_plain_dir(&files)?;
        Ok::<_, AttachError>(files)
    })?;
    let temp = temp_path_in(&files, FALLBACK_NAME);
    let stored = (|| {
        let mut target = create_private_file(&temp).map_err(|error| io_error(&temp, error))?;
        let hash = stream_to(source, &mut target, max)?;
        drop(target);
        if let Some(mark) = &mark {
            write_mark(&temp, mark);
        }
        let file = FileName { hash, name };
        let file = store.with_scope_locked(folder, |scope| {
            // Checked again: the folder may have been swapped while the bytes were copied.
            make_plain_dir(&scope.join(FILES_DIR))?;
            let dir = file.folder_in(scope);
            make_plain_dir(&dir)?;
            keep_copy(&temp, &dir, file, mark.as_deref())
        })?;
        Ok(Attached {
            address: file.address(),
            name: file.name,
        })
    })();
    // Gone already after the rename; anything left over goes.
    let _ = fs::remove_file(&temp);
    stored
}

fn located(
    store: &NotesStore,
    folder: &NoteFolder,
    address: &str,
) -> Result<(FileName, PathBuf), AttachError> {
    let file = FileName::parse(address).ok_or(AttachError::Missing)?;
    let scope = store.scope_dir(folder)?.ok_or(AttachError::Missing)?;
    let path = file.path_in(&scope).ok_or(AttachError::Missing)?;
    Ok((file, path))
}

/// Name, size and action of the attachment a note of `folder` links as `address`. Reads only.
pub fn info(
    store: &NotesStore,
    folder: &NoteFolder,
    address: &str,
) -> Result<FileInfo, AttachError> {
    let (file, path) = located(store, folder, address)?;
    let size = fs::symlink_metadata(&path)
        .map_err(|_| AttachError::Missing)?
        .len();
    Ok(FileInfo {
        action: action_of(&file.name),
        name: file.name,
        size,
    })
}

/// What the person asked for on a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileWish {
    /// A click: an allowed type opens while it is still the attached one, the rest is shown.
    Open,
    /// "Open anyway", after hearing that it was changed. Only allowed types open.
    Anyway,
    /// Show it in its folder.
    Show,
}

/// What to do with the file.
#[derive(Debug)]
pub struct Checked {
    pub path: PathBuf,
    pub action: FileAction,
    /// Keeps others from writing the file until it was handed to its program (Windows).
    _held: Option<fs::File>,
}

/// Opens `path` for reading; on Windows nobody can write, rename or delete it while the handle
/// lives. `Ok(None)` for what is no plain file.
fn hold(path: &Path) -> Result<Option<fs::File>, AttachError> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).map_err(|error| {
        // Somebody has it open for writing, which this handle does not share.
        #[cfg(windows)]
        if error.raw_os_error()
            == i32::try_from(windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION).ok()
        {
            return AttachError::Busy;
        }
        let _ = error;
        AttachError::Missing
    })?;
    Ok(file
        .metadata()
        .is_ok_and(|meta| meta.is_file() && !is_link_meta(&meta))
        .then_some(file))
}

/// The path to open or show for `address`. A file that opens in a program on a click must still be
/// the one that was attached (its bytes hash to the folder's name); a changed one is opened only
/// on [`FileWish::Anyway`].
pub fn checked_path(
    store: &NotesStore,
    folder: &NoteFolder,
    address: &str,
    wish: FileWish,
) -> Result<Checked, AttachError> {
    let (file, path) = located(store, folder, address)?;
    let openable = wish != FileWish::Show && action_of(&file.name) == FileAction::Open;
    let held = if openable { hold(&path)? } else { None };
    if wish == FileWish::Open {
        if let Some(held) = &held {
            if hash_from(held).is_none_or(|hash| hash != file.hash) {
                return Err(AttachError::Changed);
            }
        }
    }
    Ok(Checked {
        action: if held.is_some() {
            FileAction::Open
        } else {
            FileAction::Show
        },
        path,
        _held: held,
    })
}

/// What one export takes along at most.
const EXPORT_FILES: usize = 500;
const EXPORT_BYTES: u64 = 1024 * 1024 * 1024;

/// Copies the attachments `text` names from `folder` into `files/` beside the exported file
/// `target`, so its links work there. A file already there is never replaced; it counts only if it
/// has the same bytes. Returns how many are missing beside the file.
pub fn copy_beside(store: &NotesStore, folder: &NoteFolder, text: &str, target: &Path) -> usize {
    let names = named_in(text);
    let Some(parent) = target.parent() else {
        return names.len();
    };
    let mut room = EXPORT_BYTES;
    let there = names
        .iter()
        .take(EXPORT_FILES)
        .filter(|name| copy_one(store, folder, name, parent, &mut room))
        .count();
    names.len() - there
}

fn copy_one(
    store: &NotesStore,
    folder: &NoteFolder,
    file: &FileName,
    beside: &Path,
    room: &mut u64,
) -> bool {
    let Ok((_, source)) = located(store, folder, &file.address()) else {
        return false;
    };
    let dir = file.folder_in(beside);
    let path = dir.join(&file.name);
    if is_regular_file(&path) {
        return hash_of(&path).as_deref() == Some(file.hash.as_str());
    }
    if make_plain_dir(&beside.join(FILES_DIR)).is_err() || make_plain_dir(&dir).is_err() {
        return false;
    }
    let temp = temp_path_in(&dir, FALLBACK_NAME);
    let copied = (|| {
        let source_file = open_regular(&source).ok()?;
        let size = source_file.metadata().ok()?.len();
        *room = room.checked_sub(size)?;
        let mut target = create_private_file(&temp).ok()?;
        let hash = stream_to(source_file, &mut target, MAX_FILE_BYTES).ok()?;
        drop(target);
        if hash != file.hash {
            return None;
        }
        if let Some(mark) = read_mark(&source) {
            write_mark(&temp, &mark);
        }
        crate::fsio::rename_no_replace(&temp, &path).ok()
    })()
    .is_some();
    let _ = fs::remove_file(&temp);
    copied
}

#[cfg(test)]
#[path = "attachments_tests.rs"]
mod tests;
