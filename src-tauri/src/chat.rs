//! The chat in an open note (ADR 0050): thin commands over the core's `note_chat`. Which note a
//! run is about comes from the calling window; only the notes area names one. Every command takes
//! the saved note from the store, never from the window, and no command writes a note.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use hangar_note_core::family::{self, FamilyApp, FamilyGate};
use hangar_note_core::note_chat::{Ask, ModelsView, NextView, NoteChat, Source, StartView};
use hangar_note_core::notes::NoteFolder;
use hangar_note_core::requests::Requests;
use hangar_note_core::service::NotesService;
use hangar_note_core::vault::desk::{self, Desk};
use hangar_note_core::vault::SharedNotes;
use serde::Deserialize;
use tauri::{AppHandle, Manager as _, State, WebviewWindow};
use zeroize::Zeroizing;

use crate::windows::{self, AppError, HUB_LABEL};

type Chat<'a> = State<'a, Arc<NoteChat>>;

/// The note the notes area names; a sticky note names none.
#[derive(Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum ChatNote {
    Private {
        folder: NoteFolder,
        id: String,
    },
    #[serde(rename_all = "camelCase")]
    Shared {
        folder_key: String,
        id: String,
    },
}

pub fn manage(app: &tauri::App, data_dir: &Path) {
    app.manage(Arc::new(NoteChat::new(
        crate::hangar::hangar_dir(),
        data_dir,
    )));
}

fn may_chat(window: &WebviewWindow) -> Result<(), AppError> {
    may_start(window.label(), is_shared_sticky(window), false)
}

fn is_shared_sticky(window: &WebviewWindow) -> bool {
    window
        .try_state::<Desk>()
        .is_some_and(|desk| desk.target(window.label()).is_some())
}

/// Whether a chat may start there. The note itself is read from disk; the text on screen comes from
/// the window, so never from one with locked notes (`shows_locked`, ADR 0053).
pub fn may_start(label: &str, shared_sticky: bool, shows_locked: bool) -> Result<(), AppError> {
    if !shows_locked && (label == HUB_LABEL || windows::is_sticky(label) || shared_sticky) {
        Ok(())
    } else {
        Err(AppError::NotAllowed)
    }
}

/// Where the note of a chat comes from.
#[derive(Debug, PartialEq, Eq)]
enum Route {
    /// The notes area named a note of its own list.
    Private,
    Shared,
    /// A private sticky note: its label names the note.
    Sticky,
    /// A shared note on the desktop: the desk of this run knows its note.
    DeskSticky,
}

fn route(label: &str, note: Option<&ChatNote>) -> Option<Route> {
    match note {
        Some(ChatNote::Private { .. }) if label == HUB_LABEL => Some(Route::Private),
        Some(ChatNote::Shared { .. }) if label == HUB_LABEL => Some(Route::Shared),
        None if windows::sticky_of(label).is_some() => Some(Route::Sticky),
        None => Some(Route::DeskSticky),
        Some(_) => None,
    }
}

/// The saved note the calling window chats about.
fn source(app: &AppHandle, label: &str, note: Option<ChatNote>) -> Result<Source, AppError> {
    let service = Arc::clone(app.state::<Arc<NotesService>>().inner());
    let shared = Arc::clone(app.state::<Arc<SharedNotes>>().inner());
    let read_shared = |folder: &Path, id: &str| -> Result<Source, AppError> {
        let note = shared.read(folder, id)?;
        Ok(Source {
            saved: Zeroizing::new(note.text),
            shared: true,
        })
    };
    let private = |text: String| Source {
        saved: Zeroizing::new(text),
        shared: false,
    };
    let route = route(label, note.as_ref()).ok_or(AppError::NotAllowed)?;
    match (route, note) {
        (Route::Private, Some(ChatNote::Private { folder, id })) => {
            let key = NotesService::key(&folder, &id)?;
            // A note on the desktop is edited, and chatted with, in its sticky note.
            if service.meta().get(&key.scope, &key.id).open {
                return Err(AppError::NotAllowed);
            }
            Ok(private(service.open_note(&folder, &id)?.text))
        }
        (Route::Shared, Some(ChatNote::Shared { folder_key, id })) => {
            let requests = app.state::<Requests>();
            let folder = crate::shared::folder_of(&service, &requests, &folder_key)?;
            read_shared(&folder, &id)
        }
        (Route::Sticky, _) => Ok(private(windows::sticky_note(&service, label)?.text)),
        (Route::DeskSticky, _) => {
            let desk = app.state::<Desk>();
            let target = desk.target(label).ok_or(AppError::NotAllowed)?;
            if !desk::same_vault(&shared, &target)? {
                return Err(AppError::NotAllowed);
            }
            read_shared(&target.folder, &target.id)
        }
        _ => Err(AppError::NotAllowed),
    }
}

async fn blocking<T, F>(work: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| AppError::Task(error.to_string()))?
}

#[tauri::command]
pub async fn chat_models(window: WebviewWindow, chat: Chat<'_>) -> Result<ModelsView, AppError> {
    may_chat(&window)?;
    let chat = Arc::clone(chat.inner());
    blocking(move || Ok(chat.models())).await
}

#[tauri::command]
pub async fn chat_start(
    app: AppHandle,
    window: WebviewWindow,
    chat: Chat<'_>,
    mark: u64,
    note: Option<ChatNote>,
    ask: Ask,
) -> Result<StartView, AppError> {
    let shows_locked = crate::locked::shows(&app, window.label());
    may_start(window.label(), is_shared_sticky(&window), shows_locked)?;
    let chat = Arc::clone(chat.inner());
    let label = window.label().to_owned();
    let ticket = chat.ticket(&label);
    blocking(move || {
        let source = source(&app, &label, note)?;
        Ok(chat.start_with(&label, ticket, mark, &source, &ask))
    })
    .await
}

#[tauri::command]
pub async fn chat_next(
    window: WebviewWindow,
    chat: Chat<'_>,
    mark: u64,
) -> Result<NextView, AppError> {
    may_chat(&window)?;
    let chat = Arc::clone(chat.inner());
    let label = window.label().to_owned();
    blocking(move || Ok(chat.next(&label, mark))).await
}

#[tauri::command]
pub async fn chat_cancel(window: WebviewWindow, chat: Chat<'_>, mark: u64) -> Result<(), AppError> {
    may_chat(&window)?;
    let chat = Arc::clone(chat.inner());
    let label = window.label().to_owned();
    blocking(move || {
        chat.cancel(&label, mark);
        Ok(())
    })
    .await
}

/// The person agreed to send notes to this provider.
#[tauri::command]
pub async fn chat_consent(
    window: WebviewWindow,
    chat: Chat<'_>,
    key: String,
) -> Result<(), AppError> {
    may_chat(&window)?;
    let chat = Arc::clone(chat.inner());
    let label = window.label().to_owned();
    blocking(move || {
        chat.consent(&label, &key)
            .map_err(|error| AppError::Task(error.to_string()))
    })
    .await
}

/// Every agreement is withdrawn, from the settings of the notes area only.
#[tauri::command]
pub async fn chat_reset_consents(window: WebviewWindow, chat: Chat<'_>) -> Result<(), AppError> {
    if window.label() != HUB_LABEL {
        return Err(AppError::NotAllowed);
    }
    let chat = Arc::clone(chat.inner());
    blocking(move || {
        chat.reset_consents()
            .map_err(|error| AppError::Task(error.to_string()))
    })
    .await
}

/// "Start Hangar" under the chat of any note window; only Hangar, never another app.
#[tauri::command]
pub async fn chat_start_hangar(
    window: WebviewWindow,
    gate: State<'_, FamilyGate>,
) -> Result<(), AppError> {
    may_chat(&window)?;
    if !gate.admit(FamilyApp::Hangar, Instant::now()) {
        return Ok(());
    }
    blocking(|| Ok(family::start(FamilyApp::Hangar, family::data_local())?)).await
}

/// A window went or its page loads anew: its run ends at Hangar, off the main thread.
pub fn window_gone<R: tauri::Runtime>(app: &AppHandle<R>, label: &str) {
    let Some(chat) = app.try_state::<Arc<NoteChat>>() else {
        return;
    };
    // Marked over at once, so a start still on its way gets no run.
    let Some(ended) = chat.close(label) else {
        return;
    };
    let chat = Arc::clone(chat.inner());
    std::thread::spawn(move || chat.end(ended));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_window_reads_its_own_kind_of_note() {
        let private = "note-general-1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
        assert_eq!(route(private, None), Some(Route::Sticky));
        assert_eq!(route("shared-note-3", None), Some(Route::DeskSticky));
        let named = ChatNote::Shared {
            folder_key: "k".to_owned(),
            id: "i".to_owned(),
        };
        assert_eq!(route(HUB_LABEL, Some(&named)), Some(Route::Shared));
        assert_eq!(route("shared-note-3", Some(&named)), None);
        assert_eq!(route(private, Some(&named)), None);
    }
}
