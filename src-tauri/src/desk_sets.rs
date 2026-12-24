//! Desk sets (ADR 0048): the windows' side of the core's `sets`. Only the notes area (label
//! `hub`) and the tray reach them; a sticky note learns nothing about sets.
//!
//! A switch saves first: every editor that is about to end, and the notes area, is asked to save,
//! with no lock held, then its window is hidden and it is asked once more. A sticky note that
//! cannot, or does not answer, comes back. Then `meta.json` changes in one write and the windows
//! follow, under the tabs' lock (`sticky_tabs`, ADR 0043). Switches run one after the other; a
//! second one is refused.

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use serde::Serialize;
use tauri::{AppHandle, Emitter as _, Manager as _, Runtime, State, WebviewWindow};

use hangar_note_core::fsio::lock;
use hangar_note_core::replies::{self, Replies};
use hangar_note_core::service::{NoteKey, NotesService};
use hangar_note_core::sets::{self, LeavingViews, Saved, SetNote, SetRow, SetStore};
use hangar_note_core::ui::tabs;

use crate::sticky_tabs;
use crate::windows::{
    self, sticky_label, sticky_of, AppError, BoundsSaver, FLUSH_REQUESTED_EVENT, HUB_LABEL,
    NOTE_REPLY_TIMEOUT,
};

/// Held while a switch runs.
#[derive(Debug, Default)]
pub struct SwitchGate(Mutex<()>);

impl SwitchGate {
    /// `None` while another switch runs. A switch that panicked guards nothing that could be
    /// left half done, so its poisoned lock is taken over.
    fn enter(&self) -> Option<MutexGuard<'_, ()>> {
        match self.0.try_lock() {
            Ok(turn) => Some(turn),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
}

/// What a switch came to.
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct SwitchReport {
    /// Notes of the set that are on the desktop now.
    pub shown: usize,
    /// Sticky notes that stayed on the desktop because they could not save.
    pub stayed: usize,
    /// Notes of the set that are deleted or archived.
    pub missing: usize,
    /// Notes of the set whose window could not be opened.
    pub failed: usize,
}

/// The desktop as it is now, with every window's place written first.
fn snapshot<R: Runtime>(app: &AppHandle<R>, service: &NotesService) -> Vec<SetNote> {
    let saver = app.state::<BoundsSaver>();
    for (label, window) in app.webview_windows() {
        let Some(key) = sticky_of(&label) else {
            continue;
        };
        // A hidden tab's window may stand where the group was long ago.
        if sticky_tabs::is_behind(app, &label) {
            continue;
        }
        if let Some(bounds) = windows::window_bounds(&window.as_ref().window()) {
            let rolled = windows::is_rolled(app, &label);
            saver.moved(label, key, bounds, rolled);
        }
    }
    saver.flush(None);
    sets::snapshot(service.meta(), |key| {
        app.try_state::<windows::Peeks>()
            .is_some_and(|peeks| peeks.is_peeking(&sticky_label(key)))
    })
}

/// Asks the windows `labels` to save; answers those that did (or have no window).
fn saved_among<R: Runtime>(app: &AppHandle<R>, labels: &[String]) -> HashSet<String> {
    app.state::<Replies>()
        .ask_all(
            labels,
            |label| {
                app.get_webview_window(label).is_some()
                    && app.emit_to(label, FLUSH_REQUESTED_EVENT, ()).is_ok()
            },
            NOTE_REPLY_TIMEOUT,
        )
        .into_iter()
        .filter(|(_, asked)| replies::is_saved(asked))
        .map(|(label, _)| label)
        .collect()
}

/// Keys a switch holds back. Whatever is still held when this is dropped is released, also when
/// the switch fails or panics.
struct Held<C: Clone> {
    keys: Mutex<Vec<NoteKey>>,
    context: C,
    release: fn(&C, &NoteKey),
}

impl<C: Clone> Held<C> {
    fn new(context: C, release: fn(&C, &NoteKey)) -> Self {
        Self {
            keys: Mutex::default(),
            context,
            release,
        }
    }

    fn hold(&self, keys: impl IntoIterator<Item = NoteKey>) {
        lock(&self.keys).extend(keys);
    }

    /// Moves those of `keys` that are held into a guard of their own.
    fn split_off(&self, keys: &[NoteKey]) -> Self {
        let other = Self::new(self.context.clone(), self.release);
        let mut held = lock(&self.keys);
        let (moved, kept): (Vec<NoteKey>, Vec<NoteKey>) =
            held.drain(..).partition(|key| keys.contains(key));
        *held = kept;
        other.hold(moved);
        other
    }
}

impl<C: Clone> Drop for Held<C> {
    fn drop(&mut self) {
        for key in lock(&self.keys).drain(..) {
            (self.release)(&self.context, &key);
        }
    }
}

/// The window of `key` may be shown again, and is if it belongs on the screen. One still loading
/// shows itself once its view has rendered.
fn come_back<R: Runtime>(app: &&AppHandle<R>, key: &NoteKey) {
    let label = sticky_label(key);
    sticky_tabs::set_leaving(app, &label, false);
    let service = app.state::<Arc<NotesService>>();
    if !service.meta().get(&key.scope, &key.id).open
        || sticky_tabs::is_loading(app, &label)
        || sticky_tabs::is_behind(app, &label)
        || crate::project_sticky::is_hidden(app, &label)
    {
        return;
    }
    if let Some(window) = app.get_webview_window(&label) {
        windows::show_quietly(&window);
    }
}

/// The windows of a switch. Those it hides are held until it is over, so a switch that fails
/// anywhere leaves nothing hidden.
struct Views<'a, R: Runtime> {
    app: &'a AppHandle<R>,
    hidden: Held<&'a AppHandle<R>>,
}

impl<R: Runtime> LeavingViews for Views<'_, R> {
    fn loading(&self, key: &NoteKey) -> bool {
        sticky_tabs::is_loading(self.app, &sticky_label(key))
    }

    /// The notes area saves too, since a note of the set may be open in it.
    fn save(&self, keys: &[NoteKey]) -> Saved {
        let mut labels: Vec<String> = keys.iter().map(sticky_label).collect();
        labels.push(HUB_LABEL.to_owned());
        let saved = saved_among(self.app, &labels);
        Saved {
            notes: keys
                .iter()
                .filter(|key| saved.contains(&sticky_label(key)))
                .cloned()
                .collect(),
            hub: saved.contains(HUB_LABEL),
        }
    }

    fn hide(&self, keys: &[NoteKey]) {
        for key in keys {
            let label = sticky_label(key);
            sticky_tabs::set_leaving(self.app, &label, true);
            self.hidden.hold([key.clone()]);
            let Some(window) = self.app.get_webview_window(&label) else {
                continue;
            };
            if let Err(error) = window.hide() {
                eprintln!("hangar-note: sticky note not hidden for a set: {error}");
            }
        }
    }
}

/// The windows of the notes now on the desktop, only the last one with the focus. A note
/// whose window cannot be opened goes back off the desktop, unless it was there before; returns
/// how many could not be opened.
fn present_all<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    keys: &[NoteKey],
    open_before: &HashSet<NoteKey>,
) -> usize {
    let mut queue: VecDeque<NoteKey> = keys
        .iter()
        .filter(|key| !tabs::is_behind(service.meta(), key))
        .cloned()
        .collect();
    let mut failed = 0;
    while let Some(key) = queue.pop_front() {
        let last = queue.is_empty();
        let Err(error) = sticky_tabs::present(app, service, &key, None, last) else {
            continue;
        };
        eprintln!("hangar-note: sticky note of a set not shown: {error}");
        if app.get_webview_window(&sticky_label(&key)).is_some() {
            continue;
        }
        failed += 1;
        if open_before.contains(&key) {
            continue;
        }
        let others = tabs::others_of(service.meta(), &key);
        if let Err(undo) = service.set_open(&key, false) {
            eprintln!("hangar-note: note left on the desktop: {undo}");
            continue;
        }
        // The window passes to another tab, which has none yet.
        if let Some(other) = others.first() {
            queue.push_back(tabs::front_of(service.meta(), other));
        }
    }
    failed
}

/// Shows the set `id` on the desktop. Blocks while views save: never on the main thread.
pub fn switch<R: Runtime>(app: &AppHandle<R>, id: &str) -> Result<SwitchReport, AppError> {
    let service = Arc::clone(app.state::<Arc<NotesService>>().inner());
    let gate = app.state::<SwitchGate>();
    let Some(_turn) = gate.enter() else {
        return Err(AppError::NotAllowed);
    };
    let notes = app.state::<Arc<SetStore>>().notes(id)?;
    let usable = |key: &NoteKey| service.can_show(key);
    let missing = sets::missing(&notes, usable);
    // Nothing of the set is left to show: the desktop stays as it is.
    if missing == notes.len() {
        return Ok(SwitchReport {
            missing,
            ..SwitchReport::default()
        });
    }
    let leaving = sets::leaving(service.meta(), &notes, usable);
    let views = Views {
        app,
        hidden: Held::new(app, come_back),
    };
    let saved = sets::save_leaving(&views, &leaving).ok_or(AppError::NotSaved)?;
    // Places still on their way must not land on top of the set's.
    app.state::<BoundsSaver>().flush(None);
    let (applied, failed) = {
        let tab_state = app.state::<sticky_tabs::TabState>();
        let _ops = tab_state.ops();
        let open_before: HashSet<NoteKey> = notes
            .iter()
            .map(SetNote::key)
            .filter(|key| service.meta().get(&key.scope, &key.id).open)
            .collect();
        let applied = service.switch_desk(&notes, &saved)?;
        // Those that stayed stand last: the last window gets the focus, and there a note says
        // why it could not save.
        let on_desktop: Vec<NoteKey> = applied
            .shown
            .iter()
            .chain(&applied.stuck)
            .cloned()
            .collect();
        for key in &on_desktop {
            if let Some(peeks) = app.try_state::<windows::Peeks>() {
                peeks.touched(&sticky_label(key));
            }
        }
        for key in &applied.stuck {
            crate::project_sticky::summoned(app, &sticky_label(key));
        }
        // Those that leave stay hidden until their windows are destroyed, so nothing shows one
        // meanwhile and takes what would then be typed into it. All others may be shown again.
        let gone = views.hidden.split_off(&applied.left);
        drop(views);
        // The new windows first: without a tray icon the app ends with its last window.
        let failed = present_all(app, &service, &on_desktop, &open_before);
        for key in &applied.left {
            if let Some(window) = app.get_webview_window(&sticky_label(key)) {
                if let Err(error) = window.destroy() {
                    eprintln!("hangar-note: sticky note not closed for a set: {error}");
                }
            }
        }
        drop(gone);
        for key in &on_desktop {
            let label = sticky_label(key);
            let look = service.meta().get(&key.scope, &key.id);
            if !look.open {
                continue;
            }
            if look.tabs.is_some() {
                crate::project_sticky::untrack(app, &label);
            } else {
                crate::project_sticky::track(app, &service, key, &look, true);
            }
            sticky_tabs::notify(app, &service, key);
        }
        (applied, failed)
    };
    windows::notify_hub(app);
    Ok(SwitchReport {
        shown: applied.shown.len().saturating_sub(failed),
        stayed: applied.stuck.len(),
        missing,
        failed,
    })
}

/// A switch from the tray, which runs on the main thread: the answers of the views arrive there.
pub fn switch_from_tray<R: Runtime>(app: &AppHandle<R>, id: &str) {
    let app = app.clone();
    let id = id.to_owned();
    std::thread::spawn(move || {
        if let Err(error) = switch(&app, &id) {
            eprintln!("hangar-note: desk set not shown: {}", error.code());
            if let Err(error) = windows::open_hub(&app) {
                eprintln!("hangar-note: notes area not opened: {error}");
            }
        }
    });
}

fn hub_only(window: &WebviewWindow) -> Result<(), AppError> {
    if window.label() == HUB_LABEL {
        Ok(())
    } else {
        Err(AppError::NotAllowed)
    }
}

/// Runs one change of the sets off the async runtime, then builds the tray menu anew and answers
/// the sets as they are.
async fn change(
    app: AppHandle,
    window: WebviewWindow,
    work: impl FnOnce(&AppHandle, &SetStore) -> Result<(), AppError> + Send + 'static,
) -> Result<Vec<SetRow>, AppError> {
    hub_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let store = app.state::<Arc<SetStore>>();
        work(&app, &store)?;
        crate::tray::refresh(&app);
        Ok(store.list())
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?
}

#[tauri::command]
pub async fn list_desk_sets(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<Vec<SetRow>, AppError> {
    change(app, window, |_, _| Ok(())).await
}

/// The sticky notes on the desktop now, saved under `name`.
#[tauri::command]
pub async fn save_desk_set(
    app: AppHandle,
    window: WebviewWindow,
    name: String,
) -> Result<Vec<SetRow>, AppError> {
    change(app, window, move |app, store| {
        let notes = snapshot(app, &app.state::<Arc<NotesService>>());
        Ok(store.save(&name, notes)?)
    })
    .await
}

/// The set `id` holds the desktop as it is now.
#[tauri::command]
pub async fn update_desk_set(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
) -> Result<Vec<SetRow>, AppError> {
    change(app, window, move |app, store| {
        let notes = snapshot(app, &app.state::<Arc<NotesService>>());
        Ok(store.update(&id, notes)?)
    })
    .await
}

#[tauri::command]
pub async fn rename_desk_set(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
    name: String,
) -> Result<Vec<SetRow>, AppError> {
    change(app, window, move |_, store| Ok(store.rename(&id, &name)?)).await
}

#[tauri::command]
pub async fn delete_desk_set(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
) -> Result<Vec<SetRow>, AppError> {
    change(app, window, move |_, store| Ok(store.delete(&id)?)).await
}

/// "Undo" of the last update or delete of the set `id`.
#[tauri::command]
pub async fn restore_desk_set(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
) -> Result<Vec<SetRow>, AppError> {
    change(app, window, move |_, store| Ok(store.restore(&id)?)).await
}

#[tauri::command]
pub async fn switch_desk_set(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
) -> Result<SwitchReport, AppError> {
    hub_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || switch(&app, &id))
        .await
        .map_err(|error| AppError::Task(error.to_string()))?
}

/// The sets for the tray menu; none before the store is there.
pub fn tray_sets<R: Runtime>(app: &AppHandle<R>) -> Vec<SetRow> {
    app.try_state::<Arc<SetStore>>()
        .map(|store: State<'_, Arc<SetStore>>| store.list())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_is_refused_only_while_another_runs() {
        let gate = SwitchGate::default();
        let turn = gate.enter();
        assert!(turn.is_some());
        assert!(gate.enter().is_none());
        drop(turn);
        let poisoned = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _turn = gate.enter();
                    panic!("a switch that fails");
                })
                .join()
        });
        assert!(poisoned.is_err());
        assert!(gate.enter().is_some());
    }

    type Released = std::cell::RefCell<Vec<String>>;

    fn note_released(released: &&Released, key: &NoteKey) {
        released.borrow_mut().push(key.id.clone());
    }

    fn keys(ids: &[&str]) -> Vec<NoteKey> {
        ids.iter()
            .map(|id| NoteKey {
                scope: "general".to_owned(),
                id: (*id).to_owned(),
            })
            .collect()
    }

    #[test]
    fn what_was_split_off_stays_held_until_its_own_guard_drops() {
        let released = Released::default();
        let held = Held::new(&released, note_released);
        held.hold(keys(&["stays", "leaves", "other"]));
        let leaving = held.split_off(&keys(&["leaves"]));
        drop(held);
        assert_eq!(*released.borrow(), ["stays", "other"]);
        drop(leaving);
        assert_eq!(*released.borrow(), ["stays", "other", "leaves"]);
    }

    #[test]
    fn a_panic_releases_what_is_held() {
        let released = Released::default();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let held = Held::new(&released, note_released);
            held.hold(keys(&["hidden"]));
            panic!("a switch that fails");
        }));
        assert!(outcome.is_err());
        assert_eq!(*released.borrow(), ["hidden"]);
    }
}
