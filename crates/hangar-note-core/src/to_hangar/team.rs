//! The client of Hangar's team routes (Hangar's ADR 0036, "Team routes for Hangar Note"; ADR 0022
//! of this repository): `team/status`, `team/open` and `team/seal` on Hangar's own channel. Hangar
//! keeps the team's notes key ring in its process and only transforms bytes; Hangar Note reads and
//! writes every `.note` file itself (module `vault`).
//!
//! - Every call is one proven exchange (`channel::exchange`): a hello with a fresh nonce and no
//!   token, then the request with a new nonce and `teamToken`, on the same connection. The proof
//!   of every answer is keyed from `token` with [`proof::APP_KEY_LABEL`]; `teamToken` only admits
//!   the request, and `token` is never sent to a team route.
//! - Every answer is checked whole: `version` 1, every field from its documented set, the results
//!   of `team/open` one per entry in the order sent, a sealed file that reads as a `.note` header
//!   of format 1. Anything else refuses the whole answer ([`TeamError::Invalid`]); unknown fields
//!   are ignored (additive). An error code counts only with the status the contract gives it.
//! - Note bytes and plaintexts travel as base64url without padding (RFC 4648 section 5), decoded
//!   strictly (`data_encoding::BASE64URL_NOPAD`: no padding, no other alphabet, no white space, no
//!   non-zero trailing bits). Request bodies, decoded plaintexts and answer bodies live in
//!   `Zeroizing` buffers of their final size; the base64url fields of an answer are borrowed from
//!   its wiped buffer, never copied. Nothing of a request or an answer is logged.
//! - At most one `team/open` and one `team/seal` run at a time (Hangar has two team slots); a
//!   `busy` with `retryMs` holds that route back locally until the time is over, so waiting never
//!   grows Hangar's count.

use std::collections::{HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use data_encoding::BASE64URL_NOPAD;
use hangar_team_crypto::notes::{self as crypto, VaultId, MAX_FILE_LEN, MAX_PLAINTEXT};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::client::MAX_ID;
use crate::channel::{self, exchange, proof, ExchangeError, Peer};
use crate::fsio::lock;

pub const STATUS_PATH: &str = "/team/status";
pub const OPEN_PATH: &str = "/team/open";
pub const SEAL_PATH: &str = "/team/seal";
pub const MESSAGE_VERSION: u64 = 1;
/// The revision of the team routes this client speaks (`revision` in `team/status`).
pub const REVISION: u64 = 1;
/// Body limit of `team/status` (Hangar's `MAX_BODY_BYTES`).
pub const MAX_STATUS_BODY: usize = 64 * 1024;
/// Body limit of `team/open` and `team/seal`, both ways.
pub const MAX_TEAM_BODY: usize = 4 * 1024 * 1024;
/// Entries one `team/open` holds at most.
pub const MAX_OPEN_ENTRIES: usize = 64;
/// The longest wait a `retryMs` may ask for (Hangar's rate window).
pub const MAX_RETRY: Duration = Duration::from_secs(60);
/// `reseal` calls this client makes in [`RESEAL_WINDOW`] at most: half of Hangar's 60, so a
/// re-encryption after a key change never crowds out the person's own saves.
pub const MAX_RESEALS: usize = 30;
pub const RESEAL_WINDOW: Duration = Duration::from_secs(60);
/// How long after a team area was shown the `events` poll keeps running for it.
pub const INTEREST: Duration = Duration::from_secs(60);
/// How long after a refused seal the `events` poll keeps running for the save that waits. The
/// window tries such a save again every 30 s, which refreshes this; a save nobody tries again
/// (its page was left) stops the poll after this time.
pub const SAVE_INTEREST: Duration = Duration::from_secs(90);
/// The longest `by` of an answer this app names a copy after, in characters; a longer one reads
/// as no name.
const MAX_BY_CHARS: usize = 256;
/// The longest error code kept from an answer.
const MAX_CODE: usize = 32;
/// `team/status` resolves the folder with git; Hangar Note waits at most this.
const STATUS_TIME: Duration = Duration::from_secs(15);
/// `team/open` and `team/seal` carry up to 4 MiB and run the AEAD over up to 2 MiB.
const TEAM_TIME: Duration = Duration::from_secs(30);

/// Every error code of the team routes (Hangar's ADR 0036, "Order of checks"), with its status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamCode {
    Forbidden,
    UnsupportedMediaType,
    BadRequest,
    Unauthorized,
    TooLarge,
    Busy,
    UnknownRoute,
    UnsupportedVersion,
    Invalid,
    UnknownFolder,
    UnknownVault,
    NewerFormat,
    Damaged,
    VaultChanged,
    NotTeam,
    NotMember,
    NotLinked,
    Waiting,
    OldServer,
    Renewing,
    Stale,
    Unreadable,
    UnknownKey,
    OldKey,
    NotSeen,
    NotOld,
    Internal,
    /// Any other code, or a documented one under another status.
    Other,
}

const CODES: [(TeamCode, &str, u16); 27] = [
    (TeamCode::Forbidden, "forbidden", 403),
    (
        TeamCode::UnsupportedMediaType,
        "unsupported-media-type",
        415,
    ),
    (TeamCode::BadRequest, "bad-request", 400),
    (TeamCode::Unauthorized, "unauthorized", 401),
    (TeamCode::TooLarge, "too-large", 413),
    (TeamCode::Busy, "busy", 503),
    (TeamCode::UnknownRoute, "unknown-route", 404),
    (TeamCode::UnsupportedVersion, "unsupported-version", 400),
    (TeamCode::Invalid, "invalid", 400),
    (TeamCode::UnknownFolder, "unknown-folder", 404),
    (TeamCode::UnknownVault, "unknown-vault", 404),
    (TeamCode::NewerFormat, "newer-format", 409),
    (TeamCode::Damaged, "damaged", 409),
    (TeamCode::VaultChanged, "vault-changed", 409),
    (TeamCode::NotTeam, "not-team", 409),
    (TeamCode::NotMember, "not-member", 409),
    (TeamCode::NotLinked, "not-linked", 409),
    (TeamCode::Waiting, "waiting", 409),
    (TeamCode::OldServer, "old-server", 409),
    (TeamCode::Renewing, "renewing", 409),
    (TeamCode::Stale, "stale", 409),
    (TeamCode::Unreadable, "unreadable", 409),
    (TeamCode::UnknownKey, "unknown-key", 409),
    (TeamCode::OldKey, "old-key", 409),
    (TeamCode::NotSeen, "not-seen", 409),
    (TeamCode::NotOld, "not-old", 409),
    (TeamCode::Internal, "internal", 500),
];

impl TeamCode {
    pub fn as_str(self) -> &'static str {
        CODES
            .iter()
            .find(|(code, ..)| *code == self)
            .map_or("other", |(_, text, _)| text)
    }

    /// The HTTP status the contract gives this code (0 for [`TeamCode::Other`]).
    pub fn status(self) -> u16 {
        CODES
            .iter()
            .find(|(code, ..)| *code == self)
            .map_or(0, |(.., status)| *status)
    }

    fn parse(text: &str) -> Self {
        CODES
            .iter()
            .find(|(_, name, _)| *name == text)
            .map_or(Self::Other, |(code, ..)| *code)
    }

    /// Codes that, with `"from": true`, are about the file in `from` (steps 23 and 24).
    fn may_name_from(self) -> bool {
        matches!(
            self,
            Self::Unreadable
                | Self::NewerFormat
                | Self::UnknownKey
                | Self::OldKey
                | Self::NotSeen
                | Self::NotOld
        )
    }
}

/// A proven refusal: its code, whether it is about the file in `from`, and how long a rate `busy`
/// asks to wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    pub code: TeamCode,
    pub from: bool,
    pub retry: Option<Duration>,
}

impl Refusal {
    /// The refusal of a proven answer that is not 200: a code only with the status the contract
    /// gives it, `from` only on the codes of steps 23 and 24, `retryMs` only on `busy`.
    pub fn of(status: u16, body: &[u8]) -> Self {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ErrorIn<'a> {
            version: u64,
            #[serde(borrow)]
            error: &'a str,
            #[serde(default)]
            from: Option<bool>,
            #[serde(default)]
            retry_ms: Option<u64>,
        }
        let other = Self {
            code: TeamCode::Other,
            from: false,
            retry: None,
        };
        let Ok(parsed) = serde_json::from_slice::<ErrorIn<'_>>(body) else {
            return other;
        };
        let wellformed = parsed.version == MESSAGE_VERSION
            && !parsed.error.is_empty()
            && parsed.error.len() <= MAX_CODE
            && parsed
                .error
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'-');
        if !wellformed {
            return other;
        }
        let code = TeamCode::parse(parsed.error);
        if code == TeamCode::Other || code.status() != status {
            return other;
        }
        let retry = (code == TeamCode::Busy)
            .then_some(parsed.retry_ms)
            .flatten()
            .map(|ms| Duration::from_millis(ms).min(MAX_RETRY));
        Self {
            code,
            from: code.may_name_from() && parsed.from == Some(true),
            retry,
        }
    }
}

/// Why a team call gave no usable answer. Never carries a token, a nonce, a path or a body.
#[derive(Debug, thiserror::Error)]
pub enum TeamError {
    /// No `endpoint.json`, one that breaks a rule, or nothing listens on its port.
    #[error("Hangar is not running or serves no channel")]
    NotRunning,
    /// Something answered the hello without a valid proof: only the nonce went out.
    #[error("the program on Hangar's port did not prove itself")]
    NotProven,
    /// Hangar takes no team call now (no slot, its rate, or this client's own wait after a
    /// `retryMs`); `retry` is how long Hangar asked to wait.
    #[error("Hangar is busy")]
    Busy { retry: Option<Duration> },
    /// The request went out, but no proven answer came back.
    #[error("Hangar did not confirm the request")]
    NotDelivered,
    /// A proven refusal.
    #[error("Hangar refused the request: {}", .0.code.as_str())]
    Refused(Refusal),
    /// A proven answer that breaks the contract.
    #[error("Hangar sent an answer this version does not understand")]
    Invalid,
    /// The request would exceed a limit of the contract; nothing was sent.
    #[error("the request is larger than Hangar takes")]
    TooLarge,
    #[error("the request could not be built: {0}")]
    Io(io::Error),
}

impl TeamError {
    /// A proven refusal with `code`.
    pub fn refused(&self, code: TeamCode) -> bool {
        matches!(self, Self::Refused(refusal) if refusal.code == code)
    }
}

impl From<ExchangeError> for TeamError {
    fn from(error: ExchangeError) -> Self {
        match error {
            ExchangeError::NotRunning => Self::NotRunning,
            ExchangeError::NotProven => Self::NotProven,
            ExchangeError::Busy => Self::Busy { retry: None },
            ExchangeError::Unconfirmed | ExchangeError::Io(_) => Self::NotDelivered,
        }
    }
}

/// `reason` of a locked team vault (`LockReason` in Hangar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockedReason {
    /// A team this person is not in.
    Team,
    /// This clone is not linked to the team.
    Link,
    /// No key on this computer yet.
    Waiting,
    /// The team's relay speaks protocol 1.
    OldServer,
}

/// `save` of an unlocked team vault: Hangar's save rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveRule {
    Ok,
    /// This run's verified log refuses saving: an owner or admin has to renew the key.
    Renewing,
    /// No verified log in this run and the stored decision refuses saving.
    Stale,
}

/// `state` of `team/status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamState {
    Unavailable,
    Off,
    Solo {
        vault: VaultId,
    },
    NewerFormat,
    Damaged,
    Locked {
        reason: LockedReason,
        vault: VaultId,
    },
    Unlocked {
        vault: VaultId,
        save: SaveRule,
        verified: bool,
    },
}

/// The answer of `team/status`, checked whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamStatus {
    pub revision: u64,
    pub state: TeamState,
    pub manager: bool,
    pub linked: bool,
}

/// Why one entry of `team/open` did not open; the others still do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryError {
    /// Malformed, does not decrypt, or not this note id or vault.
    Unreadable,
    /// The header names a format above 1.
    NewerFormat,
    /// The ring has no key of that id (it may arrive once Hangar is connected).
    UnknownKey,
}

/// One result of `team/open`. `Debug` shows nothing of the plaintext.
pub enum Opened {
    Plain {
        /// The exact plaintext: meta line, LF, Markdown.
        plain: Zeroizing<Vec<u8>>,
        /// Sealed with a key other than the ring's newest.
        old_key: bool,
        /// The file's bytes are in the vault's seen ledger after this call.
        seen: bool,
    },
    Failed(EntryError),
}

impl std::fmt::Debug for Opened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Plain { old_key, seen, .. } => f
                .debug_struct("Plain")
                .field("old_key", old_key)
                .field("seen", seen)
                .finish_non_exhaustive(),
            Self::Failed(error) => f.debug_tuple("Failed").field(error).finish(),
        }
    }
}

/// What `team/seal` is asked to do (Hangar's ADR 0036, "`team/seal`").
#[derive(Clone, Copy)]
pub enum Seal<'a> {
    /// The person's own write (a new note, an edit, a rename): `plain` with `by` empty.
    Write { note: &'a str, plain: &'a [u8] },
    /// The copy of a Git conflict's other side, under the new id `note`, titled `title`.
    Copy {
        note: &'a str,
        from: (&'a str, &'a [u8]),
        title: &'a str,
    },
    /// A trashed note under the new id `note`, its own id being taken again.
    Restore {
        note: &'a str,
        from: (&'a str, &'a [u8]),
    },
    /// A known note moved off an old key, under its own id, plaintext unchanged.
    Reseal { from: (&'a str, &'a [u8]) },
}

impl Seal<'_> {
    fn kind(&self) -> &'static str {
        match self {
            Self::Write { .. } => "write",
            Self::Copy { .. } => "copy",
            Self::Restore { .. } => "restore",
            Self::Reseal { .. } => "reseal",
        }
    }

    /// The id of the file the answer must name.
    fn note(&self) -> &str {
        match self {
            Self::Write { note, .. } | Self::Copy { note, .. } | Self::Restore { note, .. } => note,
            Self::Reseal { from } => from.0,
        }
    }
}

/// The answer of `team/seal`: the new `.note` file to write, its id, and the name Hangar put into
/// its plaintext (empty without a display name).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealed {
    pub note: String,
    pub file: Vec<u8>,
    pub by: String,
}

/// `bytes` as base64url without padding, in a wiped buffer of its final size.
pub fn encode(bytes: &[u8]) -> Zeroizing<String> {
    let mut out = Zeroizing::new(vec![0u8; BASE64URL_NOPAD.encode_len(bytes.len())]);
    BASE64URL_NOPAD.encode_mut(bytes, &mut out);
    // The alphabet is ASCII, so the bytes are UTF-8; the vector moves into the string unchanged.
    let vec = std::mem::take(&mut *out);
    Zeroizing::new(String::from_utf8(vec).unwrap_or_default())
}

/// Strict base64url without padding, at most `max` decoded bytes; `None` for anything else.
pub fn decode(text: &str, max: usize) -> Option<Zeroizing<Vec<u8>>> {
    let len = BASE64URL_NOPAD.decode_len(text.len()).ok()?;
    if len > max {
        return None;
    }
    let mut out = Zeroizing::new(vec![0u8; len]);
    let written = BASE64URL_NOPAD.decode_mut(text.as_bytes(), &mut out).ok()?;
    out.truncate(written);
    Some(out)
}

fn vault_of(text: Option<&str>) -> Result<VaultId, TeamError> {
    text.filter(|hex| {
        hex.len() == 32
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
    .and_then(VaultId::from_hex)
    .ok_or(TeamError::Invalid)
}

/// The answer of `team/status`, checked whole: every state with exactly the fields it names.
pub fn parse_status(body: &[u8]) -> Result<TeamStatus, TeamError> {
    #[derive(Deserialize)]
    struct StatusIn<'a> {
        version: u64,
        revision: u64,
        #[serde(borrow)]
        state: &'a str,
        #[serde(borrow, default)]
        reason: Option<&'a str>,
        #[serde(borrow, default)]
        vault: Option<&'a str>,
        #[serde(borrow, default)]
        save: Option<&'a str>,
        #[serde(default)]
        verified: Option<bool>,
        manager: bool,
        linked: bool,
    }
    let parsed: StatusIn<'_> = serde_json::from_slice(body).map_err(|_| TeamError::Invalid)?;
    if parsed.version != MESSAGE_VERSION || parsed.revision == 0 || parsed.revision > MAX_ID {
        return Err(TeamError::Invalid);
    }
    let unlocked = parsed.state == "unlocked";
    if !unlocked && (parsed.save.is_some() || parsed.verified.is_some()) {
        return Err(TeamError::Invalid);
    }
    if parsed.state != "locked" && parsed.reason.is_some() {
        return Err(TeamError::Invalid);
    }
    let no_vault = |state: TeamState| match parsed.vault {
        None => Ok(state),
        Some(_) => Err(TeamError::Invalid),
    };
    let state = match parsed.state {
        "unavailable" => no_vault(TeamState::Unavailable)?,
        "off" => no_vault(TeamState::Off)?,
        "newerFormat" => no_vault(TeamState::NewerFormat)?,
        "damaged" => no_vault(TeamState::Damaged)?,
        "solo" => TeamState::Solo {
            vault: vault_of(parsed.vault)?,
        },
        "locked" => TeamState::Locked {
            reason: match parsed.reason {
                Some("team") => LockedReason::Team,
                Some("link") => LockedReason::Link,
                Some("waiting") => LockedReason::Waiting,
                Some("oldServer") => LockedReason::OldServer,
                _ => return Err(TeamError::Invalid),
            },
            vault: vault_of(parsed.vault)?,
        },
        "unlocked" => TeamState::Unlocked {
            vault: vault_of(parsed.vault)?,
            save: match parsed.save {
                Some("ok") => SaveRule::Ok,
                Some("renewing") => SaveRule::Renewing,
                Some("stale") => SaveRule::Stale,
                _ => return Err(TeamError::Invalid),
            },
            verified: parsed.verified.ok_or(TeamError::Invalid)?,
        },
        _ => return Err(TeamError::Invalid),
    };
    Ok(TeamStatus {
        revision: parsed.revision,
        state,
        manager: parsed.manager,
        linked: parsed.linked,
    })
}

/// The answer of `team/open` for the entries `asked` (their ids, in the order sent), checked
/// whole: one result per entry in that order, each either a plaintext with both marks or one of
/// the entry codes. A plaintext that is no strict base64url or above `MAX_PLAINTEXT`, a result for
/// another id, a missing mark or a result that is neither refuses the whole answer. An entry code
/// this version does not know reads as `unreadable`.
pub fn parse_open(body: &[u8], asked: &[&str]) -> Result<Vec<Opened>, TeamError> {
    #[derive(Deserialize)]
    struct OpenIn<'a> {
        version: u64,
        #[serde(borrow)]
        results: Vec<EntryIn<'a>>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct EntryIn<'a> {
        #[serde(borrow)]
        note: &'a str,
        #[serde(borrow, default)]
        plain: Option<&'a str>,
        #[serde(default)]
        old_key: Option<bool>,
        #[serde(default)]
        seen: Option<bool>,
        #[serde(borrow, default)]
        error: Option<&'a str>,
    }
    let parsed: OpenIn<'_> = serde_json::from_slice(body).map_err(|_| TeamError::Invalid)?;
    if parsed.version != MESSAGE_VERSION || parsed.results.len() != asked.len() {
        return Err(TeamError::Invalid);
    }
    let mut opened = Vec::with_capacity(asked.len());
    for (entry, id) in parsed.results.iter().zip(asked) {
        if entry.note != *id {
            return Err(TeamError::Invalid);
        }
        let result = match (entry.plain, entry.old_key, entry.seen, entry.error) {
            (Some(plain), Some(old_key), Some(seen), None) => Opened::Plain {
                plain: decode(plain, MAX_PLAINTEXT).ok_or(TeamError::Invalid)?,
                old_key,
                seen,
            },
            (None, None, None, Some(code)) => {
                if code.is_empty()
                    || code.len() > MAX_CODE
                    || !code.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
                {
                    return Err(TeamError::Invalid);
                }
                Opened::Failed(match code {
                    "newer-format" => EntryError::NewerFormat,
                    "unknown-key" => EntryError::UnknownKey,
                    _ => EntryError::Unreadable,
                })
            }
            _ => return Err(TeamError::Invalid),
        };
        opened.push(result);
    }
    Ok(opened)
}

/// The answer of `team/seal` for a seal of the file `note`, checked whole: the same id, a file of
/// at most 2 MiB whose header is a `.note` header of format 1. A `by` above [`MAX_BY_CHARS`] or
/// with a control character reads as empty (no name).
pub fn parse_sealed(body: &[u8], note: &str) -> Result<Sealed, TeamError> {
    #[derive(Deserialize)]
    struct SealedIn<'a> {
        version: u64,
        #[serde(borrow)]
        note: &'a str,
        #[serde(borrow)]
        file: &'a str,
        by: String,
    }
    let parsed: SealedIn<'_> = serde_json::from_slice(body).map_err(|_| TeamError::Invalid)?;
    if parsed.version != MESSAGE_VERSION || parsed.note != note {
        return Err(TeamError::Invalid);
    }
    let file = decode(parsed.file, MAX_FILE_LEN).ok_or(TeamError::Invalid)?;
    if crypto::note_header(&file).is_err() {
        return Err(TeamError::Invalid);
    }
    // `by` only names copies here; the sealed file carries Hangar's name inside the encryption
    // anyway. A name this app would not put into a title counts as no name, never as a refusal,
    // so a person Hangar lets save can always save here too (condition 2 of ADR 0002).
    let by = if parsed.by.chars().count() > MAX_BY_CHARS || parsed.by.chars().any(char::is_control)
    {
        String::new()
    } else {
        parsed.by
    };
    Ok(Sealed {
        note: parsed.note.to_owned(),
        file: file.to_vec(),
        by,
    })
}

/// Which of the three routes a local wait belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    Status = 0,
    Open = 1,
    Seal = 2,
}

#[derive(Debug, Default)]
struct Gate {
    /// No call of a route before this (a `busy` with `retryMs`).
    not_before: [Option<Instant>; 3],
    /// When a team area last asked `team/status`.
    interest: Option<Instant>,
    /// The notes area shows the "Team" level with a team's folder on it (ADR 0022, "Team
    /// level"): it follows Hangar's team state for as long as it shows, not only for
    /// [`INTEREST`] after its last question, since it asks no more than once per change.
    level: bool,
    /// When a seal was last refused with `renewing`, `stale` or `busy`, unless one went through
    /// since.
    waiting_save: Option<Instant>,
    /// The `by` of the last seal: the person's display name as Hangar knows it.
    person: Option<String>,
    /// Counts `team-changed` and new runs of Hangar; cached verdicts of an older count are stale.
    generation: u64,
    /// When this client sent its recent `reseal` calls.
    reseals: VecDeque<Instant>,
}

/// The client of the team routes for Hangar's data folder. One per app; the team token and the
/// proof key are read anew from `endpoint.json` for every call (a new run of Hangar has new ones)
/// and wiped after it.
pub struct TeamClient {
    dir: Option<PathBuf>,
    /// One `team/open` at a time.
    open_gate: Mutex<()>,
    /// One `team/seal` at a time.
    seal_gate: Mutex<()>,
    gate: Mutex<Gate>,
}

impl std::fmt::Debug for TeamClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TeamClient").finish_non_exhaustive()
    }
}

/// The folder as the contract sends it: text, or nothing when it is no valid Unicode.
fn folder_text(folder: &Path) -> Result<&str, TeamError> {
    folder.to_str().ok_or(TeamError::Io(io::Error::new(
        io::ErrorKind::InvalidInput,
        "the folder is no valid Unicode",
    )))
}

impl TeamClient {
    /// `dir` is Hangar's local data folder; `None` when the user's is unknown (no Hangar).
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            open_gate: Mutex::default(),
            seal_gate: Mutex::default(),
            gate: Mutex::default(),
        }
    }

    /// One proven exchange with the team token; a proven answer other than 200 is a refusal.
    fn call(
        &self,
        route: Route,
        path: &str,
        body: &[u8],
        limit: usize,
        time: Duration,
    ) -> Result<Zeroizing<Vec<u8>>, TeamError> {
        if body.len() > limit {
            return Err(TeamError::TooLarge);
        }
        let now = Instant::now();
        if let Some(until) = lock(&self.gate).not_before[route as usize] {
            if now < until {
                return Err(TeamError::Busy {
                    retry: Some(until - now),
                });
            }
        }
        let dir = self.dir.as_deref().ok_or(TeamError::NotRunning)?;
        let endpoint = channel::read_endpoint(dir).map_err(|_| TeamError::NotRunning)?;
        if endpoint.port == 0 {
            return Err(TeamError::NotRunning);
        }
        let key = proof::key_with_label(proof::APP_KEY_LABEL, &endpoint.token);
        let peer = Peer {
            port: endpoint.port,
            token: &endpoint.team_token,
            key: &key,
        };
        let answer = exchange(&peer, path, body, time, None)?;
        if answer.status == 200 {
            if answer.body.len() > limit {
                return Err(TeamError::Invalid);
            }
            return Ok(answer.body);
        }
        let refusal = Refusal::of(answer.status, &answer.body);
        if refusal.code == TeamCode::Busy {
            if let Some(retry) = refusal.retry {
                lock(&self.gate).not_before[route as usize] = Some(Instant::now() + retry);
            }
            return Err(TeamError::Busy {
                retry: refusal.retry,
            });
        }
        Err(TeamError::Refused(refusal))
    }

    /// `team/status` of a working folder. Counts as interest in the team area: the `events` poll
    /// runs for [`INTEREST`] while the notes area is shown ([`Self::wanted`]).
    pub fn status(&self, folder: &Path) -> Result<TeamStatus, TeamError> {
        #[derive(Serialize)]
        struct StatusOut<'a> {
            version: u64,
            folder: &'a str,
        }
        lock(&self.gate).interest = Some(Instant::now());
        let body = channel::to_json_wiped(
            &StatusOut {
                version: MESSAGE_VERSION,
                folder: folder_text(folder)?,
            },
            false,
        )
        .map_err(TeamError::Io)?;
        let answer = self.call(
            Route::Status,
            STATUS_PATH,
            &body,
            MAX_STATUS_BODY,
            STATUS_TIME,
        )?;
        parse_status(&answer)
    }

    /// `team/open` of up to [`MAX_OPEN_ENTRIES`] note files of one vault (id, exact bytes), each
    /// id once and at most `MAX_FILE_LEN` together; one result per entry in that order.
    pub fn open(
        &self,
        folder: &Path,
        vault: &VaultId,
        notes: &[(&str, &[u8])],
    ) -> Result<Vec<Opened>, TeamError> {
        #[derive(Serialize)]
        struct EntryOut<'a> {
            note: &'a str,
            file: &'a str,
        }
        #[derive(Serialize)]
        struct OpenOut<'a> {
            version: u64,
            folder: &'a str,
            vault: &'a str,
            notes: Vec<EntryOut<'a>>,
        }
        let total: usize = notes.iter().map(|(_, bytes)| bytes.len()).sum();
        let distinct: HashSet<&str> = notes.iter().map(|(id, _)| *id).collect();
        if notes.is_empty() || distinct.len() != notes.len() {
            return Err(TeamError::Io(io::ErrorKind::InvalidInput.into()));
        }
        if notes.len() > MAX_OPEN_ENTRIES || total > MAX_FILE_LEN {
            return Err(TeamError::TooLarge);
        }
        let files: Vec<Zeroizing<String>> = notes.iter().map(|(_, bytes)| encode(bytes)).collect();
        let vault = vault.to_hex();
        let request = OpenOut {
            version: MESSAGE_VERSION,
            folder: folder_text(folder)?,
            vault: &vault,
            notes: notes
                .iter()
                .zip(&files)
                .map(|((note, _), file)| EntryOut {
                    note,
                    file: file.as_str(),
                })
                .collect(),
        };
        let body = channel::to_json_wiped(&request, false).map_err(TeamError::Io)?;
        let asked: Vec<&str> = notes.iter().map(|(id, _)| *id).collect();
        let _one = lock(&self.open_gate);
        let answer = self.call(Route::Open, OPEN_PATH, &body, MAX_TEAM_BODY, TEAM_TIME)?;
        parse_open(&answer, &asked)
    }

    /// `team/seal`: Hangar seals under the ring's newest key, or refuses by its save rule. A seal
    /// refused with `renewing`, `stale` or `busy` marks a save as waiting, so the `events` poll
    /// runs until one goes through.
    pub fn seal(
        &self,
        folder: &Path,
        vault: &VaultId,
        seal: Seal<'_>,
    ) -> Result<Sealed, TeamError> {
        #[derive(Serialize)]
        struct FromOut<'a> {
            note: &'a str,
            file: &'a str,
        }
        #[derive(Serialize)]
        struct SealOut<'a> {
            version: u64,
            folder: &'a str,
            vault: &'a str,
            kind: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            note: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            plain: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            from: Option<FromOut<'a>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            title: Option<&'a str>,
        }
        let (note, plain, from, title) = match seal {
            Seal::Write { note, plain } => {
                if plain.len() > MAX_PLAINTEXT {
                    return Err(TeamError::TooLarge);
                }
                (Some(note), Some(encode(plain)), None, None)
            }
            Seal::Copy { note, from, title } => (Some(note), None, Some(from), Some(title)),
            Seal::Restore { note, from } => (Some(note), None, Some(from), None),
            Seal::Reseal { from } => (None, None, Some(from), None),
        };
        if from.is_some_and(|(_, bytes)| bytes.len() > MAX_FILE_LEN) {
            return Err(TeamError::TooLarge);
        }
        let from_file = from.map(|(_, bytes)| encode(bytes));
        let vault_hex = vault.to_hex();
        let request = SealOut {
            version: MESSAGE_VERSION,
            folder: folder_text(folder)?,
            vault: &vault_hex,
            kind: seal.kind(),
            note,
            plain: plain.as_ref().map(|text| text.as_str()),
            from: from.zip(from_file.as_ref()).map(|((id, _), file)| FromOut {
                note: id,
                file: file.as_str(),
            }),
            title,
        };
        let body = channel::to_json_wiped(&request, false).map_err(TeamError::Io)?;
        let result = {
            let _one = lock(&self.seal_gate);
            self.call(Route::Seal, SEAL_PATH, &body, MAX_TEAM_BODY, TEAM_TIME)
                .and_then(|answer| parse_sealed(&answer, seal.note()))
        };
        let mut gate = lock(&self.gate);
        match &result {
            Ok(sealed) => {
                gate.waiting_save = None;
                gate.person = Some(sealed.by.clone());
            }
            Err(error)
                if error.refused(TeamCode::Renewing)
                    || error.refused(TeamCode::Stale)
                    || matches!(error, TeamError::Busy { .. }) =>
            {
                gate.waiting_save = Some(Instant::now());
            }
            Err(_) => {}
        }
        result
    }

    /// Whether the `events` poll should run for the team state: a seal was refused within
    /// [`SAVE_INTEREST`] and none went through since; or a team area asked `team/status` within
    /// [`INTEREST`] while the notes area (`area_shown`) or a shared sticky note (`sticky_shown`)
    /// is shown; or the "Team" level shows a team's folder while the notes area itself is shown.
    /// The level's flag never counts for a sticky note: a notes area hidden in the tray keeps its
    /// level mounted and never says it went (security review N1).
    pub fn wanted(&self, area_shown: bool, sticky_shown: bool) -> bool {
        let gate = lock(&self.gate);
        let asked = gate.interest.is_some_and(|at| at.elapsed() < INTEREST);
        gate.waiting_save
            .is_some_and(|at| at.elapsed() < SAVE_INTEREST)
            || (area_shown && (gate.level || asked))
            || (sticky_shown && asked)
    }

    /// The notes area shows the "Team" level with at least one team's folder (`true`), or no
    /// longer (`false`). Counts only while the notes area itself is shown ([`Self::wanted`]), so
    /// a hidden window never keeps the poll running.
    pub fn level_shown(&self, shown: bool) {
        lock(&self.gate).level = shown;
    }

    /// Hangar's team state changed (`team-changed`), or a new run of Hangar (or none) answers:
    /// verdicts cached under the old count are read again, and the local waits are over.
    pub fn changed(&self) {
        let mut gate = lock(&self.gate);
        gate.generation = gate.generation.wrapping_add(1);
        gate.not_before = [None; 3];
    }

    /// Another run of Hangar answers, or none any more (security review S-I4): [`Self::changed`],
    /// and the person's name learned from the run before is forgotten, so a copy is never named
    /// after a person of another run.
    pub fn new_run(&self) {
        self.changed();
        lock(&self.gate).person = None;
    }

    /// The count of [`Self::changed`].
    pub fn generation(&self) -> u64 {
        lock(&self.gate).generation
    }

    /// The person's display name from the last seal of this run; `None` before the first.
    pub fn person(&self) -> Option<String> {
        lock(&self.gate).person.clone()
    }

    /// Takes one of the [`MAX_RESEALS`] re-encryptions of [`RESEAL_WINDOW`]; `false` when they
    /// are used up.
    pub fn take_reseal(&self) -> bool {
        let now = Instant::now();
        let mut gate = lock(&self.gate);
        while gate
            .reseals
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= RESEAL_WINDOW)
        {
            gate.reseals.pop_front();
        }
        if gate.reseals.len() >= MAX_RESEALS {
            return false;
        }
        gate.reseals.push_back(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b";
    const OTHER: &str = "1f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b";
    const VAULT: &str = "00112233445566778899aabbccddeeff";

    /// Hangar's ADR 0036, "Common rules": the known answer of `/team/seal`, 409 `renewing`, keyed
    /// from `token` under Hangar's label, computed with Python's `hashlib` and `hmac` and pinned
    /// in both repositories.
    #[test]
    fn the_known_answer_of_a_refused_seal_is_hangars() {
        let token = "0123456789abcdef".repeat(4);
        let nonce = "fedcba9876543210".repeat(4);
        let key = proof::key_with_label(proof::APP_KEY_LABEL, &token);
        assert_eq!(
            proof::hex(&key[..]),
            "e799e91182a183d8c1542de9dc05244a596fb002ba6b11d7c83cba31a2a78cae"
        );
        assert_eq!(
            proof::proof(
                &key,
                &nonce,
                SEAL_PATH,
                409,
                br#"{"version":1,"error":"renewing"}"#
            ),
            "852e17548ea591a35c66ca1fbdc8c520c38d6da3d476fec6778cb56ddd91eda9"
        );
        // Hangar Note's own label proves nothing of Hangar's.
        assert_ne!(
            proof::proof(
                &proof::key(&token),
                &nonce,
                SEAL_PATH,
                409,
                br#"{"version":1,"error":"renewing"}"#
            ),
            "852e17548ea591a35c66ca1fbdc8c520c38d6da3d476fec6778cb56ddd91eda9"
        );
    }

    /// Hangar's known answers of ADR 0036 (`hangar_channel::tests::known_answer_team_*`): every
    /// body came from Hangar's real channel over loopback, every proof was recomputed with
    /// Python's `hmac`. The inputs are test values of Hangar's tests, copied here so the pin does
    /// not depend on a file outside this repository.
    mod known {
        use super::*;

        pub const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        pub const NONCE: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
        pub const KEY: &str = "e799e91182a183d8c1542de9dc05244a596fb002ba6b11d7c83cba31a2a78cae";
        pub const VAULT: &str = "202122232425262728292a2b2c2d2e2f";
        pub const NOTE: &str = "00112233-4455-4677-8899-aabbccddeeff";
        /// The ring of `hangar-team-crypto`'s `VECTOR_NOTES_KEYCHAIN` (bytes 0x30.. of a counting
        /// entropy), a test value.
        pub const KEYCHAIN: &str =
            "v1 3031323334353637:38393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f5051525354555657";
        /// `VECTOR_NOTE_FILE`: `PLAIN` sealed for `VAULT` and `NOTE` with nonce bytes 0x70...
        pub const FILE: &str = "hangar-note 1 3031323334353637\ncHFyc3R1dnd4eXp7fH1-f4CBgoOEhYaHVVcb1iMFYbDuyqNY_m42F1mcGjtbU45gmts72kIGRcJwbk221znv_Bay0h-rMdX0HPx64EOLPjvpJkd0h_ZnZnBkWd0QEa4VOFrLY8wdZiaJztTLEtVtfKnDr5lW4gZWFsB8gbsPN9TOAK5IYWAT62XPbOeKFRMUgSUAYI6sHWvO4COdocc-6sOs4OL1Vl7hX4323ZWc6rQ-L1RUQPFZkENAB3etrmFTbwjjCeLaseslc25KX4w0D-NXRkFT5qrJt4CmtBKPeJWQ8jLMI-BRse54AQUj7oOZM0oAAENKCdYwsf4WO006d2DeUsIKRZBKxKTB5JGC5buzuF195FkyXeW9OxnR9h4S74CyNgUIsJI\n";
        pub const PLAIN: &str = "{\"v\":1,\"title\":\"Plan\",\"created\":1762770000000,\"updated\":1762770000000,\"by\":\"\"}\n# Plan\n";
        pub const PLAIN_B64: &str = "eyJ2IjoxLCJ0aXRsZSI6IlBsYW4iLCJjcmVhdGVkIjoxNzYyNzcwMDAwMDAwLCJ1cGRhdGVkIjoxNzYyNzcwMDAwMDAwLCJieSI6IiJ9CiMgUGxhbgo";

        pub const STATUS_OK: &[u8] = br#"{"version":1,"revision":1,"state":"unlocked","vault":"202122232425262728292a2b2c2d2e2f","save":"ok","verified":true,"manager":false,"linked":true}"#;
        pub const STATUS_OK_PROOF: &str =
            "1d789dd71dedb66e3cdab6c2b58fb24806598bef40f1253e66557957b5436b19";
        pub const STATUS_UNKNOWN: &[u8] = br#"{"version":1,"error":"unknown-folder"}"#;
        pub const STATUS_UNKNOWN_PROOF: &str =
            "7785b0caf51bb68fc177d8f5fa239a09c98f1d01d84719a7245b0922524a707f";
        pub const OPEN_OK: &[u8] = br#"{"version":1,"results":[{"note":"00112233-4455-4677-8899-aabbccddeeff","plain":"eyJ2IjoxLCJ0aXRsZSI6IlBsYW4iLCJjcmVhdGVkIjoxNzYyNzcwMDAwMDAwLCJ1cGRhdGVkIjoxNzYyNzcwMDAwMDAwLCJieSI6IiJ9CiMgUGxhbgo","oldKey":false,"seen":true}]}"#;
        pub const OPEN_OK_PROOF: &str =
            "8531e1e12734f3e1f7c8af2b5bf71919e360bc00532bb292968e23e8ec81f4a4";
        pub const OPEN_CHANGED: &[u8] = br#"{"version":1,"error":"vault-changed"}"#;
        pub const OPEN_CHANGED_PROOF: &str =
            "67cf90aaa0d189f1b176a5112bdd2029b193599159f14b8ff2e4addbd390fd39";
        pub const SEAL_OK: &[u8] = br#"{"version":1,"note":"00112233-4455-4677-8899-aabbccddeeff","file":"aGFuZ2FyLW5vdGUgMSAzMDMxMzIzMzM0MzUzNjM3CmNIRnljM1IxZG5kNGVYcDdmSDEtZjRDQmdvT0VoWWFIVlZjYjJ5TUZZYkR1eXFOWV9tNDJGMW1jR2p0YlU0NWdtdHM3MmtJR1JjSndiazIyMXpudl9CYXkwaC1yTWRYMEhQeDY0RU9MUGp2cEprZDBoX1puWm5Ca1dkMFFFYTRWT0ZyTFk4d2RaaWJxMzdlTFY2ZDhGLVRwX19VM2pBeFdGc0I4Z2JzUE45VE9BSzVJWVdBVDYyWFBiT2VLRlJNVWdTVUFZSTZzSFd2TzRDT2RvY2MtNnNPczRPTDFWbDdoWDQzMjNaV2M2clEtTDFSVVFQRlprRU5BQjNldHJtRlRid2pqQ2VMYXNlc2xjMjVLWDR3MEQtTlhSa0ZUNXFySnQ0Q210QktQZUpXUThqTE1JLUJSc2U1NEFRVWo3b09aTTBvQUFFTktDZFl3c2Y0V08wMDZkMkRlVXNJS1JaQkt4S1RCNUpHQzVidXp1RjE5NUZreVhSdldSZUItUHU5VjdYa3Z6RjA2OXNVCg","by":"Alice"}"#;
        pub const SEAL_OK_PROOF: &str =
            "905cdbc35e724385a150e3c7e58e8c3b3acd5749aa03d4ff635bd9aa3e29a321";
        pub const SEAL_NOT_SEEN: &[u8] = br#"{"version":1,"error":"not-seen","from":true}"#;
        pub const SEAL_NOT_SEEN_PROOF: &str =
            "0ef5a596ed6bdb101b99b81df180650ccd62ac63d91bea374947a8ba20159b2c";

        /// The proof of `body` as Hangar's server computes it, with this client's key derivation.
        pub fn proof_of(path: &str, status: u16, body: &[u8]) -> String {
            let key = proof::key_with_label(proof::APP_KEY_LABEL, TOKEN);
            assert_eq!(proof::hex(&key[..]), KEY);
            proof::proof(&key, NONCE, path, status, body)
        }

        /// Checks the proof both ways: equal to Hangar's, and accepted by the client's own
        /// constant time check; under Hangar Note's own label it proves nothing.
        pub fn assert_proven(path: &str, status: u16, body: &[u8], expected: &str) {
            assert_eq!(proof_of(path, status, body), expected, "{path} {status}");
            let key = proof::key_with_label(proof::APP_KEY_LABEL, TOKEN);
            assert!(proof::verify(&key, NONCE, path, status, body, expected));
            assert!(!proof::verify(
                &proof::key(TOKEN),
                NONCE,
                path,
                status,
                body,
                expected
            ));
        }

        /// A proven refusal as `TeamClient::call` turns it into an error.
        pub fn refusal(status: u16, body: &[u8]) -> TeamError {
            TeamError::Refused(Refusal::of(status, body))
        }

        pub fn vault() -> VaultId {
            VaultId::from_hex(VAULT).unwrap()
        }

        pub fn ring() -> crypto::KeyRing {
            crypto::KeyRing::from_keychain(KEYCHAIN).unwrap()
        }
    }

    #[test]
    fn the_known_answers_of_team_status_are_hangars() {
        known::assert_proven(STATUS_PATH, 200, known::STATUS_OK, known::STATUS_OK_PROOF);
        let status = parse_status(known::STATUS_OK).unwrap();
        assert_eq!(
            status,
            TeamStatus {
                revision: REVISION,
                state: TeamState::Unlocked {
                    vault: known::vault(),
                    save: SaveRule::Ok,
                    verified: true,
                },
                manager: false,
                linked: true,
            }
        );

        known::assert_proven(
            STATUS_PATH,
            404,
            known::STATUS_UNKNOWN,
            known::STATUS_UNKNOWN_PROOF,
        );
        let error = known::refusal(404, known::STATUS_UNKNOWN);
        assert!(error.refused(TeamCode::UnknownFolder), "{error:?}");
        assert!(matches!(
            error,
            TeamError::Refused(Refusal {
                from: false,
                retry: None,
                ..
            })
        ));
        // A proof binds the route: Hangar's answer never passes as another route's.
        assert_ne!(
            known::proof_of(OPEN_PATH, 404, known::STATUS_UNKNOWN),
            known::STATUS_UNKNOWN_PROOF
        );
    }

    #[test]
    fn the_known_answers_of_team_open_are_hangars() {
        // The request's file is the crypto crate's vector and opens to `PLAIN` under its ring.
        let opened = crypto::open_note(
            &known::ring(),
            &known::vault(),
            known::NOTE,
            known::FILE.as_bytes(),
        )
        .unwrap();
        assert_eq!(opened.as_slice(), known::PLAIN.as_bytes());
        assert_eq!(encode(known::PLAIN.as_bytes()).as_str(), known::PLAIN_B64);

        known::assert_proven(OPEN_PATH, 200, known::OPEN_OK, known::OPEN_OK_PROOF);
        let results = parse_open(known::OPEN_OK, &[known::NOTE]).unwrap();
        assert_eq!(results.len(), 1);
        match &results[0] {
            Opened::Plain {
                plain,
                old_key,
                seen,
            } => {
                assert_eq!(plain.as_slice(), known::PLAIN.as_bytes());
                assert!(!*old_key);
                assert!(*seen);
            }
            other => panic!("{other:?}"),
        }

        known::assert_proven(
            OPEN_PATH,
            409,
            known::OPEN_CHANGED,
            known::OPEN_CHANGED_PROOF,
        );
        let error = known::refusal(409, known::OPEN_CHANGED);
        assert!(error.refused(TeamCode::VaultChanged), "{error:?}");
        assert!(matches!(
            error,
            TeamError::Refused(Refusal { from: false, .. })
        ));
    }

    #[test]
    fn the_known_answers_of_team_seal_are_hangars() {
        known::assert_proven(SEAL_PATH, 200, known::SEAL_OK, known::SEAL_OK_PROOF);
        let sealed = parse_sealed(known::SEAL_OK, known::NOTE).unwrap();
        assert_eq!(sealed.note, known::NOTE);
        assert_eq!(sealed.by, "Alice");
        // The file is a `.note` of format 1 under the ring's key; it opens to `PLAIN` with the
        // name Hangar put into it, sealed with the same nonce as the request's file.
        let file = std::str::from_utf8(&sealed.file).unwrap();
        assert!(
            file.starts_with("hangar-note 1 3031323334353637\ncHFyc3R1dnd4eXp7fH1-f4CBgoOEhYaH")
        );
        assert!(file.ends_with('\n'));
        assert_eq!(
            crypto::note_header(&sealed.file).unwrap().key.to_hex(),
            "3031323334353637"
        );
        let plain =
            crypto::open_note(&known::ring(), &known::vault(), known::NOTE, &sealed.file).unwrap();
        assert_eq!(
            plain.as_slice(),
            known::PLAIN
                .replace(r#""by":"""#, r#""by":"Alice""#)
                .as_bytes()
        );
        // Asked for another note, the same answer refuses whole.
        assert!(matches!(
            parse_sealed(known::SEAL_OK, "1f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b"),
            Err(TeamError::Invalid)
        ));

        known::assert_proven(
            SEAL_PATH,
            409,
            known::SEAL_NOT_SEEN,
            known::SEAL_NOT_SEEN_PROOF,
        );
        let error = known::refusal(409, known::SEAL_NOT_SEEN);
        assert!(error.refused(TeamCode::NotSeen), "{error:?}");
        assert!(matches!(
            error,
            TeamError::Refused(Refusal {
                from: true,
                retry: None,
                ..
            })
        ));
    }

    /// Padding, another alphabet, white space and non-zero trailing bits are refused (the open
    /// question of Hangar's ADR 0036, pinned here for the client).
    #[test]
    fn base64url_is_strict() {
        assert_eq!(decode("aGk", 16).unwrap().as_slice(), b"hi");
        assert_eq!(encode(b"hi").as_str(), "aGk");
        assert_eq!(encode(&[0xfb, 0xff]).as_str(), "-_8");
        for text in ["aGk=", "aGk+", "a Gk", "aGl", "aGk\n", "+/8"] {
            assert!(decode(text, 16).is_none(), "{text}");
        }
        assert!(decode("aGk", 1).is_none());
        let long = vec![7u8; 300];
        assert_eq!(decode(&encode(&long), 300).unwrap().as_slice(), &long[..]);
    }

    #[test]
    fn every_code_counts_only_with_its_status() {
        for (code, text, status) in CODES {
            let body = format!(r#"{{"version":1,"error":"{text}"}}"#);
            assert_eq!(Refusal::of(status, body.as_bytes()).code, code, "{text}");
            assert_eq!(code.as_str(), text);
            assert_eq!(
                Refusal::of(if status == 409 { 400 } else { 409 }, body.as_bytes()).code,
                TeamCode::Other,
                "{text}"
            );
        }
        assert_eq!(Refusal::of(409, b"not json").code, TeamCode::Other);
        assert_eq!(
            Refusal::of(409, br#"{"version":2,"error":"renewing"}"#).code,
            TeamCode::Other
        );
        assert_eq!(
            Refusal::of(409, br#"{"version":1,"error":"Renewing"}"#).code,
            TeamCode::Other
        );
        // `from` only on the codes about the file in `from`; `retryMs` only on `busy`, bounded.
        let from = Refusal::of(409, br#"{"version":1,"error":"unknown-key","from":true}"#);
        assert!(from.from);
        let vault = Refusal::of(409, br#"{"version":1,"error":"newer-format"}"#);
        assert!(!vault.from);
        assert!(!Refusal::of(409, br#"{"version":1,"error":"renewing","from":true}"#).from);
        assert_eq!(
            Refusal::of(503, br#"{"version":1,"error":"busy","retryMs":1500}"#).retry,
            Some(Duration::from_millis(1500))
        );
        assert_eq!(
            Refusal::of(503, br#"{"version":1,"error":"busy","retryMs":999999}"#).retry,
            Some(MAX_RETRY)
        );
        assert_eq!(
            Refusal::of(503, br#"{"version":1,"error":"busy"}"#).retry,
            None
        );
    }

    fn status_json(extra: serde_json::Value) -> Vec<u8> {
        let mut base = serde_json::json!({
            "version": 1, "revision": 1, "manager": false, "linked": true, "later": [1]
        });
        for (key, value) in extra.as_object().unwrap() {
            base[key] = value.clone();
        }
        base.to_string().into_bytes()
    }

    #[test]
    fn the_status_is_read_with_every_field_checked() {
        let vault = VaultId::from_hex(VAULT).unwrap();
        let unlocked = parse_status(&status_json(serde_json::json!({
            "state": "unlocked", "vault": VAULT, "save": "renewing", "verified": true
        })))
        .unwrap();
        assert_eq!(
            unlocked.state,
            TeamState::Unlocked {
                vault,
                save: SaveRule::Renewing,
                verified: true
            }
        );
        assert!(unlocked.linked);
        for (reason, expected) in [
            ("team", LockedReason::Team),
            ("link", LockedReason::Link),
            ("waiting", LockedReason::Waiting),
            ("oldServer", LockedReason::OldServer),
        ] {
            let parsed = parse_status(&status_json(serde_json::json!({
                "state": "locked", "reason": reason, "vault": VAULT
            })))
            .unwrap();
            assert_eq!(
                parsed.state,
                TeamState::Locked {
                    reason: expected,
                    vault
                }
            );
        }
        for (state, expected) in [
            ("unavailable", TeamState::Unavailable),
            ("off", TeamState::Off),
            ("newerFormat", TeamState::NewerFormat),
            ("damaged", TeamState::Damaged),
        ] {
            let parsed = parse_status(&status_json(
                serde_json::json!({ "state": state, "vault": null }),
            ))
            .unwrap();
            assert_eq!(parsed.state, expected);
        }
        assert_eq!(
            parse_status(&status_json(
                serde_json::json!({ "state": "solo", "vault": VAULT })
            ))
            .unwrap()
            .state,
            TeamState::Solo { vault }
        );
        for broken in [
            serde_json::json!({ "state": "unlocked", "vault": VAULT, "save": "ok" }),
            serde_json::json!({ "state": "unlocked", "vault": VAULT, "save": "later", "verified": true }),
            serde_json::json!({ "state": "unlocked", "save": "ok", "verified": true }),
            serde_json::json!({ "state": "unlocked", "vault": "00112233445566778899AABBCCDDEEFF", "save": "ok", "verified": true }),
            serde_json::json!({ "state": "locked", "reason": "other", "vault": VAULT }),
            serde_json::json!({ "state": "locked", "vault": VAULT }),
            serde_json::json!({ "state": "off", "vault": VAULT }),
            serde_json::json!({ "state": "off", "save": "ok" }),
            serde_json::json!({ "state": "off", "reason": "team" }),
            serde_json::json!({ "state": "solo" }),
            serde_json::json!({ "state": "team" }),
            serde_json::json!({ "state": "off", "revision": 0 }),
            serde_json::json!({ "state": "off", "version": 2 }),
            serde_json::json!({ "state": "off", "manager": "no" }),
        ] {
            assert!(
                matches!(
                    parse_status(&status_json(broken.clone())),
                    Err(TeamError::Invalid)
                ),
                "{broken}"
            );
        }
        assert!(matches!(
            parse_status(br#"{"version":1,"revision":1,"state":"off","linked":false}"#),
            Err(TeamError::Invalid)
        ));
    }

    #[test]
    fn open_results_are_checked_whole_and_in_order() {
        let plain = encode(b"{\"v\":1}\nbody");
        let body = serde_json::json!({
            "version": 1,
            "results": [
                { "note": ID, "plain": plain.as_str(), "oldKey": true, "seen": false, "x": 1 },
                { "note": OTHER, "error": "unknown-key" }
            ]
        })
        .to_string();
        let opened = parse_open(body.as_bytes(), &[ID, OTHER]).unwrap();
        match &opened[0] {
            Opened::Plain {
                plain,
                old_key,
                seen,
            } => {
                assert_eq!(plain.as_slice(), b"{\"v\":1}\nbody");
                assert!(*old_key && !*seen);
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(opened[1], Opened::Failed(EntryError::UnknownKey)));
        assert!(!format!("{:?}", opened[0]).contains("body"));
        // Later entry codes read as unreadable; anything out of shape refuses the whole answer.
        let later = serde_json::json!({
            "version": 1, "results": [{ "note": ID, "error": "something-new" }]
        })
        .to_string();
        assert!(matches!(
            parse_open(later.as_bytes(), &[ID]).unwrap()[0],
            Opened::Failed(EntryError::Unreadable)
        ));
        for results in [
            serde_json::json!([{ "note": OTHER, "error": "unreadable" }]),
            serde_json::json!([]),
            serde_json::json!([{ "note": ID, "error": "unreadable" }, { "note": ID, "error": "unreadable" }]),
            serde_json::json!([{ "note": ID, "plain": plain.as_str(), "oldKey": false }]),
            serde_json::json!([{ "note": ID, "plain": "aGk=", "oldKey": false, "seen": true }]),
            serde_json::json!([{ "note": ID, "plain": plain.as_str(), "oldKey": false, "seen": true, "error": "unreadable" }]),
            serde_json::json!([{ "note": ID, "error": "Unreadable" }]),
            serde_json::json!([{ "note": ID }]),
            serde_json::json!([{ "note": ID, "plain": "a\\u0047k", "oldKey": false, "seen": true }]),
        ] {
            let body = serde_json::json!({ "version": 1, "results": results }).to_string();
            assert!(
                matches!(parse_open(body.as_bytes(), &[ID]), Err(TeamError::Invalid)),
                "{results}"
            );
        }
    }

    #[test]
    fn a_sealed_file_must_read_as_a_note_file() {
        let file = "hangar-note 1 3031323334353637\ncHFyc3R1\n";
        let body = serde_json::json!({
            "version": 1, "note": ID, "file": encode(file.as_bytes()).as_str(), "by": "Ada"
        })
        .to_string();
        let sealed = parse_sealed(body.as_bytes(), ID).unwrap();
        assert_eq!(sealed.file, file.as_bytes());
        assert_eq!(sealed.by, "Ada");
        for (note, file, by) in [
            (OTHER, file, "Ada"),
            (ID, "hangar-note 2 3031323334353637\ncHFy\n", "Ada"),
            (ID, "not a note", "Ada"),
        ] {
            let body = serde_json::json!({
                "version": 1, "note": note, "file": encode(file.as_bytes()).as_str(), "by": by
            })
            .to_string();
            assert!(
                matches!(parse_sealed(body.as_bytes(), ID), Err(TeamError::Invalid)),
                "{note} {file} {by}"
            );
        }
        // An empty `by` (no display name) is Hangar's own rule and counts.
        let empty = serde_json::json!({
            "version": 1, "note": ID, "file": encode(file.as_bytes()).as_str(), "by": ""
        })
        .to_string();
        assert_eq!(parse_sealed(empty.as_bytes(), ID).unwrap().by, "");
        // A name with a control character or above the bound keeps the seal and names nothing.
        let long = "A".repeat(MAX_BY_CHARS + 1);
        for by in ["A\u{7}da", long.as_str()] {
            let body = serde_json::json!({
                "version": 1, "note": ID, "file": encode(file.as_bytes()).as_str(), "by": by
            })
            .to_string();
            let sealed = parse_sealed(body.as_bytes(), ID).unwrap();
            assert_eq!(
                (sealed.file.as_slice(), sealed.by.as_str()),
                (file.as_bytes(), "")
            );
        }
        let fits = "A".repeat(MAX_BY_CHARS);
        let body = serde_json::json!({
            "version": 1, "note": ID, "file": encode(file.as_bytes()).as_str(), "by": fits
        })
        .to_string();
        assert_eq!(parse_sealed(body.as_bytes(), ID).unwrap().by, fits);
    }

    #[test]
    fn reseals_are_paced_and_interest_fades() {
        let client = TeamClient::new(None);
        for _ in 0..MAX_RESEALS {
            assert!(client.take_reseal());
        }
        assert!(!client.take_reseal());
        assert!(!client.wanted(true, true));
        lock(&client.gate).interest = Some(Instant::now());
        assert!(client.wanted(true, false));
        assert!(
            client.wanted(false, true),
            "a shown sticky note follows its own question"
        );
        assert!(!client.wanted(false, false));
        lock(&client.gate).waiting_save = Some(Instant::now());
        assert!(client.wanted(false, false));
        // A save nobody tries again (its page was left) stops the poll after a while.
        lock(&client.gate).waiting_save = Instant::now().checked_sub(SAVE_INTEREST);
        assert!(!client.wanted(false, false));
        let before = client.generation();
        lock(&client.gate).person = Some("Ada".to_owned());
        client.changed();
        assert_eq!(client.generation(), before + 1);
        // A change within one run keeps the person; another run of Hangar may be another one.
        assert_eq!(client.person().as_deref(), Some("Ada"));
        client.new_run();
        assert_eq!(client.generation(), before + 2);
        assert_eq!(client.person(), None);
        assert!(matches!(
            client.status(Path::new("C:\\x")),
            Err(TeamError::NotRunning)
        ));
    }

    /// ADR 0022, "Team level": the level keeps the poll running for as long as it shows a team's
    /// folder and the notes area is shown, also long after its last `team/status`; hidden, or
    /// with the notes area hidden, it keeps nothing running, not even while a shared sticky note
    /// is shown (security review N1: the notes area in the tray keeps its level mounted and never
    /// says it went). A sticky note keeps the poll only with its own fresh question, a waiting
    /// save always.
    #[test]
    fn the_team_level_keeps_the_poll_while_it_shows() {
        let client = TeamClient::new(None);
        lock(&client.gate).interest = Instant::now().checked_sub(INTEREST);
        assert!(!client.wanted(true, true));
        client.level_shown(true);
        assert!(client.wanted(true, false));
        assert!(client.wanted(true, true));
        assert!(
            !client.wanted(false, false),
            "a hidden notes area polls nothing"
        );
        assert!(
            !client.wanted(false, true),
            "a sticky note shown does not keep the hidden level's poll"
        );
        lock(&client.gate).interest = Some(Instant::now());
        assert!(
            client.wanted(false, true),
            "the sticky note's own question does"
        );
        lock(&client.gate).interest = Instant::now().checked_sub(INTEREST);
        lock(&client.gate).waiting_save = Some(Instant::now());
        assert!(
            client.wanted(false, false),
            "a waiting save does, as before"
        );
        lock(&client.gate).waiting_save = None;
        client.level_shown(false);
        assert!(!client.wanted(true, true));
    }
}
