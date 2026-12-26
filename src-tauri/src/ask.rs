//! Questions over all notes (ADR 0070): thin commands over the core's `note_chat` and
//! `note_ask`. The notes area only. The window hands in the question and which notes to leave
//! out; the backend chooses the passages, keeps what it showed and sends nothing else. The run is
//! the window's chat run: `chat_next`, `chat_cancel` and `chat_consent` serve it too.

use std::sync::Arc;

use hangar_note_core::note_ask;
use hangar_note_core::note_chat::ask::{AskInput, PrepareView, Preview};
use hangar_note_core::note_chat::{NoteChat, StartView};
use hangar_note_core::service::NotesService;
use hangar_note_core::to_hangar::chat::Effort;
use tauri::{AppHandle, Manager as _, State, WebviewWindow};

use crate::windows::{AppError, HUB_LABEL};

type Chat<'a> = State<'a, Arc<NoteChat>>;

/// Only the notes area asks over all notes, and never while it shows locked ones.
pub fn may_ask(label: &str, shows_locked: bool) -> Result<(), AppError> {
    if label == HUB_LABEL && !shows_locked {
        Ok(())
    } else {
        Err(AppError::NotAllowed)
    }
}

fn check(app: &AppHandle, window: &WebviewWindow) -> Result<(), AppError> {
    may_ask(window.label(), crate::locked::shows(app, window.label()))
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

/// Chooses the passages for a question and answers what would be sent. Sends nothing.
#[tauri::command]
pub async fn ask_prepare(
    app: AppHandle,
    window: WebviewWindow,
    chat: Chat<'_>,
    mark: u64,
    input: AskInput,
) -> Result<PrepareView, AppError> {
    check(&app, &window)?;
    let chat = Arc::clone(chat.inner());
    let service = Arc::clone(app.state::<Arc<NotesService>>().inner());
    let label = window.label().to_owned();
    let ticket = chat.ticket(&label);
    blocking(move || {
        chat.ask_prepare(
            &label,
            ticket,
            mark,
            &input,
            |request, cancelled| note_ask::gather(&service, request, cancelled),
            |source, archive| note_ask::unchanged(&service, source, archive),
        )
        .map_err(|error| AppError::Task(error.to_string()))
    })
    .await
}

/// Leaves notes out of the preview `token`; `null` when it is gone.
#[tauri::command]
pub async fn ask_exclude(
    app: AppHandle,
    window: WebviewWindow,
    chat: Chat<'_>,
    token: u64,
    excluded: Vec<usize>,
) -> Result<Option<Preview>, AppError> {
    check(&app, &window)?;
    let chat = Arc::clone(chat.inner());
    let label = window.label().to_owned();
    blocking(move || Ok(chat.ask_exclude(&label, token, &excluded))).await
}

/// Sends the preview `token`, only while every note in it is as shown.
#[tauri::command]
pub async fn ask_start(
    app: AppHandle,
    window: WebviewWindow,
    chat: Chat<'_>,
    mark: u64,
    token: u64,
    effort: Option<Effort>,
) -> Result<StartView, AppError> {
    check(&app, &window)?;
    let chat = Arc::clone(chat.inner());
    let service = Arc::clone(app.state::<Arc<NotesService>>().inner());
    let label = window.label().to_owned();
    let ticket = chat.ticket(&label);
    blocking(move || {
        Ok(
            chat.ask_start(&label, ticket, mark, token, effort, |source, archive| {
                note_ask::unchanged(&service, source, archive)
            }),
        )
    })
    .await
}

/// Forgets the shown question and the earlier turns.
#[tauri::command]
pub async fn ask_reset(
    app: AppHandle,
    window: WebviewWindow,
    chat: Chat<'_>,
) -> Result<(), AppError> {
    check(&app, &window)?;
    chat.ask_reset(window.label());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_notes_area_without_locked_notes_asks() {
        assert!(may_ask(HUB_LABEL, false).is_ok());
        for (label, locked) in [
            (HUB_LABEL, true),
            ("note-general-x", false),
            ("search", false),
        ] {
            assert!(may_ask(label, locked).is_err(), "{label}");
        }
    }
}
