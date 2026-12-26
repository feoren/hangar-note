//! Splitting a part of a note off into its own note and merging several notes into one
//! (ADR 0075). Only private notes: these are the only ones the store holds.
//!
//! The one rule: whatever stops in between (a full disk, a crash, Hangar saving the same file),
//! text is at most there twice, never missing. So the new note is written first; only then is
//! text taken from an old one, each time against the version it was read with, and an old note
//! goes into the trash, never for good.
//!
//! "Undo" is kept here, not by a window: it first looks whether everything is as this module left
//! it and writes nothing otherwise, then brings the old text back before it removes the new note.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::{Editor, NoteKey, NotesService, ServiceError, MAX_BULK_NOTES};
use crate::fsio::lock;
use crate::links::{self, Candidate};
use crate::locked::steps::io_step;
use crate::naming::without_invisible;
use crate::notes::{content_version, validate_title, NoteFolder, NotesError, MAX_NOTE_BYTES};
use crate::{attachments, images, reminders};

/// How many operations "Undo" is kept for.
const KEPT: usize = 10;
/// A title made from a note's first line, at most this long.
const TITLE_CHARS: usize = 80;
/// The code for notes of another project whose images or files would point nowhere.
pub const LEAVES_FILES_CODE: &str = "leaves-files";
/// The code for more notes than one merge takes.
pub const TOO_MANY_CODE: &str = "too-many-notes";

/// What "Undo" needs, by a number the window gets.
#[derive(Debug, Default)]
pub(super) struct Receipts {
    next: u64,
    kept: Vec<(u64, Receipt)>,
}

#[derive(Debug, Clone)]
struct Written {
    folder: NoteFolder,
    id: String,
    /// The text before, as the file held it.
    before: String,
    /// The version this module left.
    after: String,
}

#[derive(Debug, Clone)]
struct Made {
    folder: NoteFolder,
    id: String,
    version: String,
}

#[derive(Debug, Clone)]
enum Receipt {
    Split {
        source: Written,
        made: Made,
    },
    Merge {
        made: Made,
        /// Folder, ID and the version that went into the trash.
        trashed: Vec<(NoteFolder, String, String)>,
        relinked: Vec<Written>,
    },
}

impl Receipts {
    /// Drops all of them: a note is locked. Its text may sit in several steps, also in one that does
    /// not name it, after a split whose new note was merged.
    pub(super) fn clear(&mut self) {
        self.kept.clear();
    }
}

/// A note made by a split.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Split {
    pub id: String,
    pub title: String,
    /// For "Undo".
    pub undo: u64,
}

/// A note made by a merge.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Merged {
    pub path: Option<std::path::PathBuf>,
    pub id: String,
    pub title: String,
    /// Sources that went into the trash.
    pub trashed: usize,
    /// Sources that stayed because they changed meanwhile or could not go: their text is twice.
    pub kept: usize,
    /// Notes whose links to a source could not be rewritten.
    pub skipped: usize,
    pub undo: u64,
}

/// A note to merge.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct MergeSource {
    pub folder: NoteFolder,
    pub id: String,
}

fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// A point between two writes, where a test stops or changes a file.
fn step(name: &'static str, id: &str) -> Result<(), ServiceError> {
    io_step(name, Path::new(id)).map_err(|source| {
        NotesError::Io {
            path: id.into(),
            source,
        }
        .into()
    })
}

/// `wanted` as a title that can stand in a link: no brackets or control characters, one blank
/// between words, at most [`TITLE_CHARS`]; `fallback` when nothing is left.
fn title_of(wanted: &str, fallback: &str) -> String {
    // As the store would title it: with invisible characters left in, a taken title looks free.
    let clean = |text: &str| {
        let plain: String = without_invisible(text)
            .chars()
            .map(|c| {
                if c.is_control() || c == '[' || c == ']' {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        let joined = plain.split_whitespace().collect::<Vec<_>>().join(" ");
        let cut: String = joined.chars().take(TITLE_CHARS).collect();
        validate_title(&cut).unwrap_or_default()
    };
    let title = clean(wanted);
    if title.is_empty() {
        clean(fallback)
    } else {
        title
    }
}

/// `title`, or with the smallest number that no title in `taken` (normalized) has.
fn free_title(title: String, taken: &HashSet<String>) -> String {
    if !taken.contains(&links::normalize(&title)) {
        return title;
    }
    (2..)
        .map(|n| format!("{title} {n}"))
        .find(|next| !taken.contains(&links::normalize(next)))
        .unwrap_or(title)
}

/// The text without blank lines before and after, ending in one line break.
fn trimmed_body(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(first) = lines.iter().position(|line| !line.trim().is_empty()) else {
        return String::new();
    };
    let last = lines
        .iter()
        .rposition(|line| !line.trim().is_empty())
        .unwrap_or(first);
    format!("{}\n", lines[first..=last].join("\n"))
}

/// The fence a text leaves open, so that it would swallow what comes after it.
fn open_fence(text: &str) -> Option<String> {
    let mut open: Option<(char, usize)> = None;
    for line in text.split('\n') {
        let trimmed = line.trim_start();
        let Some(mark) = trimmed.chars().next().filter(|c| *c == '`' || *c == '~') else {
            continue;
        };
        let length = trimmed.chars().take_while(|c| *c == mark).count();
        // Inline code, not the start of a block.
        let inline = open.is_none() && mark == '`' && trimmed[length..].contains('`');
        if length < 3 || inline {
            continue;
        }
        match open {
            None => open = Some((mark, length)),
            Some((held, at_least))
                if held == mark && length >= at_least && trimmed[length..].trim().is_empty() =>
            {
                open = None;
            }
            Some(_) => {}
        }
    }
    open.map(|(mark, length)| mark.to_string().repeat(length))
}

/// The words of a `# heading` line; `#tag` is none.
fn heading(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let rest = line.trim_start_matches('#');
    let marks = line.len() - rest.len();
    ((1..=6).contains(&marks) && rest.starts_with([' ', '\t']))
        .then(|| rest.trim().trim_end_matches('#').trim_end())
}

/// `body` without a first line that says `title`, and without the underline of such a heading.
fn without_title_line<'a>(body: &'a str, title: &str) -> &'a str {
    let Some((first, mut rest)) = body.split_once('\n') else {
        return body;
    };
    let atx = heading(first);
    if links::normalize(atx.unwrap_or(first.trim())) != links::normalize(title) {
        return body;
    }
    if atx.is_none() {
        if let Some((second, after)) = rest.split_once('\n') {
            let line = second.trim();
            let underline = |mark: char| !line.is_empty() && line.chars().all(|c| c == mark);
            if underline('=') || underline('-') {
                rest = after;
            }
        }
    }
    rest.trim_start_matches('\n')
}

/// One source's part of the merged note: its title as a heading, then its text. A first line that
/// says the title already is not repeated.
fn section(title: &str, text: &str) -> String {
    let body = trimmed_body(&lf(text));
    let rest = without_title_line(&body, title);
    let mut out = format!("## {title}\n");
    if !rest.is_empty() {
        out.push('\n');
        out.push_str(rest);
        if let Some(fence) = open_fence(rest) {
            out.push_str(&fence);
            out.push('\n');
        }
    }
    out
}

struct Source {
    folder: NoteFolder,
    key: NoteKey,
    title: String,
    text: String,
    version: String,
}

impl NotesService {
    fn keep(&self, receipt: Receipt) -> u64 {
        let mut receipts = lock(&self.receipts);
        receipts.next += 1;
        let number = receipts.next;
        receipts.kept.push((number, receipt));
        if receipts.kept.len() > KEPT {
            receipts.kept.remove(0);
        }
        number
    }

    /// Tasks that moved from `from` to `to` keep their "Later". Not doing so costs a second
    /// notification at most, so it is only logged.
    fn carry_tasks(&self, from: &[(&str, &str, &str)], to: &[(&str, &str, &str)]) {
        let Some(store) = self.reminded.get() else {
            return;
        };
        if let Err(error) = reminders::carry(store, from, to) {
            eprintln!("hangar-note: reminders did not follow the tasks: {error}");
        }
    }

    fn taken_titles(
        &self,
        folder: &NoteFolder,
        except: &HashSet<&str>,
    ) -> Result<HashSet<String>, ServiceError> {
        Ok(self
            .store
            .list_notes(folder)?
            .into_iter()
            .filter(|note| !except.contains(note.id.as_str()))
            .map(|note| links::normalize(&note.title))
            .collect())
    }

    /// A new note with its text in one step of the store: it is there whole or not at all.
    fn make(&self, folder: &NoteFolder, title: &str, text: &str) -> Result<Made, ServiceError> {
        let id = self
            .store
            .create_notes(folder, &[(title.to_owned(), text.to_owned())])?
            .pop()
            .ok_or(NotesError::UnknownNote)??;
        Ok(Made {
            folder: folder.clone(),
            id,
            version: content_version(text.as_bytes()),
        })
    }

    /// Takes a note this module made away again, only while it is as it was made.
    fn unmake(&self, made: &Made) -> bool {
        self.delete_unchanged(&made.folder, &made.id, &made.version)
            .unwrap_or_else(|error| {
                eprintln!("hangar-note: a new note stays: {}", error.code());
                false
            })
    }

    /// Moves `moved` out of the note `id` into a new note beside it and leaves a link there. The
    /// three parts must be the whole text of the note at `expected` (line ends aside), so what is
    /// taken out is exactly what the new note holds. `title`: from the first heading or line of
    /// `moved`; `fallback`: for a part without words.
    #[allow(clippy::too_many_arguments)]
    pub fn split_note(
        &self,
        folder: &NoteFolder,
        id: &str,
        expected: &str,
        before: &str,
        moved: &str,
        after: &str,
        title: &str,
        fallback: &str,
    ) -> Result<Split, ServiceError> {
        self.check_writable()?;
        let _restructuring = self.restructure_guard();
        let key = Self::key(folder, id)?;
        if self.meta.get(&key.scope, &key.id).open {
            return Err(ServiceError::OnDesktop);
        }
        let (text, version) = self.store.read_note_versioned(folder, &key.id)?;
        let body = trimmed_body(&lf(moved));
        if version != expected
            || body.is_empty()
            || lf(&text) != lf(&format!("{before}{moved}{after}"))
        {
            return Err(NotesError::Changed.into());
        }
        let title = free_title(
            title_of(title, fallback),
            &self.taken_titles(folder, &HashSet::new())?,
        );
        let left = lf(&format!("{before}[[{title}]]{after}"));
        if left.len() > MAX_NOTE_BYTES {
            return Err(NotesError::TooLarge {
                size: left.len(),
                max: MAX_NOTE_BYTES,
            }
            .into());
        }
        step("split-make", &key.id)?;
        let made = self.make(folder, &title, &body)?;
        let written = step("split-link", &key.id)
            .and_then(|()| self.write(Editor::Hub, folder, &key.id, &left, Some(&version)));
        let after_version = match written {
            Ok(version) => version,
            Err(error) => {
                // The new note goes again only while the old one still holds the text.
                let still = self.store.read_note_versioned(folder, &key.id);
                if still.is_ok_and(|(now, _)| lf(&now).contains(&lf(moved))) {
                    self.unmake(&made);
                }
                return Err(error);
            }
        };
        let color = self.meta.get(&key.scope, &key.id).color;
        if let Err(error) = self
            .meta
            .update(&key.scope, &made.id, |look| look.color = color)
        {
            eprintln!(
                "hangar-note: the new note keeps the default color: {}",
                error.code()
            );
        }
        for category in self.categories.of(&key.scope, &key.id) {
            if self
                .set_note_category(folder, &made.id, &category, true)
                .is_err()
            {
                eprintln!("hangar-note: the new note lost a category");
            }
        }
        self.carry_tasks(
            &[(&key.scope, &key.id, &text)],
            &[(&key.scope, &key.id, &left), (&key.scope, &made.id, &body)],
        );
        let id = made.id.clone();
        let undo = self.keep(Receipt::Split {
            source: Written {
                folder: folder.clone(),
                id: key.id,
                before: text,
                after: after_version,
            },
            made,
        });
        Ok(Split { id, title, undo })
    }

    /// Merges the notes `sources`, in this order, into one new note beside the first, each under
    /// its title; then the sources go into the trash and links to them name the new note.
    pub fn merge_notes(
        &self,
        sources: &[MergeSource],
        title: &str,
        fallback: &str,
    ) -> Result<Merged, ServiceError> {
        self.check_writable()?;
        if sources.len() > MAX_BULK_NOTES {
            return Err(ServiceError::Shared(TOO_MANY_CODE));
        }
        let _restructuring = self.restructure_guard();
        let mut read: Vec<Source> = Vec::with_capacity(sources.len());
        let mut seen = HashSet::new();
        for source in sources {
            let key = Self::key(&source.folder, &source.id)?;
            if !seen.insert(key.clone()) {
                continue;
            }
            if self.meta.get(&key.scope, &key.id).open {
                return Err(ServiceError::OnDesktop);
            }
            let (text, version) = self.store.read_note_versioned(&source.folder, &key.id)?;
            read.push(Source {
                folder: source.folder.clone(),
                title: self.store.title(&source.folder, &key.id)?,
                key,
                text,
                version,
            });
        }
        let Some(first) = read.first() else {
            return Err(NotesError::UnknownNote.into());
        };
        if read.len() < 2 {
            return Err(NotesError::UnknownNote.into());
        }
        let (folder, scope) = (first.folder.clone(), first.key.scope.clone());
        let first_id = first.key.id.clone();
        // Images and files lie in their project's own folder: linked from another, they are gone.
        if read.iter().any(|source| {
            source.key.scope != scope
                && (!images::named_in(&source.text).is_empty()
                    || !attachments::named_in(&source.text).is_empty())
        }) {
            return Err(ServiceError::Shared(LEAVES_FILES_CODE));
        }
        let candidates = self.link_candidates()?;
        let ids: HashSet<&str> = read
            .iter()
            .filter(|source| source.key.scope == scope)
            .map(|source| source.key.id.as_str())
            .collect();
        let title = free_title(
            title_of(title, fallback),
            &self.taken_titles(&folder, &ids)?,
        );
        // Whether a source's title, written in a scope, means that source: asked once each.
        let mut names: HashMap<(&str, usize), bool> = HashMap::new();
        let parts: Vec<String> = read
            .iter()
            .map(|source| {
                let mut text = section(&source.title, &source.text);
                // A link between the sources would name a note that is gone.
                if !text.contains("[[") {
                    return text;
                }
                for (index, other) in read.iter().enumerate() {
                    let named = *names
                        .entry((source.key.scope.as_str(), index))
                        .or_insert_with(|| {
                            links::resolve(&other.title, &source.key.scope, &candidates)
                                .is_some_and(|found| {
                                    found.scope == other.key.scope && found.id == other.key.id
                                })
                        });
                    if named {
                        if let Some(next) = links::relink(&text, &other.title, &title) {
                            text = next;
                        }
                    }
                }
                text
            })
            .collect();
        let merged = parts.join("\n");
        if merged.len() > MAX_NOTE_BYTES {
            return Err(NotesError::TooLarge {
                size: merged.len(),
                max: MAX_NOTE_BYTES,
            }
            .into());
        }
        step("merge-make", &first_id)?;
        let made = self.make(&folder, &title, &merged)?;
        self.dress(&made, &read);

        let mut trashed: Vec<&Source> = Vec::new();
        let mut failure: Option<ServiceError> = None;
        for source in &read {
            let gone = step("merge-trash", &source.key.id).and_then(|()| {
                self.delete_unchanged(&source.folder, &source.key.id, &source.version)
            });
            match gone {
                Ok(true) => trashed.push(source),
                Ok(false) => {}
                Err(error) => {
                    eprintln!("hangar-note: a merged note stays: {}", error.code());
                    failure = Some(error);
                }
            }
        }
        // Not one source went: the new note is only a copy, and nobody asked for that.
        if trashed.is_empty() {
            self.unmake(&made);
            return Err(failure.unwrap_or_else(|| NotesError::Changed.into()));
        }
        let kept = read.len() - trashed.len();
        let from: Vec<(&str, &str, &str)> = read
            .iter()
            .map(|source| {
                let text = source.text.as_str();
                (source.key.scope.as_str(), source.key.id.as_str(), text)
            })
            .collect();
        self.carry_tasks(&from, &[(&scope, &made.id, &merged)]);
        let (relinked, skipped) = self.follow_merge(&trashed, &read, &made, &title, &candidates);
        let trashed: Vec<(NoteFolder, String, String)> = trashed
            .iter()
            .map(|source| {
                let (folder, id) = (source.folder.clone(), source.key.id.clone());
                (folder, id, source.version.clone())
            })
            .collect();
        let (id, count) = (made.id.clone(), trashed.len());
        let undo = self.keep(Receipt::Merge {
            made,
            trashed,
            relinked,
        });
        Ok(Merged {
            path: folder.path,
            id,
            title,
            trashed: count,
            kept,
            skipped,
            undo,
        })
    }

    /// The color of the first source, a pin if one was pinned and every source's categories.
    fn dress(&self, made: &Made, sources: &[Source]) {
        let Ok(key) = Self::key(&made.folder, &made.id) else {
            return;
        };
        let report = |what: &str| eprintln!("hangar-note: the merged note lost its {what}");
        if let Some(first) = sources.first() {
            let color = self.meta.get(&first.key.scope, &first.key.id).color;
            if self
                .meta
                .update(&key.scope, &key.id, |look| look.color = color)
                .is_err()
            {
                report("color");
            }
        }
        let marks = self.marks.refresh();
        if sources
            .iter()
            .any(|source| marks.is_pinned(&source.key.scope, &source.key.id))
            && self.set_pinned(&made.folder, &made.id, true).is_err()
        {
            report("pin");
        }
        let categories: HashSet<String> = sources
            .iter()
            .flat_map(|source| self.categories.of(&source.key.scope, &source.key.id))
            .collect();
        for category in categories {
            if self
                .set_note_category(&made.folder, &made.id, &category, true)
                .is_err()
            {
                report("category");
            }
        }
    }

    /// Links in other notes that named a source that is gone name the merged note, each written
    /// only while its note is as read. Answers what was written and how many stayed.
    fn follow_merge(
        &self,
        trashed: &[&Source],
        sources: &[Source],
        made: &Made,
        title: &str,
        candidates: &[Candidate],
    ) -> (Vec<Written>, usize) {
        let own: HashSet<(&str, &str)> = sources
            .iter()
            .map(|source| (source.key.scope.as_str(), source.key.id.as_str()))
            .collect();
        let mut names: HashMap<(String, usize), bool> = HashMap::new();
        let mut changes: Vec<(NoteFolder, String, String, String, String, String)> = Vec::new();
        let scanned = self.store.scan_texts(None, |note, text, version| {
            if !text.contains("[[") || note.id == made.id {
                return true;
            }
            if own.contains(&(note.scope.as_str(), note.id.as_str())) {
                return true;
            }
            let mut next: Option<String> = None;
            for (index, source) in trashed.iter().enumerate() {
                let named = *names.entry((note.scope.clone(), index)).or_insert_with(|| {
                    links::resolve(&source.title, &note.scope, candidates).is_some_and(|found| {
                        found.scope == source.key.scope && found.id == source.key.id
                    })
                });
                if named {
                    if let Some(changed) =
                        links::relink(next.as_deref().unwrap_or(text), &source.title, title)
                    {
                        next = Some(changed);
                    }
                }
            }
            if let Some(next) = next {
                let folder = NoteFolder {
                    path: note.path.clone(),
                };
                let (id, scope) = (note.id.clone(), note.scope.clone());
                changes.push((folder, id, scope, text.to_owned(), next, version));
            }
            true
        });
        if let Err(error) = scanned {
            eprintln!("hangar-note: links not followed through a merge: {error}");
        }
        let mut written = Vec::new();
        let mut skipped = 0;
        for (folder, id, scope, before, next, version) in changes {
            let done = step("merge-relink", &id)
                .and_then(|()| self.write(Editor::Hub, &folder, &id, &next, Some(&version)));
            match done {
                Ok(after) => {
                    self.carry_tasks(&[(&scope, &id, &before)], &[(&scope, &id, &next)]);
                    written.push(Written {
                        folder,
                        id,
                        before,
                        after,
                    });
                }
                Err(error) => {
                    eprintln!("hangar-note: a link kept its old title: {}", error.code());
                    skipped += 1;
                }
            }
        }
        (written, skipped)
    }

    /// Whether the note is still at `version` and can be changed by the notes area.
    fn as_left(&self, folder: &NoteFolder, id: &str, version: &str) -> Result<(), ServiceError> {
        let key = Self::key(folder, id)?;
        if self.meta.get(&key.scope, &key.id).open {
            return Err(ServiceError::OnDesktop);
        }
        let (_, now) = self.store.read_note_versioned(folder, &key.id)?;
        if now != version {
            return Err(NotesError::Changed.into());
        }
        Ok(())
    }

    /// Takes a split or a merge back. Nothing is written when the notes are no longer as they were
    /// left (`changed`); a step that fails later leaves text twice, never missing, and "Undo" can
    /// be asked again. Answers how many notes with rewritten links kept the new link.
    pub fn undo_restructure(&self, number: u64) -> Result<usize, ServiceError> {
        self.check_writable()?;
        let _restructuring = self.restructure_guard();
        let receipt = lock(&self.receipts)
            .kept
            .iter()
            .find(|(kept, _)| *kept == number)
            .map(|(_, receipt)| receipt.clone())
            // Too old, or a note was locked since: no later try can work.
            .ok_or(NotesError::Changed)?;
        let skipped = match receipt {
            Receipt::Split { source, made } => {
                self.as_left(&made.folder, &made.id, &made.version)?;
                let (now, version) = self.store.read_note_versioned(&source.folder, &source.id)?;
                // A try that stopped after this write is taken up again.
                if now != source.before {
                    if version != source.after {
                        return Err(NotesError::Changed.into());
                    }
                    step("undo-source", &source.id)?;
                    self.write(
                        Editor::Hub,
                        &source.folder,
                        &source.id,
                        &source.before,
                        Some(&source.after),
                    )?;
                }
                let scope = Self::key(&source.folder, &source.id)?.scope;
                let new = self.store.read_note(&made.folder, &made.id)?;
                self.carry_tasks(
                    &[(&scope, &source.id, &now), (&scope, &made.id, &new)],
                    &[(&scope, &source.id, &source.before)],
                );
                step("undo-made", &made.id)?;
                if !self.unmake(&made) {
                    return Err(NotesError::Changed.into());
                }
                0
            }
            Receipt::Merge {
                made,
                trashed,
                relinked,
            } => {
                self.as_left(&made.folder, &made.id, &made.version)?;
                // Those that are back already first: nothing comes back beside a changed one.
                for (folder, id, version) in &trashed {
                    if self.store.title(folder, id).is_ok()
                        && self.store.read_note_versioned(folder, id)?.1 != *version
                    {
                        return Err(NotesError::Changed.into());
                    }
                }
                let mut back: Vec<(String, String, String)> = Vec::new();
                for (folder, id, version) in &trashed {
                    // Back already by a try that stopped, or by the person from the trash.
                    let restored = if self.store.title(folder, id).is_ok() {
                        id.clone()
                    } else {
                        step("undo-restore", id)?;
                        self.restore(folder, id)?
                    };
                    let (text, now) = self.store.read_note_versioned(folder, &restored)?;
                    // Another text than the one that went: the merged note has to stay.
                    if now != *version {
                        return Err(NotesError::Changed.into());
                    }
                    back.push((Self::key(folder, &restored)?.scope, restored, text));
                }
                let merged = self.store.read_note(&made.folder, &made.id)?;
                let scope = Self::key(&made.folder, &made.id)?.scope;
                let to: Vec<(&str, &str, &str)> = back
                    .iter()
                    .map(|(scope, id, text)| (scope.as_str(), id.as_str(), text.as_str()))
                    .collect();
                self.carry_tasks(&[(&scope, &made.id, &merged)], &to);
                let mut skipped = 0;
                for written in &relinked {
                    let now = self.store.read_note(&written.folder, &written.id);
                    if now.is_ok_and(|now| now == written.before) {
                        continue;
                    }
                    step("undo-relink", &written.id)?;
                    let linked = self.store.read_note(&written.folder, &written.id);
                    let back = self.write(
                        Editor::Hub,
                        &written.folder,
                        &written.id,
                        &written.before,
                        Some(&written.after),
                    );
                    match back {
                        Err(error) => {
                            eprintln!(
                                "hangar-note: a link keeps the merged title: {}",
                                error.code()
                            );
                            skipped += 1;
                        }
                        Ok(_) => {
                            let scope = Self::key(&written.folder, &written.id)?.scope;
                            if let Ok(linked) = linked {
                                self.carry_tasks(
                                    &[(&scope, &written.id, &linked)],
                                    &[(&scope, &written.id, &written.before)],
                                );
                            }
                        }
                    }
                }
                step("undo-made", &made.id)?;
                if !self.unmake(&made) {
                    return Err(NotesError::Changed.into());
                }
                skipped
            }
        };
        lock(&self.receipts)
            .kept
            .retain(|(kept, _)| *kept != number);
        Ok(skipped)
    }
}

#[cfg(test)]
#[path = "restructure_tests.rs"]
mod tests;
