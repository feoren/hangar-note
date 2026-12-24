//! "Start with the system" (ADR 0001). On Windows the app writes the `Run` value itself: the
//! autostart plugin writes the path without quotes, which lets `C:\...\Hangar.exe` run in place of
//! `...\Hangar Note\hangar-note.exe`, and it prefers the entry for all users (`HKLM`) whenever it
//! may write there, which outlives the uninstaller and cannot be switched off without
//! administrator rights. macOS and Linux keep the plugin.

use tauri::{AppHandle, Runtime};

/// What the settings page shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AutostartState {
    /// The system starts the app at sign-in.
    pub enabled: bool,
    /// Because of an entry for all users, which only an administrator can remove.
    pub all_users: bool,
}

/// A debug build never reads or writes the real entry: it would name the debug program.
const REAL_ENTRY: bool = !cfg!(debug_assertions);

const DEBUG_REFUSAL: &str = "a debug build leaves the system's autostart alone";

pub fn state<R: Runtime>(app: &AppHandle<R>) -> Result<AutostartState, String> {
    if !REAL_ENTRY {
        return Ok(AutostartState::default());
    }
    system::state(app)
}

pub fn set<R: Runtime>(app: &AppHandle<R>, enabled: bool) -> Result<AutostartState, String> {
    if !REAL_ENTRY {
        return Err(DEBUG_REFUSAL.to_owned());
    }
    system::set(app, enabled)?;
    system::state(app)
}

/// Once at every start: an entry of an earlier version gets its quotes ([`run_key::Entry::repair`]).
pub fn repair<R: Runtime>(app: &AppHandle<R>) {
    if !REAL_ENTRY {
        return;
    }
    if let Err(error) = system::repair(app) {
        eprintln!("hangar-note: autostart entry not repaired: {error}");
    }
}

#[cfg(windows)]
mod system {
    use super::run_key::Entry;
    use super::AutostartState;
    use std::io;
    use tauri::{AppHandle, Runtime};
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    /// The value is named after the product, as the plugin of earlier versions named it and as the
    /// uninstaller deletes it. The app is started without arguments.
    fn entry<R: Runtime, T>(
        app: &AppHandle<R>,
        work: impl FnOnce(&Entry<'_>) -> io::Result<T>,
    ) -> Result<T, String> {
        let program = std::env::current_exe().map_err(|error| error.to_string())?;
        work(&Entry {
            user: HKEY_CURRENT_USER,
            machine: HKEY_LOCAL_MACHINE,
            name: &app.package_info().name,
            program: &program,
        })
        .map_err(|error| error.to_string())
    }

    pub fn state<R: Runtime>(app: &AppHandle<R>) -> Result<AutostartState, String> {
        entry(app, |entry| entry.state())
    }

    pub fn set<R: Runtime>(app: &AppHandle<R>, enabled: bool) -> Result<(), String> {
        entry(app, |entry| {
            if enabled {
                entry.enable()
            } else {
                entry.disable()
            }
        })
    }

    pub fn repair<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
        entry(app, |entry| entry.repair().map(drop))
    }
}

#[cfg(not(windows))]
mod system {
    use super::AutostartState;
    use tauri::{AppHandle, Runtime};
    use tauri_plugin_autostart::ManagerExt as _;

    pub fn state<R: Runtime>(app: &AppHandle<R>) -> Result<AutostartState, String> {
        Ok(AutostartState {
            enabled: app
                .autolaunch()
                .is_enabled()
                .map_err(|error| error.to_string())?,
            all_users: false,
        })
    }

    pub fn set<R: Runtime>(app: &AppHandle<R>, enabled: bool) -> Result<(), String> {
        let autolaunch = app.autolaunch();
        if enabled {
            autolaunch.enable()
        } else {
            autolaunch.disable()
        }
        .map_err(|error| error.to_string())
    }

    /// Nothing to repair: an earlier version wrote the plugin's entry, as this one does. On Linux
    /// it writes the path unquoted into `Exec=` (auto-launch 0.6.0, `src/linux.rs`), so an
    /// AppImage in a folder with a space does not start at sign-in (ADR 0001, Linux).
    pub fn repair<R: Runtime>(_app: &AppHandle<R>) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(windows)]
pub mod run_key {
    use super::AutostartState;
    use std::io;
    use std::path::Path;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
    use windows::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY, REG_BINARY, REG_SZ, RRF_RT_ANY,
        RRF_RT_REG_SZ,
    };

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// Task Manager's "Startup apps" switch: a value of the same name beside the `Run` entry.
    const APPROVED: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    /// What Task Manager writes for an enabled entry.
    const ENABLED: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

    /// The program's entry under two registry roots: `HKEY_CURRENT_USER` and
    /// `HKEY_LOCAL_MACHINE` in the app, keys of their own in the tests.
    pub struct Entry<'a> {
        pub user: HKEY,
        pub machine: HKEY,
        /// The value's name; the uninstaller deletes the one named after the product.
        pub name: &'a str,
        pub program: &'a Path,
    }

    impl Entry<'_> {
        pub fn state(&self) -> io::Result<AutostartState> {
            let starts = |root| -> io::Result<bool> {
                Ok(read(root, RUN, self.name, false)?.is_some()
                    && read(root, APPROVED, self.name, false)?.is_none_or(|v| approved(&v)))
            };
            let all_users = starts(self.machine)?;
            Ok(AutostartState {
                enabled: starts(self.user)? || all_users,
                all_users,
            })
        }

        /// Writes the entry of this user alone, and lifts a switch-off in Task Manager: the
        /// person asked for it.
        pub fn enable(&self) -> io::Result<()> {
            self.write_command()?;
            if read(self.user, APPROVED, self.name, false)?.is_some() {
                write(self.user, APPROVED, self.name, REG_BINARY.0, &ENABLED)?;
            }
            Ok(())
        }

        /// Removes the entry of this user. One for all users stays ([`AutostartState::all_users`]).
        pub fn disable(&self) -> io::Result<()> {
            let (path, name) = (HSTRING::from(RUN), HSTRING::from(self.name));
            // SAFETY: both strings are NUL terminated and live across the call.
            let status = unsafe { RegDeleteKeyValueW(self.user, &path, &name) };
            if status == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                ok(status)
            }
        }

        /// Puts quotes around this user's entry of an earlier version, only when it names exactly
        /// this program. Task Manager's switch is a value of its own and stays as it is.
        pub fn repair(&self) -> io::Result<bool> {
            let Some(value) = read(self.user, RUN, self.name, true)? else {
                return Ok(false);
            };
            let stored = text(&value);
            let program = self.program.to_string_lossy();
            // The earlier entry is the path, then the arguments (none) after a space.
            if stored.trim_end_matches(' ').to_lowercase() != program.to_lowercase() {
                return Ok(false);
            }
            self.write_command()?;
            Ok(true)
        }

        fn write_command(&self) -> io::Result<()> {
            let command = command_line(self.program);
            let bytes: Vec<u8> = command
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect();
            write(self.user, RUN, self.name, REG_SZ.0, &bytes)
        }
    }

    /// The `Run` value's command line: quoted, or Windows would try each part before a space as
    /// a program of its own. A Windows path holds no quote.
    pub fn command_line(program: &Path) -> String {
        format!("\"{}\"", program.display())
    }

    fn approved(value: &[u8]) -> bool {
        value.len() < 8 || value[value.len() - 8..].iter().all(|&byte| byte == 0)
    }

    pub(crate) fn text(value: &[u8]) -> String {
        let units: Vec<u16> = value
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .take_while(|&unit| unit != 0)
            .collect();
        String::from_utf16_lossy(&units)
    }

    fn ok(status: WIN32_ERROR) -> io::Result<()> {
        status
            .ok()
            .map_err(|_| io::Error::from_raw_os_error(status.0 as i32))
    }

    /// The bytes of a value, `None` when there is none; with `string_only` also when it is no
    /// `REG_SZ`.
    pub(crate) fn read(
        root: HKEY,
        path: &str,
        name: &str,
        string_only: bool,
    ) -> io::Result<Option<Vec<u8>>> {
        let (path, name) = (HSTRING::from(path), HSTRING::from(name));
        let flags = if string_only {
            RRF_RT_REG_SZ
        } else {
            RRF_RT_ANY
        };
        // Far above any command line; a longer value fails as an error rather than being cut.
        let mut buffer = vec![0u8; 70_000];
        let mut size = 70_000u32;
        // SAFETY: the strings are NUL terminated, and `size` is the length of `buffer`.
        let status = unsafe {
            RegGetValueW(
                root,
                PCWSTR(path.as_ptr()),
                PCWSTR(name.as_ptr()),
                flags,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        // ERROR_UNSUPPORTED_TYPE: not the type asked for.
        if status == ERROR_FILE_NOT_FOUND || (string_only && status.0 == 1630) {
            return Ok(None);
        }
        ok(status)?;
        buffer.truncate(size as usize);
        Ok(Some(buffer))
    }

    pub(crate) fn write(
        root: HKEY,
        path: &str,
        name: &str,
        kind: u32,
        bytes: &[u8],
    ) -> io::Result<()> {
        let (path, name) = (HSTRING::from(path), HSTRING::from(name));
        let length = u32::try_from(bytes.len()).map_err(io::Error::other)?;
        // SAFETY: the strings are NUL terminated, and `length` is the length of `bytes`.
        let status = unsafe {
            RegSetKeyValueW(
                root,
                PCWSTR(path.as_ptr()),
                PCWSTR(name.as_ptr()),
                kind,
                Some(bytes.as_ptr().cast()),
                length,
            )
        };
        ok(status)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::path::PathBuf;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegCreateKeyW, RegDeleteTreeW, HKEY_CURRENT_USER,
        };

        const NAME: &str = "Hangar Note";
        const PROGRAM: &str = r"C:\Users\x\AppData\Local\Hangar Note\hangar-note.exe";

        /// A throwaway key below `HKCU\Software`, deleted with everything in it. The real `Run`
        /// keys are never opened.
        struct Scratch {
            path: HSTRING,
            user: HKEY,
            machine: HKEY,
        }

        impl Scratch {
            fn new(test: &str) -> Self {
                let base = format!(r"Software\hangar-note-test-{}-{test}", std::process::id());
                let open = |part: &str| {
                    let mut key = HKEY::default();
                    let path = HSTRING::from(format!(r"{base}\{part}"));
                    // SAFETY: the path is NUL terminated and `key` receives the handle.
                    ok(unsafe { RegCreateKeyW(HKEY_CURRENT_USER, &path, &mut key) }).unwrap();
                    key
                };
                let (user, machine) = (open("user"), open("machine"));
                Self {
                    path: HSTRING::from(base),
                    user,
                    machine,
                }
            }

            fn entry<'a>(&self, program: &'a Path) -> Entry<'a> {
                Entry {
                    user: self.user,
                    machine: self.machine,
                    name: NAME,
                    program,
                }
            }

            fn set(&self, root: HKEY, value: &str) {
                let bytes: Vec<u8> = value
                    .encode_utf16()
                    .chain([0])
                    .flat_map(u16::to_le_bytes)
                    .collect();
                write(root, RUN, NAME, REG_SZ.0, &bytes).unwrap();
            }

            fn command(&self, root: HKEY) -> Option<String> {
                read(root, RUN, NAME, true).unwrap().map(|v| text(&v))
            }

            fn switched_off(&self, root: HKEY) {
                let off = [3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
                write(root, APPROVED, NAME, REG_BINARY.0, &off).unwrap();
            }
        }

        impl Drop for Scratch {
            fn drop(&mut self) {
                // SAFETY: the handles were opened by `new` and are used nowhere after this.
                unsafe {
                    let _ = RegCloseKey(self.user);
                    let _ = RegCloseKey(self.machine);
                    let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &self.path);
                    let _ = windows::Win32::System::Registry::RegDeleteKeyW(
                        HKEY_CURRENT_USER,
                        &self.path,
                    );
                }
            }
        }

        #[test]
        fn enabling_writes_a_quoted_path_for_this_user_alone() {
            let scratch = Scratch::new("enable");
            let program = PathBuf::from(PROGRAM);
            let entry = scratch.entry(&program);
            assert_eq!(entry.state().unwrap(), AutostartState::default());
            entry.enable().unwrap();
            assert_eq!(
                scratch.command(scratch.user),
                Some(format!("\"{PROGRAM}\""))
            );
            assert_eq!(scratch.command(scratch.machine), None);
            assert!(entry.state().unwrap().enabled);
            entry.disable().unwrap();
            entry.disable().unwrap();
            assert_eq!(scratch.command(scratch.user), None);
            assert!(!entry.state().unwrap().enabled);
        }

        #[test]
        fn task_managers_switch_counts_and_enabling_lifts_it() {
            let scratch = Scratch::new("approved");
            let program = PathBuf::from(PROGRAM);
            let entry = scratch.entry(&program);
            entry.enable().unwrap();
            scratch.switched_off(scratch.user);
            assert!(!entry.state().unwrap().enabled);
            entry.enable().unwrap();
            assert!(entry.state().unwrap().enabled);
        }

        #[test]
        fn an_entry_for_all_users_stays_and_is_reported() {
            let scratch = Scratch::new("machine");
            let program = PathBuf::from(PROGRAM);
            let entry = scratch.entry(&program);
            scratch.set(scratch.machine, PROGRAM);
            entry.enable().unwrap();
            entry.disable().unwrap();
            assert_eq!(scratch.command(scratch.machine), Some(PROGRAM.to_owned()));
            assert_eq!(
                entry.state().unwrap(),
                AutostartState {
                    enabled: true,
                    all_users: true
                }
            );
            scratch.switched_off(scratch.machine);
            assert_eq!(entry.state().unwrap(), AutostartState::default());
        }

        #[test]
        fn repair_quotes_only_this_programs_entry_and_keeps_it_switched_off() {
            let scratch = Scratch::new("repair");
            let program = PathBuf::from(PROGRAM);
            let entry = scratch.entry(&program);
            // No entry: autostart stays off.
            assert!(!entry.repair().unwrap());
            assert_eq!(scratch.command(scratch.user), None);
            // As the plugin wrote it: a space after the path.
            scratch.set(scratch.user, &format!("{} ", PROGRAM.to_uppercase()));
            scratch.switched_off(scratch.user);
            assert!(entry.repair().unwrap());
            assert_eq!(
                scratch.command(scratch.user),
                Some(format!("\"{PROGRAM}\""))
            );
            assert!(!entry.state().unwrap().enabled);
            assert!(!entry.repair().unwrap());
            for other in [
                r"C:\Program Files\Other\other.exe".to_owned(),
                format!("{PROGRAM} --flag"),
                format!("{PROGRAM}.old"),
            ] {
                scratch.set(scratch.user, &other);
                assert!(!entry.repair().unwrap(), "{other}");
                assert_eq!(scratch.command(scratch.user), Some(other));
            }
            // The entry for all users is never rewritten.
            entry.disable().unwrap();
            scratch.set(scratch.machine, PROGRAM);
            assert!(!entry.repair().unwrap());
            assert_eq!(scratch.command(scratch.machine), Some(PROGRAM.to_owned()));
        }
    }
}
