//! The windows (ADR 0001, ADR 0002). The backend creates and owns all of them; the frontend asks
//! for them through commands and never holds a permission to create or close arbitrary windows.
//!
//! - `hub`: the notes area (scope chips, search, list, editor with preview). Closing it hides it
//!   while the tray icon exists; hidden for [`HUB_CLOSE_AFTER`], it saves and really closes, so
//!   its WebView frees its memory (`ui::hub_life` of the core), and the next "All notes" builds
//!   it anew.
//! - `note-<scope>-<id>`: a sticky note on the desktop, one frameless window per note. While it
//!   exists it is the note's only editor; the notes area shows "On the desktop" instead. A note
//!   made from the clipboard peeks (ADR 0017): shown without the focus, it goes back into the
//!   list after `ui::peek::PEEK_FOR` unless the person touched it. Its window is transparent, so
//!   a note set to "See-through when not in use" can fade (ADR 0018); one no monitor shows comes
//!   back onto the primary monitor when it opens, and "Arrange sticky notes" lays them all out.
//!   A note can be rolled up to its title bar (ADR 0034): the window is then [`bounds::ROLLED_HEIGHT`]
//!   high with its height fixed, [`RolledNotes`] knows it, and the place written for it keeps the
//!   full height. While it is dragged it docks to edges (`snap`).
//!   Several notes can be tabs of one sticky window (ADR 0043, `sticky_tabs`): one window per
//!   note still, of which only the active tab's is visible.
//! - `search`: the quick search over every program (ADR 0017), small, frameless and always on
//!   top. Built when its key combination is pressed, destroyed when it closes (Escape, the focus
//!   elsewhere, a note opened), so no hidden WebView keeps WebView2 alive (ADR 0010).
//!
//! Windows open hidden and show themselves once their view has rendered (`window_ready`), so no
//! empty white frame flashes up; a fallback shows them after a few seconds in any case.
//!
//! On Windows a hidden or minimized window tells its WebView2 so (invisible, memory target low),
//! and shown again the opposite, in pairs through [`sight`] (`ui::presence` of the core).
//!
//! Whatever would end an editor (closing, deleting from the notes area, quitting, Hangar's
//! `flush`) first lets it save what was just typed: only its view has that text (`replies`).

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Serialize, Serializer};
use tauri::{
    AppHandle, Emitter as _, LogicalSize, Manager as _, Runtime, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, Window, WindowEvent,
};

use crate::sticky_tabs::{self, TabState};
use crate::tray::untitled_label;
use hangar_note_core::bounds::{self, Area, Frame, Note, Screen};
use hangar_note_core::dictation::DictationService;
use hangar_note_core::export::ExportError;
use hangar_note_core::family::FamilyError;
use hangar_note_core::fsio::StorageCode;
use hangar_note_core::images::{
    ImageError, IMAGE_MISSING_CODE, IMAGE_TOO_LARGE_CODE, IMAGE_TYPE_CODE,
};
use hangar_note_core::import::ImportError;
use hangar_note_core::locked::{is_sticky_label, LockedNotes};
use hangar_note_core::meta::{Bounds, MetaError, NoteColor, NoteLook, MAX_SIDE};
use hangar_note_core::notes::{
    check_id, is_folder_key, NoteFolder, NotesError, GENERAL_KEY, MAX_NOTE_BYTES, READ_ONLY_CODE,
};
use hangar_note_core::notices::NoticesError;
use hangar_note_core::replies::{
    self, Asked, DeleteStep, NoteReply, QuitMemory, QuitStep, Replies,
};
use hangar_note_core::requests::{HubAtStart, HubRequest, Requests};
use hangar_note_core::service::{
    inbox_deleted, merge_codes, way, BulkChange, NoteKey, NoteTarget, NotesService, OpenedNote,
    ServiceError, Way,
};
use hangar_note_core::settings::{SettingsError, SettingsStore, Theme};
pub use hangar_note_core::ui::building::BuildFlag as HubBuild;
use hangar_note_core::ui::hub_life::{GoneStep, HubPhase, SavedStep, ShowStep};
pub use hangar_note_core::ui::hub_life::{HubLife, HubTimer, HUB_CLOSE_AFTER};
pub use hangar_note_core::ui::new_note::NewNoteGate;
use hangar_note_core::ui::new_note::{new_note_step, NewNoteStep};
pub use hangar_note_core::ui::peek::Peeks;
use hangar_note_core::ui::peek::PEEK_FOR;
pub use hangar_note_core::ui::presence::Presences;
use hangar_note_core::ui::presence::{sighting_of, Sighting};
pub use hangar_note_core::ui::quick_search::SearchLife;
use hangar_note_core::ui::quick_search::SearchStep;
use hangar_note_core::ui::tabs;
use hangar_note_core::update::UpdateCode;
use hangar_note_core::vault::desk::{self, Desk};

pub const HUB_LABEL: &str = "hub";
/// The quick search window (ADR 0017).
pub const SEARCH_LABEL: &str = "search";
pub const NOTE_PREFIX: &str = "note-";
/// The one app URL; `src/main.tsx` picks the view by the window's label.
const APP_URL: &str = "index.html";
const TITLE: &str = hangar_note_core::ui::titles::APP_NAME;
/// The longest note title a sticky window's title carries; the taskbar shows little more.
#[cfg(test)]
const MAX_TITLE_CHARS: usize = hangar_note_core::ui::titles::WINDOW_TITLE_CHARS;
const HUB_WIDTH: f64 = 980.0;
const HUB_HEIGHT: f64 = 660.0;
const HUB_MIN_WIDTH: f64 = 420.0;
const HUB_MIN_HEIGHT: f64 = 420.0;
/// Quiet time after the last move or resize before the place is written.
pub const BOUNDS_DELAY: Duration = Duration::from_millis(500);
/// A window whose view never reported ready is shown after this anyway.
const SHOW_FALLBACK: Duration = Duration::from_secs(4);
/// How long quitting waits for the remembered places to be written.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(2);
/// How long deleting, quitting and `flush` wait for an editor to save before going ahead.
pub const NOTE_REPLY_TIMEOUT: Duration = FLUSH_TIMEOUT;

/// To the notes area, without payload: notes changed, reload the list.
pub const NOTES_CHANGED_EVENT: &str = "notes-changed";
/// To every window, without payload: Hangar Drive's sync status changed (ADR 0006); each reads its
/// part with `drive_sync_status`. Sent only when the view differs from the last one.
pub const DRIVE_SYNC_CHANGED_EVENT: &str = "drive-sync-changed";
/// To every window, without payload: the settings changed. Each reads its own view again
/// (`settings_view.rs` says why nothing is sent along).
pub const SETTINGS_CHANGED_EVENT: &str = "settings-changed";
/// To the notes area: requests wait (`take_hub_requests`), or "This project" changed.
pub const HUB_REQUESTS_EVENT: &str = "hub-requests";
/// To a sticky note: the system asked it to close (Alt+F4); it saves, then calls `close_note`.
pub const CLOSE_REQUESTED_EVENT: &str = "note-close-requested";
/// To a sticky note: the notes area deletes it. It saves, then deletes itself, or reports the
/// failed save (`note_flushed`).
pub const DELETE_REQUESTED_EVENT: &str = "note-delete-requested";
/// To every editor (sticky notes and the notes area) before quitting or on Hangar's `flush`:
/// save, then answer with `note_flushed`.
pub const FLUSH_REQUESTED_EVENT: &str = "note-flush-requested";
/// To a sticky note, with its new color: the notes area changed it.
pub const LOOK_CHANGED_EVENT: &str = "note-look-changed";
/// To a sticky window, without payload: the notes area made it show always (ADR 0052).
pub const RULE_CLEARED_EVENT: &str = "note-rule-cleared";
/// To a sticky note, without payload: another program (Hangar) changed a file of its scope
/// (ADR 0005). It reads its note again (`get_sticky`) and, without unsaved typing, shows the new
/// text when the version differs; with unsaved typing its next save gets `changed`.
pub const NOTE_CHANGED_OUTSIDE_EVENT: &str = "note-changed-outside";
/// Debug builds only: the seconds a hidden notes area waits before it closes, instead of
/// [`HUB_CLOSE_AFTER`], so an isolated measurement need not wait five minutes.
pub const HUB_CLOSE_AFTER_ENV: &str = "HANGAR_NOTE_HUB_CLOSE_AFTER_SECS";

/// What the frontend receives for [`AppError::NotSaved`].
pub const NOT_SAVED_CODE: &str = "not-saved";
/// A tab to be closed did not answer (ADR 0043); asking again closes it.
pub const NO_ANSWER_CODE: &str = "no-answer";
pub use hangar_note_core::service::{NOT_OPEN_CODE, ON_DESKTOP_CODE};
/// A window asked for something only another window may do.
pub const NOT_ALLOWED_CODE: &str = "not-allowed";
pub const AUTOSTART_CODE: &str = "autostart";
pub const CLIPBOARD_CODE: &str = "clipboard";
pub const WINDOW_CODE: &str = "window";
pub const TASK_CODE: &str = "task";
pub const NOT_A_PATH_CODE: &str = "not-a-path";

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("This window may not change that note")]
    NotAllowed,
    /// A sticky note's menu texts while the notes area's stand (`tray::LabelsCall::Kept`): the
    /// window gets `not-allowed`, the log nothing, since every sticky note sends its texts on each
    /// settings change.
    #[error("The menu texts stay as the notes area set them")]
    LabelsKept,
    #[error("The open note could not save its text")]
    NotSaved,
    #[error("The view of a tab did not answer")]
    NoAnswer,
    #[error(transparent)]
    Service(#[from] ServiceError),
    #[error(transparent)]
    Settings(#[from] SettingsError),
    #[error(transparent)]
    Export(#[from] ExportError),
    /// An image pasted into a private note or linked by one (ADR 0038).
    #[error(transparent)]
    Image(#[from] ImageError),
    /// A file attached to a private note (ADR 0065).
    #[error(transparent)]
    Attach(#[from] hangar_note_core::attachments::AttachError),
    /// A desk set (ADR 0048).
    #[error(transparent)]
    Sets(#[from] hangar_note_core::sets::SetError),
    /// The locked private notes (ADR 0053).
    #[error(transparent)]
    Locked(#[from] hangar_note_core::locked::views::SessionError),
    /// A text snippet (ADR 0072).
    #[error(transparent)]
    Snippets(#[from] hangar_note_core::snippets::SnippetError),
    /// The shared project notes (ADR 0021).
    #[error(transparent)]
    Vault(#[from] hangar_note_core::vault::VaultError),
    /// Moving a note between the private and the shared notes (ADR 0021).
    #[error(transparent)]
    Move(#[from] hangar_note_core::vault::moves::MoveError),
    /// Starting a sister app or opening its product page (ADR 0013).
    #[error(transparent)]
    Family(#[from] FamilyError),
    /// Reading the third-party notices from the program's resources (ADR 0026).
    #[error(transparent)]
    Notices(#[from] NoticesError),
    /// The Markdown import (ADR 0029): the chosen folder or the notes it makes.
    #[error(transparent)]
    Import(#[from] ImportError),
    /// The Markdown import's session: one at a time, named by its token.
    #[error(transparent)]
    ImportSession(#[from] crate::import::ImportCommandError),
    /// Checking for or installing an update of the app (ADR 0014).
    #[error("Update: {}", .0.as_str())]
    Update(UpdateCode),
    #[error("Start with the system: {0}")]
    Autostart(String),
    #[error("Clipboard: {0}")]
    Clipboard(String),
    #[error("Background task aborted: {0}")]
    Task(String),
    #[error("Window: {0}")]
    Tauri(#[from] tauri::Error),
}

impl From<NotesError> for AppError {
    fn from(error: NotesError) -> Self {
        Self::Service(error.into())
    }
}

impl From<MetaError> for AppError {
    fn from(error: MetaError) -> Self {
        Self::Service(error.into())
    }
}

/// A shared note's color (ADR 0021): the vault's error, or `meta.json`'s as for a private note.
impl From<hangar_note_core::vault::looks::LookError> for AppError {
    fn from(error: hangar_note_core::vault::looks::LookError) -> Self {
        use hangar_note_core::vault::looks::LookError;
        match error {
            LookError::Vault(error) => Self::Vault(error),
            LookError::Meta(error) => error.into(),
        }
    }
}

/// The earlier versions of a shared note (ADR 0023): the vault's error, the history's, or a note on
/// the desktop, each with the code the private notes' versions answer.
impl From<hangar_note_core::vault::versions::VersionsError> for AppError {
    fn from(error: hangar_note_core::vault::versions::VersionsError) -> Self {
        use hangar_note_core::vault::versions::VersionsError;
        match error {
            VersionsError::Vault(error) => Self::Vault(error),
            VersionsError::History(error) => Self::Service(error.into()),
            VersionsError::OnDesktop => Self::Service(ServiceError::OnDesktop),
        }
    }
}

impl AppError {
    /// The fixed code of a storage failure (`denied`, `disk-full`, `too-large`, `not-found`,
    /// `io`), from every store the commands reach.
    pub fn storage_code(&self) -> Option<StorageCode> {
        match self {
            Self::Service(ServiceError::Notes(error)) => error.storage_code(),
            Self::Service(ServiceError::Meta(error)) => error.storage_code(),
            Self::Service(ServiceError::Categories(error)) => error.storage_code(),
            Self::Import(ImportError::Service(ServiceError::Notes(error))) => error.storage_code(),
            Self::Settings(error) => error.storage_code(),
            Self::Export(error) => error.storage_code(),
            Self::Image(ImageError::Notes(error)) => error.storage_code(),
            Self::Attach(hangar_note_core::attachments::AttachError::Notes(error)) => {
                error.storage_code()
            }
            _ => None,
        }
    }

    /// The fixed code of every error (security review B4): the window never gets a text.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotAllowed | Self::LabelsKept => NOT_ALLOWED_CODE,
            Self::NotSaved => NOT_SAVED_CODE,
            Self::NoAnswer => NO_ANSWER_CODE,
            Self::Service(error) => error.code(),
            Self::Settings(error) => error.code(),
            Self::Export(ExportError::NotAPath) => NOT_A_PATH_CODE,
            Self::Export(error) => error
                .storage_code()
                .map_or(hangar_note_core::notes::INVALID_CODE, StorageCode::as_str),
            Self::Image(error) => error.code(),
            Self::Attach(error) => error.code(),
            Self::Family(error) => error.code(),
            Self::Notices(error) => error.code(),
            Self::Import(error) => error.code(),
            Self::ImportSession(error) => error.code(),
            Self::Vault(error) => error.code(),
            Self::Locked(error) => error.code(),
            Self::Sets(error) => error.code(),
            Self::Snippets(error) => error.code(),
            Self::Move(error) => error.code(),
            Self::Update(code) => code.as_str(),
            Self::Autostart(_) => AUTOSTART_CODE,
            Self::Clipboard(_) => CLIPBOARD_CODE,
            Self::Task(_) => TASK_CODE,
            Self::Tauri(_) => WINDOW_CODE,
        }
    }

    /// The log line of an error, `None` for the answers that are part of normal work (read only,
    /// another editor, a change from outside, an image that is none or gone, a sticky note's menu
    /// texts). Its text holds no path
    /// below the notes root and no title: storage errors describe themselves by scope key, kind of
    /// file and OS error number (`fsio::storage_log`, B3).
    pub fn log_line(&self) -> Option<String> {
        let code = self.code();
        let expected = [
            READ_ONLY_CODE,
            ON_DESKTOP_CODE,
            NOT_OPEN_CODE,
            NOT_SAVED_CODE,
            hangar_note_core::notes::CHANGED_CODE,
            // A window that asked just before the locked notes locked.
            hangar_note_core::locked::views::LATE_CODE,
            hangar_note_core::locked::views::NO_VIEW_CODE,
            IMAGE_TYPE_CODE,
            IMAGE_TOO_LARGE_CODE,
            IMAGE_MISSING_CODE,
        ];
        let quiet = matches!(
            self,
            Self::LabelsKept | Self::Service(ServiceError::Shared(_))
        ) || expected.contains(&code);
        (!quiet).then(|| format!("hangar-note: {code}: {self}"))
    }
}

/// Every command error reaches the window through here, once, as its code only; its text goes to
/// the log at this one place, so no command can forget it.
impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if let Some(line) = self.log_line() {
            eprintln!("{line}");
        }
        serializer.serialize_str(self.code())
    }
}

/// The native theme of a window (title bar, scroll bars, the WebView's own menus) for the app's
/// theme setting; `None` follows the system.
pub fn native_theme(theme: Theme) -> Option<tauri::Theme> {
    match theme {
        Theme::System => None,
        Theme::Light => Some(tauri::Theme::Light),
        Theme::Dark => Some(tauri::Theme::Dark),
    }
}

fn current_theme<R: Runtime>(app: &AppHandle<R>) -> Option<tauri::Theme> {
    app.try_state::<SettingsStore>()
        .and_then(|settings| native_theme(settings.get().theme))
}

/// Whether a WebView may go to `url` (security review H5): only the app's own pages, and in a
/// debug build the dev server's. Tauri serves the app as `tauri://localhost` on macOS and Linux
/// and as `http://tauri.localhost` (or `https://` with `useHttpsScheme`) on Windows. A link in a
/// note, a script or a redirect never turns a window with the app's commands into a web page.
pub fn navigation_allowed(url: &tauri::Url, windows: bool, dev: Option<&tauri::Url>) -> bool {
    let own = match url.scheme() {
        "tauri" => url.host_str() == Some("localhost") && url.port().is_none(),
        "http" | "https" if windows => {
            url.host_str() == Some("tauri.localhost") && url.port().is_none()
        }
        _ => false,
    };
    own || dev.is_some_and(|dev| url.origin() == dev.origin())
}

/// The WebView2 data folder of an isolated debug start (`access::DATA_ENV`); `None` keeps Tauri's
/// default, the app's local data folder. Every window gets the same one, so all keep sharing one
/// WebView2 environment and one browser process.
#[derive(Debug, Default)]
pub struct WebviewData(pub Option<std::path::PathBuf>);

fn with_data_directory<'a, R: Runtime, M: tauri::Manager<R>>(
    app: &AppHandle<R>,
    builder: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    match app
        .try_state::<WebviewData>()
        .and_then(|data| data.0.clone())
    {
        Some(folder) => builder.data_directory(folder),
        None => builder,
    }
}

/// How long a hidden notes area waits: [`HUB_CLOSE_AFTER`], or in a debug build the whole seconds
/// of [`HUB_CLOSE_AFTER_ENV`] (at least one).
pub fn close_after_from(env: Option<&str>, debug: bool) -> Duration {
    env.filter(|_| debug)
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map_or(HUB_CLOSE_AFTER, |seconds| {
            Duration::from_secs(seconds.max(1))
        })
}

pub fn hub_close_after() -> Duration {
    close_after_from(
        std::env::var(HUB_CLOSE_AFTER_ENV).ok().as_deref(),
        cfg!(debug_assertions),
    )
}

/// Every window this app builds gets the filter; the dev server only in debug builds.
fn with_navigation_filter<'a, R: Runtime, M: tauri::Manager<R>>(
    app: &AppHandle<R>,
    builder: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    let dev = if cfg!(debug_assertions) {
        app.config().build.dev_url.clone()
    } else {
        None
    };
    builder.on_navigation(move |url| {
        let allowed = navigation_allowed(url, cfg!(windows), dev.as_ref());
        if !allowed {
            // The scheme only: a URL can carry a note's text.
            eprintln!("hangar-note: navigation to a {} URL refused", url.scheme());
        }
        allowed
    })
}

fn hub_on_top<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<SettingsStore>()
        .is_some_and(|settings| settings.get().hub_on_top)
}

/// Applies the theme setting to every open window. On Linux and macOS the theme is app-wide.
pub fn apply_theme<R: Runtime>(app: &AppHandle<R>, theme: Theme) {
    for window in app.webview_windows().values() {
        if let Err(error) = window.set_theme(native_theme(theme)) {
            eprintln!("hangar-note: window theme not changed: {error}");
        }
    }
}

pub fn sticky_label(key: &NoteKey) -> String {
    format!("{NOTE_PREFIX}{}-{}", key.scope, key.id)
}

/// The note of a sticky window's label, `None` for any other window. The ID must be in its
/// normal (lowercase) form, so one note never has two labels.
pub fn sticky_of(label: &str) -> Option<NoteKey> {
    let rest = label.strip_prefix(NOTE_PREFIX)?;
    let (scope, id) = if let Some(id) = rest.strip_prefix(&format!("{GENERAL_KEY}-")) {
        (GENERAL_KEY, id)
    } else {
        let scope = rest.get(..32)?;
        let id = rest.get(32..)?.strip_prefix('-')?;
        (scope, id)
    };
    if !is_folder_key(scope) || scope != scope.to_ascii_lowercase() {
        return None;
    }
    let normal = check_id(id).ok()?;
    (normal == id).then(|| NoteKey {
        scope: scope.to_owned(),
        id: normal,
    })
}

/// Whether `label` is a sticky note's window: a private note's (`note-<scope>-<id>`) or a shared
/// note's (`shared-note-<n>`, ADR 0021 and 0022, `vault::desk`).
pub fn is_sticky(label: &str) -> bool {
    sticky_of(label).is_some() || desk::is_label(label)
}

/// Whether the window lies on the desktop as a note of any kind, a locked one too (ADR 0053). That
/// one saves, closes and is named by commands of its own (`locked`), so [`is_sticky`] leaves it out.
fn is_on_desktop(label: &str) -> bool {
    is_sticky(label) || is_sticky_label(label)
}

/// The `meta.json` entry of the sticky window `label`: a private note's from its label, a shared
/// note's from the desk of this run.
fn meta_key_of<R: Runtime>(app: &AppHandle<R>, label: &str) -> Option<NoteKey> {
    if let Some(key) = sticky_of(label) {
        return Some(key);
    }
    let target = app.try_state::<Desk>()?.target(label)?;
    Some(NoteKey {
        scope: target.scope,
        id: target.id,
    })
}

/// Whether the window `label` may act on `key`: the notes area on every note, a sticky note only
/// on its own. A compromised sticky view thus cannot read or delete other notes.
pub fn may_touch(label: &str, key: &NoteKey) -> bool {
    label == HUB_LABEL || sticky_of(label).as_ref() == Some(key)
}

/// The key of `folder` and `id`, if the window `label` may act on that note.
/// Whether a rename from the window `label` takes the links to the note along (ADR 0016): only a
/// title the person chose in the notes area. A rename writes other notes then, which a sticky
/// note must never cause (security review); a sticky note's rename by the person still ends its
/// automatic title.
pub fn relinks(label: &str, by_person: bool) -> bool {
    by_person && label == HUB_LABEL
}

pub fn checked_key(label: &str, folder: &NoteFolder, id: &str) -> Result<NoteKey, AppError> {
    let key = NotesService::key(folder, id)?;
    if may_touch(label, &key) {
        Ok(key)
    } else {
        Err(AppError::NotAllowed)
    }
}

/// Whether the window `label` may put `text` on the clipboard (`copy_text`): the notes area and a
/// sticky note (a private or a shared note's), each for text of at most one note ([`MAX_NOTE_BYTES`]). Only the length is looked
/// at; the text itself never reaches an error or a log. Never from a window with locked notes
/// (`shows_locked`): theirs goes through `locked_copy` only, out of the clipboard's history.
pub fn check_copy(label: &str, text: &str, shows_locked: bool) -> Result<(), AppError> {
    if shows_locked || (label != HUB_LABEL && !is_sticky(label)) {
        return Err(AppError::NotAllowed);
    }
    if text.len() > MAX_NOTE_BYTES {
        return Err(NotesError::TooLarge {
            size: text.len(),
            max: MAX_NOTE_BYTES,
        }
        .into());
    }
    Ok(())
}

/// Collects values per key and hands each out once it has been quiet for `delay`. Pure, so the
/// timing is testable with made-up instants.
#[derive(Debug)]
pub struct Debouncer<V> {
    delay: Duration,
    pending: HashMap<String, (V, Instant)>,
}

impl<V> Debouncer<V> {
    pub fn new(delay: Duration) -> Self {
        Self {
            delay,
            pending: HashMap::new(),
        }
    }

    /// Replaces the pending value of `key` and restarts its quiet time.
    pub fn push(&mut self, key: String, value: V, now: Instant) {
        self.pending.insert(key, (value, now));
    }

    /// The values quiet for at least `delay` at `now`, removed from the pending set.
    pub fn due(&mut self, now: Instant) -> Vec<(String, V)> {
        let ready: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, (_, at))| now.saturating_duration_since(*at) >= self.delay)
            .map(|(key, _)| key.clone())
            .collect();
        ready
            .into_iter()
            .filter_map(|key| self.pending.remove(&key).map(|(value, _)| (key, value)))
            .collect()
    }

    /// The pending value of `key` (or all, for `None`), whatever its quiet time.
    pub fn take(&mut self, key: Option<&str>) -> Vec<(String, V)> {
        match key {
            Some(key) => self
                .pending
                .remove_entry(key)
                .map(|(key, (value, _))| vec![(key, value)])
                .unwrap_or_default(),
            None => self
                .pending
                .drain()
                .map(|(key, (value, _))| (key, value))
                .collect(),
        }
    }

    /// When the next value becomes due.
    pub fn next_due(&self) -> Option<Instant> {
        self.pending.values().map(|(_, at)| *at + self.delay).min()
    }
}

enum BoundsMessage {
    /// A window's new place, with the `meta.json` entry it belongs to and whether the window was
    /// rolled up when it was seen (ADR 0034).
    Moved(String, NoteKey, Bounds, bool),
    /// Write what is pending for one window (or all) now, then answer.
    Flush(Option<String>, mpsc::Sender<()>),
}

/// Writes the places of sticky notes on a thread of its own, [`BOUNDS_DELAY`] after the last
/// move: dragging a window sends dozens of events per second.
#[derive(Debug)]
pub struct BoundsSaver {
    sender: mpsc::Sender<BoundsMessage>,
}

impl BoundsSaver {
    pub fn start(service: Arc<NotesService>) -> Self {
        let (sender, receiver) = mpsc::channel::<BoundsMessage>();
        std::thread::spawn(move || {
            let mut pending = Debouncer::new(BOUNDS_DELAY);
            let save = |items: Vec<(String, (NoteKey, Bounds, bool))>| {
                for (_, (key, seen, rolled)) in items {
                    // A rolled-up window keeps the full height of its note (ADR 0034).
                    let result = service.meta().update(&key.scope, &key.id, |look| {
                        look.bounds = Some(bounds::remember(look.bounds, seen, rolled));
                    });
                    if let Err(error) = result {
                        eprintln!("hangar-note: window place not saved: {error}");
                    }
                }
            };
            loop {
                let message = match pending.next_due() {
                    Some(due) => {
                        receiver.recv_timeout(due.saturating_duration_since(Instant::now()))
                    }
                    None => receiver.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                match message {
                    Ok(BoundsMessage::Moved(label, key, bounds, rolled)) => {
                        pending.push(label, (key, bounds, rolled), Instant::now())
                    }
                    Ok(BoundsMessage::Flush(label, done)) => {
                        save(pending.take(label.as_deref()));
                        let _ = done.send(());
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {
                        save(pending.take(None));
                        return;
                    }
                }
                save(pending.due(Instant::now()));
            }
        });
        Self { sender }
    }

    /// The window `label`, which shows the note of the `meta.json` entry `key`, moved or resized;
    /// `rolled` tells whether it is rolled up (ADR 0034), so its small height is not written.
    pub fn moved(&self, label: String, key: NoteKey, bounds: Bounds, rolled: bool) {
        let _ = self
            .sender
            .send(BoundsMessage::Moved(label, key, bounds, rolled));
    }

    /// Writes what is pending for `label` (or every window) and waits for it, at most
    /// [`FLUSH_TIMEOUT`].
    pub fn flush(&self, label: Option<&str>) {
        let (done, wait) = mpsc::channel();
        if self
            .sender
            .send(BoundsMessage::Flush(label.map(str::to_owned), done))
            .is_ok()
        {
            let _ = wait.recv_timeout(FLUSH_TIMEOUT);
        }
    }
}

/// How long after the last step a new text size is written.
pub const TEXT_SIZE_SAVE_AFTER: Duration = Duration::from_millis(500);

/// Writes a new text size (ADR 0042) on one thread of its own, once its steps pause. A change
/// that arrives while it writes waits in the channel and is written next.
#[derive(Debug)]
pub struct TextSizeSaver {
    sender: mpsc::Sender<()>,
}

impl TextSizeSaver {
    pub fn start(delay: Duration, save: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("text-size-saver".to_owned())
            .spawn(move || {
                while receiver.recv().is_ok() {
                    while receiver.recv_timeout(delay).is_ok() {}
                    save();
                }
            })?;
        Ok(Self { sender })
    }

    /// The size changed: write it once the steps pause. Were the thread gone, the app's end
    /// would still write it.
    pub fn changed(&self) {
        let _ = self.sender.send(());
    }
}

/// The sticky windows that are rolled up to their title bar now (ADR 0034). The window's own
/// height says it too, but only this answers at once for events that arrive while the window
/// still changes its size.
#[derive(Debug, Default)]
pub struct RolledNotes(Mutex<HashSet<String>>);

impl RolledNotes {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn contains(&self, label: &str) -> bool {
        self.lock().contains(label)
    }

    pub fn set(&self, label: &str, rolled: bool) {
        if rolled {
            self.lock().insert(label.to_owned());
        } else {
            self.lock().remove(label);
        }
    }
}

fn set_rolled<R: Runtime>(app: &AppHandle<R>, label: &str, rolled: bool) {
    if let Some(state) = app.try_state::<RolledNotes>() {
        state.set(label, rolled);
    }
}

pub fn is_rolled<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    app.try_state::<RolledNotes>()
        .is_some_and(|state| state.contains(label))
}

fn area_of(monitor: &tauri::Monitor) -> Area {
    let scale = monitor.scale_factor().max(0.1);
    let work = monitor.work_area();
    Area {
        x: f64::from(work.position.x) / scale,
        y: f64::from(work.position.y) / scale,
        width: f64::from(work.size.width) / scale,
        height: f64::from(work.size.height) / scale,
    }
}

/// Work areas of all monitors and of the primary one, in logical pixels. With monitors of
/// different scaling the logical coordinates are an approximation ([UNVERIFIED] how far off they
/// are on mixed-DPI setups).
fn monitors<R: Runtime>(app: &AppHandle<R>) -> (Vec<Area>, Option<Area>) {
    let all = app
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(area_of)
        .collect();
    let primary = app.primary_monitor().ok().flatten().as_ref().map(area_of);
    (all, primary)
}

fn screen_of(monitor: &tauri::Monitor) -> Screen {
    let work = monitor.work_area();
    Screen {
        x: f64::from(work.position.x),
        y: f64::from(work.position.y),
        width: f64::from(work.size.width),
        height: f64::from(work.size.height),
        scale: monitor.scale_factor(),
    }
}

/// Work areas of all monitors and of the primary one, in physical pixels with each monitor's scale
/// (ADR 0018): unlike logical ones, these coordinates name one place on every setup.
fn screens<R: Runtime>(app: &AppHandle<R>) -> (Vec<Screen>, Option<Screen>) {
    let all = app
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(screen_of)
        .collect();
    let primary = app.primary_monitor().ok().flatten().as_ref().map(screen_of);
    (all, primary)
}

/// The work areas of all monitors in logical pixels.
pub(crate) fn areas<R: Runtime>(app: &AppHandle<R>) -> Vec<Area> {
    monitors(app).0
}

/// Puts an existing sticky window where and how `look` says: place, size, "keep on top" and
/// rolled up, as `build_sticky` does for a new one. For a tab that takes over (ADR 0043).
pub(crate) fn place_sticky<R: Runtime>(
    window: &WebviewWindow<R>,
    look: &NoteLook,
) -> Result<(), AppError> {
    let app = window.app_handle();
    let (all, primary) = monitors(app);
    let placement = bounds::place(look.bounds, &all, primary);
    set_rolled(app, window.label(), look.rolled_up);
    fit_window(window, placement.width, placement.height, look.rolled_up)?;
    if let Some((x, y)) = placement.position {
        window.set_position(tauri::LogicalPosition::new(x, y))?;
    }
    window.set_always_on_top(look.on_top)?;
    bring_back(window);
    Ok(())
}

/// A sticky window as the tidying up sees it: its outer frame in physical pixels and its size in
/// logical ones. `None` while minimized or maximized, or when the system does not answer.
fn tidy_note<R: Runtime>(window: &WebviewWindow<R>) -> Option<Note> {
    if window.is_minimized().unwrap_or(true) || window.is_maximized().unwrap_or(false) {
        return None;
    }
    let scale = window.scale_factor().ok()?;
    let position = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    let logical = size.to_logical::<f64>(scale);
    Some(Note {
        frame: Frame {
            x: f64::from(position.x),
            y: f64::from(position.y),
            width: f64::from(size.width),
            height: f64::from(size.height),
        },
        width: logical.width,
        height: logical.height,
    })
}

/// Moves the window to a place in physical pixels. The move is reported as `Moved`, so the
/// place is written like one dragged there.
fn move_to<R: Runtime>(window: &WebviewWindow<R>, (x, y): (f64, f64)) {
    // The values come from monitors' work areas and window positions; `as i32` saturates and
    // turns NaN into 0, so even a broken report cannot wrap around.
    let at = tauri::PhysicalPosition::new(x.round() as i32, y.round() as i32);
    if let Err(error) = window.set_position(at) {
        eprintln!("hangar-note: sticky note not moved: {error}");
    }
}

/// A sticky window whose header no monitor shows (a monitor was unplugged, the resolution or the
/// scaling changed) comes back onto the primary monitor at its size (`bounds::rescue`).
pub(crate) fn bring_back<R: Runtime>(window: &WebviewWindow<R>) {
    let Some(note) = tidy_note(window) else {
        return;
    };
    let (all, primary) = screens(window.app_handle());
    if let Some(place) = bounds::rescue(&note, &all, primary) {
        move_to(window, place);
    }
}

/// "Arrange sticky notes" (ADR 0018): every sticky note comes to the front, in columns from the
/// right edge of the primary monitor, each at its size, in the order they stood
/// (`bounds::arrange`, `bounds::reading_order`); minimized ones are restored first. One its
/// project hides stays hidden and keeps its place (ADR 0028): arranging is for what is in sight.
pub fn arrange_stickies<R: Runtime>(app: &AppHandle<R>) {
    let (all, primary) = screens(app);
    let Some(screen) = primary.or_else(|| all.first().copied()) else {
        return;
    };
    let mut notes: Vec<(String, WebviewWindow<R>, Note)> = app
        .webview_windows()
        .into_iter()
        .filter(|(label, _)| {
            is_on_desktop(label)
                && !crate::project_sticky::is_hidden(app, label)
                && !sticky_tabs::is_behind(app, label)
        })
        .filter_map(|(label, window)| {
            if window.is_minimized().unwrap_or(false) {
                let _ = window.unminimize();
            }
            tidy_note(&window).map(|note| (label, window, note))
        })
        .collect();
    notes.sort_by(|a, b| bounds::reading_order(&a.2.frame, &b.2.frame).then(a.0.cmp(&b.0)));
    let sizes: Vec<Note> = notes.iter().map(|(_, _, note)| *note).collect();
    for ((_, window, _), place) in notes.iter().zip(bounds::arrange(&sizes, &screen)) {
        move_to(window, place);
    }
    for (_, window, _) in &notes {
        show_and_focus(window);
    }
}

/// What rolling a sticky note up or out came to (ADR 0034).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RollAnswer {
    /// How the window stands now.
    pub rolled_up: bool,
    /// Whether the state is written to `meta.json`. Only a note that was rolled out can answer
    /// false: it opens anyway, so a failed write never hides a note's text, and the window says so.
    pub saved: bool,
}

/// Sets a sticky window's height limits and size for the rolled-up state (title bar high, the
/// height not draggable, the width free) or the ordinary one. Each step is ordered so that the
/// size asked for is always inside the limits set at that moment.
fn fit_window<R: Runtime>(
    window: &WebviewWindow<R>,
    width: f64,
    full_height: f64,
    rolled: bool,
) -> Result<(), AppError> {
    let side = |height: f64| LogicalSize::new(MAX_SIDE, height);
    if rolled {
        window.set_min_size(Some(LogicalSize::new(
            bounds::MIN_WIDTH,
            bounds::ROLLED_HEIGHT,
        )))?;
        window.set_size(LogicalSize::new(width, bounds::ROLLED_HEIGHT))?;
        window.set_max_size(Some(side(bounds::ROLLED_HEIGHT)))?;
    } else {
        window.set_max_size(None::<LogicalSize<f64>>)?;
        window.set_min_size(Some(LogicalSize::new(
            bounds::MIN_WIDTH,
            bounds::MIN_HEIGHT,
        )))?;
        window.set_size(LogicalSize::new(width, full_height))?;
    }
    Ok(())
}

/// What a roll request does to a window that is rolled up now or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RollPlan {
    Nothing,
    Roll,
    Unroll,
}

/// The plan for a window that is (`rolled_now`) or is not rolled up, asked to be (`want`) or not.
pub fn roll_plan(rolled_now: bool, want: bool) -> RollPlan {
    match (rolled_now, want) {
        (true, true) | (false, false) => RollPlan::Nothing,
        (false, true) => RollPlan::Roll,
        (true, false) => RollPlan::Unroll,
    }
}

/// Rolls the sticky note of `window` up to its title bar or out again (ADR 0034).
///
/// Rolling up writes the state and the window's full height to `meta.json` first and changes the
/// window only when that worked, so a failed write leaves the note open and says so. Rolling out
/// changes the window first and writes afterwards: the note's text is never kept hidden by a
/// failure, which shows in the answer's `saved`. The window grows from its top edge and moves up
/// only as far as it needs to stay on its monitor.
pub fn roll_sticky<R: Runtime>(
    window: &WebviewWindow<R>,
    service: &NotesService,
    key: &NoteKey,
    rolled: bool,
) -> Result<RollAnswer, AppError> {
    let app = window.app_handle();
    let label = window.label();
    // Asking for the state the window has changes nothing at all: not its size, not its place,
    // not `meta.json` (a view in doubt about the state asks to roll out; ADR 0034).
    if roll_plan(is_rolled(app, label), rolled) == RollPlan::Nothing {
        return Ok(RollAnswer {
            rolled_up: rolled,
            saved: true,
        });
    }
    if window.is_minimized().unwrap_or(false) {
        window.unminimize()?;
    }
    let scale = window.scale_factor()?;
    let size = window.inner_size()?.to_logical::<f64>(scale);
    if rolled {
        let at = window.outer_position()?.to_logical::<f64>(scale);
        let seen = Bounds {
            x: at.x,
            y: at.y,
            width: size.width,
            height: size.height,
        };
        service.meta().update(&key.scope, &key.id, |look| {
            look.rolled_up = true;
            if seen.plausible() {
                look.bounds = Some(seen);
            }
        })?;
        set_rolled(app, label, true);
        if let Err(error) = fit_window(window, size.width, size.height, true) {
            // Back to what it was: the note stays open, the person is told.
            set_rolled(app, label, false);
            let _ = fit_window(window, size.width, size.height, false);
            if let Err(undo) = service
                .meta()
                .update(&key.scope, &key.id, |look| look.rolled_up = false)
            {
                eprintln!("hangar-note: rolled-up state not undone: {undo}");
            }
            return Err(error);
        }
        return Ok(RollAnswer {
            rolled_up: true,
            saved: true,
        });
    }
    let height = bounds::full_height(service.meta().get(&key.scope, &key.id).bounds);
    let frame = {
        let at = window.outer_position()?;
        let outer = window.outer_size()?;
        Frame {
            x: f64::from(at.x),
            y: f64::from(at.y),
            width: f64::from(outer.width),
            height: f64::from(outer.height),
        }
    };
    fit_window(window, size.width, height, false)?;
    let (all, _) = screens(app);
    if let Some(place) = bounds::unrolled_place(&frame, height, &all) {
        move_to(window, place);
    }
    set_rolled(app, label, false);
    let saved = match service
        .meta()
        .update(&key.scope, &key.id, |look| look.rolled_up = false)
    {
        Ok(_) => true,
        Err(error) => {
            eprintln!("hangar-note: rolled-out state not saved: {error}");
            false
        }
    };
    Ok(RollAnswer {
        rolled_up: false,
        saved,
    })
}

/// The current place of a window in logical pixels; `None` while minimized or maximized, whose
/// coordinates are no place to remember (Windows moves minimized windows to -32000).
pub(crate) fn window_bounds<R: Runtime>(window: &Window<R>) -> Option<Bounds> {
    if window.is_minimized().unwrap_or(true) || window.is_maximized().unwrap_or(false) {
        return None;
    }
    let scale = window.scale_factor().ok()?;
    let position = window.outer_position().ok()?.to_logical::<f64>(scale);
    let size = window.inner_size().ok()?.to_logical::<f64>(scale);
    let bounds = Bounds {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
    };
    bounds.plausible().then_some(bounds)
}

/// Tells the window's WebView that the window was shown or concealed, once per change and always
/// in pairs (`ui::presence`). Windows only: elsewhere the WebView is left as it is.
///
/// A concealed window also stops recording (ADR 0049), since one started without the reported focus
/// gets no blur. Stopped, not cancelled: what was said is still recognized and written.
pub fn sight<R: Runtime>(window: &WebviewWindow<R>, sighting: Sighting) {
    if sighting == Sighting::Concealed {
        if let Some(dictation) = window.try_state::<DictationService>() {
            dictation.stop(window.label());
        }
    }
    #[cfg(windows)]
    {
        let step = window
            .try_state::<Presences>()
            .and_then(|presences| presences.see(window.label(), sighting));
        if let Some(step) = step {
            webview_rest::tell(window, step);
        }
    }
    #[cfg(not(windows))]
    let _ = (window, sighting);
}

/// Whether the window `label` may be shown now: always, except the notes area while its window is
/// about to go; that one is built anew once gone (`ui::hub_life`).
fn may_show<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    if label != HUB_LABEL {
        return true;
    }
    // The pending wait is not cancelled here: its token is no longer due once shown, so it fires
    // into nothing. A cancel outside the cycle's lock could instead remove the wait of a hiding
    // that came in between and leave that notes area hidden for good.
    app.try_state::<HubLife>()
        .is_none_or(|life| life.with(|cycle| cycle.shown(Instant::now())) == ShowStep::Show)
}

/// Shows a window in front with the focus, at the person's asking: a sticky note hidden by its
/// project (ADR 0028) shows too, until Hangar's project changes.
pub fn show_and_focus<R: Runtime>(window: &WebviewWindow<R>) {
    if is_sticky(window.label()) {
        crate::project_sticky::summoned(window.app_handle(), window.label());
    }
    show_focused(window);
}

/// [`show_and_focus`] without bringing back a sticky note hidden by its project.
fn show_focused<R: Runtime>(window: &WebviewWindow<R>) {
    if !may_show(window.app_handle(), window.label())
        || sticky_tabs::is_leaving(window.app_handle(), window.label())
    {
        return;
    }
    // The WebView first, so the window never shows an invisible one.
    sight(window, Sighting::Shown);
    // Each step may fail harmlessly (already visible, not minimized).
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
}

/// Shows a window without making it the active one: a sticky note that peeks (ADR 0017), or one
/// whose project became active again (ADR 0028), so the person keeps typing where they were.
/// Elsewhere than on Windows a plain show.
pub(crate) fn show_quietly<R: Runtime>(window: &WebviewWindow<R>) {
    if sticky_tabs::is_leaving(window.app_handle(), window.label()) {
        return;
    }
    sight(window, Sighting::Shown);
    #[cfg(windows)]
    match window.hwnd() {
        Ok(hwnd) => hangar_note_core::desktop::show_without_focus(hwnd.0 as isize),
        Err(_) => {
            let _ = window.show();
        }
    }
    #[cfg(not(windows))]
    let _ = window.show();
}

/// The window's view has rendered (`window_ready`): it shows, in front with the focus, or
/// quietly while it peeks; not a sticky note its project hides (ADR 0028).
pub fn show_ready<R: Runtime>(window: &WebviewWindow<R>) {
    let app = window.app_handle();
    sticky_tabs::set_loading(app, window.label(), false);
    // A hidden tab stays hidden (ADR 0043).
    if crate::project_sticky::is_hidden(app, window.label())
        || sticky_tabs::is_behind(app, window.label())
    {
        return;
    }
    let quiet = sticky_tabs::take_quiet(app, window.label());
    let peeking = window
        .try_state::<Peeks>()
        .is_some_and(|peeks| peeks.is_peeking(window.label()));
    if peeking || quiet {
        show_quietly(window);
    } else {
        show_focused(window);
    }
    // The tab the window showed until now goes only once this one is there.
    sticky_tabs::conceal_others(app, window.label());
}

/// Shows a hidden window after [`SHOW_FALLBACK`] in case its view never reported ready; not a
/// notes area that was closed meanwhile.
fn show_later<R: Runtime>(window: WebviewWindow<R>) {
    std::thread::spawn(move || {
        std::thread::sleep(SHOW_FALLBACK);
        // Ready or not, it is waited for no longer.
        sticky_tabs::set_loading(window.app_handle(), window.label(), false);
        let closed_meanwhile = window.label() == HUB_LABEL
            && window
                .try_state::<HubLife>()
                .is_some_and(|life| life.with(|cycle| cycle.phase()) != HubPhase::Open);
        if closed_meanwhile
            || window.is_visible().unwrap_or(true)
            || sticky_tabs::is_leaving(window.app_handle(), window.label())
            || crate::project_sticky::is_hidden(window.app_handle(), window.label())
            || sticky_tabs::is_behind(window.app_handle(), window.label())
        {
            return;
        }
        let peeking = window
            .try_state::<Peeks>()
            .is_some_and(|peeks| peeks.is_peeking(window.label()));
        if peeking {
            show_quietly(&window);
        } else {
            sight(&window, Sighting::Shown);
            let _ = window.show();
        }
        sticky_tabs::conceal_others(window.app_handle(), window.label());
    });
}

/// The notes area was hidden by closing: its WebView rests, and after the wait it closes.
fn hide_hub<R: Runtime>(window: &WebviewWindow<R>) {
    let _ = window.hide();
    sight(window, Sighting::Concealed);
    let app = window.app_handle();
    if let Some(token) = app
        .try_state::<HubLife>()
        .and_then(|life| life.with(|cycle| cycle.hidden()))
    {
        close_hub_later(app, token);
    }
}

/// Starts the one wait of hiding `token` ([`HubTimer`]); it replaces any wait still pending.
/// Without a timer (its thread did not start) the notes area stays hidden, as before.
fn close_hub_later<R: Runtime>(app: &AppHandle<R>, token: u64) {
    if let Some(timer) = app.try_state::<HubTimer>() {
        timer.arm(token);
    }
}

/// The timer of the notes area: one thread for all its waits, started once in the app's setup.
pub fn start_hub_timer<R: Runtime>(app: &AppHandle<R>) -> std::io::Result<HubTimer> {
    let handle = app.clone();
    HubTimer::start(hub_close_after(), move |token| {
        close_hidden_hub(&handle, token);
    })
}

/// The wait of hiding `token` ran out: the notes area saves what was typed (as "Back into the
/// list" asks a sticky note), and only once everything is on disk its window goes. Runs on the
/// timer's thread: the answer arrives through the main thread.
fn close_hidden_hub<R: Runtime>(app: &AppHandle<R>, token: u64) {
    let (Some(life), Some(replies)) = (app.try_state::<HubLife>(), app.try_state::<Replies>())
    else {
        return;
    };
    if !life.with(|cycle| cycle.due(token)) {
        return;
    }
    let asked = replies.ask(
        HUB_LABEL,
        |_| {
            app.get_webview_window(HUB_LABEL).is_some()
                && app.emit_to(HUB_LABEL, FLUSH_REQUESTED_EVENT, ()).is_ok()
        },
        NOTE_REPLY_TIMEOUT,
    );
    match life.with(|cycle| cycle.saved(token, &asked, Instant::now())) {
        SavedStep::Ignore => {}
        SavedStep::Wait { token } => close_hub_later(app, token),
        SavedStep::Destroy => match app.get_webview_window(HUB_LABEL) {
            Some(window) => {
                if let Err(error) = window.destroy() {
                    eprintln!("hangar-note: the hidden notes area stays open: {error}");
                    let (token, reopen) = life.with(|cycle| cycle.destroy_failed());
                    close_hub_later(app, token);
                    if reopen {
                        show_and_focus(&window);
                    }
                }
            }
            // Gone meanwhile; no end of this window will be reported any more.
            None => hub_gone(app),
        },
    }
}

/// The notes area's window has ended, however it ended. "All notes" asked for while it closed is
/// built now, off the main thread (building a window there can deadlock on Windows).
fn hub_gone<R: Runtime>(app: &AppHandle<R>) {
    let reopen = app
        .try_state::<HubLife>()
        .is_some_and(|life| life.with(|cycle| cycle.gone()) == GoneStep::Reopen);
    if reopen {
        let app = app.clone();
        std::thread::spawn(move || {
            if let Err(error) = open_hub(&app) {
                eprintln!("hangar-note: notes area not opened: {error}");
            }
        });
    }
}

pub fn notify_hub<R: Runtime>(app: &AppHandle<R>) {
    if app.get_webview_window(HUB_LABEL).is_some() {
        let _ = app.emit_to(HUB_LABEL, NOTES_CHANGED_EVENT, ());
    }
}

/// Tells the windows what another program changed (the poll in `lib.rs`, ADR 0005): the notes
/// area reloads ([`NOTES_CHANGED_EVENT`]); each sticky note of a changed scope gets
/// [`NOTE_CHANGED_OUTSIDE_EVENT`] and its window title follows a rename.
pub fn notify_outside<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    scopes: &std::collections::BTreeSet<String>,
) {
    if scopes.is_empty() {
        return;
    }
    notify_hub(app);
    sticky_tabs::outside_changed(app, service, scopes);
    for label in app.webview_windows().keys() {
        let Some(key) = sticky_of(label) else {
            continue;
        };
        if scopes.contains(&key.scope) {
            // The tab strips were told above, once each.
            retitle_window(app, service, &key);
            let _ = app.emit_to(label.as_str(), NOTE_CHANGED_OUTSIDE_EVENT, ());
        }
    }
}

/// What [`LOOK_CHANGED_EVENT`] carries: the exact color, never the two fields `meta.json` keeps it
/// in (ADR 0041).
#[derive(Debug, Clone, Copy, serde::Serialize)]
struct LookChanged {
    color: NoteColor,
}

fn look_payload(look: &NoteLook) -> LookChanged {
    LookChanged { color: look.color }
}

/// Tells a sticky note its new look (the notes area changed its color).
pub fn notify_sticky<R: Runtime>(app: &AppHandle<R>, key: &NoteKey, look: &NoteLook) {
    let label = sticky_label(key);
    if app.get_webview_window(&label).is_some() {
        let _ = app.emit_to(&label, LOOK_CHANGED_EVENT, look_payload(look));
    }
    // The tab strips show the color too, also of a tab without a window yet.
    if let Some(service) = app.try_state::<Arc<NotesService>>() {
        sticky_tabs::notify(app, &service, key);
    }
}

/// The folder of a sticky note's scope.
pub fn folder_of(service: &NotesService, key: &NoteKey) -> Result<NoteFolder, AppError> {
    service
        .store()
        .folder_for_key(&key.scope)
        .ok_or_else(|| NotesError::UnknownNote.into())
}

/// The note shown in a sticky window, for the window itself.
pub fn sticky_note(service: &NotesService, label: &str) -> Result<OpenedNote, AppError> {
    let key = sticky_of(label).ok_or(AppError::NotAllowed)?;
    let folder = folder_of(service, &key)?;
    Ok(service.open_note(&folder, &key.id)?)
}

/// The title of a sticky window, for the taskbar and Alt+Tab: "<title> · Hangar Note"
/// (`ui::titles::sticky_window_title` of the core, where its cases are tested).
pub fn sticky_title(title: &str, untitled: &str) -> String {
    hangar_note_core::ui::titles::sticky_window_title(title, untitled)
}

/// Sets the title of the sticky window of `key`, if it is open, from the note's current title.
pub fn retitle_sticky<R: Runtime>(app: &AppHandle<R>, service: &NotesService, key: &NoteKey) {
    sticky_tabs::notify(app, service, key);
    retitle_window(app, service, key);
}

fn retitle_window<R: Runtime>(app: &AppHandle<R>, service: &NotesService, key: &NoteKey) {
    let Some(window) = app.get_webview_window(&sticky_label(key)) else {
        return;
    };
    // A locked note's window never gets a title of its own (ADR 0053).
    if app
        .try_state::<crate::locked_windows::Covers>()
        .is_some_and(|covers| covers.has(window.label()))
    {
        return;
    }
    // A title that cannot be read right now is no reason to keep an old one: it reads as untitled.
    let title = folder_of(service, key)
        .ok()
        .and_then(|folder| service.store().title(&folder, &key.id).ok())
        .unwrap_or_default();
    if let Err(error) = window.set_title(&sticky_title(&title, &untitled_label(app))) {
        eprintln!("hangar-note: window title not changed: {error}");
    }
}

/// Every sticky window's title again, after the language changed.
pub fn retitle_stickies<R: Runtime>(app: &AppHandle<R>, service: &NotesService) {
    for label in app.webview_windows().keys() {
        if let Some(key) = sticky_of(label) {
            retitle_sticky(app, service, &key);
        }
    }
}

/// Builds a sticky note's window, hidden until its view has rendered. `focus`: it takes the focus
/// once shown; a note that peeks does not (ADR 0017), so not even its WebView asks for it.
pub(crate) fn build_sticky<R: Runtime>(
    app: &AppHandle<R>,
    look: &NoteLook,
    label: &str,
    title: &str,
    focus: bool,
) -> Result<(), AppError> {
    let (all, primary) = monitors(app);
    let placement = bounds::place(look.bounds, &all, primary);
    // A rolled-up note (ADR 0034) opens as its title bar; its full height stays in `meta.json`.
    let rolled = look.rolled_up;
    set_rolled(app, label, rolled);
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(APP_URL.into()));
    let builder = with_data_directory(app, builder);
    let mut builder = with_navigation_filter(app, builder)
        .title(sticky_title(title, &untitled_label(app)))
        .decorations(false)
        .resizable(true)
        .maximizable(false)
        .inner_size(
            placement.width,
            if rolled {
                bounds::ROLLED_HEIGHT
            } else {
                placement.height
            },
        )
        .min_inner_size(
            bounds::MIN_WIDTH,
            if rolled {
                bounds::ROLLED_HEIGHT
            } else {
                bounds::MIN_HEIGHT
            },
        )
        .disable_drag_drop_handler()
        .always_on_top(look.on_top)
        // Every sticky note's window can show what lies behind it, so "see-through" (ADR 0018)
        // is the note's own opacity and switches without a new window. The note paints its
        // whole window in its color, so an opaque note looks as before.
        .transparent(true)
        .theme(current_theme(app))
        .focused(focus)
        .visible(false);
    if rolled {
        builder = builder.max_inner_size(MAX_SIDE, bounds::ROLLED_HEIGHT);
    }
    if let Some((x, y)) = placement.position {
        builder = builder.position(x, y);
    }
    // Before the build: the view may report ready while it still runs.
    let existed = app.get_webview_window(label).is_some();
    if !existed {
        sticky_tabs::set_loading(app, label, true);
    }
    match builder.build() {
        Ok(window) => {
            // Measured where the system really put it, in physical pixels (ADR 0018).
            bring_back(&window);
            crate::snap::attach(&window);
            without_transitions(&window);
            if let Some(tabs) = app.try_state::<TabState>() {
                tabs.recent.built(label);
            }
            show_later(window);
            Ok(())
        }
        // Two quick clicks: the other call created it meanwhile.
        Err(error) => match app.get_webview_window(label) {
            Some(window) => {
                show_and_focus(&window);
                Ok(())
            }
            None => {
                set_rolled(app, label, false);
                sticky_tabs::set_loading(app, label, false);
                Err(error.into())
            }
        },
    }
}

/// A sticky note appears and goes at once: Windows' fade on show and hide would blend the two
/// windows of a tab switch (ADR 0043). Only a matter of looks, so a refusal is ignored.
#[cfg(windows)]
fn without_transitions<R: Runtime>(window: &WebviewWindow<R>) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};

    let Ok(handle) = window.hwnd() else {
        return;
    };
    let disabled = windows::core::BOOL::from(true);
    // SAFETY: the handle is that of this app's own window (a stale one only makes the call fail).
    // The pointer is to a live local `BOOL`, its size is passed with it, and DWM copies the value
    // before the call returns.
    let _ = unsafe {
        DwmSetWindowAttribute(
            HWND(handle.0),
            DWMWA_TRANSITIONS_FORCEDISABLED,
            std::ptr::from_ref(&disabled).cast(),
            std::mem::size_of_val(&disabled) as u32,
        )
    };
}

#[cfg(not(windows))]
fn without_transitions<R: Runtime>(_window: &WebviewWindow<R>) {}

/// Puts a note on the desktop or brings its sticky note to the front.
pub fn open_sticky<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    folder: &NoteFolder,
    id: &str,
) -> Result<(), AppError> {
    open_sticky_with(app, service, folder, id, true)?;
    opened_by_person(service, folder, id);
    Ok(())
}

/// The person brought a note up in a sticky window, so one that is back was seen (ADR 0074).
pub fn opened_by_person(service: &NotesService, folder: &NoteFolder, id: &str) {
    service.sticky_opened(folder, id, &hangar_note_core::capture::local_now().date());
}

/// [`open_sticky`]; `focus` false builds a window that never asks for the focus (a peek).
fn open_sticky_with<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    folder: &NoteFolder,
    id: &str,
    focus: bool,
) -> Result<(), AppError> {
    let key = NotesService::key(folder, id)?;
    // Only a note that exists goes onto the desktop.
    let title = service.store().title(folder, &key.id)?;
    let label = sticky_label(&key);
    // A tab is switched to, also one that has no window yet (ADR 0043).
    if focus && tabs::group_of(service.meta(), &key).is_some() {
        return sticky_tabs::switch_to(app, service, &key, None);
    }
    if let Some(window) = app.get_webview_window(&label) {
        if focus {
            show_and_focus(&window);
        } else {
            // Shown for the person, so not hidden by its project until that changes (ADR 0028).
            crate::project_sticky::summoned(app, &label);
            show_quietly(&window);
        }
        return Ok(());
    }
    // On the desktop before the window exists (B2): from here on the notes area's writes are
    // refused, so none lands after the sticky note read the text. Undone if the window fails.
    let was_open = service.meta().get(&key.scope, &key.id).open;
    // Never for a note that peeks (ADR 0017), and never for one that is on the desktop already.
    let into = (focus && !was_open && sticky_tabs::as_tabs(app))
        .then(|| sticky_tabs::target(app, service, Some(&key)))
        .flatten();
    if let Some(front) = &into {
        sticky_tabs::save_front(app, front)?;
    }
    let look = service.set_open(&key, true)?;
    if let Some(front) = into {
        if let Err(error) = sticky_tabs::attach(app, service, &front, &key) {
            if app.get_webview_window(&label).is_none() {
                if let Err(undo) = service.set_open(&key, false) {
                    eprintln!("hangar-note: note left on the desktop: {undo}");
                }
            }
            return Err(error);
        }
        notify_hub(app);
        return Ok(());
    }
    if let Err(error) = build_sticky(app, &look, &label, &title, focus) {
        // Only while no window carries the label: a second call may have built it meanwhile,
        // and that sticky note is then the note's editor. Not covered by a test: it needs a
        // window that fails to build next to one that exists, which only a real `AppHandle`
        // gives (the crate has no Tauri mock runtime).
        if !was_open && app.get_webview_window(&label).is_none() {
            if let Err(undo) = service.set_open(&key, false) {
                eprintln!("hangar-note: note left on the desktop: {undo}");
            }
        }
        return Err(error);
    }
    // Put there by the person: it shows until Hangar's project changes (ADR 0028).
    crate::project_sticky::track(app, service, &key, &look, true);
    if !was_open {
        notify_hub(app);
    }
    Ok(())
}

/// A new note on the desktop, in the scope of the sticky note `from` (General from the tray),
/// one step below and to the right of it.
pub fn create_sticky<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    settings: &SettingsStore,
    from: Option<&str>,
    base: &str,
) -> Result<OpenedNote, AppError> {
    let source = from.and_then(sticky_of);
    let folder = match &source {
        Some(key) => folder_of(service, key)?,
        None => NoteFolder::general(),
    };
    // A window that has tabs takes another one whatever the setting says; with tabs chosen the
    // calling window, else the one used last, takes it (ADR 0043).
    let into = match &source {
        Some(key) => (sticky_tabs::as_tabs(app) || tabs::group_of(service.meta(), key).is_some())
            .then(|| tabs::front_of(service.meta(), key)),
        None if sticky_tabs::as_tabs(app) => sticky_tabs::target(app, service, None),
        None => None,
    };
    if let Some(front) = &into {
        // Before the note exists: a window that cannot save gets no new tab.
        sticky_tabs::save_front(app, front)?;
    }
    let near = from
        .filter(|_| source.is_some())
        .and_then(|label| app.get_webview_window(label))
        .and_then(|window| window_bounds(&window.as_ref().window()));
    let (all, _) = monitors(app);
    // On the desktop under the editor lock (B2), as `open_sticky` does it.
    let (note, look) = service.create_untitled_on_desktop(
        &folder,
        base,
        settings.get().new_note_color,
        |look| look.bounds = near.map(|b| bounds::cascade(b, &all)),
    )?;
    let key = NotesService::key(&folder, &note.id)?;
    let shown = match into {
        Some(front) => sticky_tabs::attach(app, service, &front, &key),
        None => build_sticky(app, &look, &sticky_label(&key), &note.title, true),
    };
    if let Err(error) = shown {
        // No note stays on the desktop without a window: the empty one just made goes.
        if app.get_webview_window(&sticky_label(&key)).is_none()
            && !service.remove_if_empty_new(&key)
        {
            if let Err(undo) = service.set_open(&key, false) {
                eprintln!("hangar-note: note left on the desktop: {undo}");
            }
        }
        return Err(error);
    }
    notify_hub(app);
    Ok(note)
}

/// A new, empty sticky note in General, in front with the cursor in it (ADR 0012): "New note" of
/// the tray, a left click on the tray icon, `hangar-note new` (the Start menu shortcut and the
/// jump list) and the global key combination. Title from the first line, saving and an empty note
/// going on close are the sticky note's own (`NoteWindow.tsx`). Should the note not come (read
/// only, a full disk), the notes area opens instead: a click that shows nothing at all leaves the
/// person guessing, the notes area says why.
///
/// Every way in passes the same gate (review finding L1): at most one note per
/// [`NEW_NOTE_GAP`](hangar_note_core::ui::new_note::NEW_NOTE_GAP), and while a new note nobody
/// wrote in is open, that one comes to the front instead of another.
pub fn new_sticky<R: Runtime>(app: &AppHandle<R>) -> Result<(), AppError> {
    let service = app.state::<Arc<NotesService>>();
    let passed = app
        .try_state::<NewNoteGate>()
        .is_none_or(|gate| gate.pass(Instant::now()));
    let step = new_note_step(passed, service.blank_on_desktop());
    let tabbed = match &step {
        NewNoteStep::Ignore => return Ok(()),
        NewNoteStep::Show(key) => tabs::group_of(service.meta(), key).is_some(),
        NewNoteStep::Create => sticky_tabs::as_tabs(app),
    };
    if !tabbed {
        return open_new_sticky(app, step);
    }
    // Tabs ask a view to save, which answers through the main thread; this may be it.
    let app = app.clone();
    std::thread::Builder::new()
        .name("note-tab".into())
        .spawn(move || {
            if let Err(error) = open_new_sticky(&app, step) {
                eprintln!("hangar-note: new note not opened: {error}");
            }
        })
        .map(|_| ())
        .map_err(|error| AppError::Task(error.to_string()))
}

/// The rest of [`new_sticky`] once its request passed the gate.
fn open_new_sticky<R: Runtime>(app: &AppHandle<R>, step: NewNoteStep) -> Result<(), AppError> {
    if let NewNoteStep::Show(key) = &step {
        let service = app.state::<Arc<NotesService>>();
        if tabs::group_of(service.meta(), key).is_some() {
            return sticky_tabs::switch_to(app, &service, key, None);
        }
        if let Some(window) = app.get_webview_window(&sticky_label(key)) {
            show_and_focus(&window);
            return Ok(());
        }
    }
    let base = untitled_label(app);
    let made = create_sticky(
        app,
        &app.state::<Arc<NotesService>>(),
        &app.state::<SettingsStore>(),
        None,
        &base,
    )
    .map(|_| ());
    // A window that could not save is in front and says why; anything else shows in the notes
    // area.
    if made
        .as_ref()
        .is_err_and(|error| !matches!(error, AppError::NotSaved))
    {
        if let Err(error) = open_hub(app) {
            eprintln!("hangar-note: All notes not opened: {error}");
        }
    }
    made
}

/// A note made from the clipboard peeks (ADR 0017): it comes onto the desktop without the focus
/// and goes back into the list after [`PEEK_FOR`], saved first as "Back into the list" saves,
/// unless the person touched it meanwhile (it got the focus) or it was already on the desktop.
pub fn peek_sticky<R: Runtime>(
    app: &AppHandle<R>,
    folder: &NoteFolder,
    id: &str,
) -> Result<(), AppError> {
    let service = app.state::<Arc<NotesService>>().inner().clone();
    let key = NotesService::key(folder, id)?;
    let label = sticky_label(&key);
    if service.is_on_desktop(folder, &key.id) {
        // Already a sticky note of its own: it stays as it is.
        return Ok(());
    }
    let token = app.state::<Peeks>().start(&label);
    if let Err(error) = open_sticky_with(app, &service, folder, &key.id, false) {
        app.state::<Peeks>().touched(&label);
        return Err(error);
    }
    let app = app.clone();
    let started = std::thread::Builder::new()
        .name("note-peek".into())
        .spawn(move || {
            std::thread::sleep(PEEK_FOR);
            if !app.state::<Peeks>().due(&label, token) {
                return;
            }
            let returned = return_sticky(
                &app,
                &service,
                &app.state::<BoundsSaver>(),
                &app.state::<Replies>(),
                &key,
            );
            if let Err(error) = returned {
                eprintln!("hangar-note: the note from the clipboard stays on the desktop: {error}");
            }
        });
    if let Err(error) = started {
        // Without its timer the note simply stays on the desktop, as any sticky note does.
        eprintln!("hangar-note: the note from the clipboard stays on the desktop: {error}");
    }
    Ok(())
}

/// The quick search's key combination was pressed (ADR 0017): it opens the window, or closes the
/// open one.
pub fn toggle_quick_search<R: Runtime>(app: &AppHandle<R>) {
    let Some(life) = app.try_state::<SearchLife>() else {
        return;
    };
    match life.pressed(Instant::now()) {
        SearchStep::Ignore => {}
        SearchStep::Close => close_quick_search(app),
        SearchStep::Open => {
            if let Err(error) = build_quick_search(app) {
                eprintln!("hangar-note: quick search not opened: {error}");
                life.closed();
            }
        }
    }
}

/// The work area of the monitor under the pointer, else the primary one, in logical pixels.
fn pointer_area<R: Runtime>(app: &AppHandle<R>) -> Option<Area> {
    let under_pointer = app
        .cursor_position()
        .ok()
        .and_then(|at| app.monitor_from_point(at.x, at.y).ok().flatten());
    under_pointer
        .or_else(|| app.primary_monitor().ok().flatten())
        .as_ref()
        .map(area_of)
}

fn build_quick_search<R: Runtime>(app: &AppHandle<R>) -> Result<(), AppError> {
    use hangar_note_core::quick_search::{place, SEARCH_HEIGHT, SEARCH_WIDTH};
    if let Some(window) = app.get_webview_window(SEARCH_LABEL) {
        show_and_focus(&window);
        return Ok(());
    }
    let builder = WebviewWindowBuilder::new(app, SEARCH_LABEL, WebviewUrl::App(APP_URL.into()));
    let builder = with_data_directory(app, builder);
    let mut builder = with_navigation_filter(app, builder)
        .title(TITLE)
        .decorations(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .disable_drag_drop_handler()
        .inner_size(SEARCH_WIDTH, SEARCH_HEIGHT)
        .theme(current_theme(app))
        .visible(false);
    builder = match pointer_area(app) {
        Some(area) => {
            let (x, y) = place(area, SEARCH_WIDTH, SEARCH_HEIGHT);
            builder.position(x, y)
        }
        None => builder.center(),
    };
    let window = builder.build()?;
    show_later(window);
    Ok(())
}

/// Closes the quick search: its window goes for good. Its end is reported by
/// `WindowEvent::Destroyed`; without a window there is nothing to wait for.
pub fn close_quick_search<R: Runtime>(app: &AppHandle<R>) {
    match app.get_webview_window(SEARCH_LABEL) {
        Some(window) => {
            if let Err(error) = window.destroy() {
                eprintln!("hangar-note: quick search not closed: {error}");
            }
        }
        None => {
            if let Some(life) = app.try_state::<SearchLife>() {
                life.closed();
            }
        }
    }
}

/// A row of the quick search was chosen: the note comes to the front, its sticky note when it
/// sits on the desktop, else the notes area with the note open; then the search closes. The
/// folder key and ID come from the window and are checked against the store first; each window
/// opens one note at most (`SearchLife::take_open`), so a view that calls in a loop brings
/// nothing to the front again and again.
pub fn open_search_hit<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    folder_key: &str,
    id: &str,
) -> Result<(), AppError> {
    let (folder, key) = hangar_note_core::quick_search::target(service, folder_key, id)?;
    let admitted = app
        .try_state::<SearchLife>()
        .is_some_and(|life| life.take_open());
    if !admitted {
        return Err(AppError::NotAllowed);
    }
    let opened = if service.is_on_desktop(&folder, &key.id) {
        open_sticky(app, service, &folder, &key.id)
    } else {
        deliver(
            app,
            &app.state::<Requests>(),
            None,
            vec![HubRequest::OpenNote {
                folder: folder.path,
                id: key.id,
            }],
        );
        Ok(())
    };
    close_quick_search(app);
    opened
}

/// Opens a shared note a row of the quick search names (ADR 0021): checked again, then asked of
/// the notes area as `open --shared` asks it, with the note's folder as "This project", so its
/// page opens once the project's shared notes show. The search closes afterwards.
pub fn open_shared_search_hit<R: Runtime>(
    app: &AppHandle<R>,
    folder_key: &str,
    id: &str,
) -> Result<(), AppError> {
    let (folder, id) = crate::shared::search_target(app, folder_key, id)?;
    let admitted = app
        .try_state::<SearchLife>()
        .is_some_and(|life| life.take_open());
    if !admitted {
        return Err(AppError::NotAllowed);
    }
    deliver(
        app,
        &app.state::<Requests>(),
        Some(folder),
        vec![HubRequest::OpenShared {
            folder_key: folder_key.to_owned(),
            id,
        }],
    );
    close_quick_search(app);
    Ok(())
}

/// Takes a note off the desktop: its window goes, the notes area edits it again.
pub fn close_sticky<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    saver: &BoundsSaver,
    key: &NoteKey,
) -> Result<(), AppError> {
    let label = sticky_label(key);
    saver.flush(Some(&label));
    // Off the desktop first (B2): the sticky note's writes are refused from here on. A tab that
    // takes the window's place shows before it goes (ADR 0043).
    sticky_tabs::close_and_hand_on(app, service, key, || {
        service.set_open(key, false)?;
        Ok(())
    })?;
    notify_hub(app);
    Ok(())
}

/// "Back into the list" from the notes area: the sticky note saves first; if it cannot, it stays
/// ([`AppError::NotSaved`]). Blocks up to [`NOTE_REPLY_TIMEOUT`], 75 s for a
/// window that is dictating, so not on the main thread.
pub fn return_sticky<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    saver: &BoundsSaver,
    replies: &Replies,
    key: &NoteKey,
) -> Result<(), AppError> {
    let label = sticky_label(key);
    let asked = replies.ask_before_closing(
        &label,
        |_| {
            app.get_webview_window(&label).is_some()
                && app.emit_to(&label, FLUSH_REQUESTED_EVENT, ()).is_ok()
        },
        NOTE_REPLY_TIMEOUT,
    );
    if asked == Asked::Answered(NoteReply::NotSaved) {
        return Err(AppError::NotSaved);
    }
    close_sticky(app, service, saver, key)
}

/// Whether a send to Hangar from the notes area goes on after the note's sticky note was asked to
/// save (ADR 0020): only a save that failed stops it. Without a window nothing unsaved exists; a
/// sticky note that did not answer in time sends what is on disk, at most its last pause old.
pub fn send_after_flush(asked: &Asked) -> bool {
    !matches!(asked, Asked::Answered(NoteReply::NotSaved))
}

/// Lets the sticky note of `key` save what was just typed before the notes area sends the note to
/// Hangar, so the text on disk is the one shown; [`AppError::NotSaved`] when its save failed.
/// Blocks up to [`NOTE_REPLY_TIMEOUT`], 75 s for a
/// window that is dictating, so not on the main thread.
pub fn flush_sticky<R: Runtime>(
    app: &AppHandle<R>,
    replies: &Replies,
    key: &NoteKey,
) -> Result<(), AppError> {
    flush_window(app, replies, &sticky_label(key))
}

/// [`flush_sticky`] for the sticky window `label`, a private or a shared note's.
pub fn flush_window<R: Runtime>(
    app: &AppHandle<R>,
    replies: &Replies,
    label: &str,
) -> Result<(), AppError> {
    if send_after_flush(&ask_to_save(app, replies, label)) {
        Ok(())
    } else {
        Err(AppError::NotSaved)
    }
}

/// Asks the sticky window `label` to save and waits for its answer. Not on the main thread.
pub(crate) fn ask_to_save<R: Runtime>(app: &AppHandle<R>, replies: &Replies, label: &str) -> Asked {
    replies.ask(
        label,
        |_| {
            app.get_webview_window(label).is_some()
                && app.emit_to(label, FLUSH_REQUESTED_EVENT, ()).is_ok()
        },
        NOTE_REPLY_TIMEOUT,
    )
}

/// Moves a note into the trash and removes its sticky window. Asked by any window but the note's
/// own while it is on the desktop, the sticky note saves first and deletes itself; if it cannot
/// save, nothing is deleted ([`AppError::NotSaved`]). Blocks up to [`NOTE_REPLY_TIMEOUT`], 75 s for a
/// window that is dictating.
pub fn delete_note<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    saver: &BoundsSaver,
    replies: &Replies,
    caller: &str,
    folder: &NoteFolder,
    id: &str,
) -> Result<(), AppError> {
    let key = NotesService::key(folder, id)?;
    let label = sticky_label(&key);
    if caller != label {
        let asked = replies.ask_before_closing(
            &label,
            |_| {
                app.get_webview_window(&label).is_some()
                    && app.emit_to(&label, DELETE_REQUESTED_EVENT, ()).is_ok()
            },
            NOTE_REPLY_TIMEOUT,
        );
        match replies::delete_step(asked) {
            DeleteStep::Done => return Ok(()),
            DeleteStep::Refuse => return Err(AppError::NotSaved),
            DeleteStep::DeleteHere => {}
        }
    }
    saver.flush(Some(&label));
    let was_inbox = service.is_inbox(folder, id);
    sticky_tabs::close_and_hand_on(app, service, &key, || {
        match service.delete(folder, &key.id) {
            Ok(()) => {}
            // The sticky note deleted itself right after the wait gave up.
            Err(ServiceError::Notes(NotesError::UnknownNote)) if caller != label => {}
            Err(error) => return Err(error.into()),
        }
        replies.answer(&label, NoteReply::Deleted);
        Ok(())
    })?;
    if was_inbox {
        crate::reminders::forget_inbox(app);
    }
    notify_hub(app);
    Ok(())
}

/// One action on many notes (`change_notes`, ADR 0055): the notes without a view are changed
/// together by the core. One that is deleted or archived while it has a window or sits on the
/// desktop goes the single note's way first, so it saves and closes, and a window that cannot save
/// keeps only its own note back. Answers a code for each note that failed. Blocks as
/// [`delete_note`] does.
pub fn change_notes<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    caller: &str,
    notes: &[NoteTarget],
    change: &BulkChange,
) -> Vec<Option<&'static str>> {
    let (saver, replies) = (app.state::<BoundsSaver>(), app.state::<Replies>());
    let mut codes: Vec<Option<&'static str>> = vec![None; notes.len()];
    let failed = |error: AppError| {
        if let Some(line) = error.log_line() {
            eprintln!("{line}");
        }
        Some(error.code())
    };
    // Asked before: a deleted note no longer says so.
    let inboxes: Vec<bool> = notes
        .iter()
        .map(|note| service.is_inbox(&note.folder, &note.id))
        .collect();
    let mut together = Vec::with_capacity(notes.len());
    for (at, note) in notes.iter().enumerate() {
        let Ok(key) = NotesService::key(&note.folder, &note.id) else {
            // The core answers what is wrong with it.
            together.push(at);
            continue;
        };
        let open = service.meta().get(&key.scope, &key.id).open;
        let window = app.get_webview_window(&sticky_label(&key)).is_some();
        match way(change, open, window) {
            Way::Together => together.push(at),
            Way::DeleteAlone => {
                let done = delete_note(
                    app,
                    service,
                    &saver,
                    &replies,
                    caller,
                    &note.folder,
                    &note.id,
                );
                codes[at] = done.err().and_then(failed);
            }
            Way::CloseFirst => {
                // Read only and a note that does not exist end it before the window is touched.
                let off = service
                    .check_archivable(&note.folder, &note.id)
                    .map_err(AppError::from)
                    .and_then(|()| return_sticky(app, service, &saver, &replies, &key));
                match off {
                    Ok(()) => together.push(at),
                    Err(error) => codes[at] = failed(error),
                }
            }
        }
    }
    let rest: Vec<NoteTarget> = together.iter().map(|&at| notes[at].clone()).collect();
    let outcomes = service.change_many(&rest, change);
    let answers = outcomes
        .into_iter()
        .map(|outcome| outcome.err().and_then(|error| failed(error.into())));
    merge_codes(&mut codes, &together, answers);
    if inbox_deleted(change, &inboxes, &codes) {
        crate::reminders::forget_inbox(app);
    }
    if matches!(change, BulkChange::Color) {
        for (note, code) in notes.iter().zip(&codes) {
            let key = NotesService::key(&note.folder, &note.id);
            if let (Ok(key), None) = (key, code) {
                if service.meta().get(&key.scope, &key.id).open
                    || app.get_webview_window(&sticky_label(&key)).is_some()
                {
                    notify_sticky(app, &key, &service.meta().get(&key.scope, &key.id));
                }
            }
        }
    }
    codes
}

/// Removes a new note its editor leaves empty, with its sticky window, only while its file still
/// holds nothing (`NotesService::remove_if_empty_new`): the editor knows only its own text, and
/// another computer may have written into the note. `false`, and nothing changes, when it stays.
pub fn remove_empty_note<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    saver: &BoundsSaver,
    replies: &Replies,
    caller: &str,
    key: &NoteKey,
) -> Result<bool, AppError> {
    let label = sticky_label(key);
    // On the desktop its sticky note is the only editor and decides itself.
    if caller != label && app.get_webview_window(&label).is_some() {
        return Ok(false);
    }
    saver.flush(Some(&label));
    let mut kept = false;
    let closed = sticky_tabs::close_and_hand_on(app, service, key, || {
        if !service.remove_if_empty_new(key) {
            kept = true;
            // Ends the closing before the window goes; never leaves this function.
            return Err(AppError::NotSaved);
        }
        replies.answer(&label, NoteReply::Deleted);
        Ok(())
    });
    if kept {
        return Ok(false);
    }
    closed?;
    notify_hub(app);
    Ok(true)
}

/// Every editor that may hold unsaved text: the sticky notes and the notes area.
fn editors<R: Runtime>(app: &AppHandle<R>) -> Vec<String> {
    app.webview_windows()
        .keys()
        .filter(|label| *label == HUB_LABEL || is_sticky(label))
        .cloned()
        .collect()
}

fn ask_editors<R: Runtime>(app: &AppHandle<R>) -> Vec<(String, Asked)> {
    let labels = editors(app);
    app.state::<Replies>().ask_all(
        &labels,
        |label| app.emit_to(label, FLUSH_REQUESTED_EVENT, ()).is_ok(),
        NOTE_REPLY_TIMEOUT,
    )
}

/// Hangar's `flush`: every editor saves. `true` once all answered that everything is on disk, the
/// texts of locked notes included, as far as their windows have passed them on.
pub fn flush_all<R: Runtime>(app: &AppHandle<R>) -> bool {
    let results = ask_editors(app);
    app.state::<BoundsSaver>().flush(None);
    let locked = app.try_state::<Arc<LockedNotes>>();
    everything_saved(&results, locked.is_none_or(|locked| locked.save_all()))
}

fn everything_saved(results: &[(String, Asked)], locked: bool) -> bool {
    locked
        && results.iter().all(|(_, asked)| {
            matches!(
                asked,
                Asked::NoWindow | Asked::Answered(NoteReply::Saved | NoteReply::Deleted)
            )
        })
}

/// The last steps once every editor saved: the places are written, and a new note left empty
/// goes, as closing it empty would (ADR 0012), so it does not come back for good on the next
/// start.
fn settle_before_exit<R: Runtime>(app: &AppHandle<R>) {
    app.state::<BoundsSaver>().flush(None);
    app.state::<Arc<NotesService>>().remove_empty_new_notes();
}

fn show_unsaved<R: Runtime>(app: &AppHandle<R>, unsaved: Vec<String>) {
    for label in unsaved {
        if sticky_tabs::is_behind(app, &label) {
            if let Some(key) = sticky_of(&label) {
                sticky_tabs::front_now(app, &app.state::<Arc<NotesService>>(), &key);
            }
        } else if let Some(window) = app.get_webview_window(&label) {
            show_and_focus(&window);
        }
    }
}

/// The notes area says that a text of a locked note is on no disk yet (`waitingForDisk` in the
/// state it asks for).
fn show_hub_for_unwritten<R: Runtime>(app: &AppHandle<R>) {
    if let Err(error) = open_hub(app) {
        eprintln!("hangar-note: notes area not opened: {error}");
    }
}

/// "Quit": every editor saves first. One that could not save keeps the app open and comes to the
/// front; "Quit" again within [`replies::QUIT_ANYWAY_WITHIN`] ends the app anyway. An editor that
/// does not answer in time does not block, unless a dictated text still waits for it: then the
/// first "Quit" stays open (ADR 0049).
pub fn quit<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    let chosen_at = Instant::now();
    // Off the main thread: the answers arrive through it.
    std::thread::spawn(move || {
        let labels = editors(&app);
        let results = app.state::<Replies>().ask_all_before_closing(
            &labels,
            |label| app.emit_to(label, FLUSH_REQUESTED_EVENT, ()).is_ok(),
            NOTE_REPLY_TIMEOUT,
        );
        let memory = app.state::<QuitMemory>();
        match replies::quit_step(results, memory.refused_at(), chosen_at) {
            QuitStep::Quit => {
                // The locked notes lock now, whatever comes. A text of theirs that no disk takes is
                // gone with the app, so the first "Quit" stays open for it as well.
                let written = crate::locked::lock_for_good(&app);
                if !written && !replies::quits_anyway(memory.refused_at(), chosen_at) {
                    memory.refused(Instant::now());
                    show_hub_for_unwritten(&app);
                    return;
                }
                settle_before_exit(&app);
                app.exit(0);
            }
            QuitStep::Stay(unsaved) => {
                memory.refused(Instant::now());
                show_unsaved(&app, unsaved);
            }
        }
    });
}

/// Before an update is installed (ADR 0014), as "Quit" does: every editor saves, then the places
/// and the empty new notes are settled. Unlike "Quit" there is no "anyway": an editor that could
/// not save, or did not answer in time, comes to the front and the update waits (`Err`), so
/// nothing typed is lost to the installer (`replies::update_step`). Blocks for up to
/// [`NOTE_REPLY_TIMEOUT`], 75 s for a window that is dictating; never call it on the main
/// thread, the answers arrive through it.
pub fn save_before_update<R: Runtime>(app: &AppHandle<R>) -> Result<(), AppError> {
    let results = ask_editors(app);
    match replies::update_step(results) {
        QuitStep::Quit => {
            if !crate::locked::lock_for_good(app) {
                show_hub_for_unwritten(app);
                return Err(AppError::NotSaved);
            }
            settle_before_exit(app);
            Ok(())
        }
        QuitStep::Stay(unsaved) => {
            show_unsaved(app, unsaved);
            Err(AppError::NotSaved)
        }
    }
}

/// Opens the notes area or brings it to the front. While a hidden notes area closes, it is built
/// anew once its window has gone (`hub_gone`); its requests wait in [`Requests`] until it loads.
pub fn open_hub<R: Runtime>(app: &AppHandle<R>) -> Result<(), AppError> {
    if !may_show(app, HUB_LABEL) {
        return Ok(());
    }
    if let Some(window) = app.get_webview_window(HUB_LABEL) {
        show_and_focus(&window);
        return Ok(());
    }
    // Another thread builds it right now: it shows in a moment and takes the waiting requests.
    let flag = app.state::<HubBuild>();
    let Some(_building) = flag.begin() else {
        return Ok(());
    };
    // Built between the look above and the flag.
    if let Some(window) = app.get_webview_window(HUB_LABEL) {
        show_and_focus(&window);
        return Ok(());
    }
    let builder = WebviewWindowBuilder::new(app, HUB_LABEL, WebviewUrl::App(APP_URL.into()));
    let builder = with_data_directory(app, builder);
    let built = with_navigation_filter(app, builder)
        .title(TITLE)
        .inner_size(HUB_WIDTH, HUB_HEIGHT)
        .min_inner_size(HUB_MIN_WIDTH, HUB_MIN_HEIGHT)
        .always_on_top(hub_on_top(app))
        .disable_drag_drop_handler()
        .theme(current_theme(app))
        .visible(false)
        .build();
    match built {
        Ok(window) => {
            show_later(window);
            Ok(())
        }
        Err(error) => match app.get_webview_window(HUB_LABEL) {
            Some(window) => {
                show_and_focus(&window);
                Ok(())
            }
            None => Err(error.into()),
        },
    }
}

/// "Note for today" from the tray (ADR 0015): the notes area opens with the request and finds the
/// note of the day there, or starts it; the day and its title are the window's, in its language.
pub fn open_today<R: Runtime>(app: &AppHandle<R>) {
    deliver(app, &app.state::<Requests>(), None, vec![HubRequest::Today]);
}

/// Brings every sticky note to the front; one no monitor shows comes back first (ADR 0018).
pub fn show_all_stickies<R: Runtime>(app: &AppHandle<R>) {
    for (label, window) in app.webview_windows() {
        if is_on_desktop(&label) && !sticky_tabs::is_behind(app, &label) {
            bring_back(&window);
            show_and_focus(&window);
        }
    }
}

/// Hands requests to the notes area: opens it and tells it to take them.
pub fn deliver<R: Runtime>(
    app: &AppHandle<R>,
    requests: &Requests,
    project: Option<std::path::PathBuf>,
    list: Vec<HubRequest>,
) {
    if let Some(folder) = project {
        requests.set_project(folder);
    }
    for request in list {
        requests.push(request);
    }
    if let Err(error) = open_hub(app) {
        eprintln!("hangar-note: notes area not opened: {error}");
    }
    // A notes area about to go must not take the requests with it: the one built after it takes
    // them once it has loaded.
    let closing = app
        .try_state::<HubLife>()
        .is_some_and(|life| matches!(life.with(|cycle| cycle.phase()), HubPhase::Closing { .. }));
    if !closing {
        let _ = app.emit_to(HUB_LABEL, HUB_REQUESTS_EVENT, ());
    }
}

/// On startup: every note that was on the desktop comes back; the notes area opens as `hub` says
/// (`requests::hub_at_start`).
pub fn restore<R: Runtime>(
    app: &AppHandle<R>,
    service: &NotesService,
    hub: HubAtStart,
) -> Result<(), AppError> {
    // Notes gone meanwhile leave the desktop, and their tabs, before anything is built.
    let mut gone = Vec::new();
    for (scope, id, _) in service.meta().open_notes() {
        if desk::is_shared_scope(&scope) {
            continue;
        }
        let key = NoteKey { scope, id };
        let there = service
            .store()
            .folder_for_key(&key.scope)
            .is_some_and(|folder| service.store().title(&folder, &key.id).is_ok());
        if !there {
            gone.push(key);
        }
    }
    if let Err(error) = service.drop_gone_stickies(&gone) {
        eprintln!("hangar-note: notes that are gone stay on the desktop: {error}");
    }
    let mut opened = 0usize;
    // Before the first window, which would be the one in front (ADR 0052).
    crate::project_sticky::seed_front(app);
    for (scope, id, look) in service.meta().open_notes() {
        // A shared note comes back once its vault opens in this run, never at the start, which
        // would read the keychain or ask Hangar without the person (`vault::desk`).
        if desk::is_shared_scope(&scope) {
            continue;
        }
        let key = NoteKey { scope, id };
        let title = service
            .store()
            .folder_for_key(&key.scope)
            .and_then(|folder| service.store().title(&folder, &key.id).ok());
        let Some(title) = title else {
            continue;
        };
        // An empty new note from before a crash stays one: closed empty, it goes (ADR 0012).
        service.readopt_blank(&key);
        // A hidden tab gets its window when it is first switched to (ADR 0043).
        if tabs::is_behind(service.meta(), &key) {
            continue;
        }
        match build_sticky(app, &look, &sticky_label(&key), &title, true) {
            Ok(()) => {
                opened += 1;
                // Shown until Hangar first names its project (ADR 0028).
                crate::project_sticky::track(app, service, &key, &look, false);
            }
            Err(error) => eprintln!("hangar-note: sticky note not reopened: {error}"),
        }
    }
    let show_hub = match hub {
        HubAtStart::Always => true,
        HubAtStart::WithoutStickies => opened == 0,
        HubAtStart::Never => false,
    };
    if show_hub {
        open_hub(app)?;
    }
    Ok(())
}

/// A resize (minimizing and restoring resize the window on Windows) or a focus change: the
/// WebView rests while the window is minimized and renders again once it is back.
fn sight_window<R: Runtime>(window: &Window<R>) {
    let visible = window.is_visible().unwrap_or(true);
    let minimized = window.is_minimized().unwrap_or(false);
    if let (Some(sighting), Some(webview)) = (
        sighting_of(visible, minimized),
        window.app_handle().get_webview_window(window.label()),
    ) {
        sight(&webview, sighting);
    }
}

/// Close requests, moves, minimizing and the end of every window. Registered once on the builder.
pub fn on_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    let label = window.label();
    match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
            if let (Some(key), Some(bounds)) = (
                meta_key_of(window.app_handle(), label),
                window_bounds(window),
            ) {
                let rolled = is_rolled(window.app_handle(), label);
                window
                    .state::<BoundsSaver>()
                    .moved(label.to_owned(), key, bounds, rolled);
            } else if is_sticky_label(label) {
                if let Some(bounds) = window_bounds(window) {
                    crate::locked::moved(window, bounds);
                }
            }
            if cfg!(windows) && matches!(event, WindowEvent::Resized(_)) {
                sight_window(window);
            }
        }
        WindowEvent::Focused(true) => {
            // A note that peeks and is touched stays (ADR 0017).
            if let Some(peeks) = window.try_state::<Peeks>() {
                peeks.touched(label);
            }
            // A note with the keyboard focus is not hidden by its project (ADR 0028).
            if sticky_of(label).is_some() {
                if let Some(tabs) = window.try_state::<TabState>() {
                    tabs.recent.used(label);
                }
                if let Some(webview) = window.app_handle().get_webview_window(label) {
                    crate::project_sticky::focus_changed(&webview, true);
                }
            }
            if cfg!(windows) {
                sight_window(window);
            }
        }
        // The quick search closes once the focus is elsewhere (ADR 0017).
        WindowEvent::Focused(false) if label == SEARCH_LABEL => {
            close_quick_search(window.app_handle());
        }
        // A note whose hiding waited for the focus may hide now (ADR 0028).
        WindowEvent::Focused(false) if sticky_of(label).is_some() => {
            if let Some(webview) = window.app_handle().get_webview_window(label) {
                crate::project_sticky::focus_changed(&webview, false);
            }
        }
        WindowEvent::Destroyed => {
            crate::chat::window_gone(window.app_handle(), label);
            crate::locked::window_gone(window.app_handle(), label);
            if let Some(presences) = window.try_state::<Presences>() {
                presences.forget(label);
            }
            if let Some(covers) = window.try_state::<crate::locked_windows::Covers>() {
                covers.leave(label);
            }
            set_rolled(window.app_handle(), label, false);
            sticky_tabs::set_loading(window.app_handle(), label, false);
            if let Some(tabs) = window.try_state::<TabState>() {
                tabs.recent.forget(label);
                tabs.unanswered.forget(label);
            }
            if let Some(replies) = window.try_state::<Replies>() {
                replies.forget_window(label);
            }
            if sticky_of(label).is_some() {
                crate::project_sticky::closed(window.app_handle(), label);
            }
            if let Some(peeks) = window.try_state::<Peeks>() {
                peeks.touched(label);
            }
            if label == HUB_LABEL {
                hub_gone(window.app_handle());
            }
            if label == SEARCH_LABEL {
                if let Some(life) = window.try_state::<SearchLife>() {
                    life.closed();
                }
            }
            // A shared sticky note's window is gone; its note stays remembered in `meta.json`
            // while it is still on the desktop (a quit), and the label is never handed out again.
            if desk::is_label(label) {
                if let Some(desk) = window.try_state::<Desk>() {
                    desk.forget(label);
                }
            }
        }
        WindowEvent::CloseRequested { api, .. } => {
            if label == HUB_LABEL {
                // Without a tray icon there would be no way back to a hidden notes area: then it
                // closes, and closing the last window quits.
                if crate::tray::present(window.app_handle()) {
                    api.prevent_close();
                    match window.app_handle().get_webview_window(label) {
                        Some(webview) => hide_hub(&webview),
                        None => {
                            let _ = window.hide();
                        }
                    }
                }
            } else if is_on_desktop(label) {
                // The note saves its last keystrokes first, then closes itself (`close_note`,
                // `shared_sticky_close`, `locked_sticky_close`).
                api.prevent_close();
                let _ = window.emit_to(label, CLOSE_REQUESTED_EVENT, ());
            }
        }
        _ => {}
    }
}

/// The WebView2 side of resting and waking (Windows only).
#[cfg(windows)]
mod webview_rest {
    use hangar_note_core::ui::presence::PresenceStep;
    use tauri::{Manager as _, Runtime, WebviewWindow};
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows_core::Interface as _;

    use crate::locked_windows::Covers;

    /// Rest: invisible first (Tauri's `Webview::hide`, which sets the controller's `IsVisible` to
    /// false and hides the WebView's own child window), then the memory target low. Wake: the
    /// memory target normal first, then visible.
    pub fn tell<R: Runtime>(window: &WebviewWindow<R>, step: PresenceStep) {
        let webview = window.as_ref();
        match step {
            PresenceStep::Rest => {
                if let Err(error) = webview.hide() {
                    eprintln!("hangar-note: the window's view stays visible: {error}");
                }
                memory_target(window, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
            }
            PresenceStep::Wake => {
                memory_target(window, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
                // The page still shows a locked note; `locked_windows::drawn` shows the view.
                if window
                    .try_state::<Covers>()
                    .is_some_and(|covers| covers.hides(window.label()))
                {
                    return;
                }
                if let Err(error) = webview.show() {
                    eprintln!("hangar-note: the window's view stays invisible: {error}");
                }
            }
        }
    }

    /// `ICoreWebView2_19::put_MemoryUsageTargetLevel`. A WebView2 runtime without
    /// `ICoreWebView2_19` fails the cast, and the level stays as it is.
    fn memory_target<R: Runtime>(
        window: &WebviewWindow<R>,
        level: COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL,
    ) {
        let sent = window.with_webview(move |webview| {
            // SAFETY: Tauri runs this closure on the main thread, the thread the controller was
            // created on, which WebView2's COM objects require. The controller lives as long as
            // the window, which outlives this call. Both calls are plain COM method calls on valid
            // interface pointers that return only an HRESULT.
            let result = unsafe {
                webview
                    .controller()
                    .CoreWebView2()
                    .and_then(|core| core.cast::<ICoreWebView2_19>())
                    .and_then(|core| core.SetMemoryUsageTargetLevel(level))
            };
            if let Err(error) = result {
                eprintln!("hangar-note: memory target of the view not changed: {error}");
            }
        });
        if let Err(error) = sent {
            eprintln!("hangar-note: memory target of the view not changed: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_text_size_is_written_once_per_pause_and_again_after_a_change_during_the_write() {
        let (writing, written) = std::sync::mpsc::channel();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let saver = super::TextSizeSaver::start(std::time::Duration::from_millis(50), move || {
            let _ = writing.send(());
            let _ = held.recv();
        })
        .unwrap();
        let patience = std::time::Duration::from_secs(5);
        for _ in 0..5 {
            saver.changed();
        }
        written.recv_timeout(patience).unwrap();
        saver.changed();
        release.send(()).unwrap();
        written.recv_timeout(patience).unwrap();
        release.send(()).unwrap();
        assert!(written
            .recv_timeout(std::time::Duration::from_millis(200))
            .is_err());
    }

    use super::*;

    /// With Tauri's handler a dragged file's full path reaches any window that listens
    /// (`tauri://drag-*`), so no window has it; the frontend refuses files (`browserGuard.ts`).
    #[test]
    fn every_window_is_built_without_the_file_drop_handler() {
        let builder = concat!("WebviewWindowBuilder", "::new(");
        let sources = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap();
        let mut built = 0;
        for entry in sources {
            let path = entry.unwrap().path();
            let Ok(source) = std::fs::read_to_string(&path) else {
                continue;
            };
            for chain in source.split(builder).skip(1) {
                let chain = chain.split(".build()").next().unwrap_or_default();
                assert!(
                    chain.contains(".disable_drag_drop_handler()"),
                    "{}",
                    path.display()
                );
                built += 1;
            }
        }
        assert_eq!(built, 3);
    }

    /// ADR 0074: a note that is back counts as seen only when the person opens it. A sticky window
    /// loads its note at the start and after outside changes too. Read from the source, as the
    /// crate has no Tauri mock runtime.
    #[test]
    fn only_the_person_opening_a_sticky_note_counts_as_opening_it() {
        fn body<'a>(source: &'a str, name: &str) -> &'a str {
            let start = source.find(&format!("fn {name}")).expect(name);
            source[start..].split("\n}").next().expect(name)
        }
        let windows = include_str!("windows.rs");
        let tabs = include_str!("sticky_tabs.rs");
        let commands = include_str!("commands.rs");
        assert!(!body(commands, "get_sticky(").contains("sticky_opened"));
        assert!(body(commands, "get_sticky(").contains("note_opened"));
        for name in ["restore<", "peek_sticky<", "open_sticky_with<"] {
            assert!(!body(windows, name).contains("opened_by_person"), "{name}");
        }
        assert!(body(windows, "open_sticky<").contains("opened_by_person("));
        assert!(body(tabs, "activate<").contains("opened_by_person("));
        assert!(body(tabs, "attach_by_hand<").contains("opened_by_person("));
        assert!(body(windows, "opened_by_person(").contains("sticky_opened("));
    }

    /// ADR 0041: a window gets the exact color, not the classic base the file keeps in `color`.
    #[test]
    fn a_sticky_note_is_told_its_exact_color() {
        for color in ["teal", "#1188aa"] {
            let look = NoteLook {
                color: NoteColor::parse(color).expect("a color"),
                ..NoteLook::default()
            };
            let payload = serde_json::to_value(look_payload(&look)).expect("payload");
            assert_eq!(payload["color"], color);
        }
    }

    /// ADR 0020: a send from the notes area stops only on a sticky note's failed save.
    #[test]
    fn a_send_goes_on_unless_the_sticky_note_could_not_save() {
        assert!(send_after_flush(&Asked::NoWindow));
        assert!(send_after_flush(&Asked::NoAnswer));
        assert!(send_after_flush(&Asked::Answered(NoteReply::Saved)));
        assert!(!send_after_flush(&Asked::Answered(NoteReply::NotSaved)));
        // `flush` for another program: one text on no disk is enough for a no.
        let asked = |asked| [("notes".to_owned(), asked)];
        let saved = asked(Asked::Answered(NoteReply::Saved));
        assert!(everything_saved(&saved, true));
        assert!(!everything_saved(&saved, false));
        assert!(!everything_saved(&asked(Asked::NoAnswer), true));
        assert!(!everything_saved(
            &asked(Asked::Answered(NoteReply::NotSaved)),
            true
        ));
    }
    use hangar_note_core::categories::CategoryError;
    use hangar_note_core::docfile::DocIo;
    use hangar_note_core::history::HistoryError;
    use hangar_note_core::marks::MarkError;
    use hangar_note_core::templates::TemplateError;

    #[test]
    fn the_hidden_notes_area_waits_five_minutes_unless_a_debug_build_says_otherwise() {
        assert_eq!(HUB_CLOSE_AFTER, Duration::from_secs(300));
        assert_eq!(close_after_from(None, true), HUB_CLOSE_AFTER);
        assert_eq!(close_after_from(Some("20"), false), HUB_CLOSE_AFTER);
        assert_eq!(close_after_from(Some("20"), true), Duration::from_secs(20));
        assert_eq!(close_after_from(Some(" 7 "), true), Duration::from_secs(7));
        assert_eq!(close_after_from(Some("0"), true), Duration::from_secs(1));
        for odd in ["", "x", "-3", "1.5"] {
            assert_eq!(close_after_from(Some(odd), true), HUB_CLOSE_AFTER, "{odd}");
        }
    }

    const ID: &str = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
    const OTHER: &str = "0b7f6a0e-3c1d-4c5e-9a8b-1f2e3d4c5b6a";
    const SCOPE: &str = "0123456789abcdef0123456789abcdef";

    fn key(scope: &str, id: &str) -> NoteKey {
        NoteKey {
            scope: scope.into(),
            id: id.into(),
        }
    }

    #[test]
    fn labels_name_exactly_one_note() {
        for k in [key(GENERAL_KEY, ID), key(SCOPE, ID)] {
            assert_eq!(sticky_of(&sticky_label(&k)), Some(k));
        }
        assert_eq!(
            sticky_label(&key(GENERAL_KEY, ID)),
            format!("note-general-{ID}")
        );
        assert_eq!(sticky_of(HUB_LABEL), None);
        assert_eq!(sticky_of("note-"), None);
        assert_eq!(sticky_of(&format!("note-{ID}")), None);
        assert_eq!(sticky_of("note-general-../x"), None);
        assert_eq!(
            sticky_of(&format!("note-{}-{ID}", SCOPE.to_uppercase())),
            None
        );
        // Uppercase would be a second label for the same note.
        assert_eq!(
            sticky_of(&format!("note-general-{}", ID.to_uppercase())),
            None
        );
    }

    #[test]
    fn sticky_notes_may_only_touch_their_own_note() {
        let own = sticky_label(&key(GENERAL_KEY, ID));
        assert!(may_touch(HUB_LABEL, &key(SCOPE, OTHER)));
        assert!(may_touch(&own, &key(GENERAL_KEY, ID)));
        assert!(!may_touch(&own, &key(GENERAL_KEY, OTHER)));
        assert!(!may_touch(&own, &key(SCOPE, ID)));
        assert!(!may_touch("main", &key(GENERAL_KEY, ID)));
        assert!(checked_key(&own, &NoteFolder::general(), &ID.to_uppercase()).is_ok());
        assert!(matches!(
            checked_key(&own, &NoteFolder::general(), OTHER),
            Err(AppError::NotAllowed)
        ));
    }

    #[test]
    fn only_the_notes_area_and_sticky_notes_copy_text_of_at_most_one_note() {
        let own = sticky_label(&key(GENERAL_KEY, ID));
        assert!(check_copy(HUB_LABEL, "Text", false).is_ok());
        assert!(check_copy(&own, "", false).is_ok());
        assert!(check_copy(HUB_LABEL, &"x".repeat(MAX_NOTE_BYTES), false).is_ok());
        for label in ["main", "note-", "note-general-x", ""] {
            assert!(matches!(
                check_copy(label, "Text", false),
                Err(AppError::NotAllowed)
            ));
        }
        let large = "x".repeat(MAX_NOTE_BYTES + 1);
        let error = check_copy(&own, &large, false).unwrap_err();
        assert!(matches!(
            error,
            AppError::Service(ServiceError::Notes(NotesError::TooLarge { .. }))
        ));
        // The message names the size, never the text.
        assert!(!error.to_string().contains("xxxx"));
    }

    #[test]
    fn windows_go_nowhere_but_the_apps_own_pages() {
        let url = |text: &str| tauri::Url::parse(text).unwrap();
        let dev = url("http://localhost:1430");
        for (text, windows, allowed) in [
            ("tauri://localhost/index.html", false, true),
            ("tauri://localhost/", true, true),
            ("http://tauri.localhost/index.html", true, true),
            ("https://tauri.localhost/index.html", true, true),
            // Served by Tauri only on Windows; elsewhere a name that may reach any local server.
            ("http://tauri.localhost/index.html", false, false),
            ("http://tauri.localhost:8080/", true, false),
            ("tauri://elsewhere/", false, false),
            ("https://example.invalid/", true, false),
            ("http://localhost:1430/index.html", true, false),
            ("file:///C:/x.html", true, false),
            ("data:text/html,x", true, false),
            ("javascript:void(0)", true, false),
            ("about:blank", true, false),
        ] {
            assert_eq!(
                navigation_allowed(&url(text), windows, None),
                allowed,
                "{text} windows={windows}"
            );
        }
        // The dev server, in debug builds only, and only its own origin.
        assert!(navigation_allowed(
            &url("http://localhost:1430/src/main.tsx"),
            true,
            Some(&dev)
        ));
        assert!(!navigation_allowed(
            &url("http://localhost:1431/"),
            true,
            Some(&dev)
        ));
        assert!(!navigation_allowed(
            &url("https://localhost:1430/"),
            true,
            Some(&dev)
        ));
    }

    #[test]
    fn a_sticky_window_is_titled_after_its_note_only() {
        assert_eq!(
            sticky_title("Einkaufen", "Notiz"),
            "Einkaufen · Hangar Note"
        );
        // Without a title the window is named in the chosen language.
        assert_eq!(sticky_title("", "Notiz"), "Notiz · Hangar Note");
        assert_eq!(sticky_title(" \t\r\n", "Note"), "Note · Hangar Note");
        assert_eq!(sticky_title("", ""), "Hangar Note");
        // Direction characters go, control characters part words like spaces.
        assert_eq!(
            sticky_title("Plan\r\nB\u{7}\u{202E}gnp.txt\u{2069}", "Note"),
            "Plan B gnp.txt · Hangar Note"
        );
        // Zero-width and other format characters go as well (B7).
        assert_eq!(sticky_title("a\u{200B}b", "Note"), "ab · Hangar Note");
        assert_eq!(
            sticky_title("x\u{2060}y\u{FEFF}z\u{E0041}", "Note"),
            "xyz · Hangar Note"
        );
        assert_eq!(
            sticky_title("\u{200B}\u{200D}", "Note"),
            "Note · Hangar Note"
        );
        // A long title is cut to 60 characters, the last one an ellipsis.
        let long = sticky_title(&"x".repeat(200), "Note");
        let name = long.strip_suffix(" · Hangar Note").unwrap();
        assert_eq!(name.chars().count(), MAX_TITLE_CHARS);
        assert!(name.ends_with('…'));
        let exact = "ä".repeat(MAX_TITLE_CHARS);
        assert_eq!(
            sticky_title(&exact, "Note"),
            format!("{exact} · Hangar Note")
        );
    }

    #[test]
    fn the_theme_setting_picks_the_native_theme() {
        assert_eq!(native_theme(Theme::System), None);
        assert_eq!(native_theme(Theme::Light), Some(tauri::Theme::Light));
        assert_eq!(native_theme(Theme::Dark), Some(tauri::Theme::Dark));
    }

    #[test]
    fn errors_the_window_acts_on_arrive_as_stable_codes() {
        let code = |error: AppError| serde_json::to_value(error).unwrap();
        assert_eq!(code(AppError::NotSaved), serde_json::json!(NOT_SAVED_CODE));
        assert_eq!(
            code(ServiceError::OnDesktop.into()),
            serde_json::json!("on-desktop")
        );
        assert_eq!(
            code(ServiceError::NotOpen.into()),
            serde_json::json!("not-open")
        );
        assert_eq!(
            code(NotesError::ReadOnly.into()),
            serde_json::json!("read-only")
        );
        assert_eq!(
            code(NotesError::Changed.into()),
            serde_json::json!("changed")
        );
        assert_eq!(code(AppError::NotAllowed), serde_json::json!("not-allowed"));
    }

    /// A sticky note's refused menu texts answer `not-allowed` like any refusal, but only a
    /// refusal outside normal work reaches the log.
    #[test]
    fn a_sticky_notes_kept_menu_texts_are_refused_without_a_log_line() {
        assert_eq!(
            serde_json::to_value(AppError::LabelsKept).unwrap(),
            serde_json::json!(NOT_ALLOWED_CODE)
        );
        assert_eq!(AppError::LabelsKept.log_line(), None);
        // Logged where it happened, once, not again for every note that shares it (ADR 0055).
        assert_eq!(
            AppError::Service(ServiceError::Shared("io")).log_line(),
            None
        );
        let line = AppError::NotAllowed.log_line().unwrap();
        assert!(line.starts_with("hangar-note: not-allowed: "), "{line}");
    }

    use hangar_note_core::locked::views::SessionError;
    use hangar_note_core::locked::{LockedError, MoveError as LockedMoveError, SlotError};
    use hangar_note_core::saved_searches::SearchError;
    use hangar_note_core::snippets::SnippetError;
    use hangar_note_core::to_hangar::team::{Refusal, TeamCode, TeamError};
    use hangar_note_core::vault::moves::MoveError;
    use hangar_note_core::vault::NotesCryptoError;
    use hangar_note_core::vault::{GitError, KeychainError, VaultError};

    const INNER: &str = "marker-inner-8d2";

    /// One error of every variant, each with the marker and a path in its inner text where it has
    /// one. [`every_variant_is_listed`] makes the compiler complain when a variant is missing.
    fn every_error() -> Vec<AppError> {
        use crate::import::ImportCommandError;
        let path = || {
            std::path::PathBuf::from(if cfg!(windows) {
                format!(r"C:\Users\someone\notes\general\{INNER}.md")
            } else {
                format!("/home/someone/notes/general/{INNER}.md")
            })
        };
        let io = || std::io::Error::other(format!("{INNER} at {}", path().display()));
        let notes = |error: NotesError| AppError::Service(ServiceError::Notes(error));
        let categories = |error: CategoryError| AppError::Service(ServiceError::Categories(error));
        let templates = |error: TemplateError| AppError::Service(ServiceError::Templates(error));
        let searches = |error: SearchError| AppError::Service(ServiceError::Searches(error));
        let vault = AppError::Vault;
        vec![
            AppError::NotAllowed,
            AppError::LabelsKept,
            AppError::NotSaved,
            AppError::NoAnswer,
            notes(NotesError::InvalidTitle("must not be empty")),
            notes(NotesError::InvalidId),
            notes(NotesError::UnknownNote),
            notes(NotesError::InvalidFolder("path must be absolute")),
            notes(NotesError::TooLarge { size: 2, max: 1 }),
            notes(NotesError::IndexFull("too many notes")),
            notes(NotesError::NotText),
            notes(NotesError::InvalidQuery("too long")),
            notes(NotesError::ReadOnly),
            notes(NotesError::Changed),
            notes(NotesError::Io {
                path: path(),
                source: io(),
            }),
            AppError::Service(ServiceError::Meta(MetaError::InvalidBounds)),
            AppError::Service(ServiceError::Meta(MetaError::InvalidCard)),
            AppError::Service(ServiceError::Meta(MetaError::Io {
                path: path(),
                source: io(),
            })),
            AppError::Service(ServiceError::OnDesktop),
            AppError::Service(ServiceError::NotOpen),
            AppError::Service(ServiceError::NotATask),
            AppError::Service(ServiceError::NoRepository),
            categories(CategoryError::InvalidName("too long")),
            categories(CategoryError::Exists),
            categories(CategoryError::Limit),
            categories(CategoryError::Unknown),
            categories(CategoryError::InvalidId),
            categories(CategoryError::Io {
                path: path(),
                source: io(),
            }),
            AppError::Service(ServiceError::Marks(MarkError::InvalidId)),
            AppError::Service(ServiceError::Marks(MarkError::InvalidDay)),
            AppError::Service(ServiceError::Marks(MarkError::InvalidSymbol)),
            AppError::Service(ServiceError::Marks(MarkError::InvalidBranch)),
            AppError::Service(ServiceError::Marks(MarkError::TooManyBranches)),
            AppError::Service(ServiceError::Marks(MarkError::Io(DocIo {
                path: path(),
                source: io(),
            }))),
            searches(SearchError::InvalidName("too long")),
            searches(SearchError::InvalidQuery("too long")),
            searches(SearchError::Exists),
            searches(SearchError::Limit),
            searches(SearchError::Newer),
            searches(SearchError::Unknown),
            searches(SearchError::InvalidId),
            searches(SearchError::Io(DocIo {
                path: path(),
                source: io(),
            })),
            templates(TemplateError::InvalidName("too long")),
            templates(TemplateError::Exists),
            templates(TemplateError::Limit),
            templates(TemplateError::TooLarge),
            templates(TemplateError::Unknown),
            templates(TemplateError::InvalidId),
            templates(TemplateError::Io(DocIo {
                path: path(),
                source: io(),
            })),
            AppError::Service(ServiceError::History(HistoryError::Io {
                path: path(),
                source: io(),
            })),
            AppError::Service(ServiceError::History(HistoryError::Unknown)),
            AppError::Service(ServiceError::History(HistoryError::InvalidId)),
            AppError::Service(ServiceError::History(HistoryError::NotText)),
            AppError::Service(ServiceError::History(HistoryError::Off)),
            AppError::Settings(SettingsError::UnknownLanguage),
            AppError::Settings(SettingsError::InvalidColorName),
            AppError::Settings(SettingsError::InvalidColor),
            AppError::Settings(SettingsError::InvalidTextSize),
            AppError::Settings(SettingsError::InvalidTime),
            AppError::Settings(SettingsError::InvalidProject),
            AppError::Settings(SettingsError::Io {
                path: path(),
                source: io(),
            }),
            AppError::Export(ExportError::TooLarge { size: 2, max: 1 }),
            AppError::Export(ExportError::Io {
                path: path().display().to_string(),
                source: io(),
            }),
            AppError::Export(ExportError::NotAPath),
            AppError::Image(ImageError::Type),
            AppError::Image(ImageError::TooLarge),
            AppError::Image(ImageError::Missing),
            AppError::Image(ImageError::Notes(NotesError::ReadOnly)),
            AppError::Family(FamilyError::NotInstalled),
            AppError::Family(FamilyError::Start(io())),
            AppError::Family(FamilyError::Page(io())),
            AppError::Notices(NoticesError::Read(io())),
            AppError::Notices(NoticesError::TooLarge),
            AppError::Notices(NoticesError::NotText),
            AppError::Update(UpdateCode::Offline),
            AppError::Update(UpdateCode::Failed),
            AppError::Update(UpdateCode::Signature),
            AppError::Update(UpdateCode::NoUpdate),
            AppError::Update(UpdateCode::Off),
            AppError::Update(UpdateCode::NotSaved),
            AppError::Autostart(format!("{INNER} {}", path().display())),
            AppError::Clipboard(format!("{INNER} {}", path().display())),
            AppError::Task(format!("{INNER} {}", path().display())),
            AppError::Tauri(tauri::Error::Anyhow(io().into())),
            vault(VaultError::NotRepository),
            vault(VaultError::AlreadyOn),
            vault(VaultError::NotOn),
            vault(VaultError::NoSetup),
            vault(VaultError::Locked),
            vault(VaultError::Damaged),
            vault(VaultError::NewerFormat),
            vault(VaultError::TeamVault),
            vault(VaultError::Downgraded),
            vault(VaultError::Unconfirmed),
            vault(VaultError::UnknownNote),
            vault(VaultError::Unreadable),
            vault(VaultError::InvalidId),
            vault(VaultError::InvalidTitle("too long")),
            vault(VaultError::InvalidLabel),
            vault(VaultError::TooLarge),
            vault(VaultError::UnsafeFolder),
            vault(VaultError::KeychainUnusable),
            vault(VaultError::TooManyKeys),
            vault(VaultError::Busy),
            vault(VaultError::LockUnavailable),
            vault(VaultError::Changed),
            vault(VaultError::Keychain(KeychainError::Denied)),
            vault(VaultError::Git(GitError::Spawn(io()))),
            vault(VaultError::Crypto(NotesCryptoError::Decrypt)),
            vault(VaultError::Crypto(NotesCryptoError::TooLarge)),
            vault(VaultError::Hangar(TeamError::NotRunning)),
            vault(VaultError::Hangar(TeamError::Busy { retry: None })),
            vault(VaultError::Hangar(TeamError::Io(io()))),
            vault(VaultError::Hangar(TeamError::Refused(Refusal {
                code: TeamCode::Renewing,
                from: false,
                retry: None,
            }))),
            vault(VaultError::Io {
                what: "note file",
                source: io(),
            }),
            AppError::Move(MoveError::Vault(VaultError::Changed)),
            AppError::Move(MoveError::Service(ServiceError::OnDesktop)),
            AppError::Import(ImportError::NotLocal),
            AppError::Import(ImportError::NotAFolder),
            AppError::Import(ImportError::NotesFolder),
            AppError::Import(ImportError::NotDownloaded),
            AppError::Import(ImportError::StickyNotFound),
            AppError::Import(ImportError::Unsupported),
            AppError::Import(ImportError::StickyUnreadable),
            AppError::Import(ImportError::Cancelled),
            AppError::Import(ImportError::Service(ServiceError::Notes(
                NotesError::ReadOnly,
            ))),
            AppError::ImportSession(ImportCommandError::Busy),
            AppError::ImportSession(ImportCommandError::Unknown),
            AppError::Sets(hangar_note_core::sets::SetError::Exists),
            AppError::Snippets(SnippetError::InvalidKey),
            AppError::Snippets(SnippetError::InvalidText),
            AppError::Snippets(SnippetError::Exists),
            AppError::Snippets(SnippetError::Limit),
            AppError::Snippets(SnippetError::Newer),
            AppError::Snippets(SnippetError::Unknown),
            AppError::Snippets(SnippetError::InvalidId),
            AppError::Locked(SessionError::Busy),
            AppError::Locked(SessionError::NotWatched),
            AppError::Locked(SessionError::NoSetUp),
            AppError::Locked(SessionError::Elsewhere),
            AppError::Locked(SessionError::Unsaved),
            AppError::Locked(SessionError::VersionsOff),
            AppError::Locked(SessionError::Query),
            AppError::Locked(SlotError::WrongCode.into()),
            AppError::Locked(LockedError::UnknownNote.into()),
            AppError::Locked(LockedMoveError::HasImages.into()),
            AppError::Locked(LockedMoveError::OtherVault.into()),
        ]
    }

    #[allow(dead_code)]
    fn every_variant_is_listed(error: &AppError) {
        use crate::import::ImportCommandError;
        match error {
            AppError::NotAllowed
            | AppError::LabelsKept
            | AppError::NotSaved
            | AppError::NoAnswer
            | AppError::Settings(
                SettingsError::UnknownLanguage
                | SettingsError::InvalidColorName
                | SettingsError::InvalidColor
                | SettingsError::InvalidTextSize
                | SettingsError::InvalidTime
                | SettingsError::InvalidProject
                | SettingsError::Io { .. },
            )
            | AppError::Export(
                ExportError::TooLarge { .. } | ExportError::Io { .. } | ExportError::NotAPath,
            )
            | AppError::Image(
                ImageError::Type
                | ImageError::TooLarge
                | ImageError::Missing
                | ImageError::Notes(_),
            )
            | AppError::Family(
                FamilyError::NotInstalled | FamilyError::Start(_) | FamilyError::Page(_),
            )
            | AppError::Notices(
                NoticesError::Read(_) | NoticesError::TooLarge | NoticesError::NotText,
            )
            | AppError::Update(
                UpdateCode::Offline
                | UpdateCode::Failed
                | UpdateCode::Signature
                | UpdateCode::NoUpdate
                | UpdateCode::Off
                | UpdateCode::NotSaved,
            )
            | AppError::Autostart(_)
            | AppError::Sets(_)
            | AppError::Snippets(_)
            // Their own codes are the core's to test.
            | AppError::Attach(_)
            | AppError::Locked(
                SessionError::Slot(_)
                | SessionError::Move(_)
                | SessionError::Busy
                | SessionError::NotWatched
                | SessionError::NoSetUp
                | SessionError::Elsewhere
                | SessionError::Unsaved
                | SessionError::VersionsOff
                | SessionError::Query,
            )
            | AppError::Clipboard(_)
            | AppError::Task(_)
            | AppError::Tauri(_)
            | AppError::Move(MoveError::Vault(_)
                | MoveError::Service(_)
                | MoveError::HasFiles
                | MoveError::HasImages,
            )
            | AppError::Import(
                ImportError::NotLocal
                | ImportError::NotAFolder
                | ImportError::NotesFolder
                | ImportError::NotDownloaded
                | ImportError::StickyNotFound
                | ImportError::Unsupported
                | ImportError::StickyUnreadable
                | ImportError::Cancelled
                | ImportError::Service(_),
            )
            | AppError::ImportSession(ImportCommandError::Busy | ImportCommandError::Unknown) => {}
            AppError::Vault(vault) => match vault {
                VaultError::NotRepository
                | VaultError::AlreadyOn
                | VaultError::NotOn
                | VaultError::NoSetup
                | VaultError::Locked
                | VaultError::Damaged
                | VaultError::NewerFormat
                | VaultError::TeamVault
                | VaultError::Downgraded
                | VaultError::Unconfirmed
                | VaultError::UnknownNote
                | VaultError::Unreadable
                | VaultError::InvalidId
                | VaultError::InvalidTitle(_)
                | VaultError::InvalidLabel
                | VaultError::TooLarge
                | VaultError::UnsafeFolder
                | VaultError::KeychainUnusable
                | VaultError::TooManyKeys
                | VaultError::Busy
                | VaultError::LockUnavailable
                | VaultError::Changed
                | VaultError::OldKey
                | VaultError::Keychain(_)
                | VaultError::Git(_)
                | VaultError::Crypto(_)
                | VaultError::Hangar(_)
                | VaultError::Io { .. } => {}
            },
            AppError::Service(service) => match service {
                ServiceError::OnDesktop
                | ServiceError::NotATask
                | ServiceError::NoRepository
                | ServiceError::Shared(_)
                | ServiceError::NotOpen
                | ServiceError::Meta(
                    MetaError::InvalidBounds | MetaError::InvalidCard | MetaError::Io { .. },
                )
                | ServiceError::Categories(
                    CategoryError::InvalidName(_)
                    | CategoryError::Exists
                    | CategoryError::Limit
                    | CategoryError::Unknown
                    | CategoryError::InvalidId
                    | CategoryError::Io { .. },
                )
                | ServiceError::Marks(
                    MarkError::InvalidId
                    | MarkError::InvalidDay
                    | MarkError::InvalidSymbol
                    | MarkError::InvalidBranch
                    | MarkError::TooManyBranches
                    | MarkError::Io(_),
                )
                | ServiceError::Searches(
                    SearchError::InvalidName(_)
                    | SearchError::InvalidQuery(_)
                    | SearchError::Exists
                    | SearchError::Limit
                    | SearchError::Newer
                    | SearchError::Unknown
                    | SearchError::InvalidId
                    | SearchError::Io(_),
                )
                | ServiceError::Templates(
                    TemplateError::InvalidName(_)
                    | TemplateError::Exists
                    | TemplateError::Limit
                    | TemplateError::TooLarge
                    | TemplateError::Unknown
                    | TemplateError::InvalidId
                    | TemplateError::Io(_),
                )
                | ServiceError::History(
                    HistoryError::Io { .. }
                    | HistoryError::Unknown
                    | HistoryError::InvalidId
                    | HistoryError::NotText
                    | HistoryError::Off,
                ) => {}
                ServiceError::Notes(notes) => match notes {
                    NotesError::InvalidTitle(_)
                    | NotesError::InvalidId
                    | NotesError::UnknownNote
                    | NotesError::InvalidFolder(_)
                    | NotesError::TooLarge { .. }
                    | NotesError::IndexFull(_)
                    | NotesError::NotText
                    | NotesError::InvalidQuery(_)
                    | NotesError::ReadOnly
                    | NotesError::Changed
                    | NotesError::Io { .. } => {}
                },
            },
        }
    }

    /// ADR 0016, security review: only the notes area's rename by the person rewrites links.
    #[test]
    fn only_the_notes_area_takes_links_along() {
        assert!(relinks(HUB_LABEL, true));
        assert!(!relinks(HUB_LABEL, false));
        let sticky = format!("{NOTE_PREFIX}general-1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5");
        assert!(!relinks(&sticky, true));
        assert!(!relinks("other", true));
    }

    /// Security review B4: every error goes over IPC as one fixed code, never as text; no value
    /// holds a path separator or anything of the inner text.
    #[test]
    fn every_error_reaches_the_window_as_a_fixed_code() {
        let codes = [
            "not-allowed",
            "not-allowed",
            "not-saved",
            "no-answer",
            "invalid-title",
            "invalid-id",
            "not-found",
            "invalid",
            "too-large",
            "too-large",
            "invalid",
            "invalid",
            "read-only",
            "changed",
            "io",
            "invalid",
            "invalid",
            "io",
            "on-desktop",
            "not-open",
            "invalid",
            "invalid",
            "invalid-title",
            "category-exists",
            "category-limit",
            "not-found",
            "invalid-id",
            "io",
            "invalid-id",
            "invalid",
            "invalid",
            "invalid",
            "too-large",
            "io",
            "search-name-invalid",
            "search-query-invalid",
            "search-exists",
            "search-limit",
            "search-newer",
            "not-found",
            "invalid-id",
            "io",
            "invalid-title",
            "template-exists",
            "template-limit",
            "template-too-large",
            "not-found",
            "invalid-id",
            "io",
            "io",
            "not-found",
            "invalid-id",
            "invalid",
            "versions-off",
            "invalid",
            "invalid",
            "invalid",
            "invalid",
            "invalid",
            "invalid",
            "io",
            "too-large",
            "io",
            "not-a-path",
            "image-type",
            "image-too-large",
            "image-missing",
            "read-only",
            "not-installed",
            "start-failed",
            "page-failed",
            "notices-unreadable",
            "notices-unreadable",
            "notices-unreadable",
            "update-offline",
            "update-failed",
            "update-signature",
            "update-none",
            "update-off",
            "not-saved",
            "autostart",
            "clipboard",
            "task",
            "window",
            "not-repository",
            "already-on",
            "not-on",
            "no-setup",
            "locked",
            "damaged",
            "newer-format",
            "team-vault",
            "downgraded",
            "vault-unconfirmed",
            "not-found",
            "unreadable",
            "invalid-id",
            "invalid-title",
            "invalid",
            "too-large",
            "unsafe-folder",
            "keychain-unusable",
            "keychain",
            "busy",
            "lock-unavailable",
            "changed",
            "keychain",
            "git",
            "crypto",
            "too-large",
            "hangar-not-running",
            "hangar-busy",
            "hangar-refused",
            "renewing",
            "io",
            "changed",
            "on-desktop",
            "not-local",
            "not-a-folder",
            "notes-folder",
            "not-downloaded",
            "sticky-not-found",
            "unsupported",
            "sticky-unreadable",
            "cancelled",
            "read-only",
            "busy",
            "unknown-import",
            "set-exists",
            "snippet-key-invalid",
            "snippet-text-invalid",
            "snippet-exists",
            "snippet-limit",
            "snippet-newer",
            "not-found",
            "invalid-id",
            "busy",
            "session-not-watched",
            "no-set-up",
            "open-elsewhere",
            "not-saved-yet",
            "versions-off",
            "invalid",
            "wrong-code",
            "not-found",
            "has-images",
            "waits-for-other-vault",
        ];
        let errors = every_error();
        assert_eq!(errors.len(), codes.len());
        for (error, expected) in errors.into_iter().zip(codes) {
            let shown = format!("{error:?}");
            let sent = serde_json::to_value(&error).unwrap();
            let sent = sent.as_str().unwrap_or_else(|| panic!("{shown}"));
            assert_eq!(sent, expected, "{shown}");
            for forbidden in ['\\', '/'] {
                assert!(!sent.contains(forbidden), "{shown}: {sent}");
            }
            assert!(!sent.contains(INNER), "{shown}: {sent}");
        }
    }

    /// Security review B3: a forced I/O error of a note titled with a marker logs scope key, kind
    /// of file and OS error number, never the title.
    #[test]
    fn a_failed_note_write_logs_no_title() {
        let dir = hangar_note_core::test_support::TempDir::new("windows-log");
        let store = hangar_note_core::notes::NotesStore::new(
            &dir.path().join("notes"),
            Arc::new(std::sync::atomic::AtomicBool::new(true)),
        );
        let folder = NoteFolder::general();
        let id = store.create_note(&folder, "marker-titel-71b").unwrap();
        let file = store.note_path(&folder, &id).unwrap();
        assert!(file.to_string_lossy().contains("marker-titel-71b"));
        // Forced: on Windows a read-only target refuses the rename over it; on Unix a read-only
        // folder refuses the temporary file next to it.
        let locked = if cfg!(windows) {
            file.clone()
        } else {
            file.parent().unwrap().to_path_buf()
        };
        let mut permissions = std::fs::metadata(&locked).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&locked, permissions.clone()).unwrap();
        let result = store.write_note(&folder, &id, "new text");
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&locked, permissions).unwrap();
        let error = match result {
            Err(error) => error,
            #[cfg(windows)]
            Ok(()) => panic!("the write went through"),
            // Root on Unix writes anyway; there is nothing to log then.
            #[cfg(not(windows))]
            Ok(()) => return,
        };
        let error = AppError::from(error);
        let line = error.log_line().unwrap();
        assert!(!line.contains("marker-titel-71b"), "{line}");
        assert!(!line.contains(&*dir.path().to_string_lossy()), "{line}");
        assert!(line.contains("note in area general"), "{line}");
        assert!(line.contains("os error"), "{line}");
        assert_eq!(serde_json::to_value(&error).unwrap(), "denied");
    }

    #[test]
    fn storage_failures_reach_the_window_as_codes_without_path_or_os_text() {
        let code = |error: AppError| serde_json::to_value(error).unwrap();
        let path = std::path::PathBuf::from(if cfg!(windows) {
            r"C:\Users\someone\notes\general\Secret plan.md"
        } else {
            "/home/someone/notes/general/Secret plan.md"
        });
        let notes = |kind: std::io::ErrorKind| -> AppError {
            NotesError::Io {
                path: path.clone(),
                source: kind.into(),
            }
            .into()
        };
        for (error, expected) in [
            (notes(std::io::ErrorKind::PermissionDenied), "denied"),
            (notes(std::io::ErrorKind::ReadOnlyFilesystem), "denied"),
            (notes(std::io::ErrorKind::StorageFull), "disk-full"),
            (notes(std::io::ErrorKind::NotFound), "not-found"),
            (notes(std::io::ErrorKind::InvalidData), "io"),
            (
                NotesError::TooLarge {
                    size: MAX_NOTE_BYTES + 1,
                    max: MAX_NOTE_BYTES,
                }
                .into(),
                "too-large",
            ),
            (NotesError::UnknownNote.into(), "not-found"),
            (
                MetaError::Io {
                    path: path.clone(),
                    source: std::io::Error::from_raw_os_error(if cfg!(windows) { 112 } else { 28 }),
                }
                .into(),
                "disk-full",
            ),
            (
                AppError::Settings(SettingsError::Io {
                    path: path.clone(),
                    source: std::io::ErrorKind::PermissionDenied.into(),
                }),
                "denied",
            ),
            (
                AppError::Export(ExportError::Io {
                    path: path.display().to_string(),
                    source: std::io::Error::from_raw_os_error(if cfg!(windows) { 5 } else { 13 }),
                }),
                "denied",
            ),
        ] {
            let text = error.to_string();
            let sent = code(error);
            assert_eq!(sent, serde_json::json!(expected), "{text}");
            assert!(!sent.as_str().unwrap().contains("Secret plan"));
        }
        // The errors meant for the person are codes too (B4).
        assert_eq!(
            code(NotesError::InvalidTitle("must not be empty").into()),
            serde_json::json!("invalid-title")
        );
        assert_eq!(
            code(AppError::Export(ExportError::NotAPath)),
            serde_json::json!("not-a-path")
        );
    }

    #[test]
    fn the_debouncer_waits_for_quiet_and_keeps_the_last_value() {
        let start = Instant::now();
        let mut debouncer = Debouncer::new(Duration::from_millis(500));
        debouncer.push("a".into(), 1, start);
        debouncer.push("a".into(), 2, start + Duration::from_millis(300));
        debouncer.push("b".into(), 9, start + Duration::from_millis(100));
        assert_eq!(
            debouncer.next_due(),
            Some(start + Duration::from_millis(600))
        );
        assert!(debouncer.due(start + Duration::from_millis(500)).is_empty());
        assert_eq!(
            debouncer.due(start + Duration::from_millis(600)),
            vec![("b".to_owned(), 9)]
        );
        assert!(debouncer.due(start + Duration::from_millis(700)).is_empty());
        assert_eq!(
            debouncer.due(start + Duration::from_millis(800)),
            vec![("a".to_owned(), 2)]
        );
        assert_eq!(debouncer.next_due(), None);
    }

    #[test]
    fn flushing_takes_one_or_all_values_at_once() {
        let now = Instant::now();
        let mut debouncer = Debouncer::new(Duration::from_secs(60));
        debouncer.push("a".into(), 1, now);
        debouncer.push("b".into(), 2, now);
        assert_eq!(debouncer.take(Some("a")), vec![("a".to_owned(), 1)]);
        assert!(debouncer.take(Some("a")).is_empty());
        assert_eq!(debouncer.take(None), vec![("b".to_owned(), 2)]);
        assert_eq!(debouncer.next_due(), None);
    }

    #[test]
    fn the_saver_writes_places_after_the_quiet_time_and_on_flush() {
        use std::sync::atomic::AtomicBool;
        let dir = hangar_note_core::test_support::TempDir::new("windows-saver");
        let store = hangar_note_core::notes::NotesStore::new(
            &dir.path().join("notes"),
            Arc::new(AtomicBool::new(true)),
        );
        let meta = hangar_note_core::meta::MetaStore::open(
            &dir.path().join("meta.json"),
            hangar_note_core::meta::MetaWrites::Allowed,
        );
        let categories = hangar_note_core::categories::CategoryStore::open(
            &dir.path().join("categories.json"),
            hangar_note_core::meta::MetaWrites::Allowed,
        );
        let (marks, templates) = hangar_note_core::test_support::own_stores(dir.path());
        let service = Arc::new(NotesService::new(store, meta, categories, marks, templates));
        let k = key(GENERAL_KEY, ID);
        let label = sticky_label(&k);
        let saver = BoundsSaver::start(service.clone());
        let first = Bounds {
            x: 10.0,
            y: 20.0,
            width: 300.0,
            height: 280.0,
        };
        let last = Bounds { x: 50.0, ..first };
        saver.moved(label.clone(), k.clone(), first, false);
        saver.moved(label.clone(), k.clone(), last, false);
        saver.flush(Some(&label));
        assert_eq!(service.meta().get(&k.scope, &k.id).bounds, Some(last));
        let later = Bounds { y: 99.0, ..last };
        saver.moved(label.clone(), k.clone(), later, false);
        std::thread::sleep(BOUNDS_DELAY + Duration::from_millis(400));
        assert_eq!(service.meta().get(&k.scope, &k.id).bounds, Some(later));

        // A shared sticky note's place goes to its vault's entry, which its label does not name
        // (ADR 0021 and 0022, "Sticky notes and sending").
        let shared = key("shared-00112233445566778899aabbccddeeff", ID);
        saver.moved("shared-note-0".to_owned(), shared.clone(), first, false);
        saver.flush(Some("shared-note-0"));
        assert_eq!(
            service.meta().get(&shared.scope, &shared.id).bounds,
            Some(first)
        );

        // ADR 0034: a rolled-up window reports its title bar's height; place and width follow,
        // the height of the note stays, and a window rolled out writes its real height again.
        let rolled = Bounds {
            x: 70.0,
            width: 340.0,
            height: bounds::ROLLED_HEIGHT,
            ..first
        };
        saver.moved(label.clone(), k.clone(), rolled, true);
        saver.flush(Some(&label));
        assert_eq!(
            service.meta().get(&k.scope, &k.id).bounds,
            Some(Bounds {
                height: later.height,
                ..rolled
            })
        );
        let out = Bounds {
            height: 300.0,
            ..rolled
        };
        saver.moved(label.clone(), k.clone(), out, false);
        saver.flush(Some(&label));
        assert_eq!(service.meta().get(&k.scope, &k.id).bounds, Some(out));
    }

    #[test]
    fn a_roll_request_for_the_state_the_window_has_changes_nothing() {
        assert_eq!(roll_plan(false, false), RollPlan::Nothing);
        assert_eq!(roll_plan(true, true), RollPlan::Nothing);
        assert_eq!(roll_plan(false, true), RollPlan::Roll);
        assert_eq!(roll_plan(true, false), RollPlan::Unroll);
    }

    #[test]
    fn the_rolled_up_windows_are_told_apart_by_label() {
        let rolled = RolledNotes::default();
        assert!(!rolled.contains("note-a"));
        rolled.set("note-a", true);
        rolled.set("note-a", true);
        assert!(rolled.contains("note-a") && !rolled.contains("note-b"));
        rolled.set("note-a", false);
        assert!(!rolled.contains("note-a"));
    }

    #[test]
    fn shared_sticky_windows_count_as_sticky_notes_and_nothing_else() {
        assert!(is_sticky("shared-note-3"));
        assert!(is_sticky(&sticky_label(&key(GENERAL_KEY, ID))));
        for other in [
            HUB_LABEL,
            SEARCH_LABEL,
            "shared-note-",
            "shared-note-x",
            "note-",
        ] {
            assert!(!is_sticky(other), "{other}");
        }
        // Their text may go onto the clipboard as a private sticky note's.
        assert!(check_copy("shared-note-3", "Text", false).is_ok());
        assert!(matches!(
            check_copy("shared-note-x", "Text", false),
            Err(AppError::NotAllowed)
        ));
        // A shared sticky note is no private one: none of the private sticky commands take it.
        assert_eq!(sticky_of("shared-note-3"), None);
        assert!(!may_touch("shared-note-3", &key(GENERAL_KEY, ID)));
    }
}
