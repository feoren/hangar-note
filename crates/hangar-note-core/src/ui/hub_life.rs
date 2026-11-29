//! The life of the notes area's window. Closing it hides it while the tray icon exists; a notes
//! area that stays hidden for [`HUB_CLOSE_AFTER`] saves and then really closes, so its WebView no
//! longer holds memory. The next "All notes" builds it anew.
//!
//! ```text
//! Absent --built/shown--> Open --hidden--> Hidden --due--> Saving --saved--> Closing --destroyed--> Absent
//!                          ^                 |               |                  |
//!                          +-----shown-------+------shown----+                  +--shown: reopen after destroyed
//!                                                            +--not saved--> Hidden (again)
//! ```
//!
//! Every hiding carries a token of its own, so a timer of an earlier hiding never closes a notes
//! area that was shown and hidden again meanwhile. While closing, the window still exists for a
//! moment (the destroy goes through the event loop): showing it then would show a window about to
//! go, so the request waits and the notes area is built anew once it is gone.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::fsio::lock;
use crate::replies::{Asked, NoteReply};

/// How long a hidden notes area stays before it closes for real.
pub const HUB_CLOSE_AFTER: Duration = Duration::from_secs(5 * 60);
/// A close whose window never reported its end is taken as failed after this: showing then shows
/// whatever window is left rather than waiting for ever.
pub const CLOSING_LIMIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubPhase {
    /// No window.
    Absent,
    /// The window exists and is not hidden by closing (shown or minimized).
    Open,
    /// Hidden by closing; `token` names this hiding.
    Hidden { token: u64 },
    /// Asked to save before it closes for real.
    Saving { token: u64 },
    /// The destroy is on its way. `reopen`: "All notes" was asked for meanwhile.
    Closing { reopen: bool, since: Instant },
}

/// What showing the notes area does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowStep {
    /// Show (or build) the window.
    Show,
    /// The window is about to go; it is built anew once it has gone.
    Wait,
}

/// What a finished save before closing leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavedStep {
    /// Everything is on disk: destroy the window.
    Destroy,
    /// Something might be lost: stay hidden and try again after the next wait (`token`).
    Wait { token: u64 },
    /// The notes area was shown (or closed) meanwhile: nothing to do.
    Ignore,
}

/// What the end of the window leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoneStep {
    /// "All notes" was asked for while it closed: build it now.
    Reopen,
    Nothing,
}

/// The phase and the token counter; pure, so every transition is testable with made-up instants.
#[derive(Debug, Clone)]
pub struct HubCycle {
    phase: HubPhase,
    tokens: u64,
}

impl Default for HubCycle {
    fn default() -> Self {
        Self {
            phase: HubPhase::Absent,
            tokens: 0,
        }
    }
}

impl HubCycle {
    pub fn phase(&self) -> HubPhase {
        self.phase
    }

    fn hide(&mut self) -> u64 {
        self.tokens += 1;
        self.phase = HubPhase::Hidden { token: self.tokens };
        self.tokens
    }

    /// The window is to be shown or built (`open_hub`, `show_and_focus`, the fallback timer).
    pub fn shown(&mut self, now: Instant) -> ShowStep {
        match self.phase {
            HubPhase::Closing { since, .. }
                if now.saturating_duration_since(since) < CLOSING_LIMIT =>
            {
                self.phase = HubPhase::Closing {
                    reopen: true,
                    since,
                };
                ShowStep::Wait
            }
            _ => {
                self.phase = HubPhase::Open;
                ShowStep::Show
            }
        }
    }

    /// The window was hidden by closing; the token for its timer, `None` when there is no window
    /// to wait for.
    pub fn hidden(&mut self) -> Option<u64> {
        match self.phase {
            HubPhase::Open | HubPhase::Hidden { .. } | HubPhase::Saving { .. } => Some(self.hide()),
            HubPhase::Absent | HubPhase::Closing { .. } => None,
        }
    }

    /// The timer of hiding `token` ran out: `true` when the notes area is to save now.
    pub fn due(&mut self, token: u64) -> bool {
        if self.phase == (HubPhase::Hidden { token }) {
            self.phase = HubPhase::Saving { token };
            true
        } else {
            false
        }
    }

    /// The notes area answered the save of hiding `token` (or did not).
    pub fn saved(&mut self, token: u64, asked: &Asked, now: Instant) -> SavedStep {
        if self.phase != (HubPhase::Saving { token }) {
            return SavedStep::Ignore;
        }
        match asked {
            Asked::Answered(NoteReply::Saved) | Asked::NoWindow => {
                self.phase = HubPhase::Closing {
                    reopen: false,
                    since: now,
                };
                SavedStep::Destroy
            }
            // A text that could not be saved, or a view that did not answer: closing could lose
            // it, so the notes area stays hidden and asks again later.
            Asked::Answered(NoteReply::NotSaved | NoteReply::Deleted) | Asked::NoAnswer => {
                SavedStep::Wait { token: self.hide() }
            }
        }
    }

    /// The destroy could not be sent: the window stays, hidden; the token of the next wait, and
    /// whether it is to be shown at once because "All notes" was asked for meanwhile.
    pub fn destroy_failed(&mut self) -> (u64, bool) {
        let reopen = matches!(self.phase, HubPhase::Closing { reopen: true, .. });
        let token = self.hide();
        (token, reopen)
    }

    /// The window is gone, however it went.
    pub fn gone(&mut self) -> GoneStep {
        let step = match self.phase {
            HubPhase::Closing { reopen: true, .. } => GoneStep::Reopen,
            _ => GoneStep::Nothing,
        };
        self.phase = HubPhase::Absent;
        step
    }
}

/// The cycle shared by the window events, the timer and the commands.
#[derive(Debug, Default)]
pub struct HubLife {
    cycle: Mutex<HubCycle>,
}

impl HubLife {
    /// Runs one transition under the lock. Never call Tauri from `step`: the lock is also taken
    /// on the main thread.
    pub fn with<T>(&self, step: impl FnOnce(&mut HubCycle) -> T) -> T {
        step(&mut lock(&self.cycle))
    }
}

/// The one pending wait of the notes area: only the latest hiding counts, since an earlier token
/// is no longer due anyway ([`HubCycle::due`]). Pure, so it is tested with made-up instants.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Wait {
    pending: Option<(u64, Instant)>,
    stopped: bool,
}

/// What the waiting thread does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitStep {
    /// The wait of this token ran out; it is no longer pending.
    Fire(u64),
    /// Sleep at most this long, or until the wait changes.
    Sleep(Duration),
    /// Nothing pending: sleep until something is.
    Idle,
    /// The timer was dropped: end the thread.
    Stop,
}

impl Wait {
    /// Waits for `token` until `at`, in place of whatever was pending.
    pub fn arm(&mut self, token: u64, at: Instant) {
        self.pending = Some((token, at));
    }

    pub fn cancel(&mut self) {
        self.pending = None;
    }

    pub fn step(&mut self, now: Instant) -> WaitStep {
        match self.pending {
            _ if self.stopped => WaitStep::Stop,
            None => WaitStep::Idle,
            Some((token, at)) if now >= at => {
                self.pending = None;
                WaitStep::Fire(token)
            }
            Some((_, at)) => WaitStep::Sleep(at.saturating_duration_since(now)),
        }
    }
}

type Shared = Arc<(Mutex<Wait>, Condvar)>;

/// One thread for every wait of the notes area, instead of one sleeping thread per hiding. A new
/// hiding replaces the pending wait; a wait of a notes area shown meanwhile fires into nothing
/// ([`HubCycle::due`]). `due` gets the token whose wait ran out, on that thread and without any
/// lock held.
#[derive(Debug)]
pub struct HubTimer {
    shared: Shared,
    close_after: Duration,
}

impl HubTimer {
    pub fn start(
        close_after: Duration,
        due: impl Fn(u64) + Send + 'static,
    ) -> std::io::Result<Self> {
        let shared: Shared = Arc::new((Mutex::new(Wait::default()), Condvar::new()));
        let waiting = shared.clone();
        std::thread::Builder::new()
            .name("hub-close".into())
            .spawn(move || run_waits(&waiting, due))?;
        Ok(Self {
            shared,
            close_after,
        })
    }

    pub fn close_after(&self) -> Duration {
        self.close_after
    }

    /// The notes area was hidden as `token`: its wait starts now.
    pub fn arm(&self, token: u64) {
        let (wait, changed) = &*self.shared;
        lock(wait).arm(token, Instant::now() + self.close_after);
        changed.notify_one();
    }

    /// Drops the pending wait. The app does not call it on showing: outside the cycle's lock it
    /// could drop the wait of a hiding that came in between.
    pub fn cancel(&self) {
        let (wait, changed) = &*self.shared;
        lock(wait).cancel();
        changed.notify_one();
    }
}

impl Drop for HubTimer {
    fn drop(&mut self) {
        let (wait, changed) = &*self.shared;
        lock(wait).stopped = true;
        changed.notify_one();
    }
}

fn run_waits(shared: &Shared, due: impl Fn(u64)) {
    let (wait, changed) = &**shared;
    let mut guard = lock(wait);
    loop {
        match guard.step(Instant::now()) {
            WaitStep::Stop => return,
            WaitStep::Fire(token) => {
                drop(guard);
                due(token);
                guard = lock(wait);
            }
            WaitStep::Sleep(left) => {
                guard = changed
                    .wait_timeout(guard, left)
                    .map_or_else(|poisoned| poisoned.into_inner().0, |(guard, _)| guard);
            }
            WaitStep::Idle => {
                guard = changed
                    .wait(guard)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> HubCycle {
        let mut cycle = HubCycle::default();
        assert_eq!(cycle.shown(Instant::now()), ShowStep::Show);
        assert_eq!(cycle.phase(), HubPhase::Open);
        cycle
    }

    #[test]
    fn a_hidden_notes_area_saves_and_closes_once_its_wait_ran_out() {
        let now = Instant::now();
        let mut cycle = open();
        let token = cycle.hidden().unwrap();
        assert_eq!(cycle.phase(), HubPhase::Hidden { token });
        assert!(cycle.due(token));
        assert_eq!(cycle.phase(), HubPhase::Saving { token });
        assert_eq!(
            cycle.saved(token, &Asked::Answered(NoteReply::Saved), now),
            SavedStep::Destroy
        );
        assert!(matches!(
            cycle.phase(),
            HubPhase::Closing { reopen: false, .. }
        ));
        assert_eq!(cycle.gone(), GoneStep::Nothing);
        assert_eq!(cycle.phase(), HubPhase::Absent);
        // A view that is already gone has nothing unsaved either.
        let mut cycle = open();
        let token = cycle.hidden().unwrap();
        assert!(cycle.due(token));
        assert_eq!(
            cycle.saved(token, &Asked::NoWindow, now),
            SavedStep::Destroy
        );
    }

    #[test]
    fn showing_it_again_stops_the_wait() {
        let now = Instant::now();
        let mut cycle = open();
        let first = cycle.hidden().unwrap();
        assert_eq!(cycle.shown(now), ShowStep::Show);
        assert!(!cycle.due(first));
        assert_eq!(cycle.phase(), HubPhase::Open);
        // Hidden again: only the new wait counts.
        let second = cycle.hidden().unwrap();
        assert_ne!(first, second);
        assert!(!cycle.due(first));
        assert!(cycle.due(second));
        // Shown while it saves: the answer no longer closes it.
        assert_eq!(cycle.shown(now), ShowStep::Show);
        assert_eq!(
            cycle.saved(second, &Asked::Answered(NoteReply::Saved), now),
            SavedStep::Ignore
        );
        assert_eq!(cycle.phase(), HubPhase::Open);
    }

    #[test]
    fn a_failed_or_missing_save_keeps_it_hidden_and_waits_again() {
        let now = Instant::now();
        for asked in [Asked::Answered(NoteReply::NotSaved), Asked::NoAnswer] {
            let mut cycle = open();
            let token = cycle.hidden().unwrap();
            assert!(cycle.due(token));
            let SavedStep::Wait { token: next } = cycle.saved(token, &asked, now) else {
                panic!("{asked:?} closed the notes area");
            };
            assert_ne!(next, token);
            assert_eq!(cycle.phase(), HubPhase::Hidden { token: next });
            assert!(!cycle.due(token));
            assert!(cycle.due(next));
        }
    }

    #[test]
    fn asked_for_while_it_closes_it_is_built_anew_once_gone() {
        let now = Instant::now();
        let mut cycle = open();
        let token = cycle.hidden().unwrap();
        assert!(cycle.due(token));
        assert_eq!(
            cycle.saved(token, &Asked::Answered(NoteReply::Saved), now),
            SavedStep::Destroy
        );
        // The window still exists for a moment; it is not shown.
        assert_eq!(cycle.shown(now + Duration::from_millis(10)), ShowStep::Wait);
        assert_eq!(cycle.hidden(), None);
        assert_eq!(cycle.gone(), GoneStep::Reopen);
        assert_eq!(cycle.phase(), HubPhase::Absent);
        assert_eq!(cycle.shown(now), ShowStep::Show);
    }

    #[test]
    fn a_close_that_never_ends_does_not_block_showing() {
        let now = Instant::now();
        let mut cycle = open();
        let token = cycle.hidden().unwrap();
        assert!(cycle.due(token));
        cycle.saved(token, &Asked::Answered(NoteReply::Saved), now);
        assert_eq!(cycle.shown(now + CLOSING_LIMIT), ShowStep::Show);
        assert_eq!(cycle.phase(), HubPhase::Open);
    }

    #[test]
    fn a_failed_destroy_keeps_the_window_hidden_or_shows_it_when_asked() {
        let now = Instant::now();
        let mut cycle = open();
        let token = cycle.hidden().unwrap();
        assert!(cycle.due(token));
        cycle.saved(token, &Asked::Answered(NoteReply::Saved), now);
        let (next, reopen) = cycle.destroy_failed();
        assert!(!reopen);
        assert_eq!(cycle.phase(), HubPhase::Hidden { token: next });

        assert!(cycle.due(next));
        cycle.saved(next, &Asked::Answered(NoteReply::Saved), now);
        assert_eq!(cycle.shown(now), ShowStep::Wait);
        let (_, reopen) = cycle.destroy_failed();
        assert!(reopen);
    }

    #[test]
    fn a_window_that_ends_otherwise_leaves_nothing_behind() {
        // Closed without a tray icon, or by quitting.
        let mut cycle = open();
        assert_eq!(cycle.gone(), GoneStep::Nothing);
        assert_eq!(cycle.phase(), HubPhase::Absent);
        assert_eq!(cycle.hidden(), None);
        let mut cycle = open();
        let token = cycle.hidden().unwrap();
        assert_eq!(cycle.gone(), GoneStep::Nothing);
        assert!(!cycle.due(token));
    }

    #[test]
    fn the_shared_life_runs_transitions_under_its_lock() {
        let life = HubLife::default();
        assert_eq!(
            life.with(|cycle| cycle.shown(Instant::now())),
            ShowStep::Show
        );
        assert_eq!(life.with(|cycle| cycle.phase()), HubPhase::Open);
    }

    #[test]
    fn only_the_latest_wait_is_pending_and_fires_once() {
        let now = Instant::now();
        let mut wait = Wait::default();
        assert_eq!(wait.step(now), WaitStep::Idle);
        wait.arm(1, now + Duration::from_secs(300));
        // Hidden again: the new wait replaces the old one.
        wait.arm(2, now + Duration::from_secs(400));
        assert_eq!(
            wait.step(now + Duration::from_secs(350)),
            WaitStep::Sleep(Duration::from_secs(50))
        );
        assert_eq!(wait.step(now + Duration::from_secs(400)), WaitStep::Fire(2));
        assert_eq!(wait.step(now + Duration::from_secs(500)), WaitStep::Idle);
        // Shown before it ran out: nothing fires.
        wait.arm(3, now);
        wait.cancel();
        assert_eq!(wait.step(now + Duration::from_secs(900)), WaitStep::Idle);
        wait.stopped = true;
        assert_eq!(wait.step(now), WaitStep::Stop);
    }

    #[test]
    fn one_thread_hands_out_the_tokens_whose_wait_ran_out() {
        let (sender, fired) = std::sync::mpsc::channel();
        let timer = HubTimer::start(Duration::from_millis(30), move |token| {
            let _ = sender.send(token);
        })
        .unwrap();
        assert_eq!(timer.close_after(), Duration::from_millis(30));
        timer.arm(1);
        timer.arm(2);
        assert_eq!(fired.recv_timeout(Duration::from_secs(5)), Ok(2));
        timer.arm(3);
        timer.cancel();
        timer.arm(4);
        assert_eq!(fired.recv_timeout(Duration::from_secs(5)), Ok(4));
        // Neither the replaced nor the cancelled wait fires afterwards.
        assert!(fired.recv_timeout(Duration::from_millis(150)).is_err());
        drop(timer);
    }
}
