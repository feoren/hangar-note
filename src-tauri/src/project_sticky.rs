//! Sticky notes shown only while their project is active in Hangar (ADR 0028): the core's
//! [`ProjectGate`] for the windows of this run, and how its steps reach them. Hiding a window
//! never closes it: it keeps its place and size, its WebView rests (ADR 0010), and it comes back
//! without taking the focus. Every way the person brings a sticky note to the front shows it
//! (`windows::show_and_focus`), and the notes area marks a note that is hidden now.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use hangar_note_core::meta::NoteLook;
use hangar_note_core::notes::GENERAL_KEY;
use hangar_note_core::project_sticky::{
    place_of, Active, HiddenNote, LossState, Places, Presence, ProjectGate, Step, SETTLE,
};
use hangar_note_core::service::{NoteKey, NotesService};
use hangar_note_core::to_hangar::HangarLink;
use hangar_note_core::ui::presence::Sighting;
use tauri::{AppHandle, Emitter as _, Manager as _, Runtime, WebviewWindow};

use crate::windows::{self, HUB_LABEL};

/// To the notes area, without payload: a sticky note was hidden by its project or shows again;
/// it asks `hidden_stickies`.
pub const HIDDEN_CHANGED_EVENT: &str = "sticky-hidden-changed";

/// The gate and the places of Hangar's active folders. One per app, managed before the link to
/// Hangar starts, whose events it follows.
#[derive(Debug, Default)]
pub struct ProjectStickies {
    gate: ProjectGate,
    places: Places,
}

impl ProjectStickies {
    /// Whether any sticky note follows its project: only then does the link poll for it.
    pub fn wanted(&self) -> bool {
        self.gate.wanted()
    }

    /// The notes hidden by their project now.
    pub fn hidden(&self) -> Vec<HiddenNote> {
        self.gate.hidden()
    }
}

fn stickies<R: Runtime>(app: &AppHandle<R>) -> Option<Arc<ProjectStickies>> {
    app.try_state::<Arc<ProjectStickies>>()
        .map(|state| Arc::clone(&state))
}

fn tell_hub<R: Runtime>(app: &AppHandle<R>) {
    if app.get_webview_window(HUB_LABEL).is_some() {
        let _ = app.emit_to(HUB_LABEL, HIDDEN_CHANGED_EVENT, ());
    }
}

fn hide<R: Runtime>(window: &WebviewWindow<R>) {
    if let Err(error) = window.hide() {
        eprintln!("hangar-note: sticky note not hidden: {error}");
    }
    windows::sight(window, Sighting::Concealed);
}

/// Hides or shows the windows the gate named. A window that is gone meanwhile is skipped; its end
/// untracks it. A step is taken only while it still stands for its entry (`ProjectGate::current`):
/// the gate's lock is not held across the window call (that call may wait for the main thread,
/// which may want the lock), so a change can still slip in between; then the window is set right
/// after the call, by what the gate holds now.
fn apply<R: Runtime>(app: &AppHandle<R>, stickies: &ProjectStickies, steps: Vec<Step>) {
    let mut changed = false;
    for step in steps {
        if !stickies.gate.current(&step) {
            continue;
        }
        let Some(window) = app.get_webview_window(step.label()) else {
            continue;
        };
        changed = true;
        match &step {
            Step::Hide { .. } => hide(&window),
            Step::Show { .. } => windows::show_quietly(&window),
        }
        if !stickies.gate.current(&step) {
            match stickies.gate.presence(step.label()) {
                Some(Presence::HiddenByProject) => hide(&window),
                // Shown, deferred, or no longer followed: on screen.
                _ => windows::show_quietly(&window),
            }
        }
    }
    if changed {
        tell_hub(app);
    }
}

/// Hangar's active folder now, from the link's poll thread after every read of the sessions: once
/// it held for [`SETTLE`], the sticky notes follow it.
pub fn active_changed<R: Runtime>(app: &AppHandle<R>, folder: Option<PathBuf>) {
    propose(app, folder, ProjectGate::propose);
}

/// The single read when a first note begins to follow its project: it counts only while nothing
/// is known, so an answer that took longer than the poll's never overrides it.
fn first_read<R: Runtime>(app: &AppHandle<R>, folder: Option<PathBuf>) {
    propose(app, folder, ProjectGate::propose_if_unknown);
}

fn propose<R: Runtime>(
    app: &AppHandle<R>,
    folder: Option<PathBuf>,
    how: fn(&ProjectGate, Active) -> Option<u64>,
) {
    let Some(stickies) = stickies(app) else {
        return;
    };
    if !stickies.gate.wanted() {
        return;
    }
    let active = stickies.places.active(folder.as_deref(), Instant::now());
    let Some(token) = how(&stickies.gate, active) else {
        return;
    };
    let app = app.clone();
    let started = std::thread::Builder::new()
        .name("sticky-project".into())
        .spawn(move || {
            std::thread::sleep(SETTLE);
            apply(&app, &stickies, stickies.gate.settle(token));
        });
    if let Err(error) = started {
        eprintln!("hangar-note: sticky notes do not follow Hangar's project now: {error}");
    }
}

/// The private sticky window of `key` with `look` follows its project when the option is on and
/// the note is a project's whose folder passes the checks of a project folder; otherwise it is
/// left alone and always shows. `held`: the person just put it there or switched the option on.
pub fn track<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    key: &NoteKey,
    look: &NoteLook,
    held: bool,
) {
    // The option rests while the note is a tab of a window (ADR 0043).
    if !look.project_only || look.tabs.is_some() || key.scope == GENERAL_KEY {
        return;
    }
    let Some(stickies) = stickies(app) else {
        return;
    };
    let Some(place) = service
        .store()
        .folder_for_key(&key.scope)
        .and_then(|folder| folder.path)
        .and_then(|path| place_of(&path))
    else {
        return;
    };
    let first = !stickies.gate.wanted();
    let label = windows::sticky_label(key);
    // The gate knows the window's focus from its events already (`focus_changed`): asking the
    // window here could read a state older than an event that came meanwhile.
    let step = stickies.gate.track(&label, key.clone(), place, held);
    apply(app, &stickies, step.into_iter().collect());
    if first {
        let Some(link) = app
            .try_state::<Arc<HangarLink>>()
            .map(|link| Arc::clone(&link))
        else {
            return;
        };
        // An idle poll starts at once; one already running for something else reads the sessions
        // only on their next change, so the context is asked here once, off the caller's thread.
        link.nudge();
        let app = app.clone();
        let started = std::thread::Builder::new()
            .name("sticky-project".into())
            .spawn(move || first_read(&app, link.active_folder_now()));
        if let Err(error) = started {
            eprintln!("hangar-note: Hangar's project is asked with its next change: {error}");
        }
    }
}

/// The sticky window `label` is gone: it follows nothing, and its focus is forgotten.
pub fn closed<R: Runtime>(app: &AppHandle<R>, label: &str) {
    if stickies(app).is_some_and(|stickies| stickies.gate.closed(label)) {
        tell_hub(app);
    }
}

/// The window `label` no longer follows its project: it closed, or the option went off. One that
/// was hidden shows again if it still exists.
pub fn untrack<R: Runtime>(app: &AppHandle<R>, label: &str) {
    let Some(stickies) = stickies(app) else {
        return;
    };
    if stickies.gate.untrack(label) {
        if let Some(window) = app.get_webview_window(label) {
            windows::show_quietly(&window);
        }
        tell_hub(app);
    }
}

/// The sticky window got the keyboard focus, or lost it. The gate learns it for every private
/// sticky window, following its project or not, so a note that begins to follow knows its focus.
/// A loss of a following note counts only once it held for [`SETTLE`], and only the latest loss
/// (its token): a moment's loss (the focus may move between the window and its WebView's own
/// child window and back) hides nothing, and many quick losses act once. The note's menu, its
/// dialogs and its search live inside its WebView, and the app opens no native popup or dialog
/// for a sticky note, so none of them takes the focus away.
pub fn focus_changed<R: Runtime>(window: &WebviewWindow<R>, focused: bool) {
    let Some(stickies) = stickies(window.app_handle()) else {
        return;
    };
    let label = window.label().to_owned();
    if focused {
        stickies.gate.focused(&label);
        return;
    }
    let Some(loss) = stickies.gate.blurred(&label) else {
        return;
    };
    if !loss.start {
        // A wait runs for this window already; it moves on to this loss.
        return;
    }
    let app = window.app_handle().clone();
    let waiting = Arc::clone(&stickies);
    let started = std::thread::Builder::new()
        .name("sticky-project".into())
        .spawn(move || wait_for_loss(&app, &waiting, &label, loss.token));
    if let Err(error) = started {
        // Without a wait the loss counts at once: nothing would decide it later.
        eprintln!("hangar-note: the focus of a sticky note is taken as gone: {error}");
        let step = stickies.gate.left(window.label(), loss.token);
        apply(window.app_handle(), &stickies, step.into_iter().collect());
    }
}

/// The one wait of a series of focus losses of `label`: each loss gets its full [`SETTLE`], and
/// only the latest decides. The thread reads the newest token from the gate after each sleep
/// instead of one thread per loss, so a burst of losses costs one thread. Before deciding it asks
/// the window: one that still has the focus (its view lost it to the window itself, as a drag by
/// the header does) keeps it (`still_here`, which never overrides a newer event); otherwise, or
/// when the window cannot answer, the focus is gone (`left`).
fn wait_for_loss<R: Runtime>(
    app: &AppHandle<R>,
    stickies: &ProjectStickies,
    label: &str,
    first: u64,
) {
    let mut token = first;
    loop {
        std::thread::sleep(SETTLE);
        match stickies.gate.loss(label, token) {
            LossState::Over => return,
            LossState::Newer(newer) => {
                token = newer;
                continue;
            }
            LossState::Due => {}
        }
        let here = app
            .get_webview_window(label)
            .is_some_and(|window| window.is_focused().unwrap_or(false));
        if here {
            stickies.gate.still_here(label, token);
        } else {
            let step = stickies.gate.left(label, token);
            apply(app, stickies, step.into_iter().collect());
        }
        // A loss that came while deciding was not handed a wait of its own: take it on.
        match stickies.gate.loss(label, token) {
            LossState::Newer(newer) => token = newer,
            LossState::Due | LossState::Over => return,
        }
    }
}

/// The person brings the window `label` to the front: it shows until Hangar's project changes.
pub fn summoned<R: Runtime>(app: &AppHandle<R>, label: &str) {
    if stickies(app).is_some_and(|stickies| stickies.gate.summon(label)) {
        tell_hub(app);
    }
}

/// Whether the window `label` is hidden by its project now: it must not show by itself (its view
/// reporting ready, the fallback of `windows::show_later`).
pub fn is_hidden<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    stickies(app).is_some_and(|stickies| stickies.gate.is_hidden(label))
}
