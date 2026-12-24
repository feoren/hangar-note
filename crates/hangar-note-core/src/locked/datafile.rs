//! Hangar Note's own small JSON files about the locked notes, in its data folder: read whole,
//! changed only under `.<name>.lock`, readable by their owner alone.

use std::fs;
use std::io;
use std::marker::PhantomData;
use std::path::PathBuf;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::LockedError;
use crate::fsio;

const FORMAT: u64 = 1;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const LOCK_WAIT: Duration = Duration::from_secs(2);
const LOCK_RETRY: Duration = Duration::from_millis(10);

#[derive(Serialize, Deserialize)]
struct Stored<T> {
    v: u64,
    #[serde(flatten)]
    data: T,
}

#[derive(Deserialize)]
struct Version {
    v: u64,
}

/// `T` is what the file holds beside its format number `v`.
#[derive(Debug)]
pub(super) struct DataFile<T> {
    path: PathBuf,
    /// Names the file in an error.
    what: &'static str,
    data: PhantomData<fn() -> T>,
}

impl<T: Default + Serialize + DeserializeOwned> DataFile<T> {
    pub(super) fn new(path: PathBuf, what: &'static str) -> Self {
        Self {
            path,
            what,
            data: PhantomData,
        }
    }

    pub(super) fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// A missing file is the default; [`LockedError::Damaged`] for one that cannot be read.
    pub(super) fn load(&self) -> Result<T, LockedError> {
        super::steps::touches_disk();
        let bytes = match fsio::read_capped(&self.path, MAX_BYTES) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return Err(LockedError::Damaged),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                return Err(LockedError::Damaged)
            }
            Err(error) => return Err(LockedError::io(self.what)(error)),
        };
        let Version { v } = serde_json::from_slice(&bytes).map_err(|_| LockedError::Damaged)?;
        if v > FORMAT {
            return Err(LockedError::NewerFormat);
        }
        serde_json::from_slice::<Stored<T>>(&bytes)
            .map(|stored| stored.data)
            .map_err(|_| LockedError::Damaged)
    }

    /// Reads, changes and writes under the lock; writes nothing when `change` fails. A damaged
    /// file is set aside first, a newer one is left alone.
    pub(super) fn change<R>(
        &self,
        change: impl FnOnce(&mut T) -> Result<R, LockedError>,
    ) -> Result<R, LockedError> {
        if let Some(dir) = self.path.parent() {
            fsio::create_private_dir(dir).map_err(LockedError::io(self.what))?;
        }
        let _held = fsio::take_lock(&fsio::lock_path_beside(&self.path), LOCK_WAIT, LOCK_RETRY)
            .map_err(|error| match error.kind() {
                io::ErrorKind::TimedOut => LockedError::Busy,
                _ => LockedError::io(self.what)(error),
            })?;
        let (mut data, damaged) = match self.load() {
            Ok(data) => (data, false),
            Err(LockedError::Damaged) => (T::default(), true),
            Err(error) => return Err(error),
        };
        let result = change(&mut data)?;
        let bytes = serde_json::to_vec(&Stored {
            v: FORMAT,
            data: &data,
        })
        .map_err(|_| LockedError::Damaged)?;
        if bytes.len() > MAX_BYTES {
            return Err(LockedError::TooLarge);
        }
        if damaged {
            let mut aside = self.path.clone().into_os_string();
            aside.push(format!(".broken-{}", fsio::now_ms()));
            fs::rename(&self.path, aside).map_err(LockedError::io(self.what))?;
        }
        fsio::write_atomic_owner_only(&self.path, &bytes).map_err(LockedError::io(self.what))?;
        Ok(result)
    }
}
