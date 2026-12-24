//! The status of a project's shared group and the resolution of Git conflicts in it, as Hangar's
//! `ProjectNotes::status` does: conflicted note files are decided without loss and staged,
//! `vault.json` first; nothing else is staged and nothing is committed. A `vault.json` conflict
//! with a team side is left to Hangar. A team vault's notes are opened and its copies sealed
//! through Hangar (ADR 0022), by the rule of Hangar's `resolve_marked`: a side under an old key is
//! never the copy. Each resolution holds the OS lock for one path only.

use std::collections::HashSet;
use std::path::Path;
use std::time::Instant;

use hangar_team_crypto::notes::{self as crypto, KeyRing, VaultId, MAX_FILE_LEN};
use hangar_team_crypto::OsEntropy;
use sha2::{Digest as _, Sha256};

use super::format::{
    check_label, note_path_id, parse_vault, resolve_marked, NoteMeta, Plain, Resolution, Vault,
    VaultFile, NOTES_PATH, NOTE_EXTENSION, VAULT_FILE,
};
use super::git::{self, expected_stages, parse_status, Git, StatusEntry};
use super::store::{
    check_notes_dir, note_file, read_file, write_file, Keys, Open, Project, TeamKeys,
};
use super::{LockReason, ResolvedConflict, SharedNotes, SharedStatus, TeamReason, VaultError};
use crate::fsio::{self, lock};
use crate::notes;
use crate::to_hangar::team::SaveRule;

/// The two sides of a conflict: ours (stage 2) and theirs (stage 3), `None` for a deleted side.
pub(super) type Sides = (Option<Vec<u8>>, Option<Vec<u8>>);

/// One git context for a status: the program, the filter overrides (for `git status`, the one
/// call that may run a filter). Every call gets [`git::TIMEOUT`] of its own: a status makes many
/// calls, and one shared deadline would fail on a slow or busy machine for no single slow call.
struct Run<'a> {
    git: &'a Git,
    root: &'a Path,
    neutral: Vec<String>,
}

impl Run<'_> {
    fn deadline(&self) -> Instant {
        Instant::now() + git::TIMEOUT
    }

    fn status(&self) -> Result<Vec<StatusEntry>, VaultError> {
        let output = self.git.run(
            self.root,
            self.neutral.iter().map(String::as_str).chain([
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=all",
                "--ignore-submodules=all",
                "--",
                NOTES_PATH,
            ]),
            self.deadline(),
            git::MAX_LIST_BYTES,
        )?;
        if !output.usable() {
            return Err(output.failure().into());
        }
        Ok(parse_status(&output.stdout))
    }

    /// The bytes of index stage `stage` (2: ours, 3: theirs); `None` when not readable whole.
    fn stage(&self, stage: u8, path: &str) -> Result<Option<Vec<u8>>, VaultError> {
        let output = self.git.run(
            self.root,
            ["cat-file", "blob", &format!(":{stage}:{path}")],
            self.deadline(),
            MAX_FILE_LEN,
        )?;
        Ok((output.success && !output.truncated).then_some(output.stdout))
    }

    /// The stages a conflict of `code` has, read only as the code promises: `Some((ours,
    /// theirs))`, a side `None` when the code says it deleted the file; `None` overall when an
    /// expected stage could not be read.
    fn stages(&self, code: &str, path: &str) -> Result<Option<Sides>, VaultError> {
        let Some((want_ours, want_theirs)) = expected_stages(code) else {
            return Ok(None);
        };
        let mut sides = [None, None];
        for (slot, (wanted, stage)) in sides.iter_mut().zip([(want_ours, 2), (want_theirs, 3)]) {
            if !wanted {
                continue;
            }
            match self.stage(stage, path)? {
                Some(bytes) => *slot = Some(bytes),
                None => return Ok(None),
            }
        }
        let [ours, theirs] = sides;
        Ok(Some((ours, theirs)))
    }

    /// A git call that changes the index. It never reads a file through a filter, so it needs
    /// no filter overrides (security review N3); only `git status` gets them.
    fn checked(&self, args: &[&str]) -> Result<Vec<u8>, VaultError> {
        let output = self.git.run(self.root, args, self.deadline(), 64 * 1024)?;
        if !output.success || output.truncated {
            return Err(output.failure().into());
        }
        Ok(output.stdout)
    }

    /// `git rm --cached` for a path both sides deleted.
    fn forget(&self, path: &str) -> Result<(), VaultError> {
        self.checked(&["rm", "--cached", "-q", "--", path])
            .map(drop)
    }

    /// Stages the files exactly as they are on disk, without any filter: `git hash-object -w
    /// --no-filters` writes the blob, `git update-index --add --cacheinfo` puts it at stage 0,
    /// which also ends the path's conflict (security review N3; `git add` would run filters).
    fn stage_paths(&self, paths: &[String]) -> Result<(), VaultError> {
        for path in paths {
            let output = self.checked(&["hash-object", "-w", "--no-filters", "--", path])?;
            let oid = String::from_utf8_lossy(&output).trim().to_owned();
            let hex = |len| oid.len() == len && oid.bytes().all(|b| b.is_ascii_hexdigit());
            if !hex(40) && !hex(64) {
                return Err(git::GitError::Failed(None).into());
            }
            self.checked(&[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("100644,{oid},{path}"),
            ])?;
        }
        Ok(())
    }

    /// Whether `path` is still unmerged in the index (`git ls-files -u`), asked again under the
    /// lock before a conflict is resolved.
    fn unmerged(&self, path: &str) -> Result<bool, VaultError> {
        let output = self.git.run(
            self.root,
            ["ls-files", "-u", "-z", "--", path],
            self.deadline(),
            64 * 1024,
        )?;
        if !output.usable() {
            return Err(output.failure().into());
        }
        Ok(!output.stdout.is_empty())
    }

    fn ignored(&self) -> Result<bool, VaultError> {
        let path = format!("{NOTES_PATH}/{VAULT_FILE}");
        Ok(self
            .git
            .run(
                self.root,
                ["check-ignore", "-q", "--", path.as_str()],
                self.deadline(),
                4096,
            )?
            .success)
    }
}

impl SharedNotes {
    /// The shared group's state for a working folder. When a solo vault is unlocked, conflicted
    /// note files are resolved first (`label` names the copies: "Title (label)") and staged.
    /// `untitled` is the title shown for a note whose own one the app would refuse.
    ///
    /// Each conflict is decided and its copy sealed outside the lock; then one hold of
    /// `hangar-notes.lock` checks with `git ls-files -u` that the path is still unmerged, reads
    /// the stages again (they must be the bytes decided on), writes the kept file and the copy
    /// and stages both. A path no longer unmerged, or with other stages, is left as it is.
    ///
    /// The answer also decides whether the search may look into the folder's notes in this run
    /// (`search.rs`): open ones are searchable, any other state ends that; an error leaves it.
    pub fn status(
        &self,
        folder: &Path,
        label: &str,
        untitled: &str,
    ) -> Result<SharedStatus, VaultError> {
        let status = self.status_of(folder, label, untitled);
        if let Ok(status) = &status {
            self.note_searchable(folder, status);
        }
        status
    }

    fn status_of(
        &self,
        folder: &Path,
        label: &str,
        untitled: &str,
    ) -> Result<SharedStatus, VaultError> {
        let label = check_label(label)?;
        let untitled = notes::validate_title(untitled).map_err(super::store::title_error)?;
        lock(&self.state).untitled = Some(untitled);
        if !folder.is_absolute() || git::is_remote(folder) {
            return Err(VaultError::NotRepository);
        }
        let Some(project) = self.locate(folder)? else {
            return Ok(SharedStatus::Unavailable);
        };
        // Asked on every focus: without the folder there is nothing to run git for.
        if !check_notes_dir(&project.root)? {
            lock(&self.watches).hide(&project.dir);
            return Ok(SharedStatus::Off);
        }
        let git = Git::locate()?;

        // One status at a time: two calls must not resolve the same conflict twice.
        let _resolving = lock(&self.resolving);
        let run = Run {
            git: &git,
            root: &project.root,
            neutral: git::filter_overrides(&git, &project.root, Instant::now() + git::TIMEOUT)?,
        };
        let mut entries = run.status()?;
        let vault_path = format!("{NOTES_PATH}/{VAULT_FILE}");
        if let Some(entry) = entries
            .iter()
            .find(|e| e.unmerged() && e.path == vault_path)
            .cloned()
        {
            // In a repository without a record, Git's file (this side's) is the first vault seen,
            // so the other side is not taken over along with it.
            if let Some(VaultFile::Known(vault)) = Self::read_vault(&project)? {
                match self.require_confirmed(folder, &project, &vault, false) {
                    // Not taken over: the conflict stays open, and the check below says why.
                    Ok(())
                    | Err(
                        VaultError::Unconfirmed
                        | VaultError::Locked
                        | VaultError::Downgraded
                        | VaultError::Hangar(_),
                    ) => {}
                    Err(error) => return Err(error),
                }
            }
            // It decides which vault the notes belong to.
            self.resolve_vault(&run, &project, &entry.code)?;
            entries = run.status()?;
        }
        let read = Self::read_vault(&project)?;
        {
            let mut watches = lock(&self.watches);
            match (&read, notes::folder_key(&notes::NoteFolder::at(folder))) {
                (Some(_), Ok(key)) => watches.show(&project.dir, key),
                _ => watches.hide(&project.dir),
            }
        }
        let vault = match read {
            None => return Ok(SharedStatus::Off),
            Some(VaultFile::Newer) => return Ok(SharedStatus::NewerFormat),
            Some(VaultFile::Damaged) => {
                return Ok(SharedStatus::Locked {
                    reason: LockReason::Damaged,
                })
            }
            Some(VaultFile::Known(vault)) => vault,
        };
        // Before the keychain, Hangar or any note: the key of another project's vault lies in the
        // same keychain, so it would open here without a word (`bound.rs`).
        match self.require_confirmed(folder, &project, &vault, false) {
            Ok(()) => {}
            // A first vault its notes say nothing about yet: nothing was recorded or opened.
            Err(VaultError::Locked) => {
                return Ok(SharedStatus::Locked {
                    reason: LockReason::NeedsCode,
                })
            }
            Err(VaultError::Downgraded) => {
                return Ok(SharedStatus::Locked {
                    reason: LockReason::Downgraded,
                })
            }
            Err(VaultError::Hangar(error)) => {
                // Hangar's own word on the vault is the clearer line (not a member, waiting).
                let reason = match self.team_gate(folder, &vault) {
                    Ok(_) => TeamReason::of(&error),
                    Err(reason) => reason,
                };
                return Ok(SharedStatus::Team { reason });
            }
            Err(VaultError::Unconfirmed) => {
                return Ok(SharedStatus::Changed {
                    vault: vault.vault.to_hex(),
                })
            }
            Err(error) => return Err(error),
        }
        if vault.is_team() {
            return self.team_status(folder, &run, &project, vault, entries, label);
        }
        // Before the keychain is asked: a solo file for a vault known here as a team's may be a
        // past member's rewrite, sealed with a solo key that person holds.
        if self.team_marked(&vault.vault)? {
            return Ok(SharedStatus::Locked {
                reason: LockReason::Downgraded,
            });
        }
        let Some(ring) = self.ring(&vault.vault) else {
            return Ok(SharedStatus::Locked {
                reason: LockReason::NeedsCode,
            });
        };
        let open = Open {
            vault,
            keys: Keys::Solo(ring),
            project: project.clone(),
            untitled: self.untitled(),
        };
        let resolved = self.resolve_conflicts(&run, &open, &entries, label)?;
        // Conflicts left to Git keep their files as they are.
        let left = Self::left_conflicts(&run)?;
        self.reseal_foreign(&open, &left)?;
        if resolved.attempted {
            entries = run.status()?;
        }
        let ignored = run.ignored()?;
        let unreadable = self.scan(&open)?.1;
        Ok(SharedStatus::Unlocked {
            uncommitted: entries.len(),
            ignored,
            unreadable,
            resolved: resolved.done,
        })
    }

    /// The status of a team vault (ADR 0022): Hangar's `team/status` first, for this folder as
    /// the window named it. A state Hangar does not open here, a vault id other than the one this
    /// app read, or no usable answer is one line ([`SharedStatus::Team`]). Unlocked: conflicts are
    /// resolved through Hangar, known notes under an old key are moved to the newest key while
    /// saving is allowed, and the notes are counted.
    fn team_status(
        &self,
        folder: &Path,
        run: &Run<'_>,
        project: &Project,
        vault: Vault,
        mut entries: Vec<StatusEntry>,
        label: &str,
    ) -> Result<SharedStatus, VaultError> {
        let line = |reason| Ok(SharedStatus::Team { reason });
        let (client, save) = match self.team_gate(folder, &vault) {
            Ok(gate) => gate,
            Err(reason) => return line(reason),
        };
        // Recorded before anything is read or written, so a later solo file with this id is
        // refused; a record that fails stops here rather than going on unprotected.
        self.mark_team(&vault.vault)?;
        let record = Some(self.team_record(&vault.vault));
        let open = Open {
            vault,
            keys: Keys::Team(TeamKeys {
                client,
                folder: folder.to_path_buf(),
                record,
            }),
            project: project.clone(),
            untitled: self.untitled(),
        };
        let resolved = match self.resolve_conflicts(run, &open, &entries, label) {
            Ok(resolved) => resolved,
            Err(VaultError::Hangar(error)) => return line(TeamReason::of(&error)),
            Err(error) => return Err(error),
        };
        let left = Self::left_conflicts(run)?;
        let (scanned, unreadable) = match self.scan(&open) {
            Ok(scan) => scan,
            Err(VaultError::Hangar(error)) => return line(TeamReason::of(&error)),
            Err(error) => return Err(error),
        };
        let resealed = if save == SaveRule::Ok {
            self.reseal_known(&open, &scanned, &left)?
        } else {
            0
        };
        if resolved.attempted || resealed > 0 {
            entries = run.status()?;
        }
        Ok(SharedStatus::TeamUnlocked {
            save,
            uncommitted: entries.len(),
            ignored: run.ignored()?,
            unreadable,
            resolved: resolved.done,
        })
    }

    /// The note ids whose conflicts are left to Git.
    fn left_conflicts(run: &Run<'_>) -> Result<HashSet<String>, VaultError> {
        Ok(run
            .status()?
            .iter()
            .filter(|e| e.unmerged())
            .filter_map(|e| note_path_id(&e.path).map(str::to_owned))
            .collect())
    }

    /// Every conflicted note file of `entries`, one hold of the lock each.
    fn resolve_conflicts(
        &self,
        run: &Run<'_>,
        open: &Open,
        entries: &[StatusEntry],
        label: &str,
    ) -> Result<Resolved, VaultError> {
        let conflicted: Vec<&StatusEntry> = entries
            .iter()
            .filter(|e| e.unmerged() && note_path_id(&e.path).is_some())
            .collect();
        let mut done = Vec::new();
        for entry in &conflicted {
            if entry.code == "DD" {
                // Both sides deleted the note (or renamed it away): nothing to keep.
                self.locked(&open.project, || {
                    if run.unmerged(&entry.path)? {
                        run.forget(&entry.path)?;
                    }
                    Ok(())
                })?;
                continue;
            }
            if let Some(resolved) = self.resolve_note(run, open, entry, label)? {
                done.push(resolved);
            }
        }
        Ok(Resolved {
            attempted: !conflicted.is_empty(),
            done,
        })
    }

    /// One conflicted note. A side that does not open here cannot be copied without loss: the
    /// conflict stays for Git to show. The kept side keeps its exact bytes; the other becomes a
    /// new note under a new id, sealed with the ring's newest key before the lock is taken.
    fn resolve_note(
        &self,
        run: &Run<'_>,
        open: &Open,
        entry: &StatusEntry,
        label: &str,
    ) -> Result<Option<ResolvedConflict>, VaultError> {
        let path = entry.path.as_str();
        let Some(id) = note_path_id(path) else {
            return Ok(None);
        };
        let Some(sides) = run.stages(&entry.code, path)? else {
            return Ok(None);
        };
        // A side that does not open leaves the conflict to Git.
        let present: Vec<(String, Vec<u8>)> = [&sides.0, &sides.1]
            .into_iter()
            .flatten()
            .map(|bytes| (id.to_owned(), bytes.clone()))
            .collect();
        let mut opened = Vec::new();
        for file in &present {
            // One call per side: the two sides share the note id, which one call takes once.
            match super::team::open_many(open, std::slice::from_ref(file))?.pop() {
                Some(Ok(note)) => opened.push(note),
                _ => return Ok(None),
            }
        }
        let mut opened = opened.into_iter();
        let mut side = |bytes: &Option<Vec<u8>>| bytes.as_ref().and_then(|_| opened.next());
        let ours = side(&sides.0);
        let theirs = side(&sides.1);
        let old = (
            ours.as_ref().is_some_and(|note| note.old_key),
            theirs.as_ref().is_some_and(|note| note.old_key),
        );
        let ours = ours.map(|note| note.plain);
        let theirs = theirs.map(|note| note.plain);
        let Some(resolution) = resolve_marked(ours.as_ref(), theirs.as_ref(), label, old) else {
            return Ok(None);
        };
        let (kept, kept_bytes, copy) = match &resolution {
            Resolution::KeepOurs => (ours.as_ref(), sides.0.as_ref(), None),
            Resolution::KeepTheirs => (theirs.as_ref(), sides.1.as_ref(), None),
            Resolution::KeepBoth {
                keep_ours: true,
                copy_title,
            } => (
                ours.as_ref(),
                sides.0.as_ref(),
                theirs.as_ref().map(|other| (other, copy_title.clone())),
            ),
            Resolution::KeepBoth {
                keep_ours: false,
                copy_title,
            } => (
                theirs.as_ref(),
                sides.1.as_ref(),
                ours.as_ref().map(|other| (other, copy_title.clone())),
            ),
        };
        // The bytes of the side that becomes the copy, for Hangar's `copy` seal.
        let copied_bytes = match &resolution {
            Resolution::KeepBoth { keep_ours, .. } => {
                if *keep_ours {
                    sides.1.as_deref()
                } else {
                    sides.0.as_deref()
                }
            }
            _ => None,
        };
        let copy = match (copy, copied_bytes) {
            (Some((other, title)), Some(from)) => {
                let copy_id = copy_id(&open.vault.vault, id, &sides);
                let sealed = match open.team() {
                    None => {
                        let plain = Plain {
                            meta: NoteMeta {
                                title: title.clone(),
                                ..other.meta.clone()
                            },
                            body: other.body.clone(),
                        };
                        Self::seal(open, &copy_id, &plain)?
                    }
                    Some(_) => match super::team::seal_copy(open, &copy_id, (id, from), &title) {
                        Ok(sealed) => sealed,
                        Err(error) => {
                            // Not now (the save rule, no slot, an old side): the conflict stays
                            // for a later status or for Git.
                            eprintln!(
                                "hangar-note: a team note conflict is left for later: {}",
                                error.code()
                            );
                            return Ok(None);
                        }
                    },
                };
                Some((copy_id, title, sealed, other.body.clone()))
            }
            _ => None,
        };
        // A copy an earlier, cut short run wrote is checked outside the lock (a team vault asks
        // Hangar, which never happens under the lock) and must still hold those bytes inside it.
        // It counts only when it is the intended copy, title and text (security review S-F3): the
        // id is derived from the conflict, so a member can put a file of their own there first,
        // and taking it would drop the other side's text.
        let existing = match &copy {
            Some((copy_id, title, _, body)) => {
                match read_file(&note_file(&open.project.dir, copy_id)) {
                    Ok(None) => None,
                    Ok(Some(bytes)) => match Self::decrypt(open, copy_id, &bytes) {
                        Ok(found) if found.meta.title == *title && *found.body == **body => {
                            Some(bytes)
                        }
                        Ok(_) | Err(_) => return Ok(None),
                    },
                    Err(VaultError::Unreadable) => return Ok(None),
                    Err(error) => return Err(error),
                }
            }
            None => None,
        };
        let target = note_file(&open.project.dir, id);
        let done = self.locked(&open.project, || {
            // Resolved or changed meanwhile (by Hangar, or by the person in Git): left alone.
            if !run.unmerged(path)? || run.stages(&entry.code, path)?.as_ref() != Some(&sides) {
                return Ok(false);
            }
            if !check_notes_dir(&open.project.root)? {
                return Ok(false);
            }
            // The working tree must still hold ours as Git left it (or nothing, when ours deleted
            // it), or what an earlier, cut short run of this resolution wrote: a text saved into
            // the file while the conflict waited is never overwritten (security review M1).
            let now = match read_file(&target) {
                Ok(now) => now,
                Err(VaultError::Unreadable) => return Ok(false),
                Err(error) => return Err(error),
            };
            if now != sides.0 && now.as_ref() != kept_bytes {
                return Ok(false);
            }
            // The copy is staged before the conflict path: a run cut short in between leaves the
            // conflict open, never a resolved path without its copy (security review F2).
            let mut staged = Vec::new();
            if let Some((copy_id, _, sealed, _)) = &copy {
                // The copy's id comes from the conflict itself: a run that was cut short after
                // writing it finds it again and only stages it (security review N1).
                let copy_path = note_file(&open.project.dir, copy_id);
                match read_file(&copy_path) {
                    Ok(None) => Self::write_new(open, copy_id, sealed)?,
                    Ok(Some(bytes)) if existing.as_ref() == Some(&bytes) => {}
                    Ok(Some(_)) | Err(VaultError::Unreadable) => return Ok(false),
                    Err(error) => return Err(error),
                }
                staged.push(format!("{NOTES_PATH}/{copy_id}{NOTE_EXTENSION}"));
            }
            if let Some(bytes) = kept_bytes {
                if now.as_ref() != Some(bytes) {
                    write_file(&target, bytes)?;
                }
            }
            staged.push(path.to_owned());
            run.stage_paths(&staged)?;
            Ok(true)
        })?;
        Ok(done
            .then(|| {
                kept.map(|kept| ResolvedConflict {
                    title: kept.meta.title.clone(),
                    copy: copy.map(|(_, title, _, _)| title),
                })
            })
            .flatten())
    }

    /// Two branches turned notes on. Resolved only when both sides are solo vaults of this
    /// format, the person confirmed both for this repository (`bound.rs`) and this computer holds
    /// both key rings: the vault whose id sorts first stays and
    /// the other's notes are sealed anew into it under the same ids, one note per hold of the
    /// lock. A side of a newer format, a damaged or team side, one not confirmed here, a stage that
    /// could not be read, or a ring this computer lacks leaves the conflict to the person (or to
    /// Hangar) and touches no byte: a foreign vault never wins by its id, nor by its key, which
    /// this computer may hold from another project.
    fn resolve_vault(
        &self,
        run: &Run<'_>,
        project: &Project,
        code: &str,
    ) -> Result<(), VaultError> {
        let path = format!("{NOTES_PATH}/{VAULT_FILE}");
        let Some(sides) = run.stages(code, &path)? else {
            return Ok(());
        };
        // Also when only one side has the file, or both name the same vault: what is written and
        // staged decides which vault the notes belong to.
        // A solo side of a vault known here as a team's is left to the person, like a team, a
        // newer or a damaged side; a record that cannot be checked counts as present.
        let solo = |bytes: &Option<Vec<u8>>| -> Result<Option<(Vec<u8>, Vault)>, ()> {
            match bytes {
                None => Ok(None),
                Some(bytes) => match parse_vault(bytes) {
                    VaultFile::Known(vault)
                        if !vault.is_team()
                            && self.is_confirmed(project, &vault.vault)
                            && !self.team_marked(&vault.vault).unwrap_or(true) =>
                    {
                        Ok(Some((bytes.clone(), vault)))
                    }
                    _ => Err(()),
                },
            }
        };
        let (Ok(ours), Ok(theirs)) = (solo(&sides.0), solo(&sides.1)) else {
            return Ok(());
        };
        let (winner, loser) = match (ours, theirs) {
            (Some(a), Some(b)) if a.1.vault == b.1.vault => (a, None),
            (Some(a), Some(b)) => {
                let (Some(_), Some(_)) = (self.ring(&a.1.vault), self.ring(&b.1.vault)) else {
                    return Ok(());
                };
                if a.1.vault < b.1.vault {
                    (a, Some(b))
                } else {
                    (b, Some(a))
                }
            }
            (Some(one), None) | (None, Some(one)) => (one, None),
            (None, None) => return Ok(()),
        };
        let done = self.locked(project, || {
            if !run.unmerged(&path)? || run.stages(code, &path)?.as_ref() != Some(&sides) {
                return Ok(false);
            }
            if !check_notes_dir(&project.root)? {
                return Ok(false);
            }
            let target = project.dir.join(VAULT_FILE);
            let now = match read_file(&target) {
                Ok(now) => now,
                Err(VaultError::Unreadable) => return Ok(false),
                Err(error) => return Err(error),
            };
            // As for a note: ours as Git left it, or what a cut short run wrote, nothing else.
            if now != sides.0 && now.as_ref() != Some(&winner.0) {
                return Ok(false);
            }
            write_file(&target, &winner.0)?;
            // Recorded before anything is staged: only a vault this resolution absorbed may
            // have its notes sealed into the winner, also by a later run (security review F1).
            if let Some((_, loser)) = &loser {
                self.change_absorbed(&winner.1.vault, |ids| ids.push(loser.vault))?;
            }
            run.stage_paths(std::slice::from_ref(&path))?;
            Ok(true)
        })?;
        if let (true, Some((_, loser))) = (done, loser) {
            if let (Some(from), Some(to)) = (self.ring(&loser.vault), self.ring(&winner.1.vault)) {
                self.move_vault_notes(run, project, (&loser, &from), (&winner.1, &to))?;
            }
        }
        Ok(())
    }

    /// Seals every note that opens in vault `from` anew into vault `to` (same id) and stages it.
    /// A note that fails is counted and logged; the others go on (security review N4).
    fn move_vault_notes(
        &self,
        run: &Run<'_>,
        project: &Project,
        from: (&Vault, &KeyRing),
        to: (&Vault, &KeyRing),
    ) -> Result<(), VaultError> {
        let mut failed = 0usize;
        for (id, path) in Self::note_files(&project.dir)? {
            let Ok(Some(bytes)) = read_file(&path) else {
                continue;
            };
            let from = (&from.0.vault, from.1);
            if let Err(error) = self.reseal_one(Some(run), project, &id, &bytes, from, to) {
                eprintln!("hangar-note: a shared note was not moved into the kept vault: {error}");
                failed += 1;
            }
        }
        if failed > 0 {
            eprintln!("hangar-note: {failed} shared notes stay in the other vault for now");
        }
        Ok(())
    }

    /// Notes of the folder sealed with a key of a vault this one absorbed (one that lost a
    /// `vault.json` conflict, whose notes arrived later or were not finished): sealed anew into
    /// the folder's vault, one hold per note, nothing staged (as Hangar's `reseal_known`). Only
    /// the recorded losers count (security review F1), with their rings from this run or the
    /// keychain, so a restart finishes the work (F3). The record is kept for good: a note of the
    /// loser may still turn up from another branch. Conflicted paths are left to the resolution.
    /// A note that fails is counted.
    fn reseal_foreign(&self, open: &Open, left: &HashSet<String>) -> Result<(), VaultError> {
        let Some(own) = open.ring() else {
            return Ok(());
        };
        let recorded = self.absorbed(&open.vault.vault);
        if recorded.is_empty() {
            return Ok(());
        }
        // A loser recorded before it was known here as a team's never lends its solo key.
        let losers: Vec<(VaultId, KeyRing)> = recorded
            .iter()
            .filter(|vault| !self.team_marked(vault).unwrap_or(true))
            .filter_map(|vault| self.ring(vault).map(|ring| (*vault, ring)))
            .collect();
        let mut failed = 0usize;
        let mut budget = super::store::MAX_SCAN_BYTES;
        for (id, path) in Self::note_files(&open.project.dir)? {
            let Some(key) = header_key(&path) else {
                continue;
            };
            if own.get(key).is_some() {
                continue;
            }
            let Some((vault, ring)) = losers.iter().find(|(_, ring)| ring.get(key).is_some())
            else {
                continue;
            };
            if left.contains(&id) {
                continue;
            }
            let Ok(Some(bytes)) = read_file(&path) else {
                continue;
            };
            let Some(rest) = u64::try_from(bytes.len())
                .ok()
                .and_then(|len| budget.checked_sub(len))
            else {
                break;
            };
            budget = rest;
            let to = (&open.vault, own);
            if let Err(error) = self.reseal_one(None, &open.project, &id, &bytes, (vault, ring), to)
            {
                eprintln!("hangar-note: a note of an absorbed vault was not sealed anew: {error}");
                failed += 1;
            }
        }
        if failed > 0 {
            eprintln!("hangar-note: {failed} notes of an absorbed vault stay as they are for now");
        }
        Ok(())
    }

    /// One note from vault `from` into vault `to` under the same id: opened and sealed outside
    /// the lock, written in a hold of its own only while its file still holds `bytes`, and
    /// staged when `run` is given. `Ok(false)` when it does not open with `from` or changed.
    fn reseal_one(
        &self,
        run: Option<&Run<'_>>,
        project: &Project,
        id: &str,
        bytes: &[u8],
        (from_vault, from): (&VaultId, &KeyRing),
        (to_vault, to): (&Vault, &KeyRing),
    ) -> Result<bool, VaultError> {
        let Ok(plain) = crypto::open_note(from, from_vault, id, bytes) else {
            return Ok(false);
        };
        let sealed = crypto::seal_note(to, &to_vault.vault, id, &plain, &mut OsEntropy)?;
        let path = note_file(&project.dir, id);
        self.locked(project, || {
            if !matches!(read_file(&path), Ok(Some(now)) if now == bytes) {
                return Ok(false);
            }
            if !check_notes_dir(&project.root)? {
                return Ok(false);
            }
            write_file(&path, sealed.as_bytes())?;
            if let Some(run) = run {
                run.stage_paths(&[format!("{NOTES_PATH}/{id}{NOTE_EXTENSION}")])?;
            }
            Ok(true)
        })
    }
}

/// The conflicts one status went through: whether there were any, and those it resolved.
struct Resolved {
    attempted: bool,
    done: Vec<ResolvedConflict>,
}

/// The key a note file's first line names, read from at most 128 bytes.
pub(super) fn header_key(path: &Path) -> Option<crypto::KeyId> {
    let mut line = fsio::read_prefix(path, 128).ok()?;
    let end = line.iter().position(|b| *b == b'\n')?;
    line.truncate(end + 1);
    // `note_header` wants two lines; the second is checked when the whole file is read.
    line.extend_from_slice(b"A\n");
    crypto::note_header(&line).ok().map(|header| header.key)
}

/// The id of a conflict copy, the same for every run over the same conflict (security review
/// N1): the first 16 bytes of SHA-256 over a fixed label, the vault id, the note id and both
/// stages (each with a presence byte and its length), with the version and variant bits of a
/// UUID v4.
pub(super) fn copy_id(vault: &VaultId, id: &str, sides: &Sides) -> String {
    let mut hash = Sha256::new();
    hash.update(b"hangar-note/conflict-copy/v1\0");
    hash.update(vault.to_hex().as_bytes());
    hash.update(id.as_bytes());
    for side in [&sides.0, &sides.1] {
        match side {
            Some(bytes) => {
                hash.update([1]);
                hash.update(u64::try_from(bytes.len()).unwrap_or(u64::MAX).to_be_bytes());
                hash.update(bytes);
            }
            None => hash.update([0]),
        }
    }
    let digest = hash.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(bytes).to_string()
}
