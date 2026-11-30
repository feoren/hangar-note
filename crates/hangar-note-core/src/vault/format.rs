//! The files of a vault as Hangar writes them (format: `docs/wiki/pages/syntheses/
//! hangar-solo-vault-format.md`): `vault.json`, the plaintext inside a note, the names of note
//! files, and the pure rules of a conflict. Every function here has to stay bit identical with
//! Hangar's `src-tauri/src/project_notes.rs`.

use hangar_team_crypto::notes::{is_note_id, VaultId};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::VaultError;
use crate::notes;

/// The folder inside the main worktree.
pub const NOTES_PATH: &str = ".hangar/notes";
pub const VAULT_FILE: &str = "vault.json";
pub const README_FILE: &str = "README.md";
pub const ATTRIBUTES_FILE: &str = ".gitattributes";
pub const ATTRIBUTES: &str = "* -text -diff -merge\n";
pub const README: &str = "# Encrypted Hangar project notes\n\n\
Each `.note` file in this folder is one note written in Hangar, encrypted end to end. Hangar \
opens them with a key kept on your computer, or with the notes recovery code on another \
computer. Titles, texts and times are inside the encryption; editing these files by hand makes \
a note unreadable.\n";
pub const VAULT_FORMAT: u64 = 1;
pub const NOTE_EXTENSION: &str = ".note";
pub const META_VERSION: u64 = 1;
/// `vault.json` is read up to this size; a larger one counts as damaged.
pub const MAX_VAULT_BYTES: usize = 64 * 1024;
/// The label "other version" of a conflict copy's title: short, one line.
pub const MAX_LABEL_CHARS: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultMode {
    Solo { code_slot: String },
    Team { team: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vault {
    pub vault: VaultId,
    pub mode: VaultMode,
}

impl Vault {
    pub fn is_team(&self) -> bool {
        matches!(self.mode, VaultMode::Team { .. })
    }
}

/// What `vault.json` holds, as far as this version understands it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultFile {
    Known(Vault),
    /// A newer format or an unknown mode.
    Newer,
    Damaged,
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Reads `vault.json`. Unknown keys are tolerated (a later minor addition); a missing or
/// malformed required key is damage.
pub fn parse_vault(bytes: &[u8]) -> VaultFile {
    if bytes.len() > MAX_VAULT_BYTES {
        return VaultFile::Damaged;
    }
    let Ok(serde_json::Value::Object(map)) = serde_json::from_slice::<serde_json::Value>(bytes)
    else {
        return VaultFile::Damaged;
    };
    let text = |key: &str| map.get(key).and_then(serde_json::Value::as_str);
    match map.get("format").and_then(serde_json::Value::as_u64) {
        Some(VAULT_FORMAT) => {}
        Some(format) if format > VAULT_FORMAT => return VaultFile::Newer,
        _ => return VaultFile::Damaged,
    }
    let Some(vault) = text("vault").and_then(VaultId::from_hex) else {
        return VaultFile::Damaged;
    };
    let mode = match text("mode") {
        Some("solo") => match text("codeSlot") {
            Some(slot) if !slot.is_empty() => VaultMode::Solo {
                code_slot: slot.to_owned(),
            },
            _ => return VaultFile::Damaged,
        },
        Some("team") => match text("team") {
            Some(team) if is_hex(team, 16) => VaultMode::Team {
                team: team.to_owned(),
            },
            _ => return VaultFile::Damaged,
        },
        Some(_) => return VaultFile::Newer,
        None => return VaultFile::Damaged,
    };
    VaultFile::Known(Vault { vault, mode })
}

/// `vault.json` as Hangar writes it: keys in a fixed order, pretty printed, LF, final newline.
pub fn vault_json(vault: &Vault) -> String {
    let quote = |text: &str| serde_json::Value::String(text.to_owned()).to_string();
    let (mode, extra) = match &vault.mode {
        VaultMode::Solo { code_slot } => {
            ("solo", format!("  \"codeSlot\": {}\n", quote(code_slot)))
        }
        VaultMode::Team { team } => ("team", format!("  \"team\": {}\n", quote(team))),
    };
    format!(
        "{{\n  \"format\": {VAULT_FORMAT},\n  \"vault\": {},\n  \"mode\": {},\n{extra}}}\n",
        quote(&vault.vault.to_hex()),
        quote(mode)
    )
}

/// The metadata line before the Markdown. Field order is the file order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteMeta {
    pub v: u64,
    pub title: String,
    /// Unix time in milliseconds.
    pub created: u64,
    pub updated: u64,
    /// Display name of the last editor in team mode; empty in solo mode.
    pub by: String,
}

/// A decrypted note. `Debug` shows nothing of it.
#[derive(Clone, PartialEq, Eq)]
pub struct Plain {
    pub meta: NoteMeta,
    pub body: Zeroizing<String>,
}

impl std::fmt::Debug for Plain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Plain(..)")
    }
}

/// One compact JSON line, a line feed, then the Markdown.
pub fn encode_plain(plain: &Plain) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    let line = serde_json::to_vec(&plain.meta).map_err(|_| VaultError::Unreadable)?;
    let mut out = Zeroizing::new(Vec::with_capacity(line.len() + 1 + plain.body.len()));
    out.extend_from_slice(&line);
    out.push(b'\n');
    out.extend_from_slice(plain.body.as_bytes());
    Ok(out)
}

/// Splits at the first line feed. Unknown meta fields are tolerated (and dropped on a rewrite), a
/// missing one is unreadable; `untitled` is shown for a title the app would refuse.
pub fn decode_plain(bytes: &[u8], untitled: &str) -> Result<Plain, VaultError> {
    decode_plain_marked(bytes, untitled).map(|(plain, _)| plain)
}

/// [`decode_plain`], and whether the note's own title was refused and `untitled` shown instead:
/// what the scan cache keeps is then no title at all, never the window's text (security review
/// H1), so each caller shows its own.
pub fn decode_plain_marked(bytes: &[u8], untitled: &str) -> Result<(Plain, bool), VaultError> {
    let split = bytes
        .iter()
        .position(|b| *b == b'\n')
        .ok_or(VaultError::Unreadable)?;
    let mut meta: NoteMeta =
        serde_json::from_slice(&bytes[..split]).map_err(|_| VaultError::Unreadable)?;
    if meta.v != META_VERSION {
        return Err(if meta.v > META_VERSION {
            VaultError::NewerFormat
        } else {
            VaultError::Unreadable
        });
    }
    let refused = match notes::validate_title(&meta.title) {
        Ok(title) => {
            meta.title = title;
            false
        }
        Err(_) => {
            meta.title = untitled.to_owned();
            true
        }
    };
    let body = std::str::from_utf8(&bytes[split + 1..]).map_err(|_| VaultError::Unreadable)?;
    Ok((
        Plain {
            meta,
            body: Zeroizing::new(body.to_owned()),
        },
        refused,
    ))
}

/// `<uuid>.note` directly in `.hangar/notes`: the note id, or `None`.
pub fn note_id_of(name: &str) -> Option<&str> {
    name.strip_suffix(NOTE_EXTENSION)
        .filter(|id| is_note_id(id))
}

/// The note id of a repository path `.hangar/notes/<uuid>.note`, or `None`.
pub fn note_path_id(path: &str) -> Option<&str> {
    note_id_of(path.strip_prefix(NOTES_PATH)?.strip_prefix('/')?)
}

/// An id from the window: lower cased first (Hangar's `check_id`), then a canonical UUID.
pub fn check_id(id: &str) -> Result<String, VaultError> {
    let id = id.to_ascii_lowercase();
    if is_note_id(&id) {
        Ok(id)
    } else {
        Err(VaultError::InvalidId)
    }
}

/// Checks the label the window sends for conflict copies: one short line, no `(`, `)` or `,`.
pub fn check_label(label: &str) -> Result<&str, VaultError> {
    let label = label.trim();
    if label.is_empty()
        || label.chars().count() > MAX_LABEL_CHARS
        || label
            .chars()
            .any(|c| c.is_control() || matches!(c, '(' | ')' | ','))
    {
        return Err(VaultError::InvalidLabel);
    }
    Ok(label)
}

/// `Title (label, Name)` within the title limit; without a name `Title (label)`.
pub fn copy_title(title: &str, label: &str, by: &str) -> String {
    let suffix = if by.trim().is_empty() {
        format!(" ({label})")
    } else {
        format!(" ({label}, {})", by.trim())
    };
    let room = notes::MAX_TITLE_CHARS.saturating_sub(suffix.chars().count());
    let base: String = title.chars().take(room).collect();
    let joined = format!("{}{suffix}", base.trim_end());
    let capped: String = joined.chars().take(notes::MAX_TITLE_CHARS).collect();
    notes::validate_title(&capped).unwrap_or_else(|_| label.to_owned())
}

/// What to write for a conflicted note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// Keep "ours" (stage 2) as it is.
    KeepOurs,
    /// Keep "theirs" (stage 3) under the note's id.
    KeepTheirs,
    /// Keep one under the id and add the other one as a new note titled `copy_title`.
    KeepBoth { keep_ours: bool, copy_title: String },
}

/// Lossless resolution of one conflicted note of a solo vault (Hangar's `resolve`): the version
/// changed later stays under the id (ours on a tie), the other becomes a new note; a side that
/// deleted the note loses to the side that kept it; equal versions need no copy.
pub fn resolve(ours: Option<&Plain>, theirs: Option<&Plain>, label: &str) -> Option<Resolution> {
    resolve_marked(ours, theirs, label, (false, false))
}

/// [`resolve`] for sides of which some are sealed with an old team key (`old`: ours, theirs),
/// Hangar's `resolve_marked`: a side under an old key is never the copy (the copy would be sealed
/// under the newest key and lose its mark), so the kept side swaps when it would be; when both
/// are old and differ, the conflict is left to the person. Equal versions keep the side under the
/// newer key.
pub fn resolve_marked(
    ours: Option<&Plain>,
    theirs: Option<&Plain>,
    label: &str,
    old: (bool, bool),
) -> Option<Resolution> {
    let (ours_old, theirs_old) = old;
    match (ours, theirs) {
        (Some(_), None) => Some(Resolution::KeepOurs),
        (None, Some(_)) => Some(Resolution::KeepTheirs),
        (None, None) => None,
        (Some(ours), Some(theirs)) => {
            if ours.meta.title == theirs.meta.title && *ours.body == *theirs.body {
                return Some(if ours_old && !theirs_old {
                    Resolution::KeepTheirs
                } else {
                    Resolution::KeepOurs
                });
            }
            let mut keep_ours = ours.meta.updated >= theirs.meta.updated;
            let (kept_old, copy_old) = if keep_ours {
                (ours_old, theirs_old)
            } else {
                (theirs_old, ours_old)
            };
            if copy_old {
                if kept_old {
                    return None;
                }
                keep_ours = !keep_ours;
            }
            let other = if keep_ours { theirs } else { ours };
            Some(Resolution::KeepBoth {
                keep_ours,
                copy_title: copy_title(&other.meta.title, label, &other.meta.by),
            })
        }
    }
}
