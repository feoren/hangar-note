//! Debounced saving of a note (ADR 0001): [`SAVE_DELAY_MS`] after the last keystroke, and at once
//! on blur or close. At most one write runs at a time; text typed meanwhile is written right
//! after, so the last version always reaches the disk and never an older one after a newer one.
//! Ported from `src/saver.ts`.
//!
//! The frontend's saver owns a timer and awaits the write. This one is the same rules as a state
//! machine without threads or a clock of its own, so the window drives it from its message loop:
//! [`Saver::deadline`] says when to call [`Saver::due`], every call that returns a text starts a
//! write of exactly that text, and the end of that write is reported with [`Saver::finished`],
//! which may hand over the next text at once.

pub const SAVE_DELAY_MS: u64 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveState {
    Saved,
    Pending,
    Saving,
    Failed,
}

#[derive(Debug, Clone)]
pub struct Saver {
    delay: u64,
    pending: Option<String>,
    deadline: Option<u64>,
    writing: bool,
    /// A flush came while a write ran: should that write fail, the flush tries once more, as the
    /// frontend's `flush` runs again after the write it waited for.
    retry_on_failure: bool,
    disposed: bool,
    state: SaveState,
}

impl Default for Saver {
    fn default() -> Self {
        Self::new(SAVE_DELAY_MS)
    }
}

impl Saver {
    pub fn new(delay_ms: u64) -> Self {
        Self {
            delay: delay_ms,
            pending: None,
            deadline: None,
            writing: false,
            retry_on_failure: false,
            disposed: false,
            state: SaveState::Saved,
        }
    }

    pub fn state(&self) -> SaveState {
        self.state
    }

    /// When [`Saver::due`] should be called, in the clock of `change`; `None` while nothing waits.
    pub fn deadline(&self) -> Option<u64> {
        self.deadline
    }

    /// Everything typed so far is on disk and no write runs: what the frontend's `flush` resolves
    /// with once its writes are done.
    pub fn is_saved(&self) -> bool {
        self.pending.is_none() && !self.writing
    }

    /// The text changed at `now` (milliseconds): write it after the quiet time.
    pub fn change(&mut self, text: impl Into<String>, now: u64) {
        if self.disposed {
            return;
        }
        self.pending = Some(text.into());
        self.state = SaveState::Pending;
        self.deadline = Some(now.saturating_add(self.delay));
    }

    /// The timer at `now`: the text to write when the quiet time is over and no write runs.
    pub fn due(&mut self, now: u64) -> Option<String> {
        if self.deadline.is_none_or(|deadline| now < deadline) {
            return None;
        }
        self.deadline = None;
        self.start()
    }

    /// Write a pending change now: the text to write, or `None` while a write runs (it continues
    /// with the newer text when it ends) or nothing waits.
    pub fn flush(&mut self) -> Option<String> {
        self.deadline = None;
        if self.writing {
            self.retry_on_failure = true;
            return None;
        }
        self.start()
    }

    /// The write handed out last ended (`ok`): the next text to write at once, if any. A failed
    /// write keeps its text for the next try, unless newer text replaced it meanwhile.
    pub fn finished(&mut self, text: String, ok: bool) -> Option<String> {
        self.writing = false;
        if ok {
            if self.pending.is_none() {
                self.state = SaveState::Saved;
                self.retry_on_failure = false;
                return None;
            }
            return self.start();
        }
        if self.pending.is_none() {
            self.pending = Some(text);
        }
        self.state = SaveState::Failed;
        if std::mem::take(&mut self.retry_on_failure) {
            return self.start();
        }
        None
    }

    /// Stop the timer; nothing pending is written any more.
    pub fn dispose(&mut self) {
        self.disposed = true;
        self.deadline = None;
    }

    /// Forget the pending text without writing it (the person chose to reload the note); later
    /// changes are saved as usual.
    pub fn discard(&mut self) {
        self.pending = None;
        self.deadline = None;
    }

    /// The note was read anew after a refused save and shows the file as it is: the pending
    /// text goes ([`Saver::discard`]) and the state is "saved" again, as the Tauri window sets
    /// its own state after `reloadChanged`. A write still running reports its end as before.
    pub fn reloaded(&mut self) {
        self.discard();
        self.retry_on_failure = false;
        if !self.writing {
            self.state = SaveState::Saved;
        }
    }

    fn start(&mut self) -> Option<String> {
        if self.writing || self.disposed {
            return None;
        }
        let text = self.pending.take()?;
        self.writing = true;
        self.state = SaveState::Saving;
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `src/saver.test.ts`, one test per `it`, same inputs and expectations. The fake
    //! timers become the `now` passed in, an awaited write becomes a `finished` call.
    use super::*;

    // saver.test.ts: "writes the last text once, 500 ms after the last keystroke".
    #[test]
    fn writes_the_last_text_once_500_ms_after_the_last_keystroke() {
        let mut saver = Saver::default();
        saver.change("a", 0);
        assert_eq!(saver.due(300), None);
        saver.change("ab", 300);
        assert_eq!(saver.due(300 + SAVE_DELAY_MS - 1), None);
        let text = saver.due(300 + SAVE_DELAY_MS);
        assert_eq!(text.as_deref(), Some("ab"));
        assert_eq!(saver.finished("ab".into(), true), None);
        assert_eq!(saver.due(300 + 3 * SAVE_DELAY_MS), None);
    }

    // "writes at once on flush and not again afterwards".
    #[test]
    fn writes_at_once_on_flush_and_not_again_afterwards() {
        let mut saver = Saver::default();
        saver.change("typed", 0);
        let text = saver.flush();
        assert_eq!(text.as_deref(), Some("typed"));
        assert_eq!(saver.finished("typed".into(), true), None);
        assert!(saver.is_saved());
        assert_eq!(saver.due(SAVE_DELAY_MS * 2), None);
        // Nothing pending: nothing to write.
        assert_eq!(saver.flush(), None);
        assert!(saver.is_saved());
    }

    // "never writes an older text after a newer one".
    #[test]
    fn never_writes_an_older_text_after_a_newer_one() {
        let mut saver = Saver::default();
        let mut written = Vec::new();
        saver.change("one", 0);
        let first = saver.flush().unwrap();
        // Typed while the first write runs.
        saver.change("one two", 1);
        assert_eq!(saver.flush(), None);
        written.push(first.clone());
        let second = saver.finished(first, true).unwrap();
        written.push(second.clone());
        assert_eq!(saver.finished(second, true), None);
        assert_eq!(written, ["one", "one two"]);
        assert!(saver.is_saved());
    }

    // "keeps the text after a failed write for the next attempt".
    #[test]
    fn keeps_the_text_after_a_failed_write_for_the_next_attempt() {
        let mut saver = Saver::default();
        saver.change("keep me", 0);
        let text = saver.flush().unwrap();
        assert_eq!(saver.finished(text, false), None);
        // `false` tells the note window not to close: the text is not on disk yet.
        assert!(!saver.is_saved());
        assert_eq!(saver.state(), SaveState::Failed);
        let again = saver.flush().unwrap();
        assert_eq!(again, "keep me");
        assert_eq!(saver.finished(again, true), None);
        assert!(saver.is_saved());
        assert_eq!(saver.state(), SaveState::Saved);
    }

    // "stops after dispose".
    #[test]
    fn stops_after_dispose() {
        let mut saver = Saver::default();
        saver.change("x", 0);
        saver.dispose();
        assert_eq!(saver.due(SAVE_DELAY_MS * 2), None);
        saver.change("y", SAVE_DELAY_MS * 2);
        assert_eq!(saver.flush(), None);
    }

    // "forgets a pending text on discard and saves what is typed after it".
    #[test]
    fn forgets_a_pending_text_on_discard_and_saves_what_is_typed_after_it() {
        let mut saver = Saver::default();
        saver.change("refused", 0);
        saver.discard();
        assert_eq!(saver.due(SAVE_DELAY_MS * 2), None);
        assert_eq!(saver.flush(), None);
        assert!(saver.is_saved());
        saver.change("after reload", SAVE_DELAY_MS * 2);
        assert_eq!(saver.flush().as_deref(), Some("after reload"));
    }

    // Beyond the Vitest cases: after "Discard and reload" the note counts as saved, so closing
    // it closes.
    #[test]
    fn a_reload_after_a_refused_save_leaves_the_note_saved() {
        let mut saver = Saver::default();
        saver.change("refused", 0);
        let text = saver.due(SAVE_DELAY_MS).unwrap();
        assert_eq!(saver.finished(text, false), None);
        assert_eq!(saver.state(), SaveState::Failed);
        saver.reloaded();
        assert_eq!(saver.state(), SaveState::Saved);
        assert!(saver.is_saved());
        assert_eq!(saver.flush(), None);
        saver.change("after reload", SAVE_DELAY_MS * 2);
        assert_eq!(saver.flush().as_deref(), Some("after reload"));
    }

    // Beyond the Vitest cases: a flush during a write that fails tries once more, as the
    // frontend's flush runs again after the write it awaited; a second failure stops.
    #[test]
    fn a_flush_during_a_failing_write_tries_once_more() {
        let mut saver = Saver::default();
        saver.change("a", 0);
        let text = saver.due(SAVE_DELAY_MS).unwrap();
        assert_eq!(saver.state(), SaveState::Saving);
        assert_eq!(saver.flush(), None);
        let retry = saver.finished(text, false).unwrap();
        assert_eq!(retry, "a");
        assert_eq!(saver.finished(retry, false), None);
        assert_eq!(saver.state(), SaveState::Failed);
        assert!(!saver.is_saved());
    }
}
