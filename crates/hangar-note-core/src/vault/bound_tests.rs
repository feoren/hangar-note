//! Which vaults the person confirmed for a repository (`bound.rs`): a `vault.json` of another
//! vault is never opened, written or resolved by itself, also when this computer holds its key.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hangar_team_crypto::notes::{self as crypto, VaultId};

use super::format::{NOTES_PATH, VAULT_FILE};
use super::keychain::MemoryKeyStore;
use super::team_tests::{team, NOTE};
use super::tests::{
    commit_notes, committed_repo, enabled, git_fails, git_ok, note_path, system_git, unmerged,
    vault_of, LABEL, UNTITLED,
};
use super::*;
use crate::meta::{MetaStore, MetaWrites};
use crate::test_support::TempDir;

/// Another project of the same person with a vault of its own, whose key therefore lies in the
/// same keychain: its folder.
fn other_project(dir: &Path, notes: &SharedNotes) -> PathBuf {
    let repo = committed_repo(&dir.join("elsewhere"));
    notes.prepare(&repo).unwrap();
    notes.enable(&repo, LABEL, UNTITLED).unwrap();
    repo
}

/// The bytes of every file below `.hangar/notes`, by name.
fn files(repo: &Path) -> Vec<(String, Vec<u8>)> {
    let mut all: Vec<(String, Vec<u8>)> = fs::read_dir(repo.join(NOTES_PATH))
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().into_string().unwrap(),
                fs::read(entry.path()).unwrap(),
            )
        })
        .collect();
    all.sort();
    all
}

fn swap_vault(from: &Path, to: &Path) {
    let file = |repo: &Path| repo.join(NOTES_PATH).join(VAULT_FILE);
    fs::copy(file(from), file(to)).unwrap();
}

#[test]
fn a_vault_swapped_in_from_another_project_is_not_opened_or_written() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-bound-swap");
    let (repo, notes, _, _) = enabled(dir.path());
    let own = notes.create(&repo, "Own").unwrap();
    let elsewhere = other_project(dir.path(), &notes);
    swap_vault(&elsewhere, &repo);
    let before = files(&repo);
    let status = notes.status(&repo, LABEL, UNTITLED).unwrap();
    assert!(
        !matches!(status, SharedStatus::Unlocked { .. }),
        "{status:?}"
    );
    assert!(notes.list(&repo).is_err());
    assert!(notes.create(&repo, "New").is_err());
    assert!(notes.read(&repo, &own.id).is_err());
    assert_eq!(files(&repo), before);
}

#[test]
fn a_conflict_with_a_vault_not_confirmed_here_is_left_alone() {
    if system_git().is_none() {
        return;
    }
    // The lower id wins a resolution, so both orders are tried until each was seen.
    let (mut lower, mut higher) = (false, false);
    for round in 0..40 {
        if lower && higher {
            break;
        }
        let dir = TempDir::new(&format!("vault-bound-conflict-{round}"));
        let repo = committed_repo(dir.path());
        git_ok(&repo, &["branch", "other"]);
        let (notes, _) = super::tests::store(dir.path());
        notes.prepare(&repo).unwrap();
        notes.enable(&repo, LABEL, UNTITLED).unwrap();
        let note = notes.create(&repo, "Own").unwrap();
        commit_notes(&repo, "own notes");
        let own = vault_of(&repo).vault;
        let elsewhere = other_project(dir.path(), &notes);
        let foreign = vault_of(&elsewhere).vault;
        if own < foreign {
            higher = true;
        } else {
            lower = true;
        }
        git_ok(&repo, &["checkout", "-q", "other"]);
        fs::create_dir_all(repo.join(NOTES_PATH)).unwrap();
        for name in [".gitattributes", "README.md", "vault.json"] {
            let source = elsewhere.join(NOTES_PATH).join(name);
            if source.exists() {
                fs::copy(source, repo.join(NOTES_PATH).join(name)).unwrap();
            }
        }
        commit_notes(&repo, "a vault from elsewhere");
        git_ok(&repo, &["checkout", "-q", "main"]);
        git_fails(&repo, &["merge", "other"]);
        let before = files(&repo);
        let conflicts = unmerged(&repo).len();
        assert!(conflicts > 0);
        notes.status(&repo, LABEL, UNTITLED).unwrap();
        assert_eq!(files(&repo), before);
        assert_eq!(unmerged(&repo).len(), conflicts);
        // Git keeps this side's file, so the own notes stay open meanwhile.
        assert_eq!(notes.read(&repo, &note.id).unwrap().title, "Own");
        assert!(note_path(&repo, &note.id).exists());
    }
}

fn changed_to(repo: &Path) -> SharedStatus {
    SharedStatus::Changed {
        vault: vault_of(repo).vault.to_hex(),
    }
}

fn is_unlocked(status: &SharedStatus) -> bool {
    matches!(status, SharedStatus::Unlocked { .. })
}

/// Every way to open notes refuses with a code of its own, and a yes covers only the vault that
/// was shown.
#[test]
fn a_changed_vault_opens_only_after_a_yes_to_that_very_vault() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-bound-accept");
    let (repo, notes, _, _) = enabled(dir.path());
    let own = vault_of(&repo).vault.to_hex();
    let elsewhere = other_project(dir.path(), &notes);
    swap_vault(&elsewhere, &repo);
    assert_eq!(
        notes.status(&repo, LABEL, UNTITLED).unwrap(),
        changed_to(&repo)
    );
    assert_eq!(notes.list(&repo).unwrap_err().code(), UNCONFIRMED_CODE);
    assert_eq!(notes.vault_id(&repo).unwrap_err().code(), UNCONFIRMED_CODE);
    assert!(matches!(
        notes.open_cached(&repo),
        Err(VaultError::Unconfirmed)
    ));
    // The yes was given for what the window showed before: nothing is confirmed.
    for shown in [own.as_str(), "", "not an id"] {
        assert_eq!(
            notes.accept(&repo, shown, LABEL, UNTITLED).unwrap(),
            changed_to(&repo)
        );
    }
    let shown = vault_of(&repo).vault.to_hex();
    assert!(is_unlocked(
        &notes.accept(&repo, &shown, LABEL, UNTITLED).unwrap()
    ));
    notes.create(&repo, "New").unwrap();
}

/// The right code is a yes; a wrong one, or the code of another vault, is not.
#[test]
fn the_right_code_confirms_a_changed_vault() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-bound-code");
    let (repo, notes, _, own_code) = enabled(dir.path());
    let elsewhere = committed_repo(&dir.path().join("elsewhere"));
    let code = notes.prepare(&elsewhere).unwrap().to_string();
    notes.enable(&elsewhere, LABEL, UNTITLED).unwrap();
    swap_vault(&elsewhere, &repo);
    assert_eq!(
        notes.unlock(&repo, &own_code, LABEL, UNTITLED).unwrap(),
        Unlock::WrongCode
    );
    assert_eq!(
        notes.status(&repo, LABEL, UNTITLED).unwrap(),
        changed_to(&repo)
    );
    assert!(matches!(
        notes.unlock(&repo, &code, LABEL, UNTITLED).unwrap(),
        Unlock::Unlocked { status } if is_unlocked(&status)
    ));
}

/// Once both are confirmed, the conflict is settled as before.
#[test]
fn a_conflict_between_confirmed_vaults_is_still_resolved() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-bound-both");
    let repo = committed_repo(dir.path());
    let (notes, _) = super::tests::store(dir.path());
    git_ok(&repo, &["branch", "other"]);
    for (branch, title) in [("main", "Main"), ("other", "Other")] {
        git_ok(&repo, &["checkout", "-q", branch]);
        notes.prepare(&repo).unwrap();
        notes.enable(&repo, LABEL, UNTITLED).unwrap();
        notes.create(&repo, title).unwrap();
        commit_notes(&repo, title);
    }
    git_ok(&repo, &["checkout", "-q", "main"]);
    git_fails(&repo, &["merge", "other"]);
    assert!(is_unlocked(&notes.status(&repo, LABEL, UNTITLED).unwrap()));
    assert!(unmerged(&repo).is_empty());
    assert_eq!(notes.list(&repo).unwrap().len(), 2);
}

/// A record that says nothing usable is never "the first vault": the open vault is asked about
/// once more, and the yes writes the record anew.
#[test]
fn an_unusable_record_confirms_nothing() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-bound-record");
    let (repo, notes, _, _) = enabled(dir.path());
    let id = vault_of(&repo).vault.to_hex();
    let path = notes.bound_path_for_test(&repo);
    let good = fs::read_to_string(&path).unwrap();
    assert!(good.contains(&id) && !good.contains("repo"), "{good}");
    let broken: [Vec<u8>; 7] = [
        Vec::new(),
        b"{".to_vec(),
        format!(r#"{{"version":2,"vaults":["{id}"]}}"#).into_bytes(),
        br#"{"version":1}"#.to_vec(),
        br#"{"version":1,"vaults":[]}"#.to_vec(),
        format!(r#"{{"version":1,"vaults":["{id}","x"]}}"#).into_bytes(),
        vec![b' '; 100 * 1024],
    ];
    for bytes in broken {
        fs::write(&path, &bytes).unwrap();
        assert_eq!(
            notes.status(&repo, LABEL, UNTITLED).unwrap(),
            changed_to(&repo)
        );
        assert!(notes.list(&repo).is_err());
        // Asking never repairs it.
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert!(is_unlocked(
            &notes.accept(&repo, &id, LABEL, UNTITLED).unwrap()
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), good);
    }
    // A folder in its place: still nothing confirmed, and no yes can be kept.
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert_eq!(
        notes.status(&repo, LABEL, UNTITLED).unwrap(),
        changed_to(&repo)
    );
    assert!(notes.accept(&repo, &id, LABEL, UNTITLED).is_err());
}

/// Notes from before the record, a new clone and a moved folder open without a question; every
/// worktree of a clone shares its record.
#[test]
fn the_first_vault_of_a_repository_is_taken_over_without_a_question() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-bound-first");
    let (repo, notes, keys, code) = enabled(dir.path());
    commit_notes(&repo, "notes");
    let id = vault_of(&repo).vault.to_hex();

    // From before the record: locked or open, the vault seen first is the repository's.
    fs::remove_file(notes.bound_path_for_test(&repo)).unwrap();
    assert!(is_unlocked(&notes.status(&repo, LABEL, UNTITLED).unwrap()));
    assert!(fs::read_to_string(notes.bound_path_for_test(&repo))
        .unwrap()
        .contains(&id));
    // A sticky note or the local channel opens notes without a status.
    fs::remove_file(notes.bound_path_for_test(&repo)).unwrap();
    assert!(notes.list(&repo).unwrap().is_empty());
    assert!(notes.bound_path_for_test(&repo).is_file());

    // A task worktree shares the record of its clone.
    let task = dir.path().join("task");
    git_ok(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "task",
            task.to_str().unwrap(),
        ],
    );
    assert_eq!(
        notes.bound_path_for_test(&task),
        notes.bound_path_for_test(&repo)
    );
    assert!(is_unlocked(&notes.status(&task, LABEL, UNTITLED).unwrap()));

    // A new clone, on a computer without the key: the usual question for the code, then open.
    let clone = dir.path().join("clone");
    git_ok(
        dir.path(),
        &[
            "clone",
            "-q",
            repo.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    let (colleague, _) = super::tests::store(&dir.path().join("colleague"));
    assert_eq!(
        colleague.status(&clone, LABEL, UNTITLED).unwrap(),
        SharedStatus::Locked {
            reason: LockReason::NeedsCode
        }
    );
    assert!(matches!(
        colleague.unlock(&clone, &code, LABEL, UNTITLED).unwrap(),
        Unlock::Unlocked { .. }
    ));

    // A moved folder: another place, no record there yet.
    let moved = dir.path().join("moved");
    fs::rename(&clone, &moved).unwrap();
    let again = SharedNotes::new(&dir.path().join("app"), keys);
    assert!(is_unlocked(&again.status(&moved, LABEL, UNTITLED).unwrap()));
}

/// The first vault seen while it is still locked counts too: swapping it afterwards is noticed.
#[test]
fn a_vault_first_seen_locked_is_remembered() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-bound-locked");
    let (repo, _, _, _) = enabled(dir.path());
    let (colleague, _) = super::tests::store(&dir.path().join("colleague"));
    colleague.status(&repo, LABEL, UNTITLED).unwrap();
    let elsewhere = other_project(dir.path(), &colleague);
    swap_vault(&elsewhere, &repo);
    assert_eq!(
        colleague.status(&repo, LABEL, UNTITLED).unwrap(),
        changed_to(&repo)
    );
}

/// A colleague who gives the vault a new code keeps its id: nobody is asked.
#[test]
fn a_new_code_for_the_same_vault_asks_nothing() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-bound-new-code");
    let (repo, notes, _, code) = enabled(dir.path());
    let vault = vault_of(&repo);
    let VaultMode::Solo { code_slot } = &vault.mode else {
        panic!("solo");
    };
    let old = hangar_team_crypto::notes::NotesRecoveryCode::parse(&code).unwrap();
    let ring = hangar_team_crypto::notes::open_code_slot(code_slot, &vault.vault, &old).unwrap();
    let mut entropy = hangar_team_crypto::OsEntropy;
    let new = hangar_team_crypto::notes::NotesRecoveryCode::generate(&mut entropy).unwrap();
    let slot =
        hangar_team_crypto::notes::seal_code_slot(&ring, &vault.vault, &new, &mut entropy).unwrap();
    let text = super::format::vault_json(&Vault {
        vault: vault.vault,
        mode: VaultMode::Solo { code_slot: slot },
    });
    fs::write(repo.join(NOTES_PATH).join(VAULT_FILE), text).unwrap();
    assert!(is_unlocked(&notes.status(&repo, LABEL, UNTITLED).unwrap()));
}

/// The search and the overview of all teams never open what was not confirmed, and never record
/// anything themselves.
#[test]
fn the_search_leaves_a_changed_vault_out() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-bound-search");
    let (repo, notes, _, _) = enabled(dir.path());
    let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
    notes.create(&repo, "marker-b7").unwrap();
    notes.status(&repo, LABEL, UNTITLED).unwrap();
    let find = || {
        let repo = repo.clone();
        notes
            .search("marker-b7", &meta, move |_| Some(repo.clone()))
            .len()
    };
    assert_eq!(find(), 1);
    // The record gone while the folder counts as open in this run.
    let record = notes.bound_path_for_test(&repo);
    let bytes = fs::read(&record).unwrap();
    fs::remove_file(&record).unwrap();
    assert_eq!(find(), 0);
    assert!(!record.exists());
    fs::write(&record, bytes).unwrap();
    assert_eq!(find(), 1);
}

/// A solo vault that becomes the team's keeps its id, so nobody is asked; another team's vault in
/// its place is asked about before Hangar is, and is not marked as a team's.
#[test]
fn a_vault_that_moves_to_the_team_asks_nothing_and_another_teams_does() {
    let Some(t) = team("vault-bound-team") else {
        return;
    };
    let path = t.repo.join(NOTES_PATH).join(VAULT_FILE);
    let team_file = fs::read(&path).unwrap();
    let id = vault_of(&t.repo).vault;
    // Its solo days: seen here first with that id.
    let entropy = &mut hangar_team_crypto::OsEntropy;
    let ring = hangar_team_crypto::notes::KeyRing::generate(entropy).unwrap();
    let code = hangar_team_crypto::notes::NotesRecoveryCode::generate(entropy).unwrap();
    let code_slot = hangar_team_crypto::notes::seal_code_slot(&ring, &id, &code, entropy).unwrap();
    let solo = Vault {
        vault: id,
        mode: VaultMode::Solo { code_slot },
    };
    fs::write(&path, super::format::vault_json(&solo)).unwrap();
    assert_eq!(
        t.notes.status(&t.repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Locked {
            reason: LockReason::NeedsCode
        }
    );
    fs::write(&path, &team_file).unwrap();
    assert!(matches!(
        t.notes.status(&t.repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::TeamUnlocked { .. }
    ));

    let other = VaultId::generate(entropy).unwrap();
    let foreign = Vault {
        vault: other,
        mode: VaultMode::Team {
            team: "8899aabbccddeeff".to_owned(),
        },
    };
    fs::write(&path, super::format::vault_json(&foreign)).unwrap();
    assert_eq!(
        t.notes.status(&t.repo, LABEL, UNTITLED).unwrap(),
        changed_to(&t.repo)
    );
    let meta = MetaStore::open(&t.dir.path().join("meta.json"), MetaWrites::Allowed);
    assert_eq!(
        t.notes.team_overview(&meta, &t.repo, UNTITLED).unwrap(),
        TeamOverview::Team {
            reason: TeamReason::Changed
        }
    );
    assert!(!t.notes.team_marked(&other).unwrap());
}

/// A yes to other notes is no yes to the ones before: they are asked about again, and a later
/// conflict between the two is left to the person, whichever id sorts first.
#[test]
fn a_yes_to_another_vault_takes_back_the_yes_to_the_one_before() {
    if system_git().is_none() {
        return;
    }
    // The lower id wins a resolution: only a foreign vault with the lower id could take over.
    for round in 0..40 {
        let dir = TempDir::new(&format!("vault-bound-replaced-{round}"));
        let (repo, notes, _, _) = enabled(dir.path());
        let own = vault_of(&repo);
        let elsewhere = other_project(dir.path(), &notes);
        let foreign = vault_of(&elsewhere);
        if own.vault < foreign.vault {
            continue;
        }
        let note = notes.create(&repo, "Own").unwrap();
        commit_notes(&repo, "own notes");
        let aside = dir.path().join("aside.json");
        fs::copy(repo.join(NOTES_PATH).join(VAULT_FILE), &aside).unwrap();
        swap_vault(&elsewhere, &repo);
        let shown = foreign.vault.to_hex();
        assert!(is_unlocked(
            &notes.accept(&repo, &shown, LABEL, UNTITLED).unwrap()
        ));
        fs::copy(&aside, repo.join(NOTES_PATH).join(VAULT_FILE)).unwrap();
        assert_eq!(
            notes.status(&repo, LABEL, UNTITLED).unwrap(),
            changed_to(&repo)
        );

        git_ok(&repo, &["checkout", "-q", "-b", "other", "HEAD~1"]);
        fs::create_dir_all(repo.join(NOTES_PATH)).unwrap();
        swap_vault(&elsewhere, &repo);
        commit_notes(&repo, "a vault from elsewhere");
        git_ok(&repo, &["checkout", "-q", "main"]);
        git_fails(&repo, &["merge", "other"]);
        let before = files(&repo);
        notes.status(&repo, LABEL, UNTITLED).unwrap();
        assert_eq!(files(&repo), before);
        assert!(!unmerged(&repo).is_empty());
        let sealed = fs::read(note_path(&repo, &note.id)).unwrap();
        let opens = |vault: &VaultId| {
            let ring = notes.ring(vault).unwrap();
            crypto::open_note(&ring, vault, &note.id, &sealed).is_ok()
        };
        assert!(opens(&own.vault) && !opens(&foreign.vault));
        return;
    }
    panic!("no foreign vault with the lower id in 40 rounds");
}

fn forget_record(notes: &SharedNotes, repo: &Path) {
    fs::remove_file(notes.bound_path_for_test(repo)).unwrap();
}

/// The first start with the record, or a new clone: a vault that does not open the notes lying
/// beside it was swapped in before anything was recorded, so it is asked about.
#[test]
fn a_vault_already_swapped_before_the_first_record_is_asked_about() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-bound-early");
    let (repo, notes, _, _) = enabled(dir.path());
    notes.create(&repo, "Own").unwrap();
    let elsewhere = other_project(dir.path(), &notes);
    swap_vault(&elsewhere, &repo);
    let before = files(&repo);
    forget_record(&notes, &repo);
    // Every way in, not only the status: a sticky note opens without one.
    assert_eq!(notes.list(&repo).unwrap_err().code(), UNCONFIRMED_CODE);
    assert!(notes.create(&repo, "New").is_err());
    assert_eq!(
        notes.status(&repo, LABEL, UNTITLED).unwrap(),
        changed_to(&repo)
    );
    assert!(!notes.bound_path_for_test(&repo).exists());
    assert_eq!(files(&repo), before);
}

/// Notes that all belong to the vault open without a question, also in a new clone; without the
/// key nothing is recorded, since nothing says yet whose vault it is.
#[test]
fn a_first_vault_with_its_own_notes_opens_without_a_question() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-bound-fits");
    let (repo, notes, _, code) = enabled(dir.path());
    notes.create(&repo, "One").unwrap();
    notes.create(&repo, "Two").unwrap();
    commit_notes(&repo, "notes");
    forget_record(&notes, &repo);
    assert_eq!(notes.list(&repo).unwrap().len(), 2);
    let clone = dir.path().join("clone");
    git_ok(
        dir.path(),
        &[
            "clone",
            "-q",
            repo.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    assert!(is_unlocked(&notes.status(&clone, LABEL, UNTITLED).unwrap()));

    let (colleague, _) = super::tests::store(&dir.path().join("colleague"));
    assert_eq!(
        colleague.status(&clone, LABEL, UNTITLED).unwrap(),
        SharedStatus::Locked {
            reason: LockReason::NeedsCode
        }
    );
    assert_eq!(colleague.list(&clone).unwrap_err().code(), "locked");
    assert!(!colleague.bound_path_for_test(&clone).exists());
    assert!(matches!(
        colleague.unlock(&clone, &code, LABEL, UNTITLED).unwrap(),
        Unlock::Unlocked { status } if is_unlocked(&status)
    ));
}

/// One damaged file costs the rightful owner one question, not the notes.
#[test]
fn a_damaged_note_costs_one_yes_at_most() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-bound-damaged");
    let (repo, notes, _, _) = enabled(dir.path());
    let good = notes.create(&repo, "Good").unwrap();
    let bad = notes.create(&repo, "Bad").unwrap();
    fs::write(note_path(&repo, &bad.id), b"marker").unwrap();
    forget_record(&notes, &repo);
    assert_eq!(
        notes.status(&repo, LABEL, UNTITLED).unwrap(),
        changed_to(&repo)
    );
    let shown = vault_of(&repo).vault.to_hex();
    assert!(is_unlocked(
        &notes.accept(&repo, &shown, LABEL, UNTITLED).unwrap()
    ));
    assert!(is_unlocked(&notes.status(&repo, LABEL, UNTITLED).unwrap()));
    assert_eq!(notes.read(&repo, &good.id).unwrap().title, "Good");
}

/// A team vault is judged through Hangar: its own notes open without a question, notes of
/// another vault beside it are asked about, and without Hangar nothing is decided.
#[test]
fn a_first_team_vault_is_judged_by_its_notes() {
    let Some(t) = team("vault-bound-team-first") else {
        return;
    };
    t.put(NOTE, "Plan", "first");
    let silent = SharedNotes::new(
        &t.dir.path().join("silent"),
        Arc::new(MemoryKeyStore::default()),
    );
    assert_eq!(
        silent.status(&t.repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Team {
            reason: TeamReason::HangarNotRunning
        }
    );
    assert!(!silent.bound_path_for_test(&t.repo).exists());
    let meta = MetaStore::open(&t.dir.path().join("meta.json"), MetaWrites::Allowed);
    let overview = || t.notes.team_overview(&meta, &t.repo, UNTITLED).unwrap();
    assert!(matches!(overview(), TeamOverview::TeamUnlocked { .. }));
    assert!(matches!(
        t.notes.status(&t.repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::TeamUnlocked { .. }
    ));

    let elsewhere = other_project(t.dir.path(), &t.notes);
    let foreign = t.notes.create(&elsewhere, "Other").unwrap();
    fs::copy(
        note_path(&elsewhere, &foreign.id),
        note_path(&t.repo, &foreign.id),
    )
    .unwrap();
    forget_record(&t.notes, &t.repo);
    assert_eq!(
        overview(),
        TeamOverview::Team {
            reason: TeamReason::Changed
        }
    );
    assert_eq!(
        t.notes.status(&t.repo, LABEL, UNTITLED).unwrap(),
        changed_to(&t.repo)
    );
}
