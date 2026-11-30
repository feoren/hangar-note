//! The team client against a fake Hangar in this test (`team_fake.rs`) over real loopback
//! sockets: the proven exchange with `teamToken`, the proof keyed from `token`, every refusal and
//! its meaning, the local wait after `retryMs`, a new run of Hangar, and no Hangar at all. Test
//! folders lie under `tests/.tmp/`; no real Hangar and no real `endpoint.json` are touched.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use hangar_team_crypto::notes::VaultId;
use hangar_team_crypto::OsEntropy;

use super::team::{
    LockedReason, Opened, Refusal, SaveRule, Seal, TeamClient, TeamCode, TeamError, TeamState,
    OPEN_PATH, SEAL_PATH, STATUS_PATH,
};
use super::team_fake::{FakeTeam, Proving, Side};
use crate::test_support::TempDir;

const NOTE: &str = "0f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b";
const OTHER: &str = "1f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b";
const PLAIN: &[u8] =
    b"{\"v\":1,\"title\":\"Plan\",\"created\":1,\"updated\":2,\"by\":\"\"}\nmarker-team-text-71c";

struct Setup {
    hangar: TempDir,
    work: TempDir,
    vault: VaultId,
}

impl Setup {
    fn new(name: &str) -> Self {
        Self {
            hangar: TempDir::new(&format!("{name}-hangar")),
            work: TempDir::new(&format!("{name}-work")),
            vault: VaultId::generate(&mut OsEntropy).unwrap(),
        }
    }

    fn folder(&self) -> PathBuf {
        self.work.path().to_path_buf()
    }

    fn side(&self) -> Side {
        Side::new(self.vault, vec![self.folder()])
    }

    fn start(&self, proving: Proving) -> FakeTeam {
        FakeTeam::start(self.hangar.path(), proving, self.side())
    }

    fn client(&self) -> TeamClient {
        TeamClient::new(Some(self.hangar.path().to_path_buf()))
    }
}

#[test]
fn every_call_is_one_proven_exchange_with_the_team_token() {
    let setup = Setup::new("team-proven");
    let fake = setup.start(Proving::Honest);
    let client = setup.client();
    let status = client.status(&setup.folder()).unwrap();
    assert_eq!(
        status.state,
        TeamState::Unlocked {
            vault: setup.vault,
            save: SaveRule::Ok,
            verified: true
        }
    );
    let sealed = client
        .seal(
            &setup.folder(),
            &setup.vault,
            Seal::Write {
                note: NOTE,
                plain: PLAIN,
            },
        )
        .unwrap();
    assert_eq!(sealed.note, NOTE);
    assert_eq!(sealed.by, "Ada");
    assert_eq!(client.person().as_deref(), Some("Ada"));
    let (meta, body, old) = fake.plain_of(NOTE, &sealed.file).unwrap();
    assert_eq!(meta["by"], "Ada");
    assert_eq!(body, "marker-team-text-71c");
    assert!(!old);
    assert!(fake.knows(&sealed.file));

    let opened = client
        .open(&setup.folder(), &setup.vault, &[(NOTE, &sealed.file)])
        .unwrap();
    match &opened[0] {
        Opened::Plain {
            plain,
            old_key,
            seen,
        } => {
            assert!(plain.ends_with(b"marker-team-text-71c"));
            assert!(!old_key && *seen);
        }
        other => panic!("{other:?}"),
    }
    // Each call: one hello without a token or body, then the request with the team token only.
    assert_eq!(fake.hellos(), 3);
    assert!(!fake.leaked());
    let seen = fake.seen();
    assert_eq!(
        seen.iter().map(|s| s.path.as_str()).collect::<Vec<_>>(),
        [STATUS_PATH, SEAL_PATH, OPEN_PATH]
    );
    assert!(seen.iter().all(|s| s.team_token && !s.notes_token));
    // The plaintext travels only as base64url, never as text.
    assert!(!seen[1].body.contains("marker-team-text-71c"));
}

#[test]
fn an_answer_without_hangars_proof_never_counts() {
    for (proving, expected) in [
        (Proving::Squatter, "not-proven"),
        (Proving::TeamTokenKey, "not-proven"),
        (Proving::UnprovenAnswer, "not-delivered"),
    ] {
        let setup = Setup::new("team-unproven");
        let fake = setup.start(proving);
        let error = setup.client().status(&setup.folder()).unwrap_err();
        let got = match error {
            TeamError::NotProven => "not-proven",
            TeamError::NotDelivered => "not-delivered",
            other => panic!("{other:?}"),
        };
        assert_eq!(got, expected, "{proving:?}");
        if expected == "not-proven" {
            // Only the nonce went out: no token, no folder.
            assert!(fake.seen().is_empty());
        }
    }
}

#[test]
fn without_hangar_nothing_is_sent() {
    let setup = Setup::new("team-missing");
    assert!(matches!(
        setup.client().status(&setup.folder()),
        Err(TeamError::NotRunning)
    ));
    assert!(matches!(
        TeamClient::new(None).status(&setup.folder()),
        Err(TeamError::NotRunning)
    ));
    // An endpoint.json left by a crash: nobody listens on its port.
    let fake = setup.start(Proving::Honest);
    let mut endpoint = fake.endpoint();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    endpoint.port = listener.local_addr().unwrap().port();
    drop(listener);
    crate::channel::write_endpoint(setup.hangar.path(), &endpoint).unwrap();
    assert!(matches!(
        setup.client().status(&setup.folder()),
        Err(TeamError::NotRunning)
    ));
}

#[test]
fn a_new_run_of_hangar_is_reached_with_its_new_tokens() {
    let setup = Setup::new("team-restart");
    let first = setup.start(Proving::Honest);
    let client = setup.client();
    client.status(&setup.folder()).unwrap();
    // Hangar starts again: new port, new tokens, the same team.
    let second = setup.start(Proving::Honest);
    client.status(&setup.folder()).unwrap();
    assert_eq!(first.count(STATUS_PATH), 1);
    assert_eq!(second.count(STATUS_PATH), 1);
}

#[test]
fn refusals_keep_their_meaning() {
    let setup = Setup::new("team-refusals");
    let fake = setup.start(Proving::Honest);
    let client = setup.client();
    let folder = setup.folder();
    let write = |client: &TeamClient| {
        client.seal(
            &folder,
            &setup.vault,
            Seal::Write {
                note: NOTE,
                plain: PLAIN,
            },
        )
    };

    fake.side().save = SaveRule::Renewing;
    assert!(write(&client).unwrap_err().refused(TeamCode::Renewing));
    assert!(
        client.wanted(false, false),
        "a refused save keeps the poll running"
    );
    fake.side().save = SaveRule::Stale;
    assert!(write(&client).unwrap_err().refused(TeamCode::Stale));
    fake.side().save = SaveRule::Ok;
    write(&client).unwrap();
    assert!(!client.wanted(false, false));

    for (reason, code) in [
        (LockedReason::Team, TeamCode::NotMember),
        (LockedReason::Link, TeamCode::NotLinked),
        (LockedReason::Waiting, TeamCode::Waiting),
        (LockedReason::OldServer, TeamCode::OldServer),
    ] {
        fake.side().locked = Some(reason);
        assert!(write(&client).unwrap_err().refused(code), "{code:?}");
        assert!(matches!(
            client.status(&folder).unwrap().state,
            TeamState::Locked { reason: got, .. } if got == reason
        ));
    }
    fake.side().locked = None;

    let elsewhere = TempDir::new("team-refusals-elsewhere");
    assert!(client
        .status(elsewhere.path())
        .unwrap_err()
        .refused(TeamCode::UnknownFolder));
    let wrong = VaultId::generate(&mut OsEntropy).unwrap();
    assert!(client
        .open(&folder, &wrong, &[(NOTE, b"x")])
        .unwrap_err()
        .refused(TeamCode::VaultChanged));

    // `from` that does not open, and the ledger rules of each kind, name the file.
    let foreign = Side::new(setup.vault, Vec::new()).seal_file(NOTE, PLAIN);
    let error = client
        .seal(
            &folder,
            &setup.vault,
            Seal::Restore {
                note: OTHER,
                from: (NOTE, &foreign),
            },
        )
        .unwrap_err();
    let TeamError::Refused(Refusal { code, from, .. }) = error else {
        panic!("{error:?}");
    };
    assert_eq!((code, from), (TeamCode::UnknownKey, true));
    let current = write(&client).unwrap().file;
    let error = client
        .seal(
            &folder,
            &setup.vault,
            Seal::Reseal {
                from: (NOTE, &current),
            },
        )
        .unwrap_err();
    assert!(error.refused(TeamCode::NotOld));
    fake.rotate();
    let error = client
        .seal(
            &folder,
            &setup.vault,
            Seal::Copy {
                note: OTHER,
                from: (NOTE, &current),
                title: "Plan (other version)",
            },
        )
        .unwrap_err();
    assert!(error.refused(TeamCode::OldKey));
    let resealed = client
        .seal(
            &folder,
            &setup.vault,
            Seal::Reseal {
                from: (NOTE, &current),
            },
        )
        .unwrap();
    // The plaintext unchanged, `by` included; the file now under the newest key.
    assert!(!fake.plain_of(NOTE, &resealed.file).unwrap().2);
    assert_eq!(resealed.by, "Ada");

    fake.side().outdated = true;
    assert!(client
        .status(&folder)
        .unwrap_err()
        .refused(TeamCode::UnknownRoute));
}

#[test]
fn a_rate_busy_holds_the_route_back_locally() {
    let setup = Setup::new("team-rate");
    let fake = setup.start(Proving::Honest);
    fake.side().limits = [1, 120, 120];
    let client = setup.client();
    client.status(&setup.folder()).unwrap();
    let error = client.status(&setup.folder()).unwrap_err();
    let TeamError::Busy { retry: Some(retry) } = error else {
        panic!("{error:?}");
    };
    assert!(retry > Duration::from_secs(50) && retry <= Duration::from_secs(60));
    let asked = fake.count(STATUS_PATH);
    // Within the wait nothing goes out; another route is not held back.
    assert!(matches!(
        client.status(&setup.folder()),
        Err(TeamError::Busy { retry: Some(_) })
    ));
    assert_eq!(fake.count(STATUS_PATH), asked);
    client
        .seal(
            &setup.folder(),
            &setup.vault,
            Seal::Write {
                note: NOTE,
                plain: PLAIN,
            },
        )
        .unwrap();
    // `team-changed` or a new run ends the wait.
    client.changed();
    assert!(client.status(&setup.folder()).is_err());
    assert_eq!(fake.count(STATUS_PATH), asked + 1);
}

#[test]
fn one_open_and_one_seal_at_a_time() {
    let setup = Setup::new("team-one-at-a-time");
    let fake = setup.start(Proving::Honest);
    fake.side().delay = Duration::from_millis(60);
    let client = Arc::new(setup.client());
    let folder = setup.folder();
    let vault = setup.vault;
    let file = fake.side().seal_file(NOTE, PLAIN);
    let threads: Vec<_> = (0..4)
        .map(|n| {
            let client = client.clone();
            let folder = folder.clone();
            let file = file.clone();
            std::thread::spawn(move || {
                if n % 2 == 0 {
                    client.open(&folder, &vault, &[(NOTE, &file)]).map(drop)
                } else {
                    client
                        .seal(
                            &folder,
                            &vault,
                            Seal::Write {
                                note: NOTE,
                                plain: PLAIN,
                            },
                        )
                        .map(drop)
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap().unwrap();
    }
    assert_eq!(fake.most_at_once(), (1, 1));
}

#[test]
fn requests_beyond_the_limits_are_never_sent() {
    let setup = Setup::new("team-limits");
    let fake = setup.start(Proving::Honest);
    let client = setup.client();
    let ids: Vec<String> = (0..65)
        .map(|n| format!("0f8e2c1a-5b6d-4e7f-8a9b-{n:012x}"))
        .collect();
    let many: Vec<(&str, &[u8])> = ids.iter().map(|id| (id.as_str(), &b"x"[..])).collect();
    assert!(matches!(
        client.open(&setup.folder(), &setup.vault, &many),
        Err(TeamError::TooLarge)
    ));
    let huge = vec![b'a'; 2 * 1024 * 1024 + 1];
    assert!(matches!(
        client.open(&setup.folder(), &setup.vault, &[(NOTE, &huge)]),
        Err(TeamError::TooLarge)
    ));
    assert!(matches!(
        client.open(&setup.folder(), &setup.vault, &[(NOTE, b"x"), (NOTE, b"y")]),
        Err(TeamError::Io(_))
    ));
    assert!(fake.seen().is_empty());
}
