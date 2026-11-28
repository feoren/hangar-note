//! The pure logic of the windows, without a GUI type (ADR 0007): what the React frontend computes
//! in `src/*.ts` today, ported so that the native interface computes the same. Every module names
//! its TypeScript source, and its tests repeat that source's Vitest cases with the same inputs and
//! the same expectations, so both implementations are shown to agree while both exist.
//!
//! # Text positions
//!
//! Positions inside a text (a cursor, a selection, the box of a task) are **UTF-16 code units**,
//! the unit of JavaScript strings and of RichEdit's character positions (`EM_EXSETSEL`,
//! `EM_GETSEL`, `CHARRANGE`). So a position goes from the editor into these functions and back
//! without a conversion at every call, and the frontend's tests apply unchanged. A position inside
//! a surrogate pair cannot address a Rust `&str`; it rounds down to the start of that character
//! (see [`utf16::byte_at`]). Lengths that are counted for a person (excerpt, titles) are Unicode
//! scalar values, as `Array.from` counts them; the status line counts grapheme clusters
//! ([`cursor_stats`]). Line numbers are 0-based indices into the lines, as in the frontend.
//!
//! # Whitespace and letters
//!
//! JavaScript's `\s` and `trim` are not Rust's `char::is_whitespace`: [`js_space`] is the
//! frontend's set. Letters, digits and marks (`\p{L}`, `\p{N}`, `\p{M}`) come from
//! [`unicode_class`].

pub mod colors;
pub mod column_width;
pub mod cursor_stats;
pub mod errors;
pub mod footer;
pub mod keys;
pub mod leave_anyway;
pub mod list_edit;
pub mod looks;
pub mod markdown_style;
pub mod menu;
pub mod note_file;
pub mod note_text;
pub mod notices;
pub mod number_format;
pub mod relative_time;
pub mod saver;
pub mod scope;
pub mod sidebar_colors;
pub mod titles;
pub mod unicode_class;
pub mod utf16;

/// JavaScript's `\s` and the set `String.prototype.trim` removes: White_Space without U+0085
/// (NEXT LINE, which JavaScript does not count), plus U+FEFF (the byte order mark).
pub fn js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// `text.trim()` in JavaScript.
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(js_space)
}

/// `text.trimEnd()` in JavaScript.
pub fn js_trim_end(text: &str) -> &str {
    text.trim_end_matches(js_space)
}

/// `text.replace(/\s+/g, " ")` in JavaScript.
pub fn collapse_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_space = false;
    for c in text.chars() {
        if js_space(c) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

/// A JavaScript line terminator, which `.` in a regular expression does not match.
pub(crate) fn line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `text.split(/\r?\n/)` in JavaScript: a lone `\r` stays part of its line.
pub(crate) fn split_lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    let last = lines.len() - 1;
    for line in &mut lines[..last] {
        *line = line.strip_suffix('\r').unwrap_or(line);
    }
    lines
}

/// `Math.round` in JavaScript: halves round up, towards positive infinity.
pub(crate) fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_are_javascripts() {
        assert!(js_space(' ') && js_space('\u{a0}') && js_space('\u{feff}'));
        assert!(js_space('\u{2028}') && js_space('\u{3000}'));
        assert!(!js_space('\u{85}') && !js_space('x'));
        assert_eq!(js_trim("\u{feff} a \u{a0}"), "a");
        assert_eq!(collapse_spaces("a \t\n b"), "a b");
    }

    #[test]
    fn lines_split_at_lf_and_crlf_only() {
        assert_eq!(split_lines("a\r\nb\rc\n"), ["a", "b\rc", ""]);
        assert_eq!(split_lines(""), [""]);
        assert_eq!(split_lines("x\r"), ["x\r"]);
    }

    #[test]
    fn rounding_is_javascripts() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(260.4), 260.0);
    }
}
