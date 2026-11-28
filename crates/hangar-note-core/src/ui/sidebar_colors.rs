//! The sidebar's color section as a category list: one row per color the shown notes use, with
//! how many notes carry it; the colors nobody uses come in only on request ("Show all colors").
//! Ported from `src/sidebarColors.ts`. Whether the section is open and shows all colors is kept by
//! the window while the app runs ([`ColorSection`]).

use std::collections::{BTreeMap, BTreeSet};

use super::colors::NOTE_COLORS;
use crate::meta::NoteColor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorRow {
    pub color: NoteColor,
    /// Notes of the shown list with this color; 0 for a color no shown note uses.
    pub count: usize,
}

/// The rows in the colors' own order (stable, so a row never jumps): every color the shown notes
/// use and every chosen filter color (so a chosen filter can always be switched off), or all eight
/// when `all`.
pub fn color_rows(
    counts: &BTreeMap<NoteColor, usize>,
    chosen: &BTreeSet<NoteColor>,
    all: bool,
) -> Vec<ColorRow> {
    NOTE_COLORS
        .into_iter()
        .map(|color| ColorRow {
            color,
            count: counts.get(&color).copied().unwrap_or(0),
        })
        .filter(|row| all || row.count > 0 || chosen.contains(&row.color))
        .collect()
}

/// Colors the short list leaves out, so "Show all colors" has something to show.
pub fn has_hidden_colors(
    counts: &BTreeMap<NoteColor, usize>,
    chosen: &BTreeSet<NoteColor>,
) -> bool {
    color_rows(counts, chosen, false).len() < NOTE_COLORS.len()
}

/// The section as last left in this run of the app; a new start opens it with the used colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorSection {
    /// The rows are shown (the heading's chevron folds them away).
    pub open: bool,
    /// All eight colors, the unused ones dimmed.
    pub all: bool,
}

impl Default for ColorSection {
    fn default() -> Self {
        Self {
            open: true,
            all: false,
        }
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `src/sidebarColors.test.ts`, one test per `it`, same inputs and expectations.
    use super::*;

    fn counts() -> BTreeMap<NoteColor, usize> {
        BTreeMap::from([(NoteColor::Sky, 3), (NoteColor::Lemon, 1)])
    }

    fn row(color: NoteColor, count: usize) -> ColorRow {
        ColorRow { color, count }
    }

    // sidebarColors.test.ts, "colorRows": "lists the used colors in the colors' own order, with
    // their counts".
    #[test]
    fn lists_the_used_colors_in_the_colors_own_order_with_their_counts() {
        assert_eq!(
            color_rows(&counts(), &BTreeSet::new(), false),
            [row(NoteColor::Lemon, 1), row(NoteColor::Sky, 3)]
        );
    }

    // "keeps a chosen color that no shown note uses, so its filter can be switched off".
    #[test]
    fn keeps_a_chosen_color_that_no_shown_note_uses() {
        let chosen = BTreeSet::from([NoteColor::Rose]);
        let colors: Vec<NoteColor> = color_rows(&counts(), &chosen, false)
            .into_iter()
            .map(|row| row.color)
            .collect();
        assert_eq!(colors, [NoteColor::Lemon, NoteColor::Sky, NoteColor::Rose]);
    }

    // "lists all eight on request, the unused with 0".
    #[test]
    fn lists_all_eight_on_request_the_unused_with_0() {
        let rows = color_rows(&counts(), &BTreeSet::new(), true);
        assert_eq!(rows.len(), 8);
        let slate = rows.iter().find(|row| row.color == NoteColor::Slate);
        assert_eq!(slate.map(|row| row.count), Some(0));
    }

    // "says whether Show all has something to add".
    #[test]
    fn says_whether_show_all_has_something_to_add() {
        assert!(has_hidden_colors(&counts(), &BTreeSet::new()));
        let all: BTreeMap<NoteColor, usize> = NOTE_COLORS.into_iter().map(|c| (c, 1)).collect();
        assert!(!has_hidden_colors(&all, &BTreeSet::new()));
    }

    // "the color section's memory": "starts open with the used colors". Keeping it until a new
    // start is the window's state natively, not a module global.
    #[test]
    fn the_section_starts_open_with_the_used_colors() {
        assert_eq!(
            ColorSection::default(),
            ColorSection {
                open: true,
                all: false
            }
        );
    }
}
