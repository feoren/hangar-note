//! The small picture of a note in the list (ADR 0080): the first image its text shows, cut to a
//! square and scaled down, kept in Hangar Note's data folder.
//!
//! - **An image is an untrusted file.** It is read like every image of a note (`images::read_in`:
//!   the exact address form, no links, its hash, at most 10 MiB and 50 megapixels) and decoded in
//!   safe Rust with a cap on the memory it may take. What cannot be read gives no picture.
//! - **The cache** holds one file a note, `<scope>~<id>~<hash>.png`, at most [`MAX_CACHED`] of
//!   them, the oldest going first. A note that is deleted, locked or moved away takes its file
//!   along, so does an image taken out of its note with the next look at the list. The start
//!   clears what belongs to no note, and switching pictures off clears all of it.
//! - **Nothing of a note that went away is written:** the writer looks at the note once more under
//!   the lock that every removal takes.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader, Limits};

use crate::access::{NotesRoot, RootKind};
use crate::fsio::{self, lock};
use crate::images::{ImageKind, ImageName};
use crate::notes;

/// The folder of the cache, in the app data folder.
pub const THUMBS_DIR: &str = "thumbnails";
/// The side of a thumbnail in pixels: 40 px of the list at more than twice the density.
pub const THUMB_SIDE: u32 = 96;
/// The most thumbnails kept. One takes at most about 37 KiB, so the folder stays near 20 MiB.
pub const MAX_CACHED: usize = 600;
/// The most memory the decoded picture of a source may take.
const MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024;
/// Larger than any thumbnail: a file over it is not one of ours.
const MAX_THUMB_BYTES: usize = 128 * 1024;

/// The first image `text` shows: the first link of the form `![…](assets/…)` outside a fenced
/// code block.
pub fn first_image(text: &str) -> Option<ImageName> {
    // Most notes have none.
    if !text.contains("](assets/") {
        return None;
    }
    let mut fence: Option<&str> = None;
    for line in text.lines() {
        let start = line.trim_start();
        let marker = ["```", "~~~"].into_iter().find(|m| start.starts_with(m));
        match (fence, marker) {
            (None, Some(marker)) => fence = Some(marker),
            (Some(open), Some(marker)) if open == marker => fence = None,
            (None, None) => {
                if let Some(name) = shown_in(line) {
                    return Some(name);
                }
            }
            _ => {}
        }
    }
    None
}

fn shown_in(line: &str) -> Option<ImageName> {
    line.match_indices("](assets/").find_map(|(at, _)| {
        let address = &line[at + 2..];
        let end = address.find(')')?;
        let name = ImageName::parse(&address[..end])?;
        // An image, not a plain link: "![" opens the text before the address.
        let open = line[..at].rfind(['[', ']'])?;
        let image = line[open..].starts_with('[') && line[..open].ends_with('!');
        image.then_some(name)
    })
}

/// The thumbnail of an image file's bytes as a PNG, `None` when it cannot be decoded within the
/// limits.
pub fn render(kind: ImageKind, bytes: &[u8]) -> Option<Vec<u8>> {
    let format = match kind {
        ImageKind::Png => ImageFormat::Png,
        ImageKind::Jpeg => ImageFormat::Jpeg,
        ImageKind::Gif => ImageFormat::Gif,
        ImageKind::Webp => ImageFormat::WebP,
    };
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    // Also for what a decoder asks for on its way, where it honours the limit.
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > MAX_DECODED_BYTES {
        return None;
    }
    // A photo says how it is to be turned, and the editor shows it so. Never asked of a WebP:
    // for it, image-webp allocates whatever length the file claims for its EXIF chunk, up to
    // 4 GiB, and an allocation that fails ends the process. The same goes for its color profile.
    let turned = match kind {
        ImageKind::Webp => Orientation::NoTransforms,
        _ => decoder.orientation().unwrap_or(Orientation::NoTransforms),
    };
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(turned);
    let side = picture.width().min(picture.height());
    let square = picture.crop_imm(
        (picture.width() - side) / 2,
        (picture.height() - side) / 2,
        side,
        side,
    );
    drop(picture);
    let small = DynamicImage::ImageRgba8(square.thumbnail(THUMB_SIDE, THUMB_SIDE).to_rgba8());
    let mut out = Cursor::new(Vec::new());
    small.write_to(&mut out, ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Where the thumbnails of `root`'s notes are cached.
/// A development root gets a folder of its own, like its earlier versions, so a test run never
/// clears the real app's thumbnails as notes it does not know.
pub fn thumbs_dir(root: &NotesRoot, data_dir: &Path) -> PathBuf {
    match root.kind {
        RootKind::Hangar => data_dir.join(THUMBS_DIR),
        RootKind::Development => {
            let digest = notes::content_version(notes::normalize_path(&root.path).as_bytes());
            data_dir.join(format!("{THUMBS_DIR}-dev-{}", &digest[..16]))
        }
    }
}

/// The cache of thumbnails.
#[derive(Debug)]
pub struct ThumbStore {
    dir: PathBuf,
    /// Held while a thumbnail is written and while one is removed.
    writes: Mutex<()>,
    /// Off while the person shows no pictures in the list.
    off: AtomicBool,
}

impl ThumbStore {
    /// `dir` is the folder of the cache ([`thumbs_dir`]); everything in it may be removed.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            writes: Mutex::default(),
            off: AtomicBool::new(false),
        }
    }

    fn path(&self, scope: &str, id: &str, image: &ImageName) -> PathBuf {
        self.dir.join(format!("{scope}~{id}~{}.png", image.hash()))
    }

    /// The kept thumbnail of the note's image.
    pub fn get(&self, scope: &str, id: &str, image: &ImageName) -> Option<Vec<u8>> {
        let path = self.path(scope, id, image);
        if !fsio::is_regular_dir(&self.dir) || !fsio::is_regular_file(&path) {
            return None;
        }
        let bytes = fsio::read_capped(&path, MAX_THUMB_BYTES).ok().flatten()?;
        (ImageKind::of(&bytes) == Some(ImageKind::Png)).then_some(bytes)
    }

    /// Keeps `png` as the thumbnail of the note, instead of any earlier one, if `still` says under
    /// the lock that the note still shows that image. A failed write only means drawing it again.
    pub fn put(
        &self,
        scope: &str,
        id: &str,
        image: &ImageName,
        png: &[u8],
        still: impl FnOnce() -> bool,
    ) -> bool {
        let _writing = lock(&self.writes);
        if !still() {
            return false;
        }
        if self.off.load(Ordering::Relaxed) {
            return true;
        }
        // An older one that stays goes with the next list.
        let _ = self.remove_matching(|of_scope, of_id, _| of_scope == scope && of_id == id);
        let written = fsio::create_private_dir(&self.dir)
            .and_then(|()| fsio::write_atomic(&self.path(scope, id, image), png));
        if let Err(error) = written {
            eprintln!(
                "hangar-note: thumbnail not kept: {}",
                fsio::log_cause(&error)
            );
        }
        self.trim(MAX_CACHED);
        true
    }

    /// The note is deleted, locked or moved away. An error means a thumbnail may still be there.
    pub fn remove(&self, scope: &str, id: &str) -> io::Result<()> {
        let _writing = lock(&self.writes);
        self.remove_matching(|of_scope, of_id, _| of_scope == scope && of_id == id)
    }

    /// Keeps of `scope` only the thumbnails of the images its notes show: `shown` names the image
    /// hash of each note that has one.
    pub fn retain(&self, scope: &str, shown: &HashMap<&str, String>) {
        let _writing = lock(&self.writes);
        // What stays is tried again with the next list.
        let _ = self.remove_matching(|of_scope, of_id, hash| {
            of_scope == scope && shown.get(of_id).is_none_or(|kept| kept != hash)
        });
    }

    /// Switched off: nothing is kept, and what was kept goes.
    pub fn set_enabled(&self, enabled: bool) {
        let _writing = lock(&self.writes);
        self.off.store(!enabled, Ordering::Relaxed);
        if !enabled {
            self.remove_all_but(&HashSet::new());
        }
    }

    /// Removes every file that is not the thumbnail of a listed note, also what a crash left half
    /// written. `listed` answers the scope and ID of every note, `None` when it cannot tell; it is
    /// asked under the lock, so no thumbnail is written meanwhile.
    pub fn sweep(&self, listed: impl FnOnce() -> Option<HashSet<(String, String)>>) {
        let _writing = lock(&self.writes);
        if let Some(listed) = listed() {
            self.remove_all_but(&listed);
        }
    }

    fn remove_all_but(&self, listed: &HashSet<(String, String)>) {
        for entry in self.files().unwrap_or_default() {
            let name = entry.file_name();
            let known = name
                .to_str()
                .and_then(parts)
                .is_some_and(|(scope, id, _)| listed.contains(&(scope.to_owned(), id.to_owned())));
            if !known {
                // Tried again with the next start.
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    /// The files of the cache: every regular file in it.
    fn files(&self) -> io::Result<Vec<fs::DirEntry>> {
        // A link in place of the folder is never followed.
        if !fsio::is_regular_dir(&self.dir) {
            return Ok(Vec::new());
        }
        let mut files = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                files.push(entry);
            }
        }
        Ok(files)
    }

    fn remove_matching(&self, gone: impl Fn(&str, &str, &str) -> bool) -> io::Result<()> {
        let mut failed = None;
        for entry in self.files()? {
            let name = entry.file_name();
            let Some((scope, id, hash)) = name.to_str().and_then(parts) else {
                continue;
            };
            if gone(scope, id, hash) {
                match fs::remove_file(entry.path()) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => failed = Some(error),
                    _ => {}
                }
            }
        }
        failed.map_or(Ok(()), Err)
    }

    fn trim(&self, keep: usize) {
        let files = self.files().unwrap_or_default();
        if files.len() <= keep {
            return;
        }
        let mut aged: Vec<_> = files
            .into_iter()
            .map(|entry| {
                let changed = entry.metadata().and_then(|meta| meta.modified()).ok();
                (changed, entry.path())
            })
            .collect();
        aged.sort();
        let over = aged.len() - keep;
        for (_, path) in aged.into_iter().take(over) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Scope, note ID and image hash of a cache file's name.
fn parts(name: &str) -> Option<(&str, &str, &str)> {
    let (scope, rest) = name.strip_suffix(".png")?.split_once('~')?;
    let (id, hash) = rest.split_once('~')?;
    Some((scope, id, hash))
}

#[cfg(test)]
pub(crate) mod tests;
