//! The chat against a server in this test that plays Hangar's chat routes over real loopback
//! sockets. No real Hangar is touched; test folders lie under `tests/.tmp/`.

use std::collections::VecDeque;
use std::io::Write as _;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use zeroize::Zeroizing;

use super::*;
use crate::channel::http::{self, WipingReader};
use crate::channel::{self, proof, EndpointFile};
use crate::test_support::TempDir;

const NOTE: &str = "# Friday\n\nSend the offer, book a room.\n";

#[derive(Default)]
struct State {
    models: Value,
    /// Answers of `chat/next`, in order.
    pieces: VecDeque<(u16, Value)>,
    /// What `chat/start` answers instead of a run.
    refuse_start: Option<(u16, Value)>,
    /// Paths whose requests are read and then left without an answer.
    mute: Vec<String>,
    seen: Vec<(String, Value)>,
    /// Paths whose next answer waits for the test.
    holds: Vec<(String, mpsc::Receiver<()>)>,
}

struct Fake {
    state: Arc<Mutex<State>>,
    dir: TempDir,
}

fn serve(stream: &TcpStream, token: &str, state: &Mutex<State>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut reader = WipingReader::new(stream);
    let key = proof::key_with_label(proof::APP_KEY_LABEL, token);
    let mut writer = stream;
    for turn in 0..2 {
        let Ok(head) = http::read_head(&mut reader) else {
            return;
        };
        let nonce = head.nonce.clone().unwrap_or_default();
        let (status, body) = if head.path == channel::HELLO_PATH {
            (200, json!({ "version": 1 }))
        } else {
            let Ok(bytes) = http::read_body(&mut reader, head.content_length, 4 * 1024 * 1024)
            else {
                return;
            };
            let request: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            let hold = {
                let mut state = lock(state);
                state.seen.push((head.path.clone(), request));
                let at = state.holds.iter().position(|(path, _)| *path == head.path);
                at.map(|at| state.holds.remove(at).1)
            };
            if let Some(hold) = hold {
                let _ = hold.recv_timeout(Duration::from_secs(10));
            }
            let mut state = lock(state);
            if state.mute.contains(&head.path) {
                return;
            }
            match head.path.as_str() {
                "/chat/models" => (200, state.models.clone()),
                "/chat/start" => state
                    .refuse_start
                    .clone()
                    .unwrap_or((200, json!({ "version": 1, "run": "ab12" }))),
                "/chat/next" => state
                    .pieces
                    .pop_front()
                    .unwrap_or((404, json!({ "version": 1, "error": "unknown-run" }))),
                "/chat/cancel" => (200, json!({ "version": 1, "ok": true })),
                _ => (404, json!({ "version": 1, "error": "unknown-route" })),
            }
        };
        let body = body.to_string();
        let proof = proof::proof(&key, &nonce, &head.path, status, body.as_bytes());
        let keep = head.path == channel::HELLO_PATH && turn == 0;
        let _ = write!(
            writer,
            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             {}: {proof}\r\nConnection: {}\r\n\r\n{body}",
            body.len(),
            proof::PROOF_HEADER,
            if keep { "keep-alive" } else { "close" }
        );
        if !keep {
            return;
        }
    }
}

fn model(id: &str, place: &str, network: bool) -> Value {
    json!({ "id": id, "name": "qwen3:8b", "source": "Ollama", "place": place,
        "network": network, "fit": "good", "target": format!("t-{id}") })
}

fn models(list: &[Value]) -> Value {
    json!({ "version": 1, "models": list, "complete": true })
}

impl Fake {
    fn new() -> Self {
        let dir = TempDir::new("note-chat");
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let token = (*channel::new_token().unwrap()).clone();
        let endpoint = EndpointFile {
            version: 1,
            port: listener.local_addr().unwrap().port(),
            pid: 4242,
            token: Zeroizing::new(token.clone()),
            team_token: channel::new_token().unwrap(),
        };
        channel::write_endpoint(dir.path(), &endpoint).unwrap();
        let state = Arc::new(Mutex::new(State {
            models: models(&[
                model("here", "local", false),
                model("away", "local", true),
                model("cloud", "cloud", false),
            ]),
            ..State::default()
        }));
        let serving = Arc::clone(&state);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (state, token) = (Arc::clone(&serving), token.clone());
                thread::spawn(move || serve(&stream, &token, &state));
            }
        });
        Self { state, dir }
    }

    fn chat(&self) -> NoteChat {
        NoteChat::new(Some(self.dir.path().to_path_buf()), self.dir.path())
    }

    fn piece(&self, cursor: &str, text: &str, reason: Option<&str>) {
        let mut body =
            json!({ "version": 1, "cursor": cursor, "text": text, "done": reason.is_some() });
        if let Some(reason) = reason {
            body["reason"] = reason.into();
        }
        lock(&self.state).pieces.push_back((200, body));
    }

    fn hold(&self, path: &str) -> mpsc::Sender<()> {
        let (release, held) = mpsc::channel();
        lock(&self.state).holds.push((path.to_owned(), held));
        release
    }

    fn arrived(&self, path: &str, times: usize) {
        for _ in 0..500 {
            if self.sent(path).len() >= times {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("{path} never came");
    }

    fn paths(&self) -> Vec<String> {
        lock(&self.state)
            .seen
            .iter()
            .map(|(p, _)| p.clone())
            .collect()
    }

    fn sent(&self, path: &str) -> Vec<Value> {
        lock(&self.state)
            .seen
            .iter()
            .filter(|(p, _)| p == path)
            .map(|(_, body)| body.clone())
            .collect()
    }
}

fn source(shared: bool) -> Source {
    Source {
        saved: Zeroizing::new(NOTE.replace('\n', "\r\n")),
        shared,
    }
}

fn ask(model: &str) -> Ask {
    Ask {
        text: NOTE.to_owned(),
        selection: None,
        model: model.to_owned(),
        target: format!("t-{model}"),
        question: "Make a task list".to_owned(),
        history: Vec::new(),
        draft: None,
    }
}

fn done(view: NextView) -> (EndView, String, Option<String>, bool) {
    match view {
        NextView::Done {
            end,
            reply,
            text,
            incomplete,
            ..
        } => (end, reply, text, incomplete),
        other => panic!("not done: {other:?}"),
    }
}

#[test]
fn a_run_streams_into_a_proposal_and_remembers_the_model() {
    let fake = Fake::new();
    let chat = fake.chat();
    assert_eq!(
        chat.start("hub", 1, &source(false), &ask("here")),
        StartView::Started
    );
    let started = &fake.sent("/chat/start")[0];
    assert_eq!(started["model"], "here");
    let last = started["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert!(last["content"].as_str().unwrap().contains("Send the offer"));

    fake.piece("1", "<note>\n# Friday\n\n- [ ] Send", None);
    match chat.next("hub", 1) {
        NextView::Writing { text, .. } => {
            assert_eq!(text.unwrap(), "# Friday\n\n- [ ] Send\n");
        }
        other => panic!("{other:?}"),
    }
    fake.piece("2", " the offer\n</note>\nDone.", Some("finished"));
    let (end, reply, text, incomplete) = done(chat.next("hub", 1));
    assert_eq!(end, EndView::Finished);
    assert_eq!(reply, "Done.");
    assert_eq!(text.unwrap(), "# Friday\n\n- [ ] Send the offer\n");
    assert!(!incomplete);
    assert_eq!(fake.sent("/chat/next")[1]["cursor"], "1");
    assert!(matches!(chat.next("hub", 1), NextView::Gone));
    match chat.models() {
        ModelsView::Ok { chosen, .. } => assert_eq!(chosen.as_deref(), Some("here")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_follow_up_refines_the_draft_and_compares_with_the_note() {
    let fake = Fake::new();
    let chat = fake.chat();
    let mut again = ask("here");
    again.draft = Some("- [ ] drafted\n".to_owned());
    chat.start("hub", 1, &source(false), &again);
    let sent = fake.sent("/chat/start")[0]["messages"].to_string();
    assert!(sent.contains("drafted") && !sent.contains("book a room"));
    fake.piece("1", "<note>\n- [ ] refined\n</note>", Some("finished"));
    let (_, _, text, _) = done(chat.next("hub", 1));
    assert_eq!(text.unwrap(), "- [ ] refined\n");
}

#[test]
fn added_fields_of_the_list_are_read_tolerantly() {
    let fake = Fake::new();
    let mut added = model("here", "local", false);
    added["lengthChecked"] = false.into();
    let mut list = models(&[added, model("old", "local", false)]);
    list["truncated"] = true.into();
    lock(&fake.state).models = list;
    match fake.chat().models() {
        ModelsView::Ok {
            models, truncated, ..
        } => {
            assert!(truncated);
            assert!(!models[0].length_checked);
            // Absent counts as not checked.
            assert!(!models[1].length_checked);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn half_a_text_is_never_proposed() {
    for (raw, reason) in [
        ("<note>\nhalf", "length"),
        ("<note>\nall\n</note>", "length"),
        ("<note>\nhalf", "finished"),
        ("<note>\nhalf", "cancelled"),
    ] {
        let fake = Fake::new();
        let chat = fake.chat();
        chat.start("hub", 1, &source(false), &ask("here"));
        fake.piece("1", raw, Some(reason));
        let (_, _, text, incomplete) = done(chat.next("hub", 1));
        assert_eq!(text, None, "{raw} {reason}");
        assert_eq!(incomplete, reason == "finished");
    }
}

/// The server behind a model moved to another computer: its id stays, so place and network are
/// read right before every send.
#[test]
fn a_model_that_moved_to_the_network_gets_nothing_without_consent() {
    let fake = Fake::new();
    let chat = fake.chat();
    lock(&fake.state).models = models(&[model("here", "local", false)]);
    assert!(matches!(chat.models(), ModelsView::Ok { .. }));
    let mut moved = model("here", "local", true);
    moved["target"] = "t-far".into();
    lock(&fake.state).models = models(&[moved]);
    assert_eq!(
        chat.start("hub", 1, &source(false), &ask("here")),
        StartView::ModelChanged
    );
    let mut there = ask("here");
    there.target = "t-far".into();
    assert_eq!(
        chat.start("hub", 1, &source(false), &there),
        StartView::Consent {
            key: "network:Ollama:t-far".into(),
            source: "Ollama".into(),
            network: true
        }
    );
    assert!(!fake.paths().contains(&"/chat/start".to_owned()));
    assert!(
        chat.consent("w", "network:Ollama:t-far").is_err(),
        "asked elsewhere"
    );
    chat.consent("hub", "network:Ollama:t-far").unwrap();
    assert!(chat.consent("hub", "network:Ollama:t-far").is_err(), "once");
    assert_eq!(
        chat.start("hub", 1, &source(false), &there),
        StartView::Started
    );
}

#[test]
fn a_cloud_model_needs_consent_once_per_provider() {
    let fake = Fake::new();
    let chat = fake.chat();
    assert!(matches!(
        chat.start("hub", 1, &source(false), &ask("cloud")),
        StartView::Consent { network: false, .. }
    ));
    assert!(fake.sent("/chat/start").is_empty());
    chat.prefs.consent("cloud:Ollama").unwrap();
    assert_eq!(
        chat.start("hub", 1, &source(false), &ask("cloud")),
        StartView::Started
    );
    // Another window, another chat over the same file.
    assert_eq!(
        fake.chat().start("w", 1, &source(false), &ask("cloud")),
        StartView::Started
    );
}

#[test]
fn a_shared_note_goes_to_this_computer_only() {
    let fake = Fake::new();
    let chat = fake.chat();
    chat.prefs.consent("cloud:Ollama").unwrap();
    chat.prefs.consent("network:Ollama").unwrap();
    for id in ["away", "cloud"] {
        assert_eq!(
            chat.start("hub", 1, &source(true), &ask(id)),
            StartView::LocalOnly
        );
    }
    assert!(fake.sent("/chat/start").is_empty());
    assert_eq!(
        chat.start("hub", 1, &source(true), &ask("here")),
        StartView::Started
    );
}

#[test]
fn nothing_is_sent_for_a_text_that_is_not_the_saved_one() {
    let fake = Fake::new();
    let mut other = ask("here");
    other.text.push_str("typed");
    assert_eq!(
        fake.chat().start("hub", 1, &source(false), &other),
        StartView::Changed
    );
    assert!(fake.paths().is_empty());
}

#[test]
fn a_selection_replaces_only_its_part() {
    let fake = Fake::new();
    let chat = fake.chat();
    let mut part = ask("here");
    let from = NOTE.find("Send").unwrap();
    part.selection = Some((from, from + "Send the offer".len()));
    chat.start("hub", 1, &source(false), &part);
    fake.piece(
        "1",
        "<selection>\nMail the offer\n</selection>",
        Some("finished"),
    );
    let (_, _, text, _) = done(chat.next("hub", 1));
    assert_eq!(
        text.unwrap(),
        NOTE.replace("Send the offer", "Mail the offer")
    );

    // The whole note although a part was asked: only with everything around the part.
    chat.start("hub", 1, &source(false), &part);
    fake.piece("2", "<note>\nMail\n</note>", Some("finished"));
    let (_, reply, text, _) = done(chat.next("hub", 1));
    assert_eq!((text, reply.as_str()), (None, "Mail"));
}

#[test]
fn positions_count_as_the_editor_counts() {
    assert_eq!(byte_at("a\u{1F600}b", 3), Some(5));
    assert_eq!(byte_at("a\u{1F600}b", 2), None);
    assert_eq!(byte_at("ab", 2), Some(2));
    assert_eq!(byte_at("ab", 3), None);
}

#[test]
fn a_busy_hangar_is_told_and_never_retried() {
    let fake = Fake::new();
    lock(&fake.state).refuse_start = Some((
        503,
        json!({ "version": 1, "error": "busy", "retryMs": 120_000 }),
    ));
    assert_eq!(
        fake.chat().start("hub", 1, &source(false), &ask("here")),
        StartView::Busy {
            retry_ms: Some(120_000)
        }
    );
    assert_eq!(fake.sent("/chat/start").len(), 1);
}

#[test]
fn an_old_or_missing_hangar_is_named() {
    let fake = Fake::new();
    lock(&fake.state).refuse_start = Some((404, json!({ "version": 1, "error": "unknown-route" })));
    assert_eq!(
        fake.chat().start("hub", 1, &source(false), &ask("here")),
        StartView::Unavailable {
            reason: Unavailable::Outdated
        }
    );
    let dir = TempDir::new("note-chat-none");
    let chat = NoteChat::new(Some(dir.path().to_path_buf()), dir.path());
    assert!(matches!(
        chat.models(),
        ModelsView::Unavailable {
            reason: Unavailable::NotInstalled
        }
    ));
}

#[test]
fn cancel_ends_the_run_and_a_lost_run_is_named() {
    let fake = Fake::new();
    let chat = fake.chat();
    chat.start("hub", 1, &source(false), &ask("here"));
    chat.cancel("hub", 1);
    assert_eq!(fake.sent("/chat/cancel")[0]["run"], "ab12");
    assert!(matches!(chat.next("hub", 1), NextView::Gone));
    chat.start("hub", 2, &source(false), &ask("here"));
    // Hangar knows the run no more (it restarted).
    assert!(matches!(chat.next("hub", 2), NextView::Lost));
    assert!(!chat.running("hub"));
}

#[test]
fn a_name_from_a_foreign_server_is_cleaned() {
    let long = format!("a\u{202E}\u{200B}b\u{7}{}", "c".repeat(500));
    let body = json!({ "version": 1, "complete": true, "models": [
        { "id": "x", "name": long, "source": "Ollama", "place": "local", "network": false, "target": "t" }]});
    let parsed = crate::to_hangar::chat::parse_models(body.to_string().as_bytes()).unwrap();
    assert!(parsed.models[0].name.starts_with("abc"));
    assert!(parsed.models[0].name.chars().count() <= 100);
}

/// Runs `meanwhile` while the start of mark 1 waits for `path`; returns what that start said.
fn held_start(path: &str, meanwhile: impl FnOnce(&NoteChat)) -> (Fake, StartView) {
    let fake = Fake::new();
    let chat = fake.chat();
    let release = fake.hold(path);
    let view = thread::scope(|scope| {
        let first = scope.spawn(|| chat.start("hub", 1, &source(false), &ask("here")));
        fake.arrived(path, 1);
        meanwhile(&chat);
        release.send(()).unwrap();
        first.join().unwrap()
    });
    (fake, view)
}

#[test]
fn a_stop_before_the_run_is_entered_sends_nothing() {
    let (fake, view) = held_start("/chat/models", |chat| chat.cancel("hub", 1));
    assert_eq!(view, StartView::Cancelled);
    assert!(fake.sent("/chat/start").is_empty());
}

#[test]
fn a_window_that_is_gone_gets_no_run() {
    let (fake, view) = held_start("/chat/models", |chat| {
        chat.close("hub");
    });
    assert_eq!(view, StartView::Cancelled);
    assert!(fake.sent("/chat/start").is_empty());
}

#[test]
fn a_stop_while_hangar_starts_cancels_that_run() {
    let (fake, view) = held_start("/chat/start", |chat| chat.cancel("hub", 1));
    assert_eq!(view, StartView::Cancelled);
    assert_eq!(fake.sent("/chat/cancel")[0]["run"], "ab12");
}

#[test]
fn a_window_opened_again_under_the_same_name_counts_on() {
    let fake = Fake::new();
    let chat = fake.chat();
    assert!(chat.close("hub").is_none());
    assert_eq!(
        chat.start("hub", u64::MAX, &source(false), &ask("here")),
        StartView::Started
    );
    let ended = chat.close("hub").unwrap();
    chat.end(ended);
    assert_eq!(fake.sent("/chat/cancel")[0]["run"], "ab12");
}

#[test]
fn a_window_opened_again_counts_from_anywhere_and_the_old_one_gets_nothing() {
    let fake = Fake::new();
    let chat = fake.chat();
    let old = chat.ticket("hub");
    assert_eq!(
        chat.start("hub", 9_000, &source(false), &ask("here")),
        StartView::Started
    );
    assert!(chat.close("hub").is_some());
    // What the gone window had still on the way.
    assert_eq!(
        chat.start_with("hub", old, 9_001, &source(false), &ask("here")),
        StartView::Cancelled
    );
    // The clock went back: the new window's marks are lower.
    assert_eq!(
        chat.start("hub", 5, &source(false), &ask("here")),
        StartView::Started
    );
    assert_eq!(fake.sent("/chat/start").len(), 2);
}

#[test]
fn only_a_start_that_went_out_can_be_unconfirmed() {
    let fake = Fake::new();
    let chat = fake.chat();
    lock(&fake.state).mute = vec!["/chat/models".to_owned()];
    assert_eq!(
        chat.start("hub", 1, &source(false), &ask("here")),
        StartView::Unavailable {
            reason: Unavailable::Busy
        }
    );
    assert!(fake.sent("/chat/start").is_empty());
    lock(&fake.state).mute = vec!["/chat/start".to_owned()];
    assert_eq!(
        chat.start("hub", 2, &source(false), &ask("here")),
        StartView::NotDelivered
    );
    assert_eq!(fake.sent("/chat/start").len(), 1);
}

#[test]
fn a_reset_consent_is_asked_again() {
    let fake = Fake::new();
    let chat = fake.chat();
    chat.prefs.consent("cloud:Ollama").unwrap();
    chat.reset_consents().unwrap();
    assert!(matches!(
        chat.start("hub", 1, &source(false), &ask("cloud")),
        StartView::Consent { .. }
    ));
}

#[test]
fn the_later_of_two_starts_wins_in_either_order() {
    // The later one overtakes the earlier one.
    let (fake, view) = held_start("/chat/models", |chat| {
        assert_eq!(
            chat.start("hub", 2, &source(false), &ask("here")),
            StartView::Started
        );
    });
    assert_eq!(view, StartView::Cancelled);
    assert_eq!(fake.sent("/chat/start").len(), 1);
    // The earlier one arrives after the later one.
    let fake = Fake::new();
    let chat = fake.chat();
    chat.start("hub", 5, &source(false), &ask("here"));
    assert_eq!(
        chat.start("hub", 4, &source(false), &ask("here")),
        StartView::Cancelled
    );
    assert!(chat.running("hub"));
    // Poll and stop of an earlier mark leave the run alone.
    assert!(matches!(chat.next("hub", 4), NextView::Gone));
    chat.cancel("hub", 4);
    assert!(chat.running("hub") && fake.sent("/chat/cancel").is_empty());
}

#[test]
fn the_displayed_destination_must_still_be_the_models() {
    let fake = Fake::new();
    let chat = fake.chat();
    assert_eq!(
        chat.start("hub", 1, &source(false), &ask("here")),
        StartView::Started
    );
    assert_eq!(fake.sent("/chat/start")[0]["target"], "t-here");
    lock(&fake.state).refuse_start =
        Some((409, json!({ "version": 1, "error": "target-changed" })));
    assert_eq!(
        chat.start("hub", 2, &source(false), &ask("here")),
        StartView::ModelChanged
    );
    let body = json!({ "version": 1, "complete": true, "models": [
        { "id": "x", "name": "n", "source": "Ollama", "place": "local", "network": false }]});
    assert_eq!(
        crate::to_hangar::chat::parse_models(body.to_string().as_bytes()),
        Err(ChatError::Outdated)
    );
}

#[test]
fn a_run_that_brings_nothing_says_why() {
    let too_big = format!("<note>\n{}\n</note>", "x".repeat(MAX_NOTE_BYTES + 1));
    for (raw, why) in [
        (String::new(), Nothing::Empty),
        ("<think>hm</think>".to_owned(), Nothing::ThinkingOnly),
        ("<think>never ends".to_owned(), Nothing::ThinkingOnly),
        ("<note>\n</note>".to_owned(), Nothing::EmptyNote),
        (too_big, Nothing::TooBig),
    ] {
        let fake = Fake::new();
        let chat = fake.chat();
        chat.start("hub", 1, &source(false), &ask("here"));
        for (index, piece) in raw.as_bytes().chunks(60_000).enumerate() {
            let piece = std::str::from_utf8(piece).unwrap();
            fake.piece(&index.to_string(), piece, None);
        }
        fake.piece("end", "", Some("finished"));
        let view = loop {
            match chat.next("hub", 1) {
                NextView::Writing { .. } => {}
                view => break view,
            }
        };
        match view {
            NextView::Done {
                nothing,
                text,
                reply,
                ..
            } => {
                assert_eq!((nothing, text), (Some(why), None));
                assert!(reply.len() < 1000);
            }
            other => panic!("{other:?}"),
        }
    }
}
