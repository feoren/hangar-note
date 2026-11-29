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
//!   categories.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Serialize, Serializer};

use crate::categories::{Category, CategoryError, CategoryStore, DeletedCategory};
use crate::fsio::lock;
use crate::marks::{valid_day, MarkError, MarkStore};
use crate::meta::{MetaError, MetaStore, NoteColor, NoteLook};
use crate::notes::{
    check_id, excerpt, folder_key, validate_title, FolderInfo, NoteFolder, NotesError, NotesStore,
    SearchHit, GENERAL_KEY, MAX_NOTE_BYTES,
};
use crate::templates::{
    name_from_title, DeletedTemplate, DeletedTemplateRef, TemplateError, TemplateStore,
    TemplateView, MAX_TEMPLATE_BYTES,
};

/// Deleted templates kept for "Undo" in memory; older ones can no longer be undone.
const MAX_DELETED_TEMPLATES: usize = 20;

/// Bytes of each note the list carries for its excerpt and checklist progress.
pub const PREVIEW_BYTES: usize = 16 * 1024;
/// At most this many notes per `excerpts` answer.
pub const MAX_EXCERPTS: usize = 200;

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
    /// The note sits on the desktop: its sticky note is its only editor.
    #[error("The note sits on the desktop; its sticky note is its editor")]
    OnDesktop,
    /// A sticky note wrote after it was taken off the desktop.
    #[error("The note is no longer on the desktop")]
    NotOpen,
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
            Self::OnDesktop => ON_DESKTOP_CODE,
            Self::NotOpen => NOT_OPEN_CODE,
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
    /// The first [`PREVIEW_BYTES`] of the content.
    pub preview: String,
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

/// A note with everything an editor needs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedNote {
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
    pub on_top: bool,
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
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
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
    auto_titled: Mutex<HashSet<NoteKey>>,
    /// New notes nothing was ever written into (ADR 0012): deleted, they go without the trash.
    /// Never wider than [`Self::auto_titled`]; in memory, and found again by [`Self::readopt_blank`]
    /// after a restart.
    blank: Mutex<HashSet<NoteKey>>,
    /// Notes of the day made in this run (ADR 0015): one still empty when the app quits goes, as
    /// an empty new note does (ADR 0012, R1). Not auto titled: their title stays the date.
    new_today: Mutex<HashSet<NoteKey>>,
    /// Deleted templates with their unknown fields, for "Undo" (security review N1): a window
    /// names one by its ID and never hands a template back.
    deleted_templates: Mutex<Vec<DeletedTemplate>>,
    /// "One editor per note" made atomic (security review B2): writing a note's text and checking
    /// or changing whether it is on the desktop happen under this one lock, so no write of the
    /// notes area lands after its note went onto the desktop, and none of a sticky note after it
    /// left. One lock for all notes: an editor writes a note in milliseconds, and the windows
    /// write one at a time anyway.
    editors: Mutex<()>,
    /// Tests only: called between the notes area's editor check and its write, so a test can
    /// put the switch onto the desktop exactly there (B2).
    #[cfg(test)]
    after_hub_check: Option<TestHook>,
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
            auto_titled: Mutex::default(),
            blank: Mutex::default(),
            new_today: Mutex::default(),
            deleted_templates: Mutex::default(),
            editors: Mutex::default(),
            #[cfg(test)]
            after_hub_check: None,
        }
    }

    pub fn store(&self) -> &NotesStore {
        &self.store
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

    pub fn list_folders(&self) -> Result<Vec<FolderInfo>, ServiceError> {
        Ok(self.store.list_folders()?)
    }

    /// The scopes another program changed since the last call (`watch.rs`, ADR 0005).
    pub fn outside_changes(&self) -> std::collections::BTreeSet<String> {
        self.store.outside_changes()
    }

    pub fn list_notes(&self, folder: &NoteFolder) -> Result<Vec<NoteRow>, ServiceError> {
        let scope = folder_key(folder)?;
        let listed = self.store.list_with_previews(folder, PREVIEW_BYTES)?;
        self.prune_own_data(folder, &scope, &listed);
        Ok(listed
            .into_iter()
            .map(|(info, preview)| {
                let look = self.meta.get(&scope, &info.id);
                NoteRow {
                    categories: self.categories.of(&scope, &info.id),
                    pinned: self.marks.with(|marks| marks.is_pinned(&scope, &info.id)),
                    folder_key: scope.clone(),
                    path: folder.path.clone(),
                    id: info.id,
                    title: info.title,
                    updated_at: info.updated_at,
                    order: info.order,
                    color: look.color,
                    on_desktop: look.open,
                    preview,
                }
            })
            .collect())
    }

    /// Drops the memberships (ADR 0011) and marks (ADR 0015) of notes the scope no longer has, in
    /// its list or its trash. Only while the notes can be written and both indexes are usable;
    /// looked at closer only when an entry names a note the list does not show. A failure is
    /// logged, never the list's.
    fn prune_own_data(
        &self,
        folder: &NoteFolder,
        scope: &str,
        listed: &[(crate::notes::NoteInfo, String)],
    ) {
        if !self.store.writable() {
            return;
        }
        let shown: HashSet<&str> = listed.iter().map(|(info, _)| info.id.as_str()).collect();
        let categories = self.categories.has_others(scope, &shown);
        let marks = self.marks.with(|marks| marks.has_others(scope, &shown));
        if !categories && !marks {
            return;
        }
        let kept = match self.store.indexed_ids(folder) {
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

    pub fn search(&self, query: &str) -> Result<Vec<HitRow>, ServiceError> {
        Ok(self
            .store
            .search(query)?
            .into_iter()
            .map(|hit| {
                let look = self.meta.get(&hit.folder_key, &hit.id);
                HitRow {
                    categories: self.categories.of(&hit.folder_key, &hit.id),
                    pinned: self
                        .marks
                        .with(|marks| marks.is_pinned(&hit.folder_key, &hit.id)),
                    hit,
                    color: look.color,
                    on_desktop: look.open,
                }
            })
            .collect())
    }

    pub fn open_note(&self, folder: &NoteFolder, id: &str) -> Result<OpenedNote, ServiceError> {
        let key = Self::key(folder, id)?;
        let (text, version) = self.store.read_note_versioned(folder, &key.id)?;
        let title = self.store.title(folder, &key.id)?;
        let look = self.meta.get(&key.scope, &key.id);
        Ok(OpenedNote {
            auto_titled: lock(&self.auto_titled).contains(&key),
            folder_key: key.scope,
            path: folder.path.clone(),
            id: key.id,
            title,
            text,
            version,
            color: look.color,
            on_desktop: look.open,
            on_top: look.on_top,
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
        let _editors = lock(&self.editors);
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
        let version = self
            .store
            .write_note_checked(folder, &key.id, text, expected)?;
        if !text.is_empty() {
            lock(&self.blank).remove(&key);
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
        Ok(self.meta.update(&key.scope, &key.id, |look| {
            change(look);
            look.open = open;
        })?)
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

    /// A new title. `by_person`: the person chose it, so it no longer follows the first line.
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
            lock(&self.auto_titled).remove(&key);
            lock(&self.blank).remove(&key);
            lock(&self.new_today).remove(&key);
        }
        Ok(())
    }

    /// Into the trash; a new note nothing was ever written into is removed without it (ADR 0012:
    /// nothing to lose, and the trash stays free of empty notes). The sticky window, if any, is
    /// the caller's to close; its entry no longer counts as on the desktop.
    pub fn delete(&self, folder: &NoteFolder, id: &str) -> Result<(), ServiceError> {
        let key = Self::key(folder, id)?;
        let _editors = lock(&self.editors);
        self.delete_held(folder, &key)
    }

    /// [`Self::delete`] for a caller that holds the editor lock.
    fn delete_held(&self, folder: &NoteFolder, key: &NoteKey) -> Result<(), ServiceError> {
        let blank = lock(&self.blank).contains(key);
        if !(blank && self.store.discard_empty_note(folder, &key.id)?) {
            self.store.delete_note(folder, &key.id)?;
        }
        lock(&self.blank).remove(key);
        lock(&self.auto_titled).remove(key);
        lock(&self.new_today).remove(key);
        if self.meta.get(&key.scope, &key.id).open {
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
    /// does a note of the day made in this run and left empty (ADR 0015). Returns how many went;
    /// a note that cannot be deleted is logged and kept.
    pub fn remove_empty_new_notes(&self) -> usize {
        let mut keys: Vec<NoteKey> = lock(&self.auto_titled).iter().cloned().collect();
        keys.extend(lock(&self.new_today).iter().cloned());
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
        if self.meta.known(&key.scope, &key.id) {
            self.meta.rename(&key.scope, &key.id, &restored)?;
        }
        if restored != key.id && !self.categories.of(&key.scope, &key.id).is_empty() {
            self.categories.carry_over(&key.scope, &key.id, &restored)?;
        }
        if restored != key.id {
            self.marks.change(|marks| {
                marks.carry_over(&key.scope, &key.id, &restored);
                Ok::<_, MarkError>(())
            })?;
        }
        Ok(restored)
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
        lock(&self.new_today).insert(key);
        Ok(TodayCreated {
            note: self.open_note(&general, &id)?,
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
}
