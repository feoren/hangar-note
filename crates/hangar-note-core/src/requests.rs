//! What the command line and the local channel ask of the notes area, held until it has loaded
//! and taken them (`take_hub_requests`), plus the folder "This project" stands for. In phase 1
//! that folder comes from `--folder` (ADR 0002); later Hangar's running sessions name it.
//!
//! Pure: [`plan`] turns a command into requests, so the start logic is testable without windows.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::cli::CliCommand;
use crate::fsio::lock;

/// Requests waiting beyond this are dropped from the front: nobody reads a hundred of them. Only
/// requests without content go (`open`, `quick`, `openNote`, all of whose notes are on disk); a
/// capture's text is never dropped (security review B1).
const MAX_PENDING: usize = 32;
/// The most the notes area may leave in [`Requests::remember`]: its level, project, filters and
/// open note fit in far less; anything longer is a mistake and is not kept.
pub const MAX_MEMORY_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum HubRequest {
    /// Show the notes of "This project" (or General without a folder).
    ShowProject,
    /// Open one note; `folder` `None` is General.
    OpenNote { folder: Option<PathBuf>, id: String },
    /// Start a quick note in "This project".
    Quick,
    /// Open the note of today (ADR 0015), or start it.
    Today,
    /// Show the open tasks: a reminder for several of them was clicked (ADR 0046).
    Tasks,
    /// A link followed in a sticky note (ADR 0016): the notes area resolves `title` from the
    /// sticky note's scope (`folder`, `None` is General) and opens the note it names, or offers to
    /// create it. The title is checked like a note's before it is held here.
    Link {
        folder: Option<PathBuf>,
        title: String,
    },
    /// "Earlier versions" chosen in a sticky note (ADR 0019): the notes area shows the earlier
    /// versions of that note. The note comes from the sticky window's label, never from its word.
    Versions { folder: Option<PathBuf>, id: String },
    /// "Print" chosen in a sticky note (ADR 0037): the notes area prints that note, as its window
    /// has the room the print dialog needs. The note comes from the sticky window's label, never
    /// from its word.
    Print { folder: Option<PathBuf>, id: String },
    /// A captured text that could not become a note in the backend (a capture that started the
    /// app while the notes stayed read only): the notes area holds it in a draft to copy. A
    /// capture over the local channel is on disk first and arrives as [`HubRequest::OpenNote`].
    /// `folder` `None` is General; `source` names the text's origin in the heading.
    Capture {
        folder: Option<PathBuf>,
        source: Option<String>,
        text: String,
    },
    /// `shared` on the local channel's `/open`, which still answers "unavailable" there (contract
    /// 1); only the command line opens a shared note ([`HubRequest::OpenShared`]).
    SharedUnavailable,
    /// `open --shared` (ADR 0021): the shared note `id` of "This project", named by its scope key
    /// only, never by a path. The notes area shows the project and opens the note once its shared
    /// notes are open; locked, off or a team's, the project shows with its line.
    OpenShared {
        #[serde(rename = "folderKey")]
        folder_key: String,
        id: String,
    },
}

impl std::fmt::Display for HubRequest {
    // Logs name the kind only, never a captured text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self {
            Self::ShowProject => "show project",
            Self::OpenNote { .. } => "open note",
            Self::Quick => "quick note",
            Self::Today => "note of today",
            Self::Tasks => "open tasks",
            Self::Link { .. } => "link",
            Self::Versions { .. } => "earlier versions",
            Self::Print { .. } => "print",
            Self::Capture { .. } => "capture",
            Self::SharedUnavailable => "shared unavailable",
            Self::OpenShared { .. } => "open shared note",
        };
        f.write_str(kind)
    }
}

/// Whether the notes area opens when the app starts with `command`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubAtStart {
    /// The command asks something of the notes area.
    Always,
    /// A plain start: the notes area opens only when no sticky note came back.
    WithoutStickies,
    /// `new` without a folder (ADR 0012): only the new sticky note shows, beside the ones that
    /// came back.
    Never,
}

pub fn hub_at_start(command: &CliCommand) -> HubAtStart {
    match command {
        CliCommand::Start => HubAtStart::WithoutStickies,
        CliCommand::New { folder: None } => HubAtStart::Never,
        CliCommand::New { folder: Some(_) }
        | CliCommand::Open { .. }
        | CliCommand::OpenShared { .. }
        | CliCommand::Quick { .. }
        | CliCommand::Capture { .. }
        | CliCommand::Today => HubAtStart::Always,
    }
}

/// What a command does: the new "This project" folder (if it names one) and the requests.
/// `new` without a folder asks nothing of the notes area: the app makes its sticky note itself
/// (`lib.rs`). `new --folder` is the quick note of that project: the same empty draft in "This
/// project" with the cursor in it, made a note once something is typed.
pub fn plan(command: CliCommand, text: Option<String>) -> (Option<PathBuf>, Vec<HubRequest>) {
    match command {
        CliCommand::Start | CliCommand::New { folder: None } => (None, Vec::new()),
        CliCommand::New {
            folder: Some(folder),
        } => (Some(folder), vec![HubRequest::Quick]),
        CliCommand::Open { folder, note } => {
            let request = match note {
                Some(id) => HubRequest::OpenNote {
                    folder: folder.clone(),
                    id,
                },
                None => HubRequest::ShowProject,
            };
            (folder, vec![request])
        }
        CliCommand::OpenShared { folder, note } => {
            // The parser let only an absolute folder through, which always has a key.
            let request = match crate::notes::folder_key(&crate::notes::NoteFolder::at(&folder)) {
                Ok(folder_key) => HubRequest::OpenShared {
                    folder_key,
                    id: note,
                },
                Err(_) => HubRequest::ShowProject,
            };
            (Some(folder), vec![request])
        }
        CliCommand::Quick { folder } => (folder, vec![HubRequest::Quick]),
        CliCommand::Today => (None, vec![HubRequest::Today]),
        CliCommand::Capture { folder, source } => {
            let requests = match text {
                Some(text) => vec![HubRequest::Capture {
                    folder: folder.clone(),
                    source,
                    text,
                }],
                // A capture forwarded as arguments only (its text went over the channel or is
                // lost): show the folder's notes, or General without one.
                None => vec![HubRequest::ShowProject],
            };
            (folder, requests)
        }
    }
}

/// The local channel's `/open` (contract 1): `shared` there still answers `"shared":
/// "unavailable"`, so it keeps doing what that answer says, the private notes with a notice. A
/// shared note opens by the command line only ([`CliCommand::OpenShared`]).
pub fn plan_channel_open(
    folder: Option<PathBuf>,
    shared: bool,
    note: Option<String>,
) -> (Option<PathBuf>, Vec<HubRequest>) {
    let (project, mut requests) = plan(CliCommand::Open { folder, note }, None);
    if shared {
        requests.insert(0, HubRequest::SharedUnavailable);
    }
    (project, requests)
}

/// The shortest pause between two links a window may follow (ADR 0016, security review N1).
pub const LINK_PAUSE: Duration = Duration::from_millis(250);

/// When each window last followed a link: a sticky note that calls `follow_link` in a loop opens
/// the notes area at most every [`LINK_PAUSE`]. Entries older than the pause go on every call, so
/// the map holds only windows that followed a link a moment ago.
#[derive(Debug, Default)]
pub struct LinkGate {
    last: Mutex<HashMap<String, Instant>>,
}

impl LinkGate {
    /// Whether the window `label` may follow a link at `now`; a yes counts as its last one.
    pub fn admit(&self, label: &str, now: Instant) -> bool {
        let mut last = lock(&self.last);
        last.retain(|_, at| now.saturating_duration_since(*at) < LINK_PAUSE);
        if last.contains_key(label) {
            return false;
        }
        last.insert(label.to_owned(), now);
        true
    }
}

#[derive(Debug, Default)]
pub struct Requests {
    pending: Mutex<VecDeque<HubRequest>>,
    project: Mutex<Option<PathBuf>>,
    memory: Mutex<Option<String>>,
}

/// The notes area's memory was longer than [`MAX_MEMORY_BYTES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("The notes area's memory is longer than {MAX_MEMORY_BYTES} bytes")]
pub struct MemoryTooLarge;

impl Requests {
    pub fn push(&self, request: HubRequest) {
        let mut pending = lock(&self.pending);
        pending.push_back(request);
        while pending.len() > MAX_PENDING {
            let Some(oldest) = pending
                .iter()
                .position(|request| !matches!(request, HubRequest::Capture { .. }))
            else {
                break;
            };
            pending.remove(oldest);
        }
    }

    pub fn take(&self) -> Vec<HubRequest> {
        lock(&self.pending).drain(..).collect()
    }

    pub fn project(&self) -> Option<PathBuf> {
        lock(&self.project).clone()
    }

    /// What the notes area keeps while the app runs (its level, project, filters and open note),
    /// so a notes area that closed after a while hidden opens as it was. Only in memory, never on
    /// disk; opaque here, the notes area reads it back and checks it itself.
    pub fn remember(&self, memory: String) -> Result<(), MemoryTooLarge> {
        if memory.len() > MAX_MEMORY_BYTES {
            return Err(MemoryTooLarge);
        }
        *lock(&self.memory) = Some(memory);
        Ok(())
    }

    /// What the notes area left with [`Requests::remember`], `None` before it left anything.
    pub fn memory(&self) -> Option<String> {
        lock(&self.memory).clone()
    }

    /// Nothing that waits here names the note any more: it is being locked away (ADR 0053).
    pub fn forget_note(&self, note: &str) {
        lock(&self.pending).retain(|request| {
            !matches!(
                request,
                HubRequest::OpenNote { id, .. }
                    | HubRequest::Versions { id, .. }
                    | HubRequest::Print { id, .. } if id == note
            )
        });
        lock(&self.memory).take_if(|memory| memory.contains(note));
    }

    /// Returns whether it changed.
    pub fn set_project(&self, folder: PathBuf) -> bool {
        let mut project = lock(&self.project);
        let changed = project.as_ref() != Some(&folder);
        *project = Some(folder);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn abs() -> PathBuf {
        PathBuf::from(if cfg!(windows) { r"C:\p" } else { "/p" })
    }

    /// A locked note is named nowhere any more (ADR 0053).
    #[test]
    fn a_forgotten_note_is_in_no_request_and_no_memory() {
        let requests = Requests::default();
        let id = "marker-id";
        for id in [id, "other-id"] {
            for request in [
                HubRequest::OpenNote {
                    folder: None,
                    id: id.into(),
                },
                HubRequest::Versions {
                    folder: None,
                    id: id.into(),
                },
                HubRequest::Print {
                    folder: None,
                    id: id.into(),
                },
            ] {
                requests.push(request);
            }
        }
        requests.push(HubRequest::Quick);
        requests.remember(r#"{"open":"other-id"}"#.into()).unwrap();
        requests.forget_note(id);
        assert!(requests.memory().is_some());
        requests.remember(r#"{"open":"marker-id"}"#.into()).unwrap();
        requests.forget_note(id);
        assert_eq!(requests.memory(), None);
        let left = requests.take();
        assert_eq!(left.len(), 4);
        assert!(!format!("{left:?}").contains(id));
    }

    #[test]
    fn commands_become_requests() {
        assert_eq!(plan(CliCommand::Start, None), (None, vec![]));
        assert_eq!(
            plan(
                CliCommand::Open {
                    folder: Some(abs()),
                    note: Some("x".into())
                },
                None
            ),
            (
                Some(abs()),
                vec![HubRequest::OpenNote {
                    folder: Some(abs()),
                    id: "x".into()
                }]
            )
        );
        assert_eq!(
            plan(CliCommand::Quick { folder: None }, None),
            (None, vec![HubRequest::Quick])
        );
        let capture = |folder: Option<PathBuf>, source: Option<&str>| CliCommand::Capture {
            folder,
            source: source.map(str::to_owned),
        };
        assert_eq!(
            plan(capture(Some(abs()), None), Some("t".into())),
            (
                Some(abs()),
                vec![HubRequest::Capture {
                    folder: Some(abs()),
                    source: None,
                    text: "t".into()
                }]
            )
        );
        assert_eq!(
            plan(capture(Some(abs()), None), None).1,
            vec![HubRequest::ShowProject]
        );
        // Without a folder: General, and "This project" stays as it was.
        assert_eq!(
            plan(capture(None, Some("Review")), Some("t".into())),
            (
                None,
                vec![HubRequest::Capture {
                    folder: None,
                    source: Some("Review".into()),
                    text: "t".into()
                }]
            )
        );
        assert_eq!(
            plan(capture(None, None), None),
            (None, vec![HubRequest::ShowProject])
        );
    }

    /// ADR 0015: `today` opens the notes area with its one request.
    #[test]
    fn today_asks_the_notes_area() {
        assert_eq!(
            plan(CliCommand::Today, None),
            (None, vec![HubRequest::Today])
        );
        assert_eq!(hub_at_start(&CliCommand::Today), HubAtStart::Always);
        assert_eq!(
            serde_json::to_value(HubRequest::Today).unwrap(),
            serde_json::json!({ "kind": "today" })
        );
    }

    /// ADR 0016, security review N1: a window follows a link at most every `LINK_PAUSE`, each
    /// window on its own; a call too soon is refused and does not move the pause.
    #[test]
    fn links_are_followed_at_most_every_pause_per_window() {
        let gate = LinkGate::default();
        let start = Instant::now();
        assert!(gate.admit("note-a", start));
        assert!(!gate.admit("note-a", start + LINK_PAUSE / 2));
        assert!(gate.admit("note-b", start + LINK_PAUSE / 2));
        assert!(gate.admit("note-a", start + LINK_PAUSE));
        assert!(!gate.admit("note-a", start + LINK_PAUSE + LINK_PAUSE / 2));
        // Old entries go: the map holds only recent windows.
        assert!(gate.admit("note-c", start + LINK_PAUSE * 10));
        assert_eq!(lock(&gate.last).len(), 1);
    }

    /// ADR 0037: printing from a sticky note reaches the notes area with the note's scope and ID;
    /// the log names the kind only.
    #[test]
    fn a_print_names_its_note() {
        let print = HubRequest::Print {
            folder: Some(abs()),
            id: "marker-id-7c2".into(),
        };
        assert_eq!(print.to_string(), "print");
        assert_eq!(
            serde_json::to_value(&print).unwrap(),
            serde_json::json!({ "kind": "print", "folder": abs(), "id": "marker-id-7c2" })
        );
    }

    /// ADR 0016: a link from a sticky note reaches the notes area with its scope and title; the
    /// log names the kind only.
    #[test]
    fn a_link_names_its_scope_and_title() {
        let link = HubRequest::Link {
            folder: Some(abs()),
            title: "marker-title-3f1".into(),
        };
        assert_eq!(link.to_string(), "link");
        assert_eq!(
            serde_json::to_value(&link).unwrap(),
            serde_json::json!({ "kind": "link", "folder": abs(), "title": "marker-title-3f1" })
        );
    }

    /// ADR 0012: `new` neither opens the notes area at the start nor sends it a request.
    #[test]
    fn new_leaves_the_notes_area_alone() {
        let new = CliCommand::New { folder: None };
        assert_eq!(plan(new.clone(), None), (None, vec![]));
        assert_eq!(hub_at_start(&new), HubAtStart::Never);
        assert_eq!(
            hub_at_start(&CliCommand::Start),
            HubAtStart::WithoutStickies
        );
        for command in [
            CliCommand::Open {
                folder: None,
                note: None,
            },
            CliCommand::New {
                folder: Some(abs()),
            },
            CliCommand::OpenShared {
                folder: abs(),
                note: SHARED_ID.into(),
            },
            CliCommand::Quick { folder: None },
            CliCommand::Capture {
                folder: None,
                source: None,
            },
        ] {
            assert_eq!(hub_at_start(&command), HubAtStart::Always, "{command:?}");
        }
    }

    const SHARED_ID: &str = "5e6f7a8b-0000-4000-8000-000000000001";

    /// Hangar's ADR 0037: `new --folder` makes that folder "This project" and starts its quick
    /// note, an empty draft with the cursor in it.
    #[test]
    fn new_with_a_folder_starts_a_note_in_that_project() {
        assert_eq!(
            plan(
                CliCommand::New {
                    folder: Some(abs())
                },
                None
            ),
            (Some(abs()), vec![HubRequest::Quick])
        );
    }

    /// ADR 0021: `open --shared` makes the folder "This project" and names the note by the
    /// folder's scope key only; the window never sees the path in that request.
    #[test]
    fn open_shared_names_the_scope_key_and_the_note() {
        let key = crate::notes::folder_key(&crate::notes::NoteFolder::at(abs())).unwrap();
        let (project, requests) = plan(
            CliCommand::OpenShared {
                folder: abs(),
                note: SHARED_ID.into(),
            },
            None,
        );
        assert_eq!(project, Some(abs()));
        assert_eq!(
            requests,
            vec![HubRequest::OpenShared {
                folder_key: key.clone(),
                id: SHARED_ID.into()
            }]
        );
        let json = serde_json::to_value(&requests[0]).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "kind": "openShared", "folderKey": key, "id": SHARED_ID })
        );
        assert!(!json.to_string().contains(&*abs().to_string_lossy()));
        assert_eq!(requests[0].to_string(), "open shared note");
    }

    /// The channel's `/open` answers `"shared": "unavailable"` (contract 1) and keeps showing the
    /// private notes with the notice.
    #[test]
    fn the_channels_shared_open_still_shows_the_private_notes() {
        assert_eq!(
            plan_channel_open(Some(abs()), true, Some("x".into())),
            (
                Some(abs()),
                vec![
                    HubRequest::SharedUnavailable,
                    HubRequest::OpenNote {
                        folder: Some(abs()),
                        id: "x".into()
                    }
                ]
            )
        );
        assert_eq!(
            plan_channel_open(None, false, None),
            (None, vec![HubRequest::ShowProject])
        );
    }

    #[test]
    fn requests_wait_in_order_and_the_oldest_go_first_when_too_many() {
        let requests = Requests::default();
        for _ in 0..MAX_PENDING {
            requests.push(HubRequest::Quick);
        }
        requests.push(HubRequest::ShowProject);
        let taken = requests.take();
        assert_eq!(taken.len(), MAX_PENDING);
        assert_eq!(taken.last(), Some(&HubRequest::ShowProject));
        assert!(requests.take().is_empty());
        assert!(requests.set_project(abs()));
        assert!(!requests.set_project(abs()));
        assert_eq!(requests.project(), Some(abs()));
        let capture = HubRequest::Capture {
            folder: Some(abs()),
            source: Some("marker-source-5e1".into()),
            text: "marker-text-9c2".into(),
        };
        assert!(!capture.to_string().contains("marker"));
        assert_eq!(
            serde_json::to_value(&capture).unwrap(),
            serde_json::json!({
                "kind": "capture",
                "folder": abs(),
                "source": "marker-source-5e1",
                "text": "marker-text-9c2",
            })
        );
        let general = HubRequest::Capture {
            folder: None,
            source: None,
            text: "x".into(),
        };
        assert_eq!(
            serde_json::to_value(&general).unwrap(),
            serde_json::json!({ "kind": "capture", "folder": null, "source": null, "text": "x" })
        );
        let open = HubRequest::OpenNote {
            folder: Some(abs()),
            id: "x".into(),
        };
        assert_eq!(
            serde_json::to_value(&open).unwrap(),
            serde_json::json!({ "kind": "openNote", "folder": abs(), "id": "x" })
        );
    }

    #[test]
    fn the_notes_areas_memory_is_kept_up_to_its_limit() {
        let requests = Requests::default();
        assert_eq!(requests.memory(), None);
        requests.remember("{\"scope\":\"all\"}".into()).unwrap();
        assert_eq!(requests.memory().as_deref(), Some("{\"scope\":\"all\"}"));
        requests.remember("x".repeat(MAX_MEMORY_BYTES)).unwrap();
        assert_eq!(
            requests.remember("x".repeat(MAX_MEMORY_BYTES + 1)),
            Err(MemoryTooLarge)
        );
        // A refused memory leaves the last one.
        assert_eq!(
            requests.memory().map(|text| text.len()),
            Some(MAX_MEMORY_BYTES)
        );
    }

    /// Security review B1: a held capture text survives any number of requests without content.
    #[test]
    fn a_capture_is_never_dropped_for_requests_without_content() {
        let requests = Requests::default();
        let capture = HubRequest::Capture {
            folder: Some(abs()),
            source: None,
            text: "marker-held-3a7".into(),
        };
        requests.push(capture.clone());
        for _ in 0..3 * MAX_PENDING {
            requests.push(HubRequest::Quick);
        }
        let taken = requests.take();
        assert_eq!(taken.len(), MAX_PENDING);
        assert_eq!(taken[0], capture);
    }
}
