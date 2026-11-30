//! End-to-end probe of the team client (ADR 0022) against Hangar's real team routes (Hangar's ADR
//! 0036). Ignored by default: it needs a running Hangar channel with a linked, unlocked team vault
//! and a throwaway clone of that vault; it never runs in the check suite.
//!
//! Inputs (environment):
//! - `HANGAR_NOTE_HANGAR_DIR`: the folder holding Hangar's `endpoint.json`.
//! - `HANGAR_NOTE_E2E_CLONE`: the throwaway clone with the team vault; it must hold a note
//!   titled `e2e note`.
//! - `HANGAR_NOTE_E2E_VAULT`: the id of that team vault (32 hex digits), as Hangar's
//!   `team/status` names it.
//! - `HANGAR_NOTE_E2E_BY` (optional): the display name Hangar must answer as `by`.
//! - `HANGAR_NOTE_E2E_TRIGGER` (optional): a script of the test host that makes Hangar fire one
//!   real `team-changed`; run as `pwsh -NoProfile -File <path>`, once in each of the steps 7b to
//!   7e, and once more at the end when the count is odd (a trigger that toggles a state on the
//!   test host leaves it as it found it). Without it, steps 7b to 7e are skipped.
//!
//! Hangar Note's own data (trash) goes below `<repo>/tests/.tmp/e2e/`. The probe restores the
//! clone at the end: the notes it made are removed and the edited note gets its original bytes
//! back, so `git status` of the clone is clean again. Nothing is committed in the clone.
//!
//! Run: `cargo test --manifest-path crates/hangar-note-core/Cargo.toml --test team_e2e --
//! --ignored --nocapture`

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use hangar_note_core::notes::content_version;
use hangar_note_core::to_hangar::client::{Events, HangarClient};
use hangar_note_core::to_hangar::team::{Opened, SaveRule, Seal, TeamClient, TeamError, TeamState};
use hangar_note_core::to_hangar::{HangarLink, LinkSink};
use hangar_note_core::vault::{MemoryKeyStore, Saved, SharedNotes, SharedStatus, VaultError};
use hangar_team_crypto::notes::{note_header, VaultId};

const EXPECTED_TITLE: &str = "e2e note";
/// The copy label as the window would send it; non-ASCII on purpose.
const LABEL: &str = "copy é";
const UNTITLED: &str = "Untitled";

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("{name} is not set")))
}

fn notes_dir(clone: &Path) -> PathBuf {
    clone.join(".hangar").join("notes")
}

fn note_path(clone: &Path, id: &str) -> PathBuf {
    notes_dir(clone).join(format!("{id}.note"))
}

/// Hangar's `busy` asks to wait: waits once for its `retryMs` (at most 5 s) and tries again.
fn patient<T>(mut call: impl FnMut() -> Result<T, VaultError>) -> Result<T, VaultError> {
    match call() {
        Err(VaultError::Hangar(TeamError::Busy { retry })) => {
            let wait = retry
                .unwrap_or(Duration::from_millis(500))
                .min(Duration::from_secs(5));
            eprintln!("  (busy, waiting {wait:?})");
            std::thread::sleep(wait);
            call()
        }
        other => other,
    }
}

fn describe(error: &VaultError) -> String {
    match error {
        VaultError::Hangar(TeamError::Refused(refusal)) => format!(
            "code `{}` (window code `{}`), HTTP {}",
            refusal.code.as_str(),
            error.code(),
            refusal.code.status()
        ),
        other => format!("{other} (window code `{}`)", other.code()),
    }
}

/// A `.note` file of format 1 (`hangar-note 1 <key>`, then one base64url line), as Hangar's
/// own parser reads it.
fn check_note_file(bytes: &[u8]) -> Result<(), String> {
    note_header(bytes).map_err(|e| format!("note_header refused the file: {e:?}"))?;
    let text = std::str::from_utf8(bytes).map_err(|_| "the file is no UTF-8".to_owned())?;
    let first = text.lines().next().unwrap_or("");
    let words: Vec<&str> = first.split(' ').collect();
    if words.len() != 3 || words[0] != "hangar-note" || words[1] != "1" {
        return Err(format!("header line is not format 1: {first:?}"));
    }
    if text.lines().count() != 2 || !text.ends_with('\n') {
        return Err("the file is not two lines ending in LF".to_owned());
    }
    Ok(())
}

struct Probe {
    results: Vec<(String, Result<String, String>)>,
}

impl Probe {
    fn step(&mut self, name: &str, run: impl FnOnce() -> Result<String, String>) -> bool {
        eprintln!("--- {name}");
        let result = run();
        match &result {
            Ok(detail) => eprintln!("  PASSED: {detail}"),
            Err(detail) => eprintln!("  FINDING: {detail}"),
        }
        let ok = result.is_ok();
        self.results.push((name.to_owned(), result));
        ok
    }
}

/// What the probe made or changed in the clone, undone at the end whatever happened.
#[derive(Default)]
struct Undo {
    /// The edited note's id and its bytes before the probe.
    original: Option<(String, Vec<u8>)>,
    /// Notes the probe created (also copies and restored ids).
    created: Vec<String>,
}

#[test]
#[ignore = "needs Hangar's real team routes and a throwaway clone (manual end-to-end probe)"]
fn team_client_against_hangar() {
    let hangar_dir = env_path("HANGAR_NOTE_HANGAR_DIR");
    let clone = env_path("HANGAR_NOTE_E2E_CLONE");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let data = repo
        .join("tests")
        .join(".tmp")
        .join("e2e")
        .join(format!("data-{stamp}"));
    std::fs::create_dir_all(&data).expect("test data folder");

    let client = Arc::new(TeamClient::new(Some(hangar_dir.clone())));
    let notes =
        SharedNotes::new(&data, Arc::new(MemoryKeyStore::default())).with_team(Arc::clone(&client));
    let expected_vault = std::env::var("HANGAR_NOTE_E2E_VAULT")
        .unwrap_or_else(|_| panic!("HANGAR_NOTE_E2E_VAULT is not set"));
    let vault = VaultId::from_hex(&expected_vault).expect("HANGAR_NOTE_E2E_VAULT: vault id");

    let mut probe = Probe {
        results: Vec::new(),
    };
    let mut undo = Undo::default();
    let mut e2e_id: Option<String> = None;

    // ----- 1. Status, list, verdicts ------------------------------------------------------------
    probe.step("1a team/status of the clone (TeamClient)", || {
        let status = client
            .status(&clone)
            .map_err(|e| format!("team/status failed: {e} ({e:?})"))?;
        match &status.state {
            TeamState::Unlocked {
                vault: v,
                save,
                verified,
            } => {
                if *v != vault {
                    return Err(format!("vault {} instead of {expected_vault}", v.to_hex()));
                }
                if *save != SaveRule::Ok {
                    return Err(format!("save {save:?}, expected ok"));
                }
                Ok(format!(
                    "unlocked, vault {}, save ok, verified {verified}, manager {}, linked {}, \
                     revision {}",
                    v.to_hex(),
                    status.manager,
                    status.linked,
                    status.revision
                ))
            }
            other => Err(format!("state {other:?}, expected unlocked")),
        }
    });

    probe.step("1b SharedNotes::status (TeamUnlocked)", || {
        match patient(|| notes.status(&clone, LABEL, UNTITLED)) {
            Ok(SharedStatus::TeamUnlocked {
                save,
                uncommitted,
                ignored,
                unreadable,
                resolved,
            }) => {
                if unreadable != 0 {
                    return Err(format!("{unreadable} unreadable notes"));
                }
                Ok(format!(
                    "teamUnlocked, save {save:?}, uncommitted {uncommitted}, ignored {ignored}, \
                     resolved {}",
                    resolved.len()
                ))
            }
            Ok(other) => Err(format!("status {other:?}, expected teamUnlocked")),
            Err(e) => Err(describe(&e)),
        }
    });

    probe.step(
        "1c list holds \"e2e note\", oldKey/seen from team/open",
        || {
            let rows = patient(|| notes.list(&clone)).map_err(|e| describe(&e))?;
            let row = rows
                .iter()
                .find(|row| row.title == EXPECTED_TITLE)
                .ok_or_else(|| {
                    format!(
                        "no row titled {EXPECTED_TITLE:?}; {} rows: {:?}",
                        rows.len(),
                        rows.iter().map(|r| &r.title).collect::<Vec<_>>()
                    )
                })?;
            e2e_id = Some(row.id.clone());
            let bytes = std::fs::read(note_path(&clone, &row.id)).map_err(|e| e.to_string())?;
            let answers = client
                .open(&clone, &vault, &[(row.id.as_str(), bytes.as_slice())])
                .map_err(|e| format!("team/open failed: {e}"))?;
            let (old_key, seen) = match answers.as_slice() {
                [Opened::Plain { old_key, seen, .. }] => (*old_key, *seen),
                other => return Err(format!("team/open answered {other:?}")),
            };
            if old_key != row.old_key {
                return Err(format!(
                    "list says oldKey {}, team/open says {old_key}",
                    row.old_key
                ));
            }
            Ok(format!(
                "{} rows, id {}, oldKey {old_key}, seen {seen}",
                rows.len(),
                row.id
            ))
        },
    );

    let Some(e2e_id) = e2e_id else {
        finish(&probe, &notes, &clone, undo);
        return;
    };
    let original = std::fs::read(note_path(&clone, &e2e_id)).expect("e2e note bytes");
    undo.original = Some((e2e_id.clone(), original.clone()));

    // ----- 2. Open ------------------------------------------------------------------------------
    let mut opened_text = String::new();
    let mut version = String::new();
    probe.step("2 open \"e2e note\" and read its text", || {
        let note = patient(|| notes.read(&clone, &e2e_id)).map_err(|e| describe(&e))?;
        if note.title != EXPECTED_TITLE {
            return Err(format!("title {:?}", note.title));
        }
        if note.version != content_version(&original) {
            return Err("version is not the SHA-256 of the file".to_owned());
        }
        opened_text = note.text.clone();
        version = note.version.clone();
        Ok(format!(
            "title ok, text {} bytes: {:?}, oldKey {}",
            note.text.len(),
            note.text.chars().take(80).collect::<String>(),
            note.old_key
        ))
    });

    // ----- 3. Edit and save ---------------------------------------------------------------------
    let edited = format!("{opened_text}\nE2E probe edit é ✓ {stamp}");
    probe.step("3 save an edit, open again, file is format 1", || {
        let saved = patient(|| notes.save(&clone, &e2e_id, &edited, &version, LABEL))
            .map_err(|e| describe(&e))?;
        let Saved::Saved { version: new } = saved else {
            return Err(format!("save answered {saved:?}, expected saved"));
        };
        let again = patient(|| notes.read(&clone, &e2e_id)).map_err(|e| describe(&e))?;
        if again.text != edited {
            return Err("the text read back differs from the text saved".to_owned());
        }
        if again.version != new {
            return Err("the version read back differs from the save's".to_owned());
        }
        if again.old_key {
            return Err("a fresh write is still marked oldKey".to_owned());
        }
        let bytes = std::fs::read(note_path(&clone, &e2e_id)).map_err(|e| e.to_string())?;
        check_note_file(&bytes)?;
        version = new;
        Ok(format!(
            "saved, text read back equal, header {:?}, by {:?}",
            String::from_utf8_lossy(&bytes[..bytes.iter().position(|b| *b == b'\n').unwrap_or(0)]),
            client.person()
        ))
    });

    // ----- 4. New note, rename, save, open ------------------------------------------------------
    let mut new_id: Option<String> = None;
    let mut new_version = String::new();
    let renamed_title = "E2E probe café Ü";
    let new_text = "New note of the probe: äöü ß 漢字";
    probe.step("4 create, rename, save, open a new note", || {
        let created =
            patient(|| notes.create(&clone, "E2E probe new")).map_err(|e| describe(&e))?;
        undo.created.push(created.id.clone());
        new_id = Some(created.id.clone());
        check_note_file(
            &std::fs::read(note_path(&clone, &created.id)).map_err(|e| e.to_string())?,
        )?;
        let renamed =
            patient(|| notes.rename(&clone, &created.id, renamed_title, &created.version))
                .map_err(|e| format!("rename: {}", describe(&e)))?;
        let saved = patient(|| notes.save(&clone, &created.id, new_text, &renamed, LABEL))
            .map_err(|e| format!("save: {}", describe(&e)))?;
        let Saved::Saved { version: v } = saved else {
            return Err(format!("save answered {saved:?}, expected saved"));
        };
        let read = patient(|| notes.read(&clone, &created.id))
            .map_err(|e| format!("read: {}", describe(&e)))?;
        if read.title != renamed_title || read.text != new_text || read.version != v {
            return Err(format!(
                "read back title {:?}, text equal {}, version equal {}",
                read.title,
                read.text == new_text,
                read.version == v
            ));
        }
        let listed = patient(|| notes.list(&clone)).map_err(|e| describe(&e))?;
        if !listed
            .iter()
            .any(|row| row.id == created.id && row.title == renamed_title)
        {
            return Err("the renamed note is missing from the list".to_owned());
        }
        new_version = v;
        Ok(format!("id {}, title and text read back equal", created.id))
    });

    // ----- 5. Changed file: a copy, nothing overwritten ----------------------------------------
    let mut copy_id: Option<String> = None;
    if let Some(id) = new_id.clone() {
        probe.step(
            "5 save over a file changed meanwhile: copy, nothing overwritten",
            || {
                let stale = new_version.clone();
                let first =
                    patient(|| notes.save(&clone, &id, "State A (other window)", &stale, LABEL))
                        .map_err(|e| format!("first save: {}", describe(&e)))?;
                let Saved::Saved { version: after_a } = first else {
                    return Err(format!("first save answered {first:?}"));
                };
                let bytes_a = std::fs::read(note_path(&clone, &id)).map_err(|e| e.to_string())?;
                let second =
                    patient(|| notes.save(&clone, &id, "State B (this window)", &stale, LABEL))
                        .map_err(|e| format!("second save: {}", describe(&e)))?;
                let Saved::SavedAsCopy {
                    id: cid,
                    title,
                    version: cversion,
                } = second
                else {
                    return Err(format!(
                        "second save answered {second:?}, expected savedAsCopy"
                    ));
                };
                undo.created.push(cid.clone());
                copy_id = Some(cid.clone());
                let bytes_now = std::fs::read(note_path(&clone, &id)).map_err(|e| e.to_string())?;
                if bytes_now != bytes_a {
                    return Err("the changed file was overwritten".to_owned());
                }
                let kept = patient(|| notes.read(&clone, &id)).map_err(|e| describe(&e))?;
                if kept.text != "State A (other window)" || kept.version != after_a {
                    return Err("the other side's text did not stay".to_owned());
                }
                let copy = patient(|| notes.read(&clone, &cid)).map_err(|e| describe(&e))?;
                if copy.text != "State B (this window)" || copy.version != cversion {
                    return Err("the copy does not hold this window's text".to_owned());
                }
                check_note_file(
                    &std::fs::read(note_path(&clone, &cid)).map_err(|e| e.to_string())?,
                )?;
                let by = client.person().unwrap_or_default();
                // With `HANGAR_NOTE_E2E_BY`, Hangar's display name must be exactly that one.
                if let Ok(wanted) = std::env::var("HANGAR_NOTE_E2E_BY") {
                    if by != wanted {
                        return Err(format!("by from Hangar {by:?}, expected {wanted:?}"));
                    }
                }
                let expected = if by.trim().is_empty() {
                    format!("{renamed_title} ({LABEL})")
                } else {
                    format!("{renamed_title} ({LABEL}, {})", by.trim())
                };
                if title != expected || copy.title != expected {
                    return Err(format!(
                        "copy title {title:?} (read {:?}), expected {expected:?}",
                        copy.title
                    ));
                }
                Ok(format!(
                    "copy {cid} titled {title:?}, by from Hangar {by:?}"
                ))
            },
        );
    }

    // ----- 6. Trash and restore -----------------------------------------------------------------
    if let Some(cid) = copy_id.clone() {
        probe.step("6 delete into the trash and restore", || {
            let note = patient(|| notes.read(&clone, &cid)).map_err(|e| describe(&e))?;
            patient(|| notes.delete(&clone, &cid, &note.version))
                .map_err(|e| format!("delete: {}", describe(&e)))?;
            if note_path(&clone, &cid).exists() {
                return Err("the file is still in the clone".to_owned());
            }
            let rows = patient(|| notes.list(&clone)).map_err(|e| describe(&e))?;
            if rows.iter().any(|row| row.id == cid) {
                return Err("the deleted note is still listed".to_owned());
            }
            let trash = patient(|| notes.list_trash(&clone))
                .map_err(|e| format!("list_trash: {}", describe(&e)))?;
            let row = trash
                .iter()
                .find(|row| row.id == cid)
                .ok_or("the note is missing from the trash")?;
            if row.title != note.title {
                return Err(format!("trash title {:?}", row.title));
            }
            let back = patient(|| notes.restore(&clone, &cid))
                .map_err(|e| format!("restore: {}", describe(&e)))?;
            undo.created.push(back.clone());
            let restored = patient(|| notes.read(&clone, &back)).map_err(|e| describe(&e))?;
            if restored.text != note.text || restored.title != note.title {
                return Err("the restored note differs".to_owned());
            }
            let trash = patient(|| notes.list_trash(&clone)).map_err(|e| describe(&e))?;
            if trash.iter().any(|row| row.id == cid) {
                return Err("the restored note is still in the trash".to_owned());
            }
            Ok(format!(
                "deleted, listed in the trash, restored as {back} ({})",
                if back == cid { "same id" } else { "new id" }
            ))
        });
    }

    // ----- 6b. Restore while the id is taken: a `restore` seal under a new id --------------------
    if let Some(cid) = copy_id.clone() {
        probe.step(
            "6b restore while the id is taken again: new id, occupier untouched",
            || {
                let note = patient(|| notes.read(&clone, &cid)).map_err(|e| describe(&e))?;
                patient(|| notes.delete(&clone, &cid, &note.version))
                    .map_err(|e| format!("delete: {}", describe(&e)))?;
                // Another note appears under the same id (another person, a Git pull): sealed by
                // Hangar as that note's own write and placed into the folder from outside.
                let meta = serde_json::json!({
                    "v": 1,
                    "title": "E2E occupier",
                    "created": stamp as u64,
                    "updated": stamp as u64,
                    "by": "",
                });
                let plain = format!("{meta}\nTakes the id of the deleted note");
                let sealed = client
                    .seal(
                        &clone,
                        &vault,
                        Seal::Write {
                            note: &cid,
                            plain: plain.as_bytes(),
                        },
                    )
                    .map_err(|e| format!("team/seal write of the occupier: {e} ({e:?})"))?;
                std::fs::write(note_path(&clone, &cid), &sealed.file).map_err(|e| e.to_string())?;
                let occupier = sealed.file;
                let back = patient(|| notes.restore(&clone, &cid))
                    .map_err(|e| format!("restore: {}", describe(&e)))?;
                undo.created.push(back.clone());
                if back == cid {
                    return Err("restored under the taken id".to_owned());
                }
                let now = std::fs::read(note_path(&clone, &cid)).map_err(|e| e.to_string())?;
                if now != occupier {
                    return Err("the occupier's file was changed".to_owned());
                }
                let kept = patient(|| notes.read(&clone, &cid)).map_err(|e| describe(&e))?;
                if kept.title != "E2E occupier" {
                    return Err(format!("occupier reads as {:?}", kept.title));
                }
                let restored = patient(|| notes.read(&clone, &back)).map_err(|e| describe(&e))?;
                if restored.text != note.text || restored.title != note.title {
                    return Err(format!(
                        "restored note differs: title {:?}, text equal {}",
                        restored.title,
                        restored.text == note.text
                    ));
                }
                check_note_file(
                    &std::fs::read(note_path(&clone, &back)).map_err(|e| e.to_string())?,
                )?;
                let trash = patient(|| notes.list_trash(&clone)).map_err(|e| describe(&e))?;
                if trash.iter().any(|row| row.id == cid) {
                    return Err("the restored note is still in the trash".to_owned());
                }
                Ok(format!(
                    "restored as new id {back} with the same title {:?} and text; occupier under \
                 {cid} byte for byte unchanged; by of the occupier seal {:?}",
                    restored.title, sealed.by
                ))
            },
        );
    }

    // ----- 7. events ----------------------------------------------------------------------------
    probe.step("7 events poll (team-changed)", || {
        let link = HangarClient::from_dir(&hangar_dir).map_err(|e| format!("from_dir: {e}"))?;
        let first = link
            .events(None, 0, None)
            .map_err(|e| format!("events (no cursor): {e} ({e:?})"))?;
        let detail = match &first {
            Events::Reset => "reset".to_owned(),
            Events::Changes {
                cursor,
                sessions_changed,
                team_changed,
                settled,
            } => {
                let second = link
                    .events(Some(cursor), 1000, None)
                    .map_err(|e| format!("events (with cursor): {e} ({e:?})"))?;
                format!(
                    "first: sessionsChanged {sessions_changed}, teamChanged {team_changed}, \
                     settled {}; second: {second:?}",
                    settled.len()
                )
            }
        };
        Ok(detail)
    });

    // ----- 7b/7c. A real `team-changed` --------------------------------------------------------
    if let Some(trigger) = std::env::var_os("HANGAR_NOTE_E2E_TRIGGER").map(PathBuf::from) {
        probe.step("7b events: a real team-changed arrives", || {
            let link = HangarClient::from_dir(&hangar_dir).map_err(|e| format!("from_dir: {e}"))?;
            let mut cursor = match link.events(None, 0, None) {
                Ok(Events::Changes { cursor, .. }) => cursor,
                other => return Err(format!("first events: {other:?}")),
            };
            let fire = {
                let trigger = trigger.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(300));
                    run_trigger(&trigger)
                })
            };
            let started = std::time::Instant::now();
            let mut seen = None;
            while started.elapsed() < Duration::from_secs(10) {
                match link.events(Some(&cursor), 5000, None) {
                    Ok(Events::Changes {
                        cursor: next,
                        team_changed,
                        ..
                    }) => {
                        cursor = next;
                        if team_changed {
                            seen = Some(started.elapsed());
                            break;
                        }
                    }
                    Ok(Events::Reset) => return Err("events answered reset".to_owned()),
                    Err(e) => return Err(format!("events: {e} ({e:?})")),
                }
            }
            let log = fire
                .join()
                .map_err(|_| "trigger thread panicked".to_owned())??;
            match seen {
                Some(at) => Ok(format!(
                    "teamChanged true after {at:?} (trigger after 300 ms); host log {log:?}"
                )),
                None => Err(format!("no teamChanged within 10 s; host log {log:?}")),
            }
        });

        probe.step(
            "7c HangarLink sink reacts: generation up, status read again",
            || {
                let sink = Arc::new(ProbeSink {
                    client: Arc::clone(&client),
                    changed: AtomicUsize::new(0),
                    run_changed: AtomicUsize::new(0),
                });
                let link = HangarLink::start(Some(hangar_dir.clone()), sink.clone());
                // Keep the team interest alive (as the shown team area does) and wait until the
                // worker announced the run. The trigger then fires 1.5 s after the start, while
                // the worker's first long poll runs: the link takes the cursor with `waitMs` 0
                // first, so the change must arrive (it was lost while the first poll of a run
                // waited without a cursor).
                client.status(&clone).map_err(|e| format!("status: {e}"))?;
                let settle = std::time::Instant::now();
                while sink.run_changed.load(Ordering::SeqCst) == 0
                    && settle.elapsed() < Duration::from_secs(5)
                {
                    std::thread::sleep(Duration::from_millis(50));
                }
                std::thread::sleep(Duration::from_millis(1500));
                let before = sink.changed.load(Ordering::SeqCst);
                let generation = client.generation();
                let log = run_trigger(&trigger)?;
                let started = std::time::Instant::now();
                while sink.changed.load(Ordering::SeqCst) == before
                    && started.elapsed() < Duration::from_secs(10)
                {
                    std::thread::sleep(Duration::from_millis(20));
                }
                let reacted = started.elapsed();
                let after = sink.changed.load(Ordering::SeqCst);
                let generation_after = client.generation();
                link.stop();
                if after == before {
                    return Err(format!(
                    "the sink got no team_changed within 10 s (run_changed {}); host log {log:?}",
                    sink.run_changed.load(Ordering::SeqCst)
                ));
                }
                if generation_after <= generation {
                    return Err(format!(
                        "generation stayed {generation} -> {generation_after}"
                    ));
                }
                // What the team area does on the event: read the status again.
                let again = patient(|| notes.status(&clone, LABEL, UNTITLED))
                    .map_err(|e| format!("status again: {}", describe(&e)))?;
                if !matches!(again, SharedStatus::TeamUnlocked { .. }) {
                    return Err(format!("status after the event: {again:?}"));
                }
                Ok(format!(
                    "team_changed {before} -> {after} within {reacted:?} of the trigger's return, \
                 generation {generation} -> {generation_after}, run_changed {}, status again \
                 teamUnlocked; host log {log:?}",
                    sink.run_changed.load(Ordering::SeqCst)
                ))
            },
        );

        // Information on Hangar's side, no requirement: whether a poll without a cursor that
        // waits reports a change of that wait. Hangar answered with neither (2026-11-30), which
        // is why the link never waits without a cursor; a change here only shows that Hangar's
        // behavior changed.
        probe.step(
            "7d information: events without a cursor and a team-changed during the wait",
            || {
                let link =
                    HangarClient::from_dir(&hangar_dir).map_err(|e| format!("from_dir: {e}"))?;
                let fire = {
                    let trigger = trigger.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(300));
                        run_trigger(&trigger)
                    })
                };
                let started = std::time::Instant::now();
                let first = link
                    .events(None, 5000, None)
                    .map_err(|e| format!("events (no cursor): {e}"))?;
                let took = started.elapsed();
                let log = fire
                    .join()
                    .map_err(|_| "trigger thread panicked".to_owned())??;
                let Events::Changes {
                    cursor,
                    team_changed,
                    ..
                } = first
                else {
                    return Err(format!("events (no cursor) answered {first:?}"));
                };
                let next = link
                    .events(Some(&cursor), 0, None)
                    .map_err(|e| format!("events (cursor): {e}"))?;
                let later = matches!(
                    next,
                    Events::Changes {
                        team_changed: true,
                        ..
                    }
                );
                let detail = format!(
                    "events(None, 5000) returned after {took:?} with teamChanged {team_changed}; \
                     the next events(cursor, 0) has teamChanged {later}; host log {log:?}"
                );
                if team_changed || later {
                    Ok(format!("Hangar keeps the change: {detail}"))
                } else {
                    Ok(format!(
                        "Hangar swallows the change (the link does not rely on it): {detail}"
                    ))
                }
            },
        );

        // The same sink in the steady state: the trigger fires after the worker held its cursor
        // through more than one long poll (25 s).
        probe.step(
            "7e HangarLink sink reacts once the poll holds a cursor",
            || {
                let sink = Arc::new(ProbeSink {
                    client: Arc::clone(&client),
                    changed: AtomicUsize::new(0),
                    run_changed: AtomicUsize::new(0),
                });
                let link = HangarLink::start(Some(hangar_dir.clone()), sink.clone());
                client.status(&clone).map_err(|e| format!("status: {e}"))?;
                std::thread::sleep(Duration::from_secs(27));
                client.status(&clone).map_err(|e| format!("status: {e}"))?;
                let before = sink.changed.load(Ordering::SeqCst);
                let generation = client.generation();
                let log = run_trigger(&trigger)?;
                let started = std::time::Instant::now();
                while sink.changed.load(Ordering::SeqCst) == before
                    && started.elapsed() < Duration::from_secs(10)
                {
                    std::thread::sleep(Duration::from_millis(20));
                }
                let reacted = started.elapsed();
                let after = sink.changed.load(Ordering::SeqCst);
                let generation_after = client.generation();
                link.stop();
                if after == before || generation_after <= generation {
                    return Err(format!(
                        "no reaction within 10 s: team_changed {before} -> {after}, generation \
                         {generation} -> {generation_after}; host log {log:?}"
                    ));
                }
                let again = patient(|| notes.status(&clone, LABEL, UNTITLED))
                    .map_err(|e| format!("status again: {}", describe(&e)))?;
                if !matches!(again, SharedStatus::TeamUnlocked { .. }) {
                    return Err(format!("status after the event: {again:?}"));
                }
                Ok(format!(
                    "team_changed {before} -> {after} within {reacted:?} of the trigger's \
                     return, generation {generation} -> {generation_after}, status again \
                     teamUnlocked; host log {log:?}"
                ))
            },
        );

        // A trigger may toggle a state on the test host: an odd count toggles it back.
        if TRIGGERS.load(Ordering::SeqCst) % 2 == 1 {
            let _ = run_trigger(&trigger);
        }
    }

    finish(&probe, &notes, &clone, undo);
}

/// How often the trigger ran in this probe.
static TRIGGERS: AtomicUsize = AtomicUsize::new(0);

/// A sink as the app's (`src-tauri/src/hangar.rs`): the team area is shown, and a team event
/// tells the client, counted here.
struct ProbeSink {
    client: Arc<TeamClient>,
    changed: AtomicUsize,
    run_changed: AtomicUsize,
}

impl LinkSink for ProbeSink {
    fn sessions_changed(&self) {}
    fn waiting_changed(&self) {}
    fn area_shown(&self) -> bool {
        true
    }
    fn team_wanted(&self) -> bool {
        self.client.wanted(true, false)
    }
    fn team_changed(&self) {
        self.client.changed();
        self.changed.fetch_add(1, Ordering::SeqCst);
    }
    fn team_run_changed(&self) {
        self.client.new_run();
        self.run_changed.fetch_add(1, Ordering::SeqCst);
    }
}

/// Runs Hangar's trigger script as an argv (`pwsh -NoProfile -File <path>`); returns its output.
fn run_trigger(script: &Path) -> Result<String, String> {
    TRIGGERS.fetch_add(1, Ordering::SeqCst);
    let out = std::process::Command::new("pwsh")
        .arg("-NoProfile")
        .arg("-File")
        .arg(script)
        .output()
        .map_err(|e| format!("pwsh: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "trigger failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Undoes the probe's changes in the clone, prints its state and fails on any finding.
fn finish(probe: &Probe, notes: &SharedNotes, clone: &Path, undo: Undo) {
    eprintln!("--- cleanup");
    for id in &undo.created {
        let path = note_path(clone, id);
        if path.exists() {
            // Through the store first (as a person would), then directly.
            let removed = notes
                .read(clone, id)
                .and_then(|note| notes.delete(clone, id, &note.version))
                .is_ok();
            if !removed && path.exists() {
                let _ = std::fs::remove_file(&path);
            }
            eprintln!("  removed {id}");
        }
    }
    if let Some((id, bytes)) = &undo.original {
        std::fs::write(note_path(clone, id), bytes).expect("restore the e2e note");
        eprintln!("  restored the original bytes of {id}");
    }
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(clone)
        .args(["status", "--porcelain", "--untracked-files=all"])
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_else(|e| format!("git failed: {e}"));
    eprintln!(
        "  git status of the clone: {}",
        if status.trim().is_empty() {
            "clean"
        } else {
            status.trim()
        }
    );

    eprintln!("--- summary");
    for (name, result) in &probe.results {
        match result {
            Ok(_) => eprintln!("  PASSED   {name}"),
            Err(detail) => eprintln!("  FINDING  {name}: {detail}"),
        }
    }
    let failed: Vec<&String> = probe
        .results
        .iter()
        .filter(|(_, r)| r.is_err())
        .map(|(name, _)| name)
        .collect();
    assert!(failed.is_empty(), "findings in: {failed:?}");
    assert!(status.trim().is_empty(), "the clone is not clean: {status}");
}
