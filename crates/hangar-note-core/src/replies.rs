//! Asking note windows to save before something that would end them: deleting an open note from
//! the notes area, quitting from the tray and installing an update of the app (ADR 0014)
//! (ADR 0001 anti-goal: never lose more than the last 500 ms
//! of typing). The text being typed lives only in the note's view, so the backend cannot save it
//! itself; it asks the view and waits for its answer, at most a timeout.
//!
//! No Tauri types: the asking is a closure, so the order (register, then ask, then wait) and the
//! decisions are testable without windows.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// What a note window answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteReply {
    /// Everything typed so far is on disk.
    Saved,
    /// The write failed: the text exists only in the window.
    NotSaved,
    /// The note saved and moved itself into the trash.
    Deleted,
}

/// The outcome of asking one note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// The note has no window, so nothing unsaved can exist.
    NoWindow,
    Answered(NoteReply),
    /// The window did not answer in time (still loading, or its view hangs).
    NoAnswer,
}

/// What deleting a note from "All notes" does after asking the note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteStep {
    /// The note deleted itself after saving.
    Done,
    /// The note could not save: deleting would throw its text away, so nothing is deleted.
    Refuse,
    /// Nothing unsaved is known: the backend deletes the note itself.
    DeleteHere,
}

pub fn delete_step(asked: Asked) -> DeleteStep {
    match asked {
        Asked::Answered(NoteReply::Deleted) => DeleteStep::Done,
        Asked::Answered(NoteReply::NotSaved) => DeleteStep::Refuse,
        // A window that never answers must not make a note undeletable; what it saved before is in
        // the trash.
        Asked::Answered(NoteReply::Saved) | Asked::NoWindow | Asked::NoAnswer => {
            DeleteStep::DeleteHere
        }
    }
}

/// Whether nothing typed in the asked window can be lost with it.
pub fn is_saved(asked: &Asked) -> bool {
    matches!(asked, Asked::NoWindow | Asked::Answered(NoteReply::Saved))
}

/// Which windows of tabs to be closed did not answer lately (ADR 0043). Before a window the backend
/// destroys, only a saved text counts; one whose view hangs for good may still be closed by
/// asking a second time within [`QUIT_ANYWAY_WITHIN`], as the note's own cross allows.
#[derive(Debug, Default)]
pub struct Unanswered(Mutex<HashMap<String, Instant>>);

impl Unanswered {
    /// Whether the window `id` may go after it was asked to save and answered `asked`.
    pub fn may_discard(&self, id: &str, asked: &Asked, now: Instant) -> bool {
        let mut seen = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if is_saved(asked) {
            seen.remove(id);
            return true;
        }
        if *asked != Asked::NoAnswer {
            seen.remove(id);
            return false;
        }
        // Kept while it counts: closing a whole window may stop at another tab, and the next try
        // must not ask for this one's second again.
        let again = seen
            .get(id)
            .is_some_and(|at| now.saturating_duration_since(*at) <= QUIT_ANYWAY_WITHIN);
        if !again {
            seen.insert(id.to_owned(), now);
        }
        again
    }

    /// The window `id` is gone: one built for the same note later has its first try again.
    pub fn forget(&self, id: &str) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
    }
}

/// What "Quit" does after asking every open note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuitStep {
    Quit,
    /// These notes could not save; the app stays open and shows them.
    Stay(Vec<String>),
}

/// A "Quit" chosen again within this time after one that stayed open ends the app anyway, so a
/// note that can never save (folder gone, disk full) cannot trap the user in the app.
pub const QUIT_ANYWAY_WITHIN: Duration = Duration::from_secs(10);

/// Whether a "Quit" chosen at `now` follows one that stayed open, and so ends the app whatever is
/// unsaved. One chosen before the refusal (a second click while the views were still asked) has
/// not seen it.
pub fn quits_anyway(refused_at: Option<Instant>, now: Instant) -> bool {
    refused_at.is_some_and(|at| {
        now.checked_duration_since(at)
            .is_some_and(|since| since < QUIT_ANYWAY_WITHIN)
    })
}

/// `refused_at`: when the last "Quit" stayed open, if one did; `now`: when this "Quit" was chosen.
pub fn quit_step(
    results: Vec<(String, Asked)>,
    refused_at: Option<Instant>,
    now: Instant,
) -> QuitStep {
    let unsaved: Vec<String> = results
        .into_iter()
        .filter(|(_, asked)| *asked == Asked::Answered(NoteReply::NotSaved))
        .map(|(id, _)| id)
        .collect();
    // A hanging view does not keep the app from quitting: it would never end otherwise.
    if unsaved.is_empty() || quits_anyway(refused_at, now) {
        QuitStep::Quit
    } else {
        QuitStep::Stay(unsaved)
    }
}

/// Whether an update of the app may end it now (ADR 0014), after asking every open note. Stricter
/// than [`quit_step`]: the installer gives no second chance, so there is no "anyway", and a note
/// that did not answer in time (still loading, or its view hangs) may still hold text; it holds
/// the update back like a note that could not save, and comes to the front with them.
pub fn update_step(results: Vec<(String, Asked)>) -> QuitStep {
    let unsaved: Vec<String> = results
        .into_iter()
        .filter(|(_, asked)| {
            !matches!(
                asked,
                Asked::NoWindow | Asked::Answered(NoteReply::Saved | NoteReply::Deleted)
            )
        })
        .map(|(id, _)| id)
        .collect();
    if unsaved.is_empty() {
        QuitStep::Quit
    } else {
        QuitStep::Stay(unsaved)
    }
}

/// When the last "Quit" stayed open, for [`quit_step`].
#[derive(Debug, Default)]
pub struct QuitMemory {
    refused_at: Mutex<Option<Instant>>,
}

impl QuitMemory {
    pub fn refused_at(&self) -> Option<Instant> {
        *self
            .refused_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn refused(&self, at: Instant) {
        *self
            .refused_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(at);
    }
}

type Waiters = HashMap<String, Vec<(u64, Sender<NoteReply>)>>;
/// A question that went out: its token and where the answer arrives.
type Waiting = (u64, Receiver<NoteReply>);

/// The questions waiting for an answer, per note ID.
#[derive(Debug, Default)]
pub struct Replies {
    state: Mutex<(u64, Waiters)>,
    patience: OnceLock<Patience>,
    guard: OnceLock<TextGuard>,
    /// When the last try for a window stayed open because a text waits for it.
    held_back: Mutex<HashMap<String, Instant>>,
}

/// For a window whose text is still on its way to it (a dictation, ADR 0049), the usual timeout
/// is too short: it answers only once the words are written.
struct Patience {
    busy: Box<dyn Fn(&str) -> bool + Send + Sync>,
    limit: Duration,
}

impl std::fmt::Debug for Patience {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Patience")
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

/// Whether a dictated text still waits for a window (ADR 0049), however old it is.
struct TextGuard(Box<dyn Fn(&str) -> bool + Send + Sync>);

impl std::fmt::Debug for TextGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TextGuard")
    }
}

/// How often a patient wait looks whether the window is still busy.
const PATIENCE_STEP: Duration = Duration::from_millis(100);

impl Replies {
    fn register(&self, id: &str) -> (u64, Receiver<NoteReply>) {
        let (sender, receiver) = mpsc::channel();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.0 += 1;
        let token = state.0;
        state
            .1
            .entry(id.to_owned())
            .or_default()
            .push((token, sender));
        (token, receiver)
    }

    fn forget(&self, id: &str, token: u64) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(list) = state.1.get_mut(id) {
            list.retain(|(own, _)| *own != token);
            if list.is_empty() {
                state.1.remove(id);
            }
        }
    }

    /// Hands `reply` to everyone waiting for note `id`; returns how many were waiting. An answer
    /// nobody asked for (the note's own "Delete" menu item) is dropped.
    pub fn answer(&self, id: &str, reply: NoteReply) -> usize {
        let waiting = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.1.remove(id).unwrap_or_default()
        };
        waiting
            .into_iter()
            .filter(|(_, sender)| sender.send(reply.clone()).is_ok())
            .count()
    }

    /// Waits for a window `busy` names at most `limit`; one that still has not answered then
    /// counts as not saved, so nothing that was said goes with it. Set once, at the start.
    pub fn be_patient(&self, limit: Duration, busy: impl Fn(&str) -> bool + Send + Sync + 'static) {
        let patience = Patience {
            busy: Box::new(busy),
            limit,
        };
        // A second call has nothing to add.
        let _ = self.patience.set(patience);
    }

    /// Tells which windows a text still waits for, for [`Replies::ask_before_closing`]. Set once,
    /// at the start.
    pub fn guard_texts(&self, holds: impl Fn(&str) -> bool + Send + Sync + 'static) {
        // A second call has nothing to add.
        let _ = self.guard.set(TextGuard(Box::new(holds)));
    }

    /// [`Replies::ask`] before something that ends the window unless it could not save: deleting,
    /// "Back into the list". A window that does not answer while a text waits for it counts as
    /// not saved once; a try that follows within [`QUIT_ANYWAY_WITHIN`] gets `NoAnswer` again, so
    /// a note whose view hangs can still go.
    pub fn ask_before_closing(
        &self,
        id: &str,
        ask: impl FnOnce(&str) -> bool,
        timeout: Duration,
    ) -> Asked {
        let started = Instant::now();
        let asked = self.ask(id, ask, timeout);
        self.hold_back(id, asked, started)
    }

    /// [`Replies::ask_before_closing`] for every window at once: "Quit".
    pub fn ask_all_before_closing(
        &self,
        ids: &[String],
        ask: impl FnMut(&str) -> bool,
        timeout: Duration,
    ) -> Vec<(String, Asked)> {
        let started = Instant::now();
        self.ask_all(ids, ask, timeout)
            .into_iter()
            .map(|(id, asked)| {
                let asked = self.hold_back(&id, asked, started);
                (id, asked)
            })
            .collect()
    }

    /// The window `id` is gone.
    pub fn forget_window(&self, id: &str) {
        self.held_back
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
    }

    /// `started`: when this try was made. One made before the last refusal (a second click while
    /// the views were still asked) has not seen it, as in [`quit_step`].
    fn hold_back(&self, id: &str, asked: Asked, started: Instant) -> Asked {
        let holds = self.guard.get().is_some_and(|guard| (guard.0)(id));
        let mut held_back = self
            .held_back
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !holds {
            held_back.remove(id);
            return asked;
        }
        let again = held_back.get(id).is_some_and(|at| {
            started
                .checked_duration_since(*at)
                .is_some_and(|since| since < QUIT_ANYWAY_WITHIN)
        });
        match asked {
            Asked::NoAnswer if again => Asked::NoAnswer,
            // Also a wait that ran out while the window was busy: that try was refused as well.
            Asked::NoAnswer | Asked::Answered(NoteReply::NotSaved) => {
                held_back.insert(id.to_owned(), Instant::now());
                Asked::Answered(NoteReply::NotSaved)
            }
            other => other,
        }
    }

    fn busy(&self, id: &str) -> bool {
        self.patience
            .get()
            .is_some_and(|patience| (patience.busy)(id))
    }

    /// The rest of a wait that ran out although the window was busy when asked, or is now.
    fn keep_waiting(
        &self,
        receiver: &Receiver<NoteReply>,
        id: &str,
        started: Instant,
        grace: Duration,
    ) -> Asked {
        let limit = self.patience.get().map_or(grace, |patience| patience.limit);
        while started.elapsed() < limit && self.busy(id) {
            if let Ok(reply) = receiver.recv_timeout(PATIENCE_STEP) {
                return Asked::Answered(reply);
            }
        }
        // The words are with the window now: the usual time to save them.
        match receiver.recv_timeout(grace) {
            Ok(reply) => Asked::Answered(reply),
            Err(_) => Asked::Answered(NoteReply::NotSaved),
        }
    }

    /// Asks one note: see [`Replies::ask_all`].
    pub fn ask(&self, id: &str, ask: impl FnOnce(&str) -> bool, timeout: Duration) -> Asked {
        let mut ask = Some(ask);
        let ids = [id.to_owned()];
        self.ask_all(&ids, |id| ask.take().is_some_and(|ask| ask(id)), timeout)
            .pop()
            .map_or(Asked::NoAnswer, |(_, asked)| asked)
    }

    /// Asks every note in `ids` through `ask` (which sends the event and returns `false` when the
    /// note has no window) and waits for all answers, together at most `timeout`. Each note is
    /// registered before it is asked, so an answer that comes back at once is never lost.
    pub fn ask_all(
        &self,
        ids: &[String],
        mut ask: impl FnMut(&str) -> bool,
        timeout: Duration,
    ) -> Vec<(String, Asked)> {
        let started = Instant::now();
        let deadline = started + timeout;
        let asked: Vec<(String, Option<Waiting>, bool)> = ids
            .iter()
            .map(|id| {
                let busy = self.busy(id);
                let (token, receiver) = self.register(id);
                if ask(id) {
                    (id.clone(), Some((token, receiver)), busy)
                } else {
                    self.forget(id, token);
                    (id.clone(), None, busy)
                }
            })
            .collect();
        asked
            .into_iter()
            .map(|(id, waiting, busy)| {
                let Some((token, receiver)) = waiting else {
                    return (id, Asked::NoWindow);
                };
                let left = deadline.saturating_duration_since(Instant::now());
                let result = match receiver.recv_timeout(left) {
                    Ok(reply) => Asked::Answered(reply),
                    Err(_) if busy || self.busy(&id) => {
                        self.keep_waiting(&receiver, &id, started, timeout)
                    }
                    Err(_) => Asked::NoAnswer,
                };
                self.forget(&id, token);
                (id, result)
            })
            .collect()
    }

    #[cfg(test)]
    fn waiting(&self) -> usize {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.1.values().map(Vec::len).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const SHORT: Duration = Duration::from_millis(50);
    const LONG: Duration = Duration::from_secs(5);

    #[test]
    fn an_answer_given_while_being_asked_is_not_lost() {
        // The note may answer before `ask` even returns; registering first keeps that answer.
        let replies = Replies::default();
        let asked = replies.ask(
            "a",
            |id| {
                assert_eq!(replies.answer(id, NoteReply::Saved), 1);
                true
            },
            SHORT,
        );
        assert_eq!(asked, Asked::Answered(NoteReply::Saved));
        assert_eq!(replies.waiting(), 0);
    }

    #[test]
    fn the_wait_ends_with_the_answer_from_another_thread() {
        let replies = Arc::new(Replies::default());
        let note = {
            let replies = replies.clone();
            std::thread::spawn(move || {
                // The note saves, then deletes itself and reports its trash entry.
                while replies.answer("a", NoteReply::Deleted) == 0 {
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
        };
        let started = Instant::now();
        let asked = replies.ask("a", |_| true, LONG);
        note.join().unwrap();
        assert_eq!(asked, Asked::Answered(NoteReply::Deleted));
        assert!(started.elapsed() < LONG);
    }

    /// Quitting and taking a sticky note back ask with a short timeout; a window that is still
    /// recognizing speech is waited for, and never counts as merely silent (ADR 0049).
    #[test]
    fn a_window_that_is_dictating_is_waited_for() {
        let replies = Arc::new(Replies::default());
        replies.be_patient(LONG, |id| id == "a");
        let note = {
            let replies = replies.clone();
            std::thread::spawn(move || {
                std::thread::sleep(SHORT * 4);
                replies.answer("a", NoteReply::Saved)
            })
        };
        let asked = replies.ask("a", |_| true, SHORT);
        assert_eq!(note.join().unwrap(), 1);
        assert_eq!(asked, Asked::Answered(NoteReply::Saved));
    }

    #[test]
    fn a_dictation_that_never_answers_keeps_the_app_and_the_sticky_note() {
        let replies = Replies::default();
        replies.be_patient(SHORT * 4, |id| id == "a");
        // As `return_sticky`, which closes the window unless the answer is `NotSaved`.
        let asked = replies.ask("a", |_| true, SHORT);
        assert_eq!(asked, Asked::Answered(NoteReply::NotSaved));
        // As "Quit": the app stays; a window that is not dictating does not block it.
        let ids = ["a".to_owned(), "b".to_owned()];
        let results = replies.ask_all(&ids, |_| true, SHORT);
        assert_eq!(
            quit_step(results, None, Instant::now()),
            QuitStep::Stay(vec!["a".to_owned()])
        );
        assert_eq!(replies.waiting(), 0);
    }

    /// ADR 0049: a text still waiting for a silent window refuses the first try. A try that was
    /// started before that refusal has not seen it, and after 10 seconds it is a new first one.
    #[test]
    fn only_a_try_that_follows_the_refusal_goes_through() {
        let replies = Replies::default();
        replies.guard_texts(|id| id == "a");
        let refusal = Asked::Answered(NoteReply::NotSaved);
        let before = Instant::now();
        let silent = |started| replies.hold_back("a", Asked::NoAnswer, started);
        assert_eq!(silent(before), refusal);
        assert_eq!(silent(before), refusal, "a second click while asked");
        assert_eq!(silent(Instant::now()), Asked::NoAnswer);
        assert_eq!(silent(Instant::now() + QUIT_ANYWAY_WITHIN), refusal);
    }

    #[test]
    fn a_note_without_a_window_is_not_waited_for() {
        let replies = Replies::default();
        let started = Instant::now();
        assert_eq!(replies.ask("a", |_| false, LONG), Asked::NoWindow);
        assert!(started.elapsed() < LONG);
        assert_eq!(replies.waiting(), 0);
    }

    #[test]
    fn a_silent_note_times_out_and_leaves_nothing_behind() {
        let replies = Replies::default();
        assert_eq!(replies.ask("a", |_| true, SHORT), Asked::NoAnswer);
        assert_eq!(replies.waiting(), 0);
        // A late answer reaches nobody.
        assert_eq!(replies.answer("a", NoteReply::Saved), 0);
    }

    #[test]
    fn asking_all_shares_one_deadline_and_keeps_the_order() {
        let replies = Replies::default();
        let ids: Vec<String> = ["a", "b", "c"].map(String::from).into();
        let started = Instant::now();
        let results = replies.ask_all(
            &ids,
            |id| match id {
                "a" => {
                    replies.answer(id, NoteReply::Saved);
                    true
                }
                "b" => true,
                _ => false,
            },
            Duration::from_millis(200),
        );
        assert_eq!(
            results,
            vec![
                ("a".to_owned(), Asked::Answered(NoteReply::Saved)),
                ("b".to_owned(), Asked::NoAnswer),
                ("c".to_owned(), Asked::NoWindow),
            ]
        );
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn deleting_goes_ahead_only_when_no_unsaved_text_is_known() {
        assert_eq!(
            delete_step(Asked::Answered(NoteReply::Deleted)),
            DeleteStep::Done
        );
        assert_eq!(
            delete_step(Asked::Answered(NoteReply::NotSaved)),
            DeleteStep::Refuse
        );
        assert_eq!(
            delete_step(Asked::Answered(NoteReply::Saved)),
            DeleteStep::DeleteHere
        );
        assert_eq!(delete_step(Asked::NoWindow), DeleteStep::DeleteHere);
        assert_eq!(delete_step(Asked::NoAnswer), DeleteStep::DeleteHere);
    }

    fn failed() -> Vec<(String, Asked)> {
        vec![
            ("a".to_owned(), Asked::Answered(NoteReply::NotSaved)),
            ("b".to_owned(), Asked::Answered(NoteReply::Saved)),
            ("c".to_owned(), Asked::Answered(NoteReply::NotSaved)),
        ]
    }

    #[test]
    fn quitting_stays_open_for_every_note_that_could_not_save() {
        let now = Instant::now();
        let all_fine = vec![
            ("a".to_owned(), Asked::Answered(NoteReply::Saved)),
            ("b".to_owned(), Asked::NoWindow),
            ("c".to_owned(), Asked::NoAnswer),
        ];
        assert_eq!(quit_step(all_fine, None, now), QuitStep::Quit);
        assert_eq!(quit_step(Vec::new(), None, now), QuitStep::Quit);
        assert_eq!(
            quit_step(failed(), None, now),
            QuitStep::Stay(vec!["a".to_owned(), "c".to_owned()])
        );
    }

    /// ADR 0014: an update ends the app through its installer, with no second chance. Only notes
    /// that are known to be on disk (or have no window) let it go ahead; a note that did not
    /// answer in time may still hold text, so it holds the update back as one that failed does.
    #[test]
    fn an_update_waits_for_every_note_not_known_to_be_saved() {
        let all_saved = vec![
            ("a".to_owned(), Asked::Answered(NoteReply::Saved)),
            ("b".to_owned(), Asked::NoWindow),
            ("c".to_owned(), Asked::Answered(NoteReply::Deleted)),
        ];
        assert_eq!(update_step(all_saved), QuitStep::Quit);
        assert_eq!(update_step(Vec::new()), QuitStep::Quit);
        let silent = vec![
            ("a".to_owned(), Asked::Answered(NoteReply::Saved)),
            ("b".to_owned(), Asked::NoAnswer),
        ];
        assert_eq!(update_step(silent), QuitStep::Stay(vec!["b".to_owned()]));
        let mixed = vec![
            ("a".to_owned(), Asked::Answered(NoteReply::NotSaved)),
            ("b".to_owned(), Asked::NoWindow),
            ("c".to_owned(), Asked::NoAnswer),
        ];
        assert_eq!(
            update_step(mixed),
            QuitStep::Stay(vec!["a".to_owned(), "c".to_owned()])
        );
    }

    #[test]
    fn a_window_built_anew_gets_its_first_try_again() {
        let unanswered = Unanswered::default();
        let now = Instant::now();
        assert!(!unanswered.may_discard("a", &Asked::NoAnswer, now));
        assert!(unanswered.may_discard("a", &Asked::NoAnswer, now));
        unanswered.forget("a");
        assert!(!unanswered.may_discard("a", &Asked::NoAnswer, now));
    }

    #[test]
    fn quitting_again_soon_after_staying_open_quits_anyway() {
        let refused = Instant::now();
        let soon = refused + QUIT_ANYWAY_WITHIN - Duration::from_millis(1);
        assert_eq!(quit_step(failed(), Some(refused), soon), QuitStep::Quit);
        // Chosen before the refusal, answered after it: not "again".
        let before = refused - Duration::from_millis(1);
        assert!(matches!(
            quit_step(failed(), Some(refused), before),
            QuitStep::Stay(_)
        ));
        // Later, it is a new attempt that stays open again.
        let late = refused + QUIT_ANYWAY_WITHIN;
        assert!(matches!(
            quit_step(failed(), Some(refused), late),
            QuitStep::Stay(_)
        ));
    }

    #[test]
    fn the_quit_memory_keeps_the_last_refusal() {
        let memory = QuitMemory::default();
        assert_eq!(memory.refused_at(), None);
        let first = Instant::now();
        memory.refused(first);
        let second = first + Duration::from_secs(20);
        memory.refused(second);
        assert_eq!(memory.refused_at(), Some(second));
    }
    #[test]
    fn a_window_is_destroyed_only_after_saving_or_a_second_unanswered_try() {
        let unanswered = Unanswered::default();
        let now = Instant::now();
        let ask = |id: &str, asked: Asked, at| unanswered.may_discard(id, &asked, at);
        assert!(ask("a", Asked::NoWindow, now));
        assert!(ask("a", Asked::Answered(NoteReply::Saved), now));
        assert!(!ask("a", Asked::Answered(NoteReply::NotSaved), now));
        assert!(!ask("a", Asked::Answered(NoteReply::NotSaved), now));
        assert!(!ask("a", Asked::NoAnswer, now));
        assert!(!ask("b", Asked::NoAnswer, now), "each window for itself");
        assert!(ask("a", Asked::NoAnswer, now + QUIT_ANYWAY_WITHIN));
        assert!(
            ask("a", Asked::NoAnswer, now + QUIT_ANYWAY_WITHIN),
            "a third try, another tab having stopped the second"
        );
        let late = now + QUIT_ANYWAY_WITHIN * 3;
        assert!(!ask("b", Asked::NoAnswer, late), "too long ago");
    }
}
