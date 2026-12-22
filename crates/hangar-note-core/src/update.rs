//! Updates of the app itself (ADR 0014): the rules the app's updater glue (`src-tauri/src/
//! updates.rs`) follows, without any network access here. Which version is newer, when the
//! background check is due, whether a build may reach the network at all, and the states the
//! notes area and the tray show, with their fixed codes.
//!
//! The versions are ADR 0003's: `X.Y.Z+B` inside the program and in `latest.json`, `X.Y.Z-B`
//! wherever a person reads it. A newer build of the same `X.Y.Z` counts as newer, so a rebuild is
//! never overlooked; a version with a pre-release part (`X.Y.Z-B` in SemVer terms) is never one
//! this project publishes and is never offered.

use std::ffi::OsStr;
use std::time::Duration;

use serde::Serialize;

/// Debug builds only reach the update server when this variable is `1` (as `HANGAR_NOTE_DATA_DIR`
/// isolates their data), so no test and no development start ever goes to the network by itself.
pub const UPDATES_ENV: &str = "HANGAR_NOTE_UPDATES";
/// The first background check waits this long after the start, so it never slows the start down.
pub const FIRST_CHECK_DELAY: Duration = Duration::from_secs(10);
/// A background check that went through counts for this long.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
/// How often the background looks again whether a check is due: after a failed one (offline), and
/// after the person switched the automatic check on.
pub const RECHECK_TICK: Duration = Duration::from_secs(60 * 60);

/// Whether this build may ask the update server: release builds always, debug builds only with
/// [`UPDATES_ENV`] set to `1`.
pub fn network_allowed(env: Option<&OsStr>, debug: bool) -> bool {
    !debug || env.is_some_and(|value| value == "1")
}

/// A version of this app: `X.Y.Z` (a development build) or `X.Y.Z+B` (ADR 0003).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub build: Option<u64>,
}

impl AppVersion {
    /// `X.Y.Z` or `X.Y.Z+B` with plain decimal parts, an optional leading `v` (as the updater's
    /// own parser allows); anything else, a pre-release part included, is `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let (base, build) = match text.split_once('+') {
            Some((base, build)) => (base, Some(number(build)?)),
            None => (text, None),
        };
        let mut parts = base.split('.');
        let version = Self {
            major: number(parts.next()?)?,
            minor: number(parts.next()?)?,
            patch: number(parts.next()?)?,
            build,
        };
        parts.next().is_none().then_some(version)
    }

    /// How a person reads it: `X.Y.Z-B`, or `X.Y.Z` without a build number.
    pub fn display(&self) -> String {
        match self.build {
            Some(build) => format!("{}.{}.{}-{build}", self.major, self.minor, self.patch),
            None => format!("{}.{}.{}", self.major, self.minor, self.patch),
        }
    }

    /// Compared part by part, the build number last; no build number counts as 0, so a
    /// development build `X.Y.Z` is older than every published `X.Y.Z+B`.
    fn key(&self) -> (u64, u64, u64, u64) {
        (self.major, self.minor, self.patch, self.build.unwrap_or(0))
    }
}

/// Digits only, no sign, no spaces, no leading zero (SemVer's rule for numeric parts).
fn number(text: &str) -> Option<u64> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let leading_zero = text.len() > 1 && text.starts_with('0');
    (digits && !leading_zero)
        .then(|| text.parse().ok())
        .flatten()
}

/// Whether `offered` (the version `latest.json` announces) is newer than `current` (this
/// program's). An unreadable version on either side is never an update.
pub fn is_newer(current: &str, offered: &str) -> bool {
    match (AppVersion::parse(current), AppVersion::parse(offered)) {
        (Some(current), Some(offered)) => offered.key() > current.key(),
        _ => false,
    }
}

/// The displayed form of an internal version; text that is no version stays as it is.
pub fn display_version(internal: &str) -> String {
    AppVersion::parse(internal).map_or_else(|| internal.to_owned(), |version| version.display())
}

/// Whether the background check is due at `now` (seconds since the epoch), after the last one
/// that went through at `last`. A `last` in the future (the clock was set back) counts as due, so
/// a wrong clock never stops the checks for good.
pub fn check_due(last: Option<u64>, now: u64) -> bool {
    match last {
        None => true,
        Some(last) if last > now => true,
        Some(last) => now - last >= CHECK_INTERVAL.as_secs(),
    }
}

/// Whether the installer may be downloaded from `url` (the one `latest.json` names): HTTPS only
/// (ADR 0003, "Updater rules"). The plugin only warns about a plain `http://` download; its
/// signature would still protect the bytes, but nobody else needs to see what is downloaded.
pub fn download_allowed(url: &str) -> bool {
    url.get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
        && url.len() > 8
}

/// Why a check or an installation did not work, as the window gets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum UpdateCode {
    /// The update server could not be reached (no network, a proxy, a timeout).
    #[serde(rename = "update-offline")]
    Offline,
    /// The server answered, but not with a usable update (no `latest.json`, a broken one, a
    /// failed download).
    #[serde(rename = "update-failed")]
    Failed,
    /// The download does not carry this app's signature for the announced version: never
    /// installed.
    #[serde(rename = "update-signature")]
    Signature,
    /// There is no update to install (nothing found, or it was installed meanwhile).
    #[serde(rename = "update-none")]
    NoUpdate,
    /// This build does not update itself: a debug build without [`UPDATES_ENV`], or a platform
    /// without published updates.
    #[serde(rename = "update-off")]
    Off,
    /// An open note could not save; nothing was installed, the note came to the front.
    #[serde(rename = "not-saved")]
    NotSaved,
}

impl UpdateCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Offline => "update-offline",
            Self::Failed => "update-failed",
            Self::Signature => "update-signature",
            Self::NoUpdate => "update-none",
            Self::Off => "update-off",
            Self::NotSaved => "not-saved",
        }
    }
}

/// What the notes area and the tray show. `version` is always the displayed form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum UpdatePhase {
    /// Nothing known yet in this run.
    Idle,
    Checking,
    UpToDate,
    Available {
        version: String,
    },
    /// Downloading and starting the installer; on Windows the app ends at its end.
    Installing {
        version: String,
    },
    /// The last check the person asked for, or the last installation, failed (`step`). `version`
    /// is the update still on offer, if any, so "Install" stays possible.
    Failed {
        code: UpdateCode,
        step: UpdateStep,
        version: Option<String>,
    },
}

/// Which step of the person's failed: looking for an update, or installing it. The notes area
/// tells a failed installation in its notice place; a failed check only where it was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateStep {
    Check,
    Install,
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutcome {
    UpToDate,
    /// An update, its version in the displayed form.
    Available(String),
    Failed(UpdateCode),
}

/// Who asked for a check: the person (settings) or the background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckOrigin {
    Person,
    Background,
}

/// What a request to install gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallStart {
    /// Go ahead with this version.
    Go(String),
    /// A check or an installation is under way; the request is a quiet no-op (a double click).
    Busy,
    /// No update is on offer.
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Activity {
    Resting,
    Checking(CheckOrigin),
    Installing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Unknown,
    UpToDate,
    Failed(UpdateCode, UpdateStep),
}

/// The update state of one run, changed only through its transitions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateMachine {
    activity: Activity,
    /// The update on offer, displayed form.
    offered: Option<String>,
    outcome: Outcome,
}

impl Default for UpdateMachine {
    fn default() -> Self {
        Self {
            activity: Activity::Resting,
            offered: None,
            outcome: Outcome::Unknown,
        }
    }
}

impl UpdateMachine {
    pub fn phase(&self) -> UpdatePhase {
        match self.activity {
            Activity::Checking(_) => UpdatePhase::Checking,
            Activity::Installing => UpdatePhase::Installing {
                version: self.offered.clone().unwrap_or_default(),
            },
            Activity::Resting => match (&self.offered, self.outcome) {
                (version, Outcome::Failed(code, step)) => UpdatePhase::Failed {
                    code,
                    step,
                    version: version.clone(),
                },
                (Some(version), _) => UpdatePhase::Available {
                    version: version.clone(),
                },
                (None, Outcome::UpToDate) => UpdatePhase::UpToDate,
                (None, Outcome::Unknown) => UpdatePhase::Idle,
            },
        }
    }

    /// The update the tray offers to install: one is on offer and nothing is under way.
    pub fn offered(&self) -> Option<&str> {
        match self.activity {
            Activity::Resting => self.offered.as_deref(),
            Activity::Checking(_) | Activity::Installing => None,
        }
    }

    /// Starts a check; `false` while one or an installation is under way. The person's check
    /// forgets the last failure, so its own answer is what shows.
    pub fn begin_check(&mut self, origin: CheckOrigin) -> bool {
        if self.activity != Activity::Resting {
            return false;
        }
        if origin == CheckOrigin::Person {
            self.outcome = Outcome::Unknown;
        }
        self.activity = Activity::Checking(origin);
        true
    }

    /// The answer of the check under way. A failed background check changes nothing that shows:
    /// it is tried again later, and the person never sees a failure they did not ask for.
    pub fn finish_check(&mut self, outcome: CheckOutcome) {
        let Activity::Checking(origin) = self.activity else {
            return;
        };
        self.activity = Activity::Resting;
        match outcome {
            CheckOutcome::UpToDate => {
                self.offered = None;
                self.outcome = Outcome::UpToDate;
            }
            CheckOutcome::Available(version) => {
                self.offered = Some(version);
                self.outcome = Outcome::Unknown;
            }
            CheckOutcome::Failed(code) if origin == CheckOrigin::Person => {
                self.outcome = Outcome::Failed(code, UpdateStep::Check);
            }
            CheckOutcome::Failed(_) => {}
        }
    }

    /// Starts the installation of the update on offer.
    pub fn begin_install(&mut self) -> InstallStart {
        if self.activity != Activity::Resting {
            return InstallStart::Busy;
        }
        let Some(version) = self.offered.clone() else {
            return InstallStart::Nothing;
        };
        self.activity = Activity::Installing;
        self.outcome = Outcome::Unknown;
        InstallStart::Go(version)
    }

    /// The installation did not happen; the update stays on offer.
    pub fn install_failed(&mut self, code: UpdateCode) {
        if self.activity != Activity::Installing {
            return;
        }
        self.activity = Activity::Resting;
        self.outcome = Outcome::Failed(code, UpdateStep::Install);
    }
}

/// What the windows get: whether this build updates itself at all, its own version (displayed
/// form) and the state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    pub enabled: bool,
    /// This installation is updated by hand (a Linux package: the downloads page brings the new
    /// one, ADR 0035). The settings say so; no check, no install. Left out while false.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub manual: bool,
    pub current: String,
    /// When the last check went through (ms since the epoch), `None` before the first one.
    pub last_check_ms: Option<u64>,
    #[serde(flatten)]
    pub phase: UpdatePhase,
}

/// The milliseconds the window gets for a check stored in whole seconds.
pub fn last_check_ms(seconds: Option<u64>) -> Option<u64> {
    seconds.and_then(|seconds| seconds.checked_mul(1000))
}

/// The leftovers of earlier updates in the temp folder (`std::env::temp_dir()`): the plugin
/// writes the installer to `<temp>/<product>-<version>-updater-<random>/` and never removes the
/// folder, since the app ends while the installer runs from it.
pub mod leftovers {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    use crate::fsio::{is_regular_dir, is_regular_file};

    /// A folder younger than this may belong to an installer that is still running.
    pub const MIN_AGE: Duration = Duration::from_secs(15 * 60);
    /// What the plugin's folder name carries after `<product>-<version>`.
    pub const MARKER: &str = "-updater-";

    /// Whether `name` is one of the plugin's update folders of `product`.
    pub fn is_update_folder_name(name: &str, product: &str) -> bool {
        name.strip_prefix(product)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|rest| {
                rest.find(MARKER)
                    .is_some_and(|at| at > 0 && at + MARKER.len() < rest.len())
            })
    }

    /// The update folders of `product` in `temp` that can go: plain folders (no link, no
    /// junction) named as [`is_update_folder_name`] says, last changed at least [`MIN_AGE`]
    /// before `now`, holding only plain files. Anything else is left alone.
    pub fn stale(temp: &Path, product: &str, now: SystemTime) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(temp) else {
            return Vec::new();
        };
        let mut found: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| is_update_folder_name(name, product))
            })
            .map(|entry| entry.path())
            .filter(|path| is_regular_dir(path) && old_enough(path, now) && only_files(path))
            .collect();
        found.sort();
        found
    }

    fn old_enough(path: &Path, now: SystemTime) -> bool {
        fs::symlink_metadata(path)
            .and_then(|meta| meta.modified())
            .is_ok_and(|changed| now.duration_since(changed).is_ok_and(|age| age >= MIN_AGE))
    }

    fn only_files(folder: &Path) -> bool {
        let Ok(entries) = fs::read_dir(folder) else {
            return false;
        };
        // `is_regular_file` looks without following a link and refuses any reparse point.
        entries
            .into_iter()
            .all(|entry| entry.is_ok_and(|entry| is_regular_file(&entry.path())))
    }

    /// Removes what [`stale`] finds; answers how many folders went. A file in use (an installer
    /// that still runs) keeps its folder for the next start.
    pub fn remove_stale(temp: &Path, product: &str, now: SystemTime) -> usize {
        stale(temp, product, now)
            .into_iter()
            .filter(|folder| {
                let files_gone = fs::read_dir(folder).is_ok_and(|entries| {
                    entries.filter_map(Result::ok).all(|entry| {
                        is_regular_file(&entry.path()) && fs::remove_file(entry.path()).is_ok()
                    })
                });
                files_gone && fs::remove_dir(folder).is_ok()
            })
            .count()
    }
}

/// The process that starts this program again after an update that could not start its
/// installer: `exe` alone, without the arguments of this run (a `capture` or `new` would run
/// twice), without a shell, its streams closed, in the program's folder, detached (Windows: no
/// console, its own process group; Unix: its own process group). The environment stays this
/// run's, so an isolated debug start stays isolated.
pub fn plain_start_command(exe: &std::path::Path) -> std::process::Command {
    use std::process::Stdio;
    let mut command = std::process::Command::new(exe);
    if let Some(folder) = exe.parent() {
        command.current_dir(folder);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    command
}

/// The variables an AppImage's runtime sets for its own run; a program started from it that is
/// meant to stand alone must not inherit them.
#[cfg(unix)]
pub const APPIMAGE_VARIABLES: [&str; 4] = ["APPIMAGE", "APPDIR", "ARGV0", "OWD"];

/// `value`, a list of paths separated by `:`, without the entries below `appdir` (the mount point
/// of the AppImage that is about to end); `None` when nothing is left. Works on the raw bytes, as
/// the environment of a process is not always UTF-8.
#[cfg(unix)]
pub fn without_appdir_entries(value: &OsStr, appdir: &OsStr) -> Option<std::ffi::OsString> {
    use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
    let appdir = without_trailing_slashes(appdir.as_bytes());
    let kept: Vec<&[u8]> = value
        .as_bytes()
        .split(|byte| *byte == b':')
        .filter(|entry| {
            !(*entry == appdir
                || entry
                    .strip_prefix(appdir)
                    .is_some_and(|rest| rest.first() == Some(&b'/')))
        })
        .collect();
    let joined = kept.join(&b':');
    (!joined.is_empty()).then(|| std::ffi::OsString::from_vec(joined))
}

/// What a path list `value` becomes once the entries below each of `mounts` (one or two forms of
/// an AppImage's mount point) are taken out: `None` when no mount occurs in it (the value stays
/// exactly as it is, an empty entry included), `Some(None)` when nothing is left, `Some(Some(..))`
/// the shortened list.
#[cfg(unix)]
pub fn value_without_mounts(
    value: &OsStr,
    mounts: &[&OsStr],
) -> Option<Option<std::ffi::OsString>> {
    use std::os::unix::ffi::OsStrExt as _;
    let occurs = |mount: &&OsStr| {
        let trimmed = without_trailing_slashes(mount.as_bytes());
        !trimmed.is_empty()
            && value
                .as_bytes()
                .windows(trimmed.len())
                .any(|window| window == trimmed)
    };
    if !mounts.iter().any(occurs) {
        return None;
    }
    let mut fixed = Some(value.to_owned());
    for mount in mounts {
        fixed = fixed.and_then(|text| without_appdir_entries(&text, mount));
    }
    Some(fixed)
}

/// `path` without trailing slashes (the root alone stays).
#[cfg(unix)]
fn without_trailing_slashes(path: &[u8]) -> &[u8] {
    let mut end = path.len();
    while end > 1 && path[end - 1] == b'/' {
        end -= 1;
    }
    &path[..end]
}

/// The process that starts the updated AppImage at `appimage` after this one ended: a shell that
/// waits a second, so the single-instance lock of the old process is gone, then `exec`s the
/// AppImage, which is passed as an argument (`$0`), never put into the shell's text. The old
/// run's AppImage variables and every path below its mount point (`appdir`, set by the AppImage's
/// runtime) are taken out of the environment, since that mount ends with the old process. Detached
/// as [`plain_start_command`] is, without arguments of this run.
///
/// `environment` is this run's environment as `std::env::vars_os` gives it: names and values of
/// any bytes, as `std::env::vars` would panic on one that is not UTF-8. `real_appdir` is `appdir`
/// with its links resolved: entries below either form go. A `GDK_BACKEND=x11` that
/// this run's `main` set itself (`x11_set_by_app`) is not passed on: the new run sets what it
/// needs, and a backend the person chose stays.
#[cfg(unix)]
pub fn appimage_restart_command(
    appimage: &std::path::Path,
    appdir: Option<&OsStr>,
    real_appdir: Option<&OsStr>,
    x11_set_by_app: bool,
    environment: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
) -> std::process::Command {
    use std::os::unix::ffi::OsStrExt as _;
    use std::process::Stdio;
    let mut command = std::process::Command::new("/bin/sh");
    command
        .arg("-c")
        .arg("sleep 1; exec \"$0\"")
        .arg(appimage)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut mounts: Vec<&OsStr> = appdir
        .filter(|appdir| !appdir.is_empty())
        .into_iter()
        .collect();
    if let Some(real) = real_appdir.filter(|real| !real.is_empty() && Some(*real) != appdir) {
        mounts.push(real);
    }
    for (name, value) in environment {
        if APPIMAGE_VARIABLES
            .iter()
            .any(|own| name.as_bytes() == own.as_bytes())
            || (x11_set_by_app
                && name == "GDK_BACKEND"
                && value == crate::linux_session::X11_BACKEND)
        {
            command.env_remove(&name);
        } else if let Some(fixed) = value_without_mounts(&value, &mounts) {
            match fixed {
                Some(rest) => command.env(&name, rest),
                None => command.env_remove(&name),
            };
        }
    }
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    command
}

/// The text of a `/proc/self/mountinfo` field with its escapes undone (`\040` for a space, `\011`,
/// `\012`, `\134`: a backslash and three octal digits).
#[cfg(unix)]
fn mountinfo_unescape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let octal = bytes
            .get(at + 1..at + 4)
            .filter(|_| bytes[at] == b'\\')
            .filter(|digits| digits.iter().all(|digit| (b'0'..=b'7').contains(digit)))
            .map(|digits| {
                digits
                    .iter()
                    .fold(0u32, |sum, digit| sum * 8 + u32::from(digit - b'0'))
            });
        match octal.and_then(|value| u8::try_from(value).ok()) {
            Some(byte) => {
                out.push(byte);
                at += 4;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether `mountinfo` (the text of `/proc/self/mountinfo`) lists `appdir` as the mount point of
/// the AppImage runtime: a FUSE or squashfs mount. The runtime names its own program
/// (`squashfuse`) as the source, so a source that is not a path says nothing; one that is a path
/// must be `appimage` (another file's mount is not this one). A folder that is merely named like a mount, or an `APPDIR` somebody exported
/// into the environment, is not one.
#[cfg(unix)]
pub fn is_appimage_mount(
    mountinfo: &str,
    appdir: &std::path::Path,
    appimage: &std::path::Path,
) -> bool {
    mountinfo.lines().any(|line| {
        let Some((before, after)) = line.split_once(" - ") else {
            return false;
        };
        let Some(mount_point) = before.split_whitespace().nth(4) else {
            return false;
        };
        let mut rest = after.split_whitespace();
        let (Some(kind), source) = (rest.next(), rest.next()) else {
            return false;
        };
        std::path::Path::new(&mountinfo_unescape(mount_point)) == appdir
            && (kind.starts_with("fuse") || kind == "squashfs")
            && source.is_none_or(|source| {
                let source = mountinfo_unescape(source);
                !source.starts_with('/') || std::path::Path::new(&source) == appimage
            })
    })
}

/// Whether the updater may replace the file `appimage` (the plugin writes over the path of
/// `APPIMAGE`, whatever it names): the value must be an absolute path to a regular file (`is_file`,
/// no link), this run must come from `exe` below an `appdir` that is a mount of the AppImage
/// runtime (see [`is_appimage_mount`]; the runtime does not name the file as the mount's source,
/// so the mount is not tied to that exact file). An inherited `APPIMAGE` in a program started from a shell that ran an
/// AppImage would otherwise point the updater at a file that is not this program.
#[cfg(unix)]
pub fn appimage_may_update(
    appimage: Option<&std::path::Path>,
    is_file: bool,
    appdir: Option<&std::path::Path>,
    exe: Option<&std::path::Path>,
    mountinfo: &str,
) -> bool {
    let (Some(appimage), Some(appdir), Some(exe)) = (appimage, appdir, exe) else {
        return false;
    };
    is_file
        && appimage.is_absolute()
        && appdir.is_absolute()
        && exe.starts_with(appdir)
        && exe != appdir
        && is_appimage_mount(mountinfo, appdir, appimage)
}

/// The largest installer the app downloads. The real one is a few MiB; a server that sends more
/// (or announces more) is cut off before the memory fills.
pub const MAX_DOWNLOAD_BYTES: u64 = 200 * 1024 * 1024;

/// Whether a download that has `received` bytes so far, of `announced` (Content-Length) if the
/// server said, is too large to go on.
pub fn too_large(received: u64, announced: Option<u64>) -> bool {
    received > MAX_DOWNLOAD_BYTES || announced.is_some_and(|total| total > MAX_DOWNLOAD_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_release_builds_or_an_explicit_opt_in_reach_the_network() {
        assert!(network_allowed(None, false));
        assert!(network_allowed(Some(OsStr::new("0")), false));
        assert!(!network_allowed(None, true));
        for refused in ["", "0", "true", "yes", " 1", "1 ", "01"] {
            assert!(
                !network_allowed(Some(OsStr::new(refused)), true),
                "{refused:?}"
            );
        }
        assert!(network_allowed(Some(OsStr::new("1")), true));
    }

    #[test]
    fn versions_follow_adr_0003() {
        let version = AppVersion::parse("0.4.0+60").unwrap();
        assert_eq!(
            version,
            AppVersion {
                major: 0,
                minor: 4,
                patch: 0,
                build: Some(60)
            }
        );
        assert_eq!(version.display(), "0.4.0-60");
        assert_eq!(AppVersion::parse("v1.2.3").unwrap().display(), "1.2.3");
        for bad in [
            "",
            "0.4",
            "0.4.0.1",
            "0.4.0-60",
            "0.4.0+",
            "0.4.0+b60",
            "0.4.0+60.1",
            "00.4.0",
            "0.4.0+060",
            "0.4.x",
            " 0.4.0",
            "0.4.0 ",
            "-1.0.0",
            "+1.0.0",
            "0.4.0+18446744073709551616",
        ] {
            assert_eq!(AppVersion::parse(bad), None, "{bad:?}");
        }
        assert_eq!(display_version("0.4.0+60"), "0.4.0-60");
        assert_eq!(display_version("0.4.0"), "0.4.0");
        assert_eq!(display_version("weird"), "weird");
    }

    #[test]
    fn a_newer_build_of_the_same_version_is_an_update() {
        // The rebuild of a release: same X.Y.Z, higher B (ADR 0003, ADR 0014).
        assert!(is_newer("0.4.0+60", "0.4.0+61"));
        assert!(is_newer("0.4.0+60", "0.5.0+70"));
        assert!(is_newer("0.4.0+99", "0.5.0+70"));
        assert!(is_newer("0.4.9+99", "1.0.0+100"));
        // Numbers, not text: 10 after 9.
        assert!(is_newer("0.9.0+9", "0.10.0+10"));
        assert!(is_newer("0.4.0+9", "0.4.0+10"));
        // A development build is older than every published build of its version.
        assert!(is_newer("0.4.0", "0.4.0+60"));
        assert!(!is_newer("0.4.0+60", "0.4.0"));
        // Never the same one again, never older.
        assert!(!is_newer("0.4.0+60", "0.4.0+60"));
        assert!(!is_newer("0.5.0+70", "0.4.0+99"));
        assert!(!is_newer("0.4.0+61", "0.4.0+60"));
        // A pre-release or anything unreadable is never offered.
        assert!(!is_newer("0.4.0+60", "0.5.0-70"));
        assert!(!is_newer("0.4.0+60", "0.5.0-rc.1+70"));
        assert!(!is_newer("0.4.0+60", ""));
        assert!(!is_newer("garbage", "0.5.0+70"));
    }

    #[test]
    fn the_background_check_runs_once_a_day() {
        let day = CHECK_INTERVAL.as_secs();
        let now = 1_800_000_000;
        assert!(check_due(None, now));
        assert!(!check_due(Some(now), now));
        assert!(!check_due(Some(now - day + 1), now));
        assert!(check_due(Some(now - day), now));
        assert!(check_due(Some(now - 10 * day), now));
        // The clock went back: due rather than never again.
        assert!(check_due(Some(now + 60), now));
        assert!(FIRST_CHECK_DELAY >= Duration::from_secs(5));
        assert!(RECHECK_TICK < CHECK_INTERVAL);
    }

    #[test]
    fn the_installer_comes_over_https_only() {
        assert!(download_allowed(
            "https://github.com/o/r/releases/download/v0.5.0/Hangar-Note_0.5.0-70_x64-setup.exe"
        ));
        assert!(download_allowed("HTTPS://example.org/x"));
        for refused in [
            "http://github.com/o/r/x.exe",
            "https://",
            "file:///C:/x.exe",
            "ftp://example.org/x",
            "",
            "httpsx://example.org",
        ] {
            assert!(!download_allowed(refused), "{refused}");
        }
    }

    fn checked(machine: &mut UpdateMachine, origin: CheckOrigin, outcome: CheckOutcome) {
        assert!(machine.begin_check(origin));
        assert_eq!(machine.phase(), UpdatePhase::Checking);
        machine.finish_check(outcome);
    }

    #[test]
    fn a_check_finds_an_update_and_the_tray_offers_it() {
        let mut machine = UpdateMachine::default();
        assert_eq!(machine.phase(), UpdatePhase::Idle);
        assert_eq!(machine.offered(), None);
        checked(
            &mut machine,
            CheckOrigin::Background,
            CheckOutcome::Available("0.5.0-70".into()),
        );
        assert_eq!(
            machine.phase(),
            UpdatePhase::Available {
                version: "0.5.0-70".into()
            }
        );
        assert_eq!(machine.offered(), Some("0.5.0-70"));
        // While a check runs, nothing is offered and no second check starts.
        assert!(machine.begin_check(CheckOrigin::Person));
        assert_eq!(machine.offered(), None);
        assert!(!machine.begin_check(CheckOrigin::Background));
        assert!(!machine.begin_check(CheckOrigin::Person));
        assert_eq!(machine.begin_install(), InstallStart::Busy);
        machine.finish_check(CheckOutcome::UpToDate);
        assert_eq!(machine.phase(), UpdatePhase::UpToDate);
        assert_eq!(machine.offered(), None);
    }

    #[test]
    fn a_failed_background_check_shows_nothing() {
        let mut machine = UpdateMachine::default();
        checked(
            &mut machine,
            CheckOrigin::Background,
            CheckOutcome::Failed(UpdateCode::Offline),
        );
        assert_eq!(machine.phase(), UpdatePhase::Idle);

        checked(
            &mut machine,
            CheckOrigin::Background,
            CheckOutcome::Available("0.5.0-70".into()),
        );
        checked(
            &mut machine,
            CheckOrigin::Background,
            CheckOutcome::Failed(UpdateCode::Offline),
        );
        // The update found before stays on offer.
        assert_eq!(
            machine.phase(),
            UpdatePhase::Available {
                version: "0.5.0-70".into()
            }
        );
    }

    #[test]
    fn the_persons_failed_check_is_told_and_keeps_the_offer() {
        let mut machine = UpdateMachine::default();
        checked(
            &mut machine,
            CheckOrigin::Person,
            CheckOutcome::Failed(UpdateCode::Offline),
        );
        assert_eq!(
            machine.phase(),
            UpdatePhase::Failed {
                code: UpdateCode::Offline,
                step: UpdateStep::Check,
                version: None
            }
        );
        // A later background failure leaves the person's answer as it is.
        checked(
            &mut machine,
            CheckOrigin::Background,
            CheckOutcome::Failed(UpdateCode::Failed),
        );
        assert_eq!(
            machine.phase(),
            UpdatePhase::Failed {
                code: UpdateCode::Offline,
                step: UpdateStep::Check,
                version: None
            }
        );
        checked(
            &mut machine,
            CheckOrigin::Background,
            CheckOutcome::Available("0.5.0-70".into()),
        );
        checked(
            &mut machine,
            CheckOrigin::Person,
            CheckOutcome::Failed(UpdateCode::Offline),
        );
        assert_eq!(
            machine.phase(),
            UpdatePhase::Failed {
                code: UpdateCode::Offline,
                step: UpdateStep::Check,
                version: Some("0.5.0-70".into())
            }
        );
        assert_eq!(machine.offered(), Some("0.5.0-70"));
    }

    #[test]
    fn installing_runs_once_and_a_failure_keeps_the_offer() {
        let mut machine = UpdateMachine::default();
        assert_eq!(machine.begin_install(), InstallStart::Nothing);
        checked(
            &mut machine,
            CheckOrigin::Background,
            CheckOutcome::Available("0.5.0-70".into()),
        );
        assert_eq!(machine.begin_install(), InstallStart::Go("0.5.0-70".into()));
        assert_eq!(
            machine.phase(),
            UpdatePhase::Installing {
                version: "0.5.0-70".into()
            }
        );
        // A second click, a check or the tray meanwhile does nothing.
        assert_eq!(machine.begin_install(), InstallStart::Busy);
        assert!(!machine.begin_check(CheckOrigin::Background));
        assert_eq!(machine.offered(), None);

        machine.install_failed(UpdateCode::NotSaved);
        assert_eq!(
            machine.phase(),
            UpdatePhase::Failed {
                code: UpdateCode::NotSaved,
                step: UpdateStep::Install,
                version: Some("0.5.0-70".into())
            }
        );
        assert_eq!(machine.begin_install(), InstallStart::Go("0.5.0-70".into()));
        machine.install_failed(UpdateCode::Signature);
        // A transition that does not fit the state changes nothing.
        machine.install_failed(UpdateCode::Offline);
        machine.finish_check(CheckOutcome::UpToDate);
        assert_eq!(
            machine.phase(),
            UpdatePhase::Failed {
                code: UpdateCode::Signature,
                step: UpdateStep::Install,
                version: Some("0.5.0-70".into())
            }
        );
    }

    #[test]
    fn the_program_starts_again_without_this_runs_arguments() {
        let exe = if cfg!(windows) {
            std::path::PathBuf::from(r"C:\Program Files\Hangar Note\hangar-note.exe")
        } else {
            std::path::PathBuf::from("/opt/hangar-note/hangar-note")
        };
        let command = plain_start_command(&exe);
        assert_eq!(command.get_program(), exe.as_os_str());
        assert_eq!(command.get_args().count(), 0);
        assert_eq!(command.get_current_dir(), exe.parent());
        // The environment is this run's: nothing set, nothing removed.
        assert_eq!(command.get_envs().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn the_updated_appimage_starts_without_the_old_mount() {
        use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
        let appimage = std::path::Path::new("/home/me/Apps/Hangar Note.AppImage");
        let appdir = "/tmp/.mount_HangarXyz";
        let mut environment: Vec<(std::ffi::OsString, std::ffi::OsString)> = [
            ("APPIMAGE", appimage.to_str().unwrap()),
            ("APPDIR", appdir),
            ("ARGV0", "hangar-note"),
            ("OWD", "/home/me"),
            ("GTK_PATH", "/tmp/.mount_HangarXyz/usr/lib/gtk-3.0"),
            (
                "XDG_DATA_DIRS",
                "/tmp/.mount_HangarXyz/usr/share:/usr/local/share:/usr/share",
            ),
            ("LANG", "de_DE.UTF-8"),
            // A different mount that only starts with the same letters is not this one.
            ("OTHER", "/tmp/.mount_HangarXyzOther/lib"),
        ]
        .map(|(name, value)| (name.into(), value.into()))
        .into();
        // A value that is not UTF-8 (std::env::vars would panic on it) is carried along, also
        // when it holds an entry of the old mount.
        environment.push((
            "ODD".into(),
            std::ffi::OsString::from_vec(b"/x\xff:/tmp/.mount_HangarXyz/lib:/y".to_vec()),
        ));
        environment.push((
            std::ffi::OsString::from_vec(b"BAD\xfeNAME".to_vec()),
            "value".into(),
        ));
        environment.push(("GDK_BACKEND".into(), "x11".into()));
        let command = appimage_restart_command(
            appimage,
            Some(OsStr::new(appdir)),
            None,
            true,
            environment.clone(),
        );
        assert_eq!(command.get_program(), "/bin/sh");
        let args: Vec<_> = command.get_args().collect();
        // The path is the shell's own argument `$0`, never part of its text.
        assert_eq!(args[0], "-c");
        assert_eq!(args[1], "sleep 1; exec \"$0\"");
        assert_eq!(args[2], appimage.as_os_str());
        assert_eq!(args.len(), 3);
        let envs: std::collections::HashMap<_, _> = command
            .get_envs()
            .map(|(name, value)| (name.to_owned(), value.map(OsStr::to_owned)))
            .collect();
        for name in APPIMAGE_VARIABLES {
            assert_eq!(envs[OsStr::new(name)], None, "{name}");
        }
        assert_eq!(envs[OsStr::new("GTK_PATH")], None);
        // The backend this run forced itself is not passed on ...
        assert_eq!(envs[OsStr::new("GDK_BACKEND")], None);
        // ... a person's own choice is, whatever it is.
        for chosen in [("GDK_BACKEND", "wayland"), ("GDK_BACKEND", "x11")] {
            let kept = appimage_restart_command(
                appimage,
                Some(OsStr::new(appdir)),
                None,
                false,
                [(chosen.0.into(), chosen.1.into())],
            );
            assert!(kept.get_envs().next().is_none(), "{chosen:?}");
        }
        assert_eq!(
            envs[OsStr::new("XDG_DATA_DIRS")].as_deref(),
            Some(OsStr::new("/usr/local/share:/usr/share"))
        );
        assert_eq!(
            envs[OsStr::new("ODD")].as_deref(),
            Some(OsStr::from_bytes(b"/x\xff:/y"))
        );
        // Variables that do not touch the mount stay inherited, untouched, a bad name included.
        assert!(!envs.contains_key(OsStr::new("LANG")));
        assert!(!envs.contains_key(OsStr::from_bytes(b"BAD\xfeNAME")));
        assert_eq!(
            envs[OsStr::new("OTHER")].as_deref(),
            Some(OsStr::new("/tmp/.mount_HangarXyzOther/lib"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_restart_takes_out_both_forms_of_the_mount() {
        let appimage = std::path::Path::new("/home/me/Apps/Hangar Note.AppImage");
        let command = appimage_restart_command(
            appimage,
            Some(OsStr::new("/tmp/.mount_HangarXyz")),
            Some(OsStr::new("/private/tmp/.mount_HangarXyz")),
            false,
            [
                (
                    "XDG_DATA_DIRS".into(),
                    "/tmp/.mount_HangarXyz/usr/share:/private/tmp/.mount_HangarXyz/usr/share:/usr/share"
                        .into(),
                ),
                (
                    "ONLY_REAL".into(),
                    "/private/tmp/.mount_HangarXyz/lib".into(),
                ),
                // A list that names no mount stays as it is, an empty entry included.
                ("PATH".into(), "/usr/bin::/bin".into()),
            ],
        );
        let envs: std::collections::HashMap<_, _> = command
            .get_envs()
            .map(|(name, value)| (name.to_owned(), value.map(OsStr::to_owned)))
            .collect();
        assert_eq!(
            envs[OsStr::new("XDG_DATA_DIRS")].as_deref(),
            Some(OsStr::new("/usr/share"))
        );
        assert_eq!(envs[OsStr::new("ONLY_REAL")], None);
        assert!(!envs.contains_key(OsStr::new("PATH")));
    }

    #[cfg(unix)]
    #[test]
    fn entries_below_the_mount_point_are_taken_out() {
        let taken = |value: &str, appdir: &str| {
            without_appdir_entries(OsStr::new(value), OsStr::new(appdir))
                .map(|text| text.to_string_lossy().into_owned())
        };
        assert_eq!(taken("/a/b", "/a/b"), None);
        assert_eq!(taken("/x:/a/b/lib:/y", "/a/b/"), Some("/x:/y".into()));
        assert_eq!(taken("/a/bc/lib", "/a/b"), Some("/a/bc/lib".into()));
    }

    #[cfg(unix)]
    const MOUNTINFO: &str = "\
22 28 0:21 / /sys rw,nosuid,nodev,noexec,relatime shared:7 - sysfs sysfs rw
310 28 0:55 / /tmp/.mount_HangarXyz ro,nosuid,nodev,relatime - fuse.Hangar_Note.AppImage /home/me/Apps/Hangar\\040Note.AppImage ro,user_id=1000,group_id=1000
311 28 0:56 / /tmp/.mount_Other ro,nosuid,nodev,relatime - fuse.Other.AppImage /home/me/Apps/Other.AppImage ro,user_id=1000
312 28 0:57 / /tmp/.mount_Plain rw,relatime - ext4 /dev/sda1 rw
313 28 0:58 / /tmp/.mount_Runtime ro,nosuid,nodev,relatime - fuse.squashfuse squashfuse ro,user_id=1000
";

    #[cfg(unix)]
    #[test]
    fn only_the_runtimes_mount_of_this_appimage_counts() {
        use std::path::Path;
        let appimage = Path::new("/home/me/Apps/Hangar Note.AppImage");
        let appdir = Path::new("/tmp/.mount_HangarXyz");
        let exe = Path::new("/tmp/.mount_HangarXyz/usr/bin/hangar-note");
        assert!(is_appimage_mount(MOUNTINFO, appdir, appimage));
        // The runtime names squashfuse, not a path, as the mount's source.
        assert!(is_appimage_mount(
            MOUNTINFO,
            Path::new("/tmp/.mount_Runtime"),
            appimage
        ));
        assert!(appimage_may_update(
            Some(appimage),
            true,
            Some(appdir),
            Some(exe),
            MOUNTINFO
        ));
        // Not a mount at all, a mount of something else, or of another AppImage.
        for other in ["/tmp/.mount_Plain", "/tmp/.mount_Nothing", "/tmp"] {
            assert!(!is_appimage_mount(MOUNTINFO, Path::new(other), appimage));
        }
        assert!(!is_appimage_mount(
            MOUNTINFO,
            Path::new("/tmp/.mount_Other"),
            appimage
        ));
        assert!(!is_appimage_mount(
            "garbage\nno separator here",
            appdir,
            appimage
        ));
    }

    #[cfg(unix)]
    #[test]
    fn an_inherited_appimage_variable_does_not_make_the_updater_write_a_foreign_file() {
        use std::path::Path;
        let appimage = Path::new("/home/me/Apps/Hangar Note.AppImage");
        let appdir = Path::new("/tmp/.mount_HangarXyz");
        let exe = Path::new("/tmp/.mount_HangarXyz/usr/bin/hangar-note");
        let may = |appimage, is_file, appdir, exe| {
            appimage_may_update(appimage, is_file, appdir, exe, MOUNTINFO)
        };
        assert!(may(Some(appimage), true, Some(appdir), Some(exe)));
        // APPIMAGE names no regular file (a folder, a link, nothing), or is relative.
        assert!(!may(Some(appimage), false, Some(appdir), Some(exe)));
        assert!(!may(
            Some(Path::new("Hangar Note.AppImage")),
            true,
            Some(appdir),
            Some(exe)
        ));
        assert!(!may(None, true, Some(appdir), Some(exe)));
        // This program does not run from that mount: an installed copy, a development build, or a
        // program started by an AppImage's shell with its variables inherited.
        assert!(!may(
            Some(appimage),
            true,
            Some(appdir),
            Some(Path::new("/usr/bin/hangar-note"))
        ));
        assert!(!may(
            Some(appimage),
            true,
            Some(Path::new("/tmp")),
            Some(Path::new("/tmp/hangar-note"))
        ));
        assert!(!may(Some(appimage), true, None, Some(exe)));
        assert!(!may(Some(appimage), true, Some(appdir), None));
        // A folder that only starts like the mount point.
        assert!(!may(
            Some(appimage),
            true,
            Some(appdir),
            Some(Path::new("/tmp/.mount_HangarXyzOther/usr/bin/hangar-note"))
        ));
        // The mount belongs to another AppImage than the one APPIMAGE names.
        assert!(!may(
            Some(Path::new("/home/me/Apps/Other.AppImage")),
            true,
            Some(appdir),
            Some(exe)
        ));
    }

    #[test]
    fn a_download_beyond_the_limit_is_cut_off() {
        assert!(!too_large(0, None));
        assert!(!too_large(MAX_DOWNLOAD_BYTES, None));
        assert!(!too_large(5 << 20, Some(6 << 20)));
        assert!(!too_large(0, Some(MAX_DOWNLOAD_BYTES)));
        assert!(too_large(MAX_DOWNLOAD_BYTES + 1, None));
        // A server that announces too much is refused before it sends it.
        assert!(too_large(0, Some(MAX_DOWNLOAD_BYTES + 1)));
        const { assert!(MAX_DOWNLOAD_BYTES >= 100 << 20) };
    }

    #[test]
    fn only_the_plugins_own_update_folders_are_named() {
        let product = "Hangar Note";
        for name in [
            "Hangar Note-0.5.0+70-updater-a1B2c3",
            "Hangar Note-0.5.0-updater-x",
        ] {
            assert!(leftovers::is_update_folder_name(name, product), "{name}");
        }
        for name in [
            "Hangar Note-0.5.0+70-updater-",
            "Hangar Note--updater-x",
            "Hangar Note-updater-x",
            "Hangar Note 0.5.0-updater-x",
            "Hangar-0.5.0-updater-x",
            "hangar note-0.5.0-updater-x",
            "Hangar Note-0.5.0-update-x",
            "Hangar Note-notes",
        ] {
            assert!(!leftovers::is_update_folder_name(name, product), "{name}");
        }
    }

    #[test]
    fn old_update_folders_with_plain_files_go_and_nothing_else() {
        use crate::test_support::TempDir;
        use std::fs;
        use std::time::SystemTime;

        let temp = TempDir::new("update-leftovers");
        let product = "Hangar Note";
        let old = temp.path().join("Hangar Note-0.5.0+70-updater-abc");
        fs::create_dir(&old).unwrap();
        fs::write(
            old.join("Hangar Note-0.5.0+70-installer.exe"),
            b"marker-setup-1",
        )
        .unwrap();
        let empty = temp.path().join("Hangar Note-0.4.1+65-updater-def");
        fs::create_dir(&empty).unwrap();
        // A folder with a subfolder is not the plugin's: left alone.
        let nested = temp.path().join("Hangar Note-0.5.0+70-updater-ghi");
        fs::create_dir_all(nested.join("inner")).unwrap();
        // Another app's update folder and a file of the right name stay.
        let other = temp.path().join("Hangar-0.18.0+900-updater-jkl");
        fs::create_dir(&other).unwrap();
        let file = temp.path().join("Hangar Note-0.5.0+70-updater-file");
        fs::write(&file, b"marker-file").unwrap();

        // Just written: too young, an installer may still run from there.
        let now = SystemTime::now();
        assert!(leftovers::stale(temp.path(), product, now).is_empty());

        let later = now + leftovers::MIN_AGE + Duration::from_secs(60);
        assert_eq!(
            leftovers::stale(temp.path(), product, later),
            vec![empty.clone(), old.clone()]
        );
        assert_eq!(leftovers::remove_stale(temp.path(), product, later), 2);
        assert!(!old.exists() && !empty.exists());
        assert!(nested.join("inner").is_dir() && other.is_dir() && file.is_file());
        assert!(leftovers::stale(&temp.path().join("missing"), product, later).is_empty());
    }

    #[test]
    fn the_window_gets_fixed_words() {
        let view = UpdateView {
            enabled: true,
            manual: false,
            current: "0.4.0-60".into(),
            last_check_ms: last_check_ms(Some(1_800_000_000)),
            phase: UpdatePhase::Available {
                version: "0.5.0-70".into(),
            },
        };
        assert_eq!(
            serde_json::to_value(&view).unwrap(),
            serde_json::json!({
                "enabled": true, "current": "0.4.0-60", "lastCheckMs": 1_800_000_000_000_u64,
                "phase": "available", "version": "0.5.0-70"
            })
        );
        assert_eq!(last_check_ms(None), None);
        assert_eq!(last_check_ms(Some(u64::MAX)), None);
        let failed = UpdateView {
            enabled: true,
            manual: false,
            current: "0.4.0-60".into(),
            last_check_ms: None,
            phase: UpdatePhase::Failed {
                code: UpdateCode::Offline,
                step: UpdateStep::Check,
                version: None,
            },
        };
        assert_eq!(
            serde_json::to_value(&failed).unwrap(),
            serde_json::json!({
                "enabled": true, "current": "0.4.0-60", "lastCheckMs": null, "phase": "failed",
                "code": "update-offline", "step": "check", "version": null
            })
        );
        for (phase, word) in [
            (UpdatePhase::Idle, "idle"),
            (UpdatePhase::Checking, "checking"),
            (UpdatePhase::UpToDate, "upToDate"),
        ] {
            assert_eq!(serde_json::to_value(phase).unwrap()["phase"], word);
        }
        for code in [
            UpdateCode::Offline,
            UpdateCode::Failed,
            UpdateCode::Signature,
            UpdateCode::NoUpdate,
            UpdateCode::Off,
            UpdateCode::NotSaved,
        ] {
            assert_eq!(serde_json::to_value(code).unwrap(), code.as_str());
        }
    }
}
