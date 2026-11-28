//! The keys the pure keyboard rules read, without a platform's key codes: the window turns its
//! virtual keys into these (the frontend reads `KeyboardEvent.key`).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Home,
    End,
    PageUp,
    PageDown,
    Enter,
    Escape,
    Tab,
    Space,
    /// A printable character other than the space bar (a first letter for type-ahead).
    Char(char),
    /// Any other key (F2, Delete, ...).
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    /// The Windows key (macOS: Command), `metaKey`.
    pub meta: bool,
}

impl Modifiers {
    pub const NONE: Self = Self {
        shift: false,
        ctrl: false,
        alt: false,
        meta: false,
    };
    pub const SHIFT: Self = Self {
        shift: true,
        ..Self::NONE
    };
    pub const CTRL: Self = Self {
        ctrl: true,
        ..Self::NONE
    };
    pub const ALT: Self = Self {
        alt: true,
        ..Self::NONE
    };

    /// Ctrl, Alt or the Windows key, which turn a key into a shortcut.
    pub fn command(self) -> bool {
        self.ctrl || self.alt || self.meta
    }
}
