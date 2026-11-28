//! The two looks of ADR 0004, "hangar" (the default) and "paper", the layout a window shows for
//! its width, and the paper rule: paper opens a note only when asked to. Ported from
//! `src/looks.ts` and `src/paperSheet.ts`; the look itself is [`crate::settings::Look`].

use super::column_width::{LIST_NATURAL_MIN, NOTE_MIN_WIDTH, SIDEBAR_WIDTH_DEFAULT};
use crate::i18n::Key;
use crate::settings::Look;

pub const LOOKS: [Look; 2] = [Look::Hangar, Look::Paper];

/// The look of a window without a stored choice.
pub const DEFAULT_LOOK: Look = Look::Hangar;

/// What a window draws: paper's cards, hangar's two columns, or hangar's narrow layout (the list
/// or the note, one at a time, with "Back").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Paper,
    Hangar,
    HangarNarrow,
}

/// Below this width the sidebar folds away behind a button in every look; above it, it is
/// always there.
pub const NAV_MIN_WIDTH: i32 = 760;
/// The room beside the sidebar from which the list and the note of "hangar" fit side by side
/// (the 600 px from which they share the room, and a little air); with less, the window shows
/// hangar's narrow layout instead. The list's natural minimum and the note's minimum.
pub const HANGAR_MIN_ROOM: i32 = LIST_NATURAL_MIN + NOTE_MIN_WIDTH;
/// The window width "hangar" needs beside a sidebar of the default width.
pub const HANGAR_MIN_WIDTH: i32 = SIDEBAR_WIDTH_DEFAULT + HANGAR_MIN_ROOM;
/// Up to this room beside the sidebar the notes show the list or the note, one at a time.
pub const NARROW_ROOM: i32 = 600;
/// Below this width "paper" lays its cards out in one column.
pub const PAPER_ONE_COLUMN_WIDTH: i32 = 560;

/// The stored name of a look.
pub fn look_id(look: Look) -> &'static str {
    match look {
        Look::Hangar => "hangar",
        Look::Paper => "paper",
    }
}

pub fn is_look(value: &str) -> bool {
    LOOKS.into_iter().any(|look| look_id(look) == value)
}

/// A stored value this version does not know is the default look, as the settings read it. That
/// includes "calm", a look of earlier builds that was dropped (ADR 0004, amendment 2026-11-27).
/// `None` stands for a value that is no string at all.
pub fn look_of(value: Option<&str>) -> Look {
    value
        .and_then(|value| LOOKS.into_iter().find(|&look| look_id(look) == value))
        .unwrap_or(DEFAULT_LOOK)
}

/// The i18n keys of a look's name and its hint.
pub fn look_name_key(look: Look) -> Key {
    match look {
        Look::Paper => Key::LookPaper,
        Look::Hangar => Key::LookHangar,
    }
}

pub fn look_hint_key(look: Look) -> Key {
    match look {
        Look::Paper => Key::LookPaperHint,
        Look::Hangar => Key::LookHangarHint,
    }
}

/// The layout a window of `width` px shows for `look`, with a sidebar of `sidebar` px beside the
/// notes (0 while it is folded away; the frontend's default is [`SIDEBAR_WIDTH_DEFAULT`]). A
/// narrow window, whose sidebar folds behind a button, always shows hangar's narrow layout.
pub fn layout_for(look: Look, width: i32, sidebar: i32) -> Layout {
    if look == Look::Paper {
        return Layout::Paper;
    }
    if nav_folded(width) || width - sidebar < HANGAR_MIN_ROOM {
        Layout::HangarNarrow
    } else {
        Layout::Hangar
    }
}

/// Whether the room beside a sidebar of `sidebar` px (0 while folded away) in a window of `width`
/// px shows the list or the note one at a time.
pub fn narrow_room(width: i32, sidebar: i32) -> bool {
    width - sidebar <= NARROW_ROOM
}

/// Whether a window of `width` px folds its sidebar away.
pub fn nav_folded(width: i32) -> bool {
    width < NAV_MIN_WIDTH
}

/// Whether `look` opens a note only by an explicit choice, so every other way shows the list
/// (ADR 0004, amendment 2026-11-27): a click or Enter on a card, "+", the quick note key, and a
/// request that names a note or brings a text open it; everything else shows the cards.
pub fn opens_only_by_choice(look: Look) -> bool {
    look == Look::Paper
}

/// The look the notes area keeps drawing while its open note is saved and closed, after the look
/// changed from `before` to `after` with a note open (`note_open`); `None` when nothing waits.
/// `before` is `None` until the settings were read: the first look of a window is no change, so a
/// note a request opened at the start stays open.
pub fn look_to_hold(before: Option<Look>, after: Option<Look>, note_open: bool) -> Option<Look> {
    let (before, after) = (before?, after?);
    if before == after || !note_open {
        return None;
    }
    (opens_only_by_choice(after) && !opens_only_by_choice(before)).then_some(before)
}

#[cfg(test)]
mod tests {
    //! The cases of `src/looks.test.ts` and `src/paperSheet.test.ts`, one test per `it`, same
    //! inputs and expectations. "have a name and a hint in every language" stays with the i18n
    //! module's tests.
    use super::*;

    const D: i32 = SIDEBAR_WIDTH_DEFAULT;

    // looks.test.ts: "are hangar and paper, hangar first as the default".
    #[test]
    fn are_hangar_and_paper_hangar_first_as_the_default() {
        assert_eq!(LOOKS, [Look::Hangar, Look::Paper]);
        assert_eq!(DEFAULT_LOOK, Look::Hangar);
        assert!(is_look("paper"));
        assert!(!is_look("neon"));
        // The dropped look of earlier builds is no look any more.
        assert!(!is_look("calm"));
    }

    // "read a stored calm or an unknown value as hangar, as the backend does".
    #[test]
    fn read_a_stored_calm_or_an_unknown_value_as_hangar() {
        assert_eq!(look_of(Some("paper")), Look::Paper);
        assert_eq!(look_of(Some("hangar")), Look::Hangar);
        assert_eq!(look_of(Some("calm")), Look::Hangar);
        assert_eq!(look_of(Some("neon")), Look::Hangar);
        // `undefined` and `7`.
        assert_eq!(look_of(None), Look::Hangar);
    }

    // "give hangar its narrow layout where its columns do not fit beside the sidebar".
    #[test]
    fn give_hangar_its_narrow_layout_where_its_columns_do_not_fit() {
        assert_eq!(SIDEBAR_WIDTH_DEFAULT, 248);
        assert_eq!(HANGAR_MIN_WIDTH, 856);
        // A dragged list leaves the note at least what it has where both columns first fit.
        assert_eq!(LIST_NATURAL_MIN + NOTE_MIN_WIDTH, HANGAR_MIN_ROOM);
        assert_eq!(layout_for(Look::Hangar, 856, D), Layout::Hangar);
        assert_eq!(layout_for(Look::Hangar, 855, D), Layout::HangarNarrow);
        assert_eq!(
            layout_for(Look::Hangar, HANGAR_MIN_WIDTH, D),
            Layout::Hangar
        );
        assert_eq!(
            layout_for(Look::Hangar, HANGAR_MIN_WIDTH - 1, D),
            Layout::HangarNarrow
        );
        assert_eq!(layout_for(Look::Hangar, 2000, D), Layout::Hangar);
        // Paper's cards fit every width.
        assert_eq!(layout_for(Look::Paper, 320, D), Layout::Paper);
        assert_eq!(layout_for(Look::Paper, 2000, D), Layout::Paper);
        // A sidebar folded away or narrowed leaves the room; a wider one takes it.
        assert_eq!(layout_for(Look::Hangar, 780, 0), Layout::Hangar);
        assert_eq!(layout_for(Look::Hangar, 780, 180), Layout::HangarNarrow);
        assert_eq!(layout_for(Look::Hangar, 1000, 400), Layout::HangarNarrow);
        assert_eq!(layout_for(Look::Hangar, 1010, 400), Layout::Hangar);
        // Below the folding width hangar is always narrow, even without a sidebar.
        assert_eq!(layout_for(Look::Hangar, 700, 0), Layout::HangarNarrow);
        assert_eq!(layout_for(Look::Hangar, 320, 0), Layout::HangarNarrow);
    }

    // "show the list or the note one at a time up to 600 px of room beside the sidebar".
    #[test]
    fn show_the_list_or_the_note_one_at_a_time_up_to_600_px_of_room() {
        assert_eq!(NARROW_ROOM, 600);
        assert!(narrow_room(848, 248));
        assert!(!narrow_room(849, 248));
        assert!(narrow_room(600, 0));
        assert!(!narrow_room(1280, 0));
    }

    // "fold the sidebar away below 760 px, in every look".
    #[test]
    fn fold_the_sidebar_away_below_760_px_in_every_look() {
        assert_eq!(NAV_MIN_WIDTH, 760);
        assert!(nav_folded(759));
        assert!(!nav_folded(760));
        assert!(nav_folded(320));
    }

    // paperSheet.test.ts: "opens a note only by choice in the paper look".
    #[test]
    fn opens_a_note_only_by_choice_in_the_paper_look() {
        assert!(opens_only_by_choice(Look::Paper));
        assert!(!opens_only_by_choice(Look::Hangar));
    }

    // "holds the old look while an open note closes for paper".
    #[test]
    fn holds_the_old_look_while_an_open_note_closes_for_paper() {
        let (hangar, paper) = (Some(Look::Hangar), Some(Look::Paper));
        assert_eq!(look_to_hold(hangar, paper, true), Some(Look::Hangar));
        // Nothing open, nothing to close.
        assert_eq!(look_to_hold(hangar, paper, false), None);
        // Away from paper, the note may stay open.
        assert_eq!(look_to_hold(paper, hangar, true), None);
        assert_eq!(look_to_hold(paper, paper, true), None);
        // The first look of a window, once the settings are read, is no change.
        assert_eq!(look_to_hold(None, paper, true), None);
        assert_eq!(look_to_hold(hangar, None, true), None);
    }
}
