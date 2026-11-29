//! The title of a sticky window, for the taskbar and Alt+Tab. Its cases came along from
//! `src-tauri/src/windows.rs`.

/// The name a window carries for the taskbar and Alt+Tab.
pub const APP_NAME: &str = "Hangar Note";

/// Longest note title in a sticky window's title, in characters.
pub const WINDOW_TITLE_CHARS: usize = 60;

/// The title of a sticky window, for the taskbar and Alt+Tab: "<title> · Hangar Note", or
/// "`untitled` · Hangar Note" without a title. Only the note's title, never its text, so the
/// taskbar or a shared screen shows no more than the notes area's list does. Invisible characters
/// are dropped (`naming::without_invisible`: zero-width and format characters, the direction
/// marks among them, which could reorder or hide what the taskbar shows; security review B7;
/// emoji sequences and Persian or Indic spelling keep their joiners, as in the list), control
/// characters (the line and paragraph separators included, `naming::is_title_control`) and runs
/// of white space become one space, and a title longer than
/// [`WINDOW_TITLE_CHARS`] characters is cut to that length, its last one an ellipsis.
pub fn sticky_window_title(title: &str, untitled: &str) -> String {
    let clean = |text: &str| -> String {
        let kept: String = crate::naming::without_invisible(text)
            .chars()
            .map(|c| {
                if crate::naming::is_title_control(c) {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        kept.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let mut name = clean(title);
    if name.is_empty() {
        name = clean(untitled);
    }
    if name.chars().count() > WINDOW_TITLE_CHARS {
        let cut: String = name.chars().take(WINDOW_TITLE_CHARS - 1).collect();
        name = format!("{}…", cut.trim_end());
    }
    if name.is_empty() {
        APP_NAME.to_owned()
    } else {
        format!("{name} · {APP_NAME}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sticky_window_is_titled_after_its_note_only() {
        assert_eq!(
            sticky_window_title("Einkaufen", "Notiz"),
            "Einkaufen · Hangar Note"
        );
        // Without a title the window is named in the chosen language.
        assert_eq!(sticky_window_title("", "Notiz"), "Notiz · Hangar Note");
        assert_eq!(sticky_window_title(" \t\r\n", "Note"), "Note · Hangar Note");
        assert_eq!(sticky_window_title("", ""), "Hangar Note");
        // Direction characters go, control characters part words like spaces.
        assert_eq!(
            sticky_window_title("Plan\r\nB\u{7}\u{202E}gnp.txt\u{2069}", "Note"),
            "Plan B gnp.txt · Hangar Note"
        );
        // The line and paragraph separators part words like control characters (H1).
        assert_eq!(
            sticky_window_title("Plan\u{2028}B\u{2029}\u{2029}C", "Note"),
            "Plan B C · Hangar Note"
        );
        assert_eq!(
            sticky_window_title("\u{2028}\u{2029}", "Note"),
            "Note · Hangar Note"
        );
        // Zero-width and other format characters go as well (B7).
        assert_eq!(
            sticky_window_title("a\u{200B}b", "Note"),
            "ab · Hangar Note"
        );
        assert_eq!(
            sticky_window_title("x\u{2060}y\u{FEFF}z\u{E0041}", "Note"),
            "xyz · Hangar Note"
        );
        assert_eq!(
            sticky_window_title("\u{200B}\u{200D}", "Note"),
            "Note · Hangar Note"
        );
        // A long title is cut to 60 characters, the last one an ellipsis.
        let long = sticky_window_title(&"x".repeat(200), "Note");
        let name = long.strip_suffix(" · Hangar Note").unwrap();
        assert_eq!(name.chars().count(), WINDOW_TITLE_CHARS);
        assert!(name.ends_with('…'));
        let exact = "ä".repeat(WINDOW_TITLE_CHARS);
        assert_eq!(
            sticky_window_title(&exact, "Note"),
            format!("{exact} · Hangar Note")
        );
    }
}
