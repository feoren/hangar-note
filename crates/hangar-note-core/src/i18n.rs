//! The UI texts in Hangar's twelve languages for a native interface (ADR 0007). The dictionaries
//! are `i18n/<language>.json` at the repository root, the same files the TypeScript app imports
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

    /// The language's own name, the same in every UI, so you can find your own.
    pub const fn native_name(self) -> &'static str {
        match self {
            Language::De => "Deutsch",
            Language::En => "English",
            Language::El => "Ελληνικά",
            Language::Es => "Español",
            Language::Fr => "Français",
            Language::It => "Italiano",
            Language::Ja => "日本語",
            Language::Pl => "Polski",
            Language::Pt => "Português",
            Language::Ru => "Русский",
            Language::Tr => "Türkçe",
            Language::Zh => "简体中文",
        }
    }

    const fn index(self) -> usize {
        self as usize
    }
}

/// The language of a BCP 47 tag such as `de-AT` or `zh-Hant-TW`: only the primary subtag counts.
/// Chinese in any variant maps to Simplified Chinese; unknown languages map to English.
pub fn detect_language(tag: Option<&str>) -> Language {
    tag.and_then(|tag| {
        let primary = tag.trim().split(['-', '_']).next().unwrap_or_default();
        Language::from_code(&primary.to_ascii_lowercase())
    })
    .unwrap_or(Language::En)
}

/// The language a window shows: the setting (`language` of `settings.json`) when it names one of
/// the twelve, otherwise the system's language `system_tag` (`null` follows the system).
pub fn resolve_language(setting: Option<&str>, system_tag: Option<&str>) -> Language {
    setting
        .and_then(Language::from_code)
        .unwrap_or_else(|| detect_language(system_tag))
}

/// Whether `count` takes the "one" form in `language` (CLDR cardinal rules for whole numbers, as
/// `Intl.PluralRules` gives them): 1 in most languages, 0 and 1 in French and Brazilian
/// Portuguese, every number ending in 1 but not 11 in Russian, never in Japanese and Chinese.
/// Polish and Russian have more forms; their pairs are worded so that "other" reads right for
/// every other count.
fn takes_one(language: Language, count: usize) -> bool {
    match language {
        Language::De
        | Language::En
        | Language::El
        | Language::Es
        | Language::It
        | Language::Pl
        | Language::Tr => count == 1,
        Language::Fr | Language::Pt => count <= 1,
        Language::Ru => count % 10 == 1 && count % 100 != 11,
        Language::Ja | Language::Zh => false,
    }
}

/// The texts of one language for the windows: `t`, `t_with` and `plural` as `t` and `pluralKey`
/// of the TypeScript app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Translator {
    language: Language,
}

impl Translator {
    pub const fn new(language: Language) -> Self {
        Self { language }
    }

    pub const fn language(self) -> Language {
        self.language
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

    /// The key of `base` in the form `count` takes in this language.
    pub fn plural(self, base: Plural, count: usize) -> Key {
        if takes_one(self.language, count) {
            base.one()
        } else {
            base.other()
        }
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
pub fn text(language: Language, key: Key) -> &'static str {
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
pub fn fill(text: &str, params: &[(&str, &dyn Display)]) -> String {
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

/// The placeholder names of a text, sorted (for the completeness check).
pub fn placeholders(text: &str) -> Vec<&str> {
    let mut names: Vec<&str> = placeholder_spans(text)
        .into_iter()
        .map(|(_, _, name)| name)
        .collect();
    names.sort_unstable();
    names
}

impl Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn dictionary(language: Language) -> HashMap<String, String> {
        parse(SOURCES[language.index()])
            .unwrap_or_else(|error| panic!("{language}.json does not parse: {error}"))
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
        let pairs: BTreeSet<&str> = Plural::ALL.iter().map(|p| p.one().as_str()).collect();
        for key in &keys {
            if let Some(base) = key.strip_suffix(".one") {
                assert!(keys.contains(&format!("{base}.other")), "{key}");
                assert!(pairs.contains(key.as_str()), "{key}");
            }
            if let Some(base) = key.strip_suffix(".other") {
                assert!(keys.contains(&format!("{base}.one")), "{key}");
            }
        }
        assert!(!Plural::ALL.is_empty());
        for plural in Plural::ALL {
            let one = plural.one().as_str();
            let other = plural.other().as_str();
            assert_eq!(one.strip_suffix(".one"), other.strip_suffix(".other"));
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

    #[test]
    fn the_language_follows_the_setting_then_the_system() {
        assert_eq!(detect_language(Some("de-AT")), Language::De);
        assert_eq!(detect_language(Some("pt-BR")), Language::Pt);
        assert_eq!(detect_language(Some("zh-Hant-TW")), Language::Zh);
        assert_eq!(detect_language(Some(" PL_pl ")), Language::Pl);
        assert_eq!(detect_language(Some("nl")), Language::En);
        assert_eq!(detect_language(Some("")), Language::En);
        assert_eq!(detect_language(None), Language::En);
        assert_eq!(resolve_language(Some("ja"), Some("de-DE")), Language::Ja);
        assert_eq!(resolve_language(Some("xx"), Some("de-DE")), Language::De);
        assert_eq!(resolve_language(None, Some("fr-CA")), Language::Fr);
        assert_eq!(resolve_language(None, None), Language::En);
    }

    #[test]
    fn a_count_picks_the_form_it_takes_in_each_language() {
        let chars = Plural::FooterChars;
        let pick = |language, count| Translator::new(language).plural(chars, count);
        assert_eq!(pick(Language::En, 1), Key::FooterCharsOne);
        assert_eq!(pick(Language::En, 0), Key::FooterCharsOther);
        assert_eq!(pick(Language::En, 2), Key::FooterCharsOther);
        // French and Brazilian Portuguese use the singular for zero as well.
        assert_eq!(pick(Language::Fr, 0), Key::FooterCharsOne);
        assert_eq!(pick(Language::Pt, 0), Key::FooterCharsOne);
        assert_eq!(pick(Language::Fr, 2), Key::FooterCharsOther);
        // Russian "one" also covers 21, not 11; the pair is worded so that both forms read right.
        assert_eq!(pick(Language::Ru, 21), Key::FooterCharsOne);
        assert_eq!(pick(Language::Ru, 11), Key::FooterCharsOther);
        assert_eq!(pick(Language::Pl, 21), Key::FooterCharsOther);
        assert_eq!(pick(Language::Ja, 1), Key::FooterCharsOther);
        assert_eq!(pick(Language::Zh, 1), Key::FooterCharsOther);
    }
}
