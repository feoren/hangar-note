//! The pure parts of the native editor (`win::editor`): the text in and out of RichEdit, the
//! sizes of its fonts and lines, where a task box sits, the caret around a box and when the
//! length of a long text is counted. No Windows types, so the rules are tested everywhere.

use hangar_note_core::ui::cursor_stats::{recount_at_once, RECOUNT_AT_ONCE};
use hangar_note_core::ui::markdown_style::{Size, TaskBox};
use hangar_note_core::ui::note_text::{
    editor_text, toggle_line_prefix, LinePrefix, Selection, TextEdit,
};
use hangar_note_core::ui::utf16;

/// The editor's font size in a sticky note, CSS px (`src/styles.css:496`).
pub const FONT_PX: f32 = 14.0;
/// `.cm-scroller { line-height: 1.5 }`.
pub const LINE_HEIGHT: f32 = 1.5;
/// `.cm-content { padding: 8px 14px 16px }`: top, left and right, bottom.
pub const PADDING_TOP: i32 = 8;
pub const PADDING_SIDE: i32 = 14;
pub const PADDING_BOTTOM: i32 = 16;
/// `.cm-task`: a 14 px box with 6 px room after it (`src/styles.css:724-731`).
pub const TASK_BOX: i32 = 14;
pub const TASK_GAP: i32 = 6;
/// Corner radius of the box, the browser's checkbox look at this size.
pub const TASK_RADIUS: i32 = 3;
/// More UTF-16 units than any note that fits the 1 MiB limit can hold (every unit is at least
/// one UTF-8 byte), with room, so typing never stops silently at the control's limit; the
/// "too large" message of the window comes first.
pub const TEXT_LIMIT: usize = 4 * 1024 * 1024;

/// The text as RichEdit holds it: `\r` ends a paragraph, also for `\n` and `\r\n` of the note.
pub fn to_richedit(text: &str) -> Vec<u16> {
    editor_text(text)
        .encode_utf16()
        .map(|u| {
            if u == u16::from(b'\n') {
                u16::from(b'\r')
            } else {
                u
            }
        })
        .collect()
}

/// The text RichEdit holds, as the note keeps it: LF line ends. RichEdit's `\r` and the soft
/// break U+000B (which Shift+Enter would insert without the editor's handling) both become `\n`;
/// a lone surrogate (never typed, but possible in a damaged paste) becomes U+FFFD.
pub fn from_richedit(units: &[u16]) -> String {
    let mapped = units.iter().map(|&u| {
        if u == u16::from(b'\r') || u == 0x0b {
            u16::from(b'\n')
        } else {
            u
        }
    });
    char::decode_utf16(mapped)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// The font size in points that RichEdit needs to draw `css_px` at `window_dpi`, when it converts
/// points with `control_dpi` (the DPI its device context reports).
pub fn points(css_px: f32, window_dpi: u32, control_dpi: u32) -> f32 {
    let control = control_dpi.max(1) as f32;
    css_px * 72.0 / 96.0 * window_dpi as f32 / control
}

/// The size of a run in CSS px.
pub fn run_px(size: Size) -> f32 {
    FONT_PX * size.scale()
}

/// RichEdit's "multiple" line spacing (`tomLineSpaceMultiple`, in lines) that gives CSS's
/// `line-height: 1.5`: CSS multiplies the font size, RichEdit the font's natural line height
/// (`tmHeight + tmExternalLeading` of the face at that size). The same factor fits every size of
/// one face, so headings keep 1.5 of their own size.
pub fn line_spacing(font_px: f32, natural_px: f32) -> f32 {
    if natural_px <= 0.0 {
        return 1.0;
    }
    (LINE_HEIGHT * font_px / natural_px).max(1.0)
}

/// A rectangle in device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// Where a task's box is drawn and where a click hits it, in device pixels. `start_x` is the left
/// of the box's first character, `end_x` the left of the character after the marker (the
/// marker's right edge), `line_top` and `line_height` the line it stands on, `size` the box side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxPlace {
    /// The box itself.
    pub square: Rect,
    /// The whole marker, which the box covers: a click anywhere on it toggles.
    pub hit: Rect,
}

pub fn box_place(start_x: i32, end_x: i32, line_top: i32, line_height: i32, size: i32) -> BoxPlace {
    let top = line_top + (line_height - size) / 2;
    let square = Rect {
        left: start_x,
        top,
        right: start_x + size,
        bottom: top + size,
    };
    let hit = Rect {
        left: start_x,
        top: line_top,
        right: end_x.max(square.right),
        bottom: line_top + line_height,
    };
    BoxPlace { square, hit }
}

/// Where a collapsed caret that landed at `pos` (coming from `previous`) belongs: never inside a
/// box, whose characters are drawn over. Moving right it goes past the box, moving left to its
/// start, as CodeMirror treats a replaced range as one unit.
/// `None` when it may stay.
pub fn caret_outside_boxes(tasks: &[TaskBox], previous: usize, pos: usize) -> Option<usize> {
    let task = tasks.iter().find(|t| t.from < pos && pos < t.to)?;
    Some(if previous < pos { task.to } else { task.from })
}

/// The text's length as the status line shows it, counted at once for short texts and after a
/// pause for long ones (`cursorReporter` in `src/editor.ts`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LengthCount {
    /// The text version the count belongs to, and the count.
    counted: Option<(u64, usize)>,
}

/// What [`LengthCount::request`] asks of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LengthNeed {
    /// The count for this version is known.
    Known(usize),
    /// Count now (short text, a new text, or the pause is over), then [`LengthCount::store`].
    CountNow,
    /// Show this older count and count again once typing pauses for the delay.
    Later(usize),
}

impl LengthCount {
    pub fn request(&self, version: u64, units: usize, now: bool) -> LengthNeed {
        match self.counted {
            Some((v, length)) if v == version => LengthNeed::Known(length),
            None => LengthNeed::CountNow,
            Some(_) if recount_at_once(units, now) => LengthNeed::CountNow,
            Some((_, length)) => LengthNeed::Later(length),
        }
    }

    pub fn store(&mut self, version: u64, length: usize) {
        self.counted = Some((version, length));
    }

    /// Forgets the count, for a new text.
    pub fn reset(&mut self) {
        self.counted = None;
    }
}

/// The bullet and checklist toggles on the lines of the selection `from..to` (`applyFormat` in
/// `src/editor.ts`): the lines get or lose the prefix, the cursor goes to the end of the last one.
pub fn line_prefix_edit(text: &str, from: usize, to: usize, kind: LinePrefix) -> TextEdit {
    let first_byte = utf16::byte_at(text, from.min(to));
    let last_byte = utf16::byte_at(text, from.max(to));
    let start = text[..first_byte].rfind('\n').map_or(0, |i| i + 1);
    let end = text[last_byte..]
        .find('\n')
        .map_or(text.len(), |i| last_byte + i);
    let lines: Vec<&str> = text[start..end].split('\n').collect();
    let next = toggle_line_prefix(&lines, kind).join("\n");
    let from = utf16::len(&text[..start]);
    let head = from + utf16::len(&next);
    TextEdit {
        from,
        to: from + utf16::len(&text[start..end]),
        insert: next,
        selection: Selection { anchor: head, head },
    }
}

/// Texts longer than this many UTF-16 units are restyled after typing pauses instead of on every
/// keystroke; the same bound as the recount of their length.
pub const RESTYLE_AT_ONCE: usize = RECOUNT_AT_ONCE * 4;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_goes_in_with_cr_and_out_with_lf() {
        let units = to_richedit("a\nb\r\nc\rd");
        assert_eq!(String::from_utf16_lossy(&units), "a\rb\rc\rd");
        assert_eq!(from_richedit(&units), "a\nb\nc\nd");
        let soft = [u16::from(b'x'), 0x0b, u16::from(b'y')];
        assert_eq!(from_richedit(&soft), "x\ny");
        let emoji: Vec<u16> = "Grüße \u{1f44d}".encode_utf16().collect();
        assert_eq!(from_richedit(&emoji), "Grüße \u{1f44d}");
        assert_eq!(from_richedit(&[0xd800, u16::from(b'a')]), "\u{fffd}a");
    }

    #[test]
    fn points_follow_both_dpis() {
        assert_eq!(points(14.0, 96, 96), 10.5);
        assert_eq!(points(14.0, 144, 96), 15.75);
        // A control that already counts with the monitor's DPI needs no extra factor.
        assert_eq!(points(14.0, 144, 144), 10.5);
        assert_eq!(run_px(Size::Largest), 14.0 * 1.3);
    }

    #[test]
    fn spacing_turns_the_natural_line_into_one_and_a_half_sizes() {
        // Segoe UI at 14 px: about 19 px natural line height, 21 px wanted.
        assert!((line_spacing(14.0, 19.0) - 21.0 / 19.0).abs() < 1e-6);
        // Never tighter than single spacing, never a division by zero.
        assert_eq!(line_spacing(14.0, 40.0), 1.0);
        assert_eq!(line_spacing(14.0, 0.0), 1.0);
    }

    #[test]
    fn the_box_is_centered_on_its_line_and_the_marker_is_hit() {
        let place = box_place(20, 42, 100, 21, 14);
        assert_eq!(
            place.square,
            Rect {
                left: 20,
                top: 103,
                right: 34,
                bottom: 117
            }
        );
        assert!(place.hit.contains(41, 100) && place.hit.contains(20, 120));
        assert!(!place.hit.contains(42, 110) && !place.hit.contains(19, 110));
        // A marker narrower than the box is hit over the whole box.
        assert_eq!(box_place(20, 30, 0, 21, 14).hit.right, 34);
    }

    fn task(from: usize, to: usize) -> TaskBox {
        TaskBox {
            from,
            to,
            mark: to - 2,
            checked: false,
        }
    }

    #[test]
    fn the_caret_never_rests_inside_a_box() {
        let tasks = [task(0, 5), task(12, 17)];
        // Moving right into the box: past it.
        assert_eq!(caret_outside_boxes(&tasks, 0, 1), Some(5));
        assert_eq!(caret_outside_boxes(&tasks, 11, 13), Some(17));
        // Moving left into it: to its start.
        assert_eq!(caret_outside_boxes(&tasks, 5, 4), Some(0));
        // At an edge or outside, it stays.
        assert_eq!(caret_outside_boxes(&tasks, 3, 5), None);
        assert_eq!(caret_outside_boxes(&tasks, 7, 0), None);
        assert_eq!(caret_outside_boxes(&tasks, 7, 9), None);
        // A click into the middle from far away: to the start.
        assert_eq!(caret_outside_boxes(&tasks, 40, 14), Some(12));
    }

    #[test]
    fn line_prefixes_toggle_on_the_selected_lines() {
        let edit = line_prefix_edit("a\nMilch\nBrot\nz", 3, 9, LinePrefix::Task);
        assert_eq!((edit.from, edit.to), (2, 12));
        assert_eq!(edit.insert, "- [ ] Milch\n- [ ] Brot");
        assert_eq!(edit.selection.head, 2 + 22);
        let edit = line_prefix_edit("- \u{1f44d}", 0, 0, LinePrefix::Bullet);
        assert_eq!((edit.insert.as_str(), edit.to), ("\u{1f44d}", 4));
    }

    #[test]
    fn long_texts_are_counted_after_a_pause() {
        let mut count = LengthCount::default();
        assert_eq!(count.request(1, 10, false), LengthNeed::CountNow);
        count.store(1, 10);
        assert_eq!(count.request(1, 10, false), LengthNeed::Known(10));
        assert_eq!(count.request(2, 11, false), LengthNeed::CountNow);
        let long = RECOUNT_AT_ONCE + 1;
        count.store(2, long);
        assert_eq!(count.request(3, long + 1, false), LengthNeed::Later(long));
        assert_eq!(count.request(3, long + 1, true), LengthNeed::CountNow);
        count.reset();
        assert_eq!(count.request(3, long + 1, false), LengthNeed::CountNow);
    }
}
