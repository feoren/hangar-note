//! DPI arithmetic: logical pixels (the CSS px of the Tauri app, 96 per inch) to device pixels and
//! back. Every size in this crate is written in logical pixels and converted at the last moment,
//! so a window that moves to a monitor of another scale only needs its new DPI.

/// The DPI at 100 % scaling.
pub const BASE_DPI: u32 = 96;

/// The DPI of one window, as `GetDpiForWindow` or `WM_DPICHANGED` report it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dpi(u32);

impl Dpi {
    pub const BASE: Dpi = Dpi(BASE_DPI);

    /// `GetDpiForWindow` returns 0 for a window that is gone; that is read as 100 %.
    pub fn new(dpi: u32) -> Self {
        if dpi == 0 {
            Self::BASE
        } else {
            Dpi(dpi)
        }
    }

    /// The DPI that `WM_DPICHANGED` carries in the high word of `wParam`. The low word holds the
    /// X axis; both are the same for Per-Monitor v2 windows.
    pub fn from_dpichanged_wparam(wparam: usize) -> Self {
        Self::new(((wparam >> 16) & 0xffff) as u32)
    }

    pub fn get(self) -> u32 {
        self.0
    }

    /// The scale in percent, rounded, for display (96 → 100, 144 → 150).
    pub fn percent(self) -> u32 {
        (self.0 * 100 + BASE_DPI / 2) / BASE_DPI
    }

    /// Logical to device pixels, rounded half away from zero as `MulDiv` does.
    pub fn px(self, logical: i32) -> i32 {
        mul_div(logical, self.0, BASE_DPI)
    }

    /// Logical to device pixels for fractional sizes (font sizes, radii).
    pub fn px_f(self, logical: f32) -> i32 {
        (logical * self.0 as f32 / BASE_DPI as f32).round() as i32
    }

    /// A line width or gap that must stay visible: at least one device pixel.
    pub fn line(self, logical: i32) -> i32 {
        self.px(logical).max(1)
    }

    /// Device to logical pixels, for storing bounds the Tauri app can read (`meta.json` keeps
    /// logical pixels, see the parity list's "Monitors").
    pub fn logical(self, device: i32) -> i32 {
        mul_div(device, BASE_DPI, self.0)
    }

    /// The `lfHeight` of a GDI font for a CSS font size: negative, so GDI matches the character
    /// height (the CSS `font-size`) rather than the cell height.
    pub fn font_height(self, css_px: f32) -> i32 {
        -self.px_f(css_px).max(1)
    }
}

/// The smallest sticky note in device pixels (`WM_GETMINMAXINFO`), from the core's logical minimum
/// that the Tauri app uses as well, so both keep the same limit.
pub fn sticky_min_size(dpi: Dpi) -> (i32, i32) {
    use hangar_note_core::bounds::{MIN_HEIGHT, MIN_WIDTH};
    (dpi.px_f(MIN_WIDTH as f32), dpi.px_f(MIN_HEIGHT as f32))
}

fn mul_div(value: i32, numerator: u32, denominator: u32) -> i32 {
    let product = i64::from(value) * i64::from(numerator);
    let d = i64::from(denominator.max(1));
    let rounded = if product >= 0 {
        (product + d / 2) / d
    } else {
        (product - d / 2) / d
    };
    rounded.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_dpi_keeps_logical_pixels() {
        assert_eq!(Dpi::BASE.px(420), 420);
        assert_eq!(Dpi::BASE.logical(420), 420);
        assert_eq!(Dpi::BASE.percent(), 100);
    }

    #[test]
    fn common_scales_round_like_muldiv() {
        let s125 = Dpi::new(120);
        let s150 = Dpi::new(144);
        let s175 = Dpi::new(168);
        assert_eq!(s125.px(52), 65);
        assert_eq!(s150.px(52), 78);
        assert_eq!(s175.px(52), 91);
        // 23 × 1.25 = 28.75, 13 × 1.75 = 22.75, 1 × 1.25 = 1.25.
        assert_eq!(s125.px(23), 29);
        assert_eq!(s175.px(13), 23);
        assert_eq!(s125.px(1), 1);
        assert_eq!(
            [s125.percent(), s150.percent(), s175.percent()],
            [125, 150, 175]
        );
    }

    #[test]
    fn negative_values_round_away_from_zero() {
        assert_eq!(Dpi::new(120).px(-23), -29);
        assert_eq!(Dpi::new(144).px(-1), -2);
    }

    #[test]
    fn round_trip_stays_within_one_pixel() {
        for dpi in [96, 120, 144, 168, 192, 240] {
            let d = Dpi::new(dpi);
            for v in [0, 1, 7, 200, 420, 1919, -300] {
                assert!((d.logical(d.px(v)) - v).abs() <= 1, "dpi {dpi} value {v}");
            }
        }
    }

    #[test]
    fn zero_dpi_means_base() {
        assert_eq!(Dpi::new(0), Dpi::BASE);
    }

    #[test]
    fn dpichanged_reads_the_high_word() {
        // HIWORD 144 (Y), LOWORD 144 (X).
        let wparam = (144usize << 16) | 144;
        assert_eq!(Dpi::from_dpichanged_wparam(wparam).get(), 144);
        assert_eq!(Dpi::from_dpichanged_wparam(0), Dpi::BASE);
    }

    #[test]
    fn hairlines_never_vanish() {
        assert_eq!(Dpi::BASE.line(1), 1);
        assert_eq!(Dpi::new(144).line(1), 2);
        assert_eq!(Dpi::new(72).line(1), 1);
        assert_eq!(Dpi::BASE.line(0), 1);
    }

    #[test]
    fn font_height_is_negative_and_scaled() {
        assert_eq!(Dpi::BASE.font_height(13.0), -13);
        assert_eq!(Dpi::new(120).font_height(13.0), -16);
        assert_eq!(Dpi::new(144).font_height(14.0), -21);
        assert_eq!(Dpi::BASE.font_height(0.0), -1);
    }

    #[test]
    fn sticky_minimum_follows_the_core() {
        assert_eq!(sticky_min_size(Dpi::BASE), (200, 160));
        assert_eq!(sticky_min_size(Dpi::new(144)), (300, 240));
    }

    #[test]
    fn huge_values_saturate() {
        assert_eq!(Dpi::new(480).px(i32::MAX), i32::MAX);
        assert_eq!(Dpi::new(480).px(i32::MIN), i32::MIN);
    }
}
