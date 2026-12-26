//! The inbox note (ADR 0068): one private note the clipboard's text is appended to, at the
//! bottom, a blank line between. It goes through [`NotesService::write`] with the version just
//! read, so nothing written meanwhile is replaced.
//!
//! Nothing is ever lost and nothing goes into a wrong note: a chosen note that is gone, in the
//! trash, archived, locked (its mark is dropped then) or full is not written to; a new inbox is
//! made instead and takes its place.

use super::{Editor, NoteKey, NotesService, ServiceError};
use crate::fsio::{lock, now_ms};
use crate::history::{HistoryError, VersionKind};
use crate::meta::NoteColor;
use crate::notes::{NoteFolder, NotesError};

/// How often an append is tried again when the file changed between reading and writing.
const TRIES: usize = 4;

/// Where an append went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appended {
    pub folder: NoteFolder,
    pub id: String,
    pub title: String,
    /// Why the inbox was made now; `None` when the text went into the chosen one.
    pub new: Option<NewInbox>,
}

/// Why a new inbox was made, for the message that says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NewInbox {
    /// None was chosen, or the chosen one is deleted, locked or gone.
    NoneChosen,
    Archived,
    Full,
}

/// `old` with `add` below it, a blank line between; only the text, with LF line ends and without
/// blank lines around it. `None` when there is nothing to add.
pub fn appended_text(old: &str, add: &str) -> Option<String> {
    let add = add.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = add.split('\n').collect();
    let first = lines.iter().position(|line| !line.trim().is_empty())?;
    let last = lines.iter().rposition(|line| !line.trim().is_empty())?;
    let add = lines[first..=last].join("\n");
    let old = old.trim_end();
    Some(if old.is_empty() {
        format!("{add}\n")
    } else {
        format!("{old}\n\n{add}\n")
    })
}

impl NotesService {
    /// Makes a private note the inbox, or lets it go; answers whether it is the inbox now.
    pub fn set_inbox(
        &self,
        folder: &NoteFolder,
        id: &str,
        inbox: bool,
    ) -> Result<bool, ServiceError> {
        self.check_writable()?;
        let key = Self::key(folder, id)?;
        if inbox {
            self.store.title(folder, &key.id)?;
        }
        Ok(self
            .marks
            .change(|marks| marks.set_inbox(&key.scope, &key.id, inbox))?)
    }

    /// Whether this note carries the inbox's mark, also while it is archived.
    pub fn is_inbox(&self, folder: &NoteFolder, id: &str) -> bool {
        Self::key(folder, id).is_ok_and(|key| self.marks.refresh().is_inbox(&key.scope, &key.id))
    }

    /// The chosen inbox if it can still be appended to. An error says that this cannot be told
    /// now; then nothing is made either.
    pub fn inbox_note(&self) -> Result<Option<(NoteFolder, NoteKey)>, ServiceError> {
        Ok(self.chosen_inbox()?.ok())
    }

    /// As [`Self::inbox_note`], with the reason there is none.
    fn chosen_inbox(&self) -> Result<Result<(NoteFolder, NoteKey), NewInbox>, ServiceError> {
        let marks = self.marks.refresh();
        let Some(record) = marks.inbox() else {
            return Ok(Err(NewInbox::NoneChosen));
        };
        if marks.is_archived(&record.scope, &record.note) {
            return Ok(Err(NewInbox::Archived));
        }
        let Some(folder) = self.store.folder_for_key(&record.scope) else {
            return Ok(Err(NewInbox::NoneChosen));
        };
        if !self
            .store
            .list_notes(&folder)?
            .iter()
            .any(|note| note.id == record.note)
        {
            return Ok(Err(NewInbox::NoneChosen));
        }
        let key = NoteKey {
            scope: record.scope.clone(),
            id: record.note.clone(),
        };
        Ok(Ok((folder, key)))
    }

    /// Appends `text` to the inbox; without a usable one a note titled `title` is made in
    /// General, in `color`, and chosen.
    pub fn append_to_inbox(
        &self,
        title: &str,
        text: &str,
        color: NoteColor,
    ) -> Result<Appended, ServiceError> {
        self.check_writable()?;
        let _one = lock(&self.inbox_appends);
        let why = match self.chosen_inbox()? {
            Ok((folder, key)) => match self.append_to(&folder, &key, text) {
                Ok(()) => {
                    let title = self.store.title(&folder, &key.id)?;
                    return Ok(Appended {
                        folder,
                        id: key.id,
                        title,
                        new: None,
                    });
                }
                // Full, or gone in this very moment: a new inbox takes the text.
                Err(ServiceError::Notes(NotesError::TooLarge { .. })) => NewInbox::Full,
                Err(ServiceError::Notes(NotesError::UnknownNote)) => NewInbox::NoneChosen,
                Err(error) => return Err(error),
            },
            Err(why) => why,
        };
        let folder = NoteFolder::general();
        let content = appended_text("", text).unwrap_or_default();
        let id = self.create_with_text(&folder, title, &content, color)?;
        let key = Self::key(&folder, &id)?;
        // The text is on disk; a choice that cannot be recorded only means a new note next time.
        if let Err(error) = self
            .marks
            .change(|marks| marks.set_inbox(&key.scope, &key.id, true))
        {
            eprintln!("hangar-note: the inbox is not remembered: {error}");
        }
        let title = self.store.title(&folder, &id)?;
        Ok(Appended {
            folder,
            id,
            title,
            new: Some(why),
        })
    }

    fn append_to(
        &self,
        folder: &NoteFolder,
        key: &NoteKey,
        text: &str,
    ) -> Result<(), ServiceError> {
        let mut tries = 0;
        loop {
            tries += 1;
            let (old, version) = self.store.read_note_versioned(folder, &key.id)?;
            let Some(new) = appended_text(&old, text) else {
                return Ok(());
            };
            // Kept whatever the pace of typing says, so an append can always be taken back.
            match self
                .history
                .keep(&key.scope, &key.id, &old, VersionKind::Edit, now_ms())
            {
                Ok(_) | Err(HistoryError::Off) => {}
                Err(error) => eprintln!("hangar-note: earlier version not kept: {error}"),
            }
            match self.write(Editor::Backend, folder, &key.id, &new, Some(&version)) {
                Ok(_) => return Ok(()),
                Err(ServiceError::Notes(NotesError::Changed)) if tries < TRIES => {}
                Err(error) => return Err(error),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use super::*;
    use crate::categories::CategoryStore;
    use crate::history::HistoryStore;
    use crate::meta::{MetaStore, MetaWrites};
    use crate::notes::{NotesStore, MAX_NOTE_BYTES};
    use crate::test_support::TempDir;

    fn service(dir: &TempDir, writable: bool) -> NotesService {
        let store = NotesStore::new(
            &dir.path().join("notes"),
            Arc::new(AtomicBool::new(writable)),
        );
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        NotesService::new(store, meta, categories, marks, templates)
            .with_history(HistoryStore::open(&dir.path().join("history")))
    }

    fn append(service: &NotesService, text: &str) -> Appended {
        service
            .append_to_inbox("Inbox", text, NoteColor::Mint)
            .unwrap()
    }

    fn text(service: &NotesService, at: &Appended) -> String {
        service.open_note(&at.folder, &at.id).unwrap().text
    }

    #[test]
    fn text_goes_below_with_a_blank_line() {
        assert_eq!(appended_text("", "a").as_deref(), Some("a\n"));
        assert_eq!(
            appended_text("one\n", "two").as_deref(),
            Some("one\n\ntwo\n")
        );
        assert_eq!(
            appended_text("one\n\n\n", "\r\n  two\r\nthree\r\n\r\n").as_deref(),
            Some("one\n\n  two\nthree\n")
        );
        assert_eq!(appended_text("one", " \n\t"), None);
    }

    #[test]
    fn the_first_call_makes_the_inbox_and_the_next_ones_append() {
        let dir = TempDir::new("inbox-first");
        let service = service(&dir, true);
        let first = append(&service, "marker-one");
        assert_eq!(first.new, Some(NewInbox::NoneChosen));
        assert_eq!(first.title, "Inbox");
        let note = service.open_note(&first.folder, &first.id).unwrap();
        assert_eq!(
            (note.title.as_str(), note.color),
            ("Inbox", NoteColor::Mint)
        );
        let second = append(&service, "marker-two");
        assert_eq!((second.id.as_str(), second.new), (first.id.as_str(), None));
        append(&service, "marker-three");
        assert_eq!(
            text(&service, &first),
            "marker-one\n\nmarker-two\n\nmarker-three\n"
        );
        let rows = service.list_notes(&first.folder).unwrap();
        assert!(rows.iter().any(|row| row.id == first.id && row.inbox));
        // Each append can be taken back through the earlier versions.
        let versions = service.list_versions(&first.folder, &first.id).unwrap();
        assert_eq!(versions.versions.len(), 2);
    }

    #[test]
    fn a_chosen_note_takes_the_text_also_while_it_is_on_the_desktop() {
        let dir = TempDir::new("inbox-chosen");
        let service = service(&dir, true);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Mine", "start", NoteColor::Lemon)
            .unwrap();
        assert!(service.set_inbox(&folder, &id, true).unwrap());
        let key = NotesService::key(&folder, &id).unwrap();
        service.set_open(&key, true).unwrap();
        let at = append(&service, "marker");
        assert_eq!((at.id.as_str(), at.title.as_str()), (id.as_str(), "Mine"));
        assert_eq!(text(&service, &at), "start\n\nmarker\n");
    }

    /// Never into a note out of sight, never lost: a new inbox takes over.
    #[test]
    fn an_archived_deleted_or_full_inbox_is_replaced_by_a_new_one() {
        let dir = TempDir::new("inbox-gone");
        let service = service(&dir, true);
        let first = append(&service, "a");
        service
            .set_archived(&first.folder, &first.id, true)
            .unwrap();
        // Archived, it still carries the mark, which the delete of it asks for.
        assert!(service.is_inbox(&first.folder, &first.id));
        let second = append(&service, "b");
        assert_eq!(second.new, Some(NewInbox::Archived));
        assert_ne!(second.id, first.id);
        assert_eq!(text(&service, &first), "a\n");

        service.delete(&second.folder, &second.id).unwrap();
        let third = append(&service, "c");
        assert_eq!(third.new, Some(NewInbox::NoneChosen));

        let version = service.open_note(&third.folder, &third.id).unwrap().version;
        let full = "x".repeat(MAX_NOTE_BYTES - 1);
        service
            .write(Editor::Hub, &third.folder, &third.id, &full, Some(&version))
            .unwrap();
        let fourth = append(&service, "d");
        assert_eq!(fourth.new, Some(NewInbox::Full));
        assert_eq!(text(&service, &third), full);
        assert_eq!(text(&service, &fourth), "d\n");
    }

    #[test]
    fn two_at_once_both_arrive_in_one_inbox() {
        let dir = TempDir::new("inbox-twice");
        let service = service(&dir, true);
        std::thread::scope(|scope| {
            for word in ["marker-a", "marker-b"] {
                let service = &service;
                scope.spawn(move || append(service, word));
            }
        });
        let at = append(&service, "marker-c");
        let all = text(&service, &at);
        assert!(
            all.contains("marker-a") && all.contains("marker-b"),
            "{all}"
        );
        assert_eq!(service.list_notes(&at.folder).unwrap().len(), 1);
    }

    #[test]
    fn read_only_appends_nothing() {
        let dir = TempDir::new("inbox-read-only");
        let service = service(&dir, false);
        let error = service
            .append_to_inbox("Inbox", "x", NoteColor::Lemon)
            .unwrap_err();
        assert_eq!(error.code(), crate::notes::READ_ONLY_CODE);
    }
}
