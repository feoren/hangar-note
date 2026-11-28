//! Popup menus the window draws itself: where one goes so it stays inside the window, and the
//! keyboard rules of the WAI-ARIA menu pattern. Ported from `src/menuPlacement.ts`,
//! `src/menuNav.ts` and `menuStep` of `src/menuKeys.ts`. Menus of the system
//! (`TrackPopupMenuEx`) bring their own placement and keys. Indices are `None` where the
//! frontend uses -1 ("no entry").

use super::js_trim;
use super::keys::{Key, Modifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub width: i32,
    pub height: i32,
}

/// Distance kept from the window's edges.
pub const MENU_MARGIN: i32 = 8;

/// Where a menu of `menu`'s size goes for the point `at` in a window of `view`'s size: at the
/// point when it fits, otherwise moved left or shown above the point, never past the top left
/// `margin`.
pub fn fit_menu(at: Point, menu: Size, view: Size, margin: i32) -> Point {
    let max_x = view.width - menu.width - margin;
    let x = margin.max(at.x.min(max_x));
    let below = at.y + menu.height + margin <= view.height;
    let y = if below {
        at.y
    } else {
        margin.max((at.y - menu.height).min(view.height - menu.height - margin))
    };
    Point { x, y }
}

/// An entry as navigation sees it; `None` in the list is a separator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavEntry {
    pub label: String,
    pub enabled: bool,
    pub submenu: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuCommand {
    Focus(usize),
    /// Enter or Space on an action.
    Activate,
    /// Open the submenu and focus its first entry.
    OpenSubmenu,
    /// Close the submenu, focus back on the entry that opened it.
    CloseSubmenu,
    /// Close the whole menu (Escape at the top level, Tab).
    CloseAll,
    None,
}

fn usable(entry: Option<&Option<NavEntry>>) -> bool {
    matches!(entry, Some(Some(entry)) if entry.enabled)
}

/// Next operable entry from `current` in direction `forward`; past the end it wraps around.
/// Without another one, `current` itself if it is operable.
pub fn step_index(
    entries: &[Option<NavEntry>],
    current: Option<usize>,
    forward: bool,
) -> Option<usize> {
    let count = i64::try_from(entries.len()).ok()?;
    if count == 0 {
        return None;
    }
    let step = if forward { 1 } else { -1 };
    let mut index = match current {
        Some(current) => i64::try_from(current).ok()?,
        None if forward => -1,
        None => count,
    };
    for _ in 0..count {
        index = (index + step).rem_euclid(count);
        let at = usize::try_from(index).ok()?;
        if usable(entries.get(at)) {
            return Some(at);
        }
    }
    current.filter(|&current| usable(entries.get(current)))
}

pub fn first_index(entries: &[Option<NavEntry>]) -> Option<usize> {
    step_index(entries, None, true)
}

pub fn last_index(entries: &[Option<NavEntry>]) -> Option<usize> {
    step_index(entries, None, false)
}

/// Next entry after `current` whose label starts with `typed` (case insensitive), else `None`.
pub fn typeahead_index(
    entries: &[Option<NavEntry>],
    current: Option<usize>,
    typed: char,
) -> Option<usize> {
    let wanted = typed.to_lowercase().collect::<String>();
    let count = entries.len();
    let start = current.map_or(count.saturating_sub(1), |current| current % count.max(1));
    (1..=count)
        .map(|offset| (start + offset) % count)
        .find(|&index| {
            usable(entries.get(index))
                && entries[index]
                    .as_ref()
                    .is_some_and(|entry| js_trim(&entry.label).to_lowercase().starts_with(&wanted))
        })
}

/// The command for `key` in a menu whose focus is on `current`. `nested`: the menu is a submenu
/// (Left and Escape then close only this one).
pub fn menu_command(
    key: Key,
    modifiers: Modifiers,
    entries: &[Option<NavEntry>],
    current: Option<usize>,
    nested: bool,
) -> MenuCommand {
    let entry = current.and_then(|current| entries.get(current));
    let focus = |index: Option<usize>| index.map_or(MenuCommand::None, MenuCommand::Focus);
    let is_submenu = matches!(entry, Some(Some(entry)) if entry.submenu);
    match key {
        Key::ArrowDown => focus(step_index(entries, current, true)),
        Key::ArrowUp => focus(step_index(entries, current, false)),
        Key::Home | Key::PageUp => focus(first_index(entries)),
        Key::End | Key::PageDown => focus(last_index(entries)),
        Key::ArrowRight if usable(entry) && is_submenu => MenuCommand::OpenSubmenu,
        Key::ArrowRight => MenuCommand::None,
        Key::ArrowLeft if nested => MenuCommand::CloseSubmenu,
        Key::ArrowLeft => MenuCommand::None,
        Key::Escape if nested => MenuCommand::CloseSubmenu,
        Key::Escape | Key::Tab => MenuCommand::CloseAll,
        Key::Enter | Key::Space if !usable(entry) => MenuCommand::None,
        Key::Enter | Key::Space if is_submenu => MenuCommand::OpenSubmenu,
        Key::Enter | Key::Space => MenuCommand::Activate,
        Key::Char(_) if modifiers.command() => MenuCommand::None,
        Key::Char(c) if !super::js_space(c) => focus(typeahead_index(entries, current, c)),
        _ => MenuCommand::None,
    }
}

/// The submenu open when a menu appears: none. Only a click, Right, Enter or Space, or a pointer
/// moved onto an entry opens one.
pub const INITIAL_SUBMENU: Option<usize> = None;

/// The submenu after the keyboard moved focus to `index`: one already open there stays, any other
/// closes. Arrow keys never open a submenu by themselves.
pub fn submenu_after_focus(open: Option<usize>, index: usize) -> Option<usize> {
    open.filter(|&open| open == index)
}

/// Whether the pointer really moved since the last event (`last`; `None`: none seen yet in this
/// menu). A pointer resting where the menu appeared is no hover.
pub fn pointer_moved(last: Option<Point>, next: Point) -> bool {
    last.is_some_and(|last| last != next)
}

/// `menuStep` of `src/menuKeys.ts`, for a plain list of items without separators: the index the
/// focus moves to for `key`, from `current`; `None` for any other key or an empty menu.
pub fn menu_step(key: Key, current: Option<usize>, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match key {
        Key::ArrowDown => Some(current.map_or(0, |at| (at + 1) % count)),
        Key::ArrowUp => Some(current.map_or(count - 1, |at| (at + count - 1) % count)),
        Key::Home => Some(0),
        Key::End => Some(count - 1),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `src/menuPlacement.test.ts`, `src/menuNav.test.ts` and
    //! `src/menuKeys.test.ts`, one test per `it`, same inputs and expectations.
    use super::*;

    const VIEW: Size = Size {
        width: 440,
        height: 600,
    };
    const MENU: Size = Size {
        width: 200,
        height: 80,
    };

    fn p(x: i32, y: i32) -> Point {
        Point { x, y }
    }

    // menuPlacement.test.ts: "keeps the requested point when the menu fits".
    #[test]
    fn keeps_the_requested_point_when_the_menu_fits() {
        assert_eq!(fit_menu(p(40, 100), MENU, VIEW, MENU_MARGIN), p(40, 100));
    }

    // "moves a menu that would leave the right edge back inside".
    #[test]
    fn moves_a_menu_that_would_leave_the_right_edge_back_inside() {
        assert_eq!(
            fit_menu(p(390, 150), MENU, VIEW, MENU_MARGIN),
            p(VIEW.width - MENU.width - MENU_MARGIN, 150)
        );
    }

    // "opens above the point when there is no room below".
    #[test]
    fn opens_above_the_point_when_there_is_no_room_below() {
        assert_eq!(fit_menu(p(40, 560), MENU, VIEW, MENU_MARGIN), p(40, 480));
    }

    // "never goes past the top left margin, even in a tiny window".
    #[test]
    fn never_goes_past_the_top_left_margin_even_in_a_tiny_window() {
        let tiny = Size {
            width: 150,
            height: 90,
        };
        assert_eq!(
            fit_menu(p(10, 20), MENU, tiny, MENU_MARGIN),
            p(MENU_MARGIN, MENU_MARGIN)
        );
    }

    fn action(label: &str, enabled: bool) -> Option<NavEntry> {
        Some(NavEntry {
            label: label.into(),
            enabled,
            submenu: false,
        })
    }

    fn sub(label: &str) -> Option<NavEntry> {
        Some(NavEntry {
            label: label.into(),
            enabled: true,
            submenu: true,
        })
    }

    /// Copy, (separator), Paste (disabled), Select all, File ›
    fn entries() -> Vec<Option<NavEntry>> {
        vec![
            action("Copy", true),
            None,
            action("Paste", false),
            action("Select all", true),
            sub("File"),
        ]
    }

    // menuNav.test.ts, "stepIndex": "skips separators and disabled entries".
    #[test]
    fn step_skips_separators_and_disabled_entries() {
        assert_eq!(step_index(&entries(), Some(0), true), Some(3));
        assert_eq!(step_index(&entries(), Some(3), false), Some(0));
    }

    // "wraps around at the ends".
    #[test]
    fn step_wraps_around_at_the_ends() {
        assert_eq!(step_index(&entries(), Some(4), true), Some(0));
        assert_eq!(step_index(&entries(), Some(0), false), Some(4));
    }

    // "finds the first or last entry without a current one".
    #[test]
    fn finds_the_first_or_last_entry_without_a_current_one() {
        assert_eq!(first_index(&entries()), Some(0));
        assert_eq!(last_index(&entries()), Some(4));
        assert_eq!(first_index(&[None, action("A", false)]), None);
        assert_eq!(first_index(&[]), None);
    }

    // "typeaheadIndex": "jumps to the next entry with the first letter".
    #[test]
    fn typeahead_jumps_to_the_next_entry_with_the_first_letter() {
        assert_eq!(typeahead_index(&entries(), Some(0), 's'), Some(3));
        assert_eq!(typeahead_index(&entries(), Some(3), 'C'), Some(0));
        assert_eq!(typeahead_index(&entries(), Some(0), 'f'), Some(4));
    }

    // "skips disabled entries and returns -1 without a match".
    #[test]
    fn typeahead_skips_disabled_entries_and_finds_nothing_without_a_match() {
        assert_eq!(typeahead_index(&entries(), Some(0), 'p'), None);
        assert_eq!(typeahead_index(&entries(), Some(0), 'x'), None);
    }

    // "cycles through entries with the same first letter".
    #[test]
    fn typeahead_cycles_through_entries_with_the_same_first_letter() {
        let entries = [
            action("Font larger", true),
            action("Font smaller", true),
            action("Fullscreen", true),
        ];
        assert_eq!(typeahead_index(&entries, Some(0), 'f'), Some(1));
        assert_eq!(typeahead_index(&entries, Some(1), 'f'), Some(2));
        assert_eq!(typeahead_index(&entries, Some(2), 'f'), Some(0));
    }

    fn command(key: Key, current: usize, nested: bool) -> MenuCommand {
        menu_command(key, Modifiers::NONE, &entries(), Some(current), nested)
    }

    // "menuCommand": "arrows, Home and End move the focus".
    #[test]
    fn arrows_home_and_end_move_the_focus() {
        assert_eq!(command(Key::ArrowDown, 0, false), MenuCommand::Focus(3));
        assert_eq!(command(Key::ArrowUp, 0, false), MenuCommand::Focus(4));
        assert_eq!(command(Key::Home, 4, false), MenuCommand::Focus(0));
        assert_eq!(command(Key::End, 0, false), MenuCommand::Focus(4));
    }

    // "right only opens a submenu, left only closes a submenu".
    #[test]
    fn right_only_opens_a_submenu_left_only_closes_a_submenu() {
        assert_eq!(command(Key::ArrowRight, 4, false), MenuCommand::OpenSubmenu);
        assert_eq!(command(Key::ArrowRight, 0, false), MenuCommand::None);
        assert_eq!(command(Key::ArrowLeft, 0, true), MenuCommand::CloseSubmenu);
        assert_eq!(command(Key::ArrowLeft, 0, false), MenuCommand::None);
    }

    // "Enter and Space activate or open".
    #[test]
    fn enter_and_space_activate_or_open() {
        assert_eq!(command(Key::Enter, 0, false), MenuCommand::Activate);
        assert_eq!(command(Key::Space, 3, true), MenuCommand::Activate);
        assert_eq!(command(Key::Enter, 4, false), MenuCommand::OpenSubmenu);
        assert_eq!(command(Key::Enter, 2, false), MenuCommand::None);
    }

    // "Escape closes one level, Tab the whole menu".
    #[test]
    fn escape_closes_one_level_tab_the_whole_menu() {
        assert_eq!(command(Key::Escape, 0, true), MenuCommand::CloseSubmenu);
        assert_eq!(command(Key::Escape, 0, false), MenuCommand::CloseAll);
        assert_eq!(command(Key::Tab, 0, true), MenuCommand::CloseAll);
    }

    // "a first letter jumps, but not with Ctrl".
    #[test]
    fn a_first_letter_jumps_but_not_with_ctrl() {
        assert_eq!(command(Key::Char('s'), 0, false), MenuCommand::Focus(3));
        assert_eq!(
            menu_command(Key::Char('s'), Modifiers::CTRL, &entries(), Some(0), false),
            MenuCommand::None
        );
        // F2.
        assert_eq!(command(Key::Other, 0, false), MenuCommand::None);
    }

    // "submenus open only on purpose": "opens the menu with every submenu closed".
    #[test]
    fn opens_the_menu_with_every_submenu_closed() {
        assert_eq!(INITIAL_SUBMENU, None);
    }

    // "closes an open submenu when the keyboard moves on, without opening the next one".
    #[test]
    fn closes_an_open_submenu_when_the_keyboard_moves_on() {
        assert_eq!(submenu_after_focus(None, 1), None);
        assert_eq!(submenu_after_focus(Some(0), 1), None);
        assert_eq!(submenu_after_focus(Some(1), 1), Some(1));
    }

    // "ignores a pointer that rests where the menu appeared".
    #[test]
    fn ignores_a_pointer_that_rests_where_the_menu_appeared() {
        assert!(!pointer_moved(None, p(10, 20)));
        assert!(!pointer_moved(Some(p(10, 20)), p(10, 20)));
    }

    // "counts real movement as hover".
    #[test]
    fn counts_real_movement_as_hover() {
        assert!(pointer_moved(Some(p(10, 20)), p(11, 20)));
        assert!(pointer_moved(Some(p(10, 20)), p(10, 18)));
    }

    // menuKeys.test.ts: "moves down and up and wraps around at both ends".
    #[test]
    fn menu_step_moves_down_and_up_and_wraps_around() {
        assert_eq!(menu_step(Key::ArrowDown, Some(0), 3), Some(1));
        assert_eq!(menu_step(Key::ArrowDown, Some(2), 3), Some(0));
        assert_eq!(menu_step(Key::ArrowUp, Some(1), 3), Some(0));
        assert_eq!(menu_step(Key::ArrowUp, Some(0), 3), Some(2));
    }

    // "goes to the first and the last item with Home and End".
    #[test]
    fn menu_step_goes_to_the_first_and_the_last_item_with_home_and_end() {
        assert_eq!(menu_step(Key::Home, Some(2), 4), Some(0));
        assert_eq!(menu_step(Key::End, Some(0), 4), Some(3));
    }

    // "starts at the matching end when no item has the focus".
    #[test]
    fn menu_step_starts_at_the_matching_end_when_no_item_has_the_focus() {
        assert_eq!(menu_step(Key::ArrowDown, None, 3), Some(0));
        assert_eq!(menu_step(Key::ArrowUp, None, 3), Some(2));
    }

    // "ignores other keys and empty menus".
    #[test]
    fn menu_step_ignores_other_keys_and_empty_menus() {
        assert_eq!(menu_step(Key::Enter, Some(0), 3), None);
        assert_eq!(menu_step(Key::ArrowLeft, Some(0), 3), None);
        assert_eq!(menu_step(Key::ArrowDown, None, 0), None);
    }
}
