//! A sticky note that only peeks (ADR 0017): a note made from the clipboard shows for
//! [`PEEK_FOR`] on the desktop without taking the focus, so the person sees it was made while
//! they keep typing where they were, and then goes back into the list by itself. Once the person
//! touched it (it got the focus: a click, Alt+Tab), it stays as any sticky note does; its going
//! back saves first, as "Back into the list" does, so nothing typed is ever lost.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use crate::fsio::lock;

/// How long a note made from the clipboard shows before it goes back into the list.
pub const PEEK_FOR: Duration = Duration::from_secs(5);

#[derive(Debug, Default)]
struct State {
    /// Window label to the token of its peek.
    peeking: HashMap<String, u64>,
    next: u64,
}

/// The sticky notes that peek, by window label.
#[derive(Debug, Default)]
pub struct Peeks(Mutex<State>);

impl Peeks {
    /// `label` starts to peek; answers the token its end hands back to [`Self::due`].
    pub fn start(&self, label: &str) -> u64 {
        let mut state = lock(&self.0);
        state.next += 1;
        let token = state.next;
        state.peeking.insert(label.to_owned(), token);
        token
    }

    /// Whether `label` peeks: it shows without taking the focus.
    pub fn is_peeking(&self, label: &str) -> bool {
        lock(&self.0).peeking.contains_key(label)
    }

    /// The person touched `label` (it got the focus) or it went otherwise: it no longer peeks.
    pub fn touched(&self, label: &str) {
        lock(&self.0).peeking.remove(label);
    }

    /// The peek of `token` ran out: `true` when `label` still peeks with that token, so it goes
    /// back into the list now; it no longer peeks either way.
    pub fn due(&self, label: &str, token: u64) -> bool {
        let mut state = lock(&self.0);
        if state.peeking.get(label) == Some(&token) {
            state.peeking.remove(label);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_untouched_peek_ends_and_a_touched_one_stays() {
        let peeks = Peeks::default();
        let first = peeks.start("note-general-a");
        assert!(peeks.is_peeking("note-general-a"));
        assert!(!peeks.is_peeking("note-general-b"));
        assert!(peeks.due("note-general-a", first));
        assert!(!peeks.is_peeking("note-general-a"));
        assert!(!peeks.due("note-general-a", first), "only once");

        let second = peeks.start("note-general-b");
        peeks.touched("note-general-b");
        assert!(!peeks.due("note-general-b", second), "touched: it stays");
    }

    #[test]
    fn a_new_peek_of_the_same_window_replaces_the_old_wait() {
        let peeks = Peeks::default();
        let old = peeks.start("note-general-a");
        let new = peeks.start("note-general-a");
        assert_ne!(old, new);
        assert!(!peeks.due("note-general-a", old));
        assert!(peeks.due("note-general-a", new));
    }
}
