//! The person's choices for dictation, in `dictation.json` of the app's data folder: a file of its
//! own, so builds without dictation never touch it. Off unless the person turned it on. Changed
//! only by read, modify, write under its lock.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;

use super::model::ModelId;
use super::speech::Language;
use crate::fsio::{lock_path_beside, take_lock, write_atomic};

pub const PREFS_FILE: &str = "dictation.json";
const LOCK_WAIT: Duration = Duration::from_secs(2);
const LOCK_RETRY: Duration = Duration::from_millis(50);

/// The key held to dictate (Hangar's choices, `src/shortcuts.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DictationKey {
    ControlRight,
    F8,
    F9,
    F10,
    CtrlShiftSpace,
}

impl Default for DictationKey {
    /// Mac keyboards mostly lack a right control key.
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Self::CtrlShiftSpace
        } else {
            Self::ControlRight
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationPrefs {
    pub enabled: bool,
    pub key: DictationKey,
    pub model: ModelId,
    pub language: Language,
}

impl DictationPrefs {
    /// Each field on its own: a value this build does not know gives that field's default, never
    /// a lost file.
    fn parse(bytes: &[u8]) -> Self {
        let value: Value = serde_json::from_slice(bytes).unwrap_or(Value::Null);
        fn field<T: DeserializeOwned + Default>(value: &Value, name: &str) -> T {
            value
                .get(name)
                .and_then(|found| T::deserialize(found).ok())
                .unwrap_or_default()
        }
        Self {
            enabled: field(&value, "enabled"),
            key: field(&value, "key"),
            model: field(&value, "model"),
            language: field(&value, "language"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PrefsStore {
    path: PathBuf,
}

impl PrefsStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(PREFS_FILE),
        }
    }

    /// The stored choices; no file or an unreadable one is the default (off).
    pub fn get(&self) -> DictationPrefs {
        std::fs::read(&self.path)
            .map(|bytes| DictationPrefs::parse(&bytes))
            .unwrap_or_default()
    }

    pub fn set(&self, prefs: DictationPrefs) -> std::io::Result<DictationPrefs> {
        let _held = take_lock(&lock_path_beside(&self.path), LOCK_WAIT, LOCK_RETRY)?;
        let bytes = serde_json::to_vec_pretty(&prefs)?;
        write_atomic(&self.path, &bytes)?;
        Ok(prefs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn off_until_turned_on_and_kept_on_disk() {
        let dir = TempDir::new("dictation-prefs");
        let store = PrefsStore::new(dir.path());
        assert!(!store.get().enabled);
        let wanted = DictationPrefs {
            enabled: true,
            key: DictationKey::F9,
            model: ModelId::Small,
            language: Language::De,
        };
        store.set(wanted).unwrap();
        assert_eq!(PrefsStore::new(dir.path()).get(), wanted);
    }

    #[test]
    fn an_unknown_value_costs_only_its_field() {
        let prefs = DictationPrefs::parse(
            br#"{"enabled":true,"key":"f12","model":"small","language":"xx"}"#,
        );
        assert!(prefs.enabled);
        assert_eq!(prefs.key, DictationKey::default());
        assert_eq!(prefs.model, ModelId::Small);
        assert_eq!(prefs.language, Language::Auto);
        assert_eq!(
            DictationPrefs::parse(b"not json"),
            DictationPrefs::default()
        );
    }
}
