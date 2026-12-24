//! The plaintext inside a locked note's sealed file: one JSON line, a line feed, the Markdown.
//! The line is the one of a shared note (`vault::format::NoteMeta`) plus where the note came
//! from and its color. It has its own type because `NoteMeta` drops what it does not know on a
//! rewrite; here unknown fields of a later version are kept ([`LockedMeta::rest`]).

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize as _, Zeroizing};

use super::LockedError;
use crate::color::NoteColor;
use crate::fsio::now_ms;
use crate::notes::{self, NotesError};

pub const META_VERSION: u64 = 1;
/// In every locked note, under the seal: project notes use the same file format and the same kind
/// of code, so without it a note or vault of theirs could be passed off as a locked one.
pub const KIND: &str = "locked";
/// The metadata line, unknown fields included.
const MAX_LINE_BYTES: usize = 48 * 1024;

/// Where the file belongs, so that one taken out of the trash is not a live note again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteState {
    Live,
    Trash,
}

/// What a locked note says about itself. Everything in here is secret; `Debug` shows nothing.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct LockedMeta {
    pub v: u64,
    pub kind: String,
    /// One more with every write of the note; tells an older state from a newer one.
    pub rev: u64,
    pub state: NoteState,
    pub title: String,
    /// Unix time in milliseconds.
    pub created: u64,
    pub updated: u64,
    /// The scope (`notes::folder_key`) the note was locked in, for "Remove lock". A hint from a
    /// file: whoever uses it checks it as any scope name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// That scope's working folder; `None` for General. Only to compute the scope from: never
    /// opened or looked at, since a network path alone makes Windows sign in there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The note this one holds a second text of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<String>,
    /// The id the note had before it was locked, for "Remove lock". Never outside the encryption:
    /// an id made from a file name confirms a guessed title. Not on copies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, deserialize_with = "crate::color::lenient")]
    pub color: NoteColor,
    /// Fields of a later version, kept as they are, within [`MAX_LINE_BYTES`].
    #[serde(flatten)]
    pub rest: serde_json::Map<String, serde_json::Value>,
}

impl LockedMeta {
    /// The metadata of a note made now, with a checked title.
    pub fn new(title: &str) -> Result<Self, LockedError> {
        let now = now_ms();
        Ok(Self {
            v: META_VERSION,
            kind: KIND.to_owned(),
            rev: 1,
            state: NoteState::Live,
            title: checked_title(title)?,
            created: now,
            updated: now,
            scope: None,
            path: None,
            copy_of: None,
            source: None,
            color: NoteColor::default(),
            rest: serde_json::Map::new(),
        })
    }

    /// The times of an edit at `now`: never a time in the future another computer's clock wrote.
    pub(super) fn touch(&mut self, now: u64) {
        self.updated = now;
        self.created = self.created.min(now);
    }
}

/// Wipes what names the note. Copies serde or a reallocation left behind are out of reach, as
/// are the WebView's (ADR 0053, "Threat model").
impl Drop for LockedMeta {
    fn drop(&mut self) {
        self.title.zeroize();
        self.scope.zeroize();
        self.path.zeroize();
        self.source.zeroize();
    }
}

impl std::fmt::Debug for LockedMeta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LockedMeta(..)")
    }
}

/// A decrypted note.
#[derive(Clone, PartialEq)]
pub struct LockedPlain {
    pub meta: LockedMeta,
    pub body: Zeroizing<String>,
}

impl std::fmt::Debug for LockedPlain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LockedPlain(..)")
    }
}

pub(super) fn checked_title(title: &str) -> Result<String, LockedError> {
    notes::validate_title(title).map_err(|error| match error {
        NotesError::InvalidTitle(reason) => LockedError::InvalidTitle(reason),
        _ => LockedError::InvalidTitle("invalid"),
    })
}

pub fn encode(plain: &LockedPlain) -> Result<Zeroizing<Vec<u8>>, LockedError> {
    let line =
        Zeroizing::new(serde_json::to_vec(&plain.meta).map_err(|_| LockedError::Unreadable)?);
    if line.len() > MAX_LINE_BYTES {
        return Err(LockedError::TooLarge);
    }
    let mut out = Zeroizing::new(Vec::with_capacity(line.len() + 1 + plain.body.len()));
    out.extend_from_slice(&line);
    out.push(b'\n');
    out.extend_from_slice(plain.body.as_bytes());
    Ok(out)
}

/// Makes the metadata fit its line, for a write that must not fail for it: fields this version
/// does not know go first, then the folder's path. Better those than the text.
pub(super) fn fit(plain: &mut LockedPlain) {
    let fits = |meta: &LockedMeta| {
        serde_json::to_vec(meta).is_ok_and(|line| Zeroizing::new(line).len() <= MAX_LINE_BYTES)
    };
    if !fits(&plain.meta) {
        plain.meta.rest.clear();
    }
    if !fits(&plain.meta) {
        plain.meta.path.zeroize();
        plain.meta.path = None;
    }
}

/// Splits at the first line feed. [`LockedError::Foreign`] for what does not say that it is a
/// locked note. A title the app would refuse gives way to `untitled`.
pub fn decode(bytes: &[u8], untitled: &str) -> Result<LockedPlain, LockedError> {
    #[derive(Deserialize)]
    struct Version {
        v: u64,
        kind: Option<String>,
    }
    let split = bytes
        .iter()
        .position(|b| *b == b'\n')
        .ok_or(LockedError::Unreadable)?;
    let (line, body) = (&bytes[..split], &bytes[split + 1..]);
    if line.len() > MAX_LINE_BYTES {
        return Err(LockedError::Unreadable);
    }
    // These first: a newer line may lack what this one requires.
    let Version { v, kind } = serde_json::from_slice(line).map_err(|_| LockedError::Unreadable)?;
    if kind.as_deref() != Some(KIND) {
        return Err(LockedError::Foreign);
    }
    if v != META_VERSION {
        return Err(if v > META_VERSION {
            LockedError::NewerFormat
        } else {
            LockedError::Unreadable
        });
    }
    let mut meta: LockedMeta = serde_json::from_slice(line).map_err(|_| LockedError::Unreadable)?;
    match notes::validate_title(&meta.title) {
        Ok(title) if title == meta.title => {}
        checked => {
            meta.title.zeroize();
            meta.title = checked.unwrap_or_else(|_| untitled.to_owned());
        }
    }
    let body = std::str::from_utf8(body).map_err(|_| LockedError::Unreadable)?;
    Ok(LockedPlain {
        meta,
        body: Zeroizing::new(body.to_owned()),
    })
}
