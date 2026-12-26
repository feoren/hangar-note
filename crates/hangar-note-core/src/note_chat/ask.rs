//! Questions over all notes (ADR 0070) on the way of the chat: the same models, consent, runs and
//! stop. A question goes in two steps. `ask_prepare` chooses the passages (`note_ask`), builds the
//! messages and keeps them; the window shows exactly those. `ask_start` sends what is kept, and
//! only while every note in it is still as it was. The window hands in no text but the question.
//!
//! The kept question and the earlier turns live in memory only, for one window, and go with it.

use serde::{Deserialize, Serialize};

use super::prompt::{self, Material, Turn, MAX_QUESTION_CHARS};
use super::{found, NextView, NoteChat, Run, StartView, Unavailable};
use crate::fsio::lock;
use crate::note_ask::{Gathered, Request, Source};
use crate::to_hangar::chat::{ChatModel, Effort, Message, Role};

/// Earlier questions kept for a follow-up.
const MAX_ASK_TURNS: usize = 6;
/// The answer of an earlier turn as it goes along.
const MAX_ANSWER_CHARS: usize = 2_000;

/// What the window asks.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskInput {
    pub question: String,
    pub model: String,
    /// The destination the window showed for it.
    pub target: String,
    #[serde(default)]
    pub include_archive: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Sent {
    pub role: Role,
    pub content: String,
}

/// What `ask_start` would send, to be shown first.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    /// Names this preview; `ask_start` sends only the latest.
    pub token: u64,
    pub sources: Vec<Source>,
    /// The numbers of the sources left out.
    pub excluded: Vec<usize>,
    /// The full text, message by message.
    pub messages: Vec<Sent>,
    /// Earlier questions that go along.
    pub turns: usize,
    /// Matching notes that did not fit.
    pub more: usize,
    /// Not every note was looked at.
    pub partial: bool,
    /// Where it goes, by the list read now.
    pub provider: String,
    pub cloud: bool,
    pub network: bool,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum PrepareView {
    Ready(Box<Preview>),
    /// No note holds anything of the question: nothing to send.
    Nothing {
        partial: bool,
    },
    ModelGone,
    ModelChanged,
    Cancelled,
    TooLong,
    #[serde(rename_all = "camelCase")]
    Busy {
        retry_ms: Option<u64>,
    },
    Unavailable {
        reason: Unavailable,
    },
}

impl From<StartView> for PrepareView {
    fn from(view: StartView) -> Self {
        match view {
            StartView::ModelGone => Self::ModelGone,
            StartView::ModelChanged => Self::ModelChanged,
            StartView::Cancelled => Self::Cancelled,
            StartView::TooLong => Self::TooLong,
            StartView::Busy { retry_ms } => Self::Busy { retry_ms },
            StartView::Unavailable { reason } => Self::Unavailable { reason },
            _ => Self::Unavailable {
                reason: Unavailable::Refused,
            },
        }
    }
}

/// An answered question, for a follow-up.
#[derive(Debug, Clone)]
struct Past {
    question: String,
    answer: String,
    /// Where it was held: a conversation never goes elsewhere.
    destination: String,
    /// The notes it was answered from, without their passages.
    sources: Vec<Source>,
}

/// A question as shown, waiting to be sent.
struct Prepared {
    token: u64,
    model: String,
    target: String,
    destination: String,
    provider: String,
    cloud: bool,
    network: bool,
    include_archive: bool,
    question: String,
    /// Frames the sources; new for every prepared question.
    mark: String,
    sources: Vec<Source>,
    excluded: Vec<usize>,
    /// Earlier turns that may go along, before what is left out now.
    turns: Vec<Past>,
    more: usize,
    partial: bool,
}

/// The same note, whatever its number.
fn same(a: &Source, b: &Source) -> bool {
    a.folder_key == b.folder_key && a.id == b.id
}

impl Prepared {
    fn included(&self) -> impl Iterator<Item = &Source> {
        self.sources
            .iter()
            .filter(|source| !self.excluded.contains(&source.n))
    }

    /// The earlier turns that go along: none that was answered from a note left out now.
    fn history(&self) -> impl Iterator<Item = &Past> {
        let out: Vec<&Source> = self
            .sources
            .iter()
            .filter(|source| self.excluded.contains(&source.n))
            .collect();
        self.turns
            .iter()
            .filter(move |turn| !turn.sources.iter().any(|a| out.iter().any(|b| same(a, b))))
    }

    fn messages(&self) -> Vec<Message> {
        let material: Vec<Material> = self
            .included()
            .map(|source| Material {
                n: source.n,
                title: &source.title,
                passages: source.passages.iter().map(|p| p.text.as_str()).collect(),
            })
            .collect();
        let history: Vec<Turn> = self
            .history()
            .map(|turn| Turn {
                question: turn.question.clone(),
                answer: turn.answer.clone(),
            })
            .collect();
        prompt::build_ask(&self.mark, &material, &self.question, &history)
    }

    fn preview(&self) -> Preview {
        Preview {
            token: self.token,
            sources: self.sources.clone(),
            excluded: self.excluded.clone(),
            messages: self
                .messages()
                .iter()
                .map(|message| Sent {
                    role: message.role,
                    content: message.content.to_string(),
                })
                .collect(),
            turns: self.history().count(),
            more: self.more,
            partial: self.partial,
            provider: self.provider.clone(),
            cloud: self.cloud,
            network: self.network,
        }
    }
}

/// What one window's questions hold.
#[derive(Default)]
pub(super) struct State {
    last_token: u64,
    prepared: Option<Prepared>,
    turns: Vec<Past>,
}

/// A question on its way, remembered once it is answered.
pub(super) struct Asked {
    question: String,
    destination: String,
    sources: Vec<Source>,
}

/// A citation is short: its end is looked for this far only, so many openings stay cheap.
const CITATION_BYTES: usize = 64;

/// `[1]`, `[2, 3]`: numbers of sources, which mean other notes in the next question.
fn without_citations(answer: &str) -> String {
    let mut out = String::with_capacity(answer.len());
    let mut rest = answer;
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        let near = tail.bytes().take(CITATION_BYTES).position(|b| b == b']');
        let number = near.filter(|end| {
            let inner = &tail[..*end];
            inner.bytes().any(|b| b.is_ascii_digit())
                && inner
                    .bytes()
                    .all(|b| b.is_ascii_digit() || b" ,".contains(&b))
        });
        match number {
            Some(end) => rest = &tail[end + 1..],
            None => {
                out.push('[');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

impl State {
    /// Only a whole answer goes along with a follow-up.
    pub(super) fn remember(&mut self, asked: Asked, view: &NextView) {
        let NextView::Done {
            end: super::EndView::Finished,
            reply,
            ..
        } = view
        else {
            return;
        };
        let answer: String = without_citations(reply)
            .chars()
            .take(MAX_ANSWER_CHARS)
            .collect();
        if answer.trim().is_empty() {
            return;
        }
        self.turns.push(Past {
            question: asked.question,
            answer,
            destination: asked.destination,
            sources: asked.sources,
        });
        let over = self.turns.len().saturating_sub(MAX_ASK_TURNS);
        self.turns.drain(..over);
    }
}

fn destination(model: &ChatModel) -> String {
    model.consent_key().map_or_else(
        || "here".to_owned(),
        |key| format!("{key}\0{}", model.target),
    )
}

impl NoteChat {
    /// Chooses the passages for a question and keeps what would be sent. Sends nothing.
    /// `gather` looks through the notes and stops when told to; `fresh` says whether a note is
    /// still as it was.
    pub fn ask_prepare<E>(
        &self,
        window: &str,
        ticket: u64,
        mark: u64,
        input: &AskInput,
        gather: impl FnOnce(&Request, &dyn Fn() -> bool) -> Result<Gathered, E>,
        fresh: impl Fn(&Source, bool) -> bool,
    ) -> Result<PrepareView, E> {
        if self.begin(window, ticket, mark).is_err() {
            return Ok(PrepareView::Cancelled);
        }
        let question = input.question.trim();
        if question.chars().count() > MAX_QUESTION_CHARS {
            return Ok(PrepareView::TooLong);
        }
        // Whatever was shown before is no longer what would be sent.
        let turns = {
            let mut windows = lock(&self.windows);
            let state = windows.entry(window.to_owned()).or_default();
            state.ask.prepared = None;
            state.ask.turns.clone()
        };
        let client = match self.client() {
            Ok(client) => client,
            Err(error) => return Ok(self.start_failure(error).into()),
        };
        let mut list = match self.listed(&client) {
            Ok(list) => list,
            Err(view) => return Ok(view.into()),
        };
        let model = match found(&mut list, &input.model, &input.target) {
            Ok(model) => model,
            Err(view) => return Ok(view.into()),
        };
        let destination = destination(&model);
        let turns: Vec<Past> = turns
            .into_iter()
            .filter(|turn| {
                turn.destination == destination
                    && turn
                        .sources
                        .iter()
                        .all(|source| fresh(source, input.include_archive))
            })
            .collect();
        let request = Request {
            question: question.to_owned(),
            earlier: turns
                .last()
                .map_or_else(String::new, |t| t.question.clone()),
            include_archive: input.include_archive,
            compact: !model.length_checked,
        };
        let wanted = || self.wanted(window, ticket, mark);
        let gathered = gather(&request, &|| !wanted())?;
        if !wanted() {
            return Ok(PrepareView::Cancelled);
        }
        if gathered.sources.is_empty() {
            return Ok(PrepareView::Nothing {
                partial: gathered.partial,
            });
        }
        let Ok(random) = prompt::new_mark() else {
            return Ok(PrepareView::Unavailable {
                reason: Unavailable::Refused,
            });
        };
        let mut windows = lock(&self.windows);
        let Some(state) = windows
            .get_mut(window)
            .filter(|state| state.wanted(ticket, mark))
        else {
            return Ok(PrepareView::Cancelled);
        };
        state.ask.last_token += 1;
        let prepared = Prepared {
            token: state.ask.last_token,
            model: model.id,
            target: model.target,
            destination,
            provider: model.source,
            cloud: model.place == crate::to_hangar::chat::Place::Cloud,
            network: model.network,
            include_archive: input.include_archive,
            question: question.to_owned(),
            mark: random,
            sources: gathered.sources,
            excluded: Vec::new(),
            turns,
            more: gathered.more,
            partial: gathered.partial,
        };
        let preview = prepared.preview();
        state.ask.prepared = Some(prepared);
        Ok(PrepareView::Ready(Box::new(preview)))
    }

    /// Leaves out the sources with the numbers `excluded` and answers the preview anew, under a
    /// new token. `None`: the preview `token` is gone.
    pub fn ask_exclude(&self, window: &str, token: u64, excluded: &[usize]) -> Option<Preview> {
        let mut windows = lock(&self.windows);
        let ask = &mut windows.get_mut(window)?.ask;
        let prepared = ask.prepared.as_mut().filter(|p| p.token == token)?;
        ask.last_token += 1;
        prepared.token = ask.last_token;
        prepared.excluded = prepared
            .sources
            .iter()
            .map(|source| source.n)
            .filter(|n| excluded.contains(n))
            .collect();
        Some(prepared.preview())
    }

    /// Sends the question as the preview `token` showed it. [`StartView::Changed`]: a note in it
    /// is no longer as shown, or the preview is gone; nothing was sent, prepare anew.
    pub fn ask_start(
        &self,
        window: &str,
        ticket: u64,
        mark: u64,
        token: u64,
        effort: Option<Effort>,
        fresh: impl Fn(&Source, bool) -> bool,
    ) -> StartView {
        let Ok(agreed) = self.begin(window, ticket, mark) else {
            return StartView::Cancelled;
        };
        let shown = |prepared: &Prepared| (prepared.model.clone(), prepared.target.clone());
        let Some((model, target)) = lock(&self.windows)
            .get(window)
            .and_then(|state| state.ask.prepared.as_ref())
            .filter(|prepared| prepared.token == token)
            .map(shown)
        else {
            return StartView::Changed;
        };
        let admitted = match self.admit(window, ticket, mark, agreed, &model, &target, false) {
            Ok(admitted) => admitted,
            Err(view) => return view,
        };
        // Checked last, right before the text leaves.
        let (messages, asked, include_archive, notes) = {
            let windows = lock(&self.windows);
            let Some(prepared) = windows
                .get(window)
                .and_then(|state| state.ask.prepared.as_ref())
                .filter(|prepared| prepared.token == token)
            else {
                return StartView::Changed;
            };
            if prepared.included().next().is_none() {
                return StartView::Unavailable {
                    reason: Unavailable::Refused,
                };
            }
            // A server moved between the two lists goes elsewhere than the preview named.
            if destination(&admitted.model) != prepared.destination {
                return StartView::ModelChanged;
            }
            let bare = |source: &Source| Source {
                passages: Vec::new(),
                ..source.clone()
            };
            // The notes of the turns sent along are in this answer too.
            let mut notes: Vec<Source> = Vec::new();
            for source in prepared
                .included()
                .chain(prepared.history().flat_map(|turn| &turn.sources))
            {
                if !notes.iter().any(|each| same(each, source)) {
                    notes.push(bare(source));
                }
            }
            let asked = Asked {
                question: prepared.question.clone(),
                destination: prepared.destination.clone(),
                sources: notes.clone(),
            };
            (prepared.messages(), asked, prepared.include_archive, notes)
        };
        if !notes.iter().all(|source| fresh(source, include_archive)) {
            return StartView::Changed;
        }
        let run = Run {
            mark,
            run: String::new(),
            cursor: None,
            answer: Default::default(),
            base: Default::default(),
            selection: None,
            read: Default::default(),
            part: Default::default(),
            failures: 0,
            ask: Some(asked),
        };
        let view = self.launch(window, ticket, admitted, effort, &messages, run);
        // A preview is sent once.
        if view == StartView::Started {
            if let Some(state) = lock(&self.windows).get_mut(window) {
                if state
                    .ask
                    .prepared
                    .as_ref()
                    .is_some_and(|p| p.token == token)
                {
                    state.ask.prepared = None;
                }
            }
        }
        view
    }

    /// Forgets the kept question and the earlier turns of the window.
    pub fn ask_reset(&self, window: &str) {
        if let Some(state) = lock(&self.windows).get_mut(window) {
            // An answer still on its way is not remembered either.
            if let Some(run) = &mut state.run {
                run.ask = None;
            }
            state.ask = State {
                last_token: state.ask.last_token,
                ..State::default()
            };
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn numbers_of_sources_do_not_go_along() {
        assert_eq!(
            super::without_citations("Am Freitag [1][2, 3]. [x] bleibt [ ] auch"),
            "Am Freitag . [x] bleibt [ ] auch"
        );
    }

    #[test]
    fn many_openings_are_read_in_linear_time() {
        // Growth, not a time limit: a loaded machine slows both runs alike.
        let fastest = |length: usize| {
            let answer = "[".repeat(length);
            (0..3)
                .map(|_| {
                    let started = std::time::Instant::now();
                    assert_eq!(super::without_citations(&answer).len(), length);
                    started.elapsed()
                })
                .min()
                .unwrap_or_default()
        };
        let small = fastest(100_000).max(std::time::Duration::from_millis(1));
        let large = fastest(800_000);
        // Eight times the text: about eight times the time, quadratic work sixty-four times.
        assert!(large < small * 24, "{small:?} {large:?}");
    }
}
