//! The design tokens of both color schemes, the same values as the Tauri app's `src/styles.css`
//! (a test reads that file while it exists, so the two cannot drift), and the reading of the
//! system's light or dark choice.

/// A color in sRGB with straight alpha (255 = opaque).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    /// An opaque color from `0xRRGGBB`, as written in CSS.
    pub const fn hex(rgb: u32) -> Self {
        Color {
            r: ((rgb >> 16) & 0xff) as u8,
            g: ((rgb >> 8) & 0xff) as u8,
            b: (rgb & 0xff) as u8,
            a: 255,
        }
    }

    /// CSS `rgb(r g b / percent%)`.
    pub const fn rgba(r: u8, g: u8, b: u8, percent: u8) -> Self {
        let p = if percent > 100 { 100 } else { percent } as u32;
        Color {
            r,
            g,
            b,
            a: ((p * 255 + 50) / 100) as u8,
        }
    }

    /// The GDI `COLORREF` value (`0x00BBGGRR`); alpha is ignored, GDI draws opaque.
    pub const fn colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
    }

    /// This color painted over an opaque `base`, the result GDI can draw. Mixed in sRGB, as the
    /// browser composites.
    pub fn over(self, base: Color) -> Color {
        let a = u32::from(self.a);
        let mix = |top: u8, bottom: u8| -> u8 {
            ((u32::from(top) * a + u32::from(bottom) * (255 - a) + 127) / 255) as u8
        };
        Color {
            r: mix(self.r, base.r),
            g: mix(self.g, base.g),
            b: mix(self.b, base.b),
            a: 255,
        }
    }
}

/// The resolved color scheme, shared with the core's note tones (`note_tone(color, scheme)`).
pub use hangar_note_core::ui::colors::Scheme;

/// The value of `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`
/// `AppsUseLightTheme`: 0 is dark, any other value light. A missing value (Windows before 1809 or
/// a cleaned profile) means light, as Windows itself treats apps then.
pub fn scheme_from_apps_use_light_theme(value: Option<u32>) -> Scheme {
    match value {
        Some(0) => Scheme::Dark,
        _ => Scheme::Light,
    }
}

/// What the native interface needs of a scheme besides the note tones the core has.
pub trait SchemeExt {
    fn tokens(self) -> &'static Tokens;
    /// The name for logs and the demo.
    fn name(self) -> &'static str;
}

impl SchemeExt for Scheme {
    fn tokens(self) -> &'static Tokens {
        match self {
            Scheme::Dark => &DARK,
            Scheme::Light => &LIGHT,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Scheme::Dark => "dark",
            Scheme::Light => "light",
        }
    }
}

impl From<hangar_note_core::ui::colors::Rgb> for Color {
    fn from(c: hangar_note_core::ui::colors::Rgb) -> Self {
        Color {
            r: c.r,
            g: c.g,
            b: c.b,
            a: 255,
        }
    }
}

/// The area string `WM_SETTINGCHANGE` carries when the light or dark choice changes.
pub const COLOR_SET_AREA: &str = "ImmersiveColorSet";

/// Whether a `WM_SETTINGCHANGE` with this area string (its `lParam`, without the terminating
/// NUL) may have changed the color scheme.
pub fn is_color_set_change(area: &[u16]) -> bool {
    area.iter().copied().eq(COLOR_SET_AREA.encode_utf16())
}

/// The app tokens of one scheme (`src/styles.css`, `:root` and `:root[data-theme="light"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tokens {
    pub bg: Color,
    pub panel: Color,
    pub panel_raised: Color,
    pub hover: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub primary: Color,
    pub primary_hover: Color,
    pub on_primary: Color,
    pub error: Color,
    pub danger: Color,
    pub selected: Color,
    pub table: Color,
    pub ok: Color,
    pub drive: Color,
    pub on_drive: Color,
    pub warn: Color,
    pub on_warn: Color,
    pub scrim: Color,
    pub shadow: Color,
    pub note_selection: Color,
    pub swatch_border: Color,
    pub brand_n: Color,
    pub brand_mark: Color,
}

pub const DARK: Tokens = Tokens {
    bg: Color::hex(0x0e1116),
    panel: Color::hex(0x151a21),
    panel_raised: Color::hex(0x1c222b),
    hover: Color::hex(0x222a35),
    border: Color::hex(0x262e39),
    text: Color::hex(0xd6dde6),
    muted: Color::hex(0x8592a3),
    accent: Color::hex(0xffb547),
    primary: Color::hex(0xffb547),
    primary_hover: Color::hex(0xffc674),
    on_primary: Color::hex(0x0e1116),
    error: Color::hex(0xf47067),
    danger: Color::hex(0xf47067),
    selected: Color::hex(0x2b251c),
    table: Color::hex(0x0e1116),
    ok: Color::hex(0x57ab5a),
    drive: Color::hex(0x4fd1a5),
    on_drive: Color::hex(0x0e1116),
    warn: Color::hex(0xf0883e),
    on_warn: Color::hex(0x0e1116),
    scrim: Color::rgba(0, 0, 0, 55),
    shadow: Color::rgba(0, 0, 0, 45),
    note_selection: Color::rgba(90, 169, 255, 30),
    swatch_border: Color::rgba(255, 255, 255, 22),
    brand_n: Color::hex(0xffb547),
    brand_mark: Color::hex(0xf2e3c6),
};

pub const LIGHT: Tokens = Tokens {
    bg: Color::hex(0xffffff),
    panel: Color::hex(0xf3f5f8),
    panel_raised: Color::hex(0xffffff),
    hover: Color::hex(0xe6eaef),
    border: Color::hex(0xd0d7de),
    text: Color::hex(0x1f2328),
    muted: Color::hex(0x59636e),
    accent: Color::hex(0x875801),
    primary: Color::hex(0x875801),
    primary_hover: Color::hex(0x784e02),
    on_primary: Color::hex(0xffffff),
    error: Color::hex(0xcf222e),
    danger: Color::hex(0xcf222e),
    selected: Color::hex(0xf3efe7),
    table: Color::hex(0xf3f5f8),
    ok: Color::hex(0x1a7f37),
    drive: Color::hex(0x0b7a5a),
    on_drive: Color::hex(0xffffff),
    warn: Color::hex(0xb35900),
    on_warn: Color::hex(0xffffff),
    scrim: Color::rgba(31, 35, 40, 28),
    shadow: Color::rgba(31, 35, 40, 18),
    note_selection: Color::rgba(9, 105, 218, 22),
    swatch_border: Color::hex(0x6e7781),
    brand_n: Color::hex(0xd98a14),
    brand_mark: Color::hex(0x8a6420),
};

/// The tokens that are the same in both schemes, in logical pixels.
pub mod metrics {
    pub const SIDE_HEAD: i32 = 52;
    pub const FOOT_HEIGHT: i32 = 49;
    pub const EDGE_TOGGLE_SIZE: i32 = 23;
    pub const EDGE_TOGGLE_INSET: i32 = 8;
    pub const EDGE_ROOM: i32 = 40;
    pub const ROW_INSET: i32 = 10;
    pub const ROW_GAP: i32 = 1;
    pub const ROW_RADIUS: i32 = 6;
    pub const SPACE_1: i32 = 8;
    pub const SPACE_2: i32 = 16;
    pub const SPACE_3: i32 = 24;
    pub const RADIUS: i32 = 8;
    /// The focus ring: 2 px in the accent, 1 px away from the control (`src/styles.css:156`).
    pub const FOCUS_RING: i32 = 2;
    pub const FOCUS_OFFSET: i32 = 1;
    /// Type sizes: the notes area, the sticky note, the editor in the notes area.
    pub const FONT_BASE: f32 = 13.0;
    pub const FONT_STICKY: f32 = 14.0;
    pub const FONT_EDITOR: f32 = 15.0;
}

/// The font stack of `src/styles.css` that Windows can have: Segoe UI Variable from Windows 11
/// on, Segoe UI before. GDI lists each weight of a variable font as its own family, so the
/// semibold weight has its own list instead of a weight on the regular family.
pub const FACES_REGULAR: [&str; 3] = ["Segoe UI Variable Text", "Segoe UI", "Selawik"];
pub const FACES_SEMIBOLD: [&str; 3] = [
    "Segoe UI Variable Text Semibold",
    "Segoe UI Semibold",
    "Selawik Semibold",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_value_selects_the_scheme() {
        assert_eq!(scheme_from_apps_use_light_theme(Some(0)), Scheme::Dark);
        assert_eq!(scheme_from_apps_use_light_theme(Some(1)), Scheme::Light);
        assert_eq!(scheme_from_apps_use_light_theme(Some(7)), Scheme::Light);
        assert_eq!(scheme_from_apps_use_light_theme(None), Scheme::Light);
    }

    #[test]
    fn scheme_selects_its_tokens() {
        assert_eq!(Scheme::Dark.tokens().bg, Color::hex(0x0e1116));
        assert_eq!(Scheme::Light.tokens().bg, Color::hex(0xffffff));
        assert_eq!(Scheme::Dark.tokens().accent, Color::hex(0xffb547));
        assert_eq!(Scheme::Light.tokens().accent, Color::hex(0x875801));
        assert_eq!(
            [Scheme::Dark.name(), Scheme::Light.name()],
            ["dark", "light"]
        );
    }

    #[test]
    fn core_colors_convert_opaque() {
        let rgb = hangar_note_core::ui::colors::Rgb::hex(0xfff7c2);
        assert_eq!(Color::from(rgb), Color::hex(0xfff7c2));
    }

    #[test]
    fn colorref_swaps_to_bgr() {
        assert_eq!(Color::hex(0x123456).colorref(), 0x0056_3412);
    }

    #[test]
    fn alpha_rounds_like_css() {
        assert_eq!(Color::rgba(0, 0, 0, 55).a, 140);
        assert_eq!(Color::rgba(0, 0, 0, 100).a, 255);
        assert_eq!(Color::rgba(0, 0, 0, 0).a, 0);
        assert_eq!(Color::rgba(0, 0, 0, 120).a, 255);
    }

    #[test]
    fn over_composites_in_srgb() {
        let white = Color::hex(0xffffff);
        assert_eq!(Color::rgba(0, 0, 0, 100).over(white), Color::hex(0x000000));
        assert_eq!(Color::rgba(0, 0, 0, 0).over(white), white);
        assert_eq!(Color::rgba(0, 0, 0, 50).over(white), Color::hex(0x7f7f7f));
    }

    #[test]
    fn color_set_area_is_recognized() {
        let wide: Vec<u16> = "ImmersiveColorSet".encode_utf16().collect();
        assert!(is_color_set_change(&wide));
        let other: Vec<u16> = "Policy".encode_utf16().collect();
        assert!(!is_color_set_change(&other));
        assert!(!is_color_set_change(&[]));
        let longer: Vec<u16> = "ImmersiveColorSetX".encode_utf16().collect();
        assert!(!is_color_set_change(&longer));
    }

    /// Reads `--name: value;` pairs from the first block that starts with `selector {`.
    fn css_block(css: &str, selector: &str) -> Vec<(String, String)> {
        let start = css
            .find(&format!("{selector} {{"))
            .unwrap_or_else(|| panic!("{selector} missing in styles.css"));
        let body = &css[start..];
        let body = &body[..body.find('}').expect("block end")];
        body.lines()
            .filter_map(|l| {
                let l = l.trim();
                let rest = l.strip_prefix("--")?;
                let (name, value) = rest.split_once(':')?;
                Some((
                    format!("--{name}"),
                    value.trim().trim_end_matches(';').to_string(),
                ))
            })
            .collect()
    }

    fn parse_css_color(value: &str) -> Option<Color> {
        if let Some(hex) = value.strip_prefix('#') {
            return u32::from_str_radix(hex, 16).ok().map(Color::hex);
        }
        let inner = value.strip_prefix("rgb(")?.strip_suffix(')')?;
        let (rgb, alpha) = inner.split_once('/')?;
        let mut parts = rgb.split_whitespace().map(|p| p.parse::<u8>());
        let (r, g, b) = (
            parts.next()?.ok()?,
            parts.next()?.ok()?,
            parts.next()?.ok()?,
        );
        let percent = alpha.trim().strip_suffix('%')?.parse::<u8>().ok()?;
        Some(Color::rgba(r, g, b, percent))
    }

    fn named(t: &Tokens) -> Vec<(&'static str, Color)> {
        vec![
            ("--bg", t.bg),
            ("--panel", t.panel),
            ("--panel-raised", t.panel_raised),
            ("--hover", t.hover),
            ("--border", t.border),
            ("--text", t.text),
            ("--muted", t.muted),
            ("--accent", t.accent),
            ("--primary", t.primary),
            ("--primary-hover", t.primary_hover),
            ("--on-primary", t.on_primary),
            ("--error", t.error),
            ("--danger", t.danger),
            ("--selected", t.selected),
            ("--table", t.table),
            ("--ok", t.ok),
            ("--drive", t.drive),
            ("--on-drive", t.on_drive),
            ("--warn", t.warn),
            ("--on-warn", t.on_warn),
            ("--scrim", t.scrim),
            ("--shadow", t.shadow),
            ("--note-selection", t.note_selection),
            ("--swatch-border", t.swatch_border),
            ("--brand-n", t.brand_n),
            ("--brand-mark", t.brand_mark),
        ]
    }

    /// The Tauri app's stylesheet stays the source of the tokens until it is removed (M7); this
    /// test goes with it then.
    #[test]
    fn tokens_match_the_tauri_stylesheet() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/styles.css");
        let css = std::fs::read_to_string(path).expect("src/styles.css readable");
        for (selector, tokens) in [(":root", &DARK), (":root[data-theme=\"light\"]", &LIGHT)] {
            let block = css_block(&css, selector);
            for (name, color) in named(tokens) {
                let value = block
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, v)| v.as_str())
                    .unwrap_or_else(|| panic!("{name} missing in {selector}"));
                assert_eq!(
                    parse_css_color(value),
                    Some(color),
                    "{name} in {selector} is {value}"
                );
            }
        }
        let root = css_block(&css, ":root");
        for (name, px) in [
            ("--side-head", metrics::SIDE_HEAD),
            ("--foot-height", metrics::FOOT_HEIGHT),
            ("--edge-toggle-size", metrics::EDGE_TOGGLE_SIZE),
            ("--edge-toggle-inset", metrics::EDGE_TOGGLE_INSET),
            ("--edge-room", metrics::EDGE_ROOM),
            ("--row-inset", metrics::ROW_INSET),
            ("--row-gap", metrics::ROW_GAP),
            ("--row-radius", metrics::ROW_RADIUS),
            ("--space-1", metrics::SPACE_1),
            ("--space-2", metrics::SPACE_2),
            ("--space-3", metrics::SPACE_3),
            ("--radius", metrics::RADIUS),
        ] {
            let value = root
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| panic!("{name} missing"));
            assert_eq!(value, format!("{px}px"), "{name}");
        }
    }
}
