//! The clean-up page (ADR 0073): private notes that are empty, have the same text as another, or
//! were not opened for a long time. It only reports; nothing is changed by looking. Only the notes
//! folder is read, so locked, shared and team notes never come up.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};

use super::{inbox_deleted, BulkChange, NotesService, ServiceError, MAX_SCOPES};
use crate::attachments;
use crate::fsio::lock;
use crate::images::{named_in, without_images_cut};
use crate::links::{link_targets, normalize};
use crate::marks::Snooze;
use crate::meta::NoteColor;
use crate::notes::{content_version, folder_key, NoteFolder};
use crate::recur::{day_number, parts};
use crate::tasks::open_tasks;

/// "Not opened for a long time": this many days without an opening or a change.
pub const STALE_DAYS: i64 = 180;
/// The text a row shows for comparing.
const PREVIEW_CHARS: usize = 600;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupNote {
    pub folder_key: String,
    pub path: Option<std::path::PathBuf>,
    pub id: String,
    pub title: String,
    pub updated_at: Option<u64>,
    /// The day it was last opened; `None` when that was not recorded yet.
    pub opened: Option<String>,
    /// The file as it was read: a note changed since is not deleted.
    pub version: String,
    pub color: NoteColor,
    pub preview: String,
    pub pinned: bool,
    pub on_desktop: bool,
    pub inbox: bool,
    /// Put away until a day, or back from that: archiving ends it, so the page's "Undo" needs
    /// it (ADR 0074).
    pub snooze: Option<Snooze>,
    pub tasks: bool,
    pub reminder: bool,
    pub files: bool,
    /// Another note links to it by its title.
    pub linked: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupScan {
    pub empty: Vec<CleanupNote>,
    /// Notes with the same text, the newest first in each group.
    pub duplicates: Vec<Vec<CleanupNote>>,
    /// The longest untouched first.
    pub old: Vec<CleanupNote>,
    /// Not every note was read (the search's limits).
    pub cut: bool,
    /// Stopped: by the person, or by a newer look.
    pub cancelled: bool,
}

/// One note chosen for the trash, as the page read it.
#[derive(Debug, Clone, Deserialize)]
pub struct CleanupTarget {
    pub folder: NoteFolder,
    pub id: String,
    pub version: String,
}

/// The text two notes are the same by: line ends, blanks at the ends of lines, runs of blanks
/// inside a line and runs of blank lines do not count. A text that may hold code (a backtick,
/// `~~~`, a line indented as code) is compared as written apart from line ends and blank lines
/// at its end: telling where code ends takes a Markdown parser, and in doubt two notes differ.
fn same_text(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<&str> = text.split('\n').collect();
    let code = text.contains('`')
        || text.contains("~~~")
        || lines
            .iter()
            .any(|line| line.starts_with("    ") || line.starts_with('\t'));
    if code {
        while lines.last().is_some_and(|line| line.trim().is_empty()) {
            lines.pop();
        }
        return lines.join("\n");
    }
    let mut out = String::with_capacity(text.len());
    let mut blank = false;
    for line in lines {
        let body = line.trim_start();
        if body.is_empty() {
            blank = true;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank { "\n\n" } else { "\n" });
        }
        blank = false;
        out.push_str(&line[..line.len() - body.len()]);
        for (index, word) in body.split_whitespace().enumerate() {
            if index > 0 {
                out.push(' ');
            }
            out.push_str(word);
        }
    }
    out
}

fn preview(text: &str) -> String {
    without_images_cut(text.trim())
        .chars()
        .take(PREVIEW_CHARS)
        .collect()
}

/// The day of `date` (`YYYY-MM-DD`) as a number.
fn day_of(date: &str) -> Option<i64> {
    parts(date).map(|(year, month, day)| day_number(year, month, day))
}

/// The day a note was last in use: opened or changed, whichever is later.
fn last_use(note: &CleanupNote) -> Option<i64> {
    let opened = note.opened.as_deref().and_then(day_of);
    let changed = note
        .updated_at
        .and_then(|ms| i64::try_from(ms / DAY_MS).ok());
    opened.max(changed)
}

impl NotesService {
    /// Stops the running [`Self::cleanup_scan`].
    pub fn cancel_cleanup(&self) {
        self.cleanup_generation.fetch_add(1, Ordering::Relaxed);
    }

    /// Looks through the notes of `folders` on `today` (`YYYY-MM-DD`). Every scope is read, so
    /// that a link from anywhere counts. The latest ask wins.
    pub fn cleanup_scan(
        &self,
        folders: &[NoteFolder],
        today: &str,
    ) -> Result<CleanupScan, ServiceError> {
        self.cleanup_scan_stepped(folders, today, || {})
    }

    /// [`Self::cleanup_scan`] with a step after each note read, for a test.
    fn cleanup_scan_stepped(
        &self,
        folders: &[NoteFolder],
        today: &str,
        mut after_note: impl FnMut(),
    ) -> Result<CleanupScan, ServiceError> {
        let mut wanted = HashSet::new();
        for folder in folders.iter().take(MAX_SCOPES) {
            wanted.insert(folder_key(folder)?);
        }
        let today = day_of(today).ok_or(crate::marks::MarkError::InvalidDay)?;
        let generation = self.cleanup_generation.fetch_add(1, Ordering::Relaxed) + 1;
        let replaced = || self.cleanup_generation.load(Ordering::Relaxed) != generation;
        let marks = self.marks.refresh();
        // Target, then the notes that link to it, so a note's link to itself does not count.
        let mut linked: HashMap<String, HashSet<(String, String)>> = HashMap::new();
        let mut empty = Vec::new();
        let mut by_text: HashMap<String, Vec<CleanupNote>> = HashMap::new();
        let mut rest = Vec::new();
        let complete = self
            .store
            .scan_texts_until(None, replaced, |note, text, version| {
                after_note();
                for target in link_targets(text) {
                    linked
                        .entry(target)
                        .or_default()
                        .insert((note.scope.clone(), note.id.clone()));
                }
                if !wanted.contains(&note.scope) || marks.is_archived(&note.scope, &note.id) {
                    return true;
                }
                let look = self.meta.get(&note.scope, &note.id);
                let tasks = open_tasks(text);
                let row = CleanupNote {
                    folder_key: note.scope.clone(),
                    path: note.path.clone(),
                    id: note.id.clone(),
                    title: note.title.clone(),
                    updated_at: note.updated_at,
                    opened: self.opened.as_ref().and_then(|store| {
                        store.with(|opened| opened.day(&note.scope, &note.id).map(str::to_owned))
                    }),
                    version,
                    color: look.color,
                    preview: preview(text),
                    pinned: marks.is_pinned(&note.scope, &note.id),
                    on_desktop: look.open,
                    inbox: marks.is_inbox(&note.scope, &note.id),
                    snooze: marks.snooze(&note.scope, &note.id).cloned(),
                    tasks: !tasks.is_empty(),
                    reminder: tasks.iter().any(|task| task.due.is_some()),
                    files: !named_in(text).is_empty() || !attachments::named_in(text).is_empty(),
                    linked: false,
                };
                if text.trim().is_empty() {
                    empty.push(row);
                } else {
                    by_text
                        .entry(content_version(same_text(text).as_bytes()))
                        .or_default()
                        .push(row);
                }
                true
            })?;
        if replaced() {
            return Ok(CleanupScan {
                cancelled: true,
                ..CleanupScan::default()
            });
        }
        let link = |row: &mut CleanupNote| {
            row.linked = linked.get(&normalize(&row.title)).is_some_and(|from| {
                from.iter()
                    .any(|(scope, id)| *scope != row.folder_key || *id != row.id)
            });
        };
        let mut duplicates = Vec::new();
        for (_, mut group) in by_text {
            group.iter_mut().for_each(link);
            if group.len() > 1 {
                group.sort_by(|a, b| {
                    b.updated_at
                        .cmp(&a.updated_at)
                        .then_with(|| a.title.cmp(&b.title))
                });
                duplicates.push(group);
            } else {
                // Only the groups show text to compare.
                group.iter_mut().for_each(|row| row.preview.clear());
                rest.append(&mut group);
            }
        }
        duplicates.sort_by(|a, b| {
            b[0].updated_at
                .cmp(&a[0].updated_at)
                .then_with(|| a[0].id.cmp(&b[0].id))
        });
        empty.iter_mut().for_each(|row| {
            link(row);
            row.preview.clear();
        });
        empty.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        // A note put away is waiting on purpose.
        rest.retain(|row| {
            let away = row
                .snooze
                .as_ref()
                .and_then(|snooze| day_of(&snooze.until))
                .is_some_and(|until| until > today);
            !away && last_use(row).is_some_and(|last| today - last >= STALE_DAYS)
        });
        rest.sort_by(|a, b| last_use(a).cmp(&last_use(b)).then_with(|| a.id.cmp(&b.id)));
        Ok(CleanupScan {
            empty,
            duplicates,
            old: rest,
            cut: !complete,
            cancelled: false,
        })
    }

    /// Moves the chosen notes into the trash, each only while its file is still as the page read
    /// it and it is not on the desktop. Answers for each `None` or the code of why not, and
    /// whether the inbox is among those that went, so its notification goes with it.
    pub fn cleanup_delete(&self, notes: &[CleanupTarget]) -> (Vec<Option<&'static str>>, bool) {
        let inboxes: Vec<bool> = {
            let _editors = lock(&self.editors);
            notes
                .iter()
                .map(|note| self.is_inbox(&note.folder, &note.id))
                .collect()
        };
        let codes: Vec<_> = notes
            .iter()
            .map(
                |note| match self.delete_unchanged(&note.folder, &note.id, &note.version) {
                    Ok(true) => None,
                    Ok(false) => Some("changed"),
                    Err(error) => {
                        eprintln!("hangar-note: not cleaned up: {error}");
                        Some(error.code())
                    }
                },
            )
            .collect();
        let inbox_gone = inbox_deleted(&BulkChange::Delete, &inboxes, &codes);
        (codes, inbox_gone)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests_support::service;
    use super::*;
    use crate::test_support::TempDir;

    const TODAY: &str = "2030-01-01";

    fn general() -> NoteFolder {
        NoteFolder::general()
    }

    fn add(service: &NotesService, title: &str, text: &str) -> String {
        service
            .create_with_text(&general(), title, text, NoteColor::default())
            .unwrap()
    }

    fn scan(service: &NotesService) -> CleanupScan {
        service.cleanup_scan(&[general()], TODAY).unwrap()
    }

    fn titles(rows: &[CleanupNote]) -> Vec<&str> {
        rows.iter().map(|row| row.title.as_str()).collect()
    }

    #[test]
    fn same_text_ignores_blanks_and_line_ends_but_not_structure() {
        assert_eq!(same_text("a  b \r\n\r\n\r\nc\r\n"), same_text("\na b\n\nc"));
        assert_ne!(same_text("a\nb"), same_text("a b"));
        assert_ne!(same_text("- a\n  - b"), same_text("- a\n- b"));
        assert_ne!(same_text("```\na  b\n```"), same_text("```\na b\n```"));
    }

    #[test]
    fn a_difference_in_blanks_inside_code_counts() {
        for (a, b) in [
            // A shorter fence inside a longer one does not end it.
            ("````\n```\na  b\n````", "````\n```\na b\n````"),
            // Another fence character does not end it.
            ("```\n~~~\na  b\n```", "```\n~~~\na b\n```"),
            ("```\n``` x\na  b\n```", "```\n``` x\na b\n```"),
            ("```\na\n\n\nb\n```", "```\na\n\nb\n```"),
            ("```\na \n```", "```\na\n```"),
            ("- ```\n  a  b\n  ```", "- ```\n  a b\n  ```"),
            ("> ```\n> a  b\n> ```", "> ```\n> a b\n> ```"),
            ("    a  b", "    a b"),
            ("\ta  b", "\ta b"),
            ("    a\n\n\n    b", "    a\n\n    b"),
            ("see `a  b` here", "see `a b` here"),
            ("see `x\na  b\ny` here", "see `x\na b\ny` here"),
            // A list line with a fence inside an open fence does not end it.
            ("```\n- ```\na  b\n```", "```\n- ```\na b\n```"),
            // Nor does a fence indented as code.
            ("```\n    ```\na  b\n```", "```\n    ```\na b\n```"),
            ("see ``x\na  b\ny`` here", "see ``x\na b\ny`` here"),
        ] {
            assert_ne!(same_text(a), same_text(b), "{a:?}");
        }
        // A text with code is compared as written as a whole: in doubt two notes differ.
        assert_ne!(
            same_text("```\nx\n```\na  b"),
            same_text("```\nx\n```\na b")
        );
        assert_ne!(same_text("`x` a\n\nc  d"), same_text("`x` a\n\nc d"));
        // Line ends and blank lines at the end still do not count.
        assert_eq!(same_text("`a`\r\nb\r\n \r\n"), same_text("`a`\nb"));
    }

    #[test]
    fn only_equal_notes_carry_their_text_and_a_snooze_is_told_as_it_is() {
        let dir = TempDir::new("cleanup-preview");
        let service = service(&dir);
        add(&service, "Empty", "");
        let alone = add(&service, "Alone", "secret words");
        add(&service, "One", "same");
        add(&service, "Two", "same");
        let back = Snooze {
            until: "2029-01-01".to_owned(),
            seen: None,
        };
        service
            .set_snooze(&general(), &alone, Some(back.clone()))
            .unwrap();
        let found = scan(&service);
        assert_eq!(found.old[0].preview, "");
        assert_eq!(found.old[0].snooze, Some(back));
        assert!(found.duplicates[0].iter().all(|row| row.preview == "same"));
    }

    #[test]
    fn the_inbox_counts_as_gone_only_when_it_went() {
        let dir = TempDir::new("cleanup-inbox");
        let service = service(&dir);
        let inbox = add(&service, "Inbox", "");
        add(&service, "Other", "");
        service.set_inbox(&general(), &inbox, true).unwrap();
        let found = scan(&service);
        let targets = |version: Option<&str>| -> Vec<CleanupTarget> {
            found
                .empty
                .iter()
                .map(|row| CleanupTarget {
                    folder: general(),
                    id: row.id.clone(),
                    version: match version {
                        Some(version) if row.id == inbox => version.to_owned(),
                        _ => row.version.clone(),
                    },
                })
                .collect()
        };
        // The other one goes, the inbox stays as it "changed".
        let (codes, gone) = service.cleanup_delete(&targets(Some("old")));
        assert_eq!(codes.iter().filter(|code| code.is_none()).count(), 1);
        assert!(!gone);
        let inbox_only: Vec<_> = targets(None)
            .into_iter()
            .filter(|target| target.id == inbox)
            .collect();
        assert_eq!(service.cleanup_delete(&inbox_only), (vec![None], true));
    }

    #[test]
    fn notes_are_grouped_once() {
        let dir = TempDir::new("cleanup-groups");
        let service = service(&dir);
        add(&service, "Empty", "  \n\n");
        add(&service, "One", "milk and bread");
        add(&service, "Two", "milk  and bread\r\n");
        add(&service, "Other", "milk and butter");
        let found = scan(&service);
        assert_eq!(titles(&found.empty), ["Empty"]);
        assert_eq!(found.duplicates.len(), 1);
        assert_eq!(found.duplicates[0].len(), 2);
        // All were written today by the test's clock, which lies far before TODAY.
        assert_eq!(titles(&found.old), ["Other"]);
        assert!(!found.cut && !found.cancelled);
    }

    #[test]
    fn what_matters_is_marked() {
        let dir = TempDir::new("cleanup-flags");
        let service = service(&dir);
        let pinned = add(
            &service,
            "Pinned",
            "- [ ] call @2030-02-01\n[[Pinned]] [[Target]]",
        );
        add(&service, "Target", "x");
        let hash = "0123456789abcdef".repeat(2);
        add(&service, "File", &format!("[x.pdf](files/{hash}/x.pdf)"));
        let image = "a3f0".repeat(16);
        add(&service, "Image", &format!("![](assets/{image}.png)"));
        service.set_pinned(&general(), &pinned, true).unwrap();
        let found = scan(&service);
        let row = |title: &str| found.old.iter().find(|row| row.title == title).unwrap();
        assert!(row("Pinned").pinned && row("Pinned").tasks && row("Pinned").reminder);
        assert!(!row("Pinned").linked);
        assert!(row("Target").linked);
        assert!(!row("Target").tasks && !row("Target").files);
        assert!(row("File").files && row("Image").files);
    }

    #[test]
    fn opened_archived_and_snoozed_notes_are_not_old() {
        let dir = TempDir::new("cleanup-old");
        let service = service(&dir);
        let opened = add(&service, "Opened", "a");
        let archived = add(&service, "Archived", "b");
        let snoozed = add(&service, "Snoozed", "c");
        service.note_opened(&general(), &opened, "2029-12-01");
        service.set_archived(&general(), &archived, true).unwrap();
        service
            .set_snooze(
                &general(),
                &snoozed,
                Some(Snooze {
                    until: "2030-05-01".to_owned(),
                    seen: None,
                }),
            )
            .unwrap();
        assert!(scan(&service).old.is_empty());
    }

    #[test]
    fn a_newer_look_or_a_cancel_stops_the_scan() {
        let dir = TempDir::new("cleanup-cancel");
        let service = service(&dir);
        add(&service, "One", "a");
        add(&service, "Two", "b");
        let mut reads = 0;
        let found = service
            .cleanup_scan_stepped(&[general()], TODAY, || {
                reads += 1;
                service.cancel_cleanup();
            })
            .unwrap();
        assert!(found.cancelled && found.old.is_empty());
        assert_eq!(reads, 1);
    }

    #[test]
    fn only_an_unchanged_note_goes_into_the_trash() {
        let dir = TempDir::new("cleanup-delete");
        let service = service(&dir);
        let kept = add(&service, "Kept", "");
        add(&service, "Gone", "");
        let found = scan(&service);
        let file = service.store().note_path(&general(), &kept).unwrap();
        // Written by Hangar meanwhile.
        std::fs::write(&file, "not empty any more").unwrap();
        let targets: Vec<CleanupTarget> = found
            .empty
            .iter()
            .map(|row| CleanupTarget {
                folder: general(),
                id: row.id.clone(),
                version: row.version.clone(),
            })
            .collect();
        let (codes, _) = service.cleanup_delete(&targets);
        let changed = found.empty.iter().position(|row| row.id == kept).unwrap();
        assert_eq!(codes[changed], Some("changed"));
        assert_eq!(codes[1 - changed], None);
        assert_eq!(service.list_notes(&general()).unwrap().len(), 1);
        assert_eq!(service.list_trash(&general()).unwrap().len(), 1);
    }
}
