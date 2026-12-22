//! A note's color (ADR 0001, 0041): one of sixteen fixed ones or one of the person's own,
//! `#rrggbb`. Their light and dark surfaces live in `src/colors.ts`.
//!
//! Builds up to 0.9 know the eight [`NoteColor::CLASSIC`] colors only and drop a whole file over
//! any other value. So every file they read keeps a classic color in its old field, the
//! [`NoteColor::base`] of the exact one, and the exact color lies in a field beside it that they
//! ignore. It counts only while the two still belong together ([`NoteColor::restored`]): an older
//! build that changed the color wins.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum NoteColor {
    #[default]
    Lemon,
    Peach,
    Mint,
    Sky,
    Lilac,
    Rose,
    Sand,
    Slate,
    Coral,
    Amber,
    Lime,
    Teal,
    Indigo,
    Violet,
    Cocoa,
    Snow,
    /// A color of the person's own, as red, green and blue.
    Own([u8; 3]),
}

/// The fixed colors with the key the files and the windows write, and the classic color an older
/// build shows in their place. The bases are part of the file format: changing one would make the
/// colors stored with it read as their base.
const FIXED: [(NoteColor, &str, NoteColor); 16] = {
    use NoteColor::*;
    [
        (Lemon, "lemon", Lemon),
        (Peach, "peach", Peach),
        (Mint, "mint", Mint),
        (Sky, "sky", Sky),
        (Lilac, "lilac", Lilac),
        (Rose, "rose", Rose),
        (Sand, "sand", Sand),
        (Slate, "slate", Slate),
        (Coral, "coral", Peach),
        (Amber, "amber", Lemon),
        (Lime, "lime", Mint),
        (Teal, "teal", Mint),
        (Indigo, "indigo", Sky),
        (Violet, "violet", Lilac),
        (Cocoa, "cocoa", Sand),
        (Snow, "snow", Slate),
    ]
};

impl NoteColor {
    /// The fixed colors in the palette's order, as `src/colors.ts` lists them.
    pub const ALL: [NoteColor; 16] = {
        let mut all = [NoteColor::Lemon; 16];
        let mut at = 0;
        while at < FIXED.len() {
            all[at] = FIXED[at].0;
            at += 1;
        }
        all
    };

    /// The eight colors of ADR 0001, the only ones builds up to 0.9 know.
    pub const CLASSIC: [NoteColor; 8] = {
        use NoteColor::*;
        [Lemon, Peach, Mint, Sky, Lilac, Rose, Sand, Slate]
    };

    /// A fixed color's key or `#rrggbb`; anything else is no color. The digits may be of either
    /// case, and are written in lower case.
    pub fn parse(text: &str) -> Option<Self> {
        if let Some(hex) = text.strip_prefix('#') {
            // Checked first: `from_str_radix` would also take a sign.
            if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let part = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();
            return Some(Self::Own([part(0)?, part(2)?, part(4)?]));
        }
        FIXED
            .iter()
            .find(|(_, key, _)| *key == text)
            .map(|(color, _, _)| *color)
    }

    fn fixed(self) -> Option<&'static (NoteColor, &'static str, NoteColor)> {
        FIXED.iter().find(|(color, _, _)| *color == self)
    }

    /// The nearest classic color: what builds up to 0.9 show.
    pub fn base(self) -> Self {
        match self {
            Self::Own([r, g, b]) => base_of_own(r, g, b),
            _ => self.fixed().map_or(Self::Lemon, |(_, _, base)| *base),
        }
    }

    /// Whether builds up to 0.9 know the color.
    pub fn is_classic(self) -> bool {
        Self::CLASSIC.contains(&self)
    }

    /// The color as a file keeps it: the old field's value and, when that is not all of it, the
    /// new field's.
    pub fn stored(self) -> (Self, Option<String>) {
        let base = self.base();
        (base, (base != self).then(|| self.to_string()))
    }

    /// The color of a file's two fields: `exact` while it still belongs to `base`, else `base`.
    pub fn restored(base: Self, exact: Option<&str>) -> Self {
        exact
            .and_then(Self::parse)
            .filter(|color| color.base() == base)
            .unwrap_or(base)
    }
}

/// The classic color nearest in hue; greys are Slate, dull oranges Sand. Whole numbers only, and
/// frozen as the bases of the fixed colors are.
fn base_of_own(r: u8, g: u8, b: u8) -> NoteColor {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let chroma = max - min;
    if chroma < 24 {
        return NoteColor::Slate;
    }
    let hue = if max == r {
        (60 * (g - b) / chroma).rem_euclid(360)
    } else if max == g {
        60 * (b - r) / chroma + 120
    } else {
        60 * (r - g) / chroma + 240
    };
    match hue {
        15..=44 if chroma * 2 < max => NoteColor::Sand,
        15..=39 => NoteColor::Peach,
        40..=69 => NoteColor::Lemon,
        70..=179 => NoteColor::Mint,
        180..=229 => NoteColor::Sky,
        230..=289 => NoteColor::Lilac,
        _ => NoteColor::Rose,
    }
}

impl fmt::Display for NoteColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self, self.fixed()) {
            (Self::Own([r, g, b]), _) => write!(f, "#{r:02x}{g:02x}{b:02x}"),
            (_, Some((_, key, _))) => f.write_str(key),
            _ => f.write_str("lemon"),
        }
    }
}

impl Serialize for NoteColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// Strict: what a window or a command names has to be a color.
impl<'de> Deserialize<'de> for NoteColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("unknown note color"))
    }
}

/// For a stored color: anything that is none reads as the first color, so it never costs the rest
/// of a file.
pub fn lenient<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NoteColor, D::Error> {
    Ok(serde_json::Value::deserialize(deserializer)?
        .as_str()
        .and_then(NoteColor::parse)
        .unwrap_or_default())
}

/// For the new field beside a stored color: a text, or nothing.
pub fn lenient_exact<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Ok(serde_json::Value::deserialize(deserializer)?
        .as_str()
        .map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_hex_values_round_trip_and_nothing_else_parses() {
        for color in NoteColor::ALL {
            assert_eq!(NoteColor::parse(&color.to_string()), Some(color));
        }
        assert_eq!(
            NoteColor::parse("#0a1BfF"),
            Some(NoteColor::Own([10, 27, 255]))
        );
        assert_eq!(NoteColor::Own([10, 27, 255]).to_string(), "#0a1bff");
        for text in [
            "", "red", "Lemon", "#fff", "#12345", "#1234567", "123456", "#+1+1+1", "#12345g",
            "#ffffff;", " #ffffff", "#ééé",
        ] {
            assert_eq!(NoteColor::parse(text), None, "{text:?}");
        }
        assert!(serde_json::from_str::<NoteColor>("\"url(x)\"").is_err());
    }

    #[test]
    fn every_color_has_a_classic_base_and_classic_ones_are_their_own() {
        for color in NoteColor::ALL {
            assert!(color.base().is_classic(), "{color}");
        }
        for color in NoteColor::CLASSIC {
            assert_eq!(color.stored(), (color, None));
        }
        for r in (0..=255).step_by(15) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(15) {
                    let own = NoteColor::Own([r as u8, g as u8, b as u8]);
                    assert!(own.base().is_classic(), "{own}");
                }
            }
        }
    }

    #[test]
    fn the_nearest_base_follows_the_hue() {
        for (hex, base) in [
            ("#ff0000", NoteColor::Rose),
            ("#ff8800", NoteColor::Peach),
            ("#8a6d50", NoteColor::Sand),
            ("#ffee00", NoteColor::Lemon),
            ("#00ff66", NoteColor::Mint),
            ("#0099ff", NoteColor::Sky),
            ("#7744ff", NoteColor::Lilac),
            ("#ff44aa", NoteColor::Rose),
            ("#808488", NoteColor::Slate),
        ] {
            assert_eq!(
                NoteColor::parse(hex).map(NoteColor::base),
                Some(base),
                "{hex}"
            );
        }
    }

    #[test]
    fn the_exact_color_counts_only_while_it_matches_the_old_field() {
        let (base, exact) = NoteColor::Teal.stored();
        assert_eq!((base, exact.as_deref()), (NoteColor::Mint, Some("teal")));
        assert_eq!(NoteColor::restored(base, exact.as_deref()), NoteColor::Teal);
        // An older build chose another color.
        assert_eq!(
            NoteColor::restored(NoteColor::Rose, exact.as_deref()),
            NoteColor::Rose
        );
        assert_eq!(
            NoteColor::restored(NoteColor::Mint, Some("nonsense")),
            NoteColor::Mint
        );
    }
}
