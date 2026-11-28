//! Hangar Note's native Windows interface (ADR 0007): Win32 windows, GDI drawing, UI Automation
//! for self-drawn controls, on the platform-neutral `hangar-note-core`.
//!
//! The modules at the top level are pure and tested on every platform; `win` holds everything
//! that talks to Windows, among it the app with its sticky notes (`win::app`, `win::sticky`);
//! `demo`, `editor_demo` and `sticky_probe` are the developer windows and checks.

pub mod cli;
pub mod dpi;
pub mod editor_view;
pub mod icons;
pub mod instance;
pub mod launch;
pub mod shortcuts;
pub mod sticky_bottom;
pub mod sticky_menu;
pub mod sticky_messages;
pub mod sticky_view;
pub mod theme;

#[cfg(windows)]
pub mod demo;
#[cfg(windows)]
pub mod editor_demo;
#[cfg(windows)]
pub mod sticky_probe;
#[cfg(windows)]
pub mod win;
