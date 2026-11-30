//! Shared notes on the desktop (ADR 0021 and 0022, "Sticky notes and sending"; ADR 0001, 0018,
//! 0020): any shared note, a solo vault's or a team's, can sit on the desktop as a sticky note of
//! its own, and both its page and its sticky note can send its saved text to an agent session in
//! Hangar.
//!
//! - **Windows.** A shared sticky note's window is labelled `shared-note-<n>` ([`LABEL_PREFIX`]),
//!   a number of this run, never a path, a scope key or a note id. The backend keeps which note
//!   each window shows in a [`Desk`]: the working folder (only here, never in the window), its
//!   scope key, the vault's `meta.json` scope and the note id. Every command of such a window takes
//!   its note from there, so a window can only ever reach its own note. A save kept as a copy
//!   (the file changed elsewhere) moves the window onto the copy ([`save`]), so the person goes on
//!   typing in their own text and never over the other version.
//! - **Personal data.** Place, size, color, "Keep on top" and "See-through" are the note's entry
//!   in `meta.json` under `shared-<vault id>` ([`super::looks::scope_of`]), with `open` while it
//!   sits on the desktop; every change is a read, modify, write under `.meta.json.lock`.
//! - **Start of the app.** A shared note left on the desktop keeps `open` but is not opened at the
//!   start: that would read the keychain or ask Hangar without the person's doing. Its window comes
//!   back once its vault opens in this run ([`reopen`], after a status answered open).
//! - **Sending.** [`send_source`] opens the saved note into wiped memory; [`may_send`] holds a
//!   team note under an old key back until the person confirmed it (ADR 0002, condition 1).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use zeroize::Zeroizing;

use super::format::check_id;
use super::looks::{self, scope_of, LookError, SHARED_SCOPE_PREFIX};
use super::{Saved, SharedNote, SharedNotes, VaultError};
use crate::fsio::lock;
use crate::meta::{MetaStore, NoteColor, NoteLook};
use crate::to_hangar::SendView;

/// The start of every shared sticky note's window label; a decimal number of this run follows.
pub const LABEL_PREFIX: &str = "shared-note-";
/// At most this many digits follow the prefix (a `u64`).
const MAX_LABEL_DIGITS: usize = 20;

/// Whether `label` names a shared sticky note's window: the prefix and 1 to 20 ASCII digits.
pub fn is_label(label: &str) -> bool {
    label.strip_prefix(LABEL_PREFIX).is_some_and(|number| {
        !number.is_empty()
            && number.len() <= MAX_LABEL_DIGITS
            && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// Whether a `meta.json` scope holds shared notes (`shared-<vault id>`), which the start of the
/// app leaves closed (see the module's "Start of the app").
pub fn is_shared_scope(scope: &str) -> bool {
    scope.starts_with(SHARED_SCOPE_PREFIX)
}

/// The note a shared sticky window shows. `folder` is the working folder the vault was opened
/// through (what Hangar knows for a team vault); it stays in the backend. `Debug` leaves it out.
#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    /// The scope key of the working folder (32 hex digits), as the window may know it.
    pub folder_key: String,
    pub folder: PathBuf,
    /// The `meta.json` scope of the vault: `shared-<vault id>`.
    pub scope: String,
    pub id: String,
}

impl std::fmt::Debug for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Target")
            .field("folder_key", &self.folder_key)
            .field("scope", &self.scope)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Where a note went onto the desktop: its window's label and whether that window is new.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub label: String,
    pub new: bool,
}

#[derive(Debug, Default)]
struct DeskState {
    /// The number of the next window.
    next: u64,
    windows: BTreeMap<String, Target>,
}

/// The shared sticky windows of this run and the note each shows. One per app.
#[derive(Debug, Default)]
pub struct Desk {
    state: Mutex<DeskState>,
}

impl Desk {
    /// The window of `target`'s note: the one that shows it already (one window per note), else a
    /// new label.
    pub fn place(&self, target: Target) -> Placed {
        let mut state = lock(&self.state);
        if let Some(label) = state
            .windows
            .iter()
            .find(|(_, shown)| shown.scope == target.scope && shown.id == target.id)
            .map(|(label, _)| label.clone())
        {
            return Placed { label, new: false };
        }
        let label = format!("{LABEL_PREFIX}{}", state.next);
        state.next = state.next.wrapping_add(1);
        state.windows.insert(label.clone(), target);
        Placed { label, new: true }
    }

    /// The note the window `label` shows.
    pub fn target(&self, label: &str) -> Option<Target> {
        lock(&self.state).windows.get(label).cloned()
    }

    /// The note of the window `label`, but only while it is `id`: the window and the backend agree
    /// on the note, so a save or rename that crossed a switch to a copy goes nowhere.
    pub fn checked(&self, label: &str, id: &str) -> Option<Target> {
        self.target(label).filter(|target| target.id == id)
    }

    /// The window that shows the note `id` of the vault scope `scope`.
    pub fn label_of(&self, scope: &str, id: &str) -> Option<String> {
        lock(&self.state)
            .windows
            .iter()
            .find(|(_, target)| target.scope == scope && target.id == id)
            .map(|(label, _)| label.clone())
    }

    /// The window `label` shows the note `id` from now on (its text was kept as that copy).
    pub fn repoint(&self, label: &str, id: &str) -> bool {
        match lock(&self.state).windows.get_mut(label) {
            Some(target) => {
                target.id = id.to_owned();
                true
            }
            None => false,
        }
    }

    /// The window `label` is gone.
    pub fn forget(&self, label: &str) -> Option<Target> {
        lock(&self.state).windows.remove(label)
    }

    /// The windows of notes opened through the working folder `folder_key`.
    pub fn labels_of_folder(&self, folder_key: &str) -> Vec<String> {
        lock(&self.state)
            .windows
            .iter()
            .filter(|(_, target)| target.folder_key == folder_key)
            .map(|(label, _)| label.clone())
            .collect()
    }

    /// Every shared sticky window.
    pub fn labels(&self) -> Vec<String> {
        lock(&self.state).windows.keys().cloned().collect()
    }
}

/// What a shared sticky window shows of its note's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StickyLook {
    pub color: NoteColor,
    pub on_top: bool,
    pub see_through: bool,
}

impl From<NoteLook> for StickyLook {
    fn from(look: NoteLook) -> Self {
        Self {
            color: look.color,
            on_top: look.on_top,
            see_through: look.see_through,
        }
    }
}

/// What a shared sticky window reads: its scope key, its note and its look. Never a path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StickyNote {
    pub folder_key: String,
    pub note: SharedNote,
    #[serde(flatten)]
    pub look: StickyLook,
}

/// One change of a shared sticky note's look from its menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LookChange {
    Color { color: NoteColor },
    OnTop { on: bool },
    SeeThrough { on: bool },
}

/// A note put onto the desktop: the target for its window, the look to build it with, its title
/// and whether its entry was `open` before (a window that cannot be built then keeps it).
#[derive(Debug)]
pub struct OnDesktop {
    pub target: Target,
    pub look: NoteLook,
    pub title: String,
    pub was_open: bool,
}

/// The note `id` of `folder`'s open vault onto the desktop: it must exist; its entry gets `open`.
pub fn put_on_desktop(
    shared: &SharedNotes,
    meta: &MetaStore,
    folder: &Path,
    folder_key: &str,
    id: &str,
) -> Result<OnDesktop, LookError> {
    let scope = scope_of(&shared.vault_id(folder)?);
    let id = check_id(id)?;
    let SharedNote { title, text, .. } = shared.read(folder, &id)?;
    // Only the title is needed here; the text is wiped at once.
    drop(Zeroizing::new(text));
    let mut was_open = false;
    let look = meta.update(&scope, &id, |look| {
        was_open = look.open;
        look.open = true;
    })?;
    let target = Target {
        folder_key: folder_key.to_owned(),
        folder: folder.to_path_buf(),
        scope,
        id,
    };
    Ok(OnDesktop {
        target,
        look,
        title,
        was_open,
    })
}

/// Whether `target`'s working folder still holds the vault its window was opened for: a folder
/// whose vault was replaced meanwhile (another one turned on, a checkout) never lends a sticky
/// window's commands to a note of another vault.
pub fn same_vault(shared: &SharedNotes, target: &Target) -> Result<bool, VaultError> {
    Ok(scope_of(&shared.vault_id(&target.folder)?) == target.scope)
}

/// The notes of `folder`'s open vault that were left on the desktop, to come back now that the
/// vault opened in this run, with the look each window is built with.
pub fn remembered(
    shared: &SharedNotes,
    meta: &MetaStore,
    folder: &Path,
    folder_key: &str,
) -> Result<Vec<(Target, NoteLook)>, VaultError> {
    let scope = scope_of(&shared.vault_id(folder)?);
    Ok(meta
        .open_notes()
        .into_iter()
        .filter(|(each, id, _)| *each == scope && check_id(id).is_ok_and(|normal| normal == *id))
        .map(|(_, id, look)| {
            let target = Target {
                folder_key: folder_key.to_owned(),
                folder: folder.to_path_buf(),
                scope: scope.clone(),
                id,
            };
            (target, look)
        })
        .collect())
}

/// The note is no longer on the desktop (its window closed, or the note is gone).
pub fn take_off(meta: &MetaStore, target: &Target) -> Result<(), crate::meta::MetaError> {
    meta.update(&target.scope, &target.id, |look| look.open = false)
        .map(|_| ())
}

/// A save from the shared sticky window `label` against the version it read. Kept as a copy, the
/// copy is on the desktop from now on in this window (`looks::save` carried its entry over), and
/// the note whose file changed elsewhere is no longer.
#[allow(clippy::too_many_arguments)]
pub fn save(
    shared: &SharedNotes,
    meta: &MetaStore,
    desk: &Desk,
    label: &str,
    target: &Target,
    text: &str,
    version: &str,
    copy_label: &str,
) -> Result<Saved, VaultError> {
    let saved = looks::save(
        shared,
        meta,
        &target.folder,
        &target.id,
        text,
        version,
        copy_label,
    )?;
    if let Saved::SavedAsCopy { id: copy, .. } = &saved {
        desk.repoint(label, copy);
        // The text is safe in the copy; a place that is not written only costs the place.
        let moved = meta
            .update(&target.scope, copy, |look| look.open = true)
            .and_then(|_| take_off(meta, target));
        if let Err(error) = moved {
            eprintln!("hangar-note: the sticky note's place did not follow its copy: {error}");
        }
    }
    Ok(saved)
}

/// One change of the look of the note `target`, as written.
pub fn set_look(
    meta: &MetaStore,
    target: &Target,
    change: LookChange,
) -> Result<StickyLook, crate::meta::MetaError> {
    meta.update(&target.scope, &target.id, |look| match change {
        LookChange::Color { color } => look.color = color,
        LookChange::OnTop { on } => look.on_top = on,
        LookChange::SeeThrough { on } => look.see_through = on,
    })
    .map(StickyLook::from)
}

/// The saved text of a shared note for Hangar, in memory that is wiped when it goes, with its
/// title and whether a team marked it as sealed with an old key.
pub struct SendSource {
    pub text: Zeroizing<String>,
    pub title: String,
    pub old_key: bool,
}

/// The note `id` of `folder` as it is saved, for sending.
pub fn send_source(
    shared: &SharedNotes,
    folder: &Path,
    id: &str,
) -> Result<SendSource, VaultError> {
    let SharedNote {
        text,
        title,
        old_key,
        ..
    } = shared.read(folder, id)?;
    Ok(SendSource {
        text: Zeroizing::new(text),
        title,
        old_key,
    })
}

/// Whether a shared note goes to Hangar now: a team note under an old key only once the person
/// confirmed Hangar's question (ADR 0002, condition 1); every other note at once.
pub fn may_send(old_key: bool, confirmed: bool) -> bool {
    !old_key || confirmed
}

/// The answer of a send of a shared note: Hangar's, or that the person has to confirm the old key
/// first (`{ "result": "old-key" }`), in which case nothing was sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum SharedSendView {
    Ask(OldKeyAsk),
    Sent(SendView),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "kebab-case")]
pub enum OldKeyAsk {
    OldKey,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::{Bounds, MetaWrites};
    use crate::notes::{folder_key, NoteFolder};
    use crate::test_support::TempDir;
    use crate::vault::tests::{enabled, system_git, LABEL};

    fn target(scope: &str, id: &str) -> Target {
        Target {
            folder_key: "0123456789abcdef0123456789abcdef".to_owned(),
            folder: PathBuf::from("C:/repo"),
            scope: scope.to_owned(),
            id: id.to_owned(),
        }
    }

    const ID: &str = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
    const OTHER: &str = "0b7f6a0e-3c1d-4c5e-9a8b-1f2e3d4c5b6a";

    #[test]
    fn labels_are_a_number_of_this_run_and_nothing_else() {
        for good in [
            "shared-note-0",
            "shared-note-17",
            "shared-note-18446744073709551615",
        ] {
            assert!(is_label(good), "{good}");
        }
        for bad in [
            "shared-note-",
            "shared-note--1",
            "shared-note-1a",
            "shared-note-123456789012345678901",
            "note-general-1",
            "hub",
            &format!("shared-note-{ID}"),
            "shared-note-1/../x",
        ] {
            assert!(!is_label(bad), "{bad}");
        }
        assert!(is_shared_scope("shared-0123"));
        assert!(!is_shared_scope("general"));
        assert!(!is_shared_scope("0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn one_window_per_note_and_a_copy_moves_the_window() {
        let desk = Desk::default();
        let first = desk.place(target("shared-a", ID));
        assert!(first.new);
        assert!(is_label(&first.label));
        // The same note again: the same window.
        assert_eq!(
            desk.place(target("shared-a", ID)),
            Placed {
                label: first.label.clone(),
                new: false
            }
        );
        // Another vault with the same id is another note.
        let other = desk.place(target("shared-b", ID));
        assert!(other.new && other.label != first.label);
        assert_eq!(desk.label_of("shared-a", ID), Some(first.label.clone()));
        assert!(desk.checked(&first.label, ID).is_some());
        assert!(desk.checked(&first.label, OTHER).is_none());
        assert!(desk.checked("shared-note-99", ID).is_none());

        assert!(desk.repoint(&first.label, OTHER));
        assert!(desk.checked(&first.label, ID).is_none());
        assert_eq!(desk.target(&first.label).unwrap().id, OTHER);
        assert_eq!(desk.label_of("shared-a", ID), None);
        assert!(!desk.repoint("shared-note-99", OTHER));

        assert_eq!(
            desk.labels_of_folder("0123456789abcdef0123456789abcdef")
                .len(),
            2
        );
        assert!(desk
            .labels_of_folder("ffffffffffffffffffffffffffffffff")
            .is_empty());
        assert!(desk.forget(&first.label).is_some());
        assert_eq!(desk.labels(), vec![other.label.clone()]);
        // A label is never handed out twice in a run.
        let again = desk.place(target("shared-a", ID));
        assert_ne!(again.label, first.label);
    }

    #[test]
    fn the_window_never_learns_the_folder() {
        let shown = format!("{:?}", target("shared-a", ID));
        assert!(!shown.contains("repo"), "{shown}");
        assert!(shown.contains(ID));
    }

    #[test]
    fn an_old_key_waits_for_the_persons_word() {
        assert!(may_send(false, false));
        assert!(may_send(false, true));
        assert!(!may_send(true, false));
        assert!(may_send(true, true));
        assert_eq!(
            serde_json::to_value(SharedSendView::Ask(OldKeyAsk::OldKey)).unwrap(),
            serde_json::json!({ "result": "old-key" })
        );
        assert_eq!(
            serde_json::to_value(SharedSendView::Sent(SendView::Waiting)).unwrap(),
            serde_json::json!({ "result": "waiting" })
        );
    }

    #[test]
    fn look_changes_read_as_the_window_sends_them() {
        let parse = |value: serde_json::Value| serde_json::from_value::<LookChange>(value).unwrap();
        assert_eq!(
            parse(serde_json::json!({ "kind": "color", "color": "sky" })),
            LookChange::Color {
                color: NoteColor::Sky
            }
        );
        assert_eq!(
            parse(serde_json::json!({ "kind": "onTop", "on": true })),
            LookChange::OnTop { on: true }
        );
        assert_eq!(
            parse(serde_json::json!({ "kind": "seeThrough", "on": false })),
            LookChange::SeeThrough { on: false }
        );
        assert!(
            serde_json::from_value::<LookChange>(serde_json::json!({ "kind": "bounds" })).is_err()
        );
    }

    /// ADR 0021/0022: a shared note's place and look live in `meta.json` under its vault, are
    /// remembered across a start and follow the text into a copy.
    #[test]
    fn a_shared_note_on_the_desktop_is_remembered_and_follows_its_copy() {
        if system_git().is_none() {
            return;
        }
        let dir = TempDir::new("vault-desk");
        let (repo, notes, _, _) = enabled(dir.path());
        let meta = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let key = folder_key(&NoteFolder::at(&repo)).unwrap();
        let note = notes.create_with(&repo, "Plan", "first words").unwrap();
        let unknown = "2c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
        assert!(put_on_desktop(&notes, &meta, &repo, &key, unknown).is_err());

        let OnDesktop {
            target,
            look,
            title,
            was_open,
        } = put_on_desktop(&notes, &meta, &repo, &key, &note.id).unwrap();
        assert_eq!(title, "Plan");
        assert!(look.open);
        assert!(!was_open);
        // Asked again (a second click): it was on the desktop already.
        assert!(
            put_on_desktop(&notes, &meta, &repo, &key, &note.id)
                .unwrap()
                .was_open
        );
        // The folder still holds the vault the window was opened for; another vault's scope not.
        assert!(same_vault(&notes, &target).unwrap());
        let mut elsewhere = target.clone();
        elsewhere.scope = "shared-00000000000000000000000000000000".to_owned();
        assert!(!same_vault(&notes, &elsewhere).unwrap());
        assert_eq!(target.folder_key, key);
        assert!(target.scope.starts_with(SHARED_SCOPE_PREFIX));
        let bounds = Bounds {
            x: 10.0,
            y: 20.0,
            width: 300.0,
            height: 280.0,
        };
        meta.update(&target.scope, &target.id, |look| look.bounds = Some(bounds))
            .unwrap();
        let shown = set_look(&meta, &target, LookChange::SeeThrough { on: true }).unwrap();
        assert!(shown.see_through);
        set_look(
            &meta,
            &target,
            LookChange::Color {
                color: NoteColor::Mint,
            },
        )
        .unwrap();

        // Another start: the entry is read anew from the file and comes back for this vault.
        let again = MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed);
        let back = remembered(&notes, &again, &repo, &key).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].0, target);
        assert_eq!(back[0].1.bounds, Some(bounds));
        assert!(back[0].1.see_through);

        // Another app saved the note meanwhile: the sticky note's text becomes a copy, which the
        // window shows from now on, at the same place and in the same color.
        let desk = Desk::default();
        let placed = desk.place(target.clone());
        let fresh = notes.read(&repo, &note.id).unwrap();
        notes
            .save(&repo, &note.id, "the other app", &fresh.version, LABEL)
            .unwrap();
        let saved = save(
            &notes,
            &again,
            &desk,
            &placed.label,
            &target,
            "my words",
            &fresh.version,
            LABEL,
        )
        .unwrap();
        let Saved::SavedAsCopy { id: copy, .. } = saved else {
            panic!("{saved:?}");
        };
        assert_eq!(desk.target(&placed.label).unwrap().id, copy);
        let moved = again.get(&target.scope, &copy);
        assert!(moved.open && moved.see_through);
        assert_eq!(moved.bounds, Some(bounds));
        assert_eq!(moved.color, NoteColor::Mint);
        assert!(!again.get(&target.scope, &note.id).open);
        assert_eq!(notes.read(&repo, &copy).unwrap().text, "my words");

        // Closed: no longer remembered.
        take_off(&again, &desk.target(&placed.label).unwrap()).unwrap();
        assert!(remembered(&notes, &again, &repo, &key).unwrap().is_empty());
    }

    /// The notes area learns that a shared note sits on the desktop, and its sticky note stays its
    /// editor: moving it to this computer is refused as for a private note.
    #[test]
    fn a_note_on_the_desktop_shows_so_and_is_not_moved() {
        if system_git().is_none() {
            return;
        }
        let dir = TempDir::new("vault-desk-move");
        let (repo, notes, _, _) = enabled(dir.path());
        let service = {
            let store = crate::notes::NotesStore::new(
                &dir.path().join("private"),
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            );
            let (marks, templates) = crate::test_support::own_stores(dir.path());
            crate::service::NotesService::new(
                store,
                MetaStore::open(&dir.path().join("meta.json"), MetaWrites::Allowed),
                crate::categories::CategoryStore::open(
                    &dir.path().join("categories.json"),
                    MetaWrites::Allowed,
                ),
                marks,
                templates,
            )
        };
        let key = folder_key(&NoteFolder::at(&repo)).unwrap();
        let note = notes.create_with(&repo, "Plan", "words").unwrap();
        let rows = looks::list(&notes, service.meta(), &repo).unwrap();
        assert!(!rows[0].on_desktop);
        let target = put_on_desktop(&notes, service.meta(), &repo, &key, &note.id)
            .unwrap()
            .target;
        let rows = looks::list(&notes, service.meta(), &repo).unwrap();
        assert!(rows[0].on_desktop);
        let refused =
            super::super::moves::move_to_private(&service, &notes, &repo, &note.id).unwrap_err();
        assert_eq!(refused.code(), crate::service::ON_DESKTOP_CODE);
        assert_eq!(notes.read(&repo, &note.id).unwrap().text, "words");
        take_off(service.meta(), &target).unwrap();
        assert!(super::super::moves::move_to_private(&service, &notes, &repo, &note.id).is_ok());
    }

    #[test]
    fn the_saved_text_goes_out_as_saved() {
        if system_git().is_none() {
            return;
        }
        let dir = TempDir::new("vault-desk-send");
        let (repo, notes, _, _) = enabled(dir.path());
        let note = notes
            .create_with(&repo, "Plan", "line one\nline two")
            .unwrap();
        let source = send_source(&notes, &repo, &note.id).unwrap();
        assert_eq!(source.text.as_str(), "line one\nline two");
        assert_eq!(source.title, "Plan");
        // A solo vault knows no old keys.
        assert!(!source.old_key);
    }
}
