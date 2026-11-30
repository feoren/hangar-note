//! Earlier versions of shared notes in a solo vault (ADR 0023): real Git repositories under
//! `tests/.tmp/`, an in-memory keychain, the history tree in the test's data folder. Team vaults
//! are covered in `team_tests.rs` with the fake Hangar.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::keychain::MemoryKeyStore;
use super::looks::scope_of;
use super::tests::{committed_repo, note_path, system_git, LABEL, UNTITLED};
use super::versions::{self, VersionsError};
use super::*;
use crate::history::{HistoryStore, VersionKind, HISTORY_DIR};
use crate::meta::{MetaStore, MetaWrites};
use crate::test_support::TempDir;

struct Solo {
    dir: TempDir,
    repo: PathBuf,
    keys: Arc<MemoryKeyStore>,
    history: Arc<HistoryStore>,
    notes: SharedNotes,
    meta: MetaStore,
}

/// A committed repository with a solo vault turned on, its notes keeping versions.
fn solo(name: &str) -> Option<Solo> {
    system_git()?;
    let dir = TempDir::new(name);
    let repo = committed_repo(dir.path());
    let keys = Arc::new(MemoryKeyStore::default());
    let history = Arc::new(HistoryStore::open(
        &dir.path().join("data").join(HISTORY_DIR),
    ));
    let notes =
        SharedNotes::new(&dir.path().join("app"), keys.clone()).with_history(history.clone());
    notes.prepare(&repo).unwrap();
    assert!(matches!(
        notes.enable(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Unlocked { .. }
    ));
    let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
    Some(Solo {
        dir,
        repo,
        keys,
        history,
        notes,
        meta,
    })
}

impl Solo {
    fn scope(&self) -> String {
        scope_of(&self.notes.vault_id(&self.repo).unwrap())
    }

    /// The names of the version files of note `id`, sorted.
    fn kept(&self, id: &str) -> Vec<String> {
        version_files(self.dir.path(), &self.scope(), id)
    }

    fn save(&self, id: &str, text: &str) {
        let version = self.notes.read(&self.repo, id).unwrap().version;
        let saved = self
            .notes
            .save(&self.repo, id, text, &version, LABEL)
            .unwrap();
        assert!(matches!(saved, Saved::Saved { .. }), "{saved:?}");
    }
}

fn version_files(dir: &Path, scope: &str, id: &str) -> Vec<String> {
    let mut names: Vec<String> =
        fs::read_dir(dir.join("data").join(HISTORY_DIR).join(scope).join(id))
            .map(|read| {
                read.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn a_save_keeps_the_sealed_file_it_replaced_never_its_text() {
    let Some(s) = solo("versions-solo-keep") else {
        return;
    };
    let id = s.notes.create(&s.repo, "Plan").unwrap().id;
    // The first text replaces a blank note: nothing worth keeping.
    let long = "marker-versions-solo-1 line\n".repeat(60);
    s.save(&id, &long);
    assert!(s.kept(&id).is_empty());
    let before = fs::read(note_path(&s.repo, &id)).unwrap();
    // Within ten minutes a few words are not kept, a large deletion is.
    s.save(&id, &format!("{long}more"));
    assert_eq!(s.kept(&id).len(), 1, "the first edit of a run is due");
    let edited = fs::read(note_path(&s.repo, &id)).unwrap();
    s.save(&id, "short");
    let names = s.kept(&id);
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.iter().all(|name| name.ends_with(".note")));
    assert!(names.iter().any(|name| name.ends_with("-c.note")));
    // Every version is a sealed file as it was, never the plaintext.
    let folder = s
        .dir
        .path()
        .join("data")
        .join(HISTORY_DIR)
        .join(s.scope())
        .join(&id);
    let mut files: Vec<Vec<u8>> = names
        .iter()
        .map(|name| fs::read(folder.join(name)).unwrap())
        .collect();
    files.sort();
    let mut expected = vec![before, edited];
    expected.sort();
    assert_eq!(files, expected);
    for file in &files {
        assert!(file.starts_with(b"hangar-note 1 "));
        assert!(!String::from_utf8_lossy(file).contains("marker-versions-solo-1"));
    }

    // The page: the versions with their distinct line, opened here with the ring of this run.
    let page = versions::list(&s.notes, &s.meta, &s.repo, &id).unwrap();
    assert_eq!((page.title.as_str(), page.text.as_str()), ("Plan", "short"));
    assert!(page.enabled && !page.on_desktop);
    assert_eq!(page.versions.len(), 2);
    let cut = &page.versions[0];
    assert_eq!(cut.kind, VersionKind::Cut);
    assert_eq!(cut.preview.as_deref(), Some("marker-versions-solo-1 line"));
    assert!(!cut.same);
    let text = versions::read(&s.notes, &s.repo, &id, &cut.id).unwrap();
    assert_eq!(text.text.as_str(), format!("{long}more"));
    assert!(!text.old_key);
}

#[test]
fn a_version_comes_back_against_the_version_read_and_can_be_undone() {
    let Some(s) = solo("versions-solo-restore") else {
        return;
    };
    let id = s.notes.create(&s.repo, "Plan").unwrap().id;
    s.save(&id, &"marker-versions-solo-2 old text\n".repeat(40));
    s.save(&id, "new");
    let page = versions::list(&s.notes, &s.meta, &s.repo, &id).unwrap();
    let old = page.versions[0].id.clone();
    // A version read against a stale version of the note: `changed`, nothing written.
    let stale = "0".repeat(64);
    let refused = versions::restore(&s.notes, &s.meta, &s.repo, &id, &old, &stale).unwrap_err();
    assert_eq!(refused.code(), "changed");
    assert_eq!(s.notes.read(&s.repo, &id).unwrap().text, "new");
    // On the desktop the sticky note is its one editor.
    s.meta
        .update(&s.scope(), &id, |look| look.open = true)
        .unwrap();
    let refused =
        versions::restore(&s.notes, &s.meta, &s.repo, &id, &old, &page.version).unwrap_err();
    assert!(matches!(refused, VersionsError::OnDesktop));
    s.meta
        .update(&s.scope(), &id, |look| look.open = false)
        .unwrap();

    let back = versions::restore(&s.notes, &s.meta, &s.repo, &id, &old, &page.version).unwrap();
    assert_eq!(back.title, "Plan");
    assert!(back.text.starts_with("marker-versions-solo-2"));
    assert_eq!(s.notes.read(&s.repo, &id).unwrap().version, back.version);
    // The text before is a version "before restoring", so this can be undone the same way.
    let again = versions::list(&s.notes, &s.meta, &s.repo, &id).unwrap();
    let undo = again
        .versions
        .iter()
        .find(|row| row.kind == VersionKind::Restore)
        .unwrap();
    assert_eq!(undo.preview.as_deref(), Some("new"));
    // The version brought back holds the text now.
    assert!(again.versions.iter().any(|row| row.id == old && row.same));
    let undone =
        versions::restore(&s.notes, &s.meta, &s.repo, &id, &undo.id, &again.version).unwrap();
    assert_eq!(undone.text, "new");
}

#[test]
fn a_change_from_outside_is_kept_when_read() {
    let Some(s) = solo("versions-solo-outside") else {
        return;
    };
    let id = s.notes.create(&s.repo, "Plan").unwrap().id;
    s.save(&id, "mine");
    // "Hangar" (a second store with the same keychain) writes the note.
    let hangar = SharedNotes::new(&s.dir.path().join("hangar"), s.keys.clone());
    let theirs = hangar.read(&s.repo, &id).unwrap();
    hangar
        .save(
            &s.repo,
            &id,
            "marker-versions-outside from hangar",
            &theirs.version,
            LABEL,
        )
        .unwrap();
    let written = fs::read(note_path(&s.repo, &id)).unwrap();
    s.notes.read(&s.repo, &id).unwrap();
    let names = s.kept(&id);
    assert!(
        names.iter().any(|name| name.ends_with("-o.note")),
        "{names:?}"
    );
    let page = versions::list(&s.notes, &s.meta, &s.repo, &id).unwrap();
    let outside = page
        .versions
        .iter()
        .find(|row| row.kind == VersionKind::Outside)
        .unwrap();
    // Kept as read, which is the text now: the page leaves it out.
    assert!(outside.same);
    let folder = s
        .dir
        .path()
        .join("data")
        .join(HISTORY_DIR)
        .join(s.scope())
        .join(&id);
    let kept: Vec<Vec<u8>> = names
        .iter()
        .map(|n| fs::read(folder.join(n)).unwrap())
        .collect();
    assert!(kept.contains(&written));
}

#[test]
fn versions_never_read_the_keychain_and_stay_off_when_switched_off() {
    let Some(s) = solo("versions-solo-locked") else {
        return;
    };
    let id = s.notes.create(&s.repo, "Plan").unwrap().id;
    s.save(&id, "first");
    s.save(&id, "second");
    // A new run: the keychain holds the ring, but no vault was opened in this run.
    let fresh = SharedNotes::new(&s.dir.path().join("app2"), s.keys.clone())
        .with_history(s.history.clone());
    let locked = versions::list(&fresh, &s.meta, &s.repo, &id).unwrap_err();
    assert_eq!(locked.code(), "locked");
    let row = versions::list(&s.notes, &s.meta, &s.repo, &id)
        .unwrap()
        .versions[0]
        .clone();
    assert_eq!(
        versions::read(&fresh, &s.repo, &id, &row.id)
            .unwrap_err()
            .code(),
        "locked"
    );
    // Off: nothing new is kept, what is kept can be looked at, nothing is brought back.
    s.history.set_enabled(false);
    let count = s.kept(&id).len();
    s.save(&id, &"x".repeat(2000));
    s.save(&id, "");
    assert_eq!(s.kept(&id).len(), count);
    let page = versions::list(&s.notes, &s.meta, &s.repo, &id).unwrap();
    assert!(!page.enabled);
    assert_eq!(page.versions.len(), count);
    let refused =
        versions::restore(&s.notes, &s.meta, &s.repo, &id, &row.id, &page.version).unwrap_err();
    assert_eq!(refused.code(), "versions-off");
    // "Delete all" of the settings takes the shared notes' versions too.
    assert_eq!(s.history.summary().count, count);
    assert_eq!(s.history.delete_all().unwrap(), count);
    assert!(s.kept(&id).is_empty());
    // A store without a history keeps and lists nothing.
    let none = SharedNotes::new(&s.dir.path().join("app3"), s.keys.clone());
    assert!(versions::read(&none, &s.repo, &id, &row.id).is_err());
}

#[test]
fn a_version_only_opens_as_its_own_note() {
    let Some(s) = solo("versions-solo-swapped") else {
        return;
    };
    let id = s.notes.create(&s.repo, "Plan").unwrap().id;
    let other = s.notes.create(&s.repo, "Other").unwrap().id;
    s.save(&other, "marker-versions-other");
    s.save(&other, "changed");
    // A version of another note put into this note's folder does not open: the note id is bound
    // into the encryption.
    let source = s.dir.path().join("data").join(HISTORY_DIR).join(s.scope());
    let name = s.kept(&other)[0].clone();
    fs::create_dir_all(source.join(&id)).unwrap();
    fs::copy(
        source.join(&other).join(&name),
        source.join(&id).join(&name),
    )
    .unwrap();
    let page = versions::list(&s.notes, &s.meta, &s.repo, &id).unwrap();
    assert!(page.versions.is_empty());
    let version = name.trim_end_matches(".note");
    assert_eq!(
        versions::read(&s.notes, &s.repo, &id, version)
            .unwrap_err()
            .code(),
        "unreadable"
    );
}
