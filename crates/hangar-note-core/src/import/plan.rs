//! From the files read to the notes an import makes (ADR 0029): title and text of each file
//! (`text::shape`), the links between them (`text::convert_links`), and the notes left out as
//! already there or beyond the room of the scope. Pure; the existing notes come from the caller.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

use sha2::{Digest as _, Sha256};

use super::text::{convert_links, shape};
use super::{Hints, Problem, SkipReason, Source};

/// A file that will become a note, before the links and the duplicate check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// The file's path below the chosen folder, as the preview shows it.
    pub shown: String,
    /// The same as a link names it (`text::convert_links`), lowercased, without extension.
    pub key: String,
    /// The file name without extension, lowercased.
    pub stem: String,
    pub title: String,
    pub text: String,
    /// Its front matter with more than a title was removed (`text::Shaped::cleared`).
    pub cleared: bool,
}

/// A note the import makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub shown: String,
    pub title: String,
    pub text: String,
}

/// The extension of a link target as Obsidian allows it, dropped before comparing.
fn without_extension(name: &str) -> &str {
    for ext in [".md", ".markdown"] {
        if name.len() > ext.len()
            && name.is_char_boundary(name.len() - ext.len())
            && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext)
        {
            return &name[..name.len() - ext.len()];
        }
    }
    name
}

/// The files read as drafts: each with its title and text (front matter handled), or a problem
/// when it could not be read, has no usable title or holds nothing but white space. `None` once
/// `cancel` is set (looked at before each file).
pub fn prepare(sources: Vec<Source>, cancel: &AtomicBool) -> Option<(Vec<Draft>, Vec<Problem>)> {
    let mut drafts = Vec::new();
    let mut problems = Vec::new();
    for source in sources {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let text = match source.read {
            Ok(text) => text,
            Err(reason) => {
                problems.push(Problem {
                    path: source.shown,
                    reason,
                });
                continue;
            }
        };
        let shaped = shape(&text, &source.stem);
        let empty = shaped.text.trim().is_empty();
        match shaped.title {
            Some(title) if !empty => drafts.push(Draft {
                key: without_extension(&source.key).to_lowercase(),
                stem: source.stem.to_lowercase(),
                shown: source.shown,
                title,
                text: shaped.text,
                cleared: shaped.cleared,
            }),
            _ => problems.push(Problem {
                path: source.shown,
                reason: if empty {
                    SkipReason::Empty
                } else {
                    SkipReason::NoTitle
                },
            }),
        }
    }
    Some((drafts, problems))
}

/// Where each draft can be found by a link: by its path below the chosen folder and by its file
/// name, both without extension and lowercased. `None` where two drafts share the name, so such a
/// link is never guessed.
struct LinkIndex {
    by_path: HashMap<String, Option<usize>>,
    by_stem: HashMap<String, Option<usize>>,
}

impl LinkIndex {
    fn new(drafts: &[Draft]) -> Self {
        let mut by_path = HashMap::new();
        let mut by_stem: HashMap<String, Option<usize>> = HashMap::new();
        for (index, draft) in drafts.iter().enumerate() {
            by_path.insert(draft.key.clone(), Some(index));
            by_stem
                .entry(draft.stem.clone())
                .and_modify(|found| *found = None)
                .or_insert(Some(index));
        }
        Self { by_path, by_stem }
    }

    /// The draft a link's file part names: a path (`folder/name`) exactly, a bare name only when
    /// one draft has it.
    fn find(&self, file: &str) -> Option<usize> {
        let file = file.trim().replace('\\', "/");
        let file = file.trim_start_matches("./").trim_start_matches('/');
        let wanted = without_extension(file).to_lowercase();
        if wanted.is_empty() {
            return None;
        }
        let found = if wanted.contains('/') {
            self.by_path.get(&wanted)
        } else {
            self.by_stem.get(&wanted)
        };
        found.copied().flatten()
    }
}

/// Rewrites the links between the drafts to their titles and counts what stays (`text` module).
pub fn link_pass(drafts: &mut [Draft]) -> Hints {
    let index = LinkIndex::new(drafts);
    let titles: Vec<String> = drafts.iter().map(|draft| draft.title.clone()).collect();
    let mut hints = Hints::default();
    for draft in drafts.iter_mut() {
        let done = convert_links(&draft.text, |file| {
            index.find(file).map(|found| titles[found].as_str())
        });
        hints.converted_links += done.converted;
        hints.trimmed_links += done.trimmed;
        hints.kept_links += done.kept;
        hints.cleared_front_matter += usize::from(draft.cleared);
        hints.embeds += done.embeds;
        draft.text = done.text;
    }
    hints
}

/// The texts of the notes the scope has now, by lowercased title, for the duplicate check.
pub type Existing = HashMap<String, Vec<String>>;

/// The drafts that become notes: a draft whose title (in any case) and text (up to white space
/// at its end) a note of the scope or an earlier draft already has is counted as a duplicate;
/// beyond `room` notes each one is a [`SkipReason::ScopeFull`] problem. Answers the items, the
/// number of duplicates and the problems.
pub fn finish(
    drafts: Vec<Draft>,
    existing: &Existing,
    room: usize,
) -> (Vec<Item>, usize, Vec<Problem>) {
    // The drafts seen so far by title and a SHA-256 of their text, not the text itself: the drafts
    // hold the texts already, a second copy would double what an import keeps in memory.
    let mut seen: HashSet<(String, [u8; 32])> = HashSet::new();
    let mut items = Vec::new();
    let mut duplicates = 0;
    let mut problems = Vec::new();
    for draft in drafts {
        let title = draft.title.to_lowercase();
        let text = draft.text.trim_end().to_owned();
        let there = existing
            .get(&title)
            .is_some_and(|texts| texts.iter().any(|known| known.trim_end() == text));
        let digest: [u8; 32] = Sha256::digest(text.as_bytes()).into();
        if there || !seen.insert((title, digest)) {
            duplicates += 1;
        } else if items.len() >= room {
            problems.push(Problem {
                path: draft.shown,
                reason: SkipReason::ScopeFull,
            });
        } else {
            items.push(Item {
                shown: draft.shown,
                title: draft.title,
                text: draft.text,
            });
        }
    }
    (items, duplicates, problems)
}

/// The items `folder.json` can still take: each adds at most `entry_bytes(title)` to it, and
/// `room` bytes are left below its limit (`NotesStore::index_room`). Those beyond are
/// [`SkipReason::ScopeFull`] problems, found before the run instead of by a failed save.
pub fn fit_index(
    items: Vec<Item>,
    room: usize,
    entry_bytes: impl Fn(&str) -> usize,
) -> (Vec<Item>, Vec<Problem>) {
    let mut used = 0usize;
    let mut fitting = Vec::new();
    let mut problems = Vec::new();
    for item in items {
        let size = entry_bytes(&item.title);
        if problems.is_empty() && used.saturating_add(size) <= room {
            used += size;
            fitting.push(item);
        } else {
            problems.push(Problem {
                path: item.shown,
                reason: SkipReason::ScopeFull,
            });
        }
    }
    (fitting, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(path: &str, text: &str) -> Source {
        let name = path.rsplit('/').next().unwrap_or(path);
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        Source {
            shown: path.to_owned(),
            key: path.to_owned(),
            stem: stem.to_owned(),
            read: Ok(text.to_owned()),
        }
    }

    fn titles(drafts: &[Draft]) -> Vec<&str> {
        drafts.iter().map(|draft| draft.title.as_str()).collect()
    }

    #[test]
    fn prepares_titles_and_names_what_cannot_become_a_note() {
        let mut unreadable = source("bad.md", "");
        unreadable.read = Err(SkipReason::NotUtf8);
        let (drafts, problems) = prepare(
            vec![
                source("a.md", "# Heading A\ntext"),
                source("Sub/b.markdown", "---\ntitle: B\n---\nbody"),
                source("empty.md", " \n\t\n"),
                source("only-front.md", "---\ntitle: X\n---\n"),
                source("\u{200B}.md", "text without heading"),
                unreadable,
            ],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(titles(&drafts), ["Heading A", "B"]);
        assert_eq!(drafts[1].key, "sub/b");
        assert_eq!(drafts[1].stem, "b");
        assert_eq!(drafts[1].text, "body");
        let reasons: Vec<(&str, SkipReason)> = problems
            .iter()
            .map(|problem| (problem.path.as_str(), problem.reason))
            .collect();
        assert_eq!(
            reasons,
            [
                ("empty.md", SkipReason::Empty),
                ("only-front.md", SkipReason::Empty),
                ("\u{200B}.md", SkipReason::NoTitle),
                ("bad.md", SkipReason::NotUtf8),
            ]
        );
    }

    #[test]
    fn links_name_the_title_of_the_imported_note_by_file_name_or_path() {
        let (mut drafts, _) = prepare(
            vec![
                source(
                    "Projects/kickoff.md",
                    "# Kickoff meeting\nsee [[Ideas.md|ideas]]",
                ),
                source(
                    "ideas.md",
                    "# Ideas\nfrom [[projects/Kickoff#Agenda]] and [[kickoff]]",
                ),
                source("a/same.md", "# One"),
                source("b/same.md", "# Two\n[[same|which]] [[a/same]] ![[pic.png]]"),
            ],
            &AtomicBool::new(false),
        )
        .unwrap();
        let hints = link_pass(&mut drafts);
        assert_eq!(drafts[0].text, "# Kickoff meeting\nsee [[Ideas]]");
        assert_eq!(
            drafts[1].text,
            "# Ideas\nfrom [[Kickoff meeting]] and [[Kickoff meeting]]"
        );
        assert_eq!(drafts[3].text, "# Two\n[[same|which]] [[One]] ![[pic.png]]");
        assert_eq!(hints.converted_links, 4);
        assert_eq!(hints.trimmed_links, 2);
        assert_eq!(hints.kept_links, 1);
        assert_eq!(hints.embeds, 1);
        assert_eq!(hints.cleared_front_matter, 0);
    }

    #[test]
    fn counts_the_notes_whose_front_matter_lost_tags_aliases_or_a_date() {
        let (mut drafts, _) = prepare(
            vec![
                source("a.md", "---\ntitle: A\ntags: [x]\n---\ntext"),
                source("b.md", "---\ntitle: B\n---\ntext"),
                source("c.md", "---\ndate: 2026-12-03\nauthor: me\n---\ntext"),
                source("d.md", "---\naliases: [d]\n---\ntext"),
            ],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(link_pass(&mut drafts).cleared_front_matter, 2);
    }

    #[test]
    fn stops_preparing_once_cancelled() {
        let cancel = AtomicBool::new(true);
        assert!(prepare(vec![source("a.md", "text")], &cancel).is_none());
    }

    #[test]
    fn leaves_out_what_the_index_cannot_take_any_more() {
        let item = |shown: &str, title: &str| Item {
            shown: shown.to_owned(),
            title: title.to_owned(),
            text: String::new(),
        };
        let (fitting, problems) = fit_index(
            vec![item("1", "aa"), item("2", "bbbb"), item("3", "c")],
            8,
            |title| title.len() + 1,
        );
        let made: Vec<&str> = fitting.iter().map(|item| item.shown.as_str()).collect();
        assert_eq!(made, ["1", "2"]);
        // Once one does not fit, the later ones do not either, so the order stays.
        let (fitting, problems_all) =
            fit_index(vec![item("1", "aaaaaaaaa"), item("2", "b")], 7, |title| {
                title.len() + 1
            });
        assert!(fitting.is_empty());
        assert_eq!(problems_all.len(), 2);
        assert_eq!(
            problems,
            [Problem {
                path: "3".to_owned(),
                reason: SkipReason::ScopeFull
            }]
        );
    }

    #[test]
    fn notes_already_there_or_twice_in_the_folder_are_counted_not_made_again() {
        let draft = |path: &str, title: &str, text: &str| Draft {
            shown: path.to_owned(),
            key: path.to_owned(),
            stem: path.to_owned(),
            title: title.to_owned(),
            text: text.to_owned(),
            cleared: false,
        };
        let mut existing = Existing::new();
        existing.insert(
            "plan".to_owned(),
            vec!["Old".to_owned(), "Same\n".to_owned()],
        );
        let (items, duplicates, problems) = finish(
            vec![
                draft("1", "Plan", "Same"),
                draft("2", "PLAN", "New"),
                draft("3", "Other", "x"),
                draft("4", "other", "x\n\n"),
                draft("5", "Third", "y"),
            ],
            &existing,
            2,
        );
        let made: Vec<&str> = items.iter().map(|item| item.shown.as_str()).collect();
        assert_eq!(made, ["2", "3"]);
        assert_eq!(duplicates, 2);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].path, "5");
        assert_eq!(problems[0].reason, SkipReason::ScopeFull);
    }

    #[test]
    fn drops_only_a_markdown_extension_from_a_link_target() {
        assert_eq!(without_extension("a.MD"), "a");
        assert_eq!(without_extension("a.markdown"), "a");
        assert_eq!(without_extension("a.png"), "a.png");
        assert_eq!(without_extension(".md"), ".md");
        assert_eq!(without_extension("ä.md"), "ä");
    }
}
