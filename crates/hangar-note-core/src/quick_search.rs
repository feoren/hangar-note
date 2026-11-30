//! The quick search over every program (ADR 0017): a key combination opens a small search window
//! in front of whatever the person works in; typing finds notes of every scope, Enter opens one.
//! This module holds what the window may learn and do, without any window type:
//!
//! - [`QuickHit`]: a row as the window shows it. Fields are named one by one, never a store type
//!   flattened in, so nothing the store adds later reaches the window unasked: no path (a project
//!   shows by the last part of its folder), no category or pin.
//! - [`quick_search`]: the hits of a text through the notes area's own search, merged with the
//!   shared notes the shared store found (`vault::search`), or, for an empty field, the private
//!   notes changed last.
//! - [`target`]: the note a row names, checked again against the store: the folder key and the
//!   ID come from the window, so they are normalized and must name a note that exists.
//! - [`place`]: where the window stands on the monitor of the pointer.

use std::path::Path;

use serde::Serialize;

use crate::bounds::Area;
use crate::meta::NoteColor;
use crate::notes::{check_id, excerpt, is_folder_key, validate_query, NoteFolder, NotesError};
use crate::service::{NoteKey, NotesService, ServiceError, MAX_LINK_TARGETS};
use crate::vault::search::SharedHit;

/// The rows one answer holds: what the small window shows without scrolling.
pub const QUICK_HITS: usize = 8;
/// The longest project name a row carries; a folder name is rarely longer.
const MAX_PROJECT_CHARS: usize = 80;

/// The window's size in logical pixels (`windows.rs` builds it so).
pub const SEARCH_WIDTH: f64 = 640.0;
pub const SEARCH_HEIGHT: f64 = 440.0;

/// One row of the quick search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickHit {
    /// The scope key, `general` for the private notes; handed back to open the note.
    pub folder_key: String,
    pub id: String,
    pub title: String,
    /// The last part of the project's folder, `null` for a private note.
    pub project: Option<String>,
    pub excerpt: String,
    pub updated_at: Option<u64>,
    pub color: NoteColor,
    pub on_desktop: bool,
    /// A shared project note (ADR 0021): it opens on its page in the notes area, never as a
    /// sticky note.
    pub shared: bool,
}

/// The name a project shows by: the last part of its folder, cut to [`MAX_PROJECT_CHARS`].
pub fn project_name(path: &Path) -> String {
    let text = path.to_string_lossy();
    let last = text
        .split(['\\', '/'])
        .rfind(|part| !part.is_empty())
        .unwrap_or(&text);
    let mut name: String = last.chars().take(MAX_PROJECT_CHARS).collect();
    if last.chars().count() > MAX_PROJECT_CHARS {
        name.pop();
        name.push('…');
    }
    name
}

fn row(
    service: &NotesService,
    scope: String,
    path: Option<&Path>,
    id: String,
    title: String,
    excerpt: String,
    updated_at: Option<u64>,
) -> QuickHit {
    let look = service.meta().get(&scope, &id);
    QuickHit {
        project: path.map(project_name),
        folder_key: scope,
        id,
        title,
        excerpt,
        updated_at,
        color: look.color,
        on_desktop: look.open,
        shared: false,
    }
}

/// A row of a shared note the shared store found.
fn shared_row(hit: SharedHit) -> QuickHit {
    QuickHit {
        folder_key: hit.folder_key,
        id: hit.id,
        title: hit.title,
        project: Some(hit.project),
        excerpt: hit.excerpt,
        updated_at: Some(hit.updated_at),
        color: hit.color,
        on_desktop: false,
        shared: true,
    }
}

/// The hits of `query` in every scope and in `shared` (the shared notes the shared store found
/// for the same text), title hits first, then the newest, at most [`QUICK_HITS`]; an empty or
/// blank `query` answers the private notes changed last.
pub fn quick_search(
    service: &NotesService,
    query: &str,
    shared: Vec<SharedHit>,
) -> Result<Vec<QuickHit>, ServiceError> {
    let Some(lower) = validate_query(query)? else {
        return recent(service);
    };
    let mut ranked: Vec<(bool, QuickHit)> = service
        .store()
        .search(query)?
        .into_iter()
        .map(|hit| {
            let in_title = hit.title.to_lowercase().contains(&lower);
            let row = row(
                service,
                hit.folder_key,
                hit.path.as_deref(),
                hit.id,
                hit.title,
                hit.excerpt,
                hit.updated_at,
            );
            (in_title, row)
        })
        .collect();
    ranked.extend(
        shared
            .into_iter()
            .map(|hit| (hit.in_title, shared_row(hit))),
    );
    // Stable: equal ranks keep the order each search gave.
    ranked.sort_by(|(a_title, a), (b_title, b)| {
        b_title
            .cmp(a_title)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    Ok(ranked
        .into_iter()
        .take(QUICK_HITS)
        .map(|(_, row)| row)
        .collect())
}

/// The [`QUICK_HITS`] notes changed last, newest first, each with the start of its text. The
/// titles and times come from the indexes and file times; only the notes shown are read.
fn recent(service: &NotesService) -> Result<Vec<QuickHit>, ServiceError> {
    let mut listed = service.store().note_titles(MAX_LINK_TARGETS)?;
    // Newest first; a note without a time last, ties by scope and ID so the order is stable.
    listed.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.scope.cmp(&b.scope))
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut rows = Vec::with_capacity(QUICK_HITS);
    for note in listed {
        if rows.len() >= QUICK_HITS {
            break;
        }
        let folder = NoteFolder {
            path: note.path.clone(),
        };
        // A note that cannot be read right now (removed meanwhile, too large) is left out.
        let Ok(text) = service.store().read_note(&folder, &note.id) else {
            continue;
        };
        rows.push(row(
            service,
            note.scope,
            note.path.as_deref(),
            note.id,
            note.title,
            excerpt(&text, ""),
            note.updated_at,
        ));
    }
    Ok(rows)
}

/// The note a row of the window names: the folder key in its normal (lowercase) form, the ID
/// normalized, the scope known to the store and the note in it. Answers its folder and key.
pub fn target(
    service: &NotesService,
    folder_key: &str,
    id: &str,
) -> Result<(NoteFolder, NoteKey), ServiceError> {
    if !is_folder_key(folder_key) || folder_key != folder_key.to_ascii_lowercase() {
        return Err(NotesError::UnknownNote.into());
    }
    let id = check_id(id)?;
    let folder = service
        .store()
        .folder_for_key(folder_key)
        .ok_or(NotesError::UnknownNote)?;
    // Only a note that exists is opened.
    service.store().title(&folder, &id)?;
    let key = NotesService::key(&folder, &id)?;
    Ok((folder, key))
}

/// The window's top left corner in logical pixels: centered across the work area of `area`, a
/// third of the free height from the top (where the eye looks for a search field), never above
/// or left of the area. A window larger than the area starts at its corner.
pub fn place(area: Area, width: f64, height: f64) -> (f64, f64) {
    let x = area.x + ((area.width - width) / 2.0).max(0.0);
    let y = area.y + ((area.height - height) / 3.0).max(0.0);
    (x.round(), y.round())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use super::*;
    use crate::categories::CategoryStore;
    use crate::meta::{MetaStore, MetaWrites};
    use crate::notes::{NotesStore, GENERAL_KEY};
    use crate::test_support::TempDir;

    fn service(dir: &TempDir) -> NotesService {
        let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        NotesService::new(store, meta, categories, marks, templates)
    }

    fn project() -> PathBuf {
        PathBuf::from(if cfg!(windows) {
            r"C:\Projects\atlas-web"
        } else {
            "/projects/atlas-web"
        })
    }

    #[test]
    fn hits_come_from_every_scope_with_their_level_and_no_path() {
        let dir = TempDir::new("quick-search-hits");
        let service = service(&dir);
        let general = NoteFolder::general();
        let atlas = NoteFolder::at(project());
        service
            .create_with_text(
                &general,
                "Marker plan",
                "marker-q7 private",
                NoteColor::Mint,
            )
            .unwrap();
        service
            .create_with_text(&atlas, "Deploy", "the marker-q7 step", NoteColor::Sky)
            .unwrap();
        service
            .create_with_text(&general, "Other", "nothing here", NoteColor::Lemon)
            .unwrap();
        let hits = quick_search(&service, "MARKER-q7", Vec::new()).unwrap();
        assert_eq!(hits.len(), 2);
        let private = hits.iter().find(|hit| hit.title == "Marker plan").unwrap();
        assert_eq!(private.folder_key, GENERAL_KEY);
        assert_eq!(private.project, None);
        assert_eq!(private.color, NoteColor::Mint);
        assert!(private.excerpt.contains("marker-q7"));
        let deploy = hits.iter().find(|hit| hit.title == "Deploy").unwrap();
        assert_eq!(deploy.project.as_deref(), Some("atlas-web"));
        // What the window gets: these fields and nothing else, no path.
        let json = serde_json::to_value(deploy).unwrap();
        let mut keys: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "color",
                "excerpt",
                "folderKey",
                "id",
                "onDesktop",
                "project",
                "shared",
                "title",
                "updatedAt"
            ]
        );
        assert!(!json.to_string().contains("Projects"));
    }

    /// Shared hits join the private ones by the same rule: title hits first, then the newest.
    #[test]
    fn shared_hits_are_ranked_with_the_private_ones() {
        let dir = TempDir::new("quick-search-shared");
        let service = service(&dir);
        let general = NoteFolder::general();
        let private_text = service
            .create_with_text(&general, "Notes", "marker-m3 inside", NoteColor::Lemon)
            .unwrap();
        let shared = |id: &str, title: &str, in_title: bool, updated_at: u64| SharedHit {
            folder_key: "0123456789abcdef0123456789abcdef".to_owned(),
            id: id.to_owned(),
            title: title.to_owned(),
            project: "atlas-web".to_owned(),
            excerpt: String::new(),
            updated_at,
            color: NoteColor::Rose,
            in_title,
        };
        let title_id = "00112233-4455-4677-8899-aabbccddeeff";
        let old_id = "00112233-4455-4677-8899-000000000001";
        let hits = quick_search(
            &service,
            "marker-m3",
            vec![
                shared(old_id, "Old", false, 1),
                shared(title_id, "Marker-M3 shared", true, 1),
            ],
        )
        .unwrap();
        let ids: Vec<&str> = hits.iter().map(|hit| hit.id.as_str()).collect();
        assert_eq!(ids, [title_id, private_text.as_str(), old_id]);
        assert!(hits[0].shared && !hits[1].shared);
        assert_eq!(hits[0].project.as_deref(), Some("atlas-web"));
        assert_eq!(hits[0].color, NoteColor::Rose);
        assert!(!hits[0].on_desktop);
        // An empty field lists private notes only.
        assert!(
            quick_search(&service, " ", vec![shared(old_id, "Old", true, 9)])
                .unwrap()
                .iter()
                .all(|hit| !hit.shared)
        );
    }

    #[test]
    fn an_empty_field_shows_the_notes_changed_last() {
        let dir = TempDir::new("quick-search-recent");
        let service = service(&dir);
        let general = NoteFolder::general();
        let mut ids = Vec::new();
        for n in 0..(QUICK_HITS + 3) {
            ids.push(
                service
                    .create_with_text(
                        &general,
                        &format!("Note {n}"),
                        &format!("text {n}"),
                        NoteColor::Lemon,
                    )
                    .unwrap(),
            );
        }
        // The oldest note changed last: it leads.
        std::thread::sleep(std::time::Duration::from_millis(30));
        service
            .write(
                crate::service::Editor::Hub,
                &general,
                &ids[0],
                "fresh text",
                None,
            )
            .unwrap();
        for blank in ["", "   "] {
            let rows = quick_search(&service, blank, Vec::new()).unwrap();
            assert_eq!(rows.len(), QUICK_HITS);
            assert_eq!(rows[0].id, ids[0]);
            assert_eq!(rows[0].excerpt, "fresh text");
            let times: Vec<_> = rows.iter().map(|row| row.updated_at).collect();
            let mut sorted = times.clone();
            sorted.sort_by(|a, b| b.cmp(a));
            assert_eq!(times, sorted);
        }
    }

    #[test]
    fn a_row_names_a_note_only_in_its_normal_form_and_only_when_it_exists() {
        let dir = TempDir::new("quick-search-target");
        let service = service(&dir);
        let general = NoteFolder::general();
        let id = service
            .create_with_text(&general, "Here", "x", NoteColor::Lemon)
            .unwrap();
        let (folder, key) = target(&service, GENERAL_KEY, &id.to_uppercase()).unwrap();
        assert_eq!(folder, general);
        assert_eq!(key.id, id);
        for (scope, note) in [
            ("GENERAL", id.as_str()),
            ("../general", id.as_str()),
            ("0123456789abcdef0123456789abcdef", id.as_str()),
            ("0123456789ABCDEF0123456789ABCDEF", id.as_str()),
            (GENERAL_KEY, "not-an-id"),
            (GENERAL_KEY, "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5"),
        ] {
            assert!(target(&service, scope, note).is_err(), "{scope} {note}");
        }
        // The error is a fixed code, never a path.
        let error = target(&service, "0123456789abcdef0123456789abcdef", &id).unwrap_err();
        assert_eq!(error.code(), "not-found");
    }

    #[test]
    fn a_project_shows_by_the_last_part_of_its_folder() {
        assert_eq!(project_name(&project()), "atlas-web");
        assert_eq!(project_name(Path::new("/srv/demo/")), "demo");
        let long = format!("/x/{}", "a".repeat(100));
        let name = project_name(Path::new(&long));
        assert_eq!(name.chars().count(), MAX_PROJECT_CHARS);
        assert!(name.ends_with('…'));
    }

    #[test]
    fn the_window_stands_centered_a_third_down_the_monitor() {
        let area = Area {
            x: 1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1040.0,
        };
        assert_eq!(
            place(area, SEARCH_WIDTH, SEARCH_HEIGHT),
            (1920.0 + 640.0, 200.0)
        );
        let small = Area {
            x: -800.0,
            y: 10.0,
            width: 400.0,
            height: 300.0,
        };
        assert_eq!(place(small, SEARCH_WIDTH, SEARCH_HEIGHT), (-800.0, 10.0));
    }
}
