//! `hangar-note-win`: Hangar Note's native Windows interface (ADR 0007). For now it opens the
//! developer window that checks the foundation (`--demo`); the product windows follow from
//! milestone M1 on.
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
    use hangar_note_win::demo;
    use hangar_note_win::win::{instance, system};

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
        if !options.demo {
            eprintln!("hangar-note-win: nothing to show yet; start it with --demo");
            return ExitCode::from(2);
        }
        match demo::run(options, dpi_setup) {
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
