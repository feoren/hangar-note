//! The Hangar family (ADR 0013): whether Hangar and Hangar Drive are installed for this user,
//! starting one of them, and opening the product page of any sister app.
//!
//! - Each sister app writes `install.json` into `dirs::data_local_dir()/<identifier>/`. An app
//!   counts as installed only when that file is a regular file of at most [`MAX_INSTALL_BYTES`],
//!   parses, says `"version": 1` and names in `exe` an absolute path to a regular file (looked at
//!   without following a link) called `hangar.exe` or `hangar-drive.exe` (on Windows in any case).
//!   On Linux either sister's program may also be its AppImage, an executable regular file whose
//!   name ends in `.AppImage` (both write `$APPIMAGE` there); their `.deb` and `.rpm` installs
//!   keep the plain names `hangar` and `hangar-drive`. Unknown fields are ignored, so a newer
//!   sister may add some. Anything else means "not installed": no registry, no search in the
//!   program folders, no guessing.
//! - `install.json` is information, never a permission: any program of the same user can write
//!   it. So only the program it names is started, without arguments, without a shell, and only
//!   when its name is the app's own.
//! - Hangar Backup is managed in its server's web interface; on the computer there is only a
//!   background agent and an icon beside the clock with a small status window. It has no release
//!   and writes no `install.json`, so nothing tells whether it is installed: nothing is looked up
//!   for it, it never counts as installed and never starts. Its row only offers the product page.
//! - The product pages are a fixed list ([`PRODUCT_PAGES`]); the window only ever names an app.
//!
//! Hangar Drive's folder is the one `drive::discovery` reads for the sync (one identifier, one
//! file name, one size limit); this module only asks whether the program is there, the sync asks
//! which contracts it serves.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::access::{on_local_disk, on_network_drive, HANGAR_IDENTIFIER};
use crate::drive::discovery::{drive_dir, INSTALL_FILE, MAX_INSTALL_BYTES};
use crate::fsio::{is_regular_file, read_capped};
use crate::sync_root::in_sync_root;

/// The only version of `install.json` this build understands.
pub const INSTALL_VERSION: u64 = 1;

/// Hangar's product page.
pub const HANGAR_PAGE: &str = "https://hangar.feoren.com/";
/// Hangar Drive's product page.
pub const HANGAR_DRIVE_PAGE: &str = "https://hangar.feoren.com/products/drive";
/// Hangar Backup's product page.
pub const HANGAR_BACKUP_PAGE: &str = "https://hangar.feoren.com/products/backup";
/// Every address "Learn more" may open, and nothing else.
pub const PRODUCT_PAGES: [&str; 3] = [HANGAR_PAGE, HANGAR_DRIVE_PAGE, HANGAR_BACKUP_PAGE];

pub const NOT_INSTALLED_CODE: &str = "not-installed";
pub const START_FAILED_CODE: &str = "start-failed";
pub const PAGE_FAILED_CODE: &str = "page-failed";

/// A sister app, as the window names it: `"hangar"`, `"hangar-drive"` or `"hangar-backup"`,
/// nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FamilyApp {
    Hangar,
    HangarDrive,
    HangarBackup,
}

impl FamilyApp {
    /// In the order the settings list them.
    pub const ALL: [FamilyApp; 3] = [
        FamilyApp::Hangar,
        FamilyApp::HangarDrive,
        FamilyApp::HangarBackup,
    ];

    /// Its local data folder below `data_local` (`dirs::data_local_dir()`); `None` also for an
    /// app that keeps no `install.json`.
    pub fn data_dir(self, data_local: Option<PathBuf>) -> Option<PathBuf> {
        match self {
            Self::Hangar => data_local.map(|base| base.join(HANGAR_IDENTIFIER)),
            Self::HangarDrive => drive_dir(data_local),
            Self::HangarBackup => None,
        }
    }

    /// The file name its program must have: `hangar.exe` on Windows, `hangar` elsewhere. `None`
    /// for an app that Hangar Note does not start.
    pub fn program_name(self, windows: bool) -> Option<&'static str> {
        match (self, windows) {
            (Self::Hangar, true) => Some("hangar.exe"),
            (Self::Hangar, false) => Some("hangar"),
            (Self::HangarDrive, true) => Some("hangar-drive.exe"),
            (Self::HangarDrive, false) => Some("hangar-drive"),
            (Self::HangarBackup, _) => None,
        }
    }

    pub fn product_page(self) -> &'static str {
        match self {
            Self::Hangar => HANGAR_PAGE,
            Self::HangarDrive => HANGAR_DRIVE_PAGE,
            Self::HangarBackup => HANGAR_BACKUP_PAGE,
        }
    }
}

/// What the window learns about a sister app: whether it is installed, never where.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyAppView {
    pub app: FamilyApp,
    pub installed: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum FamilyError {
    #[error("the app is not installed")]
    NotInstalled,
    #[error("the app did not start: {0}")]
    Start(io::Error),
    #[error("the product page did not open: {0}")]
    Page(io::Error),
}

impl FamilyError {
    /// The fixed code the window gets.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotInstalled => NOT_INSTALLED_CODE,
            Self::Start(_) => START_FAILED_CODE,
            Self::Page(_) => PAGE_FAILED_CODE,
        }
    }
}

#[derive(Deserialize)]
struct InstallIn {
    version: u64,
    exe: PathBuf,
}

/// The operating systems whose rules for a program's name differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramOs {
    Windows,
    Linux,
    Other,
}

impl ProgramOs {
    /// The system this build runs on.
    pub const CURRENT: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "linux") {
        Self::Linux
    } else {
        Self::Other
    };
}

/// The ending of an AppImage's file name, in the case AppImage tools write it.
pub const APPIMAGE_SUFFIX: &str = ".AppImage";

/// Whether `name` is an AppImage's file name: something before [`APPIMAGE_SUFFIX`].
pub fn is_appimage_name(name: &OsStr) -> bool {
    name.to_str()
        .and_then(|name| name.strip_suffix(APPIMAGE_SUFFIX))
        .is_some_and(|stem| !stem.is_empty())
}

/// Whether `name` may be the file name of `app`'s program on `os`: the app's own name, or on
/// Linux also an AppImage (which then must be executable, see [`installed_program`]). An
/// AppImage's name carries no fixed app name, so each sister's own `install.json` decides. An
/// app that Hangar Note does not start has none under any name.
pub fn names_program(name: &OsStr, app: FamilyApp, os: ProgramOs) -> bool {
    let has_program = app.program_name(os == ProgramOs::Windows).is_some();
    has_program
        && (is_program_name(name, app, os == ProgramOs::Windows) || is_linux_appimage(name, os))
}

/// Whether `name` is accepted only as an AppImage on Linux.
fn is_linux_appimage(name: &OsStr, os: ProgramOs) -> bool {
    os == ProgramOs::Linux && is_appimage_name(name)
}

/// Whether `name` is the file name of `app`'s program; Windows compares without case.
pub fn is_program_name(name: &OsStr, app: FamilyApp, windows: bool) -> bool {
    match (name.to_str(), app.program_name(windows)) {
        (Some(name), Some(expected)) if windows => name.eq_ignore_ascii_case(expected),
        (Some(name), Some(expected)) => name == expected,
        _ => false,
    }
}

/// The program an `install.json` names for `app`, judged by its text alone: version 1 and an
/// absolute path on a local drive (Windows: a drive letter, never a share or a device path) that
/// ends in a name [`names_program`] accepts on `os`. `None` for anything else.
pub fn parse_install(bytes: &[u8], app: FamilyApp, os: ProgramOs) -> Option<PathBuf> {
    let parsed: InstallIn = serde_json::from_slice(bytes).ok()?;
    let named = parsed
        .exe
        .file_name()
        .is_some_and(|name| names_program(name, app, os));
    (parsed.version == INSTALL_VERSION
        && parsed.exe.is_absolute()
        && on_local_disk(&parsed.exe)
        && named)
        .then_some(parsed.exe)
}

/// The program of `app` from its folder `dir`, when the app counts as installed: a readable
/// `install.json` within the limit that [`parse_install`] accepts, naming a regular file that is
/// no link and not on a drive letter mapped to a share (which the text does not show). An
/// AppImage must also be executable: it is one file that runs itself, and one without the bit is
/// a download not yet made ready, which would not start.
pub fn installed_program(dir: &Path, app: FamilyApp) -> Option<PathBuf> {
    let bytes = read_capped(&dir.join(INSTALL_FILE), MAX_INSTALL_BYTES)
        .ok()
        .flatten()?;
    let os = ProgramOs::CURRENT;
    parse_install(&bytes, app, os).filter(|exe| {
        let appimage = exe
            .file_name()
            .is_some_and(|name| is_linux_appimage(name, os));
        !on_network_drive(exe)
            && is_regular_file(exe)
            && (!appimage || is_executable(exe))
            && !in_sync_root(exe)
    })
}

/// Whether the file at `path` (a link is not followed) has an execute bit set.
#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
}

/// Windows has no execute bit; there the name alone decides, and no AppImage is accepted.
#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    true
}

/// The user's local data folder, where every app of the family keeps its own folder.
pub fn data_local() -> Option<PathBuf> {
    dirs::data_local_dir()
}

/// The installed program of `app` for this user, looked at anew.
pub fn find(app: FamilyApp, data_local: Option<PathBuf>) -> Option<PathBuf> {
    app.data_dir(data_local)
        .and_then(|dir| installed_program(&dir, app))
}

/// Every sister app with whether it is installed.
pub fn views(data_local: Option<PathBuf>) -> Vec<FamilyAppView> {
    FamilyApp::ALL
        .iter()
        .map(|&app| FamilyAppView {
            app,
            installed: find(app, data_local.clone()).is_some(),
        })
        .collect()
}

/// The environment a sister starts with: the person's own, not the one Hangar Note was started
/// with (which may carry a terminal's or a debugger's variables, Hangar Note's debug variables or
/// a token). Windows: a fresh block of the user's environment from the profile and the registry
/// (`CreateEnvironmentBlock` without inheriting). Unix has no such call: there the variables a
/// desktop session defines are kept from this process's, everything else is left out. `None`
/// when Windows could not build the block; the caller then keeps this process's environment
/// without Hangar Note's own variables.
pub fn sister_environment() -> Option<Vec<(OsString, OsString)>> {
    #[cfg(windows)]
    {
        user_environment_block()
    }
    #[cfg(not(windows))]
    {
        Some(
            std::env::vars_os()
                .filter(|(name, _)| name.to_str().is_some_and(is_session_variable))
                .collect(),
        )
    }
}

/// The variables of a desktop session that a program started from it needs (Unix).
#[cfg(any(not(windows), test))]
fn is_session_variable(name: &str) -> bool {
    const KEPT: [&str; 13] = [
        "HOME",
        "USER",
        "LOGNAME",
        "SHELL",
        "PATH",
        "LANG",
        "LANGUAGE",
        "TZ",
        "TMPDIR",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
    ];
    KEPT.contains(&name) || name.starts_with("LC_") || name.starts_with("XDG_")
}

/// The user's environment as Windows builds it for a new logon, read from the block
/// `CreateEnvironmentBlock` returns: `NAME=VALUE` entries of UTF-16, each ended by a NUL, the
/// list ended by an empty one. Entries without a name (`=C:=C:\`) are left out.
#[cfg(windows)]
fn user_environment_block() -> Option<Vec<(OsString, OsString)>> {
    use std::os::windows::ffi::OsStringExt as _;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{TOKEN_DUPLICATE, TOKEN_QUERY};
    use windows_sys::Win32::System::Environment::{
        CreateEnvironmentBlock, DestroyEnvironmentBlock,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: `GetCurrentProcess` returns a pseudo handle that needs no closing; `token` is a
    // valid place for the handle the call writes.
    if unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_QUERY | TOKEN_DUPLICATE,
            &mut token,
        )
    } == 0
    {
        return None;
    }
    let mut block: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: `token` is the open token from above with the access the call asks for; `block`
    // receives a block the system allocates. `bInherit` 0: nothing of this process's environment.
    let created = unsafe { CreateEnvironmentBlock(&mut block, token, 0) } != 0;
    // SAFETY: `token` was opened above and is closed once, here.
    unsafe { CloseHandle(token) };
    if !created || block.is_null() {
        return None;
    }
    let start = block.cast::<u16>().cast_const();
    // The block's length up to and with its closing empty entry: two NULs in a row, or one NUL
    // at the very start of an empty block.
    let mut length = 0;
    loop {
        // SAFETY: the block is a sequence of NUL-ended UTF-16 strings ended by an empty one, as
        // CreateEnvironmentBlock documents; reading stops at the first empty entry.
        let unit = unsafe { *start.add(length) };
        length += 1;
        // SAFETY: `length - 1` units were read; the one before is inside the block when > 1.
        if unit == 0 && (length == 1 || unsafe { *start.add(length - 2) } == 0) {
            break;
        }
    }
    // SAFETY: the `length` units from `start` were all read above and belong to the block.
    let units = unsafe { std::slice::from_raw_parts(start, length) };
    let entries = parse_environment_block(units)
        .into_iter()
        .map(|(name, value)| (OsString::from_wide(name), OsString::from_wide(value)))
        .collect();
    // SAFETY: `block` came from CreateEnvironmentBlock above and is given back once, here; the
    // slice `units` is not used after it.
    unsafe { DestroyEnvironmentBlock(block) };
    Some(entries)
}

/// The `NAME=VALUE` entries of an environment block (UTF-16, each entry ended by a NUL, the list
/// ended by an empty one; whatever follows that is ignored). Entries with a leading `=`, such as
/// the per-drive folders `=C:=C:\`, and entries without `=` are left out.
pub fn parse_environment_block(block: &[u16]) -> Vec<(&[u16], &[u16])> {
    let equals = u16::from(b'=');
    block
        .split(|&unit| unit == 0)
        .take_while(|entry| !entry.is_empty())
        .filter(|entry| entry.first() != Some(&equals))
        .filter_map(|entry| {
            let split = entry.iter().position(|&unit| unit == equals)?;
            Some((&entry[..split], &entry[split + 1..]))
        })
        .collect()
}

/// The names among `names` that are Hangar Note's own (`HANGAR_NOTE_…`, any case, since Windows
/// ignores it): the debug variables and whatever else the app may read, never meant for a sister.
pub fn own_variables(names: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    names
        .into_iter()
        .filter(|name| {
            name.to_str().is_some_and(|name| {
                name.get(..OWN_PREFIX.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(OWN_PREFIX))
            })
        })
        .collect()
}

/// The prefix of every variable Hangar Note reads.
pub const OWN_PREFIX: &str = "HANGAR_NOTE_";

/// Gives `command` the environment of a sister app: `environment` when there is one (the kept
/// variables only, what an AppImage put into them is then taken out by `scrub`, which runs after
/// it so it sees the variables that stay), otherwise this process's environment (`names`) without
/// Hangar Note's own variables. Then `scrub` runs first, before the removals: it may set a
/// variable it shortened, and that would bring back one that was just removed.
fn sister_command_environment(
    command: &mut Command,
    environment: Option<Vec<(OsString, OsString)>>,
    names: impl IntoIterator<Item = OsString>,
    scrub: impl FnOnce(&mut Command),
) {
    match environment {
        Some(environment) => {
            let allowed: Vec<OsString> = environment.iter().map(|(name, _)| name.clone()).collect();
            command.env_clear().envs(environment);
            scrub(command);
            // The scrub reads this whole process's environment and may set a shortened variable
            // that is not on the list (`LD_LIBRARY_PATH`): nothing the list does not name stays.
            let stray: Vec<OsString> = command
                .get_envs()
                .filter(|(name, value)| value.is_some() && !allowed.iter().any(|ok| ok == name))
                .map(|(name, _)| name.to_owned())
                .collect();
            for name in stray {
                command.env_remove(name);
            }
        }
        None => {
            // Windows could not build the block: this process's environment without any of
            // Hangar Note's own variables.
            scrub(command);
            for name in own_variables(names) {
                command.env_remove(name);
            }
        }
    }
}

/// The process that starts `exe`: no arguments, no shell, no streams, in its own folder, with the
/// person's own environment ([`sister_environment`], so none of Hangar Note's variables),
/// detached from Hangar Note (Windows: no console and its own process group, and with
/// `breakaway` out of a job Hangar Note runs in; Unix: its own process group, `breakaway` has no
/// meaning there).
pub fn launch_command(exe: &Path, breakaway: bool) -> Command {
    let mut command = Command::new(exe);
    // Its own folder, not Hangar Note's: no folder of the person stays held open by it.
    if let Some(folder) = exe.parent() {
        command.current_dir(folder);
    }
    sister_command_environment(
        &mut command,
        sister_environment(),
        std::env::vars_os().map(|(name, _)| name),
        crate::linux_session::scrub_child,
    );
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        use windows_sys::Win32::System::Threading::{
            CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS,
        };
        let mut flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
        if breakaway {
            flags |= CREATE_BREAKAWAY_FROM_JOB;
        }
        command.creation_flags(flags);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        let _ = breakaway;
        command.process_group(0);
    }
    command
}

/// Runs `spawn` asking to leave Hangar Note's job (`true`), and once more without (`false`) when
/// that was refused. Hangar Note may run inside a job, for example when started from a terminal of
/// Hangar, whose session job may end every process in it when it closes; a sister started from
/// there must not end with it. A job that forbids breakaway makes `CreateProcess` fail with access
/// denied, and then the sister starts inside the job as before.
pub fn with_breakaway<T>(mut spawn: impl FnMut(bool) -> io::Result<T>) -> io::Result<T> {
    match spawn(true) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => spawn(false),
        other => other,
    }
}

/// Starts `exe` as [`launch_command`] builds it. On Unix a thread waits for it, so no zombie is
/// left when it ends before Hangar Note; on Windows the handle is simply closed.
pub fn launch(exe: &Path) -> io::Result<()> {
    let child = with_breakaway(|breakaway| launch_command(exe, breakaway).spawn())?;
    #[cfg(unix)]
    {
        let mut child = child;
        std::thread::Builder::new()
            .name("family-app-wait".into())
            .spawn(move || {
                let _ = child.wait();
            })?;
    }
    #[cfg(not(unix))]
    drop(child);
    Ok(())
}

/// Starts `app`, checking its installation again right before.
pub fn start(app: FamilyApp, data_local: Option<PathBuf>) -> Result<(), FamilyError> {
    let exe = find(app, data_local).ok_or(FamilyError::NotInstalled)?;
    launch(&exe).map_err(FamilyError::Start)
}

/// The least time between two starts or page openings of the same app.
pub const MIN_PAUSE: Duration = Duration::from_secs(1);

/// Lets one start or page opening per app through in [`MIN_PAUSE`]: a double click, or a window
/// that calls in a loop, starts an app once. A call inside the pause is a quiet no-op, since the
/// first one is already on its way.
#[derive(Debug, Default)]
pub struct FamilyGate {
    last: Mutex<HashMap<FamilyApp, Instant>>,
}

impl FamilyGate {
    /// Whether a call for `app` at `now` may go ahead; if so, it counts as the last one.
    pub fn admit(&self, app: FamilyApp, now: Instant) -> bool {
        // The map holds only instants; a panic elsewhere leaves it usable.
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let free = last
            .get(&app)
            .is_none_or(|&before| now.saturating_duration_since(before) >= MIN_PAUSE);
        if free {
            last.insert(app, now);
        }
        free
    }
}

/// Opens `app`'s product page in the default browser.
pub fn open_page(app: FamilyApp) -> Result<(), FamilyError> {
    crate::desktop::open_web_page(app.product_page()).map_err(FamilyError::Page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{DATA_ENV, ROOT_ENV};
    use crate::test_support::TempDir;
    use std::fs;

    fn install_json(exe: &Path) -> String {
        serde_json::json!({ "version": 1, "exe": exe }).to_string()
    }

    /// A program file named as `app`'s, with harmless content.
    fn program(dir: &Path, app: FamilyApp) -> PathBuf {
        let exe = dir
            .join("bin")
            .join(app.program_name(cfg!(windows)).unwrap());
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, b"marker-program-5c1").unwrap();
        exe
    }

    #[test]
    fn the_window_names_an_app_by_a_fixed_word_only() {
        assert_eq!(
            serde_json::to_value(FamilyApp::ALL).unwrap(),
            serde_json::json!(["hangar", "hangar-drive", "hangar-backup"])
        );
        assert_eq!(
            serde_json::from_str::<FamilyApp>(r#""hangar-drive""#).unwrap(),
            FamilyApp::HangarDrive
        );
        for bad in [
            r#""Hangar""#,
            r#""hangar_drive""#,
            r#""hangarDrive""#,
            r#""hangar-note""#,
            r#""""#,
            "1",
        ] {
            assert!(serde_json::from_str::<FamilyApp>(bad).is_err(), "{bad}");
        }
        let view = FamilyAppView {
            app: FamilyApp::HangarDrive,
            installed: true,
        };
        assert_eq!(
            serde_json::to_value(view).unwrap(),
            serde_json::json!({ "app": "hangar-drive", "installed": true })
        );
    }

    #[test]
    fn the_folders_are_the_sisters_identifiers_under_local_data() {
        let base = PathBuf::from("base");
        assert_eq!(
            FamilyApp::Hangar.data_dir(Some(base.clone())),
            Some(base.join("com.feoren.hangar"))
        );
        assert_eq!(
            FamilyApp::HangarDrive.data_dir(Some(base.clone())),
            Some(base.join("com.feoren.hangar-drive"))
        );
        assert_eq!(FamilyApp::Hangar.data_dir(None), None);
        assert_eq!(FamilyApp::HangarBackup.data_dir(Some(base)), None);
    }

    #[test]
    fn only_the_fixed_product_pages_open() {
        assert_eq!(
            FamilyApp::Hangar.product_page(),
            "https://hangar.feoren.com/"
        );
        assert_eq!(
            FamilyApp::HangarDrive.product_page(),
            "https://hangar.feoren.com/products/drive"
        );
        assert_eq!(
            FamilyApp::HangarBackup.product_page(),
            "https://hangar.feoren.com/products/backup"
        );
        for app in FamilyApp::ALL {
            assert!(PRODUCT_PAGES.contains(&app.product_page()));
        }
    }

    #[test]
    fn the_program_name_is_the_apps_own() {
        let name = |text: &str| OsStr::new(text).to_owned();
        assert!(is_program_name(
            &name("hangar.exe"),
            FamilyApp::Hangar,
            true
        ));
        assert!(is_program_name(
            &name("Hangar.EXE"),
            FamilyApp::Hangar,
            true
        ));
        assert!(is_program_name(
            &name("HANGAR-DRIVE.exe"),
            FamilyApp::HangarDrive,
            true
        ));
        assert!(is_program_name(&name("hangar"), FamilyApp::Hangar, false));
        for (text, app, windows) in [
            ("Hangar", FamilyApp::Hangar, false),
            ("hangar.exe", FamilyApp::Hangar, false),
            ("hangar", FamilyApp::Hangar, true),
            ("hangar-drive.exe", FamilyApp::Hangar, true),
            ("hangar.exe", FamilyApp::HangarDrive, true),
            ("hangar.exe.lnk", FamilyApp::Hangar, true),
            ("hangar.cmd", FamilyApp::Hangar, true),
            ("hangar-note.exe", FamilyApp::Hangar, true),
        ] {
            assert!(!is_program_name(&name(text), app, windows), "{text}");
        }
    }

    /// ADR 0013: on Linux either sister's AppImage counts as its program; their `.deb` and `.rpm`
    /// installs keep exactly `hangar` and `hangar-drive`, and no other system takes an AppImage.
    #[test]
    fn on_linux_an_appimage_is_a_sisters_program() {
        let name = |text: &str| OsStr::new(text).to_owned();
        let linux = ProgramOs::Linux;
        for accepted in [
            "Hangar_0.18.0_amd64.AppImage",
            "Hangar-Drive_0.9.0_amd64.AppImage",
            "x.AppImage",
        ] {
            for app in [FamilyApp::Hangar, FamilyApp::HangarDrive] {
                assert!(names_program(&name(accepted), app, linux), "{accepted}");
                for os in [ProgramOs::Windows, ProgramOs::Other] {
                    assert!(!names_program(&name(accepted), app, os), "{accepted}");
                }
            }
        }
        assert!(names_program(&name("hangar"), FamilyApp::Hangar, linux));
        assert!(!names_program(
            &name("hangar"),
            FamilyApp::HangarDrive,
            linux
        ));
        assert!(!names_program(
            &name("hangar-drive"),
            FamilyApp::Hangar,
            linux
        ));
        for refused in [
            ".AppImage",
            "Hangar.appimage",
            "Hangar.APPIMAGE",
            "Hangar.AppImage.sh",
            "Hangar.AppImage ",
            "Hangar",
            "hangar.exe",
        ] {
            for app in FamilyApp::ALL {
                assert!(!names_program(&name(refused), app, linux), "{refused}");
            }
        }
        assert!(names_program(
            &name("hangar-drive"),
            FamilyApp::HangarDrive,
            linux
        ));
        assert!(names_program(
            &name("HANGAR.EXE"),
            FamilyApp::Hangar,
            ProgramOs::Windows
        ));
    }

    /// The same on disk: the AppImage needs its execute bit, the plain program does not.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_appimage_is_installed_only_when_executable() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = TempDir::new("family-appimage");
        let exe = dir.path().join("bin").join("Hangar_0.18.0_amd64.AppImage");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, b"marker-program-5c2").unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o644)).unwrap();
        fs::write(dir.path().join(INSTALL_FILE), install_json(&exe)).unwrap();
        assert_eq!(installed_program(dir.path(), FamilyApp::Hangar), None);
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            installed_program(dir.path(), FamilyApp::Hangar),
            Some(exe.clone())
        );

        // Hangar Drive's AppImage in its own folder, the same rule.
        let drive_dir = TempDir::new("family-appimage-drive");
        let drive_exe = drive_dir.path().join("Hangar-Drive_0.9.0_amd64.AppImage");
        fs::write(&drive_exe, b"marker-program-5c3").unwrap();
        fs::set_permissions(&drive_exe, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(
            drive_dir.path().join(INSTALL_FILE),
            install_json(&drive_exe),
        )
        .unwrap();
        assert_eq!(
            installed_program(drive_dir.path(), FamilyApp::HangarDrive),
            None
        );
        fs::set_permissions(&drive_exe, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            installed_program(drive_dir.path(), FamilyApp::HangarDrive),
            Some(drive_exe)
        );

        let plain = program(dir.path(), FamilyApp::Hangar);
        fs::set_permissions(&plain, fs::Permissions::from_mode(0o644)).unwrap();
        fs::write(dir.path().join(INSTALL_FILE), install_json(&plain)).unwrap();
        assert_eq!(
            installed_program(dir.path(), FamilyApp::Hangar),
            Some(plain)
        );
    }

    #[test]
    fn install_json_needs_version_one_and_an_absolute_program_of_the_app() {
        let exe = if cfg!(windows) {
            PathBuf::from(r"C:\Program Files\Hangar\hangar.exe")
        } else {
            PathBuf::from("/opt/Hangar App/hangar")
        };
        let windows = cfg!(windows);
        let os = ProgramOs::CURRENT;
        assert_eq!(
            parse_install(install_json(&exe).as_bytes(), FamilyApp::Hangar, os),
            Some(exe.clone())
        );
        // Unknown fields are ignored.
        let extra = serde_json::json!({
            "version": 1,
            "exe": exe,
            "appVersion": "0.18.0-900",
            "contracts": { "drive-local": [1] },
            "later": { "a": true },
        })
        .to_string();
        assert_eq!(
            parse_install(extra.as_bytes(), FamilyApp::Hangar, os),
            Some(exe.clone())
        );
        let relative = PathBuf::from("bin").join(FamilyApp::Hangar.program_name(windows).unwrap());
        for bad in [
            serde_json::json!({ "version": 2, "exe": exe }).to_string(),
            serde_json::json!({ "version": "1", "exe": exe }).to_string(),
            serde_json::json!({ "exe": exe }).to_string(),
            serde_json::json!({ "version": 1 }).to_string(),
            serde_json::json!({ "version": 1, "exe": 7 }).to_string(),
            serde_json::json!({ "version": 1, "exe": relative }).to_string(),
            serde_json::json!({ "version": 1, "exe": "" }).to_string(),
            "[]".to_owned(),
            "not json".to_owned(),
        ] {
            assert_eq!(
                parse_install(bad.as_bytes(), FamilyApp::Hangar, os),
                None,
                "{bad}"
            );
        }
        // Hangar's program is never Hangar Drive's.
        assert_eq!(
            parse_install(install_json(&exe).as_bytes(), FamilyApp::HangarDrive, os),
            None
        );
    }

    #[test]
    fn an_app_is_installed_only_with_its_program_on_disk() {
        let dir = TempDir::new("family-installed");
        let app = FamilyApp::Hangar;
        assert_eq!(installed_program(dir.path(), app), None);
        assert_eq!(installed_program(&dir.path().join("missing"), app), None);

        let exe = program(dir.path(), app);
        fs::write(dir.path().join(INSTALL_FILE), install_json(&exe)).unwrap();
        assert_eq!(installed_program(dir.path(), app), Some(exe.clone()));

        // Uninstalled: the file names a program that is gone.
        fs::remove_file(&exe).unwrap();
        assert_eq!(installed_program(dir.path(), app), None);

        // A folder with the program's name is no program.
        fs::create_dir_all(&exe).unwrap();
        assert_eq!(installed_program(dir.path(), app), None);
        fs::remove_dir(&exe).unwrap();

        fs::write(dir.path().join(INSTALL_FILE), "{broken").unwrap();
        assert_eq!(installed_program(dir.path(), app), None);
    }

    #[test]
    fn a_linked_program_or_install_json_counts_as_not_installed() {
        let dir = TempDir::new("family-links");
        let app = FamilyApp::HangarDrive;
        let real = program(dir.path(), app);
        let linked_dir = dir.path().join("linked");
        fs::create_dir_all(&linked_dir).unwrap();
        let linked = linked_dir.join(app.program_name(cfg!(windows)).unwrap());
        if crate::test_support::make_file_link(&real, &linked) {
            fs::write(dir.path().join(INSTALL_FILE), install_json(&linked)).unwrap();
            assert_eq!(installed_program(dir.path(), app), None);
            fs::write(dir.path().join(INSTALL_FILE), install_json(&real)).unwrap();
            assert_eq!(installed_program(dir.path(), app), Some(real.clone()));

            let other = TempDir::new("family-links-file");
            let target = dir.path().join("install-target.json");
            fs::write(&target, install_json(&real)).unwrap();
            if crate::test_support::make_file_link(&target, &other.path().join(INSTALL_FILE)) {
                assert_eq!(installed_program(other.path(), app), None);
            }
        }
    }

    /// ADR 0013, amendment: a program inside a folder Hangar Drive syncs is never started; the
    /// app counts as not installed and its row offers the product page.
    #[test]
    fn a_program_in_a_sync_root_counts_as_not_installed() {
        let local = TempDir::new("family-synced");
        let app = FamilyApp::HangarDrive;
        let app_dir = app.data_dir(Some(local.path().to_path_buf())).unwrap();
        fs::create_dir_all(&app_dir).unwrap();
        let synced = local.path().join("Synced");
        let exe = program(&synced, app);
        fs::write(app_dir.join(INSTALL_FILE), install_json(&exe)).unwrap();
        assert_eq!(installed_program(&app_dir, app), Some(exe.clone()));
        fs::create_dir(synced.join(crate::sync_root::MARKER)).unwrap();
        assert_eq!(installed_program(&app_dir, app), None);
        assert!(matches!(
            start(app, Some(local.path().to_path_buf())),
            Err(FamilyError::NotInstalled)
        ));
        assert!(views(Some(local.path().to_path_buf()))
            .iter()
            .all(|view| !view.installed));
    }

    #[test]
    fn an_oversized_install_json_is_not_read() {
        let dir = TempDir::new("family-limit");
        let app = FamilyApp::Hangar;
        let exe = program(dir.path(), app);
        let json = install_json(&exe);
        let exact = format!("{json}{}", " ".repeat(MAX_INSTALL_BYTES - json.len()));
        fs::write(dir.path().join(INSTALL_FILE), &exact).unwrap();
        assert_eq!(installed_program(dir.path(), app), Some(exe));
        fs::write(dir.path().join(INSTALL_FILE), format!("{exact} ")).unwrap();
        assert_eq!(installed_program(dir.path(), app), None);
    }

    #[test]
    fn the_views_tell_installed_only() {
        let local = TempDir::new("family-views");
        let app_dir = FamilyApp::HangarDrive
            .data_dir(Some(local.path().to_path_buf()))
            .unwrap();
        fs::create_dir_all(&app_dir).unwrap();
        let exe = program(&app_dir, FamilyApp::HangarDrive);
        fs::write(app_dir.join(INSTALL_FILE), install_json(&exe)).unwrap();
        assert_eq!(
            views(Some(local.path().to_path_buf())),
            [
                FamilyAppView {
                    app: FamilyApp::Hangar,
                    installed: false
                },
                FamilyAppView {
                    app: FamilyApp::HangarDrive,
                    installed: true
                },
                FamilyAppView {
                    app: FamilyApp::HangarBackup,
                    installed: false
                },
            ]
        );
        assert!(views(None).iter().all(|view| !view.installed));
        assert!(matches!(
            start(FamilyApp::Hangar, Some(local.path().to_path_buf())),
            Err(FamilyError::NotInstalled)
        ));
    }

    /// Hangar Backup is never started: no name is its program's, and an `install.json` where
    /// its folder would be changes nothing.
    #[test]
    fn hangar_backup_never_counts_as_installed() {
        let app = FamilyApp::HangarBackup;
        for name in [
            "hangar-backup",
            "hangar-backup.exe",
            "hangar-backup-agent.exe",
            "Hangar-Backup_0.1.0_amd64.AppImage",
        ] {
            for os in [ProgramOs::Windows, ProgramOs::Linux, ProgramOs::Other] {
                assert!(!names_program(OsStr::new(name), app, os), "{name}");
            }
        }
        let local = TempDir::new("family-backup");
        let dir = local.path().join("com.feoren.hangar-backup");
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(if cfg!(windows) {
            "hangar-backup.exe"
        } else {
            "hangar-backup"
        });
        fs::write(&exe, b"marker-program-5c4").unwrap();
        fs::write(dir.join(INSTALL_FILE), install_json(&exe)).unwrap();
        assert_eq!(find(app, Some(local.path().to_path_buf())), None);
        assert_eq!(installed_program(&dir, app), None);
        assert!(matches!(
            start(app, Some(local.path().to_path_buf())),
            Err(FamilyError::NotInstalled)
        ));
    }

    #[test]
    fn the_scrub_runs_before_own_variables_are_removed_and_after_the_kept_ones_are_set() {
        let set = |name: &'static str, value: &'static str| {
            move |command: &mut Command| {
                command.env(name, value);
            }
        };
        let value_of = |command: &Command, name: &str| {
            command
                .get_envs()
                .find(|(key, _)| *key == OsStr::new(name))
                .map(|(_, value)| value.map(OsStr::to_owned))
        };
        // No environment built: a scrub that sets one of Hangar Note's variables does not win.
        let mut command = Command::new("x");
        sister_command_environment(
            &mut command,
            None,
            vec![OsString::from("HANGAR_NOTE_DEBUG")],
            set("HANGAR_NOTE_DEBUG", "short"),
        );
        assert_eq!(value_of(&command, "HANGAR_NOTE_DEBUG"), Some(None));
        // An environment built: the scrub sees it and what it sets stays.
        let mut command = Command::new("x");
        sister_command_environment(
            &mut command,
            Some(vec![("XDG_DATA_DIRS".into(), "/m/share:/usr/share".into())]),
            Vec::new(),
            set("XDG_DATA_DIRS", "/usr/share"),
        );
        assert_eq!(
            value_of(&command, "XDG_DATA_DIRS"),
            Some(Some(OsString::from("/usr/share")))
        );
        // A variable the list does not name does not come back through the scrub.
        let mut command = Command::new("x");
        sister_command_environment(
            &mut command,
            Some(vec![("HOME".into(), "/home/me".into())]),
            Vec::new(),
            |command: &mut Command| {
                command.env("LD_LIBRARY_PATH", "/usr/lib");
                command.env("HOME", "/home/me");
            },
        );
        // Removed after `env_clear`: listed as removed (Windows) or not listed at all (Unix).
        assert_eq!(value_of(&command, "LD_LIBRARY_PATH").flatten(), None);
        assert_eq!(
            value_of(&command, "HOME"),
            Some(Some(OsString::from("/home/me")))
        );
    }

    #[test]
    fn the_start_has_no_arguments_and_runs_in_the_programs_folder() {
        let exe = if cfg!(windows) {
            PathBuf::from(r"C:\Program Files\Hangar\hangar.exe")
        } else {
            PathBuf::from("/opt/hangar/hangar")
        };
        let command = launch_command(&exe, true);
        assert_eq!(command.get_program(), exe.as_os_str());
        assert_eq!(command.get_args().count(), 0);
        assert_eq!(command.get_current_dir(), exe.parent());
        let names: Vec<_> = command
            .get_envs()
            .filter(|(_, value)| value.is_some())
            .map(|(name, _)| name.to_owned())
            .collect();
        assert!(!names.iter().any(|name| name == ROOT_ENV), "{names:?}");
        assert!(!names.iter().any(|name| name == DATA_ENV), "{names:?}");
    }

    /// The sister gets the person's environment, not Hangar Note's: a variable only this process
    /// has (a marker, as a debugger or a terminal might set one) does not arrive.
    #[test]
    fn a_sister_starts_with_a_fresh_environment() {
        const MARKER: &str = "HANGAR_NOTE_TEST_MARKER_ENV_4C7";
        // SAFETY (edition 2021, safe here): a name no other test reads or writes.
        std::env::set_var(MARKER, "marker-value-4c7");
        let environment = sister_environment().expect("a fresh environment");
        std::env::remove_var(MARKER);
        assert!(!environment.iter().any(|(name, _)| name == MARKER));
        assert!(!environment
            .iter()
            .any(|(name, _)| name == DATA_ENV || name == ROOT_ENV));
        let has = |wanted: &str| {
            environment
                .iter()
                .any(|(name, _)| name.to_string_lossy().eq_ignore_ascii_case(wanted))
        };
        if cfg!(windows) {
            assert!(has("SystemRoot") && has("Path") && has("USERPROFILE"));
        } else if std::env::var_os("PATH").is_some() {
            assert!(has("PATH"));
        }
        assert!(environment.iter().all(|(name, _)| !name.is_empty()));
    }

    /// A block as CreateEnvironmentBlock returns it: the per-drive entries with a leading `=` and
    /// entries without `=` are left out, and nothing after the closing empty entry is read.
    #[test]
    fn an_environment_block_is_read_entry_by_entry() {
        let block: Vec<u16> =
            "=C:=C:\\Users\0Path=C:\\Windows;C:\\bin\0EMPTY=\0NOEQUALS\0A=b=c\0\0STALE=x\0"
                .encode_utf16()
                .collect();
        let entries: Vec<(String, String)> = parse_environment_block(&block)
            .into_iter()
            .map(|(name, value)| {
                (
                    String::from_utf16(name).unwrap(),
                    String::from_utf16(value).unwrap(),
                )
            })
            .collect();
        assert_eq!(
            entries,
            [
                ("Path".to_owned(), "C:\\Windows;C:\\bin".to_owned()),
                ("EMPTY".to_owned(), String::new()),
                ("A".to_owned(), "b=c".to_owned()),
            ]
        );
        assert!(parse_environment_block(&[0, 0]).is_empty());
        assert!(parse_environment_block(&[]).is_empty());
        let only_drives: Vec<u16> = "=D:=D:\\\0\0".encode_utf16().collect();
        assert!(parse_environment_block(&only_drives).is_empty());
    }

    /// Without a fresh block every `HANGAR_NOTE_` variable goes, in any case, and nothing else.
    #[test]
    fn the_fallback_removes_all_of_hangar_notes_own_variables() {
        let names = [
            "HANGAR_NOTE_DATA_DIR",
            "HANGAR_NOTE_NOTES_ROOT",
            "HANGAR_NOTE_UPDATES",
            "hangar_note_hub_close_after_secs",
            "HANGAR_NOTE",
            "HANGAR_NOTES_X",
            "MY_HANGAR_NOTE_X",
            "PATH",
        ]
        .map(OsString::from);
        assert_eq!(
            own_variables(names),
            [
                "HANGAR_NOTE_DATA_DIR",
                "HANGAR_NOTE_NOTES_ROOT",
                "HANGAR_NOTE_UPDATES",
                "hangar_note_hub_close_after_secs",
            ]
            .map(OsString::from)
        );
        assert!(ROOT_ENV.starts_with(OWN_PREFIX) && DATA_ENV.starts_with(OWN_PREFIX));
        assert!(crate::update::UPDATES_ENV.starts_with(OWN_PREFIX));
    }

    #[test]
    fn on_unix_only_the_sessions_variables_are_kept() {
        for kept in [
            "HOME",
            "PATH",
            "LANG",
            "LC_ALL",
            "XDG_RUNTIME_DIR",
            "DISPLAY",
        ] {
            assert!(is_session_variable(kept), "{kept}");
        }
        for dropped in [
            "LD_PRELOAD",
            "HANGAR_NOTE_DATA_DIR",
            "GH_TOKEN",
            "RUST_LOG",
            "path",
        ] {
            assert!(!is_session_variable(dropped), "{dropped}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn only_a_local_drive_may_hold_the_program() {
        for exe in [
            r"C:\Program Files\Hangar\hangar.exe",
            r"\\?\C:\Program Files\Hangar\hangar.exe",
            r"d:\apps\hangar.exe",
        ] {
            let json = install_json(Path::new(exe));
            assert_eq!(
                parse_install(json.as_bytes(), FamilyApp::Hangar, ProgramOs::Windows),
                Some(PathBuf::from(exe)),
                "{exe}"
            );
        }
        for exe in [
            r"\\server\share\hangar.exe",
            r"\\?\UNC\server\share\hangar.exe",
            r"\\.\C:\hangar.exe",
            r"\\.\pipe\hangar.exe",
            r"\\?\GLOBALROOT\Device\HarddiskVolume1\hangar.exe",
            r"\Program Files\hangar.exe",
            r"C:hangar.exe",
        ] {
            let json = install_json(Path::new(exe));
            assert_eq!(
                parse_install(json.as_bytes(), FamilyApp::Hangar, ProgramOs::Windows),
                None,
                "{exe}"
            );
        }
    }

    #[test]
    fn a_job_that_refuses_breakaway_gets_a_second_try_without() {
        let mut asked = Vec::new();
        let result = with_breakaway(|breakaway| {
            asked.push(breakaway);
            if breakaway {
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            } else {
                Ok(7)
            }
        });
        assert_eq!(result.unwrap(), 7);
        assert_eq!(asked, [true, false]);

        // Any other failure is the answer; it is not tried again.
        let mut asked = Vec::new();
        let result: io::Result<()> = with_breakaway(|breakaway| {
            asked.push(breakaway);
            Err(io::Error::from(io::ErrorKind::NotFound))
        });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(asked, [true]);

        let mut asked = Vec::new();
        assert!(with_breakaway(|breakaway| {
            asked.push(breakaway);
            Ok(())
        })
        .is_ok());
        assert_eq!(asked, [true]);
    }

    #[test]
    fn the_gate_lets_one_call_per_app_through_each_second() {
        let gate = FamilyGate::default();
        let start = Instant::now() + Duration::from_secs(60);
        assert!(gate.admit(FamilyApp::Hangar, start));
        assert!(!gate.admit(FamilyApp::Hangar, start));
        assert!(!gate.admit(
            FamilyApp::Hangar,
            start + MIN_PAUSE - Duration::from_millis(1)
        ));
        // Another app has its own pause.
        assert!(gate.admit(FamilyApp::HangarDrive, start));
        assert!(gate.admit(FamilyApp::Hangar, start + MIN_PAUSE));
        // A refused call does not move the pause on.
        assert!(!gate.admit(
            FamilyApp::Hangar,
            start + MIN_PAUSE + Duration::from_millis(500)
        ));
        assert!(gate.admit(FamilyApp::Hangar, start + MIN_PAUSE * 2));
    }

    /// A real start of a small program of the system, copied under the app's program name.
    #[test]
    fn an_installed_app_starts() {
        let source = if cfg!(windows) {
            std::env::var_os("SystemRoot")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
                .join("System32")
                .join("hostname.exe")
        } else {
            PathBuf::from("/bin/true")
        };
        if !source.is_file() {
            return;
        }
        let local = TempDir::new("family-start");
        let app = FamilyApp::Hangar;
        let app_dir = app.data_dir(Some(local.path().to_path_buf())).unwrap();
        let exe = app_dir
            .join("bin")
            .join(app.program_name(cfg!(windows)).unwrap());
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::copy(&source, &exe).unwrap();
        fs::write(app_dir.join(INSTALL_FILE), install_json(&exe)).unwrap();
        start(app, Some(local.path().to_path_buf())).unwrap();
        // The program ends by itself; give it a moment before its folder goes.
        std::thread::sleep(std::time::Duration::from_millis(500));
    }

    #[test]
    fn errors_have_fixed_codes() {
        assert_eq!(FamilyError::NotInstalled.code(), "not-installed");
        assert_eq!(
            FamilyError::Start(io::Error::other("x")).code(),
            "start-failed"
        );
        assert_eq!(
            FamilyError::Page(io::Error::other("x")).code(),
            "page-failed"
        );
    }
}
