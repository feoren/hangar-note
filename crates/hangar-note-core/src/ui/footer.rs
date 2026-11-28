//! The words of the status line under a note: "Ln 3, Col 811", "(12 selected)", "851 chars", and
//! everything in full words for the tooltip and screen readers. Ported from `footerText` in
//! `src/cursorStats.ts`; the numbers come from [`super::cursor_stats`], their digits from
//! [`super::number_format`].

use super::cursor_stats::CursorStats;
use super::number_format::format_count;
use crate::i18n::{Key, Plural, Translator};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FooterText {
    /// "Ln 3, Col 811"; `None` where the cursor is not shown (the preview).
    pub position: Option<String>,
    /// "(12 selected)"; `None` without a selection.
    pub selected: Option<String>,
    /// "851 chars".
    pub chars: String,
    /// Everything in full words.
    pub full: String,
}

/// The status line's texts in the translator's language; `position: false` leaves out the cursor
/// and the selection.
pub fn footer_text(stats: CursorStats, t: Translator, position: bool) -> FooterText {
    let language = t.language();
    let line = format_count(stats.line, language);
    let column = format_count(stats.column, language);
    let chars = format_count(stats.length, language);
    let selected = format_count(stats.selected, language);
    let has_selection = position && stats.selected > 0;
    // The noun follows the length ("1 of 1 character", "1 of 5 characters"); "selected" alone
    // follows the selection ("1 seleccionado").
    let by_length = |base: Plural| t.plural(base, stats.length);
    let full = if !position {
        t.t_with(by_length(Plural::FooterCharsFull), &[("count", &chars)])
    } else if has_selection {
        t.t_with(
            by_length(Plural::FooterFullSelected),
            &[
                ("line", &line),
                ("column", &column),
                ("selected", &selected),
                ("chars", &chars),
            ],
        )
    } else {
        t.t_with(
            by_length(Plural::FooterFull),
            &[("line", &line), ("column", &column), ("chars", &chars)],
        )
    };
    FooterText {
        position: position
            .then(|| t.t_with(Key::FooterPosition, &[("line", &line), ("column", &column)])),
        selected: has_selection.then(|| {
            t.t_with(
                t.plural(Plural::FooterSelected, stats.selected),
                &[("count", &selected)],
            )
        }),
        chars: t.t_with(by_length(Plural::FooterChars), &[("count", &chars)]),
        full,
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `src/cursorStats.test.ts`, "footerText", one test per `it`, same inputs and
    //! expectations.
    use super::*;
    use crate::i18n::Language;

    fn stats(line: usize, column: usize, selected: usize, length: usize) -> CursorStats {
        CursorStats {
            line,
            column,
            selected,
            length,
        }
    }

    // "names line, column and length short on screen and in full for the tooltip".
    #[test]
    fn names_line_column_and_length_short_on_screen_and_in_full() {
        let de = Translator::new(Language::De);
        assert_eq!(
            footer_text(stats(3, 811, 0, 851), de, true),
            FooterText {
                position: Some("Ze 3, Sp 811".into()),
                selected: None,
                chars: "851 Zeichen".into(),
                full: "Zeile 3, Spalte 811, 851 Zeichen".into(),
            }
        );
    }

    // "adds the selection only while there is one".
    #[test]
    fn adds_the_selection_only_while_there_is_one() {
        let en = Translator::new(Language::En);
        let text = footer_text(stats(1, 13, 1200, 4500), en, true);
        assert_eq!(text.position.as_deref(), Some("Ln 1, Col 13"));
        assert_eq!(text.selected.as_deref(), Some("(1,200 selected)"));
        assert_eq!(text.chars, "4,500 chars");
        assert_eq!(
            text.full,
            "Line 1, column 13, 1,200 of 4,500 characters selected"
        );
    }

    // "says one character in the singular in every language".
    #[test]
    fn says_one_character_in_the_singular_in_every_language() {
        let one = |language: Language| -> [&str; 3] {
            match language {
                Language::De => [
                    "1 Zeichen",
                    "(1 ausgewählt)",
                    "Zeile 1, Spalte 2, 1 von 1 Zeichen ausgewählt",
                ],
                Language::En => [
                    "1 char",
                    "(1 selected)",
                    "Line 1, column 2, 1 of 1 character selected",
                ],
                Language::El => [
                    "1 χαρακτ.",
                    "(1 επιλεγμένος)",
                    "Γραμμή 1, στήλη 2, επιλεγμένος 1 από 1 χαρακτήρα",
                ],
                Language::Es => [
                    "1 caract.",
                    "(1 seleccionado)",
                    "Línea 1, columna 2, 1 de 1 carácter seleccionado",
                ],
                Language::Fr => [
                    "1 car.",
                    "(1 sélectionné)",
                    "Ligne 1, colonne 2, 1 sur 1 caractère sélectionné",
                ],
                Language::It => [
                    "1 car.",
                    "(1 selezionato)",
                    "Riga 1, colonna 2, 1 di 1 carattere selezionato",
                ],
                Language::Ja => [
                    "1 文字",
                    "（1 選択）",
                    "1 行目、2 列目、1 文字中 1 文字を選択",
                ],
                Language::Pl => [
                    "Znaki: 1",
                    "(zazn. 1)",
                    "Wiersz 1, kolumna 2, zaznaczone znaki: 1 z 1",
                ],
                Language::Pt => [
                    "1 caract.",
                    "(1 selecionado)",
                    "Linha 1, coluna 2, 1 de 1 caractere selecionado",
                ],
                Language::Ru => [
                    "Символов: 1",
                    "(выделено: 1)",
                    "Строка 1, столбец 2, выделено символов: 1 из 1",
                ],
                Language::Tr => [
                    "1 karakter",
                    "(1 seçili)",
                    "Satır 1, sütun 2, 1 karakterden 1 tanesi seçili",
                ],
                Language::Zh => [
                    "1 个字符",
                    "（已选 1）",
                    "第 1 行，第 2 列，已选择 1 个字符中的 1 个",
                ],
            }
        };
        for &language in Language::ALL.iter() {
            let text = footer_text(stats(1, 2, 1, 1), Translator::new(language), true);
            let got = [
                text.chars.as_str(),
                text.selected.as_deref().unwrap_or(""),
                text.full.as_str(),
            ];
            assert_eq!(got, one(language), "{language}");
        }
        let en = Translator::new(Language::En);
        assert_eq!(
            footer_text(stats(1, 2, 0, 1), en, true).full,
            "Line 1, column 2, 1 character"
        );
        assert_eq!(
            footer_text(stats(1, 1, 0, 1), en, false).full,
            "1 character"
        );
        // A selection of one in a longer text: the noun follows the length, "selected" the
        // selection.
        let es = Translator::new(Language::Es);
        let longer = footer_text(stats(1, 2, 1, 5), es, true);
        assert_eq!(longer.selected.as_deref(), Some("(1 seleccionado)"));
        assert_eq!(longer.chars, "5 caract.");
        assert_eq!(
            longer.full,
            "Línea 1, columna 2, 1 de 5 caracteres seleccionados"
        );
    }

    // "leaves out the cursor where none is shown".
    #[test]
    fn leaves_out_the_cursor_where_none_is_shown() {
        let de = Translator::new(Language::De);
        assert_eq!(
            footer_text(stats(2, 4, 3, 10), de, false),
            FooterText {
                position: None,
                selected: None,
                chars: "10 Zeichen".into(),
                full: "10 Zeichen".into(),
            }
        );
    }
}
