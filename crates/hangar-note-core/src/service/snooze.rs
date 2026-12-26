//! Putting a note away until a day (ADR 0074). The record lives in `marks.json`; the note's file
//! is never touched, so Hangar sees it as before. Which notes are hidden or back is decided by the
//! window from the record and its local day.

use super::{NotesService, ServiceError};
use crate::marks::{MarkError, Snooze};
use crate::notes::NoteFolder;

impl NotesService {
    /// Puts a note away until `snooze`, or back with `None`; answers what it had before, which
    /// "Undo" hands back.
    pub fn set_snooze(
        &self,
        folder: &NoteFolder,
        id: &str,
        snooze: Option<Snooze>,
    ) -> Result<Option<Snooze>, ServiceError> {
        self.check_writable()?;
        let key = Self::key(folder, id)?;
        // Only notes that exist get an entry.
        self.store.title(folder, &key.id)?;
        Ok(self
            .marks
            .change(|marks| marks.set_snooze(&key.scope, &key.id, snooze))?)
    }

    /// A sticky window shows the note on `day`: that is an opening, and a note that is back was
    /// seen with it. A failure is only logged, as showing the note does not depend on it.
    pub fn sticky_opened(&self, folder: &NoteFolder, id: &str, day: &str) {
        self.note_opened(folder, id, day);
        if let Err(error) = self.see_snooze(folder, id, day) {
            eprintln!("hangar-note: snooze not marked as seen: {error}");
        }
    }

    /// The person opened a note that is back, on `day`.
    pub fn see_snooze(&self, folder: &NoteFolder, id: &str, day: &str) -> Result<(), ServiceError> {
        self.check_writable()?;
        let key = Self::key(folder, id)?;
        Ok(self.marks.change(|marks| {
            marks.see_snooze(&key.scope, &key.id, day)?;
            Ok::<_, MarkError>(())
        })?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests_support::service;
    use super::*;
    use crate::meta::NoteColor;
    use crate::test_support::TempDir;

    fn until(day: &str) -> Option<Snooze> {
        Some(Snooze {
            until: day.to_owned(),
            seen: None,
        })
    }

    #[test]
    fn a_snooze_is_in_the_row_and_leaves_the_file_alone() {
        let dir = TempDir::new("snooze-row");
        let service = service(&dir);
        let general = NoteFolder::general();
        let id = service
            .create_with_text(&general, "Later", "body", NoteColor::default())
            .unwrap();
        let file = service.store().note_path(&general, &id).unwrap();
        let before = std::fs::read(&file).unwrap();
        assert_eq!(
            service
                .set_snooze(&general, &id, until("2030-01-02"))
                .unwrap(),
            None
        );
        let row = service.list_notes(&general).unwrap().remove(0);
        assert_eq!(row.snooze, until("2030-01-02"));
        assert_eq!(std::fs::read(&file).unwrap(), before);
        // "Undo" hands back what was there.
        assert_eq!(
            service.set_snooze(&general, &id, None).unwrap(),
            until("2030-01-02")
        );
        assert!(service.list_notes(&general).unwrap()[0].snooze.is_none());
    }

    #[test]
    fn a_snooze_survives_a_rename_and_the_trash_and_goes_with_the_note() {
        let dir = TempDir::new("snooze-life");
        let service = service(&dir);
        let general = NoteFolder::general();
        let id = service
            .create_with_text(&general, "Later", "body", NoteColor::default())
            .unwrap();
        service
            .set_snooze(&general, &id, until("2030-01-02"))
            .unwrap();
        service.rename(&general, &id, "Renamed", true).unwrap();
        assert!(service.list_notes(&general).unwrap()[0].snooze.is_some());
        service.delete(&general, &id).unwrap();
        service.list_notes(&general).unwrap();
        let back = service.restore(&general, &id).unwrap();
        assert!(service.list_notes(&general).unwrap()[0].snooze.is_some());
        // Gone for good, out of the list and the trash.
        service.delete(&general, &back).unwrap();
        for entry in service.list_trash(&general).unwrap() {
            assert_eq!(entry.id, back);
        }
    }

    #[test]
    fn an_opened_note_tells_its_snooze_and_a_sticky_counts_as_seen() {
        let dir = TempDir::new("snooze-opened");
        let service = service(&dir);
        let general = NoteFolder::general();
        let id = service
            .create_with_text(&general, "Later", "body", NoteColor::default())
            .unwrap();
        service
            .set_snooze(&general, &id, until("2030-01-02"))
            .unwrap();
        assert_eq!(
            service.open_note(&general, &id).unwrap().snooze,
            until("2030-01-02")
        );
        service.sticky_opened(&general, &id, "2030-01-01");
        assert_eq!(
            service.open_note(&general, &id).unwrap().snooze,
            until("2030-01-02")
        );
        service.sticky_opened(&general, &id, "2030-01-05");
        let seen = service.open_note(&general, &id).unwrap().snooze.unwrap();
        assert_eq!(seen.seen.as_deref(), Some("2030-01-05"));
    }

    #[test]
    fn an_unknown_note_gets_no_record() {
        let dir = TempDir::new("snooze-unknown");
        let service = service(&dir);
        let unknown = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
        assert!(service
            .set_snooze(&NoteFolder::general(), unknown, until("2030-01-02"))
            .is_err());
    }
}
