//! The icon in the notification area (ADR 0001): "All notes" (the notes area), "New note" (a
//! sticky note in General), "Note for today" (ADR 0015), "Show all notes" (every sticky note to
//! the front, a lost one back on the primary monitor), "Arrange sticky notes" (ADR 0018), the desk sets
//! once there are some (ADR 0048), "Quit".
//! A left click opens a new sticky note (ADR 0012), the one thing the icon is clicked for most; the gate
//! of `windows::new_sticky` lets the second half of a double click open nothing more. "Quit" lets
//! every editor save first (`windows::quit`). While an update of the app is on offer, the menu
//! starts with "Install update X.Y.Z-B" (ADR 0014), which installs it as the settings do.
//!
//! The texts come from the windows, which own all translations (`set_tray_labels`). Until the
//! first window has loaded, the menu shows the English defaults. Where the platform has no
//! working tray (some Linux desktops), building it fails, closing "All notes" closes it, and
//! closing the last window quits.
//!
//! Linux (ADR 0035): the icon sends no click events there (Tauri's tray documentation), so a left
//! click opens the menu and "New note" stands first in it. Building the icon succeeds on a
//! desktop that shows none (GNOME without the AppIndicator extension), so [`present`] also asks
//! the session bus whether a host for such icons is registered (`look_at_desktop`, Hangar's
//! solution) and, while none is, closing the notes area really closes it instead of hiding it
//! out of reach; starting the app again brings it back.

#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::Deserialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager as _, Runtime};

use crate::desk_sets;
use crate::jumplist::JumpList;
use crate::screen_clip;
use crate::updates::{self, Updates};
use crate::windows;
use hangar_note_core::fsio::lock;
#[cfg(target_os = "linux")]
use hangar_note_core::host_watch::HostWatch;
use hangar_note_core::i18n::{Key, Language, Translator};
use hangar_note_core::settings::SettingsStore;

pub const TRAY_ID: &str = "main";
const HUB_ITEM: &str = "hub";
const NEW_ITEM: &str = "new";
const TODAY_ITEM: &str = "today";
const INBOX_ITEM: &str = "inbox";
const SHOW_ALL_ITEM: &str = "show-all";
const ARRANGE_ITEM: &str = "arrange";
const QUIT_ITEM: &str = "quit";
const UPDATE_ITEM: &str = "update";
const SCREEN_CLIP_ITEM: &str = "screen-clip";
/// Before the ID of a desk set in its menu item's ID.
const SET_ITEM: &str = "set:";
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
    /// "New note from a screen area" (ADR 0066), Windows only.
    pub screen_clip: String,
    /// "Append clipboard to inbox" (ADR 0068).
    pub inbox: String,
    pub show_all: String,
    /// "Arrange sticky notes" (ADR 0018): every sticky note in columns on the primary monitor.
    pub arrange: String,
    /// The submenu of the desk sets (ADR 0048).
    pub desk_sets: String,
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
            screen_clip: "New note from a screen area".into(),
            inbox: "Add clipboard to inbox".into(),
            show_all: "Show all notes".into(),
            arrange: "Arrange sticky notes".into(),
            desk_sets: "Desktop sets".into(),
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
            screen_clip: clean(&self.screen_clip, fallback.screen_clip),
            inbox: clean(&self.inbox, fallback.inbox),
            show_all: clean(&self.show_all, fallback.show_all),
            arrange: clean(&self.arrange, fallback.arrange),
            desk_sets: clean(&self.desk_sets, fallback.desk_sets),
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
    #[cfg(unix)]
    {
        let read = |name: &str| std::env::var(name).ok();
        Language::from_posix_locale(
            read("LC_ALL").as_deref(),
            read("LC_MESSAGES").as_deref(),
            read("LANG").as_deref(),
        )
    }
    #[cfg(not(any(windows, unix)))]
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

/// Whether a notification area icon exists and the person can reach it: the icon is built and,
/// on Linux, the desktop has a host that draws it.
pub fn present<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.tray_by_id(TRAY_ID).is_some() && icon_reachable()
}

/// What the watcher last concluded about the notification area host; true until the first look.
#[cfg(target_os = "linux")]
static HOST_SHOWN: AtomicBool = AtomicBool::new(true);

#[cfg(target_os = "linux")]
fn icon_reachable() -> bool {
    HOST_SHOWN.load(Ordering::Relaxed)
}

#[cfg(not(target_os = "linux"))]
fn icon_reachable() -> bool {
    true
}

/// How long the desktop may take to answer each question of [`look_at_desktop`]: a service that
/// hangs counts as no answer instead of holding the watcher thread forever.
#[cfg(target_os = "linux")]
const QUESTION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

/// What the desktop says now: `(a host for notification area icons is registered, the screen is
/// locked)`. The icon exists for Tauri either way, so only the desktop can tell about the host:
/// an `org.kde.StatusNotifierWatcher` with a registered host. No bus, no watcher and no answer
/// within [`QUESTION_TIMEOUT`] all mean no host; no answer about the lock means not locked. The
/// lock is asked only while the host is missing: a host that answers needs no excuse.
///
/// The session bus connection is kept in `bus` between looks and made again only after a
/// failure of the connection itself (an unknown service on a bare desktop is no such failure).
#[cfg(target_os = "linux")]
fn look_at_desktop(bus: &mut Option<zbus::blocking::Connection>) -> (bool, bool) {
    const WATCHER: &str = "org.kde.StatusNotifierWatcher";
    if bus.is_none() {
        *bus = zbus::blocking::connection::Builder::session()
            .and_then(|builder| builder.method_timeout(QUESTION_TIMEOUT).build())
            .ok();
    }
    let Some(connection) = bus.as_ref() else {
        return (false, false);
    };
    let mut broken = false;
    let mut note = |error: &zbus::Error| broken |= connection_failed(error);
    let host = zbus::blocking::Proxy::new(connection, WATCHER, "/StatusNotifierWatcher", WATCHER)
        .and_then(|proxy| proxy.get_property::<bool>("IsStatusNotifierHostRegistered"))
        .inspect_err(&mut note)
        .unwrap_or(false);
    // GNOME's screen saver answers on its own name, the freedesktop one on the standard name
    // (KDE and others).
    let locked = !host
        && [
            ("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver"),
            (
                "org.freedesktop.ScreenSaver",
                "/org/freedesktop/ScreenSaver",
            ),
        ]
        .into_iter()
        .any(|(service, path)| {
            zbus::blocking::Proxy::new(connection, service, path, service)
                .and_then(|proxy| proxy.call::<_, _, bool>("GetActive", &()))
                .inspect_err(&mut note)
                .unwrap_or(false)
        });
    if broken {
        *bus = None;
    }
    (host, locked)
}

/// Whether an error says the bus connection itself is gone (an I/O failure, a timeout included),
/// as opposed to a service that is not there or refuses the question.
#[cfg(target_os = "linux")]
fn connection_failed(error: &zbus::Error) -> bool {
    matches!(error, zbus::Error::InputOutput(_))
}

/// Opens the notes area when the host is gone and no window of the app is visible, so the app
/// would run on with nothing to see or reach. Runs on the main thread, where windows are built.
#[cfg(target_os = "linux")]
fn open_hub_if_nothing_is_visible<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let any_visible = handle
            .webview_windows()
            .values()
            .any(|window| window.is_visible().unwrap_or(false));
        if !any_visible {
            let _ = windows::open_hub(&handle);
        }
    });
}

/// Looks at the desktop now and every few seconds (an extension or a panel may come and go), off
/// the main thread: the questions go over D-Bus, and [`present`] is asked from window events.
#[cfg(target_os = "linux")]
fn watch_host<R: Runtime>(app: AppHandle<R>) {
    let started = std::thread::Builder::new()
        .name("tray-host".into())
        .spawn(move || {
            let mut watch = HostWatch::new();
            let mut bus = None;
            loop {
                let (host, locked) = look_at_desktop(&mut bus);
                let lost = watch.look(host, locked);
                HOST_SHOWN.store(watch.shown(), Ordering::Relaxed);
                if lost {
                    open_hub_if_nothing_is_visible(&app);
                }
                std::thread::sleep(std::time::Duration::from_secs(5));
            }
        });
    if let Err(error) = started {
        eprintln!("hangar-note: the notification area is not watched: {error}");
    }
}

/// The menu's items in order. A left click opens a new note only where the platform sends click
/// events; on Linux it does not, so "New note" stands first in the menu.
fn item_order(clicks_open_new_note: bool) -> [&'static str; 6] {
    let [first, second] = if clicks_open_new_note {
        [HUB_ITEM, NEW_ITEM]
    } else {
        [NEW_ITEM, HUB_ITEM]
    };
    [
        first,
        second,
        TODAY_ITEM,
        INBOX_ITEM,
        SHOW_ALL_ITEM,
        ARRANGE_ITEM,
    ]
}

/// Whether a left click on the icon reaches the app (not on Linux).
const CLICKS_REACH_APP: bool = !cfg!(target_os = "linux");

/// The update the menu offers now, displayed form.
fn offered_update<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    app.try_state::<Updates>()
        .and_then(|updates| updates.offered())
}

fn menu<R: Runtime>(app: &AppHandle<R>, labels: &TrayLabels) -> tauri::Result<Menu<R>> {
    let item = |id: &'static str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let hub = item(HUB_ITEM, &labels.all_notes)?;
    let new = item(NEW_ITEM, &labels.new_note)?;
    let today = item(TODAY_ITEM, &labels.today)?;
    let screen_clip = item(SCREEN_CLIP_ITEM, &labels.screen_clip)?;
    let inbox = item(INBOX_ITEM, &labels.inbox)?;
    let show_all = item(SHOW_ALL_ITEM, &labels.show_all)?;
    let arrange = item(ARRANGE_ITEM, &labels.arrange)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = item(QUIT_ITEM, &labels.quit)?;
    let ordered = |id: &str| -> &MenuItem<R> {
        match id {
            HUB_ITEM => &hub,
            NEW_ITEM => &new,
            TODAY_ITEM => &today,
            INBOX_ITEM => &inbox,
            SHOW_ALL_ITEM => &show_all,
            _ => &arrange,
        }
    };
    let main_items: Vec<&MenuItem<R>> = item_order(CLICKS_REACH_APP)
        .into_iter()
        // Without a clipboard that can be checked there is nothing to append (ADR 0035).
        .filter(|id| *id != INBOX_ITEM || hangar_note_core::clip_note::available())
        .map(ordered)
        .collect();
    let update;
    let update_separator;
    let mut entries: Vec<&dyn tauri::menu::IsMenuItem<R>> = Vec::new();
    if let Some(version) = offered_update(app) {
        update = MenuItem::with_id(
            app,
            UPDATE_ITEM,
            labels.install_update_label(&version),
            true,
            None::<&str>,
        )?;
        update_separator = PredefinedMenuItem::separator(app)?;
        entries.push(&update);
        entries.push(&update_separator);
    }
    entries.extend(
        main_items
            .iter()
            .map(|item| *item as &dyn tauri::menu::IsMenuItem<R>),
    );
    if hangar_note_core::screen_clip::available() {
        // Right after the other ways to make a note.
        let at = entries.len() - 2;
        entries.insert(at, &screen_clip);
    }
    // The desk sets (ADR 0048), only once there is one.
    let sets = desk_sets::tray_sets(app)
        .into_iter()
        .map(|set| {
            // `&` marks a shortcut letter in a menu; doubled, it shows as itself.
            MenuItem::with_id(
                app,
                format!("{SET_ITEM}{}", set.id),
                set.name.replace('&', "&&"),
                true,
                None::<&str>,
            )
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let submenu;
    if !sets.is_empty() {
        let items: Vec<&dyn tauri::menu::IsMenuItem<R>> = sets
            .iter()
            .map(|item| item as &dyn tauri::menu::IsMenuItem<R>)
            .collect();
        submenu = Submenu::with_items(app, &labels.desk_sets, true, &items)?;
        entries.push(&submenu);
    }
    entries.push(&separator);
    entries.push(&quit);
    Menu::with_items(app, &entries)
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
        SCREEN_CLIP_ITEM => {
            screen_clip::take(app);
            Ok(())
        }
        SHOW_ALL_ITEM => {
            windows::show_all_stickies(app);
            Ok(())
        }
        INBOX_ITEM => {
            crate::inbox::take(app);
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
        _ => {
            if let Some(id) = item.strip_prefix(SET_ITEM) {
                desk_sets::switch_from_tray(app, id);
            }
            Ok(())
        }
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
    #[cfg(target_os = "linux")]
    watch_host(app.clone());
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
            screen_clip: "Notiz aus Bildschirmausschnitt".into(),
            inbox: "An den Eingang".into(),
            show_all: "x".repeat(200),
            arrange: "Haftnotizen ordnen".into(),
            desk_sets: "Sets".into(),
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

    /// ADR 0035: Linux sends no click events, so "New note" must be reachable in the menu, first.
    #[test]
    fn without_clicks_new_note_leads_the_menu() {
        assert_eq!(item_order(true)[0], HUB_ITEM);
        assert_eq!(item_order(false)[0], NEW_ITEM);
        for clicks in [true, false] {
            let order = item_order(clicks);
            for id in [
                HUB_ITEM,
                NEW_ITEM,
                TODAY_ITEM,
                INBOX_ITEM,
                SHOW_ALL_ITEM,
                ARRANGE_ITEM,
            ] {
                assert_eq!(order.iter().filter(|each| **each == id).count(), 1, "{id}");
            }
        }
        assert_eq!(CLICKS_REACH_APP, !cfg!(target_os = "linux"));
    }

    #[test]
    fn labels_arrive_as_in_the_contract() {
        let labels: TrayLabels = serde_json::from_value(serde_json::json!({
            "allNotes": "a", "newNote": "b", "showAll": "c", "quit": "d", "tooltip": "e",
            "untitled": "f", "installUpdate": "g {version}", "today": "h", "arrange": "i",
            "deskSets": "j", "screenClip": "k", "inbox": "l"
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
