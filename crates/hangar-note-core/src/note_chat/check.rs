//! What a proposal would lose (ADR 0050): the images, links, task boxes and code blocks of the
//! note that the new text no longer has, and whether much of the text is gone; and the links it
//! adds. The window shows it before the person keeps anything. One pass per text: a note may be
//! 1 MiB of brackets.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use super::answer::Fences;

/// Below this many characters a shorter text is no news.
const SHRINK_FROM: usize = 200;
const MAX_NEW_LINKS: usize = 5;
const MAX_LINK_CHARS: usize = 200;
/// A target is compared up to here: many openings can share one far closing mark.
const MAX_TARGET_BYTES: usize = 2048;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lost {
    pub images: usize,
    pub links: usize,
    pub tasks: usize,
    /// Ticks that are gone while their task stays.
    pub ticks: usize,
    pub code: usize,
    /// Less than half of the text is left.
    pub shrunk: bool,
    /// Link targets the note did not have, the first few.
    pub added: Vec<String>,
    /// How many more such targets there are.
    pub more: usize,
}

#[derive(Default)]
struct Found<'a> {
    images: Vec<&'a str>,
    links: Vec<&'a str>,
    tasks: usize,
    ticked: usize,
    code: usize,
}

/// The next place of a pattern at or after growing positions of one line, searched once.
struct Next<'a> {
    line: &'a str,
    pattern: &'static [char],
    found: Option<usize>,
    over: bool,
}

impl<'a> Next<'a> {
    fn new(line: &'a str, pattern: &'static [char]) -> Self {
        Self {
            line,
            pattern,
            found: None,
            over: false,
        }
    }

    fn at_or_after(&mut self, from: usize) -> Option<usize> {
        if !self.over && self.found.is_none_or(|at| at < from) {
            self.found = self.line[from..]
                .find(self.pattern)
                .map(|offset| from + offset);
            self.over = self.found.is_none();
        }
        self.found.filter(|at| *at >= from)
    }
}

/// `line[from..to]`, cut at [`MAX_TARGET_BYTES`].
fn target(line: &str, from: usize, to: usize) -> &str {
    let mut to = to.min(from + MAX_TARGET_BYTES);
    while !line.is_char_boundary(to) {
        to -= 1;
    }
    &line[from..to]
}

/// The targets of `[text](target)`, `![alt](image)` (also one inside a link) and `[[title]]`.
/// Notes in `counted` where in the line the `(…)` targets begin.
fn brackets<'a>(line: &'a str, found: &mut Found<'a>, counted: &mut HashSet<usize>) {
    let bytes = line.as_bytes();
    let mut open = Vec::new();
    let mut target_end = Next::new(line, &[')', ' ']);
    let mut title_end = Next::new(line, &[']']);
    for (at, byte) in bytes.iter().enumerate() {
        match byte {
            b'[' => {
                open.push(at > 0 && bytes[at - 1] == b'!');
                if bytes.get(at + 1) == Some(&b'[') {
                    if let Some(end) = title_end.at_or_after(at + 2) {
                        if bytes.get(end + 1) == Some(&b']') {
                            found.links.push(target(line, at + 2, end));
                        }
                    }
                }
            }
            b']' => {
                let Some(image) = open.pop() else { continue };
                if bytes.get(at + 1) != Some(&b'(') {
                    continue;
                }
                if let Some(end) = target_end.at_or_after(at + 2) {
                    let target = target(line, at + 2, end);
                    counted.insert(at + 2);
                    if image {
                        found.images.push(target);
                    } else {
                        found.links.push(target);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Longest name before the `@` of an address, and longest host after it.
const MAX_LOCAL_BYTES: usize = 64;
const MAX_HOST_BYTES: usize = 253;

fn host_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_')
}

/// How many bytes of `rest` could name a host.
fn host_length(rest: &[u8]) -> usize {
    rest.iter()
        .take(MAX_HOST_BYTES)
        .take_while(|byte| host_byte(**byte))
        .count()
}

/// Longest scheme of an address in angle brackets (CommonMark).
const MAX_SCHEME_BYTES: usize = 32;

/// Whether `rest` follows a `<` as `scheme:something>`: any scheme makes that a link. A path
/// like `io::Error` in a generic type is none.
fn angled_scheme(rest: &[u8]) -> bool {
    let scheme = rest
        .iter()
        .take(MAX_SCHEME_BYTES)
        .take_while(|byte| byte.is_ascii_alphanumeric() || b"+.-".contains(byte))
        .count();
    scheme > 1
        && rest[0].is_ascii_alphabetic()
        && rest.get(scheme) == Some(&b':')
        && rest
            .get(scheme + 1)
            .is_some_and(|byte| !b":<>".contains(byte))
        && rest[scheme + 1..]
            .iter()
            .find(|byte| byte.is_ascii_whitespace() || b"<>".contains(byte))
            == Some(&b'>')
}

/// The address that begins at `at` of the lowercased word, if one does.
fn starts_link(lower: &[u8], at: usize) -> bool {
    let rest = &lower[at..];
    let followed = |scheme: &[u8]| rest.starts_with(scheme) && rest.len() > scheme.len();
    // Not inside a word, a path or a host; marks of emphasis and bars of a table may precede.
    let opens = at == 0 || b"(<\"'=:[*_|".contains(&lower[at - 1]);
    (at > 0 && lower[at - 1] == b'<' && angled_scheme(rest))
        || rest.starts_with(b"http://")
        || rest.starts_with(b"https://")
        || followed(b"ftp://")
        || followed(b"file://")
        || followed(b"mailto:")
        // Not the end of another word, and not the host inside an address.
        || (rest.starts_with(b"www.")
            && (at == 0 || !(lower[at - 1].is_ascii_alphanumeric() || lower[at - 1] == b'.')))
        // `//host/x` or `//host.example`, not the slashes of a comment.
        || (opens && rest.starts_with(b"//") && {
            let host = host_length(&rest[2..]);
            host > 0 && (rest.get(2 + host) == Some(&b'/') || rest[2..2 + host].contains(&b'.'))
        })
        // `\\host\x`.
        || (opens && rest.starts_with(b"\\\\") && {
            let host = host_length(&rest[2..]);
            host > 1 && rest.get(2 + host) == Some(&b'\\')
        })
}

/// Where the mail address around the `@` at `at` begins; the preview links those too. `floor`:
/// nothing before it belongs to this one.
fn mail_start(lower: &[u8], at: usize, floor: usize) -> Option<usize> {
    if lower[at] != b'@' {
        return None;
    }
    let local = lower[floor..at]
        .iter()
        .rev()
        .take(MAX_LOCAL_BYTES)
        .take_while(|byte| byte.is_ascii_alphanumeric() || b".-_+%".contains(byte))
        .count();
    let host = &lower[at + 1..at + 1 + host_length(&lower[at + 1..])];
    // The dots that end a sentence are none of the host's.
    let host = &host[..host.len() - host.iter().rev().take_while(|byte| **byte == b'.').count()];
    let top = host.rsplit(|byte| *byte == b'.').next()?;
    (local > 0
        && top.len() < host.len()
        && top.len() > 1
        && top.iter().all(u8::is_ascii_alphabetic))
    .then_some(at - local)
}

/// `line` without the quote marks and list markers before its text.
fn unquoted(mut line: &str) -> &str {
    loop {
        line = line.trim_start_matches([' ', '\t', '>']);
        let number = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let marker = if number > 0 {
            line[number..].strip_prefix(['.', ')'])
        } else {
            line.strip_prefix(['-', '*', '+'])
        };
        match marker.filter(|rest| rest.starts_with([' ', '\t'])) {
            Some(rest) => line = rest,
            None => return line,
        }
    }
}

/// The target of a reference definition, `[label]: target` with at most a title behind it.
fn definition(line: &str) -> Option<&str> {
    let line = unquoted(line).strip_prefix('[')?;
    let (label, rest) = line.split_once("]:")?;
    if label.trim().is_empty() || label.starts_with('^') || label.contains(['[', ']']) {
        return None;
    }
    let rest = rest.trim();
    let (target, title) = match rest.strip_prefix('<') {
        Some(angled) => angled.split_once('>')?,
        None => rest.split_once(char::is_whitespace).unwrap_or((rest, "")),
    };
    let title = title.trim_start();
    (!target.is_empty() && (title.is_empty() || title.starts_with(['"', '\'', '('])))
        .then_some(target)
}

/// Bare addresses anywhere in a word, in any case. One that [`brackets`] counted as a target is
/// left out; a link written over two lines is not one of those and counts here. `from`: where
/// the word begins in its line.
fn bare<'a>(word: &'a str, from: usize, counted: &HashSet<usize>, found: &mut Found<'a>) {
    let lower = word.to_ascii_lowercase();
    let lower = lower.as_bytes();
    let mut next = 0;
    // Where the last address ended.
    let mut floor = 0;
    while next < lower.len() {
        let mail = mail_start(lower, next, floor);
        let Some(at) = mail.or_else(|| starts_link(lower, next).then_some(next)) else {
            next += 1;
            continue;
        };
        // An address starts with ASCII, so `at` is a character boundary.
        let end = word[at..]
            .find(['<', '>', '"'])
            .map_or(word.len(), |offset| at + offset);
        let angled = at > 0 && lower[at - 1] == b'<' && counted.contains(&(from + at - 1));
        if !(angled || counted.contains(&(from + at))) {
            found.links.push(word[at..end].trim_end_matches([
                '.', ',', ';', ':', '!', '?', ')', ']', '}', '*', '_', '|', '\'', '`',
            ]));
        }
        next = end;
        floor = end;
    }
}

fn scan(text: &str) -> Found<'_> {
    let mut found = Found::default();
    let mut fences = Fences::default();
    for line in text.lines() {
        if fences.feed(line) {
            found.code += 1;
        }
        let item = line
            .trim_start()
            .trim_start_matches(|c: char| {
                c.is_ascii_digit() || matches!(c, '-' | '*' | '+' | '.' | ')')
            })
            .trim_start();
        if item.starts_with("[ ]") {
            found.tasks += 1;
        } else if item.starts_with("[x]") || item.starts_with("[X]") {
            found.tasks += 1;
            found.ticked += 1;
        }
        let mut counted = HashSet::new();
        brackets(line, &mut found, &mut counted);
        if let Some(defined) = definition(line) {
            found.links.push(target(defined, 0, defined.len()));
            // `defined` is a part of `line`.
            counted.insert(defined.as_ptr() as usize - line.as_ptr() as usize);
        }
        for word in line.split_whitespace() {
            // `word` is a part of `line`.
            let from = word.as_ptr() as usize - line.as_ptr() as usize;
            bare(word, from, &counted, &mut found);
        }
    }
    found
}

/// Those of `old` that are no longer in `new`, counting each as often as it stood.
fn missing<'a>(old: &[&'a str], new: &[&str]) -> Vec<&'a str> {
    let mut left: HashMap<&str, usize> = HashMap::new();
    for item in new {
        *left.entry(item).or_default() += 1;
    }
    old.iter()
        .filter(|item| match left.get_mut(*item) {
            Some(count) if *count > 0 => {
                *count -= 1;
                false
            }
            _ => true,
        })
        .copied()
        .collect()
}

pub fn lost(old: &str, new: &str) -> Lost {
    let shrunk = {
        let before = old.chars().count();
        before >= SHRINK_FROM && new.chars().count() * 2 < before
    };
    let (old, new) = (scan(old), scan(new));
    let tasks = old.tasks.saturating_sub(new.tasks);
    let mut added: Vec<String> = Vec::new();
    let mut more = 0;
    let mut seen = HashSet::new();
    // An image from elsewhere is an address too; the note's own files are not.
    let images = missing(&new.images, &old.images)
        .into_iter()
        .map(|target| target.trim_start_matches('<').trim_end_matches('>'))
        .filter(|target| {
            let lower = target.to_ascii_lowercase();
            let lower = lower.as_bytes();
            !lower.is_empty() && (lower.starts_with(b"//") || starts_link(lower, 0))
        });
    for link in missing(&new.links, &old.links).into_iter().chain(images) {
        if !seen.insert(link) {
            continue;
        }
        if added.len() == MAX_NEW_LINKS {
            more += 1;
            continue;
        }
        let link: String = link.chars().take(MAX_LINK_CHARS).collect();
        if !added.contains(&link) {
            added.push(link);
        }
    }
    Lost {
        images: missing(&old.images, &new.images).len(),
        links: missing(&old.links, &new.links).len(),
        tasks,
        ticks: old.ticked.saturating_sub(new.ticked).saturating_sub(tasks),
        code: old.code.saturating_sub(new.code),
        shrunk,
        added,
        more,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const NOTE: &str = "![a](images/1.png) [[Other]] [site](https://example.org)\n\
        - [x] done\n1. [ ] open\nhttps://example.org/b.";

    #[test]
    fn nothing_is_lost_when_everything_stays() {
        assert_eq!(lost(NOTE, &format!("Title\n{NOTE}")), Lost::default());
    }

    #[test]
    fn every_kind_is_counted() {
        assert_eq!(
            lost(NOTE, "- [ ] done"),
            Lost {
                images: 1,
                links: 3,
                tasks: 1,
                ..Lost::default()
            }
        );
        assert_eq!(lost("- [x] a", "- [ ] a").ticks, 1);
        assert_eq!(
            lost("a", "a [b](https://x.example) [[C]]").added,
            ["https://x.example", "C"]
        );
    }

    #[test]
    fn a_new_link_is_found_wherever_it_stands_in_a_word() {
        for (word, link) in [
            ("<https://a.example/x>", "https://a.example/x"),
            ("(https://a.example/x).", "https://a.example/x"),
            ("see:HTTPS://A.example/X", "HTTPS://A.example/X"),
            ("\"Http://a.example\",", "Http://a.example"),
            ("www.a.example", "www.a.example"),
            ("(WWW.a.example)", "WWW.a.example"),
            (
                "**https://a.example/?u=http://b.example**",
                "https://a.example/?u=http://b.example",
            ),
        ] {
            assert_eq!(lost("a", &format!("a {word}")).added, [link], "{word}");
        }
        assert!(lost("a", "awww.no and .www.no").added.is_empty());
        // One link written as Markdown is one link.
        let gone = lost("[s](https://a.example) [t](<www.b.example>)", "x");
        assert_eq!(gone.links, 2);
    }

    #[test]
    fn a_link_written_over_two_lines_is_found() {
        let new = "a [Text\nweiter](https://neu.example) [t\nu](<https://b.example>)";
        assert_eq!(
            lost("a", new).added,
            ["https://neu.example", "https://b.example"]
        );
        // As it stood before, nothing is new.
        assert!(lost(new, new).added.is_empty());
    }

    #[test]
    fn every_kind_of_address_is_named() {
        for (text, link) in [
            ("mailto:a@b.example", "mailto:a@b.example"),
            ("write to a.b+c@d.example.", "a.b+c@d.example"),
            ("(ftp://a.example/x)", "ftp://a.example/x"),
            ("FILE:///c:/x", "FILE:///c:/x"),
            ("//a.example/x", "//a.example/x"),
            ("see //host/x.", "//host/x"),
            ("\\\\host\\x", "\\\\host\\x"),
            ("[t]: https://a.example", "https://a.example"),
            ("[t]: <../x y> \"title\"", "../x y"),
            ("> [t]: target", "target"),
            ("- [t]: target", "target"),
            ("12) > [t]: target", "target"),
            ("<tel:123>", "tel:123"),
            ("<search-ms:x>", "search-ms:x"),
            ("*//host.example/x*", "//host.example/x"),
            ("_//host.example/x_", "//host.example/x"),
            ("|\\\\host\\x|", "\\\\host\\x"),
        ] {
            assert_eq!(lost("a", &format!("a\n{text}")).added, [link], "{text}");
            assert!(lost(text, text).added.is_empty(), "{text}");
        }
    }

    #[test]
    fn ordinary_text_is_no_link() {
        for text in [
            "Notiz: Text",
            "[Notiz]: ruf Anna an",
            "[^1]: footnote",
            "<note: remember> a<b:c and < d: e",
            "Vec<io::Error> and std::vector<foo::bar> and a<ab:c",
            "HashMap<string::String, u8>",
            "// a comment",
            "a//b and 1 // 2",
            "//TODO",
            "\\\\n and \\\\",
            "call @2026-12-24 @weekly, a@b, @anna",
            "profile: file:, ftp: and mailto: are schemes",
            // Bare domains are plain text in the preview, file names look the same.
            "readme.md main.rs e.g. example.com",
        ] {
            assert!(lost("a", &format!("a\n{text}")).added.is_empty(), "{text}");
        }
    }

    #[test]
    fn a_new_image_from_elsewhere_is_named() {
        for (markdown, target) in [
            ("![x](https://a.example/p.png)", "https://a.example/p.png"),
            ("![x](<HTTPS://a.example/p.png>)", "HTTPS://a.example/p.png"),
            ("![x](//a.example/p.png)", "//a.example/p.png"),
            (
                "![x\ny](https://a.example/p.png)",
                "https://a.example/p.png",
            ),
        ] {
            assert_eq!(
                lost("a", &format!("a {markdown}")).added,
                [target],
                "{markdown}"
            );
            assert!(lost(markdown, markdown).added.is_empty(), "{markdown}");
        }
        assert!(lost("a", "a ![x](images/1.png)").added.is_empty());
    }

    #[test]
    fn links_beyond_the_named_ones_are_counted() {
        let new: String = (0..8).map(|i| format!("https://a.example/{i} ")).collect();
        let found = lost("x", &format!("{new}https://a.example/7"));
        assert_eq!(found.added.len(), MAX_NEW_LINKS);
        assert_eq!(found.more, 3);
    }

    #[test]
    fn code_blocks_linked_images_and_shrinking_count() {
        let old = "[![logo](a.png)](https://example.org)\n```sh\nls\n```\n";
        let gone = lost(old, "x");
        assert_eq!((gone.images, gone.links, gone.code), (1, 1, 1));
        assert!(lost(&"word ".repeat(200), "word").shrunk);
        assert!(!lost(&"word ".repeat(200), &"word ".repeat(150)).shrunk);
        assert!(!lost("short", "s").shrunk);
    }

    /// Each text is read as a note and as an answer; far beyond the bound when a step is not
    /// linear.
    fn in_time<'a>(texts: impl IntoIterator<Item = &'a String>) {
        let started = Instant::now();
        for text in texts {
            lost(text, "x");
            lost("x", text);
            crate::note_chat::answer::read(text, true, "", "");
            crate::note_chat::answer::read(text, false, "", "");
        }
        assert!(
            started.elapsed() < Duration::from_secs(6),
            "{:?}",
            started.elapsed()
        );
    }

    fn filled(piece: &str) -> String {
        piece.repeat(64 * 1024 / piece.len())
    }

    #[test]
    fn scanning_takes_linear_time() {
        in_time(&["](", "![", "[[", "[", "<think>", "<note>\n", "```a\n"].map(filled));
    }

    #[test]
    fn many_addresses_in_one_word_take_linear_time() {
        in_time(
            &[
                "www.",
                "(http://<",
                "https://)",
                "](www.",
                "a@",
                "@a.",
                "//a",
                "\\\\a",
                "[a]:",
            ]
            .map(filled),
        );
    }

    #[test]
    fn one_far_closing_mark_and_repeated_tags_take_linear_time() {
        // One closing mark at the end: every opening before it reaches that far.
        let texts = [
            ("[](", ")"),
            ("[![](", ")"),
            ("[[a", "]]"),
            ("<think></think>", ""),
        ]
        .map(|(piece, end)| filled(piece) + end);
        in_time(&texts);
    }

    #[test]
    fn tags_the_note_holds_far_down_are_looked_up_once() {
        let note = "a\n".repeat(128 * 1024) + "</think>\n<note>\n</note>";
        let answer = format!("<note>\n{}</note>", "</think>\n".repeat(16 * 1024));
        let started = Instant::now();
        crate::note_chat::answer::read(&answer, true, &note, &note);
        assert!(
            started.elapsed() < Duration::from_secs(6),
            "{:?}",
            started.elapsed()
        );
    }
}
