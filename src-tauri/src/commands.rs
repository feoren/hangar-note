//! Tauri commands: thin wrappers that check the calling window and hand over to the notes service
//! (`service.rs`), the settings and the windows. Every command is async, so none runs on the main
//! thread: building a window there deadlocks on Windows, and the editors' answers to a save
//! request arrive through it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use serde::Serialize;
use tauri::{AppHandle, Emitter as _, Manager as _, State, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt as _;

use crate::autostart;
use crate::image_gate::{ImageGate, ThumbGate};
use crate::image_text;
use crate::project_sticky::{self, HiddenSticky, ProjectStickies};
use crate::reminders;
use crate::screen_clip;
use crate::settings_view::{self, WindowSettings};
use crate::shortcut::{self, ShortcutStatus};
use crate::sticky_tabs;
use crate::tray::{self, TrayLabels};
use crate::updates;
use crate::windows::{
    self, checked_key, notify_hub, AppError, BoundsSaver, TextSizeSaver, HUB_LABEL, SEARCH_LABEL,
};
use hangar_note_core::access::{Access, AccessGate, RootKind};
use hangar_note_core::capture;
use hangar_note_core::categories::{Category, DeletedCategory};
use hangar_note_core::drive::{DriveSync, DriveSyncView};
use hangar_note_core::export::{self, ExportError};
use hangar_note_core::family::{self, FamilyApp, FamilyAppView, FamilyGate};
use hangar_note_core::history::HistorySummary;
use hangar_note_core::hotkey::{
    ClipboardNoteShortcut, GlobalAction, InboxShortcut, NewNoteShortcut, QuickSearchShortcut,
    ScreenClipShortcut, ShortcutState,
};
use hangar_note_core::images::{self, ImageData};
use hangar_note_core::meta::{NoteColor, NoteLook};
use hangar_note_core::notes::{FolderInfo, NoteFolder, GENERAL_KEY};
use hangar_note_core::notices;
#[cfg(windows)]
use hangar_note_core::program;
use hangar_note_core::program::{OpenProgram, ProgramName};
use hangar_note_core::quick_search::QuickHit;
use hangar_note_core::replies::{NoteReply, Replies};
use hangar_note_core::requests::{HubRequest, LinkGate, Requests};
use hangar_note_core::saved_searches::SavedSearch;
use hangar_note_core::service::{
    BranchCreated, BranchLookup, CardChange, Editor, HitRow, LinkTarget, LinkedNote, NoteRow,
    NoteVersions, NotesService, OpenTasks, OpenedNote, ProjectBranch, Renamed, TaskNotes,
    TaskWritten, TodayCreated, TodayNote, TrashRow,
};
use hangar_note_core::service::{BulkChange, NoteTarget, MAX_BULK_NOTES};
use hangar_note_core::settings::{
    Accent, Appearance, CardMode, ListSort, Look, Settings, SettingsStore, Theme,
};
use hangar_note_core::templates::{DeletedTemplateRef, TemplateView};
use hangar_note_core::to_hangar::{HangarLink, SendView, SessionsView, WaitingNote};
use hangar_note_core::update::UpdateView;

type Service<'a> = State<'a, Arc<NotesService>>;

/// The settings plus "Start with the system", which is the OS state, not a stored value, and
/// whether the key combinations for the whole system are registered (ADR 0012, ADR 0017).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    #[serde(flatten)]
    pub settings: Settings,
    pub autostart: bool,
    /// Because of an entry for all users, which only an administrator can remove.
    pub autostart_all_users: bool,
    /// Whether this system shows reminders (ADR 0046).
    pub reminders_supported: bool,
    pub new_note_shortcut_state: ShortcutState,
    pub quick_search_shortcut_state: ShortcutState,
    pub clipboard_note_shortcut_state: ShortcutState,
    pub screen_clip_shortcut_state: ShortcutState,
    pub inbox_shortcut_state: ShortcutState,
}

/// The stored key combination of a part of the screen and whether it is registered.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenClipShortcutView {
    pub screen_clip_shortcut: ScreenClipShortcut,
    pub screen_clip_shortcut_state: ShortcutState,
}

/// The stored key combination of the quick search and whether it is registered.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickSearchShortcutView {
    pub quick_search_shortcut: QuickSearchShortcut,
    pub quick_search_shortcut_state: ShortcutState,
}

/// The stored key combination of a note from the clipboard and whether it is registered.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardNoteShortcutView {
    pub clipboard_note_shortcut: ClipboardNoteShortcut,
    pub clipboard_note_shortcut_state: ShortcutState,
}

/// What [`set_inbox_shortcut`] answers.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxShortcutView {
    pub inbox_shortcut: InboxShortcut,
    pub inbox_shortcut_state: ShortcutState,
}

/// What the quick search window needs to look right (ADR 0017): language, theme and look, and
/// nothing else of the settings (no paths, no names of colors).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchLookView {
    pub language: Option<String>,
    pub theme: Theme,
    pub light_appearance: Appearance,
    pub dark_appearance: Appearance,
    pub accent: Accent,
    pub look: Look,
}

/// The stored key combination for a new note and whether it is registered.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutView {
    pub new_note_shortcut: NewNoteShortcut,
    pub new_note_shortcut_state: ShortcutState,
}

/// What every window needs to know about the notes folder.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusView {
    pub access: Access,
    pub root_kind: RootKind,
    /// The folder "This project" stands for, `null` without one.
    pub project: Option<PathBuf>,
    /// The scope key of that folder (`notes::folder_key`), `null` without one: the `folderKey`
    /// the shared notes commands take for "This project" (ADR 0021), also when the project has
    /// no private notes yet and so no entry in `list_note_folders`.
    pub project_key: Option<String>,
}

/// The scope key of "This project", computed here so the window never has to.
fn project_key(project: Option<&std::path::Path>) -> Option<String> {
    hangar_note_core::notes::folder_key(&NoteFolder::at(project?)).ok()
}

/// The project folder and its key for the notes area alone: a sticky note only asks whether it
/// may write.
fn status_view(
    label: &str,
    access: Access,
    root_kind: RootKind,
    project: Option<PathBuf>,
) -> StatusView {
    let project = project.filter(|_| label == HUB_LABEL);
    StatusView {
        access,
        root_kind,
        project_key: project_key(project.as_deref()),
        project,
    }
}

pub(crate) fn hub_only(window: &WebviewWindow) -> Result<(), AppError> {
    if window.label() == HUB_LABEL {
        Ok(())
    } else {
        Err(AppError::NotAllowed)
    }
}

/// The commands of the quick search answer its window only (its capability grants nothing else).
fn search_only(window: &WebviewWindow) -> Result<(), AppError> {
    if window.label() == SEARCH_LABEL {
        Ok(())
    } else {
        Err(AppError::NotAllowed)
    }
}

/// The quick search's look: the theme, the look and the language of the settings.
#[tauri::command]
pub async fn search_settings(
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
) -> Result<SearchLookView, AppError> {
    search_only(&window)?;
    let Settings {
        language,
        theme,
        light_appearance,
        dark_appearance,
        accent,
        look,
        ..
    } = settings.get();
    Ok(SearchLookView {
        language,
        theme,
        light_appearance,
        dark_appearance,
        accent,
        look,
    })
}

/// The hits of `query` in every scope and in the shared notes opened in this run, or the notes
/// changed last for an empty one (ADR 0017), narrowed by its filter words in the language the
/// window shows (ADR 0025). Read on a blocking thread, as a search reads many files.
#[tauri::command]
pub async fn quick_search(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    settings: State<'_, SettingsStore>,
    query: String,
) -> Result<Vec<QuickHit>, AppError> {
    search_only(&window)?;
    let worker = Arc::clone(service.inner());
    let color_names = settings.get().all_color_names();
    let language =
        crate::tray::settings_language(&app).unwrap_or(hangar_note_core::i18n::Language::En);
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let words = hangar_note_core::quick_search::SearchWords {
            language,
            color_names: &color_names,
        };
        hangar_note_core::quick_search::quick_search(&worker, &query, words, |text| {
            crate::shared::search_hits(&app, text, hangar_note_core::quick_search::QUICK_HITS)
        })
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))??)
}

/// Opens the note a row names and closes the search; once per search window. `shared`: a shared
/// project note, which opens on its page in the notes area.
#[tauri::command]
pub async fn open_search_hit(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder_key: String,
    id: String,
    shared: bool,
) -> Result<(), AppError> {
    search_only(&window)?;
    if shared {
        windows::open_shared_search_hit(&app, &folder_key, &id)
    } else {
        windows::open_search_hit(&app, &service, &folder_key, &id)
    }
}

/// Escape in the search: its window goes.
#[tauri::command]
pub async fn close_search(app: AppHandle, window: WebviewWindow) -> Result<(), AppError> {
    search_only(&window)?;
    windows::close_quick_search(&app);
    Ok(())
}

#[tauri::command]
pub async fn get_status(
    window: WebviewWindow,
    access: State<'_, AccessGate>,
    requests: State<'_, Requests>,
) -> Result<StatusView, AppError> {
    Ok(status_view(
        window.label(),
        // The other writer may have ended since the last look.
        access.refresh(),
        access.root().kind,
        requests.project(),
    ))
}

#[tauri::command]
pub async fn take_hub_requests(
    window: WebviewWindow,
    requests: State<'_, Requests>,
) -> Result<Vec<HubRequest>, AppError> {
    hub_only(&window)?;
    Ok(requests.take())
}

/// The notes area leaves its level, project, filters and open note while the app runs, so after
/// it closed for real (hidden for five minutes) it opens as it was. Kept in memory only.
#[tauri::command]
pub async fn remember_hub(
    window: WebviewWindow,
    requests: State<'_, Requests>,
    memory: String,
) -> Result<(), AppError> {
    hub_only(&window)?;
    let size = memory.len();
    requests.remember(memory).map_err(|_| {
        AppError::from(hangar_note_core::notes::NotesError::TooLarge {
            size,
            max: hangar_note_core::requests::MAX_MEMORY_BYTES,
        })
    })
}

/// What the notes area left with `remember_hub`, `null` before it left anything.
#[tauri::command]
pub async fn hub_memory(
    window: WebviewWindow,
    requests: State<'_, Requests>,
) -> Result<Option<String>, AppError> {
    hub_only(&window)?;
    Ok(requests.memory())
}

#[tauri::command]
pub async fn list_note_folders(
    window: WebviewWindow,
    service: Service<'_>,
) -> Result<Vec<FolderInfo>, AppError> {
    hub_only(&window)?;
    Ok(service.list_folders()?)
}

#[tauri::command]
pub async fn list_notes(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
) -> Result<Vec<NoteRow>, AppError> {
    hub_only(&window)?;
    Ok(service.list_notes(&folder)?)
}

#[tauri::command]
pub async fn search_notes(
    window: WebviewWindow,
    service: Service<'_>,
    query: String,
    has_tasks: Option<bool>,
) -> Result<Vec<HitRow>, AppError> {
    hub_only(&window)?;
    // The search reads files (and `has:tasks` every note's text): on a blocking thread, as the
    // task scan runs.
    let worker = Arc::clone(service.inner());
    let has_tasks = has_tasks.unwrap_or(false);
    Ok(
        tauri::async_runtime::spawn_blocking(move || worker.search_with(&query, has_tasks))
            .await
            .map_err(|error| AppError::Task(error.to_string()))??,
    )
}

#[tauri::command]
pub async fn read_note(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
) -> Result<OpenedNote, AppError> {
    checked_key(window.label(), &folder, &id)?;
    let note = service.open_note(&folder, &id)?;
    service.note_opened(&folder, &id, &hangar_note_core::capture::local_now().date());
    Ok(note)
}

/// The note of the calling sticky window.
#[tauri::command]
pub async fn get_sticky(
    window: WebviewWindow,
    service: Service<'_>,
) -> Result<OpenedNote, AppError> {
    let note = windows::sticky_note(&service, window.label())?;
    let folder = NoteFolder {
        path: note.path.clone(),
    };
    // Also at the start and after outside changes, so no snooze counts as seen here (ADR 0074).
    service.note_opened(
        &folder,
        &note.id,
        &hangar_note_core::capture::local_now().date(),
    );
    Ok(note)
}

/// Saves a note; returns the file's new version. `expected`: the version the editor read (or last
/// wrote); if the file has another one, nothing is written and the answer is `changed` (B8).
/// One editor per note (B2): the notes area gets `on-desktop` for a note on the desktop, a sticky
/// note `not-open` for its note once it left the desktop.
#[tauri::command]
pub async fn write_note(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
    text: String,
    expected: Option<String>,
) -> Result<String, AppError> {
    checked_key(window.label(), &folder, &id)?;
    let editor = if window.label() == HUB_LABEL {
        Editor::Hub
    } else {
        Editor::Sticky
    };
    let version = service.write(editor, &folder, &id, &text, expected.as_deref())?;
    if editor == Editor::Sticky {
        notify_hub(&app);
    }
    Ok(version)
}

/// A sticky note saves its own text; the note is the one its window shows. Like `write_note`:
/// `expected`, the new version back, `not-open` once the note left the desktop.
#[tauri::command]
pub async fn write_sticky(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    text: String,
    expected: Option<String>,
) -> Result<String, AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    let folder = windows::folder_of(&service, &key)?;
    let version = service.write(Editor::Sticky, &folder, &key.id, &text, expected.as_deref())?;
    notify_hub(&app);
    Ok(version)
}

/// Stores an image pasted into a note of `folder` (ADR 0038): `data` is its file in base64, the
/// answer the address the note links it with. On a blocking thread, as it may be 10 MiB.
#[tauri::command]
pub async fn add_note_image(
    window: WebviewWindow,
    service: Service<'_>,
    gate: State<'_, ImageGate>,
    folder: NoteFolder,
    data: String,
) -> Result<String, AppError> {
    hub_only(&window)?;
    let address = add_image(&gate, service.inner(), folder, data).await?;
    image_text::images_changed(window.app_handle());
    Ok(address)
}

/// The image a note of `folder` links as `path`, exactly as `add_note_image` answered it.
#[tauri::command]
pub async fn read_note_image(
    window: WebviewWindow,
    service: Service<'_>,
    gate: State<'_, ImageGate>,
    folder: NoteFolder,
    path: String,
) -> Result<ImageData, AppError> {
    hub_only(&window)?;
    read_image(&gate, service.inner(), folder, path).await
}

/// The small picture of a private note's image in the list (ADR 0080); `path` is the address its row
/// named, checked like every image address.
#[tauri::command]
pub async fn read_note_thumbnail(
    window: WebviewWindow,
    service: Service<'_>,
    gate: State<'_, ThumbGate>,
    folder: NoteFolder,
    id: String,
    path: String,
) -> Result<Option<ImageData>, AppError> {
    hub_only(&window)?;
    let service = Arc::clone(service.inner());
    Ok(gate
        .0
        .run(move || service.thumbnail(&folder, &id, &path))
        .await??)
}

/// `add_note_image` for a sticky note; the scope is the one of its window.
#[tauri::command]
pub async fn add_sticky_image(
    window: WebviewWindow,
    service: Service<'_>,
    gate: State<'_, ImageGate>,
    data: String,
) -> Result<String, AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    let folder = windows::folder_of(&service, &key)?;
    let address = add_image(&gate, service.inner(), folder, data).await?;
    image_text::images_changed(window.app_handle());
    Ok(address)
}

/// `read_note_image` for a sticky note; the scope is the one of its window.
#[tauri::command]
pub async fn read_sticky_image(
    window: WebviewWindow,
    service: Service<'_>,
    gate: State<'_, ImageGate>,
    path: String,
) -> Result<ImageData, AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    let folder = windows::folder_of(&service, &key)?;
    read_image(&gate, service.inner(), folder, path).await
}

async fn add_image(
    gate: &ImageGate,
    service: &Arc<NotesService>,
    folder: NoteFolder,
    data: String,
) -> Result<String, AppError> {
    let service = Arc::clone(service);
    Ok(gate
        .run(move || images::add(service.store(), &folder, &data))
        .await??)
}

async fn read_image(
    gate: &ImageGate,
    service: &Arc<NotesService>,
    folder: NoteFolder,
    path: String,
) -> Result<ImageData, AppError> {
    let service = Arc::clone(service);
    Ok(gate
        .run(move || images::read(service.store(), &folder, &path))
        .await??)
}

/// A new, empty note in `folder` titled "`base` N", for the notes area's quick note.
#[tauri::command]
pub async fn create_note(
    window: WebviewWindow,
    service: Service<'_>,
    settings: State<'_, SettingsStore>,
    folder: NoteFolder,
    base: String,
) -> Result<OpenedNote, AppError> {
    hub_only(&window)?;
    Ok(service.create_untitled(&folder, &base, settings.get().new_note_color)?)
}

/// "New note" in a sticky note: a new sticky note in the same scope, next to it.
#[tauri::command]
pub async fn new_sticky(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    base: String,
) -> Result<OpenedNote, AppError> {
    let from = windows::sticky_of(window.label()).map(|_| window.label().to_owned());
    tab_action(app, service, window.label(), move |app, service| {
        let settings = app.state::<SettingsStore>();
        windows::create_sticky(app, service, &settings, from.as_deref(), &base)
    })
    .await
}

/// `byPerson`: the person chose the title (F2), else it follows the first line. A title the
/// person chose in the notes area takes the links to the note along (ADR 0016,
/// `windows::relinks`); the answer counts the notes whose links were rewritten and those left as
/// they were. A sticky note's rename never rewrites other notes. Run on a blocking thread, since
/// following the links reads the notes as a search does.
#[tauri::command]
pub async fn rename_note(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
    title: String,
    by_person: bool,
) -> Result<Renamed, AppError> {
    let key = checked_key(window.label(), &folder, &id)?;
    let worker = Arc::clone(service.inner());
    let relink = windows::relinks(window.label(), by_person);
    let renamed = tauri::async_runtime::spawn_blocking(move || {
        if relink {
            worker.rename_relinking(&folder, &id, &title)
        } else {
            worker
                .rename(&folder, &id, &title, by_person)
                .map(|()| Renamed::default())
        }
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))??;
    // The sticky window's title follows, also when the title follows the first line.
    windows::retitle_sticky(&app, &service, &key);
    notify_hub(&app);
    Ok(renamed)
}

#[tauri::command]
pub async fn delete_note(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
    only_empty: bool,
) -> Result<bool, AppError> {
    let key = checked_key(window.label(), &folder, &id)?;
    let label = window.label().to_owned();
    let service = Arc::clone(service.inner());
    waiting_for_views(move || {
        let (saver, replies) = (app.state::<BoundsSaver>(), app.state::<Replies>());
        if only_empty {
            return windows::remove_empty_note(&app, &service, &saver, &replies, &label, &key);
        }
        windows::delete_note(&app, &service, &saver, &replies, &label, &folder, &id)?;
        Ok(true)
    })
    .await
}

/// Runs what waits for a view to save, up to 75 s for one that is dictating, off the async
/// runtime's threads.
async fn waiting_for_views<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| AppError::Task(error.to_string()))?
}

/// An editor's answer to `note-delete-requested` or `note-flush-requested`: whether everything
/// typed is on disk.
#[tauri::command]
pub async fn note_flushed(
    window: WebviewWindow,
    replies: State<'_, Replies>,
    saved: bool,
) -> Result<(), AppError> {
    let label = window.label();
    if label != HUB_LABEL && !windows::is_sticky(label) {
        return Err(AppError::NotAllowed);
    }
    let reply = if saved {
        NoteReply::Saved
    } else {
        NoteReply::NotSaved
    };
    replies.answer(label, reply);
    Ok(())
}

#[tauri::command]
pub async fn list_trash(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
) -> Result<Vec<TrashRow>, AppError> {
    hub_only(&window)?;
    Ok(service.list_trash(&folder)?)
}

#[tauri::command]
pub async fn restore_note(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
) -> Result<String, AppError> {
    hub_only(&window)?;
    Ok(service.restore(&folder, &id)?)
}

#[tauri::command]
pub async fn set_note_color(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
    color: NoteColor,
) -> Result<NoteColor, AppError> {
    let key = checked_key(window.label(), &folder, &id)?;
    let look = service.set_color(&folder, &id, color)?;
    windows::notify_sticky(&app, &key, &look);
    notify_hub(&app);
    Ok(look.color)
}

/// Where the cards of several notes lie in the paper look (ADR 0039), all in one write of
/// `meta.json`; `null` forgets a place. On a blocking thread: the scopes named are read and the
/// write may wait for the other app's.
#[tauri::command]
pub async fn set_note_cards(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    cards: Vec<CardChange>,
) -> Result<(), AppError> {
    hub_only(&window)?;
    let worker = Arc::clone(service.inner());
    tauri::async_runtime::spawn_blocking(move || worker.set_cards(&cards))
        .await
        .map_err(|error| AppError::Task(error.to_string()))??;
    notify_hub(&app);
    Ok(())
}

#[tauri::command]
pub async fn set_note_on_top(
    window: WebviewWindow,
    service: Service<'_>,
    on_top: bool,
) -> Result<bool, AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    let look = service
        .meta()
        .update(&key.scope, &key.id, |look| look.on_top = on_top)?;
    // A note pinned to a program stays above while it is there (ADR 0052).
    let pinned = project_sticky::is_pinned(window.app_handle(), window.label());
    window.set_always_on_top(look.on_top || pinned)?;
    Ok(look.on_top)
}

/// "See-through when not in use" of the calling sticky note (ADR 0018), stored with its place in
/// `meta.json`. The fading itself is the note's own (`src/stickyFade.ts`); the window is built
/// transparent for it. Returns the stored value.
#[tauri::command]
pub async fn set_note_see_through(
    window: WebviewWindow,
    service: Service<'_>,
    see_through: bool,
) -> Result<bool, AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    let look = service
        .meta()
        .update(&key.scope, &key.id, |look| look.see_through = see_through)?;
    Ok(look.see_through)
}

/// Rolls the calling sticky note up to its title bar or out again (ADR 0034). The state, with the
/// note's full height, is stored in `meta.json`; the answer says how the window stands and
/// whether the state is stored, so the note can tell a failed write. The window is the note's
/// own, as in `set_note_on_top`.
#[tauri::command]
pub async fn set_note_rolled_up(
    window: WebviewWindow,
    service: Service<'_>,
    rolled_up: bool,
) -> Result<windows::RollAnswer, AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    windows::roll_sticky(&window, &service, &key, rolled_up)
}

/// Whether the calling sticky note's window is rolled up now (ADR 0034). Asked by the window
/// itself when it starts, so the answer does not depend on reading the note: a note that fails to
/// load can still be rolled out. The window's own state, never a stored value.
#[tauri::command]
pub async fn note_rolled_up(window: WebviewWindow) -> Result<bool, AppError> {
    windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    Ok(windows::is_rolled(window.app_handle(), window.label()))
}

/// "Only while its project is active" of the calling sticky note (ADR 0028), stored with its
/// place in `meta.json`; a private note has no project and is refused. Switched on, the note
/// follows Hangar's active project from the next change on; switched off, it shows. The folder's
/// git files are read for it, so off the async runtime. Returns the stored value.
#[tauri::command]
pub async fn set_note_project_only(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    project_only: bool,
) -> Result<bool, AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    if key.scope == GENERAL_KEY {
        return Err(AppError::NotAllowed);
    }
    let worker = Arc::clone(service.inner());
    let label = window.label().to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let look = worker.meta().update(&key.scope, &key.id, |look| {
            look.follow_project(project_only);
        })?;
        if look.project_only {
            project_sticky::untrack(&app, &label);
            project_sticky::track(&app, &worker, &key, &look, true);
        } else if look.only_program.is_none() {
            project_sticky::untrack(&app, &label);
        }
        forget_unused_names(&app, &worker);
        Ok(look.project_only)
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?
}

/// The programs with an open window that the calling sticky note can be pinned to (ADR 0052):
/// their names only. `None` where this is not offered.
#[tauri::command]
pub async fn open_programs(
    window: WebviewWindow,
    service: Service<'_>,
    stickies: State<'_, Arc<ProjectStickies>>,
) -> Result<Option<Vec<OpenProgram>>, AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    #[cfg(windows)]
    {
        let service = Arc::clone(service.inner());
        let stickies = Arc::clone(stickies.inner());
        tauri::async_runtime::spawn_blocking(move || {
            let mut open = program::open_programs();
            // The pinned one is named also while it is not running.
            if let Some(file) = service.meta().get(&key.scope, &key.id).only_program {
                if !open.iter().any(|each| each.file == file) {
                    open.push(OpenProgram {
                        file,
                        name: stickies.name_of(file),
                    });
                }
            }
            Some(open)
        })
        .await
        .map_err(|error| AppError::Task(error.to_string()))
    }
    #[cfg(not(windows))]
    {
        let _ = (key, service, stickies);
        Ok(None)
    }
}

/// Pins the calling sticky note to the program file `program`, or shows it always again with
/// `None` (ADR 0052). Pinning ends "only with its project". Returns the stored name.
#[tauri::command]
pub async fn set_note_program(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    program: Option<String>,
) -> Result<Option<ProgramName>, AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    let pinned = match program.as_deref() {
        Some(name) if cfg!(windows) => Some(ProgramName::parse(name).ok_or(AppError::NotAllowed)?),
        Some(_) => return Err(AppError::NotAllowed),
        None => None,
    };
    let worker = Arc::clone(service.inner());
    let label = window.label().to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let look = worker
            .meta()
            .update(&key.scope, &key.id, |look| look.pin_to(pinned))?;
        // The program's own name, for while it is not running.
        #[cfg(windows)]
        if let (Some(file), Some(stickies)) = (pinned, app.try_state::<Arc<ProjectStickies>>()) {
            if let Some(open) = program::open_programs()
                .into_iter()
                .find(|open| open.file == file)
            {
                stickies.remember_name(file, &open.name);
            }
        }
        project_sticky::untrack(&app, &label);
        project_sticky::track(&app, &worker, &key, &look, true);
        forget_unused_names(&app, &worker);
        Ok(look.only_program)
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?
}

/// After a rule changed: a program's name stays only while some note uses it.
fn forget_unused_names(app: &AppHandle, service: &NotesService) {
    if let Some(stickies) = app.try_state::<Arc<ProjectStickies>>() {
        stickies.forget_unused_names(service);
    }
}

/// "Always show" from the notes area: the note of `folder` follows neither a program nor its
/// project any more and shows again.
#[tauri::command]
pub async fn show_note_always(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
) -> Result<(), AppError> {
    hub_only(&window)?;
    let key = NotesService::key(&folder, &id)?;
    let worker = Arc::clone(service.inner());
    tauri::async_runtime::spawn_blocking(move || {
        worker
            .meta()
            .update(&key.scope, &key.id, NoteLook::always_show)?;
        let label = windows::sticky_label(&key);
        project_sticky::untrack(&app, &label);
        // Its window unchecks the rule; without a window nobody hears it.
        let _ = app.emit_to(label.as_str(), windows::RULE_CLEARED_EVENT, ());
        forget_unused_names(&app, &worker);
        Ok(())
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?
}

/// The notes whose sticky note is hidden now because another project is active in Hangar
/// (ADR 0028) or another program is in front (ADR 0052), for the notes area's marks. Changes
/// arrive as `sticky-hidden-changed`.
#[tauri::command]
pub async fn hidden_stickies(
    window: WebviewWindow,
    stickies: State<'_, Arc<ProjectStickies>>,
) -> Result<Vec<HiddenSticky>, AppError> {
    hub_only(&window)?;
    Ok(stickies.hidden())
}

/// "Arrange sticky notes" from the notes area (ADR 0018): every sticky note in columns on the
/// primary monitor, lost ones included.
#[tauri::command]
pub async fn arrange_stickies(app: AppHandle, window: WebviewWindow) -> Result<(), AppError> {
    hub_only(&window)?;
    windows::arrange_stickies(&app);
    Ok(())
}

/// Puts a note on the desktop, or brings its sticky note to the front ("Bring to front").
#[tauri::command]
pub async fn to_desktop(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
) -> Result<(), AppError> {
    hub_only(&window)?;
    let worker = Arc::clone(service.inner());
    tauri::async_runtime::spawn_blocking(move || windows::open_sticky(&app, &worker, &folder, &id))
        .await
        .map_err(|error| AppError::Task(error.to_string()))?
}

/// "Back into the list": the sticky note saves and closes, the notes area edits it again.
#[tauri::command]
pub async fn from_desktop(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
) -> Result<(), AppError> {
    hub_only(&window)?;
    let key = NotesService::key(&folder, &id)?;
    let service = Arc::clone(service.inner());
    waiting_for_views(move || {
        windows::return_sticky(
            &app,
            &service,
            &app.state::<BoundsSaver>(),
            &app.state::<Replies>(),
            &key,
        )
    })
    .await
}

/// A sticky note closes itself (its close button, Alt+F4) after it saved.
#[tauri::command]
pub async fn close_note(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    saver: State<'_, BoundsSaver>,
) -> Result<(), AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    windows::close_sticky(&app, &service, &saver, &key)
}

/// The tabs of the calling sticky window (ADR 0043): only titles and colors of its own group,
/// empty for an ordinary sticky note.
#[tauri::command]
pub async fn note_tabs(
    window: WebviewWindow,
    service: Service<'_>,
) -> Result<Option<sticky_tabs::TabsView>, AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    // One reading per window at a time; `null` tells the view to ask again.
    let reading = format!("reading:{}", window.label());
    let Ok(turn) = sticky_tabs::begin(window.app_handle(), &reading) else {
        return Ok(None);
    };
    let service = Arc::clone(service.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        Some(sticky_tabs::view(&service, &key))
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))
}

/// A tab action of the window `label`: they wait for views to save, so they run off the async
/// runtime, and one window has one at a time.
async fn tab_action<T: Send + 'static>(
    app: AppHandle,
    service: Service<'_>,
    label: &str,
    action: impl FnOnce(&AppHandle, &NotesService) -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    let turn = sticky_tabs::begin(&app, label)?;
    let service = Arc::clone(service.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        action(&app, &service)
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?
}

/// Switches the calling sticky window to another of its tabs.
#[tauri::command]
pub async fn activate_tab(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    tab: u32,
) -> Result<(), AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    tab_action(app, service, window.label(), move |app, service| {
        sticky_tabs::activate(app, service, &key, tab)
    })
    .await
}

/// Puts a tab of the calling window at the place `to` of its strip, counted from 0.
#[tauri::command]
pub async fn move_tab(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    tab: u32,
    to: usize,
) -> Result<(), AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    tab_action(app, service, window.label(), move |app, service| {
        sticky_tabs::move_tab(app, service, &key, tab, to)
    })
    .await
}

/// The cross on a tab of the calling window: that note goes back into the list.
#[tauri::command]
pub async fn close_tab(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    tab: u32,
) -> Result<(), AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    tab_action(app, service, window.label(), move |app, service| {
        sticky_tabs::close_tab(app, service, &key, tab)
    })
    .await
}

/// The cross of a window with tabs: all of its notes go back into the list.
#[tauri::command]
pub async fn close_tabs(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
) -> Result<(), AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    tab_action(app, service, window.label(), move |app, service| {
        sticky_tabs::close_all(app, service, &key)
    })
    .await
}

/// "Move to its own window" for a tab of the calling window.
#[tauri::command]
pub async fn detach_tab(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    tab: u32,
) -> Result<(), AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    tab_action(app, service, window.label(), move |app, service| {
        sticky_tabs::detach(app, service, &key, tab)
    })
    .await
}

/// "Attach as tab" in the notes area's note menu (ADR 0043).
#[tauri::command]
pub async fn attach_tab(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
) -> Result<(), AppError> {
    hub_only(&window)?;
    tab_action(app, service, window.label(), move |app, service| {
        sticky_tabs::attach_by_hand(app, service, &folder, &id)
    })
    .await
}

/// What an export wrote.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedNote {
    path: String,
    /// Images the note names that are not beside the file.
    missing_images: usize,
}

/// Saves a note as `.md`: the backend opens the save dialog, so the window never chooses a path.
/// The images the note names go into `assets/` beside the file (ADR 0038); one that cannot be copied
/// is counted in the answer and never fails the export. `null` when the dialog was cancelled.
#[tauri::command]
pub async fn export_note(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
) -> Result<Option<ExportedNote>, AppError> {
    use tauri_plugin_dialog::DialogExt as _;
    hub_only(&window)?;
    let (title, content) = service.store().note_for_export(&folder, &id)?;
    let chosen = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_parent(&window)
            .set_file_name(export::note_file_name(&title))
            .add_filter(export::NOTE_FILTER, &[export::NOTE_EXTENSION])
            .blocking_save_file()
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?;
    let Some(chosen) = chosen else {
        return Ok(None);
    };
    let path = chosen.into_path().map_err(|_| ExportError::NotAPath)?;
    export::write(&path, &content)?;
    let shown = path.display().to_string();
    let worker = Arc::clone(service.inner());
    let missing = tauri::async_runtime::spawn_blocking(move || {
        images::copy_beside(worker.store(), &folder, &content, &path)
            + hangar_note_core::attachments::copy_beside(worker.store(), &folder, &content, &path)
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?;
    Ok(Some(ExportedNote {
        path: shown,
        missing_images: missing,
    }))
}

#[tauri::command]
pub async fn reveal_note(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
) -> Result<(), AppError> {
    hub_only(&window)?;
    let path = service.store().note_path(&folder, &id)?;
    hangar_note_core::desktop::reveal(&path)
        .map_err(|source| hangar_note_core::notes::NotesError::Io { path, source })?;
    Ok(())
}

#[tauri::command]
pub async fn reveal_notes_folder(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
) -> Result<(), AppError> {
    hub_only(&window)?;
    let path = service.store().folder_dir(&folder)?;
    hangar_note_core::desktop::open_folder(&path)
        .map_err(|source| hangar_note_core::notes::NotesError::Io { path, source })?;
    Ok(())
}

/// "Copy as Markdown": the saved text goes onto the clipboard from the backend.
#[tauri::command]
pub async fn copy_note(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
) -> Result<(), AppError> {
    checked_key(window.label(), &folder, &id)?;
    let text = service.store().read_note(&folder, &id)?;
    app.clipboard()
        .write_text(text)
        .map_err(|error| AppError::Clipboard(error.to_string()))
}

/// "Copy as Markdown" of text that exists only in a window: a capture that could not become a
/// note, or a note whose save keeps failing. The notes area and sticky notes only, at most one
/// note's size; the text is never logged and never part of an error.
#[tauri::command]
pub async fn copy_text(
    app: AppHandle,
    window: WebviewWindow,
    text: String,
) -> Result<(), AppError> {
    let label = window.label();
    windows::check_copy(label, &text, crate::locked::shows(&app, label))?;
    app.clipboard()
        .write_text(text)
        .map_err(|error| AppError::Clipboard(error.to_string()))
}

#[tauri::command]
pub async fn open_hub(app: AppHandle) -> Result<(), AppError> {
    windows::open_hub(&app)
}

/// The settings changed: every window reads its view of them again (`settings_view.rs`).
pub(crate) fn announce_settings(app: &AppHandle) {
    let _ = app.emit(windows::SETTINGS_CHANGED_EVENT, ());
}

/// What `get_settings` answers: everything for the notes area, a window's view for the others.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum SettingsAnswer {
    Hub(Box<SettingsView>),
    Window(WindowSettings),
}

#[tauri::command]
pub async fn get_settings(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    status: State<'_, ShortcutStatus>,
) -> Result<SettingsAnswer, AppError> {
    let settings = settings.get();
    if window.label() != HUB_LABEL {
        return Ok(SettingsAnswer::Window(settings_view::for_window(
            window.label(),
            &settings,
        )));
    }
    // A platform without autostart support reads as "off" rather than failing the settings.
    let autostart = autostart::state(&app).unwrap_or_default();
    Ok(SettingsAnswer::Hub(Box::new(SettingsView {
        settings,
        autostart: autostart.enabled,
        autostart_all_users: autostart.all_users,
        reminders_supported: reminders::SUPPORTED,
        new_note_shortcut_state: status.state(GlobalAction::NewNote),
        quick_search_shortcut_state: status.state(GlobalAction::QuickSearch),
        clipboard_note_shortcut_state: status.state(GlobalAction::ClipboardNote),
        screen_clip_shortcut_state: status.state(GlobalAction::ScreenClip),
        inbox_shortcut_state: status.state(GlobalAction::Inbox),
    })))
}

/// The key combination for a new note (ADR 0012): stored, then registered in place of the old
/// one. A combination another program holds is stored all the same and answered as `taken`.
#[tauri::command]
pub async fn set_new_note_shortcut(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    choice: NewNoteShortcut,
) -> Result<ShortcutView, AppError> {
    hub_only(&window)?;
    let saved = settings.set_new_note_shortcut(choice)?;
    let state = shortcut::apply(&app, GlobalAction::NewNote, saved.new_note_shortcut);
    announce_settings(&app);
    Ok(ShortcutView {
        new_note_shortcut: saved.new_note_shortcut,
        new_note_shortcut_state: state,
    })
}

/// The key combination of the quick search (ADR 0017), stored and registered as the one for a
/// new note is.
#[tauri::command]
pub async fn set_quick_search_shortcut(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    choice: QuickSearchShortcut,
) -> Result<QuickSearchShortcutView, AppError> {
    hub_only(&window)?;
    let saved = settings.set_quick_search_shortcut(choice)?;
    let state = shortcut::apply(&app, GlobalAction::QuickSearch, saved.quick_search_shortcut);
    announce_settings(&app);
    Ok(QuickSearchShortcutView {
        quick_search_shortcut: saved.quick_search_shortcut,
        quick_search_shortcut_state: state,
    })
}

/// The key combination of a note from the clipboard (ADR 0017), stored and registered as the one
/// for a new note is.
#[tauri::command]
pub async fn set_clipboard_note_shortcut(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    choice: ClipboardNoteShortcut,
) -> Result<ClipboardNoteShortcutView, AppError> {
    hub_only(&window)?;
    let saved = settings.set_clipboard_note_shortcut(choice)?;
    let state = shortcut::apply(
        &app,
        GlobalAction::ClipboardNote,
        saved.clipboard_note_shortcut,
    );
    announce_settings(&app);
    Ok(ClipboardNoteShortcutView {
        clipboard_note_shortcut: saved.clipboard_note_shortcut,
        clipboard_note_shortcut_state: state,
    })
}

/// The key combination of a part of the screen as a note (ADR 0066), stored and registered as the
/// one for a new note is.
#[tauri::command]
pub async fn set_screen_clip_shortcut(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    choice: ScreenClipShortcut,
) -> Result<ScreenClipShortcutView, AppError> {
    hub_only(&window)?;
    let saved = settings.set_screen_clip_shortcut(choice)?;
    let state = shortcut::apply(&app, GlobalAction::ScreenClip, saved.screen_clip_shortcut);
    announce_settings(&app);
    Ok(ScreenClipShortcutView {
        screen_clip_shortcut: saved.screen_clip_shortcut,
        screen_clip_shortcut_state: state,
    })
}

/// "New note from a screen area" of the notes area (ADR 0066): the selection starts.
#[tauri::command]
pub async fn take_screen_clip(app: AppHandle, window: WebviewWindow) -> Result<(), AppError> {
    hub_only(&window)?;
    screen_clip::take(&app);
    Ok(())
}

/// Stores the key combination of the inbox and registers it.
#[tauri::command]
pub async fn set_inbox_shortcut(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    choice: InboxShortcut,
) -> Result<InboxShortcutView, AppError> {
    hub_only(&window)?;
    let saved = settings.set_inbox_shortcut(choice)?;
    let state = shortcut::apply(&app, GlobalAction::Inbox, saved.inbox_shortcut);
    Ok(InboxShortcutView {
        inbox_shortcut: saved.inbox_shortcut,
        inbox_shortcut_state: state,
    })
}

/// Makes a private note the inbox or lets it go (ADR 0068).
#[tauri::command]
pub async fn set_note_inbox(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
    inbox: bool,
) -> Result<bool, AppError> {
    hub_only(&window)?;
    let now = service.set_inbox(&folder, &id, inbox)?;
    // It named the note that was the inbox until now.
    reminders::forget_inbox(&app);
    Ok(now)
}

#[tauri::command]
pub async fn set_settings(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    value: Settings,
) -> Result<Settings, AppError> {
    hub_only(&window)?;
    let saved = settings.set(value)?;
    // Pictures switched off leave no thumbnails behind.
    app.state::<Arc<NotesService>>()
        .keep_thumbnails(saved.list_pictures);
    windows::apply_theme(&app, saved.theme);
    reminders::wake(&app);
    announce_settings(&app);
    Ok(saved)
}

/// A color of the person's own joins the palette (ADR 0041), from the notes area or a sticky
/// note's picker. Every window gets the new settings.
#[tauri::command]
pub async fn add_own_color(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    color: NoteColor,
) -> Result<Option<Settings>, AppError> {
    if window.label() != HUB_LABEL && !windows::is_sticky(window.label()) {
        return Err(AppError::NotAllowed);
    }
    let saved = settings.add_own_color(color)?;
    announce_settings(&app);
    // A sticky note reads its view again; only the notes area takes the settings from here.
    Ok((window.label() == HUB_LABEL).then_some(saved))
}

/// A new value or name for an own color; the notes keep the color they have. Notes area only.
#[tauri::command]
pub async fn update_own_color(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    color: NoteColor,
    next: NoteColor,
    name: String,
) -> Result<Settings, AppError> {
    hub_only(&window)?;
    let saved = settings.update_own_color(color, next, &name)?;
    announce_settings(&app);
    Ok(saved)
}

/// Takes an own color out of the palette; no note changes. Notes area only.
#[tauri::command]
pub async fn remove_own_color(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    color: NoteColor,
) -> Result<Settings, AppError> {
    hub_only(&window)?;
    let saved = settings.remove_own_color(color)?;
    announce_settings(&app);
    Ok(saved)
}

/// "Always on top" of the notes area: stored in `settings.json`, applied now and on every start.
/// Returns the stored value; every window gets the new settings.
#[tauri::command]
pub async fn set_hub_on_top(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    on_top: bool,
) -> Result<bool, AppError> {
    hub_only(&window)?;
    let saved = settings.set_hub_on_top(on_top)?;
    window.set_always_on_top(saved.hub_on_top)?;
    announce_settings(&app);
    Ok(saved.hub_on_top)
}

/// Stops offering one title as a link (ADR 0076).
#[tauri::command]
pub async fn ignore_link_title(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    title: String,
) -> Result<(), AppError> {
    hub_only(&window)?;
    settings.ignore_link_title(&title)?;
    announce_settings(&app);
    Ok(())
}

/// Offers every ignored title again (ADR 0076).
#[tauri::command]
pub async fn reset_ignored_links(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
) -> Result<(), AppError> {
    hub_only(&window)?;
    settings.reset_ignored_links()?;
    announce_settings(&app);
    Ok(())
}

/// The notes area's sidebar shown or folded away, stored in `settings.json` for the next start.
/// Returns the stored value.
#[tauri::command]
pub async fn set_sidebar_open(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    open: bool,
) -> Result<bool, AppError> {
    hub_only(&window)?;
    let saved = settings.set_sidebar_open(open)?;
    announce_settings(&app);
    Ok(saved.sidebar_open)
}

/// How the paper look's cards behave when they are moved (ADR 0039), stored in `settings.json`.
/// Moves no card. Returns the stored value.
#[tauri::command]
pub async fn set_card_mode(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    mode: CardMode,
) -> Result<CardMode, AppError> {
    hub_only(&window)?;
    let saved = settings.set_card_mode(mode)?;
    announce_settings(&app);
    Ok(saved.card_mode)
}

/// What the notes list is sorted by (ADR 0061), stored in `settings.json`. Returns the stored value.
#[tauri::command]
pub async fn set_list_sort(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    sort: ListSort,
) -> Result<ListSort, AppError> {
    hub_only(&window)?;
    let saved = settings.set_list_sort(sort)?;
    announce_settings(&app);
    Ok(saved.list_sort)
}

/// The size of every note's text in percent (ADR 0042), from the notes area or either kind of
/// sticky note. Every window gets it at once; the file is written when the steps pause.
#[tauri::command]
pub async fn set_note_text_size(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    saver: State<'_, TextSizeSaver>,
    size: u16,
) -> Result<u16, AppError> {
    let label = window.label();
    if label != windows::HUB_LABEL && !windows::is_sticky(label) {
        return Err(AppError::NotAllowed);
    }
    if settings.set_text_size(size)?.is_some() {
        announce_settings(&app);
        saver.changed();
    }
    Ok(size)
}

/// The width of the notes area's sidebar in px, as dragged; stored within its range for the next
/// start. Returns the stored width.
#[tauri::command]
pub async fn set_sidebar_width(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    width: u32,
) -> Result<u32, AppError> {
    hub_only(&window)?;
    let saved = settings.set_sidebar_width(width)?;
    announce_settings(&app);
    Ok(saved.sidebar_width)
}

/// The width of hangar's note list in px, as dragged; stored within its range for the next start.
/// `null` forgets it, and the list grows with the window again. Returns the stored width.
#[tauri::command]
pub async fn set_list_width(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    width: Option<u32>,
) -> Result<Option<u32>, AppError> {
    hub_only(&window)?;
    let saved = settings.set_list_width(width)?;
    announce_settings(&app);
    Ok(saved.list_width)
}

/// The project the notes area's "Project" level shows, remembered for a start without a folder.
/// `null` forgets it. Only a path a project folder can have is stored (`settings::valid_project`).
#[tauri::command]
pub async fn set_last_project(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    folder: Option<PathBuf>,
) -> Result<Option<PathBuf>, AppError> {
    hub_only(&window)?;
    let saved = settings.set_last_project(folder)?;
    announce_settings(&app);
    Ok(saved.last_project)
}

#[tauri::command]
pub async fn set_autostart(
    app: AppHandle,
    window: WebviewWindow,
    enabled: bool,
) -> Result<bool, AppError> {
    hub_only(&window)?;
    autostart::set(&app, enabled)
        .map(|state| state.enabled)
        .map_err(AppError::Autostart)
}

#[tauri::command]
pub async fn set_tray_labels(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    labels: TrayLabels,
) -> Result<(), AppError> {
    let hub_exists = app.get_webview_window(HUB_LABEL).is_some();
    match tray::may_set_labels(window.label(), hub_exists, &tray::current_labels(&app)) {
        tray::LabelsCall::Set => {}
        tray::LabelsCall::Kept => return Err(AppError::LabelsKept),
        tray::LabelsCall::Refused => return Err(AppError::NotAllowed),
    }
    tray::set_labels(&app, &labels)?;
    // An untitled sticky window is named in the language these texts come in.
    windows::retitle_stickies(&app, &service);
    Ok(())
}

/// The calling window has rendered its view: show it (quietly while it peeks, ADR 0017).
#[tauri::command]
pub async fn window_ready(window: WebviewWindow) -> Result<(), AppError> {
    windows::show_ready(&window);
    Ok(())
}

/// What `label` learns of the sync: the notes area everything, a private sticky note the state
/// and whether its own note is synced, any other window nothing. The numbers stay for the sticky
/// note's sign; they name no folder and no note.
fn drive_view_for(label: &str, view: DriveSyncView) -> DriveSyncView {
    if label == HUB_LABEL {
        return view;
    }
    let Some(key) = windows::sticky_of(label) else {
        return DriveSyncView::absent();
    };
    let own = view
        .synced
        .get(&key.scope)
        .is_some_and(|ids| ids.contains(&key.id));
    DriveSyncView {
        folder_name: None,
        synced: own.then(|| (key.scope, vec![key.id])).into_iter().collect(),
        ..view
    }
}

/// Hangar Drive's sync status of the notes (ADR 0006): the phase and, while the notes sync, the
/// IDs of the notes Drive answered `synced` for, per folder key. Changes arrive as
/// `drive-sync-changed` without content; each window asks again and gets its own part
/// (`drive_view_for`). Read only.
#[tauri::command]
pub async fn drive_sync_status(
    window: WebviewWindow,
    drive: State<'_, Arc<DriveSync>>,
) -> Result<DriveSyncView, AppError> {
    Ok(drive_view_for(window.label(), drive.view()))
}

/// The saved searches (ADR 0061), read anew from disk.
#[tauri::command]
pub async fn list_saved_searches(
    window: WebviewWindow,
    service: Service<'_>,
) -> Result<Vec<SavedSearch>, AppError> {
    hub_only(&window)?;
    Ok(service.list_saved_searches())
}

/// A new saved search at the end.
#[tauri::command]
pub async fn create_saved_search(
    window: WebviewWindow,
    service: Service<'_>,
    name: String,
    query: String,
) -> Result<SavedSearch, AppError> {
    hub_only(&window)?;
    Ok(service.create_saved_search(&name, &query)?)
}

/// A new name for a saved search.
#[tauri::command]
pub async fn rename_saved_search(
    window: WebviewWindow,
    service: Service<'_>,
    id: String,
    name: String,
) -> Result<SavedSearch, AppError> {
    hub_only(&window)?;
    Ok(service.rename_saved_search(&id, &name)?)
}

/// Deletes a saved search, never a note.
#[tauri::command]
pub async fn delete_saved_search(
    window: WebviewWindow,
    service: Service<'_>,
    id: String,
) -> Result<(), AppError> {
    hub_only(&window)?;
    Ok(service.delete_saved_search(&id)?)
}

/// "Undo" of a delete: the saved search back at its place.
#[tauri::command]
pub async fn restore_saved_search(
    window: WebviewWindow,
    service: Service<'_>,
    id: String,
) -> Result<SavedSearch, AppError> {
    hub_only(&window)?;
    Ok(service.restore_saved_search(&id)?)
}

/// The person's categories in their order (ADR 0011), read anew from disk.
#[tauri::command]
pub async fn list_categories(
    window: WebviewWindow,
    service: Service<'_>,
) -> Result<Vec<Category>, AppError> {
    hub_only(&window)?;
    Ok(service.list_categories())
}

/// A new category at the end; without `color` in the next free one.
#[tauri::command]
pub async fn create_category(
    window: WebviewWindow,
    service: Service<'_>,
    name: String,
    color: Option<NoteColor>,
) -> Result<Category, AppError> {
    hub_only(&window)?;
    Ok(service.create_category(&name, color)?)
}

/// A new name and or a new color.
#[tauri::command]
pub async fn update_category(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    id: String,
    name: Option<String>,
    color: Option<NoteColor>,
) -> Result<Category, AppError> {
    hub_only(&window)?;
    let category = service.update_category(&id, name.as_deref(), color)?;
    notify_hub(&app);
    Ok(category)
}

/// Moves a category to `to` in the order; answers all of them in their new order.
#[tauri::command]
pub async fn move_category(
    window: WebviewWindow,
    service: Service<'_>,
    id: String,
    to: usize,
) -> Result<Vec<Category>, AppError> {
    hub_only(&window)?;
    Ok(service.move_category(&id, to)?)
}

/// Deletes a category and its memberships, never a note; answers what "Undo" hands back.
#[tauri::command]
pub async fn delete_category(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    id: String,
) -> Result<DeletedCategory, AppError> {
    hub_only(&window)?;
    let deleted = service.delete_category(&id)?;
    notify_hub(&app);
    Ok(deleted)
}

/// "Undo" of a delete: the category back at its place with its memberships.
#[tauri::command]
pub async fn restore_category(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    deleted: DeletedCategory,
) -> Result<Category, AppError> {
    hub_only(&window)?;
    let category = service.restore_category(&deleted)?;
    notify_hub(&app);
    Ok(category)
}

/// Files a note in a category (`member`) or takes it out; answers the note's categories.
#[tauri::command]
pub async fn set_note_category(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
    category: String,
    member: bool,
) -> Result<Vec<String>, AppError> {
    hub_only(&window)?;
    let categories = service.set_note_category(&folder, &id, &category, member)?;
    notify_hub(&app);
    Ok(categories)
}

/// Pins a note to the top of the list or lets it go (ADR 0015); answers whether it is pinned.
#[tauri::command]
pub async fn set_note_pinned(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
    pinned: bool,
) -> Result<bool, AppError> {
    hub_only(&window)?;
    let pinned = service.set_pinned(&folder, &id, pinned)?;
    notify_hub(&app);
    Ok(pinned)
}

/// Gives a note the sign before its title, or takes it away with `null` (ADR 0079); answers what
/// it has now. Its sticky note and its tabs show it too.
#[tauri::command]
pub async fn set_note_symbol(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
    symbol: Option<String>,
) -> Result<Option<&'static str>, AppError> {
    hub_only(&window)?;
    let now = service.set_symbol(&folder, &id, symbol.as_deref())?;
    sticky_tabs::notify(&app, &service, &NotesService::key(&folder, &id)?);
    notify_hub(&app);
    Ok(now)
}

/// The archived notes of a scope (ADR 0032), as rows of the archive's list.
#[tauri::command]
pub async fn list_archive(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
) -> Result<Vec<NoteRow>, AppError> {
    hub_only(&window)?;
    Ok(service.list_archive(&folder)?)
}

/// Archives a note or brings it back (ADR 0032); answers whether it is archived. A note on the
/// desktop is taken off it first: its sticky note saves and closes, so the archive never holds a
/// note a sticky window still writes. A sticky note that cannot save keeps the note out of the
/// archive.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn set_note_archived(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
    archived: bool,
) -> Result<bool, AppError> {
    hub_only(&window)?;
    let key = NotesService::key(&folder, &id)?;
    let service = Arc::clone(service.inner());
    waiting_for_views(move || {
        if archived && service.look(&folder, &id)?.open {
            // Read only and a note that does not exist end it before any sticky note is
            // touched. Only then: `set_archived` checks both itself.
            service.check_archivable(&folder, &id)?;
            windows::return_sticky(
                &app,
                &service,
                &app.state::<BoundsSaver>(),
                &app.state::<Replies>(),
                &key,
            )?;
        }
        let archived = service.set_archived(&folder, &id, archived)?;
        notify_hub(&app);
        Ok(archived)
    })
    .await
}

/// One action on many notes of the selection (ADR 0055): a color, pin, category, archive, delete
/// or restore, at most [`MAX_BULK_NOTES`] per call. Answers for each note, in the order given:
/// `null`, or the code a command for that note alone would have failed with. A note whose window
/// has to save first is handled as the single note's command handles it, one after the other.
#[tauri::command]
pub async fn change_notes(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    notes: Vec<NoteTarget>,
    change: BulkChange,
) -> Result<Vec<Option<&'static str>>, AppError> {
    hub_only(&window)?;
    if notes.len() > MAX_BULK_NOTES {
        return Err(AppError::NotAllowed);
    }
    let service = Arc::clone(service.inner());
    let caller = window.label().to_owned();
    waiting_for_views(move || {
        let codes = windows::change_notes(&app, &service, &caller, &notes, &change);
        notify_hub(&app);
        Ok(codes)
    })
    .await
}

/// The note of `day` (the window's local day) in General, `null` while there is none
/// (ADR 0015). `title` is the day's title in the window's language, for a note without a record.
#[tauri::command]
pub async fn find_today_note(
    window: WebviewWindow,
    service: Service<'_>,
    day: String,
    title: String,
) -> Result<Option<TodayNote>, AppError> {
    hub_only(&window)?;
    Ok(service.find_today(&day, &title)?)
}

/// The note of `day`, made in the color of new notes unless it exists already (ADR 0015); the
/// answer says which, so the notes area never writes its draft over a note that was there. It
/// calls this once the person typed the first character.
#[tauri::command]
pub async fn create_today_note(
    window: WebviewWindow,
    service: Service<'_>,
    settings: State<'_, SettingsStore>,
    day: String,
    title: String,
) -> Result<TodayCreated, AppError> {
    hub_only(&window)?;
    Ok(service.create_today(&day, &title, settings.get().new_note_color)?)
}

/// The window check and the project folder (`shared::project_folder`: "This project" or a scope
/// whose `folder.json` names it), then `work` on a blocking thread: it reads git's files and the
/// notes folder, which must not hold up the async runtime (ADR 0027).
async fn on_project<T, F>(
    window: &WebviewWindow,
    service: &Service<'_>,
    requests: &State<'_, Requests>,
    folder: &NoteFolder,
    work: F,
) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce(&NotesService, NoteFolder) -> Result<T, AppError> + Send + 'static,
{
    hub_only(window)?;
    let folder = crate::shared::project_folder(service, requests, folder)?;
    let service = Arc::clone(service.inner());
    tauri::async_runtime::spawn_blocking(move || work(&service, folder))
        .await
        .map_err(|error| AppError::Task(error.to_string()))?
}

/// The branch the project folder `folder` has checked out, `null` without one (ADR 0027). Reads
/// the folder's git files only, never starts git, and writes nothing.
#[tauri::command]
pub async fn project_branch(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    folder: NoteFolder,
) -> Result<Option<ProjectBranch>, AppError> {
    on_project(&window, &service, &requests, &folder, |service, folder| {
        Ok(service.project_branch(&folder))
    })
    .await
}

/// The branch of `folder` with its note, `null` without a branch (ADR 0027). A note found by its
/// title is recorded as the branch's, as `find_today_note` records the note of the day.
#[tauri::command]
pub async fn find_branch_note(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    folder: NoteFolder,
) -> Result<Option<BranchLookup>, AppError> {
    on_project(&window, &service, &requests, &folder, |service, folder| {
        Ok(service.find_branch(&folder)?)
    })
    .await
}

/// The note of `branch` in the project `folder`, made in the color of new notes unless it exists
/// already (ADR 0027); the answer says which. The notes area calls this once the person typed the
/// first character into the branch's draft; the branch is checked as git checks one.
#[tauri::command]
pub async fn create_branch_note(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    settings: State<'_, SettingsStore>,
    folder: NoteFolder,
    branch: String,
) -> Result<BranchCreated, AppError> {
    let color = settings.get().new_note_color;
    on_project(
        &window,
        &service,
        &requests,
        &folder,
        move |service, folder| Ok(service.create_branch(&folder, &branch, color)?),
    )
    .await
}

/// The person's own templates in their order (ADR 0015), read anew from disk.
#[tauri::command]
pub async fn list_templates(
    window: WebviewWindow,
    service: Service<'_>,
) -> Result<Vec<TemplateView>, AppError> {
    hub_only(&window)?;
    Ok(service.list_templates())
}

/// A note's saved text as a new template named after its title.
#[tauri::command]
pub async fn save_template(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
) -> Result<TemplateView, AppError> {
    hub_only(&window)?;
    Ok(service.save_template(&folder, &id)?)
}

#[tauri::command]
pub async fn rename_template(
    window: WebviewWindow,
    service: Service<'_>,
    id: String,
    name: String,
) -> Result<TemplateView, AppError> {
    hub_only(&window)?;
    Ok(service.rename_template(&id, &name)?)
}

/// Deletes a template; the backend keeps it for "Undo" (security review N1), the window learns
/// only its ID and place.
#[tauri::command]
pub async fn delete_template(
    window: WebviewWindow,
    service: Service<'_>,
    id: String,
) -> Result<DeletedTemplateRef, AppError> {
    hub_only(&window)?;
    Ok(service.delete_template(&id)?)
}

/// "Undo" of a delete in this run, by the template's ID: the backend's kept copy back at its
/// place.
#[tauri::command]
pub async fn restore_template(
    window: WebviewWindow,
    service: Service<'_>,
    id: String,
) -> Result<TemplateView, AppError> {
    hub_only(&window)?;
    Ok(service.restore_template(&id)?)
}

/// The open tasks of the notes in `folders`, the scopes the list shows (ADR 0016). Read on a
/// blocking thread: a large notes folder never holds up another command.
#[tauri::command]
pub async fn open_tasks(
    window: WebviewWindow,
    service: Service<'_>,
    folders: Vec<NoteFolder>,
) -> Result<OpenTasks, AppError> {
    hub_only(&window)?;
    let worker = Arc::clone(service.inner());
    Ok(
        tauri::async_runtime::spawn_blocking(move || worker.open_tasks(&folders))
            .await
            .map_err(|error| AppError::Task(error.to_string()))??,
    )
}

/// The notes of `folders` that have an open task, for the `has:tasks` filter of the search
/// (ADR 0025): the rule of the list of open tasks, the limits of a search, and a newer ask stops
/// an older one. Read on a blocking thread.
#[tauri::command]
pub async fn notes_with_open_tasks(
    window: WebviewWindow,
    service: Service<'_>,
    folders: Vec<NoteFolder>,
) -> Result<TaskNotes, AppError> {
    hub_only(&window)?;
    let worker = Arc::clone(service.inner());
    Ok(
        tauri::async_runtime::spawn_blocking(move || worker.notes_with_open_tasks(&folders))
            .await
            .map_err(|error| AppError::Task(error.to_string()))??,
    )
}

/// Ticks or unticks the task on `line` of a note from the list of open tasks, only while the note
/// is still at `expected`, the version the list read (ADR 0016); a repeating task gets its next
/// turn (ADR 0046).
#[tauri::command]
pub async fn set_task_done(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
    line: usize,
    done: bool,
    expected: String,
) -> Result<TaskWritten, AppError> {
    hub_only(&window)?;
    Ok(service.tick_task(
        Editor::Hub,
        &folder,
        &id,
        line,
        done,
        &expected,
        &capture::local_today(),
    )?)
}

/// Every note's title, scope and last change, for links in the notes area (ADR 0016).
#[tauri::command]
pub async fn note_titles(
    window: WebviewWindow,
    service: Service<'_>,
) -> Result<Vec<LinkTarget>, AppError> {
    hub_only(&window)?;
    let worker = Arc::clone(service.inner());
    Ok(
        tauri::async_runtime::spawn_blocking(move || worker.note_titles())
            .await
            .map_err(|error| AppError::Task(error.to_string()))??,
    )
}

/// The notes that link to the note `id` in `folder` (ADR 0024), for "Links to this note" under
/// the open note in the notes area. Read on a blocking thread, as a search reads.
#[tauri::command]
pub async fn note_backlinks(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
) -> Result<Vec<LinkTarget>, AppError> {
    hub_only(&window)?;
    let worker = Arc::clone(service.inner());
    Ok(
        tauri::async_runtime::spawn_blocking(move || worker.backlinks(&folder, &id))
            .await
            .map_err(|error| AppError::Task(error.to_string()))??,
    )
}

/// "Create note" for a link without a target (ADR 0016): the note titled `title` in `folder`,
/// made in the color of new notes unless one of that title is there already.
#[tauri::command]
pub async fn create_linked_note(
    window: WebviewWindow,
    service: Service<'_>,
    settings: State<'_, SettingsStore>,
    folder: NoteFolder,
    title: String,
) -> Result<LinkedNote, AppError> {
    hub_only(&window)?;
    Ok(service.create_linked(&folder, &title, settings.get().new_note_color)?)
}

/// A link followed in a sticky note (ADR 0016): the notes area opens and resolves `title` from
/// the sticky note's own scope, which the backend takes from the window, never from the window's
/// word. The sticky note learns nothing about other notes.
#[tauri::command]
pub async fn follow_link(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    gate: State<'_, LinkGate>,
    title: String,
) -> Result<(), AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    // Security review N1: a window that calls in a loop opens the notes area at most this often;
    // a call too soon after the last is dropped without an answer of its own.
    if !gate.admit(window.label(), Instant::now()) {
        return Ok(());
    }
    let folder = windows::folder_of(&service, &key)?;
    let title = hangar_note_core::notes::validate_title(&title)
        .map_err(hangar_note_core::service::ServiceError::from)?;
    windows::deliver(
        &app,
        &requests,
        None,
        vec![HubRequest::Link {
            folder: folder.path,
            title,
        }],
    );
    Ok(())
}

// ---- Earlier versions (ADR 0019) ---------------------------------------------------------------

/// A note's earlier versions with its text now (ADR 0019), for the notes area's page. Only names,
/// times, sizes and a first line of each, never a path. Read on a blocking thread, as up to fifty
/// files are looked at.
#[tauri::command]
pub async fn list_versions(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
) -> Result<NoteVersions, AppError> {
    hub_only(&window)?;
    let worker = Arc::clone(service.inner());
    Ok(
        tauri::async_runtime::spawn_blocking(move || worker.list_versions(&folder, &id))
            .await
            .map_err(|error| AppError::Task(error.to_string()))??,
    )
}

/// One earlier version's text, for its preview; `version` is checked to be a version's name.
#[tauri::command]
pub async fn read_version(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
    version: String,
) -> Result<String, AppError> {
    hub_only(&window)?;
    Ok(service.read_version(&folder, &id, &version)?)
}

/// Brings an earlier version back, only while the note is still at `expected`, the version the
/// page showed (ADR 0019); the text before it is kept as a version first. Answers the note as it
/// is afterwards. The notes area writes only notes that are not on the desktop (`on-desktop`).
#[tauri::command]
pub async fn restore_version(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
    version: String,
    expected: String,
) -> Result<OpenedNote, AppError> {
    hub_only(&window)?;
    Ok(service.restore_version(&folder, &id, &version, &expected)?)
}

/// Removes every earlier version of every note; answers how many went.
#[tauri::command]
pub async fn delete_versions(
    window: WebviewWindow,
    service: Service<'_>,
) -> Result<usize, AppError> {
    hub_only(&window)?;
    let worker = Arc::clone(service.inner());
    Ok(
        tauri::async_runtime::spawn_blocking(move || worker.delete_all_versions())
            .await
            .map_err(|error| AppError::Task(error.to_string()))??,
    )
}

/// How many earlier versions are kept and their size, for the settings.
#[tauri::command]
pub async fn versions_summary(
    window: WebviewWindow,
    service: Service<'_>,
) -> Result<HistorySummary, AppError> {
    hub_only(&window)?;
    let worker = Arc::clone(service.inner());
    tauri::async_runtime::spawn_blocking(move || worker.versions_summary())
        .await
        .map_err(|error| AppError::Task(error.to_string()))
}

/// Switches keeping earlier versions on or off, stored in `settings.json` and applied at once;
/// the versions kept stay. Answers the stored state; every window gets the new settings.
#[tauri::command]
pub async fn set_keep_versions(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    service: Service<'_>,
    enabled: bool,
) -> Result<bool, AppError> {
    hub_only(&window)?;
    let saved = settings.set_keep_versions(enabled)?;
    service.history().set_enabled(saved.keep_versions);
    announce_settings(&app);
    Ok(saved.keep_versions)
}

/// "Earlier versions" in a sticky note (ADR 0019): the notes area opens the page of that note.
/// The note comes from the window's label, never from the window's word; as for a link, a window
/// raises the notes area at most every 250 ms (`LinkGate`, one gate for both requests).
#[tauri::command]
pub async fn show_versions(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    gate: State<'_, LinkGate>,
) -> Result<(), AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    if !gate.admit(window.label(), Instant::now()) {
        return Ok(());
    }
    let folder = windows::folder_of(&service, &key)?;
    windows::deliver(
        &app,
        &requests,
        None,
        vec![HubRequest::Versions {
            folder: folder.path,
            id: key.id,
        }],
    );
    Ok(())
}

/// "Print" in a sticky note (ADR 0037): the notes area prints that note, as a sticky window is too
/// small for the print dialog. As for its earlier versions, the note comes from the window's
/// label, never from the window's word, and the same gate holds the notes area back.
#[tauri::command]
pub async fn print_sticky(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    gate: State<'_, LinkGate>,
) -> Result<(), AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    if !gate.admit(window.label(), Instant::now()) {
        return Ok(());
    }
    let folder = windows::folder_of(&service, &key)?;
    windows::deliver(
        &app,
        &requests,
        None,
        vec![HubRequest::Print {
            folder: folder.path,
            id: key.id,
        }],
    );
    Ok(())
}

/// Whether each sister app is installed (ADR 0013), looked at anew: only a yes or no per
/// app, never a path.
#[tauri::command]
pub async fn family_apps(window: WebviewWindow) -> Result<Vec<FamilyAppView>, AppError> {
    hub_only(&window)?;
    tauri::async_runtime::spawn_blocking(|| family::views(family::data_local()))
        .await
        .map_err(|error| AppError::Task(error.to_string()))
}

/// Starts a sister app by the program its `install.json` names, checked again right before. A
/// second call for the same app within `family::MIN_PAUSE` does nothing (`FamilyGate`).
#[tauri::command]
pub async fn open_family_app(
    window: WebviewWindow,
    gate: State<'_, FamilyGate>,
    app: FamilyApp,
) -> Result<(), AppError> {
    hub_only(&window)?;
    if !gate.admit(app, Instant::now()) {
        return Ok(());
    }
    tauri::async_runtime::spawn_blocking(move || family::start(app, family::data_local()))
        .await
        .map_err(|error| AppError::Task(error.to_string()))??;
    Ok(())
}

/// Opens a sister app's product page, one of a fixed list, in the default browser; like
/// `open_family_app` at most once per app within `family::MIN_PAUSE`.
#[tauri::command]
pub async fn open_family_page(
    window: WebviewWindow,
    gate: State<'_, FamilyGate>,
    app: FamilyApp,
) -> Result<(), AppError> {
    hub_only(&window)?;
    if !gate.admit(app, Instant::now()) {
        return Ok(());
    }
    tauri::async_runtime::spawn_blocking(move || family::open_page(app))
        .await
        .map_err(|error| AppError::Task(error.to_string()))??;
    Ok(())
}

/// The state of the app's own updates (ADR 0014): whether this build updates itself, its version
/// and what the last check found. Changes arrive as `update-changed` with the same view.
#[tauri::command]
pub async fn update_status(app: AppHandle, window: WebviewWindow) -> Result<UpdateView, AppError> {
    hub_only(&window)?;
    Ok(updates::view(&app))
}

/// "Check for updates": asks the update server now and answers the state after it. A failure
/// is part of the state (`failed` with its code), not an error of the command.
#[tauri::command]
pub async fn check_update(app: AppHandle, window: WebviewWindow) -> Result<UpdateView, AppError> {
    hub_only(&window)?;
    updates::check_now(&app).await
}

/// "Install update": downloads the update found, checks its signature, lets every editor save
/// and starts the installer, which ends the app. Answers only when it did not happen.
#[tauri::command]
pub async fn install_update(app: AppHandle, window: WebviewWindow) -> Result<(), AppError> {
    hub_only(&window)?;
    updates::install(&app).await
}

/// "Third-party licenses" (ADR 0026): the text of `THIRD_PARTY_NOTICES.md` in the program's
/// resource folder, read only when the notes area asks. The window names no path.
#[tauri::command]
pub async fn third_party_notices(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<String, AppError> {
    hub_only(&window)?;
    let resources = app.path().resource_dir()?;
    let text = tauri::async_runtime::spawn_blocking(move || notices::read(&resources))
        .await
        .map_err(|error| AppError::Task(error.to_string()))??;
    Ok(text)
}

/// "Look for updates automatically", stored in `settings.json`; answers the stored state and
/// tells every window.
#[tauri::command]
pub async fn set_update_checks(
    app: AppHandle,
    window: WebviewWindow,
    settings: State<'_, SettingsStore>,
    enabled: bool,
) -> Result<bool, AppError> {
    hub_only(&window)?;
    let saved = settings.set_update_checks(enabled)?;
    announce_settings(&app);
    Ok(saved.update_checks)
}

// ---- Sending a note to Hangar (ADR 0020) --------------------------------------------------------

type Link<'a> = State<'a, Arc<HangarLink>>;

/// The notes area and the sticky notes (private and shared) may send to Hangar; the quick search
/// may not.
fn hub_or_sticky(window: &WebviewWindow) -> Result<(), AppError> {
    if window.label() == HUB_LABEL || windows::is_sticky(window.label()) {
        Ok(())
    } else {
        Err(AppError::NotAllowed)
    }
}

/// Whether Hangar is installed (ADR 0013), looked at anew: the menu offers "Send to Hangar" only
/// then. A yes or no, never a path.
#[tauri::command]
pub async fn hangar_installed(window: WebviewWindow, link: Link<'_>) -> Result<bool, AppError> {
    hub_or_sticky(&window)?;
    let link = Arc::clone(link.inner());
    tauri::async_runtime::spawn_blocking(move || link.installed())
        .await
        .map_err(|error| AppError::Task(error.to_string()))
}

/// Hangar's running agent sessions for the dialog (shells never), the active ones first: titles,
/// programs, the last part of a folder and states, never a path or a token. A Hangar without a
/// channel or without a valid proof is a status, not an error.
#[tauri::command]
pub async fn hangar_sessions(
    window: WebviewWindow,
    link: Link<'_>,
) -> Result<SessionsView, AppError> {
    hub_or_sticky(&window)?;
    let link = Arc::clone(link.inner());
    tauri::async_runtime::spawn_blocking(move || link.sessions())
        .await
        .map_err(|error| AppError::Task(error.to_string()))
}

/// Sends a note's saved text as a waiting card to `session`; the note's title names it there.
fn send_saved(
    link: &Arc<HangarLink>,
    service: &Arc<NotesService>,
    label: String,
    folder: NoteFolder,
    key: hangar_note_core::service::NoteKey,
    session: u64,
) -> impl std::future::Future<Output = Result<SendView, AppError>> {
    let link = Arc::clone(link);
    let service = Arc::clone(service);
    async move {
        let text = service.store().read_note(&folder, &key.id)?;
        let title = service.store().title(&folder, &key.id)?;
        tauri::async_runtime::spawn_blocking(move || link.send(&label, key, &text, &title, session))
            .await
            .map_err(|error| AppError::Task(error.to_string()))
    }
}

/// "Send to Hangar" in the notes area: the note `id` in `folder` as it is saved. A note on the
/// desktop lets its sticky note save first, so what goes out is what it shows.
#[tauri::command]
pub async fn send_note_to_hangar(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    link: Link<'_>,
    folder: NoteFolder,
    id: String,
    session: u64,
) -> Result<SendView, AppError> {
    hub_only(&window)?;
    let key = NotesService::key(&folder, &id)?;
    if service.meta().get(&key.scope, &key.id).open {
        let flushed = key.clone();
        tauri::async_runtime::spawn_blocking(move || {
            windows::flush_sticky(&app, &app.state::<Replies>(), &flushed)
        })
        .await
        .map_err(|error| AppError::Task(error.to_string()))??;
    }
    send_saved(
        link.inner(),
        service.inner(),
        window.label().to_owned(),
        folder,
        key,
        session,
    )
    .await
}

/// "Send to Hangar" in a sticky note: its own note, taken from the window's label, never from the
/// window's word.
#[tauri::command]
pub async fn send_sticky_to_hangar(
    window: WebviewWindow,
    service: Service<'_>,
    link: Link<'_>,
    session: u64,
) -> Result<SendView, AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    let folder = windows::folder_of(&service, &key)?;
    send_saved(
        link.inner(),
        service.inner(),
        window.label().to_owned(),
        folder,
        key,
        session,
    )
    .await
}

/// The notes with a card waiting in Hangar: every one for the notes area, a sticky note's own at
/// most for a sticky note (a shared one's by the note its desk entry names now).
#[tauri::command]
pub async fn hangar_waiting(
    app: AppHandle,
    window: WebviewWindow,
    link: Link<'_>,
) -> Result<Vec<WaitingNote>, AppError> {
    let waiting = link.waiting();
    if window.label() == HUB_LABEL {
        return Ok(waiting);
    }
    let (scope, id) = match windows::sticky_of(window.label()) {
        Some(key) => (key.scope, key.id),
        None => {
            crate::shared_desk::waiting_key(&app, window.label()).ok_or(AppError::NotAllowed)?
        }
    };
    Ok(waiting
        .into_iter()
        .filter(|note| note.folder_key == scope && note.id == id)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_notes_area_learns_this_project_from_the_status() {
        let project = PathBuf::from(if cfg!(windows) {
            r"C:\work\secret-project"
        } else {
            "/work/secret-project"
        });
        let status = |label: &str| {
            serde_json::to_value(status_view(
                label,
                Access::Writable,
                RootKind::Hangar,
                Some(project.clone()),
            ))
            .unwrap()
        };
        assert!(status(HUB_LABEL).to_string().contains("secret-project"));
        let sticky = status("note-general-00000000-0000-4000-8000-000000000001");
        assert_eq!(sticky["project"], serde_json::Value::Null);
        assert_eq!(sticky["projectKey"], serde_json::Value::Null);
    }

    /// The settings name a project folder, and a window hears the events of every other one if it
    /// likes (`settings_view.rs`): the change is announced without them, in one place.
    #[test]
    fn a_change_of_the_settings_is_announced_without_them() {
        let announce = "emit(windows::SETTINGS_CHANGED_EVENT, ())";
        let sources = [include_str!("commands.rs"), include_str!("locked.rs")];
        let uses: Vec<&str> = sources
            .iter()
            .flat_map(|source| source.lines())
            .filter(|line| line.contains("emit") && line.contains("SETTINGS_CHANGED_EVENT"))
            .filter(|line| !line.trim_start().starts_with("let announce"))
            .filter(|line| !line.contains(".filter("))
            .collect();
        assert_eq!(uses.len(), 1, "{uses:?}");
        assert!(uses[0].contains(announce), "{uses:?}");
    }

    #[test]
    fn a_window_learns_only_its_own_part_of_the_drive_sync() {
        let own = "00000000-0000-4000-8000-000000000001";
        let other = "00000000-0000-4000-8000-000000000002";
        let project = "0123456789abcdef0123456789abcdef";
        let view = DriveSyncView {
            folder_name: Some("secret-folder".to_owned()),
            synced: [
                (
                    GENERAL_KEY.to_owned(),
                    vec![own.to_owned(), other.to_owned()],
                ),
                (project.to_owned(), vec![other.to_owned()]),
            ]
            .into(),
            ..DriveSyncView::absent()
        };
        let sent = |label: &str| serde_json::to_value(drive_view_for(label, view.clone())).unwrap();
        assert_eq!(drive_view_for(HUB_LABEL, view.clone()), view);
        let sticky = sent(&format!("note-general-{own}"));
        assert_eq!(sticky["synced"], serde_json::json!({ GENERAL_KEY: [own] }));
        assert!(!sticky.to_string().contains("secret-folder"));
        // A note that is not synced has no entry at all.
        let waiting = sent(&format!("note-{project}-{own}"));
        assert_eq!(waiting["synced"], serde_json::json!({}));
        for label in ["shared-note-1", "locked-note-1", "search", "anything"] {
            assert_eq!(
                sent(label),
                serde_json::to_value(DriveSyncView::absent()).unwrap(),
                "{label}"
            );
        }
    }

    /// As for the settings: a window hears the events of every other one if it likes.
    #[test]
    fn a_change_of_the_drive_sync_is_announced_without_it() {
        let uses: Vec<&str> = include_str!("lib.rs")
            .lines()
            .filter(|line| line.contains("emit(windows::DRIVE_SYNC_CHANGED_EVENT"))
            .collect();
        assert_eq!(uses.len(), 1, "{uses:?}");
        assert!(
            uses[0].contains("DRIVE_SYNC_CHANGED_EVENT, ())"),
            "{uses:?}"
        );
    }

    /// ADR 0021: "This project" reaches the window with the scope key the shared notes commands
    /// take, never only as a path to hash there.
    #[test]
    fn the_project_key_is_the_scope_key_of_this_project() {
        assert_eq!(project_key(None), None);
        let project = PathBuf::from(if cfg!(windows) {
            r"C:\Projects\Demo Projekt"
        } else {
            "/projects/Demo Projekt"
        });
        let key = project_key(Some(&project)).unwrap();
        assert_eq!(key.len(), 32);
        assert_eq!(
            Some(key),
            hangar_note_core::notes::folder_key(&NoteFolder::at(&project)).ok()
        );
        assert_eq!(project_key(Some(std::path::Path::new("relative"))), None);
    }
}
