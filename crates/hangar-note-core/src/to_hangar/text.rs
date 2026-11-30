//! The text of a note as Hangar takes it for a waiting card: counted after Hangar's own cleaning
//! (`partners::clean_message` in Hangar's `src-tauri/src/partners.rs`, ported rule for rule), so
//! Hangar Note says "too long" before it sends and never cuts a text (contract, "Hangar's side
//! (phase 2)": no silent shortening). The text goes out as stored; Hangar cleans it itself.

/// The most characters Hangar takes after its cleaning.
pub const MAX_SEND_CHARS: usize = 8000;
/// A line that starts so poses as the head of a message between partners; Hangar refuses it.
const HEADER_START: &str = "[Message from ";

/// Why a text cannot go to Hangar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextProblem {
    /// Nothing left after the cleaning.
    Empty,
    /// More than [`MAX_SEND_CHARS`] after the cleaning; `chars` is the count.
    TooLong { chars: usize },
    /// A line poses as a message head (`[Message from `).
    PosesAsHeader,
}

/// The invisible characters Hangar removes (`partners::is_hidden`), the marks of the writing
/// direction (U+202A to U+202E, U+2066 to U+2069) among them.
pub(crate) fn is_hidden(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{180E}'
            | '\u{3164}'
            | '\u{FFA0}'
            | '\u{200B}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{206A}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{E0000}'..='\u{E007F}'
    )
}

/// The text as Hangar would paste it: line breaks (also U+2028 and U+2029) as `\n`, every control
/// character but newline and tab and every invisible character removed, trimmed.
fn cleaned(text: &str) -> String {
    let cleaned: String = text
        .replace("\r\n", "\n")
        .chars()
        .map(|c| match c {
            '\r' | '\u{2028}' | '\u{2029}' => '\n',
            other => other,
        })
        .filter(|c| *c == '\n' || *c == '\t' || !(c.is_control() || is_hidden(*c)))
        .collect();
    cleaned.trim().to_owned()
}

/// Whether Hangar takes `text`, judged as Hangar judges it. Returns the count after the cleaning.
pub fn check_text(text: &str) -> Result<usize, TextProblem> {
    let cleaned = cleaned(text);
    if cleaned.is_empty() {
        return Err(TextProblem::Empty);
    }
    let chars = cleaned.chars().count();
    if chars > MAX_SEND_CHARS {
        return Err(TextProblem::TooLong { chars });
    }
    let poses = cleaned.lines().any(|line| {
        line.trim_start()
            .get(..HEADER_START.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(HEADER_START))
    });
    if poses {
        return Err(TextProblem::PosesAsHeader);
    }
    Ok(chars)
}

/// The `source` of a send: the note's title by the title rule (`notes::validate_title`, as
/// `capture`'s `source`), or none for an untitled note. Never cut: a title that breaks the rule
/// sends no source.
pub fn source_of(title: &str) -> Option<String> {
    crate::notes::validate_title(title).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_follows_hangars_cleaning() {
        assert_eq!(check_text("Hallo"), Ok(5));
        // CRLF is one character, controls and invisible characters do not count, nor the white
        // space around the text (the tab at the end included).
        assert_eq!(check_text("  a\r\nb\u{7}\u{200B}\u{FEFF}c\t  "), Ok(4));
        assert_eq!(check_text("a\tb"), Ok(3));
        assert_eq!(check_text("ä😀"), Ok(2));
        assert_eq!(check_text("a\u{2028}b"), Ok(3));
        let exactly = "x".repeat(MAX_SEND_CHARS);
        assert_eq!(check_text(&exactly), Ok(MAX_SEND_CHARS));
        // Invisible characters beyond the limit are not counted.
        assert_eq!(
            check_text(&format!("{exactly}{}", "\u{200B}".repeat(50))),
            Ok(MAX_SEND_CHARS)
        );
        assert_eq!(
            check_text(&"x".repeat(MAX_SEND_CHARS + 1)),
            Err(TextProblem::TooLong {
                chars: MAX_SEND_CHARS + 1
            })
        );
        // Characters, not bytes: 8000 emoji are fine.
        assert_eq!(check_text(&"😀".repeat(MAX_SEND_CHARS)), Ok(MAX_SEND_CHARS));
    }

    #[test]
    fn empty_and_posing_texts_are_told_apart() {
        for empty in ["", "   ", "\r\n\t", "\u{200B}\u{FEFF}", "\u{1b}"] {
            assert_eq!(check_text(empty), Err(TextProblem::Empty), "{empty:?}");
        }
        for posing in ["[Message from Alice]\nhi", "note\n   [message FROM bob]"] {
            assert_eq!(
                check_text(posing),
                Err(TextProblem::PosesAsHeader),
                "{posing}"
            );
        }
        assert_eq!(check_text("a [Message from x]"), Ok(18));
    }

    #[test]
    fn the_source_is_the_title_by_the_title_rule() {
        assert_eq!(source_of("  Plan  ").as_deref(), Some("Plan"));
        assert_eq!(source_of(""), None);
        assert_eq!(source_of("\u{200B}"), None);
        assert_eq!(source_of(&"x".repeat(201)), None);
        assert_eq!(source_of("a\u{7}b"), None);
    }
}
