//! Draws the shapes of `crate::icons` with GDI: the line icons into a square box, Hangar Drive's
//! logo with its badge. GDI has no anti-aliasing, so small strokes show their pixels; the shapes
//! keep their places and widths.

use windows::Win32::Foundation::RECT;

use super::paint::Canvas;
use crate::icons::{badge_shapes, logo, shapes, Badge, Icon, Point, Shape, BADGE_STROKE, STROKE};
use crate::theme::Color;

/// A view box mapped onto a box of the window.
#[derive(Clone, Copy)]
struct Map {
    left: f32,
    top: f32,
    scale: f32,
}

impl Map {
    fn new(rect: RECT, view: f32) -> Map {
        let size = (rect.right - rect.left).min(rect.bottom - rect.top) as f32;
        Map {
            left: rect.left as f32 + ((rect.right - rect.left) as f32 - size) / 2.0,
            top: rect.top as f32 + ((rect.bottom - rect.top) as f32 - size) / 2.0,
            scale: size / view,
        }
    }

    fn point(self, (x, y): Point) -> (f32, f32) {
        (self.left + x * self.scale, self.top + y * self.scale)
    }

    fn rect(self, x: f32, y: f32, w: f32, h: f32) -> RECT {
        let (l, t) = self.point((x, y));
        let (r, b) = self.point((x + w, y + h));
        RECT {
            left: l.round() as i32,
            top: t.round() as i32,
            right: r.round() as i32,
            bottom: b.round() as i32,
        }
    }
}

fn draw_shapes(canvas: &Canvas<'_>, list: &[Shape], map: Map, stroke: f32, color: Color) {
    let width = (stroke * map.scale).max(1.0);
    let half = stroke / 2.0;
    for shape in list {
        match shape {
            Shape::Path(points) => {
                let points: Vec<(f32, f32)> = points.iter().map(|&p| map.point(p)).collect();
                canvas.polyline(&points, width, color);
            }
            Shape::Dot { center, r } => {
                // Filled and stroked: the stroke's outer half adds to the radius.
                let r = r + half;
                canvas.fill_ellipse(
                    map.rect(center.0 - r, center.1 - r, 2.0 * r, 2.0 * r),
                    color,
                );
            }
            Shape::Frame { x, y, w, h, r } => {
                // GDI draws the pen inside the frame, SVG on the line: grown by half a stroke.
                let outer = map.rect(x - half, y - half, w + stroke, h + stroke);
                let radius = ((r + half) * map.scale).round() as i32;
                canvas.stroke_round_rect(outer, radius, width.round() as i32, color);
            }
        }
    }
}

/// A 16 × 16 line icon centered in `rect`.
pub fn draw_icon(canvas: &Canvas<'_>, icon: Icon, rect: RECT, color: Color) {
    draw_shapes(canvas, &shapes(icon), Map::new(rect, 16.0), STROKE, color);
}

/// The badge's colors: its circle, its sign, and the ring in the color of what lies under it.
#[derive(Clone, Copy)]
pub struct BadgeTone {
    pub fill: Color,
    pub sign: Color,
    pub ground: Color,
}

/// Hangar Drive's logo filling `rect`, with `badge` on its lower right corner (8 px, 3 px past
/// the logo, a 1.5 px ring in the ground's color), `px` the device pixels of one CSS pixel.
pub fn draw_logo(canvas: &Canvas<'_>, rect: RECT, badge: Option<(Badge, BadgeTone)>, px: f32) {
    let map = Map::new(rect, logo::VIEW);
    let tile = map.rect(0.0, 0.0, logo::VIEW, logo::VIEW);
    let radius = (logo::TILE_RADIUS * map.scale).round() as i32;
    canvas.fill_round_rect(tile, radius, Color::hex(logo::TILE));
    let scaled = |polygons: Vec<Vec<Point>>| -> Vec<Vec<(f32, f32)>> {
        polygons
            .into_iter()
            .map(|p| p.into_iter().map(|q| map.point(q)).collect())
            .collect()
    };
    canvas.fill_polygons(&scaled(logo::d()), Color::hex(logo::D));
    canvas.fill_polygons(&scaled(logo::blocks()), Color::hex(logo::BLOCKS));
    let Some((badge, tone)) = badge else {
        return;
    };
    let size = 8.0 * px;
    let right = tile.right as f32 + 3.0 * px;
    let bottom = tile.bottom as f32 + 3.0 * px;
    let ring = 1.5 * px;
    let round = |v: f32| v.round() as i32;
    canvas.fill_ellipse(
        RECT {
            left: round(right - size - ring),
            top: round(bottom - size - ring),
            right: round(right + ring),
            bottom: round(bottom + ring),
        },
        tone.ground,
    );
    let circle = RECT {
        left: round(right - size),
        top: round(bottom - size),
        right: round(right),
        bottom: round(bottom),
    };
    canvas.fill_ellipse(circle, tone.fill);
    draw_shapes(
        canvas,
        &badge_shapes(badge),
        Map::new(circle, 8.0),
        BADGE_STROKE,
        tone.sign,
    );
}
