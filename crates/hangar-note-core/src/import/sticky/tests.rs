use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rusqlite::{params, Connection};

use super::*;
use crate::categories::CategoryStore;
use crate::meta::{MetaStore, MetaWrites};
use crate::notes::NotesStore;
use crate::test_support::TempDir;

fn service(dir: &TempDir) -> NotesService {
    let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
    let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
    let categories = CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
    let (marks, templates) = crate::test_support::own_stores(dir.path());
    NotesService::new(store, meta, categories, marks, templates)
}

fn never() -> AtomicBool {
    AtomicBool::new(false)
}

const FULL_NOTE: &str = "CREATE TABLE Note (Id TEXT PRIMARY KEY, Text TEXT, Theme TEXT, \
    CreatedAt BIGINT, UpdatedAt BIGINT, DeletedAt BIGINT, Type TEXT, ParentId TEXT, IsOpen INT)";
const MEDIA: &str = "CREATE TABLE Media (Id TEXT PRIMARY KEY, ParentId TEXT, Data BLOB)";

/// Ticks of 2026-01-01 and a little after, as Sticky Notes stores times.
const TICKS: i64 = 639_028_000_000_000_000;

/// A Sticky Notes database in WAL mode with its auto-checkpoint off. The returned connection
/// must stay open: closing the last one would checkpoint the log into the database file and
/// delete it, but the real file is read while Sticky Notes still holds the log.
fn database(dir: &Path, schema: &[&str]) -> (PathBuf, Connection) {
    fs::create_dir_all(dir).unwrap();
    let path = dir.join("plum.sqlite");
    let conn = Connection::open(&path).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    for sql in schema {
        conn.execute(sql, []).unwrap();
    }
    (path, conn)
}

fn insert(conn: &Connection, id: &str, text: &str, theme: &str, order: i64, deleted: Option<i64>) {
    conn.execute(
        "INSERT INTO Note (Id, Text, Theme, CreatedAt, UpdatedAt, DeletedAt) \
         VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
        params![id, text, theme, TICKS + order, deleted],
    )
    .unwrap();
}

fn line(guid: &str, text: &str) -> String {
    format!("\\id={guid} {text}")
}

const G1: &str = "11111111-2222-3333-4444-555555555555";
const G2: &str = "66666666-7777-8888-9999-aaaaaaaaaaaa";

/// A database with every case the import has to handle: prefixed lines, CRLF, umlauts and emoji, a
/// deleted note, an empty one, one with an image, an unknown theme and a repeated text.
fn rich(conn: &Connection) {
    insert(
        conn,
        "n1",
        &format!(
            "{}\r\n{}",
            line(G1, "Café naïve façade 🎉"),
            line(G2, "Bread\u{7}")
        ),
        "Green",
        1,
        None,
    );
    insert(
        conn,
        "n2",
        &line(G1, "Deleted note"),
        "Yellow",
        2,
        Some(TICKS),
    );
    insert(conn, "n3", &line(G1, "  "), "Yellow", 3, None);
    insert(conn, "n4", &line(G1, "With image"), "Blue", 4, None);
    insert(conn, "n5", &line(G1, "Odd theme"), "Mauve", 5, None);
    insert(
        conn,
        "n6",
        &format!(
            "{}\n{}",
            line(G1, "Café naïve façade 🎉"),
            line(G2, "Bread")
        ),
        "Pink",
        6,
        None,
    );
    insert(
        conn,
        "N7",
        "\\id=not-a-guid keeps its marker",
        "Charcoal",
        7,
        None,
    );
    conn.execute(
        "INSERT INTO Media (Id, ParentId, Data) VALUES ('m1', 'N4', x'00')",
        [],
    )
    .unwrap();
}

/// Name, size and modification time of everything in `dir` and the bytes of its files.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, std::time::SystemTime)> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let modified = entry.metadata().unwrap().modified().unwrap();
            (entry.path(), (fs::read(entry.path()).unwrap(), modified))
        })
        .collect()
}

fn titles(service: &NotesService, folder: &NoteFolder) -> Vec<String> {
    let mut titles: Vec<String> = service
        .store()
        .list_notes(folder)
        .unwrap()
        .into_iter()
        .map(|note| note.title)
        .collect();
    titles.sort();
    titles
}

fn note_of(service: &NotesService, folder: &NoteFolder, title: &str) -> (String, NoteColor) {
    let note = service
        .store()
        .list_notes(folder)
        .unwrap()
        .into_iter()
        .find(|note| note.title == title)
        .unwrap();
    let text = service.store().read_note(folder, &note.id).unwrap();
    (text, service.look(folder, &note.id).unwrap().color)
}

fn leftovers(scratch: &Path) -> usize {
    fs::read_dir(scratch).map_or(0, Iterator::count)
}

#[test]
fn markers_line_breaks_and_control_characters_are_handled_as_plain_text() {
    let raw = format!(
        "{}\r\n\r\n{}\r\\id=short stays\t\u{0}x\u{1b}",
        line(G1, "Café 🎉"),
        line(G2, "")
    );
    let shaped = shape_text(&raw);
    assert_eq!(shaped.text, "Café 🎉\n\n\n\\id=short stays\tx");
    assert!(shaped.cleaned);
    // Only a full marker at the start of a line goes, with one space after it.
    let shaped = shape_text(&format!("{}  two", line(G1, "")));
    assert_eq!(shaped.text, "  two");
    assert!(!shaped.cleaned);
    assert_eq!(shape_text("a \\id=x b").text, "a \\id=x b");
    // Blank lines at the start and white space at the end are dropped.
    assert_eq!(shape_text("\n \nfirst\nsecond \n\n").text, "first\nsecond");
    assert_eq!(shape_text("").text, "");
}

#[test]
fn themes_map_to_the_nearest_color_and_unknown_ones_to_the_default() {
    assert_eq!(color_of("Yellow"), NoteColor::Lemon);
    assert_eq!(color_of("green"), NoteColor::Mint);
    assert_eq!(color_of("PINK"), NoteColor::Rose);
    assert_eq!(color_of("Purple"), NoteColor::Lilac);
    assert_eq!(color_of("Blue"), NoteColor::Sky);
    assert_eq!(color_of("Gray"), NoteColor::Slate);
    assert_eq!(color_of("Charcoal"), NoteColor::Slate);
    assert_eq!(color_of("Mauve"), NoteColor::default());
    assert_eq!(color_of(""), NoteColor::default());
}

#[test]
fn the_preview_reads_log_only_data_counts_and_touches_no_original() {
    let dir = TempDir::new("sticky-preview");
    let source = dir.path().join("package");
    let (db, conn) = database(&source, &[FULL_NOTE, MEDIA]);
    rich(&conn);
    // The data is in the log only: the database file alone has no table yet.
    assert!(fs::metadata(wal_of(&db)).unwrap().len() > 0);
    let alone = dir.path().join("alone");
    fs::create_dir_all(&alone).unwrap();
    fs::copy(&db, alone.join("plum.sqlite")).unwrap();
    assert!(Connection::open(alone.join("plum.sqlite"))
        .unwrap()
        .prepare("SELECT 1 FROM Note")
        .is_err());
    let before = snapshot(&source);
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let found = preview(&service, &NoteFolder::general(), &db, &scratch, &never()).unwrap();
    assert_eq!((found.notes, found.duplicates), (4, 1));
    assert_eq!(
        found.sticky,
        Some(StickyCounts {
            deleted: 1,
            with_images: 1,
            cleaned: 1,
        })
    );
    let problems: Vec<(&str, SkipReason)> = found
        .problems
        .iter()
        .map(|problem| (problem.path.as_str(), problem.reason))
        .collect();
    assert_eq!(problems, [("#2", SkipReason::Empty)]);
    assert!(titles(&service, &NoteFolder::general()).is_empty());
    // Bytes, times and the folder's entries are as they were: no `-shm` or `-wal` was made.
    assert_eq!(snapshot(&source), before);
    assert_eq!(leftovers(&scratch), 0);
    drop(conn);
}

#[test]
fn a_run_makes_plain_notes_with_their_colors_and_removes_the_copy() {
    let dir = TempDir::new("sticky-run");
    let source = dir.path().join("package");
    let (db, conn) = database(&source, &[FULL_NOTE, MEDIA]);
    rich(&conn);
    let before = snapshot(&source);
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let folder = NoteFolder::general();
    let mut steps = Vec::new();
    let outcome = run(&service, &folder, &db, &scratch, &never(), &mut |step| {
        steps.push(step);
    })
    .unwrap();
    assert_eq!(
        (outcome.created, outcome.total, outcome.duplicates),
        (4, 4, 1)
    );
    assert!(!outcome.cancelled);
    assert_eq!(steps.last().copied(), Some(Progress { done: 4, total: 4 }));
    assert_eq!(
        titles(&service, &folder),
        [
            "Café naïve façade 🎉",
            "Odd theme",
            "With image",
            "\\id=not-a-guid keeps its marker"
        ]
    );
    assert_eq!(
        note_of(&service, &folder, "Café naïve façade 🎉"),
        ("Café naïve façade 🎉\nBread".to_owned(), NoteColor::Mint)
    );
    assert_eq!(note_of(&service, &folder, "With image").1, NoteColor::Sky);
    assert_eq!(note_of(&service, &folder, "Odd theme").1, NoteColor::Lemon);
    assert_eq!(
        note_of(&service, &folder, "\\id=not-a-guid keeps its marker").1,
        NoteColor::Slate
    );
    assert_eq!(snapshot(&source), before);
    assert_eq!(leftovers(&scratch), 0);
    // A second run adds nothing new.
    let again = run(&service, &folder, &db, &scratch, &never(), &mut |_| {}).unwrap();
    assert_eq!((again.created, again.duplicates), (0, 5));
    drop(conn);
}

#[test]
fn colors_are_saved_for_every_batch() {
    let dir = TempDir::new("sticky-batches");
    let (db, conn) = database(&dir.path().join("package"), &[FULL_NOTE]);
    for (index, theme) in ["Green", "Blue", "Pink", "Purple", "Gray"]
        .iter()
        .enumerate()
    {
        insert(
            &conn,
            &format!("n{index}"),
            &line(G1, &format!("Note {index}")),
            theme,
            index as i64,
            None,
        );
    }
    let service = service(&dir);
    let folder = NoteFolder::general();
    let limits = Limits {
        batch: 2,
        pause: std::time::Duration::ZERO,
        ..Limits::default()
    };
    let scratch = dir.path().join("scratch");
    let outcome = run_within(
        &service,
        &folder,
        &db,
        &scratch,
        &limits,
        &never(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(outcome.created, 5);
    let colors: Vec<NoteColor> = (0..5)
        .map(|index| note_of(&service, &folder, &format!("Note {index}")).1)
        .collect();
    assert_eq!(
        colors,
        [
            NoteColor::Mint,
            NoteColor::Sky,
            NoteColor::Rose,
            NoteColor::Lilac,
            NoteColor::Slate
        ]
    );
    drop(conn);
}

#[test]
fn a_database_without_the_optional_columns_still_imports() {
    let dir = TempDir::new("sticky-minimal");
    let (db, conn) = database(
        &dir.path().join("package"),
        &["CREATE TABLE Note (Id TEXT PRIMARY KEY, Text TEXT)"],
    );
    conn.execute("INSERT INTO Note VALUES ('a', ?1)", [line(G1, "Plain")])
        .unwrap();
    conn.execute("INSERT INTO Note VALUES ('b', NULL)", [])
        .unwrap();
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let found = preview(&service, &NoteFolder::general(), &db, &scratch, &never()).unwrap();
    assert_eq!(found.notes, 1);
    assert_eq!(found.sticky, Some(StickyCounts::default()));
    assert_eq!(found.problems.len(), 1);
    assert_eq!(found.problems[0].reason, SkipReason::Empty);
    drop(conn);
}

#[test]
fn a_missing_required_column_or_table_is_unsupported_and_leaves_no_copy() {
    let dir = TempDir::new("sticky-unsupported");
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    for (name, schema) in [
        (
            "no-text",
            "CREATE TABLE Note (Id TEXT PRIMARY KEY, Theme TEXT)",
        ),
        ("no-id", "CREATE TABLE Note (Text TEXT)"),
        ("no-note", "CREATE TABLE Other (Id TEXT)"),
    ] {
        let (db, conn) = database(&dir.path().join(name), &[schema]);
        let error = preview(&service, &NoteFolder::general(), &db, &scratch, &never()).unwrap_err();
        assert_eq!(error.code(), "unsupported", "{name}");
        assert_eq!(leftovers(&scratch), 0, "{name}");
        drop(conn);
    }
}

#[test]
fn a_file_that_is_no_database_or_is_missing_gets_its_own_code() {
    let dir = TempDir::new("sticky-notadb");
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let fake = dir.path().join("plum.sqlite");
    fs::write(
        &fake,
        b"this is just a text file, not a database at all, but long enough",
    )
    .unwrap();
    let error = preview(&service, &NoteFolder::general(), &fake, &scratch, &never()).unwrap_err();
    assert_eq!(error.code(), "unsupported");
    assert_eq!(leftovers(&scratch), 0);
    let missing = dir.path().join("gone.sqlite");
    let error = preview(
        &service,
        &NoteFolder::general(),
        &missing,
        &scratch,
        &never(),
    )
    .unwrap_err();
    assert_eq!(error.code(), "sticky-not-found");
    let relative = Path::new("plum.sqlite");
    let error = preview(
        &service,
        &NoteFolder::general(),
        relative,
        &scratch,
        &never(),
    )
    .unwrap_err();
    assert_eq!(error.code(), "not-local");
    let folder = dir.path().join("a-folder");
    fs::create_dir_all(&folder).unwrap();
    let error = preview(
        &service,
        &NoteFolder::general(),
        &folder,
        &scratch,
        &never(),
    )
    .unwrap_err();
    assert_eq!(error.code(), "sticky-unreadable");
}

#[test]
fn a_database_that_was_checkpointed_without_a_log_reads_too() {
    let dir = TempDir::new("sticky-nolog");
    let (db, conn) = database(&dir.path().join("package"), &[FULL_NOTE]);
    insert(&conn, "a", &line(G1, "Checkpointed"), "Yellow", 1, None);
    drop(conn);
    assert!(!wal_of(&db).exists());
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let found = preview(&service, &NoteFolder::general(), &db, &scratch, &never()).unwrap();
    assert_eq!(found.notes, 1);
}

#[test]
fn cancelling_removes_the_copy_and_makes_nothing() {
    let dir = TempDir::new("sticky-cancel");
    let (db, conn) = database(&dir.path().join("package"), &[FULL_NOTE]);
    insert(&conn, "a", &line(G1, "A"), "Yellow", 1, None);
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let cancel = AtomicBool::new(true);
    let error = preview(&service, &NoteFolder::general(), &db, &scratch, &cancel).unwrap_err();
    assert_eq!(error.code(), "cancelled");
    assert_eq!(leftovers(&scratch), 0);
    let outcome = run(
        &service,
        &NoteFolder::general(),
        &db,
        &scratch,
        &cancel,
        &mut |_| {},
    )
    .unwrap();
    assert!(outcome.cancelled);
    assert_eq!(outcome.created, 0);
    assert_eq!(leftovers(&scratch), 0);
    assert!(titles(&service, &NoteFolder::general()).is_empty());
    drop(conn);
}

#[test]
fn a_run_stopped_between_batches_keeps_what_was_made() {
    let dir = TempDir::new("sticky-stop");
    let (db, conn) = database(&dir.path().join("package"), &[FULL_NOTE]);
    for index in 0..4 {
        insert(
            &conn,
            &format!("n{index}"),
            &line(G1, &format!("N{index}")),
            "Yellow",
            index,
            None,
        );
    }
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let cancel = AtomicBool::new(false);
    let limits = Limits {
        batch: 1,
        pause: std::time::Duration::ZERO,
        ..Limits::default()
    };
    let outcome = run_within(
        &service,
        &NoteFolder::general(),
        &db,
        &scratch,
        &limits,
        &cancel,
        &mut |step| {
            if step.done == 2 {
                cancel.store(true, Ordering::Relaxed);
            }
        },
    )
    .unwrap();
    assert!(outcome.cancelled);
    assert_eq!((outcome.created, outcome.total), (2, 4));
    assert_eq!(leftovers(&scratch), 0);
    drop(conn);
}

#[test]
fn a_crashed_runs_copy_is_removed_before_the_next_one() {
    let dir = TempDir::new("sticky-stale");
    let (db, conn) = database(&dir.path().join("package"), &[FULL_NOTE]);
    insert(&conn, "a", &line(G1, "A"), "Yellow", 1, None);
    let scratch = dir.path().join("scratch");
    let stale = scratch.join(format!("{SCRATCH_PREFIX}left-over"));
    fs::create_dir_all(&stale).unwrap();
    fs::write(stale.join("plum.sqlite"), b"old").unwrap();
    fs::create_dir_all(scratch.join("unrelated")).unwrap();
    let service = service(&dir);
    preview(&service, &NoteFolder::general(), &db, &scratch, &never()).unwrap();
    assert!(!stale.exists());
    assert!(scratch.join("unrelated").exists());
    drop(conn);
}

#[test]
fn limits_cut_the_database_and_say_so() {
    let dir = TempDir::new("sticky-limits");
    let (db, conn) = database(&dir.path().join("package"), &[FULL_NOTE]);
    for index in 0..4 {
        insert(
            &conn,
            &format!("n{index}"),
            &line(G1, &format!("N{index}")),
            "Yellow",
            index,
            None,
        );
    }
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let limits = Limits {
        files: 3,
        ..Limits::default()
    };
    let found = preview_within(
        &service,
        &NoteFolder::general(),
        &db,
        &scratch,
        &limits,
        &never(),
    )
    .unwrap();
    assert_eq!(found.notes, 3);
    assert!(found.cut);
    let limits = Limits {
        bytes: 5,
        ..Limits::default()
    };
    let found = preview_within(
        &service,
        &NoteFolder::general(),
        &db,
        &scratch,
        &limits,
        &never(),
    )
    .unwrap();
    assert!(found.cut);
    drop(conn);
}

#[test]
fn a_note_over_a_megabyte_is_named_and_not_made() {
    let dir = TempDir::new("sticky-large");
    let (db, conn) = database(&dir.path().join("package"), &[FULL_NOTE]);
    insert(
        &conn,
        "big",
        &format!("Big\n{}", "x".repeat(MAX_NOTE_BYTES + 1)),
        "Yellow",
        1,
        None,
    );
    insert(&conn, "ok", "Small", "Yellow", 2, None);
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let found = preview(&service, &NoteFolder::general(), &db, &scratch, &never()).unwrap();
    assert_eq!(found.notes, 1);
    assert_eq!(found.problems[0].reason, SkipReason::TooLarge);
    drop(conn);
}

#[test]
fn read_only_notes_refuse_the_import_before_the_database_is_copied() {
    let dir = TempDir::new("sticky-readonly");
    let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(false)));
    let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Deferred);
    let categories = CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Deferred);
    let (marks, templates) = crate::test_support::own_stores(dir.path());
    let service = NotesService::new(store, meta, categories, marks, templates);
    let scratch = dir.path().join("scratch");
    let missing = dir.path().join("plum.sqlite");
    let error = preview(
        &service,
        &NoteFolder::general(),
        &missing,
        &scratch,
        &never(),
    )
    .unwrap_err();
    assert_eq!(error.code(), "read-only");
    assert!(!scratch.exists());
}

#[test]
fn a_note_table_that_is_a_view_is_unsupported_at_once_and_leaves_no_copy() {
    let dir = TempDir::new("sticky-view");
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    for (name, schema) in [
        (
            "recursive",
            "CREATE VIEW Note AS WITH RECURSIVE c(Id, Text) AS \
             (SELECT 'a', 'b' UNION ALL SELECT Id, Text FROM c) SELECT Id, Text FROM c",
        ),
        ("plain", "CREATE VIEW Note AS SELECT 'a' AS Id, 'b' AS Text"),
    ] {
        let (db, conn) = database(&dir.path().join(name), &[schema]);
        let started = Instant::now();
        let error = preview(&service, &NoteFolder::general(), &db, &scratch, &never()).unwrap_err();
        assert_eq!(error.code(), "unsupported", "{name}");
        assert!(started.elapsed() < Duration::from_secs(10), "{name}");
        assert_eq!(leftovers(&scratch), 0, "{name}");
        drop(conn);
    }
}

#[test]
fn a_media_table_that_is_a_view_counts_as_absent() {
    let dir = TempDir::new("sticky-media-view");
    let (db, conn) = database(
        &dir.path().join("package"),
        &[
            FULL_NOTE,
            "CREATE VIEW Media AS WITH RECURSIVE c(ParentId) AS \
             (SELECT 'a' UNION ALL SELECT ParentId FROM c) SELECT ParentId FROM c",
        ],
    );
    insert(&conn, "a", &line(G1, "With a view"), "Yellow", 1, None);
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let started = Instant::now();
    let found = preview(&service, &NoteFolder::general(), &db, &scratch, &never()).unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(found.notes, 1);
    assert_eq!(found.sticky.map(|counts| counts.with_images), Some(0));
    assert_eq!(leftovers(&scratch), 0);
    drop(conn);
}

#[test]
fn a_virtual_table_is_no_note_table() {
    let dir = TempDir::new("sticky-virtual");
    let (db, conn) = database(
        &dir.path().join("package"),
        &["CREATE VIRTUAL TABLE Note USING fts5(Id, Text)"],
    );
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let error = preview(&service, &NoteFolder::general(), &db, &scratch, &never()).unwrap_err();
    assert_eq!(error.code(), "unsupported");
    assert_eq!(leftovers(&scratch), 0);
    drop(conn);
}

#[test]
fn a_virtual_table_with_disguised_sql_is_still_no_note_table() {
    let dir = TempDir::new("sticky-virtual-disguised");
    let (db, conn) = database(
        &dir.path().join("package"),
        &["CREATE VIRTUAL TABLE Note USING fts5(Id, Text)"],
    );
    conn.pragma_update(None, "writable_schema", "ON").unwrap();
    conn.execute(
        "UPDATE sqlite_master SET sql = 'CREATE /*x*/ VIRTUAL TABLE Note USING fts5(Id, Text)' \
         WHERE name = 'Note'",
        [],
    )
    .unwrap();
    conn.pragma_update(None, "writable_schema", "OFF").unwrap();
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let error = preview(&service, &NoteFolder::general(), &db, &scratch, &never()).unwrap_err();
    assert_eq!(error.code(), "unsupported");
    assert_eq!(leftovers(&scratch), 0);
    drop(conn);
}

#[test]
fn a_panicking_read_does_not_leave_the_guard_hanging() {
    let conn = Connection::open_in_memory().unwrap();
    let stopped = never();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = guarded::<()>(&conn, &stopped, Duration::from_secs(600), || {
            panic!("work failed")
        });
    }));
    assert!(outcome.is_err());
}

const ENDLESS: &str = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) \
                       SELECT count(*) FROM c";

#[test]
fn a_query_that_runs_too_long_or_is_cancelled_is_interrupted() {
    let conn = Connection::open_in_memory().unwrap();
    let never_stopped = never();
    let started = Instant::now();
    let result = guarded(&conn, &never_stopped, Duration::from_millis(200), || {
        conn.query_row(ENDLESS, [], |row| row.get::<_, i64>(0))
            .map_err(|error| database_error(&error))
    });
    assert!(matches!(result, Err(ImportError::StickyUnreadable)));
    assert!(started.elapsed() < Duration::from_secs(10));
    let stopped = AtomicBool::new(true);
    let started = Instant::now();
    let result = guarded(&conn, &stopped, Duration::from_secs(600), || {
        conn.query_row(ENDLESS, [], |row| row.get::<_, i64>(0))
            .map_err(|error| database_error(&error))
    });
    assert!(result.is_err());
    assert!(started.elapsed() < Duration::from_secs(10));
    // A quick query is left alone, and the guard ends with it.
    let result = guarded(&conn, &never_stopped, Duration::from_secs(600), || Ok(7));
    assert_eq!(result.unwrap(), 7);
}

#[test]
fn the_copys_engine_is_hardened() {
    let conn = Connection::open_in_memory().unwrap();
    harden(&conn).unwrap();
    assert_eq!(conn.limit(Limit::SQLITE_LIMIT_ATTACHED).unwrap(), 0);
    assert_eq!(
        conn.limit(Limit::SQLITE_LIMIT_LENGTH).unwrap(),
        MAX_VALUE_BYTES
    );
    assert!(conn
        .execute("ATTACH DATABASE ':memory:' AS other", [])
        .is_err());
    let trusted: i64 = conn
        .query_row("PRAGMA trusted_schema", [], |row| row.get(0))
        .unwrap();
    assert_eq!(trusted, 0);
}

#[test]
fn problems_are_numbered_in_order_not_as_text() {
    let dir = TempDir::new("sticky-order");
    let (db, conn) = database(&dir.path().join("package"), &[FULL_NOTE]);
    for index in 1..=12 {
        let text = if index == 5 || index == 12 {
            " ".to_owned()
        } else {
            format!("Note {index}")
        };
        insert(
            &conn,
            &format!("n{index}"),
            &line(G1, &text),
            "Yellow",
            index,
            None,
        );
    }
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let found = preview(&service, &NoteFolder::general(), &db, &scratch, &never()).unwrap();
    let paths: Vec<&str> = found
        .problems
        .iter()
        .map(|problem| problem.path.as_str())
        .collect();
    assert_eq!(paths, ["#5", "#12"]);
    drop(conn);
}

#[test]
fn a_log_that_is_cloud_storage_is_never_read() {
    let dir = TempDir::new("sticky-cloud-log");
    let (db, conn) = database(&dir.path().join("package"), &[FULL_NOTE]);
    insert(&conn, "a", &line(G1, "A"), "Yellow", 1, None);
    let wal = wal_of(&db);
    if !cfg!(windows) {
        return;
    }
    let marked = std::process::Command::new("attrib")
        .arg("+o")
        .arg(&wal)
        .status()
        .is_ok_and(|status| status.success());
    assert!(marked, "attrib +o failed");
    let service = service(&dir);
    let scratch = dir.path().join("scratch");
    let error = preview(&service, &NoteFolder::general(), &db, &scratch, &never()).unwrap_err();
    assert_eq!(error.code(), "not-downloaded");
    assert_eq!(leftovers(&scratch), 0);
    let _ = std::process::Command::new("attrib")
        .arg("-o")
        .arg(&wal)
        .status();
    drop(conn);
}
