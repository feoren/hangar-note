//! Splitting and merging notes (ADR 0075) for the notes area. The rules and the order of the
//! writes live in the core (`service/restructure.rs`).

use std::sync::Arc;

use hangar_note_core::notes::NoteFolder;
use hangar_note_core::service::{MergeSource, Merged, NotesService, Split};
use tauri::{State, WebviewWindow};

use crate::commands::hub_only;
use crate::windows::AppError;

type Service<'a> = State<'a, Arc<NotesService>>;

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| AppError::Task(error.to_string()))?
}

/// Moves a part of a note into a new note beside it, leaving a link.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn split_note(
    window: WebviewWindow,
    service: Service<'_>,
    folder: NoteFolder,
    id: String,
    expected: String,
    before: String,
    moved: String,
    after: String,
    title: String,
    fallback: String,
) -> Result<Split, AppError> {
    hub_only(&window)?;
    let service = Arc::clone(service.inner());
    blocking(move || {
        Ok(service.split_note(
            &folder, &id, &expected, &before, &moved, &after, &title, &fallback,
        )?)
    })
    .await
}

/// Merges notes into a new one; the sources go into the trash. Reads many notes for the links.
#[tauri::command]
pub async fn merge_notes(
    window: WebviewWindow,
    service: Service<'_>,
    sources: Vec<MergeSource>,
    title: String,
    fallback: String,
) -> Result<Merged, AppError> {
    hub_only(&window)?;
    let service = Arc::clone(service.inner());
    blocking(move || Ok(service.merge_notes(&sources, &title, &fallback)?)).await
}

/// "Undo" of a split or a merge, named by the number its answer held.
#[tauri::command]
pub async fn undo_restructure(
    window: WebviewWindow,
    service: Service<'_>,
    undo: u64,
) -> Result<usize, AppError> {
    hub_only(&window)?;
    let service = Arc::clone(service.inner());
    blocking(move || Ok(service.undo_restructure(undo)?)).await
}
