//! Images pasted into private notes (ADR 0038): one file per image in `<scope>/assets/`, named by
//! the SHA-256 of its bytes, which a note links as `![](assets/<sha256>.<ext>)`. The note stays
//! plain Markdown and its index knows nothing of images.
//!
//! - **What counts as an image** is decided by its first bytes ([`ImageKind::of`]), never by a name
//!   or a claimed type: PNG, JPEG, GIF and WebP, at most [`MAX_IMAGE_BYTES`]. No SVG, which can
//!   carry scripts. Its size in pixels is read from its header and limited ([`check_size`]), since a
//!   tiny file can need gigabytes to draw. Nothing is decoded here: an image may still be damaged.
//! - **Only the exact form** `assets/<64 lowercase hex>.<png|jpg|gif|webp>` ([`ImageName`]) ever
//!   becomes a path, so no text of a note reaches another file.
//! - **An image is its hash:** only bytes that hash to the name are ever handed out or exported,
//!   wherever the file came from.
//! - **Links are not followed:** `assets` must be a plain folder and an image a plain file, as
//!   everywhere in the shared notes folder (`notes.rs`). The folder is looked at before it is used,
//!   so a local program with the person's own rights could still swap it in between; a read then
//!   gives nothing but the named image, a write puts one image elsewhere (ADR 0038).
//! - **Writing** needs the writable store, holds the scope lock and is atomic. Nothing here ever
//!   deletes an image: a note in the trash, an earlier version or Hangar may still name it.
//! - **A hash is no text of the person:** searches and excerpts read a note [`without_images`].

use std::borrow::Cow;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::ops::{Range, RangeInclusive};
use std::path::{Path, PathBuf};

use data_encoding::BASE64;
use serde::{Serialize, Serializer};

use crate::attachments;
use crate::fsio::{
    create_private_dir, is_regular_dir, is_regular_file, read_capped, write_atomic,
    write_atomic_new,
};
use crate::notes::{content_version, NoteFolder, NotesError, NotesStore};

/// The folder of a scope's images, beside its notes.
pub const IMAGES_DIR: &str = "assets";
/// The largest image a note takes, in bytes of the file.
pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
/// The longest side of an image in pixels.
pub const MAX_IMAGE_SIDE: u32 = 16_384;
/// The most pixels of an image; drawn, each takes four bytes.
pub const MAX_IMAGE_PIXELS: u64 = 50_000_000;
/// Hex digits of a SHA-256.
const HASH_CHARS: usize = 64;

pub const IMAGE_TYPE_CODE: &str = "image-type";
pub const IMAGE_TOO_LARGE_CODE: &str = "image-too-large";
pub const IMAGE_MISSING_CODE: &str = "image-missing";

#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    /// Not base64, none of the formats of [`ImageKind`], without a readable size in pixels, or a
    /// file that is not what its name says.
    #[error("Not a PNG, JPEG, GIF or WebP image")]
    Type,
    #[error("Image too large: at most {MAX_IMAGE_BYTES} bytes and {MAX_IMAGE_PIXELS} pixels")]
    TooLarge,
    /// No such image, or an address that is none of an image.
    #[error("Image not found")]
    Missing,
    /// The scope or its files: read only, an invalid folder, a failed write.
    #[error(transparent)]
    Notes(#[from] NotesError),
}

impl ImageError {
    /// The fixed code the window gets (security review B4).
    pub fn code(&self) -> &'static str {
        match self {
            Self::Type => IMAGE_TYPE_CODE,
            Self::TooLarge => IMAGE_TOO_LARGE_CODE,
            Self::Missing => IMAGE_MISSING_CODE,
            Self::Notes(error) => error.code(),
        }
    }
}

impl Serialize for ImageError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// The image formats a note takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageKind {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageKind {
    pub const ALL: [ImageKind; 4] = [Self::Png, Self::Jpeg, Self::Gif, Self::Webp];

    /// The format of a file by its first bytes.
    pub fn of(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(b"\xff\xd8\xff") {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(Self::Gif)
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            Some(Self::Webp)
        } else {
            None
        }
    }

    /// The one file extension of the format.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::Webp => "webp",
        }
    }

    pub const fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }
}

fn bytes_at<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn be16(bytes: &[u8], at: usize) -> Option<u32> {
    bytes_at(bytes, at).map(|b| u32::from(u16::from_be_bytes(b)))
}

fn le16(bytes: &[u8], at: usize) -> Option<u32> {
    bytes_at(bytes, at).map(|b| u32::from(u16::from_le_bytes(b)))
}

/// Width and height of an image from its header, `None` where they are missing, unreadable or zero.
/// Every read is checked against the length and every loop moves forward, so damaged bytes only
/// ever give `None`.
fn dimensions(kind: ImageKind, bytes: &[u8]) -> Option<(u32, u32)> {
    let (width, height) = match kind {
        ImageKind::Png => png_size(bytes),
        ImageKind::Jpeg => jpeg_size(bytes),
        ImageKind::Gif => gif_size(bytes),
        ImageKind::Webp => webp_size(bytes),
    }?;
    (width > 0 && height > 0).then_some((width, height))
}

/// IHDR is always the first chunk and 13 bytes long.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(8..16)? != b"\0\0\0\rIHDR" {
        return None;
    }
    Some((
        u32::from_be_bytes(bytes_at(bytes, 16)?),
        u32::from_be_bytes(bytes_at(bytes, 20)?),
    ))
}

/// The first frame header (SOF), found from segment to segment, so the preview image inside an EXIF
/// segment is never taken for it.
fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        // A marker may be padded with any number of 0xff.
        while *bytes.get(at)? == 0xff {
            at += 1;
        }
        let marker = bytes[at];
        at += 1;
        match marker {
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                return Some((be16(bytes, at + 5)?, be16(bytes, at + 3)?));
            }
            // Markers without a length.
            0x01 | 0xd0..=0xd7 => {}
            // No marker, a second start, the end, or image data before any size.
            0x00 | 0xd8..=0xda => return None,
            _ => {
                let length = be16(bytes, at)?;
                if length < 2 {
                    return None;
                }
                at += length as usize;
            }
        }
    }
}

/// The logical screen, enlarged to every frame that reaches beyond it. At least one frame must be
/// there; what follows a cut or damaged block is not looked at, as nothing can draw it either.
fn gif_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let color_table = |flags: u8| {
        if flags & 0x80 == 0 {
            0
        } else {
            3usize << ((flags & 7) + 1)
        }
    };
    let (mut width, mut height) = (le16(bytes, 6)?, le16(bytes, 8)?);
    if width == 0 || height == 0 {
        return None;
    }
    let mut at = 13 + color_table(*bytes.get(10)?);
    let mut frames = 0usize;
    loop {
        let blocks = match bytes.get(at) {
            // Extension: its label, then data blocks.
            Some(0x21) => at + 2,
            // Image descriptor, its color table, the code size, then data blocks.
            Some(0x2c) => {
                let field = |offset| le16(bytes, at + offset);
                let (Some(left), Some(top), Some(w), Some(h), Some(flags)) =
                    (field(1), field(3), field(5), field(7), bytes.get(at + 9))
                else {
                    break;
                };
                if w == 0 || h == 0 {
                    return None;
                }
                width = width.max(left + w);
                height = height.max(top + h);
                frames += 1;
                at + 10 + color_table(*flags) + 1
            }
            _ => break,
        };
        at = blocks;
        // Data blocks: a length byte each, zero ends them.
        while let Some(length) = bytes.get(at) {
            at += 1 + usize::from(*length);
            if *length == 0 {
                break;
            }
        }
    }
    (frames > 0).then_some((width, height))
}

/// The first chunk says it: VP8X the canvas of an extended file, else the image itself, lossy (VP8)
/// or lossless (VP8L).
fn webp_size(bytes: &[u8]) -> Option<(u32, u32)> {
    match bytes.get(12..16)? {
        b"VP8X" => {
            let side = |at| {
                let [a, b, c] = bytes_at(bytes, at)?;
                Some(u32::from_le_bytes([a, b, c, 0]) + 1)
            };
            Some((side(24)?, side(27)?))
        }
        b"VP8L" => {
            if *bytes.get(20)? != 0x2f {
                return None;
            }
            let bits = u32::from_le_bytes(bytes_at(bytes, 21)?);
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        b"VP8 " => {
            // Bit 0 of the frame tag is clear for a key frame, the only one that names a size.
            if bytes.get(20)? & 1 != 0 || bytes.get(23..26)? != b"\x9d\x01\x2a" {
                return None;
            }
            // The upper two bits are a scaling hint.
            Some((le16(bytes, 26)? & 0x3fff, le16(bytes, 28)? & 0x3fff))
        }
        _ => None,
    }
}

/// Refuses an image whose size in pixels is unknown or above the limits.
pub fn check_size(kind: ImageKind, bytes: &[u8]) -> Result<(), ImageError> {
    let (width, height) = dimensions(kind, bytes).ok_or(ImageError::Type)?;
    if width.max(height) > MAX_IMAGE_SIDE || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS
    {
        return Err(ImageError::TooLarge);
    }
    Ok(())
}

fn is_hash_digit(b: u8) -> bool {
    matches!(b, b'0'..=b'9' | b'a'..=b'f')
}

/// The checked name of an image. Only [`ImageName::parse`] and [`ImageName::of`] make one, so a
/// path built from it names a file directly in the images folder.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ImageName {
    hash: String,
    kind: ImageKind,
}

impl ImageName {
    /// The name of an image with these bytes.
    pub(crate) fn of(bytes: &[u8]) -> Option<Self> {
        Some(Self {
            kind: ImageKind::of(bytes)?,
            hash: content_version(bytes),
        })
    }

    /// Reads exactly `assets/<64 lowercase hex>.<ext>`; anything else is no image address.
    pub fn parse(address: &str) -> Option<Self> {
        let file = address.strip_prefix(IMAGES_DIR)?.strip_prefix('/')?;
        let (hash, extension) = file.split_once('.')?;
        let kind = ImageKind::ALL
            .into_iter()
            .find(|kind| kind.extension() == extension)?;
        let is_hash = hash.len() == HASH_CHARS && hash.bytes().all(is_hash_digit);
        is_hash.then(|| Self {
            hash: hash.to_owned(),
            kind,
        })
    }

    /// Whether this is the name of an image with these bytes: their format and their hash.
    fn names(&self, bytes: &[u8]) -> bool {
        Self::of(bytes).as_ref() == Some(self)
    }

    pub fn kind(&self) -> ImageKind {
        self.kind
    }

    /// The SHA-256 of its bytes, in lowercase hex.
    pub fn hash(&self) -> &str {
        &self.hash
    }

    fn file(&self) -> String {
        format!("{}.{}", self.hash, self.kind.extension())
    }

    /// The address a note links the image with, always with `/`.
    pub fn address(&self) -> String {
        format!("{IMAGES_DIR}/{}", self.file())
    }
}

/// An image as a window gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImageData {
    pub mime: &'static str,
    /// The file's bytes in standard base64 with padding.
    pub data: String,
}

/// The bytes of `data` (standard base64 with padding). The length is checked before anything is
/// decoded, so a flood of text costs no second buffer.
fn decode(data: &str) -> Result<Vec<u8>, ImageError> {
    if data.len() > BASE64.encode_len(MAX_IMAGE_BYTES) {
        return Err(ImageError::TooLarge);
    }
    let bytes = BASE64
        .decode(data.as_bytes())
        .map_err(|_| ImageError::Type)?;
    // The encoded length rounds up to the next three bytes.
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(ImageError::TooLarge);
    }
    Ok(bytes)
}

fn io_error(path: &Path, source: io::Error) -> ImageError {
    NotesError::Io {
        path: path.to_path_buf(),
        source,
    }
    .into()
}

/// Stores the image `data` (base64) in `folder` and returns the address a note links it with. An
/// identical image is not written again; a file under its name with other bytes (cut off by a
/// crash or a sync, or changed by hand) is replaced by the right one.
pub fn add(store: &NotesStore, folder: &NoteFolder, data: &str) -> Result<String, ImageError> {
    if !store.writable() {
        return Err(NotesError::ReadOnly.into());
    }
    let bytes = decode(data)?;
    let name = ImageName::of(&bytes).ok_or(ImageError::Type)?;
    check_size(name.kind(), &bytes)?;
    store.with_scope_locked(folder, |scope| {
        let dir = scope.join(IMAGES_DIR);
        create_images_dir(&dir)?;
        let path = dir.join(name.file());
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(&path, error)),
            Ok(_) if !is_regular_file(&path) => {
                return Err(NotesError::InvalidFolder("a link or folder, not an image").into());
            }
            Ok(_) => {
                // An unreadable file is no reason to stop: the write below says what is wrong.
                let same = read_capped(&path, MAX_IMAGE_BYTES)
                    .ok()
                    .flatten()
                    .is_some_and(|there| there == bytes);
                if same {
                    return Ok(());
                }
            }
        }
        write_atomic(&path, &bytes).map_err(|error| io_error(&path, error))
    })?;
    Ok(name.address())
}

/// Makes sure `dir` is a plain folder, creating it if nothing is there.
fn create_images_dir(dir: &Path) -> Result<(), ImageError> {
    if fs::symlink_metadata(dir).is_err() {
        create_private_dir(dir).map_err(|error| io_error(dir, error))?;
    }
    if is_regular_dir(dir) {
        Ok(())
    } else {
        Err(NotesError::InvalidFolder("the images folder is no plain folder").into())
    }
}

/// The image a note of `folder` links as `address`, only while its bytes still hash to its name (an
/// image edited in place, cut off or swapped is [`ImageError::Type`]). Reads only, so it works while the store is
/// read only, and takes no lock: an image is only ever replaced as a whole.
pub fn read(
    store: &NotesStore,
    folder: &NoteFolder,
    address: &str,
) -> Result<ImageData, ImageError> {
    let name = ImageName::parse(address).ok_or(ImageError::Missing)?;
    let bytes = read_bytes(store, folder, &name)?;
    Ok(ImageData {
        mime: name.kind().mime(),
        data: BASE64.encode(&bytes),
    })
}

/// The checked bytes of the image `name` of a note of `folder`, as [`read`] hands them out.
pub fn read_bytes(
    store: &NotesStore,
    folder: &NoteFolder,
    name: &ImageName,
) -> Result<Vec<u8>, ImageError> {
    let scope = store.scope_dir(folder)?.ok_or(ImageError::Missing)?;
    read_in(&scope, name)
}

/// The bytes of the image `name` in the scope folder `scope`, checked like every image read.
pub fn read_in(scope: &Path, name: &ImageName) -> Result<Vec<u8>, ImageError> {
    let dir = scope.join(IMAGES_DIR);
    let path = dir.join(name.file());
    if !is_regular_dir(&dir) || !is_regular_file(&path) {
        return Err(ImageError::Missing);
    }
    // Checks the opened file again, so a link put in its place after the look is refused as well.
    let bytes = match read_capped(&path, MAX_IMAGE_BYTES) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Err(ImageError::TooLarge),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidInput
            ) =>
        {
            return Err(ImageError::Missing);
        }
        Err(error) => return Err(io_error(&path, error)),
    };
    if !name.names(&bytes) {
        return Err(ImageError::Type);
    }
    check_size(name.kind(), &bytes)?;
    Ok(bytes)
}

/// The most image files looked at in one listing.
const MAX_LISTED: usize = 20_000;

/// Every image file of the private notes with its scope folder, for reading their text
/// (ADR 0051). `None` when the listing is not complete: then nothing may be taken for gone.
pub fn stored(store: &NotesStore) -> Option<Vec<(PathBuf, ImageName)>> {
    let mut found = Vec::new();
    for scope in store.scope_dirs().ok()? {
        let dir = scope.join(IMAGES_DIR);
        if !is_regular_dir(&dir) {
            continue;
        }
        for entry in fs::read_dir(&dir).ok()? {
            let file = entry.ok()?.file_name();
            let Some(name) = file
                .to_str()
                .and_then(|file| ImageName::parse(&format!("{IMAGES_DIR}/{file}")))
            else {
                continue;
            };
            if found.len() == MAX_LISTED {
                return None;
            }
            found.push((scope.clone(), name));
        }
    }
    Some(found)
}

/// Every image address in `text` with its place, in order: any mention of the exact form, also in a
/// reference definition or an HTML tag, but not one that is part of a longer path or word
/// (`other/assets/...`).
fn addresses(text: &str) -> impl Iterator<Item = (Range<usize>, ImageName)> + '_ {
    let in_word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-');
    let in_path = move |c: char| in_word(c) || matches!(c, '/' | '\\' | '.' | '%');
    text.match_indices(IMAGES_DIR)
        .filter(move |(start, _)| !text[..*start].chars().next_back().is_some_and(in_path))
        .filter_map(move |(start, _)| {
            let rest = &text[start..];
            ImageKind::ALL.into_iter().find_map(|kind| {
                let end = IMAGES_DIR.len() + 1 + HASH_CHARS + 1 + kind.extension().len();
                let name = ImageName::parse(rest.get(..end)?)?;
                let ends = !rest[end..].chars().next().is_some_and(in_word);
                ends.then_some((start..start + end, name))
            })
        })
}

/// The images `text` names, each once, in the order of the text.
pub fn named_in(text: &str) -> Vec<ImageName> {
    let mut seen = HashSet::new();
    let read = unescaped(text);
    addresses(text)
        .chain(addresses(&read))
        .map(|(_, name)| name)
        .filter(|name| seen.insert(name.clone()))
        .collect()
}

/// The characters of an address that Markdown also reads from an entity.
const ENTITIES: [(&str, char); 4] = [
    ("sol;", '/'),
    ("period;", '.'),
    ("lowbar;", '_'),
    ("percnt;", '%'),
];

/// `text` with numeric entities, the named ones an address can hide in and backslash escapes
/// resolved, as Markdown reads a link's address.
pub(crate) fn unescaped(text: &str) -> Cow<'_, str> {
    if !text.contains(['&', '\\']) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['&', '\\']) {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 1..];
        let (read, used) = if rest[at..].starts_with('\\') {
            match tail.chars().next() {
                Some(next) if next.is_ascii_punctuation() => (next, 2),
                _ => ('\\', 1),
            }
        } else {
            entity(tail).map_or(('&', 1), |(c, length)| (c, length + 1))
        };
        out.push(read);
        rest = &rest[at + used..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// The character and length of the entity `tail` starts with, after its `&`.
fn entity(tail: &str) -> Option<(char, usize)> {
    if let Some(number) = tail.strip_prefix('#') {
        let (digits, radix, skipped) = match number.strip_prefix(['x', 'X']) {
            Some(hex) => (hex, 16, 2),
            None => (number, 10, 1),
        };
        let end = digits.find(';').filter(|end| (1..=7).contains(end))?;
        let code = u32::from_str_radix(&digits[..end], radix).ok()?;
        return Some((char::from_u32(code)?, skipped + end + 1));
    }
    ENTITIES
        .iter()
        .find(|(name, _)| tail.starts_with(name))
        .map(|(name, c)| (*c, name.len()))
}

/// Where the image link `![alt](` that ends right before `address` starts, and its alternative text
/// (without brackets, as the window reads one). Looks back to `from` at most.
fn link_before(text: &str, from: usize, address: usize) -> Option<(usize, &str)> {
    let before = text[from..address].strip_suffix("](")?;
    let open = before.rfind(['[', ']', '\n'])?;
    let start = before[..open].strip_suffix('!')?.len();
    before[open..]
        .starts_with('[')
        .then(|| (from + start, &before[open + 1..]))
}

/// Where the link `[name](` to an attached file that ends right before `address` starts, and its
/// name. A `!` before it goes along. Looks back to `from` at most.
fn file_link_before(text: &str, from: usize, address: usize) -> Option<(usize, &str)> {
    let before = &text[from..address];
    let before = before
        .strip_suffix('<')
        .unwrap_or(before)
        .strip_suffix("](")?;
    let open = before.rfind(['[', ']', '\n'])?;
    if !before[open..].starts_with('[') {
        return None;
    }
    let start = before[..open]
        .strip_suffix('!')
        .map_or(open, |shorter| shorter.len());
    Some((from + start, &before[open + 1..]))
}

/// The widths an image can be given in its alternative text, in CSS pixels.
const IMAGE_WIDTHS: RangeInclusive<u32> = 40..=4000;

/// The alternative text without the width a person gave the image (`![Name|400](...)`): a whole
/// number in range without leading zeros at its very end, the bar escaped or not (a table needs
/// it). Everything else belongs to the name. The window has the same rule (`src/imageWidth.ts`).
fn shown_name(alt: &str) -> &str {
    let Some((name, width)) = alt.rsplit_once('|') else {
        return alt;
    };
    let plain = !width.starts_with('0') && width.bytes().all(|b| b.is_ascii_digit());
    if plain && width.parse().is_ok_and(|w| IMAGE_WIDTHS.contains(&w)) {
        name.strip_suffix('\\').unwrap_or(name)
    } else {
        alt
    }
}

/// `text` as a search and an excerpt read it: an image link is its name (its alternative text
/// without a width), any other image address is gone, so no hash is ever found or shown. Offsets
/// belong to the returned text: search and cut the same one. The copy is made in one buffer that
/// never grows, so a caller that wipes it leaves nothing behind.
pub fn without_images(text: &str) -> Cow<'_, str> {
    let mut shown: Option<String> = None;
    let mut from = 0;
    let mut images = addresses(text).map(|(place, _)| (place, true)).peekable();
    let mut files = attachments::addresses(text)
        .map(|(place, _)| (place, false))
        .peekable();
    // Both kinds of address in the order of the text.
    let places = std::iter::from_fn(move || match (images.peek(), files.peek()) {
        (Some((image, _)), Some((file, _))) if file.start < image.start => files.next(),
        (Some(_), _) => images.next(),
        (None, _) => files.next(),
    });
    for (place, image) in places {
        let out = shown.get_or_insert_with(|| String::with_capacity(text.len()));
        // The address of a file may stand in angle brackets.
        let angled =
            !image && text[..place.start].ends_with('<') && text[place.end..].starts_with(">)");
        let end = place.end + usize::from(angled);
        let link = text[end..]
            .starts_with(')')
            .then(|| {
                if image {
                    link_before(text, from, place.start)
                        .map(|(start, alt)| (start, shown_name(alt)))
                } else {
                    file_link_before(text, from, place.start)
                }
            })
            .flatten();
        match link {
            Some((start, name)) => {
                out.push_str(&text[from..start]);
                out.push_str(name);
                from = end + 1;
            }
            None => {
                out.push_str(&text[from..place.start]);
                from = place.end;
            }
        }
    }
    match shown {
        None => Cow::Borrowed(text),
        Some(mut out) => {
            out.push_str(&text[from..]);
            Cow::Owned(out)
        }
    }
}

/// [`without_images`] for the first bytes of a longer text, which may end within an image link: the
/// started link is its name as well.
pub fn without_images_cut(text: &str) -> String {
    let started = text.rfind("](").and_then(|at| {
        let address = at + 2;
        let rest = &text[address..];
        if starts_file_address(rest) {
            file_link_before(text, 0, address)
        } else {
            let (start, alt) = link_before(text, 0, address)?;
            starts_address(rest).then_some((start, shown_name(alt)))
        }
    });
    match started {
        Some((start, name)) => format!("{}{name}", without_images(&text[..start])),
        None => without_images(text).into_owned(),
    }
}

/// Whether `rest` is the beginning of the address of an attached file that the cut went through:
/// enough of it to tell, and no end of the link yet.
fn starts_file_address(rest: &str) -> bool {
    let folder = format!("{}/", attachments::FILES_DIR);
    let Some(file) = rest.strip_prefix(&folder) else {
        return !rest.is_empty() && folder.starts_with(rest);
    };
    !file.contains(|c: char| c == ')' || c.is_whitespace())
        && file.bytes().take(32).all(is_hash_digit)
}

/// Whether `rest` is the beginning of an image address (or a whole one).
fn starts_address(rest: &str) -> bool {
    let folder = format!("{IMAGES_DIR}/");
    let Some(file) = rest.strip_prefix(&folder) else {
        return folder.starts_with(rest);
    };
    let hash = file.bytes().take_while(|b| is_hash_digit(*b)).count();
    match &file[hash..] {
        "" => hash <= HASH_CHARS,
        end => {
            hash == HASH_CHARS
                && end.strip_prefix('.').is_some_and(|end| {
                    ImageKind::ALL
                        .iter()
                        .any(|kind| kind.extension().starts_with(end))
                })
        }
    }
}

/// What one export takes along at most.
struct ExportLimits {
    images: usize,
    bytes: usize,
}

const EXPORT_LIMITS: ExportLimits = ExportLimits {
    images: 500,
    bytes: 1024 * 1024 * 1024,
};

/// Copies the images `text` names from `folder` into `assets/` beside the exported file `target`,
/// so its links work there: at most 500 images and 1 GiB. A file that is already there is never
/// replaced; it counts as the image only if it has its bytes. A link found in place of that folder
/// is not followed. An image that cannot be copied never fails the export: returns how many are
/// missing beside the file.
pub fn copy_beside(store: &NotesStore, folder: &NoteFolder, text: &str, target: &Path) -> usize {
    copy_within(store, folder, text, target, &EXPORT_LIMITS)
}

fn copy_within(
    store: &NotesStore,
    folder: &NoteFolder,
    text: &str,
    target: &Path,
    limits: &ExportLimits,
) -> usize {
    let names = named_in(text);
    let Some(parent) = target.parent() else {
        return names.len();
    };
    let dir = parent.join(IMAGES_DIR);
    let mut room = limits.bytes;
    let there = names
        .iter()
        .take(limits.images)
        .filter(|name| copy_one(store, folder, name, &dir, &mut room))
        .count();
    names.len() - there
}

/// Whether the image lies in `dir` afterwards, taking its size off `room`. The folder is made only
/// once there is an image for it.
fn copy_one(
    store: &NotesStore,
    folder: &NoteFolder,
    name: &ImageName,
    dir: &Path,
    room: &mut usize,
) -> bool {
    // Nothing more is read once an image did not fit.
    if *room == 0 {
        return false;
    }
    let path = dir.join(name.file());
    let there = is_regular_dir(dir) && is_regular_file(&path);
    let bytes = if there {
        read_capped(&path, MAX_IMAGE_BYTES).ok().flatten()
    } else {
        read_bytes(store, folder, name).ok()
    };
    let Some(bytes) = bytes else {
        return false;
    };
    let Some(left) = room.checked_sub(bytes.len()) else {
        *room = 0;
        return false;
    };
    *room = left;
    if there {
        return name.names(&bytes);
    }
    create_images_dir(dir).is_ok() && write_atomic_new(&path, &bytes).is_ok()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::fsio::take_lock;
    use crate::notes::SCOPE_LOCK_FILE;
    use crate::test_support::{make_dir_link, make_file_link, TempDir};

    // Headers of images of 4 x 3 pixels, then a harmless marker instead of image data.
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x04\0\0\0\x03harmless marker";
    const JPEG: &[u8] =
        b"\xff\xd8\xff\xe0\0\x04ab\xff\xff\xc2\0\x0b\x08\0\x03\0\x04harmless marker";
    const GIF: &[u8] =
        b"GIF89a\x04\0\x03\0\0\0\0!\xf9\x01a\0,\0\0\0\0\x04\0\x03\0\0\x02\x06marker\0;";
    const WEBP: &[u8] = b"RIFF\x20\0\0\0WEBPVP8L\x14\0\0\0\x2f\x03\x80\0\0harmless marker";

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = PNG.to_vec();
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        bytes
    }

    fn vp8x(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"RIFF\x20\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
        bytes.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
        bytes.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
        bytes
    }

    /// Shared with the window's `withoutImages` (`src/noteImages.ts`), which compares a card's line
    /// with the file's line.
    #[test]
    fn reads_text_without_images_as_the_window_does() {
        #[derive(serde::Deserialize)]
        struct Case {
            name: String,
            text: String,
            shown: String,
        }
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../../src/withoutImages.cases.json")).unwrap();
        let filled = |text: &str| text.replace("{hash}", &"a3f0".repeat(16));
        for case in cases {
            let shown = without_images(&filled(&case.text)).into_owned();
            assert_eq!(shown, filled(&case.shown), "{}", case.name);
        }
    }

    struct Fixture {
        store: NotesStore,
        dir: TempDir,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let dir = TempDir::new(&format!("images-{name}"));
            let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
            Self { store, dir }
        }

        fn read_only(&self) -> NotesStore {
            NotesStore::new(self.store.root(), Arc::new(AtomicBool::new(false)))
        }

        fn scope(&self) -> PathBuf {
            self.store.root().join("general")
        }

        fn assets(&self) -> PathBuf {
            self.scope().join(IMAGES_DIR)
        }

        fn add(&self, bytes: &[u8]) -> Result<String, ImageError> {
            add(&self.store, &general(), &BASE64.encode(bytes))
        }

        fn read(&self, address: &str) -> Result<ImageData, ImageError> {
            read(&self.store, &general(), address)
        }

        /// Puts `bytes` where the image `address` belongs, past the module.
        fn plant(&self, address: &str, bytes: &[u8]) -> PathBuf {
            fs::create_dir_all(self.assets()).unwrap();
            let path = self.scope().join(address);
            fs::write(&path, bytes).unwrap();
            path
        }
    }

    fn general() -> NoteFolder {
        NoteFolder::general()
    }

    fn address(bytes: &[u8]) -> String {
        ImageName::of(bytes).unwrap().address()
    }

    fn file_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn code<T: std::fmt::Debug>(result: Result<T, ImageError>) -> &'static str {
        result.unwrap_err().code()
    }

    #[test]
    fn every_format_is_stored_and_read_back() {
        let f = Fixture::new("formats");
        let mut old_gif = GIF.to_vec();
        old_gif[4] = b'7';
        for (bytes, extension, mime) in [
            (PNG, "png", "image/png"),
            (JPEG, "jpg", "image/jpeg"),
            (GIF, "gif", "image/gif"),
            (old_gif.as_slice(), "gif", "image/gif"),
            (WEBP, "webp", "image/webp"),
        ] {
            let stored = f.add(bytes).unwrap();
            assert_eq!(
                stored,
                format!("assets/{}.{extension}", content_version(bytes))
            );
            assert_eq!(fs::read(f.scope().join(&stored)).unwrap(), bytes);
            assert_eq!(
                f.read(&stored).unwrap(),
                ImageData {
                    mime,
                    data: BASE64.encode(bytes)
                }
            );
        }
        // Only the images, no temporary file left behind.
        assert_eq!(file_names(&f.assets()).len(), 5);
        assert_eq!(
            serde_json::to_value(f.read(&address(PNG)).unwrap()).unwrap(),
            serde_json::json!({ "mime": "image/png", "data": BASE64.encode(PNG) })
        );
    }

    #[test]
    fn anything_else_is_no_image() {
        let f = Fixture::new("type");
        for bytes in [
            b"".as_slice(),
            b"plain text",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>",
            b"\x89PNG",
            b"\xff\xd8",
            b"GIF88a",
            b"RIFF\x10\0\0\0WAVE",
            b"RIFF",
            b"BM marker",
        ] {
            assert_eq!(code(f.add(bytes)), "image-type", "{bytes:?}");
        }
        for data in ["not base64!", "iVBORw0KGgo", " iVBORw0KGgo=", "data:,x"] {
            assert_eq!(
                code(add(&f.store, &general(), data)),
                "image-type",
                "{data}"
            );
        }
        assert!(!f.store.root().exists(), "nothing was made");
    }

    #[test]
    fn the_size_is_limited_before_and_after_decoding() {
        let mut bytes = PNG.to_vec();
        bytes.resize(MAX_IMAGE_BYTES, 0);
        assert_eq!(decode(&BASE64.encode(&bytes)).unwrap().len(), bytes.len());
        // One byte more still fits the encoded length and is refused after decoding.
        bytes.push(0);
        let encoded = BASE64.encode(&bytes);
        assert_eq!(encoded.len(), BASE64.encode_len(MAX_IMAGE_BYTES));
        assert_eq!(code(decode(&encoded)), "image-too-large");
        // Longer text is refused by its length alone: it is not even base64.
        let long = "!".repeat(encoded.len() + 1);
        assert_eq!(code(decode(&long)), "image-too-large");

        // A larger file under an image's name is not read past the limit.
        let f = Fixture::new("size");
        f.plant(&address(PNG), &bytes);
        assert_eq!(code(f.read(&address(PNG))), "image-too-large");
    }

    #[test]
    fn an_identical_image_is_not_written_again_but_a_wrong_file_is_replaced() {
        let f = Fixture::new("same");
        let stored = f.add(PNG).unwrap();
        let path = f.scope().join(&stored);
        let old = SystemTime::now() - Duration::from_secs(3600);
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(old).unwrap();
        drop(file);
        let before = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(f.add(PNG).unwrap(), stored);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);

        fs::write(&path, &PNG[..10]).unwrap();
        assert_eq!(f.add(PNG).unwrap(), stored);
        assert_eq!(fs::read(&path).unwrap(), PNG);
        assert_eq!(file_names(&f.assets()).len(), 1);
    }

    #[test]
    fn a_read_only_store_reads_but_never_writes() {
        let f = Fixture::new("read-only");
        let store = f.read_only();
        let data = BASE64.encode(PNG);
        assert_eq!(code(add(&store, &general(), &data)), "read-only");
        assert!(!f.store.root().exists());
        let stored = f.add(PNG).unwrap();
        assert_eq!(read(&store, &general(), &stored).unwrap().data, data);
    }

    #[test]
    fn writing_waits_for_the_scope_lock() {
        let f = Fixture::new("lock");
        f.store.create_note(&general(), "Note").unwrap();
        let held = take_lock(
            &f.scope().join(SCOPE_LOCK_FILE),
            Duration::from_secs(1),
            Duration::from_millis(5),
        )
        .unwrap();
        assert_eq!(code(f.add(PNG)), "io");
        assert!(!f.assets().exists());
        drop(held);
        f.add(PNG).unwrap();
    }

    #[test]
    fn only_the_exact_address_is_read() {
        let f = Fixture::new("address");
        let stored = f.add(PNG).unwrap();
        let hash = content_version(PNG);
        fs::write(f.scope().join("secret.png"), PNG).unwrap();
        for wrong in [
            String::new(),
            "assets".to_owned(),
            "assets/".to_owned(),
            hash.clone(),
            format!("{hash}.png"),
            format!("/{stored}"),
            format!("./{stored}"),
            format!("assets//{hash}.png"),
            format!("assets\\{hash}.png"),
            format!("Assets/{hash}.png"),
            format!("assets/{}.png", hash.to_uppercase()),
            format!("assets/{}.png", &hash[1..]),
            format!("assets/{hash}0.png"),
            format!("assets/{hash}.PNG"),
            format!("assets/{hash}.jpeg"),
            format!("assets/{hash}.svg"),
            format!("assets/{hash}"),
            format!("{stored}:x"),
            format!("{stored} "),
            format!("{stored}\0"),
            "assets/../secret.png".to_owned(),
            "secret.png".to_owned(),
        ] {
            assert_eq!(ImageName::parse(&wrong), None, "{wrong}");
            assert_eq!(code(f.read(&wrong)), "image-missing", "{wrong}");
        }
        // A right address without its file, or without its scope.
        assert_eq!(code(f.read(&address(GIF))), "image-missing");
        let elsewhere = NoteFolder::at(f.dir.path().join("project"));
        assert_eq!(code(read(&f.store, &elsewhere, &stored)), "image-missing");
        let relative = NoteFolder::at("relative");
        assert_eq!(code(read(&f.store, &relative, &stored)), "invalid");
    }

    #[test]
    fn a_file_that_is_not_what_its_name_says_is_not_read() {
        let f = Fixture::new("content");
        f.plant(&address(PNG), b"plain text");
        assert_eq!(code(f.read(&address(PNG))), "image-type");
        f.plant(&address(PNG), GIF);
        assert_eq!(code(f.read(&address(PNG))), "image-type");
        // The right format with other bytes: edited in place, or cut off by a sync.
        f.plant(&address(PNG), &png(5, 5));
        assert_eq!(code(f.read(&address(PNG))), "image-type");
        f.plant(&address(PNG), &PNG[..PNG.len() - 1]);
        assert_eq!(code(f.read(&address(PNG))), "image-type");
        // Too many pixels, however it came there.
        let huge = png(16_384, 16_384);
        f.plant(&address(&huge), &huge);
        assert_eq!(code(f.read(&address(&huge))), "image-too-large");
        // A folder under the name.
        fs::create_dir(f.scope().join(address(GIF))).unwrap();
        assert_eq!(code(f.read(&address(GIF))), "image-missing");
        assert_eq!(code(f.add(GIF)), "invalid");
    }

    #[test]
    fn a_linked_images_folder_is_never_followed() {
        let f = Fixture::new("dir-link");
        let id = f.store.create_note(&general(), "Note").unwrap();
        let outside = f.dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join(ImageName::of(PNG).unwrap().file()), PNG).unwrap();
        if !make_dir_link(&outside, &f.assets()) {
            return;
        }
        assert_eq!(code(f.read(&address(PNG))), "image-missing");
        assert_eq!(code(f.add(GIF)), "invalid");
        assert_eq!(file_names(&outside).len(), 1);
        assert_eq!(f.store.list_notes(&general()).unwrap()[0].id, id);

        // Nor on the way out: the export leaves a linked folder beside its file alone.
        let from = Fixture::new("dir-link-export");
        let text = format!("![]({})", from.add(GIF).unwrap());
        let out = f.dir.path().join("out");
        fs::create_dir(&out).unwrap();
        if make_dir_link(&outside, &out.join(IMAGES_DIR)) {
            let missing = copy_beside(&from.store, &general(), &text, &out.join("n.md"));
            assert_eq!(missing, 1);
            assert_eq!(file_names(&outside).len(), 1);
        }
    }

    /// A second name for a foreign file cannot be told from a plain one by a look: what it holds is
    /// not handed out, and storing the image puts a new file there instead of writing through it.
    #[test]
    fn a_hard_link_to_foreign_content_is_neither_read_nor_written_through() {
        let f = Fixture::new("hard-link");
        let outside = f.dir.path().join("outside.png");
        let foreign = png(7, 7);
        fs::write(&outside, &foreign).unwrap();
        fs::create_dir_all(f.assets()).unwrap();
        fs::hard_link(&outside, f.scope().join(address(PNG))).unwrap();
        assert_eq!(code(f.read(&address(PNG))), "image-type");
        let text = format!("![]({})", address(PNG));
        let target = f.dir.path().join("note.md");
        assert_eq!(copy_beside(&f.store, &general(), &text, &target), 1);
        assert!(!f.dir.path().join(IMAGES_DIR).exists());
        f.add(PNG).unwrap();
        assert!(f.read(&address(PNG)).is_ok());
        assert_eq!(fs::read(&outside).unwrap(), foreign);
    }

    #[test]
    fn the_size_in_pixels_comes_from_the_header() {
        for bytes in [PNG, JPEG, GIF, WEBP] {
            let kind = ImageKind::of(bytes).unwrap();
            assert_eq!(dimensions(kind, bytes), Some((4, 3)), "{kind:?}");
        }
        assert_eq!(webp_size(&vp8x(16_384, 2)), Some((16_384, 2)));
        let lossy = b"RIFF\x20\0\0\0WEBPVP8 \x0a\0\0\0\0\0\0\x9d\x01\x2a\x04\x40\x03\x80";
        assert_eq!(webp_size(lossy), Some((4, 3)), "without the scaling bits");
        // A JPEG's preview image inside another segment does not count.
        let mut nested = b"\xff\xd8\xff\xe1\0\x0b\xff\xc0\0\x0b\x08\0\x01\0\x01".to_vec();
        nested.extend_from_slice(&JPEG[2..]);
        assert_eq!(jpeg_size(&nested), Some((4, 3)));
        // A GIF frame beyond the screen enlarges it.
        let mut wide = GIF.to_vec();
        let frame = wide.iter().position(|b| *b == b',').unwrap();
        wide[frame + 1..frame + 3].copy_from_slice(&500u16.to_le_bytes());
        assert_eq!(gif_size(&wide), Some((504, 3)));
        // Color tables are skipped.
        let mut tables = b"GIF89a\x04\0\x03\0\x80\0\0,,,,,,,\0\0\0\0\x09\0\x03\0\x80".to_vec();
        tables.extend_from_slice(b",,,,,,\x02\0;");
        assert_eq!(gif_size(&tables), Some((9, 3)));
    }

    #[test]
    fn too_many_pixels_are_too_large_and_none_are_no_image() {
        let f = Fixture::new("pixels");
        for (width, height) in [(16_384, 3051), (1, 16_384), (10_000, 5000)] {
            assert!(f.add(&png(width, height)).is_ok(), "{width} x {height}");
        }
        for (width, height) in [
            (16_385, 1),
            (1, 16_385),
            (10_000, 5001),
            (u32::MAX, u32::MAX),
        ] {
            assert_eq!(code(f.add(&png(width, height))), "image-too-large");
        }
        assert_eq!(code(f.add(&vp8x(1 << 24, 1 << 24))), "image-too-large");
        for (width, height) in [(0, 3), (4, 0), (0, 0)] {
            assert_eq!(code(f.add(&png(width, height))), "image-type");
        }
        let zero = |bytes: &[u8], at: usize| {
            let mut bytes = bytes.to_vec();
            bytes[at..at + 2].fill(0);
            bytes
        };
        let sof = JPEG.iter().position(|b| *b == 0xc2).unwrap();
        let frame = GIF.iter().position(|b| *b == b',').unwrap();
        for bytes in [zero(JPEG, sof + 4), zero(GIF, 6), zero(GIF, frame + 5)] {
            assert_eq!(code(f.add(&bytes)), "image-type");
        }
    }

    /// Cut at every byte and with every byte of the header changed: an answer or none, never a
    /// panic or an endless loop.
    #[test]
    fn damaged_headers_are_refused_calmly() {
        let lossy = b"RIFF\x20\0\0\0WEBPVP8 \x0a\0\0\0\0\0\0\x9d\x01\x2a\x04\0\x03\0";
        for (bytes, needed) in [
            (PNG.to_vec(), 24),
            (JPEG.to_vec(), 18),
            (GIF.to_vec(), 28),
            (WEBP.to_vec(), 25),
            (vp8x(4, 3), 30),
            (lossy.to_vec(), 30),
        ] {
            let kind = ImageKind::of(&bytes).unwrap();
            for end in 0..bytes.len() {
                let size = dimensions(kind, &bytes[..end]);
                assert_eq!(size.is_some(), end >= needed, "{kind:?} cut at {end}");
            }
            for at in 0..bytes.len() {
                for value in [0, 1, 0x21, 0x2c, 0x7f, 0x80, 0xff] {
                    let mut damaged = bytes.clone();
                    damaged[at] = value;
                    let _ = dimensions(kind, &damaged);
                }
            }
        }
        // Endless runs of one byte.
        for value in [0u8, 1, 0x21, 0x2c, 0xff] {
            for (kind, start) in [
                (ImageKind::Jpeg, b"\xff\xd8\xff".as_slice()),
                (ImageKind::Gif, &GIF[..13]),
            ] {
                let mut bytes = start.to_vec();
                bytes.resize(1024 * 1024, value);
                let _ = dimensions(kind, &bytes);
            }
        }
    }

    #[test]
    fn a_linked_image_is_never_followed() {
        let f = Fixture::new("file-link");
        let outside = f.dir.path().join("outside.png");
        fs::write(&outside, PNG).unwrap();
        fs::create_dir_all(f.assets()).unwrap();
        if !make_file_link(&outside, &f.scope().join(address(PNG))) {
            return;
        }
        assert_eq!(code(f.read(&address(PNG))), "image-missing");
        assert_eq!(code(f.add(PNG)), "invalid");
        assert_eq!(fs::read(&outside).unwrap(), PNG);
    }

    /// The same for a junction under an image's name, which Windows makes without extra rights.
    #[test]
    fn a_junction_named_like_an_image_is_never_followed() {
        let f = Fixture::new("file-junction");
        let outside = f.dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::create_dir_all(f.assets()).unwrap();
        if !make_dir_link(&outside, &f.scope().join(address(PNG))) {
            return;
        }
        assert_eq!(code(f.read(&address(PNG))), "image-missing");
        assert_eq!(code(f.add(PNG)), "invalid");
        assert!(file_names(&outside).is_empty());
    }

    /// The images folder lies among the notes: listing, adoption, the index and the poll for
    /// changes from outside see only the notes.
    #[test]
    fn the_images_folder_is_no_note_and_no_change() {
        let f = Fixture::new("listing");
        let id = f.store.create_note(&general(), "Note").unwrap();
        f.store.outside_changes();
        let index = fs::read(f.scope().join("folder.json")).unwrap();
        f.add(PNG).unwrap();
        // Even a Markdown file in there is not adopted.
        fs::write(f.assets().join("stray.md"), "stray").unwrap();
        assert!(f.store.outside_changes().is_empty());
        for store in [&f.store, &f.read_only()] {
            let notes = store.list_notes(&general()).unwrap();
            assert_eq!(notes.len(), 1);
            assert_eq!(notes[0].id, id);
            assert_eq!(store.list_folders().unwrap()[0].note_count, 1);
            assert!(store.search("stray").unwrap().is_empty());
        }
        assert_eq!(fs::read(f.scope().join("folder.json")).unwrap(), index);
        // A note added from outside is still found beside it.
        fs::write(f.scope().join("added.md"), "added").unwrap();
        assert_eq!(f.store.list_notes(&general()).unwrap().len(), 2);
        assert!(f.store.delete_note(&general(), &id).is_ok());
        assert!(f.read(&address(PNG)).is_ok(), "images outlive their note");
    }

    #[test]
    fn stale_temporary_files_of_a_crash_are_swept() {
        let f = Fixture::new("sweep");
        fs::create_dir_all(f.assets()).unwrap();
        let stale = f.assets().join(".image.png.4711.0.tmp");
        let fresh = f.assets().join(".image.png.4711.1.tmp");
        for path in [&stale, &fresh] {
            fs::write(path, "half").unwrap();
        }
        let file = fs::OpenOptions::new().write(true).open(&stale).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(3600))
            .unwrap();
        drop(file);
        f.add(PNG).unwrap();
        assert!(!stale.exists());
        assert!(fresh.exists());
    }

    #[test]
    fn the_images_a_text_names_are_found_once() {
        let (png, gif, webp) = (address(PNG), address(GIF), address(WEBP));
        let text = format!(
            "ä![]({png}) again ![x]({png} \"title\")\n[ref]: {gif}\n<img src=\"{webp}\">\n\
             ![](other/{}) ![](./{}) ![]({}x) assets/ assets/ö assets",
            address(JPEG),
            address(JPEG),
            address(JPEG),
        );
        let found: Vec<String> = named_in(&text).iter().map(ImageName::address).collect();
        assert_eq!(found, [png, gif, webp]);
        assert!(named_in("").is_empty());
    }

    #[test]
    fn a_text_is_searched_and_shown_without_image_addresses() {
        let (png, gif) = (address(PNG), address(GIF));
        for (text, shown) in [
            (format!("a ![My cat]({png}) b"), "a My cat b".to_owned()),
            (format!("![]({png})"), String::new()),
            (format!("![ä]({png})![ö]({gif})ü"), "äöü".to_owned()),
            // Not the plain form of a link: only the address goes.
            (
                format!("![x]({png} \"t\") [y]({png}) ![a[b]]({png})"),
                "![x]( \"t\") [y]() ![a[b]]()".to_owned(),
            ),
            (
                format!("[r]: {gif}\n![z\n]({png})"),
                "[r]: \n![z\n]()".to_owned(),
            ),
            (format!("]({png})"), "]()".to_owned()),
        ] {
            assert_eq!(without_images(&text), shown, "{text}");
        }
        for same in [
            "",
            "assets",
            "![x](assets/abc.png)",
            "![x](https://example.org/a.png)",
        ] {
            assert!(matches!(without_images(same), Cow::Borrowed(text) if text == same));
        }
        let longer = format!("![x](other/{png}) ![x]({png}x)");
        assert_eq!(without_images(&longer), longer);
    }

    #[test]
    fn a_link_cut_off_at_the_end_is_its_alternative_text() {
        let link = format!("![ä b]({})", address(WEBP));
        let text = format!("{link} and {link}");
        let started = text.rfind("](").unwrap() + 2;
        for end in started..=text.len() {
            assert_eq!(without_images_cut(&text[..end]), "ä b and ä b", "{end}");
        }
        let sized = format!("![a|400]({}", address(WEBP));
        assert_eq!(without_images_cut(&sized), "a");
        assert_eq!(without_images_cut("![|400](ass"), "");
        for other in [
            "![x](assets/zz",
            "![x](https://",
            "[x](asse",
            "x](a",
            "![x](assets/ab c",
        ] {
            assert_eq!(without_images_cut(other), other);
        }
    }

    #[test]
    fn an_export_takes_its_images_along() {
        let f = Fixture::new("export");
        let (png, gif) = (f.add(PNG).unwrap(), f.add(GIF).unwrap());
        let out = f.dir.path().join("out");
        fs::create_dir(&out).unwrap();
        let target = out.join("note.md");
        // A text without images, or only with a missing one, makes no folder.
        assert_eq!(copy_beside(&f.store, &general(), "text", &target), 0);
        let gone = format!("![]({})", address(WEBP));
        assert_eq!(copy_beside(&f.store, &general(), &gone, &target), 1);
        assert!(!out.join(IMAGES_DIR).exists());

        // A file already there keeps its content, a missing image stops nothing.
        fs::create_dir(out.join(IMAGES_DIR)).unwrap();
        fs::write(out.join(&gif), "mine").unwrap();
        let text = format!("{gone} ![]({gif}) ![]({png})");
        assert_eq!(
            copy_beside(&f.read_only(), &general(), &text, &target),
            2,
            "a read-only store exports too"
        );
        assert_eq!(fs::read(out.join(&png)).unwrap(), PNG);
        assert_eq!(fs::read(out.join(&gif)).unwrap(), b"mine");
        assert_eq!(file_names(&out.join(IMAGES_DIR)).len(), 2);

        // Once more: the copy already there has the image's bytes and counts, even when the
        // notes have lost theirs.
        fs::remove_file(f.scope().join(&png)).unwrap();
        assert_eq!(copy_beside(&f.store, &general(), &text, &target), 2);
        f.add(PNG).unwrap();

        // Into the scope's own folder: everything is there already.
        let inside = f.scope().join("copy.md");
        let text = format!("![]({png})");
        assert_eq!(copy_beside(&f.store, &general(), &text, &inside), 0);
    }

    #[test]
    fn an_export_takes_only_so_much_along() {
        let f = Fixture::new("export-limits");
        let images: Vec<Vec<u8>> = (1..=4).map(|side| png(side, side)).collect();
        let text: String = images
            .iter()
            .map(|bytes| format!("![]({})\n", f.add(bytes).unwrap()))
            .collect();
        let size = images[0].len();
        for (name, images, bytes, missing) in [
            ("count", 3, usize::MAX, 1),
            ("bytes", 500, 2 * size + 1, 2),
            ("all", 4, 4 * size, 0),
        ] {
            let out = f.dir.path().join(name);
            fs::create_dir(&out).unwrap();
            let limits = ExportLimits { images, bytes };
            let target = out.join("note.md");
            assert_eq!(
                copy_within(&f.store, &general(), &text, &target, &limits),
                missing,
                "{name}"
            );
            assert_eq!(file_names(&out.join(IMAGES_DIR)).len(), 4 - missing);
        }
    }

    #[test]
    fn every_error_has_its_fixed_code() {
        for (error, expected) in [
            (ImageError::Type, "image-type"),
            (ImageError::TooLarge, "image-too-large"),
            (ImageError::Missing, "image-missing"),
            (NotesError::ReadOnly.into(), "read-only"),
        ] {
            assert_eq!(serde_json::to_value(&error).unwrap(), expected);
        }
    }
}
