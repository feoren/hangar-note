//! The icon in the notification area (ADR 0001): "All notes" (the notes area), "New note" (a
//! sticky note in General), "Note for today" (ADR 0015), "Show all notes" (every sticky note to
//! the front, a lost one back on the primary monitor), "Arrange sticky notes" (ADR 0018), "Quit".
//! A left click opens a new sticky note (ADR 0012), the one thing the icon is clicked for most; the gate
//! of `windows::new_sticky` lets the second half of a double click open nothing more. "Quit" lets
//! every editor save first (`windows::quit`). While an update of the app is on offer, the menu
//! starts with "Install update X.Y.Z-B" (ADR 0014), which installs it as the settings do.
//!
//! The texts come from the windows, which own all translations (`set_tray_labels`). Until the
//! first window has loaded, the menu shows the English defaults. Where the platform has no
//! working tray (some Linux desktops), building it fails, closing "All notes" closes it, and
//! closing the last window quits.

use std::sync::Mutex;

use serde::Deserialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager as _, Runtime};

use crate::jumplist::JumpList;
use crate::updates::{self, Updates};
use crate::windows;
use hangar_note_core::fsio::lock;
use hangar_note_core::i18n::{Key, Language, Translator};
use hangar_note_core::settings::SettingsStore;

pub const TRAY_ID: &str = "main";
const HUB_ITEM: &str = "hub";
const NEW_ITEM: &str = "new";
const TODAY_ITEM: &str = "today";
const SHOW_ALL_ITEM: &str = "show-all";
const ARRANGE_ITEM: &str = "arrange";
const QUIT_ITEM: &str = "quit";
const UPDATE_ITEM: &str = "update";
/// Where the update's version goes in [`TrayLabels::install_update`].
pub const VERSION_PLACEHOLDER: &str = "{version}";
/// Menu texts and tooltip are UI texts; a longer one is a mistake, not a translation.
const MAX_LABEL_CHARS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TrayLabels {
    pub all_notes: String,
    pub new_note: String,
    /// "Note for today" (ADR 0015): the notes area opens the note of the day.
    pub today: String,
    pub show_all: String,
    /// "Arrange sticky notes" (ADR 0018): every sticky note in columns on the primary monitor.
    pub arrange: String,
    pub quit: String,
    pub tooltip: String,
    /// The provisional title of a new note ("Note" becomes "Note 3").
    pub untitled: String,
    /// "Install update {version}" (ADR 0014), with [`VERSION_PLACEHOLDER`] for the version.
    pub install_update: String,
}

impl Default for TrayLabels {
    fn default() -> Self {
        Self {
            all_notes: "All notes".into(),
            new_note: "New note".into(),
            today: "Note for today".into(),
            show_all: "Show all notes".into(),
            arrange: "Arrange sticky notes".into(),
            quit: "Quit".into(),
            tooltip: "Hangar Note".into(),
            untitled: "Note".into(),
            install_update: format!("Install update {VERSION_PLACEHOLDER}"),
        }
    }
}

impl TrayLabels {
    /// One line each, without control characters, at most [`MAX_LABEL_CHARS`]; empty texts fall
    /// back to English so the menu never shows blank items.
    pub fn cleaned(&self) -> Self {
        let fallback = Self::default();
        let clean = |text: &str, fallback: String| {
            let text: String = text
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .take(MAX_LABEL_CHARS)
                .collect();
            let text = text.trim();
            if text.is_empty() {
                fallback
            } else {
                text.to_owned()
            }
        };
        Self {
            all_notes: clean(&self.all_notes, fallback.all_notes),
            new_note: clean(&self.new_note, fallback.new_note),
            today: clean(&self.today, fallback.today),
            show_all: clean(&self.show_all, fallback.show_all),
            arrange: clean(&self.arrange, fallback.arrange),
            quit: clean(&self.quit, fallback.quit),
            tooltip: clean(&self.tooltip, fallback.tooltip),
            untitled: clean(&self.untitled, fallback.untitled),
            install_update: if self.install_update.contains(VERSION_PLACEHOLDER) {
                clean(&self.install_update, fallback.install_update)
            } else {
                fallback.install_update
            },
        }
    }

    /// The menu text for installing `version`.
    pub fn install_update_label(&self, version: &str) -> String {
        self.install_update.replace(VERSION_PLACEHOLDER, version)
    }
}

/// The texts the menu shows now; "New note" takes its provisional title from them.
#[derive(Debug, Default)]
pub struct CurrentLabels(Mutex<TrayLabels>);

/// The provisional title of a new note in the language the windows chose. Before any window set
/// its texts (`hangar-note new` as the app starts) the language of `settings.json`; while that
/// follows the system, the system's UI language; else "Note".
pub fn untitled_label<R: Runtime>(app: &AppHandle<R>) -> String {
    let labels = current_labels(app);
    if labels != TrayLabels::default() {
        return labels.untitled;
    }
    settings_language(app)
        .map(|language| Translator::new(language).t(Key::NotesUntitled).to_owned())
        .unwrap_or(labels.untitled)
}

/// The language of `settings.json`; while that follows the system, the system's UI language.
/// `None` where neither is one the app speaks.
pub fn settings_language<R: Runtime>(app: &AppHandle<R>) -> Option<Language> {
    let chosen = app
        .try_state::<SettingsStore>()
        .and_then(|settings| settings.get().language);
    match chosen {
        Some(code) => Language::from_code(&code),
        None => system_language(),
    }
}

/// The UI language of the system, as far as the app speaks it.
fn system_language() -> Option<Language> {
    #[cfg(windows)]
    {
        // SAFETY: takes no arguments and only returns the user's UI language identifier.
        let langid = unsafe { ::windows::Win32::Globalization::GetUserDefaultUILanguage() };
        Language::from_windows_langid(langid)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The texts the menu shows now.
pub fn current_labels<R: Runtime>(app: &AppHandle<R>) -> TrayLabels {
    app.try_state::<CurrentLabels>()
        .map(|labels| lock(&labels.0).clone())
        .unwrap_or_default()
}

/// What a window's call to set the menu texts gets (security review B6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelsCall {
    /// The texts are set.
    Set,
    /// A sticky note, while the notes area exists or after texts were set: refused, as part of
    /// normal work (every sticky note sends its texts on each settings change), so not logged.
    Kept,
    /// Any other window: refused and logged.
    Refused,
}

/// Whether the window `caller` may set the menu texts (security review B6): the notes area
/// always; a sticky note only while there is no notes area and the texts are still the English
/// defaults, so a start with sticky notes alone gets its language, but a sticky view can never
/// overwrite what the notes area set.
pub fn may_set_labels(caller: &str, hub_exists: bool, current: &TrayLabels) -> LabelsCall {
    if caller == windows::HUB_LABEL {
        LabelsCall::Set
    } else if windows::sticky_of(caller).is_none() {
        LabelsCall::Refused
    } else if !hub_exists && *current == TrayLabels::default() {
        LabelsCall::Set
    } else {
        LabelsCall::Kept
    }
}

pub fn present<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.tray_by_id(TRAY_ID).is_some()
}

/// The update the menu offers now, displayed form.
fn offered_update<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    app.try_state::<Updates>()
        .and_then(|updates| updates.offered())
}

fn menu<R: Runtime>(app: &AppHandle<R>, labels: &TrayLabels) -> tauri::Result<Menu<R>> {
    let hub = MenuItem::with_id(app, HUB_ITEM, &labels.all_notes, true, None::<&str>)?;
    let new = MenuItem::with_id(app, NEW_ITEM, &labels.new_note, true, None::<&str>)?;
    let today = MenuItem::with_id(app, TODAY_ITEM, &labels.today, true, None::<&str>)?;
    let show_all = MenuItem::with_id(app, SHOW_ALL_ITEM, &labels.show_all, true, None::<&str>)?;
    let arrange = MenuItem::with_id(app, ARRANGE_ITEM, &labels.arrange, true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, QUIT_ITEM, &labels.quit, true, None::<&str>)?;
    match offered_update(app) {
        Some(version) => {
            let update = MenuItem::with_id(
                app,
                UPDATE_ITEM,
                labels.install_update_label(&version),
                true,
                None::<&str>,
            )?;
            let update_separator = PredefinedMenuItem::separator(app)?;
            Menu::with_items(
                app,
                &[
                    &update,
                    &update_separator,
                    &hub,
                    &new,
                    &today,
                    &show_all,
                    &arrange,
                    &separator,
                    &quit,
                ],
            )
        }
        None => Menu::with_items(
            app,
            &[&hub, &new, &today, &show_all, &arrange, &separator, &quit],
        ),
    }
}

/// "Install update" from the tray: as in the settings. Should it fail, the notes area opens and
/// says why in one calm sentence; the person clicked, so a window answering is expected.
fn install_update<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = updates::install(&app).await {
            eprintln!("hangar-note: update from the tray failed: {}", error.code());
            if let Err(error) = windows::open_hub(&app) {
                eprintln!("hangar-note: notes area not opened: {error}");
            }
        }
    });
}

fn on_menu<R: Runtime>(app: &AppHandle<R>, item: &str) {
    let result = match item {
        HUB_ITEM => windows::open_hub(app),
        NEW_ITEM => windows::new_sticky(app),
        TODAY_ITEM => {
            windows::open_today(app);
            Ok(())
        }
        SHOW_ALL_ITEM => {
            windows::show_all_stickies(app);
            Ok(())
        }
        ARRANGE_ITEM => {
            windows::arrange_stickies(app);
            Ok(())
        }
        QUIT_ITEM => {
            windows::quit(app);
            Ok(())
        }
        UPDATE_ITEM => {
            install_update(app);
            Ok(())
        }
        _ => Ok(()),
    };
    if let Err(error) = result {
        eprintln!("hangar-note: tray action failed: {error}");
    }
}

/// Builds the menu anew with the texts it has, after the update on offer changed.
pub fn refresh<R: Runtime>(app: &AppHandle<R>) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let labels = current_labels(app);
    let rebuilt = menu(app, &labels).and_then(|menu| tray.set_menu(Some(menu)));
    if let Err(error) = rebuilt {
        eprintln!("hangar-note: tray menu not updated: {error}");
    }
}

/// Builds the icon with the English defaults. An error means no tray on this desktop.
pub fn create<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let labels = TrayLabels::default();
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu(app, &labels)?)
        .tooltip(&labels.tooltip)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                // A double click is two clicks; `new_sticky`'s gate makes them one note.
                if let Err(error) = windows::new_sticky(tray.app_handle()) {
                    eprintln!("hangar-note: new note not opened: {error}");
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Replaces the menu and the tooltip with translated texts. Harmless to call again.
pub fn set_labels<R: Runtime>(app: &AppHandle<R>, labels: &TrayLabels) -> tauri::Result<()> {
    let labels = labels.cleaned();
    // Kept without a tray as well: untitled sticky windows take their name from it.
    if let Some(current) = app.try_state::<CurrentLabels>() {
        *lock(&current.0) = labels.clone();
    }
    // The jump list speaks the same language as the menu.
    if let Some(list) = app.try_state::<JumpList>() {
        list.update(&labels);
    }
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return Ok(());
    };
    tray.set_menu(Some(menu(app, &labels)?))?;
    tray.set_tooltip(Some(&labels.tooltip))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_one_short_line_with_english_fallbacks() {
        let labels = TrayLabels {
            all_notes: "Alle Notizen".into(),
            new_note: "Neue Notiz\r\n".into(),
            today: "Notiz für heute".into(),
            show_all: "x".repeat(200),
            arrange: "Haftnotizen ordnen".into(),
            quit: " ".into(),
            tooltip: String::new(),
            untitled: "Notiz".into(),
            install_update: "Update auf {version} installieren".into(),
        }
        .cleaned();
        assert_eq!(labels.all_notes, "Alle Notizen");
        assert_eq!(labels.new_note, "Neue Notiz");
        assert_eq!(labels.show_all.chars().count(), MAX_LABEL_CHARS);
        assert_eq!(labels.quit, "Quit");
        assert_eq!(labels.tooltip, "Hangar Note");
        assert_eq!(
            labels.install_update_label("0.5.0-70"),
            "Update auf 0.5.0-70 installieren"
        );
    }

    /// ADR 0014: the update item names the version; a text without the placeholder (a broken
    /// translation) gives the English one rather than an item that hides the version.
    #[test]
    fn the_update_item_names_the_version() {
        let defaults = TrayLabels::default();
        assert_eq!(
            defaults.install_update_label("0.5.0-70"),
            "Install update 0.5.0-70"
        );
        let broken = TrayLabels {
            install_update: "Update installieren".into(),
            ..TrayLabels::default()
        }
        .cleaned();
        assert_eq!(
            broken.install_update_label("0.5.0-70"),
            "Install update 0.5.0-70"
        );
    }

    #[test]
    fn only_the_notes_area_sets_the_texts_once_it_exists() {
        let sticky = "note-general-1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
        let defaults = TrayLabels::default();
        let german = TrayLabels {
            all_notes: "Alle Notizen".into(),
            ..TrayLabels::default()
        };
        assert_eq!(
            may_set_labels(windows::HUB_LABEL, true, &german),
            LabelsCall::Set
        );
        assert_eq!(
            may_set_labels(windows::HUB_LABEL, false, &defaults),
            LabelsCall::Set
        );
        // A sticky note alone, before anyone set the texts.
        assert_eq!(may_set_labels(sticky, false, &defaults), LabelsCall::Set);
        // Not once the notes area exists, nor once texts were set; that refusal is normal work.
        assert_eq!(may_set_labels(sticky, true, &defaults), LabelsCall::Kept);
        assert_eq!(may_set_labels(sticky, false, &german), LabelsCall::Kept);
        assert_eq!(may_set_labels(sticky, true, &german), LabelsCall::Kept);
        for other in ["main", "note-", ""] {
            for hub in [false, true] {
                assert_eq!(
                    may_set_labels(other, hub, &defaults),
                    LabelsCall::Refused,
                    "{other}"
                );
            }
        }
    }

    #[test]
    fn labels_arrive_as_in_the_contract() {
        let labels: TrayLabels = serde_json::from_value(serde_json::json!({
            "allNotes": "a", "newNote": "b", "showAll": "c", "quit": "d", "tooltip": "e",
            "untitled": "f", "installUpdate": "g {version}", "today": "h", "arrange": "i"
        }))
        .unwrap();
        assert_eq!(labels.show_all, "c");
        assert_eq!(labels.today, "h");
        assert_eq!(labels.arrange, "i");
        assert!(
            serde_json::from_value::<TrayLabels>(serde_json::json!({ "allNotes": "x" })).is_err()
        );
    }
}
