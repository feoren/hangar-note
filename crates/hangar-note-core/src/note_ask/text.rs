//! The text of a note as a question reads it: folded for comparing, and cleared of everything
//! that must not leave with it (ADR 0070).

use std::collections::HashSet;

use crate::images::without_images;
use crate::naming::without_invisible;

/// Appends the folded form of `c`: lower case, without accents, full width as ASCII.
fn fold_char(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
        return;
    }
    // Combining accents of decomposed text go.
    if ('\u{300}'..='\u{36f}').contains(&c) {
        return;
    }
    if ('\u{ff01}'..='\u{ff5e}').contains(&c) {
        let narrow = char::from_u32(u32::from(c) - 0xfee0).unwrap_or(c);
        out.push(narrow.to_ascii_lowercase());
        return;
    }
    for lower in c.to_lowercase() {
        match lower {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => out.push('a'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'ď' | 'đ' => out.push('d'),
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => out.push('e'),
            'ğ' => out.push('g'),
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => out.push('i'),
            'ĺ' | 'ľ' | 'ł' => out.push('l'),
            'ñ' | 'ń' | 'ň' => out.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => out.push('o'),
            'ŕ' | 'ř' => out.push('r'),
            'ś' | 'ş' | 'š' | 'ș' => out.push('s'),
            'ß' => out.push_str("ss"),
            'ť' | 'ţ' | 'ț' => out.push('t'),
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'ź' | 'ż' | 'ž' => out.push('z'),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'ά' => out.push('α'),
            'έ' => out.push('ε'),
            'ή' => out.push('η'),
            'ί' | 'ϊ' | 'ΐ' => out.push('ι'),
            'ό' => out.push('ο'),
            'ύ' | 'ϋ' | 'ΰ' => out.push('υ'),
            'ώ' => out.push('ω'),
            'ς' => out.push('σ'),
            'ё' => out.push('е'),
            other if ('\u{300}'..='\u{36f}').contains(&other) => {}
            other => out.push(other),
        }
    }
}

/// `text` as words are compared.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        fold_char(c, &mut out);
    }
    out
}

/// Lines or pictures looked at between two questions whether to stop.
const STEPS: usize = 256;

/// The longest label Markdown knows.
const LABEL_CHARS: usize = 999;
/// How far the end of an `<img` with quoted attributes is looked for.
const TAG_BYTES: usize = 4_096;

/// How brackets are counted. Both ways are asked and the longer picture goes, so reading more of
/// Markdown never leaves more in.
#[derive(Clone, Copy, PartialEq)]
enum Read {
    /// Every bracket counts.
    Plain,
    /// As Markdown does: not an escaped one, none in a code span, and none in the quoted title or
    /// the `<address>` of a link. Quotes and code end with their line.
    Marked,
}

/// Where each bracket of `open` and `shut` closes, by its byte; `usize::MAX` for one that does
/// not before a blank line. One pass, so many openings stay cheap.
fn pairs(text: &str, open: u8, shut: u8, read: Read) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut to = vec![usize::MAX; text.len()];
    // The opening bracket, and whether a link's address follows it.
    let mut stack: Vec<(usize, bool)> = Vec::new();
    let mut blank = true;
    let mut escaped = false;
    // The byte that ends the code span, title or address being passed over.
    let mut until = None;
    let mut before = b' ';
    for (at, byte) in text.bytes().enumerate() {
        let previous = std::mem::replace(&mut before, byte);
        if byte == b'\n' {
            if blank {
                stack.clear();
            }
            blank = true;
            until = None;
            escaped = false;
            continue;
        }
        if !byte.is_ascii_whitespace() {
            blank = false;
        }
        if read == Read::Marked {
            if std::mem::take(&mut escaped) {
                continue;
            }
            if byte == b'\\' {
                escaped = true;
                continue;
            }
            if let Some(end) = until {
                if byte == end {
                    until = None;
                }
                continue;
            }
            let in_link = stack.last().is_some_and(|(_, link)| *link);
            until = match byte {
                b'`' if open == b'[' => Some(b'`'),
                b'"' | b'\'' if in_link && previous.is_ascii_whitespace() => Some(byte),
                b'<' if in_link && (previous == b'(' || previous.is_ascii_whitespace()) => {
                    Some(b'>')
                }
                _ => None,
            };
            if until.is_some() {
                continue;
            }
        }
        if byte == open {
            stack.push((at, at > 0 && bytes[at - 1] == b']'));
        } else if byte == shut {
            if let Some((from, _)) = stack.pop() {
                to[from] = at;
            }
        }
    }
    to
}

/// A label as Markdown compares it.
fn label(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A line without the marks of a quote or a list before it.
fn unmarked(line: &str) -> &str {
    line.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '>' | '-' | '*' | '+'))
}

/// The label of a line `[label]: address`.
fn definition(line: &str) -> Option<String> {
    let rest = unmarked(line).strip_prefix('[')?;
    let end = rest.find("]:")?;
    let name = &rest[..end];
    (!name.starts_with('^') && !name.contains(['[', ']'])).then(|| label(name))
}

/// The pictures of a text: their byte ranges, and the labels of the definitions they use.
struct Pictures {
    places: Vec<(usize, usize)>,
    used: HashSet<String>,
}

/// Where the paragraph around `start` ends: at the next line with nothing but white space.
fn paragraph_end(text: &str, start: usize) -> usize {
    let mut at = start;
    while let Some(line_end) = text[at..].find('\n').map(|i| at + i) {
        let rest = &text[line_end + 1..];
        let next = rest.split('\n').next().unwrap_or_default();
        if next.trim().is_empty() {
            return line_end;
        }
        at = line_end + 1;
    }
    text.len()
}

/// The `>` that ends the tag at `start`, one in a quoted attribute not counted.
fn quoted_tag_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut quote = None;
    for (at, &byte) in bytes.iter().enumerate().skip(start).take(TAG_BYTES) {
        match quote {
            Some(end) if byte == end => quote = None,
            Some(_) => {}
            None if byte == b'"' || byte == b'\'' => quote = Some(byte),
            None if byte == b'>' => return Some(at),
            None => {}
        }
    }
    None
}

fn pictures(
    text: &str,
    defined: &HashSet<String>,
    cancelled: &dyn Fn() -> bool,
) -> Option<Pictures> {
    let reads = [Read::Plain, Read::Marked];
    let square = reads.map(|read| pairs(text, b'[', b']', read));
    let round = reads.map(|read| pairs(text, b'(', b')', read));
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut used = HashSet::new();
    let mut at = 0;
    let mut steps = 0;
    // The next `>`, looked for once and not again from every unclosed tag: `None` before the
    // first look, `Some(None)` when there is none left.
    let mut tag_close: Option<Option<usize>> = None;
    // A tag does not reach over a blank line. Looked for once per paragraph with a tag.
    let mut paragraph = 0;
    while let Some(next) = text[at..].find(['!', '<']) {
        let start = at + next;
        at = start + 1;
        steps += 1;
        if steps % STEPS == 0 && cancelled() {
            return None;
        }
        if bytes[start] == b'<' {
            if !text
                .get(start..start + 4)
                .is_some_and(|tag| tag.eq_ignore_ascii_case("<img"))
            {
                continue;
            }
            let plain = match tag_close {
                Some(None) => None,
                Some(Some(close)) if close > start => Some(close),
                _ => {
                    let close = text[start..].find('>').map(|i| start + i);
                    tag_close = Some(close);
                    close
                }
            };
            let Some(close) = plain else {
                continue;
            };
            if paragraph <= start {
                paragraph = paragraph_end(text, start);
            }
            if close < paragraph {
                let end = quoted_tag_end(&bytes[..paragraph], start)
                    .map_or(close, |quoted| quoted.max(close));
                found.push((start, end + 1));
                at = end + 1;
            }
            continue;
        }
        if bytes.get(start + 1) != Some(&b'[') {
            continue;
        }
        // Where the picture ends if its description closes at `close`.
        let mut end_at = |close: usize| -> Option<usize> {
            let after = close + 1;
            // Only a label can name a definition; a longer description is not read for one, so
            // nested openings stay cheap.
            let alt = || {
                let inner = &text[start + 2..close];
                (!defined.is_empty()
                    && inner.len() <= LABEL_CHARS * 4
                    && inner.chars().count() <= LABEL_CHARS)
                    .then(|| label(inner))
            };
            match bytes.get(after) {
                Some(b'(') => round
                    .iter()
                    .map(|to| to[after])
                    .filter(|end| *end != usize::MAX)
                    .max()
                    .map(|end| end + 1),
                Some(b'[') if square[0][after] != usize::MAX => {
                    let end = square[0][after];
                    let name = label(&text[after + 1..end]);
                    used.extend(if name.is_empty() { alt() } else { Some(name) });
                    Some(end + 1)
                }
                _ => {
                    // The short form: a picture only where it is defined.
                    let name = alt().filter(|name| defined.contains(name))?;
                    used.insert(name);
                    Some(after)
                }
            }
        };
        let end = square
            .iter()
            .map(|to| to[start + 1])
            .filter(|close| *close != usize::MAX)
            .filter_map(&mut end_at)
            .max();
        if let Some(end) = end {
            found.push((start, end));
            at = end;
        }
    }
    Some(Pictures {
        places: found,
        used,
    })
}

/// The text of a note as it may be sent: no picture and nothing written about one, no address of
/// an attached file or of the app's folders (an attached file keeps its name), no invisible or
/// control character. Line numbers stay those of the note. `None` when `cancelled` said to stop.
pub fn sendable_until(text: &str, cancelled: &dyn Fn() -> bool) -> Option<String> {
    let text = text.replace('\r', "");
    let defined: HashSet<String> = text.split('\n').filter_map(definition).collect();
    let Pictures { places, used } = pictures(&text, &defined, cancelled)?;
    let mut kept = String::with_capacity(text.len());
    let mut from = 0;
    for (start, end) in places {
        kept.push_str(&text[from..start]);
        kept.extend(text[start..end].chars().filter(|c| *c == '\n'));
        from = end;
    }
    kept.push_str(&text[from..]);
    let mut lines = Vec::new();
    // The title of a picture's definition may stand on the line below it.
    let mut in_definition = false;
    for (number, line) in kept.split('\n').enumerate() {
        if number % STEPS == 0 && cancelled() {
            return None;
        }
        let title = in_definition && unmarked(line).starts_with(['"', '\'', '(']);
        in_definition = definition(line).is_some_and(|name| used.contains(&name));
        if title || in_definition {
            lines.push(String::new());
            continue;
        }
        lines.push(
            without_invisible(&without_images(line))
                .chars()
                .filter(|c| *c == '\t' || !c.is_control())
                .collect::<String>(),
        );
    }
    Some(lines.join("\n"))
}

pub fn sendable(text: &str) -> String {
    sendable_until(text, &|| false).unwrap_or_default()
}
