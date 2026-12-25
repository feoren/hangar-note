//! The client of Hangar's chat routes (Hangar's ADR 0052, ADR 0050 and 0056 here): `chat/catalog`
//! (`chat/models` where Hangar does not have it yet), `chat/start`, `chat/next` (a long poll) and
//! `chat/cancel`, over the same proven exchange as the other routes of [`super::client`]. Every
//! answer is checked whole; anything outside the contract refuses it. Hangar is only the line: the
//! prompt is Hangar Note's (`note_chat`), and no text of a note or an answer reaches a log or an
//! error.

use std::collections::HashSet;
use std::time::Duration;

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};
use zeroize::Zeroizing;

use super::client::{HangarClient, LinkError};
use crate::channel;

pub const MODELS_PATH: &str = "/chat/models";
pub const CATALOG_PATH: &str = "/chat/catalog";
pub const START_PATH: &str = "/chat/start";
pub const NEXT_PATH: &str = "/chat/next";
pub const CANCEL_PATH: &str = "/chat/cancel";
/// Hangar's body limit of `chat/start`.
pub const MAX_START_BYTES: usize = 4 * 1024 * 1024;
/// The longest wait of a `chat/next` this client asks for.
pub const MAX_WAIT_MS: u64 = 2_000;
/// The most models one answer may hold; more refuses the answer.
pub const MAX_MODELS: usize = 500;
/// The largest answer of `chat/catalog` that is used. Checked once the answer is read, which the
/// channel's own limit for every route (4 MiB) bounds before.
pub const MAX_CATALOG_BYTES: usize = 512 * 1024;
/// The most providers one catalog may hold; more refuses the answer.
pub const MAX_PROVIDERS: usize = 100;
/// The longest id of a provider.
const MAX_PROVIDER_ID: usize = 32;
/// The most bytes of one piece (Hangar sends at most 10 KiB).
const MAX_PIECE_BYTES: usize = 64 * 1024;
const REQUEST_TIME: Duration = Duration::from_secs(10);
/// Hangar may wait 3 s for a cloud way's check before it answers `models`.
const MODELS_TIME: Duration = Duration::from_secs(15);
const NEXT_MARGIN: Duration = Duration::from_secs(7);
/// A model's name may come from a foreign server: bounded and cleaned before a window sees it.
const MAX_NAME_CHARS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Local,
    Cloud,
}

/// How long a model may think, in ascending order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

impl Effort {
    /// `None` for a level this build does not know.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "xhigh" => Some(Self::XHigh),
            "max" => Some(Self::Max),
            _ => None,
        }
    }
}

/// Whether a provider can answer now, and what is missing if not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProviderState {
    Ready,
    Checking,
    /// A local server that does not answer.
    NotRunning,
    /// No key, or not signed in.
    SignIn,
    NotInstalled,
    /// Hangar cannot run it locked for a note.
    Unsupported,
}

impl ProviderState {
    /// Whether its models may be offered. A missing sign-in or a server that is off can change
    /// at any moment; a program that is missing or cannot be locked gets no note.
    fn offers_models(self) -> bool {
        match self {
            Self::Ready | Self::Checking | Self::NotRunning | Self::SignIn => true,
            Self::NotInstalled | Self::Unsupported => false,
        }
    }
}

/// One way Hangar knows to reach models, also without a model right now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatProvider {
    pub id: String,
    /// Plain text, shown as text only.
    pub name: String,
    pub place: Place,
    pub state: ProviderState,
}

/// The traffic light of a local model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Fit {
    Good,
    Slower,
    TooLarge,
    Unknown,
}

/// One model Hangar can reach. `name` and `source` are plain text, shown as text only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatModel {
    pub id: String,
    pub name: String,
    pub source: String,
    pub place: Place,
    /// A local server on another computer, which may also be one on the internet. The id stays the
    /// same when the person moves the server to another address, so this is read anew before every
    /// send and never remembered with the id.
    pub network: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit: Option<Fit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loaded: Option<bool>,
    /// `false`: the server may cut a long note without a word; also where Hangar says nothing.
    pub length_checked: bool,
    /// Hangar's opaque name for where a text sent to it goes; it changes with place and address.
    pub target: String,
    /// The id of a provider of the same list.
    pub provider: String,
    /// Shown first; the others are below "all models".
    pub recommended: bool,
    /// The levels it takes, ascending; there may be gaps or only one.
    pub efforts: Vec<Effort>,
    /// One of `efforts`; absent where Hangar does not know the provider's own default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_effort: Option<Effort>,
}

impl ChatModel {
    /// Whether a text sent to it stays on this computer.
    pub fn stays_here(&self) -> bool {
        self.place == Place::Local && !self.network
    }

    /// The name consent is asked under; `None` for a model on this computer. A server on another
    /// computer counts per destination, so another address is asked about again.
    pub fn consent_key(&self) -> Option<String> {
        match self.place {
            Place::Cloud => Some(format!("cloud:{}", self.source)),
            Place::Local if self.network => {
                Some(format!("network:{}:{}", self.source, self.target))
            }
            Place::Local => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatModels {
    /// In display order.
    pub providers: Vec<ChatProvider>,
    pub models: Vec<ChatModel>,
    /// `false`: a cloud way is still being checked.
    pub complete: bool,
    /// Hangar left models out of the list.
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

/// One message of a prompt. No `Debug`: it holds a note's text.
#[derive(Serialize)]
pub struct Message {
    pub role: Role,
    #[serde(serialize_with = "secret")]
    pub content: Zeroizing<String>,
}

fn secret<S: Serializer>(text: &Zeroizing<String>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(text)
}

/// Why a run failed (the codes of `reason: "failed"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Failure {
    Unreachable,
    SignIn,
    NoCredit,
    RateLimited,
    TooLong,
    Rejected,
    Outdated,
    TimedOut,
    Unsafe,
    /// Also every code this build does not know.
    Provider,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunEnd {
    Finished,
    Length,
    Cancelled,
    Failed(Failure),
}

/// One answer of `chat/next`.
#[derive(Debug)]
pub struct Piece {
    /// Sent back with the next call.
    pub cursor: String,
    pub text: Zeroizing<String>,
    /// Set with the last piece.
    pub end: Option<RunEnd>,
}

/// Why a chat call gave no usable answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatError {
    /// No Hangar, or one without a channel or a proof.
    Unreachable,
    /// `retry_ms`: Hangar said when to come back (too many starts, or a limit of the hour for
    /// cloud models). It is told to the person; nothing retries on its own.
    Busy {
        retry_ms: Option<u64>,
    },
    /// Sent, but not confirmed.
    NotDelivered,
    /// A Hangar older than these routes (`unknown-route`).
    Outdated,
    UnknownModel,
    UnknownRun,
    /// The model goes elsewhere than the start named. Nothing was sent.
    TargetChanged,
    TooLong,
    /// An answer outside the contract or a refusal this build has no other word for.
    Refused,
}

impl From<LinkError> for ChatError {
    fn from(error: LinkError) -> Self {
        match error {
            LinkError::NotRunning | LinkError::NotProven => Self::Unreachable,
            LinkError::Busy => Self::Busy { retry_ms: None },
            LinkError::NotDelivered => Self::NotDelivered,
            LinkError::Refused(_) | LinkError::Invalid | LinkError::Io(_) => Self::Refused,
        }
    }
}

const UNKNOWN_ROUTE: &str = "unknown-route";

/// Whether a proven refusal says that this Hangar does not have the route at all.
fn no_such_route(status: u16, body: &[u8]) -> bool {
    status == 404
        && serde_json::from_slice::<Value>(body)
            .is_ok_and(|value| value.get("error").and_then(Value::as_str) == Some(UNKNOWN_ROUTE))
}

/// The error of a proven refusal: a code counts only with the status the contract gives it.
fn refusal(status: u16, body: &[u8]) -> ChatError {
    let value = serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
    match (status, value.get("error").and_then(Value::as_str)) {
        (404, Some(UNKNOWN_ROUTE)) | (400, Some("unsupported-version")) => ChatError::Outdated,
        (404, Some("unknown-model")) => ChatError::UnknownModel,
        (404, Some("unknown-run")) => ChatError::UnknownRun,
        (409, Some("target-changed")) => ChatError::TargetChanged,
        (503, Some("busy")) => ChatError::Busy {
            retry_ms: value.get("retryMs").and_then(Value::as_u64),
        },
        (413, Some("too-large")) => ChatError::TooLong,
        _ => ChatError::Refused,
    }
}

fn object(body: &[u8]) -> Result<Map<String, Value>, ChatError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| ChatError::Refused)?;
    let Value::Object(object) = value else {
        return Err(ChatError::Refused);
    };
    if object.get("version").and_then(Value::as_u64) != Some(1) {
        return Err(ChatError::Refused);
    }
    Ok(object)
}

fn printable(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && text.bytes().all(|b| (0x21..0x7f).contains(&b))
}

/// A name for the window: no control, invisible or direction characters, bounded.
fn shown(text: &str) -> Option<String> {
    let kept: String = text
        .chars()
        .filter(|c| !c.is_control() && !super::text::hides_in_name(*c))
        .take(MAX_NAME_CHARS)
        .collect();
    let kept = kept.trim().to_owned();
    (!kept.is_empty()).then_some(kept)
}

/// What `chat/catalog` says about a model beyond `chat/models`.
struct Offer {
    provider: String,
    recommended: bool,
    efforts: Vec<Effort>,
    default_effort: Option<Effort>,
}

fn place_of(entry: &Value) -> Result<Place, ChatError> {
    match entry.get("place").and_then(Value::as_str) {
        Some("local") => Ok(Place::Local),
        Some("cloud") => Ok(Place::Cloud),
        _ => Err(ChatError::Refused),
    }
}

/// The answer of `chat/models`. It names no providers: they come from the sources of its models,
/// which are all ready and few enough to be shown first.
pub fn parse_models(body: &[u8]) -> Result<ChatModels, ChatError> {
    let top = object(body)?;
    let mut providers: Vec<ChatProvider> = Vec::new();
    let mut list = read_list(&top, |_, source, place| {
        let known = providers
            .iter()
            .find(|each| each.name == source && each.place == place);
        let provider = match known {
            Some(known) => known.id.clone(),
            None => {
                let id = provider_id(source, &providers);
                providers.push(ChatProvider {
                    id: id.clone(),
                    name: source.to_owned(),
                    place,
                    state: ProviderState::Ready,
                });
                id
            }
        };
        Ok(Offer {
            provider,
            recommended: true,
            efforts: Vec::new(),
            default_effort: None,
        })
    })?;
    list.providers = providers;
    Ok(list)
}

/// An id for a source that `chat/models` only names, unlike those in `taken`.
fn provider_id(source: &str, taken: &[ChatProvider]) -> String {
    let mut base: String = source
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(MAX_PROVIDER_ID - 4)
        .collect();
    base = base.trim_matches('-').to_owned();
    if base.is_empty() {
        base.push_str("provider");
    }
    let mut id = base.clone();
    let mut number = 1;
    while taken.iter().any(|each| each.id == id) {
        number += 1;
        id = format!("{base}-{number}");
    }
    id
}

/// The answer of `chat/catalog`.
pub fn parse_catalog(body: &[u8]) -> Result<ChatModels, ChatError> {
    let top = object(body)?;
    let entries = top
        .get("providers")
        .and_then(Value::as_array)
        .filter(|list| list.len() <= MAX_PROVIDERS)
        .ok_or(ChatError::Refused)?;
    let mut providers: Vec<ChatProvider> = Vec::with_capacity(entries.len());
    for entry in entries {
        let text = |name: &str| entry.get(name).and_then(Value::as_str);
        let id = text("id")
            .filter(|id| printable(id, MAX_PROVIDER_ID))
            .filter(|id| !providers.iter().any(|each| each.id == *id))
            .ok_or(ChatError::Refused)?;
        providers.push(ChatProvider {
            id: id.to_owned(),
            name: text("name").and_then(shown).ok_or(ChatError::Refused)?,
            place: place_of(entry)?,
            state: match text("state") {
                Some("ready") => ProviderState::Ready,
                Some("checking") => ProviderState::Checking,
                Some("notRunning") => ProviderState::NotRunning,
                Some("signIn") => ProviderState::SignIn,
                Some("notInstalled") => ProviderState::NotInstalled,
                Some("unsupported") => ProviderState::Unsupported,
                _ => return Err(ChatError::Refused),
            },
        });
    }
    let mut list = read_list(&top, |entry, source, place| {
        // A model listed below a provider of another place would be shown as staying here.
        let provider = entry
            .get("provider")
            .and_then(Value::as_str)
            .and_then(|id| providers.iter().find(|each| each.id == id))
            .filter(|provider| provider.place == place)
            // The window shows the provider's name, the consent is kept under the source.
            .filter(|provider| place == Place::Local || provider.name == source)
            .ok_or(ChatError::Refused)?;
        let efforts = match entry.get("efforts") {
            None => Vec::new(),
            Some(value) => efforts_of(value)?,
        };
        let default_effort = match entry.get("defaultEffort") {
            None => None,
            Some(value) => Effort::parse(value.as_str().ok_or(ChatError::Refused)?),
        };
        if default_effort.is_some_and(|level| !efforts.contains(&level)) {
            return Err(ChatError::Refused);
        }
        Ok(Offer {
            provider: provider.id.clone(),
            recommended: entry
                .get("recommended")
                .and_then(Value::as_bool)
                .ok_or(ChatError::Refused)?,
            efforts,
            default_effort,
        })
    })
    // A list without destinations is an older Hangar's; the catalog always has them.
    .map_err(|_| ChatError::Refused)?;
    list.models.retain(|model| {
        providers
            .iter()
            .any(|each| each.id == model.provider && each.state.offers_models())
    });
    Ok(ChatModels { providers, ..list })
}

/// The levels of a model, ascending and each once. One this build does not know is left out.
fn efforts_of(value: &Value) -> Result<Vec<Effort>, ChatError> {
    let mut efforts = Vec::new();
    for level in value.as_array().ok_or(ChatError::Refused)? {
        efforts.extend(Effort::parse(level.as_str().ok_or(ChatError::Refused)?));
    }
    efforts.sort_unstable();
    efforts.dedup();
    Ok(efforts)
}

/// What both lists have in common; `offer` reads or derives the rest of a model from its entry,
/// its source and its place. The providers stay with the caller.
fn read_list(
    top: &Map<String, Value>,
    mut offer: impl FnMut(&Value, &str, Place) -> Result<Offer, ChatError>,
) -> Result<ChatModels, ChatError> {
    let complete = top
        .get("complete")
        .and_then(Value::as_bool)
        .ok_or(ChatError::Refused)?;
    let list = top
        .get("models")
        .and_then(Value::as_array)
        .filter(|list| list.len() <= MAX_MODELS)
        .ok_or(ChatError::Refused)?;
    let mut seen = HashSet::new();
    let mut models = Vec::with_capacity(list.len());
    for entry in list {
        let text = |name: &str| entry.get(name).and_then(Value::as_str);
        let id = text("id")
            .filter(|id| printable(id, 128))
            .ok_or(ChatError::Refused)?;
        if !seen.insert(id) {
            return Err(ChatError::Refused);
        }
        let place = place_of(entry)?;
        let fit = match entry.get("fit") {
            None => None,
            Some(value) => Some(match value.as_str() {
                Some("good") => Fit::Good,
                Some("slower") => Fit::Slower,
                Some("tooLarge") => Fit::TooLarge,
                Some("unknown") => Fit::Unknown,
                _ => return Err(ChatError::Refused),
            }),
        };
        let loaded = match entry.get("loaded") {
            None => None,
            Some(value) => Some(value.as_bool().ok_or(ChatError::Refused)?),
        };
        // A Hangar that does not name destinations cannot keep what was shown.
        let target = match entry.get("target") {
            None => return Err(ChatError::Outdated),
            Some(value) => value
                .as_str()
                .filter(|target| printable(target, 64))
                .ok_or(ChatError::Refused)?,
        };
        let source = text("source").and_then(shown).ok_or(ChatError::Refused)?;
        let offer = offer(entry, &source, place)?;
        models.push(ChatModel {
            id: id.to_owned(),
            name: text("name").and_then(shown).ok_or(ChatError::Refused)?,
            source,
            place,
            network: entry
                .get("network")
                .and_then(Value::as_bool)
                .ok_or(ChatError::Refused)?,
            fit,
            loaded,
            length_checked: entry.get("lengthChecked").and_then(Value::as_bool) == Some(true),
            target: target.to_owned(),
            provider: offer.provider,
            recommended: offer.recommended,
            efforts: offer.efforts,
            default_effort: offer.default_effort,
        });
    }
    // Added later (Hangar's ADR 0052): absent means nothing was said.
    let truncated = top.get("truncated").and_then(Value::as_bool) == Some(true);
    Ok(ChatModels {
        providers: Vec::new(),
        models,
        complete,
        truncated,
    })
}

pub fn parse_run(body: &[u8]) -> Result<String, ChatError> {
    object(body)?
        .get("run")
        .and_then(Value::as_str)
        .filter(|run| printable(run, 64))
        .map(str::to_owned)
        .ok_or(ChatError::Refused)
}

pub fn parse_piece(body: &[u8]) -> Result<Piece, ChatError> {
    let mut top = object(body)?;
    let cursor = top
        .get("cursor")
        .and_then(Value::as_str)
        .filter(|cursor| printable(cursor, 64))
        .map(str::to_owned)
        .ok_or(ChatError::Refused)?;
    let done = top
        .get("done")
        .and_then(Value::as_bool)
        .ok_or(ChatError::Refused)?;
    let end = if done {
        Some(match top.get("reason").and_then(Value::as_str) {
            Some("finished") => RunEnd::Finished,
            Some("length") => RunEnd::Length,
            Some("cancelled") => RunEnd::Cancelled,
            Some("failed") => RunEnd::Failed(match top.get("code").and_then(Value::as_str) {
                Some("unreachable") => Failure::Unreachable,
                Some("sign-in") => Failure::SignIn,
                Some("no-credit") => Failure::NoCredit,
                Some("rate-limited") => Failure::RateLimited,
                Some("too-long") => Failure::TooLong,
                Some("rejected") => Failure::Rejected,
                Some("outdated") => Failure::Outdated,
                Some("timed-out") => Failure::TimedOut,
                Some("unsafe") => Failure::Unsafe,
                _ => Failure::Provider,
            }),
            _ => return Err(ChatError::Refused),
        })
    } else {
        None
    };
    let text = match top.remove("text") {
        Some(Value::String(text)) if text.len() <= MAX_PIECE_BYTES => Zeroizing::new(text),
        _ => return Err(ChatError::Refused),
    };
    Ok(Piece { cursor, text, end })
}

impl HangarClient {
    fn chat_call(
        &self,
        path: &str,
        body: &[u8],
        time: Duration,
    ) -> Result<Zeroizing<Vec<u8>>, ChatError> {
        let answer = self.exchange(path, body, time, None)?;
        if answer.status == 200 {
            Ok(answer.body)
        } else {
            Err(refusal(answer.status, &answer.body))
        }
    }

    /// Every model Hangar reaches: `chat/catalog`, or `chat/models` of a Hangar that does not know
    /// that route. Asked anew each time, since Hangar may be updated in between; any other
    /// failure of the catalog is one, so a broken answer is never papered over.
    pub fn chat_models(&self) -> Result<ChatModels, ChatError> {
        let body = serde_json::json!({ "version": 1 }).to_string();
        let answer = self.exchange(CATALOG_PATH, body.as_bytes(), MODELS_TIME, None)?;
        if answer.body.len() > MAX_CATALOG_BYTES {
            return Err(ChatError::Refused);
        }
        if answer.status == 200 {
            return parse_catalog(&answer.body);
        }
        if !no_such_route(answer.status, &answer.body) {
            return Err(refusal(answer.status, &answer.body));
        }
        parse_models(&self.chat_call(MODELS_PATH, body.as_bytes(), MODELS_TIME)?)
    }

    /// Starts a run and returns its id. `effort` is one the fresh list names for the model: an
    /// older Hangar refuses the unknown field, so without one it is not sent at all. The body
    /// holds a note's text: built in a wiped buffer.
    pub fn chat_start(
        &self,
        model: &str,
        target: &str,
        effort: Option<Effort>,
        messages: &[Message],
    ) -> Result<String, ChatError> {
        #[derive(Serialize)]
        struct Out<'a> {
            version: u64,
            model: &'a str,
            target: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            effort: Option<Effort>,
            messages: &'a [Message],
        }
        let body = channel::to_json_wiped(
            &Out {
                version: 1,
                model,
                target,
                effort,
                messages,
            },
            false,
        )
        .map_err(|_| ChatError::Refused)?;
        if body.len() > MAX_START_BYTES {
            return Err(ChatError::TooLong);
        }
        parse_run(&self.chat_call(START_PATH, &body, REQUEST_TIME)?)
    }

    pub fn chat_next(
        &self,
        run: &str,
        cursor: Option<&str>,
        wait_ms: u64,
    ) -> Result<Piece, ChatError> {
        let wait_ms = wait_ms.min(MAX_WAIT_MS);
        let body = serde_json::json!({
            "version": 1,
            "run": run,
            "cursor": cursor,
            "waitMs": wait_ms,
        })
        .to_string();
        let time = Duration::from_millis(wait_ms) + NEXT_MARGIN;
        parse_piece(&self.chat_call(NEXT_PATH, body.as_bytes(), time)?)
    }

    pub fn chat_cancel(&self, run: &str) -> Result<(), ChatError> {
        let body = serde_json::json!({ "version": 1, "run": run }).to_string();
        self.chat_call(CANCEL_PATH, body.as_bytes(), REQUEST_TIME)?;
        Ok(())
    }
}
