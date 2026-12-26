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

use super::ask::{AskInput, PrepareView, Preview};
use super::*;
use crate::channel::http::{self, WipingReader};
use crate::channel::{self, proof, EndpointFile};
use crate::note_ask::{Gathered, Passage, Source as NoteSource};
use crate::test_support::TempDir;
use crate::to_hangar::chat::{
    parse_catalog, parse_models, ChatModels, MAX_CATALOG_BYTES, MAX_MODELS, MAX_PROVIDERS,
};

const NOTE: &str = "# Friday\n\nSend the offer, book a room.\n";

#[derive(Default)]
struct State {
    models: Value,
    /// What `chat/catalog` answers; `None` is a Hangar without that route.
    catalog: Option<(u16, Value)>,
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
                "/chat/catalog" => state
                    .catalog
                    .clone()
                    .unwrap_or((404, json!({ "version": 1, "error": "unknown-route" }))),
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
        effort: None,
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
    let long = format!(
        "a\u{202E}\u{200B}\u{034F}\u{180B}\u{2065}\u{200D}\u{FE0F}b\u{7}{}",
        "c".repeat(500)
    );
    let body = json!({ "version": 1, "complete": true, "models": [
        { "id": "x", "name": long, "source": "Ollama", "place": "local", "network": false, "target": "t" }]});
    let parsed = parse_models(body.to_string().as_bytes()).unwrap();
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
    let asks = |mark| {
        matches!(
            chat.start("hub", mark, &source(false), &ask("cloud")),
            StartView::Consent { .. }
        )
    };
    chat.prefs.consent("cloud:Ollama").unwrap();
    chat.reset_consents().unwrap();
    assert!(asks(1));
    // Agreed, but the start never came.
    chat.consent("hub", "cloud:Ollama").unwrap();
    chat.reset_consents().unwrap();
    assert!(asks(2));
    // Asked before the reset, answered after it.
    chat.reset_consents().unwrap();
    assert!(chat.consent("hub", "cloud:Ollama").is_err());
    assert!(asks(3));
    assert!(fake.sent("/chat/start").is_empty());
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
        parse_models(body.to_string().as_bytes()),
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

fn provider(id: &str, place: &str, state: &str) -> Value {
    json!({ "id": id, "name": id, "place": place, "state": state })
}

/// A model of `chat/catalog` at a provider of the same place.
fn offered(id: &str, place: &str, efforts: &[&str]) -> Value {
    let mut entry = model(id, place, false);
    entry["provider"] = place.into();
    entry["recommended"] = true.into();
    entry["efforts"] = json!(efforts);
    entry
}

fn catalog(models: &[Value]) -> Value {
    let mut cloud = provider("cloud", "cloud", "signIn");
    // The source of every model here (`model`).
    cloud["name"] = "Ollama".into();
    json!({ "version": 1, "complete": true, "truncated": false, "models": models,
        "providers": [provider("local", "local", "ready"), cloud] })
}

fn parsed(catalog: &Value) -> Result<ChatModels, ChatError> {
    parse_catalog(catalog.to_string().as_bytes())
}

fn with_effort(model: &str, effort: Option<Effort>) -> Ask {
    let mut ask = ask(model);
    ask.effort = effort;
    ask
}

/// The JSON a window gets.
fn shown_view(chat: &NoteChat) -> Value {
    serde_json::to_value(chat.models()).unwrap()
}

#[test]
fn the_catalog_reaches_the_window_in_the_agreed_form() {
    let fake = Fake::new();
    let mut first = offered("a", "local", &["low", "high", "max"]);
    first["defaultEffort"] = "high".into();
    let mut second = offered("b", "cloud", &["medium"]);
    second["recommended"] = false.into();
    let mut list = catalog(&[first, second]);
    list["truncated"] = true.into();
    lock(&fake.state).catalog = Some((200, list));
    let view = shown_view(&fake.chat());
    assert_eq!(view["status"], "ok");
    assert_eq!(view["truncated"], true);
    assert_eq!(view["efforts"], json!({}));
    assert_eq!(
        view["providers"][1],
        json!({ "id": "cloud", "name": "Ollama", "place": "cloud", "state": "signIn" })
    );
    let models = &view["models"];
    assert_eq!(models[0]["provider"], "local");
    assert_eq!(models[0]["recommended"], true);
    assert_eq!(models[0]["efforts"], json!(["low", "high", "max"]));
    assert_eq!(models[0]["defaultEffort"], "high");
    assert_eq!(models[1]["recommended"], false);
    assert_eq!(models[1]["efforts"], json!(["medium"]));
    assert!(models[1].get("defaultEffort").is_none());
    assert_eq!(fake.paths(), ["/chat/catalog"]);
}

#[test]
fn every_state_of_a_provider_is_known() {
    for state in [
        "ready",
        "checking",
        "notRunning",
        "signIn",
        "notInstalled",
        "unsupported",
    ] {
        let mut list = catalog(&[]);
        list["providers"][0]["state"] = state.into();
        let read = parsed(&list).unwrap();
        assert_eq!(
            serde_json::to_value(read.providers[0].state).unwrap(),
            state
        );
    }
}

#[test]
fn levels_have_gaps_and_unknown_ones_are_left_out() {
    let all = ["low", "medium", "high", "xhigh", "max"];
    for (raw, kept) in [
        (all.as_slice(), all.as_slice()),
        (&["low", "high", "max"], &["low", "high", "max"]),
        (&["xhigh"], &["xhigh"]),
        (&["none", "minimal", "low", "ultra"], &["low"]),
        (&["max", "low", "low"], &["low", "max"]),
        (&["ultra"], &[]),
    ] {
        let read = parsed(&catalog(&[offered("a", "local", raw)])).unwrap();
        assert_eq!(
            serde_json::to_value(&read.models[0].efforts).unwrap(),
            json!(kept)
        );
        assert_eq!(read.models[0].default_effort, None);
    }
    // Absent levels are none, and an unknown default is no default.
    let mut entry = offered("a", "local", &["low"]);
    entry["defaultEffort"] = "minimal".into();
    let mut without = offered("b", "local", &[]);
    without.as_object_mut().unwrap().remove("efforts");
    let read = parsed(&catalog(&[entry, without])).unwrap();
    assert_eq!(read.models[0].default_effort, None);
    assert!(read.models[1].efforts.is_empty());
}

#[test]
fn a_catalog_outside_the_contract_is_refused() {
    let good = catalog(&[offered("a", "local", &["low"])]);
    assert!(parsed(&good).is_ok());
    let long = "p".repeat(33);
    for (at, value) in [
        ("/version", json!(2)),
        ("/complete", Value::Null),
        ("/providers", Value::Null),
        ("/providers/0/state", json!("sleeping")),
        ("/providers/0/place", json!("moon")),
        ("/providers/0/name", json!("\u{200B}")),
        ("/providers/0/id", json!(long)),
        ("/providers/0/id", json!("lo cal")),
        ("/providers/0/id", json!("")),
        // The same id twice.
        ("/providers/1/id", json!("local")),
        ("/models/0/provider", json!("gone")),
        ("/models/0/provider", Value::Null),
        // A provider of another place would hide where a text goes.
        ("/models/0/provider", json!("cloud")),
        ("/models/0/recommended", json!("yes")),
        ("/models/0/efforts", json!("low")),
        ("/models/0/efforts", json!([1])),
        ("/models/0/defaultEffort", json!("max")),
        ("/models/0/defaultEffort", json!(1)),
        ("/models/0/target", json!("")),
        ("/models/0/place", json!("moon")),
    ] {
        let mut broken = good.clone();
        let (parent, field) = at.rsplit_once('/').unwrap();
        broken.pointer_mut(parent).unwrap()[field] = value;
        assert_eq!(parsed(&broken), Err(ChatError::Refused), "{at}");
    }
    let mut no_target = good.clone();
    no_target["models"][0]
        .as_object_mut()
        .unwrap()
        .remove("target");
    assert_eq!(parsed(&no_target), Err(ChatError::Refused));
    let twice = catalog(&[offered("a", "local", &[]), offered("a", "local", &[])]);
    assert_eq!(parsed(&twice), Err(ChatError::Refused));
    let mut many = good.clone();
    many["providers"] = (0..=MAX_PROVIDERS)
        .map(|n| provider(&format!("p{n}"), "local", "ready"))
        .collect();
    many["models"] = json!([]);
    assert_eq!(parsed(&many), Err(ChatError::Refused));
    assert_eq!(parse_catalog(b"{"), Err(ChatError::Refused));
}

#[test]
fn a_catalog_holds_at_most_500_models() {
    let list = |count: usize| -> Vec<Value> {
        (0..count)
            .map(|n| offered(&format!("m{n}"), "local", &["low"]))
            .collect()
    };
    let mut full = catalog(&list(MAX_MODELS));
    full["truncated"] = true.into();
    let read = parsed(&full).unwrap();
    assert!(read.truncated);
    assert_eq!(read.models.len(), MAX_MODELS);
    assert_eq!(
        parsed(&catalog(&list(MAX_MODELS + 1))),
        Err(ChatError::Refused)
    );
}

/// `value` with an unknown field that makes its JSON exactly `bytes` long.
fn padded(mut value: Value, bytes: usize) -> Value {
    value["pad"] = "".into();
    let missing = bytes - value.to_string().len();
    value["pad"] = "x".repeat(missing).into();
    value
}

#[test]
fn only_the_catalog_has_its_own_size_limit() {
    let fake = Fake::new();
    let chat = fake.chat();
    let good = catalog(&[offered("here", "local", &[])]);
    lock(&fake.state).catalog = Some((200, padded(good.clone(), MAX_CATALOG_BYTES)));
    assert!(matches!(chat.models(), ModelsView::Ok { .. }));
    lock(&fake.state).catalog = Some((200, padded(good, MAX_CATALOG_BYTES + 1)));
    assert!(matches!(
        chat.models(),
        ModelsView::Unavailable {
            reason: Unavailable::Refused
        }
    ));
    assert!(fake.sent("/chat/models").is_empty());
    // The older route keeps the limit of the channel.
    let old = padded(
        models(&[model("here", "local", false)]),
        2 * MAX_CATALOG_BYTES,
    );
    {
        let mut state = lock(&fake.state);
        state.catalog = None;
        state.models = old;
    }
    assert!(matches!(chat.models(), ModelsView::Ok { .. }));
}

#[test]
fn a_hangar_without_the_catalog_is_asked_the_old_way_each_time() {
    let fake = Fake::new();
    let chat = fake.chat();
    let mut other = model("x", "cloud", false);
    other["source"] = "Google: Gemini".into();
    lock(&fake.state).models = models(&[
        model("here", "local", false),
        model("away", "local", true),
        model("cloud", "cloud", false),
        other,
    ]);
    let view = shown_view(&chat);
    assert_eq!(
        view["providers"],
        json!([
            { "id": "ollama", "name": "Ollama", "place": "local", "state": "ready" },
            { "id": "ollama-2", "name": "Ollama", "place": "cloud", "state": "ready" },
            { "id": "google--gemini", "name": "Google: Gemini", "place": "cloud", "state": "ready" },
        ])
    );
    let of: Vec<&Value> = view["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|model| {
            assert_eq!(model["recommended"], true);
            assert_eq!(model["efforts"], json!([]));
            assert!(model.get("defaultEffort").is_none());
            &model["provider"]
        })
        .collect();
    assert_eq!(of, ["ollama", "ollama", "ollama-2", "google--gemini"]);
    // Hangar was updated while this app ran.
    lock(&fake.state).catalog = Some((200, catalog(&[])));
    assert_eq!(shown_view(&chat)["models"], json!([]));
    assert_eq!(
        fake.paths(),
        ["/chat/catalog", "/chat/models", "/chat/catalog"]
    );
}

#[test]
fn derived_provider_ids_keep_the_contract() {
    let long = "Server ".repeat(14);
    let list: Vec<Value> = (0..12)
        .map(|n| {
            let mut entry = model(&format!("m{n}"), "local", false);
            entry["source"] = format!("{long}{n}").into();
            entry
        })
        .chain([{
            let mut entry = model("j", "local", false);
            entry["source"] = "\u{65E5}\u{672C}".into();
            entry
        }])
        .collect();
    let read = parse_models(models(&list).to_string().as_bytes()).unwrap();
    assert_eq!(read.providers.len(), 13);
    assert_eq!(read.providers[12].id, "provider");
    for (at, each) in read.providers.iter().enumerate() {
        assert!(each.id.len() <= 32 && each.id.is_ascii(), "{}", each.id);
        assert!(read.providers[..at].iter().all(|other| other.id != each.id));
    }
}

#[test]
fn no_other_failure_of_the_catalog_falls_back() {
    for (status, code) in [
        (503, "busy"),
        (400, "unsupported-version"),
        (400, "bad-request"),
        (404, "unknown-model"),
        (500, "unknown-route"),
    ] {
        let fake = Fake::new();
        lock(&fake.state).catalog = Some((status, json!({ "version": 1, "error": code })));
        assert!(
            matches!(fake.chat().models(), ModelsView::Unavailable { .. }),
            "{code}"
        );
        assert_eq!(fake.paths(), ["/chat/catalog"], "{code}");
    }
    let fake = Fake::new();
    lock(&fake.state).catalog = Some((200, json!({ "version": 1 })));
    assert!(matches!(
        fake.chat().start("hub", 1, &source(false), &ask("here")),
        StartView::Unavailable {
            reason: Unavailable::Refused
        }
    ));
    lock(&fake.state).mute = vec!["/chat/catalog".to_owned()];
    assert!(matches!(
        fake.chat().models(),
        ModelsView::Unavailable { .. }
    ));
    assert_eq!(fake.paths(), ["/chat/catalog", "/chat/catalog"]);
}

#[test]
fn a_level_goes_out_only_while_the_fresh_list_names_it() {
    let fake = Fake::new();
    let chat = fake.chat();
    let offer = |efforts: &[&str]| {
        lock(&fake.state).catalog = Some((200, catalog(&[offered("here", "local", efforts)])));
    };
    let start = |mark, effort| {
        assert_eq!(
            chat.start("hub", mark, &source(false), &with_effort("here", effort)),
            StartView::Started
        );
        fake.sent("/chat/start").pop().unwrap()
    };
    offer(&["low", "high", "max"]);
    assert_eq!(start(1, Some(Effort::High))["effort"], "high");
    assert_eq!(shown_view(&chat)["efforts"], json!({ "here": "high" }));
    assert!(start(2, Some(Effort::Medium)).get("effort").is_none());
    // The level went: sent without it, not offered, and there again once it is back.
    offer(&["low"]);
    assert!(start(3, Some(Effort::High)).get("effort").is_none());
    assert_eq!(shown_view(&chat)["efforts"], json!({}));
    // An older Hangar refuses a field it does not know.
    lock(&fake.state).catalog = None;
    assert!(start(4, Some(Effort::High)).get("effort").is_none());
    assert!(start(5, None).get("effort").is_none());
    offer(&["low", "high"]);
    assert_eq!(shown_view(&chat)["efforts"], json!({ "here": "high" }));
    // The provider's own default is a choice too.
    assert!(start(6, None).get("effort").is_none());
    assert_eq!(shown_view(&chat)["efforts"], json!({}));
}

#[test]
fn a_catalog_changes_nothing_about_what_may_leave() {
    let fake = Fake::new();
    let chat = fake.chat();
    lock(&fake.state).catalog = Some((200, catalog(&[offered("cloud", "cloud", &["max"])])));
    let wanted = with_effort("cloud", Some(Effort::Max));
    assert_eq!(
        chat.start("hub", 1, &source(true), &wanted),
        StartView::LocalOnly
    );
    let mut stale = with_effort("cloud", Some(Effort::Max));
    stale.target = "t-old".to_owned();
    assert_eq!(
        chat.start("hub", 2, &source(false), &stale),
        StartView::ModelChanged
    );
    assert!(matches!(
        chat.start("hub", 3, &source(false), &wanted),
        StartView::Consent { .. }
    ));
    assert!(fake.sent("/chat/start").is_empty());
    chat.consent("hub", "cloud:Ollama").unwrap();
    assert_eq!(
        chat.start("hub", 4, &source(false), &wanted),
        StartView::Started
    );
    assert_eq!(fake.sent("/chat/start")[0]["effort"], "max");
}

/// A high level thinks for minutes without a word; only Hangar ends such a run.
#[test]
fn a_run_without_text_goes_on() {
    let fake = Fake::new();
    let chat = fake.chat();
    chat.start("hub", 1, &source(false), &ask("here"));
    // Longer than Hangar's 5 minutes without a sign of life at the longest wait.
    let polls = 5 * 60 * 1000 / MAX_WAIT_MS + 1;
    for _ in 0..polls {
        fake.piece("0", "", None);
    }
    fake.piece("1", "At last.", Some("finished"));
    for _ in 0..polls {
        assert!(matches!(chat.next("hub", 1), NextView::Writing { .. }));
    }
    let (end, reply, _, _) = done(chat.next("hub", 1));
    assert_eq!((end, reply.as_str()), (EndView::Finished, "At last."));
    assert!(fake.sent("/chat/cancel").is_empty());
}

#[test]
fn the_window_names_a_level_or_none() {
    let base = json!({ "text": "", "model": "m", "target": "t", "question": "q" });
    let read = |effort: Option<Value>| {
        let mut ask = base.clone();
        if let Some(effort) = effort {
            ask["effort"] = effort;
        }
        serde_json::from_value::<Ask>(ask).map(|ask| ask.effort)
    };
    assert_eq!(read(None).unwrap(), None);
    assert_eq!(read(Some(Value::Null)).unwrap(), None);
    assert_eq!(read(Some("xhigh".into())).unwrap(), Some(Effort::XHigh));
    assert!(read(Some("ultra".into())).is_err());
}

#[test]
fn levels_in_the_file_are_bounded_and_older_files_stay_readable() {
    let dir = TempDir::new("note-chat-prefs");
    let file = PrefsFile::new(dir.path());
    let path = dir.path().join(prefs::PREFS_FILE);
    std::fs::write(&path, r#"{"model":"m","consents":["cloud:Claude"]}"#).unwrap();
    assert_eq!(file.read().consents, ["cloud:Claude"]);
    for n in 0..40 {
        file.choose(&format!("m{n}"), "t", Level::Set(Effort::Low))
            .unwrap();
    }
    // Chosen again, so it is the latest one and stays.
    file.choose("m8", "t", Level::Set(Effort::Max)).unwrap();
    file.choose("m40", "t", Level::Set(Effort::Low)).unwrap();
    let read = file.read();
    assert_eq!(read.consents, ["cloud:Claude"]);
    assert_eq!(read.model.as_deref(), Some("m40"));
    assert_eq!(read.efforts.len(), prefs::MAX_EFFORTS);
    assert_eq!(read.efforts[0].model, "m10");
    assert!(read
        .efforts
        .iter()
        .any(|each| each.model == "m8" && each.effort == Effort::Max));

    // Unknown entries go, the rest and the consents stay.
    for (efforts, kept) in [
        (
            json!([{ "model": "a", "effort": "ultra" }, 7, { "model": "b", "effort": "xhigh" }]),
            1,
        ),
        (json!({ "a": "low" }), 0),
        (Value::Null, 0),
        (
            (0..100)
                .map(|n| json!({ "model": n.to_string(), "effort": "low" }))
                .collect(),
            prefs::MAX_EFFORTS,
        ),
    ] {
        let content = json!({ "model": "m", "consents": ["cloud:Claude"], "efforts": efforts });
        std::fs::write(&path, content.to_string()).unwrap();
        let read = file.read();
        assert_eq!(read.efforts.len(), kept);
        assert_eq!(read.consents, ["cloud:Claude"]);
    }
}

#[test]
fn a_model_elsewhere_is_chosen_again_only_where_it_went() {
    let fake = Fake::new();
    let chat = fake.chat();
    let chosen = || shown_view(&chat)["chosen"].clone();
    let list = |id: &str, network: bool, target: &str| {
        let mut entry = model(id, "local", network);
        entry["target"] = target.into();
        lock(&fake.state).models = models(&[entry]);
    };
    let path = fake.dir.path().join(prefs::PREFS_FILE);
    // Files of older versions, and one that is broken there: only a model on this computer, and
    // the consents stay.
    for target in ["", r#","target":null"#, r#","target":7"#] {
        let file = format!(r#"{{"model":"m","consents":["cloud:Claude"]{target}}}"#);
        std::fs::write(&path, file).unwrap();
        list("m", true, "t-m");
        assert_eq!(chosen(), Value::Null);
        list("m", false, "t-m");
        assert_eq!(chosen(), "m");
        assert_eq!(chat.prefs.read().consents, ["cloud:Claude"]);
    }
    // The first start after that stores the place although the model stays the same.
    chat.start("hub", 1, &source(false), &ask("m"));
    assert_eq!(chat.prefs.read().target.as_deref(), Some("t-m"));
    list("m", true, "t-far");
    assert_eq!(chosen(), Value::Null, "moved to another computer");

    chat.prefs.choose("m", "t-far", Level::Keep).unwrap();
    assert_eq!(chosen(), "m", "still where it went");
    list("m", true, "t-farther");
    assert_eq!(chosen(), Value::Null, "moved on");
    list("m", false, "t-m");
    assert_eq!(chosen(), "m", "back on this computer");
    list("other", false, "t-far");
    assert_eq!(chosen(), Value::Null, "gone");
}

#[test]
fn a_consent_is_kept_only_once_its_start_went_out() {
    let fake = Fake::new();
    let chat = fake.chat();
    let asks = |mark| {
        matches!(
            chat.start("hub", mark, &source(false), &ask("cloud")),
            StartView::Consent { .. }
        )
    };
    let stored = || chat.prefs.read().consents;
    assert!(asks(1));
    chat.consent("hub", "cloud:Ollama").unwrap();
    assert!(stored().is_empty());
    // Taken back before the start, by a stop and by the window's end.
    chat.cancel("hub", 1);
    assert!(asks(2));
    chat.consent("hub", "cloud:Ollama").unwrap();
    chat.close("hub");
    assert!(asks(3));
    // It holds for the destination it was asked for only.
    chat.consent("hub", "cloud:Ollama").unwrap();
    assert!(matches!(
        chat.start("hub", 4, &source(false), &ask("away")),
        StartView::Consent { network: true, .. }
    ));
    assert!(asks(5));

    for path in ["/chat/models", "/chat/start"] {
        chat.consent("hub", "cloud:Ollama").unwrap();
        let next = if path == "/chat/models" { 6 } else { 8 };
        let seen = fake.sent(path).len();
        let release = fake.hold(path);
        let view = thread::scope(|scope| {
            let start = scope.spawn(|| chat.start("hub", next, &source(false), &ask("cloud")));
            fake.arrived(path, seen + 1);
            chat.cancel("hub", next);
            release.send(()).unwrap();
            start.join().unwrap()
        });
        assert_eq!(view, StartView::Cancelled, "{path}");
        assert!(stored().is_empty(), "{path}");
        assert!(asks(next + 1), "{path}");
    }

    chat.consent("hub", "cloud:Ollama").unwrap();
    assert_eq!(
        chat.start("hub", 10, &source(false), &ask("cloud")),
        StartView::Started
    );
    assert_eq!(stored(), ["cloud:Ollama"]);
}

/// The window shows the provider's name, the consent is kept under the source: they must agree
/// before a text goes to a cloud.
#[test]
fn a_cloud_model_cannot_hide_behind_another_provider() {
    let fake = Fake::new();
    let chat = fake.chat();
    chat.prefs.consent("cloud:OpenRouter").unwrap();
    let mut entry = offered("cloud", "cloud", &[]);
    entry["source"] = "Open\u{200B}Router".into();
    let mut list = catalog(&[entry]);
    list["providers"][1]["name"] = "Claude".into();
    lock(&fake.state).catalog = Some((200, list.clone()));
    assert_eq!(
        chat.start("hub", 1, &source(false), &ask("cloud")),
        StartView::Unavailable {
            reason: Unavailable::Refused
        }
    );
    assert!(fake.sent("/chat/start").is_empty());
    // Compared as shown: without the invisible characters of either side.
    list["providers"][1]["name"] = "OpenRou\u{200B}ter".into();
    assert!(parsed(&list).is_ok());
    // A server on this computer may carry a name of its own.
    let mut here = offered("here", "local", &[]);
    here["source"] = "Something else".into();
    assert!(parsed(&catalog(&[here])).is_ok());
}

#[test]
fn a_provider_that_cannot_serve_a_note_offers_no_model() {
    let fake = Fake::new();
    let chat = fake.chat();
    for (state, offers) in [
        ("ready", true),
        ("checking", true),
        ("notRunning", true),
        ("signIn", true),
        ("notInstalled", false),
        ("unsupported", false),
    ] {
        let mut list = catalog(&[offered("here", "local", &[])]);
        list["providers"][0]["state"] = state.into();
        lock(&fake.state).catalog = Some((200, list.clone()));
        let view = shown_view(&chat);
        assert_eq!(view["providers"][0]["state"], state);
        assert_eq!(
            view["models"].as_array().unwrap().len(),
            usize::from(offers)
        );
        let before = fake.sent("/chat/start").len();
        let started = chat.start("hub", 1, &source(false), &ask("here"));
        if offers {
            assert_eq!(started, StartView::Started, "{state}");
        } else {
            assert_eq!(started, StartView::ModelGone, "{state}");
            assert_eq!(fake.sent("/chat/start").len(), before, "{state}");
        }
        // Left out, but still checked.
        list["models"][0]["target"] = "".into();
        assert_eq!(parsed(&list), Err(ChatError::Refused), "{state}");
    }
}

// Questions over all notes (ADR 0070): what is shown is what is sent.

fn found_note(n: usize, id: &str, text: &str) -> NoteSource {
    NoteSource {
        n,
        folder_key: "general".to_owned(),
        path: None,
        id: id.to_owned(),
        title: format!("Note {id}"),
        project: None,
        archived: false,
        passages: vec![Passage {
            line: 0,
            text: text.to_owned(),
        }],
        cut: false,
        matched: Vec::new(),
        version: "v".to_owned(),
        stored_title: format!("Note {id}"),
    }
}

fn input(model: &str) -> AskInput {
    AskInput {
        question: "When is the offer due?".to_owned(),
        model: model.to_owned(),
        target: format!("t-{model}"),
        include_archive: false,
    }
}

/// Prepares a question that found the two marker notes.
fn prepared(chat: &NoteChat, mark: u64, model: &str) -> PrepareView {
    chat.ask_prepare(
        "hub",
        chat.ticket("hub"),
        mark,
        &input(model),
        |_, _| {
            Ok::<_, ()>(Gathered {
                sources: vec![
                    found_note(1, "a", "marker-alpha is due Friday"),
                    found_note(2, "b", "marker-beta is due Monday"),
                ],
                ..Gathered::default()
            })
        },
        |_, _| true,
    )
    .unwrap()
}

fn preview(view: PrepareView) -> Preview {
    match view {
        PrepareView::Ready(preview) => *preview,
        other => panic!("not ready: {other:?}"),
    }
}

fn started(chat: &NoteChat, mark: u64, token: u64) -> StartView {
    chat.ask_start("hub", chat.ticket("hub"), mark, token, None, |_, _| true)
}

/// The messages of the latest `chat/start`.
fn sent_messages(fake: &Fake) -> Value {
    fake.sent("/chat/start").pop().unwrap()["messages"].clone()
}

#[test]
fn a_question_sends_exactly_what_was_shown() {
    let fake = Fake::new();
    let chat = fake.chat();
    let shown = preview(prepared(&chat, 1, "here"));
    assert!(
        fake.sent("/chat/start").is_empty(),
        "preparing sends nothing"
    );
    assert!(!shown.cloud && !shown.network);
    assert_eq!(shown.provider, "Ollama");
    assert_eq!(started(&chat, 2, shown.token), StartView::Started);
    assert_eq!(
        sent_messages(&fake),
        serde_json::to_value(&shown.messages).unwrap()
    );
    let content = shown.messages.last().unwrap().content.clone();
    assert!(content.contains("marker-alpha") && content.contains("marker-beta"));
    assert!(content.ends_with("When is the offer due?"), "{content}");
}

#[test]
fn a_cloud_question_waits_for_consent_and_then_sends_the_same() {
    let fake = Fake::new();
    let chat = fake.chat();
    let shown = preview(prepared(&chat, 1, "cloud"));
    assert!(shown.cloud);
    let key = match started(&chat, 2, shown.token) {
        StartView::Consent { key, .. } => key,
        other => panic!("{other:?}"),
    };
    assert!(fake.sent("/chat/start").is_empty());
    chat.consent("hub", &key).unwrap();
    assert_eq!(started(&chat, 3, shown.token), StartView::Started);
    assert_eq!(
        sent_messages(&fake),
        serde_json::to_value(&shown.messages).unwrap()
    );
}

#[test]
fn a_note_that_changed_after_the_preview_sends_nothing() {
    let fake = Fake::new();
    let chat = fake.chat();
    let shown = preview(prepared(&chat, 1, "here"));
    let view = chat.ask_start(
        "hub",
        chat.ticket("hub"),
        2,
        shown.token,
        None,
        |source, _| source.id != "b",
    );
    assert_eq!(view, StartView::Changed);
    assert!(fake.sent("/chat/start").is_empty());
}

#[test]
fn a_left_out_note_is_not_sent_and_the_old_preview_is_gone() {
    let fake = Fake::new();
    let chat = fake.chat();
    let shown = preview(prepared(&chat, 1, "here"));
    let less = chat.ask_exclude("hub", shown.token, &[2, 9]).unwrap();
    assert_eq!(less.excluded, [2]);
    assert_eq!(started(&chat, 2, shown.token), StartView::Changed);
    assert!(fake.sent("/chat/start").is_empty());
    // Left out, it may have changed: it is not looked at.
    let view = chat.ask_start(
        "hub",
        chat.ticket("hub"),
        3,
        less.token,
        None,
        |source, _| source.id != "b",
    );
    assert_eq!(view, StartView::Started);
    let sent = sent_messages(&fake);
    assert_eq!(sent, serde_json::to_value(&less.messages).unwrap());
    assert!(!sent.to_string().contains("marker-beta"));
    assert!(!sent.to_string().contains("Note b"));
}

#[test]
fn nothing_included_sends_nothing() {
    let fake = Fake::new();
    let chat = fake.chat();
    let shown = preview(prepared(&chat, 1, "here"));
    let none = chat.ask_exclude("hub", shown.token, &[1, 2]).unwrap();
    assert!(matches!(
        started(&chat, 2, none.token),
        StartView::Unavailable { .. }
    ));
    assert!(fake.sent("/chat/start").is_empty());
}

#[test]
fn nothing_found_asks_no_model() {
    let fake = Fake::new();
    let chat = fake.chat();
    let view = chat
        .ask_prepare(
            "hub",
            chat.ticket("hub"),
            1,
            &input("here"),
            |_, _| Ok::<_, ()>(Gathered::default()),
            |_, _| true,
        )
        .unwrap();
    assert!(matches!(view, PrepareView::Nothing { partial: false }));
    assert!(fake.sent("/chat/start").is_empty());
}

/// Asks and lets the answer finish.
fn answered(fake: &Fake, chat: &NoteChat, mark: u64, model: &str, answer: &str) {
    let shown = preview(prepared(chat, mark, model));
    let view = started(chat, mark + 1, shown.token);
    if let StartView::Consent { key, .. } = view {
        chat.consent("hub", &key).unwrap();
        assert_eq!(started(chat, mark + 2, shown.token), StartView::Started);
        fake.piece("1", answer, Some("finished"));
        assert_eq!(done(chat.next("hub", mark + 2)).1, answer.trim());
    } else {
        fake.piece("1", answer, Some("finished"));
        assert_eq!(done(chat.next("hub", mark + 1)).1, answer.trim());
    }
}

#[test]
fn a_follow_up_shows_the_earlier_turn_and_only_for_the_same_destination() {
    let fake = Fake::new();
    let chat = fake.chat();
    answered(&fake, &chat, 1, "here", "earlier-answer [1] <note>");
    let next = preview(prepared(&chat, 10, "here"));
    assert_eq!(next.turns, 1);
    let history = serde_json::to_string(&next.messages).unwrap();
    assert!(history.contains("earlier-answer  <note>"), "{history}");
    // A note of that turn left out: the turn may quote it and stays here.
    let less = chat.ask_exclude("hub", next.token, &[1]).unwrap();
    assert_eq!(less.turns, 0);
    assert!(!serde_json::to_string(&less.messages)
        .unwrap()
        .contains("earlier-answer"));
    // Another destination gets no history.
    let away = preview(prepared(&chat, 20, "cloud"));
    assert_eq!(away.turns, 0);
    // A turn whose note changed is left out.
    let stale = chat
        .ask_prepare(
            "hub",
            chat.ticket("hub"),
            30,
            &input("here"),
            |_, _| {
                Ok::<_, ()>(Gathered {
                    sources: vec![found_note(1, "c", "other")],
                    ..Gathered::default()
                })
            },
            |_, _| false,
        )
        .unwrap();
    assert_eq!(preview(stale).turns, 0);
}

#[test]
fn a_reset_and_a_gone_window_forget_the_question() {
    let fake = Fake::new();
    let chat = fake.chat();
    answered(&fake, &chat, 1, "here", "earlier-answer");
    chat.ask_reset("hub");
    assert_eq!(preview(prepared(&chat, 10, "here")).turns, 0);
    let shown = preview(prepared(&chat, 11, "here"));
    assert!(chat.close("hub").is_none());
    assert_eq!(started(&chat, 1, shown.token), StartView::Changed);
}

#[test]
fn a_model_that_moved_after_the_preview_gets_nothing() {
    let fake = Fake::new();
    let chat = fake.chat();
    let shown = preview(prepared(&chat, 1, "here"));
    lock(&fake.state).models = models(&[model("here", "local", true)]);
    assert!(matches!(
        started(&chat, 2, shown.token),
        StartView::Consent { .. } | StartView::ModelChanged
    ));
    assert!(fake.sent("/chat/start").is_empty());
}

/// Prepares with the given notes found and every note still as it was.
fn prepared_with(chat: &NoteChat, mark: u64, ids: &[&str]) -> Preview {
    let view = chat
        .ask_prepare(
            "hub",
            chat.ticket("hub"),
            mark,
            &input("here"),
            |_, _| {
                Ok::<_, ()>(Gathered {
                    sources: ids
                        .iter()
                        .enumerate()
                        .map(|(i, id)| found_note(i + 1, id, "marker"))
                        .collect(),
                    ..Gathered::default()
                })
            },
            |_, _| true,
        )
        .unwrap();
    preview(view)
}

fn answer(fake: &Fake, chat: &NoteChat, mark: u64, token: u64, text: &str) {
    assert_eq!(started(chat, mark, token), StartView::Started);
    fake.piece("1", text, Some("finished"));
    assert_eq!(done(chat.next("hub", mark)).1, text);
}

#[test]
fn a_later_turn_carries_the_notes_of_the_turns_it_was_sent_with() {
    let fake = Fake::new();
    let chat = fake.chat();
    let first = prepared_with(&chat, 1, &["a"]);
    answer(&fake, &chat, 2, first.token, "first-answer");
    let second = prepared_with(&chat, 3, &["c"]);
    assert_eq!(second.turns, 1);
    answer(&fake, &chat, 4, second.token, "second-answer");
    // Note a changed: the second turn was answered with the first one's text along.
    let view = chat
        .ask_prepare(
            "hub",
            chat.ticket("hub"),
            5,
            &input("here"),
            |_, _| {
                Ok::<_, ()>(Gathered {
                    sources: vec![found_note(1, "d", "marker")],
                    ..Gathered::default()
                })
            },
            |source, _| source.id != "a",
        )
        .unwrap();
    assert_eq!(preview(view).turns, 0);
    // Left out now, it takes both turns along.
    let third = prepared_with(&chat, 6, &["a", "e"]);
    assert_eq!(third.turns, 2);
    let less = chat.ask_exclude("hub", third.token, &[1]).unwrap();
    assert_eq!(less.turns, 0);
}

#[test]
fn a_reset_during_an_answer_remembers_nothing_of_it() {
    let fake = Fake::new();
    let chat = fake.chat();
    let shown = prepared_with(&chat, 1, &["a"]);
    assert_eq!(started(&chat, 2, shown.token), StartView::Started);
    chat.ask_reset("hub");
    fake.piece("1", "late-answer", Some("finished"));
    chat.next("hub", 2);
    assert_eq!(prepared_with(&chat, 3, &["a"]).turns, 0);
}

#[test]
fn a_preview_is_sent_once() {
    let fake = Fake::new();
    let chat = fake.chat();
    let shown = prepared_with(&chat, 1, &["a"]);
    answer(&fake, &chat, 2, shown.token, "ok");
    assert_eq!(started(&chat, 3, shown.token), StartView::Changed);
    assert_eq!(fake.sent("/chat/start").len(), 1);
}
