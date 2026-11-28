//! How long ago a note changed, for the notes list. Ported from `relativeTime` in
//! `src/format.ts`. The frontend words the result with `Intl.RelativeTimeFormat` and
//! `Intl.DateTimeFormat`; here only the step is decided, and the window words it (the plural texts
//! of the i18n module, a date through `GetDateFormatEx`), so no unit needs a table of its own.

const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;

/// The step of [`relative_time`]. `DaysAgo(1)` reads as "yesterday" (`numeric: "auto"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelativeTime {
    /// Under a minute ago, or in the future.
    Now,
    MinutesAgo(u32),
    HoursAgo(u32),
    DaysAgo(u32),
    /// A week ago or longer: a short date ("Jan 5"), with the year when it is not the current one
    /// in local time.
    Date,
}

/// "just now", "5 minutes ago", "yesterday", up to a week; older times as a date. `then` and `now`
/// are Unix times in milliseconds. A time in the future (clock skew, another machine) counts as
/// now.
pub fn relative_time(then: i64, now: i64) -> RelativeTime {
    let age = now.saturating_sub(then).max(0);
    let count = |unit: i64| u32::try_from(age / unit).unwrap_or(u32::MAX);
    if age < MINUTE_MS {
        RelativeTime::Now
    } else if age < HOUR_MS {
        RelativeTime::MinutesAgo(count(MINUTE_MS))
    } else if age < DAY_MS {
        RelativeTime::HoursAgo(count(HOUR_MS))
    } else if age < 7 * DAY_MS {
        RelativeTime::DaysAgo(count(DAY_MS))
    } else {
        RelativeTime::Date
    }
}

#[cfg(test)]
mod tests {
    //! The cases of "relativeTime" in `src/format.test.ts`, with the step in place of the English
    //! wording. `shortTime` and `captureStamp` are the operating system's formatting.
    use super::*;

    /// `Date.UTC(2026, 10, 26, 12, 0, 0)`.
    const NOW: i64 = 1_795_694_400_000;

    // format.test.ts, "relativeTime": "says how long ago within a week".
    #[test]
    fn says_how_long_ago_within_a_week() {
        assert_eq!(relative_time(NOW - 10_000, NOW), RelativeTime::Now);
        assert_eq!(
            relative_time(NOW - 5 * 60_000, NOW),
            RelativeTime::MinutesAgo(5)
        );
        // "yesterday".
        assert_eq!(
            relative_time(NOW - 24 * 3_600_000, NOW),
            RelativeTime::DaysAgo(1)
        );
        // A time in the future counts as now.
        assert_eq!(relative_time(NOW + 60_000, NOW), RelativeTime::Now);
    }

    // "names the date for older notes": "Jan 5" and "Jan 5, 2024".
    #[test]
    fn names_the_date_for_older_notes() {
        // Date.UTC(2026, 0, 5, 12) and Date.UTC(2024, 0, 5, 12).
        assert_eq!(relative_time(1_767_614_400_000, NOW), RelativeTime::Date);
        assert_eq!(relative_time(1_704_456_000_000, NOW), RelativeTime::Date);
    }

    #[test]
    fn steps_change_at_their_bounds() {
        assert_eq!(relative_time(NOW - 59_999, NOW), RelativeTime::Now);
        assert_eq!(
            relative_time(NOW - 60_000, NOW),
            RelativeTime::MinutesAgo(1)
        );
        assert_eq!(relative_time(NOW - HOUR_MS, NOW), RelativeTime::HoursAgo(1));
        assert_eq!(
            relative_time(NOW - 7 * DAY_MS + 1, NOW),
            RelativeTime::DaysAgo(6)
        );
        assert_eq!(relative_time(NOW - 7 * DAY_MS, NOW), RelativeTime::Date);
        assert_eq!(relative_time(i64::MIN, i64::MAX), RelativeTime::Date);
    }
}
