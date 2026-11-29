//! Helpers shared by unit tests. Test files live under `<repo>/tests/.tmp/` (git-ignored), never
//! in the system temp folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// The repository: this crate lies in `<repo>/crates/hangar-note-core`.
fn repo_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .ancestors()
        .nth(2)
        .unwrap_or(manifest)
        .to_path_buf()
}

/// The marks and templates stores of a test's data folder `dir` (ADR 0015), beside its
/// `meta.json` and `categories.json`.
pub fn own_stores(dir: &Path) -> (crate::marks::MarkStore, crate::templates::TemplateStore) {
    let writes = crate::meta::MetaWrites::Allowed;
    (
        crate::marks::MarkStore::open(&dir.join(crate::marks::MARKS_FILE), writes),
        crate::templates::TemplateStore::open(&dir.join(crate::templates::TEMPLATES_FILE), writes),
    )
}

/// `<repo>/tests/.tmp`, the one place test files go.
pub fn tmp_root() -> PathBuf {
    repo_root().join("tests").join(".tmp")
}

/// A fresh, empty folder under [`tmp_root`], removed again on drop. Process id and counter keep
/// parallel tests and parallel runs apart even when two tests pick the same name.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(name: &str) -> Self {
        let dir = tmp_root().join(format!(
            "{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // The checkout may lie in a folder Hangar Drive syncs: programs written here are judged
        // by what lies within this folder only.
        crate::sync_root::stop_tests_at(&dir);
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A link to a folder that needs no rights to create: a junction on Windows (`mklink /J`), a
/// symbolic link on Unix. `false` where the platform refused.
pub fn make_dir_link(target: &Path, link: &Path) -> bool {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .is_ok_and(|output| output.status.success())
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}

/// A symbolic link to a file. Windows allows it only with developer mode or as an administrator:
/// `false` where the platform refused, and the caller skips that part.
pub fn make_file_link(target: &Path, link: &Path) -> bool {
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link).is_ok()
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Calls that put files into the system temp folder, assembled with `concat!` so that this
    /// file does not match its own pattern.
    const FORBIDDEN: [&str; 2] = [concat!("env::", "temp_dir"), concat!("tempfile", "::")];
    /// The one production line that names the system temp folder, to remove the folders the
    /// updater plugin left there (ADR 0014); it writes nothing. Matched whole, file and line.
    const ALLOWED: [(&str, &str); 1] = [(
        "updates.rs",
        concat!("let temp = std::env::", "temp_dir();"),
    )];

    /// Both crates' sources: this one and the app's in `src-tauri`.
    #[test]
    fn nothing_writes_to_the_system_temp_folder() {
        let sources = [
            Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            repo_root().join("src-tauri").join("src"),
        ];
        let mut hits = Vec::new();
        for entry in sources
            .iter()
            .flat_map(|src| fs::read_dir(src).unwrap().flatten())
        {
            let text = fs::read_to_string(entry.path()).unwrap_or_default();
            for line in text.lines() {
                let allowed = ALLOWED
                    .iter()
                    .any(|(file, allowed)| entry.file_name() == *file && line.trim() == *allowed);
                if !line.trim_start().starts_with("//")
                    && !allowed
                    && FORBIDDEN.iter().any(|p| line.contains(p))
                {
                    hits.push(format!("{}: {line}", entry.path().display()));
                }
            }
        }
        assert!(hits.is_empty(), "{hits:#?}");
        assert!(tmp_root().ends_with(Path::new("tests").join(".tmp")));
    }
}
