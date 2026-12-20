//! Docking a sticky note to edges while it is dragged (ADR 0034). Pure: the window code passes in
//! the rectangle the system proposes for the moving window, the work area of its monitor and the
//! rectangles of the other visible notes, all in physical pixels, and gets the place to use.
//!
//! [`snap_move`] keeps nothing between calls: the same inputs give the same place. That alone does
//! not make a drag free of sticking, though. The system builds the next rectangle it proposes on
//! the one the window procedure last changed (Wine's `defwnd.c` and ReactOS's `nonclient.c` both
//! do), so docking that rectangle would pull a slowly dragged note back every time. The window code
//! therefore docks the place the pointer asks for ([`Grip`]), never the proposal.

use crate::bounds::Frame;

/// How close an edge must come to be pulled onto another one, in logical pixels. The window code
/// multiplies it with the scale of the monitor the note is on.
pub const SNAP_DISTANCE: f64 = 10.0;

/// The reach in physical pixels on a monitor of `scale`; a broken scale counts as 1.
pub fn reach(scale: f64) -> f64 {
    let scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    SNAP_DISTANCE * scale
}

fn finite(frame: &Frame) -> bool {
    [frame.x, frame.y, frame.width, frame.height]
        .iter()
        .all(|v| v.is_finite())
        && frame.width > 0.0
        && frame.height > 0.0
}

/// Whether the ranges `[a, a + a_len]` and `[b, b + b_len]` come within `reach` of each other.
fn near(a: f64, a_len: f64, b: f64, b_len: f64, reach: f64) -> bool {
    a - reach <= b + b_len && b - reach <= a + a_len
}

/// The start of a range of `len` that moves it onto the closest of `candidates` within `reach`,
/// else `start`. The first of equally close candidates wins, so the work area beats a note.
fn pulled(start: f64, candidates: &[f64], reach: f64) -> f64 {
    let mut best: Option<(f64, f64)> = None;
    for &candidate in candidates {
        let gap = (candidate - start).abs();
        if gap <= reach && best.is_none_or(|(closest, _)| gap < closest) {
            best = Some((gap, candidate));
        }
    }
    best.map_or(start, |(_, place)| place)
}

/// The top left corner for the moving window `moving`: pulled onto the edges of `work` (the work
/// area of its monitor, without the taskbar) and onto the edges of the `others`, each axis on its
/// own and by at most `reach`. A note's edges count only for notes that lie next to it on the
/// other axis, within the reach: its left edge docks to another's right edge (side by side) or
/// aligns with its left edge, and alike for the other three. Anything that is not finite leaves
/// the place as proposed.
pub fn snap_move(moving: &Frame, work: &Frame, others: &[Frame], reach: f64) -> (f64, f64) {
    let as_proposed = (moving.x, moving.y);
    if !finite(moving) || !(reach.is_finite() && reach > 0.0) {
        return as_proposed;
    }
    let mut xs: Vec<f64> = Vec::new();
    let mut ys: Vec<f64> = Vec::new();
    if finite(work) {
        xs.extend([work.x, work.x + work.width - moving.width]);
        ys.extend([work.y, work.y + work.height - moving.height]);
    }
    for other in others.iter().filter(|o| finite(o)) {
        if near(moving.y, moving.height, other.y, other.height, reach) {
            xs.extend([
                other.x + other.width,
                other.x - moving.width,
                other.x,
                other.x + other.width - moving.width,
            ]);
        }
        if near(moving.x, moving.width, other.x, other.width, reach) {
            ys.extend([
                other.y + other.height,
                other.y - moving.height,
                other.y,
                other.y + other.height - moving.height,
            ]);
        }
    }
    (pulled(moving.x, &xs, reach), pulled(moving.y, &ys, reach))
}

/// The invisible part of a window's rectangle, in physical pixels: the system's rectangle of a
/// window with a shadow or a sizing frame (`GetWindowRect`) is larger than what the eye sees
/// (DWM's extended frame bounds), and docking has to meet the visible edges.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Margins {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Margins {
    /// The margins of a window whose whole rectangle is `outer` and whose visible one is `inner`;
    /// a visible rectangle that does not lie inside gives no margin on that side.
    pub fn between(outer: &Frame, inner: &Frame) -> Self {
        if !finite(outer) || !finite(inner) {
            return Self::default();
        }
        let side = |value: f64| {
            if value.is_finite() {
                value.max(0.0)
            } else {
                0.0
            }
        };
        Self {
            left: side(inner.x - outer.x),
            top: side(inner.y - outer.y),
            right: side((outer.x + outer.width) - (inner.x + inner.width)),
            bottom: side((outer.y + outer.height) - (inner.y + inner.height)),
        }
    }

    fn inside(&self, frame: &Frame) -> Option<Frame> {
        let visible = Frame {
            x: frame.x + self.left,
            y: frame.y + self.top,
            width: frame.width - self.left - self.right,
            height: frame.height - self.top - self.bottom,
        };
        finite(&visible).then_some(visible)
    }
}

/// Where the pointer holds a window during a drag: the offset from the window's top left corner.
/// The system builds each proposed rectangle on the one that the window procedure changed last,
/// so docking onto that rectangle would never let go of an edge when the pointer moves slowly.
/// The wanted place is instead always the pointer's position minus this offset, which does not
/// depend on anything the docking did before.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grip {
    dx: f64,
    dy: f64,
}

impl Grip {
    /// The pointer at `cursor` holds the window at `window`.
    pub fn hold(cursor: (f64, f64), window: &Frame) -> Self {
        Self {
            dx: cursor.0 - window.x,
            dy: cursor.1 - window.y,
        }
    }

    /// The top left corner the pointer asks for, whatever the system proposed.
    pub fn wanted(&self, cursor: (f64, f64)) -> (f64, f64) {
        (cursor.0 - self.dx, cursor.1 - self.dy)
    }
}

/// [`snap_move`] for a window whose rectangle has an invisible border: `moving` is the whole
/// rectangle of the window at the wanted place, `others` are the other notes' visible rectangles,
/// `work` the monitor's work area. Returns the top left corner of the whole rectangle.
pub fn dock(
    moving: &Frame,
    margins: &Margins,
    work: &Frame,
    others: &[Frame],
    reach: f64,
) -> (f64, f64) {
    let Some(visible) = margins.inside(moving) else {
        return (moving.x, moving.y);
    };
    let (x, y) = snap_move(&visible, work, others, reach);
    (x - margins.left, y - margins.top)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Frame = Frame {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1040.0,
    };

    fn at(x: f64, y: f64) -> Frame {
        Frame {
            x,
            y,
            width: 300.0,
            height: 200.0,
        }
    }

    #[test]
    fn the_reach_follows_the_scale_of_the_monitor() {
        assert_eq!(reach(1.0), 10.0);
        assert_eq!(reach(1.5), 15.0);
        assert_eq!(reach(2.0), 20.0);
        assert_eq!(reach(0.0), 10.0);
        assert_eq!(reach(f64::NAN), 10.0);
    }

    #[test]
    fn a_note_near_the_edges_of_the_work_area_docks_to_them() {
        assert_eq!(snap_move(&at(7.0, 6.0), &WORK, &[], 10.0), (0.0, 0.0));
        // Right and bottom edge: 1920 - 300 and 1040 - 200.
        assert_eq!(
            snap_move(&at(1612.0, 834.0), &WORK, &[], 10.0),
            (1620.0, 840.0)
        );
    }

    #[test]
    fn a_note_beyond_the_reach_stays_where_it_is() {
        assert_eq!(snap_move(&at(11.0, 11.0), &WORK, &[], 10.0), (11.0, 11.0));
        assert_eq!(snap_move(&at(10.0, 10.0), &WORK, &[], 10.0), (0.0, 0.0));
    }

    #[test]
    fn each_axis_docks_on_its_own() {
        assert_eq!(snap_move(&at(4.0, 400.0), &WORK, &[], 10.0), (0.0, 400.0));
        assert_eq!(snap_move(&at(400.0, 4.0), &WORK, &[], 10.0), (400.0, 0.0));
    }

    #[test]
    fn a_note_docks_beside_and_above_another() {
        let other = at(500.0, 300.0);
        // Left edge to the other's right edge (800), top aligned with its top.
        assert_eq!(
            snap_move(&at(806.0, 296.0), &WORK, &[other], 10.0),
            (800.0, 300.0)
        );
        // Right edge to the other's left edge (500 - 300).
        assert_eq!(
            snap_move(&at(194.0, 303.0), &WORK, &[other], 10.0),
            (200.0, 300.0)
        );
        // Stacked: below (500) and above (300 - 200).
        assert_eq!(
            snap_move(&at(503.0, 505.0), &WORK, &[other], 10.0),
            (500.0, 500.0)
        );
        assert_eq!(
            snap_move(&at(495.0, 94.0), &WORK, &[other], 10.0),
            (500.0, 100.0)
        );
    }

    #[test]
    fn a_note_docks_to_another_only_where_they_are_side_by_side() {
        // Level with the other's right edge, but 150 pixels below it: nothing to dock to.
        let other = at(500.0, 100.0);
        assert_eq!(
            snap_move(&at(806.0, 450.0), &WORK, &[other], 10.0),
            (806.0, 450.0)
        );
    }

    #[test]
    fn a_note_a_little_apart_still_docks_to_the_next_one() {
        // 6 pixels clear of the other's bottom edge: it counts as next to it.
        let other = at(500.0, 100.0);
        assert_eq!(
            snap_move(&at(804.0, 306.0), &WORK, &[other], 10.0),
            (800.0, 300.0)
        );
    }

    #[test]
    fn the_closer_edge_wins_and_the_work_area_wins_a_tie() {
        let other = at(0.0, 300.0);
        // Left edge 4 from the work area's edge, 4 from nothing else: work area.
        assert_eq!(snap_move(&at(4.0, 305.0), &WORK, &[other], 10.0).0, 0.0);
        // Between the work area's edge (6 away) and a note's right edge (301 + 3 = 303 -> 3 away).
        let narrow = Frame {
            width: 6.0,
            ..at(0.0, 300.0)
        };
        assert_eq!(
            snap_move(&at(9.0, 300.0), &WORK, &[narrow], 10.0).0,
            6.0,
            "the note's edge at 6 is 3 away, the work area's at 0 is 9 away"
        );
        let tie = Frame {
            width: 10.0,
            ..at(0.0, 300.0)
        };
        // 5 from the work area (0) and 5 from the note's right edge (10): the work area wins.
        assert_eq!(snap_move(&at(5.0, 300.0), &WORK, &[tie], 10.0).0, 0.0);
    }

    #[test]
    fn snap_move_itself_keeps_nothing_between_calls() {
        // A pointer that moves away and back gets the same answers: nothing is remembered.
        let other = at(500.0, 300.0);
        let first = snap_move(&at(806.0, 296.0), &WORK, &[other], 10.0);
        let away = snap_move(&at(830.0, 296.0), &WORK, &[other], 10.0);
        let again = snap_move(&at(806.0, 296.0), &WORK, &[other], 10.0);
        assert_eq!(first, again);
        assert_eq!(away, (830.0, 296.0));
    }

    #[test]
    fn a_scaled_reach_docks_from_further_away() {
        assert_eq!(snap_move(&at(14.0, 14.0), &WORK, &[], 10.0), (14.0, 14.0));
        assert_eq!(snap_move(&at(14.0, 14.0), &WORK, &[], 15.0), (0.0, 0.0));
    }

    #[test]
    fn a_note_larger_than_the_work_area_docks_to_its_left_edge_only() {
        let big = Frame {
            width: 2000.0,
            height: 1100.0,
            ..at(3.0, 4.0)
        };
        // The right-edge candidates (-80 and -60) are far away.
        assert_eq!(snap_move(&big, &WORK, &[], 10.0), (0.0, 0.0));
    }

    #[test]
    fn broken_input_leaves_the_place_as_proposed() {
        let nan = Frame {
            x: f64::NAN,
            ..at(0.0, 0.0)
        };
        assert!(snap_move(&nan, &WORK, &[], 10.0).0.is_nan());
        assert_eq!(snap_move(&at(4.0, 4.0), &WORK, &[], f64::NAN), (4.0, 4.0));
        assert_eq!(snap_move(&at(4.0, 4.0), &WORK, &[], 0.0), (4.0, 4.0));
        let bad_work = Frame {
            width: f64::INFINITY,
            ..WORK
        };
        let bad_other = Frame {
            x: f64::NAN,
            ..at(0.0, 0.0)
        };
        assert_eq!(
            snap_move(&at(4.0, 4.0), &bad_work, &[bad_other], 10.0),
            (4.0, 4.0)
        );
    }

    #[test]
    fn the_pointer_decides_not_the_proposal_so_a_slow_drag_gets_free() {
        // The pointer holds the note 100 px right of its left edge, which is 4 px from the work
        // area's edge. Every step moves the pointer by one pixel; the system proposes the last
        // answer plus that step (what Wine and ReactOS do).
        let window = at(4.0, 300.0);
        let grip = Grip::hold((104.0, 350.0), &window);
        let mut proposal_based = (4.0, 300.0);
        let mut free_at = None;
        for step in 0..40 {
            let cursor = (104.0 + f64::from(step), 350.0);
            // The old way: docks the system's proposal, which already holds the last answer.
            let proposed = at(proposal_based.0 + 1.0, 300.0);
            proposal_based = snap_move(&proposed, &WORK, &[], 10.0);
            // The new way: docks what the pointer asks for.
            let wanted = grip.wanted(cursor);
            let docked = dock(
                &at(wanted.0, wanted.1),
                &Margins::default(),
                &WORK,
                &[],
                10.0,
            );
            if wanted.0 - 0.0 > 10.0 && free_at.is_none() {
                free_at = Some((step, docked.0));
            }
        }
        assert_eq!(
            proposal_based.0, 0.0,
            "the old way is still stuck at the edge"
        );
        // Once the pointer asks for more than 10 px from the edge, the note is where it asks.
        assert_eq!(free_at, Some((7, 11.0)));
    }

    #[test]
    fn the_wanted_place_is_the_pointer_minus_its_hold() {
        let grip = Grip::hold((130.0, 80.0), &at(100.0, 50.0));
        assert_eq!(grip.wanted((130.0, 80.0)), (100.0, 50.0));
        assert_eq!(grip.wanted((250.0, 60.0)), (220.0, 30.0));
    }

    #[test]
    fn margins_are_the_difference_of_the_two_rectangles() {
        let outer = Frame {
            x: 100.0,
            y: 100.0,
            width: 336.0,
            height: 249.0,
        };
        let inner = Frame {
            x: 108.0,
            y: 101.0,
            width: 320.0,
            height: 240.0,
        };
        assert_eq!(
            Margins::between(&outer, &inner),
            Margins {
                left: 8.0,
                top: 1.0,
                right: 8.0,
                bottom: 8.0
            }
        );
        let off = Frame {
            x: f64::NAN,
            ..inner
        };
        assert_eq!(Margins::between(&outer, &off), Margins::default());
    }

    const BORDER: Margins = Margins {
        left: 8.0,
        top: 1.0,
        right: 8.0,
        bottom: 8.0,
    };

    #[test]
    fn a_note_with_an_invisible_border_docks_its_visible_edge_to_the_screen_edge() {
        // Visible left edge 4 px from the work area, so the whole rectangle starts at -4.
        let moving = Frame {
            x: -4.0,
            y: 299.0,
            width: 336.0,
            height: 249.0,
        };
        assert_eq!(dock(&moving, &BORDER, &WORK, &[], 10.0), (-8.0, 299.0));
        // Bottom edge: visible bottom 1048 - 8 = ... 5 px above the work area's bottom (1040).
        let low = Frame {
            x: 500.0,
            y: 1040.0 - 5.0 - 240.0 - 1.0,
            width: 336.0,
            height: 249.0,
        };
        let (_, y) = dock(&low, &BORDER, &WORK, &[], 10.0);
        assert_eq!(y + BORDER.top + 240.0, 1040.0);
    }

    #[test]
    fn two_notes_with_invisible_borders_meet_without_a_gap() {
        // The other note's visible rectangle (what the window code passes) ends at x = 820.
        let other = Frame {
            x: 500.0,
            y: 300.0,
            width: 320.0,
            height: 240.0,
        };
        // The moving note's visible left edge is 6 px right of that: whole rectangle at 818.
        let moving = Frame {
            x: 818.0,
            y: 303.0,
            width: 336.0,
            height: 249.0,
        };
        let (x, y) = dock(&moving, &BORDER, &WORK, &[other], 10.0);
        assert_eq!(x + BORDER.left, 820.0, "visible edges touch");
        assert_eq!(y + BORDER.top, 300.0, "tops line up");
    }
}
