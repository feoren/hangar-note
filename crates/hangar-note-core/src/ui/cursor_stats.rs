//! The numbers of the status line under a note: where the cursor stands, how much is selected and
//! how long the text is. Ported from `src/cursorStats.ts` and the recount rule of `src/editor.ts`.
//! The wording ("Ln 3, Col 811") is the i18n module's, the digits the operating system's
//! (`GetNumberFormatEx`).
//!
//! Characters are counted as a person sees them: extended grapheme clusters, as
//! `Intl.Segmenter` counts them. An emoji such as a thumbs up, a flag or a family made of several
//! code points counts once, a letter with a combining accent counts once, and a line break counts
//! once, `\r\n` included.

use unicode_segmentation::UnicodeSegmentation;

use super::utf16;

/// Texts up to this many UTF-16 units are recounted on every change; longer ones only once typing
/// pauses for [`RECOUNT_DELAY_MS`], while the last count stands.
pub const RECOUNT_AT_ONCE: usize = 50_000;
pub const RECOUNT_DELAY_MS: u64 = 200;

/// Whether the length of a text of `units` UTF-16 units is counted at once; `now` asks for it
/// whatever the length (a new text, not a keystroke).
pub fn recount_at_once(units: usize, now: bool) -> bool {
    now || units <= RECOUNT_AT_ONCE
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorStats {
    /// Line of the cursor, 1-based.
    pub line: usize,
    /// Column of the cursor in characters, 1-based.
    pub column: usize,
    /// Characters in the selection, 0 without one.
    pub selected: usize,
    /// Characters in the whole text.
    pub length: usize,
}

/// Below U+0300 every character stands alone: no combining marks, joiners, variation selectors
/// or surrogates live there. Only `\r\n` forms one cluster of two.
const FIRST_JOINING: char = '\u{300}';

/// Characters in `text` as a person counts them (grapheme clusters).
pub fn count_chars(text: &str) -> usize {
    if text.chars().all(|c| c < FIRST_JOINING) {
        return text.chars().count() - text.matches("\r\n").count();
    }
    text.graphemes(true).count()
}

/// Characters of a text given as its lines (without their breaks), each break counting once, so
/// a long note is never joined into one string.
pub fn count_lines<'a>(lines: impl IntoIterator<Item = &'a str>) -> usize {
    let mut count: isize = -1;
    for line in lines {
        count += count_chars(line) as isize + 1;
    }
    usize::try_from(count).unwrap_or(0)
}

/// The status line's numbers for `text` with the selection from `anchor` to `head`, both UTF-16
/// positions as RichEdit gives them (`anchor == head` is a plain cursor). Lines end at `\r\n`,
/// `\r` or `\n`.
pub fn cursor_stats(text: &str, anchor: usize, head: usize) -> CursorStats {
    cursor_stats_with_length(text, anchor, head, count_chars(text))
}

/// [`cursor_stats`] with the text's length given: counted already, or the last count while a long
/// text waits for its recount ([`recount_at_once`]), so a keystroke costs only the text up to the
/// cursor and the selection, as `cursorReporter` in `src/editor.ts` keeps it.
pub fn cursor_stats_with_length(
    text: &str,
    anchor: usize,
    head: usize,
    length: usize,
) -> CursorStats {
    let before = utf16::slice(text, 0, head);
    let mut line = 1;
    let mut line_start = 0;
    let bytes = before.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'\r' if bytes.get(at + 1) == Some(&b'\n') => {
                at += 2;
            }
            b'\r' | b'\n' => at += 1,
            _ => {
                at += 1;
                continue;
            }
        }
        line += 1;
        line_start = at;
    }
    CursorStats {
        line,
        column: count_chars(&before[line_start..]) + 1,
        selected: count_chars(utf16::slice(text, anchor.min(head), anchor.max(head))),
        length,
    }
}

/// The last numbers shown. The frontend's store tells its listeners of a change; natively the
/// status line repaints when [`CursorStore::set`] says something changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CursorStore {
    current: Option<CursorStats>,
}

impl CursorStore {
    pub fn get(&self) -> Option<CursorStats> {
        self.current
    }

    /// New numbers; `true` when they differ from the last ones.
    pub fn set(&mut self, stats: Option<CursorStats>) -> bool {
        if self.current == stats {
            return false;
        }
        self.current = stats;
        true
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `src/cursorStats.test.ts` for the counting, one test per `it`, same inputs and
    //! expectations. The cases of `footerText` and `formatCount` word the numbers and belong to
    //! the i18n module and the operating system's number format.
    use super::*;

    const THUMBS: &str = "\u{1f44d}";
    /// Man, zero width joiner, woman, joiner, girl: one family, five code points.
    const FAMILY: &str = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
    /// Regional indicators D and E: the German flag, two code points.
    const FLAG: &str = "\u{1f1e9}\u{1f1ea}";
    /// "e" and a combining acute accent.
    const E_ACUTE: &str = "e\u{301}";

    fn stats(line: usize, column: usize, selected: usize, length: usize) -> CursorStats {
        CursorStats {
            line,
            column,
            selected,
            length,
        }
    }

    // cursorStats.test.ts, "countChars": "counts plain text by its letters and a CRLF line break
    // once".
    #[test]
    fn counts_plain_text_by_its_letters_and_a_crlf_line_break_once() {
        assert_eq!(count_chars(""), 0);
        assert_eq!(count_chars("Milch"), 5);
        assert_eq!(count_chars("Ä ö ß"), 5);
        assert_eq!(count_chars("a\nb"), 3);
        assert_eq!(count_chars("a\r\nb"), 3);
        assert_eq!(count_chars("a\rb"), 3);
        assert_eq!(count_chars("\r\n\r\n"), 2);
    }

    // "counts every emoji and accented letter once, however many code units it takes".
    #[test]
    fn counts_every_emoji_and_accented_letter_once() {
        assert_eq!(count_chars(THUMBS), 1);
        assert_eq!(count_chars(FAMILY), 1);
        assert_eq!(count_chars(FLAG), 1);
        assert_eq!(count_chars(E_ACUTE), 1);
        assert_eq!(count_chars(&format!("Hi {THUMBS}{FLAG}!")), 6);
        assert_eq!(count_chars(&format!("{FAMILY}\r\n{THUMBS}")), 3);
    }

    // "counts lines as the joined text would count, one per break".
    #[test]
    fn counts_lines_as_the_joined_text_would_count() {
        assert_eq!(count_lines([]), 0);
        assert_eq!(count_lines([""]), 0);
        assert_eq!(
            count_lines(["eins", "", THUMBS]),
            count_chars(&format!("eins\n\n{THUMBS}"))
        );
    }

    // "cursorStats": "gives line and column 1-based, at the start, inside and at the end".
    #[test]
    fn gives_line_and_column_1_based_at_the_start_inside_and_at_the_end() {
        let text = "eins\nzwei\ndrei";
        assert_eq!(cursor_stats(text, 0, 0), stats(1, 1, 0, 14));
        assert_eq!(cursor_stats(text, 7, 7), stats(2, 3, 0, 14));
        assert_eq!(cursor_stats(text, 14, 14), stats(3, 5, 0, 14));
        // Right after a break the cursor stands at the start of the next line.
        let after = cursor_stats(text, 5, 5);
        assert_eq!((after.line, after.column), (2, 1));
    }

    // "treats CRLF and CR line ends like LF".
    #[test]
    fn treats_crlf_and_cr_line_ends_like_lf() {
        assert_eq!(cursor_stats("eins\r\nzwei", 8, 8), stats(2, 3, 0, 9));
        assert_eq!(cursor_stats("a\rb", 3, 3), stats(2, 2, 0, 3));
    }

    // "counts an emoji before the cursor as one column".
    #[test]
    fn counts_an_emoji_before_the_cursor_as_one_column() {
        let text = format!("{FAMILY}{THUMBS}x");
        let end = utf16::len(&text);
        let at = cursor_stats(&text, end, end);
        assert_eq!((at.column, at.length), (4, 3));
    }

    // "counts the selection in characters, in either direction and across lines".
    #[test]
    fn counts_the_selection_in_characters_in_either_direction_and_across_lines() {
        let text = format!("ab{THUMBS}\ncd");
        let end = utf16::len(&text);
        assert_eq!(cursor_stats(&text, 0, end), stats(2, 3, 6, 6));
        assert_eq!(cursor_stats(&text, end, 0), stats(1, 1, 6, 6));
        assert_eq!(cursor_stats(&text, 2, 2 + utf16::len(THUMBS)).selected, 1);
    }

    // "createCursorStore": "tells its listeners only of changed numbers".
    #[test]
    fn tells_of_changed_numbers_only() {
        let mut store = CursorStore::default();
        let mut heard = 0;
        assert_eq!(store.get(), None);
        heard += usize::from(store.set(Some(stats(1, 1, 0, 0))));
        heard += usize::from(store.set(Some(stats(1, 1, 0, 0))));
        assert_eq!(heard, 1);
        heard += usize::from(store.set(Some(stats(1, 2, 0, 1))));
        assert_eq!(heard, 2);
        assert!(store.set(Some(stats(2, 1, 0, 2))));
        assert_eq!(store.get(), Some(stats(2, 1, 0, 2)));
    }

    // From `src/editor.ts`: until the pause, the last count stands; line and column are current.
    #[test]
    fn a_given_length_stands_while_the_cursor_is_current() {
        let text = "eins\nzwei";
        assert_eq!(cursor_stats_with_length(text, 7, 7, 3), stats(2, 3, 0, 3));
        assert_eq!(
            cursor_stats_with_length(text, 0, 9, count_chars(text)),
            cursor_stats(text, 0, 9)
        );
    }

    // From `src/editor.ts`: long texts are recounted after a pause unless asked for at once.
    #[test]
    fn long_texts_are_recounted_after_a_pause() {
        assert!(recount_at_once(RECOUNT_AT_ONCE, false));
        assert!(!recount_at_once(RECOUNT_AT_ONCE + 1, false));
        assert!(recount_at_once(RECOUNT_AT_ONCE + 1, true));
    }
}
