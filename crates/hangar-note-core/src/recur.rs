//! Repeating tasks (ADR 0046): the repeat words, the next date of a series and what ticking a
//! repeating task does to the note's text. Pure; `src/recur.ts` follows it for the editor, and
//! both test suites read `src/repeat.cases.json`.

use crate::tasks::{fence, schedule, task_mark};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Daily,
    Weekdays,
    Weekly,
    Monthly,
    Yearly,
}

impl Repeat {
    pub const ALL: [Repeat; 5] = [
        Repeat::Daily,
        Repeat::Weekdays,
        Repeat::Weekly,
        Repeat::Monthly,
        Repeat::Yearly,
    ];

    /// The word in the note, without its `@`.
    pub const fn word(self) -> &'static str {
        match self {
            Repeat::Daily => "daily",
            Repeat::Weekdays => "weekdays",
            Repeat::Weekly => "weekly",
            Repeat::Monthly => "monthly",
            Repeat::Yearly => "yearly",
        }
    }
}

/// A repeat word as written: `@weekly`, or `@monthly:31` / `@yearly:29`. The number is the day the
/// series means; the app writes it only while a shorter month holds an earlier one (ADR 0046).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub repeat: Repeat,
    pub day: Option<u8>,
}

impl Rule {
    /// The rule of a word without its `@`, `None` for any other word.
    pub fn parse(word: &str) -> Option<Rule> {
        let (name, number) = match word.split_once(':') {
            Some((name, number)) => (name, Some(number)),
            None => (word, None),
        };
        let repeat = Repeat::ALL.into_iter().find(|r| r.word() == name)?;
        let day = match number {
            None => None,
            Some(number) => {
                let fits = match repeat {
                    Repeat::Monthly => (29..=31).contains(&number.parse::<u8>().ok()?),
                    Repeat::Yearly => number == "29",
                    _ => false,
                };
                if !fits || number.len() != 2 {
                    return None;
                }
                number.parse().ok()
            }
        };
        Some(Rule { repeat, day })
    }

    pub fn word(&self) -> String {
        match self.day {
            Some(day) => format!("@{}:{day}", self.repeat.word()),
            None => format!("@{}", self.repeat.word()),
        }
    }
}

// ---- Calendar ----------------------------------------------------------------------------------

pub fn days_in(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a Gregorian day (Howard Hinnant's `days_from_civil`).
pub fn day_number(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

fn civil_of(number: i64) -> (i64, i64, i64) {
    let z = number + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z - era * 146_097;
    let year = (of_era - of_era / 1460 + of_era / 36524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let mp = (5 * of_year + 2) / 153;
    let day = of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (year + era * 400 + i64::from(month <= 2), month, day)
}

/// The parts of a valid `YYYY-MM-DD` as [`schedule`] found it.
pub fn parts(date: &str) -> Option<(i64, i64, i64)> {
    let number = |range: std::ops::Range<usize>| date.get(range)?.parse::<i64>().ok();
    Some((number(0..4)?, number(5..7)?, number(8..10)?))
}

fn iso(year: i64, month: i64, day: i64) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

/// The next date of a series due on `date`, ticked on `today`: the first one after both, so a task
/// ticked late skips what it missed and one ticked early moves on by one step. With it the rule
/// to write beside it. `None` past the year 9999.
///
/// Month ends: a series keeps its day. Where a month is too short, its last day stands in and the
/// word remembers the day (`@monthly:31`), so 31 January, 28 February, 31 March. A day taken from
/// a number only counts while the date is its month's last day, so a date edited by hand wins.
pub fn next_date(date: &str, rule: Rule, today: &str) -> Option<(String, Rule)> {
    let (year, month, day) = parts(date)?;
    let (ty, tm, td) = parts(today)?;
    let due = day_number(year, month, day);
    let now = day_number(ty, tm, td);
    let anchor = match rule.day {
        Some(wanted) if i64::from(wanted) > day && day == days_in(year, month) => i64::from(wanted),
        _ => day,
    };
    let after = due.max(now);
    let found = match rule.repeat {
        Repeat::Daily => civil_of(after + 1),
        Repeat::Weekdays => {
            let mut next = after + 1;
            // 1970-01-01 was a Thursday: 0 is Sunday.
            while matches!((next + 4).rem_euclid(7), 0 | 6) {
                next += 1;
            }
            civil_of(next)
        }
        Repeat::Weekly => civil_of(due + ((after - due) / 7 + 1) * 7),
        Repeat::Monthly | Repeat::Yearly => {
            let step = if rule.repeat == Repeat::Monthly {
                1
            } else {
                12
            };
            let start = year * 12 + month - 1;
            let gone = (ty * 12 + tm - 1 - start).max(0) / step;
            (gone.max(1)..=gone + 2).find_map(|count| {
                let at = start + count * step;
                let (y, m) = (at.div_euclid(12), at.rem_euclid(12) + 1);
                let next = (y, m, anchor.min(days_in(y, m)));
                (day_number(next.0, next.1, next.2) > after).then_some(next)
            })?
        }
    };
    let (y, m, d) = found;
    if y > 9999 {
        return None;
    }
    let keeps = matches!(rule.repeat, Repeat::Monthly | Repeat::Yearly) && d < anchor;
    let next = Rule {
        repeat: rule.repeat,
        day: keeps.then(|| u8::try_from(anchor).unwrap_or(31)),
    };
    Some((iso(y, m, d), next))
}

// ---- The text ----------------------------------------------------------------------------------

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// The text after the box of a task line.
fn body(line: &str) -> Option<&str> {
    let mark = task_mark(line)?;
    line.get(mark.inside + 2..)
}

/// What names a task apart from when it is due: its words without date, time and repeat word.
pub fn bare(text: &str) -> String {
    let mut ranges = Vec::new();
    if let Some(found) = schedule(text) {
        ranges.push(found.range);
        ranges.extend(found.repeat.map(|(range, _)| range));
    }
    ranges.sort_unstable();
    let mut left = String::new();
    let mut at = 0;
    for (from, to) in ranges {
        left.push_str(text.get(at..from).unwrap_or_default());
        left.push(' ');
        at = to;
    }
    left.push_str(text.get(at..).unwrap_or_default());
    left.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The last task-level line of one indentation, as a later line of the same one sees it.
struct Above {
    level: usize,
    /// The words of a task line, `None` for any other line.
    name: Option<String>,
    /// A later task of these words at this level belongs to a series.
    series: bool,
}

/// For each of `lines`, whether it holds a finished turn of a series: a ticked task above which,
/// at its own indentation, stands the same task with a repeat word, past finished turns in
/// between. Unticking every box leaves such a line ticked, so it cannot turn into a second open
/// task. One pass, since a note holds many thousands of lines.
pub(crate) fn past_turns(lines: &[&str]) -> Vec<bool> {
    // By rising indentation: a blank or less indented line ends what a later one can reach.
    let mut open: Vec<Above> = Vec::new();
    lines
        .iter()
        .map(|line| {
            if line.trim().is_empty() {
                open.clear();
                return false;
            }
            let level = indent(line);
            while open.last().is_some_and(|above| above.level > level) {
                open.pop();
            }
            let same = open.pop_if(|above| above.level == level);
            let text = body(line);
            let name = text.map(bare);
            let due = text.and_then(schedule);
            let repeats = due.as_ref().is_some_and(|due| due.repeat.is_some());
            let continues =
                name.is_some() && same.is_some_and(|above| above.series && above.name == name);
            let ticked = due.is_some() && task_mark(line).is_some_and(|mark| mark.done);
            let past = continues && due.is_some() && !repeats;
            open.push(Above {
                level,
                name,
                series: repeats || (ticked && continues),
            });
            past
        })
        .collect()
}

/// Moves the date of the task whose words start at `offset` by `days`.
fn shift_date(line: &mut String, offset: usize, days: i64) {
    let Some(found) = line.get(offset..).and_then(schedule) else {
        return;
    };
    let Some((year, month, day)) = parts(&found.date) else {
        return;
    };
    let (year, month, day) = civil_of(day_number(year, month, day) + days);
    if year <= 9999 {
        let at = offset + found.date_at;
        line.replace_range(at..at + 10, &iso(year, month, day));
    }
}

/// A repeating task ticked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rolled {
    pub text: String,
    /// The date of the open task written above the ticked one.
    pub next: String,
}

/// `text` with the repeating task on line `at` ticked on `today`: the ticked line stays without
/// its repeat word, and above it stands the same task open with the next date, taking the
/// indented lines below it (its subtasks, unticked again, their own dates moved by as many days
/// as the task's). `None` when the line is no open task
/// with a date and a repeat word, so ticking it is an ordinary tick.
pub fn roll(text: &str, at: usize, today: &str) -> Option<Rolled> {
    // Only a task outside code blocks.
    if !crate::tasks::tasks(text)
        .iter()
        .any(|task| task.line == at && !task.done && task.repeat.is_some())
    {
        return None;
    }
    let raw: Vec<&str> = text.split_inclusive('\n').collect();
    let lines: Vec<&str> = raw
        .iter()
        .map(|line| line.trim_end_matches('\n').trim_end_matches('\r'))
        .collect();
    let ending = |i: usize| &raw[i][lines[i].len()..];
    let line = lines[at];
    let mark = task_mark(line)?;
    let offset = mark.inside + 2;
    let found = schedule(line.get(offset..)?)?;
    let (word, rule) = found.repeat?;
    let (next, next_rule) = next_date(&found.date, rule, today)?;

    // The open task: the same line with the new date and word.
    let mut fresh = line.to_owned();
    let mut edits = [
        (
            offset + found.date_at,
            offset + found.date_at + 10,
            next.clone(),
        ),
        (offset + word.0, offset + word.1, next_rule.word()),
    ];
    edits.sort_by_key(|edit| std::cmp::Reverse(edit.0));
    for (from, to, insert) in edits {
        fresh.replace_range(from..to, &insert);
    }

    // The ticked one: without the word and the blank before it.
    let mut done = line.to_owned();
    let mut from = offset + word.0;
    while from > offset + 1 && matches!(done.as_bytes()[from - 1], b' ' | b'\t') {
        from -= 1;
    }
    let mut to = offset + word.1;
    // Right after the box the blank behind the word goes too, or two would stay.
    if from == offset + 1 {
        while matches!(done.as_bytes().get(to), Some(b' ' | b'\t')) {
            to += 1;
        }
    }
    done.replace_range(from..to, "");
    done.replace_range(mark.inside..=mark.inside, "x");

    let level = indent(line);
    let mut end = at + 1;
    let mut open: Option<(u8, usize)> = None;
    while end < lines.len() {
        let child = lines[end];
        if open.is_none() && (child.trim().is_empty() || indent(child) <= level) {
            break;
        }
        if let Some((kind, length)) = fence(child) {
            match open {
                None => open = Some((kind, length)),
                Some((was, least)) if kind == was && length >= least => open = None,
                Some(_) => {}
            }
        }
        end += 1;
    }
    let eol = if ending(at).is_empty() {
        "\n"
    } else {
        ending(at)
    };
    let mut out = String::with_capacity(text.len() + fresh.len() + 2);
    out.extend(raw[..at].iter().copied());
    out.push_str(&fresh);
    out.push_str(eol);
    // In the order of their lines.
    let subtasks = crate::tasks::tasks(text);
    let past = past_turns(&lines);
    let day = |date: &str| parts(date).map(|(y, m, d)| day_number(y, m, d));
    let moved = day(&next)? - day(&found.date)?;
    for i in at + 1..end {
        let mut child = lines[i].to_owned();
        let subtask = subtasks
            .binary_search_by_key(&i, |task| task.line)
            .ok()
            .map(|found| &subtasks[found]);
        if let Some(subtask) = subtask.filter(|_| !past[i]) {
            if let Some(mark) = task_mark(&child) {
                if subtask.done {
                    child.replace_range(mark.inside..=mark.inside, " ");
                }
                shift_date(&mut child, mark.inside + 2, moved);
            }
        }
        out.push_str(&child);
        out.push_str(if ending(i).is_empty() { eol } else { ending(i) });
    }
    // The ticked line takes the block's last ending, so the text ends as it did.
    out.push_str(&done);
    out.push_str(ending(end - 1));
    out.extend(raw[end..].iter().copied());
    Some(Rolled { text: out, next })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::tasks;

    #[derive(serde::Deserialize)]
    struct Parsed {
        line: String,
        due: Option<String>,
        time: Option<String>,
        repeat: Option<String>,
    }

    #[derive(serde::Deserialize)]
    struct Next {
        date: String,
        word: String,
        today: String,
        next: Option<String>,
        then: Option<String>,
    }

    #[derive(serde::Deserialize)]
    struct Tick {
        name: String,
        text: String,
        line: usize,
        today: String,
        result: Option<String>,
    }

    #[derive(serde::Deserialize)]
    struct PastTurn {
        text: String,
        kept: Vec<usize>,
    }

    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Cases {
        lines: Vec<Parsed>,
        next: Vec<Next>,
        ticks: Vec<Tick>,
        past_turns: Vec<PastTurn>,
    }

    fn cases() -> Cases {
        serde_json::from_str(include_str!("../../../src/repeat.cases.json")).unwrap()
    }

    #[test]
    fn lines_follow_the_shared_cases() {
        for case in cases().lines {
            let found = tasks(&case.line);
            let task = found.first();
            assert_eq!(task.and_then(|t| t.due.clone()), case.due, "{}", case.line);
            assert_eq!(
                task.and_then(|t| t.time.clone()),
                case.time,
                "{}",
                case.line
            );
            assert_eq!(
                task.and_then(|t| t.repeat.map(|rule| rule.word())),
                case.repeat,
                "{}",
                case.line
            );
        }
    }

    #[test]
    fn next_dates_follow_the_shared_cases() {
        for case in cases().next {
            let rule = Rule::parse(&case.word[1..]).unwrap();
            let found = next_date(&case.date, rule, &case.today);
            assert_eq!(
                found.as_ref().map(|f| f.0.clone()),
                case.next,
                "{} {} {}",
                case.date,
                case.word,
                case.today
            );
            assert_eq!(found.map(|f| f.1.word()), case.then, "{}", case.date);
        }
    }

    #[test]
    fn ticks_follow_the_shared_cases() {
        for case in cases().ticks {
            assert_eq!(
                roll(&case.text, case.line, &case.today).map(|rolled| rolled.text),
                case.result,
                "{}",
                case.name
            );
        }
    }

    #[test]
    fn finished_turns_follow_the_shared_cases() {
        for case in cases().past_turns {
            let lines: Vec<&str> = case.text.split('\n').collect();
            let past = past_turns(&lines);
            let kept: Vec<usize> = (0..lines.len()).filter(|at| past[*at]).collect();
            assert_eq!(kept, case.kept, "{}", case.text);
        }
    }

    /// The definition, read back line by line: too slow for a large note.
    fn walk(lines: &[&str], at: usize) -> bool {
        let Some(text) = body(lines[at]) else {
            return false;
        };
        if schedule(text).is_none_or(|own| own.repeat.is_some()) {
            return false;
        }
        let (level, name) = (indent(lines[at]), bare(text));
        for line in lines[..at].iter().rev() {
            if line.trim().is_empty() || indent(line) < level {
                return false;
            }
            if indent(line) > level {
                continue;
            }
            let Some(other) = body(line).filter(|other| bare(other) == name) else {
                return false;
            };
            match schedule(other) {
                Some(found) if found.repeat.is_some() => return true,
                Some(_) if task_mark(line).is_some_and(|mark| mark.done) => {}
                _ => return false,
            }
        }
        false
    }

    #[test]
    fn finished_turns_are_those_the_walk_back_finds() {
        let pool = [
            "- [ ] a @2026-12-24 @weekly",
            "- [x] a @2026-12-17",
            "- [x] a @2026-12-10",
            "- [ ] a @2026-12-03",
            "- [x] a",
            "- [x] b @2026-12-17",
            "  - [x] a @2026-12-17",
            "  - [ ] a @2026-12-24 @daily",
            "    text",
            "a @2026-12-17 @daily",
            "text",
            "",
        ];
        let mut seed = 7_u64;
        let mut any = 0;
        for _ in 0..2000 {
            let lines: Vec<&str> = (0..14)
                .map(|_| {
                    seed = seed * 48_271 % 2_147_483_647;
                    pool[usize::try_from(seed).unwrap() % pool.len()]
                })
                .collect();
            let walked: Vec<bool> = (0..lines.len()).map(|at| walk(&lines, at)).collect();
            any += walked.iter().filter(|past| **past).count();
            assert_eq!(past_turns(&lines), walked, "{lines:?}");
        }
        assert!(any > 100);
    }

    #[test]
    fn ticking_above_a_large_block_takes_one_pass() {
        for child in ["  - [x] a\n", "  - [x] a @2026-12-24\n"] {
            let text = format!(
                "- [ ] r @2026-12-24 @daily\n{}",
                child.repeat(512 * 1024 / child.len())
            );
            let started = std::time::Instant::now();
            assert!(roll(&text, 0, "2026-12-24").is_some());
            // Far beyond one pass; a walk back per line takes minutes here.
            assert!(
                started.elapsed() < std::time::Duration::from_secs(10),
                "{child:?} {:?}",
                started.elapsed()
            );
        }
    }

    #[test]
    fn day_numbers_go_round() {
        for number in (-800_000..3_000_000).step_by(997) {
            let (y, m, d) = civil_of(number);
            assert_eq!(day_number(y, m, d), number);
        }
    }
}
