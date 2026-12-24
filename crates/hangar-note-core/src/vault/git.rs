//! Git for the shared project notes (ADR 0021), with Hangar's hardening (Hangar's
//! `src-tauri/src/git.rs`): `git` from PATH as an argv array, never through a shell; no repository
//! hooks (`core.hooksPath` below a regular file, every hook event switched off by name), no
//! fsmonitor, no optional locks, no lazy fetch, no transport at all, no pager or prompt; every
//! clean, smudge and process filter the repository configures is neutralized; inherited `GIT_*`
//! variables are removed; a call that runs longer than [`TIMEOUT`] is killed. Output is parsed,
//! never shown: errors carry git's exit code only, never its message, which can quote paths.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read as _};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, Instant};

use super::proctree::Tree;

/// The longest a git call may run (Hangar's `git::TIMEOUT`).
#[cfg(not(test))]
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// Unit tests start hundreds of git processes side by side, often several test runs at once; on
/// a loaded machine a single quick call then waits far beyond Hangar's 10 s for the CPU and the
/// virus scanner, and fails a test that is not about time at all. The tests of the timeout itself
/// pass their own deadline to [`execute`].
#[cfg(test)]
pub const TIMEOUT: Duration = Duration::from_secs(60);
/// Status lists and config listings are read up to this size.
pub const MAX_LIST_BYTES: usize = 4 * 1024 * 1024;
/// stderr is read and dropped; only this much is kept, for nothing but draining the pipe.
const MAX_STDERR_BYTES: usize = 64 * 1024;
/// A repository with more filter drivers or named hooks is refused rather than run with some
/// still active.
const MAX_FILTER_DRIVERS: usize = 64;
/// `.git` files and `commondir` are read up to this size (git reads a `.git` file up to 1 MiB).
const MAX_POINTER_BYTES: usize = 1 << 20;
/// Inherited variables that git reads all start with this prefix.
const GIT_ENV_PREFIX: &str = "GIT_";

/// Every hook event git knows (githooks(5) of git 2.56, as Hangar's list).
const HOOK_EVENTS: [&str; 24] = [
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-commit",
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-rebase",
    "post-checkout",
    "post-merge",
    "pre-push",
    "pre-receive",
    "update",
    "proc-receive",
    "post-receive",
    "post-update",
    "reference-transaction",
    "push-to-checkout",
    "pre-auto-gc",
    "post-rewrite",
    "sendemail-validate",
    "fsmonitor-watchman",
    "post-index-change",
];

/// Config keys that name a program git would run for a file or an event.
const OVERRIDE_KEYS: &str = r"^(filter\..*\.(clean|smudge|process)|hook\..*\.command)$";

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("git was not found on PATH")]
    NotFound,
    #[error("git could not be started ({})", crate::fsio::log_cause(.0))]
    Spawn(#[source] io::Error),
    #[error("git did not finish in time")]
    Timeout,
    /// git ended with an error; its message is not kept (it can quote paths).
    #[error("git ended with exit code {0:?}")]
    Failed(Option<i32>),
    #[error("the repository's git folder lies on a network share or device")]
    RemoteGitDir,
    #[error("the repository moves its work tree to another folder")]
    ForeignWorkTree,
    #[error("the repository configures filters or hooks that cannot be switched off safely")]
    UnsafeFilters,
}

/// Result of one git call. `truncated`: stdout exceeded the limit and git was stopped there.
#[derive(Debug)]
pub struct Output {
    pub success: bool,
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub truncated: bool,
}

impl Output {
    /// Finished cleanly, or stopped at the output limit (what was read up to it is valid).
    pub fn usable(&self) -> bool {
        self.success || self.truncated
    }

    pub fn failure(&self) -> GitError {
        GitError::Failed(self.code)
    }
}

/// The environment git inherits: first what the AppImage or this window's backend setting put into
/// it is taken out (`scrub`, [`crate::linux_session::scrub_child`]), then every `GIT_*` variable
/// among `names` is removed. In this order, because the scrub may set a variable it shortened,
/// `GIT_EXEC_PATH` for one, and that would undo the removal.
pub(super) fn environment_for_git(
    command: &mut Command,
    names: impl IntoIterator<Item = OsString>,
    scrub: impl FnOnce(&mut Command),
) {
    scrub(command);
    for name in names {
        if is_git_variable(&name) {
            command.env_remove(&name);
        }
    }
}

/// The `git` program found on PATH.
#[derive(Debug, Clone)]
pub struct Git {
    program: PathBuf,
}

impl Git {
    /// Searches PATH itself: `Command` would also look in the current folder and next to the
    /// app's own executable on Windows. Only absolute PATH entries count, and on Windows only
    /// `git.exe`: a `git.cmd` or `git.bat` would run through `cmd.exe`, whose argument quoting is
    /// not an argv array.
    pub fn locate() -> Result<Self, GitError> {
        let path = std::env::var_os("PATH").ok_or(GitError::NotFound)?;
        let name = if cfg!(windows) { "git.exe" } else { "git" };
        std::env::split_paths(&path)
            .filter(|dir| dir.is_absolute() && !is_remote(dir))
            .map(|dir| dir.join(name))
            .find(|candidate| fs::metadata(candidate).is_ok_and(|meta| meta.is_file()))
            .map(|program| Self { program })
            .ok_or(GitError::NotFound)
    }

    /// The process for one call: the hardening of the module documentation.
    fn command(&self, cwd: &Path, args: &[&OsStr]) -> Command {
        let mut command = Command::new(&self.program);
        command
            .arg("--no-pager")
            .args(["-c", "core.fsmonitor=false"])
            .args(["-c", "core.quotepath=false"])
            .args(["-c", "color.ui=false"])
            .args(["-c", "submodule.recurse=false"]);
        // A hook path below a regular file (git itself) can never exist, so git finds no hook.
        let mut hooks = OsString::from("core.hooksPath=");
        hooks.push(self.program.as_os_str());
        command.arg("-c").arg(hooks);
        // Hooks named in the config (git 2.54 and later) are not found through the hooks folder.
        for event in HOOK_EVENTS {
            command.arg("-c").arg(format!("hook.{event}.enabled=false"));
        }
        command
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        environment_for_git(
            &mut command,
            std::env::vars_os().map(|(name, _)| name),
            crate::linux_session::scrub_child,
        );
        command
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_PAGER", "cat")
            .env("PAGER", "cat")
            // All calls are local: a partial clone must never fetch a missing object and run
            // what the repository's config names for that. The list names no real protocol.
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "none");
        // On Windows the window flag and the Job Object are set where it starts
        // (`proctree::Tree::spawn`).
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            // Its own process group, so a timeout ends git and whatever it started.
            command.process_group(0);
        }
        command
    }

    /// Runs git in `cwd`. stdout is kept up to `limit` bytes; beyond that git is stopped and
    /// `truncated` set. After `deadline` git is killed and the call fails with
    /// [`GitError::Timeout`].
    pub fn run<I, S>(
        &self,
        cwd: &Path,
        args: I,
        deadline: Instant,
        limit: usize,
    ) -> Result<Output, GitError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let owned: Vec<S> = args.into_iter().collect();
        let args: Vec<&OsStr> = owned.iter().map(AsRef::as_ref).collect();
        #[cfg(test)]
        RAN.with(|ran| {
            let line: Vec<String> = args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            ran.borrow_mut().push(line.join(" "));
        });
        execute(self.command(cwd, &args), deadline, limit)
    }

    /// The argv of a call, for the tests of the hardening.
    #[cfg(test)]
    pub(crate) fn test_command(&self, cwd: &Path, args: &[&str]) -> Command {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        self.command(cwd, &args)
    }
}

#[cfg(test)]
thread_local! {
    /// The arguments of every call this thread made through [`Git::run`], for the tests that
    /// count which git calls a read makes (the Team level's overview, ADR 0022).
    static RAN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The git calls this thread made since the last call of this function, emptied.
#[cfg(test)]
pub(crate) fn take_ran() -> Vec<String> {
    RAN.with(|ran| std::mem::take(&mut *ran.borrow_mut()))
}

/// `GIT_*` in any case (Windows variable names ignore case).
pub fn is_git_variable(name: &OsStr) -> bool {
    name.as_encoded_bytes()
        .get(..GIT_ENV_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(GIT_ENV_PREFIX.as_bytes()))
}

/// Reads a stream on a thread of its own; both streams must be read at the same time, or a child
/// writing into a full pipe blocks. With `stop` it reads one byte past `keep` and stops, so the
/// caller can tell the limit was exceeded; without, it reads on to the end and drops the rest.
fn drain(
    stream: impl io::Read + Send + 'static,
    index: usize,
    keep: usize,
    stop: bool,
    tx: Sender<(usize, Vec<u8>)>,
) -> bool {
    thread::Builder::new()
        .name(format!("vault-git-read-{index}"))
        .spawn(move || {
            let mut data = Vec::new();
            let mut stream = stream;
            let first = u64::try_from(keep.saturating_add(1)).unwrap_or(u64::MAX);
            let _ = (&mut stream).take(first).read_to_end(&mut data);
            if !stop {
                data.truncate(keep);
                let _ = io::copy(&mut stream, &mut io::sink());
            }
            let _ = tx.send((index, data));
        })
        .is_ok()
}

fn wait_until(child: &mut Child, deadline: Instant) -> Option<ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            _ => return None,
        }
    }
}

/// git prints forward slashes on Windows; the rest of the app uses native paths.
pub fn native_path(text: &str) -> PathBuf {
    let text = text.trim_end_matches(['\r', '\n']);
    if cfg!(windows) {
        PathBuf::from(text.replace('/', "\\"))
    } else {
        PathBuf::from(text)
    }
}

/// The prefix of a path that does not name a local drive (UNC share, `\\?\UNC\`, `\\.\` device,
/// other `\\?\` namespaces), as text for comparison; `None` for local paths (Hangar's rule).
fn remote_prefix(path: &Path) -> Option<String> {
    use std::path::Prefix;
    match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(_) | Prefix::VerbatimDisk(_) => None,
            Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => Some(format!(
                "unc:{}\\{}",
                server.to_string_lossy(),
                share.to_string_lossy()
            )),
            Prefix::DeviceNS(name) => Some(format!("device:{}", name.to_string_lossy())),
            Prefix::Verbatim(name) => Some(format!("verbatim:{}", name.to_string_lossy())),
        },
        _ => None,
    }
}

/// The path names a network share or a device rather than a local drive.
pub fn is_remote(path: &Path) -> bool {
    remote_prefix(path).is_some()
}

/// Whether `git_dir` may be used for a folder below `start`: a local folder must never lead to a
/// share or a device, where Windows would hand the person's credentials to another host.
pub fn gitdir_allowed(start: &Path, git_dir: &Path) -> bool {
    match (remote_prefix(start), remote_prefix(git_dir)) {
        (_, None) => true,
        (Some(start), Some(target)) => start.eq_ignore_ascii_case(&target),
        (None, Some(_)) => false,
    }
}

/// Folder key without resolving: `\\?\` prefixes dropped, `/` separators, no trailing separator,
/// lower case where the file system ignores case (Hangar's `path_key`).
pub fn path_key(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        text.into_owned()
    };
    let mut key = text.replace('\\', "/");
    while key.len() > 1 && key.ends_with('/') {
        key.pop();
    }
    if cfg!(any(windows, target_os = "macos")) {
        key = key.to_lowercase();
    }
    key
}

/// `key` is `folder` or lies below it (both from [`path_key`]).
pub fn key_within(key: &str, folder: &str) -> bool {
    key == folder
        || key
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// The text of a `.git` file or `commondir` as git takes it: the content with the line breaks at
/// its end removed; `None` when a line break or NUL remains inside, or it is not UTF-8. Also the
/// reading of `HEAD` for the branch of a project (`branch.rs`).
pub(crate) fn pointer_text(bytes: &[u8]) -> Option<String> {
    let end = bytes
        .iter()
        .rposition(|b| !matches!(b, b'\n' | b'\r'))
        .map_or(0, |at| at + 1);
    let text = &bytes[..end];
    if text.iter().any(|b| matches!(b, b'\n' | b'\r' | 0)) {
        return None;
    }
    String::from_utf8(text.to_vec()).ok()
}

/// A pointer file (`.git` or `commondir`): `Ok(None)` when missing, an error when git would read
/// it but this cannot (too large, unreadable).
fn read_pointer(path: &Path) -> Result<Option<String>, GitError> {
    match crate::fsio::read_capped(path, MAX_POINTER_BYTES) {
        Ok(Some(bytes)) => pointer_text(&bytes).map(Some).ok_or(GitError::RemoteGitDir),
        Ok(None) => Err(GitError::RemoteGitDir),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(GitError::RemoteGitDir),
    }
}

/// Before git runs: the `.git` file of a linked worktree or submodule, and the `commondir` of the
/// git folder it names, must not lead from a local folder to a share or a device (Hangar's
/// `check_git_links`, without its reading of config includes). Only paths are compared.
pub fn check_git_links(start: &Path) -> Result<(), GitError> {
    for dir in start.ancestors() {
        let dot_git = dir.join(".git");
        let git_dir = match fs::symlink_metadata(&dot_git) {
            Ok(meta) if meta.is_dir() => dot_git,
            Ok(meta) if meta.is_file() => {
                let Some(text) = read_pointer(&dot_git)? else {
                    continue;
                };
                let Some(target) = text
                    .strip_prefix("gitdir:")
                    .map(str::trim)
                    .filter(|target| !target.is_empty())
                else {
                    return Ok(());
                };
                let git_dir = dir.join(target);
                if !gitdir_allowed(start, &git_dir) {
                    return Err(GitError::RemoteGitDir);
                }
                git_dir
            }
            // A link named `.git` leads somewhere this check cannot judge by its text.
            Ok(_) => return Err(GitError::RemoteGitDir),
            Err(_) => continue,
        };
        if let Some(common) = read_pointer(&git_dir.join("commondir"))? {
            let common = common.trim();
            if !common.is_empty() && !gitdir_allowed(start, &git_dir.join(common)) {
                return Err(GitError::RemoteGitDir);
            }
        }
        return Ok(());
    }
    Ok(())
}

/// How many links one path may lead through before it counts as remote (Windows allows 63).
const MAX_LINKS: usize = 32;

/// Whether a path that is local by its text leads to a share or a device all the same: through a
/// mapped drive letter, or through a link or junction somewhere on the way. Found out without
/// contacting anything: each part is looked at from the drive on without following it, and a
/// link's target is judged by its text before the next part is. `fs::metadata` and
/// `fs::canonicalize` would already reach the other host, which then gets the person's
/// credentials offered.
///
/// Only Windows does that; elsewhere a share is mounted by the system, under a name of its own.
pub(crate) fn leads_to_remote(path: &Path) -> bool {
    cfg!(windows)
        && leads_away(
            path,
            &|path| crate::access::on_network_drive(path),
            &|path| {
                let meta = fs::symlink_metadata(path).ok()?;
                // Other reparse points (a cloud placeholder) name no target: they are the file.
                crate::fsio::is_link_meta(&meta).then(|| fs::read_link(path).ok())?
            },
        )
}

/// [`leads_to_remote`] with the drive's kind and a part's link target asked of `mapped` and
/// `target`, so a test sees what was looked at.
pub(super) fn leads_away(
    path: &Path,
    mapped: &dyn Fn(&Path) -> bool,
    target: &dyn Fn(&Path) -> Option<PathBuf>,
) -> bool {
    let mut path = path.to_path_buf();
    'links: for _ in 0..=MAX_LINKS {
        if is_remote(&path) || mapped(&path) {
            return true;
        }
        let mut parts = path.components();
        let mut seen = PathBuf::new();
        while let Some(part) = parts.next() {
            // As Windows does: a `..` goes back in the text, not to the parent of a link's target.
            if part == Component::ParentDir {
                seen.pop();
                continue;
            }
            seen.push(part);
            if !matches!(part, Component::Normal(_)) {
                continue;
            }
            let Some(to) = target(&seen) else { continue };
            // A volume mounted in a folder is a local disk; its files lie below this very part.
            if is_volume(&to) {
                continue;
            }
            // A relative target counts from the link's own folder.
            let mut next = seen.parent().map(|dir| dir.join(&to)).unwrap_or(to);
            next.extend(parts);
            path = next;
            continue 'links;
        }
        return false;
    }
    true
}

/// `\\?\Volume{...}\`, how a volume mounted in a folder is named.
fn is_volume(path: &Path) -> bool {
    use std::path::Prefix;
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Verbatim(name)
                if name.to_string_lossy().starts_with("Volume{"))
    )
}

/// A folder to run git in: absolute, local by its text and through every link on the way
/// ([`leads_to_remote`], asked before anything touches the path), an existing folder, and its git
/// links stay local ([`check_git_links`]).
pub fn check_folder(path: &Path) -> Result<(), GitError> {
    if !path.is_absolute() || is_remote(path) || leads_to_remote(path) {
        return Err(GitError::RemoteGitDir);
    }
    if !fs::metadata(path).is_ok_and(|meta| meta.is_dir()) {
        return Err(GitError::ForeignWorkTree);
    }
    if really_remote(path) {
        return Err(GitError::RemoteGitDir);
    }
    check_git_links(path)
}

/// A folder on a local drive: absolute, local by its text ([`is_remote`]), an existing folder, and
/// still local once resolved ([`really_remote`]: a mapped network drive or a junction to a share
/// is not). The text and every link on the way are checked before anything follows the path
/// ([`leads_to_remote`]), so a share is never reached. The rule the branch of a project (`branch.rs`) and the Markdown import
/// (`import`) hold a folder to before they read from it.
pub(crate) fn is_local_dir(path: &Path) -> bool {
    path.is_absolute()
        && !is_remote(path)
        && !leads_to_remote(path)
        && fs::metadata(path).is_ok_and(|meta| meta.is_dir())
        && !really_remote(path)
}

/// A path that reads local but really lies on a share or device: a mapped network drive, or a
/// link or junction on the way to one, resolves to `\\?\UNC\...`. Call it only for a path that is
/// local by its text ([`is_remote`]), so resolving it never reaches another host first.
pub(crate) fn really_remote(path: &Path) -> bool {
    fs::canonicalize(path).is_ok_and(|real| is_remote_real(&real))
}

/// A canonical path (`\\?\C:\...` on Windows) on a share or device.
pub(crate) fn is_remote_real(real: &Path) -> bool {
    use std::path::Prefix;
    match real.components().next() {
        Some(Component::Prefix(prefix)) => {
            !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        }
        _ => false,
    }
}

/// What git reports for `cwd` must stay where git found it: the work tree must not lead to a
/// share or device, must contain `cwd`, and must hold the `.git` git found it by (Hangar's
/// `check_work_tree`).
pub fn check_work_tree(cwd: &Path, top: &Path) -> Result<(), GitError> {
    let real = fs::canonicalize(cwd).ok();
    if !gitdir_allowed(cwd, top) && !real.as_deref().is_some_and(|r| gitdir_allowed(r, top)) {
        return Err(GitError::RemoteGitDir);
    }
    let top_key = path_key(top);
    let inside = key_within(&path_key(cwd), &top_key)
        || real
            .as_deref()
            .is_some_and(|real| key_within(&path_key(real), &top_key));
    if !inside || fs::symlink_metadata(top.join(".git")).is_err() {
        return Err(GitError::ForeignWorkTree);
    }
    Ok(())
}

/// Root of the work tree that contains `cwd`; `None` outside a repository.
pub fn toplevel(git: &Git, cwd: &Path, deadline: Instant) -> Result<Option<PathBuf>, GitError> {
    let output = git.run(cwd, ["rev-parse", "--show-toplevel"], deadline, 64 * 1024)?;
    let text = String::from_utf8_lossy(&output.stdout);
    if !output.success || text.trim().is_empty() {
        return Ok(None);
    }
    let top = native_path(&text);
    check_work_tree(cwd, &top)?;
    Ok(Some(top))
}

/// The repository's git common dir for a call in `dir`, canonical. `Ok(None)` when git names
/// none (not a repository) or one that is not local or does not exist; an error when git could
/// not be asked at all (not started, or no answer in time), which says nothing about the folder.
pub fn common_dir(git: &Git, dir: &Path, deadline: Instant) -> Result<Option<PathBuf>, GitError> {
    let output = git.run(
        dir,
        ["rev-parse", "--path-format=absolute", "--git-common-dir"],
        deadline,
        64 * 1024,
    )?;
    if !output.success {
        return Ok(None);
    }
    let path = native_path(&String::from_utf8_lossy(&output.stdout));
    if !gitdir_allowed(dir, &path) {
        return Ok(None);
    }
    Ok(fs::canonicalize(path).ok())
}

/// The first `worktree` entry of `git worktree list --porcelain`, unless it is bare.
pub fn main_worktree(output: &[u8]) -> Option<PathBuf> {
    let text = String::from_utf8_lossy(output);
    let mut lines = text.lines();
    let first = lines.next()?.strip_prefix("worktree ")?;
    for line in lines {
        if line.is_empty() {
            break;
        }
        if line == "bare" {
            return None;
        }
    }
    Some(native_path(first))
}

/// `-c` arguments that switch off every clean, smudge and process filter configured for the
/// repository at `root` (git skips a filter whose command is empty, `required=false` keeps it from
/// failing the call), and every hook the config names by a friendly name. They go before the
/// subcommand.
///
/// A deviation from Hangar, on purpose: Hangar also reads the repository's own config files
/// and every include target whatever its condition (its `guard.rs`); this reads what git applies
/// now. A conditional include that switches on a filter for another branch than the one checked
/// out at this moment is not seen; the calls here never switch branches.
pub fn filter_overrides(
    git: &Git,
    root: &Path,
    deadline: Instant,
) -> Result<Vec<String>, GitError> {
    let output = git.run(
        root,
        ["config", "-z", "--get-regexp", OVERRIDE_KEYS],
        deadline,
        MAX_LIST_BYTES,
    )?;
    if output.truncated {
        return Err(GitError::UnsafeFilters);
    }
    let (drivers, hooks) = if output.success {
        config_names(&output.stdout).ok_or(GitError::UnsafeFilters)?
    } else if output.code == Some(1) {
        // 1: no such key, the normal case.
        Default::default()
    } else {
        return Err(output.failure());
    };
    if drivers.len() > MAX_FILTER_DRIVERS || hooks.len() > MAX_FILTER_DRIVERS {
        return Err(GitError::UnsafeFilters);
    }
    let mut overrides: Vec<String> = drivers
        .iter()
        .flat_map(|name| {
            ["clean=", "smudge=", "process=", "required=false"]
                .into_iter()
                .flat_map(move |setting| ["-c".to_owned(), format!("filter.{name}.{setting}")])
        })
        .collect();
    for name in hooks {
        overrides.push("-c".to_owned());
        overrides.push(format!("hook.{name}.enabled=false"));
    }
    Ok(overrides)
}

type NameSet = BTreeSet<String>;

/// Filter driver names and hook names from `git config -z --get-regexp` over [`OVERRIDE_KEYS`]:
/// records `<key>\n<value>\0`, a name may itself contain dots. `None` when a name could not be
/// passed back through `-c`, which splits at the first `=`.
pub fn config_names(output: &[u8]) -> Option<(NameSet, NameSet)> {
    let mut filters = NameSet::new();
    let mut hooks = NameSet::new();
    for record in output.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let key = record.split(|b| *b == b'\n').next().unwrap_or_default();
        let key = std::str::from_utf8(key).ok()?;
        let (set, rest) = if let Some(rest) = key.strip_prefix("hook.") {
            (&mut hooks, rest)
        } else {
            (&mut filters, key.strip_prefix("filter.")?)
        };
        let (name, _variable) = rest.rsplit_once('.')?;
        if name.is_empty() || name.contains(['=', '\n', '\0']) {
            return None;
        }
        set.insert(name.to_owned());
    }
    Some((filters, hooks))
}

/// One record of `git status --porcelain=v1 -z`: the XY code and the path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusEntry {
    pub code: String,
    pub path: String,
}

impl StatusEntry {
    pub fn unmerged(&self) -> bool {
        matches!(
            self.code.as_str(),
            "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU"
        )
    }
}

/// Which index stages a conflict of this XY code must have: (ours, theirs). `None` for codes
/// that are not two-sided conflicts (`DD` is handled on its own).
pub fn expected_stages(code: &str) -> Option<(bool, bool)> {
    match code {
        "UU" | "AA" => Some((true, true)),
        "UD" | "AU" => Some((true, false)),
        "DU" | "UA" => Some((false, true)),
        _ => None,
    }
}

pub fn parse_status(output: &[u8]) -> Vec<StatusEntry> {
    let mut entries = Vec::new();
    let mut records = output.split(|b| *b == 0);
    while let Some(record) = records.next() {
        if record.len() < 4 || record.get(2) != Some(&b' ') {
            continue;
        }
        let code = String::from_utf8_lossy(&record[..2]).into_owned();
        let path = String::from_utf8_lossy(&record[3..]).into_owned();
        // Renames and copies carry the old path as a second record.
        if code.starts_with(['R', 'C']) {
            records.next();
        }
        entries.push(StatusEntry { code, path });
    }
    entries
}

/// Runs a prepared command: stdout kept up to `limit` bytes (beyond it the process is stopped and
/// `truncated` set), stderr drained, and after `deadline` the whole process tree ended.
pub(crate) fn execute(
    mut command: Command,
    deadline: Instant,
    limit: usize,
) -> Result<Output, GitError> {
    let (mut child, tree) = Tree::spawn(&mut command).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => GitError::NotFound,
        _ => GitError::Spawn(error),
    })?;
    let (tx, rx) = mpsc::channel();
    let mut pending = 0;
    if let Some(stdout) = child.stdout.take() {
        pending += usize::from(drain(stdout, 0, limit, true, tx.clone()));
    }
    if let Some(stderr) = child.stderr.take() {
        pending += usize::from(drain(stderr, 1, MAX_STDERR_BYTES, false, tx));
    }
    let mut stdout = Vec::new();
    let mut truncated = false;
    let mut timed_out = false;
    while pending > 0 {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok((index, mut data)) => {
                pending -= 1;
                if index == 0 {
                    if data.len() > limit {
                        data.truncate(limit);
                        truncated = true;
                        // Nobody reads the rest; git would block on a full pipe.
                        tree.terminate(&mut child);
                    }
                    stdout = data;
                }
            }
            Err(_) => {
                timed_out = true;
                break;
            }
        }
    }
    let status = if timed_out {
        None
    } else {
        wait_until(&mut child, deadline)
    };
    if status.is_none() && !truncated {
        timed_out = true;
    }
    // Always reaped; after a regular exit this returns at once.
    tree.terminate(&mut child);
    if timed_out {
        return Err(GitError::Timeout);
    }
    Ok(Output {
        success: status.is_some_and(|status| status.success()),
        code: status.and_then(|status| status.code()),
        stdout,
        truncated,
    })
}

#[cfg(all(test, windows))]
mod tree_tests {
    //! Security review N2: a git call that times out leaves no process behind, also not one git
    //! started itself (Git for Windows' `cmd\git.exe` starts `mingw64\bin\git.exe`). The test
    //! binary plays both: a "spawner" that starts a "sleeper" and waits.

    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use super::{execute, GitError};
    use crate::test_support::TempDir;

    /// How long the git call may run. The spawner and the sleeper are each a start of the whole
    /// test binary, which takes seconds while the rest of the suite runs in parallel; with a
    /// shorter deadline the call could time out before the sleeper exists, and the test would
    /// fail without the tree having outlived anything.
    const DEADLINE: Duration = Duration::from_secs(15);
    /// How often a call whose sleeper did not start before the deadline is repeated.
    const START_ATTEMPTS: u32 = 4;
    /// How long the helpers would live on their own: past the longest deadline of the last
    /// attempt plus the time the ended tree may take to be gone, with a margin, so only the tree
    /// kill can end them in time (checked below).
    const HELPER_LIFE: Duration = Duration::from_secs(120);
    /// How long the ended tree may take to be gone; a loaded machine needs more than a moment.
    const GONE_WITHIN: Duration = Duration::from_secs(10);
    const _: () = assert!(
        HELPER_LIFE.as_secs()
            >= DEADLINE.as_secs() * START_ATTEMPTS as u64 + GONE_WITHIN.as_secs() + 20
    );

    const MODE: &str = "HANGAR_NOTE_TREE_HELPER";
    const PID_FILE: &str = "HANGAR_NOTE_TREE_PID_FILE";
    const HELPER: &str = "vault::git::tree_tests::tree_helper";

    fn helper(mode: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", HELPER, "--nocapture", "--test-threads=1"])
            .env(MODE, mode)
            .stdin(Stdio::null());
        command
    }

    /// Not a test of its own: does nothing unless started by the test below.
    #[test]
    fn tree_helper() {
        match std::env::var(MODE).as_deref() {
            Ok("spawn") => {
                let mut sleeper = helper("sleep").spawn().unwrap();
                std::thread::sleep(HELPER_LIFE);
                let _ = sleeper.kill();
                let _ = sleeper.wait();
            }
            Ok("sleep") => {
                let file = std::env::var(PID_FILE).unwrap();
                std::fs::write(file, std::process::id().to_string()).unwrap();
                std::thread::sleep(HELPER_LIFE);
            }
            _ => {}
        }
    }

    fn alive(pid: u32) -> bool {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        // SAFETY: plain call with a process id; a null handle means the process is gone.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            return false;
        }
        let mut code = 0u32;
        // SAFETY: `process` is a valid handle opened above, `code` a writable u32.
        let asked = unsafe { GetExitCodeProcess(process, &mut code) };
        // SAFETY: closed once, after its last use.
        unsafe { CloseHandle(process) };
        asked != 0 && code == STILL_ACTIVE as u32
    }

    /// Runs the spawner under a timeout until the sleeper has reported its pid. The deadline of
    /// the call is fixed when it starts, so on a machine too loaded to start two copies of the
    /// test binary in time the call can time out before the sleeper exists; that proves nothing
    /// about the tree. Such an attempt is repeated with a longer deadline. Every attempt must end
    /// in `GitError::Timeout`, and only an attempt that did start the sleeper is judged.
    fn timed_out_tree(dir: &std::path::Path) -> u32 {
        for attempt in 1..=START_ATTEMPTS {
            let pid_file = dir.join(format!("sleeper-{attempt}.pid"));
            let mut command = helper("spawn");
            command
                .env(PID_FILE, &pid_file)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let deadline = Instant::now() + DEADLINE * attempt;
            let result = execute(command, deadline, 1 << 20);
            assert!(matches!(result, Err(GitError::Timeout)), "{result:?}");
            // The sleeper writes the file in one call; a half-written file reads as not started.
            if let Ok(text) = std::fs::read_to_string(&pid_file) {
                if let Ok(pid) = text.parse() {
                    return pid;
                }
            }
        }
        panic!("the sleeper never started within {START_ATTEMPTS} attempts");
    }

    #[test]
    fn a_timeout_ends_the_whole_process_tree() {
        let dir = TempDir::new("vault-tree");
        let pid = timed_out_tree(dir.path());
        let until = Instant::now() + GONE_WITHIN;
        while alive(pid) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        let left = alive(pid);
        if left {
            // Do not leave it behind for a minute when the test fails.
            let _ = Command::new("taskkill")
                .args(["/F", "/PID", &pid.to_string()])
                .output();
        }
        assert!(!left, "the process git started outlived the timeout");
    }
}
