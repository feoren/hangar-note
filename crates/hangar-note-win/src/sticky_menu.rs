//! The menu of a sticky note ("…" in its head): the heading "Color" over eight swatches, "Keep on
//! top", and "Delete note" while the notes can be written. The native counterpart of the menu of
//! `src/NoteWindow.tsx` (`:589-663`) with the sizes of `src/styles.css` (`.note-menu`,
//! `.menu-item`, `.menu-swatches`); its keys are the WAI-ARIA menu keys of `ui::menu`.
//!
//! "All notes" opens the notes area, which the native app gets in M3b; until then the menu leaves
//! it out (ADR 0009, addendum M1c), and [`MenuSetup::notes_area`] brings it back.

use hangar_note_core::i18n::Key;
use hangar_note_core::meta::NoteColor;
use hangar_note_core::settings::Look;
use hangar_note_core::ui::colors::NOTE_COLORS;
use hangar_note_core::ui::keys::{Key as MenuKey, Modifiers};
use hangar_note_core::ui::menu::{menu_command, MenuCommand, NavEntry};

use crate::dpi::Dpi;
use crate::editor_view::Rect;

/// `.popup-menu, .note-menu { min-width: 232px; padding: 6px; border: 1px }`.
pub const MENU_WIDTH: i32 = 232;
pub const MENU_PAD: i32 = 6;
pub const MENU_BORDER: i32 = 1;
pub const MENU_RADIUS: i32 = 10;
/// `.note[data-look="hangar"] .note-menu { top: 40px }`, Paper `44px`, both `right: 6px`.
pub const TOP_HANGAR: i32 = 40;
pub const TOP_PAPER: i32 = 44;
pub const RIGHT: i32 = 6;
/// Kept free at the window's edges where the menu is wider than the room (`ui::menu`).
pub const EDGE: i32 = 8;
/// `.menu-heading { padding: 6px 10px 2px; font-size: 12px }`: 16 px of text.
pub const HEADING_HEIGHT: i32 = 24;
pub const HEADING_PAD_X: i32 = 10;
/// `.menu-swatches { padding: 2px 4px 4px }`, four 32 px targets a row in a sticky note.
pub const SWATCH: i32 = 32;
pub const SWATCH_COLUMNS: usize = 4;
pub const SWATCHES_PAD_TOP: i32 = 2;
pub const SWATCHES_PAD_X: i32 = 4;
pub const SWATCHES_PAD_BOTTOM: i32 = 4;
/// `.swatch-dot`: 20 px; the chosen one has rings of 2 px in the menu tone and 2 px in the text
/// color around it.
pub const DOT: i32 = 20;
/// `.menu-separator { height: 1px; margin: 6px 4px }`.
pub const SEPARATOR_MARGIN_Y: i32 = 6;
pub const SEPARATOR_MARGIN_X: i32 = 4;
/// `.menu-item { min-height: 34px; padding: 0 10px; gap: 10px }`, `.menu-check { width: 16px }`.
pub const ITEM_HEIGHT: i32 = 34;
pub const ITEM_PAD_X: i32 = 10;
pub const ITEM_GAP: i32 = 10;
pub const CHECK_WIDTH: i32 = 16;
pub const ITEM_RADIUS: i32 = 6;

/// An entry of the menu, in keyboard order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuItem {
    Swatch(NoteColor),
    OnTop,
    AllNotes,
    Delete,
}

impl MenuItem {
    /// The UI Automation element id inside the menu window, never 0.
    pub fn element_id(self) -> u32 {
        match self {
            MenuItem::Swatch(color) => {
                1 + NOTE_COLORS.iter().position(|&c| c == color).unwrap_or(0) as u32
            }
            MenuItem::OnTop => 20,
            MenuItem::AllNotes => 21,
            MenuItem::Delete => 22,
        }
    }

    pub fn automation_id(self) -> String {
        match self {
            MenuItem::Swatch(color) => {
                format!(
                    "sticky.menu.color.{}",
                    hangar_note_core::ui::colors::color_id(color)
                )
            }
            MenuItem::OnTop => "sticky.menu.onTop".into(),
            MenuItem::AllNotes => "sticky.menu.allNotes".into(),
            MenuItem::Delete => "sticky.menu.delete".into(),
        }
    }

    /// The label of an entry with words; a swatch is named by its color's name.
    pub fn label(self) -> Option<Key> {
        match self {
            MenuItem::Swatch(_) => None,
            MenuItem::OnTop => Some(Key::NoteKeepOnTop),
            MenuItem::AllNotes => Some(Key::NoteAllNotes),
            MenuItem::Delete => Some(Key::NoteDelete),
        }
    }
}

/// What the menu shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuSetup {
    /// The notes can be written: "Delete note" is there.
    pub writable: bool,
    /// The note was read; a window whose note could not be loaded has nothing to color.
    pub loaded: bool,
    /// The app has a notes area to open ("All notes", M3b).
    pub notes_area: bool,
}

/// The entries in keyboard order.
pub fn menu_items(setup: MenuSetup) -> Vec<MenuItem> {
    let mut items: Vec<MenuItem> = NOTE_COLORS.iter().map(|&c| MenuItem::Swatch(c)).collect();
    items.push(MenuItem::OnTop);
    if setup.notes_area {
        items.push(MenuItem::AllNotes);
    }
    if setup.writable && setup.loaded {
        items.push(MenuItem::Delete);
    }
    items
}

/// Whether an entry can be chosen.
pub fn item_enabled(item: MenuItem, setup: MenuSetup) -> bool {
    match item {
        MenuItem::Swatch(_) | MenuItem::OnTop => setup.loaded,
        MenuItem::AllNotes => setup.notes_area,
        MenuItem::Delete => setup.writable && setup.loaded,
    }
}

/// Where the menu and its parts go, the parts in the menu window's own client pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuLayout {
    /// The menu window in the sticky note's client pixels.
    pub window: Rect,
    pub heading: Rect,
    /// The 1 px separators.
    pub separators: Vec<Rect>,
    pub items: Vec<(MenuItem, Rect)>,
}

impl MenuLayout {
    pub fn item_at(&self, x: i32, y: i32) -> Option<usize> {
        self.items.iter().position(|(_, r)| r.contains(x, y))
    }

    pub fn rect(&self, item: MenuItem) -> Option<Rect> {
        self.items.iter().find(|(i, _)| *i == item).map(|&(_, r)| r)
    }
}

/// Lays the menu out for a sticky note whose client area is `width` device pixels wide: under the
/// head at the right edge, as wide as `.note-menu` and never wider than the window allows.
pub fn menu_layout(items: &[MenuItem], width: i32, look: Look, dpi: Dpi) -> MenuLayout {
    let px = |v: i32| dpi.px(v);
    let menu_width = px(MENU_WIDTH).min(width - 2 * px(EDGE)).max(px(120));
    let left = (width - px(RIGHT) - menu_width).max(px(EDGE).min(width - menu_width).max(0));
    let top = px(match look {
        Look::Hangar => TOP_HANGAR,
        Look::Paper => TOP_PAPER,
    });
    let inset = px(MENU_BORDER) + px(MENU_PAD);
    let inner_left = inset;
    let inner_right = menu_width - inset;
    let mut y = inset;
    let heading = Rect {
        left: inner_left + px(HEADING_PAD_X),
        top: y,
        right: inner_right - px(HEADING_PAD_X),
        bottom: y + px(HEADING_HEIGHT),
    };
    y = heading.bottom + px(SWATCHES_PAD_TOP);
    let mut placed = Vec::with_capacity(items.len());
    let mut separators = Vec::new();
    let swatches = items
        .iter()
        .filter(|i| matches!(i, MenuItem::Swatch(_)))
        .count();
    let mut swatch_index = 0;
    let mut after_swatches = false;
    for &item in items {
        match item {
            MenuItem::Swatch(_) => {
                let column = (swatch_index % SWATCH_COLUMNS) as i32;
                let row = (swatch_index / SWATCH_COLUMNS) as i32;
                let x = inner_left + px(SWATCHES_PAD_X) + column * px(SWATCH);
                let top = y + row * px(SWATCH);
                placed.push((
                    item,
                    Rect {
                        left: x,
                        top,
                        right: x + px(SWATCH),
                        bottom: top + px(SWATCH),
                    },
                ));
                swatch_index += 1;
            }
            _ => {
                if !after_swatches {
                    let rows = swatches.div_ceil(SWATCH_COLUMNS) as i32;
                    y += rows * px(SWATCH) + px(SWATCHES_PAD_BOTTOM);
                    separators.push(separator(&mut y, inner_left, inner_right, dpi));
                    after_swatches = true;
                }
                if item == MenuItem::Delete {
                    separators.push(separator(&mut y, inner_left, inner_right, dpi));
                }
                placed.push((
                    item,
                    Rect {
                        left: inner_left,
                        top: y,
                        right: inner_right,
                        bottom: y + px(ITEM_HEIGHT),
                    },
                ));
                y += px(ITEM_HEIGHT);
            }
        }
    }
    let height = y + inset;
    MenuLayout {
        window: Rect {
            left,
            top,
            right: left + menu_width,
            bottom: top + height,
        },
        heading,
        separators,
        items: placed,
    }
}

fn separator(y: &mut i32, left: i32, right: i32, dpi: Dpi) -> Rect {
    let top = *y + dpi.px(SEPARATOR_MARGIN_Y);
    let line = Rect {
        left: left + dpi.px(SEPARATOR_MARGIN_X),
        top,
        right: right - dpi.px(SEPARATOR_MARGIN_X),
        bottom: top + dpi.line(1),
    };
    *y = line.bottom + dpi.px(SEPARATOR_MARGIN_Y);
    line
}

/// What a key does in the open menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuStep {
    /// Move the focus to the entry at this index.
    Focus(usize),
    /// Choose the focused entry.
    Choose,
    /// Close the menu and give the focus back to its button (Escape).
    Close,
    /// Close the menu and move on from its button as Tab or Shift+Tab would (`backward`).
    Leave { backward: bool },
    /// Nothing; the key is used up.
    None,
}

/// The step for `key` with `mods` while the entry at `current` has the focus; `labels` are the
/// entries' names for the first letter jump.
pub fn menu_step(
    key: MenuKey,
    mods: Modifiers,
    items: &[MenuItem],
    labels: &[String],
    setup: MenuSetup,
    current: Option<usize>,
) -> MenuStep {
    let entries: Vec<Option<NavEntry>> = items
        .iter()
        .zip(labels)
        .map(|(&item, label)| {
            Some(NavEntry {
                label: label.clone(),
                enabled: item_enabled(item, setup),
                submenu: false,
            })
        })
        .collect();
    match menu_command(key, mods, &entries, current, false) {
        MenuCommand::Focus(index) => MenuStep::Focus(index),
        MenuCommand::Activate => MenuStep::Choose,
        MenuCommand::CloseAll if key == MenuKey::Tab => MenuStep::Leave {
            backward: mods.shift,
        },
        MenuCommand::CloseAll | MenuCommand::CloseSubmenu => MenuStep::Close,
        MenuCommand::OpenSubmenu | MenuCommand::None => MenuStep::None,
    }
}

/// What choosing an entry does to the menu: a color and "Keep on top" leave it open, so another
/// choice is one click away, as in the Tauri app; the others close it.
pub fn stays_open(item: MenuItem) -> bool {
    matches!(item, MenuItem::Swatch(_) | MenuItem::OnTop)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WRITABLE: MenuSetup = MenuSetup {
        writable: true,
        loaded: true,
        notes_area: false,
    };

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn labels(items: &[MenuItem]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                MenuItem::Swatch(c) => format!("{c:?}"),
                MenuItem::OnTop => "Keep on top".into(),
                MenuItem::AllNotes => "All notes".into(),
                MenuItem::Delete => "Delete note".into(),
            })
            .collect()
    }

    #[test]
    fn the_menu_has_colors_on_top_and_delete_while_writable() {
        let items = menu_items(WRITABLE);
        assert_eq!(items.len(), 10);
        assert_eq!(items[0], MenuItem::Swatch(NoteColor::Lemon));
        assert_eq!(items[7], MenuItem::Swatch(NoteColor::Slate));
        assert_eq!(&items[8..], [MenuItem::OnTop, MenuItem::Delete]);
        // Read only: no delete; colors and on top stay (they change only the window then).
        let read_only = MenuSetup {
            writable: false,
            ..WRITABLE
        };
        let items = menu_items(read_only);
        assert_eq!(items.last(), Some(&MenuItem::OnTop));
        assert!(item_enabled(MenuItem::Swatch(NoteColor::Mint), read_only));
        // A note that could not be loaded has nothing to color, keep or delete.
        let failed = MenuSetup {
            loaded: false,
            ..WRITABLE
        };
        assert!(!menu_items(failed).contains(&MenuItem::Delete));
        assert!(!item_enabled(MenuItem::OnTop, failed));
        // With a notes area, "All notes" comes before the delete.
        let with_area = menu_items(MenuSetup {
            notes_area: true,
            ..WRITABLE
        });
        assert_eq!(
            &with_area[8..],
            [MenuItem::OnTop, MenuItem::AllNotes, MenuItem::Delete]
        );
    }

    #[test]
    fn ids_are_unique_and_stable() {
        let items = menu_items(MenuSetup {
            notes_area: true,
            ..WRITABLE
        });
        let ids: std::collections::BTreeSet<u32> = items.iter().map(|i| i.element_id()).collect();
        assert_eq!(ids.len(), items.len());
        assert!(!ids.contains(&0));
        assert_eq!(
            MenuItem::Swatch(NoteColor::Sky).automation_id(),
            "sticky.menu.color.sky"
        );
        assert_eq!(MenuItem::OnTop.label(), Some(Key::NoteKeepOnTop));
        assert_eq!(MenuItem::Swatch(NoteColor::Sky).label(), None);
    }

    #[test]
    fn the_menu_sits_under_the_head_at_the_right_edge() {
        let items = menu_items(WRITABLE);
        let l = menu_layout(&items, 320, Look::Hangar, Dpi::BASE);
        // 232 wide, 6 from the right edge, 40 from the top.
        assert_eq!((l.window.left, l.window.top, l.window.right), (82, 40, 314));
        assert_eq!(l.heading, r(17, 7, 215, 31));
        // Two rows of four swatches from 33.
        assert_eq!(
            l.rect(MenuItem::Swatch(NoteColor::Lemon)),
            Some(r(11, 33, 43, 65))
        );
        assert_eq!(
            l.rect(MenuItem::Swatch(NoteColor::Sky)),
            Some(r(107, 33, 139, 65))
        );
        assert_eq!(
            l.rect(MenuItem::Swatch(NoteColor::Lilac)),
            Some(r(11, 65, 43, 97))
        );
        // 4 below them, the separator 6 under that, then the items.
        assert_eq!(l.separators[0], r(11, 107, 221, 108));
        assert_eq!(l.rect(MenuItem::OnTop), Some(r(7, 114, 225, 148)));
        assert_eq!(l.separators[1], r(11, 154, 221, 155));
        assert_eq!(l.rect(MenuItem::Delete), Some(r(7, 161, 225, 195)));
        assert_eq!(l.window.bottom, 40 + 195 + 7);
        assert_eq!(l.item_at(20, 40), Some(0));
        assert_eq!(l.item_at(100, 130), Some(8));
        assert_eq!(l.item_at(100, 150), None);
        // Paper: 44 from the top; read only: no second separator.
        let read_only = menu_items(MenuSetup {
            writable: false,
            ..WRITABLE
        });
        let l = menu_layout(&read_only, 320, Look::Paper, Dpi::BASE);
        assert_eq!(l.window.top, 44);
        assert_eq!(l.separators.len(), 1);
        assert_eq!(l.window.bottom - l.window.top, 148 + 7);
    }

    #[test]
    fn a_narrow_note_keeps_the_menu_inside_and_it_scales() {
        let items = menu_items(WRITABLE);
        let l = menu_layout(&items, 200, Look::Hangar, Dpi::BASE);
        assert_eq!((l.window.left, l.window.right), (10, 194));
        // The swatches keep their 32 px; the items shrink with the menu.
        assert_eq!(
            l.rect(MenuItem::Swatch(NoteColor::Lemon)),
            Some(r(11, 33, 43, 65))
        );
        assert_eq!(l.rect(MenuItem::OnTop).map(|r| r.right), Some(184 - 7));
        let big = menu_layout(&items, 480, Look::Hangar, Dpi::new(144));
        assert_eq!(big.window.right - big.window.left, 348);
        assert_eq!(big.window.top, 60);
        assert_eq!(big.window.right, 480 - 9);
    }

    #[test]
    fn arrows_walk_the_entries_and_wrap() {
        let items = menu_items(WRITABLE);
        let names = labels(&items);
        let step =
            |key, current| menu_step(key, Modifiers::NONE, &items, &names, WRITABLE, current);
        assert_eq!(step(MenuKey::ArrowDown, None), MenuStep::Focus(0));
        assert_eq!(step(MenuKey::ArrowDown, Some(0)), MenuStep::Focus(1));
        assert_eq!(step(MenuKey::ArrowDown, Some(9)), MenuStep::Focus(0));
        assert_eq!(step(MenuKey::ArrowUp, Some(0)), MenuStep::Focus(9));
        assert_eq!(step(MenuKey::Home, Some(5)), MenuStep::Focus(0));
        assert_eq!(step(MenuKey::End, Some(5)), MenuStep::Focus(9));
        assert_eq!(step(MenuKey::Enter, Some(8)), MenuStep::Choose);
        assert_eq!(step(MenuKey::Space, Some(2)), MenuStep::Choose);
        assert_eq!(step(MenuKey::Escape, Some(2)), MenuStep::Close);
        assert_eq!(
            step(MenuKey::Tab, Some(2)),
            MenuStep::Leave { backward: false }
        );
        assert_eq!(
            menu_step(
                MenuKey::Tab,
                Modifiers::SHIFT,
                &items,
                &names,
                WRITABLE,
                Some(2)
            ),
            MenuStep::Leave { backward: true }
        );
        // The first letter jumps: "K" to "Keep on top", "D" to "Delete note".
        assert_eq!(step(MenuKey::Char('k'), Some(0)), MenuStep::Focus(8));
        assert_eq!(step(MenuKey::Char('d'), Some(0)), MenuStep::Focus(9));
        assert_eq!(step(MenuKey::ArrowLeft, Some(3)), MenuStep::None);
    }

    #[test]
    fn disabled_entries_are_skipped() {
        let failed = MenuSetup {
            loaded: false,
            notes_area: true,
            ..WRITABLE
        };
        let items = menu_items(failed);
        let names = labels(&items);
        // Only "All notes" can be chosen.
        assert_eq!(
            menu_step(
                MenuKey::ArrowDown,
                Modifiers::NONE,
                &items,
                &names,
                failed,
                None
            ),
            MenuStep::Focus(9)
        );
        assert_eq!(
            menu_step(
                MenuKey::Enter,
                Modifiers::NONE,
                &items,
                &names,
                failed,
                Some(2)
            ),
            MenuStep::None
        );
    }

    #[test]
    fn colors_and_on_top_keep_the_menu_open() {
        assert!(stays_open(MenuItem::Swatch(NoteColor::Rose)));
        assert!(stays_open(MenuItem::OnTop));
        assert!(!stays_open(MenuItem::Delete));
        assert!(!stays_open(MenuItem::AllNotes));
    }
}
