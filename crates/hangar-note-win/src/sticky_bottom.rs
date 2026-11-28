//! The lower parts of a sticky note (`win::sticky`): how the window's height is shared between
//! the editor, the message area, the formatting bar and the status line, where the bar's buttons
//! go in both looks, and what the 23 px status line shows at which width. The native counterpart
//! of `.format-slot`, `.format-bar` and `.cursor-footer` in `src/styles.css` and of
//! `src/CursorFooter.tsx`.

use hangar_note_core::i18n::Key;
use hangar_note_core::settings::Look;

use crate::dpi::Dpi;
use crate::editor_view::Rect;
use crate::shortcuts::NoteAction;
use crate::sticky_view::head_height;

/// `.cursor-footer { --footer-height: 23px; padding: 0 12px }`, a 1 px line on top.
pub const FOOTER_HEIGHT: i32 = 23;
pub const FOOTER_PAD_X: i32 = 12;
/// `.cursor-footer { font-size: 11.5px }`.
pub const FOOTER_FONT_PX: f32 = 11.5;
/// `.footer-switch`: 22 × 19 px, radius 4, pulled 6 px into the padding.
pub const SWITCH_WIDTH: i32 = 22;
pub const SWITCH_HEIGHT: i32 = 19;
pub const SWITCH_PULL: i32 = 6;
pub const SWITCH_RADIUS: i32 = 4;
/// `.footer-switch:has(+ .cursor-synced) { margin-inline-end: 6px }`.
pub const SWITCH_GAP: i32 = 6;
/// `.cursor-synced { gap: 5px; padding-inline-end: 12px }` with a 13 px cloud.
pub const CLOUD: i32 = 13;
pub const CLOUD_GAP: i32 = 5;
pub const SYNCED_PAD_END: i32 = 12;
/// `.cursor-sep`: 1 × 11 px with 8 px on each side.
pub const SEP_HEIGHT: i32 = 11;
pub const SEP_MARGIN: i32 = 8;
/// The container rules of `.cursor-footer` (`src/styles.css:705-722`), on its content width (the
/// window less 2 × 12 px), CSS's `max-width` including the bound: at most 260 px a selection
/// replaces line and column, at most 300 px the Drive words go, at most 170 px without a selection
/// only the length stays.
pub const SELECTION_ONLY_MAX: i32 = 260;
pub const NO_DRIVE_TEXT_MAX: i32 = 300;
pub const LENGTH_ONLY_MAX: i32 = 170;

/// Hangar look: `.format-slot { height: 36px }`, `.format-bar { padding: 0 4px; gap: 2px }` with
/// 32 px buttons and the save state at the end (`.format-saved { padding-inline: 8px }`, 12 px).
pub const HANGAR_SLOT: i32 = 36;
pub const BAR_PAD_X: i32 = 4;
pub const BAR_GAP: i32 = 2;
pub const FORMAT_BUTTON: i32 = 32;
pub const SAVED_PAD_X: i32 = 8;
pub const SAVED_FONT_PX: f32 = 12.0;
/// Paper look: a pill of round 34 px buttons with 2 px around them, 35 px above the window's
/// bottom (12 px above the status line); with messages it stands in the flow with 6 px above and
/// below (`.note[data-look="paper"] .format-slot`).
pub const PILL_BUTTON: i32 = 34;
pub const PILL_PAD: i32 = 2;
pub const PILL_BOTTOM: i32 = 35;
pub const PILL_STATIC_PAD_Y: i32 = 6;

/// The buttons of the formatting bar, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormatButton {
    Bold,
    Italic,
    Strike,
    Bullet,
    Task,
}

impl FormatButton {
    pub const ALL: [FormatButton; 5] = [
        FormatButton::Bold,
        FormatButton::Italic,
        FormatButton::Strike,
        FormatButton::Bullet,
        FormatButton::Task,
    ];

    pub fn action(self) -> NoteAction {
        match self {
            FormatButton::Bold => NoteAction::Bold,
            FormatButton::Italic => NoteAction::Italic,
            FormatButton::Strike => NoteAction::Strike,
            FormatButton::Bullet => NoteAction::Bullet,
            FormatButton::Task => NoteAction::Task,
        }
    }

    pub fn label(self) -> Key {
        match self {
            FormatButton::Bold => Key::FormatBold,
            FormatButton::Italic => Key::FormatItalic,
            FormatButton::Strike => Key::FormatStrike,
            FormatButton::Bullet => Key::FormatBullet,
            FormatButton::Task => Key::FormatTask,
        }
    }

    pub fn automation_id(self) -> &'static str {
        match self {
            FormatButton::Bold => "sticky.format.bold",
            FormatButton::Italic => "sticky.format.italic",
            FormatButton::Strike => "sticky.format.strike",
            FormatButton::Bullet => "sticky.format.bullet",
            FormatButton::Task => "sticky.format.task",
        }
    }

    /// The UI Automation element id inside the bar window.
    pub fn element_id(self) -> u32 {
        1 + self as u32
    }

    pub fn from_element_id(id: u32) -> Option<FormatButton> {
        FormatButton::ALL.into_iter().find(|b| b.element_id() == id)
    }
}

/// What the window's height holds besides the head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyInput {
    pub look: Look,
    /// The client area in device pixels.
    pub width: i32,
    pub height: i32,
    /// The height of all message boxes together.
    pub messages: i32,
    /// The note has a formatting bar: it can be written and was loaded.
    pub bar: bool,
}

/// Where the body's parts go, in client device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Body {
    pub editor: Rect,
    /// The top of the message area; the messages follow the editor.
    pub messages_top: i32,
    /// The formatting bar's window: the fixed slot of the Hangar look, or the Paper pill (over
    /// the text, or in the flow under the messages). `None` without a bar.
    pub bar: Option<Rect>,
    pub footer: Rect,
}

/// Width and height of the Paper pill.
pub fn pill_size(dpi: Dpi) -> (i32, i32) {
    let n = FormatButton::ALL.len() as i32;
    let width = 2 * dpi.px(PILL_PAD) + n * dpi.px(PILL_BUTTON) + (n - 1) * dpi.px(BAR_GAP);
    (width, 2 * dpi.px(PILL_PAD) + dpi.px(PILL_BUTTON))
}

/// Shares the window between head, editor, messages, bar and status line: the status line at the
/// bottom, the bar's place over it (kept while the bar is hidden, so the text never jumps), the
/// messages over that, the editor in what is left.
pub fn body_layout(input: BodyInput, dpi: Dpi) -> Body {
    let px = |v: i32| dpi.px(v);
    let head = px(head_height(input.look));
    let footer = Rect {
        left: 0,
        top: (input.height - px(FOOTER_HEIGHT)).max(head),
        right: input.width,
        bottom: input.height.max(head),
    };
    let (pill_width, pill_height) = pill_size(dpi);
    let centered = |top: i32| {
        let left = (input.width - pill_width) / 2;
        Rect {
            left,
            top,
            right: left + pill_width,
            bottom: top + pill_height,
        }
    };
    let (slot_height, bar) = match (input.bar, input.look) {
        (false, _) => (0, None),
        (true, Look::Hangar) => {
            let top = footer.top - px(HANGAR_SLOT);
            (
                px(HANGAR_SLOT),
                Some(Rect {
                    left: 0,
                    top,
                    right: input.width,
                    bottom: footer.top,
                }),
            )
        }
        (true, Look::Paper) if input.messages > 0 => {
            let slot = pill_height + 2 * px(PILL_STATIC_PAD_Y);
            (
                slot,
                Some(centered(footer.top - slot + px(PILL_STATIC_PAD_Y))),
            )
        }
        (true, Look::Paper) => (
            0,
            Some(centered(input.height - px(PILL_BOTTOM) - pill_height)),
        ),
    };
    let messages_top = (footer.top - slot_height - input.messages).max(head);
    Body {
        editor: Rect {
            left: 0,
            top: head,
            right: input.width,
            bottom: messages_top,
        },
        messages_top,
        bar,
        footer,
    }
}

/// Where the bar's parts go, in the bar window's own client pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarLayout {
    pub buttons: Vec<(FormatButton, Rect)>,
    /// The save state ("Saved", "Saving…", "Not saved"), Hangar look only; the words stand at its
    /// right end, 8 px in.
    pub saved: Option<Rect>,
}

impl BarLayout {
    pub fn button_at(&self, x: i32, y: i32) -> Option<FormatButton> {
        self.buttons
            .iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|&(b, _)| b)
    }
}

pub fn bar_layout(look: Look, width: i32, height: i32, dpi: Dpi) -> BarLayout {
    let px = |v: i32| dpi.px(v);
    let (size, pad) = match look {
        Look::Hangar => (px(FORMAT_BUTTON), px(BAR_PAD_X)),
        Look::Paper => (px(PILL_BUTTON), px(PILL_PAD)),
    };
    let top = (height - size) / 2;
    let mut x = pad;
    let buttons: Vec<(FormatButton, Rect)> = FormatButton::ALL
        .into_iter()
        .map(|button| {
            let rect = Rect {
                left: x,
                top,
                right: x + size,
                bottom: top + size,
            };
            x = rect.right + px(BAR_GAP);
            (button, rect)
        })
        .collect();
    let saved = (look == Look::Hangar).then(|| Rect {
        left: x,
        top: 0,
        right: (width - pad).max(x),
        bottom: height,
    });
    BarLayout { buttons, saved }
}

/// The save state the Hangar bar names.
pub fn saved_text(state: hangar_note_core::ui::saver::SaveState, too_large: bool) -> Key {
    use hangar_note_core::ui::saver::SaveState;
    match state {
        SaveState::Failed => Key::NotesUnsaved,
        _ if too_large => Key::NotesUnsaved,
        SaveState::Saved => Key::NotesSaved,
        SaveState::Pending | SaveState::Saving => Key::NotesSaving,
    }
}

/// Which parts of the status line's words show at its width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FooterParts {
    /// "Ln 3, Col 811".
    pub position: bool,
    /// "(12 selected)".
    pub selected: bool,
    /// The separator before the length.
    pub separator: bool,
    /// The words "On your server" beside the cloud.
    pub synced_text: bool,
}

/// The container rules for a status line whose content box (the window less its padding) is
/// `content_width` logical pixels wide.
pub fn footer_parts(content_width: i32, has_selection: bool) -> FooterParts {
    let length_only = content_width <= LENGTH_ONLY_MAX && !has_selection;
    FooterParts {
        position: !length_only && !(content_width <= SELECTION_ONLY_MAX && has_selection),
        selected: has_selection,
        separator: !length_only,
        synced_text: content_width > NO_DRIVE_TEXT_MAX,
    }
}

/// The measured widths of the status line's words, in device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FooterWidths {
    pub position: i32,
    pub selected: i32,
    pub chars: i32,
    pub space: i32,
    pub synced_text: i32,
}

/// Where the status line's parts go, in the window's client pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FooterLayout {
    pub rect: Rect,
    pub switch: Rect,
    /// The cloud of a note on the person's server, and its words where they fit.
    pub cloud: Option<Rect>,
    pub synced_text: Option<Rect>,
    /// Position and selection, right-aligned before the separator, cut with an ellipsis when the
    /// room ends.
    pub position: Option<Rect>,
    pub selected: Option<Rect>,
    pub separator: Option<Rect>,
    pub chars: Rect,
    pub parts: FooterParts,
}

pub fn footer_layout(
    rect: Rect,
    has_selection: bool,
    synced: bool,
    widths: FooterWidths,
    dpi: Dpi,
) -> FooterLayout {
    let px = |v: i32| dpi.px(v);
    let width = rect.right - rect.left;
    let parts = footer_parts(dpi.logical(width) - 2 * FOOTER_PAD_X, has_selection);
    let mid = (rect.top + rect.bottom) / 2;
    let line = |left: i32, right: i32, height: i32| Rect {
        left,
        top: mid - height / 2,
        right,
        bottom: mid - height / 2 + height,
    };
    let pad = px(FOOTER_PAD_X);
    let switch_left = rect.left + pad - px(SWITCH_PULL);
    let switch = line(
        switch_left,
        switch_left + px(SWITCH_WIDTH),
        px(SWITCH_HEIGHT),
    );
    let mut left_end = switch.right;
    let (cloud, synced_text) = if synced {
        let cloud_left = switch.right + px(SWITCH_GAP);
        let cloud = line(cloud_left, cloud_left + px(CLOUD), px(CLOUD));
        left_end = cloud.right;
        let text = parts.synced_text.then(|| {
            let left = cloud.right + px(CLOUD_GAP);
            left_end = left + widths.synced_text;
            line(left, left_end, rect.bottom - rect.top)
        });
        left_end += px(SYNCED_PAD_END);
        (Some(cloud), text)
    } else {
        (None, None)
    };
    let full = rect.bottom - rect.top;
    let right = rect.right - pad;
    let chars = line(right - widths.chars, right, full);
    let separator = parts.separator.then(|| {
        let r = chars.left - px(SEP_MARGIN);
        line(r - dpi.line(1), r, px(SEP_HEIGHT))
    });
    let where_right = separator.map_or(chars.left, |s| s.left - px(SEP_MARGIN));
    let (position, selected) = if parts.separator {
        let selected = parts.selected.then(|| {
            let left = (where_right - widths.selected).max(left_end);
            line(left, where_right, full)
        });
        let position = parts.position.then(|| {
            let end = selected.map_or(where_right, |s| s.left - widths.space);
            line(
                (end - widths.position).max(left_end),
                end.max(left_end),
                full,
            )
        });
        (position, selected)
    } else {
        (None, None)
    };
    FooterLayout {
        rect,
        switch,
        cloud,
        synced_text,
        position,
        selected,
        separator,
        chars,
        parts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hangar_note_core::ui::saver::SaveState;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn input(look: Look, messages: i32, bar: bool) -> BodyInput {
        BodyInput {
            look,
            width: 320,
            height: 320,
            messages,
            bar,
        }
    }

    #[test]
    fn hangar_keeps_the_bar_place_over_the_status_line() {
        let b = body_layout(input(Look::Hangar, 0, true), Dpi::BASE);
        assert_eq!(b.footer, r(0, 297, 320, 320));
        assert_eq!(b.bar, Some(r(0, 261, 320, 297)));
        assert_eq!(b.editor, r(0, 36, 320, 261));
        // Messages go between the text and the bar.
        let b = body_layout(input(Look::Hangar, 50, true), Dpi::BASE);
        assert_eq!(b.messages_top, 211);
        assert_eq!(b.editor.bottom, 211);
        // Read only: no bar, no kept place.
        let b = body_layout(input(Look::Hangar, 48, false), Dpi::BASE);
        assert_eq!((b.bar, b.messages_top), (None, 297 - 48));
    }

    #[test]
    fn paper_floats_its_pill_over_the_text_unless_messages_stand_there() {
        assert_eq!(pill_size(Dpi::BASE), (182, 38));
        let b = body_layout(input(Look::Paper, 0, true), Dpi::BASE);
        assert_eq!(b.editor, r(0, 40, 320, 297));
        assert_eq!(b.bar, Some(r(69, 247, 251, 285)));
        let b = body_layout(input(Look::Paper, 40, true), Dpi::BASE);
        // In the flow: 6 above and below the pill.
        assert_eq!(b.bar, Some(r(69, 253, 251, 291)));
        assert_eq!(b.messages_top, 297 - 50 - 40);
        assert_eq!(b.editor.bottom, b.messages_top);
    }

    #[test]
    fn a_tiny_window_never_turns_a_part_inside_out() {
        let b = body_layout(
            BodyInput {
                height: 60,
                ..input(Look::Hangar, 200, true)
            },
            Dpi::BASE,
        );
        assert_eq!(b.editor.top, 36);
        assert!(b.editor.bottom >= b.editor.top);
        assert!(b.footer.bottom >= b.footer.top);
    }

    #[test]
    fn the_bar_lays_out_its_buttons_and_the_save_state() {
        let l = bar_layout(Look::Hangar, 320, 36, Dpi::BASE);
        assert_eq!(l.buttons[0], (FormatButton::Bold, r(4, 2, 36, 34)));
        assert_eq!(l.buttons[4], (FormatButton::Task, r(140, 2, 172, 34)));
        assert_eq!(l.saved, Some(r(174, 0, 316, 36)));
        assert_eq!(l.button_at(150, 10), Some(FormatButton::Task));
        assert_eq!(l.button_at(37, 10), None);
        let p = bar_layout(Look::Paper, 182, 38, Dpi::BASE);
        assert_eq!(p.buttons[0].1, r(2, 2, 36, 36));
        assert_eq!(p.buttons[4].1, r(146, 2, 180, 36));
        assert_eq!(p.saved, None);
    }

    #[test]
    fn the_buttons_name_their_action_and_ids() {
        assert_eq!(FormatButton::Strike.action(), NoteAction::Strike);
        assert_eq!(FormatButton::Task.label(), Key::FormatTask);
        assert_eq!(FormatButton::from_element_id(3), Some(FormatButton::Strike));
        assert_eq!(FormatButton::from_element_id(0), None);
    }

    #[test]
    fn the_save_state_reads_saved_saving_or_not_saved() {
        assert_eq!(saved_text(SaveState::Saved, false), Key::NotesSaved);
        assert_eq!(saved_text(SaveState::Pending, false), Key::NotesSaving);
        assert_eq!(saved_text(SaveState::Saving, false), Key::NotesSaving);
        assert_eq!(saved_text(SaveState::Failed, false), Key::NotesUnsaved);
        assert_eq!(saved_text(SaveState::Saved, true), Key::NotesUnsaved);
    }

    #[test]
    fn the_status_line_gives_way_at_its_widths() {
        // Wide: everything.
        let all = footer_parts(296, true);
        assert!(all.position && all.selected && all.separator && !all.synced_text);
        assert!(footer_parts(301, false).synced_text);
        assert!(!footer_parts(300, false).synced_text);
        // At most 260 px a selection replaces line and column.
        let p = footer_parts(260, true);
        assert!(!p.position && p.selected && p.separator);
        assert!(footer_parts(261, true).position);
        assert!(footer_parts(260, false).position);
        // At most 170 px without a selection only the length stays.
        let p = footer_parts(170, false);
        assert!(!p.position && !p.selected && !p.separator);
        assert!(footer_parts(171, false).position);
        // With a selection the selection stays.
        let p = footer_parts(150, true);
        assert!(!p.position && p.selected && p.separator);
    }

    const WIDTHS: FooterWidths = FooterWidths {
        position: 60,
        selected: 50,
        chars: 40,
        space: 3,
        synced_text: 80,
    };

    #[test]
    fn the_status_line_puts_the_switch_left_and_the_numbers_right() {
        let rect = r(0, 297, 320, 320);
        let l = footer_layout(rect, false, false, WIDTHS, Dpi::BASE);
        assert_eq!(l.switch, r(6, 299, 28, 318));
        assert_eq!(l.chars, r(268, 297, 308, 320));
        assert_eq!(l.separator, Some(r(259, 303, 260, 314)));
        assert_eq!(l.position, Some(r(191, 297, 251, 320)));
        assert_eq!((l.selected, l.cloud), (None, None));
        // A selection follows the position, a space apart.
        let l = footer_layout(rect, true, false, WIDTHS, Dpi::BASE);
        assert_eq!(l.selected, Some(r(201, 297, 251, 320)));
        assert_eq!(l.position, Some(r(138, 297, 198, 320)));
    }

    #[test]
    fn a_synced_note_shows_its_cloud_and_its_words_where_they_fit() {
        let wide = footer_layout(r(0, 0, 400, 23), false, true, WIDTHS, Dpi::BASE);
        assert_eq!(wide.cloud, Some(r(34, 5, 47, 18)));
        assert_eq!(wide.synced_text, Some(r(52, 0, 132, 23)));
        let narrow = footer_layout(r(0, 0, 320, 23), true, true, WIDTHS, Dpi::BASE);
        assert!(narrow.cloud.is_some() && narrow.synced_text.is_none());
        // The words before the numbers never run into the cloud.
        let tight = footer_layout(
            r(0, 0, 200, 23),
            true,
            true,
            FooterWidths {
                selected: 200,
                ..WIDTHS
            },
            Dpi::BASE,
        );
        assert!(tight.selected.is_some_and(|s| s.left >= 47 + 12));
    }
}
