use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use hangar_team_crypto::notes::{
    seal_code_slot, seal_note, KeyRing, NotesRecoveryCode, VaultId, MAX_FILE_LEN,
};
use hangar_team_crypto::OsEntropy;
use serde_json::json;
use zeroize::Zeroizing;

use super::format::{decode, encode};
use super::known::{writing_print, Known};
use super::loan::Fleeting;
use super::steps::with_hook;
use super::store::scope_of;
use super::*;
use crate::categories::CategoryStore;
use crate::color::NoteColor;
use crate::history::HistoryStore;
use crate::meta::{MetaStore, MetaWrites};
use crate::notes::{NoteFolder, NotesStore, MAX_NOTE_BYTES};
use crate::service::NotesService;
use crate::test_support::{make_dir_link, make_file_link, own_stores, TempDir};
use crate::vault::format::{vault_json, Vault, VaultMode};

const TITLE: &str = "Marker-Title-7f3a";
pub(super) const BODY: &str = "# Heading\n\nmarker-body-91c4\n";
pub(super) const ID: &str = "0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d";
pub(super) const UNTITLED: &str = "Untitled";
pub(super) const NAMES: CopyNames<'static> = CopyNames {
    label: "Conflict",
    untitled: UNTITLED,
};

pub(super) struct Setup {
    pub(super) dir: TempDir,
    pub(super) ring: KeyRing,
    pub(super) vault: VaultId,
    pub(super) writable: Arc<AtomicBool>,
    history: Arc<HistoryStore>,
    pub(super) store: LockedStore,
}

impl Setup {
    pub(super) fn new(name: &str) -> Self {
        let dir = TempDir::new(name);
        let ring = KeyRing::generate(&mut OsEntropy).unwrap();
        let vault = VaultId::generate(&mut OsEntropy).unwrap();
        let writable = Arc::new(AtomicBool::new(true));
        let history = Arc::new(HistoryStore::open(&dir.path().join("data").join("history")));
        let store = LockedStore::new(
            &dir.path().join("notes"),
            &dir.path().join("data"),
            writable.clone(),
        )
        .with_history(history.clone())
        .with_lock_wait(Duration::from_millis(50));
        store.create_vault(&vault, &slot(&ring, &vault)).unwrap();
        confirm(&store, &vault, &ring).unwrap();
        store.allow_writing(&vault).unwrap();
        Self {
            dir,
            ring,
            vault,
            writable,
            history,
            store,
        }
    }

    pub(super) fn folder(&self) -> PathBuf {
        self.dir
            .path()
            .join("notes")
            .join(LOCKED_DIR)
            .join(self.vault.to_hex())
    }

    fn file(&self, id: &str) -> PathBuf {
        self.folder().join(format!("{id}.note"))
    }

    pub(super) fn rescue_folder(&self) -> PathBuf {
        self.dir
            .path()
            .join("data")
            .join(RESCUE_DIR)
            .join(self.vault.to_hex())
    }

    pub(super) fn create(&self) -> String {
        self.store
            .create(&self.ring, &self.vault, ID, &plain())
            .map(|(id, version)| {
                assert_eq!(id, ID);
                version
            })
            .unwrap()
    }

    pub(super) fn read(&self, id: &str) -> Result<LockedNote, LockedError> {
        self.store.read(&self.ring, &self.vault, id, UNTITLED)
    }

    pub(super) fn note(&self) -> LockedNote {
        self.read(ID).unwrap()
    }

    fn save(&self, note: &LockedNote, text: &str) -> Result<Saved, LockedError> {
        self.store.save(&self.ring, note, text, NAMES)
    }

    /// Saves over the note as it is now; the new version.
    pub(super) fn saved(&self, text: &str) -> String {
        match self.save(&self.note(), text).unwrap() {
            Saved::Saved { version } => version,
            Saved::SavedAsCopy { .. } => panic!("saved as a copy"),
        }
    }

    /// Saves and expects a second note; its id.
    fn copied(&self, note: &LockedNote, text: &str) -> String {
        match self.save(note, text).unwrap() {
            Saved::SavedAsCopy { id, .. } => id,
            Saved::Saved { .. } => panic!("the other text was replaced"),
        }
    }

    fn draft(&self, note: &LockedNote, text: &str) -> SealedDraft {
        SealedDraft::seal(&self.ring, note, text, NAMES).unwrap()
    }

    fn trash(&self) -> Vec<TrashRow> {
        self.store
            .list_trash(&self.ring, &self.vault, UNTITLED)
            .unwrap()
    }

    fn known(&self) -> Known {
        datafile::DataFile::new(
            self.dir.path().join("data").join("locked-vaults.json"),
            "test",
        )
        .load()
        .unwrap()
    }

    pub(super) fn rows(&self) -> Vec<LockedRow> {
        self.listing().rows
    }

    fn listing(&self) -> store::Listing {
        self.store.list(&self.ring, &self.vault, UNTITLED).unwrap()
    }
}

pub(super) fn slot(ring: &KeyRing, vault: &VaultId) -> String {
    let code = NotesRecoveryCode::generate(&mut OsEntropy).unwrap();
    seal_code_slot(ring, vault, &code, &mut OsEntropy).unwrap()
}

pub(super) fn confirm(
    store: &LockedStore,
    vault: &VaultId,
    ring: &KeyRing,
) -> Result<Opened, LockedError> {
    store.confirm(vault, &HashSet::new(), |_| Ok(ring.clone()))
}

/// A vault somebody else put into the notes folder; its folder.
fn add_vault(s: &Setup, vault: &VaultId, ring: &KeyRing) -> PathBuf {
    let folder = s.folder().parent().unwrap().join(vault.to_hex());
    fs::create_dir(&folder).unwrap();
    let text = vault_json(&Vault {
        vault: *vault,
        mode: VaultMode::Solo {
            code_slot: slot(ring, vault),
        },
    });
    fs::write(folder.join("vault.json"), text).unwrap();
    folder
}

fn plain() -> LockedPlain {
    let mut meta = LockedMeta::new(TITLE).unwrap();
    meta.created = 1000;
    meta.updated = 2000;
    meta.scope = Some("00112233445566778899aabbccddeeff".to_owned());
    meta.path = Some("C:/marker-path-55aa".to_owned());
    meta.color = NoteColor::Own([1, 2, 3]);
    LockedPlain {
        meta,
        body: Zeroizing::new(BODY.to_owned()),
    }
}

/// Every file below `root` with its bytes.
pub(super) fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut open = vec![root.to_path_buf()];
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                open.push(path);
            } else {
                files.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    files
}

fn assert_no_marker(text: &str) {
    let text = text.to_lowercase();
    for marker in ["marker-title", "marker-body", "marker-path"] {
        assert!(!text.contains(marker), "{marker} in {text}");
    }
}

/// Neither a file nor its name tells what a note says.
fn assert_sealed(root: &Path) {
    let files = snapshot(root);
    assert!(!files.is_empty());
    for (path, bytes) in files {
        assert_no_marker(&String::from_utf8_lossy(&bytes));
        assert_no_marker(&path.file_name().unwrap().to_string_lossy());
    }
}

#[test]
fn a_note_round_trips_and_its_files_say_nothing() {
    let s = Setup::new("locked-round-trip");
    let version = s.create();
    let note = s.read(ID).unwrap();
    assert_eq!(note.plain, plain());
    assert_eq!(note.freshness, Freshness::Current);
    assert_eq!(note.version, version);
    let rows = s.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].id.as_str(), rows[0].title.as_str()), (ID, TITLE));
    assert_eq!(rows[0].color, NoteColor::Own([1, 2, 3]));
    let found = s.store.vaults().unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].vault, found[0].notes), (s.vault, 1));
    assert!(matches!(&found[0].state, VaultState::Usable { code_slot } if !code_slot.is_empty()));
    assert_eq!(found[0].trust, Trust::Home);
    assert_eq!(s.store.count().unwrap(), 1);
    assert_eq!(s.store.home().unwrap(), Some(s.vault));
    s.saved("marker-body-changed");
    assert_eq!(
        fs::read_to_string(s.folder().join(".gitattributes")).unwrap(),
        "* -text -diff -merge\n"
    );
    assert_sealed(s.dir.path());
}

#[test]
fn debug_output_and_errors_name_neither_title_nor_text() {
    let s = Setup::new("locked-debug");
    s.create();
    let note = s.note();
    let draft = s.draft(&note, "marker-body typed");
    assert_no_marker(&format!(
        "{note:?} {:?} {:?} {draft:?}",
        note.plain.meta,
        s.listing()
    ));
    s.store.delete(&s.ring, &note).unwrap();
    let trash = s.trash();
    assert_eq!(trash[0].title, TITLE);
    assert_no_marker(&format!("{trash:?}"));
    for error in [
        s.read(ID).unwrap_err(),
        s.read("marker-body-as-id").unwrap_err(),
        LockedError::Io {
            what: "locked note",
            source: std::io::Error::other("C:/marker-path-55aa"),
        },
    ] {
        assert_no_marker(&error.to_string());
        assert_no_marker(&serde_json::to_string(&error).unwrap());
    }
}

#[test]
fn metadata_survives_a_rewrite_even_what_this_version_does_not_know() {
    let s = Setup::new("locked-meta");
    let line = format!(
        "{{\"v\":1,\"kind\":\"locked\",\"rev\":4,\"state\":\"live\",\"title\":\"{TITLE}\",\"created\":5,\
         \"updated\":6,\"scope\":\"general\",\"color\":\"#010203\",\"later\":{{\"a\":[1,2]}}}}\n{BODY}"
    );
    let sealed = seal_note(&s.ring, &s.vault, ID, line.as_bytes(), &mut OsEntropy).unwrap();
    fs::write(s.file(ID), &sealed).unwrap();
    let version = s.saved("new text");
    let after = s.note();
    assert_eq!(after.version, version);
    assert_eq!(after.plain.body.as_str(), "new text");
    assert_eq!(after.plain.meta.title, TITLE);
    assert_eq!((after.plain.meta.rev, after.plain.meta.created), (5, 5));
    assert!(after.plain.meta.updated > 6);
    assert_eq!(after.plain.meta.scope.as_deref(), Some("general"));
    assert_eq!(after.plain.meta.color, NoteColor::Own([1, 2, 3]));
    assert_eq!(after.plain.meta.rest["later"], json!({"a": [1, 2]}));
    // What is kept has a limit.
    let mut big = after.plain.clone();
    let filler = "x".repeat(60 * 1024);
    big.meta.rest.insert("later".to_owned(), json!(filler));
    assert!(matches!(encode(&big), Err(LockedError::TooLarge)));
}

#[test]
fn title_and_color_change_only_over_the_version_read() {
    let s = Setup::new("locked-update-meta");
    let version = s.create();
    let first = s.note();
    let update = |note: &LockedNote, title: &str| {
        s.store
            .update_meta(&s.ring, note, |meta| title.clone_into(&mut meta.title))
    };
    assert_eq!(update(&first, TITLE).unwrap(), version);
    assert_ne!(update(&first, "Other").unwrap(), version);
    assert!(matches!(update(&first, "Third"), Err(LockedError::Changed)));
    let second = s.note();
    assert!(matches!(
        update(&second, "  "),
        Err(LockedError::InvalidTitle(_))
    ));
    let note = s.note();
    assert_eq!(
        (note.plain.meta.title.as_str(), note.plain.body.as_str()),
        ("Other", BODY)
    );
}

#[test]
fn a_file_under_another_id_or_vault_or_with_a_changed_byte_does_not_open() {
    let s = Setup::new("locked-moved");
    s.create();
    let bytes = fs::read(s.file(ID)).unwrap();

    let other = "1b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d";
    fs::write(s.file(other), &bytes).unwrap();
    assert!(matches!(s.read(other), Err(LockedError::Unreadable)));

    // The same ring in a second vault: only the binding keeps the file out.
    let second = VaultId::generate(&mut OsEntropy).unwrap();
    let moved = add_vault(&s, &second, &s.ring);
    fs::write(moved.join(format!("{ID}.note")), &bytes).unwrap();
    assert!(matches!(
        s.store.read(&s.ring, &second, ID, UNTITLED),
        Err(LockedError::Unreadable)
    ));

    let mut changed = bytes.clone();
    let at = changed.len() - 5;
    changed[at] = if changed[at] == b'A' { b'B' } else { b'A' };
    fs::write(s.file(ID), &changed).unwrap();
    assert!(matches!(s.read(ID), Err(LockedError::Unreadable)));

    // Another key: the same answer.
    fs::write(s.file(ID), &bytes).unwrap();
    let stranger = KeyRing::generate(&mut OsEntropy).unwrap();
    assert!(matches!(
        s.store.read(&stranger, &s.vault, ID, UNTITLED),
        Err(LockedError::Unreadable)
    ));
    let listing = s.listing();
    assert_eq!(listing.rows.len(), 1);
    assert_eq!(listing.damaged, [other]);
}

#[test]
fn a_newer_note_or_vault_is_left_as_it_is() {
    let s = Setup::new("locked-newer");
    s.create();
    let note = s.note();
    let line = format!("{{\"v\":2,\"kind\":\"locked\",\"heading\":\"x\"}}\n{BODY}");
    let sealed = seal_note(&s.ring, &s.vault, ID, line.as_bytes(), &mut OsEntropy).unwrap();
    fs::write(s.file(ID), &sealed).unwrap();
    assert!(matches!(s.read(ID), Err(LockedError::NewerFormat)));
    assert_eq!(s.listing().newer, [ID]);
    // A save never replaces it: the text goes beside it.
    let id = s.copied(&note, "typed");
    assert_eq!(fs::read(s.file(ID)).unwrap(), sealed.as_bytes());
    assert_eq!(s.read(&id).unwrap().plain.body.as_str(), "typed");

    let vault_file = s.folder().join("vault.json");
    let text = fs::read_to_string(&vault_file).unwrap();
    let newer = text.replacen("\"format\": 1", "\"format\": 2", 1);
    let newer = if newer == text {
        text.replacen("\"format\":1", "\"format\":2", 1)
    } else {
        newer
    };
    assert_ne!(newer, text);
    fs::write(&vault_file, &newer).unwrap();
    assert_eq!(s.store.vaults().unwrap()[0].state, VaultState::NewerFormat);
    let before = snapshot(&s.folder());
    assert!(matches!(
        s.save(&note, "again"),
        Err(LockedError::NewerFormat)
    ));
    assert_eq!(snapshot(&s.folder()), before);
}

#[test]
fn a_vault_is_never_replaced_and_has_to_be_its_own() {
    let s = Setup::new("locked-vault");
    let before = snapshot(&s.folder());
    let other = VaultId::generate(&mut OsEntropy).unwrap();
    for vault in [&s.vault, &other] {
        assert!(matches!(
            s.store.create_vault(vault, &slot(&s.ring, vault)),
            Err(LockedError::Exists)
        ));
    }
    assert!(matches!(
        s.store.restore_vault_file(&s.vault),
        Err(LockedError::Exists)
    ));
    assert_eq!(snapshot(&s.folder()), before);

    // vault.json of one vault in another one's folder, and a team's.
    let state = |vault: &VaultId| {
        let found = s.store.vaults().unwrap();
        found.into_iter().find(|v| v.vault == *vault).unwrap().state
    };
    let folder = add_vault(&s, &other, &s.ring);
    assert!(matches!(state(&other), VaultState::Usable { .. }));
    let own = fs::read_to_string(folder.join("vault.json")).unwrap();
    let team = own.replace("solo", "team");
    assert_ne!(team, own);
    let foreign = fs::read_to_string(s.folder().join("vault.json")).unwrap();
    for text in [team, foreign] {
        fs::write(folder.join("vault.json"), text).unwrap();
        assert_eq!(state(&other), VaultState::Damaged);
        assert!(matches!(
            confirm(&s.store, &other, &s.ring),
            Err(LockedError::Damaged)
        ));
    }
}

#[test]
fn only_a_confirmed_vault_takes_notes_and_counts() {
    let s = Setup::new("locked-trust");
    s.create();
    // Sorted first, with a note: neither makes it the home.
    let stranger = VaultId::from_hex("00000000000000000000000000000001").unwrap();
    let ring = KeyRing::generate(&mut OsEntropy).unwrap();
    let folder = add_vault(&s, &stranger, &ring);
    fs::copy(s.file(ID), folder.join(format!("{ID}.note"))).unwrap();
    let trust = || {
        let found = s.store.vaults().unwrap();
        assert_eq!(found[0].vault, stranger);
        found[0].trust
    };
    assert_eq!(trust(), Trust::Unknown);
    assert_eq!(s.store.count().unwrap(), 1);
    assert_eq!(s.store.home().unwrap(), Some(s.vault));
    let create = || s.store.create(&ring, &stranger, ID, &plain());
    assert!(matches!(create(), Err(LockedError::Unconfirmed)));
    assert!(matches!(
        s.store.allow_writing(&stranger),
        Err(LockedError::Unconfirmed)
    ));

    // A shared project's vault is refused before its slot is even opened.
    let refused = s.store.confirm(&stranger, &HashSet::from([stranger]), |_| {
        Err::<KeyRing, _>(LockedError::Damaged)
    });
    assert!(matches!(refused, Err(LockedError::Foreign)));

    // Opened with its code it can be read, not written and does not count.
    confirm(&s.store, &stranger, &ring).unwrap();
    assert_eq!(trust(), Trust::ReadOnly);
    assert_eq!(s.store.count().unwrap(), 1);
    assert!(matches!(create(), Err(LockedError::Unconfirmed)));
    // Only the person's word makes it the home; the old one stays writable.
    s.store.allow_writing(&stranger).unwrap();
    assert_eq!(s.store.home().unwrap(), Some(stranger));
    create().unwrap();
    s.saved("still writable");
}

#[test]
fn a_lost_or_changed_vault_file_stops_every_write() {
    let s = Setup::new("locked-access");
    s.create();
    let note = s.note();
    let file = s.folder().join("vault.json");
    let own = fs::read(&file).unwrap();
    let other = VaultId::generate(&mut OsEntropy).unwrap();
    let refused = |expected: fn(&LockedError) -> bool| {
        let before = snapshot(&s.folder());
        for error in [
            s.store.home().unwrap_err(),
            s.save(&note, "typed").unwrap_err(),
            s.store.create(&s.ring, &s.vault, ID, &plain()).unwrap_err(),
            s.store.delete(&s.ring, &note).unwrap_err(),
            s.store
                .create_vault(&other, &slot(&s.ring, &other))
                .unwrap_err(),
        ] {
            assert!(expected(&error), "{error:?}");
        }
        assert_eq!(snapshot(&s.folder()), before);
        assert_eq!(s.store.vaults().unwrap().len(), 1);
    };

    // Another slot under the same id: an older vault.json, or somebody else's ring.
    let text = vault_json(&Vault {
        vault: s.vault,
        mode: VaultMode::Solo {
            code_slot: slot(&s.ring, &s.vault),
        },
    });
    fs::write(&file, text).unwrap();
    refused(|error| matches!(error, LockedError::AccessChanged));
    assert_eq!(s.note().plain.body.as_str(), BODY);
    fs::write(&file, b"{}").unwrap();
    refused(|error| matches!(error, LockedError::Damaged));
    fs::remove_file(&file).unwrap();
    refused(|error| matches!(error, LockedError::NoVault));

    // The copy brings the lost file back, when asked for.
    s.store.restore_vault_file(&s.vault).unwrap();
    assert_eq!(fs::read(&file).unwrap(), own);
    s.saved("typed");

    // Another key than the confirmed one never seals.
    let stranger = KeyRing::generate(&mut OsEntropy).unwrap();
    assert!(matches!(
        s.store.create(&stranger, &s.vault, ID, &plain()),
        Err(LockedError::AccessChanged)
    ));
    assert!(!s.store.is_confirmed_ring(&s.vault, &stranger).unwrap());
    assert!(s.store.is_confirmed_ring(&s.vault, &s.ring).unwrap());
}

#[test]
fn a_confirmed_ring_with_all_known_keys_replaces_what_was_remembered_and_never_merges() {
    let s = Setup::new("locked-confirm");
    let mut newer = s.ring.clone();
    newer.add_generated(&mut OsEntropy).unwrap();
    let text = vault_json(&Vault {
        vault: s.vault,
        mode: VaultMode::Solo {
            code_slot: slot(&newer, &s.vault),
        },
    });
    fs::write(s.folder().join("vault.json"), text).unwrap();
    let failed = s.store.confirm(&s.vault, &HashSet::new(), |_| {
        Err::<KeyRing, _>(LockedError::Unreadable)
    });
    assert!(failed.is_err());
    assert_eq!(s.known().vault(&s.vault).unwrap().keys.len(), 1);
    confirm(&s.store, &s.vault, &newer).unwrap();
    let known = s.known();
    let entry = known.vault(&s.vault).unwrap();
    assert!(entry.writable && known.is_home(&s.vault));
    assert_eq!(entry.keys.len(), 2);
    assert_eq!(entry.keys.last(), Some(&writing_print(&s.vault, &newer)));
}

#[test]
fn a_damaged_list_of_vaults_trusts_none_and_is_set_aside() {
    let s = Setup::new("locked-known-damaged");
    s.create();
    let file = s.dir.path().join("data").join("locked-vaults.json");
    fs::write(&file, b"{ not json").unwrap();
    assert!(matches!(s.store.home(), Err(LockedError::Damaged)));
    assert_eq!(s.store.vaults().unwrap()[0].trust, Trust::Unknown);
    let other = VaultId::generate(&mut OsEntropy).unwrap();
    assert!(matches!(
        s.store.create_vault(&other, &slot(&s.ring, &other)),
        Err(LockedError::Damaged)
    ));
    confirm(&s.store, &s.vault, &s.ring).unwrap();
    s.store.allow_writing(&s.vault).unwrap();
    s.saved("typed");
    let aside = fs::read_dir(file.parent().unwrap())
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().contains(".broken-"))
        .count();
    assert_eq!(aside, 1);
}

#[test]
fn a_project_note_is_no_locked_note() {
    let s = Setup::new("locked-foreign");
    s.create();
    let note = s.note();
    let line = format!("{{\"v\":1,\"title\":\"x\",\"created\":1,\"updated\":1}}\n{BODY}");
    let sealed = seal_note(&s.ring, &s.vault, ID, line.as_bytes(), &mut OsEntropy).unwrap();
    fs::write(s.file(ID), &sealed).unwrap();
    assert!(matches!(s.read(ID), Err(LockedError::Foreign)));
    let listing = s.listing();
    assert_eq!(
        (listing.rows.len(), listing.foreign.as_slice()),
        (0, &[ID.to_owned()][..])
    );
    s.copied(&note, "typed");
    assert_eq!(fs::read(s.file(ID)).unwrap(), sealed.as_bytes());
}

#[test]
fn two_notes_with_the_same_id_are_both_kept() {
    let s = Setup::new("locked-same-id");
    s.create();
    let mut other = plain();
    other.body = Zeroizing::new("the later one".to_owned());
    let create = || s.store.create(&s.ring, &s.vault, ID, &other).unwrap().0;
    let second = create();
    assert_ne!(second, ID);
    assert_eq!(s.note().plain.body.as_str(), BODY);
    assert_eq!(
        s.read(&second).unwrap().plain.body.as_str(),
        "the later one"
    );
    // Nor the id of a deleted one.
    s.store.delete(&s.ring, &s.note()).unwrap();
    assert_ne!(create(), ID);
    assert_eq!(s.trash().len(), 1);
}

#[test]
fn an_older_state_is_shown_as_one_and_never_overwritten() {
    let s = Setup::new("locked-older");
    s.create();
    let first = fs::read(s.file(ID)).unwrap();
    s.saved("second");
    let second = fs::read(s.file(ID)).unwrap();
    fs::write(s.file(ID), &first).unwrap();
    let note = s.note();
    assert_eq!(note.freshness, Freshness::Older);
    assert_eq!(s.rows()[0].freshness, Freshness::Older);
    let copy = s.copied(&note, "typed into the old one");
    assert_eq!(fs::read(s.file(ID)).unwrap(), first);
    assert_eq!(s.read(&copy).unwrap().freshness, Freshness::Current);
    assert!(matches!(
        s.store.update_meta(&s.ring, &note, |meta| meta.created = 1),
        Err(LockedError::Changed)
    ));
    // The newer one comes back: all is as before.
    fs::write(s.file(ID), &second).unwrap();
    assert_eq!(s.note().freshness, Freshness::Current);

    // The person takes the old one.
    fs::write(s.file(ID), &first).unwrap();
    let accept = |expected: &str| s.store.accept(&s.ring, &s.vault, ID, expected, UNTITLED);
    assert!(matches!(accept("other"), Err(LockedError::Changed)));
    accept(&note.version).unwrap();
    let note = s.note();
    assert_eq!(
        (note.freshness, note.plain.meta.rev),
        (Freshness::Current, 3)
    );
    assert_eq!(note.plain.body.as_str(), BODY);
    s.saved("third");
}

#[test]
fn two_texts_with_the_same_number_are_a_conflict() {
    let s = Setup::new("locked-same-rev");
    s.create();
    let base = s.note();
    s.saved("mine");
    // Another computer saved over the same base.
    fs::write(s.file(ID), &s.draft(&base, "theirs").over).unwrap();
    let note = s.note();
    assert_eq!(note.freshness, Freshness::Conflict);
    s.copied(&note, "typed");
    assert_eq!(s.note().plain.body.as_str(), "theirs");
}

#[test]
fn a_missing_vault_is_not_made_by_a_write() {
    let s = Setup::new("locked-missing");
    s.create();
    let note = s.note();
    fs::remove_dir_all(s.folder()).unwrap();
    assert!(matches!(s.save(&note, "typed"), Err(LockedError::NoVault)));
    assert!(!s.folder().exists());
    // Locking still loses nothing.
    let draft = s.draft(&note, "typed");
    assert_eq!(s.store.keep(&draft).unwrap(), Kept::Rescued);
    let found = &s.store.vaults().unwrap()[0];
    assert_eq!(
        (&found.state, found.trust),
        (&VaultState::Missing, Trust::Home)
    );
}

#[test]
fn a_changed_or_missing_file_makes_a_second_sealed_note() {
    let s = Setup::new("locked-conflict");
    s.create();
    let first = s.note();
    // Another program saves first.
    let theirs = s.saved("marker-body theirs");
    let id = s.copied(&first, "marker-body mine");
    assert_eq!(s.note().version, theirs);
    let copy = s.read(&id).unwrap();
    assert_eq!(copy.plain.body.as_str(), "marker-body mine");
    assert_eq!(copy.plain.meta.title, format!("{TITLE} (Conflict)"));
    assert_eq!(copy.plain.meta.scope, plain().meta.scope);
    assert_eq!(copy.plain.meta.copy_of.as_deref(), Some(ID));

    let deleted = s.note();
    s.store.delete(&s.ring, &deleted).unwrap();
    let id = s.copied(&deleted, "after the delete");
    assert!(!s.file(ID).exists());
    assert_eq!(s.read(&id).unwrap().plain.body.as_str(), "after the delete");
    assert_sealed(s.dir.path());
}

#[test]
fn a_draft_written_twice_is_written_once() {
    let s = Setup::new("locked-twice");
    s.create();
    let first = s.note();
    let draft = s.draft(&first, "typed");
    let saved = s.store.write(&draft).unwrap();
    let after = snapshot(s.dir.path());
    assert_eq!(s.store.write(&draft).unwrap(), saved);
    assert_eq!(snapshot(s.dir.path()).len(), after.len());
    let late = s.draft(&first, "late");
    let copied = s.store.write(&late).unwrap();
    assert_eq!(s.store.write(&late).unwrap(), copied);
    assert_eq!(s.rows().len(), 2);
}

#[test]
fn no_two_seals_share_a_nonce() {
    let s = Setup::new("locked-nonces");
    s.create();
    let note = s.note();
    let nonce = |file: &str| {
        let line = file.lines().nth(1).unwrap();
        let data = data_encoding::BASE64URL_NOPAD
            .decode(line.as_bytes())
            .unwrap();
        data[..24].to_vec()
    };
    let (a, b) = (s.draft(&note, "same"), s.draft(&note, "same"));
    let nonces: HashSet<Vec<u8>> = [&a.over, &a.copy, &b.over, &b.copy]
        .into_iter()
        .map(|file| nonce(file))
        .collect();
    assert_eq!(nonces.len(), 4);
}

#[test]
fn an_unchanged_text_writes_nothing() {
    let s = Setup::new("locked-unchanged");
    let version = s.create();
    let before = snapshot(s.dir.path());
    assert_eq!(s.saved(BODY), version);
    assert_eq!(snapshot(s.dir.path()), before);
}

#[test]
fn two_writers_lose_no_text() {
    let s = Setup::new("locked-writers");
    s.create();
    let note = s.note();
    // Two stores, as two programs: they share no lock but the file's.
    let stores: Vec<LockedStore> = (0..4)
        .map(|_| {
            LockedStore::new(
                &s.dir.path().join("notes"),
                &s.dir.path().join("data"),
                s.writable.clone(),
            )
            .with_lock_wait(Duration::from_secs(20))
        })
        .collect();
    std::thread::scope(|scope| {
        for (at, store) in stores.iter().enumerate() {
            let (ring, note) = (&s.ring, &note);
            scope.spawn(move || {
                let text = format!("text {at}");
                store.save(ring, note, &text, NAMES).unwrap();
            });
        }
    });
    let mut texts: Vec<String> = s
        .rows()
        .iter()
        .map(|row| s.read(&row.id).unwrap().plain.body.to_string())
        .collect();
    texts.sort();
    assert_eq!(texts, ["text 0", "text 1", "text 2", "text 3"]);
}

#[test]
fn a_held_lock_is_busy_and_changes_nothing() {
    let s = Setup::new("locked-busy");
    let version = s.create();
    let held = fsio::take_lock(
        &s.folder().join(".lock"),
        Duration::from_millis(50),
        Duration::from_millis(5),
    )
    .unwrap();
    assert!(matches!(s.save(&s.note(), "typed"), Err(LockedError::Busy)));
    drop(held);
    assert_eq!(s.read(ID).unwrap().version, version);
}

#[test]
fn a_closed_gate_writes_nothing_but_reads() {
    let s = Setup::new("locked-read-only");
    s.create();
    let note = s.note();
    s.writable.store(false, Ordering::SeqCst);
    let before = snapshot(s.dir.path());
    let read_only = |result: Result<(), LockedError>| {
        assert!(matches!(result, Err(LockedError::ReadOnly)));
    };
    read_only(s.save(&note, "typed").map(drop));
    read_only(s.store.delete(&s.ring, &note));
    read_only(s.store.purge(&s.vault, ID));
    read_only(s.store.create_vault(&s.vault, "slot"));
    assert_eq!(snapshot(s.dir.path()), before);
    assert_eq!(s.read(ID).unwrap().plain.body.as_str(), BODY);
}

#[test]
fn links_and_oversized_files_are_refused() {
    let s = Setup::new("locked-links");
    s.create();
    let note = s.note();
    let outside = s.dir.path().join("outside");
    fs::create_dir(&outside).unwrap();

    // An oversized file.
    let big = "2b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d";
    fs::write(s.file(big), vec![b'A'; MAX_FILE_LEN + 1]).unwrap();
    assert!(matches!(s.read(big), Err(LockedError::Unreadable)));
    assert_eq!(s.listing().damaged, [big]);
    assert!(matches!(
        s.save(&note, &"x".repeat(MAX_NOTE_BYTES + 1)),
        Err(LockedError::TooLarge)
    ));

    // A note that is a link: neither read nor written through.
    let target = outside.join("target.note");
    fs::rename(s.file(ID), &target).unwrap();
    let kept = fs::read(&target).unwrap();
    if make_file_link(&target, &s.file(ID)) {
        assert!(matches!(s.read(ID), Err(LockedError::Unreadable)));
        s.copied(&note, "typed");
        assert_eq!(fs::read(&target).unwrap(), kept);
        fs::remove_file(s.file(ID)).unwrap();
    }

    // The vault's folder as a link out of the notes folder.
    let moved = outside.join("vault");
    fs::rename(s.folder(), &moved).unwrap();
    make_dir_link(&moved, &s.folder());
    let before = snapshot(&moved);
    for result in [
        s.store.create(&s.ring, &s.vault, ID, &plain()).map(drop),
        s.store.list(&s.ring, &s.vault, UNTITLED).map(drop),
        confirm(&s.store, &s.vault, &s.ring).map(drop),
        s.store.restore_vault_file(&s.vault),
    ] {
        assert!(matches!(result, Err(LockedError::UnsafeFolder)));
    }
    assert_eq!(s.store.vaults().unwrap()[0].state, VaultState::Damaged);
    assert_eq!(snapshot(&moved), before);
}

#[test]
fn a_link_as_the_trash_is_refused() {
    let s = Setup::new("locked-trash-link");
    s.create();
    let note = s.note();
    let outside = s.dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    make_dir_link(&outside, &s.folder().join(".trash"));
    assert!(matches!(
        s.store.delete(&s.ring, &note),
        Err(LockedError::UnsafeFolder)
    ));
    assert!(s.file(ID).exists());
    assert!(fs::read_dir(&outside).unwrap().next().is_none());
}

#[test]
fn deleting_restoring_and_removing_for_good() {
    let s = Setup::new("locked-trash");
    s.create();
    let first = s.note();
    s.saved("second text");
    let scope = scope_of(&s.vault);
    let versions = || {
        let mut count = 0;
        s.history.sealed(&scope, ID, |_, _| count += 1).unwrap();
        count
    };
    assert_eq!(versions(), 1);
    assert!(matches!(
        s.store.delete(&s.ring, &first),
        Err(LockedError::Changed)
    ));
    s.store.delete(&s.ring, &s.note()).unwrap();
    assert!(s.rows().is_empty());
    assert!(matches!(s.read(ID), Err(LockedError::UnknownNote)));
    assert!(!s.trash()[0].moved);
    let restore = || s.store.restore(&s.ring, &s.vault, ID, UNTITLED);
    assert_eq!(restore().unwrap(), ID);
    let back = s.note();
    assert_eq!(back.plain.body.as_str(), "second text");
    assert_eq!(back.freshness, Freshness::Current);
    assert!(s.trash().is_empty());
    assert!(matches!(restore(), Err(LockedError::UnknownNote)));

    // A note took the id meanwhile: the deleted one comes back under another.
    s.store.delete(&s.ring, &back).unwrap();
    let mut other = plain();
    other.body = Zeroizing::new("other".to_owned());
    other.meta.rev = 9;
    let line = encode(&other).unwrap();
    let sealed = seal_note(&s.ring, &s.vault, ID, &line, &mut OsEntropy).unwrap();
    fs::write(s.file(ID), &sealed).unwrap();
    let fresh = restore().unwrap();
    assert_ne!(fresh, ID);
    assert_eq!(s.read(&fresh).unwrap().plain.body.as_str(), "second text");
    assert_eq!(s.note().plain.body.as_str(), "other");
    assert!(s.trash().is_empty());

    s.store.delete(&s.ring, &s.note()).unwrap();
    s.store.purge(&s.vault, ID).unwrap();
    assert_eq!(versions(), 0);
    assert!(matches!(
        s.store.purge(&s.vault, ID),
        Err(LockedError::UnknownNote)
    ));
    assert_eq!(s.rows().len(), 1);
}

#[test]
fn a_file_that_changed_folder_is_not_taken_silently() {
    let s = Setup::new("locked-misplaced");
    s.create();
    s.store.delete(&s.ring, &s.note()).unwrap();
    let trash = s.folder().join(".trash");
    let deleted = fs::read_dir(&trash).unwrap().next().unwrap().unwrap();
    fs::rename(deleted.path(), s.file(ID)).unwrap();
    assert!(matches!(s.read(ID), Err(LockedError::Misplaced)));
    let listing = s.listing();
    assert!(listing.rows.is_empty());
    assert_eq!(listing.misplaced, [ID]);
    let version = crate::notes::content_version(&fs::read(s.file(ID)).unwrap());
    s.store
        .accept(&s.ring, &s.vault, ID, &version, UNTITLED)
        .unwrap();
    assert_eq!(s.note().plain.body.as_str(), BODY);

    // The other way: a live file in the trash says so and still comes back when asked for.
    fs::rename(s.file(ID), trash.join(format!("5-{ID}.note"))).unwrap();
    assert!(s.trash()[0].moved);
    s.store.restore(&s.ring, &s.vault, ID, UNTITLED).unwrap();
    assert_eq!(s.note().plain.body.as_str(), BODY);
}

#[test]
fn text_that_cannot_be_saved_is_rescued_and_comes_back_as_a_note() {
    let s = Setup::new("locked-rescue");
    let version = s.create();
    let draft = s.draft(&s.note(), "marker-body rescued");
    s.writable.store(false, Ordering::SeqCst);
    assert_eq!(s.store.keep(&draft).unwrap(), Kept::Rescued);
    assert!(s.store.has_rescued(&s.vault));
    assert_sealed(s.dir.path());
    // Still closed: nothing comes back, nothing is lost.
    let recover = || s.store.recover(&s.ring, &s.vault, UNTITLED);
    assert!(matches!(recover(), Err(LockedError::ReadOnly)));
    assert!(s.store.has_rescued(&s.vault));
    // Another key does not open it and does not remove it.
    s.writable.store(true, Ordering::SeqCst);
    let stranger = KeyRing::generate(&mut OsEntropy).unwrap();
    let made = s.store.recover(&stranger, &s.vault, UNTITLED).unwrap();
    assert!(made.is_empty() && s.store.has_rescued(&s.vault));

    let rescued = snapshot(&s.rescue_folder());
    let made = recover().unwrap();
    assert_eq!(made.len(), 1);
    let note = s.read(&made[0]).unwrap();
    assert_eq!(note.plain.body.as_str(), "marker-body rescued");
    assert_eq!(note.plain.meta.title, format!("{TITLE} (Conflict)"));
    assert_eq!(s.note().version, version);
    assert!(!s.store.has_rescued(&s.vault));
    // A crash before the rescue file went: no second copy.
    for (path, bytes) in rescued {
        fs::write(path, bytes).unwrap();
    }
    assert!(recover().unwrap().is_empty());
    assert_eq!(s.rows().len(), 2);
    assert!(!s.store.has_rescued(&s.vault));
}

#[test]
fn a_rescued_text_its_note_holds_by_now_makes_no_second_note() {
    let s = Setup::new("locked-rescue-same");
    s.create();
    let draft = s.draft(&s.note(), "typed");
    s.writable.store(false, Ordering::SeqCst);
    assert_eq!(s.store.keep(&draft).unwrap(), Kept::Rescued);
    s.writable.store(true, Ordering::SeqCst);
    s.saved("typed");
    let made = s.store.recover(&s.ring, &s.vault, UNTITLED).unwrap();
    assert!(made.is_empty());
    assert_eq!(s.rows().len(), 1);
    assert!(!s.store.has_rescued(&s.vault));
}

#[test]
fn a_failed_rescue_leaves_the_text_in_the_draft() {
    let s = Setup::new("locked-rescue-fails");
    s.create();
    let draft = s.draft(&s.note(), "typed");
    s.writable.store(false, Ordering::SeqCst);
    // A file where the rescue folder belongs.
    fs::create_dir_all(s.rescue_folder().parent().unwrap()).unwrap();
    fs::write(s.rescue_folder(), b"x").unwrap();
    assert!(matches!(s.store.keep(&draft), Err(LockedError::Io { .. })));
    // No disk took it: it is still readable with the key.
    let plain = draft.open(&s.ring, UNTITLED).unwrap();
    assert_eq!(plain.body.as_str(), "typed");
    // Once saving works again the same draft is saved, without the key.
    s.writable.store(true, Ordering::SeqCst);
    assert!(matches!(
        s.store.keep(&draft).unwrap(),
        Kept::Saved(Saved::Saved { .. })
    ));
    assert_eq!(s.note().plain.body.as_str(), "typed");
}

/// What every released Hangar Note does with the notes folder leaves `locked/` alone.
#[test]
fn the_notes_store_neither_lists_nor_changes_nor_cleans_up_locked() {
    let s = Setup::new("locked-invisible");
    let version = s.create();
    let trashed = "3b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d";
    s.store
        .create(&s.ring, &s.vault, trashed, &plain())
        .unwrap();
    s.store.delete(&s.ring, &s.read(trashed).unwrap()).unwrap();
    // The leftover of a crashed write, long stale.
    let temp = s.folder().join(format!(".{ID}.note.1.1.tmp"));
    fs::write(&temp, b"x").unwrap();
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&temp)
        .unwrap()
        .set_modified(old)
        .unwrap();

    let locked = s.dir.path().join("notes").join(LOCKED_DIR);
    let before = snapshot(&locked);
    let notes = NotesStore::new(&s.dir.path().join("notes"), s.writable.clone());
    notes.migrate_legacy_layout();
    let general = NoteFolder::general();
    let made = notes.create_note(&general, "Plain").unwrap();
    assert_eq!(notes.list_folders().unwrap().len(), 1);
    assert_eq!(notes.list_notes(&general).unwrap().len(), 1);
    assert!(notes.search("marker").unwrap().is_empty());
    assert_eq!(notes.search("plain").unwrap().len(), 1);
    assert_eq!(notes.listed_ids().unwrap().unwrap().len(), 1);
    assert!(notes
        .outside_changes()
        .iter()
        .all(|key| !key.contains(LOCKED_DIR)));
    notes.delete_note(&general, &made).unwrap();
    assert_eq!(notes.list_trash(&general).unwrap().len(), 1);

    // The same through the app's service.
    let data = s.dir.path().join("data");
    let meta = MetaStore::open(&data.join("meta.json"), MetaWrites::Allowed);
    let categories = CategoryStore::open(&data.join("categories.json"), MetaWrites::Allowed);
    let (marks, templates) = own_stores(&data);
    let service = NotesService::new(notes, meta, categories, marks, templates);
    assert!(service.list_notes(&general).unwrap().is_empty());
    assert_eq!(service.list_trash(&general).unwrap().len(), 1);
    assert_eq!(service.list_folders().unwrap().len(), 1);
    assert!(service.search("marker").unwrap().is_empty());
    service.outside_changes();
    assert_eq!(snapshot(&locked), before);
    assert_eq!(s.read(ID).unwrap().version, version);

    // The locked notes' own store removes the leftover on its next write.
    s.saved("typed");
    // Swept once per run, before the first write; a new store is a new run.
    assert!(temp.exists());
    LockedStore::new(
        &s.dir.path().join("notes"),
        &s.dir.path().join("data"),
        s.writable.clone(),
    )
    .save(&s.ring, &s.note(), "again", NAMES)
    .unwrap();
    assert!(!temp.exists());
}

#[test]
fn the_plaintext_format_refuses_what_is_not_its_own() {
    let line = |text: &str| decode(text.as_bytes(), UNTITLED);
    assert!(matches!(line("no line feed"), Err(LockedError::Unreadable)));
    assert!(matches!(line("{}\nx"), Err(LockedError::Unreadable)));
    assert!(matches!(
        line("{\"v\":1,\"kind\":\"other\"}\nx"),
        Err(LockedError::Foreign)
    ));
    assert!(matches!(
        line("{\"v\":0,\"kind\":\"locked\"}\nx"),
        Err(LockedError::Unreadable)
    ));
    assert!(matches!(
        line("{\"v\":9,\"kind\":\"locked\"}\nx"),
        Err(LockedError::NewerFormat)
    ));
    let bad = "{\"v\":1,\"kind\":\"locked\",\"rev\":1,\"state\":\"live\",\"title\":\"\",\
               \"created\":1,\"updated\":1}\nx\ny";
    let plain = line(bad).unwrap();
    assert_eq!(plain.meta.title, UNTITLED);
    assert_eq!(plain.body.as_str(), "x\ny");
    assert_eq!(decode(&encode(&plain).unwrap(), UNTITLED).unwrap(), plain);
}

// ----- Conditions of the second review ---------------------------------------------------------

#[test]
fn what_stands_under_the_second_notes_name_does_not_count_as_saved() {
    let s = Setup::new("locked-m4-write");
    s.create();
    let draft = s.draft(&s.note(), "typed");
    s.saved("theirs");
    let copy = s.file(&draft.copy_id);
    fs::write(&copy, b"something else").unwrap();
    assert!(matches!(s.store.write(&draft), Err(LockedError::Exists)));
    assert_eq!(s.store.keep(&draft).unwrap(), Kept::Rescued);
    // Neither does it when the rescued text comes back.
    let made = s.store.recover(&s.ring, &s.vault, UNTITLED).unwrap();
    assert_eq!(made.len(), 1);
    assert_ne!(made[0], draft.copy_id);
    assert_eq!(s.read(&made[0]).unwrap().plain.body.as_str(), "typed");
    assert!(!s.store.has_rescued(&s.vault));
    assert_eq!(fs::read(&copy).unwrap(), b"something else");
}

/// Rescues "typed" from a note; the draft.
fn rescued(s: &Setup) -> SealedDraft {
    s.create();
    let draft = s.draft(&s.note(), "typed");
    s.writable.store(false, Ordering::SeqCst);
    assert_eq!(s.store.keep(&draft).unwrap(), Kept::Rescued);
    s.writable.store(true, Ordering::SeqCst);
    draft
}

#[test]
fn a_rescue_file_goes_only_after_its_text_was_read_back() {
    let s = Setup::new("locked-m4-readback");
    let draft = rescued(&s);
    let spoiled = with_hook(
        |name, path| {
            if name == "adopt-check" {
                fs::write(path, b"cut").unwrap();
            }
            Ok(())
        },
        || s.store.recover(&s.ring, &s.vault, UNTITLED),
    );
    assert!(spoiled.is_err());
    assert!(s.store.has_rescued(&s.vault));
    // The spoiled file has the name now; the text gets another one.
    let made = s.store.recover(&s.ring, &s.vault, UNTITLED).unwrap();
    assert_ne!(made[0], draft.copy_id);
    assert_eq!(s.read(&made[0]).unwrap().plain.body.as_str(), "typed");
    assert!(!s.store.has_rescued(&s.vault));
}

#[test]
fn a_recovered_text_that_was_deleted_since_does_not_come_back() {
    let s = Setup::new("locked-m4-deleted");
    let draft = rescued(&s);
    let file = fs::read_dir(s.rescue_folder())
        .unwrap()
        .flatten()
        .next()
        .unwrap()
        .path();
    let bytes = fs::read(&file).unwrap();
    let made = s.store.recover(&s.ring, &s.vault, UNTITLED).unwrap();
    assert_eq!(made, [draft.copy_id]);
    s.store.delete(&s.ring, &s.read(&made[0]).unwrap()).unwrap();
    // The rescue file could not be removed that time.
    fs::write(&file, bytes).unwrap();
    assert!(s
        .store
        .recover(&s.ring, &s.vault, UNTITLED)
        .unwrap()
        .is_empty());
    assert!(!s.store.has_rescued(&s.vault));
}

#[test]
fn a_file_changed_right_before_it_is_deleted_comes_back() {
    let s = Setup::new("locked-delete-race");
    s.create();
    let read = s.note();
    let theirs = {
        s.saved("theirs");
        fs::read(s.file(ID)).unwrap()
    };
    fs::write(s.file(ID), seal_as_read(&s, &read)).unwrap();
    let read = s.note();
    let bytes = theirs.clone();
    let result = with_hook(
        move |name, path| {
            if name == "delete-move" {
                fs::write(path, &bytes).unwrap();
            }
            Ok(())
        },
        || s.store.delete(&s.ring, &read),
    );
    assert!(matches!(result, Err(LockedError::Changed)));
    assert_eq!(fs::read(s.file(ID)).unwrap(), theirs);
    assert!(s.trash().is_empty());
}

/// Bytes that hold `note` as it was read.
fn seal_as_read(s: &Setup, note: &LockedNote) -> Vec<u8> {
    let bytes = encode(&note.plain).unwrap();
    seal_note(&s.ring, &s.vault, &note.id, &bytes, &mut OsEntropy)
        .unwrap()
        .into_bytes()
}

#[test]
fn a_restored_note_is_restored_though_its_deleted_file_stays() {
    let s = Setup::new("locked-n4");
    s.create();
    s.store.delete(&s.ring, &s.note()).unwrap();
    let id = with_hook(
        |name, _| match name {
            "restore-clean" => Err(LockedError::Busy),
            _ => Ok(()),
        },
        || s.store.restore(&s.ring, &s.vault, ID, UNTITLED),
    );
    assert_eq!(id.unwrap(), ID);
    assert_eq!(s.note().plain.body.as_str(), BODY);
    assert_eq!(s.trash().len(), 1);
}

#[test]
fn a_full_metadata_line_never_costs_the_text() {
    let s = Setup::new("locked-n1");
    let mut full = plain();
    full.meta.path = None;
    let used = serde_json::to_vec(&full.meta).unwrap().len();
    full.meta
        .rest
        .insert("later".into(), "x".repeat(48 * 1024 - used - 12).into());
    assert!(encode(&full).is_ok());
    s.store.create(&s.ring, &s.vault, ID, &full).unwrap();
    // The second note's line is longer, by the note it stands for.
    let draft = s.draft(&s.note(), "typed");
    let copy = store::open(
        &s.ring,
        &s.vault,
        &draft.copy_id,
        draft.copy.as_bytes(),
        UNTITLED,
    )
    .unwrap();
    assert!(copy.meta.rest.is_empty());
    assert_eq!(copy.body.as_str(), "typed");
    s.store.write(&draft).unwrap();
    assert_eq!(s.note().plain.body.as_str(), "typed");

    // A folder's path alone can fill it too.
    let mut deep = plain();
    deep.meta.path = Some("\\".repeat(30_000));
    let id = "0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4e";
    s.store.create(&s.ring, &s.vault, id, &deep).unwrap();
    let note = s.read(id).unwrap();
    assert_eq!(note.plain.meta.path, None);
    assert_eq!(note.plain.meta.scope, deep.meta.scope);
}

#[test]
fn a_late_report_does_not_make_an_older_state_the_newest() {
    let s = Setup::new("locked-n2");
    s.create();
    let old = fs::read(s.file(ID)).unwrap();
    let early = s.note();
    s.saved("second");
    s.store.seen_note(&early);
    fs::write(s.file(ID), old).unwrap();
    assert_eq!(s.note().freshness, Freshness::Older);
}

#[test]
fn a_list_is_read_in_batches_without_the_key() {
    let s = Setup::new("locked-batches");
    for n in 0..70 {
        let id = format!("0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b{n:04}");
        s.store.create(&s.ring, &s.vault, &id, &plain()).unwrap();
    }
    let mut files = s.store.files(&s.vault).unwrap();
    let mut listing = store::Listing::default();
    let mut batches = 0;
    while let Some(batch) = files.next_batch() {
        listing.add(&files, &s.ring, batch, UNTITLED).unwrap();
        batches += 1;
    }
    s.store.seen_in(&s.vault, &mut listing);
    assert_eq!((batches, listing.rows.len()), (2, 70));
    assert_eq!(listing, s.listing());
}

/// Runs `work` with the notes locked after no, one, two ... uses of the key until it gets through;
/// `whole` looks at what is there after each try that did not.
fn locked_at_every_point<T>(
    s: &Setup,
    work: impl Fn(&dyn RingAccess) -> Result<T, LockedError>,
    whole: impl Fn(),
) -> (T, usize) {
    for tries in 0..32 {
        let keys = Fleeting {
            ring: &s.ring,
            left: std::cell::Cell::new(tries),
        };
        match work(&keys) {
            Ok(made) => return (made, tries),
            Err(LockedError::Refused(_)) => whole(),
            Err(error) => panic!("{error}"),
        }
    }
    panic!("never done");
}

#[test]
fn locking_in_the_middle_of_a_change_loses_and_doubles_nothing() {
    let s = Setup::new("locked-mid-change");
    s.create();
    let bodies = || {
        let listing = s.store.list(&s.ring, &s.vault, UNTITLED).unwrap();
        let trash = s.store.list_trash(&s.ring, &s.vault, UNTITLED).unwrap();
        listing.rows.len() + trash.len()
    };
    let one = || assert_eq!(bodies(), 1);

    let note = s.note();
    let (_, tries) = locked_at_every_point(
        &s,
        |keys| {
            s.store
                .update_meta(keys, &note, |meta| "Other".clone_into(&mut meta.title))
        },
        one,
    );
    assert!(tries > 1);
    let note = s.note();
    locked_at_every_point(&s, |keys| s.store.delete(keys, &note), one);
    let restore = |keys: &dyn RingAccess| s.store.restore(keys, &s.vault, ID, UNTITLED);
    let (id, _) = locked_at_every_point(&s, restore, one);
    assert_eq!(id, ID);
    let note = s.note();
    let accept =
        |keys: &dyn RingAccess| s.store.accept(keys, &s.vault, ID, &note.version, UNTITLED);
    locked_at_every_point(&s, accept, one);

    // A rescued text comes back once, however often the notes lock while it does.
    let note = s.note();
    let draft = SealedDraft::seal(&s.ring, &note, "rescued", NAMES).unwrap();
    s.writable.store(false, Ordering::SeqCst);
    assert_eq!(s.store.keep(&draft).unwrap(), Kept::Rescued);
    s.writable.store(true, Ordering::SeqCst);
    let recover = |keys: &dyn RingAccess| s.store.recover(keys, &s.vault, UNTITLED);
    let (made, tries) = locked_at_every_point(&s, recover, || {
        assert!(s.store.has_rescued(&s.vault));
    });
    assert!(tries > 2);
    assert_eq!(made.len(), 1);
    assert_eq!(bodies(), 2);
    assert!(!s.store.has_rescued(&s.vault));
}
