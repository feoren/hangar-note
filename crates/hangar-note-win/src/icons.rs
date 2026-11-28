//! The line icons of `src/icons.tsx` the sticky note draws itself (the menu's "…", the check mark,
//! the formatting bar's lists, the line numbers switch, the cloud of a synced note) and Hangar
//! Drive's logo with its badges, as plain shapes in their own view box. `win::icons` draws them
//! with GDI; here they stay free of Windows types, so their numbers are tested.
//!
//! The logo is Hangar Drive's app icon (`assets/hangar-drive/hangar-drive.svg`, MIT, see the
//! `NOTICE.md` beside it); a test reads that file, so the shapes below cannot drift from it.

/// A point in the view box of its icon.
pub type Point = (f32, f32);

/// One stroke or fill of an icon.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// Connected lines, stroked with round ends.
    Path(Vec<Point>),
    /// A dot of radius `r`, filled and stroked as `<circle fill="currentColor">` is.
    Dot { center: Point, r: f32 },
    /// A stroked rectangle with round corners.
    Frame {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
    },
}

/// The icons, each in a 16 × 16 view box stroked 1.5 wide (`src/icons.tsx`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    More,
    Check,
    Bullet,
    Task,
    LineNumbers,
    CloudCheck,
}

/// The stroke width of the 16 × 16 icons.
pub const STROKE: f32 = 1.5;

pub fn shapes(icon: Icon) -> Vec<Shape> {
    use Shape::{Dot, Frame, Path};
    match icon {
        Icon::More => vec![
            Dot {
                center: (3.5, 8.0),
                r: 0.6,
            },
            Dot {
                center: (8.0, 8.0),
                r: 0.6,
            },
            Dot {
                center: (12.5, 8.0),
                r: 0.6,
            },
        ],
        Icon::Check => vec![Path(vec![(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)])],
        Icon::Bullet => vec![
            Dot {
                center: (3.0, 4.5),
                r: 0.7,
            },
            Dot {
                center: (3.0, 11.5),
                r: 0.7,
            },
            Path(vec![(6.0, 4.5), (13.5, 4.5)]),
            Path(vec![(6.0, 11.5), (13.5, 11.5)]),
        ],
        Icon::Task => vec![
            Frame {
                x: 2.0,
                y: 2.5,
                w: 4.0,
                h: 4.0,
                r: 1.0,
            },
            Path(vec![(2.8, 11.6), (4.0, 12.8), (6.2, 10.2)]),
            Path(vec![(8.5, 4.5), (13.5, 4.5)]),
            Path(vec![(8.5, 11.5), (13.5, 11.5)]),
        ],
        Icon::LineNumbers => vec![
            Path(vec![(2.5, 4.0), (3.5, 4.0)]),
            Path(vec![(2.5, 8.0), (3.5, 8.0)]),
            Path(vec![(2.5, 12.0), (3.5, 12.0)]),
            Path(vec![(6.5, 4.0), (13.5, 4.0)]),
            Path(vec![(6.5, 8.0), (13.5, 8.0)]),
            Path(vec![(6.5, 12.0), (11.0, 12.0)]),
        ],
        Icon::CloudCheck => {
            // "M4.5 12.75h7a3 3 0 0 0 .55-5.95 4.25 4.25 0 0 0-8.2 1.15 2.5 2.5 0 0 0 .65 4.8z":
            // a line and three arcs drawn the short way round, against the clock.
            let mut outline = vec![(4.5, 12.75), (11.5, 12.75)];
            outline.extend(arc((11.5, 12.75), (12.05, 6.8), 3.0));
            outline.extend(arc((12.05, 6.8), (3.85, 7.95), 4.25));
            outline.extend(arc((3.85, 7.95), (4.5, 12.75), 2.5));
            vec![
                Path(outline),
                Path(vec![(5.9, 9.4), (7.3, 10.8), (10.1, 7.9)]),
            ]
        }
    }
}

/// The points of an SVG arc of a circle of radius `r` from `from` to `to` with both flags 0 (the
/// short way, against the clock in screen coordinates), without `from`, in steps of at most
/// 15 degrees.
pub fn arc(from: Point, to: Point, r: f32) -> Vec<Point> {
    let (dx, dy) = ((to.0 - from.0) / 2.0, (to.1 - from.1) / 2.0);
    let half = (dx * dx + dy * dy).sqrt();
    if half == 0.0 {
        return vec![to];
    }
    // A radius too small for the chord grows to it, as SVG does.
    let r = r.max(half);
    let mid = (from.0 + dx, from.1 + dy);
    let offset = (r * r - half * half).max(0.0).sqrt();
    // SVG's center for equal flags (large 0, sweep 0): the minus sign of its endpoint formula.
    let (nx, ny) = (dy / half, -dx / half);
    let center = (mid.0 + nx * offset, mid.1 + ny * offset);
    let start = (from.1 - center.1).atan2(from.0 - center.0);
    let end = (to.1 - center.1).atan2(to.0 - center.0);
    let mut sweep = end - start;
    // Against the clock on screen is a falling angle.
    while sweep > 0.0 {
        sweep -= std::f32::consts::TAU;
    }
    while sweep < -std::f32::consts::TAU {
        sweep += std::f32::consts::TAU;
    }
    let steps = ((sweep.abs() / 15f32.to_radians()).ceil() as usize).max(1);
    (1..=steps)
        .map(|k| {
            let a = start + sweep * k as f32 / steps as f32;
            (center.0 + r * a.cos(), center.1 + r * a.sin())
        })
        .collect()
}

/// The sign on the logo's corner, in an 8 × 8 view box stroked 1.4 wide (`Badge` in
/// `src/DriveSign.tsx`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    Synced,
    Quiet,
    Problem,
}

pub const BADGE_STROKE: f32 = 1.4;

pub fn badge_shapes(badge: Badge) -> Vec<Shape> {
    use Shape::Path;
    match badge {
        Badge::Synced => vec![Path(vec![(2.2, 4.2), (3.4, 5.3), (5.8, 2.7)])],
        Badge::Quiet => vec![Path(vec![(4.0, 2.2), (4.0, 4.0), (5.2, 4.8)])],
        Badge::Problem => vec![
            Path(vec![(4.0, 2.0), (4.0, 4.2)]),
            Path(vec![(4.0, 5.9), (4.0, 5.91)]),
        ],
    }
}

/// Hangar Drive's logo in its 256 × 256 view box: the dark tile, the folded D (with its hole) and
/// the two light blocks, each with its color as `0xRRGGBB`.
pub mod logo {
    use super::Point;

    pub const VIEW: f32 = 256.0;
    /// `<rect width="256" height="256" rx="56" fill="#141a24"/>`.
    pub const TILE_RADIUS: f32 = 56.0;
    pub const TILE: u32 = 0x141a24;
    pub const D: u32 = 0x4fd1a5;
    pub const BLOCKS: u32 = 0xf2e3c6;

    /// The D's outline and its hole, filled with the even-odd rule.
    pub fn d() -> Vec<Vec<Point>> {
        vec![
            vec![
                (40.0, 72.0),
                (80.0, 58.0),
                (160.0, 58.0),
                (216.0, 114.0),
                (216.0, 158.0),
                (174.0, 200.0),
                (40.0, 200.0),
            ],
            vec![
                (80.0, 98.0),
                (80.0, 160.0),
                (158.0, 160.0),
                (176.0, 142.0),
                (176.0, 130.0),
                (144.0, 98.0),
            ],
        ]
    }

    pub fn blocks() -> Vec<Vec<Point>> {
        vec![
            vec![
                (104.0, 112.0),
                (128.0, 112.0),
                (128.0, 128.0),
                (104.0, 128.0),
            ],
            vec![
                (136.0, 136.0),
                (160.0, 136.0),
                (160.0, 152.0),
                (136.0, 152.0),
            ],
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOGO_SVG: &str = include_str!("../assets/hangar-drive/hangar-drive.svg");

    /// The polygons of an SVG path made of absolute `M`, `L`, `H`, `V` and `Z` commands.
    fn polygons(d: &str) -> Vec<Vec<Point>> {
        let mut out: Vec<Vec<Point>> = Vec::new();
        let mut at = (0.0f32, 0.0f32);
        let mut command = ' ';
        let mut numbers: Vec<f32> = Vec::new();
        let flush =
            |command: char, numbers: &mut Vec<f32>, at: &mut Point, out: &mut Vec<Vec<Point>>| {
                match command {
                    'M' => {
                        *at = (numbers[0], numbers[1]);
                        out.push(vec![*at]);
                    }
                    'L' => {
                        *at = (numbers[0], numbers[1]);
                        out.last_mut().unwrap().push(*at);
                    }
                    'H' => {
                        at.0 = numbers[0];
                        out.last_mut().unwrap().push(*at);
                    }
                    'V' => {
                        at.1 = numbers[0];
                        out.last_mut().unwrap().push(*at);
                    }
                    _ => {}
                }
                numbers.clear();
            };
        let mut word = String::new();
        for c in d.chars().chain(std::iter::once(' ')) {
            if c.is_ascii_digit() || c == '.' {
                word.push(c);
                continue;
            }
            if !word.is_empty() {
                numbers.push(word.parse().unwrap());
                word.clear();
            }
            if c.is_ascii_alphabetic() {
                if command != ' ' {
                    flush(command, &mut numbers, &mut at, &mut out);
                }
                command = c;
            }
        }
        flush(command, &mut numbers, &mut at, &mut out);
        out
    }

    fn attribute<'a>(svg: &'a str, element: &str, name: &str) -> Vec<&'a str> {
        svg.split(&format!("<{element} "))
            .skip(1)
            .filter_map(|rest| {
                let start = rest.find(&format!("{name}=\""))? + name.len() + 2;
                let end = start + rest[start..].find('"')?;
                Some(&rest[start..end])
            })
            .collect()
    }

    #[test]
    fn the_logo_is_the_bundled_svg() {
        assert_eq!(attribute(LOGO_SVG, "rect", "rx"), ["56"]);
        assert_eq!(attribute(LOGO_SVG, "rect", "fill"), ["#141a24"]);
        let paths = attribute(LOGO_SVG, "path", "d");
        let fills = attribute(LOGO_SVG, "path", "fill");
        assert_eq!(fills, ["#4fd1a5", "#f2e3c6"]);
        assert_eq!(attribute(LOGO_SVG, "path", "fill-rule"), ["evenodd"]);
        assert_eq!(polygons(paths[0]), logo::d());
        assert_eq!(polygons(paths[1]), logo::blocks());
        assert_eq!(format!("#{:06x}", logo::D), fills[0]);
        assert_eq!(format!("#{:06x}", logo::BLOCKS), fills[1]);
        assert_eq!(format!("#{:06x}", logo::TILE), "#141a24");
    }

    /// While the Tauri app exists its copy of the logo is the same file.
    #[test]
    fn the_logo_matches_the_tauri_apps_copy() {
        let tauri = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../src/assets/hangar-drive/hangar-drive.svg");
        if let Ok(theirs) = std::fs::read_to_string(tauri) {
            assert_eq!(theirs, LOGO_SVG);
        }
    }

    fn close(a: Point, b: Point) -> bool {
        (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
    }

    #[test]
    fn an_arc_ends_where_it_should_on_its_circle() {
        // A half circle of radius 1 from (0, 0) to (2, 0): against the clock on screen it goes
        // from 9 o clock through 6 o clock, below the chord (y > 0).
        let points = arc((0.0, 0.0), (2.0, 0.0), 1.0);
        assert!(close(*points.last().unwrap(), (2.0, 0.0)));
        assert!(points
            .iter()
            .all(|&(x, y)| ((x - 1.0).powi(2) + y * y - 1.0).abs() < 1e-3));
        assert!(points.iter().any(|&(_, y)| y > 0.5));
        // The cloud's right arc keeps to radius 3 and ends at its point.
        let right = arc((11.5, 12.75), (12.05, 6.8), 3.0);
        assert!(close(*right.last().unwrap(), (12.05, 6.8)));
        // It bulges to the right of the chord, as the cloud's outline does.
        assert!(right.iter().any(|&(x, _)| x > 13.5));
        assert_eq!(arc((1.0, 1.0), (1.0, 1.0), 2.0), [(1.0, 1.0)]);
    }

    #[test]
    fn every_icon_stays_in_its_view_box() {
        for icon in [
            Icon::More,
            Icon::Check,
            Icon::Bullet,
            Icon::Task,
            Icon::LineNumbers,
            Icon::CloudCheck,
        ] {
            for shape in shapes(icon) {
                let points: Vec<Point> = match shape {
                    Shape::Path(p) => p,
                    Shape::Dot { center, .. } => vec![center],
                    Shape::Frame { x, y, w, h, .. } => vec![(x, y), (x + w, y + h)],
                };
                for (x, y) in points {
                    assert!(
                        (0.0..=16.0).contains(&x) && (0.0..=16.0).contains(&y),
                        "{icon:?}"
                    );
                }
            }
        }
        for badge in [Badge::Synced, Badge::Quiet, Badge::Problem] {
            assert!(!badge_shapes(badge).is_empty());
        }
    }
}
