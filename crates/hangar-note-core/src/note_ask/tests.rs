//! The choice of notes and passages for a question (ADR 0070), on harmless made up text.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::*;
use crate::categories::CategoryStore;
use crate::meta::{MetaStore, MetaWrites};
use crate::notes::{NoteFolder, NotesStore};
use crate::service::NotesService;
use crate::test_support::TempDir;

const DAY: u64 = 24 * 60 * 60 * 1000;
const NOW: u64 = 1_000 * DAY;

fn service(dir: &TempDir) -> NotesService {
    let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
    let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
    let categories = CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
    let (marks, templates) = crate::test_support::own_stores(dir.path());
    NotesService::new(store, meta, categories, marks, templates)
}

fn add(service: &NotesService, folder: &NoteFolder, title: &str, text: &str) -> String {
    let id = service.store().create_note(folder, title).unwrap();
    service.store().write_note(folder, &id, text).unwrap();
    id
}

/// The titles chosen for `question`, best first; `docs` are (title, text, age in days).
fn ranked<'a>(question: &str, docs: &[(&'a str, &str, u64)]) -> Vec<&'a str> {
    let query = Query::new(question, "");
    let stats: Vec<Stats> = docs
        .iter()
        .filter_map(|(title, text, age)| query.stats(title, text, Some(NOW - age * DAY)))
        .collect();
    let total = docs.len();
    let titles: Vec<&str> = docs
        .iter()
        .filter(|(title, text, _)| query.stats(title, text, None).is_some())
        .map(|(title, _, _)| *title)
        .collect();
    query
        .rank(&stats, total, NOW)
        .into_iter()
        .map(|index| titles[index])
        .collect()
}

#[test]
fn folding_drops_case_accents_and_width() {
    assert_eq!(fold("Müller ÉCOLE Straße"), "muller ecole strasse");
    assert_eq!(fold("Zażółć Ναί Ёлка ＡＢＣ"), "zazolc ναι елка abc");
    // Decomposed text, as macOS writes it.
    assert_eq!(fold("Mu\u{308}ller"), "muller");
}

#[test]
fn umlauts_and_their_spelled_out_form_meet() {
    let docs = [("A", "Treffen mit Frau Müller", 1), ("B", "Nichts", 1)];
    for question in ["Müller", "Muller", "Mueller"] {
        assert_eq!(ranked(question, &docs), ["A"], "{question}");
    }
}

#[test]
fn a_rough_stem_finds_other_forms_and_compounds() {
    let docs = [
        ("A", "Zahnarzttermin am Montag", 1),
        ("B", "Zwei Termine verschoben", 1),
        ("C", "Einkaufen", 1),
    ];
    let found = ranked("Wann ist der Termin?", &docs);
    assert_eq!(found.first(), Some(&"B"));
    assert!(found.contains(&"A") && !found.contains(&"C"), "{found:?}");
}

#[test]
fn short_words_count_only_as_whole_words() {
    let docs = [("A", "Die Art der Sache", 1), ("B", "Ein Arzt", 1)];
    assert_eq!(ranked("art", &docs), ["A"]);
}

#[test]
fn filler_words_alone_do_not_choose() {
    let docs = [
        ("A", "der die das und ist was", 1),
        ("B", "Rechnung Strom", 1),
    ];
    assert_eq!(ranked("Was ist mit der Rechnung?", &docs), ["B"]);
}

#[test]
fn japanese_and_chinese_need_no_spaces() {
    let docs = [
        ("A", "来週の会議は火曜日です", 1),
        ("B", "今天买牛奶和面包", 1),
        ("C", "nothing here", 1),
    ];
    assert_eq!(ranked("会議はいつですか", &docs), ["A"]);
    assert_eq!(ranked("牛奶买了吗", &docs), ["B"]);
}

#[test]
fn a_title_counts_more_and_newer_wins_a_tie() {
    let docs = [
        ("Sonstiges", "Die Miete ist fällig", 1),
        ("Miete", "Überweisung am Ersten", 1),
    ];
    assert_eq!(ranked("Miete", &docs)[0], "Miete");
    let same = [
        ("alt", "Passwortwechsel planen", 500),
        ("neu", "Passwortwechsel planen", 1),
    ];
    assert_eq!(ranked("Passwortwechsel", &same), ["neu", "alt"]);
}

#[test]
fn words_close_together_beat_words_far_apart() {
    let near = "Angebot Dach bis Freitag";
    let far = format!(
        "Angebot für den Keller\n\n{}\n\nDach decken",
        "x ".repeat(20)
    );
    let docs = [("far", far.as_str(), 1), ("near", near, 1)];
    assert_eq!(ranked("Angebot Dach", &docs)[0], "near");
}

#[test]
fn nothing_to_look_for_finds_nothing() {
    let docs = [("A", "text", 1)];
    assert_eq!(ranked("?!", &docs), [""; 0]);
    assert_eq!(ranked("Quantenphysik", &docs), [""; 0]);
}

#[test]
fn what_is_sent_holds_no_images_no_addresses_and_nothing_invisible() {
    let hash = "0123456789abcdef0123456789abcdef";
    let long = format!("{hash}{hash}");
    let text = format!(
        "a ![Foto vom Zaun](assets/{long}.png) b\n\
         [Angebot.pdf](files/{hash}/Angebot.pdf)\n\
         ![x](https://example.invalid/p.png) <img src=\"q.png\" alt=\"Bildtext\"> c\u{200B}d\u{E0041}"
    );
    assert_eq!(sendable(&text), "a  b\nAngebot.pdf\n  cd");
}

#[test]
fn passages_carry_their_line_and_are_cut_to_the_limit() {
    let text = format!(
        "# Haus\n\nErstens nichts.\n\n## Dach\nDas Angebot fürs Dach kommt Freitag.\n\n{}",
        "Fülltext ohne Bezug.\n\n".repeat(400)
    );
    let query = Query::new("Angebot Dach", "");
    let (passages, cut) = query.passages("", &text, 2_400);
    assert!(cut);
    // Line numbers stay those of the note.
    assert_eq!(
        passages[0].text.split('\n').nth(4 - passages[0].line),
        Some("## Dach")
    );
    let chars: usize = passages.iter().map(|each| each.text.chars().count()).sum();
    assert!(chars <= 2_400, "{chars}");
}

#[test]
fn a_huge_line_is_split_and_bounded() {
    let text = "Wort ".repeat(100_000);
    let query = Query::new("Wort", "");
    let (passages, cut) = query.passages("", &text, 1_000);
    assert!(cut && !passages.is_empty());
    assert!(
        passages
            .iter()
            .map(|each| each.text.chars().count())
            .sum::<usize>()
            <= 1_000
    );
}

#[test]
fn notes_are_gathered_from_every_private_scope_without_trash_archive_or_locked() {
    let dir = TempDir::new("ask-gather");
    let service = service(&dir);
    let general = NoteFolder::general();
    let project = NoteFolder::at(dir.path().join("atlas"));
    std::fs::create_dir_all(dir.path().join("atlas")).unwrap();
    add(&service, &general, "Garten", "Zaun streichen im Mai");
    add(&service, &project, "Projekt", "Der Zaun am Lager");
    let trashed = add(&service, &general, "Weg", "Zaun alt");
    service.store().delete_note(&general, &trashed).unwrap();
    let archived = add(&service, &general, "Archiv", "Zaun von gestern");
    service.set_archived(&general, &archived, true).unwrap();
    let locked = dir
        .path()
        .join("notes/locked/0123456789abcdef0123456789abcdef");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(locked.join("a.md"), "Zaun geheim").unwrap();

    let titles = |archive: bool| {
        let gathered = gather(&service, &Request::new("Zaun", archive), || false).unwrap();
        let mut titles: Vec<_> = gathered.sources.iter().map(|s| s.title.clone()).collect();
        titles.sort();
        titles
    };
    assert_eq!(titles(false), ["Garten", "Projekt"]);
    assert_eq!(titles(true), ["Archiv", "Garten", "Projekt"]);
}

#[test]
fn a_changed_archived_or_deleted_source_is_noticed() {
    let dir = TempDir::new("ask-fresh");
    let service = service(&dir);
    let general = NoteFolder::general();
    let ids: Vec<String> = ["eins", "zwei", "drei", "vier"]
        .iter()
        .map(|title| add(&service, &general, title, "Zaun"))
        .collect();
    let request = Request::new("Zaun", false);
    let sources = gather(&service, &request, || false).unwrap().sources;
    assert_eq!(sources.len(), 4);
    let of = |id: &str| sources.iter().find(|s| s.id == id).unwrap().clone();
    for id in &ids {
        assert!(unchanged(&service, &of(id), false));
    }
    service
        .store()
        .write_note(&general, &ids[0], "anders")
        .unwrap();
    service.store().delete_note(&general, &ids[1]).unwrap();
    service.set_archived(&general, &ids[2], true).unwrap();
    service
        .store()
        .rename_note(&general, &ids[3], "umbenannt")
        .unwrap();
    for id in &ids {
        assert!(!unchanged(&service, &of(id), false));
    }
    assert!(unchanged(&service, &of(&ids[2]), true));
}

#[test]
fn many_notes_keep_at_most_the_limits() {
    let dir = TempDir::new("ask-many");
    let service = service(&dir);
    let general = NoteFolder::general();
    for n in 0..30 {
        add(
            &service,
            &general,
            &format!("n{n}"),
            &"Zaun und Tor. ".repeat(400),
        );
    }
    let mut request = Request::new("Zaun Tor", false);
    let gathered = gather(&service, &request, || false).unwrap();
    assert_eq!(gathered.sources.len(), MAX_SOURCES);
    assert!(gathered.more > 0);
    let chars = |g: &Gathered| -> usize {
        g.sources
            .iter()
            .flat_map(|s| &s.passages)
            .map(|p| p.text.chars().count())
            .sum()
    };
    assert!(chars(&gathered) <= MAX_CHARS);
    request.compact = true;
    let small = gather(&service, &request, || false).unwrap();
    assert!(chars(&small) <= MAX_CHARS_COMPACT);
}

#[test]
#[ignore = "timing, run by hand in release"]
fn timing_of_5000_notes() {
    let query = Query::new("Wann kommt das Angebot für das Dach?", "");
    let text =
        "Heute nichts Besonderes, Garten, Einkauf und ein Gespräch über das Dach.\n\n".repeat(160);
    let started = std::time::Instant::now();
    let found = (0..5_000)
        .filter_map(|_| query.stats("Tagebuch", &text, None))
        .count();
    println!(
        "5000 notes, {} MB: {:?}, {found} hits",
        5_000 * text.len() / 1_000_000,
        started.elapsed()
    );
}

#[test]
#[ignore = "timing, run by hand in release"]
fn timing_of_5000_note_files() {
    let dir = TempDir::new("ask-timing");
    let service = service(&dir);
    let general = NoteFolder::general();
    let text = "Garten, Einkauf und ein Gespräch über das Dach.\n\n".repeat(60);
    // Written past the store after the first one: each create rewrites the scope's index, which
    // is not what is timed here.
    add(&service, &general, "n0", &text);
    let scope = dir.path().join("notes/general");
    for n in 1..5_000 {
        std::fs::write(scope.join(format!("n{n}.md")), &text).unwrap();
    }
    for round in ["first", "again"] {
        let started = std::time::Instant::now();
        let gathered = gather(&service, &Request::new("Angebot Dach", false), || false).unwrap();
        println!(
            "{round}: {:?}, {} chosen, partial {}",
            started.elapsed(),
            gathered.sources.len(),
            gathered.partial
        );
    }
}

/// The passages of `note` for `question`, with the title as part of the question's match.
fn chosen(question: &str, title: &str, note: &str, limit: usize) -> (String, bool) {
    let query = Query::new(question, "");
    let (passages, cut) = query.passages(title, note, limit);
    let texts: Vec<_> = passages.into_iter().map(|p| p.text).collect();
    (texts.join("\n[...]\n"), cut)
}

#[test]
fn a_note_that_fits_goes_whole() {
    let note = "Praxis am Markt\n\nZahnarzt hat neue Nummer\n\nTermin: 12. Januar, 14 Uhr";
    for question in [
        "Wann muss ich zum Zahnarzt?",
        "When do I have to go to the dentist?",
    ] {
        let (text, cut) = chosen(question, "Zahnarzt", note, 3_000);
        assert_eq!(text, note, "{question}");
        assert!(!cut);
    }
    let move_note = "Kartons besorgen\n\nUmzugsfirma anrufen\n\n3. März\n\n900 Euro";
    for question in ["Wann ist der Umzug?", "Was kostet der Umzug?"] {
        assert_eq!(chosen(question, "Umzug", move_note, 3_000).0, move_note);
    }
}

#[test]
fn a_long_note_brings_the_neighbours_of_a_match_and_its_start_for_its_title() {
    let filler = |n: usize| format!("Absatz {n} {}", "ohne Bezug ".repeat(20));
    let mut blocks: Vec<String> = (0..40).map(filler).collect();
    blocks[0] = "Anfang der Notiz".to_owned();
    blocks[20] = format!("Der Zahnarzt ruft an. {}", "x ".repeat(100));
    blocks[21] = "Termin: 12. Januar, 14 Uhr".to_owned();
    let note = blocks.join("\n\n");
    let (text, cut) = chosen("Zahnarzt", "Zahnarzt", &note, 2_000);
    assert!(cut);
    assert!(text.contains("Termin: 12. Januar"), "{text}");
    assert!(text.starts_with("Anfang der Notiz"), "{text}");
    // The budget is used.
    assert!(text.chars().count() > 1_500, "{}", text.chars().count());
    assert!(text.chars().count() <= 2_000 + 10);
}

#[test]
fn compounds_in_the_question_find_their_parts() {
    let docs = [
        ("Zahnarzt", "Praxis am Markt", 1),
        ("Verträge", "Strom läuft bis Juni", 1),
        ("Heizung", "Firma Sommer, Montag", 1),
        ("Garten", "Rasen", 1),
    ];
    for (question, first) in [
        ("Wann ist mein Zahnarzttermin?", "Zahnarzt"),
        ("Bis wann kann ich den Stromvertrag kündigen?", "Verträge"),
        ("Wann kommt der Heizungsmonteur?", "Heizung"),
    ] {
        assert_eq!(ranked(question, &docs).first(), Some(&first), "{question}");
    }
}

#[test]
fn a_weak_match_does_not_push_out_an_exact_one() {
    let docs = [
        ("A", "Beim Zahnarzt den Termin erfragen", 1),
        ("B", "Der Zahnarzttermin ist Freitag", 500),
    ];
    assert_eq!(ranked("Zahnarzttermin", &docs).first(), Some(&"B"));
}

#[test]
fn inflected_words_meet_in_every_language() {
    for (language, question, doc) in [
        ("de", "bei den Verträgen", "Vertrag Strom"),
        ("en", "about the meetings", "Meeting on Friday"),
        ("es", "las reuniones", "Reunión el viernes"),
        ("fr", "les réunions prévues", "Réunion prévue vendredi"),
        ("it", "le riunioni", "Riunione venerdì"),
        ("pt", "as reuniões", "Reunião na sexta"),
        ("ru", "на встрече", "Встреча в пятницу"),
        ("ru", "в договоре", "Договор аренды"),
        ("pl", "na spotkaniu", "Spotkanie w piątek"),
        ("pl", "w umowie", "Umowa najmu"),
        ("tr", "Toplantıda ne var", "Toplantı cuma günü"),
        ("el", "στις συναντήσεις", "Συνάντηση την Παρασκευή"),
        ("ja", "会議はいつ", "会議は金曜日"),
        ("zh", "会议是什么时候", "会议在周五"),
    ] {
        let docs = [("A", doc, 1), ("B", "xyz", 1)];
        assert_eq!(ranked(question, &docs), ["A"], "{language}: {question}");
    }
}

#[test]
fn a_long_chinese_question_still_finds_its_note() {
    let docs = [
        ("A", "项目截止日期：五月三日", 1),
        ("B", "上个星期和同事吃饭", 1),
    ];
    let question = "上个星期我们和同事一起开会的时候讨论的那个新项目截止日期是哪天";
    assert_eq!(ranked(question, &docs).first(), Some(&"A"));
}

#[test]
fn words_of_asking_do_not_choose() {
    let docs = [
        ("Trip", "Flights and hotel", 1),
        ("Notes", "Tell them about the meeting. Should we?", 1),
    ];
    assert_eq!(ranked("Tell me about the trip", &docs), ["Trip"]);
    let docs = [
        ("Reise", "Flug", 1),
        ("Sonst", "welche muss man sagen, zeig mal", 1),
    ];
    assert_eq!(
        ranked("Zeig mal, welche Reise muss ich buchen?", &docs)[0],
        "Reise"
    );
}

#[test]
fn pictures_over_lines_in_short_form_and_their_definitions_go() {
    let text = "a\n![erste\nzweite](assets/x.png)\nb ![Kurz] c ![Voll][q]\n\n[Kurz]: k.png \"Titel\"\n[q]: q.png\n  'Zweiter Titel'\n[w]: bleibt.html\n![nur Text]";
    assert_eq!(
        sendable(text),
        "a\n\n\nb  c \n\n\n\n\n[w]: bleibt.html\n![nur Text]"
    );
}

#[test]
fn many_openings_take_linear_time() {
    for text in [
        "![".repeat(500_000),
        "![](".repeat(250_000),
        "<img ".repeat(200_000),
        "![[x]".repeat(200_000),
    ] {
        let started = std::time::Instant::now();
        sendable(&text);
        assert!(started.elapsed().as_secs() < 5, "{:?}", &text[..8]);
    }
}

#[test]
fn a_look_stops_inside_one_note() {
    let calls = std::cell::Cell::new(0);
    let text = "Wort\n".repeat(200_000);
    let stopped = sendable_until(&text, &|| {
        calls.set(calls.get() + 1);
        true
    });
    assert!(stopped.is_none() && calls.get() > 0);
}

/// Paragraphs far apart, each on a line of its own.
fn spread(paragraphs: usize) -> String {
    (0..paragraphs)
        .map(|n| format!("Zaun {n} {}", "Holz ".repeat(20)))
        .collect::<Vec<_>>()
        .join(&"\n".repeat(60))
}

fn length(passages: &[Passage]) -> usize {
    passages.iter().map(|p| p.text.chars().count()).sum()
}

#[test]
fn many_blank_lines_do_not_stretch_a_passage_past_its_limit() {
    let note = spread(100);
    let (passages, cut) = Query::new("Zaun", "").passages("", &note, 2_000);
    assert!(cut);
    assert!(length(&passages) <= 2_000, "{}", length(&passages));
    let lines: Vec<&str> = note.split('\n').collect();
    for passage in &passages {
        assert_eq!(passage.text.split('\n').next(), Some(lines[passage.line]));
        assert!(!passage.text.contains("\n\n\n"));
    }
}

#[test]
fn a_compact_question_keeps_its_limit_with_many_blank_lines() {
    let dir = TempDir::new("ask-blank");
    let service = service(&dir);
    for n in 0..12 {
        add(
            &service,
            &NoteFolder::general(),
            &format!("n{n}"),
            &spread(60),
        );
    }
    let mut request = Request::new("Zaun", false);
    request.compact = true;
    let gathered = gather(&service, &request, || false).unwrap();
    let all: usize = gathered.sources.iter().map(|s| length(&s.passages)).sum();
    assert!(all <= MAX_CHARS_COMPACT, "{all}");
}

#[test]
fn a_picture_tag_at_the_start_of_a_note_goes() {
    assert_eq!(
        sendable("<img src=a.png alt=\"Marker\">\nbleibt"),
        "\nbleibt"
    );
    assert_eq!(sendable("<img"), "<img");
    assert_eq!(sendable("<img a <img b> c"), " c");
}

#[test]
fn an_unclosed_picture_tag_takes_nothing_past_the_next_blank_line() {
    for text in [
        "a <img src=\"q.png\"\n\nMarker > b",
        "a <img alt=\"x\n \t\nMarker\"> b",
        "a <img\n\n> Zitat",
    ] {
        assert_eq!(sendable(text), text, "{text}");
    }
    // A tag over several lines of one paragraph still goes.
    assert_eq!(
        sendable("a <img src=q.png\nalt=Marker> b\n\n> c"),
        "a \n b\n\n> c"
    );
    // The blank line is looked for anew for a later tag.
    assert_eq!(sendable("<img a\n\n<img b> c"), "<img a\n\n c");
}

#[test]
fn many_unclosed_tags_between_blank_lines_take_linear_time() {
    let text = format!("{}>", "<img \n\n".repeat(100_000));
    let started = std::time::Instant::now();
    sendable(&text);
    assert!(started.elapsed().as_secs() < 5);
}

#[test]
fn nested_openings_take_linear_time() {
    let nested = format!("[q]: a\n{}{}", "![".repeat(100_000), "]".repeat(100_000));
    let started = std::time::Instant::now();
    sendable(&nested);
    assert!(started.elapsed().as_secs() < 5);
}

#[test]
fn a_very_long_word_is_quick_and_a_look_can_stop() {
    let word = "abcde".repeat(800);
    let text = "abcde abcdeabcde fghij\n\n".repeat(44_000);
    let started = std::time::Instant::now();
    let query = Query::new(&word, "");
    query.stats("abcde", &text, None);
    query.passages("abcde", &text, 2_000);
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());

    let query = Query::new("fghij abcde", "");
    let calls = std::cell::Cell::new(0);
    let stop = || {
        calls.set(calls.get() + 1);
        true
    };
    assert!(query.stats_until("x", &text, None, &stop).is_none());
    let after_stats = calls.get();
    assert!(after_stats > 0);
    assert!(query.passages_until("x", &text, 2_000, &stop).0.is_empty());
    assert!(calls.get() > after_stats);
}

#[test]
fn rarer_forms_of_a_picture_go_too() {
    for text in [
        "a ![x\\] Marker](u.png) b",
        "a ![x](u.png \"Marker) Marker\") b",
        "a ![x](<Marker)Marker.png>) b",
        "a ![x `]` Marker](u.png) b",
        "a <img alt=\"x > Marker\" src=u.png> b",
    ] {
        assert_eq!(sendable(text), "a  b", "{text}");
    }
    for prefix in ["> ", "- "] {
        let text = format!("a ![q] b\n{prefix}[q]: Marker.png\n{prefix}\"Marker\"");
        assert_eq!(sendable(&text), "a  b\n\n", "{text}");
    }
    // Ordinary text with an apostrophe in brackets stays.
    let prose = "[a](b 'c) und ![x](y.png) Ende";
    assert!(sendable(prose).ends_with(" Ende") && !sendable(prose).contains("y.png"));
}
