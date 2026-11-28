//! `\p{L}`, `\p{N}` and `\p{M}` of the frontend's regular expressions. The standard library has
//! `char::is_numeric` (exactly `\p{N}`), but `char::is_alphabetic` is the Alphabetic property
//! (it takes in marks such as Devanagari vowel signs and symbols such as U+24B6 CIRCLED LATIN
//! CAPITAL LETTER A) and nothing names the marks, which the excerpt needs for a letter written
//! with a combining accent. The tables come from `regex-syntax` (see `Cargo.toml`), read once.

use std::sync::OnceLock;

use regex_syntax::hir::{Class, HirKind};

/// The sorted, disjoint ranges of a Unicode class written as a regular expression.
type Ranges = Vec<(char, char)>;

fn ranges(class: &str) -> Ranges {
    // The patterns are fixed and valid; a failure would mean the tables are missing, which the
    // tests below catch, and an empty class only makes the excerpt drop an underscore.
    let Ok(hir) = regex_syntax::parse(class) else {
        return Vec::new();
    };
    match hir.kind() {
        HirKind::Class(Class::Unicode(class)) => class
            .ranges()
            .iter()
            .map(|range| (range.start(), range.end()))
            .collect(),
        _ => Vec::new(),
    }
}

fn contains(ranges: &Ranges, c: char) -> bool {
    ranges
        .binary_search_by(|&(start, end)| {
            if end < c {
                std::cmp::Ordering::Less
            } else if start > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// `\p{L}`: General_Category Letter.
pub fn is_letter(c: char) -> bool {
    static LETTERS: OnceLock<Ranges> = OnceLock::new();
    contains(LETTERS.get_or_init(|| ranges(r"\p{L}")), c)
}

/// `\p{M}`: General_Category Mark.
pub fn is_mark(c: char) -> bool {
    static MARKS: OnceLock<Ranges> = OnceLock::new();
    contains(MARKS.get_or_init(|| ranges(r"\p{M}")), c)
}

/// `\p{N}`: General_Category Number, which `char::is_numeric` is by its definition.
pub fn is_number(c: char) -> bool {
    c.is_numeric()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_follow_the_general_category() {
        for c in ['a', 'Z', 'ß', 'и', '名', '\u{1d400}'] {
            assert!(is_letter(c), "{c:?}");
        }
        for c in ['1', '_', ' ', '\u{301}', '\u{24b6}', '\u{93e}'] {
            assert!(!is_letter(c), "{c:?}");
        }
        assert!(is_mark('\u{301}') && is_mark('\u{93e}') && !is_mark('e'));
        assert!(is_number('7') && is_number('\u{2167}') && is_number('\u{bd}') && !is_number('x'));
    }
}
