//! Owner-only folders on Linux and macOS (ADR 0030).
//!
//! Hangar Drive backs up the notes folder only when every level of its path belongs to the user
//! and neither group nor others may write it. Hangar Note creates its own folders with 0700
//! (`fsio::create_private_dir`), but Tauri creates the app data folder as the webview's data
//! folder with `create_dir_all` (the umask decides, 0775 under `umask 002`), and folders of
//! earlier versions or of Hangar may be as open. At start, before any window exists:
//!
//! - Hangar Note's own data folder is created with 0700 or pulled to 0700 (not in a development
//!   start without `HANGAR_NOTE_DATA_DIR`, whose data folder is the real one);
//! - Hangar's `com.feoren.hangar` and its `notes` folder are only pulled to 0700 when they exist;
//!   creating them stays with the writer lock (`access::take_writer_lock`).
//!
//! Only folders of this user are changed, and only through a handle opened with `O_NOFOLLOW`;
//! a link, a file or a folder of another user is left as it is and logged. A debug start with
//! `HANGAR_NOTE_NOTES_ROOT` (a development root) changes none of Hangar's folders and not the
//! overridden notes folder either, which could be any folder by mistake; only a folder named by
//! `HANGAR_NOTE_DATA_DIR` (test data, claimed before) is created and tightened. Nothing here
//! ever stops the start. Windows keeps the user profile's ACL and has no such module.

use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

use crate::access::{NotesRoot, RootKind, HANGAR_IDENTIFIER, NOTES_DIR};

/// The only mode these folders keep.
const PRIVATE_MODE: u32 = 0o700;

/// What an entry in place of a private folder is, judged without following a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Dir,
    Link,
    Other,
}

impl Kind {
    fn of(file_type: fs::FileType) -> Self {
        if file_type.is_symlink() {
            Self::Link
        } else if file_type.is_dir() {
            Self::Dir
        } else {
            Self::Other
        }
    }
}

/// Why an existing entry is left as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    Link,
    NotDir,
    ForeignOwner,
}

/// What to do with an existing entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// A folder of this user with exactly [`PRIVATE_MODE`].
    Private,
    /// A folder of this user with any other mode: set it to [`PRIVATE_MODE`].
    Tighten,
    Skip(Skip),
}

/// Whether a missing folder is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    Create,
    Leave,
}

/// What [`secure_dir`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Created,
    Tightened,
    AlreadyPrivate,
    /// There is no such folder and none was asked for.
    Absent,
    Skipped(Skip),
}

/// The rule for an existing entry, given its kind, owner and mode and the uid of this process.
pub fn judge(kind: Kind, owner: u32, mode: u32, uid: u32) -> Verdict {
    match kind {
        Kind::Link => Verdict::Skip(Skip::Link),
        Kind::Other => Verdict::Skip(Skip::NotDir),
        Kind::Dir if owner != uid => Verdict::Skip(Skip::ForeignOwner),
        Kind::Dir if mode & 0o7777 == PRIVATE_MODE => Verdict::Private,
        Kind::Dir => Verdict::Tighten,
    }
}

/// Brings `dir` (one level, its parent must exist) to 0700: creates it when `missing` says so,
/// and pulls an existing folder of `uid` to 0700. The change goes through a handle opened with
/// `O_NOFOLLOW | O_DIRECTORY` and is judged again on that handle, so a link swapped in after the
/// first look is never followed.
pub fn secure_dir(dir: &Path, uid: u32, missing: Missing) -> io::Result<Outcome> {
    if missing == Missing::Create {
        match fs::DirBuilder::new().mode(PRIVATE_MODE).create(dir) {
            Ok(()) => return Ok(Outcome::Created),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    let meta = match fs::symlink_metadata(dir) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound && missing == Missing::Leave => {
            return Ok(Outcome::Absent);
        }
        Err(error) => return Err(error),
    };
    match judge(Kind::of(meta.file_type()), meta.uid(), meta.mode(), uid) {
        Verdict::Private => return Ok(Outcome::AlreadyPrivate),
        Verdict::Skip(skip) => return Ok(Outcome::Skipped(skip)),
        Verdict::Tighten => {}
    }
    let handle = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(dir)
    {
        Ok(handle) => handle,
        // A link or a file took the folder's place since the first look.
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) => {
            return Ok(Outcome::Skipped(Skip::Link));
        }
        // Linux answers ENOTDIR, not ELOOP, for a link when O_DIRECTORY is set: name it right.
        Err(error) if error.raw_os_error() == Some(libc::ENOTDIR) => {
            let is_link = fs::symlink_metadata(dir).is_ok_and(|meta| meta.file_type().is_symlink());
            return Ok(Outcome::Skipped(if is_link {
                Skip::Link
            } else {
                Skip::NotDir
            }));
        }
        Err(error) => return Err(error),
    };
    let meta = handle.metadata()?;
    match judge(Kind::of(meta.file_type()), meta.uid(), meta.mode(), uid) {
        Verdict::Private => Ok(Outcome::AlreadyPrivate),
        Verdict::Skip(skip) => Ok(Outcome::Skipped(skip)),
        Verdict::Tighten => {
            handle.set_permissions(fs::Permissions::from_mode(PRIVATE_MODE))?;
            Ok(Outcome::Tightened)
        }
    }
}

/// Secures `levels` in order. A level that is absent, skipped or fails ends the walk: what lies
/// below it is not this function's to judge. Every result is logged, nothing is returned.
fn secure_levels(levels: &[&Path], uid: u32, missing: Missing) {
    for dir in levels {
        match secure_dir(dir, uid, missing) {
            Ok(Outcome::Created | Outcome::AlreadyPrivate) => {}
            Ok(Outcome::Tightened) => {
                eprintln!("hangar-note: {} set to owner only (0700)", dir.display());
            }
            Ok(Outcome::Absent) => return,
            Ok(Outcome::Skipped(skip)) => {
                eprintln!(
                    "hangar-note: {} left as it is ({skip:?}); Hangar Drive may refuse it",
                    dir.display()
                );
                return;
            }
            Err(error) => {
                eprintln!("hangar-note: {} not made private: {error}", dir.display());
                return;
            }
        }
    }
}

/// Secures this start's folders for `uid`; see the module comment. `data_local` is the user's
/// local data folder, `root` the notes root and `data_dir` the data folder of this start (both as
/// resolved, so a development override is what they name). The system's data folder above the
/// app's is never changed; when it is missing it is created as the system would
/// (`create_dir_all`, the umask decides).
pub fn secure_start_dirs_for(data_local: &Path, root: &NotesRoot, data_dir: &Path, uid: u32) {
    let real_data = data_dir == data_local.join(crate::IDENTIFIER);
    // Only `HANGAR_NOTE_NOTES_ROOT` set: the data folder is the real one, which a test start must
    // not change (`access::resolve_data_dir`).
    if !(real_data && root.kind == RootKind::Development) {
        if real_data {
            if let Err(error) = fs::create_dir_all(data_local) {
                eprintln!(
                    "hangar-note: data folder {} not created: {error}",
                    data_local.display()
                );
            }
        }
        secure_levels(&[data_dir], uid, Missing::Create);
    }

    let hangar = data_local.join(HANGAR_IDENTIFIER);
    let hangar_notes = hangar.join(NOTES_DIR);
    match root.kind {
        RootKind::Hangar => secure_levels(&[&hangar, &hangar_notes], uid, Missing::Leave),
        // A development root may be any folder by mistake (`HANGAR_NOTE_NOTES_ROOT=$HOME`), and
        // Hangar Drive checks only the real path: change nothing.
        RootKind::Development => {}
    }
}

/// [`secure_start_dirs_for`] for the user running this process.
pub fn secure_start_dirs(data_local: &Path, root: &NotesRoot, data_dir: &Path) {
    // SAFETY: geteuid has no preconditions and cannot fail.
    let uid = unsafe { libc::geteuid() };
    secure_start_dirs_for(data_local, root, data_dir, uid);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::path::PathBuf;

    fn uid() -> u32 {
        // SAFETY: geteuid has no preconditions and cannot fail.
        unsafe { libc::geteuid() }
    }

    fn mode(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().mode() & 0o7777
    }

    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn hangar_root(data_local: &Path) -> NotesRoot {
        NotesRoot {
            path: data_local.join(HANGAR_IDENTIFIER).join(NOTES_DIR),
            kind: RootKind::Hangar,
        }
    }

    #[test]
    fn only_an_own_folder_is_judged_and_only_an_open_one_is_tightened() {
        let me = 1000;
        assert_eq!(judge(Kind::Dir, me, 0o40700, me), Verdict::Private);
        for open in [0o775, 0o755, 0o750, 0o770, 0o500, 0o2700] {
            assert_eq!(judge(Kind::Dir, me, open, me), Verdict::Tighten, "{open:o}");
        }
        assert_eq!(
            judge(Kind::Dir, 0, 0o775, me),
            Verdict::Skip(Skip::ForeignOwner)
        );
        assert_eq!(judge(Kind::Link, me, 0o777, me), Verdict::Skip(Skip::Link));
        assert_eq!(
            judge(Kind::Other, me, 0o644, me),
            Verdict::Skip(Skip::NotDir)
        );
    }

    #[test]
    fn an_open_folder_of_the_user_becomes_0700() {
        let tmp = TempDir::new("private-open");
        let dir = tmp.path().join("open");
        fs::create_dir(&dir).unwrap();
        set_mode(&dir, 0o775);
        assert_eq!(
            secure_dir(&dir, uid(), Missing::Leave).unwrap(),
            Outcome::Tightened
        );
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(
            secure_dir(&dir, uid(), Missing::Leave).unwrap(),
            Outcome::AlreadyPrivate
        );
    }

    #[test]
    fn a_folder_of_another_user_is_left_untouched() {
        let tmp = TempDir::new("private-foreign");
        let dir = tmp.path().join("foreign");
        fs::create_dir(&dir).unwrap();
        set_mode(&dir, 0o775);
        // A process that is not the owner, whatever the owner's uid is.
        let other = uid().wrapping_add(1);
        assert_eq!(
            secure_dir(&dir, other, Missing::Leave).unwrap(),
            Outcome::Skipped(Skip::ForeignOwner)
        );
        assert_eq!(mode(&dir), 0o775);
    }

    #[test]
    fn a_link_in_place_of_a_folder_is_left_untouched() {
        let tmp = TempDir::new("private-link");
        let target = tmp.path().join("elsewhere");
        fs::create_dir(&target).unwrap();
        set_mode(&target, 0o775);
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        for missing in [Missing::Leave, Missing::Create] {
            assert_eq!(
                secure_dir(&link, uid(), missing).unwrap(),
                Outcome::Skipped(Skip::Link)
            );
        }
        assert_eq!(mode(&target), 0o775);
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
    }

    #[test]
    fn a_file_in_place_of_a_folder_is_left_untouched() {
        let tmp = TempDir::new("private-file");
        let file = tmp.path().join("file");
        fs::write(&file, b"marker").unwrap();
        set_mode(&file, 0o664);
        for missing in [Missing::Leave, Missing::Create] {
            assert_eq!(
                secure_dir(&file, uid(), missing).unwrap(),
                Outcome::Skipped(Skip::NotDir)
            );
        }
        assert_eq!(mode(&file), 0o664);
        assert_eq!(fs::read(&file).unwrap(), b"marker");
    }

    #[test]
    fn a_missing_folder_is_made_only_when_asked_for() {
        let tmp = TempDir::new("private-missing");
        let left = tmp.path().join("left");
        assert_eq!(
            secure_dir(&left, uid(), Missing::Leave).unwrap(),
            Outcome::Absent
        );
        assert!(!left.exists());
        let made = tmp.path().join("made");
        assert_eq!(
            secure_dir(&made, uid(), Missing::Create).unwrap(),
            Outcome::Created
        );
        assert_eq!(mode(&made), 0o700);
    }

    #[test]
    fn the_start_creates_its_own_folder_and_pulls_hangars_folders_to_0700() {
        let tmp = TempDir::new("private-start");
        let data_local = tmp.path().join("share");
        let hangar = data_local.join(HANGAR_IDENTIFIER);
        let notes = hangar.join(NOTES_DIR);
        fs::create_dir_all(&notes).unwrap();
        for dir in [data_local.as_path(), hangar.as_path(), notes.as_path()] {
            set_mode(dir, 0o775);
        }
        let own = data_local.join(crate::IDENTIFIER);
        secure_start_dirs_for(&data_local, &hangar_root(&data_local), &own, uid());
        assert_eq!(mode(&own), 0o700, "created");
        assert_eq!(mode(&hangar), 0o700);
        assert_eq!(mode(&notes), 0o700);
        assert_eq!(mode(&data_local), 0o775, "the system's folder is not ours");
    }

    #[test]
    fn the_start_never_creates_hangars_folders() {
        let tmp = TempDir::new("private-no-hangar");
        let data_local = tmp.path().join("share");
        let own = data_local.join(crate::IDENTIFIER);
        secure_start_dirs_for(&data_local, &hangar_root(&data_local), &own, uid());
        assert_eq!(mode(&own), 0o700);
        assert!(!data_local.join(HANGAR_IDENTIFIER).exists());
    }

    #[test]
    fn a_link_for_hangars_folder_ends_the_walk_untouched() {
        let tmp = TempDir::new("private-hangar-link");
        let data_local = tmp.path().join("share");
        fs::create_dir_all(&data_local).unwrap();
        let target = tmp.path().join("elsewhere");
        fs::create_dir_all(target.join(NOTES_DIR)).unwrap();
        set_mode(&target, 0o775);
        set_mode(&target.join(NOTES_DIR), 0o775);
        std::os::unix::fs::symlink(&target, data_local.join(HANGAR_IDENTIFIER)).unwrap();
        let own = data_local.join(crate::IDENTIFIER);
        secure_start_dirs_for(&data_local, &hangar_root(&data_local), &own, uid());
        assert_eq!(mode(&target), 0o775);
        assert_eq!(mode(&target.join(NOTES_DIR)), 0o775);
    }

    #[test]
    fn a_development_start_changes_no_notes_folder_and_only_an_overridden_data_folder() {
        let tmp = TempDir::new("private-dev");
        let data_local = tmp.path().join("share");
        let hangar = data_local.join(HANGAR_IDENTIFIER);
        let real_notes = hangar.join(NOTES_DIR);
        let real_own = data_local.join(crate::IDENTIFIER);
        for dir in [&real_notes, &real_own] {
            fs::create_dir_all(dir).unwrap();
        }
        for dir in [&hangar, &real_notes, &real_own] {
            set_mode(dir, 0o775);
        }
        let dev: PathBuf = tmp.path().join("dev-notes");
        let dev_data = tmp.path().join("dev-data");
        fs::create_dir(&dev).unwrap();
        set_mode(&dev, 0o775);
        let root = NotesRoot {
            path: dev.clone(),
            kind: RootKind::Development,
        };
        secure_start_dirs_for(&data_local, &root, &dev_data, uid());
        assert_eq!(mode(&dev), 0o775, "a development root might be any folder");
        assert_eq!(mode(&dev_data), 0o700);
        for dir in [&hangar, &real_notes, &real_own] {
            assert_eq!(mode(dir), 0o775, "{}", dir.display());
        }
    }

    #[test]
    fn a_development_start_without_a_data_override_leaves_the_real_data_folder() {
        let tmp = TempDir::new("private-dev-real-data");
        let data_local = tmp.path().join("share");
        let real_own = data_local.join(crate::IDENTIFIER);
        fs::create_dir_all(&real_own).unwrap();
        set_mode(&real_own, 0o775);
        let root = NotesRoot {
            path: tmp.path().join("dev-notes"),
            kind: RootKind::Development,
        };
        secure_start_dirs_for(&data_local, &root, &real_own, uid());
        assert_eq!(mode(&real_own), 0o775);
    }
}
