//! The notification area host, as the Linux watcher concludes it from its looks (ADR 0035). Pure,
//! so the rules run on every platform; the D-Bus questions stay in the app.

/// How many looks in a row, with the screen unlocked, must find no host before it counts as lost.
pub const MISSES_BEFORE_LOSS: u8 = 2;

/// What the desktop's notification area host is taken to be, from the watcher's looks. GNOME
/// switches its AppIndicator extension off while the screen is locked, so a look that finds no
/// host during the lock says nothing: the last conclusion holds (for the app's `tray::present`
/// too). Outside a lock one miss may be a hiccup, so the host counts as lost only after
/// [`MISSES_BEFORE_LOSS`] misses in a row; its return counts at once. The very first look just
/// records, so a desktop that never had a host is not a loss.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostWatch {
    shown: bool,
    misses: u8,
    looked: bool,
}

impl Default for HostWatch {
    fn default() -> Self {
        Self::new()
    }
}

impl HostWatch {
    pub const fn new() -> Self {
        Self {
            shown: true,
            misses: 0,
            looked: false,
        }
    }

    /// Whether the host is taken to be there now.
    pub const fn shown(&self) -> bool {
        self.shown
    }

    /// Takes one look: `host` is whether a host is registered, `locked` whether the screen is
    /// locked. Returns true when this look shows the host is really gone (it was there before).
    pub fn look(&mut self, host: bool, locked: bool) -> bool {
        if locked {
            // Neither a host nor a miss: the extension may be off for the lock. A miss just before
            // the lock may have been the lock itself, so the count starts again.
            self.misses = 0;
            return false;
        }
        if !self.looked {
            self.looked = true;
            self.shown = host;
            return false;
        }
        if host {
            self.shown = true;
            self.misses = 0;
            return false;
        }
        self.misses = self.misses.saturating_add(1);
        if self.misses >= MISSES_BEFORE_LOSS && self.shown {
            self.shown = false;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The watcher's conclusion about the host, look by look: `(host, locked)` and whether the
    /// look showed a real loss.
    fn looks(watch: &mut HostWatch, sequence: &[(bool, bool)]) -> Vec<bool> {
        sequence
            .iter()
            .map(|(host, locked)| watch.look(*host, *locked))
            .collect()
    }

    #[test]
    fn a_screen_lock_that_switches_the_host_off_loses_nothing() {
        let mut watch = HostWatch::new();
        assert_eq!(looks(&mut watch, &[(true, false)]), [false]);
        // GNOME locks: the extension goes, however long the lock lasts.
        assert_eq!(looks(&mut watch, &[(false, true); 5]), [false; 5]);
        assert!(watch.shown());
        // Unlocked: the host is back at once (or a miss that does not count yet).
        assert_eq!(looks(&mut watch, &[(true, false)]), [false]);
        assert!(watch.shown());
        // A host that is still off right after the unlock is one miss, not yet a loss.
        let mut slow = HostWatch::new();
        looks(&mut slow, &[(true, false), (false, true), (false, false)]);
        assert!(slow.shown());
    }

    #[test]
    fn one_miss_is_a_hiccup_two_in_a_row_are_a_loss() {
        let mut watch = HostWatch::new();
        looks(&mut watch, &[(true, false)]);
        assert_eq!(looks(&mut watch, &[(false, false)]), [false]);
        assert!(watch.shown());
        // The host answers again: the count starts over.
        assert_eq!(
            looks(&mut watch, &[(true, false), (false, false)]),
            [false, false]
        );
        assert!(watch.shown());
        // A miss, a lock, a miss: the lock breaks the row.
        assert_eq!(
            looks(&mut watch, &[(false, true), (false, false)]),
            [false, false]
        );
        assert!(watch.shown());
        // Two in a row: lost, once; further misses report nothing more.
        assert_eq!(
            looks(
                &mut watch,
                &[
                    (true, false),
                    (false, false),
                    (false, false),
                    (false, false)
                ]
            ),
            [false, false, true, false]
        );
        assert!(!watch.shown());
        // Back at once.
        assert_eq!(looks(&mut watch, &[(true, false)]), [false]);
        assert!(watch.shown());
    }

    #[test]
    fn a_desktop_that_never_had_a_host_is_no_loss() {
        let mut watch = HostWatch::new();
        // The first look records; the icon is not reachable from then on, and nothing is lost.
        assert_eq!(
            looks(
                &mut watch,
                &[(false, false), (false, false), (false, false)]
            ),
            [false; 3]
        );
        assert!(!watch.shown());
        // A start in the middle of a lock records nothing yet.
        let mut locked = HostWatch::new();
        assert_eq!(looks(&mut locked, &[(false, true)]), [false]);
        assert!(locked.shown() && !locked.looked);
    }
}
