//! Reading a model's answer (ADR 0050). Small local models keep to the format only roughly, so
//! everything here errs towards "a chat answer": what is not clearly one new text never replaces
//! the note. A tag counts only alone on its line and outside a code fence; tags the note itself
//! holds are its text. Every step reads the answer once: it grows to 2 MiB and is read per poll.

use std::collections::HashSet;

/// Which text a block replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Note,
    Selection,
}

impl Kind {
    fn open(self) -> &'static str {
        match self {
            Self::Note => "<note>",
            Self::Selection => "<selection>",
        }
    }

    fn close(self) -> &'static str {
        match self {
            Self::Note => "</note>",
            Self::Selection => "</selection>",
        }
    }
}

const KINDS: [Kind; 2] = [Kind::Note, Kind::Selection];
const THINK: [(&str, &str); 2] = [("<think>", "</think>"), ("<thinking>", "</thinking>")];
/// Fences nested deeper than this are not followed.
const MAX_FENCES: usize = 32;

#[derive(Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    pub text: String,
    /// The closing tag came: only then is the block a whole new text.
    pub closed: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// What is said to the person, without any block.
    pub reply: String,
    pub block: Option<Block>,
    /// The model is inside its thinking.
    pub thinking: bool,
}

/// The code fences open at a line.
#[derive(Default)]
pub(super) struct Fences(Vec<(u8, usize)>);

/// The fence a line is: its character, its length and what follows.
fn fence(line: &str) -> Option<(u8, usize, &str)> {
    let line = line.trim_start();
    let mark = *line.as_bytes().first()?;
    if mark != b'`' && mark != b'~' {
        return None;
    }
    let length = line.bytes().take_while(|b| *b == mark).count();
    (length >= 3).then(|| (mark, length, line[length..].trim()))
}

impl Fences {
    pub(super) fn inside(&self) -> bool {
        !self.0.is_empty()
    }

    /// Takes in one line; `true` when the line itself opened a fence at the top level.
    pub(super) fn feed(&mut self, line: &str) -> bool {
        let Some((mark, length, info)) = fence(line) else {
            return false;
        };
        match self.0.last() {
            None => {
                self.0.push((mark, length));
                return true;
            }
            Some(&(open, least)) if open == mark => {
                if info.is_empty() && length >= least {
                    self.0.pop();
                } else if !info.is_empty() && self.0.len() < MAX_FENCES {
                    self.0.push((mark, length));
                }
            }
            Some(_) => {}
        }
        false
    }
}

/// The lines of `text` with where each starts and ends (without its line break).
fn lines(text: &str) -> impl Iterator<Item = (usize, usize, &str)> {
    let mut at = 0;
    text.split_inclusive('\n').map(move |full| {
        let start = at;
        at += full.len();
        let line = full.strip_suffix('\n').unwrap_or(full);
        (start, start + line.len(), line)
    })
}

/// Whether the text has a line that is `tag` and nothing else.
fn holds(text: &str, tag: &str) -> bool {
    text.lines().any(|line| line.trim() == tag)
}

/// Removes the thinking: blocks at the start, and all up to a closing tag whose opening one the
/// server's template left out. `true`: the model is still thinking.
fn drop_thinking(text: &mut String, note: &str) -> bool {
    // Cut once at the end: taking block after block off the front would copy the rest each time.
    let mut over = 0;
    loop {
        let rest = text[over..].trim_start();
        let Some((open, close)) = THINK.iter().find(|(open, _)| rest.starts_with(open)) else {
            break;
        };
        let inside = text.len() - rest.len() + open.len();
        match text[inside..].find(close) {
            Some(at) => over = inside + at + close.len(),
            None => return true,
        }
    }
    text.drain(..over);
    for (open, close) in THINK {
        if note.contains(close) {
            continue;
        }
        let mut cut = None;
        for (_, end, line) in lines(text) {
            let line = line.trim_end();
            if line.ends_with(close) && !line.contains(open) {
                cut = Some(end);
            }
        }
        if let Some(cut) = cut {
            text.drain(..cut);
        }
    }
    false
}

fn wrapper(line: &str) -> bool {
    fence(line).is_some_and(|(_, _, info)| info == "markdown" || info == "md")
}

/// The inside of a ```` ```markdown ```` fence that holds everything. While the answer still
/// comes, the opening line alone is taken off.
fn unwrap_fence(text: &str, done: bool) -> Option<&str> {
    let (first, rest) = text.split_once('\n')?;
    if !wrapper(first) {
        return None;
    }
    let mut fences = Fences::default();
    fences.feed(first);
    for (start, end, line) in lines(rest) {
        fences.feed(line);
        if !fences.inside() {
            let last = rest[end..].trim().is_empty();
            return last.then(|| rest[..start].strip_suffix('\n').unwrap_or(&rest[..start]));
        }
    }
    (!done).then_some(rest)
}

/// The end of `text` without a beginning of `tag` still on its way.
fn without_partial<'a>(text: &'a str, tag: &str) -> &'a str {
    for length in (1..tag.len()).rev() {
        if let Some(head) = text.strip_suffix(&tag[..length]) {
            return head;
        }
    }
    text
}

fn chat(text: &str) -> Answer {
    Answer {
        reply: text.trim().to_owned(),
        ..Answer::default()
    }
}

/// The lines of the note that could be tags, looked up once for the whole answer.
fn tag_lines(note: &str) -> HashSet<&str> {
    note.lines()
        .map(str::trim)
        .filter(|line| line.starts_with('<'))
        .collect()
}

/// Whether a line of `text` outside code fences is a tag that belongs to no block here.
fn stray_tags(text: &str, note: &HashSet<&str>) -> bool {
    let mut fences = Fences::default();
    lines(text).any(|(_, _, line)| {
        let tag = line.trim();
        let inside = fences.inside();
        fences.feed(line);
        !inside
            && (KINDS
                .iter()
                .any(|kind| tag == kind.open() || tag == kind.close())
                || THINK
                    .iter()
                    .any(|(open, close)| tag == *open || tag == *close))
            && !note.contains(tag)
    })
}

/// Where the block's closing tag stands in `rest`: the start and end of its line.
fn closing(rest: &str, kind: Kind, note: &str) -> Option<(usize, usize)> {
    let close = kind.close();
    let mut fences = Fences::default();
    let (mut outside, mut first, mut last) = (None, None, None);
    for (start, end, line) in lines(rest) {
        if line.trim() == close {
            first = first.or(Some((start, end)));
            last = Some((start, end));
            if !fences.inside() {
                outside = outside.or(Some((start, end)));
            }
        }
        fences.feed(line);
    }
    if holds(note, close) {
        return last;
    }
    // A note with a fence left open keeps the model's copy of it open too.
    let mut read = Fences::default();
    note.lines().for_each(|line| {
        read.feed(line);
    });
    outside.or(if read.inside() { first } else { None })
}

/// An answer that is only ever text (a question over all notes): without its thinking, and no
/// tag in it means anything.
pub fn plain(raw: &str, done: bool) -> Answer {
    let mut text = raw.replace("\r\n", "\n");
    if drop_thinking(&mut text, "") {
        return Answer {
            thinking: true,
            ..Answer::default()
        };
    }
    let mut reply = text.trim();
    if !done {
        reply = without_partial(reply, "<think>");
    }
    chat(reply)
}

/// Reads the answer so far. `done`: no more text comes. `note`: what the model read; `part`: the
/// part of it that a block replaces (the selection, else all of it).
pub fn read(raw: &str, done: bool, note: &str, part: &str) -> Answer {
    let mut text = raw.replace("\r\n", "\n");
    if drop_thinking(&mut text, note) {
        return Answer {
            thinking: true,
            ..Answer::default()
        };
    }
    let mut text = text.trim();
    if let Some(inner) = unwrap_fence(text, done) {
        let first = inner.trim_start().lines().next().unwrap_or_default().trim();
        if KINDS.iter().any(|kind| first == kind.open()) {
            text = inner.trim();
        }
    }
    let mut fences = Fences::default();
    let opener = lines(text).find_map(|(start, end, line)| {
        let inside = fences.inside();
        fences.feed(line);
        let kind = KINDS.into_iter().find(|kind| line.trim() == kind.open())?;
        (!inside).then_some((start, end, kind))
    });
    let Some((start, end, kind)) = opener else {
        let mut reply = text;
        if !done {
            for tag in [Kind::Note.open(), Kind::Selection.open(), "<think>"] {
                reply = without_partial(reply, tag);
            }
        }
        return chat(reply);
    };
    let before = &text[..start];
    let rest = text[end..].strip_prefix('\n').unwrap_or(&text[end..]);
    let (mut content, after, closed) = match closing(rest, kind, note) {
        Some((from, to)) => (&rest[..from], &rest[to..], true),
        None if done => (rest, "", false),
        None => (without_partial(rest, kind.close()), "", false),
    };
    content = content.strip_suffix('\n').unwrap_or(content);
    // Two answers in one, or tags left over: nothing says which text was meant.
    let held = tag_lines(note);
    if [before, after, content]
        .iter()
        .any(|text| stray_tags(text, &held))
    {
        return chat(text);
    }
    if !part.trim_start().starts_with("```") {
        content = unwrap_fence(content, done || closed).unwrap_or(content);
    }
    Answer {
        reply: format!("{}\n{}", before.trim(), after.trim())
            .trim()
            .to_owned(),
        block: Some(Block {
            kind,
            text: content.to_owned(),
            closed,
        }),
        thinking: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(raw: &str, done: bool) -> Answer {
        read(raw, done, "", "")
    }

    fn block(raw: &str) -> (Kind, String, bool, String) {
        let answer = plain(raw, true);
        let block = answer.block.expect("a block");
        (block.kind, block.text, block.closed, answer.reply)
    }

    fn text(raw: &str) -> Option<String> {
        plain(raw, true).block.map(|block| block.text)
    }

    #[test]
    fn a_clean_answer_gives_the_note_and_the_sentence() {
        assert_eq!(
            block("<note>\n# A\n\n- [ ] b\n</note>\nMade one task."),
            (
                Kind::Note,
                "# A\n\n- [ ] b".into(),
                true,
                "Made one task.".into()
            )
        );
    }

    #[test]
    fn thinking_and_a_markdown_wrapper_are_removed() {
        for raw in [
            "<think>\nI write <note> now.\n</think>\n<note>\nx\n</note>",
            "plan\n</think>\n<note>\nx\n</note>",
            "```markdown\n<note>\nx\n</note>\n```",
            "<note>\n```markdown\nx\n```\n</note>",
            "\r\n<note>\r\nx\r\n</note>\r\n",
        ] {
            assert_eq!(block(raw).1, "x", "{raw:?}");
        }
    }

    #[test]
    fn a_thinking_tag_inside_the_note_stays() {
        let note = "<think>mine</think>";
        let answer = read(&format!("<note>\n{note}\n</note>"), true, note, note);
        assert_eq!(answer.block.unwrap().text, note);
    }

    #[test]
    fn a_part_that_starts_with_a_fence_keeps_it() {
        let part = "```md\ncode\n```";
        let answer = read(&format!("<note>\n{part}\n</note>"), true, part, part);
        assert_eq!(answer.block.unwrap().text, part);
        // The note starts with a fence, the selection does not: its wrapper goes.
        let answer = read(
            "<selection>\n```md\nx\n```\n</selection>",
            true,
            "```\na\n```\nb",
            "b",
        );
        assert_eq!(answer.block.unwrap().text, "x");
    }

    #[test]
    fn without_tags_on_their_own_lines_it_is_a_chat_answer() {
        for raw in [
            "Just text.",
            "The tag <note> in a sentence.",
            "<note>x</note>",
            "```\ncode\n```",
            "<selecti",
        ] {
            assert_eq!(plain(raw, true).block, None, "{raw:?}");
        }
        assert_eq!(plain("Just text.", true).reply, "Just text.");
    }

    #[test]
    fn an_unclosed_block_is_marked() {
        let (_, text, closed, _) = block("<note>\nhalf");
        assert_eq!((text.as_str(), closed), ("half", false));
    }

    #[test]
    fn partial_tags_are_held_back_while_streaming() {
        assert_eq!(plain("<no", false).reply, "");
        assert_eq!(plain("<thi", false).reply, "");
        let streaming = plain("<note>\nabc\n</no", false);
        assert_eq!(streaming.block.unwrap().text, "abc");
        let thinking = plain("<think>hmm", false);
        assert!(thinking.thinking && thinking.reply.is_empty() && thinking.block.is_none());
    }

    #[test]
    fn tags_named_in_the_closing_sentence_do_not_stretch_the_block() {
        assert_eq!(
            text("<note>\nx\n</note>\nI used <note> and </note>."),
            Some("x".into())
        );
    }

    #[test]
    fn two_blocks_propose_nothing() {
        assert_eq!(text("<note>\na\n</note>\n<note>\nb\n</note>"), None);
    }

    #[test]
    fn thinking_without_its_opening_tag_is_still_thinking() {
        assert_eq!(
            text("Draft:\n<note>\ndraft\n</note>\n</think>\n<note>\nreal\n</note>"),
            Some("real".into())
        );
        assert_eq!(text("<note>\ndraft\n</note>\n</think>\nNo change."), None);
        assert_eq!(text("<note>\na\n</think>\n</note>\nb\n<think>"), None);
    }

    #[test]
    fn tags_the_note_itself_holds_are_text() {
        let note = "a\n</think>\n<note>\nb\n</note>";
        let answer = read(&format!("<note>\n{note}\n</note>"), true, note, note);
        assert_eq!(answer.block.map(|block| block.text), Some(note.into()));
    }

    #[test]
    fn a_tag_inside_a_code_fence_is_an_example() {
        let answer = plain("Like this:\n```xml\n<note>\nx\n</note>\n```", true);
        assert_eq!(answer.block, None);
        assert!(answer.reply.contains("<note>"));
        assert_eq!(text("```xml\n<note>\nx\n</note>\n```"), None);
    }

    #[test]
    fn a_code_block_the_person_asked_for_stays_one() {
        for raw in [
            "<selection>\n```bash\nls\n```\n</selection>",
            "<note>\n```\nls\n```\n</note>",
        ] {
            assert!(text(raw).unwrap().starts_with("```"), "{raw}");
        }
        // A wrapper named markdown that does not enclose everything is part of the text.
        assert_eq!(
            text("<note>\n```md\na\n```\nb\n```\nc\n```\n</note>"),
            Some("```md\na\n```\nb\n```\nc\n```".into())
        );
    }
}
