//! Sending a note to a running agent session in Hangar (ADR 0020): the core's `to_hangar`
//! link, started once, and how its news reach the windows. The commands are in `commands.rs`.

use std::sync::Arc;

use std::path::PathBuf;

use hangar_note_core::family;
use hangar_note_core::to_hangar::team::TeamClient;
use hangar_note_core::to_hangar::{self, HangarLink, LinkSink};
use tauri::{AppHandle, Emitter as _, Manager as _};

use crate::project_sticky::ProjectStickies;
use crate::windows::HUB_LABEL;

/// To every window, without payload: Hangar's sessions changed; an open dialog reads them again
/// (`hangar_sessions`).
pub const SESSIONS_CHANGED_EVENT: &str = "hangar-sessions-changed";
/// To every window, without payload: a note started or stopped waiting in Hangar; the windows ask
/// `hangar_waiting`, which tells a sticky note about its own note only.
pub const WAITING_CHANGED_EVENT: &str = "hangar-waiting-changed";
/// To the notes area, without payload: Hangar's team state may have changed (`team-changed`, a
/// new run of Hangar, or none); a shown team vault asks `shared_status` again (ADR 0022). Every
/// shared sticky note hears `shared-sticky-changed` instead (`shared_desk.rs`).
pub const TEAM_CHANGED_EVENT: &str = "team-changed";

struct LinkEvents {
    app: AppHandle,
    team: Option<Arc<TeamClient>>,
    stickies: Option<Arc<ProjectStickies>>,
}

impl LinkSink for LinkEvents {
    fn sessions_changed(&self) {
        let _ = self.app.emit(SESSIONS_CHANGED_EVENT, ());
    }

    fn waiting_changed(&self) {
        let _ = self.app.emit(WAITING_CHANGED_EVENT, ());
    }

    fn area_shown(&self) -> bool {
        self.app
            .get_webview_window(HUB_LABEL)
            .is_some_and(|window| {
                window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(true)
            })
    }

    /// A shown shared sticky note follows Hangar's team state after its own question, as the
    /// notes area does (ADR 0022, amended for sticky notes); the "Team" level's flag counts only
    /// while the notes area itself is shown (security review N1), so both are told apart.
    fn team_wanted(&self) -> bool {
        self.team.as_ref().is_some_and(|team| {
            team.wanted(
                self.area_shown(),
                crate::shared_desk::sticky_shown(&self.app),
            )
        })
    }

    fn team_changed(&self) {
        if let Some(team) = &self.team {
            team.changed();
        }
        let _ = self.app.emit_to(HUB_LABEL, TEAM_CHANGED_EVENT, ());
        crate::shared_desk::tell_stickies(&self.app, None);
    }

    fn team_run_changed(&self) {
        if let Some(team) = &self.team {
            team.new_run();
        }
        let _ = self.app.emit_to(HUB_LABEL, TEAM_CHANGED_EVENT, ());
        crate::shared_desk::tell_stickies(&self.app, None);
    }

    /// A sticky note shows only with its project (ADR 0028): the poll runs while one does, also
    /// with the notes area hidden.
    fn project_wanted(&self) -> bool {
        self.stickies
            .as_ref()
            .is_some_and(|stickies| stickies.wanted())
    }

    fn active_changed(&self, folder: Option<PathBuf>) {
        crate::project_sticky::active_changed(&self.app, folder);
    }
}

/// Hangar's local data folder (`com.feoren.hangar`; in a debug build `HANGAR_NOTE_HANGAR_DIR` may
/// name a test folder instead). Only read there, never written.
pub fn hangar_dir() -> Option<PathBuf> {
    to_hangar::hangar_dir(
        std::env::var_os(to_hangar::HANGAR_DIR_ENV),
        cfg!(debug_assertions),
        family::data_local(),
    )
}

/// The link to Hangar's data folder ([`hangar_dir`]). Its poll also serves the team routes'
/// client the shared notes registered (`shared::manage`) and the sticky notes that show only with
/// their project (`project_sticky`), so start it after both are managed.
pub fn start(app: &AppHandle) -> Arc<HangarLink> {
    let events = LinkEvents {
        app: app.clone(),
        team: app
            .try_state::<Arc<TeamClient>>()
            .map(|team| Arc::clone(&team)),
        stickies: app
            .try_state::<Arc<ProjectStickies>>()
            .map(|stickies| Arc::clone(&stickies)),
    };
    Arc::new(HangarLink::start(hangar_dir(), Arc::new(events)))
}
