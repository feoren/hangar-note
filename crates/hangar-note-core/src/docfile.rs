//! One JSON file of Hangar Note's own in its data folder (`marks.json`, `templates.json`, ADR
//! 0015), changed only by a read, modify, write under `.<file>.lock` beside it (`fsio::take_lock`),
//! the pattern of `meta.rs` and `categories.rs`: the file is read again under the lock, only the
//! one change is applied, and the result is written atomically. No process writes back a stale
//! copy over another one's change. Reading needs no lock, since every write is atomic.
//!
//! The file is untrusted: what it holds is cleaned by the [`Document`]'s own `parse`. A file that
//! is not one at all (not JSON, another version or shape, past its read limit) is set aside as
//! `<name>.broken-<millis>` before the next write, never overwritten unseen; while the notes are
//! read only it stays where it is until a change finds it. A file that cannot be read at all
//! (rights, a disk error) is never written over from the copy in memory: the change fails with
//! its code, so nothing another process wrote meanwhile is lost.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use crate::fsio::{
    lock, lock_path_beside, read_capped, set_aside, take_lock, try_set_aside, write_atomic,
    StorageCode,
};
use crate::meta::MetaWrites;

/// As `meta.rs`: a read-modify-write takes milliseconds, so running out means the other process
/// hangs, and the change fails with `io`.
pub const DOC_LOCK_WAIT: Duration = Duration::from_secs(2);
const DOC_LOCK_RETRY: Duration = Duration::from_millis(5);

/// The content of one such file, with its own rules.
pub trait Document: Clone + PartialEq + Default {
    /// The read limit; a change that would write more is refused with `too-large`, so the file
    /// never outgrows its own limit and is set aside with everything in it.
    const MAX_BYTES: usize;
    /// The file's content, cleaned; `None` for anything that is not this document at all.
    fn parse(bytes: &[u8]) -> Option<Self>;
    fn to_bytes(&self) -> serde_json::Result<Vec<u8>>;
}

/// A failed read or write of the file. Shown and logged without the path (security review B3).
#[derive(Debug, thiserror::Error)]
#[error("{}", crate::fsio::storage_log_io(path, source))]
pub struct DocIo {
    pub path: PathBuf,
    #[source]
    pub source: io::Error,
}

impl DocIo {
    pub fn code(&self) -> StorageCode {
        StorageCode::of(&self.source)
    }
}

enum Read<T> {
    Valid(T),
    Missing,
    /// Not this document, or past its read limit: never written over unseen.
    Unreadable,
    /// The read itself failed (rights, a disk error); logged.
    Failed(io::Error),
}

fn read_disk<T: Document>(path: &Path) -> Read<T> {
    match read_capped(path, T::MAX_BYTES) {
        Ok(Some(bytes)) => T::parse(&bytes).map_or(Read::Unreadable, Read::Valid),
        Ok(None) => Read::Unreadable,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Read::Missing,
        Err(error) => {
            eprintln!(
                "hangar-note: not read: {}",
                crate::fsio::storage_log_io(path, &error)
            );
            Read::Failed(error)
        }
    }
}

/// The document in memory, written through on every change over the file as it is then.
#[derive(Debug)]
pub struct DocStore<T> {
    path: PathBuf,
    lock_path: PathBuf,
    data: Mutex<T>,
}

impl<T: Document> DocStore<T> {
    /// Opens `path`. An unreadable file is set aside only with [`MetaWrites::Allowed`]; otherwise
    /// it stays untouched until a change finds it.
    pub fn open(path: &Path, writes: MetaWrites) -> Self {
        let data = match read_disk::<T>(path) {
            Read::Valid(data) => data,
            Read::Unreadable => {
                if writes == MetaWrites::Allowed {
                    set_aside(path);
                } else {
                    eprintln!("hangar-note: an own data file is unreadable; left in place while read only");
                }
                T::default()
            }
            Read::Missing | Read::Failed(_) => T::default(),
        };
        Self {
            path: path.to_path_buf(),
            lock_path: lock_path_beside(path),
            data: Mutex::new(data),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the file again (another process may have changed it). An unreadable or missing file
    /// reads as empty; a failed read keeps what memory holds.
    pub fn refresh(&self) -> T {
        let mut data = lock(&self.data);
        match read_disk::<T>(&self.path) {
            Read::Valid(fresh) => *data = fresh,
            Read::Missing | Read::Unreadable => *data = T::default(),
            Read::Failed(_) => {}
        }
        data.clone()
    }

    /// A look at the document as last read or written.
    pub fn with<R>(&self, look: impl FnOnce(&T) -> R) -> R {
        look(&lock(&self.data))
    }

    /// Applies one change to the file as it is now, under the lock file, and writes it when
    /// something changed. A missing file takes the document in memory, an unreadable one is set
    /// aside first; a read that fails (rights, a disk error) ends the change with its code, since
    /// the copy in memory may be older than the file. A refused change writes nothing.
    pub fn change<R, E: From<DocIo>>(
        &self,
        apply: impl FnOnce(&mut T) -> Result<R, E>,
    ) -> Result<R, E> {
        let io_error = |path: &Path, source| DocIo {
            path: path.to_path_buf(),
            source,
        };
        let _held = take_lock(&self.lock_path, DOC_LOCK_WAIT, DOC_LOCK_RETRY)
            .map_err(|source| io_error(&self.lock_path, source))?;
        let mut data = lock(&self.data);
        let (current, unreadable) = match read_disk::<T>(&self.path) {
            Read::Valid(fresh) => (fresh, false),
            Read::Missing => (data.clone(), false),
            Read::Unreadable => (data.clone(), true),
            Read::Failed(source) => return Err(io_error(&self.path, source).into()),
        };
        let mut next = current.clone();
        let answer = match apply(&mut next) {
            Ok(answer) => answer,
            Err(error) => {
                if !unreadable {
                    *data = current;
                }
                return Err(error);
            }
        };
        if next == current {
            *data = next;
            return Ok(answer);
        }
        if unreadable {
            try_set_aside(&self.path).map_err(|source| io_error(&self.path, source))?;
        }
        let bytes = next
            .to_bytes()
            .map_err(|error| io_error(&self.path, io::Error::other(error)))?;
        if bytes.len() > T::MAX_BYTES {
            let error = io::Error::new(io::ErrorKind::FileTooLarge, "own data file too large");
            return Err(io_error(&self.path, error).into());
        }
        write_atomic(&self.path, &bytes).map_err(|source| io_error(&self.path, source))?;
        *data = next;
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::fs;

    /// A list of words, at most 64 bytes on disk.
    #[derive(Debug, Clone, PartialEq, Default)]
    struct Words(Vec<String>);

    impl Document for Words {
        const MAX_BYTES: usize = 64;
        fn parse(bytes: &[u8]) -> Option<Self> {
            serde_json::from_slice(bytes).ok().map(Words)
        }
        fn to_bytes(&self) -> serde_json::Result<Vec<u8>> {
            serde_json::to_vec(&self.0)
        }
    }

    #[derive(Debug)]
    enum Refused {
        No,
        Io(DocIo),
    }

    impl From<DocIo> for Refused {
        fn from(error: DocIo) -> Self {
            Self::Io(error)
        }
    }

    fn add(word: &str) -> impl FnOnce(&mut Words) -> Result<(), Refused> + '_ {
        move |words| {
            words.0.push(word.to_owned());
            Ok(())
        }
    }

    #[test]
    fn two_stores_on_one_file_keep_each_others_changes() {
        let dir = TempDir::new("docfile-two");
        let path = dir.path().join("words.json");
        let a = DocStore::<Words>::open(&path, MetaWrites::Allowed);
        let b = DocStore::<Words>::open(&path, MetaWrites::Allowed);
        a.change(add("one")).unwrap();
        // B's copy is stale; its change applies to the file as it is now.
        b.change(add("two")).unwrap();
        assert_eq!(a.refresh().0, ["one", "two"]);
        assert!(dir.path().join(".words.json.lock").is_file());
    }

    #[test]
    fn a_refused_or_empty_change_writes_nothing() {
        let dir = TempDir::new("docfile-refused");
        let path = dir.path().join("words.json");
        let store = DocStore::<Words>::open(&path, MetaWrites::Allowed);
        assert!(matches!(
            store.change(|_| Err::<(), _>(Refused::No)),
            Err(Refused::No)
        ));
        store.change(|_| Ok::<_, Refused>(())).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn a_broken_file_is_set_aside_before_a_write_and_kept_while_read_only() {
        let dir = TempDir::new("docfile-broken");
        let path = dir.path().join("words.json");
        fs::write(&path, b"{ broken marker-doc-5c1").unwrap();
        let store = DocStore::<Words>::open(&path, MetaWrites::Deferred);
        assert!(store.with(|words| words.0.is_empty()));
        assert_eq!(fs::read(&path).unwrap(), b"{ broken marker-doc-5c1");
        store.change(add("one")).unwrap();
        let aside: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("words.json.broken-")
            })
            .collect();
        assert_eq!(aside.len(), 1);
        assert_eq!(
            fs::read(aside[0].path()).unwrap(),
            b"{ broken marker-doc-5c1"
        );
        assert_eq!(store.refresh().0, ["one"]);
    }

    /// A file that cannot be read (here: a folder in its place) is never written over from the
    /// copy in memory; the change fails with its code and memory keeps what it had.
    #[test]
    fn a_failed_read_ends_the_change_without_writing() {
        let dir = TempDir::new("docfile-failed");
        let path = dir.path().join("words.json");
        let store = DocStore::<Words>::open(&path, MetaWrites::Allowed);
        store.change(add("one")).unwrap();
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let Err(Refused::Io(_)) = store.change(add("two")) else {
            panic!("not refused");
        };
        assert!(path.is_dir());
        assert_eq!(store.with(|words| words.0.clone()), ["one"]);
    }

    #[test]
    fn a_change_past_the_read_limit_is_refused() {
        let dir = TempDir::new("docfile-large");
        let path = dir.path().join("words.json");
        let store = DocStore::<Words>::open(&path, MetaWrites::Allowed);
        store.change(add("one")).unwrap();
        let before = fs::read(&path).unwrap();
        let long = "x".repeat(80);
        let Err(Refused::Io(error)) = store.change(add(&long)) else {
            panic!("not refused");
        };
        assert_eq!(error.code(), StorageCode::TooLarge);
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(store.with(|words| words.0.clone()), ["one"]);
    }
}
