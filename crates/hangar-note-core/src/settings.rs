//! `settings.json` in Hangar Note's data folder (ADR 0001): language, theme, the color of new
//! notes, the personal names of the colors (ADR 0002, "Color categories"), "Always on top" of
//! the notes area, the look of the windows (ADR 0004), and what the notes area remembers across
//! restarts: whether its sidebar is open, the widths of its sidebar and its note list, and the
//! project its "Project" level showed last, the key combination for a new note anywhere in
//! the system (ADR 0012), and whether the app looks for updates by itself and when it last did
//! (ADR 0014), and the key combinations of the quick search and of a note from the clipboard
//! (ADR 0017).
//! "Start with the system" is not stored here: it is the OS state itself (autostart plugin).
//!
//! More than one process may keep the same file, each with its own copy in memory (a read-only
//! start beside the writer, a build of another version). So every change reads the file anew and
//! applies only its own fields to what is on disk now (read, modify, write), under
//! `.settings.json.lock` beside it, a short OS lock every writer takes (ADR 0009, read-only): no
//! process writes back what another one changed meanwhile.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::fsio::{
    lock, lock_path_beside, read_capped, take_lock, try_set_aside, write_atomic, StorageCode,
};
use crate::hotkey::{
    ClipboardNoteShortcut, InboxShortcut, NewNoteShortcut, QuickSearchShortcut, ScreenClipShortcut,
};
use crate::locked::IdleLimit;
use crate::meta::NoteColor;
use crate::palette::{self, OwnColor, Palette, PaletteRead};

pub const SETTINGS_FILE: &str = "settings.json";
pub const SETTINGS_VERSION: u32 = 1;
/// The UI languages, the same twelve as `LANGUAGES` in `src/i18n.ts`.
pub const LANGUAGES: [&str; 12] = [
    "de", "en", "el", "es", "fr", "it", "ja", "pl", "pt", "ru", "tr", "zh",
];
const MAX_SETTINGS_BYTES: usize = 64 * 1024;
/// How long a change waits for the other app's read-modify-write of the file; that takes a few
/// milliseconds, so running out means the other app hangs, and the change fails with `io`.
pub const SETTINGS_LOCK_WAIT: Duration = Duration::from_secs(2);
const SETTINGS_LOCK_RETRY: Duration = Duration::from_millis(5);
/// A color's own name is a short label for a chip, not a description.
pub const MAX_COLOR_NAME_CHARS: usize = 40;
/// The last project is a folder path the backend listed; longer ones are not real folders.
pub const MAX_PROJECT_PATH_CHARS: usize = 4096;
/// The sidebar's width in px: its default and the range a drag can give it (`src/sidebarWidth.ts`
/// holds the same numbers). A stored width outside the range is brought back into it.
pub const SIDEBAR_WIDTH_DEFAULT: u32 = 248;
pub const SIDEBAR_WIDTH_MIN: u32 = 180;
pub const SIDEBAR_WIDTH_MAX: u32 = 400;
/// The range of the note list's width in px (`LIST_WIDTH_*` in `src/columnWidth.ts`). The list has
/// no fixed default: without a stored width it grows with the window.
pub const LIST_WIDTH_MIN: u32 = 240;
pub const LIST_WIDTH_MAX: u32 = 640;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// A color set of the app (ADR 0045), the same twelve as in Hangar; its colors live in the
/// frontend (`appearance.ts`). Each belongs to the light or the dark mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    Light,
    Paper,
    Sage,
    Blossom,
    Fog,
    Twilight,
    Ocean,
    Plum,
    Espresso,
    Dark,
    Midnight,
    Contrast,
}

impl Appearance {
    pub fn is_light(self) -> bool {
        matches!(
            self,
            Self::Light | Self::Paper | Self::Sage | Self::Blossom | Self::Fog
        )
    }
}

fn default_light_appearance() -> Appearance {
    Appearance::Light
}

fn default_dark_appearance() -> Appearance {
    Appearance::Dark
}

/// A name this version does not know reads as none, so it never throws away the other settings.
fn tolerant_appearance<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Appearance>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

fn tolerant_light_appearance<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Appearance, D::Error> {
    Ok(tolerant_appearance(deserializer)?
        .filter(|appearance| appearance.is_light())
        .unwrap_or_else(default_light_appearance))
}

fn tolerant_dark_appearance<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Appearance, D::Error> {
    Ok(tolerant_appearance(deserializer)?
        .filter(|appearance| !appearance.is_light())
        .unwrap_or_else(default_dark_appearance))
}

/// The color of buttons, focus, selection and links; orange, the logo's, unless chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    Blue,
    Green,
    Violet,
    #[default]
    Orange,
    Pink,
}

impl<'de> Deserialize<'de> for Accent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(match value.as_str() {
            Some("blue") => Self::Blue,
            Some("green") => Self::Green,
            Some("violet") => Self::Violet,
            Some("pink") => Self::Pink,
            _ => Self::Orange,
        })
    }
}

/// How the notes area and the sticky notes look (ADR 0004). A value this version does not know
/// (written by a newer one, or by hand) reads as [`Look::Hangar`] instead of throwing away the
/// whole file, as an unknown theme would. That includes `"calm"`, a look of earlier builds that
/// was dropped: it is not migrated on disk, the next save writes the look shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    #[default]
    Hangar,
    Paper,
}

impl<'de> Deserialize<'de> for Look {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(match value.as_str() {
            Some("paper") => Self::Paper,
            _ => Self::Hangar,
        })
    }
}

/// How the cards of the paper look behave when they are moved (ADR 0039). A value this version does
/// not know reads as [`CardMode::Free`], so it never throws away the other settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CardMode {
    /// Cards cannot be moved.
    Fixed,
    /// A moved card comes to rest on the grid.
    Snap,
    /// A card lies exactly where it is dropped.
    #[default]
    Free,
}

impl<'de> Deserialize<'de> for CardMode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(match value.as_str() {
            Some("fixed") => Self::Fixed,
            Some("snap") => Self::Snap,
            _ => Self::Free,
        })
    }
}

/// What the notes list is sorted by (ADR 0061). A value this version does not know reads as
/// [`ListSort::Changed`], so it never throws away the other settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ListSort {
    /// The last change first.
    #[default]
    Changed,
    Title,
}

impl<'de> Deserialize<'de> for ListSort {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(match value.as_str() {
            Some("title") => Self::Title,
            _ => Self::Changed,
        })
    }
}

/// Where a sticky note opens (ADR 0043). A value this version does not know reads as
/// [`StickyOpen::Window`], so it never throws away the other settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StickyOpen {
    /// One window per note.
    #[default]
    Window,
    /// As a tab of the sticky window used last.
    Tabs,
}

/// How much of an open note the notes area shows in the note's color (ADR 0057). An unknown value
/// reads as [`NoteTint::Calm`], so it never throws away the other settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteTint {
    /// The head and an edge; the text stands on the color set's own background.
    #[default]
    Calm,
    /// The whole note.
    Full,
}

impl<'de> Deserialize<'de> for NoteTint {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(match value.as_str() {
            Some("full") => Self::Full,
            _ => Self::Calm,
        })
    }
}

/// The room the notes list and the sidebar give their entries (ADR 0081). An unknown value reads
/// as [`Density::Normal`], so it never throws away the other settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    Compact,
    #[default]
    Normal,
    Airy,
}

impl<'de> Deserialize<'de> for Density {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(match value.as_str() {
            Some("compact") => Self::Compact,
            Some("airy") => Self::Airy,
            _ => Self::Normal,
        })
    }
}

/// The lines of a note in the list when none were chosen: the title and one line of text.
pub const LIST_LINES_DEFAULT: u8 = 2;

fn default_list_lines() -> u8 {
    LIST_LINES_DEFAULT
}

/// 1 to 3; anything else reads as the default, so it never throws away the other settings.
fn tolerant_list_lines<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u8, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value.as_u64() {
        Some(1) => 1,
        Some(3) => 3,
        _ => LIST_LINES_DEFAULT,
    })
}

impl<'de> Deserialize<'de> for StickyOpen {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(match value.as_str() {
            Some("tabs") => Self::Tabs,
            _ => Self::Window,
        })
    }
}

/// The font the notes' text is shown in (ADR 0042); the window has the faces. Strict, so a window
/// cannot send another one; `parse_file` reads an unknown value in the file as the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoteFont {
    #[default]
    System,
    Inter,
    AtkinsonHyperlegible,
    IbmPlexSans,
    Literata,
    Lora,
    JetbrainsMono,
    FiraCode,
    Caveat,
    Kalam,
}

/// The sizes a note's text can have, in percent (ADR 0042).
pub const TEXT_SIZES: [u16; 11] = [70, 80, 90, 100, 110, 125, 150, 175, 200, 225, 250];
pub const TEXT_SIZE_DEFAULT: u16 = 100;

fn default_text_size() -> u16 {
    TEXT_SIZE_DEFAULT
}

/// What a new note of the day starts with (ADR 0015): nothing, or the built-in day plan, whose
/// text the window has in its language. A value this version does not know reads as
/// [`TodayTemplate::Blank`], so a hand edit never throws away the other settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TodayTemplate {
    #[default]
    Blank,
    DayPlan,
}

impl<'de> Deserialize<'de> for TodayTemplate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(match value.as_str() {
            Some("day-plan") => Self::DayPlan,
            _ => Self::Blank,
        })
    }
}

/// What the windows read and change. `language: null` follows the system language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub theme: Theme,
    /// The color set the light mode shows (ADR 0045), under a fixed theme as under the system's.
    /// `theme` keeps the mode alone, since a build without color sets would lose the whole file
    /// over a name it does not know. Such a build drops this and the next two when it writes.
    #[serde(
        default = "default_light_appearance",
        deserialize_with = "tolerant_light_appearance"
    )]
    pub light_appearance: Appearance,
    /// The same for the dark mode.
    #[serde(
        default = "default_dark_appearance",
        deserialize_with = "tolerant_dark_appearance"
    )]
    pub dark_appearance: Appearance,
    #[serde(default)]
    pub accent: Accent,
    /// The exact color. The file keeps its classic base here and the rest in `newNoteShade`
    /// (`color.rs`), so builds up to 0.9 still read the settings.
    #[serde(default)]
    pub new_note_color: NoteColor,
    /// The person's names of the colors ("Work", "Ideas"); a color without one shows its own name.
    /// `settings.json` holds the names of the eight classic colors, `colors.json` the others
    /// (`palette.rs`).
    #[serde(default)]
    pub color_names: BTreeMap<NoteColor, String>,
    /// The person's own colors, in their order. Kept in `colors.json`, which older builds never
    /// touch; changed only through [`SettingsStore::add_own_color`] and its neighbors.
    #[serde(default, skip_deserializing, skip_serializing_if = "Vec::is_empty")]
    pub own_colors: Vec<OwnColor>,
    /// The notes area stays above other windows ("Always on top"). Changed only through its own
    /// command (`set_hub_on_top`); [`SettingsStore::set`] keeps the stored value, so a window
    /// that sends its settings without this field never switches it off.
    #[serde(default)]
    pub hub_on_top: bool,
    /// The look of every window; switching it takes effect at once in all of them.
    #[serde(default)]
    pub look: Look,
    /// The notes area's sidebar is shown (wide windows). Open unless the person folded it away;
    /// a file without the field opens it. Changed only through `set_sidebar_open`, kept by
    /// [`SettingsStore::set`] like [`Settings::hub_on_top`].
    #[serde(default = "open_by_default")]
    pub sidebar_open: bool,
    /// The sidebar's width in px as the person dragged it; a file without the field, or with a
    /// value that is no width, gives the default. Changed only through `set_sidebar_width`.
    #[serde(
        default = "default_sidebar_width",
        deserialize_with = "tolerant_sidebar_width"
    )]
    pub sidebar_width: u32,
    /// The note list's width in px as the person dragged it; `None` (the default, and what a file
    /// without the field or with a value that is no width gives) lets it grow with the window.
    /// Changed only through `set_list_width`.
    #[serde(default, deserialize_with = "tolerant_list_width")]
    pub list_width: Option<u32>,
    /// The project the notes area's "Project" level showed last, for a start without a folder.
    /// Changed only through `set_last_project`, kept by [`SettingsStore::set`]; a stored value
    /// that is no valid project path reads as none.
    #[serde(default)]
    pub last_project: Option<PathBuf>,
    /// The key combination for a new note anywhere in the system (ADR 0012), on by default.
    /// Changed only through `set_new_note_shortcut`, which registers it; kept by
    /// [`SettingsStore::set`]. An older build drops the field when it writes the file, and the
    /// default applies again.
    #[serde(default, deserialize_with = "crate::hotkey::tolerant")]
    pub new_note_shortcut: NewNoteShortcut,
    /// The key combination of the quick search (ADR 0017), on by default. Changed only through
    /// `set_quick_search_shortcut`, kept by [`SettingsStore::set`]; an unknown value reads as the
    /// default.
    #[serde(default, deserialize_with = "crate::hotkey::tolerant_choice")]
    pub quick_search_shortcut: QuickSearchShortcut,
    /// The key combination of a note from the clipboard (ADR 0017), on by default. Changed only
    /// through `set_clipboard_note_shortcut`, kept by [`SettingsStore::set`].
    #[serde(default, deserialize_with = "crate::hotkey::tolerant_choice")]
    pub clipboard_note_shortcut: ClipboardNoteShortcut,
    /// The key combination of a part of the screen as a note (ADR 0066), stored through
    /// `set_screen_clip_shortcut`, kept by [`SettingsStore::set`]; off unless chosen, an unknown
    /// value reads as off.
    #[serde(default, deserialize_with = "crate::hotkey::tolerant_choice")]
    pub screen_clip_shortcut: ScreenClipShortcut,
    /// The key combination that appends the clipboard to the inbox (ADR 0068), off by default.
    /// Changed only through `set_inbox_shortcut`, kept by [`SettingsStore::set`].
    #[serde(default, deserialize_with = "crate::hotkey::tolerant_choice")]
    pub inbox_shortcut: InboxShortcut,
    /// The app looks for updates by itself, once a day (ADR 0014); on by default, and a file
    /// without the field or with a value that is no switch gives on. Changed only through
    /// `set_update_checks`, kept by [`SettingsStore::set`].
    #[serde(default = "open_by_default", deserialize_with = "tolerant_on")]
    pub update_checks: bool,
    /// When the last background check for updates went through, in seconds since the epoch;
    /// `None` before the first one, and for a value that is no such number. Written only by the
    /// backend (`set_last_update_check`), kept by [`SettingsStore::set`].
    #[serde(default, deserialize_with = "tolerant_seconds")]
    pub last_update_check: Option<u64>,
    /// What a new note of the day starts with; set by the settings page like the color of new
    /// notes. An older build drops the field when it writes the file, and the default applies.
    #[serde(default)]
    pub today_template: TodayTemplate,
    /// Hangar Note keeps earlier versions of the notes (ADR 0019); on by default, and a file
    /// without the field or with a value that is no switch gives on. Changed only through
    /// `set_keep_versions`, kept by [`SettingsStore::set`]: a window that sends its settings
    /// without the field never switches it.
    #[serde(default = "open_by_default", deserialize_with = "tolerant_on")]
    pub keep_versions: bool,
    /// How the paper look's cards behave when they are moved. Changed only through
    /// `set_card_mode`, kept by [`SettingsStore::set`].
    #[serde(default)]
    pub card_mode: CardMode,
    /// What the notes list is sorted by (ADR 0061). Changed only through `set_list_sort`, kept by
    /// [`SettingsStore::set`].
    #[serde(default)]
    pub list_sort: ListSort,
    /// Where a sticky note opens; set by the settings page like the color of new notes. An older
    /// build drops it when it writes the file, and the default applies.
    #[serde(default)]
    pub open_stickies: StickyOpen,
    /// How many lines a note takes in the list: its title, then the start of its text; set by the
    /// settings page. An older build drops it when it writes the file, and the default applies.
    #[serde(
        default = "default_list_lines",
        deserialize_with = "tolerant_list_lines"
    )]
    pub list_lines: u8,
    /// Whether the list shows a small picture of a note's first image (ADR 0080). An older build
    /// drops it when it writes the file, and the default applies.
    #[serde(default = "open_by_default", deserialize_with = "tolerant_on")]
    pub list_pictures: bool,
    /// How much of an open note shows its color; set by the settings page. An older build drops it
    /// when it writes the file, and the default applies.
    #[serde(default)]
    pub note_tint: NoteTint,
    /// The spacing of list and sidebar; set by the settings page. An older build drops it when it
    /// writes the file, and the default applies.
    #[serde(default)]
    pub density: Density,
    /// The font of the notes' text; set by the settings page like the color of new notes. An
    /// older build drops it when it writes the file, and the default applies.
    #[serde(default)]
    pub note_font: NoteFont,
    /// The size of the notes' text in percent, one of [`TEXT_SIZES`]. Changed only through
    /// [`SettingsStore::set_text_size`], kept by [`SettingsStore::set`].
    #[serde(default = "default_text_size")]
    pub text_size: u16,
    /// Whether tasks with a due date remind (ADR 0046). An older build drops it and the time when
    /// it writes the file, and the defaults apply.
    #[serde(default = "open_by_default", deserialize_with = "tolerant_on")]
    pub reminders: bool,
    /// Words that name another note are offered as links (ADR 0076).
    #[serde(default = "open_by_default")]
    pub link_hints: bool,
    /// Titles the person said not to offer. Changed only through `ignore_link_title` and
    /// `reset_ignored_links`, kept by [`SettingsStore::set`].
    #[serde(default)]
    pub ignored_link_titles: Vec<String>,
    /// When a task without a time reminds, `HH:MM`.
    #[serde(
        default = "default_reminder_time",
        deserialize_with = "tolerant_reminder_time"
    )]
    pub reminder_time: String,
    /// After how many minutes without input the locked notes lock (ADR 0053): 1, 5 or 15; any other
    /// value is the default. Changed only through `set_locked_minutes`, kept by
    /// [`SettingsStore::set`].
    #[serde(
        default = "default_locked_minutes",
        deserialize_with = "tolerant_locked_minutes"
    )]
    pub locked_minutes: u64,
    /// The introduction still waits (ADR 0064): on only for a person who never used the app here
    /// ([`SettingsStore::open`]). A file without the field, or with a value that is no switch, is
    /// one of earlier use, so it reads as off. A window can end it, never bring it back.
    #[serde(default, deserialize_with = "tolerant_off")]
    pub intro: bool,
}

pub const REMINDER_TIME_DEFAULT: &str = "09:00";

fn default_reminder_time() -> String {
    REMINDER_TIME_DEFAULT.to_owned()
}

/// `HH:MM` of a 24 hour clock.
pub fn valid_time(time: &str) -> bool {
    let bytes = time.as_bytes();
    bytes.len() == 5
        && bytes[2] == b':'
        && [0, 1, 3, 4].iter().all(|&at| bytes[at].is_ascii_digit())
        && &time[..2] < "24"
        && &time[3..] < "60"
}

fn tolerant_reminder_time<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(serde_json::Value::deserialize(deserializer)?
        .as_str()
        .filter(|time| valid_time(time))
        .map_or_else(default_reminder_time, str::to_owned))
}

const MAX_IGNORED_TITLES: usize = 500;
const MAX_IGNORED_TITLE_CHARS: usize = 200;

fn default_locked_minutes() -> u64 {
    IdleLimit::default().minutes()
}

fn tolerant_locked_minutes<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    let minutes = serde_json::Value::deserialize(deserializer)?.as_u64();
    Ok(IdleLimit::from_minutes(minutes.unwrap_or_default()).minutes())
}

fn open_by_default() -> bool {
    true
}

/// A switch that is on unless the file says `false`: anything else (a number, a text written by
/// hand) keeps the default rather than losing the other settings.
fn tolerant_on<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(deserializer)?
        .as_bool()
        .unwrap_or(true))
}

/// A switch that is off unless the file says `true`, as `tolerant_on` the other way round.
fn tolerant_off<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_bool().unwrap_or(false))
}

/// Whole seconds since the epoch, or `None` for anything else.
fn tolerant_seconds<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
    Ok(serde_json::Value::deserialize(deserializer)?.as_u64())
}

fn default_sidebar_width() -> u32 {
    SIDEBAR_WIDTH_DEFAULT
}

pub fn clamp_sidebar_width(width: u32) -> u32 {
    width.clamp(SIDEBAR_WIDTH_MIN, SIDEBAR_WIDTH_MAX)
}

pub fn clamp_list_width(width: u32) -> u32 {
    width.clamp(LIST_WIDTH_MIN, LIST_WIDTH_MAX)
}

/// A stored width as a whole number of px, or `None` for anything that is no finite number, so a
/// hand-edited file never loses its other settings over a width field.
fn width_value<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_f64()
        .filter(|width| width.is_finite())
        // Rounded and bounded before the cast, so it cannot overflow.
        .map(|width| width.round().clamp(0.0, f64::from(u32::MAX)) as u32))
}

/// The sidebar's width brought into its range; no width at all is the default.
fn tolerant_sidebar_width<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    Ok(width_value(deserializer)?.map_or(SIDEBAR_WIDTH_DEFAULT, clamp_sidebar_width))
}

/// The list's width brought into its range; no width at all is none.
fn tolerant_list_width<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u32>, D::Error> {
    Ok(width_value(deserializer)?.map(clamp_list_width))
}

impl Settings {
    /// Every name the person gave a color, an own color's included (the search names them).
    pub fn all_color_names(&self) -> BTreeMap<NoteColor, String> {
        let mut names = self.color_names.clone();
        names.extend(
            self.own_colors
                .iter()
                .filter(|own| !own.name.is_empty())
                .map(|own| (own.color, own.name.clone())),
        );
        names
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            theme: Theme::default(),
            light_appearance: Appearance::Light,
            dark_appearance: Appearance::Dark,
            accent: Accent::default(),
            new_note_color: NoteColor::default(),
            color_names: BTreeMap::new(),
            own_colors: Vec::new(),
            hub_on_top: false,
            look: Look::default(),
            sidebar_open: true,
            sidebar_width: SIDEBAR_WIDTH_DEFAULT,
            list_width: None,
            last_project: None,
            new_note_shortcut: NewNoteShortcut::default(),
            quick_search_shortcut: QuickSearchShortcut::default(),
            clipboard_note_shortcut: ClipboardNoteShortcut::default(),
            screen_clip_shortcut: ScreenClipShortcut::default(),
            inbox_shortcut: InboxShortcut::default(),
            update_checks: true,
            last_update_check: None,
            today_template: TodayTemplate::Blank,
            keep_versions: true,
            card_mode: CardMode::default(),
            list_sort: ListSort::default(),
            open_stickies: StickyOpen::default(),
            list_lines: LIST_LINES_DEFAULT,
            list_pictures: true,
            note_tint: NoteTint::default(),
            density: Density::default(),
            note_font: NoteFont::default(),
            text_size: TEXT_SIZE_DEFAULT,
            link_hints: true,
            ignored_link_titles: Vec::new(),
            reminders: true,
            reminder_time: default_reminder_time(),
            locked_minutes: default_locked_minutes(),
            intro: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsFile {
    version: u32,
    #[serde(flatten)]
    settings: Settings,
    /// The exact color of new notes where `newNoteColor` holds its base only.
    #[serde(
        default,
        deserialize_with = "crate::color::lenient_exact",
        skip_serializing_if = "Option::is_none"
    )]
    new_note_shade: Option<String>,
    /// What another build keeps in the file and this one does not know: read and written back.
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

/// Fields that are not carried along: the removed native app's (ADR 0010), and the own colors,
/// which live in `colors.json`.
const NOT_KEPT: [&str; 2] = ["stickyLineNumbers", "ownColors"];

/// The files of the data folder that only use of the app leaves behind. `install.json` and
/// `endpoint.json` are not among them: the very first start writes them itself. Nor are files that
/// say nothing new: `image-text.json` is a cache that can fill from Hangar's notes, and
/// `locked-seen.json`, `lock-slots.json` and `program-names.json` only come beside one of these.
const SIGNS_OF_USE: [&str; 12] = [
    crate::meta::META_FILE,
    palette::PALETTE_FILE,
    crate::categories::CATEGORIES_FILE,
    crate::marks::MARKS_FILE,
    crate::templates::TEMPLATES_FILE,
    crate::sets::SETS_FILE,
    crate::saved_searches::SEARCHES_FILE,
    crate::reminders::STATE_FILE,
    crate::locked::DESK_FILE,
    crate::locked::known::KNOWN_FILE,
    crate::note_chat::prefs::PREFS_FILE,
    crate::dictation::prefs::PREFS_FILE,
];

/// Whether nobody used the app with this data folder yet: neither settings nor any other trace of
/// use. A file that cannot be looked at counts as a trace, so a doubt never shows the
/// introduction. Notes written elsewhere (Hangar's folder) are the notes area's to look at.
fn never_used(dir: &Path) -> bool {
    std::iter::once(SETTINGS_FILE)
        .chain(SIGNS_OF_USE)
        .all(|name| matches!(dir.join(name).try_exists(), Ok(false)))
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("Unknown language")]
    UnknownLanguage,
    #[error("Invalid color name: at most {MAX_COLOR_NAME_CHARS} characters, no line breaks")]
    InvalidColorName,
    /// Not a color of one's own, one the palette has already, or one too many.
    #[error("Invalid color")]
    InvalidColor,
    #[error("Invalid text size")]
    InvalidTextSize,
    #[error("Invalid time")]
    InvalidTime,
    #[error("Invalid project: an absolute path of at most {MAX_PROJECT_PATH_CHARS} characters")]
    InvalidProject,
    /// Shown and logged without the path (security review B3).
    #[error("{}", crate::fsio::storage_log_io(path, source))]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl SettingsError {
    /// The fixed code of a failed write; the path stays in the log (`NotesError::storage_code`).
    pub fn storage_code(&self) -> Option<StorageCode> {
        match self {
            Self::Io { source, .. } => Some(StorageCode::of(source)),
            Self::UnknownLanguage
            | Self::InvalidColorName
            | Self::InvalidColor
            | Self::InvalidTextSize
            | Self::InvalidTime
            | Self::InvalidProject => None,
        }
    }

    /// The fixed code of every variant (security review B4).
    pub fn code(&self) -> &'static str {
        match self.storage_code() {
            Some(code) => code.as_str(),
            None => crate::notes::INVALID_CODE,
        }
    }
}

impl Serialize for SettingsError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

pub fn validate(settings: &Settings) -> Result<(), SettingsError> {
    if let Some(code) = &settings.language {
        if !LANGUAGES.contains(&code.as_str()) {
            return Err(SettingsError::UnknownLanguage);
        }
    }
    let bad_name = settings
        .color_names
        .values()
        .any(|name| name.is_empty() || !palette::valid_name(name));
    if bad_name {
        return Err(SettingsError::InvalidColorName);
    }
    if !TEXT_SIZES.contains(&settings.text_size) {
        return Err(SettingsError::InvalidTextSize);
    }
    if !valid_time(&settings.reminder_time) {
        return Err(SettingsError::InvalidTime);
    }
    if let Some(project) = &settings.last_project {
        if !valid_project(project) {
            return Err(SettingsError::InvalidProject);
        }
    }
    Ok(())
}

/// A project folder as the backend lists it: absolute, of a sane length, without control
/// characters (the path is shown as a tooltip and written into `settings.json`).
pub fn valid_project(path: &Path) -> bool {
    let text = path.to_string_lossy();
    path.is_absolute()
        && text.chars().count() <= MAX_PROJECT_PATH_CHARS
        && !text.chars().any(char::is_control)
}

/// Color names as the window typed them: trimmed, empty ones removed (the color's own name shows).
pub fn tidy(mut settings: Settings) -> Settings {
    settings.color_names = settings
        .color_names
        .into_iter()
        .map(|(color, name)| (color, name.trim().to_owned()))
        .filter(|(_, name)| !name.is_empty())
        .collect();
    settings
}

/// The stored settings with the palette of `colors.json` beside them.
fn load_all(path: &Path) -> Settings {
    let mut settings = load(path);
    if let PaletteRead::Valid(palette) = palette::read(&palette::path_beside(path)) {
        palette.apply(&mut settings);
    }
    settings
}

/// The stored settings; a missing, unreadable or invalid file gives the defaults, so a broken
/// file never keeps the app from starting.
pub fn load(path: &Path) -> Settings {
    read_valid(path).unwrap_or_default()
}

/// A file's content. A color, font or text size this build does not know costs that value alone,
/// not the settings; [`Settings`] itself stays strict, so a window cannot send one.
fn parse_file(bytes: &[u8]) -> Result<SettingsFile, serde_json::Error> {
    let mut value: serde_json::Value = serde_json::from_slice(bytes)?;
    if let Some(fields) = value.as_object_mut() {
        let known = |color: &serde_json::Value| color.as_str().and_then(NoteColor::parse);
        if fields
            .get("newNoteColor")
            .is_some_and(|c| known(c).is_none())
        {
            fields.remove("newNoteColor");
        }
        if let Some(names) = fields.get_mut("colorNames") {
            let kept = names
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(key, name)| NoteColor::parse(key).is_some() && name.is_string())
                .map(|(key, name)| (key.clone(), name.clone()))
                .collect();
            *names = serde_json::Value::Object(kept);
        }
    }
    if let Some(fields) = value.as_object_mut() {
        let font = |value: &serde_json::Value| NoteFont::deserialize(value).is_ok();
        if fields.get("noteFont").is_some_and(|value| !font(value)) {
            fields.remove("noteFont");
        }
        let size = |value: &serde_json::Value| {
            TEXT_SIZES
                .iter()
                .any(|size| value.as_u64() == Some(u64::from(*size)))
        };
        if fields.get("textSize").is_some_and(|value| !size(value)) {
            fields.remove("textSize");
        }
    }
    serde_json::from_value(value)
}

/// The settings of a file that is there and readable; `None` for a missing, unreadable or invalid
/// one.
fn read_valid(path: &Path) -> Option<Settings> {
    let bytes = match read_capped(path, MAX_SETTINGS_BYTES) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return None,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => {
            eprintln!(
                "hangar-note: not read: {}",
                crate::fsio::storage_log_io(path, &error)
            );
            return None;
        }
    };
    match parse_file(&bytes) {
        Ok(file) if file.version == SETTINGS_VERSION => {
            let mut settings = tidy(file.settings);
            settings.new_note_color =
                NoteColor::restored(settings.new_note_color, file.new_note_shade.as_deref());
            // The names of the other colors come from `colors.json` alone.
            settings.color_names.retain(|color, _| color.is_classic());
            if let Some(code) = &settings.language {
                if !LANGUAGES.contains(&code.as_str()) {
                    settings.language = None;
                }
            }
            if settings
                .last_project
                .as_deref()
                .is_some_and(|project| !valid_project(project))
            {
                settings.last_project = None;
            }
            if validate(&settings).is_err() {
                settings.color_names.clear();
            }
            Some(settings)
        }
        _ => None,
    }
}

/// The fields of the stored file this build does not know; none for a file that is not readable or
/// of another version, which is written over as a whole.
fn unknown_fields(path: &Path) -> serde_json::Map<String, serde_json::Value> {
    let Ok(Some(bytes)) = read_capped(path, MAX_SETTINGS_BYTES) else {
        return serde_json::Map::new();
    };
    match parse_file(&bytes) {
        Ok(file) if file.version == SETTINGS_VERSION => {
            let mut rest = file.rest;
            rest.retain(|name, _| !NOT_KEPT.contains(&name.as_str()));
            rest
        }
        _ => serde_json::Map::new(),
    }
}

/// Writes `settings` over the file, with the fields it holds that this build does not know. The
/// caller holds the file's lock.
pub fn save(path: &Path, settings: &Settings) -> Result<(), SettingsError> {
    validate(settings)?;
    let (base, shade) = settings.new_note_color.stored();
    let mut stored = settings.clone();
    stored.new_note_color = base;
    stored.color_names.retain(|color, _| color.is_classic());
    stored.own_colors.clear();
    let mut file = SettingsFile {
        version: SETTINGS_VERSION,
        settings: stored,
        new_note_shade: shade,
        rest: unknown_fields(path),
    };
    let io_error = |source| SettingsError::Io {
        path: path.to_path_buf(),
        source,
    };
    let encode = |file: &SettingsFile| {
        serde_json::to_vec_pretty(file).map_err(|e| io_error(io::Error::other(e)))
    };
    let mut bytes = encode(&file)?;
    // A file over the limit would not be read again: the known settings come first.
    if bytes.len() > MAX_SETTINGS_BYTES {
        file.rest.clear();
        bytes = encode(&file)?;
    }
    write_atomic(path, &bytes).map_err(io_error)
}

/// The settings in memory, written through on every change over the file as it is then.
#[derive(Debug)]
pub struct SettingsStore {
    path: PathBuf,
    /// `.settings.json.lock`: held across each read-modify-write, so the other app's change
    /// cannot fall between the read and the write.
    lock_path: PathBuf,
    current: Mutex<Settings>,
    /// A text size shown but not yet written ([`SettingsStore::set_text_size`]). Locked only
    /// while `current` is held, or alone.
    unsaved_size: Mutex<UnsavedSize>,
}

#[derive(Debug, Default, Clone, Copy)]
struct UnsavedSize {
    /// Counts the changes, so a write knows whether a newer one followed.
    ticket: u64,
    size: Option<u16>,
}

impl SettingsStore {
    /// In a data folder nobody used yet the introduction waits (ADR 0064); only memory says so
    /// until something is saved, so a start alone writes nothing.
    pub fn open(dir: &Path) -> Self {
        let path = dir.join(SETTINGS_FILE);
        let lock_path = lock_path_beside(&path);
        let mut settings = load_all(&path);
        settings.intro |= never_used(dir);
        let current = Mutex::new(settings);
        Self {
            path,
            lock_path,
            current,
            unsaved_size: Mutex::default(),
        }
    }

    pub fn get(&self) -> Settings {
        lock(&self.current).clone()
    }

    /// Everything but what the notes area changes through its own commands
    /// ([`Settings::hub_on_top`], [`Settings::sidebar_open`], [`Settings::sidebar_width`],
    /// [`Settings::list_width`], [`Settings::last_project`], [`Settings::new_note_shortcut`],
    /// [`Settings::quick_search_shortcut`], [`Settings::clipboard_note_shortcut`], [`Settings::screen_clip_shortcut`],
    /// [`Settings::update_checks`], [`Settings::last_update_check`], [`Settings::keep_versions`],
    /// [`Settings::card_mode`], [`Settings::list_sort`], [`Settings::locked_minutes`]): those keep their stored values, since the settings page sends its
    /// settings without them. [`Settings::intro`] can only be ended here.
    /// The fields are named one by one, so a new field has to be sorted to one side or the other.
    pub fn set(&self, settings: Settings) -> Result<Settings, SettingsError> {
        let Settings {
            language,
            theme,
            light_appearance,
            dark_appearance,
            accent,
            new_note_color,
            mut color_names,
            own_colors: _,
            look,
            hub_on_top: _,
            sidebar_open: _,
            sidebar_width: _,
            list_width: _,
            last_project: _,
            new_note_shortcut: _,
            quick_search_shortcut: _,
            clipboard_note_shortcut: _,
            screen_clip_shortcut: _,
            inbox_shortcut: _,
            update_checks: _,
            last_update_check: _,
            today_template,
            keep_versions: _,
            card_mode: _,
            list_sort: _,
            locked_minutes: _,
            open_stickies,
            list_lines,
            list_pictures,
            note_tint,
            density,
            reminders,
            link_hints,
            ignored_link_titles: _,
            reminder_time,
            note_font,
            text_size: _,
            intro,
        } = tidy(settings);
        // An own color's name lives with the color (`update_own_color`).
        color_names.retain(|color, _| !matches!(color, NoteColor::Own(_)));
        self.update(|stored| {
            stored.language = language;
            stored.theme = theme;
            stored.light_appearance = light_appearance;
            stored.dark_appearance = dark_appearance;
            stored.accent = accent;
            stored.new_note_color = new_note_color;
            stored.color_names = color_names;
            stored.look = look;
            stored.today_template = today_template;
            stored.note_font = note_font;
            stored.open_stickies = open_stickies;
            stored.list_lines = list_lines;
            stored.list_pictures = list_pictures;
            stored.note_tint = note_tint;
            stored.density = density;
            stored.reminders = reminders;
            stored.link_hints = link_hints;
            stored.reminder_time = reminder_time;
            stored.intro &= intro;
        })
    }

    /// One change to the stored settings, written through; nothing changes when the write fails.
    /// The change applies to the file as it is now, read under the lock file, so the other app's
    /// fields stay as it wrote them. Only a missing, unreadable or invalid file falls back to the
    /// copy in memory, which is then written over it as before. Memory holds what was written.
    fn update(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings, SettingsError> {
        self.try_update(|settings| {
            change(settings);
            Ok(())
        })
    }

    /// [`SettingsStore::update`] for a change that can be refused. The palette (`colors.json`) is
    /// read anew under its own lock file and written only when the change touched it.
    fn try_update(
        &self,
        change: impl FnOnce(&mut Settings) -> Result<(), SettingsError>,
    ) -> Result<Settings, SettingsError> {
        let palette_path = palette::path_beside(&self.path);
        let io_error = |path: &Path, source| SettingsError::Io {
            path: path.to_path_buf(),
            source,
        };
        // The lock files before the mutex: a reader of the copy in memory (`get`, on a UI thread)
        // never waits for the other app's write.
        let take = |path: &Path| {
            take_lock(path, SETTINGS_LOCK_WAIT, SETTINGS_LOCK_RETRY)
                .map_err(|source| io_error(path, source))
        };
        let _held = take(&self.lock_path)?;
        let _palette_held = take(&lock_path_beside(&palette_path))?;
        let mut current = lock(&self.current);
        let mut settings = read_valid(&self.path).map_or_else(
            || current.clone(),
            |mut settings| {
                // What `settings.json` does not hold stays as it was until `colors.json` says.
                Palette::of(&current).apply(&mut settings);
                settings
            },
        );
        // A size not yet written goes with whatever is written now, and is never undone by it.
        let unsaved = *lock(&self.unsaved_size);
        if let Some(size) = unsaved.size {
            settings.text_size = size;
        }
        let on_disk = palette::read(&palette_path);
        if let PaletteRead::Valid(palette) = &on_disk {
            palette.apply(&mut settings);
        }
        let before = Palette::of(&settings);
        change(&mut settings)?;
        validate(&settings)?;
        let after = Palette::of(&settings);
        let palette_error = |source| io_error(&palette_path, source);
        let unreadable = matches!(on_disk, PaletteRead::Unreadable);
        let palette = match on_disk {
            _ if after == before => None,
            PaletteRead::Failed(source) => return Err(palette_error(source)),
            PaletteRead::Valid(palette) => Some(palette.with(after)),
            PaletteRead::Missing | PaletteRead::Unreadable => Some(after),
        };
        let palette = palette
            .map(|palette| palette::encode(&palette))
            .transpose()
            .map_err(palette_error)?;
        // The settings before the palette: when either write fails, the palette still has the old
        // color, so the same change can be tried again.
        save(&self.path, &settings)?;
        if let Some(bytes) = palette {
            if unreadable {
                try_set_aside(&palette_path).map_err(palette_error)?;
            }
            write_atomic(&palette_path, &bytes).map_err(palette_error)?;
        }
        let mut pending = lock(&self.unsaved_size);
        if pending.ticket == unsaved.ticket {
            pending.size = None;
        }
        *current = settings.clone();
        Ok(settings)
    }

    /// Shows another size of the notes' text at once and leaves writing it to
    /// [`SettingsStore::save_text_size`], so turning the wheel does not write a file per step.
    /// Returns the settings to show, `None` when that size is shown already.
    pub fn set_text_size(&self, size: u16) -> Result<Option<Settings>, SettingsError> {
        if !TEXT_SIZES.contains(&size) {
            return Err(SettingsError::InvalidTextSize);
        }
        let mut current = lock(&self.current);
        if current.text_size == size {
            return Ok(None);
        }
        let mut unsaved = lock(&self.unsaved_size);
        unsaved.ticket += 1;
        unsaved.size = Some(size);
        current.text_size = size;
        Ok(Some(current.clone()))
    }

    /// Writes the size shown, if one still waits.
    pub fn save_text_size(&self) -> Result<(), SettingsError> {
        if lock(&self.unsaved_size).size.is_none() {
            return Ok(());
        }
        self.update(|_| {}).map(drop)
    }

    /// Adds a color of one's own at the end of the palette; one that is there already stays as
    /// it is.
    pub fn add_own_color(&self, color: NoteColor) -> Result<Settings, SettingsError> {
        self.try_update(|settings| {
            let known = settings.own_colors.iter().any(|own| own.color == color);
            if !matches!(color, NoteColor::Own(_))
                || (!known && settings.own_colors.len() >= palette::MAX_OWN_COLORS)
            {
                return Err(SettingsError::InvalidColor);
            }
            if !known {
                settings.own_colors.push(OwnColor::new(color));
            }
            Ok(())
        })
    }

    /// Changes an own color's value and name in its place; no note changes its color.
    pub fn update_own_color(
        &self,
        color: NoteColor,
        next: NoteColor,
        name: &str,
    ) -> Result<Settings, SettingsError> {
        let name = name.trim().to_owned();
        if !palette::valid_name(&name) {
            return Err(SettingsError::InvalidColorName);
        }
        self.try_update(|settings| {
            let taken = next != color && settings.own_colors.iter().any(|own| own.color == next);
            if !matches!(next, NoteColor::Own(_)) || taken {
                return Err(SettingsError::InvalidColor);
            }
            // New notes keep getting the color the person chose for them, as it now looks.
            // Notes that have the old value keep it.
            if settings.new_note_color == color {
                settings.new_note_color = next;
            }
            let own = settings
                .own_colors
                .iter_mut()
                .find(|own| own.color == color)
                .ok_or(SettingsError::InvalidColor)?;
            own.color = next;
            own.name = name;
            Ok(())
        })
    }

    /// Takes a color out of the palette; the notes that have it keep it.
    pub fn remove_own_color(&self, color: NoteColor) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.own_colors.retain(|own| own.color != color))
    }

    /// Switches "Always on top" of the notes area and stores it.
    pub fn set_hub_on_top(&self, on_top: bool) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.hub_on_top = on_top)
    }

    /// Shows or folds away the notes area's sidebar and stores it.
    pub fn set_sidebar_open(&self, open: bool) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.sidebar_open = open)
    }

    /// Stores the sidebar's width, brought into its range first.
    pub fn set_sidebar_width(&self, width: u32) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.sidebar_width = clamp_sidebar_width(width))
    }

    /// Stores the note list's width, brought into its range first; `None` lets it grow with the
    /// window again.
    pub fn set_list_width(&self, width: Option<u32>) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.list_width = width.map(clamp_list_width))
    }

    /// Remembers the project the "Project" level shows; `None` forgets it.
    pub fn set_last_project(&self, project: Option<PathBuf>) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.last_project = project)
    }

    /// Stores the key combination for a new note; the caller registers it.
    pub fn set_new_note_shortcut(
        &self,
        shortcut: NewNoteShortcut,
    ) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.new_note_shortcut = shortcut)
    }

    /// Stores the key combination of the quick search; the caller registers it.
    pub fn set_quick_search_shortcut(
        &self,
        shortcut: QuickSearchShortcut,
    ) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.quick_search_shortcut = shortcut)
    }

    /// Stores the key combination of the inbox; the caller registers it.
    pub fn set_inbox_shortcut(&self, shortcut: InboxShortcut) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.inbox_shortcut = shortcut)
    }

    /// Stores the key combination of a note from the clipboard; the caller registers it.
    pub fn set_clipboard_note_shortcut(
        &self,
        shortcut: ClipboardNoteShortcut,
    ) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.clipboard_note_shortcut = shortcut)
    }

    /// Stores the key combination of a part of the screen as a note.
    pub fn set_screen_clip_shortcut(
        &self,
        shortcut: ScreenClipShortcut,
    ) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.screen_clip_shortcut = shortcut)
    }

    /// Switches the automatic check for updates on or off and stores it.
    pub fn set_update_checks(&self, enabled: bool) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.update_checks = enabled)
    }

    /// Switches keeping earlier versions on or off (ADR 0019); the versions kept stay either way.
    pub fn set_keep_versions(&self, enabled: bool) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.keep_versions = enabled)
    }

    /// Stores the locked notes' time limit; a number that is none is the default.
    pub fn set_locked_minutes(&self, minutes: u64) -> Result<Settings, SettingsError> {
        let minutes = IdleLimit::from_minutes(minutes).minutes();
        self.update(|settings| settings.locked_minutes = minutes)
    }

    /// Stops offering `title` as a link (ADR 0076); the oldest goes once there are too many.
    pub fn ignore_link_title(&self, title: &str) -> Result<Settings, SettingsError> {
        let title: String = title.trim().chars().take(MAX_IGNORED_TITLE_CHARS).collect();
        self.update(|settings| {
            let ignored = &mut settings.ignored_link_titles;
            let known = ignored
                .iter()
                .any(|each| each.to_lowercase() == title.to_lowercase());
            if !title.is_empty() && !known {
                ignored.push(title);
                let over = ignored.len().saturating_sub(MAX_IGNORED_TITLES);
                ignored.drain(..over);
            }
        })
    }

    /// Offers one title again, in any case: its note was locked.
    pub fn unignore_link_title(&self, title: &str) -> Result<Settings, SettingsError> {
        let title: String = title.trim().chars().take(MAX_IGNORED_TITLE_CHARS).collect();
        let title = title.to_lowercase();
        self.update(|settings| {
            settings
                .ignored_link_titles
                .retain(|each| each.to_lowercase() != title);
        })
    }

    /// Offers every title again.
    pub fn reset_ignored_links(&self) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.ignored_link_titles.clear())
    }

    /// Stores what the notes list is sorted by (ADR 0061).
    pub fn set_list_sort(&self, sort: ListSort) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.list_sort = sort)
    }

    /// Stores how the paper look's cards behave when they are moved; no card's place changes.
    pub fn set_card_mode(&self, mode: CardMode) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.card_mode = mode)
    }

    /// Remembers when the last background check for updates went through.
    pub fn set_last_update_check(&self, seconds: u64) -> Result<Settings, SettingsError> {
        self.update(|settings| settings.last_update_check = Some(seconds))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::fs;

    #[test]
    fn ignored_link_titles_are_kept_once_and_survive_saving_the_settings() {
        let dir = TempDir::new("settings-ignored-links");
        let store = SettingsStore::open(dir.path());
        assert!(store.get().link_hints);
        store.ignore_link_title(" Budget ").unwrap();
        store.ignore_link_title("budget").unwrap();
        store.ignore_link_title("Other").unwrap();
        store.unignore_link_title("  BUDGET ").unwrap();
        assert_eq!(store.get().ignored_link_titles, ["Other"]);
        store.reset_ignored_links().unwrap();
        store.ignore_link_title("Budget").unwrap();
        let mut sent = Settings {
            link_hints: false,
            ..store.get()
        };
        sent.ignored_link_titles.clear();
        let saved = store.set(sent).unwrap();
        assert_eq!(saved.ignored_link_titles, ["Budget"]);
        assert!(!load(store.path()).link_hints);
        for n in 0..600 {
            store.ignore_link_title(&format!("title {n}")).unwrap();
        }
        assert_eq!(store.get().ignored_link_titles.len(), MAX_IGNORED_TITLES);
        let reset = store.reset_ignored_links().unwrap();
        assert!(reset.ignored_link_titles.is_empty());
    }

    #[test]
    fn defaults_without_a_file_and_a_round_trip() {
        let dir = TempDir::new("settings-roundtrip");
        let store = SettingsStore::open(dir.path());
        let untouched = Settings {
            intro: true,
            ..Settings::default()
        };
        assert_eq!(store.get(), untouched, "nobody used it yet");
        let changed = Settings {
            language: Some("pl".into()),
            theme: Theme::Dark,
            light_appearance: Appearance::Paper,
            dark_appearance: Appearance::Plum,
            accent: Accent::Blue,
            new_note_color: NoteColor::Mint,
            color_names: BTreeMap::from([(NoteColor::Sky, "Arbeit".to_owned())]),
            own_colors: Vec::new(),
            hub_on_top: false,
            look: Look::Paper,
            sidebar_open: true,
            sidebar_width: SIDEBAR_WIDTH_DEFAULT,
            list_width: None,
            last_project: None,
            new_note_shortcut: NewNoteShortcut::WinAltN,
            quick_search_shortcut: QuickSearchShortcut::WinAltF,
            clipboard_note_shortcut: ClipboardNoteShortcut::WinAltV,
            screen_clip_shortcut: ScreenClipShortcut::Off,
            inbox_shortcut: InboxShortcut::Off,
            update_checks: true,
            last_update_check: None,
            today_template: TodayTemplate::DayPlan,
            keep_versions: true,
            card_mode: CardMode::Free,
            list_sort: ListSort::Changed,
            open_stickies: StickyOpen::Window,
            list_lines: 3,
            list_pictures: false,
            note_tint: NoteTint::Full,
            density: Density::Airy,
            reminders: false,
            link_hints: false,
            ignored_link_titles: Vec::new(),
            reminder_time: "07:30".to_owned(),
            locked_minutes: 5,
            note_font: NoteFont::JetbrainsMono,
            text_size: TEXT_SIZE_DEFAULT,
            intro: true,
        };
        store.set(changed.clone()).unwrap();
        assert_eq!(SettingsStore::open(dir.path()).get(), changed);
        let json: serde_json::Value =
            serde_json::from_slice(&fs::read(store.path()).unwrap()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "version": 1, "language": "pl", "theme": "dark",
                "lightAppearance": "paper", "darkAppearance": "plum", "accent": "blue",
                "newNoteColor": "mint",
                "colorNames": { "sky": "Arbeit" }, "hubOnTop": false, "look": "paper",
                "sidebarOpen": true, "sidebarWidth": 248, "lockedMinutes": 5,
                "listWidth": null,
                "lastProject": null, "newNoteShortcut": "win-alt-n",
                "quickSearchShortcut": "win-alt-f", "clipboardNoteShortcut": "win-alt-v",
                "screenClipShortcut": "off", "inboxShortcut": "off",
                "updateChecks": true,
                "lastUpdateCheck": null, "todayTemplate": "day-plan",
                "keepVersions": true, "cardMode": "free", "listSort": "changed", "openStickies": "window", "listLines": 3, "listPictures": false, "noteTint": "full", "density": "airy", "reminders": false, "reminderTime": "07:30",
                "linkHints": false, "ignoredLinkTitles": [],
                "noteFont": "jetbrains-mono", "textSize": 100, "intro": true
            })
        );
    }

    /// ADR 0064: only a data folder without any trace of use has the introduction waiting.
    #[test]
    fn the_introduction_waits_only_where_nobody_used_the_app() {
        let fresh = TempDir::new("settings-intro-fresh");
        // The first start writes these itself, before the settings are read.
        fs::write(fresh.path().join("install.json"), "{}").unwrap();
        fs::write(fresh.path().join("endpoint.json"), "{}").unwrap();
        assert!(SettingsStore::open(fresh.path()).get().intro);
        assert!(!fresh.path().join(SETTINGS_FILE).exists(), "written later");
        // By name, so that a file which moves or goes from the list is noticed here.
        let signs = [
            "meta.json",
            "colors.json",
            "categories.json",
            "searches.json",
            "locked-vaults.json",
            "chat.json",
            "dictation.json",
        ];
        for sign in SIGNS_OF_USE.into_iter().chain(signs) {
            let dir = TempDir::new("settings-intro-sign");
            fs::write(dir.path().join(sign), "{}").unwrap();
            assert!(!SettingsStore::open(dir.path()).get().intro, "{sign}");
        }
        // Settings of an earlier version, a broken file and a value that is no switch.
        for text in [
            r#"{"version":1,"theme":"dark"}"#,
            "{ broken",
            r#"{"version":7}"#,
            r#"{"version":1,"intro":"yes"}"#,
        ] {
            let dir = TempDir::new("settings-intro-known");
            fs::write(dir.path().join(SETTINGS_FILE), text).unwrap();
            assert!(!SettingsStore::open(dir.path()).get().intro, "{text}");
        }
    }

    #[test]
    fn the_introduction_survives_other_changes_and_never_comes_back() {
        let dir = TempDir::new("settings-intro-end");
        let store = SettingsStore::open(dir.path());
        // The first check for updates writes the file: the introduction still waits after it.
        store.set_last_update_check(7).unwrap();
        let store = SettingsStore::open(dir.path());
        assert!(store.get().intro);
        let sent = |text: &str| serde_json::from_str::<Settings>(text).unwrap();
        assert!(
            store
                .set(sent(r#"{"theme":"dark","intro":true}"#))
                .unwrap()
                .intro
        );
        assert!(!store.set(sent(r#"{"intro":false}"#)).unwrap().intro);
        assert!(!store.set(sent(r#"{"intro":true}"#)).unwrap().intro);
        assert!(!SettingsStore::open(dir.path()).get().intro);
    }

    /// Another build's fields stay as it wrote them; what was retired and the own colors do not.
    #[test]
    fn a_change_keeps_the_fields_it_does_not_know() {
        let dir = TempDir::new("settings-unknown");
        let path = dir.path().join(SETTINGS_FILE);
        fs::write(
            &path,
            r#"{"version":1,"theme":"dark","later":{"a":[1,2]},"ownColors":[],"stickyLineNumbers":true}"#,
        )
        .unwrap();
        let store = SettingsStore::open(dir.path());
        store.set_hub_on_top(true).unwrap();
        store.set(Settings::default()).unwrap();
        let raw: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(raw["later"], serde_json::json!({ "a": [1, 2] }));
        assert_eq!(
            (&raw["theme"], &raw["hubOnTop"]),
            (&"system".into(), &true.into())
        );
        assert!(raw.get("ownColors").is_none() && raw.get("stickyLineNumbers").is_none());
    }

    /// ADR 0042: the size has a command of its own, shows at once and is written later, once.
    #[test]
    fn the_text_size_is_shown_at_once_and_written_later() {
        let dir = TempDir::new("settings-text-size");
        let store = SettingsStore::open(dir.path());
        assert!(store.set_text_size(100).unwrap().is_none(), "shown already");
        store.set_text_size(110).unwrap();
        let shown = store.set_text_size(125).unwrap().unwrap();
        assert_eq!((shown.text_size, store.get().text_size), (125, 125));
        assert!(!store.path().exists(), "a step writes nothing");
        store.save_text_size().unwrap();
        assert_eq!(load(store.path()).text_size, 125);
        // The settings page's save keeps a size still waiting, and writes it along.
        store.set_text_size(150).unwrap();
        let saved = store.set(Settings::default()).unwrap();
        assert_eq!(saved.text_size, 150);
        assert_eq!(load(store.path()).text_size, 150);
        // The app's end writes what waits.
        store.set_text_size(70).unwrap();
        store.save_text_size().unwrap();
        assert_eq!(load(store.path()).text_size, 70);
        for odd in [0, 69, 101, 300] {
            assert!(store.set_text_size(odd).is_err(), "{odd}");
        }
    }

    /// ADR 0042: unknown values in the file cost themselves alone; from a window they are refused.
    #[test]
    fn the_note_font_and_size_read_forgivingly_from_the_file_alone() {
        assert!(serde_json::from_str::<Settings>(r#"{"noteFont":"comic"}"#).is_err());
        let dir = TempDir::new("settings-note-font");
        fs::write(
            dir.path().join(SETTINGS_FILE),
            br#"{"version":1,"language":"pl","noteFont":"comic","textSize":1000}"#,
        )
        .unwrap();
        let read = SettingsStore::open(dir.path()).get();
        assert_eq!(read.language.as_deref(), Some("pl"));
        assert_eq!((read.note_font, read.text_size), (NoteFont::System, 100));
    }

    /// ADR 0015: the start of a note of the day is the settings page's to set; a file without it,
    /// or with a value this build does not know, starts it blank.
    #[test]
    fn the_today_template_reads_leniently() {
        let read = |json: &str| {
            serde_json::from_str::<Settings>(json)
                .unwrap()
                .today_template
        };
        assert_eq!(read("{}"), TodayTemplate::Blank);
        assert_eq!(
            read(r#"{"todayTemplate":"day-plan"}"#),
            TodayTemplate::DayPlan
        );
        assert_eq!(read(r#"{"todayTemplate":"weekly"}"#), TodayTemplate::Blank);
        assert_eq!(read(r#"{"todayTemplate":3}"#), TodayTemplate::Blank);
    }

    /// ADR 0019: keeping earlier versions is on unless the file says `false`, and only its own
    /// switch changes it; the settings page's save keeps it.
    #[test]
    fn keeping_versions_has_its_own_switch_and_is_on_by_default() {
        let read = |json: &str| {
            serde_json::from_str::<Settings>(json)
                .unwrap()
                .keep_versions
        };
        assert!(read("{}"));
        assert!(read(r#"{"keepVersions":"no"}"#));
        assert!(!read(r#"{"keepVersions":false}"#));
        let dir = TempDir::new("settings-versions");
        let store = SettingsStore::open(dir.path());
        assert!(!store.set_keep_versions(false).unwrap().keep_versions);
        let saved = store
            .set(Settings {
                keep_versions: true,
                ..Settings::default()
            })
            .unwrap();
        assert!(!saved.keep_versions);
        assert!(!SettingsStore::open(dir.path()).get().keep_versions);
    }

    /// ADR 0053: 1, 5 or 15 minutes, never "never"; only its own command changes it.
    #[test]
    fn the_locked_notes_time_limit_has_its_own_command() {
        let read = |json: &str| {
            serde_json::from_str::<Settings>(json)
                .unwrap()
                .locked_minutes
        };
        for json in [
            "{}",
            r#"{"lockedMinutes":0}"#,
            r#"{"lockedMinutes":-1}"#,
            r#"{"lockedMinutes":7}"#,
            r#"{"lockedMinutes":"never"}"#,
            r#"{"lockedMinutes":null}"#,
        ] {
            assert_eq!(read(json), 5, "{json}");
        }
        assert_eq!(read(r#"{"lockedMinutes":15}"#), 15);
        let dir = TempDir::new("settings-locked-minutes");
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.set_locked_minutes(1).unwrap().locked_minutes, 1);
        let saved = store.set(Settings::default()).unwrap();
        assert_eq!(saved.locked_minutes, 1);
        assert_eq!(SettingsStore::open(dir.path()).get().locked_minutes, 1);
        assert_eq!(store.set_locked_minutes(900).unwrap().locked_minutes, 5);
    }

    /// ADR 0043: one window per note unless the person chose tabs; an unknown value and a file
    /// of an older build read as that default.
    #[test]
    fn sticky_notes_open_in_their_own_window_unless_tabs_are_chosen() {
        let dir = TempDir::new("settings-open-stickies");
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.get().open_stickies, StickyOpen::Window);
        let mut sent = store.get();
        sent.open_stickies = StickyOpen::Tabs;
        assert_eq!(store.set(sent).unwrap().open_stickies, StickyOpen::Tabs);
        assert_eq!(load(store.path()).open_stickies, StickyOpen::Tabs);
        for text in [
            r#"{"version":1,"theme":"dark"}"#,
            r#"{"version":1,"theme":"dark","openStickies":"pages"}"#,
            r#"{"version":1,"theme":"dark","openStickies":7}"#,
        ] {
            fs::write(store.path(), text).unwrap();
            let loaded = load(store.path());
            assert_eq!(loaded.open_stickies, StickyOpen::Window, "{text}");
            assert_eq!(loaded.theme, Theme::Dark, "{text}");
        }
    }

    /// ADR 0045: an unknown or misplaced color set never costs the other settings.
    #[test]
    fn color_sets_read_tolerantly_and_keep_to_their_mode() {
        let dir = TempDir::new("settings-appearance");
        let store = SettingsStore::open(dir.path());
        for value in [r#""fog""#, r#""neon""#, "7", "null"] {
            let text = format!(
                r#"{{"version":1,"theme":"dark","lightAppearance":"plum","darkAppearance":{value},"accent":{value}}}"#
            );
            fs::write(store.path(), &text).unwrap();
            let loaded = load(store.path());
            assert_eq!(loaded.theme, Theme::Dark, "{text}");
            assert_eq!(loaded.light_appearance, Appearance::Light, "{text}");
            assert_eq!(loaded.dark_appearance, Appearance::Dark, "{text}");
            assert_eq!(loaded.accent, Accent::Orange, "{text}");
        }
    }

    #[test]
    fn a_note_takes_one_to_three_lines_in_the_list_two_unless_chosen() {
        let dir = TempDir::new("settings-list-lines");
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.get().list_lines, 2);
        let mut sent = store.get();
        sent.list_lines = 1;
        assert_eq!(store.set(sent).unwrap().list_lines, 1);
        assert_eq!(load(store.path()).list_lines, 1);
        for value in ["0", "4", "-1", r#""three""#, "null"] {
            let text = format!(r#"{{"version":1,"theme":"dark","listLines":{value}}}"#);
            fs::write(store.path(), &text).unwrap();
            let loaded = load(store.path());
            assert_eq!(loaded.list_lines, 2, "{text}");
            assert_eq!(loaded.theme, Theme::Dark, "{text}");
        }
    }

    /// ADR 0057: only the head and an edge are colored unless the person chose the whole note; a
    /// file of an older build and an unknown value read as that default.
    #[test]
    fn an_open_note_is_tinted_calmly_unless_the_whole_note_is_chosen() {
        let dir = TempDir::new("settings-note-tint");
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.get().note_tint, NoteTint::Calm);
        let mut sent = store.get();
        sent.note_tint = NoteTint::Full;
        assert_eq!(store.set(sent).unwrap().note_tint, NoteTint::Full);
        assert_eq!(load(store.path()).note_tint, NoteTint::Full);
        for text in [
            r#"{"version":1,"theme":"dark"}"#,
            r#"{"version":1,"theme":"dark","noteTint":"half"}"#,
            r#"{"version":1,"theme":"dark","noteTint":7}"#,
        ] {
            fs::write(store.path(), text).unwrap();
            let loaded = load(store.path());
            assert_eq!(loaded.note_tint, NoteTint::Calm, "{text}");
            assert_eq!(loaded.theme, Theme::Dark, "{text}");
        }
    }

    /// ADR 0081: normal unless chosen; a file of an older build and an unknown value read so.
    #[test]
    fn the_spacing_is_normal_unless_another_is_chosen() {
        let dir = TempDir::new("settings-density");
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.get().density, Density::Normal);
        for density in [Density::Compact, Density::Airy] {
            let mut sent = store.get();
            sent.density = density;
            assert_eq!(store.set(sent).unwrap().density, density);
            assert_eq!(load(store.path()).density, density);
        }
        for text in [
            r#"{"version":1,"theme":"dark"}"#,
            r#"{"version":1,"theme":"dark","density":"tiny"}"#,
            r#"{"version":1,"theme":"dark","density":7}"#,
        ] {
            fs::write(store.path(), text).unwrap();
            let loaded = load(store.path());
            assert_eq!(loaded.density, Density::Normal, "{text}");
            assert_eq!(loaded.theme, Theme::Dark, "{text}");
        }
    }

    /// ADR 0061: the order has its own command, and a value of a newer build loses nothing.
    #[test]
    fn the_list_sort_has_its_own_command_and_reads_an_unknown_value_as_changed() {
        let dir = TempDir::new("settings-list-sort");
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.get().list_sort, ListSort::Changed);
        assert_eq!(
            store.set_list_sort(ListSort::Title).unwrap().list_sort,
            ListSort::Title
        );
        // The settings page sends its settings without it; the stored order stays.
        let sent = Settings {
            list_sort: ListSort::Changed,
            ..store.get()
        };
        assert_eq!(store.set(sent).unwrap().list_sort, ListSort::Title);
        fs::write(
            store.path(),
            r#"{"version":1,"theme":"dark","listSort":"created"}"#,
        )
        .unwrap();
        let loaded = load(store.path());
        assert_eq!(
            (loaded.list_sort, loaded.theme),
            (ListSort::Changed, Theme::Dark)
        );
    }

    /// ADR 0039: cards are free unless the person chose otherwise, only the board's own switch
    /// changes that, and a value this build does not know never loses the other settings.
    #[test]
    fn the_card_mode_has_its_own_command_and_is_free_by_default() {
        let dir = TempDir::new("settings-card-mode");
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.get().card_mode, CardMode::Free);
        for (mode, text) in [
            (CardMode::Fixed, "fixed"),
            (CardMode::Snap, "snap"),
            (CardMode::Free, "free"),
        ] {
            assert_eq!(store.set_card_mode(mode).unwrap().card_mode, mode);
            assert_eq!(load(store.path()).card_mode, mode);
            assert_eq!(serde_json::to_value(mode).unwrap(), text);
        }
        store.set_card_mode(CardMode::Snap).unwrap();
        let sent: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(store.set(sent).unwrap().card_mode, CardMode::Snap);
        for text in [
            r#"{"version":1,"theme":"dark","cardMode":"magnet"}"#,
            r#"{"version":1,"theme":"dark","cardMode":3}"#,
            r#"{"version":1,"theme":"dark","cardMode":null}"#,
            r#"{"version":1,"theme":"dark"}"#,
        ] {
            fs::write(store.path(), text).unwrap();
            let loaded = load(store.path());
            assert_eq!(loaded.card_mode, CardMode::Free, "{text}");
            assert_eq!(loaded.theme, Theme::Dark, "{text}");
        }
    }

    #[test]
    fn always_on_top_of_the_notes_area_has_its_own_switch() {
        let dir = TempDir::new("settings-on-top");
        let store = SettingsStore::open(dir.path());
        assert!(!store.get().hub_on_top);
        let saved = store.set_hub_on_top(true).unwrap();
        assert!(saved.hub_on_top);
        assert!(SettingsStore::open(dir.path()).get().hub_on_top);
        // The other settings, sent without it or with another value, keep it.
        let other = Settings {
            theme: Theme::Light,
            hub_on_top: false,
            ..Settings::default()
        };
        let saved = store.set(other).unwrap();
        assert!(saved.hub_on_top);
        assert_eq!(saved.theme, Theme::Light);
        let sent: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert!(store.set(sent).unwrap().hub_on_top);
        assert!(!store.set_hub_on_top(false).unwrap().hub_on_top);
        assert_eq!(load(store.path()).theme, Theme::Dark);
    }

    /// ADR 0012: the key combination has its own command; the settings page's save keeps it, a
    /// file without it (or with a value this build does not know) gives Win+Alt+N.
    #[test]
    fn the_new_note_shortcut_has_its_own_command_and_a_default() {
        let dir = TempDir::new("settings-shortcut");
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.get().new_note_shortcut, NewNoteShortcut::WinAltN);
        let saved = store.set_new_note_shortcut(NewNoteShortcut::Off).unwrap();
        assert_eq!(saved.new_note_shortcut, NewNoteShortcut::Off);
        let sent: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(
            store.set(sent).unwrap().new_note_shortcut,
            NewNoteShortcut::Off
        );
        assert_eq!(load(store.path()).new_note_shortcut, NewNoteShortcut::Off);
        fs::write(
            store.path(),
            r#"{"version":1,"theme":"dark","newNoteShortcut":"hyper-n"}"#,
        )
        .unwrap();
        let loaded = load(store.path());
        assert_eq!(
            (loaded.theme, loaded.new_note_shortcut),
            (Theme::Dark, NewNoteShortcut::WinAltN)
        );
    }

    /// ADR 0017: both new key combinations have their own command and a default; the settings
    /// page's save keeps them, an unknown stored value reads as the default.
    #[test]
    fn the_quick_search_and_clipboard_shortcuts_have_their_own_commands() {
        let dir = TempDir::new("settings-more-shortcuts");
        let store = SettingsStore::open(dir.path());
        let shown = store.get();
        assert_eq!(shown.quick_search_shortcut, QuickSearchShortcut::WinAltF);
        assert_eq!(
            shown.clipboard_note_shortcut,
            ClipboardNoteShortcut::WinAltV
        );
        store
            .set_quick_search_shortcut(QuickSearchShortcut::Off)
            .unwrap();
        let saved = store
            .set_clipboard_note_shortcut(ClipboardNoteShortcut::WinShiftAltV)
            .unwrap();
        assert_eq!(saved.quick_search_shortcut, QuickSearchShortcut::Off);
        let sent: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        let kept = store.set(sent).unwrap();
        assert_eq!(kept.quick_search_shortcut, QuickSearchShortcut::Off);
        assert_eq!(
            kept.clipboard_note_shortcut,
            ClipboardNoteShortcut::WinShiftAltV
        );
        fs::write(
            store.path(),
            r#"{"version":1,"theme":"dark","quickSearchShortcut":"win-alt-space","clipboardNoteShortcut":7}"#,
        )
        .unwrap();
        let loaded = load(store.path());
        assert_eq!(loaded.theme, Theme::Dark);
        assert_eq!(loaded.quick_search_shortcut, QuickSearchShortcut::WinAltF);
        assert_eq!(
            loaded.clipboard_note_shortcut,
            ClipboardNoteShortcut::WinAltV
        );
    }

    /// ADR 0014: the automatic update check is on by default, has its own command, and the
    /// settings page's save keeps it and the time of the last check; a value that is no switch or
    /// no number of seconds gives the default without losing the rest of the file.
    #[test]
    fn the_update_check_has_its_own_command_and_is_on_by_default() {
        let dir = TempDir::new("settings-updates");
        let store = SettingsStore::open(dir.path());
        assert!(store.get().update_checks);
        assert_eq!(store.get().last_update_check, None);
        assert!(!store.set_update_checks(false).unwrap().update_checks);
        let saved = store.set_last_update_check(1_800_000_000).unwrap();
        assert_eq!(saved.last_update_check, Some(1_800_000_000));
        let sent: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert!(sent.update_checks);
        let saved = store.set(sent).unwrap();
        assert!(!saved.update_checks);
        assert_eq!(saved.last_update_check, Some(1_800_000_000));
        let loaded = load(store.path());
        assert_eq!(
            (loaded.update_checks, loaded.last_update_check),
            (false, Some(1_800_000_000))
        );
        for (switch, seconds) in [
            ("\"no\"", "\"yesterday\""),
            ("0", "-5"),
            ("null", "1.5"),
            ("{}", "[]"),
        ] {
            fs::write(
                store.path(),
                format!(
                    r#"{{"version":1,"theme":"dark","updateChecks":{switch},"lastUpdateCheck":{seconds}}}"#
                ),
            )
            .unwrap();
            let loaded = load(store.path());
            assert_eq!(
                (loaded.theme, loaded.update_checks, loaded.last_update_check),
                (Theme::Dark, true, None),
                "{switch} {seconds}"
            );
        }
    }

    /// A file of the removed native app still carries `stickyLineNumbers` (ADR 0010): it loads
    /// with all its other fields, and the next write drops the field.
    #[test]
    fn a_file_with_the_old_line_numbers_field_still_loads() {
        let dir = TempDir::new("settings-old-field");
        let store = SettingsStore::open(dir.path());
        fs::write(
            store.path(),
            r#"{"version":1,"theme":"dark","look":"paper","stickyLineNumbers":true}"#,
        )
        .unwrap();
        let loaded = load(store.path());
        assert_eq!((loaded.theme, loaded.look), (Theme::Dark, Look::Paper));
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.set_hub_on_top(true).unwrap().theme, Theme::Dark);
        let raw: serde_json::Value =
            serde_json::from_slice(&fs::read(store.path()).unwrap()).unwrap();
        assert!(raw.get("stickyLineNumbers").is_none());
        assert_eq!(raw["theme"], "dark");
    }

    #[test]
    fn unknown_languages_are_refused_and_dropped_on_load() {
        let dir = TempDir::new("settings-language");
        let store = SettingsStore::open(dir.path());
        let bad = Settings {
            language: Some("../x".into()),
            ..Settings::default()
        };
        assert!(matches!(
            store.set(bad),
            Err(SettingsError::UnknownLanguage)
        ));
        let untouched = Settings {
            intro: true,
            ..Settings::default()
        };
        assert_eq!(store.get(), untouched);
        fs::write(
            store.path(),
            r#"{"version":1,"language":"xx","theme":"light","newNoteColor":"sky"}"#,
        )
        .unwrap();
        let loaded = load(store.path());
        assert_eq!(loaded.language, None);
        assert_eq!(loaded.theme, Theme::Light);
        assert_eq!(loaded.new_note_color, NoteColor::Sky);
    }

    #[test]
    fn color_names_are_short_single_lines() {
        let dir = TempDir::new("settings-names");
        let store = SettingsStore::open(dir.path());
        let named = |name: &str| Settings {
            color_names: BTreeMap::from([(NoteColor::Mint, name.to_owned())]),
            ..Settings::default()
        };
        assert!(matches!(
            store.set(named(
                "a
b"
            )),
            Err(SettingsError::InvalidColorName)
        ));
        assert!(matches!(
            store.set(named(&"x".repeat(MAX_COLOR_NAME_CHARS + 1))),
            Err(SettingsError::InvalidColorName)
        ));
        // Blank means "no own name"; outer spaces go.
        assert!(store.set(named("  ")).unwrap().color_names.is_empty());
        let saved = store.set(named(" Ideen ")).unwrap();
        assert_eq!(saved.color_names[&NoteColor::Mint], "Ideen");
        // Files from v1 without names still load.
        fs::write(store.path(), r#"{"version":1,"theme":"dark"}"#).unwrap();
        assert!(load(store.path()).color_names.is_empty());
    }

    #[test]
    fn the_look_is_read_written_and_falls_back_to_hangar() {
        let dir = TempDir::new("settings-look");
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.get().look, Look::Hangar);
        for look in [Look::Paper, Look::Hangar] {
            let saved = store
                .set(Settings {
                    look,
                    ..Settings::default()
                })
                .unwrap();
            assert_eq!(saved.look, look);
            assert_eq!(load(store.path()).look, look);
        }
        let sent: Settings = serde_json::from_str(r#"{"look":"paper"}"#).unwrap();
        assert_eq!(sent.look, Look::Paper);
        assert_eq!(serde_json::to_value(Look::Hangar).unwrap(), "hangar");
        // A look this version does not know, the dropped "calm" of earlier builds, or no look at
        // all, is the hangar one; the rest of the file stays.
        for text in [
            r#"{"version":1,"theme":"dark","look":"calm"}"#,
            r#"{"version":1,"theme":"dark","look":"neon"}"#,
            r#"{"version":1,"theme":"dark","look":7}"#,
            r#"{"version":1,"theme":"dark","look":null}"#,
            r#"{"version":1,"theme":"dark"}"#,
        ] {
            fs::write(store.path(), text).unwrap();
            let loaded = load(store.path());
            assert_eq!(loaded.look, Look::Hangar, "{text}");
            assert_eq!(loaded.theme, Theme::Dark, "{text}");
        }
        // The other settings and "Always on top" keep the look.
        // A stored "calm" is written as "hangar" with the next save.
        fs::write(store.path(), r#"{"version":1,"look":"calm"}"#).unwrap();
        let reopened = SettingsStore::open(dir.path());
        reopened.set(reopened.get()).unwrap();
        let raw: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(store.path()).unwrap()).unwrap();
        assert_eq!(raw["look"], "hangar");
        store
            .set(Settings {
                look: Look::Paper,
                ..Settings::default()
            })
            .unwrap();
        assert_eq!(store.set_hub_on_top(true).unwrap().look, Look::Paper);
    }

    fn project() -> PathBuf {
        PathBuf::from(if cfg!(windows) {
            r"C:\Projects\website"
        } else {
            "/projects/website"
        })
    }

    #[test]
    fn the_sidebar_is_open_by_default_and_remembers_being_folded() {
        let dir = TempDir::new("settings-sidebar");
        let store = SettingsStore::open(dir.path());
        assert!(store.get().sidebar_open);
        assert!(!store.set_sidebar_open(false).unwrap().sidebar_open);
        assert!(!SettingsStore::open(dir.path()).get().sidebar_open);
        // The settings page sends its settings without the field; the folded sidebar stays.
        let sent: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert!(sent.sidebar_open);
        assert!(!store.set(sent).unwrap().sidebar_open);
        assert!(store.set_sidebar_open(true).unwrap().sidebar_open);
        // Files written before the field existed open it.
        fs::write(store.path(), r#"{"version":1,"theme":"dark"}"#).unwrap();
        assert!(load(store.path()).sidebar_open);
        fs::write(store.path(), r#"{"version":1,"sidebarOpen":false}"#).unwrap();
        assert!(!load(store.path()).sidebar_open);
    }

    #[test]
    fn the_sidebar_width_is_kept_within_its_range() {
        let dir = TempDir::new("settings-width");
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.get().sidebar_width, SIDEBAR_WIDTH_DEFAULT);
        assert_eq!(store.set_sidebar_width(300).unwrap().sidebar_width, 300);
        assert_eq!(SettingsStore::open(dir.path()).get().sidebar_width, 300);
        assert_eq!(
            store.set_sidebar_width(20).unwrap().sidebar_width,
            SIDEBAR_WIDTH_MIN
        );
        assert_eq!(
            store.set_sidebar_width(5000).unwrap().sidebar_width,
            SIDEBAR_WIDTH_MAX
        );
        // The settings page and the open state keep it.
        store.set_sidebar_width(260).unwrap();
        let sent: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(store.set(sent).unwrap().sidebar_width, 260);
        assert_eq!(store.set_sidebar_open(false).unwrap().sidebar_width, 260);
        // Stored by hand: out of range, a fraction, no number, or missing; the rest stays.
        for (text, width) in [
            (
                r#"{"version":1,"theme":"dark","sidebarWidth":9999}"#,
                SIDEBAR_WIDTH_MAX,
            ),
            (
                r#"{"version":1,"theme":"dark","sidebarWidth":-3}"#,
                SIDEBAR_WIDTH_MIN,
            ),
            (r#"{"version":1,"theme":"dark","sidebarWidth":250.6}"#, 251),
            (
                r#"{"version":1,"theme":"dark","sidebarWidth":"wide"}"#,
                SIDEBAR_WIDTH_DEFAULT,
            ),
            (
                r#"{"version":1,"theme":"dark","sidebarWidth":null}"#,
                SIDEBAR_WIDTH_DEFAULT,
            ),
            (r#"{"version":1,"theme":"dark"}"#, SIDEBAR_WIDTH_DEFAULT),
        ] {
            fs::write(store.path(), text).unwrap();
            let loaded = load(store.path());
            assert_eq!(loaded.sidebar_width, width, "{text}");
            assert_eq!(loaded.theme, Theme::Dark, "{text}");
        }
    }

    #[test]
    fn the_list_width_is_none_by_default_and_kept_within_its_range() {
        let dir = TempDir::new("settings-list-width");
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.get().list_width, None);
        assert_eq!(
            store.set_list_width(Some(320)).unwrap().list_width,
            Some(320)
        );
        assert_eq!(SettingsStore::open(dir.path()).get().list_width, Some(320));
        assert_eq!(
            store.set_list_width(Some(20)).unwrap().list_width,
            Some(LIST_WIDTH_MIN)
        );
        assert_eq!(
            store.set_list_width(Some(5000)).unwrap().list_width,
            Some(LIST_WIDTH_MAX)
        );
        // The settings page and the sidebar's own settings keep it.
        store.set_list_width(Some(300)).unwrap();
        let sent: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(sent.list_width, None);
        assert_eq!(store.set(sent).unwrap().list_width, Some(300));
        assert_eq!(store.set_sidebar_width(260).unwrap().list_width, Some(300));
        assert_eq!(store.set_sidebar_open(false).unwrap().list_width, Some(300));
        // Reset: the list grows with the window again.
        assert_eq!(store.set_list_width(None).unwrap().list_width, None);
        assert_eq!(SettingsStore::open(dir.path()).get().list_width, None);
        // Stored by hand: out of range, a fraction, no number, or missing; the rest stays.
        for (text, width) in [
            (
                r#"{"version":1,"theme":"dark","listWidth":9999}"#,
                Some(LIST_WIDTH_MAX),
            ),
            (
                r#"{"version":1,"theme":"dark","listWidth":-3}"#,
                Some(LIST_WIDTH_MIN),
            ),
            (
                r#"{"version":1,"theme":"dark","listWidth":300.6}"#,
                Some(301),
            ),
            (r#"{"version":1,"theme":"dark","listWidth":"wide"}"#, None),
            (r#"{"version":1,"theme":"dark","listWidth":null}"#, None),
            (r#"{"version":1,"theme":"dark"}"#, None),
        ] {
            fs::write(store.path(), text).unwrap();
            let loaded = load(store.path());
            assert_eq!(loaded.list_width, width, "{text}");
            assert_eq!(loaded.theme, Theme::Dark, "{text}");
        }
    }

    #[test]
    fn the_last_project_is_kept_and_only_as_a_valid_path() {
        let dir = TempDir::new("settings-project");
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.get().last_project, None);
        let saved = store.set_last_project(Some(project())).unwrap();
        assert_eq!(saved.last_project, Some(project()));
        assert_eq!(
            SettingsStore::open(dir.path()).get().last_project,
            Some(project())
        );
        // The settings page and the other switches keep it.
        let sent: Settings = serde_json::from_str(r#"{"look":"paper"}"#).unwrap();
        assert_eq!(store.set(sent).unwrap().last_project, Some(project()));
        assert_eq!(
            store.set_sidebar_open(false).unwrap().last_project,
            Some(project())
        );
        // A relative path, a control character or an endless path is refused; nothing changes.
        for bad in [
            PathBuf::from("relative"),
            project().join("a\nb"),
            project().join("x".repeat(MAX_PROJECT_PATH_CHARS)),
        ] {
            assert!(matches!(
                store.set_last_project(Some(bad)),
                Err(SettingsError::InvalidProject)
            ));
        }
        assert_eq!(store.get().last_project, Some(project()));
        assert_eq!(store.set_last_project(None).unwrap().last_project, None);
        // A stored value that is no absolute path reads as none; the rest of the file stays.
        fs::write(
            store.path(),
            r#"{"version":1,"theme":"dark","lastProject":"relative"}"#,
        )
        .unwrap();
        let loaded = load(store.path());
        assert_eq!(loaded.last_project, None);
        assert_eq!(loaded.theme, Theme::Dark);
    }

    /// Two processes on the same file, each with its own copy in memory: no change of one writes
    /// back the other's field from its stale copy.
    #[test]
    fn each_change_keeps_what_the_other_app_wrote_meanwhile() {
        let dir = TempDir::new("settings-two-apps");
        let other = SettingsStore::open(dir.path());
        let tauri = SettingsStore::open(dir.path());
        other.set_sidebar_open(false).unwrap();
        let path = other.path().to_path_buf();
        type Change<'a> = &'a dyn Fn() -> Result<Settings, SettingsError>;
        let changes: [(&str, Change); 5] = [
            ("set", &|| {
                tauri.set(serde_json::from_str(r#"{"theme":"dark","look":"paper"}"#).unwrap())
            }),
            ("set_hub_on_top", &|| tauri.set_hub_on_top(true)),
            ("set_sidebar_width", &|| tauri.set_sidebar_width(300)),
            ("set_list_width", &|| tauri.set_list_width(Some(320))),
            ("set_last_project", &|| {
                tauri.set_last_project(Some(project()))
            }),
        ];
        for (name, change) in changes {
            assert!(!change().unwrap().sidebar_open, "{name}");
            assert!(!load(&path).sidebar_open, "{name}");
        }
        // The other way round: the other store's next change keeps all of the app's fields.
        let saved = other.set_sidebar_open(true).unwrap();
        let expected = Settings {
            theme: Theme::Dark,
            look: Look::Paper,
            hub_on_top: true,
            sidebar_width: 300,
            list_width: Some(320),
            last_project: Some(project()),
            ..Settings::default()
        };
        assert_eq!(saved, expected);
        assert_eq!(load(&path), expected);
        assert_eq!(other.get(), expected, "memory holds what was written");
        // The settings page's own fields follow the same rule against the other store's switch.
        other.set_sidebar_open(false).unwrap();
        let sent: Settings = serde_json::from_str(r#"{"language":"fr"}"#).unwrap();
        let saved = tauri.set(sent).unwrap();
        assert!(!saved.sidebar_open && saved.hub_on_top);
        assert_eq!(saved.language.as_deref(), Some("fr"));
        // The lock file beside it is a plain hidden file both stores share.
        assert!(dir.path().join(".settings.json.lock").is_file());
    }

    /// A file another program broke is written over with the copy in memory, as before.
    #[test]
    fn a_broken_file_is_written_over_with_the_copy_in_memory() {
        let dir = TempDir::new("settings-broken-write");
        let store = SettingsStore::open(dir.path());
        store.set_hub_on_top(true).unwrap();
        fs::write(store.path(), "{ broken").unwrap();
        let saved = store.set_sidebar_width(300).unwrap();
        assert!(saved.hub_on_top);
        assert_eq!(load(store.path()), saved);
    }

    /// While the other app holds the lock file, a change waits; it fails with `io` only once
    /// the wait runs out, and then nothing is written.
    #[test]
    fn a_change_waits_for_the_lock_of_the_other_app() {
        let dir = TempDir::new("settings-lock");
        let store = SettingsStore::open(dir.path());
        store.set_hub_on_top(true).unwrap();
        let lock_path = lock_path_beside(store.path());
        let held = take_lock(&lock_path, SETTINGS_LOCK_WAIT, SETTINGS_LOCK_RETRY).unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(held);
        });
        assert!(!store.set_sidebar_open(false).unwrap().sidebar_open);
        release.join().unwrap();
        assert!(!load(store.path()).sidebar_open);
    }

    #[test]
    fn a_corrupt_file_gives_the_defaults() {
        let dir = TempDir::new("settings-corrupt");
        let path = dir.path().join(SETTINGS_FILE);
        for text in ["{", r#"{"version":7}"#, r#"{"version":1,"theme":"neon"}"#] {
            fs::write(&path, text).unwrap();
            assert_eq!(load(&path), Settings::default(), "{text}");
        }
    }
}
