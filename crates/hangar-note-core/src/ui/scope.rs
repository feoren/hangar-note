//! Which notes the list shows: one of the three levels above the notes ("Private", "Project",
//! "Team") or "All notes" from the sidebar, and which project the "Project" level stands for.
//! Ported from `src/notesScope.ts`.
//!
//! The project is the one Hangar is working in: the folder Hangar Note was opened for
//! (`--folder`, also forwarded to a running instance), else the project shown last
//! (`lastProject` in `settings.json`), else the project with the newest note. Choosing one by hand
//! wins until Hangar names another.

use std::collections::BTreeSet;
use std::path::Path;

use super::titles::{folder_id, same_folder};
use crate::notes::{FolderInfo, NoteFolder};

/// The three levels above the notes, in their order (Ctrl+1 to Ctrl+3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Level {
    Private,
    Project,
    Team,
}

pub const LEVELS: [Level; 3] = [Level::Private, Level::Project, Level::Team];

/// What the list shows. `General` is the "Private" level (the notes of no project), `Project` and
/// `Team` the project's private and team notes, `All` every private note of every project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotesScope {
    All,
    General,
    Project,
    Team,
}

pub fn scope_of_level(level: Level) -> NotesScope {
    match level {
        Level::Private => NotesScope::General,
        Level::Project => NotesScope::Project,
        Level::Team => NotesScope::Team,
    }
}

/// The level a scope belongs to; "All notes" belongs to none.
pub fn level_of(scope: NotesScope) -> Option<Level> {
    match scope {
        NotesScope::General => Some(Level::Private),
        NotesScope::Project => Some(Level::Project),
        NotesScope::Team => Some(Level::Team),
        NotesScope::All => None,
    }
}

/// Where the project of the "Project" level can come from, strongest first.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProjectSources<'a> {
    /// Chosen by hand in this session (the project menu, the sidebar).
    pub chosen: Option<&'a Path>,
    /// The folder Hangar Note was opened for (`--folder`).
    pub opened: Option<&'a Path>,
    /// The project shown last (`settings.json`).
    pub last: Option<&'a Path>,
    pub folders: &'a [FolderInfo],
}

/// The project with the newest note, `None` while no project has notes. On a tie the first one
/// listed wins.
pub fn most_recent_project(folders: &[FolderInfo]) -> Option<&Path> {
    let mut best: Option<&FolderInfo> = None;
    for info in folders {
        if info.path.is_none() || info.note_count == 0 {
            continue;
        }
        let newer =
            best.is_none_or(|best| info.updated_at.unwrap_or(0) > best.updated_at.unwrap_or(0));
        if newer {
            best = Some(info);
        }
    }
    best.and_then(|info| info.path.as_deref())
}

/// The project the "Project" level stands for, `None` while there is none at all.
pub fn active_project(sources: &ProjectSources<'_>) -> Option<NoteFolder> {
    sources
        .chosen
        .or(sources.opened)
        .or(sources.last)
        .or_else(|| most_recent_project(sources.folders))
        .map(NoteFolder::at)
}

/// The level a window starts on before anything was chosen: the project Hangar opened it for;
/// else "Private", unless it is empty while a project has notes (an empty first view would read
/// as an empty app). `private_count` is `None` while the private notes are not counted yet.
pub fn start_scope(
    opened: Option<&Path>,
    private_count: Option<usize>,
    project: Option<&NoteFolder>,
) -> NotesScope {
    if opened.is_some() || (project.is_some() && private_count == Some(0)) {
        NotesScope::Project
    } else {
        NotesScope::General
    }
}

/// Scopes whose notes the list shows. "All": General, every scope with notes and the project.
/// The team level lists none here: team notes are opened through Hangar (ADR 0002).
pub fn scope_folders(
    scope: NotesScope,
    project: Option<&NoteFolder>,
    folders: &[FolderInfo],
) -> Vec<NoteFolder> {
    match scope {
        NotesScope::General => vec![NoteFolder::general()],
        NotesScope::Project => project.cloned().into_iter().collect(),
        NotesScope::Team => Vec::new(),
        NotesScope::All => {
            let mut result = Vec::new();
            let mut seen = BTreeSet::new();
            let mut add = |folder: NoteFolder| {
                if seen.insert(folder_id(&folder)) {
                    result.push(folder);
                }
            };
            add(NoteFolder::general());
            for info in folders.iter().filter(|info| info.note_count > 0) {
                add(NoteFolder {
                    path: info.path.clone(),
                });
            }
            if let Some(project) = project {
                add(project.clone());
            }
            result
        }
    }
}

/// Where a new note goes: the level shown; for "All" the project, else General. `None` where
/// nothing can be written: the team level, and the project level while there is no project.
pub fn new_note_folder(scope: NotesScope, project: Option<&NoteFolder>) -> Option<NoteFolder> {
    match scope {
        NotesScope::General => Some(NoteFolder::general()),
        NotesScope::Project => project.cloned(),
        NotesScope::All => Some(project.cloned().unwrap_or_else(NoteFolder::general)),
        NotesScope::Team => None,
    }
}

/// The scope that shows `folder`'s notes (a note opened from Hangar or a search hit).
pub fn scope_for_folder(folder: &NoteFolder) -> NotesScope {
    if folder.path.is_none() {
        NotesScope::General
    } else {
        NotesScope::Project
    }
}

/// Does the list mix scopes, so each row should name its project?
pub fn mixes_scopes(scope: NotesScope) -> bool {
    scope == NotesScope::All
}

/// Is `folder` the project the "Project" level shows?
pub fn is_project(folder: &NoteFolder, project: Option<&NoteFolder>) -> bool {
    project.is_some_and(|project| folder.path.is_some() && same_folder(folder, project))
}

#[cfg(test)]
mod tests {
    //! The cases of `src/notesScope.test.ts`, one test per `it`, same inputs and expectations.
    //! Scopes compare as `==`, which is the frontend's `sameScope`.
    use std::path::PathBuf;

    use super::*;

    fn shop() -> NoteFolder {
        NoteFolder::at("C:\\p\\shop")
    }
    fn web() -> NoteFolder {
        NoteFolder::at("C:\\p\\web")
    }
    fn general() -> NoteFolder {
        NoteFolder::general()
    }

    fn info(key: &str, path: Option<&str>, count: usize, updated_at: u64) -> FolderInfo {
        FolderInfo {
            folder_key: key.to_owned(),
            path: path.map(PathBuf::from),
            name: path.map(|p| super::super::titles::folder_name(p).to_owned()),
            note_count: count,
            updated_at: Some(updated_at),
        }
    }

    fn folders() -> Vec<FolderInfo> {
        vec![
            info("general", None, 4, 9),
            info(&"a".repeat(32), Some("C:\\p\\web"), 2, 5),
            info(&"b".repeat(32), Some("C:\\p\\old"), 0, 7),
            info(&"c".repeat(32), Some("C:\\p\\shop"), 1, 3),
        ]
    }

    fn path(folder: &NoteFolder) -> Option<&Path> {
        folder.path.as_deref()
    }

    // notesScope.test.ts, "levels": "map to their scopes and back, in the order of the tabs".
    #[test]
    fn levels_map_to_their_scopes_and_back_in_the_order_of_the_tabs() {
        assert_eq!(LEVELS, [Level::Private, Level::Project, Level::Team]);
        for level in LEVELS {
            assert_eq!(level_of(scope_of_level(level)), Some(level));
        }
        assert_eq!(scope_of_level(Level::Private), NotesScope::General);
        assert_eq!(level_of(NotesScope::All), None);
    }

    // "the project of the Project level": "is the folder Hangar opened it for, before the last
    // one and the newest".
    #[test]
    fn project_is_the_opened_folder_before_the_last_one_and_the_newest() {
        let folders = folders();
        let (shop, web) = (shop(), web());
        let sources = ProjectSources {
            opened: path(&shop),
            last: path(&web),
            folders: &folders,
            ..Default::default()
        };
        assert_eq!(active_project(&sources), Some(shop));
    }

    // "is the last one shown without a folder, before the newest".
    #[test]
    fn project_is_the_last_one_shown_without_a_folder_before_the_newest() {
        let folders = folders();
        let shop = shop();
        let sources = ProjectSources {
            last: path(&shop),
            folders: &folders,
            ..Default::default()
        };
        assert_eq!(active_project(&sources), Some(shop));
    }

    // "is the project with the newest note without either, never an empty one or General".
    #[test]
    fn project_is_the_one_with_the_newest_note_never_an_empty_one_or_general() {
        let folders = folders();
        assert_eq!(most_recent_project(&folders), path(&web()));
        let sources = ProjectSources {
            folders: &folders,
            ..Default::default()
        };
        assert_eq!(active_project(&sources), Some(web()));
        assert_eq!(active_project(&ProjectSources::default()), None);
        let no_project_notes: Vec<FolderInfo> = folders
            .into_iter()
            .filter(|info| info.path.is_none() || info.note_count == 0)
            .collect();
        assert_eq!(most_recent_project(&no_project_notes), None);
    }

    // "is the one chosen by hand above all".
    #[test]
    fn project_is_the_one_chosen_by_hand_above_all() {
        let folders = folders();
        let (shop, web) = (shop(), web());
        let sources = ProjectSources {
            chosen: path(&web),
            opened: path(&shop),
            last: path(&shop),
            folders: &folders,
        };
        assert_eq!(active_project(&sources), Some(web));
    }

    // "the level a window starts on": "is the project Hangar opened it for".
    #[test]
    fn start_is_the_project_hangar_opened_it_for() {
        let shop = shop();
        assert_eq!(
            start_scope(path(&shop), Some(4), Some(&shop)),
            NotesScope::Project
        );
    }

    // "is Private, unless Private is empty while a project has notes".
    #[test]
    fn start_is_private_unless_private_is_empty_while_a_project_has_notes() {
        let web = web();
        assert_eq!(start_scope(None, Some(4), Some(&web)), NotesScope::General);
        assert_eq!(start_scope(None, None, Some(&web)), NotesScope::General);
        assert_eq!(start_scope(None, Some(0), Some(&web)), NotesScope::Project);
        assert_eq!(start_scope(None, Some(0), None), NotesScope::General);
    }

    // "notes scope": "lists the right scopes".
    #[test]
    fn lists_the_right_scopes() {
        let folders = folders();
        let (shop, web) = (shop(), web());
        assert_eq!(
            scope_folders(NotesScope::Project, Some(&shop), &folders),
            std::slice::from_ref(&shop)
        );
        assert!(scope_folders(NotesScope::Project, None, &folders).is_empty());
        assert_eq!(
            scope_folders(NotesScope::General, Some(&shop), &folders),
            [general()]
        );
        assert!(scope_folders(NotesScope::Team, Some(&shop), &folders).is_empty());
        assert_eq!(
            scope_folders(NotesScope::All, Some(&shop), &folders),
            [general(), web.clone(), shop.clone()]
        );
        let old = NoteFolder::at("C:\\p\\old");
        assert_eq!(
            scope_folders(NotesScope::All, Some(&old), &folders),
            [general(), web, shop, old.clone()]
        );
    }

    // "puts new notes into the level shown, for All into the project, never into Team".
    #[test]
    fn puts_new_notes_into_the_level_shown_for_all_into_the_project_never_into_team() {
        let shop = shop();
        assert_eq!(
            new_note_folder(NotesScope::General, Some(&shop)),
            Some(general())
        );
        assert_eq!(
            new_note_folder(NotesScope::Project, Some(&shop)),
            Some(shop.clone())
        );
        assert_eq!(new_note_folder(NotesScope::Project, None), None);
        assert_eq!(new_note_folder(NotesScope::Team, Some(&shop)), None);
        assert_eq!(
            new_note_folder(NotesScope::All, Some(&shop)),
            Some(shop.clone())
        );
        assert_eq!(new_note_folder(NotesScope::All, None), Some(general()));
    }

    // "maps a folder to its level and knows the project".
    #[test]
    fn maps_a_folder_to_its_level_and_knows_the_project() {
        let (shop, web) = (shop(), web());
        assert_eq!(scope_for_folder(&general()), NotesScope::General);
        assert_eq!(scope_for_folder(&web), NotesScope::Project);
        assert!(is_project(&NoteFolder::at("c:/p/shop"), Some(&shop)));
        assert!(!is_project(&web, Some(&shop)));
        assert!(!is_project(&general(), Some(&shop)));
        assert!(!is_project(&shop, None));
    }

    // "compares scopes and knows when rows name their project".
    #[test]
    fn compares_scopes_and_knows_when_rows_name_their_project() {
        assert_ne!(NotesScope::All, NotesScope::General);
        assert_eq!(NotesScope::Team, NotesScope::Team);
        assert!(mixes_scopes(NotesScope::All));
        assert!(!mixes_scopes(NotesScope::Project));
    }
}
