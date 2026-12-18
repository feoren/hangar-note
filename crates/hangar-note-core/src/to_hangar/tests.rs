//! Hangar Note's client against a server in this test that plays Hangar's side of contract 1,
//! phase 2, over real loopback sockets: hello and request on one connection, every answer proven
//! with Hangar's label, the codes and shapes of "As Hangar built it". Test folders lie under
//! `tests/.tmp/`; no real Hangar and no real `endpoint.json` are touched.

use std::collections::VecDeque;
use std::io::Write as _;
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use zeroize::Zeroizing;

use super::client::{SessionState, MAX_WAIT_MS};
use super::link::{Config, HangarLink, LinkSink, SendView, SessionsView, WaitingNote};
use crate::channel::http::{self, WipingReader};
use crate::channel::{self, proof, EndpointFile};
use crate::family::FamilyApp;
use crate::fsio::lock;
use crate::service::NoteKey;
use crate::test_support::TempDir;

const INSTANCE: &str = "0123456789abcdef";
const NEXT_INSTANCE: &str = "fedcba9876543210";
const MARKER_TEXT: &str = "marker-note-text-8d2";

/// How the fake server proves itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Hangar's label: the real thing.
    Honest,
    /// A program on a stale port that does not know the token: its proofs fail.
    Squatter,
    /// Proves the hello, but not the answer to the request.
    UnprovenAnswer,
}

/// What the server saw of one request after a hello.
#[derive(Debug, Clone)]
struct Seen {
    path: String,
    authorized: bool,
    body: String,
}

type Handler = dyn Fn(&str, &Value) -> (u16, String) + Send + Sync;

struct Inner {
    token: String,
    mode: Mode,
    handler: Box<Handler>,
    hellos: AtomicUsize,
    /// A hello that carried a token or a body: must never happen.
    leaked: AtomicBool,
    /// Hangar quit: every connection closes unanswered.
    gone: AtomicBool,
    /// This many connections to come close unanswered: a Hangar that is away for a moment.
    refuse: Mutex<usize>,
    seen: Mutex<Vec<Seen>>,
}

struct FakeHangar {
    port: u16,
    inner: Arc<Inner>,
}

impl FakeHangar {
    fn start(mode: Mode, handler: Box<Handler>) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let inner = Arc::new(Inner {
            token: (*channel::new_token().unwrap()).clone(),
            mode,
            handler,
            hellos: AtomicUsize::new(0),
            leaked: AtomicBool::new(false),
            gone: AtomicBool::new(false),
            refuse: Mutex::new(0),
            seen: Mutex::default(),
        });
        let accepting = inner.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let inner = accepting.clone();
                thread::spawn(move || serve(&stream, &inner));
            }
        });
        Self { port, inner }
    }

    fn seen(&self) -> Vec<Seen> {
        lock(&self.inner.seen).clone()
    }

    fn count(&self, path: &str) -> usize {
        self.seen().iter().filter(|seen| seen.path == path).count()
    }

    /// The bodies of the `events` polls, in order.
    fn polls(&self) -> Vec<Value> {
        self.seen()
            .iter()
            .filter(|seen| seen.path == "/events")
            .map(|seen| serde_json::from_str(&seen.body).unwrap())
            .collect()
    }

    /// The `events` polls that carried a cursor: an event queued from the start of one on reaches
    /// the worker.
    fn long_polls(&self) -> usize {
        self.polls()
            .iter()
            .filter(|body| !body["cursor"].is_null())
            .count()
    }

    fn endpoint(&self, port: u16) -> EndpointFile {
        EndpointFile {
            version: 1,
            port,
            pid: 4242,
            token: Zeroizing::new(self.inner.token.clone()),
            team_token: channel::new_token().unwrap(),
        }
    }
}

fn reply(status: u16, body: &str, proof: &str, keep_alive: bool) -> Vec<u8> {
    let connection = if keep_alive { "keep-alive" } else { "close" };
    format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         {}: {proof}\r\nConnection: {connection}\r\n\r\n{body}",
        body.len(),
        proof::PROOF_HEADER
    )
    .into_bytes()
}

fn serve(stream: &TcpStream, inner: &Inner) {
    if inner.gone.load(Ordering::SeqCst) {
        return;
    }
    {
        let mut left = lock(&inner.refuse);
        if *left > 0 {
            *left -= 1;
            return;
        }
    }
    let _ = stream.set_read_timeout(Some(Duration::from_secs(40)));
    let mut reader = WipingReader::new(stream);
    let key = match inner.mode {
        Mode::Squatter => proof::key(&inner.token),
        Mode::Honest | Mode::UnprovenAnswer => {
            proof::key_with_label(proof::APP_KEY_LABEL, &inner.token)
        }
    };
    let mut writer = stream;
    for turn in 0..2 {
        let Ok(head) = http::read_head(&mut reader) else {
            return;
        };
        let nonce = head.nonce.clone().unwrap_or_default();
        if head.path == channel::HELLO_PATH {
            inner.hellos.fetch_add(1, Ordering::SeqCst);
            if head.token.is_some() || head.content_length != 0 {
                inner.leaked.store(true, Ordering::SeqCst);
            }
            let body = r#"{"version":1}"#;
            let proof = proof::proof(&key, &nonce, &head.path, 200, body.as_bytes());
            let keep = turn == 0 && !head.close;
            let _ = writer.write_all(&reply(200, body, &proof, keep));
            if !keep {
                return;
            }
            continue;
        }
        let authorized = head
            .token
            .as_deref()
            .is_some_and(|token| token.as_str() == inner.token);
        let Ok(bytes) = http::read_body(&mut reader, head.content_length, 64 * 1024) else {
            return;
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        lock(&inner.seen).push(Seen {
            path: head.path.clone(),
            authorized,
            body: text.clone(),
        });
        let (status, body) = if authorized {
            let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            (inner.handler)(&head.path, &value)
        } else {
            (401, r#"{"version":1,"error":"unauthorized"}"#.to_owned())
        };
        let proof = match inner.mode {
            Mode::UnprovenAnswer => "0".repeat(64),
            _ => proof::proof(&key, &nonce, &head.path, status, body.as_bytes()),
        };
        let _ = writer.write_all(&reply(status, &body, &proof, false));
        let _ = stream.shutdown(Shutdown::Write);
        return;
    }
}

fn error(code: &str) -> String {
    format!(r#"{{"version":1,"error":"{code}"}}"#)
}

fn folder() -> &'static str {
    if cfg!(windows) {
        r"C:\work\Hangar Note"
    } else {
        "/work/Hangar Note"
    }
}

/// Hangar's answer of `sessions` for `instance`: two agents (the second active), one shell.
fn sessions_answer(instance: &str) -> String {
    serde_json::json!({
        "version": 1,
        "instance": instance,
        "sessions": [
            { "id": 1, "title": "Codex", "folder": folder(), "program": "codex",
              "kind": "agent", "state": "idle", "active": false },
            { "id": 2, "title": "PowerShell", "folder": folder(), "program": "pwsh",
              "kind": "shell", "state": "idle", "active": false },
            { "id": 3, "title": "Claude", "folder": folder(), "program": "claude",
              "kind": "agent", "state": "working", "active": true },
            { "id": 5, "title": "Ended", "folder": "relative", "program": "claude",
              "kind": "agent", "state": "waiting", "active": false },
        ],
    })
    .to_string()
}

/// A Hangar's data folder with `install.json` naming a program file and `endpoint.json` for
/// `port`.
fn hangar_folder(name: &str, server: &FakeHangar, port: u16) -> TempDir {
    let dir = TempDir::new(name);
    installed(dir.path());
    channel::write_endpoint(dir.path(), &server.endpoint(port)).unwrap();
    dir
}

fn installed(dir: &Path) {
    let exe = dir
        .join("bin")
        .join(FamilyApp::Hangar.program_name(cfg!(windows)).unwrap());
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"marker-program-9a1").unwrap();
    std::fs::write(
        dir.join("install.json"),
        serde_json::json!({ "version": 1, "exe": exe, "appVersion": "0.1.0-1" }).to_string(),
    )
    .unwrap();
}

#[derive(Default)]
struct Recorder {
    sessions_changed: AtomicUsize,
    waiting_changed: AtomicUsize,
    shown: AtomicBool,
    team_changed: AtomicUsize,
    team_wanted: AtomicBool,
    /// Of `team_changed`, those for another run of Hangar (or none).
    team_runs: AtomicUsize,
    /// A sticky note follows its project (ADR 0028).
    project_wanted: AtomicBool,
    /// Every active folder told, in order.
    actives: Mutex<Vec<Option<PathBuf>>>,
}

impl LinkSink for Recorder {
    fn sessions_changed(&self) {
        self.sessions_changed.fetch_add(1, Ordering::SeqCst);
    }

    fn waiting_changed(&self) {
        self.waiting_changed.fetch_add(1, Ordering::SeqCst);
    }

    fn area_shown(&self) -> bool {
        self.shown.load(Ordering::SeqCst)
    }

    fn team_wanted(&self) -> bool {
        self.team_wanted.load(Ordering::SeqCst)
    }

    fn team_changed(&self) {
        self.team_changed.fetch_add(1, Ordering::SeqCst);
    }

    fn team_run_changed(&self) {
        self.team_runs.fetch_add(1, Ordering::SeqCst);
        self.team_changed();
    }

    fn project_wanted(&self) -> bool {
        self.project_wanted.load(Ordering::SeqCst)
    }

    fn active_changed(&self, folder: Option<PathBuf>) {
        lock(&self.actives).push(folder);
    }
}

impl Recorder {
    fn last_active(&self) -> Option<Option<PathBuf>> {
        lock(&self.actives).last().cloned()
    }
}

fn quick() -> Config {
    Config {
        failure_pause: Duration::from_millis(300),
        wait_ms: 1500,
        interest: Duration::from_secs(60),
        idle_check: Duration::from_millis(50),
    }
}

fn note(id: &str) -> NoteKey {
    NoteKey {
        scope: "general".into(),
        id: id.into(),
    }
}

/// Waits until `done` holds, at most `limit`.
fn eventually(limit: Duration, done: impl Fn() -> bool) -> bool {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        if done() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    done()
}

/// The answers of a fake Hangar: `sessions` from a shared instance, `send` by session, `events`
/// from a script (an empty answer after a short wait when the script is empty). As Hangar does
/// (seen against its real channel), a poll without a cursor waits its time and then only names
/// where the log stands: every event queued before its answer is gone, in neither the answer nor
/// the cursor.
#[derive(Default)]
struct Script {
    instance: Mutex<String>,
    events: Mutex<VecDeque<String>>,
    next_card: AtomicUsize,
    /// This many `sessions` answers to come break the contract (no `instance`).
    broken_sessions: Mutex<usize>,
}

fn scripted(script: Arc<Script>) -> Box<Handler> {
    *lock(&script.instance) = INSTANCE.to_owned();
    Box::new(move |path, body| match path {
        "/sessions" => {
            let broken = {
                let mut left = lock(&script.broken_sessions);
                let broken = *left > 0;
                *left = left.saturating_sub(1);
                broken
            };
            if broken {
                return (200, r#"{"version":1}"#.to_owned());
            }
            (200, sessions_answer(&lock(&script.instance)))
        }
        "/send" => {
            if body.get("instance").and_then(Value::as_str) != Some(&*lock(&script.instance)) {
                return (404, error("unknown-session"));
            }
            match body.get("session").and_then(Value::as_u64) {
                Some(1 | 3) => {
                    let id = script.next_card.fetch_add(1, Ordering::SeqCst) + 40;
                    (
                        200,
                        format!(r#"{{"version":1,"ok":true,"id":{id},"waiting":true}}"#),
                    )
                }
                Some(2) => (400, error("invalid")),
                Some(5) => (409, error("ended")),
                _ => (404, error("unknown-session")),
            }
        }
        "/events" => {
            let wait = body.get("waitMs").and_then(Value::as_u64).unwrap_or(0);
            let until = Instant::now() + Duration::from_millis(wait.min(500));
            if body.get("cursor").is_none_or(Value::is_null) {
                thread::sleep(until.saturating_duration_since(Instant::now()));
                lock(&script.events).clear();
                let cursor = format!("{}-0", lock(&script.instance));
                return (
                    200,
                    format!(r#"{{"version":1,"cursor":"{cursor}","events":[]}}"#),
                );
            }
            loop {
                if let Some(answer) = lock(&script.events).pop_front() {
                    return (200, answer);
                }
                if Instant::now() >= until {
                    let cursor = format!("{}-0", lock(&script.instance));
                    return (
                        200,
                        format!(r#"{{"version":1,"cursor":"{cursor}","events":[]}}"#),
                    );
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        _ => (404, error("unknown-route")),
    })
}

#[test]
fn sessions_and_a_send_travel_proven_with_the_token_only_after_the_hello() {
    let script = Arc::new(Script::default());
    let server = FakeHangar::start(Mode::Honest, scripted(script.clone()));
    let dir = hangar_folder("to-hangar-send", &server, server.port);
    let sink = Arc::new(Recorder::default());
    let link = HangarLink::start_with(Some(dir.path().to_path_buf()), sink.clone(), quick());
    assert!(link.installed());

    let SessionsView::Ok { sessions } = link.sessions() else {
        panic!("no sessions");
    };
    // Shells never offered, the active one first; the folder only by its last part.
    assert_eq!(sessions.iter().map(|s| s.id).collect::<Vec<_>>(), [3, 1, 5]);
    assert_eq!(sessions[0].state, SessionState::Working);
    assert_eq!(sessions[0].folder_name.as_deref(), Some("Hangar Note"));
    assert_eq!(sessions[2].folder_name, None);
    let shown = serde_json::to_string(&sessions).unwrap();
    assert!(!shown.contains(folder()), "{shown}");

    let text = format!("{MARKER_TEXT}\nsecond line");
    assert_eq!(
        link.send("hub", note("a"), &text, "Plan for Monday", 3),
        SendView::Waiting
    );
    assert_eq!(
        link.waiting(),
        [WaitingNote {
            folder_key: "general".into(),
            id: "a".into()
        }]
    );
    let sent = server
        .seen()
        .into_iter()
        .find(|seen| seen.path == "/send")
        .unwrap();
    assert!(sent.authorized);
    let body: Value = serde_json::from_str(&sent.body).unwrap();
    assert_eq!(
        body,
        serde_json::json!({
            "version": 1, "instance": INSTANCE, "session": 3,
            "text": text, "source": "Plan for Monday"
        })
    );
    // Every request had its hello first, none of them leaked the token.
    assert!(!server.inner.leaked.load(Ordering::SeqCst));
    assert!(server.inner.hellos.load(Ordering::SeqCst) >= server.seen().len());
    assert!(server.seen().iter().all(|seen| seen.authorized));
    link.stop();
}

/// An untitled note sends no `source`; the text goes as stored, never cut.
#[test]
fn an_untitled_note_sends_no_source() {
    let script = Arc::new(Script::default());
    let server = FakeHangar::start(Mode::Honest, scripted(script));
    let dir = hangar_folder("to-hangar-untitled", &server, server.port);
    let link = HangarLink::start_with(
        Some(dir.path().to_path_buf()),
        Arc::new(Recorder::default()),
        quick(),
    );
    assert_eq!(
        link.send("hub", note("a"), "  text\r\n", "", 1),
        SendView::Waiting
    );
    let sent = server
        .seen()
        .into_iter()
        .find(|seen| seen.path == "/send")
        .unwrap();
    let body: Value = serde_json::from_str(&sent.body).unwrap();
    assert_eq!(body.get("source"), None);
    assert_eq!(body["text"], "  text\r\n");
    link.stop();
}

/// A program on Hangar's port that cannot prove itself sees hellos only: neither the token nor
/// the text.
#[test]
fn a_squatter_never_sees_the_token_or_the_text() {
    let server = FakeHangar::start(
        Mode::Squatter,
        Box::new(|_, _| (200, sessions_answer(INSTANCE))),
    );
    let dir = hangar_folder("to-hangar-squatter", &server, server.port);
    let link = HangarLink::start_with(
        Some(dir.path().to_path_buf()),
        Arc::new(Recorder::default()),
        quick(),
    );
    assert_eq!(link.sessions(), SessionsView::Unreachable);
    assert_eq!(
        link.send("hub", note("a"), MARKER_TEXT, "Title", 3),
        SendView::Unreachable
    );
    assert!(server.inner.hellos.load(Ordering::SeqCst) >= 1);
    assert!(server.seen().is_empty(), "{:?}", server.seen());
    assert!(!server.inner.leaked.load(Ordering::SeqCst));
    assert!(link.waiting().is_empty());
    link.stop();
}

/// A proven hello and an answer without a valid proof: not delivered, nothing waits.
#[test]
fn an_unproven_answer_counts_as_not_delivered() {
    let server = FakeHangar::start(
        Mode::UnprovenAnswer,
        Box::new(|_, _| (200, sessions_answer(INSTANCE))),
    );
    let dir = hangar_folder("to-hangar-unproven", &server, server.port);
    let link = HangarLink::start_with(
        Some(dir.path().to_path_buf()),
        Arc::new(Recorder::default()),
        quick(),
    );
    assert_eq!(link.sessions(), SessionsView::NotDelivered);
    assert!(link.waiting().is_empty());
    link.stop();
}

/// The codes of `send`: a session of an earlier run or one that ended is gone, `busy` and
/// `queue-full` keep their meaning, a shell is never sent to, and a text over 8000 characters
/// never leaves Hangar Note.
#[test]
fn refusals_reach_the_window_as_fixed_answers() {
    let busy = Arc::new(AtomicBool::new(false));
    let full = Arc::new(AtomicBool::new(false));
    let (busy_flag, full_flag) = (busy.clone(), full.clone());
    let script = Arc::new(Script::default());
    let inner = scripted(script.clone());
    let server = FakeHangar::start(
        Mode::Honest,
        Box::new(move |path, body| {
            if path == "/send" && busy_flag.load(Ordering::SeqCst) {
                return (503, error("busy"));
            }
            if path == "/send" && full_flag.load(Ordering::SeqCst) {
                return (429, error("queue-full"));
            }
            inner(path, body)
        }),
    );
    let dir = hangar_folder("to-hangar-refusals", &server, server.port);
    let link = HangarLink::start_with(
        Some(dir.path().to_path_buf()),
        Arc::new(Recorder::default()),
        quick(),
    );
    assert!(matches!(link.sessions(), SessionsView::Ok { .. }));
    // A new run of Hangar since the list was read: the old instance is unknown there.
    *lock(&script.instance) = NEXT_INSTANCE.to_owned();
    assert_eq!(link.send("note-0", note("a"), "x", "T", 3), SendView::Gone);
    *lock(&script.instance) = INSTANCE.to_owned();
    // Each from its own window, so the one send a second per window does not interfere.
    assert_eq!(link.send("note-1", note("a"), "x", "T", 5), SendView::Gone);
    assert_eq!(link.send("note-2", note("a"), "x", "T", 99), SendView::Gone);
    // The shell: refused here, never sent.
    let sends = server.count("/send");
    assert_eq!(
        link.send("note-3", note("a"), "x", "T", 2),
        SendView::Refused
    );
    assert_eq!(server.count("/send"), sends);
    busy.store(true, Ordering::SeqCst);
    assert_eq!(link.send("note-4", note("a"), "x", "T", 3), SendView::Busy);
    busy.store(false, Ordering::SeqCst);
    full.store(true, Ordering::SeqCst);
    assert_eq!(
        link.send("note-5", note("a"), "x", "T", 3),
        SendView::QueueFull
    );
    full.store(false, Ordering::SeqCst);
    let sends = server.count("/send");
    let long = "y".repeat(8001);
    assert_eq!(
        link.send("note-6", note("a"), &long, "T", 3),
        SendView::TooLong {
            chars: 8001,
            max: 8000
        }
    );
    assert_eq!(
        link.send("note-7", note("a"), " \n ", "T", 3),
        SendView::Empty
    );
    assert_eq!(server.count("/send"), sends);
    // The same window again within a second: busy, nothing sent.
    assert_eq!(
        link.send("note-8", note("a"), "x", "T", 3),
        SendView::Waiting
    );
    assert_eq!(link.send("note-8", note("a"), "x", "T", 3), SendView::Busy);
    assert_eq!(server.count("/send"), sends + 1);
    assert!(link.waiting().len() == 1);
    link.stop();
}

/// `send-settled` names the card: the note no longer waits.
#[test]
fn a_settled_card_ends_the_wait() {
    let script = Arc::new(Script::default());
    let server = FakeHangar::start(Mode::Honest, scripted(script.clone()));
    let dir = hangar_folder("to-hangar-settle", &server, server.port);
    let sink = Arc::new(Recorder::default());
    let link = HangarLink::start_with(Some(dir.path().to_path_buf()), sink.clone(), quick());
    assert_eq!(link.send("hub", note("a"), "x", "T", 3), SendView::Waiting);
    assert_eq!(
        link.send("note-b", note("b"), "x", "T", 1),
        SendView::Waiting
    );
    assert_eq!(link.waiting().len(), 2);
    // The poll runs while a card waits, though the notes area is not shown.
    assert!(eventually(Duration::from_secs(5), || server.long_polls() > 0));
    lock(&script.events).push_back(format!(
        r#"{{"version":1,"cursor":"{INSTANCE}-1","events":[
            {{"kind":"send-settled","id":40,"outcome":"pasted"}},{{"kind":"sessions-changed"}}]}}"#
    ));
    assert!(eventually(Duration::from_secs(5), || link.waiting().len() == 1));
    assert_eq!(link.waiting()[0].id, "b");
    assert!(sink.sessions_changed.load(Ordering::SeqCst) >= 1);
    // The cursor goes back unchanged.
    assert!(eventually(Duration::from_secs(5), || server
        .seen()
        .iter()
        .any(|seen| seen.path == "/events"
            && seen
                .body
                .contains(&format!(r#""cursor":"{INSTANCE}-1""#)))));
    lock(&script.events).push_back(format!(
        r#"{{"version":1,"cursor":"{INSTANCE}-2","events":[
            {{"kind":"send-settled","id":41,"outcome":"discarded"}}]}}"#
    ));
    assert!(eventually(Duration::from_secs(5), || link
        .waiting()
        .is_empty()));
    assert!(sink.waiting_changed.load(Ordering::SeqCst) >= 4);
    // Nothing waits and the notes area is not shown: the poll stops.
    thread::sleep(Duration::from_millis(800));
    let polls = server.count("/events");
    thread::sleep(Duration::from_millis(1200));
    assert!(server.count("/events") <= polls + 1);
    link.stop();
}

/// `reset: true`: the cursor goes, the sessions are read again, and a new `instance` drops the
/// cards of the run before.
#[test]
fn a_reset_reads_the_sessions_again() {
    let script = Arc::new(Script::default());
    let server = FakeHangar::start(Mode::Honest, scripted(script.clone()));
    let dir = hangar_folder("to-hangar-reset", &server, server.port);
    let sink = Arc::new(Recorder::default());
    let link = HangarLink::start_with(Some(dir.path().to_path_buf()), sink.clone(), quick());
    // A dialog is open in the notes area, so the poll goes on once no card waits.
    sink.shown.store(true, Ordering::SeqCst);
    assert!(matches!(link.sessions(), SessionsView::Ok { .. }));
    assert_eq!(link.send("hub", note("a"), "x", "T", 3), SendView::Waiting);
    assert!(eventually(Duration::from_secs(5), || server.long_polls() > 0));
    let reads = server.count("/sessions");
    *lock(&script.instance) = NEXT_INSTANCE.to_owned();
    lock(&script.events).push_back(r#"{"version":1,"reset":true}"#.to_owned());
    assert!(eventually(Duration::from_secs(5), || link
        .waiting()
        .is_empty()));
    assert!(server.count("/sessions") > reads);
    assert!(sink.sessions_changed.load(Ordering::SeqCst) >= 1);
    // After the reset the run starts anew: a poll without a cursor that does not wait, then the
    // long poll with the cursor of the new run.
    let next = format!("{NEXT_INSTANCE}-0");
    assert!(eventually(Duration::from_secs(5), || server
        .polls()
        .iter()
        .any(|body| body["cursor"] == next.as_str())));
    let polls = server.polls();
    let at = polls
        .iter()
        .position(|body| body["cursor"] == next.as_str())
        .unwrap();
    assert!(polls[at - 1]["cursor"].is_null());
    assert_eq!(polls[at - 1]["waitMs"], 0);
    assert!(polls[at]["waitMs"].as_u64().unwrap() <= MAX_WAIT_MS);
    link.stop();
}

/// Without a card waiting, the events are read only while the notes area is shown and a window
/// asked for the sessions.
#[test]
fn events_are_polled_only_while_wanted() {
    let script = Arc::new(Script::default());
    let server = FakeHangar::start(Mode::Honest, scripted(script));
    let dir = hangar_folder("to-hangar-wanted", &server, server.port);
    let sink = Arc::new(Recorder::default());
    let link = HangarLink::start_with(Some(dir.path().to_path_buf()), sink.clone(), quick());
    thread::sleep(Duration::from_millis(400));
    assert_eq!(server.count("/events"), 0);
    // A dialog read the sessions, but the notes area is hidden.
    assert!(matches!(link.sessions(), SessionsView::Ok { .. }));
    thread::sleep(Duration::from_millis(400));
    assert_eq!(server.count("/events"), 0);
    sink.shown.store(true, Ordering::SeqCst);
    assert!(eventually(Duration::from_secs(5), || server
        .count("/events")
        > 0));
    sink.shown.store(false, Ordering::SeqCst);
    thread::sleep(Duration::from_millis(1200));
    let polls = server.count("/events");
    thread::sleep(Duration::from_millis(1000));
    assert_eq!(server.count("/events"), polls);
    link.stop();
}

/// After a failed poll the next one waits the pause; a `busy` answer keeps the card.
#[test]
fn a_failed_poll_waits_before_the_next() {
    let script = Arc::new(Script::default());
    let inner = scripted(script);
    let server = FakeHangar::start(
        Mode::Honest,
        Box::new(move |path, body| {
            if path == "/events" {
                (503, error("busy"))
            } else {
                inner(path, body)
            }
        }),
    );
    let dir = hangar_folder("to-hangar-pause", &server, server.port);
    let link = HangarLink::start_with(
        Some(dir.path().to_path_buf()),
        Arc::new(Recorder::default()),
        Config {
            failure_pause: Duration::from_millis(600),
            ..quick()
        },
    );
    assert_eq!(link.send("hub", note("a"), "x", "T", 3), SendView::Waiting);
    assert!(eventually(Duration::from_secs(5), || server
        .count("/events")
        > 0));
    thread::sleep(Duration::from_millis(1500));
    // At most one poll per pause.
    assert!(server.count("/events") <= 4, "{}", server.count("/events"));
    assert_eq!(link.waiting().len(), 1);
    link.stop();
}

/// Hangar gone (nothing answers on its port any more): after two failed polls its cards count as
/// gone.
#[test]
fn a_hangar_that_went_away_takes_its_cards_along() {
    let script = Arc::new(Script::default());
    let server = FakeHangar::start(Mode::Honest, scripted(script));
    let dir = hangar_folder("to-hangar-gone", &server, server.port);
    let sink = Arc::new(Recorder::default());
    let link = HangarLink::start_with(Some(dir.path().to_path_buf()), sink.clone(), quick());
    assert_eq!(link.send("hub", note("a"), "x", "T", 3), SendView::Waiting);
    assert!(eventually(Duration::from_secs(5), || server
        .count("/events")
        > 0));
    server.inner.gone.store(true, Ordering::SeqCst);
    assert!(eventually(Duration::from_secs(8), || link
        .waiting()
        .is_empty()));
    link.stop();
}

/// Quitting cuts an open long poll short.
#[test]
fn stopping_cuts_the_long_poll_short() {
    let script = Arc::new(Script::default());
    let inner = scripted(script);
    let server = FakeHangar::start(
        Mode::Honest,
        Box::new(move |path, body| {
            if path == "/events" {
                thread::sleep(Duration::from_secs(20));
            }
            inner(path, body)
        }),
    );
    let dir = hangar_folder("to-hangar-stop", &server, server.port);
    let link = HangarLink::start_with(
        Some(dir.path().to_path_buf()),
        Arc::new(Recorder::default()),
        Config {
            wait_ms: 20_000,
            ..quick()
        },
    );
    assert_eq!(link.send("hub", note("a"), "x", "T", 3), SendView::Waiting);
    assert!(eventually(Duration::from_secs(5), || server
        .count("/events")
        > 0));
    thread::sleep(Duration::from_millis(200));
    let started = Instant::now();
    link.stop();
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

/// Not installed, no `endpoint.json`, one with port 0 or one with the same token twice, nobody on
/// the port: never a request, a quiet answer each.
#[test]
fn without_a_usable_endpoint_nothing_is_sent() {
    let sink: Arc<Recorder> = Arc::new(Recorder::default());
    let empty = TempDir::new("to-hangar-none");
    let link = HangarLink::start_with(Some(empty.path().to_path_buf()), sink.clone(), quick());
    assert!(!link.installed());
    assert_eq!(link.sessions(), SessionsView::NotInstalled);
    assert_eq!(
        link.send("hub", note("a"), "x", "T", 3),
        SendView::NotInstalled
    );
    link.stop();

    installed(empty.path());
    let link = HangarLink::start_with(Some(empty.path().to_path_buf()), sink.clone(), quick());
    assert!(link.installed());
    assert_eq!(link.sessions(), SessionsView::Unreachable);

    let server = FakeHangar::start(Mode::Honest, scripted(Arc::new(Script::default())));
    channel::write_endpoint(empty.path(), &server.endpoint(0)).unwrap();
    assert_eq!(link.sessions(), SessionsView::Unreachable);
    let mut same = server.endpoint(server.port);
    same.team_token = same.token.clone();
    channel::write_endpoint(empty.path(), &same).unwrap();
    assert_eq!(link.sessions(), SessionsView::Unreachable);
    // A port nobody listens on.
    let closed = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    channel::write_endpoint(empty.path(), &server.endpoint(port)).unwrap();
    assert_eq!(link.sessions(), SessionsView::Unreachable);
    assert!(server.seen().is_empty());
    assert_eq!(server.inner.hellos.load(Ordering::SeqCst), 0);
    link.stop();
    let none = HangarLink::start_with(None, sink, quick());
    assert!(!none.installed());
    assert_eq!(none.sessions(), SessionsView::NotInstalled);
}

/// The test folders only: never Hangar's real data folder.
#[test]
fn the_tests_use_their_own_folders() {
    let dir = TempDir::new("to-hangar-where");
    let path: PathBuf = dir.path().to_path_buf();
    assert!(path.starts_with(crate::test_support::tmp_root()));
}

/// Quitting also cuts short the worker's read of the sessions before its first poll (security
/// review N1): a Hangar that stays silent after the hello holds `stop` for no 10 s.
#[test]
fn stopping_cuts_the_workers_session_read_short() {
    let script = Arc::new(Script::default());
    let inner = scripted(script);
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = reads.clone();
    let server = FakeHangar::start(
        Mode::Honest,
        Box::new(move |path, body| {
            // The send's own read answers; every later one stays silent.
            if path == "/sessions" && counted.fetch_add(1, Ordering::SeqCst) > 0 {
                thread::sleep(Duration::from_secs(20));
            }
            inner(path, body)
        }),
    );
    let dir = hangar_folder("to-hangar-stop-sessions", &server, server.port);
    let link = HangarLink::start_with(
        Some(dir.path().to_path_buf()),
        Arc::new(Recorder::default()),
        quick(),
    );
    assert_eq!(link.send("hub", note("a"), "x", "T", 3), SendView::Waiting);
    // The worker's read before its first poll hangs now.
    assert!(eventually(Duration::from_secs(5), || reads
        .load(Ordering::SeqCst)
        >= 2));
    thread::sleep(Duration::from_millis(200));
    // Only the poll that takes the cursor came before that read; no long poll yet.
    assert_eq!(server.count("/events"), 1);
    assert_eq!(server.long_polls(), 0);
    let started = Instant::now();
    link.stop();
    assert!(
        started.elapsed() < Duration::from_millis(900),
        "{:?}",
        started.elapsed()
    );
}

/// A team area wants Hangar's team state (ADR 0022): the poll runs for it alone, `team-changed`
/// and a new run of Hangar reach the sink, and a Hangar that went away does too.
#[test]
fn the_team_area_hears_team_changes_and_new_runs_of_hangar() {
    let script = Arc::new(Script::default());
    let server = FakeHangar::start(Mode::Honest, scripted(script.clone()));
    let dir = hangar_folder("to-hangar-team", &server, server.port);
    let sink = Arc::new(Recorder::default());
    let link = HangarLink::start_with(Some(dir.path().to_path_buf()), sink.clone(), quick());
    thread::sleep(Duration::from_millis(300));
    assert_eq!(server.count("/events"), 0, "nothing wanted, nothing polled");
    sink.team_wanted.store(true, Ordering::SeqCst);
    assert!(eventually(Duration::from_secs(5), || server.long_polls() > 0));
    // The first run seen counts as a change: the team area may have shown "start Hangar".
    let first = sink.team_changed.load(Ordering::SeqCst);
    assert_eq!(first, 1);
    lock(&script.events).push_back(format!(
        r#"{{"version":1,"cursor":"{INSTANCE}-1","events":[{{"kind":"team-changed"}}]}}"#
    ));
    assert!(eventually(Duration::from_secs(5), || sink
        .team_changed
        .load(Ordering::SeqCst)
        == 2));
    // Hangar starts anew: another instance after a reset.
    *lock(&script.instance) = NEXT_INSTANCE.to_owned();
    lock(&script.events).push_back(r#"{"version":1,"reset":true}"#.to_owned());
    assert!(eventually(Duration::from_secs(5), || sink
        .team_changed
        .load(Ordering::SeqCst)
        == 3));
    // The same run drops the cursor: a `team-changed` may be lost with it, so it counts once.
    lock(&script.events).push_back(r#"{"version":1,"reset":true}"#.to_owned());
    assert!(eventually(Duration::from_secs(5), || sink
        .team_changed
        .load(Ordering::SeqCst)
        == 4));
    // The first run and the new one are runs of their own (the person may differ); a
    // `team-changed` or a reset within one run is not.
    assert_eq!(sink.team_runs.load(Ordering::SeqCst), 2);
    // Hangar goes away: told once after the second failed poll.
    server.inner.gone.store(true, Ordering::SeqCst);
    assert!(eventually(Duration::from_secs(10), || sink
        .team_changed
        .load(Ordering::SeqCst)
        == 5));
    assert_eq!(sink.team_runs.load(Ordering::SeqCst), 3);
    thread::sleep(Duration::from_millis(900));
    assert_eq!(sink.team_changed.load(Ordering::SeqCst), 5);
    link.stop();
}

/// Hangar's poll without a cursor swallows what happens while it waits, so the worker's first
/// poll of a run only takes the cursor (`waitMs` 0), and takes it before it reads the sessions: a
/// `team-changed` right after the start reaches the sink, and so does one right after the poll
/// came back from an idle time.
#[test]
fn a_team_change_right_after_the_start_reaches_the_sink() {
    let script = Arc::new(Script::default());
    let server = FakeHangar::start(Mode::Honest, scripted(script.clone()));
    let dir = hangar_folder("to-hangar-team-start", &server, server.port);
    let sink = Arc::new(Recorder::default());
    let link = HangarLink::start_with(Some(dir.path().to_path_buf()), sink.clone(), quick());
    sink.team_wanted.store(true, Ordering::SeqCst);
    // The run was read and told: the cursor is known from here on.
    assert!(eventually(Duration::from_secs(5), || sink
        .team_changed
        .load(Ordering::SeqCst)
        == 1));
    lock(&script.events).push_back(format!(
        r#"{{"version":1,"cursor":"{INSTANCE}-1","events":[{{"kind":"team-changed"}}]}}"#
    ));
    assert!(
        eventually(Duration::from_secs(5), || sink
            .team_changed
            .load(Ordering::SeqCst)
            == 2),
        "a team change right after the start was lost"
    );
    // The cursorless poll does not wait and comes before the read of the sessions; every later
    // one carries the cursor.
    let seen: Vec<String> = server
        .seen()
        .into_iter()
        .map(|seen| seen.path)
        .take(3)
        .collect();
    assert_eq!(seen, ["/events", "/sessions", "/events"]);
    let polls = server.polls();
    assert!(polls[0]["cursor"].is_null());
    assert_eq!(polls[0]["waitMs"], 0);
    assert!(polls[1..].iter().all(|body| !body["cursor"].is_null()));
    assert!(polls[1..]
        .iter()
        .all(|body| body["waitMs"].as_u64() == Some(quick().wait_ms)));

    // Idle, then wanted again: a change right after the poll came back reaches the sink too.
    sink.team_wanted.store(false, Ordering::SeqCst);
    thread::sleep(Duration::from_millis(1200));
    let told = sink.team_changed.load(Ordering::SeqCst);
    sink.team_wanted.store(true, Ordering::SeqCst);
    // The first read of the same run after the idle time tells the sink once.
    assert!(eventually(Duration::from_secs(5), || sink
        .team_changed
        .load(Ordering::SeqCst)
        == told + 1));
    lock(&script.events).push_back(format!(
        r#"{{"version":1,"cursor":"{INSTANCE}-2","events":[{{"kind":"team-changed"}}]}}"#
    ));
    assert!(
        eventually(Duration::from_secs(5), || sink
            .team_changed
            .load(Ordering::SeqCst)
            == told + 2),
        "a team change right after an idle time was lost"
    );
    assert_eq!(sink.team_runs.load(Ordering::SeqCst), 1);
    link.stop();
}

/// After an idle time the cursor is gone, and a `team-changed` sent meanwhile with it (Hangar's
/// log moved on): the first read of the same run after the idle tells the team area once. A failed
/// poll drops the cursor too, so the first good read after it tells the team area once as well.
#[test]
fn the_first_poll_after_an_idle_time_tells_the_team_area_once() {
    let script = Arc::new(Script::default());
    let server = FakeHangar::start(Mode::Honest, scripted(script.clone()));
    let dir = hangar_folder("to-hangar-team-idle", &server, server.port);
    let sink = Arc::new(Recorder::default());
    let link = HangarLink::start_with(Some(dir.path().to_path_buf()), sink.clone(), quick());
    sink.team_wanted.store(true, Ordering::SeqCst);
    assert!(eventually(Duration::from_secs(5), || sink
        .team_changed
        .load(Ordering::SeqCst)
        == 1));
    // Hidden: the poll goes idle and drops its cursor.
    sink.team_wanted.store(false, Ordering::SeqCst);
    let polls = server.count("/events");
    assert!(eventually(Duration::from_secs(5), || {
        thread::sleep(Duration::from_millis(300));
        server.count("/events") == polls || server.count("/events") == polls + 1
    }));
    thread::sleep(Duration::from_millis(900));
    let sessions = server.count("/sessions");
    sink.team_wanted.store(true, Ordering::SeqCst);
    assert!(eventually(Duration::from_secs(5), || server
        .count("/sessions")
        > sessions));
    assert!(eventually(Duration::from_secs(5), || sink
        .team_changed
        .load(Ordering::SeqCst)
        == 2));
    // A failed poll (an answer that breaks the contract) of the same run: a `team-changed` may
    // have gone with its cursor, so the good read after it tells the team area once.
    let sessions = server.count("/sessions");
    lock(&script.events).push_back(r#"{"version":1}"#.to_owned());
    assert!(eventually(Duration::from_secs(5), || server
        .count("/sessions")
        > sessions));
    assert!(eventually(Duration::from_secs(5), || sink
        .team_changed
        .load(Ordering::SeqCst)
        == 3));
    thread::sleep(Duration::from_millis(600));
    assert_eq!(sink.team_changed.load(Ordering::SeqCst), 3);
    assert_eq!(sink.team_runs.load(Ordering::SeqCst), 1);
    link.stop();
}

/// The same run of Hangar away for one poll only (its connection closes unanswered: no proof,
/// fewer than `GONE_AFTER` misses): its cursor went with the failure, and a `team-changed` of
/// that moment with it, so the first good read after it tells the team area once; it is no new
/// run and no Hangar gone.
#[test]
fn a_moment_without_hangar_tells_the_team_area_once() {
    let script = Arc::new(Script::default());
    let server = FakeHangar::start(Mode::Honest, scripted(script.clone()));
    let dir = hangar_folder("to-hangar-team-moment", &server, server.port);
    let sink = Arc::new(Recorder::default());
    let link = HangarLink::start_with(Some(dir.path().to_path_buf()), sink.clone(), quick());
    sink.team_wanted.store(true, Ordering::SeqCst);
    assert!(eventually(Duration::from_secs(5), || sink
        .team_changed
        .load(Ordering::SeqCst)
        == 1));
    let sessions = server.count("/sessions");
    *lock(&server.inner.refuse) = 1;
    assert!(eventually(Duration::from_secs(5), || server
        .count("/sessions")
        > sessions));
    assert_eq!(*lock(&server.inner.refuse), 0);
    assert!(
        eventually(Duration::from_secs(5), || sink
            .team_changed
            .load(Ordering::SeqCst)
            == 2),
        "a team change of a moment without Hangar was lost"
    );
    thread::sleep(Duration::from_millis(600));
    assert_eq!(sink.team_changed.load(Ordering::SeqCst), 2);
    assert_eq!(sink.team_runs.load(Ordering::SeqCst), 1);
    link.stop();
}

/// A Hangar that keeps failing (here its `sessions` answer breaks the contract four times in a
/// row) causes no flood: no news while it fails, one pause of at least the failure pause after
/// each failure, and one `team_changed` once a read of the same run works again.
#[test]
fn a_failing_hangar_tells_the_team_area_once_when_it_answers_again() {
    let script = Arc::new(Script::default());
    let server = FakeHangar::start(Mode::Honest, scripted(script.clone()));
    let dir = hangar_folder("to-hangar-team-flaky", &server, server.port);
    let sink = Arc::new(Recorder::default());
    let link = HangarLink::start_with(Some(dir.path().to_path_buf()), sink.clone(), quick());
    sink.team_wanted.store(true, Ordering::SeqCst);
    assert!(eventually(Duration::from_secs(5), || sink
        .team_changed
        .load(Ordering::SeqCst)
        == 1));
    const FAILURES: usize = 4;
    let sessions = server.count("/sessions");
    let started = Instant::now();
    *lock(&script.broken_sessions) = FAILURES;
    // A failed poll ends the run: the next one reads the sessions again, which fail in turn.
    lock(&script.events).push_back(r#"{"version":1}"#.to_owned());
    assert!(eventually(Duration::from_secs(10), || server
        .count("/sessions")
        > sessions + FAILURES));
    // The first failure is the poll, each broken `sessions` answer one more, each followed by
    // the failure pause.
    let pause = quick().failure_pause;
    let failures = u32::try_from(FAILURES).unwrap();
    assert!(
        started.elapsed() >= pause * failures,
        "{:?}",
        started.elapsed()
    );
    assert!(eventually(Duration::from_secs(5), || sink
        .team_changed
        .load(Ordering::SeqCst)
        == 2));
    thread::sleep(Duration::from_millis(600));
    assert_eq!(sink.team_changed.load(Ordering::SeqCst), 2);
    assert_eq!(sink.team_runs.load(Ordering::SeqCst), 1);
    link.stop();
}

/// A Hangar whose active session can change: `sessions` names the active one's folder (`None`:
/// no session active), and `events` answers `sessions-changed` once queued, as the scripted one.
#[derive(Default)]
struct ActiveScript {
    active: Mutex<Option<String>>,
    changed: AtomicBool,
}

fn active_hangar(script: Arc<ActiveScript>) -> Box<Handler> {
    Box::new(move |path, body| match path {
        "/sessions" => {
            let active = lock(&script.active).clone();
            let mut sessions = vec![serde_json::json!({
                "id": 1, "title": "Other", "folder": folder(), "program": "claude",
                "kind": "agent", "state": "idle", "active": false
            })];
            if let Some(active) = active {
                sessions.push(serde_json::json!({
                    "id": 2, "title": "Shell", "folder": active, "program": "pwsh",
                    "kind": "shell", "state": "idle", "active": true
                }));
            }
            (
                200,
                serde_json::json!({ "version": 1, "instance": INSTANCE, "sessions": sessions })
                    .to_string(),
            )
        }
        "/events" => {
            let wait = body.get("waitMs").and_then(Value::as_u64).unwrap_or(0);
            let until = Instant::now() + Duration::from_millis(wait.min(500));
            let cursorless = body.get("cursor").is_none_or(Value::is_null);
            loop {
                if !cursorless && script.changed.swap(false, Ordering::SeqCst) {
                    return (
                        200,
                        r#"{"version":1,"cursor":"c-1","events":[{"kind":"sessions-changed"}]}"#
                            .to_owned(),
                    );
                }
                if Instant::now() >= until {
                    return (
                        200,
                        r#"{"version":1,"cursor":"c-0","events":[]}"#.to_owned(),
                    );
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        _ => (404, error("unknown-route")),
    })
}

fn project_folder(name: &str) -> String {
    if cfg!(windows) {
        format!(r"C:\work\{name}")
    } else {
        format!("/work/{name}")
    }
}

/// ADR 0028: a sticky note that shows only with its project keeps the poll running, and every
/// switch of Hangar's active session reaches the sink with its folder; a session in a refused
/// folder or none at all reaches it as unknown.
#[test]
fn the_active_folder_reaches_the_sink_while_a_sticky_note_follows_its_project() {
    let script = Arc::new(ActiveScript::default());
    *lock(&script.active) = Some(project_folder("atlas"));
    let server = FakeHangar::start(Mode::Honest, active_hangar(script.clone()));
    let dir = hangar_folder("to-hangar-active", &server, server.port);
    let sink = Arc::new(Recorder::default());
    let link = HangarLink::start_with(Some(dir.path().to_path_buf()), sink.clone(), quick());
    thread::sleep(Duration::from_millis(300));
    assert_eq!(server.count("/events"), 0, "no poll without a sticky note");
    assert!(lock(&sink.actives).is_empty());

    sink.project_wanted.store(true, Ordering::SeqCst);
    link.nudge();
    let atlas = Some(PathBuf::from(project_folder("atlas")));
    assert!(eventually(Duration::from_secs(5), || sink.last_active()
        == Some(atlas.clone())));

    *lock(&script.active) = Some(project_folder("shop"));
    script.changed.store(true, Ordering::SeqCst);
    let shop = Some(PathBuf::from(project_folder("shop")));
    assert!(eventually(Duration::from_secs(5), || sink.last_active()
        == Some(shop.clone())));

    // A folder Hangar Note refuses (relative here) counts as none: every sticky note shows.
    *lock(&script.active) = Some("relative/folder".into());
    script.changed.store(true, Ordering::SeqCst);
    assert!(eventually(Duration::from_secs(5), || sink.last_active() == Some(None)));
    assert_eq!(link.active_folder_now(), None);
    *lock(&script.active) = Some(project_folder("atlas"));
    thread::sleep(super::link::SESSIONS_PAUSE);
    assert_eq!(link.active_folder_now(), atlas);

    // No session active: unknown as well.
    script.changed.store(true, Ordering::SeqCst);
    assert!(eventually(Duration::from_secs(5), || sink.last_active()
        == Some(atlas.clone())));
    *lock(&script.active) = None;
    script.changed.store(true, Ordering::SeqCst);
    assert!(eventually(Duration::from_secs(5), || sink.last_active() == Some(None)));

    // At most one read of the sessions per round of the poll (each at least 250 ms) plus the
    // start of each run.
    let started = Instant::now();
    let before = server.count("/sessions");
    for _ in 0..10 {
        script.changed.store(true, Ordering::SeqCst);
        thread::sleep(Duration::from_millis(50));
    }
    thread::sleep(Duration::from_millis(300));
    let reads = server.count("/sessions") - before;
    let rounds = started.elapsed().as_millis() / 250 + 1;
    assert!(
        u128::try_from(reads).unwrap() <= rounds,
        "{reads} reads in {rounds} rounds"
    );

    sink.project_wanted.store(false, Ordering::SeqCst);
    thread::sleep(Duration::from_millis(1200));
    let polls = server.count("/events");
    thread::sleep(Duration::from_millis(800));
    assert_eq!(
        server.count("/events"),
        polls,
        "no poll once no sticky note follows"
    );
    link.stop();
}

/// ADR 0028, fail-open: a Hangar that stops answering is told as no active folder after two
/// failed polls, so the hidden sticky notes show again.
#[test]
fn a_hangar_that_went_away_leaves_no_active_folder() {
    let script = Arc::new(ActiveScript::default());
    *lock(&script.active) = Some(project_folder("atlas"));
    let server = FakeHangar::start(Mode::Honest, active_hangar(script));
    let dir = hangar_folder("to-hangar-active-gone", &server, server.port);
    let sink = Arc::new(Recorder::default());
    sink.project_wanted.store(true, Ordering::SeqCst);
    let link = HangarLink::start_with(Some(dir.path().to_path_buf()), sink.clone(), quick());
    let atlas = Some(PathBuf::from(project_folder("atlas")));
    assert!(eventually(Duration::from_secs(5), || sink.last_active()
        == Some(atlas.clone())));
    server.inner.gone.store(true, Ordering::SeqCst);
    assert!(eventually(Duration::from_secs(8), || sink.last_active() == Some(None)));
    link.stop();
}

/// The active folder is the one session marked `active`, shells included; its folder only when it
/// passed the check.
#[test]
fn the_active_folder_is_the_active_session_s() {
    use super::client::{Session, SessionKind};
    use super::link::active_folder;
    let session = |id, active, folder: Option<&str>| Session {
        id,
        title: String::new(),
        folder: folder.map(PathBuf::from),
        program: String::new(),
        kind: SessionKind::Shell,
        state: SessionState::Idle,
        active,
    };
    let atlas = project_folder("atlas");
    assert_eq!(active_folder(&[]), None);
    assert_eq!(
        active_folder(&[
            session(1, false, Some(folder())),
            session(2, true, Some(&atlas))
        ]),
        Some(PathBuf::from(&atlas))
    );
    assert_eq!(active_folder(&[session(1, false, Some(&atlas))]), None);
    assert_eq!(active_folder(&[session(2, true, None)]), None);
}
