//! The chat in an open note (ADR 0050): Hangar Note's side of Hangar's chat routes. One run per
//! window at most. Every start carries a mark the window counts up; a stop, a newer start or the
//! window's end makes the mark dead, also before its run is known. The window never sees a run id,
//! a path or a key; it hands in the text it shows, which must be the saved note, and gets back what
//! to say and, at most, a proposed new text. Nothing here ever writes a note: keeping a proposal is
//! an ordinary edit in the window.

pub mod answer;
pub mod ask;
pub mod check;
pub mod prefs;
pub mod prompt;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use self::answer::Kind;
use self::check::Lost;
use self::prefs::{Level, PrefsFile};
use self::prompt::{Turn, MAX_QUESTION_CHARS};
use crate::family::{installed_program, FamilyApp};
use crate::fsio::lock;
use crate::notes::MAX_NOTE_BYTES;
use crate::to_hangar::chat::{
    ChatError, ChatModel, ChatModels, ChatProvider, Effort, Failure, Message, RunEnd, MAX_WAIT_MS,
};
use crate::to_hangar::client::HangarClient;

/// Polls in a row that may fail for a passing reason before the run counts as lost.
const MAX_FAILURES: u32 = 5;

/// The note a run is asked about, read by the backend.
pub struct Source {
    /// The saved text.
    pub saved: Zeroizing<String>,
    /// A shared note (ADR 0021, 0022): only a model on this computer may read it.
    pub shared: bool,
}

/// What the window asks.
#[derive(Debug, Deserialize)]
pub struct Ask {
    /// The text the window shows; it must be the saved one.
    pub text: String,
    /// The selected part, as positions of the window's editor (UTF-16 units).
    #[serde(default)]
    pub selection: Option<(usize, usize)>,
    pub model: String,
    /// The destination the window showed for it (`ChatModel::target`).
    pub target: String,
    /// How long it may think; sent only if the fresh list still names the level for the model.
    /// `None`: the provider's own default.
    #[serde(default)]
    pub effort: Option<Effort>,
    pub question: String,
    #[serde(default)]
    pub history: Vec<Turn>,
    /// An open proposal to refine: the model reads it in place of the note. What it proposes is
    /// still compared with the saved note, so keeping it stays one change.
    #[serde(default)]
    pub draft: Option<String>,
}

/// Why Hangar cannot serve a chat now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Unavailable {
    NotInstalled,
    Unreachable,
    Outdated,
    Busy,
    Refused,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ModelsView {
    Ok {
        /// In display order, also those without a model right now.
        providers: Vec<ChatProvider>,
        models: Vec<ChatModel>,
        complete: bool,
        truncated: bool,
        /// The model chosen last, if a note may go to it unasked: one on this computer, or one
        /// that still goes where it went then.
        chosen: Option<String>,
        /// The providers agreed to already (`ChatModel::consent_key`).
        consents: Vec<String>,
        /// The level chosen last per model id, where the model still takes it.
        efforts: BTreeMap<String, Effort>,
    },
    Unavailable {
        reason: Unavailable,
    },
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum StartView {
    Started,
    /// Ask first: the note would leave this computer. Nothing was sent.
    #[serde(rename_all = "camelCase")]
    Consent {
        key: String,
        source: String,
        network: bool,
    },
    /// A shared note goes to no model outside this computer.
    LocalOnly,
    ModelGone,
    /// The model now goes elsewhere than the window showed. Nothing was sent.
    ModelChanged,
    /// Stopped, replaced or the window gone before it began.
    Cancelled,
    /// The text in the window is not the saved note.
    Changed,
    TooLong,
    NotDelivered,
    #[serde(rename_all = "camelCase")]
    Busy {
        retry_ms: Option<u64>,
    },
    Unavailable {
        reason: Unavailable,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Nothing {
    Empty,
    ThinkingOnly,
    EmptyNote,
    TooBig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EndView {
    Finished,
    Length,
    Cancelled,
    Failed,
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum NextView {
    Writing {
        reply: String,
        /// The whole note as it would be, as far as written.
        text: Option<String>,
        thinking: bool,
    },
    Done {
        end: EndView,
        code: Option<Failure>,
        reply: String,
        /// Set only for a finished answer with a whole new text that differs from the note.
        text: Option<String>,
        /// A text was begun and not finished: nothing of it is offered.
        incomplete: bool,
        /// The answer's new text is the note as it is.
        unchanged: bool,
        /// Why a run that ended well brought nothing.
        nothing: Option<Nothing>,
        lost: Lost,
    },
    /// No run of this window: it was cancelled or forgotten.
    Gone,
    /// Hangar quit or lost the run.
    Lost,
}

struct Run {
    mark: u64,
    run: String,
    cursor: Option<String>,
    answer: Zeroizing<String>,
    base: Zeroizing<String>,
    selection: Option<(usize, usize)>,
    /// What the model read, and the part of it a block replaces.
    read: Zeroizing<String>,
    part: Zeroizing<String>,
    failures: u32,
    /// A question over all notes (`ask`): its answer is plain text and proposes nothing.
    ask: Option<ask::Asked>,
}

#[derive(Default)]
struct Window {
    /// How often the window under this name went: what one that went asked for gets nothing.
    epoch: u64,
    /// The mark of the latest start.
    latest: u64,
    /// Marks up to this one were stopped.
    dead: u64,
    run: Option<Run>,
    /// The consent the latest start asked for; it can be given once.
    consent: Option<String>,
    /// That consent, given: it holds for the next start only and is kept for good once that start
    /// went out, so one stopped in between leaves nothing behind.
    agreed: Option<String>,
    /// What the questions over all notes of this window hold (`ask`).
    ask: ask::State,
}

impl Window {
    fn wanted(&self, epoch: u64, mark: u64) -> bool {
        self.epoch == epoch && self.latest == mark && mark > self.dead
    }
}

/// A model that may be sent to now.
struct Admitted {
    client: HangarClient,
    model: ChatModel,
    /// Agreed to for this start: kept once it went out.
    new_consent: Option<String>,
}

/// The model `id` of the list, if it still goes to `target`.
fn found(list: &mut ChatModels, id: &str, target: &str) -> Result<ChatModel, StartView> {
    let Some(at) = list.models.iter().position(|model| model.id == id) else {
        return Err(if list.complete {
            StartView::ModelGone
        } else {
            StartView::Busy { retry_ms: None }
        });
    };
    // What the window showed is what the person decided about.
    if list.models[at].target != target {
        return Err(StartView::ModelChanged);
    }
    Ok(list.models.swap_remove(at))
}

/// A run that is over for its window and still has to be ended at Hangar.
pub struct Ended(String);

pub struct NoteChat {
    hangar_dir: Option<PathBuf>,
    prefs: PrefsFile,
    windows: Mutex<HashMap<String, Window>>,
}

/// Line ends as the editor has them.
fn editor_text(text: &str) -> Zeroizing<String> {
    Zeroizing::new(text.replace("\r\n", "\n").replace('\r', "\n"))
}

/// The byte offset of the UTF-16 position `at`; `None` beyond the end or inside a character.
fn byte_at(text: &str, at: usize) -> Option<usize> {
    let mut units = 0;
    for (byte, c) in text.char_indices() {
        if units >= at {
            return (units == at).then_some(byte);
        }
        units += c.len_utf16();
    }
    (units == at).then_some(text.len())
}

/// The whole note with the block of an answer in place; `None` where the block does not say
/// clearly what it replaces.
fn proposed(
    base: &str,
    selection: Option<(usize, usize)>,
    kind: Kind,
    text: &str,
    done: bool,
) -> Option<String> {
    if text.trim().is_empty() {
        return None;
    }
    let kept_newline = |new: String, old: &str| {
        if old.ends_with('\n') && !new.ends_with('\n') {
            new + "\n"
        } else {
            new
        }
    };
    match (kind, selection) {
        (Kind::Note, None) => Some(kept_newline(text.to_owned(), base)),
        (Kind::Selection, Some((from, to))) => {
            let part = kept_newline(text.to_owned(), &base[from..to]);
            Some(format!("{}{part}{}", &base[..from], &base[to..]))
        }
        // The whole note although a part was asked: taken only if all around the part is there.
        (Kind::Note, Some((from, to))) => {
            let (head, tail) = (&base[..from], &base[to..]);
            let new = kept_newline(text.to_owned(), base);
            (done
                && new.len() >= head.len() + tail.len()
                && new.starts_with(head)
                && new.ends_with(tail))
            .then_some(new)
        }
        (Kind::Selection, None) => None,
    }
}

impl NoteChat {
    pub fn new(hangar_dir: Option<PathBuf>, data_dir: &Path) -> Self {
        Self {
            hangar_dir,
            prefs: PrefsFile::new(data_dir),
            windows: Mutex::default(),
        }
    }

    fn client(&self) -> Result<HangarClient, ChatError> {
        let dir = self.hangar_dir.as_deref().ok_or(ChatError::Unreachable)?;
        Ok(HangarClient::from_dir(dir)?)
    }

    fn unavailable(&self, error: ChatError) -> Unavailable {
        match error {
            ChatError::Unreachable => {
                let installed = self
                    .hangar_dir
                    .as_deref()
                    .is_some_and(|dir| installed_program(dir, FamilyApp::Hangar).is_some());
                if installed {
                    Unavailable::Unreachable
                } else {
                    Unavailable::NotInstalled
                }
            }
            ChatError::Outdated => Unavailable::Outdated,
            ChatError::Busy { .. } | ChatError::NotDelivered => Unavailable::Busy,
            _ => Unavailable::Refused,
        }
    }

    pub fn models(&self) -> ModelsView {
        match self.client().and_then(|client| client.chat_models()) {
            Ok(list) => {
                let prefs = self.prefs.read();
                let chosen = prefs.model.filter(|id| {
                    list.models.iter().any(|model| {
                        model.id == *id
                            && (model.stays_here()
                                || prefs.target.as_deref() == Some(model.target.as_str()))
                    })
                });
                let efforts = prefs
                    .efforts
                    .into_iter()
                    .filter(|each| {
                        list.models.iter().any(|model| {
                            model.id == each.model && model.efforts.contains(&each.effort)
                        })
                    })
                    .map(|each| (each.model, each.effort))
                    .collect();
                ModelsView::Ok {
                    providers: list.providers,
                    models: list.models,
                    complete: list.complete,
                    truncated: list.truncated,
                    chosen,
                    consents: prefs.consents,
                    efforts,
                }
            }
            Err(error) => ModelsView::Unavailable {
                reason: self.unavailable(error),
            },
        }
    }

    /// The person agreed to send notes where this window's last start asked about. Stored by the
    /// start that follows.
    pub fn consent(&self, window: &str, key: &str) -> io::Result<()> {
        let mut windows = lock(&self.windows);
        let given = windows.get_mut(window).and_then(|state| {
            let asked = state.consent.take_if(|asked| asked == key)?;
            state.agreed = Some(asked);
            Some(())
        });
        given.ok_or_else(|| io::ErrorKind::PermissionDenied.into())
    }

    /// Every provider and network server is asked about again, also where a window agreed and its
    /// start has not come yet.
    pub fn reset_consents(&self) -> io::Result<()> {
        for state in lock(&self.windows).values_mut() {
            state.consent = None;
            state.agreed = None;
        }
        self.prefs.reset_consents()
    }

    fn start_failure(&self, error: ChatError) -> StartView {
        match error {
            ChatError::UnknownModel => StartView::ModelGone,
            ChatError::TargetChanged => StartView::ModelChanged,
            ChatError::TooLong => StartView::TooLong,
            ChatError::Busy { retry_ms } => StartView::Busy { retry_ms },
            ChatError::NotDelivered => StartView::NotDelivered,
            error => StartView::Unavailable {
                reason: self.unavailable(error),
            },
        }
    }

    /// Starts a run for the window `window`. The model list is read anew right before: its id
    /// stays when the server behind it moves to another computer, and place and network decide
    /// what may go out.
    pub fn start(&self, window: &str, mark: u64, source: &Source, ask: &Ask) -> StartView {
        self.start_with(window, self.ticket(window), mark, source, ask)
    }

    /// Which window `window` is now; taken when a request comes in, before any waiting.
    pub fn ticket(&self, window: &str) -> u64 {
        lock(&self.windows)
            .get(window)
            .map_or(0, |state| state.epoch)
    }

    /// [`Self::start`] for the window as it was when it asked.
    pub fn start_with(
        &self,
        window: &str,
        ticket: u64,
        mark: u64,
        source: &Source,
        ask: &Ask,
    ) -> StartView {
        let Ok(agreed) = self.begin(window, ticket, mark) else {
            return StartView::Cancelled;
        };
        let base = editor_text(&source.saved);
        if *base != *editor_text(&ask.text) {
            return StartView::Changed;
        }
        let question = ask.question.trim();
        let draft = ask.draft.as_deref().map(editor_text);
        let read = draft.as_ref().unwrap_or(&base);
        if base.len() > MAX_NOTE_BYTES
            || read.len() > MAX_NOTE_BYTES
            || question.chars().count() > MAX_QUESTION_CHARS
        {
            return StartView::TooLong;
        }
        if question.is_empty() {
            return StartView::Unavailable {
                reason: Unavailable::Refused,
            };
        }
        // A draft is changed as a whole.
        let selection = ask
            .selection
            .filter(|_| draft.is_none())
            .and_then(|(from, to)| {
                let (from, to) = (byte_at(&base, from)?, byte_at(&base, to)?);
                (from < to).then_some((from, to))
            });
        let admitted = match self.admit(
            window,
            ticket,
            mark,
            agreed,
            &ask.model,
            &ask.target,
            source.shared,
        ) {
            Ok(admitted) => admitted,
            Err(view) => return view,
        };
        // Without randomness for the marks around the note, nothing is sent.
        let Ok(messages) = prompt::build(read, selection, question, &ask.history) else {
            return StartView::Unavailable {
                reason: Unavailable::Refused,
            };
        };
        let part = Zeroizing::new(match selection {
            Some((from, to)) => base[from..to].to_owned(),
            None => read.to_string(),
        });
        let run = Run {
            mark,
            run: String::new(),
            cursor: None,
            answer: Zeroizing::default(),
            read: read.clone(),
            base,
            selection,
            part,
            failures: 0,
            ask: None,
        };
        self.launch(window, ticket, admitted, ask.effort, &messages, run)
    }

    /// Takes over the window for a start with `mark`: a run before it ends. Answers the consent
    /// the person gave for this start; `Err`: the start is over already.
    fn begin(&self, window: &str, ticket: u64, mark: u64) -> Result<Option<String>, ()> {
        let (before, agreed) = {
            let mut windows = lock(&self.windows);
            let state = windows.entry(window.to_owned()).or_default();
            if ticket != state.epoch || mark < state.latest || mark <= state.dead {
                return Err(());
            }
            state.latest = mark;
            state.consent = None;
            (state.run.take(), state.agreed.take())
        };
        if let Some(before) = before {
            self.end(Ended(before.run));
        }
        Ok(agreed)
    }

    /// Whether the start with `mark` may still send.
    fn wanted(&self, window: &str, ticket: u64, mark: u64) -> bool {
        lock(&self.windows)
            .get(window)
            .is_some_and(|state| state.wanted(ticket, mark))
    }

    /// The model list, read now.
    fn listed(&self, client: &HangarClient) -> Result<ChatModels, StartView> {
        match client.chat_models() {
            Ok(list) => Ok(list),
            // Nothing of the question went out: only `chat/start` can be unconfirmed.
            Err(error @ ChatError::NotDelivered) => Err(StartView::Unavailable {
                reason: self.unavailable(error),
            }),
            Err(error) => Err(self.start_failure(error)),
        }
    }

    /// Whether a text may go to the model `id` at `target`, by the list read now: there, going
    /// where the window showed, and agreed to if it leaves this computer.
    #[allow(clippy::too_many_arguments)]
    fn admit(
        &self,
        window: &str,
        ticket: u64,
        mark: u64,
        agreed: Option<String>,
        id: &str,
        target: &str,
        shared: bool,
    ) -> Result<Admitted, StartView> {
        let client = self.client().map_err(|error| self.start_failure(error))?;
        let mut list = self.listed(&client)?;
        let model = found(&mut list, id, target)?;
        if shared && !model.stays_here() {
            return Err(StartView::LocalOnly);
        }
        let key = model.consent_key();
        let new_consent = key.clone().filter(|key| agreed.as_ref() == Some(key));
        if let Some(key) = key {
            if new_consent.is_none() && !self.prefs.read().consents.contains(&key) {
                let mut windows = lock(&self.windows);
                let Some(state) = windows
                    .get_mut(window)
                    .filter(|state| state.wanted(ticket, mark))
                else {
                    return Err(StartView::Cancelled);
                };
                state.consent = Some(key.clone());
                return Err(StartView::Consent {
                    key,
                    source: model.source.clone(),
                    network: model.network,
                });
            }
        }
        Ok(Admitted {
            client,
            model,
            new_consent,
        })
    }

    /// Sends `messages` and enters the run for the window.
    fn launch(
        &self,
        window: &str,
        ticket: u64,
        admitted: Admitted,
        chosen: Option<Effort>,
        messages: &[Message],
        mut run: Run,
    ) -> StartView {
        let Admitted {
            client,
            model,
            new_consent,
        } = admitted;
        let mark = run.mark;
        let effort = chosen.filter(|level| model.efforts.contains(level));
        // Stopped while the list was read: the note does not leave.
        if !self.wanted(window, ticket, mark) {
            return StartView::Cancelled;
        }
        run.run = match client.chat_start(&model.id, &model.target, effort, messages) {
            Ok(run) => run,
            Err(error) => return self.start_failure(error),
        };
        let level = match (effort, chosen) {
            (Some(sent), _) => Level::Set(sent),
            // A model without levels, or with others now, says nothing about what is wanted.
            (None, None) if !model.efforts.is_empty() => Level::Forget,
            (None, _) => Level::Keep,
        };
        if let Err(error) = self.prefs.choose(&model.id, &model.target, level) {
            eprintln!("hangar-note: chat model choice not saved: {error}");
        }
        let mut windows = lock(&self.windows);
        let Some(state) = windows
            .get_mut(window)
            .filter(|state| state.wanted(ticket, mark))
        else {
            drop(windows);
            self.end(Ended(run.run));
            return StartView::Cancelled;
        };
        state.run = Some(run);
        drop(windows);
        if let Some(Err(error)) = new_consent.map(|key| self.prefs.consent(&key)) {
            eprintln!("hangar-note: chat consent not saved: {error}");
        }
        StartView::Started
    }

    /// The next of the window's run. Waits in Hangar's long poll and reads the answer without
    /// holding the lock.
    pub fn next(&self, window: &str, mark: u64) -> NextView {
        let Some((run, cursor)) = lock(&self.windows)
            .get(window)
            .and_then(|state| state.run.as_ref())
            .filter(|run| run.mark == mark)
            .map(|run| (run.run.clone(), run.cursor.clone()))
        else {
            return NextView::Gone;
        };
        let piece = self
            .client()
            .and_then(|client| client.chat_next(&run, cursor.as_deref(), MAX_WAIT_MS));
        let taken = {
            let mut windows = lock(&self.windows);
            // Cancelled or replaced while the poll waited.
            let Some(slot) = windows.get_mut(window).map(|state| &mut state.run) else {
                return NextView::Gone;
            };
            let Some(state) = slot
                .as_mut()
                .filter(|state| state.run == run && state.cursor == cursor)
            else {
                return NextView::Gone;
            };
            let end = match piece {
                Ok(piece) => {
                    state.failures = 0;
                    if state.answer.len() + piece.text.len() > 2 * MAX_NOTE_BYTES {
                        *slot = None;
                        return NextView::Lost;
                    }
                    state.answer.push_str(&piece.text);
                    state.cursor = Some(piece.cursor);
                    piece.end
                }
                // The same cursor reads the same text again, so nothing is lost by trying again.
                Err(ChatError::Busy { .. } | ChatError::NotDelivered)
                    if state.failures < MAX_FAILURES =>
                {
                    state.failures += 1;
                    None
                }
                Err(_) => {
                    *slot = None;
                    return NextView::Lost;
                }
            };
            Taken {
                cursor: state.cursor.clone(),
                answer: state.answer.clone(),
                base: state.base.clone(),
                selection: state.selection,
                read: state.read.clone(),
                part: state.part.clone(),
                plain: state.ask.is_some(),
                end,
            }
        };
        let view = taken.view();
        let mut windows = lock(&self.windows);
        let Some(slot) = windows.get_mut(window).map(|state| &mut state.run) else {
            return NextView::Gone;
        };
        if !slot
            .as_ref()
            .is_some_and(|state| state.run == run && state.cursor == taken.cursor)
        {
            return NextView::Gone;
        }
        if taken.end.is_some() {
            let ended = slot.take().and_then(|run| run.ask);
            if let (Some(asked), Some(state)) = (ended, windows.get_mut(window)) {
                state.ask.remember(asked, &view);
            }
        }
        view
    }

    /// The window stopped everything up to `mark`. Talks to Hangar: not on the main thread.
    pub fn cancel(&self, window: &str, mark: u64) {
        let ended = {
            let mut windows = lock(&self.windows);
            let state = windows.entry(window.to_owned()).or_default();
            state.dead = state.dead.max(mark);
            state.consent = None;
            state.agreed = None;
            state.run.take_if(|run| run.mark <= mark)
        };
        if let Some(run) = ended {
            self.end(Ended(run.run));
        }
    }

    /// The window is gone: whatever it asked for is over, also what has not arrived yet. Returns
    /// at once; [`Self::end`] then tells Hangar.
    pub fn close(&self, window: &str) -> Option<Ended> {
        let mut windows = lock(&self.windows);
        let state = windows.entry(window.to_owned()).or_default();
        // A window opened later under this name counts anew, whatever the clock says.
        state.epoch += 1;
        state.latest = 0;
        state.dead = 0;
        state.consent = None;
        state.agreed = None;
        state.ask = ask::State::default();
        state.run.take().map(|run| Ended(run.run))
    }

    /// Ends a run at Hangar. A Hangar that is gone ends its runs with itself; one that misses
    /// this ends an unpolled run after 30 s.
    pub fn end(&self, ended: Ended) {
        let _ = self
            .client()
            .and_then(|client| client.chat_cancel(&ended.0));
    }

    /// Whether the window has a run.
    pub fn running(&self, window: &str) -> bool {
        lock(&self.windows)
            .get(window)
            .is_some_and(|state| state.run.is_some())
    }
}

/// What one poll read of a run, taken out so the answer is read without the lock.
struct Taken {
    cursor: Option<String>,
    answer: Zeroizing<String>,
    base: Zeroizing<String>,
    selection: Option<(usize, usize)>,
    read: Zeroizing<String>,
    part: Zeroizing<String>,
    /// Text only: nothing is read as a proposal.
    plain: bool,
    end: Option<RunEnd>,
}

impl Taken {
    fn view(&self) -> NextView {
        let answer = if self.plain {
            answer::plain(&self.answer, self.end.is_some())
        } else {
            answer::read(&self.answer, self.end.is_some(), &self.read, &self.part)
        };
        let block = answer.block.as_ref();
        let Some(end) = self.end else {
            let text = block.and_then(|block| {
                proposed(&self.base, self.selection, block.kind, &block.text, false)
            });
            return NextView::Writing {
                reply: answer.reply,
                text,
                thinking: answer.thinking,
            };
        };
        let (end, code) = match end {
            RunEnd::Finished => (EndView::Finished, None),
            RunEnd::Length => (EndView::Length, None),
            RunEnd::Cancelled => (EndView::Cancelled, None),
            RunEnd::Failed(code) => (EndView::Failed, Some(code)),
        };
        // Never half a text: only a finished answer with its closing tag proposes anything.
        let text = block
            .filter(|block| block.closed && end == EndView::Finished)
            .and_then(|block| proposed(&self.base, self.selection, block.kind, &block.text, true));
        let too_big = text
            .as_ref()
            .is_some_and(|text| text.len() > MAX_NOTE_BYTES);
        let text = text.filter(|_| !too_big);
        let unchanged = text.as_deref() == Some(self.base.as_str());
        let text = text.filter(|_| !unchanged);
        let nothing = match block {
            _ if !matches!(end, EndView::Finished | EndView::Length) => None,
            _ if too_big => Some(Nothing::TooBig),
            Some(block) if block.closed && block.text.trim().is_empty() => Some(Nothing::EmptyNote),
            None if answer.reply.is_empty() => {
                if answer.thinking || !self.answer.trim().is_empty() {
                    Some(Nothing::ThinkingOnly)
                } else {
                    Some(Nothing::Empty)
                }
            }
            _ => None,
        };
        let mut reply = answer.reply;
        let mut incomplete = false;
        if let Some(begun) = block {
            if text.is_none() && !unchanged && nothing.is_none() && end == EndView::Finished {
                // Unclear what it replaces: shown in the chat, the note stays.
                incomplete = !begun.closed;
                if !reply.is_empty() {
                    reply.push_str("\n\n");
                }
                reply.push_str(&begun.text);
            }
        }
        let lost = text
            .as_deref()
            .map_or_else(Lost::default, |text| check::lost(&self.base, text));
        NextView::Done {
            end,
            code,
            reply,
            text,
            incomplete,
            unchanged,
            nothing,
            lost,
        }
    }
}
