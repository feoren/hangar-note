//! Putting a note away until a day (ADR 0074) and the clean-up page (ADR 0073). The rules are the
//! core's; these commands belong to the notes area only.

use std::sync::Arc;

use hangar_note_core::capture::local_now;
use hangar_note_core::marks::Snooze;
use hangar_note_core::notes::NoteFolder;
use hangar_note_core::service::{CleanupScan, CleanupTarget, NotesService};
use tauri::{AppHandle, State, WebviewWindow};

use crate::commands::hub_only;
use crate::reminders;
use crate::windows::{notify_hub, AppError};

/// The most notes one call moves into the trash.
const MAX_CLEANUP_NOTES: usize = 100;

#[tauri::command]
pub async fn set_note_snooze(
    window: WebviewWindow,
    service: State<'_, Arc<NotesService>>,
    folder: NoteFolder,
    id: String,
    snooze: Option<Snooze>,
) -> Result<Option<Snooze>, AppError> {
    hub_only(&window)?;
    Ok(service.set_snooze(&folder, &id, snooze)?)
}

#[tauri::command]
pub async fn see_note_snooze(
    window: WebviewWindow,
    service: State<'_, Arc<NotesService>>,
    folder: NoteFolder,
    id: String,
) -> Result<(), AppError> {
    hub_only(&window)?;
    Ok(service.see_snooze(&folder, &id, &local_now().date())?)
}

#[tauri::command]
pub async fn cleanup_scan(
    window: WebviewWindow,
    service: State<'_, Arc<NotesService>>,
    folders: Vec<NoteFolder>,
) -> Result<CleanupScan, AppError> {
    hub_only(&window)?;
    let service = Arc::clone(service.inner());
    tauri::async_runtime::spawn_blocking(move || {
        Ok(service.cleanup_scan(&folders, &local_now().date())?)
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?
}

#[tauri::command]
pub async fn cleanup_cancel(
    window: WebviewWindow,
    service: State<'_, Arc<NotesService>>,
) -> Result<(), AppError> {
    hub_only(&window)?;
    service.cancel_cleanup();
    Ok(())
}

/// Moves the notes chosen on the page into the trash; a note changed since the page read it, or
/// on the desktop, stays.
#[tauri::command]
pub async fn cleanup_delete(
    app: AppHandle,
    window: WebviewWindow,
    service: State<'_, Arc<NotesService>>,
    notes: Vec<CleanupTarget>,
) -> Result<Vec<Option<&'static str>>, AppError> {
    hub_only(&window)?;
    if notes.len() > MAX_CLEANUP_NOTES {
        return Err(AppError::NotAllowed);
    }
    let service = Arc::clone(service.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let (codes, inbox) = service.cleanup_delete(&notes);
        if inbox {
            reminders::forget_inbox(&app);
        }
        reminders::wake(&app);
        notify_hub(&app);
        Ok(codes)
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?
}
