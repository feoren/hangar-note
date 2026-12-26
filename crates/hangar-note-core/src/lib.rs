//! Hangar Note's core without a GUI: Hangar's notes store and its files, the settings, the local
//! channel and the command line, the Hangar Drive client and the Hangar family's sister apps
//! (ADR 0001, ADR 0002, ADR 0005, ADR 0006, ADR 0013 in `docs/wiki/pages/decisions/`). The app
//! in `src-tauri` binds it to its windows; it never depends on Tauri, so another front end can
//! use the same store.

pub mod access;
pub mod after_start;
pub mod attachments;
pub mod bounds;
pub mod branch;
pub mod capture;
pub mod categories;
pub mod channel;
pub mod cli;
pub mod clip_note;
pub mod color;
pub mod desktop;
pub mod dictation;
pub mod docfile;
pub mod drive;
pub mod export;
pub mod family;
pub mod foreground;
pub mod fsio;
pub mod history;
pub mod host_watch;
pub mod hotkey;
pub mod i18n;
pub mod image_text;
pub mod images;
pub mod import;
pub mod install;
pub mod links;
pub mod linux_session;
pub mod locked;
pub mod marks;
pub mod meta;
pub mod naming;
pub mod note_ask;
pub mod note_chat;
pub mod notes;
pub mod notices;
pub mod ocr_child;
pub mod opened;
pub mod palette;
#[cfg(unix)]
pub mod private_dirs;
pub mod program;
pub mod project_sticky;
pub mod quick_search;
pub mod recur;
pub mod reminders;
pub mod replies;
pub mod requests;
pub mod saved_searches;
pub mod screen_clip;
pub mod search_filters;
pub mod service;
pub mod sets;
pub mod settings;
pub mod snap;
pub mod snippets;
pub mod sync_root;
pub mod tasks;
pub mod templates;
pub mod thumbs;
pub mod to_hangar;
pub mod ui;
pub mod update;
pub mod vault;
pub mod watch;
#[cfg(windows)]
pub mod winsec;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

use std::path::{Path, PathBuf};

use crate::access::{Access, AccessGate, NotesRoot, RootKind};
use crate::categories::CategoryStore;
use crate::channel::ClientError;
use crate::meta::{MetaStore, MetaWrites};
use crate::notes::{NoteFolder, NotesStore};
use crate::service::{NotesService, ServiceError};

/// The identifier of `tauri.conf.json`; Tauri's `app_local_data_dir` is
/// `dirs::data_local_dir()/<identifier>` (checked in Hangar against tauri 2.12.5).
pub const IDENTIFIER: &str = "com.feoren.hangar-note";
/// `meta.json` of a development root sits inside that root, so a test run never mixes its
/// colors and places into the person's own `meta.json`.
const DEV_META_FILE: &str = ".hangar-note-meta.json";
/// `categories.json` of a development root, inside that root for the same reason (ADR 0011).
const DEV_CATEGORIES_FILE: &str = ".hangar-note-categories.json";
/// `marks.json` and `templates.json` of a development root, for the same reason (ADR 0015).
const DEV_MARKS_FILE: &str = ".hangar-note-marks.json";
const DEV_TEMPLATES_FILE: &str = ".hangar-note-templates.json";
/// `sets.json` of a development root (ADR 0048), for the same reason.
const DEV_SETS_FILE: &str = ".hangar-note-sets.json";
/// `searches.json` of a development root (ADR 0061), for the same reason.
const DEV_SEARCHES_FILE: &str = ".hangar-note-searches.json";
/// `opened.json` of a development root (ADR 0073), for the same reason.
const DEV_OPENED_FILE: &str = ".hangar-note-opened.json";
/// `snippets.json` of a development root (ADR 0072), for the same reason.
const DEV_SNIPPETS_FILE: &str = ".hangar-note-snippets.json";

/// Hangar Note's local data folder, without Tauri (for the `capture` client): the one the app's
/// setup resolves, so a debug client with [`access::DATA_ENV`] talks to the isolated app only.
pub fn data_dir() -> Option<PathBuf> {
    let root = start_root().ok()?;
    access::resolve_data_dir(
        std::env::var_os(access::DATA_ENV),
        cfg!(debug_assertions),
        dirs::data_local_dir(),
        root.kind,
    )
    .ok()
}

/// The notes root a start would use, without Tauri: what the app's setup resolves, from the same
/// values (`app.path().local_data_dir()` is `dirs::data_local_dir()`).
fn start_root() -> Result<NotesRoot, access::RootError> {
    resolve_start_root(cfg!(debug_assertions))
}

/// The notes root of a start, honoring [`access::ROOT_ENV`] only when `honor_env` (a debug build).
fn resolve_start_root(honor_env: bool) -> Result<NotesRoot, access::RootError> {
    access::resolve_root(
        std::env::var_os(access::ROOT_ENV),
        honor_env,
        dirs::data_local_dir(),
    )
}

/// Whether a start could save a captured text: whenever a notes root resolves, since Hangar's
/// folder is shared from the start (ADR 0005). Checked before a `capture` becomes the app, so a
/// text that could not be stored anywhere ends with [`cli::EXIT_READ_ONLY`] instead. Should another
/// Hangar Note hold the writer lock, the started app keeps the text in a draft to copy.
pub fn notes_writable_at_start() -> bool {
    start_root().is_ok()
}

/// The notes of `root` as the running app uses them: the writer gate, and the store (its legacy
/// layout migrated) with the colors and places of `meta.json`. Hangar's own folder keeps
/// `meta.json` in Hangar Note's local data folder `data_dir`, a development root inside itself.
/// How an unreadable `meta.json` is treated follows the gate at this moment
/// ([`MetaWrites::for_access`]): while read only, places and desktop flags keep being written, and
/// such a file is set aside only on the first change.
pub fn open_notes(root: &NotesRoot, data_dir: &Path) -> (AccessGate, NotesService) {
    let (meta_path, categories_path, marks_path, templates_path) = match root.kind {
        RootKind::Hangar => (
            data_dir.join(meta::META_FILE),
            data_dir.join(categories::CATEGORIES_FILE),
            data_dir.join(marks::MARKS_FILE),
            data_dir.join(templates::TEMPLATES_FILE),
        ),
        RootKind::Development => (
            root.path.join(DEV_META_FILE),
            root.path.join(DEV_CATEGORIES_FILE),
            root.path.join(DEV_MARKS_FILE),
            root.path.join(DEV_TEMPLATES_FILE),
        ),
    };
    let searches_path = match root.kind {
        RootKind::Hangar => data_dir.join(saved_searches::SEARCHES_FILE),
        RootKind::Development => root.path.join(DEV_SEARCHES_FILE),
    };
    let opened_path = match root.kind {
        RootKind::Hangar => data_dir.join(opened::OPENED_FILE),
        RootKind::Development => root.path.join(DEV_OPENED_FILE),
    };
    let gate = AccessGate::open(root.clone());
    let writes = MetaWrites::for_access(gate.current() == Access::Writable);
    let store = NotesStore::new(&root.path, gate.writable_flag());
    store.migrate_legacy_layout();
    (
        gate,
        NotesService::new(
            store,
            MetaStore::open(&meta_path, writes),
            CategoryStore::open(&categories_path, writes),
            marks::MarkStore::open(&marks_path, writes),
            templates::TemplateStore::open(&templates_path, writes),
        )
        .with_history(history::HistoryStore::open(&history_dir(root, data_dir)))
        .with_thumbnails(thumbs::ThumbStore::new(thumbs::thumbs_dir(root, data_dir)))
        .with_saved_searches(saved_searches::SearchStore::open(&searches_path, writes))
        .with_opened(opened::OpenedStore::open(&opened_path, writes)),
    )
}

/// Where the text snippets of `root` live (ADR 0072): beside the other data of this app's own.
pub fn snippets_path(root: &NotesRoot, data_dir: &Path) -> PathBuf {
    match root.kind {
        RootKind::Hangar => data_dir.join(snippets::SNIPPETS_FILE),
        RootKind::Development => root.path.join(DEV_SNIPPETS_FILE),
    }
}

/// Where the desk sets of `root` live (ADR 0048): beside the other data of this app's own.
pub fn sets_path(root: &NotesRoot, data_dir: &Path) -> PathBuf {
    match root.kind {
        RootKind::Hangar => data_dir.join(sets::SETS_FILE),
        RootKind::Development => root.path.join(DEV_SETS_FILE),
    }
}

/// Where the earlier versions of `root`'s notes live (ADR 0019): always in Hangar Note's own data
/// folder, never beside the notes, so neither Hangar nor Hangar Drive ever sees them. A development
/// root gets a folder of its own named after its path, so a test run never mixes its notes into
/// the versions of Hangar's notes, nor cleans those up as orphans of its own scopes.
pub fn history_dir(root: &NotesRoot, data_dir: &Path) -> PathBuf {
    match root.kind {
        RootKind::Hangar => data_dir.join(history::HISTORY_DIR),
        RootKind::Development => {
            let path = notes::normalize_path(&root.path);
            let digest = notes::content_version(path.as_bytes());
            data_dir.join(format!("{}-dev-{}", history::HISTORY_DIR, &digest[..16]))
        }
    }
}

/// `hangar-note capture`: hands the text to the running app over the local channel (never in
/// argv, which Windows limits to 32 767 characters), with `folder` and `source` only when given.
/// [`ClientError::NotRunning`] and [`ClientError::NotProven`] mean the app has to start itself
/// with the text. Only a proven answer with `"ok": true` counts as delivered.
pub fn send_capture(
    folder: Option<&Path>,
    source: Option<&str>,
    text: &str,
) -> Result<(), ClientError> {
    let dir = data_dir().ok_or(ClientError::NotRunning)?;
    let endpoint = channel::read_endpoint(&dir).map_err(|_| ClientError::NotRunning)?;
    channel::post_confirmed(
        &endpoint,
        "/capture",
        &capture_request(folder, source, text),
    )
    .map(drop)
}

/// The body of `capture`: `folder` and `source` are left out when not given, so an older app
/// that knows neither still takes a capture with a folder.
fn capture_request(folder: Option<&Path>, source: Option<&str>, text: &str) -> serde_json::Value {
    let mut body = serde_json::json!({ "version": channel::MESSAGE_VERSION, "text": text });
    if let Some(object) = body.as_object_mut() {
        if let Some(folder) = folder {
            object.insert("folder".into(), serde_json::json!(folder));
        }
        if let Some(source) = source {
            object.insert("source".into(), source.into());
        }
    }
    body
}

/// A captured text as a note on disk (security review B1), and the request that shows it: the note
/// exists before anyone answers `ok`, so no full request queue and no notes area that never loads
/// can lose it. Without `folder` it lands in General. Without the windows, so the route is tested
/// against a real store.
pub fn capture_note(
    service: &NotesService,
    folder: Option<&Path>,
    source: Option<&str>,
    text: &str,
    language: Option<&str>,
    color: meta::NoteColor,
    time: capture::LocalTime,
) -> Result<(String, requests::HubRequest), ServiceError> {
    let captured = capture::captured_note(folder, source, text, time, language);
    let scope = NoteFolder {
        path: folder.map(Path::to_path_buf),
    };
    let id = service.capture(&scope, &captured, color)?;
    let request = requests::HubRequest::OpenNote {
        folder: scope.path,
        id: id.clone(),
    };
    Ok((id, request))
}

#[cfg(test)]
mod tests {
    //! Security review B1: a capture over the channel is on disk once the route answers `ok`,
    //! with a real store under `tests/.tmp/`, and nothing takes the notes area's requests.
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use super::*;
    use crate::channel::{route, Actions, MESSAGE_VERSION};
    use crate::requests::{HubRequest, Requests};
    use crate::service::{Excerpt, HitRow};
    use crate::test_support::TempDir;

    /// The app's `capture` without its windows: the note through [`capture_note`], its request
    /// into a queue nobody takes.
    struct StoreActions {
        service: NotesService,
        requests: Requests,
    }

    impl StoreActions {
        fn new(dir: &TempDir, writable: bool) -> Self {
            let store = NotesStore::new(
                &dir.path().join("notes"),
                Arc::new(AtomicBool::new(writable)),
            );
            let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
            let categories =
                CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
            Self {
                service: {
                    let (marks, templates) = crate::test_support::own_stores(dir.path());
                    NotesService::new(store, meta, categories, marks, templates)
                },
                requests: Requests::default(),
            }
        }
    }

    impl Actions for StoreActions {
        fn open(
            &self,
            _folder: Option<PathBuf>,
            _shared: bool,
            _note: Option<String>,
        ) -> Result<(), ServiceError> {
            Ok(())
        }
        fn quick(&self, _folder: Option<PathBuf>) -> Result<(), ServiceError> {
            Ok(())
        }
        fn capture(
            &self,
            folder: Option<PathBuf>,
            source: Option<String>,
            text: String,
        ) -> Result<String, ServiceError> {
            let time = capture::LocalTime {
                year: 2026,
                second: 0,
                month: 11,
                day: 26,
                hour: 14,
                minute: 32,
            };
            let (id, request) = capture_note(
                &self.service,
                folder.as_deref(),
                source.as_deref(),
                &text,
                Some("de"),
                meta::NoteColor::Mint,
                time,
            )?;
            self.requests.push(request);
            Ok(id)
        }
        fn create(
            &self,
            _folder: Option<PathBuf>,
            _title: String,
            _text: String,
        ) -> Result<String, ServiceError> {
            Ok(String::new())
        }
        fn search(&self, _query: &str) -> Result<Vec<HitRow>, ServiceError> {
            Ok(Vec::new())
        }
        fn excerpts(
            &self,
            _folder: Option<PathBuf>,
            _limit: usize,
        ) -> Result<Vec<Excerpt>, ServiceError> {
            Ok(Vec::new())
        }
        fn flush(&self) -> bool {
            true
        }
    }

    fn folder() -> PathBuf {
        PathBuf::from(if cfg!(windows) {
            r"C:\Projects\Demo Projekt"
        } else {
            "/projects/Demo Projekt"
        })
    }

    fn capture_body(text: &str) -> Vec<u8> {
        serde_json::json!({ "version": MESSAGE_VERSION, "folder": folder(), "text": text })
            .to_string()
            .into_bytes()
    }

    /// The `.md` files of the scope's folder with their text.
    fn notes_on_disk(dir: &TempDir) -> Vec<String> {
        let key = notes::folder_key(&NoteFolder::at(folder())).unwrap();
        let scope = dir.path().join("notes").join(key);
        let Ok(entries) = std::fs::read_dir(scope) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "md"))
            .map(|entry| std::fs::read_to_string(entry.path()).unwrap())
            .collect()
    }

    /// A development notes folder never shares its cache of thumbnails with the real app, whose
    /// start would clear what it does not know.
    #[test]
    fn a_development_root_keeps_its_own_thumbnails() {
        let dir = TempDir::new("thumbs-dev-root");
        let root = |kind| NotesRoot {
            path: dir.path().join("notes"),
            kind,
        };
        let real = thumbs::thumbs_dir(&root(RootKind::Hangar), dir.path());
        let development = thumbs::thumbs_dir(&root(RootKind::Development), dir.path());
        assert_eq!(real, dir.path().join(thumbs::THUMBS_DIR));
        assert_ne!(development, real);
        assert_eq!(development.parent(), Some(dir.path()));
    }

    #[test]
    fn a_capture_is_on_disk_when_the_route_answers_ok() {
        let dir = TempDir::new("lib-capture");
        let actions = StoreActions::new(&dir, true);
        let (status, answer) = route(&actions, "/capture", &capture_body("marker-capture-2f6"));
        assert_eq!(status, channel::http::Status::Ok, "{answer}");
        let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
        assert_eq!(answer["ok"], true);
        let id = answer["id"].as_str().unwrap().to_owned();
        // Nobody took the requests: the note is on disk anyway.
        let on_disk = notes_on_disk(&dir);
        assert_eq!(on_disk.len(), 1);
        assert_eq!(
            on_disk[0],
            "_Aus Demo Projekt, 26. Nov., 14:32_\n\n```\nmarker-capture-2f6\n```\n"
        );
        let scope = NoteFolder::at(folder());
        let note = actions.service.open_note(&scope, &id).unwrap();
        assert_eq!(note.title, "Aus Demo Projekt, 26. Nov., 14:32");
        assert!(note.auto_titled);
        assert_eq!(note.color, meta::NoteColor::Mint);
        // The notes area is asked to open it, without the text.
        assert_eq!(
            actions.requests.take(),
            [HubRequest::OpenNote {
                folder: Some(folder()),
                id
            }]
        );
    }

    /// The `.md` files of General with their text.
    fn general_on_disk(dir: &TempDir) -> Vec<String> {
        let scope = dir.path().join("notes").join(notes::GENERAL_KEY);
        let Ok(entries) = std::fs::read_dir(scope) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "md"))
            .map(|entry| std::fs::read_to_string(entry.path()).unwrap())
            .collect()
    }

    /// Contract 1 after 0.2.0: without `folder` the note lands in General, its heading naming
    /// `source` or, without one, General itself; with both, `source` replaces the folder name.
    #[test]
    fn a_capture_without_folder_lands_in_general() {
        let dir = TempDir::new("lib-capture-general");
        let actions = StoreActions::new(&dir, true);
        let body = |value: serde_json::Value| value.to_string().into_bytes();
        let (status, answer) = route(
            &actions,
            "/capture",
            &body(serde_json::json!({ "version": MESSAGE_VERSION, "text": "marker-gen-3e5" })),
        );
        assert_eq!(status, channel::http::Status::Ok, "{answer}");
        let id = serde_json::from_str::<serde_json::Value>(&answer).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            general_on_disk(&dir),
            ["_Aus Privat, 26. Nov., 14:32_\n\n```\nmarker-gen-3e5\n```\n"]
        );
        let general = NoteFolder { path: None };
        assert_eq!(
            actions.service.open_note(&general, &id).unwrap().title,
            "Aus Privat, 26. Nov., 14:32"
        );
        assert_eq!(
            actions.requests.take(),
            [HubRequest::OpenNote { folder: None, id }]
        );

        let (status, _) = route(
            &actions,
            "/capture",
            &body(serde_json::json!({
                "version": MESSAGE_VERSION,
                "source": "Tagesrückblick",
                "text": "marker-review-8a2",
            })),
        );
        assert_eq!(status, channel::http::Status::Ok);
        let (status, _) = route(
            &actions,
            "/capture",
            &body(serde_json::json!({
                "version": MESSAGE_VERSION,
                "folder": folder(),
                "source": "Claude_Code",
                "text": "marker-agent-4f0",
            })),
        );
        assert_eq!(status, channel::http::Status::Ok);
        assert!(general_on_disk(&dir).contains(
            &"_Aus Tagesrückblick, 26. Nov., 14:32_\n\n```\nmarker-review-8a2\n```\n".to_owned()
        ));
        assert_eq!(
            notes_on_disk(&dir),
            ["_Aus Claude\\_Code, 26. Nov., 14:32_\n\n```\nmarker-agent-4f0\n```\n"]
        );
    }

    #[test]
    fn a_capture_with_an_invalid_source_writes_nothing() {
        let dir = TempDir::new("lib-capture-bad-source");
        let actions = StoreActions::new(&dir, true);
        for source in [
            "",
            " ",
            "a\u{2029}b",
            &"x".repeat(notes::MAX_TITLE_CHARS + 1),
        ] {
            let body = serde_json::json!({
                "version": MESSAGE_VERSION,
                "folder": folder(),
                "source": source,
                "text": "marker-none-2b7",
            });
            let (status, answer) = route(&actions, "/capture", body.to_string().as_bytes());
            assert_eq!(status, channel::http::Status::BadRequest, "{source:?}");
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&answer).unwrap()["error"],
                "invalid"
            );
        }
        assert!(notes_on_disk(&dir).is_empty());
        assert!(general_on_disk(&dir).is_empty());
        assert!(actions.requests.take().is_empty());
    }

    /// `notesRoot` follows the root a start resolves, not the environment: a development root
    /// that names Hangar's own folder is no development root, and the hello says `hangar`.
    #[test]
    fn the_hello_follows_the_resolved_root() {
        let dir = TempDir::new("lib-hello-root");
        let local = dir.path().join("local");
        let hangar = local
            .join(access::HANGAR_IDENTIFIER)
            .join(access::NOTES_DIR);
        let elsewhere = dir.path().join("dev-notes");
        let resolve = |env: &Path| {
            access::resolve_root(Some(env.as_os_str().to_owned()), true, Some(local.clone()))
                .unwrap()
                .kind
        };
        assert_eq!(
            channel::hello_body(resolve(&elsewhere)),
            r#"{"version":1,"notesRoot":"development"}"#
        );
        assert_eq!(
            channel::hello_body(resolve(&hangar.join("inside"))),
            r#"{"version":1,"notesRoot":"hangar"}"#
        );
        let release =
            access::resolve_root(Some(elsewhere.into_os_string()), false, Some(local.clone()))
                .unwrap();
        assert_eq!(
            channel::hello_body(release.kind),
            r#"{"version":1,"notesRoot":"hangar"}"#
        );
    }

    #[test]
    fn the_capture_body_leaves_out_what_is_not_given() {
        assert_eq!(
            capture_request(None, None, "x"),
            serde_json::json!({ "version": 1, "text": "x" })
        );
        assert_eq!(
            capture_request(Some(&folder()), Some("Review"), "x"),
            serde_json::json!({ "version": 1, "folder": folder(), "source": "Review", "text": "x" })
        );
    }

    #[test]
    fn thirty_three_captures_are_thirty_three_notes() {
        let dir = TempDir::new("lib-capture-many");
        let actions = StoreActions::new(&dir, true);
        for n in 0..33 {
            let (status, answer) =
                route(&actions, "/capture", &capture_body(&format!("marker-{n}")));
            assert_eq!(status, channel::http::Status::Ok, "{answer}");
        }
        let on_disk = notes_on_disk(&dir);
        assert_eq!(on_disk.len(), 33);
        for n in 0..33 {
            let marker = format!("\nmarker-{n}\n");
            assert!(on_disk.iter().any(|text| text.contains(&marker)), "{n}");
        }
        // Requests without content may go; the notes stay.
        assert_eq!(actions.requests.take().len(), 32);
    }

    /// ADR 0009, read-only: a second start on a development root another one writes leaves the
    /// unreadable `meta.json` of that root as it is until its first change, which sets the file
    /// aside before it writes, so the start keeps its places.
    #[test]
    fn a_read_only_start_leaves_meta_json_alone() {
        let dir = TempDir::new("lib-open-read-only");
        let root = NotesRoot {
            path: dir.path().join("notes"),
            kind: RootKind::Development,
        };
        let (writer, _) = open_notes(&root, dir.path());
        assert_eq!(writer.current(), Access::Writable);
        let meta_path = root.path.join(DEV_META_FILE);
        std::fs::write(&meta_path, b"{ broken marker-meta-7d2").unwrap();
        let key = service::NoteKey {
            scope: notes::GENERAL_KEY.to_owned(),
            id: "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5".to_owned(),
        };
        let broken = || {
            std::fs::read_dir(&root.path)
                .unwrap()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().contains(".broken-"))
                .count()
        };

        let (gate, service) = open_notes(&root, dir.path());
        assert_ne!(gate.current(), Access::Writable);
        assert_eq!(
            std::fs::read(&meta_path).unwrap(),
            b"{ broken marker-meta-7d2"
        );
        assert_eq!(broken(), 0);
        service.set_open(&key, true).unwrap();
        assert_eq!(broken(), 1);
        drop(writer);
    }

    #[test]
    fn a_read_only_capture_is_refused_and_writes_nothing() {
        let dir = TempDir::new("lib-capture-read-only");
        let actions = StoreActions::new(&dir, false);
        let (status, answer) = route(&actions, "/capture", &capture_body("marker-ro-8b1"));
        assert_eq!(status, channel::http::Status::Conflict);
        let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
        assert_eq!(answer["error"], "read-only");
        assert!(actions.requests.take().is_empty());
        let mut files = Vec::new();
        let mut stack = vec![dir.path().to_path_buf()];
        while let Some(next) = stack.pop() {
            for entry in std::fs::read_dir(&next).unwrap().flatten() {
                if entry.path().is_dir() {
                    stack.push(entry.path());
                } else {
                    files.push(entry.path());
                }
            }
        }
        assert!(files.is_empty(), "{files:?}");
    }
}
