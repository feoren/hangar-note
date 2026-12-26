//! The shared notes against Hangar's known answers and real Git repositories under
//! `tests/.tmp/` (never the system temp folder). The keychain is always a [`MemoryKeyStore`] or
//! another in-memory fake: no test touches the person's keychain.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hangar_team_crypto::notes::{self as crypto, KeyRing, NotesRecoveryCode, VaultId, NOTE_FORMAT};
use hangar_team_crypto::{Entropy, EntropyError};
use zeroize::Zeroizing;

use super::format::*;
use super::git::{self, Git};
use super::keychain::{KeyStore, KeychainError, MemoryKeyStore};
use super::*;
use crate::test_support::TempDir;

pub(super) const LABEL: &str = "other version";
pub(super) const UNTITLED: &str = "Untitled";

// Hangar's known answers (`crates/hangar-team-crypto/src/notes.rs` at eedbfa40, recomputed by its
// `test_vectors.py`).
const VECTOR_NOTE_ID: &str = "00112233-4455-4677-8899-aabbccddeeff";
const VECTOR_NOTE_PLAINTEXT: &str = "{\"v\":1,\"title\":\"Plan\",\"created\":1762770000000,\"updated\":1762770000000,\"by\":\"\"}\n# Plan\n";
const VECTOR_NOTE_FILE: &str = "hangar-note 1 3031323334353637\ncHFyc3R1dnd4eXp7fH1-f4CBgoOEhYaHVVcb1iMFYbDuyqNY_m42F1mcGjtbU45gmts72kIGRcJwbk221znv_Bay0h-rMdX0HPx64EOLPjvpJkd0h_ZnZnBkWd0QEa4VOFrLY8wdZiaJztTLEtVtfKnDr5lW4gZWFsB8gbsPN9TOAK5IYWAT62XPbOeKFRMUgSUAYI6sHWvO4COdocc-6sOs4OL1Vl7hX4323ZWc6rQ-L1RUQPFZkENAB3etrmFTbwjjCeLaseslc25KX4w0D-NXRkFT5qrJt4CmtBKPeJWQ8jLMI-BRse54AQUj7oOZM0oAAENKCdYwsf4WO006d2DeUsIKRZBKxKTB5JGC5buzuF195FkyXeW9OxnR9h4S74CyNgUIsJI\n";
const VECTOR_NOTES_CODE: &str = "N289-34MK-JJAS-D5WR-K6D9-Q74X-KTFN-7EZ3";
const VECTOR_NOTES_CODE_SLOT: &str = "AbCxsrO0tba3uLm6u7y9vr_AwcLDxMXGx0bpvJbLSUbivz_MPfpNIhFcAkRjuIMog6Olf1RwlQYplwUqSscF-caFaoqSBGNShGUcti_GHvxSPFc";
const VECTOR_NOTES_KEYCHAIN: &str =
    "v1 3031323334353637:38393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f5051525354555657";
/// A team recovery code (version 1): typed as a notes code it is the `teamCode` answer.
const VECTOR_RECOVERY_CODE: &str = "0481-24GK-2GAH-C5RR-34D1-P70X-3RFW-2KAP";

/// Hands out `len` bytes counting up from `start`, then fails: the vectors' entropy.
struct Counting(Vec<u8>, usize);

impl Counting {
    fn new(start: u8, len: usize) -> Self {
        Self(
            (0..len)
                .map(|i| start.wrapping_add(u8::try_from(i).unwrap()))
                .collect(),
            0,
        )
    }
}

impl Entropy for Counting {
    fn fill(&mut self, dest: &mut [u8]) -> Result<(), EntropyError> {
        let end = self.1 + dest.len();
        dest.copy_from_slice(self.0.get(self.1..end).ok_or(EntropyError)?);
        self.1 = end;
        Ok(())
    }
}

fn vector_vault() -> VaultId {
    VaultId::generate(&mut Counting::new(0x20, 16)).unwrap()
}

fn vector_ring() -> KeyRing {
    KeyRing::generate(&mut Counting::new(0x30, 40)).unwrap()
}

#[test]
fn hangars_known_answers_come_out_of_the_vendored_code() {
    let vault = vector_vault();
    let ring = vector_ring();
    assert_eq!(*ring.to_keychain(), VECTOR_NOTES_KEYCHAIN);
    let code = NotesRecoveryCode::generate(&mut Counting::new(0x90, 16)).unwrap();
    assert_eq!(*code.reveal(), VECTOR_NOTES_CODE);
    let slot = crypto::seal_code_slot(&ring, &vault, &code, &mut Counting::new(0xb0, 24)).unwrap();
    assert_eq!(slot, VECTOR_NOTES_CODE_SLOT);
    let file = crypto::seal_note(
        &ring,
        &vault,
        VECTOR_NOTE_ID,
        VECTOR_NOTE_PLAINTEXT.as_bytes(),
        &mut Counting::new(0x70, 24),
    )
    .unwrap();
    assert_eq!(file, VECTOR_NOTE_FILE);
    assert_eq!(NOTE_FORMAT, 1);
    // The plaintext this module writes is the vector's, byte for byte.
    let plain = Plain {
        meta: NoteMeta {
            v: 1,
            title: "Plan".to_owned(),
            created: 1_762_770_000_000,
            updated: 1_762_770_000_000,
            by: String::new(),
        },
        body: Zeroizing::new("# Plan\n".to_owned()),
    };
    assert_eq!(
        encode_plain(&plain).unwrap().as_slice(),
        VECTOR_NOTE_PLAINTEXT.as_bytes()
    );
    assert_eq!(
        decode_plain(VECTOR_NOTE_PLAINTEXT.as_bytes(), UNTITLED).unwrap(),
        plain
    );
}

#[test]
fn vault_json_round_trips_and_refuses_damage() {
    let vault = Vault {
        vault: VaultId::from_hex("00112233445566778899aabbccddeeff").unwrap(),
        mode: VaultMode::Solo {
            code_slot: "AQID".to_owned(),
        },
    };
    let text = vault_json(&vault);
    assert_eq!(
        text,
        "{\n  \"format\": 1,\n  \"vault\": \"00112233445566778899aabbccddeeff\",\n  \"mode\": \"solo\",\n  \"codeSlot\": \"AQID\"\n}\n"
    );
    assert_eq!(parse_vault(text.as_bytes()), VaultFile::Known(vault));
    let team = Vault {
        vault: VaultId::from_hex("00112233445566778899aabbccddeeff").unwrap(),
        mode: VaultMode::Team {
            team: "0011223344556677".to_owned(),
        },
    };
    assert_eq!(
        vault_json(&team),
        "{\n  \"format\": 1,\n  \"vault\": \"00112233445566778899aabbccddeeff\",\n  \"mode\": \"team\",\n  \"team\": \"0011223344556677\"\n}\n"
    );
    assert_eq!(
        parse_vault(vault_json(&team).as_bytes()),
        VaultFile::Known(team)
    );
    // Unknown keys are tolerated.
    assert!(matches!(
        parse_vault(
            br#"{"format":1,"vault":"00112233445566778899aabbccddeeff","mode":"solo","codeSlot":"x","later":true}"#
        ),
        VaultFile::Known(_)
    ));
    for (text, want) in [
        (r#"{"format":2}"#, VaultFile::Newer),
        (
            r#"{"format":1,"vault":"00112233445566778899aabbccddeeff","mode":"group"}"#,
            VaultFile::Newer,
        ),
        (r#"{"format":0}"#, VaultFile::Damaged),
        (
            r#"{"format":1.0,"vault":"00112233445566778899aabbccddeeff","mode":"solo","codeSlot":"x"}"#,
            VaultFile::Damaged,
        ),
        ("not json", VaultFile::Damaged),
        ("[1]", VaultFile::Damaged),
        (
            r#"{"format":1,"vault":"00","mode":"solo","codeSlot":"x"}"#,
            VaultFile::Damaged,
        ),
        (
            r#"{"format":1,"vault":"00112233445566778899AABBCCDDEEFF","mode":"solo","codeSlot":"x"}"#,
            VaultFile::Damaged,
        ),
        (
            r#"{"format":1,"vault":"00112233445566778899aabbccddeeff","mode":"solo"}"#,
            VaultFile::Damaged,
        ),
        (
            r#"{"format":1,"vault":"00112233445566778899aabbccddeeff","mode":"solo","codeSlot":""}"#,
            VaultFile::Damaged,
        ),
        (
            r#"{"format":1,"vault":"00112233445566778899aabbccddeeff"}"#,
            VaultFile::Damaged,
        ),
        (
            r#"{"format":1,"vault":"00112233445566778899aabbccddeeff","mode":"team","team":"XYZ"}"#,
            VaultFile::Damaged,
        ),
    ] {
        assert_eq!(parse_vault(text.as_bytes()), want, "{text}");
    }
    let mut big = b"{\"format\":1,\"pad\":\"".to_vec();
    big.resize(MAX_VAULT_BYTES + 1, b'x');
    assert_eq!(parse_vault(&big), VaultFile::Damaged);
}

fn plain(title: &str, updated: u64, by: &str, body: &str) -> Plain {
    Plain {
        meta: NoteMeta {
            v: 1,
            title: title.to_owned(),
            created: 1,
            updated,
            by: by.to_owned(),
        },
        body: Zeroizing::new(body.to_owned()),
    }
}

#[test]
fn the_plaintext_starts_with_hangars_meta_line() {
    let note = plain("Plan", 5, "", "# Plan\nline\n");
    let bytes = encode_plain(&note).unwrap();
    assert!(bytes.starts_with(
        b"{\"v\":1,\"title\":\"Plan\",\"created\":1,\"updated\":5,\"by\":\"\"}\n# Plan\n"
    ));
    assert_eq!(decode_plain(&bytes, UNTITLED).unwrap(), note);
    // An empty body, unknown fields, a refused title, a newer and a broken line.
    assert_eq!(
        decode_plain(
            b"{\"v\":1,\"title\":\"\",\"created\":1,\"updated\":2,\"by\":\"\",\"x\":3}\n",
            UNTITLED
        )
        .unwrap(),
        plain(UNTITLED, 2, "", "")
    );
    assert!(matches!(
        decode_plain(
            b"{\"v\":2,\"title\":\"a\",\"created\":1,\"updated\":2,\"by\":\"\"}\n",
            UNTITLED
        ),
        Err(VaultError::NewerFormat)
    ));
    for bad in [
        &b"{\"v\":0,\"title\":\"a\",\"created\":1,\"updated\":2,\"by\":\"\"}\n"[..],
        b"{\"v\":1,\"title\":\"a\",\"created\":1,\"updated\":2}\n",
        b"no line feed",
        b"{\"v\":1,\"title\":\"a\",\"created\":1,\"updated\":2,\"by\":\"\"}\n\xff",
    ] {
        assert!(matches!(
            decode_plain(bad, UNTITLED),
            Err(VaultError::Unreadable)
        ));
    }
}

#[test]
fn conflicts_keep_both_versions() {
    let ours = plain("Plan", 10, "Ada", "ours");
    let theirs = plain("Plan", 20, "Bob", "theirs");
    assert_eq!(
        resolve(Some(&ours), Some(&theirs), LABEL),
        Some(Resolution::KeepBoth {
            keep_ours: false,
            copy_title: "Plan (other version, Ada)".to_owned()
        })
    );
    let solo = plain("Plan", 20, "", "solo");
    assert_eq!(
        resolve(Some(&theirs), Some(&solo), LABEL),
        Some(Resolution::KeepBoth {
            keep_ours: true,
            copy_title: "Plan (other version)".to_owned()
        })
    );
    let same = plain("Plan", 30, "Bob", "theirs");
    assert_eq!(
        resolve(Some(&same), Some(&theirs), LABEL),
        Some(Resolution::KeepOurs)
    );
    assert_eq!(
        resolve(Some(&ours), None, LABEL),
        Some(Resolution::KeepOurs)
    );
    assert_eq!(
        resolve(None, Some(&theirs), LABEL),
        Some(Resolution::KeepTheirs)
    );
    assert_eq!(resolve(None, None, LABEL), None);
    let long = "x".repeat(crate::notes::MAX_TITLE_CHARS);
    let title = copy_title(&long, LABEL, "");
    assert_eq!(title.chars().count(), crate::notes::MAX_TITLE_CHARS);
    assert!(title.ends_with(" (other version)"));
}

#[test]
fn labels_and_ids_are_checked() {
    assert_eq!(check_label(" second copy ").unwrap(), "second copy");
    for bad in ["", "a\nb", "a(b", "a)b", "a,b", &"x".repeat(41)] {
        assert!(check_label(bad).is_err(), "{bad:?}");
    }
    assert_eq!(
        check_id("0F8E2C1A-5B6D-4E7F-8A9B-0C1D2E3F4A5B").unwrap(),
        "0f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b"
    );
    for bad in [
        "",
        "../x",
        "0f8e2c1a5b6d4e7f8a9b0c1d2e3f4a5b",
        "0f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5g",
    ] {
        assert!(matches!(check_id(bad), Err(VaultError::InvalidId)), "{bad}");
    }
}

#[test]
fn git_output_parsing() {
    let list = b"worktree C:/work/repo\nHEAD abc\nbranch refs/heads/main\n\nworktree C:/work/task\nHEAD def\n\n";
    assert_eq!(
        git::main_worktree(list),
        Some(git::native_path("C:/work/repo"))
    );
    assert_eq!(
        git::main_worktree(b"worktree /srv/repo.git\nbare\n\n"),
        None
    );
    assert_eq!(git::main_worktree(b""), None);
    let status = b"UU .hangar/notes/0f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b.note\0?? .hangar/notes/vault.json\0R  .hangar/notes/b.note\0.hangar/notes/a.note\0";
    let entries = git::parse_status(status);
    assert_eq!(entries.len(), 3);
    assert!(entries[0].unmerged());
    assert!(!entries[1].unmerged());
    assert_eq!(
        note_path_id(&entries[0].path),
        Some("0f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b")
    );
    assert_eq!(note_path_id(".hangar/notes/vault.json"), None);
    assert_eq!(
        note_path_id(".hangar/notes/sub/0f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b.note"),
        None
    );
    for (code, want) in [
        ("UU", Some((true, true))),
        ("AA", Some((true, true))),
        ("UD", Some((true, false))),
        ("AU", Some((true, false))),
        ("DU", Some((false, true))),
        ("UA", Some((false, true))),
        ("DD", None),
        ("M ", None),
    ] {
        assert_eq!(git::expected_stages(code), want, "{code}");
    }
    let (filters, hooks) = git::config_names(
        b"filter.lfs.clean\ngit-lfs clean -- %f\0filter.with.dots.smudge\nx\0hook.lint.command\nx\0",
    )
    .unwrap();
    assert_eq!(
        filters.into_iter().collect::<Vec<_>>(),
        ["lfs", "with.dots"]
    );
    assert_eq!(hooks.into_iter().collect::<Vec<_>>(), ["lint"]);
    assert_eq!(git::config_names(b"filter.a=b.clean\nx\0"), None);
}

#[test]
fn git_runs_hardened() {
    let Some(g) = system_git() else { return };
    let dir = TempDir::new("vault-argv");
    let command = g.test_command(dir.path(), &["status"]);
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    for wanted in [
        "--no-pager",
        "core.fsmonitor=false",
        "hook.post-index-change.enabled=false",
        "hook.post-checkout.enabled=false",
    ] {
        assert!(args.iter().any(|arg| arg == wanted), "{wanted}: {args:?}");
    }
    assert!(args.iter().any(|arg| arg.starts_with("core.hooksPath=")));
    assert_eq!(args.last().map(String::as_str), Some("status"));
    let envs: Vec<(String, Option<String>)> = command
        .get_envs()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.map(|v| v.to_string_lossy().into_owned()),
            )
        })
        .collect();
    for (key, value) in [
        ("GIT_OPTIONAL_LOCKS", "0"),
        ("GIT_NO_LAZY_FETCH", "1"),
        ("GIT_ALLOW_PROTOCOL", "none"),
        ("GIT_TERMINAL_PROMPT", "0"),
    ] {
        assert!(
            envs.contains(&(key.to_owned(), Some(value.to_owned()))),
            "{key}"
        );
    }
    assert!(git::is_git_variable(std::ffi::OsStr::new("git_dir")));
    assert!(!git::is_git_variable(std::ffi::OsStr::new("GITHUB_TOKEN")));
}

// ----- Fixtures ------------------------------------------------------------------------------

/// git on PATH, or `None` (the integration tests then skip).
pub(super) fn system_git() -> Option<Git> {
    let git = Git::locate().ok();
    if git.is_none() {
        eprintln!("git not on PATH, skipping");
    }
    git
}

/// A plain git call for the fixtures (commits, merges), never the module's own runner: fixed
/// identity, no signing, no line ending changes, the person's environment and global hooks out.
fn fixture(repo: &Path, args: &[&str], hooks: Option<&Path>) -> bool {
    let hooks_dir = hooks.map_or_else(|| repo.join(".no-hooks"), Path::to_path_buf);
    let mut command = Command::new("git");
    command
        .args([
            "-c",
            "user.name=Hangar Note Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
            "-c",
            "core.editor=true",
            "-c",
        ])
        .arg(format!("core.hooksPath={}", hooks_dir.display()))
        .args(args)
        .current_dir(repo);
    for (key, _) in std::env::vars_os() {
        if git::is_git_variable(&key) {
            command.env_remove(&key);
        }
    }
    command.output().unwrap().status.success()
}

pub(super) fn git_ok(repo: &Path, args: &[&str]) {
    assert!(fixture(repo, args, None), "git {args:?}");
}

pub(super) fn git_fails(repo: &Path, args: &[&str]) {
    assert!(!fixture(repo, args, None), "git {args:?} should fail");
}

pub(super) fn git_out(repo: &Path, args: &[&str]) -> Vec<u8> {
    let mut command = Command::new("git");
    command.args(args).current_dir(repo);
    for (key, _) in std::env::vars_os() {
        if git::is_git_variable(&key) {
            command.env_remove(&key);
        }
    }
    command.output().unwrap().stdout
}

pub(super) fn unmerged(repo: &Path) -> Vec<git::StatusEntry> {
    git::parse_status(&git_out(
        repo,
        &["status", "--porcelain=v1", "-z", "--", NOTES_PATH],
    ))
    .into_iter()
    .filter(git::StatusEntry::unmerged)
    .collect()
}

/// A repository with one commit.
pub(super) fn committed_repo(dir: &Path) -> PathBuf {
    let repo = dir.join("repo");
    fs::create_dir_all(&repo).unwrap();
    git_ok(&repo, &["init", "--quiet", "--initial-branch=main"]);
    fs::write(repo.join("readme.txt"), "x\n").unwrap();
    git_ok(&repo, &["add", "readme.txt"]);
    git_ok(&repo, &["commit", "-qm", "root"]);
    repo
}

pub(super) fn store(dir: &Path) -> (SharedNotes, Arc<MemoryKeyStore>) {
    let keys = Arc::new(MemoryKeyStore::default());
    (SharedNotes::new(&dir.join("app"), keys.clone()), keys)
}

/// A committed repository with shared notes turned on; returns it, the store and the code.
pub(super) fn enabled(dir: &Path) -> (PathBuf, SharedNotes, Arc<MemoryKeyStore>, String) {
    let repo = committed_repo(dir);
    let (notes, keys) = store(dir);
    assert_eq!(
        notes.status(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Off
    );
    let code = notes.prepare(&repo).unwrap().to_string();
    assert!(matches!(
        notes.enable(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Unlocked { .. }
    ));
    (repo, notes, keys, code)
}

pub(super) fn vault_of(repo: &Path) -> Vault {
    match parse_vault(&fs::read(repo.join(NOTES_PATH).join(VAULT_FILE)).unwrap()) {
        VaultFile::Known(vault) => vault,
        other => panic!("{other:?}"),
    }
}

pub(super) fn note_path(repo: &Path, id: &str) -> PathBuf {
    repo.join(NOTES_PATH).join(format!("{id}{NOTE_EXTENSION}"))
}

// ----- Turning on, unlocking -----------------------------------------------------------------

#[test]
fn outside_a_repository_there_is_no_shared_group() {
    let dir = TempDir::new("vault-none");
    let (notes, _) = store(dir.path());
    let missing = dir.path().join("missing");
    assert_eq!(
        notes.status(&missing, LABEL, UNTITLED).unwrap(),
        SharedStatus::Unavailable
    );
    assert!(matches!(
        notes.prepare(&missing),
        Err(VaultError::NotRepository)
    ));
    assert!(matches!(
        notes.status(Path::new("relative"), LABEL, UNTITLED),
        Err(VaultError::NotRepository)
    ));
}

#[test]
fn turning_on_writes_hangars_files_and_the_keychain_first() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-on");
    let repo = committed_repo(dir.path());
    let (notes, keys) = store(dir.path());
    let code = notes.prepare(&repo).unwrap();
    assert!(code.starts_with('N'));
    assert_eq!(code.len(), 39);
    assert_eq!(code.split('-').count(), 8);
    // A second dialog gets the same code; nothing is on disk yet.
    assert_eq!(*notes.prepare(&repo).unwrap(), *code);
    assert_eq!(*notes.pending_code(&repo).unwrap(), *code);
    assert!(!repo.join(".hangar").exists());
    notes.enable(&repo, LABEL, UNTITLED).unwrap();
    let folder = repo.join(NOTES_PATH);
    assert_eq!(
        fs::read_to_string(folder.join(ATTRIBUTES_FILE)).unwrap(),
        "* -text -diff -merge\n"
    );
    assert_eq!(
        fs::read_to_string(folder.join(README_FILE)).unwrap(),
        README
    );
    let vault = vault_of(&repo);
    let VaultMode::Solo { code_slot } = &vault.mode else {
        panic!("solo");
    };
    // The slot opens with the code shown, and the keychain holds the same ring.
    let ring = crypto::open_code_slot(
        code_slot,
        &vault.vault,
        &NotesRecoveryCode::parse(&code).unwrap(),
    )
    .unwrap();
    let stored = keys
        .get(&format!("notes/{}", vault.vault.to_hex()))
        .unwrap()
        .unwrap();
    assert_eq!(*stored, *ring.to_keychain());
    assert_eq!(stored.len(), 84);
    // The setup is gone, and turning on twice is refused.
    assert!(matches!(
        notes.pending_code(&repo),
        Err(VaultError::NoSetup)
    ));
    assert!(matches!(notes.prepare(&repo), Err(VaultError::AlreadyOn)));
    // Nothing is staged.
    let status = String::from_utf8(git_out(&repo, &["status", "--porcelain"])).unwrap();
    assert!(
        status.lines().all(|line| line.starts_with("??")),
        "{status}"
    );
}

#[test]
fn a_cancelled_setup_drops_its_code() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-cancel");
    let repo = committed_repo(dir.path());
    let (notes, _) = store(dir.path());
    let first = notes.prepare(&repo).unwrap();
    notes.cancel(&repo).unwrap();
    assert!(matches!(
        notes.enable(&repo, LABEL, UNTITLED),
        Err(VaultError::NoSetup)
    ));
    assert_ne!(*notes.prepare(&repo).unwrap(), *first);
}

#[test]
fn another_computer_unlocks_with_the_code_and_gets_plain_answers_for_wrong_ones() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-unlock");
    let (repo, notes, _, code) = enabled(dir.path());
    let id = notes.create(&repo, "Plan").unwrap().id;
    let version = notes.read(&repo, &id).unwrap().version;
    notes
        .save(&repo, &id, "secret marker-71c", &version, LABEL)
        .unwrap();

    let (second, keys) = store(&dir.path().join("second"));
    assert_eq!(
        second.status(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Locked {
            reason: LockReason::NeedsCode
        }
    );
    assert!(matches!(second.read(&repo, &id), Err(VaultError::Locked)));
    let other = NotesRecoveryCode::generate(&mut hangar_team_crypto::OsEntropy)
        .unwrap()
        .reveal();
    assert_eq!(
        second.unlock(&repo, &other, LABEL, UNTITLED).unwrap(),
        Unlock::WrongCode
    );
    assert_eq!(
        second.unlock(&repo, "nonsense", LABEL, UNTITLED).unwrap(),
        Unlock::WrongCode
    );
    // The last two characters hold checksum bits only: other ones than the code's own leave the
    // entropy as it is and always break the checksum (a random code ending in "00" made "00" the
    // code itself once in 1024 runs).
    let last = &code[37..];
    let typo = format!(
        "{}{}",
        &code.replacen('-', "", 1)[..code.len() - 3],
        if last == "00" { "11" } else { "00" }
    );
    assert_ne!(typo.replace('-', ""), code.replace('-', ""));
    assert_eq!(
        second.unlock(&repo, &typo, LABEL, UNTITLED).unwrap(),
        Unlock::Typo
    );
    assert_eq!(
        second
            .unlock(&repo, VECTOR_RECOVERY_CODE, LABEL, UNTITLED)
            .unwrap(),
        Unlock::TeamCode
    );
    // Lower case and spaces are fine.
    let typed = code.to_lowercase().replace('-', " ");
    assert!(matches!(
        second.unlock(&repo, &typed, LABEL, UNTITLED).unwrap(),
        Unlock::Unlocked {
            status: SharedStatus::Unlocked { .. }
        }
    ));
    assert_eq!(second.read(&repo, &id).unwrap().text, "secret marker-71c");
    let account = format!("notes/{}", vault_of(&repo).vault.to_hex());
    assert!(keys.get(&account).unwrap().is_some());
    // The next run reads the ring from the keychain.
    let third = SharedNotes::new(&dir.path().join("third"), keys);
    assert_eq!(third.read(&repo, &id).unwrap().text, "secret marker-71c");
}

/// Hangar's files, made from its known answers, open here: the vault as Hangar wrote it, the
/// code it showed, and the note file it sealed.
#[test]
fn a_vault_hangar_wrote_opens_with_its_code() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-hangar");
    let repo = committed_repo(dir.path());
    let folder = repo.join(NOTES_PATH);
    fs::create_dir_all(&folder).unwrap();
    let vault = Vault {
        vault: vector_vault(),
        mode: VaultMode::Solo {
            code_slot: VECTOR_NOTES_CODE_SLOT.to_owned(),
        },
    };
    fs::write(folder.join(VAULT_FILE), vault_json(&vault)).unwrap();
    fs::write(
        folder.join(format!("{VECTOR_NOTE_ID}{NOTE_EXTENSION}")),
        VECTOR_NOTE_FILE,
    )
    .unwrap();
    let (notes, keys) = store(dir.path());
    assert!(matches!(
        notes
            .unlock(&repo, VECTOR_NOTES_CODE, LABEL, UNTITLED)
            .unwrap(),
        Unlock::Unlocked { .. }
    ));
    assert_eq!(
        *keys
            .get(&format!("notes/{}", vector_vault().to_hex()))
            .unwrap()
            .unwrap(),
        VECTOR_NOTES_KEYCHAIN
    );
    let note = notes.read(&repo, VECTOR_NOTE_ID).unwrap();
    assert_eq!(note.title, "Plan");
    assert_eq!(note.text, "# Plan\n");
    assert_eq!(note.updated_at, 1_762_770_000_000);
    assert_eq!(
        note.version,
        crate::notes::content_version(VECTOR_NOTE_FILE.as_bytes())
    );
    // A keychain entry Hangar wrote opens it too, without the code.
    let (fresh, fresh_keys) = store(&dir.path().join("fresh"));
    fresh_keys
        .set(
            &format!("notes/{}", vector_vault().to_hex()),
            VECTOR_NOTES_KEYCHAIN,
        )
        .unwrap();
    assert_eq!(fresh.read(&repo, VECTOR_NOTE_ID).unwrap().text, "# Plan\n");
}

#[test]
fn an_unusable_keychain_entry_is_never_overwritten() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-unusable");
    let (repo, notes, _, code) = enabled(dir.path());
    let id = notes.create(&repo, "Plan").unwrap().id;
    let account = format!("notes/{}", vault_of(&repo).vault.to_hex());
    for unusable in [
        "v2 0011223344556677:00",
        "v1 0011223344556677",
        "V1 x",
        "v1  a:b",
    ] {
        let (second, keys) = store(&dir.path().join("second"));
        keys.set(&account, unusable).unwrap();
        // The code still opens the notes for this run ...
        assert!(matches!(
            second.unlock(&repo, &code, LABEL, UNTITLED).unwrap(),
            Unlock::Unlocked { .. }
        ));
        assert!(second.read(&repo, &id).is_ok());
        // ... and the entry stays exactly as it was.
        assert_eq!(
            *keys.get(&account).unwrap().unwrap(),
            unusable,
            "{unusable}"
        );
    }
}

/// A keychain whose writes fail, and one whose reads fail.
struct FailingStore {
    reads: bool,
}

impl KeyStore for FailingStore {
    fn get(&self, _: &str) -> Result<Option<Zeroizing<String>>, KeychainError> {
        if self.reads {
            Err(KeychainError::Failed)
        } else {
            Ok(None)
        }
    }
    fn set(&self, _: &str, _: &str) -> Result<(), KeychainError> {
        Err(KeychainError::Denied)
    }
}

#[test]
fn a_failing_keychain_keeps_the_setup_and_writes_no_files() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-keychain-fails");
    let repo = committed_repo(dir.path());
    for reads in [false, true] {
        let notes = SharedNotes::new(&dir.path().join("app"), Arc::new(FailingStore { reads }));
        let code = notes.prepare(&repo).unwrap();
        assert!(matches!(
            notes.enable(&repo, LABEL, UNTITLED),
            Err(VaultError::Keychain(_))
        ));
        assert_eq!(*notes.pending_code(&repo).unwrap(), *code);
        assert!(!repo.join(".hangar").exists());
    }
}

#[test]
fn the_memory_store_refuses_accounts_outside_notes() {
    let keys = MemoryKeyStore::default();
    assert_eq!(keys.get("team/0011"), Err(KeychainError::Account));
    assert_eq!(keys.set("team/0011", "x"), Err(KeychainError::Account));
    assert_eq!(keys.set("notes/", "x"), Err(KeychainError::Account));
    assert_eq!(
        keys.set("notes/ab", &"x".repeat(keychain::MAX_VALUE_UNITS + 1)),
        Err(KeychainError::TooLong)
    );
    assert!(!format!("{keys:?}").contains("secret"));
}

// ----- Notes ---------------------------------------------------------------------------------

#[test]
fn notes_are_created_read_saved_and_renamed() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-notes");
    let (repo, notes, _, _) = enabled(dir.path());
    let created = notes.create(&repo, "Plan").unwrap();
    assert_eq!(created.text, "");
    assert_eq!(created.created_at, created.updated_at);
    let path = note_path(&repo, &created.id);
    let sealed = fs::read(&path).unwrap();
    assert!(sealed.starts_with(b"hangar-note 1 "));
    assert_eq!(created.version, crate::notes::content_version(&sealed));
    // Nothing of the title or the text is readable in the file.
    let Saved::Saved { version } = notes
        .save(
            &repo,
            &created.id,
            "marker-plain-4e1",
            &created.version,
            LABEL,
        )
        .unwrap()
    else {
        panic!("saved");
    };
    let bytes = fs::read(&path).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("marker-plain-4e1"));
    assert!(!String::from_utf8_lossy(&bytes).contains("Plan"));
    // An unchanged text writes nothing.
    assert_eq!(
        notes
            .save(&repo, &created.id, "marker-plain-4e1", &version, LABEL)
            .unwrap(),
        Saved::Saved {
            version: version.clone()
        }
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    // Renaming returns the new version, and the same title writes nothing.
    let renamed = notes
        .rename(&repo, &created.id, "Plan B", &version)
        .unwrap();
    assert_ne!(renamed, version);
    assert_eq!(
        notes
            .rename(&repo, &created.id, " Plan B ", &renamed)
            .unwrap(),
        renamed
    );
    // A rename or delete against bytes that changed meanwhile does nothing.
    let bytes = fs::read(&path).unwrap();
    assert!(matches!(
        notes.rename(&repo, &created.id, "Plan C", &version),
        Err(VaultError::Changed)
    ));
    assert!(matches!(
        notes.delete(&repo, &created.id, &version),
        Err(VaultError::Changed)
    ));
    assert_eq!(VaultError::Changed.code(), "changed");
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let read = notes.read(&repo, &created.id.to_uppercase()).unwrap();
    assert_eq!(read.title, "Plan B");
    assert_eq!(read.text, "marker-plain-4e1");
    assert_eq!(read.version, renamed);
    assert!(read.updated_at >= created.updated_at);
    let listed = notes.list(&repo).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].title, "Plan B");
    assert!(matches!(
        notes.create(&repo, " "),
        Err(VaultError::InvalidTitle(_))
    ));
    assert!(matches!(
        notes.save(
            &repo,
            &created.id,
            &"x".repeat(crate::notes::MAX_NOTE_BYTES + 1),
            &renamed,
            LABEL
        ),
        Err(VaultError::TooLarge)
    ));
    assert!(matches!(
        notes.read(&repo, "../x"),
        Err(VaultError::InvalidId)
    ));
    assert!(matches!(
        notes.read(&repo, "0f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b"),
        Err(VaultError::UnknownNote)
    ));
}

/// Contract "shared-vault 1": the other app saved (or deleted) the note after the editor read
/// it. Its version stays; the editor's text becomes a new note.
#[test]
fn a_save_never_replaces_a_version_another_app_wrote() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-byte-check");
    let (repo, notes, keys, _) = enabled(dir.path());
    let id = notes.create(&repo, "Plan").unwrap().id;
    let opened = notes.read(&repo, &id).unwrap();
    // "Hangar" (a second store with the same keychain) saves in between.
    let hangar = SharedNotes::new(&dir.path().join("hangar"), keys);
    let theirs = hangar.read(&repo, &id).unwrap();
    hangar
        .save(&repo, &id, "from hangar", &theirs.version, LABEL)
        .unwrap();
    let saved = notes
        .save(&repo, &id, "from the editor", &opened.version, LABEL)
        .unwrap();
    let Saved::SavedAsCopy {
        id: copy,
        title,
        version,
    } = saved
    else {
        panic!("{saved:?}");
    };
    assert_ne!(copy, id);
    assert_eq!(title, "Plan (other version)");
    assert_eq!(notes.read(&repo, &id).unwrap().text, "from hangar");
    let copied = notes.read(&repo, &copy).unwrap();
    assert_eq!(copied.text, "from the editor");
    assert_eq!(copied.version, version);
    // The same text the other app saved needs no copy.
    let again = notes
        .save(&repo, &id, "from hangar", &opened.version, LABEL)
        .unwrap();
    assert!(matches!(again, Saved::Saved { .. }));
    assert_eq!(notes.list(&repo).unwrap().len(), 2);
    // Deleted by the other app: the text is kept as a copy under the title last seen.
    let current = notes.read(&repo, &id).unwrap();
    hangar.delete(&repo, &id, &current.version).unwrap();
    let Saved::SavedAsCopy { title, .. } = notes
        .save(&repo, &id, "still typing", &current.version, LABEL)
        .unwrap()
    else {
        panic!("copy");
    };
    assert_eq!(title, "Plan (other version)");
    assert!(!note_path(&repo, &id).exists());
}

#[test]
fn every_write_waits_for_the_repository_lock() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-lock");
    let (repo, notes, _, _) = enabled(dir.path());
    let created = notes.create(&repo, "Plan").unwrap();
    let project = notes.project(&repo).unwrap();
    // The lock lives in the git common dir, never in the worktree.
    let lock_path = SharedNotes::lock_path(&project).unwrap();
    assert_eq!(lock_path.file_name().unwrap(), "hangar-notes.lock");
    assert!(lock_path.parent().unwrap().ends_with(".git"));
    let path = note_path(&repo, &created.id);
    let before = fs::read(&path).unwrap();
    // "Hangar" holds the lock: nothing is written, the answer is `busy`.
    let held = crate::fsio::take_lock(&lock_path, Duration::ZERO, Duration::ZERO).unwrap();
    let saved = notes.save(&repo, &created.id, "blocked", &created.version, LABEL);
    assert!(matches!(saved, Err(VaultError::Busy)), "{saved:?}");
    assert_eq!(saved.unwrap_err().code(), BUSY_CODE);
    assert!(matches!(
        notes.create(&repo, "Other"),
        Err(VaultError::Busy)
    ));
    assert!(matches!(
        notes.delete(&repo, &created.id, &created.version),
        Err(VaultError::Busy)
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(notes.list(&repo).unwrap().len(), 1);
    drop(held);
    assert!(matches!(
        notes
            .save(&repo, &created.id, "free", &created.version, LABEL)
            .unwrap(),
        Saved::Saved { .. }
    ));
}

#[test]
fn trash_restore_and_files_that_do_not_open() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-trash");
    let (repo, notes, _, _) = enabled(dir.path());
    let id = notes.create(&repo, "Plan").unwrap().id;
    let path = note_path(&repo, &id);
    let sealed = fs::read(&path).unwrap();
    delete(&notes, &repo, &id);
    assert!(!path.exists());
    let vault = vault_of(&repo).vault.to_hex();
    let trash = dir
        .path()
        .join("app")
        .join("shared")
        .join(vault)
        .join(".trash");
    assert_eq!(fs::read_dir(&trash).unwrap().count(), 1);
    let trashed = notes.list_trash(&repo).unwrap();
    assert_eq!(trashed.len(), 1);
    assert_eq!(trashed[0].title, "Plan");
    // Restored with its exact bytes under its own id.
    assert_eq!(notes.restore(&repo, &id).unwrap(), id);
    assert_eq!(fs::read(&path).unwrap(), sealed);
    assert!(notes.list_trash(&repo).unwrap().is_empty());
    // Under a new id while the old one is taken again.
    delete(&notes, &repo, &id);
    fs::write(&path, &sealed).unwrap();
    let fresh = notes.restore(&repo, &id).unwrap();
    assert_ne!(fresh, id);
    assert_eq!(notes.read(&repo, &fresh).unwrap().title, "Plan");
    // A file of another vault or a damaged one is counted, not listed.
    fs::write(
        note_path(&repo, "0f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b"),
        "hangar-note 1 0011223344556677\nAAAA\n",
    )
    .unwrap();
    fs::write(
        note_path(&repo, "1f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b"),
        "damaged",
    )
    .unwrap();
    let SharedStatus::Unlocked { unreadable, .. } = notes.status(&repo, LABEL, UNTITLED).unwrap()
    else {
        panic!("unlocked");
    };
    assert_eq!(unreadable, 2);
    assert_eq!(notes.list(&repo).unwrap().len(), 2);
}

#[test]
fn a_team_vault_without_hangar_is_never_written() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-team");
    let repo = committed_repo(dir.path());
    let folder = repo.join(NOTES_PATH);
    fs::create_dir_all(&folder).unwrap();
    let team = Vault {
        vault: vector_vault(),
        mode: VaultMode::Team {
            team: "0011223344556677".to_owned(),
        },
    };
    fs::write(folder.join(VAULT_FILE), vault_json(&team)).unwrap();
    let (notes, keys) = store(dir.path());
    // Even with a ring of its solo days in the keychain.
    keys.set(
        &format!("notes/{}", vector_vault().to_hex()),
        VECTOR_NOTES_KEYCHAIN,
    )
    .unwrap();
    // Without Hangar's team routes it opens nothing and writes nothing, whatever the keychain
    // holds (ADR 0022).
    assert_eq!(
        notes.status(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Team {
            reason: TeamReason::HangarNotRunning
        }
    );
    let error = notes.create(&repo, "Plan").unwrap_err();
    assert_eq!(error.code(), HANGAR_NOT_RUNNING_CODE);
    assert_eq!(
        notes.list(&repo).unwrap_err().code(),
        HANGAR_NOT_RUNNING_CODE
    );
    assert!(matches!(
        notes.unlock(&repo, VECTOR_NOTES_CODE, LABEL, UNTITLED),
        Err(VaultError::TeamVault)
    ));
    assert!(matches!(notes.prepare(&repo), Err(VaultError::AlreadyOn)));
    let files: Vec<_> = fs::read_dir(&folder).unwrap().flatten().collect();
    assert_eq!(files.len(), 1);
}

#[test]
fn a_newer_or_damaged_vault_is_left_alone() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-newer");
    let repo = committed_repo(dir.path());
    let folder = repo.join(NOTES_PATH);
    fs::create_dir_all(&folder).unwrap();
    let (notes, _) = store(dir.path());
    fs::write(folder.join(VAULT_FILE), r#"{"format":2}"#).unwrap();
    assert_eq!(
        notes.status(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::NewerFormat
    );
    assert!(matches!(
        notes.create(&repo, "x"),
        Err(VaultError::NewerFormat)
    ));
    fs::write(folder.join(VAULT_FILE), "{").unwrap();
    assert_eq!(
        notes.status(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Locked {
            reason: LockReason::Damaged
        }
    );
    assert_eq!(fs::read(folder.join(VAULT_FILE)).unwrap(), b"{");
    // A folder without vault.json is off.
    fs::remove_file(folder.join(VAULT_FILE)).unwrap();
    assert_eq!(
        notes.status(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Off
    );
}

#[test]
fn a_linked_notes_folder_is_refused() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-link");
    let repo = committed_repo(dir.path());
    let elsewhere = dir.path().join("elsewhere");
    fs::create_dir_all(elsewhere.join("notes")).unwrap();
    if !crate::test_support::make_dir_link(&elsewhere, &repo.join(".hangar")) {
        return;
    }
    let (notes, _) = store(dir.path());
    assert!(matches!(
        notes.status(&repo, LABEL, UNTITLED),
        Err(VaultError::UnsafeFolder)
    ));
    assert!(matches!(
        notes.prepare(&repo),
        Err(VaultError::UnsafeFolder)
    ));
    assert!(fs::read_dir(elsewhere.join("notes"))
        .unwrap()
        .next()
        .is_none());
}

/// The AppImage scrub may set a variable it shortened (`GIT_EXEC_PATH` without the mount's
/// entries); git must still not inherit any `GIT_*` variable of the app's own environment.
#[test]
fn a_git_variable_the_scrub_sets_does_not_survive() {
    let mut command = Command::new("git");
    git::environment_for_git(
        &mut command,
        [
            std::ffi::OsString::from("GIT_EXEC_PATH"),
            std::ffi::OsString::from("PATH"),
        ],
        |command| {
            command.env("GIT_EXEC_PATH", "/usr/lib/git-core");
            command.env("PATH", "/usr/bin");
        },
    );
    let value = |name: &str| {
        command
            .get_envs()
            .find(|(key, _)| *key == std::ffi::OsStr::new(name))
            .map(|(_, value)| value.map(std::ffi::OsStr::to_owned))
    };
    // Removed, not set to the shortened value.
    assert_eq!(value("GIT_EXEC_PATH"), Some(None));
    // Other variables keep what the scrub made of them.
    assert_eq!(
        value("PATH"),
        Some(Some(std::ffi::OsString::from("/usr/bin")))
    );
}

#[test]
fn the_recovery_code_is_never_saved_inside_a_repository() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-code-file");
    let repo = committed_repo(dir.path());
    let (notes, _) = store(dir.path());
    notes.prepare(&repo).unwrap();
    let inside = repo.join(CODE_FILE_NAME);
    assert_eq!(
        notes
            .save_code_file(&repo, &inside, "Recovery code")
            .unwrap(),
        SaveCode::InsideRepository
    );
    assert!(!inside.exists());
    // A folder inside another Git work tree is refused as well. The test makes that work tree
    // itself: relying on the project's own checkout around the test data fails wherever the
    // sources lie outside a repository (a copy, a source archive).
    let other = dir.path().join("other");
    fs::create_dir_all(&other).unwrap();
    git_ok(&other, &["init", "--quiet", "--initial-branch=main"]);
    let outside = other.join(CODE_FILE_NAME);
    assert!(!code_path_allowed(&repo, &outside));
    assert!(!code_path_allowed(&repo, &repo.join(CODE_FILE_NAME)));
    assert!(matches!(
        notes.save_code_file(&repo, &outside, "a\nb"),
        Err(VaultError::InvalidLabel)
    ));
}

// ----- Conflicts with real Git ---------------------------------------------------------------

/// Commits everything below the notes folder.
pub(super) fn commit_notes(repo: &Path, message: &str) {
    git_ok(repo, &["add", "-A"]);
    git_ok(repo, &["commit", "-qm", message]);
}

fn delete(notes: &SharedNotes, repo: &Path, id: &str) {
    let version = notes.read(repo, id).unwrap().version;
    notes.delete(repo, id, &version).unwrap();
}

fn save_text(notes: &SharedNotes, repo: &Path, id: &str, text: &str) {
    let version = notes.read(repo, id).unwrap().version;
    assert!(matches!(
        notes.save(repo, id, text, &version, LABEL).unwrap(),
        Saved::Saved { .. }
    ));
}

#[test]
fn merge_conflicts_are_resolved_without_loss() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-merge");
    let (repo, notes, _, _) = enabled(dir.path());
    let id = notes.create(&repo, "Plan").unwrap().id;
    save_text(&notes, &repo, &id, "base");
    commit_notes(&repo, "notes");
    git_ok(&repo, &["checkout", "-qb", "other"]);
    save_text(&notes, &repo, &id, "theirs, older");
    git_ok(&repo, &["commit", "-qam", "theirs"]);
    git_ok(&repo, &["checkout", "-q", "main"]);
    std::thread::sleep(Duration::from_millis(5));
    save_text(&notes, &repo, &id, "ours, newer");
    git_ok(&repo, &["commit", "-qam", "ours"]);
    git_fails(&repo, &["merge", "other"]);
    assert_eq!(unmerged(&repo).len(), 1);

    let SharedStatus::Unlocked { resolved, .. } = notes.status(&repo, LABEL, UNTITLED).unwrap()
    else {
        panic!("unlocked");
    };
    assert_eq!(
        resolved,
        [ResolvedConflict {
            title: "Plan".to_owned(),
            copy: Some("Plan (other version)".to_owned()),
        }]
    );
    assert_eq!(notes.read(&repo, &id).unwrap().text, "ours, newer");
    let listed = notes.list(&repo).unwrap();
    assert_eq!(listed.len(), 2);
    let copy = listed.iter().find(|n| n.id != id).unwrap();
    assert_eq!(copy.title, "Plan (other version)");
    assert_eq!(notes.read(&repo, &copy.id).unwrap().text, "theirs, older");
    // Both files are staged, nothing is unmerged, nothing was committed.
    assert!(unmerged(&repo).is_empty());
    let status = git::parse_status(&git_out(
        &repo,
        &["status", "--porcelain=v1", "-z", "--", NOTES_PATH],
    ));
    assert!(
        status
            .iter()
            .any(|e| e.code == "A " && e.path.contains(&copy.id)),
        "{status:?}"
    );
    git_ok(&repo, &["commit", "-qm", "merged"]);
}

#[test]
fn a_rebase_keeps_the_newer_version_although_its_stages_are_swapped() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-rebase");
    let (repo, notes, _, _) = enabled(dir.path());
    let id = notes.create(&repo, "Plan").unwrap().id;
    save_text(&notes, &repo, &id, "base");
    commit_notes(&repo, "notes");
    save_text(&notes, &repo, &id, "main, older");
    git_ok(&repo, &["commit", "-qam", "main"]);
    git_ok(&repo, &["checkout", "-q", "-b", "task", "HEAD~1"]);
    std::thread::sleep(Duration::from_millis(5));
    save_text(&notes, &repo, &id, "task, newer");
    git_ok(&repo, &["commit", "-qam", "task"]);
    git_fails(&repo, &["rebase", "main"]);
    assert_eq!(unmerged(&repo).len(), 1);
    let SharedStatus::Unlocked { resolved, .. } = notes.status(&repo, LABEL, UNTITLED).unwrap()
    else {
        panic!("unlocked");
    };
    assert_eq!(resolved.len(), 1);
    assert_eq!(notes.read(&repo, &id).unwrap().text, "task, newer");
    let listed = notes.list(&repo).unwrap();
    let copy = listed.iter().find(|n| n.id != id).unwrap();
    assert_eq!(notes.read(&repo, &copy.id).unwrap().text, "main, older");
    assert!(unmerged(&repo).is_empty());
    git_ok(&repo, &["rebase", "--continue"]);
}

#[test]
fn a_note_deleted_on_one_side_comes_back_with_the_other_sides_text() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-modify-delete");
    let (repo, notes, _, _) = enabled(dir.path());
    let id = notes.create(&repo, "Plan").unwrap().id;
    save_text(&notes, &repo, &id, "base");
    commit_notes(&repo, "notes");
    git_ok(&repo, &["checkout", "-qb", "other"]);
    save_text(&notes, &repo, &id, "kept on other");
    git_ok(&repo, &["commit", "-qam", "edit"]);
    git_ok(&repo, &["checkout", "-q", "main"]);
    delete(&notes, &repo, &id);
    git_ok(&repo, &["commit", "-qam", "delete"]);
    git_fails(&repo, &["merge", "other"]);
    assert_eq!(
        unmerged(&repo)
            .iter()
            .map(|e| e.code.as_str())
            .collect::<Vec<_>>(),
        ["DU"]
    );
    let SharedStatus::Unlocked { resolved, .. } = notes.status(&repo, LABEL, UNTITLED).unwrap()
    else {
        panic!("unlocked");
    };
    assert_eq!(
        resolved,
        [ResolvedConflict {
            title: "Plan".to_owned(),
            copy: None
        }]
    );
    assert_eq!(notes.read(&repo, &id).unwrap().text, "kept on other");
    assert_eq!(notes.list(&repo).unwrap().len(), 1);
    assert!(unmerged(&repo).is_empty());
}

#[test]
fn a_note_both_sides_renamed_away_is_dropped_from_the_index() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-both-deleted");
    let (repo, notes, _, _) = enabled(dir.path());
    let id = notes.create(&repo, "Plan").unwrap().id;
    commit_notes(&repo, "notes");
    let from = format!("{NOTES_PATH}/{id}{NOTE_EXTENSION}");
    git_ok(&repo, &["checkout", "-qb", "other"]);
    git_ok(&repo, &["mv", &from, &format!("{NOTES_PATH}/theirs.bin")]);
    git_ok(&repo, &["commit", "-qm", "theirs"]);
    git_ok(&repo, &["checkout", "-q", "main"]);
    git_ok(&repo, &["mv", &from, &format!("{NOTES_PATH}/ours.bin")]);
    git_ok(&repo, &["commit", "-qm", "ours"]);
    git_fails(&repo, &["merge", "other"]);
    if !unmerged(&repo).iter().any(|e| e.code == "DD") {
        // Git versions differ in how they report a rename/rename conflict.
        return;
    }
    notes.status(&repo, LABEL, UNTITLED).unwrap();
    assert!(!unmerged(&repo).iter().any(|e| e.code == "DD"));
}

#[test]
fn two_branches_that_turned_notes_on_end_in_one_vault() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-two");
    let repo = committed_repo(dir.path());
    let (notes, _) = store(dir.path());
    git_ok(&repo, &["branch", "other"]);
    notes.prepare(&repo).unwrap();
    notes.enable(&repo, LABEL, UNTITLED).unwrap();
    let on_main = notes.create(&repo, "Main").unwrap().id;
    save_text(&notes, &repo, &on_main, "from main");
    commit_notes(&repo, "notes on main");
    git_ok(&repo, &["checkout", "-q", "other"]);
    notes.prepare(&repo).unwrap();
    notes.enable(&repo, LABEL, UNTITLED).unwrap();
    let on_other = notes.create(&repo, "Other").unwrap().id;
    save_text(&notes, &repo, &on_other, "from other");
    commit_notes(&repo, "notes on other");
    git_ok(&repo, &["checkout", "-q", "main"]);
    git_fails(&repo, &["merge", "other"]);
    assert!(unmerged(&repo).iter().any(|e| e.code == "AA"));

    let status = notes.status(&repo, LABEL, UNTITLED).unwrap();
    assert!(
        matches!(status, SharedStatus::Unlocked { unreadable: 0, .. }),
        "{status:?}"
    );
    assert!(unmerged(&repo).is_empty());
    assert_eq!(notes.read(&repo, &on_main).unwrap().text, "from main");
    assert_eq!(notes.read(&repo, &on_other).unwrap().text, "from other");
    // Another computer still needs the code of the vault that stayed.
    let (other, _) = store(&dir.path().join("second"));
    assert_eq!(
        other.status(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Locked {
            reason: LockReason::NeedsCode
        }
    );
}

#[test]
fn a_foreign_vault_never_wins_by_its_id() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-foreign");
    let (repo, notes, _, _) = enabled(dir.path());
    let ours = fs::read(repo.join(NOTES_PATH).join(VAULT_FILE)).unwrap();
    commit_notes(&repo, "notes");
    git_ok(&repo, &["checkout", "-qb", "other"]);
    // A vault this computer has no ring for, with the smallest id there is.
    let foreign = Vault {
        vault: VaultId::from_hex("00000000000000000000000000000000").unwrap(),
        mode: VaultMode::Solo {
            code_slot: "AQID".to_owned(),
        },
    };
    fs::write(repo.join(NOTES_PATH).join(VAULT_FILE), vault_json(&foreign)).unwrap();
    git_ok(&repo, &["commit", "-qam", "foreign"]);
    git_ok(&repo, &["checkout", "-q", "main"]);
    fs::write(repo.join("readme.txt"), "y\n").unwrap();
    // Touch vault.json on main too, so both sides changed it.
    let mut changed = vault_of(&repo);
    if let VaultMode::Solo { code_slot } = &mut changed.mode {
        code_slot.push('A');
    }
    fs::write(repo.join(NOTES_PATH).join(VAULT_FILE), vault_json(&changed)).unwrap();
    git_ok(&repo, &["commit", "-qam", "ours"]);
    git_fails(&repo, &["merge", "other"]);
    assert!(!unmerged(&repo).is_empty());
    notes.status(&repo, LABEL, UNTITLED).unwrap();
    // Left to the person: still unmerged, and the work tree keeps ours.
    assert!(!unmerged(&repo).is_empty());
    assert_ne!(
        fs::read(repo.join(NOTES_PATH).join(VAULT_FILE)).unwrap(),
        vault_json(&foreign).into_bytes()
    );
    let _ = ours;
}

#[test]
fn resolving_conflicts_runs_no_repository_hook() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-hooks");
    let (repo, notes, _, _) = enabled(dir.path());
    let id = notes.create(&repo, "Plan").unwrap().id;
    save_text(&notes, &repo, &id, "base");
    commit_notes(&repo, "notes");
    git_ok(&repo, &["checkout", "-qb", "other"]);
    save_text(&notes, &repo, &id, "theirs");
    git_ok(&repo, &["commit", "-qam", "theirs"]);
    git_ok(&repo, &["checkout", "-q", "main"]);
    save_text(&notes, &repo, &id, "ours");
    git_ok(&repo, &["commit", "-qam", "ours"]);
    git_fails(&repo, &["merge", "other"]);
    // A hook every `git add` runs, in the repository's own hooks folder and in its config.
    let hooks = repo.join(".git").join("hooks");
    fs::create_dir_all(&hooks).unwrap();
    let marker = dir.path().join("hook-ran");
    let script = format!(
        "#!/bin/sh\necho ran > '{}'\n",
        marker.display().to_string().replace('\\', "/")
    );
    fs::write(hooks.join("post-index-change"), &script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(
            hooks.join("post-index-change"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    // The hook does run for a plain git call that names the folder.
    fs::write(repo.join("probe.txt"), "p\n").unwrap();
    assert!(fixture(&repo, &["add", "probe.txt"], Some(&hooks)));
    let hook_works = marker.exists();
    let _ = fs::remove_file(&marker);
    git_ok(
        &repo,
        &["config", "core.hooksPath", hooks.to_str().unwrap()],
    );
    let SharedStatus::Unlocked { resolved, .. } = notes.status(&repo, LABEL, UNTITLED).unwrap()
    else {
        panic!("unlocked");
    };
    assert_eq!(resolved.len(), 1);
    // Looked at before any plain git call of the test itself, which runs the hook.
    if hook_works {
        assert!(!marker.exists(), "a repository hook ran");
    } else {
        eprintln!("the probe hook does not run on this system; checked nothing");
    }
    assert!(unmerged(&repo).is_empty());
}

// ----- Moving between private and shared -----------------------------------------------------

#[test]
fn notes_move_between_private_and_shared() {
    if system_git().is_none() {
        return;
    }
    use crate::categories::CategoryStore;
    use crate::meta::{MetaStore, MetaWrites};
    use crate::notes::{NoteFolder, NotesStore};
    use crate::service::NotesService;
    use std::sync::atomic::AtomicBool;

    let dir = TempDir::new("vault-move");
    let (repo, notes, _, _) = enabled(dir.path());
    let private_root = dir.path().join("private");
    let service = {
        let store = NotesStore::new(&private_root, Arc::new(AtomicBool::new(true)));
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        NotesService::new(
            store,
            MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed),
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed),
            marks,
            templates,
        )
    };
    let scope = NoteFolder::at(&repo);
    let private = service
        .create_with_text(
            &scope,
            "Idea",
            "marker-move-3a9",
            crate::meta::NoteColor::Mint,
        )
        .unwrap();
    // An attached file is not encrypted: a note naming one stays private.
    let with_file = service
        .create_with_text(
            &scope,
            "Attached",
            &format!("[a.txt](files/{}/a.txt)", "0".repeat(32)),
            crate::meta::NoteColor::Mint,
        )
        .unwrap();
    assert!(matches!(
        moves::move_to_shared(&service, &notes, &repo, &with_file),
        Err(moves::MoveError::HasFiles)
    ));
    assert!(notes.list(&repo).unwrap().is_empty());
    assert!(service.store().read_note(&scope, &with_file).is_ok());
    service.delete(&scope, &with_file).unwrap();

    // Nor is an image: it would stay unencrypted in the private folder, its link leading nowhere.
    let image = format!("assets/{}.png", "0".repeat(64));
    for text in [
        format!("![a]({image})"),
        format!("<img src=\"{image}\">"),
        format!("![a](assets&#47;{}.png)", "0".repeat(64)),
    ] {
        let with_image = service
            .create_with_text(&scope, "Picture", &text, crate::meta::NoteColor::Mint)
            .unwrap();
        assert!(matches!(
            moves::move_to_shared(&service, &notes, &repo, &with_image),
            Err(moves::MoveError::HasImages)
        ));
        assert!(notes.list(&repo).unwrap().is_empty());
        assert_eq!(
            service.store().read_note(&scope, &with_image).unwrap(),
            text
        );
        service.delete(&scope, &with_image).unwrap();
    }

    let moved = moves::move_to_shared(&service, &notes, &repo, &private).unwrap();
    assert!(!moved.source_kept);
    assert!(service.store().list_notes(&scope).unwrap().is_empty());
    let shared = notes.read(&repo, &moved.id).unwrap();
    assert_eq!(
        (shared.title.as_str(), shared.text.as_str()),
        ("Idea", "marker-move-3a9")
    );

    let out = moves::move_to_private(&service, &notes, &repo, &moved.id).unwrap();
    assert!(!out.source_kept);
    let back = out.id;
    assert!(notes.list(&repo).unwrap().is_empty());
    assert_eq!(notes.list_trash(&repo).unwrap().len(), 1);
    assert_eq!(
        service.store().read_note(&scope, &back).unwrap(),
        "marker-move-3a9"
    );
    assert_eq!(service.store().title(&scope, &back).unwrap(), "Idea");

    // A private note changed after it was read stays where it is.
    let (_, old_version) = service.store().read_note_versioned(&scope, &back).unwrap();
    service
        .store()
        .write_note(&scope, &back, "changed meanwhile")
        .unwrap();
    assert!(!service
        .delete_unchanged(&scope, &back, &old_version)
        .unwrap());
    assert_eq!(
        service.store().read_note(&scope, &back).unwrap(),
        "changed meanwhile"
    );
}

/// Contract "shared-vault 1" fails closed (Hangar's ADR 0036): when the lock cannot be taken
/// because the repository's git folder is incomplete, nothing is written.
#[test]
fn without_a_usable_git_common_dir_nothing_is_written() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-fail-closed");
    let (repo, notes, _, _) = enabled(dir.path());
    let created = notes.create(&repo, "Plan").unwrap();
    let path = note_path(&repo, &created.id);
    let before = fs::read(&path).unwrap();
    let head = repo.join(".git").join("HEAD");
    let aside = repo.join(".git").join("HEAD.aside");
    fs::rename(&head, &aside).unwrap();
    let saved = notes.save(&repo, &created.id, "never", &created.version, LABEL);
    assert!(
        matches!(saved, Err(VaultError::LockUnavailable)),
        "{saved:?}"
    );
    assert_eq!(saved.unwrap_err().code(), LOCK_UNAVAILABLE_CODE);
    assert!(matches!(
        notes.create(&repo, "Other"),
        Err(VaultError::LockUnavailable)
    ));
    assert!(matches!(
        notes.delete(&repo, &created.id, &created.version),
        Err(VaultError::LockUnavailable)
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(
        SharedNotes::note_files(&repo.join(NOTES_PATH))
            .unwrap()
            .len(),
        1
    );
    fs::rename(&aside, &head).unwrap();
    assert!(matches!(
        notes
            .save(&repo, &created.id, "now", &created.version, LABEL)
            .unwrap(),
        Saved::Saved { .. }
    ));
}

/// Deadlines for [`SharedNotes::locate_by`]: the first `generous` git calls get the whole timeout,
/// every later one a deadline that has already passed, so exactly that call times out.
fn expire_after(generous: usize) -> impl Fn() -> Instant {
    let calls = std::cell::Cell::new(0usize);
    move || {
        let call = calls.get();
        calls.set(call + 1);
        if call < generous {
            Instant::now() + git::TIMEOUT
        } else {
            Instant::now()
        }
    }
}

/// A git that does not answer in time is a passing failure ("Try again"), never "no repository":
/// before, `common_dir` turned the timeout into `None` and the "Shared" group vanished.
#[test]
fn a_slow_git_while_locating_is_an_error_not_a_missing_repository() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-slow-locate");
    let repo = committed_repo(dir.path());
    let git = system_git().unwrap();
    assert!(matches!(
        git::common_dir(&git, &repo, Instant::now()),
        Err(git::GitError::Timeout)
    ));
    let common = git::common_dir(&git, &repo, Instant::now() + git::TIMEOUT).unwrap();
    assert!(common.is_some_and(|common| common.ends_with(".git")));
    let (notes, _) = store(dir.path());
    // Calls: `--show-toplevel`, `worktree list`, then the common dir.
    for generous in [0, 2] {
        let located = notes.locate_by(&repo, &expire_after(generous));
        assert!(
            matches!(located, Err(VaultError::Git(git::GitError::Timeout))),
            "call {generous}: {located:?}"
        );
        assert_eq!(located.unwrap_err().code(), GIT_CODE);
    }
    // Nothing was remembered from the failed tries.
    assert!(notes.locate(&repo).unwrap().is_some());
}

/// The main worktree's common dir that times out must not make a task worktree its own project
/// (and be remembered as one): the notes of every worktree live in the main one.
#[test]
fn a_slow_git_for_the_main_worktree_is_an_error_not_a_fallback() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-slow-main");
    let repo = committed_repo(dir.path());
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
    let (notes, _) = store(dir.path());
    // Calls: `--show-toplevel`, `worktree list`, own common dir, the main worktree's common dir.
    let located = notes.locate_by(&task, &expire_after(3));
    assert!(
        matches!(located, Err(VaultError::Git(git::GitError::Timeout))),
        "{located:?}"
    );
    let project = notes.locate(&task).unwrap().unwrap();
    assert_eq!(
        fs::canonicalize(&project.root).unwrap(),
        fs::canonicalize(&repo).unwrap()
    );
}

/// The lock stays fail closed when git is slow, but says so as a git failure ("Try again"), not
/// as a repository whose git folder is broken.
#[test]
fn a_slow_git_for_the_lock_writes_nothing_and_says_git() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-slow-lock");
    let (repo, notes, _, _) = enabled(dir.path());
    let project = notes.project(&repo).unwrap();
    let slow = SharedNotes::lock_path_by(&project, Instant::now());
    assert!(
        matches!(slow, Err(VaultError::Git(git::GitError::Timeout))),
        "{slow:?}"
    );
    assert_eq!(slow.unwrap_err().code(), GIT_CODE);
    assert!(SharedNotes::lock_path(&project).is_ok());
}

/// Security review M1: a text saved into the working tree while the conflict waits is never
/// overwritten by the resolution; the path is left for later.
#[test]
fn a_text_saved_during_a_conflict_is_never_overwritten() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-m1");
    let (repo, notes, _, _) = enabled(dir.path());
    let id = notes.create(&repo, "Plan").unwrap().id;
    save_text(&notes, &repo, &id, "base");
    commit_notes(&repo, "notes");
    git_ok(&repo, &["checkout", "-qb", "other"]);
    std::thread::sleep(Duration::from_millis(5));
    save_text(&notes, &repo, &id, "theirs");
    git_ok(&repo, &["commit", "-qam", "theirs"]);
    git_ok(&repo, &["checkout", "-q", "main"]);
    save_text(&notes, &repo, &id, "ours");
    git_ok(&repo, &["commit", "-qam", "ours"]);
    git_fails(&repo, &["merge", "other"]);
    save_text(&notes, &repo, &id, "typed during the conflict");
    let SharedStatus::Unlocked { resolved, .. } = notes.status(&repo, LABEL, UNTITLED).unwrap()
    else {
        panic!("unlocked");
    };
    assert!(resolved.is_empty(), "{resolved:?}");
    assert_eq!(
        notes.read(&repo, &id).unwrap().text,
        "typed during the conflict"
    );
    assert_eq!(notes.list(&repo).unwrap().len(), 1);
    assert_eq!(unmerged(&repo).len(), 1);
}

/// Security review N1: a resolution cut short (the index is locked) and run again makes exactly
/// one copy, not one per attempt.
#[test]
fn a_resolution_run_twice_makes_one_copy() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-n1");
    let (repo, notes, _, _) = enabled(dir.path());
    let id = notes.create(&repo, "Plan").unwrap().id;
    save_text(&notes, &repo, &id, "base");
    commit_notes(&repo, "notes");
    save_text(&notes, &repo, &id, "ours, older");
    git_ok(&repo, &["commit", "-qam", "ours"]);
    git_ok(&repo, &["checkout", "-q", "-b", "other", "HEAD~1"]);
    std::thread::sleep(Duration::from_millis(5));
    save_text(&notes, &repo, &id, "theirs, newer");
    git_ok(&repo, &["commit", "-qam", "theirs"]);
    git_ok(&repo, &["checkout", "-q", "main"]);
    git_fails(&repo, &["merge", "other"]);
    let index_lock = repo.join(".git").join("index.lock");
    fs::write(&index_lock, "").unwrap();
    assert!(notes.status(&repo, LABEL, UNTITLED).is_err());
    fs::remove_file(&index_lock).unwrap();
    let SharedStatus::Unlocked { resolved, .. } = notes.status(&repo, LABEL, UNTITLED).unwrap()
    else {
        panic!("unlocked");
    };
    assert_eq!(resolved.len(), 1, "{resolved:?}");
    assert!(unmerged(&repo).is_empty());
    let listed = notes.list(&repo).unwrap();
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert_eq!(notes.read(&repo, &id).unwrap().text, "theirs, newer");
    let copy = listed.iter().find(|n| n.id != id).unwrap();
    assert_eq!(notes.read(&repo, &copy.id).unwrap().text, "ours, older");
    assert_eq!(
        SharedNotes::note_files(&repo.join(NOTES_PATH))
            .unwrap()
            .len(),
        2
    );
}

/// Security review F1: a file of another vault this computer happens to know, but which never
/// lost a `vault.json` conflict to this one, is left as it is: never sealed into this vault.
#[test]
fn a_note_of_a_foreign_vault_is_never_sealed_anew() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-f1");
    let (repo, notes, _, _) = enabled(dir.path());
    let other_repo = committed_repo(&dir.path().join("second"));
    notes.prepare(&other_repo).unwrap();
    notes.enable(&other_repo, LABEL, UNTITLED).unwrap();
    let foreign = notes.create(&other_repo, "From the other vault").unwrap();
    let planted = note_path(&repo, &foreign.id);
    fs::copy(note_path(&other_repo, &foreign.id), &planted).unwrap();
    let before = fs::read(&planted).unwrap();
    let SharedStatus::Unlocked { unreadable, .. } = notes.status(&repo, LABEL, UNTITLED).unwrap()
    else {
        panic!("unlocked");
    };
    assert_eq!(unreadable, 1);
    assert_eq!(fs::read(&planted).unwrap(), before);
}

/// Security review F1 and F3: notes of a vault that lost a `vault.json` conflict and arrive
/// later are sealed into the kept vault, also after a complete pass and by a fresh run (a
/// restart) that knows the loser only from the record in its data folder and the keychain; the
/// record stays for good.
#[test]
fn notes_of_an_absorbed_vault_are_sealed_anew_whenever_they_turn_up() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-f3");
    let repo = committed_repo(dir.path());
    let (notes, keys) = store(dir.path());
    git_ok(&repo, &["branch", "other"]);
    notes.prepare(&repo).unwrap();
    notes.enable(&repo, LABEL, UNTITLED).unwrap();
    let on_main = notes.create(&repo, "Main").unwrap().id;
    // On each branch a note that is not committed: the loser's one "arrives later".
    let late_main = notes.create(&repo, "Late").unwrap().id;
    let late_main_bytes = fs::read(note_path(&repo, &late_main)).unwrap();
    fs::remove_file(note_path(&repo, &late_main)).unwrap();
    commit_notes(&repo, "notes on main");
    let main_vault = vault_of(&repo).vault;
    git_ok(&repo, &["checkout", "-q", "other"]);
    notes.prepare(&repo).unwrap();
    notes.enable(&repo, LABEL, UNTITLED).unwrap();
    let other_vault = vault_of(&repo).vault;
    let committed = notes.create(&repo, "Other").unwrap().id;
    let late_other = notes.create(&repo, "Late").unwrap().id;
    let late_other_bytes = fs::read(note_path(&repo, &late_other)).unwrap();
    fs::remove_file(note_path(&repo, &late_other)).unwrap();
    commit_notes(&repo, "notes on other");
    git_ok(&repo, &["checkout", "-q", "main"]);
    git_fails(&repo, &["merge", "other"]);
    notes.status(&repo, LABEL, UNTITLED).unwrap();
    assert!(unmerged(&repo).is_empty());
    let (kept, lost) = if main_vault < other_vault {
        (main_vault, other_vault)
    } else {
        (other_vault, main_vault)
    };
    assert_eq!(vault_of(&repo).vault, kept);
    let record = dir
        .path()
        .join("app")
        .join("shared")
        .join(kept.to_hex())
        .join("absorbed.json");
    // The record stays for good, also once every note of the loser is sealed anew.
    assert!(fs::read_to_string(&record)
        .unwrap()
        .contains(&lost.to_hex()));
    assert_eq!(notes.read(&repo, &on_main).unwrap().title, "Main");
    assert_eq!(notes.read(&repo, &committed).unwrap().title, "Other");
    // After a complete pass a note of the loser turns up (from another branch): a fresh run on
    // the same data folder and keychain seals it into the kept vault.
    let (late, late_bytes) = if lost == other_vault {
        (late_other, late_other_bytes)
    } else {
        (late_main, late_main_bytes)
    };
    {
        fs::write(note_path(&repo, &late), &late_bytes).unwrap();
        let fresh = SharedNotes::new(&dir.path().join("app"), keys);
        let SharedStatus::Unlocked { unreadable, .. } =
            fresh.status(&repo, LABEL, UNTITLED).unwrap()
        else {
            panic!("unlocked");
        };
        assert_eq!(unreadable, 0);
        assert_eq!(fresh.read(&repo, &late).unwrap().title, "Late");
        // The record is never dropped by itself.
        fresh.status(&repo, LABEL, UNTITLED).unwrap();
        assert!(fs::read_to_string(&record)
            .unwrap()
            .contains(&lost.to_hex()));
    }
}

/// Security review N6: a debug build touches the real keychain only with the opt-in `1`.
#[test]
fn a_debug_build_uses_the_real_keychain_only_when_asked() {
    use std::ffi::OsStr;
    assert!(keychain::use_os_keychain(false, None));
    assert!(keychain::use_os_keychain(false, Some(OsStr::new("0"))));
    assert!(!keychain::use_os_keychain(true, None));
    assert!(!keychain::use_os_keychain(true, Some(OsStr::new("0"))));
    assert!(!keychain::use_os_keychain(true, Some(OsStr::new("yes"))));
    assert!(keychain::use_os_keychain(true, Some(OsStr::new("1"))));
}

/// The event `shared-changed`: a change another program makes below `.hangar/notes` of a shown
/// project is reported once, debounced; this app's own writes and projects without a vault are
/// not.
#[test]
fn outside_changes_of_a_shown_vault_are_reported_once() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-watch");
    let (repo, notes, keys, _) = enabled(dir.path());
    let key = crate::notes::folder_key(&crate::notes::NoteFolder::at(&repo)).unwrap();
    notes.status(&repo, LABEL, UNTITLED).unwrap();
    assert!(notes.poll_changes().is_empty());
    // Own writes are no news.
    let created = notes.create(&repo, "Plan").unwrap();
    let saved = notes
        .save(&repo, &created.id, "own text", &created.version, LABEL)
        .unwrap();
    let Saved::Saved { version } = saved else {
        panic!("saved");
    };
    assert!(notes.poll_changes().is_empty());
    assert!(notes.poll_changes().is_empty());
    // "Hangar" (another store) saves: reported after one quiet poll, then not again.
    let hangar = SharedNotes::new(&dir.path().join("hangar"), keys);
    std::thread::sleep(Duration::from_millis(20));
    hangar
        .save(&repo, &created.id, "from hangar", &version, LABEL)
        .unwrap();
    assert!(notes.poll_changes().is_empty());
    assert_eq!(notes.poll_changes(), std::slice::from_ref(&key));
    assert!(notes.poll_changes().is_empty());
    // A file removed from outside (a checkout) is news as well.
    fs::remove_file(note_path(&repo, &created.id)).unwrap();
    notes.poll_changes();
    assert_eq!(notes.poll_changes(), [key]);
    // A repository without a vault is never watched.
    let plain = committed_repo(&dir.path().join("plain"));
    assert_eq!(
        notes.status(&plain, LABEL, UNTITLED).unwrap(),
        SharedStatus::Off
    );
    fs::create_dir_all(plain.join(NOTES_PATH)).unwrap();
    fs::write(plain.join(NOTES_PATH).join(VAULT_FILE), "{").unwrap();
    notes.poll_changes();
    assert!(notes.poll_changes().is_empty());
}

// ----- Back to solo -----------------------------------------------------------------------------

/// The record that this computer knew `vault` as a team's, in Hangar's format, below a data
/// folder's `shared/`.
fn write_team_record(shared: &Path, vault: &VaultId) {
    let dir = shared.join(vault.to_hex());
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("team"), "hangar-team-vault 1\n").unwrap();
}

#[test]
fn a_vault_hangar_knew_as_a_teams_is_not_opened_as_solo() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-hangar-team-record");
    let (repo, _, keys, code) = enabled(dir.path());
    let vault = vault_of(&repo).vault;
    // Hangar's record lies in its own data folder, which Hangar Note only reads.
    let hangar = dir.path().join("hangar");
    write_team_record(&hangar.join("notes").join("shared"), &vault);
    let notes = SharedNotes::new(&dir.path().join("app"), keys).with_hangar_dir(Some(hangar));
    let locked = SharedStatus::Locked {
        reason: LockReason::Downgraded,
    };
    assert_eq!(notes.status(&repo, LABEL, UNTITLED).unwrap(), locked);
    assert!(matches!(notes.list(&repo), Err(VaultError::Downgraded)));
    assert!(matches!(
        notes.unlock(&repo, &code, LABEL, UNTITLED),
        Err(VaultError::Downgraded)
    ));
    // Hangar's record is not copied into this app's data folder.
    assert!(!dir
        .path()
        .join("app")
        .join(store::SHARED_DIR)
        .join(vault.to_hex())
        .join("team")
        .exists());
}

#[test]
fn a_vault_json_conflict_of_a_vault_known_as_a_teams_is_left_to_the_person() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-downgraded-conflict");
    let (repo, notes, _, _) = enabled(dir.path());
    let vault = vault_of(&repo);
    commit_notes(&repo, "notes");
    git_ok(&repo, &["checkout", "-qb", "other"]);
    let mut theirs = vault.clone();
    if let VaultMode::Solo { code_slot } = &mut theirs.mode {
        code_slot.push('B');
    }
    fs::write(repo.join(NOTES_PATH).join(VAULT_FILE), vault_json(&theirs)).unwrap();
    git_ok(&repo, &["commit", "-qam", "theirs"]);
    git_ok(&repo, &["checkout", "-q", "main"]);
    let mut ours = vault.clone();
    if let VaultMode::Solo { code_slot } = &mut ours.mode {
        code_slot.push('A');
    }
    fs::write(repo.join(NOTES_PATH).join(VAULT_FILE), vault_json(&ours)).unwrap();
    git_ok(&repo, &["commit", "-qam", "ours"]);
    git_fails(&repo, &["merge", "other"]);
    assert!(!unmerged(&repo).is_empty());
    let before = fs::read(repo.join(NOTES_PATH).join(VAULT_FILE)).unwrap();

    write_team_record(
        &dir.path().join("app").join(store::SHARED_DIR),
        &vault.vault,
    );
    assert_eq!(
        notes.status(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Locked {
            reason: LockReason::Downgraded
        }
    );
    assert!(!unmerged(&repo).is_empty());
    assert_eq!(
        fs::read(repo.join(NOTES_PATH).join(VAULT_FILE)).unwrap(),
        before
    );
}

#[test]
fn a_folder_in_place_of_a_team_record_counts_as_one() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-team-record-folder");
    let (repo, notes, _, _) = enabled(dir.path());
    let vault = vault_of(&repo).vault;
    let record = dir
        .path()
        .join("app")
        .join(store::SHARED_DIR)
        .join(vault.to_hex())
        .join("team");
    fs::create_dir_all(&record).unwrap();
    assert_eq!(
        notes.status(&repo, LABEL, UNTITLED).unwrap(),
        SharedStatus::Locked {
            reason: LockReason::Downgraded
        }
    );
    assert!(matches!(notes.list(&repo), Err(VaultError::Downgraded)));
}

#[test]
fn an_absorbed_vault_known_as_a_teams_lends_no_key() {
    if system_git().is_none() {
        return;
    }
    let dir = TempDir::new("vault-absorbed-team");
    let (repo, notes, _, _) = enabled(dir.path());
    let own = vault_of(&repo).vault;
    // A vault absorbed in an earlier run, whose solo ring is still in the keychain.
    let other = VaultId::generate(&mut hangar_team_crypto::OsEntropy).unwrap();
    let ring = KeyRing::generate(&mut hangar_team_crypto::OsEntropy).unwrap();
    notes.remember(&other, &ring).unwrap();
    notes.change_absorbed(&own, |ids| ids.push(other)).unwrap();
    let id = "11112222-3333-4444-8555-666677778888";
    let sealed = crypto::seal_note(
        &ring,
        &other,
        id,
        &encode_plain(&plain("Planted", 2, "", "text")).unwrap(),
        &mut hangar_team_crypto::OsEntropy,
    )
    .unwrap();
    fs::write(note_path(&repo, id), &sealed).unwrap();

    // Known here as a team's since: its key never moves a note into this vault.
    write_team_record(&dir.path().join("app").join(store::SHARED_DIR), &other);
    notes.status(&repo, LABEL, UNTITLED).unwrap();
    assert_eq!(fs::read(note_path(&repo, id)).unwrap(), sealed.as_bytes());

    // Without the record the same note is sealed anew into this vault.
    fs::remove_file(
        dir.path()
            .join("app")
            .join(store::SHARED_DIR)
            .join(other.to_hex())
            .join("team"),
    )
    .unwrap();
    notes.status(&repo, LABEL, UNTITLED).unwrap();
    assert_ne!(fs::read(note_path(&repo, id)).unwrap(), sealed.as_bytes());
}

/// Security check of 2026-12, N2: whether a folder leads to a share is found out without looking
/// at anything behind the link, since that would already offer the host the person's credentials.
#[cfg(windows)]
#[test]
fn a_link_to_a_share_is_found_without_following_it() {
    use std::cell::RefCell;
    let links = [
        (r"C:\work\share", r"\\server\share\project"),
        (r"C:\work\device", r"\\?\GLOBALROOT\Device\Mup\server\share"),
        (r"C:\work\mapped", r"Z:\project"),
        (r"C:\work\twice", r"C:\work\share"),
        (r"C:\work\relative", r"..\work\share"),
        (r"C:\work\round", r"C:\work\round"),
        (r"C:\work\local", r"D:\project"),
        (r"C:\work\volume", r"\\?\Volume{0011}\"),
    ];
    let looked = RefCell::new(Vec::new());
    let leads = |path: &str| {
        looked.borrow_mut().clear();
        git::leads_away(Path::new(path), &|path| path.starts_with(r"Z:\"), &|path| {
            looked.borrow_mut().push(path.to_path_buf());
            links
                .iter()
                .find(|(from, _)| path == Path::new(from))
                .map(|(_, to)| PathBuf::from(to))
        })
    };
    for far in [
        r"C:\work\share\repo",
        r"C:\work\device\repo",
        r"C:\work\mapped\repo",
        r"C:\work\twice\repo",
        r"C:\work\relative\repo",
        r"C:\work\round\repo",
    ] {
        assert!(leads(far), "{far}");
        // Nothing behind the link was looked at.
        assert!(
            !looked.borrow().iter().any(|path| path.ends_with("repo")
                || git::is_remote(path)
                || path.starts_with(r"Z:\")),
            "{far}: {looked:?}"
        );
    }
    assert!(leads(r"Z:\repo"));
    assert!(looked.borrow().is_empty());
    for near in [
        r"C:\work\repo",
        r"C:\work\local\repo",
        r"C:\work\volume\repo",
    ] {
        assert!(!leads(near), "{near}");
        assert!(looked.borrow().iter().any(|path| path.ends_with("repo")));
    }
}

/// A real junction to a folder on this computer stays usable.
#[test]
fn a_junction_to_a_local_folder_is_still_a_local_folder() {
    let dir = TempDir::new("vault-local-junction");
    let target = dir.path().join("target");
    fs::create_dir_all(target.join("inner")).unwrap();
    let link = dir.path().join("link");
    if !crate::test_support::make_dir_link(&target, &link) {
        return;
    }
    assert!(!git::leads_to_remote(&link.join("inner")));
    assert!(git::check_folder(&link.join("inner")).is_ok());
    let _ = fs::remove_dir(&link);
}
