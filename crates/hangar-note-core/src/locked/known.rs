//! What this computer remembers about locked notes, in Hangar Note's data folder: the vaults it
//! trusts and the newest state of every note it has seen. The notes folder is shared and
//! untrusted; which vault takes new notes, and whether a file is an older state, is never
//! decided from that folder alone.

use std::collections::BTreeMap;

use hangar_team_crypto::notes::{KeyRing, VaultId};
use serde::{Deserialize, Serialize};

pub(super) const KNOWN_FILE: &str = "locked-vaults.json";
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
    /// The ids of that ring's keys, the writing one last.
    pub keys: Vec<String>,
    /// Whether the person let notes be written here; a vault opened by its code is read only.
    #[serde(default)]
    pub writable: bool,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

impl KnownVault {
    pub(super) fn new(code_slot: &str, ring: &KeyRing, writable: bool) -> Self {
        Self {
            code_slot: code_slot.to_owned(),
            keys: key_ids(ring),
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

pub(super) fn key_ids(ring: &KeyRing) -> Vec<String> {
    ring.ids().iter().map(|id| id.to_hex()).collect()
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    /// Whether `found` is not what is remembered yet.
    pub(super) fn is_news(&self, vault: &VaultId, id: &str, found: &SeenNote) -> bool {
        self.note(vault, id) != Some(found)
    }

    pub(super) fn set(&mut self, vault: &VaultId, id: &str, found: SeenNote) {
        self.vaults
            .entry(vault.to_hex())
            .or_default()
            .insert(id.to_owned(), found);
    }
}
