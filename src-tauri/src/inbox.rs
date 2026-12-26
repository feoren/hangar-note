//! The inbox (ADR 0068): its key combination and the tray's item append the copied text to one
//! private note, and nothing else does: no window can have the clipboard read.
//!
//! The rules are the core's (`NotesService::append_to_inbox`); the
//! clipboard is read the same way as for a note from it (`clip_note.rs`), never logged.
//!
//! Before the append, the windows that may hold the note save what was typed. Text typed in the
//! moment between that and the append is merged by the window on its next save.

use std::sync::Arc;
use std::time::Instant;

use hangar_note_core::access::{Access, AccessGate};
use hangar_note_core::clip_note::{self, ClipGate, INBOX_GAP};
use hangar_note_core::desktop::quiet_signal;
use hangar_note_core::i18n::{Key, Language, Translator};
use hangar_note_core::notes::NoteFolder;
use hangar_note_core::reminders::quiet_toast_xml;
use hangar_note_core::requests::Requests;
use hangar_note_core::service::{Appended, NewInbox, NotesService};
use hangar_note_core::settings::SettingsStore;
use serde::Serialize;
use tauri::{AppHandle, Emitter as _, Manager as _, Runtime};

use crate::clip_note::read_clipboard;
use crate::reminders::{self, INBOX_TAG};
use crate::tray;
use crate::windows::{self, HUB_LABEL, NOTE_CHANGED_OUTSIDE_EVENT};
use hangar_note_core::replies::Replies;

/// What the notes area, in front, is told about an append.
pub const INBOX_APPENDED_EVENT: &str = "inbox-appended";

#[derive(Debug, Clone, Serialize)]
struct InboxAppended {
    title: String,
    new: Option<NewInbox>,
}

/// Lets one press through per [`INBOX_GAP`].
#[derive(Debug, Default)]
pub struct InboxGate(ClipGate);

/// A press of the combination, or the tray's item, on a thread of its own.
pub fn take<R: Runtime>(app: &AppHandle<R>) {
    let passed = app
        .try_state::<InboxGate>()
        .is_none_or(|gate| gate.0.pass_after(Instant::now(), INBOX_GAP));
    if !passed {
        return;
    }
    let app = app.clone();
    let started = std::thread::Builder::new()
        .name("clipboard-inbox".into())
        .spawn(move || {
            append(&app);
        });
    if let Err(error) = started {
        eprintln!("hangar-note: nothing appended to the inbox: {error}");
    }
}

/// Appends the clipboard's text and says where it went, or sounds the quiet signal when there is
/// nothing to append or it cannot be written. Never on the main thread: it waits for windows.
fn append<R: Runtime>(app: &AppHandle<R>) {
    match try_append(app) {
        Ok(at) => shown(app, &at),
        Err(why) => {
            eprintln!("hangar-note: nothing appended to the inbox: {why}");
            quiet_signal();
        }
    }
}

/// The reason only, never the text.
fn try_append<R: Runtime>(app: &AppHandle<R>) -> Result<Appended, String> {
    // Never reads a clipboard whose privacy mark cannot be checked (ADR 0035).
    if !clip_note::available() {
        return Err("not available on this system".into());
    }
    if app
        .try_state::<AccessGate>()
        .is_none_or(|gate| gate.refresh() != Access::Writable)
    {
        return Err(hangar_note_core::notes::READ_ONLY_CODE.into());
    }
    let text = read_clipboard(app).map_err(|refusal| format!("{refusal:?}"))?;
    let (Some(service), Some(settings)) = (
        app.try_state::<Arc<NotesService>>(),
        app.try_state::<SettingsStore>(),
    ) else {
        return Err(hangar_note_core::notes::INVALID_CODE.into());
    };
    save_open_views(app, &service);
    let title = Translator::new(tray::settings_language(app).unwrap_or(Language::En))
        .t(Key::NotesInboxTitle)
        .to_owned();
    service
        .append_to_inbox(&title, &text, settings.get().new_note_color)
        .map_err(|error| error.code().to_owned())
}

/// The notes area and the inbox's sticky note save what was typed, so the append comes after it.
fn save_open_views<R: Runtime>(app: &AppHandle<R>, service: &NotesService) {
    let Ok(Some((folder, key))) = service.inbox_note() else {
        return;
    };
    let replies = app.state::<Replies>();
    if app.get_webview_window(HUB_LABEL).is_some() {
        let _ = windows::ask_to_save(app, &replies, HUB_LABEL);
    }
    if service.is_on_desktop(&folder, &key.id) {
        let _ = windows::ask_to_save(app, &replies, &windows::sticky_label(&key));
    }
}

/// Always said: the notes area in front shows its own notice, else a notification of the system.
/// The note peeks too, unless it lies on the desktop already, hidden or rolled up as it may be.
fn shown<R: Runtime>(app: &AppHandle<R>, at: &Appended) {
    windows::notify_hub(app);
    let service = app.state::<Arc<NotesService>>();
    if let Ok(key) = NotesService::key(&at.folder, &at.id) {
        // Its sticky note, if it has one, shows the new text.
        let _ = app.emit_to(windows::sticky_label(&key), NOTE_CHANGED_OUTSIDE_EVENT, ());
    }
    let in_front = app
        .get_webview_window(HUB_LABEL)
        .is_some_and(|hub| hub.is_focused().unwrap_or(false));
    if in_front {
        let said = InboxAppended {
            title: at.title.clone(),
            new: at.new,
        };
        let _ = app.emit_to(HUB_LABEL, INBOX_APPENDED_EVENT, said);
        return;
    }
    let language = tray::settings_language(app).unwrap_or(Language::En);
    let message = Translator::new(language)
        .t(message_key(at.new))
        .replace("{title}", &at.title);
    let xml = quiet_toast_xml("Hangar Note", &message, "open");
    let (clicked, folder, id) = (app.clone(), at.folder.clone(), at.id.clone());
    let open = move || open_from_notice(&clicked, &folder, &id);
    if let Err(error) = reminders::show_toast(app, INBOX_TAG, &xml, open) {
        eprintln!("hangar-note: no notification for the inbox: {error}");
    }
    if !service.is_on_desktop(&at.folder, &at.id) {
        if let Err(error) = windows::peek_sticky(app, &at.folder, &at.id) {
            eprintln!("hangar-note: the inbox is in the list: {error}");
        }
    }
}

/// A click on the notification: the note, or only the notes area once the note is gone.
fn open_from_notice<R: Runtime>(app: &AppHandle<R>, folder: &NoteFolder, id: &str) {
    let service = app.state::<Arc<NotesService>>();
    let there = service
        .store()
        .list_notes(folder)
        .is_ok_and(|notes| notes.iter().any(|note| note.id == id));
    if there {
        reminders::open_note(app, folder.clone(), id);
    } else {
        windows::deliver(app, &app.state::<Requests>(), None, Vec::new());
    }
}

/// The notice's sentence; `appSettings.ts` picks the same ones.
fn message_key(new: Option<NewInbox>) -> Key {
    match new {
        None => Key::InboxAppended,
        Some(NewInbox::NoneChosen) => Key::InboxNewNone,
        Some(NewInbox::Archived) => Key::InboxNewArchived,
        Some(NewInbox::Full) => Key::InboxNewFull,
    }
}
