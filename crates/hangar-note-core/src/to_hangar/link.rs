//! Hangar Note's side of sending a note to Hangar (ADR 0020): the views the windows get, the
//! waiting cards of its own sends, and one thread for Hangar's `events` long poll.
//!
//! - **Sessions:** read on request (a window's dialog), at most every [`SESSIONS_PAUSE`] for real
//!   (a second call within it gets the same answer). Shells are never offered; the window learns
//!   titles, programs, the last part of a folder and states, never a path or a token.
//! - **Send:** the note's text as stored, counted as Hangar counts it and never cut; `source` is
//!   the note's title by the title rule. One send per window and [`SEND_PAUSE`]. A proven
//!   `{ ok, id, waiting }` makes the note "waiting in Hangar" until `send-settled` names its card.
//! - **Events:** polled only while a send of its own waits, or while the notes area is shown and a
//!   window read the sessions within [`Config::interest`]; one poll at a time, at most
//!   [`client::MAX_WAIT_MS`], and also while the sink wants Hangar's team state
//!   ([`LinkSink::team_wanted`]: a team area is shown or a save of a team note waits). The first
//!   poll of a run (the start, after an idle time, a `reset` or a failure) takes only the cursor
//!   with `waitMs` 0, before the sessions are read: Hangar's poll without a cursor swallows what
//!   happens while it waits. `reset` drops the cursor and starts a new run; another `instance`
//!   drops the cards of the run before. `team-changed`, another `instance` and a Hangar that is
//!   gone tell the sink ([`LinkSink::team_changed`]), which reads `team/status` again; so does the
//!   first good read of the same run after a dropped cursor (an idle time, a `reset`, any failed
//!   poll, also a Hangar away for a moment), once however often it failed. After a failed poll
//!   the thread waits at least [`MIN_FAILURE_PAUSE`]. Twice in a row no Hangar at all (no
//!   endpoint, nobody listening, no proof): its cards are gone with it, and no note waits any
//!   more.
//! - **The active project** (ADR 0028): while a sticky note shows only with its project
//!   ([`LinkSink::project_wanted`]), the poll runs too, and every read of the sessions names the
//!   active session's folder to the sink ([`LinkSink::active_changed`], [`active_folder`]): the
//!   start of a run, and after each `sessions-changed`, at most one read per round of at least
//!   250 ms. Two failed polls in a row name none, so the sticky notes show again (fail-open).
//! - **Quitting** cuts the open poll short ([`StreamSlot::cancel`]) and joins the thread.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::client::{
    self, ErrorCode, Events, HangarClient, LinkError, Outcome, Session, SessionKind, SessionState,
};
use super::text::{check_text, is_hidden, source_of, TextProblem, MAX_SEND_CHARS};
use crate::channel::StreamSlot;
use crate::family::{installed_program, FamilyApp};
use crate::fsio::lock;
use crate::service::NoteKey;

/// The least pause after a failed poll (contract: at least 5 s).
pub const MIN_FAILURE_PAUSE: Duration = Duration::from_secs(5);
/// One send per window within this: a double click or a window that calls in a loop sends once.
pub const SEND_PAUSE: Duration = Duration::from_secs(1);
/// `sessions` within this of the last real read answers that read again.
pub const SESSIONS_PAUSE: Duration = Duration::from_millis(250);
/// Every poll round lasts at least this, whatever the answer, so a server that never waits cannot
/// make the poll spin.
const MIN_ROUND: Duration = Duration::from_millis(250);
/// The most waiting cards remembered; Hangar holds at most 20 in all.
const MAX_WAITING: usize = 64;
/// The longest title or program name shown, in characters.
const MAX_SHOWN_CHARS: usize = 200;
/// Failed polls in a row that found no Hangar at all before its cards count as gone: one alone
/// may be Hangar replacing its `endpoint.json` at that moment.
const GONE_AFTER: u32 = 2;

/// Where the worker's news go: the windows in the app, a recorder in tests.
pub trait LinkSink: Send + Sync + 'static {
    /// Hangar's sessions changed; an open dialog reads them again.
    fn sessions_changed(&self);
    /// A note started or stopped waiting in Hangar.
    fn waiting_changed(&self);
    /// Whether the notes area is shown now (not hidden, not minimized).
    fn area_shown(&self) -> bool;
    /// Whether the poll should run for the team routes: a team area is shown, or a save of a team
    /// note waits for Hangar.
    fn team_wanted(&self) -> bool {
        false
    }
    /// Hangar's team state may have changed: `team-changed`, or a cursor dropped within one run.
    fn team_changed(&self) {}
    /// Another run of Hangar answers, or none any more: the team state changed, and whatever
    /// was learned of the run before (the person's name) no longer holds.
    fn team_run_changed(&self) {
        self.team_changed();
    }
    /// Whether the poll should run for sticky notes that show only with their project (ADR 0028).
    fn project_wanted(&self) -> bool {
        false
    }
    /// The folder of Hangar's active session after a read of the sessions, checked as a
    /// `--folder` is ([`client::checked_folder`]); `None` while Hangar names none, refused its
    /// folder, or failed two polls in a row. Told after every read, also when unchanged.
    fn active_changed(&self, _folder: Option<PathBuf>) {}
}

#[derive(Debug, Clone)]
pub struct Config {
    /// Pause after a failed poll; never below [`MIN_FAILURE_PAUSE`] outside this crate's tests.
    pub(crate) failure_pause: Duration,
    /// `waitMs` of every poll.
    pub(crate) wait_ms: u64,
    /// How long after a window read the sessions the poll runs while the notes area is shown.
    pub(crate) interest: Duration,
    /// How often an idle worker looks whether it should poll.
    pub(crate) idle_check: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            failure_pause: MIN_FAILURE_PAUSE,
            wait_ms: client::MAX_WAIT_MS,
            interest: Duration::from_secs(60),
            idle_check: Duration::from_secs(1),
        }
    }
}

/// One agent session as a window shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub id: u64,
    pub title: String,
    pub program: String,
    /// The last part of the session's folder, if it passed the check.
    pub folder_name: Option<String>,
    pub state: SessionState,
    pub active: bool,
}

/// The answer of the window's `hangar_sessions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum SessionsView {
    /// The agent sessions, the active ones first.
    Ok {
        sessions: Vec<SessionView>,
    },
    NotInstalled,
    /// Not running, no channel, or no valid proof.
    Unreachable,
    Busy,
    NotDelivered,
    Refused,
}

/// The answer of a send for the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "kebab-case")]
pub enum SendView {
    /// A waiting card in Hangar.
    Waiting,
    /// Longer than Hangar takes; nothing was sent.
    TooLong {
        chars: usize,
        max: usize,
    },
    Empty,
    NotInstalled,
    Unreachable,
    /// Hangar takes nothing now, or the same window sent a moment ago.
    Busy,
    /// Sent, but not confirmed: it may not have arrived.
    NotDelivered,
    /// The session ended or belongs to an earlier run of Hangar.
    Gone,
    QueueFull,
    Refused,
}

/// A note that waits in Hangar, as a window names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitingNote {
    pub folder_key: String,
    pub id: String,
}

#[derive(Debug, Clone)]
struct Waiting {
    instance: String,
    card: u64,
    note: NoteKey,
}

#[derive(Debug, Clone)]
struct Known {
    instance: String,
    sessions: Vec<Session>,
    at: Instant,
}

#[derive(Debug, Default)]
struct State {
    known: Option<Known>,
    /// When a window last read the sessions.
    interest: Option<Instant>,
    waiting: Vec<Waiting>,
    /// When each window last sent.
    sent: HashMap<String, Instant>,
}

impl State {
    /// Takes a new `sessions` answer; cards of another run are dropped. Whether the waiting notes
    /// changed.
    fn learn(&mut self, sessions: client::Sessions, now: Instant) -> bool {
        let before = self.waiting.len();
        self.waiting
            .retain(|waiting| waiting.instance == sessions.instance);
        self.known = Some(Known {
            instance: sessions.instance,
            sessions: sessions.sessions,
            at: now,
        });
        self.waiting.len() != before
    }

    /// Hangar is gone: nothing is known, no card waits. Whether the waiting notes changed.
    fn forget(&mut self) -> bool {
        self.known = None;
        let changed = !self.waiting.is_empty();
        self.waiting.clear();
        changed
    }

    fn settle(&mut self, instance: &str, settled: &[(u64, Outcome)]) -> bool {
        let before = self.waiting.len();
        self.waiting.retain(|waiting| {
            waiting.instance != instance || !settled.iter().any(|(card, _)| *card == waiting.card)
        });
        self.waiting.len() != before
    }

    fn admit_send(&mut self, label: &str, now: Instant) -> bool {
        self.sent
            .retain(|_, at| now.saturating_duration_since(*at) < SEND_PAUSE);
        if self.sent.contains_key(label) {
            return false;
        }
        self.sent.insert(label.to_owned(), now);
        true
    }
}

enum Msg {
    Wake,
    Stop,
}

struct Shared {
    state: Mutex<State>,
    stop: AtomicBool,
    events_slot: StreamSlot,
    sink: Arc<dyn LinkSink>,
}

/// The handle the app keeps.
pub struct HangarLink {
    /// Hangar's local data folder; `None` when the user's is unknown.
    dir: Option<PathBuf>,
    config: Config,
    shared: Arc<Shared>,
    sender: Option<Sender<Msg>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for HangarLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HangarLink").finish_non_exhaustive()
    }
}

/// Text from Hangar as a window shows it: control characters and invisible ones dropped (also the
/// marks of the writing direction, which could make a title read as another, security review
/// H1), at most [`MAX_SHOWN_CHARS`], trimmed.
fn shown(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter(|c| !c.is_control() && !is_hidden(*c))
        .take(MAX_SHOWN_CHARS)
        .collect();
    kept.trim().to_owned()
}

/// The folder of Hangar's active session (ADR 0028): the one session marked `active`, a shell as
/// well as an agent (both work in their folder), if its folder passed the check. `None` when no
/// session is active or its folder was refused.
pub fn active_folder(sessions: &[Session]) -> Option<PathBuf> {
    sessions
        .iter()
        .find(|session| session.active)
        .and_then(|session| session.folder.clone())
}

/// The agent sessions as a window sees them: shells left out, the active ones first, otherwise in
/// Hangar's order.
pub fn session_views(sessions: &[Session]) -> Vec<SessionView> {
    let mut views: Vec<SessionView> = sessions
        .iter()
        .filter(|session| session.kind == SessionKind::Agent)
        .map(|session| SessionView {
            id: session.id,
            title: shown(&session.title),
            program: shown(&session.program),
            folder_name: session
                .folder
                .as_deref()
                .and_then(Path::file_name)
                .map(|name| shown(&name.to_string_lossy()))
                .filter(|name| !name.is_empty()),
            state: session.state,
            active: session.active,
        })
        .collect();
    views.sort_by_key(|view| !view.active);
    views
}

fn sessions_failure(error: &LinkError) -> SessionsView {
    match error {
        LinkError::NotRunning | LinkError::NotProven => SessionsView::Unreachable,
        LinkError::Busy | LinkError::Refused(ErrorCode::Busy) => SessionsView::Busy,
        LinkError::NotDelivered => SessionsView::NotDelivered,
        LinkError::Refused(_) | LinkError::Invalid | LinkError::Io(_) => SessionsView::Refused,
    }
}

fn send_failure(error: &LinkError, chars: usize) -> SendView {
    match error {
        LinkError::NotRunning | LinkError::NotProven => SendView::Unreachable,
        LinkError::Busy | LinkError::Refused(ErrorCode::Busy) => SendView::Busy,
        // A proven answer that does not confirm: the card may be there or not.
        LinkError::NotDelivered | LinkError::Invalid => SendView::NotDelivered,
        LinkError::Refused(ErrorCode::UnknownSession | ErrorCode::Ended) => SendView::Gone,
        LinkError::Refused(ErrorCode::TooLarge) => SendView::TooLong {
            chars,
            max: MAX_SEND_CHARS,
        },
        LinkError::Refused(ErrorCode::QueueFull) => SendView::QueueFull,
        LinkError::Refused(ErrorCode::Invalid | ErrorCode::BadRequest | ErrorCode::Other)
        | LinkError::Io(_) => SendView::Refused,
    }
}

impl HangarLink {
    /// No Hangar at all: never installed, nothing polled. For tests of the app.
    pub fn disabled(sink: Arc<dyn LinkSink>) -> Self {
        Self {
            dir: None,
            config: Config::default(),
            shared: Arc::new(Shared {
                state: Mutex::default(),
                stop: AtomicBool::new(true),
                events_slot: StreamSlot::default(),
                sink,
            }),
            sender: None,
            thread: Mutex::default(),
        }
    }

    /// Starts the poll thread for Hangar's data folder `dir`.
    pub fn start(dir: Option<PathBuf>, sink: Arc<dyn LinkSink>) -> Self {
        Self::start_with(dir, sink, Config::default())
    }

    pub(crate) fn start_with(
        dir: Option<PathBuf>,
        sink: Arc<dyn LinkSink>,
        config: Config,
    ) -> Self {
        let mut link = Self::disabled(sink);
        link.config = config;
        let Some(folder) = dir.clone() else {
            return link;
        };
        link.dir = dir;
        link.shared.stop.store(false, Ordering::SeqCst);
        let (sender, receiver) = mpsc::channel();
        let worker = Worker {
            dir: folder,
            config: link.config.clone(),
            shared: link.shared.clone(),
            receiver,
        };
        match thread::Builder::new()
            .name("hangar-events".into())
            .spawn(move || worker.run())
        {
            Ok(handle) => {
                *lock(&link.thread) = Some(handle);
                link.sender = Some(sender);
            }
            Err(error) => {
                eprintln!("hangar-note: Hangar's events are not read: {error}");
                link.shared.stop.store(true, Ordering::SeqCst);
            }
        }
        link
    }

    fn wake(&self) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(Msg::Wake);
        }
    }

    /// Lets an idle poll look at once whether it should run (a sticky note began to follow its
    /// project), instead of within its next idle check.
    pub fn nudge(&self) {
        self.wake();
    }

    /// The folder of Hangar's active session now (ADR 0028), read as a window's dialog reads the
    /// sessions: at most every [`SESSIONS_PAUSE`] for real. `None` when Hangar is not installed,
    /// does not answer, or names no active session with a valid folder, and also without a poll
    /// thread: nothing would correct the answer later, so the sticky notes stay shown (fail-open).
    pub fn active_folder_now(&self) -> Option<PathBuf> {
        if self.sender.is_none() || !self.installed() {
            return None;
        }
        self.read_sessions(Instant::now())
            .ok()
            .and_then(|sessions| active_folder(&sessions))
    }

    /// Whether Hangar is installed for this user (ADR 0013), looked at anew.
    pub fn installed(&self) -> bool {
        self.dir
            .as_deref()
            .is_some_and(|dir| installed_program(dir, FamilyApp::Hangar).is_some())
    }

    fn client(&self) -> Result<HangarClient, LinkError> {
        let dir = self.dir.as_deref().ok_or(LinkError::NotRunning)?;
        HangarClient::from_dir(dir)
    }

    /// Reads the sessions anew (or the read of the last [`SESSIONS_PAUSE`]) and keeps them, with
    /// their `instance`, for a send.
    fn read_sessions(&self, now: Instant) -> Result<Vec<Session>, LinkError> {
        if let Some(known) = &lock(&self.shared.state).known {
            if now.saturating_duration_since(known.at) < SESSIONS_PAUSE {
                return Ok(known.sessions.clone());
            }
        }
        match self.client().and_then(|client| client.sessions(None)) {
            Ok(sessions) => {
                let list = sessions.sessions.clone();
                let changed = lock(&self.shared.state).learn(sessions, now);
                if changed {
                    self.shared.sink.waiting_changed();
                }
                Ok(list)
            }
            Err(error) => {
                if matches!(error, LinkError::NotRunning | LinkError::NotProven) {
                    lock(&self.shared.state).known = None;
                }
                Err(error)
            }
        }
    }

    /// The agent sessions for a window's dialog. Counts as interest: while the notes area is shown
    /// the events are read for a while, so the dialog follows changes.
    pub fn sessions(&self) -> SessionsView {
        if !self.installed() {
            return SessionsView::NotInstalled;
        }
        let now = Instant::now();
        lock(&self.shared.state).interest = Some(now);
        self.wake();
        match self.read_sessions(now) {
            Ok(sessions) => SessionsView::Ok {
                sessions: session_views(&sessions),
            },
            Err(error) => sessions_failure(&error),
        }
    }

    /// Sends `text` (the note `note` as stored, titled `title`) from the window `label` to the
    /// agent session `session` as a waiting card.
    pub fn send(
        &self,
        label: &str,
        note: NoteKey,
        text: &str,
        title: &str,
        session: u64,
    ) -> SendView {
        if !self.installed() {
            return SendView::NotInstalled;
        }
        let now = Instant::now();
        if !lock(&self.shared.state).admit_send(label, now) {
            return SendView::Busy;
        }
        let chars = match check_text(text) {
            Ok(chars) => chars,
            Err(TextProblem::Empty) => return SendView::Empty,
            Err(TextProblem::TooLong { chars }) => {
                return SendView::TooLong {
                    chars,
                    max: MAX_SEND_CHARS,
                }
            }
            Err(TextProblem::PosesAsHeader) => return SendView::Refused,
        };
        let target = |state: &State| {
            state.known.as_ref().and_then(|known| {
                known
                    .sessions
                    .iter()
                    .find(|each| each.id == session)
                    .map(|each| (known.instance.clone(), each.kind))
            })
        };
        let mut found = target(&lock(&self.shared.state));
        if found.is_none() {
            // Not in the last list (or none read yet): ask once more before calling it gone.
            if let Err(error) = self.read_sessions(now) {
                return send_failure(&error, chars);
            }
            found = target(&lock(&self.shared.state));
        }
        let Some((instance, kind)) = found else {
            return SendView::Gone;
        };
        if kind == SessionKind::Shell {
            // Never offered; a window that names one anyway gets the answer Hangar would give.
            return SendView::Refused;
        }
        let source = source_of(title);
        let result = self
            .client()
            .and_then(|client| client.send(&instance, session, text, source.as_deref()));
        match result {
            Ok(card) => {
                {
                    let mut state = lock(&self.shared.state);
                    if state.waiting.len() >= MAX_WAITING {
                        state.waiting.remove(0);
                    }
                    state.waiting.push(Waiting {
                        instance,
                        card,
                        note,
                    });
                }
                self.shared.sink.waiting_changed();
                self.wake();
                SendView::Waiting
            }
            Err(error) => {
                if matches!(
                    error,
                    LinkError::Refused(ErrorCode::UnknownSession | ErrorCode::Ended)
                ) {
                    // The list is stale: the next dialog reads it anew.
                    lock(&self.shared.state).known = None;
                }
                send_failure(&error, chars)
            }
        }
    }

    /// The notes with a card waiting in Hangar, each once.
    pub fn waiting(&self) -> Vec<WaitingNote> {
        let state = lock(&self.shared.state);
        let mut notes: Vec<WaitingNote> = Vec::new();
        for waiting in &state.waiting {
            let note = WaitingNote {
                folder_key: waiting.note.scope.clone(),
                id: waiting.note.id.clone(),
            };
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
        notes
    }

    /// Ends the poll thread: an open poll is cut short, so this returns quickly.
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(sender) = &self.sender {
            let _ = sender.send(Msg::Stop);
        }
        self.shared.events_slot.cancel();
        let handle = lock(&self.thread).take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Drop for HangarLink {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Worker {
    dir: PathBuf,
    config: Config,
    shared: Arc<Shared>,
    receiver: Receiver<Msg>,
}

/// Where a poll stands.
#[derive(Debug, Default)]
struct Poll {
    client: Option<HangarClient>,
    /// The run of Hangar the cursor belongs to, read before the first poll.
    instance: Option<String>,
    /// `None` before the first answer of this run.
    cursor: Option<String>,
    /// Failed polls in a row that found no Hangar at all.
    misses: u32,
    /// The last run of Hangar the poll saw, kept across idle times: a new one tells the team
    /// area that its state may have changed.
    seen_instance: Option<String>,
    /// The cursor was dropped within the run (an idle time, a `reset`, a failed poll) since the
    /// last read of the sessions, and a `team-changed` of that time with it.
    dropped: bool,
    /// Failed polls in a row, of any kind: at [`GONE_AFTER`] the active folder counts as unknown.
    failures: u32,
}

impl Worker {
    fn stopped(&self) -> bool {
        self.shared.stop.load(Ordering::SeqCst)
    }

    /// Whether to poll now: a card of its own waits, or the notes area is shown and a window read
    /// the sessions a short while ago.
    fn wanted(&self) -> bool {
        let (waiting, interested) = {
            let state = lock(&self.shared.state);
            let interested = state
                .interest
                .is_some_and(|at| at.elapsed() < self.config.interest);
            (!state.waiting.is_empty(), interested)
        };
        waiting
            || (interested && self.shared.sink.area_shown())
            || self.shared.sink.team_wanted()
            || self.shared.sink.project_wanted()
    }

    /// Waits up to `time` or until a message; `false` once the worker is to stop.
    fn pause(&self, time: Duration) -> bool {
        let until = Instant::now() + time;
        loop {
            if self.stopped() {
                return false;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            match self.receiver.recv_timeout(left) {
                Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => return false,
                // A wake does not shorten a pause after a failure or a round.
                Ok(Msg::Wake) | Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Idle: waits for a wake or the next look, `false` once the worker is to stop.
    fn idle(&self) -> bool {
        match self.receiver.recv_timeout(self.config.idle_check) {
            Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => false,
            Ok(Msg::Wake) | Err(RecvTimeoutError::Timeout) => !self.stopped(),
        }
    }

    fn run(self) {
        let mut poll = Poll::default();
        loop {
            if self.stopped() {
                return;
            }
            if !self.wanted() {
                // A cursor kept across an idle time would only end in `reset`.
                poll.instance = None;
                poll.cursor = None;
                poll.dropped = true;
                if !self.idle() {
                    return;
                }
                continue;
            }
            let started = Instant::now();
            match self.round(&mut poll) {
                Ok(()) => {
                    poll.misses = 0;
                    poll.failures = 0;
                    let rest = MIN_ROUND.saturating_sub(started.elapsed());
                    if !self.pause(rest) {
                        return;
                    }
                }
                Err(error) => {
                    if self.stopped() {
                        return;
                    }
                    poll.client = None;
                    poll.instance = None;
                    poll.cursor = None;
                    // Every failure drops the cursor, and a `team-changed` Hangar logged meanwhile
                    // with it: the next good read of the same run tells the sink once, however
                    // often it failed until then. A Hangar away for a moment (one miss, below
                    // `GONE_AFTER`) counts too; a new run or a Hangar gone are told anyway.
                    poll.dropped = true;
                    poll.failures = poll.failures.saturating_add(1);
                    if poll.failures == GONE_AFTER {
                        // No answer to trust: the sticky notes of every project show (fail-open).
                        self.shared.sink.active_changed(None);
                    }
                    if matches!(error, LinkError::NotRunning | LinkError::NotProven) {
                        poll.misses = poll.misses.saturating_add(1);
                        if poll.misses >= GONE_AFTER && lock(&self.shared.state).forget() {
                            self.shared.sink.waiting_changed();
                        }
                        if poll.misses == GONE_AFTER && poll.seen_instance.take().is_some() {
                            // Hangar is gone: the team area says so instead of its notes.
                            self.shared.sink.team_run_changed();
                        }
                    } else {
                        poll.misses = 0;
                        eprintln!("hangar-note: Hangar's events: {error}");
                    }
                    if !self.pause(self.config.failure_pause) {
                        return;
                    }
                }
            }
        }
    }

    /// Reads the sessions for the run they belong to and keeps them. A run other than the last
    /// one seen (Hangar started anew) tells the team area, and so does the first read of the same
    /// run after an idle time, a `reset` or a failure, whose dropped cursor may have taken a
    /// `team-changed` along.
    fn refresh(&self, client: &HangarClient, poll: &mut Poll) -> Result<String, LinkError> {
        // Through the poll's slot, so quitting cuts this read short as well (security review N1).
        let instance = self.read_active(client)?;
        if poll.seen_instance.as_deref() != Some(instance.as_str()) {
            poll.seen_instance = Some(instance.clone());
            self.shared.sink.team_run_changed();
        } else if poll.dropped {
            self.shared.sink.team_changed();
        }
        poll.dropped = false;
        Ok(instance)
    }

    /// Reads the sessions, keeps them and names the active folder to the sink; returns the run
    /// they belong to.
    fn read_active(&self, client: &HangarClient) -> Result<String, LinkError> {
        let sessions = client.sessions(Some(&self.shared.events_slot))?;
        let instance = sessions.instance.clone();
        let active = active_folder(&sessions.sessions);
        let changed = lock(&self.shared.state).learn(sessions, Instant::now());
        if changed {
            self.shared.sink.waiting_changed();
        }
        self.shared.sink.active_changed(active);
        Ok(instance)
    }

    /// Starts a run of polls: the cursor first, then the sessions, the run they belong to and
    /// what the sink is told of it. Hangar's poll without a cursor holds its whole wait and then
    /// names only where its log stands; whatever happened meanwhile is in neither its answer nor
    /// that cursor (seen against Hangar's real channel). So it does not wait, and it comes before
    /// the read of the state: a change before the cursor is in the state read after it (the sink
    /// reads `team/status` on its news), one after the cursor comes with the next poll.
    fn begin(&self, client: &HangarClient, poll: &mut Poll) -> Result<(String, String), LinkError> {
        let first = client.events(None, 0, Some(&self.shared.events_slot))?;
        let Events::Changes {
            cursor,
            sessions_changed,
            team_changed,
            settled,
        } = first
        else {
            // Nothing to drop without a cursor: an answer against the contract.
            return Err(LinkError::Invalid);
        };
        let instance = self.refresh(client, poll)?;
        // Hangar names no events here; should one come anyway, it is not lost.
        self.take(&instance, sessions_changed, team_changed, &settled);
        poll.instance = Some(instance.clone());
        poll.cursor = Some(cursor.clone());
        Ok((instance, cursor))
    }

    /// Passes the news of one answer on.
    fn take(
        &self,
        instance: &str,
        sessions_changed: bool,
        team_changed: bool,
        settled: &[(u64, Outcome)],
    ) {
        if lock(&self.shared.state).settle(instance, settled) {
            self.shared.sink.waiting_changed();
        }
        if sessions_changed {
            self.shared.sink.sessions_changed();
        }
        if team_changed {
            self.shared.sink.team_changed();
        }
    }

    /// One poll: the client and the start of a run first if no cursor is known, then the long
    /// poll with the cursor.
    fn round(&self, poll: &mut Poll) -> Result<(), LinkError> {
        // Taken out while the round runs; kept only when it went well.
        let client = match poll.client.take() {
            Some(client) => client,
            None => HangarClient::from_dir(&self.dir)?,
        };
        let (instance, cursor) = match (poll.instance.clone(), poll.cursor.clone()) {
            (Some(instance), Some(cursor)) => (instance, cursor),
            _ => self.begin(&client, poll)?,
        };
        match client.events(
            Some(&cursor),
            self.config.wait_ms,
            Some(&self.shared.events_slot),
        )? {
            Events::Reset => {
                // The next round starts anew: cursor, sessions, run. The same run then tells the
                // team area, as a `team-changed` may have gone with the cursor (a new run tells
                // it anyway).
                poll.instance = None;
                poll.cursor = None;
                poll.dropped = true;
                self.shared.sink.sessions_changed();
            }
            Events::Changes {
                cursor,
                sessions_changed,
                team_changed,
                settled,
            } => {
                poll.cursor = Some(cursor);
                self.take(&instance, sessions_changed, team_changed, &settled);
                if sessions_changed && self.shared.sink.project_wanted() {
                    // The active session may be another one now (ADR 0028). One read per round,
                    // and every round lasts at least `MIN_ROUND`.
                    if self.read_active(&client)? != instance {
                        // Another run answers on the same channel: the next round starts anew.
                        poll.instance = None;
                        poll.cursor = None;
                        poll.dropped = true;
                    }
                }
            }
        }
        poll.client = Some(client);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: u64, kind: SessionKind, active: bool) -> Session {
        Session {
            id,
            title: format!("Session {id}\u{7}"),
            folder: Some(PathBuf::from(if cfg!(windows) {
                r"C:\work\Project"
            } else {
                "/work/Project"
            })),
            program: "claude".into(),
            kind,
            state: SessionState::Idle,
            active,
        }
    }

    #[test]
    fn shells_are_never_offered_and_active_sessions_come_first() {
        let views = session_views(&[
            session(1, SessionKind::Agent, false),
            session(2, SessionKind::Shell, true),
            session(3, SessionKind::Agent, true),
            session(4, SessionKind::Agent, false),
        ]);
        assert_eq!(
            views.iter().map(|view| view.id).collect::<Vec<_>>(),
            [3, 1, 4]
        );
        assert_eq!(views[0].title, "Session 3");
        // Marks of the writing direction never reach the window (security review H1).
        let mut turned = session(6, SessionKind::Agent, false);
        turned.title = "safe\u{202E}txt.exe\u{2066}x\u{2069}".into();
        turned.program = "\u{2067}claude\u{2068}".into();
        let view = &session_views(&[turned])[0];
        assert_eq!(view.title, "safetxt.exex");
        assert_eq!(view.program, "claude");
        assert_eq!(views[0].folder_name.as_deref(), Some("Project"));
        let json = serde_json::to_value(&views[0]).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "id": 3, "title": "Session 3", "program": "claude",
                "folderName": "Project", "state": "idle", "active": true
            })
        );
        let mut long = session(5, SessionKind::Agent, false);
        long.title = "t".repeat(500);
        long.folder = None;
        let view = &session_views(&[long])[0];
        assert_eq!(view.title.chars().count(), MAX_SHOWN_CHARS);
        assert_eq!(view.folder_name, None);
    }

    #[test]
    fn the_views_have_fixed_shapes() {
        assert_eq!(
            serde_json::to_value(SendView::TooLong {
                chars: 8123,
                max: 8000
            })
            .unwrap(),
            serde_json::json!({ "result": "too-long", "chars": 8123, "max": 8000 })
        );
        assert_eq!(
            serde_json::to_value(SendView::QueueFull).unwrap(),
            serde_json::json!({ "result": "queue-full" })
        );
        assert_eq!(
            serde_json::to_value(SendView::NotDelivered).unwrap(),
            serde_json::json!({ "result": "not-delivered" })
        );
        assert_eq!(
            serde_json::to_value(SessionsView::NotInstalled).unwrap(),
            serde_json::json!({ "status": "not-installed" })
        );
        assert_eq!(
            serde_json::to_value(SessionsView::Ok {
                sessions: Vec::new()
            })
            .unwrap(),
            serde_json::json!({ "status": "ok", "sessions": [] })
        );
        assert_eq!(
            serde_json::to_value(WaitingNote {
                folder_key: "general".into(),
                id: "x".into()
            })
            .unwrap(),
            serde_json::json!({ "folderKey": "general", "id": "x" })
        );
    }

    #[test]
    fn every_failure_has_one_answer_for_the_window() {
        use LinkError as E;
        for (error, sessions, send) in [
            (
                E::NotRunning,
                SessionsView::Unreachable,
                SendView::Unreachable,
            ),
            (
                E::NotProven,
                SessionsView::Unreachable,
                SendView::Unreachable,
            ),
            (E::Busy, SessionsView::Busy, SendView::Busy),
            (
                E::Refused(ErrorCode::Busy),
                SessionsView::Busy,
                SendView::Busy,
            ),
            (
                E::NotDelivered,
                SessionsView::NotDelivered,
                SendView::NotDelivered,
            ),
            (E::Invalid, SessionsView::Refused, SendView::NotDelivered),
            (
                E::Refused(ErrorCode::UnknownSession),
                SessionsView::Refused,
                SendView::Gone,
            ),
            (
                E::Refused(ErrorCode::Ended),
                SessionsView::Refused,
                SendView::Gone,
            ),
            (
                E::Refused(ErrorCode::QueueFull),
                SessionsView::Refused,
                SendView::QueueFull,
            ),
            (
                E::Refused(ErrorCode::TooLarge),
                SessionsView::Refused,
                SendView::TooLong {
                    chars: 9,
                    max: MAX_SEND_CHARS,
                },
            ),
            (
                E::Refused(ErrorCode::Invalid),
                SessionsView::Refused,
                SendView::Refused,
            ),
            (
                E::Refused(ErrorCode::BadRequest),
                SessionsView::Refused,
                SendView::Refused,
            ),
            (
                E::Refused(ErrorCode::Other),
                SessionsView::Refused,
                SendView::Refused,
            ),
        ] {
            assert_eq!(sessions_failure(&error), sessions, "{error:?}");
            assert_eq!(send_failure(&error, 9), send, "{error:?}");
        }
    }

    #[test]
    fn a_window_sends_once_a_second() {
        let mut state = State::default();
        let start = Instant::now() + Duration::from_secs(60);
        assert!(state.admit_send("hub", start));
        assert!(!state.admit_send("hub", start + SEND_PAUSE / 2));
        assert!(state.admit_send("note-a", start + SEND_PAUSE / 2));
        assert!(state.admit_send("hub", start + SEND_PAUSE));
        assert!(state.sent.len() <= 2);
    }

    #[test]
    fn cards_of_another_run_are_dropped_and_settled_ones_go() {
        let note = |id: &str| NoteKey {
            scope: "general".into(),
            id: id.into(),
        };
        let mut state = State::default();
        for (instance, card, id) in [("a", 1, "x"), ("a", 2, "y"), ("b", 1, "z")] {
            state.waiting.push(Waiting {
                instance: instance.into(),
                card,
                note: note(id),
            });
        }
        // Card 1 of run "a" only, not card 1 of run "b".
        assert!(state.settle("a", &[(1, Outcome::Pasted)]));
        assert!(!state.settle("a", &[(7, Outcome::Discarded)]));
        assert_eq!(state.waiting.len(), 2);
        let changed = state.learn(
            client::Sessions {
                instance: "b".into(),
                sessions: Vec::new(),
            },
            Instant::now(),
        );
        assert!(changed);
        assert_eq!(state.waiting.len(), 1);
        assert_eq!(state.waiting[0].note.id, "z");
        assert!(state.forget());
        assert!(!state.forget());
    }

    #[test]
    fn the_failure_pause_is_at_least_five_seconds() {
        assert!(Config::default().failure_pause >= Duration::from_secs(5));
        assert_eq!(MIN_FAILURE_PAUSE, Duration::from_secs(5));
        assert!(Config::default().wait_ms <= client::MAX_WAIT_MS);
    }
}
