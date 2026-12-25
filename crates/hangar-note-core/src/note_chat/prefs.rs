//! `chat.json` in the data folder (ADR 0050, 0056): the model chosen last, the level chosen last
//! per model, where the chosen one went, and the providers the person agreed to send notes to.
//! Never a text or a question. Changed only by a read, modify, write under its lock.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::fsio;
use crate::to_hangar::chat::Effort;

pub const PREFS_FILE: &str = "chat.json";
/// Room for every entry at its longest.
const MAX_BYTES: usize = 64 * 1024;
const MAX_CONSENTS: usize = 32;
/// The most models whose level is remembered; the one chosen longest ago goes first.
pub const MAX_EFFORTS: usize = 32;
/// A consent key holds a source's name and a destination.
const MAX_ENTRY: usize = 512;
const LOCK_WAIT: Duration = Duration::from_secs(2);
const LOCK_RETRY: Duration = Duration::from_millis(20);

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prefs {
    #[serde(default)]
    pub model: Option<String>,
    /// Hangar's `target` of that model when it was chosen; absent in files of older versions.
    #[serde(default, deserialize_with = "text_or_none")]
    pub target: Option<String>,
    #[serde(default)]
    pub consents: Vec<String>,
    /// The one chosen last at the end.
    #[serde(default, deserialize_with = "known_efforts")]
    pub efforts: Vec<ModelEffort>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelEffort {
    pub model: String,
    pub effort: Effort,
}

/// What a sent start says about the level to remember.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Set(Effort),
    /// The provider's own default was chosen.
    Forget,
    Keep,
}

/// Anything but a text counts as absent and never costs the consents beside it.
fn text_or_none<'de, D: Deserializer<'de>>(from: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(from)? {
        Value::String(text) => Some(text),
        _ => None,
    })
}

/// Reads entry by entry: one this build does not know is left out and never costs the consents
/// beside it.
fn known_efforts<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<ModelEffort>, D::Error> {
    let value = Value::deserialize(from)?;
    let mut efforts: Vec<ModelEffort> = value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let model = entry.get("model")?.as_str()?;
            let effort = Effort::parse(entry.get("effort")?.as_str()?)?;
            (model.len() <= MAX_ENTRY).then(|| ModelEffort {
                model: model.to_owned(),
                effort,
            })
        })
        .collect();
    let surplus = efforts.len().saturating_sub(MAX_EFFORTS);
    efforts.drain(..surplus);
    Ok(efforts)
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

    /// `target`: where the model went.
    pub fn choose(&self, model: &str, target: &str, level: Level) -> io::Result<()> {
        if model.len() > MAX_ENTRY {
            return Ok(());
        }
        let now = self.read();
        let known = now.efforts.iter().find(|each| each.model == model);
        let level_kept = match level {
            Level::Set(effort) => known.is_some_and(|each| each.effort == effort),
            Level::Forget => known.is_none(),
            Level::Keep => true,
        };
        if level_kept
            && now.model.as_deref() == Some(model)
            && now.target.as_deref() == Some(target)
        {
            return Ok(());
        }
        self.change(|prefs| {
            prefs.model = Some(model.to_owned());
            prefs.target = Some(target.to_owned());
            if level != Level::Keep {
                prefs.efforts.retain(|each| each.model != model);
            }
            if let Level::Set(effort) = level {
                prefs.efforts.push(ModelEffort {
                    model: model.to_owned(),
                    effort,
                });
                let surplus = prefs.efforts.len().saturating_sub(MAX_EFFORTS);
                prefs.efforts.drain(..surplus);
            }
        })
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
