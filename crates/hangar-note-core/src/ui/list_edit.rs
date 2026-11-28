//! The list keys of the editor: Enter continues a list, a checklist or a quote, Backspace right
//! after such a prefix takes it away, Tab and Shift+Tab indent list lines. Ported from
//! `@codemirror/lang-markdown` 6.5.2 (`insertNewlineContinueMarkup`, `deleteMarkupBackward`) and
//! `@codemirror/commands` (`indentMore`, `indentLess`), which the Tauri editor binds
//! (`src/editor.ts:287-303`, `:405-410`).
//!
//! CodeMirror reads the prefixes from its syntax tree; this port reads them from the lines, which
//! gives the same result for what notes hold: bullets, checklists, numbered lists and quotes,
//! nested by indentation. Two simplifications, both on purpose: a line without a marker of its own
//! (the second paragraph of a list item) continues as plain text, and an indented code block is
//! not told apart from an indented list.
//!
//! Positions are UTF-16 code units, the text has LF line ends (see [`super`]). Every function
//! returns one [`TextEdit`], so the window applies it as one undo step, or `None` when the key
//! keeps its ordinary meaning.

use super::note_text::{fence_marker, is_list_line, Selection, TextEdit};
use super::utf16;

/// CodeMirror's default `indentUnit`: two spaces.
const INDENT_UNIT: usize = 2;
/// CodeMirror's default `tabSize`, for counting columns.
const TAB_SIZE: usize = 4;

/// The lines of a text with their byte ranges.
struct Lines<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        Lines { text, starts }
    }

    fn count(&self) -> usize {
        self.starts.len()
    }

    fn start(&self, index: usize) -> usize {
        self.starts[index]
    }

    fn end(&self, index: usize) -> usize {
        self.starts
            .get(index + 1)
            .map_or(self.text.len(), |next| next - 1)
    }

    fn get(&self, index: usize) -> &'a str {
        &self.text[self.start(index)..self.end(index)]
    }

    /// The line that holds byte `at`.
    fn index_of(&self, at: usize) -> usize {
        self.starts.partition_point(|&s| s <= at) - 1
    }

    /// Whether line `index` lies inside a fenced code block (or is one of its fences).
    fn in_fence(&self, index: usize) -> bool {
        let mut fence: Option<(char, usize)> = None;
        for i in 0..=index {
            if let Some(marker) = fence_marker(self.get(i)) {
                if i == index {
                    return true;
                }
                fence = match fence {
                    None => Some(marker),
                    Some(open) if marker.0 == open.0 && marker.1 >= open.1 => None,
                    open => open,
                };
            }
        }
        fence.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CtxKind {
    Quote,
    Bullet,
    Ordered,
}

/// One level of markup at the start of a line, CodeMirror's `Context`. `from` and `to` are byte
/// columns in the line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Ctx {
    kind: CtxKind,
    from: usize,
    to: usize,
    /// The column of the marker itself, after the spaces before it: what tells the items of one
    /// list from a nested one.
    indent: usize,
    space_before: String,
    space_after: String,
    /// `>`, the bullet (with ` [ ]` for a task, ticked or not), or the number's `.` or `)`.
    mark: String,
    /// The number of a numbered item.
    number: u64,
}

impl Ctx {
    fn is_item(&self) -> bool {
        self.kind != CtxKind::Quote
    }

    /// `Context.blank`: the prefix as blank space, keeping a quote's `>`.
    fn blank(&self, max_width: Option<usize>, trailing: bool) -> String {
        let mut result = self.space_before.clone();
        if self.kind == CtxKind::Quote {
            result.push('>');
        }
        match max_width {
            Some(width) => {
                while result.chars().count() < width {
                    result.push(' ');
                }
                result
            }
            None => {
                let pad = (self.to - self.from)
                    .saturating_sub(result.len())
                    .saturating_sub(self.space_after.len());
                result.extend(std::iter::repeat_n(' ', pad));
                if trailing {
                    result.push_str(&self.space_after);
                }
                result
            }
        }
    }

    /// `Context.marker`: the prefix for a new item, numbered `add` past this one.
    fn marker(&self, add: u64) -> String {
        let number = if self.kind == CtxKind::Ordered {
            (self.number + add).to_string()
        } else {
            String::new()
        };
        format!(
            "{}{}{}{}",
            self.space_before, number, self.mark, self.space_after
        )
    }
}

fn count_spaces(text: &str) -> usize {
    text.bytes().take_while(|&b| b == b' ').count()
}

/// The markup levels at the start of `line`, outermost first: CodeMirror's `getContext` with
/// its regular expressions, applied one after another along the line.
fn contexts(line: &str) -> Vec<Ctx> {
    let mut found = Vec::new();
    let mut at = 0;
    loop {
        let rest = &line[at..];
        let spaces = count_spaces(rest);
        let after_spaces = &rest[spaces..];
        // `^ *>( ?)`
        if let Some(next) = after_spaces.strip_prefix('>') {
            let space = if next.starts_with(' ') { " " } else { "" };
            let len = spaces + 1 + space.len();
            found.push(Ctx {
                kind: CtxKind::Quote,
                from: at,
                to: at + len,
                indent: at + spaces,
                space_before: String::new(),
                space_after: space.to_owned(),
                mark: ">".to_owned(),
                number: 0,
            });
            at += len;
            continue;
        }
        // `^( *)\d+([.)])( *)`, an item only when a space or the line end follows.
        let digits = after_spaces.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && digits <= 9 && after_spaces[digits..].starts_with(['.', ')']) {
            let tail = &after_spaces[digits + 1..];
            let mut after = count_spaces(tail);
            if after == 0 && !tail.is_empty() {
                break;
            }
            let mut len = spaces + digits + 1 + after;
            if after >= 4 {
                after -= 4;
                len -= 4;
            }
            found.push(Ctx {
                kind: CtxKind::Ordered,
                from: at,
                to: at + len,
                indent: at + spaces,
                space_before: " ".repeat(spaces),
                space_after: " ".repeat(after),
                mark: after_spaces[digits..digits + 1].to_owned(),
                number: after_spaces[..digits].parse().unwrap_or(0),
            });
            at += len;
            continue;
        }
        // `^( *)([-+*])( {1,4}\[[ xX]\])?( +)`
        if let Some(bullet) = after_spaces
            .chars()
            .next()
            .filter(|c| matches!(c, '-' | '+' | '*'))
        {
            let tail = &after_spaces[1..];
            let gap = count_spaces(tail);
            let boxed = (1..=4).contains(&gap)
                && matches!(tail.get(gap..gap + 3), Some("[ ]" | "[x]" | "[X]"))
                && count_spaces(&tail[gap + 3..]) > 0;
            let (task, rest) = if boxed {
                (&tail[..gap + 3], &tail[gap + 3..])
            } else {
                ("", tail)
            };
            let mut after = count_spaces(rest);
            if after == 0 {
                break;
            }
            let mut len = spaces + 1 + task.len() + after;
            if after > 4 {
                after -= 4;
                len -= 4;
            }
            let mut mark = bullet.to_string();
            mark.push_str(&task.replace(['x', 'X'], " "));
            found.push(Ctx {
                kind: CtxKind::Bullet,
                from: at,
                to: at + len,
                indent: at + spaces,
                space_before: " ".repeat(spaces),
                space_after: " ".repeat(after),
                mark,
                number: 0,
            });
            at += len;
            continue;
        }
        break;
    }
    found
}

/// `countColumn`: the column of byte `at` in `line`, tabs to the next multiple of four.
fn column(line: &str, at: usize) -> usize {
    let mut col = 0;
    for c in line[..at.min(line.len())].chars() {
        col = if c == '\t' {
            col + TAB_SIZE - col % TAB_SIZE
        } else {
            col + 1
        };
    }
    col
}

fn is_blank(text: &str) -> bool {
    text.chars().all(char::is_whitespace)
}

/// `/^[\s>]*$/`: nothing but whitespace and quote marks.
fn only_quote_marks(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || c == '>')
}

/// Whether `ctx` on another line is an item of the same list as `item`.
fn same_list(ctx: &Ctx, item: &Ctx) -> bool {
    ctx.indent == item.indent
        && ctx.kind == item.kind
        && match item.kind {
            CtxKind::Ordered => ctx.mark == item.mark,
            // A bullet list continues with the same bullet character; the task box does not
            // matter.
            _ => ctx.mark.chars().next() == item.mark.chars().next(),
        }
}

/// The item of `line` that belongs to the same list as `item`, if the line has one.
fn sibling_on(line: &str, item: &Ctx) -> Option<Ctx> {
    contexts(line).into_iter().find(|c| same_list(c, item))
}

/// Whether `line` ends the list of `item` (it is neither a sibling, nor blank, nor indented
/// under the item).
fn ends_list(line: &str, item: &Ctx) -> bool {
    !is_blank(line) && count_spaces(line) <= item.indent && sibling_on(line, item).is_none()
}

/// The lines of the earlier items of `item`'s list, nearest first.
fn earlier_siblings(lines: &Lines<'_>, index: usize, item: &Ctx) -> Vec<usize> {
    let mut found = Vec::new();
    for i in (0..index).rev() {
        let line = lines.get(i);
        if sibling_on(line, item).is_some() {
            found.push(i);
        } else if ends_list(line, item) {
            break;
        }
    }
    found
}

/// The next item of `item`'s list after line `index`.
fn next_sibling(lines: &Lines<'_>, index: usize, item: &Ctx) -> Option<usize> {
    for i in index + 1..lines.count() {
        let line = lines.get(i);
        if sibling_on(line, item).is_some() {
            return Some(i);
        }
        if ends_list(line, item) {
            return None;
        }
    }
    None
}

/// The item a nested item sits in: the nearest earlier item with less indentation.
fn parent_item(lines: &Lines<'_>, index: usize, item: &Ctx) -> Option<(usize, Ctx)> {
    for i in (0..index).rev() {
        let line = lines.get(i);
        if is_blank(line) {
            continue;
        }
        if let Some(parent) = contexts(line)
            .into_iter()
            .rfind(|c| c.is_item() && c.indent < item.indent)
        {
            return Some((i, parent));
        }
        if count_spaces(line) < item.indent && contexts(line).iter().all(|c| !c.is_item()) {
            return None;
        }
    }
    None
}

/// `renumberList`: the items after line `index` whose numbers run on from `item`'s get
/// `offset` added, until the first one that does not run on. Byte changes in the whole text.
fn renumber(
    lines: &Lines<'_>,
    index: usize,
    item: &Ctx,
    offset: i64,
    changes: &mut Vec<(usize, usize, String)>,
) {
    if item.kind != CtxKind::Ordered {
        return;
    }
    let mut prev = item.number as i64;
    let mut at = index;
    while let Some(next) = next_sibling(lines, at, item) {
        let Some(ctx) = sibling_on(lines.get(next), item) else {
            return;
        };
        let number = ctx.number as i64;
        if number != prev + 1 {
            return;
        }
        let start = lines.start(next) + ctx.from + ctx.space_before.len();
        let digits = ctx.number.to_string().len();
        changes.push((
            start,
            start + digits,
            (prev + 2 + offset).max(0).to_string(),
        ));
        prev = number;
        at = next;
    }
}

/// `blankLine`: the blank prefix of a line between items, the outer levels only.
fn blank_line(ctxs: &[Ctx], line: &str) -> String {
    let mut insert = String::new();
    let Some(last) = ctxs.len().checked_sub(2) else {
        return insert;
    };
    for i in 0..=last {
        let width = (i < last).then(|| column(line, ctxs[i + 1].from) - insert.chars().count());
        insert.push_str(&ctxs[i].blank(width, i < last));
    }
    insert
}

/// Whether the first two items of `item`'s list have a blank line between them.
fn non_tight(lines: &Lines<'_>, index: usize, item: &Ctx) -> bool {
    let first = earlier_siblings(lines, index, item)
        .last()
        .copied()
        .unwrap_or(index);
    let second = if first == index {
        next_sibling(lines, index, item)
    } else {
        next_sibling(lines, first, item)
    };
    second.is_some_and(|second| (first + 1..second).any(|i| is_blank(lines.get(i))))
}

/// Applies byte changes (never overlapping) as one edit, with the cursor at byte `cursor` of the
/// text after the edit.
fn one_edit(text: &str, mut changes: Vec<(usize, usize, String)>, cursor: usize) -> TextEdit {
    changes.sort_by_key(|c| c.0);
    let span_from = changes.first().map_or(0, |c| c.0);
    let span_to = changes.iter().map(|c| c.1).max().unwrap_or(span_from);
    let mut insert = String::new();
    let mut at = span_from;
    for (from, to, replacement) in &changes {
        insert.push_str(&text[at..*from]);
        insert.push_str(replacement);
        at = *to;
    }
    insert.push_str(&text[at..span_to]);
    let from = utf16::len(&text[..span_from]);
    let to = from + utf16::len(&text[span_from..span_to]);
    let head = if cursor <= span_from {
        utf16::len(&text[..cursor])
    } else if cursor <= span_from + insert.len() {
        from + utf16::len(&insert[..cursor - span_from])
    } else {
        let after = cursor - span_from - insert.len();
        from + utf16::len(&insert) + utf16::len(&text[span_to..(span_to + after).min(text.len())])
    };
    TextEdit {
        from,
        to,
        insert,
        selection: Selection { anchor: head, head },
    }
}

/// Enter at `pos`: `insertNewlineContinueMarkup`. A new line with the list's or quote's prefix
/// (the next number, an open box for a checklist); on an empty item the prefix goes instead, a
/// level at a time. `None` when Enter is a plain line break here.
pub fn continue_markup(text: &str, pos: usize) -> Option<TextEdit> {
    let lines = Lines::new(text);
    let pos = utf16::byte_at(text, pos);
    let index = lines.index_of(pos);
    if lines.in_fence(index) {
        return None;
    }
    let line_start = lines.start(index);
    let line = lines.get(index);
    let col = pos - line_start;
    let mut ctxs = contexts(line);
    while ctxs.last().is_some_and(|c| c.from > col) {
        ctxs.pop();
    }
    let inner = ctxs.last()?.clone();
    if inner.to - inner.space_after.len() > col {
        return None;
    }
    let empty_line =
        col >= inner.to - inner.space_after.len() && is_blank(&line[inner.to.min(line.len())..]);

    if inner.is_item() && empty_line {
        let earlier = earlier_siblings(&lines, index, &inner);
        let prev_blank = index > 0 && only_quote_marks(lines.get(index - 1));
        if earlier.is_empty() || earlier.len() >= 2 || prev_blank {
            // Delete a level of markup, putting back the outer list's marker if there is one.
            let outer = ctxs.len().checked_sub(2).map(|i| ctxs[i].clone());
            let mut changes = Vec::new();
            let (del_to, insert) = match &outer {
                Some(next) if next.is_item() => (line_start + next.from, next.marker(1)),
                Some(next) => (line_start + next.to, String::new()),
                None => match parent_item(&lines, index, &inner) {
                    Some((parent_line, parent)) => {
                        renumber(&lines, parent_line, &parent, 0, &mut changes);
                        (line_start + parent.from, parent.marker(1))
                    }
                    None => (line_start, String::new()),
                },
            };
            renumber(&lines, index, &inner, -2, &mut changes);
            let cursor = del_to + insert.len();
            changes.push((del_to, pos, insert));
            return Some(one_edit(text, changes, cursor));
        }
        // The second item of a tight list: move it down, which makes the list loose.
        let insert = format!("{}\n", blank_line(&ctxs, line));
        let cursor = pos + insert.len();
        return Some(one_edit(
            text,
            vec![(line_start, line_start, insert)],
            cursor,
        ));
    }

    if inner.kind == CtxKind::Quote && empty_line && index > 0 {
        let prev_start = lines.start(index - 1);
        let prev = lines.get(index - 1);
        let trimmed = prev.trim_end();
        if trimmed.ends_with('>') && trimmed.len() - 1 == inner.from {
            // Two aligned empty quoted lines in a row end the quote.
            let removed = lines.end(index - 1) - (prev_start + inner.from);
            let changes = vec![
                (prev_start + inner.from, lines.end(index - 1), String::new()),
                (line_start + inner.from, lines.end(index), String::new()),
            ];
            return Some(one_edit(text, changes, line_start + inner.from - removed));
        }
    }

    let mut changes = Vec::new();
    renumber(&lines, index, &inner, 0, &mut changes);
    let mut insert = String::new();
    let last = ctxs.len() - 1;
    for (i, ctx) in ctxs.iter().enumerate() {
        if i == last {
            insert.push_str(&ctx.marker(1));
        } else {
            let width = column(line, ctxs[i + 1].from) - insert.chars().count();
            insert.push_str(&ctx.blank(Some(width), true));
        }
    }
    let mut from = pos;
    while from > line_start && text[..from].ends_with(char::is_whitespace) {
        from -= text[..from].chars().next_back().map_or(1, char::len_utf8);
    }
    if non_tight(&lines, index, &inner) {
        insert = format!("{}\n{insert}", blank_line(&ctxs, line));
    }
    let replacement = format!("\n{insert}");
    let cursor = from + replacement.len();
    changes.push((from, pos, replacement));
    Some(one_edit(text, changes, cursor))
}

/// Backspace at `pos`: `deleteMarkupBackward`. Right after a list or quote prefix it takes one
/// level away (on a later item the marker turns into spaces first, so the line continues the item
/// before it); extra spaces after a prefix go at once. `None` elsewhere.
pub fn delete_markup_backward(text: &str, pos: usize) -> Option<TextEdit> {
    let lines = Lines::new(text);
    let pos = utf16::byte_at(text, pos);
    let index = lines.index_of(pos);
    if lines.in_fence(index) {
        return None;
    }
    let line_start = lines.start(index);
    let line = lines.get(index);
    let col = pos - line_start;
    let inner = contexts(line).into_iter().rfind(|c| c.from < col)?;
    let space_end = inner.to - inner.space_after.len() + usize::from(!inner.space_after.is_empty());
    if col > space_end && is_blank(&line[space_end..col]) {
        let at = line_start + space_end;
        return Some(one_edit(text, vec![(at, pos, String::new())], at));
    }
    if col != space_end || !(inner.is_item() || only_quote_marks(&line[..inner.to])) {
        return None;
    }
    let start = line_start + inner.from;
    let later_item = inner.is_item() && !earlier_siblings(&lines, index, &inner).is_empty();
    if later_item && !is_blank(&line[inner.from..inner.to]) {
        let width = column(line, inner.to) - column(line, inner.from);
        let insert = inner.blank(Some(width), true);
        let cursor = start + insert.len();
        return Some(one_edit(
            text,
            vec![(start, line_start + inner.to, insert)],
            cursor,
        ));
    }
    (start < pos).then(|| one_edit(text, vec![(start, pos, String::new())], start))
}

/// Tab (`more`) or Shift+Tab on the selection `anchor..head`: every line it touches gains or
/// loses one indent unit, but only when all of them are list items; `None` otherwise, so Tab
/// moves the focus on as in any input field.
pub fn indent_list(text: &str, anchor: usize, head: usize, more: bool) -> Option<TextEdit> {
    let lines = Lines::new(text);
    let (from, to) = (anchor.min(head), anchor.max(head));
    let from_byte = utf16::byte_at(text, from);
    let to_byte = utf16::byte_at(text, to);
    let first = lines.index_of(from_byte);
    let last = lines.index_of(to_byte);
    if !(first..=last).all(|i| is_list_line(lines.get(i))) {
        return None;
    }
    let empty = from == to;
    // `changeBySelectedLine`: a line where a selection only ends is left alone.
    let touched = |i: usize| -> bool { i == first || empty || to_byte > lines.start(i) };
    // Byte changes and how they move positions.
    let mut changes: Vec<(usize, usize, String)> = Vec::new();
    for i in first..=last {
        if !touched(i) {
            continue;
        }
        let start = lines.start(i);
        let line = lines.get(i);
        if more {
            changes.push((start, start, " ".repeat(INDENT_UNIT)));
        } else {
            let space_len = line.len() - line.trim_start_matches([' ', '\t']).len();
            if space_len == 0 {
                continue;
            }
            let col = column(line, space_len);
            let target = " ".repeat(col.saturating_sub(INDENT_UNIT));
            let keep = line
                .bytes()
                .zip(target.bytes())
                .take(space_len)
                .take_while(|(a, b)| a == b)
                .count();
            changes.push((start + keep, start + space_len, target[keep..].to_owned()));
        }
    }
    if changes.is_empty() {
        return None;
    }
    let map = |pos: usize, after_insert: bool| -> usize {
        let mut shift: isize = 0;
        for (from, to, insert) in &changes {
            if pos > *to || (pos == *to && from == to && after_insert) {
                shift += insert.len() as isize - (to - from) as isize;
            } else if pos > *from {
                // Inside replaced indentation: to its new end.
                shift += *from as isize - pos as isize + insert.len() as isize;
            }
        }
        (pos as isize + shift) as usize
    };
    let anchor_byte = utf16::byte_at(text, anchor);
    let head_byte = utf16::byte_at(text, head);
    // A selection's start moves with text inserted at it, its end does not; a cursor moves along.
    let (anchor_after, head_after) = if empty {
        (true, true)
    } else {
        (anchor <= head, head < anchor)
    };
    let new_anchor = map(anchor_byte, anchor_after);
    let new_head = map(head_byte, head_after);
    let mut edit = one_edit(text, changes, lines.start(first));
    // `map` gave bytes of the new text; the selection is counted in its UTF-16 units.
    let new_text = format!(
        "{}{}{}",
        utf16::slice(text, 0, edit.from),
        edit.insert,
        utf16::slice(text, edit.to, utf16::len(text))
    );
    edit.selection = Selection {
        anchor: utf16::len(&new_text[..new_anchor.min(new_text.len())]),
        head: utf16::len(&new_text[..new_head.min(new_text.len())]),
    };
    Some(edit)
}

/// The byte range of the line that holds byte `at`, without its line end.
fn line_around(text: &str, at: usize) -> (usize, usize) {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    (start, end)
}

/// Enter or Shift+Enter where no list or quote continues: `insertNewlineAndIndent` of
/// `@codemirror/commands` 6.11.1, which the Tauri editor runs there. Markdown has no indentation
/// service, so the new line takes the indentation of the current one (in spaces, tabs counted to
/// four columns); spaces after the cursor go; a line holding only spaces before the cursor (within
/// its first 100 characters; beyond the first line CodeMirror checks the whole line) is emptied; between `()`, `[]` or `{}` a further line opens for the
/// closing bracket. A selection is replaced.
pub fn newline_and_indent(text: &str, anchor: usize, head: usize) -> TextEdit {
    let from16 = anchor.min(head);
    let to16 = anchor.max(head);
    let mut from = utf16::byte_at(text, from16);
    let mut to = utf16::byte_at(text, to16);
    let (line_start, line_end) = line_around(text, from);
    let line = &text[line_start..line_end];
    let pair = |b: usize| -> bool {
        b > 0
            && matches!(
                (text.as_bytes()[b - 1], text.as_bytes().get(b)),
                (b'(', Some(b')')) | (b'[', Some(b']')) | (b'{', Some(b'}'))
            )
    };
    let explode = from == to && pair(from);
    let indent_len = line.len() - line.trim_start_matches(char::is_whitespace).len();
    let indent = " ".repeat(column(line, indent_len));
    while to < line_end && text[to..].starts_with(char::is_whitespace) {
        to += text[to..].chars().next().map_or(1, char::len_utf8);
    }
    if explode {
        to = from;
    } else {
        // CodeMirror 6.11.1 tests `line.text.slice(0, from)` with the document position `from`:
        // on the first line that is the text before the cursor, on any later line the whole line,
        // so there a line is emptied only when nothing but spaces stands on it at all.
        let in_line = from16 - utf16::len(&text[..line_start]);
        let checked = utf16::slice(line, 0, from16.min(utf16::len(line)));
        if from > line_start && in_line < 100 && is_blank(checked) {
            from = line_start;
        }
    }
    let mut insert = format!("\n{indent}");
    let cursor = from + insert.len();
    if explode {
        insert.push('\n');
        insert.push_str(&indent);
    }
    one_edit(text, vec![(from, to, insert)], cursor)
}

/// Backspace in pure indentation: `deleteCharBackward` of `@codemirror/commands` 6.11.1 removes a
/// tab as one character and spaces back to the previous indent unit (two columns), when only
/// spaces and tabs stand before the cursor within the line's first 200 characters. `None`
/// elsewhere, where Backspace deletes one character as RichEdit does.
pub fn delete_indent_backward(text: &str, pos: usize) -> Option<TextEdit> {
    let at = utf16::byte_at(text, pos);
    let (line_start, _) = line_around(text, at);
    let before = &text[line_start..at];
    if before.is_empty()
        || before.chars().count() >= 200
        || !before.chars().all(|c| c == ' ' || c == '\t')
    {
        return None;
    }
    if before.ends_with('\t') {
        return Some(one_edit(text, vec![(at - 1, at, String::new())], at - 1));
    }
    let col = column(before, before.len());
    let drop = match col % INDENT_UNIT {
        0 => INDENT_UNIT,
        rest => rest,
    };
    let spaces = before
        .bytes()
        .rev()
        .take(drop)
        .take_while(|&b| b == b' ')
        .count();
    let start = at - spaces;
    Some(one_edit(text, vec![(start, at, String::new())], start))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Applies an edit, returning the new text with `|` at the cursor (or `[`…`]` around a
    /// selection, anchor first).
    fn apply(text: &str, edit: &TextEdit) -> String {
        let mut out = String::new();
        out.push_str(utf16::slice(text, 0, edit.from));
        out.push_str(&edit.insert);
        out.push_str(utf16::slice(text, edit.to, utf16::len(text)));
        let Selection { anchor, head } = edit.selection;
        if anchor == head {
            let at = utf16::byte_at(&out, head);
            out.insert(at, '|');
        } else {
            let (a, h) = (utf16::byte_at(&out, anchor), utf16::byte_at(&out, head));
            let (first, second) = if a <= h { (a, h) } else { (h, a) };
            out.insert(second, if a <= h { ']' } else { '[' });
            out.insert(first, if a <= h { '[' } else { ']' });
        }
        out
    }

    /// Splits `|` out of a text: the text and the cursor in UTF-16.
    fn cursor(marked: &str) -> (String, usize) {
        let byte = marked.find('|').expect("a cursor");
        let text = marked.replacen('|', "", 1);
        (text.clone(), utf16::len(&marked[..byte]))
    }

    fn enter(marked: &str) -> Option<String> {
        let (text, pos) = cursor(marked);
        continue_markup(&text, pos).map(|edit| apply(&text, &edit))
    }

    fn backspace(marked: &str) -> Option<String> {
        let (text, pos) = cursor(marked);
        delete_markup_backward(&text, pos).map(|edit| apply(&text, &edit))
    }

    #[test]
    fn enter_continues_bullets_tasks_numbers_and_quotes() {
        assert_eq!(enter("- Milch|").as_deref(), Some("- Milch\n- |"));
        assert_eq!(enter("* a|").as_deref(), Some("* a\n* |"));
        assert_eq!(enter("- [x] Brot|").as_deref(), Some("- [x] Brot\n- [ ] |"));
        assert_eq!(enter("- [ ] Brot|").as_deref(), Some("- [ ] Brot\n- [ ] |"));
        assert_eq!(enter("1. eins|").as_deref(), Some("1. eins\n2. |"));
        assert_eq!(enter("9) neun|").as_deref(), Some("9) neun\n10) |"));
        assert_eq!(enter("> zitat|").as_deref(), Some("> zitat\n> |"));
        assert_eq!(enter("> - a|").as_deref(), Some("> - a\n> - |"));
        assert_eq!(enter("  - tief|").as_deref(), Some("  - tief\n  - |"));
    }

    #[test]
    fn enter_splits_an_item_and_drops_trailing_spaces() {
        assert_eq!(enter("- Milch|Brot").as_deref(), Some("- Milch\n- |Brot"));
        assert_eq!(enter("- Milch   |").as_deref(), Some("- Milch\n- |"));
    }

    #[test]
    fn enter_leaves_plain_lines_code_and_marker_positions_alone() {
        assert_eq!(enter("Text|"), None);
        assert_eq!(enter("|- a"), None);
        // Right after the bullet CodeMirror splits the line, the marker stays in front.
        assert_eq!(enter("-| a").as_deref(), Some("-\n- | a"));
        assert_eq!(enter("-a|"), None);
        assert_eq!(enter("```\n- a|\n```"), None);
        // After a closed fence the list is a list again.
        assert_eq!(
            enter("```\nx\n```\n- a|").as_deref(),
            Some("```\nx\n```\n- a\n- |")
        );
    }

    #[test]
    fn enter_on_an_empty_item_takes_the_marker_away() {
        // The first item: the prefix goes, no new line.
        assert_eq!(enter("- |").as_deref(), Some("|"));
        assert_eq!(enter("Text\n\n- |").as_deref(), Some("Text\n\n|"));
        // The third item: the list ends.
        assert_eq!(enter("- a\n- b\n- |").as_deref(), Some("- a\n- b\n|"));
        assert_eq!(
            enter("- [ ] a\n- [ ] b\n- [ ] |").as_deref(),
            Some("- [ ] a\n- [ ] b\n|")
        );
        // Inside a quote the quote stays.
        assert_eq!(enter("> - |").as_deref(), Some("> |"));
        // A nested empty item moves out a level, as the next item of the outer list.
        assert_eq!(
            enter("- a\n  - b\n  - c\n  - |").as_deref(),
            Some("- a\n  - b\n  - c\n- |")
        );
        assert_eq!(enter("1. a\n   - |").as_deref(), Some("1. a\n2. |"));
    }

    #[test]
    fn enter_on_an_empty_second_item_loosens_the_list_as_codemirror_does() {
        assert_eq!(enter("- a\n- |").as_deref(), Some("- a\n\n- |"));
        // Pressed again there, the line before is blank: the list ends.
        assert_eq!(enter("- a\n\n- |").as_deref(), Some("- a\n\n|"));
    }

    #[test]
    fn enter_in_a_loose_list_keeps_it_loose() {
        assert_eq!(enter("- a\n\n- b|").as_deref(), Some("- a\n\n- b\n\n- |"));
    }

    #[test]
    fn enter_renumbers_the_items_that_follow() {
        assert_eq!(
            enter("1. a|\n2. b\n3. c").as_deref(),
            Some("1. a\n2. |\n3. b\n4. c")
        );
        // A number that does not run on stops the renumbering.
        assert_eq!(
            enter("1. a|\n2. b\n7. c").as_deref(),
            Some("1. a\n2. |\n3. b\n7. c")
        );
        // An empty first numbered item goes, and the rest count down.
        assert_eq!(enter("1. |\n2. b\n3. c").as_deref(), Some("|\n1. b\n2. c"));
    }

    #[test]
    fn two_empty_quoted_lines_end_the_quote() {
        assert_eq!(enter("> a\n>\n> |").as_deref(), Some("> a\n\n|"));
        // One empty quoted line continues the quote, without its trailing space.
        assert_eq!(enter("> a\n> |").as_deref(), Some("> a\n>\n> |"));
    }

    #[test]
    fn backspace_right_after_a_prefix_takes_it_away() {
        assert_eq!(backspace("- |").as_deref(), Some("|"));
        assert_eq!(backspace("- |Milch").as_deref(), Some("|Milch"));
        assert_eq!(backspace("- [ ] |").as_deref(), Some("|"));
        assert_eq!(backspace("1. |a").as_deref(), Some("|a"));
        assert_eq!(backspace("> |a").as_deref(), Some("|a"));
        assert_eq!(backspace("> - |a").as_deref(), Some("> |a"));
        // On a later item the marker becomes spaces: the line continues the item before.
        assert_eq!(backspace("- a\n- |b").as_deref(), Some("- a\n  |b"));
        assert_eq!(backspace("- a\n- [ ] |b").as_deref(), Some("- a\n      |b"));
    }

    #[test]
    fn backspace_drops_extra_spaces_after_a_prefix_first() {
        assert_eq!(backspace("-    |").as_deref(), Some("- |"));
        assert_eq!(backspace(">   |").as_deref(), Some("> |"));
    }

    #[test]
    fn backspace_elsewhere_is_a_plain_backspace() {
        assert_eq!(backspace("Text|"), None);
        assert_eq!(backspace("- a|"), None);
        assert_eq!(backspace("|- a"), None);
        assert_eq!(backspace("-| a"), None);
        assert_eq!(backspace("```\n- |\n```"), None);
    }

    fn tab(marked: &str, more: bool) -> Option<String> {
        if let Some(open) = marked.find('[') {
            let close = marked.find(']').expect("selection end");
            let text = marked.replacen('[', "", 1).replacen(']', "", 1);
            let anchor = utf16::len(&marked[..open]);
            let head = utf16::len(&marked[..close]) - 1;
            return indent_list(&text, anchor, head, more).map(|e| apply(&text, &e));
        }
        let (text, pos) = cursor(marked);
        indent_list(&text, pos, pos, more).map(|e| apply(&text, &e))
    }

    #[test]
    fn tab_indents_list_lines_only() {
        assert_eq!(tab("- a|", true).as_deref(), Some("  - a|"));
        assert_eq!(tab("|- a", true).as_deref(), Some("  |- a"));
        assert_eq!(tab("  - a|", false).as_deref(), Some("- a|"));
        assert_eq!(tab("   - a|", false).as_deref(), Some(" - a|"));
        assert_eq!(tab("\t- a|", false).as_deref(), Some("  - a|"));
        assert_eq!(tab("- a|", false), None);
        assert_eq!(tab("Text|", true), None);
        // Every selected line must be a list item.
        assert_eq!(tab("- [a\nText]", true), None);
        assert_eq!(tab("- [a\n1. b]", true).as_deref(), Some("  - [a\n  1. b]"));
        assert_eq!(tab("  - [a\n  - b]", false).as_deref(), Some("- [a\n- b]"));
    }

    #[test]
    fn positions_count_utf16_units_with_emoji_and_umlauts() {
        assert_eq!(
            enter("- \u{1f44d} Grüße|").as_deref(),
            Some("- \u{1f44d} Grüße\n- |")
        );
        assert_eq!(
            backspace("- \u{1f44d}\n- |ä").as_deref(),
            Some("- \u{1f44d}\n  |ä")
        );
        assert_eq!(tab("- \u{1f44d}|", true).as_deref(), Some("  - \u{1f44d}|"));
    }

    #[test]
    fn contexts_follow_codemirrors_expressions() {
        let bullet = &contexts("- [x] a")[0];
        assert_eq!(
            (bullet.from, bullet.to, bullet.mark.as_str()),
            (0, 6, "- [ ]")
        );
        let wide = &contexts("-      a")[0];
        // More than four spaces: the rest is indented code inside the item.
        assert_eq!((wide.to, wide.space_after.len()), (3, 2));
        let numbered = &contexts("12) b")[0];
        assert_eq!((numbered.number, numbered.mark.as_str()), (12, ")"));
        assert!(contexts("-a").is_empty());
        assert!(contexts("1.a").is_empty());
        assert_eq!(contexts("> > x").len(), 2);
    }

    fn newline(marked: &str) -> String {
        if let Some(open) = marked.find('[') {
            let close = marked.find(']').expect("selection end");
            let text = marked.replacen('[', "", 1).replacen(']', "", 1);
            let anchor = utf16::len(&marked[..open]);
            let head = utf16::len(&marked[..close]) - 1;
            return apply(&text, &newline_and_indent(&text, anchor, head));
        }
        let (text, pos) = cursor(marked);
        apply(&text, &newline_and_indent(&text, pos, pos))
    }

    #[test]
    fn enter_elsewhere_keeps_the_indentation_as_codemirror_does() {
        assert_eq!(newline("  text|"), "  text\n  |");
        assert_eq!(newline("text|"), "text\n|");
        // Spaces after the cursor go.
        assert_eq!(newline("a|   b"), "a\n|b");
        // Between brackets a further line opens.
        assert_eq!(newline("(|)"), "(\n|\n)");
        assert_eq!(newline("  {|}"), "  {\n  |\n  }");
        // A line of spaces only is emptied.
        assert_eq!(newline("    |"), "\n    |");
        assert_eq!(newline("a\n    |"), "a\n\n    |");
        // On a later line CodeMirror checks the whole line, so text after the cursor keeps the
        // spaces before it; on the first line only the text before the cursor counts.
        assert_eq!(newline("a\n  |x"), "a\n  \n  |x");
        assert_eq!(newline("  |x"), "\n  |x");
        // A tab counts four columns, the new line indents with spaces.
        assert_eq!(newline("\tx|"), "\tx\n    |");
        // A selection is replaced.
        assert_eq!(newline("ab[cd]ef"), "ab\n|ef");
        assert_eq!(newline("\u{1f44d} Grüße|"), "\u{1f44d} Grüße\n|");
    }

    fn back_indent(marked: &str) -> Option<String> {
        let (text, pos) = cursor(marked);
        delete_indent_backward(&text, pos).map(|edit| apply(&text, &edit))
    }

    #[test]
    fn backspace_in_indentation_deletes_an_indent_unit() {
        assert_eq!(back_indent("    |").as_deref(), Some("  |"));
        assert_eq!(back_indent("   |x").as_deref(), Some("  |x"));
        assert_eq!(back_indent("\t|").as_deref(), Some("|"));
        assert_eq!(back_indent("a\n  |").as_deref(), Some("a\n|"));
        assert_eq!(back_indent("|"), None);
        assert_eq!(back_indent("a |"), None);
    }
}
