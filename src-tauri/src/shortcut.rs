//! The key combinations for the whole system, registered through the official global shortcut
//! plugin: a new note (ADR 0012), the quick search and a note from the clipboard (ADR 0017). The
//! choices and their states live in the core (`hangar_note_core::hotkey`); this module registers
//! the chosen ones, each with its own handler, and remembers what the settings show. A
//! combination another program holds is no error: the settings say so calmly.

use std::collections::HashMap;
use std::sync::Mutex;

use hangar_note_core::fsio::lock;
use hangar_note_core::hotkey::{GlobalAction, GlobalChoice, ShortcutState};
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager as _, Runtime};
use tauri_plugin_global_shortcut::{
    GlobalShortcutExt as _, Shortcut, ShortcutEvent, ShortcutState as KeyState,
};

use crate::{clip_note, windows};

/// Per action the registered accelerator and its state.
#[derive(Debug, Default)]
pub struct ShortcutStatus(Mutex<HashMap<GlobalAction, (Option<&'static str>, ShortcutState)>>);

impl ShortcutStatus {
    pub fn state(&self, action: GlobalAction) -> ShortcutState {
        lock(&self.0)
            .get(&action)
            .map_or(ShortcutState::Off, |(_, state)| *state)
    }
}

/// The plugin without a handler of its own: every combination brings its own
/// (`on_shortcut` in [`apply`]).
pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri_plugin_global_shortcut::Builder::new().build()
}

/// What a press of `action`'s combination does. Runs on the thread that receives the key, the
/// main thread on Windows, as the tray's clicks do.
fn run<R: Runtime>(app: &AppHandle<R>, action: GlobalAction) {
    match action {
        GlobalAction::NewNote => {
            if let Err(error) = windows::new_sticky(app) {
                eprintln!("hangar-note: new note not opened: {error}");
            }
        }
        GlobalAction::QuickSearch => windows::toggle_quick_search(app),
        GlobalAction::ClipboardNote => clip_note::take(app),
    }
}

/// Registers `choice` for `action` in place of its registered one and answers the state the
/// settings show. Blocks until the main thread registered it (the plugin's rule), so a command
/// calls it off the main thread; on the main thread it runs at once.
pub fn apply<R: Runtime>(
    app: &AppHandle<R>,
    action: GlobalAction,
    choice: impl GlobalChoice,
) -> ShortcutState {
    let Some(status) = app.try_state::<ShortcutStatus>() else {
        return ShortcutState::Off;
    };
    if app
        .try_state::<tauri_plugin_global_shortcut::GlobalShortcut<R>>()
        .is_none()
    {
        return ShortcutState::Off;
    }
    let mut current = lock(&status.0);
    if let Some((Some(old), ShortcutState::Active)) = current.get(&action) {
        if let Err(error) = app.global_shortcut().unregister(*old) {
            eprintln!("hangar-note: the old key combination stays registered: {error}");
        }
    }
    let accelerator = choice.accelerator();
    let registered = accelerator.map(|accelerator| {
        let handler = move |app: &AppHandle<R>, _: &Shortcut, event: ShortcutEvent| {
            if event.state == KeyState::Pressed {
                run(app, action);
            }
        };
        match app.global_shortcut().on_shortcut(accelerator, handler) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("hangar-note: the key combination {action:?} is taken: {error}");
                false
            }
        }
    });
    let state = ShortcutState::after(choice, registered);
    current.insert(action, (accelerator, state));
    state
}
