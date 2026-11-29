//! What the command line and the local channel ask of the notes area, held until it has loaded
//! and taken them (`take_hub_requests`), plus the folder "This project" stands for. In phase 1
//! that folder comes from `--folder` (ADR 0002); later Hangar's running sessions name it.
//!
//! Pure: [`plan`] turns a command into requests, so the start logic is testable without windows.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;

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
    /// A captured text that could not become a note in the backend (a capture that started the
    /// app while the notes stayed read only): the notes area holds it in a draft to copy. A
    /// capture over the local channel is on disk first and arrives as [`HubRequest::OpenNote`].
    /// `folder` `None` is General; `source` names the text's origin in the heading.
    Capture {
        folder: Option<PathBuf>,
        source: Option<String>,
        text: String,
    },
    /// `--shared` was asked for; shared notes come in a later phase.
    SharedUnavailable,
}

impl std::fmt::Display for HubRequest {
    // Logs name the kind only, never a captured text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self {
            Self::ShowProject => "show project",
            Self::OpenNote { .. } => "open note",
            Self::Quick => "quick note",
            Self::Today => "note of today",
            Self::Capture { .. } => "capture",
            Self::SharedUnavailable => "shared unavailable",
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
    /// `new` (ADR 0012): only the new sticky note shows, beside the ones that came back.
    Never,
}

pub fn hub_at_start(command: &CliCommand) -> HubAtStart {
    match command {
        CliCommand::Start => HubAtStart::WithoutStickies,
        CliCommand::New => HubAtStart::Never,
        CliCommand::Open { .. }
        | CliCommand::Quick { .. }
        | CliCommand::Capture { .. }
        | CliCommand::Today => HubAtStart::Always,
    }
}

/// What a command does: the new "This project" folder (if it names one) and the requests.
/// `new` asks nothing of the notes area: the app makes its sticky note itself (`lib.rs`).
pub fn plan(command: CliCommand, text: Option<String>) -> (Option<PathBuf>, Vec<HubRequest>) {
    match command {
        CliCommand::Start | CliCommand::New => (None, Vec::new()),
        CliCommand::Open {
            folder,
            shared,
            note,
        } => {
            let mut requests = Vec::new();
            if shared {
                requests.push(HubRequest::SharedUnavailable);
            }
            requests.push(match note {
                Some(id) => HubRequest::OpenNote {
                    folder: folder.clone(),
                    id,
                },
                None => HubRequest::ShowProject,
            });
            (folder, requests)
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

    #[test]
    fn commands_become_requests() {
        assert_eq!(plan(CliCommand::Start, None), (None, vec![]));
        assert_eq!(
            plan(
                CliCommand::Open {
                    folder: Some(abs()),
                    shared: true,
                    note: Some("x".into())
                },
                None
            ),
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

    /// ADR 0012: `new` neither opens the notes area at the start nor sends it a request.
    #[test]
    fn new_leaves_the_notes_area_alone() {
        assert_eq!(plan(CliCommand::New, None), (None, vec![]));
        assert_eq!(hub_at_start(&CliCommand::New), HubAtStart::Never);
        assert_eq!(
            hub_at_start(&CliCommand::Start),
            HubAtStart::WithoutStickies
        );
        for command in [
            CliCommand::Open {
                folder: None,
                shared: false,
                note: None,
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
