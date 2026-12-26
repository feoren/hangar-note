//! Sticky notes as tabs of one window (ADR 0043): the windows' side of the core's
//! `ui::tabs`. A tab group is several ordinary sticky windows at one place, of which only the
//! active one is visible; the others are built when first activated. So a window's label still
//! names its one note, and every command of a sticky note stays bound to it.
//!
//! Switching saves the former note first, moves the target to the window's place, shows it and
//! only then hides the former one. A target built for the switch shows itself once its view has
//! rendered (`windows::show_ready`), which hides the former one then.
//!
//! Tab actions run one after the other (`TabState::ops`), always on a worker thread. The lock is
//! never held while a view is asked to save, and the main thread never takes it: a window is
//! built through the main thread while it is held. So whatever was checked before a save is
//! checked again after it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use serde::Serialize;
use tauri::{AppHandle, Emitter as _, Manager as _, Runtime, WebviewWindow};

use hangar_note_core::bounds;
use hangar_note_core::meta::{Bounds, NoteColor};
use hangar_note_core::notes::{NoteFolder, NotesError};
use hangar_note_core::replies::{self, Asked, Replies, Unanswered};
use hangar_note_core::service::{NoteKey, NotesService};
use hangar_note_core::settings::{SettingsStore, StickyOpen};
use hangar_note_core::ui::presence::Sighting;
use hangar_note_core::ui::tabs;

use crate::windows::{self, sticky_label, sticky_of, AppError, BoundsSaver};

/// To the windows of a tab group, without payload: its tabs, their titles or colors, or the
/// window's state changed; each asks `note_tabs`.
pub const TABS_CHANGED_EVENT: &str = "note-tabs-changed";

/// What this run keeps about tabs.
#[derive(Debug, Default)]
pub struct TabState {
    /// The sticky windows by last use.
    pub recent: tabs::Recent,
    /// Labels whose window is being built right now, so two quick clicks build one.
    building: Mutex<HashSet<String>>,
    /// Windows built to take a place without taking the focus.
    quiet: Mutex<HashSet<String>>,
    /// Sticky windows whose view has not rendered yet: they show themselves once it has.
    loading: Mutex<HashSet<String>>,
    /// Windows a desk set has taken off the screen while it switches (ADR 0048): nothing shows
    /// them until it is over.
    leaving: Mutex<HashSet<String>>,
    /// Windows with a tab action of theirs under way.
    busy: Mutex<HashSet<String>>,
    /// Held while tabs change; see the module's head.
    ops: Mutex<()>,
    pub unanswered: Unanswered,
}

impl TabState {
    fn set(set: &Mutex<HashSet<String>>, label: &str, on: bool) -> bool {
        let mut set = set.lock().unwrap_or_else(PoisonError::into_inner);
        if on {
            set.insert(label.to_owned())
        } else {
            set.remove(label)
        }
    }

    fn has(set: &Mutex<HashSet<String>>, label: &str) -> bool {
        set.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(label)
    }

    /// Also held while a desk set rebuilds the windows (ADR 0048).
    pub(crate) fn ops(&self) -> MutexGuard<'_, ()> {
        self.ops.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The one tab action a window has under way; over when dropped.
pub struct Turn<R: Runtime> {
    app: AppHandle<R>,
    label: String,
}

impl<R: Runtime> Drop for Turn<R> {
    fn drop(&mut self) {
        if let Some(state) = self.app.try_state::<TabState>() {
            TabState::set(&state.busy, &self.label, false);
        }
    }
}

/// Refuses a window's tab action while its former one still runs.
pub fn begin<R: Runtime>(app: &AppHandle<R>, label: &str) -> Result<Turn<R>, AppError> {
    if !TabState::set(&app.state::<TabState>().busy, label, true) {
        return Err(AppError::NotAllowed);
    }
    Ok(Turn {
        app: app.clone(),
        label: label.to_owned(),
    })
}

pub(crate) fn is_loading<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    app.try_state::<TabState>()
        .is_some_and(|state| TabState::has(&state.loading, label))
}

pub(crate) fn is_leaving<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    app.try_state::<TabState>()
        .is_some_and(|state| TabState::has(&state.leaving, label))
}

pub(crate) fn set_leaving<R: Runtime>(app: &AppHandle<R>, label: &str, leaving: bool) {
    if let Some(state) = app.try_state::<TabState>() {
        TabState::set(&state.leaving, label, leaving);
    }
}

/// Whether the view of the sticky window `label` is still to render.
pub fn set_loading<R: Runtime>(app: &AppHandle<R>, label: &str, loading: bool) {
    if let Some(state) = app.try_state::<TabState>() {
        TabState::set(&state.loading, label, loading);
    }
}

/// One tab as its window's view learns it: never which note it is.
#[derive(Debug, Clone, Serialize)]
pub struct TabRow {
    /// The sign before its title (ADR 0079).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<&'static str>,
    pub tab: u32,
    pub title: String,
    pub color: NoteColor,
    pub active: bool,
    /// The calling window's own tab.
    pub own: bool,
}

/// The tabs of a window and what it keeps across switches.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabsView {
    /// The symbol of the calling window's own note (ADR 0079).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<&'static str>,
    pub tabs: Vec<TabRow>,
    pub on_top: bool,
}

pub fn view(service: &NotesService, key: &NoteKey) -> TabsView {
    let meta = service.meta();
    let on_top = meta.get(&key.scope, &key.id).on_top;
    let symbol = service
        .marks()
        .with(|marks| marks.symbol(&key.scope, &key.id));
    let Some(group) = tabs::group_of(meta, key) else {
        return TabsView {
            tabs: Vec::new(),
            on_top,
            symbol,
        };
    };
    // Each scope's index is read once, however many of its notes are tabs.
    let mut titles: BTreeMap<&str, HashMap<String, String>> = BTreeMap::new();
    for member in group.tabs() {
        titles.entry(&member.key.scope).or_insert_with(|| {
            windows::folder_of(service, &member.key)
                .ok()
                .and_then(|folder| service.store().titles(&folder).ok())
                .unwrap_or_default()
        });
    }
    let rows = group
        .tabs()
        .iter()
        .map(|member| TabRow {
            symbol: service
                .marks()
                .with(|marks| marks.symbol(&member.key.scope, &member.key.id)),
            tab: member.tab,
            title: titles
                .get(member.key.scope.as_str())
                .and_then(|scope| scope.get(&member.key.id))
                .cloned()
                .unwrap_or_default(),
            color: meta.get(&member.key.scope, &member.key.id).color,
            active: member == group.active(),
            own: member.key == *key,
        })
        .collect();
    TabsView {
        tabs: rows,
        on_top,
        symbol,
    }
}

/// Tells the windows of `key` and of the other tabs of its group.
pub fn notify<R: Runtime>(app: &AppHandle<R>, service: &NotesService, key: &NoteKey) {
    let mut keys = tabs::others_of(service.meta(), key);
    keys.push(key.clone());
    for key in keys {
        let label = sticky_label(&key);
        if app.get_webview_window(&label).is_some() {
            let _ = app.emit_to(&label, TABS_CHANGED_EVENT, ());
        }
    }
}

pub fn is_behind<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    let Some(key) = sticky_of(label) else {
        return false;
    };
    app.try_state::<Arc<NotesService>>()
        .is_some_and(|service| tabs::is_behind(service.meta(), &key))
}

/// Whether the window `label` was built to show without the focus; asked once.
pub fn take_quiet<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    app.try_state::<TabState>()
        .is_some_and(|state| TabState::set(&state.quiet, label, false))
}

/// Hides the windows of the tabs behind, once the shown one of the group of `label` is there.
/// Takes no lock, so the main thread may run it: it never hides the shown tab, and looks again
/// afterwards in case a switch came in between.
pub fn conceal_others<R: Runtime>(app: &AppHandle<R>, label: &str) {
    let Some(key) = sticky_of(label) else {
        return;
    };
    let Some(service) = app.try_state::<Arc<NotesService>>() else {
        return;
    };
    for _ in 0..3 {
        let Some((front, behind)) = tabs::front_and_behind(service.meta(), &key) else {
            return;
        };
        let visible = app
            .get_webview_window(&sticky_label(&front))
            .is_some_and(|window| window.is_visible().unwrap_or(false));
        // Still loading: the former tab stays until this one reports ready.
        if !visible {
            return;
        }
        for other in behind {
            if let Some(window) = app.get_webview_window(&sticky_label(&other)) {
                if let Err(error) = window.hide() {
                    eprintln!("hangar-note: tab of a sticky note not hidden: {error}");
                    continue;
                }
                windows::sight(&window, Sighting::Concealed);
            }
        }
        let now = tabs::front_of(service.meta(), &key);
        if now == front {
            return;
        }
        if let Some(window) = app.get_webview_window(&sticky_label(&now)) {
            windows::show_quietly(&window);
        }
    }
}

/// Shows the window of `key`, the front of its group or an ordinary note, at the place and state
/// `meta.json` holds for it; builds it first when this run has none. `focus`: it takes the focus.
/// `over`: the window it takes over, whose place in physical pixels is exact also across monitors
/// with different scaling.
pub(crate) fn present<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    key: &NoteKey,
    over: Option<&NoteKey>,
    focus: bool,
) -> Result<(), AppError> {
    let label = sticky_label(key);
    let look = service.meta().get(&key.scope, &key.id);
    if !look.open {
        return Err(AppError::NotAllowed);
    }
    let state = app.state::<TabState>();
    if let Some(window) = app.get_webview_window(&label) {
        // Still loading: it shows itself once its view has rendered.
        if TabState::has(&state.building, &label) || TabState::has(&state.loading, &label) {
            return Ok(());
        }
        if window.is_minimized().unwrap_or(false) {
            window.unminimize()?;
        }
        windows::place_sticky(&window, &look)?;
        let former = over.and_then(|over| app.get_webview_window(&sticky_label(over)));
        let at = former.and_then(|former| {
            tabs::take_over_position(
                former.is_minimized().unwrap_or(true),
                former.is_maximized().unwrap_or(true),
                former.outer_position().ok().map(|at| (at.x, at.y)),
            )
        });
        if let Some((x, y)) = at {
            window.set_position(tauri::PhysicalPosition::new(x, y))?;
        }
        // After the last move: a place no monitor shows is brought back.
        windows::bring_back(&window);
        if focus {
            windows::show_and_focus(&window);
        } else {
            windows::show_quietly(&window);
        }
        conceal_others(app, &label);
        return Ok(());
    }
    if !TabState::set(&state.building, &label, true) {
        return Ok(());
    }
    if !focus {
        TabState::set(&state.quiet, &label, true);
    }
    let folder = windows::folder_of(service, key);
    let built = folder.and_then(|folder| {
        let title = service.store().title(&folder, &key.id)?;
        windows::build_sticky(app, &look, &label, &title, focus)
    });
    TabState::set(&state.building, &label, false);
    if built.is_err() {
        TabState::set(&state.quiet, &label, false);
    }
    built
}

/// Where the window of `key` is now, for the tab that takes it over.
fn seen<R: Runtime>(app: &AppHandle<R>, key: &NoteKey) -> Option<Bounds> {
    let label = sticky_label(key);
    app.state::<BoundsSaver>().flush(Some(&label));
    app.get_webview_window(&label)
        .and_then(|window| windows::window_bounds(&window.as_ref().window()))
}

/// Makes the tab `key` the shown one without asking the former one to save: for a tab that has
/// to be seen because it could not save.
pub fn front_now<R: Runtime>(app: &AppHandle<R>, service: &NotesService, key: &NoteKey) {
    let state = app.state::<TabState>();
    let _ops = state.ops();
    let former = tabs::front_of(service.meta(), key);
    let at = seen(app, &former);
    let shown = tabs::activate(service.meta(), key, at)
        .map_err(AppError::from)
        .and_then(|_| present(app, service, key, Some(&former), true));
    if let Err(error) = shown {
        eprintln!("hangar-note: tab not shown: {error}");
    }
    notify(app, service, key);
}

/// `ask` for the window `label`, unless its view is still to render: that one holds nothing typed
/// and would only be waited for in vain.
fn ask_unless_loading(
    loading: &Mutex<HashSet<String>>,
    label: &str,
    ask: impl FnOnce() -> Asked,
) -> Asked {
    if TabState::has(loading, label) {
        Asked::NoWindow
    } else {
        ask()
    }
}

/// The former view saves first; if it cannot, it stays in front and says why (`NotSaved`).
pub fn save_front<R: Runtime>(app: &AppHandle<R>, key: &NoteKey) -> Result<(), AppError> {
    let label = sticky_label(key);
    if windows::send_after_flush(&ask_tab(app, key)) {
        return Ok(());
    }
    if let Some(window) = app.get_webview_window(&label) {
        windows::show_and_focus(&window);
    }
    Err(AppError::NotSaved)
}

/// Switches the window of `key` to that tab. Blocks while the former one saves. `named`: the
/// window and tab number a view asked with, checked again after that save.
pub fn switch_to<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    key: &NoteKey,
    named: Option<(&NoteKey, u32)>,
) -> Result<(), AppError> {
    let state = app.state::<TabState>();
    if !tabs::is_behind(service.meta(), key) {
        let label = sticky_label(key);
        match app.get_webview_window(&label) {
            // Loaded, also one that is not to be seen yet: shown now.
            Some(window) if !TabState::has(&state.loading, &label) => {
                windows::show_and_focus(&window);
                conceal_others(app, &label);
            }
            Some(_) => {}
            None => {
                let _ops = state.ops();
                present(app, service, key, None, true)?;
            }
        }
        return Ok(());
    }
    let former = tabs::front_of(service.meta(), key);
    save_front(app, &former)?;
    let _ops = state.ops();
    // Switched elsewhere while the former tab saved: that was the later wish.
    if tabs::front_of(service.meta(), key) != former {
        return Ok(());
    }
    let at = seen(app, &former);
    match named {
        Some((caller, tab)) => {
            if !tabs::activate_member(service.meta(), caller, tab, key, at)? {
                return Err(AppError::NotAllowed);
            }
        }
        None => {
            if !tabs::activate(service.meta(), key, at)? {
                return Ok(());
            }
        }
    }
    if let Err(error) = present(app, service, key, Some(&former), true) {
        // The window stays with the tab it showed.
        if let Err(undo) = tabs::activate(service.meta(), &former, None) {
            eprintln!("hangar-note: tab not switched back: {undo}");
        }
        return Err(error);
    }
    notify(app, service, key);
    Ok(())
}

/// The window a new tab goes to: the sticky window used last that is in sight, by the note it
/// shows. Never the window of `joining`, a hidden one or a note that peeks (ADR 0017).
pub fn target<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    joining: Option<&NoteKey>,
) -> Option<NoteKey> {
    let state = app.try_state::<TabState>()?;
    let recent = state.recent.newest_first();
    let recent = recent.iter().filter_map(|label| sticky_of(label));
    tabs::pick_target(service.meta(), recent, joining, |front| {
        let label = sticky_label(front);
        app.get_webview_window(&label).is_some()
            && !crate::project_sticky::is_hidden(app, &label)
            && !app
                .try_state::<windows::Peeks>()
                .is_some_and(|peeks| peeks.is_peeking(&label))
    })
}

/// Whether a new sticky window becomes a tab, as the settings say.
pub fn as_tabs<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<SettingsStore>()
        .is_some_and(|settings| settings.get().open_stickies == StickyOpen::Tabs)
}

/// Attaches `joining`, on the desktop already, to the window that shows `front` and switches to
/// it. The caller has let `front` save. When the tab's window does not come, the join is taken
/// back.
pub fn attach<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    front: &NoteKey,
    joining: &NoteKey,
) -> Result<(), AppError> {
    let state = app.state::<TabState>();
    let _ops = state.ops();
    let front = tabs::front_of(service.meta(), front);
    let left = tabs::others_of(service.meta(), joining);
    app.state::<BoundsSaver>()
        .flush(Some(&sticky_label(joining)));
    let at = seen(app, &front);
    // Either of the two left the desktop while the front one saved.
    if !tabs::join(service.meta(), &front, joining, at)? {
        return Err(AppError::NotAllowed);
    }
    // "Only with its project" rests while a note is a tab (ADR 0028).
    for key in tabs::others_of(service.meta(), joining)
        .iter()
        .chain([joining])
    {
        crate::project_sticky::untrack(app, &sticky_label(key));
    }
    if let Err(error) = present(app, service, joining, Some(&front), true) {
        tabs::undo_join(service.meta(), &front, joining)?;
        settle(app, service, std::slice::from_ref(&front), None, false);
        settle(app, service, &left, None, false);
        // One that was on the desktop before keeps its window.
        if let Some(window) = app.get_webview_window(&sticky_label(joining)) {
            windows::show_quietly(&window);
        }
        return Err(error);
    }
    notify(app, service, joining);
    settle(app, service, &left, None, false);
    Ok(())
}

/// After a tab left a window whose other tabs are `left`: the one in front now is shown, where
/// the window `over` stands, and a note left alone is an ordinary sticky note again. Under `ops`.
fn settle<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    left: &[NoteKey],
    over: Option<&NoteKey>,
    focus: bool,
) {
    let Some(any) = left.first() else {
        return;
    };
    let front = tabs::front_of(service.meta(), any);
    let visible = app
        .get_webview_window(&sticky_label(&front))
        .is_some_and(|window| window.is_visible().unwrap_or(false));
    if !visible {
        if let Err(error) = present(app, service, &front, over, focus) {
            eprintln!("hangar-note: tab not shown: {error}");
        }
    }
    if tabs::group_of(service.meta(), &front).is_none() {
        let look = service.meta().get(&front.scope, &front.id);
        crate::project_sticky::track(app, service, &front, &look, true);
    }
    for key in left {
        notify(app, service, key);
    }
}

/// [`close_and_hand_on`] under `ops`.
fn hand_on<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    key: &NoteKey,
    leave: impl FnOnce() -> Result<(), AppError>,
) -> Result<(), AppError> {
    let label = sticky_label(key);
    let left = tabs::others_of(service.meta(), key);
    let focus = app
        .get_webview_window(&label)
        .is_some_and(|window| window.is_focused().unwrap_or(false));
    leave()?;
    // The neighbor's window first: without a tray icon the app ends with its last window.
    settle(app, service, &left, Some(key), focus);
    if let Some(window) = app.get_webview_window(&label) {
        window.destroy()?;
    }
    Ok(())
}

/// Ends the sticky window of `key`: `leave` takes the note off the desktop (or deletes it), the
/// tab behind it takes the window's place, then the window goes.
pub fn close_and_hand_on<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    key: &NoteKey,
    leave: impl FnOnce() -> Result<(), AppError>,
) -> Result<(), AppError> {
    let state = app.state::<TabState>();
    let _ops = state.ops();
    hand_on(app, service, key, leave)
}

/// The note the calling window names by `tab`; `NotAllowed` outside its own group.
fn named(service: &NotesService, caller: &NoteKey, tab: u32) -> Result<NoteKey, AppError> {
    tabs::member_for(service.meta(), caller, tab).ok_or(AppError::NotAllowed)
}

pub fn activate<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    caller: &NoteKey,
    tab: u32,
) -> Result<(), AppError> {
    let key = named(service, caller, tab)?;
    switch_to(app, service, &key, Some((caller, tab)))?;
    windows::opened_by_person(service, &windows::folder_of(service, &key)?, &key.id);
    Ok(())
}

/// Puts a tab of the caller's window at another place of its strip. Nothing has to save for it.
pub fn move_tab<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    caller: &NoteKey,
    tab: u32,
    to: usize,
) -> Result<(), AppError> {
    let state = app.state::<TabState>();
    let _ops = state.ops();
    if !tabs::move_member(service.meta(), caller, tab, to)? {
        return Err(AppError::NotAllowed);
    }
    notify(app, service, caller);
    Ok(())
}

/// Asks the hidden or other tab `key` to save. A view that never rendered holds nothing typed.
fn ask_tab<R: Runtime>(app: &AppHandle<R>, key: &NoteKey) -> Asked {
    let label = sticky_label(key);
    ask_unless_loading(&app.state::<TabState>().loading, &label, || {
        windows::ask_to_save(app, &app.state::<Replies>(), &label)
    })
}

/// Lets a tab save before a cross ends it. One that cannot comes to the front; one that does not
/// answer stays where it is, so that closing it again from here closes it if its view hangs.
fn save_to_close<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    key: &NoteKey,
) -> Result<(), AppError> {
    let asked = ask_tab(app, key);
    let state = app.state::<TabState>();
    if state
        .unanswered
        .may_discard(&sticky_label(key), &asked, Instant::now())
    {
        return Ok(());
    }
    if asked == Asked::NoAnswer {
        return Err(AppError::NoAnswer);
    }
    front_now(app, service, key);
    Err(AppError::NotSaved)
}

/// The cross on a tab: that note goes back into the list; an empty new one goes, as closing it
/// does. `caller` has saved already.
pub fn close_tab<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    caller: &NoteKey,
    tab: u32,
) -> Result<(), AppError> {
    let key = named(service, caller, tab)?;
    if key != *caller {
        save_to_close(app, service, &key)?;
    }
    app.state::<BoundsSaver>().flush(Some(&sticky_label(&key)));
    close_and_hand_on(app, service, &key, || {
        if !service.close_tab(caller, tab, &key)? {
            return Err(AppError::NotAllowed);
        }
        Ok(())
    })?;
    windows::notify_hub(app);
    Ok(())
}

/// The cross of the window: every tab goes back into the list, each saved first. One that cannot
/// save keeps the window and comes to the front. `caller` has saved already.
pub fn close_all<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    caller: &NoteKey,
) -> Result<(), AppError> {
    let others = tabs::others_of(service.meta(), caller);
    for key in &others {
        save_to_close(app, service, key)?;
    }
    app.state::<BoundsSaver>().flush(None);
    let state = app.state::<TabState>();
    let ops = state.ops();
    // A tab that came or went while the others saved: nothing closes, the cross asks again.
    if !service.close_tabs(caller, &others)? {
        return Err(AppError::NotAllowed);
    }
    // The hidden ones first, the caller's window last.
    for key in others.iter().chain([caller]) {
        if let Some(window) = app.get_webview_window(&sticky_label(key)) {
            window.destroy()?;
        }
    }
    drop(ops);
    windows::notify_hub(app);
    Ok(())
}

/// "Move to its own window": the tab leaves its group and stands a step aside, the window keeps
/// its place with the neighbor.
pub fn detach<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    caller: &NoteKey,
    tab: u32,
) -> Result<(), AppError> {
    let key = named(service, caller, tab)?;
    // Nothing is destroyed, so no second try is kept for it.
    let asked = ask_tab(app, &key);
    if !replies::is_saved(&asked) {
        if asked != Asked::NoAnswer {
            front_now(app, service, &key);
        }
        return Err(AppError::NotSaved);
    }
    let state = app.state::<TabState>();
    let _ops = state.ops();
    let left = tabs::others_of(service.meta(), &key);
    let front = tabs::front_of(service.meta(), &key);
    let at = seen(app, &front);
    if !tabs::leave_member(service.meta(), caller, tab, &key, at)? {
        return Err(AppError::NotAllowed);
    }
    let areas = windows::areas(app);
    service.meta().update(&key.scope, &key.id, |look| {
        if let Some(from) = at.or(look.bounds) {
            let full = bounds::remember(look.bounds, from, look.rolled_up);
            look.bounds = Some(bounds::cascade(full, &areas));
        }
    })?;
    // The window's place first, so the detached note ends up in front of it.
    settle(app, service, &left, None, false);
    present(app, service, &key, None, true)?;
    let look = service.meta().get(&key.scope, &key.id);
    crate::project_sticky::track(app, service, &key, &look, true);
    notify(app, service, &key);
    Ok(())
}

/// "Attach as tab" in the notes area: the note becomes a tab of the sticky window used last.
/// Without such a window it opens as one.
pub fn attach_by_hand<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    folder: &NoteFolder,
    id: &str,
) -> Result<(), AppError> {
    let key = NotesService::key(folder, id)?;
    if tabs::group_of(service.meta(), &key).is_some() {
        switch_to(app, service, &key, None)?;
        windows::opened_by_person(service, folder, id);
        return Ok(());
    }
    let Some(front) = target(app, service, Some(&key)) else {
        return windows::open_sticky(app, service, folder, id);
    };
    service.store().title(folder, &key.id)?;
    save_front(app, &front)?;
    let was_open = service.meta().get(&key.scope, &key.id).open;
    if was_open {
        let label = sticky_label(&key);
        // Attached by the person: a note that peeks stays.
        if let Some(peeks) = app.try_state::<windows::Peeks>() {
            peeks.touched(&label);
        }
        save_front(app, &key)?;
    } else {
        service.set_open(&key, true)?;
    }
    if let Err(error) = attach(app, service, &front, &key) {
        if !was_open && app.get_webview_window(&sticky_label(&key)).is_none() {
            if let Err(undo) = service.set_open(&key, false) {
                eprintln!("hangar-note: note left on the desktop: {undo}");
            }
        }
        return Err(error);
    }
    windows::opened_by_person(service, folder, id);
    windows::notify_hub(app);
    Ok(())
}

/// Another program changed the scopes named: a tab whose note is gone leaves its window, and the
/// tab strips follow new titles, each window told once. A note that is gone keeps its window, a
/// step aside, when it is shown or may hold unsaved text, so the text can still be copied.
pub fn outside_changed<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    scopes: &std::collections::BTreeSet<String>,
) {
    let mut told = HashSet::new();
    for (scope, id, look) in service.meta().open_notes() {
        if look.tabs.is_none() || !scopes.contains(&scope) {
            continue;
        }
        let key = NoteKey { scope, id };
        if tabs::group_of(service.meta(), &key).is_none() {
            continue;
        }
        let gone = windows::folder_of(service, &key).is_ok_and(|folder| {
            matches!(
                service.store().title(&folder, &key.id),
                Err(NotesError::UnknownNote)
            )
        });
        if !gone {
            if !told.contains(&key) {
                told.extend(tabs::others_of(service.meta(), &key));
                told.insert(key.clone());
                notify(app, service, &key);
            }
            continue;
        }
        if let Err(error) = drop_gone(app, service, &key) {
            eprintln!("hangar-note: tab of a deleted note not closed: {error}");
        }
    }
}

fn drop_gone<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    key: &NoteKey,
) -> Result<(), AppError> {
    let label = sticky_label(key);
    // A hidden tab may hold text it could not write (a flush before quitting left it there).
    let saved = tabs::is_behind(service.meta(), key) && replies::is_saved(&ask_tab(app, key));
    let state = app.state::<TabState>();
    let _ops = state.ops();
    let window = app.get_webview_window(&label);
    let keep = window.filter(|_| !saved || !tabs::is_behind(service.meta(), key));
    let Some(window) = keep else {
        return hand_on(app, service, key, || {
            Ok(service.set_open(key, false).map(|_| ())?)
        });
    };
    let left = tabs::others_of(service.meta(), key);
    let at = seen(app, key).filter(|_| !tabs::is_behind(service.meta(), key));
    tabs::leave(service.meta(), key, at)?;
    settle(app, service, &left, None, false);
    step_aside(app, service, key, &window)?;
    notify(app, service, key);
    Ok(())
}

fn step_aside<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    key: &NoteKey,
    window: &WebviewWindow<R>,
) -> Result<(), AppError> {
    let areas = windows::areas(app);
    let look = service.meta().update(&key.scope, &key.id, |look| {
        look.bounds = look.bounds.map(|at| bounds::cascade(at, &areas));
    })?;
    if let Err(error) = windows::place_sticky(window, &look) {
        eprintln!("hangar-note: sticky note not moved: {error}");
    }
    windows::show_quietly(window);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_still_loading_is_not_asked_to_save() {
        let loading = Mutex::new(HashSet::from(["note-a".to_owned()]));
        let asked = ask_unless_loading(&loading, "note-a", || panic!("asked"));
        assert_eq!(asked, Asked::NoWindow);
        let asked = ask_unless_loading(&loading, "note-b", || Asked::NoAnswer);
        assert_eq!(asked, Asked::NoAnswer);
    }
}
