//! Sticky notes that show only while their project is active in Hangar (ADR 0028).
//!
//! - **Belonging.** Hangar names the folder of its active session (`sessions`, the entry with
//!   `active: true`; `to_hangar::link::active_folder`). That folder belongs to a note's project
//!   when it lies in the project's folder, or when both lie in checkouts of one repository at the
//!   same place below each checkout ([`belongs`]): a worktree of the project counts, by the key
//!   git's own files confirm (`branch::checkout`, the rules of ADR 0027). Paths are compared in
//!   `notes::normalize_path`'s form: one separator, `\\?\C:\` as `C:\`, no trailing separator,
//!   and on Windows without regard to case. A path with `..` never belongs to anything.
//! - **Untrusted folder.** Hangar's folder is another process's word: it must pass the checks of
//!   a project folder (absolute, at most the length of one, no control character, on a local drive
//!   that is no mapped share) before anything reads the disk for it ([`place_of`]); then only the
//!   git files of ADR 0027 are read, never `HEAD`, and each folder at most once a minute
//!   ([`Places`]).
//! - **Fail-open.** Without an answer from Hangar, with Hangar gone, without an active session or
//!   with a folder refused, the context is [`Active::Unknown`] and every sticky note shows. A
//!   project whose folder is refused is never hidden either: it is not tracked.
//! - **Settled.** A change of the context is applied once it held for [`SETTLE`]: a quick switch
//!   to another project and back hides nothing ([`ProjectGate::propose`], [`ProjectGate::settle`]).
//! - **Held by the person.** A note the person put on the desktop, switched on or brought to the
//!   front stays shown until Hangar's context changes after that ([`ProjectGate::summon`]); one
//!   held while the context was unknown takes the first context that comes as its own.
//! - **Never under the person's fingers.** A note with the keyboard focus is not hidden: its
//!   hiding waits ([`Presence::HidingDeferred`]) until the focus stayed elsewhere for [`SETTLE`]
//!   ([`ProjectGate::blurred`], [`ProjectGate::left`]), so the next keys never land in another
//!   window. The gate learns every sticky window's focus from its window events, tracked or not,
//!   so a note that begins to follow its project knows its focus without asking the window.
//! - **Steps that raced.** Each step carries the generation of its entry; the app takes it only
//!   while that still holds ([`ProjectGate::current`]).

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::branch;
use crate::fsio::lock;
use crate::notes::normalize_path;
use crate::service::NoteKey;

/// How long a new context must hold before the sticky notes follow it.
pub const SETTLE: Duration = Duration::from_millis(300);
/// How long a folder's place is kept before its git files are read again.
pub const PLACE_FOR: Duration = Duration::from_secs(60);
/// The most folders whose place is kept; more empties the memory.
const MAX_PLACES: usize = 64;

/// A folder in comparison form, with where it lies in its repository, if in one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    folder: String,
    inside: Option<Inside>,
}

/// Where a folder lies in a repository: the repository's key and the parts of its path below the
/// checkout, in comparison form.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Inside {
    repository: String,
    below: Vec<String>,
}

fn separator() -> char {
    if cfg!(windows) {
        '\\'
    } else {
        '/'
    }
}

/// Whether `folder` may be compared at all: a project folder's checks (`settings::valid_project`),
/// a local drive that is no mapped share, and no `..` that would make a prefix lie.
fn acceptable(folder: &Path) -> bool {
    crate::settings::valid_project(folder)
        && crate::access::on_local_disk(folder)
        && !crate::access::on_network_drive(folder)
        && !folder
            .components()
            .any(|part| matches!(part, Component::ParentDir))
}

/// The parts of `folder` below `top`, both in comparison form; `None` when `folder` is not `top`
/// or below it.
fn parts_below(folder: &str, top: &str) -> Option<Vec<String>> {
    if folder == top {
        return Some(Vec::new());
    }
    let rest = folder.strip_prefix(top)?;
    let rest = if top.ends_with(separator()) {
        rest
    } else {
        rest.strip_prefix(separator())?
    };
    Some(rest.split(separator()).map(str::to_owned).collect())
}

/// Whether `inner` is `outer` or lies below it, both in comparison form.
fn within(inner: &str, outer: &str) -> bool {
    parts_below(inner, outer).is_some()
}

/// The place of `folder`, or `None` when it fails the checks of a project folder. Reads the git
/// files of ADR 0027 on the way up from it (never `HEAD`).
pub fn place_of(folder: &Path) -> Option<Place> {
    place_within(folder, None)
}

/// [`place_of`] whose walk up stops after `ceiling` (the tests' repositories lie in this
/// checkout).
pub(crate) fn place_within(folder: &Path, ceiling: Option<&Path>) -> Option<Place> {
    if !acceptable(folder) {
        return None;
    }
    let normal = normalize_path(folder);
    let inside = branch::checkout_within(folder, ceiling).and_then(|checkout| {
        let below = parts_below(&normal, &normalize_path(&checkout.top))?;
        Some(Inside {
            repository: checkout.repository,
            below,
        })
    });
    Some(Place {
        folder: normal,
        inside,
    })
}

/// Whether the active folder `active` belongs to the project at `project`: it lies in the
/// project's folder, or in a checkout of the same repository at the project's place or below it.
pub fn belongs(project: &Place, active: &Place) -> bool {
    if within(&active.folder, &project.folder) {
        return true;
    }
    match (&project.inside, &active.inside) {
        (Some(project), Some(active)) => {
            project.repository == active.repository && active.below.starts_with(&project.below)
        }
        _ => false,
    }
}

/// What Hangar says the person works in.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Active {
    /// No answer yet, Hangar gone or unreachable, no active session, or its folder refused: every
    /// sticky note shows.
    #[default]
    Unknown,
    /// The folder of the active session.
    In(Place),
}

/// Whether a tracked sticky note shows now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Shown,
    /// Still shown although the context hides it: it has the keyboard focus, and hiding it would
    /// send the next keys to another window. It hides once the focus is elsewhere
    /// ([`ProjectGate::left`]).
    HidingDeferred,
    /// Hidden, not closed: its window keeps its place and size and comes back with its project.
    HiddenByProject,
}

impl Presence {
    fn on_screen(self) -> bool {
        self != Self::HiddenByProject
    }
}

/// Whether a sticky window has the keyboard focus, as its window events last said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Focus {
    #[default]
    Elsewhere,
    Here,
    /// Lost a moment ago, with the token of that loss: it counts as here until
    /// [`ProjectGate::left`] confirms it with the same token after [`SETTLE`], so a moment's loss
    /// hides nothing.
    Leaving(u64),
}

impl Focus {
    fn holds(self) -> bool {
        self != Self::Elsewhere
    }
}

/// A loss of the keyboard focus of a window that follows its project ([`ProjectGate::blurred`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loss {
    pub token: u64,
    /// No wait runs for the window yet: the app starts one.
    pub start: bool,
}

/// Where a wait for a loss of the focus stands ([`ProjectGate::loss`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LossState {
    /// Its loss is still the latest: decide it now ([`ProjectGate::left`] or
    /// [`ProjectGate::still_here`]).
    Due,
    /// A later loss came: wait for that one, a full [`SETTLE`].
    Newer(u64),
    /// The focus came back or was decided: the wait ends.
    Over,
}

/// What the app does with a window. `generation` names the entry's state the step was made for:
/// the app takes it only while that state still holds ([`ProjectGate::current`]), so a step that
/// raced with a newer change (the person brought the note forward, it closed) is dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Hide the window of this label (its WebView rests).
    Hide { label: String, generation: u64 },
    /// Show it again, without taking the focus.
    Show { label: String, generation: u64 },
}

impl Step {
    pub fn label(&self) -> &str {
        match self {
            Self::Hide { label, .. } | Self::Show { label, .. } => label,
        }
    }

    fn generation(&self) -> u64 {
        match self {
            Self::Hide { generation, .. } | Self::Show { generation, .. } => *generation,
        }
    }
}

/// A sticky note hidden by its project, as the notes area names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HiddenNote {
    pub folder_key: String,
    pub id: String,
}

/// What a context says about one note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Show,
    Hide,
    /// The context says nothing: the note stays as it is, and a hold stays too.
    Keep,
}

/// What ties a note to a context: its project (ADR 0028) or a program (ADR 0052). The default
/// context is the unknown one, in which every note shows.
pub trait Rule: Clone + std::fmt::Debug {
    type Context: Clone + std::fmt::Debug + Default + PartialEq;
    fn verdict(&self, context: &Self::Context) -> Verdict;
    /// Whether this context leaves what the person brought to the front where it is.
    fn keeps_holds(_context: &Self::Context) -> bool {
        false
    }
}

impl Rule for Place {
    type Context = Active;

    fn verdict(&self, context: &Active) -> Verdict {
        match context {
            Active::In(place) if !belongs(self, place) => Verdict::Hide,
            Active::Unknown | Active::In(_) => Verdict::Show,
        }
    }
}

#[derive(Debug)]
struct Entry<R: Rule> {
    note: NoteKey,
    rule: R,
    presence: Presence,
    /// Held by the person in the context named here: it shows until another one is applied.
    held: Option<R::Context>,
    /// Changes with every change of `presence` and with every hold; see [`Step`].
    generation: u64,
}

impl<R: Rule> Entry<R> {
    /// Where the context `active` puts the note, given the focus of its window; `None` when the
    /// context says nothing about it.
    fn wanted(&self, active: &R::Context, focus: Focus) -> Option<Presence> {
        let hides = match self.rule.verdict(active) {
            Verdict::Show => false,
            Verdict::Hide => true,
            Verdict::Keep => return None,
        };
        Some(match (hides, focus.holds()) {
            (false, _) => Presence::Shown,
            (true, true) => Presence::HidingDeferred,
            (true, false) => Presence::HiddenByProject,
        })
    }
}

#[derive(Debug)]
struct GateState<R: Rule> {
    /// By window label.
    entries: BTreeMap<String, Entry<R>>,
    /// The context the windows follow.
    applied: R::Context,
    /// A new context waiting for its [`SETTLE`], with its token.
    pending: Option<(u64, R::Context)>,
    next: u64,
    /// The last generation handed out, across entries, so a label tracked anew never reuses one.
    generations: u64,
    /// The focus of every open sticky window by label, tracked or not; a window without an entry
    /// never had it.
    focus: HashMap<String, Focus>,
    /// The last token of a focus loss.
    losses: u64,
}

impl<R: Rule> Default for GateState<R> {
    fn default() -> Self {
        Self {
            entries: BTreeMap::new(),
            applied: R::Context::default(),
            pending: None,
            next: 0,
            generations: 0,
            focus: HashMap::new(),
            losses: 0,
        }
    }
}

impl<R: Rule> GateState<R> {
    fn focus_of(&self, label: &str) -> Focus {
        self.focus.get(label).copied().unwrap_or_default()
    }

    fn next_generation(&mut self) -> u64 {
        self.generations = self.generations.wrapping_add(1);
        self.generations
    }

    /// Moves the entry of `label` to `presence` and names the step for the window, if it must
    /// appear or vanish.
    fn move_to(&mut self, label: &str, presence: Presence) -> Option<Step> {
        let generation = self.next_generation();
        let entry = self.entries.get_mut(label)?;
        let was = entry.presence;
        entry.presence = presence;
        entry.generation = generation;
        match (was.on_screen(), presence.on_screen()) {
            (true, false) => Some(Step::Hide {
                label: label.to_owned(),
                generation,
            }),
            (false, true) => Some(Step::Show {
                label: label.to_owned(),
                generation,
            }),
            _ => None,
        }
    }
}

/// The sticky notes that show only in one context, and the context they follow. One per app and
/// kind of rule: [`ProjectGate`] here, the program's in `program.rs` (ADR 0052).
#[derive(Debug)]
pub struct Gate<R: Rule> {
    state: Mutex<GateState<R>>,
}

impl<R: Rule> Default for Gate<R> {
    fn default() -> Self {
        Self {
            state: Mutex::new(GateState::default()),
        }
    }
}

/// The notes that show only with their project.
pub type ProjectGate = Gate<Place>;

impl<R: Rule> Gate<R> {
    /// The sticky window `label` shows `note` of the project at `project`, and only with it from
    /// now on. `held`: the person just put it on the desktop or switched the option on, so it
    /// shows until the context changes; otherwise (the start of the app) it follows the context
    /// at once. The step to take, if any.
    pub fn track(&self, label: &str, note: NoteKey, rule: R, held: bool) -> Option<Step> {
        let mut state = lock(&self.state);
        let applied = state.applied.clone();
        let presence = state
            .entries
            .get(label)
            .map_or(Presence::Shown, |old| old.presence);
        let focus = state.focus_of(label);
        let generation = state.next_generation();
        let mut entry = Entry {
            note,
            rule,
            presence,
            held: None,
            generation,
        };
        let wanted = if held {
            entry.held = Some(applied);
            Presence::Shown
        } else {
            entry.wanted(&applied, focus).unwrap_or(presence)
        };
        state.entries.insert(label.to_owned(), entry);
        state.move_to(label, wanted)
    }

    /// The window `label` no longer follows its project (it closed, or the option went off);
    /// whether it was hidden. Without any tracked window the context is forgotten: no poll keeps
    /// it current any more.
    pub fn untrack(&self, label: &str) -> bool {
        let mut state = lock(&self.state);
        let was = state
            .entries
            .remove(label)
            .is_some_and(|entry| !entry.presence.on_screen());
        if state.entries.is_empty() {
            state.applied = R::Context::default();
            state.pending = None;
        }
        was
    }

    /// Whether any sticky note follows its project: only then is Hangar asked.
    pub fn wanted(&self) -> bool {
        !lock(&self.state).entries.is_empty()
    }

    /// Hangar's context now, from the poll. A token to [`Self::settle`] after [`SETTLE`] when it
    /// differs from the one applied (or already waiting); `None` when nothing is to change. A
    /// return to the applied context before the wait ran out drops the waiting one, so nothing
    /// flickers.
    pub fn propose(&self, active: R::Context) -> Option<u64> {
        let mut state = lock(&self.state);
        Self::propose_in(&mut state, active)
    }

    /// The context from a single read when the first note began to follow its project: taken only
    /// while nothing is known and nothing waits, so it never overrides a newer word of the poll.
    pub fn propose_if_unknown(&self, active: R::Context) -> Option<u64> {
        let mut state = lock(&self.state);
        if state.applied != R::Context::default() || state.pending.is_some() {
            return None;
        }
        Self::propose_in(&mut state, active)
    }

    /// The context as it is before the first note is tracked (the app's start), so that note
    /// follows it at once. Ignored once a note is tracked.
    pub fn seed(&self, context: R::Context) {
        let mut state = lock(&self.state);
        if state.entries.is_empty() {
            state.applied = context;
        }
    }

    fn propose_in(state: &mut GateState<R>, active: R::Context) -> Option<u64> {
        if state.entries.is_empty() {
            return None;
        }
        if state
            .pending
            .as_ref()
            .is_some_and(|(_, waiting)| *waiting == active)
        {
            return None;
        }
        if state.applied == active {
            state.pending = None;
            return None;
        }
        state.next = state.next.wrapping_add(1);
        let token = state.next;
        state.pending = Some((token, active));
        Some(token)
    }

    /// The wait of `token` ran out: its context applies, if it is still the one waiting. The
    /// steps to take, each window once. A note with the keyboard focus is not hidden yet
    /// ([`Presence::HidingDeferred`]).
    pub fn settle(&self, token: u64) -> Vec<Step> {
        let mut state = lock(&self.state);
        let Some(active) = state
            .pending
            .take_if(|(waiting, _)| *waiting == token)
            .map(|(_, active)| active)
        else {
            return Vec::new();
        };
        state.applied = active.clone();
        let mut moves = Vec::new();
        let GateState { entries, focus, .. } = &mut *state;
        for (label, entry) in entries.iter_mut() {
            // Held while nothing was known: the first context counts as the one it was held in.
            if entry.held.as_ref() == Some(&R::Context::default()) {
                entry.held = Some(active.clone());
                continue;
            }
            if entry.held.is_some() && R::keeps_holds(&active) {
                continue;
            }
            let Some(wanted) = entry.wanted(&active, focus.get(label).copied().unwrap_or_default())
            else {
                continue;
            };
            entry.held = None;
            if wanted != entry.presence {
                moves.push((label.clone(), wanted));
            }
        }
        moves
            .into_iter()
            .filter_map(|(label, wanted)| state.move_to(&label, wanted))
            .collect()
    }

    /// The sticky window `label` got the keyboard focus. Nothing moves: a hidden note is not
    /// shown by it (only a context or the person does that), and one shown stays.
    pub fn focused(&self, label: &str) {
        lock(&self.state)
            .focus
            .insert(label.to_owned(), Focus::Here);
    }

    /// The sticky window `label` lost the keyboard focus. A window that follows its project gets
    /// the token of this loss for [`Self::left`] after [`SETTLE`] and counts as focused until
    /// then; a later loss or a return of the focus makes the token void, so of many quick losses
    /// only the last one acts. A wait is started only when none runs for the window (it was not
    /// `Leaving` already): the running one moves on to the newest token ([`Self::loss`]). Any
    /// other window is elsewhere at once (`None`): nothing of it waits for the focus.
    pub fn blurred(&self, label: &str) -> Option<Loss> {
        let mut state = lock(&self.state);
        if !state.entries.contains_key(label) {
            state.focus.insert(label.to_owned(), Focus::Elsewhere);
            return None;
        }
        let start = !matches!(state.focus_of(label), Focus::Leaving(_));
        state.losses = state.losses.wrapping_add(1);
        let token = state.losses;
        state.focus.insert(label.to_owned(), Focus::Leaving(token));
        Some(Loss { token, start })
    }

    /// Where the wait for the loss `token` of window `label` stands after its [`SETTLE`].
    pub fn loss(&self, label: &str, token: u64) -> LossState {
        match lock(&self.state).focus_of(label) {
            Focus::Leaving(current) if current == token => LossState::Due,
            Focus::Leaving(newer) => LossState::Newer(newer),
            Focus::Here | Focus::Elsewhere => LossState::Over,
        }
    }

    /// The loss `token` turned out to be none: the window still has the focus (its view lost it
    /// to the window itself, as when the header starts a drag). Sets `Here` only while that loss
    /// is still the latest, so it never overrides a newer event. Whether it did.
    pub fn still_here(&self, label: &str, token: u64) -> bool {
        let mut state = lock(&self.state);
        if state.focus_of(label) != Focus::Leaving(token) {
            return false;
        }
        state.focus.insert(label.to_owned(), Focus::Here);
        true
    }

    /// The loss of `token` held for [`SETTLE`]: the focus is elsewhere, and a note whose hiding
    /// waited for it hides, unless the context or the person's hold lets it stay; a context that
    /// says nothing leaves the waiting hiding in force. Checked and
    /// moved in one step under the lock, so no context settled in between is lost. `None` for a
    /// void token.
    pub fn left(&self, label: &str, token: u64) -> Option<Step> {
        let mut state = lock(&self.state);
        if state.focus_of(label) != Focus::Leaving(token) {
            return None;
        }
        state.focus.insert(label.to_owned(), Focus::Elsewhere);
        let applied = state.applied.clone();
        let entry = state.entries.get(label)?;
        let wanted = if entry.held.is_some() {
            Presence::Shown
        } else {
            match entry.wanted(&applied, Focus::Elsewhere) {
                Some(wanted) => wanted,
                None if entry.presence == Presence::HidingDeferred => Presence::HiddenByProject,
                None => return None,
            }
        };
        // Focus never shows a hidden note: only a context or the person does.
        if entry.presence == Presence::HiddenByProject || wanted == entry.presence {
            return None;
        }
        state.move_to(label, wanted)
    }

    /// The sticky window `label` is gone: it follows nothing and its focus is forgotten. Whether
    /// it was hidden.
    pub fn closed(&self, label: &str) -> bool {
        let was = self.untrack(label);
        lock(&self.state).focus.remove(label);
        was
    }

    /// The person brought the window `label` to the front: it shows until the context changes.
    /// Whether it was hidden.
    pub fn summon(&self, label: &str) -> bool {
        let mut state = lock(&self.state);
        let applied = state.applied.clone();
        let generation = state.next_generation();
        let Some(entry) = state.entries.get_mut(label) else {
            return false;
        };
        let was = !entry.presence.on_screen();
        entry.presence = Presence::Shown;
        entry.held = Some(applied);
        entry.generation = generation;
        was
    }

    /// Whether `step` still stands for the state of its window: the entry is tracked, nothing
    /// changed it since, and it wants what the step does.
    pub fn current(&self, step: &Step) -> bool {
        lock(&self.state)
            .entries
            .get(step.label())
            .is_some_and(|entry| {
                entry.generation == step.generation()
                    && match step {
                        Step::Hide { .. } => !entry.presence.on_screen(),
                        Step::Show { .. } => entry.presence.on_screen(),
                    }
            })
    }

    /// The presence of the window `label`, if it follows its project.
    pub fn presence(&self, label: &str) -> Option<Presence> {
        lock(&self.state)
            .entries
            .get(label)
            .map(|entry| entry.presence)
    }

    /// Whether the window `label` is hidden by its project now.
    pub fn is_hidden(&self, label: &str) -> bool {
        self.presence(label) == Some(Presence::HiddenByProject)
    }

    /// The notes hidden by their project now, for the notes area.
    pub fn hidden(&self) -> Vec<HiddenNote> {
        self.hidden_with()
            .into_iter()
            .map(|(note, _)| note)
            .collect()
    }

    /// [`Self::hidden`] with the rule that hides each one.
    pub fn hidden_with(&self) -> Vec<(HiddenNote, R)> {
        lock(&self.state)
            .entries
            .values()
            .filter(|entry| entry.presence == Presence::HiddenByProject)
            .map(|entry| {
                let note = HiddenNote {
                    folder_key: entry.note.scope.clone(),
                    id: entry.note.id.clone(),
                };
                (note, entry.rule.clone())
            })
            .collect()
    }
}

/// The places of Hangar's active folders, each read at most once per [`PLACE_FOR`]: a session that
/// keeps its folder costs no further reads of its git files.
#[derive(Debug, Default)]
pub struct Places {
    known: Mutex<HashMap<String, (Instant, Option<Place>)>>,
}

impl Places {
    /// The context for Hangar's active folder `folder` (`None`: none known).
    pub fn active(&self, folder: Option<&Path>, now: Instant) -> Active {
        self.active_with(folder, now, place_of)
    }

    fn active_with(
        &self,
        folder: Option<&Path>,
        now: Instant,
        read: impl FnOnce(&Path) -> Option<Place>,
    ) -> Active {
        let Some(folder) = folder else {
            return Active::Unknown;
        };
        let key = folder.to_string_lossy().into_owned();
        let mut known = lock(&self.known);
        let fresh = known
            .get(&key)
            .filter(|(at, _)| now.saturating_duration_since(*at) < PLACE_FOR)
            .map(|(_, place)| place.clone());
        let place = match fresh {
            Some(place) => place,
            None => {
                let place = read(folder);
                if known.len() >= MAX_PLACES {
                    known.clear();
                }
                known.insert(key, (now, place.clone()));
                place
            }
        };
        place.map_or(Active::Unknown, Active::In)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::cell::Cell;
    use std::fs;
    use std::path::PathBuf;

    fn root() -> &'static str {
        if cfg!(windows) {
            r"C:\"
        } else {
            "/"
        }
    }

    fn path(text: &str) -> PathBuf {
        PathBuf::from(format!("{}{}", root(), text))
    }

    /// A place by its text alone, outside any repository: no disk read.
    fn plain(text: &str) -> Place {
        Place {
            folder: normalize_path(&path(text)),
            inside: None,
        }
    }

    fn inside(text: &str, repository: &str, below: &[&str]) -> Place {
        Place {
            folder: normalize_path(&path(text)),
            inside: Some(Inside {
                repository: repository.into(),
                below: below.iter().map(|part| (*part).to_owned()).collect(),
            }),
        }
    }

    /// A step without its generation, for comparing.
    fn kind(step: Step) -> (&'static str, String) {
        match step {
            Step::Hide { label, .. } => ("hide", label),
            Step::Show { label, .. } => ("show", label),
        }
    }

    fn plan(steps: Vec<Step>) -> Vec<(&'static str, String)> {
        steps.into_iter().map(kind).collect()
    }

    fn hide(label: &str) -> (&'static str, String) {
        ("hide", label.to_owned())
    }

    fn show(label: &str) -> (&'static str, String) {
        ("show", label.to_owned())
    }

    fn note(id: &str) -> NoteKey {
        NoteKey {
            scope: "0123456789abcdef0123456789abcdef".into(),
            id: id.into(),
        }
    }

    #[test]
    fn a_folder_belongs_to_the_project_it_lies_in() {
        let project = plain("work/atlas");
        assert!(belongs(&project, &plain("work/atlas")));
        assert!(belongs(&project, &plain("work/atlas/src/deep")));
        assert!(!belongs(&project, &plain("work/atlas-api")));
        assert!(!belongs(&project, &plain("work")));
        assert!(!belongs(&project, &plain("other/atlas")));
        // A project at the root of a drive holds every folder of it.
        let top = Place {
            folder: normalize_path(Path::new(root())),
            inside: None,
        };
        assert!(belongs(&top, &plain("work/atlas")));
    }

    #[cfg(windows)]
    #[test]
    fn windows_spellings_of_one_folder_are_the_same_folder() {
        let project = place_within(Path::new(r"C:\Work\Atlas"), None).unwrap();
        for spelling in [
            r"c:\work\atlas",
            r"C:/Work/Atlas/",
            r"\\?\C:\WORK\atlas\src",
            r"C:\Work\.\Atlas",
        ] {
            let active = place_within(Path::new(spelling), None).unwrap();
            assert!(belongs(&project, &active), "{spelling}");
        }
        assert!(place_within(Path::new(r"\\server\share\atlas"), None).is_none());
        assert!(place_within(Path::new(r"\\?\UNC\server\share\atlas"), None).is_none());
        assert!(place_within(Path::new(r"\\.\pipe\atlas"), None).is_none());
        assert!(place_within(Path::new(r"C:atlas"), None).is_none());
    }

    #[test]
    fn folders_that_fail_the_checks_have_no_place() {
        assert!(place_of(Path::new("relative/atlas")).is_none());
        assert!(place_of(&path("work/atlas/../secret")).is_none());
        assert!(place_of(&path("work/at\u{7}las")).is_none());
        assert!(place_of(&path(&"a".repeat(5000))).is_none());
        assert!(place_of(&path("work/atlas")).is_some());
    }

    #[test]
    fn a_worktree_belongs_by_its_repository_and_its_place_below_the_checkout() {
        let project = inside("work/atlas", "k1", &[]);
        assert!(belongs(&project, &inside("trees/atlas-feature", "k1", &[])));
        assert!(belongs(
            &project,
            &inside("trees/atlas-feature/src", "k1", &["src"])
        ));
        assert!(!belongs(&project, &inside("trees/other", "k2", &[])));
        // A project in a subfolder of its repository: only the same subfolder of a worktree.
        let package = inside("work/mono/packages/web", "k3", &["packages", "web"]);
        assert!(belongs(
            &package,
            &inside(
                "trees/mono-x/packages/web/src",
                "k3",
                &["packages", "web", "src"]
            )
        ));
        assert!(!belongs(
            &package,
            &inside("trees/mono-x/packages/api", "k3", &["packages", "api"])
        ));
        assert!(!belongs(&package, &inside("trees/mono-x", "k3", &[])));
        // Without a repository on either side only the folder counts.
        assert!(!belongs(&project, &plain("trees/atlas-feature")));
    }

    /// Real files under `tests/.tmp/`: a main checkout, a worktree git confirms and a crafted
    /// folder that names the repository's git folder.
    #[test]
    fn worktrees_on_disk_belong_and_crafted_folders_do_not() {
        let tmp = TempDir::new("project-sticky-worktrees");
        let main = tmp.path().join("Main");
        let git = main.join(".git");
        fs::create_dir_all(git.join("refs/heads")).unwrap();
        fs::write(git.join("HEAD"), b"ref: refs/heads/main\n").unwrap();
        fs::create_dir_all(main.join("web/src")).unwrap();
        let linked = git.join("worktrees/feature");
        fs::create_dir_all(&linked).unwrap();
        fs::write(linked.join("HEAD"), b"ref: refs/heads/feature\n").unwrap();
        fs::write(linked.join("commondir"), b"../..\n").unwrap();
        fs::write(linked.join("gitdir"), b"../../../../wt/.git\n").unwrap();
        let worktree = tmp.path().join("wt");
        fs::create_dir_all(worktree.join("web/src")).unwrap();
        fs::create_dir_all(worktree.join("api")).unwrap();
        fs::write(
            worktree.join(".git"),
            b"gitdir: ../Main/.git/worktrees/feature\n",
        )
        .unwrap();
        let crafted = tmp.path().join("crafted");
        fs::create_dir_all(&crafted).unwrap();
        fs::write(crafted.join(".git"), b"gitdir: ../Main/.git\n").unwrap();

        let place = |folder: &Path| place_within(folder, Some(tmp.path())).unwrap();
        let project = place(&main);
        assert!(belongs(&project, &place(&main.join("web/src"))));
        assert!(belongs(&project, &place(&worktree)));
        assert!(belongs(&project, &place(&worktree.join("api"))));
        assert!(!belongs(&project, &place(&crafted)));
        let web = place(&main.join("web"));
        assert!(belongs(&web, &place(&worktree.join("web/src"))));
        assert!(!belongs(&web, &place(&worktree.join("api"))));
        assert!(!belongs(&web, &place(&worktree)));
    }

    #[test]
    fn the_start_shows_every_note_until_hangar_answers() {
        let gate = ProjectGate::default();
        assert!(!gate.wanted());
        assert_eq!(
            gate.propose(Active::In(plain("work/b"))),
            None,
            "nothing tracked"
        );
        assert_eq!(
            gate.track("note-a", note("a"), plain("work/a"), false),
            None
        );
        assert_eq!(
            gate.track("note-b", note("b"), plain("work/b"), false),
            None
        );
        assert!(gate.wanted());
        assert_eq!(gate.presence("note-a"), Some(Presence::Shown));
        let token = gate.propose(Active::In(plain("work/b/src"))).unwrap();
        assert_eq!(plan(gate.settle(token)), vec![hide("note-a")]);
        assert!(gate.is_hidden("note-a"));
        assert!(!gate.is_hidden("note-b"));
        assert_eq!(
            gate.hidden(),
            vec![HiddenNote {
                folder_key: note("a").scope,
                id: "a".into()
            }]
        );
        let token = gate.propose(Active::In(plain("work/a"))).unwrap();
        assert_eq!(
            plan(gate.settle(token)),
            vec![show("note-a"), hide("note-b")]
        );
    }

    #[test]
    fn without_a_context_every_note_shows_again() {
        let gate = ProjectGate::default();
        gate.track("note-a", note("a"), plain("work/a"), false);
        let token = gate.propose(Active::In(plain("work/b"))).unwrap();
        assert_eq!(plan(gate.settle(token)), vec![hide("note-a")]);
        // Hangar gone, no active session, or its folder refused.
        let token = gate.propose(Active::Unknown).unwrap();
        assert_eq!(plan(gate.settle(token)), vec![show("note-a")]);
        assert!(gate.hidden().is_empty());
    }

    #[test]
    fn a_quick_switch_and_back_changes_nothing() {
        let gate = ProjectGate::default();
        gate.track("note-a", note("a"), plain("work/a"), false);
        let first = gate.propose(Active::In(plain("work/a"))).unwrap();
        assert!(gate.settle(first).is_empty());
        let away = gate.propose(Active::In(plain("work/b"))).unwrap();
        assert_eq!(
            gate.propose(Active::In(plain("work/b"))),
            None,
            "the same waits"
        );
        assert_eq!(
            gate.propose(Active::In(plain("work/a"))),
            None,
            "back before the wait"
        );
        assert!(
            gate.settle(away).is_empty(),
            "the wait of a dropped context"
        );
        assert!(!gate.is_hidden("note-a"));
        // A newer context replaces one waiting.
        let b = gate.propose(Active::In(plain("work/b"))).unwrap();
        let c = gate.propose(Active::In(plain("work/c"))).unwrap();
        assert!(gate.settle(b).is_empty());
        assert_eq!(plan(gate.settle(c)), vec![hide("note-a")]);
        assert!(gate.settle(c).is_empty(), "settled once");
    }

    #[test]
    fn a_note_the_person_holds_stays_until_the_context_changes() {
        let gate = ProjectGate::default();
        gate.track("note-a", note("a"), plain("work/a"), false);
        let token = gate.propose(Active::In(plain("work/b"))).unwrap();
        gate.settle(token);
        assert!(gate.is_hidden("note-a"));
        // "Bring to front" in the notes area.
        assert!(gate.summon("note-a"));
        assert!(!gate.is_hidden("note-a"));
        assert!(!gate.summon("note-a"), "shown already");
        assert_eq!(gate.propose(Active::In(plain("work/b"))), None);
        let token = gate.propose(Active::In(plain("work/c"))).unwrap();
        assert_eq!(plan(gate.settle(token)), vec![hide("note-a")]);
        // Switched on while another project is active: it stays where the person sees it.
        assert_eq!(gate.track("note-x", note("x"), plain("work/x"), true), None);
        assert!(!gate.is_hidden("note-x"));
        let token = gate.propose(Active::In(plain("work/d"))).unwrap();
        assert_eq!(plan(gate.settle(token)), vec![hide("note-x")]);
        assert!(!gate.summon("note-unknown"));
    }

    #[test]
    fn a_note_held_before_hangar_answered_takes_the_first_answer_as_its_own() {
        let gate = ProjectGate::default();
        assert_eq!(gate.track("note-a", note("a"), plain("work/a"), true), None);
        let token = gate.propose(Active::In(plain("work/b"))).unwrap();
        assert!(gate.settle(token).is_empty());
        assert!(!gate.is_hidden("note-a"));
        let token = gate.propose(Active::In(plain("work/c"))).unwrap();
        assert_eq!(plan(gate.settle(token)), vec![hide("note-a")]);
    }

    #[test]
    fn tracking_follows_the_applied_context_and_the_last_note_forgets_it() {
        let gate = ProjectGate::default();
        gate.track("note-a", note("a"), plain("work/a"), false);
        let token = gate.propose(Active::In(plain("work/b"))).unwrap();
        gate.settle(token);
        // The start's own note of another project hides at once.
        assert_eq!(
            gate.track("note-c", note("c"), plain("work/c"), false)
                .map(kind),
            Some(hide("note-c"))
        );
        assert_eq!(
            gate.track("note-c", note("c"), plain("work/c"), true)
                .map(kind),
            Some(show("note-c")),
            "held again"
        );
        assert!(gate.untrack("note-a"), "it was hidden");
        assert!(!gate.untrack("note-a"));
        assert!(!gate.untrack("note-c"));
        assert!(!gate.wanted());
        // Nothing tracked: the context is forgotten, a new note starts shown.
        assert_eq!(
            gate.track("note-d", note("d"), plain("work/d"), false),
            None
        );
        assert!(gate.propose(Active::In(plain("work/b"))).is_some());
    }

    /// Hides note-a by a settled context of another project and returns that step.
    fn away(gate: &ProjectGate) -> Vec<Step> {
        let token = gate.propose(Active::In(plain("work/b"))).unwrap();
        gate.settle(token)
    }

    /// The focus leaves `label` for good: its loss confirmed after the wait.
    fn leave(gate: &ProjectGate, label: &str) -> Option<(&'static str, String)> {
        let token = gate.blurred(label)?.token;
        gate.left(label, token).map(kind)
    }

    #[test]
    fn a_note_with_the_keyboard_focus_hides_only_once_the_focus_is_elsewhere() {
        let gate = ProjectGate::default();
        gate.track("note-a", note("a"), plain("work/a"), false);
        gate.focused("note-a");
        assert!(
            away(&gate).is_empty(),
            "the keys stay where the person types"
        );
        assert_eq!(gate.presence("note-a"), Some(Presence::HidingDeferred));
        assert!(!gate.is_hidden("note-a"));
        assert!(gate.hidden().is_empty());
        // A second context that hides it too keeps the deferral.
        let token = gate.propose(Active::In(plain("work/c"))).unwrap();
        assert!(gate.settle(token).is_empty());
        assert_eq!(gate.presence("note-a"), Some(Presence::HidingDeferred));
        assert_eq!(leave(&gate, "note-a"), Some(hide("note-a")));
        assert!(gate.is_hidden("note-a"));
        // Focus never shows a hidden note.
        gate.focused("note-a");
        assert!(gate.is_hidden("note-a"));
        assert_eq!(leave(&gate, "note-unknown"), None);
    }

    #[test]
    fn a_deferred_note_stays_when_its_project_came_back_or_the_person_held_it() {
        let gate = ProjectGate::default();
        gate.track("note-a", note("a"), plain("work/a"), false);
        gate.focused("note-a");
        away(&gate);
        let token = gate.propose(Active::In(plain("work/a"))).unwrap();
        assert!(gate.settle(token).is_empty(), "on screen all along");
        assert_eq!(gate.presence("note-a"), Some(Presence::Shown));
        assert_eq!(leave(&gate, "note-a"), None);
        assert!(!gate.is_hidden("note-a"));

        gate.focused("note-a");
        away(&gate);
        assert_eq!(gate.presence("note-a"), Some(Presence::HidingDeferred));
        assert!(!gate.summon("note-a"), "it was on screen");
        assert_eq!(leave(&gate, "note-a"), None);
        assert_eq!(gate.presence("note-a"), Some(Presence::Shown));
    }

    /// Of many quick losses only the last acts, a return of the focus voids them all, and while a
    /// loss waits the window still counts as focused.
    #[test]
    fn only_the_last_loss_of_the_focus_acts() {
        let gate = ProjectGate::default();
        gate.track("note-a", note("a"), plain("work/a"), false);
        gate.focused("note-a");
        let first = gate.blurred("note-a").unwrap().token;
        // A context settled within the wait defers as for a focused note.
        assert!(away(&gate).is_empty());
        assert_eq!(gate.presence("note-a"), Some(Presence::HidingDeferred));
        gate.focused("note-a");
        let second = gate.blurred("note-a").unwrap().token;
        let third = gate.blurred("note-a").unwrap().token;
        assert_eq!(gate.left("note-a", first), None);
        assert_eq!(gate.left("note-a", second), None);
        assert_eq!(gate.presence("note-a"), Some(Presence::HidingDeferred));
        assert_eq!(gate.left("note-a", third).map(kind), Some(hide("note-a")));
        assert_eq!(gate.left("note-a", third), None, "acts once");
        // Back before the wait ran out: nothing hides.
        let token = gate.propose(Active::In(plain("work/a"))).unwrap();
        gate.settle(token);
        gate.focused("note-a");
        let lost = gate.blurred("note-a").unwrap().token;
        gate.focused("note-a");
        away(&gate);
        assert_eq!(gate.left("note-a", lost), None);
        assert_eq!(gate.presence("note-a"), Some(Presence::HidingDeferred));
    }

    /// A drag by the header moves the focus from the view to the window itself: the window
    /// still has it, and the note stays. A stale token changes nothing.
    #[test]
    fn a_loss_the_window_did_not_have_keeps_the_note() {
        let gate = ProjectGate::default();
        gate.track("note-a", note("a"), plain("work/a"), false);
        gate.focused("note-a");
        let old = gate.blurred("note-a").unwrap().token;
        away(&gate);
        assert!(gate.still_here("note-a", old));
        assert_eq!(gate.loss("note-a", old), LossState::Over);
        assert_eq!(gate.presence("note-a"), Some(Presence::HidingDeferred));
        // A newer loss: the older token neither keeps nor hides.
        let newer = gate.blurred("note-a").unwrap().token;
        assert!(!gate.still_here("note-a", old));
        assert_eq!(gate.left("note-a", old), None);
        assert_eq!(gate.left("note-a", newer).map(kind), Some(hide("note-a")));
        assert!(!gate.still_here("note-a", newer), "decided already");
        assert!(!gate.still_here("note-unknown", newer));
    }

    /// One wait per series of losses: only the first loss starts one, the running wait moves on
    /// to the newest token, and only that one decides.
    #[test]
    fn a_series_of_losses_runs_one_wait_and_the_last_decides() {
        let gate = ProjectGate::default();
        gate.track("note-a", note("a"), plain("work/a"), false);
        gate.focused("note-a");
        away(&gate);
        let first = gate.blurred("note-a").unwrap();
        assert!(first.start);
        let second = gate.blurred("note-a").unwrap();
        let third = gate.blurred("note-a").unwrap();
        assert!(!second.start && !third.start, "the running wait takes them");
        // The wait wakes for the first token and goes on with the newest.
        assert_eq!(
            gate.loss("note-a", first.token),
            LossState::Newer(third.token)
        );
        assert_eq!(gate.loss("note-a", third.token), LossState::Due);
        assert_eq!(
            gate.left("note-a", third.token).map(kind),
            Some(hide("note-a"))
        );
        assert_eq!(gate.loss("note-a", third.token), LossState::Over);
        // After the focus came back, the next loss starts a wait again.
        gate.focused("note-a");
        assert!(gate.blurred("note-a").unwrap().start);
    }

    /// Finding L4: a context settled between the loss of the focus and its confirmation hides
    /// the note through the confirmation's own step; no step falls between two locks.
    #[test]
    fn a_context_settled_while_the_focus_leaves_still_hides_the_note() {
        let gate = ProjectGate::default();
        gate.track("note-a", note("a"), plain("work/a"), false);
        gate.focused("note-a");
        let token = gate.blurred("note-a").unwrap().token;
        assert!(away(&gate).is_empty());
        assert_eq!(gate.left("note-a", token).map(kind), Some(hide("note-a")));
        assert!(gate.is_hidden("note-a"));
        // The focus gone for good first: the settle hides it itself.
        let token = gate.propose(Active::In(plain("work/a"))).unwrap();
        gate.settle(token);
        assert_eq!(leave(&gate, "note-a"), None);
        assert_eq!(plan(away(&gate)), vec![hide("note-a")]);
    }

    /// Finding L3: the gate knows a window's focus from its events before the note follows its
    /// project, so switching the option on and clicking elsewhere at once leaves nothing stuck.
    #[test]
    fn a_note_tracked_after_its_focus_left_hides_with_the_next_context() {
        let gate = ProjectGate::default();
        gate.focused("note-a");
        assert_eq!(gate.blurred("note-a"), None, "not tracked: no wait");
        assert_eq!(gate.track("note-a", note("a"), plain("work/a"), true), None);
        let token = gate.propose(Active::In(plain("work/a"))).unwrap();
        assert!(gate.settle(token).is_empty());
        assert_eq!(plan(away(&gate)), vec![hide("note-a")]);
        // Tracked while focused: deferred until the focus leaves.
        gate.focused("note-b");
        gate.track("note-b", note("b"), plain("work/b2"), true);
        let token = gate.propose(Active::In(plain("work/c"))).unwrap();
        assert_eq!(gate.settle(token), Vec::new());
        assert_eq!(gate.presence("note-b"), Some(Presence::HidingDeferred));
        assert_eq!(leave(&gate, "note-b"), Some(hide("note-b")));
        // A closed window forgets its focus: the same label starts elsewhere.
        gate.focused("note-c");
        assert!(!gate.closed("note-c"));
        gate.track("note-c", note("c"), plain("work/c3"), true);
        assert_eq!(plan(away(&gate)), vec![hide("note-c")]);
    }

    /// A loss whose note stopped following its project meanwhile (the option went off) moves
    /// nothing and leaves the focus elsewhere; a hidden note that closes is reported as hidden.
    #[test]
    fn a_loss_outliving_its_note_moves_nothing_and_a_closed_hidden_note_is_reported() {
        let gate = ProjectGate::default();
        gate.track("note-a", note("a"), plain("work/a"), false);
        gate.focused("note-a");
        let token = gate.blurred("note-a").unwrap().token;
        assert!(!gate.untrack("note-a"), "it was on screen");
        // The running wait still decides its loss, and then ends.
        assert_eq!(gate.loss("note-a", token), LossState::Due);
        assert_eq!(gate.left("note-a", token), None);
        assert_eq!(gate.loss("note-a", token), LossState::Over);
        // Tracked anew, the window counts as elsewhere: the next context hides it at once.
        gate.track("note-a", note("a"), plain("work/a"), false);
        assert_eq!(plan(away(&gate)), vec![hide("note-a")]);
        assert!(gate.closed("note-a"), "it was hidden");
        assert!(!gate.wanted());
        assert!(gate.hidden().is_empty());
        // A window that closes while a wait runs ends that wait.
        gate.track("note-b", note("b"), plain("work/b2"), false);
        gate.focused("note-b");
        let waiting = gate.blurred("note-b").unwrap().token;
        gate.closed("note-b");
        assert_eq!(gate.loss("note-b", waiting), LossState::Over);
    }

    #[test]
    fn a_step_overtaken_by_a_newer_change_is_dropped() {
        let gate = ProjectGate::default();
        gate.track("note-a", note("a"), plain("work/a"), false);
        let steps = away(&gate);
        let [step] = steps.as_slice() else {
            panic!("one step: {steps:?}");
        };
        assert!(gate.current(step));
        // Brought forward before the window was hidden.
        assert!(gate.summon("note-a"));
        assert!(!gate.current(step));
        // Hidden again by the next context: the old step still does not count.
        let token = gate.propose(Active::In(plain("work/c"))).unwrap();
        let steps = gate.settle(token);
        let [newer] = steps.as_slice() else {
            panic!("one step: {steps:?}");
        };
        assert!(!gate.current(step));
        assert!(gate.current(newer));
        // Closed meanwhile.
        assert!(gate.untrack("note-a"));
        assert!(!gate.current(newer));
        // Tracked anew under the same label: still not the old state.
        gate.track("note-a", note("a"), plain("work/a"), false);
        assert!(!gate.current(newer));
    }

    #[test]
    fn the_single_read_at_the_first_note_never_overrides_the_poll() {
        let gate = ProjectGate::default();
        gate.track("note-a", note("a"), plain("work/a"), false);
        // The poll was quicker and its word waits: the older read changes nothing.
        let newer = gate.propose(Active::In(plain("work/b"))).unwrap();
        assert_eq!(gate.propose_if_unknown(Active::In(plain("work/a"))), None);
        assert_eq!(plan(gate.settle(newer)), vec![hide("note-a")]);
        // Applied already: nothing either.
        assert_eq!(gate.propose_if_unknown(Active::In(plain("work/a"))), None);
        assert!(gate.is_hidden("note-a"));
        // While nothing is known it counts.
        let fresh = ProjectGate::default();
        fresh.track("note-a", note("a"), plain("work/a"), false);
        let token = fresh
            .propose_if_unknown(Active::In(plain("work/b")))
            .unwrap();
        assert_eq!(plan(fresh.settle(token)), vec![hide("note-a")]);
    }

    #[test]
    fn places_are_read_once_a_minute_and_bounded() {
        let places = Places::default();
        let reads = Cell::new(0);
        let read = |folder: &Path| {
            reads.set(reads.get() + 1);
            place_within(folder, Some(folder))
        };
        let start = Instant::now();
        let folder = path("work/atlas");
        assert!(matches!(
            places.active_with(Some(&folder), start, read),
            Active::In(_)
        ));
        places.active_with(Some(&folder), start + Duration::from_secs(30), read);
        assert_eq!(reads.get(), 1);
        places.active_with(Some(&folder), start + PLACE_FOR, read);
        assert_eq!(reads.get(), 2);
        assert_eq!(places.active_with(None, start, read), Active::Unknown);
        let refused = PathBuf::from("relative");
        assert_eq!(
            places.active_with(Some(&refused), start, read),
            Active::Unknown
        );
        for n in 0..(MAX_PLACES * 2) {
            places.active_with(Some(&path(&format!("work/{n}"))), start, read);
        }
        assert!(lock(&places.known).len() <= MAX_PLACES);
    }
}
