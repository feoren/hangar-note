//! `hangar-note-win`: Hangar Note's native Windows interface (ADR 0007). For now it opens the
//! developer windows: the foundation (`--demo`) and the note editor (`--editor-demo [file]`); the
//! product windows follow from milestone M1b on.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match hangar_note_win::cli::parse(args.clone()) {
        Ok(options) => options,
        Err(e) => {
            eprintln!("hangar-note-win: {e}");
            return ExitCode::from(2);
        }
    };
    platform::run(&options, &args)
}

#[cfg(windows)]
mod platform {
    use std::process::ExitCode;

    use hangar_note_win::cli::Options;
    use hangar_note_win::win::{instance, system};
    use hangar_note_win::{demo, editor_demo};

    pub fn run(options: &Options, args: &[String]) -> ExitCode {
        // Before anything can create a window; a no-op when the manifest did it.
        let dpi_setup = system::ensure_per_monitor_v2();
        let _guard = match instance::acquire() {
            Ok(Some(guard)) => guard,
            Ok(None) => {
                return match instance::forward(args) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(e) => {
                        eprintln!("hangar-note-win: the running instance did not answer: {e}");
                        ExitCode::FAILURE
                    }
                };
            }
            Err(e) => {
                eprintln!("hangar-note-win: single instance check failed: {e}");
                return ExitCode::FAILURE;
            }
        };
        let result = if options.editor_demo {
            editor_demo::run(options)
        } else if options.demo {
            demo::run(options, dpi_setup)
        } else {
            eprintln!(
                "hangar-note-win: nothing to show yet; start it with --demo or --editor-demo"
            );
            return ExitCode::from(2);
        };
        match result {
            Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
            Err(e) => {
                eprintln!("hangar-note-win: {e}");
                ExitCode::FAILURE
            }
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::process::ExitCode;

    use hangar_note_win::cli::Options;

    pub fn run(_: &Options, _: &[String]) -> ExitCode {
        eprintln!("hangar-note-win runs on Windows only (ADR 0007)");
        ExitCode::from(2)
    }
}
