//! Text snippets (ADR 0072): the file in the data folder and the windows' commands. The rules are
//! the core's (`hangar_note_core::snippets`). The editors of every window that writes notes may
//! read the list; only the notes area changes it.

use std::path::Path;
use std::sync::Mutex;

use hangar_note_core::meta::MetaWrites;
use hangar_note_core::snippets::{DeletedSnippet, Snippet, SnippetError, SnippetStore, MAX_UNDO};
use serde::Serialize;
use tauri::{State, WebviewWindow};

use crate::commands::hub_only;
use crate::windows::AppError;

pub struct Snippets {
    store: SnippetStore,
    /// For "Undo": a window names a deleted snippet by its ID.
    deleted: Mutex<Vec<DeletedSnippet>>,
}

#[derive(Serialize)]
pub struct SnippetList {
    snippets: Vec<Snippet>,
    /// A newer version wrote the file: it is shown and not changed.
    newer: bool,
}

impl Snippets {
    pub fn open(path: &Path, writes: MetaWrites) -> Self {
        Self {
            store: SnippetStore::open(path, writes),
            deleted: Mutex::default(),
        }
    }

    fn deleted(&self) -> std::sync::MutexGuard<'_, Vec<DeletedSnippet>> {
        self.deleted
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[tauri::command]
pub async fn list_snippets(state: State<'_, Snippets>) -> Result<SnippetList, AppError> {
    let data = state.store.refresh();
    Ok(SnippetList {
        snippets: data.list(),
        newer: data.is_newer(),
    })
}

#[tauri::command]
pub async fn create_snippet(
    window: WebviewWindow,
    state: State<'_, Snippets>,
    key: String,
    text: String,
) -> Result<Snippet, AppError> {
    hub_only(&window)?;
    let id = hangar_note_core::snippets::new_id();
    Ok(state.store.change(|data| data.create(&id, &key, &text))?)
}

#[tauri::command]
pub async fn update_snippet(
    window: WebviewWindow,
    state: State<'_, Snippets>,
    id: String,
    key: String,
    text: String,
) -> Result<Snippet, AppError> {
    hub_only(&window)?;
    Ok(state.store.change(|data| data.update(&id, &key, &text))?)
}

#[tauri::command]
pub async fn delete_snippet(
    window: WebviewWindow,
    state: State<'_, Snippets>,
    id: String,
) -> Result<(), AppError> {
    hub_only(&window)?;
    let gone = state.store.change(|data| data.delete(&id))?;
    let mut kept = state.deleted();
    kept.push(gone);
    if kept.len() > MAX_UNDO {
        kept.remove(0);
    }
    Ok(())
}

#[tauri::command]
pub async fn restore_snippet(
    window: WebviewWindow,
    state: State<'_, Snippets>,
    id: String,
) -> Result<Snippet, AppError> {
    hub_only(&window)?;
    let gone = state.deleted().iter().rev().find(|d| d.id() == id).cloned();
    let gone = gone.ok_or(SnippetError::Unknown)?;
    Ok(state.store.change(|data| data.restore(&gone))?)
}
