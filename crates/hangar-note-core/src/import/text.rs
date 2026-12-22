//! The text rules of the Markdown import (ADR 0029): how a file's bytes become a note's text and
//! title, and which links change on the way. Pure functions, no file system.
//!
//! - **Encoding.** UTF-8 with or without a byte order mark; anything else is skipped, never
//!   converted with losses ([`decode`]). Line breaks become `\n`, as a captured text's do
//!   (`capture.rs`) and as the editor writes them.
//! - **Front matter.** A YAML block between `---` lines at the very start is read line by line
//!   for `title:` only ([`front_matter`]), no YAML parser. It is removed when every key in it is
//!   one the app has no place for anyway ([`KNOWN_KEYS`]); with any other key it stays as written.
//! - **Title.** The front matter's `title:`, else the first `# ` heading outside code, else the
//!   file name without its extension ([`choose_title`]), cleaned like every other title.
//! - **Links.** Obsidian's `[[Target|Alias]]` and `[[Target#Heading]]` name a file, the app's
//!   `[[Title]]` a title. A link is rewritten to the title the imported note gets when its target
//!   names exactly one file of the same import ([`convert_links`]); every other one stays as
//!   written and is counted for the preview. Embeds (`![[...]]`, `![](...)`) stay as text and are
//!   counted: images are not imported.

use crate::images::without_images;
use crate::links::{self, fence};
use crate::naming::{is_title_control, without_invisible, JOINERS};
use crate::notes::{validate_title, MAX_TITLE_CHARS};

use super::SkipReason;

/// The UTF-8 byte order mark.
const BOM: &[u8] = b"\xEF\xBB\xBF";

/// Front matter keys whose block is removed: the title (which becomes the note's title), and
/// tags, aliases and a date, which the app has no place for and which only add noise above the
/// text. The source file keeps them.
pub const KNOWN_KEYS: [&str; 4] = ["title", "tags", "aliases", "date"];

/// Front matter is looked for in at most this many lines; a longer block is no front matter
/// anyone writes by hand, and the text stays as it is.
const MAX_FRONT_MATTER_LINES: usize = 200;

/// A file's bytes as a note's text: the byte order mark dropped, `\r\n` and a lone `\r` as `\n`.
/// Bytes that are not UTF-8 are refused ([`SkipReason::NotUtf8`]), never replaced.
pub fn decode(bytes: &[u8]) -> Result<String, SkipReason> {
    let body = bytes.strip_prefix(BOM).unwrap_or(bytes);
    let text = std::str::from_utf8(body).map_err(|_| SkipReason::NotUtf8)?;
    Ok(if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_owned()
    })
}

/// What the front matter at the start of a text says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontMatter {
    /// The value of its first `title:` key, if that is a plain or quoted one-line value.
    pub title: Option<String>,
    /// Every key is one of [`KNOWN_KEYS`]: the block may go.
    pub known_only: bool,
    /// A key other than `title` is in it (tags, aliases, a date): removing the block drops what
    /// the app has no place for, which the preview counts.
    pub beyond_title: bool,
    /// The byte offset of the text after the closing line.
    pub end: usize,
}

/// The front matter of `text` (after [`decode`]): a first line `---`, a closing line `---` or
/// `...` within [`MAX_FRONT_MATTER_LINES`]. `None` when the text does not start with one.
pub fn front_matter(text: &str) -> Option<FrontMatter> {
    let first_end = text.find('\n')?;
    if text[..first_end].trim_end() != "---" {
        return None;
    }
    let mut title = None;
    let mut known_only = true;
    let mut beyond_title = false;
    let mut in_key = false;
    let mut offset = first_end + 1;
    for _ in 0..MAX_FRONT_MATTER_LINES {
        if offset > text.len() {
            return None;
        }
        let rest = &text[offset..];
        let (line, next) = match rest.find('\n') {
            Some(at) => (&rest[..at], offset + at + 1),
            None => (rest, text.len() + 1),
        };
        let trimmed = line.trim_end();
        if trimmed == "---" || trimmed == "..." {
            return Some(FrontMatter {
                title,
                known_only,
                beyond_title,
                end: next.min(text.len()),
            });
        }
        let blank = trimmed.trim_start().is_empty() || trimmed.trim_start().starts_with('#');
        if blank {
            // Nothing to judge.
        } else if line.starts_with([' ', '\t']) || line.starts_with("- ") || trimmed == "-" {
            // An item or continuation of the key above; on its own it is no key at all.
            if !in_key {
                known_only = false;
            }
        } else if let Some((key, value)) = key_line(trimmed) {
            in_key = true;
            if !KNOWN_KEYS.contains(&key) {
                known_only = false;
            }
            if key != "title" {
                beyond_title = true;
            }
            if key == "title" && title.is_none() {
                title = scalar(value);
            }
        } else {
            in_key = false;
            known_only = false;
        }
        offset = next;
    }
    None
}

/// `key: value` with a plain key of ASCII letters, digits, `_` and `-`; the value may be empty.
fn key_line(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    let plain = !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    let separated = value.is_empty() || value.starts_with([' ', '\t']);
    (plain && separated).then_some((key, value))
}

/// A one-line YAML value as text: plain (up to a ` #` comment), single quoted (`''` is a quote)
/// or double quoted (only `\"` and `\\` as escapes). Block values, flow collections, anchors,
/// aliases, tags and anything this cannot read for sure give `None`.
fn scalar(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.starts_with(['|', '>', '[', '{', '&', '*', '!', '%', '@', '`']) {
        return None;
    }
    if let Some(inner) = value.strip_prefix('"') {
        let mut text = String::new();
        let mut chars = inner.chars();
        loop {
            match chars.next()? {
                '"' => break,
                '\\' => match chars.next()? {
                    escaped @ ('"' | '\\') => text.push(escaped),
                    _ => return None,
                },
                other => text.push(other),
            }
        }
        return after_quote(chars.as_str()).then_some(text);
    }
    if let Some(inner) = value.strip_prefix('\'') {
        let mut text = String::new();
        let mut chars = inner.chars().peekable();
        loop {
            match chars.next()? {
                '\'' if chars.peek() == Some(&'\'') => {
                    chars.next();
                    text.push('\'');
                }
                '\'' => break,
                other => text.push(other),
            }
        }
        let rest: String = chars.collect();
        return after_quote(&rest).then_some(text);
    }
    let plain = value.find(" #").map_or(value, |at| &value[..at]).trim_end();
    Some(plain.to_owned())
}

/// Only white space or a comment may follow a quoted value.
fn after_quote(rest: &str) -> bool {
    let rest = rest.trim();
    rest.is_empty() || rest.starts_with('#')
}

/// The text of the first level one heading (`# Title`, up to three spaces before it, a closing
/// run of `#` dropped) outside fenced code.
pub fn first_heading(text: &str) -> Option<String> {
    let mut open: Option<(u8, usize)> = None;
    for line in text.split('\n') {
        if let Some((kind, length)) = fence(line) {
            match open {
                None => open = Some((kind, length)),
                Some((was, at_least)) if kind == was && length >= at_least => open = None,
                Some(_) => {}
            }
            continue;
        }
        if open.is_some() {
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        if indent > 3 {
            continue;
        }
        let Some(rest) = line[indent..]
            .strip_prefix("# ")
            .or_else(|| line[indent..].strip_prefix("#\t"))
        else {
            continue;
        };
        let rest = rest.trim();
        let without = rest.trim_end_matches('#');
        let heading = if without.len() == rest.len() {
            rest
        } else if without.is_empty() || without.ends_with([' ', '\t']) {
            without.trim_end()
        } else {
            rest
        };
        if !heading.is_empty() {
            return Some(heading.to_owned());
        }
    }
    None
}

/// A title from text that was never meant as one: an image as its alternative text, invisible characters dropped, control
/// characters and line separators as spaces, cut to [`MAX_TITLE_CHARS`] (never leaving a joiner
/// at the end), then held to [`validate_title`]. `None` when nothing visible is left.
pub fn clean_title(raw: &str) -> Option<String> {
    let flat: String = without_invisible(&without_images(raw))
        .chars()
        .map(|c| if is_title_control(c) { ' ' } else { c })
        .collect();
    let cut: String = flat.trim().chars().take(MAX_TITLE_CHARS).collect();
    let cut = cut.trim_end_matches(|c: char| c.is_whitespace() || JOINERS.contains(&c));
    validate_title(cut).ok()
}

/// The note's title: the front matter's, the first heading's or the file name's, the first of
/// them that leaves a title once cleaned ([`clean_title`]).
pub fn choose_title(front: Option<&str>, heading: Option<&str>, stem: &str) -> Option<String> {
    [front, heading, Some(stem)]
        .into_iter()
        .flatten()
        .find_map(clean_title)
}

/// The text of a note and its title, as the import takes them from a decoded file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shaped {
    pub title: Option<String>,
    pub text: String,
    /// Front matter with more than a title was removed (tags, aliases, a date are gone).
    pub cleared: bool,
}

/// The front matter read and removed where it may be, then the title chosen from it, the first
/// heading or `stem`.
pub fn shape(text: &str, stem: &str) -> Shaped {
    let front = front_matter(text);
    let removed = front.as_ref().filter(|found| found.known_only);
    let body = removed.map_or(text, |found| text[found.end..].trim_start_matches('\n'));
    let after = front.as_ref().map_or(text, |found| &text[found.end..]);
    let heading = first_heading(after);
    Shaped {
        title: choose_title(
            front.as_ref().and_then(|found| found.title.as_deref()),
            heading.as_deref(),
            stem,
        ),
        text: body.to_owned(),
        cleared: removed.is_some_and(|found| found.beyond_title),
    }
}

/// What the link pass did to one note's text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Converted {
    pub text: String,
    /// Links that now name the imported note's title.
    pub converted: usize,
    /// Of those, the ones that lost their alias or heading: the app's links have neither.
    pub trimmed: usize,
    /// Obsidian links (with an alias or a heading) left as written: their target is not one file
    /// of this import, or its title cannot stand in a link.
    pub kept: usize,
    /// Embedded files and images, left as text: `![[...]]` and `![...](...)`.
    pub embeds: usize,
}

/// `text` with every link whose target `resolve` knows naming the title it answers (rule in the
/// module text). `resolve` gets the target's file part, without alias and heading, as written.
pub fn convert_links<'a>(text: &str, resolve: impl Fn(&str) -> Option<&'a str>) -> Converted {
    let mut next = String::with_capacity(text.len());
    let mut last = 0;
    let mut converted = 0;
    let mut trimmed = 0;
    let mut kept = 0;
    let mut embeds = 0;
    for link in links::links(text) {
        if link.start >= 3 && text.as_bytes()[link.start - 3] == b'!' {
            embeds += 1;
            continue;
        }
        let (destination, alias) = match link.target.split_once('|') {
            Some((destination, alias)) => (destination, Some(alias)),
            None => (link.target.as_str(), None),
        };
        let (file, heading) = match destination.split_once('#') {
            Some((file, heading)) => (file, Some(heading)),
            None => (destination, None),
        };
        let obsidian = alias.is_some() || heading.is_some();
        match resolve(file.trim()).filter(|title| links::linkable(title)) {
            Some(title) if obsidian || links::normalize(file) != links::normalize(title) => {
                next.push_str(&text[last..link.start]);
                next.push_str(title);
                last = link.end;
                converted += 1;
                if obsidian {
                    trimmed += 1;
                }
            }
            Some(_) => {}
            None if obsidian => kept += 1,
            None => {}
        }
    }
    next.push_str(&text[last..]);
    Converted {
        text: next,
        converted,
        trimmed,
        kept,
        embeds: embeds + markdown_images(text),
    }
}

/// How many Markdown images (`![alt](address)`) stand outside fenced code: each `![` with a `](`
/// after it on the same line. An embed (`![[`) is counted by the link pass instead. One pass per
/// line: whether a `](` follows a `![` is read from the line's last `](`, never by searching the
/// rest of the line again for each `![` (security review M1: a 1 MiB line of `![` took seconds).
fn markdown_images(text: &str) -> usize {
    let mut open: Option<(u8, usize)> = None;
    let mut count = 0;
    for line in text.split('\n') {
        if let Some((kind, length)) = fence(line) {
            match open {
                None => open = Some((kind, length)),
                Some((was, at_least)) if kind == was && length >= at_least => open = None,
                Some(_) => {}
            }
            continue;
        }
        if open.is_some() {
            continue;
        }
        let last_close = line.rfind("](");
        let mut from = 0;
        while let Some(found) = line[from..].find("![") {
            let start = from + found + 2;
            if !line[start..].starts_with('[') && last_close.is_some_and(|close| close >= start) {
                count += 1;
            }
            from = start;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_with_or_without_a_byte_order_mark() {
        assert_eq!(decode(b"Plan\n").unwrap(), "Plan\n");
        assert_eq!(decode(b"\xEF\xBB\xBFPlan").unwrap(), "Plan");
        assert_eq!(decode("Grüße".as_bytes()).unwrap(), "Grüße");
        assert_eq!(decode(b"").unwrap(), "");
    }

    #[test]
    fn refuses_bytes_that_are_not_utf8_instead_of_replacing_them() {
        // Latin-1 "Grüße" and a stray continuation byte.
        assert_eq!(decode(b"Gr\xFC\xDFe"), Err(SkipReason::NotUtf8));
        assert_eq!(decode(b"\xEF\xBB\xBFa\x80"), Err(SkipReason::NotUtf8));
        // UTF-16 with its own mark is no UTF-8 either.
        assert_eq!(decode(b"\xFF\xFEP\x00"), Err(SkipReason::NotUtf8));
    }

    #[test]
    fn line_breaks_become_newlines_as_in_a_captured_text() {
        assert_eq!(decode(b"a\r\nb\rc\nd\r\n").unwrap(), "a\nb\nc\nd\n");
    }

    #[test]
    fn reads_the_title_of_the_front_matter() {
        let found = front_matter("---\ntitle: Plan B\ntags: [a]\n---\n# Other\n").unwrap();
        assert_eq!(found.title.as_deref(), Some("Plan B"));
        assert!(found.known_only);
        assert_eq!(
            &"---\ntitle: Plan B\ntags: [a]\n---\n# Other\n"[found.end..],
            "# Other\n"
        );
    }

    #[test]
    fn reads_quoted_titles_and_drops_comments() {
        let title =
            |line: &str| front_matter(&format!("---\n{line}\n---\n")).and_then(|found| found.title);
        assert_eq!(title("title: \"Plan: B\""), Some("Plan: B".to_owned()));
        assert_eq!(
            title(r#"title: "say \"hi\"""#),
            Some("say \"hi\"".to_owned())
        );
        assert_eq!(title("title: 'it''s'"), Some("it's".to_owned()));
        assert_eq!(title("title: Plan # draft"), Some("Plan".to_owned()));
        assert_eq!(title("title: C#"), Some("C#".to_owned()));
        assert_eq!(title("title:"), None);
        assert_eq!(title("title: |"), None);
        assert_eq!(title("title: [a, b]"), None);
        assert_eq!(title("title: \"open"), None);
        assert_eq!(title(r#"title: "tab\t""#), None);
        assert_eq!(title("title: 'x' y"), None);
        // The first title counts.
        assert_eq!(
            front_matter("---\ntitle: One\ntitle: Two\n---\n")
                .unwrap()
                .title
                .as_deref(),
            Some("One")
        );
    }

    #[test]
    fn knows_when_the_front_matter_holds_only_keys_the_app_has_no_place_for() {
        let known = |block: &str| front_matter(block).map(|found| found.known_only);
        assert_eq!(
            known("---\ntitle: a\ntags:\n  - x\n  - y\ndate: 2024-01-02\n---\n"),
            Some(true)
        );
        assert_eq!(known("---\naliases:\n- a\n# comment\n\n---\n"), Some(true));
        assert_eq!(known("---\ntitle: a\nauthor: b\n---\n"), Some(false));
        assert_eq!(known("---\ntitle: a\nTitle: b\n---\n"), Some(false));
        assert_eq!(known("---\n  orphan\ntitle: a\n---\n"), Some(false));
        assert_eq!(known("---\nnot a key\n---\n"), Some(false));
        assert_eq!(known("---\n\"quoted\": a\n---\n"), Some(false));
        assert_eq!(known("---\ntitle: a\n...\n"), Some(true));
    }

    #[test]
    fn finds_no_front_matter_where_there_is_none() {
        assert_eq!(front_matter("# Plan\n---\ntitle: x\n---\n"), None);
        assert_eq!(front_matter("---\ntitle: never closed\n"), None);
        assert_eq!(front_matter("---"), None);
        assert_eq!(front_matter(""), None);
        assert_eq!(front_matter("----\ntitle: a\n---\n"), None);
        let long = format!("---\n{}---\n", "tags: a\n".repeat(MAX_FRONT_MATTER_LINES));
        assert_eq!(front_matter(&long), None);
    }

    #[test]
    fn a_closing_line_at_the_end_without_a_newline_ends_the_block() {
        let found = front_matter("---\ntitle: a\n---").unwrap();
        assert_eq!(found.end, "---\ntitle: a\n---".len());
    }

    #[test]
    fn finds_the_first_level_one_heading_outside_code() {
        assert_eq!(
            first_heading("intro\n# Plan B\n# Later").as_deref(),
            Some("Plan B")
        );
        assert_eq!(
            first_heading("## Two\n#  One  ##\n").as_deref(),
            Some("One")
        );
        assert_eq!(first_heading("   # Indented").as_deref(), Some("Indented"));
        assert_eq!(first_heading("    # Code").as_deref(), None);
        assert_eq!(
            first_heading("```\n# not\n```\n# yes").as_deref(),
            Some("yes")
        );
        assert_eq!(first_heading("#tag\n#\n# #\n# C#").as_deref(), Some("C#"));
        assert_eq!(first_heading("no heading"), None);
    }

    #[test]
    fn a_title_never_shows_an_image_address() {
        let image = |alt: &str| format!("![{alt}](assets/{}.png)", "a3f0".repeat(16));
        assert_eq!(clean_title(&image("Cat")).as_deref(), Some("Cat"));
        assert_eq!(clean_title(&image("")), None);
        assert_eq!(
            choose_title(None, Some(&image("")), "file").as_deref(),
            Some("file")
        );
    }

    #[test]
    fn cleans_titles_like_every_other_title() {
        assert_eq!(
            clean_title("  Plan\u{200B} B\u{202E} ").as_deref(),
            Some("Plan B")
        );
        assert_eq!(clean_title("a\tb\u{2028}c").as_deref(), Some("a b c"));
        assert_eq!(clean_title("\u{200B}\u{FEFF} "), None);
        let long = "x".repeat(MAX_TITLE_CHARS + 50);
        assert_eq!(clean_title(&long).unwrap().chars().count(), MAX_TITLE_CHARS);
        let joined = format!(
            "{}\u{0915}\u{200D}\u{0937}",
            "y".repeat(MAX_TITLE_CHARS - 2)
        );
        let cut = clean_title(&joined).unwrap();
        assert!(!cut.ends_with('\u{200D}'));
    }

    #[test]
    fn the_title_comes_from_front_matter_then_heading_then_file_name() {
        assert_eq!(
            choose_title(Some("Front"), Some("Head"), "file").as_deref(),
            Some("Front")
        );
        assert_eq!(
            choose_title(None, Some("Head"), "file").as_deref(),
            Some("Head")
        );
        assert_eq!(
            choose_title(Some(" \u{200B}"), None, "file").as_deref(),
            Some("file")
        );
        assert_eq!(choose_title(None, None, "\u{200B}"), None);
    }

    #[test]
    fn shape_removes_front_matter_with_known_keys_only() {
        let shaped = shape("---\ntitle: Plan\ntags: [x]\n---\n\n# Plan\nText\n", "plan");
        assert_eq!(shaped.title.as_deref(), Some("Plan"));
        assert_eq!(shaped.text, "# Plan\nText\n");
        let kept = "---\ntitle: Plan\nauthor: Ann\n---\nText\n";
        let shaped = shape(kept, "plan");
        assert_eq!(shaped.title.as_deref(), Some("Plan"));
        assert_eq!(shaped.text, kept);
        // The heading counts only below the front matter.
        let shaped = shape("---\ntags: [x]\n---\n# Head\n", "file");
        assert_eq!(shaped.title.as_deref(), Some("Head"));
        assert_eq!(
            shape("Just text", "My file").title.as_deref(),
            Some("My file")
        );
    }

    fn by_file<'a>(known: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<&'a str> {
        move |file: &str| {
            known
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(file))
                .map(|(_, title)| *title)
        }
    }

    #[test]
    fn rewrites_obsidian_links_to_the_title_of_the_imported_note() {
        let known = [("meeting-01", "Kickoff meeting"), ("ideas", "Ideas")];
        let done = convert_links(
            "See [[meeting-01|the kickoff]], [[Ideas#Later]] and [[ideas]].",
            by_file(&known),
        );
        assert_eq!(
            done.text,
            "See [[Kickoff meeting]], [[Ideas]] and [[ideas]]."
        );
        assert_eq!((done.converted, done.kept, done.embeds), (2, 0, 0));
        assert_eq!(done.trimmed, 2);
        // A plain link to a file whose title differs is rewritten too.
        let done = convert_links("[[meeting-01]]", by_file(&known));
        assert_eq!(done.text, "[[Kickoff meeting]]");
        assert_eq!(done.converted, 1);
    }

    #[test]
    fn counts_the_rewritten_links_that_lose_an_alias_or_a_heading() {
        let known = [("ideas", "Ideas"), ("plan", "Plan B")];
        let trimmed = |text: &str| {
            let done = convert_links(text, by_file(&known));
            (done.converted, done.trimmed)
        };
        assert_eq!(trimmed("[[ideas|my ideas]]"), (1, 1));
        assert_eq!(trimmed("[[ideas#Later]]"), (1, 1));
        assert_eq!(trimmed("[[ideas#Later|later]]"), (1, 1));
        // A plain link loses nothing, also when it is rewritten to another title.
        assert_eq!(trimmed("[[plan]]"), (1, 0));
        assert_eq!(trimmed("[[Ideas]]"), (0, 0));
        // A link that stays as written loses nothing either.
        assert_eq!(trimmed("[[other|x]]"), (0, 0));
    }

    #[test]
    fn hostile_lines_are_read_in_one_pass() {
        // Security review M1: each of these is one line of 1 MiB; a scan that searches the rest of
        // the line again per match takes seconds, one pass takes milliseconds.
        let half = crate::notes::MAX_NOTE_BYTES / 2;
        let lines = [
            "![".repeat(half),
            format!("{}](", "![".repeat(half - 2)),
            "[[".repeat(half),
            "![[".repeat(half * 2 / 3),
            format!("---\n{}", "a".repeat(half * 2)),
            format!("# {}", "#".repeat(half * 2 - 2)),
        ];
        let known = [("a", "A")];
        let started = std::time::Instant::now();
        for line in &lines {
            let done = convert_links(line, by_file(&known));
            let _ = (shape(line, "file"), first_heading(line), done.embeds);
        }
        let elapsed = started.elapsed();
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "took {elapsed:?}"
        );
        assert_eq!(markdown_images(&lines[1]), half - 2);
        assert_eq!(markdown_images(&lines[0]), 0);
    }

    #[test]
    fn shape_says_when_the_removed_front_matter_held_more_than_a_title() {
        assert!(shape("---\ntitle: a\ntags: [x]\n---\nText", "f").cleared);
        assert!(shape("---\naliases:\n  - b\n---\nText", "f").cleared);
        assert!(!shape("---\ntitle: a\n---\nText", "f").cleared);
        // Kept as written: nothing lost.
        assert!(!shape("---\ntags: [x]\nauthor: b\n---\nText", "f").cleared);
        assert!(!shape("Text", "f").cleared);
    }

    #[test]
    fn leaves_links_it_cannot_resolve_and_counts_the_obsidian_ones() {
        let known = [("a", "Title [draft]")];
        let text = "[[unknown|x]] [[#Heading]] [[plain]] [[a|b]] `[[a|code]]`";
        let done = convert_links(text, by_file(&known));
        assert_eq!(done.text, text);
        assert_eq!((done.converted, done.kept), (0, 3));
    }

    #[test]
    fn counts_embeds_and_images_and_leaves_them_as_text() {
        let known = [("pic.png", "Picture")];
        let text = "![[pic.png]] ![alt](img/a.png) ![x](b) [[pic.png|y]]\n```\n![no](c)\n```\n![";
        let done = convert_links(text, by_file(&known));
        assert_eq!(
            done.text,
            "![[pic.png]] ![alt](img/a.png) ![x](b) [[Picture]]\n```\n![no](c)\n```\n!["
        );
        assert_eq!((done.converted, done.embeds), (1, 3));
    }
}
