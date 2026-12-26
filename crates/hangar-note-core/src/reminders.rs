//! Reminders for tasks with a due date (ADR 0046): which open tasks exist, which are due, and
//! what a reminder says. Everything but the clock, the sleeping and the system's notification,
//! which the app does (`src-tauri/src/reminders.rs`).
//!
//! Only the notes of the notes folder are looked at, private and project ones; shared and team
//! notes are encrypted in their vaults and stay out. Archived notes stay out, as in the list of
//! open tasks. What was shown is kept in `reminders.json` in Hangar Note's data folder, never in
//! the shared notes folder, changed only under its lock file ([`crate::docfile`]).
//!
//! Times are compared as local civil time, so a change of the time zone or of summer time needs
//! no conversion: a task is due once the local clock reads its day and time or later.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::docfile::{DocIo, DocStore, Document};
use crate::marks::Marks;
use crate::notes::{NoteFolder, ScanRead};
use crate::recur::{bare, day_number, parts};
use crate::service::{NotesService, ServiceError};
use crate::tasks::{open_tasks, Task};

pub const STATE_FILE: &str = "reminders.json";
/// Longest sleep between two looks: it bounds how late a change, a wake from sleep or a changed
/// clock is noticed.
pub const MAX_WAIT: Duration = Duration::from_secs(30);
/// "Later" puts a reminder off by this.
pub const SNOOZE_MS: u64 = 60 * 60 * 1000;
/// Due longer than this ago counts as missed (the app was not running, or the machine slept).
const MISSED_AFTER_SECONDS: i64 = 5 * 60;
/// More than this many at the same moment become one notification.
const MAX_SINGLE: usize = 3;
/// A task not seen for this long is forgotten; long enough for a drive that is away a while.
const FORGET_AFTER_MS: u64 = 30 * 24 * 60 * 60 * 1000;
/// `seen` is written again only after this, so a quiet day writes nothing.
const SEEN_STEP_MS: u64 = 24 * 60 * 60 * 1000;
const MAX_STATE_BYTES: usize = 4 * 1024 * 1024;
/// At most this many reminders are looked after, the earliest ones.
const MAX_REMINDERS: usize = 5000;
const MAX_NOTIFICATION_CHARS: usize = 200;

/// The local clock: seconds of civil time since 1970-01-01 00:00 local, and the absolute time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    pub civil: i64,
    pub ms: u64,
}

impl Clock {
    pub fn new(date: &str, hour: u32, minute: u32, second: u32, ms: u64) -> Option<Clock> {
        let (year, month, day) = parts(date)?;
        let civil = day_number(year, month, day) * 86_400
            + i64::from(hour) * 3600
            + i64::from(minute) * 60
            + i64::from(second);
        Some(Clock { civil, ms })
    }
}

/// An open task with a due date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reminder {
    /// Names this turn of the task: [`Reminder::term`], the words and which of equal ones it is.
    pub key: String,
    /// The words without date, time and repeat word.
    words: String,
    pub scope: String,
    pub path: Option<PathBuf>,
    pub id: String,
    pub title: String,
    pub line: usize,
    /// The task's words as plain text.
    pub text: String,
    pub date: String,
    pub time: Option<String>,
}

impl Reminder {
    /// Note, day and time: the part of the key that stays while the words are edited.
    fn term(&self) -> &str {
        term_of(&self.key)
    }
}

fn term_of(key: &str) -> &str {
    key.split_once(':').map_or(key, |(term, _)| term)
}

/// FNV-1a, written out so a key stays the same across builds.
fn hash(parts: &[&str]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.bytes().chain([0]) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// Markdown marks and the brackets of links off a task's words.
fn plain(text: &str) -> String {
    let text: String = bare(text)
        .replace("[[", "")
        .replace("]]", "")
        .chars()
        .filter(|c| !matches!(c, '*' | '_' | '`' | '~'))
        .collect();
    text.trim().to_owned()
}

fn reminder(
    scope: &str,
    path: Option<&PathBuf>,
    id: &str,
    title: &str,
    task: &Task,
) -> Option<Reminder> {
    let date = task.due.clone()?;
    let words = bare(&task.text);
    let term = hash(&[scope, id, &date, task.time.as_deref().unwrap_or_default()]);
    Some(Reminder {
        key: format!("{term:016x}:{:016x}", hash(&[&words])),
        words,
        scope: scope.to_owned(),
        path: path.cloned(),
        id: id.to_owned(),
        title: title.to_owned(),
        line: task.line,
        text: plain(&task.text),
        date,
        time: task.time.clone(),
    })
}

fn dated(text: &str) -> Vec<Task> {
    open_tasks(text)
        .into_iter()
        .filter(|task| task.due.is_some())
        .collect()
}

/// The reminders of one note, equal words with the same day and time told apart.
fn of_note<'a>(reminders: impl Iterator<Item = Reminder> + 'a) -> Vec<Reminder> {
    let mut count: HashMap<String, usize> = HashMap::new();
    reminders
        .map(|mut reminder| {
            let n = count.entry(reminder.key.clone()).or_default();
            reminder.key = format!("{}:{n}", reminder.key);
            *n += 1;
            reminder
        })
        .collect()
}

/// A note's scope and ID.
pub type NoteId = (String, String);

/// What one look found.
#[derive(Debug, Default)]
pub struct Scan {
    /// The open dated tasks, earliest day first.
    pub found: Vec<Reminder>,
    /// Whether every note was looked at.
    pub complete: bool,
    /// The notes whose text is known as it is now, with their files' modification times.
    /// Archived notes stay out: their tasks were never looked after.
    pub read: HashMap<NoteId, u64>,
    /// Every note listed, `None` while the notes folder is missing.
    pub listed: Option<HashSet<NoteId>>,
}

/// Reads the reminders, only the files changed since the last look.
#[derive(Debug, Default)]
pub struct Scanner {
    seen: HashMap<NoteId, Cached>,
    /// A smaller read budget than the store's, set by a test.
    budget: Option<usize>,
}

#[derive(Debug)]
struct Cached {
    stamp: String,
    /// Whether the text was read; a file too large or not UTF-8 never was.
    read: bool,
    tasks: Vec<Task>,
}

impl Scanner {
    pub fn scan(&mut self, service: &NotesService) -> Result<Scan, ServiceError> {
        let marks = service.marks().with(Marks::clone);
        // Before the files are read: a note made meanwhile is then read without being listed.
        let listed = service.store().listed_ids()?;
        let mut found = Vec::new();
        let mut read_now = HashMap::new();
        let mut kept = HashMap::new();
        let mut skipped = false;
        let complete = service
            .store()
            .scan_stamped_within(self.budget, |note, stamp, read| {
                let key = (note.scope.clone(), note.id.clone());
                let mut current = true;
                let cached = match self.seen.remove(&key) {
                    Some(cached) if cached.stamp == stamp => cached,
                    earlier => {
                        let (read, tasks) = match read() {
                            ScanRead::Text(text) => (true, dated(&text)),
                            ScanRead::Unreadable => (false, Vec::new()),
                            ScanRead::Skipped => {
                                // Try again next time; meanwhile what was known holds.
                                skipped = true;
                                current = false;
                                match earlier {
                                    Some(earlier) => (earlier.read, earlier.tasks),
                                    None => return true,
                                }
                            }
                        };
                        Cached {
                            // A skipped note keeps no state, so it is read again.
                            stamp: if current {
                                stamp.to_owned()
                            } else {
                                String::new()
                            },
                            read,
                            tasks,
                        }
                    }
                };
                if !marks.is_archived(&note.scope, &note.id) {
                    if current && cached.read {
                        read_now.insert(key.clone(), note.updated_at.unwrap_or_default());
                    }
                    found.extend(of_note(cached.tasks.iter().filter_map(|task| {
                        reminder(&note.scope, note.path.as_ref(), &note.id, &note.title, task)
                    })));
                }
                kept.insert(key, cached);
                true
            })?;
        self.seen = kept;
        found.sort_by(|a, b| (&a.date, &a.time, &a.key).cmp(&(&b.date, &b.time, &b.key)));
        let cut = found.len() > MAX_REMINDERS;
        found.truncate(MAX_REMINDERS);
        Ok(Scan {
            found,
            complete: complete && !skipped && !cut,
            read: read_now,
            listed,
        })
    }
}

// ---- What was shown ----------------------------------------------------------------------------

/// `reminders.json`: what was shown, with when its task was last seen, and what was put off.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    version: u32,
    #[serde(default)]
    sent: BTreeMap<String, u64>,
    #[serde(default)]
    snoozed: BTreeMap<String, u64>,
}

impl Document for State {
    const MAX_BYTES: usize = MAX_STATE_BYTES;

    fn parse(bytes: &[u8]) -> Option<Self> {
        let state: State = serde_json::from_slice(bytes).ok()?;
        (state.version == 1).then_some(state)
    }

    fn to_bytes(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(&State {
            version: 1,
            sent: self.sent.clone(),
            snoozed: self.snoozed.clone(),
        })
    }
}

pub type StateStore = DocStore<State>;

/// Marks `reminders` as shown and answers those that were not shown by another look meanwhile.
pub fn claim(
    store: &StateStore,
    reminders: Vec<Reminder>,
    now_ms: u64,
) -> Result<Vec<Reminder>, DocIo> {
    store.change(|state: &mut State| {
        Ok::<_, DocIo>(
            reminders
                .into_iter()
                .filter(|r| {
                    if state
                        .snoozed
                        .get(&r.key)
                        .is_some_and(|&until| until > now_ms)
                    {
                        return false;
                    }
                    let again = state.snoozed.remove(&r.key).is_some();
                    let fresh = state.sent.insert(r.key.clone(), now_ms).is_none();
                    fresh || again
                })
                .collect(),
        )
    })
}

/// Takes a claim back after the system did not take the notification.
pub fn release(store: &StateStore, reminders: &[Reminder]) -> Result<(), DocIo> {
    store.change(|state: &mut State| {
        for r in reminders {
            state.sent.remove(&r.key);
        }
        Ok(())
    })
}

/// "Later": shown again after [`SNOOZE_MS`].
pub fn snooze(store: &StateStore, key: &str, now_ms: u64) -> Result<(), DocIo> {
    store.change(|state: &mut State| {
        state.snoozed.insert(key.to_owned(), now_ms + SNOOZE_MS);
        state.sent.insert(key.to_owned(), now_ms);
        Ok(())
    })
}

/// The note's part of the keys of every dated open task in `text` ([`Reminder::term`]), whatever
/// its words are now.
pub(crate) fn terms_in(scope: &str, id: &str, text: &str) -> Vec<String> {
    dated(text)
        .iter()
        .filter_map(|task| reminder(scope, None, id, "", task))
        .map(|reminder| reminder.term().to_owned())
        .collect()
}

/// Forgets every entry with one of `terms`: its note is locked.
pub(crate) fn forget(store: &StateStore, terms: &[String]) -> Result<(), DocIo> {
    let kept = |key: &str| !terms.iter().any(|term| term == term_of(key));
    store.change(|state: &mut State| {
        state.sent.retain(|key, _| kept(key));
        state.snoozed.retain(|key, _| kept(key));
        Ok(())
    })
}

/// What was shown and put off goes with tasks that a split or a merge moved from the texts
/// `from` into the texts `to` (ADR 0075), each a note's scope, ID and text. The old entries stay
/// until [`sweep`] forgets them.
pub(crate) fn carry(
    store: &StateStore,
    from: &[(&str, &str, &str)],
    to: &[(&str, &str, &str)],
) -> Result<(), DocIo> {
    let pairs = moved_keys(&keyed(from), &keyed(to));
    if pairs.is_empty() {
        return Ok(());
    }
    store.change(|state: &mut State| {
        // All read before the first write: two keys may swap.
        let held: Vec<(&String, Option<u64>, Option<u64>)> = pairs
            .iter()
            .map(|(old, new)| {
                let sent = state.sent.get(old).copied();
                (new, sent, state.snoozed.get(old).copied())
            })
            .collect();
        for (new, sent, snoozed) in held {
            if sent.is_none() && snoozed.is_none() {
                continue;
            }
            match sent {
                Some(seen) => state.sent.insert(new.clone(), seen),
                None => state.sent.remove(new),
            };
            match snoozed {
                Some(until) => state.snoozed.insert(new.clone(), until),
                None => state.snoozed.remove(new),
            };
        }
        Ok(())
    })
}

/// The reminders of each note's text, the keys as a look makes them.
fn keyed(notes: &[(&str, &str, &str)]) -> Vec<Reminder> {
    notes
        .iter()
        .flat_map(|&(scope, id, text)| {
            let tasks = dated(text);
            of_note(
                tasks
                    .iter()
                    .filter_map(|task| reminder(scope, None, id, "", task)),
            )
        })
        .collect()
}

/// Old key and new key of each task found again: the same words, day and time, in their order; of
/// the others a day and time that one task has on either side (its link was rewritten).
fn moved_keys(from: &[Reminder], to: &[Reminder]) -> Vec<(String, String)> {
    type Task<'a> = (&'a str, Option<&'a str>, &'a str);
    fn task(r: &Reminder) -> Task<'_> {
        (&r.date, r.time.as_deref(), &r.words)
    }
    let mut waiting: HashMap<Task<'_>, VecDeque<&Reminder>> = HashMap::new();
    for new in to {
        waiting.entry(task(new)).or_default().push_back(new);
    }
    let mut pairs = Vec::new();
    let mut left = Vec::new();
    for old in from {
        match waiting.get_mut(&task(old)).and_then(VecDeque::pop_front) {
            Some(new) => pairs.push((old.key.clone(), new.key.clone())),
            None => left.push(old),
        }
    }
    /// The tasks of one day and time that are left, old ones and new ones.
    type Left<'a> = (Vec<&'a Reminder>, Vec<&'a Reminder>);
    let mut days: HashMap<(&str, Option<&str>), Left<'_>> = HashMap::new();
    for old in left {
        let (date, time, _) = task(old);
        days.entry((date, time)).or_default().0.push(old);
    }
    for new in waiting.into_values().flatten() {
        let (date, time, _) = task(new);
        if let Some(day) = days.get_mut(&(date, time)) {
            day.1.push(new);
        }
    }
    for (old, new) in days.into_values() {
        if let ([old], [new]) = (&old[..], &new[..]) {
            pairs.push((old.key.clone(), new.key.clone()));
        }
    }
    pairs.retain(|(old, new)| old != new);
    pairs
}

/// Keeps the entries of tasks that still exist and forgets those not seen for 30 days. Only after
/// a complete look: a folder that is away must not bring its reminders back.
pub fn sweep(store: &StateStore, present: &[Reminder], now_ms: u64) -> Result<(), DocIo> {
    store.change(|state: &mut State| {
        let present: HashSet<&str> = present.iter().map(|r| r.key.as_str()).collect();
        for (key, seen) in &mut state.sent {
            if present.contains(key.as_str()) && now_ms.saturating_sub(*seen) >= SEEN_STEP_MS {
                *seen = now_ms;
            }
        }
        state
            .sent
            .retain(|_, seen| now_ms.saturating_sub(*seen) < FORGET_AFTER_MS);
        let State { sent, snoozed, .. } = state;
        snoozed.retain(|key, _| sent.contains_key(key));
        Ok(())
    })
}

// ---- What is due -------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Show {
    Nothing,
    /// One notification each, with its buttons.
    Each(Vec<Reminder>),
    /// One notification for all of them.
    Summary(Vec<Reminder>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub show: Show,
    /// How long to sleep before the next look, at most [`MAX_WAIT`].
    pub wait: Duration,
}

/// Seconds after midnight of `HH:MM`.
fn of_day(time: &str) -> Option<i64> {
    let (hour, minute) = time.split_once(':')?;
    Some(hour.parse::<i64>().ok()? * 3600 + minute.parse::<i64>().ok()? * 60)
}

/// The civil second a reminder is due.
fn due_at(r: &Reminder, default_time: &str) -> Option<i64> {
    let (year, month, day) = parts(&r.date)?;
    let time = r.time.as_deref().unwrap_or(default_time);
    Some(day_number(year, month, day) * 86_400 + of_day(time).unwrap_or(9 * 3600))
}

/// Which of `reminders` to show at `now`; a task without a time is due at `default_time`.
pub fn plan(reminders: &[Reminder], state: &State, now: Clock, default_time: &str) -> Plan {
    let mut due = Vec::new();
    let mut missed = false;
    let mut wait = MAX_WAIT;
    let mut sooner = |seconds: i64| {
        wait = wait.min(Duration::from_secs(seconds.max(1).unsigned_abs()));
    };
    for r in reminders {
        let late = if let Some(&until) = state.snoozed.get(&r.key) {
            if until > now.ms {
                sooner(i64::try_from((until - now.ms).div_ceil(1000)).unwrap_or(i64::MAX));
                continue;
            }
            i64::try_from((now.ms - until) / 1000).unwrap_or(i64::MAX)
        } else {
            if state.sent.contains_key(&r.key) {
                continue;
            }
            let Some(at) = due_at(r, default_time) else {
                continue;
            };
            if at > now.civil {
                sooner(at - now.civil);
                continue;
            }
            now.civil - at
        };
        missed = missed || late > MISSED_AFTER_SECONDS;
        due.push(r.clone());
    }
    let show = if due.is_empty() {
        Show::Nothing
    } else if due.len() > MAX_SINGLE || (missed && due.len() > 1) {
        Show::Summary(due)
    } else {
        Show::Each(due)
    };
    Plan { show, wait }
}

// ---- While the app runs ------------------------------------------------------------------------

/// What this run has seen, so that writing a task does not remind of it. When in doubt it
/// reminds: only what was provably written while the app ran stays quiet.
#[derive(Debug, Default)]
pub struct Watch {
    known: HashSet<String>,
    /// The civil time each note's text was last read in this run.
    read: HashMap<NoteId, i64>,
    /// The first look that saw every note.
    first: Option<Baseline>,
    /// The civil time of the last look.
    looked: Option<i64>,
    /// Each note's reminders at its last read: key, line.
    earlier: HashMap<NoteId, Vec<(String, usize)>>,
    /// Old key to new one, of tasks whose words were edited while the app ran.
    renamed: HashMap<String, String>,
}

#[derive(Debug)]
struct Baseline {
    ms: u64,
    listed: HashSet<NoteId>,
}

/// How much older than the look before it a file's time may be and still count as written since.
const FILE_TIME_SLACK_MS: u64 = 5_000;

impl Watch {
    /// [`plan`] over what [`Scanner::scan`] found. First the entries of edited words move to
    /// their new key. A task seen for the first time is recorded as shown when it was provably
    /// written after its moment: in a note read before, or in one created after the first look
    /// that saw every note. Everything else was missed and is shown.
    pub fn look(
        &mut self,
        store: &StateStore,
        scan: &Scan,
        now: Clock,
        default_time: &str,
    ) -> Result<Plan, DocIo> {
        let found = &scan.found;
        self.note_renames(scan);
        store.change(|state: &mut State| {
            follow_edits(state, found, &self.renamed);
            for r in found {
                if self.known.contains(&r.key) || state.sent.contains_key(&r.key) {
                    continue;
                }
                if due_at(r, default_time).is_some_and(|at| self.was_written_after(scan, r, at)) {
                    state.sent.insert(r.key.clone(), now.ms);
                }
            }
            Ok::<_, DocIo>(())
        })?;
        self.known.extend(found.iter().map(|r| r.key.clone()));
        for note in scan.read.keys() {
            self.read.insert(note.clone(), now.civil);
        }
        if self.first.is_none() && scan.complete {
            self.first = scan
                .listed
                .clone()
                .map(|listed| Baseline { ms: now.ms, listed });
        }
        self.looked = Some(now.civil);
        Ok(plan(found, &store.refresh(), now, default_time))
    }

    /// Whether the task of `r`, due at `at`, was written when that moment had passed.
    fn was_written_after(&self, scan: &Scan, r: &Reminder, at: i64) -> bool {
        let note = (r.scope.clone(), r.id.clone());
        if let Some(&read) = self.read.get(&note) {
            return at <= read;
        }
        let Some(first) = &self.first else {
            return false;
        };
        let created = !first.listed.contains(&note)
            && scan
                .read
                .get(&note)
                .is_some_and(|&file| file.saturating_add(FILE_TIME_SLACK_MS) >= first.ms);
        created && self.looked.is_some_and(|looked| at <= looked)
    }

    /// [`renames`] of every note read again.
    fn note_renames(&mut self, scan: &Scan) {
        // Grouped once: many notes times many tasks otherwise.
        let mut by_note: HashMap<(&str, &str), Vec<(String, usize)>> = HashMap::new();
        for r in &scan.found {
            by_note
                .entry((&r.scope, &r.id))
                .or_default()
                .push((r.key.clone(), r.line));
        }
        for note in scan.read.keys() {
            let current = by_note
                .remove(&(note.0.as_str(), note.1.as_str()))
                .unwrap_or_default();
            let changed = self
                .earlier
                .get(note)
                .map(|earlier| renames(earlier, &current));
            self.earlier.insert(note.clone(), current);
            for (old, new) in changed.unwrap_or_default() {
                self.renamed_to(old, new);
            }
        }
    }

    fn renamed_to(&mut self, old: String, new: String) {
        // The new name is in use again, whatever it was renamed to before.
        self.renamed.remove(&new);
        self.renamed.insert(old, new);
    }
}

/// The tasks of one note whose words changed, old key and new one: a key is gone and another one
/// of the same day and time is new, on the same line or as the only such pair. `earlier` and
/// `current`: key and line of each task, one per line. Linear: one note holds many thousands.
fn renames(earlier: &[(String, usize)], current: &[(String, usize)]) -> Vec<(String, String)> {
    let keys = |of: &[(String, usize)]| -> HashSet<String> {
        of.iter().map(|(key, _)| key.clone()).collect()
    };
    let (before, now) = (keys(earlier), keys(current));
    let new: Vec<&(String, usize)> = current
        .iter()
        .filter(|(key, _)| !before.contains(key))
        .collect();
    let at_place: HashMap<(usize, &str), usize> = new
        .iter()
        .enumerate()
        .map(|(index, (key, line))| ((*line, term_of(key)), index))
        .collect();
    let mut taken = vec![false; new.len()];
    let mut found = Vec::new();
    let mut left = Vec::new();
    for (old, line) in earlier.iter().filter(|(key, _)| !now.contains(key)) {
        match at_place.get(&(*line, term_of(old))) {
            Some(&index) => {
                taken[index] = true;
                found.push((old.clone(), new[index].0.clone()));
            }
            None => left.push(old),
        }
    }
    // For each day and time: how many are left on either side, and the new one.
    let mut pairs: HashMap<&str, (usize, usize, usize)> = HashMap::new();
    for old in &left {
        pairs.entry(term_of(old)).or_default().0 += 1;
    }
    for (index, (key, _)) in new.iter().enumerate().filter(|(index, _)| !taken[*index]) {
        if let Some(pair) = pairs.get_mut(term_of(key)) {
            pair.1 += 1;
            pair.2 = index;
        }
    }
    for old in left {
        if let Some(&(1, 1, index)) = pairs.get(term_of(old)) {
            found.push((old.clone(), new[index].0.clone()));
        }
    }
    found
}

/// What was shown and put off goes with an edited task to its new key, also an entry made under
/// the old key afterwards ("Later" on a notification shown before the edit).
fn follow_edits(state: &mut State, found: &[Reminder], renamed: &HashMap<String, String>) {
    let present: HashSet<&str> = found.iter().map(|r| r.key.as_str()).collect();
    for old in renamed.keys() {
        if present.contains(old.as_str()) {
            continue;
        }
        let mut new = old;
        // Bounded, so two renames back and forth cannot go round.
        for _ in 0..renamed.len() {
            match renamed.get(new) {
                Some(next) if !present.contains(new.as_str()) => new = next,
                _ => break,
            }
        }
        if !present.contains(new.as_str()) {
            continue;
        }
        if let Some(until) = state.snoozed.remove(old) {
            state.snoozed.insert(new.clone(), until);
        }
        if let Some(seen) = state.sent.remove(old) {
            state.sent.insert(new.clone(), seen);
        }
    }
}

// ---- "Done" ------------------------------------------------------------------------------------

/// Where the task of `reminder` stands now: its scope's folder, its line and the version of the
/// text that holds it. `None` once the note no longer holds that open task.
pub fn find_now(
    service: &NotesService,
    reminder: &Reminder,
) -> Result<Option<(NoteFolder, usize, String)>, ServiceError> {
    let folder = NoteFolder {
        path: reminder.path.clone(),
    };
    let (text, version) = service.store().read_note_versioned(&folder, &reminder.id)?;
    let line = dated(&text)
        .iter()
        .filter_map(|task| {
            self::reminder(
                &reminder.scope,
                reminder.path.as_ref(),
                &reminder.id,
                &reminder.title,
                task,
            )
        })
        .filter(|found| found.words == reminder.words && found.term() == reminder.term())
        // The nearest one to where it was.
        .min_by_key(|found| found.line.abs_diff(reminder.line))
        .map(|found| found.line);
    Ok(line.map(|line| (folder, line, version)))
}

// ---- The notification's text -------------------------------------------------------------------

/// Text fit for a notification: no control, direction or zero width characters, cut short.
pub fn clean_text(text: &str) -> String {
    let clean: String = text
        .chars()
        .filter(|c| {
            !matches!(*c,
                '\u{00AD}' | '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{FFFE}' | '\u{FFFF}'
                | '\u{E0000}'..='\u{E007F}')
        })
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_NOTIFICATION_CHARS)
        .collect();
    clean.trim().to_owned()
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// [`toast_xml`] with one line, without buttons and without a sound: it only says that something
/// was done (the inbox, ADR 0068).
pub fn quiet_toast_xml(title: &str, line: &str, launch: &str) -> String {
    let mut xml = toast_xml(title, &[line.to_owned()], launch, &[]);
    xml.insert_str(xml.len() - "</toast>".len(), "<audio silent=\"true\"/>");
    xml
}

/// The XML of a Windows toast: texts and buttons only, nothing that loads or runs anything.
/// `launch` is what a click on the toast itself hands back, each button its second value.
pub fn toast_xml(title: &str, lines: &[String], launch: &str, buttons: &[(&str, &str)]) -> String {
    let text = |value: &str| escape_xml(&clean_text(value));
    let mut xml = format!(
        "<toast launch=\"{}\"><visual><binding template=\"ToastGeneric\"><text>{}</text>",
        escape_xml(launch),
        text(title)
    );
    // Windows shows at most two lines below the title.
    for line in lines.iter().take(2) {
        xml.push_str(&format!("<text>{}</text>", text(line)));
    }
    xml.push_str("</binding></visual>");
    if !buttons.is_empty() {
        xml.push_str("<actions>");
        for (label, argument) in buttons {
            xml.push_str(&format!(
                "<action content=\"{}\" arguments=\"{}\" activationType=\"foreground\"/>",
                text(label),
                escape_xml(argument)
            ));
        }
        xml.push_str("</actions>");
    }
    xml.push_str("</toast>");
    xml
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use super::*;
    use crate::categories::CategoryStore;
    use crate::meta::{MetaStore, MetaWrites, NoteColor};
    use crate::notes::NotesStore;
    use crate::service::Editor;
    use crate::test_support::TempDir;

    fn at(date: &str, hour: u32, minute: u32) -> Clock {
        let base = Clock::new(date, hour, minute, 0, 0).unwrap();
        Clock {
            ms: u64::try_from(base.civil).unwrap() * 1000,
            ..base
        }
    }

    fn all(text: &str) -> Vec<Reminder> {
        of_note(
            dated(text)
                .iter()
                .filter_map(|task| reminder("general", None, "id", "Note", task)),
        )
    }

    fn one(text: &str) -> Reminder {
        all(text).remove(0)
    }

    fn store(dir: &TempDir) -> StateStore {
        StateStore::open(&dir.path().join(STATE_FILE), MetaWrites::Allowed)
    }

    #[test]
    fn a_quiet_toast_says_so() {
        let xml = quiet_toast_xml("App", "<b>", "inbox");
        assert!(xml.ends_with("<audio silent=\"true\"/></toast>"), "{xml}");
        assert!(xml.contains("&lt;b&gt;"), "{xml}");
        assert!(!toast_xml("App", &[], "open", &[]).contains("<audio"));
    }

    #[test]
    fn a_reminder_names_its_words_without_marks_and_date() {
        let r = one("- [ ] **call** [[Anna]] @2026-12-24 09:30 @weekly");
        assert_eq!(r.text, "call Anna");
        assert_eq!(r.time.as_deref(), Some("09:30"));
        // The line may move, the key stays; another day is another turn.
        assert_eq!(
            r.key,
            one("\n- [ ] **call** [[Anna]] @2026-12-24 09:30 @weekly").key
        );
        assert_ne!(r.key, one("- [ ] **call** [[Anna]] @2026-12-31 09:30").key);
    }

    #[test]
    fn a_task_is_due_at_its_time_or_the_default_one() {
        let timed = one("- [ ] a @2026-12-24 14:00");
        let dated = one("- [ ] b @2026-12-24");
        let both = [timed.clone(), dated.clone()];
        let state = State::default();
        let early = plan(&both, &state, at("2026-12-24", 8, 59), "09:00");
        assert_eq!(early.show, Show::Nothing);
        assert_eq!(early.wait, MAX_WAIT);
        let morning = plan(&both, &state, at("2026-12-24", 9, 0), "09:00");
        assert_eq!(morning.show, Show::Each(vec![dated]));
        let mut near = at("2026-12-24", 13, 59);
        near.civil += 50;
        let state_without_dated = State {
            sent: BTreeMap::from([(one("- [ ] b @2026-12-24").key, 0)]),
            ..State::default()
        };
        assert_eq!(
            plan(&both, &state_without_dated, near, "09:00").wait,
            Duration::from_secs(10)
        );
    }

    #[test]
    fn missed_reminders_come_as_one() {
        let list = [one("- [ ] a @2026-12-20"), one("- [ ] b @2026-12-21 10:00")];
        let found = plan(&list, &State::default(), at("2026-12-24", 8, 0), "09:00");
        assert_eq!(found.show, Show::Summary(list.to_vec()));
        // A single missed one keeps its buttons.
        let found = plan(
            &list[..1],
            &State::default(),
            at("2026-12-24", 8, 0),
            "09:00",
        );
        assert_eq!(found.show, Show::Each(list[..1].to_vec()));
    }

    #[test]
    fn many_at_once_come_as_one() {
        let list: Vec<Reminder> = (0..4)
            .map(|n| one(&format!("- [ ] t{n} @2026-12-24")))
            .collect();
        let found = plan(&list, &State::default(), at("2026-12-24", 9, 0), "09:00");
        assert_eq!(found.show, Show::Summary(list.clone()));
        let found = plan(
            &list[..3],
            &State::default(),
            at("2026-12-24", 9, 0),
            "09:00",
        );
        assert_eq!(found.show, Show::Each(list[..3].to_vec()));
    }

    #[test]
    fn each_reminder_comes_once_also_after_a_restart() {
        let dir = TempDir::new("reminders-once");
        let list = vec![one("- [ ] a @2026-12-24")];
        let now = at("2026-12-24", 9, 0);
        assert_eq!(claim(&store(&dir), list.clone(), now.ms).unwrap(), list);
        assert!(claim(&store(&dir), list.clone(), now.ms)
            .unwrap()
            .is_empty());
        let state = store(&dir).refresh();
        assert_eq!(plan(&list, &state, now, "09:00").show, Show::Nothing);
    }

    #[test]
    fn a_released_claim_comes_again() {
        let dir = TempDir::new("reminders-release");
        let store = store(&dir);
        let list = vec![one("- [ ] a @2026-12-24")];
        claim(&store, list.clone(), 1).unwrap();
        release(&store, &list).unwrap();
        assert_eq!(claim(&store, list.clone(), 2).unwrap(), list);
    }

    #[test]
    fn later_comes_back_after_an_hour_and_only_once() {
        let dir = TempDir::new("reminders-later");
        let store = store(&dir);
        let list = vec![one("- [ ] a @2026-12-24")];
        let now = at("2026-12-24", 9, 0);
        claim(&store, list.clone(), now.ms).unwrap();
        snooze(&store, &list[0].key, now.ms).unwrap();
        let before = at("2026-12-24", 9, 59);
        assert_eq!(
            plan(&list, &store.refresh(), before, "09:00").show,
            Show::Nothing
        );
        assert!(claim(&store, list.clone(), before.ms).unwrap().is_empty());
        let after = at("2026-12-24", 10, 0);
        assert_eq!(
            plan(&list, &store.refresh(), after, "09:00").show,
            Show::Each(list.clone())
        );
        assert_eq!(claim(&store, list.clone(), after.ms).unwrap(), list);
        assert!(claim(&store, list, after.ms).unwrap().is_empty());
    }

    #[test]
    fn entries_of_gone_tasks_are_forgotten_after_a_month() {
        let dir = TempDir::new("reminders-sweep");
        let store = store(&dir);
        let stays = one("- [ ] stays @2026-12-24");
        let goes = one("- [ ] goes @2026-12-24");
        claim(&store, vec![stays.clone(), goes.clone()], 0).unwrap();
        sweep(&store, std::slice::from_ref(&stays), FORGET_AFTER_MS - 1).unwrap();
        assert_eq!(store.refresh().sent.len(), 2);
        sweep(&store, std::slice::from_ref(&stays), FORGET_AFTER_MS).unwrap();
        let state = store.refresh();
        assert_eq!(state.sent.keys().collect::<Vec<_>>(), [&stays.key]);
    }

    fn service(dir: &TempDir) -> NotesService {
        let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        NotesService::new(store, meta, categories, marks, templates)
    }

    #[test]
    fn done_writes_the_next_turn_and_finds_a_moved_line() {
        let dir = TempDir::new("reminders-done");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let text = "- [ ] water @2026-12-24 09:00 @daily";
        let id = service
            .create_with_text(&folder, "Plants", text, NoteColor::Lemon)
            .unwrap();
        let mut scanner = Scanner::default();
        let Scan {
            found, complete, ..
        } = scanner.scan(&service).unwrap();
        assert!(complete);
        assert_eq!((found.len(), found[0].title.as_str()), (1, "Plants"));
        // The line moved since the reminder was shown.
        let version = service.store().read_note_versioned(&folder, &id).unwrap().1;
        let moved = format!("# Plants\n\n{text}");
        service
            .write(Editor::Hub, &folder, &id, &moved, Some(&version))
            .unwrap();
        let (_, line, version) = find_now(&service, &found[0]).unwrap().unwrap();
        assert_eq!(line, 2);
        let written = service
            .tick_task(
                Editor::Hub,
                &folder,
                &id,
                line,
                true,
                &version,
                "2026-12-24",
            )
            .unwrap();
        assert_eq!(written.next.as_deref(), Some("2026-12-25"));
        assert_eq!(written.previous.as_deref(), Some(moved.as_str()));
        // This turn is gone, the next one is there.
        assert_eq!(find_now(&service, &found[0]).unwrap(), None);
        let found = scanner.scan(&service).unwrap().found;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].date, "2026-12-25");
    }

    #[test]
    fn archived_notes_do_not_remind() {
        let dir = TempDir::new("reminders-archived");
        let service = service(&dir);
        let folder = NoteFolder::general();
        let id = service
            .create_with_text(&folder, "Old", "- [ ] a @2026-12-24", NoteColor::Lemon)
            .unwrap();
        service.set_archived(&folder, &id, true).unwrap();
        assert!(Scanner::default().scan(&service).unwrap().found.is_empty());
    }

    /// A run of the app over one note: how many notifications each look shows.
    struct Run {
        watch: Watch,
        scanner: Scanner,
        store: StateStore,
    }

    impl Run {
        fn start(dir: &TempDir) -> Run {
            Run {
                watch: Watch::default(),
                scanner: Scanner::default(),
                store: store(dir),
            }
        }

        fn look(&mut self, service: &NotesService, now: Clock) -> usize {
            let scan = self.scanner.scan(service).unwrap();
            let plan = self.watch.look(&self.store, &scan, now, "09:00").unwrap();
            match plan.show {
                Show::Nothing => 0,
                Show::Each(list) | Show::Summary(list) => {
                    claim(&self.store, list, now.ms).unwrap().len()
                }
            }
        }
    }

    fn noted(dir: &TempDir, text: &str) -> (NotesService, String) {
        let service = service(dir);
        let id = service
            .create_with_text(&NoteFolder::general(), "Calls", text, NoteColor::Lemon)
            .unwrap();
        (service, id)
    }

    #[test]
    fn typing_on_a_due_task_does_not_remind_again() {
        let dir = TempDir::new("reminders-typing");
        let (service, id) = noted(&dir, "");
        let mut run = Run::start(&dir);
        assert_eq!(run.look(&service, at("2026-12-24", 9, 59)), 0);
        let mut shown = 0;
        for (minute, words) in ["", " an", " anrufen", " anrufen wegen"].iter().enumerate() {
            write(&service, &id, &format!("- [ ] Anna @2026-12-24{words}"));
            let minute = u32::try_from(minute).unwrap();
            shown += run.look(&service, at("2026-12-24", 10, minute));
        }
        // Written with a moment already past: nothing was missed.
        assert_eq!(shown, 0);
        // Also not after a restart.
        assert_eq!(Run::start(&dir).look(&service, at("2026-12-24", 11, 0)), 0);
    }

    #[test]
    fn a_new_day_or_time_reminds_and_new_words_do_not() {
        let dir = TempDir::new("reminders-term");
        let (service, id) = noted(&dir, "- [ ] Anna @2026-12-24 10:00");
        let mut run = Run::start(&dir);
        assert_eq!(run.look(&service, at("2026-12-24", 9, 0)), 0);
        assert_eq!(run.look(&service, at("2026-12-24", 10, 0)), 1);
        write(&service, &id, "- [ ] Anna call @2026-12-24 10:00");
        assert_eq!(run.look(&service, at("2026-12-24", 10, 1)), 0);
        write(&service, &id, "- [ ] Anna call @2026-12-24 11:00");
        assert_eq!(run.look(&service, at("2026-12-24", 10, 2)), 0);
        assert_eq!(run.look(&service, at("2026-12-24", 11, 0)), 1);
        write(&service, &id, "- [ ] Anna call @2026-12-25 11:00");
        assert_eq!(run.look(&service, at("2026-12-24", 11, 1)), 0);
        assert_eq!(run.look(&service, at("2026-12-25", 11, 0)), 1);
        assert_eq!(Run::start(&dir).look(&service, at("2026-12-25", 12, 0)), 0);
    }

    #[test]
    fn what_became_due_between_two_looks_is_shown() {
        let dir = TempDir::new("reminders-slept");
        let (service, id) = noted(&dir, "- [ ] a @2026-12-24 10:00");
        let mut run = Run::start(&dir);
        assert_eq!(run.look(&service, at("2026-12-24", 9, 0)), 0);
        // Renamed just before its time, and a second one came by sync while the machine slept.
        write(
            &service,
            &id,
            "- [ ] a b @2026-12-24 10:00\n- [ ] c @2026-12-24 10:30",
        );
        assert_eq!(run.look(&service, at("2026-12-24", 12, 0)), 2);
    }

    #[test]
    fn two_tasks_with_one_day_and_time_both_remind() {
        for text in [
            "- [ ] a @2026-12-24\n- [ ] b @2026-12-24",
            "- [ ] a @2026-12-24\n- [ ] a @2026-12-24",
        ] {
            let dir = TempDir::new("reminders-two");
            let (service, _) = noted(&dir, text);
            assert_eq!(
                Run::start(&dir).look(&service, at("2026-12-24", 9, 0)),
                2,
                "{text}"
            );
        }
    }

    #[test]
    fn later_stays_with_a_task_whose_words_change() {
        let dir = TempDir::new("reminders-later-edit");
        let (service, id) = noted(&dir, "- [ ] a @2026-12-24");
        let mut run = Run::start(&dir);
        let shown = run.scanner.scan(&service).unwrap().found;
        assert_eq!(run.look(&service, at("2026-12-24", 9, 0)), 1);
        write(&service, &id, "- [ ] a b @2026-12-24");
        assert_eq!(run.look(&service, at("2026-12-24", 9, 1)), 0);
        // "Later" on the notification shown before the edit.
        snooze(&run.store, &shown[0].key, at("2026-12-24", 9, 2).ms).unwrap();
        assert_eq!(run.look(&service, at("2026-12-24", 9, 3)), 0);
        assert_eq!(run.look(&service, at("2026-12-24", 10, 2)), 1);
    }

    fn write(service: &NotesService, id: &str, text: &str) {
        let folder = NoteFolder::general();
        let version = service.store().read_note_versioned(&folder, id).unwrap().1;
        service
            .write(Editor::Hub, &folder, id, text, Some(&version))
            .unwrap();
    }

    /// A clock whose milliseconds are the real ones, to compare with files' times.
    fn live(date: &str, hour: u32, minute: u32) -> Clock {
        Clock {
            ms: crate::fsio::now_ms(),
            ..at(date, hour, minute)
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_note_locked_at_the_first_look_still_reminds() {
        use std::os::windows::fs::OpenOptionsExt as _;

        let dir = TempDir::new("reminders-locked");
        let (service, _) = noted(&dir, "- [ ] a @2026-12-24");
        let mut run = Run::start(&dir);
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(note_file(&dir.path().join("notes")))
            .unwrap();
        assert_eq!(run.look(&service, live("2026-12-24", 10, 0)), 0);
        drop(held);
        assert_eq!(run.look(&service, live("2026-12-24", 10, 1)), 1);
        assert_eq!(run.look(&service, live("2026-12-24", 10, 2)), 0);
    }

    #[test]
    fn a_notes_folder_that_comes_after_the_start_still_reminds() {
        let dir = TempDir::new("reminders-late-folder");
        let (service, _) = noted(&dir, "- [ ] a @2026-12-24");
        let (notes, away) = (dir.path().join("notes"), dir.path().join("away"));
        std::fs::rename(&notes, &away).unwrap();
        let mut run = Run::start(&dir);
        assert_eq!(run.look(&service, live("2026-12-24", 10, 0)), 0);
        std::fs::rename(&away, &notes).unwrap();
        assert_eq!(run.look(&service, live("2026-12-24", 10, 1)), 1);
    }

    #[test]
    fn a_project_folder_that_comes_later_still_reminds() {
        let dir = TempDir::new("reminders-late-scope");
        let (service, _) = noted(&dir, "- [ ] here");
        let project = NoteFolder {
            path: Some(dir.path().join("project")),
        };
        service
            .create_with_text(&project, "P", "- [ ] a @2026-12-24", NoteColor::Lemon)
            .unwrap();
        let scope = service.store().folder_dir(&project).unwrap();
        let away = dir.path().join("away");
        std::fs::rename(&scope, &away).unwrap();
        let mut run = Run::start(&dir);
        // The start is a minute after the files were written, as with a drive that was offline.
        let mut start = live("2026-12-24", 10, 0);
        start.ms += 60_000;
        assert_eq!(run.look(&service, start), 0);
        std::fs::rename(&away, &scope).unwrap();
        assert_eq!(run.look(&service, live("2026-12-24", 10, 1)), 1);
    }

    #[test]
    fn a_note_created_while_running_with_a_past_moment_stays_quiet() {
        let dir = TempDir::new("reminders-new-note");
        let (service, _) = noted(&dir, "- [ ] here");
        let mut run = Run::start(&dir);
        assert_eq!(run.look(&service, live("2026-12-24", 10, 0)), 0);
        service
            .create_with_text(
                &NoteFolder::general(),
                "New",
                "- [ ] a @2026-12-24",
                NoteColor::Lemon,
            )
            .unwrap();
        assert_eq!(run.look(&service, live("2026-12-24", 10, 1)), 0);
    }

    /// The file of the only note below `root`.
    #[cfg(windows)]
    fn note_file(root: &std::path::Path) -> PathBuf {
        let mut found = Vec::new();
        let mut left = vec![root.to_path_buf()];
        while let Some(dir) = left.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if !entry.file_name().to_string_lossy().starts_with('.') {
                        left.push(path);
                    }
                } else if path.extension().is_some_and(|e| e == "md") {
                    found.push(path);
                }
            }
        }
        assert_eq!(found.len(), 1);
        found.remove(0)
    }

    #[test]
    fn later_does_not_jump_to_another_task_of_the_same_time() {
        for after in [
            "- [x] A @2026-12-24\n- [ ] B @2026-12-24",
            "- [ ] B @2026-12-24",
        ] {
            let dir = TempDir::new("reminders-later-jump");
            let (service, id) = noted(&dir, "- [ ] A @2026-12-24\n- [ ] B @2026-12-24");
            let mut run = Run::start(&dir);
            let shown = run.scanner.scan(&service).unwrap().found;
            assert_eq!(run.look(&service, at("2026-12-24", 9, 0)), 2);
            let a = shown.iter().find(|r| r.text == "A").unwrap();
            snooze(&run.store, &a.key, at("2026-12-24", 9, 1).ms).unwrap();
            write(&service, &id, after);
            assert_eq!(run.look(&service, at("2026-12-24", 9, 10)), 0, "{after}");
            assert_eq!(run.look(&service, at("2026-12-24", 10, 2)), 0, "{after}");
        }
    }

    #[test]
    fn what_lies_beyond_the_read_limit_still_reminds() {
        let dir = TempDir::new("reminders-limit");
        let (service, _) = noted(&dir, "- [ ] a @2026-12-24");
        service
            .create_with_text(
                &NoteFolder::general(),
                "Two",
                "- [ ] b @2026-12-24",
                NoteColor::Lemon,
            )
            .unwrap();
        let mut run = Run::start(&dir);
        // Room for one of the two notes only; the next look has it cached and reads the other.
        run.scanner.budget = Some(30);
        let first = run.look(&service, live("2026-12-24", 10, 0));
        let second = run.look(&service, live("2026-12-24", 10, 1));
        assert_eq!((first, second), (1, 1));
    }

    #[test]
    fn a_toast_cannot_be_injected() {
        let xml = toast_xml(
            "<b>\u{202E}&\"",
            &[
                "</text><image src='x'/>".to_owned(),
                "two".to_owned(),
                "three".to_owned(),
            ],
            "open:ab",
            &[("Done", "done:ab")],
        );
        assert!(xml.contains("<text>&lt;b&gt;&amp;&quot;</text>"));
        assert!(xml.contains("&lt;/text&gt;&lt;image src=&apos;x&apos;/&gt;"));
        assert_eq!(xml.matches("<text>").count(), 3);
        assert!(xml.contains("arguments=\"done:ab\""));
        assert!(!xml.contains("<image"));
    }

    #[test]
    fn a_large_note_read_again_takes_one_pass() {
        // Half a megabyte of dated tasks, read once, again as it was, and with every word new.
        let note = |word: &str| all(&format!("- [ ] {word} @2026-12-24\n").repeat(20_000));
        let before = note("a");
        let after = note("b");
        let mut watch = Watch::default();
        let started = std::time::Instant::now();
        for found in [before.clone(), before, after] {
            let read = found
                .iter()
                .map(|r| ((r.scope.clone(), r.id.clone()), 0))
                .collect();
            watch.note_renames(&Scan {
                found,
                read,
                ..Scan::default()
            });
        }
        assert_eq!(watch.renamed.len(), 20_000);
        // Far beyond one pass; comparing every task with every other takes much longer.
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
    }

    /// The pairing as first written: every task compared with every other.
    fn renames_slowly(
        earlier: &[(String, usize)],
        current: &[(String, usize)],
    ) -> Vec<(String, String)> {
        let missing = |from: &[(String, usize)], in_: &[(String, usize)]| {
            from.iter()
                .filter(|(key, _)| in_.iter().all(|(other, _)| other != key))
                .cloned()
                .collect::<Vec<_>>()
        };
        let gone = missing(earlier, current);
        let mut new = missing(current, earlier);
        let mut found = Vec::new();
        let mut left = Vec::new();
        for (old, line) in gone {
            let same = new
                .iter()
                .position(|(key, at)| *at == line && term_of(key) == term_of(&old));
            match same {
                Some(index) => found.push((old, new.remove(index).0)),
                None => left.push(old),
            }
        }
        for old in &left {
            let term = term_of(old);
            let of_term: Vec<usize> = (0..new.len())
                .filter(|&i| term_of(&new[i].0) == term)
                .collect();
            if let [index] = of_term[..] {
                if left.iter().filter(|key| term_of(key) == term).count() == 1 {
                    found.push((old.clone(), new.remove(index).0));
                }
            }
        }
        found
    }

    #[test]
    fn renames_are_those_of_comparing_every_pair() {
        let mut seed = 7_u64;
        let mut roll = move |below: u64| {
            seed = seed * 48_271 % 2_147_483_647;
            seed % below
        };
        let mut any = 0;
        for _ in 0..5_000 {
            let mut note = || -> Vec<(String, usize)> {
                let mut tasks: Vec<(String, usize)> = Vec::new();
                for line in 0..7 {
                    let key = format!("t{}:{}", roll(4), roll(6));
                    if roll(3) > 0 && tasks.iter().all(|(known, _)| *known != key) {
                        tasks.push((key, line));
                    }
                }
                tasks
            };
            let (earlier, current) = (note(), note());
            let slow = renames_slowly(&earlier, &current);
            any += slow.len();
            assert_eq!(renames(&earlier, &current), slow, "{earlier:?} {current:?}");
        }
        assert!(any > 500);
    }
}
