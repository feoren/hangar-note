//! What goes into and comes out of the recognizer: the language choice, the trait the app crate
//! implements with whisper.cpp, and the cleaning of a transcript (as Hangar's `dictation`).

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// Language of the speech. `Auto` lets whisper detect it per recording; the others are the
/// languages the app speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Language {
    #[default]
    Auto,
    De,
    El,
    En,
    Es,
    Fr,
    It,
    Ja,
    Pl,
    Pt,
    Ru,
    Tr,
    Zh,
}

impl Language {
    /// Whisper's code, `None` to detect.
    pub fn code(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::De => Some("de"),
            Self::El => Some("el"),
            Self::En => Some("en"),
            Self::Es => Some("es"),
            Self::Fr => Some("fr"),
            Self::It => Some("it"),
            Self::Ja => Some("ja"),
            Self::Pl => Some("pl"),
            Self::Pt => Some("pt"),
            Self::Ru => Some("ru"),
            Self::Tr => Some("tr"),
            Self::Zh => Some("zh"),
        }
    }
}

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum TranscribeError {
    #[error("The speech model could not be loaded")]
    Load,
    #[error("Speech recognition failed")]
    Failed,
}

/// Turns 16 kHz mono audio into text. A trait so the service is tested without a model, and the
/// core stays free of whisper.cpp.
pub trait Transcriber: Send + Sync {
    /// `model` is the checked model file's content. Once `abort` is set, nobody wants the answer
    /// any more and the recognizer stops as soon as it can.
    fn transcribe(
        &self,
        model: &[u8],
        audio: &[f32],
        language: Language,
        abort: &Arc<AtomicBool>,
    ) -> Result<String, TranscribeError>;
}

/// The transcript as it goes into a note: one line, no control or invisible formatting
/// characters, no whisper annotations such as `[BLANK_AUDIO]`, trimmed.
pub fn clean_transcript(raw: &str) -> String {
    let mut line = String::with_capacity(raw.len());
    for c in raw.chars() {
        if c.is_whitespace() {
            line.push(' ');
        } else if c.is_control() || is_invisible_format(c) {
            continue;
        } else {
            line.push(c);
        }
    }
    line.split(' ')
        .filter(|word| !word.is_empty() && !is_annotation(word))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Bidi controls and zero-width characters: they make text read differently than it runs.
fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}'
    )
}

/// Whisper's own tags for non-speech, all capitals in brackets.
fn is_annotation(word: &str) -> bool {
    let inner = word
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'));
    inner.is_some_and(|inner| {
        !inner.is_empty() && inner.chars().all(|c| c.is_ascii_uppercase() || c == '_')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_map_to_whisper_codes() {
        assert_eq!(Language::Auto.code(), None);
        assert_eq!(Language::De.code(), Some("de"));
        assert_eq!(Language::Zh.code(), Some("zh"));
        assert_eq!(serde_json::to_string(&Language::De).unwrap(), "\"de\"");
    }

    #[test]
    fn transcripts_become_one_clean_line() {
        assert_eq!(
            clean_transcript("  Bitte Milch kaufen.\n"),
            "Bitte Milch kaufen."
        );
        assert_eq!(clean_transcript("a\r\nb\tc"), "a b c");
        assert_eq!(clean_transcript("x\u{1b}[31my\u{7}"), "x[31my");
        assert_eq!(clean_transcript("ab\u{202E}cd\u{200B}e"), "abcde");
        assert_eq!(clean_transcript("[BLANK_AUDIO]"), "");
        assert_eq!(clean_transcript(" [MUSIC] hello "), "hello");
        // Brackets the speaker meant stay.
        assert_eq!(clean_transcript("use [x] here"), "use [x] here");
        assert_eq!(clean_transcript(""), "");
    }
}
