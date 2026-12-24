//! What opens the key ring of the locked notes (ADR 0053, "Keys"): the recovery code, whose slot
//! lies in `vault.json`, and on each computer a device slot (Windows Hello), which lies in Hangar
//! Note's data folder only.
//!
//! A device slot holds the ring sealed under 128 bits derived from a signature: the device's key
//! signs a message bound to the vault and the slot, the signature is verified, and HKDF turns it
//! into the key. That works only if the same message always gives the same signature, which holds
//! for RSASSA-PKCS1-v1_5 and is why the signature is verified as that at every use.
//!
//! Every call of [`DeviceUnlock::sign`] can open a prompt: only after a click of the person,
//! never at the start and never repeatedly.

use std::collections::HashSet;
use std::path::Path;

use data_encoding::HEXLOWER;
use hangar_team_crypto::notes::{
    self as crypto, KeyRing, NotesCryptoError, NotesRecoveryCode, VaultId,
};
use hangar_team_crypto::recovery::RecoveryError;
use hangar_team_crypto::{Entropy, EntropyError, OsEntropy};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2_for_hkdf::{Digest as _, Sha256};
use zeroize::{Zeroize as _, Zeroizing};

use super::datafile::DataFile;
use super::known::slot_hash;
use super::loan::{with_ring, RingAccess};
use super::steps::step;
use super::{LockedError, LockedStore, Opened};
use crate::sync_root::{in_sync_root, MARKER};

const SLOTS_FILE: &str = "lock-slots.json";
/// The only kind of device slot so far.
const KIND_HELLO: &str = "hello";
const LABEL_SIGN: &[u8] = b"hangar-note/locked/v1/hello-sign";
const LABEL_KEY: &[u8] = b"hangar-note/locked/v1/hello-key";
const RANDOM_LEN: usize = 32;
const SLOT_ID_LEN: usize = 16;
/// What the code type of the shared crate draws.
const CODE_LEN: usize = 16;
const CODE_GROUPS: usize = 8;

pub const WRONG_CODE: &str = "wrong-code";
pub const CODE_TYPO: &str = "code-typo";
pub const GROUPS_DIFFER: &str = "groups-differ";
pub const NO_SLOT: &str = "no-device-slot";
pub const SLOT_OUTDATED: &str = "device-slot-outdated";
pub const NOT_VERIFIED: &str = "device-not-verified";
pub const HARDWARE_UNCONFIRMED: &str = "device-hardware-unconfirmed";
pub const SYNCED_FOLDER: &str = "data-folder-synced";
pub const DEVICE_NOT_SET_UP: &str = "device-not-set-up";
pub const DEVICE_KEY_GONE: &str = "device-key-gone";
pub const DEVICE_CANCELLED: &str = "device-cancelled";
pub const DEVICE_FAILED: &str = "device-failed";

/// Whether the platform vouches that the key lies in hardware (a TPM). Without a check of the
/// certificates a hint, not a proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hardware {
    Confirmed,
    /// Every other answer: not "no TPM", but "not known". Whoever has the disk may be able to
    /// guess the PIN.
    Unconfirmed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DeviceError {
    #[error("the device's sign-in is not set up")]
    NotSetUp,
    /// The PIN was reset, or the Windows account is another one.
    #[error("the device no longer has the key")]
    KeyGone,
    #[error("cancelled")]
    Cancelled,
    #[error("the device's sign-in failed ({0})")]
    Failed(i32),
}

/// A key the platform keeps and uses only after asking the person. Windows Hello in the app, a
/// fake in the tests.
pub trait DeviceUnlock {
    /// Makes an RSA key of 2048 bits or more named `name`. Never replaces one. Returns its public
    /// key.
    fn create(&self, name: &str) -> Result<Vec<u8>, DeviceError>;
    /// Whether the platform vouches for the key's place; asks nobody.
    fn hardware(&self, name: &str) -> Hardware;
    /// Signs `message` with RSASSA-PKCS1-v1_5 and SHA-256 after asking the person.
    fn sign(&self, name: &str, message: &[u8]) -> Result<Zeroizing<Vec<u8>>, DeviceError>;
    /// Whether `signature` is `message`'s RSASSA-PKCS1-v1_5 signature with SHA-256 under
    /// `public_key`. Never accepts another padding: only this one is the same every time.
    fn verify(&self, public_key: &[u8], message: &[u8], signature: &[u8]) -> bool;
    /// Deletes the key. A failure is harmless: the key opens nothing without its slot.
    fn forget(&self, name: &str);
}

/// No variant carries a code, a key or a path.
#[derive(Debug, thiserror::Error)]
pub enum SlotError {
    #[error(transparent)]
    Notes(#[from] LockedError),
    #[error(transparent)]
    Device(#[from] DeviceError),
    #[error("the recovery code does not open these notes")]
    WrongCode,
    #[error("not a recovery code of locked notes, or mistyped")]
    CodeTypo,
    #[error("the typed groups are not those of the code")]
    GroupsDiffer,
    #[error("no device slot for these notes")]
    NoSlot,
    /// The slot belongs to an earlier `vault.json`: the code is needed once.
    #[error("the device slot does not belong to the confirmed code")]
    Outdated,
    #[error("the device's signature cannot be relied on")]
    NotVerified,
    #[error("the device does not confirm that it keeps the key in hardware")]
    HardwareUnconfirmed,
    #[error("the data folder is synced")]
    SyncedFolder,
}

impl SlotError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Notes(error) => error.code(),
            Self::Device(DeviceError::NotSetUp) => DEVICE_NOT_SET_UP,
            Self::Device(DeviceError::KeyGone) => DEVICE_KEY_GONE,
            Self::Device(DeviceError::Cancelled) => DEVICE_CANCELLED,
            Self::Device(DeviceError::Failed(_)) => DEVICE_FAILED,
            Self::WrongCode => WRONG_CODE,
            Self::CodeTypo => CODE_TYPO,
            Self::GroupsDiffer => GROUPS_DIFFER,
            Self::NoSlot => NO_SLOT,
            Self::Outdated => SLOT_OUTDATED,
            Self::NotVerified => NOT_VERIFIED,
            Self::HardwareUnconfirmed => HARDWARE_UNCONFIRMED,
            Self::SyncedFolder => SYNCED_FOLDER,
        }
    }
}

impl Serialize for SlotError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

fn random<const N: usize>() -> Result<[u8; N], SlotError> {
    let mut bytes = [0u8; N];
    OsEntropy
        .fill(&mut bytes)
        .map_err(|error| LockedError::Crypto(error.into()))?;
    Ok(bytes)
}

// ----- Recovery code -------------------------------------------------------------------------

/// A set-up: a ring and its code, both only in memory until [`Self::finish`].
pub struct NewVault {
    vault: VaultId,
    ring: KeyRing,
    code: NotesRecoveryCode,
    asked: [usize; 2],
    takes: Takes,
}

/// What a new vault may take the place of.
enum Takes {
    /// Nothing: refused while there is a home.
    FreePlace,
    /// The home the list named at the beginning; `None` if it named none or could not be read.
    PlaceOf(Option<String>),
}

impl std::fmt::Debug for NewVault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NewVault(..)")
    }
}

impl NewVault {
    /// The first vault of this computer.
    pub fn generate() -> Result<Self, SlotError> {
        Self::taking(Takes::FreePlace)
    }

    /// A vault that takes the place of the home once it is finished, whatever state that one is
    /// in: only when the person asked for it.
    pub fn instead_of_home(store: &LockedStore) -> Result<Self, SlotError> {
        Self::taking(Takes::PlaceOf(store.home_entry()?))
    }

    fn taking(takes: Takes) -> Result<Self, SlotError> {
        let failed = |error: EntropyError| LockedError::Crypto(error.into());
        let [first, step] = random::<2>()?;
        let first = usize::from(first) % CODE_GROUPS;
        let second = (first + 1 + usize::from(step) % (CODE_GROUPS - 1)) % CODE_GROUPS;
        Ok(Self {
            vault: VaultId::generate(&mut OsEntropy).map_err(failed)?,
            ring: KeyRing::generate(&mut OsEntropy).map_err(failed)?,
            code: NotesRecoveryCode::generate(&mut OsEntropy).map_err(failed)?,
            asked: [first.min(second), first.max(second)],
            takes,
        })
    }

    pub fn vault(&self) -> &VaultId {
        &self.vault
    }

    /// The code to save or write down, shown once.
    pub fn code(&self) -> Zeroizing<String> {
        self.code.reveal()
    }

    /// The two groups to type back, counted from 0.
    pub fn asked_groups(&self) -> [usize; 2] {
        self.asked
    }

    /// Creates the vault once the two groups are right. The code counts only after `vault.json`
    /// was read back from disk and opened with it. May be called again after an error.
    pub fn finish(
        &self,
        store: &LockedStore,
        projects: &HashSet<VaultId>,
        typed: [&str; 2],
    ) -> Result<KeyRing, SlotError> {
        let code = self.code.reveal();
        let groups: Vec<&str> = code.split(['-', ' ']).collect();
        let right = self.asked.iter().zip(typed).all(|(at, typed)| {
            groups
                .get(*at)
                .is_some_and(|group| *plain_group(group) == *plain_group(typed))
        });
        if !right {
            return Err(SlotError::GroupsDiffer);
        }
        // An earlier try got through, and only what came after it failed.
        let there = store.home_entry()? == Some(self.vault.to_hex());
        let (free, before) = match &self.takes {
            _ if there => (true, None),
            Takes::FreePlace => (store.home()?.is_none(), None),
            Takes::PlaceOf(home) => (store.home_entry()? == *home, home.as_deref()),
        };
        if !free {
            return Err(LockedError::Exists.into());
        }
        let slot = crypto::seal_code_slot(&self.ring, &self.vault, &self.code, &mut OsEntropy)
            .map_err(LockedError::Crypto)?;
        if !there {
            match store.make_vault(&self.vault, &slot) {
                // An earlier try of this very vault got this far.
                Ok(()) | Err(LockedError::Exists) => {}
                Err(error) => return Err(error.into()),
            }
        }
        let opened = store.confirm(&self.vault, projects, |slot| {
            let ring = open_slot(slot, &self.vault, &self.code)?;
            // Another ring under this code would be somebody else's file.
            if ring.contains_all(&self.ring) && self.ring.contains_all(&ring) {
                Ok(ring)
            } else {
                Err(SlotError::WrongCode)
            }
        })?;
        if opened.vault_file_changed {
            return Err(LockedError::AccessChanged.into());
        }
        if !there {
            store.take_home(&self.vault, before)?;
        }
        Ok(opened.ring)
    }
}

/// A typed group as the code's alphabet reads it (Crockford's base 32).
fn plain_group(text: &str) -> Zeroizing<String> {
    let plain = text.trim().chars().map(|c| match c.to_ascii_uppercase() {
        'O' => '0',
        'I' | 'L' => '1',
        other => other,
    });
    Zeroizing::new(plain.collect())
}

fn open_slot(slot: &str, vault: &VaultId, code: &NotesRecoveryCode) -> Result<KeyRing, SlotError> {
    crypto::open_code_slot(slot, vault, code).map_err(|error| match error {
        NotesCryptoError::NewerFormat(_) => LockedError::NewerFormat.into(),
        NotesCryptoError::Decrypt => SlotError::WrongCode,
        _ => LockedError::Damaged.into(),
    })
}

/// Opens a vault with a typed code, against the `vault.json` that is there now, and remembers
/// it: the way in on another computer and after a PIN reset. A `vault.json` that was changed is
/// answered from this computer's copy ([`LockedStore::confirm`]).
pub fn unlock_with_code(
    store: &LockedStore,
    vault: &VaultId,
    projects: &HashSet<VaultId>,
    typed: &str,
) -> Result<Opened, SlotError> {
    let code = NotesRecoveryCode::parse(typed).map_err(|error| match error {
        RecoveryError::Version(_) | RecoveryError::Format | RecoveryError::Checksum => {
            SlotError::CodeTypo
        }
    })?;
    store.confirm(vault, projects, |slot| open_slot(slot, vault, &code))
}

/// Whether the file with the code may lie at `path`: not beside what it opens and nowhere it
/// travels with it. Not in the notes folder, the data folder, a Git work tree or a synced folder.
pub fn code_file_allowed(notes_root: &Path, data_dir: &Path, path: &Path) -> bool {
    path.parent()
        .is_some_and(|parent| is_apart(&[notes_root, data_dir], parent))
        && crate::vault::code_path_allowed(notes_root, path)
}

/// Whether the folder `dir` lies in none of `roots` and is not synced; not if that is unknown.
pub(super) fn is_apart(roots: &[&Path], dir: &Path) -> bool {
    let Ok(real) = std::fs::canonicalize(dir) else {
        return false;
    };
    let inside = |root: &&Path| match std::fs::canonicalize(root) {
        Ok(root) => real.starts_with(root),
        // A root that is not there yet holds nothing.
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    };
    !roots.iter().any(inside) && !is_synced(&real)
}

/// Whether `dir` lies in a folder Hangar Drive syncs, itself included; also if that is unknown.
fn is_synced(dir: &Path) -> bool {
    in_sync_root(dir) || std::fs::symlink_metadata(dir.join(MARKER)).is_ok()
}

// ----- Device slots --------------------------------------------------------------------------

#[derive(Debug, Default, Serialize, Deserialize)]
struct SlotFile {
    #[serde(default)]
    slots: Vec<Slot>,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

/// One device slot. Nothing in it is secret: without the device's signature it opens nothing.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Slot {
    kind: String,
    /// 16 bytes in hex.
    id: String,
    vault: String,
    key_name: String,
    /// 32 bytes in hex, new for every slot: part of the signed message and the salt.
    random: String,
    public_key: String,
    hardware: Hardware,
    /// Which `vault.json` the ring came from ([`slot_hash`]).
    code_slot: String,
    /// The ring, sealed.
    ring: String,
    /// Written, but not opened once yet: counts for nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pending: bool,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

/// What the signed message and the derived key are bound to.
struct Binding<'a> {
    vault: &'a VaultId,
    slot_id: [u8; SLOT_ID_LEN],
    random: [u8; RANDOM_LEN],
}

impl Binding<'_> {
    /// `label || 0x00 || vault (16) || slot id (16)`
    fn labelled(&self, label: &[u8]) -> Result<Vec<u8>, SlotError> {
        // The id's bytes; `VaultId` gives them as hex only.
        let vault: [u8; 16] = hex_array(&self.vault.to_hex())?;
        Ok([label, &[0], &vault, &self.slot_id].concat())
    }

    /// The bytes the device signs: never bare random bytes, which another program could get
    /// signed as something else.
    fn message(&self) -> Result<Vec<u8>, SlotError> {
        let mut message = self.labelled(LABEL_SIGN)?;
        message.extend_from_slice(&self.random);
        Ok(message)
    }

    fn derive(
        &self,
        signature: &[u8],
        public_key: &[u8],
    ) -> Result<Zeroizing<[u8; CODE_LEN]>, SlotError> {
        let mut info = self.labelled(LABEL_KEY)?;
        info.extend_from_slice(&Sha256::digest(public_key));
        let mut key = Zeroizing::new([0u8; CODE_LEN]);
        // `new` would drop the pseudorandom key unwiped; with the slot's file it opens the ring.
        let (mut prk, hkdf) = Hkdf::<Sha256>::extract(Some(&self.random), signature);
        prk.as_mut_slice().zeroize();
        // Fails only beyond 255 blocks of output; a key left at zero must never seal anything.
        hkdf.expand(&info, &mut *key)
            .map_err(|_| LockedError::Damaged)?;
        Ok(key)
    }
}

/// Hands the derived bytes to the one function that makes a code of them, once. Not a source of
/// randomness: it must never reach [`crypto::seal_code_slot`], where the same bytes again would
/// be a repeated nonce.
struct DerivedOnce(Option<Zeroizing<[u8; CODE_LEN]>>);

impl Entropy for DerivedOnce {
    fn fill(&mut self, dest: &mut [u8]) -> Result<(), EntropyError> {
        let bytes = self.0.take().ok_or(EntropyError)?;
        if dest.len() != bytes.len() {
            return Err(EntropyError);
        }
        dest.copy_from_slice(bytes.as_ref());
        Ok(())
    }
}

/// The code type of the shared crate as the slot's key. Never shown, never typed.
fn inner_code(derived: Zeroizing<[u8; CODE_LEN]>) -> Result<NotesRecoveryCode, SlotError> {
    NotesRecoveryCode::generate(&mut DerivedOnce(Some(derived)))
        .map_err(|error| LockedError::Crypto(error.into()).into())
}

/// A key made for a slot that is not there yet. Hand it to [`DeviceSlots::add`] or
/// [`DeviceSlots::cancel`].
#[derive(Debug)]
#[must_use]
pub struct PendingSlot {
    vault: VaultId,
    slot_id: [u8; SLOT_ID_LEN],
    key_name: String,
    public_key: Vec<u8>,
    hardware: Hardware,
}

impl PendingSlot {
    /// [`Hardware::Unconfirmed`]: warn first, and do not preselect the device.
    pub fn hardware(&self) -> Hardware {
        self.hardware
    }
}

/// The device slots of this computer.
#[derive(Debug)]
pub struct DeviceSlots {
    file: DataFile<SlotFile>,
    synced: bool,
    /// Part of every key's name, so that a debug build never touches the real keys.
    build: &'static str,
}

impl DeviceSlots {
    pub fn new(data_dir: &Path) -> Self {
        let synced = crate::fsio::create_private_dir(data_dir).is_err() || is_synced(data_dir);
        Self {
            file: DataFile::new(data_dir.join(SLOTS_FILE), "list of device slots"),
            synced,
            build: if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            },
        }
    }

    /// Whether the vault has a slot here. A damaged file has none; the code still opens.
    pub fn has(&self, vault: &VaultId) -> bool {
        self.find(vault).is_ok()
    }

    fn find(&self, vault: &VaultId) -> Result<Slot, SlotError> {
        let hex = vault.to_hex();
        self.find_by(|slot| slot.vault == hex && !slot.pending)
    }

    fn find_by(&self, wanted: impl Fn(&Slot) -> bool) -> Result<Slot, SlotError> {
        let file = match self.file.load() {
            Ok(file) => file,
            Err(LockedError::Damaged) => return Err(SlotError::NoSlot),
            Err(error) => return Err(error.into()),
        };
        file.slots
            .into_iter()
            .rev()
            .find(|slot| slot.kind == KIND_HELLO && wanted(slot))
            .ok_or(SlotError::NoSlot)
    }

    /// Makes the device's key (a prompt). Refused in a synced data folder, where the slot would
    /// travel to other computers.
    pub fn prepare(
        &self,
        device: &dyn DeviceUnlock,
        vault: &VaultId,
    ) -> Result<PendingSlot, SlotError> {
        if self.synced {
            return Err(SlotError::SyncedFolder);
        }
        let slot_id = random()?;
        let key_name = format!(
            "hangar-note-locked-{}-{}-{}",
            self.build,
            vault.to_hex(),
            HEXLOWER.encode(&slot_id)
        );
        let public_key = device.create(&key_name)?;
        Ok(PendingSlot {
            vault: *vault,
            slot_id,
            hardware: device.hardware(&key_name),
            key_name,
            public_key,
        })
    }

    pub fn cancel(&self, device: &dyn DeviceUnlock, pending: PendingSlot) {
        device.forget(&pending.key_name);
    }

    /// Seals the ring under the device's signature (a prompt), reads the slot back and opens it
    /// before it replaces an earlier one. `accept_unconfirmed` is the person's yes after the
    /// warning. After an error there is no new slot and no new key.
    pub fn add(
        &self,
        store: &LockedStore,
        device: &dyn DeviceUnlock,
        keys: &dyn RingAccess,
        pending: PendingSlot,
        accept_unconfirmed: bool,
    ) -> Result<(), SlotError> {
        let result = self.add_slot(store, device, keys, &pending, accept_unconfirmed);
        match &result {
            Ok(replaced) => replaced.iter().for_each(|name| device.forget(name)),
            Err(_) => device.forget(&pending.key_name),
        }
        result.map(drop)
    }

    /// Returns the key names of the slots it replaced.
    fn add_slot(
        &self,
        store: &LockedStore,
        device: &dyn DeviceUnlock,
        keys: &dyn RingAccess,
        pending: &PendingSlot,
        accept_unconfirmed: bool,
    ) -> Result<Vec<String>, SlotError> {
        if pending.hardware == Hardware::Unconfirmed && !accept_unconfirmed {
            return Err(SlotError::HardwareUnconfirmed);
        }
        if !store.has_confirmed_ring(&pending.vault, keys)? {
            return Err(LockedError::AccessChanged.into());
        }
        let code_slot = store
            .confirmed_slot(&pending.vault)?
            .ok_or(LockedError::AccessChanged)?;
        let binding = Binding {
            vault: &pending.vault,
            slot_id: pending.slot_id,
            random: random()?,
        };
        let code = signed_code(device, &pending.key_name, &pending.public_key, &binding)?;
        // The nonce always comes from the system, never from `DerivedOnce`.
        let sealed = with_ring(keys, |ring| {
            crypto::seal_code_slot(ring, &pending.vault, &code, &mut OsEntropy)
        })?
        .map_err(LockedError::Crypto)?;
        let hex = pending.vault.to_hex();
        let slot = Slot {
            kind: KIND_HELLO.to_owned(),
            id: HEXLOWER.encode(&pending.slot_id),
            vault: hex.clone(),
            key_name: pending.key_name.clone(),
            random: HEXLOWER.encode(&binding.random),
            public_key: HEXLOWER.encode(&pending.public_key),
            hardware: pending.hardware,
            code_slot: slot_hash(&code_slot),
            ring: sealed,
            pending: true,
            rest: serde_json::Map::new(),
        };
        self.file.change(|file| {
            file.slots.push(slot);
            Ok(())
        })?;
        step("slot-check", self.file.path())?;
        let own = |slot: &Slot| slot.key_name == pending.key_name;
        let read = self
            .find_by(own)
            .and_then(|slot| open_slot(&slot.ring, &pending.vault, &code));
        // An error here means locked meanwhile: not compared, so not tried, and the slot goes.
        let compared = read.map_or(Ok(false), |read| {
            with_ring(keys, |ring| {
                read.contains_all(ring) && ring.contains_all(&read)
            })
        });
        let opens = matches!(compared, Ok(true));
        // The new slot replaces the earlier ones only once it was tried; until this is written
        // it is pending, and they still count.
        let removed: Vec<String> = self.file.change(|file| {
            let (mut keep, go): (Vec<Slot>, Vec<Slot>) = std::mem::take(&mut file.slots)
                .into_iter()
                .partition(|slot| {
                    slot.kind != KIND_HELLO || slot.vault != hex || own(slot) == opens
                });
            for slot in keep.iter_mut().filter(|slot| own(slot)) {
                slot.pending = false;
            }
            file.slots = keep;
            Ok(go.into_iter().map(|slot| slot.key_name).collect())
        })?;
        if compared? {
            Ok(removed)
        } else {
            Err(SlotError::NotVerified)
        }
    }

    /// Opens the ring with the device (a prompt). [`DeviceError::KeyGone`],
    /// [`SlotError::Outdated`] and [`SlotError::NotVerified`] mean: ask for the code, then make a
    /// new slot.
    pub fn unlock(
        &self,
        store: &LockedStore,
        device: &dyn DeviceUnlock,
        vault: &VaultId,
    ) -> Result<KeyRing, SlotError> {
        let slot = self.find(vault)?;
        let confirmed = store.confirmed_slot(vault)?;
        if confirmed.as_deref().map(slot_hash).as_ref() != Some(&slot.code_slot) {
            // Asked before the prompt: a confirmation would be for nothing.
            return Err(SlotError::Outdated);
        }
        let binding = Binding {
            vault,
            slot_id: hex_array(&slot.id)?,
            random: hex_array(&slot.random)?,
        };
        let public_key = HEXLOWER
            .decode(slot.public_key.as_bytes())
            .map_err(|_| LockedError::Damaged)?;
        let code = signed_code(device, &slot.key_name, &public_key, &binding)?;
        let ring = open_slot(&slot.ring, vault, &code).map_err(|error| match error {
            // An exchanged slot, vault or public key; not the person's code.
            SlotError::WrongCode => SlotError::NotVerified,
            other => other,
        })?;
        if store.is_confirmed_ring(vault, &ring)? {
            Ok(ring)
        } else {
            Err(SlotError::Outdated)
        }
    }

    /// Removes the vault's slots and their keys.
    pub fn remove(&self, device: &dyn DeviceUnlock, vault: &VaultId) -> Result<(), SlotError> {
        let hex = vault.to_hex();
        let removed: Vec<String> = self.file.change(|file| {
            let (go, keep): (Vec<Slot>, Vec<Slot>) = std::mem::take(&mut file.slots)
                .into_iter()
                .partition(|slot| slot.kind == KIND_HELLO && slot.vault == hex);
            file.slots = keep;
            Ok(go.into_iter().map(|slot| slot.key_name).collect())
        })?;
        removed.iter().for_each(|name| device.forget(name));
        Ok(())
    }
}

/// Lets the device sign, verifies the signature and derives the slot's key from it.
fn signed_code(
    device: &dyn DeviceUnlock,
    key_name: &str,
    public_key: &[u8],
    binding: &Binding<'_>,
) -> Result<NotesRecoveryCode, SlotError> {
    let message = binding.message()?;
    let signature = device.sign(key_name, &message)?;
    if !device.verify(public_key, &message, &signature) {
        return Err(SlotError::NotVerified);
    }
    inner_code(binding.derive(&signature, public_key)?)
}

fn hex_array<const N: usize>(text: &str) -> Result<[u8; N], SlotError> {
    HEXLOWER
        .decode(text.as_bytes())
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| LockedError::Damaged.into())
}

#[cfg(test)]
impl DeviceSlots {
    pub(super) fn synced(mut self) -> Self {
        self.synced = true;
        self
    }
}

#[cfg(test)]
pub(super) mod probe {
    //! The inner parts, for the fixed vectors.
    use super::*;

    pub fn message(vault: &VaultId, slot_id: [u8; 16], random: [u8; 32]) -> Vec<u8> {
        Binding {
            vault,
            slot_id,
            random,
        }
        .message()
        .unwrap()
    }

    pub fn derive(
        vault: &VaultId,
        slot_id: [u8; 16],
        random: [u8; 32],
        signature: &[u8],
        public_key: &[u8],
    ) -> [u8; 16] {
        *Binding {
            vault,
            slot_id,
            random,
        }
        .derive(signature, public_key)
        .unwrap()
    }

    /// The code the derived bytes become, and what a second or a longer draw gives.
    pub fn inner(derived: [u8; 16]) -> String {
        inner_code(Zeroizing::new(derived))
            .unwrap()
            .reveal()
            .to_string()
    }

    pub fn draws(lengths: &[usize]) -> Vec<bool> {
        let mut once = DerivedOnce(Some(Zeroizing::new([7; 16])));
        lengths
            .iter()
            .map(|len| once.fill(&mut vec![0; *len]).is_ok())
            .collect()
    }
}
