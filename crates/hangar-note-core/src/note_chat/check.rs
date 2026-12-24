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

/// The address that begins at `at` of the lowercased word, if one does.
fn starts_link(lower: &[u8], at: usize) -> bool {
    let rest = &lower[at..];
    rest.starts_with(b"http://")
        || rest.starts_with(b"https://")
        // Not the end of another word, and not the host inside an address.
        || (rest.starts_with(b"www.")
            && (at == 0 || !(lower[at - 1].is_ascii_alphanumeric() || lower[at - 1] == b'.')))
}

/// Bare addresses anywhere in a word, in any case. One that [`brackets`] counted as a target is
/// left out; a link written over two lines is not one of those and counts here. `from`: where
/// the word begins in its line.
fn bare<'a>(word: &'a str, from: usize, counted: &HashSet<usize>, found: &mut Found<'a>) {
    let lower = word.to_ascii_lowercase();
    let lower = lower.as_bytes();
    let mut at = 0;
    while at < lower.len() {
        if !starts_link(lower, at) {
            at += 1;
            continue;
        }
        // An address starts with ASCII, so `at` is a character boundary.
        let end = word[at..]
            .find(['<', '>', '"'])
            .map_or(word.len(), |offset| at + offset);
        let angled = at > 0 && lower[at - 1] == b'<' && counted.contains(&(from + at - 1));
        if !(angled || counted.contains(&(from + at))) {
            found.links.push(word[at..end].trim_end_matches([
                '.', ',', ';', ':', '!', '?', ')', ']', '}', '*', '_', '\'', '`',
            ]));
        }
        at = end;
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
        in_time(&["www.", "(http://<", "https://)", "](www."].map(filled));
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
