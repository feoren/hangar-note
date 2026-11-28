//! What a start of the app opens, what a second start hands to the running one, and when the app
//! ends: the process model of milestone M1b, without Windows types.
//!
//! Until the tray exists (M2) the app is its sticky notes: it opens every note that `meta.json`
//! keeps on the desktop and the notes a start names (`--sticky <scope>/<id>`), creates a new one in
//! General for `--new` or when nothing else would open, and ends with its last sticky note.

use hangar_note_core::access::RootKind;
use hangar_note_core::notes::{check_id, is_folder_key, GENERAL_KEY};
use hangar_note_core::service::NoteKey;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoteArgError {
    #[error("a note is named as <scope>/<id>, the scope \"general\" or 32 hex digits, got {0:?}")]
    Shape(String),
}

/// A note named on the command line as `<scope>/<id>`: the scope key (`general` or the 32 hex
/// digits of a working folder) and the note's ID, both in their normal lowercase form, so one note
/// never has two names.
pub fn parse_note(value: &str) -> Result<NoteKey, NoteArgError> {
    let shape = || NoteArgError::Shape(value.to_owned());
    let (scope, id) = value.split_once('/').ok_or_else(shape)?;
    let scope = scope.to_ascii_lowercase();
    if scope != GENERAL_KEY && !(scope.len() == 32 && is_folder_key(&scope)) {
        return Err(shape());
    }
    let id = check_id(id).map_err(|_| shape())?;
    Ok(NoteKey { scope, id })
}

/// What one start asks for besides the notes on the desktop.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    /// Notes to open as sticky notes (`--sticky`), in the order given.
    pub stickies: Vec<NoteKey>,
    /// A new empty sticky note in General (`--new`).
    pub new_note: bool,
}

/// What the first start opens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartPlan {
    /// The notes to open, each once: those on the desktop first, then the named ones.
    pub open: Vec<NoteKey>,
    /// Whether a new empty note is created in General.
    pub create_new: bool,
}

/// The first start: every note on the desktop and every named note, plus a new one for `--new`.
/// An app with nothing to open creates a new note, so it never starts without a window; a
/// read-only app creates nothing and may then have nothing to show (the caller ends it).
pub fn plan_start(on_desktop: &[NoteKey], request: &Request, writable: bool) -> StartPlan {
    let mut open: Vec<NoteKey> = Vec::new();
    for key in on_desktop.iter().chain(&request.stickies) {
        if !open.contains(key) {
            open.push(key.clone());
        }
    }
    let create_new = writable && (request.new_note || open.is_empty());
    StartPlan { open, create_new }
}

/// What the running app does with a second start's request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Forwarded {
    /// The note's sticky note is open: to the front.
    Focus(NoteKey),
    /// Open the note as a sticky note.
    Open(NoteKey),
    /// A new empty sticky note in General.
    New,
    /// A start without a request: every sticky note to the front, as a second start of the Tauri
    /// app shows its window.
    ShowAll,
}

/// The steps for a forwarded request; `is_open` tells whether a note's sticky note exists.
pub fn plan_forward(
    request: &Request,
    is_open: impl Fn(&NoteKey) -> bool,
    writable: bool,
) -> Vec<Forwarded> {
    let mut steps: Vec<Forwarded> = Vec::new();
    for key in &request.stickies {
        let step = if is_open(key) {
            Forwarded::Focus(key.clone())
        } else {
            Forwarded::Open(key.clone())
        };
        if !steps.contains(&step) {
            steps.push(step);
        }
    }
    if request.new_note && writable {
        steps.push(Forwarded::New);
    }
    if steps.is_empty() {
        steps.push(Forwarded::ShowAll);
    }
    steps
}

/// Which notes root a start may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RootPolicy {
    /// Read `HANGAR_NOTE_NOTES_ROOT` at all.
    pub honor_env: bool,
    /// Refuse every root but a development root, Hangar's own folder above all.
    pub test_only: bool,
}

/// The root rules of a start: a debug build reads the development root as the Tauri app does; a
/// build with the `dev-root` feature reads it too but then refuses Hangar's own folder for every
/// start; a check or measurement (`isolated`) never runs on Hangar's folder, so a release build
/// without the feature refuses it altogether.
pub fn root_policy(debug: bool, dev_root: bool, isolated: bool) -> RootPolicy {
    RootPolicy {
        honor_env: debug || dev_root,
        test_only: isolated || dev_root,
    }
}

impl RootPolicy {
    /// Whether a start may go on with a root of `kind`.
    pub fn allows(self, kind: RootKind) -> bool {
        !self.test_only || kind == RootKind::Development
    }
}

/// Whether the app ends: no sticky note is left and none is on its way (a note being read or
/// created on the worker). Until the tray (M2) the last sticky note ends the app.
pub fn should_quit(open_windows: usize, on_the_way: usize) -> bool {
    open_windows == 0 && on_the_way == 0
}

/// Whether a drain gives up before its time: every sticky note still unsaved failed its last
/// write (`failed`, of `unsaved`), and they are the same notes as after the round before
/// (`before`). The next round would only send the same writes to fail again, at once and for the
/// whole budget, so the round made no progress.
pub fn drain_stalled(before: &[NoteKey], failed: &[NoteKey], unsaved: usize) -> bool {
    !failed.is_empty() && failed.len() == unsaved && failed == before
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
    const OTHER: &str = "0b7f6a0e-3c1d-4c5e-9a8b-1f2e3d4c5b6a";
    const SCOPE: &str = "0123456789abcdef0123456789abcdef";

    fn key(scope: &str, id: &str) -> NoteKey {
        NoteKey {
            scope: scope.into(),
            id: id.into(),
        }
    }

    #[test]
    fn notes_are_named_by_scope_and_id() {
        assert_eq!(
            parse_note(&format!("general/{ID}")),
            Ok(key(GENERAL_KEY, ID))
        );
        assert_eq!(parse_note(&format!("{SCOPE}/{ID}")), Ok(key(SCOPE, ID)));
        // Upper case is read in its normal form.
        assert_eq!(
            parse_note(&format!("GENERAL/{}", ID.to_uppercase())),
            Ok(key(GENERAL_KEY, ID))
        );
        for bad in [
            String::new(),
            ID.to_owned(),
            format!("general-{ID}"),
            format!("allgemein/{ID}"),
            format!("{}/{ID}", &SCOPE[..31]),
            format!("{SCOPE}0/{ID}"),
            format!("0123456789abcdef0123456789abcdeg/{ID}"),
            "general/../x".to_owned(),
            "general/".to_owned(),
            format!("general/{ID}/x"),
        ] {
            assert!(parse_note(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_first_start_opens_the_desktop_and_the_named_notes_once() {
        let desk = [key(GENERAL_KEY, ID)];
        let request = Request {
            stickies: vec![key(SCOPE, OTHER), key(GENERAL_KEY, ID)],
            new_note: false,
        };
        let plan = plan_start(&desk, &request, true);
        assert_eq!(plan.open, vec![key(GENERAL_KEY, ID), key(SCOPE, OTHER)]);
        assert!(!plan.create_new);
    }

    #[test]
    fn a_start_without_notes_creates_one_unless_read_only() {
        let none = Request::default();
        assert_eq!(
            plan_start(&[], &none, true),
            StartPlan {
                open: Vec::new(),
                create_new: true
            }
        );
        assert_eq!(plan_start(&[], &none, false), StartPlan::default());
        // `--new` adds one beside the notes on the desktop.
        let new = Request {
            new_note: true,
            ..Request::default()
        };
        let plan = plan_start(&[key(GENERAL_KEY, ID)], &new, true);
        assert!(plan.create_new && plan.open.len() == 1);
        assert!(!plan_start(&[key(GENERAL_KEY, ID)], &new, false).create_new);
    }

    #[test]
    fn a_second_start_focuses_opens_or_shows_all() {
        let open = key(GENERAL_KEY, ID);
        let closed = key(SCOPE, OTHER);
        let request = Request {
            stickies: vec![open.clone(), closed.clone(), open.clone()],
            new_note: true,
        };
        let is_open = |k: &NoteKey| *k == key(GENERAL_KEY, ID);
        assert_eq!(
            plan_forward(&request, is_open, true),
            vec![
                Forwarded::Focus(open.clone()),
                Forwarded::Open(closed),
                Forwarded::New
            ]
        );
        assert_eq!(
            plan_forward(&Request::default(), is_open, true),
            vec![Forwarded::ShowAll]
        );
        // Read-only: no new note; with nothing else the windows come to the front.
        let new = Request {
            new_note: true,
            ..Request::default()
        };
        assert_eq!(plan_forward(&new, is_open, false), vec![Forwarded::ShowAll]);
    }

    /// The root a start of `policy` ends up with when the environment names `env`, Hangar's
    /// folder lying in `data_local`.
    fn root_of(
        policy: RootPolicy,
        env: Option<&std::path::Path>,
        data_local: &std::path::Path,
    ) -> RootKind {
        hangar_note_core::access::resolve_root(
            env.map(|p| p.as_os_str().to_owned()),
            policy.honor_env,
            Some(data_local.to_path_buf()),
        )
        .map(|root| root.kind)
        .unwrap_or(RootKind::Hangar)
    }

    #[test]
    fn checks_never_run_on_hangars_own_folder() {
        let base = std::env::current_dir()
            .unwrap()
            .join("tests")
            .join(".tmp")
            .join("launch-root-policy");
        let data_local = base.join("local");
        let test_root = base.join("notes");
        let hangar = data_local
            .join(hangar_note_core::access::HANGAR_IDENTIFIER)
            .join(hangar_note_core::access::NOTES_DIR);
        // (debug, dev-root feature, isolated)
        for (debug, dev_root, isolated) in [
            (false, false, true),
            (true, false, true),
            (false, true, false),
            (false, true, true),
            (true, true, false),
        ] {
            let policy = root_policy(debug, dev_root, isolated);
            let case = format!("debug={debug} dev_root={dev_root} isolated={isolated}");
            // Without a test folder, or naming Hangar's own one, the start is refused.
            assert!(!policy.allows(root_of(policy, None, &data_local)), "{case}");
            assert!(
                !policy.allows(root_of(policy, Some(&hangar), &data_local)),
                "{case}"
            );
            assert!(
                !policy.allows(root_of(policy, Some(&hangar.join("general")), &data_local)),
                "{case}"
            );
            // A test folder is used only where the build reads it at all.
            let kind = root_of(policy, Some(&test_root), &data_local);
            assert_eq!(policy.allows(kind), debug || dev_root, "{case}");
        }
        // A shipped build (release, no feature) ignores the variable and keeps Hangar's folder.
        let shipped = root_policy(false, false, false);
        assert_eq!(
            root_of(shipped, Some(&test_root), &data_local),
            RootKind::Hangar
        );
        assert!(shipped.allows(RootKind::Hangar));
    }

    #[test]
    fn the_last_sticky_note_ends_the_app() {
        assert!(should_quit(0, 0));
        assert!(!should_quit(1, 0));
        assert!(!should_quit(0, 1));
    }

    #[test]
    fn a_drain_stops_once_a_round_fails_the_same_notes_again() {
        let only_a = [key(GENERAL_KEY, ID)];
        let only_b = [key(GENERAL_KEY, OTHER)];
        let both = [key(GENERAL_KEY, ID), key(GENERAL_KEY, OTHER)];
        // The first round has nothing to compare with.
        assert!(!drain_stalled(&[], &only_a, 1));
        // The same notes fail again: no progress.
        assert!(drain_stalled(&only_a, &only_a, 1));
        assert!(drain_stalled(&both, &both, 2));
        // One of them saved meanwhile, or another one failed now: something changed.
        assert!(!drain_stalled(&both, &only_a, 1));
        assert!(!drain_stalled(&only_a, &only_b, 1));
        // Another note still saves: its write may hand over the next text.
        assert!(!drain_stalled(&only_a, &only_a, 2));
        // Nothing failed: the drain goes on until saved or out of time.
        assert!(!drain_stalled(&[], &[], 1));
    }
}
