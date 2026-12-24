//! `chat.json` in the data folder (ADR 0050): the model chosen last and the providers the person
//! agreed to send notes to. Never a text, a question or whether a model is in the network. Changed
//! only by a read, modify, write under its lock.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::fsio;

pub const PREFS_FILE: &str = "chat.json";
const MAX_BYTES: usize = 16 * 1024;
const MAX_CONSENTS: usize = 32;
/// A consent key holds a source's name and a destination.
const MAX_ENTRY: usize = 512;
const LOCK_WAIT: Duration = Duration::from_secs(2);
const LOCK_RETRY: Duration = Duration::from_millis(20);

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prefs {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub consents: Vec<String>,
}

pub struct PrefsFile(PathBuf);

impl PrefsFile {
    pub fn new(data_dir: &Path) -> Self {
        Self(data_dir.join(PREFS_FILE))
    }

    /// A missing or broken file counts as empty: the person is then asked again.
    pub fn read(&self) -> Prefs {
        fsio::read_capped(&self.0, MAX_BYTES)
            .ok()
            .flatten()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn change(&self, apply: impl FnOnce(&mut Prefs)) -> io::Result<()> {
        let _lock = fsio::take_lock(&fsio::lock_path_beside(&self.0), LOCK_WAIT, LOCK_RETRY)?;
        let mut prefs = self.read();
        apply(&mut prefs);
        let bytes = serde_json::to_vec_pretty(&prefs)?;
        fsio::write_atomic(&self.0, &bytes)
    }

    pub fn choose(&self, model: &str) -> io::Result<()> {
        if model.len() > MAX_ENTRY || self.read().model.as_deref() == Some(model) {
            return Ok(());
        }
        self.change(|prefs| prefs.model = Some(model.to_owned()))
    }

    pub fn reset_consents(&self) -> io::Result<()> {
        self.change(|prefs| prefs.consents.clear())
    }

    pub fn consent(&self, key: &str) -> io::Result<()> {
        if key.len() > MAX_ENTRY {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.change(|prefs| {
            if !prefs.consents.iter().any(|each| each == key) {
                prefs.consents.push(key.to_owned());
                let surplus = prefs.consents.len().saturating_sub(MAX_CONSENTS);
                prefs.consents.drain(..surplus);
            }
        })
    }
}
