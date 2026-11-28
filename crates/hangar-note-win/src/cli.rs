//! The command line of `hangar-note-win`.

use std::path::PathBuf;

use hangar_note_core::service::NoteKey;

use crate::launch::{parse_note, NoteArgError};

/// What a start asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Open the developer window that shows the drawing base in both schemes.
    pub demo: bool,
    /// Open the developer window with the note editor; `editor_file` is the text it shows.
    pub editor_demo: bool,
    /// A Markdown file for the editor window, else a built-in sample.
    pub editor_file: Option<PathBuf>,
    /// Let the editor window check itself first (undo, toggles, list keys, timing) and write the
    /// results to the `--log` file (developer measurement).
    pub probe: bool,
    /// Open the editor window read-only.
    pub read_only: bool,
    /// Show windows without activating them, so the window in front keeps the keyboard; for
    /// checks that run beside someone's work.
    pub background: bool,
    /// Append timing and setup lines to this file (developer measurement).
    pub log: Option<PathBuf>,
    /// Quit after this many milliseconds (developer measurement).
    pub exit_after_ms: Option<u32>,
    /// Notes to open as sticky notes (`--sticky <scope>/<id>`, repeatable).
    pub stickies: Vec<NoteKey>,
    /// A new sticky note in General (`--new`).
    pub new_note: bool,
    /// The read-only half of the sticky probe, which the probe starts as a second process while it
    /// holds the writer lock itself (developer check).
    pub probe_read_only: bool,
    /// Open this many sticky notes on the test folder for the memory measurement (developer
    /// measurement).
    pub measure: Option<u32>,
}

impl Options {
    /// A developer check or measurement: it runs beside the person's own instance, never hands
    /// anything to it and never takes the single instance, and only on a development notes root.
    pub fn isolated(&self) -> bool {
        (self.probe && !self.editor_demo) || self.probe_read_only || self.measure.is_some()
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CliError {
    #[error("unknown argument {0:?}")]
    Unknown(String),
    #[error("{0} needs a value")]
    MissingValue(&'static str),
    #[error("{0} needs a number, got {1:?}")]
    NotANumber(&'static str, String),
    #[error(transparent)]
    Note(#[from] NoteArgError),
}

/// Parses the arguments after the program name.
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Options, CliError> {
    let mut options = Options::default();
    let mut args = args.into_iter().peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--demo" => options.demo = true,
            "--editor-demo" => {
                options.editor_demo = true;
                if args.peek().is_some_and(|next| !next.starts_with("--")) {
                    options.editor_file = args.next().map(PathBuf::from);
                }
            }
            "--probe" => options.probe = true,
            "--read-only" => options.read_only = true,
            "--background" => options.background = true,
            "--log" => {
                let value = args.next().ok_or(CliError::MissingValue("--log"))?;
                options.log = Some(PathBuf::from(value));
            }
            "--exit-after" => {
                let value = args.next().ok_or(CliError::MissingValue("--exit-after"))?;
                let ms = value
                    .parse()
                    .map_err(|_| CliError::NotANumber("--exit-after", value.clone()))?;
                options.exit_after_ms = Some(ms);
            }
            "--sticky" => {
                let value = args.next().ok_or(CliError::MissingValue("--sticky"))?;
                options.stickies.push(parse_note(&value)?);
            }
            "--new" => options.new_note = true,
            "--probe-read-only" => options.probe_read_only = true,
            "--measure" => {
                let value = args.next().ok_or(CliError::MissingValue("--measure"))?;
                let count = value
                    .parse()
                    .ok()
                    .filter(|n| (1..=50).contains(n))
                    .ok_or_else(|| CliError::NotANumber("--measure", value.clone()))?;
                options.measure = Some(count);
            }
            _ => return Err(CliError::Unknown(arg)),
        }
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn empty_command_line_asks_for_nothing() {
        assert_eq!(parse(args(&[])), Ok(Options::default()));
    }

    #[test]
    fn demo_with_measurement_flags() {
        let o = parse(args(&[
            "--demo",
            "--background",
            "--log",
            r"C:\a b\log.txt",
            "--exit-after",
            "5000",
        ]))
        .unwrap();
        assert!(o.demo && o.background);
        assert_eq!(o.log, Some(PathBuf::from(r"C:\a b\log.txt")));
        assert_eq!(o.exit_after_ms, Some(5000));
    }

    #[test]
    fn editor_demo_takes_an_optional_file() {
        let o = parse(args(&["--editor-demo", r"tests\.tmp\a b.md", "--probe"])).unwrap();
        assert!(o.editor_demo && o.probe);
        assert_eq!(o.editor_file, Some(PathBuf::from(r"tests\.tmp\a b.md")));
        let o = parse(args(&["--editor-demo", "--background", "--read-only"])).unwrap();
        assert!(o.editor_demo && o.background && o.read_only && o.editor_file.is_none());
    }

    #[test]
    fn the_app_takes_notes_and_a_new_one() {
        let id = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
        let o = parse(args(&["--sticky", &format!("general/{id}"), "--new"])).unwrap();
        assert!(o.new_note && !o.isolated());
        assert_eq!(o.stickies.len(), 1);
        assert_eq!(o.stickies[0].id, id);
        assert!(matches!(
            parse(args(&["--sticky", "general"])),
            Err(CliError::Note(_))
        ));
        assert_eq!(
            parse(args(&["--sticky"])),
            Err(CliError::MissingValue("--sticky"))
        );
    }

    #[test]
    fn checks_and_measurements_run_isolated() {
        assert!(parse(args(&["--probe"])).unwrap().isolated());
        assert!(parse(args(&["--probe-read-only"])).unwrap().isolated());
        assert!(parse(args(&["--measure", "10"])).unwrap().isolated());
        // The editor's probe keeps the developer window's single instance.
        assert!(!parse(args(&["--editor-demo", "--probe"]))
            .unwrap()
            .isolated());
        assert_eq!(
            parse(args(&["--measure", "0"])),
            Err(CliError::NotANumber("--measure", "0".into()))
        );
    }

    #[test]
    fn mistakes_are_reported() {
        assert_eq!(
            parse(args(&["--nope"])),
            Err(CliError::Unknown("--nope".into()))
        );
        assert_eq!(
            parse(args(&["--log"])),
            Err(CliError::MissingValue("--log"))
        );
        assert_eq!(
            parse(args(&["--exit-after", "soon"])),
            Err(CliError::NotANumber("--exit-after", "soon".into()))
        );
    }
}
