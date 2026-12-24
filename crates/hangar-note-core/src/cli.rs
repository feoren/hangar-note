//! The command line (ADR 0002, "Detection and start"). Hangar starts Hangar Note as an argv array:
//!
//! ```text
//! hangar-note                                   opens the app (the notes area)
//! hangar-note open [--folder <path>] [--note <id>]
//! hangar-note open --shared --folder <path> --note <id>   a shared project note (ADR 0021)
//! hangar-note quick [--folder <path>]
//! hangar-note capture [--folder <path>] [--source <name>]   text on stdin, at most 1 MiB
//! hangar-note new [--folder <path>]             a new, empty note (ADR 0012, Hangar's ADR 0037)
//! ```
//!
//! Pure parsing; `main.rs` and the single-instance handler act on the result.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::channel::{ClientError, ErrorCode};

/// The most text `capture` takes from stdin (Hangar's note size limit).
pub const MAX_CAPTURE_BYTES: usize = 1024 * 1024;

/// Exit codes of the command line. `capture` exits 0 only once the running app confirmed the
/// text, with a proven answer (ADR 0002, security review N4).
pub const EXIT_FAILED: u8 = 1;
/// A wrong command line, or more than 1 MiB of text or no UTF-8 on stdin.
pub const EXIT_USAGE: u8 = 2;
/// The notes are read only (another Hangar Note writes them, or the folder cannot be locked): the
/// text was not saved.
pub const EXIT_READ_ONLY: u8 = 3;
/// A Hangar Note runs but did not take the text (no proven answer, or it got the arguments only).
pub const EXIT_NOT_DELIVERED: u8 = 4;

pub const READ_ONLY_MESSAGE: &str =
    "the notes are read only (another Hangar Note writes them); the text was not saved";
pub const NOT_DELIVERED_MESSAGE: &str =
    "Hangar Note is running but did not take the text over its local channel; the text was not saved";
pub const UNCONFIRMED_MESSAGE: &str =
    "Hangar Note did not confirm the text; it may not have been saved";

/// What `capture` does after it tried the running app's channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureStep {
    /// The app confirmed the text: exit 0.
    Delivered,
    /// No app answered with a valid proof: this process becomes the app and keeps the text.
    StartApp,
    /// Exit with `code` and `message`; the text did not arrive (or may not have).
    Fail { code: u8, message: String },
}

/// Pure, so every way a capture can end is testable without a running app.
pub fn capture_step(result: &Result<(), ClientError>) -> CaptureStep {
    let fail = |code: u8, message: &str| CaptureStep::Fail {
        code,
        message: message.to_owned(),
    };
    match result {
        Ok(()) => CaptureStep::Delivered,
        Err(ClientError::NotRunning | ClientError::NotProven) => CaptureStep::StartApp,
        Err(ClientError::Refused(code)) if code == ErrorCode::ReadOnly.as_str() => {
            fail(EXIT_READ_ONLY, READ_ONLY_MESSAGE)
        }
        Err(ClientError::Refused(code)) => fail(
            EXIT_FAILED,
            &format!("Hangar Note refused the text ({code}); it was not saved"),
        ),
        Err(ClientError::Unconfirmed) => fail(EXIT_NOT_DELIVERED, UNCONFIRMED_MESSAGE),
        Err(ClientError::Io(error)) => fail(
            EXIT_FAILED,
            &format!("the local channel failed ({error}); the text was not saved"),
        ),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliCommand {
    /// No command: open the app.
    Start,
    Open {
        folder: Option<PathBuf>,
        note: Option<String>,
    },
    /// `open --shared`: the shared project note `note` (a vault note's id, checked and lower
    /// cased) of the working folder `folder`, on its page in the notes area (ADR 0021).
    OpenShared {
        folder: PathBuf,
        note: String,
    },
    Quick {
        folder: Option<PathBuf>,
    },
    /// Without `folder`: a new, empty sticky note in General, in front with the cursor in it
    /// (ADR 0012), what the "New note" shortcut, the jump list and the global shortcut start; the
    /// notes area stays as it is. With `folder`: a new, empty private note of that project in the
    /// notes area, the cursor in its text (Hangar's notes panel, its ADR 0037).
    New {
        folder: Option<PathBuf>,
    },
    /// The note of today in the notes area (ADR 0015): found again, or a new one that exists
    /// once the person writes in it.
    Today,
    /// Text on stdin; without `folder` it lands in General. `source`, checked by
    /// [`crate::capture::validate_source`], names its origin in the heading instead of the folder.
    Capture {
        folder: Option<PathBuf>,
        source: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CliError {
    #[error("Unknown command {0:?}; expected open, quick, capture, new or today")]
    UnknownCommand(String),
    #[error("Unknown option {0:?}")]
    UnknownOption(String),
    #[error("{0} needs a value")]
    MissingValue(&'static str),
    #[error("{0} is given twice")]
    Repeated(&'static str),
    #[error("--folder must be an absolute path")]
    RelativeFolder,
    #[error("--folder must be a folder on this computer, not a network or device path")]
    NetworkFolder,
    #[error("--shared needs --folder and --note")]
    SharedIncomplete,
    #[error("--note must be the id of a shared note")]
    InvalidSharedNote,
    #[error("--source must be 1 to 200 characters without control characters")]
    InvalidSource,
    #[error("An argument is not valid Unicode")]
    NotUnicode,
}

/// At most this many characters of a refused argument reach the log.
pub const LOGGED_ARGUMENT_CHARS: usize = 32;

impl CliError {
    /// The error as the log of a running app shows it for a command line forwarded by a second
    /// start (security review H3): a refused argument comes from another process and may carry
    /// anything, so only its first [`LOGGED_ARGUMENT_CHARS`] characters (escaped) and its length
    /// in characters are named.
    pub fn for_log(&self) -> String {
        let shortened = |arg: &str| {
            let total = arg.chars().count();
            let head: String = arg.chars().take(LOGGED_ARGUMENT_CHARS).collect();
            if total > LOGGED_ARGUMENT_CHARS {
                format!("{head:?}... ({total} characters)")
            } else {
                format!("{head:?} ({total} characters)")
            }
        };
        match self {
            Self::UnknownCommand(arg) => format!(
                "Unknown command {}; expected open, quick, capture, new or today",
                shortened(arg)
            ),
            Self::UnknownOption(arg) => format!("Unknown option {}", shortened(arg)),
            other => other.to_string(),
        }
    }
}

#[derive(Default)]
struct Options {
    folder: Option<PathBuf>,
    source: Option<String>,
    shared: bool,
    note: Option<String>,
}

/// Parses the arguments after the program name.
pub fn parse(args: &[OsString]) -> Result<CliCommand, CliError> {
    let Some(first) = args.first() else {
        return Ok(CliCommand::Start);
    };
    let command = first.to_str().ok_or(CliError::NotUnicode)?;
    let allowed: &[&str] = match command {
        "open" => &["--folder", "--shared", "--note"],
        "quick" => &["--folder"],
        "capture" => &["--folder", "--source"],
        "new" => &["--folder"],
        "today" => &[],
        other => return Err(CliError::UnknownCommand(other.to_owned())),
    };
    let mut options = Options::default();
    let mut rest = args[1..].iter();
    while let Some(arg) = rest.next() {
        let name = arg.to_str().ok_or(CliError::NotUnicode)?;
        if !allowed.contains(&name) {
            return Err(CliError::UnknownOption(name.to_owned()));
        }
        match name {
            "--folder" => {
                let value = rest.next().ok_or(CliError::MissingValue("--folder"))?;
                if options.folder.is_some() {
                    return Err(CliError::Repeated("--folder"));
                }
                let path = PathBuf::from(value);
                if !path.is_absolute() {
                    return Err(CliError::RelativeFolder);
                }
                options.folder = Some(path);
            }
            "--note" => {
                let value = rest.next().ok_or(CliError::MissingValue("--note"))?;
                if options.note.is_some() {
                    return Err(CliError::Repeated("--note"));
                }
                options.note = Some(value.to_str().ok_or(CliError::NotUnicode)?.to_owned());
            }
            "--source" => {
                let value = rest.next().ok_or(CliError::MissingValue("--source"))?;
                if options.source.is_some() {
                    return Err(CliError::Repeated("--source"));
                }
                let value = value.to_str().ok_or(CliError::NotUnicode)?;
                let source =
                    crate::capture::validate_source(value).map_err(|_| CliError::InvalidSource)?;
                options.source = Some(source);
            }
            _ => {
                if options.shared {
                    return Err(CliError::Repeated("--shared"));
                }
                options.shared = true;
            }
        }
    }
    Ok(match command {
        "open" if options.shared => {
            let (Some(folder), Some(note)) = (options.folder, options.note) else {
                return Err(CliError::SharedIncomplete);
            };
            CliCommand::OpenShared {
                folder: local_folder(folder)?,
                note: crate::vault::format::check_id(&note)
                    .map_err(|_| CliError::InvalidSharedNote)?,
            }
        }
        "open" => CliCommand::Open {
            folder: options.folder.map(local_folder).transpose()?,
            note: options.note,
        },
        "quick" => CliCommand::Quick {
            folder: options.folder.map(local_folder).transpose()?,
        },
        "new" => CliCommand::New {
            folder: options.folder.map(local_folder).transpose()?,
        },
        "today" => CliCommand::Today,
        _ => CliCommand::Capture {
            folder: options.folder.map(local_folder).transpose()?,
            source: options.source,
        },
    })
}

/// The folder of every command, which Hangar checks the same way before it starts `new` or
/// `open --shared` (its ADR 0037): absolute (checked while parsing) and on a local drive letter. An
/// allowlist, not a list of share prefixes: `\\?\GLOBALROOT\Device\Mup\...` names a share
/// without any UNC prefix, and a mapped drive letter hides its share behind the letter. Judged
/// without touching the path, since looking at a share hands its host the person's credentials.
fn local_folder(folder: PathBuf) -> Result<PathBuf, CliError> {
    if !crate::access::on_local_disk(&folder) || crate::access::on_network_drive(&folder) {
        return Err(CliError::NetworkFolder);
    }
    Ok(folder)
}

/// The arguments the single-instance plugin hands over: the second process's whole argv, the
/// program name first.
pub fn parse_forwarded(argv: &[String]) -> Result<CliCommand, CliError> {
    let args: Vec<OsString> = argv.iter().skip(1).map(OsString::from).collect();
    parse(&args)
}

/// Reads at most [`MAX_CAPTURE_BYTES`] of UTF-8 text; `None` when there is more or it is no text.
pub fn read_capture(input: impl std::io::Read) -> std::io::Result<Option<String>> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    input
        .take(MAX_CAPTURE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_CAPTURE_BYTES {
        return Ok(None);
    }
    Ok(String::from_utf8(bytes).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    /// Security review H3: a refused forwarded argument is logged cut to its first 32 characters,
    /// at a character boundary, with its length; a short one stays whole.
    #[test]
    fn refused_arguments_are_logged_shortened() {
        let long = format!("{}{}", "ä".repeat(31), "😀marker-tail-4b1");
        let logged = CliError::UnknownOption(long.clone()).for_log();
        let head = format!("{}😀", "ä".repeat(31));
        assert_eq!(
            logged,
            format!(
                "Unknown option {head:?}... ({} characters)",
                long.chars().count()
            )
        );
        assert!(!logged.contains("marker-tail"));
        let logged = CliError::UnknownCommand("marker\u{1b}[2J".into()).for_log();
        assert!(
            logged.contains("\"marker\\u{1b}[2J\" (10 characters)"),
            "{logged}"
        );
        assert!(!logged.contains('\u{1b}'));
        assert_eq!(
            CliError::MissingValue("--folder").for_log(),
            "--folder needs a value"
        );
    }

    fn abs() -> &'static str {
        if cfg!(windows) {
            r"C:\Users\Test User\Project"
        } else {
            "/home/test/Project"
        }
    }

    #[test]
    fn the_three_commands_and_their_options() {
        assert_eq!(parse(&[]), Ok(CliCommand::Start));
        assert_eq!(
            parse(&args(&["open"])),
            Ok(CliCommand::Open {
                folder: None,
                note: None
            })
        );
        assert_eq!(
            parse(&args(&["open", "--note", "x", "--folder", abs()])),
            Ok(CliCommand::Open {
                folder: Some(abs().into()),
                note: Some("x".into())
            })
        );
        assert_eq!(
            parse(&args(&["quick", "--folder", abs()])),
            Ok(CliCommand::Quick {
                folder: Some(abs().into())
            })
        );
        assert_eq!(
            parse(&args(&["capture", "--folder", abs()])),
            Ok(CliCommand::Capture {
                folder: Some(abs().into()),
                source: None
            })
        );
    }

    #[test]
    fn anything_unexpected_is_refused() {
        assert_eq!(
            parse(&args(&["delete"])),
            Err(CliError::UnknownCommand("delete".into()))
        );
        assert_eq!(
            parse(&args(&["quick", "--note", "x"])),
            Err(CliError::UnknownOption("--note".into()))
        );
        assert_eq!(
            parse(&args(&["capture", "--shared"])),
            Err(CliError::UnknownOption("--shared".into()))
        );
        assert_eq!(
            parse(&args(&["open", "--folder"])),
            Err(CliError::MissingValue("--folder"))
        );
        assert_eq!(
            parse(&args(&["open", "--folder", "relative"])),
            Err(CliError::RelativeFolder)
        );
        assert_eq!(
            parse(&args(&["open", "--shared", "--shared"])),
            Err(CliError::Repeated("--shared"))
        );
        assert_eq!(
            parse(&args(&["open", "--folder", abs(), "--folder", abs()])),
            Err(CliError::Repeated("--folder"))
        );
    }

    /// Contract 1 after 0.2.0: `--folder` is optional for `capture` (General without it), and
    /// `--source` names the origin by the rule of a title; a wrong one is a wrong command line
    /// (exit 2 in `main.rs`, like every [`CliError`]).
    #[test]
    fn capture_takes_an_optional_folder_and_a_checked_source() {
        assert_eq!(
            parse(&args(&["capture"])),
            Ok(CliCommand::Capture {
                folder: None,
                source: None
            })
        );
        assert_eq!(
            parse(&args(&["capture", "--source", " Daily review\u{200B} "])),
            Ok(CliCommand::Capture {
                folder: None,
                source: Some("Daily review".into())
            })
        );
        assert_eq!(
            parse(&args(&[
                "capture",
                "--source",
                "Claude Code",
                "--folder",
                abs()
            ])),
            Ok(CliCommand::Capture {
                folder: Some(abs().into()),
                source: Some("Claude Code".into())
            })
        );
        let longest = "ä".repeat(crate::notes::MAX_TITLE_CHARS);
        assert_eq!(
            parse(&args(&["capture", "--source", &longest])),
            Ok(CliCommand::Capture {
                folder: None,
                source: Some(longest.clone())
            })
        );
        for wrong in [
            String::new(),
            "  ".to_owned(),
            format!("{longest}x"),
            "a\nb".to_owned(),
            "a\u{1b}b".to_owned(),
            "a\u{2028}b".to_owned(),
            "a\u{2029}b".to_owned(),
        ] {
            assert_eq!(
                parse(&args(&["capture", "--source", &wrong])),
                Err(CliError::InvalidSource),
                "{wrong:?}"
            );
        }
        assert_eq!(
            parse(&args(&["capture", "--source"])),
            Err(CliError::MissingValue("--source"))
        );
        assert_eq!(
            parse(&args(&["capture", "--source", "a", "--source", "b"])),
            Err(CliError::Repeated("--source"))
        );
        for command in ["open", "quick"] {
            assert_eq!(
                parse(&args(&[command, "--source", "a"])),
                Err(CliError::UnknownOption("--source".into()))
            );
        }
        // A capture forwarded to the running app parses the same way.
        let argv = vec!["hangar-note".to_owned(), "capture".to_owned()];
        assert_eq!(
            parse_forwarded(&argv),
            Ok(CliCommand::Capture {
                folder: None,
                source: None
            })
        );
    }

    /// ADR 0012: `new` takes only `--folder` (Hangar's ADR 0037), and a second start forwards it
    /// like the others.
    #[test]
    fn new_takes_only_a_folder() {
        assert_eq!(parse(&args(&["new"])), Ok(CliCommand::New { folder: None }));
        assert_eq!(
            parse(&args(&["new", "--folder", abs()])),
            Ok(CliCommand::New {
                folder: Some(abs().into())
            })
        );
        for option in ["--note", "--source", "--shared"] {
            assert_eq!(
                parse(&args(&["new", option, abs()])),
                Err(CliError::UnknownOption(option.into()))
            );
        }
        assert_eq!(
            parse(&args(&["new", "--folder"])),
            Err(CliError::MissingValue("--folder"))
        );
        assert_eq!(
            parse(&args(&["new", "--folder", "relative"])),
            Err(CliError::RelativeFolder)
        );
        assert_eq!(
            parse(&args(&["new", "--folder", abs(), "--folder", abs()])),
            Err(CliError::Repeated("--folder"))
        );
        let argv = vec![
            r"C:\Program Files\Hangar Note\hangar-note.exe".to_owned(),
            "new".to_owned(),
        ];
        assert_eq!(parse_forwarded(&argv), Ok(CliCommand::New { folder: None }));
        let argv = vec![
            "hangar-note".to_owned(),
            "new".to_owned(),
            "--folder".to_owned(),
            abs().to_owned(),
        ];
        assert_eq!(
            parse_forwarded(&argv),
            Ok(CliCommand::New {
                folder: Some(abs().into())
            })
        );
        assert!(CliError::UnknownCommand("x".into())
            .to_string()
            .ends_with("expected open, quick, capture, new or today"));
    }

    const SHARED_ID: &str = "5e6f7a8b-0000-4000-8000-000000000001";

    /// ADR 0021, Hangar's ADR 0037: `open --shared` names a working folder and a vault note's id,
    /// in any order; the id is lower cased; a second start forwards it the same way.
    #[test]
    fn open_shared_names_a_folder_and_a_shared_note() {
        let expected = Ok(CliCommand::OpenShared {
            folder: abs().into(),
            note: SHARED_ID.into(),
        });
        assert_eq!(
            parse(&args(&[
                "open",
                "--shared",
                "--folder",
                abs(),
                "--note",
                SHARED_ID
            ])),
            expected
        );
        assert_eq!(
            parse(&args(&[
                "open",
                "--note",
                &SHARED_ID.to_ascii_uppercase(),
                "--folder",
                abs(),
                "--shared"
            ])),
            expected
        );
        let argv: Vec<String> = [
            r"C:\Program Files\Hangar Note\hangar-note.exe",
            "open",
            "--shared",
            "--folder",
            abs(),
            "--note",
            SHARED_ID,
        ]
        .iter()
        .map(|arg| (*arg).to_owned())
        .collect();
        assert_eq!(parse_forwarded(&argv), expected);
    }

    #[test]
    fn open_shared_without_a_folder_or_a_valid_note_is_refused() {
        for incomplete in [
            vec!["open", "--shared"],
            vec!["open", "--shared", "--folder", abs()],
            vec!["open", "--shared", "--note", SHARED_ID],
        ] {
            assert_eq!(
                parse(&args(&incomplete)),
                Err(CliError::SharedIncomplete),
                "{incomplete:?}"
            );
        }
        for wrong in [
            "x",
            "",
            "5e6f7a8b000040008000000000000001",
            "5e6f7a8b-0000-4000-8000-00000000000",
            "../5e6f7a8b-0000-4000-8000-000000001",
            "5e6f7a8b-0000-4000-8000-00000000000g",
        ] {
            assert_eq!(
                parse(&args(&[
                    "open",
                    "--shared",
                    "--folder",
                    abs(),
                    "--note",
                    wrong
                ])),
                Err(CliError::InvalidSharedNote),
                "{wrong:?}"
            );
        }
        assert_eq!(
            parse(&args(&[
                "open", "--shared", "--folder", "relative", "--note", SHARED_ID
            ])),
            Err(CliError::RelativeFolder)
        );
        assert_eq!(
            parse(&args(&[
                "open", "--shared", "--note", SHARED_ID, "--note", SHARED_ID
            ])),
            Err(CliError::Repeated("--note"))
        );
    }

    /// Hangar's ADR 0037: the folder of `new` and `open --shared` lies on this computer; a share
    /// or a device path is a wrong command line. So is that of plain `open`, `quick` and `capture`
    /// since the security check of 2026-12: looking at a share hands its host the person's
    /// credentials.
    #[cfg(windows)]
    #[test]
    fn every_command_refuses_network_and_device_folders() {
        for far in [
            r"\\server\share\project",
            r"\\?\UNC\server\share\project",
            r"\\.\pipe\project",
            r"\\?\GLOBALROOT\Device\Mup\server\share\project",
            r"\\?\Volume{00000000-0000-0000-0000-000000000000}\project",
        ] {
            for command in ["new", "open", "quick", "capture"] {
                assert_eq!(
                    parse(&args(&[command, "--folder", far])),
                    Err(CliError::NetworkFolder),
                    "{command} {far}"
                );
            }
            assert_eq!(
                parse(&args(&[
                    "open", "--shared", "--folder", far, "--note", SHARED_ID
                ])),
                Err(CliError::NetworkFolder),
                "{far}"
            );
        }
        assert_eq!(
            parse(&args(&[
                "new",
                "--folder",
                r"\\?\C:\Users\Test User\Project"
            ])),
            Ok(CliCommand::New {
                folder: Some(r"\\?\C:\Users\Test User\Project".into())
            })
        );
    }

    /// ADR 0015: `today` takes no option either.
    #[test]
    fn today_takes_no_options() {
        assert_eq!(parse(&args(&["today"])), Ok(CliCommand::Today));
        for option in ["--folder", "--note", "--source", "--shared"] {
            assert_eq!(
                parse(&args(&["today", option, abs()])),
                Err(CliError::UnknownOption(option.into()))
            );
        }
        let argv = vec!["hangar-note".to_owned(), "today".to_owned()];
        assert_eq!(parse_forwarded(&argv), Ok(CliCommand::Today));
    }

    #[test]
    fn forwarded_arguments_skip_the_program_name() {
        let argv = vec!["C:\\x\\hangar-note.exe".to_owned(), "quick".to_owned()];
        assert_eq!(
            parse_forwarded(&argv),
            Ok(CliCommand::Quick { folder: None })
        );
        assert_eq!(parse_forwarded(&argv[..1]), Ok(CliCommand::Start));
    }

    #[test]
    fn capture_succeeds_only_when_the_text_arrived() {
        assert_eq!(capture_step(&Ok(())), CaptureStep::Delivered);
        for not_reached in [ClientError::NotRunning, ClientError::NotProven] {
            assert_eq!(capture_step(&Err(not_reached)), CaptureStep::StartApp);
        }
        let code = |result: Result<(), ClientError>| match capture_step(&result) {
            CaptureStep::Fail { code, message } => {
                assert!(message.contains("not"), "{message}");
                code
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(
            code(Err(ClientError::Refused("read-only".into()))),
            EXIT_READ_ONLY
        );
        assert_eq!(
            code(Err(ClientError::Refused("too-large".into()))),
            EXIT_FAILED
        );
        assert_eq!(code(Err(ClientError::Unconfirmed)), EXIT_NOT_DELIVERED);
        assert_eq!(
            code(Err(ClientError::Io(std::io::ErrorKind::BrokenPipe.into()))),
            EXIT_FAILED
        );
        // Every failure is distinct from success and from a wrong command line.
        for failure in [EXIT_FAILED, EXIT_READ_ONLY, EXIT_NOT_DELIVERED] {
            assert_ne!(failure, 0);
            assert_ne!(failure, EXIT_USAGE);
        }
    }

    #[test]
    fn capture_reads_at_most_one_mebibyte_of_text() {
        let fits = "ä".repeat(MAX_CAPTURE_BYTES / 2);
        assert_eq!(read_capture(fits.as_bytes()).unwrap(), Some(fits.clone()));
        let more = format!("{fits}x");
        assert_eq!(read_capture(more.as_bytes()).unwrap(), None);
        assert_eq!(read_capture(&[0xff, 0xfe][..]).unwrap(), None);
    }
}
