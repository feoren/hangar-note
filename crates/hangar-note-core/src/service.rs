//! The notes service: Hangar's private notes (`notes.rs`) together with Hangar Note's own data
//! about them (`meta.rs`). Commands, the local channel and the windows call this; it holds the
//! rules that join both, and no Tauri types.
//!
//! - A note's color comes from `meta.json`; a note without an entry is Lemon.
//! - "On the desktop" is the `open` flag of its entry: then the note has a sticky window, and that
//!   window is its only editor (ADR 0002, phase 1: one editor per note at any time).
//! - Notes created in this run with a provisional title ("Note 3") are *auto titled*: their title
//!   follows the first line until the person renames them, and one left empty goes to the trash
//!   (Hangar's quick note).
//! - A note's categories come from `categories.json` (ADR 0011): kept through the trash, carried
//!   over to a new ID on restore, cleaned up once their note is gone. They change only while the
//!   notes can be written.
//! - Pins and the note of the day come from `marks.json`, the person's templates from
//!   `templates.json` (ADR 0015): Hangar Note's own files, changed by the same rules as the
//!   categories. So does the note of a project's branch (ADR 0027), found by the branch git's own
//!   files name (`branch.rs`).
//! - Open tasks and links between notes (ADR 0016) live in the notes' own text: ticking a task
//!   and rewriting a link after a rename go through [`NotesService::write`] with the version the
//!   text was read with, so nothing is ever written over a change made meanwhile.
//! - Earlier versions of a note (ADR 0019) live in Hangar Note's data folder (`history.rs`): every
//!   write keeps the text it replaces when the rules say so, a read keeps a change from outside,
//!   and bringing one back is a write like any other, with the text before it kept first.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use serde::{Deserialize, Serialize, Serializer};

mod bulk;
mod cleanup;
mod inbox;
mod restructure;
mod snooze;
pub use bulk::{
    inbox_deleted, merge_codes, way, BulkChange, NoteTarget, Outcomes, Way, MAX_BULK_NOTES,
};
pub use cleanup::{CleanupNote, CleanupScan, CleanupTarget, STALE_DAYS};
pub use inbox::{appended_text, Appended, NewInbox};
pub use restructure::{MergeSource, Merged, Split, LEAVES_FILES_CODE, TOO_MANY_CODE};

use crate::branch::{branch_title, read_head, valid_branch, Head};
use crate::capture;
use crate::categories::{Category, CategoryError, CategoryStore, DeletedCategory};
use crate::fsio::{lock, now_ms};
use crate::history::{HistoryError, HistoryStore, HistorySummary, VersionKind, VersionRow};
use crate::images::without_images_cut;
use crate::images::{self, ImageData, ImageKind, ImageName};
use crate::links::{self, Candidate};
use crate::locked::moves::under_way;
use crate::locked::steps::io_step;
use crate::marks::{valid_day, MarkError, MarkStore, Marks, Snooze};
use crate::meta::{CardPlace, MetaError, MetaStore, NoteColor, NoteLook};
use crate::notes::away::{Gone, PlainFile};
use crate::notes::{
    check_id, excerpt, folder_key, validate_title, FolderInfo, NoteFolder, NotesError, NotesStore,
    ScanRead, SearchHit, GENERAL_KEY, MAX_NOTE_BYTES, MAX_SCOPES, MAX_SCOPE_NOTES,
};
use crate::opened::{self, OpenedStore};
use crate::program::ProgramName;
use crate::recur;
use crate::reminders::StateStore;
use crate::saved_searches::{DeletedSearch, SavedSearch, SearchError, SearchStore, MAX_UNDO};
use crate::sets::{self, Applied, SetNote};
use crate::tasks;
use crate::templates::{
    name_from_title, DeletedTemplate, DeletedTemplateRef, TemplateError, TemplateStore,
    TemplateView, MAX_TEMPLATE_BYTES,
};
use crate::thumbs::{self, ThumbStore};
use crate::ui::tabs;
use data_encoding::BASE64;

/// Deleted templates kept for "Undo" in memory; older ones can no longer be undone.
const MAX_DELETED_TEMPLATES: usize = 20;

/// Bytes of each note the list carries for its excerpt and checklist progress.
pub const PREVIEW_BYTES: usize = 16 * 1024;
/// At most this many notes per `excerpts` answer.
pub const MAX_EXCERPTS: usize = 200;

/// At most this many open tasks in one answer of [`NotesService::open_tasks`] (ADR 0016).
pub const MAX_OPEN_TASKS: usize = 1000;
/// At most this many open tasks of one note in that answer.
pub const MAX_TASKS_PER_NOTE: usize = 200;
/// At most this many notes in [`NotesService::note_titles`]: four full scopes and more.
pub const MAX_LINK_TARGETS: usize = 20_000;
/// At most this many notes in one answer of [`NotesService::backlinks`] (ADR 0024).
pub const MAX_BACKLINKS: usize = 200;

/// At most this many bytes in [`LinkCache`] (security review M1). The notes folder is untrusted
/// and the scan's read budget counts only files read, not those answered from the cache, so
/// without a bound every look could add up to its full budget. A note in the cache costs its keys,
/// its file state and its targets, a few hundred bytes for a usual note: 8 MiB keeps the links of
/// thousands of notes, while one note can take at most about 1 MiB of it
/// ([`links::MAX_TARGETS_PER_NOTE`] targets of up to 200 characters).
const MAX_LINK_CACHE_BYTES: usize = 8 * 1024 * 1024;

/// A scope key and note ID.
type NoteAt = (String, String);

/// The notes a task scan found, and whether it read all of them.
#[derive(Debug)]
pub(crate) struct TaskScan {
    pub found: HashSet<NoteAt>,
    pub complete: bool,
}

/// What a note linked to when its file was in the state `stamp`.
#[derive(Debug)]
struct CachedLinks {
    stamp: String,
    targets: Box<[String]>,
    /// What this entry counts against [`LinkCache::limit`].
    bytes: usize,
}

/// What each note links to, by scope key and note ID: the state of its file when it was read
/// ([`crate::watch::state_of`]) and its link targets ([`links::link_targets`]). Bounded by
/// bytes; a note that no longer fits is not kept, so it is read again on the next look, which
/// costs time but never memory.
#[derive(Debug)]
struct LinkCache {
    entries: HashMap<NoteAt, CachedLinks>,
    /// The sum of the entries' `bytes`.
    bytes: usize,
    limit: usize,
}

impl Default for LinkCache {
    fn default() -> Self {
        Self::with_limit(MAX_LINK_CACHE_BYTES)
    }
}

impl LinkCache {
    fn with_limit(limit: usize) -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            limit,
        }
    }

    /// Whether the note `at`, its file in state `stamp`, links to `wanted`; `None` when its links
    /// for that state are not kept.
    fn links_to(&self, at: &NoteAt, stamp: &str, wanted: &str) -> Option<bool> {
        let entry = self.entries.get(at).filter(|entry| entry.stamp == stamp)?;
        Some(entry.targets.iter().any(|target| target == wanted))
    }

    /// Keeps `targets` for the note `at` in state `stamp` in place of what was kept for it, if
    /// the cache has room.
    fn insert(&mut self, at: NoteAt, stamp: &str, targets: Vec<String>) {
        self.remove(&at);
        // Approximately what the entry holds in memory: the strings' bytes and headers, the
        // boxed slice and the map's key and value, so many tiny entries count too.
        let bytes = at.0.len()
            + at.1.len()
            + stamp.len()
            + targets
                .iter()
                .map(|target| target.len() + std::mem::size_of::<String>())
                .sum::<usize>()
            + std::mem::size_of::<NoteAt>()
            + std::mem::size_of::<CachedLinks>();
        if self.bytes.saturating_add(bytes) > self.limit {
            return;
        }
        self.bytes += bytes;
        self.entries.insert(
            at,
            CachedLinks {
                stamp: stamp.to_owned(),
                targets: targets.into_boxed_slice(),
                bytes,
            },
        );
    }

    fn remove(&mut self, at: &NoteAt) {
        if let Some(entry) = self.entries.remove(at) {
            self.bytes -= entry.bytes;
        }
    }

    /// Drops the entries of notes not in `seen`: gone, in the trash or past the scan's budget.
    fn retain_seen(&mut self, seen: &HashSet<NoteAt>) {
        let mut freed = 0;
        self.entries.retain(|at, entry| {
            let keep = seen.contains(at);
            if !keep {
                freed += entry.bytes;
            }
            keep
        });
        self.bytes -= freed;
    }
}

/// What the notes area receives when it tries to write a note that sits on the desktop.
pub const ON_DESKTOP_CODE: &str = "on-desktop";
/// What a sticky note receives when it writes a note that is no longer on the desktop.
pub const NOT_OPEN_CODE: &str = "not-open";

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error(transparent)]
    Notes(#[from] NotesError),
    #[error(transparent)]
    Meta(#[from] MetaError),
    #[error(transparent)]
    Categories(#[from] CategoryError),
    #[error(transparent)]
    Marks(#[from] MarkError),
    #[error(transparent)]
    Templates(#[from] TemplateError),
    #[error(transparent)]
    Searches(#[from] SearchError),
    #[error(transparent)]
    History(#[from] HistoryError),
    /// The note sits on the desktop: its sticky note is its only editor.
    #[error("The note sits on the desktop; its sticky note is its editor")]
    OnDesktop,
    /// A sticky note wrote after it was taken off the desktop.
    #[error("The note is no longer on the desktop")]
    NotOpen,
    /// The line to tick is no task of the note as it was read (ADR 0016).
    #[error("The line is no task")]
    NotATask,
    /// The project folder lies in no repository that can be read (ADR 0027).
    #[error("The project folder is in no readable repository")]
    NoRepository,
    /// One failure that several notes of an action on many share (ADR 0055): its code. The cause
    /// was logged where it happened.
    #[error("The notes could not be changed: {0}")]
    Shared(&'static str),
}

impl ServiceError {
    /// The fixed code of every variant (security review B4).
    pub fn code(&self) -> &'static str {
        match self {
            Self::Notes(error) => error.code(),
            Self::Meta(error) => error.code(),
            Self::Categories(error) => error.code(),
            Self::Marks(error) => error.code(),
            Self::Templates(error) => error.code(),
            Self::Searches(error) => error.code(),
            Self::History(error) => error.code(),
            Self::OnDesktop => ON_DESKTOP_CODE,
            Self::NotOpen => NOT_OPEN_CODE,
            Self::NotATask | Self::NoRepository => crate::notes::INVALID_CODE,
            Self::Shared(code) => code,
        }
    }
}

impl Serialize for ServiceError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// Which editor writes a note (ADR 0002, phase 1: one editor per note at any time).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Editor {
    /// The notes area: only while the note is not on the desktop.
    Hub,
    /// The note's sticky window: only while the note is on the desktop.
    Sticky,
    /// An append to the inbox (ADR 0068): wherever the note is; its editors merge it.
    Backend,
}

/// One row of the notes list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteRow {
    pub folder_key: String,
    pub path: Option<PathBuf>,
    pub id: String,
    pub title: String,
    pub updated_at: Option<u64>,
    pub order: u32,
    pub color: NoteColor,
    pub on_desktop: bool,
    /// The IDs of its categories, in their order (ADR 0011).
    pub categories: Vec<String>,
    /// Pinned to the top of the list (ADR 0015).
    pub pinned: bool,
    /// In the archive (ADR 0032): only the archive's list answers rows that say so.
    pub archived: bool,
    /// The inbox note (ADR 0068).
    pub inbox: bool,
    /// Put away until a day, or back from that (ADR 0074).
    pub snooze: Option<Snooze>,
    /// The sign before its title (ADR 0079).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<&'static str>,
    /// The first [`PREVIEW_BYTES`] of the content, an image as its alternative text (ADR 0038).
    pub preview: String,
    /// Where its card lies in the paper look, if it was placed by hand (ADR 0039).
    pub card: Option<CardPlace>,
    /// The address of the first image of the start of the text (ADR 0080), for its thumbnail.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

/// Which notes of a scope a list holds (ADR 0032).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArchiveView {
    /// The normal list: not the archived ones.
    Hide,
    /// The archive's list: only the archived ones.
    Only,
}

impl ArchiveView {
    fn shows(self, archived: bool) -> bool {
        archived == (self == Self::Only)
    }
}

/// A search hit with its color, for the color filter.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HitRow {
    #[serde(flatten)]
    pub hit: SearchHit,
    pub color: NoteColor,
    pub on_desktop: bool,
    pub categories: Vec<String>,
    pub pinned: bool,
    /// In the archive (ADR 0032): a search still finds it and says so.
    pub archived: bool,
    /// As [`NoteRow::inbox`].
    pub inbox: bool,
    /// As [`NoteRow::card`].
    pub card: Option<CardPlace>,
    /// As in [`NoteRow`].
    pub snooze: Option<Snooze>,
    /// The sign before its title (ADR 0079).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<&'static str>,
}

/// One note's card place to set, or to forget with `null` (ADR 0039).
#[derive(Debug, Clone, Deserialize)]
pub struct CardChange {
    pub folder: NoteFolder,
    pub id: String,
    /// A [`CardPlace`] or `null`. Checked by [`NotesService::set_cards`], so a wrong one answers with
    /// the fixed code; a call without the field is refused, never taken for `null`.
    pub card: serde_json::Value,
}

/// What `create_today` answers (ADR 0015): the note of the day, and whether it was there already
/// (made meanwhile elsewhere, or found by its title), so the notes area never writes its draft
/// over it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TodayCreated {
    pub note: OpenedNote,
    pub existed: bool,
}

/// The note of a day as the notes area finds it (ADR 0015), in General.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TodayNote {
    pub id: String,
    pub on_desktop: bool,
}

/// The branch a project folder has checked out (ADR 0027), as the notes area shows it: the name
/// checked by `branch::valid_branch`, and the title its note has (`branch::branch_title`), which is
/// also what the window shows of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectBranch {
    pub branch: String,
    pub title: String,
}

/// A branch's note where it lives: the project of the worktree it was made in, which may be
/// another worktree of the same repository than the one shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchNote {
    pub path: PathBuf,
    pub id: String,
    pub on_desktop: bool,
}

/// What looking for the note of a project's branch found: the branch, and its note if there is one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchLookup {
    #[serde(flatten)]
    pub branch: ProjectBranch,
    pub note: Option<BranchNote>,
}

/// What `create_branch` answers: the branch's note, and whether it was there already, so the
/// notes area never writes its draft over it (as [`TodayCreated`]).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchCreated {
    pub note: OpenedNote,
    pub existed: bool,
}

/// A note with everything an editor needs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedNote {
    /// The sign before its title (ADR 0079).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<&'static str>,
    pub folder_key: String,
    pub path: Option<PathBuf>,
    pub id: String,
    pub title: String,
    pub text: String,
    /// The file's version when `text` was read; an editor hands it back as `expected` on its next
    /// write (security review B8). Opaque.
    pub version: String,
    pub color: NoteColor,
    pub on_desktop: bool,
    /// In the archive (ADR 0032).
    pub archived: bool,
    /// Put away until a day, or back from that (ADR 0074).
    pub snooze: Option<Snooze>,
    pub on_top: bool,
    /// The sticky note turns see-through while not in use (ADR 0018).
    pub see_through: bool,
    /// The sticky note shows only while its project is active in Hangar (ADR 0028); never for a
    /// note of the private notes.
    pub project_only: bool,
    /// The program its sticky note is pinned to (ADR 0052); left out without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_program: Option<ProgramName>,
    /// The title follows the first line (a provisional title given in this run).
    pub auto_titled: bool,
}

/// A deleted note as "Recently deleted" shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashRow {
    pub folder_key: String,
    pub path: Option<PathBuf>,
    pub id: String,
    pub title: String,
    pub deleted_at: Option<u64>,
    pub color: NoteColor,
}

/// An open task of a note (ADR 0016).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRow {
    /// The 0-based line in the note's text as it was read.
    pub line: usize,
    pub text: String,
    /// The task's due date as `YYYY-MM-DD` (ADR 0036), `None` without one.
    pub due: Option<String>,
    /// The time as `HH:MM` and the repeat word without its `@` (ADR 0046).
    pub time: Option<String>,
    pub repeat: Option<String>,
}

/// What ticking a task wrote ([`NotesService::tick_task`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskWritten {
    pub version: String,
    /// The text before, for "Undo"; only when a repeating task got its next turn (ADR 0046).
    pub previous: Option<String>,
    /// The next turn's date.
    pub next: Option<String>,
}

/// A note with its open tasks, as the list of open tasks groups them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskNote {
    /// The sign before its title (ADR 0079).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<&'static str>,
    pub folder_key: String,
    pub path: Option<PathBuf>,
    pub id: String,
    pub title: String,
    /// The version of the text the tasks were found in; a tick hands it back (`expected`).
    pub version: String,
    pub updated_at: Option<u64>,
    pub color: NoteColor,
    pub on_desktop: bool,
    pub tasks: Vec<TaskRow>,
}

/// The open tasks of some scopes, newest note first.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenTasks {
    pub notes: Vec<TaskNote>,
    /// Not every note or task is in it: the limits of one answer were reached.
    pub cut: bool,
}

/// A note that has open tasks, named for the `has:tasks` filter (ADR 0025).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskNoteRef {
    pub folder_key: String,
    pub id: String,
}

/// The notes of some scopes that have an open task, archived ones included (the filter may be
/// combined with `is:archived`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskNotes {
    pub notes: Vec<TaskNoteRef>,
    /// Not every note was read: the limits of a search were reached, or a newer ask replaced this
    /// one.
    pub cut: bool,
}

/// A note a link can name (ADR 0016): the fields the notes area needs to resolve and complete a
/// link, nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkTarget {
    pub folder_key: String,
    pub path: Option<PathBuf>,
    pub id: String,
    pub title: String,
    pub updated_at: Option<u64>,
}

/// What a rename did to the links in other notes (ADR 0016): how many notes now name the new
/// title, and how many still name the old one because they could not be written (changed
/// meanwhile, on the desktop, or a title that cannot stand in a link).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Renamed {
    pub relinked: usize,
    pub skipped: usize,
}

/// What `create_linked` answers: the note, and whether one of that title was there already.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedNote {
    pub note: OpenedNote,
    pub existed: bool,
}

/// A note's earlier versions with its text as it is now (ADR 0019), for the notes area's page.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteVersions {
    pub title: String,
    /// The note's text now and its version: bringing a version back hands this one back as
    /// `expected`, so a change made meanwhile is refused with `changed`.
    pub text: String,
    pub version: String,
    pub on_desktop: bool,
    /// New versions are kept (the setting, and a data folder that allows it).
    pub enabled: bool,
    /// Newest first; those that hold exactly the text now are marked `same`.
    pub versions: Vec<VersionRow>,
}

/// A note's start for Hangar (`excerpts` route).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Excerpt {
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub updated_at: Option<u64>,
}

/// A note, named by scope key and ID: what sticky windows and `meta.json` know.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct NoteKey {
    pub scope: String,
    pub id: String,
}

/// A test's callback inside [`NotesService::write`].
#[cfg(test)]
pub struct TestHook(pub std::sync::Arc<dyn Fn() + Send + Sync>);

#[cfg(test)]
impl std::fmt::Debug for TestHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TestHook")
    }
}

#[derive(Debug)]
pub struct NotesService {
    store: NotesStore,
    meta: MetaStore,
    categories: CategoryStore,
    marks: MarkStore,
    templates: TemplateStore,
    /// Saved searches (ADR 0061); `None` unless [`Self::with_saved_searches`] gives a file.
    searches: Option<SearchStore>,
    /// The small pictures of the list (ADR 0080); none without a data folder.
    thumbs: Option<ThumbStore>,
    /// Deleted saved searches, for "Undo": a window names one by its ID.
    deleted_searches: Mutex<Vec<DeletedSearch>>,
    /// The day each note was last opened (ADR 0073); `None` unless [`Self::with_opened`] gives a
    /// file.
    opened: Option<OpenedStore>,
    /// The number of the latest [`Self::cleanup_scan`]; an older one stops.
    cleanup_generation: AtomicU64,
    /// Earlier versions of the notes (ADR 0019); off unless [`Self::with_history`] gives a folder.
    /// Shared with the shared notes, whose versions live in the same tree (ADR 0023).
    history: Arc<HistoryStore>,
    auto_titled: Mutex<HashSet<NoteKey>>,
    /// New notes nothing was ever written into (ADR 0012): deleted, they go without the trash.
    /// Never wider than [`Self::auto_titled`]; in memory, and found again by [`Self::readopt_blank`]
    /// after a restart.
    blank: Mutex<HashSet<NoteKey>>,
    /// Notes of the day (ADR 0015) and notes of a branch (ADR 0027) made in this run: one still
    /// empty when the app quits goes, as an empty new note does (ADR 0012, R1). Not auto titled:
    /// their title stays the date or the branch.
    new_marked: Mutex<HashSet<NoteKey>>,
    /// Deleted templates with their unknown fields, for "Undo" (security review N1): a window
    /// names one by its ID and never hands a template back.
    deleted_templates: Mutex<Vec<DeletedTemplate>>,
    /// "One editor per note" made atomic (security review B2): writing a note's text and checking
    /// or changing whether it is on the desktop happen under this one lock, so no write of the
    /// notes area lands after its note went onto the desktop, and none of a sticky note after it
    /// left. One lock for all notes: an editor writes a note in milliseconds, and the windows
    /// write one at a time anyway.
    editors: Mutex<()>,
    /// One append to the inbox at a time, so two quick ones never make two inboxes.
    inbox_appends: Mutex<()>,
    /// What "Undo" of the last splits and merges needs (ADR 0075); a window names one by number.
    receipts: Mutex<restructure::Receipts>,
    /// Splitting, merging and locking a note never run at once. Taken before every other lock of
    /// this service.
    restructuring: Mutex<()>,
    /// What `reminders.json` keeps, told when tasks move into another note.
    reminded: OnceLock<Arc<StateStore>>,
    /// The links of every note as last read (ADR 0024), so [`Self::backlinks`] reads only the
    /// notes changed since. In memory for this run, at most [`MAX_LINK_CACHE_BYTES`].
    link_cache: Mutex<LinkCache>,
    /// The number of the latest [`Self::backlinks`] look. The notes area asks anew on every note
    /// it opens and drops the answers it no longer needs, so a look that a newer one replaced
    /// stops at its next note instead of reading on (each look reads up to the search's budget).
    backlinks_generation: AtomicU64,
    /// The number of the latest [`Self::notes_with_open_tasks`] ask of the notes area, and of the
    /// latest `has:tasks` look of the quick search: the same rule as for backlinks, so a scan a
    /// newer one replaced stops at its next note. Apart, so one window never cancels the other.
    task_scan_generation: AtomicU64,
    quick_task_generation: AtomicU64,
    /// The number of the latest [`Self::search_with`] of the notes area, so a `has:tasks` search
    /// that a newer one replaced stops at its next file.
    search_generation: AtomicU64,
    /// Tests only: called between the notes area's editor check and its write, so a test can
    /// put the switch onto the desktop exactly there (B2).
    #[cfg(test)]
    after_hub_check: Option<TestHook>,
    /// Tests only: called at every step of a [`Self::backlinks`] scan, so a test can count the
    /// files read and start a newer look in the middle of one.
    #[cfg(test)]
    backlinks_step: Option<BacklinksHook>,
}

/// A step of a [`NotesService::backlinks`] scan, for [`BacklinksHook`].
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BacklinksStep {
    /// A note is looked at, before the scan checks whether a newer look replaced it.
    Visit,
    /// A note's file is about to be read: its links for the file's state are not kept.
    Read,
}

/// What a [`BacklinksHook`] calls: the service, the note and the step.
#[cfg(test)]
pub type BacklinksFn =
    dyn Fn(&NotesService, &crate::notes::ListedNote, BacklinksStep) + Send + Sync;

/// Tests only: see [`NotesService::backlinks_step`].
#[cfg(test)]
#[derive(Clone)]
pub struct BacklinksHook(pub Arc<BacklinksFn>);

#[cfg(test)]
impl std::fmt::Debug for BacklinksHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BacklinksHook")
    }
}

impl NotesService {
    pub fn new(
        store: NotesStore,
        meta: MetaStore,
        categories: CategoryStore,
        marks: MarkStore,
        templates: TemplateStore,
    ) -> Self {
        Self {
            store,
            meta,
            categories,
            marks,
            templates,
            searches: None,
            thumbs: None,
            deleted_searches: Mutex::default(),
            opened: None,
            cleanup_generation: AtomicU64::new(0),
            history: Arc::new(HistoryStore::off()),
            auto_titled: Mutex::default(),
            blank: Mutex::default(),
            new_marked: Mutex::default(),
            deleted_templates: Mutex::default(),
            editors: Mutex::default(),
            inbox_appends: Mutex::default(),
            receipts: Mutex::default(),
            restructuring: Mutex::default(),
            reminded: OnceLock::new(),
            link_cache: Mutex::default(),
            backlinks_generation: AtomicU64::new(0),
            task_scan_generation: AtomicU64::new(0),
            quick_task_generation: AtomicU64::new(0),
            search_generation: AtomicU64::new(0),
            #[cfg(test)]
            after_hub_check: None,
            #[cfg(test)]
            backlinks_step: None,
        }
    }

    /// The service keeping earlier versions in `history` (ADR 0019).
    #[must_use]
    pub fn with_history(mut self, history: HistoryStore) -> Self {
        self.history = Arc::new(history);
        self
    }

    /// The service keeping the thumbnails of the list in `thumbs` (ADR 0080).
    #[must_use]
    pub fn with_thumbnails(mut self, thumbs: ThumbStore) -> Self {
        self.thumbs = Some(thumbs);
        self
    }

    /// The small picture of a private note's image (ADR 0080), `address` being the one its row
    /// named. `None` for an image that cannot be read, which shows nothing.
    ///
    /// The note's text is not read for this: that reconciles the whole scope under the store's
    /// lock, which a list full of pictures would do over and over.
    pub fn thumbnail(
        &self,
        folder: &NoteFolder,
        id: &str,
        address: &str,
    ) -> Result<Option<ImageData>, ServiceError> {
        let key = Self::key(folder, id)?;
        let (Some(thumbs), Some(image)) = (&self.thumbs, ImageName::parse(address)) else {
            return Ok(None);
        };
        let answer = |png: Vec<u8>| ImageData {
            mime: ImageKind::Png.mime(),
            data: BASE64.encode(&png),
        };
        if let Some(png) = thumbs.get(&key.scope, &key.id, &image) {
            return Ok(Some(answer(png)));
        }
        // Drawn outside the lock; handed out only if the note is still there afterwards.
        let Some(png) = images::read_bytes(&self.store, folder, &image)
            .ok()
            .and_then(|bytes| thumbs::render(image.kind(), &bytes))
        else {
            return Ok(None);
        };
        let kept = thumbs.put(&key.scope, &key.id, &image, &png, || {
            self.store
                .note_files(Some(&key.scope))
                .iter()
                .any(|note| note.id == key.id)
        });
        Ok(kept.then(|| answer(png)))
    }

    /// Whether thumbnails are kept: the person's switch for pictures in the list.
    pub fn keep_thumbnails(&self, keep: bool) {
        if let Some(thumbs) = &self.thumbs {
            thumbs.set_enabled(keep);
        }
    }

    /// The start's clean up, once: thumbnails of notes that are not listed any more, and what a
    /// crash left half written.
    pub fn sweep_thumbnails(&self) {
        if let Some(thumbs) = &self.thumbs {
            thumbs.sweep(|| match self.store.listed_ids() {
                Ok(listed) => listed,
                Err(error) => {
                    eprintln!("hangar-note: thumbnails not cleaned up: {error}");
                    None
                }
            });
        }
    }

    /// The service keeping the saved searches in `searches` (ADR 0061).
    #[must_use]
    pub fn with_saved_searches(mut self, searches: SearchStore) -> Self {
        self.searches = Some(searches);
        self
    }

    /// The service keeping the days notes were opened in `opened` (ADR 0073).
    #[must_use]
    pub fn with_opened(mut self, opened: OpenedStore) -> Self {
        self.opened = Some(opened);
        self
    }

    /// A window opened the note on `day` (the local day).
    pub fn note_opened(&self, folder: &NoteFolder, id: &str, day: &str) {
        let Some(store) = self.opened.as_ref().filter(|_| self.store.writable()) else {
            return;
        };
        if let Ok(key) = Self::key(folder, id) {
            opened::record(store, &key.scope, &key.id, day);
        }
    }

    pub fn store(&self) -> &NotesStore {
        &self.store
    }

    pub fn history(&self) -> &HistoryStore {
        &self.history
    }

    /// The store of earlier versions, for the shared notes (ADR 0023): one tree, one switch, one
    /// "Delete all" and one set of limits for both.
    pub fn history_handle(&self) -> Arc<HistoryStore> {
        Arc::clone(&self.history)
    }

    pub fn meta(&self) -> &MetaStore {
        &self.meta
    }

    pub fn categories(&self) -> &CategoryStore {
        &self.categories
    }

    pub fn marks(&self) -> &MarkStore {
        &self.marks
    }

    /// Scope key and normalized ID of a note.
    pub fn key(folder: &NoteFolder, id: &str) -> Result<NoteKey, ServiceError> {
        Ok(NoteKey {
            scope: folder_key(folder)?,
            id: check_id(id)?,
        })
    }

    pub fn look(&self, folder: &NoteFolder, id: &str) -> Result<NoteLook, ServiceError> {
        let key = Self::key(folder, id)?;
        Ok(self.meta.get(&key.scope, &key.id))
    }

    pub fn is_on_desktop(&self, folder: &NoteFolder, id: &str) -> bool {
        self.look(folder, id).is_ok_and(|look| look.open)
    }

    /// The scopes with their note counts; archived notes (ADR 0032) are not counted, as the list
    /// does not show them. A scope that holds only archived notes stays in the answer.
    pub fn list_folders(&self) -> Result<Vec<FolderInfo>, ServiceError> {
        let marks = self.marks.with(Marks::clone);
        Ok(self
            .store
            .list_folders_marked(|scope, id| marks.is_archived(scope, id))?)
    }

    /// The scopes another program changed since the last call (`watch.rs`, ADR 0005).
    pub fn outside_changes(&self) -> std::collections::BTreeSet<String> {
        self.store.outside_changes()
    }

    /// The notes of a scope as the list shows them: the archived ones (ADR 0032) are left out.
    pub fn list_notes(&self, folder: &NoteFolder) -> Result<Vec<NoteRow>, ServiceError> {
        self.list_rows(folder, ArchiveView::Hide)
    }

    /// The archived notes of a scope, as rows of the archive's list.
    pub fn list_archive(&self, folder: &NoteFolder) -> Result<Vec<NoteRow>, ServiceError> {
        self.list_rows(folder, ArchiveView::Only)
    }

    fn list_rows(
        &self,
        folder: &NoteFolder,
        view: ArchiveView,
    ) -> Result<Vec<NoteRow>, ServiceError> {
        let scope = folder_key(folder)?;
        let listed = self.store.list_with_previews(folder, PREVIEW_BYTES)?;
        self.prune_own_data(folder, &scope, &listed);
        // One look at the marks for the whole list, taken after the cleanup.
        let archive = self.marks.with(|marks| marks.archived_in(&scope));
        Ok(listed
            .into_iter()
            .filter(|(info, _)| view.shows(archive.contains(&info.id)))
            .map(|(info, preview)| {
                let look = self.meta.get(&scope, &info.id);
                NoteRow {
                    categories: self.categories.of(&scope, &info.id),
                    pinned: self.marks.with(|marks| marks.is_pinned(&scope, &info.id)),
                    archived: archive.contains(&info.id),
                    inbox: self.marks.with(|marks| marks.is_inbox(&scope, &info.id)),
                    snooze: self
                        .marks
                        .with(|marks| marks.snooze(&scope, &info.id).cloned()),
                    symbol: self.marks.with(|marks| marks.symbol(&scope, &info.id)),
                    picture: thumbs::first_image(&preview).map(|image| image.address()),
                    folder_key: scope.clone(),
                    path: folder.path.clone(),
                    id: info.id,
                    title: info.title,
                    updated_at: info.updated_at,
                    order: info.order,
                    color: look.color,
                    on_desktop: look.open,
                    preview: without_images_cut(&preview),
                    card: look.card,
                }
            })
            .collect())
    }

    /// The programs some note is pinned to (ADR 0052), for forgetting the names of the others: a
    /// note in the trash counts, one gone for good does not, and one whose scope cannot be told
    /// counts too. `None` when `meta.json` cannot be read.
    pub fn programs_in_use(&self) -> Option<HashSet<ProgramName>> {
        let mut scopes = HashMap::new();
        let used = self
            .meta
            .pinned_on_disk()?
            .into_iter()
            .filter(|(scope, id, _)| {
                scopes
                    .entry(scope.clone())
                    .or_insert_with(|| {
                        let folder = self.store.folder_for_key(scope)?;
                        self.kept_ids(&folder, scope).ok().flatten()
                    })
                    .as_ref()
                    .is_none_or(|kept| kept.contains(id))
            })
            .map(|(_, _, program)| program)
            .collect();
        Some(used)
    }

    /// The notes of a scope and its trash, and those on their way into the locked ones or back
    /// (ADR 0053), whose file may be missing for a moment or after a crash. `None`: not to be told,
    /// so nothing may be cleaned up.
    fn kept_ids(
        &self,
        folder: &NoteFolder,
        scope: &str,
    ) -> Result<Option<std::collections::BTreeSet<String>>, NotesError> {
        let Some(mut kept) = self.store.indexed_ids(folder)? else {
            return Ok(None);
        };
        // After the index: a move that begins in between has its note in there.
        let Some(data_dir) = self.history.data_dir() else {
            return Ok(Some(kept));
        };
        Ok(under_way(data_dir, scope).map(|moving| {
            kept.extend(moving);
            kept
        }))
    }

    /// Drops the memberships (ADR 0011), marks (ADR 0015) and earlier versions (ADR 0019, at most
    /// once a minute per scope) of notes the scope no longer has, in
    /// its list or its trash. Only while the notes can be written and both indexes are usable;
    /// looked at closer only when an entry names a note the list does not show. A failure is
    /// logged, never the list's.
    fn prune_own_data(
        &self,
        folder: &NoteFolder,
        scope: &str,
        listed: &[(crate::notes::NoteInfo, String)],
    ) {
        // Also those of notes another program deleted, and of images taken out of a note. The
        // cache is this app's own, so also while the notes cannot be written.
        if let Some(thumbs) = &self.thumbs {
            let pictured = listed
                .iter()
                .filter_map(|(info, preview)| {
                    let image = thumbs::first_image(preview)?;
                    Some((info.id.as_str(), image.hash().to_owned()))
                })
                .collect();
            thumbs.retain(scope, &pictured);
        }
        if !self.store.writable() {
            return;
        }
        let shown: HashSet<&str> = listed.iter().map(|(info, _)| info.id.as_str()).collect();
        let categories = self.categories.has_others(scope, &shown);
        let marks = self.marks.with(|marks| marks.has_others(scope, &shown));
        let history = self
            .history
            .has_others(scope, &shown, std::time::Instant::now());
        let opened = self
            .opened
            .as_ref()
            .is_some_and(|store| store.with(|opened| opened.has_others(scope, &shown)));
        if !categories && !marks && !history && !opened {
            return;
        }
        let kept = match self.kept_ids(folder, scope) {
            Ok(Some(kept)) => kept,
            Ok(None) => return,
            Err(error) => {
                eprintln!("hangar-note: own data not cleaned up: {error}");
                return;
            }
        };
        if categories {
            if let Err(error) = self.categories.prune(scope, &kept) {
                eprintln!("hangar-note: categories not cleaned up: {error}");
            }
        }
        if marks {
            let pruned = self.marks.change(|data| {
                data.prune(scope, &kept);
                Ok::<_, MarkError>(())
            });
            if let Err(error) = pruned {
                eprintln!("hangar-note: marks not cleaned up: {error}");
            }
        }
        if let Some(store) = self.opened.as_ref().filter(|_| opened) {
            let pruned = store.change(|data| {
                data.prune(scope, &kept);
                Ok::<_, crate::docfile::DocIo>(())
            });
            if let Err(error) = pruned {
                eprintln!("hangar-note: opening days not cleaned up: {error}");
            }
        }
        if history {
            // A note gone for good, out of the list and the trash, takes its versions along.
            if let Err(error) = self.history.prune(scope, &kept) {
                eprintln!("hangar-note: earlier versions not cleaned up: {error}");
            }
        }
    }

    /// Categories change only while the notes can be written (ADR 0011, read only).
    fn check_writable(&self) -> Result<(), ServiceError> {
        if self.store.writable() {
            Ok(())
        } else {
            Err(NotesError::ReadOnly.into())
        }
    }

    /// The categories as the file holds them now.
    pub fn list_categories(&self) -> Vec<Category> {
        self.categories.refresh()
    }

    pub fn create_category(
        &self,
        name: &str,
        color: Option<NoteColor>,
    ) -> Result<Category, ServiceError> {
        self.check_writable()?;
        Ok(self.categories.create(name, color)?)
    }

    pub fn update_category(
        &self,
        id: &str,
        name: Option<&str>,
        color: Option<NoteColor>,
    ) -> Result<Category, ServiceError> {
        self.check_writable()?;
        Ok(self.categories.update(id, name, color)?)
    }

    pub fn move_category(&self, id: &str, to: usize) -> Result<Vec<Category>, ServiceError> {
        self.check_writable()?;
        Ok(self.categories.move_to(id, to)?)
    }

    pub fn delete_category(&self, id: &str) -> Result<DeletedCategory, ServiceError> {
        self.check_writable()?;
        Ok(self.categories.delete(id)?)
    }

    pub fn restore_category(&self, deleted: &DeletedCategory) -> Result<Category, ServiceError> {
        self.check_writable()?;
        Ok(self.categories.restore(deleted)?)
    }

    /// Files a note in a category (`member`) or takes it out; answers its categories. Only a note
    /// that exists is filed.
    pub fn set_note_category(
        &self,
        folder: &NoteFolder,
        id: &str,
        category: &str,
        member: bool,
    ) -> Result<Vec<String>, ServiceError> {
        self.check_writable()?;
        let key = Self::key(folder, id)?;
        if member {
            self.store.title(folder, &key.id)?;
        }
        Ok(self
            .categories
            .set_member(&key.scope, &key.id, category, member)?)
    }

    /// Not counted by [`Self::search_with`]'s generation: the local channel searches through here, and
    /// it must never cancel (or be cancelled by) the notes area's search.
    ///
    /// The channel's answers leave the app, so the text of images stays out of them (ADR 0051).
    pub fn search(&self, query: &str) -> Result<Vec<HitRow>, ServiceError> {
        self.rows_of(self.store.search_written(query)?)
    }

    /// As [`Self::search`]; with `has_tasks` only notes with an open task are kept, decided where
    /// the search reads each note and before the hits are cut to the store's limit, so a note
    /// with a task is found however many others hold the text (`has:tasks`, ADR 0025). A newer
    /// notes-area search stops an older one at its next file (the older one answers no hits, and
    /// the window has dropped its answer already).
    pub fn search_with(&self, query: &str, has_tasks: bool) -> Result<Vec<HitRow>, ServiceError> {
        let generation = self.search_generation.fetch_add(1, Ordering::Relaxed) + 1;
        let hits = self.store.search_where(
            query,
            || self.search_generation.load(Ordering::Relaxed) != generation,
            |content| !has_tasks || tasks::has_open_task(content),
        )?;
        self.rows_of(hits)
    }

    fn rows_of(&self, hits: Vec<SearchHit>) -> Result<Vec<HitRow>, ServiceError> {
        Ok(hits
            .into_iter()
            .map(|hit| {
                let look = self.meta.get(&hit.folder_key, &hit.id);
                HitRow {
                    categories: self.categories.of(&hit.folder_key, &hit.id),
                    pinned: self
                        .marks
                        .with(|marks| marks.is_pinned(&hit.folder_key, &hit.id)),
                    archived: self
                        .marks
                        .with(|marks| marks.is_archived(&hit.folder_key, &hit.id)),
                    inbox: self
                        .marks
                        .with(|marks| marks.is_inbox(&hit.folder_key, &hit.id)),
                    snooze: self
                        .marks
                        .with(|marks| marks.snooze(&hit.folder_key, &hit.id).cloned()),
                    symbol: self
                        .marks
                        .with(|marks| marks.symbol(&hit.folder_key, &hit.id)),
                    hit,
                    color: look.color,
                    on_desktop: look.open,
                    card: look.card,
                }
            })
            .collect())
    }

    pub fn open_note(&self, folder: &NoteFolder, id: &str) -> Result<OpenedNote, ServiceError> {
        let key = Self::key(folder, id)?;
        let (text, version) = self.store.read_note_versioned(folder, &key.id)?;
        let title = self.store.title(folder, &key.id)?;
        self.noticed(&key, &text, &version);
        let look = self.meta.get(&key.scope, &key.id);
        let archived = self
            .marks
            .with(|marks| marks.is_archived(&key.scope, &key.id));
        let snooze = self
            .marks
            .with(|marks| marks.snooze(&key.scope, &key.id).cloned());
        let symbol = self.marks.with(|marks| marks.symbol(&key.scope, &key.id));
        Ok(OpenedNote {
            symbol,
            auto_titled: lock(&self.auto_titled).contains(&key),
            folder_key: key.scope,
            path: folder.path.clone(),
            id: key.id,
            title,
            text,
            version,
            color: look.color,
            on_desktop: look.open,
            archived,
            snooze,
            on_top: look.on_top,
            see_through: look.see_through,
            project_only: look.project_only && folder.path.is_some(),
            only_program: look.only_program,
        })
    }

    /// An editor saves a note: the notes area only while the note is not on the desktop
    /// ([`ServiceError::OnDesktop`]), its sticky note only while it is ([`ServiceError::NotOpen`]).
    /// With `expected`, only while the file is still at that version (`changed`). The check and
    /// the write happen under the editor lock (B2). Returns the new version.
    pub fn write(
        &self,
        editor: Editor,
        folder: &NoteFolder,
        id: &str,
        text: &str,
        expected: Option<&str>,
    ) -> Result<String, ServiceError> {
        let key = Self::key(folder, id)?;
        let editors = lock(&self.editors);
        let open = self.meta.get(&key.scope, &key.id).open;
        match (editor, open) {
            (Editor::Hub, true) => return Err(ServiceError::OnDesktop),
            (Editor::Sticky, false) => return Err(ServiceError::NotOpen),
            _ => {}
        }
        #[cfg(test)]
        if editor == Editor::Hub {
            if let Some(hook) = &self.after_hub_check {
                (hook.0)();
            }
        }
        // Under the scope lock the replaced bytes are only copied (ADR 0019, security review M1):
        // the version is written after the note, once the scope lock, the store's mutex and the
        // editor lock are free again, so Hangar never waits for Hangar Note's history.
        let mut replaced: Option<Vec<u8>> = None;
        let version = self.store.write_note_replacing(
            folder,
            &key.id,
            text,
            expected,
            |old: Option<&[u8]>| -> Result<(), ServiceError> {
                replaced = old.map(<[u8]>::to_vec);
                Ok(())
            },
        )?;
        drop(editors);
        #[cfg(test)]
        let _ = crate::locked::steps::io_step("note-saved", std::path::Path::new(&key.id));
        self.history.wrote(&key.scope, &key.id, &version);
        if !text.is_empty() {
            lock(&self.blank).remove(&key);
        }
        if let Some(old) = replaced
            .as_deref()
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
        {
            // Never waits long for `history/.lock`: a version that cannot be kept at once is
            // skipped and logged, the save stands.
            if let Err(error) = self
                .history
                .before_save(&key.scope, &key.id, old, text, now_ms())
            {
                eprintln!("hangar-note: earlier version not kept: {error}");
            }
        }
        Ok(version)
    }

    /// Puts a note onto the desktop or takes it off, under the editor lock (B2): once this
    /// returns `true`, no write of the notes area lands any more; once `false`, none of the
    /// sticky note. Returns the new look.
    pub fn set_open(&self, key: &NoteKey, open: bool) -> Result<NoteLook, ServiceError> {
        self.set_open_with(key, open, |_| {})
    }

    /// [`Self::set_open`] with further changes to the look in the same step and under the same
    /// lock, such as the first place of a new sticky note.
    pub fn set_open_with(
        &self,
        key: &NoteKey,
        open: bool,
        change: impl FnOnce(&mut NoteLook),
    ) -> Result<NoteLook, ServiceError> {
        let _editors = lock(&self.editors);
        // A note leaves its sticky window's tabs as it leaves the desktop (ADR 0043).
        if !open {
            tabs::leave(&self.meta, key, None)?;
        }
        let look = self.meta.update(&key.scope, &key.id, |look| {
            // A note that comes onto the desktop is no tab yet, whatever an old entry says.
            if open && !look.open {
                look.tabs = None;
            }
            change(look);
            look.open = open;
        })?;
        // A note on the desktop is not in the archive (ADR 0032), in the same step under the same
        // lock, so no moment shows a note that is both.
        if open {
            self.bring_back(&key.scope, &key.id);
        }
        Ok(look)
    }

    /// A captured text as a new note in `folder` (local channel `capture`, ADR 0002): the capture
    /// block (`capture.rs`) under a title that follows its first line, as a quick note's does.
    /// The note is on disk when this returns; returns its ID.
    pub fn capture(
        &self,
        folder: &NoteFolder,
        captured: &crate::capture::Captured,
        color: NoteColor,
    ) -> Result<String, ServiceError> {
        let id = self.create_with_text(folder, &captured.title, &captured.content, color)?;
        lock(&self.auto_titled).insert(Self::key(folder, &id)?);
        Ok(id)
    }

    /// A new, empty note titled "`base` N", in `color`; auto titled. Returns the note.
    pub fn create_untitled(
        &self,
        folder: &NoteFolder,
        base: &str,
        color: NoteColor,
    ) -> Result<OpenedNote, ServiceError> {
        let (id, _) = self.store.create_untitled(folder, base)?;
        let key = Self::key(folder, &id)?;
        self.meta
            .update(&key.scope, &key.id, |look| look.color = color)?;
        lock(&self.auto_titled).insert(key.clone());
        lock(&self.blank).insert(key);
        self.open_note(folder, &id)
    }

    /// [`Self::create_untitled`] put straight onto the desktop, with `place` changing its look in
    /// the same step ([`Self::set_open_with`]). The note answers as it is afterwards, so its
    /// sticky note and the notes area see it on the desktop. Returns the note and its look.
    pub fn create_untitled_on_desktop(
        &self,
        folder: &NoteFolder,
        base: &str,
        color: NoteColor,
        place: impl FnOnce(&mut NoteLook),
    ) -> Result<(OpenedNote, NoteLook), ServiceError> {
        let mut note = self.create_untitled(folder, base, color)?;
        let key = Self::key(folder, &note.id)?;
        let look = self.set_open_with(&key, true, place)?;
        note.on_desktop = look.open;
        note.on_top = look.on_top;
        note.see_through = look.see_through;
        note.project_only = look.project_only && folder.path.is_some();
        note.only_program = look.only_program;
        Ok((note, look))
    }

    /// A note with a title and text of its own (the daily review over the local channel).
    pub fn create_with_text(
        &self,
        folder: &NoteFolder,
        title: &str,
        text: &str,
        color: NoteColor,
    ) -> Result<String, ServiceError> {
        if text.len() > MAX_NOTE_BYTES {
            return Err(NotesError::TooLarge {
                size: text.len(),
                max: MAX_NOTE_BYTES,
            }
            .into());
        }
        let id = self.store.create_note(folder, title)?;
        let key = Self::key(folder, &id)?;
        self.store.write_note(folder, &id, text)?;
        self.meta
            .update(&key.scope, &key.id, |look| look.color = color)?;
        Ok(id)
    }

    /// Notes brought in by the Markdown import (ADR 0029), titles with texts, a batch at a time:
    /// made and written under one hold of the scope lock ([`NotesStore::create_notes`]). They get
    /// no entry in `meta.json`, so they show in the default color and an import of thousands of
    /// notes does not rewrite that file thousands of times. One result per note, in order.
    pub fn create_imported(
        &self,
        folder: &NoteFolder,
        notes: &[(String, String)],
    ) -> Result<Vec<Result<String, NotesError>>, ServiceError> {
        Ok(self.store.create_notes(folder, notes)?)
    }

    /// A new title. `by_person`: the person chose it, so it no longer follows the first line.
    /// Links in other notes are left as they are; [`Self::rename_relinking`] takes them along.
    pub fn rename(
        &self,
        folder: &NoteFolder,
        id: &str,
        title: &str,
        by_person: bool,
    ) -> Result<(), ServiceError> {
        let key = Self::key(folder, id)?;
        self.store.rename_note(folder, &key.id, title)?;
        if by_person {
            self.end_auto_title(&key);
        }
        Ok(())
    }

    /// A title the person chose in the notes area (ADR 0016): as [`Self::rename`] by the person,
    /// and the links that named the note by its old title name the new one ([`Self::relink`]).
    /// Only the notes area asks for this: it writes other notes, which a sticky note never may
    /// cause (security review). A title that follows the first line changes with every pause while
    /// typing and never comes here.
    pub fn rename_relinking(
        &self,
        folder: &NoteFolder,
        id: &str,
        title: &str,
    ) -> Result<Renamed, ServiceError> {
        let key = Self::key(folder, id)?;
        let old = self.store.title(folder, &key.id)?;
        let candidates = self.link_candidates()?;
        self.store.rename_note(folder, &key.id, title)?;
        self.end_auto_title(&key);
        let new = self.store.title(folder, &key.id)?;
        Ok(self.relink(&key, &old, &new, &candidates))
    }

    /// The person named the note: its title no longer follows the first line.
    fn end_auto_title(&self, key: &NoteKey) {
        lock(&self.auto_titled).remove(key);
        lock(&self.blank).remove(key);
        lock(&self.new_marked).remove(key);
    }

    /// Every listed note as a link target, with the title it has now.
    fn link_candidates(&self) -> Result<Vec<Candidate>, ServiceError> {
        Ok(self
            .store
            .note_titles(MAX_LINK_TARGETS)?
            .into_iter()
            .map(|note| Candidate {
                scope: note.scope,
                id: note.id,
                title: note.title,
                updated_at: note.updated_at,
            })
            .collect())
    }

    /// After the note `key` was renamed from `old` to `new`: every note in which `[[old]]` named
    /// that note (by the rule of `links::resolve`, on the notes as they were before the rename)
    /// is written with `[[new]]` instead. Each write goes the notes area's way with the version
    /// the text was read with, so a note changed meanwhile or on the desktop (its sticky note is
    /// its only editor) is left alone and counted as skipped; so is every such note when `new`
    /// cannot stand in a link. Read as a search reads: bounded, outside the lock.
    fn relink(&self, key: &NoteKey, old: &str, new: &str, candidates: &[Candidate]) -> Renamed {
        if links::normalize(old) == links::normalize(new) {
            return Renamed::default();
        }
        let mut named_from: HashMap<String, bool> = HashMap::new();
        let mut changes: Vec<(NoteFolder, String, String, String)> = Vec::new();
        let scanned = self.store.scan_texts(None, |note, text, version| {
            if !text.contains("[[") {
                return true;
            }
            let named = *named_from.entry(note.scope.clone()).or_insert_with(|| {
                links::resolve(old, &note.scope, candidates)
                    .is_some_and(|found| found.scope == key.scope && found.id == key.id)
            });
            if named {
                if let Some(next) = links::relink(text, old, new) {
                    let folder = NoteFolder {
                        path: note.path.clone(),
                    };
                    changes.push((folder, note.id.clone(), next, version));
                }
            }
            true
        });
        if let Err(error) = scanned {
            eprintln!("hangar-note: links not followed through a rename: {error}");
        }
        let mut renamed = Renamed::default();
        let fits = links::linkable(new);
        for (folder, id, next, version) in changes {
            if !fits {
                renamed.skipped += 1;
                continue;
            }
            match self.write(Editor::Hub, &folder, &id, &next, Some(&version)) {
                Ok(_) => renamed.relinked += 1,
                Err(error) => {
                    eprintln!("hangar-note: a link kept its old title: {}", error.code());
                    renamed.skipped += 1;
                }
            }
        }
        renamed
    }

    /// Into the trash; a new note nothing was ever written into is removed without it (ADR 0012:
    /// nothing to lose, and the trash stays free of empty notes). The sticky window, if any, is
    /// the caller's to close; its entry no longer counts as on the desktop.
    pub fn delete(&self, folder: &NoteFolder, id: &str) -> Result<(), ServiceError> {
        let key = Self::key(folder, id)?;
        let _editors = lock(&self.editors);
        self.delete_held(folder, &key)
    }

    /// The end of moving a note into the shared notes (ADR 0021): into the trash only while its
    /// file is still at `version`, the text that was copied, so a text Hangar saved meanwhile
    /// stays where it is. A note on the desktop is refused (its sticky note is its editor).
    /// Returns whether it was deleted.
    pub fn delete_unchanged(
        &self,
        folder: &NoteFolder,
        id: &str,
        version: &str,
    ) -> Result<bool, ServiceError> {
        let key = Self::key(folder, id)?;
        let _editors = lock(&self.editors);
        if self.meta.get(&key.scope, &key.id).open {
            return Err(ServiceError::OnDesktop);
        }
        if !self
            .store
            .delete_note_checked(folder, &key.id, Some(version))?
        {
            return Ok(false);
        }
        self.drop_thumbnail(&key);
        lock(&self.blank).remove(&key);
        lock(&self.auto_titled).remove(&key);
        lock(&self.new_marked).remove(&key);
        Ok(true)
    }

    /// Deletes the plaintext of a note whose sealed copy the caller confirmed
    /// (`locked/moves.rs`), while no editor of this app can write it.
    pub(crate) fn remove_locked_away(
        &self,
        note: PlainFile<'_>,
        hidden: &str,
    ) -> Result<Gone, ServiceError> {
        let _editors = lock(&self.editors);
        if self.meta.get(note.scope, note.id).open {
            return Err(ServiceError::OnDesktop);
        }
        Ok(self.store.remove_plain(note, hidden)?)
    }

    /// Holds off splits, merges and their undo while a note is locked, and the other way round.
    pub(crate) fn restructure_guard(&self) -> MutexGuard<'_, ()> {
        lock(&self.restructuring)
    }

    /// Tasks that a split or a merge moves keep what was shown and put off under `store`.
    pub fn follow_reminders(&self, store: Arc<StateStore>) {
        let _ = self.reminded.set(store);
    }

    /// Forgets everything Hangar Note keeps about a note that is locked now: its look, marks and
    /// categories, and what this run remembers of its text.
    pub(crate) fn forget_locked(&self, key: &NoteKey) -> Result<(), ServiceError> {
        for set in [&self.blank, &self.auto_titled, &self.new_marked] {
            lock(set).remove(key);
        }
        // A look at the links that is under way would put the note's back.
        self.backlinks_generation.fetch_add(1, Ordering::Relaxed);
        lock(&self.link_cache).remove(&(key.scope.clone(), key.id.clone()));
        lock(&self.receipts).clear();
        let between = |name| {
            let path = std::path::Path::new(&key.id);
            io_step(name, path).map_err(|source| NotesError::Io {
                path: path.to_path_buf(),
                source,
            })
        };
        tabs::leave(&self.meta, key, None)?;
        between("looks-meta")?;
        self.meta.forget_note(&key.scope, &key.id)?;
        between("looks-marks")?;
        self.marks.change(|marks| {
            marks.forget_note(&key.scope, &key.id);
            Ok::<_, MarkError>(())
        })?;
        between("looks-categories")?;
        self.categories.forget_note(&key.scope, &key.id)?;
        self.change_opened(|opened| opened.forget(&key.scope, &key.id));
        Ok(())
    }

    /// Changes the opening days; a failure is logged, as nothing else depends on them.
    fn change_opened(&self, change: impl FnOnce(&mut crate::opened::Opened)) {
        let Some(store) = &self.opened else {
            return;
        };
        let changed = store.change(|data| {
            change(data);
            Ok::<_, crate::docfile::DocIo>(())
        });
        if let Err(error) = changed {
            eprintln!("hangar-note: opening days not changed: {error}");
        }
    }

    /// Removes the thumbnail of a note that is locked now. A program that holds the file makes this
    /// fail; the move asks again later.
    pub(crate) fn forget_thumbnail(&self, key: &NoteKey) -> std::io::Result<()> {
        self.thumbs
            .as_ref()
            .map_or(Ok(()), |thumbs| thumbs.remove(&key.scope, &key.id))
    }

    /// The thumbnail of a note that is gone; one that stays goes with the next list.
    fn drop_thumbnail(&self, key: &NoteKey) {
        let removed = self.thumbs.as_ref().map(|t| t.remove(&key.scope, &key.id));
        if let Some(Err(error)) = removed {
            eprintln!(
                "hangar-note: thumbnail not removed: {}",
                crate::fsio::log_cause(&error)
            );
        }
    }

    /// [`Self::delete`] for a caller that holds the editor lock.
    fn delete_held(&self, folder: &NoteFolder, key: &NoteKey) -> Result<(), ServiceError> {
        let blank = lock(&self.blank).contains(key);
        if !(blank && self.store.discard_empty_note(folder, &key.id)?) {
            self.store.delete_note(folder, &key.id)?;
        }
        self.drop_thumbnail(key);
        lock(&self.blank).remove(key);
        lock(&self.auto_titled).remove(key);
        lock(&self.new_marked).remove(key);
        if self.meta.get(&key.scope, &key.id).open {
            tabs::leave(&self.meta, key, None)?;
            self.meta
                .update(&key.scope, &key.id, |look| look.open = false)?;
        }
        Ok(())
    }

    /// After a restart (or a crash): a note on the desktop whose file is empty and whose title is
    /// still provisional is a new note nobody wrote in, so its title follows the first line again
    /// and, closed or quit empty, it goes as in the run that made it. `auto_titled` and `blank`
    /// live only in memory. Returns whether it was taken up again.
    pub fn readopt_blank(&self, key: &NoteKey) -> bool {
        let Some(folder) = self.store.folder_for_key(&key.scope) else {
            return false;
        };
        let (Ok(title), Ok((text, _))) = (
            self.store.title(&folder, &key.id),
            self.store.read_note_versioned(&folder, &key.id),
        ) else {
            return false;
        };
        if !text.is_empty() || !crate::i18n::is_untitled_title(&title) {
            return false;
        }
        lock(&self.auto_titled).insert(key.clone());
        lock(&self.blank).insert(key.clone());
        true
    }

    /// A new note on the desktop nobody has written in yet (ADR 0012, L1): `new` brings it to the
    /// front instead of making another. Its file is read, so a text Hangar saved into it counts.
    pub fn blank_on_desktop(&self) -> Option<NoteKey> {
        let candidates: Vec<NoteKey> = lock(&self.blank).iter().cloned().collect();
        candidates.into_iter().find(|key| {
            self.meta.get(&key.scope, &key.id).open
                && self.store.folder_for_key(&key.scope).is_some_and(|folder| {
                    self.store
                        .read_note_versioned(&folder, &key.id)
                        .is_ok_and(|(text, _)| text.is_empty())
                })
        })
    }

    /// On quit, once every editor saved (ADR 0012, R1): notes with a provisional title and no text
    /// go, as closing them empty would, so a one-click note left empty does not stay for good; so
    /// does a note of the day (ADR 0015) or of a branch (ADR 0027) made in this run and left
    /// empty. Returns how many went;
    /// a note that cannot be deleted is logged and kept.
    pub fn remove_empty_new_notes(&self) -> usize {
        let mut keys: Vec<NoteKey> = lock(&self.auto_titled).iter().cloned().collect();
        keys.extend(lock(&self.new_marked).iter().cloned());
        keys.sort_by(|a, b| (&a.scope, &a.id).cmp(&(&b.scope, &b.id)));
        keys.dedup();
        let mut removed = 0;
        for key in keys {
            let Some(folder) = self.store.folder_for_key(&key.scope) else {
                continue;
            };
            // Checked under the editor lock: a sticky note that saves a last word while the app
            // quits either lands before the check (and its note stays) or after the note went.
            let _editors = lock(&self.editors);
            let empty = self
                .store
                .read_note_versioned(&folder, &key.id)
                .is_ok_and(|(text, _)| text.trim().is_empty());
            if !empty {
                continue;
            }
            match self.delete_held(&folder, &key) {
                Ok(()) => removed += 1,
                Err(error) => eprintln!("hangar-note: empty new note kept: {error}"),
            }
        }
        removed
    }

    /// The cross on a tab (`tabs::close_member`); an empty new note goes then. `false`: not a
    /// tab of the caller's window.
    pub fn close_tab(
        &self,
        caller: &NoteKey,
        tab: u32,
        key: &NoteKey,
    ) -> Result<bool, ServiceError> {
        let closed = {
            let _editors = lock(&self.editors);
            tabs::close_member(&self.meta, caller, tab, key)?
        };
        if closed {
            self.remove_if_empty_new(key);
        }
        Ok(closed)
    }

    /// The cross of a window with tabs (`tabs::close_group`); empty new notes go then.
    pub fn close_tabs(&self, caller: &NoteKey, others: &[NoteKey]) -> Result<bool, ServiceError> {
        let closed = {
            let _editors = lock(&self.editors);
            tabs::close_group(&self.meta, caller, others)?
        };
        if closed {
            for key in others.iter().chain([caller]) {
                self.remove_if_empty_new(key);
            }
        }
        Ok(closed)
    }

    /// Takes notes that no longer exist off the desktop and out of their windows, in one write.
    pub fn drop_gone_stickies(&self, gone: &[NoteKey]) -> Result<(), ServiceError> {
        let _editors = lock(&self.editors);
        tabs::drop_gone(&self.meta, gone)?;
        Ok(())
    }

    /// Whether a desk set can put `key` on the desktop: the note is there and not archived.
    pub fn can_show(&self, key: &NoteKey) -> bool {
        !self
            .marks
            .with(|marks| marks.is_archived(&key.scope, &key.id))
            && self
                .store
                .folder_for_key(&key.scope)
                .is_some_and(|folder| self.store.title(&folder, &key.id).is_ok())
    }

    /// Puts the desktop as the set's `notes` say (`sets::apply`, ADR 0048) under the editor lock
    /// (B2); of the other sticky notes only those in `saved` leave, and an empty new one of them
    /// goes, as closing it does.
    pub fn switch_desk(
        &self,
        notes: &[SetNote],
        saved: &HashSet<NoteKey>,
    ) -> Result<Applied, ServiceError> {
        let applied = {
            let _editors = lock(&self.editors);
            sets::apply(&self.meta, notes, |key| self.can_show(key), saved)?
        };
        for key in &applied.left {
            self.remove_if_empty_new(key);
        }
        Ok(applied)
    }

    /// Closing one new note nobody wrote into removes it, as closing it in its window does
    /// (ADR 0012); for a tab the backend closes without its view (ADR 0043). Returns whether it
    /// went.
    pub fn remove_if_empty_new(&self, key: &NoteKey) -> bool {
        let new = lock(&self.auto_titled).contains(key) || lock(&self.new_marked).contains(key);
        let Some(folder) = self.store.folder_for_key(&key.scope) else {
            return false;
        };
        if !new {
            return false;
        }
        let _editors = lock(&self.editors);
        let empty = self
            .store
            .read_note_versioned(&folder, &key.id)
            .is_ok_and(|(text, _)| text.trim().is_empty());
        empty
            && match self.delete_held(&folder, key) {
                Ok(()) => true,
                Err(error) => {
                    eprintln!("hangar-note: empty new note kept: {error}");
                    false
                }
            }
    }

    pub fn list_trash(&self, folder: &NoteFolder) -> Result<Vec<TrashRow>, ServiceError> {
        let scope = folder_key(folder)?;
        Ok(self
            .store
            .list_trash(folder)?
            .into_iter()
            .map(|item| TrashRow {
                color: self.meta.get(&scope, &item.id).color,
                folder_key: scope.clone(),
                path: folder.path.clone(),
                id: item.id,
                title: item.title,
                deleted_at: item.deleted_at,
            })
            .collect())
    }

    /// Back from the trash; the color comes along even when the note gets a new ID.
    pub fn restore(&self, folder: &NoteFolder, id: &str) -> Result<String, ServiceError> {
        let key = Self::key(folder, id)?;
        let restored = self.store.restore_note(folder, &key.id)?;
        self.follow_restored(&key, &restored)?;
        Ok(restored)
    }

    /// What Hangar Note keeps under a note's ID goes along to the ID it came back with.
    fn follow_restored(&self, key: &NoteKey, restored: &str) -> Result<(), ServiceError> {
        if self.meta.known(&key.scope, &key.id) {
            self.meta.rename(&key.scope, &key.id, restored)?;
        }
        if restored != key.id && !self.categories.of(&key.scope, &key.id).is_empty() {
            self.categories.carry_over(&key.scope, &key.id, restored)?;
        }
        if restored != key.id {
            self.marks.change(|marks| {
                marks.carry_over(&key.scope, &key.id, restored);
                Ok::<_, MarkError>(())
            })?;
            self.history.carry_over(&key.scope, &key.id, restored)?;
            self.change_opened(|opened| opened.carry_over(&key.scope, &key.id, restored));
        }
        Ok(())
    }

    pub fn set_color(
        &self,
        folder: &NoteFolder,
        id: &str,
        color: NoteColor,
    ) -> Result<NoteLook, ServiceError> {
        // Only notes that exist get an entry.
        self.store.title(folder, id)?;
        let key = Self::key(folder, id)?;
        Ok(self
            .meta
            .update(&key.scope, &key.id, |look| look.color = color)?)
    }

    /// The colors of several notes of one folder in one write of `meta.json` (an import of Sticky
    /// Notes colors a whole batch, ADR 0031). The notes are the ones the caller just made.
    pub fn set_colors(
        &self,
        folder: &NoteFolder,
        colors: &[(String, NoteColor)],
    ) -> Result<(), ServiceError> {
        let scope = folder_key(folder)?;
        let mut checked = Vec::with_capacity(colors.len());
        for (id, color) in colors {
            checked.push((check_id(id)?, *color));
        }
        Ok(self.meta.update_colors(&scope, &checked)?)
    }

    /// Sets or forgets where the cards of several notes lie in the paper look (ADR 0039), in one
    /// write of `meta.json`: all of them or none. Hangar Note's own data like a window's place, so
    /// it is written while the notes are read only as well. Only a note that exists gets a place;
    /// forgetting one asks for nothing. A note named twice ends with the last place.
    pub fn set_cards(&self, changes: &[CardChange]) -> Result<(), ServiceError> {
        if changes.len() > MAX_SCOPE_NOTES {
            return Err(MetaError::InvalidCard.into());
        }
        let mut cards = Vec::with_capacity(changes.len());
        // Each scope is read once, however many of its cards move.
        let mut existing: HashMap<String, HashSet<String>> = HashMap::new();
        for change in changes {
            let key = Self::key(&change.folder, &change.id)?;
            let card = Option::<CardPlace>::deserialize(&change.card)
                .map_err(|_| MetaError::InvalidCard)?;
            if card.is_some() {
                let ids = match existing.entry(key.scope.clone()) {
                    Entry::Occupied(found) => found.into_mut(),
                    Entry::Vacant(free) => {
                        let notes = self.store.list_notes(&change.folder)?;
                        free.insert(notes.into_iter().map(|note| note.id).collect())
                    }
                };
                if !ids.contains(&key.id) {
                    return Err(NotesError::UnknownNote.into());
                }
            }
            cards.push((key.scope, key.id, card));
        }
        Ok(self.meta.update_cards(&cards)?)
    }

    // ---- Pins, the note of the day and templates (ADR 0015) -------------------------------------

    /// Pins a note to the top of the list or lets it go; answers whether it is pinned now. Only a
    /// note that exists is pinned, and only while the notes can be written.
    pub fn set_pinned(
        &self,
        folder: &NoteFolder,
        id: &str,
        pinned: bool,
    ) -> Result<bool, ServiceError> {
        self.check_writable()?;
        let key = Self::key(folder, id)?;
        if pinned {
            self.store.title(folder, &key.id)?;
        }
        Ok(self
            .marks
            .change(|marks| marks.set_pinned(&key.scope, &key.id, pinned))?)
    }

    /// Gives a note the sign before its title (ADR 0079) or takes it away; answers what it has
    /// now. Only a note that exists gets one, and only while the notes can be written.
    pub fn set_symbol(
        &self,
        folder: &NoteFolder,
        id: &str,
        symbol: Option<&str>,
    ) -> Result<Option<&'static str>, ServiceError> {
        self.check_writable()?;
        let key = Self::key(folder, id)?;
        if symbol.is_some() {
            self.store.title(folder, &key.id)?;
        }
        Ok(self.marks.change(|marks| {
            marks.set_symbol(&key.scope, &key.id, symbol)?;
            Ok::<_, MarkError>(marks.symbol(&key.scope, &key.id))
        })?)
    }

    // ---- The archive (ADR 0032) ----------------------------------------------------------------

    /// What must hold before anything is done for archiving or bringing back: the notes can be
    /// written and the note exists. Callers that act first (taking a sticky note off the desktop)
    /// ask this before they act.
    pub fn check_archivable(&self, folder: &NoteFolder, id: &str) -> Result<(), ServiceError> {
        self.check_writable()?;
        let key = Self::key(folder, id)?;
        self.store.title(folder, &key.id)?;
        Ok(())
    }

    /// Archives a note or brings it back; answers whether it is archived now. Only a note that
    /// exists is archived, only while the notes can be written, and never one on the desktop (its
    /// sticky note is its editor: the caller takes it off the desktop first, which saves it). The
    /// pin, color and categories stay as they are.
    pub fn set_archived(
        &self,
        folder: &NoteFolder,
        id: &str,
        archived: bool,
    ) -> Result<bool, ServiceError> {
        self.check_writable()?;
        let key = Self::key(folder, id)?;
        // The existence check, the desktop check and the mark are one step under the editor lock,
        // as a delete is.
        let _editors = lock(&self.editors);
        self.store.title(folder, &key.id)?;
        if archived && self.meta.get(&key.scope, &key.id).open {
            return Err(ServiceError::OnDesktop);
        }
        Ok(self
            .marks
            .change(|marks| marks.set_archived(&key.scope, &key.id, archived))?)
    }

    /// A note opened by a button that finds it (the note of the day, a branch's note) comes out of
    /// the archive, so the button never leaves the person with a note the list does not show. A
    /// lookup that writes, as recording the day's note is; failures are logged, the note is found
    /// all the same.
    fn bring_back(&self, scope: &str, id: &str) {
        if !self.store.writable() || !self.marks.refresh().is_archived(scope, id) {
            return;
        }
        if let Err(error) = self
            .marks
            .change(|marks| marks.set_archived(scope, id, false))
        {
            eprintln!("hangar-note: note not brought back from the archive: {error}");
        }
    }

    /// The note of `day` (the window's local day, `YYYY-MM-DD`) in General, if there is one:
    /// first the note recorded for that day, found by its ID however it was renamed; without one
    /// (a lost record, a note another PC made and Hangar Drive brought) the newest note titled
    /// exactly `title`, which is then recorded. A note in the trash is none.
    pub fn find_today(&self, day: &str, title: &str) -> Result<Option<TodayNote>, ServiceError> {
        if !valid_day(day) {
            return Err(MarkError::InvalidDay.into());
        }
        let title = validate_title(title)?;
        let general = NoteFolder::general();
        let listed = self.store.list_notes(&general)?;
        let marks = self.marks.refresh();
        let recorded = marks
            .today(day)
            .filter(|id| listed.iter().any(|note| note.id == *id))
            .map(str::to_owned);
        let found = match recorded {
            Some(id) => Some(id),
            None => {
                let by_title = listed
                    .iter()
                    .filter(|note| note.title == title)
                    .max_by_key(|note| note.updated_at)
                    .map(|note| note.id.clone());
                if let Some(id) = by_title.as_deref() {
                    self.record_today(day, id);
                }
                by_title
            }
        };
        if let Some(id) = found.as_deref() {
            self.bring_back(GENERAL_KEY, id);
        }
        Ok(found.map(|id| TodayNote {
            on_desktop: self.meta.get(GENERAL_KEY, &id).open,
            id,
        }))
    }

    /// The record of the day's note helps to find it, it is not the note: a failed write is
    /// logged, and nothing is written while the notes are read only.
    fn record_today(&self, day: &str, id: &str) {
        if !self.store.writable() {
            return;
        }
        if let Err(error) = self.marks.change(|marks| marks.set_today(day, id)) {
            eprintln!("hangar-note: note of the day not recorded: {error}");
        }
    }

    /// The note of `day` titled `title` in General, made now unless it exists already
    /// ([`Self::find_today`]), in `color`, and recorded as that day's. The notes area calls this
    /// once the person wrote the first character, so a note of the day left empty never exists.
    /// `existed` says the note was there already: its text is the file's, never to be replaced.
    pub fn create_today(
        &self,
        day: &str,
        title: &str,
        color: NoteColor,
    ) -> Result<TodayCreated, ServiceError> {
        self.check_writable()?;
        let general = NoteFolder::general();
        if let Some(found) = self.find_today(day, title)? {
            return Ok(TodayCreated {
                note: self.open_note(&general, &found.id)?,
                existed: true,
            });
        }
        let id = self.store.create_note(&general, title)?;
        let key = Self::key(&general, &id)?;
        self.meta
            .update(GENERAL_KEY, &id, |look| look.color = color)?;
        self.record_today(day, &id);
        lock(&self.new_marked).insert(key);
        Ok(TodayCreated {
            note: self.open_note(&general, &id)?,
            existed: false,
        })
    }

    // ---- The note of a branch (ADR 0027) -----------------------------------------------------------

    /// The branch the project folder of `folder` has checked out, read from its git files without
    /// starting git (`branch.rs`); `None` for General, outside a repository, at a detached HEAD and
    /// when HEAD cannot be read safely. Reads no note and writes nothing.
    pub fn project_branch(&self, folder: &NoteFolder) -> Option<ProjectBranch> {
        Self::branch_of(folder).map(|(_, branch)| branch)
    }

    /// The repository's key and the branch of a project folder.
    fn branch_of(folder: &NoteFolder) -> Option<(String, ProjectBranch)> {
        let path = folder.path.as_deref()?;
        let Head::Branch { repository, name } = read_head(path) else {
            return None;
        };
        let title = branch_title(&name)?;
        Some((
            repository,
            ProjectBranch {
                branch: name,
                title,
            },
        ))
    }

    /// The note of the branch the project folder has checked out; `None` without a branch
    /// ([`Self::project_branch`]). First the note recorded for that branch of the repository, in
    /// whichever of its worktrees' projects it was made, while it is listed there (not in the
    /// trash), however it was renamed; without one (a lost record, a note made on another PC or
    /// in Hangar) the newest note of this project titled exactly as the branch, which is then
    /// recorded: a lookup that writes, as the note of the day's does (ADR 0015, review N2).
    pub fn find_branch(&self, folder: &NoteFolder) -> Result<Option<BranchLookup>, ServiceError> {
        let Some((repository, branch)) = Self::branch_of(folder) else {
            return Ok(None);
        };
        let note = self.branch_note(folder, &repository, &branch)?;
        Ok(Some(BranchLookup { branch, note }))
    }

    /// The rule of [`Self::find_branch`] for a known repository and branch.
    fn branch_note(
        &self,
        folder: &NoteFolder,
        repository: &str,
        branch: &ProjectBranch,
    ) -> Result<Option<BranchNote>, ServiceError> {
        let scope = folder_key(folder)?;
        let recorded = self
            .marks
            .refresh()
            .branch(repository, &branch.branch)
            .cloned();
        if let Some(record) = recorded {
            let at = if record.scope == scope {
                Some(folder.clone())
            } else {
                self.store.folder_for_key(&record.scope)
            };
            // Another worktree's project that cannot be listed now does not stop the lookup.
            let listed = at.filter(|at| {
                self.store
                    .list_notes(at)
                    .is_ok_and(|notes| notes.iter().any(|note| note.id == record.note))
            });
            if let Some(found) = listed.and_then(|at| self.branch_note_at(at, &record.note)) {
                self.bring_back(&record.scope, &record.note);
                return Ok(Some(found));
            }
        }
        let by_title = self
            .store
            .list_notes(folder)?
            .into_iter()
            .filter(|note| note.title == branch.title)
            .max_by_key(|note| note.updated_at)
            .map(|note| note.id);
        let Some(id) = by_title else {
            return Ok(None);
        };
        self.record_branch(repository, &branch.branch, &scope, &id);
        self.bring_back(&scope, &id);
        Ok(self.branch_note_at(folder.clone(), &id))
    }

    /// A listed note of a project as [`BranchNote`]; `None` for General.
    fn branch_note_at(&self, at: NoteFolder, id: &str) -> Option<BranchNote> {
        let scope = folder_key(&at).ok()?;
        Some(BranchNote {
            on_desktop: self.meta.get(&scope, id).open,
            path: at.path?,
            id: id.to_owned(),
        })
    }

    /// The record of a branch's note helps to find it, it is not the note: a failed write is
    /// logged, and nothing is written while the notes are read only.
    fn record_branch(&self, repository: &str, branch: &str, scope: &str, id: &str) {
        if !self.store.writable() {
            return;
        }
        if let Err(error) = self
            .marks
            .change(|marks| marks.set_branch(repository, branch, scope, id))
        {
            eprintln!("hangar-note: note of a branch not recorded: {error}");
        }
    }

    /// The note of `branch` in the project of `folder`, made now unless it exists already
    /// ([`Self::find_branch`] for that branch), in `color`, and recorded as that branch's. The
    /// notes area calls this once the person wrote the first character into the branch's draft,
    /// with the branch the draft was opened for: a branch switched meanwhile does not move what
    /// was typed to another branch's note. The folder must still lie in a repository, for its key.
    /// `existed` says the note was there already: its text is the file's, never to be replaced.
    pub fn create_branch(
        &self,
        folder: &NoteFolder,
        branch: &str,
        color: NoteColor,
    ) -> Result<BranchCreated, ServiceError> {
        self.check_writable()?;
        if !valid_branch(branch) {
            return Err(MarkError::InvalidBranch.into());
        }
        let title = branch_title(branch).ok_or(MarkError::InvalidBranch)?;
        let path = folder.path.as_deref().ok_or(ServiceError::NoRepository)?;
        let repository = read_head(path)
            .repository()
            .map(str::to_owned)
            .ok_or(ServiceError::NoRepository)?;
        let wanted = ProjectBranch {
            branch: branch.to_owned(),
            title,
        };
        if let Some(found) = self.branch_note(folder, &repository, &wanted)? {
            return Ok(BranchCreated {
                note: self.open_note(&NoteFolder::at(found.path), &found.id)?,
                existed: true,
            });
        }
        let id = self.store.create_note(folder, &wanted.title)?;
        let key = Self::key(folder, &id)?;
        self.meta
            .update(&key.scope, &key.id, |look| look.color = color)?;
        self.record_branch(&repository, branch, &key.scope, &id);
        lock(&self.new_marked).insert(key);
        Ok(BranchCreated {
            note: self.open_note(folder, &id)?,
            existed: false,
        })
    }

    /// The person's templates as the file holds them now, as a window sees them.
    pub fn list_templates(&self) -> Vec<TemplateView> {
        self.templates
            .refresh()
            .list()
            .iter()
            .map(TemplateView::from)
            .collect()
    }

    /// A note's saved text as a new template named after its title (with the next free number
    /// when that name is taken). Changes only while the notes can be written, as categories do.
    pub fn save_template(
        &self,
        folder: &NoteFolder,
        id: &str,
    ) -> Result<TemplateView, ServiceError> {
        self.check_writable()?;
        let key = Self::key(folder, id)?;
        let title = self.store.title(folder, &key.id)?;
        let text = self.store.read_note(folder, &key.id)?;
        if text.len() > MAX_TEMPLATE_BYTES {
            return Err(TemplateError::TooLarge.into());
        }
        let template_id = uuid::Uuid::new_v4().to_string();
        let name = name_from_title(&title);
        let made = self
            .templates
            .change(|data| data.create(&template_id, &name, &text))?;
        Ok(TemplateView::from(&made))
    }

    pub fn rename_template(&self, id: &str, name: &str) -> Result<TemplateView, ServiceError> {
        self.check_writable()?;
        let renamed = self.templates.change(|data| data.rename(id, name))?;
        Ok(TemplateView::from(&renamed))
    }

    /// Deletes a template and keeps it in memory for "Undo"; answers its normalized ID and its
    /// place in the order, which is all a window learns of it.
    pub fn delete_template(&self, id: &str) -> Result<DeletedTemplateRef, ServiceError> {
        self.check_writable()?;
        let deleted = self.templates.change(|data| data.delete(id))?;
        let answer = DeletedTemplateRef {
            id: deleted.template.id().to_owned(),
            position: deleted.position,
        };
        let mut kept = lock(&self.deleted_templates);
        kept.retain(|other| other.template.id() != deleted.template.id());
        kept.push(deleted);
        if kept.len() > MAX_DELETED_TEMPLATES {
            kept.remove(0);
        }
        Ok(answer)
    }

    /// "Undo" of a delete in this run: the template the backend kept, back at its place with its
    /// unknown fields. The ID is checked and normalized first (`invalid-id`); one the backend does
    /// not keep is `not-found`.
    pub fn restore_template(&self, id: &str) -> Result<TemplateView, ServiceError> {
        self.check_writable()?;
        let id = check_id(id).map_err(|_| TemplateError::InvalidId)?;
        let id = id.as_str();
        let deleted = lock(&self.deleted_templates)
            .iter()
            .find(|other| other.template.id() == id)
            .cloned()
            .ok_or(TemplateError::Unknown)?;
        let restored = self.templates.change(|data| data.restore(&deleted))?;
        lock(&self.deleted_templates).retain(|other| other.template.id() != id);
        Ok(TemplateView::from(&restored))
    }

    // ---- Saved searches (ADR 0061) --------------------------------------------------------------

    fn searches(&self) -> Result<&SearchStore, ServiceError> {
        self.searches
            .as_ref()
            .ok_or_else(|| SearchError::Unknown.into())
    }

    /// The saved searches as the file holds them now.
    pub fn list_saved_searches(&self) -> Vec<SavedSearch> {
        self.searches
            .as_ref()
            .map_or_else(Vec::new, |store| store.refresh().list())
    }

    pub fn create_saved_search(
        &self,
        name: &str,
        query: &str,
    ) -> Result<SavedSearch, ServiceError> {
        self.check_writable()?;
        let id = uuid::Uuid::new_v4().to_string();
        Ok(self
            .searches()?
            .change(|data| data.create(&id, name, query))?)
    }

    pub fn rename_saved_search(&self, id: &str, name: &str) -> Result<SavedSearch, ServiceError> {
        self.check_writable()?;
        Ok(self.searches()?.change(|data| data.rename(id, name))?)
    }

    /// Deletes a saved search, never a note; [`Self::restore_saved_search`] takes it back.
    pub fn delete_saved_search(&self, id: &str) -> Result<(), ServiceError> {
        self.check_writable()?;
        let deleted = self.searches()?.change(|data| data.delete(id))?;
        let mut kept = lock(&self.deleted_searches);
        kept.push(deleted);
        if kept.len() > MAX_UNDO {
            kept.remove(0);
        }
        Ok(())
    }

    pub fn restore_saved_search(&self, id: &str) -> Result<SavedSearch, ServiceError> {
        self.check_writable()?;
        let id = check_id(id).map_err(|_| SearchError::InvalidId)?;
        let id = id.as_str();
        let deleted = lock(&self.deleted_searches)
            .iter()
            .find(|other| other.id() == id)
            .cloned()
            .ok_or(SearchError::Unknown)?;
        let restored = self.searches()?.change(|data| data.restore(&deleted))?;
        lock(&self.deleted_searches).retain(|other| other.id() != id);
        Ok(restored)
    }

    // ---- Open tasks and links (ADR 0016) ------------------------------------------------------

    /// The open tasks of the notes in `folders` (the scopes the list shows), grouped by note,
    /// newest note first. Read as a search reads (bounded, outside the lock); at most
    /// [`MAX_OPEN_TASKS`] tasks and [`MAX_TASKS_PER_NOTE`] of one note, `cut` says when more were
    /// left out.
    pub fn open_tasks(&self, folders: &[NoteFolder]) -> Result<OpenTasks, ServiceError> {
        let mut keys: Vec<String> = Vec::new();
        for folder in folders.iter().take(MAX_SCOPES) {
            let key = folder_key(folder)?;
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        let mut notes = Vec::new();
        let mut count = 0usize;
        let mut cut = false;
        let complete = self.store.scan_texts(Some(&keys), |note, text, version| {
            let found = tasks::open_tasks(text);
            if found.is_empty() {
                return true;
            }
            // An archived note's tasks are not open ones (ADR 0032).
            if self
                .marks
                .with(|marks| marks.is_archived(&note.scope, &note.id))
            {
                return true;
            }
            if count >= MAX_OPEN_TASKS {
                cut = true;
                return false;
            }
            let room = (MAX_OPEN_TASKS - count).min(MAX_TASKS_PER_NOTE);
            if found.len() > room {
                cut = true;
            }
            let rows: Vec<TaskRow> = found
                .into_iter()
                .take(room)
                .map(|task| TaskRow {
                    line: task.line,
                    text: task.text,
                    due: task.due,
                    time: task.time,
                    repeat: task
                        .repeat
                        .map(|rule| rule.word().trim_start_matches('@').to_owned()),
                })
                .collect();
            count += rows.len();
            let look = self.meta.get(&note.scope, &note.id);
            notes.push(TaskNote {
                symbol: self.marks.with(|marks| marks.symbol(&note.scope, &note.id)),
                folder_key: note.scope.clone(),
                path: note.path.clone(),
                id: note.id.clone(),
                title: note.title.clone(),
                version,
                updated_at: note.updated_at,
                color: look.color,
                on_desktop: look.open,
                tasks: rows,
            });
            true
        })?;
        notes.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.title.cmp(&b.title))
        });
        Ok(OpenTasks {
            notes,
            cut: cut || !complete,
        })
    }

    /// The notes of `folders` that have an open task (the `has:tasks` filter, ADR 0025), archived
    /// ones included. Found by [`tasks::has_open_task`], the rule of the list of open tasks, and
    /// read as a search reads (bounded, outside the lock). The latest ask wins: one that a newer
    /// one replaced stops at its next note and answers `cut`, as the notes area has dropped its
    /// answer already.
    pub fn notes_with_open_tasks(&self, folders: &[NoteFolder]) -> Result<TaskNotes, ServiceError> {
        let mut keys: Vec<String> = Vec::new();
        for folder in folders.iter().take(MAX_SCOPES) {
            let key = folder_key(folder)?;
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        let scan = self.scan_task_notes(Some(&keys), &self.task_scan_generation, || {})?;
        let mut notes: Vec<TaskNoteRef> = scan
            .found
            .into_iter()
            .map(|(folder_key, id)| TaskNoteRef { folder_key, id })
            .collect();
        notes.sort_by(|a, b| (&a.folder_key, &a.id).cmp(&(&b.folder_key, &b.id)));
        Ok(TaskNotes {
            notes,
            cut: !scan.complete,
        })
    }

    /// Reads the notes of `only` (every scope for `None`) and collects those with an open task.
    /// `counter` numbers the asks of one caller: a scan stops once a newer one has started.
    /// `after_note` runs after each note read (a test starts the newer ask there).
    pub(crate) fn scan_task_notes(
        &self,
        only: Option<&[String]>,
        counter: &AtomicU64,
        mut after_note: impl FnMut(),
    ) -> Result<TaskScan, ServiceError> {
        let generation = counter.fetch_add(1, Ordering::Relaxed) + 1;
        let mut found = HashSet::new();
        // Asked before every file, also one that is skipped (too large, not text), so a scan
        // that was replaced reads nothing more.
        let replaced = || counter.load(Ordering::Relaxed) != generation;
        let complete = self
            .store
            .scan_texts_until(only, replaced, |note, text, _| {
                if tasks::has_open_task(text) {
                    found.insert((note.scope.clone(), note.id.clone()));
                }
                after_note();
                true
            })?;
        Ok(TaskScan {
            found,
            complete: complete && !replaced(),
        })
    }

    /// The counter of the quick search's `has:tasks` looks.
    pub(crate) fn quick_task_counter(&self) -> &AtomicU64 {
        &self.quick_task_generation
    }

    /// Ticks (`done`) or unticks the task on line `line` of a note, from the list of open tasks.
    /// `expected` is the version the list read the note with: a note changed since is `changed`
    /// and nothing is written; else the text is written the notes area's way, with that version
    /// checked again under the scope lock ([`Self::write`]), so a note on the desktop is
    /// `on-desktop`. A line that is no task is `invalid`. A note that cannot be read ends it with
    /// that error: nothing is ever written from a copy. Returns the note's new version.
    pub fn set_task_done(
        &self,
        folder: &NoteFolder,
        id: &str,
        line: usize,
        done: bool,
        expected: &str,
    ) -> Result<String, ServiceError> {
        Ok(self
            .tick_task(
                Editor::Hub,
                folder,
                id,
                line,
                done,
                expected,
                &capture::local_today(),
            )?
            .version)
    }

    /// [`Self::set_task_done`] for either editor, on the day `today`: ticking a repeating task
    /// writes its next turn above it (ADR 0046). [`Editor::Sticky`] only after the sticky note
    /// saved what was typed.
    #[allow(clippy::too_many_arguments)]
    pub fn tick_task(
        &self,
        editor: Editor,
        folder: &NoteFolder,
        id: &str,
        line: usize,
        done: bool,
        expected: &str,
        today: &str,
    ) -> Result<TaskWritten, ServiceError> {
        self.check_writable()?;
        let key = Self::key(folder, id)?;
        let (text, version) = self.store.read_note_versioned(folder, &key.id)?;
        if version != expected {
            return Err(NotesError::Changed.into());
        }
        let rolled = done.then(|| recur::roll(&text, line, today)).flatten();
        let (next_text, next) = match rolled {
            Some(rolled) => (rolled.text, Some(rolled.next)),
            None => (
                tasks::set_done(&text, line, done).ok_or(ServiceError::NotATask)?,
                None,
            ),
        };
        if next_text == text {
            return Ok(TaskWritten {
                version,
                previous: None,
                next: None,
            });
        }
        let version = self.write(editor, folder, &key.id, &next_text, Some(&version))?;
        Ok(TaskWritten {
            version,
            previous: next.is_some().then_some(text),
            next,
        })
    }

    /// Every listed note's title, for resolving and completing links in the notes area.
    pub fn note_titles(&self) -> Result<Vec<LinkTarget>, ServiceError> {
        Ok(self
            .store
            .note_titles(MAX_LINK_TARGETS)?
            .into_iter()
            .map(|note| LinkTarget {
                folder_key: note.scope,
                path: note.path,
                id: note.id,
                title: note.title,
                updated_at: note.updated_at,
            })
            .collect())
    }

    /// The notes that link to the note `id` in `folder` (ADR 0024): every listed note but itself
    /// with a `[[...]]` that names it from that note's scope ([`links::links_to`], the rule of
    /// ADR 0016), newest first, at most [`MAX_BACKLINKS`]. Read as a search reads (bounded,
    /// outside the lock); what a note links to is kept per file state, so a second look reads
    /// only the notes changed since, and a note that cannot be read as text (too large, not UTF-8)
    /// is not read again until its file changes. A note that is not listed (in the trash, gone)
    /// has none. The latest look wins: one that a newer look replaced stops at its next note and
    /// answers nothing, as the notes area has dropped its answer already.
    pub fn backlinks(
        &self,
        folder: &NoteFolder,
        id: &str,
    ) -> Result<Vec<LinkTarget>, ServiceError> {
        // Relaxed is enough: the number orders nothing else, it only tells a look whether a newer
        // one has started since.
        let generation = self.backlinks_generation.fetch_add(1, Ordering::Relaxed) + 1;
        let key = Self::key(folder, id)?;
        let candidates = self.link_candidates()?;
        let Some(target) = candidates
            .iter()
            .find(|candidate| candidate.scope == key.scope && candidate.id == key.id)
            .cloned()
        else {
            return Ok(Vec::new());
        };
        let wanted = links::normalize(&target.title);
        let mut seen: HashSet<NoteAt> = HashSet::new();
        let mut named_from: HashMap<String, bool> = HashMap::new();
        let mut found = Vec::new();
        let mut superseded = false;
        self.store.scan_stamped(|note, stamp, read| {
            #[cfg(test)]
            self.backlinks_step(note, BacklinksStep::Visit);
            if self.backlinks_generation.load(Ordering::Relaxed) != generation {
                superseded = true;
                return false;
            }
            let at = (note.scope.clone(), note.id.clone());
            seen.insert(at.clone());
            // The cache is locked only to look up and to keep, never while a file is read or
            // parsed (security review M1), so a look never waits behind another one's reads. Two
            // looks may read the same changed note; both keep the same answer.
            let kept = lock(&self.link_cache).links_to(&at, stamp, &wanted);
            let links_here = match kept {
                Some(links_here) => links_here,
                None => {
                    #[cfg(test)]
                    self.backlinks_step(note, BacklinksStep::Read);
                    match read() {
                        ScanRead::Text(text) => {
                            let targets = links::link_targets(&text);
                            let links_here = targets.contains(&wanted);
                            lock(&self.link_cache).insert(at, stamp, targets);
                            links_here
                        }
                        // Kept as linking nowhere for this state of the file, so it is neither
                        // read nor counted against the budget again until it changes.
                        ScanRead::Unreadable => {
                            lock(&self.link_cache).insert(at, stamp, Vec::new());
                            false
                        }
                        // Never kept: the next look tries the file again.
                        ScanRead::Skipped => {
                            lock(&self.link_cache).remove(&at);
                            false
                        }
                    }
                }
            };
            if !links_here || (note.scope == key.scope && note.id == key.id) {
                return true;
            }
            // Whether the title names this note is the same for every note of one scope.
            let names = *named_from.entry(note.scope.clone()).or_insert_with(|| {
                links::links_to(
                    std::slice::from_ref(&wanted),
                    &note.scope,
                    &target,
                    &candidates,
                )
            });
            if names {
                found.push(LinkTarget {
                    folder_key: note.scope.clone(),
                    path: note.path.clone(),
                    id: note.id.clone(),
                    title: note.title.clone(),
                    updated_at: note.updated_at,
                });
            }
            true
        })?;
        if superseded {
            // `seen` holds only the notes looked at so far: dropping everything else would throw
            // away what the newer look has just kept.
            return Ok(Vec::new());
        }
        lock(&self.link_cache).retain_seen(&seen);
        found.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.title.cmp(&b.title))
                .then_with(|| a.id.cmp(&b.id))
        });
        found.truncate(MAX_BACKLINKS);
        Ok(found)
    }

    #[cfg(test)]
    fn backlinks_step(&self, note: &crate::notes::ListedNote, step: BacklinksStep) {
        if let Some(hook) = &self.backlinks_step {
            (hook.0)(self, note, step);
        }
    }

    /// "Create note" for a link without a target: an empty note titled `title` in `folder`, in
    /// `color`. A note of that title in that folder made meanwhile is answered instead
    /// (`existed`), so a second click never makes a second one and nothing is written over it.
    /// The note is the person's choice, kept also while empty: it is a link's target.
    pub fn create_linked(
        &self,
        folder: &NoteFolder,
        title: &str,
        color: NoteColor,
    ) -> Result<LinkedNote, ServiceError> {
        self.check_writable()?;
        let title = validate_title(title)?;
        if !links::linkable(&title) {
            return Err(NotesError::InvalidTitle("cannot stand in a link").into());
        }
        let wanted = links::normalize(&title);
        let found = self
            .store
            .list_notes(folder)?
            .into_iter()
            .filter(|note| links::normalize(&note.title) == wanted)
            .max_by_key(|note| note.updated_at);
        if let Some(found) = found {
            return Ok(LinkedNote {
                note: self.open_note(folder, &found.id)?,
                existed: true,
            });
        }
        let id = self.store.create_note(folder, &title)?;
        let key = Self::key(folder, &id)?;
        self.meta
            .update(&key.scope, &key.id, |look| look.color = color)?;
        Ok(LinkedNote {
            note: self.open_note(folder, &id)?,
            existed: false,
        })
    }

    // ---- Earlier versions (ADR 0019) -----------------------------------------------------------

    /// A read of a note: a change from outside since this app last read or wrote it is kept as an
    /// earlier version. Only while the notes can be written; a failure is logged.
    fn noticed(&self, key: &NoteKey, text: &str, version: &str) {
        if !self.store.writable() {
            return;
        }
        if let Err(error) = self
            .history
            .read_note(&key.scope, &key.id, text, version, now_ms())
        {
            eprintln!("hangar-note: earlier version not kept: {error}");
        }
    }

    /// A note's earlier versions with its text now, for the page that shows them. Also while
    /// read only and while keeping versions is off: what is kept can still be looked at.
    pub fn list_versions(
        &self,
        folder: &NoteFolder,
        id: &str,
    ) -> Result<NoteVersions, ServiceError> {
        let key = Self::key(folder, id)?;
        let (text, version) = self.store.read_note_versioned(folder, &key.id)?;
        let title = self.store.title(folder, &key.id)?;
        let versions = self.history.list(&key.scope, &key.id, &text)?;
        Ok(NoteVersions {
            title,
            on_desktop: self.meta.get(&key.scope, &key.id).open,
            enabled: self.history.enabled(),
            text,
            version,
            versions,
        })
    }

    /// One earlier version's text, for its read-only preview.
    pub fn read_version(
        &self,
        folder: &NoteFolder,
        id: &str,
        version: &str,
    ) -> Result<String, ServiceError> {
        let key = Self::key(folder, id)?;
        // Only of a note that is listed: a note in the trash shows no versions.
        self.store.title(folder, &key.id)?;
        Ok(self.history.read(&key.scope, &key.id, version)?)
    }

    /// Brings an earlier version back (ADR 0019): written the notes area's way with `expected`,
    /// the version the page showed, so a note changed meanwhile is `changed`, one on the desktop
    /// `on-desktop`, and nothing is written while read only. The text now is read and checked
    /// against `expected`, then kept as a version while no lock of the notes is held (security
    /// review M1); when that fails, nothing is written. The write checks `expected` again under
    /// the scope lock, so a change between the keeping and the write is `changed`, and what was
    /// kept is exactly the text the write would have replaced. Bringing a version back can so
    /// always be undone the same way. Answers the note as it is afterwards.
    pub fn restore_version(
        &self,
        folder: &NoteFolder,
        id: &str,
        version: &str,
        expected: &str,
    ) -> Result<OpenedNote, ServiceError> {
        self.check_writable()?;
        if !self.history.enabled() {
            return Err(HistoryError::Off.into());
        }
        let key = Self::key(folder, id)?;
        self.store.title(folder, &key.id)?;
        let text = self.history.read(&key.scope, &key.id, version)?;
        if self.is_on_desktop(folder, &key.id) {
            return Err(ServiceError::OnDesktop);
        }
        let (now, current) = self.store.read_note_versioned(folder, &key.id)?;
        if current != expected {
            return Err(NotesError::Changed.into());
        }
        self.history
            .keep(&key.scope, &key.id, &now, VersionKind::Restore, now_ms())?;
        self.write(Editor::Hub, folder, &key.id, &text, Some(expected))?;
        self.open_note(folder, &key.id)
    }

    /// Removes every earlier version of every note (the settings' "Delete all"); answers how
    /// many went. Also while keeping them is off.
    pub fn delete_all_versions(&self) -> Result<usize, ServiceError> {
        Ok(self.history.delete_all()?)
    }

    /// How many earlier versions are kept and their size, for the settings.
    pub fn versions_summary(&self) -> HistorySummary {
        self.history.summary()
    }

    /// The start's clean up of earlier versions (ADR 0019): the limits of the whole tree, and the
    /// versions of notes gone for good from every scope this run can name. Only while the notes
    /// can be written; a scope whose indexes cannot be used keeps everything.
    pub fn clean_up_versions(&self) {
        if !self.store.writable() {
            return;
        }
        self.history.sweep(now_ms());
        for scope in self.history.scopes() {
            let Some(folder) = self.store.folder_for_key(&scope) else {
                continue;
            };
            match self.store.indexed_ids(&folder) {
                Ok(Some(kept)) => {
                    if let Err(error) = self.history.prune(&scope, &kept) {
                        eprintln!("hangar-note: earlier versions not cleaned up: {error}");
                    }
                }
                Ok(None) => {}
                Err(error) => eprintln!("hangar-note: earlier versions not cleaned up: {error}"),
            }
        }
    }

    /// The notes of a scope with a plain start of their content, newest first, at most `limit`.
    pub fn excerpts(
        &self,
        folder: &NoteFolder,
        limit: usize,
    ) -> Result<Vec<Excerpt>, ServiceError> {
        let mut rows = self.list_notes(folder)?;
        rows.sort_by_key(|row| std::cmp::Reverse(row.updated_at));
        Ok(rows
            .into_iter()
            .take(limit.min(MAX_EXCERPTS))
            .map(|row| Excerpt {
                excerpt: excerpt(&row.preview, ""),
                id: row.id,
                title: row.title,
                updated_at: row.updated_at,
            })
            .collect())
    }
}

/// A service over folders of a test's own.
#[cfg(test)]
pub(crate) mod tests_support {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use super::*;
    use crate::meta::MetaWrites;
    use crate::test_support::TempDir;

    pub fn service(dir: &TempDir) -> NotesService {
        let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        NotesService::new(store, meta, categories, marks, templates).with_opened(OpenedStore::open(
            &dir.path().join(opened::OPENED_FILE),
            MetaWrites::Allowed,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::MetaWrites;
    use crate::notes::GENERAL_KEY;
    use crate::test_support::TempDir;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    fn service(dir: &TempDir) -> NotesService {
        let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        NotesService::new(store, meta, categories, marks, templates)
    }

    /// Two new notes as tabs of one window, the second shown.
    fn two_tabs(service: &NotesService) -> (NoteKey, NoteKey) {
        let folder = NoteFolder::general();
        let [a, b] = ["A", "B"].map(|title| {
            let id = service
                .create_with_text(&folder, title, "text", NoteColor::Lemon)
                .unwrap();
            let key = NotesService::key(&folder, &id).unwrap();
            service.set_open(&key, true).unwrap();
            key
        });
        assert!(tabs::join(service.meta(), &a, &b, None).unwrap());
        (a, b)
    }

    #[test]
    fn saved_searches_are_kept_undone_and_need_writable_notes() {
        let dir = TempDir::new("service-searches");
        let flag = Arc::new(AtomicBool::new(true));
        let store = NotesStore::new(&dir.path().join("notes"), Arc::clone(&flag));
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        let service =
            NotesService::new(store, meta, categories, marks, templates).with_saved_searches(
                SearchStore::open(&dir.path().join("searches.json"), MetaWrites::Allowed),
            );
        let first = service
            .create_saved_search("Work", "has:tasks work")
            .unwrap();
        service.create_saved_search("Milk", "milk").unwrap();
        service.delete_saved_search(&first.id).unwrap();
        assert_eq!(service.list_saved_searches().len(), 1);
        service.restore_saved_search(&first.id).unwrap();
        assert_eq!(service.list_saved_searches()[0], first);
        flag.store(false, Ordering::SeqCst);
        assert_eq!(
            service.create_saved_search("No", "x").unwrap_err().code(),
            "read-only"
        );
        assert_eq!(service.list_saved_searches().len(), 2);
    }

    /// ADR 0052: what a program's remembered name lives by.
    #[test]
    fn a_program_is_in_use_while_a_note_in_the_list_or_the_trash_is_pinned_to_it() {
        let dir = TempDir::new("service-programs");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let program = |file: &str| ProgramName::parse(file).unwrap();
        assert_eq!(service.programs_in_use(), None);
        let [a, b] = ["a.exe", "b.exe"].map(|file| {
            let id = service
                .create_with_text(&folder, file, "text", NoteColor::Lemon)
                .unwrap();
            service
                .meta()
                .update(GENERAL_KEY, &id, |look| look.pin_to(Some(program(file))))
                .unwrap();
            id
        });
        service
            .meta()
            .update(GENERAL_KEY, "gone", |look| {
                look.pin_to(Some(program("c.exe")));
            })
            .unwrap();
        service.delete(&folder, &b).unwrap();
        let both = HashSet::from([program("a.exe"), program("b.exe")]);
        assert_eq!(service.programs_in_use(), Some(both));
        service
            .meta()
            .update(GENERAL_KEY, &a, NoteLook::always_show)
            .unwrap();
        assert_eq!(
            service.programs_in_use(),
            Some(HashSet::from([program("b.exe")]))
        );
    }

    #[test]
    fn a_tab_that_leaves_the_desktop_or_is_deleted_hands_the_window_on() {
        let dir = TempDir::new("service-leave-tab");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let (a, b) = two_tabs(&service);
        service.set_open(&b, false).unwrap();
        assert_eq!(service.meta().get(&a.scope, &a.id).tabs, None);
        assert_eq!(service.meta().get(&b.scope, &b.id).tabs, None);
        let (a, b) = two_tabs(&service);
        service.delete(&folder, &b.id).unwrap();
        let shown = service.meta().get(&a.scope, &a.id);
        assert_eq!((shown.open, shown.tabs), (true, None));
        let gone = service.meta().get(&b.scope, &b.id);
        assert_eq!((gone.open, gone.tabs), (false, None));
    }

    #[test]
    fn only_a_new_note_left_empty_is_removed_behind_its_view() {
        let dir = TempDir::new("service-empty-tab");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let new = |service: &NotesService| {
            let note = service
                .create_untitled(&folder, "New note", NoteColor::Lemon)
                .unwrap();
            NotesService::key(&folder, &note.id).unwrap()
        };
        let empty = new(&service);
        assert!(service.remove_if_empty_new(&empty));
        assert!(service.store().title(&folder, &empty.id).is_err());
        let written = new(&service);
        service
            .store()
            .write_note(&folder, &written.id, "milk")
            .unwrap();
        assert!(!service.remove_if_empty_new(&written));
        let old = service
            .create_with_text(&folder, "Old", "", NoteColor::Lemon)
            .unwrap();
        let old = NotesService::key(&folder, &old).unwrap();
        // `create_with_text` is no new note a person has yet to write in.
        assert!(!service.remove_if_empty_new(&old));
        assert!(service.store().title(&folder, &old.id).is_ok());
    }

    #[test]
    fn a_switch_removes_a_new_note_only_while_it_is_still_empty() {
        let dir = TempDir::new("service-switch-empty");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let new = |service: &NotesService| {
            let (note, _) = service
                .create_untitled_on_desktop(&folder, "New note", NoteColor::Lemon, |_| {})
                .unwrap();
            NotesService::key(&folder, &note.id).unwrap()
        };
        let empty = new(&service);
        let typed = new(&service);
        service
            .write(Editor::Sticky, &folder, &typed.id, "milk", None)
            .unwrap();
        let saved = HashSet::from([empty.clone(), typed.clone()]);
        let applied = service.switch_desk(&[], &saved).unwrap();
        assert_eq!(applied.left.len(), 2);
        assert!(service.store().title(&folder, &empty.id).is_err());
        assert!(service.store().title(&folder, &typed.id).is_ok());
    }

    /// The shown tab, new and empty in its window: removed only while its file is empty too, and
    /// then the tab beside it comes to the front.
    #[test]
    fn a_new_tab_is_removed_only_while_its_file_is_empty() {
        let dir = TempDir::new("service-empty-front-tab");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let (a, b) = two_tabs(&service);
        let new_tab = || {
            let (note, _) = service
                .create_untitled_on_desktop(&folder, "New note", NoteColor::Lemon, |_| {})
                .unwrap();
            let key = NotesService::key(&folder, &note.id).unwrap();
            let front = tabs::front_of(service.meta(), &a);
            assert!(tabs::join(service.meta(), &front, &key, None).unwrap());
            key
        };
        let written = new_tab();
        // Another computer: past this app's editors.
        service
            .store()
            .write_note(&folder, &written.id, "milk")
            .unwrap();
        let look = |key: &NoteKey| {
            let look = service.meta().get(&key.scope, &key.id);
            (look.open, look.tabs)
        };
        let before = [&a, &b, &written].map(look);
        assert!(!service.remove_if_empty_new(&written));
        assert_eq!([&a, &b, &written].map(look), before);
        assert_eq!(tabs::front_of(service.meta(), &a), written);

        service.set_open(&written, false).unwrap();
        let front = tabs::front_of(service.meta(), &a);
        let empty = new_tab();
        assert!(service.remove_if_empty_new(&empty));
        assert!(!look(&empty).0);
        assert_eq!(tabs::front_of(service.meta(), &a), front);
        assert!(look(&a).0 && look(&b).0);
        assert_eq!(tabs::others_of(service.meta(), &a), vec![b]);
    }

    #[test]
    fn a_note_put_back_onto_the_desktop_is_no_longer_a_tab() {
        let dir = TempDir::new("service-reopen-tab");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let a = service
            .create_with_text(&folder, "A", "a", NoteColor::Lemon)
            .unwrap();
        let key = NotesService::key(&folder, &a).unwrap();
        // Left behind by a crash or an older build: closed, but still marked as a tab.
        service
            .meta()
            .update(&key.scope, &key.id, |look| {
                look.tabs = Some(crate::meta::TabPlace {
                    group: 1,
                    order: 0,
                    tab: 1,
                    active: false,
                });
            })
            .unwrap();
        assert_eq!(service.set_open(&key, true).unwrap().tabs, None);
    }

    /// ADR 0015: a pinned note says so in its row, keeps the pin through a rename, the trash and
    /// a new ID, and loses it once it is gone for good; a note that does not exist is not pinned.
    #[test]
    fn pins_live_beside_the_notes_and_follow_them() {
        let dir = TempDir::new("service-pins");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let a = service
            .create_with_text(&folder, "A", "a", NoteColor::Lemon)
            .unwrap();
        let b = service
            .create_with_text(&folder, "B", "b", NoteColor::Lemon)
            .unwrap();
        assert!(service.set_pinned(&folder, &a, true).unwrap());
        let pinned = |service: &NotesService| -> Vec<String> {
            service
                .list_notes(&NoteFolder::general())
                .unwrap()
                .into_iter()
                .filter(|row| row.pinned)
                .map(|row| row.id)
                .collect()
        };
        assert_eq!(pinned(&service), std::slice::from_ref(&a));
        service.rename(&folder, &a, "A renamed", true).unwrap();
        assert_eq!(pinned(&service), std::slice::from_ref(&a));
        let unknown = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
        assert!(service.set_pinned(&folder, unknown, true).is_err());
        service.delete(&folder, &a).unwrap();
        assert!(service.marks().with(|m| m.is_pinned(GENERAL_KEY, &a)));
        let back = service.restore(&folder, &a).unwrap();
        assert_eq!(pinned(&service), [back]);
        // Gone from the list and the trash (its index emptied by hand): the next list drops it.
        service.set_pinned(&folder, &b, true).unwrap();
        service.delete(&folder, &b).unwrap();
        let trash_index = dir.path().join("notes/general/.trash/trash.json");
        let emptied = serde_json::json!({ "version": 1, "items": [] });
        std::fs::write(&trash_index, emptied.to_string()).unwrap();
        service.list_notes(&folder).unwrap();
        assert!(!service.marks().with(|m| m.is_pinned(GENERAL_KEY, &b)));
    }

    /// ADR 0079: a note's symbol shows in its row, its opened note and a search, follows it through
    /// the trash, and only a note that exists gets one.
    #[test]
    fn a_symbol_shows_with_its_note_and_stays_through_the_trash() {
        let dir = TempDir::new("service-symbols");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let a = service
            .create_with_text(&folder, "A", "needle", NoteColor::Lemon)
            .unwrap();
        assert_eq!(
            service.set_symbol(&folder, &a, Some("star")).unwrap(),
            Some("star")
        );
        assert!(service.set_symbol(&folder, &a, Some("nonsense")).is_err());
        let unknown = "00000000-0000-4000-8000-000000000000";
        assert!(service.set_symbol(&folder, unknown, Some("star")).is_err());
        assert_eq!(service.list_notes(&folder).unwrap()[0].symbol, Some("star"));
        assert_eq!(service.open_note(&folder, &a).unwrap().symbol, Some("star"));
        assert_eq!(service.search("needle").unwrap()[0].symbol, Some("star"));
        service.delete(&folder, &a).unwrap();
        service.list_notes(&folder).unwrap();
        let back = service.restore(&folder, &a).unwrap();
        assert_eq!(
            service.open_note(&folder, &back).unwrap().symbol,
            Some("star")
        );
        assert_eq!(service.set_symbol(&folder, &back, None).unwrap(), None);
        assert_eq!(service.list_notes(&folder).unwrap()[0].symbol, None);
    }

    /// ADR 0080: a row names the first image of its note, the thumbnail comes from that image
    /// alone, and it goes from the cache with the note.
    #[test]
    fn a_thumbnail_comes_with_the_image_and_goes_with_the_note() {
        let dir = TempDir::new("service-thumbs");
        let service =
            service(&dir).with_thumbnails(ThumbStore::new(dir.path().join(thumbs::THUMBS_DIR)));
        let cache = dir.path().join(thumbs::THUMBS_DIR);
        let cached = || std::fs::read_dir(&cache).map_or(0, |files| files.count());
        let folder = NoteFolder::general();
        let png = thumbs::tests::png(200, 100);
        let address = images::add(service.store(), &folder, &BASE64.encode(&png)).unwrap();
        let text = format!("Hello\n\n![photo]({address})");
        let with = service
            .create_with_text(&folder, "A", &text, NoteColor::Lemon)
            .unwrap();
        let without = service
            .create_with_text(
                &folder,
                "B",
                "![x](https://example.test/x.png)",
                NoteColor::Lemon,
            )
            .unwrap();
        let rows = service.list_notes(&folder).unwrap();
        let picture = |id: &str| {
            rows.iter()
                .find(|row| row.id == id)
                .unwrap()
                .picture
                .clone()
        };
        assert_eq!(picture(&with), Some(address.clone()));
        assert_eq!(picture(&without), None);
        assert_eq!(
            service
                .thumbnail(&folder, &without, "https://example.test/x.png")
                .unwrap(),
            None
        );
        assert_eq!(cached(), 0);

        let first = service
            .thumbnail(&folder, &with, &address)
            .unwrap()
            .unwrap();
        assert_eq!(first.mime, "image/png");
        assert_eq!(cached(), 1);
        assert_eq!(
            service.thumbnail(&folder, &with, &address).unwrap(),
            Some(first)
        );

        // Deleted: gone at once, and nothing is drawn for the note anymore.
        service.delete(&folder, &with).unwrap();
        assert_eq!(cached(), 0);
        assert_eq!(service.thumbnail(&folder, &with, &address).unwrap(), None);
        assert_eq!(cached(), 0);
        let back = service.restore(&folder, &with).unwrap();
        service
            .thumbnail(&folder, &back, &address)
            .unwrap()
            .unwrap();
        // Locked: gone at once (`locked/moves_tests.rs` has the whole way).
        service
            .forget_thumbnail(&NotesService::key(&folder, &back).unwrap())
            .unwrap();
        assert_eq!(cached(), 0);

        // A damaged image shows nothing.
        std::fs::write(
            dir.path().join("notes/general").join(&address),
            b"\x89PNG\r\n\x1a\nbroken",
        )
        .unwrap();
        assert_eq!(service.thumbnail(&folder, &back, &address).unwrap(), None);
        assert_eq!(cached(), 0);
    }

    /// A note with a picture and its thumbnail drawn; the service, the note, the image's address.
    fn pictured(dir: &TempDir, writable: &Arc<AtomicBool>) -> (NotesService, String, String) {
        let store = NotesStore::new(&dir.path().join("notes"), Arc::clone(writable));
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        let service = NotesService::new(store, meta, categories, marks, templates)
            .with_thumbnails(ThumbStore::new(dir.path().join(thumbs::THUMBS_DIR)));
        let folder = NoteFolder::general();
        let png = thumbs::tests::png(20, 20);
        let address = images::add(service.store(), &folder, &BASE64.encode(&png)).unwrap();
        let id = service
            .create_with_text(&folder, "A", &format!("![p]({address})"), NoteColor::Lemon)
            .unwrap();
        service.thumbnail(&folder, &id, &address).unwrap().unwrap();
        (service, id, address)
    }

    fn cached_files(dir: &TempDir) -> usize {
        std::fs::read_dir(dir.path().join(thumbs::THUMBS_DIR)).map_or(0, |files| files.count())
    }

    /// The clean-up page, several notes at once and merging put notes into the trash on their own
    /// ways: no picture of them stays.
    #[test]
    fn a_thumbnail_goes_on_every_way_into_the_trash() {
        let folder = NoteFolder::general();
        for way in ["cleanup", "many", "merge"] {
            let dir = TempDir::new("thumbs-ways");
            let (service, id, _) = pictured(&dir, &Arc::new(AtomicBool::new(true)));
            assert_eq!(cached_files(&dir), 1, "{way}");
            let version = service.open_note(&folder, &id).unwrap().version;
            match way {
                "cleanup" => {
                    let target = CleanupTarget {
                        folder: folder.clone(),
                        id,
                        version,
                    };
                    assert_eq!(service.cleanup_delete(&[target]).0, vec![None]);
                }
                "many" => {
                    let target = NoteTarget {
                        folder: folder.clone(),
                        id,
                        color: None,
                    };
                    let out = service.change_many(&[target], &BulkChange::Delete);
                    assert!(out.iter().all(Result::is_ok));
                }
                _ => {
                    let other = service
                        .create_with_text(&folder, "B", "b", NoteColor::Lemon)
                        .unwrap();
                    let sources = [id, other].map(|id| MergeSource {
                        folder: folder.clone(),
                        id,
                    });
                    let made = service.merge_notes(&sources, "Both", "Untitled").unwrap();
                    assert_eq!(made.trashed, 2);
                }
            }
            assert_eq!(cached_files(&dir), 0, "{way}");
        }
    }

    /// The person takes the image out of the note, or puts another one in: the old picture of it
    /// does not stay on disk.
    #[test]
    fn a_thumbnail_goes_with_its_image() {
        let dir = TempDir::new("thumbs-replaced");
        let (service, id, _) = pictured(&dir, &Arc::new(AtomicBool::new(true)));
        let folder = NoteFolder::general();
        service.list_notes(&folder).unwrap();
        assert_eq!(cached_files(&dir), 1);
        let other = thumbs::tests::png(30, 30);
        let second = images::add(service.store(), &folder, &BASE64.encode(&other)).unwrap();
        service
            .store()
            .write_note(&folder, &id, &format!("![q]({second})"))
            .unwrap();
        service.list_notes(&folder).unwrap();
        assert_eq!(cached_files(&dir), 0);
        service.thumbnail(&folder, &id, &second).unwrap().unwrap();
        service
            .store()
            .write_note(&folder, &id, "no picture")
            .unwrap();
        service.list_notes(&folder).unwrap();
        assert_eq!(cached_files(&dir), 0);
    }

    /// Moving a note into the shared notes takes its thumbnail at once.
    #[test]
    fn a_thumbnail_goes_with_a_note_moved_away() {
        let dir = TempDir::new("thumbs-moved");
        let (service, id, _) = pictured(&dir, &Arc::new(AtomicBool::new(true)));
        let folder = NoteFolder::general();
        let (_, version) = service.store().read_note_versioned(&folder, &id).unwrap();
        assert!(service.delete_unchanged(&folder, &id, &version).unwrap());
        assert_eq!(cached_files(&dir), 0);
    }

    /// Locking is not done while the thumbnail is still there: the journal tries again.
    #[test]
    fn a_thumbnail_that_stays_is_told_and_goes_later() {
        let dir = TempDir::new("thumbs-stuck");
        let (service, id, _) = pictured(&dir, &Arc::new(AtomicBool::new(true)));
        let folder = NoteFolder::general();
        let key = NotesService::key(&folder, &id).unwrap();
        let cache = dir.path().join(thumbs::THUMBS_DIR);
        let file = std::fs::read_dir(&cache)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        {
            // Held open without sharing (Windows), or in a folder nothing can be removed from.
            #[cfg(windows)]
            let _held = {
                use std::os::windows::fs::OpenOptionsExt as _;
                std::fs::OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&file)
                    .unwrap()
            };
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                std::fs::set_permissions(&cache, std::fs::Permissions::from_mode(0o500)).unwrap();
            }
            assert!(service.forget_thumbnail(&key).is_err());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                std::fs::set_permissions(&cache, std::fs::Permissions::from_mode(0o700)).unwrap();
            }
        }
        assert!(file.exists());
        service.forget_thumbnail(&key).unwrap();
        assert!(!file.exists());
    }

    /// Another program deleted the note while the notes cannot be written: the list still drops
    /// its thumbnail.
    #[test]
    fn a_read_only_list_drops_thumbnails_of_gone_notes() {
        let dir = TempDir::new("thumbs-read-only");
        let writable = Arc::new(AtomicBool::new(true));
        let (service, id, _) = pictured(&dir, &writable);
        let folder = NoteFolder::general();
        std::fs::remove_file(service.store().note_path(&folder, &id).unwrap()).unwrap();
        writable.store(false, Ordering::Relaxed);
        service.list_notes(&folder).unwrap();
        assert_eq!(cached_files(&dir), 0);
    }

    /// The start clears what belongs to no note any more, also half written files, and leaves
    /// everything alone while the notes folder is not there.
    #[test]
    fn the_start_sweeps_thumbnails_nothing_shows() {
        let dir = TempDir::new("thumbs-sweep");
        let (service, _, _) = pictured(&dir, &Arc::new(AtomicBool::new(true)));
        let cache = dir.path().join(thumbs::THUMBS_DIR);
        for name in ["general~gone~ab.png", "other~a~ab.png", ".left.tmp"] {
            std::fs::write(cache.join(name), b"x").unwrap();
        }
        let away = dir.path().join("away");
        std::fs::rename(dir.path().join("notes"), &away).unwrap();
        service.sweep_thumbnails();
        assert_eq!(cached_files(&dir), 4);
        std::fs::rename(&away, dir.path().join("notes")).unwrap();
        service.sweep_thumbnails();
        assert_eq!(cached_files(&dir), 1);
    }

    #[test]
    fn switching_pictures_off_empties_the_cache_and_keeps_nothing() {
        let dir = TempDir::new("thumbs-off");
        let (service, id, address) = pictured(&dir, &Arc::new(AtomicBool::new(true)));
        let folder = NoteFolder::general();
        service.keep_thumbnails(false);
        assert_eq!(cached_files(&dir), 0);
        // A look that was still under way is answered, but leaves no file.
        assert!(service.thumbnail(&folder, &id, &address).unwrap().is_some());
        assert_eq!(cached_files(&dir), 0);
        service.keep_thumbnails(true);
        service.thumbnail(&folder, &id, &address).unwrap().unwrap();
        assert_eq!(cached_files(&dir), 1);
    }

    #[test]
    #[ignore = "timing, run by hand in release"]
    fn timing_of_5000_notes_with_pictures() {
        let dir = TempDir::new("thumbs-timing");
        let service =
            service(&dir).with_thumbnails(ThumbStore::new(dir.path().join(thumbs::THUMBS_DIR)));
        let folder = NoteFolder::general();
        let png = thumbs::tests::png(4000, 3000);
        let address = images::add(service.store(), &folder, &BASE64.encode(&png)).unwrap();
        let filler = "Garden, shopping and a talk about the roof.\n\n".repeat(60);
        let text = format!("{filler}![photo]({address})");
        let first = service
            .create_with_text(&folder, "n0", &text, NoteColor::Lemon)
            .unwrap();
        // Written past the store: each create rewrites the index, which is not what is timed.
        let scope = dir.path().join("notes/general");
        for n in 1..5_000 {
            std::fs::write(scope.join(format!("n{n}.md")), &text).unwrap();
        }
        service.list_notes(&folder).unwrap();
        let started = std::time::Instant::now();
        let rows = service.list_notes(&folder).unwrap();
        println!("list of {}: {:?}", rows.len(), started.elapsed());
        let started = std::time::Instant::now();
        let looked = (0..5_000)
            .filter(|_| thumbs::first_image(&text).is_some())
            .count();
        println!("first image of {looked} texts: {:?}", started.elapsed());
        for round in ["drawn", "from the cache"] {
            let started = std::time::Instant::now();
            service
                .thumbnail(&folder, &first, &address)
                .unwrap()
                .unwrap();
            println!("12 MP picture {round}: {:?}", started.elapsed());
        }
    }

    fn ids(rows: Vec<NoteRow>) -> Vec<String> {
        rows.into_iter().map(|row| row.id).collect()
    }

    /// ADR 0032: an archived note leaves the list and the counts, shows in the archive's list with
    /// its pin, color and categories, is still found by a search with a mark, keeps its place
    /// through a rename, the trash and a new ID, and goes back with one call.
    #[test]
    fn an_archived_note_leaves_the_list_and_keeps_its_marks() {
        let dir = TempDir::new("service-archive");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let a = service
            .create_with_text(&folder, "Alpha", "needle a", NoteColor::Mint)
            .unwrap();
        let b = service
            .create_with_text(&folder, "Beta", "needle b", NoteColor::Lemon)
            .unwrap();
        service.set_pinned(&folder, &a, true).unwrap();
        assert!(service.set_archived(&folder, &a, true).unwrap());
        assert_eq!(
            ids(service.list_notes(&folder).unwrap()),
            std::slice::from_ref(&b)
        );
        let archive = service.list_archive(&folder).unwrap();
        assert_eq!(ids(archive.clone()), std::slice::from_ref(&a));
        assert!(archive[0].archived && archive[0].pinned);
        assert_eq!(archive[0].color, NoteColor::Mint);
        assert!(service.open_note(&folder, &a).unwrap().archived);
        assert!(!service.open_note(&folder, &b).unwrap().archived);
        // The counts of the sidebar leave it out, the scope itself stays.
        let general = |service: &NotesService| {
            service
                .list_folders()
                .unwrap()
                .into_iter()
                .find(|info| info.folder_key == GENERAL_KEY)
                .unwrap()
        };
        assert_eq!(general(&service).note_count, 1);
        assert_eq!(general(&service).archived_count, 1);
        // A search still finds it, with the mark; links and titles name it still.
        let hits = service.search("needle").unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().any(|hit| hit.hit.id == a && hit.archived));
        assert!(hits.iter().any(|hit| hit.hit.id == b && !hit.archived));
        let titles: HashSet<String> = service
            .note_titles()
            .unwrap()
            .into_iter()
            .map(|target| target.id)
            .collect();
        assert!(titles.contains(&a));
        // A rename keeps it archived; so does the trash, also under a new ID.
        service.rename(&folder, &a, "Alpha 2", true).unwrap();
        assert_eq!(
            ids(service.list_archive(&folder).unwrap()),
            std::slice::from_ref(&a)
        );
        service.delete(&folder, &a).unwrap();
        assert!(service.marks().with(|m| m.is_archived(GENERAL_KEY, &a)));
        assert!(service.list_archive(&folder).unwrap().is_empty());
        assert_eq!(general(&service).note_count, 1);
        let back = service.restore(&folder, &a).unwrap();
        assert_eq!(
            ids(service.list_archive(&folder).unwrap()),
            std::slice::from_ref(&back)
        );
        assert_eq!(
            ids(service.list_notes(&folder).unwrap()),
            std::slice::from_ref(&b)
        );
        // Brought back, it is in the list again, still pinned.
        assert!(!service.set_archived(&folder, &back, false).unwrap());
        let listed = service.list_notes(&folder).unwrap();
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().all(|row| !row.archived));
        assert!(listed.iter().any(|row| row.id == back && row.pinned));
        assert!(service.list_archive(&folder).unwrap().is_empty());
        assert_eq!(general(&service).note_count, 2);
        // A note that does not exist is not archived.
        let unknown = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
        assert!(service.set_archived(&folder, unknown, true).is_err());
    }

    /// ADR 0032: the archive of a note gone for good is cleaned up with the other marks, and a
    /// project whose notes are all archived stays among the scopes.
    #[test]
    fn the_archive_is_cleaned_up_and_a_project_of_archived_notes_stays() {
        let dir = TempDir::new("service-archive-prune");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let b = service
            .create_with_text(&folder, "B", "b", NoteColor::Lemon)
            .unwrap();
        service.set_archived(&folder, &b, true).unwrap();
        service.delete(&folder, &b).unwrap();
        let trash_index = dir.path().join("notes/general/.trash/trash.json");
        let emptied = serde_json::json!({ "version": 1, "items": [] });
        std::fs::write(&trash_index, emptied.to_string()).unwrap();
        service.list_notes(&folder).unwrap();
        assert!(!service.marks().with(|m| m.is_archived(GENERAL_KEY, &b)));

        let project = NoteFolder::at(dir.path().join("work"));
        let p = service
            .create_with_text(&project, "P", "p", NoteColor::Sky)
            .unwrap();
        service.set_archived(&project, &p, true).unwrap();
        let folders = service.list_folders().unwrap();
        let work = folders.iter().find(|info| info.path.is_some()).unwrap();
        assert_eq!((work.note_count, work.archived_count), (0, 1));
        assert!(service.list_notes(&project).unwrap().is_empty());
    }

    /// ADR 0032: archiving needs writable notes, a note that exists and a note off the desktop;
    /// bringing it back needs writable notes and a note that exists.
    #[test]
    fn archiving_refuses_read_only_and_a_note_on_the_desktop() {
        let dir = TempDir::new("service-archive-refused");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Desk", "x", NoteColor::Lemon)
            .unwrap();
        let key = NotesService::key(&folder, &id).unwrap();
        service.set_open(&key, true).unwrap();
        let code = |error: ServiceError| error.code();
        assert_eq!(
            code(service.set_archived(&folder, &id, true).unwrap_err()),
            "on-desktop"
        );
        assert!(!service.marks().with(|m| m.is_archived(GENERAL_KEY, &id)));
        service.set_open(&key, false).unwrap();
        assert!(service.set_archived(&folder, &id, true).unwrap());

        let read_only = TempDir::new("service-archive-read-only");
        let writable = Arc::new(AtomicBool::new(true));
        let store = NotesStore::new(&read_only.path().join("notes"), writable.clone());
        let meta = MetaStore::open(&read_only.path().join("meta.json"), MetaWrites::Allowed);
        let categories = CategoryStore::open(
            &read_only.path().join("categories.json"),
            MetaWrites::Allowed,
        );
        let (marks, templates) = crate::test_support::own_stores(read_only.path());
        let locked = NotesService::new(store, meta, categories, marks, templates);
        let note = locked
            .create_with_text(&folder, "Locked", "x", NoteColor::Lemon)
            .unwrap();
        writable.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            code(locked.set_archived(&folder, &note, true).unwrap_err()),
            "read-only"
        );
        assert!(!read_only.path().join("marks.json").exists());
    }

    /// ADR 0032: a note put on the desktop leaves the archive in the same step, so no note is
    /// both; taking it off the desktop again leaves it in the list.
    #[test]
    fn putting_an_archived_note_on_the_desktop_takes_it_out_of_the_archive() {
        let dir = TempDir::new("service-archive-desk");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Done", "x", NoteColor::Lemon)
            .unwrap();
        let key = NotesService::key(&folder, &id).unwrap();
        service.set_archived(&folder, &id, true).unwrap();
        let look = service.set_open(&key, true).unwrap();
        assert!(look.open);
        assert!(!service.marks().with(|m| m.is_archived(GENERAL_KEY, &id)));
        assert_eq!(
            ids(service.list_notes(&folder).unwrap()),
            std::slice::from_ref(&id)
        );
        assert!(service.list_archive(&folder).unwrap().is_empty());
        service.set_open(&key, false).unwrap();
        assert_eq!(ids(service.list_notes(&folder).unwrap()), [id]);
    }

    /// ADR 0032: the overview counts archived notes apart without writing anything, and a scope it
    /// cannot read does not end it for the others.
    #[test]
    fn the_overview_reads_only_and_survives_an_unreadable_scope() {
        let dir = TempDir::new("service-archive-overview");
        let service = service(&dir);
        let general = NoteFolder::general();
        let a = service
            .create_with_text(&general, "A", "a", NoteColor::Lemon)
            .unwrap();
        service
            .create_with_text(&general, "B", "b", NoteColor::Lemon)
            .unwrap();
        service.set_archived(&general, &a, true).unwrap();
        let project = NoteFolder::at(dir.path().join("work"));
        let p = service
            .create_with_text(&project, "P", "p", NoteColor::Sky)
            .unwrap();
        service.set_archived(&project, &p, true).unwrap();
        // A file that came from outside: a listing that opens the scope would adopt it into the
        // index and write `folder.json`.
        std::fs::write(dir.path().join("notes/general/stray.md"), "from outside").unwrap();
        let index = dir.path().join("notes/general/folder.json");
        let before = std::fs::read(&index).unwrap();
        let broken = dir.path().join("notes").join(folder_key(&project).unwrap());
        std::fs::write(broken.join("folder.json"), "{ not json").unwrap();
        let folders = service.list_folders().unwrap();
        assert_eq!(std::fs::read(&index).unwrap(), before);
        let general_info = folders
            .iter()
            .find(|info| info.folder_key == GENERAL_KEY)
            .unwrap();
        assert_eq!(
            (general_info.note_count, general_info.archived_count),
            (1, 1)
        );
    }

    /// ADR 0032 (security review): what must hold before a sticky note is taken off the desktop
    /// for archiving is checked first: read only and a note that does not exist end it.
    #[test]
    fn archiving_is_checked_before_anything_is_acted_on() {
        let dir = TempDir::new("service-archive-check");
        let writable = Arc::new(AtomicBool::new(true));
        let store = NotesStore::new(&dir.path().join("notes"), writable.clone());
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        let service = NotesService::new(store, meta, categories, marks, templates);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "N", "x", NoteColor::Lemon)
            .unwrap();
        service.check_archivable(&folder, &id).unwrap();
        let unknown = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
        assert!(service.check_archivable(&folder, unknown).is_err());
        writable.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            service.check_archivable(&folder, &id).unwrap_err().code(),
            "read-only"
        );
    }

    /// ADR 0032: the open tasks leave an archived note's tasks out and take them back with it.
    #[test]
    fn open_tasks_leave_archived_notes_out() {
        let dir = TempDir::new("service-archive-tasks");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "- [ ] one", NoteColor::Lemon)
            .unwrap();
        let count = |service: &NotesService| {
            service
                .open_tasks(std::slice::from_ref(&NoteFolder::general()))
                .unwrap()
                .notes
                .len()
        };
        assert_eq!(count(&service), 1);
        service.set_archived(&folder, &id, true).unwrap();
        assert_eq!(count(&service), 0);
        service.set_archived(&folder, &id, false).unwrap();
        assert_eq!(count(&service), 1);
    }

    /// ADR 0032: the note of the day and a branch's note come out of the archive when their button
    /// finds them, and no second note is made for either.
    #[test]
    fn the_buttons_of_the_day_and_the_branch_take_notes_out_of_the_archive() {
        let dir = TempDir::new("service-archive-buttons");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let day = "2026-12-20";
        let title = "Sonntag, 20. Dezember 2026";
        let made = service
            .create_today(day, title, NoteColor::Mint)
            .unwrap()
            .note;
        service.set_archived(&folder, &made.id, true).unwrap();
        // Looking is what the button does: the note comes back, nothing new is made.
        let found = service.find_today(day, title).unwrap().unwrap();
        assert_eq!(found.id, made.id);
        assert!(!service
            .marks()
            .with(|m| m.is_archived(GENERAL_KEY, &made.id)));
        service.set_archived(&folder, &made.id, true).unwrap();
        let again = service.create_today(day, title, NoteColor::Mint).unwrap();
        assert!(again.existed);
        assert_eq!(again.note.id, made.id);
        assert!(!again.note.archived);
        assert_eq!(service.list_notes(&folder).unwrap().len(), 1);
        // Lost record: found by its title, still archived before the button.
        let other = service
            .create_with_text(&folder, "Montag, 21. Dezember 2026", "x", NoteColor::Lemon)
            .unwrap();
        service.set_archived(&folder, &other, true).unwrap();
        let by_title = service
            .find_today("2026-12-21", "Montag, 21. Dezember 2026")
            .unwrap()
            .unwrap();
        assert_eq!(by_title.id, other);
        assert!(!service.marks().with(|m| m.is_archived(GENERAL_KEY, &other)));

        let project = dir.path().join("web app");
        git_repository(
            &project,
            "ref: refs/heads/feature/login
",
        );
        let at = NoteFolder::at(&project);
        let note = service
            .create_branch(&at, "feature/login", NoteColor::Mint)
            .unwrap()
            .note;
        service.set_archived(&at, &note.id, true).unwrap();
        let again = service
            .create_branch(&at, "feature/login", NoteColor::Mint)
            .unwrap();
        assert!(again.existed);
        assert_eq!(again.note.id, note.id);
        assert!(!again.note.archived);
        service.set_archived(&at, &note.id, true).unwrap();
        let looked = service.find_branch(&at).unwrap().unwrap().note.unwrap();
        assert_eq!(looked.id, note.id);
        assert!(!service
            .marks()
            .with(|m| m.is_archived(&note_scope(&at), &note.id)));
        assert_eq!(service.list_notes(&at).unwrap().len(), 1);
    }

    fn note_scope(folder: &NoteFolder) -> String {
        folder_key(folder).unwrap()
    }

    /// ADR 0015: the note of the day is found by its record however it was renamed, by its exact
    /// title without a record, never in the trash, and a new day gets a new one.
    #[test]
    fn the_note_of_the_day_is_found_again_and_made_once() {
        let dir = TempDir::new("service-today");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let day = "2026-11-29";
        let title = "Sonntag, 29. November 2026";
        assert_eq!(service.find_today(day, title).unwrap(), None);
        let created = service.create_today(day, title, NoteColor::Mint).unwrap();
        assert!(!created.existed);
        let made = created.note;
        assert_eq!(made.title, title);
        assert!(!made.auto_titled);
        assert_eq!(made.color, NoteColor::Mint);
        // Twice is once, and the second answer says it was there, with its text.
        service
            .write(Editor::Hub, &folder, &made.id, "Bestehend", None)
            .unwrap();
        let again = service.create_today(day, title, NoteColor::Mint).unwrap();
        assert!(again.existed);
        assert_eq!(again.note.id, made.id);
        assert_eq!(again.note.text, "Bestehend");
        service.rename(&folder, &made.id, "Plan", true).unwrap();
        let found = service.find_today(day, title).unwrap().unwrap();
        assert_eq!(found.id, made.id);
        assert!(!found.on_desktop);
        let next = "2026-11-30";
        let next_title = "Montag, 30. November 2026";
        assert_eq!(service.find_today(next, next_title).unwrap(), None);
        // Without the record (another PC made it): by its exact title, then recorded.
        let other = service
            .create_with_text(&folder, next_title, "x", NoteColor::Lemon)
            .unwrap();
        let by_title = service.find_today(next, next_title).unwrap().unwrap();
        assert_eq!(by_title.id, other);
        assert_eq!(service.marks().refresh().today(next), Some(other.as_str()));
        // In the trash it is none.
        service.delete(&folder, &other).unwrap();
        assert_eq!(service.find_today(next, next_title).unwrap(), None);
        assert!(service.find_today("2026-11-31", title).is_err());
    }

    /// ADR 0015: a note's saved text becomes a template under its title, a second one numbered;
    /// renaming, deleting and undoing follow the template rules.
    #[test]
    fn a_note_is_saved_as_a_template() {
        let dir = TempDir::new("service-templates");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let text = "# Week\n\n- [ ] ";
        let id = service
            .create_with_text(&folder, "Weekly review", text, NoteColor::Lemon)
            .unwrap();
        let first = service.save_template(&folder, &id).unwrap();
        assert_eq!(first.name, "Weekly review");
        assert_eq!(first.text, text);
        let second = service.save_template(&folder, &id).unwrap();
        assert_eq!(second.name, "Weekly review 2");
        service.rename_template(&second.id, "Week").unwrap();
        // Named in capitals, it is still that template; the answer carries the normalized ID.
        let deleted = service.delete_template(&first.id.to_uppercase()).unwrap();
        assert_eq!(deleted.id, first.id);
        assert_eq!(deleted.position, 0);
        assert_eq!(
            service.restore_template("not-an-id").unwrap_err().code(),
            "invalid-id"
        );
        assert_eq!(service.list_templates().len(), 1);
        // Undo names the ID only; one the backend does not keep is not found.
        let unknown = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
        assert_eq!(
            service.restore_template(unknown).unwrap_err().code(),
            "not-found"
        );
        service.restore_template(&first.id.to_uppercase()).unwrap();
        // Undone once: a second undo has nothing kept.
        assert_eq!(
            service.restore_template(&first.id).unwrap_err().code(),
            "not-found"
        );
        let names: Vec<String> = service
            .list_templates()
            .into_iter()
            .map(|template| template.name)
            .collect();
        assert_eq!(names, ["Weekly review", "Week"]);
        assert!(dir.path().join("templates.json").is_file());
    }

    /// ADR 0015, read only: pins, templates and the note of the day change nothing, and finding
    /// the note of the day by its title records nothing.
    #[test]
    fn read_only_pins_and_templates_change_nothing() {
        let dir = TempDir::new("service-own-read-only");
        let writable = Arc::new(AtomicBool::new(true));
        let store = NotesStore::new(&dir.path().join("notes"), writable.clone());
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        let service = NotesService::new(store, meta, categories, marks, templates);
        let folder = NoteFolder::general();
        let title = "Montag, 30. November 2026";
        let id = service
            .create_with_text(&folder, title, "x", NoteColor::Lemon)
            .unwrap();
        writable.store(false, std::sync::atomic::Ordering::SeqCst);
        let code = |error: ServiceError| error.code();
        assert_eq!(
            code(service.set_pinned(&folder, &id, true).unwrap_err()),
            "read-only"
        );
        assert_eq!(
            code(service.save_template(&folder, &id).unwrap_err()),
            "read-only"
        );
        let made = service.create_today("2026-11-29", "Sonntag", NoteColor::Lemon);
        assert_eq!(code(made.unwrap_err()), "read-only");
        let found = service.find_today("2026-11-30", title).unwrap();
        assert_eq!(found.map(|f| f.id), Some(id));
        assert!(!dir.path().join("marks.json").exists());
        assert!(!dir.path().join("templates.json").exists());
    }

    /// ADR 0015 with ADR 0012, R1: a note of the day made in this run and empty again goes on
    /// quit; one with text stays, and so does an empty one this run only found.
    #[test]
    fn an_empty_note_of_the_day_made_in_this_run_goes_on_quit() {
        let dir = TempDir::new("service-today-quit");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let made = service
            .create_today("2026-11-29", "Sonntag, 29. November 2026", NoteColor::Lemon)
            .unwrap()
            .note;
        service
            .write(Editor::Hub, &folder, &made.id, "Zahnarzt", None)
            .unwrap();
        assert_eq!(service.remove_empty_new_notes(), 0);
        service
            .write(Editor::Hub, &folder, &made.id, " \n", None)
            .unwrap();
        assert_eq!(service.remove_empty_new_notes(), 1);
        assert!(service.list_notes(&folder).unwrap().is_empty());

        // Found, not made, in this run: an empty one stays.
        let title = "Montag, 30. November 2026";
        let found = service
            .create_with_text(&folder, title, "", NoteColor::Lemon)
            .unwrap();
        let again = service
            .create_today("2026-11-30", title, NoteColor::Lemon)
            .unwrap();
        assert!(again.existed);
        assert_eq!(again.note.id, found);
        assert_eq!(service.remove_empty_new_notes(), 0);
        assert_eq!(service.list_notes(&folder).unwrap().len(), 1);

        // Renamed by the person, it is theirs: an empty one stays as well.
        let other = service
            .create_today("2026-12-01", "Dienstag, 1. Dezember 2026", NoteColor::Lemon)
            .unwrap()
            .note;
        service.rename(&folder, &other.id, "Plan", true).unwrap();
        assert_eq!(service.remove_empty_new_notes(), 0);
    }

    /// A repository as git lays it out, its HEAD naming `head` (ADR 0027): files only, no git.
    fn git_repository(at: &std::path::Path, head: &str) -> std::path::PathBuf {
        let git = at.join(".git");
        std::fs::create_dir_all(git.join("refs/heads")).unwrap();
        std::fs::create_dir_all(git.join("objects")).unwrap();
        std::fs::write(git.join("HEAD"), head).unwrap();
        git
    }

    /// ADR 0027: the note of a project's branch is found by its record however it is renamed,
    /// else by its exact title; it is made only when asked, once, with the branch as its title and
    /// a file name without the slash; another branch leads to another note, and a note in the
    /// trash is none.
    #[test]
    fn the_note_of_a_branch_is_found_and_made_once() {
        let dir = TempDir::new("service-branch");
        let service = service(&dir);
        let project = dir.path().join("web app");
        let git = git_repository(&project, "ref: refs/heads/feature/login\n");
        let repository = crate::branch::repository_key(&git);
        let folder = NoteFolder::at(&project);
        let shown = service.project_branch(&folder).unwrap();
        assert_eq!(shown.branch, "feature/login");
        assert_eq!(shown.title, "feature/login");
        let looked = service.find_branch(&folder).unwrap().unwrap();
        assert_eq!(looked.branch, shown);
        assert_eq!(looked.note, None);
        // Looking made nothing.
        assert!(service.list_notes(&folder).unwrap().is_empty());

        let made = service
            .create_branch(&folder, "feature/login", NoteColor::Mint)
            .unwrap();
        assert!(!made.existed);
        assert_eq!(made.note.title, "feature/login");
        assert_eq!(made.note.color, NoteColor::Mint);
        assert!(!made.note.auto_titled);
        let file = service.store().note_path(&folder, &made.note.id).unwrap();
        assert_eq!(file.file_name().unwrap(), "feature_login.md");
        assert_eq!(
            service
                .marks()
                .refresh()
                .branch(&repository, "feature/login")
                .map(|record| record.note.clone()),
            Some(made.note.id.clone())
        );
        // Twice is once, and the answer says it was there, with its text.
        service
            .write(Editor::Hub, &folder, &made.note.id, "Plan", None)
            .unwrap();
        let again = service
            .create_branch(&folder, "feature/login", NoteColor::Mint)
            .unwrap();
        assert!(again.existed);
        assert_eq!(again.note.id, made.note.id);
        assert_eq!(again.note.text, "Plan");
        // Renamed, it is still the branch's.
        service
            .rename(&folder, &made.note.id, "Login form", true)
            .unwrap();
        let found = service.find_branch(&folder).unwrap().unwrap().note.unwrap();
        assert_eq!(found.id, made.note.id);
        assert_eq!(found.path, project);
        assert!(!found.on_desktop);

        // The branch switched: another note, none yet.
        std::fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        assert_eq!(service.find_branch(&folder).unwrap().unwrap().note, None);
        // One made by hand or in Hangar under the branch's name is found, then recorded.
        let by_hand = service
            .create_with_text(&folder, "main", "x", NoteColor::Lemon)
            .unwrap();
        let by_title = service.find_branch(&folder).unwrap().unwrap().note.unwrap();
        assert_eq!(by_title.id, by_hand);
        assert_eq!(
            service
                .marks()
                .refresh()
                .branch(&repository, "main")
                .map(|record| record.note.clone()),
            Some(by_hand.clone())
        );
        // In the trash it is none.
        service.delete(&folder, &by_hand).unwrap();
        assert_eq!(service.find_branch(&folder).unwrap().unwrap().note, None);

        // Back on the first branch, its note is there again.
        std::fs::write(git.join("HEAD"), "ref: refs/heads/feature/login\n").unwrap();
        let back = service.find_branch(&folder).unwrap().unwrap().note.unwrap();
        assert_eq!(back.id, made.note.id);
    }

    /// ADR 0027: no branch, no offer: General, a detached HEAD, a branch git would refuse; a
    /// branch's note is made only for a branch git accepts and a folder in a repository.
    #[test]
    fn without_a_branch_there_is_no_note_of_one() {
        let dir = TempDir::new("service-branch-none");
        let service = service(&dir);
        let general = NoteFolder::general();
        assert_eq!(service.project_branch(&general), None);
        assert_eq!(service.find_branch(&general).unwrap(), None);
        let code = |error: ServiceError| error.code();
        assert_eq!(
            code(
                service
                    .create_branch(&general, "main", NoteColor::Lemon)
                    .unwrap_err()
            ),
            "invalid"
        );
        let project = dir.path().join("detached");
        let git = git_repository(&project, "0123456789abcdef0123456789abcdef01234567\n");
        let folder = NoteFolder::at(&project);
        assert_eq!(service.project_branch(&folder), None);
        assert_eq!(service.find_branch(&folder).unwrap(), None);
        // A draft opened for a branch is still made once HEAD moved on: the repository is known.
        let made = service
            .create_branch(&folder, "topic", NoteColor::Lemon)
            .unwrap();
        assert_eq!(made.note.title, "topic");
        std::fs::write(git.join("HEAD"), "ref: refs/heads/.invalid\n").unwrap();
        assert_eq!(service.project_branch(&folder), None);
        for bad in ["", "a..b", "-x", "a b", "x\u{0}"] {
            assert_eq!(
                code(
                    service
                        .create_branch(&folder, bad, NoteColor::Lemon)
                        .unwrap_err()
                ),
                "invalid",
                "{bad:?}"
            );
        }
        // A folder that is no repository (its own `.git` is not a git folder or file of git's).
        let plain = dir.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(plain.join(".git"), "not a pointer").unwrap();
        assert_eq!(
            code(
                service
                    .create_branch(&NoteFolder::at(&plain), "main", NoteColor::Lemon)
                    .unwrap_err()
            ),
            "invalid"
        );
    }

    /// ADR 0027: worktrees of one repository share the notes of their branches; the note opens
    /// in the project of the worktree it was made in.
    #[test]
    fn worktrees_share_the_notes_of_their_branches() {
        let dir = TempDir::new("service-branch-worktrees");
        let service = service(&dir);
        let main = dir.path().join("main");
        let git = git_repository(&main, "ref: refs/heads/main\n");
        let linked = git.join("worktrees").join("wt");
        std::fs::create_dir_all(&linked).unwrap();
        std::fs::write(linked.join("HEAD"), "ref: refs/heads/feature/x\n").unwrap();
        std::fs::write(linked.join("commondir"), "../..\n").unwrap();
        // Git names the worktree's `.git` file back; only then is it the repository's.
        std::fs::write(linked.join("gitdir"), "../../../../wt/.git\n").unwrap();
        let worktree = dir.path().join("wt");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::write(worktree.join(".git"), "gitdir: ../main/.git/worktrees/wt\n").unwrap();
        let in_worktree = NoteFolder::at(&worktree);
        let made = service
            .create_branch(&in_worktree, "feature/x", NoteColor::Sky)
            .unwrap();
        assert!(!made.existed);

        // The branch is checked out in the main folder now (the worktree was removed).
        std::fs::write(git.join("HEAD"), "ref: refs/heads/feature/x\n").unwrap();
        let in_main = NoteFolder::at(&main);
        let found = service
            .find_branch(&in_main)
            .unwrap()
            .unwrap()
            .note
            .unwrap();
        assert_eq!(found.id, made.note.id);
        assert_eq!(found.path, worktree);
        let again = service
            .create_branch(&in_main, "feature/x", NoteColor::Sky)
            .unwrap();
        assert!(again.existed);
        assert_eq!(again.note.path.as_deref(), Some(worktree.as_path()));
        assert!(service.list_notes(&in_main).unwrap().is_empty());
    }

    /// ADR 0027 with ADR 0015's rules: read only makes no note of a branch and records nothing;
    /// one made in this run and left empty goes on quit; a full project refuses a new one.
    #[test]
    fn notes_of_branches_keep_the_rules_of_new_notes() {
        let dir = TempDir::new("service-branch-rules");
        let writable = Arc::new(AtomicBool::new(true));
        let store = NotesStore::new(&dir.path().join("notes"), writable.clone()).with_max_notes(2);
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        let service = NotesService::new(store, meta, categories, marks, templates);
        let project = dir.path().join("p");
        let git = git_repository(&project, "ref: refs/heads/main\n");
        let folder = NoteFolder::at(&project);

        let made = service
            .create_branch(&folder, "main", NoteColor::Lemon)
            .unwrap()
            .note;
        assert_eq!(service.remove_empty_new_notes(), 1);
        assert!(service.list_notes(&folder).unwrap().is_empty());
        assert!(service
            .list_trash(&folder)
            .unwrap()
            .iter()
            .any(|row| row.id == made.id));

        // At the limit of notes per project, as every new note.
        service
            .create_with_text(&folder, "one", "1", NoteColor::Lemon)
            .unwrap();
        service
            .create_with_text(&folder, "two", "2", NoteColor::Lemon)
            .unwrap();
        let full = service
            .create_branch(&folder, "main", NoteColor::Lemon)
            .unwrap_err();
        assert_eq!(full.code(), "too-large");

        // Read only: found by its title, recorded nowhere; made nowhere.
        std::fs::write(git.join("HEAD"), "ref: refs/heads/two\n").unwrap();
        writable.store(false, std::sync::atomic::Ordering::SeqCst);
        let marks_before = std::fs::read(dir.path().join("marks.json")).ok();
        let found = service.find_branch(&folder).unwrap().unwrap().note;
        assert!(found.is_some());
        assert_eq!(
            std::fs::read(dir.path().join("marks.json")).ok(),
            marks_before
        );
        assert_eq!(
            service
                .create_branch(&folder, "other", NoteColor::Lemon)
                .unwrap_err()
                .code(),
            "read-only"
        );
    }

    /// ADR 0012, R3: a new note nothing was written into goes without the trash; one that ever
    /// had text goes into the trash as always, also once it is empty again.
    #[test]
    fn a_never_written_new_note_goes_without_the_trash() {
        let dir = TempDir::new("service-blank-delete");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let blank = service
            .create_untitled(&folder, "Notiz", NoteColor::Lemon)
            .unwrap();
        service.delete(&folder, &blank.id).unwrap();
        assert!(service.list_notes(&folder).unwrap().is_empty());
        assert!(service.list_trash(&folder).unwrap().is_empty());
        let general = dir.path().join("notes/general");
        let files: Vec<_> = std::fs::read_dir(&general)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "md"))
            .collect();
        assert!(files.is_empty(), "{files:?}");

        let typed = service
            .create_untitled(&folder, "Notiz", NoteColor::Lemon)
            .unwrap();
        service
            .write(Editor::Hub, &folder, &typed.id, "Einkaufen", None)
            .unwrap();
        service
            .write(Editor::Hub, &folder, &typed.id, "", None)
            .unwrap();
        service.delete(&folder, &typed.id).unwrap();
        assert_eq!(service.list_trash(&folder).unwrap().len(), 1);
    }

    /// ADR 0012, R1: an empty one-click note survives neither quitting nor a crash. On quit it
    /// goes; after a restart (a new service over the same files) it is taken up again as a new,
    /// provisional note, so closing or quitting removes it as in the run that made it.
    #[test]
    fn an_empty_new_note_goes_on_quit_and_after_a_restart() {
        let dir = TempDir::new("service-blank-restart");
        let folder = NoteFolder::general();
        let first = service(&dir);
        let (empty, _) = first
            .create_untitled_on_desktop(&folder, "Notiz", NoteColor::Lemon, |_| {})
            .unwrap();
        let (written, _) = first
            .create_untitled_on_desktop(&folder, "Notiz", NoteColor::Lemon, |_| {})
            .unwrap();
        first
            .write(Editor::Sticky, &folder, &written.id, "Einkaufen", None)
            .unwrap();
        // Quit: only the empty one goes, and it is no longer on the desktop.
        assert_eq!(first.remove_empty_new_notes(), 1);
        let ids: Vec<String> = first
            .list_notes(&folder)
            .unwrap()
            .into_iter()
            .map(|row| row.id)
            .collect();
        assert_eq!(ids, vec![written.id.clone()]);
        assert!(first.list_trash(&folder).unwrap().is_empty());
        assert!(first
            .meta()
            .open_notes()
            .iter()
            .all(|(_, id, _)| *id != empty.id));

        // A crash instead: the empty note is still on the desktop, the new service knows nothing.
        let (left, _) = first
            .create_untitled_on_desktop(&folder, "Notiz", NoteColor::Lemon, |_| {})
            .unwrap();
        drop(first);
        let second = service(&dir);
        let key = |id: &str| NotesService::key(&folder, id).unwrap();
        assert!(!second.open_note(&folder, &left.id).unwrap().auto_titled);
        assert!(second.readopt_blank(&key(&left.id)));
        // Written notes and real titles are not taken up.
        assert!(!second.readopt_blank(&key(&written.id)));
        assert!(second.open_note(&folder, &left.id).unwrap().auto_titled);
        assert_eq!(second.blank_on_desktop(), Some(key(&left.id)));
        assert_eq!(second.remove_empty_new_notes(), 1);
        assert_eq!(second.list_notes(&folder).unwrap().len(), 1);
        assert!(second.list_trash(&folder).unwrap().is_empty());
    }

    #[test]
    fn colors_live_in_meta_and_never_in_hangars_files() {
        let dir = TempDir::new("service-colors");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let note = service
            .create_untitled(&folder, "Notiz", NoteColor::Mint)
            .unwrap();
        assert_eq!(note.title, "Notiz 1");
        assert!(note.auto_titled);
        assert_eq!(note.color, NoteColor::Mint);
        service
            .set_color(&folder, &note.id, NoteColor::Rose)
            .unwrap();
        let rows = service.list_notes(&folder).unwrap();
        assert_eq!(rows[0].color, NoteColor::Rose);
        let index = std::fs::read_to_string(dir.path().join("notes/general/folder.json")).unwrap();
        assert!(
            !index.contains("rose") && !index.contains("color"),
            "{index}"
        );
        // An unknown note gets no entry.
        assert!(service
            .set_color(
                &folder,
                "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5",
                NoteColor::Sky
            )
            .is_err());
    }

    /// A folder.json that is not JSON is set aside and rebuilt under the derived IDs. A note
    /// Hangar's files already carried under its derived ID keeps its color through that; a note
    /// whose random ID only the lost index knew gets its derived ID, and its color entry stays in
    /// meta.json under the old ID (back if the `.broken-` copy is restored by hand).
    #[test]
    fn colors_of_derived_ids_survive_a_rebuilt_index() {
        let dir = TempDir::new("service-rebuilt");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let own = service
            .create_untitled(&folder, "Note", NoteColor::Mint)
            .unwrap();
        let scope = dir.path().join("notes/general");
        std::fs::write(scope.join("Idea.md"), "marker-idea-7d1").unwrap();
        let idea = "ac27f523-b8fe-4881-8d5d-7d91b6d8f214";
        assert!(service
            .list_notes(&folder)
            .unwrap()
            .iter()
            .any(|n| n.id == idea));
        service.set_color(&folder, idea, NoteColor::Rose).unwrap();
        std::fs::write(scope.join("folder.json"), "{ cut off").unwrap();
        let rows = service.list_notes(&folder).unwrap();
        assert_eq!(rows.len(), 2);
        let row = rows.iter().find(|n| n.id == idea).unwrap();
        assert_eq!(row.color, NoteColor::Rose);
        assert!(rows.iter().all(|n| n.id != own.id));
        // A fresh start reads the rebuilt index: same IDs, same colors.
        let again = self::service(&dir).list_notes(&folder).unwrap();
        assert_eq!(
            again.iter().map(|n| (&n.id, n.color)).collect::<Vec<_>>(),
            rows.iter().map(|n| (&n.id, n.color)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_rename_by_the_person_ends_the_auto_title() {
        let dir = TempDir::new("service-title");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let note = service
            .create_untitled(&folder, "Note", NoteColor::Lemon)
            .unwrap();
        service
            .rename(&folder, &note.id, "From the first line", false)
            .unwrap();
        assert!(service.open_note(&folder, &note.id).unwrap().auto_titled);
        service.rename(&folder, &note.id, "Mine", true).unwrap();
        assert!(!service.open_note(&folder, &note.id).unwrap().auto_titled);
    }

    #[test]
    fn deleting_takes_a_note_off_the_desktop_and_restoring_keeps_its_color() {
        let dir = TempDir::new("service-trash");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Review", "- [ ] one", NoteColor::Peach)
            .unwrap();
        let key = NotesService::key(&folder, &id).unwrap();
        service
            .meta()
            .update(&key.scope, &key.id, |look| look.open = true)
            .unwrap();
        assert!(service.is_on_desktop(&folder, &id));
        service.delete(&folder, &id).unwrap();
        assert!(!service.is_on_desktop(&folder, &id));
        let trash = service.list_trash(&folder).unwrap();
        assert_eq!(trash[0].color, NoteColor::Peach);
        let restored = service.restore(&folder, &id).unwrap();
        assert_eq!(
            service.look(&folder, &restored).unwrap().color,
            NoteColor::Peach
        );
        assert_eq!(
            service.open_note(&folder, &restored).unwrap().text,
            "- [ ] one"
        );
    }

    /// Security review B2: once a note is on the desktop, the notes area's write is refused.
    #[test]
    fn the_notes_area_does_not_write_a_note_on_the_desktop() {
        let dir = TempDir::new("service-on-desktop");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "first", NoteColor::Sky)
            .unwrap();
        let key = NotesService::key(&folder, &id).unwrap();
        service.set_open(&key, true).unwrap();
        assert!(matches!(
            service.write(Editor::Hub, &folder, &id, "from the list", None),
            Err(ServiceError::OnDesktop)
        ));
        assert_eq!(service.open_note(&folder, &id).unwrap().text, "first");
        service
            .write(Editor::Sticky, &folder, &id, "from the desktop", None)
            .unwrap();
        assert_eq!(
            service.open_note(&folder, &id).unwrap().text,
            "from the desktop"
        );
    }

    /// Security review B2: a sticky note that writes after it was taken off the desktop is
    /// refused, and the file stays as it was.
    #[test]
    fn a_sticky_note_does_not_write_once_it_left_the_desktop() {
        let dir = TempDir::new("service-not-open");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "kept", NoteColor::Sky)
            .unwrap();
        let key = NotesService::key(&folder, &id).unwrap();
        // Never on the desktop, and on it then off it again.
        assert!(matches!(
            service.write(Editor::Sticky, &folder, &id, "late", None),
            Err(ServiceError::NotOpen)
        ));
        service.set_open(&key, true).unwrap();
        service.set_open(&key, false).unwrap();
        let file = service.store().note_path(&folder, &id).unwrap();
        let before = std::fs::read(&file).unwrap();
        assert!(matches!(
            service.write(Editor::Sticky, &folder, &id, "late", None),
            Err(ServiceError::NotOpen)
        ));
        assert_eq!(std::fs::read(&file).unwrap(), before);
        service
            .write(Editor::Hub, &folder, &id, "list again", None)
            .unwrap();
    }

    /// Security review B2, under load: the notes area keeps writing while the note goes onto the
    /// desktop and its sticky note writes. With the check and the write apart, a write of the
    /// notes area that passed the check before the switch could land after it; under the editor
    /// lock it never does.
    #[test]
    fn no_write_of_the_notes_area_lands_after_the_switch() {
        use std::sync::mpsc;
        use std::time::Duration;
        // The first write of the notes area in each round reports its passed check and then
        // waits up to `HOLD` for the test to have switched. Without the editor lock the switch
        // and the sticky note's write (a few milliseconds of atomic writes) fit in it and end the
        // wait at once; with it the switch waits for the write and the wait runs out. Every round
        // forces that order, so a few rounds are enough; rounds times `HOLD` is the test's length.
        const HOLD: Duration = Duration::from_millis(50);
        const ROUNDS: usize = 20;
        let dir = TempDir::new("service-switch");
        let (checked_tx, checked) = mpsc::channel::<()>();
        let (go, go_rx) = mpsc::channel::<()>();
        let go_rx = Arc::new(Mutex::new(go_rx));
        let checked_tx = Mutex::new(checked_tx);
        let mut hooked = service(&dir);
        // Armed once per round: only the first write of the notes area waits.
        let armed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let armed_hook = Arc::clone(&armed);
        let hook_go = Arc::clone(&go_rx);
        hooked.after_hub_check = Some(TestHook(Arc::new(move || {
            if armed_hook.swap(false, std::sync::atomic::Ordering::SeqCst) {
                let _ = lock(&checked_tx).send(());
                let _ = lock(&hook_go).recv_timeout(HOLD);
            }
        })));
        let service = Arc::new(hooked);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Race", "start", NoteColor::Sky)
            .unwrap();
        let key = NotesService::key(&folder, &id).unwrap();
        for round in 0..ROUNDS {
            service.set_open(&key, false).unwrap();
            // A `go` the last round sent after its wait ran out would end this round's wait at
            // once.
            while checked.try_recv().is_ok() {}
            while lock(&go_rx).try_recv().is_ok() {}
            armed.store(true, std::sync::atomic::Ordering::SeqCst);
            let hub = {
                let service = Arc::clone(&service);
                let folder = folder.clone();
                let id = id.clone();
                std::thread::spawn(move || loop {
                    match service.write(Editor::Hub, &folder, &id, "hub", None) {
                        Ok(_) => {}
                        Err(ServiceError::OnDesktop) => return,
                        Err(other) => panic!("{other}"),
                    }
                })
            };
            checked.recv().unwrap();
            service.set_open(&key, true).unwrap();
            // What the sticky note reads when it opens: no write of the notes area may follow.
            let at_switch = service.store().read_note(&folder, &id).unwrap();
            let _ = go.send(());
            hub.join().unwrap();
            assert_eq!(
                service.store().read_note(&folder, &id).unwrap(),
                at_switch,
                "round {round}: the notes area wrote after the switch"
            );
            service
                .write(Editor::Sticky, &folder, &id, "sticky", None)
                .unwrap();
            assert_eq!(
                service.store().read_note(&folder, &id).unwrap(),
                "sticky",
                "round {round}"
            );
        }
    }

    /// Security review B8: a write against an older version is refused with `changed` and writes
    /// nothing; without `expected` it writes as before; every write returns the new version.
    #[test]
    fn a_change_from_outside_is_not_overwritten() {
        let dir = TempDir::new("service-version");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "read", NoteColor::Sky)
            .unwrap();
        let opened = service.open_note(&folder, &id).unwrap();
        assert!(!opened.version.is_empty());
        let json = serde_json::to_value(&opened).unwrap();
        assert_eq!(json["version"], opened.version.as_str());
        assert_eq!(json["text"], "read");
        // The editor saves twice, each time with the version it got back.
        let first = service
            .write(Editor::Hub, &folder, &id, "one", Some(&opened.version))
            .unwrap();
        let second = service
            .write(Editor::Hub, &folder, &id, "two!", Some(&first))
            .unwrap();
        assert_ne!(first, second);
        assert_eq!(service.open_note(&folder, &id).unwrap().version, second);
        // Another program writes the file.
        let file = service.store().note_path(&folder, &id).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&file, "from outside").unwrap();
        let refused = service.write(Editor::Hub, &folder, &id, "mine", Some(&second));
        assert!(
            matches!(refused, Err(ServiceError::Notes(NotesError::Changed))),
            "{refused:?}"
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "from outside");
        // Without `expected`, as before.
        service
            .write(Editor::Hub, &folder, &id, "mine", None)
            .unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
        // The sticky note's writes follow the same rule.
        let key = NotesService::key(&folder, &id).unwrap();
        service.set_open(&key, true).unwrap();
        assert!(matches!(
            service.write(Editor::Sticky, &folder, &id, "x", Some("0-0")),
            Err(ServiceError::Notes(NotesError::Changed))
        ));
    }

    /// A rename keeps the file's version (F2 while typing, or the title following the first
    /// line): the editor's next save with the version it holds is not refused as `changed`.
    #[test]
    fn a_rename_keeps_the_version() {
        let dir = TempDir::new("service-rename-version");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "read", NoteColor::Sky)
            .unwrap();
        let opened = service.open_note(&folder, &id).unwrap();
        let saved = service
            .write(Editor::Hub, &folder, &id, "typed", Some(&opened.version))
            .unwrap();
        let before = service.store().note_path(&folder, &id).unwrap();
        // Past the resolution of any file time, so a rename that touched it would show.
        std::thread::sleep(std::time::Duration::from_millis(20));
        service.rename(&folder, &id, "Plan B", true).unwrap();
        assert_ne!(service.store().note_path(&folder, &id).unwrap(), before);
        assert_eq!(service.open_note(&folder, &id).unwrap().version, saved);
        let next = service
            .write(Editor::Hub, &folder, &id, "typed on", Some(&saved))
            .unwrap();
        // Renamed again after the first line, and by case alone.
        service.rename(&folder, &id, "typed on", false).unwrap();
        service.rename(&folder, &id, "Typed On", true).unwrap();
        let last = service
            .write(Editor::Hub, &folder, &id, "typed on and on", Some(&next))
            .unwrap();
        // The sticky note's saves follow the same rule.
        let key = NotesService::key(&folder, &id).unwrap();
        service.set_open(&key, true).unwrap();
        service
            .rename(&folder, &id, "On the desktop", true)
            .unwrap();
        service
            .write(
                Editor::Sticky,
                &folder,
                &id,
                "from the desktop",
                Some(&last),
            )
            .unwrap();
        assert_eq!(
            service.open_note(&folder, &id).unwrap().text,
            "from the desktop"
        );
    }

    /// A note in the trash is written by no editor: the notes area gets `not-found`, with or
    /// without `expected`; its sticky note, taken off the desktop by the delete, `not-open`. No
    /// file anywhere takes the late text, and the trashed one keeps its own.
    #[test]
    fn a_note_in_the_trash_is_not_written() {
        let dir = TempDir::new("service-trash-write");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "marker-kept-7c2", NoteColor::Sky)
            .unwrap();
        let opened = service.open_note(&folder, &id).unwrap();
        let key = NotesService::key(&folder, &id).unwrap();
        service.set_open(&key, true).unwrap();
        service.delete(&folder, &id).unwrap();
        for (editor, expected, code) in [
            (Editor::Hub, None, "not-found"),
            (Editor::Hub, Some(opened.version.as_str()), "not-found"),
            (Editor::Sticky, None, NOT_OPEN_CODE),
            (Editor::Sticky, Some(opened.version.as_str()), NOT_OPEN_CODE),
        ] {
            let refused = service.write(editor, &folder, &id, "marker-late-7c2", expected);
            let error = refused.expect_err("a trashed note was written");
            assert_eq!(error.code(), code, "{editor:?} {error:?}");
        }
        assert_eq!(service.list_trash(&folder).unwrap().len(), 1);
        assert!(service.store().note_path(&folder, &id).is_err());
        let mut texts = Vec::new();
        let mut stack = vec![dir.path().to_path_buf()];
        while let Some(next) = stack.pop() {
            for entry in std::fs::read_dir(&next).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if let Ok(text) = std::fs::read_to_string(&path) {
                    texts.push(text);
                }
            }
        }
        assert!(!texts.iter().any(|text| text.contains("marker-late-7c2")));
        assert!(texts.iter().any(|text| text == "marker-kept-7c2"));
    }

    /// Security review N2: a new sticky note's place and `open` are set in one step, under the
    /// editor lock, and from then on the notes area does not write it.
    #[test]
    fn opening_with_a_place_is_one_step_under_the_editor_rule() {
        let dir = TempDir::new("service-open-with");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "first", NoteColor::Sky)
            .unwrap();
        let key = NotesService::key(&folder, &id).unwrap();
        let place = crate::meta::Bounds {
            x: 40.0,
            y: 60.0,
            width: 320.0,
            height: 280.0,
        };
        let look = service
            .set_open_with(&key, true, |look| {
                // `open` is the caller's argument, never the closure's.
                look.open = false;
                look.bounds = Some(place);
            })
            .unwrap();
        assert!(look.open);
        assert_eq!(look.bounds, Some(place));
        assert_eq!(service.meta().get(&key.scope, &key.id), look);
        assert!(matches!(
            service.write(Editor::Hub, &folder, &id, "from the list", None),
            Err(ServiceError::OnDesktop)
        ));
    }

    /// A new sticky note answers as being on the desktop: the note is read before it goes there.
    #[test]
    fn a_new_sticky_note_answers_as_on_the_desktop() {
        let dir = TempDir::new("service-new-sticky");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let place = crate::meta::Bounds {
            x: 40.0,
            y: 60.0,
            width: 320.0,
            height: 280.0,
        };
        let (note, look) = service
            .create_untitled_on_desktop(&folder, "Notiz", NoteColor::Mint, |look| {
                look.bounds = Some(place);
            })
            .unwrap();
        assert!(note.on_desktop);
        assert!(look.open);
        assert_eq!(look.bounds, Some(place));
        assert_eq!(note.title, "Notiz 1");
        assert!(note.auto_titled);
        assert_eq!(note.color, NoteColor::Mint);
        assert_eq!(service.open_note(&folder, &note.id).unwrap(), note);
        assert!(matches!(
            service.write(Editor::Hub, &folder, &note.id, "from the list", None),
            Err(ServiceError::OnDesktop)
        ));
    }

    fn card_change(folder: &NoteFolder, id: &str, card: serde_json::Value) -> CardChange {
        let json = serde_json::json!({ "folder": folder, "id": id, "card": card });
        serde_json::from_value(json).unwrap()
    }

    /// ADR 0039: the place comes with the rows of a list and a search and survives everything that
    /// happens to the note.
    #[test]
    fn a_card_keeps_its_place_whatever_happens_to_the_note() {
        let dir = TempDir::new("service-cards");
        let service = service(&dir);
        let general = NoteFolder::general();
        let project = NoteFolder::at(dir.path().join("work"));
        let make = |folder: &NoteFolder, title: &str| {
            service
                .create_with_text(folder, title, "marker-card", NoteColor::Lemon)
                .unwrap()
        };
        let (a, b) = (make(&general, "A"), make(&project, "B"));
        let row = |folder: &NoteFolder| service.list_notes(folder).unwrap().remove(0);
        assert_eq!(row(&general).card, None);
        assert!(serde_json::to_value(row(&general)).unwrap()["card"].is_null());

        let place = serde_json::json!({ "x": 40.0, "y": 12.5, "z": 3 });
        service
            .set_cards(&[
                card_change(&general, &a.to_uppercase(), place.clone()),
                card_change(
                    &project,
                    &b,
                    serde_json::json!({ "x": 0, "y": 100_000, "z": 0 }),
                ),
            ])
            .unwrap();
        assert_eq!(serde_json::to_value(row(&general)).unwrap()["card"], place);
        assert_eq!(row(&project).card.unwrap().y, 100_000.0);
        let hits = service.search("marker-card").unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().all(|hit| hit.card.is_some()));

        let key = NotesService::key(&general, &a).unwrap();
        service.set_color(&general, &a, NoteColor::Sky).unwrap();
        service.set_open(&key, true).unwrap();
        service.set_open(&key, false).unwrap();
        service.rename(&general, &a, "A2", true).unwrap();
        service.set_archived(&general, &a, true).unwrap();
        assert!(service.list_archive(&general).unwrap()[0].card.is_some());
        service.set_archived(&general, &a, false).unwrap();
        service.delete(&general, &a).unwrap();
        service.restore(&general, &a).unwrap();
        let back = row(&general);
        assert_eq!(serde_json::to_value(&back).unwrap()["card"], place);
        assert_eq!((back.title.as_str(), back.color), ("A2", NoteColor::Sky));

        // Forgotten, also for a note that is gone.
        service.delete(&general, &a).unwrap();
        let none = serde_json::Value::Null;
        service
            .set_cards(&[
                card_change(&general, &a, none.clone()),
                card_change(&project, &b, none),
            ])
            .unwrap();
        assert_eq!(row(&project).card, None);
        service.restore(&general, &a).unwrap();
        assert_eq!(row(&general).card, None);
    }

    #[test]
    fn card_places_are_all_set_or_none() {
        let dir = TempDir::new("service-cards-refused");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "A", "x", NoteColor::Lemon)
            .unwrap();
        let place = serde_json::json!({ "x": 1, "y": 2, "z": 3 });
        let good = card_change(&folder, &id, place.clone());
        let unknown = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
        for (bad, code) in [
            (card_change(&folder, unknown, place.clone()), "not-found"),
            (card_change(&folder, "../x", place.clone()), "invalid-id"),
            (
                card_change(&NoteFolder::at("relative"), &id, place.clone()),
                "invalid",
            ),
            (card_change(&folder, &id, serde_json::json!({})), "invalid"),
            (card_change(&folder, &id, serde_json::json!("x")), "invalid"),
            (
                card_change(&folder, &id, serde_json::json!({ "x": 1, "y": 2, "z": -1 })),
                "invalid",
            ),
            (
                card_change(&folder, &id, serde_json::json!({ "x": -1, "y": 2, "z": 1 })),
                "invalid",
            ),
            (
                card_change(
                    &folder,
                    &id,
                    serde_json::json!({ "x": null, "y": 2, "z": 1 }),
                ),
                "invalid",
            ),
        ] {
            let error = service.set_cards(&[good.clone(), bad.clone()]).unwrap_err();
            assert_eq!(error.code(), code, "{bad:?}");
            assert_eq!(service.list_notes(&folder).unwrap()[0].card, None);
        }
        let many = vec![good.clone(); MAX_SCOPE_NOTES + 1];
        assert_eq!(service.set_cards(&many).unwrap_err().code(), "invalid");
        service.set_cards(&many[1..]).unwrap();
        assert!(service.list_notes(&folder).unwrap()[0].card.is_some());
        service.set_cards(&[]).unwrap();
        // A forgotten field is no `null`.
        let without = serde_json::json!({ "folder": folder, "id": id });
        assert!(serde_json::from_value::<CardChange>(without).is_err());
    }

    /// Like a window's place: the app's own data, also while the notes are read only.
    #[test]
    fn card_places_are_kept_while_the_notes_are_read_only() {
        let dir = TempDir::new("service-cards-read-only");
        let writable = Arc::new(AtomicBool::new(true));
        let store = NotesStore::new(&dir.path().join("notes"), writable.clone());
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Deferred);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        let service = NotesService::new(store, meta, categories, marks, templates);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "A", "x", NoteColor::Lemon)
            .unwrap();
        writable.store(false, Ordering::SeqCst);
        let place = serde_json::json!({ "x": 1, "y": 2, "z": 3 });
        service
            .set_cards(&[card_change(&folder, &id, place)])
            .unwrap();
        assert!(service.list_notes(&folder).unwrap()[0].card.is_some());
        let again = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Deferred);
        assert!(again.get(GENERAL_KEY, &id).card.is_some());
    }

    /// ADR 0038: also where the start of a long note ends within an image's address.
    #[test]
    fn a_list_never_shows_an_image_address() {
        let dir = TempDir::new("service-image-list");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let link = format!("![cat](assets/{}.png)", "a3f0".repeat(16));
        let text = format!("{link}\n{}{link}", "x".repeat(PREVIEW_BYTES - 120));
        service
            .create_with_text(&folder, "Images", &text, NoteColor::Lemon)
            .unwrap();
        let rows = service.list_notes(&folder).unwrap();
        assert!(rows[0].preview.starts_with("cat\nxxx"));
        assert!(rows[0].preview.ends_with("xcat"));
        let excerpts = service.excerpts(&folder, 10).unwrap();
        assert!(excerpts[0].excerpt.starts_with("cat xxx"));
    }

    /// ADR 0051: the local channel searches through `search`, whose answers leave the app, so
    /// image text finds nothing there while the notes area's search finds it.
    #[test]
    fn the_channels_search_leaves_image_text_out() {
        let dir = TempDir::new("service-search-images");
        let service = service(&dir);
        let general = NoteFolder::general();
        service
            .create_with_text(&general, "First", "", NoteColor::Mint)
            .unwrap();
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(4u32.to_be_bytes());
        png.extend(4u32.to_be_bytes());
        png.extend([8, 0, 0, 0, 0]);
        let data = data_encoding::BASE64.encode(&png);
        let address = crate::images::add(service.store(), &general, &data).unwrap();
        let name = crate::images::ImageName::parse(&address).unwrap();
        let texts = std::sync::Arc::new(crate::image_text::ImageTextStore::open(dir.path()));
        texts.put(name.hash(), "marker-s4").unwrap();
        service.store().search_images(texts);
        service
            .create_with_text(&general, "Scan", &format!("![]({address})"), NoteColor::Sky)
            .unwrap();
        assert_eq!(service.search_with("marker-s4", false).unwrap().len(), 1);
        assert!(service.search("marker-s4").unwrap().is_empty());
    }

    #[test]
    fn search_hits_and_excerpts_carry_what_the_list_needs() {
        let dir = TempDir::new("service-search");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "Ship\n\nthe   release", NoteColor::Sky)
            .unwrap();
        let hits = service.search("release").unwrap();
        assert_eq!(hits[0].hit.id, id);
        assert_eq!(hits[0].color, NoteColor::Sky);
        let json = serde_json::to_value(&hits[0]).unwrap();
        assert_eq!(json["color"], "sky");
        assert_eq!(json["title"], "Plan");
        let excerpts = service.excerpts(&folder, 10).unwrap();
        assert_eq!(excerpts[0].excerpt, "Ship the release");
        assert!(service
            .create_with_text(
                &folder,
                "x",
                &"x".repeat(MAX_NOTE_BYTES + 1),
                NoteColor::Sky
            )
            .is_err());
    }

    /// ADR 0011: rows carry their categories; the trash keeps them, a note gone for good loses
    /// them on the next list.
    #[test]
    fn categories_follow_their_notes() {
        let dir = TempDir::new("service-categories");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let kept = service
            .create_with_text(&folder, "Plan", "one", NoteColor::Sky)
            .unwrap();
        let gone = service
            .create_with_text(&folder, "Idea", "two", NoteColor::Sky)
            .unwrap();
        let work = service.create_category("Work", None).unwrap();
        let home = service.create_category("Home", None).unwrap();
        service
            .set_note_category(&folder, &kept, &home.id, true)
            .unwrap();
        service
            .set_note_category(&folder, &kept, &work.id, true)
            .unwrap();
        service
            .set_note_category(&folder, &gone, &work.id, true)
            .unwrap();
        let rows = service.list_notes(&folder).unwrap();
        let row = rows.iter().find(|r| r.id == kept).unwrap();
        assert_eq!(row.categories, [work.id.clone(), home.id.clone()]);
        let json = serde_json::to_value(row).unwrap();
        assert_eq!(json["categories"][0], work.id.as_str());
        assert_eq!(service.search("one").unwrap()[0].categories.len(), 2);
        // Through the trash and back.
        service.delete(&folder, &kept).unwrap();
        service.list_notes(&folder).unwrap();
        assert_eq!(service.categories().of(GENERAL_KEY, &kept).len(), 2);
        let restored = service.restore(&folder, &kept).unwrap();
        assert_eq!(service.categories().of(GENERAL_KEY, &restored).len(), 2);
        // A note whose file went (by hand, another program) loses its memberships.
        let file = service.store().note_path(&folder, &gone).unwrap();
        std::fs::remove_file(file).unwrap();
        service.list_notes(&folder).unwrap();
        assert!(service.categories().of(GENERAL_KEY, &gone).is_empty());
        // Only notes that exist are filed.
        assert!(service
            .set_note_category(&folder, &gone, &work.id, true)
            .is_err());
        // Hangar's index never names a category.
        let index = std::fs::read_to_string(dir.path().join("notes/general/folder.json")).unwrap();
        assert!(!index.contains(&work.id), "{index}");
    }

    /// ADR 0011, read only: every change is refused with `read-only`, and nothing is written, not
    /// even the lock file.
    #[test]
    fn read_only_categories_write_nothing() {
        let dir = TempDir::new("service-categories-read-only");
        let writable = Arc::new(AtomicBool::new(true));
        let store = NotesStore::new(&dir.path().join("notes"), writable.clone());
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Deferred);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        let service = NotesService::new(store, meta, categories, marks, templates);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "one", NoteColor::Sky)
            .unwrap();
        writable.store(false, std::sync::atomic::Ordering::SeqCst);
        let category = "11111111-1111-4111-8111-111111111111";
        let refusals = [
            service.create_category("Work", None).map(drop),
            service.update_category(category, Some("x"), None).map(drop),
            service.move_category(category, 0).map(drop),
            service.delete_category(category).map(drop),
            service
                .set_note_category(&folder, &id, category, true)
                .map(drop),
        ];
        for refused in refusals {
            assert_eq!(refused.unwrap_err().code(), "read-only");
        }
        assert!(service.list_categories().is_empty());
        assert!(!dir.path().join("categories.json").exists());
        assert!(!dir.path().join(".categories.json.lock").exists());
    }

    /// ADR 0011, orphans: an unusable `folder.json` or `trash.json` lists the notes under derived
    /// IDs, so the cleanup leaves the scope alone; a scope never listed and the read only state
    /// keep theirs too.
    #[test]
    fn the_cleanup_never_drops_memberships_it_cannot_prove_orphaned() {
        let dir = TempDir::new("service-categories-prune");
        let writable = Arc::new(AtomicBool::new(true));
        let store = NotesStore::new(&dir.path().join("notes"), writable.clone());
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        let service = NotesService::new(store, meta, categories, marks, templates);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "one", NoteColor::Sky)
            .unwrap();
        let work = service.create_category("Work", None).unwrap();
        service
            .set_note_category(&folder, &id, &work.id, true)
            .unwrap();
        // A membership in a scope this run never lists.
        let other = "0123456789abcdef0123456789abcdef";
        let stranger = "2d3e4f5a-6b7c-4d8e-9fa0-b1c2d3e4f5a6";
        service
            .categories()
            .set_member(other, stranger, &work.id, true)
            .unwrap();
        let index = dir.path().join("notes/general/folder.json");
        let intact = std::fs::read(&index).unwrap();

        // JSON of an unknown shape: never rewritten, the notes come under derived IDs.
        std::fs::write(&index, br#"{"version":99,"marker":"prune-4a1"}"#).unwrap();
        for _ in 0..2 {
            let rows = service.list_notes(&folder).unwrap();
            assert!(rows.iter().all(|row| row.id != id));
        }
        assert_eq!(
            service.categories().of(GENERAL_KEY, &id),
            std::slice::from_ref(&work.id)
        );

        // An unusable trash index keeps them too.
        std::fs::write(&index, &intact).unwrap();
        let trashed = service
            .create_with_text(&folder, "Old", "two", NoteColor::Sky)
            .unwrap();
        service
            .set_note_category(&folder, &trashed, &work.id, true)
            .unwrap();
        service.delete(&folder, &trashed).unwrap();
        let trash_index = dir.path().join("notes/general/.trash/trash.json");
        assert!(trash_index.is_file(), "{}", trash_index.display());
        std::fs::write(&trash_index, br#"{"version":99}"#).unwrap();
        service.list_notes(&folder).unwrap();
        assert_eq!(
            service.categories().of(GENERAL_KEY, &trashed),
            std::slice::from_ref(&work.id)
        );

        // Read only: nothing is cleaned up, even with a usable index.
        std::fs::remove_file(&trash_index).unwrap();
        writable.store(false, std::sync::atomic::Ordering::SeqCst);
        service.list_notes(&folder).unwrap();
        assert_eq!(
            service.categories().of(GENERAL_KEY, &trashed),
            std::slice::from_ref(&work.id)
        );
        assert_eq!(
            service.categories().of(other, stranger),
            std::slice::from_ref(&work.id)
        );
        assert_eq!(
            service.categories().of(GENERAL_KEY, &id),
            std::slice::from_ref(&work.id)
        );
    }

    /// ADR 0011, B1 of the review: an index that was not JSON is set aside and rebuilt under
    /// derived IDs. The rebuilt index is usable, but it no longer knows the IDs the memberships
    /// name, so the cleanup leaves the scope alone while the `.broken-` copy lies there.
    #[test]
    fn a_set_aside_index_keeps_the_memberships() {
        let dir = TempDir::new("service-categories-broken");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let scope = dir.path().join("notes/general");
        let broken = |dir: &std::path::Path, name: &str| {
            std::fs::read_dir(dir)
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with(name))
        };
        let id = service
            .create_with_text(&folder, "Plan", "one", NoteColor::Sky)
            .unwrap();
        let work = service.create_category("Work", None).unwrap();
        service
            .set_note_category(&folder, &id, &work.id, true)
            .unwrap();
        std::fs::write(scope.join("folder.json"), "{ cut").unwrap();
        service.list_notes(&folder).unwrap();
        service.list_notes(&folder).unwrap();
        assert!(broken(&scope, "folder.json.broken-"));
        assert_eq!(
            service.categories().of(GENERAL_KEY, &id),
            std::slice::from_ref(&work.id)
        );

        // The same for the trash, set aside when the trash is listed.
        let trashed = service
            .create_with_text(&folder, "Old", "two", NoteColor::Sky)
            .unwrap();
        service
            .set_note_category(&folder, &trashed, &work.id, true)
            .unwrap();
        service.delete(&folder, &trashed).unwrap();
        let trash = scope.join(crate::notes::TRASH_DIR);
        std::fs::write(trash.join("trash.json"), "{ cut").unwrap();
        service.list_trash(&folder).unwrap();
        service.list_notes(&folder).unwrap();
        service.list_notes(&folder).unwrap();
        assert!(broken(&trash, "trash.json.broken-"));
        assert_eq!(
            service.categories().of(GENERAL_KEY, &trashed),
            std::slice::from_ref(&work.id)
        );
    }

    fn text_of(service: &NotesService, folder: &NoteFolder, id: &str) -> String {
        service.open_note(folder, id).unwrap().text
    }

    /// ADR 0016: the open tasks of the scopes asked for, grouped by note with the version they
    /// were read in; ticked tasks, tasks in code and other scopes are not in it.
    #[test]
    fn open_tasks_come_grouped_by_note() {
        let dir = TempDir::new("service-tasks");
        let service = service(&dir);
        let general = NoteFolder::general();
        let project = NoteFolder::at(dir.path().join("work"));
        let a = service
            .create_with_text(
                &general,
                "Shopping",
                "# Shopping\n- [ ] milk\n- [x] bread\n```\n- [ ] code\n```\n  * [ ] eggs\n",
                NoteColor::Mint,
            )
            .unwrap();
        service
            .create_with_text(&general, "Done", "- [X] all done", NoteColor::Lemon)
            .unwrap();
        let p = service
            .create_with_text(&project, "Work", "+ [ ] report", NoteColor::Sky)
            .unwrap();

        let found = service.open_tasks(std::slice::from_ref(&general)).unwrap();
        assert!(!found.cut);
        assert_eq!(found.notes.len(), 1);
        let note = &found.notes[0];
        assert_eq!(
            (note.id.as_str(), note.title.as_str()),
            (a.as_str(), "Shopping")
        );
        assert_eq!(note.color, NoteColor::Mint);
        assert_eq!(
            note.version,
            service.open_note(&general, &a).unwrap().version
        );
        let lines: Vec<(usize, &str)> = note
            .tasks
            .iter()
            .map(|task| (task.line, task.text.as_str()))
            .collect();
        assert_eq!(lines, vec![(1, "milk"), (6, "eggs")]);

        let both = service
            .open_tasks(&[general.clone(), project.clone()])
            .unwrap();
        let ids: HashSet<&str> = both.notes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, HashSet::from([a.as_str(), p.as_str()]));
        assert!(service.open_tasks(&[]).unwrap().notes.is_empty());
    }

    /// ADR 0036: the due date of a task comes with its row; a ticked task's date is not asked for.
    #[test]
    fn open_tasks_carry_their_due_dates() {
        let dir = TempDir::new("service-task-dates");
        let service = service(&dir);
        let general = NoteFolder::general();
        service
            .create_with_text(
                &general,
                "Plans",
                "- [ ] offer @2026-12-24\n- [ ] undated\n- [x] done @2026-12-01\n- [ ] old 📅 2026-12-02\n",
                NoteColor::Mint,
            )
            .unwrap();
        let found = service.open_tasks(std::slice::from_ref(&general)).unwrap();
        let dues: Vec<(usize, Option<&str>)> = found.notes[0]
            .tasks
            .iter()
            .map(|task| (task.line, task.due.as_deref()))
            .collect();
        assert_eq!(
            dues,
            vec![(0, Some("2026-12-24")), (1, None), (3, Some("2026-12-02"))]
        );
    }

    /// ADR 0025: `has:tasks` names the notes the list of open tasks would list, archived ones too,
    /// of the scopes asked for; a newer ask replaces an older one.
    #[test]
    fn notes_with_open_tasks_follow_the_rule_of_the_task_list() {
        let dir = TempDir::new("service-task-notes");
        let service = service(&dir);
        let general = NoteFolder::general();
        let project = NoteFolder::at(dir.path().join("work"));
        let open = service
            .create_with_text(&general, "Open", "- [ ] milk\n- [x] bread", NoteColor::Mint)
            .unwrap();
        service
            .create_with_text(
                &general,
                "Done",
                "- [X] all done\n```\n- [ ] code\n```",
                NoteColor::Lemon,
            )
            .unwrap();
        let archived = service
            .create_with_text(&general, "Old", "1) [ ] old task", NoteColor::Lemon)
            .unwrap();
        service.set_archived(&general, &archived, true).unwrap();
        let p = service
            .create_with_text(&project, "Work", "+ [ ] report", NoteColor::Sky)
            .unwrap();
        let ids = |folders: &[NoteFolder]| -> Vec<String> {
            let found = service.notes_with_open_tasks(folders).unwrap();
            assert!(!found.cut);
            let mut ids: Vec<String> = found.notes.into_iter().map(|note| note.id).collect();
            ids.sort();
            ids
        };
        let mut both = vec![open.clone(), archived.clone()];
        both.sort();
        assert_eq!(ids(std::slice::from_ref(&general)), both);
        // The same notes the list of open tasks names, but the archived one (its tasks are not
        // open ones there).
        let listed: Vec<String> = service
            .open_tasks(std::slice::from_ref(&general))
            .unwrap()
            .notes
            .into_iter()
            .map(|note| note.id)
            .collect();
        assert_eq!(listed, [open.as_str()]);
        assert_eq!(ids(std::slice::from_ref(&project)), [p.as_str()]);
        assert!(ids(&[]).is_empty());
    }

    /// `has:tasks` in the notes area's search finds a note behind the first hits (ADR 0025).
    #[test]
    fn search_with_has_tasks_finds_a_note_behind_the_first_hits() {
        let dir = TempDir::new("service-search-tasks-behind");
        let service = service(&dir);
        let general = NoteFolder::general();
        for n in 0..(crate::notes::MAX_SEARCH_RESULTS + 5) {
            service
                .create_with_text(
                    &general,
                    &format!("Plain {n}"),
                    "marker-k3",
                    NoteColor::Mint,
                )
                .unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        let old = service
            .create_with_text(&general, "Old", "marker-k3\n- [ ] todo", NoteColor::Mint)
            .unwrap();
        let file = dir.path().join("notes").join(GENERAL_KEY).join("Old.md");
        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(past)
            .unwrap();
        let ids: Vec<String> = service
            .search_with("marker-k3", true)
            .unwrap()
            .into_iter()
            .map(|row| row.hit.id)
            .collect();
        assert_eq!(ids, [old]);
        assert_eq!(
            service.search_with("marker-k3", false).unwrap().len(),
            crate::notes::MAX_SEARCH_RESULTS
        );
    }

    /// The channel's plain search never cancels a notes-area search, nor the other way round.
    #[test]
    fn the_plain_search_does_not_count_as_a_newer_notes_area_search() {
        let dir = TempDir::new("service-search-no-race");
        let service = service(&dir);
        service
            .create_with_text(&NoteFolder::general(), "A", "marker-m5", NoteColor::Mint)
            .unwrap();
        service.search_with("marker-m5", false).unwrap();
        let before = service.search_generation.load(Ordering::Relaxed);
        assert_eq!(service.search("marker-m5").unwrap().len(), 1);
        assert_eq!(service.search_generation.load(Ordering::Relaxed), before);
        // A notes-area search does count, and still finds the note.
        assert_eq!(service.search_with("marker-m5", false).unwrap().len(), 1);
        assert_eq!(
            service.search_generation.load(Ordering::Relaxed),
            before + 1
        );
    }

    /// A scan for `has:tasks` that a newer ask replaced stops at its next note.
    #[test]
    fn a_newer_ask_stops_the_task_scan() {
        let dir = TempDir::new("service-task-scan-cancel");
        let service = service(&dir);
        let general = NoteFolder::general();
        for n in 0..3 {
            service
                .create_with_text(
                    &general,
                    &format!("Note {n}"),
                    "- [ ] todo",
                    NoteColor::Mint,
                )
                .unwrap();
        }
        let counter = AtomicU64::new(0);
        let mut visited = 0;
        let scan = service
            .scan_task_notes(None, &counter, || {
                visited += 1;
                // A second ask begins while the first one reads its first note.
                counter.fetch_add(1, Ordering::Relaxed);
            })
            .unwrap();
        assert!(!scan.complete);
        assert_eq!(visited, 1);
        assert!(scan.found.len() <= 1);
        let scan = service.scan_task_notes(None, &counter, || {}).unwrap();
        assert!(scan.complete);
        assert_eq!(scan.found.len(), 3);
    }

    /// ADR 0016: a tick writes only with the version the list read; a note changed since is
    /// `changed` and keeps its text, a line that is no task is `invalid`, and unticking works.
    #[test]
    fn a_task_is_ticked_only_against_the_version_read() {
        let dir = TempDir::new("service-tick");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(
                &folder,
                "List",
                "- [ ] one\r\n- [ ] two\r\n",
                NoteColor::Lemon,
            )
            .unwrap();
        let read = service.open_note(&folder, &id).unwrap().version;
        let version = service.set_task_done(&folder, &id, 1, true, &read).unwrap();
        assert_eq!(
            text_of(&service, &folder, &id),
            "- [ ] one\r\n- [x] two\r\n"
        );
        assert_eq!(version, service.open_note(&folder, &id).unwrap().version);

        // The old version no longer counts: nothing is written.
        let stale = service.set_task_done(&folder, &id, 0, true, &read);
        assert_eq!(stale.unwrap_err().code(), "changed");
        assert_eq!(
            text_of(&service, &folder, &id),
            "- [ ] one\r\n- [x] two\r\n"
        );

        // Another program changed the file: the version the list holds is refused.
        let path = service.store().note_path(&folder, &id).unwrap();
        std::fs::write(&path, "- [ ] one\r\n- [x] two\r\nmore").unwrap();
        let outside = service.set_task_done(&folder, &id, 0, true, &version);
        assert_eq!(outside.unwrap_err().code(), "changed");
        assert_eq!(
            text_of(&service, &folder, &id),
            "- [ ] one\r\n- [x] two\r\nmore"
        );

        let fresh = service.open_note(&folder, &id).unwrap().version;
        let invalid = service.set_task_done(&folder, &id, 2, true, &fresh);
        assert_eq!(invalid.unwrap_err().code(), "invalid");
        let back = service
            .set_task_done(&folder, &id, 1, false, &fresh)
            .unwrap();
        assert_eq!(
            text_of(&service, &folder, &id),
            "- [ ] one\r\n- [ ] two\r\nmore"
        );
        // The same state again writes nothing and keeps the version.
        assert_eq!(
            service
                .set_task_done(&folder, &id, 1, false, &back)
                .unwrap(),
            back
        );
    }

    /// ADR 0016: a note on the desktop belongs to its sticky note; read only writes nothing.
    #[test]
    fn a_task_on_the_desktop_or_read_only_is_not_ticked() {
        let dir = TempDir::new("service-tick-refused");
        let writable = Arc::new(AtomicBool::new(true));
        let store = NotesStore::new(&dir.path().join("notes"), writable.clone());
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        let service = NotesService::new(store, meta, categories, marks, templates);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Desk", "- [ ] a", NoteColor::Lemon)
            .unwrap();
        let version = service.open_note(&folder, &id).unwrap().version;
        let key = NotesService::key(&folder, &id).unwrap();
        service.set_open(&key, true).unwrap();
        let desk = service.set_task_done(&folder, &id, 0, true, &version);
        assert_eq!(desk.unwrap_err().code(), ON_DESKTOP_CODE);
        service.set_open(&key, false).unwrap();
        writable.store(false, std::sync::atomic::Ordering::SeqCst);
        let read_only = service.set_task_done(&folder, &id, 0, true, &version);
        assert_eq!(read_only.unwrap_err().code(), "read-only");
        assert_eq!(text_of(&service, &folder, &id), "- [ ] a");
    }

    /// ADR 0016: the limits of one answer hold, and `cut` says so.
    #[test]
    fn open_tasks_are_bounded() {
        let dir = TempDir::new("service-tasks-bounded");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let many: String = (0..MAX_TASKS_PER_NOTE + 5)
            .map(|n| format!("- [ ] task {n}\n"))
            .collect();
        service
            .create_with_text(&folder, "Many", &many, NoteColor::Lemon)
            .unwrap();
        let found = service.open_tasks(std::slice::from_ref(&folder)).unwrap();
        assert!(found.cut);
        assert_eq!(found.notes[0].tasks.len(), MAX_TASKS_PER_NOTE);
    }

    /// ADR 0016: the titles for links carry scope, ID, title and time, nothing else.
    #[test]
    fn note_titles_list_every_scope() {
        let dir = TempDir::new("service-titles");
        let service = service(&dir);
        let general = NoteFolder::general();
        let project = NoteFolder::at(dir.path().join("work"));
        let a = service
            .create_with_text(&general, "Ideas", "x", NoteColor::Lemon)
            .unwrap();
        let b = service
            .create_with_text(&project, "Plan", "y", NoteColor::Lemon)
            .unwrap();
        let mut seen: Vec<(String, String, Option<PathBuf>)> = service
            .note_titles()
            .unwrap()
            .into_iter()
            .map(|t| (t.id, t.title, t.path))
            .collect();
        seen.sort();
        let mut wanted = vec![
            (a, "Ideas".to_owned(), None),
            (b, "Plan".to_owned(), project.path.clone()),
        ];
        wanted.sort();
        assert_eq!(seen, wanted);
        let json = serde_json::to_value(&service.note_titles().unwrap()[0]).unwrap();
        let mut fields: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        fields.sort_unstable();
        assert_eq!(fields, ["folderKey", "id", "path", "title", "updatedAt"]);
    }

    /// ADR 0024: the notes linking to a note, by the rule of ADR 0016, newest first; never the note
    /// itself, a link in code or a link to another note of the same title; a changed note is
    /// read anew.
    #[test]
    fn backlinks_name_the_notes_that_link_here() {
        let dir = TempDir::new("service-backlinks");
        let service = service(&dir);
        let general = NoteFolder::general();
        let project = NoteFolder::at(dir.path().join("work"));
        let target = service
            .create_with_text(
                &general,
                "Ideas",
                "[[Ideas]] links itself",
                NoteColor::Lemon,
            )
            .unwrap();
        // The project has an "Ideas" of its own: its links name that one.
        let project_ideas = service
            .create_with_text(&project, "Ideas", "project ideas", NoteColor::Lemon)
            .unwrap();
        let index = service
            .create_with_text(&general, "Index", "See [[ ideas ]].", NoteColor::Lemon)
            .unwrap();
        service
            .create_with_text(
                &general,
                "Code",
                "`[[Ideas]]`\n```\n[[Ideas]]\n```",
                NoteColor::Lemon,
            )
            .unwrap();
        let work = service
            .create_with_text(&project, "Work", "Mine: [[Ideas]]", NoteColor::Lemon)
            .unwrap();
        let other = service
            .create_with_text(&general, "Other", "nothing yet", NoteColor::Lemon)
            .unwrap();

        let ids = |found: Vec<LinkTarget>| found.into_iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(
            ids(service.backlinks(&general, &target).unwrap()),
            vec![index.clone()]
        );
        assert_eq!(
            ids(service.backlinks(&project, &project_ideas).unwrap()),
            vec![work]
        );
        assert!(service.backlinks(&general, &other).unwrap().is_empty());

        // A note that links later is found on the next look; one that stops linking is gone.
        // The file times are set apart, so the state of each changed file differs for sure.
        std::thread::sleep(std::time::Duration::from_millis(20));
        service
            .write(Editor::Hub, &general, &other, "now [[IDEAS]]", None)
            .unwrap();
        service
            .write(Editor::Hub, &general, &index, "no link any more", None)
            .unwrap();
        let found = service.backlinks(&general, &target).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, other);
        assert_eq!(found[0].title, "Other");
        assert_eq!(found[0].folder_key, "general");

        // A note in the trash has none, and its links no longer count.
        service.delete(&general, &other).unwrap();
        assert!(service.backlinks(&general, &target).unwrap().is_empty());
        assert!(service.backlinks(&general, &other).unwrap().is_empty());
    }

    /// What a [`BacklinksHook`] saw: each step with whether it belonged to a look started inside
    /// another one, and the note's ID.
    type Steps = Arc<Mutex<Vec<(bool, BacklinksStep, String)>>>;

    /// A hook that records every step into the returned list.
    fn recording(service: &mut NotesService) -> Steps {
        let steps: Steps = Arc::default();
        let into = Arc::clone(&steps);
        service.backlinks_step = Some(BacklinksHook(Arc::new(move |_, note, step| {
            lock(&into).push((false, step, note.id.clone()));
        })));
        steps
    }

    /// How often the note `id` was read in `steps`.
    fn reads_of(steps: &Steps, id: &str) -> usize {
        lock(steps)
            .iter()
            .filter(|(_, step, note)| *step == BacklinksStep::Read && note == id)
            .count()
    }

    /// Security review (backlinks L1): the latest look wins. A look that a newer one replaced
    /// reads no file after that, answers nothing and leaves the cache as the newer look kept it.
    #[test]
    fn a_newer_backlinks_look_stops_the_older_one() {
        let dir = TempDir::new("service-backlinks-latest");
        let mut service = service(&dir);
        let general = NoteFolder::general();
        let target = service
            .create_with_text(&general, "Ideas", "the ideas", NoteColor::Lemon)
            .unwrap();
        let mut linking = Vec::new();
        for note in 0..4 {
            linking.push(
                service
                    .create_with_text(
                        &general,
                        &format!("Linking {note}"),
                        "see [[Ideas]]",
                        NoteColor::Lemon,
                    )
                    .unwrap(),
            );
        }
        linking.sort();

        // At the older look's first read, a newer look runs to its end.
        let steps: Steps = Arc::default();
        let newer: Arc<Mutex<Option<Vec<String>>>> = Arc::default();
        let nested = Arc::new(AtomicBool::new(false));
        let (into, answer, inside) = (Arc::clone(&steps), Arc::clone(&newer), Arc::clone(&nested));
        let wanted = target.clone();
        service.backlinks_step = Some(BacklinksHook(Arc::new(move |service, note, step| {
            let is_nested = inside.load(std::sync::atomic::Ordering::SeqCst);
            lock(&into).push((is_nested, step, note.id.clone()));
            if !is_nested && step == BacklinksStep::Read && lock(&answer).is_none() {
                inside.store(true, std::sync::atomic::Ordering::SeqCst);
                let found = service.backlinks(&NoteFolder::general(), &wanted).unwrap();
                *lock(&answer) = Some(found.into_iter().map(|t| t.id).collect());
                inside.store(false, std::sync::atomic::Ordering::SeqCst);
            }
        })));

        let older = service.backlinks(&general, &target).unwrap();
        assert!(older.is_empty(), "{older:?}");
        let mut newer = lock(&newer).take().unwrap();
        newer.sort();
        assert_eq!(newer, linking);
        // The older look read the one file it was at and stopped at the next note.
        let outer: Vec<BacklinksStep> = lock(&steps)
            .iter()
            .filter(|(nested, _, _)| !nested)
            .map(|(_, step, _)| *step)
            .collect();
        assert_eq!(
            outer,
            [
                BacklinksStep::Visit,
                BacklinksStep::Read,
                BacklinksStep::Visit
            ]
        );
        // What the newer look kept is all still there: the older one dropped none of it.
        assert_eq!(lock(&service.link_cache).entries.len(), linking.len() + 1);

        // The next look answers from the cache alone.
        let steps = recording(&mut service);
        let mut again: Vec<String> = service
            .backlinks(&general, &target)
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect();
        again.sort();
        assert_eq!(again, linking);
        assert!(lock(&steps)
            .iter()
            .all(|(_, step, _)| *step == BacklinksStep::Visit));
    }

    /// Security review (backlinks L2): a note too large or not UTF-8 is kept as linking nowhere
    /// for its file's state, so the next look neither reads it nor counts it against the budget
    /// again; once the file changes, it is read anew.
    #[test]
    fn backlinks_remember_notes_that_cannot_be_read() {
        let dir = TempDir::new("service-backlinks-unreadable");
        let mut service = service(&dir);
        let general = NoteFolder::general();
        let target = service
            .create_with_text(&general, "Ideas", "the ideas", NoteColor::Lemon)
            .unwrap();
        let big = service
            .create_with_text(&general, "Big", "small for now", NoteColor::Lemon)
            .unwrap();
        let binary = service
            .create_with_text(&general, "Binary", "text for now", NoteColor::Lemon)
            .unwrap();
        let fine = service
            .create_with_text(&general, "Fine", "[[Ideas]]", NoteColor::Lemon)
            .unwrap();
        let big_path = service.store().note_path(&general, &big).unwrap();
        let binary_path = service.store().note_path(&general, &binary).unwrap();
        let mut large = b"[[Ideas]] ".to_vec();
        large.resize(MAX_NOTE_BYTES + 1, b'x');
        std::fs::write(&big_path, &large).unwrap();
        std::fs::write(&binary_path, b"[[Ideas]] \xff\xfe").unwrap();
        let steps = recording(&mut service);

        let ids = |found: Vec<LinkTarget>| found.into_iter().map(|t| t.id).collect::<Vec<_>>();
        for _ in 0..3 {
            assert_eq!(
                ids(service.backlinks(&general, &target).unwrap()),
                vec![fine.clone()]
            );
        }
        // Each read once, on the first look only.
        for id in [&target, &big, &binary, &fine] {
            assert_eq!(reads_of(&steps, id), 1, "{id}");
        }
        {
            let cache = lock(&service.link_cache);
            for id in [&big, &binary] {
                let entry = &cache.entries[&(GENERAL_KEY.to_owned(), id.clone())];
                assert!(entry.targets.is_empty());
            }
        }

        // A changed file is read again: now as text, it links here.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&binary_path, "[[Ideas]] fixed").unwrap();
        let mut found = ids(service.backlinks(&general, &target).unwrap());
        found.sort();
        let mut wanted = vec![binary.clone(), fine.clone()];
        wanted.sort();
        assert_eq!(found, wanted);
        assert_eq!(reads_of(&steps, &binary), 2);
        assert_eq!(reads_of(&steps, &big), 1);
    }

    /// Security review (backlinks L2): a note another program holds open (Windows sharing) could
    /// not be read this time; that is never kept, so the next look reads it and finds its link.
    #[cfg(windows)]
    #[test]
    fn backlinks_try_a_held_note_again() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let dir = TempDir::new("service-backlinks-held");
        let mut service = service(&dir);
        let general = NoteFolder::general();
        let target = service
            .create_with_text(&general, "Ideas", "the ideas", NoteColor::Lemon)
            .unwrap();
        let held = service
            .create_with_text(&general, "Held", "[[Ideas]]", NoteColor::Lemon)
            .unwrap();
        let path = service.store().note_path(&general, &held).unwrap();
        let steps = recording(&mut service);

        // No sharing at all: every other open of the file fails while this handle lives.
        let handle = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(service.backlinks(&general, &target).unwrap().is_empty());
        assert_eq!(reads_of(&steps, &held), 1);
        assert!(!lock(&service.link_cache)
            .entries
            .contains_key(&(GENERAL_KEY.to_owned(), held.clone())));

        drop(handle);
        let found = service.backlinks(&general, &target).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, held);
        assert_eq!(reads_of(&steps, &held), 2);
    }

    /// Security review (backlinks H1): a note rewritten between the look at its file's state and
    /// the read is not kept under the state seen before, neither with the links of the new content
    /// nor as linking nowhere. The next look reads it again and keeps it under its new state.
    #[test]
    fn backlinks_keep_nothing_for_a_note_changed_before_its_read() {
        let dir = TempDir::new("service-backlinks-swapped");
        let mut service = service(&dir);
        let general = NoteFolder::general();
        let target = service
            .create_with_text(&general, "Ideas", "the ideas", NoteColor::Lemon)
            .unwrap();
        let swapped = service
            .create_with_text(&general, "Swapped", "nothing yet", NoteColor::Lemon)
            .unwrap();
        let path = service.store().note_path(&general, &swapped).unwrap();
        let steps: Steps = Arc::default();
        let (into, wanted, file) = (Arc::clone(&steps), swapped.clone(), path.clone());
        let rewritten = Arc::new(AtomicBool::new(false));
        let once = Arc::clone(&rewritten);
        service.backlinks_step = Some(BacklinksHook(Arc::new(move |_, note, step| {
            lock(&into).push((false, step, note.id.clone()));
            // Another length, so the file's state differs even on a coarse file clock.
            if step == BacklinksStep::Read
                && note.id == wanted
                && !once.swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                std::fs::write(&file, "now [[Ideas]] here").unwrap();
            }
        })));

        assert!(service.backlinks(&general, &target).unwrap().is_empty());
        assert!(rewritten.load(std::sync::atomic::Ordering::SeqCst));
        assert!(!lock(&service.link_cache)
            .entries
            .contains_key(&(GENERAL_KEY.to_owned(), swapped.clone())));

        let found = service.backlinks(&general, &target).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, swapped);
        assert_eq!(reads_of(&steps, &swapped), 2);
        let state = crate::watch::state_of(&path).unwrap();
        let cache = lock(&service.link_cache);
        let entry = &cache.entries[&(GENERAL_KEY.to_owned(), swapped.clone())];
        assert_eq!(entry.stamp, state);
    }

    /// The bytes the cache counts are what its entries hold.
    fn counted(cache: &LinkCache) -> usize {
        cache.entries.values().map(|entry| entry.bytes).sum()
    }

    /// Security review M1: the link cache never holds more than its limit over many looks, a note
    /// it has no room for is still answered (read anew each time), and the notes that are gone
    /// leave it.
    #[test]
    fn the_link_cache_stays_within_its_limit() {
        let dir = TempDir::new("service-backlinks-cache");
        let mut service = service(&dir);
        // Room for about two of the notes below.
        let limit = 8 * 1024;
        service.link_cache = Mutex::new(LinkCache::with_limit(limit));
        let general = NoteFolder::general();
        let target = service
            .create_with_text(&general, "Ideas", "the ideas", NoteColor::Lemon)
            .unwrap();
        let mut linking = Vec::new();
        for note in 0..6 {
            // 60 targets of about 40 bytes each: some 3.8 KiB in the cache.
            let mut text = String::from("[[Ideas]]");
            for link in 0..60 {
                text.push_str(&format!(" [[note {note} link {link} with a longer title]]"));
            }
            linking.push(
                service
                    .create_with_text(
                        &general,
                        &format!("Linking {note}"),
                        &text,
                        NoteColor::Lemon,
                    )
                    .unwrap(),
            );
        }
        linking.sort();

        for _ in 0..4 {
            let mut found: Vec<String> = service
                .backlinks(&general, &target)
                .unwrap()
                .into_iter()
                .map(|t| t.id)
                .collect();
            found.sort();
            assert_eq!(found, linking);
            let cache = lock(&service.link_cache);
            assert!(cache.bytes <= limit, "{} > {limit}", cache.bytes);
            assert_eq!(cache.bytes, counted(&cache));
            // Not every linking note fits, but some do.
            assert!(cache.entries.len() < linking.len() + 1);
            assert!(!cache.entries.is_empty());
        }

        // Notes in the trash leave the cache and free their room.
        for id in &linking {
            service.delete(&general, id).unwrap();
        }
        assert!(service.backlinks(&general, &target).unwrap().is_empty());
        let cache = lock(&service.link_cache);
        assert_eq!(cache.entries.len(), 1);
        assert!(cache
            .entries
            .contains_key(&(GENERAL_KEY.to_owned(), target)));
        assert_eq!(cache.bytes, counted(&cache));
    }

    /// Security review M1: a note that changes takes the room of what was kept for it, so the
    /// count never drifts.
    #[test]
    fn the_link_cache_counts_replaced_entries_once() {
        let mut cache = LinkCache::with_limit(1024);
        let at = ("general".to_owned(), "a".to_owned());
        cache.insert(at.clone(), "1", vec!["x".to_owned(); 3]);
        let first = cache.bytes;
        assert!(first > 0);
        cache.insert(at.clone(), "2", vec!["x".to_owned(); 3]);
        assert_eq!(cache.bytes, first);
        assert_eq!(cache.links_to(&at, "2", "x"), Some(true));
        assert_eq!(cache.links_to(&at, "1", "x"), None);
        assert_eq!(cache.links_to(&at, "2", "y"), Some(false));
        // Too large for the room: not kept, and the old entry is gone, so nothing stale answers.
        cache.insert(at.clone(), "3", vec!["y".repeat(100); 20]);
        assert_eq!(cache.links_to(&at, "3", "x"), None);
        assert_eq!(cache.links_to(&at, "2", "x"), None);
        assert_eq!(cache.bytes, 0);
        cache.insert(at.clone(), "4", Vec::new());
        cache.retain_seen(&HashSet::new());
        assert!(cache.entries.is_empty());
        assert_eq!(cache.bytes, 0);
    }

    /// ADR 0016: a rename by the person rewrites the links that named the note, in every scope
    /// whose links resolved to it, and leaves alone links to another note of the same title,
    /// notes on the desktop and links in code.
    #[test]
    fn a_rename_takes_its_links_along() {
        let dir = TempDir::new("service-relink");
        let service = service(&dir);
        let general = NoteFolder::general();
        let project = NoteFolder::at(dir.path().join("work"));
        let target = service
            .create_with_text(&general, "Ideas", "the ideas", NoteColor::Lemon)
            .unwrap();
        // The project has an "Ideas" of its own: its links name that one.
        service
            .create_with_text(&project, "Ideas", "project ideas", NoteColor::Lemon)
            .unwrap();
        let from_general = service
            .create_with_text(
                &general,
                "Index",
                "See [[ideas]] and `[[Ideas]]`.",
                NoteColor::Lemon,
            )
            .unwrap();
        let from_project = service
            .create_with_text(&project, "Work", "Mine: [[Ideas]]", NoteColor::Lemon)
            .unwrap();
        let on_desk = service
            .create_with_text(&general, "Desk", "[[Ideas]]", NoteColor::Lemon)
            .unwrap();
        service
            .set_open(&NotesService::key(&general, &on_desk).unwrap(), true)
            .unwrap();

        let renamed = service
            .rename_relinking(&general, &target, "Ideas 2026")
            .unwrap();
        assert_eq!(
            renamed,
            Renamed {
                relinked: 1,
                skipped: 1
            }
        );
        assert_eq!(
            text_of(&service, &general, &from_general),
            "See [[Ideas 2026]] and `[[Ideas]]`."
        );
        assert_eq!(
            text_of(&service, &project, &from_project),
            "Mine: [[Ideas]]"
        );
        assert_eq!(text_of(&service, &general, &on_desk), "[[Ideas]]");
    }

    /// ADR 0016: a title that follows the first line, a plain rename (a sticky note's), or one
    /// only cased otherwise keeps every link as it is; a title that cannot stand in a link counts
    /// its links as skipped.
    #[test]
    fn links_change_only_with_a_new_title_by_the_person() {
        let dir = TempDir::new("service-relink-kept");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let target = service
            .create_with_text(&folder, "Plan", "p", NoteColor::Lemon)
            .unwrap();
        let from = service
            .create_with_text(&folder, "From", "[[Plan]]", NoteColor::Lemon)
            .unwrap();
        service.rename(&folder, &target, "Plan B", false).unwrap();
        assert_eq!(text_of(&service, &folder, &from), "[[Plan]]");
        service.rename_relinking(&folder, &target, "Plan").unwrap();
        // By the person, but without taking the links along: they keep the old title.
        service.rename(&folder, &target, "Plan C", true).unwrap();
        assert_eq!(text_of(&service, &folder, &from), "[[Plan]]");
        service.rename(&folder, &target, "Plan", true).unwrap();
        assert_eq!(
            service.rename_relinking(&folder, &target, "PLAN").unwrap(),
            Renamed::default()
        );
        assert_eq!(text_of(&service, &folder, &from), "[[Plan]]");
        let unfit = service
            .rename_relinking(&folder, &target, "Plan [draft]")
            .unwrap();
        assert_eq!(
            unfit,
            Renamed {
                relinked: 0,
                skipped: 1
            }
        );
        assert_eq!(text_of(&service, &folder, &from), "[[Plan]]");
    }

    /// ADR 0016: "Create note" for a link makes the titled note once; a second call finds it.
    #[test]
    fn a_linked_note_is_made_once() {
        let dir = TempDir::new("service-linked");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let made = service
            .create_linked(&folder, "New idea", NoteColor::Peach)
            .unwrap();
        assert!(!made.existed);
        assert_eq!(made.note.title, "New idea");
        assert_eq!(made.note.color, NoteColor::Peach);
        assert!(!made.note.auto_titled);
        let again = service
            .create_linked(&folder, "new IDEA", NoteColor::Peach)
            .unwrap();
        assert!(again.existed);
        assert_eq!(again.note.id, made.note.id);
        assert_eq!(service.list_notes(&folder).unwrap().len(), 1);
        let bad = service.create_linked(&folder, "a [b]", NoteColor::Lemon);
        assert_eq!(bad.unwrap_err().code(), "invalid-title");
    }

    // ---- Earlier versions (ADR 0019) -----------------------------------------------------------

    fn service_with_history(dir: &TempDir) -> NotesService {
        service(dir).with_history(HistoryStore::open(&dir.path().join("data").join("history")))
    }

    fn version_count(service: &NotesService, folder: &NoteFolder, id: &str) -> usize {
        service.list_versions(folder, id).unwrap().versions.len()
    }

    /// A save keeps the text it replaces in the data folder, never beside the notes; at most one
    /// per ten minutes, and always before a large deletion.
    #[test]
    fn a_save_keeps_the_text_it_replaces_outside_the_notes_folder() {
        let dir = TempDir::new("service-history-save");
        let service = service_with_history(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "", NoteColor::Sky)
            .unwrap();
        let opened = service.open_note(&folder, &id).unwrap();
        let long = "marker-history-save-1 ".repeat(100);
        let first = service
            .write(Editor::Hub, &folder, &id, &long, Some(&opened.version))
            .unwrap();
        // The empty text before is no version.
        assert_eq!(version_count(&service, &folder, &id), 0);
        let second = service
            .write(Editor::Hub, &folder, &id, &format!("{long}!"), Some(&first))
            .unwrap();
        assert_eq!(version_count(&service, &folder, &id), 1);
        // Within ten minutes, typing keeps nothing more; a large deletion does.
        let third = service
            .write(
                Editor::Hub,
                &folder,
                &id,
                &format!("{long}!?"),
                Some(&second),
            )
            .unwrap();
        assert_eq!(version_count(&service, &folder, &id), 1);
        service
            .write(Editor::Hub, &folder, &id, "short", Some(&third))
            .unwrap();
        let listed = service.list_versions(&folder, &id).unwrap();
        assert_eq!(listed.versions.len(), 2);
        assert_eq!(listed.versions[0].kind, VersionKind::Cut);
        assert_eq!(listed.text, "short");
        assert!(listed.enabled);
        // Nothing of it lies in the notes folder.
        let in_notes = walk(&dir.path().join("notes"), &dir.path().join("notes"));
        assert_eq!(
            in_notes,
            [
                "general",
                "general/.lock",
                "general/Plan.md",
                "general/folder.json"
            ]
        );
        // A write that is refused keeps nothing.
        let refused = service.write(Editor::Hub, &folder, &id, "", Some("stale"));
        assert!(matches!(
            refused,
            Err(ServiceError::Notes(NotesError::Changed))
        ));
        assert_eq!(version_count(&service, &folder, &id), 2);
    }

    /// Every path below `dir`, relative to `top`, with `/`, sorted.
    fn walk(top: &std::path::Path, dir: &std::path::Path) -> Vec<String> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let relative = path.strip_prefix(top).unwrap().to_string_lossy();
            found.push(relative.replace('\\', "/"));
            if path.is_dir() {
                found.extend(walk(top, &path));
            }
        }
        found.sort();
        found
    }

    /// Bringing a version back keeps the text before it first, writes against the version the
    /// page read, and follows every editor rule.
    #[test]
    fn a_version_comes_back_the_normal_way_and_can_be_undone() {
        let dir = TempDir::new("service-history-restore");
        let service = service_with_history(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "marker-restore-old", NoteColor::Sky)
            .unwrap();
        let opened = service.open_note(&folder, &id).unwrap();
        service
            .write(Editor::Hub, &folder, &id, "now", Some(&opened.version))
            .unwrap();
        let listed = service.list_versions(&folder, &id).unwrap();
        let old = listed.versions[0].id.clone();
        assert_eq!(
            service.read_version(&folder, &id, &old).unwrap(),
            "marker-restore-old"
        );
        // A stale version is `changed`, nothing written, nothing kept.
        let stale = service.restore_version(&folder, &id, &old, &opened.version);
        assert_eq!(stale.unwrap_err().code(), "changed");
        assert_eq!(version_count(&service, &folder, &id), 1);
        let restored = service
            .restore_version(&folder, &id, &old, &listed.version)
            .unwrap();
        assert_eq!(restored.text, "marker-restore-old");
        let after = service.list_versions(&folder, &id).unwrap();
        assert_eq!(after.versions[0].kind, VersionKind::Restore);
        assert!(!after.versions[0].same);
        assert!(after.versions[1].same);
        // Undone the same way.
        let undone = service
            .restore_version(&folder, &id, &after.versions[0].id, &after.version)
            .unwrap();
        assert_eq!(undone.text, "now");
        // On the desktop its sticky note is its only editor.
        let key = NotesService::key(&folder, &id).unwrap();
        service.set_open(&key, true).unwrap();
        let fresh = service.list_versions(&folder, &id).unwrap();
        assert!(fresh.on_desktop);
        let desk = service.restore_version(&folder, &id, &old, &fresh.version);
        assert_eq!(desk.unwrap_err().code(), "on-desktop");
        service.set_open(&key, false).unwrap();
        // Off: nothing can be kept before the write, so nothing is written.
        service.history().set_enabled(false);
        let off = service.restore_version(&folder, &id, &old, &fresh.version);
        assert_eq!(off.unwrap_err().code(), "versions-off");
        assert!(!service.list_versions(&folder, &id).unwrap().enabled);
        assert_eq!(
            service
                .read_version(&folder, &id, "1-e")
                .unwrap_err()
                .code(),
            "not-found"
        );
        assert_eq!(
            service.read_version(&folder, &id, "x").unwrap_err().code(),
            "invalid-id"
        );
    }

    /// Read only, nothing is kept and nothing comes back.
    #[test]
    fn read_only_versions_change_nothing() {
        let dir = TempDir::new("service-history-readonly");
        let writable = Arc::new(AtomicBool::new(true));
        let store = NotesStore::new(&dir.path().join("notes"), writable.clone());
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        let service = NotesService::new(store, meta, categories, marks, templates)
            .with_history(HistoryStore::open(&dir.path().join("history")));
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "kept", NoteColor::Sky)
            .unwrap();
        let opened = service.open_note(&folder, &id).unwrap();
        service
            .write(Editor::Hub, &folder, &id, "now", Some(&opened.version))
            .unwrap();
        let listed = service.list_versions(&folder, &id).unwrap();
        writable.store(false, std::sync::atomic::Ordering::SeqCst);
        let refused =
            service.restore_version(&folder, &id, &listed.versions[0].id, &listed.version);
        assert_eq!(refused.unwrap_err().code(), "read-only");
        assert_eq!(service.open_note(&folder, &id).unwrap().text, "now");
    }

    /// Hangar's change is kept as Hangar Note reads it, and a note gone for good, out of the list
    /// and the trash, takes its versions along.
    #[test]
    fn changes_from_outside_are_kept_and_gone_notes_lose_their_versions() {
        let dir = TempDir::new("service-history-outside");
        let service = service_with_history(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Plan", "mine", NoteColor::Sky)
            .unwrap();
        service.open_note(&folder, &id).unwrap();
        let file = service.store().note_path(&folder, &id).unwrap();
        std::fs::write(&file, "marker-from-hangar").unwrap();
        service.open_note(&folder, &id).unwrap();
        let listed = service.list_versions(&folder, &id).unwrap();
        assert_eq!(listed.versions.len(), 1);
        assert_eq!(listed.versions[0].kind, VersionKind::Outside);
        assert!(listed.versions[0].same);
        // In the trash the versions stay, so a restored note has them.
        service.delete(&folder, &id).unwrap();
        service.list_notes(&folder).unwrap();
        assert_eq!(service.versions_summary().count, 1);
        // Versions of a note the scope no longer has, in its list or its trash, go.
        let gone = "3e7db15f-6f40-4182-bdce-4f5a6b7c8d9e";
        service
            .history()
            .keep(GENERAL_KEY, gone, "orphan", VersionKind::Edit, 1)
            .unwrap();
        assert_eq!(service.versions_summary().count, 2);
        service.clean_up_versions();
        assert_eq!(service.versions_summary().count, 1);
        assert_eq!(service.delete_all_versions().unwrap(), 1);
        assert_eq!(service.versions_summary().count, 0);
    }

    /// Security review M1: while another thread holds `history/.lock`, a save writes the note at
    /// once and the scope lock, which Hangar takes too, is free again while the version waits.
    #[test]
    fn a_held_history_never_holds_up_a_save_or_the_scope_lock() {
        let dir = TempDir::new("service-history-busy");
        let service = Arc::new(service_with_history(&dir));
        let folder = NoteFolder::general();
        let long = "marker-busy line\n".repeat(200);
        let id = service
            .create_with_text(&folder, "Plan", &long, NoteColor::Sky)
            .unwrap();
        let file = service.store().note_path(&folder, &id).unwrap();
        let scope_lock = file.with_file_name(".lock");
        let held = service.history().hold_lock();
        // A save that waited for the held history would take its whole `LOCK_WAIT`; half of it
        // tells the two apart and leaves a loaded machine (parallel test runs) room to breathe.
        let never_waited = crate::history::LOCK_WAIT / 2;
        // Typing: written and answered without waiting for the history.
        let started = std::time::Instant::now();
        service
            .write(Editor::Hub, &folder, &id, &format!("{long}!"), None)
            .unwrap();
        assert!(started.elapsed() < never_waited, "{:?}", started.elapsed());
        // A large deletion waits a moment for its version, but only after the note is written and
        // with the scope lock free.
        let worker = Arc::clone(&service);
        let saving_folder = folder.clone();
        let saving_id = id.clone();
        let started = std::time::Instant::now();
        let saving = std::thread::spawn(move || {
            worker
                .write(Editor::Hub, &saving_folder, &saving_id, "short", None)
                .unwrap();
        });
        while std::fs::read_to_string(&file).unwrap() != "short" {
            assert!(started.elapsed() < never_waited, "{:?}", started.elapsed());
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let hangar = crate::fsio::take_lock(
            &scope_lock,
            std::time::Duration::from_millis(20),
            std::time::Duration::from_millis(1),
        );
        assert!(hangar.is_ok(), "the scope lock is still held");
        drop(hangar);
        saving.join().unwrap();
        assert!(started.elapsed() < never_waited, "{:?}", started.elapsed());
        drop(held);
        // Skipped while the history was busy, never kept late under a lock of the notes.
        assert_eq!(version_count(&service, &folder, &id), 0);
    }

    /// A data folder inside a folder Hangar Drive syncs keeps no versions: they never travel.
    #[test]
    fn no_versions_in_a_synced_folder() {
        let dir = TempDir::new("service-history-synced");
        std::fs::create_dir_all(dir.path().join(crate::sync_root::MARKER)).unwrap();
        let history = HistoryStore::open(&dir.path().join("data").join("history"));
        assert!(!history.enabled());
    }

    /// A note whose file name the index reader once refused lost its entry, and with it its
    /// earlier versions: the clean up took it for a note that is gone.
    #[test]
    fn a_long_title_of_wide_characters_keeps_its_earlier_versions() {
        let dir = TempDir::new("service-history-wide");
        let service = service_with_history(&dir);
        let folder = NoteFolder::general();
        let title = "\u{6F22}".repeat(120);
        let id = service
            .create_with_text(&folder, &title, "mine", NoteColor::Sky)
            .unwrap();
        service
            .history()
            .keep(
                GENERAL_KEY,
                &id,
                "before",
                VersionKind::Edit,
                crate::fsio::now_ms(),
            )
            .unwrap();
        service.list_notes(&folder).unwrap();
        service.clean_up_versions();
        assert_eq!(service.versions_summary().count, 1);
        service.delete(&folder, &id).unwrap();
        service.list_notes(&folder).unwrap();
        service.clean_up_versions();
        assert_eq!(service.versions_summary().count, 1);
    }
}
