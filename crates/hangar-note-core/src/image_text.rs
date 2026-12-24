//! The text recognized in the images of private notes (ADR 0051), so a search finds a note by it.
//!
//! - **One entry per image content**, keyed by the SHA-256 that names the image, in
//!   `image-text.json` in Hangar Note's data folder: a cache, never a part of the notes. An
//!   unreadable file is simply written anew.
//! - **Bounded:** at most [`MAX_TEXT_BYTES`] per image and [`MAX_CACHE_BYTES`] of text in all;
//!   an image that no scope holds any more loses its entry ([`ImageTextStore::retain`]).
//! - **One engine:** texts read with other languages are dropped, so they are read again.
//! - **Lives as long as the image file:** entries of images that are gone are dropped, also on a
//!   computer that can read none.
//! - **Scope first:** a text is handed out only for a scope that holds the image ([`text_of`]).
//! - **Marked before it is read:** an image whose reader fails or crashes is given up at once;
//!   one that never came back (the app ended, the time ran out) is read [`MAX_TRIES`] times in
//!   all, so it is not read again at every start. A file that cannot be read is no failure.
//! - **Written** by read, modify, write under its lock, as Hangar Note's other data; the memory
//!   the searches read is locked only to swap in the result.
//! - Recognizing itself is the system's, in a process of its own (`ocr_child`); nothing here or
//!   there logs a recognized word.

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::fsio::{lock, lock_path_beside, read_capped, take_lock, write_atomic};
use crate::images::{self, ImageError, ImageName};
use crate::meta::META_LOCK_WAIT;
use crate::naming::without_invisible;
use crate::notes::{NoteFolder, NotesStore};

pub const IMAGE_TEXT_FILE: &str = "image-text.json";
/// The longest text kept of one image.
pub const MAX_TEXT_BYTES: usize = 20_000;
/// The most text kept of all images together; further images are not stored.
pub const MAX_CACHE_BYTES: usize = 8 * 1024 * 1024;
/// The file may be larger than its texts (keys, escapes).
const MAX_FILE_BYTES: usize = 4 * MAX_CACHE_BYTES;
const VERSION: u32 = 1;
/// How often an image is read that never came back with a result: once more after the first time,
/// as the app may just have been quit.
pub const MAX_TRIES: u8 = 2;

#[derive(Debug, Default, Serialize, Deserialize)]
struct CacheFile {
    version: u32,
    /// The languages the texts were read with.
    #[serde(default)]
    engine: String,
    #[serde(default)]
    images: BTreeMap<String, String>,
    /// Images being read, or given up: how often each was tried without a result.
    #[serde(default)]
    tries: BTreeMap<String, u8>,
}

impl CacheFile {
    /// Empty without a file or with a broken one. A read that fails is an error: nothing may be
    /// written over texts that could not be read.
    fn read(path: &Path) -> io::Result<Self> {
        let bytes = match read_capped(path, MAX_FILE_BYTES) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        Ok(bytes
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|file| file.version == VERSION)
            .unwrap_or_default())
    }

    fn bytes(&self) -> usize {
        self.images.values().map(String::len).sum()
    }
}

/// The cache, with a copy in memory for the searches.
#[derive(Debug)]
pub struct ImageTextStore {
    path: PathBuf,
    cache: Mutex<CacheFile>,
    /// One change at a time; `cache` stays free for the searches while it is written.
    writing: Mutex<()>,
}

/// Characters of scripts written without spaces between words (Chinese, Japanese).
fn unspaced(c: char) -> bool {
    matches!(u32::from(c),
        0x3000..=0x30ff | 0x31f0..=0x31ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff
        | 0xf900..=0xfaff | 0xff00..=0xff9f | 0x2_0000..=0x3_ffff)
}

/// The engine puts a space between any two Chinese or Japanese characters; this takes it out.
fn join_unspaced(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == ' '
            && out.chars().next_back().is_some_and(unspaced)
            && chars.peek().copied().is_some_and(unspaced)
        {
            continue;
        }
        out.push(c);
    }
    out
}

/// Recognized text as it is kept and handed out: no blank lines, no invisible or control
/// characters (an image is someone else's content), cut to [`MAX_TEXT_BYTES`] at a character.
pub fn tidy(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let spaced = line.replace('\t', " ");
        let plain: String = without_invisible(&spaced)
            .chars()
            .filter(|c| !c.is_control())
            .collect();
        let line = join_unspaced(plain.trim());
        if line.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&line);
        if out.len() > MAX_TEXT_BYTES {
            break;
        }
    }
    let mut end = out.len().min(MAX_TEXT_BYTES);
    while !out.is_char_boundary(end) {
        end -= 1;
    }
    out.truncate(end);
    out
}

impl ImageTextStore {
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(IMAGE_TEXT_FILE);
        let cache = Mutex::new(CacheFile::read(&path).unwrap_or_default());
        Self {
            path,
            cache,
            writing: Mutex::default(),
        }
    }

    /// The text of the image with this hash; empty when it holds none, `None` when unknown.
    pub fn get(&self, hash: &str) -> Option<String> {
        lock(&self.cache).images.get(hash).cloned()
    }

    /// Whether the image needs no more reading: its text is kept, or it was given up.
    pub fn done_with(&self, hash: &str) -> bool {
        let cache = lock(&self.cache);
        cache.images.contains_key(hash)
            || cache
                .tries
                .get(hash)
                .is_some_and(|tries| *tries >= MAX_TRIES)
    }

    /// Looks at the text of the image with this hash without copying it.
    pub fn with<T>(&self, hash: &str, look: impl FnOnce(&str) -> T) -> Option<T> {
        lock(&self.cache).images.get(hash).map(|text| look(text))
    }

    fn change<T>(&self, change: impl FnOnce(&mut CacheFile) -> (bool, T)) -> io::Result<T> {
        let _writing = lock(&self.writing);
        let _file_lock = take_lock(
            &lock_path_beside(&self.path),
            META_LOCK_WAIT,
            Duration::from_millis(5),
        )?;
        let mut file = CacheFile::read(&self.path)?;
        file.version = VERSION;
        let (changed, answer) = change(&mut file);
        if changed {
            let bytes = serde_json::to_vec(&file).map_err(io::Error::other)?;
            write_atomic(&self.path, &bytes)?;
        }
        *lock(&self.cache) = file;
        Ok(answer)
    }

    /// Keeps `text` for the image; `false` when the cache is full and it was not kept.
    pub fn put(&self, hash: &str, text: &str) -> io::Result<bool> {
        let text = tidy(text);
        self.change(|file| {
            let marked = file.tries.remove(hash).is_some();
            if file.bytes().saturating_add(text.len()) > MAX_CACHE_BYTES {
                return (marked, false);
            }
            file.images.insert(hash.to_owned(), text);
            (true, true)
        })
    }

    /// Marks the image as being read, before it is.
    pub fn begin(&self, hash: &str) -> io::Result<()> {
        self.change(|file| {
            let tries = file.tries.entry(hash.to_owned()).or_default();
            *tries = tries.saturating_add(1);
            (true, ())
        })
    }

    /// Reading this image failed: it is not read again by itself.
    pub fn give_up(&self, hash: &str) -> io::Result<()> {
        self.change(|file| {
            file.tries.insert(hash.to_owned(), MAX_TRIES);
            (true, ())
        })
    }

    /// Nothing could be read at all just now: the mark of this try goes.
    pub fn unmark(&self, hash: &str) -> io::Result<()> {
        self.change(|file| (file.tries.remove(hash).is_some(), ()))
    }

    /// Forgets the images not in `there`; whether a text went.
    pub fn retain(&self, there: &HashSet<String>) -> io::Result<bool> {
        {
            let cache = lock(&self.cache);
            if cache
                .images
                .keys()
                .chain(cache.tries.keys())
                .all(|hash| there.contains(hash))
            {
                return Ok(false);
            }
        }
        self.change(|file| {
            let (texts, tries) = (file.images.len(), file.tries.len());
            file.images.retain(|hash, _| there.contains(hash));
            file.tries.retain(|hash, _| there.contains(hash));
            let freed = file.images.len() != texts;
            (freed || file.tries.len() != tries, freed)
        })
    }

    /// Says which languages read from now on; texts of others are forgotten. Whether they were.
    pub fn set_engine(&self, engine: &str) -> io::Result<bool> {
        if lock(&self.cache).engine == engine {
            return Ok(false);
        }
        self.change(|file| {
            if file.engine == engine {
                return (false, false);
            }
            engine.clone_into(&mut file.engine);
            file.images.clear();
            file.tries.clear();
            (true, true)
        })
    }
}

/// Why the reader gave no text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// This image could not be read: it fails or breaks the reader.
    Image,
    /// Nothing can be read now.
    NotNow,
    /// The reader did not come back in time.
    NoAnswer,
}

/// One round over the images of the private notes: entries of images that are gone are dropped,
/// then, with a language to read in (`engine`), every image without a text is read, one after the
/// other with `pause` in between. `full` stays set from a round that found no more room until an
/// image with a text is gone.
pub fn pass(
    notes: &NotesStore,
    cache: &ImageTextStore,
    engine: Option<&str>,
    full: &mut bool,
    mut recognize: impl FnMut(&[u8]) -> Result<String, Unread>,
    mut pause: impl FnMut(),
) -> io::Result<()> {
    // An incomplete listing: nothing is taken for gone.
    let Some(stored) = images::stored(notes) else {
        return Ok(());
    };
    let there = stored
        .iter()
        .map(|(_, name)| name.hash().to_owned())
        .collect();
    if cache.retain(&there)? {
        *full = false;
    }
    let Some(engine) = engine else {
        return Ok(());
    };
    if cache.set_engine(engine)? {
        *full = false;
    }
    if *full {
        return Ok(());
    }
    // The same image in two scopes is one image: a second try waits for the next round.
    let mut tried = HashSet::new();
    for (scope, name) in &stored {
        let hash = name.hash();
        if tried.contains(hash) || cache.done_with(hash) {
            continue;
        }
        // Locked, half synced or a broken copy of the same name: tried again next round.
        let Ok(bytes) = images::read_in(scope, name) else {
            continue;
        };
        tried.insert(hash);
        cache.begin(hash)?;
        match recognize(&bytes) {
            Ok(text) => {
                if !cache.put(hash, &text)? {
                    *full = true;
                    return Ok(());
                }
            }
            Err(Unread::Image) => cache.give_up(hash)?,
            // The mark stays: one more try, then it counts as given up.
            Err(Unread::NoAnswer) => {}
            Err(Unread::NotNow) => return cache.unmark(hash),
        }
        pause();
    }
    Ok(())
}

/// The text of the image a note of `folder` names, for the person's click: the image must be
/// readable in that scope before a kept text is handed out, else `recognize` reads it now.
pub fn text_of<E>(
    notes: &NotesStore,
    cache: &ImageTextStore,
    folder: &NoteFolder,
    name: &ImageName,
    recognize: impl FnOnce(&[u8]) -> Result<String, E>,
) -> Result<Result<String, E>, ImageError> {
    let bytes = images::read_bytes(notes, folder, name)?;
    if let Some(text) = cache.get(name.hash()) {
        return Ok(Ok(text));
    }
    Ok(recognize(&bytes).map(|text| {
        let text = tidy(&text);
        if let Err(error) = cache.put(name.hash(), &text) {
            eprintln!("hangar-note: text of an image not kept: {error}");
        }
        text
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use data_encoding::BASE64;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    #[test]
    fn texts_are_kept_tidied_bounded_and_forgotten_with_their_image() {
        let dir = TempDir::new("image-text");
        let store = ImageTextStore::open(dir.path());
        store.set_engine("en-US").unwrap();
        store.put("a", "  Invoice 42 \n\n Total  ").unwrap();
        store.put("b", "").unwrap();
        assert_eq!(store.get("a").unwrap(), "Invoice 42\nTotal");
        assert!(store.done_with("a") && store.done_with("b") && !store.done_with("c"));
        let again = ImageTextStore::open(dir.path());
        assert_eq!(again.get("b").as_deref(), Some(""));
        again.retain(&HashSet::from(["b".to_owned()])).unwrap();
        assert_eq!(ImageTextStore::open(dir.path()).get("a"), None);
        again.set_engine("de-DE").unwrap();
        assert_eq!(again.get("b"), None);
        assert!(tidy(&"ä".repeat(MAX_TEXT_BYTES)).len() <= MAX_TEXT_BYTES);
    }

    #[test]
    fn a_full_cache_takes_no_more_and_a_broken_file_starts_anew() {
        let dir = TempDir::new("image-text-full");
        std::fs::write(dir.path().join(IMAGE_TEXT_FILE), "{ broken").unwrap();
        let store = ImageTextStore::open(dir.path());
        let large = "x".repeat(MAX_TEXT_BYTES);
        let room = MAX_CACHE_BYTES / MAX_TEXT_BYTES;
        store
            .change(|file| {
                for n in 0..room {
                    file.images.insert(n.to_string(), large.clone());
                }
                (true, ())
            })
            .unwrap();
        assert!(!store.put("one-more", &large).unwrap());
        assert_eq!(store.get("one-more"), None);
    }

    #[test]
    fn hidden_characters_and_spaces_between_chinese_characters_go() {
        assert_eq!(tidy("a\u{202e}b\u{200b}c\u{7}\td"), "abc d");
        assert_eq!(
            tidy("\u{4e2d} \u{6587} text \u{3067} \u{3059}\u{3002}"),
            "\u{4e2d}\u{6587} text \u{3067}\u{3059}\u{3002}"
        );
        assert_eq!(tidy("\u{d55c} \u{ae00}"), "\u{d55c} \u{ae00}");
    }

    /// Notes with one image in the general scope.
    fn notes_with_image() -> (TempDir, NotesStore, ImageName) {
        let dir = TempDir::new("image-text-notes");
        let notes = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
        notes.create_note(&NoteFolder::general(), "n").unwrap();
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(4u32.to_be_bytes());
        png.extend(4u32.to_be_bytes());
        png.extend([8, 0, 0, 0, 0]);
        let address = images::add(&notes, &NoteFolder::general(), &BASE64.encode(&png)).unwrap();
        (dir, notes, ImageName::parse(&address).unwrap())
    }

    fn round(
        notes: &NotesStore,
        cache: &ImageTextStore,
        full: &mut bool,
        answer: Result<&str, Unread>,
    ) -> usize {
        let mut read = 0;
        let recognize = |_: &[u8]| {
            read += 1;
            answer.map(str::to_owned)
        };
        pass(notes, cache, Some("en-US"), full, recognize, || {}).unwrap();
        read
    }

    #[test]
    fn a_kept_text_is_handed_out_only_to_a_scope_that_holds_the_image() {
        let (dir, notes, name) = notes_with_image();
        let cache = ImageTextStore::open(dir.path());
        cache.put(name.hash(), "kept").unwrap();
        let never = |_: &[u8]| -> Result<String, ()> { unreachable!() };
        let own = text_of(&notes, &cache, &NoteFolder::general(), &name, never);
        assert_eq!(own.unwrap(), Ok("kept".to_owned()));
        let path = if cfg!(windows) {
            r"C:\Test\B"
        } else {
            "/test/b"
        };
        let other = NoteFolder::at(path);
        notes.create_note(&other, "n").unwrap();
        let never = |_: &[u8]| -> Result<String, ()> { unreachable!() };
        assert!(text_of(&notes, &cache, &other, &name, never).is_err());
    }

    #[test]
    fn only_a_failed_reading_is_remembered_and_an_unreadable_file_is_tried_again() {
        let (dir, notes, name) = notes_with_image();
        let cache = ImageTextStore::open(dir.path());
        let file = notes.root().join("general").join(name.address());
        let bytes = std::fs::read(&file).unwrap();
        let mut full = false;
        std::fs::write(&file, b"half synced").unwrap();
        assert_eq!(round(&notes, &cache, &mut full, Ok("x")), 0);
        std::fs::write(&file, &bytes).unwrap();
        assert_eq!(round(&notes, &cache, &mut full, Err(Unread::NotNow)), 1);
        assert_eq!(round(&notes, &cache, &mut full, Err(Unread::Image)), 1);
        let again = ImageTextStore::open(dir.path());
        assert_eq!(round(&notes, &again, &mut full, Ok("x")), 0);
    }

    /// The app can die while an image is read: the mark written before counts.
    #[test]
    fn an_image_that_never_came_back_is_given_up_after_two_tries() {
        let (dir, notes, name) = notes_with_image();
        let cache = ImageTextStore::open(dir.path());
        cache.set_engine("en-US").unwrap();
        let mut full = false;
        cache.begin(name.hash()).unwrap();
        cache.begin(name.hash()).unwrap();
        assert_eq!(
            round(
                &notes,
                &ImageTextStore::open(dir.path()),
                &mut full,
                Ok("x")
            ),
            0
        );
    }

    /// Standby can run out the reader's time: the image gets its second try.
    #[test]
    fn a_reader_that_did_not_come_back_in_time_gets_a_second_try() {
        let (dir, notes, name) = notes_with_image();
        let cache = ImageTextStore::open(dir.path());
        let mut full = false;
        assert_eq!(round(&notes, &cache, &mut full, Err(Unread::NoAnswer)), 1);
        assert!(!cache.done_with(name.hash()));
        assert_eq!(round(&notes, &cache, &mut full, Err(Unread::NoAnswer)), 1);
        assert!(cache.done_with(name.hash()));
        assert_eq!(round(&notes, &cache, &mut full, Ok("x")), 0);
    }

    #[test]
    fn an_image_in_two_scopes_is_tried_once_a_round() {
        let (dir, notes, name) = notes_with_image();
        let other = NoteFolder::at(if cfg!(windows) {
            r"C:\Test\B"
        } else {
            "/test/b"
        });
        notes.create_note(&other, "n").unwrap();
        let bytes = images::read_bytes(&notes, &NoteFolder::general(), &name).unwrap();
        images::add(&notes, &other, &BASE64.encode(&bytes)).unwrap();
        let cache = ImageTextStore::open(dir.path());
        let mut full = false;
        assert_eq!(round(&notes, &cache, &mut full, Err(Unread::NoAnswer)), 1);
        assert!(!cache.done_with(name.hash()));
        assert_eq!(round(&notes, &cache, &mut full, Err(Unread::NoAnswer)), 1);
        assert!(cache.done_with(name.hash()));
    }

    /// Another program holding the file for a moment must not cost the texts.
    #[cfg(windows)]
    #[test]
    fn a_cache_that_cannot_be_read_is_not_written_over() {
        let dir = TempDir::new("image-text-locked");
        let store = ImageTextStore::open(dir.path());
        store.put("a", "kept").unwrap();
        let file = std::fs::File::open(dir.path().join(IMAGE_TEXT_FILE)).unwrap();
        file.lock().unwrap();
        assert!(store.put("b", "new").is_err());
        drop(file);
        assert_eq!(
            ImageTextStore::open(dir.path()).get("a").as_deref(),
            Some("kept")
        );
    }

    #[test]
    fn a_full_cache_pauses_until_an_image_is_gone_and_gone_ones_leave_without_a_language() {
        let (dir, notes, name) = notes_with_image();
        let cache = ImageTextStore::open(dir.path());
        cache.set_engine("en-US").unwrap();
        let mut full = true;
        assert_eq!(round(&notes, &cache, &mut full, Ok("x")), 0);
        cache.put("gone", "text").unwrap();
        pass(&notes, &cache, None, &mut full, |_| unreachable!(), || {}).unwrap();
        assert_eq!(cache.get("gone"), None);
        assert!(!full);
        assert_eq!(round(&notes, &cache, &mut full, Ok("x")), 1);
        assert_eq!(cache.get(name.hash()).as_deref(), Some("x"));
    }
}
