//! Hangar Note's native Windows interface (ADR 0007): Win32 windows, GDI drawing, UI Automation
//! for self-drawn controls, on the platform-neutral `hangar-note-core`.
//!
//! The modules at the top level are pure and tested on every platform; `win` holds everything
//! that talks to Windows, and `demo` is the developer window that checks the foundation
//! (`hangar-note-win --demo`).

pub mod cli;
pub mod dpi;
pub mod editor_view;
pub mod instance;
pub mod shortcuts;
pub mod theme;

#[cfg(windows)]
pub mod demo;
#[cfg(windows)]
pub mod editor_demo;
#[cfg(windows)]
pub mod win;
