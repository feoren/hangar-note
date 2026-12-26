//! The key combinations for the whole system, registered through the official global shortcut
//! plugin: a new note (ADR 0012), the quick search and a note from the clipboard (ADR 0017) and
//! the inbox (ADR 0068). The
//! choices and their states live in the core (`hangar_note_core::hotkey`); this module registers
//! the chosen ones, each with its own handler, and remembers what the settings show. A
//! combination another program holds is no error: the settings say so calmly.

use std::collections::HashMap;
use std::sync::Mutex;

use hangar_note_core::fsio::lock;
use hangar_note_core::hotkey::{GlobalAction, GlobalChoice, ShortcutState};
use hangar_note_core::linux_session::Delivery;
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager as _, Runtime};
use tauri_plugin_global_shortcut::{
    GlobalShortcutExt as _, Shortcut, ShortcutEvent, ShortcutState as KeyState,
};

use crate::{clip_note, inbox, screen_clip, windows};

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

/// How this session delivers keys grabbed for the whole system (ADR 0035): global-hotkey 0.8.0
/// grabs on the X server only, so a Wayland session or one without X is unreliable. Elsewhere
/// the platform's own mechanism is trusted.
fn delivery_here() -> Delivery {
    #[cfg(target_os = "linux")]
    {
        hangar_note_core::linux_session::delivery(
            std::env::var_os("XDG_SESSION_TYPE").as_deref(),
            std::env::var_os("WAYLAND_DISPLAY").as_deref(),
            std::env::var_os("DISPLAY").as_deref(),
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        Delivery::Reliable
    }
}

/// The plugin without a handler of its own: every combination brings its own
/// (`on_shortcut` in [`apply`]).
pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri_plugin_global_shortcut::Builder::new().build()
}

/// A press of `action`'s combination, on the thread that receives the key: the main thread on
/// Windows, maybe in the middle of a window being built, so what opens a window waits its turn
/// (`after_start`). The note from the clipboard names the program in front right away and builds
/// its window on a thread of its own.
fn pressed<R: Runtime>(app: &AppHandle<R>, action: GlobalAction) {
    match action {
        GlobalAction::ClipboardNote => clip_note::take(app),
        // Runs on a thread of its own, as the note from the clipboard does.
        GlobalAction::ScreenClip => screen_clip::take(app),
        GlobalAction::Inbox => inbox::take(app),
        GlobalAction::NewNote | GlobalAction::QuickSearch => {
            crate::from_outside(app, crate::Outside::Key(action));
        }
    }
}

/// What `action` does, off the thread that received the key.
pub(crate) fn run<R: Runtime>(app: &AppHandle<R>, action: GlobalAction) {
    match action {
        GlobalAction::NewNote => {
            if let Err(error) = windows::new_sticky(app) {
                eprintln!("hangar-note: new note not opened: {error}");
            }
        }
        GlobalAction::QuickSearch => windows::toggle_quick_search(app),
        GlobalAction::ClipboardNote => clip_note::take(app),
        GlobalAction::ScreenClip => screen_clip::take(app),
        GlobalAction::Inbox => inbox::take(app),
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
    // The note from the clipboard stays off where the clipboard's privacy mark cannot be read
    // (ADR 0035); its key is never registered there.
    if matches!(action, GlobalAction::ClipboardNote | GlobalAction::Inbox)
        && !hangar_note_core::clip_note::available()
    {
        current.insert(action, (None, ShortcutState::Unavailable));
        return ShortcutState::Unavailable;
    }
    // A part of the screen as a note is Windows only (ADR 0066).
    if action == GlobalAction::ScreenClip && !hangar_note_core::screen_clip::available() {
        current.insert(action, (None, ShortcutState::Unavailable));
        return ShortcutState::Unavailable;
    }
    if let Some((Some(old), state)) = current.get(&action) {
        if state.is_registered() {
            if let Err(error) = app.global_shortcut().unregister(*old) {
                eprintln!("hangar-note: the old key combination stays registered: {error}");
            }
        }
    }
    let accelerator = choice.accelerator();
    let registered = accelerator.map(|accelerator| {
        let handler = move |app: &AppHandle<R>, _: &Shortcut, event: ShortcutEvent| {
            if event.state == KeyState::Pressed {
                pressed(app, action);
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
    let state = ShortcutState::after(choice, registered).with_delivery(delivery_here());
    current.insert(action, (accelerator, state));
    state
}
