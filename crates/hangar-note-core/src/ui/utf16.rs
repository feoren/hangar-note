//! UTF-16 positions in a Rust string (see "Text positions" in [`super`]).

/// The length of `text` in UTF-16 code units, JavaScript's `text.length`.
pub fn len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// The byte index in `text` of the UTF-16 position `offset`. A position past the end is the end,
/// as `slice` clamps it; a position inside a surrogate pair rounds down to the start of that
/// character, since a `&str` cannot be cut there.
pub fn byte_at(text: &str, offset: usize) -> usize {
    let mut units = 0;
    for (index, c) in text.char_indices() {
        let next = units + c.len_utf16();
        if next > offset {
            return index;
        }
        units = next;
    }
    text.len()
}

/// `text.slice(from, to)` in JavaScript, with UTF-16 positions; empty when `to <= from`.
pub fn slice(text: &str, from: usize, to: usize) -> &str {
    let start = byte_at(text, from);
    let end = byte_at(text, to);
    if end <= start {
        ""
    } else {
        &text[start..end]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_cuts_in_utf16_units() {
        let text = "a\u{1f44d}b";
        assert_eq!(len(text), 4);
        assert_eq!(byte_at(text, 1), 1);
        // Inside the surrogate pair: the start of the emoji.
        assert_eq!(byte_at(text, 2), 1);
        assert_eq!(byte_at(text, 3), 5);
        assert_eq!(byte_at(text, 99), text.len());
        assert_eq!(slice(text, 1, 3), "\u{1f44d}");
        assert_eq!(slice(text, 3, 1), "");
        assert_eq!(slice("ein Wort", 4, 8), "Wort");
    }
}
