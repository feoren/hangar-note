//! Whole numbers in the digits and grouping of a UI language, as `Intl.NumberFormat(language)`
//! writes them in the Tauri app (`formatCount` in `src/cursorStats.ts`): "1.234" in German,
//! "1,234" in English, "1 234" with a narrow no-break space in French.
//!
//! A table instead of `GetNumberFormatEx`: Windows takes the person's own regional overrides and
//! its own locale data, which differ from CLDR (Spanish, Italian and Polish group four digits
//! there, CLDR does not), while both apps should show the same numbers. The table holds CLDR 48
//! as measured with Node 26.13.1 (ICU 78.3); the tests repeat that measurement.

use crate::i18n::Language;

/// U+00A0 NO-BREAK SPACE.
const NBSP: char = '\u{a0}';
/// U+202F NARROW NO-BREAK SPACE.
const NNBSP: char = '\u{202f}';

/// How a language groups the digits of a whole number: the separator between groups of three,
/// and the fewest digits before the first separator (CLDR's `minimumGroupingDigits`): with 2,
/// "1234" stays ungrouped and "12.345" is grouped.
fn grouping(language: Language) -> (char, usize) {
    match language {
        Language::En | Language::Ja | Language::Zh => (',', 1),
        Language::De | Language::El | Language::Pt | Language::Tr => ('.', 1),
        Language::Es | Language::It => ('.', 2),
        Language::Fr => (NNBSP, 1),
        Language::Ru => (NBSP, 1),
        Language::Pl => (NBSP, 2),
    }
}

/// `value` in the language's digits and grouping.
pub fn format_count(value: usize, language: Language) -> String {
    let digits = value.to_string();
    let (separator, min_grouping) = grouping(language);
    // The first group stands alone only when the number has more than three digits plus the
    // minimum before it.
    if digits.len() < 3 + min_grouping {
        return digits;
    }
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 * 3);
    let lead = digits.len() % 3;
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (index + 3 - lead).is_multiple_of(3) {
            out.push(separator);
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALUES: [usize; 8] = [0, 7, 999, 1234, 12_345, 123_456, 1_234_567, 4_294_967_295];

    /// Node 26.13.1, ICU 78.3, CLDR 48: `new Intl.NumberFormat(language).format(value)` for
    /// `VALUES` (docs/wiki raw `2026-11-28-native-sticky-finish-measurement.md`).
    fn measured(language: Language) -> [&'static str; 8] {
        match language {
            Language::De | Language::El | Language::Pt | Language::Tr => [
                "0",
                "7",
                "999",
                "1.234",
                "12.345",
                "123.456",
                "1.234.567",
                "4.294.967.295",
            ],
            Language::En | Language::Ja | Language::Zh => [
                "0",
                "7",
                "999",
                "1,234",
                "12,345",
                "123,456",
                "1,234,567",
                "4,294,967,295",
            ],
            Language::Es | Language::It => [
                "0",
                "7",
                "999",
                "1234",
                "12.345",
                "123.456",
                "1.234.567",
                "4.294.967.295",
            ],
            Language::Fr => [
                "0",
                "7",
                "999",
                "1\u{202f}234",
                "12\u{202f}345",
                "123\u{202f}456",
                "1\u{202f}234\u{202f}567",
                "4\u{202f}294\u{202f}967\u{202f}295",
            ],
            Language::Pl => [
                "0",
                "7",
                "999",
                "1234",
                "12\u{a0}345",
                "123\u{a0}456",
                "1\u{a0}234\u{a0}567",
                "4\u{a0}294\u{a0}967\u{a0}295",
            ],
            Language::Ru => [
                "0",
                "7",
                "999",
                "1\u{a0}234",
                "12\u{a0}345",
                "123\u{a0}456",
                "1\u{a0}234\u{a0}567",
                "4\u{a0}294\u{a0}967\u{a0}295",
            ],
        }
    }

    #[test]
    fn every_language_groups_as_intl_does() {
        for &language in Language::ALL.iter() {
            let got: Vec<String> = VALUES.iter().map(|&v| format_count(v, language)).collect();
            assert_eq!(got, measured(language), "{language}");
        }
    }

    // cursorStats.test.ts, "footerText": "formats numbers in the UI language".
    #[test]
    fn formats_numbers_in_the_ui_language() {
        assert_eq!(format_count(1234, Language::De), "1.234");
        assert_eq!(format_count(1234, Language::En), "1,234");
    }
}
