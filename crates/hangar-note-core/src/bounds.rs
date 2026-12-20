//! Placing note windows onto visible monitors (ADR 0001). Pure: monitors come in as work areas in
//! logical pixels, so every case is testable without a screen.
//!
//! A remembered place is kept while the window's header, its drag region, can still be grabbed on
//! some monitor. Otherwise (a monitor was unplugged, the resolution shrank) the window moves onto
//! the primary monitor, as close to where it was as fits.
//!
//! Tidying up (ADR 0018) works on windows that exist, in physical pixels, with each monitor's own
//! scale factor: a logical coordinate means another place on every monitor of another scale, so
//! only physical ones say for sure where a window is. [`frame_visible`] tells whether a window's
//! header can be grabbed, [`rescue`] brings a lost one back onto the primary monitor and
//! [`arrange`] lays all of them out in columns from the right edge of the primary monitor. Neither
//! changes a window's size: a note keeps the size it was given, only its place changes.
//!
//! A sticky note rolled up to its title bar (ADR 0034) is [`ROLLED_HEIGHT`] high, but the place
//! remembered for it keeps its full height: [`remember`] decides what is written, and
//! [`unrolled_place`] where a window that grows back to full height stands.

use std::cmp::Ordering;

use crate::meta::{Bounds, MAX_SIDE};

pub const DEFAULT_WIDTH: f64 = 320.0;
pub const DEFAULT_HEIGHT: f64 = 320.0;
pub const MIN_WIDTH: f64 = 200.0;
pub const MIN_HEIGHT: f64 = 160.0;
/// Height of a sticky note rolled up to its title bar, in logical pixels: the header's own height
/// (`.note-head` in `styles.css`). A rolled window is exactly this high.
pub const ROLLED_HEIGHT: f64 = 36.0;
/// How far a new note sits from the note it was created from.
pub const CASCADE_STEP: f64 = 32.0;
/// Height of the header strip that must stay reachable.
const GRIP_HEIGHT: f64 = 32.0;
/// How much of that strip must lie on one monitor to grab it with the mouse.
const MIN_VISIBLE_WIDTH: f64 = 48.0;
const MIN_VISIBLE_HEIGHT: f64 = 16.0;

/// A monitor's work area (without the taskbar) in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Where a window opens: its size, and its position or `None` to let the system choose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub width: f64,
    pub height: f64,
    pub position: Option<(f64, f64)>,
}

impl Placement {
    pub fn bounds(&self) -> Option<Bounds> {
        self.position.map(|(x, y)| Bounds {
            x,
            y,
            width: self.width,
            height: self.height,
        })
    }
}

fn overlap(a_start: f64, a_len: f64, b_start: f64, b_len: f64) -> f64 {
    ((a_start + a_len).min(b_start + b_len) - a_start.max(b_start)).max(0.0)
}

/// Whether the header strip of a window at `b` can be grabbed on one of the monitors.
pub fn is_reachable(b: &Bounds, monitors: &[Area]) -> bool {
    let need_width = MIN_VISIBLE_WIDTH.min(b.width);
    let grip = GRIP_HEIGHT.min(b.height);
    monitors.iter().any(|m| {
        overlap(b.x, b.width, m.x, m.width) >= need_width
            && overlap(b.y, grip, m.y, m.height) >= MIN_VISIBLE_HEIGHT.min(grip)
    })
}

fn clamp_size(width: f64, height: f64) -> (f64, f64) {
    (
        width.clamp(MIN_WIDTH, MAX_SIDE),
        height.clamp(MIN_HEIGHT, MAX_SIDE),
    )
}

/// `value` moved into `[start, start + room - len]`, or to `start` when it does not fit.
fn clamp_into(value: f64, len: f64, start: f64, room: f64) -> f64 {
    let end = start + (room - len).max(0.0);
    value.clamp(start, end)
}

/// The place for a window remembered at `bounds`.
pub fn place(bounds: Option<Bounds>, monitors: &[Area], primary: Option<Area>) -> Placement {
    let Some(b) = bounds.filter(Bounds::plausible) else {
        return Placement {
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            position: None,
        };
    };
    let (width, height) = clamp_size(b.width, b.height);
    let sized = Bounds { width, height, ..b };
    if is_reachable(&sized, monitors) {
        return Placement {
            width,
            height,
            position: Some((b.x, b.y)),
        };
    }
    let Some(area) = primary.or_else(|| monitors.first().copied()) else {
        return Placement {
            width,
            height,
            position: None,
        };
    };
    let width = width.min(area.width).max(MIN_WIDTH);
    let height = height.min(area.height).max(MIN_HEIGHT);
    Placement {
        width,
        height,
        position: Some((
            clamp_into(b.x, width, area.x, area.width),
            clamp_into(b.y, height, area.y, area.height),
        )),
    }
}

/// The place of a note created from the note at `from`: one step down and to the right, back to
/// the top left of that monitor when the step would leave it.
pub fn cascade(from: Bounds, monitors: &[Area]) -> Bounds {
    let next = Bounds {
        x: from.x + CASCADE_STEP,
        y: from.y + CASCADE_STEP,
        ..from
    };
    let home = monitors.iter().find(|m| {
        overlap(from.x, from.width, m.x, m.width) > 0.0
            && overlap(from.y, from.height, m.y, m.height) > 0.0
    });
    match home {
        Some(m) if next.x + next.width > m.x + m.width || next.y + next.height > m.y + m.height => {
            Bounds {
                x: m.x + CASCADE_STEP,
                y: m.y + CASCADE_STEP,
                ..from
            }
        }
        _ => next,
    }
}

/// Room kept free between an arranged or rescued note and the edge of the work area, in logical
/// pixels.
pub const ARRANGE_MARGIN: f64 = 16.0;
/// Room between two arranged notes, in logical pixels.
pub const ARRANGE_GAP: f64 = 12.0;

/// A monitor as the system reports it: its work area (without the taskbar) in physical pixels and
/// its scale factor (1.0 at 96 dpi).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}

impl Screen {
    /// The scale factor, never zero or less (a broken report would divide by it).
    fn factor(&self) -> f64 {
        if self.scale.is_finite() && self.scale > 0.1 {
            self.scale
        } else {
            1.0
        }
    }
}

/// A window's outer rectangle in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A window to tidy up: where it is now (physical) and its size in logical pixels, which it keeps
/// on a monitor of any scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Note {
    pub frame: Frame,
    pub width: f64,
    pub height: f64,
}

impl Note {
    /// Its size on `screen`, in physical pixels.
    fn size_on(&self, screen: &Screen) -> (f64, f64) {
        let side = |value: f64, min: f64| {
            if value.is_finite() {
                value.clamp(min, MAX_SIDE)
            } else {
                min
            }
        };
        let scale = screen.factor();
        (
            side(self.width, MIN_WIDTH) * scale,
            // A rolled-up note is only its title bar high.
            side(self.height, ROLLED_HEIGHT) * scale,
        )
    }
}

/// Whether the header strip of the window at `frame` can be grabbed on one of the monitors: the
/// same rule as [`is_reachable`], measured with the scale of each monitor.
pub fn frame_visible(frame: &Frame, screens: &[Screen]) -> bool {
    // `f64::min` and `max` pass over a NaN, which would make such a frame overlap everything.
    let finite = [frame.x, frame.y, frame.width, frame.height]
        .iter()
        .all(|v| v.is_finite());
    finite
        && screens.iter().any(|s| {
            let scale = s.factor();
            let need_width = (MIN_VISIBLE_WIDTH * scale).min(frame.width);
            let grip = (GRIP_HEIGHT * scale).min(frame.height);
            overlap(frame.x, frame.width, s.x, s.width) >= need_width
                && overlap(frame.y, grip, s.y, s.height) >= (MIN_VISIBLE_HEIGHT * scale).min(grip)
        })
}

/// The monitor a lost window comes back to: the primary one, else the first one.
fn home(screens: &[Screen], primary: Option<Screen>) -> Option<Screen> {
    primary.or_else(|| screens.first().copied())
}

/// Where a lost note goes: `None` while its header can be grabbed on some monitor, else a place on
/// the primary monitor (physical pixels), as close to where it was as fits within the margin. A
/// note larger than the monitor keeps its size and its header at the top left of the margin.
pub fn rescue(note: &Note, screens: &[Screen], primary: Option<Screen>) -> Option<(f64, f64)> {
    if frame_visible(&note.frame, screens) {
        return None;
    }
    let screen = home(screens, primary)?;
    let (width, height) = note.size_on(&screen);
    let margin = ARRANGE_MARGIN * screen.factor();
    let (left, top) = (screen.x + margin, screen.y + margin);
    let (room_x, room_y) = (screen.width - 2.0 * margin, screen.height - 2.0 * margin);
    let at = |value: f64, start: f64| if value.is_finite() { value } else { start };
    Some((
        clamp_into(at(note.frame.x, left), width, left, room_x),
        clamp_into(at(note.frame.y, top), height, top, room_y),
    ))
}

/// The order [`arrange`] takes notes in: column by column from the right, each from the top, as
/// it lays them out. Notes arranged once come back in the same order, so arranging again moves
/// nothing.
pub fn reading_order(a: &Frame, b: &Frame) -> Ordering {
    (b.x + b.width)
        .total_cmp(&(a.x + a.width))
        .then(a.y.total_cmp(&b.y))
        .then(a.x.total_cmp(&b.x))
}

/// The places of `notes`, in their order, on `screen` (physical pixels): columns from the right
/// edge of the work area to the left, each note right-aligned in its column and below the one
/// before, [`ARRANGE_GAP`] apart and [`ARRANGE_MARGIN`] from the edges. When the columns reach the
/// left edge, the next round starts at the right again, one [`CASCADE_STEP`] further down and to
/// the left, so every note stays visible even on a full screen.
pub fn arrange(notes: &[Note], screen: &Screen) -> Vec<(f64, f64)> {
    let scale = screen.factor();
    let margin = ARRANGE_MARGIN * scale;
    let gap = ARRANGE_GAP * scale;
    let step = CASCADE_STEP * scale;
    let (left, top) = (screen.x + margin, screen.y + margin);
    let right = screen.x + screen.width - margin;
    let bottom = screen.y + screen.height - margin;

    let mut round = 0.0_f64;
    let mut column_right = right;
    let mut y = top;
    let mut column_width = 0.0_f64;
    let mut places = Vec::with_capacity(notes.len());
    for note in notes {
        let (width, height) = note.size_on(screen);
        if column_width > 0.0 && y + height > bottom {
            // The column is full: the next one starts to its left.
            column_right -= column_width + gap;
            y = top + round * step;
            column_width = 0.0;
            if column_right - width < left {
                // No room for another column: a new round over the first one, shifted.
                round += 1.0;
                column_right = right - round * step;
                y = top + round * step;
                if column_right - width < left || y + height > bottom {
                    round = 0.0;
                    column_right = right;
                    y = top;
                }
            }
        }
        // A note wider than the work area keeps its header on the screen, at the left margin.
        let x = (column_right - width).max(left);
        places.push((x, y));
        y += height + gap;
        column_width = column_width.max(width);
    }
    places
}

/// The place to write for a window seen at `seen`: as it is, except that a rolled-up window keeps
/// the full height already remembered (ADR 0034), so the small height it has now never becomes
/// the size of the note. Without a usable remembered height the default one stands in.
pub fn remember(stored: Option<Bounds>, seen: Bounds, rolled: bool) -> Bounds {
    if !rolled {
        return seen;
    }
    let height = stored
        .filter(Bounds::plausible)
        .map_or(DEFAULT_HEIGHT, |b| b.height)
        .clamp(MIN_HEIGHT, MAX_SIDE);
    Bounds { height, ..seen }
}

/// The height a note rolled out gets, in logical pixels: the remembered one, within the limits of
/// an ordinary window.
pub fn full_height(stored: Option<Bounds>) -> f64 {
    stored
        .filter(Bounds::plausible)
        .map_or(DEFAULT_HEIGHT, |b| b.height)
        .clamp(MIN_HEIGHT, MAX_SIDE)
}

/// Where a rolled-up window at `frame` (physical pixels) goes when it grows to `height` logical
/// pixels: `None` while it fits below its header on the monitor that shows most of the header,
/// else the place that lifts its bottom edge to the work area's (never above the work area's top
/// edge). A window no monitor shows is left to [`rescue`].
pub fn unrolled_place(frame: &Frame, height: f64, screens: &[Screen]) -> Option<(f64, f64)> {
    if !frame.x.is_finite() || !frame.y.is_finite() || !frame.width.is_finite() {
        return None;
    }
    let screen = screens
        .iter()
        .filter(|s| overlap(frame.x, frame.width, s.x, s.width) > 0.0)
        .filter(|s| frame.y >= s.y && frame.y < s.y + s.height)
        .max_by(|a, b| {
            overlap(frame.x, frame.width, a.x, a.width).total_cmp(&overlap(
                frame.x,
                frame.width,
                b.x,
                b.width,
            ))
        })?;
    let full = height.clamp(MIN_HEIGHT, MAX_SIDE) * screen.factor();
    let bottom = screen.y + screen.height;
    if frame.y + full <= bottom {
        return None;
    }
    let y = (bottom - full).max(screen.y);
    (y < frame.y).then_some((frame.x, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Area = Area {
        x: -1920.0,
        y: 0.0,
        width: 1920.0,
        height: 1040.0,
    };
    const PRIMARY: Area = Area {
        x: 0.0,
        y: 0.0,
        width: 2560.0,
        height: 1400.0,
    };

    fn at(x: f64, y: f64) -> Bounds {
        Bounds {
            x,
            y,
            width: 320.0,
            height: 300.0,
        }
    }

    #[test]
    fn without_a_remembered_place_the_system_chooses() {
        let placement = place(None, &[PRIMARY], Some(PRIMARY));
        assert_eq!(
            placement,
            Placement {
                width: DEFAULT_WIDTH,
                height: DEFAULT_HEIGHT,
                position: None
            }
        );
        let garbage = Bounds {
            width: f64::INFINITY,
            ..at(0.0, 0.0)
        };
        assert_eq!(
            place(Some(garbage), &[PRIMARY], Some(PRIMARY)).position,
            None
        );
    }

    #[test]
    fn a_place_on_any_monitor_is_kept() {
        let on_left = at(-1500.0, 200.0);
        let placement = place(Some(on_left), &[LEFT, PRIMARY], Some(PRIMARY));
        assert_eq!(placement.bounds(), Some(on_left));
        // Partly off screen, but the header can still be grabbed.
        let hanging = at(2400.0, 1300.0);
        assert_eq!(
            place(Some(hanging), &[PRIMARY], Some(PRIMARY)).bounds(),
            Some(hanging)
        );
    }

    #[test]
    fn a_place_on_an_unplugged_monitor_moves_onto_the_primary_one() {
        let on_left = at(-1500.0, 200.0);
        let placement = place(Some(on_left), &[PRIMARY], Some(PRIMARY));
        assert_eq!(placement.position, Some((0.0, 200.0)));
        assert_eq!((placement.width, placement.height), (320.0, 300.0));
        let below = at(500.0, 5000.0);
        let placement = place(Some(below), &[PRIMARY], Some(PRIMARY));
        assert_eq!(placement.position, Some((500.0, 1100.0)));
    }

    #[test]
    fn a_header_above_the_screen_is_not_reachable() {
        // The window's body is visible, its header (the only drag region) is not.
        let above = at(100.0, -290.0);
        assert!(!is_reachable(&above, &[PRIMARY]));
        let placement = place(Some(above), &[PRIMARY], Some(PRIMARY));
        assert_eq!(placement.position, Some((100.0, 0.0)));
        // A sliver of a few pixels does not count either.
        assert!(!is_reachable(&at(2550.0, 10.0), &[PRIMARY]));
    }

    #[test]
    fn sizes_are_clamped_to_the_minimum_and_to_the_target_monitor() {
        let tiny = Bounds {
            width: 10.0,
            height: 10.0,
            ..at(100.0, 100.0)
        };
        let placement = place(Some(tiny), &[PRIMARY], Some(PRIMARY));
        assert_eq!((placement.width, placement.height), (MIN_WIDTH, MIN_HEIGHT));
        let huge = Bounds {
            x: -5000.0,
            y: 0.0,
            width: 4000.0,
            height: 3000.0,
        };
        let small = Area {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 680.0,
        };
        let placement = place(Some(huge), &[small], Some(small));
        assert_eq!(placement.position, Some((0.0, 0.0)));
        assert_eq!((placement.width, placement.height), (1280.0, 680.0));
    }

    #[test]
    fn without_any_monitor_the_size_stays_and_the_system_places() {
        let placement = place(Some(at(-1500.0, 200.0)), &[], None);
        assert_eq!(placement.position, None);
        assert_eq!((placement.width, placement.height), (320.0, 300.0));
    }

    #[test]
    fn new_notes_cascade_and_wrap_at_the_monitor_edge() {
        let next = cascade(at(100.0, 100.0), &[PRIMARY]);
        assert_eq!((next.x, next.y), (132.0, 132.0));
        let wrapped = cascade(at(2240.0, 1100.0), &[PRIMARY]);
        assert_eq!((wrapped.x, wrapped.y), (CASCADE_STEP, CASCADE_STEP));
        let on_left = cascade(at(-330.0, 100.0), &[LEFT, PRIMARY]);
        assert_eq!(
            (on_left.x, on_left.y),
            (-1920.0 + CASCADE_STEP, CASCADE_STEP)
        );
    }

    /// 1920 x 1080 at 100 % with a 40 px taskbar, and a 3840 x 2160 monitor at 150 % to its
    /// right: the mixed-DPI setup where logical coordinates are ambiguous.
    const MAIN: Screen = Screen {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1040.0,
        scale: 1.0,
    };
    const BIG: Screen = Screen {
        x: 1920.0,
        y: 0.0,
        width: 3840.0,
        height: 2100.0,
        scale: 1.5,
    };

    fn note(x: f64, y: f64, width: f64, height: f64) -> Note {
        Note {
            frame: Frame {
                x,
                y,
                width,
                height,
            },
            width,
            height,
        }
    }

    #[test]
    fn a_header_on_any_monitor_is_visible_measured_in_its_own_scale() {
        let screens = [MAIN, BIG];
        assert!(frame_visible(
            &note(100.0, 100.0, 320.0, 320.0).frame,
            &screens
        ));
        assert!(frame_visible(
            &note(3000.0, 1500.0, 480.0, 480.0).frame,
            &screens
        ));
        // Hanging over the right edge of the big monitor: 60 px are less than 48 logical px
        // at 150 % (72 physical px).
        assert!(!frame_visible(
            &note(5700.0, 100.0, 480.0, 480.0).frame,
            &screens
        ));
        assert!(frame_visible(
            &note(5680.0, 100.0, 480.0, 480.0).frame,
            &screens
        ));
        // Where the big monitor was before it was unplugged.
        assert!(!frame_visible(
            &note(3000.0, 1500.0, 480.0, 480.0).frame,
            &[MAIN]
        ));
        // Its header above the top edge, its body on the screen: not grabbable.
        assert!(!frame_visible(
            &note(100.0, -300.0, 320.0, 320.0).frame,
            &screens
        ));
        assert!(!frame_visible(&note(100.0, 100.0, 320.0, 320.0).frame, &[]));
    }

    #[test]
    fn a_visible_note_stays_and_a_lost_one_comes_to_the_primary_monitor_at_its_size() {
        let screens = [MAIN];
        assert_eq!(
            rescue(&note(100.0, 100.0, 320.0, 320.0), &screens, Some(MAIN)),
            None
        );
        // Lost to the right (the big monitor is gone): at the right margin, same height.
        let lost = Note {
            frame: Frame {
                x: 3000.0,
                y: 200.0,
                width: 480.0,
                height: 480.0,
            },
            width: 320.0,
            height: 320.0,
        };
        assert_eq!(
            rescue(&lost, &screens, Some(MAIN)),
            Some((1920.0 - ARRANGE_MARGIN - 320.0, 200.0))
        );
        // Lost above and to the left: at the top left margin.
        assert_eq!(
            rescue(&note(-5000.0, -4000.0, 320.0, 300.0), &screens, Some(MAIN)),
            Some((ARRANGE_MARGIN, ARRANGE_MARGIN))
        );
        // Without a primary monitor the first one takes it; without any, nothing can be done.
        assert_eq!(
            rescue(&note(-5000.0, 10.0, 320.0, 300.0), &screens, None),
            Some((ARRANGE_MARGIN, ARRANGE_MARGIN))
        );
        assert_eq!(rescue(&note(-5000.0, 10.0, 320.0, 300.0), &[], None), None);
    }

    #[test]
    fn a_rescued_note_takes_the_scale_of_its_new_monitor_and_keeps_a_larger_size() {
        // Lost on the left; the primary monitor is the big one at 150 %.
        let lost = note(-2000.0, 5000.0, 320.0, 320.0);
        let (x, y) = rescue(&lost, &[BIG], Some(BIG)).unwrap();
        assert_eq!(x, BIG.x + ARRANGE_MARGIN * 1.5);
        assert_eq!(y, BIG.y + BIG.height - ARRANGE_MARGIN * 1.5 - 320.0 * 1.5);
        // Larger than the work area: its header at the top left margin, its size kept.
        let small = Screen {
            width: 800.0,
            height: 500.0,
            ..MAIN
        };
        let huge = note(9000.0, 9000.0, 1200.0, 900.0);
        assert_eq!(
            rescue(&huge, &[small], Some(small)),
            Some((ARRANGE_MARGIN, ARRANGE_MARGIN))
        );
        // A broken report of the scale counts as 100 %, garbage coordinates as the margin.
        let broken = Screen { scale: 0.0, ..MAIN };
        let nowhere = note(f64::NAN, f64::NAN, 320.0, 320.0);
        assert_eq!(
            rescue(&nowhere, &[broken], Some(broken)),
            Some((ARRANGE_MARGIN, ARRANGE_MARGIN))
        );
    }

    #[test]
    fn notes_are_arranged_in_columns_from_the_right_edge() {
        let notes = [
            note(10.0, 10.0, 320.0, 320.0),
            note(500.0, 500.0, 320.0, 400.0),
            note(-3000.0, 0.0, 240.0, 200.0),
            note(0.0, 0.0, 400.0, 320.0),
        ];
        let places = arrange(&notes, &MAIN);
        let right = MAIN.width - ARRANGE_MARGIN;
        let top = ARRANGE_MARGIN;
        assert_eq!(
            places,
            vec![
                (right - 320.0, top),
                (right - 320.0, top + 320.0 + ARRANGE_GAP),
                // 16 + 320 + 12 + 400 + 12 + 200 = 960 still fits above 1024.
                (right - 240.0, top + 320.0 + 400.0 + 2.0 * ARRANGE_GAP),
                // The next column, left of the widest note of the first one.
                (right - 320.0 - ARRANGE_GAP - 400.0, top),
            ]
        );
        // Every note keeps its size and lies inside the margins.
        for ((x, y), n) in places.iter().zip(&notes) {
            let frame = Frame {
                x: *x,
                y: *y,
                width: n.width,
                height: n.height,
            };
            assert!(frame_visible(&frame, &[MAIN]));
            assert!(*x >= ARRANGE_MARGIN && *y >= ARRANGE_MARGIN);
            assert!(x + n.width <= MAIN.width - ARRANGE_MARGIN);
            assert!(y + n.height <= MAIN.height - ARRANGE_MARGIN);
        }
    }

    #[test]
    fn arranging_on_a_scaled_monitor_measures_in_its_pixels() {
        let places = arrange(
            &[note(0.0, 0.0, 300.0, 300.0), note(0.0, 0.0, 300.0, 300.0)],
            &BIG,
        );
        let margin = ARRANGE_MARGIN * 1.5;
        let right = BIG.x + BIG.width - margin;
        assert_eq!(
            places,
            vec![
                (right - 450.0, margin),
                (right - 450.0, margin + 450.0 + ARRANGE_GAP * 1.5),
            ]
        );
    }

    #[test]
    fn a_full_screen_starts_a_shifted_round_and_every_header_stays_reachable() {
        let small = Screen {
            width: 1000.0,
            height: 700.0,
            ..MAIN
        };
        let notes = vec![note(0.0, 0.0, 300.0, 300.0); 12];
        let places = arrange(&notes, &small);
        // Two per column, three columns per round: the seventh note starts round two.
        assert_eq!(
            places[6],
            (
                1000.0 - ARRANGE_MARGIN - CASCADE_STEP - 300.0,
                ARRANGE_MARGIN + CASCADE_STEP
            )
        );
        for (x, y) in &places {
            let frame = Frame {
                x: *x,
                y: *y,
                width: 300.0,
                height: 300.0,
            };
            assert!(frame_visible(&frame, &[small]), "{x} {y}");
        }
        // Wider than the screen: its header at the left margin.
        let wide = arrange(&[note(0.0, 0.0, 1400.0, 300.0)], &small);
        assert_eq!(wide, vec![(ARRANGE_MARGIN, ARRANGE_MARGIN)]);
    }

    #[test]
    fn arranging_twice_moves_nothing() {
        let mut notes = vec![
            note(900.0, 40.0, 320.0, 320.0),
            note(-3000.0, 0.0, 240.0, 500.0),
            note(1200.0, 700.0, 280.0, 260.0),
            note(100.0, 100.0, 400.0, 400.0),
            note(5000.0, 5000.0, 320.0, 200.0),
        ];
        notes.sort_by(|a, b| reading_order(&a.frame, &b.frame));
        let first = arrange(&notes, &MAIN);
        let mut moved: Vec<Note> = notes
            .iter()
            .zip(&first)
            .map(|(n, (x, y))| Note {
                frame: Frame {
                    x: *x,
                    y: *y,
                    ..n.frame
                },
                ..*n
            })
            .collect();
        moved.sort_by(|a, b| reading_order(&a.frame, &b.frame));
        let again = arrange(&moved, &MAIN);
        let mut first_sorted = first.clone();
        let mut again_sorted = again.clone();
        first_sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        again_sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        assert_eq!(first_sorted, again_sorted);
        for (n, place) in moved.iter().zip(&again) {
            assert_eq!((n.frame.x, n.frame.y), *place);
        }
    }

    fn seen(height: f64) -> Bounds {
        Bounds {
            x: 40.0,
            y: 50.0,
            width: 300.0,
            height,
        }
    }

    #[test]
    fn a_window_that_is_not_rolled_up_is_remembered_as_seen() {
        assert_eq!(remember(Some(seen(400.0)), seen(250.0), false), seen(250.0));
        assert_eq!(remember(None, seen(250.0), false), seen(250.0));
    }

    #[test]
    fn a_rolled_up_window_keeps_its_full_height_but_follows_place_and_width() {
        let moved = Bounds {
            x: 90.0,
            y: 120.0,
            width: 360.0,
            height: ROLLED_HEIGHT,
        };
        let kept = remember(Some(seen(400.0)), moved, true);
        assert_eq!(
            kept,
            Bounds {
                height: 400.0,
                ..moved
            }
        );
    }

    #[test]
    fn a_rolled_up_window_without_a_usable_full_height_gets_the_default() {
        let small = Bounds {
            height: ROLLED_HEIGHT,
            ..seen(0.0)
        };
        assert_eq!(remember(None, small, true).height, DEFAULT_HEIGHT);
        let broken = Bounds {
            height: f64::NAN,
            ..seen(0.0)
        };
        assert_eq!(remember(Some(broken), small, true).height, DEFAULT_HEIGHT);
        // A height below an ordinary window's minimum is lifted to it.
        assert_eq!(remember(Some(seen(20.0)), small, true).height, MIN_HEIGHT);
    }

    #[test]
    fn full_height_is_the_remembered_one_within_the_limits() {
        assert_eq!(full_height(Some(seen(420.0))), 420.0);
        assert_eq!(full_height(None), DEFAULT_HEIGHT);
        assert_eq!(full_height(Some(seen(20.0))), MIN_HEIGHT);
    }

    #[test]
    fn a_rolled_out_window_that_would_leave_the_monitor_moves_up() {
        let screen = Screen {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1040.0,
            scale: 1.0,
        };
        let frame = Frame {
            x: 100.0,
            y: 900.0,
            width: 320.0,
            height: ROLLED_HEIGHT,
        };
        assert_eq!(
            unrolled_place(&frame, 400.0, &[screen]),
            Some((100.0, 640.0))
        );
        let fits = Frame { y: 300.0, ..frame };
        assert_eq!(unrolled_place(&fits, 400.0, &[screen]), None);
    }

    #[test]
    fn a_rolled_out_window_is_measured_with_the_scale_of_its_monitor() {
        let screen = Screen {
            x: 0.0,
            y: 0.0,
            width: 2880.0,
            height: 1560.0,
            scale: 1.5,
        };
        let frame = Frame {
            x: 10.0,
            y: 1400.0,
            width: 480.0,
            height: 54.0,
        };
        // 400 logical pixels are 600 physical ones here.
        assert_eq!(
            unrolled_place(&frame, 400.0, &[screen]),
            Some((10.0, 960.0))
        );
    }

    #[test]
    fn a_rolled_out_window_taller_than_the_work_area_goes_to_its_top() {
        let screen = Screen {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 300.0,
            scale: 1.0,
        };
        let frame = Frame {
            x: 0.0,
            y: 200.0,
            width: 320.0,
            height: ROLLED_HEIGHT,
        };
        assert_eq!(unrolled_place(&frame, 400.0, &[screen]), Some((0.0, 0.0)));
    }

    #[test]
    fn a_lost_or_broken_window_is_not_moved_by_rolling_out() {
        let screen = Screen {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
            scale: 1.0,
        };
        let lost = Frame {
            x: -5000.0,
            y: 100.0,
            width: 320.0,
            height: ROLLED_HEIGHT,
        };
        assert_eq!(unrolled_place(&lost, 400.0, &[screen]), None);
        let broken = Frame {
            x: f64::NAN,
            ..lost
        };
        assert_eq!(unrolled_place(&broken, 400.0, &[screen]), None);
    }

    #[test]
    fn rolled_up_notes_are_arranged_with_their_own_small_height() {
        let screen = Screen {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 400.0,
            scale: 1.0,
        };
        let rolled = Note {
            frame: Frame {
                x: 0.0,
                y: 0.0,
                width: 300.0,
                height: ROLLED_HEIGHT,
            },
            width: 300.0,
            height: ROLLED_HEIGHT,
        };
        let places = arrange(&[rolled, rolled, rolled], &screen);
        // All three fit one column: 16 + 36 + 12 + 36 + 12 + 36 < 400 - 16.
        assert!(places.iter().all(|(x, _)| *x == places[0].0));
        assert_eq!(places[1].1, 16.0 + ROLLED_HEIGHT + ARRANGE_GAP);
    }
}
