//! The eight note colors (ADR 0001), each with a light and a dark tone, and the WCAG contrast
//! measure. Text, the muted icons in the header and links keep at least 4.5 : 1 against their
//! background in both schemes (measured below). Ported from `src/colors.ts`; the app chrome
//! around the notes has its own tokens.

use std::collections::BTreeMap;

use super::{collapse_spaces, js_trim};
use crate::i18n::Key;
use crate::meta::NoteColor;
use crate::settings::MAX_COLOR_NAME_CHARS;

/// The eight colors in their order, Lemon first.
pub const NOTE_COLORS: [NoteColor; 8] = [
    NoteColor::Lemon,
    NoteColor::Peach,
    NoteColor::Mint,
    NoteColor::Sky,
    NoteColor::Lilac,
    NoteColor::Rose,
    NoteColor::Sand,
    NoteColor::Slate,
];

/// The resolved color scheme of a window: the setting "system" has become one of the two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scheme {
    Light,
    Dark,
}

/// An sRGB color, `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// The color written as `0xrrggbb`.
    pub const fn hex(value: u32) -> Self {
        Self {
            r: (value >> 16) as u8,
            g: (value >> 8) as u8,
            b: value as u8,
        }
    }

    /// `#rrggbb`, case insensitive; anything else is `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#')?;
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(digits, 16).ok().map(Self::hex)
    }

    /// `0x00bbggrr`, the layout of a Win32 `COLORREF`.
    pub const fn colorref(self) -> u32 {
        (self.b as u32) << 16 | (self.g as u32) << 8 | self.r as u32
    }
}

impl std::fmt::Display for Rgb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoteTone {
    /// The note's body.
    pub background: Rgb,
    /// The header row and the formatting bar, a step stronger.
    pub header: Rgb,
    pub text: Rgb,
    /// Icons and placeholder text.
    pub muted: Rgb,
    /// Links and ticked checkboxes, the app's accent (the logo's orange).
    pub accent: Rgb,
    /// The color as a thin edge on the app's own surfaces (a list row, the top of the open note):
    /// a stronger tone that keeps 3 : 1 against the background, the panel and the hover surface of
    /// its scheme.
    pub edge: Rgb,
}

const LIGHT_TEXT: Rgb = Rgb::hex(0x1f2328);
const LIGHT_MUTED: Rgb = Rgb::hex(0x4b525a);
const LIGHT_ACCENT: Rgb = Rgb::hex(0x875801);
const DARK_TEXT: Rgb = Rgb::hex(0xe6edf3);
const DARK_MUTED: Rgb = Rgb::hex(0xb3bcc6);
const DARK_ACCENT: Rgb = Rgb::hex(0xffb547);

const fn light(background: u32, header: u32, edge: u32) -> NoteTone {
    NoteTone {
        background: Rgb::hex(background),
        header: Rgb::hex(header),
        text: LIGHT_TEXT,
        muted: LIGHT_MUTED,
        accent: LIGHT_ACCENT,
        edge: Rgb::hex(edge),
    }
}

const fn dark(background: u32, header: u32, edge: u32) -> NoteTone {
    NoteTone {
        background: Rgb::hex(background),
        header: Rgb::hex(header),
        text: DARK_TEXT,
        muted: DARK_MUTED,
        accent: DARK_ACCENT,
        edge: Rgb::hex(edge),
    }
}

/// The tones in the order of [`NOTE_COLORS`].
const LIGHT_TONES: [NoteTone; 8] = [
    light(0xfff7c2, 0xfbec9a, 0x8f7600),
    light(0xffe6d1, 0xfdd3b0, 0xc25a16),
    light(0xdcf5e5, 0xc3ecd2, 0x2f8a5e),
    light(0xdcedfd, 0xc5e0fa, 0x3b82d6),
    light(0xede5ff, 0xddd0fb, 0x8a63d2),
    light(0xffe2eb, 0xfbcbda, 0xc94473),
    light(0xf4ecdc, 0xe9dcc4, 0x96764a),
    light(0xe5e9ef, 0xd3dae3, 0x6e7781),
];

const DARK_TONES: [NoteTone; 8] = [
    dark(0x3a3415, 0x47401a, 0xe3c84a),
    dark(0x3e2a1c, 0x4b3322, 0xf0955a),
    dark(0x1d382a, 0x244433, 0x5cc08b),
    dark(0x1b2f46, 0x223a55, 0x5aa9ff),
    dark(0x2e2645, 0x382e54, 0xa98bf0),
    dark(0x40232f, 0x4d2a39, 0xee77a0),
    dark(0x383127, 0x443c30, 0xcbb08a),
    dark(0x262d36, 0x303843, 0x8592a3),
];

fn index(color: NoteColor) -> usize {
    match color {
        NoteColor::Lemon => 0,
        NoteColor::Peach => 1,
        NoteColor::Mint => 2,
        NoteColor::Sky => 3,
        NoteColor::Lilac => 4,
        NoteColor::Rose => 5,
        NoteColor::Sand => 6,
        NoteColor::Slate => 7,
    }
}

pub fn note_tone(color: NoteColor, scheme: Scheme) -> NoteTone {
    match scheme {
        Scheme::Light => LIGHT_TONES[index(color)],
        Scheme::Dark => DARK_TONES[index(color)],
    }
}

/// The color of a swatch or a filter dot: the light header tone in both schemes. The dark tones
/// are too quiet for a small dot, and the color menu, the filter and the settings show the same.
pub fn swatch_color(color: NoteColor) -> Rgb {
    LIGHT_TONES[index(color)].header
}

/// The color's name as stored and as the i18n key's last part ("lemon").
pub fn color_id(color: NoteColor) -> &'static str {
    match color {
        NoteColor::Lemon => "lemon",
        NoteColor::Peach => "peach",
        NoteColor::Mint => "mint",
        NoteColor::Sky => "sky",
        NoteColor::Lilac => "lilac",
        NoteColor::Rose => "rose",
        NoteColor::Sand => "sand",
        NoteColor::Slate => "slate",
    }
}

/// A stored color name, `None` for one this version does not know.
pub fn note_color_of(value: &str) -> Option<NoteColor> {
    NOTE_COLORS
        .into_iter()
        .find(|&color| color_id(color) == value)
}

/// The i18n key of the color's own name in the UI language ("color.lemon").
pub fn color_label_key(color: NoteColor) -> Key {
    match color {
        NoteColor::Lemon => Key::ColorLemon,
        NoteColor::Peach => Key::ColorPeach,
        NoteColor::Mint => Key::ColorMint,
        NoteColor::Sky => Key::ColorSky,
        NoteColor::Lilac => Key::ColorLilac,
        NoteColor::Rose => Key::ColorRose,
        NoteColor::Sand => Key::ColorSand,
        NoteColor::Slate => Key::ColorSlate,
    }
}

/// The person's own name of a color, `None` when it has none and the window shows
/// [`color_label_key`] in the UI language instead.
pub fn own_color_name(color: NoteColor, names: &BTreeMap<NoteColor, String>) -> Option<&str> {
    names
        .get(&color)
        .map(|name| js_trim(name))
        .filter(|name| !name.is_empty())
}

/// The backend's limit ([`MAX_COLOR_NAME_CHARS`]).
pub const MAX_COLOR_NAME_LENGTH: usize = MAX_COLOR_NAME_CHARS;

/// The names with `color` set to `name`, whitespace collapsed and cut to
/// [`MAX_COLOR_NAME_LENGTH`] characters; a blank name removes the color's own name.
pub fn with_color_name(
    names: &BTreeMap<NoteColor, String>,
    color: NoteColor,
    name: &str,
) -> BTreeMap<NoteColor, String> {
    let clean: String = js_trim(&collapse_spaces(name))
        .chars()
        .take(MAX_COLOR_NAME_LENGTH)
        .collect();
    let mut next = names.clone();
    next.retain(|_, value| !value.is_empty());
    if clean.is_empty() {
        next.remove(&color);
    } else {
        next.insert(color, clean);
    }
    next
}

fn channel(value: u8) -> f64 {
    let c = f64::from(value) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG 2 relative luminance.
pub fn luminance(color: Rgb) -> f64 {
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

/// WCAG 2 contrast ratio, 1 to 21.
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    let (high, low) = if x >= y { (x, y) } else { (y, x) };
    (high + 0.05) / (low + 0.05)
}

#[cfg(test)]
mod tests {
    //! The cases of `src/colors.test.ts` that measure the note colors themselves. The cases that
    //! read the app's chrome tokens from `src/styles.css` and the i18n names stay in Vitest until
    //! the native interface has its own tokens and texts.
    use super::*;

    const SCHEMES: [Scheme; 2] = [Scheme::Light, Scheme::Dark];

    fn rgb(text: &str) -> Rgb {
        Rgb::parse(text).unwrap()
    }

    // colors.test.ts, "note colors": "are the eight colors of ADR 0001, Lemon first".
    #[test]
    fn are_the_eight_colors_of_adr_0001_lemon_first() {
        let ids: Vec<&str> = NOTE_COLORS.into_iter().map(color_id).collect();
        assert_eq!(
            ids,
            ["lemon", "peach", "mint", "sky", "lilac", "rose", "sand", "slate"]
        );
        assert_eq!(note_color_of("mint"), Some(NoteColor::Mint));
        assert_eq!(note_color_of("red"), None);
    }

    // "keep text at 4.5 : 1 in the %s theme", for both.
    #[test]
    fn keep_text_at_4_5_to_1_in_both_schemes() {
        for scheme in SCHEMES {
            for color in NOTE_COLORS {
                let tone = note_tone(color, scheme);
                for (name, foreground, background) in [
                    ("text on body", tone.text, tone.background),
                    ("text on header", tone.text, tone.header),
                    ("muted on body", tone.muted, tone.background),
                    ("muted on header", tone.muted, tone.header),
                    ("link on body", tone.accent, tone.background),
                ] {
                    assert!(
                        contrast_ratio(foreground, background) >= 4.5,
                        "{scheme:?} {color:?}: {name}"
                    );
                }
            }
        }
    }

    // "measure the edges of Mint and Sand on the hover surface, which the draft missed".
    #[test]
    fn measure_the_edges_of_mint_and_sand_on_the_hover_surface() {
        let hover = rgb("#e6eaef");
        assert!(contrast_ratio(note_tone(NoteColor::Mint, Scheme::Light).edge, hover) >= 3.0);
        assert!(contrast_ratio(note_tone(NoteColor::Sand, Scheme::Light).edge, hover) >= 3.0);
    }

    // "stay apart from each other within a theme".
    #[test]
    fn stay_apart_from_each_other_within_a_scheme() {
        for scheme in SCHEMES {
            let backgrounds: std::collections::BTreeSet<String> = NOTE_COLORS
                .into_iter()
                .map(|color| note_tone(color, scheme).background.to_string())
                .collect();
            assert_eq!(backgrounds.len(), NOTE_COLORS.len());
        }
    }

    // "keep a chosen list row readable in its color in the %s theme", for both. The row's
    // variables of `rowToneVariables` are the tone's own fields.
    #[test]
    fn keep_a_chosen_list_row_readable_in_its_color_in_both_schemes() {
        for scheme in SCHEMES {
            for color in NOTE_COLORS {
                let tone = note_tone(color, scheme);
                for (name, foreground, background, minimum) in [
                    ("title", tone.text, tone.background, 4.5),
                    ("meta and excerpt", tone.muted, tone.background, 4.5),
                    (
                        "finished checklist count",
                        tone.accent,
                        tone.background,
                        4.5,
                    ),
                    ("color edge", tone.edge, tone.background, 3.0),
                    (
                        "tool icon on its hover surface",
                        tone.text,
                        tone.header,
                        4.5,
                    ),
                    ("tool icon at rest", tone.muted, tone.background, 3.0),
                ] {
                    assert!(
                        contrast_ratio(foreground, background) >= minimum,
                        "{scheme:?} {color:?}: {name}"
                    );
                }
            }
        }
    }

    // "measure contrast as WCAG does".
    #[test]
    fn measure_contrast_as_wcag_does() {
        let close = |a: f64, b: f64, digits: i32| (a - b).abs() < 10f64.powi(-digits) / 2.0;
        assert!(close(
            contrast_ratio(rgb("#000000"), rgb("#ffffff")),
            21.0,
            5
        ));
        assert!(close(
            contrast_ratio(rgb("#ffffff"), rgb("#ffffff")),
            1.0,
            5
        ));
        assert!(close(
            contrast_ratio(rgb("#767676"), rgb("#ffffff")),
            4.54,
            2
        ));
    }

    // From the module's own rules: the accent is the same in every note of a scheme, the swatch
    // is the light header, a parsed color prints as it was written, and names are cleaned.
    #[test]
    fn tones_swatches_and_names_follow_the_module() {
        assert_eq!(swatch_color(NoteColor::Sky), rgb("#c5e0fa"));
        assert_eq!(rgb("#C5E0FA").to_string(), "#c5e0fa");
        assert_eq!(Rgb::parse("c5e0fa"), None);
        assert_eq!(Rgb::parse("#c5e0f"), None);
        assert_eq!(rgb("#123456").colorref(), 0x0056_3412);
        assert_eq!(color_label_key(NoteColor::Lilac), Key::ColorLilac);
        for color in NOTE_COLORS {
            assert_eq!(
                color_label_key(color).as_str(),
                format!("color.{}", color_id(color))
            );
        }
        let mut names = BTreeMap::new();
        names.insert(NoteColor::Mint, "  Work ".to_owned());
        assert_eq!(own_color_name(NoteColor::Mint, &names), Some("Work"));
        assert_eq!(own_color_name(NoteColor::Sky, &names), None);
        let named = with_color_name(&names, NoteColor::Sky, "  Ideas   and\tmore ");
        assert_eq!(
            named.get(&NoteColor::Sky).map(String::as_str),
            Some("Ideas and more")
        );
        let long = with_color_name(&names, NoteColor::Sky, &"x".repeat(50));
        assert_eq!(long[&NoteColor::Sky].chars().count(), MAX_COLOR_NAME_LENGTH);
        assert!(!with_color_name(&names, NoteColor::Mint, "   ").contains_key(&NoteColor::Mint));
    }
}
