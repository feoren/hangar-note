//! The names that make the native app a single instance, and the format in which a second start
//! hands its arguments to the first one.
//!
//! The names must never collide with the installed Tauri app (identifier
//! `com.feoren.hangar-note`): its single instance plugin uses `<identifier>-sim` for the mutex
//! and `<identifier>-sic` / `-siw` for its window. While both apps exist they run side by side,
//! so the native app has names of its own.

/// The named mutex, in the session namespace: one instance per signed-in user and session.
pub const MUTEX_NAME: &str = r"Local\com.feoren.hangar-note.win.instance";

/// The class of the hidden message-only window that receives a second start's arguments.
pub const RECEIVER_CLASS: &str = "com.feoren.hangar-note.win.receiver";

/// `COPYDATASTRUCT::dwData` of a forwarded start ("HNW" and format version 1), so a stray
/// `WM_COPYDATA` from another program is ignored.
pub const COPYDATA_KIND: usize = 0x484e_5701;

/// The largest payload accepted, in UTF-16 units; a command line is limited to 32767 units.
pub const MAX_FORWARD_UNITS: usize = 32_768;

/// Encodes the arguments as UTF-16, each one terminated by a NUL.
pub fn encode_args(args: &[String]) -> Vec<u16> {
    let mut out = Vec::new();
    for arg in args {
        out.extend(arg.encode_utf16());
        out.push(0);
    }
    out
}

/// Decodes what `encode_args` wrote. `None` for a payload that is too large, does not end with a
/// NUL or is not valid UTF-16: it came from somewhere else and is dropped whole.
pub fn decode_args(data: &[u16]) -> Option<Vec<String>> {
    if data.len() > MAX_FORWARD_UNITS {
        return None;
    }
    if data.is_empty() {
        return Some(Vec::new());
    }
    let body = data.strip_suffix(&[0])?;
    body.split(|&u| u == 0)
        .map(|part| String::from_utf16(part).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAURI_IDENTIFIER: &str = "com.feoren.hangar-note";

    #[test]
    fn names_differ_from_the_tauri_app() {
        let tauri: Vec<String> = ["sim", "sic", "siw"]
            .iter()
            .map(|s| format!("{TAURI_IDENTIFIER}-{s}"))
            .collect();
        let mutex = MUTEX_NAME.trim_start_matches(r"Local\");
        for name in [mutex, RECEIVER_CLASS] {
            assert!(
                !tauri.iter().any(|t| t.eq_ignore_ascii_case(name)),
                "{name}"
            );
            // Not a name Tauri derives from its identifier either.
            assert!(!name.starts_with(&format!("{TAURI_IDENTIFIER}-")), "{name}");
        }
        assert_ne!(mutex, RECEIVER_CLASS);
    }

    #[test]
    fn mutex_lives_in_the_session_namespace() {
        assert!(MUTEX_NAME.starts_with(r"Local\"));
        // Kernel object names may not contain a backslash after the namespace.
        assert!(!MUTEX_NAME[r"Local\".len()..].contains('\\'));
        // Window class names are limited to 256 characters.
        assert!(RECEIVER_CLASS.len() < 256);
    }

    #[test]
    fn args_round_trip() {
        let args = vec![
            "--demo".to_string(),
            r"C:\Users\Jörg Müller\Notizen mit Leerzeichen".to_string(),
            String::new(),
            "日本語".to_string(),
        ];
        assert_eq!(decode_args(&encode_args(&args)), Some(args));
        assert_eq!(decode_args(&encode_args(&[])), Some(Vec::new()));
    }

    #[test]
    fn foreign_payloads_are_dropped() {
        // No terminating NUL.
        assert_eq!(decode_args(&[0x41, 0x42]), None);
        // A lone surrogate.
        assert_eq!(decode_args(&[0xd800, 0]), None);
        // Too large.
        assert_eq!(decode_args(&vec![0x41; MAX_FORWARD_UNITS + 1]), None);
    }
}
