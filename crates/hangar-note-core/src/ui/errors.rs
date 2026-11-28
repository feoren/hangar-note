//! One plain sentence for every error a command can answer, never the backend's text, a path or a
//! code. Ported from `src/errors.ts` and the codes of `src/api.ts`: the input is the fixed code the
//! frontend receives (`StorageCode` of [`crate::fsio`], the command codes of the app), the output
//! an i18n [`Key`] and at most one helpful button. "read-only" has no sentence: the quiet read-only
//! hint already says it.

use crate::i18n::Key;

/// The text could not be saved; the window keeps it and says so.
pub const NOT_SAVED_ERROR: &str = "not-saved";
pub const READ_ONLY_ERROR: &str = "read-only";
/// The note is on the desktop as a sticky note and is edited there.
pub const ON_DESKTOP_ERROR: &str = "on-desktop";
/// The file was changed outside since it was read (`expected` no longer matches).
pub const CHANGED_ERROR: &str = "changed";

/// Fixed codes of storage failures, each with its sentence.
pub const STORAGE_ERRORS: [(&str, Key); 5] = [
    ("denied", Key::StorageDenied),
    ("disk-full", Key::StorageDiskFull),
    ("too-large", Key::StorageTooLarge),
    ("not-found", Key::StorageNotFound),
    ("io", Key::StorageIo),
];

/// Fixed codes of the other command failures, each with its own sentence.
pub const COMMAND_ERRORS: [(&str, Key); 11] = [
    ("autostart", Key::ErrorAutostart),
    ("clipboard", Key::ErrorClipboard),
    ("window", Key::ErrorWindow),
    ("task", Key::ErrorTask),
    ("not-a-path", Key::ErrorNotAPath),
    ("invalid-title", Key::NotesInvalidTitle),
    ("invalid-id", Key::ErrorInvalidId),
    (CHANGED_ERROR, Key::ErrorChanged),
    ("not-open", Key::ErrorNotOpen),
    ("not-allowed", Key::ErrorNotAllowed),
    ("invalid", Key::ErrorInvalid),
];

/// What the person was doing: saving typed text, or any other action (rename, color, export).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorContext {
    Save,
    Action,
}

/// The one button that helps with an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorAction {
    OpenFolder,
    Reload,
    Retry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErrorMessage {
    /// The i18n key of the sentence.
    pub key: Key,
    pub action: Option<ErrorAction>,
}

fn lookup(table: &[(&str, Key)], code: &str) -> Option<Key> {
    table
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, key)| *key)
}

/// The text key for a storage failure, `None` for any other code.
pub fn storage_error_text(code: &str) -> Option<Key> {
    lookup(&STORAGE_ERRORS, code)
}

/// The text key for a command failure, `None` for any other code.
pub fn command_error_text(code: &str) -> Option<Key> {
    lookup(&COMMAND_ERRORS, code)
}

/// The sentence and the helpful button for the error `code`; `None` for "read-only". Any code
/// this version does not know, or an error that is no code at all (pass `""`), gets the general
/// sentence of its context.
pub fn error_message(code: &str, context: ErrorContext) -> Option<ErrorMessage> {
    let message = |key, action| Some(ErrorMessage { key, action });
    let retry_on_save = match context {
        ErrorContext::Save => Some(ErrorAction::Retry),
        ErrorContext::Action => None,
    };
    if code == READ_ONLY_ERROR {
        return None;
    }
    if code == NOT_SAVED_ERROR {
        return message(Key::NotesNotSaved, None);
    }
    if code == ON_DESKTOP_ERROR {
        return message(Key::ErrorOnDesktop, None);
    }
    if let Some(key) = storage_error_text(code) {
        let action = match code {
            "denied" => Some(ErrorAction::OpenFolder),
            "not-found" => Some(ErrorAction::Reload),
            "io" => retry_on_save,
            _ => None,
        };
        return message(key, action);
    }
    if let Some(key) = command_error_text(code) {
        // "changed" gets its two buttons where the text is (the notes area, the sticky note).
        let action = match code {
            "invalid-id" => Some(ErrorAction::Reload),
            "task" => retry_on_save,
            _ => None,
        };
        return message(key, action);
    }
    match context {
        ErrorContext::Save => message(Key::NoteSaveFailed, Some(ErrorAction::Retry)),
        ErrorContext::Action => message(Key::ErrorFailed, None),
    }
}

/// The i18n key of the helpful button's label.
pub fn error_action_label(action: ErrorAction) -> Key {
    match action {
        ErrorAction::OpenFolder => Key::NotesOpenFolder,
        ErrorAction::Reload => Key::NotesReloadList,
        ErrorAction::Retry => Key::NotesRetry,
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `src/errors.test.ts` that map codes, one test per `it`, same inputs and
    //! expectations. The cases that read the texts of every language belong to the i18n module.
    use super::ErrorAction::{OpenFolder, Reload, Retry};
    use super::ErrorContext::{Action, Save};
    use super::*;

    fn action(code: &str, context: ErrorContext) -> Option<ErrorAction> {
        error_message(code, context).and_then(|message| message.action)
    }

    // errors.test.ts: "give every storage code its sentence from api.ts".
    #[test]
    fn give_every_storage_code_its_sentence() {
        for (code, key) in STORAGE_ERRORS {
            for context in [Save, Action] {
                assert_eq!(
                    error_message(code, context).map(|m| m.key),
                    Some(key),
                    "{code}"
                );
            }
        }
    }

    // "offer at most one helpful button, and only where it helps".
    #[test]
    fn offer_at_most_one_helpful_button_and_only_where_it_helps() {
        assert_eq!(action("denied", Save), Some(OpenFolder));
        assert_eq!(action("not-found", Action), Some(Reload));
        assert_eq!(action("io", Save), Some(Retry));
        assert_eq!(action("io", Action), None);
        assert_eq!(action("disk-full", Save), None);
        assert_eq!(action("too-large", Save), None);
    }

    // "say nothing for read only, which has its own quiet hint".
    #[test]
    fn say_nothing_for_read_only() {
        assert_eq!(error_message("read-only", Save), None);
        assert_eq!(error_message("read-only", Action), None);
    }

    // "know the fixed codes of the windows".
    #[test]
    fn know_the_fixed_codes_of_the_windows() {
        assert_eq!(
            error_message("not-saved", Action),
            Some(ErrorMessage {
                key: Key::NotesNotSaved,
                action: None
            })
        );
        assert_eq!(
            error_message("on-desktop", Save).map(|m| m.key),
            Some(Key::ErrorOnDesktop)
        );
    }

    // "never show the backend's own text, a path or an exception". The cases that are no string
    // (an Error, undefined, 42) have no counterpart in a typed code.
    #[test]
    fn never_show_the_backends_own_text_or_a_path() {
        for code in ["Note not found: C:\\Users\\x\\notes\\a.md", ""] {
            assert_eq!(
                error_message(code, Save),
                Some(ErrorMessage {
                    key: Key::NoteSaveFailed,
                    action: Some(Retry)
                })
            );
            assert_eq!(
                error_message(code, Action),
                Some(ErrorMessage {
                    key: Key::ErrorFailed,
                    action: None
                })
            );
        }
    }

    // "give every command code its own sentence, never the general one".
    #[test]
    fn give_every_command_code_its_own_sentence_never_the_general_one() {
        for (code, key) in COMMAND_ERRORS {
            for context in [Save, Action] {
                let message = error_message(code, context).map(|m| m.key);
                assert_eq!(message, Some(key), "{code}");
                assert_ne!(message, Some(Key::ErrorFailed), "{code}");
                assert_ne!(message, Some(Key::NoteSaveFailed), "{code}");
            }
        }
        let keys: std::collections::BTreeSet<Key> =
            COMMAND_ERRORS.iter().map(|(_, key)| *key).collect();
        assert_eq!(keys.len(), COMMAND_ERRORS.len());
        assert_eq!(
            error_message("changed", Save),
            Some(ErrorMessage {
                key: Key::ErrorChanged,
                action: None
            })
        );
        assert_eq!(action("invalid-id", Action), Some(Reload));
        assert_eq!(action("task", Save), Some(Retry));
        assert_eq!(action("task", Action), None);
    }

    #[test]
    fn name_the_button_of_each_action() {
        assert_eq!(error_action_label(OpenFolder), Key::NotesOpenFolder);
        assert_eq!(error_action_label(Reload), Key::NotesReloadList);
        assert_eq!(error_action_label(Retry), Key::NotesRetry);
    }
}
