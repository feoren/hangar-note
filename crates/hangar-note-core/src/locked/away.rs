//! Which private notes went into the locked ones, by scope and id: one empty file per note, named by a
//! hash, in Hangar Note's data folder. Two things ask it: the history, which keeps no plaintext
//! version of such a note any more, and the notice that a plaintext file of it came back (another
//! computer, a synced folder, an open window of Hangar).
//!
//! Files instead of a list, so that a second running program sees a mark at once and nothing has
//! to be parsed where a save is waiting. The name tells nothing about a note with a random id. An
//! id derived from a file name (a file the notes folder had without an entry) confirms a guess of
//! that name to somebody who can read the data folder.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2_for_hkdf::{Digest as _, Sha256};

use crate::fsio;

const AWAY_DIR: &str = "locked-away";
const LABEL: &str = "hangar-note/locked/v1/away";

#[derive(Debug, Clone)]
pub(crate) struct LockedAway {
    dir: PathBuf,
}

impl LockedAway {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join(AWAY_DIR),
        }
    }

    fn file(&self, scope: &str, id: &str) -> PathBuf {
        let mut hash = Sha256::new();
        for part in [LABEL, scope, id] {
            hash.update(part.as_bytes());
            hash.update([0]);
        }
        self.dir
            .join(data_encoding::HEXLOWER.encode(&hash.finalize()))
    }

    pub(crate) fn mark(&self, scope: &str, id: &str) -> io::Result<()> {
        fsio::create_private_dir(&self.dir)?;
        fsio::write_atomic(&self.file(scope, id), b"")
    }

    pub(crate) fn unmark(&self, scope: &str, id: &str) -> io::Result<()> {
        match fs::remove_file(self.file(scope, id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Also `true` when it cannot be told: a version that is not kept costs less than plaintext
    /// that stays.
    pub(crate) fn is_marked(&self, scope: &str, id: &str) -> bool {
        !matches!(
            fs::symlink_metadata(self.file(scope, id)),
            Err(error) if error.kind() == io::ErrorKind::NotFound
        )
    }
}
