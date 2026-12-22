//! Searching shared notes and their colors (ADR 0021 and 0022, "Search" and "Colors"): real Git
//! repositories under `tests/.tmp/`, an in-memory keychain, a `meta.json` of the test's own.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::tests::{enabled, store, system_git, LABEL, UNTITLED};
use super::*;
use crate::categories::CategoryStore;
use crate::meta::{MetaStore, MetaWrites, NoteColor};
use crate::notes::{folder_key, NoteFolder, NotesStore};
use crate::service::NotesService;
use crate::test_support::TempDir;

fn meta(dir: &Path) -> MetaStore {
    MetaStore::open(&dir.join("meta.json"), MetaWrites::Allowed)
}

fn key(repo: &Path) -> String {
    folder_key(&NoteFolder::at(repo)).unwrap()
}

/// The window may open the repository's notes by its scope key.
fn resolver(repo: &Path) -> impl Fn(&str) -> Option<PathBuf> + '_ {
    move |asked: &str| (asked == key(repo)).then(|| repo.to_path_buf())
}

#[test]
fn a_search_finds_titles_first_then_texts_of_open_vaults_only() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-search");
    let (repo, notes, keys, _) = enabled(dir.path());
    let meta = meta(dir.path());
    let text_hit = notes
        .create_with(&repo, "Deploy steps", "run marker-s41 before the release")
        .unwrap();
    let title_hit = notes
        .create_with(&repo, "Marker-S41 plan", "nothing else")
        .unwrap();
    notes
        .create_with(&repo, "Other", "unrelated words")
        .unwrap();
    looks::set_color(&notes, &meta, &repo, &text_hit.id, NoteColor::Sky).unwrap();

    let hits = notes.search("  MARKER-s41 ", &meta, resolver(&repo));
    let ids: Vec<&str> = hits.iter().map(|hit| hit.id.as_str()).collect();
    assert_eq!(ids, [title_hit.id.as_str(), text_hit.id.as_str()]);
    assert!(hits[0].in_title && !hits[1].in_title);
    assert_eq!(hits[1].color, NoteColor::Sky);
    assert_eq!(hits[1].folder_key, key(&repo));
    assert_eq!(hits[1].project, "repo");
    assert!(
        hits[1].excerpt.contains("marker-s41"),
        "{}",
        hits[1].excerpt
    );
    // The address of an image is neither found nor shown (ADR 0038).
    let link = format!("![marker-alt](assets/{}.png)", "a3f0".repeat(16));
    notes.create_with(&repo, "Image", &link).unwrap();
    assert!(notes.search("a3f", &meta, resolver(&repo)).is_empty());
    let images = notes.search("marker-alt", &meta, resolver(&repo));
    assert_eq!(images[0].excerpt, "marker-alt");
    // What the window gets: no path, no rank, nothing of the vault.
    let json = serde_json::to_value(&hits[1]).unwrap();
    let mut fields: Vec<&str> = json
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    fields.sort_unstable();
    assert_eq!(
        fields,
        [
            "color",
            "excerpt",
            "folderKey",
            "id",
            "onDesktop",
            "project",
            "title",
            "updatedAt"
        ]
    );
    assert!(!json.to_string().contains(&*dir.path().to_string_lossy()));
    assert!(!format!("{:?}", hits[1]).contains("marker"));
    assert!(notes.search("", &meta, resolver(&repo)).is_empty());
    assert!(notes.search("x\u{7}", &meta, resolver(&repo)).is_empty());

    // A scope key the window cannot open any more, or one naming another folder: nothing.
    assert!(notes.search("marker-s41", &meta, |_| None).is_empty());
    assert!(notes
        .search("marker-s41", &meta, |_| Some(dir.path().to_path_buf()))
        .is_empty());

    // Another run with the key in the keychain: nothing until a status opened the notes, and a
    // search never reads the keychain for them.
    let again = SharedNotes::new(&dir.path().join("app"), keys);
    assert!(again
        .search("marker-s41", &meta, resolver(&repo))
        .is_empty());
    assert!(matches!(
        again.status(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Unlocked { .. }
    ));
    assert_eq!(again.search("marker-s41", &meta, resolver(&repo)).len(), 2);

    // A run without the key: the vault stays locked and is never searched.
    let (locked, _) = store(&dir.path().join("other"));
    assert_eq!(
        locked.status(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Locked {
            reason: LockReason::NeedsCode
        }
    );
    assert!(locked
        .search("marker-s41", &meta, resolver(&repo))
        .is_empty());
}

#[test]
fn a_status_that_is_no_longer_open_ends_the_search_and_a_hit_is_checked_before_it_opens() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-search-off");
    let (repo, notes, _, _) = enabled(dir.path());
    let meta = meta(dir.path());
    let note = notes.create_with(&repo, "Marker-f2", "x").unwrap();
    assert_eq!(notes.search("marker-f2", &meta, resolver(&repo)).len(), 1);
    let scope = key(&repo);
    assert_eq!(
        notes
            .search_target(&scope, &repo, &note.id.to_uppercase())
            .unwrap(),
        note.id
    );
    for (asked, id) in [
        ("0123456789abcdef0123456789abcdef", note.id.as_str()),
        (scope.as_str(), "00112233-4455-4677-8899-aabbccddeeff"),
        (scope.as_str(), "not-an-id"),
    ] {
        assert!(
            notes.search_target(asked, &repo, id).is_err(),
            "{asked} {id}"
        );
    }
    assert!(notes.search_target(&scope, dir.path(), &note.id).is_err());

    // The vault went (a checkout without it): the next status says so, the search forgets it.
    std::fs::remove_dir_all(repo.join(".hangar")).unwrap();
    assert_eq!(
        notes.status(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Off
    );
    assert!(notes.search("marker-f2", &meta, resolver(&repo)).is_empty());
    assert!(notes.search_target(&scope, &repo, &note.id).is_err());
}

#[test]
fn colors_stay_personal_and_survive_the_trash_copies_and_moves() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-colors");
    let (repo, notes, _, _) = enabled(dir.path());
    let service = {
        let store = NotesStore::new(&dir.path().join("private"), Arc::new(AtomicBool::new(true)));
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        NotesService::new(
            store,
            meta(dir.path()),
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed),
            marks,
            templates,
        )
    };
    let meta = service.meta();
    let note = notes.create_with(&repo, "Plan", "marker-c7").unwrap();
    assert_eq!(
        looks::list(&notes, meta, &repo).unwrap()[0].color,
        NoteColor::Lemon
    );
    assert_eq!(
        looks::set_color(&notes, meta, &repo, &note.id, NoteColor::Rose).unwrap(),
        NoteColor::Rose
    );
    assert_eq!(
        looks::list(&notes, meta, &repo).unwrap()[0].color,
        NoteColor::Rose
    );
    // Only a note that exists gets an entry.
    let missing = "00112233-4455-4677-8899-aabbccddeeff";
    assert_eq!(
        looks::set_color(&notes, meta, &repo, missing, NoteColor::Sky)
            .unwrap_err()
            .code(),
        "not-found"
    );
    // Personal: in meta.json under the vault, never in the repository.
    let vault = notes.vault_id(&repo).unwrap();
    let scope = looks::scope_of(&vault);
    assert!(scope.starts_with("shared-") && !crate::notes::is_folder_key(&scope));
    let json = std::fs::read_to_string(dir.path().join("meta.json")).unwrap();
    assert!(json.contains(&scope) && json.contains("rose"), "{json}");
    for entry in std::fs::read_dir(repo.join(".hangar/notes")).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("rose"));
    }

    // Into the trash and back: the color stays, also under a new id.
    notes.delete(&repo, &note.id, &note.version).unwrap();
    let trash = looks::list_trash(&notes, meta, &repo).unwrap();
    assert_eq!(trash[0].color, NoteColor::Rose);
    let back = looks::restore(&notes, meta, &repo, &note.id).unwrap();
    assert_eq!(meta.get(&scope, &back).color, NoteColor::Rose);
    let read = notes.read(&repo, &back).unwrap();
    notes.delete(&repo, &back, &read.version).unwrap();
    // The old id taken meanwhile: restored under a new one, with the color.
    std::fs::write(super::tests::note_path(&repo, &back), b"taken").unwrap();
    let fresh = looks::restore(&notes, meta, &repo, &back).unwrap();
    assert_ne!(fresh, back);
    assert_eq!(meta.get(&scope, &fresh).color, NoteColor::Rose);
    std::fs::remove_file(super::tests::note_path(&repo, &back)).unwrap();

    // A save kept as a copy (the file changed elsewhere) keeps the color too.
    let opened = notes.read(&repo, &fresh).unwrap();
    notes
        .save(&repo, &fresh, "elsewhere", &opened.version, LABEL)
        .unwrap();
    let saved = looks::save(&notes, meta, &repo, &fresh, "mine", &opened.version, LABEL).unwrap();
    let Saved::SavedAsCopy { id: copy, .. } = saved else {
        panic!("{saved:?}");
    };
    assert_eq!(meta.get(&scope, &copy).color, NoteColor::Rose);

    // Out to the private notes and in again: the color goes along both ways.
    let out = moves::move_to_private(&service, &notes, &repo, &copy).unwrap();
    let private = NoteFolder::at(&repo);
    assert_eq!(
        service.look(&private, &out.id).unwrap().color,
        NoteColor::Rose
    );
    service
        .set_color(&private, &out.id, NoteColor::Mint)
        .unwrap();
    let moved = moves::move_to_shared(&service, &notes, &repo, &out.id).unwrap();
    assert_eq!(meta.get(&scope, &moved.id).color, NoteColor::Mint);
}

/// ADR 0025, the filter `open:`: a hit says whether its note lies on the desktop.
#[test]
fn a_hit_knows_whether_its_note_is_on_the_desktop() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-search-desk");
    let (repo, notes, _, _) = enabled(dir.path());
    let meta = meta(dir.path());
    let note = notes.create_with(&repo, "Marker-d9", "body").unwrap();
    let on_desktop =
        |notes: &SharedNotes| notes.search("marker-d9", &meta, resolver(&repo))[0].on_desktop;
    assert!(!on_desktop(&notes));
    super::desk::put_on_desktop(&notes, &meta, &repo, &key(&repo), &note.id).unwrap();
    assert!(on_desktop(&notes));
}

/// A search opens at most so many files and sealed bytes over all solo vaults
/// (`MAX_SEARCH_FILES`, `MAX_SEARCH_BYTES`); what is left over is not looked at.
#[test]
fn a_search_stops_at_its_file_and_byte_budget() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-search-budget");
    let (repo, notes, _, _) = enabled(dir.path());
    let meta = meta(dir.path());
    for title in ["Marker-b5 one", "Marker-b5 two", "Marker-b5 three"] {
        notes.create_with(&repo, title, "body").unwrap();
    }
    let all = notes.search_within(
        "marker-b5",
        &meta,
        resolver(&repo),
        search::Budget {
            files: usize::MAX,
            bytes: u64::MAX,
        },
    );
    assert_eq!(all.len(), 3);
    for files in [0, 1, 2] {
        let hits = notes.search_within(
            "marker-b5",
            &meta,
            resolver(&repo),
            search::Budget {
                files,
                bytes: u64::MAX,
            },
        );
        assert_eq!(hits.len(), files, "{files} files");
    }
    // The bytes of the largest file only: one note at most, never a file beyond the rest.
    let largest = std::fs::read_dir(repo.join(".hangar/notes"))
        .unwrap()
        .map(|entry| entry.unwrap().metadata().unwrap().len())
        .max()
        .unwrap();
    let hits = notes.search_within(
        "marker-b5",
        &meta,
        resolver(&repo),
        search::Budget {
            files: usize::MAX,
            bytes: largest,
        },
    );
    assert_eq!(hits.len(), 1);
    assert!(notes
        .search_within(
            "marker-b5",
            &meta,
            resolver(&repo),
            search::Budget {
                files: usize::MAX,
                bytes: 0,
            },
        )
        .is_empty());
    assert_eq!(super::search::MAX_SEARCH_FILES, 2000);
    assert_eq!(super::search::MAX_SEARCH_BYTES, 32 * 1024 * 1024);
}
