//! A note's way out of the plaintext and back (ADR 0053): what the move into the locked notes
//! (`locked/moves.rs`) does in a scope's folder. Here and nowhere else a note is deleted without
//! the trash, so everything is checked under the scope's lock right before it goes.

use std::io;
use std::path::Path;
use std::time::SystemTime;

use super::{
    check_id, content_version, folder_key, has_set_aside, io_error, is_link, is_plain_dir, lock,
    plain_markdown_name, present, shown_title, stable_id, sweep_temps_in, validate_title, Folder,
    Hold, NoteEntry, NoteFolder, NotesError, NotesStore, MAX_DIR_ENTRIES, MAX_NOTE_BYTES,
    META_FILE, TRASH_DIR, TRASH_META_FILE,
};
use crate::fsio::{
    self, is_atomic_temp_name, is_link_meta, read_capped, rename_no_replace, write_atomic_new,
    TEMP_NAME_PREFIX_BYTES,
};
use crate::locked::moves::is_hidden_name;
use crate::locked::steps::io_step;

const MAX_FOLLOWING_IDS: u32 = 32;

/// How the removal of a file ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gone {
    /// It is gone.
    Removed,
    /// It is not what it should be: it stays, in its place.
    Changed,
    /// Another program holds it: to be tried again.
    NotYet,
}

/// A note as it is before it is locked. `Debug` leaves everything out that names it.
pub(crate) struct PlainNote {
    pub scope: String,
    pub id: String,
    pub title: String,
    pub file: String,
    pub text: zeroize::Zeroizing<String>,
    pub version: String,
    pub updated: Option<u64>,
    /// Its record in the index, to put it back as it was.
    pub entry: NoteEntry,
}

impl std::fmt::Debug for PlainNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlainNote")
            .field("scope", &self.scope)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Which file a move is about.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PlainFile<'a> {
    pub scope: &'a str,
    pub id: &'a str,
    pub file: &'a str,
    pub version: &'a str,
    /// The record the note had in the index, while the move may still put it back.
    pub entry: Option<&'a NoteEntry>,
}

/// A deleted copy of the note in its scope's trash, told while its texts were still there.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct DeletedCopy {
    /// The file's name inside the trash.
    pub file: String,
    pub version: String,
}

/// Its bytes are only for this run; the journal holds the copy without them.
pub(crate) type CopyWithText = (DeletedCopy, zeroize::Zeroizing<Vec<u8>>);

/// What a clean up left in the scope. Named, never deleted on a guess.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ScopeRest {
    /// Temporary files that may hold the text and are too young to tell: look again later.
    pub young_temps: usize,
    /// Deleted notes with the same id or file name that are not known to be this one.
    pub unclear_trash: usize,
    /// Index files set aside as unreadable, which hold titles.
    pub set_aside: usize,
}

/// A note about to be written back into a scope.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NewPlain<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub file: &'a str,
    pub text: &'a str,
}

/// The name a deleted file had in the list, before the trash put the time in front of it.
fn name_before(file: &str) -> &str {
    match file.split_once('-') {
        Some((time, name)) if time.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => file,
    }
}

/// Whether `id` may be the one [`stable_id`] gives a file called `file`, also as one of the first
/// that follow it when it was taken ([`super::free_stable_id`]).
fn may_come_from(scope: &str, id: &str, file: &str) -> bool {
    stable_id(scope, file) == id
        || (1..=MAX_FOLLOWING_IDS).any(|n| stable_id(scope, &format!("{file}\n{n}")) == id)
}

/// Whether a deleted note has the id or the file name of `note`.
fn is_like(item: &super::TrashEntry, note: PlainFile<'_>) -> bool {
    item.id == note.id || name_before(&item.file).eq_ignore_ascii_case(note.file)
}

/// The names in `dir`; none when it is not there.
fn names_in(dir: &Path) -> Result<Vec<String>, NotesError> {
    match std::fs::read_dir(dir) {
        Ok(entries) => Ok(entries
            .take(MAX_DIR_ENTRIES)
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(io_error(dir)(error)),
    }
}

fn stopped(path: &Path) -> impl FnOnce(io::Error) -> NotesError + '_ {
    io_error(path)
}

/// Whether the file is there with exactly `version`.
fn holds(path: &Path, version: &str) -> Result<bool, NotesError> {
    let bytes = read_capped(path, MAX_NOTE_BYTES).map_err(io_error(path))?;
    Ok(bytes.is_some_and(|bytes| content_version(&bytes) == version))
}

/// Whether the temporary file `temp` came from a write to `file`, whose name it may carry cut.
fn is_temp_of(temp: &str, file: &str) -> bool {
    let mut end = file.len().min(TEMP_NAME_PREFIX_BYTES);
    while !file.is_char_boundary(end) {
        end -= 1;
    }
    is_atomic_temp_name(temp)
        && temp
            .strip_prefix('.')
            .and_then(|rest| rest.strip_prefix(&file[..end]))
            .is_some_and(|rest| rest.starts_with('.'))
}

/// The plain temporary files of atomic writes in `dir`.
fn temps(dir: &Path) -> Result<Vec<String>, NotesError> {
    Ok(std::fs::read_dir(dir)
        .map_err(io_error(dir))?
        .take(MAX_DIR_ENTRIES)
        .flatten()
        .filter(|entry| {
            entry
                .metadata()
                .is_ok_and(|meta| meta.is_file() && !is_link_meta(&meta))
        })
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| is_atomic_temp_name(name))
        .collect())
}

/// Deletes the file if it holds the text with this hash; `step` lies between the two.
fn delete_if(path: &Path, version: &str, step: &'static str) -> io::Result<bool> {
    fsio::delete_checked(path, MAX_NOTE_BYTES, |bytes| {
        if content_version(bytes) != version {
            return Ok(false);
        }
        io_step(step, path).map(|()| true)
    })
}

fn remove(path: &Path) -> Result<(), NotesError> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(io_error(path)(error)),
        _ => Ok(()),
    }
}

impl NoteEntry {
    /// Whether this is a usable record of the note `id` with the file `file`.
    pub(crate) fn is_of(&self, id: &str, file: &str) -> bool {
        self.id == id
            && self.file == file
            && validate_title(&self.title).is_ok_and(|title| title == self.title)
    }
}

impl NotesStore {
    /// The scope under its lock, for a change of its index; `None` when its folder is gone. Whoever
    /// calls this holds `guard`.
    fn away_scope(
        &self,
        scope: &str,
        folder: Option<&NoteFolder>,
    ) -> Result<Option<Folder>, NotesError> {
        self.check_writable()?;
        let dir = self.root.join(scope);
        if is_link(&dir) {
            return Err(NotesError::InvalidFolder("a link, not a folder"));
        }
        match folder {
            Some(folder) => self.open(folder, false, Hold::ForIndex),
            None if !present(&dir) => Ok(None),
            None => Err(super::broken_index(&dir.join(META_FILE))),
        }
    }

    /// Everything of a note that goes into the locked one, read in one look.
    pub(crate) fn read_for_locking(
        &self,
        folder: &NoteFolder,
        id: &str,
    ) -> Result<PlainNote, NotesError> {
        let scope = folder_key(folder)?;
        let _guard = lock(&self.guard);
        let opened = self
            .away_scope(&scope, Some(folder))?
            .ok_or(NotesError::UnknownNote)?;
        let entry = opened.entry(id)?;
        let path = opened.file(entry);
        let bytes = read_capped(&path, MAX_NOTE_BYTES)
            .map_err(io_error(&path))?
            .ok_or(NotesError::IndexFull("the note is too large"))?;
        let version = content_version(&bytes);
        let text = String::from_utf8(bytes).map_err(|_| NotesError::NotText)?;
        Ok(PlainNote {
            scope,
            id: entry.id.clone(),
            title: entry.title.clone(),
            file: entry.file.clone(),
            text: zeroize::Zeroizing::new(text),
            version,
            updated: super::modified(&path),
            entry: entry.clone(),
        })
    }

    /// Whether the note is still the one read: the same file with the same bytes.
    pub(crate) fn is_unchanged(&self, note: PlainFile<'_>) -> Result<bool, NotesError> {
        let folder = self.folder_for_key(note.scope);
        let _guard = lock(&self.guard);
        let Some(opened) = self.away_scope(note.scope, folder.as_ref())? else {
            return Ok(false);
        };
        match opened.entry(note.id) {
            Ok(entry) if entry.file == note.file => holds(&opened.file(entry), note.version),
            _ => Ok(false),
        }
    }

    /// Deletes the note's file for good, without the trash; its sealed copy is confirmed by the
    /// caller. The file gets the name `hidden` first and its bytes are checked there: what another
    /// program wrote without the lock goes back into the list instead of being lost. The index
    /// changes last, so a crash never leaves a file that comes back as a new note. Can be run
    /// again after a crash.
    pub(crate) fn remove_plain(
        &self,
        note: PlainFile<'_>,
        hidden: &str,
    ) -> Result<Gone, NotesError> {
        let folder = self.folder_for_key(note.scope);
        let _guard = lock(&self.guard);
        let Some(mut opened) = self.away_scope(note.scope, folder.as_ref())? else {
            return Ok(Gone::Removed);
        };
        let path = opened.dir.join(note.file);
        let aside = opened.dir.join(hidden);
        if !present(&aside) {
            match opened.entry(note.id) {
                // A new name is a new title, which the sealed copy does not have.
                Ok(entry) if entry.file != note.file => return Ok(Gone::Changed),
                Ok(_) => {}
                // The entry went with the file: an earlier run got this far.
                Err(_) if !present(&path) => return Ok(Gone::Removed),
                // The file stands there under another id: not the note that was sealed.
                Err(_) => return Ok(Gone::Changed),
            }
            io_step("plain-hide", &path).map_err(stopped(&path))?;
            if rename_no_replace(&path, &aside).is_err() {
                return Ok(Gone::NotYet);
            }
        }
        io_step("plain-check", &aside).map_err(stopped(&aside))?;
        match delete_if(&aside, note.version, "plain-delete") {
            Ok(true) => {}
            Ok(false) => {
                self.unhide(&mut opened, note, hidden)?;
                return Ok(Gone::Changed);
            }
            Err(_) => return Ok(Gone::NotYet),
        }
        io_step("plain-index", &path).map_err(stopped(&path))?;
        if !present(&path) {
            opened.meta.notes.retain(|entry| entry.id != note.id);
            opened.save()?;
        }
        self.own(&[&path, &opened.dir.join(META_FILE)]);
        Ok(Gone::Removed)
    }

    /// Puts a file back that [`Self::remove_plain`] gave its hidden name and did not delete: the
    /// sealed copy cannot be relied on after all. Returns whether it did. Without one, a file that
    /// went back right before a crash gets its record again: a look at the folder has taken it for
    /// a new one since.
    pub(crate) fn put_plain_back(
        &self,
        note: PlainFile<'_>,
        hidden: &str,
    ) -> Result<bool, NotesError> {
        let folder = self.folder_for_key(note.scope);
        let _guard = lock(&self.guard);
        let Some(mut opened) = self.away_scope(note.scope, folder.as_ref())? else {
            return Ok(false);
        };
        if present(&opened.dir.join(hidden)) {
            self.unhide(&mut opened, note, hidden)?;
            return Ok(true);
        }
        let path = opened.dir.join(note.file);
        let adopted = opened.entry(note.id).is_err()
            && opened.meta.notes.iter().any(|entry| {
                entry.file == note.file && may_come_from(note.scope, &entry.id, note.file)
            })
            && matches!(holds(&path, note.version), Ok(true));
        if adopted {
            opened.meta.notes.retain(|entry| entry.file != note.file);
            let entry = Self::record_of(&opened, note);
            opened.meta.notes.push(entry);
            self.save_put_back(&opened, note.file)?;
        }
        Ok(adopted)
    }

    /// The note's record in the index, or the one it had, or one made from the file's name.
    fn record_of(opened: &Folder, note: PlainFile<'_>) -> NoteEntry {
        opened.entry(note.id).ok().or(note.entry).map_or_else(
            || {
                NoteEntry::new(
                    note.id.to_owned(),
                    shown_title("", note.file),
                    note.file.to_owned(),
                    opened.next_order(),
                )
            },
            Clone::clone,
        )
    }

    fn save_put_back(&self, opened: &Folder, file: &str) -> Result<(), NotesError> {
        let path = opened.dir.join(file);
        io_step("plain-back-index", &path).map_err(stopped(&path))?;
        opened.save()?;
        self.own(&[&path, &opened.dir.join(META_FILE)]);
        Ok(())
    }

    /// The hidden file back into the list, under its id; under a free name if its own is taken.
    fn unhide(
        &self,
        opened: &mut Folder,
        note: PlainFile<'_>,
        hidden: &str,
    ) -> Result<(), NotesError> {
        let aside = opened.dir.join(hidden);
        let mut entry = Self::record_of(opened, note);
        note.file.clone_into(&mut entry.file);
        loop {
            io_step("plain-back", &aside).map_err(stopped(&aside))?;
            match rename_no_replace(&aside, &opened.dir.join(&entry.file)) {
                Ok(()) => break,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    entry.file = opened.free_file_name(&entry.title, None);
                }
                Err(error) => return Err(io_error(&aside)(error)),
            }
        }
        let file = entry.file.clone();
        match opened.meta.notes.iter_mut().find(|n| n.id == note.id) {
            Some(there) => *there = entry,
            None => opened.meta.notes.push(entry),
        }
        self.save_put_back(opened, &file)
    }

    /// The note's copies in the trash with their texts: those with a text the note has or had
    /// (`versions`, their content versions). The id alone never tells: that of a file found in the
    /// folder comes from its name, so another note that had the name before is in the trash under
    /// the same one, and the two share their earlier versions. With such an id only the text the
    /// note has now counts. Any other copy is counted by [`Self::clean_scope`] and stays.
    pub(crate) fn deleted_copies(
        &self,
        note: &PlainNote,
        versions: &[String],
    ) -> Result<Vec<CopyWithText>, NotesError> {
        let trash = self.root.join(&note.scope).join(TRASH_DIR);
        let _guard = lock(&self.guard);
        if !is_plain_dir(&trash) {
            return Ok(Vec::new());
        }
        let items = Self::read_trash(&trash).items;
        Ok(items
            .iter()
            .filter(|item| item.id == note.id)
            .filter_map(|item| {
                let bytes = read_capped(&trash.join(&item.file), MAX_NOTE_BYTES).ok()??;
                let copy = DeletedCopy {
                    file: item.file.clone(),
                    version: content_version(&bytes),
                };
                Some((copy, zeroize::Zeroizing::new(bytes)))
            })
            .filter(|(copy, _)| {
                copy.version == note.version
                    || (versions.contains(&copy.version)
                        && !may_come_from(&note.scope, &note.id, &note.file)
                        && !may_come_from(&note.scope, &note.id, name_before(&copy.file)))
            })
            .collect())
    }

    /// Removes what is left of the note in its scope: its `deleted` copies in the trash with
    /// their records (no other file there, whatever its id), and the temporary files of writes to
    /// it. No write runs while the lock is held, so a temporary file is a leftover whatever its
    /// age; one that names another file may hold an earlier title of the note and is waited for
    /// until the sweep's limit has passed.
    pub(crate) fn clean_scope(
        &self,
        note: PlainFile<'_>,
        deleted: &[DeletedCopy],
        now: SystemTime,
    ) -> Result<ScopeRest, NotesError> {
        let folder = self.folder_for_key(note.scope);
        let _guard = lock(&self.guard);
        let Some(opened) = self.away_scope(note.scope, folder.as_ref())? else {
            return Ok(ScopeRest::default());
        };
        let dir = &opened.dir;
        let trash = dir.join(TRASH_DIR);
        let mut rest = ScopeRest {
            set_aside: usize::from(has_set_aside(dir, META_FILE)),
            ..ScopeRest::default()
        };
        let mut folders = vec![dir.clone()];
        let mut names = vec![note.file.to_owned()];
        if is_plain_dir(&trash) {
            folders.push(trash.clone());
            rest.set_aside += usize::from(has_set_aside(&trash, TRASH_META_FILE));
            for copy in deleted {
                let path = trash.join(&copy.file);
                match delete_if(&path, &copy.version, "trash-file") {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => {
                        return Err(io_error(&path)(error))
                    }
                    _ => {}
                }
                names.push(copy.file.clone());
            }
            // Drops the records of the files that are gone.
            let (index, changed) = self.synced_trash(&opened.key, &trash, true)?;
            rest.unclear_trash = index
                .items
                .iter()
                .filter(|item| is_like(item, note))
                .count();
            if index.broken {
                // Its records name titles, and nobody can tell which are the note's.
                rest.set_aside += 1;
            } else if changed {
                io_step("trash-index", &trash).map_err(stopped(&trash))?;
                self.save_trash(&trash, index)?;
                self.own(&[&trash.join(TRASH_META_FILE)]);
            }
        }
        for folder in &folders {
            for temp in temps(folder)? {
                if names.iter().any(|name| is_temp_of(&temp, name)) {
                    let path = folder.join(&temp);
                    io_step("temp-file", &path).map_err(stopped(&path))?;
                    remove(&path)?;
                }
            }
            sweep_temps_in(folder, now);
            rest.young_temps += temps(folder)?.len();
        }
        Ok(rest)
    }

    /// How many deleted copies ([`Self::clean_scope`]'s, and those it would leave) and temporary
    /// files with the note's text or title lie in its scope.
    pub(crate) fn left_in_scope(
        &self,
        note: PlainFile<'_>,
        deleted: &[DeletedCopy],
    ) -> Result<(usize, usize), NotesError> {
        let folder = self.folder_for_key(note.scope);
        let _guard = lock(&self.guard);
        let Some(opened) = self.away_scope(note.scope, folder.as_ref())? else {
            return Ok((0, 0));
        };
        let trash = opened.dir.join(TRASH_DIR);
        let mut names = vec![note.file];
        names.extend(deleted.iter().map(|copy| copy.file.as_str()));
        let of_note = |dir: &Path| -> Result<usize, NotesError> {
            Ok(temps(dir)?
                .iter()
                .filter(|temp| names.iter().any(|name| is_temp_of(temp, name)))
                .count())
        };
        let mut left = (0, of_note(&opened.dir)?);
        if is_plain_dir(&trash) {
            left.1 += of_note(&trash)?;
            let (index, _) = self.synced_trash(&opened.key, &trash, false)?;
            left.0 = index
                .items
                .iter()
                .filter(|item| names.contains(&item.file.as_str()) || is_like(item, note))
                .count();
        }
        Ok(left)
    }

    // ----- Files nobody knows ------------------------------------------------------------------

    /// The hidden files of moves in every scope: scope and name.
    pub(crate) fn hidden_files(&self) -> Result<Vec<(String, String)>, NotesError> {
        let mut found = Vec::new();
        for scope in names_in(&self.root)? {
            let dir = self.root.join(&scope);
            if !super::is_folder_key(&scope) || !is_plain_dir(&dir) {
                continue;
            }
            let files = names_in(&dir)?.into_iter();
            found.extend(
                files
                    .filter(|name| is_hidden_name(name) && fsio::is_regular_file(&dir.join(name)))
                    .map(|name| (scope.clone(), name)),
            );
        }
        Ok(found)
    }

    /// Puts a hidden file nobody knows the name of any more into the list, as a new note with
    /// `title`. Returns its id.
    pub(crate) fn adopt_hidden(
        &self,
        scope: &str,
        hidden: &str,
        title: &str,
    ) -> Result<String, NotesError> {
        let folder = self.folder_for_key(scope);
        let title = validate_title(title)?;
        let _guard = lock(&self.guard);
        let mut opened = self
            .away_scope(scope, folder.as_ref())?
            .ok_or(NotesError::UnknownNote)?;
        opened.check_room()?;
        let aside = opened.dir.join(hidden);
        let file =
            super::move_to_free_name(&aside, &opened.dir, || opened.free_file_name(&title, None))
                .map_err(io_error(&aside))?;
        let entry = NoteEntry::new(super::new_id(), title, file.clone(), opened.next_order());
        let id = entry.id.clone();
        opened.meta.notes.push(entry);
        self.save_put_back(&opened, &file)?;
        Ok(id)
    }

    // ----- Back --------------------------------------------------------------------------------

    /// A free file name for a note that comes back.
    pub(crate) fn free_name_for(
        &self,
        folder: &NoteFolder,
        title: &str,
    ) -> Result<String, NotesError> {
        let scope = folder_key(folder)?;
        self.check_writable()?;
        let _guard = lock(&self.guard);
        // General is made when it is missing, as for a new note.
        match self.open(folder, true, Hold::ForIndex)? {
            Some(opened) => {
                opened.check_room()?;
                Ok(opened.free_file_name(title, None))
            }
            None => Err(super::broken_index(&self.root.join(scope).join(META_FILE))),
        }
    }

    /// Writes a note back into the scope under its own id, or a new one if a note or a deleted note
    /// has that, and returns the id. `None` if something stands under the file's name by now: pick
    /// another one. Running it again after a crash finds the file it wrote.
    pub(crate) fn write_back(
        &self,
        scope: &str,
        note: NewPlain<'_>,
    ) -> Result<Option<String>, NotesError> {
        let folder = self.folder_for_key(scope);
        let title = validate_title(note.title)?;
        let version = content_version(note.text.as_bytes());
        if !plain_markdown_name(note.file) {
            return Err(NotesError::InvalidFolder("not a note's file name"));
        }
        let _guard = lock(&self.guard);
        let mut opened = self
            .away_scope(scope, folder.as_ref())?
            .ok_or(NotesError::UnknownNote)?;
        let path = opened.dir.join(note.file);
        if present(&path) {
            if !matches!(holds(&path, &version), Ok(true)) {
                return Ok(None);
            }
        } else {
            opened.check_room()?;
            io_step("back-write", &path).map_err(stopped(&path))?;
            match write_atomic_new(&path, note.text.as_bytes()) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(None),
                Err(error) => return Err(io_error(&path)(error)),
            }
            fsio::sync_dir(&opened.dir).map_err(io_error(&opened.dir))?;
        }
        let trash = opened.dir.join(TRASH_DIR);
        let deleted = is_plain_dir(&trash)
            && Self::read_trash(&trash)
                .items
                .iter()
                .any(|item| item.id == note.id);
        let mut id = check_id(note.id)?;
        if let Some(entry) = opened.meta.notes.iter().find(|n| n.file == note.file) {
            // Taken into the index by a look at the folder after a crash, or written before.
            if entry.id == id {
                return Ok(Some(id));
            }
        }
        opened.meta.notes.retain(|n| n.file != note.file);
        if deleted || opened.meta.notes.iter().any(|n| n.id == id) {
            id = super::new_id();
        }
        let order = opened.next_order();
        opened.meta.notes.push(NoteEntry::new(
            id.clone(),
            title,
            note.file.to_owned(),
            order,
        ));
        io_step("back-index", &path).map_err(stopped(&path))?;
        opened.save()?;
        self.own(&[&path, &opened.dir.join(META_FILE)]);
        Ok(Some(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_from_a_file_name_is_told_also_when_the_first_was_taken() {
        let first = stable_id("general", "Ideas.md");
        let taken = std::iter::once(first.clone()).collect();
        let second = super::super::free_stable_id("general", "Ideas.md", &taken);
        assert_ne!(first, second);
        for id in [&first, &second] {
            assert!(may_come_from("general", id, "ideas.md"));
            assert!(!may_come_from("general", id, "Other.md"));
        }
        assert_eq!(
            name_before("1700000000000-Ideas - old.md"),
            "Ideas - old.md"
        );
        assert_eq!(name_before("Ideas-old.md"), "Ideas-old.md");
    }
}
