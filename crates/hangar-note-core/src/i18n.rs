//! The UI texts in Hangar's twelve languages for the Rust side, today the heading of a captured
//! text (`capture.rs`), so it never drifts from the frontend's wording. The dictionaries are
//! `i18n/<language>.json` at the repository root, the same files the TypeScript app imports
//! (`src/i18n.ts`); they are embedded at compile time and parsed once per language on first use.
//!
//! Keys are the generated enum [`Key`] (from `i18n/en.json`, see `build.rs`), not strings: a key
//! the code names but English lacks does not compile, and a text is found by index instead of a
//! hash lookup. That every other language has exactly the English keys, no empty text and the
//! same placeholders is checked by the tests below; should a text still be missing at run time,
//! the English one stands in.

use std::collections::HashMap;
use std::fmt::{self, Display, Write as _};
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/i18n_keys.rs"));

/// A UI language, in the order of the picker: German and English first, then by language code
/// (as in Hangar and `LANGUAGES` of `src/i18n.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    De,
    En,
    El,
    Es,
    Fr,
    It,
    Ja,
    Pl,
    /// Brazilian Portuguese (pt-BR), as in Hangar.
    Pt,
    Ru,
    Tr,
    /// Simplified Chinese; every Chinese variant maps to it.
    Zh,
}

impl Language {
    pub const ALL: [Language; 12] = [
        Language::De,
        Language::En,
        Language::El,
        Language::Es,
        Language::Fr,
        Language::It,
        Language::Ja,
        Language::Pl,
        Language::Pt,
        Language::Ru,
        Language::Tr,
        Language::Zh,
    ];

    /// The code `settings.json` and the dictionaries' file names use.
    pub const fn code(self) -> &'static str {
        match self {
            Language::De => "de",
            Language::En => "en",
            Language::El => "el",
            Language::Es => "es",
            Language::Fr => "fr",
            Language::It => "it",
            Language::Ja => "ja",
            Language::Pl => "pl",
            Language::Pt => "pt",
            Language::Ru => "ru",
            Language::Tr => "tr",
            Language::Zh => "zh",
        }
    }

    /// The language of an exact code such as `de`; `None` for anything else.
    pub fn from_code(code: &str) -> Option<Language> {
        Language::ALL
            .into_iter()
            .find(|language| language.code() == code)
    }

    /// The language of a Windows language identifier (`LANGID`, as `GetUserDefaultUILanguage`
    /// answers it), by its primary language, the low ten bits: every German, Portuguese or Chinese
    /// variant maps to the one this app has. `None` for a language the app does not speak.
    pub const fn from_windows_langid(langid: u16) -> Option<Language> {
        Some(match langid & 0x03ff {
            0x07 => Language::De,
            0x09 => Language::En,
            0x08 => Language::El,
            0x0a => Language::Es,
            0x0c => Language::Fr,
            0x10 => Language::It,
            0x11 => Language::Ja,
            0x15 => Language::Pl,
            0x16 => Language::Pt,
            0x19 => Language::Ru,
            0x1f => Language::Tr,
            0x04 => Language::Zh,
            _ => return None,
        })
    }

    /// The language of a POSIX locale setting, as Linux and macOS desktops give it: the first
    /// non-empty of `LC_ALL`, `LC_MESSAGES` and `LANG` decides, by its language part
    /// (`de_DE.UTF-8`, `pt_BR`, `zh_CN@pinyin`). `None` for `C`, `POSIX` and a language the app
    /// does not speak; a later variable never overrules the one that decided.
    pub fn from_posix_locale(
        lc_all: Option<&str>,
        lc_messages: Option<&str>,
        lang: Option<&str>,
    ) -> Option<Language> {
        let setting = [lc_all, lc_messages, lang]
            .into_iter()
            .flatten()
            .map(str::trim)
            .find(|value| !value.is_empty())?;
        let language = setting
            .split(['_', '.', '@', '-'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        Language::from_code(&language)
    }

    const fn index(self) -> usize {
        self as usize
    }
}

/// Whether `title` is a provisional title ("Note 3", "Notiz 1", in any of the twelve languages):
/// the word `notes.untitled`, one space and a number, as `notes::untitled_title` makes it.
/// Compared without case, as `untitled_title` compares.
pub fn is_untitled_title(title: &str) -> bool {
    let Some((base, number)) = title.trim().rsplit_once(' ') else {
        return false;
    };
    if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let base = base.trim().to_lowercase();
    Language::ALL.into_iter().any(|language| {
        Translator::new(language)
            .t(Key::NotesUntitled)
            .to_lowercase()
            == base
    })
}

/// The texts of one language: `t` and `t_with` as `t` of the TypeScript app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Translator {
    language: Language,
}

impl Translator {
    pub const fn new(language: Language) -> Self {
        Self { language }
    }

    /// The text of `key`, placeholders left as they are.
    pub fn t(self, key: Key) -> &'static str {
        text(self.language, key)
    }

    /// The text of `key` with its `{name}` placeholders filled from `params`; a placeholder
    /// without a value stays as it is.
    pub fn t_with(self, key: Key, params: &[(&str, &dyn Display)]) -> String {
        fill(self.t(key), params)
    }
}

/// One language's texts, indexed by [`Key`]; `None` where the dictionary lacks the key or has an
/// empty text.
type Table = Box<[Option<Box<str>>]>;

/// The dictionaries in the order of [`Language::ALL`].
const SOURCES: [&str; 12] = [
    include_str!("../../../i18n/de.json"),
    include_str!("../../../i18n/en.json"),
    include_str!("../../../i18n/el.json"),
    include_str!("../../../i18n/es.json"),
    include_str!("../../../i18n/fr.json"),
    include_str!("../../../i18n/it.json"),
    include_str!("../../../i18n/ja.json"),
    include_str!("../../../i18n/pl.json"),
    include_str!("../../../i18n/pt.json"),
    include_str!("../../../i18n/ru.json"),
    include_str!("../../../i18n/tr.json"),
    include_str!("../../../i18n/zh.json"),
];

static TABLES: [OnceLock<Table>; 12] = [const { OnceLock::new() }; 12];

/// A dictionary file as key and text.
fn parse(source: &str) -> Result<HashMap<String, String>, serde_json::Error> {
    serde_json::from_str(source)
}

/// A dictionary as a table. A file that does not parse gives an empty table, so English stands
/// in for all of it; the tests make sure every embedded file parses.
fn table_of(source: &str) -> Table {
    let texts = parse(source).unwrap_or_default();
    Key::ALL
        .iter()
        .map(|key| {
            texts
                .get(key.as_str())
                .filter(|text| !text.trim().is_empty())
                .map(|text| text.as_str().into())
        })
        .collect()
}

fn table(language: Language) -> &'static Table {
    TABLES[language.index()].get_or_init(|| table_of(SOURCES[language.index()]))
}

/// The text in `own`, else in `english`, else the key itself.
fn pick<'a>(own: &'a Table, english: &'a Table, key: Key) -> &'a str {
    let index = key as usize;
    own.get(index)
        .and_then(Option::as_deref)
        .or_else(|| english.get(index).and_then(Option::as_deref))
        .unwrap_or(key.as_str())
}

/// The text of `key` in `language`, placeholders left as they are.
fn text(language: Language, key: Key) -> &'static str {
    pick(table(language), table(Language::En), key)
}

/// `{name}` placeholders of `text` as byte ranges with their name: a `{`, one or more of
/// `[A-Za-z0-9_]` and a `}`, the `\{(\w+)\}` of the TypeScript app.
fn placeholder_spans(text: &str) -> Vec<(usize, usize, &str)> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut start = 0;
    while let Some(offset) = text[start..].find('{') {
        let open = start + offset;
        let name_end = bytes[open + 1..]
            .iter()
            .position(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
            .map_or(bytes.len(), |len| open + 1 + len);
        if name_end > open + 1 && bytes.get(name_end) == Some(&b'}') {
            spans.push((open, name_end + 1, &text[open + 1..name_end]));
            start = name_end + 1;
        } else {
            start = open + 1;
        }
    }
    spans
}

/// `text` with its placeholders filled from `params`; one without a value stays as it is.
fn fill(text: &str, params: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for (start, end, name) in placeholder_spans(text) {
        if let Some((_, value)) = params.iter().find(|(param, _)| *param == name) {
            out.push_str(&text[copied..start]);
            // Writing into a String cannot fail.
            let _ = write!(out, "{value}");
            copied = end;
        }
    }
    out.push_str(&text[copied..]);
    out
}

impl Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn provisional_titles_are_recognized_in_every_language() {
        for language in Language::ALL {
            let base = Translator::new(language).t(Key::NotesUntitled);
            assert!(is_untitled_title(&format!("{base} 1")), "{base}");
            assert!(is_untitled_title(&format!("{base} 27")), "{base}");
            assert!(!is_untitled_title(base), "{base}");
            assert!(!is_untitled_title(&format!("{base} 1a")), "{base}");
            assert!(!is_untitled_title(&format!("{base}s 1")), "{base}");
        }
        assert!(is_untitled_title("NOTIZ 3"));
        assert!(!is_untitled_title("Einkaufen 2"));
        assert!(!is_untitled_title(""));
    }

    /// R2: the Windows UI language picks the title of a new note when the settings follow the
    /// system. LANGIDs from Microsoft's language identifier constants.
    #[test]
    fn windows_language_ids_map_by_their_primary_language() {
        for (langid, language) in [
            (0x0407, Language::De), // de-DE
            (0x0807, Language::De), // de-CH
            (0x0c07, Language::De), // de-AT
            (0x0409, Language::En), // en-US
            (0x0809, Language::En), // en-GB
            (0x0408, Language::El),
            (0x0c0a, Language::Es), // es-ES modern sort
            (0x080a, Language::Es), // es-MX
            (0x040c, Language::Fr),
            (0x0410, Language::It),
            (0x0411, Language::Ja),
            (0x0415, Language::Pl),
            (0x0416, Language::Pt), // pt-BR
            (0x0816, Language::Pt), // pt-PT
            (0x0419, Language::Ru),
            (0x041f, Language::Tr),
            (0x0804, Language::Zh), // zh-CN
            (0x0404, Language::Zh), // zh-TW
        ] {
            assert_eq!(
                Language::from_windows_langid(langid),
                Some(language),
                "{langid:#06x}"
            );
        }
        for unknown in [
            0x0000, 0x0413, /* nl-NL */
            0x041d, /* sv-SE */
            0x0412, /* ko-KR */
        ] {
            assert_eq!(
                Language::from_windows_langid(unknown),
                None,
                "{unknown:#06x}"
            );
        }
    }

    #[test]
    fn the_posix_locale_picks_the_language_by_its_precedence() {
        let pick = Language::from_posix_locale;
        assert_eq!(pick(None, None, Some("de_DE.UTF-8")), Some(Language::De));
        assert_eq!(pick(None, None, Some("pt_BR")), Some(Language::Pt));
        assert_eq!(pick(None, None, Some("zh_CN@pinyin")), Some(Language::Zh));
        assert_eq!(pick(None, None, Some("EL_gr.utf8")), Some(Language::El));
        // LC_ALL beats LC_MESSAGES beats LANG; empty values are skipped.
        assert_eq!(
            pick(Some("fr_FR.UTF-8"), Some("de_DE"), Some("it_IT")),
            Some(Language::Fr)
        );
        assert_eq!(
            pick(Some(""), Some("es_ES"), Some("it_IT")),
            Some(Language::Es)
        );
        assert_eq!(pick(None, Some("ja_JP"), Some("it_IT")), Some(Language::Ja));
        // The variable that decides is final, even when it names nothing the app speaks.
        assert_eq!(pick(Some("C"), None, Some("de_DE")), None);
        assert_eq!(pick(None, Some("POSIX"), Some("de_DE")), None);
        assert_eq!(pick(None, None, Some("C.UTF-8")), None);
        assert_eq!(pick(None, None, Some("nl_NL.UTF-8")), None);
        assert_eq!(pick(None, None, None), None);
        assert_eq!(pick(Some("  "), Some(""), None), None);
    }

    use std::collections::BTreeSet;

    use super::*;

    fn dictionary(language: Language) -> HashMap<String, String> {
        parse(SOURCES[language.index()])
            .unwrap_or_else(|error| panic!("{language}.json does not parse: {error}"))
    }

    /// The placeholder names of a text, sorted (for the completeness check).
    fn placeholders(text: &str) -> Vec<&str> {
        let mut names: Vec<&str> = placeholder_spans(text)
            .into_iter()
            .map(|(_, _, name)| name)
            .collect();
        names.sort_unstable();
        names
    }

    fn english_keys() -> BTreeSet<String> {
        dictionary(Language::En).into_keys().collect()
    }

    #[test]
    fn the_languages_are_the_twelve_of_the_settings_in_the_same_order() {
        let codes: Vec<&str> = Language::ALL.iter().map(|l| l.code()).collect();
        assert_eq!(codes, crate::settings::LANGUAGES);
        for language in Language::ALL {
            assert_eq!(Language::from_code(language.code()), Some(language));
        }
    }

    #[test]
    fn the_keys_are_the_english_ones() {
        let generated: BTreeSet<String> = Key::ALL.iter().map(|k| k.as_str().to_owned()).collect();
        assert_eq!(generated, english_keys());
        for (index, key) in Key::ALL.iter().enumerate() {
            assert_eq!(*key as usize, index, "{key:?}");
        }
    }

    #[test]
    fn every_language_has_exactly_the_english_keys() {
        let english = english_keys();
        for language in Language::ALL {
            let keys: BTreeSet<String> = dictionary(language).into_keys().collect();
            let missing: Vec<_> = english.difference(&keys).collect();
            let extra: Vec<_> = keys.difference(&english).collect();
            assert!(
                missing.is_empty() && extra.is_empty(),
                "{language}: missing {missing:?}, extra {extra:?}"
            );
        }
    }

    #[test]
    fn no_text_is_empty_and_every_one_has_the_english_placeholders() {
        let english = dictionary(Language::En);
        for language in Language::ALL {
            let texts = dictionary(language);
            for (key, source) in &english {
                let text = texts.get(key).map(String::as_str).unwrap_or_default();
                assert!(!text.trim().is_empty(), "{language} {key} is empty");
                assert_eq!(placeholders(text), placeholders(source), "{language} {key}");
            }
        }
    }

    #[test]
    fn no_text_uses_an_en_or_em_dash() {
        for language in Language::ALL {
            for (key, text) in dictionary(language) {
                assert!(!text.contains(['\u{2013}', '\u{2014}']), "{language} {key}");
            }
        }
    }

    #[test]
    fn every_counted_text_is_a_complete_pair() {
        let keys = english_keys();
        for key in &keys {
            if let Some(base) = key.strip_suffix(".one") {
                assert!(keys.contains(&format!("{base}.other")), "{key}");
            }
            if let Some(base) = key.strip_suffix(".other") {
                assert!(keys.contains(&format!("{base}.one")), "{key}");
            }
        }
    }

    #[test]
    fn texts_come_from_the_shared_dictionaries() {
        let de = Translator::new(Language::De);
        assert_eq!(
            de.t_with(Key::NotesNoHits, &[("query", &"Milch")]),
            "Keine Notiz enthält „Milch“."
        );
        assert_eq!(
            Translator::new(Language::En).t(Key::NotesDeletedAgo),
            "Deleted {time}"
        );
        for language in Language::ALL {
            assert_eq!(text(language, Key::AppName), "Hangar Note");
        }
    }

    #[test]
    fn placeholders_are_filled_and_unknown_ones_stay() {
        assert_eq!(
            fill(
                "{label} ({keys})",
                &[("label", &"New note"), ("keys", &"Ctrl+N")]
            ),
            "New note (Ctrl+N)"
        );
        assert_eq!(fill("{count} of {total}", &[("count", &3)]), "3 of {total}");
        assert_eq!(fill("{{name}} {}", &[("name", &"x")]), "{x} {}");
        assert_eq!(fill("ä{name}ö {name", &[("name", &1.5)]), "ä1.5ö {name");
        assert_eq!(placeholders("{b} {a} {not-one}"), ["a", "b"]);
    }

    #[test]
    fn a_missing_text_falls_back_to_english_then_to_the_key() {
        let own = table_of(r#"{ "app.name": "Eigen", "note.new": "  " }"#);
        let english = table_of(SOURCES[Language::En.index()]);
        let empty = table_of("not json");
        assert_eq!(pick(&own, &english, Key::AppName), "Eigen");
        assert_eq!(pick(&own, &english, Key::NoteNew), "New note");
        assert_eq!(pick(&empty, &empty, Key::NoteNew), "note.new");
    }
}
