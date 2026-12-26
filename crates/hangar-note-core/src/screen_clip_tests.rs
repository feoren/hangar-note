use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::*;
use crate::categories::CategoryStore;
use crate::meta::{MetaStore, MetaWrites};
use crate::notes::NotesStore;
use crate::test_support::TempDir;

/// Two monitors, the left one above and left of the primary one.
const SCREEN: Rect = Rect {
    left: -1920,
    top: -200,
    right: 2560,
    bottom: 1440,
};

fn at(x: i32, y: i32) -> Point {
    Point { x, y }
}

fn run(events: &[SelectionEvent]) -> Selection {
    events.iter().fold(Selection::default(), |state, event| {
        state.after(*event, SCREEN)
    })
}

#[test]
fn a_drag_in_any_direction_chooses_the_same_rectangle() {
    use SelectionEvent::{Move, Press, Release};
    let wanted = Rect {
        left: -100,
        top: -50,
        right: 101,
        bottom: 61,
    };
    for (from, to) in [
        (at(-100, -50), at(100, 60)),
        (at(100, 60), at(-100, -50)),
        (at(-100, 60), at(100, -50)),
    ] {
        let state = run(&[Press(from), Move(at(0, 0)), Release(to)]);
        assert_eq!(state, Selection::Chosen(wanted));
        assert!(state.is_over());
    }
}

#[test]
fn a_click_chooses_nothing_and_escape_ends_it_for_good() {
    use SelectionEvent::{Cancel, Press, Release, Whole};
    assert_eq!(run(&[Press(at(5, 5)), Release(at(6, 6))]), Selection::Idle);
    let cancelled = run(&[Press(at(0, 0)), Cancel]);
    assert_eq!(cancelled, Selection::Cancelled);
    assert_eq!(
        cancelled.after(Press(at(1, 1)), SCREEN),
        Selection::Cancelled
    );
    assert_eq!(cancelled.shown(SCREEN), None);
    // Enter takes the monitor under the pointer, cut to what was captured.
    let monitor = Rect::new(-3000, 0, 2000, 1000);
    assert_eq!(
        run(&[Whole(monitor)]),
        Selection::Chosen(Rect {
            left: -1920,
            top: 0,
            right: -1000,
            bottom: 1000
        })
    );
    assert_eq!(run(&[Whole(Rect::new(9000, 0, 10, 10))]), Selection::Idle);
}

#[test]
fn a_drag_past_the_screen_is_cut_to_it() {
    use SelectionEvent::{Press, Release};
    assert_eq!(
        run(&[Press(at(-5000, -5000)), Release(at(5000, 5000))]),
        Selection::Chosen(SCREEN)
    );
}

#[test]
fn a_crop_takes_exactly_the_chosen_pixels_with_negative_origins() {
    let frame = Rect::new(-2, -1, 4, 3);
    // Every pixel carries its column and row.
    let pixels: Vec<u8> = (0..3u8)
        .flat_map(|row| (0..4u8).flat_map(move |column| [column, row, 0, 255]))
        .collect();
    let (width, height, cut) = crop(&pixels, frame, Rect::new(-1, 0, 2, 2)).unwrap();
    assert_eq!((width, height), (2, 2));
    assert_eq!(
        cut,
        [1, 1, 0, 255, 2, 1, 0, 255, 1, 2, 0, 255, 2, 2, 0, 255]
    );
    assert_eq!(crop(&pixels, frame, Rect::new(10, 10, 2, 2)), None);
    assert_eq!(crop(&pixels[4..], frame, frame), None);
}

#[test]
fn outside_the_selection_the_picture_is_darker() {
    assert_eq!(dimmed(&[0, 100, 200, 255]), [0, 55, 110, 140]);
}

#[test]
fn the_picture_becomes_a_note_that_links_it() {
    let dir = TempDir::new("screen-clip");
    let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
    let (marks, templates) = crate::test_support::own_stores(dir.path());
    let service = NotesService::new(
        store,
        MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed),
        CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed),
        marks,
        templates,
    );
    // A generated picture of 4 x 3 pixels: its header, then a marker.
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x04\0\0\0\x03harmless marker";
    let time = LocalTime {
        year: 2026,
        month: 12,
        day: 25,
        hour: 14,
        minute: 30,
        second: 0,
    };
    let id = clip_note(&service, png, Some("de"), NoteColor::default(), time).unwrap();
    let general = NoteFolder::general();
    let text = service.store().read_note(&general, &id).unwrap();
    let names = images::named_in(&text);
    assert_eq!(names.len(), 1);
    assert_eq!(text, format!("![]({})\n", names[0].address()));
    assert!(service
        .store()
        .title(&general, &id)
        .unwrap()
        .starts_with("Bildschirmausschnitt "));
    assert!(clip_note(&service, b"no picture", None, NoteColor::default(), time).is_err());
    assert_eq!(service.store().list_notes(&general).unwrap().len(), 1);
}

#[test]
fn a_note_that_fails_leaves_no_picture_behind() {
    let dir = TempDir::new("screen-clip-fails");
    let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
    let scope = store.root().join("general");
    let (marks, templates) = crate::test_support::own_stores(dir.path());
    let service = NotesService::new(
        store,
        MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed),
        CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed),
        marks,
        templates,
    );
    // A scope that is full of notes takes no other one.
    std::fs::create_dir_all(&scope).unwrap();
    for n in 0..crate::notes::MAX_SCOPE_NOTES {
        std::fs::write(scope.join(format!("n{n}.md")), "x").unwrap();
    }
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x04\0\0\0\x03harmless marker";
    let time = LocalTime {
        year: 2026,
        month: 12,
        day: 25,
        hour: 9,
        minute: 30,
        second: 0,
    };
    assert!(clip_note(&service, png, None, NoteColor::default(), time).is_err());
    let pictures = std::fs::read_dir(scope.join("assets")).map_or(0, Iterator::count);
    assert_eq!(pictures, 0);
}

#[test]
fn the_hint_fits_its_monitor_upright_and_in_long_languages() {
    // Text measured 600 wide at a height of 20: it is 30 heights long, the box one more.
    assert_eq!(hint_height(1920, 1080, 600, 20), 19);
    assert_eq!(hint_height(1080, 1920, 600, 20), 19);
    assert_eq!(hint_height(3840, 2160, 600, 20), 39);
    for (width, height, text) in [(1080, 1920, 1400), (600, 3000, 900), (320, 200, 900)] {
        let font = hint_height(width, height, text, 20);
        assert!(text * font / 20 + font <= width * 9 / 10, "{width} {font}");
        assert!(font >= 1);
    }
    assert_eq!(hint_height(800, 600, 0, 20), 16);
}
