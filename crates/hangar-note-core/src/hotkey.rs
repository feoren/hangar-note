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
//! Two more combinations follow the same rules (ADR 0017): the quick search over every program,
//! Win+Alt+F by default ("find"), and a note from the clipboard, Win+Alt+V by default (V as in
//! paste). Neither is one of Windows' own documented Win+Alt combinations (B, D, H, K, Up, Down,
//! Enter, the digits) nor one of the Xbox Game Bar's (G, R, T, PrtScn); Win+Alt+Space was left
//! out, PowerToys' Command Palette opens with it. Each has its Shift variant and "off".
//!
//! Pure: `src-tauri` registers the accelerator through the global shortcut plugin and reports
//! the outcome with [`ShortcutState::after`].

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

/// A choice of a key combination for the whole system: its accelerator, `None` while off.
pub trait GlobalChoice: Copy {
    fn accelerator(self) -> Option<&'static str>;
}

/// What a key combination for the whole system does; each has its own choice in the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GlobalAction {
    /// A new sticky note (ADR 0012).
    NewNote,
    /// The quick search over every program (ADR 0017).
    QuickSearch,
    /// A new note from the text on the clipboard (ADR 0017).
    ClipboardNote,
    /// A new note from a part of the screen (ADR 0066).
    ScreenClip,
    /// The clipboard's text appended to the inbox note (ADR 0068).
    Inbox,
}

/// The stored choice of `settings.json` for any choice type: an unknown value reads as its
/// default, as [`tolerant`] does for the new note.
pub fn tolerant_choice<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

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

impl GlobalChoice for NewNoteShortcut {
    fn accelerator(self) -> Option<&'static str> {
        NewNoteShortcut::accelerator(self)
    }
}

/// The key combination of the quick search (ADR 0017). Strict like [`NewNoteShortcut`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum QuickSearchShortcut {
    Off,
    #[default]
    WinAltF,
    WinShiftAltF,
}

impl GlobalChoice for QuickSearchShortcut {
    fn accelerator(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::WinAltF => Some("super+alt+KeyF"),
            Self::WinShiftAltF => Some("super+shift+alt+KeyF"),
        }
    }
}

/// The key combination of a note from the clipboard (ADR 0017). Strict like [`NewNoteShortcut`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClipboardNoteShortcut {
    Off,
    #[default]
    WinAltV,
    WinShiftAltV,
}

impl GlobalChoice for ClipboardNoteShortcut {
    fn accelerator(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::WinAltV => Some("super+alt+KeyV"),
            Self::WinShiftAltV => Some("super+shift+alt+KeyV"),
        }
    }
}

/// The key combination of a part of the screen as a note (ADR 0066). Off by default: the person
/// switches it on. Strict like [`NewNoteShortcut`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ScreenClipShortcut {
    #[default]
    Off,
    WinAltS,
    WinShiftAltS,
}

impl GlobalChoice for ScreenClipShortcut {
    fn accelerator(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::WinAltS => Some("super+alt+KeyS"),
            Self::WinShiftAltS => Some("super+shift+alt+KeyS"),
        }
    }
}

/// The key combination that appends the clipboard to the inbox (ADR 0068), off by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InboxShortcut {
    #[default]
    Off,
    WinAltI,
    WinShiftAltI,
}

impl GlobalChoice for InboxShortcut {
    fn accelerator(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::WinAltI => Some("super+alt+KeyI"),
            Self::WinShiftAltI => Some("super+shift+alt+KeyI"),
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
    /// The system refused it: another program holds it. A calm hint, never an error dialog.
    Taken,
    /// Registered, but this desktop does not deliver it reliably: on Linux in a Wayland session or
    /// without an X server (ADR 0035, amending ADR 0012). The settings say so.
    Unreliable,
    /// Never registered: this platform lacks what the function needs (the note from the
    /// clipboard on Linux, ADR 0035). The settings say so.
    Unavailable,
}

impl ShortcutState {
    /// The state after trying to register `choice`; `registered` is `None` when nothing was tried
    /// (switched off).
    pub fn after(choice: impl GlobalChoice, registered: Option<bool>) -> Self {
        match (choice.accelerator(), registered) {
            (None, _) | (_, None) => Self::Off,
            (_, Some(true)) => Self::Active,
            (_, Some(false)) => Self::Taken,
        }
    }

    /// An active combination on a desktop that delivers it unreliably says so; every other state
    /// stays as it is.
    pub fn with_delivery(self, delivery: crate::linux_session::Delivery) -> Self {
        match (self, delivery) {
            (Self::Active, crate::linux_session::Delivery::Unreliable) => Self::Unreliable,
            _ => self,
        }
    }

    /// Whether the combination is registered with the system (it fires, at least sometimes).
    pub fn is_registered(self) -> bool {
        matches!(self, Self::Active | Self::Unreliable)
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

    /// ADR 0017: the two new choices are strict for a command and lenient in `settings.json`.
    #[test]
    fn the_quick_search_and_clipboard_choices_are_strict_and_read_leniently() {
        for (json, choice) in [
            ("\"off\"", QuickSearchShortcut::Off),
            ("\"win-alt-f\"", QuickSearchShortcut::WinAltF),
            ("\"win-shift-alt-f\"", QuickSearchShortcut::WinShiftAltF),
        ] {
            assert_eq!(
                serde_json::from_str::<QuickSearchShortcut>(json).unwrap(),
                choice
            );
        }
        for (json, choice) in [
            ("\"off\"", ClipboardNoteShortcut::Off),
            ("\"win-alt-v\"", ClipboardNoteShortcut::WinAltV),
            ("\"win-shift-alt-v\"", ClipboardNoteShortcut::WinShiftAltV),
        ] {
            assert_eq!(
                serde_json::from_str::<ClipboardNoteShortcut>(json).unwrap(),
                choice
            );
        }
        for wrong in [
            "\"win-alt-n\"",
            "\"win-alt-space\"",
            "\"WinAltF\"",
            "null",
            "1",
        ] {
            assert!(
                serde_json::from_str::<QuickSearchShortcut>(wrong).is_err(),
                "{wrong}"
            );
            assert!(
                serde_json::from_str::<ClipboardNoteShortcut>(wrong).is_err(),
                "{wrong}"
            );
        }
        #[derive(Deserialize)]
        struct Stored {
            #[serde(deserialize_with = "tolerant_choice")]
            search: QuickSearchShortcut,
            #[serde(deserialize_with = "tolerant_choice")]
            clip: ClipboardNoteShortcut,
        }
        let stored: Stored =
            serde_json::from_str(r#"{"search":"ctrl-alt-f","clip":"win-shift-alt-v"}"#).unwrap();
        assert_eq!(stored.search, QuickSearchShortcut::WinAltF);
        assert_eq!(stored.clip, ClipboardNoteShortcut::WinShiftAltV);
    }

    /// No two actions share a key, every choice holds the Windows key and none is AltGr.
    #[test]
    fn the_three_actions_never_share_a_combination() {
        let mut all: Vec<&str> = Vec::new();
        all.extend(
            [NewNoteShortcut::WinAltN, NewNoteShortcut::WinShiftAltN]
                .into_iter()
                .filter_map(GlobalChoice::accelerator),
        );
        all.extend(
            [
                QuickSearchShortcut::WinAltF,
                QuickSearchShortcut::WinShiftAltF,
            ]
            .into_iter()
            .filter_map(GlobalChoice::accelerator),
        );
        all.extend(
            [
                ClipboardNoteShortcut::WinAltV,
                ClipboardNoteShortcut::WinShiftAltV,
            ]
            .into_iter()
            .filter_map(GlobalChoice::accelerator),
        );
        all.extend(
            [InboxShortcut::WinAltI, InboxShortcut::WinShiftAltI]
                .into_iter()
                .filter_map(GlobalChoice::accelerator),
        );
        assert_eq!(InboxShortcut::default(), InboxShortcut::Off);
        let mut unique = all.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), 8, "{all:?}");
        for accelerator in all {
            let parts: Vec<&str> = accelerator.split('+').collect();
            assert!(parts.contains(&"super"), "{accelerator}");
            assert!(!parts.contains(&"ctrl"), "{accelerator}");
        }
        assert_eq!(GlobalChoice::accelerator(QuickSearchShortcut::Off), None);
        assert_eq!(GlobalChoice::accelerator(ClipboardNoteShortcut::Off), None);
        assert_eq!(
            ShortcutState::after(QuickSearchShortcut::WinAltF, Some(false)),
            ShortcutState::Taken
        );
        assert_eq!(
            ShortcutState::after(ClipboardNoteShortcut::Off, Some(true)),
            ShortcutState::Off
        );
    }

    #[test]
    fn an_unreliable_desktop_changes_only_an_active_state() {
        use crate::linux_session::Delivery::{Reliable, Unreliable};
        assert_eq!(
            ShortcutState::Active.with_delivery(Reliable),
            ShortcutState::Active
        );
        assert_eq!(
            ShortcutState::Active.with_delivery(Unreliable),
            ShortcutState::Unreliable
        );
        for state in [
            ShortcutState::Off,
            ShortcutState::Taken,
            ShortcutState::Unavailable,
        ] {
            assert_eq!(state.with_delivery(Unreliable), state);
        }
        assert!(ShortcutState::Unreliable.is_registered());
        assert!(!ShortcutState::Taken.is_registered());
        assert_eq!(
            serde_json::to_string(&ShortcutState::Unreliable).unwrap(),
            "\"unreliable\""
        );
        assert_eq!(
            serde_json::to_string(&ShortcutState::Unavailable).unwrap(),
            "\"unavailable\""
        );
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
