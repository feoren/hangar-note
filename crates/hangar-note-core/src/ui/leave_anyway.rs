//! Leaving a note whose text cannot be saved (ADR 0001, "Leaving an unsaved note"). The first
//! try keeps the note open and offers to copy its text; a second try within [`LEAVE_ANYWAY_MS`]
//! leaves anyway, as "Quit" does in the backend, so a note that can never save cannot trap the
//! person on it. Ported from `src/leaveAnyway.ts`; the clock comes in from outside.

/// Milliseconds within which a second try leaves.
pub const LEAVE_ANYWAY_MS: u64 = 10_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeaveAnyway {
    refused_at: Option<u64>,
}

impl LeaveAnyway {
    pub fn new() -> Self {
        Self::default()
    }

    /// A try to leave at `now` (milliseconds) failed to save. `true`: it is the second within
    /// [`LEAVE_ANYWAY_MS`] of the first, so leave without the text. `false`: the first, so stay
    /// and warn. A clock that went back counts as a first try.
    pub fn refused(&mut self, now: u64) -> bool {
        let second = self
            .refused_at
            .and_then(|at| now.checked_sub(at))
            .is_some_and(|since| since < LEAVE_ANYWAY_MS);
        self.refused_at = if second { None } else { Some(now) };
        second
    }

    /// A save worked or the note was left: the next refusal is a first one again.
    pub fn reset(&mut self) {
        self.refused_at = None;
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `src/leaveAnyway.test.ts`, one test per `it`, same inputs and expectations.
    use super::*;

    const START: u64 = 1_000_000;

    // leaveAnyway.test.ts: "stays on the first refusal and leaves on a second one within ten
    // seconds".
    #[test]
    fn stays_on_the_first_refusal_and_leaves_on_a_second_one_within_ten_seconds() {
        let mut guard = LeaveAnyway::new();
        assert!(!guard.refused(START));
        assert!(guard.refused(START + LEAVE_ANYWAY_MS - 1));
        // Left: the next note starts over.
        assert!(!guard.refused(START + LEAVE_ANYWAY_MS - 1));
    }

    // "counts a try after ten seconds as a first one again".
    #[test]
    fn counts_a_try_after_ten_seconds_as_a_first_one_again() {
        let mut guard = LeaveAnyway::new();
        assert!(!guard.refused(START));
        assert!(!guard.refused(START + LEAVE_ANYWAY_MS));
        assert!(guard.refused(START + LEAVE_ANYWAY_MS + 1));
    }

    // "forgets a refusal once a save worked".
    #[test]
    fn forgets_a_refusal_once_a_save_worked() {
        let mut guard = LeaveAnyway::new();
        assert!(!guard.refused(START));
        guard.reset();
        assert!(!guard.refused(START + 1));
    }

    // "does not leave when the clock went back".
    #[test]
    fn does_not_leave_when_the_clock_went_back() {
        let mut guard = LeaveAnyway::new();
        assert!(!guard.refused(START));
        assert!(!guard.refused(START - 1));
    }
}
