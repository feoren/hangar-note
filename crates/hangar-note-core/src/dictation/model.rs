//! The whisper models: pinned file, size and SHA-256 (the same as Hangar's), checked before use,
//! written only through [`ModelWriter`]. A model Hangar already downloaded is read from Hangar's
//! folder and never changed there. The download itself (HTTP) lives in the app crate.

use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::fsio;

/// Hugging Face repository revision the files and hashes below belong to. A fixed revision, not
/// `main`, so the same URL always serves the same bytes.
const REVISION: &str = "5359861c739e955e79d9a303bcbc70fb988958b1";
const REPOSITORY: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve";
/// Host shown in the consent question.
pub const SOURCE_HOST: &str = "huggingface.co";
/// Hangar's app identifier: its local data folder holds the models it downloaded.
const HANGAR_IDENTIFIER: &str = "com.feoren.hangar";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelId {
    /// whisper base, q5_1: fast, the default.
    #[default]
    Base,
    /// whisper small, q5_1: fewer errors, about three times slower.
    Small,
}

pub struct ModelSpec {
    pub id: ModelId,
    pub file: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

pub const MODELS: [ModelSpec; 2] = [
    ModelSpec {
        id: ModelId::Base,
        file: "ggml-base-q5_1.bin",
        bytes: 59_707_625,
        sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
    },
    ModelSpec {
        id: ModelId::Small,
        file: "ggml-small-q5_1.bin",
        bytes: 190_085_487,
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
    },
];

pub fn spec(id: ModelId) -> &'static ModelSpec {
    match id {
        ModelId::Base => &MODELS[0],
        ModelId::Small => &MODELS[1],
    }
}

pub fn url(spec: &ModelSpec) -> String {
    format!("{REPOSITORY}/{REVISION}/{}", spec.file)
}

/// Only Hugging Face and its download CDN, over https: what a redirect of the download may name.
pub fn allowed_source(scheme: &str, host: &str) -> bool {
    scheme == "https"
        && (host == SOURCE_HOST || host.ends_with(".huggingface.co") || host.ends_with(".hf.co"))
}

pub fn path(dir: &Path, spec: &ModelSpec) -> PathBuf {
    dir.join(spec.file)
}

/// Installed means a regular file (no link) with the pinned size. The hash is checked on
/// download and once per run before the first load ([`VerifiedModels`]).
pub fn installed(dir: &Path, spec: &ModelSpec) -> bool {
    std::fs::symlink_metadata(path(dir, spec))
        .is_ok_and(|meta| meta.is_file() && !fsio::is_link_meta(&meta) && meta.len() == spec.bytes)
}

/// Where Hangar keeps its models, under the user's local data folder.
pub fn hangar_models_dir(data_local: &Path) -> PathBuf {
    data_local.join(HANGAR_IDENTIFIER).join("models")
}

/// Where to look for Hangar's models. A run whose data folder is moved (development, tests) never
/// looks into the real one, only into the folder it was given.
pub fn shared_dir(
    data_local: Option<&Path>,
    isolated: bool,
    given: Option<PathBuf>,
) -> Option<PathBuf> {
    if isolated {
        given
    } else {
        data_local.map(hangar_models_dir)
    }
}

/// Hangar's file of `spec` in `dir` (`<...>/com.feoren.hangar/models`), if it has the pinned
/// size and neither it nor one of those two folders is a link or junction. Only ever read.
pub fn shared_file(dir: &Path, spec: &ModelSpec) -> Option<PathBuf> {
    let plain_folders = [dir.parent(), Some(dir)]
        .into_iter()
        .all(|folder| folder.is_some_and(fsio::is_regular_dir));
    (plain_folders && installed(dir, spec)).then(|| path(dir, spec))
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ModelError {
    #[error("The model server could not be reached")]
    Network,
    #[error("The model server answered with status {0}")]
    Http(u16),
    #[error("The model file is not the expected one")]
    Mismatch,
    #[error("The model file could not be read or written: {0}")]
    Io(String),
}

impl From<std::io::Error> for ModelError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Checks size and hash.
pub fn verify(spec: &ModelSpec, bytes: u64, digest: &[u8]) -> Result<(), ModelError> {
    if bytes != spec.bytes || hex(digest) != spec.sha256 {
        return Err(ModelError::Mismatch);
    }
    Ok(())
}

/// The size and modification time a model file had when it was last hashed.
type Stamp = (u64, SystemTime);

/// The outcome of the hash per file in this run. whisper.cpp reads a model file as it is; one that
/// changed on disk (another program, a damaged disk) is caught before the first load of each run.
/// Size and modification time stand for "unchanged" for [`Self::ensure`], which the status asks, so
/// it hashes (0.2 to 0.6 s) once per run and file; [`Self::load`] hashes what it loads for every
/// recording. A file that did not match is remembered too: Hangar's copy is never removed, so it
/// would be hashed again and again.
#[derive(Default)]
pub struct VerifiedModels(Mutex<HashMap<PathBuf, (Stamp, bool)>>);

impl VerifiedModels {
    /// `Ok` when the file at `file` is a regular one with the pinned size and hash.
    pub fn ensure(&self, file: &Path, spec: &ModelSpec) -> Result<(), ModelError> {
        let mut handle = fsio::open_regular(file)?;
        let meta = handle.metadata()?;
        let stamp = (meta.len(), meta.modified()?);
        if let Some((known, ok)) = fsio::lock(&self.0).get(file) {
            if *known == stamp {
                return if *ok {
                    Ok(())
                } else {
                    Err(ModelError::Mismatch)
                };
            }
        }
        let result = if stamp.0 == spec.bytes {
            let mut hasher = Sha256::new();
            let mut block = vec![0u8; 1 << 20];
            loop {
                let read = handle.read(&mut block)?;
                if read == 0 {
                    break;
                }
                hasher.update(&block[..read]);
            }
            verify(spec, stamp.0, &hasher.finalize())
        } else {
            Err(ModelError::Mismatch)
        };
        fsio::lock(&self.0).insert(file.to_path_buf(), (stamp, result.is_ok()));
        result
    }

    /// The model's content, read once and checked as it is handed out: what is loaded is what was
    /// checked, whatever happens to the file meanwhile. One read and hash per recording.
    pub fn load(&self, file: &Path, spec: &ModelSpec) -> Result<Vec<u8>, ModelError> {
        let mut bytes = Vec::with_capacity(usize::try_from(spec.bytes).unwrap_or(0));
        let opened = fsio::open_regular(file)?;
        opened.take(spec.bytes + 1).read_to_end(&mut bytes)?;
        // The service tests stand in files of zeros of the pinned size for the real models.
        #[cfg(test)]
        if self.marked(file) {
            return Ok(bytes);
        }
        if bytes.len() as u64 != spec.bytes || hex(&Sha256::digest(&bytes)) != spec.sha256 {
            self.forget(file);
            return Err(ModelError::Mismatch);
        }
        Ok(bytes)
    }

    #[cfg(test)]
    fn marked(&self, file: &Path) -> bool {
        fsio::lock(&self.0).get(file).is_some_and(|(_, ok)| *ok)
    }

    /// Marks `file` as checked, for a download whose hash just matched.
    pub fn mark(&self, file: &Path) {
        if let Ok(meta) = std::fs::symlink_metadata(file) {
            if let Ok(modified) = meta.modified() {
                fsio::lock(&self.0).insert(file.to_path_buf(), ((meta.len(), modified), true));
            }
        }
    }

    pub fn forget(&self, file: &Path) {
        fsio::lock(&self.0).remove(file);
    }
}

fn part_path(dir: &Path, spec: &ModelSpec) -> PathBuf {
    dir.join(format!("{}.part", spec.file))
}

/// Removes a file of the app's own models folder; one that is not there is fine.
fn remove_if_there(file: &Path) -> Result<(), ModelError> {
    match std::fs::remove_file(file) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Writes a download into `<file>.part` and renames it only after size and hash match. Dropped
/// without [`Self::finish`], it removes the partial file.
pub struct ModelWriter {
    spec: &'static ModelSpec,
    part: PathBuf,
    target: PathBuf,
    file: Option<std::fs::File>,
    hasher: Sha256,
    received: u64,
}

impl ModelWriter {
    pub fn create(dir: &Path, spec: &'static ModelSpec) -> Result<Self, ModelError> {
        std::fs::create_dir_all(dir)?;
        let part = part_path(dir, spec);
        // A leftover, or a link put there: removed, never written through.
        remove_if_there(&part)?;
        let file = std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(&part)?;
        Ok(Self {
            spec,
            part,
            target: path(dir, spec),
            file: Some(file),
            hasher: Sha256::new(),
            received: 0,
        })
    }

    /// Takes the next bytes and answers how many arrived so far. A body larger than the pinned
    /// size is not the pinned file: refused before it fills the disk.
    pub fn write(&mut self, chunk: &[u8]) -> Result<u64, ModelError> {
        self.received += chunk.len() as u64;
        if self.received > self.spec.bytes {
            return Err(ModelError::Mismatch);
        }
        self.hasher.update(chunk);
        if let Some(file) = self.file.as_mut() {
            file.write_all(chunk)?;
        }
        Ok(self.received)
    }

    pub fn finish(mut self) -> Result<PathBuf, ModelError> {
        if let Some(file) = self.file.take() {
            file.sync_all()?;
        }
        let digest = std::mem::take(&mut self.hasher).finalize();
        verify(self.spec, self.received, &digest)?;
        std::fs::rename(&self.part, &self.target)?;
        Ok(self.target.clone())
    }
}

impl Drop for ModelWriter {
    fn drop(&mut self) {
        self.file = None;
        // After a successful finish the partial file is gone already.
        let _ = std::fs::remove_file(&self.part);
    }
}

/// Deletes the app's own model file and a leftover partial download. Never called for Hangar's
/// folder.
pub fn remove(dir: &Path, spec: &ModelSpec) -> Result<(), ModelError> {
    remove_if_there(&path(dir, spec))?;
    remove_if_there(&part_path(dir, spec))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::test_support::TempDir;

    /// A three-byte model: "abc".
    pub(crate) const ABC: ModelSpec = ModelSpec {
        id: ModelId::Base,
        file: "m.bin",
        bytes: 3,
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    };
    static ABC_STATIC: ModelSpec = ABC;

    fn set_time(file: &Path, time: SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    #[test]
    fn urls_are_pinned_to_one_revision() {
        for entry in &MODELS {
            let url = url(entry);
            assert!(url.starts_with("https://huggingface.co/ggerganov/whisper.cpp/resolve/"));
            assert!(url.contains(REVISION), "{url}");
            assert!(url.ends_with(entry.file));
            assert_eq!(entry.sha256.len(), 64);
            assert_eq!(spec(entry.id).file, entry.file);
        }
    }

    #[test]
    fn only_https_of_the_source_and_its_cdn_is_followed() {
        assert!(allowed_source("https", "huggingface.co"));
        assert!(allowed_source("https", "cdn-lfs.huggingface.co"));
        assert!(allowed_source("https", "cas-bridge.xethub.hf.co"));
        assert!(!allowed_source("http", "huggingface.co"));
        assert!(!allowed_source("https", "huggingface.co.example.org"));
        assert!(!allowed_source("https", "evilhuggingface.co"));
        assert!(!allowed_source("https", "hf.co.example.org"));
    }

    #[test]
    fn a_model_is_hashed_once_until_it_changes() {
        let dir = TempDir::new("dictation-verified");
        let verified = VerifiedModels::default();
        let file = path(dir.path(), &ABC);
        assert!(matches!(
            verified.ensure(&file, &ABC),
            Err(ModelError::Io(_))
        ));
        std::fs::write(&file, b"abd").unwrap();
        assert_eq!(verified.ensure(&file, &ABC), Err(ModelError::Mismatch));
        verified.forget(&file);
        std::fs::write(&file, b"abc").unwrap();
        assert_eq!(verified.ensure(&file, &ABC), Ok(()));
        // Same size and time: taken as unchanged, not hashed again.
        let time = std::fs::metadata(&file).unwrap().modified().unwrap();
        std::fs::write(&file, b"xyz").unwrap();
        set_time(&file, time);
        assert_eq!(verified.ensure(&file, &ABC), Ok(()));
        // Another time: hashed again, and the changed bytes are caught.
        set_time(&file, time + std::time::Duration::from_secs(5));
        assert_eq!(verified.ensure(&file, &ABC), Err(ModelError::Mismatch));
    }

    #[test]
    fn a_download_is_kept_only_when_size_and_hash_match() {
        let dir = TempDir::new("dictation-writer");
        let target = path(dir.path(), &ABC);
        let part = part_path(dir.path(), &ABC);

        let mut writer = ModelWriter::create(dir.path(), &ABC_STATIC).unwrap();
        assert_eq!(writer.write(b"ab").unwrap(), 2);
        assert_eq!(writer.write(b"c").unwrap(), 3);
        writer.finish().unwrap();
        assert!(installed(dir.path(), &ABC));
        assert!(!part.exists());
        remove(dir.path(), &ABC).unwrap();

        let mut wrong = ModelWriter::create(dir.path(), &ABC_STATIC).unwrap();
        wrong.write(b"abd").unwrap();
        assert_eq!(wrong.finish(), Err(ModelError::Mismatch));
        assert!(!target.exists() && !part.exists());

        let mut large = ModelWriter::create(dir.path(), &ABC_STATIC).unwrap();
        assert_eq!(large.write(b"abcd"), Err(ModelError::Mismatch));
        drop(large);
        assert!(!target.exists() && !part.exists());
        // Removing twice is fine.
        remove(dir.path(), &ABC).unwrap();
    }

    #[test]
    fn hangars_model_counts_only_as_a_plain_file_of_the_pinned_size() {
        let dir = TempDir::new("dictation-shared");
        let models = hangar_models_dir(dir.path());
        assert_eq!(shared_file(&models, &ABC), None);
        std::fs::create_dir_all(&models).unwrap();
        std::fs::write(path(&models, &ABC), b"ab").unwrap();
        assert_eq!(shared_file(&models, &ABC), None);
        std::fs::write(path(&models, &ABC), b"abc").unwrap();
        assert_eq!(shared_file(&models, &ABC), Some(path(&models, &ABC)));
    }

    #[test]
    fn a_moved_data_folder_never_reaches_the_real_hangar() {
        let base = Path::new("base");
        assert_eq!(
            shared_dir(Some(base), false, Some("given".into())),
            Some(hangar_models_dir(base))
        );
        assert_eq!(shared_dir(Some(base), true, None), None);
        assert_eq!(
            shared_dir(Some(base), true, Some("given".into())),
            Some("given".into())
        );
    }

    /// A junction (Windows) or symlink in the way of Hangar's folder is not followed.
    #[test]
    fn a_linked_models_folder_is_not_followed() {
        let dir = TempDir::new("dictation-linked");
        let real = dir.path().join("elsewhere");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::write(path(&real, &ABC), b"abc").unwrap();
        let models = hangar_models_dir(dir.path());
        std::fs::create_dir_all(models.parent().unwrap()).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real, &models).unwrap();
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&models)
                .arg(&real)
                .output()
                .unwrap();
            assert!(made.status.success(), "no junction made");
        }
        assert!(path(&models, &ABC).exists());
        assert_eq!(shared_file(&models, &ABC), None);
        #[cfg(windows)]
        std::fs::remove_dir(&models).unwrap();
    }
}
