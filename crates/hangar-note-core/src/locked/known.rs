//! What this computer remembers about locked notes, in Hangar Note's data folder: the vaults it
//! trusts and the newest state of every note it has seen. The notes folder is shared and
//! untrusted; which vault takes new notes, and whether a file is an older state, is never
//! decided from that folder alone.

use std::collections::BTreeMap;

use hangar_team_crypto::notes::{KeyRing, VaultId};
use serde::{Deserialize, Serialize};
use sha2_for_hkdf::{Digest as _, Sha256};

pub(crate) const KNOWN_FILE: &str = "locked-vaults.json";
const LABEL_KEY_PRINT: &str = "hangar-note/locked/v1/key-print";
pub(super) const SEEN_FILE: &str = "locked-seen.json";

/// The vaults opened with their recovery code on this computer.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Known {
    /// The vault new notes go to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<String>,
    /// By vault id.
    #[serde(default)]
    pub vaults: BTreeMap<String, KnownVault>,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct KnownVault {
    /// A copy of the code slot the ring was opened from, in case `vault.json` gets lost. As safe
    /// as the one in the notes folder: only the recovery code opens it.
    pub code_slot: String,
    /// The fingerprints of that ring's keys ([`key_prints`]), the writing one last.
    pub keys: Vec<String>,
    /// Whether the person let notes be written here; a vault opened by its code is read only.
    #[serde(default)]
    pub writable: bool,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

impl KnownVault {
    pub(super) fn new(vault: &VaultId, code_slot: &str, ring: &KeyRing, writable: bool) -> Self {
        Self {
            code_slot: code_slot.to_owned(),
            keys: key_prints(vault, ring),
            writable,
            rest: serde_json::Map::new(),
        }
    }
}

impl Known {
    pub(super) fn vault(&self, vault: &VaultId) -> Option<&KnownVault> {
        self.vaults.get(&vault.to_hex())
    }

    pub(super) fn is_home(&self, vault: &VaultId) -> bool {
        self.home.as_deref() == Some(vault.to_hex().as_str())
    }
}

/// One fingerprint per key of `ring`: SHA-256 over a label, the vault, the key's id and its
/// bytes. A key's id alone says nothing: it is random and stands in every file, so somebody else's
/// key can carry it. The bytes are 256 random bits, so the fingerprint gives nothing away.
pub(super) fn key_prints(vault: &VaultId, ring: &KeyRing) -> Vec<String> {
    let text = ring.to_keychain();
    // "v1 <id>:<key> <id>:<key>", oldest first.
    text.split(' ')
        .skip(1)
        .map(|key| {
            let mut hash = Sha256::new();
            for part in [LABEL_KEY_PRINT, &vault.to_hex(), key] {
                hash.update(part.as_bytes());
                hash.update([0]);
            }
            data_encoding::HEXLOWER.encode(&hash.finalize())
        })
        .collect()
}

/// The fingerprint of the key `ring` writes with.
pub(super) fn writing_print(vault: &VaultId, ring: &KeyRing) -> String {
    key_prints(vault, ring).pop().unwrap_or_default()
}

/// The fingerprint a device slot names its vault's code slot by.
pub(super) fn slot_hash(code_slot: &str) -> String {
    crate::notes::content_version(code_slot.as_bytes())
}

/// The newest state seen per note: vault id, note id.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Seen {
    #[serde(default)]
    pub vaults: BTreeMap<String, BTreeMap<String, SeenNote>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SeenNote {
    pub rev: u64,
    /// SHA-256 of the sealed file.
    pub hash: String,
}

/// How a file relates to the newest state this computer has seen of its note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Freshness {
    Current,
    /// An older state came back (a sync, a restored copy). Never overwritten and never adopted
    /// without the person ([`super::LockedStore::accept`]).
    Older,
    /// Another text with the same number: two computers wrote at once.
    Conflict,
}

impl Seen {
    pub(super) fn rev(&self, vault: &VaultId, id: &str) -> u64 {
        self.note(vault, id).map_or(0, |seen| seen.rev)
    }

    fn note(&self, vault: &VaultId, id: &str) -> Option<&SeenNote> {
        self.vaults.get(&vault.to_hex())?.get(id)
    }

    pub(super) fn freshness(&self, vault: &VaultId, id: &str, found: &SeenNote) -> Freshness {
        match self.note(vault, id) {
            Some(seen) if found.rev < seen.rev => Freshness::Older,
            Some(seen) if found.rev == seen.rev && found.hash != seen.hash => Freshness::Conflict,
            _ => Freshness::Current,
        }
    }

    /// Whether `hash` is the newest state seen, which only a file that opened here gets to be.
    pub(super) fn is_newest(&self, vault: &VaultId, id: &str, hash: &str) -> bool {
        self.note(vault, id).is_some_and(|seen| seen.hash == hash)
    }

    /// Whether `found` is not what is remembered yet.
    pub(super) fn is_news(&self, vault: &VaultId, id: &str, found: &SeenNote) -> bool {
        self.note(vault, id) != Some(found)
    }

    /// Only a higher number is news: of two texts with one number the first seen stays, so the
    /// other one keeps showing as a conflict, and a report that comes late lowers nothing.
    pub(super) fn set(&mut self, vault: &VaultId, id: &str, found: SeenNote) {
        if self.note(vault, id).is_none_or(|seen| seen.rev < found.rev) {
            self.vaults
                .entry(vault.to_hex())
                .or_default()
                .insert(id.to_owned(), found);
        }
    }
}
