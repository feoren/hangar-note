//! Comparing scopes, the automatic title of a note, sorting and the color filter. Ported from
//! `src/notes.ts`.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use super::note_text::{shorten, strip_line_marks};
use super::{collapse_spaces, js_trim, split_lines};
use crate::meta::NoteColor;
use crate::notes::NoteFolder;
use crate::service::NoteRow;

/// The backend's title limit ([`crate::notes::MAX_TITLE_CHARS`]).
pub const MAX_TITLE_LENGTH: usize = crate::notes::MAX_TITLE_CHARS;

/// Longest title derived from the text itself, in characters; the list truncates anyway.
pub const AUTO_TITLE_LENGTH: usize = 60;

/// Comparison key of a scope, as the frontend computes it: separators unified, no trailing one,
/// and a Windows path (a drive letter or `//server`) lowercased. General is the empty key, so it
/// collides with no folder, not even with `/`. Unlike [`crate::notes::normalize_path`] it does not
/// depend on the platform it runs on, which is what the frontend's tests expect.
pub fn folder_id(folder: &NoteFolder) -> String {
    let Some(path) = &folder.path else {
        return String::new();
    };
    let path = path.to_string_lossy();
    let mut slashes = String::with_capacity(path.len());
    for c in path.chars() {
        let separator = c == '/' || c == '\\';
        if !(separator && slashes.ends_with('/')) {
            slashes.push(if separator { '/' } else { c });
        }
    }
    if slashes.len() > 1 && slashes.ends_with('/') {
        slashes.pop();
    }
    let bytes = slashes.as_bytes();
    let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if drive || slashes.starts_with("//") {
        slashes.to_lowercase()
    } else {
        slashes
    }
}

pub fn same_folder(a: &NoteFolder, b: &NoteFolder) -> bool {
    folder_id(a) == folder_id(b)
}

/// The last part of a path, for chips and rows.
pub fn folder_name(path: &str) -> &str {
    path.split(['\\', '/'])
        .rfind(|part| !part.is_empty())
        .unwrap_or(path)
}

/// Valid title by the backend's rules, or `None`: trimmed, not empty, at most
/// [`MAX_TITLE_LENGTH`] characters, no control characters (line breaks and the line and
/// paragraph separators U+2028 and U+2029 included, `naming::is_title_control`).
pub fn clean_title(text: &str) -> Option<String> {
    let title = js_trim(text);
    if title.is_empty() || title.chars().count() > MAX_TITLE_LENGTH {
        return None;
    }
    if title.chars().any(crate::naming::is_title_control) {
        return None;
    }
    Some(title.to_owned())
}

/// `\\([\\`*_~[\]])|[*_`~]+` replaced as the frontend does: Markdown marks go, escaped characters
/// stay as typed, so "x\_y" (a captured folder name in a heading) gives "x_y", not "x\y".
fn unmark(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.peek() {
                Some(&next @ ('\\' | '`' | '*' | '_' | '~' | '[' | ']')) => {
                    out.push(next);
                    chars.next();
                }
                _ => out.push(c),
            },
            '*' | '_' | '`' | '~' => {}
            _ => out.push(c),
        }
    }
    out
}

/// Title from the first line with content: without leading Markdown characters (heading, list,
/// quote, task) and without emphasis, truncated to [`AUTO_TITLE_LENGTH`] characters. `None` if
/// the text has no such line yet.
pub fn title_from_text(text: &str) -> Option<String> {
    for raw in split_lines(text) {
        let line = collapse_spaces(&unmark(strip_line_marks(raw)));
        let line = js_trim(&line);
        if line.is_empty() || line.chars().all(|c| matches!(c, '-' | '=' | '#' | '>')) {
            continue;
        }
        return clean_title(&shorten(line, AUTO_TITLE_LENGTH));
    }
    None
}

/// Is the title still the one a new note got ("Note 3" in any language)? Then it may follow the
/// first line; a title the person chose stays. `untitled_bases` are the words of every language.
/// The frontend lowercases with the UI locale (`toLocaleLowerCase`); this uses the locale-free
/// mapping, which differs only for Turkish and Lithuanian dotted and dotless i.
pub fn is_untitled<S: AsRef<str>>(title: &str, untitled_bases: &[S]) -> bool {
    let lower = js_trim(title).to_lowercase();
    untitled_bases.iter().any(|base| {
        let prefix = format!("{} ", base.as_ref().to_lowercase());
        lower
            .strip_prefix(&prefix)
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// What a note should be called after its text changed, or `None` to keep its title.
pub fn next_auto_title<S: AsRef<str>>(
    title: &str,
    auto_titled: bool,
    text: &str,
    untitled_bases: &[S],
) -> Option<String> {
    if !auto_titled && !is_untitled(title, untitled_bases) {
        return None;
    }
    title_from_text(text).filter(|next| next != title)
}

/// A note together with its scope: "All" and the search mix scopes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteRef {
    pub folder: NoteFolder,
    pub id: String,
}

/// Same note (same scope, same ID).
pub fn same_note(a: &NoteRef, b: &NoteRef) -> bool {
    a.id == b.id && same_folder(&a.folder, &b.folder)
}

/// Key of a note for maps.
pub fn note_key(note: &NoteRef) -> String {
    format!("{}\n{}", folder_id(&note.folder), note.id)
}

/// A row that can be sorted by its last change.
pub trait Dated {
    /// Unix time in milliseconds; `None` sorts last.
    fn updated_at(&self) -> Option<u64>;
    fn title(&self) -> &str;
}

/// A row that carries a note color.
pub trait Colored {
    fn color(&self) -> NoteColor;
}

impl Dated for NoteRow {
    fn updated_at(&self) -> Option<u64> {
        self.updated_at
    }
    fn title(&self) -> &str {
        &self.title
    }
}

impl Colored for NoteRow {
    fn color(&self) -> NoteColor {
        self.color
    }
}

/// Most recent change first; notes without a time last, then by title. `compare_titles` is the
/// frontend's `localeCompare`, a collation of the UI language (natively `CompareStringEx`).
pub fn by_last_change<T: Dated + Clone>(
    notes: &[T],
    compare_titles: impl Fn(&str, &str) -> Ordering,
) -> Vec<T> {
    let mut sorted = notes.to_vec();
    let time = |note: &T| note.updated_at().map_or(-1, i128::from);
    sorted.sort_by(|a, b| {
        time(b)
            .cmp(&time(a))
            .then_with(|| compare_titles(a.title(), b.title()))
    });
    sorted
}

/// The rows in the chosen colors; no color chosen shows all.
pub fn filter_by_colors<T: Colored + Clone>(rows: &[T], colors: &BTreeSet<NoteColor>) -> Vec<T> {
    rows.iter()
        .filter(|row| colors.is_empty() || colors.contains(&row.color()))
        .cloned()
        .collect()
}

/// How many rows each color has, for the filter chips; a color without rows has no entry.
pub fn color_counts<T: Colored>(rows: &[T]) -> BTreeMap<NoteColor, usize> {
    let mut counts = BTreeMap::new();
    for row in rows {
        *counts.entry(row.color()).or_insert(0) += 1;
    }
    counts
}

/// The name a window carries for the taskbar and Alt+Tab.
pub const APP_NAME: &str = "Hangar Note";

/// Longest note title in a sticky window's title, in characters.
pub const WINDOW_TITLE_CHARS: usize = 60;

/// The title of a sticky window, for the taskbar and Alt+Tab: "<title> · Hangar Note", or
/// "`untitled` · Hangar Note" without a title. Only the note's title, never its text, so the
/// taskbar or a shared screen shows no more than the notes area's list does. Invisible characters
/// are dropped (`naming::without_invisible`: zero-width and format characters, the direction
/// marks among them, which could reorder or hide what the taskbar shows; security review B7;
/// emoji sequences and Persian or Indic spelling keep their joiners, as in the list), control
/// characters (the line and paragraph separators included, `naming::is_title_control`) and runs
/// of white space become one space, and a title longer than
/// [`WINDOW_TITLE_CHARS`] characters is cut to that length, its last one an ellipsis. Shared by
/// the Tauri app and the native one, so both name their windows alike.
pub fn sticky_window_title(title: &str, untitled: &str) -> String {
    let clean = |text: &str| -> String {
        let kept: String = crate::naming::without_invisible(text)
            .chars()
            .map(|c| {
                if crate::naming::is_title_control(c) {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        kept.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let mut name = clean(title);
    if name.is_empty() {
        name = clean(untitled);
    }
    if name.chars().count() > WINDOW_TITLE_CHARS {
        let cut: String = name.chars().take(WINDOW_TITLE_CHARS - 1).collect();
        name = format!("{}…", cut.trim_end());
    }
    if name.is_empty() {
        APP_NAME.to_owned()
    } else {
        format!("{name} · {APP_NAME}")
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `src/notes.test.ts`, one test per `it`, same inputs and expectations, and the
    //! sticky window's title, whose cases came along from `src-tauri/src/windows.rs`.
    use super::*;

    fn at(path: &str) -> NoteFolder {
        NoteFolder::at(path)
    }

    // notes.test.ts, "scopes": "compare Windows paths ignoring case and separator differences".
    #[test]
    fn compare_windows_paths_ignoring_case_and_separator_differences() {
        assert!(same_folder(
            &at("C:\\Repo\\Hangar\\"),
            &at("c:/repo/hangar")
        ));
        assert!(!same_folder(&at("/home/a/Repo"), &at("/home/a/repo")));
        assert!(same_folder(&NoteFolder::general(), &NoteFolder::general()));
        assert!(!same_folder(&NoteFolder::general(), &at("/")));
    }

    // "name a folder by its last part".
    #[test]
    fn name_a_folder_by_its_last_part() {
        assert_eq!(folder_name("C:\\Projects\\Web Shop\\"), "Web Shop");
        assert_eq!(folder_name("/home/a/repo"), "repo");
    }

    // "titles": "validate like the backend".
    #[test]
    fn titles_validate_like_the_backend() {
        assert_eq!(clean_title("  Ideas ").as_deref(), Some("Ideas"));
        assert_eq!(clean_title("   "), None);
        assert_eq!(clean_title("a\nb"), None);
        assert_eq!(clean_title(&"x".repeat(201)), None);
        assert!(clean_title(&"😀".repeat(200)).is_some());
        // The line and paragraph separators count as control characters (H1).
        assert_eq!(clean_title("a\u{2028}b"), None);
        assert_eq!(clean_title("a\u{2029}b"), None);
        assert_eq!(
            clean_title("\u{2028}Ideas\u{2029}").as_deref(),
            Some("Ideas")
        );
    }

    /// H1: the automatic title never carries a line or paragraph separator; inside the first line
    /// it parts words like a space, as `\s` does in the frontend.
    #[test]
    fn line_and_paragraph_separators_part_words_in_the_automatic_title() {
        assert_eq!(
            title_from_text("Plan\u{2028}B\u{2029}C\nmore").as_deref(),
            Some("Plan B C")
        );
        assert_eq!(
            title_from_text("\u{2028}\u{2029}\nText").as_deref(),
            Some("Text")
        );
        assert_eq!(
            next_auto_title("Notiz 1", false, "# Plan\u{2029}B", &["Notiz"]).as_deref(),
            Some("Plan B")
        );
    }

    // "titleFromText": "takes the first non-empty line without Markdown characters".
    #[test]
    fn takes_the_first_non_empty_line_without_markdown_characters() {
        let title = |text: &str| title_from_text(text);
        assert_eq!(title("# Shopping\n- Milk").as_deref(), Some("Shopping"));
        assert_eq!(
            title("\n\n  ## **Plan** for `tomorrow`  \n").as_deref(),
            Some("Plan for tomorrow")
        );
        assert_eq!(
            title("- [ ] Build release").as_deref(),
            Some("Build release")
        );
        assert_eq!(title("> Quote").as_deref(), Some("Quote"));
        assert_eq!(title("1. Step one").as_deref(), Some("Step one"));
        assert_eq!(title("---\nText").as_deref(), Some("Text"));
    }

    // "keeps escaped characters of a captured heading".
    #[test]
    fn keeps_escaped_characters_of_a_captured_heading() {
        assert_eq!(
            title_from_text("_Aus my\\_project, 26. Nov._\n\n```\nx\n```").as_deref(),
            Some("Aus my_project, 26. Nov.")
        );
    }

    // "returns null without content".
    #[test]
    fn returns_none_without_content() {
        assert_eq!(title_from_text(""), None);
        assert_eq!(title_from_text("   \n#\n- \n"), None);
    }

    // "shortens long lines with an ellipsis".
    #[test]
    fn shortens_long_lines_with_an_ellipsis() {
        let title = title_from_text(&"a".repeat(100));
        assert_eq!(title, Some(format!("{}…", "a".repeat(59))));
        assert_eq!(title.unwrap_or_default().chars().count(), 60);
    }

    const BASES: [&str; 2] = ["Notiz", "Note"];

    // "isUntitled": "recognizes names of new notes in every language".
    #[test]
    fn recognizes_names_of_new_notes_in_every_language() {
        assert!(is_untitled("Notiz 1", &BASES));
        assert!(is_untitled("note 12", &BASES));
        assert!(!is_untitled("Notizen", &BASES));
        assert!(!is_untitled("Notiz 1a", &BASES));
        assert!(!is_untitled("Shopping", &BASES));
    }

    // "decides when a title follows the first line".
    #[test]
    fn decides_when_a_title_follows_the_first_line() {
        let bases = ["Notiz"];
        assert_eq!(
            next_auto_title("Notiz 3", false, "# Plan", &bases).as_deref(),
            Some("Plan")
        );
        assert_eq!(next_auto_title("Plan", true, "Plan\nmore", &bases), None);
        assert_eq!(
            next_auto_title("Plan", true, "Neu", &bases).as_deref(),
            Some("Neu")
        );
        assert_eq!(next_auto_title("Mine", false, "Other", &bases), None);
        assert_eq!(next_auto_title("Notiz 1", true, "  ", &bases), None);
    }

    #[derive(Debug, Clone)]
    struct Row {
        title: &'static str,
        updated_at: Option<u64>,
        color: NoteColor,
    }

    impl Dated for Row {
        fn updated_at(&self) -> Option<u64> {
            self.updated_at
        }
        fn title(&self) -> &str {
            self.title
        }
    }

    impl Colored for Row {
        fn color(&self) -> NoteColor {
            self.color
        }
    }

    fn row(title: &'static str, updated_at: Option<u64>, color: NoteColor) -> Row {
        Row {
            title,
            updated_at,
            color,
        }
    }

    // "lists": "sort by last change, notes without a time last".
    #[test]
    fn sort_by_last_change_notes_without_a_time_last() {
        let notes = [
            row("b", Some(1), NoteColor::Lemon),
            row("a", None, NoteColor::Lemon),
            row("c", Some(9), NoteColor::Lemon),
            row("d", Some(1), NoteColor::Lemon),
        ];
        let titles: Vec<&str> = by_last_change(&notes, str::cmp)
            .iter()
            .map(|n| n.title)
            .collect();
        assert_eq!(titles, ["c", "b", "d", "a"]);
    }

    // "tell notes of different scopes apart".
    #[test]
    fn tell_notes_of_different_scopes_apart() {
        let note = |folder: NoteFolder| NoteRef {
            folder,
            id: "1".into(),
        };
        let a = note(at("C:\\p"));
        assert!(same_note(&a, &note(at("c:/p"))));
        assert!(!same_note(&a, &note(NoteFolder::general())));
        assert_ne!(note_key(&a), note_key(&note(NoteFolder::general())));
    }

    fn color_rows() -> [Row; 3] {
        [
            row("a", None, NoteColor::Mint),
            row("b", None, NoteColor::Sky),
            row("c", None, NoteColor::Mint),
        ]
    }

    // "color filter": "shows everything without a choice and the chosen colors otherwise".
    #[test]
    fn shows_everything_without_a_choice_and_the_chosen_colors_otherwise() {
        let rows = color_rows();
        let set = |colors: &[NoteColor]| colors.iter().copied().collect::<BTreeSet<_>>();
        assert_eq!(filter_by_colors(&rows, &set(&[])).len(), 3);
        let mint: Vec<&str> = filter_by_colors(&rows, &set(&[NoteColor::Mint]))
            .iter()
            .map(|r| r.title)
            .collect();
        assert_eq!(mint, ["a", "c"]);
        assert_eq!(
            filter_by_colors(&rows, &set(&[NoteColor::Mint, NoteColor::Sky])).len(),
            3
        );
        assert!(filter_by_colors(&rows, &set(&[NoteColor::Rose])).is_empty());
    }

    // "counts the rows per color".
    #[test]
    fn counts_the_rows_per_color() {
        let counts = color_counts(&color_rows());
        assert_eq!(counts.get(&NoteColor::Mint), Some(&2));
        assert_eq!(counts.get(&NoteColor::Sky), Some(&1));
        assert_eq!(counts.get(&NoteColor::Rose), None);
    }

    #[test]
    fn a_sticky_window_is_titled_after_its_note_only() {
        assert_eq!(
            sticky_window_title("Einkaufen", "Notiz"),
            "Einkaufen · Hangar Note"
        );
        // Without a title the window is named in the chosen language.
        assert_eq!(sticky_window_title("", "Notiz"), "Notiz · Hangar Note");
        assert_eq!(sticky_window_title(" \t\r\n", "Note"), "Note · Hangar Note");
        assert_eq!(sticky_window_title("", ""), "Hangar Note");
        // Direction characters go, control characters part words like spaces.
        assert_eq!(
            sticky_window_title("Plan\r\nB\u{7}\u{202E}gnp.txt\u{2069}", "Note"),
            "Plan B gnp.txt · Hangar Note"
        );
        // The line and paragraph separators part words like control characters (H1).
        assert_eq!(
            sticky_window_title("Plan\u{2028}B\u{2029}\u{2029}C", "Note"),
            "Plan B C · Hangar Note"
        );
        assert_eq!(
            sticky_window_title("\u{2028}\u{2029}", "Note"),
            "Note · Hangar Note"
        );
        // Zero-width and other format characters go as well (B7).
        assert_eq!(
            sticky_window_title("a\u{200B}b", "Note"),
            "ab · Hangar Note"
        );
        assert_eq!(
            sticky_window_title("x\u{2060}y\u{FEFF}z\u{E0041}", "Note"),
            "xyz · Hangar Note"
        );
        assert_eq!(
            sticky_window_title("\u{200B}\u{200D}", "Note"),
            "Note · Hangar Note"
        );
        // A long title is cut to 60 characters, the last one an ellipsis.
        let long = sticky_window_title(&"x".repeat(200), "Note");
        let name = long.strip_suffix(" · Hangar Note").unwrap();
        assert_eq!(name.chars().count(), WINDOW_TITLE_CHARS);
        assert!(name.ends_with('…'));
        let exact = "ä".repeat(WINDOW_TITLE_CHARS);
        assert_eq!(
            sticky_window_title(&exact, "Note"),
            format!("{exact} · Hangar Note")
        );
    }
}
