// No extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

use hangar_note_core::cli::{self, CaptureStep, CliCommand};

/// Linux runs through X11, under Wayland through XWayland (ADR 0035): a Wayland program can
/// neither set nor read the position of its windows, which sticky notes need. GTK reads
/// `GDK_BACKEND` when it starts, so this runs first in `main`, while the process has one thread;
/// a backend the person chose stays, and without an X server nothing is forced.
#[cfg(target_os = "linux")]
fn prefer_x11() {
    use hangar_note_core::linux_session::{should_force_x11, X11_BACKEND};
    if should_force_x11(
        std::env::var_os("GDK_BACKEND").as_deref(),
        std::env::var_os("DISPLAY").as_deref(),
    ) {
        std::env::set_var("GDK_BACKEND", X11_BACKEND);
        // Helpers (xdg-open, git, a sister app) must not inherit it: it is this window's, not theirs.
        hangar_note_core::linux_session::mark_x11_set_by_app();
    }
}

fn main() -> ExitCode {
    // The image reader's process (ADR 0051): before everything of the app.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == hangar_note_core::ocr_child::ARG)
    {
        return hangar_note_lib::ocr::worker();
    }
    #[cfg(target_os = "linux")]
    prefer_x11();
    // Before any window: the taskbar ties windows, pinned button and jump list by this ID.
    hangar_note_lib::jumplist::set_process_app_id();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let command = match cli::parse(&args) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("hangar-note: {error}");
            return ExitCode::from(cli::EXIT_USAGE);
        }
    };
    let mut capture_text = None;
    if let CliCommand::Capture { folder, source } = &command {
        let text = match cli::read_capture(std::io::stdin().lock()) {
            Ok(Some(text)) => text,
            Ok(None) => {
                eprintln!("hangar-note: capture takes at most 1 MiB of UTF-8 text on stdin");
                return ExitCode::from(cli::EXIT_USAGE);
            }
            Err(error) => {
                eprintln!("hangar-note: stdin not read: {error}");
                return ExitCode::from(cli::EXIT_FAILED);
            }
        };
        let sent = hangar_note_core::send_capture(folder.as_deref(), source.as_deref(), &text);
        match cli::capture_step(&sent) {
            CaptureStep::Delivered => return ExitCode::SUCCESS,
            CaptureStep::Fail { code, message } => {
                eprintln!("hangar-note: {message}");
                return ExitCode::from(code);
            }
            // No running app proved itself: this process becomes it and keeps the text, unless
            // nothing could be saved anyway. Should another Hangar Note hold the single instance
            // after all, the capture guard in `run` exits with EXIT_NOT_DELIVERED instead of 0.
            CaptureStep::StartApp if !hangar_note_core::notes_writable_at_start() => {
                eprintln!("hangar-note: {}", cli::READ_ONLY_MESSAGE);
                return ExitCode::from(cli::EXIT_READ_ONLY);
            }
            CaptureStep::StartApp => capture_text = Some(text),
        }
    }
    match hangar_note_lib::run(command, capture_text) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Hangar Note could not start: {error}");
            ExitCode::from(cli::EXIT_FAILED)
        }
    }
}
