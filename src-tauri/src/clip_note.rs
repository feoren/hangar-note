//! A note from the clipboard (ADR 0017): its key combination turns the copied text into a new
//! private note at once. The rules are the core's (`hangar_note_core::clip_note`); this module
//! reads the clipboard through the clipboard plugin on the Rust side (no window holds a clipboard
//! permission), names the program in front and shows the new note for a moment without taking
//! the focus (`windows::peek_sticky`). A clipboard without text makes no note and plays the
//! system's quiet sound.

use std::sync::Arc;
use std::time::Instant;

use hangar_note_core::access::{Access, AccessGate};
use hangar_note_core::capture;
use hangar_note_core::clip_note::{self, ClipGate, ClipRefusal};
use hangar_note_core::desktop::quiet_signal;
use hangar_note_core::foreground::program_in_front;
use hangar_note_core::notes::NoteFolder;
use hangar_note_core::service::NotesService;
use hangar_note_core::settings::SettingsStore;
use tauri::{AppHandle, Manager as _, Runtime};
use tauri_plugin_clipboard_manager::ClipboardExt as _;

use crate::windows;

/// What one press made.
#[derive(Debug)]
enum Made {
    Note(String),
    Refused(ClipRefusal),
    /// Read only, or the note could not be written; the code only, never the text.
    Failed(&'static str),
}

/// The press of the key combination. The program in front is named right away, before anything
/// of this app comes up; the rest runs on a thread of its own, so a clipboard another program
/// holds open never stalls the thread that receives the keys.
pub fn take<R: Runtime>(app: &AppHandle<R>) {
    // Never reads a clipboard whose privacy mark cannot be checked (ADR 0035).
    if !clip_note::available() {
        return;
    }
    let passed = app
        .try_state::<ClipGate>()
        .is_none_or(|gate| gate.pass(Instant::now()));
    if !passed {
        return;
    }
    let program = program_in_front();
    let app = app.clone();
    let started = std::thread::Builder::new()
        .name("clipboard-note".into())
        .spawn(move || match make(&app, program) {
            Made::Note(id) => {
                if let Err(error) = windows::peek_sticky(&app, &NoteFolder::general(), &id) {
                    eprintln!("hangar-note: the note from the clipboard is in the list: {error}");
                }
            }
            Made::Refused(refusal) => {
                eprintln!("hangar-note: no note from the clipboard: {refusal:?}");
                quiet_signal();
            }
            Made::Failed(code) => {
                eprintln!("hangar-note: no note from the clipboard: {code}");
                quiet_signal();
            }
        });
    if let Err(error) = started {
        eprintln!("hangar-note: no note from the clipboard: {error}");
    }
}

/// The clipboard's text, only on an explicit press or command, never logged.
pub(crate) fn read_clipboard<R: Runtime>(app: &AppHandle<R>) -> Result<String, ClipRefusal> {
    // A clipboard a password manager marked is not read at all (security review N2). Any
    // failure to read (no text, an image, files, a clipboard held open) is "no text"; the
    // plugin's message is not logged, it can quote what the clipboard holds. The sequence number
    // before the marks and after the reading closes the gap between both: another program that
    // replaced the clipboard meanwhile makes no note.
    let before = clip_note::clipboard_sequence();
    let privacy = clip_note::clipboard_privacy();
    let read = clip_note::judge(privacy, || app.clipboard().read_text().ok());
    if !clip_note::unchanged(before, clip_note::clipboard_sequence()) {
        return Err(ClipRefusal::Changed);
    }
    read
}

fn make<R: Runtime>(app: &AppHandle<R>, program: Option<String>) -> Made {
    // The other writer may have ended since the last look.
    if app
        .try_state::<AccessGate>()
        .is_none_or(|gate| gate.refresh() != Access::Writable)
    {
        return Made::Failed(hangar_note_core::notes::READ_ONLY_CODE);
    }
    let text = match read_clipboard(app) {
        Ok(text) => text,
        Err(refusal) => return Made::Refused(refusal),
    };
    let (Some(service), Some(settings)) = (
        app.try_state::<Arc<NotesService>>(),
        app.try_state::<SettingsStore>(),
    ) else {
        return Made::Failed(hangar_note_core::notes::INVALID_CODE);
    };
    let settings = settings.get();
    match clip_note::clipboard_note(
        &service,
        program,
        &text,
        settings.language.as_deref(),
        settings.new_note_color,
        capture::local_now(),
    ) {
        Ok(id) => {
            windows::notify_hub(app);
            Made::Note(id)
        }
        Err(error) => Made::Failed(error.code()),
    }
}
