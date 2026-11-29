//! Whether a window's WebView renders. A hidden or minimized window tells its WebView so (WebView2:
//! `IsVisible` false, memory target "low"); shown again, it tells it the opposite. The two steps
//! must always come in pairs: a window shown without its WebView made visible again stays empty.
//! So every window's state is kept here and every sighting goes through [`Presences::see`], which
//! hands out a step only on a real change.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::fsio::lock;

/// What the WebView of a window was last told.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Presence {
    /// Visible, normal memory target. Every WebView starts so.
    #[default]
    Rendering,
    /// Invisible, low memory target.
    Resting,
}

/// What the window itself did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sighting {
    /// Shown, restored from the taskbar, or focused.
    Shown,
    /// Hidden (the notes area's close) or minimized.
    Concealed,
}

/// What to tell the WebView.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresenceStep {
    /// Memory target normal, then visible.
    Wake,
    /// Invisible, then memory target low.
    Rest,
}

/// The next presence and the step to take for `sighting`; `None` when the WebView already knows.
pub fn presence_step(current: Presence, sighting: Sighting) -> (Presence, Option<PresenceStep>) {
    match (current, sighting) {
        (Presence::Resting, Sighting::Shown) => (Presence::Rendering, Some(PresenceStep::Wake)),
        (Presence::Rendering, Sighting::Concealed) => (Presence::Resting, Some(PresenceStep::Rest)),
        (same, _) => (same, None),
    }
}

/// The sighting of a window event (moved, resized, focused) from the window's state: minimized is
/// concealed, visible and not minimized is shown. A hidden window that is not minimized says
/// nothing; it was concealed when it was hidden, and a resize while hidden does not show it.
pub fn sighting_of(visible: bool, minimized: bool) -> Option<Sighting> {
    if minimized {
        Some(Sighting::Concealed)
    } else if visible {
        Some(Sighting::Shown)
    } else {
        None
    }
}

/// The presence of every window, by label.
#[derive(Debug, Default)]
pub struct Presences(Mutex<HashMap<String, Presence>>);

impl Presences {
    /// Records `sighting` of the window `label`; the step to take, if the WebView must hear of it.
    pub fn see(&self, label: &str, sighting: Sighting) -> Option<PresenceStep> {
        let mut all = lock(&self.0);
        let current = all.get(label).copied().unwrap_or_default();
        let (next, step) = presence_step(current, sighting);
        if next == Presence::default() {
            all.remove(label);
        } else {
            all.insert(label.to_owned(), next);
        }
        step
    }

    /// The window is gone; a new one with the same label starts rendering.
    pub fn forget(&self, label: &str) {
        lock(&self.0).remove(label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rest_is_followed_by_exactly_one_wake() {
        let (resting, step) = presence_step(Presence::Rendering, Sighting::Concealed);
        assert_eq!(
            (resting, step),
            (Presence::Resting, Some(PresenceStep::Rest))
        );
        // Hidden and then minimized, or minimized twice: told once.
        assert_eq!(
            presence_step(resting, Sighting::Concealed),
            (Presence::Resting, None)
        );
        let (rendering, step) = presence_step(resting, Sighting::Shown);
        assert_eq!(
            (rendering, step),
            (Presence::Rendering, Some(PresenceStep::Wake))
        );
        // Shown, then focused, then resized: nothing more to tell.
        assert_eq!(
            presence_step(rendering, Sighting::Shown),
            (Presence::Rendering, None)
        );
    }

    #[test]
    fn a_window_event_counts_as_shown_only_when_visible_and_not_minimized() {
        assert_eq!(sighting_of(true, false), Some(Sighting::Shown));
        assert_eq!(sighting_of(true, true), Some(Sighting::Concealed));
        assert_eq!(sighting_of(false, true), Some(Sighting::Concealed));
        assert_eq!(sighting_of(false, false), None);
    }

    #[test]
    fn the_registry_pairs_the_steps_per_window() {
        let presences = Presences::default();
        let (hub, sticky) = ("hub", "note-general-x");
        // A new window renders; being shown tells it nothing.
        assert_eq!(presences.see(hub, Sighting::Shown), None);
        assert_eq!(
            presences.see(hub, Sighting::Concealed),
            Some(PresenceStep::Rest)
        );
        // Another window is apart.
        assert_eq!(
            presences.see(sticky, Sighting::Concealed),
            Some(PresenceStep::Rest)
        );
        assert_eq!(
            presences.see(hub, Sighting::Shown),
            Some(PresenceStep::Wake)
        );
        assert_eq!(presences.see(hub, Sighting::Shown), None);
        // A window that went away while resting: its successor starts rendering.
        presences.forget(sticky);
        assert_eq!(presences.see(sticky, Sighting::Shown), None);
        assert_eq!(
            presences.see(sticky, Sighting::Concealed),
            Some(PresenceStep::Rest)
        );
    }
}
