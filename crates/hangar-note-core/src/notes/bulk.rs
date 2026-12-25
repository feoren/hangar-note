//! Deleting and restoring several notes of one folder under one hold of its lock, with one write
//! of each index file (ADR 0055).
//!
//! Both write the index a note moves *into* before any file moves. A record or an entry without a
//! file is dropped by the next sync, so a crash in the middle leaves every note in exactly one of
//! the two places, with its ID, and whatever is keyed by it.

use std::collections::HashSet;
use std::time::SystemTime;

use serde_json::Map;

use super::{
    check_id, create_private_dir, drop_dead_records, entry_bytes, free_name, io_error, is_link,
    is_plain_dir, is_regular_file, lock, millis, move_to_free_name, new_id, pretty_len, scope_keys,
    surely_missing, trash_file_name, MetaRead, NoteEntry, NoteFolder, NotesError, NotesStore,
    TrashEntry, TrashIndex, TrashMetaRef, INDEX_SLACK, META_FILE, TRASH_DIR, TRASH_META_FILE,
};

impl NotesStore {
    /// [`NotesStore::delete_note`] for several notes of one folder, one answer per ID. An error of
    /// the whole call means that nothing moved.
    pub fn delete_notes(
        &self,
        folder: &NoteFolder,
        ids: &[String],
    ) -> Result<Vec<Result<(), NotesError>>, NotesError> {
        self.delete_notes_with(folder, ids, &mut || {})
    }

    /// [`NotesStore::delete_notes`] with a step run before each file moves, so a test can stop the
    /// call there as a crash would.
    pub(crate) fn delete_notes_with(
        &self,
        folder: &NoteFolder,
        ids: &[String],
        before_move: &mut dyn FnMut(),
    ) -> Result<Vec<Result<(), NotesError>>, NotesError> {
        self.check_writable()?;
        let _guard = lock(&self.guard);
        let mut opened = self.opened_for_change(folder)?;
        let trash = opened.dir.join(TRASH_DIR);
        if is_link(&trash) {
            return Err(NotesError::InvalidFolder(
                "the trash is a link, not a folder",
            ));
        }
        create_private_dir(&trash).map_err(io_error(&trash))?;
        let stamp = millis(SystemTime::now()).unwrap_or(0);
        let mut index = self.read_trash_locked(&trash);
        // The entries carry their IDs as checked, however the caller wrote them.
        let going: HashSet<String> = ids
            .iter()
            .filter_map(|id| opened.entry(id).ok().map(|entry| entry.id.clone()))
            .collect();
        drop_dead_records(&trash, &mut index, &going);
        let mut bytes = if index.broken {
            0
        } else {
            pretty_len(&TrashMetaRef::of(&index))
        };
        let mut results: Vec<Result<(), NotesError>> = Vec::with_capacity(ids.len());
        // Position in `ids`, the note's entry and the name it is to get in the trash.
        let mut planned: Vec<(usize, NoteEntry, String)> = Vec::new();
        let mut taken: HashSet<String> = HashSet::new();
        for (position, id) in ids.iter().enumerate() {
            let entry = match opened.entry(id) {
                Ok(entry) if !planned.iter().any(|(_, known, _)| known.id == entry.id) => {
                    entry.clone()
                }
                Ok(_) => {
                    results.push(Err(NotesError::UnknownNote));
                    continue;
                }
                Err(error) => {
                    results.push(Err(error));
                    continue;
                }
            };
            let mut name = free_name(&trash, &trash_file_name(stamp, &entry.file));
            while !taken.insert(name.to_lowercase()) {
                name = format!("{}-{name}", position + 1);
            }
            if !index.broken {
                let record = TrashEntry {
                    id: entry.id.clone(),
                    title: entry.title.clone(),
                    file: name.clone(),
                    deleted_at: Some(stamp),
                    extra: Map::new(),
                };
                let grown = bytes.saturating_add(entry_bytes(&record));
                if index.items.len() >= self.max_notes
                    || grown.saturating_add(INDEX_SLACK) > self.max_index_bytes
                {
                    results.push(Err(NotesError::IndexFull("the trash is full")));
                    continue;
                }
                bytes = grown;
                index.items.push(record);
            }
            results.push(Ok(()));
            planned.push((position, entry, name));
        }
        if planned.is_empty() {
            return Ok(results);
        }
        if !index.broken {
            self.save_trash(&trash, index.clone())?;
        }
        let mut gone: HashSet<String> = HashSet::new();
        let mut moved = Vec::new();
        let mut records_changed = false;
        for (position, entry, name) in planned {
            before_move();
            let from = opened.file(&entry);
            let mut first = Some(name.clone());
            let outcome = move_to_free_name(&from, &trash, || {
                first.take().unwrap_or_else(|| free_name(&trash, &name))
            });
            match outcome {
                Ok(file) => {
                    if file != name {
                        // Its own record is the last one with the ID, added above.
                        if let Some(record) =
                            index.items.iter_mut().rfind(|item| item.id == entry.id)
                        {
                            record.file = file;
                            records_changed = true;
                        }
                    }
                    gone.insert(entry.id);
                    moved.push(from);
                }
                Err(error) => {
                    if let Some(at) = index.items.iter().rposition(|item| item.id == entry.id) {
                        index.items.remove(at);
                    }
                    records_changed = true;
                    results[position] = Err(io_error(&from)(error));
                }
            }
        }
        if !gone.is_empty() {
            opened.meta.notes.retain(|note| !gone.contains(&note.id));
            // The files are in the trash: a list that cannot be written now drops them on the next
            // sync, so they count as deleted.
            if let Err(error) = opened.save() {
                eprintln!("hangar-note: list not saved after deleting: {error}");
            }
        }
        if records_changed && !index.broken {
            if let Err(error) = self.save_trash(&trash, index) {
                eprintln!("hangar-note: trash records not saved: {error}");
            }
        }
        let index_files = [opened.dir.join(META_FILE), trash.join(TRASH_META_FILE)];
        for path in moved.iter().chain(&index_files) {
            self.own(&[path]);
        }
        Ok(results)
    }

    /// Removes from every trash the records a delete cut off part way left behind: those without
    /// a file whose note is still listed, with its file. For the start of the app, so they are
    /// gone before Hangar deletes such a note and adds a second record of its ID. A record of a
    /// note that is not listed stays: its file may still be on its way from another computer.
    /// Reads two index files per scope with a trash, and looks at a file only for a match.
    pub fn drop_leftover_records(&self) {
        if !self.writable() {
            return;
        }
        let Ok(keys) = scope_keys(&self.root) else {
            return;
        };
        for key in keys {
            let dir = self.root.join(&key);
            let trash = dir.join(TRASH_DIR);
            if !is_plain_dir(&dir) || !is_plain_dir(&trash) {
                continue;
            }
            if Self::without_leftovers(&dir, &trash).is_none() {
                continue;
            }
            let _guard = lock(&self.guard);
            let tidied = self.lock_scope(&dir).and_then(|_held| {
                // Read again under the lock: the other app may have changed both meanwhile.
                match Self::without_leftovers(&dir, &trash) {
                    Some(index) => self.save_trash(&trash, index).map(|()| true),
                    None => Ok(false),
                }
            });
            match tidied {
                // Only what was written here is this app's own change.
                Ok(true) => self.own(&[&trash.join(TRASH_META_FILE)]),
                Ok(false) => {}
                Err(error) => eprintln!("hangar-note: trash not tidied: {error}"),
            }
        }
    }

    /// The scope's trash index without the leftover records, `None` when it holds none.
    fn without_leftovers(dir: &std::path::Path, trash: &std::path::Path) -> Option<TrashIndex> {
        let mut index = Self::read_trash(trash);
        if index.broken || index.items.is_empty() {
            return None;
        }
        let MetaRead::Read(meta) = Self::read_meta(dir) else {
            return None;
        };
        let listed: std::collections::HashMap<&str, &str> = meta
            .notes
            .iter()
            .map(|note| (note.id.as_str(), note.file.as_str()))
            .collect();
        let before = index.items.len();
        index.items.retain(|item| {
            !listed.get(item.id.as_str()).is_some_and(|file| {
                surely_missing(&trash.join(&item.file)) && is_regular_file(&dir.join(file))
            })
        });
        (index.items.len() < before).then_some(index)
    }

    /// [`NotesStore::restore_note`] for several notes of one folder, one answer per ID: the ID the
    /// note came back with. An error of the whole call means that nothing moved.
    pub fn restore_notes(
        &self,
        folder: &NoteFolder,
        ids: &[String],
    ) -> Result<Vec<Result<String, NotesError>>, NotesError> {
        self.restore_notes_with(folder, ids, &mut || {})
    }

    /// [`NotesStore::restore_notes`] with a step run before each file moves, as
    /// [`NotesStore::delete_notes_with`].
    fn restore_notes_with(
        &self,
        folder: &NoteFolder,
        ids: &[String],
        before_move: &mut dyn FnMut(),
    ) -> Result<Vec<Result<String, NotesError>>, NotesError> {
        self.check_writable()?;
        let _guard = lock(&self.guard);
        let mut opened = self.opened_for_change(folder)?;
        let trash = opened.dir.join(TRASH_DIR);
        if !is_plain_dir(&trash) {
            return Err(NotesError::UnknownNote);
        }
        let (mut index, _) = self.synced_trash(&opened.key, &trash, true)?;
        let mut bytes = pretty_len(&opened.meta);
        let mut results: Vec<Result<String, NotesError>> = Vec::with_capacity(ids.len());
        // Position in `ids`, the record taken out of the trash and the entry made for it.
        let mut planned: Vec<(usize, TrashEntry, NoteEntry)> = Vec::new();
        for (position, id) in ids.iter().enumerate() {
            let found = check_id(id).and_then(|id| {
                index
                    .items
                    .iter()
                    .position(|item| item.id == id)
                    .ok_or(NotesError::UnknownNote)
            });
            let at = match found.and_then(|at| opened.check_room().map(|()| at)) {
                Ok(at) => at,
                Err(error) => {
                    results.push(Err(error));
                    continue;
                }
            };
            let item = index.items[at].clone();
            let restored = if opened.meta.notes.iter().any(|note| note.id == item.id) {
                new_id()
            } else {
                item.id.clone()
            };
            let file = opened.free_file_name(&item.title, None);
            let entry = NoteEntry::new(restored, item.title.clone(), file, opened.next_order());
            let grown = bytes.saturating_add(entry_bytes(&entry));
            if grown.saturating_add(INDEX_SLACK) > self.max_index_bytes {
                results.push(Err(NotesError::IndexFull("too many notes")));
                continue;
            }
            bytes = grown;
            index.items.remove(at);
            opened.meta.notes.push(entry.clone());
            results.push(Ok(entry.id.clone()));
            planned.push((position, item, entry));
        }
        if planned.is_empty() {
            return Ok(results);
        }
        opened.save()?;
        let mut moved = Vec::new();
        let mut list_changed = false;
        for (position, item, entry) in planned {
            before_move();
            let from = trash.join(&item.file);
            let mut first = Some(entry.file.clone());
            let outcome = move_to_free_name(&from, &opened.dir, || {
                first
                    .take()
                    .unwrap_or_else(|| free_name(&opened.dir, &entry.file))
            });
            match outcome {
                Ok(file) => {
                    moved.push(opened.dir.join(&file));
                    moved.push(from);
                    if file != entry.file {
                        if let Some(note) = opened
                            .meta
                            .notes
                            .iter_mut()
                            .find(|note| note.id == entry.id)
                        {
                            note.file = file;
                            list_changed = true;
                        }
                    }
                }
                Err(error) => {
                    opened.meta.notes.retain(|note| note.id != entry.id);
                    list_changed = true;
                    results[position] = Err(io_error(&from)(error));
                    index.items.push(item);
                }
            }
        }
        if list_changed {
            if let Err(error) = opened.save() {
                eprintln!("hangar-note: list not saved after restoring: {error}");
            }
        }
        // An unreadable trash.json is left as it is; the restored files are simply gone from it.
        if !index.broken {
            if let Err(error) = self.save_trash(&trash, index) {
                eprintln!("hangar-note: trash records not saved: {error}");
            }
        }
        let index_files = [opened.dir.join(META_FILE), trash.join(TRASH_META_FILE)];
        for path in moved.iter().chain(&index_files) {
            self.own(&[path]);
        }
        Ok(results)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::path::Path;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use super::*;
    use crate::test_support::TempDir;

    fn store(dir: &TempDir) -> NotesStore {
        NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)))
    }

    fn general() -> NoteFolder {
        NoteFolder::general()
    }

    fn notes(store: &NotesStore, count: usize) -> Vec<String> {
        (0..count)
            .map(|n| {
                let id = store.create_note(&general(), &format!("Note {n}")).unwrap();
                store
                    .write_note(&general(), &id, &format!("marker {n}"))
                    .unwrap();
                id
            })
            .collect()
    }

    fn listed(store: &NotesStore) -> Vec<String> {
        let found = store.list_notes(&general()).unwrap();
        found.into_iter().map(|note| note.id).collect()
    }

    fn trashed(store: &NotesStore) -> Vec<String> {
        let found = store.list_trash(&general()).unwrap();
        found.into_iter().map(|note| note.id).collect()
    }

    fn markdown_files(dir: &Path) -> usize {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".md"))
            .count()
    }

    /// Every note is in exactly one place, under its own ID, with its file and no file over.
    fn assert_each_once(store: &NotesStore, ids: &[String]) {
        let (list, trash) = (listed(store), trashed(store));
        let mut all: Vec<&String> = list.iter().chain(&trash).collect();
        all.sort();
        let mut wanted: Vec<&String> = ids.iter().collect();
        wanted.sort();
        assert_eq!(all, wanted);
        let scope = store.folder_dir(&general()).unwrap();
        assert_eq!(markdown_files(&scope), list.len());
        assert_eq!(markdown_files(&scope.join(TRASH_DIR)), trash.len());
    }

    #[test]
    fn several_notes_go_to_the_trash_and_come_back_with_their_ids() {
        let dir = TempDir::new("bulk-both-ways");
        let store = store(&dir);
        let ids = notes(&store, 4);
        let some = ids[..3].to_vec();
        let results = store.delete_notes(&general(), &some).unwrap();
        assert!(results.iter().all(Result::is_ok));
        assert_eq!(listed(&store), ids[3..]);
        assert_each_once(&store, &ids);
        let back = store.restore_notes(&general(), &some).unwrap();
        let back: Vec<String> = back.into_iter().map(Result::unwrap).collect();
        assert_eq!(back, some);
        assert_eq!(trashed(&store), Vec::<String>::new());
        assert_eq!(store.read_note(&general(), &ids[1]).unwrap(), "marker 1");
        assert_each_once(&store, &ids);
    }

    #[test]
    fn an_unknown_or_repeated_note_keeps_its_own_answer() {
        let dir = TempDir::new("bulk-unknown");
        let store = store(&dir);
        let ids = notes(&store, 2);
        let unknown = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5".to_owned();
        let asked = [
            ids[0].clone(),
            unknown.clone(),
            "../x".to_owned(),
            ids[0].clone(),
        ];
        let results = store.delete_notes(&general(), &asked).unwrap();
        assert!(results[0].is_ok());
        assert!(matches!(results[1], Err(NotesError::UnknownNote)));
        assert!(matches!(results[2], Err(NotesError::InvalidId)));
        assert!(matches!(results[3], Err(NotesError::UnknownNote)));
        assert_each_once(&store, &ids);
        let results = store
            .restore_notes(&general(), &[unknown, ids[0].clone(), ids[0].clone()])
            .unwrap();
        assert!(matches!(results[0], Err(NotesError::UnknownNote)));
        assert!(results[1].is_ok());
        assert!(matches!(results[2], Err(NotesError::UnknownNote)));
        assert_each_once(&store, &ids);
    }

    #[test]
    fn a_full_trash_keeps_the_rest_of_the_notes_in_the_list() {
        let dir = TempDir::new("bulk-full");
        let mut store = store(&dir);
        let ids = notes(&store, 3);
        store.max_notes = 2;
        let results = store.delete_notes(&general(), &ids).unwrap();
        assert!(results[0].is_ok() && results[1].is_ok());
        assert!(matches!(results[2], Err(NotesError::IndexFull(_))));
        assert_eq!(listed(&store), ids[2..]);
        assert_each_once(&store, &ids);
    }

    /// A crash before the first, between two and after the last move: the next look finds every
    /// note once, and none under a new ID.
    #[test]
    fn a_call_cut_off_between_two_files_loses_and_doubles_nothing() {
        for stop_at in 0..3 {
            let dir = TempDir::new("bulk-crash");
            let store = store(&dir);
            let ids = notes(&store, 3);
            let mut calls = 0;
            let mut crash = move || {
                assert!(calls != stop_at, "crash");
                calls += 1;
            };
            let cut = catch_unwind(AssertUnwindSafe(|| {
                drop(store.delete_notes_with(&general(), &ids, &mut crash));
            }));
            assert!(cut.is_err());
            let after = self::store(&dir);
            assert_eq!(trashed(&after).len(), stop_at);
            assert_each_once(&after, &ids);

            assert!(after.delete_notes(&general(), &listed(&after)).is_ok());
            let mut calls = 0;
            let mut crash = move || {
                assert!(calls != stop_at, "crash");
                calls += 1;
            };
            let cut = catch_unwind(AssertUnwindSafe(|| {
                drop(after.restore_notes_with(&general(), &ids, &mut crash));
            }));
            assert!(cut.is_err());
            let after = self::store(&dir);
            assert_eq!(listed(&after).len(), stop_at);
            assert_each_once(&after, &ids);
        }
    }

    /// Cuts a delete of all `ids` off before its `stop_at`th move, as a crash would.
    fn cut_off_delete(store: &NotesStore, ids: &[String], stop_at: usize) {
        let mut calls = 0;
        let mut crash = move || {
            assert!(calls != stop_at, "crash");
            calls += 1;
        };
        let cut = catch_unwind(AssertUnwindSafe(|| {
            drop(store.delete_notes_with(&general(), ids, &mut crash));
        }));
        assert!(cut.is_err());
    }

    /// The records a cut-off delete left behind must not take the ID from the next delete of the
    /// same note: nothing reads the trash in between, which would tidy it up and hide this.
    #[test]
    fn deleting_again_right_after_a_crash_keeps_every_id() {
        for stop_at in 0..3 {
            for together in [true, false] {
                let dir = TempDir::new("bulk-crash-again");
                let store = store(&dir);
                let ids = notes(&store, 3);
                cut_off_delete(&store, &ids, stop_at);
                let after = self::store(&dir);
                let left = listed(&after);
                // As the window may name them: an ID counts in either case.
                let left: Vec<String> = left.iter().map(|id| id.to_uppercase()).collect();
                if together {
                    let results = after.delete_notes(&general(), &left).unwrap();
                    assert!(results.iter().all(Result::is_ok));
                } else {
                    for id in &left {
                        after.delete_note(&general(), id).unwrap();
                    }
                }
                assert_each_once(&after, &ids);
            }
        }
    }

    /// Another program may bring `trash.json` before the file: that note's record stays.
    #[test]
    fn a_delete_keeps_the_record_of_another_note_whose_file_is_not_there() {
        for together in [true, false] {
            let dir = TempDir::new("bulk-other-record");
            let store = store(&dir);
            let ids = notes(&store, 2);
            store.delete_note(&general(), &ids[0]).unwrap();
            let trash = store.folder_dir(&general()).unwrap().join(TRASH_DIR);
            let away = NotesStore::read_trash(&trash).items[0].file.clone();
            fs::remove_file(trash.join(away)).unwrap();
            if together {
                let results = store.delete_notes(&general(), &ids).unwrap();
                assert!(results[1].is_ok());
            } else {
                store.delete_note(&general(), &ids[1]).unwrap();
            }
            let kept: Vec<String> = NotesStore::read_trash(&trash)
                .items
                .into_iter()
                .map(|item| item.id)
                .collect();
            assert_eq!(kept, ids);
        }
    }

    #[test]
    fn the_start_leaves_the_trash_as_it_is_when_read_only_or_without_a_readable_list() {
        let dir = TempDir::new("bulk-leftovers-untouched");
        let store = store(&dir);
        let ids = notes(&store, 2);
        cut_off_delete(&store, &ids, 0);
        let scope = store.folder_dir(&general()).unwrap();
        let index = scope.join(TRASH_DIR).join(TRASH_META_FILE);
        let before = fs::read(&index).unwrap();
        NotesStore::new(store.root(), Arc::new(AtomicBool::new(false))).drop_leftover_records();
        assert_eq!(fs::read(&index).unwrap(), before);
        fs::write(scope.join(META_FILE), "not the list").unwrap();
        self::store(&dir).drop_leftover_records();
        assert_eq!(fs::read(&index).unwrap(), before);
    }

    fn records(store: &NotesStore) -> usize {
        let trash = store.folder_dir(&general()).unwrap().join(TRASH_DIR);
        NotesStore::read_trash(&trash).items.len()
    }

    #[test]
    fn the_start_removes_only_the_records_a_cut_off_delete_left_behind() {
        let dir = TempDir::new("bulk-leftovers");
        let store = store(&dir);
        let ids = notes(&store, 4);
        // Really deleted, and one whose file is not here (another computer's, still on its way).
        store.delete_notes(&general(), &ids[..2]).unwrap();
        let trash = store.folder_dir(&general()).unwrap().join(TRASH_DIR);
        let away = NotesStore::read_trash(&trash).items[1].file.clone();
        cut_off_delete(&store, &ids[2..], 0);
        fs::remove_file(trash.join(away)).unwrap();
        assert_eq!(records(&store), 4);
        let after = self::store(&dir);
        after.drop_leftover_records();
        assert_eq!(records(&after), 2);
        assert_eq!(listed(&after), ids[2..]);
    }

    /// Windows only: another program holding a file is what makes a single move fail.
    #[cfg(windows)]
    #[test]
    fn a_file_another_program_holds_stays_while_the_others_move() {
        use std::os::windows::fs::OpenOptionsExt as _;

        let dir = TempDir::new("bulk-held");
        let store = store(&dir);
        let ids = notes(&store, 3);
        let path = store.note_path(&general(), &ids[1]).unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let results = store.delete_notes(&general(), &ids).unwrap();
        drop(held);
        assert!(results[0].is_ok() && results[2].is_ok());
        assert!(matches!(results[1], Err(NotesError::Io { .. })));
        assert_eq!(listed(&store), ids[1..2]);
        assert_each_once(&store, &ids);
    }
}
