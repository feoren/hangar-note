//! Whether the locked notes are open, and the only place that holds their key (ADR 0053, "Lock
//! state"). Pure transitions with a clock handed in; one [`LockState`] for the app, behind a
//! mutex.
//!
//! Locking happens in two steps. [`LockState::lock`] (or the time limit) ends the session at once
//! and asks the views for their last characters; [`LockState::finish`] seals whatever text there
//! is and drops the key, after [`LockReason::handover_ms`] at the latest and whatever sealing or
//! the disk do. There is no way for the key to stay.
//!
//! **No disk under the mutex.** Locking has to get at the state at once, whatever a slow or lost
//! drive does. So whoever needs the key first reads the files without it
//! ([`super::LockedStore::fetch`], [`super::LockedStore::files`]), opens them with
//! [`LockState::keys`], a list batch by batch, and writes what it sealed after letting go of the
//! mutex. Each time the session is checked again. A view being covered must not wait for the
//! mutex either: cover first, then call [`LockState::lock`].
//!
//! `K` is the key, `V` what a view holds: the note it shows and its latest draft.

use std::collections::BTreeMap;

/// How long the views may take to hand over what was typed last.
pub const HANDOVER_MS: u64 = 2_000;
/// The same before standby: Windows waits about two seconds in all, and sealing and writing have
/// to fit in as well.
pub const STANDBY_HANDOVER_MS: u64 = 250;
/// The same before Windows ends: it calls a program that takes five seconds hung.
pub const ENDING_HANDOVER_MS: u64 = 1_000;

/// A moment on both clocks. A computer that slept, or a clock that somebody turned back, moves
/// only one of them; the one that says "later" counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    /// Milliseconds of a monotonic clock.
    pub monotonic: u64,
    /// Unix time in milliseconds.
    pub wall: u64,
}

impl Now {
    pub(super) fn since(self, earlier: Self) -> u64 {
        self.monotonic
            .saturating_sub(earlier.monotonic)
            .max(self.wall.saturating_sub(earlier.wall))
    }
}

/// After how much time without input the notes lock. There is no "never".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IdleLimit {
    One,
    #[default]
    Five,
    Fifteen,
}

impl IdleLimit {
    /// The setting's minutes; anything else is the default.
    pub fn from_minutes(minutes: u64) -> Self {
        match minutes {
            1 => Self::One,
            15 => Self::Fifteen,
            _ => Self::Five,
        }
    }

    pub const fn minutes(self) -> u64 {
        match self {
            Self::One => 1,
            Self::Five => 5,
            Self::Fifteen => 15,
        }
    }

    const fn millis(self) -> u64 {
        self.minutes() * 60_000
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockReason {
    /// "Lock now".
    Person,
    Idle,
    /// Windows locked, switched the user or lost the remote desktop.
    Session,
    Standby,
    /// The person signs out or Windows shuts down.
    Ending,
    Quit,
}

impl LockReason {
    /// How long the views may take. On standby and at the end of Windows wait for it inside the
    /// system's call: no timer runs any more once that has returned.
    pub const fn handover_ms(self) -> u64 {
        match self {
            Self::Standby => STANDBY_HANDOVER_MS,
            Self::Ending => ENDING_HANDOVER_MS,
            _ => HANDOVER_MS,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    Locked,
    Unlocking,
    Unlocked,
    Locking,
}

/// What the caller does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum Step {
    Nothing,
    /// Cover every view and ask it for its text, then call [`LockState::finish`] when told to,
    /// after [`LockReason::handover_ms`] at the latest.
    Cover(LockReason),
    /// Call [`LockState::finish`] now.
    Finish,
    /// It was only being unlocked: nothing was open, all is locked.
    Locked,
}

/// Why a call was refused. What it wanted to do is not done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("the notes are locked")]
    Locked,
    /// The call belongs to a session a lock has ended. A text in it cannot be sealed any more:
    /// say that the last characters may be missing.
    #[error("the notes were locked meanwhile")]
    Late,
    /// The time limit had passed: locking has begun with this call. Go on as after
    /// [`Step::Cover`].
    #[error("the notes lock after too much time without input")]
    Expired,
    #[error("the view holds no locked note")]
    UnknownView,
    /// The view still holds a note, and maybe its unsaved text: [`LockState::close_view`] first.
    #[error("the view already holds a locked note")]
    Taken,
}

/// What [`LockState::finish`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished<T> {
    /// What the caller made of the views' texts, with the key.
    pub sealed: T,
    /// Views that did not answer in time: to be destroyed, with the message that their last
    /// characters may be missing.
    pub unanswered: Vec<String>,
}

struct View<V> {
    content: V,
    /// Handed over its last text after the lock began.
    answered: bool,
}

enum State<K, V> {
    Locked,
    Unlocking,
    Unlocked {
        keys: K,
        last_input: Now,
        views: BTreeMap<String, View<V>>,
    },
    Locking {
        keys: K,
        since: Now,
        handover: u64,
        /// The session that ended; its views may still hand over.
        ended: u64,
        views: BTreeMap<String, View<V>>,
    },
}

pub struct LockState<K, V> {
    state: State<K, V>,
    /// One more with every unlock and every lock. Whatever carries an old number is late.
    session: u64,
    limit: IdleLimit,
}

/// Neither key nor text.
impl<K, V> std::fmt::Debug for LockState<K, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LockState")
            .field("phase", &self.phase())
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

impl<K, V> LockState<K, V> {
    pub fn new(limit: IdleLimit) -> Self {
        Self {
            state: State::Locked,
            session: 0,
            limit,
        }
    }

    pub fn phase(&self) -> Phase {
        match self.state {
            State::Locked => Phase::Locked,
            State::Unlocking => Phase::Unlocking,
            State::Unlocked { .. } => Phase::Unlocked,
            State::Locking { .. } => Phase::Locking,
        }
    }

    pub fn limit(&self) -> IdleLimit {
        self.limit
    }

    /// The session that is open now.
    pub fn open_session(&self) -> Option<u64> {
        matches!(self.state, State::Unlocked { .. }).then_some(self.session)
    }

    /// The setting changed; counts from the last input on.
    pub fn set_limit(&mut self, limit: IdleLimit) {
        self.limit = limit;
    }

    // ----- Unlocking -----------------------------------------------------------------------

    /// The person asked to unlock: the number the answer has to carry, `None` while something
    /// else is going on.
    pub fn begin_unlock(&mut self) -> Option<u64> {
        if !matches!(self.state, State::Locked) {
            return None;
        }
        self.session += 1;
        self.state = State::Unlocking;
        Some(self.session)
    }

    /// The key is there. Late, because the notes were locked while Hello still asked: the key is
    /// dropped and nothing opens.
    pub fn unlocked(&mut self, session: u64, keys: K, now: Now) -> Result<(), Refused> {
        if session != self.session || !matches!(self.state, State::Unlocking) {
            return Err(Refused::Late);
        }
        self.state = State::Unlocked {
            keys,
            last_input: now,
            views: BTreeMap::new(),
        };
        Ok(())
    }

    /// Cancelled, wrong code, no Hello.
    pub fn unlock_failed(&mut self, session: u64) {
        if session == self.session && matches!(self.state, State::Unlocking) {
            self.state = State::Locked;
        }
    }

    // ----- Unlocked ------------------------------------------------------------------------

    /// Before every use: the right session, and the limit not passed. The limit counts here and
    /// not only in [`Self::tick`], since a timer may run late, after standby above all.
    fn check(&mut self, session: u64, now: Now) -> Result<(), Refused> {
        match &self.state {
            State::Unlocked { last_input, .. } if session == self.session => {
                if now.since(*last_input) < self.limit.millis() {
                    return Ok(());
                }
                self.end_session(LockReason::Idle, now);
                Err(Refused::Expired)
            }
            State::Locked | State::Unlocking if session == self.session => Err(Refused::Locked),
            _ => Err(Refused::Late),
        }
    }

    /// The key, for opening bytes already read or sealing bytes to be written. Never touch a disk
    /// while the state's mutex is held (see the module's notes).
    pub fn keys(&mut self, session: u64, now: Now) -> Result<&K, Refused> {
        self.check(session, now)?;
        match &self.state {
            State::Unlocked { keys, .. } => Ok(keys),
            _ => Err(Refused::Locked),
        }
    }

    /// The person typed or clicked in a locked note. Never brings a passed limit back.
    pub fn input(&mut self, session: u64, now: Now) -> Result<(), Refused> {
        self.check(session, now)?;
        if let State::Unlocked { last_input, .. } = &mut self.state {
            *last_input = now;
        }
        Ok(())
    }

    /// A view shows a locked note.
    pub fn open_view(
        &mut self,
        session: u64,
        now: Now,
        view: &str,
        content: V,
    ) -> Result<(), Refused> {
        self.check(session, now)?;
        if let State::Unlocked { views, .. } = &mut self.state {
            if views.contains_key(view) {
                return Err(Refused::Taken);
            }
            let answered = false;
            views.insert(view.to_owned(), View { content, answered });
        }
        Ok(())
    }

    /// Changes what a view holds: a draft it passes on, or the note's new version after a save.
    /// While locking, the views of the session that ends may still do so.
    pub fn update_view<R>(
        &mut self,
        session: u64,
        view: &str,
        change: impl FnOnce(&mut V) -> R,
    ) -> Result<R, Refused> {
        let current = self.session;
        match &mut self.state {
            State::Unlocked { views, .. } if session == current => views,
            State::Locking { views, ended, .. } if session == *ended => views,
            State::Locked | State::Unlocking if session == current => return Err(Refused::Locked),
            _ => return Err(Refused::Late),
        }
        .get_mut(view)
        .map(|view| change(&mut view.content))
        .ok_or(Refused::UnknownView)
    }

    /// Works on what a view holds with the key, in memory: seals its text for a save.
    pub fn seal_view<R>(
        &mut self,
        session: u64,
        now: Now,
        view: &str,
        work: impl FnOnce(&K, &mut V) -> R,
    ) -> Result<R, Refused> {
        self.check(session, now)?;
        let State::Unlocked { keys, views, .. } = &mut self.state else {
            return Err(Refused::Locked);
        };
        let held = views.get_mut(view).ok_or(Refused::UnknownView)?;
        Ok(work(keys, &mut held.content))
    }

    /// The open views whose content is `wanted`.
    pub fn views_with(&self, wanted: impl Fn(&V) -> bool) -> Vec<String> {
        match &self.state {
            State::Unlocked { views, .. } => views
                .iter()
                .filter(|(_, view)| wanted(&view.content))
                .map(|(name, _)| name.clone())
                .collect(),
            _ => Vec::new(),
        }
    }

    #[cfg(test)]
    pub(super) fn views(&self) -> impl Iterator<Item = (&String, &V)> {
        match &self.state {
            State::Unlocked { views, .. } | State::Locking { views, .. } => Some(views),
            State::Locked | State::Unlocking => None,
        }
        .into_iter()
        .flatten()
        .map(|(name, view)| (name, &view.content))
    }

    /// Whether the view still holds a note, also while the notes are being locked.
    pub fn has_view(&self, view: &str) -> bool {
        match &self.state {
            State::Unlocked { views, .. } | State::Locking { views, .. } => {
                views.contains_key(view)
            }
            State::Locked | State::Unlocking => false,
        }
    }

    /// The view closes: `seal` turns what it still holds into sealed bytes, in memory. The view
    /// goes only if that worked; refused or failed, its text stays here and is sealed with the
    /// others when the notes lock.
    pub fn close_view<T, E>(
        &mut self,
        session: u64,
        now: Now,
        view: &str,
        seal: impl FnOnce(&K, &V) -> Result<T, E>,
    ) -> Result<Result<T, E>, Refused> {
        self.check(session, now)?;
        let State::Unlocked { keys, views, .. } = &mut self.state else {
            return Err(Refused::Locked);
        };
        let held = views.get(view).ok_or(Refused::UnknownView)?;
        let sealed = seal(keys, &held.content);
        if sealed.is_ok() {
            views.remove(view);
        }
        Ok(sealed)
    }

    // ----- Locking -------------------------------------------------------------------------

    /// Locks now, whatever is going on.
    pub fn lock(&mut self, reason: LockReason, now: Now) -> Step {
        match &mut self.state {
            State::Locked => Step::Nothing,
            State::Locking {
                since, handover, ..
            } => {
                // Standby while locking for another reason: less time from now on.
                let left = now.since(*since).saturating_add(reason.handover_ms());
                let sooner = left < *handover;
                *handover = left.min(*handover);
                match self.tick(now) {
                    Step::Nothing if sooner => Step::Cover(reason),
                    step => step,
                }
            }
            State::Unlocking => {
                self.session += 1;
                self.state = State::Locked;
                Step::Locked
            }
            State::Unlocked { .. } => {
                self.end_session(reason, now);
                Step::Cover(reason)
            }
        }
    }

    fn end_session(&mut self, reason: LockReason, now: Now) {
        self.state = match std::mem::replace(&mut self.state, State::Locked) {
            State::Unlocked { keys, views, .. } => State::Locking {
                keys,
                since: now,
                handover: reason.handover_ms(),
                ended: self.session,
                views,
            },
            other => other,
        };
        self.session += 1;
    }

    /// Called about once a second, and at once after standby.
    pub fn tick(&mut self, now: Now) -> Step {
        match &self.state {
            State::Unlocked { last_input, .. } if now.since(*last_input) >= self.limit.millis() => {
                self.end_session(LockReason::Idle, now);
                Step::Cover(LockReason::Idle)
            }
            State::Locking {
                since,
                handover,
                views,
                ..
            } if now.since(*since) >= *handover || views.values().all(|v| v.answered) => {
                Step::Finish
            }
            _ => Step::Nothing,
        }
    }

    /// A covered view has handed over its text ([`Self::update_view`]) or had none.
    pub fn answered(&mut self, session: u64, view: &str, now: Now) -> Step {
        if let State::Locking { views, ended, .. } = &mut self.state {
            if session == *ended {
                if let Some(view) = views.get_mut(view) {
                    view.answered = true;
                }
            }
        }
        self.tick(now)
    }

    /// Ends locking: `seal` turns the texts into sealed bytes, in memory; then the key is
    /// dropped, also if `seal` fails or panics. `None` when no locking is going on. Writing the
    /// sealed bytes comes afterwards, without the key.
    pub fn finish<T>(
        &mut self,
        seal: impl FnOnce(&K, Vec<(String, V)>) -> T,
    ) -> Option<Finished<T>> {
        if !matches!(self.state, State::Locking { .. }) {
            return None;
        }
        let State::Locking { keys, views, .. } = std::mem::replace(&mut self.state, State::Locked)
        else {
            return None;
        };
        let mut unanswered = Vec::new();
        let mut texts = Vec::new();
        for (name, view) in views {
            if !view.answered {
                unanswered.push(name.clone());
            }
            texts.push((name, view.content));
        }
        let sealed = seal(&keys, texts);
        drop(keys);
        Some(Finished { sealed, unanswered })
    }
}
