//! Finding and reading the Markdown files of the folder the person chose (ADR 0029). The folder is
//! the person's own, but what lies in it is untrusted (a synced vault, a cloned repository):
//!
//! - Only `.md` and `.markdown` files are read, in every folder below up to [`Limits::depth`].
//! - Hidden files and folders are skipped without a word: a name starting with a dot (`.obsidian`,
//!   `.git`, `.trash`), and on Windows the hidden or system attribute.
//! - A link of any kind (symbolic link, junction, any other reparse point) is never followed, nor
//!   read: the entry is looked at without following it (`DirEntry::metadata`), and a file is
//!   opened by `fsio::open_regular`, which refuses a link swapped in after that look. The open
//!   file must have one name (no hard link to a file elsewhere) and, on Windows, lie below the
//!   chosen folder by the path its handle resolves to (`fsio::final_path`), so a folder on the way
//!   swapped for a junction after it was listed leads nowhere (security review L1).
//! - Cloud storage's placeholders (a file or folder whose data is on the server only) are named
//!   as not downloaded and never opened, so the import never starts a download.
//! - A file named like a Windows device (`CON.md`, `NUL.md`) is named and never opened.
//! - Bounded: at most [`Limits::entries`] entries are looked at, [`Limits::files`] Markdown files
//!   and [`Limits::bytes`] bytes are read, each file at most `MAX_NOTE_BYTES`. What lies beyond is
//!   named as left out, never read.
//! - Nothing in the folder is ever written, moved or deleted: files are only opened for reading.
//!
//! Every folder is listed in full before its entries are looked at and sorted by name, so the
//! same folder always gives the same files in the same order. The walk stops at the next entry
//! once its `cancel` flag is set.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read as _};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::fsio::{final_path, is_cloud_placeholder, is_link_meta, name_count, open_regular};
use crate::naming::{is_reserved_on_windows, is_title_control, without_invisible};
use crate::notes::MAX_NOTE_BYTES;

use super::text::decode;
use super::{Limits, Problem, SkipReason, Source};

/// What a look through the chosen folder found.
#[derive(Debug, Default)]
pub struct Scan {
    /// The Markdown files read, or why one could not be.
    pub files: Vec<Source>,
    /// Entries left out with a reason worth naming.
    pub problems: Vec<Problem>,
    /// Plain files that are no Markdown (images, attachments): never read.
    pub other_files: usize,
    /// A limit was reached: not everything in the folder was looked at or read.
    pub cut: bool,
    /// Stopped by its `cancel` flag: what it holds is incomplete.
    pub cancelled: bool,
}

/// Whether `name` ends in `.md` or `.markdown`, in any case.
pub fn is_markdown(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

/// A name as the preview shows it: invisible characters dropped, control characters as `?`, so a
/// crafted file name cannot reorder or hide what the list says.
pub fn shown(name: &OsStr) -> String {
    let lossy = name.to_string_lossy();
    let visible: String = without_invisible(&lossy)
        .chars()
        .map(|c| if is_title_control(c) { '?' } else { c })
        .collect();
    if visible.trim().is_empty() {
        "?".to_owned()
    } else {
        visible
    }
}

/// Hidden by its name (a leading dot) or, on Windows, by the hidden or system attribute.
fn is_hidden(name: &OsStr, meta: &fs::Metadata) -> bool {
    if name.to_string_lossy().starts_with('.') {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
        };
        meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

/// Whether `name` in `dir` has the form of a folder of an attached file: `files/<32 hex>`.
fn is_attachment_folder(dir: &Path, name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    dir.file_name()
        .is_some_and(|dir| dir == crate::attachments::FILES_DIR)
        && name.len() == 32
        && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

struct Walker<'a> {
    limits: &'a Limits,
    /// The chosen folder as resolved (`fs::canonicalize`): every file read must lie below it.
    within: &'a Path,
    cancel: &'a AtomicBool,
    scan: Scan,
    entries: usize,
    files: usize,
    bytes: usize,
    /// The entry budget ran out: nothing more is looked at.
    stopped: bool,
}

/// Every Markdown file below `root`, read by the rules in the module text. `root` itself is held
/// to the import's rules by the caller (`check_source`), which also gives `within`, the root as
/// resolved.
pub fn scan(root: &Path, within: &Path, limits: &Limits, cancel: &AtomicBool) -> Scan {
    let mut walker = Walker {
        limits,
        within,
        cancel,
        scan: Scan::default(),
        entries: 0,
        files: 0,
        bytes: 0,
        stopped: false,
    };
    walker.folder(root, "", "", 0);
    walker.scan
}

impl Walker<'_> {
    /// `shown_at` and `key_at`: the folder's path below the root as the preview shows it and as a
    /// link names it, each with a trailing `/` unless it is the root.
    fn folder(&mut self, dir: &Path, shown_at: &str, key_at: &str, depth: usize) {
        let listing = match fs::read_dir(dir) {
            Ok(listing) => listing,
            Err(_) => {
                let place = shown_at.trim_end_matches('/');
                self.problem(
                    if place.is_empty() { "." } else { place },
                    SkipReason::Unreadable,
                );
                return;
            }
        };
        let mut entries = Vec::new();
        for entry in listing {
            if self.cancelled() {
                return;
            }
            if self.entries >= self.limits.entries {
                self.stopped = true;
                self.scan.cut = true;
                break;
            }
            self.entries += 1;
            match entry {
                Ok(entry) => entries.push(entry),
                Err(_) => self.problem(&format!("{shown_at}?"), SkipReason::Unreadable),
            }
        }
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            if self.cancelled() {
                return;
            }
            let name = entry.file_name();
            let shown_path = format!("{shown_at}{}", shown(&name));
            let key_path = format!("{key_at}{}", name.to_string_lossy());
            let Ok(meta) = entry.metadata() else {
                self.problem(&shown_path, SkipReason::Unreadable);
                continue;
            };
            if is_hidden(&name, &meta) {
                continue;
            }
            // Before the link check: a placeholder is a reparse point too, and the person should
            // read that it is not downloaded, not that it is a link.
            if is_cloud_placeholder(&meta) {
                self.problem(&shown_path, SkipReason::NotDownloaded);
            } else if is_link_meta(&meta) {
                self.problem(&shown_path, SkipReason::Link);
            } else if meta.is_dir() {
                // A file attached to an exported note (ADR 0065): no note, whatever its name.
                if is_attachment_folder(dir, &name) {
                    self.scan.other_files += 1;
                } else if depth >= self.limits.depth {
                    self.problem(&shown_path, SkipReason::TooDeep);
                } else if !self.stopped {
                    self.folder(
                        &entry.path(),
                        &format!("{shown_path}/"),
                        &format!("{key_path}/"),
                        depth + 1,
                    );
                }
            } else if meta.is_file() && is_markdown(&name.to_string_lossy()) {
                self.markdown(&entry.path(), shown_path, key_path, &name, meta.len());
            } else if meta.is_file() {
                self.scan.other_files += 1;
            }
        }
    }

    /// Set once the person cancelled: the walk ends at the next entry.
    fn cancelled(&mut self) -> bool {
        if self.cancel.load(Ordering::Relaxed) {
            self.stopped = true;
            self.scan.cancelled = true;
        }
        self.scan.cancelled
    }

    fn markdown(&mut self, path: &Path, shown: String, key: String, name: &OsStr, size: u64) {
        let size = usize::try_from(size).unwrap_or(usize::MAX);
        let stem = Path::new(name)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        // Opening `CON.md` would open the console device on Windows, not a file.
        if cfg!(windows) && is_reserved_on_windows(&stem) {
            self.problem(&shown, SkipReason::ReservedName);
            return;
        }
        if size > MAX_NOTE_BYTES {
            self.problem(&shown, SkipReason::TooLarge);
            return;
        }
        if self.files >= self.limits.files || self.bytes.saturating_add(size) > self.limits.bytes {
            self.scan.cut = true;
            self.problem(&shown, SkipReason::OverLimit);
            return;
        }
        self.files += 1;
        let read = match read_within(path, self.within) {
            Ok(Some(bytes)) => {
                self.bytes = self.bytes.saturating_add(bytes.len());
                decode(&bytes)
            }
            Ok(None) => Err(SkipReason::TooLarge),
            Err(reason) => Err(reason),
        };
        self.scan.files.push(Source {
            shown,
            key,
            stem,
            read,
        });
    }

    fn problem(&mut self, path: &str, reason: SkipReason) {
        self.scan.problems.push(Problem {
            path: path.to_owned(),
            reason,
        });
    }
}

/// At most `MAX_NOTE_BYTES` of the plain file at `path`, `Ok(None)` when it holds more. Refused
/// as [`SkipReason::Link`]: what is no plain file once opened (a link swapped in), a file with a
/// second name, and a file whose handle resolves outside `within`.
fn read_within(path: &Path, within: &Path) -> Result<Option<Vec<u8>>, SkipReason> {
    let file = open_regular(path).map_err(|error| {
        if error.kind() == io::ErrorKind::InvalidInput {
            SkipReason::Link
        } else {
            SkipReason::Unreadable
        }
    })?;
    if name_count(&file).map_err(|_| SkipReason::Unreadable)? > 1 {
        return Err(SkipReason::Link);
    }
    if let Some(real) = final_path(&file).map_err(|_| SkipReason::Unreadable)? {
        if !real.starts_with(within) {
            return Err(SkipReason::Link);
        }
    }
    let mut bytes = Vec::new();
    let limit = u64::try_from(MAX_NOTE_BYTES)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    file.take(limit)
        .read_to_end(&mut bytes)
        .map_err(|_| SkipReason::Unreadable)?;
    Ok((bytes.len() <= MAX_NOTE_BYTES).then_some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{make_dir_link, TempDir};

    fn scan(root: &Path, limits: &Limits) -> Scan {
        let within = fs::canonicalize(root).unwrap();
        super::scan(root, &within, limits, &AtomicBool::new(false))
    }

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn shown_files(scan: &Scan) -> Vec<&str> {
        scan.files.iter().map(|file| file.shown.as_str()).collect()
    }

    fn reasons(scan: &Scan) -> Vec<(&str, SkipReason)> {
        scan.problems
            .iter()
            .map(|problem| (problem.path.as_str(), problem.reason))
            .collect()
    }

    #[test]
    fn reads_markdown_files_in_every_folder_in_name_order() {
        let dir = TempDir::new("import-walk");
        let root = dir.path();
        write(&root.join("b.md"), b"b");
        write(&root.join("a.MARKDOWN"), b"a");
        write(&root.join("Sub/c.md"), b"c");
        write(&root.join("Sub/Deeper/d.md"), b"d");
        write(&root.join("image.png"), b"png");
        write(&root.join("Sub/notes.txt"), b"txt");
        let scan = scan(root, &Limits::default());
        assert_eq!(
            shown_files(&scan),
            ["Sub/Deeper/d.md", "Sub/c.md", "a.MARKDOWN", "b.md"]
        );
        assert_eq!(scan.files[1].key, "Sub/c.md");
        assert_eq!(scan.files[1].stem, "c");
        assert_eq!(scan.files[1].read.as_deref(), Ok("c"));
        assert_eq!(scan.other_files, 2);
        assert!(scan.problems.is_empty());
        assert!(!scan.cut);
    }

    #[test]
    fn skips_hidden_folders_and_files_without_a_word() {
        let dir = TempDir::new("import-hidden");
        let root = dir.path();
        write(&root.join(".obsidian/workspace.md"), b"x");
        write(&root.join(".git/HEAD.md"), b"x");
        write(&root.join(".trash/old.md"), b"x");
        write(&root.join(".hidden.md"), b"x");
        write(&root.join("kept.md"), b"x");
        #[cfg(windows)]
        {
            let marked = root.join("marked.md");
            write(&marked, b"x");
            let status = std::process::Command::new("attrib")
                .arg("+h")
                .arg(&marked)
                .status()
                .unwrap();
            assert!(status.success());
        }
        let scan = scan(root, &Limits::default());
        assert_eq!(shown_files(&scan), ["kept.md"]);
        assert!(scan.problems.is_empty());
        assert_eq!(scan.other_files, 0);
    }

    #[test]
    fn never_follows_a_link_to_a_folder() {
        let dir = TempDir::new("import-link");
        let root = dir.path().join("vault");
        let outside = dir.path().join("outside");
        write(&outside.join("secret.md"), b"outside");
        write(&root.join("note.md"), b"inside");
        if !make_dir_link(&outside, &root.join("linked")) {
            return;
        }
        let scan = scan(&root, &Limits::default());
        assert_eq!(shown_files(&scan), ["note.md"]);
        assert_eq!(reasons(&scan), [("linked", SkipReason::Link)]);
    }

    #[test]
    fn names_files_too_large_not_text_and_too_deep() {
        let dir = TempDir::new("import-limits");
        let root = dir.path();
        write(&root.join("big.md"), &vec![b'a'; MAX_NOTE_BYTES + 1]);
        write(&root.join("latin1.md"), b"Gr\xFC\xDFe");
        write(&root.join("1/2/3/deep.md"), b"deep");
        let limits = Limits {
            depth: 2,
            ..Limits::default()
        };
        let scan = scan(root, &limits);
        assert_eq!(
            reasons(&scan),
            [
                ("1/2/3", SkipReason::TooDeep),
                ("big.md", SkipReason::TooLarge)
            ]
        );
        assert_eq!(shown_files(&scan), ["latin1.md"]);
        assert_eq!(scan.files[0].read, Err(SkipReason::NotUtf8));
    }

    #[test]
    fn stops_at_the_limits_and_says_so() {
        let dir = TempDir::new("import-budget");
        let root = dir.path();
        for name in ["a.md", "b.md", "c.md"] {
            write(&root.join(name), b"1234");
        }
        let by_files = scan(
            root,
            &Limits {
                files: 2,
                ..Limits::default()
            },
        );
        assert_eq!(shown_files(&by_files), ["a.md", "b.md"]);
        assert_eq!(reasons(&by_files), [("c.md", SkipReason::OverLimit)]);
        assert!(by_files.cut);
        let by_bytes = scan(
            root,
            &Limits {
                bytes: 9,
                ..Limits::default()
            },
        );
        assert_eq!(shown_files(&by_bytes), ["a.md", "b.md"]);
        assert!(by_bytes.cut);
        let by_entries = scan(
            root,
            &Limits {
                entries: 2,
                ..Limits::default()
            },
        );
        assert_eq!(by_entries.files.len(), 2);
        assert!(by_entries.cut);
    }

    #[test]
    fn names_device_names_and_hard_links_and_reads_neither() {
        let dir = TempDir::new("import-names");
        let root = dir.path().join("vault");
        write(&root.join("note.md"), b"note");
        write(&dir.path().join("outside.md"), b"outside");
        let linked = fs::hard_link(dir.path().join("outside.md"), root.join("linked.md")).is_ok();
        let scan = scan(&root, &Limits::default());
        if linked {
            assert_eq!(shown_files(&scan), ["linked.md", "note.md"]);
            assert_eq!(scan.files[0].read, Err(SkipReason::Link));
        }
        assert_eq!(scan.files.last().unwrap().read.as_deref(), Ok("note"));
        // A device name cannot be created as a file on Windows; the check itself is pure.
        assert!(is_reserved_on_windows("CON") && is_reserved_on_windows("nul"));
    }

    #[test]
    fn a_file_whose_handle_resolves_outside_the_folder_is_not_read() {
        let dir = TempDir::new("import-within");
        let root = dir.path().join("vault");
        write(&root.join("Sub/note.md"), b"inside");
        let elsewhere = fs::canonicalize(dir.path().join("vault/Sub")).unwrap();
        // As if the chosen folder were somewhere else: every file then lies outside it.
        let other = dir.path().join("other");
        fs::create_dir_all(&other).unwrap();
        let other = fs::canonicalize(other).unwrap();
        let read = read_within(&elsewhere.join("note.md"), &other);
        if cfg!(windows) {
            assert_eq!(read, Err(SkipReason::Link));
        }
        let inside = fs::canonicalize(&root).unwrap();
        assert_eq!(
            read_within(&elsewhere.join("note.md"), &inside),
            Ok(Some(b"inside".to_vec()))
        );
    }

    #[test]
    fn stops_at_the_next_entry_once_cancelled() {
        let dir = TempDir::new("import-cancel-walk");
        let root = dir.path();
        write(&root.join("a.md"), b"a");
        let within = fs::canonicalize(root).unwrap();
        let scan = super::scan(root, &within, &Limits::default(), &AtomicBool::new(true));
        assert!(scan.cancelled);
        assert!(scan.files.is_empty());
    }

    #[test]
    fn shows_names_without_invisible_or_control_characters() {
        assert_eq!(shown(OsStr::new("a\u{202E}b\u{7}.md")), "ab?.md");
        assert_eq!(shown(OsStr::new("\u{200B}")), "?");
        assert!(is_markdown("x.Md") && is_markdown("x.markdown") && !is_markdown("md"));
    }
}
