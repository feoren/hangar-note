//! Filters in the quick search (ADR 0025): `color:<color>`, `in:<project or private>` and `open:`
//! (the note lies on the desktop) narrow what the text finds, or list what they match alone;
//! `category:<start of a name>`, `is:pinned`, `is:archived` and `has:tasks` join them (addendum
//! of 0.9.0). The notes area reads the same words in its window (`src/searchFilters.ts`), with
//! the same rules and the same test cases (`src/searchFilters.cases.json`, read by both test
//! suites).
//!
//! A word is a filter only when it is complete and names something known: `color:` takes a
//! color's key (`mint`) or value (`#1188aa`), its name in the app's language or the person's own name of it; `in:` the
//! start of a project's name or of "private" (also in the app's language); `open:` nothing more;
//! `category:` the start of the name of one of the person's categories; `is:` only `pinned` or
//! `archived`, `has:` only `tasks` (a note with an open task, as "All open tasks" counts it).
//! Anything else, `color:`, `color:beige` or `in:nowhere`, is searched as text, never an error.
//! The keys and the values of `is:` and `has:` stay English in every language. Pure.

use std::collections::BTreeMap;

use crate::i18n::{Key, Language, Translator};
use crate::meta::NoteColor;

/// What the words of a search may name. Every name in lower case.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchVocabulary {
    /// Each color with its names: its key, its name in the app's language, the person's own.
    pub colors: Vec<(NoteColor, Vec<String>)>,
    /// "private" and the name of the private level in the app's language.
    pub private_names: Vec<String>,
    /// The names of the projects the notes folder knows, as a row shows them.
    pub projects: Vec<String>,
    /// The person's categories: each ID with its name in lower case.
    pub categories: Vec<(String, String)>,
}

/// An `in:` word: the start it names, and whether the private notes and any project have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceFilter {
    pub prefix: String,
    pub private: bool,
    pub projects: bool,
}

/// Within a kind any word may match (two colors: either), across kinds every kind must.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchFilters {
    /// In the order of [`NoteColor::ALL`], own colors last.
    pub colors: Vec<NoteColor>,
    pub places: Vec<PlaceFilter>,
    pub open: bool,
    /// The IDs of every category a `category:` word names, sorted; a note in any of them passes.
    pub categories: Vec<String>,
    pub pinned: bool,
    pub archived: bool,
    /// A note with at least one open task. Needs the note's text, which only the caller can read
    /// ([`FilterRow::has_tasks`]); a caller that reads texts asks first whether it is set.
    pub has_tasks: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSearch {
    /// The words that are no filter, as typed when there is no filter at all.
    pub text: String,
    /// `None` without any filter.
    pub filters: Option<SearchFilters>,
}

/// A row as the filters see it: `project` is `None` for a private note of no project. A shared
/// note has no categories, no pin, no archive and no task state here, so the filters for those
/// never match it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilterRow<'a> {
    pub color: NoteColor,
    pub on_desktop: bool,
    pub project: Option<&'a str>,
    /// The IDs of the note's categories.
    pub categories: &'a [String],
    pub pinned: bool,
    pub archived: bool,
    pub has_tasks: bool,
}

fn color_label(color: NoteColor) -> Option<Key> {
    Some(match color {
        NoteColor::Lemon => Key::ColorLemon,
        NoteColor::Peach => Key::ColorPeach,
        NoteColor::Mint => Key::ColorMint,
        NoteColor::Sky => Key::ColorSky,
        NoteColor::Lilac => Key::ColorLilac,
        NoteColor::Rose => Key::ColorRose,
        NoteColor::Sand => Key::ColorSand,
        NoteColor::Slate => Key::ColorSlate,
        NoteColor::Coral => Key::ColorCoral,
        NoteColor::Amber => Key::ColorAmber,
        NoteColor::Lime => Key::ColorLime,
        NoteColor::Teal => Key::ColorTeal,
        NoteColor::Indigo => Key::ColorIndigo,
        NoteColor::Violet => Key::ColorViolet,
        NoteColor::Cocoa => Key::ColorCocoa,
        NoteColor::Snow => Key::ColorSnow,
        NoteColor::Own(_) => return None,
    })
}

impl SearchVocabulary {
    /// The same vocabulary naming `categories` (ID and name) as well.
    #[must_use]
    pub fn with_categories(
        mut self,
        categories: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        self.categories = categories
            .into_iter()
            .map(|(id, name)| (id, name.trim().to_lowercase()))
            .collect();
        self
    }

    /// The vocabulary of `language`, the person's own color names and the projects' names.
    pub fn new(
        language: Language,
        own_color_names: &BTreeMap<NoteColor, String>,
        projects: impl IntoIterator<Item = String>,
    ) -> Self {
        let t = Translator::new(language);
        let own_colors = own_color_names
            .keys()
            .copied()
            .filter(|color| matches!(color, NoteColor::Own(_)));
        let colors = NoteColor::ALL
            .into_iter()
            .chain(own_colors)
            .map(|color| {
                let mut names = vec![color.to_string()];
                names.extend(color_label(color).map(|key| t.t(key).to_owned()));
                if let Some(own) = own_color_names.get(&color).map(|name| name.trim()) {
                    if !own.is_empty() {
                        names.push(own.to_owned());
                    }
                }
                (
                    color,
                    names.iter().map(|name| name.to_lowercase()).collect(),
                )
            })
            .collect();
        Self {
            colors,
            private_names: vec!["private".to_owned(), t.t(Key::LevelPrivate).to_lowercase()],
            projects: projects
                .into_iter()
                .map(|name| name.to_lowercase())
                .collect(),
            categories: Vec::new(),
        }
    }
}

enum Word {
    Colors(Vec<NoteColor>),
    Place(PlaceFilter),
    Open,
    Categories(Vec<String>),
    Pinned,
    Archived,
    HasTasks,
}

/// The filter a word names, `None` for a word that is searched as text.
fn filter_of(word: &str, vocabulary: &SearchVocabulary) -> Option<Word> {
    let (key, value) = word.split_once(':')?;
    if key.is_empty() {
        return None;
    }
    let value = value.to_lowercase();
    match key.to_lowercase().as_str() {
        "open" => value.is_empty().then_some(Word::Open),
        "is" => match value.as_str() {
            "pinned" => Some(Word::Pinned),
            "archived" => Some(Word::Archived),
            _ => None,
        },
        "has" => (value == "tasks").then_some(Word::HasTasks),
        "category" => {
            if value.is_empty() {
                return None;
            }
            let ids: Vec<String> = vocabulary
                .categories
                .iter()
                .filter(|(_, name)| name.starts_with(&value))
                .map(|(id, _)| id.clone())
                .collect();
            (!ids.is_empty()).then_some(Word::Categories(ids))
        }
        "color" => {
            if value.is_empty() {
                return None;
            }
            let colors: Vec<NoteColor> = vocabulary
                .colors
                .iter()
                .filter(|(_, names)| names.contains(&value))
                .map(|(color, _)| *color)
                // Any color by its value too: one no longer in the palette stays findable.
                .chain(NoteColor::parse(&value).filter(|_| value.starts_with('#')))
                .collect();
            (!colors.is_empty()).then_some(Word::Colors(colors))
        }
        "in" => {
            if value.is_empty() {
                return None;
            }
            let place = PlaceFilter {
                private: vocabulary
                    .private_names
                    .iter()
                    .any(|name| name.starts_with(&value)),
                projects: vocabulary
                    .projects
                    .iter()
                    .any(|name| name.starts_with(&value)),
                prefix: value,
            };
            (place.private || place.projects).then_some(Word::Place(place))
        }
        _ => None,
    }
}

/// Whether a word of `query` starts with `in:` (in any case): only then can the projects' names
/// matter, so a search without one does not list the folders at every keystroke.
pub fn names_a_place(query: &str) -> bool {
    query.split_whitespace().any(|word| {
        word.get(..3)
            .is_some_and(|key| key.eq_ignore_ascii_case("in:"))
    })
}

/// The text and the filters of `query`.
pub fn parse_search(query: &str, vocabulary: &SearchVocabulary) -> ParsedSearch {
    let mut colors: Vec<NoteColor> = Vec::new();
    let mut places = Vec::new();
    let mut open = false;
    let mut categories: Vec<String> = Vec::new();
    let (mut pinned, mut archived, mut has_tasks) = (false, false, false);
    let mut any = false;
    let mut text = Vec::new();
    for word in query.split_whitespace() {
        match filter_of(word, vocabulary) {
            None => text.push(word),
            Some(filter) => {
                any = true;
                match filter {
                    Word::Colors(found) => colors.extend(found),
                    Word::Place(place) => places.push(place),
                    Word::Open => open = true,
                    Word::Categories(ids) => categories.extend(ids),
                    Word::Pinned => pinned = true,
                    Word::Archived => archived = true,
                    Word::HasTasks => has_tasks = true,
                }
            }
        }
    }
    if !any {
        return ParsedSearch {
            text: query.to_owned(),
            filters: None,
        };
    }
    categories.sort();
    categories.dedup();
    ParsedSearch {
        text: text.join(" "),
        filters: Some(SearchFilters {
            colors: {
                // The palette's order, own colors last.
                colors.sort();
                colors.dedup();
                colors
            },
            places,
            open,
            categories,
            pinned,
            archived,
            has_tasks,
        }),
    }
}

impl SearchFilters {
    /// Whether `row` passes the filters.
    pub fn matches(&self, row: FilterRow<'_>) -> bool {
        if !self.colors.is_empty() && !self.colors.contains(&row.color) {
            return false;
        }
        if self.open && !row.on_desktop {
            return false;
        }
        if (self.pinned && !row.pinned)
            || (self.archived && !row.archived)
            || (self.has_tasks && !row.has_tasks)
        {
            return false;
        }
        if !self.categories.is_empty()
            && !row.categories.iter().any(|id| self.categories.contains(id))
        {
            return false;
        }
        if self.places.is_empty() {
            return true;
        }
        let project = row.project.map(str::to_lowercase);
        // A project counts by the start of its name, also one the vocabulary did not know (a
        // project with shared notes only).
        self.places.iter().any(|place| match &project {
            None => place.private,
            Some(name) => name.starts_with(&place.prefix),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    /// The cases the notes area's tests read as well.
    const CASES: &str = include_str!("../../../src/searchFilters.cases.json");

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Cases {
        vocabulary: CaseVocabulary,
        parse: Vec<ParseCase>,
        #[serde(rename = "match")]
        matching: Vec<MatchCase>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct CaseVocabulary {
        colors: BTreeMap<NoteColor, Vec<String>>,
        private_names: Vec<String>,
        projects: Vec<String>,
        categories: Vec<CaseCategory>,
    }

    #[derive(Deserialize)]
    struct CaseCategory {
        id: String,
        name: String,
    }

    #[derive(Deserialize)]
    struct ParseCase {
        query: String,
        text: String,
        filters: Option<CaseFilters>,
    }

    /// A case names only what it sets; the rest is off.
    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct CaseFilters {
        colors: Vec<NoteColor>,
        places: Vec<CasePlace>,
        open: bool,
        categories: Vec<String>,
        pinned: bool,
        archived: bool,
        has_tasks: bool,
    }

    #[derive(Deserialize)]
    struct CasePlace {
        prefix: String,
        private: bool,
        projects: bool,
    }

    #[derive(Deserialize)]
    #[serde(default, rename_all = "camelCase")]
    struct CaseRow {
        color: NoteColor,
        on_desktop: bool,
        project: Option<String>,
        categories: Vec<String>,
        pinned: bool,
        archived: bool,
        has_tasks: bool,
    }

    impl Default for CaseRow {
        fn default() -> Self {
            Self {
                color: NoteColor::Lemon,
                on_desktop: false,
                project: None,
                categories: Vec::new(),
                pinned: false,
                archived: false,
                has_tasks: false,
            }
        }
    }

    #[derive(Deserialize)]
    struct MatchCase {
        query: String,
        row: CaseRow,
        matches: bool,
    }

    fn cases() -> (Cases, SearchVocabulary) {
        let cases: Cases = serde_json::from_str(CASES).unwrap();
        let vocabulary = SearchVocabulary {
            colors: cases
                .vocabulary
                .colors
                .iter()
                .map(|(color, names)| (*color, names.clone()))
                .collect(),
            private_names: cases.vocabulary.private_names.clone(),
            projects: cases.vocabulary.projects.clone(),
            categories: cases
                .vocabulary
                .categories
                .iter()
                .map(|category| (category.id.clone(), category.name.clone()))
                .collect(),
        };
        (cases, vocabulary)
    }

    #[test]
    fn the_shared_cases_read_alike() {
        let (cases, vocabulary) = cases();
        assert_eq!(vocabulary.colors.len(), NoteColor::ALL.len());
        for case in cases.parse {
            let expected = ParsedSearch {
                text: case.text,
                filters: case.filters.map(|filters| SearchFilters {
                    colors: filters.colors,
                    places: filters
                        .places
                        .into_iter()
                        .map(|place| PlaceFilter {
                            prefix: place.prefix,
                            private: place.private,
                            projects: place.projects,
                        })
                        .collect(),
                    open: filters.open,
                    categories: filters.categories,
                    pinned: filters.pinned,
                    archived: filters.archived,
                    has_tasks: filters.has_tasks,
                }),
            };
            assert_eq!(
                parse_search(&case.query, &vocabulary),
                expected,
                "{}",
                case.query
            );
        }
    }

    #[test]
    fn the_shared_cases_match_alike() {
        let (cases, vocabulary) = cases();
        for case in cases.matching {
            let filters = parse_search(&case.query, &vocabulary).filters.unwrap();
            let row = FilterRow {
                color: case.row.color,
                on_desktop: case.row.on_desktop,
                project: case.row.project.as_deref(),
                categories: &case.row.categories,
                pinned: case.row.pinned,
                archived: case.row.archived,
                has_tasks: case.row.has_tasks,
            };
            assert_eq!(filters.matches(row), case.matches, "{}", case.query);
        }
    }

    #[test]
    fn the_vocabulary_takes_keys_the_language_and_own_names() {
        let own = BTreeMap::from([(NoteColor::Sky, " Arbeit ".to_owned())]);
        let vocabulary = SearchVocabulary::new(Language::De, &own, ["Atlas-Web".to_owned()]);
        let colors = |query: &str| {
            parse_search(query, &vocabulary)
                .filters
                .map(|filters| filters.colors)
                .unwrap_or_default()
        };
        let german = Translator::new(Language::De).t(Key::ColorSky);
        assert_ne!(german, "Sky");
        assert_eq!(colors("color:sky"), [NoteColor::Sky]);
        assert_eq!(colors(&format!("color:{german}")), [NoteColor::Sky]);
        assert_eq!(colors("color:ARBEIT"), [NoteColor::Sky]);
        // Another language's name is text in this one.
        assert!(colors("color:menthe").is_empty());
        assert_eq!(
            vocabulary.private_names,
            [
                "private".to_owned(),
                Translator::new(Language::De)
                    .t(Key::LevelPrivate)
                    .to_lowercase()
            ]
        );
        assert_eq!(vocabulary.projects, ["atlas-web"]);
    }

    /// Only a word starting with `in:` asks for the projects; a filter needs one to be a place.
    #[test]
    fn only_an_in_word_asks_for_the_projects() {
        for query in ["in:atlas", "plan IN:shop", "x\tIn:", "color:mint in:"] {
            assert!(names_a_place(query), "{query}");
        }
        for query in [
            "",
            "plan",
            "color:mint open:",
            "join:x",
            "i",
            "ün:x",
            "\u{130}n:x",
        ] {
            assert!(!names_a_place(query), "{query}");
        }
        // Whatever `names_a_place` passes by is never an `in:` filter.
        let vocabulary = SearchVocabulary {
            projects: vec!["atlas".to_owned()],
            private_names: vec!["private".to_owned()],
            ..SearchVocabulary::default()
        };
        for query in ["join:atlas", "xin:atlas", "\u{130}n:atlas"] {
            assert!(!names_a_place(query), "{query}");
            assert_eq!(parse_search(query, &vocabulary).filters, None, "{query}");
        }
    }

    /// The tip in the search field names words that work as filters, in every language.
    #[test]
    fn the_tip_names_working_filters_in_every_language() {
        const KEYS: [&str; 7] = [
            "color:",
            "in:",
            "open:",
            "category:",
            "is:pinned",
            "is:archived",
            "has:tasks",
        ];
        for language in Language::ALL {
            let tip = Translator::new(language).t(Key::SearchFiltersTip);
            let words: Vec<&str> = tip
                .split_whitespace()
                .filter(|word| KEYS.iter().any(|key| word.starts_with(key)))
                .collect();
            assert_eq!(words.len(), KEYS.len(), "{language}");
            for (word, key) in words.iter().zip(KEYS) {
                assert!(word.starts_with(key), "{language}: {word}");
            }
            // The category the tip names stands for any of the person's own.
            let named = words[3].trim_start_matches("category:").to_lowercase();
            let vocabulary = SearchVocabulary::new(language, &BTreeMap::new(), Vec::new())
                .with_categories([("c-1".to_owned(), named)]);
            let parsed = parse_search(&words.join(" "), &vocabulary);
            assert_eq!(parsed.text, "", "{language}");
            let filters = parsed.filters.unwrap();
            assert_eq!(filters.colors.len(), 1, "{language}");
            assert!(filters.places[0].private, "{language}");
            assert!(filters.open, "{language}");
            assert_eq!(filters.categories, ["c-1"], "{language}");
            assert!(
                filters.pinned && filters.archived && filters.has_tasks,
                "{language}"
            );
        }
    }
}
