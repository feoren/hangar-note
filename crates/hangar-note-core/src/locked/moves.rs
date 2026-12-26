//! "Lock" and "Remove lock" (ADR 0053): a private note's way into the locked notes and back. The
//! only place that deletes a note's plaintext for good, so it goes in steps a crash can stop at
//! any point:
//!
//! 1. `prepared`: the journal names the sealed file; then the file is written.
//! 2. `checked`: the copy was read back, opened and compared. From here on no key is needed.
//! 3. `removed`: the original is gone, checked right before it went; its traces go next.
//!
//! The journal is deleted last. Until then [`Moves::resume`] carries on, or stops and says why. No
//! step deletes anything unless the other copy is confirmed under the vault's lock, and a file
//! this module cannot tell is counted, never deleted.
//!
//! Locks, outermost first: the run lock of the moves, the vault, the editors, the scope, the
//! history, Hangar Note's own files.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use hangar_team_crypto::notes::VaultId;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::away::LockedAway;
use super::format::{LockedMeta, LockedPlain};
use super::known::{writing_print, Freshness};
use super::loan::{with_ring, RingAccess};
use super::steps::step;
use super::store::{scope_of, LockedNote, LockedStore};
use super::LockedError;
use crate::attachments;
use crate::docfile::DocIo;
use crate::fsio;
use crate::history::HistoryError;
use crate::images;
use crate::notes::away::{DeletedCopy, Gone, NewPlain, PlainFile, PlainNote, ScopeRest};
use crate::notes::{content_version, folder_key, is_folder_key, NoteEntry, NoteFolder, NotesError};
use crate::reminders::{self, StateStore};
use crate::service::{NoteKey, NotesService, ServiceError};
use crate::sets::{SetError, SetStore};

const MOVES_DIR: &str = "locked-moves";
const FORMAT: u32 = 1;
/// A note with very many dates has a long list of reminders in its journal.
const MAX_JOURNAL_BYTES: usize = 4 * 1024 * 1024;
const MAX_JOURNALS: usize = 1000;
const RUN_WAIT: Duration = Duration::from_secs(2);
const RUN_RETRY: Duration = Duration::from_millis(10);

/// The note names images or attached files, which stay plaintext beside it.
pub const HAS_IMAGES_CODE: &str = "has-images";

/// No variant carries a title, a text or a path.
#[derive(Debug, thiserror::Error)]
pub enum MoveError {
    #[error(transparent)]
    Locked(#[from] LockedError),
    #[error(transparent)]
    Service(#[from] ServiceError),
    #[error(transparent)]
    Reminders(#[from] DocIo),
    #[error(transparent)]
    Sets(#[from] SetError),
    #[error("the note names images or files")]
    HasImages,
    /// This note is on its way already; [`Moves::resume`] carries on.
    #[error("the note is being locked or unlocked already")]
    Moving,
    /// As [`Self::Moving`], but only the code of another vault carries that move on, mostly one
    /// the person started over from: [`Moves::discard`] frees the note.
    #[error("a move of the note waits for another vault")]
    OtherVault,
}

impl From<NotesError> for MoveError {
    fn from(error: NotesError) -> Self {
        Self::Service(error.into())
    }
}

impl From<HistoryError> for MoveError {
    fn from(error: HistoryError) -> Self {
        Self::Service(error.into())
    }
}

impl MoveError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Locked(error) => error.code(),
            Self::Service(error) => error.code(),
            Self::Reminders(error) => error.code().as_str(),
            Self::Sets(error) => error.code(),
            Self::HasImages => HAS_IMAGES_CODE,
            Self::Moving => crate::vault::BUSY_CODE,
            Self::OtherVault => WAITS_FOR_OTHER_VAULT_CODE,
        }
    }
}

impl Serialize for MoveError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// What stays readable after a note was locked, for the person to know. Only counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Left {
    /// Notes that link to the title, which they spell out.
    pub links: usize,
    /// Images only earlier versions of the note named; their files stay in the scope.
    pub images: usize,
    /// Deleted notes with the same id or file name that may be other ones; they stay.
    pub unclear_trash: usize,
    /// Index files set aside as unreadable, which hold titles.
    pub set_aside: usize,
    /// Earlier versions under the id of the note, which another note in the list has by now:
    /// nobody can tell whose they are, so they stay.
    pub versions: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum Outcome {
    Done {
        left: Left,
    },
    /// The original is locked or written back, but something still lies there: a file another
    /// program holds, a young temporary file, one of the app's own places. [`Moves::resume`] tries again.
    NotFinished,
    /// The original changed meanwhile: both copies stay.
    BothKept,
    /// Nothing was moved; the original is untouched.
    CalledOff,
    /// Goes on once the notes are unlocked.
    Waiting,
    /// The other copy cannot be confirmed: nothing is deleted until it can. The code says why.
    Stopped {
        code: &'static str,
    },
}

/// Another move of the note waits for another vault than the one it should go to now.
pub const WAITS_FOR_OTHER_VAULT_CODE: &str = "waits-for-other-vault";

/// How a move ended or stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Moved {
    /// Names the move for [`Moves::discard`].
    pub journal: String,
    pub way: Way,
    /// The plain note.
    pub scope: String,
    pub note: String,
    /// The locked note, and its vault: only that one's code carries a waiting move on.
    pub locked: String,
    pub vault: String,
    pub outcome: Outcome,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Resumed {
    pub moves: Vec<Moved>,
    /// Journals that cannot be read. They stay, and nothing is deleted for them.
    pub damaged: usize,
    /// Hidden plaintext no readable journal knows, in no list: to be offered as a note
    /// ([`Moves::bring_back`]), never deleted. Also what a sync brought from a move that is under
    /// way on another computer.
    pub stranded: Vec<Stranded>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stranded {
    pub scope: String,
    pub files: usize,
}

/// What stays of the plaintext side when a move is given up ([`Moves::discard`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Remains {
    /// Earlier versions. No note has their id any more, so the next clean up removes them.
    pub versions: usize,
    /// Deleted copies, and deleted notes with the same id or file name.
    pub trash: usize,
    /// Temporary files with the text.
    pub temps: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    Lock,
    Unlock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Prepared,
    Checked,
    Removed,
    /// Every trace that goes by the note's id is gone. The id may belong to another note from
    /// here on, so only temporary files and the app's own places are looked at again.
    Cleaned,
}

/// The state of one move. Holds the plain file's name, which is mostly its title, only as long as
/// that file or its traces are there; never the text. No `Debug` for that reason.
#[derive(Clone, Serialize, Deserialize)]
struct Journal {
    v: u32,
    #[serde(skip)]
    name: String,
    way: Way,
    phase: Phase,
    scope: String,
    note: String,
    file: String,
    /// SHA-256 of the plain file.
    version: String,
    vault: String,
    locked: String,
    /// SHA-256 of the sealed file.
    sealed: String,
    /// The fingerprint of the key it is sealed with.
    key: String,
    /// The name the file that goes gets right before.
    hidden: String,
    /// Its record in the index, title and place, while it may still be put back.
    #[serde(default)]
    entry: Option<NoteEntry>,
    /// The note's copies in the trash; no other file there is deleted.
    #[serde(default)]
    trash: Vec<DeletedCopy>,
    /// What `reminders.json` knows the note's dates by.
    #[serde(default)]
    reminders: Vec<String>,
    /// The title, which the list of link titles turned down may hold. Kept here, as `entry` is
    /// gone before the traces are.
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    links: usize,
    #[serde(default)]
    images: usize,
    /// See [`Left::versions`].
    #[serde(default)]
    versions: usize,
}

impl Journal {
    fn plain(&self) -> PlainFile<'_> {
        PlainFile {
            scope: &self.scope,
            id: &self.note,
            file: &self.file,
            version: &self.version,
            entry: self.entry.as_ref(),
        }
    }

    fn vault(&self) -> Result<VaultId, LockedError> {
        VaultId::from_hex(&self.vault).ok_or(LockedError::Damaged)
    }

    /// The file is Hangar Note's own, but what it names is deleted: nothing in it may point
    /// outside the folders it is about.
    fn is_sound(&self) -> bool {
        self.v == FORMAT
            && is_folder_key(&self.scope)
            && is_uuid(&self.note)
            && is_uuid(&self.locked)
            && crate::notes::plain_markdown_name(&self.file)
            && self
                .entry
                .as_ref()
                .is_none_or(|entry| entry.is_of(&self.note, &self.file))
            && self
                .trash
                .iter()
                .all(|copy| crate::notes::plain_markdown_name(&copy.file))
            && is_hidden_name(&self.hidden)
            && self.vault().is_ok()
    }

    fn moved(&self, outcome: Outcome) -> Moved {
        Moved {
            journal: self.name.clone(),
            way: self.way,
            scope: self.scope.clone(),
            note: self.note.clone(),
            locked: self.locked.clone(),
            vault: self.vault.clone(),
            outcome,
        }
    }
}

/// No name an atomic write or its sweep knows, and no `.md`: nobody else takes the file.
const HIDDEN_PREFIX: &str = ".locking-";

fn is_uuid(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|parsed| parsed.to_string() == id)
}

pub(crate) fn is_hidden_name(name: &str) -> bool {
    name.strip_prefix(HIDDEN_PREFIX).is_some_and(is_uuid)
}

fn hidden_name() -> String {
    format!("{HIDDEN_PREFIX}{}", uuid::Uuid::new_v4())
}

/// Where the app itself remembers a note outside this crate's stores: shown notifications,
/// searches, a dictation or a chat under way, answers kept for other programs.
pub trait Places {
    /// Forgets the note; called without the vault's lock, possibly more than once. The move is
    /// finished only when this answers `Ok`. `reminders` are its keys in `reminders.json`.
    fn forget(&self, note: &NoteKey, reminders: &[String]) -> io::Result<()>;

    /// Offers a locked note's title as a link again: the list of titles turned down is plain.
    fn forget_title(&self, title: &str) -> io::Result<()>;
}

/// Every journal that can be read, and how many cannot.
fn journals_in(data_dir: &Path) -> Result<(Vec<Journal>, usize), LockedError> {
    journal_files(data_dir).map(|(journals, damaged)| (journals, damaged.len()))
}

/// Every journal that can be read, and the files of those that cannot.
fn journal_files(data_dir: &Path) -> Result<(Vec<Journal>, Vec<PathBuf>), LockedError> {
    let entries = match fs::read_dir(data_dir.join(MOVES_DIR)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok((Vec::new(), Vec::new()))
        }
        Err(error) => return Err(LockedError::io("the record of a move")(error)),
    };
    let mut found = Vec::new();
    let mut damaged = Vec::new();
    for entry in entries.flatten().take(MAX_JOURNALS) {
        let Some(name) = entry
            .file_name()
            .to_str()
            .and_then(|file| file.strip_suffix(".json"))
            .map(str::to_owned)
        else {
            continue;
        };
        let journal = match fsio::read_capped(&entry.path(), MAX_JOURNAL_BYTES) {
            // Its move ended since the folder was read.
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            read => read.ok().flatten(),
        }
        .and_then(|bytes| serde_json::from_slice::<Journal>(&bytes).ok())
        .filter(Journal::is_sound);
        match journal {
            Some(mut journal) => {
                journal.name = name;
                found.push(journal);
            }
            None => damaged.push(entry.path()),
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((found, damaged))
}

/// The plain notes of a scope with a move under way: their file may be missing from the list, but
/// what Hangar Note keeps about them must stay. `None` when a journal cannot be read, so any note
/// may be one of them. Needs no lock; a journal is there before its note leaves the list.
pub(crate) fn under_way(data_dir: &Path, scope: &str) -> Option<Vec<String>> {
    match journals_in(data_dir) {
        Ok((journals, 0)) => Some(
            journals
                .into_iter()
                .filter(|journal| journal.scope == scope)
                .map(|journal| journal.note)
                .collect(),
        ),
        _ => None,
    }
}

/// Whether a move is open for a locked note. A journal that cannot be read tells nothing; it does
/// not keep a person from deleting a note.
pub(super) fn is_moving(data_dir: &Path, vault: &VaultId, id: &str) -> Result<bool, LockedError> {
    let vault = vault.to_hex();
    let (journals, _) = journals_in(data_dir)?;
    Ok(journals
        .iter()
        .any(|journal| journal.vault == vault && journal.locked == id))
}

/// Everything a move touches.
pub struct Moves<'a> {
    pub service: &'a NotesService,
    pub locked: &'a LockedStore,
    pub sets: &'a SetStore,
    pub reminders: &'a StateStore,
    pub places: &'a dyn Places,
    /// Hangar Note's data folder, where the history looks for the marks too.
    pub data_dir: &'a Path,
}

impl Moves<'_> {
    fn dir(&self) -> PathBuf {
        self.data_dir.join(MOVES_DIR)
    }

    fn away(&self) -> LockedAway {
        LockedAway::new(self.data_dir)
    }

    /// One move at a time, also across two running programs. A temporary file of the journal's
    /// writes is a leftover of a crash then, and names the note.
    fn run(&self) -> Result<fsio::HeldLock, LockedError> {
        let io = || LockedError::io("the record of a move");
        let dir = self.dir();
        fsio::create_private_dir(&dir).map_err(io())?;
        let held =
            fsio::take_lock(&dir.join(".lock"), RUN_WAIT, RUN_RETRY).map_err(
                |error| match error.kind() {
                    io::ErrorKind::TimedOut => LockedError::Busy,
                    _ => io()(error),
                },
            )?;
        for entry in fs::read_dir(&dir).map_err(io())?.flatten() {
            if entry
                .file_name()
                .to_str()
                .is_some_and(fsio::is_atomic_temp_name)
            {
                fs::remove_file(entry.path()).map_err(io())?;
            }
        }
        Ok(held)
    }

    fn journals(&self) -> Result<(Vec<Journal>, usize), LockedError> {
        journals_in(self.data_dir)
    }

    fn file_of(&self, journal: &Journal) -> PathBuf {
        self.dir().join(format!("{}.json", journal.name))
    }

    fn record(&self, journal: &Journal) -> Result<(), LockedError> {
        let path = self.file_of(journal);
        step("journal-write", &path)?;
        let bytes = serde_json::to_vec(journal).map_err(|_| LockedError::Damaged)?;
        if bytes.len() > MAX_JOURNAL_BYTES {
            // It could not be read again. True from the first record on, before anything is written.
            return Err(LockedError::TooLarge);
        }
        fsio::write_atomic_owner_only(&path, &bytes)
            .and_then(|()| fsio::sync_dir(&self.dir()))
            .map_err(LockedError::io("the record of a move"))?;
        step("journal-written", &path)
    }

    fn drop_record(&self, journal: &Journal) -> Result<(), LockedError> {
        let path = self.file_of(journal);
        step("journal-delete", &path)?;
        match fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                Err(LockedError::io("the record of a move")(error))
            }
            _ => step("journal-deleted", &path),
        }
    }

    /// The end of a move that deletes nothing (more): the note counts as a plain one again.
    fn call_off(&self, journal: &Journal, outcome: Outcome) -> Result<Moved, MoveError> {
        self.unmark(journal)?;
        self.drop_record(journal)?;
        Ok(journal.moved(outcome))
    }

    fn mark(&self, journal: &Journal) -> Result<(), LockedError> {
        step("mark", &self.data_dir.join(&journal.note))?;
        self.away()
            .mark(&journal.scope, &journal.note)
            .map_err(LockedError::io("the mark of a locked note"))
    }

    /// Until the move goes on, a note that is still in the list as it was keeps versions again. Not
    /// worth another error: the next run marks it anew.
    fn unmark_if_there(&self, journal: &Journal) {
        let there = self.service.store().is_unchanged(journal.plain());
        if there.unwrap_or(false) {
            if let Err(error) = self.unmark(journal) {
                eprintln!("hangar-note: the mark of a note was not removed: {error}");
            }
        }
    }

    fn unmark(&self, journal: &Journal) -> Result<(), LockedError> {
        step("unmark", &self.data_dir.join(&journal.note))?;
        self.away()
            .unmark(&journal.scope, &journal.note)
            .map_err(LockedError::io("the mark of a locked note"))
    }

    /// Refused while a move of the note is open; `vault` is the one the new move is about.
    fn check_idle(
        &self,
        vault: &VaultId,
        is_same: impl Fn(&Journal) -> bool,
    ) -> Result<(), MoveError> {
        match self.journals()?.0.iter().find(|other| is_same(other)) {
            None => Ok(()),
            Some(other) if other.vault == vault.to_hex() => Err(MoveError::Moving),
            Some(_) => Err(MoveError::OtherVault),
        }
    }

    // ----- Lock ----------------------------------------------------------------------------------

    /// Locks a private note: seals it into `vault` and deletes the plaintext with its traces. The
    /// caller has saved what its editors hold and taken the note off the desktop.
    ///
    /// The locked note gets a random id: that of a note found in the folder without an entry comes
    /// from its file name and would confirm a guessed title in the synced vault.
    ///
    /// The ring is only lent, to seal and to open in memory. If the notes are locked before
    /// anything is written, this is [`LockedError::Refused`] and nothing happened; after that it
    /// ends as [`Outcome::Waiting`].
    pub fn lock_away(
        &self,
        keys: &dyn RingAccess,
        vault: &VaultId,
        folder: &NoteFolder,
        id: &str,
    ) -> Result<Moved, MoveError> {
        let _run = self.run()?;
        let _restructuring = self.service.restructure_guard();
        let key = NotesService::key(folder, id)?;
        self.check_idle(vault, |other| {
            other.scope == key.scope && other.note == key.id
        })?;
        let look = self.service.look(folder, id)?;
        if look.open {
            return Err(ServiceError::OnDesktop.into());
        }
        let note = self.service.store().read_for_locking(folder, id)?;
        if !images::named_in(&note.text).is_empty() || !attachments::named_in(&note.text).is_empty()
        {
            return Err(MoveError::HasImages);
        }
        let mut meta = LockedMeta::new(&note.title)?;
        if let Some(updated) = note.updated {
            meta.updated = updated;
            meta.created = updated;
        }
        meta.scope = Some(note.scope.clone());
        meta.path = folder
            .path
            .as_ref()
            .and_then(|path| path.to_str())
            .map(str::to_owned);
        meta.color = look.color;
        meta.source = Some(note.id.clone());
        let mut plain = LockedPlain {
            meta,
            body: note.text.clone(),
        };
        super::format::fit(&mut plain);
        let traces = self.traces(folder, &note)?;
        loop {
            let target = uuid::Uuid::new_v4().to_string();
            let prepared = self.locked.prepare_new(keys, vault, &target, &plain)?;
            let journal = Journal {
                v: FORMAT,
                name: uuid::Uuid::new_v4().to_string(),
                way: Way::Lock,
                phase: Phase::Prepared,
                scope: note.scope.clone(),
                note: note.id.clone(),
                file: note.file.clone(),
                version: note.version.clone(),
                vault: vault.to_hex(),
                locked: prepared.id.clone(),
                sealed: prepared.hash().to_owned(),
                key: prepared.key.clone(),
                hidden: hidden_name(),
                entry: Some(note.entry.clone()),
                trash: traces.trash.clone(),
                reminders: traces.reminders.clone(),
                title: Some(note.title.clone()),
                links: traces.links,
                images: traces.images,
                versions: 0,
            };
            self.record(&journal)?;
            match self.locked.write_prepared(&prepared) {
                Ok(()) => return self.check_sealed(journal, keys, &note),
                Err(error) => {
                    // Whatever is there stays; with nothing there the journal has no purpose.
                    if !self
                        .locked
                        .holds(vault, &journal.locked, &journal.sealed)
                        .unwrap_or(true)
                    {
                        self.drop_record(&journal)?;
                    }
                    if !matches!(error, LockedError::Exists) {
                        return Err(error.into());
                    }
                }
            }
        }
    }

    /// What the note left elsewhere that can only be told while its texts are there.
    fn traces(&self, folder: &NoteFolder, note: &PlainNote) -> Result<Traces, MoveError> {
        let mut texts: Vec<Zeroizing<String>> = vec![note.text.clone()];
        let history = self.service.history();
        for row in history.list(&note.scope, &note.id, &note.version)? {
            match history.read(&note.scope, &note.id, &row.id) {
                Ok(text) => texts.push(Zeroizing::new(text)),
                // Gone with the limits meanwhile, or no text: names nothing.
                Err(HistoryError::Unknown | HistoryError::NotText) => {}
                Err(error) => return Err(error.into()),
            }
        }
        let images: std::collections::HashSet<String> = texts
            .iter()
            .flat_map(|text| images::named_in(text))
            .map(|image| image.hash().to_owned())
            .collect();
        let files: std::collections::HashSet<_> = texts
            .iter()
            .flat_map(|text| attachments::named_in(text))
            .collect();
        let mut trash = Vec::new();
        for (copy, bytes) in self.service.store().deleted_copies(note)? {
            if let Ok(text) = std::str::from_utf8(&bytes) {
                texts.push(Zeroizing::new(text.to_owned()));
            }
            trash.push(copy);
        }
        let mut reminders: Vec<String> = texts
            .iter()
            .flat_map(|text| reminders::terms_in(&note.scope, &note.id, text))
            .collect();
        reminders.sort();
        reminders.dedup();
        Ok(Traces {
            trash,
            reminders,
            links: self.service.backlinks(folder, &note.id)?.len(),
            images: images.len() + files.len(),
        })
    }

    /// Reads the sealed file back and compares it with the note; only then may the plaintext go.
    fn check_sealed(
        &self,
        mut journal: Journal,
        keys: &dyn RingAccess,
        note: &PlainNote,
    ) -> Result<Moved, MoveError> {
        let vault = journal.vault()?;
        step("sealed-written", &self.dir())?;
        let copy = match self.locked.read_lent(keys, &vault, &journal.locked, "") {
            // Locked meanwhile: both copies stay until the next unlock.
            Err(LockedError::Refused(_)) => return Ok(journal.moved(Outcome::Waiting)),
            copy => copy?,
        };
        if copy.version != journal.sealed
            || *copy.plain.body != *note.text
            || copy.plain.meta.title != note.title
        {
            // Not what was sealed, and not this module's to judge: both stay.
            return self.call_off(&journal, Outcome::BothKept);
        }
        journal.phase = Phase::Checked;
        self.record(&journal)?;
        self.finish_lock(journal)
    }

    /// From `checked` on: no key needed.
    fn finish_lock(&self, mut journal: Journal) -> Result<Moved, MoveError> {
        let vault = journal.vault()?;
        if journal.phase == Phase::Checked {
            // Before the versions go: a save that began before the note was locked keeps none
            // afterwards.
            self.mark(&journal)?;
            let gone = self.locked.with_confirmed_access(
                &vault,
                &journal.key,
                &journal.locked,
                &journal.sealed,
                || -> Result<Gone, MoveError> {
                    Ok(self
                        .service
                        .remove_locked_away(journal.plain(), &journal.hidden)?)
                },
            );
            match gone {
                Ok(Gone::Removed) => {}
                Ok(Gone::Changed) => return self.call_off(&journal, Outcome::BothKept),
                Ok(Gone::NotYet) => {
                    self.unmark_if_there(&journal);
                    return Ok(journal.moved(Outcome::NotFinished));
                }
                Err(MoveError::Locked(error)) => {
                    // The plaintext is the only copy that counts now: back where it was.
                    let store = self.service.store();
                    let back = store.put_plain_back(journal.plain(), &journal.hidden)?
                        || store.is_unchanged(journal.plain())?;
                    let lost = matches!(error, LockedError::UnknownNote | LockedError::NoVault);
                    if lost && back {
                        return self.call_off(&journal, Outcome::CalledOff);
                    }
                    // Its versions are kept as before until the move can go on.
                    if back {
                        self.unmark(&journal)?;
                    }
                    return Ok(journal.moved(Outcome::Stopped { code: error.code() }));
                }
                Err(error) => {
                    self.unmark_if_there(&journal);
                    return Err(error);
                }
            }
            journal.phase = Phase::Removed;
            journal.entry = None;
            self.record(&journal)?;
        }
        self.clean(journal)
    }

    /// Whether a note with the id is in the list: another one, or this one from outside.
    fn is_listed(&self, key: &NoteKey) -> Result<bool, MoveError> {
        let listed = self.service.store().listed_ids()?;
        // Without the notes folder nobody knows: the move stops and is tried again.
        let listed = listed.ok_or(LockedError::NoVault)?;
        Ok(listed.contains(&(key.scope.clone(), key.id.clone())))
    }

    /// Removes the note's traces. Each step can be run again; the journal goes last. What goes by
    /// the id goes only once, and only while no note in the list has it: the id of a file found in
    /// the folder comes from its name.
    fn clean(&self, mut journal: Journal) -> Result<Moved, MoveError> {
        let vault = journal.vault()?;
        let key = NoteKey {
            scope: journal.scope.clone(),
            id: journal.note.clone(),
        };
        let history = self.service.history();
        let first = journal.phase == Phase::Removed;
        let forget_versions = || -> Result<usize, MoveError> {
            step("versions", &self.dir())?;
            if self.is_listed(&key)? {
                return Ok(history.count(&key.scope, &key.id)?);
            }
            history.forget(&key.scope, &key.id)?;
            Ok(0)
        };
        let cleaned = self.locked.with_confirmed_access(
            &vault,
            &journal.key,
            &journal.locked,
            &journal.sealed,
            || -> Result<ScopeRest, MoveError> {
                if first {
                    forget_versions()?;
                }
                let rest = self.service.store().clean_scope(
                    journal.plain(),
                    &journal.trash,
                    SystemTime::now(),
                )?;
                if first {
                    step("reminders", &self.dir())?;
                    reminders::forget(self.reminders, &journal.reminders)?;
                    step("looks", &self.dir())?;
                    if !self.is_listed(&key)? {
                        self.service.forget_locked(&key)?;
                        step("sets", &self.dir())?;
                        self.sets.forget_note(&key)?;
                    }
                }
                Ok(rest)
            },
        );
        let rest = match cleaned {
            Ok(rest) => rest,
            Err(MoveError::Locked(error)) => {
                return Ok(journal.moved(Outcome::Stopped { code: error.code() }))
            }
            Err(error) => return Err(error),
        };
        step("places", &self.dir())?;
        let places =
            self.places
                .forget(&key, &journal.reminders)
                .and_then(|()| match &journal.title {
                    Some(title) => self.places.forget_title(title),
                    None => Ok(()),
                });
        // Every time: another program may hold the file for a while.
        let thumbnail = self.service.forget_thumbnail(&key);
        if first {
            // Again: an older Hangar Note running beside this one does not know the marks.
            journal.versions = forget_versions()?;
            journal.phase = Phase::Cleaned;
            self.record(&journal)?;
        }
        if places.is_err() || thumbnail.is_err() || rest.young_temps > 0 {
            return Ok(journal.moved(Outcome::NotFinished));
        }
        self.drop_record(&journal)?;
        Ok(journal.moved(Outcome::Done {
            left: Left {
                versions: journal.versions,
                links: journal.links,
                images: journal.images,
                unclear_trash: rest.unclear_trash,
                set_aside: rest.set_aside,
            },
        }))
    }

    // ----- Remove lock ---------------------------------------------------------------------------

    /// Writes a locked note back as a plain one, in the scope it came from or General, and deletes
    /// the sealed file with its earlier versions. `note` is what the person sees; the caller has
    /// saved what its view holds.
    pub fn remove_lock(
        &self,
        keys: &dyn RingAccess,
        note: &LockedNote,
    ) -> Result<Moved, MoveError> {
        let _run = self.run()?;
        let vault = note.vault;
        self.check_idle(&vault, |other| {
            other.locked == note.id && other.vault == vault.to_hex()
        })?;
        if note.freshness != Freshness::Current {
            return Err(LockedError::Changed.into());
        }
        if !self.locked.holds(&vault, &note.id, &note.version)? {
            return Err(LockedError::Changed.into());
        }
        let meta = &note.plain.meta;
        let folder = meta
            .scope
            .as_deref()
            .filter(|scope| is_folder_key(scope))
            .and_then(|scope| self.service.store().folder_for_key(scope))
            .unwrap_or_else(NoteFolder::general);
        let id = meta
            .source
            .as_deref()
            .and_then(|id| crate::notes::check_id(id).ok())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let journal = Journal {
            v: FORMAT,
            name: uuid::Uuid::new_v4().to_string(),
            way: Way::Unlock,
            phase: Phase::Prepared,
            scope: folder_key(&folder)?,
            note: id,
            file: self.service.store().free_name_for(&folder, &meta.title)?,
            version: content_version(note.plain.body.as_bytes()),
            vault: vault.to_hex(),
            locked: note.id.clone(),
            sealed: note.version.clone(),
            key: with_ring(keys, |ring| writing_print(&vault, ring))?,
            hidden: hidden_name(),
            entry: None,
            trash: Vec::new(),
            reminders: Vec::new(),
            title: None,
            links: 0,
            images: 0,
            versions: 0,
        };
        self.record(&journal)?;
        self.write_back(journal, note)
    }

    fn write_back(&self, mut journal: Journal, note: &LockedNote) -> Result<Moved, MoveError> {
        let store = self.service.store();
        let meta = &note.plain.meta;
        let id = loop {
            let written = store.write_back(
                &journal.scope,
                NewPlain {
                    id: &journal.note,
                    title: &meta.title,
                    file: &journal.file,
                    text: &note.plain.body,
                },
            )?;
            if let Some(id) = written {
                break id;
            }
            let folder = store.folder_for_key(&journal.scope).unwrap_or_default();
            journal.file = store.free_name_for(&folder, &meta.title)?;
            self.record(&journal)?;
        };
        journal.note = id;
        if !store.is_unchanged(journal.plain())? {
            return self.call_off(&journal, Outcome::BothKept);
        }
        step("color", &self.dir())?;
        self.service
            .meta()
            .update(&journal.scope, &journal.note, |look| {
                look.color = meta.color
            })
            .map_err(ServiceError::from)?;
        journal.phase = Phase::Checked;
        self.record(&journal)?;
        self.finish_unlock(journal)
    }

    /// From `checked` on: no key needed.
    fn finish_unlock(&self, mut journal: Journal) -> Result<Moved, MoveError> {
        let vault = journal.vault()?;
        if journal.phase == Phase::Checked {
            // A plain note again, with versions of its own.
            self.unmark(&journal)?;
            let gone = self.locked.remove_live(
                &vault,
                &journal.locked,
                &journal.sealed,
                &journal.hidden,
                || -> Result<bool, MoveError> {
                    Ok(self.service.store().is_unchanged(journal.plain())?)
                },
            );
            match gone {
                Ok(Gone::Removed) => {}
                Ok(Gone::Changed) => {
                    self.drop_record(&journal)?;
                    return Ok(journal.moved(Outcome::BothKept));
                }
                Ok(Gone::NotYet) => return Ok(journal.moved(Outcome::NotFinished)),
                Err(MoveError::Locked(error)) => {
                    return Ok(journal.moved(Outcome::Stopped { code: error.code() }))
                }
                Err(error) => return Err(error),
            }
            journal.phase = Phase::Removed;
            self.record(&journal)?;
        }
        step("sealed-versions", &self.dir())?;
        self.service
            .history()
            .forget(&scope_of(&vault), &journal.locked)?;
        self.drop_record(&journal)?;
        Ok(journal.moved(Outcome::Done {
            left: Left::default(),
        }))
    }

    // ----- After a crash -------------------------------------------------------------------------

    /// Carries on with every move that did not end. Without `keys` (the notes are locked), those
    /// that need to open a note wait; so do they when the notes are locked in the middle. One that fails does not keep the others.
    pub fn resume(&self, keys: Option<&dyn RingAccess>) -> Result<Resumed, MoveError> {
        let _run = self.run()?;
        let _restructuring = self.service.restructure_guard();
        let (journals, damaged) = self.journals()?;
        let mut stranded: Vec<Stranded> = Vec::new();
        // Not worth stopping the moves for.
        let found = self.stranded(&journals).unwrap_or_else(|error| {
            eprintln!("hangar-note: hidden files of moves were not looked for: {error}");
            Vec::new()
        });
        for (scope, _) in found {
            match stranded.last_mut() {
                Some(last) if last.scope == scope => last.files += 1,
                _ => stranded.push(Stranded { scope, files: 1 }),
            }
        }
        let moves = journals
            .into_iter()
            .map(|journal| {
                let failed = journal.clone();
                self.carry_on(journal, keys).unwrap_or_else(|error| {
                    failed.moved(match error {
                        MoveError::Locked(LockedError::Refused(_)) => Outcome::Waiting,
                        error => Outcome::Stopped { code: error.code() },
                    })
                })
            })
            .collect();
        Ok(Resumed {
            moves,
            damaged,
            stranded,
        })
    }

    /// Scope and name of the hidden files that belong to none of `journals`.
    fn stranded(&self, journals: &[Journal]) -> Result<Vec<(String, String)>, MoveError> {
        let mut found = self.service.store().hidden_files()?;
        found.retain(|(scope, file)| {
            !journals
                .iter()
                .any(|journal| journal.scope == *scope && journal.hidden == *file)
        });
        Ok(found)
    }

    /// Makes notes called `title` of the hidden files in `scope` that no readable journal knows, at
    /// the person's word. What they were called is lost with the journal.
    pub fn bring_back(&self, scope: &str, title: &str) -> Result<Vec<NoteKey>, MoveError> {
        let _run = self.run()?;
        let mut back = Vec::new();
        for (scope, file) in self
            .stranded(&self.journals()?.0)?
            .into_iter()
            .filter(|(found, _)| found == scope)
        {
            let id = self.service.store().adopt_hidden(&scope, &file, title)?;
            back.push(NoteKey { scope, id });
        }
        Ok(back)
    }

    /// Deletes the journals that cannot be read, at the person's word; until then no earlier
    /// version, mark or category is tidied up. Refused while hidden plaintext waits, which may be
    /// theirs. Returns how many went.
    pub fn discard_damaged(&self) -> Result<usize, MoveError> {
        let _run = self.run()?;
        let (journals, damaged) = journal_files(self.data_dir)?;
        if !self.stranded(&journals)?.is_empty() {
            return Err(MoveError::Moving);
        }
        for path in &damaged {
            fs::remove_file(path).map_err(LockedError::io("the record of a move"))?;
        }
        Ok(damaged.len())
    }

    fn carry_on(
        &self,
        journal: Journal,
        keys: Option<&dyn RingAccess>,
    ) -> Result<Moved, MoveError> {
        match (journal.way, journal.phase) {
            (Way::Lock, Phase::Prepared) => self.carry_on_sealing(journal, keys),
            (Way::Lock, _) => self.finish_lock(journal),
            (Way::Unlock, Phase::Prepared) => self.carry_on_writing_back(journal, keys),
            (Way::Unlock, _) => self.finish_unlock(journal),
        }
    }

    fn carry_on_sealing(
        &self,
        journal: Journal,
        keys: Option<&dyn RingAccess>,
    ) -> Result<Moved, MoveError> {
        let vault = journal.vault()?;
        // Never written, or not as it was sealed: nothing here says that a copy exists.
        match self.locked.holds(&vault, &journal.locked, &journal.sealed) {
            Ok(true) => {}
            Ok(false) | Err(LockedError::NoVault) => {
                return self.call_off(&journal, Outcome::CalledOff)
            }
            Err(error) => return Err(error.into()),
        }
        let Some(keys) = keys else {
            return Ok(journal.moved(Outcome::Waiting));
        };
        if !self.locked.has_confirmed_ring(&vault, keys)? {
            return Ok(journal.moved(Outcome::Waiting));
        }
        if !self.service.store().is_unchanged(journal.plain())? {
            return self.call_off(&journal, Outcome::BothKept);
        }
        let folder = self
            .service
            .store()
            .folder_for_key(&journal.scope)
            .ok_or(NotesError::UnknownNote)?;
        let note = self
            .service
            .store()
            .read_for_locking(&folder, &journal.note)?;
        if note.version != journal.version {
            return self.call_off(&journal, Outcome::BothKept);
        }
        self.check_sealed(journal, keys, &note)
    }

    fn carry_on_writing_back(
        &self,
        journal: Journal,
        keys: Option<&dyn RingAccess>,
    ) -> Result<Moved, MoveError> {
        let vault = journal.vault()?;
        let Some(keys) = keys else {
            return Ok(journal.moved(Outcome::Waiting));
        };
        if !self.locked.has_confirmed_ring(&vault, keys)? {
            return Ok(journal.moved(Outcome::Waiting));
        }
        let note = match self.locked.read_lent(keys, &vault, &journal.locked, "") {
            Ok(note) if note.version == journal.sealed => note,
            // Edited or deleted meanwhile: the locked note stays as it is, and so does a file that
            // was written already.
            Ok(_) | Err(LockedError::UnknownNote) => {
                self.drop_record(&journal)?;
                return Ok(journal.moved(Outcome::BothKept));
            }
            Err(error) => return Err(error.into()),
        };
        self.write_back(journal, &note)
    }

    /// Gives a move up that cannot go on, at the person's word: nothing more is deleted, a file
    /// with a hidden name gets its own back, and every copy that is left stays. Returns what is left
    /// of a note whose plaintext was deleted already; what `Places`, the reminders and the marks
    /// still know of it holds no text, and its title is forgotten.
    pub fn discard(&self, journal: &str) -> Result<Remains, MoveError> {
        let _run = self.run()?;
        let journal = self
            .journals()?
            .0
            .into_iter()
            .find(|found| found.name == journal)
            .ok_or(LockedError::UnknownNote)?;
        let mut remains = Remains::default();
        match (journal.way, journal.phase) {
            (Way::Lock, Phase::Removed | Phase::Cleaned) => {
                let (trash, temps) = self
                    .service
                    .store()
                    .left_in_scope(journal.plain(), &journal.trash)?;
                // The settings may name it still. A failure must not hold the giving up.
                if let Some(title) = &journal.title {
                    if let Err(error) = self.places.forget_title(title) {
                        eprintln!("hangar-note: a title was not forgotten: {}", error.kind());
                    }
                }
                let versions = self
                    .service
                    .history()
                    .count(&journal.scope, &journal.note)?;
                remains = Remains {
                    versions,
                    trash,
                    temps,
                };
            }
            // A plain note again; only sealed versions of the locked one are left.
            (Way::Unlock, Phase::Removed | Phase::Cleaned) => {
                remains.versions = self
                    .service
                    .history()
                    .count(&scope_of(&journal.vault()?), &journal.locked)?;
            }
            (Way::Lock, Phase::Prepared | Phase::Checked) => {
                self.service
                    .store()
                    .put_plain_back(journal.plain(), &journal.hidden)?;
                self.unmark(&journal)?;
            }
            (Way::Unlock, Phase::Checked) => {
                let vault = journal.vault()?;
                let back = self.locked.remove_live(
                    &vault,
                    &journal.locked,
                    &journal.sealed,
                    &journal.hidden,
                    || Ok::<_, MoveError>(false),
                );
                // A vault that is gone or may not be written, an old one above all, would hold the
                // move forever. Nothing is lost if the sealed file has its own name, or the plain
                // note is there: edited since, its text is the newer one.
                if let Err(error) = back {
                    let named = matches!(self.locked.is_hidden(&vault, &journal.hidden), Ok(false));
                    if !named && !self.is_readable(&journal) {
                        return Err(error);
                    }
                }
            }
            (Way::Unlock, Phase::Prepared) => {}
        }
        self.drop_record(&journal)?;
        Ok(remains)
    }

    /// Whether the plain note is in the list and opens, whatever its name and text are by now.
    fn is_readable(&self, journal: &Journal) -> bool {
        let store = self.service.store();
        store
            .folder_for_key(&journal.scope)
            .is_some_and(|folder| store.read_note_versioned(&folder, &journal.note).is_ok())
    }

    // ----- Plaintext that comes back ---------------------------------------------------------------

    /// Plain notes that were locked here and are in the list again: another computer or a program
    /// with the note still open wrote them. For a notice; nothing is deleted.
    pub fn reappeared(&self) -> Result<Vec<NoteKey>, MoveError> {
        let away = self.away();
        let (running, _) = self.journals()?;
        let mut found: Vec<NoteKey> = self
            .service
            .store()
            .listed_ids()?
            .unwrap_or_default()
            .into_iter()
            .filter(|(scope, id)| {
                away.is_marked(scope, id)
                    && !running.iter().any(|journal| {
                        // The plaintext of these is still where it was.
                        journal.phase < Phase::Removed
                            && journal.scope == *scope
                            && journal.note == *id
                    })
            })
            .map(|(scope, id)| NoteKey { scope, id })
            .collect();
        found.sort();
        Ok(found)
    }

    /// The person keeps the plain note that came back: it counts as any other again.
    pub fn accept_plain(&self, note: &NoteKey) -> Result<(), MoveError> {
        Ok(self
            .away()
            .unmark(&note.scope, &note.id)
            .map_err(LockedError::io("the mark of a locked note"))?)
    }
}

struct Traces {
    trash: Vec<DeletedCopy>,
    reminders: Vec<String>,
    links: usize,
    images: usize,
}
