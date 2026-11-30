//! Sending a note to a running agent session in Hangar (ADR 0020): the core's `to_hangar`
//! link, started once, and how its news reach the windows. The commands are in `commands.rs`.

use std::sync::Arc;

use hangar_note_core::family;
use hangar_note_core::to_hangar::{self, HangarLink, LinkSink};
use tauri::{AppHandle, Emitter as _, Manager as _};

use crate::windows::HUB_LABEL;

/// To every window, without payload: Hangar's sessions changed; an open dialog reads them again
/// (`hangar_sessions`).
pub const SESSIONS_CHANGED_EVENT: &str = "hangar-sessions-changed";
/// To every window, without payload: a note started or stopped waiting in Hangar; the windows ask
/// `hangar_waiting`, which tells a sticky note about its own note only.
pub const WAITING_CHANGED_EVENT: &str = "hangar-waiting-changed";

struct LinkEvents(AppHandle);

impl LinkSink for LinkEvents {
    fn sessions_changed(&self) {
        let _ = self.0.emit(SESSIONS_CHANGED_EVENT, ());
    }

    fn waiting_changed(&self) {
        let _ = self.0.emit(WAITING_CHANGED_EVENT, ());
    }

    fn area_shown(&self) -> bool {
        self.0.get_webview_window(HUB_LABEL).is_some_and(|window| {
            window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(true)
        })
    }
}

/// The link to Hangar's data folder (`com.feoren.hangar`; in a debug build
/// `HANGAR_NOTE_HANGAR_DIR` may name a test folder instead). Only read there, never written.
pub fn start(app: &AppHandle) -> Arc<HangarLink> {
    let dir = to_hangar::hangar_dir(
        std::env::var_os(to_hangar::HANGAR_DIR_ENV),
        cfg!(debug_assertions),
        family::data_local(),
    );
    Arc::new(HangarLink::start(dir, Arc::new(LinkEvents(app.clone()))))
}
