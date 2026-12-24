//! What a window with locked notes needs (ADR 0053): a title that says nothing, no place in
//! screen captures, and a cover the moment the notes lock.
//!
//! Covering takes only this module's own short-lived mutex, never the one of the lock state: that
//! one may be busy, and the text has to go from the screen before anything else. So whoever locks
//! calls [`cover`] first and `LockState::lock` after it, and [`cover`] once more when the state is
//! locked: an unlock in between may have lifted the first one. [`Covers::unlocked`] in turn is
//! called only while the lock state's mutex is held, right after the state was unlocked. This
//! module's mutex is always the inner one.
//!
//! The cover has two layers. The backend hides the web view at once, which needs nothing from the
//! page; the page gets [`COVER_EVENT`], draws its cover, hands over its last text and reports
//! [`drawn`], and only then is the view visible again. A page that never answers stays hidden
//! until [`destroy`].

use std::collections::BTreeMap;
use std::sync::Mutex;

use hangar_note_core::fsio::lock;
use hangar_note_core::locked::is_sticky_label;
use hangar_note_core::ui::titles::APP_NAME;
use tauri::{AppHandle, Emitter as _, Manager as _, Runtime, WebviewWindow};

/// To one window: cover the text now and hand over what was typed last.
pub const COVER_EVENT: &str = "locked-cover";

#[derive(Debug, Default)]
struct State {
    covered: bool,
    /// The windows with locked notes; whether the page shows no text any more.
    views: BTreeMap<String, bool>,
}

/// Which windows show locked notes, and whether they are covered. Managed state.
#[derive(Debug, Default)]
pub struct Covers(Mutex<State>);

impl Covers {
    /// A window is about to show locked notes: before it gets any text. While covered it can only
    /// show the cover itself.
    fn enter(&self, label: &str) {
        let mut state = lock(&self.0);
        let covered = state.covered;
        state.views.entry(label.to_owned()).or_insert(covered);
    }

    /// The window is gone or shows no locked notes any more.
    pub fn leave(&self, label: &str) {
        lock(&self.0).views.remove(label);
    }

    /// As [`Self::leave`], but not while the view waits for its cover.
    fn leave_drawn(&self, label: &str) -> bool {
        let mut state = lock(&self.0);
        if state.covered && state.views.get(label) == Some(&false) {
            return false;
        }
        state.views.remove(label);
        true
    }

    /// Covers everything; the windows that still have to do so. A second reason to lock names
    /// only those that have not answered yet.
    fn cover(&self) -> Vec<String> {
        let mut state = lock(&self.0);
        if !state.covered {
            state.covered = true;
            state.views.values_mut().for_each(|drawn| *drawn = false);
        }
        state
            .views
            .iter()
            .filter(|(_, drawn)| !**drawn)
            .map(|(label, _)| label.clone())
            .collect()
    }

    /// The page reports its cover. Whether the view was waiting for it.
    fn drawn(&self, label: &str) -> bool {
        let mut state = lock(&self.0);
        let covered = state.covered;
        match state.views.get_mut(label) {
            Some(drawn) if covered && !*drawn => {
                *drawn = true;
                true
            }
            _ => false,
        }
    }

    /// The notes were unlocked: the pages may show text again. Only while the lock state's mutex
    /// is held (`Shell::uncover`), so nobody locks between the state's change and this.
    pub fn unlocked(&self) {
        lock(&self.0).covered = false;
    }

    /// Every window with locked notes.
    pub fn labels(&self) -> Vec<String> {
        lock(&self.0).views.keys().cloned().collect()
    }

    /// Whether the window's view has to stay hidden, whatever else wants it shown.
    pub fn hides(&self, label: &str) -> bool {
        let state = lock(&self.0);
        state.covered && state.views.get(label) == Some(&false)
    }

    pub fn has(&self, label: &str) -> bool {
        lock(&self.0).views.contains_key(label)
    }
}

/// Before a window gets any text of a locked note: neutral title, no captures, known to the
/// cover. Whether Windows keeps the window out of captures; it promises that to nobody, so a
/// "no" is for a hint, not a reason to refuse.
pub fn enter<R: Runtime>(window: &WebviewWindow<R>) -> bool {
    if let Some(covers) = window.try_state::<Covers>() {
        covers.enter(window.label());
    }
    if let Err(error) = window.set_title(APP_NAME) {
        eprintln!("hangar-note: window title not changed: {error}");
    }
    keep_out_of_captures(window, true)
}

/// The notes area shows other notes again, none of its text is a locked one's. Refused while its
/// cover is still to be drawn: the page may show the text yet.
pub fn leave<R: Runtime>(window: &WebviewWindow<R>) -> bool {
    if let Some(covers) = window.try_state::<Covers>() {
        if !covers.leave_drawn(window.label()) {
            return false;
        }
    }
    keep_out_of_captures(window, false);
    true
}

/// Takes the text of every locked note off the screen. Call it first when locking; it waits for
/// nothing but the main thread's next turn, which no caller may hold up behind the lock state.
pub fn cover<R: Runtime>(app: &AppHandle<R>) {
    let Some(covers) = app.try_state::<Covers>() else {
        return;
    };
    for label in covers.cover() {
        let Some(window) = app.get_webview_window(&label) else {
            continue;
        };
        if let Err(error) = window.as_ref().hide() {
            eprintln!("hangar-note: the window's view stays visible: {error}");
        }
        if let Err(error) = window.emit_to(label.as_str(), COVER_EVENT, ()) {
            eprintln!("hangar-note: a window was not told to cover its note: {error}");
        }
    }
}

/// The page of `window` shows its cover and no text: the view may be seen again.
pub fn drawn<R: Runtime>(window: &WebviewWindow<R>) {
    let waited = window
        .try_state::<Covers>()
        .is_some_and(|covers| covers.drawn(window.label()));
    // A window that is hidden or minimized keeps its view at rest; showing it wakes the view.
    let seen = window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false);
    if waited && seen {
        if let Err(error) = window.as_ref().show() {
            eprintln!("hangar-note: the window's view stays invisible: {error}");
        }
    }
}

/// The views that did not hand over in time (`Finished::unanswered`): their pages may still hold
/// text, so the windows go for good.
pub fn destroy<R: Runtime>(app: &AppHandle<R>, labels: &[String]) {
    for label in labels {
        let Some(window) = app.get_webview_window(label) else {
            continue;
        };
        if let Err(error) = window.destroy() {
            eprintln!("hangar-note: a window with a locked note was not closed: {error}");
        }
    }
}

#[cfg(windows)]
fn keep_out_of_captures<R: Runtime>(window: &WebviewWindow<R>, on: bool) -> bool {
    window
        .hwnd()
        .is_ok_and(|handle| capture::keep_out(windows::Win32::Foundation::HWND(handle.0), on))
}

#[cfg(not(windows))]
fn keep_out_of_captures<R: Runtime>(window: &WebviewWindow<R>, on: bool) -> bool {
    window.set_content_protected(on).is_ok()
}

#[cfg(windows)]
mod capture {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_MONITOR, WDA_NONE,
    };

    /// `WDA_MONITOR`: a capture shows the window black. Tauri's own switch sets
    /// `WDA_EXCLUDEFROMCAPTURE`, which leaves the window out as if it were not there; the first
    /// is the way Microsoft names for Recall (S10 in ADR 0053), exists on every Windows we
    /// support, and its refusal is reported here.
    pub fn keep_out(window: HWND, on: bool) -> bool {
        let affinity = if on { WDA_MONITOR } else { WDA_NONE };
        // SAFETY: the handle goes by value; a stale one or one of another process only makes the
        // call fail.
        unsafe { SetWindowDisplayAffinity(window, affinity) }.is_ok()
    }

    #[cfg(test)]
    mod tests {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindowDisplayAffinity, WINDOW_EX_STYLE,
            WS_EX_LAYERED, WS_POPUP,
        };

        use super::*;

        /// On hidden windows of the test's own, a plain and a layered one.
        #[test]
        fn a_window_is_kept_out_of_captures_and_let_in_again() {
            for style in [WINDOW_EX_STYLE(0), WS_EX_LAYERED] {
                // SAFETY: a hidden pop-up of the system's own class, made, asked and destroyed
                // on this thread; the pointer is to a live local.
                unsafe {
                    let window = CreateWindowExW(
                        style,
                        w!("STATIC"),
                        None,
                        WS_POPUP,
                        0,
                        0,
                        10,
                        10,
                        None,
                        None,
                        None,
                        None,
                    )
                    .unwrap();
                    let affinity = || {
                        let mut now = 0;
                        GetWindowDisplayAffinity(window, &mut now).unwrap();
                        now
                    };
                    assert!(keep_out(window, true));
                    assert_eq!(affinity(), WDA_MONITOR.0);
                    assert!(keep_out(window, false));
                    assert_eq!(affinity(), WDA_NONE.0);
                    DestroyWindow(window).unwrap();
                    assert!(!keep_out(window, true));
                }
            }
        }
    }
}

/// Whether the window shows locked notes, open or under their cover.
pub fn shows(covers: Option<&Covers>, label: &str) -> bool {
    is_sticky_label(label) || covers.is_some_and(|covers| covers.has(label))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use hangar_note_core::locked::state::{IdleLimit, LockState};

    use super::*;
    use crate::windows::AppError;
    use crate::windows::HUB_LABEL;
    use crate::{chat, windows};

    fn covers(labels: &[&str]) -> Covers {
        let covers = Covers::default();
        labels.iter().for_each(|label| covers.enter(label));
        covers
    }

    /// The text of a locked note comes from its window, so the window is what counts.
    #[test]
    fn nothing_leaves_a_window_with_locked_notes_by_the_ways_of_plain_ones() {
        const PLAIN: &str = "note-general-1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
        let covers = covers(&[HUB_LABEL]);
        let copy = |label| windows::check_copy(label, "marker", shows(Some(&covers), label));
        let chat = |label| chat::may_start(label, false, shows(Some(&covers), label));
        for covered in [false, true] {
            if covered {
                covers.cover();
            }
            for label in [HUB_LABEL, "locked-note-1"] {
                assert!(matches!(copy(label), Err(AppError::NotAllowed)), "{label}");
                assert!(matches!(chat(label), Err(AppError::NotAllowed)), "{label}");
            }
            assert!(copy(PLAIN).is_ok() && chat(PLAIN).is_ok());
        }
        covers.unlocked();
        covers.leave(HUB_LABEL);
        assert!(copy(HUB_LABEL).is_ok() && chat(HUB_LABEL).is_ok());
        assert!(shows(None, "locked-note-1") && !shows(None, HUB_LABEL));
    }

    #[test]
    fn covering_hides_every_view_until_its_page_answers() {
        let covers = covers(&["a", "b"]);
        assert!(!covers.hides("a"));
        assert_eq!(covers.cover(), ["a", "b"]);
        assert!(covers.hides("a") && covers.hides("b"));
        assert!(covers.drawn("a"));
        assert!(!covers.hides("a") && covers.hides("b"));
        // Told once, and only a view that waited is shown.
        assert!(!covers.drawn("a"));
        assert!(!covers.drawn("other"));
    }

    #[test]
    fn a_second_reason_asks_only_who_has_not_answered() {
        let covers = covers(&["a", "b"]);
        let _ = covers.cover();
        assert!(covers.drawn("a"));
        assert_eq!(covers.cover(), ["b"]);
        assert!(!covers.hides("a"));
    }

    #[test]
    fn after_unlocking_the_next_lock_covers_all_again() {
        let covers = covers(&["a"]);
        let _ = covers.cover();
        assert!(covers.drawn("a"));
        covers.unlocked();
        assert!(!covers.hides("a"));
        assert!(!covers.drawn("a"));
        assert_eq!(covers.cover(), ["a"]);
        assert!(covers.hides("a"));
    }

    #[test]
    fn a_window_opened_while_covered_shows_its_cover_at_once() {
        let covers = covers(&[]);
        let _ = covers.cover();
        covers.enter("new");
        assert!(!covers.hides("new"));
        covers.unlocked();
        assert_eq!(covers.cover(), ["new"]);
        // Entering again does not lift a cover that is still to be drawn.
        covers.enter("new");
        assert!(covers.hides("new"));
    }

    #[test]
    fn a_window_that_left_is_not_covered() {
        let covers = covers(&["a"]);
        assert!(covers.has("a"));
        covers.leave("a");
        assert!(!covers.has("a"));
        assert!(covers.cover().is_empty());
    }

    #[test]
    fn nobody_leaves_before_the_cover_is_drawn() {
        let covers = covers(&["a"]);
        let _ = covers.cover();
        assert!(!covers.leave_drawn("a"));
        assert!(covers.hides("a"));
        assert!(covers.drawn("a"));
        assert!(covers.leave_drawn("a"));
        assert!(covers.labels().is_empty());
        assert!(covers.leave_drawn("a"));
    }

    /// M6 of the security review: the cover does not wait for the lock state's mutex.
    #[test]
    fn the_cover_does_not_wait_for_the_lock_state() {
        let state = Arc::new(Mutex::new(LockState::<(), ()>::new(IdleLimit::default())));
        let held = lock(&state);
        let covers = covers(&["a"]);
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| tell.send(covers.cover()).unwrap());
            let labels = told.recv_timeout(std::time::Duration::from_secs(20));
            assert_eq!(labels.unwrap(), ["a"]);
        });
        drop(held);
    }
}
