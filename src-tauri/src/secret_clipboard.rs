//! Text of a locked note on the clipboard (ADR 0053, "Copy"): kept out of Windows' clipboard
//! history, cloud and monitors, and cleared after [`CLEAR_AFTER`], when the notes lock and when
//! the app ends, but only while it is still ours.
//!
//! Ours is what carries the mark this copy was given: a private clipboard format next to the
//! text, written in the same turn and checked and cleared in one turn again. No copy of the text
//! is kept to compare. Windows' sequence number alone cannot do this: it moves on once more when
//! the clipboard is closed (Windows adds the text's other formats), so it could only be read
//! afterwards, when another program may have copied something of its own already.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hangar_note_core::fsio::lock;

/// How long a copied text stays, as for a recovery code (`shared.rs`).
pub const CLEAR_AFTER: Duration = Duration::from_secs(60);
/// Another program holds the clipboard: tried again this often, this many times.
const RETRY_EVERY: Duration = Duration::from_secs(1);
const RETRIES: u32 = 60;

/// Names neither the text nor what refused it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the text could not be copied")]
pub struct NotCopied;

/// Tells one copy from every other. Not a secret: whoever reads it reads the text as well.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mark([u8; 24]);

impl Mark {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        let mut mark = [0; 24];
        mark[..16].copy_from_slice(&now.to_le_bytes());
        mark[16..20].copy_from_slice(&std::process::id().to_le_bytes());
        mark[20..].copy_from_slice(&COUNT.fetch_add(1, Ordering::Relaxed).to_le_bytes());
        Self(mark)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cleared {
    // Elsewhere nothing is ever copied, so nothing is cleared.
    #[cfg(any(windows, test))]
    Done,
    /// Something else was copied since. Left alone.
    NotOurs,
    /// Another program holds the clipboard.
    Busy,
}

/// The system's clipboard; a fake in the tests, which never touch the person's.
trait Board: Send + Sync {
    /// All or nothing: the text with its mark and every exclusion, or an empty clipboard.
    fn put(&self, text: &str, mark: Mark) -> Result<(), NotCopied>;
    /// Looks and clears without letting go in between.
    fn clear_if(&self, mark: Mark) -> Cleared;
}

struct Copy {
    board: Box<dyn Board>,
    /// The copy that may still be there.
    mark: Mutex<Option<Mark>>,
}

impl Copy {
    /// `None` clears whichever copy is there, else only that one.
    fn clear(&self, only: Option<Mark>) -> Cleared {
        let mut held = lock(&self.mark);
        let Some(mark) = held.filter(|held| only.is_none_or(|only| only == *held)) else {
            return Cleared::NotOurs;
        };
        let cleared = self.board.clear_if(mark);
        if cleared != Cleared::Busy {
            *held = None;
        }
        cleared
    }

    fn clear_later(&self, mark: Mark, after: Duration, retry: Duration) {
        std::thread::sleep(after);
        for _ in 0..RETRIES {
            if self.clear(Some(mark)) != Cleared::Busy {
                return;
            }
            std::thread::sleep(retry);
        }
        eprintln!("hangar-note: the clipboard could not be cleared, another program holds it");
    }
}

/// The one way a locked note's text gets onto the clipboard. Managed state.
pub struct SecretClipboard(Arc<Copy>);

impl Default for SecretClipboard {
    fn default() -> Self {
        Self::with(platform::System)
    }
}

impl SecretClipboard {
    fn with(board: impl Board + 'static) -> Self {
        Self(Arc::new(Copy {
            board: Box::new(board),
            mark: Mutex::new(None),
        }))
    }

    /// Copies `text`, to be cleared after [`CLEAR_AFTER`]. The caller checks afterwards that the
    /// notes are still open and calls [`Self::clear`] if not: a lock meanwhile cleared too early.
    pub fn copy(&self, text: &str) -> Result<(), NotCopied> {
        self.copy_for(text, CLEAR_AFTER, RETRY_EVERY)
    }

    fn copy_for(&self, text: &str, after: Duration, retry: Duration) -> Result<(), NotCopied> {
        let mark = Mark::new();
        {
            let mut held = lock(&self.0.mark);
            self.0.board.put(text, mark)?;
            *held = Some(mark);
        }
        let copy = self.0.clone();
        let timer = std::thread::Builder::new()
            .name("clear-locked-copy".into())
            .spawn(move || copy.clear_later(mark, after, retry));
        if timer.is_err() {
            // Without its end the text does not stay.
            self.clear();
            return Err(NotCopied);
        }
        Ok(())
    }

    /// The notes lock or the app ends. While another program holds the clipboard, the timer of
    /// the copy tries on.
    pub fn clear(&self) {
        let _ = self.0.clear(None);
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    /// The exclusions are not built here yet, so nothing is copied.
    pub struct System;

    impl Board for System {
        fn put(&self, _: &str, _: Mark) -> Result<(), NotCopied> {
            Err(NotCopied)
        }

        fn clear_if(&self, _: Mark) -> Cleared {
            Cleared::NotOurs
        }
    }
}

#[cfg(windows)]
mod platform {
    use clipboard_win::{raw, Clipboard};

    use super::*;

    /// 5 ms apart (`Clipboard::new_attempts`).
    const ATTEMPTS: usize = 20;
    const MARK_FORMAT: &str = "HangarNote.LockedCopy";
    /// Microsoft's formats that keep a clipboard entry out of the history, the cloud and what
    /// clipboard programs collect. The last two want a zero, the first anything.
    pub const EXCLUSIONS: [&str; 3] = [
        "ExcludeClipboardContentFromMonitorProcessing",
        "CanIncludeInClipboardHistory",
        "CanUploadToCloudClipboard",
    ];

    fn format(name: &str) -> Option<u32> {
        raw::register_format(name).map(Into::into)
    }

    fn write(text: &str, mark: Mark) -> Option<()> {
        let mark_format = format(MARK_FORMAT)?;
        // Empties the clipboard first.
        raw::set_string(text).ok()?;
        for name in EXCLUSIONS {
            raw::set_without_clear(format(name)?, &0u32.to_ne_bytes()).ok()?;
        }
        raw::set_without_clear(mark_format, &mark.0).ok()
    }

    pub struct System;

    impl Board for System {
        fn put(&self, text: &str, mark: Mark) -> Result<(), NotCopied> {
            // Held until the end of this function: nobody sees the text without its exclusions.
            let _open = Clipboard::new_attempts(ATTEMPTS).map_err(|_| NotCopied)?;
            write(text, mark).ok_or_else(|| {
                let _ = raw::empty();
                NotCopied
            })
        }

        fn clear_if(&self, mark: Mark) -> Cleared {
            let Ok(_open) = Clipboard::new_attempts(ATTEMPTS) else {
                return Cleared::Busy;
            };
            let mut found = Vec::new();
            let ours = format(MARK_FORMAT).is_some_and(|format| {
                raw::get_vec(format, &mut found).is_ok() && found.starts_with(&mark.0)
            });
            if !ours {
                Cleared::NotOurs
            } else if raw::empty().is_ok() {
                Cleared::Done
            } else {
                Cleared::Busy
            }
        }
    }

    /// The system's calls against a clipboard that is not the person's: each window station has
    /// its own. The test proper runs in a process of its own that moves to a new station first.
    #[cfg(test)]
    mod tests {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::StationsAndDesktops::{
            CreateWindowStationW, GetProcessWindowStation, GetUserObjectInformationW,
            SetProcessWindowStation, UOI_NAME,
        };

        use super::*;

        const CHILD: &str = "HANGAR_NOTE_TEST_OWN_STATION";
        const WINSTA_ALL_ACCESS: u32 = 0x37F;

        fn station() -> String {
            let mut name = [0u16; 128];
            let mut bytes = 0;
            // SAFETY: the handle is this process's own and is not to be closed; the buffer and
            // the length live through the call, and the size passed is the buffer's.
            unsafe {
                let station = GetProcessWindowStation().unwrap();
                GetUserObjectInformationW(
                    HANDLE(station.0),
                    UOI_NAME,
                    Some(name.as_mut_ptr().cast()),
                    size_of_val(&name) as u32,
                    Some(&mut bytes),
                )
                .unwrap();
            }
            let length = (bytes as usize / 2).saturating_sub(1);
            String::from_utf16(&name[..length]).unwrap()
        }

        /// Never `WinSta0`, the person's.
        fn move_to_an_own_station() {
            // SAFETY: a new station without a name or special rights; its handle stays open for
            // the rest of this process.
            unsafe {
                let own = CreateWindowStationW(PCWSTR::null(), 0, WINSTA_ALL_ACCESS, None).unwrap();
                SetProcessWindowStation(own).unwrap();
            }
            let name = station();
            assert!(!name.is_empty() && !name.eq_ignore_ascii_case("WinSta0"));
        }

        #[test]
        fn the_systems_clipboard_on_a_station_of_its_own() {
            let test = "secret_clipboard::platform::tests::child_with_its_own_clipboard";
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([test, "--exact", "--ignored", "--test-threads=1"])
                .env(CHILD, "1")
                .status()
                .unwrap();
            assert!(status.success());
        }

        #[test]
        #[ignore = "started by the_systems_clipboard_on_a_station_of_its_own"]
        fn child_with_its_own_clipboard() {
            if std::env::var_os(CHILD).is_none() {
                return;
            }
            move_to_an_own_station();
            let holds = |name: &str| {
                let _open = Clipboard::new_attempts(ATTEMPTS).unwrap();
                raw::is_format_avail(format(name).unwrap())
            };
            let text = || {
                let _open = Clipboard::new_attempts(ATTEMPTS).unwrap();
                let mut text = Vec::new();
                let _ = raw::get_string(&mut text);
                String::from_utf8(text).unwrap()
            };

            let (first, second) = (Mark::new(), Mark::new());
            System.put("Marker ä 1", first).unwrap();
            assert_eq!(text(), "Marker ä 1");
            for name in EXCLUSIONS {
                assert!(holds(name), "{name}");
            }
            // Another copy of ours, then one of another program: neither is the first one.
            assert_eq!(System.clear_if(second), Cleared::NotOurs);
            assert_eq!(text(), "Marker ä 1");
            assert_eq!(System.clear_if(first), Cleared::Done);
            assert_eq!(text(), "");

            System.put("Marker 2", second).unwrap();
            {
                let _open = Clipboard::new_attempts(ATTEMPTS).unwrap();
                raw::set_string("somebody else's").unwrap();
            }
            assert_eq!(System.clear_if(second), Cleared::NotOurs);
            assert_eq!(text(), "somebody else's");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct State {
        there: Option<(String, Option<Mark>)>,
        busy: u32,
        refuses: bool,
    }

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<State>>);

    impl Board for Fake {
        fn put(&self, text: &str, mark: Mark) -> Result<(), NotCopied> {
            let mut state = lock(&self.0);
            if state.refuses {
                return Err(NotCopied);
            }
            state.there = Some((text.to_owned(), Some(mark)));
            Ok(())
        }

        fn clear_if(&self, mark: Mark) -> Cleared {
            let mut state = lock(&self.0);
            if state.busy > 0 {
                state.busy -= 1;
                return Cleared::Busy;
            }
            if state.there.as_ref().and_then(|(_, mark)| *mark) != Some(mark) {
                return Cleared::NotOurs;
            }
            state.there = None;
            Cleared::Done
        }
    }

    impl Fake {
        fn text(&self) -> Option<String> {
            lock(&self.0).there.as_ref().map(|(text, _)| text.clone())
        }

        fn becomes_empty(&self) -> bool {
            for _ in 0..2_000 {
                if self.text().is_none() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        }
    }

    const SOON: Duration = Duration::from_millis(20);
    const NEVER: Duration = Duration::from_secs(600);

    fn board() -> (Fake, SecretClipboard) {
        let fake = Fake::default();
        (fake.clone(), SecretClipboard::with(fake))
    }

    #[test]
    fn a_copy_goes_by_itself() {
        let (fake, clipboard) = board();
        clipboard.copy_for("one", SOON, SOON).unwrap();
        assert!(fake.becomes_empty());
        assert_eq!(*lock(&clipboard.0.mark), None);
    }

    #[test]
    fn locking_and_quitting_clear_at_once() {
        let (fake, clipboard) = board();
        clipboard.copy_for("one", NEVER, NEVER).unwrap();
        clipboard.clear();
        assert_eq!(fake.text(), None);
    }

    #[test]
    fn what_somebody_else_copied_stays() {
        let (fake, clipboard) = board();
        clipboard.copy_for("one", NEVER, NEVER).unwrap();
        // The very same text, but not our copy.
        lock(&fake.0).there = Some(("one".into(), None));
        clipboard.clear();
        assert_eq!(fake.text().as_deref(), Some("one"));
    }

    #[test]
    fn an_earlier_copys_timer_leaves_the_later_one() {
        let (fake, clipboard) = board();
        clipboard.copy_for("one", NEVER, NEVER).unwrap();
        let first = lock(&clipboard.0.mark).unwrap();
        clipboard.copy_for("two", NEVER, NEVER).unwrap();
        clipboard.0.clear_later(first, Duration::ZERO, SOON);
        assert_eq!(fake.text().as_deref(), Some("two"));
        clipboard.clear();
        assert_eq!(fake.text(), None);
    }

    #[test]
    fn a_held_clipboard_is_tried_again() {
        let (fake, clipboard) = board();
        lock(&fake.0).busy = 3;
        clipboard.copy_for("one", SOON, SOON).unwrap();
        // Locking comes first and finds it held: the copy is not forgotten.
        clipboard.clear();
        assert!(lock(&clipboard.0.mark).is_some());
        assert!(fake.becomes_empty());
    }

    #[test]
    fn a_refused_copy_leaves_nothing_to_clear() {
        let (fake, clipboard) = board();
        lock(&fake.0).refuses = true;
        assert_eq!(clipboard.copy("one"), Err(NotCopied));
        assert_eq!(*lock(&clipboard.0.mark), None);
        assert!(!NotCopied.to_string().contains("one"));
    }
}
