//! Text logic of a note: checklists, the excerpt for the list, captured text, the formatting
//! toggles and the lines of a card. Ported from `src/noteText.ts`, whose regular expressions are
//! written out here as small parsers; each one names the expression it stands for. Positions are
//! UTF-16 code units (see [`super`]).

use super::unicode_class::{is_letter, is_mark, is_number};
use super::{collapse_spaces, js_space, js_trim, js_trim_end, line_terminator, split_lines, utf16};

/// The rest of `text` after its leading whitespace (`^\s*`).
fn skip_spaces(text: &str) -> &str {
    text.trim_start_matches(js_space)
}

/// `\s+` at the start of `text`: the rest after at least one whitespace, else `None`.
fn skip_some_spaces(text: &str) -> Option<&str> {
    let rest = skip_spaces(text);
    (rest.len() < text.len()).then_some(rest)
}

/// `[-*+]|\d+[.)]` at the start of `text`: the marker and the rest.
fn list_marker(text: &str) -> Option<(&str, &str)> {
    if text.starts_with(['-', '*', '+']) {
        return Some(text.split_at(1));
    }
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && text[digits..].starts_with(['.', ')']) {
        return Some(text.split_at(digits + 1));
    }
    None
}

/// `\[[ xX]\]` at the start of `text`: the mark and the rest.
fn task_box(text: &str) -> Option<(char, &str)> {
    let mut chars = text.chars();
    if chars.next() != Some('[') {
        return None;
    }
    let mark = chars.next().filter(|c| matches!(c, ' ' | 'x' | 'X'))?;
    let rest = chars.as_str().strip_prefix(']')?;
    Some((mark, rest))
}

/// A match of `TASK_LINE`, `^(\s*(?:[-*+]|\d+[.)])\s+)\[([ xX])\](?=\s|$)`.
struct TaskMatch {
    /// Bytes of group 1: everything before the box.
    before: usize,
    mark: char,
    /// Bytes of the whole match, up to and with the closing `]`.
    end: usize,
}

fn task_match(line: &str) -> Option<TaskMatch> {
    let (_, rest) = list_marker(skip_spaces(line))?;
    let rest = skip_some_spaces(rest)?;
    let before = line.len() - rest.len();
    let (mark, after) = task_box(rest)?;
    if !after.is_empty() && !after.starts_with(js_space) {
        return None;
    }
    Some(TaskMatch {
        before,
        mark,
        end: line.len() - after.len(),
    })
}

/// A fence that opens or closes a code block, `^\s*(`{3,}|~{3,})`: its character and length.
pub(crate) fn fence_marker(line: &str) -> Option<(char, usize)> {
    let rest = skip_spaces(line);
    let first = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let count = rest.chars().take_while(|&c| c == first).count();
    (count >= 3).then_some((first, count))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChecklistProgress {
    pub done: usize,
    pub total: usize,
}

/// Ticked and all task items, outside fenced code blocks.
pub fn checklist_progress(text: &str) -> ChecklistProgress {
    let mut progress = ChecklistProgress::default();
    for_each_line(text, |line, _| {
        if let Some(task) = task_match(line) {
            progress.total += 1;
            if task.mark != ' ' {
                progress.done += 1;
            }
        }
    });
    progress
}

/// The text as the editor holds it: only `\n` line ends, `\r\n` and a lone `\r` become `\n`.
/// A position taken from the raw text would otherwise point past the end of the editor's text.
pub fn editor_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Calls `visit` for each line outside fenced code blocks (``` or ~~~), with its 0-based index.
fn for_each_line(text: &str, mut visit: impl FnMut(&str, usize)) {
    let mut fence: Option<(char, usize)> = None;
    for (index, line) in split_lines(text).into_iter().enumerate() {
        if let Some(marker) = fence_marker(line) {
            fence = match fence {
                None => Some(marker),
                Some(open) if marker.0 == open.0 && marker.1 >= open.1 => None,
                open => open,
            };
            continue;
        }
        if fence.is_none() {
            visit(line, index);
        }
    }
}

/// Is line `index` (0-based) a task item outside a code block?
pub fn is_task_line(text: &str, index: usize) -> bool {
    let mut found = false;
    for_each_line(text, |line, at| {
        if at == index && task_match(line).is_some() {
            found = true;
        }
    });
    found
}

/// The byte range of line `index` as `split(/\r?\n/)` cuts it, without its line end.
fn line_range(text: &str, index: usize) -> Option<(usize, usize)> {
    let mut start = 0;
    for (at, line) in split_lines(text).into_iter().enumerate() {
        if at == index {
            return Some((start, start + line.len()));
        }
        start += line.len();
        start += if text[start..].starts_with("\r\n") {
            2
        } else {
            1
        };
    }
    None
}

/// Ticks or unticks the task on line `index` (0-based). Other lines, line endings and the rest of
/// the line stay untouched; a line that is no task returns the text unchanged.
pub fn toggle_task_at_line(text: &str, index: usize) -> String {
    if !is_task_line(text, index) {
        return text.to_owned();
    }
    let Some((start, end)) = line_range(text, index) else {
        return text.to_owned();
    };
    let line = &text[start..end];
    let Some(task) = task_match(line) else {
        return text.to_owned();
    };
    let boxed = if task.mark == ' ' { "[x]" } else { "[ ]" };
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..start]);
    out.push_str(&line[..task.before]);
    out.push_str(boxed);
    out.push_str(&line[task.end..]);
    out.push_str(&text[end..]);
    out
}

/// UTF-16 position in `line` of the character inside `[ ]`, or `None` if it is no task line.
pub fn task_mark_offset(line: &str) -> Option<usize> {
    task_match(line).map(|task| utf16::len(&line[..task.before]) + 1)
}

/// Any list item, bullet or numbered, with or without a task box: `^\s*(?:[-*+]|\d+[.)])(?:\s|$)`.
pub fn is_list_line(line: &str) -> bool {
    list_marker(skip_spaces(line))
        .is_some_and(|(_, rest)| rest.is_empty() || rest.starts_with(js_space))
}

/// Drops the leading Markdown marks of a line as the excerpt and the automatic title do:
/// `^\s*(?:#{1,6}\s+|>\s*|[-*+]\s+(?:\[[ xX]\]\s+)?|\d+[.)]\s+)*`.
pub(crate) fn strip_line_marks(line: &str) -> &str {
    let mut rest = skip_spaces(line);
    loop {
        let hashes = rest.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) {
            if let Some(next) = skip_some_spaces(&rest[hashes..]) {
                rest = next;
                continue;
            }
        }
        if let Some(next) = rest.strip_prefix('>') {
            rest = skip_spaces(next);
            continue;
        }
        if let Some((marker, next)) = list_marker(rest) {
            if let Some(next) = skip_some_spaces(next) {
                if marker.len() == 1 && !marker.starts_with(|c: char| c.is_ascii_digit()) {
                    rest = task_box(next)
                        .and_then(|(_, after)| skip_some_spaces(after))
                        .unwrap_or(next);
                } else {
                    rest = next;
                }
                continue;
            }
        }
        return rest;
    }
}

/// Whether the whole of `text` is one of `set`, at least one character: `^[...]+$`.
fn only_of(text: &str, set: &[char]) -> bool {
    !text.is_empty() && text.chars().all(|c| set.contains(&c))
}

/// A run of underscores stays between two letters or digits, where it belongs to the word
/// (archived_at), and goes at a word's edge, where it is an emphasis marker (CommonMark). Before
/// the run a mark counts too, so a letter written with a combining accent ends a word.
fn keep_intraword_underscores(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find('_') {
        out.push_str(&rest[..start]);
        let run = rest[start..].bytes().take_while(|&b| b == b'_').count();
        let before = out.chars().next_back();
        let after = rest[start + run..].chars().next();
        let in_word = before.is_some_and(|c| is_letter(c) || is_number(c) || is_mark(c))
            && after.is_some_and(|c| is_letter(c) || is_number(c));
        if in_word {
            out.push_str(&rest[start..start + run]);
        }
        rest = &rest[start + run..];
    }
    out.push_str(rest);
    out
}

/// Longest excerpt below the title in the list, in characters.
pub const EXCERPT_LENGTH: usize = 120;

/// Between two lines of the excerpt when one of them is a list item or a checklist entry.
pub const EXCERPT_ITEM_SEPARATOR: &str = " · ";

/// `^(`{3,}|~{3,}).*$`: a fence line, as long as no line terminator follows.
fn is_fence_line(text: &str) -> bool {
    let first = text.chars().next().filter(|c| matches!(c, '`' | '~'));
    first.is_some_and(|first| {
        text.chars().take_while(|&c| c == first).count() >= 3 && !text.chars().any(line_terminator)
    })
}

/// `text` shortened to `max` characters: the first `max - 1`, trailing whitespace off, and "…".
pub(crate) fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let head: String = text.chars().take(max - 1).collect();
    format!("{}…", js_trim_end(&head))
}

/// Preview text for the list: the content without the first line that names the note, without
/// Markdown characters, whitespace collapsed, at most [`EXCERPT_LENGTH`] characters. List items
/// and checklist entries are set apart by [`EXCERPT_ITEM_SEPARATOR`], so a checklist does not read
/// as one long sentence; lines of prose run on with a space.
pub fn note_excerpt(text: &str, title: &str) -> String {
    let mut lines: Vec<(bool, String)> = split_lines(text)
        .into_iter()
        .map(|raw| {
            let stripped = strip_line_marks(raw);
            let stripped = if is_fence_line(stripped) {
                ""
            } else {
                stripped
            };
            let unmarked: String = stripped
                .chars()
                .filter(|c| !matches!(c, '*' | '`' | '~'))
                .collect();
            let words = keep_intraword_underscores(&unmarked);
            (
                is_list_line(raw),
                js_trim(&collapse_spaces(&words)).to_owned(),
            )
        })
        .filter(|(_, line)| !line.is_empty() && !only_of(line, &['-', '=', '#', '>', '|']))
        .collect();
    if lines
        .first()
        .is_some_and(|(_, first)| first.to_lowercase() == js_trim(title).to_lowercase())
    {
        lines.remove(0);
    }
    let mut joined = String::new();
    for (index, (item, line)) in lines.iter().enumerate() {
        if index > 0 {
            let before_item = lines[index - 1].0;
            joined.push_str(if *item || before_item {
                EXCERPT_ITEM_SEPARATOR
            } else {
                " "
            });
        }
        joined.push_str(line);
    }
    shorten(&joined, EXCERPT_LENGTH)
}

/// A code fence that does not occur in `text`, so the captured output cannot end it early.
fn fence_for(text: &str) -> String {
    let mut fence = String::from("```");
    while text.contains(&fence) {
        fence.push('`');
    }
    fence
}

/// C0 and C1 controls, DEL, line and paragraph separators.
fn heading_breaker(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2028}' | '\u{2029}')
}

/// A session title as plain text inside the italic heading: the program sets the title (OSC 0
/// and 2), so control characters and line breaks become spaces and Markdown characters are
/// escaped. Otherwise a title could end the heading or add lines to the note.
fn heading_text(source: &str) -> String {
    let spaced: String = source
        .chars()
        .map(|c| if heading_breaker(c) { ' ' } else { c })
        .collect();
    let mut out = String::new();
    for c in js_trim(&collapse_spaces(&spaced)).chars() {
        if matches!(c, '\\' | '_' | '*' | '`' | '[' | ']') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The default heading of a capture: "14:32 · Claude Code".
pub fn capture_heading(stamp: &str, label: &str) -> String {
    format!("{stamp} · {label}")
}

/// Adds terminal output at the end of a note: a line with time and source, then the text as a
/// code block (spacing and symbols of terminal output stay as they are). `existing` may be empty.
pub fn append_capture(existing: &str, captured: &str, stamp: &str, source: &str) -> String {
    append_capture_with(existing, captured, stamp, source, capture_heading)
}

/// [`append_capture`] with the heading worded by `compose(stamp, label)`.
pub fn append_capture_with(
    existing: &str,
    captured: &str,
    stamp: &str,
    source: &str,
    compose: impl Fn(&str, &str) -> String,
) -> String {
    let normalized = editor_text(captured);
    let body = js_trim_end(&normalized);
    let fence = fence_for(body);
    let label = heading_text(source);
    let heading = if label.is_empty() {
        format!("_{stamp}_")
    } else {
        format!("_{}_", compose(stamp, &label))
    };
    let block = format!("{heading}\n\n{fence}\n{body}\n{fence}\n");
    let trimmed = js_trim_end(existing);
    if trimmed.is_empty() {
        block
    } else {
        format!("{trimmed}\n\n{block}")
    }
}

/// A selection in UTF-16 positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

/// Replace `from..to` (UTF-16 positions) with `insert`, then select `selection`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub from: usize,
    pub to: usize,
    pub insert: String,
    pub selection: Selection,
}

/// Wraps the selection `from..to` (UTF-16 positions) in `mark` (`**`, `*`, `~~`) or removes the
/// mark when it already surrounds it. Without a selection the marks are inserted with the cursor
/// between them. `from <= to`, as RichEdit's `CHARRANGE` and CodeMirror's ranges give them.
pub fn toggle_wrap(text: &str, from: usize, to: usize, mark: &str) -> TextEdit {
    let width = utf16::len(mark);
    let before = utf16::slice(text, from.saturating_sub(width), from);
    let after = utf16::slice(text, to, to + width);
    let inner = utf16::slice(text, from, to);
    if before == mark && after == mark {
        return TextEdit {
            from: from - width,
            to: to + width,
            insert: inner.to_owned(),
            selection: Selection {
                anchor: from - width,
                head: to.saturating_sub(width),
            },
        };
    }
    if utf16::len(inner) >= 2 * width && inner.starts_with(mark) && inner.ends_with(mark) {
        let stripped = &inner[mark.len()..inner.len() - mark.len()];
        return TextEdit {
            from,
            to,
            insert: stripped.to_owned(),
            selection: Selection {
                anchor: from,
                head: from + utf16::len(stripped),
            },
        };
    }
    TextEdit {
        from,
        to,
        insert: format!("{mark}{inner}{mark}"),
        selection: Selection {
            anchor: from + width,
            head: to + width,
        },
    }
}

/// What [`toggle_line_prefix`] puts in front of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinePrefix {
    /// `- `
    Bullet,
    /// `- [ ] `
    Task,
}

/// `^\s*[-*+]\s+\[[ xX]\]\s`: a bullet with a task box.
fn has_task_prefix(line: &str) -> bool {
    let rest = skip_spaces(line);
    rest.starts_with(['-', '*', '+'])
        && skip_some_spaces(&rest[1..])
            .and_then(task_box)
            .is_some_and(|(_, after)| after.starts_with(js_space))
}

/// `^\s*[-*+]\s+(?!\[[ xX]\]\s)`: a bullet without a task box. With two or more spaces after the
/// marker the expression backtracks to one space and matches, so only a single space followed by
/// a box makes it a task.
fn has_bullet_prefix(line: &str) -> bool {
    let rest = skip_spaces(line);
    if !rest.starts_with(['-', '*', '+']) {
        return false;
    }
    let spaced = &rest[1..];
    let Some(after) = skip_some_spaces(spaced) else {
        return false;
    };
    let spaces = spaced[..spaced.len() - after.len()].chars().count();
    let boxed = task_box(after).is_some_and(|(_, next)| next.starts_with(js_space));
    spaces >= 2 || !boxed
}

/// `^(\s*)(?:[-*+]\s+(?:\[[ xX]\]\s+)?)?`: the indentation and the length of the whole match.
fn list_prefix(line: &str) -> (&str, usize) {
    let rest = skip_spaces(line);
    let indent = &line[..line.len() - rest.len()];
    let mut end = indent.len();
    if rest.starts_with(['-', '*', '+']) {
        if let Some(after) = skip_some_spaces(&rest[1..]) {
            let after = task_box(after)
                .and_then(|(_, next)| skip_some_spaces(next))
                .unwrap_or(after);
            end = line.len() - after.len();
        }
    }
    (indent, end)
}

/// Turns the lines into bullets (`- `) or checklist items (`- [ ] `), or removes that prefix when
/// every line already has it. Returns the new lines.
pub fn toggle_line_prefix<S: AsRef<str>>(lines: &[S], kind: LinePrefix) -> Vec<String> {
    let has = |line: &str| match kind {
        LinePrefix::Task => has_task_prefix(line),
        LinePrefix::Bullet => has_bullet_prefix(line),
    };
    let prefix = match kind {
        LinePrefix::Task => "- [ ] ",
        LinePrefix::Bullet => "- ",
    };
    let remove = lines.iter().all(|line| has(line.as_ref()));
    lines
        .iter()
        .map(|line| {
            let line = line.as_ref();
            let (indent, end) = list_prefix(line);
            let rest = &line[end..];
            if remove {
                format!("{indent}{rest}")
            } else {
                format!("{indent}{prefix}{rest}")
            }
        })
        .collect()
}

/// Most lines a card of the "paper" look shows; the rest fades out under them.
pub const CARD_LINES: usize = 8;

/// One line of a card's content, as the "paper" look draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardLine {
    Heading {
        text: String,
    },
    Text {
        text: String,
    },
    /// `marker` is the number of a numbered item ("1."), else "•".
    Bullet {
        text: String,
        marker: String,
    },
    /// `line` is the 0-based line in the note's text, `source` that line as it was read.
    Task {
        text: String,
        done: bool,
        line: usize,
        source: String,
    },
}

/// Markdown marks off a line's text, as the excerpt does.
fn plain_text(text: &str) -> String {
    let unmarked: String = text
        .chars()
        .filter(|c| !matches!(c, '*' | '_' | '`' | '~'))
        .collect();
    js_trim(&collapse_spaces(&unmarked)).to_owned()
}

/// `\s+(.*)$` after a marker: the rest after the whitespace, when no line terminator follows.
fn spaced_rest(text: &str) -> Option<&str> {
    skip_some_spaces(text).filter(|rest| !rest.chars().any(line_terminator))
}

/// `^\s*#{1,6}\s+(.*)$`: the heading's text.
fn heading_line(line: &str) -> Option<&str> {
    let rest = skip_spaces(line);
    let hashes = rest.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    spaced_rest(&rest[hashes..])
}

/// `^\s*([-*+]|\d+[.)])\s+(.*)$`: the marker and the item's text.
fn bullet_line(line: &str) -> Option<(&str, &str)> {
    let (marker, rest) = list_marker(skip_spaces(line))?;
    Some((marker, spaced_rest(rest)?))
}

/// The first lines of a note for its card: headings, list items and checklist items (which can be
/// ticked on the card) and prose, without the first line when it is the title, without fenced code
/// and blank lines, at most `max` lines. Each task keeps its line and its text as read, so a tick
/// can check that the line is still the same before it writes.
pub fn card_lines(text: &str, title: &str, max: usize) -> Vec<CardLine> {
    let title = js_trim(title).to_lowercase();
    let mut result = Vec::new();
    let mut first = true;
    for_each_line(text, |source, line| {
        if result.len() >= max || js_trim(source).is_empty() {
            return;
        }
        let is_first = first;
        first = false;
        if let Some(task) = task_match(source) {
            result.push(CardLine::Task {
                text: plain_text(&source[task.end..]),
                done: task.mark != ' ',
                line,
                source: source.to_owned(),
            });
            return;
        }
        if let Some(heading) = heading_line(source) {
            let value = plain_text(heading);
            if is_first && value.to_lowercase() == title {
                return;
            }
            if !value.is_empty() {
                result.push(CardLine::Heading { text: value });
            }
            return;
        }
        if let Some((marker, item)) = bullet_line(source) {
            let marker = if marker.starts_with(|c: char| c.is_ascii_digit()) {
                marker.to_owned()
            } else {
                "•".to_owned()
            };
            result.push(CardLine::Bullet {
                text: plain_text(item),
                marker,
            });
            return;
        }
        let rest = skip_spaces(source);
        let unquoted = rest.strip_prefix('>').map_or(source, skip_spaces);
        let value = plain_text(unquoted);
        if value.is_empty() || only_of(&value, &['-', '=', '#', '>', '|']) {
            return;
        }
        if is_first && value.to_lowercase() == title {
            return;
        }
        result.push(CardLine::Text { text: value });
    });
    result
}

#[cfg(test)]
mod tests {
    //! The cases of `src/noteText.test.ts`, one test per `it`, same inputs and expectations.
    use super::*;

    const TEXT: &str = "# Plan\n- [x] one\n- [ ] two\n  * [X] nested\n1. [ ] numbered\n- [] no\n";

    fn progress(done: usize, total: usize) -> ChecklistProgress {
        ChecklistProgress { done, total }
    }

    // noteText.test.ts, "checklists": "counts ticked and all tasks".
    #[test]
    fn counts_ticked_and_all_tasks() {
        assert_eq!(checklist_progress(TEXT), progress(2, 4));
        assert_eq!(checklist_progress("nothing"), progress(0, 0));
    }

    // "ignores tasks inside code blocks".
    #[test]
    fn ignores_tasks_inside_code_blocks() {
        assert_eq!(
            checklist_progress("```\n- [ ] code\n```\n- [ ] real\n~~~\n- [x] x\n~~~"),
            progress(0, 1)
        );
    }

    // "toggles exactly the given line and keeps line endings".
    #[test]
    fn toggles_exactly_the_given_line_and_keeps_line_endings() {
        assert_eq!(
            toggle_task_at_line(TEXT, 2),
            TEXT.replace("- [ ] two", "- [x] two")
        );
        assert_eq!(
            toggle_task_at_line(TEXT, 1),
            TEXT.replace("- [x] one", "- [ ] one")
        );
        assert_eq!(
            toggle_task_at_line("a\r\n- [ ] b\r\n", 1),
            "a\r\n- [x] b\r\n"
        );
        assert_eq!(toggle_task_at_line(TEXT, 0), TEXT);
        assert_eq!(toggle_task_at_line(TEXT, 99), TEXT);
        assert_eq!(
            toggle_task_at_line("```\n- [ ] c\n```", 1),
            "```\n- [ ] c\n```"
        );
    }

    // "finds task lines and the box position".
    #[test]
    fn finds_task_lines_and_the_box_position() {
        assert!(is_task_line(TEXT, 3));
        assert!(!is_task_line(TEXT, 5));
        assert_eq!(task_mark_offset("  - [ ] x"), Some(5));
        assert_eq!(task_mark_offset("- x"), None);
    }

    // "recognizes list items".
    #[test]
    fn recognizes_list_items() {
        assert!(is_list_line("- a"));
        assert!(is_list_line("  12. a"));
        assert!(!is_list_line("-a"));
        assert!(!is_list_line("text"));
    }

    // "noteExcerpt": "skips the title line and Markdown characters".
    #[test]
    fn excerpt_skips_the_title_line_and_markdown_characters() {
        assert_eq!(
            note_excerpt("# Plan\n\n- [ ] write **tests**\n> quote", "Plan"),
            "write tests · quote"
        );
        assert_eq!(note_excerpt("Plan", "Plan"), "");
    }

    // "keeps underscores inside words and drops emphasis underscores".
    #[test]
    fn excerpt_keeps_underscores_inside_words_and_drops_emphasis_underscores() {
        assert_eq!(
            note_excerpt("x\nAdd archived_at to __orders__ and _users_", "x"),
            "Add archived_at to orders and users"
        );
        assert_eq!(
            note_excerpt("x\nsnake_case_name, 2_000 and MAX__LEN", "x"),
            "snake_case_name, 2_000 and MAX__LEN"
        );
        assert_eq!(
            note_excerpt("x\n_ foo_ _ ___ über_straße имя_файла 名前_値 𝐀_𝐁", "x"),
            "foo über_straße имя_файла 名前_値 𝐀_𝐁"
        );
        // A letter written with a combining accent (NFD) still ends the word before the underscore.
        assert_eq!(
            note_excerpt("x\nfiance\u{301}_list", "x"),
            "fiance\u{301}_list"
        );
    }

    // "sets list items and checklist entries apart, prose runs on".
    #[test]
    fn excerpt_sets_list_items_and_checklist_entries_apart_prose_runs_on() {
        assert_eq!(
            note_excerpt("Todo\n- [ ] milk\n- [x] bread\n* eggs\n1. butter", "Todo"),
            ["milk", "bread", "eggs", "butter"].join(EXCERPT_ITEM_SEPARATOR)
        );
        assert_eq!(
            note_excerpt("Log\nfirst line\nsecond line", "Log"),
            "first line second line"
        );
        assert_eq!(
            note_excerpt("Mix\nintro text\n- one\n- two\nafter", "Mix"),
            "intro text · one · two · after"
        );
    }

    // "shortens long text".
    #[test]
    fn excerpt_shortens_long_text() {
        let excerpt = note_excerpt(&format!("x\n{}", "word ".repeat(80)), "x");
        assert_eq!(excerpt.chars().count(), 120);
        assert!(excerpt.ends_with('…'));
    }

    // "appendCapture": "adds time, source and the output as a code block".
    #[test]
    fn capture_adds_time_source_and_the_output_as_a_code_block() {
        assert_eq!(
            append_capture("# Log\n\n", "error: x\r\n", "14:32", "Claude Code"),
            "# Log\n\n_14:32 · Claude Code_\n\n```\nerror: x\n```\n"
        );
        assert_eq!(
            append_capture("", "a", "9:01", ""),
            "_9:01_\n\n```\na\n```\n"
        );
    }

    // "lets the caller word the heading, with the source still escaped".
    #[test]
    fn capture_lets_the_caller_word_the_heading_with_the_source_still_escaped() {
        let from = |time: &str, label: &str| format!("Aus {label}, {time}");
        assert_eq!(
            append_capture_with("", "a", "26. Nov.", "my_shop", from),
            "_Aus my\\_shop, 26. Nov._\n\n```\na\n```\n"
        );
    }

    // "uses a longer fence when the output contains one".
    #[test]
    fn capture_uses_a_longer_fence_when_the_output_contains_one() {
        assert!(append_capture("", "```js\nx\n```", "1", "").contains("````\n```js"));
    }

    // "keeps the session title on one plain line in the heading".
    #[test]
    fn capture_keeps_the_session_title_on_one_plain_line_in_the_heading() {
        assert_eq!(
            append_capture("", "a", "9:01", "x_y *b* `c` [d](e)\n# Head\u{7}"),
            "_9:01 · x\\_y \\*b\\* \\`c\\` \\[d\\](e) # Head_\n\n```\na\n```\n"
        );
        assert_eq!(
            append_capture("", "a", "9:01", "\r\n\u{1b}\t"),
            "_9:01_\n\n```\na\n```\n"
        );
    }

    fn edit(from: usize, to: usize, insert: &str, anchor: usize, head: usize) -> TextEdit {
        TextEdit {
            from,
            to,
            insert: insert.to_owned(),
            selection: Selection { anchor, head },
        }
    }

    // "formatting toggles": "wraps the selection and unwraps it again".
    #[test]
    fn wraps_the_selection_and_unwraps_it_again() {
        let text = "ein Wort hier";
        assert_eq!(toggle_wrap(text, 4, 8, "**"), edit(4, 8, "**Wort**", 6, 10));
        let applied = "ein **Wort** hier";
        assert_eq!(toggle_wrap(applied, 6, 10, "**"), edit(4, 12, "Wort", 4, 8));
        // The whole marked word selected.
        assert_eq!(toggle_wrap(applied, 4, 12, "**").insert, "Wort");
        // Without a selection the cursor lands between the marks.
        assert_eq!(toggle_wrap("", 0, 0, "~~"), edit(0, 0, "~~~~", 2, 2));
    }

    // "turns lines into bullets or tasks and back".
    #[test]
    fn turns_lines_into_bullets_or_tasks_and_back() {
        use LinePrefix::{Bullet, Task};
        assert_eq!(
            toggle_line_prefix(&["Milch", "  Brot"], Bullet),
            ["- Milch", "  - Brot"]
        );
        assert_eq!(
            toggle_line_prefix(&["- Milch", "- Brot"], Bullet),
            ["Milch", "Brot"]
        );
        assert_eq!(toggle_line_prefix(&["- Milch"], Task), ["- [ ] Milch"]);
        assert_eq!(
            toggle_line_prefix(&["- [x] Milch", "- [ ] Brot"], Task),
            ["Milch", "Brot"]
        );
        assert_eq!(toggle_line_prefix(&["- [ ] Milch"], Bullet), ["- Milch"]);
        assert_eq!(
            toggle_line_prefix(&["Milch", "- Brot"], Bullet),
            ["- Milch", "- Brot"]
        );
    }

    // "finds the box of a task line".
    #[test]
    fn finds_the_box_of_a_task_line() {
        assert_eq!(task_mark_offset("- [ ] a"), Some(3));
        assert_eq!(task_mark_offset("  * [x] a"), Some(5));
        assert_eq!(task_mark_offset("1. [ ] a"), Some(4));
        assert_eq!(task_mark_offset("- a"), None);
    }

    // "editorText": "keeps only LF line ends, as the editor does, so the cursor fits the document".
    #[test]
    fn editor_text_keeps_only_lf_line_ends() {
        let raw = "# Plan\r\n- [ ] eins\r\n- [x] zwei\rdrei\n";
        let text = editor_text(raw);
        assert_eq!(text, "# Plan\n- [ ] eins\n- [x] zwei\ndrei\n");
        // raw.split(/\r\n?|\n/) has five parts.
        assert_eq!(text.split('\n').count(), 5);
        assert_eq!(editor_text("schon LF\n"), "schon LF\n");
    }

    fn task(text: &str, done: bool, line: usize, source: &str) -> CardLine {
        CardLine::Task {
            text: text.to_owned(),
            done,
            line,
            source: source.to_owned(),
        }
    }

    // "cardLines": "draws tasks with their line, lists, headings and prose, without the title line".
    #[test]
    fn card_draws_tasks_lists_headings_and_prose_without_the_title_line() {
        let text =
            "# Einkaufen\n\n- [x] **Milch**\n- [ ] Brot\n## Später\n1. Eins\n* Zwei\nText _hier_";
        assert_eq!(
            card_lines(text, "Einkaufen", CARD_LINES),
            [
                task("Milch", true, 2, "- [x] **Milch**"),
                task("Brot", false, 3, "- [ ] Brot"),
                CardLine::Heading {
                    text: "Später".into()
                },
                CardLine::Bullet {
                    text: "Eins".into(),
                    marker: "1.".into()
                },
                CardLine::Bullet {
                    text: "Zwei".into(),
                    marker: "•".into()
                },
                CardLine::Text {
                    text: "Text hier".into()
                },
            ]
        );
    }

    // "keeps a first line that is not the title, skips code and stops at the limit".
    #[test]
    fn card_keeps_a_first_line_that_is_not_the_title_skips_code_and_stops_at_the_limit() {
        let text = format!(
            "Erste Zeile\n```\n- [ ] kein Punkt\n```\n- [ ] echt\n{}",
            "x\n".repeat(20)
        );
        let lines = card_lines(&text, "Anders", 3);
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[0],
            CardLine::Text {
                text: "Erste Zeile".into()
            }
        );
        assert!(matches!(
            &lines[1],
            CardLine::Task { text, line: 4, .. } if text == "echt"
        ));
    }

    // Beyond the Vitest cases: the expressions' edges that the parsers above write out by hand.
    #[test]
    fn parsers_keep_the_edges_of_the_expressions() {
        // Seven hashes are no heading.
        assert_eq!(strip_line_marks("####### x"), "####### x");
        assert_eq!(strip_line_marks("> - [ ] a"), "a");
        // A box without a space after it stays.
        assert_eq!(strip_line_marks("- [x]y"), "[x]y");
        // Two spaces after the marker: the bullet expression backtracks and matches.
        assert!(has_bullet_prefix("-  [ ] x"));
        assert!(!has_bullet_prefix("- [ ] x"));
        // A UTF-16 position after a full-width space, which `\s` counts as whitespace.
        assert_eq!(task_mark_offset("\u{3000}- [ ] a"), Some(4));
        let wrapped = toggle_wrap("\u{1f44d}ab", 2, 4, "*");
        assert_eq!(wrapped, edit(2, 4, "*ab*", 3, 5));
    }
}
