//! Local dictation (ADR 0049): the microphone, whisper.cpp, the download and the commands. State
//! and rules are the core's (`hangar_note_core::dictation`). Every command acts for the window
//! that calls it: a window can neither end another window's recording nor read its text.

pub mod capture;
pub mod download;
pub mod whisper;

use std::path::Path;
use std::sync::Arc;

use hangar_note_core::dictation::model::{self, ModelId};
use hangar_note_core::dictation::prefs::{DictationPrefs, PrefsStore};
use hangar_note_core::dictation::{
    DictationError, DictationService, DictationStatus, Notice, Outcome,
};
use tauri::{AppHandle, Emitter as _, Manager as _, State, WebviewWindow, Window, WindowEvent};

use crate::windows::{self, HUB_LABEL};
use hangar_note_core::replies::Replies;

/// Download or models changed: the settings read `dictation_status` again.
pub const STATUS_EVENT: &str = "dictation-status";
/// An outcome waits for the window: it reads `dictation_take`. No payload: a listener in another
/// window could hear an event, so no text travels in one.
pub const OUTCOME_EVENT: &str = "dictation-outcome";
/// The window's recording has ended and is being recognized; the recording's id.
pub const STOPPED_EVENT: &str = "dictation-stopped";
/// The input level, one number from 0 to 1.
pub const LEVEL_EVENT: &str = "dictation-level";
/// The choices changed; every window reads them again.
pub const PREFS_EVENT: &str = "dictation-prefs-changed";

/// How long quitting and the like wait for a window that is still dictating: recognition has
/// its own limit, this is above it.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(75);

/// Test seam of debug builds: the folder that stands for Hangar's models.
const HANGAR_MODELS_ENV: &str = "HANGAR_NOTE_HANGAR_MODELS";

/// Sets up the service and the stored choices. `isolated`: the data folder is not the real one.
pub fn manage(app: &tauri::App, data_dir: &Path, isolated: bool) {
    let given = cfg!(debug_assertions)
        .then(|| std::env::var_os(HANGAR_MODELS_ENV))
        .flatten()
        .map(Into::into);
    let hangar = model::shared_dir(app.path().local_data_dir().ok().as_deref(), isolated, given);
    let handle = app.handle().clone();
    app.manage(DictationService::new(
        data_dir.join("models"),
        hangar,
        Arc::new(capture::CpalSource),
        Arc::new(whisper::Whisper),
        Arc::new(move |notice| tell(&handle, notice)),
    ));
    app.manage(PrefsStore::new(data_dir));
    // "Quit", "Back to the list" and the rest ask a window to save: one that is dictating is
    // waited for.
    let busy = app.state::<DictationService>().inner().clone();
    let replies = app.state::<Replies>();
    replies.be_patient(PATIENCE, move |label| busy.busy_for(label));
    // A view that hangs never takes its text: ending its window is refused once.
    let waiting = app.state::<DictationService>().inner().clone();
    replies.guard_texts(move |label| waiting.holds_text(label));
}

fn tell(app: &AppHandle, notice: Notice) {
    let sent = match notice {
        Notice::Status => app.emit_to(HUB_LABEL, STATUS_EVENT, ()),
        Notice::Outcome(window) => app.emit_to(window.as_str(), OUTCOME_EVENT, ()),
        Notice::Stopped(window, id) => app.emit_to(window.as_str(), STOPPED_EVENT, id),
        Notice::Level(window, level) => app.emit_to(window.as_str(), LEVEL_EVENT, level),
    };
    if let Err(error) = sent {
        eprintln!("hangar-note: dictation event not sent: {error}");
    }
}

/// A closed window takes its recording with it: the microphone closes, nothing is kept. A window
/// that loses the focus ends its recording, which is recognized: no microphone stays open in a
/// window that was left, whatever its view does.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    let Some(service) = window.try_state::<DictationService>() else {
        return;
    };
    let end: fn(&DictationService, &str) = match event {
        WindowEvent::Destroyed => DictationService::cancel,
        WindowEvent::Focused(false) => DictationService::stop,
        _ => return,
    };
    let service = service.inner().clone();
    let label = window.label().to_owned();
    // Closing a device may take a moment; not on the event loop.
    let spawned = std::thread::Builder::new()
        .name("dictation-window".to_owned())
        .spawn(move || end(&service, &label));
    if let Err(error) = spawned {
        eprintln!("hangar-note: dictation not ended with its window: {error}");
    }
}

/// The windows with a note to dictate into; a locked note on the desktop has no dictation.
fn note_window(label: &str) -> bool {
    label == HUB_LABEL
        || windows::sticky_of(label).is_some()
        || hangar_note_core::vault::desk::is_label(label)
}

fn caller(window: &WebviewWindow) -> Result<&str, DictationError> {
    let label = window.label();
    note_window(label)
        .then_some(label)
        .ok_or(DictationError::WrongWindow)
}

fn hub(window: &WebviewWindow) -> Result<(), DictationError> {
    if window.label() == HUB_LABEL {
        Ok(())
    } else {
        Err(DictationError::WrongWindow)
    }
}

/// Runs what may block (audio devices, hashing a model) off the async runtime's threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, DictationError> + Send + 'static,
) -> Result<T, DictationError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .unwrap_or(Err(DictationError::Microphone))
}

#[tauri::command]
pub async fn dictation_prefs(
    window: WebviewWindow,
    store: State<'_, PrefsStore>,
) -> Result<DictationPrefs, DictationError> {
    caller(&window)?;
    Ok(store.get())
}

#[tauri::command]
pub async fn set_dictation_prefs(
    app: AppHandle,
    window: WebviewWindow,
    store: State<'_, PrefsStore>,
    service: State<'_, DictationService>,
    prefs: DictationPrefs,
) -> Result<DictationPrefs, DictationError> {
    hub(&window)?;
    let saved = store.set(prefs).map_err(|_| DictationError::Storage)?;
    if !saved.enabled {
        let service = service.inner().clone();
        blocking(move || {
            service.cancel_running();
            Ok(())
        })
        .await?;
    }
    if let Err(error) = app.emit(PREFS_EVENT, ()) {
        eprintln!("hangar-note: dictation event not sent: {error}");
    }
    Ok(saved)
}

/// Opens the microphone for the calling window, only while the person has dictation turned on;
/// model and language are the stored ones. Answers the recording's id.
#[tauri::command]
pub async fn dictation_start(
    window: WebviewWindow,
    service: State<'_, DictationService>,
    store: State<'_, PrefsStore>,
) -> Result<u64, DictationError> {
    let label = caller(&window)?.to_owned();
    // A window out of sight has no note anyone is dictating into.
    if !window.is_visible().unwrap_or(false) {
        return Err(DictationError::WrongWindow);
    }
    // A window that shows locked notes records only while they are open (ADR 0053).
    if !crate::locked::may_dictate(window.app_handle(), &label) {
        return Err(DictationError::WrongWindow);
    }
    let prefs = store.get();
    if !prefs.enabled {
        return Err(DictationError::Disabled);
    }
    let service = service.inner().clone();
    let id = {
        let (service, label) = (service.clone(), label.clone());
        blocking(move || service.start(&label, prefs.model, prefs.language)).await?
    };
    // Closed while the microphone opened: the event that cancels came too early to find it.
    if window.app_handle().get_webview_window(&label).is_none()
        // Or locked meanwhile, whose cancel came too early as well.
        || !crate::locked::may_dictate(window.app_handle(), &label)
    {
        service.cancel(&label);
    } else if !window.is_visible().unwrap_or(false) {
        // Hidden meanwhile: that stop too may have come before there was a recording to end.
        service.stop(&label);
    }
    Ok(id)
}

#[tauri::command]
pub async fn dictation_stop(
    window: WebviewWindow,
    service: State<'_, DictationService>,
) -> Result<(), DictationError> {
    let label = caller(&window)?.to_owned();
    let service = service.inner().clone();
    blocking(move || {
        service.stop(&label);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn dictation_cancel(
    window: WebviewWindow,
    service: State<'_, DictationService>,
) -> Result<(), DictationError> {
    let label = caller(&window)?.to_owned();
    let service = service.inner().clone();
    blocking(move || {
        service.cancel(&label);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn dictation_take(
    window: WebviewWindow,
    service: State<'_, DictationService>,
) -> Result<Vec<Outcome>, DictationError> {
    Ok(service.take(caller(&window)?))
}

#[tauri::command]
pub async fn dictation_status(
    window: WebviewWindow,
    service: State<'_, DictationService>,
    model: ModelId,
) -> Result<DictationStatus, DictationError> {
    hub(&window)?;
    let service = service.inner().clone();
    blocking(move || Ok(service.status(model))).await
}

#[tauri::command]
pub async fn dictation_install_model(
    window: WebviewWindow,
    service: State<'_, DictationService>,
    model: ModelId,
) -> Result<(), DictationError> {
    hub(&window)?;
    download::install(service.inner(), model).await
}

#[tauri::command]
pub async fn dictation_cancel_install(
    window: WebviewWindow,
    service: State<'_, DictationService>,
) -> Result<(), DictationError> {
    hub(&window)?;
    service.cancel_install();
    Ok(())
}

#[tauri::command]
pub async fn dictation_remove_model(
    window: WebviewWindow,
    service: State<'_, DictationService>,
    model: ModelId,
) -> Result<(), DictationError> {
    hub(&window)?;
    service.remove(model)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_windows_with_a_note_may_dictate() {
        assert!(note_window("hub"));
        assert!(note_window("shared-note-1"));
        // A locked note on the desktop has no dictation (ADR 0053).
        assert!(!note_window("locked-note-1"));
        assert!(!note_window("search"));
        assert!(!note_window("note-nonsense"));
        assert!(!note_window("other"));
    }
}
