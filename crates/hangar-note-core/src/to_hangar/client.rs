//! The client of Hangar's own server in contract 1, phase 2 (`docs/wiki/pages/syntheses/
//! local-channel.md`, "Hangar's side (phase 2)"; ADR 0020): the proven exchange of Hangar Note's
//! own channel (`channel::exchange`) with Hangar's proof label [`proof::APP_KEY_LABEL`].
//!
//! - `endpoint.json` is read from Hangar's local data folder with the checks of Hangar Note's own
//!   file (`channel::read_endpoint`: at most 4 KiB, never through a link, version 1, two different
//!   tokens of 64 lowercase hex digits), and a port of 0 is refused. Only read, never written.
//! - Every exchange is a hello with a fresh nonce and no token, then exactly one request with a
//!   new nonce and the token, on the same connection; every answer, refusals included, counts only
//!   with its proof ([`LinkError::NotDelivered`] otherwise).
//! - Answers are checked whole: `version` 1, numbers as non-negative integers up to 2^53 - 1, at
//!   most [`MAX_SESSIONS`] sessions, every field from its documented set. Anything else refuses the
//!   whole answer ([`LinkError::Invalid`]); unknown fields are ignored (additive), and so are
//!   events of a kind this build does not know.
//! - The token and the key are held in `Zeroizing` and never shown by `Debug`; a note's text never
//!   reaches a log or an error.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Map, Value};
use zeroize::Zeroizing;

use crate::channel::{self, exchange, proof, ExchangeError, Peer, StreamSlot};

pub const MESSAGE_VERSION: u64 = 1;
pub const SESSIONS_PATH: &str = "/sessions";
pub const SEND_PATH: &str = "/send";
pub const EVENTS_PATH: &str = "/events";
/// The most sessions one answer may hold; more refuses the answer.
pub const MAX_SESSIONS: usize = 200;
/// The longest wait of an `events` long poll the contract allows.
pub const MAX_WAIT_MS: u64 = 25_000;
/// The largest number a JSON number keeps exactly in every client (JavaScript's
/// `Number.MAX_SAFE_INTEGER`); an ID above it is refused.
pub const MAX_ID: u64 = (1 << 53) - 1;
/// Hangar's body limit for every route of phase 2.
pub const MAX_BODY_BYTES: usize = 64 * 1024;
/// Hex digits of `instance`.
pub const INSTANCE_LEN: usize = 16;
/// The longest cursor kept (Hangar's own bound); the cursor itself is opaque.
pub const MAX_CURSOR_LEN: usize = 64;
/// Every route but `events`.
const REQUEST_TIME: Duration = Duration::from_secs(10);
/// The read time of `events` exceeds its wait by this.
const EVENTS_MARGIN: Duration = Duration::from_secs(7);
/// The longest error code kept from an answer.
const MAX_CODE: usize = 32;

/// The documented error codes of Hangar's routes, and one for every other code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    /// 404: no such session, also one of an earlier run of Hangar (another `instance`).
    UnknownSession,
    /// 409: the session ended.
    Ended,
    /// 413: the text is longer than Hangar takes.
    TooLarge,
    /// 400: a shell as target, a `source` against the title rule, an empty text, a wait too long.
    Invalid,
    /// 429: 5 cards wait at the session, or 20 in all.
    QueueFull,
    /// 503: more than 10 sends a minute, more than 4 polls at once, or no slot free.
    Busy,
    /// 400: a body of the wrong shape or with an unknown field.
    BadRequest,
    /// Any other code (`unauthorized`, `unsupported-version`, ...) or none in the documented form.
    Other,
}

impl ErrorCode {
    /// The code of a proven answer that is not 200: only with the status the contract gives it,
    /// so a body that names a code under another status counts as [`ErrorCode::Other`].
    pub fn of(status: u16, body: &[u8]) -> Self {
        let code = serde_json::from_slice::<Value>(body)
            .ok()
            .and_then(|value| {
                value
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .filter(|code| {
                !code.is_empty()
                    && code.len() <= MAX_CODE
                    && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
            });
        let parsed = match code.as_deref() {
            Some("unknown-session") => Self::UnknownSession,
            Some("ended") => Self::Ended,
            Some("too-large") => Self::TooLarge,
            Some("invalid") => Self::Invalid,
            Some("queue-full") => Self::QueueFull,
            Some("busy") => Self::Busy,
            Some("bad-request") => Self::BadRequest,
            _ => Self::Other,
        };
        if parsed != Self::Other && parsed.status() == status {
            parsed
        } else {
            Self::Other
        }
    }

    /// The HTTP status the contract gives this code.
    pub fn status(self) -> u16 {
        match self {
            Self::UnknownSession => 404,
            Self::Ended => 409,
            Self::TooLarge => 413,
            Self::Invalid | Self::BadRequest => 400,
            Self::QueueFull => 429,
            Self::Busy => 503,
            Self::Other => 0,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnknownSession => "unknown-session",
            Self::Ended => "ended",
            Self::TooLarge => "too-large",
            Self::Invalid => "invalid",
            Self::QueueFull => "queue-full",
            Self::Busy => "busy",
            Self::BadRequest => "bad-request",
            Self::Other => "other",
        }
    }
}

/// Why a call to Hangar gave no usable answer. Never carries the token, a nonce or a body.
#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    /// No `endpoint.json`, one that breaks a rule, or nothing listens on its port.
    #[error("Hangar is not running or serves no channel")]
    NotRunning,
    /// Something answered the hello without a valid proof, or closed the connection after it: a
    /// program on a stale port. Only the nonce went out.
    #[error("the program on Hangar's port did not prove itself")]
    NotProven,
    /// Hangar proved itself but took no request on this connection now.
    #[error("Hangar is busy")]
    Busy,
    /// The request went out, but no proven answer came back: it may not have arrived.
    #[error("Hangar did not confirm the request")]
    NotDelivered,
    /// A proven refusal with its code.
    #[error("Hangar refused the request: {}", .0.as_str())]
    Refused(ErrorCode),
    /// A proven answer that breaks the contract.
    #[error("Hangar sent an answer this version does not understand")]
    Invalid,
    #[error("the request could not be built: {0}")]
    Io(io::Error),
}

impl From<ExchangeError> for LinkError {
    fn from(error: ExchangeError) -> Self {
        match error {
            ExchangeError::NotRunning => Self::NotRunning,
            ExchangeError::NotProven => Self::NotProven,
            ExchangeError::Busy => Self::Busy,
            ExchangeError::Unconfirmed => Self::NotDelivered,
            // A connection cut after the hello was proven (or a cancel): the request may have
            // gone out.
            ExchangeError::Io(_) => Self::NotDelivered,
        }
    }
}

/// What a session is doing, as Hangar says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionState {
    Working,
    Waiting,
    Idle,
    Starting,
}

impl SessionState {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "working" => Some(Self::Working),
            "waiting" => Some(Self::Waiting),
            "idle" => Some(Self::Idle),
            "starting" => Some(Self::Starting),
            _ => None,
        }
    }
}

/// An agent takes a text; a shell never does (a pasted text runs there as commands).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    Agent,
    Shell,
}

/// One running session as `sessions` lists it, every field checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: u64,
    /// Plain text, shown as text only.
    pub title: String,
    /// The folder if it passed the check of a `--folder` ([`checked_folder`]); `None` otherwise.
    pub folder: Option<PathBuf>,
    /// Plain text, shown as text only.
    pub program: String,
    pub kind: SessionKind,
    pub state: SessionState,
    pub active: bool,
}

/// The answer of `sessions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sessions {
    /// 16 lowercase hex digits, new for each run of Hangar.
    pub instance: String,
    pub sessions: Vec<Session>,
}

/// How a card ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Pasted,
    Discarded,
}

/// What one `events` answer said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Events {
    /// Drop the cursor and read `sessions` again.
    Reset,
    Changes {
        /// Opaque; sent back unchanged.
        cursor: String,
        /// At least one `sessions-changed`.
        sessions_changed: bool,
        /// At least one `team-changed` (Hangar's ADR 0036): read `team/status` again.
        team_changed: bool,
        /// `send-settled`: the card's ID and how it ended.
        settled: Vec<(u64, Outcome)>,
    },
}

/// The folder of Hangar's local data (`com.feoren.hangar` below the user's local data folder).
/// In a debug build [`HANGAR_DIR_ENV`] may name another one, for a check against a test server or
/// a preview build of Hangar; it must be absolute and on a local drive, else none is used.
pub fn hangar_dir(
    env: Option<std::ffi::OsString>,
    debug: bool,
    data_local: Option<PathBuf>,
) -> Option<PathBuf> {
    match env.filter(|value| debug && !value.is_empty()) {
        Some(value) => {
            let path = PathBuf::from(value);
            (path.is_absolute()
                && crate::access::on_local_disk(&path)
                && !crate::access::on_network_drive(&path))
            .then_some(path)
        }
        None => crate::family::FamilyApp::Hangar.data_dir(data_local),
    }
}

/// The variable of [`hangar_dir`]; read in debug builds only.
pub const HANGAR_DIR_ENV: &str = "HANGAR_NOTE_HANGAR_DIR";

/// A number as the contract allows it: a non-negative integer up to [`MAX_ID`].
fn id_of(value: &Value) -> Option<u64> {
    value.as_u64().filter(|id| *id <= MAX_ID)
}

fn is_instance(text: &str) -> bool {
    text.len() == INSTANCE_LEN && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_cursor(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_CURSOR_LEN
        && text.bytes().all(|b| (0x21..0x7f).contains(&b))
}

/// The folder of a session if it passes the rules of a `--folder` and of a project folder: an
/// absolute path of at most the length a project path may have, without control characters, on a
/// local drive (Windows: a drive letter, not mapped to a share). Hangar promises such a path; one
/// that breaks it is shown without its folder, never used.
pub fn checked_folder(text: &str) -> Option<PathBuf> {
    let path = PathBuf::from(text);
    usable_folder(&path).then_some(path)
}

/// The rule of [`checked_folder`]; nothing at the path is touched.
pub(crate) fn usable_folder(path: &std::path::Path) -> bool {
    crate::settings::valid_project(path)
        && crate::access::on_local_disk(path)
        && !crate::access::on_network_drive(path)
}

fn object(value: &Value) -> Result<&Map<String, Value>, LinkError> {
    value.as_object().ok_or(LinkError::Invalid)
}

fn version_one(object: &Map<String, Value>) -> Result<(), LinkError> {
    match object.get("version").and_then(Value::as_u64) {
        Some(MESSAGE_VERSION) => Ok(()),
        _ => Err(LinkError::Invalid),
    }
}

fn text_field(object: &Map<String, Value>, name: &str) -> Result<String, LinkError> {
    object
        .get(name)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or(LinkError::Invalid)
}

/// The answer of `sessions`, checked whole.
pub fn parse_sessions(body: &[u8]) -> Result<Sessions, LinkError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| LinkError::Invalid)?;
    let top = object(&value)?;
    version_one(top)?;
    let instance = text_field(top, "instance")?;
    if !is_instance(&instance) {
        return Err(LinkError::Invalid);
    }
    let list = top
        .get("sessions")
        .and_then(Value::as_array)
        .ok_or(LinkError::Invalid)?;
    if list.len() > MAX_SESSIONS {
        return Err(LinkError::Invalid);
    }
    let mut seen = HashSet::new();
    let mut sessions = Vec::with_capacity(list.len());
    for entry in list {
        let entry = object(entry)?;
        let id = entry.get("id").and_then(id_of).ok_or(LinkError::Invalid)?;
        if !seen.insert(id) {
            return Err(LinkError::Invalid);
        }
        let kind = match entry.get("kind").and_then(Value::as_str) {
            Some("agent") => SessionKind::Agent,
            Some("shell") => SessionKind::Shell,
            _ => return Err(LinkError::Invalid),
        };
        let state = entry
            .get("state")
            .and_then(Value::as_str)
            .and_then(SessionState::parse)
            .ok_or(LinkError::Invalid)?;
        let active = entry
            .get("active")
            .and_then(Value::as_bool)
            .ok_or(LinkError::Invalid)?;
        let folder = text_field(entry, "folder")?;
        sessions.push(Session {
            id,
            title: text_field(entry, "title")?,
            folder: checked_folder(&folder),
            program: text_field(entry, "program")?,
            kind,
            state,
            active,
        });
    }
    Ok(Sessions { instance, sessions })
}

/// The answer of `send`: `{ version, ok: true, id, waiting: true }`; returns the card's ID.
pub fn parse_sent(body: &[u8]) -> Result<u64, LinkError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| LinkError::Invalid)?;
    let top = object(&value)?;
    version_one(top)?;
    let confirmed =
        top.get("ok") == Some(&Value::Bool(true)) && top.get("waiting") == Some(&Value::Bool(true));
    if !confirmed {
        return Err(LinkError::Invalid);
    }
    top.get("id").and_then(id_of).ok_or(LinkError::Invalid)
}

/// The answer of `events`: `{ version, reset: true }` or `{ version, cursor, events }`. Events of
/// an unknown kind are skipped; a `send-settled` without a valid `id` or with another `outcome`
/// refuses the whole answer.
pub fn parse_events(body: &[u8]) -> Result<Events, LinkError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| LinkError::Invalid)?;
    let top = object(&value)?;
    version_one(top)?;
    match top.get("reset") {
        Some(Value::Bool(true)) => return Ok(Events::Reset),
        None | Some(Value::Bool(false)) => {}
        Some(_) => return Err(LinkError::Invalid),
    }
    let cursor = text_field(top, "cursor")?;
    if !is_cursor(&cursor) {
        return Err(LinkError::Invalid);
    }
    let list = top
        .get("events")
        .and_then(Value::as_array)
        .ok_or(LinkError::Invalid)?;
    let mut sessions_changed = false;
    let mut team_changed = false;
    let mut settled = Vec::new();
    for event in list {
        let event = object(event)?;
        match event.get("kind").and_then(Value::as_str) {
            Some("sessions-changed") => sessions_changed = true,
            Some("team-changed") => team_changed = true,
            Some("send-settled") => {
                let id = event.get("id").and_then(id_of).ok_or(LinkError::Invalid)?;
                let outcome = match event.get("outcome").and_then(Value::as_str) {
                    Some("pasted") => Outcome::Pasted,
                    Some("discarded") => Outcome::Discarded,
                    _ => return Err(LinkError::Invalid),
                };
                settled.push((id, outcome));
            }
            Some(_) => {}
            None => return Err(LinkError::Invalid),
        }
    }
    Ok(Events::Changes {
        cursor,
        sessions_changed,
        team_changed,
        settled,
    })
}

/// A client for one `endpoint.json`. The token and the proof key are wiped when dropped.
pub struct HangarClient {
    port: u16,
    token: Zeroizing<String>,
    key: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for HangarClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HangarClient")
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

impl HangarClient {
    /// The client of the `endpoint.json` in Hangar's data folder `dir`, if the file holds by every
    /// rule; [`LinkError::NotRunning`] otherwise. Read only.
    pub fn from_dir(dir: &Path) -> Result<Self, LinkError> {
        let endpoint = channel::read_endpoint(dir).map_err(|_| LinkError::NotRunning)?;
        if endpoint.port == 0 {
            return Err(LinkError::NotRunning);
        }
        Ok(Self {
            port: endpoint.port,
            key: proof::key_with_label(proof::APP_KEY_LABEL, &endpoint.token),
            token: endpoint.token.clone(),
        })
    }

    /// One proven exchange, the answer as it came; the chat routes read their own refusals and
    /// have their own body limit (`super::chat`).
    pub(super) fn exchange(
        &self,
        path: &str,
        body: &[u8],
        time: Duration,
        slot: Option<&StreamSlot>,
    ) -> Result<channel::Answer, LinkError> {
        let peer = Peer {
            port: self.port,
            token: &self.token,
            key: &self.key,
        };
        Ok(exchange(&peer, path, body, time, slot)?)
    }

    /// One proven exchange; a proven answer other than 200 is [`LinkError::Refused`].
    fn call(
        &self,
        path: &str,
        body: &[u8],
        time: Duration,
        slot: Option<&StreamSlot>,
    ) -> Result<Zeroizing<Vec<u8>>, LinkError> {
        if body.len() > MAX_BODY_BYTES {
            return Err(LinkError::Refused(ErrorCode::TooLarge));
        }
        let answer = self.exchange(path, body, time, slot)?;
        if answer.status == 200 {
            Ok(answer.body)
        } else {
            Err(LinkError::Refused(ErrorCode::of(
                answer.status,
                &answer.body,
            )))
        }
    }

    /// `sessions`: every running session, shells included; `slot` lets the app cut the read short
    /// when it quits.
    pub fn sessions(&self, slot: Option<&StreamSlot>) -> Result<Sessions, LinkError> {
        let body = serde_json::json!({ "version": MESSAGE_VERSION }).to_string();
        let answer = self.call(SESSIONS_PATH, body.as_bytes(), REQUEST_TIME, slot)?;
        parse_sessions(&answer)
    }

    /// `send`: `text` as a waiting card at `session` of the run `instance`, with `source` (already
    /// checked by the title rule); returns the card's ID. The body is built in a buffer wiped when
    /// dropped, since it holds the note's text.
    pub fn send(
        &self,
        instance: &str,
        session: u64,
        text: &str,
        source: Option<&str>,
    ) -> Result<u64, LinkError> {
        #[derive(serde::Serialize)]
        struct SendOut<'a> {
            version: u64,
            instance: &'a str,
            session: u64,
            text: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            source: Option<&'a str>,
        }
        let body = channel::to_json_wiped(
            &SendOut {
                version: MESSAGE_VERSION,
                instance,
                session,
                text,
                source,
            },
            false,
        )
        .map_err(LinkError::Io)?;
        let answer = self.call(SEND_PATH, &body, REQUEST_TIME, None)?;
        parse_sent(&answer)
    }

    /// `events`: waits up to `wait_ms` (at most [`MAX_WAIT_MS`]) for changes after `cursor`;
    /// `slot` lets the app cut the wait short when it quits.
    pub fn events(
        &self,
        cursor: Option<&str>,
        wait_ms: u64,
        slot: Option<&StreamSlot>,
    ) -> Result<Events, LinkError> {
        let wait_ms = wait_ms.min(MAX_WAIT_MS);
        let body = serde_json::json!({
            "version": MESSAGE_VERSION,
            "cursor": cursor,
            "waitMs": wait_ms,
        })
        .to_string();
        let time = Duration::from_millis(wait_ms) + EVENTS_MARGIN;
        let answer = self.call(EVENTS_PATH, body.as_bytes(), time, slot)?;
        parse_events(&answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sessions_body(sessions: Value) -> Vec<u8> {
        serde_json::json!({ "version": 1, "instance": "0123456789abcdef", "sessions": sessions })
            .to_string()
            .into_bytes()
    }

    fn folder() -> &'static str {
        if cfg!(windows) {
            r"C:\work\Hangar Note"
        } else {
            "/work/Hangar Note"
        }
    }

    fn session(id: Value) -> Value {
        serde_json::json!({
            "id": id, "title": "Claude", "folder": folder(), "program": "claude",
            "kind": "agent", "state": "working", "active": true, "later": [1, 2]
        })
    }

    #[test]
    fn sessions_are_read_with_every_field_checked() {
        let parsed = parse_sessions(&sessions_body(serde_json::json!([
            session(serde_json::json!(7)),
            {
                "id": 9, "title": "pwsh", "folder": folder(), "program": "pwsh",
                "kind": "shell", "state": "idle", "active": false
            },
        ])))
        .unwrap();
        assert_eq!(parsed.instance, "0123456789abcdef");
        assert_eq!(parsed.sessions.len(), 2);
        assert_eq!(parsed.sessions[0].id, 7);
        assert_eq!(parsed.sessions[0].kind, SessionKind::Agent);
        assert_eq!(parsed.sessions[0].state, SessionState::Working);
        assert_eq!(parsed.sessions[0].folder, Some(PathBuf::from(folder())));
        assert_eq!(parsed.sessions[1].kind, SessionKind::Shell);
        assert!(!parsed.sessions[1].active);
        // Every state of the contract.
        for (text, state) in [
            ("working", SessionState::Working),
            ("waiting", SessionState::Waiting),
            ("idle", SessionState::Idle),
            ("starting", SessionState::Starting),
        ] {
            let mut entry = session(serde_json::json!(1));
            entry["state"] = text.into();
            let parsed = parse_sessions(&sessions_body(serde_json::json!([entry]))).unwrap();
            assert_eq!(parsed.sessions[0].state, state);
        }
    }

    /// The contract's "as Hangar built it": IDs are numbers, at most 2^53 - 1; a value outside a
    /// field's set, more than 200 sessions or an ID twice refuses the whole answer.
    #[test]
    fn any_broken_session_refuses_the_whole_answer() {
        let ok = parse_sessions(&sessions_body(serde_json::json!([session(
            serde_json::json!(MAX_ID)
        )])));
        assert_eq!(ok.unwrap().sessions[0].id, MAX_ID);
        let mut broken: Vec<Value> = Vec::new();
        for id in [
            serde_json::json!(MAX_ID + 1),
            serde_json::json!(-1),
            serde_json::json!(1.5),
            serde_json::json!("7"),
            Value::Null,
        ] {
            broken.push(serde_json::json!([session(id)]));
        }
        for (field, value) in [
            ("kind", serde_json::json!("Agent")),
            ("kind", serde_json::json!("terminal")),
            ("state", serde_json::json!("busy")),
            ("state", serde_json::json!("Working")),
            ("active", serde_json::json!("true")),
            ("title", serde_json::json!(7)),
            ("program", Value::Null),
            ("folder", serde_json::json!(["x"])),
        ] {
            let mut entry = session(serde_json::json!(1));
            entry[field] = value;
            broken.push(serde_json::json!([entry]));
        }
        let mut missing = session(serde_json::json!(1));
        missing.as_object_mut().unwrap().remove("active");
        broken.push(serde_json::json!([missing]));
        broken.push(serde_json::json!([
            session(serde_json::json!(1)),
            session(serde_json::json!(1))
        ]));
        broken.push(Value::Array(
            (0..=MAX_SESSIONS as u64)
                .map(|id| session(serde_json::json!(id)))
                .collect(),
        ));
        broken.push(serde_json::json!(["not an object"]));
        for sessions in broken {
            assert!(
                matches!(
                    parse_sessions(&sessions_body(sessions.clone())),
                    Err(LinkError::Invalid)
                ),
                "{sessions}"
            );
        }
        let exactly: Vec<Value> = (0..MAX_SESSIONS as u64)
            .map(|id| session(serde_json::json!(id)))
            .collect();
        assert_eq!(
            parse_sessions(&sessions_body(Value::Array(exactly)))
                .unwrap()
                .sessions
                .len(),
            MAX_SESSIONS
        );
        for top in [
            serde_json::json!({ "version": 2, "instance": "0123456789abcdef", "sessions": [] }),
            serde_json::json!({ "instance": "0123456789abcdef", "sessions": [] }),
            serde_json::json!({ "version": 1, "instance": "0123456789ABCDEF", "sessions": [] }),
            serde_json::json!({ "version": 1, "instance": "0123456789abcde", "sessions": [] }),
            serde_json::json!({ "version": 1, "sessions": [] }),
            serde_json::json!({ "version": 1, "instance": "0123456789abcdef" }),
            serde_json::json!([]),
        ] {
            assert!(
                matches!(
                    parse_sessions(top.to_string().as_bytes()),
                    Err(LinkError::Invalid)
                ),
                "{top}"
            );
        }
        assert!(matches!(
            parse_sessions(b"not json"),
            Err(LinkError::Invalid)
        ));
    }

    /// A folder is checked as a `--folder` is: absolute, no control character, on a local drive.
    /// One that breaks it is dropped, the session stays.
    #[test]
    fn a_folder_against_the_rules_is_dropped() {
        assert_eq!(checked_folder(folder()), Some(PathBuf::from(folder())));
        let mut refused = vec!["relative\\path", "", "/work/a\u{7}b"];
        if cfg!(windows) {
            refused.extend([
                r"\\server\share\x",
                r"\\?\UNC\server\share\x",
                r"\\.\pipe\x",
                r"\work\x",
                r"C:work",
            ]);
        }
        for text in refused {
            assert_eq!(checked_folder(text), None, "{text}");
        }
        let mut entry = session(serde_json::json!(3));
        entry["folder"] = "relative".into();
        let parsed = parse_sessions(&sessions_body(serde_json::json!([entry]))).unwrap();
        assert_eq!(parsed.sessions[0].folder, None);
    }

    #[test]
    fn a_send_counts_only_with_ok_and_waiting() {
        assert_eq!(
            parse_sent(br#"{"version":1,"ok":true,"id":42,"waiting":true,"x":1}"#).unwrap(),
            42
        );
        for body in [
            &br#"{"version":1,"ok":true,"id":42}"#[..],
            br#"{"version":1,"ok":false,"id":42,"waiting":true}"#,
            br#"{"version":1,"ok":true,"id":42,"waiting":false}"#,
            br#"{"version":1,"ok":true,"id":"42","waiting":true}"#,
            br#"{"version":1,"ok":true,"id":9007199254740992,"waiting":true}"#,
            br#"{"version":2,"ok":true,"id":42,"waiting":true}"#,
            br#"{"ok":true,"id":42,"waiting":true}"#,
            b"[]",
        ] {
            assert!(
                matches!(parse_sent(body), Err(LinkError::Invalid)),
                "{}",
                String::from_utf8_lossy(body)
            );
        }
    }

    #[test]
    fn events_are_read_and_unknown_kinds_skipped() {
        let parsed = parse_events(
            br#"{"version":1,"cursor":"0123456789abcdef-7","events":[
                {"kind":"sessions-changed"},
                {"kind":"team-changed","later":1},
                {"kind":"send-settled","id":3,"outcome":"pasted"},
                {"kind":"send-settled","id":4,"outcome":"discarded","later":true},
                {"kind":"something-new","id":"x"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(
            parsed,
            Events::Changes {
                cursor: "0123456789abcdef-7".into(),
                sessions_changed: true,
                team_changed: true,
                settled: vec![(3, Outcome::Pasted), (4, Outcome::Discarded)],
            }
        );
        assert_eq!(
            parse_events(br#"{"version":1,"reset":true}"#).unwrap(),
            Events::Reset
        );
        assert_eq!(
            parse_events(br#"{"version":1,"cursor":"c","events":[]}"#).unwrap(),
            Events::Changes {
                cursor: "c".into(),
                sessions_changed: false,
                team_changed: false,
                settled: Vec::new()
            }
        );
        let long = format!(
            r#"{{"version":1,"cursor":"{}","events":[]}}"#,
            "c".repeat(MAX_CURSOR_LEN + 1)
        );
        for body in [
            &br#"{"version":1,"cursor":"c","events":[{"kind":"send-settled","id":3,"outcome":"lost"}]}"#[..],
            br#"{"version":1,"cursor":"c","events":[{"kind":"send-settled","outcome":"pasted"}]}"#,
            br#"{"version":1,"cursor":"c","events":[{"kind":"send-settled","id":-3,"outcome":"pasted"}]}"#,
            br#"{"version":1,"cursor":"c","events":[{"id":3}]}"#,
            br#"{"version":1,"cursor":"c","events":["x"]}"#,
            br#"{"version":1,"cursor":"c"}"#,
            br#"{"version":1,"cursor":"","events":[]}"#,
            br#"{"version":1,"cursor":"a b","events":[]}"#,
            br#"{"version":1,"cursor":7,"events":[]}"#,
            br#"{"version":1,"events":[]}"#,
            br#"{"version":1,"reset":"yes"}"#,
            br#"{"version":2,"reset":true}"#,
            long.as_bytes(),
        ] {
            assert!(
                matches!(parse_events(body), Err(LinkError::Invalid)),
                "{}",
                String::from_utf8_lossy(body)
            );
        }
    }

    /// Every code of the contract with its status; a code under another status, an unknown one or
    /// one in another form is `Other`.
    #[test]
    fn error_codes_need_their_status() {
        for (code, status, expected) in [
            ("unknown-session", 404, ErrorCode::UnknownSession),
            ("ended", 409, ErrorCode::Ended),
            ("too-large", 413, ErrorCode::TooLarge),
            ("invalid", 400, ErrorCode::Invalid),
            ("queue-full", 429, ErrorCode::QueueFull),
            ("busy", 503, ErrorCode::Busy),
            ("bad-request", 400, ErrorCode::BadRequest),
            ("unauthorized", 401, ErrorCode::Other),
            ("unknown-session", 409, ErrorCode::Other),
            ("busy", 200, ErrorCode::Other),
            ("Busy", 503, ErrorCode::Other),
        ] {
            let body = format!(r#"{{"version":1,"error":"{code}"}}"#);
            assert_eq!(ErrorCode::of(status, body.as_bytes()), expected, "{code}");
            if expected != ErrorCode::Other {
                assert_eq!(expected.as_str(), code);
            }
        }
        assert_eq!(ErrorCode::of(503, b"not json"), ErrorCode::Other);
        assert_eq!(ErrorCode::of(503, br#"{"version":1}"#), ErrorCode::Other);
    }

    #[test]
    fn the_debug_folder_is_honored_in_debug_builds_only() {
        let base = PathBuf::from(if cfg!(windows) { r"C:\local" } else { "/local" });
        let test = if cfg!(windows) {
            r"C:\repo\tests\.tmp\hangar"
        } else {
            "/repo/tests/.tmp/hangar"
        };
        let real = base.join("com.feoren.hangar");
        assert_eq!(
            hangar_dir(Some(test.into()), true, Some(base.clone())),
            Some(PathBuf::from(test))
        );
        assert_eq!(
            hangar_dir(Some(test.into()), false, Some(base.clone())),
            Some(real.clone())
        );
        assert_eq!(hangar_dir(None, true, Some(base.clone())), Some(real));
        assert_eq!(hangar_dir(Some("relative".into()), true, Some(base)), None);
        assert_eq!(hangar_dir(None, false, None), None);
        assert!(HANGAR_DIR_ENV.starts_with(crate::family::OWN_PREFIX));
    }

    #[test]
    fn the_client_never_shows_its_token() {
        let token = "abcdef0123456789".repeat(4);
        let client = HangarClient {
            port: 9,
            key: proof::key_with_label(proof::APP_KEY_LABEL, &token),
            token: Zeroizing::new(token.clone()),
        };
        let shown = format!("{client:?}");
        assert!(!shown.contains(&token), "{shown}");
        assert!(shown.contains("port: 9"));
        for error in [
            LinkError::NotRunning,
            LinkError::NotProven,
            LinkError::Busy,
            LinkError::NotDelivered,
            LinkError::Invalid,
            LinkError::Refused(ErrorCode::UnknownSession),
        ] {
            assert!(!error.to_string().contains(&token));
        }
    }
}
