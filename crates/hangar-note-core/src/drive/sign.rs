//! The sign the windows show for Hangar Drive, from its view: on its way, all on the person's
//! server, a quiet step that is up to the person or Drive, or a problem; none without Drive.
//! Ported from `driveSign`, `driveSyncTone` and `isNoteSynced` of `src/driveSync.ts`.

use super::state::{DriveSyncView, Phase};
use crate::i18n::Key;

/// The sign in a title area or a sticky note's head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveSign {
    /// Notes are still on their way.
    Syncing,
    /// Everything is on the person's server.
    Synced,
    /// A step that is up to the person or Hangar Drive, or notes waiting while Drive is paused or
    /// offline.
    Quiet,
    /// A look in Hangar Drive is needed (also for a note in a conflict).
    Problem,
}

impl DriveSign {
    /// The sign's name, for screen readers and its tooltip.
    pub fn name(self) -> Key {
        match self {
            DriveSign::Syncing => Key::DriveSignSyncing,
            DriveSign::Synced => Key::DriveSignSynced,
            DriveSign::Quiet => Key::DriveSignQuiet,
            DriveSign::Problem => Key::DriveSignProblem,
        }
    }
}

/// The sign for `view`, `None` without Hangar Drive. While the notes sync, a conflict comes
/// first, then notes on their way, then paused ones.
pub fn drive_sign(view: &DriveSyncView) -> Option<DriveSign> {
    match view.phase {
        Phase::Absent => None,
        Phase::Active if view.conflicts > 0 => Some(DriveSign::Problem),
        Phase::Active if view.pending > 0 => Some(DriveSign::Syncing),
        Phase::Active if view.paused > 0 => Some(DriveSign::Quiet),
        Phase::Active => Some(DriveSign::Synced),
        Phase::Attention | Phase::Unavailable => Some(DriveSign::Problem),
        Phase::NotRunning | Phase::Setup | Phase::Waiting | Phase::Asked | Phase::Declined => {
            Some(DriveSign::Quiet)
        }
    }
}

/// Whether Drive answered `synced` for the note `id` of the folder key `scope`; `false` while the
/// sync is not active.
pub fn is_note_synced(view: &DriveSyncView, scope: &str, id: &str) -> bool {
    view.phase == Phase::Active
        && view
            .synced
            .get(scope)
            .is_some_and(|ids| ids.iter().any(|known| known == id))
}

#[cfg(test)]
mod tests {
    //! The cases of `src/driveSync.test.ts`, "driveSign" and "isNoteSynced", one test per `it`.
    use std::collections::BTreeMap;

    use super::*;

    const NOTE: &str = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
    const PROJECT: &str = "0123456789abcdef0123456789abcdef";
    const PHASES: [Phase; 9] = [
        Phase::Absent,
        Phase::NotRunning,
        Phase::Setup,
        Phase::Waiting,
        Phase::Asked,
        Phase::Active,
        Phase::Unavailable,
        Phase::Declined,
        Phase::Attention,
    ];

    fn view(phase: Phase, pending: usize, paused: usize, conflicts: usize) -> DriveSyncView {
        DriveSyncView {
            pending,
            paused,
            conflicts,
            phase,
            ..DriveSyncView::absent()
        }
    }

    // "gives no sign without Hangar Drive".
    #[test]
    fn gives_no_sign_without_hangar_drive() {
        assert_eq!(drive_sign(&view(Phase::Absent, 0, 0, 0)), None);
        assert_eq!(drive_sign(&DriveSyncView::absent()), None);
    }

    // "runs while notes are on their way and rests once all are on the server".
    #[test]
    fn runs_while_notes_are_on_their_way_and_rests_once_all_are_on_the_server() {
        assert_eq!(
            drive_sign(&view(Phase::Active, 3, 0, 0)),
            Some(DriveSign::Syncing)
        );
        assert_eq!(
            drive_sign(&view(Phase::Active, 1, 0, 0)),
            Some(DriveSign::Syncing)
        );
        assert_eq!(
            drive_sign(&view(Phase::Active, 0, 0, 0)),
            Some(DriveSign::Synced)
        );
    }

    // "puts a conflict first, then notes on their way, then notes waiting while paused".
    #[test]
    fn puts_a_conflict_first_then_notes_on_their_way_then_paused_ones() {
        use DriveSign::*;
        assert_eq!(drive_sign(&view(Phase::Active, 3, 2, 1)), Some(Problem));
        assert_eq!(drive_sign(&view(Phase::Active, 0, 0, 1)), Some(Problem));
        assert_eq!(drive_sign(&view(Phase::Active, 3, 2, 0)), Some(Syncing));
        assert_eq!(drive_sign(&view(Phase::Active, 0, 2, 0)), Some(Quiet));
        // Outside `active` the counts mean nothing.
        assert_eq!(drive_sign(&view(Phase::Asked, 3, 2, 1)), Some(Quiet));
        assert_eq!(drive_sign(&view(Phase::Absent, 3, 2, 1)), None);
    }

    // "waits quietly for a step in Hangar Drive and marks the two dead ends".
    #[test]
    fn waits_quietly_for_a_step_and_marks_the_two_dead_ends() {
        for phase in [
            Phase::Asked,
            Phase::Setup,
            Phase::Waiting,
            Phase::NotRunning,
            Phase::Declined,
        ] {
            assert_eq!(
                drive_sign(&view(phase, 0, 0, 0)),
                Some(DriveSign::Quiet),
                "{phase:?}"
            );
        }
        assert_eq!(
            drive_sign(&view(Phase::Attention, 0, 0, 0)),
            Some(DriveSign::Problem)
        );
        assert_eq!(
            drive_sign(&view(Phase::Unavailable, 0, 0, 0)),
            Some(DriveSign::Problem)
        );
        assert_eq!(DriveSign::Quiet.name(), Key::DriveSignQuiet);
    }

    fn active() -> DriveSyncView {
        DriveSyncView {
            synced: BTreeMap::from([
                ("general".to_owned(), vec![NOTE.to_owned()]),
                (PROJECT.to_owned(), vec!["b".to_owned()]),
            ]),
            ..view(Phase::Active, 0, 0, 0)
        }
    }

    // "isNoteSynced": "finds a note only under its own folder key".
    #[test]
    fn finds_a_note_only_under_its_own_folder_key() {
        let active = active();
        assert!(is_note_synced(&active, "general", NOTE));
        assert!(is_note_synced(&active, PROJECT, "b"));
        assert!(!is_note_synced(&active, PROJECT, NOTE));
        assert!(!is_note_synced(&active, "general", "b"));
    }

    // "finds nothing for a new note, an inherited key or an inactive sync". Rust maps have no
    // inherited keys and the window always knows its note, so only the phases remain.
    #[test]
    fn finds_nothing_while_the_sync_is_not_active() {
        for phase in PHASES.into_iter().filter(|&p| p != Phase::Active) {
            let view = DriveSyncView { phase, ..active() };
            assert!(!is_note_synced(&view, "general", NOTE), "{phase:?}");
        }
    }
}
