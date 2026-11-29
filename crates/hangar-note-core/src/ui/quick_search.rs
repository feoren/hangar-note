//! The life of the quick search window (ADR 0017), as pure logic. The window is built when its
//! key combination is pressed and destroyed when it closes (Escape, the focus elsewhere, a note
//! opened): kept hidden, its WebView would keep WebView2's whole browser block alive in a tray
//! only app (ADR 0010, about 360 MB working set).
//!
//! - The key combination toggles it: pressed while it is open, it closes. Presses closer together
//!   than [`SEARCH_GAP`] are one (a key bounce, a held key), so the window never flickers.
//! - A window opens one note at most: the first `open_search_hit` is let through, every later
//!   one of the same window is refused. A view that calls in a loop cannot bring windows to the
//!   front again and again.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::fsio::lock;

/// Presses of the key combination closer together than this are one.
pub const SEARCH_GAP: Duration = Duration::from_millis(250);

/// Where the window stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchPhase {
    /// No window.
    Closed,
    /// Built (shown once its view has rendered); `used` once it opened a note.
    Open { used: bool },
}

/// What a press of the key combination does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchStep {
    /// Build the window.
    Open,
    /// Destroy the open window.
    Close,
    /// Within the gap of the last press: nothing.
    Ignore,
}

#[derive(Debug)]
struct Cycle {
    phase: SearchPhase,
    last_press: Option<Instant>,
}

/// The one quick search window's phase, shared by the key handler, the commands and the window
/// events.
#[derive(Debug)]
pub struct SearchLife(Mutex<Cycle>);

impl Default for SearchLife {
    fn default() -> Self {
        Self(Mutex::new(Cycle {
            phase: SearchPhase::Closed,
            last_press: None,
        }))
    }
}

impl SearchLife {
    pub fn phase(&self) -> SearchPhase {
        lock(&self.0).phase
    }

    /// The key combination was pressed at `now`.
    pub fn pressed(&self, now: Instant) -> SearchStep {
        let mut cycle = lock(&self.0);
        if cycle
            .last_press
            .is_some_and(|at| now.saturating_duration_since(at) < SEARCH_GAP)
        {
            return SearchStep::Ignore;
        }
        cycle.last_press = Some(now);
        match cycle.phase {
            SearchPhase::Closed => {
                cycle.phase = SearchPhase::Open { used: false };
                SearchStep::Open
            }
            SearchPhase::Open { .. } => SearchStep::Close,
        }
    }

    /// Whether the open window may open a note now: once per window.
    pub fn take_open(&self) -> bool {
        let mut cycle = lock(&self.0);
        match cycle.phase {
            SearchPhase::Open { used: false } => {
                cycle.phase = SearchPhase::Open { used: true };
                true
            }
            _ => false,
        }
    }

    /// The window has gone, or could not be built.
    pub fn closed(&self) {
        lock(&self.0).phase = SearchPhase::Closed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_opens_and_closes_and_a_bounce_is_one_press() {
        let life = SearchLife::default();
        let start = Instant::now();
        assert_eq!(life.phase(), SearchPhase::Closed);
        assert_eq!(life.pressed(start), SearchStep::Open);
        assert_eq!(life.phase(), SearchPhase::Open { used: false });
        assert_eq!(
            life.pressed(start + Duration::from_millis(100)),
            SearchStep::Ignore
        );
        assert_eq!(life.pressed(start + SEARCH_GAP), SearchStep::Close);
        // The window ends through its events, not through the press.
        assert_eq!(life.phase(), SearchPhase::Open { used: false });
        life.closed();
        assert_eq!(
            life.pressed(start + SEARCH_GAP * 2),
            SearchStep::Open,
            "open again once gone"
        );
    }

    #[test]
    fn a_window_opens_one_note_at_most() {
        let life = SearchLife::default();
        assert!(!life.take_open(), "no window, nothing to open");
        life.pressed(Instant::now());
        assert!(life.take_open());
        assert!(!life.take_open());
        assert!(!life.take_open());
        life.closed();
        assert!(!life.take_open());
        life.pressed(Instant::now() + SEARCH_GAP);
        assert!(life.take_open(), "a new window may open one again");
    }
}
