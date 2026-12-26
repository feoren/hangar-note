//! Links between notes (ADR 0016): `[[Title]]` names another note by its title. Pure text logic;
//! the service reads and writes notes through the store's versioned way.
//!
//! - A link is `[[`, a target of 1 to [`MAX_TARGET_CHARS`] characters without `[`, `]`, a line
//!   break or a control character and not blank, then `]]`. Inside fenced code blocks and inline
//!   code spans nothing is a link. The same rules hold in `src/links.ts`.
//! - Targets compare trimmed and lowercased ([`normalize`]), so `[[ideas]]` finds "Ideas".
//! - A target resolves among the notes listed (never the trash): those of the linking note's own
//!   scope first, the newest of them by last change; else the newest of all scopes; equal times
//!   go to the smaller scope key, then the smaller ID, so every window picks the same note.
//! - Hangar knows no such links and shows them as the text they are (checked in Hangar's
//!   `src/markdownPreview.ts`): the files stay plain Markdown.

use std::collections::{HashMap, HashSet};

use crate::notes::MAX_TITLE_CHARS;

/// Longest link target in characters: a note title is at most this long.
pub const MAX_TARGET_CHARS: usize = MAX_TITLE_CHARS;

/// At most this many different targets of one note count for backlinks ([`link_targets`],
/// security review M1); links to further ones are not seen there. A note written by people links
/// to tens of notes, an index note to some hundreds; a 1 MiB note from an untrusted folder can
/// name over 100,000, and each kept target costs memory in the service's cache. Renaming
/// ([`relink`]) is not bounded by it: it rewrites every link.
pub const MAX_TARGETS_PER_NOTE: usize = 1000;

/// A link in a text: the byte range of its target between the brackets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub start: usize,
    pub end: usize,
    /// The target as written, untrimmed.
    pub target: String,
}

/// A note a link can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub scope: String,
    pub id: String,
    pub title: String,
    pub updated_at: Option<u64>,
}

/// The form two targets compare in: trimmed and lowercased.
pub fn normalize(title: &str) -> String {
    title.trim().to_lowercase()
}

/// Whether `title` can stand inside `[[` and `]]` as it is.
pub fn linkable(title: &str) -> bool {
    let count = title.chars().count();
    !title.trim().is_empty()
        && count <= MAX_TARGET_CHARS
        && !title
            .chars()
            .any(|c| c == '[' || c == ']' || c.is_control() || c == '\u{2028}' || c == '\u{2029}')
}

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

/// The byte ranges of inline code spans in `line`, in order: a run of backticks up to the next
/// run of the same length. A run without its partner is plain text, as CommonMark has it.
///
/// Linear in the line (security review M1): every run's partner is found in one backward pass
/// instead of by scanning on from each run, which an untrusted note of runs of distinct lengths
/// (none with a partner) made cost the line's length once per run.
fn code_spans(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    // Every maximal run of backticks: where it starts and how long it is.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'`' {
            let run = bytes[at..].iter().take_while(|b| **b == b'`').count();
            runs.push((at, run));
            at += run;
        } else {
            at += 1;
        }
    }
    // The next run of the same length after each run: its partner, if it has one.
    let mut partner: Vec<Option<usize>> = vec![None; runs.len()];
    let mut next_of_length: HashMap<usize, usize> = HashMap::new();
    for (index, (_, run)) in runs.iter().enumerate().rev() {
        partner[index] = next_of_length.insert(*run, index);
    }
    // From the first run on, a run with a partner opens a span that ends with it, and the runs
    // between are code; one without is text, and the next run is looked at.
    let mut spans = Vec::new();
    let mut index = 0;
    while let Some((from, _)) = runs.get(index) {
        match partner[index] {
            Some(closing) => {
                let (to, run) = runs[closing];
                spans.push((*from, to + run));
                index = closing + 1;
            }
            None => index += 1,
        }
    }
    spans
}

/// The code spans of a line, asked about positions that never go back: each question moves the
/// cursor on past the spans that end before it, so checking every link of a line costs one walk
/// over its spans, not one per link (security review M1).
struct CodeCursor {
    spans: Vec<(usize, usize)>,
    next: usize,
}

impl CodeCursor {
    fn new(line: &str) -> Self {
        Self {
            spans: code_spans(line),
            next: 0,
        }
    }

    /// Whether `at` lies in a code span; `at` is at least the position of the last question.
    fn contains(&mut self, at: usize) -> bool {
        while self.spans.get(self.next).is_some_and(|(_, to)| *to <= at) {
            self.next += 1;
        }
        self.spans
            .get(self.next)
            .is_some_and(|(from, _)| *from <= at)
    }
}

/// Hands every link of one line to `visit` as the byte range of its target within the line,
/// in order, until `visit` answers `false`; answers whether it went through the whole line.
///
/// Linear in the line (security review M1): the openings only move forward, so code spans are
/// asked through a [`CodeCursor`], and the first `]]` after an opening is found again only once
/// the one found before lies behind it. Before, an untrusted line of `` `a`[[x]] `` or of many
/// `[[` before one `]]` cost the line's length once per opening.
fn line_links(line: &str, visit: &mut impl FnMut(usize, usize) -> bool) -> bool {
    let mut code = CodeCursor::new(line);
    // The first "]]" at or after the last opening's target: still the first one for any later
    // opening up to it, as no "]]" starts in between.
    let mut closing: Option<usize> = None;
    let mut from = 0;
    while let Some(found) = line[from..].find("[[") {
        let open = from + found;
        let start = open + 2;
        let close = match closing {
            Some(close) if close >= start => close,
            _ => match line[start..].find("]]") {
                Some(at) => start + at,
                None => break,
            },
        };
        closing = Some(close);
        let target = &line[start..close];
        if target.contains('[') || code.contains(open) {
            // "[[[x]]" or a link in code: look again one bracket further on.
            from = open + 1;
            continue;
        }
        if linkable(target) && !visit(start, close) {
            return false;
        }
        from = close + 2;
    }
    true
}

/// Hands every link of `text` outside fenced code blocks to `visit` as the byte range of its
/// target in `text`, in order, until `visit` answers `false`.
fn each_link(text: &str, mut visit: impl FnMut(usize, usize) -> bool) {
    let mut open: Option<(u8, usize)> = None;
    let mut offset = 0;
    for raw in text.split('\n') {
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
        if open.is_some() || !line.contains("[[") {
            continue;
        }
        let went_through = line_links(line, &mut |from, to| visit(start + from, start + to));
        if !went_through {
            return;
        }
    }
}

/// Every link of `text` outside fenced code blocks, in order; offsets in `text`.
pub fn links(text: &str) -> Vec<Link> {
    let mut found = Vec::new();
    each_link(text, |start, end| {
        found.push(Link {
            start,
            end,
            target: text[start..end].to_owned(),
        });
        true
    });
    found
}

/// The note `target` names, seen from a note in `from_scope` (rule in the module text).
pub fn resolve<'a>(
    target: &str,
    from_scope: &str,
    candidates: &'a [Candidate],
) -> Option<&'a Candidate> {
    let wanted = normalize(target);
    if wanted.is_empty() {
        return None;
    }
    let better = |a: &&'a Candidate, b: &&'a Candidate| {
        a.updated_at
            .cmp(&b.updated_at)
            .then_with(|| b.scope.cmp(&a.scope))
            .then_with(|| b.id.cmp(&a.id))
    };
    let matching = || {
        candidates
            .iter()
            .filter(|candidate| normalize(&candidate.title) == wanted)
    };
    matching()
        .filter(|candidate| candidate.scope == from_scope)
        .max_by(better)
        .or_else(|| matching().max_by(better))
}

/// The targets `text` links to (ADR 0024), normalized and each once, in the order they first
/// appear, at most [`MAX_TARGETS_PER_NOTE`]; links in code do not count. What a note links to,
/// kept per file state by the service.
pub fn link_targets(text: &str) -> Vec<String> {
    let mut targets: Vec<String> = Vec::new();
    let mut known: HashSet<String> = HashSet::new();
    each_link(text, |start, end| {
        let target = normalize(&text[start..end]);
        if !target.is_empty() && known.insert(target.clone()) {
            targets.push(target);
        }
        targets.len() < MAX_TARGETS_PER_NOTE
    });
    targets
}

/// Whether a note in `from_scope` whose links go to `targets` (as [`link_targets`] gives them)
/// links to `note` (ADR 0024): one of them is its title, and from `from_scope` that title resolves
/// to `note` by the rule of [`resolve`], not to another note of the same title.
pub fn links_to(
    targets: &[String],
    from_scope: &str,
    note: &Candidate,
    candidates: &[Candidate],
) -> bool {
    let wanted = normalize(&note.title);
    targets.contains(&wanted)
        && resolve(&wanted, from_scope, candidates)
            .is_some_and(|found| found.scope == note.scope && found.id == note.id)
}

/// `text` with every link whose target is `old` (compared normalized) naming `new` instead;
/// `None` when no link changed. The caller decides beforehand that, from this note's scope,
/// `old` named the renamed note.
pub fn relink(text: &str, old: &str, new: &str) -> Option<String> {
    let wanted = normalize(old);
    let mut next = String::with_capacity(text.len());
    let mut last = 0;
    for link in links(text) {
        if normalize(&link.target) != wanted {
            continue;
        }
        next.push_str(&text[last..link.start]);
        next.push_str(new);
        last = link.end;
    }
    if last == 0 {
        return None;
    }
    next.push_str(&text[last..]);
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets(text: &str) -> Vec<String> {
        links(text).into_iter().map(|link| link.target).collect()
    }

    fn candidate(scope: &str, id: &str, title: &str, updated_at: u64) -> Candidate {
        Candidate {
            scope: scope.to_owned(),
            id: id.to_owned(),
            title: title.to_owned(),
            updated_at: Some(updated_at),
        }
    }

    #[test]
    fn finds_links_with_their_offsets() {
        let text = "See [[Ideas]] and [[Plan B]].\nNext [[x]]";
        let found = links(text);
        assert_eq!(targets(text), vec!["Ideas", "Plan B", "x"]);
        assert_eq!(&text[found[0].start..found[0].end], "Ideas");
        assert_eq!(&text[found[2].start..found[2].end], "x");
    }

    #[test]
    fn code_holds_no_links() {
        let text =
            "`[[in code]]` and ``a [[two]] b`` but [[real]]\n```\n[[fenced]]\n```\n[[after]]";
        assert_eq!(targets(text), vec!["real", "after"]);
        // A lone backtick is no code span.
        assert_eq!(targets("a ` [[b]]"), vec!["b"]);
    }

    #[test]
    fn broken_or_empty_brackets_are_no_links() {
        for text in [
            "[[]]",
            "[[   ]]",
            "[[open",
            "[[a\nb]]",
            "[[a]b]]",
            "[single]",
            "[[tab\there]]",
        ] {
            assert!(targets(text).is_empty(), "{text:?}");
        }
        // A third bracket in front: the link starts one further on.
        assert_eq!(targets("[[[x]]"), vec!["x"]);
    }

    #[test]
    fn too_long_targets_are_no_links() {
        let long = "a".repeat(MAX_TARGET_CHARS + 1);
        assert!(targets(&format!("[[{long}]]")).is_empty());
        let fits = "a".repeat(MAX_TARGET_CHARS);
        assert_eq!(targets(&format!("[[{fits}]]")), vec![fits]);
    }

    #[test]
    fn crlf_offsets_stay_right() {
        let text = "a\r\n[[Ideas]]\r\n";
        let found = links(text);
        assert_eq!(&text[found[0].start..found[0].end], "Ideas");
    }

    #[test]
    fn same_scope_wins_then_the_newest() {
        let all = vec![
            candidate("general", "1", "Ideas", 50),
            candidate("aaaa", "2", "ideas", 90),
            candidate("aaaa", "3", "Ideas", 10),
        ];
        assert_eq!(
            resolve("Ideas", "aaaa", &all).map(|c| c.id.as_str()),
            Some("2")
        );
        assert_eq!(
            resolve(" IDEAS ", "general", &all).map(|c| c.id.as_str()),
            Some("1")
        );
        // From a scope without one: the newest of all.
        assert_eq!(
            resolve("ideas", "bbbb", &all).map(|c| c.id.as_str()),
            Some("2")
        );
        assert_eq!(resolve("missing", "general", &all), None);
        assert_eq!(resolve("  ", "general", &all), None);
    }

    #[test]
    fn equal_times_pick_the_same_note_every_time() {
        let all = vec![
            candidate("bbbb", "9", "Same", 5),
            candidate("aaaa", "8", "Same", 5),
            candidate("aaaa", "7", "Same", 5),
        ];
        assert_eq!(
            resolve("same", "cccc", &all).map(|c| c.id.as_str()),
            Some("7")
        );
        let reversed: Vec<Candidate> = all.into_iter().rev().collect();
        assert_eq!(
            resolve("same", "cccc", &reversed).map(|c| c.id.as_str()),
            Some("7")
        );
    }

    #[test]
    fn relink_changes_only_links_to_the_old_title() {
        let text =
            "[[Old]] and [[old ]] stay links, [[Other]] stays, `[[Old]]` is code, Old is text";
        assert_eq!(
            relink(text, "Old", "New name").as_deref(),
            Some("[[New name]] and [[New name]] stay links, [[Other]] stays, `[[Old]]` is code, Old is text")
        );
        assert_eq!(relink("[[Other]]", "Old", "New"), None);
        assert_eq!(relink("no links", "Old", "New"), None);
    }

    #[test]
    fn link_targets_are_normalized_once_each_and_skip_code() {
        let text =
            "[[Ideas]] and [[ ideas ]]\n`[[Code]]`\n```\n[[Fenced]]\n```\n[[Plan B]] [[IDEAS]]";
        assert_eq!(link_targets(text), vec!["ideas", "plan b"]);
        assert!(link_targets("no links [[]]").is_empty());
    }

    #[test]
    fn links_to_follows_the_resolving_rule() {
        let general = candidate("general", "1", "Ideas", 50);
        let project = candidate("aaaa", "2", "ideas", 10);
        let all = vec![general.clone(), project.clone()];
        let targets = vec!["ideas".to_owned()];
        // From General and from a scope without its own "Ideas": the General one, the newer.
        assert!(links_to(&targets, "general", &general, &all));
        assert!(links_to(&targets, "bbbb", &general, &all));
        assert!(!links_to(&targets, "bbbb", &project, &all));
        // The project's links name its own "Ideas".
        assert!(links_to(&targets, "aaaa", &project, &all));
        assert!(!links_to(&targets, "aaaa", &general, &all));
        // Another title is no link to it.
        assert!(!links_to(&["plan".to_owned()], "general", &general, &all));
        assert!(!links_to(&[], "general", &general, &all));
    }

    #[test]
    fn relink_keeps_line_endings() {
        assert_eq!(
            relink("a\r\n[[Old]]\r\nb", "old", "Neu").as_deref(),
            Some("a\r\n[[Neu]]\r\nb")
        );
    }

    /// The code spans as found before security review M1, scanning on from every run: the
    /// reference the linear [`code_spans`] has to agree with.
    fn code_spans_by_scanning(line: &str) -> Vec<(usize, usize)> {
        let bytes = line.as_bytes();
        let mut spans = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            if bytes[at] != b'`' {
                at += 1;
                continue;
            }
            let run = bytes[at..].iter().take_while(|b| **b == b'`').count();
            let mut look = at + run;
            let mut closed = None;
            while look < bytes.len() {
                if bytes[look] == b'`' {
                    let other = bytes[look..].iter().take_while(|b| **b == b'`').count();
                    if other == run {
                        closed = Some(look + other);
                        break;
                    }
                    look += other;
                } else {
                    look += 1;
                }
            }
            match closed {
                Some(end) => {
                    spans.push((at, end));
                    at = end;
                }
                None => at += run,
            }
        }
        spans
    }

    /// The links of a line as found before security review M1: the reference for [`line_links`].
    fn line_links_by_scanning(line: &str) -> Vec<(usize, usize)> {
        let spans = code_spans_by_scanning(line);
        let in_code = |at: usize| spans.iter().any(|(from, to)| at >= *from && at < *to);
        let mut links = Vec::new();
        let mut from = 0;
        while let Some(found) = line[from..].find("[[") {
            let open = from + found;
            let start = open + 2;
            let Some(close) = line[start..].find("]]").map(|at| start + at) else {
                break;
            };
            let target = &line[start..close];
            if target.contains('[') || in_code(open) {
                from = open + 1;
                continue;
            }
            if linkable(target) {
                links.push((start, close));
            }
            from = close + 2;
        }
        links
    }

    /// Every string of `length` characters from `alphabet`.
    fn every_line(alphabet: &[char], length: usize) -> Vec<String> {
        let mut lines = vec![String::new()];
        for _ in 0..length {
            lines = lines
                .iter()
                .flat_map(|line| {
                    alphabet.iter().map(move |c| {
                        let mut next = line.clone();
                        next.push(*c);
                        next
                    })
                })
                .collect();
        }
        lines
    }

    /// Security review M1: the linear code spans and links agree with the former scanning on
    /// every short line of backticks, brackets and text, so `links` and `relink` behave as before.
    #[test]
    fn linear_scans_agree_with_the_former_ones() {
        for length in 0..=10 {
            for line in every_line(&['`', 'a'], length) {
                assert_eq!(code_spans(&line), code_spans_by_scanning(&line), "{line:?}");
            }
        }
        for length in 0..=8 {
            for line in every_line(&['[', ']', '`', 'a'], length) {
                let mut found = Vec::new();
                line_links(&line, &mut |start, end| {
                    found.push((start, end));
                    true
                });
                assert_eq!(found, line_links_by_scanning(&line), "{line:?}");
            }
        }
    }

    /// Security review M1: a 1 MiB note of distinct links yields at most
    /// [`MAX_TARGETS_PER_NOTE`] targets, the first ones, each once.
    #[test]
    fn link_targets_stop_at_their_limit() {
        let mut text = String::new();
        let mut count = 0;
        while text.len() < 1024 * 1024 - 32 {
            text.push_str(&format!("[[t{count}]]"));
            count += 1;
        }
        assert!(count > 100 * MAX_TARGETS_PER_NOTE);
        let found = link_targets(&text);
        assert_eq!(found.len(), MAX_TARGETS_PER_NOTE);
        assert_eq!(found[0], "t0");
        assert_eq!(
            found[MAX_TARGETS_PER_NOTE - 1],
            format!("t{}", MAX_TARGETS_PER_NOTE - 1)
        );
        // Repeats do not use up the limit.
        let repeated = "[[a]] [[A]] ".repeat(50_000) + "[[b]]";
        assert_eq!(link_targets(&repeated), vec!["a", "b"]);
    }

    /// Security review M1: lines that cost one scan per link before (a code span beside each
    /// link, many openings before one closing, backtick runs without partners) are read in one
    /// pass and give the same links. Quadratic again, these take minutes in a debug build.
    #[test]
    fn hostile_lines_are_read_in_one_pass() {
        let spans = "`a`[[x]]".repeat(1024 * 1024 / 8);
        assert_eq!(links(&spans).len(), 1024 * 1024 / 8);
        assert_eq!(link_targets(&spans), vec!["x"]);
        let renamed = relink(&spans, "X", "y").unwrap();
        assert_eq!(renamed, "`a`[[y]]".repeat(1024 * 1024 / 8));

        let openings = "[[".repeat(512 * 1024) + "x]]";
        assert_eq!(targets(&openings), vec!["x"]);

        let mut runs = String::from("[[x]] ");
        let mut run = 1;
        while runs.len() < 1024 * 1024 {
            runs.push_str(&"`".repeat(run));
            runs.push_str(" [[y]] ");
            run += 1;
        }
        // Every run has a length of its own: no partner, so no code, and every link counts.
        assert_eq!(links(&runs).len(), run);
        assert_eq!(link_targets(&runs), vec!["x", "y"]);
    }

    #[test]
    fn linkable_titles() {
        assert!(linkable("Plan B"));
        assert!(linkable("Äpfel & Birnen"));
        assert!(!linkable("a [b]"));
        assert!(!linkable(" "));
        assert!(!linkable("a\u{2028}b"));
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
