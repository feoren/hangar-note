//! A note from the clipboard (ADR 0017): a key combination turns the text on the clipboard into a
//! new private note at once, with the program in front and the time in its heading, the way a
//! captured text becomes one (`capture.rs`, the same heading, title and size limit).
//!
//! Only the clipboard is read, never the marked text of another program: that would mean sending
//! Ctrl+C into it, input the person did not type. Only text counts; an image or files on the
//! clipboard, an empty or blank text or one above [`MAX_CLIP_BYTES`] make no note. The program's
//! name comes from `foreground.rs`, never from a window title, which can carry what the window
//! shows.
//!
//! A clipboard a password manager marked as private is not read at all (security review N2): on
//! Windows such programs put `ExcludeClipboardContentFromMonitorProcessing` beside the text, or
//! `CanIncludeInClipboardHistory` with the value 0, the formats Windows' clipboard history and
//! cloud clipboard honor. Such a clipboard makes no note, and its text is never read.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::capture::{self, LocalTime};
use crate::fsio::lock;
use crate::i18n::{Key, Language, Translator};
use crate::meta::NoteColor;
use crate::service::{NotesService, ServiceError};

/// The most text one note from the clipboard takes: a captured text's limit.
pub const MAX_CLIP_BYTES: usize = crate::cli::MAX_CAPTURE_BYTES;
/// Presses of the inbox's combination closer together than this are one: a bounce, never two
/// things copied one after the other (ADR 0068).
pub const INBOX_GAP: Duration = Duration::from_millis(250);
/// Presses of the key combination closer together than this are one, so a bounce or a held key
/// never makes two notes of the same text.
pub const CLIP_GAP: Duration = Duration::from_secs(1);

/// Why the clipboard made no note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipRefusal {
    /// Nothing but white space.
    Empty,
    /// No text on the clipboard: an image, files, or nothing at all.
    NotText,
    /// More than [`MAX_CLIP_BYTES`].
    TooLarge,
    /// The program that copied it marked it as private (a password manager).
    Excluded,
    /// The clipboard changed between the look at its marks and the reading of its text, so the
    /// text read may not be the one looked at.
    Changed,
}

/// Whether the clipboard stayed the same from before its marks were looked at to after its text
/// was read: the same sequence number (`GetClipboardSequenceNumber`) both times. Without one
/// (other platforms, which have no marks to honor either) it counts as the same.
pub fn unchanged(before: Option<u32>, after: Option<u32>) -> bool {
    before == after
}

/// The clipboard's sequence number now (Windows); `None` elsewhere.
pub fn clipboard_sequence() -> Option<u32> {
    #[cfg(windows)]
    {
        // SAFETY: plain call without arguments; it only reads a counter of the window station.
        Some(unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() })
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Whether the clipboard may be read, before its text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipPrivacy {
    /// No mark: the text may be read.
    Open,
    /// Marked as private by the program that copied it.
    Excluded,
    /// The marks could not be read (another program holds the clipboard open): nothing is made.
    Unreadable,
}

/// The privacy of a clipboard from its marks: `exclude` whether
/// `ExcludeClipboardContentFromMonitorProcessing` is there; `history` the value of
/// `CanIncludeInClipboardHistory`: `None` without it, `Some(None)` when it is there but could not
/// be read, else its DWORD. Present but unreadable counts as unreadable, never as open.
pub fn privacy_of(exclude: bool, history: Option<Option<u32>>) -> ClipPrivacy {
    match (exclude, history) {
        (true, _) | (false, Some(Some(0))) => ClipPrivacy::Excluded,
        (false, Some(None)) => ClipPrivacy::Unreadable,
        (false, None | Some(Some(_))) => ClipPrivacy::Open,
    }
}

/// What the clipboard holds as far as a note is concerned: its text, or the reason there is none.
/// `read` reads the text and is called only for a clipboard that may be read.
pub fn judge(
    privacy: ClipPrivacy,
    read: impl FnOnce() -> Option<String>,
) -> Result<String, ClipRefusal> {
    match privacy {
        ClipPrivacy::Excluded => return Err(ClipRefusal::Excluded),
        ClipPrivacy::Unreadable => return Err(ClipRefusal::NotText),
        ClipPrivacy::Open => {}
    }
    let text = read().ok_or(ClipRefusal::NotText)?;
    if text.len() > MAX_CLIP_BYTES {
        return Err(ClipRefusal::TooLarge);
    }
    if text.trim().is_empty() {
        return Err(ClipRefusal::Empty);
    }
    Ok(text)
}

/// What the heading names: the program in front when the keys were pressed, else the word
/// "Clipboard" in `language` (English without one), never the notes area's name, which would
/// read as if the text came from there.
pub fn source_label(program: Option<String>, language: Option<&str>) -> String {
    program.unwrap_or_else(|| {
        let language = language
            .and_then(Language::from_code)
            .unwrap_or(Language::En);
        Translator::new(language)
            .t(Key::NotesClipboardSource)
            .to_owned()
    })
}

/// The note of `text` in General, worded in `language`, in `color`, at `time`: the capture's
/// way (`crate::capture_note`), so heading, title and the automatic title are the same. Answers
/// its ID; the note is on disk when this returns.
pub fn clipboard_note(
    service: &NotesService,
    program: Option<String>,
    text: &str,
    language: Option<&str>,
    color: NoteColor,
    time: LocalTime,
) -> Result<String, ServiceError> {
    let source = source_label(program, language);
    // The program's name was checked by the rule of a title (`foreground.rs`); the fallback is
    // the app's own text. Checked once more so the heading never breaks.
    let source = capture::validate_source(&source).ok();
    let (id, _) = crate::capture_note(
        service,
        None,
        source.as_deref(),
        text,
        language,
        color,
        time,
    )?;
    Ok(id)
}

/// Whether this platform offers the note from the clipboard at all. Not on Linux (ADR 0035): a
/// password manager marks its clipboard there with the target `x-kde-passwordManagerHint`, which
/// only the X server's clipboard owner can be asked for, with a selection request of our own, and
/// that can be checked neither under Wayland (the clipboard is bridged to XWayland only while an
/// X11 program has the focus) nor without a real desktop. The text is never read unchecked, so
/// the function stays off there until the check is built and tried.
pub const fn available() -> bool {
    !cfg!(target_os = "linux")
}

/// The privacy marks of the clipboard now (Windows); elsewhere there are none to honor, except
/// on Linux, where they cannot be read and the clipboard counts as unreadable (see [`available`]).
pub fn clipboard_privacy() -> ClipPrivacy {
    #[cfg(windows)]
    {
        platform::privacy()
    }
    #[cfg(target_os = "linux")]
    {
        ClipPrivacy::Unreadable
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        ClipPrivacy::Open
    }
}

#[cfg(windows)]
mod platform {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        RegisterClipboardFormatW,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    use super::{privacy_of, ClipPrivacy};

    const EXCLUDE: &str = "ExcludeClipboardContentFromMonitorProcessing";
    const HISTORY: &str = "CanIncludeInClipboardHistory";

    /// The format's number, `None` when it cannot be registered.
    fn format(name: &str) -> Option<u32> {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` is a NUL-terminated wide string living for the call.
        let format = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
        (format != 0).then_some(format)
    }

    /// Whether the clipboard holds `format`; asks without opening it.
    fn available(format: u32) -> bool {
        // SAFETY: plain call with a format number.
        unsafe { IsClipboardFormatAvailable(format) != 0 }
    }

    /// Closes the clipboard when dropped, so every way out of `history_value` closes it.
    struct Opened;

    impl Drop for Opened {
        fn drop(&mut self) {
            // SAFETY: only built after `OpenClipboard` succeeded on this thread.
            unsafe { CloseClipboard() };
        }
    }

    /// The DWORD of `format`, `None` when the clipboard cannot be opened or the value read.
    fn history_value(format: u32) -> Option<u32> {
        // SAFETY: plain call; a null owner opens it for this thread.
        if unsafe { OpenClipboard(std::ptr::null_mut()) } == 0 {
            return None;
        }
        let _opened = Opened;
        // SAFETY: the clipboard is open on this thread; the handle belongs to the clipboard and
        // is only locked and unlocked here, never freed.
        let handle = unsafe { GetClipboardData(format) };
        if handle.is_null() {
            return None;
        }
        // SAFETY: `handle` is a global memory handle the clipboard owns, alive while it is open.
        let size = unsafe { GlobalSize(handle) };
        if size < 4 {
            return None;
        }
        // SAFETY: as above; a null pointer means the lock failed.
        let data = unsafe { GlobalLock(handle) };
        if data.is_null() {
            return None;
        }
        // SAFETY: `data` points to at least `size` (>= 4) bytes while locked; read unaligned,
        // since nothing promises the DWORD's alignment.
        let value = unsafe { std::ptr::read_unaligned(data.cast::<u32>()) };
        // SAFETY: unlocks the lock taken above, once.
        unsafe { GlobalUnlock(handle) };
        Some(value)
    }

    pub fn privacy() -> ClipPrivacy {
        let exclude = format(EXCLUDE).is_some_and(available);
        let history = format(HISTORY)
            .filter(|&format| available(format))
            .map(history_value);
        privacy_of(exclude, history)
    }
}

/// Lets one press through per [`CLIP_GAP`].
#[derive(Debug, Default)]
pub struct ClipGate(Mutex<Option<Instant>>);

impl ClipGate {
    /// Whether the press at `now` may act; a refused one does not move the gap.
    pub fn pass(&self, now: Instant) -> bool {
        self.pass_after(now, CLIP_GAP)
    }

    /// [`Self::pass`] with a gap of its own.
    pub fn pass_after(&self, now: Instant, gap: Duration) -> bool {
        let mut last = lock(&self.0);
        if last.is_some_and(|at| now.saturating_duration_since(at) < gap) {
            return false;
        }
        *last = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    /// ADR 0035: on Linux nothing is read, because the password manager mark cannot be checked.
    #[cfg(target_os = "linux")]
    #[test]
    fn linux_never_reads_an_unchecked_clipboard() {
        assert!(!super::available());
        assert_eq!(super::clipboard_privacy(), super::ClipPrivacy::Unreadable);
        let mut read = false;
        let judged = super::judge(super::clipboard_privacy(), || {
            read = true;
            Some("text".into())
        });
        assert_eq!(judged, Err(super::ClipRefusal::NotText));
        assert!(!read);
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn other_platforms_offer_the_note_from_the_clipboard() {
        assert!(super::available());
    }

    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use super::*;
    use crate::categories::CategoryStore;
    use crate::meta::{MetaStore, MetaWrites};
    use crate::notes::{NoteFolder, NotesStore};
    use crate::test_support::TempDir;

    fn service(dir: &TempDir, writable: bool) -> NotesService {
        let store = NotesStore::new(
            &dir.path().join("notes"),
            Arc::new(AtomicBool::new(writable)),
        );
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let categories =
            CategoryStore::open(&dir.path().join("categories.json"), MetaWrites::Allowed);
        let (marks, templates) = crate::test_support::own_stores(dir.path());
        NotesService::new(store, meta, categories, marks, templates)
    }

    const AT: LocalTime = LocalTime {
        year: 2026,
        second: 0,
        month: 11,
        day: 29,
        hour: 14,
        minute: 32,
    };

    #[test]
    fn only_text_within_the_limit_makes_a_note() {
        let open = |text: Option<String>| judge(ClipPrivacy::Open, || text);
        assert_eq!(open(Some("marker-clip".into())), Ok("marker-clip".into()));
        assert_eq!(open(None), Err(ClipRefusal::NotText));
        for blank in ["", "  ", "\r\n\t", "\u{3000}"] {
            assert_eq!(
                open(Some(blank.into())),
                Err(ClipRefusal::Empty),
                "{blank:?}"
            );
        }
        let fits = "ä".repeat(MAX_CLIP_BYTES / 2);
        assert_eq!(open(Some(fits.clone())), Ok(fits));
        assert_eq!(
            open(Some("x".repeat(MAX_CLIP_BYTES + 1))),
            Err(ClipRefusal::TooLarge)
        );
    }

    /// A clipboard replaced between the look at its marks and the reading makes no note.
    #[test]
    fn a_clipboard_that_changed_while_it_was_read_makes_no_note() {
        assert!(unchanged(Some(41), Some(41)));
        assert!(!unchanged(Some(41), Some(42)));
        assert!(!unchanged(Some(41), None));
        assert!(!unchanged(None, Some(41)));
        // Other platforms have no sequence number and no marks: always the same.
        assert!(unchanged(None, None));
    }

    /// Security review N2: a clipboard a password manager marked is never read.
    #[test]
    fn a_private_clipboard_is_not_read_and_makes_no_note() {
        assert_eq!(privacy_of(false, None), ClipPrivacy::Open);
        assert_eq!(privacy_of(false, Some(Some(1))), ClipPrivacy::Open);
        assert_eq!(privacy_of(true, None), ClipPrivacy::Excluded);
        assert_eq!(privacy_of(true, Some(Some(1))), ClipPrivacy::Excluded);
        assert_eq!(privacy_of(false, Some(Some(0))), ClipPrivacy::Excluded);
        assert_eq!(privacy_of(false, Some(None)), ClipPrivacy::Unreadable);
        let mut read = false;
        assert_eq!(
            judge(ClipPrivacy::Excluded, || {
                read = true;
                Some("marker-secret".into())
            }),
            Err(ClipRefusal::Excluded)
        );
        assert!(!read, "the text of a private clipboard is never read");
        assert_eq!(
            judge(ClipPrivacy::Unreadable, || {
                read = true;
                Some("marker-secret".into())
            }),
            Err(ClipRefusal::NotText)
        );
        assert!(!read);
    }

    #[test]
    fn the_heading_names_the_program_or_the_clipboard() {
        assert_eq!(source_label(Some("Notepad".into()), Some("de")), "Notepad");
        assert_eq!(source_label(None, Some("de")), "Zwischenablage");
        assert_eq!(source_label(None, None), "Clipboard");
        assert_eq!(source_label(None, Some("xx")), "Clipboard");
    }

    #[test]
    fn the_note_lands_in_general_with_heading_and_title_of_a_capture() {
        let dir = TempDir::new("clip-note");
        let service = service(&dir, true);
        let id = clipboard_note(
            &service,
            Some("Editor_X".into()),
            "marker-clip-41\r\nsecond line",
            Some("de"),
            NoteColor::Mint,
            AT,
        )
        .unwrap();
        let general = NoteFolder::general();
        let note = service.open_note(&general, &id).unwrap();
        assert_eq!(
            note.text,
            "_Aus Editor\\_X, 29. Nov., 14:32_\n\n```\nmarker-clip-41\nsecond line\n```\n"
        );
        assert_eq!(note.title, "Aus Editor_X, 29. Nov., 14:32");
        assert_eq!(note.color, NoteColor::Mint);
        assert!(note.auto_titled);
        // Without a program the heading names the clipboard, never "Private".
        let id = clipboard_note(&service, None, "x", Some("en"), NoteColor::Lemon, AT).unwrap();
        assert_eq!(
            service.open_note(&general, &id).unwrap().title,
            "From Clipboard, Nov 29, 02:32 PM"
        );
    }

    #[test]
    fn read_only_makes_no_note() {
        let dir = TempDir::new("clip-note-read-only");
        let service = service(&dir, false);
        let error = clipboard_note(&service, None, "x", None, NoteColor::Lemon, AT).unwrap_err();
        assert_eq!(error.code(), crate::notes::READ_ONLY_CODE);
    }

    #[test]
    fn one_press_per_gap() {
        let gate = ClipGate::default();
        let start = Instant::now();
        assert!(gate.pass(start));
        assert!(!gate.pass(start + Duration::from_millis(400)));
        assert!(!gate.pass(start + Duration::from_millis(999)));
        assert!(gate.pass(start + CLIP_GAP));
        // The inbox takes a second thing copied right after the first.
        let inbox = ClipGate::default();
        assert!(inbox.pass_after(start, INBOX_GAP));
        assert!(!inbox.pass_after(start + Duration::from_millis(100), INBOX_GAP));
        assert!(inbox.pass_after(start + INBOX_GAP, INBOX_GAP));
    }
}
