//! "Import notes" of the notes area (ADR 0029): notes from a folder of Markdown files, and, as the
//! same dialog's second source, from Windows Sticky Notes (ADR 0031). The rules live in the core
//! (`hangar_note_core::import`); this module holds the window's side of it.
//!
//! - **The source never comes from the window.** For a folder (and for a Sticky Notes database the
//!   person chooses) the backend opens its own dialog; for Sticky Notes' usual place it uses the
//!   path it knows itself ([`sticky::default_database`]). Either way the window gets a token.
//! - **The folder comes from the backend's own dialog.** `import_preview` opens the system's
//!   folder dialog, keeps the chosen folder here and hands the window only a token for it; the
//!   window never names a path. `import_run` takes that token, so a run imports exactly the folder
//!   the person picked for the preview it saw, and the core checks the folder again (local, plain,
//!   apart from the notes) and reads it anew before anything is made.
//! - **The target** is General or a project the app knows (`shared::project_folder`), never a
//!   path only the window gave.
//! - **One import at a time** ([`Phase`]): while the folder is read or notes are made, a second
//!   preview or run is refused with `busy`. A prepared import lasts until the dialog closes
//!   (`import_cancel` with its token) or [`SESSION_TTL`] passes, whichever comes first.
//! - **Stopping:** `import_cancel` without a token stops the reading of the preview under way (the
//!   window has no token yet then); with a token it stops that run before its next batch, or drops
//!   that prepared import.
//! - **Off the async workers.** Dialog, preview and run go to blocking threads; progress reaches
//!   the notes area as `import-progress`, at most every `PROGRESS_EVERY`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter as _, State, WebviewWindow};

use crate::windows::{notify_hub, AppError, HUB_LABEL};
use hangar_note_core::fsio::lock;
use hangar_note_core::i18n::{Key, Language, Translator};
use hangar_note_core::import::{
    self, sticky, ImportError, Outcome, Preview, Progress, ProgressGate, PROGRESS_EVERY,
};
use hangar_note_core::notes::{NoteFolder, NotesError};
use hangar_note_core::requests::Requests;
use hangar_note_core::service::NotesService;

/// To the notes area, with `{ done, total }`: how far a run is.
pub const IMPORT_PROGRESS_EVENT: &str = "import-progress";
/// What the window gets when an import is already running.
pub const BUSY_CODE: &str = "busy";
/// What the window gets for a token that names no prepared import (an old preview).
pub const UNKNOWN_IMPORT_CODE: &str = "unknown-import";
/// A prepared import nobody ran is dropped after this long (security review L3): its token then
/// names nothing, and the folder is no longer kept.
pub const SESSION_TTL: Duration = Duration::from_secs(10 * 60);

/// What an import reads: a folder of Markdown files, or a Sticky Notes database file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Folder,
    Sticky,
}

/// Where `import_preview` takes the import from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewSource {
    /// The backend's folder dialog, Markdown files.
    #[default]
    Folder,
    /// Sticky Notes' own place (`sticky::default_database`).
    Sticky,
    /// The backend's file dialog for a `plum.sqlite` the person names.
    StickyFile,
}

/// Where the notes area's one import is.
#[derive(Debug)]
enum Phase {
    /// The folder dialog is open or the chosen folder is read; no token exists yet.
    Previewing { cancel: Arc<AtomicBool> },
    /// The preview was shown: the chosen folder waits for "Import".
    Ready {
        token: String,
        root: PathBuf,
        kind: Kind,
        target: NoteFolder,
        since: Instant,
    },
    /// Notes are made.
    Running {
        token: String,
        cancel: Arc<AtomicBool>,
    },
}

/// The prepared import a run takes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Prepared {
    /// The folder, or for [`Kind::Sticky`] the database file.
    root: PathBuf,
    kind: Kind,
    target: NoteFolder,
}

/// The notes area's import, as an explicit [`Phase`]; every step checks the one before it. Pure
/// apart from the clock it is given, so the tests drive it directly.
#[derive(Debug, Default)]
struct Sessions {
    phase: Option<Phase>,
}

impl Sessions {
    fn busy(&self) -> bool {
        matches!(
            self.phase,
            Some(Phase::Previewing { .. } | Phase::Running { .. })
        )
    }

    /// A new preview starts; an older prepared import goes. `None` while one is busy.
    fn begin_preview(&mut self) -> Option<Arc<AtomicBool>> {
        if self.busy() {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.phase = Some(Phase::Previewing {
            cancel: Arc::clone(&cancel),
        });
        Some(cancel)
    }

    /// The preview ended: with the chosen folder it waits for "Import" under `token`; without one
    /// (dialog cancelled, reading stopped, an error) nothing is kept.
    fn end_preview(&mut self, prepared: Option<(String, Prepared)>, now: Instant) {
        self.phase = prepared.map(|(token, prepared)| Phase::Ready {
            token,
            root: prepared.root,
            kind: prepared.kind,
            target: prepared.target,
            since: now,
        });
    }

    /// "Import" for `token`: the prepared folder, the phase now running. An unknown or expired
    /// token is `Unknown`, and an expired import goes.
    fn start(
        &mut self,
        token: &str,
        now: Instant,
    ) -> Result<(Prepared, Arc<AtomicBool>), ImportCommandError> {
        match &self.phase {
            Some(Phase::Previewing { .. } | Phase::Running { .. }) => {
                return Err(ImportCommandError::Busy)
            }
            Some(Phase::Ready { since, .. })
                if now.saturating_duration_since(*since) > SESSION_TTL =>
            {
                self.phase = None;
                return Err(ImportCommandError::Unknown);
            }
            Some(Phase::Ready { token: kept, .. }) if kept == token => {}
            _ => return Err(ImportCommandError::Unknown),
        }
        let Some(Phase::Ready {
            token,
            root,
            kind,
            target,
            ..
        }) = self.phase.take()
        else {
            return Err(ImportCommandError::Unknown);
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.phase = Some(Phase::Running {
            token,
            cancel: Arc::clone(&cancel),
        });
        Ok((Prepared { root, kind, target }, cancel))
    }

    /// The run ended, whatever came of it: a new import starts with a new choice.
    fn finish(&mut self) {
        self.phase = None;
    }

    /// `import_cancel`: without a token the reading of the preview under way stops; with one its
    /// run stops before the next batch, or its prepared import goes. Anything else is left alone.
    fn cancel(&mut self, token: Option<&str>) {
        match (&self.phase, token) {
            (Some(Phase::Previewing { cancel }), None) => cancel.store(true, Ordering::Relaxed),
            (
                Some(Phase::Running {
                    token: kept,
                    cancel,
                }),
                Some(token),
            ) if kept == token => {
                cancel.store(true, Ordering::Relaxed);
            }
            (Some(Phase::Ready { token: kept, .. }), Some(token)) if kept == token => {
                self.phase = None;
            }
            _ => {}
        }
    }
}

/// The one import the notes area prepared or runs.
#[derive(Debug, Default)]
pub struct Imports(Mutex<Sessions>);

/// What `import_preview` answers once a folder was chosen.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewView {
    /// Names the chosen folder for `import_run` and `import_cancel`.
    pub token: String,
    /// The chosen folder's last part, to name it in the preview, without invisible or
    /// bidirectional control characters (`import::shown_folder_name`).
    pub folder_name: String,
    #[serde(flatten)]
    pub preview: Preview,
}

/// The import's own errors, each with its fixed code for the window.
#[derive(Debug, thiserror::Error)]
pub enum ImportCommandError {
    #[error("An import is running")]
    Busy,
    #[error("No such import")]
    Unknown,
}

impl ImportCommandError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Busy => BUSY_CODE,
            Self::Unknown => UNKNOWN_IMPORT_CODE,
        }
    }
}

fn hub_only(window: &WebviewWindow) -> Result<(), AppError> {
    if window.label() == HUB_LABEL {
        Ok(())
    } else {
        Err(AppError::NotAllowed)
    }
}

/// General, or a project folder the app knows.
fn target_folder(
    service: &NotesService,
    requests: &Requests,
    folder: &NoteFolder,
) -> Result<NoteFolder, AppError> {
    if folder.path.is_none() {
        return Ok(NoteFolder::general());
    }
    crate::shared::project_folder(service, requests, folder)
}

/// "Import notes": the system's folder dialog over the notes area, then what importing the chosen
/// folder into `folder` (General or a project) would do. `null` when the dialog was cancelled or
/// the reading was stopped (`import_cancel` without a token). Reads the folder, writes nothing.
///
/// With `source` Sticky Notes (ADR 0031) there is no folder dialog: the usual place of Sticky
/// Notes' database is read, or for `stickyFile` the system's file dialog names the file. A copy
/// of the database is read, never the original.
#[tauri::command]
pub async fn import_preview(
    app: AppHandle,
    window: WebviewWindow,
    service: State<'_, Arc<NotesService>>,
    requests: State<'_, Requests>,
    imports: State<'_, Imports>,
    folder: NoteFolder,
    source: Option<PreviewSource>,
) -> Result<Option<PreviewView>, AppError> {
    hub_only(&window)?;
    if !service.store().writable() {
        return Err(NotesError::ReadOnly.into());
    }
    let target = target_folder(&service, &requests, &folder)?;
    let cancel = lock(&imports.0)
        .begin_preview()
        .ok_or(ImportCommandError::Busy)?;
    let service = Arc::clone(service.inner());
    let result = match source.unwrap_or_default() {
        PreviewSource::Folder => read_preview(app, window, service, target, cancel).await,
        source => read_sticky_preview(app, window, service, target, source, cancel).await,
    };
    let mut sessions = lock(&imports.0);
    match result {
        Ok(Some((view, prepared))) => {
            sessions.end_preview(Some((view.token.clone(), prepared)), Instant::now());
            Ok(Some(view))
        }
        Ok(None) => {
            sessions.end_preview(None, Instant::now());
            Ok(None)
        }
        Err(error) => {
            sessions.end_preview(None, Instant::now());
            Err(error)
        }
    }
}

/// The dialog and the reading of `import_preview`, each on a blocking thread.
async fn read_preview(
    app: AppHandle,
    window: WebviewWindow,
    service: Arc<NotesService>,
    target: NoteFolder,
    cancel: Arc<AtomicBool>,
) -> Result<Option<(PreviewView, Prepared)>, AppError> {
    use tauri_plugin_dialog::DialogExt as _;
    let language = crate::tray::settings_language(&app).unwrap_or(Language::En);
    let title = Translator::new(language).t(Key::ImportPick);
    let chosen = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_parent(&window)
            .set_title(title)
            .blocking_pick_folder()
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?;
    let Some(chosen) = chosen else {
        return Ok(None);
    };
    let root = chosen
        .into_path()
        .map_err(|_| hangar_note_core::export::ExportError::NotAPath)?;
    let (scanned_root, scanned_target) = (root.clone(), target.clone());
    let read = tauri::async_runtime::spawn_blocking(move || {
        import::preview(&service, &scanned_target, &scanned_root, &cancel)
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?;
    let preview = match read {
        Ok(preview) => preview,
        Err(ImportError::Cancelled) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let view = PreviewView {
        token: import::new_token(),
        folder_name: import::shown_folder_name(&root),
        preview,
    };
    Ok(Some((
        view,
        Prepared {
            root,
            kind: Kind::Folder,
            target,
        },
    )))
}

/// Where the copies of Sticky Notes' database are made: below the app's own data folder, never
/// beside the notes or the original.
fn scratch_parent() -> Result<PathBuf, ImportError> {
    hangar_note_core::data_dir()
        .map(|dir| sticky::scratch_parent(&dir))
        .ok_or(ImportError::StickyUnreadable)
}

/// The Sticky Notes variant of [`read_preview`] (ADR 0031): the database at its usual place, or
/// the file the person chooses in the system's file dialog, then its copy read on a blocking
/// thread.
async fn read_sticky_preview(
    app: AppHandle,
    window: WebviewWindow,
    service: Arc<NotesService>,
    target: NoteFolder,
    source: PreviewSource,
    cancel: Arc<AtomicBool>,
) -> Result<Option<(PreviewView, Prepared)>, AppError> {
    use tauri_plugin_dialog::DialogExt as _;
    let db = if source == PreviewSource::StickyFile {
        let language = crate::tray::settings_language(&app).unwrap_or(Language::En);
        let title = Translator::new(language).t(Key::ImportPickSticky);
        let chosen = tauri::async_runtime::spawn_blocking(move || {
            app.dialog()
                .file()
                .set_parent(&window)
                .set_title(title)
                .add_filter("SQLite", &["sqlite", "sqlite3", "db"])
                .blocking_pick_file()
        })
        .await
        .map_err(|error| AppError::Task(error.to_string()))?;
        let Some(chosen) = chosen else {
            return Ok(None);
        };
        chosen
            .into_path()
            .map_err(|_| hangar_note_core::export::ExportError::NotAPath)?
    } else {
        sticky::default_database().ok_or(ImportError::StickyNotFound)?
    };
    let scratch = scratch_parent()?;
    let (scanned_db, scanned_target) = (db.clone(), target.clone());
    let read = tauri::async_runtime::spawn_blocking(move || {
        sticky::preview(&service, &scanned_target, &scanned_db, &scratch, &cancel)
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?;
    let preview = match read {
        Ok(preview) => preview,
        Err(ImportError::Cancelled) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let view = PreviewView {
        token: import::new_token(),
        folder_name: import::shown_folder_name(&db),
        preview,
    };
    Ok(Some((
        view,
        Prepared {
            root: db,
            kind: Kind::Sticky,
            target,
        },
    )))
}

/// Imports the folder of the preview `token` names: read again, checked again, the notes made a
/// batch at a time. Answers what was made and left out; the notes area hears of the progress.
#[tauri::command]
pub async fn import_run(
    app: AppHandle,
    window: WebviewWindow,
    service: State<'_, Arc<NotesService>>,
    imports: State<'_, Imports>,
    token: String,
) -> Result<Outcome, AppError> {
    hub_only(&window)?;
    let (prepared, cancel) = lock(&imports.0).start(&token, Instant::now())?;
    let worker = Arc::clone(service.inner());
    let emitter = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut gate = ProgressGate::new(PROGRESS_EVERY);
        let mut report = |step: Progress| {
            if gate.admit(Instant::now(), step) {
                let _ = emitter.emit_to(HUB_LABEL, IMPORT_PROGRESS_EVENT, step);
            }
        };
        match prepared.kind {
            Kind::Folder => import::run(
                &worker,
                &prepared.target,
                &prepared.root,
                &cancel,
                &mut report,
            ),
            Kind::Sticky => scratch_parent().and_then(|scratch| {
                sticky::run(
                    &worker,
                    &prepared.target,
                    &prepared.root,
                    &scratch,
                    &cancel,
                    &mut report,
                )
            }),
        }
    })
    .await;
    lock(&imports.0).finish();
    notify_hub(&app);
    Ok(result.map_err(|error| AppError::Task(error.to_string()))??)
}

/// Without `token`: stops the reading of the preview under way. With it: stops that run before
/// its next batch (what it made stays), or drops that prepared import when the dialog closes.
/// Nothing for any other token.
#[tauri::command]
pub async fn import_cancel(
    window: WebviewWindow,
    imports: State<'_, Imports>,
    token: Option<String>,
) -> Result<(), AppError> {
    hub_only(&window)?;
    lock(&imports.0).cancel(token.as_deref());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prepared() -> Prepared {
        Prepared {
            root: PathBuf::from("vault"),
            kind: Kind::Folder,
            target: NoteFolder::general(),
        }
    }

    fn ready(sessions: &mut Sessions, token: &str, now: Instant) {
        assert!(sessions.begin_preview().is_some());
        sessions.end_preview(Some((token.to_owned(), prepared())), now);
    }

    #[test]
    fn a_run_takes_the_folder_of_its_own_preview_only() {
        let now = Instant::now();
        let mut sessions = Sessions::default();
        ready(&mut sessions, "t1", now);
        assert!(matches!(
            sessions.start("other", now),
            Err(ImportCommandError::Unknown)
        ));
        let (found, _) = sessions.start("t1", now).unwrap();
        assert_eq!(found, prepared());
        // Running: a second run and a new preview are busy.
        assert!(matches!(
            sessions.start("t1", now),
            Err(ImportCommandError::Busy)
        ));
        assert!(sessions.begin_preview().is_none());
        sessions.finish();
        assert!(matches!(
            sessions.start("t1", now),
            Err(ImportCommandError::Unknown)
        ));
    }

    #[test]
    fn a_prepared_import_expires() {
        let now = Instant::now();
        let mut sessions = Sessions::default();
        ready(&mut sessions, "t1", now);
        let later = now + SESSION_TTL + Duration::from_secs(1);
        assert!(matches!(
            sessions.start("t1", later),
            Err(ImportCommandError::Unknown)
        ));
        assert!(sessions.phase.is_none());
    }

    #[test]
    fn closing_the_dialog_drops_the_prepared_import() {
        let now = Instant::now();
        let mut sessions = Sessions::default();
        ready(&mut sessions, "t1", now);
        sessions.cancel(Some("other"));
        assert!(sessions.phase.is_some());
        // Without a token only a reading is stopped, never a prepared import.
        sessions.cancel(None);
        assert!(sessions.phase.is_some());
        sessions.cancel(Some("t1"));
        assert!(sessions.phase.is_none());
    }

    #[test]
    fn cancel_without_a_token_stops_the_reading_under_way() {
        let mut sessions = Sessions::default();
        let flag = sessions.begin_preview().unwrap();
        assert!(sessions.begin_preview().is_none());
        sessions.cancel(Some("t1"));
        assert!(!flag.load(Ordering::Relaxed));
        sessions.cancel(None);
        assert!(flag.load(Ordering::Relaxed));
        sessions.end_preview(None, Instant::now());
        assert!(sessions.phase.is_none());
    }

    #[test]
    fn cancel_with_its_token_stops_a_run_only_its_own() {
        let now = Instant::now();
        let mut sessions = Sessions::default();
        ready(&mut sessions, "t1", now);
        let (_, flag) = sessions.start("t1", now).unwrap();
        sessions.cancel(None);
        sessions.cancel(Some("other"));
        assert!(!flag.load(Ordering::Relaxed));
        sessions.cancel(Some("t1"));
        assert!(flag.load(Ordering::Relaxed));
    }
}
