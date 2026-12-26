use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::*;
use crate::categories::CategoryStore;
use crate::locked::steps::with_hook;
use crate::locked::LockedError;
use crate::meta::{MetaStore, MetaWrites, NoteColor};
use crate::notes::NotesStore;
use crate::reminders::{self, Scanner, StateStore, STATE_FILE};
use crate::service::MAX_BULK_NOTES;
use crate::test_support::TempDir;

fn service(dir: &TempDir) -> NotesService {
    let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
    let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
    let categories = CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
    let (marks, templates) = crate::test_support::own_stores(dir.path());
    NotesService::new(store, meta, categories, marks, templates)
}

fn general() -> NoteFolder {
    NoteFolder::general()
}

fn note(service: &NotesService, title: &str, text: &str) -> String {
    service
        .create_with_text(&general(), title, text, NoteColor::Mint)
        .unwrap()
}

/// Title and text of every listed note of General.
fn listed(service: &NotesService) -> Vec<(String, String)> {
    let mut notes: Vec<(String, String)> = service
        .store()
        .list_notes(&general())
        .unwrap()
        .into_iter()
        .map(|note| {
            let text = service.store().read_note(&general(), &note.id).unwrap();
            (note.title, text)
        })
        .collect();
    notes.sort();
    notes
}

fn all_text(service: &NotesService) -> String {
    listed(service)
        .into_iter()
        .map(|(_, text)| text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn version(service: &NotesService, id: &str) -> String {
    service.open_note(&general(), id).unwrap().version
}

/// How the run stops at one step: with an error, or as a crash does.
#[derive(Clone, Copy, PartialEq)]
enum Stop {
    Error,
    Crash,
}

/// Runs `work`, stopped at its `at`th step; answers whether there was such a step.
fn stopped_at(at: usize, how: Stop, work: impl FnOnce()) -> bool {
    let seen = Rc::new(Cell::new(0));
    let hit = Rc::new(Cell::new(false));
    let (count, reached) = (Rc::clone(&seen), Rc::clone(&hit));
    let _ = catch_unwind(AssertUnwindSafe(|| {
        with_hook(
            move |name, _| {
                if !name.starts_with("split")
                    && !name.starts_with("merge")
                    && !name.starts_with("undo")
                {
                    return Ok(());
                }
                count.set(count.get() + 1);
                if count.get() != at {
                    return Ok(());
                }
                reached.set(true);
                match how {
                    Stop::Error => Err(LockedError::Changed),
                    Stop::Crash => panic!("crash at {name}"),
                }
            },
            work,
        );
    }));
    hit.get()
}

const SOURCE: &str = "Intro\n\n## Trip\npack the bags\nbook a train\n\nOutro\n";
const WORDS: [&str; 5] = ["Intro", "## Trip", "pack the bags", "book a train", "Outro"];

fn split(service: &NotesService, id: &str) -> Result<Split, ServiceError> {
    service.split_note(
        &general(),
        id,
        &version(service, id),
        "Intro\n\n",
        "## Trip\npack the bags\nbook a train",
        "\n\nOutro\n",
        "Trip",
        "Untitled",
    )
}

#[test]
fn a_split_moves_the_part_into_its_own_note_and_leaves_a_link() {
    let dir = TempDir::new("split");
    let service = service(&dir);
    let id = note(&service, "Plans", SOURCE);
    let made = split(&service, &id).unwrap();
    assert_eq!(made.title, "Trip");
    assert_eq!(
        listed(&service),
        [
            (
                "Plans".to_owned(),
                "Intro\n\n[[Trip]]\n\nOutro\n".to_owned()
            ),
            (
                "Trip".to_owned(),
                "## Trip\npack the bags\nbook a train\n".to_owned()
            ),
        ]
    );
    assert_eq!(
        service.open_note(&general(), &made.id).unwrap().color,
        NoteColor::Mint
    );
}

#[test]
fn a_split_takes_a_free_title_and_keeps_brackets_out_of_the_link() {
    let dir = TempDir::new("split-title");
    let service = service(&dir);
    note(&service, "Trip", "other");
    let id = note(&service, "Plans", "a [b]\nrest");
    let made = service
        .split_note(
            &general(),
            &id,
            &version(&service, &id),
            "",
            "a [b]",
            "\nrest",
            "Trip",
            "x",
        )
        .unwrap();
    assert_eq!(made.title, "Trip 2");
    let blank = note(&service, "More", "[]\nrest");
    let made = service
        .split_note(
            &general(),
            &blank,
            &version(&service, &blank),
            "",
            "[]",
            "\nrest",
            "[]",
            "Part",
        )
        .unwrap();
    assert_eq!(made.title, "Part");
}

#[test]
fn a_split_of_a_changed_note_or_of_other_text_writes_nothing() {
    let dir = TempDir::new("split-changed");
    let service = service(&dir);
    let id = note(&service, "Plans", SOURCE);
    let old = version(&service, &id);
    service
        .store()
        .write_note(&general(), &id, "Hangar wrote")
        .unwrap();
    for (expected, before) in [(old.clone(), "Intro\n\n"), (version(&service, &id), "")] {
        let failed = service.split_note(
            &general(),
            &id,
            &expected,
            before,
            "## Trip",
            "",
            "Trip",
            "x",
        );
        assert_eq!(failed.unwrap_err().code(), NotesError::Changed.code());
    }
    assert_eq!(
        listed(&service),
        [("Plans".to_owned(), "Hangar wrote".to_owned())]
    );
}

#[test]
fn a_split_stopped_at_any_step_never_loses_a_line() {
    for how in [Stop::Error, Stop::Crash] {
        let mut steps = 0;
        for at in 1.. {
            let dir = TempDir::new("split-stop");
            let first = service(&dir);
            let id = note(&first, "Plans", SOURCE);
            let hit = stopped_at(at, how, || {
                let _ = split(&first, &id);
            });
            // What the next start finds.
            let after = service(&dir);
            let text = all_text(&after);
            for words in WORDS {
                assert!(text.contains(words), "step {at}: {words} in {text}");
            }
            if !hit {
                break;
            }
            steps += 1;
        }
        assert_eq!(steps, 2);
    }
}

#[test]
fn hangar_saving_the_source_during_a_split_keeps_its_text() {
    let dir = TempDir::new("split-race");
    let service = Arc::new(service(&dir));
    let id = note(&service, "Plans", SOURCE);
    let (other, source) = (Arc::clone(&service), id.clone());
    let result = with_hook(
        move |name, _| {
            if name == "split-link" {
                let newer = format!("{SOURCE}from Hangar\n");
                other
                    .store()
                    .write_note(&general(), &source, &newer)
                    .unwrap();
            }
            Ok(())
        },
        || split(&service, &id),
    );
    assert_eq!(result.unwrap_err().code(), NotesError::Changed.code());
    // The copy went again, the newer text stands.
    assert_eq!(
        listed(&service),
        [("Plans".to_owned(), format!("{SOURCE}from Hangar\n"))]
    );
}

#[test]
fn undo_takes_a_split_back() {
    let dir = TempDir::new("split-undo");
    let service = service(&dir);
    let id = note(&service, "Plans", "one\r\ntwo\r\n");
    let made = service
        .split_note(
            &general(),
            &id,
            &version(&service, &id),
            "",
            "one",
            "\ntwo\n",
            "one",
            "x",
        )
        .unwrap();
    assert_eq!(service.undo_restructure(made.undo).unwrap(), 0);
    assert_eq!(
        listed(&service),
        [("Plans".to_owned(), "one\r\ntwo\r\n".to_owned())]
    );
    // Once only.
    assert!(service.undo_restructure(made.undo).is_err());
}

#[test]
fn undo_writes_nothing_over_words_typed_since() {
    let dir = TempDir::new("split-undo-typed");
    let service = service(&dir);
    for typed_in_new in [false, true] {
        let id = note(&service, "Plans", SOURCE);
        let made = split(&service, &id).unwrap();
        let target = if typed_in_new { &made.id } else { &id };
        service
            .store()
            .write_note(&general(), target, "typed since")
            .unwrap();
        let before = listed(&service);
        let failed = service.undo_restructure(made.undo).unwrap_err();
        assert_eq!(failed.code(), NotesError::Changed.code());
        assert_eq!(listed(&service), before);
    }
}

#[test]
fn an_undo_of_a_split_stopped_at_any_step_keeps_every_line_and_can_be_asked_again() {
    for how in [Stop::Error, Stop::Crash] {
        for at in 1.. {
            let dir = TempDir::new("split-undo-stop");
            let service = service(&dir);
            let id = note(&service, "Plans", SOURCE);
            let made = split(&service, &id).unwrap();
            let hit = stopped_at(at, how, || {
                let _ = service.undo_restructure(made.undo);
            });
            let text = all_text(&service);
            for words in WORDS {
                assert!(text.contains(words), "step {at}: {words} in {text}");
            }
            if !hit {
                break;
            }
            service.undo_restructure(made.undo).unwrap();
            assert_eq!(listed(&service), [("Plans".to_owned(), SOURCE.to_owned())]);
        }
    }
}

/// Two sources and a third note that links to one of them.
fn three(service: &NotesService) -> (Vec<MergeSource>, String) {
    let first = note(service, "Shop", "Shop\nmilk\n```\ncode");
    let second = note(service, "Food", "bread, see [[Shop]]\n");
    let other = note(service, "Week", "[[shop]] and [[Food]]");
    let sources = [first, second]
        .into_iter()
        .map(|id| MergeSource {
            folder: general(),
            id,
        })
        .collect();
    (sources, other)
}

const MERGED: &str = "## Shop\n\nmilk\n```\ncode\n```\n\n## Food\n\nbread, see [[Groceries]]\n";

#[test]
fn a_merge_keeps_the_order_and_titles_and_takes_the_links_along() {
    let dir = TempDir::new("merge");
    let service = service(&dir);
    let (sources, other) = three(&service);
    service
        .set_pinned(&general(), &sources[1].id, true)
        .unwrap();
    let made = service.merge_notes(&sources, "Groceries", "x").unwrap();
    assert_eq!((made.trashed, made.kept, made.skipped), (2, 0, 0));
    assert_eq!(
        listed(&service),
        [
            ("Groceries".to_owned(), MERGED.to_owned()),
            (
                "Week".to_owned(),
                "[[Groceries]] and [[Groceries]]".to_owned()
            ),
        ]
    );
    let key = NotesService::key(&general(), &made.id).unwrap();
    assert!(service.marks().refresh().is_pinned(&key.scope, &key.id));
    assert_eq!(service.list_trash(&general()).unwrap().len(), 2);
    service.undo_restructure(made.undo).unwrap();
    assert_eq!(
        listed(&service),
        [
            ("Food".to_owned(), "bread, see [[Shop]]\n".to_owned()),
            ("Shop".to_owned(), "Shop\nmilk\n```\ncode".to_owned()),
            ("Week".to_owned(), "[[shop]] and [[Food]]".to_owned()),
        ]
    );
    assert_eq!(
        service.store().read_note(&general(), &other).unwrap(),
        "[[shop]] and [[Food]]"
    );
}

#[test]
fn a_merge_stopped_at_any_step_never_loses_a_line_and_its_undo_neither() {
    let words = ["milk", "code", "bread, see"];
    let check = |service: &NotesService, at: usize| {
        let text = all_text(service);
        for each in words {
            assert!(text.contains(each), "step {at}: {each} in {text}");
        }
    };
    for how in [Stop::Error, Stop::Crash] {
        let mut steps = 0;
        for at in 1.. {
            let dir = TempDir::new("merge-stop");
            let first = service(&dir);
            let (sources, _) = three(&first);
            let hit = stopped_at(at, how, || {
                let _ = first.merge_notes(&sources, "Groceries", "x");
            });
            check(&service(&dir), at);
            if !hit {
                break;
            }
            steps += 1;
        }
        // The new note, the two sources, the one with links.
        assert_eq!(steps, 4);
        let mut steps = 0;
        for at in 1.. {
            let dir = TempDir::new("merge-undo-stop");
            let service = service(&dir);
            let (sources, _) = three(&service);
            let made = service.merge_notes(&sources, "Groceries", "x").unwrap();
            let hit = stopped_at(at, how, || {
                let _ = service.undo_restructure(made.undo);
            });
            check(&service, at);
            if !hit {
                break;
            }
            steps += 1;
            service.undo_restructure(made.undo).unwrap();
            assert_eq!(listed(&service).len(), 3, "step {at}");
        }
        assert_eq!(steps, 4);
    }
}

#[test]
fn a_source_saved_by_hangar_during_a_merge_stays() {
    let dir = TempDir::new("merge-race");
    let service = Arc::new(service(&dir));
    let (sources, _) = three(&service);
    let (other, second) = (Arc::clone(&service), sources[1].id.clone());
    let changed = RefCell::new(false);
    let made = with_hook(
        move |name, _| {
            if name == "merge-trash" && !changed.replace(true) {
                other
                    .store()
                    .write_note(&general(), &second, "from Hangar")
                    .unwrap();
            }
            Ok(())
        },
        || service.merge_notes(&sources, "Groceries", "x"),
    )
    .unwrap();
    assert_eq!((made.trashed, made.kept), (1, 1));
    assert!(listed(&service).contains(&("Food".to_owned(), "from Hangar".to_owned())));
}

#[test]
fn undo_of_a_merge_writes_nothing_once_the_merged_note_was_changed() {
    let dir = TempDir::new("merge-undo-typed");
    let service = service(&dir);
    let (sources, _) = three(&service);
    let made = service.merge_notes(&sources, "Groceries", "x").unwrap();
    service
        .store()
        .write_note(&general(), &made.id, "typed since")
        .unwrap();
    let before = listed(&service);
    let failed = service.undo_restructure(made.undo).unwrap_err();
    assert_eq!(failed.code(), NotesError::Changed.code());
    assert_eq!(listed(&service), before);
}

#[test]
fn a_merge_refuses_a_sticky_note_a_single_note_and_pictures_of_another_project() {
    let dir = TempDir::new("merge-refused");
    let service = service(&dir);
    let (sources, _) = three(&service);
    assert!(service.merge_notes(&sources[..1], "t", "x").is_err());
    let twice = [sources[0].clone(), sources[0].clone()];
    assert!(service.merge_notes(&twice, "t", "x").is_err());

    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let folder = NoteFolder::at(&project);
    let picture = format!("![](assets/{}.png)", "a".repeat(64));
    let id = service
        .create_with_text(&folder, "Far", &picture, NoteColor::Mint)
        .unwrap();
    let mixed = [sources[0].clone(), MergeSource { folder, id }];
    let failed = service.merge_notes(&mixed, "t", "x").unwrap_err();
    assert_eq!(failed.code(), LEAVES_FILES_CODE);

    let key = NotesService::key(&general(), &sources[0].id).unwrap();
    service.set_open(&key, true).unwrap();
    let failed = service.merge_notes(&sources, "t", "x").unwrap_err();
    assert_eq!(failed.code(), ServiceError::OnDesktop.code());
    assert_eq!(listed(&service).len(), 3);
}

fn reminding(dir: &TempDir, service: &NotesService) -> Arc<StateStore> {
    let store = Arc::new(StateStore::open(
        &dir.path().join(STATE_FILE),
        MetaWrites::Allowed,
    ));
    service.follow_reminders(Arc::clone(&store));
    store
}

/// What would be shown now of the notes as they are.
fn shown(service: &NotesService, store: &StateStore, now: u64) -> Vec<String> {
    let found = Scanner::default().scan(service).unwrap().found;
    reminders::claim(store, found, now)
        .unwrap()
        .into_iter()
        .map(|reminder| reminder.key)
        .collect()
}

fn put_off(service: &NotesService, store: &StateStore, now: u64) {
    for reminder in Scanner::default().scan(service).unwrap().found {
        reminders::snooze(store, &reminder.key, now).unwrap();
    }
}

const TASKS: &str = "Intro\n\n## Trip\n- [ ] book @2026-01-02 09:00\n\nOutro\n";

#[test]
fn a_task_put_off_stays_put_off_through_a_split_and_its_undo() {
    let dir = TempDir::new("split-later");
    let service = service(&dir);
    let store = reminding(&dir, &service);
    let id = note(&service, "Plans", TASKS);
    put_off(&service, &store, 1_000);
    let made = service
        .split_note(
            &general(),
            &id,
            &version(&service, &id),
            "Intro\n\n",
            "## Trip\n- [ ] book @2026-01-02 09:00",
            "\n\nOutro\n",
            "Trip",
            "x",
        )
        .unwrap();
    assert!(shown(&service, &store, 2_000).is_empty());
    let due = 1_000 + reminders::SNOOZE_MS;
    assert_eq!(shown(&service, &store, due).len(), 1);
    put_off(&service, &store, due);
    service.undo_restructure(made.undo).unwrap();
    assert!(shown(&service, &store, due + 1_000).is_empty());
    assert_eq!(shown(&service, &store, due + reminders::SNOOZE_MS).len(), 1);
}

#[test]
fn a_task_put_off_stays_put_off_through_a_merge_and_its_undo() {
    let dir = TempDir::new("merge-later");
    let service = service(&dir);
    let store = reminding(&dir, &service);
    let first = note(&service, "One", "- [ ] call [[Two]] @2026-01-02 09:00\n");
    let second = note(&service, "Two", "- [ ] pay @2026-01-03 09:00\n");
    put_off(&service, &store, 1_000);
    let sources = [first, second].map(|id| MergeSource {
        folder: general(),
        id,
    });
    let made = service.merge_notes(&sources, "Both", "x").unwrap();
    assert!(shown(&service, &store, 2_000).is_empty());
    let due = 1_000 + reminders::SNOOZE_MS;
    assert_eq!(shown(&service, &store, due).len(), 2);
    put_off(&service, &store, due);
    service.undo_restructure(made.undo).unwrap();
    assert!(shown(&service, &store, due + 1_000).is_empty());
}

#[test]
fn only_a_heading_that_says_the_title_goes_from_a_merged_part() {
    for (text, expected) in [
        ("#einkauf\nmilk\n", "## Einkauf\n\n#einkauf\nmilk\n"),
        ("# Einkauf\nmilk\n", "## Einkauf\n\nmilk\n"),
        ("### einkauf ###\nmilk\n", "## Einkauf\n\nmilk\n"),
        ("Einkauf\n=====\nmilk\n", "## Einkauf\n\nmilk\n"),
        ("Einkauf\n---\n\nmilk\n", "## Einkauf\n\nmilk\n"),
        ("Einkauf\n- milk\n", "## Einkauf\n\n- milk\n"),
    ] {
        assert_eq!(section("Einkauf", text), expected, "{text:?}");
    }
}

#[test]
fn three_backticks_around_words_in_a_line_open_no_code_block() {
    assert_eq!(
        section("T", "```npm i```\nnext\n"),
        "## T\n\n```npm i```\nnext\n"
    );
    assert_eq!(section("T", "~~~ a`b\nx\n"), "## T\n\n~~~ a`b\nx\n~~~\n");
}

#[test]
fn the_new_note_of_a_split_keeps_the_categories() {
    let dir = TempDir::new("split-category");
    let service = service(&dir);
    let id = note(&service, "Plans", SOURCE);
    let category = service.create_category("Work", None).unwrap();
    service
        .set_note_category(&general(), &id, &category.id, true)
        .unwrap();
    let made = split(&service, &id).unwrap();
    assert_eq!(service.categories().of("general", &made.id), [category.id]);
}

#[test]
fn undo_of_a_merge_keeps_the_new_note_when_a_source_came_back_otherwise() {
    let dir = TempDir::new("merge-other-version");
    let service = service(&dir);
    let (sources, _) = three(&service);
    let made = service.merge_notes(&sources, "Groceries", "x").unwrap();
    // The source is there again under its ID, deleted once more with other words.
    let id = service.restore(&general(), &sources[0].id).unwrap();
    service
        .store()
        .write_note(&general(), &id, "other words")
        .unwrap();
    service.delete(&general(), &id).unwrap();
    service.restore(&general(), &id).unwrap();
    let failed = service.undo_restructure(made.undo).unwrap_err();
    assert_eq!(failed.code(), NotesError::Changed.code());
    assert!(listed(&service)
        .iter()
        .any(|(title, text)| title == "Groceries" && text.contains("milk")));
}

#[test]
fn undo_of_a_merge_brings_nothing_back_beside_a_changed_source() {
    let dir = TempDir::new("merge-half-undo");
    let service = service(&dir);
    let (sources, _) = three(&service);
    let made = service.merge_notes(&sources, "Groceries", "x").unwrap();
    let last = &sources[sources.len() - 1].id;
    let id = service.restore(&general(), last).unwrap();
    service
        .store()
        .write_note(&general(), &id, "other words")
        .unwrap();
    let before = listed(&service);
    let failed = service.undo_restructure(made.undo).unwrap_err();
    assert_eq!(failed.code(), NotesError::Changed.code());
    assert_eq!(listed(&service), before);
}

#[test]
fn locking_a_note_drops_every_text_an_undo_kept_of_it() {
    let dir = TempDir::new("restructure-locked");
    let service = service(&dir);
    let id = note(&service, "Plans", SOURCE);
    let other = note(&service, "Other", "more\n");
    let split_made = split(&service, &id).unwrap();
    let source = |id: &str| MergeSource {
        folder: general(),
        id: id.to_owned(),
    };
    let merged = service
        .merge_notes(&[source(&split_made.id), source(&other)], "Both", "x")
        .unwrap();
    // The step of the split names neither note of the merge, but holds the text of one.
    let key = NotesService::key(&general(), &merged.id).unwrap();
    service.forget_locked(&key).unwrap();
    assert!(lock(&service.receipts).kept.is_empty());
    // "Undo" says so once and for all, instead of being offered again.
    let failed = service.undo_restructure(split_made.undo).unwrap_err();
    assert_eq!(failed.code(), "changed");
    assert!(listed(&service).iter().any(|(title, _)| title == "Both"));
}

#[test]
fn more_notes_than_one_action_takes_are_not_merged() {
    let dir = TempDir::new("merge-many");
    let service = service(&dir);
    let sources: Vec<MergeSource> = (0..=MAX_BULK_NOTES)
        .map(|n| MergeSource {
            folder: general(),
            id: note(&service, &format!("N{n}"), "x\n"),
        })
        .collect();
    let failed = service.merge_notes(&sources, "All", "x").unwrap_err();
    assert_eq!(failed.code(), TOO_MANY_CODE);
    assert_eq!(listed(&service).len(), MAX_BULK_NOTES + 1);
}

#[test]
fn invisible_characters_in_a_title_make_no_second_note_of_the_same_name() {
    let dir = TempDir::new("split-invisible");
    let service = service(&dir);
    let id = note(&service, "Plans", SOURCE);
    note(&service, "Trip", "x\n");
    let made = service
        .split_note(
            &general(),
            &id,
            &version(&service, &id),
            "Intro\n\n",
            "## Trip\npack the bags\nbook a train",
            "\n\nOutro\n",
            "Tr\u{200b}ip",
            "Untitled",
        )
        .unwrap();
    assert_eq!(made.title, "Trip 2");
    assert!(service
        .store()
        .read_note(&general(), &id)
        .unwrap()
        .contains("[[Trip 2]]"));
}

#[test]
fn a_split_waits_while_a_note_is_locked() {
    let dir = TempDir::new("split-waits");
    let service = service(&dir);
    let id = note(&service, "Plans", SOURCE);
    std::thread::scope(|scope| {
        let held = service.restructure_guard();
        let work = scope.spawn(|| split(&service, &id).map(drop));
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!work.is_finished());
        drop(held);
        work.join().unwrap().unwrap();
    });
}
