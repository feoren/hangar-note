//! Tauri commands of the shared project notes (ADR 0021, section "Commands"): thin wrappers that
//! check the calling window, resolve the scope key the window names to a working folder the
//! backend knows, and hand over to `hangar_note_core::vault`. Only the notes area calls them, by
//! the capability `shared-notes` and a label check in every command. The window never names a
//! path and never receives key material; the recovery code reaches it only from
//! `shared_prepare`, to be shown once. Git and the keychain are slow, so every command runs on a
//! blocking thread.
//!
//! The same commands serve team vaults (ADR 0022): the store opens and seals a team vault's notes
//! through Hangar's team routes and answers the same shapes, with `team` and `teamUnlocked` as
//! states, `oldKey` on notes and the team error codes. One set of commands keeps one capability,
//! one label check and one window flow for both kinds, which differ only below the store.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter as _, Manager as _, State, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt as _;
use zeroize::Zeroizing;

use crate::windows::{AppError, HUB_LABEL, NOTES_CHANGED_EVENT};
use hangar_note_core::history::HistoryStore;
use hangar_note_core::meta::NoteColor;
use hangar_note_core::notes::{self, NoteFolder, NotesError};
use hangar_note_core::requests::Requests;
use hangar_note_core::service::NotesService;
use hangar_note_core::to_hangar::team::TeamClient;
use hangar_note_core::vault::keychain;
use hangar_note_core::vault::looks;
use hangar_note_core::vault::moves::{self, MovedIn, MovedOut};
use hangar_note_core::vault::search::SharedHit;
use hangar_note_core::vault::versions::{self, SharedVersions, VersionText};
use hangar_note_core::vault::{
    SaveCode, Saved, SharedNote, SharedNoteRow, SharedNotes, SharedStatus, SharedTrashRow,
    TeamOverview, Unlock, CODE_FILE_EXTENSION, CODE_FILE_NAME, SHARED_CHANGED_EVENT,
};

type Shared<'a> = State<'a, Arc<SharedNotes>>;
type Service<'a> = State<'a, Arc<NotesService>>;

/// A copied recovery code is cleared from the clipboard after this, if it is still there
/// (Hangar's `CODE_CLIPBOARD_TTL`).
pub const CODE_CLIPBOARD_TTL: Duration = Duration::from_secs(60);
/// The filter name of the save dialog for the recovery code file.
const CODE_FILE_FILTER: &str = "Text";

fn hub_only(window: &WebviewWindow) -> Result<(), AppError> {
    if window.label() == HUB_LABEL {
        Ok(())
    } else {
        Err(AppError::NotAllowed)
    }
}

/// The working folder of a scope key: "This project" of the notes area, or a scope of the
/// private notes whose `folder.json` names a folder with that key. General has no repository;
/// any other key is refused as `invalid`.
pub(crate) fn folder_of(
    service: &NotesService,
    requests: &Requests,
    folder_key: &str,
) -> Result<PathBuf, AppError> {
    let unknown = || AppError::from(NotesError::InvalidFolder("unknown scope"));
    if folder_key == notes::GENERAL_KEY || !notes::is_folder_key(folder_key) {
        return Err(unknown());
    }
    if let Some(project) = requests.project() {
        if notes::folder_key(&NoteFolder::at(&project)).is_ok_and(|key| key == folder_key) {
            return Ok(project);
        }
    }
    service
        .store()
        .folder_for_key(folder_key)
        .and_then(|folder| folder.path)
        .ok_or_else(unknown)
}

/// The project folder the window names by its path, held to what [`folder_of`] allows: a valid
/// project path (`settings::valid_project`: absolute, bounded, no control characters) that is
/// "This project" or a scope whose `folder.json` names it. The answer is the path as the app
/// knows it, so nothing reads at a path only the window gave (ADR 0027).
pub(crate) fn project_folder(
    service: &NotesService,
    requests: &Requests,
    folder: &NoteFolder,
) -> Result<NoteFolder, AppError> {
    let unknown = || AppError::from(NotesError::InvalidFolder("unknown scope"));
    let path = folder.path.as_deref().ok_or_else(unknown)?;
    if !hangar_note_core::settings::valid_project(path) {
        return Err(unknown());
    }
    let key = notes::folder_key(folder).map_err(|_| unknown())?;
    folder_of(service, requests, &key).map(NoteFolder::at)
}

/// The window check and the folder, then `work` on a blocking thread.
async fn run<T, F>(
    window: &WebviewWindow,
    service: &Service<'_>,
    requests: &State<'_, Requests>,
    shared: &Shared<'_>,
    folder_key: &str,
    work: F,
) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce(&SharedNotes, &NotesService, PathBuf) -> Result<T, AppError> + Send + 'static,
{
    hub_only(window)?;
    let folder = folder_of(service, requests, folder_key)?;
    let shared = Arc::clone(shared.inner());
    let service = Arc::clone(service.inner());
    tauri::async_runtime::spawn_blocking(move || work(&shared, &service, folder))
        .await
        .map_err(|error| AppError::Task(error.to_string()))?
}

/// The state of a project's shared notes. Open, the shared notes it left on the desktop come back
/// (`shared_desk::reopen`); otherwise its sticky notes hear of it and show their line.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn shared_status(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    label: String,
    untitled: String,
) -> Result<SharedStatus, AppError> {
    let status = run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, _, f| Ok(s.status(&f, &label, &untitled)?),
    )
    .await?;
    if let Ok(folder) = folder_of(&service, &requests, &folder_key) {
        crate::shared_desk::after_status(&app, &folder_key, folder, &status);
    }
    Ok(status)
}

/// The "Team" level's view of one project folder (ADR 0022, "Team level"): whether its shared
/// notes are a team's and, open through Hangar, their rows. It only reads
/// (`SharedNotes::team_overview`): no conflict resolved, no note sealed, no keychain, neither
/// watched nor searchable. It takes no `AppHandle`, so it brings no sticky note back onto the
/// desktop and tells no window anything, unlike `shared_status`.
#[tauri::command]
pub async fn shared_team_overview(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    untitled: String,
) -> Result<TeamOverview, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, n, f| Ok(s.team_overview(n.meta(), &f, &untitled)?),
    )
    .await
}

/// The "Team" level shows a team's folder (`true`) or no longer: Hangar's `events` poll then
/// follows the team state for as long as it shows and the notes area is shown
/// (`TeamClient::level_shown`), not only for a minute after the level's last question.
#[tauri::command]
pub fn shared_team_level(
    window: WebviewWindow,
    team: State<'_, Arc<TeamClient>>,
    shown: bool,
) -> Result<(), AppError> {
    hub_only(&window)?;
    team.level_shown(shown);
    Ok(())
}

/// The recovery code of a new setup, to be shown once (the same code while the setup waits).
#[tauri::command]
pub async fn shared_prepare(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
) -> Result<String, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        |s, _, f| Ok(s.prepare(&f)?.to_string()),
    )
    .await
}

#[tauri::command]
pub async fn shared_cancel(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
) -> Result<(), AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        |s, _, f| Ok(s.cancel(&f)?),
    )
    .await
}

/// Puts the waiting setup's code on the clipboard (marked for clipboard managers to leave out
/// of their history) and clears it after [`CODE_CLIPBOARD_TTL`] if it still holds the code.
#[tauri::command]
pub async fn shared_copy_code(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
) -> Result<(), AppError> {
    let code = run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        |s, _, f| Ok(s.pending_code(&f)?),
    )
    .await?;
    app.clipboard()
        .write_secret(code.as_str())
        .map_err(|error| AppError::Clipboard(error.to_string()))?;
    if let Some(copied) = app.try_state::<CopiedCode>() {
        copied.set(code.clone());
    }
    let spawned = std::thread::Builder::new()
        .name("clear-recovery-code".into())
        .spawn(move || {
            std::thread::sleep(CODE_CLIPBOARD_TTL);
            let still = app
                .try_state::<CopiedCode>()
                .and_then(|copied| copied.take_if(&code));
            if still.is_some() {
                clear_if_holds(&app, &code);
            }
        });
    if spawned.is_err() {
        eprintln!("hangar-note: the copied recovery code will not be cleared from the clipboard");
    }
    Ok(())
}

/// "Save as file": the backend's save dialog, then the code with `heading` above it, refused
/// inside any Git repository.
#[tauri::command]
pub async fn shared_save_code(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    heading: String,
) -> Result<SaveCode, AppError> {
    use tauri_plugin_dialog::DialogExt as _;
    hub_only(&window)?;
    let folder = folder_of(&service, &requests, &folder_key)?;
    let chosen = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_parent(&window)
            .set_file_name(CODE_FILE_NAME)
            .add_filter(CODE_FILE_FILTER, &[CODE_FILE_EXTENSION])
            .blocking_save_file()
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?;
    let Some(chosen) = chosen else {
        return Ok(SaveCode::Cancelled);
    };
    let path = chosen
        .into_path()
        .map_err(|_| hangar_note_core::export::ExportError::NotAPath)?;
    let shared = Arc::clone(shared.inner());
    tauri::async_runtime::spawn_blocking(move || {
        Ok(shared.save_code_file(&folder, &path, &heading)?)
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?
}

#[tauri::command]
pub async fn shared_enable(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    label: String,
    untitled: String,
) -> Result<SharedStatus, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, _, f| Ok(s.enable(&f, &label, &untitled)?),
    )
    .await
}

/// The person's yes to the vault `vault` a status showed as `changed`: it becomes this
/// repository's, and the answer is its status now.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn shared_accept(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    vault: String,
    label: String,
    untitled: String,
) -> Result<SharedStatus, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, _, f| Ok(s.accept(&f, &vault, &label, &untitled)?),
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn shared_unlock(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    code: String,
    label: String,
    untitled: String,
) -> Result<Unlock, AppError> {
    let code = Zeroizing::new(code);
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, _, f| Ok(s.unlock(&f, &code, &label, &untitled)?),
    )
    .await
}

#[tauri::command]
pub async fn shared_list(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
) -> Result<Vec<SharedNoteRow>, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        |s, n, f| Ok(looks::list(s, n.meta(), &f)?),
    )
    .await
}

#[tauri::command]
pub async fn shared_read(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    id: String,
) -> Result<SharedNote, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, _, f| Ok(s.read(&f, &id)?),
    )
    .await
}

#[tauri::command]
pub async fn shared_create(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    title: String,
) -> Result<SharedNote, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, _, f| Ok(s.create(&f, &title)?),
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn shared_save(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    id: String,
    text: String,
    version: String,
    label: String,
) -> Result<Saved, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, n, f| Ok(looks::save(s, n.meta(), &f, &id, &text, &version, &label)?),
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn shared_rename(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    id: String,
    title: String,
    version: String,
) -> Result<String, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, _, f| Ok(s.rename(&f, &id, &title, &version)?),
    )
    .await
}

#[tauri::command]
pub async fn shared_delete(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    id: String,
    version: String,
) -> Result<(), AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, _, f| Ok(s.delete(&f, &id, &version)?),
    )
    .await
}

#[tauri::command]
pub async fn shared_trash(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
) -> Result<Vec<SharedTrashRow>, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        |s, n, f| Ok(looks::list_trash(s, n.meta(), &f)?),
    )
    .await
}

#[tauri::command]
pub async fn shared_restore(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    id: String,
) -> Result<String, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, n, f| Ok(looks::restore(s, n.meta(), &f, &id)?),
    )
    .await
}

/// A private note of the scope into its shared notes; the private list changes, so the notes
/// area hears `notes-changed`.
#[tauri::command]
pub async fn shared_move_in(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    id: String,
) -> Result<MovedIn, AppError> {
    let moved = run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, n, f| Ok(moves::move_to_shared(n, s, &f, &id)?),
    )
    .await?;
    let _ = app.emit_to(HUB_LABEL, NOTES_CHANGED_EVENT, ());
    Ok(moved)
}

/// A shared note of the scope into its private notes.
#[tauri::command]
pub async fn shared_move_out(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    id: String,
) -> Result<MovedOut, AppError> {
    let moved = run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, n, f| Ok(moves::move_to_private(n, s, &f, &id)?),
    )
    .await?;
    let _ = app.emit_to(HUB_LABEL, NOTES_CHANGED_EVENT, ());
    Ok(moved)
}

/// Gives a shared note one of the eight colors, kept in Hangar Note's `meta.json` under its vault
/// (`vault::looks`), never in the repository. Answers the color as written.
#[tauri::command]
pub async fn shared_set_color(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    id: String,
    color: NoteColor,
) -> Result<NoteColor, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, n, f| Ok(looks::set_color(s, n.meta(), &f, &id, color)?),
    )
    .await
}

/// The earlier versions of a shared note with its text now (ADR 0023): kept sealed, opened in
/// memory (a solo vault with the ring of this run, never the keychain; a team vault through
/// Hangar's `team/open`).
#[tauri::command]
pub async fn shared_versions(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    id: String,
) -> Result<SharedVersions, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, n, f| Ok(versions::list(s, n.meta(), &f, &id)?),
    )
    .await
}

/// One earlier version of a shared note, opened in memory for its read-only preview.
#[tauri::command]
pub async fn shared_read_version(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    id: String,
    version: String,
) -> Result<VersionText, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, _, f| Ok(versions::read(s, &f, &id, &version)?),
    )
    .await
}

/// Brings an earlier version of a shared note back, only while the note is still at `expected`;
/// the text now is kept as a version first. Answers the note as it is afterwards.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn shared_restore_version(
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    id: String,
    version: String,
    expected: String,
) -> Result<SharedNote, AppError> {
    run(
        &window,
        &service,
        &requests,
        &shared,
        &folder_key,
        move |s, n, f| {
            Ok(versions::restore(
                s,
                n.meta(),
                &f,
                &id,
                &version,
                &expected,
            )?)
        },
    )
    .await
}

/// The shared notes of the projects opened in this run that match `query` (`vault::search`):
/// title hits first, then the newest, at most 50; scope keys and project names, never a path.
#[tauri::command]
pub async fn shared_search(
    app: AppHandle,
    window: WebviewWindow,
    query: String,
) -> Result<Vec<SharedHit>, AppError> {
    hub_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || search_hits(&app, &query, usize::MAX))
        .await
        .map_err(|error| AppError::Task(error.to_string()))
}

/// The shared hits of `query`, at most `limit`, for the notes area and the quick search (which
/// shows no more than `quick_search::QUICK_HITS`): only projects whose scope key still names the
/// same folder here (`folder_of`). Reads files and opens notes, so not on the main thread.
pub fn search_hits<R: tauri::Runtime>(
    app: &AppHandle<R>,
    query: &str,
    limit: usize,
) -> Vec<SharedHit> {
    let (Some(shared), Some(service), Some(requests)) = (
        app.try_state::<Arc<SharedNotes>>(),
        app.try_state::<Arc<NotesService>>(),
        app.try_state::<Requests>(),
    ) else {
        return Vec::new();
    };
    let mut hits = shared.search(query, service.meta(), |key| {
        folder_of(&service, &requests, key).ok()
    });
    hits.truncate(limit);
    hits
}

/// The folder and id of a shared hit the quick search opens, checked again: the scope key must
/// name a folder here whose shared notes are open in this run, and the note must be there.
pub fn search_target<R: tauri::Runtime>(
    app: &AppHandle<R>,
    folder_key: &str,
    id: &str,
) -> Result<(PathBuf, String), AppError> {
    let (Some(shared), Some(service), Some(requests)) = (
        app.try_state::<Arc<SharedNotes>>(),
        app.try_state::<Arc<NotesService>>(),
        app.try_state::<Requests>(),
    ) else {
        return Err(AppError::NotAllowed);
    };
    let folder = folder_of(&service, &requests, folder_key)?;
    let id = shared.search_target(folder_key, &folder, id)?;
    Ok((folder, id))
}

/// The payload of [`SHARED_CHANGED_EVENT`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedChanged {
    pub folder_key: String,
}

/// One poll of the shown projects' shared notes: the notes area hears `shared-changed` with the
/// scope key of each one another program changed (debounced, own writes left out), and that
/// project's shared sticky notes `shared-sticky-changed`. Called from
/// the notes watcher's thread once per poll interval.
pub fn notify_outside<R: tauri::Runtime>(app: &AppHandle<R>) {
    let Some(shared) = app.try_state::<Arc<SharedNotes>>() else {
        return;
    };
    for folder_key in shared.poll_changes() {
        crate::shared_desk::tell_stickies(app, Some(&folder_key));
        let _ = app.emit_to(
            HUB_LABEL,
            SHARED_CHANGED_EVENT,
            SharedChanged { folder_key },
        );
    }
}

/// The store of the shared notes for the app's setup: Hangar's keychain entry in a release
/// build; a debug build keeps the key rings in memory unless `HANGAR_NOTE_REAL_KEYCHAIN=1` is set
/// (security review N6), so no development or test run writes into the person's keychain. Earlier
/// versions go into `history`, the private notes' tree (ADR 0023). `hangar_dir` is Hangar's data
/// folder, whose records of the vaults it knew as a team's are honored, only read.
pub fn open_store(
    data_dir: &std::path::Path,
    team: Arc<TeamClient>,
    history: Arc<HistoryStore>,
    hangar_dir: Option<std::path::PathBuf>,
) -> Arc<SharedNotes> {
    let real = keychain::use_os_keychain(
        cfg!(debug_assertions),
        std::env::var_os(keychain::REAL_KEYCHAIN_ENV).as_deref(),
    );
    let keys: Arc<dyn keychain::KeyStore> = if real {
        Arc::new(keychain::OsKeyStore)
    } else {
        Arc::new(keychain::MemoryKeyStore::default())
    };
    Arc::new(
        SharedNotes::new(data_dir, keys)
            .with_team(team)
            .with_history(history)
            .with_hangar_dir(hangar_dir),
    )
}

/// Registers the store, the client of Hangar's team routes (which the Hangar link's poll serves
/// too, `hangar::start`), the memory of a copied recovery code and the desk of the shared sticky
/// notes (`vault::desk`) with the app.
pub fn manage<R: tauri::Runtime>(
    app: &tauri::App<R>,
    data_dir: &std::path::Path,
    history: Arc<HistoryStore>,
) {
    let hangar_dir = crate::hangar::hangar_dir();
    let team = Arc::new(TeamClient::new(hangar_dir.clone()));
    app.manage(open_store(data_dir, team.clone(), history, hangar_dir));
    app.manage(team);
    app.manage(CopiedCode::default());
    app.manage(hangar_note_core::vault::desk::Desk::default());
}

/// The recovery code last copied, until the clipboard is cleared of it: after
/// [`CODE_CLIPBOARD_TTL`], or when the app ends (security review N8). Wiped when dropped.
#[derive(Default)]
pub struct CopiedCode(std::sync::Mutex<Option<Zeroizing<String>>>);

impl CopiedCode {
    fn set(&self, code: Zeroizing<String>) {
        *hangar_note_core::fsio::lock(&self.0) = Some(code);
    }

    /// The copied code, taken out, but only while it is still `code` (a later copy keeps its own
    /// time).
    fn take_if(&self, code: &str) -> Option<Zeroizing<String>> {
        let mut slot = hangar_note_core::fsio::lock(&self.0);
        if slot.as_ref().is_some_and(|held| held.as_str() == code) {
            slot.take()
        } else {
            None
        }
    }

    fn take(&self) -> Option<Zeroizing<String>> {
        hangar_note_core::fsio::lock(&self.0).take()
    }
}

/// Whether the clipboard's text is still the copied code.
fn holds_code(clipboard: &str, code: &str) -> bool {
    clipboard.trim() == code
}

fn clear_if_holds<R: tauri::Runtime>(app: &AppHandle<R>, code: &str) {
    let now = app.clipboard().read_text().ok().map(Zeroizing::new);
    if now.is_some_and(|now| holds_code(&now, code)) {
        let _ = app.clipboard().clear();
    }
}

/// When the app ends: a recovery code still on the clipboard is cleared.
pub fn clear_copied_code<R: tauri::Runtime>(app: &AppHandle<R>) {
    if let Some(copied) = app.try_state::<CopiedCode>() {
        if let Some(code) = copied.take() {
            clear_if_holds(app, &code);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_change_event_names_the_scope_key_only() {
        let payload = serde_json::to_value(SharedChanged {
            folder_key: "0123456789abcdef0123456789abcdef".to_owned(),
        })
        .unwrap();
        assert_eq!(
            payload,
            serde_json::json!({ "folderKey": "0123456789abcdef0123456789abcdef" })
        );
        assert_eq!(SHARED_CHANGED_EVENT, "shared-changed");
    }

    /// ADR 0022, "Team level": the overview command reaches no window. It takes no `AppHandle`,
    /// so it can neither bring a sticky note back (`shared_desk::after_status`) nor emit an event,
    /// and it asks the store for the read-only overview, never for a status.
    #[test]
    fn the_team_overview_command_reaches_no_window() {
        let source = include_str!("shared.rs");
        let start = source
            .find("pub async fn shared_team_overview(")
            .expect("the command");
        let rest = &source[start..];
        let body = &rest[..rest.find("\n}\n").expect("its end")];
        for word in [
            "AppHandle",
            "shared_desk",
            "emit",
            "after_status",
            ".status(",
        ] {
            assert!(!body.contains(word), "{word}");
        }
        assert!(body.contains(".team_overview("));
    }

    /// Security review N1 of ADR 0027: the branch commands read only at "This project" or at a
    /// project the notes folder knows, never at any path the window names.
    #[test]
    fn a_branch_is_read_only_in_a_project_the_app_knows() {
        use std::sync::atomic::AtomicBool;
        let dir = hangar_note_core::test_support::TempDir::new("shared-project-folder");
        let store = hangar_note_core::notes::NotesStore::new(
            &dir.path().join("notes"),
            Arc::new(AtomicBool::new(true)),
        );
        let meta = hangar_note_core::meta::MetaStore::open(
            &dir.path().join("meta.json"),
            hangar_note_core::meta::MetaWrites::Allowed,
        );
        let categories = hangar_note_core::categories::CategoryStore::open(
            &dir.path().join("categories.json"),
            hangar_note_core::meta::MetaWrites::Allowed,
        );
        let (marks, templates) = hangar_note_core::test_support::own_stores(dir.path());
        let service = NotesService::new(store, meta, categories, marks, templates);
        let requests = Requests::default();
        let known = dir.path().join("known");
        let hangar = dir.path().join("from-hangar");
        let stranger = dir.path().join("stranger");
        for folder in [&known, &hangar, &stranger] {
            std::fs::create_dir_all(folder).unwrap();
        }
        service
            .store()
            .create_note(&NoteFolder::at(&known), "Note")
            .unwrap();
        assert!(requests.set_project(hangar.clone()));

        let allowed = |path: &std::path::Path| {
            project_folder(&service, &requests, &NoteFolder::at(path)).map(|f| f.path)
        };
        assert_eq!(allowed(&known).unwrap(), Some(known.clone()));
        assert_eq!(allowed(&hangar).unwrap(), Some(hangar.clone()));
        assert!(allowed(&stranger).is_err());
        assert!(allowed(std::path::Path::new("relative")).is_err());
        assert!(allowed(&dir.path().join("known\nx")).is_err());
        assert!(allowed(&dir.path().join("x".repeat(5000))).is_err());
        assert!(project_folder(&service, &requests, &NoteFolder { path: None }).is_err());
    }

    #[test]
    fn only_the_copied_code_itself_is_cleared() {
        assert!(holds_code("N289-34MK\r\n", "N289-34MK"));
        assert!(!holds_code("something else", "N289-34MK"));
        let copied = CopiedCode::default();
        copied.set(Zeroizing::new("first".to_owned()));
        copied.set(Zeroizing::new("second".to_owned()));
        // The timer of the first copy finds a later one and leaves it for its own timer.
        assert!(copied.take_if("first").is_none());
        assert_eq!(
            copied.take_if("second").as_deref().map(String::as_str),
            Some("second")
        );
        assert!(copied.take().is_none());
    }
}
