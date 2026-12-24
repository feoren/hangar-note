use std::cell::Cell;
use std::fs;
use std::rc::Rc;
use std::sync::atomic::Ordering;

use hangar_team_crypto::notes::KeyRing;

use super::state::{HANDOVER_MS, STANDBY_HANDOVER_MS};
use super::tests::{Setup, BODY, NAMES, UNTITLED};
use super::*;

const MINUTE: u64 = 60_000;

/// Stands in for the key and says when it is gone.
struct Dummy(Rc<Cell<bool>>);

impl Drop for Dummy {
    fn drop(&mut self) {
        self.0.set(true);
    }
}

fn dummy() -> (Dummy, Rc<Cell<bool>>) {
    let gone = Rc::new(Cell::new(false));
    (Dummy(gone.clone()), gone)
}

fn at(millis: u64) -> Now {
    Now {
        monotonic: millis,
        wall: 1_700_000_000_000 + millis,
    }
}

type State = LockState<Dummy, String>;

/// An open state with one view, "note", holding "old".
fn open() -> (State, u64, Rc<Cell<bool>>) {
    let mut state = State::new(IdleLimit::Five);
    let session = state.begin_unlock().unwrap();
    let (keys, gone) = dummy();
    state.unlocked(session, keys, at(0)).unwrap();
    state
        .open_view(session, at(0), "note", "old".to_owned())
        .unwrap();
    (state, session, gone)
}

fn texts(finished: Option<Finished<Vec<(String, String)>>>) -> Vec<(String, String)> {
    finished.unwrap().sealed
}

#[test]
fn unlocking_and_failing_to() {
    let mut state = State::new(IdleLimit::Five);
    assert_eq!(state.phase(), Phase::Locked);
    assert_eq!(state.keys(0, at(0)).err(), Some(Refused::Locked));
    let first = state.begin_unlock().unwrap();
    assert_eq!(state.phase(), Phase::Unlocking);
    assert_eq!(state.begin_unlock(), None);
    assert_eq!(state.keys(first, at(0)).err(), Some(Refused::Locked));
    state.unlock_failed(first);
    assert_eq!(state.phase(), Phase::Locked);

    let second = state.begin_unlock().unwrap();
    // The first prompt's answers come late.
    state.unlock_failed(first);
    let (keys, gone) = dummy();
    assert_eq!(state.unlocked(first, keys, at(0)), Err(Refused::Late));
    assert!(gone.get());
    assert_eq!(state.phase(), Phase::Unlocking);
    let (keys, gone) = dummy();
    state.unlocked(second, keys, at(0)).unwrap();
    assert_eq!(state.phase(), Phase::Unlocked);
    assert!(state.keys(second, at(1)).is_ok() && !gone.get());
    assert_eq!(state.begin_unlock(), None);
}

#[test]
fn a_confirmation_after_the_lock_opens_nothing() {
    let mut state = State::new(IdleLimit::Five);
    let session = state.begin_unlock().unwrap();
    assert_eq!(state.lock(LockReason::Session, at(0)), Step::Locked);
    let (keys, gone) = dummy();
    assert_eq!(state.unlocked(session, keys, at(1)), Err(Refused::Late));
    assert!(gone.get());
    assert_eq!(state.phase(), Phase::Locked);
    // Nor into the next attempt.
    state.begin_unlock().unwrap();
    let (keys, _) = dummy();
    assert_eq!(state.unlocked(session, keys, at(2)), Err(Refused::Late));
    assert_eq!(state.phase(), Phase::Unlocking);
}

#[test]
fn every_reason_locks_and_the_key_goes_after_the_handover() {
    for reason in [
        LockReason::Person,
        LockReason::Idle,
        LockReason::Session,
        LockReason::Standby,
        LockReason::Quit,
    ] {
        let (mut state, session, gone) = open();
        assert_eq!(state.lock(reason, at(10)), Step::Cover(reason));
        assert_eq!(state.phase(), Phase::Locking);
        assert_eq!(state.keys(session, at(10)).err(), Some(Refused::Late));
        assert_eq!(state.lock(reason, at(11)), Step::Nothing);
        // Typed at the moment of locking: still taken.
        state
            .update_view(session, "note", |text| text.push_str(" and new"))
            .unwrap();
        assert!(!gone.get());
        assert_eq!(state.answered(session, "note", at(12)), Step::Finish);
        let finished = state.finish(|_, texts| {
            assert!(!gone.get());
            texts
        });
        assert!(gone.get());
        assert_eq!(state.phase(), Phase::Locked);
        assert_eq!(
            finished,
            Some(Finished {
                sealed: vec![("note".to_owned(), "old and new".to_owned())],
                unanswered: Vec::new(),
            })
        );
        assert_eq!(state.lock(reason, at(13)), Step::Nothing);
        assert!(state.finish(|_, texts| texts).is_none());
    }
}

#[test]
fn without_a_view_there_is_nothing_to_wait_for() {
    let (mut state, session, gone) = open();
    assert_eq!(
        state.close_view(session, at(0), "note", |_, text| Ok::<_, ()>(text.clone())),
        Ok(Ok("old".to_owned()))
    );
    let _ = state.lock(LockReason::Person, at(1));
    assert_eq!(state.tick(at(1)), Step::Finish);
    assert!(texts(state.finish(|_, texts| texts)).is_empty());
    assert!(gone.get());
}

#[test]
fn a_view_that_does_not_answer_neither_holds_the_key_nor_loses_its_draft() {
    let (mut state, session, gone) = open();
    state
        .open_view(session, at(0), "area", "other".to_owned())
        .unwrap();
    let _ = state.lock(LockReason::Session, at(100));
    assert_eq!(state.answered(session, "area", at(200)), Step::Nothing);
    assert_eq!(state.tick(at(100 + HANDOVER_MS - 1)), Step::Nothing);
    assert_eq!(state.tick(at(100 + HANDOVER_MS)), Step::Finish);
    let finished = state.finish(|_, texts| texts).unwrap();
    assert_eq!(finished.unanswered, ["note"]);
    assert_eq!(finished.sealed.len(), 2);
    assert!(gone.get());
    // Its answer comes late.
    assert_eq!(
        state.update_view(session, "note", |_| ()),
        Err(Refused::Late)
    );
    assert_eq!(state.answered(session, "note", at(9999)), Step::Nothing);
}

#[test]
fn a_failing_or_panicking_seal_does_not_keep_the_key() {
    let (mut state, _, gone) = open();
    let _ = state.lock(LockReason::Person, at(1));
    let finished = state.finish(|_, _| Err::<(), _>("failed")).unwrap();
    assert_eq!(finished.sealed, Err("failed"));
    assert!(gone.get());
    assert_eq!(state.phase(), Phase::Locked);

    let (mut state, _, gone) = open();
    let _ = state.lock(LockReason::Person, at(1));
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        state.finish(|_, _| panic!("seal"));
    }));
    assert!(caught.is_err() && gone.get());
    assert_eq!(state.phase(), Phase::Locked);
}

#[test]
fn every_command_checks_the_limit_and_input_does_not_bring_it_back() {
    type Call = fn(&mut State, u64, Now) -> Result<(), Refused>;
    let calls: [Call; 4] = [
        |state, session, now| {
            state
                .close_view(session, now, "note", |_, _| Err::<(), _>(()))
                .map(drop)
        },
        |state, session, now| state.keys(session, now).map(drop),
        |state, session, now| state.input(session, now),
        |state, session, now| state.open_view(session, now, "b", String::new()),
    ];
    for call in calls {
        let (mut state, session, _) = open();
        call(&mut state, session, at(5 * MINUTE - 1)).unwrap();
        let (mut state, session, _) = open();
        assert_eq!(
            call(&mut state, session, at(5 * MINUTE)),
            Err(Refused::Expired)
        );
        assert_eq!(state.phase(), Phase::Locking);
        assert_eq!(
            call(&mut state, session, at(5 * MINUTE)),
            Err(Refused::Late)
        );
        // The draft of the expired session still comes along.
        state.update_view(session, "note", |_| ()).unwrap();
    }
}

#[test]
fn input_extends_and_the_setting_counts_at_once() {
    let (mut state, session, _) = open();
    state.input(session, at(4 * MINUTE)).unwrap();
    assert_eq!(state.tick(at(8 * MINUTE)), Step::Nothing);
    // A key alone is no input.
    state.keys(session, at(8 * MINUTE)).unwrap();
    assert_eq!(state.tick(at(9 * MINUTE)), Step::Cover(LockReason::Idle));

    let (mut state, session, _) = open();
    state.set_limit(IdleLimit::Fifteen);
    assert_eq!(state.tick(at(14 * MINUTE)), Step::Nothing);
    state.set_limit(IdleLimit::One);
    assert_eq!(state.tick(at(14 * MINUTE)), Step::Cover(LockReason::Idle));
    assert_eq!(state.input(session, at(14 * MINUTE)), Err(Refused::Late));
    for (minutes, limit) in [(1, 1), (5, 5), (15, 15), (0, 5), (600, 5)] {
        assert_eq!(IdleLimit::from_minutes(minutes).minutes(), limit);
    }
}

#[test]
fn the_earlier_of_both_clocks_locks() {
    let still = at(0);
    // The monotonic clock stood still in standby; the wall clock was set back.
    for now in [
        Now {
            wall: still.wall + 5 * MINUTE,
            ..still
        },
        Now {
            monotonic: 5 * MINUTE,
            wall: 0,
        },
    ] {
        let (mut state, _, _) = open();
        assert_eq!(state.tick(now), Step::Cover(LockReason::Idle));
    }
}

#[test]
fn calls_of_an_ended_session_are_late_in_the_next_one() {
    let (mut state, old, _) = open();
    let _ = state.lock(LockReason::Person, at(1));
    let _ = state.finish(|_, _| ());
    let new = state.begin_unlock().unwrap();
    assert_ne!(new, old);
    let (keys, gone) = dummy();
    state.unlocked(new, keys, at(2)).unwrap();
    state
        .open_view(new, at(2), "note", "new".to_owned())
        .unwrap();
    assert_eq!(state.keys(old, at(3)).err(), Some(Refused::Late));
    assert_eq!(state.input(old, at(3)), Err(Refused::Late));
    assert_eq!(
        state.update_view(old, "note", |text| text.clear()),
        Err(Refused::Late)
    );
    assert_eq!(
        state.close_view(old, at(3), "note", |_, _| Ok::<_, ()>(())),
        Err(Refused::Late)
    );
    let _ = state.lock(LockReason::Person, at(4));
    // An old view's answer does not count for the new one.
    assert_eq!(state.answered(old, "note", at(4)), Step::Nothing);
    assert_eq!(
        texts(state.finish(|_, texts| texts)),
        [("note".to_owned(), "new".to_owned())]
    );
    assert!(gone.get());
}

#[test]
fn debug_shows_neither_key_nor_text() {
    let (state, _, _) = open();
    let shown = format!("{state:?}");
    assert!(
        shown.contains("Unlocked") && !shown.contains("old"),
        "{shown}"
    );
}

// ----- With the store ------------------------------------------------------------------------

/// The state with a real ring and note, open in one view, and its session.
fn open_store(s: &Setup) -> (LockState<KeyRing, OpenNote>, u64) {
    s.create();
    let mut state = LockState::new(IdleLimit::Five);
    let session = state.begin_unlock().unwrap();
    state.unlocked(session, s.ring.clone(), at(0)).unwrap();
    state
        .open_view(session, at(0), "note", OpenNote::new(1, s.note()))
        .unwrap();
    (state, session)
}

/// Locks with whatever the views hold; the sealed texts lie in the outbox afterwards.
fn lock_into(state: &mut LockState<KeyRing, OpenNote>, outbox: &Outbox) {
    let _ = state.lock(LockReason::Session, at(1));
    let finished = state
        .finish(|ring, views| seal_open_notes(|_| Some(ring), &views, NAMES))
        .unwrap();
    let (sealed, lost) = finished.sealed;
    assert!(lost.is_empty());
    outbox.add(sealed);
    assert_eq!(state.phase(), Phase::Locked);
}

#[test]
fn locking_saves_the_draft_without_the_key() {
    let s = Setup::new("lock-saves");
    let (mut state, session) = open_store(&s);
    // Two views of one note with the same text save it once.
    state
        .open_view(session, at(0), "area", OpenNote::new(1, s.note()))
        .unwrap();
    for view in ["note", "area"] {
        state
            .update_view(session, view, |open| open.set_draft("typed"))
            .unwrap()
            .unwrap();
    }
    let outbox = Outbox::default();
    lock_into(&mut state, &outbox);
    let done = outbox.flush(&s.store);
    assert!(matches!(done[..], [(_, Kept::Saved(Saved::Saved { .. }))]));
    assert!(outbox.is_empty());
    assert_eq!(s.note().plain.body.as_str(), "typed");
    assert_eq!(s.rows().len(), 1);
}

#[test]
fn an_unchanged_note_leaves_nothing_to_write() {
    let s = Setup::new("lock-unchanged");
    let (mut state, session) = open_store(&s);
    state
        .update_view(session, "note", |open| {
            open.set_draft("typed").unwrap();
            open.set_draft(BODY).unwrap();
        })
        .unwrap();
    let outbox = Outbox::default();
    lock_into(&mut state, &outbox);
    assert!(outbox.is_empty());
}

#[test]
fn when_saving_and_rescue_fail_it_is_locked_and_the_text_comes_back() {
    let s = Setup::new("lock-disk-gone");
    let (mut state, session) = open_store(&s);
    state
        .update_view(session, "note", |open| open.set_draft("typed"))
        .unwrap()
        .unwrap();
    s.writable.store(false, Ordering::SeqCst);
    fs::create_dir_all(s.rescue_folder().parent().unwrap()).unwrap();
    fs::write(s.rescue_folder(), b"x").unwrap();
    let outbox = Outbox::default();
    lock_into(&mut state, &outbox);
    for _ in 0..2 {
        assert!(outbox.flush(&s.store).is_empty());
        assert!(!outbox.is_empty());
    }
    assert!(!format!("{outbox:?}").contains("typed"));

    // Unlocked again, still no disk: the text can be shown.
    let waiting = outbox.waiting(&s.vault);
    let plain = waiting[0].open(&s.ring, UNTITLED).unwrap();
    assert_eq!(plain.body.as_str(), "typed");
    // The rescue folder works first, then the notes folder.
    fs::remove_file(s.rescue_folder()).unwrap();
    assert!(matches!(outbox.flush(&s.store)[..], [(_, Kept::Rescued)]));
    assert!(outbox.is_empty());
    s.writable.store(true, Ordering::SeqCst);
    let made = s.store.recover(&s.ring, &s.vault, UNTITLED).unwrap();
    assert_eq!(s.read(&made[0]).unwrap().plain.body.as_str(), "typed");
    assert_eq!(s.note().plain.body.as_str(), BODY);
}

#[test]
fn a_draft_is_limited_while_typing_and_survives_a_save_of_an_earlier_one() {
    let s = Setup::new("lock-draft");
    s.create();
    let mut open = OpenNote::new(1, s.note());
    open.set_draft("first").unwrap();
    let big = "x".repeat(crate::notes::MAX_NOTE_BYTES + 1);
    assert!(matches!(open.set_draft(&big), Err(LockedError::TooLarge)));
    assert_eq!(open.draft(), Some("first"));
    let first = open.begin_save(&s.ring, NAMES).unwrap().unwrap();
    assert!(open.begin_save(&s.ring, NAMES).unwrap().is_none());
    open.set_draft("second").unwrap();
    s.store.write(&first).unwrap();
    open.saved(s.note());
    assert_eq!(open.draft(), Some("second"));
    let second = open.begin_save(&s.ring, NAMES).unwrap().unwrap();
    s.store.write(&second).unwrap();
    open.saved(s.note());
    assert_eq!(open.draft(), None);
    assert_eq!(open.note().plain.body.as_str(), "second");
}

// ----- Conditions of the second review ---------------------------------------------------------

#[test]
fn standby_waits_less_also_while_locking_for_another_reason() {
    for reason in [
        LockReason::Person,
        LockReason::Idle,
        LockReason::Session,
        LockReason::Standby,
        LockReason::Quit,
    ] {
        let wait = reason.handover_ms();
        let expected = if reason == LockReason::Standby {
            STANDBY_HANDOVER_MS
        } else {
            HANDOVER_MS
        };
        assert_eq!(wait, expected);
        let (mut state, _, _) = open();
        let _ = state.lock(reason, at(0));
        assert_eq!(state.tick(at(wait - 1)), Step::Nothing);
        assert_eq!(state.tick(at(wait)), Step::Finish);
    }
    let (mut state, _, _) = open();
    let _ = state.lock(LockReason::Person, at(0));
    assert_eq!(
        state.lock(LockReason::Standby, at(100)),
        Step::Cover(LockReason::Standby)
    );
    // Never longer again.
    assert_eq!(state.lock(LockReason::Quit, at(200)), Step::Nothing);
    assert_eq!(state.tick(at(100 + STANDBY_HANDOVER_MS)), Step::Finish);
    // Nor does standby near the end add time.
    let (mut state, _, _) = open();
    let _ = state.lock(LockReason::Person, at(0));
    assert_eq!(
        state.lock(LockReason::Standby, at(HANDOVER_MS - 10)),
        Step::Nothing
    );
    assert_eq!(state.tick(at(HANDOVER_MS)), Step::Finish);
}

#[test]
fn a_view_that_closes_loses_its_text_neither_to_the_limit_nor_to_a_failed_seal() {
    let s = Setup::new("lock-close");
    let (mut state, session) = open_store(&s);
    state
        .update_view(session, "note", |open| open.set_draft("typed"))
        .unwrap()
        .unwrap();
    let failed = state.close_view(session, at(1), "note", |_, _| Err::<(), _>("full"));
    assert_eq!(failed, Ok(Err("full")));
    let late = state.close_view(session, at(5 * MINUTE), "note", |_, _| Ok::<_, ()>(()));
    assert_eq!(late, Err(Refused::Expired));
    let finished = state
        .finish(|ring, views| seal_open_notes(|_| Some(ring), &views, NAMES))
        .unwrap();
    assert_eq!(finished.sealed.0.len(), 1);
}

#[test]
fn a_view_with_a_text_is_not_opened_over() {
    let (mut state, session, _) = open();
    assert_eq!(
        state.open_view(session, at(1), "note", "other".to_owned()),
        Err(Refused::Taken)
    );
    let _ = state.lock(LockReason::Person, at(1));
    assert_eq!(
        texts(state.finish(|_, texts| texts)),
        [("note".to_owned(), "old".to_owned())]
    );
}

#[test]
fn a_text_undone_during_a_save_is_still_a_text_to_save() {
    let s = Setup::new("lock-undo");
    s.create();
    let mut open = OpenNote::new(1, s.note());
    open.set_draft("typed").unwrap();
    let saving = open.begin_save(&s.ring, NAMES).unwrap().unwrap();
    // Already on its way: locking does not seal it a second time.
    assert_eq!(open.draft(), None);
    open.set_draft(BODY).unwrap();
    assert_eq!(open.draft(), Some(BODY));
    s.store.write(&saving).unwrap();
    open.saved(s.note());
    assert_eq!(open.draft(), Some(BODY));
    let undone = open.begin_save(&s.ring, NAMES).unwrap().unwrap();
    s.store.write(&undone).unwrap();
    open.saved(s.note());
    assert_eq!(open.draft(), None);
    assert_eq!(s.note().plain.body.as_str(), BODY);

    // A save that failed: its text can be saved again.
    open.set_draft("again").unwrap();
    open.begin_save(&s.ring, NAMES).unwrap().unwrap();
    open.save_ended();
    assert_eq!(open.draft(), Some("again"));
}
