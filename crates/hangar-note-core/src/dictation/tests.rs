//! The service with a fake microphone and recognizer.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use zeroize::Zeroizing;

use super::*;
use crate::replies::{delete_step, quit_step, Asked, DeleteStep, NoteReply, QuitStep, Replies};
use crate::test_support::TempDir;

#[test]
fn transitions_follow_the_state_diagram() {
    let owner = "hub".to_owned();
    let record = Event::Record {
        owner: owner.clone(),
        id: 1,
    };
    let recording = next(&Phase::Idle, record.clone()).unwrap();
    assert_eq!(
        next(&recording, Event::Stop),
        Some(Phase::Transcribing { owner, id: 1 })
    );
    assert_eq!(next(&recording, Event::Done), Some(Phase::Idle));
    let downloading = next(&Phase::Idle, Event::Install(ModelId::Small)).unwrap();
    for busy in [&recording, &downloading] {
        assert_eq!(next(busy, record.clone()), None, "{busy:?}");
        assert_eq!(next(busy, Event::Install(ModelId::Base)), None, "{busy:?}");
    }
    assert_eq!(
        next(&downloading, Event::Progress(1.5)),
        Some(Phase::Downloading {
            model: ModelId::Small,
            progress: 1.0
        })
    );
    assert_eq!(next(&downloading, Event::InstallEnded), Some(Phase::Idle));
    assert_eq!(next(&Phase::Idle, Event::Stop), None);
    assert_eq!(next(&Phase::Idle, Event::Done), None);
}

struct FakeCapture(Vec<f32>);

impl Capture for FakeCapture {
    fn finish(self: Box<Self>) -> Recording {
        Recording {
            samples: Zeroizing::new(self.0),
            rate: 16_000,
            channels: 1,
            callbacks: 10,
            elapsed: Duration::from_secs(1),
        }
    }
}

struct FakeSource(Result<Vec<f32>, CaptureError>);

impl AudioSource for FakeSource {
    fn open(&self, level: Box<dyn Fn(f32) + Send>) -> Result<Box<dyn Capture>, CaptureError> {
        level(0.5);
        self.0
            .clone()
            .map(|samples| Box::new(FakeCapture(samples)) as Box<dyn Capture>)
    }

    fn has_input(&self) -> bool {
        self.0 != Err(CaptureError::NoMicrophone)
    }
}

struct FakeTranscriber(Result<String, speech::TranscribeError>);

impl Transcriber for FakeTranscriber {
    fn transcribe(
        &self,
        _model: &[u8],
        _audio: &[f32],
        _language: Language,
        _abort: &Arc<AtomicBool>,
    ) -> Result<String, speech::TranscribeError> {
        self.0.clone()
    }
}

fn voice() -> Vec<f32> {
    (0..16_000).map(|i| 0.2 * (i as f32 * 0.09).sin()).collect()
}

struct Bench {
    service: DictationService,
    notices: mpsc::Receiver<Notice>,
    dir: TempDir,
}

fn bench_with(
    audio: Result<Vec<f32>, CaptureError>,
    text: Result<&str, speech::TranscribeError>,
    hangar: bool,
    deadline: Duration,
) -> Bench {
    let limits = Limits {
        recording: deadline,
        transcribe: TRANSCRIBE_LIMIT,
        untaken: UNTAKEN_LIMIT,
        supported: true,
    };
    bench_using(
        audio,
        Arc::new(FakeTranscriber(text.map(str::to_owned))),
        hangar,
        limits,
    )
}

fn bench_using(
    audio: Result<Vec<f32>, CaptureError>,
    transcriber: Arc<dyn Transcriber>,
    hangar: bool,
    limits: Limits,
) -> Bench {
    let dir = TempDir::new("dictation-service");
    let (sender, notices) = mpsc::channel();
    let sender = Mutex::new(sender);
    let shared = hangar.then(|| model::hangar_models_dir(dir.path()));
    let service = DictationService::with_limits(
        dir.path().join("models"),
        shared,
        Arc::new(FakeSource(audio)),
        transcriber,
        Arc::new(move |notice| {
            let _ = lock(&sender).send(notice);
        }),
        limits,
    );
    Bench {
        service,
        notices,
        dir,
    }
}

fn bench(audio: Vec<f32>, text: &str) -> Bench {
    let bench = bench_with(Ok(audio), Ok(text), false, RECORDING_DEADLINE);
    install_fake(&bench.dir.path().join("models"), &bench.service);
    bench
}

/// A file of the pinned size, taken as checked: hashing 60 MB of zeros would only fail.
fn install_fake(dir: &std::path::Path, service: &DictationService) {
    let spec = model::spec(ModelId::Base);
    std::fs::create_dir_all(dir).unwrap();
    let file = model::path(dir, spec);
    std::fs::File::create(&file)
        .unwrap()
        .set_len(spec.bytes)
        .unwrap();
    service.shared.verified.mark(&file);
}

/// Waits for the window's outcome. A notice that never comes fails the test, only later.
fn outcomes(bench: &Bench, owner: &str) -> Vec<Outcome> {
    loop {
        let notice = bench
            .notices
            .recv_timeout(Duration::from_secs(60))
            .expect("no notice");
        if notice == Notice::Outcome(owner.to_owned()) {
            return bench.service.take(owner);
        }
    }
}

fn start(bench: &Bench, owner: &str) -> Result<u64, DictationError> {
    bench.service.start(owner, ModelId::Base, Language::Auto)
}

#[test]
fn a_recording_ends_as_clean_text_for_its_window() {
    let bench = bench(voice(), " Hallo\n Welt ");
    let id = start(&bench, "hub").unwrap();
    assert_eq!(start(&bench, "hub"), Err(DictationError::Busy));
    bench.service.stop("hub");
    assert_eq!(
        outcomes(&bench, "hub"),
        vec![Outcome::Text {
            id,
            text: "Hallo Welt".into()
        }]
    );
    // Handed out once; a second stop (key up after blur) changes nothing.
    assert!(bench.service.take("hub").is_empty());
    bench.service.stop("hub");
}

#[test]
fn another_window_can_neither_end_a_recording_nor_read_its_text() {
    let bench = bench(voice(), "mine");
    start(&bench, "note-a-1").unwrap();
    assert_eq!(start(&bench, "hub"), Err(DictationError::Busy));
    bench.service.stop("hub");
    bench.service.cancel("hub");
    assert_eq!(
        bench.service.status(ModelId::Base).state,
        DictationState::Busy
    );
    bench.service.stop("note-a-1");
    loop {
        let notice = bench.notices.recv_timeout(Duration::from_secs(60)).unwrap();
        if notice == Notice::Outcome("note-a-1".into()) {
            break;
        }
    }
    assert!(bench.service.take("hub").is_empty());
    assert_eq!(bench.service.take("note-a-1").len(), 1);
}

#[test]
fn a_cancelled_recording_brings_nothing() {
    let bench = bench(voice(), "x");
    start(&bench, "hub").unwrap();
    bench.service.cancel("hub");
    assert_eq!(
        bench.service.status(ModelId::Base).state,
        DictationState::Ready
    );
    // The microphone is free again, and only the new recording answers.
    let id = start(&bench, "hub").unwrap();
    bench.service.stop("hub");
    assert_eq!(
        outcomes(&bench, "hub"),
        vec![Outcome::Text {
            id,
            text: "x".into()
        }]
    );
}

#[test]
fn silence_and_blocked_microphones_bring_no_text() {
    let quiet = bench(vec![0.0005; 16_000], "Untertitel");
    let id = start(&quiet, "hub").unwrap();
    quiet.service.stop("hub");
    assert_eq!(outcomes(&quiet, "hub"), vec![Outcome::Nothing { id }]);

    let blocked = bench(vec![0.0; 16_000], "x");
    let id = start(&blocked, "hub").unwrap();
    blocked.service.stop("hub");
    assert_eq!(
        outcomes(&blocked, "hub"),
        vec![Outcome::Failed {
            id,
            reason: Failure::PermissionDenied
        }]
    );
}

#[test]
fn missing_model_and_microphone_are_reported() {
    let none = bench_with(Ok(voice()), Ok("x"), false, RECORDING_DEADLINE);
    assert_eq!(start(&none, "hub"), Err(DictationError::NotInstalled));
    assert_eq!(
        none.service.status(ModelId::Base).state,
        DictationState::NotInstalled
    );

    let no_microphone = bench_with(
        Err(CaptureError::NoMicrophone),
        Ok("x"),
        false,
        RECORDING_DEADLINE,
    );
    install_fake(
        &no_microphone.dir.path().join("models"),
        &no_microphone.service,
    );
    assert_eq!(
        start(&no_microphone, "hub"),
        Err(DictationError::NoMicrophone)
    );
    let status = no_microphone.service.status(ModelId::Base);
    assert!(!status.microphone);
    assert_eq!(status.state, DictationState::Ready);
}

#[test]
fn a_failed_recognition_is_reported() {
    let bench = bench_with(
        Ok(voice()),
        Err(speech::TranscribeError::Failed),
        false,
        RECORDING_DEADLINE,
    );
    install_fake(&bench.dir.path().join("models"), &bench.service);
    let id = start(&bench, "hub").unwrap();
    bench.service.stop("hub");
    assert_eq!(
        outcomes(&bench, "hub"),
        vec![Outcome::Failed {
            id,
            reason: Failure::Recognition
        }]
    );
}

#[test]
fn a_recording_without_stop_ends_at_the_deadline() {
    let bench = bench_with(
        Ok(voice()),
        Ok("up to here"),
        false,
        Duration::from_millis(50),
    );
    install_fake(&bench.dir.path().join("models"), &bench.service);
    let id = start(&bench, "hub").unwrap();
    assert_eq!(
        outcomes(&bench, "hub"),
        vec![Outcome::Text {
            id,
            text: "up to here".into()
        }]
    );
}

#[test]
fn waiting_outcomes_are_bounded_per_window() {
    let bench = bench(voice(), "x");
    {
        let mut core = lock(&bench.service.shared.core);
        for id in 0..=MAX_WAITING as u64 {
            DictationService::push(&mut core, "hub", Outcome::Nothing { id });
        }
    }
    let waiting = bench.service.take("hub");
    assert_eq!(waiting.len(), MAX_WAITING);
    assert_eq!(waiting.first(), Some(&Outcome::Nothing { id: 1 }));
}

#[test]
fn a_changed_own_model_is_refused_and_removed() {
    let bench = bench(voice(), "x");
    let file = model::path(&bench.dir.path().join("models"), model::spec(ModelId::Base));
    bench.service.shared.verified.forget(&file);
    start(&bench, "hub").unwrap();
    bench.service.stop("hub");
    assert!(matches!(
        outcomes(&bench, "hub").as_slice(),
        [Outcome::Failed {
            reason: Failure::Recognition,
            ..
        }]
    ));
    assert!(!file.exists());
}

/// Hangar's file is used when size and hash match, and is never removed or changed.
#[test]
fn hangars_model_is_read_and_never_removed() {
    let bench = bench_with(Ok(voice()), Ok("x"), true, RECORDING_DEADLINE);
    let hangar = model::hangar_models_dir(bench.dir.path());
    install_fake(&hangar, &bench.service);
    let file = model::path(&hangar, model::spec(ModelId::Base));
    let status = bench.service.status(ModelId::Base);
    assert_eq!(status.state, DictationState::Ready);
    assert!(status.models[0].installed && status.models[0].shared);
    bench.service.remove(ModelId::Base).unwrap();
    assert!(file.exists(), "removing never touches Hangar's file");

    // Right size, wrong bytes: not installed, and left where it is.
    bench.service.shared.verified.forget(&file);
    let status = bench.service.status(ModelId::Base);
    assert_eq!(status.state, DictationState::NotInstalled);
    assert!(!status.models[0].installed);
    start(&bench, "hub").unwrap();
    bench.service.stop("hub");
    assert!(matches!(
        outcomes(&bench, "hub").as_slice(),
        [Outcome::Failed { .. }]
    ));
    assert!(file.exists());
}

/// Without a Hangar folder (a development run) Hangar's data is never looked at.
#[test]
fn without_a_hangar_folder_nothing_is_shared() {
    let bench = bench_with(Ok(voice()), Ok("x"), false, RECORDING_DEADLINE);
    install_fake(&model::hangar_models_dir(bench.dir.path()), &bench.service);
    assert!(!bench.service.status(ModelId::Base).models[0].installed);
}

/// Panics on the first call, blocks until aborted afterwards.
struct Broken {
    panics: AtomicBool,
    aborted: Arc<AtomicBool>,
}

impl Transcriber for Broken {
    fn transcribe(
        &self,
        _model: &[u8],
        _audio: &[f32],
        _language: Language,
        abort: &Arc<AtomicBool>,
    ) -> Result<String, speech::TranscribeError> {
        assert!(
            !self.panics.swap(false, Ordering::SeqCst),
            "recognizer broke"
        );
        while !abort.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.aborted.store(true, Ordering::SeqCst);
        Err(speech::TranscribeError::Failed)
    }
}

fn broken(panics: bool, transcribe: Duration) -> (Bench, Arc<AtomicBool>) {
    let aborted = Arc::new(AtomicBool::new(false));
    let limits = Limits {
        recording: RECORDING_DEADLINE,
        transcribe,
        untaken: UNTAKEN_LIMIT,
        supported: true,
    };
    let recognizer = Broken {
        panics: AtomicBool::new(panics),
        aborted: aborted.clone(),
    };
    let bench = bench_using(Ok(voice()), Arc::new(recognizer), false, limits);
    install_fake(&bench.dir.path().join("models"), &bench.service);
    (bench, aborted)
}

fn waits_for(flag: &AtomicBool) {
    let started = std::time::Instant::now();
    while !flag.load(Ordering::SeqCst) {
        assert!(started.elapsed() < Duration::from_secs(30), "never aborted");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_panicking_recognizer_leaves_the_service_free() {
    let (bench, _) = broken(true, TRANSCRIBE_LIMIT);
    let id = start(&bench, "hub").unwrap();
    bench.service.stop("hub");
    assert_eq!(
        outcomes(&bench, "hub"),
        vec![Outcome::Failed {
            id,
            reason: Failure::Recognition
        }]
    );
    assert!(start(&bench, "hub").is_ok());
}

#[test]
fn a_hanging_recognizer_is_given_up_at_the_limit() {
    let (bench, aborted) = broken(false, Duration::from_millis(100));
    let id = start(&bench, "hub").unwrap();
    bench.service.stop("hub");
    assert_eq!(
        outcomes(&bench, "hub"),
        vec![Outcome::Failed {
            id,
            reason: Failure::Recognition
        }]
    );
    waits_for(&aborted);
    assert!(start(&bench, "hub").is_ok());
}

#[test]
fn cancelling_a_recognition_frees_the_service_and_aborts() {
    let (bench, aborted) = broken(false, TRANSCRIBE_LIMIT);
    start(&bench, "hub").unwrap();
    bench.service.stop("hub");
    assert!(bench.service.busy_for("hub"));
    bench.service.cancel("hub");
    assert!(!bench.service.busy_for("hub"));
    assert!(start(&bench, "note-a-1").is_ok());
    waits_for(&aborted);
    assert!(bench.service.take("hub").is_empty());
}

#[test]
fn turning_dictation_off_ends_the_recording_and_keeps_waiting_texts() {
    let bench = bench(voice(), "x");
    start(&bench, "note-a-1").unwrap();
    bench.service.stop("note-a-1");
    while bench.notices.recv_timeout(Duration::from_secs(60)).unwrap()
        != Notice::Outcome("note-a-1".into())
    {}
    start(&bench, "hub").unwrap();
    bench.service.cancel_running();
    assert!(!bench.service.busy_for("hub"));
    assert!(bench.service.busy_for("note-a-1"), "not taken yet");
    assert_eq!(bench.service.take("note-a-1").len(), 1);
    assert!(!bench.service.busy_for("note-a-1"));
}

#[test]
fn the_window_hears_that_its_recording_ended() {
    let bench = bench_with(Ok(voice()), Ok("x"), false, Duration::from_millis(50));
    install_fake(&bench.dir.path().join("models"), &bench.service);
    let id = start(&bench, "hub").unwrap();
    while bench.notices.recv_timeout(Duration::from_secs(60)).unwrap()
        != Notice::Stopped("hub".into(), id)
    {}
}

#[test]
fn an_unsupported_processor_gets_nothing() {
    let limits = Limits {
        recording: RECORDING_DEADLINE,
        transcribe: TRANSCRIBE_LIMIT,
        untaken: UNTAKEN_LIMIT,
        supported: false,
    };
    let recognizer = Arc::new(FakeTranscriber(Ok("x".into())));
    let bench = bench_using(Ok(voice()), recognizer, false, limits);
    install_fake(&bench.dir.path().join("models"), &bench.service);
    assert_eq!(start(&bench, "hub"), Err(DictationError::Unsupported));
    assert!(matches!(
        bench.service.begin_install(ModelId::Base),
        Err(DictationError::Unsupported)
    ));
    assert_eq!(
        bench.service.status(ModelId::Base).state,
        DictationState::Unsupported
    );
    assert_eq!(RECORDING_DEADLINE, Duration::from_secs(60));
}

#[test]
fn a_download_can_be_given_up() {
    let bench = bench_with(Ok(voice()), Ok("x"), false, RECORDING_DEADLINE);
    let writer = bench.service.begin_install(ModelId::Base).unwrap();
    assert!(!bench.service.install_cancelled());
    bench.service.cancel_install();
    assert!(bench.service.install_cancelled());
    drop(writer);
    bench
        .service
        .end_install(ModelId::Base, &Err(model::ModelError::Network));
    let _writer = bench.service.begin_install(ModelId::Base).unwrap();
    assert!(!bench.service.install_cancelled(), "a new one starts fresh");
}

#[test]
fn the_loaded_bytes_are_the_checked_ones() {
    let dir = TempDir::new("dictation-load");
    let spec = model::spec(ModelId::Base);
    let file = dir.path().join(spec.file);
    std::fs::create_dir_all(dir.path()).unwrap();
    std::fs::write(&file, b"not a model").unwrap();
    let verified = model::VerifiedModels::default();
    assert_eq!(verified.load(&file, spec), Err(model::ModelError::Mismatch));
}

/// A view that hangs never takes its text: the first try to delete the note is refused, a later
/// one goes ahead.
#[test]
fn an_untaken_text_counts_as_busy_only_for_a_while() {
    let limits = Limits {
        recording: RECORDING_DEADLINE,
        transcribe: TRANSCRIBE_LIMIT,
        untaken: Duration::from_millis(200),
        supported: true,
    };
    let recognizer = Arc::new(FakeTranscriber(Ok("x".into())));
    let bench = bench_using(Ok(voice()), recognizer, false, limits);
    install_fake(&bench.dir.path().join("models"), &bench.service);
    start(&bench, "note-a-1").unwrap();
    bench.service.stop("note-a-1");
    while bench.notices.recv_timeout(Duration::from_secs(60)).unwrap()
        != Notice::Outcome("note-a-1".into())
    {}
    assert!(bench.service.busy_for("note-a-1"));

    let replies = Replies::default();
    let service = bench.service.clone();
    replies.be_patient(Duration::from_secs(60), move |label| {
        service.busy_for(label)
    });
    let delete = || delete_step(replies.ask("note-a-1", |_| true, Duration::from_millis(20)));
    assert_eq!(delete(), DeleteStep::Refuse);
    assert!(!bench.service.busy_for("note-a-1"));
    assert_eq!(delete(), DeleteStep::DeleteHere);
    // The text is still there should the view come back.
    assert_eq!(bench.service.take("note-a-1").len(), 1);
}

/// A recording of `note-a-1` has ended with `text`, nobody took it and it no longer makes the
/// window busy; its view does not answer.
fn hung_view(text: &str) -> (Bench, Replies) {
    let limits = Limits {
        recording: RECORDING_DEADLINE,
        transcribe: TRANSCRIBE_LIMIT,
        untaken: Duration::ZERO,
        supported: true,
    };
    let recognizer = Arc::new(FakeTranscriber(Ok(text.into())));
    let bench = bench_using(Ok(voice()), recognizer, false, limits);
    install_fake(&bench.dir.path().join("models"), &bench.service);
    start(&bench, "note-a-1").unwrap();
    bench.service.stop("note-a-1");
    while bench.notices.recv_timeout(Duration::from_secs(60)).unwrap()
        != Notice::Outcome("note-a-1".into())
    {}
    assert!(!bench.service.busy_for("note-a-1"));
    let replies = Replies::default();
    let service = bench.service.clone();
    replies.guard_texts(move |label| service.holds_text(label));
    (bench, replies)
}

const SILENT: Duration = Duration::from_millis(20);

fn asked(replies: &Replies) -> Asked {
    replies.ask_before_closing("note-a-1", |_| true, SILENT)
}

#[test]
fn a_text_nobody_took_refuses_the_first_delete() {
    let (_bench, replies) = hung_view("x");
    assert_eq!(delete_step(asked(&replies)), DeleteStep::Refuse);
    assert_eq!(delete_step(asked(&replies)), DeleteStep::DeleteHere);
}

/// "Back into the list" closes the window unless the answer is `NotSaved`.
#[test]
fn a_text_nobody_took_refuses_the_first_return() {
    let (_bench, replies) = hung_view("x");
    assert_eq!(asked(&replies), Asked::Answered(NoteReply::NotSaved));
    assert_eq!(asked(&replies), Asked::NoAnswer);
}

#[test]
fn a_text_nobody_took_refuses_the_first_quit() {
    let (_bench, replies) = hung_view("x");
    let ids = ["note-a-1".to_owned()];
    let quit = |refused_at| {
        let chosen_at = std::time::Instant::now();
        let results = replies.ask_all_before_closing(&ids, |_| true, SILENT);
        quit_step(results, refused_at, chosen_at)
    };
    assert_eq!(quit(None), QuitStep::Stay(ids.to_vec()));
    assert_eq!(quit(Some(std::time::Instant::now())), QuitStep::Quit);
}

#[test]
fn without_a_waiting_text_a_silent_view_stays_unanswered() {
    let (_bench, replies) = hung_view("");
    assert_eq!(asked(&replies), Asked::NoAnswer);
    let (bench, replies) = hung_view("x");
    bench.service.take("note-a-1");
    assert_eq!(asked(&replies), Asked::NoAnswer);
}

#[test]
fn a_window_that_ended_has_its_first_try_again() {
    let (_bench, replies) = hung_view("x");
    assert_eq!(asked(&replies), Asked::Answered(NoteReply::NotSaved));
    replies.forget_window("note-a-1");
    assert_eq!(asked(&replies), Asked::Answered(NoteReply::NotSaved));
}

/// The first try met the window while it was still busy: that refusal counts too.
#[test]
fn a_refusal_while_busy_is_the_first_try() {
    let (bench, replies) = hung_view("x");
    let service = bench.service.clone();
    let busy = AtomicBool::new(true);
    replies.be_patient(SILENT, move |label| {
        service.holds_text(label) && busy.swap(false, Ordering::SeqCst)
    });
    assert_eq!(asked(&replies), Asked::Answered(NoteReply::NotSaved));
    assert_eq!(asked(&replies), Asked::NoAnswer);
}

#[test]
fn a_second_download_request_keeps_the_cancel() {
    let bench = bench_with(Ok(voice()), Ok("x"), false, RECORDING_DEADLINE);
    let _writer = bench.service.begin_install(ModelId::Base).unwrap();
    bench.service.cancel_install();
    assert!(matches!(
        bench.service.begin_install(ModelId::Base),
        Err(DictationError::Busy)
    ));
    assert!(bench.service.install_cancelled());
}
