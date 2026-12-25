//! Images are someone else's content and their decoder is native code, so they are read in a short
//! lived process of this program (ADR 0051): the image goes in on stdin, the text comes back on
//! stdout, the exit code says how it went. The process runs without a window in a job with a
//! memory limit, is ended after [`LIMITS`]' time or when it says too much, and only one runs at a
//! time. A crash costs that image, a reader that does not come back in time gets one more try,
//! and the app stays. The process is no sandbox: it runs with the person's rights.

use std::io::{self, Read as _, Write as _};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::fsio::lock;
use crate::image_text::Unread;
use crate::vault::proctree::Tree;

/// The first argument that makes a start of this program such a reader.
pub const ARG: &str = "--hn-read-image-text";

pub const EXIT_TEXT: u8 = 0;
pub const EXIT_NO_LANGUAGE: u8 = 3;
pub const EXIT_FAILED: u8 = 4;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub time: Duration,
    /// Bytes of text taken back.
    pub output: usize,
    /// Bytes of memory the process may use.
    pub memory: usize,
}

pub const LIMITS: Limits = Limits {
    time: Duration::from_secs(20),
    output: 1024 * 1024,
    memory: 768 * 1024 * 1024,
};

/// Why a reading brought no text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// No installed language can be recognized.
    NoLanguage,
    /// The process could not be started.
    NotStarted,
    /// The reader did not come back in time (it hangs, or the computer slept).
    TimedOut,
    /// The image could not be read: the reader said so, crashed or said too much.
    Image,
}

impl From<Failure> for Unread {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Image => Self::Image,
            Failure::NoLanguage | Failure::NotStarted => Self::NotNow,
            Failure::TimedOut => Self::NoAnswer,
        }
    }
}

/// One reader at a time.
static ONE: Mutex<()> = Mutex::new(());

/// Runs `command` with `input` on its stdin and takes back its text.
pub fn read_with(mut command: Command, input: Vec<u8>, limits: Limits) -> Result<String, Failure> {
    let _one = lock(&ONE);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let (mut child, tree) =
        Tree::spawn_within(&mut command, limits.memory).map_err(|_| Failure::NotStarted)?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        tree.terminate(&mut child);
        return Err(Failure::NotStarted);
    };
    // Threads of their own, so a reader that neither takes nor gives never blocks the wait.
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let reader = std::thread::spawn(move || -> io::Result<Vec<u8>> {
        let mut text = Vec::new();
        stdout
            .take(limits.output as u64 + 1)
            .read_to_end(&mut text)?;
        Ok(text)
    });
    let started = Instant::now();
    // `None`: it did not come back.
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status.code()),
            Ok(None) if started.elapsed() < limits.time => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) | Err(_) => break None,
        }
    };
    // Ends a hanging one, and whatever an ended one left behind.
    tree.terminate(&mut child);
    // Closes the job, which ends what is left in it; elsewhere there is nothing to close.
    #[cfg(windows)]
    drop(tree);
    let _ = writer.join();
    let text = reader.join().ok().and_then(Result::ok);
    let code = ended.ok_or(Failure::TimedOut)?;
    match (code.and_then(|code| u8::try_from(code).ok()), text) {
        (Some(EXIT_TEXT), Some(text)) if text.len() <= limits.output => {
            String::from_utf8(text).map_err(|_| Failure::Image)
        }
        (Some(EXIT_NO_LANGUAGE), _) => Err(Failure::NoLanguage),
        _ => Err(Failure::Image),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMMY: &str = "HANGAR_NOTE_TEST_READER";

    /// The stand-in reader: this test binary started again. A normal test run does nothing here.
    #[test]
    fn stand_in() {
        let Ok(behaviour) = std::env::var(DUMMY) else {
            return;
        };
        match behaviour.as_str() {
            "crash" => std::process::abort(),
            "hang" => std::thread::sleep(Duration::from_secs(60)),
            "flood" => {
                let _ = io::stdout().write_all(&vec![b'x'; 200_000]);
            }
            "take-64" => take(64 << 20),
            "take-1024" => take(1024 << 20),
            "no-language" => std::process::exit(i32::from(EXIT_NO_LANGUAGE)),
            _ => {
                let mut input = Vec::new();
                let _ = io::stdin().read_to_end(&mut input);
                let _ = io::stdout().write_all(&input);
            }
        }
        let _ = io::stdout().flush();
        std::process::exit(0);
    }

    /// Asks for committed memory and says whether it got it.
    fn take(bytes: usize) {
        let got = Vec::<u8>::new().try_reserve_exact(bytes).is_ok();
        let _ = io::stdout().write_all(if got { b"got-memory" } else { b"no-memory" });
    }

    fn run(behaviour: &str) -> Result<String, Failure> {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "ocr_child::tests::stand_in", "--nocapture", "-q"])
            .env(DUMMY, behaviour);
        let limits = Limits {
            time: Duration::from_secs(5),
            output: 100_000,
            memory: LIMITS.memory,
        };
        read_with(command, b"marker-r1".to_vec(), limits)
    }

    #[cfg(windows)]
    #[test]
    fn a_reader_gets_no_memory_beyond_its_limit() {
        assert!(run("take-64").unwrap().contains("got-memory"));
        assert!(run("take-1024").unwrap().contains("no-memory"));
    }

    #[test]
    fn a_reader_that_crashes_hangs_or_says_too_much_costs_only_its_image() {
        assert!(run("echo").unwrap().contains("marker-r1"));
        assert_eq!(run("crash"), Err(Failure::Image));
        assert_eq!(run("flood"), Err(Failure::Image));
        assert_eq!(run("no-language"), Err(Failure::NoLanguage));
        let started = Instant::now();
        assert_eq!(run("hang"), Err(Failure::TimedOut));
        assert!(started.elapsed() < Duration::from_secs(30));
    }
}
