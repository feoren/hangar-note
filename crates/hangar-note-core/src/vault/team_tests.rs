//! Team vaults end to end (ADR 0022): real Git repositories under `tests/.tmp/`, the shared notes
//! store, the team client and a fake Hangar in the test (`to_hangar/team_fake.rs`) that holds the
//! team's ring, applies the save rule and keeps the seen ledger. No real Hangar, keychain or
//! `endpoint.json` is touched.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use hangar_team_crypto::notes::{self as crypto, KeyRing, NotesRecoveryCode, VaultId};
use hangar_team_crypto::OsEntropy;
use zeroize::Zeroizing;

use super::format::*;
use super::keychain::MemoryKeyStore;
use super::tests::{
    commit_notes, committed_repo, git_fails, git_ok, git_out, note_path, system_git, unmerged,
    LABEL, UNTITLED,
};
use super::versions;
use super::*;
use crate::history::VersionKind;
use crate::meta::{MetaStore, MetaWrites};
use crate::test_support::TempDir;
use crate::to_hangar::team::{LockedReason, TeamClient};
use crate::to_hangar::team_fake::{FakeTeam, Proving, Side};

pub(super) const NOTE: &str = "00112233-4455-4677-8899-aabbccddeeff";

pub(super) struct Team {
    pub(super) dir: TempDir,
    pub(super) repo: PathBuf,
    pub(super) vault: VaultId,
    pub(super) fake: FakeTeam,
    pub(super) client: Arc<TeamClient>,
    pub(super) notes: SharedNotes,
    /// The earlier versions of the notes (ADR 0023), in the test's data folder.
    history: Arc<crate::history::HistoryStore>,
}

pub(super) fn hangar_dir(dir: &TempDir) -> PathBuf {
    let hangar = dir.path().join("hangar");
    fs::create_dir_all(&hangar).unwrap();
    hangar
}

/// A committed repository with a team vault, and a fake Hangar that knows its folder.
pub(super) fn team(name: &str) -> Option<Team> {
    system_git()?;
    let dir = TempDir::new(name);
    let repo = committed_repo(dir.path());
    let vault = VaultId::generate(&mut OsEntropy).unwrap();
    let folder = repo.join(NOTES_PATH);
    fs::create_dir_all(&folder).unwrap();
    let file = Vault {
        vault,
        mode: VaultMode::Team {
            team: "0011223344556677".to_owned(),
        },
    };
    fs::write(folder.join(VAULT_FILE), vault_json(&file)).unwrap();
    // As Hangar turns a vault on: Git never merges or diffs the sealed files as text.
    fs::write(folder.join(ATTRIBUTES_FILE), ATTRIBUTES).unwrap();
    let fake = FakeTeam::start(
        &hangar_dir(&dir),
        Proving::Honest,
        Side::new(vault, vec![repo.clone()]),
    );
    let client = Arc::new(TeamClient::new(Some(hangar_dir(&dir))));
    let history = Arc::new(crate::history::HistoryStore::open(
        &dir.path().join("app").join(crate::history::HISTORY_DIR),
    ));
    let notes = SharedNotes::new(&dir.path().join("app"), Arc::new(MemoryKeyStore::default()))
        .with_team(client.clone())
        .with_history(history.clone());
    Some(Team {
        dir,
        repo,
        vault,
        fake,
        client,
        notes,
        history,
    })
}

fn plain(title: &str, updated: u64, by: &str, body: &str) -> Vec<u8> {
    encode_plain(&Plain {
        meta: NoteMeta {
            v: 1,
            title: title.to_owned(),
            created: 1_700_000_000_000,
            updated,
            by: by.to_owned(),
        },
        body: Zeroizing::new(body.to_owned()),
    })
    .unwrap()
    .to_vec()
}

impl Team {
    /// A note another member wrote, sealed with the team's newest key.
    pub(super) fn put(&self, id: &str, title: &str, body: &str) -> Vec<u8> {
        let file = self
            .fake
            .side()
            .seal_file(id, &plain(title, 1_700_000_000_000, "Bob", body));
        fs::write(note_path(&self.repo, id), &file).unwrap();
        file
    }

    pub(super) fn file(&self, id: &str) -> Vec<u8> {
        fs::read(note_path(&self.repo, id)).unwrap()
    }

    fn status(&self) -> SharedStatus {
        self.notes.status(&self.repo, LABEL, UNTITLED).unwrap()
    }

    pub(super) fn version(&self, id: &str) -> String {
        self.notes.read(&self.repo, id).unwrap().version
    }
}

fn unlocked(save: SaveRule) -> impl Fn(&SharedStatus) -> bool {
    move |status| matches!(status, SharedStatus::TeamUnlocked { save: got, .. } if *got == save)
}

#[test]
fn team_notes_open_and_save_through_hangar() {
    let Some(t) = team("team-open-save") else {
        return;
    };
    t.put(NOTE, "Plan", "first");
    let status = t.status();
    assert!(unlocked(SaveRule::Ok)(&status), "{status:?}");
    assert_eq!(
        serde_json::to_value(&status).unwrap()["state"],
        "teamUnlocked"
    );
    let rows = t.notes.list(&t.repo).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].title.as_str(), rows[0].old_key), ("Plan", false));
    let note = t.notes.read(&t.repo, NOTE).unwrap();
    assert_eq!(note.text, "first");

    // A save is the person's own write: sealed by Hangar under the newest key, `by` set by it.
    let saved = t
        .notes
        .save(&t.repo, NOTE, "second", &note.version, LABEL)
        .unwrap();
    assert!(matches!(saved, Saved::Saved { .. }));
    let (meta, body, old) = t.fake.plain_of(NOTE, &t.file(NOTE)).unwrap();
    assert_eq!(
        (meta["by"].as_str(), body.as_str(), old),
        (Some("Ada"), "second", false)
    );
    assert!(t.fake.knows(&t.file(NOTE)));

    // Create, rename, delete into the trash and restore under the same id.
    let created = t.notes.create(&t.repo, "Ideas").unwrap();
    assert!(t.fake.plain_of(&created.id, &t.file(&created.id)).is_some());
    let version = t
        .notes
        .rename(&t.repo, &created.id, "Ideas, renamed", &created.version)
        .unwrap();
    assert_eq!(
        t.notes.read(&t.repo, &created.id).unwrap().title,
        "Ideas, renamed"
    );
    t.notes.delete(&t.repo, &created.id, &version).unwrap();
    assert!(!note_path(&t.repo, &created.id).exists());
    let trash = t.notes.list_trash(&t.repo).unwrap();
    assert_eq!(trash.len(), 1);
    assert_eq!(trash[0].title, "Ideas, renamed");
    assert_eq!(t.notes.restore(&t.repo, &created.id).unwrap(), created.id);
    assert_eq!(t.notes.list(&t.repo).unwrap().len(), 2);
    // Nothing of a note went through the team routes as text.
    assert!(t
        .fake
        .seen()
        .iter()
        .all(|seen| !seen.body.contains("second") && !seen.body.contains("Ideas")));
}

#[test]
fn a_restore_whose_id_is_taken_again_is_sealed_under_a_new_id() {
    let Some(t) = team("team-restore") else {
        return;
    };
    t.put(NOTE, "Plan", "kept in the trash");
    t.notes.delete(&t.repo, NOTE, &t.version(NOTE)).unwrap();
    t.put(NOTE, "Plan", "made again elsewhere");
    let back = t.notes.restore(&t.repo, NOTE).unwrap();
    assert_ne!(back, NOTE);
    assert_eq!(
        t.notes.read(&t.repo, &back).unwrap().text,
        "kept in the trash"
    );
    assert_eq!(
        t.notes.read(&t.repo, NOTE).unwrap().text,
        "made again elsewhere"
    );

    // A trashed note under an old key that was never known is refused, as in Hangar.
    let other = "10112233-4455-4677-8899-aabbccddeeff";
    // Hangar does not count scans as known now (no verified log in this run), so reading the note
    // does not put it into the ledger.
    t.fake.side().scans_known = false;
    t.put(other, "Old", "old text");
    t.notes.delete(&t.repo, other, &t.version(other)).unwrap();
    t.fake.rotate();
    t.client.changed();
    t.put(other, "Old", "back again");
    let error = t.notes.restore(&t.repo, other).unwrap_err();
    assert_eq!(error.code(), OLD_KEY_CODE);
}

#[test]
fn old_keys_stay_marked_until_the_person_edits_or_hangar_knows_them() {
    let Some(t) = team("team-old-keys") else {
        return;
    };
    let known = "10112233-4455-4677-8899-aabbccddeeff";
    let unknown = "20112233-4455-4677-8899-aabbccddeeff";
    let known_file = t.put(known, "Known", "known text");
    t.fake.learn(&known_file);
    t.put(unknown, "Unknown", "unknown text");
    // A key rotation: Hangar says `team-changed`, the link counts it.
    t.fake.rotate();
    t.client.changed();
    t.fake.side().save = SaveRule::Renewing;
    assert!(unlocked(SaveRule::Renewing)(&t.status()));
    let marked = |t: &Team| {
        let mut rows: Vec<(String, bool)> = t
            .notes
            .list(&t.repo)
            .unwrap()
            .into_iter()
            .map(|row| (row.title, row.old_key))
            .collect();
        rows.sort();
        rows
    };
    assert_eq!(
        marked(&t),
        [("Known".to_owned(), true), ("Unknown".to_owned(), true)]
    );
    // Nothing is re-encrypted while saving is refused.
    assert_eq!(t.file(known), known_file);
    assert!(t.notes.read(&t.repo, unknown).unwrap().old_key);

    // Saving allowed again: the known note moves to the newest key with its text and `by`
    // unchanged; the unknown one keeps its mark.
    t.fake.side().save = SaveRule::Ok;
    assert!(unlocked(SaveRule::Ok)(&t.status()));
    assert_ne!(t.file(known), known_file);
    let (meta, body, old) = t.fake.plain_of(known, &t.file(known)).unwrap();
    assert_eq!(
        (meta["by"].as_str(), body.as_str(), old),
        (Some("Bob"), "known text", false)
    );
    assert_eq!(
        marked(&t),
        [("Known".to_owned(), false), ("Unknown".to_owned(), true)]
    );
    // Opening and listing never sealed it; an edit by the person does.
    let note = t.notes.read(&t.repo, unknown).unwrap();
    t.notes
        .save(&t.repo, unknown, "edited", &note.version, LABEL)
        .unwrap();
    assert!(!t.notes.read(&t.repo, unknown).unwrap().old_key);
}

#[test]
fn refusals_keep_the_file_and_name_the_reason() {
    let Some(t) = team("team-refusals") else {
        return;
    };
    t.put(NOTE, "Plan", "first");
    let version = t.version(NOTE);
    let before = t.file(NOTE);
    for (rule, code) in [
        (SaveRule::Renewing, RENEWING_CODE),
        (SaveRule::Stale, STALE_CODE),
    ] {
        t.fake.side().save = rule;
        let error = t
            .notes
            .save(&t.repo, NOTE, "not saved", &version, LABEL)
            .unwrap_err();
        assert_eq!(error.code(), code);
        assert_eq!(t.file(NOTE), before);
        assert!(unlocked(rule)(&t.status()));
    }
    t.fake.side().save = SaveRule::Ok;
    t.fake.side().limits[2] = 0;
    let error = t
        .notes
        .save(&t.repo, NOTE, "not saved", &version, LABEL)
        .unwrap_err();
    assert_eq!(error.code(), HANGAR_BUSY_CODE);
    assert_eq!(t.file(NOTE), before);
    t.fake.side().limits[2] = 120;
    t.client.changed();

    for (reason, line) in [
        (LockedReason::Team, TeamReason::NotMember),
        (LockedReason::Link, TeamReason::NotLinked),
        (LockedReason::Waiting, TeamReason::Waiting),
        (LockedReason::OldServer, TeamReason::OldServer),
    ] {
        t.fake.side().locked = Some(reason);
        assert_eq!(t.status(), SharedStatus::Team { reason: line });
        let error = t
            .notes
            .save(&t.repo, NOTE, "not saved", &version, LABEL)
            .unwrap_err();
        assert_eq!(error.code(), TEAM_LOCKED_CODE);
    }
    t.fake.side().locked = None;
    t.fake.side().known.clear();
    assert_eq!(
        t.status(),
        SharedStatus::Team {
            reason: TeamReason::UnknownFolder
        }
    );
    t.fake.side().known.push(t.repo.clone());
    t.fake.side().vault = VaultId::generate(&mut OsEntropy).unwrap();
    assert_eq!(
        t.status(),
        SharedStatus::Team {
            reason: TeamReason::Changed
        }
    );
    t.fake.side().outdated = true;
    assert_eq!(
        t.status(),
        SharedStatus::Team {
            reason: TeamReason::HangarOutdated
        }
    );
    assert_eq!(t.file(NOTE), before);
    assert_eq!(
        serde_json::to_value(t.status()).unwrap(),
        serde_json::json!({ "state": "team", "reason": "hangarOutdated" })
    );
}

#[test]
fn a_file_changed_meanwhile_becomes_a_copy_named_after_the_person() {
    let Some(t) = team("team-changed-file") else {
        return;
    };
    t.put(NOTE, "Plan", "first");
    let version = t.version(NOTE);
    // Another member saves the note while the editor holds it.
    let theirs = t.put(NOTE, "Plan", "theirs");
    let saved = t
        .notes
        .save(&t.repo, NOTE, "mine", &version, LABEL)
        .unwrap();
    let Saved::SavedAsCopy { id, title, .. } = saved else {
        panic!("{saved:?}");
    };
    assert_eq!(title, "Plan (other version, Ada)");
    assert_eq!(t.file(NOTE), theirs);
    let copy = t.notes.read(&t.repo, &id).unwrap();
    assert_eq!(
        (copy.title.as_str(), copy.text.as_str()),
        (title.as_str(), "mine")
    );
}

#[test]
fn without_hangar_the_team_area_says_so_and_writes_nothing() {
    let Some(t) = team("team-no-hangar") else {
        return;
    };
    t.put(NOTE, "Plan", "first");
    let version = t.version(NOTE);
    let before = t.file(NOTE);
    // Hangar quits: its endpoint.json goes with it.
    fs::remove_file(hangar_dir(&t.dir).join(crate::channel::ENDPOINT_FILE)).unwrap();
    assert_eq!(
        t.status(),
        SharedStatus::Team {
            reason: TeamReason::HangarNotRunning
        }
    );
    let error = t
        .notes
        .save(&t.repo, NOTE, "not saved", &version, LABEL)
        .unwrap_err();
    assert_eq!(error.code(), HANGAR_NOT_RUNNING_CODE);
    assert_eq!(t.file(NOTE), before);

    // Hangar starts again with new tokens and the same team: the notes open again.
    let ring: KeyRing = t.fake.side().ring.clone();
    let mut side = Side::new(t.vault, vec![t.repo.clone()]);
    side.ring = ring;
    let _again = FakeTeam::start(&hangar_dir(&t.dir), Proving::Honest, side);
    t.client.changed();
    assert!(unlocked(SaveRule::Ok)(&t.status()));
    t.notes
        .save(&t.repo, NOTE, "saved after the restart", &version, LABEL)
        .unwrap();
    assert_eq!(
        t.notes.read(&t.repo, NOTE).unwrap().text,
        "saved after the restart"
    );
}

#[test]
fn a_merge_conflict_of_team_notes_keeps_both_through_hangar() {
    let Some(t) = team("team-merge") else {
        return;
    };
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

    let SharedStatus::TeamUnlocked { resolved, .. } = t.status() else {
        panic!("unlocked");
    };
    assert_eq!(
        resolved,
        [ResolvedConflict {
            title: "Plan".to_owned(),
            copy: Some("Plan (other version, Ada)".to_owned()),
        }]
    );
    assert!(unmerged(&t.repo).is_empty());
    assert_eq!(t.notes.read(&t.repo, NOTE).unwrap().text, "ours, newer");
    let copy = t
        .notes
        .list(&t.repo)
        .unwrap()
        .into_iter()
        .find(|row| row.id != NOTE)
        .unwrap();
    assert_eq!(
        t.notes.read(&t.repo, &copy.id).unwrap().text,
        "theirs, older"
    );
    // The copy came from Hangar's `copy` seal, never from a ring of this process.
    assert!(t
        .fake
        .seen()
        .iter()
        .any(|seen| seen.body.contains("\"kind\":\"copy\"")));
}

/// A scan opens a team vault one `team/open` batch at a time (64 files): 130 notes are exactly 3
/// calls, and a scan of unchanged files asks Hangar nothing.
#[test]
fn a_scan_opens_in_batches_of_one_call() {
    let Some(t) = team("team-batches") else {
        return;
    };
    for n in 0..130u32 {
        t.put(
            &format!("00112233-4455-4677-8899-{n:012x}"),
            &format!("Note {n}"),
            "x",
        );
    }
    let before = t.fake.count(crate::to_hangar::team::OPEN_PATH);
    assert_eq!(t.notes.list(&t.repo).unwrap().len(), 130);
    assert_eq!(t.fake.count(crate::to_hangar::team::OPEN_PATH) - before, 3);
    assert_eq!(t.notes.list(&t.repo).unwrap().len(), 130);
    assert_eq!(t.fake.count(crate::to_hangar::team::OPEN_PATH) - before, 3);
}

/// A note whose `updated` lies in the future (another computer's clock) still saves: Hangar takes
/// only `created <= updated <= now + 24 h`, so the times are brought back to now.
#[test]
fn a_note_from_the_future_still_saves() {
    let Some(t) = team("team-future") else {
        return;
    };
    let later = crate::fsio::now_ms() + 48 * 3600 * 1000;
    let file = t.fake.side().seal_file(NOTE, &{
        let mut plain = plain("Plan", later, "Bob", "first");
        // `created` in the future too.
        let text = String::from_utf8(plain.clone()).unwrap();
        plain = text
            .replacen(
                "\"created\":1700000000000",
                &format!("\"created\":{later}"),
                1,
            )
            .into_bytes();
        plain
    });
    fs::write(note_path(&t.repo, NOTE), &file).unwrap();
    let version = t.version(NOTE);
    t.notes
        .save(&t.repo, NOTE, "second", &version, LABEL)
        .unwrap();
    let (meta, body, _) = t.fake.plain_of(NOTE, &t.file(NOTE)).unwrap();
    assert_eq!(body, "second");
    let now = crate::fsio::now_ms();
    assert!(meta["updated"].as_u64().unwrap() <= now);
    assert!(meta["created"].as_u64().unwrap() <= meta["updated"].as_u64().unwrap());
    let version = t.version(NOTE);
    t.notes
        .rename(&t.repo, NOTE, "Plan, renamed", &version)
        .unwrap();
}

/// A member who knows the conflict copy's id ahead (it is derived from the conflict) and puts a
/// file of their own there never makes the other side's text vanish: a copy that is not the
/// intended one leaves the conflict to Git.
#[test]
fn a_planted_conflict_copy_never_replaces_the_other_side() {
    let Some(t) = team("team-planted-copy") else {
        return;
    };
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
    let path = format!("{NOTES_PATH}/{NOTE}{NOTE_EXTENSION}");
    let stage = |n: u8| git_out(&t.repo, &["cat-file", "blob", &format!(":{n}:{path}")]);
    let sides = (Some(stage(2)), Some(stage(3)));
    let copy = super::conflict::copy_id(&t.vault, NOTE, &sides);
    t.put(&copy, "Plan (other version, Ada)", "planted text");

    let SharedStatus::TeamUnlocked { resolved, .. } = t.status() else {
        panic!("unlocked");
    };
    assert!(resolved.is_empty());
    // The conflict stays for Git, with the other side's text in its stage.
    assert_eq!(unmerged(&t.repo).len(), 1);
    let (_, body, _) = t.fake.plain_of(NOTE, &stage(3)).unwrap();
    assert_eq!(body, "theirs, older");
}

/// The search finds a team's notes by the titles the last scan cached (ADR 0022, "Search"): no
/// `team/open` for a search, no text, and nothing once Hangar's team state changed until a status
/// read the notes again.
#[test]
fn a_search_looks_at_cached_titles_only_and_asks_hangar_nothing() {
    let Some(t) = team("team-search") else {
        return;
    };
    let meta = crate::meta::MetaStore::open(
        &t.dir.path().join("meta.json"),
        crate::meta::MetaWrites::Allowed,
    );
    let other = "00112233-4455-4677-8899-000000000001";
    t.put(NOTE, "Marker-t9 plan", "body");
    t.put(other, "Second", "the text holds marker-t9");
    let key = crate::notes::folder_key(&crate::notes::NoteFolder::at(&t.repo)).unwrap();
    let resolve = |asked: &str| (asked == key).then(|| t.repo.clone());
    // Before a status opened the notes in this run: nothing.
    assert!(t.notes.search("marker-t9", &meta, resolve).is_empty());
    assert!(matches!(t.status(), SharedStatus::TeamUnlocked { .. }));
    let before = t.fake.count(crate::to_hangar::team::OPEN_PATH);
    let hits = t.notes.search("MARKER-T9", &meta, resolve);
    assert_eq!(t.fake.count(crate::to_hangar::team::OPEN_PATH), before);
    let ids: Vec<&str> = hits.iter().map(|hit| hit.id.as_str()).collect();
    assert_eq!(ids, [NOTE], "titles only, never the text");
    assert!(hits[0].excerpt.is_empty() && hits[0].in_title);
    // Hangar's team state changed (a new key, a new run): the cache no longer counts.
    t.client.changed();
    assert!(t.notes.search("marker-t9", &meta, resolve).is_empty());
    assert_eq!(t.fake.count(crate::to_hangar::team::OPEN_PATH), before);
}

/// ADR 0022, "Sticky notes and sending": a team note goes onto the desktop like a solo one, and
/// one under an old key reaches Hangar only once the person confirmed it (ADR 0002, condition 1).
#[test]
fn a_team_note_on_the_desktop_and_sent_keeps_its_old_key_question() {
    let Some(t) = team("team-desk-send") else {
        return;
    };
    let old = "30112233-4455-4677-8899-aabbccddeeff";
    t.put(old, "Old", "old words");
    t.fake.side().scans_known = false;
    t.fake.rotate();
    t.client.changed();
    assert!(unlocked(SaveRule::Ok)(&t.status()));
    let meta = crate::meta::MetaStore::open(
        &t.dir.path().join("meta.json"),
        crate::meta::MetaWrites::Allowed,
    );
    let key = "0123456789abcdef0123456789abcdef";
    let placed = desk::put_on_desktop(&t.notes, &meta, &t.repo, key, old).unwrap();
    assert_eq!(placed.title, "Old");
    assert!(placed.look.open);
    assert_eq!(placed.target.scope, looks::scope_of(&t.vault));
    assert!(desk::same_vault(&t.notes, &placed.target).unwrap());

    let source = desk::send_source(&t.notes, &t.repo, old).unwrap();
    assert!(source.old_key);
    assert_eq!(source.text.as_str(), "old words");
    assert!(!desk::may_send(source.old_key, false));
    assert!(desk::may_send(source.old_key, true));
    // Reading for the send sealed nothing: the mark stays until the person edits the note.
    assert!(t.notes.read(&t.repo, old).unwrap().old_key);
}

impl Team {
    fn save_text(&self, id: &str, text: &str) {
        let version = self.version(id);
        let saved = self
            .notes
            .save(&self.repo, id, text, &version, LABEL)
            .unwrap();
        assert!(matches!(saved, Saved::Saved { .. }), "{saved:?}");
    }

    fn meta(&self) -> crate::meta::MetaStore {
        crate::meta::MetaStore::open(
            &self.dir.path().join("meta.json"),
            crate::meta::MetaWrites::Allowed,
        )
    }

    /// The body of the last `team/open` Hangar received.
    fn last_open(&self) -> String {
        self.fake
            .seen()
            .iter()
            .rev()
            .find(|seen| seen.path == crate::to_hangar::team::OPEN_PATH)
            .map(|seen| seen.body.clone())
            .unwrap_or_default()
    }
}

/// ADR 0023: a team note keeps the sealed file a save replaced; the list costs Hangar one call
/// (the text now), a version one more, and after it the file now is opened again, so the last
/// file Hangar learned for the note is the one in the folder. Bringing one back is a `write` seal
/// of the person's against the version read, and the text now is kept first.
#[test]
fn a_team_notes_versions_open_through_hangar_and_come_back_by_a_write() {
    let Some(t) = team("team-versions") else {
        return;
    };
    let long = "marker-team-versions old line\n".repeat(50);
    let first = t.put(NOTE, "Plan", &long);
    t.save_text(NOTE, "short");
    let scope = looks::scope_of(&t.vault);
    let folder = t
        .dir
        .path()
        .join("app")
        .join(crate::history::HISTORY_DIR)
        .join(&scope)
        .join(NOTE);
    let names: Vec<String> = fs::read_dir(&folder)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(names[0].ends_with("-c.note"));
    assert_eq!(fs::read(folder.join(&names[0])).unwrap(), first);

    let meta = t.meta();
    let opens = t.fake.count(crate::to_hangar::team::OPEN_PATH);
    let page = versions::list(&t.notes, &meta, &t.repo, NOTE).unwrap();
    assert_eq!(t.fake.count(crate::to_hangar::team::OPEN_PATH), opens + 1);
    assert_eq!(page.text.as_str(), "short");
    assert_eq!(page.versions.len(), 1);
    let row = &page.versions[0];
    assert_eq!((row.preview.as_deref(), row.same), (None, false));

    let text = versions::read(&t.notes, &t.repo, NOTE, &row.id).unwrap();
    assert_eq!((text.text.as_str(), text.old_key), (long.as_str(), false));
    assert_eq!(t.fake.count(crate::to_hangar::team::OPEN_PATH), opens + 3);
    let now = crate::to_hangar::team::encode(&t.file(NOTE));
    assert!(
        t.last_open().contains(now.as_str()),
        "the file now goes last"
    );

    let seals = t.fake.count(crate::to_hangar::team::SEAL_PATH);
    let back = versions::restore(&t.notes, &meta, &t.repo, NOTE, &row.id, &page.version).unwrap();
    assert_eq!(back.text, long);
    assert!(!back.old_key);
    assert_eq!(t.fake.count(crate::to_hangar::team::SEAL_PATH), seals + 1);
    let (meta_line, body, old) = t.fake.plain_of(NOTE, &t.file(NOTE)).unwrap();
    assert_eq!(
        (meta_line["by"].as_str(), body.as_str(), old),
        (Some("Ada"), long.as_str(), false)
    );
    assert!(t.fake.knows(&t.file(NOTE)));
    // The text before is kept, so this can be undone.
    let again = versions::list(&t.notes, &meta, &t.repo, NOTE).unwrap();
    assert!(again
        .versions
        .iter()
        .any(|row| row.kind == VersionKind::Restore));
    // Neither a version's text nor the note's went to Hangar as text.
    assert!(t
        .fake
        .seen()
        .iter()
        .all(|seen| !seen.body.contains("marker-team-versions")));
}

/// ADR 0023: a version Hangar marks as sealed with an old key whose bytes it never learned is shown
/// but never brought back; a refused seal (`renewing`) writes nothing.
#[test]
fn a_team_version_under_an_unknown_old_key_is_shown_but_never_restored() {
    let Some(t) = team("team-versions-old-key") else {
        return;
    };
    // Hangar does not count scans as known now, so the other member's file is never learned.
    t.fake.side().scans_known = false;
    t.put(NOTE, "Plan", &"marker-old-key-version\n".repeat(80));
    t.save_text(NOTE, "mine");
    t.fake.rotate();
    t.client.changed();
    let meta = t.meta();
    let page = versions::list(&t.notes, &meta, &t.repo, NOTE).unwrap();
    let row = page.versions[0].clone();
    let text = versions::read(&t.notes, &t.repo, NOTE, &row.id).unwrap();
    assert!(text.old_key);
    let before = t.file(NOTE);
    let refused =
        versions::restore(&t.notes, &meta, &t.repo, NOTE, &row.id, &page.version).unwrap_err();
    assert_eq!(refused.code(), OLD_KEY_CODE);
    assert_eq!(t.file(NOTE), before);

    // A version under the newest key, while Hangar's save rule refuses: nothing written.
    t.fake.side().scans_known = true;
    t.save_text(NOTE, &"marker-newest\n".repeat(80));
    t.save_text(NOTE, "later");
    let page = versions::list(&t.notes, &meta, &t.repo, NOTE).unwrap();
    let newest = page
        .versions
        .iter()
        .find(|row| row.kind == VersionKind::Cut)
        .unwrap()
        .clone();
    t.fake.side().save = SaveRule::Renewing;
    let before = t.file(NOTE);
    let refused =
        versions::restore(&t.notes, &meta, &t.repo, NOTE, &newest.id, &page.version).unwrap_err();
    assert_eq!(refused.code(), RENEWING_CODE);
    assert_eq!(t.file(NOTE), before);
    assert!(t.history.summary().count >= 2);
}

/// ADR 0023 (security review N1, I2): bringing a version back checks the file now against the
/// version the page read before anything goes to Hangar, so a note changed meanwhile costs no
/// `team/open`; and a version longer than a note may be is refused as a save would be.
#[test]
fn a_team_version_is_not_sent_to_hangar_for_a_changed_note_nor_restored_too_large() {
    let Some(t) = team("team-versions-checked-first") else {
        return;
    };
    t.put(NOTE, "Plan", &"marker-checked-first\n".repeat(50));
    t.save_text(NOTE, "short");
    let meta = t.meta();
    let page = versions::list(&t.notes, &meta, &t.repo, NOTE).unwrap();
    let row = page.versions[0].clone();
    // Another member changed the note after the page read it.
    t.put(NOTE, "Plan", "marker-changed-meanwhile");
    let before = t.file(NOTE);
    let opens = t.fake.count(crate::to_hangar::team::OPEN_PATH);
    let seals = t.fake.count(crate::to_hangar::team::SEAL_PATH);
    let refused =
        versions::restore(&t.notes, &meta, &t.repo, NOTE, &row.id, &page.version).unwrap_err();
    assert_eq!(refused.code(), crate::notes::CHANGED_CODE);
    assert_eq!(t.fake.count(crate::to_hangar::team::OPEN_PATH), opens);
    assert_eq!(t.fake.count(crate::to_hangar::team::SEAL_PATH), seals);
    assert_eq!(t.file(NOTE), before);

    // A kept file whose text is longer than a note may be: shown, never written back.
    let scope = looks::scope_of(&t.vault);
    let big = t.fake.side().seal_file(
        NOTE,
        &plain(
            "Plan",
            1_700_000_000_000,
            "Bob",
            &"x".repeat(crate::notes::MAX_NOTE_BYTES + 1),
        ),
    );
    let kept = t
        .history
        .keep_sealed(
            &scope,
            NOTE,
            &big,
            VersionKind::Edit,
            crate::fsio::now_ms() + 1,
        )
        .unwrap()
        .unwrap();
    let page = versions::list(&t.notes, &meta, &t.repo, NOTE).unwrap();
    let seals = t.fake.count(crate::to_hangar::team::SEAL_PATH);
    let refused =
        versions::restore(&t.notes, &meta, &t.repo, NOTE, &kept, &page.version).unwrap_err();
    assert_eq!(refused.code(), StorageCode::TooLarge.as_str());
    assert_eq!(t.fake.count(crate::to_hangar::team::SEAL_PATH), seals);
    assert_eq!(t.file(NOTE), before);
}

// ----- Back to solo -----------------------------------------------------------------------------

/// The files of the notes folder with their bytes.
fn notes_folder(repo: &std::path::Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    fs::read_dir(repo.join(NOTES_PATH))
        .unwrap()
        .flatten()
        .map(|entry| (entry.path(), fs::read(entry.path()).unwrap_or_default()))
        .collect()
}

/// A solo `vault.json` with the team vault's id, as a past member could write it, the solo ring
/// its code slot seals and the code.
fn solo_file(vault: &VaultId) -> (Vec<u8>, KeyRing, String) {
    let ring = KeyRing::generate(&mut OsEntropy).unwrap();
    let code = NotesRecoveryCode::generate(&mut OsEntropy).unwrap();
    let code_slot = crypto::seal_code_slot(&ring, vault, &code, &mut OsEntropy).unwrap();
    let solo = Vault {
        vault: *vault,
        mode: VaultMode::Solo { code_slot },
    };
    (
        vault_json(&solo).into_bytes(),
        ring,
        code.reveal().to_string(),
    )
}

#[test]
fn a_team_vault_set_back_to_solo_stays_locked() {
    let Some(t) = team("team-downgraded") else {
        return;
    };
    t.put(NOTE, "Plan", "first");
    let vault_path = t.repo.join(NOTES_PATH).join(VAULT_FILE);
    let team_file = fs::read(&vault_path).unwrap();
    let (solo, ring, code) = solo_file(&t.vault);
    // The ring of the vault's solo days stays in this computer's keychain after the switch.
    t.notes.remember(&t.vault, &ring).unwrap();
    assert!(unlocked(SaveRule::Ok)(&t.status()));
    // Recorded as Hangar records it, in this app's own data folder.
    let record = t
        .dir
        .path()
        .join("app")
        .join("shared")
        .join(t.vault.to_hex())
        .join("team");
    assert_eq!(fs::read(&record).unwrap(), b"hangar-team-vault 1\n");

    // A past member rewrites vault.json to solo with the same id and plants a note sealed with
    // the solo key.
    fs::write(&vault_path, &solo).unwrap();
    let planted = crypto::seal_note(
        &ring,
        &t.vault,
        "11112222-3333-4444-8555-666677778888",
        &plain("Planted", 1_700_000_000_000, "Mallory", "marker-d17"),
        &mut OsEntropy,
    )
    .unwrap();
    fs::write(
        note_path(&t.repo, "11112222-3333-4444-8555-666677778888"),
        planted,
    )
    .unwrap();
    let before = notes_folder(&t.repo);

    // The search does not open it, though the folder was open in this run.
    let meta = MetaStore::open(&t.dir.path().join("meta.json"), MetaWrites::Allowed);
    let repo = t.repo.clone();
    assert!(t
        .notes
        .search("marker-d17", &meta, move |_| Some(repo.clone()))
        .is_empty());

    let locked = SharedStatus::Locked {
        reason: LockReason::Downgraded,
    };
    assert_eq!(t.status(), locked);
    assert_eq!(
        serde_json::to_value(t.status()).unwrap(),
        serde_json::json!({ "state": "locked", "reason": "downgraded" })
    );
    assert!(matches!(t.notes.list(&t.repo), Err(VaultError::Downgraded)));
    assert!(matches!(
        t.notes.read(&t.repo, NOTE),
        Err(VaultError::Downgraded)
    ));
    assert!(matches!(
        t.notes.create_with(&t.repo, "New", "text"),
        Err(VaultError::Downgraded)
    ));
    assert!(matches!(
        t.notes.unlock(&t.repo, &code, LABEL, UNTITLED),
        Err(VaultError::Downgraded)
    ));
    assert_eq!(VaultError::Downgraded.code(), DOWNGRADED_CODE);
    assert_eq!(DOWNGRADED_CODE, "downgraded");
    assert_eq!(notes_folder(&t.repo), before);

    // A later run remembers it, without Hangar too.
    let again = SharedNotes::new(&t.dir.path().join("app"), t.notes.keys.clone());
    assert_eq!(again.status(&t.repo, LABEL, UNTITLED).unwrap(), locked);
    assert!(matches!(again.list(&t.repo), Err(VaultError::Downgraded)));
    assert_eq!(notes_folder(&t.repo), before);

    // The team's file back: the notes open through Hangar again.
    fs::write(&vault_path, &team_file).unwrap();
    assert!(unlocked(SaveRule::Ok)(&t.status()));
}

#[test]
fn a_team_vault_hangar_does_not_open_is_not_recorded() {
    let Some(t) = team("team-not-recorded") else {
        return;
    };
    t.fake.side().locked = Some(LockedReason::Team);
    assert!(matches!(t.status(), SharedStatus::Team { .. }));
    // Only a vault this computer opened as a team's is recorded: a team file alone (anyone may
    // write one) never locks a solo vault of the same id.
    let (solo, ring, _) = solo_file(&t.vault);
    t.notes.remember(&t.vault, &ring).unwrap();
    fs::write(t.repo.join(NOTES_PATH).join(VAULT_FILE), &solo).unwrap();
    assert!(matches!(t.status(), SharedStatus::Unlocked { .. }));
}

#[test]
fn a_team_vault_opened_without_a_status_is_recorded_too() {
    let Some(t) = team("team-recorded-on-open") else {
        return;
    };
    t.put(NOTE, "Plan", "first");
    let record = t
        .dir
        .path()
        .join("app")
        .join("shared")
        .join(t.vault.to_hex())
        .join("team");
    // A sticky note after a restart reads its note without a status first.
    assert!(!record.exists());
    assert_eq!(t.notes.read(&t.repo, NOTE).unwrap().text, "first");
    assert_eq!(fs::read(&record).unwrap(), b"hangar-team-vault 1\n");

    // So a rewrite to solo is refused at once.
    let (solo, ring, _) = solo_file(&t.vault);
    t.notes.remember(&t.vault, &ring).unwrap();
    fs::write(t.repo.join(NOTES_PATH).join(VAULT_FILE), &solo).unwrap();
    assert!(matches!(
        t.notes.read(&t.repo, NOTE),
        Err(VaultError::Downgraded)
    ));
}
