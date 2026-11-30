//! The notes key rings in the OS keychain (ADR 0021): Hangar's own entry, service
//! [`SERVICE`] and account `notes/<vault id>`, so a vault Hangar turned on opens here without the
//! code and the other way round. The same service holds Hangar's team caches (`team/<team>`);
//! [`OsKeyStore`] refuses every account outside `notes/`, so Hangar Note never reads or touches
//! them.
//!
//! The store sits behind [`KeyStore`], so tests and isolated debug starts use [`MemoryKeyStore`]
//! and never touch the person's keychain. Values are [`Zeroizing`]; no value is ever logged, put
//! into an error or sent to a window, and `Debug` shows accounts at most.

use std::collections::HashMap;
use std::sync::Mutex;

use zeroize::Zeroizing;

use crate::fsio::lock;

/// Opt-in for a debug build to use the real keychain (security review N6): only the value `1`
/// counts. Without it a debug build keeps the key rings in memory ([`MemoryKeyStore`]).
pub const REAL_KEYCHAIN_ENV: &str = "HANGAR_NOTE_REAL_KEYCHAIN";

/// Whether the app uses the OS keychain: a release build always, a debug build only with
/// [`REAL_KEYCHAIN_ENV`] set to `1`, so no development or test run writes into the person's
/// keychain by accident.
pub fn use_os_keychain(debug: bool, opt_in: Option<&std::ffi::OsStr>) -> bool {
    !debug || opt_in.is_some_and(|value| value == "1")
}

/// Keychain service of the notes key rings, the same for release and debug builds (Hangar's
/// `project_notes::KEYCHAIN_SERVICE`).
pub const SERVICE: &str = "hangar-notes";
/// The only accounts Hangar Note uses under [`SERVICE`].
pub const ACCOUNT_PREFIX: &str = "notes/";
/// Windows Credential Manager keeps at most 2560 bytes per credential and keyring stores UTF-16:
/// 1280 UTF-16 units (Hangar's `secrets::MAX_VALUE_UNITS`).
pub const MAX_VALUE_UNITS: usize = 1280;

/// Why the keychain did not answer. Carries no text of the platform: some keyring errors quote
/// the stored bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeychainError {
    #[error("the keychain is not available on this system")]
    Unavailable,
    #[error("the keychain refused access")]
    Denied,
    #[error("the keychain failed")]
    Failed,
    #[error("the value is too long for the keychain")]
    TooLong,
    #[error("the stored value is not text")]
    NotText,
    /// An account outside `notes/`: never asked for.
    #[error("not an account of the notes key rings")]
    Account,
}

/// Storage of the key rings by account name.
pub trait KeyStore: Send + Sync {
    /// `Ok(None)` when nothing is stored under `account`.
    fn get(&self, account: &str) -> Result<Option<Zeroizing<String>>, KeychainError>;
    fn set(&self, account: &str, value: &str) -> Result<(), KeychainError>;
}

fn checked(account: &str) -> Result<&str, KeychainError> {
    account
        .strip_prefix(ACCOUNT_PREFIX)
        .filter(|rest| !rest.is_empty())
        .map(|_| account)
        .ok_or(KeychainError::Account)
}

/// The platform keychain through the `keyring` crate, as Hangar's `secrets::KeyringStore`.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsKeyStore;

impl OsKeyStore {
    /// On Windows with local persistence: the default, Enterprise, roams with the profile to
    /// other machines of a domain.
    #[cfg(windows)]
    fn entry(account: &str) -> Result<keyring_core::Entry, KeychainError> {
        // keyring's v1 API sets the platform store on first use; keyring_core needs it set.
        if keyring::Entry::store_status().is_err() {
            return Err(KeychainError::Unavailable);
        }
        let local = HashMap::from([("persistence", "Local")]);
        keyring_core::Entry::new_with_modifiers(SERVICE, checked(account)?, &local)
            .map_err(map_error)
    }

    #[cfg(not(windows))]
    fn entry(account: &str) -> Result<keyring_core::Entry, KeychainError> {
        keyring::Entry::new(SERVICE, checked(account)?)
            .map(|entry| entry.inner)
            .map_err(map_error)
    }
}

impl KeyStore for OsKeyStore {
    fn get(&self, account: &str) -> Result<Option<Zeroizing<String>>, KeychainError> {
        match Self::entry(account)?.get_password() {
            Ok(value) => Ok(Some(Zeroizing::new(value))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(map_error(error)),
        }
    }

    fn set(&self, account: &str, value: &str) -> Result<(), KeychainError> {
        if value.encode_utf16().count() > MAX_VALUE_UNITS {
            return Err(KeychainError::TooLong);
        }
        Self::entry(account)?.set_password(value).map_err(map_error)
    }
}

/// Own kinds only: some keyring errors carry the raw stored bytes (`BadEncoding`,
/// `BadDataFormat`), which must not reach a log or a window.
fn map_error(error: keyring::Error) -> KeychainError {
    match error {
        keyring::Error::NoDefaultStore => KeychainError::Unavailable,
        keyring::Error::NoStorageAccess(_) => KeychainError::Denied,
        keyring::Error::TooLong(..) => KeychainError::TooLong,
        keyring::Error::BadEncoding(_) | keyring::Error::BadDataFormat(..) => {
            KeychainError::NotText
        }
        _ => KeychainError::Failed,
    }
}

/// A keychain in memory: for tests, and for debug starts on isolated test data
/// (`access::DATA_ENV`), which must never write into the person's keychain. Debug shows the
/// accounts, never the values.
#[derive(Default)]
pub struct MemoryKeyStore {
    values: Mutex<HashMap<String, Zeroizing<String>>>,
}

impl std::fmt::Debug for MemoryKeyStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let accounts: Vec<String> = lock(&self.values).keys().cloned().collect();
        f.debug_struct("MemoryKeyStore")
            .field("accounts", &accounts)
            .finish_non_exhaustive()
    }
}

impl KeyStore for MemoryKeyStore {
    fn get(&self, account: &str) -> Result<Option<Zeroizing<String>>, KeychainError> {
        Ok(lock(&self.values).get(checked(account)?).cloned())
    }

    fn set(&self, account: &str, value: &str) -> Result<(), KeychainError> {
        if value.encode_utf16().count() > MAX_VALUE_UNITS {
            return Err(KeychainError::TooLong);
        }
        lock(&self.values).insert(
            checked(account)?.to_owned(),
            Zeroizing::new(value.to_owned()),
        );
        Ok(())
    }
}
