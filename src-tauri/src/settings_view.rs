//! What a window learns of the settings. Only the notes area gets all of them: the rest names a
//! project folder (`last_project`), which no sticky note window needs and a shared note's never
//! receives (`capabilities/shared-note.json`).
//!
//! The `settings-changed` event carries nothing. A webview chooses the target it listens on, and
//! one that listens for any target hears every `emit_to` of the other windows, so a payload per
//! window would be no boundary. Each window reads `get_settings` again, which answers by the
//! calling window's label.

use std::collections::BTreeMap;

use serde::Serialize;

use hangar_note_core::locked::is_sticky_label;
use hangar_note_core::meta::NoteColor;
use hangar_note_core::palette::OwnColor;
use hangar_note_core::settings::{Accent, Appearance, Look, NoteFont, Settings, Theme};

use crate::windows::{self, HUB_LABEL};

/// What every note window needs to look right.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteLook {
    pub language: Option<String>,
    pub theme: Theme,
    pub light_appearance: Appearance,
    pub dark_appearance: Appearance,
    pub accent: Accent,
    pub look: Look,
    pub note_font: NoteFont,
    pub text_size: u16,
}

#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum WindowSettings {
    /// The notes area.
    Hub(Box<Settings>),
    /// A sticky note, private or shared: also the palette its color picker shows.
    #[serde(rename_all = "camelCase")]
    Sticky {
        #[serde(flatten)]
        look: NoteLook,
        color_names: BTreeMap<NoteColor, String>,
        own_colors: Vec<OwnColor>,
    },
    /// A locked note, and any window not named here: its look alone.
    Plain(NoteLook),
}

/// What `label` may learn; only the notes area gets everything.
pub fn for_window(label: &str, settings: &Settings) -> WindowSettings {
    if label == HUB_LABEL {
        return WindowSettings::Hub(Box::new(settings.clone()));
    }
    let look = NoteLook {
        language: settings.language.clone(),
        theme: settings.theme,
        light_appearance: settings.light_appearance,
        dark_appearance: settings.dark_appearance,
        accent: settings.accent,
        look: settings.look,
        note_font: settings.note_font,
        text_size: settings.text_size,
    };
    if windows::is_sticky(label) && !is_sticky_label(label) {
        WindowSettings::Sticky {
            look,
            color_names: settings.color_names.clone(),
            own_colors: settings.own_colors.clone(),
        }
    } else {
        WindowSettings::Plain(look)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = r"C:\work\secret-project";

    fn settings() -> Settings {
        Settings {
            last_project: Some(PROJECT.into()),
            color_names: BTreeMap::from([(NoteColor::default(), "Ideas".to_owned())]),
            ..Settings::default()
        }
    }

    fn sent(label: &str) -> (Vec<String>, String) {
        let value = serde_json::to_value(for_window(label, &settings())).unwrap();
        let keys = value.as_object().unwrap().keys().cloned().collect();
        (keys, value.to_string())
    }

    const LOOK: [&str; 8] = [
        "accent",
        "darkAppearance",
        "language",
        "lightAppearance",
        "look",
        "noteFont",
        "textSize",
        "theme",
    ];

    #[test]
    fn only_the_notes_area_learns_the_project_folder() {
        assert!(sent("hub").1.contains("secret-project"));
        for label in [
            "note-general-00000000-0000-4000-8000-000000000001",
            "shared-note-1",
            "locked-note-1",
            "search",
            "anything",
        ] {
            let (keys, text) = sent(label);
            assert!(!keys.iter().any(|k| k == "lastProject"), "{label}");
            assert!(!text.contains("secret-project"), "{label}");
        }
    }

    #[test]
    fn each_window_gets_only_the_fields_it_shows() {
        let mut sticky: Vec<&str> = LOOK.to_vec();
        sticky.extend(["colorNames", "ownColors"]);
        sticky.sort_unstable();
        for label in [
            "note-general-00000000-0000-4000-8000-000000000001",
            "shared-note-1",
        ] {
            assert_eq!(sent(label).0, sticky, "{label}");
        }
        for label in ["locked-note-1", "search", "anything"] {
            assert_eq!(sent(label).0, LOOK, "{label}");
        }
    }
}
