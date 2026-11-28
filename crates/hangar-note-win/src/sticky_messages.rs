//! The message area of a sticky note (`win::sticky`): which messages show, in which order, with
//! which buttons and roles, and where their parts go. The native counterpart of the messages of
//! `src/NoteWindow.tsx` (`:666-775`), which stand one under the other between the text and the
//! formatting bar, each in its own box; the sentences of save errors come from `ui::errors`.
//!
//! The notes area's toasts follow `ui::notices` (one slot per kind, ranked, infos time out); a
//! sticky note does not: what it says lasts until it is resolved, and several things can be true
//! at once (read only and a note deleted outside), so they stack as in the Tauri app.

use hangar_note_core::i18n::{Key, Translator};
use hangar_note_core::ui::errors::{error_message, ErrorContext};

use crate::dpi::Dpi;
use crate::editor_view::Rect;

/// `.note-message { padding: 8px 14px }`.
pub const PAD_X: i32 = 14;
pub const PAD_Y: i32 = 8;
/// `.note-message { font-size: 12.5px }`.
pub const FONT_PX: f32 = 12.5;
/// `.secondary-button`: at least 32 px high, `padding: 0 12px` inside a 1 px border.
pub const BUTTON_HEIGHT: i32 = 32;
pub const BUTTON_PAD_X: i32 = 12;
/// `.note-stuck { gap: 6px 12px }` and `.note-stuck p { flex: 1 1 200px }`.
pub const GAP_X: i32 = 12;
pub const GAP_Y: i32 = 6;
pub const TEXT_BASIS: i32 = 200;

/// A save refused because the file was changed outside: "changed" offers to reload or copy,
/// "confirm" asks before the reload drops the typed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conflict {
    Changed,
    Confirm,
}

/// The outcome of "Copy as Markdown", said under the buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    Done,
    Failed,
}

/// What is true of a sticky note right now, as far as its messages go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MessageState {
    /// The note could not be read; the window has nothing to edit.
    pub load_failed: bool,
    /// Another writer holds the notes, or the lock failed.
    pub read_only: bool,
    /// The sentence of the last failed save ([`save_error_text`]); `None` once a save worked.
    pub save_error: Option<Key>,
    /// The text is over the 1 MiB a note may have.
    pub too_large: bool,
    /// The note was deleted outside; its text is still here.
    pub gone: bool,
    pub conflict: Option<Conflict>,
    /// A close found the text unsaved; a second close within 10 s closes anyway.
    pub stuck: bool,
    pub copied: Option<Copied>,
}

/// The sentence for a failed save with the error `code`: a storage failure names its cause
/// ("The disk is full"), anything else says the text is not saved.
pub fn save_error_text(code: &str) -> Key {
    error_message(code, ErrorContext::Save).map_or(Key::NoteSaveFailed, |message| message.key)
}

/// Which message a box is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MessageKind {
    LoadFailed,
    ReadOnly,
    SaveError,
    Gone,
    Conflict,
    Stuck,
}

impl MessageKind {
    /// The UI Automation element id of the message's sentence, unique in the window.
    pub fn element_id(self) -> u32 {
        100 + self as u32
    }

    pub fn automation_id(self) -> &'static str {
        match self {
            MessageKind::LoadFailed => "sticky.message.loadFailed",
            MessageKind::ReadOnly => "sticky.message.readOnly",
            MessageKind::SaveError => "sticky.message.saveError",
            MessageKind::Gone => "sticky.message.deletedOutside",
            MessageKind::Conflict => "sticky.message.conflict",
            MessageKind::Stuck => "sticky.message.closeUnsaved",
        }
    }
}

/// How a screen reader hears a message: politely after what it reads (`role="status"`), or at
/// once (`role="alert"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Status,
    Alert,
}

/// A button of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MessageAction {
    CopyMarkdown,
    /// "Reload": asks first, the typed text would go.
    Reload,
    /// "Discard and reload".
    ConfirmReload,
    CancelReload,
}

impl MessageAction {
    pub fn label(self) -> Key {
        match self {
            MessageAction::CopyMarkdown => Key::NotesCopyMarkdown,
            MessageAction::Reload => Key::NotesReloadNote,
            MessageAction::ConfirmReload => Key::NotesReloadConfirm,
            MessageAction::CancelReload => Key::NotesReloadCancel,
        }
    }

    pub fn automation_id(self) -> &'static str {
        match self {
            MessageAction::CopyMarkdown => "sticky.message.copy",
            MessageAction::Reload => "sticky.message.reload",
            MessageAction::ConfirmReload => "sticky.message.reloadConfirm",
            MessageAction::CancelReload => "sticky.message.reloadCancel",
        }
    }
}

/// The UI Automation element id of the `index`th message button of the window.
pub fn button_element_id(index: usize) -> u32 {
    200 + index as u32
}

/// The UI Automation element id of the copy outcome line.
pub const COPIED_ELEMENT_ID: u32 = 199;

/// One message box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub kind: MessageKind,
    pub text: Key,
    pub role: Role,
    /// Drawn on the head tone (`.note-error`), the way problems are marked.
    pub tinted: bool,
    pub actions: Vec<MessageAction>,
    /// The outcome of the last copy, under the buttons.
    pub copied: Option<Key>,
}

/// The messages in the order the Tauri app shows them: the load failure, read only, a save error
/// (while no conflict and no refused close say more), a note deleted outside, a conflict, a
/// refused close. Only one of the last three shows at a time, so the copy outcome belongs to it.
pub fn messages(s: &MessageState) -> Vec<Message> {
    let copied = s.copied.map(|c| match c {
        Copied::Done => Key::NotesCopied,
        Copied::Failed => Key::NotesCopyFailed,
    });
    let plain = |kind, text, role, tinted| Message {
        kind,
        text,
        role,
        tinted,
        actions: Vec::new(),
        copied: None,
    };
    let mut out = Vec::new();
    if s.load_failed {
        out.push(plain(
            MessageKind::LoadFailed,
            Key::NoteLoadFailed,
            Role::Status,
            false,
        ));
    }
    if s.read_only {
        out.push(plain(
            MessageKind::ReadOnly,
            Key::NoteReadOnly,
            Role::Status,
            true,
        ));
    }
    let save_error = s.too_large || s.save_error.is_some();
    if save_error && !s.stuck && s.conflict.is_none() {
        let text = if s.too_large {
            Key::NoteTooLarge
        } else {
            s.save_error.unwrap_or(Key::NoteSaveFailed)
        };
        out.push(plain(MessageKind::SaveError, text, Role::Status, true));
    }
    if s.gone && !s.stuck {
        out.push(Message {
            actions: vec![MessageAction::CopyMarkdown],
            copied,
            ..plain(
                MessageKind::Gone,
                Key::NoteDeletedOutside,
                Role::Status,
                false,
            )
        });
    }
    if let (Some(conflict), false, false) = (s.conflict, s.stuck, s.gone) {
        let (text, actions) = match conflict {
            Conflict::Changed => (
                Key::ErrorChanged,
                vec![MessageAction::Reload, MessageAction::CopyMarkdown],
            ),
            Conflict::Confirm => (
                Key::NotesReloadDiscards,
                vec![MessageAction::ConfirmReload, MessageAction::CancelReload],
            ),
        };
        out.push(Message {
            actions,
            copied,
            ..plain(MessageKind::Conflict, text, Role::Alert, true)
        });
    }
    if s.stuck {
        out.push(Message {
            actions: vec![MessageAction::CopyMarkdown],
            copied,
            ..plain(MessageKind::Stuck, Key::NoteCloseUnsaved, Role::Alert, true)
        });
    }
    out
}

/// The buttons of all messages from the top, the order Tab walks them.
pub fn all_actions(list: &[Message]) -> Vec<MessageAction> {
    list.iter()
        .flat_map(|m| m.actions.iter().copied())
        .collect()
}

/// What the layout needs to know of the text: its height wrapped at a width, and its width on one
/// line, both in device pixels in the message font.
pub trait Measure {
    fn height(&self, text: &str, width: i32) -> i32;
    fn width(&self, text: &str) -> i32;
}

/// Where one message box and its parts go, in client device pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageBox {
    pub kind: MessageKind,
    pub rect: Rect,
    pub text: Rect,
    pub buttons: Vec<(MessageAction, Rect)>,
    pub copied: Option<Rect>,
}

/// A flex item of a box: the sentence and the copy line grow from 200 px, a button keeps its
/// width.
#[derive(Debug, Clone, Copy)]
struct Item {
    basis: i32,
    grows: bool,
}

/// Lays `items` out in rows as `flex-wrap: wrap` with `align-items: center` does, inside
/// `left..left + width` from `top`; `height(index, width)` gives an item's height at the width
/// its row gives it. Returns each item's rectangle and the bottom of the last row.
fn flex_rows(
    items: &[Item],
    left: i32,
    width: i32,
    top: i32,
    gap: (i32, i32),
    height: &dyn Fn(usize, i32) -> i32,
) -> (Vec<Rect>, i32) {
    let (gap_x, gap_y) = gap;
    let mut rects = Vec::with_capacity(items.len());
    let mut y = top;
    let mut start = 0;
    while start < items.len() {
        // As many items as fit with their basis, at least one.
        let mut end = start + 1;
        let mut used = items[start].basis;
        while end < items.len() && used + gap_x + items[end].basis <= width {
            used += gap_x + items[end].basis;
            end += 1;
        }
        let row = &items[start..end];
        let growers = row.iter().filter(|i| i.grows).count() as i32;
        let free = (width - used).max(0);
        let widths: Vec<i32> = row
            .iter()
            .map(|i| {
                let grown = if i.grows && growers > 0 {
                    i.basis + free / growers
                } else {
                    i.basis
                };
                // An item alone on a row narrower than its basis shrinks to the row.
                grown.min(width)
            })
            .collect();
        let heights: Vec<i32> = widths
            .iter()
            .enumerate()
            .map(|(k, &w)| height(start + k, w))
            .collect();
        let row_height = heights.iter().copied().max().unwrap_or(0);
        let mut x = left;
        for (&w, &h) in widths.iter().zip(&heights) {
            let item_top = y + (row_height - h) / 2;
            rects.push(Rect {
                left: x,
                top: item_top,
                right: x + w,
                bottom: item_top + h,
            });
            x += w + gap_x;
        }
        y += row_height;
        start = end;
        if start < items.len() {
            y += gap_y;
        }
    }
    (rects, y)
}

/// Lays the messages out one under the other from `top` across a window `width` device pixels
/// wide; `t` gives the texts, `measure` their size in the message font.
pub fn layout_messages(
    list: &[Message],
    t: Translator,
    measure: &dyn Measure,
    width: i32,
    top: i32,
    dpi: Dpi,
) -> Vec<MessageBox> {
    let px = |v: i32| dpi.px(v);
    let inner_left = px(PAD_X);
    let inner_width = (width - 2 * px(PAD_X)).max(1);
    let button_height = px(BUTTON_HEIGHT);
    let mut y = top;
    let mut boxes = Vec::with_capacity(list.len());
    for message in list {
        let with_buttons = !message.actions.is_empty();
        // Without buttons the sentence takes the whole width; with them it is a flex item that
        // grows from 200 px, as `.note-stuck p` is.
        let mut items = vec![Item {
            basis: if with_buttons {
                px(TEXT_BASIS)
            } else {
                inner_width
            },
            grows: with_buttons,
        }];
        let mut words: Vec<Option<&str>> = vec![Some(t.t(message.text))];
        for action in &message.actions {
            let label = t.t(action.label());
            items.push(Item {
                basis: measure.width(label) + 2 * px(BUTTON_PAD_X) + 2 * dpi.line(1),
                grows: false,
            });
            words.push(None);
        }
        if let Some(key) = message.copied {
            items.push(Item {
                basis: px(TEXT_BASIS),
                grows: true,
            });
            words.push(Some(t.t(key)));
        }
        let height = |index: usize, w: i32| match words.get(index).copied().flatten() {
            Some(text) => measure.height(text, w.max(1)),
            None => button_height,
        };
        let (rects, bottom) = flex_rows(
            &items,
            inner_left,
            inner_width,
            y + px(PAD_Y),
            (px(GAP_X), px(GAP_Y)),
            &height,
        );
        let rect = Rect {
            left: 0,
            top: y,
            right: width,
            bottom: bottom + px(PAD_Y),
        };
        let buttons = message
            .actions
            .iter()
            .copied()
            .zip(rects.iter().skip(1).copied())
            .collect();
        boxes.push(MessageBox {
            kind: message.kind,
            rect,
            text: rects[0],
            buttons,
            copied: message.copied.and_then(|_| rects.last().copied()),
        });
        y = rect.bottom;
    }
    boxes
}

/// The height all boxes take together.
pub fn messages_height(boxes: &[MessageBox]) -> i32 {
    match (boxes.first(), boxes.last()) {
        (Some(first), Some(last)) => last.rect.bottom - first.rect.top,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hangar_note_core::i18n::Language;

    /// Every character 6 px wide, lines 16 px high, wrapped at whole words.
    struct Fixed;

    impl Measure for Fixed {
        fn height(&self, text: &str, width: i32) -> i32 {
            let per_line = (width / 6).max(1) as usize;
            let mut lines = 1;
            let mut used = 0;
            for word in text.split(' ') {
                let len = word.chars().count();
                if used > 0 && used + 1 + len > per_line {
                    lines += 1;
                    used = len;
                } else {
                    used += usize::from(used > 0) + len;
                }
            }
            lines * 16
        }

        fn width(&self, text: &str) -> i32 {
            text.chars().count() as i32 * 6
        }
    }

    fn kinds(s: &MessageState) -> Vec<MessageKind> {
        messages(s).iter().map(|m| m.kind).collect()
    }

    #[test]
    fn nothing_to_say_shows_nothing() {
        assert!(messages(&MessageState::default()).is_empty());
    }

    #[test]
    fn the_messages_stack_in_the_order_of_the_tauri_app() {
        use MessageKind::*;
        let all = MessageState {
            load_failed: true,
            read_only: true,
            save_error: Some(Key::StorageDiskFull),
            gone: true,
            ..MessageState::default()
        };
        assert_eq!(kinds(&all), [LoadFailed, ReadOnly, SaveError, Gone]);
        let conflict = MessageState {
            save_error: Some(Key::NoteSaveFailed),
            conflict: Some(super::Conflict::Changed),
            ..MessageState::default()
        };
        // The conflict says more than the failed save behind it.
        assert_eq!(kinds(&conflict), [Conflict]);
        // A note deleted outside comes before a conflict, which then waits.
        let gone = MessageState {
            gone: true,
            ..conflict
        };
        assert_eq!(kinds(&gone), [Gone]);
        // A refused close says it all: no save error, no note gone, no conflict besides.
        let stuck = MessageState {
            stuck: true,
            too_large: true,
            read_only: true,
            ..gone
        };
        assert_eq!(kinds(&stuck), [ReadOnly, Stuck]);
    }

    #[test]
    fn every_message_has_its_sentence_role_and_buttons() {
        use MessageAction::*;
        let read_only = &messages(&MessageState {
            read_only: true,
            ..MessageState::default()
        })[0];
        assert_eq!(
            (read_only.text, read_only.role, read_only.tinted),
            (Key::NoteReadOnly, Role::Status, true)
        );
        assert!(read_only.actions.is_empty());
        let large = &messages(&MessageState {
            too_large: true,
            save_error: Some(Key::StorageDiskFull),
            ..MessageState::default()
        })[0];
        assert_eq!(large.text, Key::NoteTooLarge);
        let full = &messages(&MessageState {
            save_error: Some(save_error_text("disk-full")),
            ..MessageState::default()
        })[0];
        assert_eq!((full.text, full.role), (Key::StorageDiskFull, Role::Status));
        let gone = &messages(&MessageState {
            gone: true,
            copied: Some(Copied::Done),
            ..MessageState::default()
        })[0];
        assert_eq!(
            (gone.text, gone.role, gone.tinted),
            (Key::NoteDeletedOutside, Role::Status, false)
        );
        assert_eq!(gone.actions, [CopyMarkdown]);
        assert_eq!(gone.copied, Some(Key::NotesCopied));
        let changed = &messages(&MessageState {
            conflict: Some(Conflict::Changed),
            ..MessageState::default()
        })[0];
        assert_eq!(
            (changed.text, changed.role),
            (Key::ErrorChanged, Role::Alert)
        );
        assert_eq!(changed.actions, [Reload, CopyMarkdown]);
        let confirm = &messages(&MessageState {
            conflict: Some(Conflict::Confirm),
            copied: Some(Copied::Failed),
            ..MessageState::default()
        })[0];
        assert_eq!(confirm.text, Key::NotesReloadDiscards);
        assert_eq!(confirm.actions, [ConfirmReload, CancelReload]);
        assert_eq!(confirm.copied, Some(Key::NotesCopyFailed));
        let stuck = &messages(&MessageState {
            stuck: true,
            ..MessageState::default()
        })[0];
        assert_eq!(
            (stuck.text, stuck.role),
            (Key::NoteCloseUnsaved, Role::Alert)
        );
        assert_eq!(stuck.actions, [CopyMarkdown]);
        let failed = &messages(&MessageState {
            load_failed: true,
            ..MessageState::default()
        })[0];
        assert_eq!((failed.text, failed.tinted), (Key::NoteLoadFailed, false));
    }

    #[test]
    fn save_errors_name_their_cause_and_fall_back_to_not_saved() {
        assert_eq!(save_error_text("disk-full"), Key::StorageDiskFull);
        assert_eq!(save_error_text("denied"), Key::StorageDenied);
        assert_eq!(save_error_text("io"), Key::StorageIo);
        assert_eq!(save_error_text("something new"), Key::NoteSaveFailed);
        assert_eq!(save_error_text(""), Key::NoteSaveFailed);
        // "read-only" has its own message.
        assert_eq!(save_error_text("read-only"), Key::NoteSaveFailed);
    }

    #[test]
    fn the_buttons_of_all_messages_line_up_for_tab() {
        let list = messages(&MessageState {
            read_only: true,
            conflict: Some(Conflict::Changed),
            ..MessageState::default()
        });
        assert_eq!(
            all_actions(&list),
            [MessageAction::Reload, MessageAction::CopyMarkdown]
        );
        assert_eq!(button_element_id(1), 201);
        assert_ne!(MessageKind::Gone.element_id(), COPIED_ELEMENT_ID);
    }

    #[test]
    fn a_plain_message_takes_the_width_and_wraps() {
        let t = Translator::new(Language::En);
        let list = messages(&MessageState {
            read_only: true,
            ..MessageState::default()
        });
        let boxes = layout_messages(&list, t, &Fixed, 300, 100, Dpi::BASE);
        let b = &boxes[0];
        assert_eq!(b.rect.top, 100);
        assert_eq!((b.text.left, b.text.right), (14, 286));
        // "Read only: the notes cannot be written just now." is 48 characters, 45 fit in 272 px:
        // two lines.
        assert_eq!(b.text.bottom - b.text.top, 32);
        assert_eq!(b.rect.bottom, 100 + 8 + 32 + 8);
        assert!(b.buttons.is_empty() && b.copied.is_none());
        assert_eq!(messages_height(&boxes), 48);
    }

    #[test]
    fn buttons_go_under_a_sentence_in_a_narrow_note_and_beside_it_in_a_wide_one() {
        let t = Translator::new(Language::En);
        let list = messages(&MessageState {
            gone: true,
            copied: Some(Copied::Done),
            ..MessageState::default()
        });
        // 320 px: 292 inside; 200 for the sentence plus 12 and the button ("Copy as Markdown",
        // 16 characters: 96 + 24 + 2 = 122 px) do not fit, so the button wraps and the sentence
        // grows to the row.
        let narrow = layout_messages(&list, t, &Fixed, 320, 0, Dpi::BASE);
        let b = &narrow[0];
        assert_eq!((b.text.left, b.text.right), (14, 306));
        let (action, button) = b.buttons[0];
        assert_eq!(action, MessageAction::CopyMarkdown);
        assert_eq!((button.left, button.right), (14, 14 + 122));
        assert_eq!(button.top, b.text.bottom + 6);
        assert_eq!(button.bottom - button.top, 32);
        // The copy line ("Copied as Markdown.") needs its 200 px and goes to a row of its own.
        let copied = b.copied.expect("a copy line");
        assert_eq!((copied.left, copied.right), (14, 306));
        assert_eq!(copied.top, button.bottom + 6);
        // 480 px: 452 inside, room for the sentence and the button on one row, the sentence
        // grows to the button; the copy line goes to the next row.
        let wide = layout_messages(&list, t, &Fixed, 480, 0, Dpi::BASE);
        let b = &wide[0];
        let (_, button) = b.buttons[0];
        assert_eq!(button.left, b.text.right + 12);
        assert_eq!(button.right, 14 + 452);
        assert_eq!(b.text.right - b.text.left, 452 - 12 - 122);
        let copied = b.copied.expect("a copy line");
        assert_eq!((copied.left, copied.right), (14, 466));
        assert!(copied.top > button.bottom);
        // 600 px: all three fit on one row, the two texts share what is left.
        let widest = layout_messages(&list, t, &Fixed, 600, 0, Dpi::BASE);
        let b = &widest[0];
        let copied = b.copied.expect("a copy line");
        assert_eq!(copied.left, b.buttons[0].1.right + 12);
        assert_eq!(copied.right, 586);
        assert_eq!(b.text.right - b.text.left, 213);
    }

    #[test]
    fn boxes_follow_each_other_and_scale() {
        let t = Translator::new(Language::De);
        let list = messages(&MessageState {
            read_only: true,
            stuck: true,
            ..MessageState::default()
        });
        let boxes = layout_messages(&list, t, &Fixed, 480, 50, Dpi::new(144));
        assert_eq!(boxes.len(), 2);
        assert_eq!(boxes[1].rect.top, boxes[0].rect.bottom);
        assert_eq!(boxes[0].text.left, 21);
        let (_, button) = boxes[1].buttons[0];
        assert_eq!(button.bottom - button.top, 48);
        assert_eq!(
            messages_height(&boxes),
            boxes[1].rect.bottom - boxes[0].rect.top
        );
    }
}
