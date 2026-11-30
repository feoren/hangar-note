//! A server in the tests that plays Hangar's side of the team routes (Hangar's ADR 0036) over
//! real loopback sockets: the hello and the request on one connection, every answer proven with
//! Hangar's label keyed from `token`, `teamToken` as the only key to `/team/...`, the order of
//! checks with every code, the body limits, two team slots, the rates with `retryMs`, and the
//! team side itself with a real key ring of the vendored crypto crate (save rule, verdict, seen
//! ledger, the four seal kinds). It writes Hangar's `endpoint.json` into a test folder under
//! `tests/.tmp/`; no real Hangar and no real `endpoint.json` are touched.

use std::collections::{HashSet, VecDeque};
use std::io::Write as _;
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use hangar_team_crypto::notes::{self as crypto, KeyRing, VaultId, MAX_FILE_LEN, MAX_PLAINTEXT};
use hangar_team_crypto::OsEntropy;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use zeroize::Zeroizing;

use super::team::{decode, encode, LockedReason, SaveRule};
use crate::channel::http::{self, WipingReader};
use crate::channel::{self, proof, EndpointFile};
use crate::fsio::lock;

const SMALL_LIMIT: u64 = 64 * 1024;
const TEAM_LIMIT: u64 = 4 * 1024 * 1024;
const WINDOW: Duration = Duration::from_secs(60);

/// How the fake proves itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proving {
    /// Hangar's label over `token`: the real thing.
    Honest,
    /// A program on a stale port that does not know the token.
    Squatter,
    /// Proves the hello, but not the answer.
    UnprovenAnswer,
    /// Keys its proofs from `teamToken` (a server that got the rule wrong): never accepted.
    TeamTokenKey,
}

/// What one request looked like when it reached the server.
#[derive(Debug, Clone)]
pub struct Seen {
    pub path: String,
    /// The bearer token named the team token.
    pub team_token: bool,
    /// The bearer token named the other token.
    pub notes_token: bool,
    pub body: String,
}

/// The team side and the switches of a test.
pub struct Side {
    pub ring: KeyRing,
    pub vault: VaultId,
    /// Folders Hangar knows, compared after `fs::canonicalize`.
    pub known: Vec<PathBuf>,
    pub save: SaveRule,
    pub verified: bool,
    pub locked: Option<LockedReason>,
    /// `Open::scans_are_known`: files that open under the newest key are learned.
    pub scans_known: bool,
    pub person: String,
    /// The seen ledger: digests of whole files.
    pub seen: HashSet<String>,
    /// Hangar without the team routes: every `/team/...` path is `unknown-route`.
    pub outdated: bool,
    /// Calls per route allowed in [`WINDOW`]: status, open, seal (Hangar's 60, 120, 120).
    pub limits: [usize; 3],
    /// `reseal` calls allowed in [`WINDOW`] (Hangar's 60).
    pub reseal_limit: usize,
    /// Each team call waits this long before it answers (to see the client's one at a time).
    pub delay: Duration,
}

struct Inner {
    token: String,
    team_token: String,
    proving: Proving,
    side: Mutex<Side>,
    counted: Mutex<[VecDeque<Instant>; 3]>,
    reseals: Mutex<VecDeque<Instant>>,
    slots: AtomicUsize,
    /// The most team calls in progress at once, per route kind (open, seal).
    max_open: AtomicUsize,
    max_seal: AtomicUsize,
    running_open: AtomicUsize,
    running_seal: AtomicUsize,
    hellos: AtomicUsize,
    /// A hello carried a token or a body: must never happen.
    leaked: AtomicBool,
    seen: Mutex<Vec<Seen>>,
}

/// A running fake Hangar. Dropping it does not stop the listener; a test that "restarts" Hangar
/// starts a new one over the same folder, whose new `endpoint.json` points elsewhere.
pub struct FakeTeam {
    pub port: u16,
    inner: Arc<Inner>,
}

fn digest(bytes: &[u8]) -> String {
    proof::hex(&Sha256::digest(bytes))
}

fn error(code: &str) -> String {
    format!(r#"{{"version":1,"error":"{code}"}}"#)
}

fn from_error(code: &str) -> (u16, String) {
    (
        409,
        format!(r#"{{"version":1,"error":"{code}","from":true}}"#),
    )
}

fn reply(status: u16, body: &[u8], proof: &str, keep_alive: bool) -> Vec<u8> {
    let connection = if keep_alive { "keep-alive" } else { "close" };
    let mut out = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         {}: {proof}\r\nConnection: {connection}\r\n\r\n",
        body.len(),
        proof::PROOF_HEADER
    )
    .into_bytes();
    out.extend_from_slice(body);
    out
}

impl Side {
    pub fn new(vault: VaultId, known: Vec<PathBuf>) -> Self {
        Self {
            ring: KeyRing::generate(&mut OsEntropy).unwrap(),
            vault,
            known,
            save: SaveRule::Ok,
            verified: true,
            locked: None,
            scans_known: true,
            person: "Ada".to_owned(),
            seen: HashSet::new(),
            outdated: false,
            limits: [60, 120, 120],
            reseal_limit: 60,
            delay: Duration::ZERO,
        }
    }

    /// A file sealed with the ring's newest key, as another member wrote it.
    pub fn seal_file(&self, note: &str, plain: &[u8]) -> Vec<u8> {
        crypto::seal_note(&self.ring, &self.vault, note, plain, &mut OsEntropy)
            .unwrap()
            .into_bytes()
    }

    fn known(&self, folder: &str) -> bool {
        let Ok(asked) = std::fs::canonicalize(folder) else {
            return false;
        };
        self.known
            .iter()
            .any(|known| std::fs::canonicalize(known).is_ok_and(|known| known == asked))
    }

    /// Opens `file` as note `note`: its plaintext and whether its key is an old one.
    fn open(&self, note: &str, file: &[u8]) -> Result<(Zeroizing<Vec<u8>>, bool), &'static str> {
        let header = crypto::note_header(file).map_err(|error| match error {
            crypto::NotesCryptoError::NewerFormat(_) => "newer-format",
            _ => "unreadable",
        })?;
        if self.ring.get(header.key).is_none() {
            return Err("unknown-key");
        }
        let plain =
            crypto::open_note(&self.ring, &self.vault, note, file).map_err(|_| "unreadable")?;
        Ok((plain, header.key != self.ring.newest().id()))
    }

    fn seal(&mut self, note: &str, plain: &[u8], learn: bool) -> Vec<u8> {
        let file = self.seal_file(note, plain);
        if learn {
            self.seen.insert(digest(&file));
        }
        file
    }

    /// The meta line of a written plaintext with exactly Hangar's fields, checked by its rules,
    /// `by` replaced by the person; `None` for anything Hangar refuses as `invalid`.
    fn written(&self, plain: &[u8]) -> Option<Vec<u8>> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Meta {
            v: u64,
            title: String,
            created: u64,
            updated: u64,
            #[allow(dead_code)]
            by: String,
        }
        let split = plain.iter().position(|b| *b == b'\n')?;
        let meta: Meta = serde_json::from_slice(&plain[..split]).ok()?;
        let now = crate::fsio::now_ms();
        let valid = meta.v == 1
            && crate::notes::validate_title(&meta.title).ok().as_deref() == Some(&meta.title)
            && meta.created <= meta.updated
            && meta.updated <= now + 24 * 3600 * 1000
            && std::str::from_utf8(&plain[split + 1..]).is_ok()
            && plain.len() - split - 1 <= 1024 * 1024;
        valid.then(|| {
            Self::with_meta(
                &plain[split + 1..],
                &meta.title,
                meta.created,
                meta.updated,
                &self.person,
            )
        })
    }

    fn with_meta(body: &[u8], title: &str, created: u64, updated: u64, by: &str) -> Vec<u8> {
        let mut out = serde_json::to_vec(&serde_json::json!({
            "v": 1, "title": title, "created": created, "updated": updated, "by": by
        }))
        .unwrap();
        out.push(b'\n');
        out.extend_from_slice(body);
        out
    }

    /// The meta of a plaintext as Hangar's `decode_plain` reads it.
    fn meta_of(plain: &[u8]) -> Option<(Value, &[u8])> {
        let split = plain.iter().position(|b| *b == b'\n')?;
        Some((
            serde_json::from_slice(&plain[..split]).ok()?,
            &plain[split + 1..],
        ))
    }
}

impl FakeTeam {
    /// Starts the fake and writes its `endpoint.json` into `dir` (Hangar's data folder).
    pub fn start(dir: &Path, proving: Proving, side: Side) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let inner = Arc::new(Inner {
            token: (*channel::new_token().unwrap()).clone(),
            team_token: (*channel::new_token().unwrap()).clone(),
            proving,
            side: Mutex::new(side),
            counted: Mutex::default(),
            reseals: Mutex::default(),
            slots: AtomicUsize::new(0),
            max_open: AtomicUsize::new(0),
            max_seal: AtomicUsize::new(0),
            running_open: AtomicUsize::new(0),
            running_seal: AtomicUsize::new(0),
            hellos: AtomicUsize::new(0),
            leaked: AtomicBool::new(false),
            seen: Mutex::default(),
        });
        let accepting = inner.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let inner = accepting.clone();
                thread::spawn(move || serve(&stream, &inner));
            }
        });
        let fake = Self { port, inner };
        channel::write_endpoint(dir, &fake.endpoint()).unwrap();
        fake
    }

    pub fn endpoint(&self) -> EndpointFile {
        EndpointFile {
            version: 1,
            port: self.port,
            pid: 4242,
            token: Zeroizing::new(self.inner.token.clone()),
            team_token: Zeroizing::new(self.inner.team_token.clone()),
        }
    }

    pub fn side(&self) -> std::sync::MutexGuard<'_, Side> {
        lock(&self.inner.side)
    }

    pub fn seen(&self) -> Vec<Seen> {
        lock(&self.inner.seen).clone()
    }

    pub fn count(&self, path: &str) -> usize {
        self.seen().iter().filter(|seen| seen.path == path).count()
    }

    pub fn leaked(&self) -> bool {
        self.inner.leaked.load(Ordering::SeqCst)
    }

    pub fn hellos(&self) -> usize {
        self.inner.hellos.load(Ordering::SeqCst)
    }

    /// The most `team/open` and `team/seal` calls that ran at once.
    pub fn most_at_once(&self) -> (usize, usize) {
        (
            self.inner.max_open.load(Ordering::SeqCst),
            self.inner.max_seal.load(Ordering::SeqCst),
        )
    }

    /// The bytes of a file are in the seen ledger.
    pub fn knows(&self, file: &[u8]) -> bool {
        self.side().seen.contains(&digest(file))
    }

    /// Puts the bytes of a file into the seen ledger, as an earlier write of this computer did.
    pub fn learn(&self, file: &[u8]) {
        self.side().seen.insert(digest(file));
    }

    /// A key rotation: a new newest key; every earlier file is now under an old key.
    pub fn rotate(&self) {
        self.side().ring.add_generated(&mut OsEntropy).unwrap();
    }

    /// The plaintext of a file, for checks.
    pub fn plain_of(&self, note: &str, file: &[u8]) -> Option<(Value, String, bool)> {
        let side = self.side();
        let (plain, old) = side.open(note, file).ok()?;
        let (meta, body) = Side::meta_of(&plain)?;
        Some((meta, String::from_utf8(body.to_vec()).ok()?, old))
    }
}

fn serve(stream: &TcpStream, inner: &Inner) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    let mut reader = WipingReader::new(stream);
    let key = match inner.proving {
        Proving::Squatter => proof::key(&inner.token),
        Proving::TeamTokenKey => proof::key_with_label(proof::APP_KEY_LABEL, &inner.team_token),
        Proving::Honest | Proving::UnprovenAnswer => {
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
            let body = br#"{"version":1}"#;
            let proof = proof::proof(&key, &nonce, &head.path, 200, body);
            let keep = turn == 0 && !head.close;
            let _ = writer.write_all(&reply(200, body, &proof, keep));
            if !keep {
                return;
            }
            continue;
        }
        let (status, body) = answer(inner, &head, &mut reader);
        let proof = match inner.proving {
            Proving::UnprovenAnswer => "0".repeat(64),
            _ => proof::proof(&key, &nonce, &head.path, status, body.as_bytes()),
        };
        let _ = writer.write_all(&reply(status, body.as_bytes(), &proof, false));
        let _ = stream.shutdown(Shutdown::Write);
        return;
    }
}

/// Releases a team slot when the call ends.
struct Slot<'a>(&'a Inner, &'a AtomicUsize);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.slots.fetch_sub(1, Ordering::SeqCst);
        self.1.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Hangar's order of checks (ADR 0036, "Order of checks") for one request after a hello.
fn answer(inner: &Inner, head: &http::Head, reader: &mut impl std::io::BufRead) -> (u16, String) {
    let presented = head.token.as_deref().map(|token| token.as_str());
    let team_token = presented == Some(inner.team_token.as_str());
    let notes_token = presented == Some(inner.token.as_str());
    let team = head.path.starts_with("/team/");
    if !head.json {
        return (415, error("unsupported-media-type"));
    }
    if head
        .nonce
        .as_deref()
        .is_none_or(|nonce| !proof::is_hex64(nonce))
    {
        return (400, error("bad-request"));
    }
    if !team || !team_token {
        return (401, error("unauthorized"));
    }
    let big = head.path == "/team/open" || head.path == "/team/seal";
    let limit = if big { TEAM_LIMIT } else { SMALL_LIMIT };
    if head.content_length > limit {
        return (413, error("too-large"));
    }
    let route = match head.path.as_str() {
        "/team/status" => 0,
        "/team/open" => 1,
        "/team/seal" => 2,
        _ => 3,
    };
    // Two team slots for `open` and `seal`, taken before the body is read.
    let _slot = if route == 1 || route == 2 {
        if inner.slots.fetch_add(1, Ordering::SeqCst) >= 2 {
            inner.slots.fetch_sub(1, Ordering::SeqCst);
            return (503, error("busy"));
        }
        let (running, most) = if route == 1 {
            (&inner.running_open, &inner.max_open)
        } else {
            (&inner.running_seal, &inner.max_seal)
        };
        let now = running.fetch_add(1, Ordering::SeqCst) + 1;
        most.fetch_max(now, Ordering::SeqCst);
        Some(Slot(inner, running))
    } else {
        None
    };
    let Ok(bytes) = http::read_body(reader, head.content_length, limit) else {
        return (400, error("bad-request"));
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    lock(&inner.seen).push(Seen {
        path: head.path.clone(),
        team_token,
        notes_token,
        body: text.clone(),
    });
    if route == 3 || lock(&inner.side).outdated {
        return (404, error("unknown-route"));
    }
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return (400, error("bad-request"));
    };
    match value.get("version").and_then(Value::as_u64) {
        None => return (400, error("bad-request")),
        Some(1) => {}
        Some(_) => return (400, error("unsupported-version")),
    }
    let delay = lock(&inner.side).delay;
    thread::sleep(delay);
    match route {
        0 => status(inner, &value),
        1 => open(inner, &value),
        _ => seal(inner, &value),
    }
}

/// Step 14: the route's rate; a `busy` of the rate names the time until the oldest call leaves.
fn rate(inner: &Inner, route: usize, reseal: bool) -> Option<(u16, String)> {
    let now = Instant::now();
    let limit = lock(&inner.side).limits[route];
    let reseal_limit = lock(&inner.side).reseal_limit;
    let mut counted = lock(&inner.counted);
    let calls = &mut counted[route];
    while calls
        .front()
        .is_some_and(|at| now.saturating_duration_since(*at) >= WINDOW)
    {
        calls.pop_front();
    }
    let busy = |oldest: Instant| {
        let wait = WINDOW.saturating_sub(now.saturating_duration_since(oldest));
        Some((
            503,
            format!(
                r#"{{"version":1,"error":"busy","retryMs":{}}}"#,
                wait.as_millis().max(1)
            ),
        ))
    };
    if calls.len() >= limit {
        return busy(*calls.front()?);
    }
    if reseal {
        let mut reseals = lock(&inner.reseals);
        while reseals
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= WINDOW)
        {
            reseals.pop_front();
        }
        if reseals.len() >= reseal_limit {
            return busy(*reseals.front()?);
        }
        reseals.push_back(now);
    }
    calls.push_back(now);
    None
}

fn text<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value.get(name).and_then(Value::as_str)
}

fn folder_shape(folder: &str) -> bool {
    let path = Path::new(folder);
    path.is_absolute() && !folder.contains("..") && !folder.starts_with(r"\\")
}

fn is_vault(text: &str) -> bool {
    text.len() == 32
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Steps 15 to 21 for a known shape: folder known, vault, lock.
fn access(side: &Side, folder: &str, vault: Option<&str>) -> Option<(u16, String)> {
    if !side.known(folder) {
        return Some((404, error("unknown-folder")));
    }
    if let Some(vault) = vault {
        if vault != side.vault.to_hex() {
            return Some((409, error("vault-changed")));
        }
    }
    side.locked.map(|reason| {
        let code = match reason {
            LockedReason::Team => "not-member",
            LockedReason::Link => "not-linked",
            LockedReason::Waiting => "waiting",
            LockedReason::OldServer => "old-server",
        };
        (409, error(code))
    })
}

fn status(inner: &Inner, value: &Value) -> (u16, String) {
    let Some(folder) = text(value, "folder") else {
        return (400, error("bad-request"));
    };
    if value.as_object().is_some_and(|map| map.len() != 2) {
        return (400, error("bad-request"));
    }
    if !folder_shape(folder) {
        return (400, error("invalid"));
    }
    if let Some(busy) = rate(inner, 0, false) {
        return busy;
    }
    let side = lock(&inner.side);
    if !side.known(folder) {
        return (404, error("unknown-folder"));
    }
    let vault = side.vault.to_hex();
    let answer = match side.locked {
        Some(reason) => {
            let reason = match reason {
                LockedReason::Team => "team",
                LockedReason::Link => "link",
                LockedReason::Waiting => "waiting",
                LockedReason::OldServer => "oldServer",
            };
            serde_json::json!({
                "version": 1, "revision": 1, "state": "locked", "reason": reason,
                "vault": vault, "manager": false, "linked": reason != "link"
            })
        }
        None => serde_json::json!({
            "version": 1, "revision": 1, "state": "unlocked", "vault": vault,
            "save": match side.save { SaveRule::Ok => "ok", SaveRule::Renewing => "renewing", SaveRule::Stale => "stale" },
            "verified": side.verified, "manager": false, "linked": true
        }),
    };
    (200, answer.to_string())
}

fn open(inner: &Inner, value: &Value) -> (u16, String) {
    let (Some(folder), Some(vault), Some(notes)) = (
        text(value, "folder"),
        text(value, "vault"),
        value.get("notes").and_then(Value::as_array),
    ) else {
        return (400, error("bad-request"));
    };
    if !folder_shape(folder) || !is_vault(vault) || notes.is_empty() || notes.len() > 64 {
        return (400, error("invalid"));
    }
    let mut ids = HashSet::new();
    let mut files = Vec::new();
    let mut total = 0;
    for entry in notes {
        let (Some(note), Some(file)) = (text(entry, "note"), text(entry, "file")) else {
            return (400, error("bad-request"));
        };
        if !crypto::is_note_id(note) || !ids.insert(note.to_owned()) {
            return (400, error("invalid"));
        }
        let Some(bytes) = decode(file, usize::MAX) else {
            return (400, error("invalid"));
        };
        total += bytes.len();
        files.push((note.to_owned(), bytes));
    }
    if total > MAX_FILE_LEN {
        return (413, error("too-large"));
    }
    if let Some(busy) = rate(inner, 1, false) {
        return busy;
    }
    let mut side = lock(&inner.side);
    if let Some(refused) = access(&side, folder, Some(vault)) {
        return refused;
    }
    let mut results = Vec::new();
    for (note, file) in files {
        match side.open(&note, &file) {
            Ok((plain, old)) => {
                if !old && side.scans_known {
                    side.seen.insert(digest(&file));
                }
                results.push(serde_json::json!({
                    "note": note,
                    "plain": encode(&plain).as_str(),
                    "oldKey": old,
                    "seen": side.seen.contains(&digest(&file)),
                }));
            }
            Err(code) => results.push(serde_json::json!({ "note": note, "error": code })),
        }
    }
    (
        200,
        serde_json::json!({ "version": 1, "results": results }).to_string(),
    )
}

fn seal(inner: &Inner, value: &Value) -> (u16, String) {
    let (Some(folder), Some(vault), Some(kind)) = (
        text(value, "folder"),
        text(value, "vault"),
        text(value, "kind"),
    ) else {
        return (400, error("bad-request"));
    };
    if !folder_shape(folder) || !is_vault(vault) {
        return (400, error("invalid"));
    }
    let note = text(value, "note");
    let from = value
        .get("from")
        .map(|from| (text(from, "note"), text(from, "file")));
    let shape_ok = match kind {
        "write" => note.is_some() && text(value, "plain").is_some() && from.is_none(),
        "copy" => note.is_some() && from.is_some() && text(value, "title").is_some(),
        "restore" => note.is_some() && from.is_some(),
        "reseal" => note.is_none() && from.is_some(),
        _ => return (400, error("invalid")),
    };
    if !shape_ok {
        return (400, error("bad-request"));
    }
    if note.is_some_and(|note| !crypto::is_note_id(note)) {
        return (400, error("invalid"));
    }
    let from = match from {
        Some((Some(id), Some(file))) if crypto::is_note_id(id) => match decode(file, usize::MAX) {
            Some(bytes) => Some((id.to_owned(), bytes)),
            None => return (400, error("invalid")),
        },
        Some(_) => return (400, error("invalid")),
        None => None,
    };
    let plain = match text(value, "plain") {
        Some(plain) => match decode(plain, usize::MAX) {
            Some(bytes) => Some(bytes),
            None => return (400, error("invalid")),
        },
        None => None,
    };
    let checked = {
        let side = lock(&inner.side);
        plain.as_ref().map(|plain| side.written(plain))
    };
    if checked.as_ref().is_some_and(Option::is_none) {
        return (400, error("invalid"));
    }
    if from
        .as_ref()
        .is_some_and(|(_, bytes)| bytes.len() > MAX_FILE_LEN)
        || plain
            .as_ref()
            .is_some_and(|plain| plain.len() > MAX_PLAINTEXT)
    {
        return (413, error("too-large"));
    }
    if let Some(busy) = rate(inner, 2, kind == "reseal") {
        return busy;
    }
    let mut side = lock(&inner.side);
    if let Some(refused) = access(&side, folder, Some(vault)) {
        return refused;
    }
    match side.save {
        SaveRule::Ok => {}
        SaveRule::Renewing => return (409, error("renewing")),
        SaveRule::Stale => return (409, error("stale")),
    }
    let opened = match &from {
        Some((id, bytes)) => match side.open(id, bytes) {
            Ok((plain, old)) => Some((plain, old, side.seen.contains(&digest(bytes)))),
            Err(code) => return from_error(code),
        },
        None => None,
    };
    let person = side.person.clone();
    let (id, file) = match kind {
        "write" => {
            let id = note.unwrap_or_default().to_owned();
            let written = checked.flatten().unwrap_or_default();
            (id.clone(), side.seal(&id, &written, true))
        }
        "copy" => {
            let Some((plain, old, _)) = opened else {
                return (400, error("bad-request"));
            };
            if old {
                return from_error("old-key");
            }
            let title = text(value, "title").unwrap_or_default();
            if crate::notes::validate_title(title).ok().as_deref() != Some(title) {
                return (400, error("invalid"));
            }
            let Some((meta, body)) = Side::meta_of(&plain) else {
                return from_error("unreadable");
            };
            let fresh = Side::with_meta(
                body,
                title,
                meta["created"].as_u64().unwrap_or(0),
                meta["updated"].as_u64().unwrap_or(0),
                &person,
            );
            let id = note.unwrap_or_default().to_owned();
            let learn = side.scans_known;
            (id.clone(), side.seal(&id, &fresh, learn))
        }
        "restore" => {
            let Some((plain, old, seen)) = opened else {
                return (400, error("bad-request"));
            };
            if old && !seen {
                return from_error("old-key");
            }
            let Some((meta, body)) = Side::meta_of(&plain) else {
                return from_error("unreadable");
            };
            let fresh = Side::with_meta(
                body,
                meta["title"].as_str().unwrap_or_default(),
                meta["created"].as_u64().unwrap_or(0),
                meta["updated"].as_u64().unwrap_or(0),
                &person,
            );
            let id = note.unwrap_or_default().to_owned();
            let learn = seen || side.scans_known;
            (id.clone(), side.seal(&id, &fresh, learn))
        }
        _ => {
            let (Some((plain, old, seen)), Some((id, _))) = (opened, &from) else {
                return (400, error("bad-request"));
            };
            if !old {
                return from_error("not-old");
            }
            if !seen {
                return from_error("not-seen");
            }
            let id = id.clone();
            // The plaintext unchanged, `by` included.
            let by = Side::meta_of(&plain)
                .and_then(|(meta, _)| meta["by"].as_str().map(str::to_owned))
                .unwrap_or_default();
            let file = side.seal(&id, &plain, true);
            return (
                200,
                serde_json::json!({
                    "version": 1, "note": id, "file": encode(&file).as_str(), "by": by
                })
                .to_string(),
            );
        }
    };
    let by = person;
    (
        200,
        serde_json::json!({
            "version": 1, "note": id, "file": encode(&file).as_str(), "by": by
        })
        .to_string(),
    )
}
