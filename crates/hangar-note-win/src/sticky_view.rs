//! The pure parts of the sticky note window (`win::sticky`): where the head's parts go, which
//! part of the window a point is (resize edge, drag area, button), the order the keyboard walks,
//! the conversion of window places between device pixels and the logical pixels `meta.json`
//! keeps, which notice the window shows, and what a close does. No Windows types, so every rule
//! is tested everywhere.

use hangar_note_core::bounds::Area;
use hangar_note_core::i18n::Key;
use hangar_note_core::meta::Bounds;
use hangar_note_core::settings::Look;
use hangar_note_core::ui::leave_anyway::LeaveAnyway;
use hangar_note_core::ui::note_file::discard_on_close;
use hangar_note_core::ui::titles::next_auto_title;

use crate::dpi::{Dpi, BASE_DPI};
pub use crate::editor_view::Rect;

/// `.note-head`: 36 px in the head tone (`src/styles.css:501-517`).
pub const HEAD_HEIGHT: i32 = 36;
/// `.icon-button`: 32 × 32 px.
pub const BUTTON: i32 = 32;
/// The gap between the head's parts.
pub const HEAD_GAP: i32 = 2;
/// Hangar look: `padding: 0 2px 0 12px` (`src/styles.css:3925-3929`).
pub const HANGAR_PAD_LEFT: i32 = 12;
pub const HANGAR_PAD_RIGHT: i32 = 2;
/// Paper look: `padding: 2px 4px`.
pub const PAPER_PAD: i32 = 4;
/// `.note-head-progress { padding: 0 4px }` on each side of its digits.
pub const PROGRESS_PAD: i32 = 4;
/// How far into the window the resize edges reach. The window has no frame of its own, so the
/// edges lie inside it, over the head and the editor.
pub const RESIZE_EDGE: i32 = 6;
/// A corner grips this far along each side, so a corner is easy to hit.
pub const RESIZE_CORNER: i32 = 14;

/// The head's buttons, in keyboard order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeadButton {
    /// "+": a new sticky note in the same scope.
    New,
    /// The close button; the menu ("…", M1c) will come before it.
    Close,
}

impl HeadButton {
    pub const ALL: [HeadButton; 2] = [HeadButton::New, HeadButton::Close];

    /// The button's name for people and screen readers.
    pub fn label(self) -> Key {
        match self {
            HeadButton::New => Key::NoteNew,
            HeadButton::Close => Key::NoteClose,
        }
    }

    /// Stable across languages, for UI Automation tools and tests.
    pub fn automation_id(self) -> &'static str {
        match self {
            HeadButton::New => "sticky.new",
            HeadButton::Close => "sticky.close",
        }
    }

    /// The UI Automation element id, unique in the window and never 0.
    pub fn element_id(self) -> u32 {
        match self {
            HeadButton::New => 1,
            HeadButton::Close => 2,
        }
    }

    pub fn from_element_id(id: u32) -> Option<HeadButton> {
        HeadButton::ALL.into_iter().find(|b| b.element_id() == id)
    }
}

/// Where the head's parts are, in client device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadLayout {
    pub head: Rect,
    /// The title, Hangar look only.
    pub title: Option<Rect>,
    /// The checklist progress, Hangar look only and only with tasks.
    pub progress: Option<Rect>,
    pub new: Rect,
    /// Kept free for the Drive sign (M1c); `None` while Drive is absent.
    pub drive: Option<Rect>,
    /// Kept free for the menu button "…" (M1c).
    pub menu: Option<Rect>,
    pub close: Rect,
}

impl HeadLayout {
    pub fn button(&self, button: HeadButton) -> Rect {
        match button {
            HeadButton::New => self.new,
            HeadButton::Close => self.close,
        }
    }

    /// The button under a client point.
    pub fn button_at(&self, x: i32, y: i32) -> Option<HeadButton> {
        HeadButton::ALL
            .into_iter()
            .find(|&b| self.button(b).contains(x, y))
    }
}

/// What the head shows besides its fixed buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadParts {
    pub look: Look,
    /// The width of the progress digits in device pixels, 0 without tasks.
    pub progress_width: i32,
    /// Keep room for the menu button.
    pub menu: bool,
    /// Keep room for the Drive sign.
    pub drive: bool,
}

/// Lays the head out for a client area `width` device pixels wide. Hangar look: title, progress,
/// +, Drive, …, close; Paper look: +, a fill, Drive, …, close (`src/NoteWindow.tsx:539-587`).
pub fn head_layout(width: i32, dpi: Dpi, parts: HeadParts) -> HeadLayout {
    let px = |v: i32| dpi.px(v);
    let height = px(HEAD_HEIGHT);
    let size = px(BUTTON);
    let gap = px(HEAD_GAP);
    let top = (height - size) / 2;
    let slot = |right: i32| Rect {
        left: right - size,
        top,
        right,
        bottom: top + size,
    };
    let head = Rect {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    let (pad_left, pad_right) = match parts.look {
        Look::Hangar => (px(HANGAR_PAD_LEFT), px(HANGAR_PAD_RIGHT)),
        Look::Paper => (px(PAPER_PAD), px(PAPER_PAD)),
    };
    // From the right edge inwards.
    let close = slot(width - pad_right);
    let mut right = close.left - gap;
    let menu = parts.menu.then(|| {
        let r = slot(right);
        right = r.left - gap;
        r
    });
    let drive = parts.drive.then(|| {
        let r = slot(right);
        right = r.left - gap;
        r
    });
    match parts.look {
        Look::Paper => HeadLayout {
            head,
            title: None,
            progress: None,
            new: slot(pad_left + size),
            drive,
            menu,
            close,
        },
        Look::Hangar => {
            let new = slot(right);
            right = new.left - gap;
            let progress = (parts.progress_width > 0).then(|| {
                let w = parts.progress_width + 2 * px(PROGRESS_PAD);
                let r = Rect {
                    left: (right - w).max(pad_left),
                    top: 0,
                    right,
                    bottom: height,
                };
                right = r.left - gap;
                r
            });
            let title = Rect {
                left: pad_left,
                top: 0,
                right: right.max(pad_left),
                bottom: height,
            };
            HeadLayout {
                head,
                title: Some(title),
                progress,
                new,
                drive,
                menu,
                close,
            }
        }
    }
}

/// A resize edge of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// What a point of the window is to the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// Resizes the window.
    Edge(Edge),
    /// The head outside its buttons: drags the window.
    Caption,
    /// A head button.
    Button(HeadButton),
    /// The editor or the notice: the content.
    Client,
}

/// The part of a `width` × `height` window (device pixels, client coordinates) at `x`, `y`.
/// `resizable` is false while the window is minimized. The edges come first, so a corner stays
/// grippable even under the close button.
pub fn hit_test(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    dpi: Dpi,
    layout: &HeadLayout,
    resizable: bool,
) -> Hit {
    if resizable {
        if let Some(edge) = edge_at(x, y, width, height, dpi) {
            return Hit::Edge(edge);
        }
    }
    if layout.head.contains(x, y) {
        return match layout.button_at(x, y) {
            Some(button) => Hit::Button(button),
            None => Hit::Caption,
        };
    }
    Hit::Client
}

/// The resize edge at a point, if any.
pub fn edge_at(x: i32, y: i32, width: i32, height: i32, dpi: Dpi) -> Option<Edge> {
    let edge = dpi.line(RESIZE_EDGE);
    let corner = dpi.px(RESIZE_CORNER);
    if x < 0 || y < 0 || x >= width || y >= height {
        return None;
    }
    let left = x < edge;
    let right = x >= width - edge;
    let top = y < edge;
    let bottom = y >= height - edge;
    let near_left = x < corner;
    let near_right = x >= width - corner;
    let near_top = y < corner;
    let near_bottom = y >= height - corner;
    Some(match () {
        _ if (top && near_left) || (left && near_top) => Edge::TopLeft,
        _ if (top && near_right) || (right && near_top) => Edge::TopRight,
        _ if (bottom && near_left) || (left && near_bottom) => Edge::BottomLeft,
        _ if (bottom && near_right) || (right && near_bottom) => Edge::BottomRight,
        _ if left => Edge::Left,
        _ if right => Edge::Right,
        _ if top => Edge::Top,
        _ if bottom => Edge::Bottom,
        _ => return None,
    })
}

/// Where the keyboard focus is in a sticky note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusSpot {
    Editor,
    Button(HeadButton),
}

/// Tab (or Shift+Tab with `backward`) from `from`: editor, +, close, and round again; + is
/// skipped while it is disabled (read-only), as a disabled HTML button is.
pub fn next_focus(from: FocusSpot, backward: bool, new_enabled: bool) -> FocusSpot {
    let mut ring = vec![FocusSpot::Editor];
    if new_enabled {
        ring.push(FocusSpot::Button(HeadButton::New));
    }
    ring.push(FocusSpot::Button(HeadButton::Close));
    let at = ring.iter().position(|&s| s == from).unwrap_or(0);
    let n = ring.len();
    let next = if backward {
        (at + n - 1) % n
    } else {
        (at + 1) % n
    };
    ring[next]
}

/// A monitor as the place logic needs it: its work area in device pixels and its DPI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monitor {
    pub work: Rect,
    pub dpi: u32,
    pub primary: bool,
}

impl Monitor {
    fn scale(&self) -> f64 {
        f64::from(self.dpi.max(1)) / f64::from(BASE_DPI)
    }

    /// The work area in logical pixels: every value divided by this monitor's own scale, as the
    /// Tauri app computes it (`src-tauri/src/windows.rs`, `area_of`), so both read and write the
    /// same places in `meta.json`.
    pub fn area(&self) -> Area {
        let s = self.scale();
        Area {
            x: f64::from(self.work.left) / s,
            y: f64::from(self.work.top) / s,
            width: f64::from(self.work.right - self.work.left) / s,
            height: f64::from(self.work.bottom - self.work.top) / s,
        }
    }
}

/// All monitors' logical work areas and the primary one's, for `bounds::place` and `cascade`.
pub fn areas(monitors: &[Monitor]) -> (Vec<Area>, Option<Area>) {
    let all = monitors.iter().map(Monitor::area).collect();
    let primary = monitors
        .iter()
        .find(|m| m.primary)
        .or(monitors.first())
        .map(Monitor::area);
    (all, primary)
}

/// A window at `rect` (device pixels) on a monitor of `dpi`, in logical pixels: each value divided
/// by that monitor's scale, as the Tauri app stores a window's place.
pub fn to_logical(rect: Rect, dpi: Dpi) -> Bounds {
    let s = f64::from(dpi.get()) / f64::from(BASE_DPI);
    Bounds {
        x: f64::from(rect.left) / s,
        y: f64::from(rect.top) / s,
        width: f64::from(rect.right - rect.left) / s,
        height: f64::from(rect.bottom - rect.top) / s,
    }
}

fn overlap(a: f64, a_len: f64, b: f64, b_len: f64) -> f64 {
    ((a + a_len).min(b + b_len) - a.max(b)).max(0.0)
}

/// The monitor a logical place belongs to: the one whose logical work area holds most of it,
/// else the primary one.
pub fn monitor_for(bounds: &Bounds, monitors: &[Monitor]) -> Option<Monitor> {
    let mut best: Option<(f64, Monitor)> = None;
    for m in monitors {
        let a = m.area();
        let shared = overlap(bounds.x, bounds.width, a.x, a.width)
            * overlap(bounds.y, bounds.height, a.y, a.height);
        if shared > 0.0 && best.is_none_or(|(most, _)| shared > most) {
            best = Some((shared, *m));
        }
    }
    best.map(|(_, m)| m)
        .or_else(|| monitors.iter().find(|m| m.primary).copied())
        .or_else(|| monitors.first().copied())
}

/// A logical place back in device pixels and the DPI it is drawn at: multiplied by the scale of
/// the monitor it belongs to, the exact reverse of [`to_logical`] on that monitor.
pub fn to_device(bounds: &Bounds, monitors: &[Monitor]) -> (Rect, Dpi) {
    let dpi = monitor_for(bounds, monitors).map_or(BASE_DPI, |m| m.dpi);
    let s = f64::from(dpi) / f64::from(BASE_DPI);
    let round = |v: f64| (v * s).round() as i32;
    let left = round(bounds.x);
    let top = round(bounds.y);
    (
        Rect {
            left,
            top,
            right: left + round(bounds.width),
            bottom: top + round(bounds.height),
        },
        Dpi::new(dpi),
    )
}

/// Where a sticky note without a remembered place opens: in the middle of the primary work area,
/// each further window one cascade step down and to the right, wrapping before it would leave the
/// area. A pop-up window cannot leave that to Windows (`CW_USEDEFAULT` is for overlapped windows
/// only).
pub fn default_position(width: f64, height: f64, area: Area, index: usize) -> (f64, f64) {
    use hangar_note_core::bounds::CASCADE_STEP;
    let x0 = area.x + ((area.width - width) / 2.0).max(0.0);
    let y0 = area.y + ((area.height - height) / 3.0).max(0.0);
    let room_x = (area.x + area.width - width - x0).max(0.0);
    let room_y = (area.y + area.height - height - y0).max(0.0);
    let steps = ((room_x.min(room_y) / CASCADE_STEP).floor() as usize).max(1) + 1;
    let k = (index % steps) as f64;
    (x0 + k * CASCADE_STEP, y0 + k * CASCADE_STEP)
}

/// The notices a sticky note can show, at most one at a time. M1c brings the full message area
/// with its actions; until then the window shows the sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// A close found the text unsaved; a second close within 10 s closes anyway.
    CloseUnsaved,
    /// A save was refused: the file changed outside since it was read.
    Conflict,
    /// The note was deleted outside; its text is still in the window.
    DeletedOutside,
    SaveFailed,
    TooLarge,
    ReadOnly,
}

impl Notice {
    pub fn text(self) -> Key {
        match self {
            Notice::CloseUnsaved => Key::NoteCloseUnsaved,
            Notice::Conflict => Key::ErrorChanged,
            Notice::DeletedOutside => Key::NoteDeletedOutside,
            Notice::SaveFailed => Key::NoteSaveFailed,
            Notice::TooLarge => Key::NoteTooLarge,
            Notice::ReadOnly => Key::NoteReadOnly,
        }
    }
}

/// What is wrong with a sticky note right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoticeState {
    pub close_unsaved: bool,
    pub conflict: bool,
    pub deleted_outside: bool,
    pub save_failed: bool,
    pub too_large: bool,
    pub read_only: bool,
}

impl NoticeState {
    /// The one notice shown: what the person must act on first, the lasting read-only state last.
    pub fn shown(&self) -> Option<Notice> {
        [
            (self.close_unsaved, Notice::CloseUnsaved),
            (self.conflict, Notice::Conflict),
            (self.deleted_outside, Notice::DeletedOutside),
            (self.too_large, Notice::TooLarge),
            (self.save_failed, Notice::SaveFailed),
            (self.read_only, Notice::ReadOnly),
        ]
        .into_iter()
        .find_map(|(on, notice)| on.then_some(notice))
    }
}

/// What a sticky note knows when it is asked to close.
#[derive(Debug, Clone, Copy)]
pub struct CloseInput<'a> {
    /// A write runs or waits for its turn: the close waits for it.
    pub writing: bool,
    /// Everything typed is on disk.
    pub saved: bool,
    pub too_large: bool,
    pub writable: bool,
    pub auto_titled: bool,
    pub title: &'a str,
    pub text: &'a str,
    /// The word of a new note's title in every language ("Note", "Notiz", …).
    pub untitled_bases: &'a [&'a str],
}

/// What a close does next (`close` in `src/NoteWindow.tsx:270-306`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseStep {
    /// Wait for the running write, then ask again.
    Wait,
    /// Unsaved: stay open and say so; the next close within 10 s closes anyway.
    Stay,
    /// Unsaved, and the second try: close without the text.
    CloseAnyway,
    /// A new note left empty: into the trash.
    Trash,
    /// Close, after the title follows the first line where it should (`Some`).
    Close { retitle: Option<String> },
}

pub fn close_step(input: &CloseInput<'_>, leave: &mut LeaveAnyway, now: u64) -> CloseStep {
    if input.writing {
        return CloseStep::Wait;
    }
    if !input.saved || input.too_large {
        return if leave.refused(now) {
            CloseStep::CloseAnyway
        } else {
            CloseStep::Stay
        };
    }
    leave.reset();
    if discard_on_close(input.writable, input.auto_titled, input.text) {
        return CloseStep::Trash;
    }
    let retitle = if input.writable {
        next_auto_title(
            input.title,
            input.auto_titled,
            input.text,
            input.untitled_bases,
        )
    } else {
        None
    };
    CloseStep::Close { retitle }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(look: Look, progress_width: i32) -> HeadParts {
        HeadParts {
            look,
            progress_width,
            menu: true,
            drive: false,
        }
    }

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn the_hangar_head_puts_title_progress_and_buttons_in_a_row() {
        let l = head_layout(320, Dpi::BASE, parts(Look::Hangar, 24));
        assert_eq!(l.head, r(0, 0, 320, 36));
        assert_eq!(l.close, r(286, 2, 318, 34));
        assert_eq!(l.menu, Some(r(252, 2, 284, 34)));
        assert_eq!(l.drive, None);
        assert_eq!(l.new, r(218, 2, 250, 34));
        assert_eq!(l.progress, Some(r(184, 0, 216, 36)));
        assert_eq!(l.title, Some(r(12, 0, 182, 36)));
        // Without tasks the title takes the room of the progress.
        let l = head_layout(320, Dpi::BASE, parts(Look::Hangar, 0));
        assert_eq!(l.progress, None);
        assert_eq!(l.title, Some(r(12, 0, 216, 36)));
    }

    #[test]
    fn the_head_scales_and_keeps_room_for_drive() {
        let l = head_layout(
            480,
            Dpi::new(144),
            HeadParts {
                drive: true,
                ..parts(Look::Hangar, 0)
            },
        );
        assert_eq!(l.head.bottom, 54);
        assert_eq!(l.close, r(429, 3, 477, 51));
        assert_eq!(l.menu.map(|m| m.right), Some(426));
        assert_eq!(l.drive.map(|d| d.right), Some(375));
        assert_eq!(l.new.right, 324);
    }

    #[test]
    fn the_paper_head_starts_with_the_new_button() {
        let l = head_layout(320, Dpi::BASE, parts(Look::Paper, 24));
        assert_eq!(l.new, r(4, 2, 36, 34));
        assert_eq!(l.close, r(284, 2, 316, 34));
        assert_eq!((l.title, l.progress), (None, None));
    }

    #[test]
    fn a_narrow_head_never_gives_the_title_a_negative_width() {
        let l = head_layout(200, Dpi::BASE, parts(Look::Hangar, 60));
        let title = l.title.unwrap();
        assert!(title.right >= title.left);
        assert!(l.progress.unwrap().left >= 12);
    }

    #[test]
    fn the_mouse_finds_edges_then_buttons_then_the_drag_area() {
        let l = head_layout(320, Dpi::BASE, parts(Look::Hangar, 0));
        let hit = |x, y| hit_test(x, y, 320, 320, Dpi::BASE, &l, true);
        assert_eq!(hit(0, 0), Hit::Edge(Edge::TopLeft));
        assert_eq!(hit(319, 2), Hit::Edge(Edge::TopRight));
        assert_eq!(hit(316, 10), Hit::Edge(Edge::TopRight));
        assert_eq!(hit(319, 200), Hit::Edge(Edge::Right));
        assert_eq!(hit(150, 319), Hit::Edge(Edge::Bottom));
        assert_eq!(hit(2, 318), Hit::Edge(Edge::BottomLeft));
        assert_eq!(hit(150, 2), Hit::Edge(Edge::Top));
        assert_eq!(hit(2, 100), Hit::Edge(Edge::Left));
        assert_eq!(hit(300, 20), Hit::Button(HeadButton::Close));
        assert_eq!(hit(230, 20), Hit::Button(HeadButton::New));
        assert_eq!(hit(100, 20), Hit::Caption);
        // The kept room of the menu drags until its button exists.
        assert_eq!(hit(268, 20), Hit::Caption);
        assert_eq!(hit(150, 150), Hit::Client);
        // Minimized: no edges.
        assert_eq!(hit_test(0, 0, 320, 320, Dpi::BASE, &l, false), Hit::Caption);
        assert_eq!(edge_at(-1, 5, 320, 320, Dpi::BASE), None);
    }

    #[test]
    fn edges_scale_with_the_dpi() {
        let d = Dpi::new(192);
        assert_eq!(edge_at(11, 200, 640, 640, d), Some(Edge::Left));
        assert_eq!(edge_at(12, 200, 640, 640, d), None);
        assert_eq!(edge_at(27, 5, 640, 640, d), Some(Edge::TopLeft));
        assert_eq!(edge_at(28, 5, 640, 640, d), Some(Edge::Top));
    }

    #[test]
    fn tab_walks_editor_new_close_and_round() {
        use FocusSpot::*;
        let new = Button(HeadButton::New);
        let close = Button(HeadButton::Close);
        assert_eq!(next_focus(Editor, false, true), new);
        assert_eq!(next_focus(new, false, true), close);
        assert_eq!(next_focus(close, false, true), Editor);
        assert_eq!(next_focus(Editor, true, true), close);
        assert_eq!(next_focus(close, true, true), new);
        // Read-only: + is disabled and skipped.
        assert_eq!(next_focus(Editor, false, false), close);
        assert_eq!(next_focus(close, true, false), Editor);
        assert_eq!(next_focus(new, false, false), close);
    }

    const LEFT: Monitor = Monitor {
        work: Rect {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        },
        dpi: 96,
        primary: false,
    };
    const PRIMARY_150: Monitor = Monitor {
        work: Rect {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 2100,
        },
        dpi: 144,
        primary: true,
    };

    #[test]
    fn work_areas_are_divided_by_their_own_scale() {
        let a = PRIMARY_150.area();
        assert_eq!((a.x, a.y, a.width, a.height), (0.0, 0.0, 2560.0, 1400.0));
        let (all, primary) = areas(&[LEFT, PRIMARY_150]);
        assert_eq!(all.len(), 2);
        assert_eq!(primary, Some(a));
        assert_eq!(all[0].x, -1920.0);
    }

    #[test]
    fn places_round_trip_on_every_monitor() {
        for (monitor, rect) in [
            (PRIMARY_150, r(300, 150, 780, 630)),
            (LEFT, r(-1500, 200, -1180, 520)),
        ] {
            let dpi = Dpi::new(monitor.dpi);
            let logical = to_logical(rect, dpi);
            let (back, back_dpi) = to_device(&logical, &[LEFT, PRIMARY_150]);
            assert_eq!(back, rect);
            assert_eq!(back_dpi, dpi);
        }
        let logical = to_logical(r(300, 150, 780, 630), Dpi::new(144));
        assert_eq!(
            (logical.x, logical.y, logical.width, logical.height),
            (200.0, 100.0, 320.0, 320.0)
        );
    }

    #[test]
    fn a_place_belongs_to_the_monitor_holding_most_of_it() {
        let across = Bounds {
            x: -100.0,
            y: 10.0,
            width: 320.0,
            height: 320.0,
        };
        assert_eq!(
            monitor_for(&across, &[LEFT, PRIMARY_150]).map(|m| m.dpi),
            Some(144)
        );
        let far = Bounds {
            x: 90_000.0,
            ..across
        };
        assert_eq!(
            monitor_for(&far, &[LEFT, PRIMARY_150]).map(|m| m.primary),
            Some(true)
        );
        assert_eq!(to_device(&far, &[]).1, Dpi::BASE);
    }

    #[test]
    fn new_windows_without_a_place_cascade_in_the_primary_area() {
        let area = PRIMARY_150.area();
        assert_eq!(
            default_position(320.0, 320.0, area, 0),
            (1120.0, 1080.0 / 3.0 + 0.0)
        );
        let (x1, y1) = default_position(320.0, 320.0, area, 1);
        assert_eq!((x1, y1), (1152.0, 360.0 + 32.0));
        // A tiny area keeps the window at its start.
        let tiny = Area {
            x: 0.0,
            y: 0.0,
            width: 300.0,
            height: 300.0,
        };
        let (x, y) = default_position(320.0, 320.0, tiny, 5);
        assert!(x <= 32.0 && y <= 32.0);
    }

    #[test]
    fn one_notice_at_a_time_and_read_only_last() {
        let mut s = NoticeState {
            read_only: true,
            ..NoticeState::default()
        };
        assert_eq!(s.shown(), Some(Notice::ReadOnly));
        s.save_failed = true;
        assert_eq!(s.shown(), Some(Notice::SaveFailed));
        s.conflict = true;
        assert_eq!(s.shown(), Some(Notice::Conflict));
        s.close_unsaved = true;
        assert_eq!(s.shown(), Some(Notice::CloseUnsaved));
        assert_eq!(NoticeState::default().shown(), None);
        assert_eq!(Notice::DeletedOutside.text(), Key::NoteDeletedOutside);
    }

    const BASES: [&str; 2] = ["Note", "Notiz"];

    fn input<'a>(text: &'a str, title: &'a str) -> CloseInput<'a> {
        CloseInput {
            writing: false,
            saved: true,
            too_large: false,
            writable: true,
            auto_titled: true,
            title,
            text,
            untitled_bases: &BASES,
        }
    }

    #[test]
    fn a_close_waits_for_the_write_then_titles_or_trashes() {
        let mut leave = LeaveAnyway::new();
        let writing = CloseInput {
            writing: true,
            ..input("x", "Note 1")
        };
        assert_eq!(close_step(&writing, &mut leave, 0), CloseStep::Wait);
        assert_eq!(
            close_step(&input("# Shopping\n- milk", "Note 1"), &mut leave, 0),
            CloseStep::Close {
                retitle: Some("Shopping".into())
            }
        );
        assert_eq!(
            close_step(&input(" \n\t", "Note 1"), &mut leave, 0),
            CloseStep::Trash
        );
        // A title the person chose stays; read-only renames and trashes nothing.
        let chosen = CloseInput {
            auto_titled: false,
            ..input("Other first line", "My plan")
        };
        assert_eq!(
            close_step(&chosen, &mut leave, 0),
            CloseStep::Close { retitle: None }
        );
        let read_only = CloseInput {
            writable: false,
            ..input("", "Note 1")
        };
        assert_eq!(
            close_step(&read_only, &mut leave, 0),
            CloseStep::Close { retitle: None }
        );
    }

    #[test]
    fn an_unsaved_close_stays_once_then_closes_within_ten_seconds() {
        let mut leave = LeaveAnyway::new();
        let unsaved = CloseInput {
            saved: false,
            ..input("text", "Note 1")
        };
        assert_eq!(close_step(&unsaved, &mut leave, 1_000), CloseStep::Stay);
        assert_eq!(
            close_step(&unsaved, &mut leave, 5_000),
            CloseStep::CloseAnyway
        );
        assert_eq!(close_step(&unsaved, &mut leave, 6_000), CloseStep::Stay);
        assert_eq!(close_step(&unsaved, &mut leave, 20_000), CloseStep::Stay);
        let large = CloseInput {
            too_large: true,
            ..input("text", "Note 1")
        };
        assert_eq!(
            close_step(&large, &mut leave, 21_000),
            CloseStep::CloseAnyway
        );
    }
}
