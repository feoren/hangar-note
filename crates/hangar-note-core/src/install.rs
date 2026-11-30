//! `install.json` (ADR 0002, "Detection and start"): written into Hangar Note's local data folder
//! on every start, so Hangar finds the app on every platform without a registry. Hangar reads it
//! by the known identifier `com.feoren.hangar-note` and checks that `exe` exists.
//!
//! Not written while the program lies in a folder Hangar Drive syncs (`sync_root`, ADR 0013):
//! a program there can be changed from another computer, and Hangar would start it.

use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::access::RootKind;
use crate::fsio::write_atomic;

pub const INSTALL_FILE: &str = "install.json";
pub const INSTALL_VERSION: u32 = 1;
/// The contract version of the local channel and the command line this build speaks.
pub const CONTRACT: u32 = 1;
/// The command line forms this build takes beyond the first ones of contract 1, so Hangar never
/// starts one an older Hangar Note would refuse (a detached start shows it no exit code; Hangar's
/// ADR 0037). `new-folder`: `new --folder <p>`; `open-shared`: `open --shared --folder <p> --note
/// <id>`. Additive: `version` stays 1, and a reader ignores names it does not know.
pub const COMMANDS: [&str; 2] = ["new-folder", "open-shared"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Install {
    pub version: u32,
    pub contract: u32,
    pub exe: PathBuf,
    pub app_version: String,
    /// Which notes this build serves (`"hangar"` or `"development"`), for detection only:
    /// Hangar decides on routing by the proven hello, never by this file.
    pub notes_root: RootKind,
    /// [`COMMANDS`].
    pub commands: Vec<&'static str>,
}

impl Install {
    /// This build's entry; `app_version` is the version of the app that ships (its own crate's
    /// `CARGO_PKG_VERSION`), never this crate's.
    pub fn current(exe: PathBuf, app_version: &str, notes_root: RootKind) -> Self {
        Self {
            version: INSTALL_VERSION,
            contract: CONTRACT,
            exe,
            app_version: app_version.to_owned(),
            notes_root,
            commands: COMMANDS.to_vec(),
        }
    }
}

/// What [`write`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    Written,
    /// The program lies in a Hangar Drive sync root (or that could not be checked): nothing was
    /// written, an older `install.json` stays as it is.
    InSyncRoot,
}

/// Writes `install.json` into `dir` atomically, unless the program lies in a sync root.
pub fn write(dir: &Path, install: &Install) -> io::Result<Written> {
    if crate::sync_root::in_sync_root(&install.exe) {
        return Ok(Written::InSyncRoot);
    }
    let bytes = serde_json::to_vec_pretty(install).map_err(io::Error::other)?;
    write_atomic(&dir.join(INSTALL_FILE), &bytes)?;
    Ok(Written::Written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    /// `notesRoot` (contract 1, added after 0.2.0) only tells Hangar which notes the app serves;
    /// `commands` (added with Hangar's ADR 0037) the command line forms it may start.
    #[test]
    fn install_json_has_the_documented_shape() {
        let dir = TempDir::new("install");
        let exe = dir.path().join("hangar-note.exe");
        std::fs::write(&exe, b"marker-program-3b1").unwrap();
        for (kind, name) in [
            (RootKind::Hangar, "hangar"),
            (RootKind::Development, "development"),
        ] {
            assert_eq!(
                write(dir.path(), &Install::current(exe.clone(), "0.3.0", kind)).unwrap(),
                Written::Written
            );
            let json: serde_json::Value =
                serde_json::from_slice(&std::fs::read(dir.path().join(INSTALL_FILE)).unwrap())
                    .unwrap();
            assert_eq!(
                json,
                serde_json::json!({
                    "version": 1,
                    "contract": 1,
                    "exe": exe,
                    "appVersion": "0.3.0",
                    "notesRoot": name,
                    "commands": ["new-folder", "open-shared"],
                })
            );
        }
    }

    /// Every name in `commands` is a form this build's command line takes.
    #[test]
    fn every_named_command_is_understood() {
        let folder = if cfg!(windows) { r"C:\p" } else { "/p" };
        for name in COMMANDS {
            let argv: &[&str] = match name {
                "new-folder" => &["new", "--folder", folder],
                "open-shared" => &[
                    "open",
                    "--shared",
                    "--folder",
                    folder,
                    "--note",
                    "5e6f7a8b-0000-4000-8000-000000000001",
                ],
                other => panic!("no command line form for {other}"),
            };
            let args: Vec<std::ffi::OsString> = argv.iter().map(Into::into).collect();
            assert!(crate::cli::parse(&args).is_ok(), "{name}");
        }
    }

    /// ADR 0013: a program in a folder Hangar Drive syncs is not named, an older file stays.
    #[test]
    fn a_program_in_a_sync_root_is_not_named() {
        let dir = TempDir::new("install-synced");
        let data = dir.path().join("data");
        std::fs::create_dir(&data).unwrap();
        let synced = dir.path().join("synced");
        std::fs::create_dir_all(synced.join(crate::sync_root::MARKER)).unwrap();
        let exe = synced.join("hangar-note.exe");
        std::fs::write(&exe, b"marker-program-3b2").unwrap();
        std::fs::write(data.join(INSTALL_FILE), b"{\"older\": true}").unwrap();
        assert_eq!(
            write(&data, &Install::current(exe, "0.4.0", RootKind::Hangar)).unwrap(),
            Written::InSyncRoot
        );
        assert_eq!(
            std::fs::read(data.join(INSTALL_FILE)).unwrap(),
            b"{\"older\": true}"
        );
        // A program whose path does not resolve is not named either.
        let gone = dir.path().join("gone").join("hangar-note.exe");
        assert_eq!(
            write(&data, &Install::current(gone, "0.4.0", RootKind::Hangar)).unwrap(),
            Written::InSyncRoot
        );
    }
}
