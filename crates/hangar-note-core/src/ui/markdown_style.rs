//! The live styling of the editor: which part of a note's Markdown shows bold, large, struck
//! through, muted and so on, as the Tauri editor's `HighlightStyle` (`src/editor.ts:117-131`)
//! styles lezer's tags, plus the task boxes that stand in for `- [ ]` (`taskDecorations`,
//! `src/editor.ts:209-236`). The text itself stays plain Markdown; only its look changes.
//!
//! The parser is `pulldown-cmark` (CommonMark with the GFM strikethrough and task lists, sub- and
//! superscript), the dialect lezer's `markdownLanguage` reads; its source ranges place every
//! style. GFM's bare URLs (`https://…`, `www.…`), which pulldown-cmark leaves as text, are found
//! here.
//!
//! The result is in UTF-16 code units (see "Text positions" in [`super`]), RichEdit's character
//! positions, as one list of runs that covers the whole text without gaps, so the editor compares
//! it with what it styled before and restyles only what changed ([`runs_to_apply`]).

use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, LinkType, Options, Parser, Tag};

/// The color of a run, resolved by the window against the note's tones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Tone {
    /// `--note-text`.
    #[default]
    Text,
    /// `--note-muted`: Markdown's marks (`#`, `**`, `-`, `>`, backticks), rules, finished tasks.
    Muted,
    /// `--note-accent`: links and URLs.
    Accent,
    /// The background: the characters a task box is drawn over (`[ ]` and the bullet before it).
    Hidden,
}

/// The font size of a run relative to the editor's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub enum Size {
    #[default]
    Normal,
    /// Heading 2: 1.15em.
    Larger,
    /// Heading 1: 1.3em.
    Largest,
}

impl Size {
    /// The factor on the editor's font size.
    pub fn scale(self) -> f32 {
        match self {
            Size::Normal => 1.0,
            Size::Larger => 1.15,
            Size::Largest => 1.3,
        }
    }
}

/// The look of one run of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    /// The monospace face (`--mono`): code spans and code blocks.
    pub mono: bool,
    pub tone: Tone,
    pub size: Size,
}

/// `from..to` in UTF-16 positions shows as `style`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub from: usize,
    pub to: usize,
    pub style: Style,
}

/// A task item's box. `from..to` is what the box stands in for: the task marker `[ ]`, and the
/// bullet before it when the line starts with one (`- [ ]` reads as one checkbox; a number stays).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskBox {
    pub from: usize,
    pub to: usize,
    /// The position of the character between the brackets, the one a click flips.
    pub mark: usize,
    pub checked: bool,
}

/// The styling of a whole text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Styled {
    /// Sorted, without gaps or overlaps, from 0 to the text's length; neighbors differ in style.
    pub runs: Vec<Run>,
    /// Sorted by position.
    pub tasks: Vec<TaskBox>,
}

impl Styled {
    /// The tasks whose box lies at least partly in `from..to`.
    pub fn tasks_in(&self, from: usize, to: usize) -> &[TaskBox] {
        let start = self.tasks.partition_point(|t| t.to <= from);
        let end = self.tasks.partition_point(|t| t.from < to);
        &self.tasks[start..end.max(start)]
    }

    /// The task whose box covers `pos`, the one a click there means.
    pub fn task_at(&self, pos: usize) -> Option<TaskBox> {
        self.tasks
            .iter()
            .copied()
            .find(|t| t.from <= pos && pos < t.to)
    }
}

/// One contribution to the style of a range; several overlap and add up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attr {
    Bold,
    Italic,
    Strike,
    Underline,
    Mono,
    Muted,
    Accent,
    Hidden,
    Larger,
    Largest,
}

const ATTRS: usize = 10;

impl Attr {
    fn index(self) -> usize {
        self as usize
    }
}

/// Byte ranges and what they add, collected while the parser runs.
#[derive(Default)]
struct Layers {
    items: Vec<(usize, usize, Attr)>,
}

impl Layers {
    fn add(&mut self, range: Range<usize>, attr: Attr) {
        if range.start < range.end {
            self.items.push((range.start, range.end, attr));
        }
    }
}

/// An open element and the span its children cover, for the marks around them.
struct Frame {
    kind: Kind,
    range: Range<usize>,
    first_child: Option<usize>,
    last_child_end: Option<usize>,
}

#[derive(Clone, Copy)]
enum Kind {
    Heading(usize),
    Emphasis,
    Strong,
    Strike,
    Link {
        autolink: bool,
    },
    Image,
    CodeBlock {
        fenced: bool,
    },
    Quote,
    Item,
    /// Subscript or superscript.
    Script,
    Other,
}

/// The styling of `text` (LF line ends, as the editor holds it).
pub fn style(text: &str) -> Styled {
    let mut layers = Layers::default();
    // Ranges no bare URL is looked for in: code, links, HTML.
    let mut opaque: Vec<Range<usize>> = Vec::new();
    let mut tasks_bytes: Vec<(usize, usize, usize, bool)> = Vec::new();
    let mut stack: Vec<Frame> = Vec::new();
    // Sub- and superscript as lezer's `markdownLanguage` reads them, so `~a~` is no strike.
    let options = Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_SUBSCRIPT
        | Options::ENABLE_SUPERSCRIPT;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        if !matches!(event, Event::End(_)) {
            if let Some(parent) = stack.last_mut() {
                parent.first_child.get_or_insert(range.start);
                parent.last_child_end = Some(range.end);
            }
        }
        match event {
            Event::Start(tag) => {
                let kind = match tag {
                    Tag::Heading { level, .. } => Kind::Heading(level as usize),
                    Tag::Emphasis => Kind::Emphasis,
                    Tag::Strong => Kind::Strong,
                    Tag::Strikethrough => Kind::Strike,
                    Tag::Link { link_type, .. } => Kind::Link {
                        autolink: matches!(link_type, LinkType::Autolink | LinkType::Email),
                    },
                    Tag::Image { .. } => Kind::Image,
                    Tag::CodeBlock(kind) => Kind::CodeBlock {
                        fenced: matches!(kind, CodeBlockKind::Fenced(_)),
                    },
                    Tag::BlockQuote(_) => Kind::Quote,
                    Tag::Item => Kind::Item,
                    Tag::Subscript | Tag::Superscript => Kind::Script,
                    _ => Kind::Other,
                };
                stack.push(Frame {
                    kind,
                    range,
                    first_child: None,
                    last_child_end: None,
                });
            }
            Event::End(_) => {
                // pulldown-cmark balances its events; a missing frame would only cost its styling.
                let Some(frame) = stack.pop() else { continue };
                close(text, &frame, &mut layers, &mut opaque);
            }
            Event::Code(_) => {
                layers.add(range.clone(), Attr::Mono);
                let ticks = text[range.clone()]
                    .bytes()
                    .take_while(|&b| b == b'`')
                    .count();
                if range.len() >= 2 * ticks {
                    layers.add(range.start..range.start + ticks, Attr::Muted);
                    layers.add(range.end - ticks..range.end, Attr::Muted);
                }
                opaque.push(range);
            }
            Event::Html(_) | Event::InlineHtml(_) => opaque.push(range),
            Event::Rule => layers.add(trim_line_end(text, range), Attr::Muted),
            Event::TaskListMarker(checked) => {
                if let Some(task) = task_box(text, range, checked) {
                    tasks_bytes.push(task);
                }
            }
            _ => {}
        }
    }
    for range in bare_urls(text, &opaque) {
        layers.add(range.clone(), Attr::Accent);
        layers.add(range, Attr::Underline);
    }
    for &(from, _, to, checked) in &tasks_bytes {
        layers.add(from..to, Attr::Hidden);
        let line_end = text[to..].find('\n').map_or(text.len(), |i| to + i);
        if checked && to < line_end {
            layers.add(to..line_end, Attr::Muted);
            layers.add(to..line_end, Attr::Strike);
        }
    }
    flatten(text, &layers, &tasks_bytes)
}

/// The marks and the look of an element, once its children are known.
fn close(text: &str, frame: &Frame, layers: &mut Layers, opaque: &mut Vec<Range<usize>>) {
    let range = frame.range.clone();
    let inner = frame.first_child.unwrap_or(range.end)..frame.last_child_end.unwrap_or(range.end);
    match frame.kind {
        Kind::Heading(level) => {
            let body = trim_line_end(text, range.clone());
            layers.add(body.clone(), Attr::Bold);
            match level {
                1 => layers.add(body.clone(), Attr::Largest),
                2 => layers.add(body.clone(), Attr::Larger),
                _ => {}
            }
            heading_marks(text, body, frame.last_child_end, layers);
        }
        Kind::Emphasis | Kind::Strong | Kind::Strike => {
            let attr = match frame.kind {
                Kind::Emphasis => Attr::Italic,
                Kind::Strong => Attr::Bold,
                _ => Attr::Strike,
            };
            layers.add(range.clone(), attr);
            if frame.first_child.is_some() {
                layers.add(range.start..inner.start, Attr::Muted);
                layers.add(inner.end..range.end, Attr::Muted);
            }
        }
        Kind::Link { autolink } => {
            layers.add(range.clone(), Attr::Accent);
            layers.add(range.clone(), Attr::Underline);
            if autolink {
                layers.add(range.start..range.start + 1, Attr::Muted);
                layers.add(range.end - 1..range.end, Attr::Muted);
            } else {
                link_marks(
                    text,
                    range.clone(),
                    range.start,
                    frame.last_child_end,
                    layers,
                );
            }
            opaque.push(range);
        }
        Kind::Image => {
            layers.add(range.clone(), Attr::Accent);
            layers.add(range.clone(), Attr::Underline);
            // `!` and `[` open an image.
            layers.add(range.start..(range.start + 2).min(range.end), Attr::Muted);
            link_marks(
                text,
                range.clone(),
                range.start + 1,
                frame.last_child_end,
                layers,
            );
            opaque.push(range);
        }
        Kind::CodeBlock { fenced } => {
            let body = trim_line_end(text, range.clone());
            // lezer gives `--mono` to the code text only (`CodeText`); a fence and its info
            // string keep the body face.
            let code = if fenced {
                fence_marks(text, body, layers)
            } else {
                body
            };
            layers.add(code, Attr::Mono);
            opaque.push(range);
        }
        Kind::Script => {
            // `~sub~` and `^sup^` of lezer's `markdownLanguage` show as plain text with muted
            // marks; without these options pulldown-cmark would strike `~sub~` through.
            if frame.first_child.is_some() {
                layers.add(range.start..inner.start, Attr::Muted);
                layers.add(inner.end..range.end, Attr::Muted);
            }
        }
        Kind::Quote => {
            layers.add(trim_line_end(text, range.clone()), Attr::Italic);
            quote_marks(text, range, layers);
        }
        Kind::Item => {
            let rest = &text[range.clone()];
            let indent = rest.len() - rest.trim_start_matches([' ', '\t']).len();
            let start = range.start + indent;
            let after = &text[start..range.end];
            let len = if after.starts_with(['-', '*', '+']) {
                1
            } else {
                let digits = after.bytes().take_while(u8::is_ascii_digit).count();
                if digits > 0 && after[digits..].starts_with(['.', ')']) {
                    digits + 1
                } else {
                    0
                }
            };
            layers.add(start..start + len, Attr::Muted);
        }
        Kind::Other => {}
    }
}

/// `range` without the line end that some block ranges include.
fn trim_line_end(text: &str, range: Range<usize>) -> Range<usize> {
    let body = text[range.clone()].trim_end_matches(['\n', '\r']);
    range.start..range.start + body.len()
}

/// The `#` of an ATX heading (opening and closing) or the underline of a setext heading.
fn heading_marks(
    text: &str,
    body: Range<usize>,
    last_child_end: Option<usize>,
    layers: &mut Layers,
) {
    let source = &text[body.clone()];
    let indent = source.len() - source.trim_start_matches(' ').len();
    if source[indent..].starts_with('#') {
        let hashes = source[indent..].bytes().take_while(|&b| b == b'#').count();
        let open = body.start + indent..body.start + indent + hashes;
        layers.add(open.clone(), Attr::Muted);
        let tail_from = last_child_end.unwrap_or(open.end).max(open.end);
        let tail = &text[tail_from..body.end];
        let closing = tail.trim_end_matches([' ', '\t']);
        let hashes = closing.bytes().rev().take_while(|&b| b == b'#').count();
        if hashes > 0 {
            let end = tail_from + closing.len();
            layers.add(end - hashes..end, Attr::Muted);
        }
    } else if let Some(newline) = source.rfind('\n') {
        // Setext: the last line is the `===` or `---` underline.
        let line = body.start + newline + 1..body.end;
        let content = text[line.clone()].trim_start_matches(' ');
        let start = line.end - content.len();
        layers.add(start..start + content.trim_end().len(), Attr::Muted);
    }
}

/// The brackets and parentheses of a link: `[` at `open`, then `]`, `(`/`[` and the closing one
/// after the link's text.
fn link_marks(
    text: &str,
    range: Range<usize>,
    open: usize,
    last_child_end: Option<usize>,
    layers: &mut Layers,
) {
    if text[open..range.end].starts_with('[') {
        layers.add(open..open + 1, Attr::Muted);
    }
    let tail_from = last_child_end.unwrap_or(open + 1).max(open + 1);
    let tail = &text[tail_from.min(range.end)..range.end];
    let Some(close) = tail.find(']') else { return };
    let at = tail_from + close;
    layers.add(at..at + 1, Attr::Muted);
    let rest = &text[at + 1..range.end];
    if rest.starts_with(['(', '[']) {
        layers.add(at + 1..at + 2, Attr::Muted);
        if rest.len() > 1 && rest.ends_with([')', ']']) {
            layers.add(range.end - 1..range.end, Attr::Muted);
        }
    }
}

/// The fence lines of a fenced code block: the opening run of backticks or tildes, and the
/// closing fence when the block has one. Returns the code between the fences.
fn fence_marks(text: &str, body: Range<usize>, layers: &mut Layers) -> Range<usize> {
    let source = &text[body.clone()];
    let first_line_end = source.find('\n').unwrap_or(source.len());
    let first = &source[..first_line_end];
    let indent = first.len() - first.trim_start_matches(' ').len();
    let Some(fence) = first[indent..]
        .chars()
        .next()
        .filter(|c| matches!(c, '`' | '~'))
    else {
        return body;
    };
    let count = first[indent..].chars().take_while(|&c| c == fence).count();
    layers.add(
        body.start + indent..body.start + indent + count,
        Attr::Muted,
    );
    if first_line_end == source.len() {
        return body.end..body.end;
    }
    let code_start = body.start + first_line_end + 1;
    let last_start = source.rfind('\n').map_or(0, |i| i + 1);
    let last = source[last_start..].trim_start_matches(' ');
    let closing = last.chars().take_while(|&c| c == fence).count();
    if last_start > first_line_end && closing >= count && last[closing..].trim().is_empty() {
        let start = body.start + source.len() - last.len();
        layers.add(start..start + closing, Attr::Muted);
        // The code ends before the line break in front of the closing fence.
        let code_end = (body.start + last_start).saturating_sub(1).max(code_start);
        return code_start..code_end;
    }
    code_start..body.end
}

/// Every `>` that opens a quoted line inside `range`.
fn quote_marks(text: &str, range: Range<usize>, layers: &mut Layers) {
    let mut line_start = range.start;
    while line_start < range.end {
        let line_end = text[line_start..range.end]
            .find('\n')
            .map_or(range.end, |i| line_start + i);
        let mut at = line_start;
        loop {
            let rest = &text[at..line_end];
            let spaces = rest.len() - rest.trim_start_matches([' ', '\t']).len();
            if !rest[spaces..].starts_with('>') {
                break;
            }
            at += spaces;
            layers.add(at..at + 1, Attr::Muted);
            at += 1;
        }
        line_start = line_end + 1;
    }
}

/// A task marker as lezer's GFM accepts it: `[ ]`, `[x]` or `[X]` followed by a space or a tab.
/// The box takes the bullet too when the line reads `\s*[-*+]\s+[ ]` up to it.
fn task_box(text: &str, range: Range<usize>, checked: bool) -> Option<(usize, usize, usize, bool)> {
    let marker = text.get(range.clone())?;
    if !matches!(marker, "[ ]" | "[x]" | "[X]") {
        return None;
    }
    if !text[range.end..].starts_with([' ', '\t']) {
        return None;
    }
    let line_start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[line_start..range.start];
    let indent = before.len() - before.trim_start_matches(super::js_space).len();
    let rest = &before[indent..];
    let bullet = rest.starts_with(['-', '*', '+'])
        && rest.len() > 1
        && rest[1..].chars().all(super::js_space);
    let from = if bullet {
        line_start + indent
    } else {
        range.start
    };
    Some((from, range.start + 1, range.end, checked))
}

/// GFM's extended autolinks that pulldown-cmark leaves as text: `http://`, `https://` and `www.`
/// at the start of a word, up to the next space or `<`, without trailing punctuation and without
/// a closing parenthesis that has no opening one in the URL.
fn bare_urls(text: &str, opaque: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut sorted: Vec<Range<usize>> = opaque.to_vec();
    sorted.sort_by_key(|r| r.start);
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    let mut skip = 0;
    while at < bytes.len() {
        while skip < sorted.len() && sorted[skip].end <= at {
            skip += 1;
        }
        // Sorted by start, nested ones inside their outer range: only the first one can hold `at`.
        if let Some(r) = sorted.get(skip).filter(|r| r.start <= at) {
            at = r.end;
            continue;
        }
        let starts = ["https://", "http://", "www."].iter().find(|p| {
            bytes[at..].len() >= p.len()
                && bytes[at..at + p.len()].eq_ignore_ascii_case(p.as_bytes())
        });
        let boundary = at == 0
            || matches!(
                bytes[at - 1],
                b' ' | b'\t' | b'\n' | b'*' | b'_' | b'~' | b'('
            );
        if let (Some(prefix), true) = (starts, boundary) {
            if let Some(end) = url_end(text, at, prefix.len()) {
                // A URL never runs into code or a link that follows it.
                let next = sorted.partition_point(|r| r.start <= at);
                let end = sorted
                    .get(next)
                    .filter(|r| r.start < end)
                    .map_or(end, |r| r.start);
                found.push(at..end);
                at = end;
                continue;
            }
        }
        at += text[at..].chars().next().map_or(1, char::len_utf8);
    }
    found
}

/// Where a URL that starts at `start` with a prefix of `prefix` bytes ends, or `None` when no
/// valid domain follows the prefix.
fn url_end(text: &str, start: usize, prefix: usize) -> Option<usize> {
    let rest = &text[start..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '<')
        .unwrap_or(rest.len());
    let mut url = &rest[..end];
    loop {
        let trimmed = url.trim_end_matches(['?', '!', '.', ',', ':', '*', '_', '~', '\'', '"']);
        let trimmed = if trimmed.ends_with(')')
            && trimmed.matches(')').count() > trimmed.matches('(').count()
        {
            &trimmed[..trimmed.len() - 1]
        } else {
            trimmed
        };
        if trimmed.len() == url.len() {
            break;
        }
        url = trimmed;
    }
    let domain_end = url[prefix..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |i| prefix + i);
    let domain = &url[prefix..domain_end];
    let valid = !domain.is_empty()
        && domain
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !domain.starts_with('.')
        && (url[..prefix].eq_ignore_ascii_case("www.")
            || domain.contains('.')
            || domain == "localhost");
    valid.then_some(start + url.len())
}

/// The layers as runs in UTF-16 positions, and the tasks with them.
fn flatten(text: &str, layers: &Layers, tasks: &[(usize, usize, usize, bool)]) -> Styled {
    let mut offsets: Vec<usize> = Vec::with_capacity(layers.items.len() * 2 + tasks.len() * 3 + 1);
    for &(from, to, _) in &layers.items {
        offsets.push(from);
        offsets.push(to);
    }
    for &(from, mark, to, _) in tasks {
        offsets.extend([from, mark, to]);
    }
    offsets.push(text.len());
    let units = Utf16Map::new(text, offsets);
    let length = units.get(text.len());

    let mut events: Vec<(usize, i32, Attr)> = Vec::with_capacity(layers.items.len() * 2);
    for &(from, to, attr) in &layers.items {
        events.push((units.get(from), 1, attr));
        events.push((units.get(to), -1, attr));
    }
    events.sort_by_key(|&(at, _, _)| at);

    let mut counts = [0i32; ATTRS];
    let mut runs: Vec<Run> = Vec::new();
    let mut at = 0;
    let mut i = 0;
    while at < length {
        while i < events.len() && events[i].0 <= at {
            counts[events[i].2.index()] += events[i].1;
            i += 1;
        }
        let next = events.get(i).map_or(length, |e| e.0.min(length));
        let style = style_of(&counts);
        match runs.last_mut() {
            Some(last) if last.style == style => last.to = next,
            _ => runs.push(Run {
                from: at,
                to: next,
                style,
            }),
        }
        at = next;
    }
    let tasks = tasks
        .iter()
        .map(|&(from, mark, to, checked)| TaskBox {
            from: units.get(from),
            to: units.get(to),
            mark: units.get(mark),
            checked,
        })
        .collect();
    Styled { runs, tasks }
}

fn style_of(counts: &[i32; ATTRS]) -> Style {
    let on = |attr: Attr| counts[attr.index()] > 0;
    let tone = if on(Attr::Hidden) {
        Tone::Hidden
    } else if on(Attr::Muted) {
        Tone::Muted
    } else if on(Attr::Accent) {
        Tone::Accent
    } else {
        Tone::Text
    };
    let size = if on(Attr::Largest) {
        Size::Largest
    } else if on(Attr::Larger) {
        Size::Larger
    } else {
        Size::Normal
    };
    Style {
        bold: on(Attr::Bold),
        italic: on(Attr::Italic),
        strike: on(Attr::Strike),
        underline: on(Attr::Underline),
        mono: on(Attr::Mono),
        tone,
        size,
    }
}

/// Byte offsets of a text mapped to UTF-16 positions in one pass over the text.
struct Utf16Map {
    bytes: Vec<usize>,
    units: Vec<usize>,
}

impl Utf16Map {
    fn new(text: &str, mut offsets: Vec<usize>) -> Self {
        offsets.sort_unstable();
        offsets.dedup();
        let mut units = Vec::with_capacity(offsets.len());
        let mut count = 0;
        let mut byte = 0;
        let source = text.as_bytes();
        for &offset in &offsets {
            let offset = offset.min(source.len());
            while byte < offset {
                let b = source[byte];
                // A lead byte starts a character; four-byte characters take two UTF-16 units.
                if b & 0xc0 != 0x80 {
                    count += if b >= 0xf0 { 2 } else { 1 };
                }
                byte += 1;
            }
            units.push(count);
        }
        Utf16Map {
            bytes: offsets,
            units,
        }
    }

    fn get(&self, byte: usize) -> usize {
        match self.bytes.binary_search(&byte) {
            Ok(i) => self.units[i],
            // Every offset asked for was given to `new`; the nearest below is a safe answer.
            Err(i) => i.checked_sub(1).map_or(0, |i| self.units[i]),
        }
    }
}

/// What one edit did to a text, in UTF-16 positions: at `at`, `removed` units gave way to
/// `inserted` new ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub at: usize,
    pub removed: usize,
    pub inserted: usize,
}

/// The change between two versions of a text, from their common start and end; `None` when they
/// are equal.
pub fn text_change(old: &[u16], new: &[u16]) -> Option<Change> {
    if old == new {
        return None;
    }
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    Some(Change {
        at: prefix,
        removed: old.len() - prefix - suffix,
        inserted: new.len() - prefix - suffix,
    })
}

/// `runs` after `change`: the parts before the change stay, the parts after it move by the
/// change's length, and the changed span is left out (a gap: nothing is known about the look
/// RichEdit gave the inserted text).
pub fn shift_runs(runs: &[Run], change: Change) -> Vec<Run> {
    let removed_end = change.at + change.removed;
    let mut out = Vec::with_capacity(runs.len() + 1);
    for r in runs {
        if r.from < change.at {
            out.push(Run {
                from: r.from,
                to: r.to.min(change.at),
                style: r.style,
            });
        }
        if r.to > removed_end {
            out.push(Run {
                from: r.from.max(removed_end) - change.removed + change.inserted,
                to: r.to - change.removed + change.inserted,
                style: r.style,
            });
        }
    }
    out
}

/// The task boxes after `change`; a box the change touched is gone until the next styling.
pub fn shift_tasks(tasks: &[TaskBox], change: Change) -> Vec<TaskBox> {
    let removed_end = change.at + change.removed;
    let delta = |pos: usize| pos - change.removed + change.inserted;
    tasks
        .iter()
        .filter_map(|t| {
            if t.to <= change.at {
                Some(*t)
            } else if t.from >= removed_end {
                Some(TaskBox {
                    from: delta(t.from),
                    to: delta(t.to),
                    mark: delta(t.mark),
                    checked: t.checked,
                })
            } else {
                None
            }
        })
        .collect()
}

/// `runs` with the spans of `holes` cut out (both sorted, neither overlapping itself): what is
/// known to be shown when the runs of `holes` have not been applied yet.
pub fn without(runs: &[Run], holes: &[Run]) -> Vec<Run> {
    if holes.is_empty() {
        return runs.to_vec();
    }
    let mut out = Vec::with_capacity(runs.len() + holes.len());
    let mut h = 0;
    for r in runs {
        let mut at = r.from;
        while at < r.to {
            while h < holes.len() && holes[h].to <= at {
                h += 1;
            }
            match holes.get(h) {
                Some(hole) if hole.from <= at => at = hole.to.min(r.to).max(at),
                Some(hole) if hole.from < r.to => {
                    out.push(Run {
                        from: at,
                        to: hole.from,
                        style: r.style,
                    });
                    at = hole.from;
                }
                _ => {
                    out.push(Run {
                        from: at,
                        to: r.to,
                        style: r.style,
                    });
                    at = r.to;
                }
            }
        }
    }
    out
}

/// The runs the editor has to apply so that its text, styled as `old` before `change`, shows
/// `new`: every part of `new` whose style differs from what the shifted `old` says, and every
/// part `old` knows nothing about (a gap, such as the text the change inserted, whose look
/// RichEdit took from a neighbor). Adjacent pieces of the same style are joined, so one run is
/// one call.
pub fn runs_to_apply(old: &[Run], change: Option<Change>, new: &[Run]) -> Vec<Run> {
    let known = match change {
        None => old.to_vec(),
        Some(c) => shift_runs(old, c),
    };
    let mut out: Vec<Run> = Vec::new();
    let mut k = 0;
    for run in new {
        let mut at = run.from;
        while at < run.to {
            while k < known.len() && known[k].to <= at {
                k += 1;
            }
            let (piece_end, same) = match known.get(k) {
                Some(old) if old.from <= at => (old.to.min(run.to), old.style == run.style),
                Some(old) => (old.from.min(run.to), false),
                None => (run.to, false),
            };
            if !same {
                match out.last_mut() {
                    Some(last) if last.to == at && last.style == run.style => last.to = piece_end,
                    _ => out.push(Run {
                        from: at,
                        to: piece_end,
                        style: run.style,
                    }),
                }
            }
            at = piece_end;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    /// The style at UTF-16 position `pos`.
    fn at(styled: &Styled, pos: usize) -> Style {
        styled
            .runs
            .iter()
            .find(|r| r.from <= pos && pos < r.to)
            .map(|r| r.style)
            .unwrap_or_else(|| panic!("no run at {pos}"))
    }

    /// The style of the first character of `needle` in `text`.
    fn of(text: &str, styled: &Styled, needle: &str) -> Style {
        let byte = text
            .find(needle)
            .unwrap_or_else(|| panic!("{needle} missing"));
        at(styled, super::super::utf16::len(&text[..byte]))
    }

    fn plain() -> Style {
        Style::default()
    }

    fn muted() -> Style {
        Style {
            tone: Tone::Muted,
            ..Style::default()
        }
    }

    fn assert_covering(text: &str, styled: &Styled) {
        let len = super::super::utf16::len(text);
        if len == 0 {
            assert!(styled.runs.is_empty());
            return;
        }
        assert_eq!(styled.runs.first().map(|r| r.from), Some(0));
        assert_eq!(styled.runs.last().map(|r| r.to), Some(len));
        for pair in styled.runs.windows(2) {
            assert_eq!(pair[0].to, pair[1].from, "gap in {text:?}");
            assert_ne!(pair[0].style, pair[1].style, "unjoined runs in {text:?}");
        }
    }

    #[test]
    fn plain_text_is_one_plain_run() {
        let styled = style("Einkauf für Samstag");
        assert_eq!(
            styled.runs,
            [Run {
                from: 0,
                to: 19,
                style: plain()
            }]
        );
        assert!(style("").runs.is_empty());
    }

    #[test]
    fn headings_are_bold_and_sized_with_muted_marks() {
        let text = "# Eins\n## Zwei\n### Drei\n#### Vier\ntext";
        let s = style(text);
        assert_covering(text, &s);
        let h1 = of(text, &s, "Eins");
        assert!(h1.bold && h1.size == Size::Largest && h1.tone == Tone::Text);
        let mark = at(&s, 0);
        assert!(mark.bold && mark.size == Size::Largest && mark.tone == Tone::Muted);
        assert_eq!(of(text, &s, "Zwei").size, Size::Larger);
        let h3 = of(text, &s, "Drei");
        assert!(h3.bold && h3.size == Size::Normal);
        assert!(of(text, &s, "Vier").bold);
        assert_eq!(of(text, &s, "text"), plain());
        // The line break after a heading keeps the plain look.
        assert_eq!(at(&s, 6), plain());
    }

    #[test]
    fn closing_hashes_and_setext_underlines_are_marks() {
        let text = "# Titel #\n\nZwei\n===\n";
        let s = style(text);
        assert_eq!(at(&s, 8).tone, Tone::Muted);
        assert_eq!(at(&s, 7).tone, Tone::Text);
        let setext = of(text, &s, "Zwei");
        assert!(setext.bold && setext.size == Size::Largest);
        assert_eq!(of(text, &s, "===").tone, Tone::Muted);
    }

    #[test]
    fn emphasis_strong_and_strike_with_their_marks() {
        let text = "a **fett** *schräg* ~~weg~~ _auch_";
        let s = style(text);
        assert_covering(text, &s);
        let bold = of(text, &s, "fett");
        assert!(bold.bold && bold.tone == Tone::Text);
        let marks = of(text, &s, "**");
        assert!(marks.bold && marks.tone == Tone::Muted);
        assert!(of(text, &s, "schräg").italic);
        assert!(of(text, &s, "weg").strike);
        assert_eq!(of(text, &s, "~~").tone, Tone::Muted);
        assert!(of(text, &s, "auch").italic);
        assert_eq!(of(text, &s, "_auch").tone, Tone::Muted);
    }

    // lezer's `markdownLanguage` has Subscript and Superscript: `~a~` is no strike there, and
    // both show as plain text with muted marks.
    #[test]
    fn sub_and_superscript_are_no_strike() {
        let text = "a ~2~ und ^3^ und ~~weg~~";
        let s = style(text);
        assert_covering(text, &s);
        assert_eq!(of(text, &s, "2~"), plain());
        assert_eq!(of(text, &s, "~2"), muted());
        assert_eq!(of(text, &s, "3^"), plain());
        assert_eq!(of(text, &s, "^3"), muted());
        assert!(of(text, &s, "weg").strike);
        // Inside a word pulldown-cmark reads neither (lezer would mute the marks): plain text.
        let word = "H~2~O";
        assert_eq!(
            style(word).runs,
            [Run {
                from: 0,
                to: 5,
                style: plain()
            }]
        );
    }

    #[test]
    fn nested_emphasis_adds_up() {
        let text = "**fett *und schräg* fett** ***beides***";
        let s = style(text);
        let both = of(text, &s, "und");
        assert!(both.bold && both.italic);
        let outer = of(text, &s, "fett");
        assert!(outer.bold && !outer.italic);
        let triple = of(text, &s, "beides");
        assert!(triple.bold && triple.italic);
    }

    #[test]
    fn unfinished_marks_while_typing_stay_plain() {
        for text in [
            "**fett", "*schr", "~~weg", "`code", "[link", "# ", "#", "- ", "> ",
        ] {
            let s = style(text);
            assert_covering(text, &s);
            assert!(
                s.runs
                    .iter()
                    .all(|r| !r.style.bold || text.starts_with('#')),
                "{text:?}"
            );
            assert!(s
                .runs
                .iter()
                .all(|r| !r.style.italic || text.starts_with('>')));
            assert!(s.tasks.is_empty());
        }
        // The heading mark alone is a heading already, muted and large.
        let s = style("# ");
        assert_eq!(at(&s, 0).tone, Tone::Muted);
        assert_eq!(at(&s, 0).size, Size::Largest);
    }

    #[test]
    fn links_and_urls_are_accented_and_underlined() {
        let text = "Siehe [die Seite](https://example.com) und https://hangar.dev/a_b. Ende";
        let s = style(text);
        assert_covering(text, &s);
        let label = of(text, &s, "die Seite");
        assert!(label.underline && label.tone == Tone::Accent);
        assert_eq!(of(text, &s, "[die").tone, Tone::Muted);
        assert_eq!(of(text, &s, "](").tone, Tone::Muted);
        let url = of(text, &s, "example");
        assert!(url.underline && url.tone == Tone::Accent);
        let bare = of(text, &s, "hangar.dev");
        assert!(bare.underline && bare.tone == Tone::Accent);
        // The full stop after the bare URL is not part of it.
        assert_eq!(of(text, &s, ". Ende"), plain());
        assert!(of(text, &s, "a_b").underline);
    }

    #[test]
    fn bare_urls_need_a_word_start_and_a_domain() {
        let text = "xhttps://no www.ja.de (https://klammer.de/x) http://";
        let s = style(text);
        assert_eq!(of(text, &s, "xhttps"), plain());
        assert!(of(text, &s, "www.ja.de").underline);
        assert!(of(text, &s, "klammer").underline);
        assert_eq!(of(text, &s, ") http"), plain());
        assert_eq!(of(text, &s, "http://").tone, Tone::Text);
        let autolink = "<https://a.de>";
        let s = style(autolink);
        assert_eq!(at(&s, 0).tone, Tone::Muted);
        assert_eq!(at(&s, 1).tone, Tone::Accent);
    }

    #[test]
    fn code_is_monospace_with_muted_ticks_and_hides_no_urls() {
        let text = "a `b https://x.de` c\n\n```rust\nlet x = 1;\n```\n";
        let s = style(text);
        assert_covering(text, &s);
        let code = of(text, &s, "b https");
        assert!(code.mono && !code.underline);
        assert_eq!(of(text, &s, "`b").tone, Tone::Muted);
        assert!(of(text, &s, "let").mono);
        // As lezer's `CodeText`: only the code is monospace, the fences keep the body face.
        let fence = of(text, &s, "```rust");
        assert!(!fence.mono && fence.tone == Tone::Muted);
        // The info string is no mark.
        assert_eq!(of(text, &s, "rust"), plain());
        let closing = text.rfind("```").unwrap();
        assert_eq!(at(&s, closing), muted());
        // An unclosed fence: everything after its line is code.
        let open = "```
let y;
";
        let s = style(open);
        assert!(!at(&s, 0).mono && of(open, &s, "let").mono);
        // Inside a code block nothing else is styled.
        let block = "```\n**x** - [ ] y\n```";
        let s = style(block);
        assert!(!of(block, &s, "x").bold);
        assert!(s.tasks.is_empty());
    }

    #[test]
    fn quotes_are_italic_with_muted_marks() {
        let text = "> zitiert\n> > tiefer\nnormal";
        let s = style(text);
        assert_eq!(
            at(&s, 0),
            Style {
                italic: true,
                ..muted()
            }
        );
        assert!(of(text, &s, "zitiert").italic);
        assert_eq!(of(text, &s, "> tiefer").tone, Tone::Muted);
        assert!(of(text, &s, "tiefer").italic);
        // A lazy line belongs to the quote in CommonMark.
        assert!(of(text, &s, "normal").italic);
        let s = style("> a\n\nnormal");
        assert_eq!(of("> a\n\nnormal", &s, "normal"), plain());
    }

    #[test]
    fn list_markers_and_rules_are_muted() {
        let text = "- eins\n* zwei\n12. drei\n\n---\n";
        let s = style(text);
        assert_eq!(at(&s, 0), muted());
        assert_eq!(of(text, &s, "eins"), plain());
        assert_eq!(of(text, &s, "* zwei"), muted());
        assert_eq!(of(text, &s, "12."), muted());
        assert_eq!(of(text, &s, ". drei"), muted());
        assert_eq!(of(text, &s, " drei"), plain());
        assert_eq!(of(text, &s, "---"), muted());
    }

    #[test]
    fn tasks_take_the_bullet_and_strike_the_finished_rest() {
        let text = "- [ ] offen\n- [x] fertig\n1. [X] nummer\n  * [ ] tief";
        let s = style(text);
        assert_eq!(
            s.tasks,
            [
                TaskBox {
                    from: 0,
                    to: 5,
                    mark: 3,
                    checked: false
                },
                TaskBox {
                    from: 12,
                    to: 17,
                    mark: 15,
                    checked: true
                },
                // A number stays visible; the box covers the marker only.
                TaskBox {
                    from: 28,
                    to: 31,
                    mark: 29,
                    checked: true
                },
                TaskBox {
                    from: 41,
                    to: 46,
                    mark: 44,
                    checked: false
                },
            ]
        );
        assert_eq!(at(&s, 0).tone, Tone::Hidden);
        assert_eq!(at(&s, 4).tone, Tone::Hidden);
        assert_eq!(of(text, &s, " offen"), plain());
        let done = of(text, &s, "fertig");
        assert!(done.strike && done.tone == Tone::Muted);
        assert!(of(text, &s, " fertig").strike);
        assert_eq!(of(text, &s, "1."), muted());
        assert!(of(text, &s, "nummer").strike);
        assert_eq!(s.task_at(3), Some(s.tasks[0]));
        assert_eq!(s.task_at(5), None);
        assert_eq!(s.tasks_in(6, 13), &s.tasks[1..2]);
        assert_eq!(s.tasks_in(0, 100).len(), 4);
    }

    #[test]
    fn a_task_needs_a_space_after_its_box_as_lezer_reads_it() {
        assert!(style("- [ ]").tasks.is_empty());
        assert!(style("- [x]done").tasks.is_empty());
        assert_eq!(style("- [ ] ").tasks.len(), 1);
        // Inside a quote the bullet is not taken, as the editor's line test fails there.
        let quoted = style("> - [ ] a");
        assert_eq!(quoted.tasks[0].from, 4);
    }

    #[test]
    fn positions_are_utf16_units_with_umlauts_and_emoji() {
        let text = "\u{1f44d} **ä** 日本 - [ ] x";
        let s = style("\u{1f44d} **ä** 日本\n- [ ] x");
        assert_covering("\u{1f44d} **ä** 日本\n- [ ] x", &s);
        // The thumbs up takes two units, so the bold mark starts at 3.
        assert_eq!(at(&s, 3).tone, Tone::Muted);
        assert!(at(&s, 5).bold && at(&s, 5).tone == Tone::Text);
        assert_eq!(s.tasks[0].from, 12);
        assert_eq!(s.tasks[0].mark, 15);
        let _ = text;
    }

    #[test]
    fn text_change_finds_the_edit() {
        assert_eq!(text_change(&u("abc"), &u("abc")), None);
        assert_eq!(
            text_change(&u("abc"), &u("abxc")),
            Some(Change {
                at: 2,
                removed: 0,
                inserted: 1
            })
        );
        assert_eq!(
            text_change(&u("aaa"), &u("aa")),
            Some(Change {
                at: 2,
                removed: 1,
                inserted: 0
            })
        );
        // Common start and end only, not the smallest diff: "Wort" and "rt**" differ.
        assert_eq!(
            text_change(&u("ein Wort"), &u("ein **Wort**")),
            Some(Change {
                at: 4,
                removed: 4,
                inserted: 8
            })
        );
        assert_eq!(
            text_change(&u(""), &u("neu")),
            Some(Change {
                at: 0,
                removed: 0,
                inserted: 3
            })
        );
    }

    #[test]
    fn only_changed_and_inserted_runs_are_applied() {
        let before = "a **b** c";
        let old = style(before).runs;
        // Nothing known yet: everything is applied.
        assert_eq!(runs_to_apply(&[], None, &old), old);
        // Unchanged text: nothing.
        assert!(runs_to_apply(&old, None, &old).is_empty());
        // Typing a plain letter at the end: only the new letter.
        let after = "a **b** cd";
        let change = text_change(&u(before), &u(after));
        let new = style(after).runs;
        assert_eq!(
            runs_to_apply(&old, change, &new),
            [Run {
                from: 9,
                to: 10,
                style: plain()
            }]
        );
        // Typing in front shifts everything, yet only the inserted letter is applied.
        let after = "xa **b** c";
        let change = text_change(&u(before), &u(after));
        let new = style(after).runs;
        assert_eq!(
            runs_to_apply(&old, change, &new),
            [Run {
                from: 0,
                to: 1,
                style: plain()
            }]
        );
        // Closing a mark restyles what it now covers, beyond the typed characters.
        let before = "**fett";
        let after = "**fett**";
        let old = style(before).runs;
        let new = style(after).runs;
        let applied = runs_to_apply(&old, text_change(&u(before), &u(after)), &new);
        assert!(applied
            .iter()
            .any(|r| r.from <= 2 && r.to >= 6 && r.style.bold));
        assert!(applied
            .iter()
            .any(|r| r.from == 0 && r.style.tone == Tone::Muted));
    }

    fn run(from: usize, to: usize, style: Style) -> Run {
        Run { from, to, style }
    }

    #[test]
    fn shifting_leaves_a_gap_where_the_text_changed() {
        let bold = Style {
            bold: true,
            ..Style::default()
        };
        let runs = [run(0, 4, plain()), run(4, 8, bold), run(8, 10, plain())];
        let change = Change {
            at: 5,
            removed: 2,
            inserted: 3,
        };
        assert_eq!(
            shift_runs(&runs, change),
            [
                run(0, 4, plain()),
                run(4, 5, bold),
                run(8, 9, bold),
                run(9, 11, plain())
            ]
        );
        let tasks = [
            TaskBox {
                from: 0,
                to: 3,
                mark: 1,
                checked: false,
            },
            TaskBox {
                from: 4,
                to: 7,
                mark: 5,
                checked: true,
            },
            TaskBox {
                from: 9,
                to: 12,
                mark: 10,
                checked: false,
            },
        ];
        let shifted = shift_tasks(&tasks, change);
        assert_eq!(shifted.len(), 2);
        assert_eq!(
            (shifted[1].from, shifted[1].mark, shifted[1].to),
            (10, 11, 13)
        );
    }

    #[test]
    fn holes_cut_out_what_is_not_applied_yet() {
        let runs = [run(0, 10, plain()), run(10, 20, muted())];
        let holes = [
            run(2, 4, muted()),
            run(9, 12, plain()),
            run(19, 25, plain()),
        ];
        assert_eq!(
            without(&runs, &holes),
            [run(0, 2, plain()), run(4, 9, plain()), run(12, 19, muted())]
        );
        assert_eq!(without(&runs, &[]), runs);
        // What a hole leaves unknown is applied again by the next comparison.
        let known = without(&runs, &holes);
        let again = runs_to_apply(&known, None, &runs);
        assert_eq!(
            again,
            [
                run(2, 4, plain()),
                run(9, 10, plain()),
                run(10, 12, muted()),
                run(19, 20, muted())
            ]
        );
    }

    #[test]
    fn opening_a_fence_restyles_the_rest() {
        let before = "a\n**b**\n";
        let after = "```\na\n**b**\n";
        let old = style(before).runs;
        let new = style(after).runs;
        let applied = runs_to_apply(&old, text_change(&u(before), &u(after)), &new);
        let covered: usize = applied.iter().map(|r| r.to - r.from).sum();
        assert!(covered >= 8, "{applied:?}");
        // The code after the fence line turns monospace; the fence itself is a muted mark.
        assert!(applied.iter().filter(|r| r.from >= 4).all(|r| r.style.mono));
        assert!(applied
            .iter()
            .any(|r| r.from == 0 && r.style.tone == Tone::Muted));
    }

    #[test]
    fn a_long_note_styles_quickly_enough() {
        let block =
            "# Titel\n- [ ] **fett** und *schräg* mit `code` https://x.de\n> Zitat ~~weg~~\n\n";
        let text = block.repeat(1_048_576 / block.len());
        let started = std::time::Instant::now();
        let s = style(&text);
        let elapsed = started.elapsed();
        assert_covering(&text, &s);
        assert_eq!(s.tasks.len(), 1_048_576 / block.len());
        // A generous bound for debug builds on a slow machine; the release figure is in the wiki.
        assert!(elapsed.as_secs() < 20, "{elapsed:?}");
    }
}
