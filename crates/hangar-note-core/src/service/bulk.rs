//! One action on many notes (ADR 0055): each index file is read and written once per call instead
//! of once per note, and each scope's lock is held once.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;

use super::{NoteKey, NotesService, ServiceError};
use crate::fsio::lock;
use crate::marks::MarkError;
use crate::meta::NoteColor;
use crate::notes::{NoteFolder, NotesError, INVALID_CODE};

/// The most notes one call takes. The notes area sends fewer at a time, so it can show how far it
/// is and the other writers of the folder get their turn in between.
pub const MAX_BULK_NOTES: usize = 100;

/// One note of an action on many.
#[derive(Debug, Clone, Deserialize)]
pub struct NoteTarget {
    pub folder: NoteFolder,
    pub id: String,
    /// The color this note gets, for [`BulkChange::Color`]: "Undo" gives each its own back.
    #[serde(default)]
    pub color: Option<NoteColor>,
}

/// What happens to the notes.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BulkChange {
    Color,
    Pin { pinned: bool },
    Category { category: String, member: bool },
    Archive { archived: bool },
    Delete,
    Restore,
}

/// How the app changes one note of an action on many.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// With the others, in [`NotesService::change_many`].
    Together,
    /// Deleted on its own, as the single note is: its view saves and closes, or keeps it.
    DeleteAlone,
    /// Taken off the desktop first, then archived with the others.
    CloseFirst,
}

/// The way for a note that is marked as on the desktop (`open`) or has a sticky window
/// (`window`). Only a delete and an archive end a note's editor.
pub fn way(change: &BulkChange, open: bool, window: bool) -> Way {
    match change {
        BulkChange::Delete if open || window => Way::DeleteAlone,
        BulkChange::Archive { archived: true } if open => Way::CloseFirst,
        _ => Way::Together,
    }
}

/// Puts the codes of the notes changed together (`answers`, in the order of `together`, their
/// places in the call) among the codes of the others, which keep theirs.
pub fn merge_codes(
    codes: &mut [Option<&'static str>],
    together: &[usize],
    answers: impl IntoIterator<Item = Option<&'static str>>,
) {
    for (&at, answer) in together.iter().zip(answers) {
        codes[at] = answer;
    }
}

/// Whether a call deleted the inbox note (`is_inbox` and `codes` in the order of its notes).
pub fn inbox_deleted(change: &BulkChange, is_inbox: &[bool], codes: &[Option<&str>]) -> bool {
    matches!(change, BulkChange::Delete)
        && is_inbox
            .iter()
            .zip(codes)
            .any(|(&inbox, code)| inbox && code.is_none())
}

/// A note of the call that passed its checks so far: its place in the answer and its key.
struct Item {
    at: usize,
    key: NoteKey,
}

/// The answer for each note, in the order given.
pub type Outcomes = Vec<Result<(), ServiceError>>;

impl NotesService {
    /// Does `change` to every note of `notes` and answers for each of them: one that cannot be
    /// changed keeps its error and the others go on. Each rule is the single note's
    /// ([`Self::set_color`], [`Self::set_pinned`], [`Self::set_note_category`],
    /// [`Self::set_archived`], [`Self::delete`], [`Self::restore`]).
    ///
    /// A note on the desktop is neither deleted nor archived here (`on-desktop`): its window has
    /// to save and close first, which the app does one note at a time.
    pub fn change_many(&self, notes: &[NoteTarget], change: &BulkChange) -> Outcomes {
        let mut out: Outcomes = notes.iter().map(|_| Ok(())).collect();
        let mut items = Vec::with_capacity(notes.len());
        for (at, note) in notes.iter().enumerate() {
            match Self::key(&note.folder, &note.id) {
                Ok(key) => items.push(Item { at, key }),
                Err(error) => out[at] = Err(error),
            }
        }
        // Colors are the app's own data and are written while the notes are read only as well.
        if !matches!(change, BulkChange::Color) && !self.store.writable() {
            for item in items {
                out[item.at] = Err(NotesError::ReadOnly.into());
            }
            return out;
        }
        match change {
            BulkChange::Color => self.color_many(notes, items, &mut out),
            BulkChange::Pin { pinned } => {
                let items = if *pinned {
                    self.existing(notes, items, &mut out)
                } else {
                    items
                };
                let written = self.marks.change(|marks| {
                    for item in &items {
                        marks.set_pinned(&item.key.scope, &item.key.id, *pinned)?;
                    }
                    Ok::<_, MarkError>(())
                });
                fail_all(&items, written, &mut out);
            }
            BulkChange::Category { category, member } => {
                let items = if *member {
                    self.existing(notes, items, &mut out)
                } else {
                    items
                };
                let members: Vec<(&str, &str)> = items
                    .iter()
                    .map(|item| (item.key.scope.as_str(), item.key.id.as_str()))
                    .collect();
                let written = self.categories.set_members(&members, category, *member);
                fail_all(&items, written, &mut out);
            }
            BulkChange::Archive { archived } => {
                let _editors = lock(&self.editors);
                let mut items = self.existing(notes, items, &mut out);
                if *archived {
                    items.retain(|item| {
                        let open = self.meta.get(&item.key.scope, &item.key.id).open;
                        if open {
                            out[item.at] = Err(ServiceError::OnDesktop);
                        }
                        !open
                    });
                }
                let written = self.marks.change(|marks| {
                    for item in &items {
                        marks.set_archived(&item.key.scope, &item.key.id, *archived)?;
                    }
                    Ok::<_, MarkError>(())
                });
                fail_all(&items, written, &mut out);
            }
            BulkChange::Delete => self.delete_many(notes, items, &mut out),
            BulkChange::Restore => self.restore_many(notes, items, &mut out),
        }
        out
    }

    /// The items whose note is listed in its scope, each scope read once; the others get
    /// `not-found`, or the code of their scope's failed read.
    fn existing(&self, notes: &[NoteTarget], items: Vec<Item>, out: &mut Outcomes) -> Vec<Item> {
        let mut scopes: HashMap<String, Result<HashSet<String>, &'static str>> = HashMap::new();
        let mut kept = Vec::with_capacity(items.len());
        for item in items {
            let listed = scopes.entry(item.key.scope.clone()).or_insert_with(|| {
                match self.store.list_notes(&notes[item.at].folder) {
                    Ok(found) => Ok(found.into_iter().map(|note| note.id).collect()),
                    Err(error) => {
                        eprintln!("hangar-note: notes not changed: {error}");
                        Err(error.code())
                    }
                }
            });
            match listed {
                Ok(ids) if ids.contains(&item.key.id) => kept.push(item),
                Ok(_) => out[item.at] = Err(NotesError::UnknownNote.into()),
                Err(code) => out[item.at] = Err(ServiceError::Shared(code)),
            }
        }
        kept
    }

    fn color_many(&self, notes: &[NoteTarget], items: Vec<Item>, out: &mut Outcomes) {
        let mut painted = Vec::with_capacity(items.len());
        let mut colors = Vec::with_capacity(items.len());
        for item in self.existing(notes, items, out) {
            match notes[item.at].color {
                Some(color) => {
                    colors.push(color);
                    painted.push(item);
                }
                None => out[item.at] = Err(ServiceError::Shared(INVALID_CODE)),
            }
        }
        let written = self.meta.paint(
            painted
                .iter()
                .zip(&colors)
                .map(|(item, color)| (item.key.scope.as_str(), item.key.id.as_str(), *color)),
        );
        fail_all(&painted, written, out);
    }

    fn delete_many(&self, notes: &[NoteTarget], items: Vec<Item>, out: &mut Outcomes) {
        let _editors = lock(&self.editors);
        let mut rest = Vec::with_capacity(items.len());
        for item in items {
            if self.meta.get(&item.key.scope, &item.key.id).open {
                out[item.at] = Err(ServiceError::OnDesktop);
            } else if lock(&self.blank).contains(&item.key) {
                // A new note nothing was written into goes without the trash, on its own.
                out[item.at] = self.delete_held(&notes[item.at].folder, &item.key);
            } else {
                rest.push(item);
            }
        }
        for group in by_scope(rest) {
            let folder = &notes[group[0].at].folder;
            let ids: Vec<String> = group.iter().map(|item| item.key.id.clone()).collect();
            match self.store.delete_notes(folder, &ids) {
                Ok(results) => {
                    for (item, result) in group.iter().zip(results) {
                        if result.is_ok() {
                            self.drop_thumbnail(&item.key);
                            lock(&self.auto_titled).remove(&item.key);
                            lock(&self.new_marked).remove(&item.key);
                        }
                        out[item.at] = result.map_err(Into::into);
                    }
                }
                Err(error) => fail_folder(&group, error, out),
            }
        }
    }

    fn restore_many(&self, notes: &[NoteTarget], items: Vec<Item>, out: &mut Outcomes) {
        for group in by_scope(items) {
            let folder = &notes[group[0].at].folder;
            let ids: Vec<String> = group.iter().map(|item| item.key.id.clone()).collect();
            match self.store.restore_notes(folder, &ids) {
                Ok(results) => {
                    for (item, result) in group.iter().zip(results) {
                        out[item.at] = result
                            .map_err(ServiceError::from)
                            .and_then(|restored| self.follow_restored(&item.key, &restored));
                    }
                }
                Err(error) => fail_folder(&group, error, out),
            }
        }
    }
}

/// The items grouped by scope, each group and its items in the order given.
fn by_scope(items: Vec<Item>) -> Vec<Vec<Item>> {
    let mut groups: Vec<Vec<Item>> = Vec::new();
    for item in items {
        match groups
            .iter_mut()
            .find(|group| group[0].key.scope == item.key.scope)
        {
            Some(group) => group.push(item),
            None => groups.push(vec![item]),
        }
    }
    groups
}

/// One write served every item, so a failed one is each item's error. An error cannot be copied,
/// so it is carried as what every note's answer is: its code.
fn fail_all<E: Into<ServiceError>>(items: &[Item], written: Result<(), E>, out: &mut Outcomes) {
    if let Err(error) = written {
        let error = error.into();
        eprintln!("hangar-note: notes not changed: {error}");
        let code = error.code();
        for item in items {
            out[item.at] = Err(ServiceError::Shared(code));
        }
    }
}

fn fail_folder(group: &[Item], error: NotesError, out: &mut Outcomes) {
    fail_all(group, Err::<(), _>(error), out);
}

#[cfg(test)]
mod tests {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    use super::*;
    use crate::categories::CategoryStore;
    use crate::history::HistoryStore;
    use crate::meta::{MetaStore, MetaWrites};
    use crate::notes::NotesStore;
    use crate::service::Editor;
    use crate::test_support::TempDir;

    const UNKNOWN: &str = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";

    fn service(dir: &TempDir, writable: &Arc<AtomicBool>) -> NotesService {
        let store = NotesStore::new(&dir.path().join("notes"), Arc::clone(writable));
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        NotesService::new(store, meta, categories, marks, templates)
    }

    /// Two notes in General and one in a project.
    fn three(service: &NotesService, dir: &TempDir) -> Vec<NoteTarget> {
        let project = NoteFolder::at(dir.path().join("project"));
        [NoteFolder::general(), project, NoteFolder::general()]
            .into_iter()
            .map(|folder| {
                let id = service
                    .create_with_text(&folder, "Title", "text", NoteColor::Lemon)
                    .unwrap();
                NoteTarget {
                    folder,
                    id,
                    color: None,
                }
            })
            .collect()
    }

    fn codes(outcomes: Outcomes) -> Vec<Option<&'static str>> {
        outcomes
            .into_iter()
            .map(|outcome| outcome.err().map(|error| error.code()))
            .collect()
    }

    fn key(note: &NoteTarget) -> NoteKey {
        NotesService::key(&note.folder, &note.id).unwrap()
    }

    fn with_unknown(notes: &[NoteTarget]) -> Vec<NoteTarget> {
        let mut all = notes.to_vec();
        all.push(NoteTarget {
            folder: NoteFolder::general(),
            id: UNKNOWN.to_owned(),
            color: Some(NoteColor::Mint),
        });
        all
    }

    const DONE_BUT_LAST: [Option<&str>; 4] = [None, None, None, Some("not-found")];

    #[test]
    fn color_pin_category_and_archive_reach_every_note_and_no_unknown_one() {
        let dir = TempDir::new("bulk-marks");
        let service = service(&dir, &Arc::new(AtomicBool::new(true)));
        let mut notes = three(&service, &dir);
        notes[0].color = Some(NoteColor::Mint);
        notes[1].color = Some(NoteColor::Sky);
        notes[2].color = Some(NoteColor::Mint);
        let all = with_unknown(&notes);
        let category = service.create_category("Work", None).unwrap().id;

        let colored = service.change_many(&all, &BulkChange::Color);
        assert_eq!(codes(colored), DONE_BUT_LAST);
        let pinned = service.change_many(&all, &BulkChange::Pin { pinned: true });
        assert_eq!(codes(pinned), DONE_BUT_LAST);
        let filed = BulkChange::Category {
            category: category.clone(),
            member: true,
        };
        assert_eq!(codes(service.change_many(&all, &filed)), DONE_BUT_LAST);
        let archived = service.change_many(&all, &BulkChange::Archive { archived: true });
        assert_eq!(codes(archived), DONE_BUT_LAST);

        for note in &notes {
            let key = key(note);
            assert_eq!(
                service.look(&note.folder, &note.id).unwrap().color,
                note.color.unwrap()
            );
            service.marks.with(|marks| {
                assert!(marks.is_pinned(&key.scope, &key.id));
                assert!(marks.is_archived(&key.scope, &key.id));
            });
            assert_eq!(
                service.categories.of(&key.scope, &key.id),
                std::slice::from_ref(&category)
            );
        }
        assert!(!service
            .marks
            .with(|marks| marks.is_pinned("general", UNKNOWN)));
        assert!(!service.meta.known("general", UNKNOWN));

        let back = service.change_many(&notes, &BulkChange::Archive { archived: false });
        assert_eq!(codes(back), [None, None, None]);
        let unfiled = BulkChange::Category {
            category,
            member: false,
        };
        assert_eq!(
            codes(service.change_many(&notes, &unfiled)),
            [None, None, None]
        );
        assert_eq!(
            service.categories.of("general", &notes[0].id),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_change_that_cannot_be_written_is_every_notes_error() {
        let dir = TempDir::new("bulk-no-category");
        let service = service(&dir, &Arc::new(AtomicBool::new(true)));
        let notes = three(&service, &dir);
        let gone = BulkChange::Category {
            category: UNKNOWN.to_owned(),
            member: true,
        };
        assert_eq!(
            codes(service.change_many(&notes, &gone)),
            [Some("not-found"); 3]
        );
    }

    #[test]
    fn deleted_notes_come_back_with_what_was_kept_about_them() {
        let dir = TempDir::new("bulk-delete");
        let service = service(&dir, &Arc::new(AtomicBool::new(true)));
        let notes = three(&service, &dir);
        for note in &notes {
            service.set_pinned(&note.folder, &note.id, true).unwrap();
        }
        let deleted = service.change_many(&with_unknown(&notes), &BulkChange::Delete);
        assert_eq!(codes(deleted), DONE_BUT_LAST);
        for note in &notes {
            assert!(service.store.title(&note.folder, &note.id).is_err());
        }
        let restored = service.change_many(&notes, &BulkChange::Restore);
        assert_eq!(codes(restored), [None, None, None]);
        for note in &notes {
            let key = key(note);
            assert!(service.store.title(&note.folder, &note.id).is_ok());
            assert!(service.marks.with(|m| m.is_pinned(&key.scope, &key.id)));
        }
    }

    /// Pin and earlier versions are kept under the note's ID, and go with an ID that is gone.
    #[test]
    fn pin_and_earlier_versions_survive_a_crash_and_the_next_delete() {
        for together in [true, false] {
            let dir = TempDir::new("bulk-crash-kept");
            let service = service(&dir, &Arc::new(AtomicBool::new(true)))
                .with_history(HistoryStore::open(&dir.path().join("history")));
            let folder = NoteFolder::general();
            let id = service
                .create_with_text(&folder, "Title", "one", NoteColor::Lemon)
                .unwrap();
            service.set_pinned(&folder, &id, true).unwrap();
            let opened = service.open_note(&folder, &id).unwrap();
            service
                .write(Editor::Hub, &folder, &id, "two", Some(&opened.version))
                .unwrap();
            let before = service.list_versions(&folder, &id).unwrap().versions.len();
            assert!(before > 0);
            let ids = [id.clone()];
            let cut = catch_unwind(AssertUnwindSafe(|| {
                drop(
                    service
                        .store
                        .delete_notes_with(&folder, &ids, &mut || panic!("crash")),
                );
            }));
            assert!(cut.is_err());
            if together {
                let target = NoteTarget {
                    folder: folder.clone(),
                    id: id.clone(),
                    color: None,
                };
                assert_eq!(
                    codes(service.change_many(&[target], &BulkChange::Delete)),
                    [None]
                );
            } else {
                service.delete(&folder, &id).unwrap();
            }
            // The list cleans up what belongs to no note any more.
            service.list_notes(&folder).unwrap();
            assert_eq!(service.restore(&folder, &id).unwrap(), id);
            service
                .marks
                .with(|marks| assert!(marks.is_pinned("general", &id)));
            let after = service.list_versions(&folder, &id).unwrap().versions.len();
            assert_eq!(after, before);
        }
    }

    /// The inbox's notification names it, so a delete of many takes it down too (ADR 0068).
    #[test]
    fn a_delete_of_many_tells_whether_the_inbox_went() {
        let delete = BulkChange::Delete;
        assert!(inbox_deleted(&delete, &[false, true], &[None, None]));
        assert!(!inbox_deleted(&delete, &[false, false], &[None, None]));
        assert!(!inbox_deleted(
            &delete,
            &[false, true],
            &[None, Some("not-saved")]
        ));
        assert!(!inbox_deleted(&BulkChange::Color, &[true], &[None]));
    }

    #[test]
    fn a_note_on_the_desktop_is_left_to_its_window() {
        let dir = TempDir::new("bulk-desktop");
        let service = service(&dir, &Arc::new(AtomicBool::new(true)));
        let notes = three(&service, &dir);
        service.set_open(&key(&notes[1]), true).unwrap();
        for change in [BulkChange::Delete, BulkChange::Archive { archived: true }] {
            let notes = match change {
                BulkChange::Delete => &notes[..2],
                _ => &notes[1..],
            };
            let out = codes(service.change_many(notes, &change));
            assert_eq!(
                out.iter()
                    .filter(|code| **code == Some("on-desktop"))
                    .count(),
                1
            );
            assert!(out.contains(&None));
        }
        assert!(service.store.title(&notes[1].folder, &notes[1].id).is_ok());
        let key = key(&notes[1]);
        assert!(!service.marks.with(|m| m.is_archived(&key.scope, &key.id)));
    }

    #[test]
    fn read_only_refuses_every_change_but_the_apps_own_colors() {
        let dir = TempDir::new("bulk-read-only");
        let writable = Arc::new(AtomicBool::new(true));
        let service = service(&dir, &writable);
        let mut notes = three(&service, &dir);
        writable.store(false, Ordering::SeqCst);
        for change in [
            BulkChange::Pin { pinned: true },
            BulkChange::Archive { archived: true },
            BulkChange::Delete,
            BulkChange::Restore,
        ] {
            assert_eq!(
                codes(service.change_many(&notes, &change)),
                [Some("read-only"); 3]
            );
        }
        for note in &mut notes {
            note.color = Some(NoteColor::Mint);
        }
        assert_eq!(
            codes(service.change_many(&notes, &BulkChange::Color)),
            [None, None, None]
        );
    }

    #[test]
    fn only_a_delete_and_an_archive_end_a_notes_editor() {
        let archive = BulkChange::Archive { archived: true };
        assert_eq!(way(&BulkChange::Delete, true, false), Way::DeleteAlone);
        // A window that is not marked as on the desktop may still hold typed text.
        assert_eq!(way(&BulkChange::Delete, false, true), Way::DeleteAlone);
        assert_eq!(way(&BulkChange::Delete, false, false), Way::Together);
        assert_eq!(way(&archive, true, true), Way::CloseFirst);
        assert_eq!(way(&archive, false, true), Way::Together);
        for change in [
            BulkChange::Archive { archived: false },
            BulkChange::Restore,
            BulkChange::Color,
            BulkChange::Pin { pinned: true },
            BulkChange::Category {
                category: UNKNOWN.to_owned(),
                member: false,
            },
        ] {
            assert_eq!(way(&change, true, true), Way::Together, "{change:?}");
        }
    }

    #[test]
    fn the_answers_of_both_ways_stay_at_their_notes() {
        // The first and third note went alone and failed, or not; the others went together.
        let mut codes = [Some("not-saved"), None, Some("no-answer"), None, None];
        merge_codes(&mut codes, &[1, 3, 4], [None, Some("not-found"), None]);
        assert_eq!(
            codes,
            [
                Some("not-saved"),
                None,
                Some("no-answer"),
                Some("not-found"),
                None
            ]
        );
        // Errors at the first and third place of what went together.
        let mut codes = [None; 4];
        merge_codes(
            &mut codes,
            &[0, 1, 2],
            [Some("on-desktop"), None, Some("read-only")],
        );
        assert_eq!(codes, [Some("on-desktop"), None, Some("read-only"), None]);
    }

    #[test]
    fn the_changes_are_read_as_the_window_names_them() {
        let parse = |text: &str| serde_json::from_str::<BulkChange>(text);
        assert!(matches!(
            parse(r#"{"kind":"archive","archived":false}"#),
            Ok(BulkChange::Archive { archived: false })
        ));
        assert!(matches!(
            parse(r#"{"kind":"delete"}"#),
            Ok(BulkChange::Delete)
        ));
        assert!(parse(r#"{"kind":"erase"}"#).is_err());
    }
}
