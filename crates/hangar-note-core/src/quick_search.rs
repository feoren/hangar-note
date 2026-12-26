//! The quick search over every program (ADR 0017): a key combination opens a small search window
//! in front of whatever the person works in; typing finds notes of every scope, Enter opens one.
//! This module holds what the window may learn and do, without any window type:
//!
//! - [`QuickHit`]: a row as the window shows it. Fields are named one by one, never a store type
//!   flattened in, so nothing the store adds later reaches the window unasked: no path (a project
//!   shows by the last part of its folder), no category or pin; the one mark it carries is
//!   `archived` (ADR 0032), which a row says in words.
//! - [`quick_search`]: the hits of a text through the notes area's own search, merged with the
//!   shared notes the shared store found (`vault::search`), or, for an empty field, the private
//!   notes changed last; filter words (`color:`, `in:`, `open:`, `category:`, `is:pinned`,
//!   `is:archived`, `has:tasks`, ADR 0025, [`crate::search_filters`]) narrow either, and the text
//!   without them is what is searched for. Pin, categories and tasks are read for the filter
//!   only; a row never carries them.
//! - [`target`]: the note a row names, checked again against the store: the folder key and the
//!   ID come from the window, so they are normalized and must name a note that exists.
//! - [`place`]: where the window stands on the monitor of the pointer.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::Ordering;

use serde::Serialize;

use crate::bounds::Area;
use crate::i18n::Language;
use crate::marks::Marks;
use crate::meta::NoteColor;
use crate::notes::{
    check_id, excerpt, is_folder_key, validate_query, ListedNote, NoteFolder, NotesError,
};
use crate::search_filters::{
    names_a_place, parse_search, FilterRow, SearchFilters, SearchVocabulary,
};
use crate::service::{NoteKey, NotesService, ServiceError, MAX_LINK_TARGETS};
use crate::tasks::has_open_task;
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
    /// The sign before its title (ADR 0079).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<&'static str>,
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
    /// In the archive (ADR 0032): found all the same, and marked.
    pub archived: bool,
    /// A shared project note (ADR 0021): it opens on its page in the notes area, never as a
    /// sticky note.
    pub shared: bool,
    /// Found in the text of one of its images (ADR 0051).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub from_image: bool,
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
    let (archived, symbol) = service
        .marks()
        .with(|marks| (marks.is_archived(&scope, &id), marks.symbol(&scope, &id)));
    QuickHit {
        symbol,
        project: path.map(project_name),
        folder_key: scope,
        id,
        title,
        excerpt,
        updated_at,
        color: look.color,
        on_desktop: look.open,
        archived,
        shared: false,
        from_image: false,
    }
}

/// A row of a shared note the shared store found.
fn shared_row(hit: SharedHit) -> QuickHit {
    QuickHit {
        symbol: None,
        folder_key: hit.folder_key,
        id: hit.id,
        title: hit.title,
        project: Some(hit.project),
        excerpt: hit.excerpt,
        updated_at: Some(hit.updated_at),
        color: hit.color,
        on_desktop: hit.on_desktop,
        archived: false,
        shared: true,
        from_image: false,
    }
}

/// What the filter words may name besides the projects and the categories: the app's language and
/// the person's own color names (`settings.json`).
#[derive(Debug, Clone, Copy)]
pub struct SearchWords<'a> {
    pub language: Language,
    pub color_names: &'a BTreeMap<NoteColor, String>,
}

/// Whether `hit` passes `filters`. What a row does not carry (categories, pin) is read here, and
/// only when a filter asks for it. `has_tasks` says the note is known to have an open task: a
/// text search has kept only such notes already, so every private hit has it, and a shared note
/// never does.
fn passes(
    service: &NotesService,
    filters: Option<&SearchFilters>,
    hit: &QuickHit,
    has_tasks: bool,
) -> bool {
    let Some(filters) = filters else {
        return true;
    };
    // A shared note has no categories, pin, archive or task state here.
    let own = !hit.shared;
    let categories = if own && !filters.categories.is_empty() {
        service.categories().of(&hit.folder_key, &hit.id)
    } else {
        Vec::new()
    };
    let pinned = own
        && filters.pinned
        && service
            .marks()
            .with(|marks| marks.is_pinned(&hit.folder_key, &hit.id));
    let row = FilterRow {
        color: hit.color,
        on_desktop: hit.on_desktop,
        // A shared note always names its project, so it is never a private one.
        project: hit.project.as_deref(),
        categories: &categories,
        pinned,
        archived: hit.archived,
        has_tasks: own && has_tasks,
    };
    filters.matches(row)
}

/// The hits of `query` in every scope and in the shared notes `shared` finds for the same text
/// (asked only for a text), title hits first, then the newest, at most [`QUICK_HITS`]; an empty
/// or blank `query` answers the private notes changed last. Filter words (ADR 0025) narrow the
/// hits; filters without a text narrow the private notes changed last.
pub fn quick_search(
    service: &NotesService,
    query: &str,
    words: SearchWords<'_>,
    shared: impl FnOnce(&str) -> Vec<SharedHit>,
) -> Result<Vec<QuickHit>, ServiceError> {
    if validate_query(query)?.is_none() {
        return recent(service, None);
    }
    // The folders are listed only for an `in:` word (security review of ADR 0025).
    let projects: Vec<String> = if names_a_place(query) {
        service
            .store()
            .list_folders()?
            .into_iter()
            .filter_map(|info| info.path.as_deref().map(project_name))
            .collect()
    } else {
        Vec::new()
    };
    let categories = service
        .categories()
        .list()
        .into_iter()
        .map(|category| (category.id, category.name));
    let vocabulary = SearchVocabulary::new(words.language, words.color_names, projects)
        .with_categories(categories);
    let parsed = parse_search(query, &vocabulary);
    let filters = parsed.filters.as_ref();
    let Some(lower) = validate_query(&parsed.text)? else {
        return recent(service, filters);
    };
    let text = parsed.text.trim();
    // Numbered before the searches run, so a look that starts meanwhile replaces this one.
    let counter = service.quick_task_counter();
    let generation = counter.fetch_add(1, Ordering::Relaxed) + 1;
    let wants_tasks = filters.is_some_and(|filters| filters.has_tasks);
    let mut ranked: Vec<(bool, QuickHit)> = service
        .store()
        // `has:tasks` is decided where the search reads each note, before the hits are cut to
        // the store's limit, outside every lock; a newer look stops this one at its next file.
        .search_where(
            text,
            || counter.load(Ordering::Relaxed) != generation,
            |content| !wants_tasks || has_open_task(content),
        )?
        .into_iter()
        .map(|hit| {
            let in_title = hit.title.to_lowercase().contains(&lower);
            let from_image = hit.from_image;
            let mut row = row(
                service,
                hit.folder_key,
                hit.path.as_deref(),
                hit.id,
                hit.title,
                hit.excerpt,
                hit.updated_at,
            );
            row.from_image = from_image;
            (in_title, row)
        })
        .collect();
    ranked.extend(
        shared(text)
            .into_iter()
            .map(|hit| (hit.in_title, shared_row(hit))),
    );
    if counter.load(Ordering::Relaxed) != generation {
        // A newer look replaced this one; the window has dropped its answer already.
        return Ok(Vec::new());
    }
    ranked.retain(|(_, hit)| passes(service, filters, hit, wants_tasks));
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

/// The [`QUICK_HITS`] notes changed last that pass `filters`, newest first, each with the start
/// of its text. The titles and times come from the indexes and file times, color and place from
/// the metadata; only the notes shown are read. Everything is read as the search reads it,
/// outside every lock ([`crate::notes::NotesStore::recent_texts`]): a scope another program
/// holds locked (a sync) delays neither this list nor saving a note, and a file its index does
/// not know yet is not listed until the notes area adopts it.
fn recent(
    service: &NotesService,
    filters: Option<&SearchFilters>,
) -> Result<Vec<QuickHit>, ServiceError> {
    let marks = service.marks().with(Marks::clone);
    // The notes with an open task, found in one bounded read of the texts, only for `has:tasks`.
    let with_tasks = match filters {
        Some(filters) if filters.has_tasks => Some(
            service
                .scan_task_notes(None, service.quick_task_counter(), || {})?
                .found,
        ),
        _ => None,
    };
    // The archive's own filter lists it; any other list leaves it out (ADR 0032).
    let archive_only = filters.is_some_and(|filters| filters.archived);
    let keep = |note: &ListedNote| {
        let archived = marks.is_archived(&note.scope, &note.id);
        if archived != archive_only {
            return false;
        }
        let Some(filters) = filters else {
            return true;
        };
        let look = service.meta().get(&note.scope, &note.id);
        let project = note.path.as_deref().map(project_name);
        let categories = service.categories().of(&note.scope, &note.id);
        filters.matches(FilterRow {
            color: look.color,
            on_desktop: look.open,
            project: project.as_deref(),
            categories: &categories,
            pinned: marks.is_pinned(&note.scope, &note.id),
            archived,
            has_tasks: with_tasks
                .as_ref()
                .is_some_and(|found| found.contains(&(note.scope.clone(), note.id.clone()))),
        })
    };
    Ok(service
        .store()
        .recent_texts(MAX_LINK_TARGETS, QUICK_HITS, keep)?
        .into_iter()
        .map(|(note, text)| {
            row(
                service,
                note.scope,
                note.path.as_deref(),
                note.id,
                note.title,
                excerpt(&text, ""),
                note.updated_at,
            )
        })
        .collect())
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

    /// A search in English without own color names; `shared` answers any text.
    fn search(service: &NotesService, query: &str, shared: Vec<SharedHit>) -> Vec<QuickHit> {
        let names = BTreeMap::new();
        let words = SearchWords {
            language: Language::En,
            color_names: &names,
        };
        quick_search(service, query, words, |_| shared).unwrap()
    }

    fn project() -> PathBuf {
        PathBuf::from(if cfg!(windows) {
            r"C:\Projects\atlas-web"
        } else {
            "/projects/atlas-web"
        })
    }

    /// ADR 0051: a hit found in the text of an image says so.
    #[test]
    fn a_hit_from_an_image_is_marked() {
        let dir = TempDir::new("quick-search-image");
        let service = service(&dir);
        let general = NoteFolder::general();
        service
            .create_with_text(&general, "First", "", NoteColor::Mint)
            .unwrap();
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(4u32.to_be_bytes());
        png.extend(4u32.to_be_bytes());
        png.extend([8, 0, 0, 0, 0]);
        let data = data_encoding::BASE64.encode(&png);
        let address = crate::images::add(service.store(), &general, &data).unwrap();
        let name = crate::images::ImageName::parse(&address).unwrap();
        let texts = Arc::new(crate::image_text::ImageTextStore::open(dir.path()));
        texts.put(name.hash(), "marker-s2").unwrap();
        service.store().search_images(texts);
        service
            .create_with_text(&general, "Scan", &format!("![]({address})"), NoteColor::Sky)
            .unwrap();
        let hits = search(&service, "marker-s2", Vec::new());
        assert_eq!(hits.len(), 1);
        assert!(hits[0].from_image);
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
        let hits = search(&service, "MARKER-q7", Vec::new());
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
                "archived",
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

    /// ADR 0032: a search finds an archived note and marks it; the notes changed last, shown for
    /// an empty field, leave it out.
    #[test]
    fn an_archived_note_is_found_with_a_mark_and_not_among_the_recent() {
        let dir = TempDir::new("quick-search-archive");
        let service = service(&dir);
        let general = NoteFolder::general();
        let done = service
            .create_with_text(&general, "Done plan", "marker-z9 finished", NoteColor::Mint)
            .unwrap();
        service
            .create_with_text(&general, "Open plan", "marker-z9 going", NoteColor::Lemon)
            .unwrap();
        service.set_archived(&general, &done, true).unwrap();
        let hits = search(&service, "marker-z9", Vec::new());
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().any(|hit| hit.id == done && hit.archived));
        assert!(hits.iter().any(|hit| hit.id != done && !hit.archived));
        let recent = search(&service, "", Vec::new());
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].title, "Open plan");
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
            on_desktop: false,
            in_title,
        };
        let title_id = "00112233-4455-4677-8899-aabbccddeeff";
        let old_id = "00112233-4455-4677-8899-000000000001";
        let hits = search(
            &service,
            "marker-m3",
            vec![
                shared(old_id, "Old", false, 1),
                shared(title_id, "Marker-M3 shared", true, 1),
            ],
        );
        let ids: Vec<&str> = hits.iter().map(|hit| hit.id.as_str()).collect();
        assert_eq!(ids, [title_id, private_text.as_str(), old_id]);
        assert!(hits[0].shared && !hits[1].shared);
        assert_eq!(hits[0].project.as_deref(), Some("atlas-web"));
        assert_eq!(hits[0].color, NoteColor::Rose);
        assert!(!hits[0].on_desktop);
        // An empty field lists private notes only.
        assert!(search(&service, " ", vec![shared(old_id, "Old", true, 9)])
            .iter()
            .all(|hit| !hit.shared));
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
            let rows = search(&service, blank, Vec::new());
            assert_eq!(rows.len(), QUICK_HITS);
            assert_eq!(rows[0].id, ids[0]);
            assert_eq!(rows[0].excerpt, "fresh text");
            let times: Vec<_> = rows.iter().map(|row| row.updated_at).collect();
            let mut sorted = times.clone();
            sorted.sort_by(|a, b| b.cmp(a));
            assert_eq!(times, sorted);
        }
    }

    /// ADR 0025: filter words narrow the hits, only the text is searched for, also in the shared
    /// notes; filters alone narrow the notes changed last; an unknown filter is text.
    #[test]
    fn filter_words_narrow_the_hits() {
        let dir = TempDir::new("quick-search-filters");
        let service = service(&dir);
        let general = NoteFolder::general();
        let atlas = NoteFolder::at(project());
        let mint = service
            .create_with_text(&general, "Plan mint", "marker-f4", NoteColor::Mint)
            .unwrap();
        let sky = service
            .create_with_text(&atlas, "Plan sky", "marker-f4", NoteColor::Sky)
            .unwrap();
        service
            .set_open(&NotesService::key(&atlas, &sky).unwrap(), true)
            .unwrap();
        let shared_hit = SharedHit {
            folder_key: "0123456789abcdef0123456789abcdef".to_owned(),
            id: "00112233-4455-4677-8899-aabbccddeeff".to_owned(),
            title: "Shared".to_owned(),
            project: "atlas-web".to_owned(),
            excerpt: String::new(),
            updated_at: 1,
            color: NoteColor::Mint,
            on_desktop: false,
            in_title: false,
        };
        // A shared sticky note on the desktop passes `open:` as a private one does.
        let shared_desk = SharedHit {
            id: "00112233-4455-4677-8899-000000000002".to_owned(),
            title: "Shared desk".to_owned(),
            color: NoteColor::Lemon,
            on_desktop: true,
            ..shared_hit.clone()
        };
        let ids = |query: &str| -> Vec<String> {
            let mut asked = Vec::new();
            let names = BTreeMap::from([(NoteColor::Sky, "Work".to_owned())]);
            let words = SearchWords {
                language: Language::De,
                color_names: &names,
            };
            let hits = quick_search(&service, query, words, |text| {
                asked.push(text.to_owned());
                vec![shared_hit.clone(), shared_desk.clone()]
            })
            .unwrap();
            // Only a text is searched for, and without the filter words.
            assert!(
                asked.iter().all(|text| text == "marker-f4"),
                "{query}: {asked:?}"
            );
            hits.into_iter().map(|hit| hit.id).collect()
        };
        let shared_id = shared_hit.id.clone();
        let desk_id = shared_desk.id.clone();
        let mut both = ids("marker-f4 color:minze");
        both.sort();
        let mut expected = vec![mint.clone(), shared_id.clone()];
        expected.sort();
        assert_eq!(both, expected);
        assert_eq!(ids("color:work marker-f4"), [sky.as_str()]);
        assert_eq!(ids("marker-f4 in:privat"), [mint.as_str()]);
        let mut atlas_ids = ids("marker-f4 in:ATLAS");
        atlas_ids.sort();
        let mut expected = vec![sky.clone(), shared_id, desk_id.clone()];
        expected.sort();
        assert_eq!(atlas_ids, expected);
        let mut open_ids = ids("open: marker-f4");
        open_ids.sort();
        let mut expected = vec![sky.clone(), desk_id];
        expected.sort();
        assert_eq!(open_ids, expected);
        // Filters alone: the notes changed last that pass them, no shared ones.
        assert_eq!(ids("open:"), [sky.as_str()]);
        assert_eq!(ids("in:privat"), [mint]);
        // Unknown or incomplete: the whole text is searched for and finds nothing.
        let names = BTreeMap::new();
        let words = SearchWords {
            language: Language::En,
            color_names: &names,
        };
        let mut asked = Vec::new();
        let hits = quick_search(&service, "color:beige", words, |text| {
            asked.push(text.to_owned());
            Vec::new()
        })
        .unwrap();
        assert!(hits.is_empty());
        assert_eq!(asked, ["color:beige"]);
    }

    /// ADR 0025, addendum of 0.9.0: `category:`, `is:pinned`, `is:archived` and `has:tasks` in the
    /// quick search, with a text and alone; shared notes never pass them; no pin, category or
    /// task state reaches a row.
    #[test]
    fn the_filters_of_the_archive_the_pin_the_categories_and_the_tasks_narrow_the_hits() {
        let dir = TempDir::new("quick-search-more-filters");
        let service = service(&dir);
        let general = NoteFolder::general();
        let atlas = NoteFolder::at(project());
        let work = service.create_category("Work stuff", None).unwrap();
        let home = service.create_category("Home", None).unwrap();
        let task = service
            .create_with_text(
                &general,
                "Task note",
                "marker-g1\n- [ ] call",
                NoteColor::Mint,
            )
            .unwrap();
        let done = service
            .create_with_text(
                &general,
                "Done note",
                "marker-g1\n- [x] called",
                NoteColor::Mint,
            )
            .unwrap();
        let plain = service
            .create_with_text(&atlas, "Plain note", "marker-g1 nothing", NoteColor::Sky)
            .unwrap();
        let code = service
            .create_with_text(
                &general,
                "Code note",
                "marker-g1\n```\n- [ ] no\n```",
                NoteColor::Sky,
            )
            .unwrap();
        service
            .set_note_category(&general, &task, &work.id, true)
            .unwrap();
        service
            .set_note_category(&atlas, &plain, &home.id, true)
            .unwrap();
        service.set_pinned(&general, &done, true).unwrap();
        service.set_archived(&atlas, &plain, true).unwrap();
        service.set_archived(&general, &code, true).unwrap();
        let shared_hit = SharedHit {
            folder_key: "0123456789abcdef0123456789abcdef".to_owned(),
            id: "00112233-4455-4677-8899-aabbccddeeff".to_owned(),
            title: "Shared".to_owned(),
            project: "atlas-web".to_owned(),
            excerpt: String::new(),
            updated_at: 1,
            color: NoteColor::Mint,
            on_desktop: false,
            in_title: false,
        };
        let ids = |query: &str| -> Vec<String> {
            let mut found = search(&service, query, vec![shared_hit.clone()]);
            found.sort_by(|a, b| a.id.cmp(&b.id));
            found.into_iter().map(|hit| hit.id).collect()
        };
        let sorted = |mut list: Vec<&String>| -> Vec<String> {
            list.sort();
            list.into_iter().cloned().collect()
        };
        // With a text.
        assert_eq!(ids("marker-g1 category:WORK"), [task.as_str()]);
        assert_eq!(ids("marker-g1 category:ho"), [plain.as_str()]);
        assert_eq!(ids("marker-g1 is:pinned"), [done.as_str()]);
        assert_eq!(ids("marker-g1 is:archived"), sorted(vec![&plain, &code]));
        // The open task of "All open tasks": a ticked box or a box in code is none.
        assert_eq!(ids("marker-g1 has:tasks"), [task.as_str()]);
        assert_eq!(ids("marker-g1 has:tasks is:archived"), Vec::<String>::new());
        assert_eq!(
            ids("marker-g1 is:archived color:sky in:atlas"),
            [plain.as_str()]
        );
        // Without them an archived note is found all the same (ADR 0032), a shared one too.
        assert_eq!(ids("marker-g1").len(), 5);
        // Shared notes never pass a filter they do not have.
        for query in [
            "marker-g1 category:work",
            "marker-g1 is:pinned",
            "marker-g1 is:archived",
            "marker-g1 has:tasks",
        ] {
            assert!(!ids(query).contains(&shared_hit.id), "{query}");
        }
        // An unknown value is text: nothing is filtered, and no private note holds the whole text
        // (the fake shared search answers whatever is asked).
        for query in ["marker-g1 is:done", "marker-g1 category:nowhere"] {
            assert_eq!(ids(query), [shared_hit.id.as_str()], "{query}");
        }
        // Alone, the notes changed last: the archive only for `is:archived`.
        assert_eq!(ids("category:work"), [task.as_str()]);
        assert_eq!(ids("is:pinned"), [done.as_str()]);
        assert_eq!(ids("has:tasks"), [task.as_str()]);
        assert_eq!(ids("is:archived"), sorted(vec![&plain, &code]));
        assert_eq!(ids("is:archived has:tasks"), Vec::<String>::new());
        assert_eq!(ids("is:archived category:home"), [plain.as_str()]);
        assert_eq!(ids("has:tasks color:sky"), Vec::<String>::new());
        // A row says nothing about pin, categories or tasks.
        let json = serde_json::to_string(&search(&service, "category:work", Vec::new())).unwrap();
        assert!(
            !json.contains("pinned") && !json.contains("categories") && !json.contains(&work.id)
        );
    }

    /// `has:tasks` with a text reads the notes where the search reads them, outside every lock:
    /// a scope lock another program holds, a file the index does not know and many hits delay
    /// nothing, and the search leaves `folder.json` as it was.
    #[test]
    fn has_tasks_with_a_text_never_waits_for_a_scope_lock() {
        let dir = TempDir::new("quick-search-tasks-lock");
        let service = service(&dir);
        let general = NoteFolder::general();
        for n in 0..4 {
            service
                .create_with_text(
                    &general,
                    &format!("Hit {n}"),
                    &format!("marker-k5 {n}\n- [ ] todo"),
                    NoteColor::Mint,
                )
                .unwrap();
        }
        let scope = dir.path().join("notes").join(GENERAL_KEY);
        // A note the index does not know yet: reading it through the store would adopt it.
        std::fs::write(scope.join("Stray.md"), "marker-k5 stray\n- [ ] todo").unwrap();
        let index = std::fs::read(scope.join("folder.json")).unwrap();
        let _foreign = crate::fsio::take_lock(
            &scope.join(".lock"),
            std::time::Duration::from_millis(200),
            std::time::Duration::from_millis(5),
        )
        .unwrap();
        let started = std::time::Instant::now();
        let hits = search(&service, "marker-k5 has:tasks", Vec::new());
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
        assert!(hits.len() >= 4, "{}", hits.len());
        assert_eq!(std::fs::read(scope.join("folder.json")).unwrap(), index);
    }

    /// An empty field, and filters without a text, read the notes changed last as the search
    /// reads them, outside every lock: a scope lock another program holds (a sync) delays
    /// nothing, a file the index does not know is neither shown nor adopted, and `folder.json`
    /// stays as it was. The rows come from the index as it was last written.
    #[test]
    fn the_notes_changed_last_never_wait_for_a_scope_lock() {
        let dir = TempDir::new("quick-search-recent-lock");
        let service = service(&dir);
        let general = NoteFolder::general();
        let atlas = NoteFolder::at(project());
        let mut known = Vec::new();
        for n in 0..3 {
            known.push(
                service
                    .create_with_text(
                        &general,
                        &format!("Known {n}"),
                        &format!("known text {n}"),
                        NoteColor::Mint,
                    )
                    .unwrap(),
            );
        }
        known.push(
            service
                .create_with_text(&atlas, "Project note", "project text", NoteColor::Sky)
                .unwrap(),
        );
        let notes = dir.path().join("notes");
        let scopes = [
            notes.join(GENERAL_KEY),
            notes.join(crate::notes::folder_key(&atlas).unwrap()),
        ];
        let mut indexes = Vec::new();
        let mut held = Vec::new();
        for scope in &scopes {
            // A note the index does not know yet: reading the scope through the store would
            // adopt it, and saving that needs the scope lock.
            std::fs::write(scope.join("Stray.md"), "stray text").unwrap();
            indexes.push(std::fs::read(scope.join("folder.json")).unwrap());
            held.push(
                crate::fsio::take_lock(
                    &scope.join(".lock"),
                    std::time::Duration::from_millis(200),
                    std::time::Duration::from_millis(5),
                )
                .unwrap(),
            );
        }
        for query in ["", "   ", "color:mint", "in:atlas"] {
            let started = std::time::Instant::now();
            let rows = search(&service, query, Vec::new());
            assert!(
                started.elapsed() < std::time::Duration::from_millis(500),
                "{query:?}: {:?}",
                started.elapsed()
            );
            assert!(!rows.is_empty(), "{query:?}");
            assert!(
                rows.iter().all(|row| known.contains(&row.id)),
                "{query:?}: {rows:?}"
            );
            assert!(rows.iter().all(|row| !row.excerpt.contains("stray")));
        }
        let all = search(&service, "", Vec::new());
        assert_eq!(all.len(), known.len());
        assert!(all.iter().any(|row| row.excerpt == "project text"));
        for (scope, index) in scopes.iter().zip(&indexes) {
            assert_eq!(&std::fs::read(scope.join("folder.json")).unwrap(), index);
        }
        drop(held);
    }

    /// The task rule decides before the hits are cut to the store's limit: a note with an open
    /// task is found however many other notes hold the text.
    #[test]
    fn has_tasks_finds_a_note_behind_the_first_hits() {
        let dir = TempDir::new("quick-search-tasks-behind");
        let service = service(&dir);
        let general = NoteFolder::general();
        for n in 0..(crate::notes::MAX_SEARCH_RESULTS + 5) {
            service
                .create_with_text(
                    &general,
                    &format!("Plain {n}"),
                    "marker-j8",
                    NoteColor::Mint,
                )
                .unwrap();
            // Newest notes lead among equal ranks, so the one with a task comes last.
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        let old = service
            .create_with_text(&general, "Old", "marker-j8\n- [ ] todo", NoteColor::Mint)
            .unwrap();
        // Make it the oldest of all hits.
        let file = dir.path().join("notes").join(GENERAL_KEY).join("Old.md");
        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(past)
            .unwrap();
        let ids: Vec<String> = search(&service, "marker-j8 has:tasks", Vec::new())
            .into_iter()
            .map(|hit| hit.id)
            .collect();
        assert_eq!(ids, [old]);
    }

    /// A measurement, not a check: `cargo test --release -- --ignored measure_has_tasks` prints
    /// what 5000 notes cost with and without `has:tasks` (ADR 0025).
    #[test]
    #[ignore = "a measurement for the ADR, run by hand in a release build"]
    fn measure_has_tasks_over_5000_notes() {
        let dir = TempDir::new("quick-search-measure");
        let service = service(&dir);
        let general = NoteFolder::general();
        let notes: Vec<(String, String)> = (0..5000)
            .map(|n| {
                let task = if n % 2 == 0 {
                    "- [ ] todo\n"
                } else {
                    "- [x] done\n"
                };
                (
                    format!("Note {n}"),
                    format!("marker-m9 {n}\n{task}{}", "filler text ".repeat(150)),
                )
            })
            .collect();
        service.create_imported(&general, &notes).unwrap();
        for query in [
            "marker-m9",
            "marker-m9 has:tasks",
            "marker-m9",
            "marker-m9 has:tasks",
        ] {
            let started = std::time::Instant::now();
            let hits = search(&service, query, Vec::new());
            eprintln!("{query:22} {:?} {} hits", started.elapsed(), hits.len());
        }
    }

    /// `has:tasks` reads texts: a newer look stops an older one at its next note.
    #[test]
    fn a_newer_task_look_stops_the_older_one() {
        let dir = TempDir::new("quick-search-task-cancel");
        let service = service(&dir);
        let general = NoteFolder::general();
        service
            .create_with_text(
                &general,
                "Task note",
                "marker-h2\n- [ ] call",
                NoteColor::Mint,
            )
            .unwrap();
        let names = BTreeMap::new();
        let words = SearchWords {
            language: Language::En,
            color_names: &names,
        };
        // The first look's shared search starts the second look, which replaces it.
        let hits = quick_search(&service, "marker-h2 has:tasks", words, |_| {
            service
                .quick_task_counter()
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Vec::new()
        })
        .unwrap();
        assert!(hits.is_empty());
        assert_eq!(search(&service, "marker-h2 has:tasks", Vec::new()).len(), 1);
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
