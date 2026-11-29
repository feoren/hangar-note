//! The key combination for a new note anywhere in the system (ADR 0012): a few fixed choices
//! instead of a recorder, so a person never ends up with a combination that types a character.
//!
//! Every choice holds the Windows key (Super on Linux, Cmd on macOS). Ctrl+Alt is AltGr on
//! Windows, so a Ctrl+Alt combination taken system wide swallows what AltGr types with that key
//! on some layouts: AltGr+N is "ń" on the Polish layout, AltGr+Shift+N "Ń". Win+Alt+N, the
//! default, is the key the OneNote desktop app uses for a quick note, so it is known where people
//! take notes; while OneNote holds it, the settings say so and offer Win+Shift+Alt+N, which
//! OneNote does not use (its Win+Shift+N opens OneNote).
//!
//! Pure: `src-tauri` registers the accelerator through the global shortcut plugin and reports
//! the outcome with [`ShortcutState::after`].

use serde::{Deserialize, Deserializer, Serialize};

/// The choice. Strict: a command naming anything else is refused (`invalid args`); only
/// `settings.json` reads leniently, through [`tolerant`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NewNoteShortcut {
    Off,
    #[default]
    WinAltN,
    WinShiftAltN,
}

/// The stored choice of `settings.json`: an unknown value reads as the default, so a newer
/// build's choice or a hand edit never throws away the other settings.
pub fn tolerant<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NewNoteShortcut, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

impl NewNoteShortcut {
    /// The accelerator in the format of the `global-hotkey` crate the plugin parses ("super" is
    /// the Windows key there, Cmd on macOS); `None` while switched off.
    pub fn accelerator(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::WinAltN => Some("super+alt+KeyN"),
            Self::WinShiftAltN => Some("super+shift+alt+KeyN"),
        }
    }
}

/// What the settings show beside the choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ShortcutState {
    /// Switched off.
    #[default]
    Off,
    /// Registered: the combination opens a new note.
    Active,
    /// The system refused it: another program holds it (or the desktop has no global shortcuts,
    /// as Wayland). A calm hint, never an error dialog.
    Taken,
}

impl ShortcutState {
    /// The state after trying to register `choice`; `registered` is `None` when nothing was tried
    /// (switched off).
    pub fn after(choice: NewNoteShortcut, registered: Option<bool>) -> Self {
        match (choice, registered) {
            (NewNoteShortcut::Off, _) | (_, None) => Self::Off,
            (_, Some(true)) => Self::Active,
            (_, Some(false)) => Self::Taken,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Deserialize)]
    struct Stored {
        #[serde(deserialize_with = "tolerant")]
        shortcut: NewNoteShortcut,
    }

    /// I1: what a command sends must be one of the three; anything else is refused.
    #[test]
    fn a_command_takes_the_three_choices_only() {
        for (json, choice) in [
            ("\"off\"", NewNoteShortcut::Off),
            ("\"win-alt-n\"", NewNoteShortcut::WinAltN),
            ("\"win-shift-alt-n\"", NewNoteShortcut::WinShiftAltN),
        ] {
            assert_eq!(
                serde_json::from_str::<NewNoteShortcut>(json).unwrap(),
                choice,
                "{json}"
            );
        }
        for wrong in [
            "\"ctrl-alt-n\"",
            "\"Off\"",
            "\"WinAltN\"",
            "null",
            "7",
            "\"\"",
        ] {
            assert!(
                serde_json::from_str::<NewNoteShortcut>(wrong).is_err(),
                "{wrong}"
            );
        }
    }

    #[test]
    fn the_default_is_win_alt_n_and_unknown_stored_values_read_as_it() {
        assert_eq!(NewNoteShortcut::default(), NewNoteShortcut::WinAltN);
        for (json, choice) in [
            ("\"off\"", NewNoteShortcut::Off),
            ("\"win-shift-alt-n\"", NewNoteShortcut::WinShiftAltN),
            ("\"ctrl-alt-n\"", NewNoteShortcut::WinAltN),
            ("null", NewNoteShortcut::WinAltN),
            ("7", NewNoteShortcut::WinAltN),
        ] {
            let stored: Stored = serde_json::from_str(&format!("{{\"shortcut\":{json}}}")).unwrap();
            assert_eq!(stored.shortcut, choice, "{json}");
        }
        assert_eq!(
            serde_json::to_string(&NewNoteShortcut::WinShiftAltN).unwrap(),
            "\"win-shift-alt-n\""
        );
    }

    /// No choice may be a Ctrl+Alt combination without the Windows key: that is AltGr, which types
    /// characters on many layouts (Polish AltGr+N is "ń").
    #[test]
    fn every_choice_holds_the_windows_key_and_never_altgr() {
        for choice in [NewNoteShortcut::WinAltN, NewNoteShortcut::WinShiftAltN] {
            let accelerator = choice.accelerator().unwrap();
            let parts: Vec<&str> = accelerator.split('+').collect();
            assert!(parts.contains(&"super"), "{accelerator}");
            assert!(
                !(parts.contains(&"ctrl") && parts.contains(&"alt")),
                "{accelerator}"
            );
            assert_eq!(parts.last(), Some(&"KeyN"));
        }
        assert_eq!(NewNoteShortcut::Off.accelerator(), None);
    }

    #[test]
    fn the_state_follows_the_registration() {
        use NewNoteShortcut::*;
        assert_eq!(ShortcutState::after(Off, None), ShortcutState::Off);
        assert_eq!(ShortcutState::after(Off, Some(true)), ShortcutState::Off);
        assert_eq!(ShortcutState::after(WinAltN, None), ShortcutState::Off);
        assert_eq!(
            ShortcutState::after(WinAltN, Some(true)),
            ShortcutState::Active
        );
        assert_eq!(
            ShortcutState::after(WinShiftAltN, Some(false)),
            ShortcutState::Taken
        );
        assert_eq!(
            serde_json::to_string(&ShortcutState::Taken).unwrap(),
            "\"taken\""
        );
    }
}
