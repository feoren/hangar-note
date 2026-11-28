//! The widths of the notes area's two columns that can be dragged on their right edge: the
//! sidebar and hangar's note list. Each is kept between a minimum and a maximum that depends on
//! the room it has, set with the arrow keys on its edge, and stored in `settings.json`
//! (`sidebarWidth`, `listWidth`, with the limits of [`crate::settings`]). Ported from
//! `src/columnWidth.ts`. Widths are logical pixels.

use super::js_round;
use super::keys::{Key, Modifiers};
use crate::settings;

/// One arrow key press moves an edge this far; with Shift, [`COLUMN_STEP_LARGE`].
pub const COLUMN_STEP: i32 = 8;
pub const COLUMN_STEP_LARGE: i32 = 32;

pub const SIDEBAR_WIDTH_DEFAULT: i32 = settings::SIDEBAR_WIDTH_DEFAULT as i32;
pub const SIDEBAR_WIDTH_MIN: i32 = settings::SIDEBAR_WIDTH_MIN as i32;
pub const SIDEBAR_WIDTH_MAX: i32 = settings::SIDEBAR_WIDTH_MAX as i32;
/// The sidebar never takes more than this share of the window, so the notes keep their room.
pub const SIDEBAR_WINDOW_SHARE: f64 = 0.4;

/// Room for the search field and "+" in the list's top row, with the sidebar folded away too.
pub const LIST_WIDTH_MIN: i32 = settings::LIST_WIDTH_MIN as i32;
/// Wider than this, a list of titles only gets emptier.
pub const LIST_WIDTH_MAX: i32 = settings::LIST_WIDTH_MAX as i32;
/// The note beside the list keeps at least this much: its slim header with the title, the tools
/// and the look switch. The list's natural minimum and this make
/// [`super::looks::HANGAR_MIN_ROOM`], so a dragged list never pushes the note below what it had
/// where both columns first fit.
pub const NOTE_MIN_WIDTH: i32 = 328;
/// Without a chosen width the list grows with the room: 30 % of it, between 280 and 420 px.
pub const LIST_NATURAL_MIN: i32 = 280;
pub const LIST_NATURAL_MAX: i32 = 420;
pub const LIST_NATURAL_SHARE: f64 = 0.3;

/// A column whose width can be dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    /// The sidebar; its room is the window.
    Sidebar,
    /// Hangar's note list; its room is the space beside the sidebar.
    List,
}

impl Column {
    pub fn min(self) -> i32 {
        match self {
            Self::Sidebar => SIDEBAR_WIDTH_MIN,
            Self::List => LIST_WIDTH_MIN,
        }
    }

    /// The widest the column may be in `room` px, never below its minimum.
    pub fn max(self, room: i32) -> i32 {
        match self {
            Self::Sidebar => {
                let share = (f64::from(room) * SIDEBAR_WINDOW_SHARE).floor() as i32;
                SIDEBAR_WIDTH_MIN.max(SIDEBAR_WIDTH_MAX.min(share))
            }
            Self::List => LIST_WIDTH_MIN.max(LIST_WIDTH_MAX.min(room - NOTE_MIN_WIDTH)),
        }
    }

    /// The width the column has while the person did not choose one (or reset it).
    pub fn natural(self, room: i32) -> i32 {
        match self {
            Self::Sidebar => SIDEBAR_WIDTH_DEFAULT,
            Self::List => {
                let share = js_round(f64::from(room) * LIST_NATURAL_SHARE) as i32;
                LIST_NATURAL_MAX.min(LIST_NATURAL_MIN.max(share))
            }
        }
    }
}

/// `width` rounded and brought into the range `room` px allow. No width (no choice), or one that
/// is no finite number, is the column's natural width, within the same range.
pub fn clamp_column_width(column: Column, width: Option<f64>, room: i32) -> i32 {
    let wanted = match width {
        Some(width) if width.is_finite() => js_round(width) as i32,
        _ => column.natural(room),
    };
    column.max(room).min(column.min().max(wanted))
}

/// What a key press on a column's edge asks for: a new width, or the natural one back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeparatorChange {
    Width(i32),
    Reset,
}

/// The change a key press on a column's edge asks for, or `None` for any other key: Left and Right
/// move it by a step (Shift: a larger one), Home and End go to the smallest and the widest, Enter
/// gives it its natural width back (as a double click does). In a right-to-left layout the arrows
/// swap, as the edge does.
pub fn separator_change(
    column: Column,
    key: Key,
    modifiers: Modifiers,
    width: i32,
    room: i32,
    rtl: bool,
) -> Option<SeparatorChange> {
    if modifiers.command() {
        return None;
    }
    let step = if modifiers.shift {
        COLUMN_STEP_LARGE
    } else {
        COLUMN_STEP
    };
    let (wider, narrower) = if rtl {
        (Key::ArrowLeft, Key::ArrowRight)
    } else {
        (Key::ArrowRight, Key::ArrowLeft)
    };
    let to = |next: i32| {
        Some(SeparatorChange::Width(clamp_column_width(
            column,
            Some(f64::from(next)),
            room,
        )))
    };
    match key {
        _ if key == wider => to(width + step),
        _ if key == narrower => to(width - step),
        Key::Home => to(column.min()),
        Key::End => to(column.max(room)),
        Key::Enter => Some(SeparatorChange::Reset),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `src/columnWidth.test.ts`, one test per `it`, same inputs and expectations.
    use super::Column::{List, Sidebar};
    use super::*;

    fn width(next: i32) -> Option<SeparatorChange> {
        Some(SeparatorChange::Width(next))
    }

    fn at(
        column: Column,
        key: Key,
        from: i32,
        room: i32,
        shift: bool,
        rtl: bool,
    ) -> Option<SeparatorChange> {
        let modifiers = if shift {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        separator_change(column, key, modifiers, from, room, rtl)
    }

    // columnWidth.test.ts, "the sidebar's width": "stays between the minimum and the maximum, and
    // below 40 % of the window".
    #[test]
    fn sidebar_stays_between_the_minimum_and_the_maximum_and_below_40_percent() {
        assert_eq!(
            clamp_column_width(Sidebar, Some(100.0), 1400),
            SIDEBAR_WIDTH_MIN
        );
        assert_eq!(
            clamp_column_width(Sidebar, Some(900.0), 1400),
            SIDEBAR_WIDTH_MAX
        );
        assert_eq!(clamp_column_width(Sidebar, Some(260.4), 1400), 260);
        // 40 % of 800 px is 320 px.
        assert_eq!(Sidebar.max(800), 320);
        assert_eq!(clamp_column_width(Sidebar, Some(380.0), 800), 320);
        // A narrow window never pushes the maximum below the minimum.
        assert_eq!(Sidebar.max(300), SIDEBAR_WIDTH_MIN);
        assert_eq!(
            clamp_column_width(Sidebar, Some(f64::NAN), 1400),
            SIDEBAR_WIDTH_DEFAULT
        );
        assert_eq!(
            clamp_column_width(Sidebar, None, 1400),
            SIDEBAR_WIDTH_DEFAULT
        );
    }

    // "moves with the arrow keys, further with Shift, to the ends with Home and End".
    #[test]
    fn sidebar_moves_with_the_arrow_keys_further_with_shift_to_the_ends() {
        assert_eq!(
            at(Sidebar, Key::ArrowRight, 232, 1400, false, false),
            width(232 + COLUMN_STEP)
        );
        assert_eq!(
            at(Sidebar, Key::ArrowLeft, 232, 1400, false, false),
            width(232 - COLUMN_STEP)
        );
        assert_eq!(
            at(Sidebar, Key::ArrowRight, 232, 1400, true, false),
            width(232 + COLUMN_STEP_LARGE)
        );
        assert_eq!(
            at(
                Sidebar,
                Key::ArrowLeft,
                SIDEBAR_WIDTH_MIN,
                1400,
                false,
                false
            ),
            width(SIDEBAR_WIDTH_MIN)
        );
        assert_eq!(
            at(Sidebar, Key::ArrowRight, 390, 1400, true, false),
            width(SIDEBAR_WIDTH_MAX)
        );
        assert_eq!(
            at(Sidebar, Key::Home, 300, 1400, false, false),
            width(SIDEBAR_WIDTH_MIN)
        );
        assert_eq!(at(Sidebar, Key::End, 200, 800, false, false), width(320));
        // Right to left: the edge is on the other side, so are the arrows.
        assert_eq!(
            at(Sidebar, Key::ArrowLeft, 232, 1400, false, true),
            width(232 + COLUMN_STEP)
        );
        assert_eq!(at(Sidebar, Key::ArrowDown, 232, 1400, false, false), None);
        assert_eq!(
            separator_change(Sidebar, Key::ArrowRight, Modifiers::CTRL, 232, 1400, false),
            None
        );
    }

    // "asks for its natural width back with Enter".
    #[test]
    fn sidebar_asks_for_its_natural_width_back_with_enter() {
        assert_eq!(
            at(Sidebar, Key::Enter, 300, 1400, false, false),
            Some(SeparatorChange::Reset)
        );
        assert_eq!(
            separator_change(Sidebar, Key::Enter, Modifiers::ALT, 300, 1400, false),
            None
        );
    }

    // "the note list's width": "grows with the room without a choice, as styles.css does: 30 %,
    // 280 to 420 px".
    #[test]
    fn list_grows_with_the_room_without_a_choice() {
        assert_eq!(clamp_column_width(List, None, 700), 280);
        assert_eq!(clamp_column_width(List, None, 1200), 360);
        assert_eq!(clamp_column_width(List, None, 1672), 420);
        assert_eq!(clamp_column_width(List, Some(f64::INFINITY), 1200), 360);
    }

    // "stays above the room for search and plus, and leaves the note its minimum".
    #[test]
    fn list_stays_above_the_room_for_search_and_plus_and_leaves_the_note_its_minimum() {
        assert_eq!(clamp_column_width(List, Some(100.0), 1200), LIST_WIDTH_MIN);
        assert_eq!(clamp_column_width(List, Some(2000.0), 2000), LIST_WIDTH_MAX);
        // 776 px beside the default sidebar in a 1024 px window: the note keeps 328 px.
        assert_eq!(List.max(776), 776 - NOTE_MIN_WIDTH);
        assert_eq!(clamp_column_width(List, Some(600.0), 776), 448);
        // The smallest room hangar shows both columns in still allows the natural width.
        assert_eq!(List.max(608), 280);
        assert_eq!(clamp_column_width(List, None, 608), 280);
        // Less room never pushes the maximum below the minimum.
        assert_eq!(List.max(400), LIST_WIDTH_MIN);
    }

    // "is narrowed by a smaller window and widens again for the same wish".
    #[test]
    fn list_is_narrowed_by_a_smaller_window_and_widens_again_for_the_same_wish() {
        let wish = Some(500.0);
        assert_eq!(clamp_column_width(List, wish, 1400), 500);
        assert_eq!(clamp_column_width(List, wish, 700), 372);
        assert_eq!(clamp_column_width(List, wish, 1400), 500);
    }

    // "moves with the keys within the room's range".
    #[test]
    fn list_moves_with_the_keys_within_the_rooms_range() {
        assert_eq!(
            at(List, Key::ArrowRight, 300, 776, false, false),
            width(308)
        );
        assert_eq!(at(List, Key::ArrowLeft, 300, 776, true, false), width(268));
        assert_eq!(at(List, Key::End, 300, 776, false, false), width(448));
        assert_eq!(
            at(List, Key::Home, 300, 776, false, false),
            width(LIST_WIDTH_MIN)
        );
        assert_eq!(
            at(List, Key::ArrowLeft, 244, 776, false, false),
            width(LIST_WIDTH_MIN)
        );
        assert_eq!(
            at(List, Key::Enter, 300, 776, false, false),
            Some(SeparatorChange::Reset)
        );
    }
}
