//! The one place for notices in the notes area: a slot in the footer, never two notices on top of
//! each other. Ported from `src/notices.ts`:
//!
//! - One slot per kind: a new notice replaces the old one of its kind.
//! - Rank: "text not saved" before an error before an info. The highest kind present is shown.
//! - A new notice drops older notices of a lower rank (they are stale now); a new one of a lower
//!   rank waits behind a higher one and shows once that one is gone.
//! - An info goes after [`INFO_MS`] (the window pauses the timer while the pointer or the focus is
//!   on it); errors and "not saved" stay until they are fixed or dismissed.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoticeKind {
    Unsaved,
    Error,
    Info,
}

/// Highest rank first.
pub const NOTICE_KINDS: [NoticeKind; 3] =
    [NoticeKind::Unsaved, NoticeKind::Error, NoticeKind::Info];

pub fn notice_rank(kind: NoticeKind) -> u8 {
    match kind {
        NoticeKind::Unsaved => 3,
        NoticeKind::Error => 2,
        NoticeKind::Info => 1,
    }
}

/// How long an info stays, in milliseconds.
pub const INFO_MS: u64 = 6000;

/// One slot per kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeSlots<T> {
    pub unsaved: Option<T>,
    pub error: Option<T>,
    pub info: Option<T>,
}

impl<T> Default for NoticeSlots<T> {
    fn default() -> Self {
        Self {
            unsaved: None,
            error: None,
            info: None,
        }
    }
}

impl<T: PartialEq> NoticeSlots<T> {
    pub fn get(&self, kind: NoticeKind) -> Option<&T> {
        match kind {
            NoticeKind::Unsaved => self.unsaved.as_ref(),
            NoticeKind::Error => self.error.as_ref(),
            NoticeKind::Info => self.info.as_ref(),
        }
    }

    fn slot(&mut self, kind: NoticeKind) -> &mut Option<T> {
        match kind {
            NoticeKind::Unsaved => &mut self.unsaved,
            NoticeKind::Error => &mut self.error,
            NoticeKind::Info => &mut self.info,
        }
    }

    /// `notice` takes the slot of `kind` and drops older notices of a lower rank.
    pub fn put(mut self, kind: NoticeKind, notice: T) -> Self {
        *self.slot(kind) = Some(notice);
        for other in NOTICE_KINDS {
            if notice_rank(other) < notice_rank(kind) {
                *self.slot(other) = None;
            }
        }
        self
    }

    /// Empties the slot of `kind`, or only when it still holds `notice` (a timer's own notice).
    pub fn clear(mut self, kind: NoticeKind, notice: Option<&T>) -> Self {
        let slot = self.slot(kind);
        if notice.is_none() || slot.as_ref() == notice {
            *slot = None;
        }
        self
    }

    /// The notice the slot shows: the one of the highest rank, `None` when there is none.
    pub fn shown(&self) -> Option<(NoticeKind, &T)> {
        NOTICE_KINDS
            .into_iter()
            .find_map(|kind| self.get(kind).map(|notice| (kind, notice)))
    }
}

/// How long a notice of `kind` stays on its own in milliseconds, `None` for "until fixed or
/// dismissed".
pub fn notice_lifetime(kind: NoticeKind) -> Option<u64> {
    (kind == NoticeKind::Info).then_some(INFO_MS)
}

#[cfg(test)]
mod tests {
    //! The cases of `src/notices.test.ts`, one test per `it`, same inputs and expectations.
    use super::NoticeKind::{Error, Info, Unsaved};
    use super::*;

    fn empty() -> NoticeSlots<&'static str> {
        NoticeSlots::default()
    }

    // notices.test.ts, "the notice slot": "shows nothing at first".
    #[test]
    fn shows_nothing_at_first() {
        assert_eq!(empty().shown(), None);
    }

    // "replaces a notice with a new one of its kind".
    #[test]
    fn replaces_a_notice_with_a_new_one_of_its_kind() {
        let slots = empty().put(Info, "deleted A").put(Info, "deleted B");
        assert_eq!(slots.shown(), Some((Info, &"deleted B")));
    }

    // "ranks not saved before an error before an info".
    #[test]
    fn ranks_not_saved_before_an_error_before_an_info() {
        let slots = empty()
            .put(Unsaved, "not saved")
            .put(Error, "disk full")
            .put(Info, "copied");
        assert_eq!(slots.shown(), Some((Unsaved, &"not saved")));
        let slots = slots.clear(Unsaved, None);
        assert_eq!(slots.shown(), Some((Error, &"disk full")));
        let slots = slots.clear(Error, None);
        assert_eq!(slots.shown(), Some((Info, &"copied")));
    }

    // "drops older notices of a lower rank when a higher one comes".
    #[test]
    fn drops_older_notices_of_a_lower_rank_when_a_higher_one_comes() {
        let slots = empty().put(Info, "deleted A").put(Error, "disk full");
        assert_eq!(slots.info, None);
        let slots = slots.put(Unsaved, "not saved");
        assert_eq!(slots.error, None);
        let slots = slots.clear(Unsaved, None);
        assert_eq!(slots.shown(), None);
    }

    // "lets a timer clear only its own notice".
    #[test]
    fn lets_a_timer_clear_only_its_own_notice() {
        let second = empty().put(Info, "deleted A").put(Info, "deleted B");
        assert_eq!(second.clone().clear(Info, Some(&"deleted A")), second);
        assert_eq!(second.clear(Info, Some(&"deleted B")).shown(), None);
        assert_eq!(empty().clear(Error, None), empty());
    }

    // "lets only an info go on its own".
    #[test]
    fn lets_only_an_info_go_on_its_own() {
        assert_eq!(notice_lifetime(Info), Some(INFO_MS));
        assert_eq!(INFO_MS, 6000);
        assert_eq!(notice_lifetime(Error), None);
        assert_eq!(notice_lifetime(Unsaved), None);
    }
}
