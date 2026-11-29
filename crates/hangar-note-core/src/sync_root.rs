//! Whether a program lies inside a folder Hangar Drive syncs (ADR 0013, amendment of
//! 2026-11-29, agreed with Hangar Drive for all three apps). A synced folder can be changed from
//! another computer, so a program there is not trusted to start, and Hangar Note does not name its
//! own program in `install.json` when it runs from there.
//!
//! Detection as agreed: the program's path is resolved (`canonicalize`, so links and `..` count
//! as where they lead), then its folder and every folder above it up to the drive's root is
//! looked at; one that holds a *folder* named [`MARKER`] is a sync root. A file of that name is
//! not. Whatever cannot be looked at (the path does not resolve, a folder refuses to be read)
//! counts as a sync root: in doubt, nothing starts.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::fsio::is_link_meta;

/// The folder Hangar Drive keeps at the root of every folder it syncs.
pub const MARKER: &str = ".hangar-drive";

/// Whether `program` lies in a Hangar Drive sync root (or cannot be checked).
pub fn in_sync_root(program: &Path) -> bool {
    in_sync_root_below(program, &test_tops())
}

/// [`in_sync_root`] that stops after the first of `tops` it reaches (inclusive), for tests whose
/// folders lie inside a synced checkout. Production passes none and walks to the drive's root.
pub fn in_sync_root_below(program: &Path, tops: &[PathBuf]) -> bool {
    walk(program, tops).unwrap_or(true)
}

fn walk(program: &Path, tops: &[PathBuf]) -> io::Result<bool> {
    let real = fs::canonicalize(program)?;
    // A stop that is gone (a test's folder removed meanwhile) stops nothing; it must not turn
    // every later answer of the thread into "sync root".
    let tops: Vec<PathBuf> = tops
        .iter()
        .filter_map(|top| fs::canonicalize(top).ok())
        .collect();
    let Some(start) = real.parent() else {
        return Ok(false);
    };
    for folder in start.ancestors() {
        match fs::symlink_metadata(folder.join(MARKER)) {
            // A folder, or a link that may lead to one: a sync root.
            Ok(meta) if meta.is_dir() || is_link_meta(&meta) => return Ok(true),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        if tops.iter().any(|top| top == folder) {
            break;
        }
    }
    Ok(false)
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Where the walk of this test thread stops: the folders of its `TempDir`s.
    static TEST_TOPS: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Lets the walk of the calling test thread stop at `top` (set by `test_support::TempDir`), so a
/// checkout inside a synced folder does not turn every test program into a synced one.
#[cfg(any(test, feature = "test-support"))]
pub fn stop_tests_at(top: &Path) {
    TEST_TOPS.with(|tops| tops.borrow_mut().push(top.to_path_buf()));
}

#[cfg(any(test, feature = "test-support"))]
fn test_tops() -> Vec<PathBuf> {
    TEST_TOPS.with(|tops| tops.borrow().clone())
}

#[cfg(not(any(test, feature = "test-support")))]
fn test_tops() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn program_in(folder: &Path) -> PathBuf {
        fs::create_dir_all(folder).unwrap();
        let exe = folder.join("hangar-drive.exe");
        fs::write(&exe, b"marker-program-7a1").unwrap();
        exe
    }

    #[test]
    fn a_marker_folder_above_the_program_makes_a_sync_root() {
        let dir = TempDir::new("sync-root");
        let exe = program_in(&dir.path().join("synced").join("apps").join("drive"));
        assert!(!in_sync_root(&exe));
        fs::create_dir(dir.path().join("synced").join(MARKER)).unwrap();
        assert!(in_sync_root(&exe));
        // In the program's own folder too, and at the top of the walk.
        let own = program_in(&dir.path().join("own"));
        fs::create_dir(dir.path().join("own").join(MARKER)).unwrap();
        assert!(in_sync_root(&own));
        let other = TempDir::new("sync-root-top");
        let top = program_in(&other.path().join("bin"));
        assert!(!in_sync_root(&top));
        fs::create_dir(other.path().join(MARKER)).unwrap();
        assert!(in_sync_root(&top));
    }

    #[test]
    fn a_marker_file_is_no_sync_root() {
        let dir = TempDir::new("sync-root-file");
        let exe = program_in(&dir.path().join("bin"));
        fs::write(dir.path().join(MARKER), b"marker-not-a-folder").unwrap();
        assert!(!in_sync_root(&exe));
    }

    #[test]
    fn what_cannot_be_checked_counts_as_a_sync_root() {
        let dir = TempDir::new("sync-root-missing");
        assert!(in_sync_root(&dir.path().join("gone").join("hangar.exe")));
    }

    #[test]
    fn the_path_is_resolved_first() {
        let dir = TempDir::new("sync-root-dots");
        let exe = program_in(&dir.path().join("synced").join("bin"));
        fs::create_dir(dir.path().join("synced").join(MARKER)).unwrap();
        let roundabout = dir
            .path()
            .join("synced")
            .join("bin")
            .join("..")
            .join("bin")
            .join("hangar-drive.exe");
        assert!(in_sync_root(&roundabout));
        // Through a folder link that points into the synced folder.
        let link = dir.path().join("link");
        if crate::test_support::make_dir_link(&dir.path().join("synced").join("bin"), &link) {
            assert!(in_sync_root(&link.join("hangar-drive.exe")));
        }
        assert!(exe.is_file());
    }

    #[test]
    fn without_a_stop_the_walk_reaches_the_drives_root() {
        let dir = TempDir::new("sync-root-free");
        let exe = program_in(&dir.path().join("bin"));
        let marked = dir.path().join(MARKER);
        fs::create_dir(&marked).unwrap();
        assert!(in_sync_root_below(&exe, &[]));
        assert!(!in_sync_root_below(&exe, &[dir.path().join("bin")]));
        // A stop that no longer exists is ignored, not an error that makes everything synced.
        let unmarked = TempDir::new("sync-root-gone-stop");
        let free = program_in(&unmarked.path().join("bin"));
        assert!(!in_sync_root_below(
            &free,
            &[unmarked.path().join("gone"), unmarked.path().join("bin")]
        ));
        assert!(in_sync_root_below(&exe, &[dir.path().join("gone")]));
    }
}
