//! Questions over all notes (ADR 0070): which notes and which of their passages go with a
//! question, chosen on this computer. Only the person's private notes are read: never a locked
//! one (they lie outside the scopes), never the trash, an archived one only on request, never a
//! shared or team note, and of a note never an image, an attached file or an address
//! ([`text::sendable`]). Sending is `note_chat`'s; nothing here leaves the computer.

mod rank;
#[cfg(test)]
mod tests;
mod text;

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

pub use rank::{Query, Stats};
pub use text::{fold, sendable, sendable_until};

use crate::notes::{NoteFolder, NotesError};
use crate::quick_search::project_name;
use crate::service::NotesService;

/// Notes of one question at most.
pub const MAX_SOURCES: usize = 8;
/// Characters of all passages of a question; with the earlier turns far below Hangar's limits
/// (4 MiB a start, 64 messages).
pub const MAX_CHARS: usize = 24_000;
/// For a model that may cut a long text without a word.
pub const MAX_CHARS_COMPACT: usize = 8_000;
/// Characters of one note at most.
const MAX_NOTE_CHARS: usize = 3_000;
/// The same for a model that may cut a long text, so that more notes fit.
const MAX_NOTE_CHARS_COMPACT: usize = 2_000;
/// A rest below this takes no further note.
const LEAST_ROOM: usize = 400;

/// A part of a note as it is sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Passage {
    /// The line of the note it starts at, from 0.
    pub line: usize,
    pub text: String,
}

/// One note chosen for a question.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    /// Its number in the question; it stays when other notes are left out.
    pub n: usize,
    pub folder_key: String,
    /// The project's folder, `None` for the private notes. For opening it; never sent.
    pub path: Option<PathBuf>,
    pub id: String,
    pub title: String,
    /// The last part of the project's folder, to tell notes apart; never sent.
    pub project: Option<String>,
    pub archived: bool,
    pub passages: Vec<Passage>,
    /// The note holds more than its passages.
    pub cut: bool,
    /// The words of the question found in it.
    pub matched: Vec<String>,
    /// The content the passages were taken from.
    #[serde(skip)]
    pub version: String,
    /// The title as stored.
    #[serde(skip)]
    pub stored_title: String,
}

/// What a question asks the notes for.
#[derive(Debug, Clone)]
pub struct Request {
    pub question: String,
    /// The question before, for a follow-up.
    pub earlier: String,
    pub include_archive: bool,
    /// Less text, for a model that may cut it unnoticed.
    pub compact: bool,
}

impl Request {
    pub fn new(question: &str, include_archive: bool) -> Self {
        Self {
            question: question.to_owned(),
            earlier: String::new(),
            include_archive,
            compact: false,
        }
    }
}

#[derive(Debug, Default)]
pub struct Gathered {
    pub sources: Vec<Source>,
    /// Matching notes that did not fit.
    pub more: usize,
    /// Not every note could be looked at (the limits of a search).
    pub partial: bool,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

struct Candidate {
    scope: String,
    path: Option<PathBuf>,
    id: String,
    title: String,
}

/// Looks through the private notes and cuts the passages of the best ones. `cancelled` stops a
/// look that a newer one replaced; it then answers nothing.
pub fn gather(
    service: &NotesService,
    request: &Request,
    cancelled: impl Fn() -> bool,
) -> Result<Gathered, NotesError> {
    let query = Query::new(&request.question, &request.earlier);
    if query.is_empty() {
        return Ok(Gathered::default());
    }
    let mut candidates = Vec::new();
    let mut stats = Vec::new();
    let mut total = 0;
    let complete = service
        .store()
        .scan_texts_until(None, &cancelled, |note, text, _| {
            let is_archived = service
                .marks()
                .with(|marks| marks.is_archived(&note.scope, &note.id));
            if is_archived && !request.include_archive {
                return true;
            }
            total += 1;
            // A long note is left in the middle of it when a newer look replaces this one.
            let Some(shown) = sendable_until(text, &cancelled) else {
                return false;
            };
            if let Some(found) = query.stats_until(&note.title, &shown, note.updated_at, &cancelled)
            {
                stats.push(found);
                candidates.push(Candidate {
                    scope: note.scope.clone(),
                    path: note.path.clone(),
                    id: note.id.clone(),
                    title: note.title.clone(),
                });
            }
            true
        })?;
    if cancelled() {
        return Ok(Gathered::default());
    }
    let ranked = query.rank(&stats, total, now());
    let found = ranked.len();
    let mut left = if request.compact {
        MAX_CHARS_COMPACT
    } else {
        MAX_CHARS
    };
    let per_note = if request.compact {
        MAX_NOTE_CHARS_COMPACT
    } else {
        MAX_NOTE_CHARS
    };
    let mut sources: Vec<Source> = Vec::new();
    for index in ranked {
        if sources.len() >= MAX_SOURCES || left < LEAST_ROOM {
            break;
        }
        let note = &candidates[index];
        let folder = NoteFolder {
            path: note.path.clone(),
        };
        // Read again: a note that changed meanwhile is taken as it is now.
        let Ok((text, version)) = service.store().read_note_versioned(&folder, &note.id) else {
            continue;
        };
        let shown = sendable(&text);
        let (passages, cut) =
            query.passages_until(&note.title, &shown, left.min(per_note), &cancelled);
        if cancelled() {
            return Ok(Gathered::default());
        }
        let title = sendable(&note.title);
        left = left.saturating_sub(passages.iter().map(|p| p.text.chars().count()).sum());
        sources.push(Source {
            n: sources.len() + 1,
            matched: query.matched(&title, &shown),
            project: note.path.as_deref().map(project_name),
            archived: service
                .marks()
                .with(|marks| marks.is_archived(&note.scope, &note.id)),
            folder_key: note.scope.clone(),
            path: note.path.clone(),
            id: note.id.clone(),
            stored_title: note.title.clone(),
            title,
            passages,
            cut,
            version,
        });
    }
    Ok(Gathered {
        more: found - sources.len(),
        sources,
        partial: !complete,
    })
}

/// Whether the note of `source` is still what its passages were taken from: there, not in the
/// trash or locked away, not archived unless asked for, with the same title and content.
pub fn unchanged(service: &NotesService, source: &Source, include_archive: bool) -> bool {
    let folder = NoteFolder {
        path: source.path.clone(),
    };
    let archived = service
        .marks()
        .with(|marks| marks.is_archived(&source.folder_key, &source.id));
    if archived && !include_archive {
        return false;
    }
    let same_text = service
        .store()
        .read_note_versioned(&folder, &source.id)
        .is_ok_and(|(_, version)| version == source.version);
    same_text
        && service
            .store()
            .title(&folder, &source.id)
            .is_ok_and(|title| title == source.stored_title)
}
