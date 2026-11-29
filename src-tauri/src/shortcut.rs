//! The key combination for a new note anywhere in the system (ADR 0012), registered through the
//! official global shortcut plugin. The choices and their states live in the core
//! (`hangar_note_core::hotkey`); this module registers the chosen one and remembers what the
//! settings show. A combination another program holds is no error: the settings say so calmly.

use std::sync::Mutex;

use hangar_note_core::fsio::lock;
use hangar_note_core::hotkey::{NewNoteShortcut, ShortcutState};
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager as _, Runtime};
use tauri_plugin_global_shortcut::{GlobalShortcutExt as _, ShortcutState as KeyState};

use crate::windows;

/// The registered choice and its state.
#[derive(Debug, Default)]
pub struct ShortcutStatus(Mutex<(NewNoteShortcut, ShortcutState)>);

impl ShortcutStatus {
    pub fn state(&self) -> ShortcutState {
        lock(&self.0).1
    }
}

/// The plugin with the one handler: a press (not the release) opens a new note.
pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _shortcut, event| {
            if event.state == KeyState::Pressed {
                if let Err(error) = windows::new_sticky(app) {
                    eprintln!("hangar-note: new note not opened: {error}");
                }
            }
        })
        .build()
}

/// Registers `choice` in place of the registered one and answers the state the settings show.
/// Blocks until the main thread registered it (the plugin's rule), so a command calls it off the
/// main thread; on the main thread it runs at once.
pub fn apply<R: Runtime>(app: &AppHandle<R>, choice: NewNoteShortcut) -> ShortcutState {
    let (Some(status), Some(shortcuts)) = (
        app.try_state::<ShortcutStatus>(),
        app.try_state::<tauri_plugin_global_shortcut::GlobalShortcut<R>>(),
    ) else {
        return ShortcutState::Off;
    };
    let mut current = lock(&status.0);
    if current.1 == ShortcutState::Active {
        if let Some(old) = current.0.accelerator() {
            if let Err(error) = shortcuts.unregister(old) {
                eprintln!("hangar-note: the old key combination stays registered: {error}");
            }
        }
    }
    let registered =
        choice.accelerator().map(
            |accelerator| match app.global_shortcut().register(accelerator) {
                Ok(()) => true,
                Err(error) => {
                    eprintln!("hangar-note: the key combination for a new note is taken: {error}");
                    false
                }
            },
        );
    let state = ShortcutState::after(choice, registered);
    *current = (choice, state);
    state
}
