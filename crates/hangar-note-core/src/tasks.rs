//! Task lines of a note (ADR 0016): finding the open ones and ticking one given line. Pure text
//! logic, no files; the service reads and writes the note through the store's versioned way.
//!
//! A task is what the editor draws as a checkbox (`src/noteText.ts`, `TASK_LINE`): a list marker
//! (`-`, `*`, `+` or a number with `.` or `)`), white space, then `[ ]`, `[x]` or `[X]` followed by
//! white space or the end of the line, at any indentation. Lines inside fenced code blocks
//! (```` ``` ```` or `~~~`, closed by a fence of the same character at least as long) are never
//! tasks, exactly as the editor's checklist progress counts them. Lines end at `\n`; a `\r` before
//! it belongs to the line ending and is kept as it was.

/// Longest task text handed to a window, in characters; the note keeps the whole line.
pub const MAX_TASK_CHARS: usize = 300;

/// One task line of a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// The 0-based line in the note's text.
    pub line: usize,
    /// The text after the box, trimmed, at most [`MAX_TASK_CHARS`] characters.
    pub text: String,
    pub done: bool,
}

/// Where a task line's box is: the byte offset of the character inside `[ ]` and its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TaskMark {
    inside: usize,
    done: bool,
}

/// The box of a task line, `None` for any other line.
fn task_mark(line: &str) -> Option<TaskMark> {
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
fn fence(line: &str) -> Option<(u8, usize)> {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let first = *rest.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let length = rest.bytes().take_while(|b| *b == first).count();
    (length >= 3).then_some((first, length))
}

/// Calls `visit` with each line outside fenced code blocks, its 0-based index and its byte offset
/// in `text`; the line comes without its `\n` and without a `\r` before it.
fn for_each_line(text: &str, mut visit: impl FnMut(&str, usize, usize)) {
    let mut open: Option<(u8, usize)> = None;
    let mut offset = 0;
    for (index, raw) in text.split('\n').enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let start = offset;
        offset += raw.len() + 1;
        if let Some((kind, length)) = fence(line) {
            match open {
                None => open = Some((kind, length)),
                Some((was, at_least)) if kind == was && length >= at_least => open = None,
                Some(_) => {}
            }
            continue;
        }
        if open.is_none() {
            visit(line, index, start);
        }
    }
}

/// The text after the box, cut for a window.
fn task_text(line: &str, mark: TaskMark) -> String {
    line.get(mark.inside + 2..)
        .unwrap_or_default()
        .trim()
        .chars()
        .take(MAX_TASK_CHARS)
        .collect()
}

/// Every task of `text`, ticked or not, in the order of the lines.
pub fn tasks(text: &str) -> Vec<Task> {
    let mut found = Vec::new();
    for_each_line(text, |line, index, _| {
        if let Some(mark) = task_mark(line) {
            found.push(Task {
                line: index,
                text: task_text(line, mark),
                done: mark.done,
            });
        }
    });
    found
}

/// The tasks of `text` not ticked yet.
pub fn open_tasks(text: &str) -> Vec<Task> {
    tasks(text).into_iter().filter(|task| !task.done).collect()
}

/// `text` with the task on line `line` (0-based) ticked (`done`) or not. A task already in that
/// state keeps its mark (`[X]` stays `[X]`); every other byte stays as it was, line endings too.
/// `None` when that line is no task outside a code block.
pub fn set_done(text: &str, line: usize, done: bool) -> Option<String> {
    let mut found: Option<(usize, TaskMark)> = None;
    for_each_line(text, |content, index, start| {
        if index == line {
            found = task_mark(content).map(|mark| (start, mark));
        }
    });
    let (start, mark) = found?;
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
}
