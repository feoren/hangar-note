//! Local dictation (ADR 0049): hold a key or press the microphone button, speak, the text lands in
//! the note. Recognition runs on this machine; the only network use is the model download the
//! person agreed to. Taken from Hangar's `dictation` and adapted to several windows: every
//! recording belongs to the window that started it, and only that window can end it or read its
//! text. Audio stays in memory, is capped at 60 s, wiped after use and never logged or stored; the
//! text waits in memory until its window takes it, once.
//!
//! The microphone and whisper.cpp come in as traits ([`audio::AudioSource`],
//! [`speech::Transcriber`]), so this crate builds without them.

pub mod audio;
pub mod model;
pub mod prefs;
pub mod speech;

use std::collections::{HashMap, VecDeque};
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Serialize, Serializer};

use crate::fsio::lock;
use audio::{AudioSource, Capture, CaptureError, Recording};
use model::{ModelError, ModelId, ModelSpec, ModelWriter, VerifiedModels};
use speech::{clean_transcript, Language, Transcriber};

/// Outcomes a window has not taken yet, at most. A window that never asks keeps only the newest;
/// each one is a single recording of at most a minute.
pub const MAX_WAITING: usize = 8;

/// A recording ends here at the latest, with or without its window's stop, and is recognized: the
/// microphone takes nothing past [`audio::MAX_SECONDS`].
pub const RECORDING_DEADLINE: Duration = Duration::from_secs(audio::MAX_SECONDS as u64);

/// How long closing the microphone and recognizing may take together. Past it the recognizer is
/// told to abort, the recording counts as failed and the next one can start.
pub const TRANSCRIBE_LIMIT: Duration = Duration::from_secs(60);
/// How long a text its window has not taken keeps that window busy. A view takes it at once; one
/// that hangs must not keep its note from being deleted for good.
const UNTAKEN_LIMIT: Duration = Duration::from_secs(5);

/// Whether this processor can run the recognizer. whisper.cpp is built for AVX2
/// (`.cargo/config.toml`); on an older x86-64 processor its first instruction would end the app.
pub fn cpu_supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("fma")
            && is_x86_feature_detected!("f16c")
            && is_x86_feature_detected!("bmi2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        true
    }
}

/// What the service is doing.
#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Idle,
    Downloading { model: ModelId, progress: f32 },
    Recording { owner: String, id: u64 },
    Transcribing { owner: String, id: u64 },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Install(ModelId),
    Progress(f32),
    InstallEnded,
    Record {
        owner: String,
        id: u64,
    },
    Stop,
    /// The recording or its transcription ended, with or without a text.
    Done,
}

/// The transitions of [`Phase`]; `None` when `event` is not allowed in `phase`.
pub fn next(phase: &Phase, event: Event) -> Option<Phase> {
    use Phase as P;
    match (phase, event) {
        (P::Idle, Event::Install(model)) => Some(P::Downloading {
            model,
            progress: 0.0,
        }),
        (P::Downloading { model, .. }, Event::Progress(progress)) => Some(P::Downloading {
            model: *model,
            progress: progress.clamp(0.0, 1.0),
        }),
        (P::Downloading { .. }, Event::InstallEnded) => Some(P::Idle),
        (P::Idle, Event::Record { owner, id }) => Some(P::Recording { owner, id }),
        (P::Recording { owner, id }, Event::Stop) => Some(P::Transcribing {
            owner: owner.clone(),
            id: *id,
        }),
        (P::Recording { .. } | P::Transcribing { .. }, Event::Done) => Some(P::Idle),
        _ => None,
    }
}

/// Why a recording that had started brought no text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Failure {
    /// The microphone delivered no sound at all.
    PermissionDenied,
    /// The model was not the expected file, or recognition failed.
    Recognition,
}

/// How one recording ended. Every recording that was not cancelled has exactly one.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Outcome {
    Text {
        id: u64,
        text: String,
    },
    /// Silence or a tap: nothing to write.
    Nothing {
        id: u64,
    },
    Failed {
        id: u64,
        reason: Failure,
    },
}

/// The state the settings show (`src/dictation.ts` mirrors it).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DictationState {
    NotInstalled,
    Downloading {
        model: ModelId,
        progress: f32,
    },
    Ready,
    /// A window records or transcribes right now.
    Busy,
    /// The processor lacks what the recognizer needs ([`cpu_supported`]): nothing is offered.
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelView {
    pub id: ModelId,
    pub bytes: u64,
    pub installed: bool,
    /// The file is Hangar's: used from there, never removed by this app.
    pub shared: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationStatus {
    /// For the chosen model.
    pub state: DictationState,
    pub models: Vec<ModelView>,
    /// Host the models come from, for the consent question.
    pub source: &'static str,
    /// The system has an input device. Without one the settings say so instead of offering a
    /// download.
    pub microphone: bool,
}

/// What the service tells the app, which passes it on to the windows. No text travels with it.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    /// Download state or models changed: the settings read the status again.
    Status,
    /// An outcome waits for this window.
    Outcome(String),
    /// The recording with this id of this window has ended and is being recognized, whoever
    /// ended it.
    Stopped(String, u64),
    Level(String, f32),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DictationError {
    #[error("This window may not do this")]
    WrongWindow,
    #[error("Dictation is turned off")]
    Disabled,
    #[error("Dictation is busy")]
    Busy,
    #[error("This processor cannot run the speech recognition")]
    Unsupported,
    #[error("The speech model is not installed")]
    NotInstalled,
    #[error("No microphone found")]
    NoMicrophone,
    #[error("Access to the microphone was denied")]
    PermissionDenied,
    #[error("The microphone could not be opened")]
    Microphone,
    #[error("The speech model could not be downloaded")]
    Download,
    #[error("The speech model or the choice could not be stored")]
    Storage,
}

impl DictationError {
    /// Stable name for the window, which shows its own translated text.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::WrongWindow => "wrongWindow",
            Self::Disabled => "disabled",
            Self::Busy => "busy",
            Self::Unsupported => "unsupported",
            Self::NotInstalled => "notInstalled",
            Self::NoMicrophone => "noMicrophone",
            Self::PermissionDenied => "permissionDenied",
            Self::Microphone => "microphone",
            Self::Download => "download",
            Self::Storage => "storage",
        }
    }
}

impl Serialize for DictationError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.kind())
    }
}

impl From<ModelError> for DictationError {
    fn from(error: ModelError) -> Self {
        match error {
            ModelError::Io(_) => Self::Storage,
            ModelError::Network | ModelError::Http(_) | ModelError::Mismatch => Self::Download,
        }
    }
}

type Notify = Arc<dyn Fn(Notice) + Send + Sync>;

struct Active {
    owner: String,
    id: u64,
    model: ModelId,
    language: Language,
    capture: Option<Box<dyn Capture>>,
    /// Stop arrived while the microphone was still opening.
    stop_requested: bool,
}

struct Core {
    phase: Phase,
    active: Option<Active>,
    /// Last download progress reported, in whole percent.
    reported_percent: u32,
    /// Counts the recordings, for their ids.
    recordings: u64,
    /// Tells the recognizer of the running transcription to give up.
    abort: Arc<AtomicBool>,
    /// The person cancelled the running download.
    cancel_download: bool,
    /// Outcomes waiting per window, oldest first.
    outbox: HashMap<String, VecDeque<(Instant, Outcome)>>,
}

struct Shared {
    models_dir: PathBuf,
    /// Hangar's models folder, only read. `None`: never looked at (a development run).
    hangar_dir: Option<PathBuf>,
    source: Arc<dyn AudioSource>,
    transcriber: Arc<dyn Transcriber>,
    notify: Notify,
    core: Mutex<Core>,
    verified: VerifiedModels,
    limits: Limits,
}

/// The time limits and what the processor can do; other values in tests.
#[derive(Debug, Clone, Copy)]
struct Limits {
    recording: Duration,
    transcribe: Duration,
    untaken: Duration,
    supported: bool,
}

/// Owns the dictation state. Cheap to clone; all clones share it.
#[derive(Clone)]
pub struct DictationService {
    shared: Arc<Shared>,
}

/// Where the model to load is, and whether it is Hangar's.
struct Found {
    file: PathBuf,
    shared: bool,
}

impl DictationService {
    pub fn new(
        models_dir: PathBuf,
        hangar_dir: Option<PathBuf>,
        source: Arc<dyn AudioSource>,
        transcriber: Arc<dyn Transcriber>,
        notify: Notify,
    ) -> Self {
        let limits = Limits {
            recording: RECORDING_DEADLINE,
            transcribe: TRANSCRIBE_LIMIT,
            untaken: UNTAKEN_LIMIT,
            supported: cpu_supported(),
        };
        Self::with_limits(models_dir, hangar_dir, source, transcriber, notify, limits)
    }

    fn with_limits(
        models_dir: PathBuf,
        hangar_dir: Option<PathBuf>,
        source: Arc<dyn AudioSource>,
        transcriber: Arc<dyn Transcriber>,
        notify: Notify,
        limits: Limits,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                models_dir,
                hangar_dir,
                source,
                transcriber,
                notify,
                core: Mutex::new(Core {
                    phase: Phase::Idle,
                    active: None,
                    reported_percent: 0,
                    recordings: 0,
                    abort: Arc::default(),
                    cancel_download: false,
                    outbox: HashMap::new(),
                }),
                verified: VerifiedModels::default(),
                limits,
            }),
        }
    }

    pub fn models_dir(&self) -> &std::path::Path {
        &self.shared.models_dir
    }

    fn notify(&self, notice: Notice) {
        (self.shared.notify)(notice);
    }

    /// Applies `event`; `false` (and no change) when it is not allowed right now.
    fn apply(&self, core: &mut Core, event: Event) -> bool {
        match next(&core.phase, event) {
            Some(phase) => {
                core.phase = phase;
                true
            }
            None => false,
        }
    }

    /// The model to use: the own file, else Hangar's. Presence and size only; the hash is checked
    /// before a load ([`VerifiedModels`]).
    fn find(&self, spec: &ModelSpec) -> Option<Found> {
        if model::installed(&self.shared.models_dir, spec) {
            return Some(Found {
                file: model::path(&self.shared.models_dir, spec),
                shared: false,
            });
        }
        let file = model::shared_file(self.shared.hangar_dir.as_deref()?, spec)?;
        Some(Found { file, shared: true })
    }

    /// [`Self::find`], and Hangar's file only once its hash matched: what the settings call
    /// installed. Reads up to 190 MB once per run, so call it off the main thread.
    fn find_checked(&self, spec: &ModelSpec) -> Option<Found> {
        let found = self.find(spec)?;
        if found.shared && self.shared.verified.ensure(&found.file, spec).is_err() {
            return None;
        }
        Some(found)
    }

    /// The state for `selected`, the models and whether a microphone is there.
    pub fn status(&self, selected: ModelId) -> DictationStatus {
        let microphone = self.shared.source.has_input();
        let models: Vec<ModelView> = model::MODELS
            .iter()
            .map(|spec| {
                let found = self.find_checked(spec);
                ModelView {
                    id: spec.id,
                    bytes: spec.bytes,
                    installed: found.is_some(),
                    shared: found.is_some_and(|found| found.shared),
                }
            })
            .collect();
        let installed = models
            .iter()
            .any(|view| view.id == selected && view.installed);
        let state = match &lock(&self.shared.core).phase {
            _ if !self.shared.limits.supported => DictationState::Unsupported,
            Phase::Downloading { model, progress } => DictationState::Downloading {
                model: *model,
                progress: *progress,
            },
            Phase::Recording { .. } | Phase::Transcribing { .. } => DictationState::Busy,
            Phase::Idle if installed => DictationState::Ready,
            Phase::Idle => DictationState::NotInstalled,
        };
        DictationStatus {
            state,
            models,
            source: model::SOURCE_HOST,
            microphone,
        }
    }

    /// What waits for `owner`, oldest first, each handed out once.
    pub fn take(&self, owner: &str) -> Vec<Outcome> {
        lock(&self.shared.core)
            .outbox
            .remove(owner)
            .map(|waiting| waiting.into_iter().map(|(_, outcome)| outcome).collect())
            .unwrap_or_default()
    }

    /// Whether `owner` still records, has a recording recognized or was just handed a text it has
    /// not taken: an app that ended now would lose what was said.
    pub fn busy_for(&self, owner: &str) -> bool {
        let core = lock(&self.shared.core);
        let untaken = core.outbox.get(owner).and_then(VecDeque::back);
        untaken.is_some_and(|(since, _)| since.elapsed() < self.shared.limits.untaken)
            || matches!(
                &core.phase,
                Phase::Recording { owner: of, .. } | Phase::Transcribing { owner: of, .. }
                    if of == owner
            )
    }

    /// Whether a text waits for `owner` that it has not taken, however old: ending the window
    /// would drop it ([`Self::cancel`]).
    pub fn holds_text(&self, owner: &str) -> bool {
        lock(&self.shared.core)
            .outbox
            .get(owner)
            .is_some_and(|waiting| {
                waiting
                    .iter()
                    .any(|(_, outcome)| matches!(outcome, Outcome::Text { .. }))
            })
    }

    fn push(core: &mut Core, owner: &str, outcome: Outcome) {
        let waiting = core.outbox.entry(owner.to_owned()).or_default();
        if waiting.len() == MAX_WAITING {
            waiting.pop_front();
        }
        waiting.push_back((Instant::now(), outcome));
    }

    /// Opens the microphone for the window `owner`. Returns the recording's id once it records.
    pub fn start(
        &self,
        owner: &str,
        model: ModelId,
        language: Language,
    ) -> Result<u64, DictationError> {
        if !self.shared.limits.supported {
            return Err(DictationError::Unsupported);
        }
        if self.find(model::spec(model)).is_none() {
            return Err(DictationError::NotInstalled);
        }
        let id = {
            let mut core = lock(&self.shared.core);
            let id = core.recordings + 1;
            let record = Event::Record {
                owner: owner.to_owned(),
                id,
            };
            if !self.apply(&mut core, record) {
                return Err(DictationError::Busy);
            }
            core.recordings = id;
            core.active = Some(Active {
                owner: owner.to_owned(),
                id,
                model,
                language,
                capture: None,
                stop_requested: false,
            });
            id
        };
        self.notify(Notice::Status);
        // Opening a device takes a moment; the lock is free meanwhile so a quick key release
        // (stop) is not blocked behind it.
        let notify = self.shared.notify.clone();
        let to = owner.to_owned();
        let opened = self.shared.source.open(Box::new(move |level| {
            notify(Notice::Level(to.clone(), level));
        }));
        let mut core = lock(&self.shared.core);
        let current = core.active.as_ref().is_some_and(|active| active.id == id);
        match opened {
            Ok(capture) => {
                if !current {
                    // Cancelled while the microphone opened: closed again, nothing kept.
                    drop(core);
                    drop(capture.finish());
                    return Ok(id);
                }
                let mut stop_now = false;
                if let Some(active) = core.active.as_mut() {
                    active.capture = Some(capture);
                    stop_now = active.stop_requested;
                }
                drop(core);
                if stop_now {
                    self.finish_recording(owner, Some(id));
                } else {
                    self.arm_deadline(owner, id);
                }
                Ok(id)
            }
            Err(error) => {
                if current {
                    core.active = None;
                    self.apply(&mut core, Event::Done);
                }
                drop(core);
                self.notify(Notice::Status);
                Err(match error {
                    CaptureError::NoMicrophone => DictationError::NoMicrophone,
                    CaptureError::PermissionDenied => DictationError::PermissionDenied,
                    CaptureError::Failed(_) => DictationError::Microphone,
                })
            }
        }
    }

    /// Stops recording `id` once the deadline passed, should its window never send its stop.
    fn arm_deadline(&self, owner: &str, id: u64) {
        let service = self.clone();
        let owner = owner.to_owned();
        let deadline = self.shared.limits.recording;
        let spawned = std::thread::Builder::new()
            .name("dictation-deadline".to_owned())
            .spawn(move || {
                std::thread::sleep(deadline);
                service.finish_recording(&owner, Some(id));
            });
        if let Err(error) = spawned {
            eprintln!("hangar-note: dictation deadline not set: {error}");
        }
    }

    /// Closes the microphone of `owner`'s recording and transcribes on a worker thread. Does
    /// nothing when that window records nothing, so another window's recording is never ended.
    pub fn stop(&self, owner: &str) {
        self.finish_recording(owner, None);
    }

    fn finish_recording(&self, owner: &str, only: Option<u64>) {
        let mut core = lock(&self.shared.core);
        let Some(active) = core.active.as_mut() else {
            return;
        };
        if active.owner != owner || only.is_some_and(|id| id != active.id) {
            return;
        }
        let Some(capture) = active.capture.take() else {
            active.stop_requested = true;
            return;
        };
        let (id, model, language) = (active.id, active.model, active.language);
        core.active = None;
        if !self.apply(&mut core, Event::Stop) {
            return;
        }
        let abort = Arc::new(AtomicBool::new(false));
        core.abort = abort.clone();
        drop(core);
        self.notify(Notice::Status);
        self.notify(Notice::Stopped(owner.to_owned(), id));
        let service = self.clone();
        let to = owner.to_owned();
        let spawned = std::thread::Builder::new()
            .name("dictation-transcribe".to_owned())
            .spawn(move || {
                // A panic in the device or the recognizer must not leave the service busy.
                let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
                    let recording = capture.finish();
                    service.transcribe(id, model, language, recording, &abort)
                }))
                .unwrap_or(Outcome::Failed {
                    id,
                    reason: Failure::Recognition,
                });
                service.complete(&to, id, outcome);
            });
        if spawned.is_err() {
            let reason = Failure::Recognition;
            self.complete(owner, id, Outcome::Failed { id, reason });
            return;
        }
        self.arm_limit(owner, id);
    }

    /// Ends recording `id` as failed should closing or recognizing hang.
    fn arm_limit(&self, owner: &str, id: u64) {
        let service = self.clone();
        let owner = owner.to_owned();
        let limit = self.shared.limits.transcribe;
        let spawned = std::thread::Builder::new()
            .name("dictation-limit".to_owned())
            .spawn(move || {
                std::thread::sleep(limit);
                let reason = Failure::Recognition;
                service.complete(&owner, id, Outcome::Failed { id, reason });
            });
        if let Err(error) = spawned {
            eprintln!("hangar-note: dictation limit not set: {error}");
        }
    }

    /// The end of recording `id`; only the first one counts, so what comes after a cancel or the
    /// time limit is dropped.
    fn complete(&self, owner: &str, id: u64, outcome: Outcome) {
        {
            let mut core = lock(&self.shared.core);
            if !matches!(core.phase, Phase::Transcribing { id: of, .. } if of == id) {
                return;
            }
            // Past the limit the recognizer may still run; after its own answer this is moot.
            core.abort.store(true, Ordering::Relaxed);
            Self::push(&mut core, owner, outcome);
            self.apply(&mut core, Event::Done);
        }
        self.notify(Notice::Outcome(owner.to_owned()));
        self.notify(Notice::Status);
    }

    /// Drops whatever `owner` records or has in transcription and everything waiting for it: the
    /// person cancelled, the key became part of a shortcut, or the window closed or loaded anew.
    pub fn cancel(&self, owner: &str) {
        lock(&self.shared.core).outbox.remove(owner);
        self.end(Some(owner));
    }

    /// Ends the running recording, whoever's it is: dictation was turned off. Texts already
    /// recognized stay for their windows.
    pub fn cancel_running(&self) {
        self.end(None);
    }

    fn end(&self, only: Option<&str>) {
        let capture = {
            let mut core = lock(&self.shared.core);
            let capture = match &core.phase {
                Phase::Recording { owner, .. } if only.is_none_or(|only| only == owner) => {
                    core.active.take().and_then(|active| active.capture)
                }
                Phase::Transcribing { owner, .. } if only.is_none_or(|only| only == owner) => {
                    core.abort.store(true, Ordering::Relaxed);
                    None
                }
                _ => return,
            };
            self.apply(&mut core, Event::Done);
            capture
        };
        if let Some(capture) = capture {
            drop(capture.finish());
        }
        self.notify(Notice::Status);
    }

    fn transcribe(
        &self,
        id: u64,
        model: ModelId,
        language: Language,
        recording: Recording,
        abort: &Arc<AtomicBool>,
    ) -> Outcome {
        let failed = |reason| Outcome::Failed { id, reason };
        if audio::looks_blocked(&recording) {
            return failed(Failure::PermissionDenied);
        }
        let samples = audio::to_whisper(&recording);
        drop(recording);
        if !audio::has_speech(&samples) {
            return Outcome::Nothing { id };
        }
        let spec = model::spec(model);
        let Some(found) = self.find(spec) else {
            return failed(Failure::Recognition);
        };
        // The bytes that are checked are the bytes that are loaded.
        let bytes = match self.shared.verified.load(&found.file, spec) {
            Ok(bytes) => bytes,
            Err(error) => {
                // Not the pinned file any more: the own copy is removed, so the settings offer
                // the download again. Hangar's file is left as it is.
                if error == ModelError::Mismatch && !found.shared {
                    let _ = model::remove(&self.shared.models_dir, spec);
                }
                eprintln!("hangar-note: dictation model: {error}");
                return failed(Failure::Recognition);
            }
        };
        let result = self
            .shared
            .transcriber
            .transcribe(&bytes, &samples, language, abort);
        drop(samples);
        match result {
            Ok(raw) => {
                let text = clean_transcript(&raw);
                if text.is_empty() {
                    Outcome::Nothing { id }
                } else {
                    Outcome::Text { id, text }
                }
            }
            Err(error) => {
                eprintln!("hangar-note: dictation: {error}");
                failed(Failure::Recognition)
            }
        }
    }

    /// Marks the download of `model` as started and hands out its writer; `Busy` while something
    /// else runs. Consent happens in the window before it asks for this.
    pub fn begin_install(&self, model: ModelId) -> Result<ModelWriter, DictationError> {
        if !self.shared.limits.supported {
            return Err(DictationError::Unsupported);
        }
        {
            let mut core = lock(&self.shared.core);
            if !self.apply(&mut core, Event::Install(model)) {
                return Err(DictationError::Busy);
            }
            // Only now: a refused request leaves the running download's cancel as it is.
            core.reported_percent = 0;
            core.cancel_download = false;
        }
        self.notify(Notice::Status);
        ModelWriter::create(&self.shared.models_dir, model::spec(model)).map_err(|error| {
            let answer = DictationError::Storage;
            self.end_install(model, &Err(error));
            answer
        })
    }

    /// The person gave up on the running download; it stops at its next piece.
    pub fn cancel_install(&self) {
        lock(&self.shared.core).cancel_download = true;
    }

    pub fn install_cancelled(&self) -> bool {
        lock(&self.shared.core).cancel_download
    }

    /// Download progress; tells the app once per whole percent.
    pub fn install_progress(&self, received: u64, total: u64) {
        {
            let mut core = lock(&self.shared.core);
            let percent = u32::try_from(received.saturating_mul(100) / total.max(1)).unwrap_or(100);
            if percent == core.reported_percent {
                return;
            }
            core.reported_percent = percent;
            self.apply(&mut core, Event::Progress(percent as f32 / 100.0));
        }
        self.notify(Notice::Status);
    }

    pub fn end_install(&self, model: ModelId, result: &Result<(), ModelError>) {
        if result.is_ok() {
            // The download's hash just matched: no second read before the first load.
            let file = model::path(&self.shared.models_dir, model::spec(model));
            self.shared.verified.mark(&file);
        }
        {
            let mut core = lock(&self.shared.core);
            self.apply(&mut core, Event::InstallEnded);
        }
        self.notify(Notice::Status);
    }

    /// Deletes the app's own model file; Hangar's stays.
    pub fn remove(&self, model: ModelId) -> Result<(), DictationError> {
        {
            let core = lock(&self.shared.core);
            if core.phase != Phase::Idle {
                return Err(DictationError::Busy);
            }
            model::remove(&self.shared.models_dir, model::spec(model))?;
            self.shared
                .verified
                .forget(&model::path(&self.shared.models_dir, model::spec(model)));
        }
        self.notify(Notice::Status);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
