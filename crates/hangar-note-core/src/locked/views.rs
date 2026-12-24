//! What the app's windows get to know about the locked notes ([`super::session`]). Every state is a
//! type of its own, so that the interface can name it in plain words. What carries a title, a text
//! or the recovery code has no `Debug`.

use serde::{Serialize, Serializer};
use zeroize::Zeroizing;

use super::known::Freshness;
use super::moves::{MoveError, Moved, Outcome, Resumed, Stranded};
use super::slots::{Hardware, SlotError};
use super::state::{Phase, Refused};
use super::store::{Listing, LockedNote, LockedRow, Saved, TrashRow, Trust, VaultState};
use super::LockedError;
use crate::color::NoteColor;
use crate::history::VersionRow;
use crate::notes::NotesError;
use crate::service::NoteKey;

/// The notes were locked before this call got through. What the window still held of a text may
/// be missing: say so and show the cover.
pub const LATE_CODE: &str = "late";
/// Something else is under way: another unlock, or the notes are open already.
pub const BUSY_CODE: &str = crate::vault::BUSY_CODE;
/// Windows does not say yet when the screen is locked, so nothing unlocks.
pub const NOT_WATCHED_CODE: &str = "session-not-watched";
/// No set-up is under way, or a lock ended it. The code shown before opens nothing.
pub const NO_SET_UP_CODE: &str = "no-set-up";
/// The window shows no locked note.
pub const NO_VIEW_CODE: &str = "no-view";
/// The note is open in another window.
pub const ELSEWHERE_CODE: &str = "open-elsewhere";
/// A text typed into the note is on no disk yet, or lies as a rescue file.
pub const UNSAVED_CODE: &str = "not-saved-yet";

/// A move of this note waits for another vault, mostly an old one: give it up first.
pub const WAITS_FOR_OTHER_VAULT_CODE: &str = super::moves::WAITS_FOR_OTHER_VAULT_CODE;

/// No variant carries a title, a text, a code or a path.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error(transparent)]
    Slot(#[from] SlotError),
    #[error(transparent)]
    Move(#[from] MoveError),
    #[error("something else is under way")]
    Busy,
    #[error("Windows does not report yet when the screen is locked")]
    NotWatched,
    #[error("no set-up is under way")]
    NoSetUp,
    #[error("the note is open in another window")]
    Elsewhere,
    #[error("a text of the note is not saved yet")]
    Unsaved,
    #[error("keeping earlier versions is switched off")]
    VersionsOff,
    #[error("not a search")]
    Query,
}

impl From<LockedError> for SessionError {
    fn from(error: LockedError) -> Self {
        Self::Slot(error.into())
    }
}

impl From<Refused> for SessionError {
    fn from(refused: Refused) -> Self {
        LockedError::from(refused).into()
    }
}

impl From<NotesError> for SessionError {
    fn from(_: NotesError) -> Self {
        Self::Query
    }
}

impl SessionError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Slot(SlotError::Notes(LockedError::Refused(refused)))
            | Self::Move(MoveError::Locked(LockedError::Refused(refused))) => match refused {
                Refused::Locked => crate::vault::LOCKED_CODE,
                Refused::Late | Refused::Expired => LATE_CODE,
                Refused::UnknownView => NO_VIEW_CODE,
                Refused::Taken => BUSY_CODE,
            },
            Self::Slot(error) => error.code(),
            Self::Move(error) => error.code(),
            Self::Busy => BUSY_CODE,
            Self::NotWatched => NOT_WATCHED_CODE,
            Self::NoSetUp => NO_SET_UP_CODE,
            Self::Elsewhere => ELSEWHERE_CODE,
            Self::Unsaved => UNSAVED_CODE,
            Self::VersionsOff => crate::history::VERSIONS_OFF_CODE,
            Self::Query => crate::notes::INVALID_CODE,
        }
    }
}

impl Serialize for SessionError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// What saving the recovery code as a file did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum CodeFile {
    Saved {
        path: String,
    },
    Cancelled,
    /// The place is the notes folder, the app's data folder, a Git work tree or a synced folder;
    /// nothing was written.
    NotThere,
}

// ----- State ---------------------------------------------------------------------------------

/// Everything the notes area may know while the notes are locked, and what a person has to be
/// told. No title, no text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub phase: Phase,
    /// Every call on an open note carries it; `None` while nothing is open.
    pub session: Option<u64>,
    /// The vault that is open.
    pub open: Option<String>,
    pub home: Home,
    pub vaults: Vec<VaultRow>,
    /// How many notes the row shows.
    pub notes: usize,
    pub minutes: u64,
    /// Whether Windows says when the screen is locked. Until then nothing unlocks.
    pub watched: bool,
    /// A set-up is under way: its code still counts.
    pub setting_up: bool,
    pub news: News,
}

/// Where new notes go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum Home {
    /// Not set up yet.
    None,
    Ready {
        vault: String,
    },
    /// There, but missing, changed or damaged; the code says how.
    Trouble {
        code: &'static str,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultRow {
    pub vault: String,
    pub state: VaultKind,
    pub trust: Trust,
    pub notes: usize,
    /// Windows Hello opens it on this computer.
    pub device: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum VaultKind {
    Usable,
    NewerFormat,
    Damaged,
    Missing,
}

impl From<&VaultState> for VaultKind {
    fn from(state: &VaultState) -> Self {
        match state {
            VaultState::Usable { .. } => Self::Usable,
            VaultState::NewerFormat => Self::NewerFormat,
            VaultState::Damaged => Self::Damaged,
            VaultState::Missing => Self::Missing,
        }
    }
}

/// What a person has to be told, until they have read it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct News {
    /// A window did not hand over in time, or a text came after the lock: the last characters may
    /// be missing.
    pub characters_missing: bool,
    /// Texts that could not even be sealed. Lost.
    pub texts_lost: usize,
    /// A sealed text no disk has taken yet: quitting now would lose it.
    pub waiting_for_disk: bool,
    /// Texts that came back as notes of their own ("Title (Conflict)").
    pub recovered: usize,
    /// The code was right, but the file with the access is not the known one: reading works,
    /// writing only after `reinstate`.
    pub vault_file_changed: bool,
    /// Rescued text waits in the open vault, which is read only: it comes back with "put new notes
    /// here".
    pub rescued_waiting: bool,
    pub moves: MovesView,
}

/// "Lock" and "Remove lock" that did not simply end.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovesView {
    /// Not at their end: not finished, waiting for the key, or stopped.
    pub open: Vec<Moved>,
    /// Ended without the person having seen it.
    pub ended: Vec<Moved>,
    /// Records of moves nobody can read.
    pub damaged: usize,
    /// Hidden plaintext without a record, to be offered as notes.
    pub stranded: Vec<Stranded>,
    /// Locked notes whose plaintext came back from outside.
    pub reappeared: Vec<NoteKey>,
    /// The last look at the moves failed.
    pub error: Option<&'static str>,
}

impl MovesView {
    pub(super) fn take_in(&mut self, resumed: Resumed) {
        let (ended, open) = resumed.moves.into_iter().partition(|moved| {
            matches!(
                moved.outcome,
                Outcome::Done { .. } | Outcome::BothKept | Outcome::CalledOff
            )
        });
        self.open = open;
        self.ended.extend::<Vec<Moved>>(ended);
        self.damaged = resumed.damaged;
        self.stranded = resumed.stranded;
        self.error = None;
    }

    /// Whether another try may get further without the person.
    pub(super) fn unfinished(&self) -> bool {
        self.error.is_some()
            || self
                .open
                .iter()
                .any(|moved| matches!(moved.outcome, Outcome::NotFinished | Outcome::Waiting))
    }
}

// ----- Unlocking and set-up --------------------------------------------------------------------

/// The notes are open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unlocked {
    pub session: u64,
    pub vault: String,
    /// Rescued texts were not brought back; the code says why. They stay where they are.
    pub trouble: Option<&'static str>,
    pub news: News,
}

/// The recovery code of a new set-up: to be shown, copied or saved, and typed back.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetUp {
    #[serde(serialize_with = "secret")]
    pub code: Zeroizing<String>,
    /// The two groups to type back, counted from 0.
    pub asked: [usize; 2],
    /// The new vault. Once it is the home, the set-up went through, whatever its last call
    /// answered.
    pub vault: String,
}

/// The device's key is made. With [`Hardware::Unconfirmed`] warn first, and do not preselect it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DeviceOffer {
    pub hardware: Hardware,
}

// ----- Notes -----------------------------------------------------------------------------------

fn secret<S: Serializer>(text: &Zeroizing<String>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(text)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowView {
    pub id: String,
    #[serde(serialize_with = "secret")]
    pub title: Zeroizing<String>,
    pub created: u64,
    pub updated: u64,
    pub color: NoteColor,
    pub freshness: Freshness,
    pub on_desktop: bool,
}

impl RowView {
    pub(super) fn new(row: LockedRow, on_desktop: bool) -> Self {
        Self {
            id: row.id,
            title: Zeroizing::new(row.title),
            created: row.created,
            updated: row.updated,
            color: row.color,
            freshness: row.freshness,
            on_desktop,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListView {
    pub rows: Vec<RowView>,
    /// Do not open: damaged, exchanged, or sealed with another key. Their files stay.
    pub damaged: usize,
    /// Made with a newer version of Hangar Note.
    pub newer: usize,
    /// No locked notes at all.
    pub foreign: usize,
    /// Deleted notes' files outside the trash; `accept` takes one back.
    pub misplaced: Vec<String>,
}

impl ListView {
    pub(super) fn new(listing: Listing, on_desktop: impl Fn(&str) -> bool) -> Self {
        Self {
            damaged: listing.damaged.len(),
            newer: listing.newer.len(),
            foreign: listing.foreign.len(),
            misplaced: listing.misplaced,
            rows: listing
                .rows
                .into_iter()
                .map(|row| {
                    let shown = on_desktop(&row.id);
                    RowView::new(row, shown)
                })
                .collect(),
        }
    }
}

/// An open note as its window shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteView {
    pub session: u64,
    /// Names the text of this answer. The page sends it with every text that was typed into it.
    pub opening: u64,
    pub id: String,
    #[serde(serialize_with = "secret")]
    pub title: Zeroizing<String>,
    #[serde(serialize_with = "secret")]
    pub text: Zeroizing<String>,
    pub color: NoteColor,
    pub created: u64,
    pub updated: u64,
    /// Names the state of the file, for `accept`.
    pub version: String,
    /// Anything but `current` is shown read only until `accept`.
    pub freshness: Freshness,
}

impl NoteView {
    pub(super) fn new(session: u64, opening: u64, note: &LockedNote) -> Self {
        Self {
            session,
            opening,
            id: note.id.clone(),
            title: Zeroizing::new(note.plain.meta.title.clone()),
            text: note.plain.body.clone(),
            color: note.plain.meta.color,
            created: note.plain.meta.created,
            updated: note.plain.meta.updated,
            version: note.version.clone(),
            freshness: note.freshness,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum SaveView {
    Saved,
    /// The file had changed: the text is a second note, which the window goes on with.
    SavedAsCopy {
        id: String,
    },
}

impl From<Saved> for SaveView {
    fn from(saved: Saved) -> Self {
        match saved {
            Saved::Saved { .. } => Self::Saved,
            Saved::SavedAsCopy { id, .. } => Self::SavedAsCopy { id },
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashView {
    pub id: String,
    #[serde(serialize_with = "secret")]
    pub title: Zeroizing<String>,
    pub deleted_at: u64,
    pub color: NoteColor,
    /// Not deleted here: somebody moved the file into the trash, or a crash left it there.
    pub moved: bool,
}

impl From<TrashRow> for TrashView {
    fn from(row: TrashRow) -> Self {
        Self {
            id: row.id,
            title: Zeroizing::new(row.title),
            deleted_at: row.deleted_at,
            color: row.color,
            moved: row.moved,
        }
    }
}

/// The earlier versions of a note; a row's preview is text of the note.
#[derive(Serialize)]
pub struct VersionsView {
    /// Off: none are added, and none can be brought back.
    pub enabled: bool,
    pub versions: Vec<VersionRow>,
}

#[derive(Serialize)]
pub struct VersionText {
    #[serde(serialize_with = "secret")]
    pub text: Zeroizing<String>,
}

/// What a click on "Lock" or "Remove lock" led to. An error does not mean that nothing happened:
/// `moves` is how things stand after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveView {
    pub moved: Option<Moved>,
    pub error: Option<&'static str>,
    pub moves: MovesView,
}

/// What a sticky note's window knows of its own note, also while it is locked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StickyStatus {
    pub phase: Phase,
    pub session: Option<u64>,
    /// The notes that are open are other ones: this one stays covered.
    pub other_vault: bool,
    pub characters_missing: bool,
}
