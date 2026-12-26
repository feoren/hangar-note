use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::*;
use crate::categories::CategoryStore;
use crate::meta::{MetaStore, MetaWrites};
use crate::notes::NotesStore;
use crate::test_support::{make_dir_link, TempDir};

fn service_with(dir: &TempDir, store: NotesStore) -> NotesService {
    let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
    let categories = CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
    let (marks, templates) = crate::test_support::own_stores(dir.path());
    NotesService::new(store, meta, categories, marks, templates)
}

fn never() -> AtomicBool {
    AtomicBool::new(false)
}

fn service(dir: &TempDir) -> NotesService {
    let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
    service_with(dir, store)
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// Every file below `root` with its bytes and modification time: the source must look exactly
/// the same after an import.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, (Vec<u8>, std::time::SystemTime)> {
    let mut found = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            let meta = entry.metadata().unwrap();
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                found.insert(
                    entry.path(),
                    (fs::read(entry.path()).unwrap(), meta.modified().unwrap()),
                );
            }
        }
    }
    found
}

/// A small vault: front matter, headings, a subfolder, Obsidian links, an image, a hidden folder.
fn vault(root: &Path) {
    write(
        &root.join("Kickoff.md"),
        b"---\ntitle: Kickoff meeting\ntags: [work]\n---\n\nSee [[ideas|my ideas]].\r\n",
    );
    write(
        &root.join("Projects/ideas.md"),
        b"\xEF\xBB\xBF# Ideas\n- back to [[Kickoff#Agenda]]\n![[board.png]]\n",
    );
    write(&root.join("Projects/board.png"), b"png");
    write(&root.join("plain.markdown"), b"Just text");
    write(&root.join("Latin.md"), b"Gr\xFC\xDFe");
    write(&root.join(".obsidian/app.md"), b"settings");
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

fn text_of(service: &NotesService, folder: &NoteFolder, title: &str) -> String {
    let note = service
        .store()
        .list_notes(folder)
        .unwrap()
        .into_iter()
        .find(|note| note.title == title)
        .unwrap();
    service.store().read_note(folder, &note.id).unwrap()
}

#[test]
fn the_preview_counts_what_an_import_would_do_and_writes_nothing() {
    let dir = TempDir::new("import-preview");
    let root = dir.path().join("vault");
    vault(&root);
    let before = snapshot(&root);
    let service = service(&dir);
    let preview = preview(&service, &NoteFolder::general(), &root, &never()).unwrap();
    assert_eq!(preview.notes, 3);
    assert_eq!(preview.duplicates, 0);
    assert_eq!(preview.other_files, 1);
    assert!(!preview.cut);
    assert_eq!(
        preview.hints,
        Hints {
            converted_links: 2,
            trimmed_links: 2,
            kept_links: 0,
            embeds: 1,
            cleared_front_matter: 1,
        }
    );
    assert_eq!(
        preview.problems,
        [Problem {
            path: "Latin.md".to_owned(),
            reason: SkipReason::NotUtf8,
        }]
    );
    assert_eq!(preview.problem_count, 1);
    assert!(titles(&service, &NoteFolder::general()).is_empty());
    assert_eq!(snapshot(&root), before);
}

#[test]
fn a_run_makes_the_notes_and_leaves_the_folder_as_it_was() {
    let dir = TempDir::new("import-run");
    let root = dir.path().join("vault");
    vault(&root);
    let before = snapshot(&root);
    let service = service(&dir);
    let folder = NoteFolder::general();
    let mut steps = Vec::new();
    let outcome = run(
        &service,
        &folder,
        &root,
        &AtomicBool::new(false),
        &mut |step| steps.push(step),
    )
    .unwrap();
    assert_eq!(outcome.created, 3);
    assert_eq!(outcome.total, 3);
    assert!(!outcome.cancelled);
    assert_eq!(outcome.problem_count, 1);
    assert_eq!(
        steps.iter().map(|step| step.done).collect::<Vec<_>>(),
        [0, 3]
    );
    assert_eq!(
        titles(&service, &folder),
        ["Ideas", "Kickoff meeting", "plain"]
    );
    assert_eq!(
        text_of(&service, &folder, "Kickoff meeting"),
        "See [[Ideas]].\n"
    );
    assert_eq!(
        text_of(&service, &folder, "Ideas"),
        "# Ideas\n- back to [[Kickoff meeting]]\n![[board.png]]\n"
    );
    assert_eq!(snapshot(&root), before);
}

#[test]
fn a_second_import_of_the_same_folder_makes_nothing_twice() {
    let dir = TempDir::new("import-again");
    let root = dir.path().join("vault");
    vault(&root);
    let service = service(&dir);
    let folder = NoteFolder::general();
    let never = AtomicBool::new(false);
    run(&service, &folder, &root, &never, &mut |_| {}).unwrap();
    // One file changed meanwhile: only that one comes again.
    write(&root.join("plain.markdown"), b"Just text, longer now");
    let preview = preview(&service, &folder, &root, &never).unwrap();
    assert_eq!((preview.notes, preview.duplicates), (1, 2));
    let outcome = run(&service, &folder, &root, &never, &mut |_| {}).unwrap();
    assert_eq!((outcome.created, outcome.duplicates), (1, 2));
    assert_eq!(
        titles(&service, &folder),
        ["Ideas", "Kickoff meeting", "plain", "plain"]
    );
}

#[test]
fn imports_into_a_project_too() {
    let dir = TempDir::new("import-project");
    let root = dir.path().join("vault");
    write(&root.join("a.md"), b"# A\ntext");
    let project = dir.path().join("Shop");
    fs::create_dir_all(&project).unwrap();
    let service = service(&dir);
    let folder = NoteFolder::at(&project);
    let outcome = run(
        &service,
        &folder,
        &root,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(outcome.created, 1);
    assert_eq!(titles(&service, &folder), ["A"]);
    assert!(titles(&service, &NoteFolder::general()).is_empty());
}

#[test]
fn cancelling_keeps_what_was_made_and_says_so() {
    let dir = TempDir::new("import-cancel");
    let root = dir.path().join("vault");
    for name in ["a", "b", "c", "d"] {
        write(&root.join(format!("{name}.md")), name.as_bytes());
    }
    let service = service(&dir);
    let folder = NoteFolder::general();
    let cancel = AtomicBool::new(false);
    let limits = Limits {
        batch: 1,
        ..Limits::default()
    };
    let outcome = run_within(&service, &folder, &root, &limits, &cancel, &mut |step| {
        if step.done == 2 {
            cancel.store(true, Ordering::Relaxed);
        }
    })
    .unwrap();
    assert!(outcome.cancelled);
    assert_eq!((outcome.created, outcome.total), (2, 4));
    assert_eq!(titles(&service, &folder), ["a", "b"]);
}

#[test]
fn a_full_scope_ends_the_run_and_names_every_note_not_made() {
    let dir = TempDir::new("import-full");
    let root = dir.path().join("vault");
    for name in ["a", "b", "c", "d"] {
        write(&root.join(format!("{name}.md")), name.as_bytes());
    }
    let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)))
        .with_max_notes(2);
    let service = service_with(&dir, store);
    let folder = NoteFolder::general();
    let outcome = run(
        &service,
        &folder,
        &root,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(outcome.created, 2);
    assert_eq!(
        outcome
            .problems
            .iter()
            .map(|problem| (problem.path.as_str(), problem.reason))
            .collect::<Vec<_>>(),
        [
            ("c.md", SkipReason::ScopeFull),
            ("d.md", SkipReason::ScopeFull)
        ]
    );
}

#[test]
fn read_only_notes_refuse_an_import_before_the_folder_is_read() {
    let dir = TempDir::new("import-read-only");
    let root = dir.path().join("vault");
    write(&root.join("a.md"), b"a");
    let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(false)));
    let service = service_with(&dir, store);
    let error = preview(&service, &NoteFolder::general(), &root, &never()).unwrap_err();
    assert_eq!(error.code(), crate::notes::READ_ONLY_CODE);
}

#[test]
fn only_a_plain_local_folder_apart_from_the_notes_may_be_imported() {
    let dir = TempDir::new("import-source");
    let notes = dir.path().join("notes");
    fs::create_dir_all(notes.join("general")).unwrap();
    let root = dir.path().join("vault");
    write(&root.join("a.md"), b"a");
    assert!(check_source(&root, &notes).is_ok());
    let code = |path: &Path| check_source(path, &notes).unwrap_err().code();
    assert_eq!(code(Path::new("relative")), "not-local");
    if cfg!(windows) {
        // Refused by its text: the share is never reached.
        assert_eq!(code(Path::new(r"\\server\share\vault")), "not-local");
        assert_eq!(code(Path::new(r"\\?\UNC\server\share\vault")), "not-local");
    }
    assert_eq!(code(&root.join("a.md")), "not-a-folder");
    assert_eq!(code(&dir.path().join("gone")), "not-a-folder");
    assert_eq!(code(&notes), "notes-folder");
    assert_eq!(code(&notes.join("general")), "notes-folder");
    assert_eq!(code(dir.path()), "notes-folder");
    let linked = dir.path().join("linked");
    if make_dir_link(&root, &linked) {
        assert_eq!(code(&linked), "not-a-folder");
    }
}

#[test]
fn the_window_gets_a_bounded_list_of_problems() {
    let dir = TempDir::new("import-many-problems");
    let root = dir.path().join("vault");
    for index in 0..(MAX_LISTED_PROBLEMS + 5) {
        write(&root.join(format!("{index:04}.md")), b"\xFF");
    }
    let service = service(&dir);
    let preview = preview(&service, &NoteFolder::general(), &root, &never()).unwrap();
    assert_eq!(preview.problems.len(), MAX_LISTED_PROBLEMS);
    assert_eq!(preview.problem_count, MAX_LISTED_PROBLEMS + 5);
    assert_eq!(preview.problems[0].path, "0000.md");
}

#[test]
fn limits_reached_while_reading_mark_the_preview_as_cut() {
    let dir = TempDir::new("import-cut");
    let root = dir.path().join("vault");
    for name in ["a", "b", "c"] {
        write(&root.join(format!("{name}.md")), name.as_bytes());
    }
    let service = service(&dir);
    let limits = Limits {
        files: 2,
        ..Limits::default()
    };
    let preview =
        preview_within(&service, &NoteFolder::general(), &root, &limits, &never()).unwrap();
    assert!(preview.cut);
    assert_eq!(preview.notes, 2);
    assert_eq!(preview.problems[0].reason, SkipReason::OverLimit);
}

#[test]
fn progress_reaches_the_window_a_few_times_a_second_and_always_at_the_end() {
    let mut gate = ProgressGate::new(Duration::from_millis(200));
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let step = |done: usize| Progress { done, total: 10 };
    assert!(gate.admit(at(0), step(0)));
    assert!(!gate.admit(at(50), step(1)));
    assert!(!gate.admit(at(199), step(2)));
    assert!(gate.admit(at(200), step(3)));
    assert!(!gate.admit(at(250), step(4)));
    assert!(gate.admit(at(260), step(10)));
}

/// How long a large import takes through the store, one note after the other. Run by hand with
/// `cargo test --release -- --ignored import_timing --nocapture`.
#[test]
#[ignore = "measurement, run by hand"]
fn import_timing() {
    let dir = TempDir::new("import-timing");
    let root = dir.path().join("vault");
    let count: usize = std::env::var("IMPORT_TIMING_NOTES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1000);
    for index in 0..count {
        write(
            &root.join(format!("note-{index:04}.md")),
            format!("# Note {index}\n{}", "Some text of a note.\n".repeat(40)).as_bytes(),
        );
    }
    let service = service(&dir);
    let started = Instant::now();
    let outcome = run(
        &service,
        &NoteFolder::general(),
        &root,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    println!(
        "imported {} notes in {:?}",
        outcome.created,
        started.elapsed()
    );
}

#[test]
fn batches_hold_a_few_notes_and_a_few_megabytes_at_most() {
    let item = |bytes: usize| Item {
        shown: String::new(),
        title: "t".to_owned(),
        text: "x".repeat(bytes),
    };
    let sizes = |all: Vec<Vec<Item>>| all.iter().map(Vec::len).collect::<Vec<_>>();
    assert_eq!(
        sizes(batches((0..70).map(|_| item(1)).collect(), 32)),
        [32, 32, 6]
    );
    let big = crate::notes::MAX_NOTE_BYTES;
    assert_eq!(
        sizes(batches((0..9).map(|_| item(big)).collect(), 32)),
        [4, 4, 1]
    );
    assert!(batches(Vec::new(), 32).is_empty());
}

/// The store's batch never writes over a file that is there: a note of the same name gets the
/// next free one, and the existing note keeps its text.
#[test]
fn a_batch_takes_free_file_names_and_keeps_existing_notes() {
    let dir = TempDir::new("import-names");
    let service = service(&dir);
    let folder = NoteFolder::general();
    let first = service.store().create_note(&folder, "Plan").unwrap();
    service.store().write_note(&folder, &first, "mine").unwrap();
    let results = service
        .create_imported(
            &folder,
            &[
                ("Plan".to_owned(), "imported".to_owned()),
                ("\u{200B}".to_owned(), "no title".to_owned()),
            ],
        )
        .unwrap();
    let id = results[0].as_ref().unwrap();
    assert!(results[1].is_err());
    assert_eq!(service.store().read_note(&folder, &first).unwrap(), "mine");
    assert_eq!(service.store().read_note(&folder, id).unwrap(), "imported");
    let file = service.store().note_path(&folder, id).unwrap();
    assert_eq!(file.file_name().unwrap(), "Plan (2).md");
}

#[test]
fn a_cancelled_preview_stops_and_a_cancelled_reading_makes_nothing() {
    let dir = TempDir::new("import-cancel-read");
    let root = dir.path().join("vault");
    vault(&root);
    let service = service(&dir);
    let folder = NoteFolder::general();
    let cancel = AtomicBool::new(true);
    let error = preview(&service, &folder, &root, &cancel).unwrap_err();
    assert_eq!(error.code(), "cancelled");
    let outcome = run(&service, &folder, &root, &cancel, &mut |_| {}).unwrap();
    assert!(outcome.cancelled);
    assert_eq!((outcome.created, outcome.total), (0, 0));
    assert!(titles(&service, &folder).is_empty());
}

#[test]
fn notes_the_index_could_not_take_are_named_in_the_preview() {
    let dir = TempDir::new("import-index-room");
    let root = dir.path().join("vault");
    for name in ["a", "b", "c"] {
        write(&root.join(format!("{name}.md")), name.as_bytes());
    }
    let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)))
        .with_max_index_bytes(2 * NotesStore::new_entry_bytes("a") + 64);
    let service = service_with(&dir, store);
    let preview = preview(&service, &NoteFolder::general(), &root, &never()).unwrap();
    assert_eq!(preview.notes, 2);
    assert_eq!(
        preview.problems,
        [Problem {
            path: "c.md".to_owned(),
            reason: SkipReason::ScopeFull,
        }]
    );
}

#[test]
fn the_folder_name_is_shown_without_invisible_characters() {
    assert_eq!(
        shown_folder_name(Path::new("/x/Va\u{202E}ult\u{200B}")),
        "Vault"
    );
}

#[cfg(windows)]
#[test]
fn a_placeholder_of_cloud_storage_is_named_and_never_read() {
    let dir = TempDir::new("import-offline");
    let root = dir.path().join("vault");
    write(&root.join("kept.md"), b"kept");
    let offline = root.join("remote.md");
    write(&offline, b"remote");
    // The offline attribute is one a placeholder carries; `attrib +o` sets it on a plain file
    // without any cloud storage involved.
    let marked = std::process::Command::new("attrib")
        .arg("+o")
        .arg(&offline)
        .status()
        .is_ok_and(|status| status.success());
    if !marked {
        return;
    }
    let service = service(&dir);
    let preview = preview(&service, &NoteFolder::general(), &root, &never()).unwrap();
    let _ = std::process::Command::new("attrib")
        .arg("-o")
        .arg(&offline)
        .status();
    assert_eq!(preview.notes, 1);
    assert_eq!(
        preview.problems,
        [Problem {
            path: "remote.md".to_owned(),
            reason: SkipReason::NotDownloaded,
        }]
    );
}

#[test]
fn files_attached_to_exported_notes_do_not_become_notes() {
    let dir = TempDir::new("import-attached");
    let root = dir.path().join("vault");
    let hash = "0123456789abcdef".repeat(2);
    write(&root.join("note.md"), b"a note");
    write(&root.join(format!("files/{hash}/readme.md")), b"attached");
    write(&root.join("files/mine/own.md"), b"the person's own folder");
    let service = service(&dir);
    let preview = preview(&service, &NoteFolder::general(), &root, &never()).unwrap();
    assert_eq!(preview.notes, 2);
    assert_eq!(preview.other_files, 1);
}
