//! Shared notes on the desktop and sent to Hangar (ADR 0021 and 0022, "Sticky notes and
//! sending"): thin commands over `hangar_note_core::vault::desk`.
//!
//! - The notes area (`hub`, capability `shared-notes`) puts a shared note onto the desktop by
//!   scope key and id, and sends one to an agent session in Hangar (ADR 0020).
//! - A shared sticky note (`shared-note-<n>`, capability `shared-note`) reads, saves, renames,
//!   changes the look of, closes and sends only the note the backend's desk names for its label;
//!   no command of its takes a folder or a note id it could choose, and none answers a path or key
//!   material. Its own capability holds only what it needs, so a private sticky note's commands
//!   stay out of its reach and its commands out of every other window's.
//! - A shared note left on the desktop comes back once its vault opens in this run (a status that
//!   answers open), never at the start ([`reopen`]).
//! - A change of a vault's state reaches its sticky notes as [`SHARED_STICKY_CHANGED_EVENT`]: a
//!   change from outside, Hangar's team state, or a status of the notes area that no longer opens
//!   them. Each then asks its own status again.

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{AppHandle, Emitter as _, Manager as _, Runtime, State, WebviewWindow};

use crate::shared::folder_of;
use crate::windows::{self, AppError, BoundsSaver, HUB_LABEL};
use hangar_note_core::meta::NoteLook;
use hangar_note_core::replies::Replies;
use hangar_note_core::requests::Requests;
use hangar_note_core::service::{NoteKey, NotesService};
use hangar_note_core::to_hangar::HangarLink;
use hangar_note_core::vault::desk::{
    self, Desk, LookChange, OldKeyAsk, SharedSendView, StickyLook, StickyNote, Target,
};
use hangar_note_core::vault::{Saved, SharedNotes, SharedStatus, SHARED_CHANGED_EVENT};

use crate::shared::SharedChanged;

/// To one shared sticky note, without payload: the state of its vault may have changed; it asks
/// its status again and reads its note while nothing typed waits. Sent with `emit_to` its label
/// and heard only there, so the notes area's own `shared-changed` and `team-changed` stay its own.
pub const SHARED_STICKY_CHANGED_EVENT: &str = "shared-sticky-changed";

type Shared<'a> = State<'a, Arc<SharedNotes>>;
type Service<'a> = State<'a, Arc<NotesService>>;

fn hub_only(window: &WebviewWindow) -> Result<(), AppError> {
    if window.label() == HUB_LABEL {
        Ok(())
    } else {
        Err(AppError::NotAllowed)
    }
}

/// The note of the calling shared sticky window; any other window is refused.
fn own(window: &WebviewWindow, desk: &Desk) -> Result<Target, AppError> {
    desk.target(window.label()).ok_or(AppError::NotAllowed)
}

/// [`own`], but only while the window and the desk agree that it shows `id`.
fn own_checked(window: &WebviewWindow, desk: &Desk, id: &str) -> Result<Target, AppError> {
    desk.checked(window.label(), id).ok_or(AppError::NotAllowed)
}

/// Refuses a window whose working folder holds another vault by now than the one its note came
/// from (`desk::same_vault`). Opens the vault, so only off the main thread.
fn same_vault(shared: &SharedNotes, target: &Target) -> Result<(), AppError> {
    if desk::same_vault(shared, target)? {
        Ok(())
    } else {
        Err(AppError::NotAllowed)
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

/// The notes area lists the shared notes of `folder_key` again (a note went onto or off the
/// desktop, was renamed or kept as a copy in a sticky note).
fn tell_hub<R: Runtime>(app: &AppHandle<R>, folder_key: &str) {
    if app.get_webview_window(HUB_LABEL).is_some() {
        let _ = app.emit_to(
            HUB_LABEL,
            SHARED_CHANGED_EVENT,
            SharedChanged {
                folder_key: folder_key.to_owned(),
            },
        );
    }
}

/// Every shared sticky note of `folder_key` (all of them for `None`) asks its state again.
pub fn tell_stickies<R: Runtime>(app: &AppHandle<R>, folder_key: Option<&str>) {
    let Some(desk) = app.try_state::<Desk>() else {
        return;
    };
    let labels = match folder_key {
        Some(key) => desk.labels_of_folder(key),
        None => desk.labels(),
    };
    for label in labels {
        let _ = app.emit_to(label.as_str(), SHARED_STICKY_CHANGED_EVENT, ());
    }
}

/// Whether a shared sticky note is shown now: Hangar's team poll then runs for it as it runs for
/// a shown notes area (`hangar.rs`).
pub fn sticky_shown<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Some(desk) = app.try_state::<Desk>() else {
        return false;
    };
    desk.labels().iter().any(|label| {
        app.get_webview_window(label).is_some_and(|window| {
            window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(true)
        })
    })
}

/// Builds the window of `target` at its remembered place, or brings an existing one to the front;
/// only the call that placed the note on the desk builds its window. A window that cannot be built
/// leaves the desk, and a note that was not on the desktop before is taken off again.
fn show_on_desktop<R: Runtime>(
    app: &AppHandle<R>,
    desk: &Desk,
    service: &NotesService,
    target: Target,
    look: &NoteLook,
    title: &str,
    was_open: bool,
) -> Result<(), AppError> {
    let placed = desk.place(target.clone());
    if !placed.new {
        // Already on the desk: its window is shown, or another call (a second click, a reopen
        // after a second status) is building it right now and must not be raced with a second
        // build under the same label, whose failure would take the first one off the desk.
        if let Some(window) = app.get_webview_window(&placed.label) {
            windows::show_and_focus(&window);
        }
        return Ok(());
    }
    if let Err(error) = windows::build_sticky(app, look, &placed.label, title, true) {
        if app.get_webview_window(&placed.label).is_none() {
            desk.forget(&placed.label);
            if !was_open {
                if let Err(undo) = desk::take_off(service.meta(), &target) {
                    eprintln!("hangar-note: shared note left on the desktop: {undo}");
                }
            }
        }
        return Err(error);
    }
    Ok(())
}

/// The shared notes of `folder` left on the desktop come back, now that its vault opened in this
/// run. Builds windows, so never on the main thread.
pub fn reopen<R: Runtime>(app: &AppHandle<R>, folder_key: &str, folder: &std::path::Path) {
    let (Some(shared), Some(service), Some(desk)) = (
        app.try_state::<Arc<SharedNotes>>(),
        app.try_state::<Arc<NotesService>>(),
        app.try_state::<Desk>(),
    ) else {
        return;
    };
    let remembered = match desk::remembered(&shared, service.meta(), folder, folder_key) {
        Ok(remembered) => remembered,
        Err(_) => return,
    };
    for (target, look) in remembered {
        if desk.label_of(&target.scope, &target.id).is_some() {
            continue;
        }
        // A note gone meanwhile (deleted elsewhere) is no longer on the desktop.
        let title = match shared.read(&target.folder, &target.id) {
            Ok(note) => {
                let hangar_note_core::vault::SharedNote { title, text, .. } = note;
                drop(zeroize::Zeroizing::new(text));
                title
            }
            Err(hangar_note_core::vault::VaultError::UnknownNote) => {
                let _ = desk::take_off(service.meta(), &target);
                continue;
            }
            Err(_) => continue,
        };
        if let Err(error) = show_on_desktop(app, &desk, &service, target, &look, &title, true) {
            eprintln!("hangar-note: shared sticky note not reopened: {error}");
        }
    }
}

/// After the notes area's status of `folder_key`: open shared notes bring back the ones left on
/// the desktop; any other state reaches its sticky notes, which then show their line.
pub fn after_status<R: Runtime>(
    app: &AppHandle<R>,
    folder_key: &str,
    folder: PathBuf,
    status: &SharedStatus,
) {
    let open = matches!(
        status,
        SharedStatus::Unlocked { .. } | SharedStatus::TeamUnlocked { .. }
    );
    if !open {
        tell_stickies(app, Some(folder_key));
        return;
    }
    let app = app.clone();
    let folder_key = folder_key.to_owned();
    let started = std::thread::Builder::new()
        .name("shared-reopen".into())
        .spawn(move || reopen(&app, &folder_key, &folder));
    if started.is_err() {
        eprintln!("hangar-note: shared sticky notes left on the desktop stay closed for now");
    }
}

// ---- The notes area ---------------------------------------------------------------------------

/// Puts the shared note `id` of `folder_key` onto the desktop, or brings its sticky note to the
/// front. Its vault must be open in this run.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn shared_to_desktop(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    folder_key: String,
    id: String,
) -> Result<(), AppError> {
    hub_only(&window)?;
    let folder = folder_of(&service, &requests, &folder_key)?;
    let shared = Arc::clone(shared.inner());
    let service = Arc::clone(service.inner());
    let key = folder_key.clone();
    blocking(move || {
        let desk = app.state::<Desk>();
        let placed = desk::put_on_desktop(&shared, service.meta(), &folder, &key, &id)?;
        show_on_desktop(
            &app,
            &desk,
            &service,
            placed.target,
            &placed.look,
            &placed.title,
            placed.was_open,
        )?;
        tell_hub(&app, &key);
        Ok(())
    })
    .await
}

/// Sends the saved text of the shared note `id` of `folder_key` to the agent session `session`
/// (ADR 0020). A note on the desktop lets its sticky note save first. A team note under an old key
/// answers `old-key` until `confirmed` (ADR 0002, condition 1).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn send_shared_to_hangar(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    requests: State<'_, Requests>,
    shared: Shared<'_>,
    link: State<'_, Arc<HangarLink>>,
    folder_key: String,
    id: String,
    session: u64,
    confirmed: bool,
) -> Result<SharedSendView, AppError> {
    hub_only(&window)?;
    let folder = folder_of(&service, &requests, &folder_key)?;
    let shared = Arc::clone(shared.inner());
    let link = Arc::clone(link.inner());
    let label = window.label().to_owned();
    blocking(move || {
        let vault = shared.vault_id(&folder)?;
        let scope = hangar_note_core::vault::looks::scope_of(&vault);
        let id = hangar_note_core::vault::format::check_id(&id)?;
        if let Some(sticky) = app.state::<Desk>().label_of(&scope, &id) {
            windows::flush_window(&app, &app.state::<Replies>(), &sticky)?;
        }
        send(
            &shared,
            &link,
            &label,
            &folder,
            &folder_key,
            &id,
            session,
            confirmed,
        )
    })
    .await
}

/// The send itself: the note as saved, in wiped memory; held back for an unconfirmed old key.
#[allow(clippy::too_many_arguments)]
fn send(
    shared: &SharedNotes,
    link: &HangarLink,
    label: &str,
    folder: &std::path::Path,
    folder_key: &str,
    id: &str,
    session: u64,
    confirmed: bool,
) -> Result<SharedSendView, AppError> {
    let source = desk::send_source(shared, folder, id)?;
    if !desk::may_send(source.old_key, confirmed) {
        return Ok(SharedSendView::Ask(OldKeyAsk::OldKey));
    }
    let note = NoteKey {
        scope: folder_key.to_owned(),
        id: id.to_owned(),
    };
    Ok(SharedSendView::Sent(link.send(
        label,
        note,
        &source.text,
        &source.title,
        session,
    )))
}

// ---- A shared sticky note ---------------------------------------------------------------------

/// The state of the calling sticky note's vault, as the notes area asks it (`label`: the copy
/// label, `untitled`: the title of a note without one).
#[tauri::command]
pub async fn shared_sticky_status(
    window: WebviewWindow,
    shared: Shared<'_>,
    desk: State<'_, Desk>,
    label: String,
    untitled: String,
) -> Result<SharedStatus, AppError> {
    let target = own(&window, &desk)?;
    let shared = Arc::clone(shared.inner());
    blocking(move || Ok(shared.status(&target.folder, &label, &untitled)?)).await
}

/// The calling sticky note's note, its scope key and its look.
#[tauri::command]
pub async fn shared_sticky_read(
    window: WebviewWindow,
    service: Service<'_>,
    shared: Shared<'_>,
    desk: State<'_, Desk>,
) -> Result<StickyNote, AppError> {
    let target = own(&window, &desk)?;
    let shared = Arc::clone(shared.inner());
    let service = Arc::clone(service.inner());
    blocking(move || {
        same_vault(&shared, &target)?;
        let note = shared.read(&target.folder, &target.id)?;
        let look = StickyLook::from(service.meta().get(&target.scope, &target.id));
        Ok(StickyNote {
            folder_key: target.folder_key,
            note,
            look,
        })
    })
    .await
}

/// Saves the calling sticky note's note `id` against `version`. Kept as a copy, the window shows
/// the copy from now on and is titled after it.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn shared_sticky_save(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    shared: Shared<'_>,
    desk: State<'_, Desk>,
    id: String,
    text: String,
    version: String,
    label: String,
) -> Result<Saved, AppError> {
    let target = own_checked(&window, &desk, &id)?;
    let shared = Arc::clone(shared.inner());
    let service = Arc::clone(service.inner());
    let window_label = window.label().to_owned();
    let saved = blocking({
        let app = app.clone();
        let target = target.clone();
        move || {
            same_vault(&shared, &target)?;
            let desk = app.state::<Desk>();
            Ok(desk::save(
                &shared,
                service.meta(),
                &desk,
                &window_label,
                &target,
                &text,
                &version,
                &label,
            )?)
        }
    })
    .await?;
    if let Saved::SavedAsCopy { title, .. } = &saved {
        retitle(&app, &window, title);
        tell_hub(&app, &target.folder_key);
    }
    Ok(saved)
}

/// Renames the calling sticky note's note `id` against `version`; answers the new version.
#[tauri::command]
pub async fn shared_sticky_rename(
    app: AppHandle,
    window: WebviewWindow,
    shared: Shared<'_>,
    desk: State<'_, Desk>,
    id: String,
    title: String,
    version: String,
) -> Result<String, AppError> {
    let target = own_checked(&window, &desk, &id)?;
    let shared = Arc::clone(shared.inner());
    let checked = target.clone();
    let given = title.clone();
    let renamed = blocking(move || {
        same_vault(&shared, &checked)?;
        Ok(shared.rename(&checked.folder, &checked.id, &given, &version)?)
    })
    .await?;
    retitle(&app, &window, &title);
    tell_hub(&app, &target.folder_key);
    Ok(renamed)
}

fn retitle(app: &AppHandle, window: &WebviewWindow, title: &str) {
    let named = windows::sticky_title(title, &crate::tray::untitled_label(app));
    if let Err(error) = window.set_title(&named) {
        eprintln!("hangar-note: window title not changed: {error}");
    }
}

/// One change of the calling sticky note's look (color, keep on top, see-through), kept in
/// `meta.json` under its vault; answers the look as written.
#[tauri::command]
pub async fn shared_sticky_set_look(
    window: WebviewWindow,
    service: Service<'_>,
    desk: State<'_, Desk>,
    change: LookChange,
) -> Result<StickyLook, AppError> {
    let target = own(&window, &desk)?;
    let look = desk::set_look(service.meta(), &target, change)?;
    if matches!(change, LookChange::OnTop { .. }) {
        window.set_always_on_top(look.on_top)?;
    }
    Ok(look)
}

/// Rolls the calling shared sticky note up to its title bar or out again (ADR 0034), as
/// `set_note_rolled_up` does for a private one; its place and state live in `meta.json` under
/// its vault's entry.
#[tauri::command]
pub async fn shared_sticky_roll(
    window: WebviewWindow,
    service: Service<'_>,
    desk: State<'_, Desk>,
    rolled_up: bool,
) -> Result<windows::RollAnswer, AppError> {
    let target = own(&window, &desk)?;
    let key = NoteKey {
        scope: target.scope,
        id: target.id,
    };
    windows::roll_sticky(&window, &service, &key, rolled_up)
}

/// Whether the calling shared sticky window is rolled up now (ADR 0034), as `note_rolled_up`.
#[tauri::command]
pub async fn shared_sticky_rolled(
    window: WebviewWindow,
    desk: State<'_, Desk>,
) -> Result<bool, AppError> {
    own(&window, &desk)?;
    Ok(windows::is_rolled(window.app_handle(), window.label()))
}

/// The calling sticky note goes off the desktop (its close button, Alt+F4) after it saved; the
/// notes area edits its note again.
#[tauri::command]
pub async fn shared_sticky_close(
    app: AppHandle,
    window: WebviewWindow,
    service: Service<'_>,
    saver: State<'_, BoundsSaver>,
    desk: State<'_, Desk>,
) -> Result<(), AppError> {
    let target = own(&window, &desk)?;
    saver.flush(Some(window.label()));
    desk::take_off(service.meta(), &target)?;
    desk.forget(window.label());
    window.destroy()?;
    tell_hub(&app, &target.folder_key);
    Ok(())
}

/// "Send to Hangar" in a shared sticky note: its own note as saved, never one the window names.
#[tauri::command]
pub async fn send_shared_sticky_to_hangar(
    window: WebviewWindow,
    shared: Shared<'_>,
    desk: State<'_, Desk>,
    link: State<'_, Arc<HangarLink>>,
    session: u64,
    confirmed: bool,
) -> Result<SharedSendView, AppError> {
    let target = own(&window, &desk)?;
    let shared = Arc::clone(shared.inner());
    let link = Arc::clone(link.inner());
    let label = window.label().to_owned();
    blocking(move || {
        same_vault(&shared, &target)?;
        send(
            &shared,
            &link,
            &label,
            &target.folder,
            &target.folder_key,
            &target.id,
            session,
            confirmed,
        )
    })
    .await
}

/// The note a shared sticky window shows, as `hangar_waiting` filters it: its scope key and id.
pub fn waiting_key<R: Runtime>(app: &AppHandle<R>, label: &str) -> Option<(String, String)> {
    let target = app.try_state::<Desk>()?.target(label)?;
    Some((target.folder_key, target.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sticky notes' own event never reaches the notes area's untargeted listeners of
    /// `shared-changed` and `team-changed` under their names (ADR 0001, "Evidence": a listener
    /// without a target hears every `emit_to`).
    #[test]
    fn the_sticky_notes_event_has_a_name_of_its_own() {
        assert_eq!(SHARED_STICKY_CHANGED_EVENT, "shared-sticky-changed");
        assert_ne!(SHARED_STICKY_CHANGED_EVENT, SHARED_CHANGED_EVENT);
        assert_ne!(
            SHARED_STICKY_CHANGED_EVENT,
            crate::hangar::TEAM_CHANGED_EVENT
        );
    }

    /// What a shared sticky note's send answers: Hangar's view, or the question first.
    #[test]
    fn a_send_answers_hangars_view_or_the_old_key_question() {
        let ask = serde_json::to_value(SharedSendView::Ask(OldKeyAsk::OldKey)).unwrap();
        assert_eq!(ask, serde_json::json!({ "result": "old-key" }));
        let sent = serde_json::to_value(SharedSendView::Sent(
            hangar_note_core::to_hangar::SendView::TooLong {
                chars: 8001,
                max: 8000,
            },
        ))
        .unwrap();
        assert_eq!(
            sent,
            serde_json::json!({ "result": "too-long", "chars": 8001, "max": 8000 })
        );
    }
}
