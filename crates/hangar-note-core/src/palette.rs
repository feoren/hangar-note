//! The person's own colors and the names of the colors newer than the eight of ADR 0001
//! (ADR 0041), in `colors.json` beside `settings.json`:
//!
//! ```json
//! { "version": 1, "own": [ { "color": "#1188aa", "name": "Client" } ],
//!   "names": { "teal": "Ideas" } }
//! ```
//!
//! A file of its own because builds up to 0.9 write `settings.json` without the fields they do not
//! know, and would drop the palette with it. They never touch this one.
//!
//! [`crate::settings::SettingsStore`] reads and writes it under `.colors.json.lock`. The file is
//! untrusted: entries that break a rule are dropped one by one, unknown fields are kept.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};

use crate::color::NoteColor;
use crate::fsio::read_capped;
use crate::settings::{Settings, MAX_COLOR_NAME_CHARS};

pub const PALETTE_FILE: &str = "colors.json";
pub const PALETTE_VERSION: u32 = 1;
/// Enough for anyone, few enough for a color menu.
pub const MAX_OWN_COLORS: usize = 24;
const MAX_PALETTE_BYTES: usize = 64 * 1024;

/// One color of the person's own; `name` is empty while it has none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OwnColor {
    pub color: NoteColor,
    pub name: String,
}

impl OwnColor {
    pub fn new(color: NoteColor) -> Self {
        Self {
            color,
            name: String::new(),
        }
    }
}

/// What `colors.json` holds.
#[derive(Debug, Clone, Default)]
pub struct Palette {
    own: Vec<OwnColor>,
    /// Names of the fixed colors that are not classic.
    names: BTreeMap<NoteColor, String>,
    extra: Map<String, Value>,
}

/// Unknown fields do not make two palettes differ: a change never touches them.
impl PartialEq for Palette {
    fn eq(&self, other: &Self) -> bool {
        self.own == other.own && self.names == other.names
    }
}

pub(crate) enum PaletteRead {
    Valid(Palette),
    Missing,
    /// Corrupt, newer or oversized: set aside before anything is written over it.
    Unreadable,
    /// The read itself failed; nothing is written over such a file.
    Failed(io::Error),
}

fn named_separately(color: NoteColor) -> bool {
    !color.is_classic() && !matches!(color, NoteColor::Own(_))
}

/// A trimmed name of at most [`MAX_COLOR_NAME_CHARS`] characters on one line; empty counts.
pub fn valid_name(name: &str) -> bool {
    name.trim() == name
        && name.chars().count() <= MAX_COLOR_NAME_CHARS
        && !name.chars().any(char::is_control)
}

impl Palette {
    /// The part of `settings` this file keeps.
    pub(crate) fn of(settings: &Settings) -> Self {
        Self {
            own: settings.own_colors.clone(),
            names: settings
                .color_names
                .iter()
                .filter(|(color, _)| named_separately(**color))
                .map(|(color, name)| (*color, name.clone()))
                .collect(),
            extra: Map::new(),
        }
    }

    /// Puts the palette into `settings`, in place of what they held of it.
    pub(crate) fn apply(&self, settings: &mut Settings) {
        settings.own_colors = self.own.clone();
        settings
            .color_names
            .retain(|color, _| !named_separately(*color));
        settings.color_names.extend(self.names.clone());
    }

    /// `next`'s colors and names with this one's unknown fields.
    pub(crate) fn with(self, next: Palette) -> Self {
        Self {
            extra: self.extra,
            ..next
        }
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        let Value::Object(mut top) = serde_json::from_slice::<Value>(bytes).ok()? else {
            return None;
        };
        if top.remove("version")?.as_u64()? != u64::from(PALETTE_VERSION) {
            return None;
        }
        let mut own: Vec<OwnColor> = Vec::new();
        if let Some(value) = top.remove("own") {
            for entry in value.as_array()? {
                let color = entry
                    .get("color")
                    .and_then(Value::as_str)
                    .and_then(NoteColor::parse);
                let Some(color @ NoteColor::Own(_)) = color else {
                    continue;
                };
                let name = entry
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| valid_name(name))
                    .unwrap_or_default();
                if own.len() < MAX_OWN_COLORS && own.iter().all(|other| other.color != color) {
                    own.push(OwnColor {
                        color,
                        name: name.to_owned(),
                    });
                }
            }
        }
        let mut names = BTreeMap::new();
        if let Some(value) = top.remove("names") {
            for (key, name) in value.as_object()? {
                let (Some(color), Some(name)) = (NoteColor::parse(key), name.as_str()) else {
                    continue;
                };
                if named_separately(color) && !name.is_empty() && valid_name(name) {
                    names.insert(color, name.to_owned());
                }
            }
        }
        Some(Self {
            own,
            names,
            extra: top,
        })
    }
}

pub(crate) fn path_beside(settings: &Path) -> PathBuf {
    settings.with_file_name(PALETTE_FILE)
}

pub(crate) fn read(path: &Path) -> PaletteRead {
    match read_capped(path, MAX_PALETTE_BYTES) {
        Ok(Some(bytes)) => {
            Palette::parse(&bytes).map_or(PaletteRead::Unreadable, PaletteRead::Valid)
        }
        Ok(None) => PaletteRead::Unreadable,
        Err(error) if error.kind() == io::ErrorKind::NotFound => PaletteRead::Missing,
        Err(error) => {
            eprintln!(
                "hangar-note: not read: {}",
                crate::fsio::storage_log_io(path, &error)
            );
            PaletteRead::Failed(error)
        }
    }
}

/// The file's content, checked before anything is written.
pub(crate) fn encode(palette: &Palette) -> io::Result<Vec<u8>> {
    #[derive(Serialize)]
    struct OnDisk<'a> {
        version: u32,
        own: &'a [OwnColor],
        names: &'a BTreeMap<NoteColor, String>,
        #[serde(flatten)]
        extra: &'a Map<String, Value>,
    }
    let bytes = serde_json::to_vec_pretty(&OnDisk {
        version: PALETTE_VERSION,
        own: &palette.own,
        names: &palette.names,
        extra: &palette.extra,
    })
    .map_err(io::Error::other)?;
    // A file past the read limit would read as unreadable and be set aside on the next change,
    // taking the whole palette with it: such a change is refused instead.
    if bytes.len() > MAX_PALETTE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            "colors.json too large",
        ));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::meta::{MetaStore, MetaWrites};
    use crate::settings::{Settings, SettingsStore, SETTINGS_FILE};
    use crate::test_support::TempDir;

    const ID: &str = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
    const OWN: NoteColor = NoteColor::Own([0x11, 0x88, 0xaa]);

    /// The colors as 0.9.0 reads them: any other value fails the whole file.
    #[derive(Debug, serde::Deserialize, PartialEq, Eq, PartialOrd, Ord)]
    #[serde(rename_all = "lowercase")]
    enum OldColor {
        Lemon,
        Peach,
        Mint,
        Sky,
        Lilac,
        Rose,
        Sand,
        Slate,
    }

    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct OldSettings {
        new_note_color: OldColor,
        color_names: BTreeMap<OldColor, String>,
    }

    #[derive(serde::Deserialize)]
    struct OldLook {
        color: OldColor,
    }

    #[derive(serde::Deserialize)]
    struct OldMeta {
        notes: BTreeMap<String, BTreeMap<String, OldLook>>,
    }

    #[test]
    fn a_build_up_to_0_9_still_reads_settings_and_meta() {
        let dir = TempDir::new("palette-old-readers");
        let store = SettingsStore::open(dir.path());
        store.add_own_color(OWN).unwrap();
        let mut settings = store.get();
        settings.new_note_color = OWN;
        settings.color_names = BTreeMap::from([
            (NoteColor::Sky, "Work".to_owned()),
            (NoteColor::Teal, "Ideas".to_owned()),
        ]);
        store.set(settings).unwrap();
        let bytes = fs::read(dir.path().join(SETTINGS_FILE)).unwrap();
        let old: OldSettings = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(old.new_note_color, OldColor::Sky);
        assert_eq!(
            old.color_names,
            BTreeMap::from([(OldColor::Sky, "Work".to_owned())])
        );

        let path = dir.path().join("meta.json");
        let meta = MetaStore::open(&path, MetaWrites::Allowed);
        meta.update("general", ID, |look| look.color = NoteColor::Teal)
            .unwrap();
        let old: OldMeta = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(old.notes["general"][ID].color, OldColor::Mint);
        let again = MetaStore::open(&path, MetaWrites::Allowed);
        assert_eq!(again.get("general", ID).color, NoteColor::Teal);
    }

    #[test]
    fn the_palette_survives_a_reopen_and_an_old_build_rewriting_the_settings() {
        let dir = TempDir::new("palette-reopen");
        let store = SettingsStore::open(dir.path());
        store.add_own_color(OWN).unwrap();
        store.update_own_color(OWN, OWN, " Client ").unwrap();
        let mut settings = store.get();
        settings.new_note_color = NoteColor::Cocoa;
        settings.color_names = BTreeMap::from([(NoteColor::Snow, "Paper".to_owned())]);
        store.set(settings).unwrap();
        // An old build writes settings.json without the fields it does not know.
        fs::write(
            dir.path().join(SETTINGS_FILE),
            br#"{"version":1,"newNoteColor":"sand","colorNames":{}}"#,
        )
        .unwrap();
        let again = SettingsStore::open(dir.path()).get();
        assert_eq!(again.own_colors[0].name, "Client");
        assert_eq!(again.color_names[&NoteColor::Snow], "Paper");
        // Its shade went with the old write: the base stays.
        assert_eq!(again.new_note_color, NoteColor::Sand);
    }

    #[test]
    fn own_colors_are_checked_and_limited() {
        let dir = TempDir::new("palette-limits");
        let store = SettingsStore::open(dir.path());
        assert!(store.add_own_color(NoteColor::Sky).is_err());
        for n in 0..MAX_OWN_COLORS {
            store
                .add_own_color(NoteColor::Own([n as u8, 0, 0]))
                .unwrap();
        }
        assert!(store.add_own_color(OWN).is_err());
        let first = NoteColor::Own([0, 0, 0]);
        // One that is there already stays as it is.
        assert_eq!(
            store.add_own_color(first).unwrap().own_colors.len(),
            MAX_OWN_COLORS
        );
        assert!(store
            .update_own_color(first, NoteColor::Own([1, 0, 0]), "")
            .is_err());
        assert!(store.update_own_color(first, first, "a\nb").is_err());
        assert!(store.update_own_color(OWN, OWN, "").is_err());
        let left = store.remove_own_color(first).unwrap();
        assert_eq!(left.own_colors.len(), MAX_OWN_COLORS - 1);
    }

    #[test]
    fn a_broken_palette_is_set_aside_and_bad_entries_are_dropped() {
        let dir = TempDir::new("palette-broken");
        let path = dir.path().join(PALETTE_FILE);
        fs::write(&path, b"not json").unwrap();
        let store = SettingsStore::open(dir.path());
        assert!(store.get().own_colors.is_empty());
        store.add_own_color(OWN).unwrap();
        assert!(fs::read_dir(dir.path()).unwrap().any(|entry| entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("colors.json.broken-")));

        fs::write(
            &path,
            br##"{"version":1,"later":true,"own":[{"color":"red"},{"color":"sky"},
                {"color":"#000001","name":"a\u0007"},{"color":"#000001"}],
                "names":{"sky":"x","nope":"y","teal":"T"}}"##,
        )
        .unwrap();
        let store = SettingsStore::open(dir.path());
        let settings = store.get();
        assert_eq!(
            settings.own_colors,
            [OwnColor::new(NoteColor::Own([0, 0, 1]))]
        );
        assert_eq!(
            settings.color_names,
            BTreeMap::from([(NoteColor::Teal, "T".to_owned())])
        );
        store.add_own_color(OWN).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("later"));
    }

    #[test]
    fn the_color_of_new_notes_survives_a_reopen() {
        for color in [OWN, NoteColor::Teal] {
            let dir = TempDir::new("palette-new-note-color");
            let store = SettingsStore::open(dir.path());
            let mut settings = store.get();
            settings.new_note_color = color;
            store.set(settings).unwrap();
            assert_eq!(SettingsStore::open(dir.path()).get().new_note_color, color);
        }
    }

    #[test]
    fn a_shade_whose_base_no_longer_matches_is_ignored() {
        let dir = TempDir::new("palette-shade-mismatch");
        for shade in ["teal", "#1188aa"] {
            fs::write(
                dir.path().join(SETTINGS_FILE),
                format!(r#"{{"version":1,"newNoteColor":"rose","newNoteShade":"{shade}"}}"#),
            )
            .unwrap();
            let color = SettingsStore::open(dir.path()).get().new_note_color;
            assert_eq!(color, NoteColor::Rose, "{shade}");
        }
    }

    #[test]
    fn the_color_of_new_notes_follows_a_change_of_that_own_color() {
        let dir = TempDir::new("palette-follow");
        let store = SettingsStore::open(dir.path());
        let next = NoteColor::Own([0xaa, 0x33, 0x66]);
        store.add_own_color(OWN).unwrap();
        let mut settings = store.get();
        settings.new_note_color = OWN;
        store.set(settings).unwrap();
        let path = dir.path().join("meta.json");
        let meta = MetaStore::open(&path, MetaWrites::Allowed);
        meta.update("general", ID, |look| look.color = OWN).unwrap();
        assert_eq!(
            store
                .update_own_color(OWN, next, "")
                .unwrap()
                .new_note_color,
            next
        );
        assert_eq!(SettingsStore::open(dir.path()).get().new_note_color, next);
        // Notes that have the old color keep it.
        assert_eq!(meta.get("general", ID).color, OWN);
    }

    #[test]
    fn a_palette_past_the_read_limit_is_not_written() {
        let dir = TempDir::new("palette-too-large");
        let path = dir.path().join(PALETTE_FILE);
        let filler = "x".repeat(MAX_PALETTE_BYTES - 100);
        fs::write(&path, format!(r#"{{"version":1,"later":"{filler}"}}"#)).unwrap();
        let before = fs::read(&path).unwrap();
        let store = SettingsStore::open(dir.path());
        assert!(store.add_own_color(OWN).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    /// A store whose own color `OWN` is the color of new notes.
    fn store_with_own_new_note_color(dir: &TempDir) -> SettingsStore {
        let store = SettingsStore::open(dir.path());
        store.add_own_color(OWN).unwrap();
        let mut settings = store.get();
        settings.new_note_color = OWN;
        store.set(settings).unwrap();
        store
    }

    #[test]
    fn a_change_whose_settings_were_not_written_can_be_tried_again() {
        let dir = TempDir::new("palette-retry");
        let store = store_with_own_new_note_color(&dir);
        let next = NoteColor::Own([0xaa, 0x33, 0x66]);
        let palette = fs::read(dir.path().join(PALETTE_FILE)).unwrap();
        // A folder in the file's place: writing the settings fails on every platform.
        let settings_path = dir.path().join(SETTINGS_FILE);
        fs::remove_file(&settings_path).unwrap();
        fs::create_dir(&settings_path).unwrap();
        assert!(store.update_own_color(OWN, next, "").is_err());
        assert_eq!(fs::read(dir.path().join(PALETTE_FILE)).unwrap(), palette);
        fs::remove_dir(&settings_path).unwrap();
        let settings = store.update_own_color(OWN, next, "").unwrap();
        assert_eq!(settings.new_note_color, next);
        assert_eq!(settings.own_colors[0].color, next);
        assert_eq!(SettingsStore::open(dir.path()).get(), settings);
    }

    #[test]
    fn a_refused_palette_leaves_the_settings_as_they_are() {
        let dir = TempDir::new("palette-refused");
        let store = store_with_own_new_note_color(&dir);
        let path = dir.path().join(PALETTE_FILE);
        let filler = "x".repeat(MAX_PALETTE_BYTES - 100);
        fs::write(
            &path,
            format!(r##"{{"version":1,"own":[{{"color":"#1188aa"}}],"later":"{filler}"}}"##),
        )
        .unwrap();
        let settings = fs::read(dir.path().join(SETTINGS_FILE)).unwrap();
        let next = NoteColor::Own([0xaa, 0x33, 0x66]);
        let name = "n".repeat(40);
        assert!(matches!(
            store.update_own_color(OWN, next, &name),
            Err(crate::settings::SettingsError::Io { .. })
        ));
        assert_eq!(fs::read(dir.path().join(SETTINGS_FILE)).unwrap(), settings);
    }

    /// The window's settings are checked like any input; only the file is read forgivingly.
    #[test]
    fn a_window_cannot_send_a_color_that_is_none() {
        for json in [
            r#"{"newNoteColor":"red"}"#,
            r#"{"newNoteColor":"url(x)"}"#,
            r#"{"colorNames":{"nope":"x"}}"#,
        ] {
            assert!(serde_json::from_str::<Settings>(json).is_err(), "{json}");
        }
        let dir = TempDir::new("palette-forgiving-file");
        fs::write(
            dir.path().join(SETTINGS_FILE),
            br#"{"version":1,"language":"pl","newNoteColor":"red","colorNames":{"nope":"x","sky":"S"}}"#,
        )
        .unwrap();
        let settings = SettingsStore::open(dir.path()).get();
        assert_eq!(settings.language.as_deref(), Some("pl"));
        assert_eq!(settings.new_note_color, NoteColor::Lemon);
        assert_eq!(
            settings.color_names,
            BTreeMap::from([(NoteColor::Sky, "S".to_owned())])
        );
    }
}
