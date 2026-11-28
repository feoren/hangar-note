//! The file behind an open note: the version it was last read or written with, and whether a save
//! was refused because the file was changed outside since (`changed`). Ported from
//! `createFileState`, `followOutside` and the close rule of `src/NoteWindow.tsx`, which have no
//! Vitest cases of their own; the tests below are new.

use super::js_trim;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteFile {
    version: Option<String>,
    conflicted: bool,
}

impl NoteFile {
    pub fn new() -> Self {
        Self::default()
    }

    /// The version to send as `expected` with the next save.
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    /// A save was refused as `changed`; no further save goes out until the note is read again.
    pub fn conflicted(&self) -> bool {
        self.conflicted
    }

    /// Whether a save may go out: not while a refusal waits for the person's choice.
    pub fn may_save(&self) -> bool {
        !self.conflicted
    }

    /// The note was read or written with `version`; that ends a refusal.
    pub fn read(&mut self, version: impl Into<String>) {
        self.version = Some(version.into());
        self.conflicted = false;
    }

    /// A save was refused because the file changed outside.
    pub fn refused(&mut self) {
        self.conflicted = true;
    }

    /// Whether the note shows the file as it is now (`fresh_version`) without a click: only when
    /// the file really changed, no refusal waits and nothing typed here waits for its save
    /// (`saved`). Otherwise the next save is refused as `changed` and its notice asks first.
    pub fn follows_outside(&self, fresh_version: &str, saved: bool) -> bool {
        saved && !self.conflicted && self.version.as_deref() != Some(fresh_version)
    }
}

/// A new note left empty is not kept on close (Hangar's quick note): writable, its title still
/// the automatic one, and nothing but whitespace typed.
pub fn discard_on_close(writable: bool, auto_titled: bool, text: &str) -> bool {
    writable && auto_titled && js_trim(text).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_blocks_saving_until_the_note_is_read_again() {
        let mut file = NoteFile::new();
        assert_eq!(file.version(), None);
        file.read("v1");
        assert_eq!(file.version(), Some("v1"));
        assert!(file.may_save());
        file.refused();
        assert!(file.conflicted() && !file.may_save());
        file.read("v2");
        assert!(file.may_save());
        assert_eq!(file.version(), Some("v2"));
    }

    #[test]
    fn follows_a_change_outside_only_without_unsaved_text_or_a_refusal() {
        let mut file = NoteFile::new();
        file.read("v1");
        assert!(file.follows_outside("v2", true));
        assert!(!file.follows_outside("v1", true));
        assert!(!file.follows_outside("v2", false));
        file.refused();
        assert!(!file.follows_outside("v2", true));
    }

    #[test]
    fn keeps_a_note_on_close_unless_it_is_new_and_empty() {
        assert!(discard_on_close(true, true, " \n\t"));
        assert!(!discard_on_close(true, true, "x"));
        assert!(!discard_on_close(true, false, ""));
        assert!(!discard_on_close(false, true, ""));
    }
}
