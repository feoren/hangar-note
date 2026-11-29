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

use crate::notes::MAX_TITLE_CHARS;

/// Longest link target in characters: a note title is at most this long.
pub const MAX_TARGET_CHARS: usize = MAX_TITLE_CHARS;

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

fn fence(line: &str) -> Option<(u8, usize)> {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let first = *rest.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let length = rest.bytes().take_while(|b| *b == first).count();
    (length >= 3).then_some((first, length))
}

/// The byte ranges of inline code spans in `line`: a run of backticks up to the next run of the
/// same length. A run without its partner is plain text, as CommonMark has it.
fn code_spans(line: &str) -> Vec<(usize, usize)> {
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

/// The links of one line, offsets within the line.
fn line_links(line: &str) -> Vec<Link> {
    let spans = code_spans(line);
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
            // "[[[x]]" or a link in code: look again one bracket further on.
            from = open + 1;
            continue;
        }
        if linkable(target) {
            links.push(Link {
                start,
                end: close,
                target: target.to_owned(),
            });
        }
        from = close + 2;
    }
    links
}

/// Every link of `text` outside fenced code blocks, in order; offsets in `text`.
pub fn links(text: &str) -> Vec<Link> {
    let mut found = Vec::new();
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
        found.extend(line_links(line).into_iter().map(|link| Link {
            start: start + link.start,
            end: start + link.end,
            target: link.target,
        }));
    }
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
    fn relink_keeps_line_endings() {
        assert_eq!(
            relink("a\r\n[[Old]]\r\nb", "old", "Neu").as_deref(),
            Some("a\r\n[[Neu]]\r\nb")
        );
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
