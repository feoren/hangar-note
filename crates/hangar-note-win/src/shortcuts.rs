//! The keyboard shortcuts of a note and the editor's own keys, defined only here (root project
//! rules). Ported from `src/shortcuts.ts`, whose cases the tests repeat.
//!
//! Ctrl+N, Ctrl+B and Ctrl+I are what every text editor uses for a new document, bold and
//! italic, so the note claims them on purpose; everything else needs Shift: Ctrl+Shift+X
//! strikethrough, Ctrl+Shift+8 bullet list, Ctrl+Shift+9 checklist. Escape leaves the editor.
//!
//! Letters match by the character the keyboard layout types, so Ctrl+B is bold on Dvorak too;
//! layouts without Latin letters (Cyrillic, Greek) fall back to the key's virtual key, which
//! Windows gives those layouts by the key's place on a US keyboard. Digits always match by the
//! key: with Shift held the character is the symbol above the digit, and that differs per layout.
//! AltGr arrives as Ctrl+Alt and types characters, so it never fires a shortcut.
//!
//! RichEdit has shortcuts of its own that change paragraph or character formatting the Markdown
//! text does not hold (alignment, line spacing, underline, sub- and superscript, font size). The
//! editor swallows every Ctrl combination except the editing and moving keys
//! ([`editor_key`]), so a note's look only ever comes from its text.

use hangar_note_core::i18n::{Key, Translator};
use hangar_note_core::ui::keys::Key as MenuKey;
pub use hangar_note_core::ui::keys::Modifiers;

/// Virtual key codes (`VK_*` of `winuser.h`) the rules below name; letters and digits are their
/// ASCII capitals and digits.
pub mod vk {
    pub const BACK: u16 = 0x08;
    pub const TAB: u16 = 0x09;
    pub const RETURN: u16 = 0x0d;
    pub const ESCAPE: u16 = 0x1b;
    pub const SPACE: u16 = 0x20;
    pub const PRIOR: u16 = 0x21;
    pub const NEXT: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const LEFT: u16 = 0x25;
    pub const UP: u16 = 0x26;
    pub const RIGHT: u16 = 0x27;
    pub const DOWN: u16 = 0x28;
    pub const INSERT: u16 = 0x2d;
    pub const DELETE: u16 = 0x2e;
    pub const F1: u16 = 0x70;
    pub const F24: u16 = 0x87;
    /// What an input method sends while it composes.
    pub const PROCESSKEY: u16 = 0xe5;
    pub const SHIFT: u16 = 0x10;
    pub const CONTROL: u16 = 0x11;
    pub const MENU: u16 = 0x12;
    pub const LWIN: u16 = 0x5b;
    pub const RWIN: u16 = 0x5c;
}

/// One key press as the window sees it, without Windows types: the virtual key, the character
/// the layout puts on that key without modifiers (`MapVirtualKeyW(vk, MAPVK_VK_TO_CHAR)`), and
/// the modifiers held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPress {
    pub vk: u16,
    pub layout_char: Option<char>,
    pub mods: Modifiers,
}

/// What a shortcut of a note does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteAction {
    NewNote,
    Bold,
    Italic,
    Strike,
    Bullet,
    Task,
    /// Escape: leave the editor (and close a menu first, in the sticky note).
    Leave,
}

/// The Latin letter of a key press in lowercase: the layout's character when it is one, else the
/// letter of the virtual key; `None` for any other key.
pub fn letter_of(press: &KeyPress) -> Option<char> {
    if let Some(c) = press.layout_char.filter(char::is_ascii_alphabetic) {
        return Some(c.to_ascii_lowercase());
    }
    let vk = u8::try_from(press.vk).ok()?;
    vk.is_ascii_uppercase()
        .then(|| char::from(vk).to_ascii_lowercase())
}

/// The digit of the key, by its place, whatever the layout types there.
fn digit_of(press: &KeyPress) -> Option<char> {
    let vk = u8::try_from(press.vk).ok()?;
    vk.is_ascii_digit().then(|| char::from(vk))
}

/// Ctrl without the Windows key and without Alt (AltGr is Ctrl+Alt).
fn command_key(mods: Modifiers) -> bool {
    mods.ctrl && !mods.alt && !mods.meta
}

fn plain(mods: Modifiers) -> bool {
    !mods.ctrl && !mods.alt && !mods.meta && !mods.shift
}

/// The action for a key press in a note, `None` when the key belongs to the editor.
pub fn match_note_shortcut(press: &KeyPress) -> Option<NoteAction> {
    if press.vk == vk::ESCAPE && plain(press.mods) {
        return Some(NoteAction::Leave);
    }
    if !command_key(press.mods) {
        return None;
    }
    if press.mods.shift {
        if letter_of(press) == Some('x') {
            return Some(NoteAction::Strike);
        }
        return match digit_of(press) {
            Some('8') => Some(NoteAction::Bullet),
            Some('9') => Some(NoteAction::Task),
            _ => None,
        };
    }
    match letter_of(press) {
        Some('n') => Some(NoteAction::NewNote),
        Some('b') => Some(NoteAction::Bold),
        Some('i') => Some(NoteAction::Italic),
        _ => None,
    }
}

/// What the editor does with a key before RichEdit sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorKey {
    /// A shortcut of the note.
    Note(NoteAction),
    /// Tab or Shift+Tab: indent or outdent list lines; elsewhere the focus moves on.
    Indent { outdent: bool },
    /// Enter: continue a list or quote, else a plain line break.
    Enter,
    /// Shift+Enter: a plain line break. RichEdit's own would be a soft break (U+000B), a
    /// character Markdown does not know.
    LineBreak,
    /// Backspace: take a list or quote prefix away, else RichEdit's backspace.
    Backspace,
    /// Ctrl+Shift+Z, besides RichEdit's Ctrl+Y. CodeMirror binds it on Linux and macOS only
    /// (`historyKeymap` of `@codemirror/commands` 6.11.1); on Windows it is an extra of the
    /// native editor, as most Windows editors redo with it.
    Redo,
    /// A RichEdit shortcut that would change formatting the text does not hold, or insert a
    /// character it should not (Ctrl+Tab, Ctrl+Enter).
    Swallow,
    /// RichEdit's own handling: typing, moving, selecting, clipboard, undo.
    Pass,
}

/// Ctrl combinations RichEdit may keep: select all, copy, paste, cut, undo, redo.
const KEPT_CTRL_LETTERS: [char; 6] = ['a', 'c', 'v', 'x', 'z', 'y'];

/// The keys that move, select and delete, which keep their meaning with Ctrl and Shift.
fn moving_key(vk: u16) -> bool {
    matches!(
        vk,
        vk::PRIOR..=vk::DOWN | vk::INSERT | vk::DELETE | vk::BACK
    )
}

fn modifier_key(vk: u16) -> bool {
    matches!(
        vk,
        vk::SHIFT | vk::CONTROL | vk::MENU | vk::LWIN | vk::RWIN | 0xa0..=0xa5
    )
}

/// What the editor does with `press` (a `WM_KEYDOWN`), `read_only` for a note that cannot change.
pub fn editor_key(press: &KeyPress, read_only: bool) -> EditorKey {
    if let Some(action) = match_note_shortcut(press) {
        return EditorKey::Note(action);
    }
    let mods = press.mods;
    if press.vk == vk::PROCESSKEY || modifier_key(press.vk) {
        return EditorKey::Pass;
    }
    // AltGr types characters; Alt alone belongs to the window's menu keys.
    if mods.alt {
        return EditorKey::Pass;
    }
    match press.vk {
        vk::TAB if !mods.ctrl && !mods.meta => {
            return EditorKey::Indent {
                outdent: mods.shift,
            }
        }
        vk::TAB => return EditorKey::Swallow,
        vk::RETURN if mods.ctrl || mods.meta => return EditorKey::Swallow,
        vk::RETURN if read_only => return EditorKey::Pass,
        vk::RETURN if mods.shift => return EditorKey::LineBreak,
        vk::RETURN => return EditorKey::Enter,
        vk::BACK if plain(mods) && !read_only => return EditorKey::Backspace,
        _ => {}
    }
    if !mods.ctrl {
        return EditorKey::Pass;
    }
    if moving_key(press.vk) || (vk::F1..=vk::F24).contains(&press.vk) {
        return EditorKey::Pass;
    }
    match letter_of(press) {
        Some('z') if mods.shift => EditorKey::Redo,
        Some(c) if KEPT_CTRL_LETTERS.contains(&c) && !mods.shift => EditorKey::Pass,
        _ => EditorKey::Swallow,
    }
}

/// What a key does while the sticky note's window itself has the focus (a button of the head, the
/// messages or the status line, or nothing after Escape left the editor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadKey {
    /// Tab: the next part (editor, +, "…", close, the messages' buttons, the line numbers).
    Next,
    /// Shift+Tab: the previous part.
    Previous,
    /// Enter or Space: press the focused button.
    Activate,
    /// Down or Up on the menu button: open the menu at its first or its last entry (the WAI-ARIA
    /// menu button).
    Open {
        last: bool,
    },
    /// A shortcut of the note (Ctrl+N; Escape).
    Note(NoteAction),
    Pass,
}

pub fn head_key(press: &KeyPress) -> HeadKey {
    if let Some(action) = match_note_shortcut(press) {
        return HeadKey::Note(action);
    }
    let mods = press.mods;
    if press.vk == vk::TAB && !mods.ctrl && !mods.alt && !mods.meta {
        return if mods.shift {
            HeadKey::Previous
        } else {
            HeadKey::Next
        };
    }
    if !plain(mods) {
        return HeadKey::Pass;
    }
    match press.vk {
        vk::RETURN | vk::SPACE => HeadKey::Activate,
        vk::DOWN => HeadKey::Open { last: false },
        vk::UP => HeadKey::Open { last: true },
        _ => HeadKey::Pass,
    }
}

/// A key press in the open menu as the WAI-ARIA rules of `ui::menu` read it, with its modifiers.
/// A printable key is the character the layout types there, for the first letter jump.
pub fn menu_key(press: &KeyPress) -> (MenuKey, Modifiers) {
    let key = match press.vk {
        vk::UP => MenuKey::ArrowUp,
        vk::DOWN => MenuKey::ArrowDown,
        vk::LEFT => MenuKey::ArrowLeft,
        vk::RIGHT => MenuKey::ArrowRight,
        vk::HOME => MenuKey::Home,
        vk::END => MenuKey::End,
        vk::PRIOR => MenuKey::PageUp,
        vk::NEXT => MenuKey::PageDown,
        vk::RETURN => MenuKey::Enter,
        vk::ESCAPE => MenuKey::Escape,
        vk::TAB => MenuKey::Tab,
        vk::SPACE => MenuKey::Space,
        _ => match press.layout_char.filter(|c| !c.is_control()) {
            Some(c) => MenuKey::Char(c),
            None => MenuKey::Other,
        },
    };
    (key, press.mods)
}

/// "Strg+Umschalt+X", for tooltips; `None` for Escape, which no tooltip names.
pub fn shortcut_label(action: NoteAction, t: Translator) -> Option<String> {
    let (shift, key) = match action {
        NoteAction::NewNote => (false, "N"),
        NoteAction::Bold => (false, "B"),
        NoteAction::Italic => (false, "I"),
        NoteAction::Strike => (true, "X"),
        NoteAction::Bullet => (true, "8"),
        NoteAction::Task => (true, "9"),
        NoteAction::Leave => return None,
    };
    let mut parts = vec![t.t(Key::KeyCtrl)];
    if shift {
        parts.push(t.t(Key::KeyShift));
    }
    parts.push(key);
    Some(parts.join("+"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hangar_note_core::i18n::Language;

    /// A press of the key with virtual key `vk` on a layout that types `c` there.
    fn press(vk: u8, c: Option<char>, mods: &str) -> KeyPress {
        KeyPress {
            vk: u16::from(vk),
            layout_char: c,
            mods: Modifiers {
                ctrl: mods.contains('c'),
                shift: mods.contains('s'),
                alt: mods.contains('a'),
                meta: mods.contains('m'),
            },
        }
    }

    /// A Latin letter key on a QWERTY layout.
    fn letter(c: char, mods: &str) -> KeyPress {
        press(c.to_ascii_uppercase() as u8, Some(c), mods)
    }

    // shortcuts.test.ts, "matchNoteShortcut": the cases of `it.each` for Windows.
    #[test]
    fn note_shortcuts_on_windows() {
        use NoteAction::*;
        assert_eq!(match_note_shortcut(&letter('n', "c")), Some(NewNote));
        assert_eq!(match_note_shortcut(&letter('b', "c")), Some(Bold));
        assert_eq!(match_note_shortcut(&letter('i', "c")), Some(Italic));
        assert_eq!(match_note_shortcut(&letter('x', "cs")), Some(Strike));
        // Lists need Shift; with Shift a German layout types "(" and ")" there.
        assert_eq!(
            match_note_shortcut(&press(b'8', Some('8'), "cs")),
            Some(Bullet)
        );
        assert_eq!(
            match_note_shortcut(&press(b'9', Some('9'), "cs")),
            Some(Task)
        );
        assert_eq!(match_note_shortcut(&press(0x1b, None, "")), Some(Leave));
    }

    // "leaves everything else to the editor".
    #[test]
    fn everything_else_belongs_to_the_editor() {
        let none = [
            letter('b', ""),
            letter('b', "s"),
            letter('x', "c"),
            letter('b', "cs"),
            // AltGr is Ctrl+Alt on Windows: it types characters, never a shortcut.
            letter('b', "ca"),
            letter('b', "m"),
            letter('b', "cm"),
            press(0x1b, None, "s"),
            letter('a', "c"),
            letter('z', "c"),
            press(b'8', Some('8'), "c"),
            press(b'8', Some('8'), "ca"),
            press(b'8', Some('8'), "cas"),
        ];
        for p in none {
            assert_eq!(match_note_shortcut(&p), None, "{p:?}");
        }
    }

    // "follows the letter the layout types, so Dvorak finds its own B".
    #[test]
    fn dvorak_finds_its_own_letters() {
        // Dvorak puts B where QWERTY has N; Windows gives that key the virtual key of B, and the
        // layout types "b". Should the two ever differ, the typed letter wins.
        assert_eq!(
            match_note_shortcut(&press(b'N', Some('b'), "c")),
            Some(NoteAction::Bold)
        );
        assert_eq!(
            match_note_shortcut(&press(b'L', Some('n'), "c")),
            Some(NoteAction::NewNote)
        );
        assert_eq!(
            match_note_shortcut(&press(b'B', Some('x'), "cs")),
            Some(NoteAction::Strike)
        );
        // German QWERTZ: the Z key where QWERTY has Y is undo, nothing of ours.
        assert_eq!(match_note_shortcut(&press(b'Z', Some('z'), "c")), None);
    }

    // "falls back to the key position on layouts without Latin letters".
    #[test]
    fn non_latin_layouts_fall_back_to_the_key() {
        // Russian JCUKEN types "и" on the B key, "ш" on the I key, "ч" on the X key.
        assert_eq!(
            match_note_shortcut(&press(b'B', Some('и'), "c")),
            Some(NoteAction::Bold)
        );
        assert_eq!(
            match_note_shortcut(&press(b'I', Some('ш'), "c")),
            Some(NoteAction::Italic)
        );
        assert_eq!(
            match_note_shortcut(&press(b'X', Some('ч'), "cs")),
            Some(NoteAction::Strike)
        );
        // Greek, AltGr held: still never a shortcut.
        assert_eq!(match_note_shortcut(&press(b'B', Some('β'), "ca")), None);
    }

    // "letterOf": "prefers the typed Latin letter and falls back to the position".
    #[test]
    fn letters_prefer_the_typed_one() {
        assert_eq!(letter_of(&press(b'N', Some('B'), "")), Some('b'));
        assert_eq!(letter_of(&press(b'B', Some('и'), "")), Some('b'));
        // The German ß key (VK_OEM_4) and a digit are no letters.
        assert_eq!(letter_of(&press(0xdb, Some('ß'), "")), None);
        assert_eq!(letter_of(&press(b'8', Some('8'), "")), None);
    }

    #[test]
    fn the_editor_keeps_its_editing_keys() {
        for c in ['a', 'c', 'v', 'x', 'z', 'y'] {
            assert_eq!(editor_key(&letter(c, "c"), false), EditorKey::Pass, "{c}");
        }
        for vk in [vk::PRIOR, vk::DOWN, 0x25, vk::INSERT, vk::DELETE, vk::BACK] {
            assert_eq!(
                editor_key(&press(vk as u8, None, "c"), false),
                EditorKey::Pass
            );
            assert_eq!(
                editor_key(&press(vk as u8, None, "cs"), false),
                EditorKey::Pass
            );
        }
        // Typing, AltGr and the input method go to RichEdit.
        assert_eq!(editor_key(&letter('q', ""), false), EditorKey::Pass);
        assert_eq!(editor_key(&letter('q', "ca"), false), EditorKey::Pass);
        assert_eq!(editor_key(&press(0xe5, None, "c"), false), EditorKey::Pass);
        assert_eq!(editor_key(&press(0x11, None, "c"), false), EditorKey::Pass);
        assert_eq!(editor_key(&letter('z', "cs"), false), EditorKey::Redo);
    }

    #[test]
    fn richedit_formatting_keys_are_swallowed() {
        // Alignment, underline, subscript and spacing would change a look the text does not hold.
        for c in ['e', 'l', 'r', 'j', 'u', 'k'] {
            assert_eq!(
                editor_key(&letter(c, "c"), false),
                EditorKey::Swallow,
                "{c}"
            );
        }
        for d in *b"1250" {
            assert_eq!(editor_key(&press(d, None, "c"), false), EditorKey::Swallow);
        }
        // Ctrl+= and Ctrl+Shift+> (VK_OEM_PLUS, VK_OEM_PERIOD), Ctrl+Shift+A and L.
        assert_eq!(
            editor_key(&press(0xbb, Some('='), "c"), false),
            EditorKey::Swallow
        );
        assert_eq!(
            editor_key(&press(0xbe, Some('.'), "cs"), false),
            EditorKey::Swallow
        );
        assert_eq!(editor_key(&letter('a', "cs"), false), EditorKey::Swallow);
        assert_eq!(editor_key(&letter('l', "cs"), false), EditorKey::Swallow);
        assert_eq!(
            editor_key(&press(b' ', Some(' '), "c"), false),
            EditorKey::Swallow
        );
        assert_eq!(editor_key(&press(9, None, "c"), false), EditorKey::Swallow);
        assert_eq!(
            editor_key(&press(0x0d, None, "c"), false),
            EditorKey::Swallow
        );
    }

    #[test]
    fn list_keys_and_shortcuts_reach_the_editor() {
        assert_eq!(
            editor_key(&letter('b', "c"), false),
            EditorKey::Note(NoteAction::Bold)
        );
        assert_eq!(
            editor_key(&press(9, None, ""), false),
            EditorKey::Indent { outdent: false }
        );
        assert_eq!(
            editor_key(&press(9, None, "s"), false),
            EditorKey::Indent { outdent: true }
        );
        assert_eq!(editor_key(&press(0x0d, None, ""), false), EditorKey::Enter);
        assert_eq!(
            editor_key(&press(0x0d, None, "s"), false),
            EditorKey::LineBreak
        );
        assert_eq!(editor_key(&press(8, None, ""), false), EditorKey::Backspace);
        // A read-only note keeps RichEdit's handling, which changes nothing there.
        assert_eq!(editor_key(&press(0x0d, None, ""), true), EditorKey::Pass);
        assert_eq!(editor_key(&press(8, None, ""), true), EditorKey::Pass);
        assert_eq!(
            editor_key(&press(0x1b, None, ""), true),
            EditorKey::Note(NoteAction::Leave)
        );
    }

    #[test]
    fn the_head_walks_with_tab_and_presses_with_enter_and_space() {
        assert_eq!(head_key(&press(9, None, "")), HeadKey::Next);
        assert_eq!(head_key(&press(9, None, "s")), HeadKey::Previous);
        assert_eq!(head_key(&press(9, None, "c")), HeadKey::Pass);
        assert_eq!(head_key(&press(0x0d, None, "")), HeadKey::Activate);
        assert_eq!(head_key(&press(b' ', Some(' '), "")), HeadKey::Activate);
        assert_eq!(head_key(&press(b' ', Some(' '), "s")), HeadKey::Pass);
        assert_eq!(
            head_key(&press(0x28, None, "")),
            HeadKey::Open { last: false }
        );
        assert_eq!(
            head_key(&press(0x26, None, "")),
            HeadKey::Open { last: true }
        );
        assert_eq!(head_key(&press(0x28, None, "s")), HeadKey::Pass);
        assert_eq!(
            head_key(&letter('n', "c")),
            HeadKey::Note(NoteAction::NewNote)
        );
        assert_eq!(
            head_key(&press(0x1b, None, "")),
            HeadKey::Note(NoteAction::Leave)
        );
        assert_eq!(head_key(&letter('q', "")), HeadKey::Pass);
    }

    #[test]
    fn menu_keys_follow_the_wai_aria_names() {
        let key = |vk: u8, c: Option<char>, mods: &str| menu_key(&press(vk, c, mods)).0;
        assert_eq!(key(0x26, None, ""), MenuKey::ArrowUp);
        assert_eq!(key(0x28, None, ""), MenuKey::ArrowDown);
        assert_eq!(key(0x25, None, ""), MenuKey::ArrowLeft);
        assert_eq!(key(0x27, None, ""), MenuKey::ArrowRight);
        assert_eq!(key(0x24, None, ""), MenuKey::Home);
        assert_eq!(key(0x23, None, ""), MenuKey::End);
        assert_eq!(key(0x21, None, ""), MenuKey::PageUp);
        assert_eq!(key(0x22, None, ""), MenuKey::PageDown);
        assert_eq!(key(0x0d, None, ""), MenuKey::Enter);
        assert_eq!(key(0x1b, None, ""), MenuKey::Escape);
        assert_eq!(key(0x09, None, ""), MenuKey::Tab);
        assert_eq!(key(b' ', Some(' '), ""), MenuKey::Space);
        // A letter is what the layout types there: "к" on the Russian K key.
        assert_eq!(key(b'K', Some('k'), ""), MenuKey::Char('k'));
        assert_eq!(key(b'K', Some('к'), ""), MenuKey::Char('к'));
        assert_eq!(key(0x71, None, ""), MenuKey::Other);
        let (_, mods) = menu_key(&press(0x09, None, "s"));
        assert!(mods.shift);
    }

    // "shortcutLabel" for Windows.
    #[test]
    fn labels_name_the_keys_in_the_language() {
        let de = Translator::new(Language::De);
        let en = Translator::new(Language::En);
        assert_eq!(
            shortcut_label(NoteAction::Bold, de).as_deref(),
            Some("Strg+B")
        );
        assert_eq!(
            shortcut_label(NoteAction::Strike, de).as_deref(),
            Some("Strg+Umschalt+X")
        );
        assert_eq!(
            shortcut_label(NoteAction::NewNote, en).as_deref(),
            Some("Ctrl+N")
        );
        assert_eq!(
            shortcut_label(NoteAction::Bullet, de).as_deref(),
            Some("Strg+Umschalt+8")
        );
        assert_eq!(shortcut_label(NoteAction::Leave, en), None);
    }
}
