//! The text in the images of private notes (ADR 0051): the background worker that reads it, one
//! image at a time, and the commands behind "Copy text" and "Put text into the note". The cache
//! and its rules are the core's (`image_text`). Images come only through the core's checked read;
//! nothing of an image or its text is logged, and nothing leaves this computer.

use std::path::Path;
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::sync::Arc;
use std::time::Duration;

use hangar_note_core::image_text::{self, ImageTextStore};
use hangar_note_core::images::ImageName;
use hangar_note_core::notes::{NoteFolder, NotesStore};
use hangar_note_core::ocr_child::Failure;
use hangar_note_core::service::NotesService;
use serde::Serialize;
use tauri::{AppHandle, Manager as _, Runtime, State, WebviewWindow};

use crate::ocr::{self, OcrError};
use crate::windows::{self, AppError};

/// The start of the app stays free of it.
const FIRST_AFTER: Duration = Duration::from_secs(20);
/// Looked for again without any sign, for images another program added.
const AGAIN_AFTER: Duration = Duration::from_secs(10 * 60);
/// Between two images, so the computer stays free.
const BETWEEN: Duration = Duration::from_millis(500);

pub struct ImageTexts {
    store: Arc<ImageTextStore>,
    /// One waiting wake is enough.
    wake: SyncSender<()>,
}

/// Lets every search look into the images' text and starts reading it in the background.
pub fn start<R: Runtime>(app: &AppHandle<R>, data_dir: &Path, service: Arc<NotesService>) {
    let store = Arc::new(ImageTextStore::open(data_dir));
    service.store().search_images(Arc::clone(&store));
    let (wake, woken) = sync_channel(1);
    app.manage(ImageTexts {
        store: Arc::clone(&store),
        wake,
    });
    let started = std::thread::Builder::new()
        .name("image-text".into())
        .spawn(move || work(service.store(), &store, &woken));
    if let Err(error) = started {
        eprintln!("hangar-note: images are not searched: {error}");
    }
}

/// Images may have come or gone.
pub fn images_changed<R: Runtime>(app: &AppHandle<R>) {
    if let Some(texts) = app.try_state::<ImageTexts>() {
        // Full: a wake waits already.
        let _ = texts.wake.try_send(());
    }
}

fn work(notes: &NotesStore, store: &ImageTextStore, woken: &Receiver<()>) {
    let mut full = false;
    let mut wait = FIRST_AFTER;
    loop {
        match woken.recv_timeout(wait) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        wait = AGAIN_AFTER;
        // Without a language nothing is read; one installed meanwhile is found next time.
        let engine = ocr::engine_tag().ok();
        let round = image_text::pass(
            notes,
            store,
            engine.as_deref(),
            &mut full,
            |bytes| ocr::recognize(bytes.to_vec()).map_err(Into::into),
            || std::thread::sleep(BETWEEN),
        );
        if let Err(error) = round {
            eprintln!("hangar-note: text of images not kept: {error}");
        }
    }
}

/// Whether text can be recognized here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Available,
    NoLanguage,
    Unsupported,
}

/// What a window gets for one image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum Answer {
    Text { text: String },
    None,
    NoLanguage,
    Failed,
}

fn answer(text: Result<String, Failure>) -> Answer {
    match text {
        Ok(text) if text.is_empty() => Answer::None,
        Ok(text) => Answer::Text { text },
        Err(Failure::NoLanguage) => Answer::NoLanguage,
        Err(Failure::NotStarted | Failure::TimedOut | Failure::Image) => Answer::Failed,
    }
}

#[tauri::command]
pub async fn image_text_status() -> Result<Status, AppError> {
    tauri::async_runtime::spawn_blocking(|| match ocr::engine_tag() {
        Ok(_) => Status::Available,
        Err(OcrError::Unsupported) => Status::Unsupported,
        Err(OcrError::NoLanguage | OcrError::Failed) => Status::NoLanguage,
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))
}

/// The text of the image a note of `folder` links as `path`: kept, or read now.
#[tauri::command]
pub async fn read_note_image_text(
    window: WebviewWindow,
    service: State<'_, Arc<NotesService>>,
    texts: State<'_, ImageTexts>,
    folder: NoteFolder,
    path: String,
) -> Result<Answer, AppError> {
    if window.label() != windows::HUB_LABEL {
        return Err(AppError::NotAllowed);
    }
    read(&service, &texts, folder, path).await
}

/// [`read_note_image_text`] for a sticky note; the scope is the one of its window.
#[tauri::command]
pub async fn read_sticky_image_text(
    window: WebviewWindow,
    service: State<'_, Arc<NotesService>>,
    texts: State<'_, ImageTexts>,
    path: String,
) -> Result<Answer, AppError> {
    let key = windows::sticky_of(window.label()).ok_or(AppError::NotAllowed)?;
    let folder = windows::folder_of(&service, &key)?;
    read(&service, &texts, folder, path).await
}

/// Off the main thread; the reader's own lock lets one image be read at a time, so this holds no
/// [`crate::image_gate::ImageGate`] while it waits for one.
async fn read(
    service: &Arc<NotesService>,
    texts: &ImageTexts,
    folder: NoteFolder,
    path: String,
) -> Result<Answer, AppError> {
    let service = Arc::clone(service);
    let store = Arc::clone(&texts.store);
    tauri::async_runtime::spawn_blocking(move || {
        let name = ImageName::parse(&path).ok_or(AppError::NotAllowed)?;
        let text = image_text::text_of(service.store(), &store, &folder, &name, |bytes| {
            ocr::recognize(bytes.to_vec())
        })?;
        Ok(answer(text))
    })
    .await
    .map_err(|error| AppError::Task(error.to_string()))?
}
