//! The "Team" level's overview (ADR 0022, "Team level"): it reads only. Real Git repositories
//! under `tests/.tmp/`, the store, the team client and the fake Hangar of
//! `to_hangar/team_fake.rs`; a keychain that counts its reads. No real Hangar, keychain or
//! `endpoint.json` is touched.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::SystemTime;

use hangar_team_crypto::notes::{VaultId, MAX_FILE_LEN};
use hangar_team_crypto::OsEntropy;
use zeroize::Zeroizing;

use super::format::*;
use super::git;
use super::keychain::{KeyStore, KeychainError, MemoryKeyStore};
use super::team_tests::{hangar_dir, team, NOTE};
use super::tests::{
    commit_notes, committed_repo, enabled, git_fails, git_ok, note_path, system_git, unmerged,
    LABEL, UNTITLED,
};
use super::*;
use crate::fsio::lock;
use crate::meta::{MetaStore, MetaWrites};
use crate::test_support::TempDir;
use crate::to_hangar::team::{LockedReason, TeamClient, OPEN_PATH, SEAL_PATH, STATUS_PATH};
use crate::to_hangar::team_fake::{FakeTeam, Proving, Side};

/// A keychain in memory that counts every read and write.
#[derive(Default)]
struct CountingStore {
    inner: MemoryKeyStore,
    calls: AtomicUsize,
}

impl CountingStore {
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl KeyStore for CountingStore {
    fn get(&self, account: &str) -> Result<Option<Zeroizing<String>>, KeychainError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.get(account)
    }
    fn set(&self, account: &str, value: &str) -> Result<(), KeychainError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.set(account, value)
    }
}

/// Every file below `dir` with its bytes and modification time: the repository with its `.git`
/// (index included), the app's data folder and Hangar's fake data folder.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, Option<SystemTime>)> {
    let mut files = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(next) = todo.pop() {
        for entry in fs::read_dir(&next).unwrap().flatten() {
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                todo.push(path);
            } else {
                let bytes = fs::read(&path).unwrap_or_default();
                files.insert(path, (bytes, meta.modified().ok()));
            }
        }
    }
    files
}

fn meta_in(dir: &Path) -> MetaStore {
    MetaStore::open(&dir.join("meta.json"), MetaWrites::Allowed)
}

/// A store of its own over the team fixture's folders, with a keychain that counts.
fn fresh(app: &Path, client: &Arc<TeamClient>) -> (SharedNotes, Arc<CountingStore>) {
    let keys = Arc::new(CountingStore::default());
    let notes = SharedNotes::new(app, keys.clone()).with_team(client.clone());
    (notes, keys)
}

/// A repository with a team vault in conflict and a known note under an old key: the overview
/// writes no byte anywhere (working tree, index, app data), seals nothing, resolves nothing,
/// watches nothing, makes nothing searchable and asks no keychain. A normal status afterwards
/// still finds all its work to do, and does it.
#[test]
fn the_team_overview_reads_only_and_leaves_the_work_to_the_status() {
    let Some(t) = team("overview-team") else {
        return;
    };
    // A known note under an old key: Hangar would let a status move it to the newest key.
    let known = "10112233-4455-4677-8899-aabbccddeeff";
    let known_file = t.put(known, "Known", "known text");
    t.fake.learn(&known_file);
    t.fake.rotate();
    t.client.changed();
    // A conflict of a note under the newest key, as `git merge` leaves it.
    t.put(NOTE, "Plan", "base");
    commit_notes(&t.repo, "notes");
    git_ok(&t.repo, &["checkout", "-qb", "other"]);
    let v = t.version(NOTE);
    t.notes
        .save(&t.repo, NOTE, "theirs, older", &v, LABEL)
        .unwrap();
    git_ok(&t.repo, &["commit", "-qam", "theirs"]);
    git_ok(&t.repo, &["checkout", "-q", "main"]);
    std::thread::sleep(std::time::Duration::from_millis(5));
    let v = t.version(NOTE);
    t.notes
        .save(&t.repo, NOTE, "ours, newer", &v, LABEL)
        .unwrap();
    git_ok(&t.repo, &["commit", "-qam", "ours"]);
    git_fails(&t.repo, &["merge", "other"]);
    assert_eq!(unmerged(&t.repo).len(), 1);

    let meta = meta_in(t.dir.path());
    let (notes, keys) = fresh(&t.dir.path().join("app"), &t.client);
    let seals = t.fake.count(SEAL_PATH);
    let before = snapshot(t.dir.path());
    let overview = notes.team_overview(&meta, &t.repo, UNTITLED).unwrap();
    // Compared before the test runs git status itself, which may refresh the index.
    assert!(
        snapshot(t.dir.path()) == before,
        "the overview wrote a file"
    );
    assert_eq!(t.fake.count(SEAL_PATH), seals, "nothing sealed");
    assert_eq!(keys.calls(), 0, "no keychain for a team vault");
    let TeamOverview::TeamUnlocked {
        save: SaveRule::Ok,
        unreadable: 0,
        notes: rows,
    } = &overview
    else {
        panic!("{overview:?}");
    };
    let mut marked: Vec<(&str, bool)> = rows
        .iter()
        .map(|row| (row.title.as_str(), row.old_key))
        .collect();
    marked.sort_unstable();
    assert_eq!(marked, [("Known", true), ("Plan", false)]);
    assert_eq!(
        unmerged(&t.repo).len(),
        1,
        "the conflict stays for the status"
    );
    // No state a later status of the folder would find otherwise: not watched, not searchable,
    // the window's title for untitled notes not taken over.
    let dir = notes.cached_project(&t.repo).unwrap().dir;
    assert!(!lock(&notes.watches).is_watched(&dir));
    assert!(lock(&notes.state).searchable.is_empty());
    assert!(lock(&notes.state).untitled.is_none());
    let key = crate::notes::folder_key(&crate::notes::NoteFolder::at(&t.repo)).unwrap();
    let resolve = |asked: &str| (asked == key).then(|| t.repo.clone());
    assert!(notes.search("plan", &meta, resolve).is_empty());

    // The verdicts the overview read are the ones a status would ask for: it opens nothing again
    // and does everything the overview left, the conflict and the old key.
    let opens = t.fake.count(OPEN_PATH);
    let status = notes.status(&t.repo, LABEL, UNTITLED).unwrap();
    let SharedStatus::TeamUnlocked { resolved, .. } = &status else {
        panic!("{status:?}");
    };
    assert_eq!(resolved.len(), 1);
    assert!(unmerged(&t.repo).is_empty());
    assert_ne!(t.file(known), known_file, "the status moved the known note");
    assert!(lock(&notes.watches).is_watched(&dir));
    assert!(!notes.search("plan", &meta, resolve).is_empty());
    // Only the conflict's two sides and the copy check went to Hangar; the scan used the cache
    // apart from the files the status wrote.
    assert!(t.fake.count(OPEN_PATH) > opens);
}

/// A folder whose notes are no team's costs the git calls that find `vault.json` safely, once per
/// run, and nothing else: no keychain (not even for a solo vault), no Hangar, no `git status`.
#[test]
fn folders_without_team_notes_ask_neither_the_keychain_nor_hangar() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("overview-not-team");
    let (solo, _, _, _) = enabled(&dir.path().join("solo"));
    let plain = committed_repo(&dir.path().join("plain"));
    let notes_dir = |repo: &Path| {
        let folder = repo.join(NOTES_PATH);
        fs::create_dir_all(&folder).unwrap();
        folder.join(VAULT_FILE)
    };
    let damaged = committed_repo(&dir.path().join("damaged"));
    fs::write(notes_dir(&damaged), "{").unwrap();
    let newer = committed_repo(&dir.path().join("newer"));
    fs::write(notes_dir(&newer), r#"{"format":2}"#).unwrap();
    // A team's vault.json above the size every read takes: never read, so no team.
    let large = committed_repo(&dir.path().join("large"));
    let team_vault = Vault {
        vault: VaultId::generate(&mut OsEntropy).unwrap(),
        mode: VaultMode::Team {
            team: "0011223344556677".to_owned(),
        },
    };
    let mut padded = vault_json(&team_vault).into_bytes();
    padded.resize(MAX_FILE_LEN + 1, b' ');
    fs::write(notes_dir(&large), padded).unwrap();
    let missing = dir.path().join("missing");

    // Hangar runs and knows every folder: it is still never asked.
    let hangar = dir.path().join("hangar");
    fs::create_dir_all(&hangar).unwrap();
    let folders = [&solo, &plain, &damaged, &newer, &large, &missing];
    let fake = FakeTeam::start(
        &hangar,
        Proving::Honest,
        Side::new(
            team_vault.vault,
            folders.iter().map(|folder| (*folder).clone()).collect(),
        ),
    );
    let client = Arc::new(TeamClient::new(Some(hangar)));
    let (notes, keys) = fresh(&dir.path().join("app2"), &client);
    let meta = meta_in(dir.path());
    git::take_ran();
    for folder in folders {
        assert_eq!(
            notes.team_overview(&meta, folder, UNTITLED).unwrap(),
            TeamOverview::NotTeam,
            "{folder:?}"
        );
        let ran = git::take_ran();
        assert!(
            ran.iter()
                .all(|call| call.starts_with("rev-parse ") || call == "worktree list --porcelain"),
            "{ran:?}"
        );
        // Asked again in the same run: the project is known, git is not asked at all.
        assert_eq!(
            notes.team_overview(&meta, folder, UNTITLED).unwrap(),
            TeamOverview::NotTeam
        );
        assert!(git::take_ran().is_empty());
    }
    assert_eq!(
        keys.calls(),
        0,
        "no keychain for a folder without team notes"
    );
    assert_eq!(fake.hellos(), 0, "Hangar never asked");
    assert_eq!(fake.count(STATUS_PATH), 0);
    // A share or device path is refused by its text before git or the disk is asked.
    assert!(matches!(
        notes.team_overview(&meta, Path::new(r"\\server\share\repo"), UNTITLED),
        Err(VaultError::NotRepository)
    ));
    assert!(git::take_ran().is_empty());
    // For comparison: the status of the solo vault does ask the keychain.
    assert_eq!(
        notes.status(&solo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Locked {
            reason: LockReason::NeedsCode
        }
    );
    assert!(keys.calls() > 0);
}

/// The same checks against unsafe folders as every read: a linked `.hangar` is refused, and a
/// task worktree reads the main worktree's vault, never one of its own.
#[test]
fn the_overview_keeps_the_checks_of_every_read() {
    let Some(t) = team("overview-checks") else {
        return;
    };
    t.put(NOTE, "Plan", "first");
    commit_notes(&t.repo, "notes");
    let meta = meta_in(t.dir.path());
    let (notes, keys) = fresh(&t.dir.path().join("app"), &t.client);
    // A task worktree has its own copy of `.hangar/notes`; the overview reads the main one's.
    let task = t.dir.path().join("task");
    git_ok(
        &t.repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "task",
            &task.to_string_lossy(),
        ],
    );
    fs::remove_file(task.join(NOTES_PATH).join(VAULT_FILE)).unwrap();
    t.fake.side().known.push(task.clone());
    let overview = notes.team_overview(&meta, &task, UNTITLED).unwrap();
    assert!(
        matches!(&overview, TeamOverview::TeamUnlocked { notes, .. } if notes.len() == 1),
        "{overview:?}"
    );

    // `.hangar` as a link to a team vault elsewhere: refused, Hangar not asked.
    let linked = committed_repo(&t.dir.path().join("linked"));
    if crate::test_support::make_dir_link(&t.repo.join(".hangar"), &linked.join(".hangar")) {
        let asked = t.fake.count(STATUS_PATH);
        assert!(matches!(
            notes.team_overview(&meta, &linked, UNTITLED),
            Err(VaultError::UnsafeFolder)
        ));
        assert_eq!(t.fake.count(STATUS_PATH), asked);
    }
    assert_eq!(keys.calls(), 0);
}

/// A team's notes that do not open here show the group's line; the answer's shape is the one
/// the window parses (`parseTeamOverview` in `src/sharedNotes.ts`).
#[test]
fn a_team_that_does_not_open_shows_its_line() {
    let Some(t) = team("overview-lines") else {
        return;
    };
    t.put(NOTE, "Plan", "first");
    let meta = meta_in(t.dir.path());
    let (notes, _) = fresh(&t.dir.path().join("app"), &t.client);
    let open = notes.team_overview(&meta, &t.repo, UNTITLED).unwrap();
    let json = serde_json::to_value(&open).unwrap();
    assert_eq!(json["state"], "teamUnlocked");
    assert_eq!(json["save"], "ok");
    assert_eq!(json["unreadable"], 0);
    assert_eq!(json["notes"][0]["title"], "Plan");
    assert_eq!(json["notes"][0]["oldKey"], false);
    assert_eq!(json["notes"][0]["color"], "lemon");
    assert_eq!(json["notes"][0]["onDesktop"], false);

    t.fake.side().locked = Some(LockedReason::Link);
    assert_eq!(
        serde_json::to_value(notes.team_overview(&meta, &t.repo, UNTITLED).unwrap()).unwrap(),
        serde_json::json!({ "state": "team", "reason": "notLinked" })
    );
    t.fake.side().locked = None;
    // Hangar quits: its endpoint.json goes with it.
    fs::remove_file(hangar_dir(&t.dir).join(crate::channel::ENDPOINT_FILE)).unwrap();
    assert_eq!(
        notes.team_overview(&meta, &t.repo, UNTITLED).unwrap(),
        TeamOverview::Team {
            reason: TeamReason::HangarNotRunning
        }
    );
    assert_eq!(
        serde_json::to_value(TeamOverview::NotTeam).unwrap(),
        serde_json::json!({ "state": "notTeam" })
    );
    assert_eq!(
        serde_json::to_value(TeamOverview::TeamFailed { error: "io" }).unwrap(),
        serde_json::json!({ "state": "teamFailed", "error": "io" })
    );
    // The title the window names for untitled notes is checked like a status's.
    assert!(matches!(
        notes.team_overview(&meta, &t.repo, ""),
        Err(VaultError::InvalidTitle(_))
    ));
}

/// Security review H1: the window's text for a note whose own title is refused is used for the
/// answer only. The scan cache keeps no title for such a note, each reader shows its own, and a
/// copy named after it gets the store's own text, as before the overview.
#[test]
fn the_overviews_untitled_text_stays_out_of_the_cache() {
    let Some(t) = team("overview-untitled") else {
        return;
    };
    // A title the app refuses: shown as "untitled" by whoever reads it.
    t.put(NOTE, " ", "body");
    let meta = meta_in(t.dir.path());
    let (notes, _) = fresh(&t.dir.path().join("app"), &t.client);
    let overview = notes
        .team_overview(&meta, &t.repo, "Placeholder A")
        .unwrap();
    let TeamOverview::TeamUnlocked { notes: rows, .. } = &overview else {
        panic!("{overview:?}");
    };
    assert_eq!(rows[0].title, "Placeholder A");
    let path = notes
        .cached_project(&t.repo)
        .unwrap()
        .dir
        .join(format!("{NOTE}{NOTE_EXTENSION}"));
    assert_eq!(notes.cached_title(&path), None, "no window text cached");

    // The status reads the same cached verdict, under its own text.
    let opens = t.fake.count(OPEN_PATH);
    assert!(matches!(
        notes.status(&t.repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::TeamUnlocked { .. }
    ));
    let listed = notes.list(&t.repo).unwrap();
    assert_eq!(listed[0].title, UNTITLED);
    assert_eq!(t.fake.count(OPEN_PATH), opens, "the cache was used");

    // The file turns unreadable while its page is open: the text becomes a copy named by the
    // store's own text, never by the overview's.
    let version = t.version(NOTE);
    fs::write(note_path(&t.repo, NOTE), b"not a note\n").unwrap();
    let saved = notes
        .save(&t.repo, NOTE, "kept text", &version, LABEL)
        .unwrap();
    let Saved::SavedAsCopy { title, .. } = saved else {
        panic!("{saved:?}");
    };
    assert_eq!(title, format!("{UNTITLED} ({LABEL}, Ada)"));
}
