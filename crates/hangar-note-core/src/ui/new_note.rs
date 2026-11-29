//! What a request for a new note does (ADR 0012, review finding L1): `hangar-note new` can be
//! started by anyone, as often as they like, and the tray, the jump list, the Start menu shortcut
//! and the key combination all end here. So at most one note per [`NEW_NOTE_GAP`], and while a
//! new note nobody wrote in is open, that one comes to the front instead of another.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::fsio::lock;
use crate::service::NoteKey;

/// Requests closer together than this are one: Windows' default double-click time, so a double
/// click on the tray icon or a held key combination opens one note.
pub const NEW_NOTE_GAP: Duration = Duration::from_millis(500);

/// Lets one request through per [`NEW_NOTE_GAP`].
#[derive(Debug, Default)]
pub struct NewNoteGate(Mutex<Option<Instant>>);

impl NewNoteGate {
    /// Whether the request at `now` may act; a refused one does not move the gap.
    pub fn pass(&self, now: Instant) -> bool {
        let mut last = lock(&self.0);
        if last.is_some_and(|at| now.saturating_duration_since(at) < NEW_NOTE_GAP) {
            return false;
        }
        *last = Some(now);
        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewNoteStep {
    /// Within the gap of the last one: nothing happens.
    Ignore,
    /// A new note nobody wrote in is open: it comes to the front.
    Show(NoteKey),
    /// A new sticky note.
    Create,
}

/// The step for a request that `passed` the gate, with `blank` the open new note nobody wrote in
/// (`NotesService::blank_on_desktop`).
pub fn new_note_step(passed: bool, blank: Option<NoteKey>) -> NewNoteStep {
    match (passed, blank) {
        (false, _) => NewNoteStep::Ignore,
        (true, Some(key)) => NewNoteStep::Show(key),
        (true, None) => NewNoteStep::Create,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::categories::CategoryStore;
    use crate::meta::{MetaStore, MetaWrites, NoteColor};
    use crate::notes::{NoteFolder, NotesStore};
    use crate::service::{Editor, NotesService};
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

    /// What the app does for one request, with the window side left out.
    fn request(service: &NotesService, gate: &NewNoteGate, now: Instant) -> NewNoteStep {
        let step = new_note_step(gate.pass(now), service.blank_on_desktop());
        if step == NewNoteStep::Create {
            service
                .create_untitled_on_desktop(
                    &NoteFolder::general(),
                    "Note",
                    NoteColor::Lemon,
                    |_| {},
                )
                .unwrap();
        }
        step
    }

    #[test]
    fn a_request_within_the_gap_is_ignored() {
        let gate = NewNoteGate::default();
        let start = Instant::now();
        assert!(gate.pass(start));
        assert!(!gate.pass(start + Duration::from_millis(120)));
        assert!(!gate.pass(start + NEW_NOTE_GAP - Duration::from_millis(1)));
        assert!(gate.pass(start + NEW_NOTE_GAP));
        // A refused request does not push the gap further.
        assert!(!gate.pass(start + NEW_NOTE_GAP + Duration::from_millis(300)));
        assert!(gate.pass(start + NEW_NOTE_GAP * 2));
    }

    /// L1: many `new` in a row give one note; once the gap is over, the open empty note comes to
    /// the front; only after something was written into it does `new` make another.
    #[test]
    fn many_requests_give_one_note() {
        let dir = TempDir::new("new-note-gate");
        let service = service(&dir);
        let gate = NewNoteGate::default();
        let folder = NoteFolder::general();
        let start = Instant::now();
        let steps: Vec<NewNoteStep> = (0..50)
            .map(|i| request(&service, &gate, start + Duration::from_millis(i * 5)))
            .collect();
        assert_eq!(steps[0], NewNoteStep::Create);
        assert!(steps[1..].iter().all(|step| *step == NewNoteStep::Ignore));
        assert_eq!(service.list_notes(&folder).unwrap().len(), 1);

        let later = request(&service, &gate, start + NEW_NOTE_GAP * 2);
        let id = service.list_notes(&folder).unwrap()[0].id.clone();
        assert!(matches!(later, NewNoteStep::Show(ref key) if key.id == id));
        assert_eq!(service.list_notes(&folder).unwrap().len(), 1);

        service
            .write(Editor::Sticky, &folder, &id, "Einkaufen", None)
            .unwrap();
        assert_eq!(
            request(&service, &gate, start + NEW_NOTE_GAP * 4),
            NewNoteStep::Create
        );
        assert_eq!(service.list_notes(&folder).unwrap().len(), 2);
    }
}
