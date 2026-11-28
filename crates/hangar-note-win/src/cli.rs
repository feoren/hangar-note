//! The command line of `hangar-note-win`.

use std::path::PathBuf;

/// What a start asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Open the developer window that shows the drawing base in both schemes.
    pub demo: bool,
    /// Show windows without activating them, so the window in front keeps the keyboard; for
    /// checks that run beside someone's work.
    pub background: bool,
    /// Append timing and setup lines to this file (developer measurement).
    pub log: Option<PathBuf>,
    /// Quit after this many milliseconds (developer measurement).
    pub exit_after_ms: Option<u32>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CliError {
    #[error("unknown argument {0:?}")]
    Unknown(String),
    #[error("{0} needs a value")]
    MissingValue(&'static str),
    #[error("{0} needs a number of milliseconds, got {1:?}")]
    NotANumber(&'static str, String),
}

/// Parses the arguments after the program name.
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Options, CliError> {
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--demo" => options.demo = true,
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
