use std::io;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::*;
use crate::images::{without_images, without_images_cut};
use crate::test_support::{make_dir_link, make_file_link, TempDir};

const BYTES: &[u8] = b"harmless marker";

struct Fixture {
    store: NotesStore,
    dir: TempDir,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let dir = TempDir::new(&format!("attach-{name}"));
        let store = NotesStore::new(&dir.path().join("notes"), Arc::new(AtomicBool::new(true)));
        Self { store, dir }
    }

    fn files(&self) -> PathBuf {
        self.store.root().join("general").join(FILES_DIR)
    }

    fn source(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn add(&self, name: &str, bytes: &[u8]) -> Attached {
        add_bytes(&self.store, &NoteFolder::general(), name, bytes).unwrap()
    }

    fn checked(&self, address: &str, wish: FileWish) -> Result<Checked, AttachError> {
        checked_path(&self.store, &NoteFolder::general(), address, wish)
    }

    fn path(&self, address: &str) -> (PathBuf, FileAction) {
        let checked = self.checked(address, FileWish::Open).unwrap();
        (checked.path.clone(), checked.action)
    }

    /// Every file below the attachments, temporary ones included.
    fn stored(&self) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut dirs = vec![self.files()];
        while let Some(dir) = dirs.pop() {
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                if entry.path().is_dir() {
                    dirs.push(entry.path());
                } else {
                    found.push(entry.path());
                }
            }
        }
        found
    }
}

#[test]
fn a_name_is_cleaned_once_and_for_all() {
    for (raw, cleaned) in [
        ("Report 2026.pdf", "Report 2026.pdf"),
        ("..\\..\\up.txt", "_.._up.txt"),
        ("a/b.txt", "a_b.txt"),
        ("C:secret.txt", "C_secret.txt"),
        ("[draft].pdf", "(draft).pdf"),
        ("  .hidden. ", "hidden"),
        ("photo\u{202E}gpj.exe", "photogpj.exe"),
        ("con.txt", "_con.txt"),
        ("a\tb\n.txt", "a b.txt"),
        ("", "file"),
        ("...", "file"),
    ] {
        assert_eq!(clean_name(raw), cleaned, "{raw:?}");
        assert_eq!(clean_name(cleaned), cleaned, "{raw:?} again");
    }
    let long = format!("{}.pdf", "a".repeat(300));
    let cut = clean_name(&long);
    assert_eq!(cut.chars().count(), MAX_NAME_CHARS);
    assert!(cut.ends_with(".pdf"));
    assert_eq!(clean_name(&cut), cut);
    let wide = clean_name(&"\u{1F4C4}".repeat(100));
    assert!(wide.len() <= MAX_NAME_BYTES);
    let reserved = format!("CON.{}", "x".repeat(400));
    let cleaned = clean_name(&reserved);
    assert_eq!(clean_name(&cleaned), cleaned);
    assert!(!is_reserved_on_windows(&cleaned));
}

#[test]
fn only_the_exact_address_of_an_attachment_becomes_a_path() {
    let hash = "0123456789abcdef".repeat(2);
    let ok = FileName::parse(&format!("files/{hash}/My%20report%20%281%29.pdf")).unwrap();
    assert_eq!(ok.name(), "My report (1).pdf");
    assert_eq!(
        ok.address(),
        format!("files/{hash}/My%20report%20%281%29.pdf")
    );
    // A preview percent encodes letters outside ASCII; both forms name the same file.
    assert_eq!(
        FileName::parse(&format!("files/{hash}/%C3%9Cber.pdf")),
        FileName::parse(&format!("files/{hash}/\u{DC}ber.pdf"))
    );
    for wrong in [
        "files/../x".to_owned(),
        format!("files/{hash}/.."),
        format!("files/{hash}/%2E%2E"),
        format!("files/{hash}/a%2Fb"),
        format!("files/{hash}/a%5Cb"),
        format!("files/{hash}/a/b"),
        format!("files/{hash}/C%3Ax"),
        format!("files/{hash}/x%00"),
        format!("files/{hash}/x%"),
        format!("files/{hash}/%FF"),
        format!("files/{hash}/"),
        format!("files/{}/x", hash.to_uppercase()),
        format!("files/{}/x", "0".repeat(31)),
        format!("/files/{hash}/x"),
        format!("assets/{hash}/x"),
        format!("files\\{hash}\\x"),
    ] {
        assert_eq!(FileName::parse(&wrong), None, "{wrong}");
    }
}

#[test]
fn a_file_is_copied_once_and_its_source_stays() {
    let fixture = Fixture::new("copy");
    let source = fixture.source("plan.pdf", BYTES);
    let general = NoteFolder::general();
    let first = add_path(&fixture.store, &general, &source).unwrap();
    let again = add_path(&fixture.store, &general, &source).unwrap();
    assert_eq!(first, again);
    assert_eq!(first.name, "plan.pdf");
    assert_eq!(fs::read(&source).unwrap(), BYTES);
    assert_eq!(fixture.stored().len(), 1);
    let found = info(&fixture.store, &general, &first.address).unwrap();
    assert_eq!(found.size, BYTES.len() as u64);
    assert_eq!(found.action, FileAction::Open);
    assert_eq!(fs::read(fixture.path(&first.address).0).unwrap(), BYTES);
    // Other bytes under the same name are another file.
    let other = fixture.add("plan.pdf", b"another harmless marker");
    assert_ne!(other.address, first.address);
}

#[test]
fn only_allowed_types_open_and_only_while_unchanged() {
    for open in ["a.pdf", "a.PDF", "a.docx", "a.txt", "photo.final.jpg"] {
        assert_eq!(action_of(open), FileAction::Open, "{open}");
    }
    for show in [
        "a.exe",
        "a.msi",
        "a.bat",
        "a.cmd",
        "a.ps1",
        "a.sh",
        "a.js",
        "a.vbs",
        "a.lnk",
        "a.url",
        "a.scr",
        "a.com",
        "a.hta",
        "a.html",
        "a.htm",
        "a.svg",
        "a.docm",
        "a.xlsm",
        "a.doc",
        "a.xls",
        "a.jar",
        "a.reg",
        "a.iso",
        "a.pdf.exe",
        "pdf",
        "a.",
        "a.py",
    ] {
        assert_eq!(action_of(show), FileAction::Show, "{show}");
    }
    let fixture = Fixture::new("changed");
    let added = fixture.add("a.txt", BYTES);
    let (path, action) = fixture.path(&added.address);
    assert_eq!(action, FileAction::Open);
    fs::write(&path, b"changed by hand").unwrap();
    // Nothing opens by itself, the folder neither: the person is asked.
    assert!(matches!(
        fixture.checked(&added.address, FileWish::Open),
        Err(AttachError::Changed)
    ));
    let anyway = fixture.checked(&added.address, FileWish::Anyway).unwrap();
    assert_eq!(anyway.action, FileAction::Open);
    drop(anyway);
    let shown = fixture.checked(&added.address, FileWish::Show).unwrap();
    assert_eq!(shown.action, FileAction::Show);
}

#[test]
fn a_type_that_never_opens_is_not_opened_on_any_wish() {
    let fixture = Fixture::new("anyway");
    let added = fixture.add("a.ps1", b"marker");
    for wish in [FileWish::Open, FileWish::Anyway, FileWish::Show] {
        assert_eq!(
            fixture.checked(&added.address, wish).unwrap().action,
            FileAction::Show
        );
    }
}

#[cfg(windows)]
#[test]
fn a_file_another_program_writes_is_busy_and_can_still_be_shown() {
    let fixture = Fixture::new("busy");
    let added = fixture.add("a.txt", BYTES);
    let path = fixture.path(&added.address).0;
    let writer = fs::OpenOptions::new().write(true).open(path).unwrap();
    for wish in [FileWish::Open, FileWish::Anyway] {
        assert!(matches!(
            fixture.checked(&added.address, wish),
            Err(AttachError::Busy)
        ));
    }
    assert_eq!(
        fixture
            .checked(&added.address, FileWish::Show)
            .unwrap()
            .action,
        FileAction::Show
    );
    drop(writer);
    assert_eq!(fixture.path(&added.address).1, FileAction::Open);
}

#[cfg(windows)]
#[test]
fn a_checked_file_cannot_be_swapped_before_it_is_handed_over() {
    let fixture = Fixture::new("held");
    let added = fixture.add("a.txt", BYTES);
    let checked = fixture.checked(&added.address, FileWish::Open).unwrap();
    assert!(fs::write(&checked.path, b"swapped").is_err());
    assert!(fs::remove_file(&checked.path).is_err());
    let path = checked.path.clone();
    drop(checked);
    fs::write(path, b"edited later").unwrap();
}

#[test]
fn attaching_again_never_replaces_an_edited_copy() {
    let fixture = Fixture::new("edited");
    let added = fixture.add("a.txt", BYTES);
    let edited = fixture.path(&added.address).0;
    fs::write(&edited, b"edited by the person").unwrap();
    let again = fixture.add("a.txt", BYTES);
    assert_eq!(fs::read(&edited).unwrap(), b"edited by the person");
    assert_eq!(again.name, "a (2).txt");
    assert_eq!(fs::read(fixture.path(&again.address).0).unwrap(), BYTES);
    assert_eq!(fixture.path(&again.address).1, FileAction::Open);
    // The same bytes once more are the same copy, not a third one.
    assert_eq!(fixture.add("a.txt", BYTES), again);
    assert_eq!(fixture.stored().len(), 2);
}

#[test]
fn a_backtick_is_encoded_in_the_address() {
    let fixture = Fixture::new("backtick");
    let added = fixture.add("a`b.txt", BYTES);
    assert!(added.address.ends_with("/a%60b.txt"), "{}", added.address);
    assert_eq!(named_in(&added.address)[0].name(), "a`b.txt");
}

#[test]
fn an_address_written_with_entities_or_backslashes_is_still_named() {
    let hash = "0123456789abcdef".repeat(2);
    for text in [
        format!("[x](files&#47;{hash}&#x2F;x.pdf)"),
        format!("[x](files&sol;{hash}/x&period;pdf)"),
        format!("[x](files\\/{hash}\\/x.pdf)"),
        format!("[x](&#102;iles/{hash}/x.pdf)"),
    ] {
        assert_eq!(named_in(&text).len(), 1, "{text}");
        assert_eq!(crate::images::named_in(&text).len(), 0, "{text}");
    }
    let image = "a3f0".repeat(16);
    for text in [
        format!("![](assets&#47;{image}.png)"),
        format!("![](assets\\/{image}.png)"),
    ] {
        assert_eq!(crate::images::named_in(&text).len(), 1, "{text}");
    }
}

#[test]
fn a_link_is_never_followed() {
    let fixture = Fixture::new("links");
    let general = NoteFolder::general();
    let source = fixture.source("real.txt", BYTES);
    let link = fixture.dir.path().join("link.txt");
    if make_file_link(&source, &link) {
        assert!(matches!(
            add_path(&fixture.store, &general, &link),
            Err(AttachError::NotPlain)
        ));
    }
    assert!(matches!(
        add_path(&fixture.store, &general, fixture.dir.path()),
        Err(AttachError::NotPlain)
    ));
    let added = fixture.add("a.txt", BYTES);
    let folder = fixture.path(&added.address).0.parent().unwrap().to_owned();
    let elsewhere = fixture.dir.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::write(elsewhere.join("a.txt"), BYTES).unwrap();
    fs::remove_dir_all(&folder).unwrap();
    if make_dir_link(&elsewhere, &folder) {
        assert!(matches!(
            info(&fixture.store, &general, &added.address),
            Err(AttachError::Missing)
        ));
        assert!(add_bytes(&fixture.store, &general, "a.txt", BYTES).is_err());
    }
}

struct Broken(usize);

impl io::Read for Broken {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.0 == 0 {
            return Err(io::Error::other("cut off"));
        }
        self.0 -= 1;
        buffer[0] = b'x';
        Ok(1)
    }
}

#[test]
fn a_cut_off_or_too_large_copy_leaves_nothing() {
    let fixture = Fixture::new("cut");
    let general = NoteFolder::general();
    assert!(add_reader(&fixture.store, &general, "a.txt", Broken(3), None, 100).is_err());
    assert!(matches!(
        add_reader(&fixture.store, &general, "a.txt", BYTES, None, 4),
        Err(AttachError::TooLarge)
    ));
    assert!(fixture.stored().is_empty());
}

#[test]
fn nothing_is_attached_while_read_only() {
    let fixture = Fixture::new("readonly");
    let store = NotesStore::new(fixture.store.root(), Arc::new(AtomicBool::new(false)));
    assert!(add_bytes(&store, &NoteFolder::general(), "a.txt", BYTES).is_err());
    assert!(fixture.stored().is_empty());
}

#[cfg(windows)]
#[test]
fn the_internet_mark_travels_with_the_copy() {
    let fixture = Fixture::new("mark");
    let general = NoteFolder::general();
    let plain = fixture.source("plain.txt", b"plain marker");
    let added = add_path(&fixture.store, &general, &plain).unwrap();
    assert_eq!(read_mark(&fixture.path(&added.address).0), None);

    let marked = fixture.source("marked.txt", BYTES);
    write_mark(&marked, INTERNET_MARK);
    let added = add_path(&fixture.store, &general, &marked).unwrap();
    let copy = fixture.path(&added.address).0;
    assert_eq!(read_mark(&copy).as_deref(), Some(INTERNET_MARK));
    let target = fixture.dir.path().join("out").join("note.md");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    let text = format!("[marked]({})", added.address);
    assert_eq!(copy_beside(&fixture.store, &general, &text, &target), 0);
    let exported = target.parent().unwrap().join(&added.address);
    assert_eq!(read_mark(&exported).as_deref(), Some(INTERNET_MARK));
    // A drop has no known source and is marked.
    let dropped = fixture.add("dropped.txt", b"dropped marker");
    assert!(read_mark(&fixture.path(&dropped.address).0).is_some());
}

#[test]
fn a_note_names_its_files_and_searches_read_their_names() {
    let hash = "0123456789abcdef".repeat(2);
    let link = format!("[My report.pdf](files/{hash}/My%20report.pdf)");
    let text = format!("see {link} and {link}, not other/files/{hash}/x");
    let names = named_in(&text);
    assert_eq!(names.len(), 1);
    assert_eq!(names[0].name(), "My report.pdf");
    assert_eq!(
        without_images(&text),
        format!("see My report.pdf and My report.pdf, not other/files/{hash}/x")
    );
    // Mixed with an image, each link keeps its own name.
    let image = format!("![cat](assets/{}.png)", "a3f0".repeat(16));
    assert_eq!(
        without_images(&format!("{link} {image} {link}")),
        "My report.pdf cat My report.pdf"
    );
    // An excerpt cut within the link shows no hash.
    for end in [
        format!("[plan](files/{}", &hash[..5]),
        "[plan](fil".to_owned(),
    ] {
        assert_eq!(without_images_cut(&end), "plan", "{end}");
    }
}

#[test]
fn an_export_takes_the_files_along_and_never_replaces_one() {
    let fixture = Fixture::new("export");
    let general = NoteFolder::general();
    let added = fixture.add("a b.txt", BYTES);
    let text = format!("[a b.txt]({})", added.address);
    let target = fixture.dir.path().join("out").join("note.md");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    assert_eq!(copy_beside(&fixture.store, &general, &text, &target), 0);
    let file = named_in(&text).remove(0);
    let exported = file.folder_in(target.parent().unwrap()).join("a b.txt");
    assert_eq!(fs::read(&exported).unwrap(), BYTES);
    fs::write(&exported, b"the person's own").unwrap();
    assert_eq!(copy_beside(&fixture.store, &general, &text, &target), 1);
    assert_eq!(fs::read(&exported).unwrap(), b"the person's own");
    let gone = format!("[x](files/{}/x.txt)", "0".repeat(32));
    assert_eq!(copy_beside(&fixture.store, &general, &gone, &target), 1);
}

#[test]
fn deleting_restoring_and_old_versions_never_touch_a_file() {
    use crate::categories::CategoryStore;
    use crate::meta::{MetaStore, MetaWrites};
    use crate::service::NotesService;

    let fixture = Fixture::new("trash");
    let added = fixture.add("a.txt", BYTES);
    let file = fixture.path(&added.address).0;
    let (marks, templates) = crate::test_support::own_stores(fixture.dir.path());
    let data = fixture.dir.path().to_owned();
    let service = NotesService::new(
        NotesStore::new(fixture.store.root(), Arc::new(AtomicBool::new(true))),
        MetaStore::open(&data.join("meta.json"), MetaWrites::Allowed),
        CategoryStore::open(&data.join("categories.json"), MetaWrites::Allowed),
        marks,
        templates,
    );
    let general = NoteFolder::general();
    let text = format!("[a.txt]({})", added.address);
    let id = service
        .create_with_text(&general, "With a file", &text, Default::default())
        .unwrap();
    service.delete(&general, &id).unwrap();
    assert_eq!(fs::read(&file).unwrap(), BYTES);
    let trashed = service.list_trash(&general).unwrap().remove(0);
    service.restore(&general, &trashed.id).unwrap();
    service.delete_all_versions().unwrap();
    assert_eq!(fs::read(&file).unwrap(), BYTES);
}
