//! Task lines of a note (ADR 0016): finding the open ones and ticking one given line. Pure text
//! logic, no files; the service reads and writes the note through the store's versioned way.
//!
//! A task is what the editor draws as a checkbox (`src/noteText.ts`, `TASK_LINE`): a list marker
//! (`-`, `*`, `+` or a number with `.` or `)`), white space, then `[ ]`, `[x]` or `[X]` followed by
//! white space or the end of the line, at any indentation. Lines inside fenced code blocks
//! (```` ``` ```` or `~~~`, closed by a fence of the same character at least as long) are never
//! tasks, exactly as the editor's checklist progress counts them. Lines end at `\n`; a `\r` before
//! it belongs to the line ending and is kept as it was.
//!
//! A task may carry a due date (ADR 0036) in its text: `@YYYY-MM-DD` as a word of its own, or the
//! Obsidian Tasks form (the calendar emoji U+1F4C5, an optional variation selector, white space,
//! the date), which is only ever read. The rule lives in [`due_date`]; `src/dueDates.ts` follows
//! it for the editor, and both test suites read `src/dueDates.cases.json`.
//!
//! A date may be followed by a time (`@2026-12-28 09:00`), and a task with a date may carry a
//! repeat word (`@weekly`, ADR 0046): [`schedule`] finds both, `recur.rs` acts on them.

use crate::images::without_images;
use crate::recur::Rule;

/// Longest task text handed to a window, in characters; the note keeps the whole line.
pub const MAX_TASK_CHARS: usize = 300;

/// One task line of a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// The 0-based line in the note's text.
    pub line: usize,
    /// The text after the box, trimmed, at most [`MAX_TASK_CHARS`] characters, an image as its
    /// alternative text (ADR 0038).
    pub text: String,
    pub done: bool,
    /// The due date as `YYYY-MM-DD` (ADR 0036), found in the whole line, not only the part of it
    /// that fits in `text`.
    pub due: Option<String>,
    /// The time beside the date as `HH:MM` (ADR 0046).
    pub time: Option<String>,
    /// The repeat word of a task with a date (ADR 0046).
    pub repeat: Option<Rule>,
}

/// Where a task line's box is: the byte offset of the character inside `[ ]` and its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TaskMark {
    pub(crate) inside: usize,
    pub(crate) done: bool,
}

/// The box of a task line, `None` for any other line.
pub(crate) fn task_mark(line: &str) -> Option<TaskMark> {
    let bytes = line.as_bytes();
    let mut at = bytes.iter().take_while(|b| b.is_ascii_whitespace()).count();
    match bytes.get(at)? {
        b'-' | b'*' | b'+' => at += 1,
        b'0'..=b'9' => {
            at += bytes[at..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if !matches!(bytes.get(at)?, b'.' | b')') {
                return None;
            }
            at += 1;
        }
        _ => return None,
    }
    let gap = bytes[at..]
        .iter()
        .take_while(|b| b.is_ascii_whitespace())
        .count();
    if gap == 0 {
        return None;
    }
    at += gap;
    if bytes.get(at) != Some(&b'[') || bytes.get(at + 2) != Some(&b']') {
        return None;
    }
    let done = match bytes.get(at + 1)? {
        b' ' => false,
        b'x' | b'X' => true,
        _ => return None,
    };
    // A box must stand on its own: "[ ]x" is no task.
    if bytes.get(at + 3).is_some_and(|b| !b.is_ascii_whitespace()) {
        return None;
    }
    Some(TaskMark {
        inside: at + 1,
        done,
    })
}

/// A fence opening or closing a code block: its character and length.
pub(crate) fn fence(line: &str) -> Option<(u8, usize)> {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let first = *rest.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let length = rest.bytes().take_while(|b| *b == first).count();
    // ```npm i``` in a line is inline code, not the start of a block.
    let inline = first == b'`' && rest[length..].contains('`');
    (length >= 3 && !inline).then_some((first, length))
}

/// Each line outside fenced code blocks with its 0-based index and its byte offset in `text`; the
/// line comes without its `\n` and without a `\r` before it. Lazy, so a search that found what it
/// looks for reads no further.
fn lines_outside_code(text: &str) -> impl Iterator<Item = (&str, usize, usize)> {
    let mut open: Option<(u8, usize)> = None;
    let mut offset = 0;
    text.split('\n')
        .enumerate()
        .filter_map(move |(index, raw)| {
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            let start = offset;
            offset += raw.len() + 1;
            if let Some((kind, length)) = fence(line) {
                match open {
                    None => open = Some((kind, length)),
                    Some((was, at_least)) if kind == was && length >= at_least => open = None,
                    Some(_) => {}
                }
                return None;
            }
            open.is_none().then_some((line, index, start))
        })
}

/// The text after the box, cut for a window.
fn task_text(line: &str, mark: TaskMark) -> String {
    without_images(line.get(mark.inside + 2..).unwrap_or_default())
        .trim()
        .chars()
        .take(MAX_TASK_CHARS)
        .collect()
}

/// The inline code spans of `line` as byte ranges, in order: a run of backticks closes at the next
/// run of the same length, a run without one is plain text.
/// Linear in the line's length: each run learns the next one of its length from a pass backwards.
fn code_spans(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'`' {
            let start = at;
            while bytes.get(at) == Some(&b'`') {
                at += 1;
            }
            runs.push((start, at));
        } else {
            at += 1;
        }
    }
    let mut next = vec![usize::MAX; runs.len()];
    let mut seen: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    for index in (0..runs.len()).rev() {
        let length = runs[index].1 - runs[index].0;
        if let Some(later) = seen.get(&length) {
            next[index] = *later;
        }
        seen.insert(length, index);
    }
    let mut spans = Vec::new();
    let mut index = 0;
    while index < runs.len() {
        let closing = next[index];
        if closing == usize::MAX {
            index += 1;
            continue;
        }
        spans.push((runs[index].0, runs[closing].1));
        index = closing + 1;
    }
    spans
}

/// A real calendar date: four digits, `-`, two digits, `-`, two digits, year 1 to 9999, the month
/// and the day as the (Gregorian) calendar has them.
fn valid_date(date: &[u8]) -> bool {
    if date.len() != 10 || date[4] != b'-' || date[7] != b'-' {
        return false;
    }
    let digits = |from: usize, to: usize| -> Option<u32> {
        let part = &date[from..to];
        if !part.iter().all(u8::is_ascii_digit) {
            return None;
        }
        Some(part.iter().fold(0, |sum, b| sum * 10 + u32::from(b - b'0')))
    };
    let (Some(year), Some(month), Some(day)) = (digits(0, 4), digits(5, 7), digits(8, 10)) else {
        return false;
    };
    if year == 0 || !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&day)
}

const CALENDAR: char = '\u{1F4C5}';
const VARIATION_SELECTOR: char = '\u{FE0F}';

fn blank(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

/// When a task is due, as its text says it: byte ranges are into that text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    pub date: String,
    /// `HH:MM`, only beside an `@` date.
    pub time: Option<String>,
    /// Where the date's ten bytes start.
    pub date_at: usize,
    /// The whole token: from the `@` or the calendar emoji to the end of the date or the time.
    pub range: (usize, usize),
    /// The repeat word that counts, with its range.
    pub repeat: Option<((usize, usize), Rule)>,
}

/// A time `HH:MM` after blanks at `from`, followed by a blank or the end: its start and end.
fn time_at(bytes: &[u8], from: usize) -> Option<(usize, usize)> {
    let mut start = from;
    while bytes.get(start).is_some_and(|byte| blank(*byte)) {
        start += 1;
    }
    let time = bytes.get(start..start + 5)?;
    let two = |a: u8, b: u8| {
        (a.is_ascii_digit() && b.is_ascii_digit()).then(|| (a - b'0') * 10 + b - b'0')
    };
    let fits = start > from
        && time[2] == b':'
        && two(time[0], time[1]).is_some_and(|hour| hour < 24)
        && two(time[3], time[4]).is_some_and(|minute| minute < 60)
        && bytes.get(start + 5).is_none_or(|byte| blank(*byte));
    fits.then_some((start, start + 5))
}

/// What the text of a task, after its box, says about when it is due (ADR 0036, ADR 0046):
/// `@YYYY-MM-DD` as a word of its own (white space or the text's edge on both sides), optionally
/// followed by a time, or the Obsidian Tasks form, the calendar emoji, an optional variation
/// selector, spaces or tabs and the date, followed by white space or the end. The date must exist
/// in the calendar; a date inside an inline code span does not count. With several dates the last
/// one counts, with several repeat words too; a repeat word without a date counts for nothing.
pub fn schedule(text: &str) -> Option<Schedule> {
    let bytes = text.as_bytes();
    let spans = code_spans(text);
    // The spans are in order and apart, so the one that could hold `at` is the last one before it.
    let in_code = |at: usize| {
        let before = spans.partition_point(|&(from, _)| from <= at);
        before > 0 && at < spans[before - 1].1
    };
    let date_at = |start: usize| -> Option<&str> {
        let date = text.get(start..start + 10)?;
        let after = bytes.get(start + 10);
        (valid_date(date.as_bytes()) && after.is_none_or(|byte| blank(*byte))).then_some(date)
    };
    let mut found: Option<Schedule> = None;
    let mut repeat = None;
    for (at, mark) in text.char_indices() {
        let (start, at_sign) = match mark {
            '@' if at == 0 || blank(bytes[at - 1]) => (at + 1, true),
            CALENDAR => {
                let mut start = at + mark.len_utf8();
                if text[start..].starts_with(VARIATION_SELECTOR) {
                    start += VARIATION_SELECTOR.len_utf8();
                }
                while bytes.get(start).is_some_and(|byte| blank(*byte)) {
                    start += 1;
                }
                (start, false)
            }
            _ => continue,
        };
        if in_code(at) {
            continue;
        }
        if at_sign {
            let word = text[start..].split([' ', '\t']).next().unwrap_or_default();
            if let Some(rule) = Rule::parse(word) {
                repeat = Some(((at, start + word.len()), rule));
                continue;
            }
        }
        if let Some(date) = date_at(start) {
            let time = at_sign.then(|| time_at(bytes, start + 10)).flatten();
            found = Some(Schedule {
                date: date.to_owned(),
                time: time.map(|(from, to)| text[from..to].to_owned()),
                date_at: start,
                range: (at, time.map_or(start + 10, |(_, to)| to)),
                repeat: None,
            });
        }
    }
    found.map(|found| Schedule { repeat, ..found })
}

/// The due date alone ([`schedule`]).
pub fn due_date(text: &str) -> Option<String> {
    schedule(text).map(|found| found.date)
}

/// Every task of `text`, ticked or not, in the order of the lines.
pub fn tasks(text: &str) -> Vec<Task> {
    let mut found = Vec::new();
    for (line, index, _) in lines_outside_code(text) {
        if let Some(mark) = task_mark(line) {
            let when = schedule(line.get(mark.inside + 2..).unwrap_or_default());
            found.push(Task {
                line: index,
                text: task_text(line, mark),
                done: mark.done,
                due: when.as_ref().map(|when| when.date.clone()),
                time: when.as_ref().and_then(|when| when.time.clone()),
                repeat: when.and_then(|when| when.repeat.map(|(_, rule)| rule)),
            });
        }
    }
    found
}

/// The tasks of `text` not ticked yet.
pub fn open_tasks(text: &str) -> Vec<Task> {
    tasks(text).into_iter().filter(|task| !task.done).collect()
}

/// Whether `text` holds a task not ticked yet: what [`open_tasks`] finds, without building the
/// list. The `has:tasks` filter of the searches asks it (ADR 0025), so a note counts there as it
/// counts in the list of open tasks.
pub fn has_open_task(text: &str) -> bool {
    lines_outside_code(text).any(|(line, _, _)| task_mark(line).is_some_and(|mark| !mark.done))
}

/// `text` with the task on line `line` (0-based) ticked (`done`) or not. A task already in that
/// state keeps its mark (`[X]` stays `[X]`); every other byte stays as it was, line endings too.
/// `None` when that line is no task outside a code block.
pub fn set_done(text: &str, line: usize, done: bool) -> Option<String> {
    let (start, mark) = lines_outside_code(text)
        .find(|&(_, index, _)| index == line)
        .and_then(|(content, _, start)| task_mark(content).map(|mark| (start, mark)))?;
    if mark.done == done {
        return Some(text.to_owned());
    }
    let at = start + mark.inside;
    let mut next = String::with_capacity(text.len());
    next.push_str(&text[..at]);
    next.push(if done { 'x' } else { ' ' });
    next.push_str(&text[at + 1..]);
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_lines(text: &str) -> Vec<(usize, String)> {
        open_tasks(text)
            .into_iter()
            .map(|task| (task.line, task.text))
            .collect()
    }

    #[test]
    fn finds_open_tasks_of_every_marker() {
        let text = "# List\n- [ ] dash\n* [ ] star\n+ [ ] plus\n1. [ ] number\n2) [ ] paren\n";
        assert_eq!(
            open_lines(text),
            vec![
                (1, "dash".to_owned()),
                (2, "star".to_owned()),
                (3, "plus".to_owned()),
                (4, "number".to_owned()),
                (5, "paren".to_owned()),
            ]
        );
    }

    #[test]
    fn ticked_tasks_are_not_open() {
        let text = "- [x] small\n- [X] large\n- [ ] still\n";
        assert_eq!(open_lines(text), vec![(2, "still".to_owned())]);
        assert_eq!(tasks(text).iter().filter(|task| task.done).count(), 2);
    }

    #[test]
    fn indentation_counts_with_spaces_and_tabs() {
        let text = "- [ ] top\n  - [ ] two spaces\n\t- [ ] tab\n        - [ ] deep\n";
        assert_eq!(
            open_lines(text)
                .into_iter()
                .map(|(line, _)| line)
                .collect::<Vec<_>>(),
            vec![0, 1, 2, 3]
        );
    }

    #[test]
    fn code_blocks_hold_no_tasks() {
        let text = "```\n- [ ] in code\n```\n- [ ] after\n~~~~\n- [ ] tilde\n~~~\n- [ ] still code\n~~~~\n- [ ] out\n";
        assert_eq!(
            open_lines(text),
            vec![(3, "after".to_owned()), (9, "out".to_owned())]
        );
    }

    #[test]
    fn an_unclosed_fence_runs_to_the_end() {
        assert!(open_tasks("```rust\n- [ ] never\n").is_empty());
        // A backtick fence does not close a tilde fence.
        assert!(open_tasks("~~~\n```\n- [ ] never\n").is_empty());
    }

    #[test]
    fn lookalikes_are_no_tasks() {
        for line in [
            "[ ] no marker",
            "-[ ] no space",
            "- [ ]x glued",
            "- [y] other mark",
            "- [] empty",
            "a. [ ] letter",
            "- text [ ] later",
            "> - [ ] quoted",
        ] {
            assert!(open_tasks(line).is_empty(), "{line}");
        }
        // A box at the end of the line is a task without text.
        assert_eq!(open_lines("- [ ]"), vec![(0, String::new())]);
    }

    #[test]
    fn a_task_shows_an_image_as_its_alternative_text() {
        let link = format!("![plan](assets/{}.png)", "a3f0".repeat(16));
        let found = open_tasks(&format!("- [ ] look at {link}\n- [ ] {link}{link}"));
        assert_eq!(found[0].text, "look at plan");
        assert_eq!(found[1].text, "planplan");
    }

    #[test]
    fn task_text_is_trimmed_and_cut() {
        let long = "a".repeat(MAX_TASK_CHARS + 50);
        let text = format!("- [ ]   spaced   \n- [ ] {long}\n");
        let found = open_tasks(&text);
        assert_eq!(found[0].text, "spaced");
        assert_eq!(found[1].text.chars().count(), MAX_TASK_CHARS);
    }

    #[test]
    fn multibyte_text_is_kept_whole() {
        let found = open_tasks("- [ ] Äpfel kaufen 🍎\n");
        assert_eq!(found[0].text, "Äpfel kaufen 🍎");
    }

    /// `has:tasks` and the list of open tasks never disagree about a note.
    #[test]
    fn has_open_task_agrees_with_the_open_tasks() {
        for text in [
            "",
            "plain text",
            "- [ ] open",
            "- [x] done\n- [X] done too\n",
            "- [x] done\n  1) [ ] open later\n",
            "```\n- [ ] in code\n```\n",
            "```\n- [ ] in code\n```\n- [x] after\n",
            "~~~~\n- [ ] tilde\n~~~\n- [ ] still code\n~~~~\n- [ ] out\n",
            "- [ ]x glued\n> - [ ] quoted\n- [] empty\n",
            "- [ ]",
            "a\r\n- [ ] crlf\r\n",
            "```rust\n- [ ] never\n",
        ] {
            assert_eq!(
                has_open_task(text),
                !open_tasks(text).is_empty(),
                "{text:?}"
            );
        }
        assert!(has_open_task("- [x] a\n- [ ] b"));
        assert!(!has_open_task("- [x] a"));
    }

    #[test]
    fn set_done_ticks_only_that_line() {
        let text = "- [ ] one\n- [ ] two\n";
        assert_eq!(
            set_done(text, 1, true).as_deref(),
            Some("- [ ] one\n- [x] two\n")
        );
        assert_eq!(
            set_done("- [X] one", 0, false).as_deref(),
            Some("- [ ] one")
        );
    }

    #[test]
    fn set_done_keeps_crlf_and_the_rest_of_the_line() {
        let text = "# T\r\n  * [ ] keep **this**\r\nend";
        assert_eq!(
            set_done(text, 1, true).as_deref(),
            Some("# T\r\n  * [x] keep **this**\r\nend")
        );
    }

    #[test]
    fn set_done_in_the_same_state_changes_nothing() {
        assert_eq!(
            set_done("- [X] done", 0, true).as_deref(),
            Some("- [X] done")
        );
        assert_eq!(
            set_done("- [ ] open", 0, false).as_deref(),
            Some("- [ ] open")
        );
    }

    #[test]
    fn set_done_refuses_lines_that_are_no_task() {
        let text = "plain\n```\n- [ ] code\n```\n- [ ] real\n";
        assert_eq!(set_done(text, 0, true), None);
        assert_eq!(set_done(text, 2, true), None);
        assert_eq!(set_done(text, 99, true), None);
        assert!(set_done(text, 4, true).is_some());
    }

    #[test]
    fn line_numbers_count_lines_inside_code_blocks() {
        let text = "```\nx\n```\n- [ ] four";
        assert_eq!(open_lines(text), vec![(3, "four".to_owned())]);
        assert_eq!(
            set_done(text, 3, true).as_deref(),
            Some("```\nx\n```\n- [x] four")
        );
    }

    #[derive(serde::Deserialize)]
    struct DueCase {
        line: String,
        due: Option<String>,
    }

    #[derive(serde::Deserialize)]
    struct DueCases {
        lines: Vec<DueCase>,
    }

    /// The cases the editor's tests read as well (`src/dueDates.test.ts`).
    #[test]
    fn due_dates_follow_the_shared_cases() {
        let cases: DueCases =
            serde_json::from_str(include_str!("../../../src/dueDates.cases.json")).unwrap();
        assert!(cases.lines.len() > 40);
        for case in cases.lines {
            let found = tasks(&case.line);
            assert_eq!(
                found.first().and_then(|task| task.due.clone()),
                case.due,
                "{}",
                case.line
            );
        }
    }

    #[test]
    fn a_due_date_comes_with_ticked_and_open_tasks() {
        let text = "- [ ] open @2026-12-24\r\n- [x] done @2026-12-25\r\n- [ ] none\r\n";
        let found = tasks(text);
        assert_eq!(found[0].due.as_deref(), Some("2026-12-24"));
        assert_eq!(found[1].due.as_deref(), Some("2026-12-25"));
        assert_eq!(found[2].due, None);
        assert_eq!(open_tasks(text).len(), 2);
    }

    #[test]
    fn a_date_beyond_the_cut_text_still_counts() {
        let long = "a".repeat(MAX_TASK_CHARS + 50);
        let found = open_tasks(&format!("- [ ] {long} @2026-12-24\n"));
        assert_eq!(found[0].text.chars().count(), MAX_TASK_CHARS);
        assert_eq!(found[0].due.as_deref(), Some("2026-12-24"));
    }

    #[test]
    fn dates_in_code_blocks_and_plain_lines_count_for_nothing() {
        let text =
            "```\n- [ ] in code @2026-12-24\n```\nplain @2026-12-24\n- [ ] real @2026-12-25\n";
        let found = open_tasks(text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].due.as_deref(), Some("2026-12-25"));
    }

    #[test]
    fn ticking_leaves_the_date_standing() {
        let text = "- [ ] send @2026-12-24\n";
        assert_eq!(
            set_done(text, 0, true).as_deref(),
            Some("- [x] send @2026-12-24\n")
        );
    }

    #[test]
    fn a_long_line_of_backticks_stays_cheap() {
        let line = format!("- [ ] {} @2026-12-24", "`a``b```c".repeat(20_000));
        assert_eq!(tasks(&line).len(), 1);
    }
}

#[cfg(test)]
mod fence_tests {
    use super::fence;

    #[test]
    fn a_backtick_fence_holds_no_backtick_after_it() {
        assert_eq!(fence("```npm i```"), None);
        assert_eq!(fence("```sh"), Some((b'`', 3)));
        assert_eq!(fence("~~~ a`b"), Some((b'~', 3)));
    }
}
