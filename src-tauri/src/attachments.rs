//! Attached files of private notes (ADR 0065): the commands the notes area and a sticky note use.
//! The rules are the core's (`hangar_note_core::attachments`). A window only ever names a note's
//! scope (a sticky note's is taken from its label), the address the note links, and the bytes it
//! was given by a drop; files to copy are chosen in the backend's own dialog.

use std::path::PathBuf;
use std::sync::Arc;

use hangar_note_core::attachments::{
    self, Attached, FileAction, FileInfo, FileWish, MAX_FILE_BYTES,
};
use hangar_note_core::desktop;
use hangar_note_core::notes::NoteFolder;
use hangar_note_core::service::NotesService;
use serde::Serialize;
use tauri::ipc::{Channel, InvokeBody, Request};
use tauri::{AppHandle, State, WebviewWindow};

use crate::image_gate::ImageGate;
use crate::windows::{self, AppError, HUB_LABEL};

/// Files one dialog takes at most.
const MAX_PICKED: usize = 20;
/// From this size on, copying is said to take a moment, as `LARGE_FILE_BYTES` in noteFiles.ts.
const LARGE_BYTES: u64 = 10 * 1024 * 1024;
/// Headers of a drop's raw request, percent encoded.
const NAME_HEADER: &str = "x-name";
const FOLDER_HEADER: &str = "x-folder";

type Service<'a> = State<'a, Arc<NotesService>>;

/// What the dialog's files made: the ones attached, and why the first other one was not.
#[derive(Debug, Serialize)]
pub struct Picked {
    files: Vec<Attached>,
    failed: Option<&'static str>,
}

fn hub_only(window: &WebviewWindow) -> Result<(), AppError> {
    if window.label() == HUB_LABEL {
        Ok(())
    } else {
        Err(AppError::NotAllowed)
    }
}

fn sticky_folder(window: &WebviewWindow, service: &NotesService) -> Result<NoteFolder, AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    windows::folder_of(service, &key)
}

fn header(request: &Request<'_>, name: &str) -> Result<String, AppError> {
    request
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .and_then(attachments::decode_component)
        .ok_or(AppError::NotAllowed)
}

/// The bytes of a drop: the request's raw body, checked against the limit, not yet copied.
fn dropped<'a>(request: &'a Request<'_>) -> Result<&'a [u8], AppError> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(AppError::NotAllowed);
    };
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(attachments::AttachError::TooLarge.into());
    }
    Ok(bytes)
}

async fn store(
    gate: &ImageGate,
    service: &Arc<NotesService>,
    folder: NoteFolder,
    name: String,
    bytes: &[u8],
) -> Result<Attached, AppError> {
    let service = Arc::clone(service);
    Ok(gate
        .run_taking(
            || bytes.to_vec(),
            move |bytes| attachments::add_bytes(service.store(), &folder, &name, &bytes),
        )
        .await??)
}

/// A file dropped into a note of the folder the header names.
#[tauri::command]
pub async fn add_note_file(
    window: WebviewWindow,
    service: Service<'_>,
    gate: State<'_, ImageGate>,
    request: Request<'_>,
) -> Result<Attached, AppError> {
    hub_only(&window)?;
    let folder: NoteFolder = serde_json::from_str(&header(&request, FOLDER_HEADER)?)
        .map_err(|_| AppError::NotAllowed)?;
    let name = header(&request, NAME_HEADER)?;
    store(&gate, service.inner(), folder, name, dropped(&request)?).await
}

/// `add_note_file` for a sticky note; the scope is the one of its window.
#[tauri::command]
pub async fn add_sticky_file(
    window: WebviewWindow,
    service: Service<'_>,
    gate: State<'_, ImageGate>,
    request: Request<'_>,
) -> Result<Attached, AppError> {
    let folder = sticky_folder(&window, &service)?;
    let name = header(&request, NAME_HEADER)?;
    store(&gate, service.inner(), folder, name, dropped(&request)?).await
}

/// The system's file dialog, opened by the backend, and a copy of each chosen file.
async fn pick(
    app: AppHandle,
    window: WebviewWindow,
    gate: &ImageGate,
    service: &Arc<NotesService>,
    folder: NoteFolder,
    copying: Channel<bool>,
) -> Result<Picked, AppError> {
    use tauri_plugin_dialog::DialogExt as _;
    let chosen = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_parent(&window)
            .blocking_pick_files()
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?;
    let paths: Vec<PathBuf> = chosen
        .unwrap_or_default()
        .into_iter()
        .filter_map(|file| file.into_path().ok())
        .collect();
    if !paths.is_empty() {
        // Whether copying takes long enough to be said; the window also waits for it from now on.
        let size: u64 = paths
            .iter()
            .take(MAX_PICKED)
            .filter_map(|path| std::fs::metadata(path).ok())
            .map(|meta| meta.len())
            .sum();
        let _ = copying.send(size >= LARGE_BYTES);
    }
    let service = Arc::clone(service);
    gate.run(move || {
        let mut picked = Picked {
            files: Vec::new(),
            failed: None,
        };
        for (position, path) in paths.iter().enumerate() {
            let added = if position < MAX_PICKED {
                attachments::add_path(service.store(), &folder, path)
            } else {
                Err(attachments::AttachError::TooMany)
            };
            match added {
                Ok(file) => picked.files.push(file),
                Err(error) => {
                    eprintln!("hangar-note: a file was not attached: {}", error.code());
                    picked.failed.get_or_insert(error.code());
                }
            }
        }
        picked
    })
    .await
}

#[tauri::command]
pub async fn pick_note_files(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    gate: State<'_, ImageGate>,
    folder: NoteFolder,
    copying: Channel<bool>,
) -> Result<Picked, AppError> {
    hub_only(&window)?;
    pick(app, window, &gate, service.inner(), folder, copying).await
}

#[tauri::command]
pub async fn pick_sticky_files(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    gate: State<'_, ImageGate>,
    copying: Channel<bool>,
) -> Result<Picked, AppError> {
    let folder = sticky_folder(&window, &service)?;
    pick(app, window, &gate, service.inner(), folder, copying).await
}

async fn info(
    service: &Arc<NotesService>,
    folder: NoteFolder,
    address: String,
) -> Result<FileInfo, AppError> {
    let service = Arc::clone(service);
    tauri::async_runtime::spawn_blocking(move || {
        attachments::info(service.store(), &folder, &address)
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?
    .map_err(AppError::from)
}

/// Name, size and action of a file a note of `folder` links as `address`, for its card.
#[tauri::command]
pub async fn read_note_file(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    address: String,
) -> Result<FileInfo, AppError> {
    hub_only(&window)?;
    info(service.inner(), folder, address).await
}

#[tauri::command]
pub async fn read_sticky_file(
    window: WebviewWindow,
    service: Service<'_>,
    address: String,
) -> Result<FileInfo, AppError> {
    let folder = sticky_folder(&window, &service)?;
    info(service.inner(), folder, address).await
}

/// A click on a card or one of the buttons about it (`wish`): an allowed type opens in its
/// program, everything else is shown in its folder. The path comes from the store only; nothing is started through a shell.
async fn open(
    gate: &ImageGate,
    service: &Arc<NotesService>,
    folder: NoteFolder,
    address: String,
    wish: FileWish,
) -> Result<FileAction, AppError> {
    let service = Arc::clone(service);
    gate.run(move || {
        // `checked` lives until the program has the file: nobody can swap it in between.
        let checked = attachments::checked_path(service.store(), &folder, &address, wish)?;
        match checked.action {
            FileAction::Open => desktop::open_file(&checked.path),
            FileAction::Show => desktop::reveal(&checked.path),
        }
        .map_err(|error| {
            eprintln!("hangar-note: an attached file was not opened: {error}");
            attachments::AttachError::Missing
        })?;
        Ok::<_, attachments::AttachError>(checked.action)
    })
    .await?
    .map_err(AppError::from)
}

#[tauri::command]
pub async fn open_note_file(
    window: WebviewWindow,
    service: Service<'_>,
    gate: State<'_, ImageGate>,
    folder: NoteFolder,
    address: String,
    wish: FileWish,
) -> Result<FileAction, AppError> {
    hub_only(&window)?;
    open(&gate, service.inner(), folder, address, wish).await
}

#[tauri::command]
pub async fn open_sticky_file(
    window: WebviewWindow,
    service: Service<'_>,
    gate: State<'_, ImageGate>,
    address: String,
    wish: FileWish,
) -> Result<FileAction, AppError> {
    let folder = sticky_folder(&window, &service)?;
    open(&gate, service.inner(), folder, address, wish).await
}
