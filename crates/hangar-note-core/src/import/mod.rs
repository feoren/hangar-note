//! Notes from a folder of Markdown files (ADR 0029): an Obsidian vault, a folder of `.md` files
//! from another app. Two steps, both reading the folder anew: [`preview`] says what an import
//! would make and leave out, [`run`] makes the notes. Copying only: nothing in the chosen folder is
//! ever written, moved or deleted.
//!
//! - **The folder** must be on a local drive and no link itself ([`check_source`]); it is read by
//!   the rules of `walk.rs` (Markdown only, hidden entries skipped, no link followed, bounded).
//! - **Each file** becomes a note by the rules of `text.rs` (UTF-8, front matter, title, links)
//!   and `plan.rs` (duplicates, the room of the scope).
//! - **The notes** are made through the notes service ([`NotesService::create_imported`]) by the
//!   store's rules for every new note: under the scope lock of contract "notes-shared 1"
//!   (ADR 0005), a free file name never over another file, never by writing into the notes folder
//!   from here. They are made in small batches ([`BATCH_NOTES`]), one hold of the lock and one
//!   write of `folder.json` each.
//! - **A run** reports its progress after every batch and stops before the next one once `cancel`
//!   is set; what it made until then stays and is counted. Between two batches it leaves the lock
//!   free for [`BATCH_PAUSE`], so Hangar, which asks for it every 10 ms, gets it in between.
//! - **Reading** (preview and the start of a run) stops at the next file once `cancel` is set
//!   ([`ImportError::Cancelled`]).
//!
//! Limits: at most [`MAX_IMPORT_FILES`] Markdown files and [`MAX_IMPORT_BYTES`] are read per
//! import, the same numbers as one scope's notes (`MAX_SCOPE_NOTES`) and one search's reading
//! (`notes.rs`), so an import never brings more than a scope holds or a search can read; at most
//! [`MAX_IMPORT_ENTRIES`] entries are looked at, and folders [`MAX_IMPORT_DEPTH`] deep.

pub mod plan;
pub mod sticky;
pub mod text;
pub mod walk;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::access::on_network_drive;
use crate::fsio::{is_cloud_placeholder, is_regular_dir};
use crate::meta::NoteColor;
use crate::notes::{NoteFolder, NotesError, NotesStore, MAX_SCOPE_NOTES};
use crate::service::{NotesService, ServiceError};
use crate::vault::git::{is_local_dir, is_remote};

use plan::{Existing, Item};

/// Folders this deep below the chosen one are read; deeper ones are named and left out. Notes
/// apps nest a few levels; sixteen leaves room for any real vault and bounds the walk.
pub const MAX_IMPORT_DEPTH: usize = 16;
/// Markdown files read per import: as many notes as one scope holds (`MAX_SCOPE_NOTES`).
pub const MAX_IMPORT_FILES: usize = MAX_SCOPE_NOTES;
/// Bytes of Markdown read per import: what one search reads at most (`notes.rs`), so the notes
/// an import brings can be searched in one go. An import holds these texts while it plans (the
/// files read, then the notes made from them, one after the other) and at most as much again of
/// the scope's notes that share a title with one of them (`existing_texts`); duplicates within
/// the import are found by a hash of their text, not a copy.
pub const MAX_IMPORT_BYTES: usize = 64 * 1024 * 1024;
/// Entries (files and folders, Markdown or not) looked at per import: ten per note a scope can
/// hold leaves room for attachments, and a folder chosen by mistake (a whole drive) ends soon.
pub const MAX_IMPORT_ENTRIES: usize = 10 * MAX_SCOPE_NOTES;
/// Problems the window gets by name; the rest only as a number.
pub const MAX_LISTED_PROBLEMS: usize = 200;
/// Notes made under one hold of the scope lock (`NotesStore::create_notes`). Each costs a file
/// created, written and synced, a few milliseconds; 32 of them keep the hold far below the two
/// seconds Hangar waits for the lock (`SCOPE_LOCK_WAIT`), while `folder.json` is written once per
/// batch instead of once per note: 3000 notes one by one took 146 s in a release build, the
/// index rewrite growing with every note.
pub const BATCH_NOTES: usize = 32;
/// Bytes of text written under one hold of the scope lock, for the same reason.
pub const BATCH_BYTES: usize = 4 * 1024 * 1024;
/// The scope lock stays free this long after each batch. Hangar asks for it every 10 ms and gives
/// up after two seconds with "busy" (its `notes_lock.rs`: `LOCK_PAUSE`, `LOCK_TIMEOUT`); a batch
/// holds it for about 80 ms (5000 notes in 157 batches took 13 s). Taking it again at once could
/// win against Hangar's next try batch after batch; 25 ms, more than two of Hangar's tries, lets
/// it in, at a cost of about 4 s on 5000 notes.
pub const BATCH_PAUSE: Duration = Duration::from_millis(25);
/// A read of the Sticky Notes database is interrupted after this long: a real one is read in
/// well under a second, a crafted one could run for hours.
pub const STICKY_QUERY_TIME: Duration = Duration::from_secs(60);
/// Progress reaches the window at most this often (`ProgressGate`).
pub const PROGRESS_EVERY: Duration = Duration::from_millis(200);

/// The bounds of one import; the tests use smaller ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub depth: usize,
    pub files: usize,
    pub bytes: usize,
    pub entries: usize,
    /// Notes per batch ([`BATCH_NOTES`]).
    pub batch: usize,
    /// The pause after each batch ([`BATCH_PAUSE`]).
    pub pause: Duration,
    /// How long one read of a Sticky Notes database may take before it is interrupted
    /// ([`STICKY_QUERY_TIME`]).
    pub query_time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            depth: MAX_IMPORT_DEPTH,
            files: MAX_IMPORT_FILES,
            bytes: MAX_IMPORT_BYTES,
            entries: MAX_IMPORT_ENTRIES,
            batch: BATCH_NOTES,
            pause: BATCH_PAUSE,
            query_time: STICKY_QUERY_TIME,
        }
    }
}

/// Why a file or folder does not become a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkipReason {
    /// Larger than a note may be (`MAX_NOTE_BYTES`).
    TooLarge,
    /// Not UTF-8 text.
    NotUtf8,
    /// Nothing but white space (front matter aside).
    Empty,
    /// A symbolic link, junction or other reparse point: never followed.
    Link,
    /// Could not be read.
    Unreadable,
    /// A folder deeper than [`MAX_IMPORT_DEPTH`].
    TooDeep,
    /// Beyond [`MAX_IMPORT_FILES`] or [`MAX_IMPORT_BYTES`]: not read.
    OverLimit,
    /// No title is left once cleaned.
    NoTitle,
    /// The scope holds as many notes as it may.
    ScopeFull,
    /// Making the note failed.
    NotSaved,
    /// Cloud storage's placeholder: on the server only, so reading it would download it.
    NotDownloaded,
    /// Named like a Windows device (`CON.md`): opening it would open the device.
    ReservedName,
}

/// A file or folder left out, by its path below the chosen folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub path: String,
    pub reason: SkipReason,
}

/// A Markdown file as read: its path below the chosen folder as shown and as a link names it
/// (`/` between folders), its name without extension, and its text or why there is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub shown: String,
    pub key: String,
    pub stem: String,
    pub read: Result<String, SkipReason>,
}

/// What the link pass found in all notes (`text.rs`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hints {
    /// Links that now name the title of the imported note.
    pub converted_links: usize,
    /// Of `converted_links`, the ones whose alias or heading is gone.
    pub trimmed_links: usize,
    /// Obsidian links left as written.
    pub kept_links: usize,
    /// Notes whose front matter was removed with more than a title in it (tags, aliases, a date).
    pub cleared_front_matter: usize,
    /// Embedded files and images: left as text, the files are not imported.
    pub embeds: usize,
}

/// What an import would do, for the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    /// Notes it would make.
    pub notes: usize,
    /// Notes the scope already has (same title and text).
    pub duplicates: usize,
    /// Files that are no Markdown, never read.
    pub other_files: usize,
    /// A limit was reached: not the whole folder was looked at.
    pub cut: bool,
    pub hints: Hints,
    /// What only an import from Windows Sticky Notes has to say (ADR 0031); `None` for a folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sticky: Option<sticky::StickyCounts>,
    /// At most [`MAX_LISTED_PROBLEMS`], sorted by path.
    pub problems: Vec<Problem>,
    /// All of them.
    pub problem_count: usize,
}

/// What a run did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// Notes made.
    pub created: usize,
    /// Notes the run meant to make.
    pub total: usize,
    pub duplicates: usize,
    /// Stopped by the person before every note was made.
    pub cancelled: bool,
    /// At most [`MAX_LISTED_PROBLEMS`]: the files left out and the notes that failed.
    pub problems: Vec<Problem>,
    pub problem_count: usize,
}

/// How far a run is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

/// Lets a run's progress through at most once per `every`, and always its first and last step,
/// so the window gets a few events a second however many notes there are.
#[derive(Debug)]
pub struct ProgressGate {
    every: Duration,
    last: Option<Instant>,
}

impl ProgressGate {
    pub fn new(every: Duration) -> Self {
        Self { every, last: None }
    }

    pub fn admit(&mut self, now: Instant, progress: Progress) -> bool {
        let due = progress.done >= progress.total
            || self
                .last
                .is_none_or(|last| now.saturating_duration_since(last) >= self.every);
        if due {
            self.last = Some(now);
        }
        due
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// The folder lies on a network share or device, by its path or once resolved.
    #[error("The folder is not on a local drive")]
    NotLocal,
    /// Not a folder, gone, or a link to one.
    #[error("The path is no plain folder")]
    NotAFolder,
    /// The folder is the notes folder itself, or lies in it or around it.
    #[error("The folder is the notes folder")]
    NotesFolder,
    /// The folder is cloud storage's placeholder: its list is on the server only.
    #[error("The folder is not downloaded")]
    NotDownloaded,
    /// The Sticky Notes database is not at its usual place (ADR 0031).
    #[error("The Sticky Notes data was not found")]
    StickyNotFound,
    /// A file that is no Sticky Notes database this version understands (ADR 0031).
    #[error("Not a Sticky Notes database this version reads")]
    Unsupported,
    /// The Sticky Notes database could not be copied or read (ADR 0031).
    #[error("The Sticky Notes data could not be read")]
    StickyUnreadable,
    /// The person stopped the reading.
    #[error("Cancelled")]
    Cancelled,
    #[error(transparent)]
    Service(#[from] ServiceError),
}

impl From<NotesError> for ImportError {
    fn from(error: NotesError) -> Self {
        Self::Service(error.into())
    }
}

impl ImportError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotLocal => "not-local",
            Self::NotAFolder => "not-a-folder",
            Self::NotesFolder => "notes-folder",
            Self::NotDownloaded => "not-downloaded",
            Self::StickyNotFound => "sticky-not-found",
            Self::Unsupported => "unsupported",
            Self::StickyUnreadable => "sticky-unreadable",
            Self::Cancelled => "cancelled",
            Self::Service(error) => error.code(),
        }
    }
}

/// A fresh, unguessable name for a prepared import (122 random bits), so the window names the
/// folder the backend keeps by a token, never by its path.
pub fn new_token() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// The chosen folder may be read: absolute and local by its text and by its drive's kind before
/// it is touched (a drive letter mapped to a share is asked of Windows, which does not open it),
/// not cloud storage's placeholder, a plain folder (not a link), local once resolved, and apart
/// from the notes folder `notes_root` (an import of the notes into themselves would only copy them
/// around). Answers the folder as resolved, which every file read must lie below.
pub fn check_source(root: &Path, notes_root: &Path) -> Result<PathBuf, ImportError> {
    if !root.is_absolute() || is_remote(root) || on_network_drive(root) {
        return Err(ImportError::NotLocal);
    }
    // Attributes only: a look that opens nothing and downloads nothing.
    let meta = std::fs::symlink_metadata(root).map_err(|_| ImportError::NotAFolder)?;
    if is_cloud_placeholder(&meta) {
        return Err(ImportError::NotDownloaded);
    }
    if !is_regular_dir(root) {
        return Err(ImportError::NotAFolder);
    }
    if !is_local_dir(root) {
        return Err(ImportError::NotLocal);
    }
    let real = std::fs::canonicalize(root).map_err(|_| ImportError::NotAFolder)?;
    // The notes folder may not exist yet; then nothing can lie in it.
    if let Ok(notes) = std::fs::canonicalize(notes_root) {
        if real.starts_with(&notes) || notes.starts_with(&real) {
            return Err(ImportError::NotesFolder);
        }
    }
    Ok(real)
}

/// The chosen folder's name as the preview shows it: its last part, invisible and bidirectional
/// control characters dropped and control characters as `?` (`walk::shown`), so a crafted folder
/// name cannot reorder what the dialog says.
pub fn shown_folder_name(root: &Path) -> String {
    walk::shown(root.file_name().unwrap_or(root.as_os_str()))
}

/// Everything a run would do, worked out from the folder as it is now.
#[derive(Debug)]
struct Planned {
    items: Vec<Item>,
    duplicates: usize,
    problems: Vec<Problem>,
    hints: Hints,
    other_files: usize,
    cut: bool,
    /// The color each note gets, by the path it is shown under (only Sticky Notes has colors).
    colors: HashMap<String, NoteColor>,
    sticky: Option<sticky::StickyCounts>,
}

/// Problems by path; the Sticky Notes import names a note `#12`, which sorts after `#5`.
fn by_path(a: &Problem, b: &Problem) -> std::cmp::Ordering {
    let number = |problem: &Problem| problem.path.strip_prefix('#')?.parse::<usize>().ok();
    match (number(a), number(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        _ => a.path.cmp(&b.path),
    }
}

fn listed(mut problems: Vec<Problem>) -> (Vec<Problem>, usize) {
    let count = problems.len();
    problems.truncate(MAX_LISTED_PROBLEMS);
    (problems, count)
}

/// The texts of the scope's notes whose title (in any case) one of `titles` has, read within
/// [`MAX_IMPORT_BYTES`]: a duplicate is never larger than the file it repeats, so the import's
/// own budget is enough for every real one. A note that cannot be read is no duplicate.
fn existing_texts(
    service: &NotesService,
    folder: &NoteFolder,
    titles: &HashSet<String>,
) -> Result<(Existing, usize), ImportError> {
    let notes = service.store().list_notes(folder)?;
    let count = notes.len();
    let mut existing = Existing::new();
    let mut budget = MAX_IMPORT_BYTES;
    for note in notes {
        let title = note.title.to_lowercase();
        if !titles.contains(&title) {
            continue;
        }
        let Ok(text) = service.store().read_note(folder, &note.id) else {
            continue;
        };
        if text.len() > budget {
            break;
        }
        budget -= text.len();
        existing.entry(title).or_default().push(text);
    }
    Ok((existing, count))
}

/// The drafts as the notes the scope takes: the duplicates left out and counted, the room of the
/// scope and of `folder.json` kept to; what does not fit is added to `problems`.
fn settle(
    service: &NotesService,
    folder: &NoteFolder,
    drafts: Vec<plan::Draft>,
    problems: &mut Vec<Problem>,
) -> Result<(Vec<Item>, usize), ImportError> {
    let titles: HashSet<String> = drafts
        .iter()
        .map(|draft| draft.title.to_lowercase())
        .collect();
    let (existing, count) = existing_texts(service, folder, &titles)?;
    let room = MAX_SCOPE_NOTES.saturating_sub(count);
    let (items, duplicates, full) = plan::finish(drafts, &existing, room);
    problems.extend(full);
    let index_room = service.store().index_room(folder)?;
    let (items, too_many) = plan::fit_index(items, index_room, NotesStore::new_entry_bytes);
    problems.extend(too_many);
    Ok((items, duplicates))
}

fn plan_folder(
    service: &NotesService,
    folder: &NoteFolder,
    root: &Path,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<Planned, ImportError> {
    if !service.store().writable() {
        return Err(NotesError::ReadOnly.into());
    }
    let within = check_source(root, service.store().root())?;
    let scan = walk::scan(root, &within, limits, cancel);
    if scan.cancelled {
        return Err(ImportError::Cancelled);
    }
    let (mut drafts, mut problems) =
        plan::prepare(scan.files, cancel).ok_or(ImportError::Cancelled)?;
    problems.extend(scan.problems);
    let hints = plan::link_pass(&mut drafts);
    let (items, duplicates) = settle(service, folder, drafts, &mut problems)?;
    problems.sort_by(by_path);
    Ok(Planned {
        items,
        duplicates,
        problems,
        hints,
        other_files: scan.other_files,
        cut: scan.cut,
        colors: HashMap::new(),
        sticky: None,
    })
}

/// What importing `root` into `folder` would do, read from the folder as it is now.
/// Writes nothing. Once `cancel` is set it stops at the next file with
/// [`ImportError::Cancelled`].
pub fn preview(
    service: &NotesService,
    folder: &NoteFolder,
    root: &Path,
    cancel: &AtomicBool,
) -> Result<Preview, ImportError> {
    preview_within(service, folder, root, &Limits::default(), cancel)
}

pub(crate) fn preview_within(
    service: &NotesService,
    folder: &NoteFolder,
    root: &Path,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<Preview, ImportError> {
    let planned = plan_folder(service, folder, root, limits, cancel)?;
    let (problems, problem_count) = listed(planned.problems);
    Ok(Preview {
        notes: planned.items.len(),
        duplicates: planned.duplicates,
        other_files: planned.other_files,
        cut: planned.cut,
        hints: planned.hints,
        sticky: planned.sticky,
        problems,
        problem_count,
    })
}

/// The notes of a run in batches of at most [`BATCH_NOTES`] notes and [`BATCH_BYTES`] of text
/// (one note always fits, being at most `MAX_NOTE_BYTES`).
fn batches(items: Vec<Item>, notes: usize) -> Vec<Vec<Item>> {
    let mut all = Vec::new();
    let mut batch: Vec<Item> = Vec::new();
    let mut bytes = 0;
    for item in items {
        if !batch.is_empty()
            && (batch.len() >= notes.max(1) || bytes + item.text.len() > BATCH_BYTES)
        {
            all.push(std::mem::take(&mut batch));
            bytes = 0;
        }
        bytes += item.text.len();
        batch.push(item);
    }
    if !batch.is_empty() {
        all.push(batch);
    }
    all
}

/// Imports `root` into `folder`: the folder is read again and planned as [`preview`] does, then
/// the notes are made a batch at a time ([`NotesService::create_imported`]). `progress` hears of
/// every batch (the caller thins it out with a [`ProgressGate`]); once `cancel` is set the run
/// stops before the next batch, or while it still reads the folder with nothing made. A scope
/// that is full or became read only, or a batch that failed as a whole, ends the run, every note
/// not made then named as a problem.
pub fn run(
    service: &NotesService,
    folder: &NoteFolder,
    root: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Outcome, ImportError> {
    run_within(service, folder, root, &Limits::default(), cancel, progress)
}

pub(crate) fn run_within(
    service: &NotesService,
    folder: &NoteFolder,
    root: &Path,
    limits: &Limits,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Outcome, ImportError> {
    let planned = match plan_folder(service, folder, root, limits, cancel) {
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

/// The notes of a planned import, made a batch at a time; shared by the folder import and the
/// Sticky Notes import (ADR 0031). A planned color is saved once per batch, after its notes exist.
fn make_notes(
    service: &NotesService,
    folder: &NoteFolder,
    planned: Planned,
    limits: &Limits,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Outcome {
    let total = planned.items.len();
    let mut problems = planned.problems;
    let mut created = 0;
    let mut done = 0;
    let mut cancelled = false;
    let mut ended: Option<SkipReason> = None;
    progress(Progress { done, total });
    for (index, batch) in batches(planned.items, limits.batch).into_iter().enumerate() {
        if let Some(reason) = ended {
            problems.extend(batch.into_iter().map(|item| Problem {
                path: item.shown,
                reason,
            }));
            continue;
        }
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        if index > 0 && !limits.pause.is_zero() {
            std::thread::sleep(limits.pause);
        }
        let notes: Vec<(String, String)> = batch
            .iter()
            .map(|item| (item.title.clone(), item.text.clone()))
            .collect();
        let results = match service.create_imported(folder, &notes) {
            Ok(results) => results,
            Err(error) => {
                // The whole batch failed (the lock, the index): later ones would fail alike.
                eprintln!("hangar-note: imported notes not made: {}", error.code());
                let reason = match error {
                    ServiceError::Notes(NotesError::IndexFull(_)) => SkipReason::ScopeFull,
                    _ => SkipReason::NotSaved,
                };
                ended = Some(reason);
                done += batch.len();
                problems.extend(batch.into_iter().map(|item| Problem {
                    path: item.shown,
                    reason,
                }));
                progress(Progress { done, total });
                continue;
            }
        };
        let mut colored: Vec<(String, NoteColor)> = Vec::new();
        for (item, result) in batch.into_iter().zip(results) {
            match result {
                Ok(id) => {
                    created += 1;
                    if let Some(color) = planned.colors.get(&item.shown) {
                        colored.push((id, *color));
                    }
                }
                Err(error) => {
                    let reason = match error {
                        NotesError::IndexFull(_) => SkipReason::ScopeFull,
                        _ => SkipReason::NotSaved,
                    };
                    if matches!(error, NotesError::IndexFull(_) | NotesError::ReadOnly) {
                        ended = Some(reason);
                    }
                    problems.push(Problem {
                        path: item.shown,
                        reason,
                    });
                }
            }
            done += 1;
        }
        if !colored.is_empty() {
            // The notes exist either way; a color that could not be saved leaves them in the
            // default one.
            if let Err(error) = service.set_colors(folder, &colored) {
                eprintln!("hangar-note: imported colors not saved: {}", error.code());
            }
        }
        progress(Progress { done, total });
    }
    problems.sort_by(by_path);
    let (problems, problem_count) = listed(problems);
    Outcome {
        created,
        total,
        duplicates: planned.duplicates,
        cancelled,
        problems,
        problem_count,
    }
}

#[cfg(test)]
mod tests;
