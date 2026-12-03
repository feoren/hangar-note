//! The branch a project folder has checked out, read from git's own files without starting a
//! process (ADR 0027): the note of a branch is found by it. A `.git` folder, or a `.git` file of a
//! linked worktree or submodule (`gitdir: <path>`), names the git folder; its `HEAD` names the
//! branch (`ref: refs/heads/<name>`), and its `commondir` (worktrees only) the folder all worktrees
//! of the repository share, whose path is the repository's key, so every worktree of one
//! repository finds the same notes of its branches.
//!
//! The project folder and whatever its `.git` names are untrusted:
//!
//! - **Local only.** The project folder must be an absolute path on a local drive, and a `.git`
//!   file must not lead from there to a network share or a device (`vault::git::gitdir_allowed`):
//!   on Windows each access to `\\host\share` hands the person's credentials to that host. Both
//!   are checked by their text first and then resolved (`vault::git::really_remote`), which finds
//!   a mapped network drive or a junction to a share.
//! - **No borrowed key.** A worktree shares its repository's key only as git lays one out: its git
//!   folder is `<common>/worktrees/<name>` and names this `.git` file back. Any other `.git` file
//!   gives the checkout a key of its own, so a crafted folder never takes over the notes of
//!   another repository. A `.git` at a drive's root counts only for that root itself.
//! - **No link followed.** A `.git` that is a link or junction, a git folder named by a `.git` file
//!   that is one, and a `HEAD`, `commondir` or `.git` file that is not a plain file count as
//!   unreadable (`fsio::open_regular` checks the opened handle). Links further up a path are the
//!   person's own folders and are not judged.
//! - **Small, parsed, never shown.** Each file is read up to [`MAX_FILE_BYTES`] and must be one
//!   line of UTF-8; only a branch name git itself would accept leaves this module
//!   ([`valid_branch`]), and the title made from it drops invisible characters ([`branch_title`]).
//!
//! What a `gitdir:` may name is bounded by these rules, not by a folder: git allows any local
//! folder there (a submodule's git folder lies in the superproject's `.git/modules`, a worktree's in
//! the main repository's `.git/worktrees`, and `git worktree add` may put the worktree anywhere), so
//! a fence around the project would break real repositories. What a crafted `.git` file can make
//! this read is a plain file named `HEAD` or `commondir` of a few bytes in another local folder; the
//! answer is a branch name in this program's own window, nothing leaves the computer.
//!
//! [`checkout`] answers where a folder lies in its repository (the key and the folder holding
//! `.git`) by the same rules without reading `HEAD`; sticky notes shown only with their project
//! compare Hangar's active folder by it (ADR 0028).

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::fsio::{is_link_meta, is_regular_dir, read_capped};
use crate::naming::{is_title_control, without_invisible};
use crate::notes::{normalize_path, validate_title, MAX_TITLE_CHARS};
use crate::vault::git::{gitdir_allowed, is_remote, pointer_text, really_remote};

/// `HEAD`, a `.git` file and `commondir` are read up to this size: each holds one short line, and
/// a branch name stays far below it ([`MAX_BRANCH_BYTES`]).
pub const MAX_FILE_BYTES: usize = 4096;
/// The longest branch name taken, in bytes. A longer one cannot even be a ref file below the
/// 260 characters of a Windows path, and each record in `marks.json` stays small.
pub const MAX_BRANCH_BYTES: usize = 250;

/// What a project folder's git files say about its branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    /// The folder lies in no repository, is gone, or is not on a local drive.
    NoRepository,
    /// The way to `HEAD`, or `HEAD` itself, cannot be read safely: a link, a file too large, not
    /// one line of UTF-8, a `.git` file without `gitdir:`, a branch name git would refuse, or a
    /// format this does not read (the reftable format writes a `HEAD` that names no real branch).
    Unreadable,
    /// The repository's `HEAD` names no branch: a commit (detached) or a ref outside
    /// `refs/heads/`. `repository` is the key of [`repository_key`].
    Detached { repository: String },
    /// `HEAD` names the branch `name`, checked by [`valid_branch`].
    Branch { repository: String, name: String },
}

impl Head {
    /// The repository's key, when the folder lies in one that could be read.
    pub fn repository(&self) -> Option<&str> {
        match self {
            Self::Detached { repository } | Self::Branch { repository, .. } => Some(repository),
            Self::NoRepository | Self::Unreadable => None,
        }
    }
}

/// The branch the project folder `folder` has checked out.
pub fn read_head(folder: &Path) -> Head {
    read_head_within(folder, None)
}

/// [`read_head`] whose walk up the folders stops after `ceiling`: the tests' repositories lie in
/// this checkout, whose own `.git` would answer for every folder without one.
pub(crate) fn read_head_within(folder: &Path, ceiling: Option<&Path>) -> Head {
    let (git_dir, repository) = match locate(folder, ceiling) {
        Located::Nothing => return Head::NoRepository,
        Located::Unreadable => return Head::Unreadable,
        Located::In { git_dir, key, .. } => (git_dir, key),
    };
    let Some(head) = read_line(&git_dir.join("HEAD")) else {
        return Head::Unreadable;
    };
    match parse_head(&head) {
        Parsed::Branch(name) => Head::Branch { repository, name },
        Parsed::Detached => Head::Detached { repository },
        Parsed::Invalid => Head::Unreadable,
    }
}

/// Where a folder lies in a repository (ADR 0028): the repository's key ([`repository_key`], the
/// same for every worktree git confirms) and the folder of its checkout, the one holding `.git`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    pub repository: String,
    pub top: PathBuf,
}

/// The checkout `folder` lies in, by the rules of [`read_head`] but without reading `HEAD`: a
/// detached or reftable repository has a checkout too. `None` outside a repository, for a folder
/// that is gone or not local, and wherever [`read_head`] would answer [`Head::Unreadable`] on the
/// way to the git folder.
pub fn checkout(folder: &Path) -> Option<Checkout> {
    checkout_within(folder, None)
}

/// [`checkout`] whose walk stops after `ceiling` (the tests' repositories lie in this checkout).
pub(crate) fn checkout_within(folder: &Path, ceiling: Option<&Path>) -> Option<Checkout> {
    match locate(folder, ceiling) {
        Located::In { key, top, .. } => Some(Checkout {
            repository: key,
            top,
        }),
        Located::Nothing | Located::Unreadable => None,
    }
}

/// What [`locate`] found for a folder.
enum Located {
    Nothing,
    Unreadable,
    In {
        /// The git folder whose `HEAD` names the branch.
        git_dir: PathBuf,
        /// The repository's key.
        key: String,
        /// The folder that holds `.git`.
        top: PathBuf,
    },
}

/// The git folder, the repository's key and the checkout of `folder`: the part [`read_head`] and
/// [`checkout`] share, with every rule on the folder and the way to its git folder.
fn locate(folder: &Path, ceiling: Option<&Path>) -> Located {
    if !folder.is_absolute()
        || is_remote(folder)
        || !fs::metadata(folder).is_ok_and(|m| m.is_dir())
        || really_remote(folder)
    {
        // A project folder that is gone must not take the branch of a repository above it.
        return Located::Nothing;
    }
    let (git_dir, key, dot_git) = match find_git_dir(folder, ceiling) {
        Found::Nothing => return Located::Nothing,
        Found::Unreadable => return Located::Unreadable,
        Found::Folder(git_dir) => {
            let key = repository_key(&git_dir);
            (git_dir.clone(), key, git_dir)
        }
        Found::Named { dot_git, git_dir } => match worktree_common(&dot_git, &git_dir) {
            Common::Unreadable => return Located::Unreadable,
            Common::Shared(common) => (git_dir, repository_key(&common), dot_git),
            // Not a worktree git itself made for this folder (a submodule, a separate git folder,
            // or a `.git` file naming another repository's): the key is this checkout's own, so
            // no folder takes over the notes of a repository by naming its git folder.
            Common::Own => {
                let key = repository_key(&dot_git);
                (git_dir, key, dot_git)
            }
        },
    };
    // `.git` was found as `<dir>/.git` on the way up, so it always has a parent.
    let Some(top) = dot_git.parent().map(Path::to_path_buf) else {
        return Located::Unreadable;
    };
    Located::In { git_dir, key, top }
}

/// What the walk up from a project folder found.
enum Found {
    Nothing,
    Unreadable,
    /// A `.git` folder.
    Folder(PathBuf),
    /// The git folder a `.git` file names.
    Named {
        dot_git: PathBuf,
        git_dir: PathBuf,
    },
}

/// The git folder of the repository that contains `folder`: the first `.git` on the way up, a
/// folder itself or the folder a `.git` file names. A `.git` at the root of a drive counts only
/// for a project folder that is that root: any local account may create `C:\.git`, and git itself
/// asks for the folder's owner there (`safe.directory`), which a read of files cannot.
fn find_git_dir(folder: &Path, ceiling: Option<&Path>) -> Found {
    for dir in folder.ancestors() {
        if !may_hold_repository(dir, folder) {
            break;
        }
        let dot_git = dir.join(".git");
        match fs::symlink_metadata(&dot_git) {
            Ok(meta) if is_link_meta(&meta) => return Found::Unreadable,
            Ok(meta) if meta.is_dir() => return Found::Folder(dot_git),
            Ok(meta) if meta.is_file() => return named_git_dir(folder, dir, dot_git),
            // A device or pipe named `.git`.
            Ok(_) => return Found::Unreadable,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            // Git would stop at a `.git` it cannot look at as well, rather than take a repository
            // further up.
            Err(_) => return Found::Unreadable,
        }
        if ceiling == Some(dir) {
            break;
        }
    }
    Found::Nothing
}

/// Whether a `.git` in `dir` may name the repository of `folder`: not at a drive's root (or the
/// file system's), unless the project folder is that root itself.
fn may_hold_repository(dir: &Path, folder: &Path) -> bool {
    dir.parent().is_some() || dir == folder
}

/// The git folder a `.git` file in `dir` names; relative to `dir`, as git takes it. It must be an
/// absolute path once joined (`C:foo`, relative to a drive's current folder, is refused), local by
/// its text and once resolved, and a plain folder.
fn named_git_dir(folder: &Path, dir: &Path, dot_git: PathBuf) -> Found {
    let Some(text) = read_line(&dot_git) else {
        return Found::Unreadable;
    };
    let Some(target) = text
        .strip_prefix("gitdir:")
        .map(str::trim)
        .filter(|target| !target.is_empty())
    else {
        return Found::Unreadable;
    };
    let git_dir = lexical(&dir.join(target));
    // Compared by text before anything there is touched.
    if !git_dir.is_absolute()
        || !gitdir_allowed(folder, &git_dir)
        || !is_regular_dir(&git_dir)
        || really_remote(&git_dir)
    {
        return Found::Unreadable;
    }
    Found::Named { dot_git, git_dir }
}

/// Which repository the git folder a `.git` file names belongs to.
enum Common {
    /// A linked worktree of the repository whose git folder this is.
    Shared(PathBuf),
    /// No worktree git made for this `.git` file: the checkout counts as its own repository.
    Own,
    /// `commondir` is there but cannot be read safely.
    Unreadable,
}

/// The folder every worktree of a repository shares, for the git folder `git_dir` that the `.git`
/// file `dot_git` names. Taken only as git lays out a linked worktree: `commondir` (one line,
/// relative to the git folder as git writes `../..`) names `<common>`, `git_dir` is
/// `<common>/worktrees/<name>`, and its `gitdir` file names this very `.git` file back. Anything
/// else is [`Common::Own`]. Only paths are compared; nothing in `<common>` is read. A `.git`
/// folder is always its own common folder: git never writes `commondir` into one.
fn worktree_common(dot_git: &Path, git_dir: &Path) -> Common {
    let path = git_dir.join("commondir");
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Common::Own,
        Err(_) => return Common::Unreadable,
        Ok(_) => {}
    }
    let Some(text) = read_line(&path) else {
        return Common::Unreadable;
    };
    let text = text.trim();
    if text.is_empty() {
        return Common::Unreadable;
    }
    let common = lexical(&git_dir.join(text));
    let in_worktrees = git_dir.file_name().is_some()
        && git_dir.parent().is_some_and(|parent| {
            normalize_path(parent) == normalize_path(&common.join("worktrees"))
        });
    if !in_worktrees {
        return Common::Own;
    }
    let Some(back) = read_line(&git_dir.join("gitdir")) else {
        return Common::Own;
    };
    let back = lexical(&git_dir.join(back.trim()));
    if normalize_path(&back) == normalize_path(dot_git) {
        Common::Shared(common)
    } else {
        Common::Own
    }
}

/// The key of a repository: 32 hex digits of SHA-256 over the path of its common git folder in
/// comparison form (`notes::normalize_path`, as a scope key is made), so no path appears in
/// `marks.json` and every worktree of the repository gives the same key.
pub fn repository_key(common: &Path) -> String {
    let digest = Sha256::digest(normalize_path(common).as_bytes());
    digest.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// Whether `key` has the form of [`repository_key`]'s answer.
pub fn is_repository_key(key: &str) -> bool {
    key.len() == 32 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// One line of a plain file of at most [`MAX_FILE_BYTES`], as git reads its pointer files: line
/// breaks at the end dropped, none inside, UTF-8.
fn read_line(path: &Path) -> Option<String> {
    let bytes = read_capped(path, MAX_FILE_BYTES).ok()??;
    pointer_text(&bytes)
}

/// `..` and `.` resolved by the text alone, as git resolves the paths of its pointer files; no
/// link on the way is followed for it.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// What a `HEAD` line says.
#[derive(Debug, PartialEq, Eq)]
enum Parsed {
    Branch(String),
    Detached,
    Invalid,
}

fn parse_head(line: &str) -> Parsed {
    if let Some(target) = line.strip_prefix("ref:") {
        let target = target.trim_matches([' ', '\t']);
        return match target.strip_prefix("refs/heads/") {
            Some(name) if valid_branch(name) => Parsed::Branch(name.to_owned()),
            Some(_) => Parsed::Invalid,
            // A tag or a remote's branch: git calls that a detached state too.
            None if target.starts_with("refs/") && !target.contains(['\0', '\\']) => {
                Parsed::Detached
            }
            None => Parsed::Invalid,
        };
    }
    // An object name of SHA-1 (40) or SHA-256 (64) hex digits.
    let hex = line.trim_end_matches([' ', '\t']);
    if matches!(hex.len(), 40 | 64) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Parsed::Detached
    } else {
        Parsed::Invalid
    }
}

/// A branch name as `git check-ref-format --branch` accepts one, within [`MAX_BRANCH_BYTES`]: no
/// control characters (nor the line and paragraph separators), no space or `~ ^ : ? * [ \`, no
/// `..` or `@{`, not `@`, not starting with `-`, not ending with `.`, and parts between `/` that
/// are not empty, do not start with `.` and do not end with `.lock`. A name past these rules never
/// came from git, and is not taken.
pub fn valid_branch(name: &str) -> bool {
    if name.is_empty()
        || name.len() > MAX_BRANCH_BYTES
        || name == "@"
        || name.starts_with('-')
        || name.ends_with('.')
        || name.contains("..")
        || name.contains("@{")
    {
        return false;
    }
    if name
        .chars()
        .any(|c| is_title_control(c) || matches!(c, ' ' | '~' | '^' | ':' | '?' | '*' | '[' | '\\'))
    {
        return false;
    }
    name.split('/')
        .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
}

/// The title of a branch's note: the branch name as it is (`feature/login`), its invisible
/// characters dropped (`notes::validate_title`), cut to the longest title with an ellipsis. No word
/// around it: a title in no language is found again whichever language made it, and is the title
/// a person gives such a note by hand. `None` when nothing visible is left. The file name follows
/// the title's own rule (`notes::file_stem`: `/` becomes `_`, at most 80 characters).
pub fn branch_title(name: &str) -> Option<String> {
    let visible = without_invisible(name);
    let chars: Vec<char> = visible.trim().chars().collect();
    let title: String = if chars.len() > MAX_TITLE_CHARS {
        chars[..MAX_TITLE_CHARS - 1]
            .iter()
            .chain(std::iter::once(&'…'))
            .collect()
    } else {
        chars.into_iter().collect()
    };
    validate_title(&title).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{make_dir_link, make_file_link, TempDir};
    use crate::vault::git::is_remote_real;

    fn write(path: &Path, text: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// A repository as git lays it out: `.git/HEAD` and the folders git makes.
    fn repository(at: &Path, head: &str) -> PathBuf {
        let git = at.join(".git");
        write(&git.join("HEAD"), head.as_bytes());
        fs::create_dir_all(git.join("refs/heads")).unwrap();
        fs::create_dir_all(git.join("objects")).unwrap();
        git
    }

    fn head(folder: &Path, ceiling: &Path) -> Head {
        read_head_within(folder, Some(ceiling))
    }

    fn branch(name: &str, repository: &str) -> Head {
        Head::Branch {
            repository: repository.to_owned(),
            name: name.to_owned(),
        }
    }

    #[test]
    fn a_repository_names_its_branch_from_any_folder_inside() {
        let tmp = TempDir::new("branch-plain");
        let repo = tmp.path().join("repo with space");
        let git = repository(&repo, "ref: refs/heads/main\n");
        fs::create_dir_all(repo.join("src/deep")).unwrap();
        let key = repository_key(&git);
        assert_eq!(head(&repo, tmp.path()), branch("main", &key));
        assert_eq!(
            head(&repo.join("src/deep"), tmp.path()),
            branch("main", &key)
        );
        // Git's own spellings: CRLF, a tab after `ref:`, a branch with slashes.
        write(&git.join("HEAD"), b"ref:\trefs/heads/feature/login\r\n");
        assert_eq!(head(&repo, tmp.path()), branch("feature/login", &key));
    }

    #[test]
    fn worktrees_of_one_repository_share_its_key_and_submodules_have_their_own() {
        let tmp = TempDir::new("branch-worktrees");
        let main = tmp.path().join("main");
        let git = repository(&main, "ref: refs/heads/main\n");
        let key = repository_key(&git);

        // A linked worktree with relative paths, as `git worktree add --relative-paths` writes
        // them: the git folder names the worktree's `.git` file back.
        let linked = git.join("worktrees/feature");
        write(
            &linked.join("HEAD"),
            b"ref: refs/heads/hangar/feature-1a2b3c\n",
        );
        write(&linked.join("commondir"), b"../..\n");
        write(&linked.join("gitdir"), b"../../../../wt-relative/.git\n");
        let relative = tmp.path().join("wt-relative");
        write(
            &relative.join(".git"),
            b"gitdir: ../main/.git/worktrees/feature\n",
        );
        assert_eq!(
            head(&relative, tmp.path()),
            branch("hangar/feature-1a2b3c", &key)
        );

        // And one with absolute paths in git's forward slashes, as git writes by default,
        // detached at a commit.
        let detached = git.join("worktrees/detached");
        write(
            &detached.join("HEAD"),
            b"0123456789abcdef0123456789abcdef01234567\n",
        );
        write(&detached.join("commondir"), b"../..\n");
        let absolute = tmp.path().join("wt-absolute");
        let back = absolute
            .join(".git")
            .display()
            .to_string()
            .replace('\\', "/");
        write(&detached.join("gitdir"), format!("{back}\n").as_bytes());
        write(
            &absolute.join(".git"),
            format!("gitdir: {}\n", detached.display()).as_bytes(),
        );
        assert_eq!(
            head(&absolute, tmp.path()),
            Head::Detached {
                repository: key.clone()
            }
        );

        // A submodule: its git folder in the superproject's, without `commondir`. It is a
        // repository of its own, keyed by its checkout.
        let modules = git.join("modules/lib");
        write(&modules.join("HEAD"), b"ref: refs/heads/trunk\n");
        let sub = main.join("lib");
        write(&sub.join(".git"), b"gitdir: ../.git/modules/lib\n");
        let found = head(&sub, tmp.path());
        assert_eq!(found, branch("trunk", &repository_key(&sub.join(".git"))));
        assert_ne!(found.repository(), Some(key.as_str()));
        assert_eq!(head(&sub, tmp.path()), found);
    }

    /// ADR 0028: the checkout of a folder is the folder holding `.git`, with the repository's key
    /// of `read_head`; a detached or reftable `HEAD` still has one, a link on the way none.
    #[test]
    fn a_checkout_names_its_top_and_the_repository_s_key() {
        let tmp = TempDir::new("branch-checkout");
        let main = tmp.path().join("main");
        let git = repository(&main, "ref: refs/heads/.invalid\n");
        let key = repository_key(&git);
        fs::create_dir_all(main.join("src/deep")).unwrap();
        let expected = Checkout {
            repository: key.clone(),
            top: main.clone(),
        };
        assert_eq!(
            checkout_within(&main, Some(tmp.path())),
            Some(expected.clone())
        );
        assert_eq!(
            checkout_within(&main.join("src/deep"), Some(tmp.path())),
            Some(expected)
        );
        assert_eq!(head(&main, tmp.path()), Head::Unreadable);

        let linked = git.join("worktrees/feature");
        write(
            &linked.join("HEAD"),
            b"0123456789abcdef0123456789abcdef01234567\n",
        );
        write(&linked.join("commondir"), b"../..\n");
        write(&linked.join("gitdir"), b"../../../../wt/.git\n");
        let worktree = tmp.path().join("wt");
        write(
            &worktree.join(".git"),
            b"gitdir: ../main/.git/worktrees/feature\n",
        );
        fs::create_dir_all(worktree.join("src")).unwrap();
        assert_eq!(
            checkout_within(&worktree.join("src"), Some(tmp.path())),
            Some(Checkout {
                repository: key,
                top: worktree.clone(),
            })
        );

        let plain = tmp.path().join("plain");
        fs::create_dir_all(&plain).unwrap();
        assert_eq!(checkout_within(&plain, Some(tmp.path())), None);
        assert_eq!(checkout(Path::new("relative/folder")), None);
        write(&worktree.join(".git"), b"no pointer\n");
        assert_eq!(checkout_within(&worktree, Some(tmp.path())), None);
    }

    /// Security review N4 of ADR 0027: a crafted folder cannot take another repository's key, by
    /// naming its git folder, one of its worktrees' git folders, or a `commondir` of its own.
    #[test]
    fn a_crafted_folder_never_takes_another_repository_s_key() {
        let tmp = TempDir::new("branch-borrowed");
        let main = tmp.path().join("main");
        let git = repository(&main, "ref: refs/heads/main\n");
        let key = repository_key(&git);
        let worktree = git.join("worktrees/feature");
        write(&worktree.join("HEAD"), b"ref: refs/heads/feature\n");
        write(&worktree.join("commondir"), b"../..\n");
        write(&worktree.join("gitdir"), b"../../../../real-wt/.git\n");
        let real = tmp.path().join("real-wt");
        write(
            &real.join(".git"),
            b"gitdir: ../main/.git/worktrees/feature\n",
        );
        assert_eq!(head(&real, tmp.path()), branch("feature", &key));

        let crafted = tmp.path().join("crafted");
        let dot_git = crafted.join(".git");
        let own = repository_key(&dot_git);
        // The repository's own git folder, named by a `.git` file.
        write(&dot_git, b"gitdir: ../main/.git\n");
        assert_eq!(head(&crafted, tmp.path()), branch("main", &own));
        // A real worktree's git folder, whose `gitdir` names another checkout.
        write(&dot_git, b"gitdir: ../main/.git/worktrees/feature\n");
        assert_eq!(head(&crafted, tmp.path()), branch("feature", &own));
        // A git folder of its own whose `commondir` names the repository.
        let fake = crafted.join("fake");
        write(&fake.join("HEAD"), b"ref: refs/heads/main\n");
        write(&fake.join("commondir"), b"../../main/.git\n");
        write(&fake.join("gitdir"), b"../.git\n");
        write(&dot_git, b"gitdir: fake\n");
        assert_eq!(head(&crafted, tmp.path()), branch("main", &own));
        // A `.git` folder with a `commondir`, which git never writes there.
        fs::remove_file(&dot_git).unwrap();
        let folder_git = repository(&crafted, "ref: refs/heads/main\n");
        write(&folder_git.join("commondir"), b"../../main/.git\n");
        assert_eq!(
            head(&crafted, tmp.path()),
            branch("main", &repository_key(&folder_git))
        );
    }

    #[test]
    fn a_git_folder_at_a_drive_s_root_counts_only_for_that_root() {
        let root = if cfg!(windows) {
            Path::new(r"C:\")
        } else {
            Path::new("/")
        };
        let project = root.join("projects").join("atlas");
        assert!(!may_hold_repository(root, &project));
        assert!(may_hold_repository(root, root));
        assert!(may_hold_repository(&root.join("projects"), &project));
    }

    #[test]
    fn heads_without_a_branch_offer_none() {
        let tmp = TempDir::new("branch-detached");
        let repo = tmp.path().join("repo");
        let git = repository(&repo, "");
        let key = repository_key(&git);
        let detached = Head::Detached {
            repository: key.clone(),
        };
        for line in [
            "0123456789abcdef0123456789abcdef01234567\n".to_owned(),
            format!("{}\n", "a".repeat(64)),
            "ref: refs/tags/v1.0\n".to_owned(),
            "ref: refs/remotes/origin/main\n".to_owned(),
        ] {
            write(&git.join("HEAD"), line.as_bytes());
            assert_eq!(head(&repo, tmp.path()), detached, "{line}");
        }
        for line in [
            // The reftable format keeps HEAD in its own tables and writes this one for old gits.
            "ref: refs/heads/.invalid\n",
            "ref: refs/heads/\n",
            "ref: refs/heads/a..b\n",
            "ref: refs/heads/x.lock\n",
            "ref: HEAD\n",
            "0123456\n",
            "",
            "ref: refs/heads/main\nref: refs/heads/other\n",
        ] {
            write(&git.join("HEAD"), line.as_bytes());
            assert_eq!(head(&repo, tmp.path()), Head::Unreadable, "{line:?}");
        }
        write(&git.join("HEAD"), b"ref: refs/heads/\xff\xfe\n");
        assert_eq!(head(&repo, tmp.path()), Head::Unreadable);
        // Larger than any HEAD git writes: refused unread, never cut.
        let mut large = b"ref: refs/heads/".to_vec();
        large.extend(std::iter::repeat_n(b'a', MAX_FILE_BYTES));
        write(&git.join("HEAD"), &large);
        assert_eq!(head(&repo, tmp.path()), Head::Unreadable);
        fs::remove_file(git.join("HEAD")).unwrap();
        assert_eq!(head(&repo, tmp.path()), Head::Unreadable);
    }

    #[test]
    fn folders_outside_a_repository_or_not_local_have_none() {
        let tmp = TempDir::new("branch-none");
        let plain = tmp.path().join("plain");
        fs::create_dir_all(&plain).unwrap();
        assert_eq!(head(&plain, tmp.path()), Head::NoRepository);
        // A project folder that is gone does not take the branch of a repository above it.
        let repo = tmp.path().join("repo");
        repository(&repo, "ref: refs/heads/main\n");
        assert_eq!(head(&repo.join("gone"), tmp.path()), Head::NoRepository);
        assert_eq!(read_head(Path::new("relative/folder")), Head::NoRepository);
        if cfg!(windows) {
            assert_eq!(
                read_head(Path::new(r"\\server\share\project")),
                Head::NoRepository
            );
            assert_eq!(
                read_head(Path::new(r"\\.\pipe\project")),
                Head::NoRepository
            );
        }
    }

    #[test]
    fn git_files_that_lead_astray_are_unreadable() {
        let tmp = TempDir::new("branch-astray");
        let project = tmp.path().join("project");
        fs::create_dir_all(&project).unwrap();
        let dot_git = project.join(".git");
        let cases: Vec<Vec<u8>> = vec![
            b"not a pointer\n".to_vec(),
            b"gitdir:\n".to_vec(),
            b"gitdir: ../missing\n".to_vec(),
            b"gitdir: ../a\ngitdir: ../b\n".to_vec(),
            vec![b'a'; MAX_FILE_BYTES + 1],
        ];
        for case in &cases {
            write(&dot_git, case);
            assert_eq!(head(&project, tmp.path()), Head::Unreadable);
        }
        if cfg!(windows) {
            // A local project must not lead to a share: the path alone refuses it.
            write(&dot_git, br"gitdir: \\server\share\repo\.git");
            assert_eq!(head(&project, tmp.path()), Head::Unreadable);
            write(&dot_git, br"gitdir: \\.\pipe\x");
            assert_eq!(head(&project, tmp.path()), Head::Unreadable);
            // Relative to a drive's current folder: no absolute path, refused before any read.
            write(&dot_git, b"gitdir: C:other\\.git");
            assert_eq!(head(&project, tmp.path()), Head::Unreadable);
            // Resolved paths on a share or device count as remote, local ones do not.
            assert!(is_remote_real(Path::new(r"\\?\UNC\server\share\repo")));
            assert!(!is_remote_real(Path::new(r"\\?\C:\repo")));
        }
        assert!(!really_remote(tmp.path()));
        // A worktree's `commondir` that is not one line.
        let other = tmp.path().join("other");
        let git = repository(&other, "ref: refs/heads/main\n");
        let worktree = git.join("worktrees/w");
        write(&worktree.join("HEAD"), b"ref: refs/heads/w\n");
        write(&worktree.join("commondir"), b"../a\n../b\n");
        write(&dot_git, b"gitdir: ../other/.git/worktrees/w\n");
        assert_eq!(head(&project, tmp.path()), Head::Unreadable);
    }

    #[test]
    fn links_on_the_way_are_never_followed() {
        let tmp = TempDir::new("branch-links");
        let real = tmp.path().join("real");
        let git = repository(&real, "ref: refs/heads/main\n");

        // `.git` itself a junction to a real git folder.
        let linked = tmp.path().join("linked");
        fs::create_dir_all(&linked).unwrap();
        if make_dir_link(&git, &linked.join(".git")) {
            assert_eq!(head(&linked, tmp.path()), Head::Unreadable);
        }

        // A `.git` file naming a junction to a git folder.
        let pointing = tmp.path().join("pointing");
        fs::create_dir_all(&pointing).unwrap();
        let junction = tmp.path().join("junction");
        if make_dir_link(&git, &junction) {
            write(&pointing.join(".git"), b"gitdir: ../junction\n");
            assert_eq!(head(&pointing, tmp.path()), Head::Unreadable);
        }

        // HEAD a link to a file elsewhere (where the platform lets a test make one).
        let elsewhere = tmp.path().join("elsewhere.txt");
        write(&elsewhere, b"ref: refs/heads/secret\n");
        let target = tmp.path().join("target");
        let target_git = target.join(".git");
        fs::create_dir_all(&target_git).unwrap();
        if make_file_link(&elsewhere, &target_git.join("HEAD")) {
            assert_eq!(head(&target, tmp.path()), Head::Unreadable);
        }
    }

    #[test]
    fn branch_names_follow_git_s_rules() {
        for good in [
            "main",
            "feature/login",
            "hangar/feature-1a2b3c",
            "fix_42",
            "ümlaut/äöü",
            "版本/修复",
            "v1.2",
            "a@b",
        ] {
            assert!(valid_branch(good), "{good}");
        }
        let long = "a".repeat(MAX_BRANCH_BYTES + 1);
        for bad in [
            "",
            "@",
            "-x",
            "x.",
            "a..b",
            "a@{1}",
            "a b",
            "a~1",
            "a^",
            "a:b",
            "a?",
            "a*",
            "a[",
            "a\\b",
            "a\tb",
            "a\u{7f}",
            "a\u{85}b",
            "a\u{2028}b",
            "/a",
            "a/",
            "a//b",
            ".a",
            "a/.b",
            "a.lock",
            "a.lock/b",
            &long,
        ] {
            assert!(!valid_branch(bad), "{bad:?}");
        }
        assert!(valid_branch(&"a".repeat(MAX_BRANCH_BYTES)));
    }

    #[test]
    fn titles_are_the_branch_cleaned_and_cut() {
        assert_eq!(
            branch_title("feature/login").as_deref(),
            Some("feature/login")
        );
        // Direction overrides could make the title read as another; they go.
        assert_eq!(
            branch_title("fix/\u{202E}gnp.exe").as_deref(),
            Some("fix/gnp.exe")
        );
        assert_eq!(branch_title("\u{200B}"), None);
        let long = "b".repeat(MAX_BRANCH_BYTES);
        let title = branch_title(&long).unwrap();
        assert_eq!(title.chars().count(), MAX_TITLE_CHARS);
        assert!(title.ends_with('…'));
        // The file name follows the title's own rule: no slash, at most 80 characters.
        let stem = crate::notes::file_stem(&branch_title("feature/login").unwrap());
        assert_eq!(stem, "feature_login");
        assert!(crate::notes::file_stem(&title).chars().count() <= 80);
    }

    #[test]
    fn repository_keys_are_paths_in_comparison_form() {
        let key = repository_key(Path::new("/repo/.git"));
        assert!(is_repository_key(&key));
        assert!(!is_repository_key("general"));
        assert!(!is_repository_key(&key.to_uppercase()));
        assert_eq!(
            lexical(Path::new("/r/.git/worktrees/x/../..")),
            PathBuf::from("/r/.git")
        );
    }
}
