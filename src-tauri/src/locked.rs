//! The locked private notes in the app (ADR 0053): thin commands over the core's
//! `LockedNotes`, which keeps every rule about when something may happen, and what that one needs
//! from the app around it ([`AppShell`]).
//!
//! - **Windows.** The notes area holds everything about access: code, set-up, Hello, moves. A
//!   locked note on the desktop (`locked-note-<n>`) reads and saves its own note, which the
//!   backend takes from the window's label; it never names one. No other window calls anything
//!   here, neither by its capability nor by [`place_of`].
//! - **Threads.** Every command runs on a worker: covering the windows needs the main thread's next
//!   turn.
//! - **Content.** What carries a title, a text or the code reaches a window only after
//!   `locked_windows::enter`, and not any more once the session has ended ([`content`]).
//! - The recovery code and a text come in as strings that are wiped after use, and never reach an
//!   error or a log.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hangar_note_core::color::NoteColor;
use hangar_note_core::dictation::DictationService;
use hangar_note_core::fsio::lock;
use hangar_note_core::locked::views::{
    CodeFile, DeviceOffer, ListView, MoveView, MovesView, NoteView, SaveView, SessionError, SetUp,
    Status, StickyStatus, TrashView, Unlocked, VersionText, VersionsView,
};
use hangar_note_core::locked::{
    is_sticky_label, DeviceUnlock, IdleLimit, LockReason, LockedNotes, LockedStore, Places,
    PlainSide, Refused, Remains, Shell, Sticky,
};
use hangar_note_core::meta::{Bounds, NoteLook};
use hangar_note_core::notes::{NoteFolder, NotesError, MAX_NOTE_BYTES};
use hangar_note_core::replies::{Asked, NoteReply, Replies};
use hangar_note_core::requests::Requests;
use hangar_note_core::service::{NoteKey, NotesService};
use hangar_note_core::settings::SettingsStore;
use hangar_note_core::ui::titles::APP_NAME;
use hangar_note_core::vault::{SharedNotes, VaultId, CODE_FILE_EXTENSION, CODE_FILE_NAME};
use tauri::{AppHandle, Emitter as _, Manager as _, Runtime, State, WebviewWindow, Window};
use zeroize::Zeroizing;

use crate::hello::Prompts;
use crate::locked_windows::{self, Covers};
use crate::secret_clipboard::SecretClipboard;
use crate::session_lock::{Event, SessionWatch};
use crate::windows::{self, AppError, BoundsSaver, HUB_LABEL};

/// To the notes area and every locked note on the desktop: the state or the list changed, ask
/// again. No payload.
pub const CHANGED_EVENT: &str = "locked-changed";
const CODE_FILE_FILTER: &str = "Text";
/// How often texts that wait for a disk, unfinished moves and the windows' places are looked at.
const CHORES_EVERY: Duration = Duration::from_secs(3);

type Locked<'a> = State<'a, Arc<LockedNotes>>;

// ----- What the core needs from the app -------------------------------------------------------

struct AppShell {
    app: AppHandle,
}

impl Places for AppShell {
    /// Also at the start, before most of the app is there: what is not there has shown nothing in
    /// this run. Only the system keeps notifications from the last one.
    fn forget(&self, note: &NoteKey, reminders: &[String]) -> io::Result<()> {
        let app = &self.app;
        let label = windows::sticky_label(note);
        for window in [label.as_str(), HUB_LABEL] {
            end_side_runs(app, window);
        }
        if let Some(window) = app.get_webview_window(&label) {
            window.destroy().map_err(io::Error::other)?;
        }
        // Its rows show the start of a text.
        if app.get_webview_window(windows::SEARCH_LABEL).is_some() {
            windows::close_quick_search(app);
        }
        if let Some(requests) = app.try_state::<Requests>() {
            requests.forget_note(&note.id);
        }
        crate::reminders::forget_shown(app, reminders)
    }

    fn forget_title(&self, title: &str) -> io::Result<()> {
        if let Some(settings) = self.app.try_state::<SettingsStore>() {
            settings
                .unignore_link_title(title)
                .map_err(io::Error::other)?;
        }
        Ok(())
    }
}

impl Shell for AppShell {
    fn cover(&self) {
        locked_windows::cover(&self.app);
        let Some(covers) = self.app.try_state::<Covers>() else {
            return;
        };
        for label in covers.labels() {
            end_dictation(&self.app, &label);
        }
    }

    fn uncover(&self) {
        if let Some(covers) = self.app.try_state::<Covers>() {
            covers.unlocked();
        }
    }

    fn cancel_prompts(&self) {
        if let Some(prompts) = self.app.try_state::<Prompts>() {
            prompts.cancel();
        }
    }

    fn clear_clipboard(&self) {
        if let Some(clipboard) = self.app.try_state::<SecretClipboard>() {
            clipboard.clear();
        }
    }

    fn destroy(&self, views: &[String]) {
        locked_windows::destroy(&self.app, views);
    }

    fn changed(&self) {
        for label in self.app.webview_windows().keys() {
            if label == HUB_LABEL || is_sticky_label(label) {
                let _ = self.app.emit_to(label.as_str(), CHANGED_EVENT, ());
            }
        }
    }

    fn may_unlock(&self) -> bool {
        self.app
            .try_state::<SessionWatch>()
            .is_some_and(|watch| watch.may_unlock())
    }

    fn device(&self) -> Option<Box<dyn DeviceUnlock>> {
        let hello = self.app.try_state::<Prompts>()?.after_click()?;
        Some(Box::new(hello))
    }

    fn is_project_vault(&self, vault: &VaultId) -> bool {
        self.app
            .try_state::<Arc<SharedNotes>>()
            .is_some_and(|shared| shared.is_project_vault(vault))
    }
}

/// A chat about a note in this window and a dictation into it end; their texts go.
fn end_side_runs<R: Runtime>(app: &AppHandle<R>, label: &str) {
    crate::chat::window_gone(app, label);
    end_dictation(app, label);
}

/// Drops what the window dictates and what waits for it. Closing the microphone may take a moment,
/// which locking does not wait for.
fn end_dictation<R: Runtime>(app: &AppHandle<R>, label: &str) {
    let Some(service) = app.try_state::<DictationService>() else {
        return;
    };
    if !service.busy_for(label) && !service.holds_text(label) {
        return;
    }
    let (service, label) = (service.inner().clone(), label.to_owned());
    std::thread::spawn(move || service.cancel(&label));
}

/// Everything the locked notes work on.
pub struct Parts<'a> {
    pub store: LockedStore,
    pub plain: PlainSide,
    pub notes_root: &'a Path,
    pub data_dir: &'a Path,
    pub minutes: u64,
}

/// Before the first list, the clean-up of earlier versions and every window: carries on what the
/// last run left. Called on the main thread, which Hello then refuses.
pub fn manage(app: &tauri::App, parts: Parts<'_>) {
    app.manage(Prompts::on_main_thread());
    app.manage(DeskPlaces::default());
    let shell = Arc::new(AppShell {
        app: app.handle().clone(),
    });
    let locked = Arc::new(LockedNotes::new(
        parts.store,
        parts.plain,
        parts.notes_root,
        parts.data_dir,
        IdleLimit::from_minutes(parts.minutes),
        shell,
    ));
    locked.start();
    app.manage(locked.clone());
    let watched = locked.clone();
    app.manage(SessionWatch::start(move |event| on_event(&watched, event)));
    let ticking = locked.clone();
    spawn("locked-notes", move || loop {
        ticking.wait_and_tick();
    });
    let handle = app.handle().clone();
    spawn("locked-notes-chores", move || loop {
        std::thread::sleep(CHORES_EVERY);
        write_places(&handle);
        locked.do_chores();
    });
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    let spawned = std::thread::Builder::new().name(name.into()).spawn(work);
    if let Err(error) = spawned {
        // Nothing would lock by itself any more.
        eprintln!("hangar-note: {name} does not run, so the app ends: {error}");
        std::process::exit(1);
    }
}

/// On the watching thread. Standby and the end of Windows wait inside the system's message: nothing
/// runs any more once it has its answer. All else returns at once.
fn on_event(locked: &LockedNotes, event: Event) {
    match event {
        Event::Lock(reason @ (LockReason::Standby | LockReason::Ending)) => {
            locked.lock_and_wait(reason);
        }
        Event::Lock(reason) => locked.lock(reason),
        Event::Woke => locked.tick(),
    }
}

/// Before the app ends: locks and waits. `false`: a text is on no disk yet. Everything is locked
/// already when this is asked a second time.
pub fn lock_for_good<R: Runtime>(app: &AppHandle<R>) -> bool {
    write_places(app);
    app.try_state::<Arc<LockedNotes>>()
        .is_none_or(|locked| locked.lock_and_wait(LockReason::Quit))
}

// ----- Windows --------------------------------------------------------------------------------

/// Where the locked notes on the desktop were moved to, until the next chores write it.
#[derive(Default)]
struct DeskPlaces(Mutex<BTreeMap<String, Bounds>>);

/// A locked note's window was moved or resized.
pub fn moved<R: Runtime>(window: &Window<R>, bounds: Bounds) {
    if let Some(places) = window.try_state::<DeskPlaces>() {
        lock(&places.0).insert(window.label().to_owned(), bounds);
    }
}

fn write_places<R: Runtime>(app: &AppHandle<R>) {
    let (Some(places), Some(locked)) = (
        app.try_state::<DeskPlaces>(),
        app.try_state::<Arc<LockedNotes>>(),
    ) else {
        return;
    };
    let moved: Vec<_> = std::mem::take(&mut *lock(&places.0)).into_iter().collect();
    if !moved.is_empty() {
        locked.place_stickies(&moved);
    }
}

/// The window has gone or its page loads anew: a note it still showed is saved and closed, and a
/// recovery code only it could show opens nothing any more.
pub fn window_gone<R: Runtime>(app: &AppHandle<R>, label: &str) {
    let hub = label == HUB_LABEL;
    if !hub && !is_sticky_label(label) {
        return;
    }
    let Some(locked) = app.try_state::<Arc<LockedNotes>>() else {
        return;
    };
    let (locked, label) = (locked.inner().clone(), label.to_owned());
    std::thread::spawn(move || {
        locked.window_gone(&label);
        if hub && locked.set_up_code().is_ok() {
            locked.cancel_set_up();
        }
    });
}

/// Whether the window shows locked notes: nothing leaves it by the ways of plain notes.
pub fn shows<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    locked_windows::shows(app.try_state::<Covers>().as_deref(), label)
}

/// Whether the window may record: one with locked notes only while they are open.
pub fn may_dictate<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    !shows(app, label)
        || app
            .try_state::<Arc<LockedNotes>>()
            .is_some_and(|locked| locked.is_unlocked())
}

/// At the start: every locked note that lay on the desktop comes back as its cover. How many.
pub fn restore(app: &AppHandle) -> usize {
    let stickies = app.state::<Arc<LockedNotes>>().stickies();
    stickies
        .iter()
        .filter(|sticky| match open_window(app, sticky, true) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("hangar-note: locked note not reopened: {error}");
                false
            }
        })
        .count()
}

/// The sticky note's window, with a title that says nothing. It gets no text before it is known to
/// the cover ([`content`]).
fn open_window(app: &AppHandle, sticky: &Sticky, focus: bool) -> Result<(), AppError> {
    if let Some(window) = app.get_webview_window(&sticky.label) {
        windows::show_and_focus(&window);
        return Ok(());
    }
    let look = NoteLook {
        bounds: sticky.bounds,
        ..NoteLook::default()
    };
    windows::build_sticky(app, &look, &sticky.label, APP_NAME, focus)?;
    if let Some(window) = app.get_webview_window(&sticky.label) {
        locked_windows::enter(&window);
    }
    Ok(())
}

// ----- Who may call -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Hub,
    /// A window on the desktop that shows one locked note, the one the core knows it by.
    Sticky,
}

fn place_of(label: &str, is_sticky: impl FnOnce(&str) -> bool) -> Option<Place> {
    if label == HUB_LABEL {
        Some(Place::Hub)
    } else if is_sticky_label(label) && is_sticky(label) {
        Some(Place::Sticky)
    } else {
        None
    }
}

fn only(window: &WebviewWindow, locked: &LockedNotes, place: Place) -> Result<(), AppError> {
    either(window, locked)
        .and_then(|found| (found == place).then_some(()).ok_or(AppError::NotAllowed))
}

fn either(window: &WebviewWindow, locked: &LockedNotes) -> Result<Place, AppError> {
    place_of(window.label(), |label| locked.is_sticky(label)).ok_or(AppError::NotAllowed)
}

/// Runs `work` for the notes area, off the main thread.
async fn hub<T: Send + 'static>(
    window: &WebviewWindow,
    locked: &Locked<'_>,
    work: impl FnOnce(&LockedNotes) -> Result<T, SessionError> + Send + 'static,
) -> Result<T, AppError> {
    only(window, locked, Place::Hub)?;
    let locked = Arc::clone(locked.inner());
    worker(move || Ok(work(&locked)?)).await
}

/// Runs `work` for a window that shows a locked note, with its label.
async fn view<T: Send + 'static>(
    window: &WebviewWindow,
    locked: &Locked<'_>,
    work: impl FnOnce(&LockedNotes, &str) -> Result<T, SessionError> + Send + 'static,
) -> Result<T, AppError> {
    either(window, locked)?;
    let (locked, label) = (Arc::clone(locked.inner()), window.label().to_owned());
    worker(move || Ok(work(&locked, &label)?)).await
}

/// Runs `work` whose answer carries a title or a text: the window is known to the cover before, and
/// gets nothing if the notes were locked meanwhile.
async fn content<T: Send + 'static>(
    window: WebviewWindow,
    locked: &Locked<'_>,
    place: Place,
    session: u64,
    work: impl FnOnce(&LockedNotes, &str) -> Result<T, SessionError> + Send + 'static,
) -> Result<T, AppError> {
    only(&window, locked, place)?;
    let locked = Arc::clone(locked.inner());
    worker(move || {
        still_open(&locked, session)?;
        locked_windows::enter(&window);
        let answer = work(&locked, window.label())?;
        still_open(&locked, session)?;
        Ok(answer)
    })
    .await
}

fn still_open(locked: &LockedNotes, session: u64) -> Result<(), SessionError> {
    locked
        .is_open(session)
        .then_some(())
        .ok_or_else(|| Refused::Late.into())
}

async fn worker<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| AppError::Task(error.to_string()))?
}

fn short_enough(text: &str) -> Result<(), AppError> {
    if text.len() > MAX_NOTE_BYTES {
        return Err(NotesError::TooLarge {
            size: text.len(),
            max: MAX_NOTE_BYTES,
        }
        .into());
    }
    Ok(())
}

// ----- State ---------------------------------------------------------------------------------

#[tauri::command]
pub async fn locked_status(window: WebviewWindow, locked: Locked<'_>) -> Result<Status, AppError> {
    hub(&window, &locked, |notes| notes.status()).await
}

/// The words for copies and notes without a title, in the window's language. Unusable ones change
/// nothing.
#[tauri::command]
pub async fn locked_set_names(
    window: WebviewWindow,
    locked: Locked<'_>,
    label: String,
    untitled: String,
) -> Result<(), AppError> {
    either(&window, &locked)?;
    locked.set_names(&label, &untitled);
    Ok(())
}

#[tauri::command]
pub async fn locked_news_read(window: WebviewWindow, locked: Locked<'_>) -> Result<(), AppError> {
    hub(&window, &locked, |notes| {
        notes.news_read();
        Ok(())
    })
    .await
}

/// After how many minutes without input the notes lock: 1, 5 or 15. The answer is what is stored.
#[tauri::command]
pub async fn locked_set_minutes(
    app: AppHandle,
    window: WebviewWindow,
    locked: Locked<'_>,
    settings: State<'_, SettingsStore>,
    minutes: u64,
) -> Result<u64, AppError> {
    only(&window, &locked, Place::Hub)?;
    let saved = settings.set_locked_minutes(minutes)?;
    locked.set_limit(IdleLimit::from_minutes(saved.locked_minutes));
    crate::commands::announce_settings(&app);
    Ok(saved.locked_minutes)
}

/// The notes area is about to show locked notes, the set-up or the field for the code: from now on
/// it is covered at every lock and black in captures.
#[tauri::command]
pub async fn locked_enter(window: WebviewWindow, locked: Locked<'_>) -> Result<(), AppError> {
    hub(&window, &locked, |_| Ok(())).await?;
    worker(move || {
        locked_windows::enter(&window);
        Ok(())
    })
    .await
}

/// The notes area shows none of it any more. Its open note is saved and closed, a set-up ends.
/// Refused while its cover is still to be drawn.
#[tauri::command]
pub async fn locked_leave(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: Option<u64>,
) -> Result<(), AppError> {
    only(&window, &locked, Place::Hub)?;
    let locked = Arc::clone(locked.inner());
    worker(move || {
        if let Some(session) = session.filter(|session| locked.is_open(*session)) {
            locked.leave(session, HUB_LABEL)?;
        }
        if locked.set_up_code().is_ok() {
            locked.cancel_set_up();
        }
        if locked_windows::leave(&window) {
            Ok(())
        } else {
            Err(SessionError::from(Refused::Late).into())
        }
    })
    .await
}

/// "Lock now", in the notes area or a sticky note.
#[tauri::command]
pub async fn locked_lock(window: WebviewWindow, locked: Locked<'_>) -> Result<(), AppError> {
    view(&window, &locked, |notes, _| {
        notes.lock(LockReason::Person);
        Ok(())
    })
    .await
}

/// The person typed, clicked or scrolled in a window with an open locked note.
#[tauri::command]
pub async fn locked_input(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
) -> Result<(), AppError> {
    view(&window, &locked, move |notes, _| notes.input(session)).await
}

/// The page shows its cover and no text any more.
#[tauri::command]
pub async fn locked_drawn(window: WebviewWindow, locked: Locked<'_>) -> Result<(), AppError> {
    either(&window, &locked)?;
    worker(move || {
        locked_windows::drawn(&window);
        Ok(())
    })
    .await
}

/// After `locked-cover`: what was typed last, or nothing.
#[tauri::command]
pub async fn locked_handed_over(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    opening: Option<u64>,
    text: Option<String>,
) -> Result<(), AppError> {
    let text = text.map(Zeroizing::new);
    view(&window, &locked, move |notes, label| {
        notes.handed_over(
            session,
            label,
            opening,
            text.as_ref().map(|text| text.as_str()),
        )
    })
    .await
}

// ----- Unlocking and set-up ----------------------------------------------------------------------

#[tauri::command]
pub async fn locked_unlock_code(
    window: WebviewWindow,
    locked: Locked<'_>,
    vault: Option<String>,
    code: String,
) -> Result<Unlocked, AppError> {
    let code = Zeroizing::new(code);
    hub(&window, &locked, move |notes| {
        notes.unlock_with_code(vault.as_deref(), &code)
    })
    .await
}

/// Windows Hello, right after the person's click.
#[tauri::command]
pub async fn locked_unlock_device(
    window: WebviewWindow,
    locked: Locked<'_>,
    vault: Option<String>,
) -> Result<Unlocked, AppError> {
    hub(&window, &locked, move |notes| {
        notes.unlock_with_device(vault.as_deref())
    })
    .await
}

/// "Cancel" while Hello asks.
#[tauri::command]
pub async fn locked_cancel_prompt(
    window: WebviewWindow,
    locked: Locked<'_>,
    prompts: State<'_, Prompts>,
) -> Result<(), AppError> {
    either(&window, &locked)?;
    prompts.cancel();
    Ok(())
}

#[tauri::command]
pub async fn locked_allow_writing(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
) -> Result<(), AppError> {
    hub(&window, &locked, move |notes| notes.allow_writing(session)).await
}

/// "Put my file back" after `vaultFileChanged`.
#[tauri::command]
pub async fn locked_reinstate(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
) -> Result<(), AppError> {
    hub(&window, &locked, move |notes| notes.reinstate(session)).await
}

/// The new recovery code. The one answer that carries it. `start_over` only after a question: a new
/// place takes the one of notes nobody can open any more.
#[tauri::command]
pub async fn locked_begin_set_up(
    window: WebviewWindow,
    locked: Locked<'_>,
    start_over: bool,
) -> Result<SetUp, AppError> {
    only(&window, &locked, Place::Hub)?;
    let locked = Arc::clone(locked.inner());
    worker(move || {
        locked_windows::enter(&window);
        let set_up = locked.begin_set_up(start_over)?;
        // A lock in between ended it: the window must not show a code that opens nothing.
        locked.set_up_code()?;
        Ok(set_up)
    })
    .await
}

#[tauri::command]
pub async fn locked_cancel_set_up(
    window: WebviewWindow,
    locked: Locked<'_>,
) -> Result<(), AppError> {
    hub(&window, &locked, |notes| {
        notes.cancel_set_up();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn locked_copy_code(
    app: AppHandle,
    window: WebviewWindow,
    locked: Locked<'_>,
) -> Result<(), AppError> {
    only(&window, &locked, Place::Hub)?;
    let locked = Arc::clone(locked.inner());
    worker(move || {
        let code = locked.set_up_code()?;
        copy(&app, &code, || locked.set_up_code().map(drop))
    })
    .await
}

/// Where the file with the code may not lie is the core's rule; `heading` is its first line.
#[tauri::command]
pub async fn locked_save_code(
    app: AppHandle,
    window: WebviewWindow,
    locked: Locked<'_>,
    heading: String,
) -> Result<CodeFile, AppError> {
    use tauri_plugin_dialog::DialogExt as _;
    only(&window, &locked, Place::Hub)?;
    let locked = Arc::clone(locked.inner());
    worker(move || {
        locked.set_up_code()?;
        let chosen = app
            .dialog()
            .file()
            .set_parent(&window)
            .set_file_name(CODE_FILE_NAME)
            .add_filter(CODE_FILE_FILTER, &[CODE_FILE_EXTENSION])
            .blocking_save_file();
        let Some(chosen) = chosen else {
            return Ok(CodeFile::Cancelled);
        };
        let path = chosen
            .into_path()
            .map_err(|_| hangar_note_core::export::ExportError::NotAPath)?;
        Ok(locked.save_code_file(&path, &heading)?)
    })
    .await
}

/// The two groups typed back.
#[tauri::command]
pub async fn locked_finish_set_up(
    window: WebviewWindow,
    locked: Locked<'_>,
    first: String,
    second: String,
) -> Result<Unlocked, AppError> {
    let (first, second) = (Zeroizing::new(first), Zeroizing::new(second));
    hub(&window, &locked, move |notes| {
        notes.finish_set_up([first.as_str(), second.as_str()])
    })
    .await
}

/// Hello asks once. The answer says whether the hardware vouches for the key; without that, warn
/// before `locked_add_device`.
#[tauri::command]
pub async fn locked_prepare_device(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
) -> Result<DeviceOffer, AppError> {
    hub(&window, &locked, move |notes| notes.prepare_device(session)).await
}

#[tauri::command]
pub async fn locked_add_device(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    accept_unconfirmed: bool,
) -> Result<(), AppError> {
    hub(&window, &locked, move |notes| {
        notes.add_device(session, accept_unconfirmed)
    })
    .await
}

#[tauri::command]
pub async fn locked_cancel_device(
    window: WebviewWindow,
    locked: Locked<'_>,
) -> Result<(), AppError> {
    hub(&window, &locked, |notes| notes.cancel_device()).await
}

#[tauri::command]
pub async fn locked_remove_device(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
) -> Result<(), AppError> {
    hub(&window, &locked, move |notes| notes.remove_device(session)).await
}

// ----- Notes, in the notes area ---------------------------------------------------------------------

#[tauri::command]
pub async fn locked_list(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
) -> Result<ListView, AppError> {
    content(window, &locked, Place::Hub, session, move |notes, _| {
        notes.list(session)
    })
    .await
}

/// The ids of the notes that match.
#[tauri::command]
pub async fn locked_search(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    query: String,
) -> Result<Vec<String>, AppError> {
    let query = Zeroizing::new(query);
    hub(&window, &locked, move |notes| notes.search(session, &query)).await
}

/// Opens a note in the notes area; the one it showed is saved and closed.
#[tauri::command]
pub async fn locked_open(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    id: String,
) -> Result<NoteView, AppError> {
    content(window, &locked, Place::Hub, session, move |notes, label| {
        notes.open(session, label, &id)
    })
    .await
}

#[tauri::command]
pub async fn locked_create(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    title: String,
    text: String,
    color: NoteColor,
) -> Result<String, AppError> {
    let (title, text) = (Zeroizing::new(title), Zeroizing::new(text));
    hub(&window, &locked, move |notes| {
        notes.create(session, &title, &text, color)
    })
    .await
}

#[tauri::command]
pub async fn locked_rename(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    id: String,
    title: String,
) -> Result<(), AppError> {
    let title = Zeroizing::new(title);
    hub(&window, &locked, move |notes| {
        notes.rename(session, &id, &title)
    })
    .await
}

#[tauri::command]
pub async fn locked_set_color(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    id: String,
    color: NoteColor,
) -> Result<(), AppError> {
    hub(&window, &locked, move |notes| {
        notes.set_color(session, &id, color)
    })
    .await
}

/// The person takes a note as it is: changed elsewhere, older than known, or deleted.
#[tauri::command]
pub async fn locked_accept(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    id: String,
    version: String,
) -> Result<(), AppError> {
    hub(&window, &locked, move |notes| {
        notes.accept(session, &id, &version)
    })
    .await
}

#[tauri::command]
pub async fn locked_delete(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    id: String,
) -> Result<(), AppError> {
    hub(&window, &locked, move |notes| notes.delete(session, &id)).await
}

/// Takes a new note away for good while nobody wrote in it, here or on another computer. `false`: it
/// stays as it is.
#[tauri::command]
pub async fn locked_discard_blank(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    id: String,
) -> Result<bool, AppError> {
    hub(&window, &locked, move |notes| {
        notes.discard_blank(session, &id)
    })
    .await
}

#[tauri::command]
pub async fn locked_trash(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
) -> Result<Vec<TrashView>, AppError> {
    content(window, &locked, Place::Hub, session, move |notes, _| {
        notes.trash(session)
    })
    .await
}

#[tauri::command]
pub async fn locked_restore(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    id: String,
) -> Result<String, AppError> {
    hub(&window, &locked, move |notes| notes.restore(session, &id)).await
}

#[tauri::command]
pub async fn locked_purge(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    id: String,
) -> Result<(), AppError> {
    hub(&window, &locked, move |notes| notes.purge(session, &id)).await
}

#[tauri::command]
pub async fn locked_versions(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    id: String,
) -> Result<VersionsView, AppError> {
    content(window, &locked, Place::Hub, session, move |notes, _| {
        notes.versions(session, &id)
    })
    .await
}

#[tauri::command]
pub async fn locked_read_version(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    id: String,
    version: String,
) -> Result<VersionText, AppError> {
    content(window, &locked, Place::Hub, session, move |notes, _| {
        notes.read_version(session, &id, &version)
    })
    .await
}

#[tauri::command]
pub async fn locked_restore_version(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    id: String,
    version: String,
) -> Result<SaveView, AppError> {
    hub(&window, &locked, move |notes| {
        notes.restore_version(session, &id, &version)
    })
    .await
}

// ----- Texts, in both kinds of windows -----------------------------------------------------------------

/// What the window holds now, at least twice a second while somebody types. `opening` names the
/// answer whose text the window shows, here and in the calls below.
#[tauri::command]
pub async fn locked_draft(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    opening: u64,
    text: String,
) -> Result<(), AppError> {
    let text = Zeroizing::new(text);
    view(&window, &locked, move |notes, label| {
        notes.draft(session, label, opening, &text)
    })
    .await
}

#[tauri::command]
pub async fn locked_save(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    opening: u64,
    text: Option<String>,
) -> Result<SaveView, AppError> {
    let text = text.map(Zeroizing::new);
    view(&window, &locked, move |notes, label| {
        notes.save(
            session,
            label,
            opening,
            text.as_ref().map(|text| text.as_str()),
        )
    })
    .await
}

/// The notes area closes its note.
#[tauri::command]
pub async fn locked_close(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    opening: u64,
    text: Option<String>,
) -> Result<(), AppError> {
    let text = text.map(Zeroizing::new);
    hub(&window, &locked, move |notes| {
        notes.close(
            session,
            HUB_LABEL,
            opening,
            text.as_ref().map(|text| text.as_str()),
        )
    })
    .await
}

/// The one way a text of a locked note gets onto the clipboard: out of its history, and gone after a
/// minute or with the next lock.
#[tauri::command]
pub async fn locked_copy(
    app: AppHandle,
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    text: String,
) -> Result<(), AppError> {
    let text = Zeroizing::new(text);
    either(&window, &locked)?;
    short_enough(&text)?;
    let locked = Arc::clone(locked.inner());
    worker(move || {
        locked.input(session)?;
        copy(&app, &text, || still_open(&locked, session))
    })
    .await
}

/// Copies, and takes it back if `open` says no afterwards: a lock right in between has cleared the
/// clipboard before the text was there.
fn copy(
    app: &AppHandle,
    text: &str,
    open: impl Fn() -> Result<(), SessionError>,
) -> Result<(), AppError> {
    let clipboard = app.state::<SecretClipboard>();
    clipboard
        .copy(text)
        .map_err(|error| AppError::Clipboard(error.to_string()))?;
    open().map_err(|late| {
        clipboard.clear();
        late.into()
    })
}

// ----- On the desktop ------------------------------------------------------------------------------------

/// The note gets its window on the desktop, or the one it has comes to the front.
#[tauri::command]
pub async fn locked_to_desktop(
    app: AppHandle,
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    id: String,
) -> Result<(), AppError> {
    only(&window, &locked, Place::Hub)?;
    let locked = Arc::clone(locked.inner());
    worker(move || {
        let sticky = locked.to_desktop(session, &id)?;
        let opened = open_window(&app, &sticky, true);
        if opened.is_err() && app.get_webview_window(&sticky.label).is_none() {
            locked.close_sticky(None, &sticky.label, None, None)?;
        }
        opened
    })
    .await
}

/// What the calling sticky window may know: whether the notes are open, and with which session.
#[tauri::command]
pub async fn locked_sticky_status(
    window: WebviewWindow,
    locked: Locked<'_>,
) -> Result<StickyStatus, AppError> {
    only(&window, &locked, Place::Sticky)?;
    view(&window, &locked, |notes, label| notes.sticky_status(label)).await
}

/// "Unlock" on the cover, with Windows Hello. The code is typed in the notes area only.
#[tauri::command]
pub async fn locked_sticky_unlock(
    window: WebviewWindow,
    locked: Locked<'_>,
) -> Result<StickyStatus, AppError> {
    only(&window, &locked, Place::Sticky)?;
    view(&window, &locked, |notes, label| {
        notes.unlock_sticky(label)?;
        notes.sticky_status(label)
    })
    .await
}

/// The window's own note; it names none.
#[tauri::command]
pub async fn locked_sticky_open(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
) -> Result<NoteView, AppError> {
    content(
        window,
        &locked,
        Place::Sticky,
        session,
        move |notes, label| notes.open_sticky(session, label),
    )
    .await
}

/// The window saves, leaves the desktop and closes. Locked, it has nothing to save.
#[tauri::command]
pub async fn locked_sticky_close(
    app: AppHandle,
    window: WebviewWindow,
    locked: Locked<'_>,
    session: Option<u64>,
    opening: Option<u64>,
    text: Option<String>,
) -> Result<(), AppError> {
    let text = text.map(Zeroizing::new);
    only(&window, &locked, Place::Sticky)?;
    let locked = Arc::clone(locked.inner());
    worker(move || {
        write_places(&app);
        let text = text.as_ref().map(|text| text.as_str());
        locked.close_sticky(session, window.label(), opening, text)?;
        Ok(window.destroy()?)
    })
    .await
}

// ----- "Lock note" and "Remove lock" -------------------------------------------------------------------------

/// Locks a private note away. Whoever may still hold a text of it saves first; one that cannot, or
/// does not answer, stops it before anything has moved.
#[tauri::command]
pub async fn locked_lock_note(
    app: AppHandle,
    window: WebviewWindow,
    locked: Locked<'_>,
    service: State<'_, Arc<NotesService>>,
    session: u64,
    folder: NoteFolder,
    id: String,
) -> Result<MoveView, AppError> {
    only(&window, &locked, Place::Hub)?;
    let (locked, service) = (Arc::clone(locked.inner()), Arc::clone(service.inner()));
    worker(move || {
        locked.input(session)?;
        let key = NotesService::key(&folder, &id)?;
        let replies = app.state::<Replies>();
        let label = windows::sticky_label(&key);
        for editor in [label.as_str(), HUB_LABEL] {
            if !is_saved(&windows::ask_to_save(&app, &replies, editor)) {
                return Err(AppError::NotSaved);
            }
        }
        if service.meta().get(&key.scope, &key.id).open {
            let saver = app.state::<BoundsSaver>();
            windows::return_sticky(&app, &service, &saver, &replies, &key)?;
        }
        end_side_runs(&app, HUB_LABEL);
        Ok(locked.lock_note(session, &folder, &key.id)?)
    })
    .await
}

/// Nothing typed is left in that window alone.
fn is_saved(asked: &Asked) -> bool {
    matches!(
        asked,
        Asked::NoWindow | Asked::Answered(NoteReply::Saved | NoteReply::Deleted)
    )
}

#[tauri::command]
pub async fn locked_remove_lock(
    window: WebviewWindow,
    locked: Locked<'_>,
    session: u64,
    id: String,
) -> Result<MoveView, AppError> {
    hub(&window, &locked, move |notes| {
        notes.remove_lock(session, &id)
    })
    .await
}

#[tauri::command]
pub async fn locked_resume_moves(
    window: WebviewWindow,
    locked: Locked<'_>,
) -> Result<MovesView, AppError> {
    hub(&window, &locked, |notes| Ok(notes.resume_moves())).await
}

/// Hidden plaintext without a record comes back into its scope's list under `title`.
#[tauri::command]
pub async fn locked_bring_back(
    app: AppHandle,
    window: WebviewWindow,
    locked: Locked<'_>,
    scope: String,
    title: String,
) -> Result<Vec<NoteKey>, AppError> {
    let back = hub(&window, &locked, move |notes| {
        notes.bring_back(&scope, &title)
    })
    .await?;
    windows::notify_hub(&app);
    Ok(back)
}

#[tauri::command]
pub async fn locked_discard_damaged(
    window: WebviewWindow,
    locked: Locked<'_>,
) -> Result<usize, AppError> {
    hub(&window, &locked, |notes| notes.discard_damaged()).await
}

/// Gives a move up, after a question.
#[tauri::command]
pub async fn locked_discard(
    window: WebviewWindow,
    locked: Locked<'_>,
    journal: String,
) -> Result<Remains, AppError> {
    hub(&window, &locked, move |notes| notes.discard(&journal)).await
}

/// A plain note that came back stays the note it is.
#[tauri::command]
pub async fn locked_accept_plain(
    window: WebviewWindow,
    locked: Locked<'_>,
    scope: String,
    id: String,
) -> Result<(), AppError> {
    hub(&window, &locked, move |notes| {
        notes.accept_plain(&NoteKey { scope, id })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_notes_area_and_a_locked_note_on_the_desktop_get_in() {
        let mine = |label: &str| label == "locked-note-1";
        assert_eq!(place_of(HUB_LABEL, mine), Some(Place::Hub));
        assert_eq!(place_of("locked-note-1", mine), Some(Place::Sticky));
        for other in [
            // Never given out, or closed.
            "locked-note-2",
            "search",
            "note-general-1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5",
            "shared-note-1",
            "",
        ] {
            assert_eq!(
                place_of(other, |_| other == "locked-note-1"),
                None,
                "{other}"
            );
        }
        // Whoever is asked about it: another window's label is no locked note's.
        assert_eq!(place_of("search", |_| true), None);
    }

    #[test]
    fn a_note_locks_only_when_every_editor_has_saved() {
        assert!(is_saved(&Asked::NoWindow));
        assert!(is_saved(&Asked::Answered(NoteReply::Saved)));
        assert!(!is_saved(&Asked::Answered(NoteReply::NotSaved)));
        assert!(!is_saved(&Asked::NoAnswer));
    }

    #[test]
    fn a_text_longer_than_a_note_is_not_copied() {
        assert!(short_enough("marker").is_ok());
        assert!(short_enough(&"a".repeat(MAX_NOTE_BYTES + 1)).is_err());
    }
}
