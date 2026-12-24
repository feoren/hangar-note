//! The locked notes as the app uses them: the one [`LockState`] with everything around it, without
//! Tauri. Every rule of ADR 0053 about when something may happen is kept here, not in the windows:
//!
//! - A call on a note names the session its window got at unlocking. After a lock it is refused,
//!   whatever the window still shows.
//! - The key is lent for a moment ([`Lease`]), never held over a disk or a prompt.
//! - The windows show text again only while the state's mutex is held, right after it was unlocked;
//!   whoever locks covers them before the state and once more after it. So the last word is always
//!   the lock's, in whatever order the two arrive.
//! - A typed text is on disk, in the [`Outbox`], or its loss is told ([`News`]).
//!
//! No call here may run on the app's main thread: covering the windows needs its next turn.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use hangar_team_crypto::notes::{KeyRing, VaultId};
use zeroize::Zeroizing;

use super::desk::{Desk, Sticky};
use super::format::{LockedMeta, LockedPlain};
use super::loan::{with_ring, RingAccess};
use super::moves::{MoveError, Moves, Outcome, Places, Remains};
use super::outbox::{seal_open_notes, OpenNote, Outbox};
use super::slots::{self, DeviceSlots, DeviceUnlock, NewVault, PendingSlot, SlotError};
use super::state::{IdleLimit, LockReason, LockState, Now, Phase, Refused, Step};
use super::steps::step;
use super::store::{Kept, Listing, LockedNote, LockedStore, Saved, TrashRow, Trust};
use super::views::*;
use super::{CopyNames, LockedError};
use crate::color::NoteColor;
use crate::fsio::lock;
use crate::history::{distinct_line, VersionRow};
use crate::meta::Bounds;
use crate::notes::{validate_query, NoteFolder};
use crate::reminders::StateStore;
use crate::service::{NoteKey, NotesService};
use crate::sets::SetStore;

/// The time limit is checked this often at least.
const TICK: Duration = Duration::from_secs(1);
/// While locking, how soon a look for the views' answers follows the last one.
const SETTLE: Duration = Duration::from_millis(25);
/// A move that is not finished is tried again after this long: young temporary files count as
/// somebody's until they are ten minutes old.
const MOVES_AGAIN: Duration = Duration::from_secs(11 * 60);
/// A new recovery code that nobody typed back goes from memory after this long.
const SET_UP_LIFE_MS: u64 = 20 * 60 * 1000;
/// How long quitting waits for a save or a move under way.
const WORK_ENDS: Duration = Duration::from_secs(2);
/// Text typed right while its view closes is sealed again this often.
const CLOSE_TRIES: usize = 4;

/// What the app around does. No call is made with the lock state's mutex held, but for
/// [`Shell::uncover`].
pub trait Shell: Places + Send + Sync {
    /// Takes the text of every locked note off the screen; waits for nothing.
    fn cover(&self);
    /// The windows may show text again. Called with the lock state's mutex held, so nobody locks
    /// between the state's change and this: it may take the cover's own short mutex and nothing
    /// else, and calls nothing of [`LockedNotes`].
    fn uncover(&self);
    /// Closes the device's prompt, if one is open.
    fn cancel_prompts(&self);
    /// Takes a text of a locked note, or the recovery code, off the clipboard.
    fn clear_clipboard(&self);
    /// These windows may still hold text, or their note is gone: they go for good.
    fn destroy(&self, views: &[String]);
    /// The state or the list changed: the windows ask again.
    fn changed(&self);
    /// Whether the system says when the screen is locked. Without that nothing unlocks.
    fn may_unlock(&self) -> bool;
    /// The device's sign-in, for one prompt right after the person's click.
    fn device(&self) -> Option<Box<dyn DeviceUnlock>>;
    /// Whether the vault is one of project notes, whose code other people know.
    fn is_project_vault(&self, vault: &VaultId) -> bool;
}

/// The plain notes' side, for the moves.
pub struct PlainSide {
    pub service: Arc<NotesService>,
    pub sets: Arc<SetStore>,
    pub reminders: Arc<StateStore>,
}

/// What an unlock leaves in memory.
struct Access {
    vault: VaultId,
    ring: KeyRing,
    /// Which slot the code opened; none after the device's sign-in.
    slot: Option<String>,
}

#[derive(Clone)]
struct Names {
    label: String,
    untitled: String,
}

impl Names {
    fn get(&self) -> CopyNames<'_> {
        CopyNames {
            label: &self.label,
            untitled: &self.untitled,
        }
    }
}

struct SetUpUnderWay {
    /// Told apart from a later one by who puts it back after a failed try.
    number: u64,
    since: Now,
    new: NewVault,
}

#[derive(Default)]
struct SetUps {
    number: u64,
    now: Option<SetUpUnderWay>,
}

#[derive(Default)]
struct Chores {
    /// A text was rescued since the last unlock: brought back as soon as it can be.
    rescued: bool,
    moves_at: Option<Instant>,
}

/// One per app.
pub struct LockedNotes {
    store: LockedStore,
    devices: DeviceSlots,
    plain: PlainSide,
    data_dir: PathBuf,
    notes_root: PathBuf,
    shell: Arc<dyn Shell>,
    clock: Box<dyn Fn() -> Now + Send + Sync>,
    state: Mutex<LockState<Access, OpenNote>>,
    /// With `state`: something happened that ends a wait.
    woken: Condvar,
    outbox: Outbox,
    desk: Desk,
    /// The last number an opened note got ([`NoteView::opening`]).
    openings: AtomicU64,
    /// The opening each view's page closed last: what still comes for it is on disk already.
    left: Mutex<BTreeMap<String, u64>>,
    /// Held around everything that reads a note, changes it and hands it back to its views, so
    /// two windows never work on two states of one note. Locking never waits for it.
    work: Mutex<()>,
    /// Held while a lock is brought to its end, so whoever waits for it also waits until the texts
    /// are written or in the outbox.
    settling: Mutex<()>,
    set_ups: Mutex<SetUps>,
    pending_device: Mutex<Option<PendingSlot>>,
    names: Mutex<Names>,
    news: Mutex<News>,
    chores: Mutex<Chores>,
}

/// Lends the ring of one session, each time only if that is still open.
struct Lease<'a> {
    notes: &'a LockedNotes,
    session: u64,
}

impl RingAccess for Lease<'_> {
    fn lend(&self, work: &mut dyn FnMut(&KeyRing)) -> Result<(), Refused> {
        self.notes
            .with_state(|state, now| state.keys(self.session, now).map(|keys| work(&keys.ring)))
    }
}

type Answer<T> = Result<T, SessionError>;

impl LockedNotes {
    pub fn new(
        store: LockedStore,
        plain: PlainSide,
        notes_root: &Path,
        data_dir: &Path,
        limit: IdleLimit,
        shell: Arc<dyn Shell>,
    ) -> Self {
        let start = Instant::now();
        Self {
            store,
            devices: DeviceSlots::new(data_dir),
            plain,
            data_dir: data_dir.to_path_buf(),
            notes_root: notes_root.to_path_buf(),
            shell,
            clock: Box::new(move || Now {
                monotonic: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
                wall: crate::fsio::now_ms(),
            }),
            state: Mutex::new(LockState::new(limit)),
            woken: Condvar::new(),
            outbox: Outbox::default(),
            openings: AtomicU64::new(0),
            left: Mutex::default(),
            desk: Desk::open(data_dir),
            work: Mutex::default(),
            settling: Mutex::default(),
            set_ups: Mutex::default(),
            pending_device: Mutex::default(),
            names: Mutex::new(Names {
                label: "2".to_owned(),
                untitled: "Hangar Note".to_owned(),
            }),
            news: Mutex::default(),
            chores: Mutex::default(),
        }
    }

    #[cfg(test)]
    pub(super) fn with_clock(mut self, clock: impl Fn() -> Now + Send + Sync + 'static) -> Self {
        self.clock = Box::new(clock);
        self
    }

    /// The words second notes and notes without a readable title are named with, in the person's
    /// language. Unusable ones keep those from before.
    pub fn set_names(&self, label: &str, untitled: &str) {
        let label = crate::vault::format::check_label(label).ok();
        let untitled = crate::notes::validate_title(untitled).ok();
        if let (Some(label), Some(untitled)) = (label, untitled) {
            *lock(&self.names) = Names {
                label: label.to_owned(),
                untitled,
            };
        }
    }

    pub fn set_limit(&self, limit: IdleLimit) {
        lock(&self.state).set_limit(limit);
    }

    // ----- The state's mutex ----------------------------------------------------------------

    /// Runs `work` on the state. A time limit that turns out to have passed goes on like any other
    /// lock.
    fn with_state<T>(
        &self,
        work: impl FnOnce(&mut LockState<Access, OpenNote>, Now) -> Result<T, Refused>,
    ) -> Result<T, Refused> {
        let now = (self.clock)();
        let result = work(&mut lock(&self.state), now);
        if matches!(result, Err(Refused::Expired)) {
            self.lock_began();
        }
        result
    }

    fn lease(&self, session: u64) -> Lease<'_> {
        Lease {
            notes: self,
            session,
        }
    }

    /// The vault of an open session. The person did something: the time limit counts anew.
    fn active(&self, session: u64) -> Answer<VaultId> {
        Ok(self.with_state(|state, now| {
            state.input(session, now)?;
            state.keys(session, now).map(|keys| keys.vault)
        })?)
    }

    fn vault_of(&self, session: u64) -> Answer<VaultId> {
        Ok(self.with_state(|state, now| state.keys(session, now).map(|keys| keys.vault))?)
    }

    /// Whether the session is open right now.
    pub fn is_open(&self, session: u64) -> bool {
        self.vault_of(session).is_ok()
    }

    /// Whether some session is open right now.
    pub fn is_unlocked(&self) -> bool {
        let session = lock(&self.state).open_session();
        session.is_some_and(|session| self.is_open(session))
    }

    /// The person typed or clicked in a window with a locked note.
    pub fn input(&self, session: u64) -> Answer<()> {
        self.active(session).map(drop)
    }

    // ----- Locking --------------------------------------------------------------------------

    /// Locks now and returns at once; [`Self::wait_and_tick`] ends it as soon as the windows have
    /// answered. The windows are covered before the state is asked for.
    pub fn lock(&self, reason: LockReason) {
        self.shell.cover();
        self.shell.cancel_prompts();
        let step = lock(&self.state).lock(reason, (self.clock)());
        match step {
            // An unlock in between may have uncovered the windows again.
            Step::Cover(_) | Step::Finish => self.lock_began(),
            Step::Locked | Step::Nothing => {
                // An unlock that began right after the first time may have opened a prompt.
                self.shell.cancel_prompts();
                self.drop_secrets();
                self.woken.notify_all();
                // Last: a set-up or an unlock in between may have uncovered the windows.
                self.shell.cover();
                self.shell.changed();
            }
        }
    }

    /// Locks and waits until the key is gone and the texts are on their way to the disk: on
    /// standby, when Windows ends, and on quitting. Whether every text is on a disk now.
    pub fn lock_and_wait(&self, reason: LockReason) -> bool {
        self.lock(reason);
        self.settle();
        // A save that was writing holds its text alone. Not on standby: it goes on after that.
        let written = reason == LockReason::Standby || self.work_ends();
        written && self.outbox.is_empty()
    }

    /// Waits a while for a save or a move under way.
    fn work_ends(&self) -> bool {
        let start = Instant::now();
        loop {
            match self.work.try_lock() {
                Err(TryLockError::WouldBlock) if start.elapsed() < WORK_ENDS => {
                    std::thread::sleep(SETTLE);
                }
                Err(TryLockError::WouldBlock) => return false,
                Ok(_) | Err(TryLockError::Poisoned(_)) => return true,
            }
        }
    }

    /// The session has just ended.
    fn lock_began(&self) {
        self.shell.cover();
        self.shell.cancel_prompts();
        self.drop_secrets();
        // Told again after the next unlock.
        lock(&self.news).rescued_waiting = false;
        self.woken.notify_all();
        self.shell.changed();
    }

    fn drop_secrets(&self) {
        self.drop_set_up();
        self.shell.clear_clipboard();
    }

    fn drop_set_up(&self) {
        let mut set_ups = lock(&self.set_ups);
        // A try to finish it that is under way does not put it back.
        set_ups.number += 1;
        set_ups.now = None;
    }

    /// Ends a lock that began: waits for the views' texts as long as they may take, seals them,
    /// drops the key, writes.
    fn settle(&self) {
        let _one = lock(&self.settling);
        let names = lock(&self.names).clone();
        let finished = {
            let mut state = lock(&self.state);
            loop {
                if state.phase() != Phase::Locking {
                    return;
                }
                if state.tick((self.clock)()) == Step::Finish {
                    break;
                }
                state = self
                    .woken
                    .wait_timeout(state, SETTLE)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
            state.finish(|keys, views| {
                let ring_of = |vault: &VaultId| (*vault == keys.vault).then_some(&keys.ring);
                seal_open_notes(ring_of, &views, names.get())
            })
        };
        let Some(finished) = finished else {
            return;
        };
        let (sealed, lost) = finished.sealed;
        self.outbox.add(sealed);
        {
            let mut news = lock(&self.news);
            news.characters_missing |= !finished.unanswered.is_empty();
            news.texts_lost += lost.len();
        }
        for (_, error) in lost {
            eprintln!("hangar-note: a text of a locked note could not be sealed: {error}");
        }
        // At the end of Windows no page can answer: the notes lie there again after the next start.
        for label in &finished.unanswered {
            self.desk.window_closed(label);
        }
        self.shell.destroy(&finished.unanswered);
        self.flush();
        self.shell.changed();
    }

    /// For a thread of its own, again and again: waits up to a second, or until a lock has begun
    /// or a window answered, then checks the time limit and ends a lock under way.
    pub fn wait_and_tick(&self) {
        let state = lock(&self.state);
        if state.phase() != Phase::Locking {
            drop(
                self.woken
                    .wait_timeout(state, TICK)
                    .unwrap_or_else(PoisonError::into_inner),
            );
        } else {
            drop(state);
        }
        self.tick();
    }

    /// The time limit, now: also right after standby, when a timer may be late.
    pub fn tick(&self) {
        let step = lock(&self.state).tick((self.clock)());
        if matches!(step, Step::Cover(_)) {
            self.lock_began();
        }
        self.settle();
        let now = (self.clock)();
        let old = lock(&self.set_ups)
            .now
            .take_if(|set_up| now.since(set_up.since) >= SET_UP_LIFE_MS);
        if old.is_some() {
            self.shell.changed();
        }
    }

    /// A covered window has handed over what was typed last, or had nothing.
    pub fn handed_over(
        &self,
        session: u64,
        view: &str,
        opening: Option<u64>,
        text: Option<&str>,
    ) -> Answer<()> {
        let taken = text.map_or(Ok(()), |text| {
            self.take_in(session, view, opening.unwrap_or_default(), text)
                .map(drop)
        });
        let _step = lock(&self.state).answered(session, view, (self.clock)());
        self.woken.notify_all();
        // The window is covered and shows no error any more. Whatever else is refused is told by
        // `take_in`.
        if let Err(SessionError::Slot(SlotError::Notes(LockedError::TooLarge))) = &taken {
            lock(&self.news).characters_missing = true;
        }
        taken
    }

    /// Saves what the windows passed on, for another program that asks: not the person's input.
    /// Whether every text is on a disk now; not while the windows still hand over at a lock.
    pub fn save_all(&self) -> bool {
        let _work = lock(&self.work);
        let unsaved =
            |state: &LockState<Access, OpenNote>| state.views_with(|open| open.draft().is_some());
        let (session, views) = {
            let state = lock(&self.state);
            (state.open_session(), unsaved(&state))
        };
        for view in views {
            if let Err(error) = session.map_or(Ok(SaveView::Saved), |id| self.save_view(id, &view))
            {
                eprintln!("hangar-note: a locked note was not saved: {error}");
            }
        }
        self.flush();
        {
            let state = lock(&self.state);
            if state.phase() == Phase::Locking || !unsaved(&state).is_empty() {
                return false;
            }
        }
        // A lock that just ended may still be handing its texts to the outbox.
        let _settled = lock(&self.settling);
        self.outbox.is_empty()
    }

    /// Tries to write what no disk has taken yet.
    fn flush(&self) {
        if self.outbox.is_empty() {
            return;
        }
        let kept = self.outbox.flush(&self.store);
        if kept.iter().any(|(_, kept)| *kept == Kept::Rescued) {
            lock(&self.chores).rescued = true;
        }
    }

    /// For a thread of its own, every few seconds: texts that wait for a disk, rescued ones, and
    /// moves that are not finished.
    pub fn do_chores(&self) {
        let before = self.outbox.is_empty();
        self.flush();
        let session = lock(&self.state).open_session();
        let mut changed = before != self.outbox.is_empty();
        if let Some(session) = session.filter(|_| lock(&self.chores).rescued) {
            let _work = lock(&self.work);
            let recovered = self.recover(session);
            changed |= recovered.is_ok();
        }
        let due = lock(&self.chores)
            .moves_at
            .is_none_or(|at| at.elapsed() >= MOVES_AGAIN);
        if due && lock(&self.news).moves.unfinished() {
            let _work = lock(&self.work);
            self.resume(session);
            changed = true;
        }
        if changed {
            self.shell.changed();
        }
    }

    // ----- State -----------------------------------------------------------------------------

    /// How things stand. Needs no key; reads the folders of the vaults.
    pub fn status(&self) -> Answer<Status> {
        let (phase, session, open, minutes) = {
            let mut state = lock(&self.state);
            let now = (self.clock)();
            let session = state.open_session();
            let open = session.and_then(|session| Some(state.keys(session, now).ok()?.vault));
            (state.phase(), session, open, state.limit().minutes())
        };
        let home = match self.store.home() {
            Ok(None) => Home::None,
            Ok(Some(vault)) => Home::Ready {
                vault: vault.to_hex(),
            },
            Err(error) => Home::Trouble { code: error.code() },
        };
        let found = self.store.vaults_to_show()?;
        let notes = found
            .iter()
            .filter(|found| matches!(found.trust, Trust::Home | Trust::Writable))
            .map(|found| found.notes)
            .sum();
        let vaults = found
            .iter()
            .map(|found| VaultRow {
                vault: found.vault.to_hex(),
                state: (&found.state).into(),
                trust: found.trust,
                notes: found.notes,
                device: self.devices.has(&found.vault),
            })
            .collect();
        Ok(Status {
            phase,
            session,
            open: open.map(|vault| vault.to_hex()),
            home,
            vaults,
            notes,
            minutes,
            watched: self.shell.may_unlock(),
            setting_up: lock(&self.set_ups).now.is_some(),
            news: self.news(),
        })
    }

    pub fn news(&self) -> News {
        let mut news = lock(&self.news).clone();
        news.waiting_for_disk = !self.outbox.is_empty();
        news
    }

    /// The person has read what is told once.
    pub fn news_read(&self) {
        let mut news = lock(&self.news);
        news.characters_missing = false;
        news.texts_lost = 0;
        news.recovered = 0;
        news.moves.ended.clear();
    }

    // ----- Unlocking --------------------------------------------------------------------------

    /// The vault a window names, or the one new notes go to, or the only one there is.
    fn vault_named(&self, vault: Option<&str>) -> Answer<VaultId> {
        if let Some(vault) = vault {
            return Ok(VaultId::from_hex(vault).ok_or(LockedError::NoVault)?);
        }
        let found = self.store.vaults_to_show()?;
        let home = found.iter().find(|found| found.trust == Trust::Home);
        match (home, &found[..]) {
            (Some(home), _) => Ok(home.vault),
            (None, [only]) => Ok(only.vault),
            _ => Err(LockedError::NoVault.into()),
        }
    }

    /// With the recovery code: on another computer, after a reset of the PIN, without Hello.
    pub fn unlock_with_code(&self, vault: Option<&str>, code: &str) -> Answer<Unlocked> {
        let vault = self.vault_named(vault)?;
        self.unlock(|| {
            let projects = self
                .shell
                .is_project_vault(&vault)
                .then_some(vault)
                .into_iter()
                .collect();
            let opened = slots::unlock_with_code(&self.store, &vault, &projects, code)?;
            Ok((
                Access {
                    vault,
                    ring: opened.ring,
                    slot: Some(opened.slot),
                },
                opened.vault_file_changed,
            ))
        })
    }

    /// With the device's sign-in, right after the person's click.
    pub fn unlock_with_device(&self, vault: Option<&str>) -> Answer<Unlocked> {
        let vault = self.vault_named(vault)?;
        if !self.devices.has(&vault) {
            return Err(SlotError::NoSlot.into());
        }
        self.unlock(|| {
            let device = self.device()?;
            let ring = self.devices.unlock(&self.store, &*device, &vault)?;
            let slot = None;
            Ok((Access { vault, ring, slot }, false))
        })
    }

    /// "Unlock" on a sticky note's cover, with the device's sign-in. What is told once waits for the
    /// notes area.
    pub fn unlock_sticky(&self, label: &str) -> Answer<()> {
        let sticky = self.desk.of(label).ok_or(LockedError::UnknownNote)?;
        self.unlock_with_device(Some(&sticky.vault.to_hex()))
            .map(drop)
    }

    fn device(&self) -> Answer<Box<dyn DeviceUnlock>> {
        self.shell.device().ok_or(SessionError::Busy)
    }

    fn unlock(&self, open: impl FnOnce() -> Answer<(Access, bool)>) -> Answer<Unlocked> {
        if !self.shell.may_unlock() {
            return Err(SessionError::NotWatched);
        }
        let session = lock(&self.state).begin_unlock().ok_or(SessionError::Busy)?;
        let opened = open().and_then(|opened| {
            // Asked again: the prompt may have stood there for long.
            if self.shell.may_unlock() {
                Ok(opened)
            } else {
                Err(SessionError::NotWatched)
            }
        });
        let (access, file_changed) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                lock(&self.state).unlock_failed(session);
                self.shell.changed();
                return Err(error);
            }
        };
        let vault = access.vault;
        self.with_state(|state, now| {
            state.unlocked(session, access, now)?;
            self.shell.uncover();
            Ok(())
        })?;
        lock(&self.news).vault_file_changed = file_changed;
        // In this order: texts that wait, moves under way, and only then the window's list.
        let _work = lock(&self.work);
        self.flush();
        let trouble = self.recover(session).err().map(|error| error.code());
        let read_only = LockedError::Unconfirmed.code();
        let rescued_waiting = trouble == Some(read_only) && self.store.has_rescued(&vault);
        lock(&self.news).rescued_waiting = rescued_waiting;
        let trouble = trouble.filter(|_| !rescued_waiting);
        self.resume(Some(session));
        self.shell.changed();
        Ok(Unlocked {
            session,
            vault: vault.to_hex(),
            trouble,
            news: self.news(),
        })
    }

    /// Brings rescued texts back as notes.
    fn recover(&self, session: u64) -> Answer<()> {
        let vault = self.vault_of(session)?;
        if self.store.has_rescued(&vault) {
            let untitled = lock(&self.names).untitled.clone();
            let made = self
                .store
                .recover(&self.lease(session), &vault, &untitled)?;
            lock(&self.news).recovered += made.len();
        }
        lock(&self.news).rescued_waiting = false;
        lock(&self.chores).rescued = false;
        Ok(())
    }

    /// The person wants new notes to go into the open vault from now on.
    pub fn allow_writing(&self, session: u64) -> Answer<()> {
        let vault = self.active(session)?;
        self.store.allow_writing(&vault)?;
        // Its rescued texts and moves waited for this.
        *lock(&self.chores) = Chores {
            rescued: self.store.has_rescued(&vault),
            moves_at: None,
        };
        self.shell.changed();
        Ok(())
    }

    /// The person wants this computer's file with the access back in place of the changed one.
    /// Only after the code opened it in this session.
    pub fn reinstate(&self, session: u64) -> Answer<()> {
        let vault = self.active(session)?;
        let slot =
            self.with_state(|state, now| state.keys(session, now).map(|keys| keys.slot.clone()))?;
        let slot = slot.ok_or(LockedError::AccessChanged)?;
        let _work = lock(&self.work);
        self.store
            .reinstate_lent(&vault, &slot, &self.lease(session))?;
        lock(&self.news).vault_file_changed = false;
        self.shell.changed();
        Ok(())
    }

    // ----- Set-up -----------------------------------------------------------------------------

    /// A new set-up with its recovery code. Refused while there is a place for locked notes, even
    /// a missing or damaged one: nothing silently takes its place. `start_over`: the person said
    /// that a new place takes it, because neither the code nor the device opens the old one. That
    /// one stays as it is, for its code, and counts until the new set-up is finished.
    pub fn begin_set_up(&self, start_over: bool) -> Answer<SetUp> {
        if !self.shell.may_unlock() {
            return Err(SessionError::NotWatched);
        }
        if lock(&self.state).phase() != Phase::Locked {
            return Err(SessionError::Busy);
        }
        let new = if start_over {
            NewVault::instead_of_home(&self.store)?
        } else if self.store.home()?.is_some() {
            return Err(LockedError::Exists.into());
        } else {
            NewVault::generate()?
        };
        let answer = SetUp {
            code: new.code(),
            asked: new.asked_groups(),
            vault: new.vault().to_hex(),
        };
        let since = (self.clock)();
        let number = {
            let mut set_ups = lock(&self.set_ups);
            set_ups.number += 1;
            set_ups.now = Some(SetUpUnderWay {
                number: set_ups.number,
                since,
                new,
            });
            set_ups.number
        };
        self.with_state(|state, _| {
            // Locking drops the set-up and gives it another number.
            if state.phase() != Phase::Locked || lock(&self.set_ups).number != number {
                return Err(Refused::Late);
            }
            self.shell.uncover();
            Ok(())
        })?;
        Ok(answer)
    }

    pub fn cancel_set_up(&self) {
        self.drop_secrets();
        self.shell.changed();
    }

    /// The code of the set-up under way, for the clipboard or a file.
    pub fn set_up_code(&self) -> Answer<Zeroizing<String>> {
        lock(&self.set_ups)
            .now
            .as_ref()
            .map(|set_up| set_up.new.code())
            .ok_or(SessionError::NoSetUp)
    }

    /// Whether a file with the code may lie there.
    pub fn code_file_allowed(&self, path: &Path) -> bool {
        slots::code_file_allowed(&self.notes_root, &self.data_dir, path)
    }

    /// Writes the code of the set-up under way to `path`, which the person chose, readable by the
    /// owner only. `heading` is the first line, in the person's language.
    pub fn save_code_file(&self, path: &Path, heading: &str) -> Answer<CodeFile> {
        let code = self.set_up_code()?;
        let text = code_file_text(heading, &code)?;
        if !self.code_file_allowed(path) {
            return Ok(CodeFile::NotThere);
        }
        crate::fsio::write_atomic_owner_only(path, text.as_bytes())
            .map_err(LockedError::io("file with the recovery code"))?;
        Ok(CodeFile::Saved {
            path: path.display().to_string(),
        })
    }

    /// The two groups are typed back: the vault is made, and it is open. A wrong group keeps the
    /// set-up; a lock ends it, and its code opens nothing.
    pub fn finish_set_up(&self, typed: [&str; 2]) -> Answer<Unlocked> {
        let under_way = lock(&self.set_ups)
            .now
            .take()
            .ok_or(SessionError::NoSetUp)?;
        let vault = *under_way.new.vault();
        let answer = self.unlock(|| {
            let projects = std::collections::HashSet::new();
            let ring = under_way.new.finish(&self.store, &projects, typed)?;
            let slot = None;
            Ok((Access { vault, ring, slot }, false))
        });
        if answer.is_ok() {
            self.shell.clear_clipboard();
        } else {
            let mut set_ups = lock(&self.set_ups);
            if set_ups.number == under_way.number {
                set_ups.now = Some(under_way);
            }
        }
        answer
    }

    // ----- The device's sign-in ------------------------------------------------------------------

    /// Makes the device's key (a prompt) and says whether the device vouches for it. Nothing opens
    /// with it yet: [`Self::add_device`] or [`Self::cancel_device`] follows.
    pub fn prepare_device(&self, session: u64) -> Answer<DeviceOffer> {
        let vault = self.active(session)?;
        let device = self.device()?;
        self.forget_pending(&*device);
        let pending = self.devices.prepare(&*device, &vault)?;
        let hardware = pending.hardware();
        if !self.is_open(session) {
            self.devices.cancel(&*device, pending);
            return Err(Refused::Late.into());
        }
        *lock(&self.pending_device) = Some(pending);
        Ok(DeviceOffer { hardware })
    }

    /// Lets the device open the notes from now on (a prompt). `accept_unconfirmed` is the person's
    /// yes after the warning about the hardware.
    pub fn add_device(&self, session: u64, accept_unconfirmed: bool) -> Answer<()> {
        self.active(session)?;
        let device = self.device()?;
        let pending = lock(&self.pending_device).take().ok_or(SlotError::NoSlot)?;
        self.devices.add(
            &self.store,
            &*device,
            &self.lease(session),
            pending,
            accept_unconfirmed,
        )?;
        self.shell.changed();
        Ok(())
    }

    pub fn cancel_device(&self) -> Answer<()> {
        let device = self.device()?;
        self.forget_pending(&*device);
        Ok(())
    }

    fn forget_pending(&self, device: &dyn DeviceUnlock) {
        if let Some(pending) = lock(&self.pending_device).take() {
            self.devices.cancel(device, pending);
        }
    }

    /// The device opens the notes no more; the code still does.
    pub fn remove_device(&self, session: u64) -> Answer<()> {
        let vault = self.active(session)?;
        let device = self.device()?;
        self.devices.remove(&*device, &vault)?;
        self.shell.changed();
        Ok(())
    }

    // ----- Reading -----------------------------------------------------------------------------

    fn untitled(&self) -> String {
        lock(&self.names).untitled.clone()
    }

    pub fn list(&self, session: u64) -> Answer<ListView> {
        let vault = self.vault_of(session)?;
        let untitled = self.untitled();
        let keys = self.lease(session);
        let mut files = self.store.files(&vault)?;
        let mut listing = Listing::default();
        while let Some(batch) = files.next_batch() {
            with_ring(&keys, |ring| listing.add(&files, ring, batch, &untitled))??;
        }
        self.store.seen_in(&vault, &mut listing);
        // Locked while the last file was read: no title goes out any more.
        self.vault_of(session)?;
        Ok(ListView::new(listing, |id| {
            self.desk.label_of(&vault, id).is_some()
        }))
    }

    /// The ids of the notes whose title or text has `query`. In memory only; no index is kept.
    pub fn search(&self, session: u64, query: &str) -> Answer<Vec<String>> {
        let vault = self.active(session)?;
        let Some(query) = validate_query(query)?.map(Zeroizing::new) else {
            return Ok(Vec::new());
        };
        let untitled = self.untitled();
        let keys = self.lease(session);
        let mut files = self.store.files(&vault)?;
        let mut found = Vec::new();
        while let Some(batch) = files.next_batch() {
            found.extend(with_ring(&keys, |ring| {
                batch.matching(&files, ring, &query, &untitled)
            })??);
        }
        Ok(found)
    }

    fn read(&self, session: u64, vault: &VaultId, id: &str) -> Answer<LockedNote> {
        let untitled = self.untitled();
        Ok(self
            .store
            .read_lent(&self.lease(session), vault, id, &untitled)?)
    }

    /// Opens a note in the window `view`, which closes the one it showed. A note is open in one
    /// window only: two would each save over the other's text. What the window held is saved
    /// first, and stays until the note was read.
    pub fn open(&self, session: u64, view: &str, id: &str) -> Answer<NoteView> {
        let vault = self.active(session)?;
        let _work = lock(&self.work);
        self.open_in(session, &vault, view, || Ok(id.to_owned()))
    }

    /// `id` is asked again after a save, which may have made a second note.
    fn open_in(
        &self,
        session: u64,
        vault: &VaultId,
        view: &str,
        id: impl Fn() -> Answer<String>,
    ) -> Answer<NoteView> {
        for _ in 0..CLOSE_TRIES {
            let mut wanted = id()?;
            let views = self.views_of(vault, &wanted);
            let elsewhere = self
                .desk
                .label_of(vault, &wanted)
                .is_some_and(|label| label != view)
                || views.iter().any(|other| other != view);
            if elsewhere {
                return Err(SessionError::Elsewhere);
            }
            if views.is_empty() {
                self.put_away(session, view)?;
            } else {
                self.save_view(session, view)?;
                wanted = id()?;
            }
            if self.outbox.holds(vault, &wanted) {
                self.flush();
                if self.outbox.holds(vault, &wanted) {
                    return Err(SessionError::Unsaved);
                }
            }
            step("reopen-read", &self.data_dir)?;
            let note = self.read(session, vault, &wanted)?;
            let opening = self.next_opening();
            let answer = NoteView::new(session, opening, &note);
            let opened = self.with_state(|state, now| {
                if state.has_view(view) {
                    state.seal_view(session, now, view, |_, open| open.reopen(opening, note))
                } else {
                    let open = OpenNote::new(opening, note);
                    state.open_view(session, now, view, open).map(|()| true)
                }
            })?;
            // Otherwise somebody typed while the file was read.
            if opened {
                return Ok(answer);
            }
        }
        Err(SessionError::Unsaved)
    }

    fn next_opening(&self) -> u64 {
        self.openings.fetch_add(1, Ordering::Relaxed) + 1
    }

    #[cfg(test)]
    pub(super) fn opening_of(&self, view: &str) -> u64 {
        lock(&self.state)
            .views()
            .find(|(name, _)| *name == view)
            .map_or(0, |(_, open)| open.opening())
    }

    fn views_of(&self, vault: &VaultId, id: &str) -> Vec<String> {
        lock(&self.state).views_with(|open| open.note().vault == *vault && open.note().id == id)
    }

    // ----- Texts --------------------------------------------------------------------------------

    /// What the window holds now, passed on at least twice a second. Only another text than before
    /// is the person's doing: a page repeats what a disk refused for as long as it takes.
    /// `opening` is the number of the answer the text was typed into ([`NoteView::opening`]).
    pub fn draft(&self, session: u64, view: &str, opening: u64, text: &str) -> Answer<()> {
        // First the text: the time limit may have passed before it came.
        if self.take_in(session, view, opening, text)? {
            self.input(session)
        } else {
            self.vault_of(session).map(drop)
        }
    }

    /// Also while the session's notes are being locked. Whether the text is another one than the
    /// view had.
    fn take_in(&self, session: u64, view: &str, opening: u64, text: &str) -> Answer<bool> {
        let set = lock(&self.state)
            .update_view(session, view, |open| open.take(opening, Some(text)))
            .and_then(|set| set.ok_or(Refused::UnknownView));
        match set {
            Ok(set) => Ok(set?),
            Err(refused) => {
                let closed =
                    refused == Refused::UnknownView && lock(&self.left).get(view) == Some(&opening);
                if !closed {
                    lock(&self.news).characters_missing = true;
                }
                Err(refused.into())
            }
        }
    }

    /// Saves the window's text over its note. An error keeps it in the window: tried again. The
    /// answer names the second note also when the text got there earlier ([`OpenNote::tell_copy`]).
    pub fn save(
        &self,
        session: u64,
        view: &str,
        opening: u64,
        text: Option<&str>,
    ) -> Answer<SaveView> {
        if let Some(text) = text {
            self.draft(session, view, opening, text)?;
        }
        let _work = lock(&self.work);
        let saved = self.save_view(session, view)?;
        let copy = lock(&self.state).update_view(session, view, |open| open.tell_copy(opening));
        Ok(match copy {
            Ok(Some(id)) => SaveView::SavedAsCopy { id },
            // Locked meanwhile, or nothing new.
            Ok(None) | Err(_) => saved,
        })
    }

    fn begin_save(&self, session: u64, view: &str) -> Answer<Option<super::SealedDraft>> {
        let names = lock(&self.names);
        Ok(self.with_state(|state, now| {
            state.seal_view(session, now, view, |keys, open| {
                open.begin_save(&keys.ring, names.get())
            })
        })??)
    }

    fn save_view(&self, session: u64, view: &str) -> Answer<SaveView> {
        let Some(sealed) = self.begin_save(session, view)? else {
            return Ok(SaveView::Saved);
        };
        match self.store.write(&sealed) {
            Ok(saved) => {
                self.saved(session, view, &saved);
                Ok(saved.into())
            }
            Err(error) => {
                let told = lock(&self.state).update_view(session, view, OpenNote::save_ended);
                if told.is_err() {
                    // The notes were locked meanwhile, and nobody else holds this text.
                    self.outbox.add(vec![sealed]);
                    self.flush();
                }
                Err(error.into())
            }
        }
    }

    /// The view goes on with what is on disk now, and so does its place on the desktop. Refused,
    /// it is gone: the text is on disk all the same.
    fn saved(&self, session: u64, view: &str, saved: &Saved) {
        let _ = lock(&self.state).update_view(session, view, |open| open.written(saved));
        if let Saved::SavedAsCopy { id, .. } = saved {
            self.desk.change(view, id);
            self.shell.changed();
        }
    }

    /// The window shows another note or none. Its text is written, or rescued, or waits: closing
    /// never fails for a disk.
    pub fn close(&self, session: u64, view: &str, opening: u64, text: Option<&str>) -> Answer<()> {
        if let Some(text) = text {
            self.draft(session, view, opening, text)?;
        } else {
            let known =
                lock(&self.state).update_view(session, view, |open| open.take(opening, None));
            match known {
                Ok(Some(_)) => {}
                // The page's note is not here any more.
                Ok(None) | Err(Refused::UnknownView) => return Ok(()),
                Err(refused) => return Err(refused.into()),
            }
        }
        let _work = lock(&self.work);
        self.close_view(session, view)?;
        lock(&self.left).insert(view.to_owned(), opening);
        Ok(())
    }

    /// The view's text is written, or rescued, or waits. `false` when it holds no note.
    fn put_away(&self, session: u64, view: &str) -> Answer<bool> {
        let sealed = match self.begin_save(session, view) {
            Err(SessionError::Slot(SlotError::Notes(LockedError::Refused(
                Refused::UnknownView,
            )))) => return Ok(false),
            sealed => sealed?,
        };
        if let Some(sealed) = sealed {
            match self.store.keep(&sealed) {
                Ok(Kept::Saved(saved)) => self.saved(session, view, &saved),
                kept => {
                    let _ = lock(&self.state).update_view(session, view, OpenNote::given_away);
                    if kept.is_err() {
                        self.outbox.add(vec![sealed]);
                    } else {
                        lock(&self.chores).rescued = true;
                    }
                    self.shell.changed();
                }
            }
        }
        Ok(true)
    }

    fn close_view(&self, session: u64, view: &str) -> Answer<()> {
        for _ in 0..CLOSE_TRIES {
            if !self.put_away(session, view)? {
                return Ok(());
            }
            let closed = self.with_state(|state, now| {
                state.close_view(session, now, view, |_, open| {
                    open.draft().map_or(Ok(()), |_| Err(()))
                })
            })?;
            if closed.is_ok() {
                return Ok(());
            }
        }
        Err(SessionError::Unsaved)
    }

    /// The window shows no note any more, whichever it was. What it passed on is saved.
    pub fn leave(&self, session: u64, view: &str) -> Answer<()> {
        let _work = lock(&self.work);
        self.close_view(session, view)
    }

    /// The window is gone. What it passed on is saved; locked, there is nothing left of it.
    pub fn window_gone(&self, view: &str) {
        let session = lock(&self.state).open_session();
        let Some(session) = session else {
            return;
        };
        if let Err(error) = self.leave(session, view) {
            eprintln!("hangar-note: a locked note's window is gone, its note not closed: {error}");
        }
    }

    // ----- Changing notes --------------------------------------------------------------------------

    /// A new note in the open vault; its id.
    pub fn create(
        &self,
        session: u64,
        title: &str,
        text: &str,
        color: NoteColor,
    ) -> Answer<String> {
        let vault = self.active(session)?;
        let mut meta = LockedMeta::new(title)?;
        meta.color = color;
        let plain = LockedPlain {
            meta,
            body: Zeroizing::new(text.to_owned()),
        };
        let id = uuid::Uuid::new_v4().to_string();
        let (id, _) = self
            .store
            .create(&self.lease(session), &vault, &id, &plain)?;
        self.shell.changed();
        Ok(id)
    }

    pub fn rename(&self, session: u64, id: &str, title: &str) -> Answer<()> {
        self.change(session, id, |meta| title.clone_into(&mut meta.title))
    }

    pub fn set_color(&self, session: u64, id: &str, color: NoteColor) -> Answer<()> {
        self.change(session, id, |meta| meta.color = color)
    }

    /// Changes what a note says about itself, and tells the window that has it open, whose text
    /// stays as it is.
    fn change(&self, session: u64, id: &str, change: impl FnOnce(&mut LockedMeta)) -> Answer<()> {
        let vault = self.active(session)?;
        let _work = lock(&self.work);
        for view in self.views_of(&vault, id) {
            self.save_view(session, &view)?;
        }
        let note = self.read(session, &vault, id)?;
        self.store
            .update_meta(&self.lease(session), &note, change)?;
        self.reload(session, &vault, id)
    }

    /// The views of the note go on with the file as it is now, as far as it has the text they were
    /// opened with ([`OpenNote::follow`]); what was typed since stays.
    fn reload(&self, session: u64, vault: &VaultId, id: &str) -> Answer<()> {
        let note = self.read(session, vault, id)?;
        for view in self.views_of(vault, id) {
            let _ = lock(&self.state).update_view(session, &view, |open| open.follow(&note));
        }
        self.shell.changed();
        Ok(())
    }

    /// The person takes a file as it is: an older state, one of two that conflict, or a deleted
    /// note's file in the list. `version` is what the window showed.
    pub fn accept(&self, session: u64, id: &str, version: &str) -> Answer<()> {
        let vault = self.active(session)?;
        let _work = lock(&self.work);
        let untitled = self.untitled();
        self.store
            .accept(&self.lease(session), &vault, id, version, &untitled)?;
        self.reload(session, &vault, id)
    }

    /// Every window of the note closes, its text saved first; its sticky note goes.
    fn close_everywhere(&self, session: u64, vault: &VaultId, id: &str) -> Answer<()> {
        let sticky = self.desk.entry_of(vault, id);
        for view in self.views_of(vault, id) {
            self.close_view(session, &view)?;
        }
        if let Some(label) = sticky {
            self.desk.remove(&label);
            self.shell.destroy(&[label]);
        }
        Ok(())
    }

    pub fn delete(&self, session: u64, id: &str) -> Answer<()> {
        let vault = self.active(session)?;
        let _work = lock(&self.work);
        self.close_everywhere(session, &vault, id)?;
        let note = self.read(session, &vault, id)?;
        self.store.delete(&self.lease(session), &note)?;
        self.shell.changed();
        Ok(())
    }

    /// Takes a new note away again that nobody wrote in, for good and not into the trash. Whether
    /// it is gone: one that has a text, was changed or is open anywhere stays as it is.
    pub fn discard_blank(&self, session: u64, id: &str) -> Answer<bool> {
        let vault = self.active(session)?;
        let _work = lock(&self.work);
        if self.desk.entry_of(&vault, id).is_some()
            || !self.views_of(&vault, id).is_empty()
            || self.outbox.holds(&vault, id)
        {
            return Ok(false);
        }
        let gone = self.store.discard_blank(&self.lease(session), &vault, id)?;
        if gone {
            self.shell.changed();
        }
        Ok(gone)
    }

    // ----- Trash and earlier versions ---------------------------------------------------------------

    pub fn trash(&self, session: u64) -> Answer<Vec<TrashView>> {
        let vault = self.active(session)?;
        let untitled = self.untitled();
        let keys = self.lease(session);
        let mut files = self.store.trash_files(&vault)?;
        let mut rows = Vec::new();
        while let Some(batch) = files.next_batch() {
            with_ring(&keys, |ring| {
                TrashRow::add(&mut rows, &files, ring, batch, &untitled)
            })??;
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.deleted_at));
        step("read-ends", &self.data_dir)?;
        self.vault_of(session)?;
        Ok(rows.into_iter().map(TrashView::from).collect())
    }

    /// Back into the list; the id it has now.
    pub fn restore(&self, session: u64, id: &str) -> Answer<String> {
        let vault = self.active(session)?;
        let _work = lock(&self.work);
        let untitled = self.untitled();
        let id = self
            .store
            .restore(&self.lease(session), &vault, id, &untitled)?;
        self.shell.changed();
        Ok(id)
    }

    /// Deletes a note in the trash for good. "Busy" while its move is not finished.
    pub fn purge(&self, session: u64, id: &str) -> Answer<()> {
        let vault = self.active(session)?;
        let _work = lock(&self.work);
        self.store.purge(&vault, id)?;
        self.shell.changed();
        Ok(())
    }

    pub fn versions(&self, session: u64, id: &str) -> Answer<VersionsView> {
        let vault = self.active(session)?;
        let now = self.read(session, &vault, id)?;
        let text = &now.plain.body;
        let versions = self.store.versions(
            &self.lease(session),
            &vault,
            id,
            &self.untitled(),
            |version, bytes, plain| VersionRow {
                id: version.to_string(),
                at: version.at,
                kind: version.kind,
                bytes: bytes.len() as u64,
                preview: Some(distinct_line(&plain.body, text)),
                same: plain.body == *text,
            },
        )?;
        Ok(VersionsView {
            enabled: self.plain.service.history().enabled(),
            versions,
        })
    }

    pub fn read_version(&self, session: u64, id: &str, version: &str) -> Answer<VersionText> {
        let vault = self.active(session)?;
        let plain =
            self.store
                .version(&self.lease(session), &vault, id, version, &self.untitled())?;
        step("read-ends", &self.data_dir)?;
        self.vault_of(session)?;
        Ok(VersionText {
            text: plain.body.clone(),
        })
    }

    /// Writes an earlier version's text over the note, after keeping the text it has now. The
    /// note's window opens it again.
    pub fn restore_version(&self, session: u64, id: &str, version: &str) -> Answer<SaveView> {
        let vault = self.active(session)?;
        let _work = lock(&self.work);
        for view in self.views_of(&vault, id) {
            self.save_view(session, &view)?;
        }
        let old =
            self.store
                .version(&self.lease(session), &vault, id, version, &self.untitled())?;
        let note = self.read(session, &vault, id)?;
        if !self.store.keep_version(&vault, id)? {
            return Err(SessionError::VersionsOff);
        }
        let mut open = OpenNote::new(self.next_opening(), note);
        open.set_draft(&old.body)?;
        let sealed = {
            let names = lock(&self.names);
            self.with_state(|state, now| {
                state
                    .keys(session, now)
                    .map(|keys| open.begin_save(&keys.ring, names.get()))
            })??
        };
        let saved = match sealed {
            Some(sealed) => self.store.write(&sealed)?.into(),
            None => SaveView::Saved,
        };
        if saved == SaveView::Saved {
            self.reload(session, &vault, id)?;
        }
        self.shell.changed();
        Ok(saved)
    }

    // ----- On the desktop -----------------------------------------------------------------------------

    /// The note gets a window on the desktop, or keeps the one it has. Its view in the notes area
    /// closes first.
    pub fn to_desktop(&self, session: u64, id: &str) -> Answer<Sticky> {
        let vault = self.active(session)?;
        let _work = lock(&self.work);
        if self.desk.label_of(&vault, id).is_none() {
            // Only a note that opens; its id is then one of the files'.
            let note = self.read(session, &vault, id)?;
            for view in self.views_of(&vault, &note.id) {
                self.close_view(session, &view)?;
            }
        }
        Ok(self.desk.add(vault, id))
    }

    /// The windows to build at the start, all covered.
    pub fn stickies(&self) -> Vec<Sticky> {
        self.desk.all()
    }

    pub fn is_sticky(&self, label: &str) -> bool {
        self.desk.of(label).is_some()
    }

    pub fn place_stickies(&self, places: &[(String, Bounds)]) {
        self.desk.place(places);
    }

    /// What the window `label` may know. Which note it shows is never said in this call.
    pub fn sticky_status(&self, label: &str) -> Answer<StickyStatus> {
        let sticky = self.desk.of(label).ok_or(LockedError::UnknownNote)?;
        let mut state = lock(&self.state);
        let session = state.open_session();
        let open =
            session.and_then(|session| Some(state.keys(session, (self.clock)()).ok()?.vault));
        Ok(StickyStatus {
            phase: state.phase(),
            session,
            other_vault: open.is_some_and(|vault| vault != sticky.vault),
            characters_missing: lock(&self.news).characters_missing,
        })
    }

    /// The window opens its own note; it names none.
    pub fn open_sticky(&self, session: u64, label: &str) -> Answer<NoteView> {
        let sticky = self.desk.of(label).ok_or(LockedError::UnknownNote)?;
        if self.vault_of(session)? != sticky.vault {
            return Err(LockedError::NoVault.into());
        }
        let vault = self.active(session)?;
        let _work = lock(&self.work);
        self.open_in(session, &vault, label, || {
            let sticky = self.desk.of(label).ok_or(LockedError::UnknownNote)?;
            Ok(sticky.id)
        })
    }

    /// The window goes from the desktop. Locked, it holds no text; unlocked, its text is saved.
    pub fn close_sticky(
        &self,
        session: Option<u64>,
        label: &str,
        opening: Option<u64>,
        text: Option<&str>,
    ) -> Answer<()> {
        if let Some(session) = session {
            match self.close(session, label, opening.unwrap_or_default(), text) {
                Err(error) if error.code() == NO_VIEW_CODE => {}
                closed => closed?,
            }
            // Also a note the page has not got yet, and so cannot name.
            self.leave(session, label)?;
        } else if lock(&self.state).has_view(label) {
            return Err(SessionError::Unsaved);
        }
        self.desk.remove(label);
        self.shell.changed();
        Ok(())
    }

    // ----- Moves ---------------------------------------------------------------------------------------

    fn moves(&self) -> Moves<'_> {
        Moves {
            service: &self.plain.service,
            locked: &self.store,
            sets: &self.plain.sets,
            reminders: &self.plain.reminders,
            places: &*self.shell,
            data_dir: &self.data_dir,
        }
    }

    /// Before the first list, the clean-up of earlier versions and every window: carries on what
    /// the last run left, as far as that needs no key.
    pub fn start(&self) {
        let _work = lock(&self.work);
        self.resume(None);
    }

    /// Carries on moves under way and keeps how they stand.
    fn resume(&self, session: Option<u64>) {
        let lease = session.map(|session| self.lease(session));
        let resumed = self
            .moves()
            .resume(lease.as_ref().map(|lease| lease as &dyn RingAccess));
        let mut news = lock(&self.news);
        match resumed {
            Ok(resumed) => news.moves.take_in(resumed),
            Err(error) => news.moves.error = Some(error.code()),
        }
        drop(news);
        self.look_for_reappeared();
        lock(&self.chores).moves_at = Some(Instant::now());
    }

    fn resume_now(&self) {
        let session = lock(&self.state).open_session();
        self.resume(session);
    }

    fn look_for_reappeared(&self) -> bool {
        match self.moves().reappeared() {
            Ok(found) => {
                let mut news = lock(&self.news);
                let changed = news.moves.reappeared != found;
                news.moves.reappeared = found;
                changed
            }
            Err(error) => {
                eprintln!("hangar-note: plaintext of locked notes was not looked for: {error}");
                false
            }
        }
    }

    /// The notes folder changed from outside: the plaintext of a locked note may be back.
    pub fn changed_outside(&self) {
        if self.look_for_reappeared() {
            self.shell.changed();
        }
    }

    /// After a move: whatever it answered, how things stand is asked anew.
    fn after_move(&self, session: Option<u64>, moved: Result<super::Moved, MoveError>) -> MoveView {
        let done = matches!(&moved, Ok(moved) if matches!(moved.outcome, Outcome::Done { .. }));
        if !done {
            self.resume(session);
        }
        self.shell.changed();
        let (moved, error) = match moved {
            Ok(moved) => (Some(moved), None),
            Err(error) => (None, Some(SessionError::from(error).code())),
        };
        MoveView {
            moved,
            error,
            moves: self.news().moves,
        }
    }

    /// Locks a private note away. The caller has closed its windows and ended a dictation or a
    /// chat in it.
    pub fn lock_note(&self, session: u64, folder: &NoteFolder, id: &str) -> Answer<MoveView> {
        let vault = self.active(session)?;
        let _work = lock(&self.work);
        let moved = self
            .moves()
            .lock_away(&self.lease(session), &vault, folder, id);
        Ok(self.after_move(Some(session), moved))
    }

    /// "Remove lock": the note becomes a private one again. Refused while a text typed into it is
    /// not in its file.
    pub fn remove_lock(&self, session: u64, id: &str) -> Answer<MoveView> {
        let vault = self.active(session)?;
        let _work = lock(&self.work);
        self.close_everywhere(session, &vault, id)?;
        self.flush();
        // A rescued text becomes a note of its own; what is left after this does not open.
        self.recover(session)?;
        if self.outbox.holds(&vault, id) {
            return Err(SessionError::Unsaved);
        }
        let note = self.read(session, &vault, id)?;
        let moved = self.moves().remove_lock(&self.lease(session), &note);
        Ok(self.after_move(Some(session), moved))
    }

    /// "Try again" for moves that stand still.
    pub fn resume_moves(&self) -> MovesView {
        let _work = lock(&self.work);
        self.resume_now();
        self.shell.changed();
        self.news().moves
    }

    /// Hidden plaintext without a record comes back into its scope's list, under `title`.
    pub fn bring_back(&self, scope: &str, title: &str) -> Answer<Vec<NoteKey>> {
        let _work = lock(&self.work);
        let back = self.moves().bring_back(scope, title);
        self.resume_now();
        self.shell.changed();
        Ok(back?)
    }

    /// Removes records nobody can read; refused while hidden plaintext is there.
    pub fn discard_damaged(&self) -> Answer<usize> {
        let _work = lock(&self.work);
        let gone = self.moves().discard_damaged();
        self.resume_now();
        self.shell.changed();
        Ok(gone?)
    }

    /// Gives a move up after a question; what stays of the plaintext side.
    pub fn discard(&self, journal: &str) -> Answer<Remains> {
        let _work = lock(&self.work);
        let remains = self.moves().discard(journal);
        self.resume_now();
        self.shell.changed();
        Ok(remains?)
    }

    /// The person keeps a plain note that came back as the note it is.
    pub fn accept_plain(&self, note: &NoteKey) -> Answer<()> {
        if !lock(&self.news).moves.reappeared.contains(note) {
            return Err(LockedError::UnknownNote.into());
        }
        self.moves().accept_plain(note)?;
        self.changed_outside();
        Ok(())
    }
}

pub(super) fn code_file_text(heading: &str, code: &str) -> Answer<Zeroizing<String>> {
    let heading = crate::notes::validate_title(heading)
        .map_err(|_| LockedError::InvalidTitle("no heading of one line"))?;
    Ok(Zeroizing::new(format!("{heading}\n\n{code}\n")))
}

/// Neither key, title nor text.
impl std::fmt::Debug for LockedNotes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LockedNotes")
            .field("state", &*lock(&self.state))
            .finish_non_exhaustive()
    }
}
