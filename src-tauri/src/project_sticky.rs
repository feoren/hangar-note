//! Sticky notes shown only while their project is active in Hangar (ADR 0028): the core's
//! [`ProjectGate`] for the windows of this run, and how its steps reach them. Hiding a window
//! never closes it: it keeps its place and size, its WebView rests (ADR 0010), and it comes back
//! without taking the focus. Every way the person brings a sticky note to the front shows it
//! (`windows::show_and_focus`), and the notes area marks a note that is hidden now.
//!
//! Notes pinned to a program (ADR 0052) go the same way through a second gate of the same kind; a
//! note follows one rule at a time, so a window is in one gate only. While pinned, a note stays
//! above other windows: it is only there while its program is in front. The window in front is
//! watched only while some note is pinned.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

#[cfg(windows)]
use hangar_note_core::fsio::lock;
use hangar_note_core::meta::NoteLook;
use hangar_note_core::notes::GENERAL_KEY;
#[cfg(windows)]
use hangar_note_core::program;
use hangar_note_core::program::{Names, ProgramGate, ProgramName};
use hangar_note_core::project_sticky::{
    place_of, Active, Gate, LossState, Places, Presence, ProjectGate, Rule, Step, SETTLE,
};
use hangar_note_core::service::{NoteKey, NotesService};
use hangar_note_core::to_hangar::HangarLink;
use hangar_note_core::ui::presence::Sighting;
use serde::Serialize;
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
    programs: ProgramGate,
    /// The programs' own names, once the data folder is known.
    names: OnceLock<Names>,
    #[cfg(windows)]
    watch: Mutex<Option<program::Watch>>,
    #[cfg(not(windows))]
    watch: Mutex<()>,
}

/// A sticky note hidden now, as the notes area names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HiddenSticky {
    pub folder_key: String,
    pub id: String,
    /// The name of the program it is pinned to; `None` when its project hides it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
}

impl ProjectStickies {
    /// Whether any sticky note follows its project: only then does the link poll for it.
    pub fn wanted(&self) -> bool {
        self.gate.wanted()
    }

    /// Where the programs' names are kept; set once at the start.
    pub fn keep_names(&self, names: Names) {
        let _ = self.names.set(names);
    }

    /// The name `program` calls itself, as far as it is known.
    pub fn name_of(&self, program: ProgramName) -> String {
        self.names
            .get()
            .map_or_else(|| program.label().to_owned(), |names| names.of(program))
    }

    pub fn remember_name(&self, program: ProgramName, name: &str) {
        if let Some(Err(error)) = self.names.get().map(|names| names.remember(program, name)) {
            eprintln!("hangar-note: the name of a program is not kept: {error}");
        }
    }

    /// Forgets the names of the programs no note is pinned to any more (ADR 0052). Reads the
    /// notes' indexes, so off the main thread.
    pub fn forget_unused_names(&self, service: &NotesService) {
        let Some(names) = self.names.get() else {
            return;
        };
        if let Err(error) = names.retain(|| service.programs_in_use()) {
            eprintln!("hangar-note: unused names of programs are not removed: {error}");
        }
    }

    /// The notes hidden now, by their project or their program.
    pub fn hidden(&self) -> Vec<HiddenSticky> {
        let by_project = self.gate.hidden().into_iter().map(|note| (note, None));
        let by_program = self
            .programs
            .hidden_with()
            .into_iter()
            .map(|(note, program)| (note, Some(self.name_of(program))));
        by_project
            .chain(by_program)
            .map(|(note, program)| HiddenSticky {
                folder_key: note.folder_key,
                id: note.id,
                program,
            })
            .collect()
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
fn apply<R: Runtime, K: Rule>(app: &AppHandle<R>, gate: &Gate<K>, steps: Vec<Step>) {
    let mut changed = false;
    for step in steps {
        if !gate.current(&step) {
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
        if !gate.current(&step) {
            match gate.presence(step.label()) {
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
            apply(&app, &stickies.gate, stickies.gate.settle(token));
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
    // Both options rest while the note is a tab of a window (ADR 0043).
    if look.tabs.is_some() {
        return;
    }
    let Some(stickies) = stickies(app) else {
        return;
    };
    if let Some(program) = look.only_program {
        track_program(app, &stickies, key, program, held);
        return;
    }
    if !look.project_only || key.scope == GENERAL_KEY {
        return;
    }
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
    apply(app, &stickies.gate, step.into_iter().collect());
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

/// [`track`] for a note pinned to a program (ADR 0052). Elsewhere than on Windows nothing is
/// watched, so such a note simply shows.
#[cfg(windows)]
fn track_program<R: Runtime>(
    app: &AppHandle<R>,
    stickies: &Arc<ProjectStickies>,
    key: &NoteKey,
    pinned: ProgramName,
    held: bool,
) {
    let label = windows::sticky_label(key);
    if let Some(window) = app.get_webview_window(&label) {
        let _ = window.set_always_on_top(true);
    }
    let step = stickies.programs.track(&label, key.clone(), pinned, held);
    apply(app, &stickies.programs, step.into_iter().collect());
    sync_watch(app, stickies);
}

#[cfg(not(windows))]
fn track_program<R: Runtime>(
    _app: &AppHandle<R>,
    _stickies: &Arc<ProjectStickies>,
    _key: &NoteKey,
    _pinned: ProgramName,
    _held: bool,
) {
}

/// Watches the window in front exactly while some note is pinned to a program.
#[cfg(windows)]
fn sync_watch<R: Runtime>(app: &AppHandle<R>, stickies: &Arc<ProjectStickies>) {
    let mut watch = lock(&stickies.watch);
    if !stickies.programs.wanted() {
        *watch = None;
    } else if !watch.as_ref().is_some_and(program::Watch::alive) {
        let (told_app, told) = (app.clone(), Arc::clone(stickies));
        let (started, steps) = program::start_watch(&stickies.programs, || {
            program::watch(move |front| {
                // Already settled by the watch.
                if let Some(token) = told.programs.propose(front) {
                    apply(&told_app, &told.programs, told.programs.settle(token));
                }
            })
        });
        let failed = started.is_none();
        *watch = started;
        // A step may wait for the main thread, which may want this lock.
        drop(watch);
        if failed {
            // Fail-open: without a watch nothing is known, so every pinned note shows.
            eprintln!("hangar-note: the window in front cannot be watched");
            apply(app, &stickies.programs, steps);
        }
    }
}

#[cfg(not(windows))]
fn sync_watch<R: Runtime>(_app: &AppHandle<R>, _stickies: &Arc<ProjectStickies>) {}

/// Notes the window in front before the app's own windows exist, so the pinned notes brought back
/// at the start follow it at once.
pub fn seed_front<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(windows)]
    if let Some(stickies) = stickies(app) {
        stickies.programs.seed(program::front());
    }
    #[cfg(not(windows))]
    let _ = app;
}

/// Whether the note of this window is pinned to a program now: it stays above other windows.
pub fn is_pinned<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    stickies(app).is_some_and(|stickies| stickies.programs.presence(label).is_some())
}

/// The window's own "keep on top" again, after it was pinned to a program.
fn restore_on_top<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>) {
    let Some(key) = windows::sticky_of(window.label()) else {
        return;
    };
    let on_top = app
        .state::<Arc<NotesService>>()
        .meta()
        .get(&key.scope, &key.id)
        .on_top;
    let _ = window.set_always_on_top(on_top);
}

/// The sticky window `label` is gone: it follows nothing, and its focus is forgotten.
pub fn closed<R: Runtime>(app: &AppHandle<R>, label: &str) {
    let Some(stickies) = stickies(app) else {
        return;
    };
    let hidden = stickies.gate.closed(label) | stickies.programs.closed(label);
    sync_watch(app, &stickies);
    if hidden {
        tell_hub(app);
    }
}

/// The window `label` no longer follows its project or program: it closed, or the option went
/// off. One that was hidden shows again if it still exists.
pub fn untrack<R: Runtime>(app: &AppHandle<R>, label: &str) {
    let Some(stickies) = stickies(app) else {
        return;
    };
    let pinned = stickies.programs.presence(label).is_some();
    let hidden = stickies.gate.untrack(label) | stickies.programs.untrack(label);
    sync_watch(app, &stickies);
    if let Some(window) = app.get_webview_window(label) {
        if pinned {
            restore_on_top(app, &window);
        }
        if hidden {
            windows::show_quietly(&window);
        }
    }
    if hidden {
        tell_hub(app);
    }
}

/// The sticky window got the keyboard focus, or lost it. Each gate learns it for every private
/// sticky window, following its rule or not, so a note that begins to follow knows its focus.
/// A loss of a following note counts only once it held for [`SETTLE`], and only the latest loss
/// (its token): a moment's loss (the focus may move between the window and its WebView's own
/// child window and back) hides nothing, and many quick losses act once. The note's menu, its
/// dialogs and its search live inside its WebView, and the app opens no native popup or dialog
/// for a sticky note, so none of them takes the focus away.
pub fn focus_changed<R: Runtime>(window: &WebviewWindow<R>, focused: bool) {
    let Some(stickies) = stickies(window.app_handle()) else {
        return;
    };
    focus_in(window, &stickies, |stickies| &stickies.gate, focused);
    focus_in(window, &stickies, |stickies| &stickies.programs, focused);
}

fn focus_in<R: Runtime, K: Rule + 'static>(
    window: &WebviewWindow<R>,
    stickies: &Arc<ProjectStickies>,
    gate_of: fn(&ProjectStickies) -> &Gate<K>,
    focused: bool,
) where
    K::Context: 'static,
{
    let gate = gate_of(stickies);
    let label = window.label().to_owned();
    if focused {
        gate.focused(&label);
        return;
    }
    let Some(loss) = gate.blurred(&label) else {
        return;
    };
    if !loss.start {
        // A wait runs for this window already; it moves on to this loss.
        return;
    }
    let app = window.app_handle().clone();
    let waiting = Arc::clone(stickies);
    let started = std::thread::Builder::new()
        .name("sticky-project".into())
        .spawn(move || wait_for_loss(&app, gate_of(&waiting), &label, loss.token));
    if let Err(error) = started {
        // Without a wait the loss counts at once: nothing would decide it later.
        eprintln!("hangar-note: the focus of a sticky note is taken as gone: {error}");
        let step = gate.left(window.label(), loss.token);
        apply(window.app_handle(), gate, step.into_iter().collect());
    }
}

/// The one wait of a series of focus losses of `label`: each loss gets its full [`SETTLE`], and
/// only the latest decides. The thread reads the newest token from the gate after each sleep
/// instead of one thread per loss, so a burst of losses costs one thread. Before deciding it asks
/// the window: one that still has the focus (its view lost it to the window itself, as a drag by
/// the header does) keeps it (`still_here`, which never overrides a newer event); otherwise, or
/// when the window cannot answer, the focus is gone (`left`).
fn wait_for_loss<R: Runtime, K: Rule>(app: &AppHandle<R>, gate: &Gate<K>, label: &str, first: u64) {
    let mut token = first;
    loop {
        std::thread::sleep(SETTLE);
        match gate.loss(label, token) {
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
            gate.still_here(label, token);
        } else {
            let step = gate.left(label, token);
            apply(app, gate, step.into_iter().collect());
        }
        // A loss that came while deciding was not handed a wait of its own: take it on.
        match gate.loss(label, token) {
            LossState::Newer(newer) => token = newer,
            LossState::Due | LossState::Over => return,
        }
    }
}

/// The person brings the window `label` to the front: it shows until what hides it changes.
pub fn summoned<R: Runtime>(app: &AppHandle<R>, label: &str) {
    if stickies(app)
        .is_some_and(|stickies| stickies.gate.summon(label) | stickies.programs.summon(label))
    {
        tell_hub(app);
    }
}

/// Whether the window `label` is hidden by its project or program now: it must not show by itself
/// (its view reporting ready, the fallback of `windows::show_later`).
pub fn is_hidden<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    stickies(app).is_some_and(|stickies| {
        stickies.gate.is_hidden(label) || stickies.programs.is_hidden(label)
    })
}
