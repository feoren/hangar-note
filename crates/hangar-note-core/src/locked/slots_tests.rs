use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use hangar_team_crypto::notes::{KeyRing, NotesRecoveryCode, VaultId};
use hangar_team_crypto::OsEntropy;
use sha2_for_hkdf::{Digest as _, Sha256};
use zeroize::Zeroizing;

use super::slots::{code_file_allowed, is_apart, probe, unlock_with_code};
use super::tests::{confirm, slot, snapshot, Setup};
use super::*;
use crate::test_support::TempDir;
use crate::vault::format::{vault_json, Vault, VaultMode};

/// A device whose signatures are a hash of a secret per key and the message: the same every time,
/// as with PKCS1-v1_5. Says how often it asked the person.
#[derive(Default)]
struct FakeDevice {
    keys: RefCell<BTreeMap<String, Vec<u8>>>,
    made: Cell<u8>,
    prompts: Cell<u32>,
    unconfirmed: bool,
    cancel: Cell<bool>,
    /// Signs differently each time, as with PSS.
    changing: Cell<bool>,
}

impl FakeDevice {
    fn public(secret: &[u8]) -> Vec<u8> {
        Sha256::digest([b"public", secret].concat()).to_vec()
    }

    fn signature(secret: &[u8], message: &[u8]) -> Vec<u8> {
        Sha256::digest([b"sign", secret, message].concat()).repeat(8)
    }

    fn names(&self) -> Vec<String> {
        self.keys.borrow().keys().cloned().collect()
    }
}

impl DeviceUnlock for FakeDevice {
    fn create(&self, name: &str) -> Result<Vec<u8>, DeviceError> {
        self.prompts.set(self.prompts.get() + 1);
        if self.cancel.get() {
            return Err(DeviceError::Cancelled);
        }
        let mut keys = self.keys.borrow_mut();
        if keys.contains_key(name) {
            return Err(DeviceError::Failed(1));
        }
        self.made.set(self.made.get() + 1);
        let secret = vec![self.made.get(); 32];
        let public = Self::public(&secret);
        keys.insert(name.to_owned(), secret);
        Ok(public)
    }

    fn hardware(&self, _name: &str) -> Hardware {
        if self.unconfirmed {
            Hardware::Unconfirmed
        } else {
            Hardware::Confirmed
        }
    }

    fn sign(&self, name: &str, message: &[u8]) -> Result<Zeroizing<Vec<u8>>, DeviceError> {
        let keys = self.keys.borrow();
        let secret = keys.get(name).ok_or(DeviceError::KeyGone)?;
        self.prompts.set(self.prompts.get() + 1);
        if self.cancel.get() {
            return Err(DeviceError::Cancelled);
        }
        let mut signature = Self::signature(secret, message);
        if self.changing.get() {
            signature[0] ^= u8::try_from(self.prompts.get()).unwrap();
        }
        Ok(Zeroizing::new(signature))
    }

    fn verify(&self, public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
        self.keys.borrow().values().any(|secret| {
            Self::public(secret) == public_key && Self::signature(secret, message) == signature
        })
    }

    fn forget(&self, name: &str) {
        self.keys.borrow_mut().remove(name);
    }
}

fn data_dir(s: &Setup) -> PathBuf {
    s.dir.path().join("data")
}

fn slots_file(s: &Setup) -> PathBuf {
    data_dir(s).join("lock-slots.json")
}

fn same(a: &KeyRing, b: &KeyRing) -> bool {
    a.contains_all(b) && b.contains_all(a)
}

fn add(s: &Setup, slots: &DeviceSlots, device: &FakeDevice) -> Result<(), SlotError> {
    let pending = slots.prepare(device, &s.vault)?;
    slots.add(&s.store, device, &s.ring, pending, false)
}

/// A setup with one working device slot.
fn with_slot(name: &str) -> (Setup, DeviceSlots, FakeDevice) {
    let s = Setup::new(name);
    let slots = DeviceSlots::new(&data_dir(&s));
    let device = FakeDevice::default();
    add(&s, &slots, &device).unwrap();
    (s, slots, device)
}

fn write_vault_json(s: &Setup, code_slot: String) {
    let text = vault_json(&Vault {
        vault: s.vault,
        mode: VaultMode::Solo { code_slot },
    });
    fs::write(s.folder().join("vault.json"), text).unwrap();
}

/// Changes the only slot in the file as JSON.
fn edit_slot(s: &Setup, key: &str, value: &str) {
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(slots_file(s)).unwrap()).unwrap();
    assert!(json["slots"][0][key].is_string(), "{key}");
    json["slots"][0][key] = value.into();
    fs::write(slots_file(s), serde_json::to_vec(&json).unwrap()).unwrap();
}

// ----- Fixed vectors, computed apart from this code with Python's hmac and hashlib --------------

fn counting<const N: usize>(from: u8) -> [u8; N] {
    std::array::from_fn(|at| from + u8::try_from(at).unwrap())
}

#[test]
fn the_signed_message_is_fixed() {
    let vault = VaultId::from_hex("202122232425262728292a2b2c2d2e2f").unwrap();
    let message = probe::message(&vault, counting(0x40), counting(0x60));
    let mut expected = b"hangar-note/locked/v1/hello-sign\0".to_vec();
    expected.extend(0x20..0x30);
    expected.extend(0x40..0x50);
    expected.extend(0x60..0x80);
    assert_eq!(message, expected);
    assert_eq!(
        crate::notes::content_version(&message),
        "45277d85126dd6b570974ad8f08d6178b54b1bea4ecceb75ea15b1dd73bc8704"
    );
}

#[test]
fn the_derived_key_is_fixed_and_bound_to_every_part() {
    let vault = VaultId::from_hex("202122232425262728292a2b2c2d2e2f").unwrap();
    let signature: Vec<u8> = (0..256u32)
        .map(|at| u8::try_from((at * 7 + 3) % 256).unwrap())
        .collect();
    let public: [u8; 64] = counting(0);
    let (id, random) = (counting(0x40), counting(0x60));
    let key = probe::derive(&vault, id, random, &signature, &public);
    assert_eq!(
        data_encoding::HEXLOWER.encode(&key),
        "3a2f09675fe0e47760b9ea354e660145"
    );
    let other = VaultId::from_hex("202122232425262728292a2b2c2d2e30").unwrap();
    for changed in [
        probe::derive(&other, id, random, &signature, &public),
        probe::derive(&vault, counting(0x41), random, &signature, &public),
        probe::derive(&vault, id, counting(0x61), &signature, &public),
        probe::derive(&vault, id, random, &signature[1..], &public),
        probe::derive(&vault, id, random, &signature, &public[1..]),
    ] {
        assert_ne!(changed, key);
    }
}

#[test]
fn the_derived_bytes_are_handed_over_once_and_whole() {
    assert_eq!(probe::draws(&[16, 16]), [true, false]);
    for len in [0, 15, 17, 24, 32] {
        assert_eq!(probe::draws(&[len, 16]), [false, false]);
    }
    assert_eq!(probe::inner([7; 16]), probe::inner([7; 16]));
    assert_ne!(probe::inner([7; 16]), probe::inner([8; 16]));
}

// ----- Recovery code -------------------------------------------------------------------------

struct Fresh {
    dir: TempDir,
    store: LockedStore,
    writable: Arc<AtomicBool>,
}

fn fresh(name: &str) -> Fresh {
    let dir = TempDir::new(name);
    let writable = Arc::new(AtomicBool::new(true));
    let store = LockedStore::new(
        &dir.path().join("notes"),
        &dir.path().join("data"),
        writable.clone(),
    );
    Fresh {
        dir,
        store,
        writable,
    }
}

/// The groups the set-up asks for.
fn groups(new: &NewVault) -> [String; 2] {
    let code = new.code();
    let all: Vec<&str> = code.split('-').collect();
    assert_eq!(all.len(), 8);
    new.asked_groups().map(|at| all[at].to_owned())
}

#[test]
fn the_vault_is_there_only_after_the_groups_and_opens_with_the_code() {
    let f = fresh("slots-new");
    let new = NewVault::generate().unwrap();
    let [first, second] = groups(&new);
    let none = HashSet::new();
    assert!(new.asked_groups()[0] < new.asked_groups()[1]);
    for typed in [["", ""], [first.as_str(), ""], ["", second.as_str()]] {
        let error = new.finish(&f.store, &none, typed).unwrap_err();
        assert_eq!(error.code(), "groups-differ");
        assert!(f.store.vaults().unwrap().is_empty());
    }
    let typed = [
        format!(" {} ", first.to_lowercase()),
        second.replace('0', "o").replace('1', "l"),
    ];
    // No disk: nothing is there, and the same code can be tried again.
    f.writable.store(false, Ordering::SeqCst);
    assert!(new.finish(&f.store, &none, [&typed[0], &typed[1]]).is_err());
    assert_eq!(f.store.home().unwrap(), None);
    f.writable.store(true, Ordering::SeqCst);
    let ring = new.finish(&f.store, &none, [&typed[0], &typed[1]]).unwrap();
    assert_eq!(f.store.home().unwrap(), Some(*new.vault()));

    // Another computer: the same notes folder, nothing remembered.
    let other = LockedStore::new(
        &f.dir.path().join("notes"),
        &f.dir.path().join("other"),
        f.writable.clone(),
    );
    let code = new.code();
    let opened = unlock_with_code(&other, new.vault(), &none, &code.to_lowercase()).unwrap();
    assert!(same(&opened, &ring));
    assert!(other.is_confirmed_ring(new.vault(), &ring).unwrap());
    // Opening is not yet the yes to writing.
    assert_eq!(other.home().unwrap(), None);
}

#[test]
fn a_set_up_that_stopped_after_vault_json_can_be_finished() {
    let f = fresh("slots-new-again");
    let new = NewVault::generate().unwrap();
    let [first, second] = groups(&new);
    // The list of vaults cannot be written: a folder has its name.
    let list = f.dir.path().join("data").join("locked-vaults.json");
    let slot_file = f
        .dir
        .path()
        .join("notes")
        .join(LOCKED_DIR)
        .join(new.vault().to_hex())
        .join("vault.json");
    let blocker = f.dir.path().join("data").join(".locked-vaults.json.lock");
    fs::create_dir_all(&blocker).unwrap();
    assert!(new
        .finish(&f.store, &HashSet::new(), [&first, &second])
        .is_err());
    assert!(slot_file.is_file() && !list.exists());
    fs::remove_dir(&blocker).unwrap();
    new.finish(&f.store, &HashSet::new(), [&first, &second])
        .unwrap();
    assert_eq!(f.store.home().unwrap(), Some(*new.vault()));
}

#[test]
fn a_second_vault_is_not_set_up() {
    let s = Setup::new("slots-second");
    let new = NewVault::generate().unwrap();
    let [first, second] = groups(&new);
    let error = new
        .finish(&s.store, &HashSet::new(), [&first, &second])
        .unwrap_err();
    assert!(matches!(error, SlotError::Notes(LockedError::Exists)));
    assert_eq!(s.store.vaults().unwrap().len(), 1);
}

#[test]
fn wrong_and_mistyped_codes_open_and_change_nothing() {
    let s = Setup::new("slots-wrong");
    let before = snapshot(s.dir.path());
    let other = NotesRecoveryCode::generate(&mut OsEntropy)
        .unwrap()
        .reveal();
    let none = HashSet::new();
    let error = |typed: &str| {
        unlock_with_code(&s.store, &s.vault, &none, typed)
            .unwrap_err()
            .code()
    };
    assert_eq!(error(&other), "wrong-code");
    for typed in ["", "0000", &other[1..]] {
        assert_eq!(error(typed), "code-typo");
    }
    let projects = HashSet::from([s.vault]);
    assert!(matches!(
        unlock_with_code(&s.store, &s.vault, &projects, &other),
        Err(SlotError::Notes(LockedError::Foreign))
    ));
    assert_eq!(snapshot(s.dir.path()), before);
}

#[test]
fn the_code_file_stays_away_from_what_it_opens() {
    let dir = TempDir::new("slots-code-file");
    let at = |name: &str| {
        let folder = dir.path().join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    };
    let (notes, data) = (at("notes"), at("data"));
    let apart = |folder: PathBuf| is_apart(&[&notes, &data], &folder);
    assert!(!apart(at("notes")) && !apart(at("notes/sub")));
    assert!(!apart(at("data")));
    assert!(!apart(dir.path().join("missing")));
    at("synced/.hangar-drive");
    assert!(!apart(at("synced")) && !apart(at("synced/sub")));
    let elsewhere = at("notes-of-mine");
    assert!(apart(elsewhere.clone()));
    let gone = dir.path().join("gone");
    assert!(is_apart(&[&gone], &elsewhere));
    // Every test folder lies in this repository's work tree, where no code may be saved.
    let file = elsewhere.join("code.txt");
    assert!(!code_file_allowed(&notes, &data, &file));
}

// ----- Device slots --------------------------------------------------------------------------

#[test]
fn the_device_opens_the_ring_and_the_file_says_nothing() {
    let (s, slots, device) = with_slot("slots-device");
    assert!(slots.has(&s.vault));
    let prompts = device.prompts.get();
    // As after a start of the app.
    let slots = DeviceSlots::new(&data_dir(&s));
    let ring = slots.unlock(&s.store, &device, &s.vault).unwrap();
    assert!(same(&ring, &s.ring));
    assert_eq!(device.prompts.get(), prompts + 1);

    let text = fs::read_to_string(slots_file(&s)).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let slot = &json["slots"][0];
    let key = &device.names()[0];
    assert_eq!(slot["keyName"], key.as_str());
    assert!(key.starts_with("hangar-note-locked-debug-"));
    assert!(key.contains(&s.vault.to_hex()) && key.ends_with(slot["id"].as_str().unwrap()));
    // Neither the signature nor the code made from it is stored.
    let array = |name: &str| {
        data_encoding::HEXLOWER
            .decode(slot[name].as_str().unwrap().as_bytes())
            .unwrap()
    };
    let (id, random) = (array("id").try_into().unwrap(), array("random"));
    let random = random.try_into().unwrap();
    let message = probe::message(&s.vault, id, random);
    let signature = device.sign(key, &message).unwrap();
    let derived = probe::derive(&s.vault, id, random, &signature, &array("publicKey"));
    let inner = probe::inner(derived);
    assert!(!text.contains(&data_encoding::HEXLOWER.encode(&signature)));
    assert!(!text.contains(&data_encoding::HEXLOWER.encode(&derived)) && !text.contains(&inner));
    // The inner code is no recovery code.
    assert!(matches!(
        unlock_with_code(&s.store, &s.vault, &HashSet::new(), &inner),
        Err(SlotError::WrongCode)
    ));
}

#[test]
fn a_new_slot_replaces_the_old_one_and_its_key() {
    let (s, slots, device) = with_slot("slots-again");
    let first: serde_json::Value =
        serde_json::from_slice(&fs::read(slots_file(&s)).unwrap()).unwrap();
    add(&s, &slots, &device).unwrap();
    let second: serde_json::Value =
        serde_json::from_slice(&fs::read(slots_file(&s)).unwrap()).unwrap();
    assert_eq!(second["slots"].as_array().unwrap().len(), 1);
    for part in ["id", "random", "keyName", "ring"] {
        assert_ne!(first["slots"][0][part], second["slots"][0][part]);
    }
    assert_eq!(
        device.names(),
        [second["slots"][0]["keyName"].as_str().unwrap()]
    );
    slots.unlock(&s.store, &device, &s.vault).unwrap();

    slots.remove(&device, &s.vault).unwrap();
    assert!(!slots.has(&s.vault) && device.names().is_empty());
    assert!(matches!(
        slots.unlock(&s.store, &device, &s.vault),
        Err(SlotError::NoSlot)
    ));
}

#[test]
fn a_failed_new_slot_leaves_the_old_one() {
    let (s, slots, device) = with_slot("slots-keep");
    let before = fs::read(slots_file(&s)).unwrap();
    let pending = slots.prepare(&device, &s.vault).unwrap();
    device.cancel.set(true);
    let error = slots
        .add(&s.store, &device, &s.ring, pending, false)
        .unwrap_err();
    assert_eq!(error.code(), "device-cancelled");
    device.cancel.set(false);
    let pending = slots.prepare(&device, &s.vault).unwrap();
    slots.cancel(&device, pending);
    // Another ring than the confirmed one never gets a slot.
    let stranger = KeyRing::generate(&mut OsEntropy).unwrap();
    let pending = slots.prepare(&device, &s.vault).unwrap();
    assert!(matches!(
        slots.add(&s.store, &device, &stranger, pending, false),
        Err(SlotError::Notes(LockedError::AccessChanged))
    ));
    assert_eq!(fs::read(slots_file(&s)).unwrap(), before);
    assert_eq!(device.names().len(), 1);
    slots.unlock(&s.store, &device, &s.vault).unwrap();
}

#[test]
fn a_signature_that_changes_is_refused_at_set_up_and_at_every_unlock() {
    let s = Setup::new("slots-pss");
    let slots = DeviceSlots::new(&data_dir(&s));
    let device = FakeDevice::default();
    device.changing.set(true);
    assert!(matches!(
        add(&s, &slots, &device),
        Err(SlotError::NotVerified)
    ));
    assert!(!slots.has(&s.vault) && device.names().is_empty());
    device.changing.set(false);
    add(&s, &slots, &device).unwrap();
    device.changing.set(true);
    assert!(matches!(
        slots.unlock(&s.store, &device, &s.vault),
        Err(SlotError::NotVerified)
    ));
}

#[test]
fn unconfirmed_hardware_needs_a_yes() {
    let s = Setup::new("slots-no-tpm");
    let slots = DeviceSlots::new(&data_dir(&s));
    let device = FakeDevice {
        unconfirmed: true,
        ..FakeDevice::default()
    };
    let pending = slots.prepare(&device, &s.vault).unwrap();
    assert_eq!(pending.hardware(), Hardware::Unconfirmed);
    let error = slots
        .add(&s.store, &device, &s.ring, pending, false)
        .unwrap_err();
    assert_eq!(error.code(), "device-hardware-unconfirmed");
    assert!(!slots.has(&s.vault) && device.names().is_empty());
    let pending = slots.prepare(&device, &s.vault).unwrap();
    slots
        .add(&s.store, &device, &s.ring, pending, true)
        .unwrap();
    let text = fs::read_to_string(slots_file(&s)).unwrap();
    assert!(text.contains(r#""hardware":"unconfirmed""#));
}

#[test]
fn a_synced_data_folder_gets_no_slot() {
    let s = Setup::new("slots-synced");
    let device = FakeDevice::default();
    let slots = DeviceSlots::new(&data_dir(&s)).synced();
    assert!(matches!(
        slots.prepare(&device, &s.vault),
        Err(SlotError::SyncedFolder)
    ));
    fs::create_dir(data_dir(&s).join(".hangar-drive")).unwrap();
    let slots = DeviceSlots::new(&data_dir(&s));
    assert!(slots.prepare(&device, &s.vault).is_err());
    assert_eq!(device.prompts.get(), 0);
}

#[test]
fn a_gone_key_and_a_cancelled_prompt_say_so() {
    let (s, slots, device) = with_slot("slots-gone");
    device.cancel.set(true);
    let error = slots.unlock(&s.store, &device, &s.vault).unwrap_err();
    assert_eq!(error.code(), "device-cancelled");
    device.cancel.set(false);
    // As after a PIN reset.
    device.forget(&device.names()[0]);
    let error = slots.unlock(&s.store, &device, &s.vault).unwrap_err();
    assert_eq!(error.code(), "device-key-gone");
}

#[test]
fn an_exchanged_part_of_the_slot_does_not_open() {
    let (s, slots, device) = with_slot("slots-exchanged");
    let whole = fs::read(slots_file(&s)).unwrap();
    // A key of somebody else on this device, and its public key.
    let other = device.create("other").unwrap();
    let other = data_encoding::HEXLOWER.encode(&other);
    for (part, value) in [
        ("id", "00".repeat(16)),
        ("random", "00".repeat(32)),
        ("publicKey", other),
        ("keyName", "other".to_owned()),
        // A ring somebody sealed under a code of their own.
        ("ring", slot(&s.ring, &s.vault)),
    ] {
        edit_slot(&s, part, &value);
        let error = slots.unlock(&s.store, &device, &s.vault).unwrap_err();
        assert!(matches!(error, SlotError::NotVerified), "{part}: {error:?}");
        fs::write(slots_file(&s), &whole).unwrap();
    }
    for part in ["id", "random", "publicKey", "ring"] {
        edit_slot(&s, part, "zz");
        assert!(slots.unlock(&s.store, &device, &s.vault).is_err());
        fs::write(slots_file(&s), &whole).unwrap();
    }
    slots.unlock(&s.store, &device, &s.vault).unwrap();
}

#[test]
fn a_damaged_file_has_no_slot_and_a_new_one_sets_it_aside() {
    let (s, slots, device) = with_slot("slots-damaged");
    fs::write(slots_file(&s), b"{").unwrap();
    assert!(!slots.has(&s.vault));
    assert!(matches!(
        slots.unlock(&s.store, &device, &s.vault),
        Err(SlotError::NoSlot)
    ));
    add(&s, &slots, &device).unwrap();
    slots.unlock(&s.store, &device, &s.vault).unwrap();
    let aside = fs::read_dir(data_dir(&s))
        .unwrap()
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("lock-slots.json.broken-")
        })
        .count();
    assert_eq!(aside, 1);
}

#[test]
fn after_a_changed_vault_json_the_code_is_needed_once() {
    let (s, slots, device) = with_slot("slots-changed");
    let own = fs::read(s.folder().join("vault.json")).unwrap();

    // Exchanged on disk but not confirmed: the device still opens what was confirmed, and
    // nothing is written.
    let foreign = KeyRing::generate(&mut OsEntropy).unwrap();
    write_vault_json(&s, slot(&foreign, &s.vault));
    let ring = slots.unlock(&s.store, &device, &s.vault).unwrap();
    assert!(same(&ring, &s.ring));
    assert!(matches!(s.store.home(), Err(LockedError::AccessChanged)));

    // Confirmed with its code: the old slot no longer counts, and nobody is asked for nothing.
    for ring in [&foreign, &s.ring] {
        write_vault_json(&s, slot(ring, &s.vault));
        confirm(&s.store, &s.vault, ring).unwrap();
        let prompts = device.prompts.get();
        let error = slots.unlock(&s.store, &device, &s.vault).unwrap_err();
        assert_eq!(error.code(), "device-slot-outdated");
        assert_eq!(device.prompts.get(), prompts);
    }
    add(&s, &slots, &device).unwrap();
    slots.unlock(&s.store, &device, &s.vault).unwrap();

    // The first vault.json again, confirmed: the slot of the second does not fit it.
    fs::write(s.folder().join("vault.json"), own).unwrap();
    confirm(&s.store, &s.vault, &s.ring).unwrap();
    assert!(matches!(
        slots.unlock(&s.store, &device, &s.vault),
        Err(SlotError::Outdated)
    ));
}

#[test]
fn an_unknown_vault_has_no_slot_and_gets_none() {
    let (s, slots, device) = with_slot("slots-unknown");
    let other = VaultId::generate(&mut OsEntropy).unwrap();
    assert!(!slots.has(&other));
    let pending = slots.prepare(&device, &other).unwrap();
    assert!(slots
        .add(&s.store, &device, &s.ring, pending, false)
        .is_err());
    assert!(!slots.has(&other) && slots.has(&s.vault));
    assert_eq!(device.names().len(), 1);
}

#[test]
fn errors_and_debug_hide_codes() {
    let new = NewVault::generate().unwrap();
    let shown = format!("{new:?}");
    assert_eq!(shown, "NewVault(..)");
    let error = SlotError::from(DeviceError::KeyGone);
    assert_eq!(
        serde_json::to_string(&error).unwrap(),
        r#""device-key-gone""#
    );
}
