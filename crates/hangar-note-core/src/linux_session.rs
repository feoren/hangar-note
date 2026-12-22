//! What the app decides from a Linux desktop session's environment (ADR 0035). Pure: the
//! callers read the variables, so every rule is tested on any platform.
//!
//! Hangar Note runs through X11 on Linux, under Wayland through XWayland: a Wayland program can
//! neither set nor read where its windows lie, and sticky notes depend on both. GTK takes the
//! backend from `GDK_BACKEND`, so the app sets it first thing in `main`, before any thread runs.

use std::ffi::OsStr;
#[cfg(unix)]
use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether `main` set `GDK_BACKEND` itself (see [`should_force_x11`]), as opposed to the person.
static X11_SET_BY_APP: AtomicBool = AtomicBool::new(false);

/// `main` calls this once it set `GDK_BACKEND` itself.
pub fn mark_x11_set_by_app() {
    X11_SET_BY_APP.store(true, Ordering::Relaxed);
}

/// Whether `main` set `GDK_BACKEND` itself.
pub fn x11_set_by_app() -> bool {
    X11_SET_BY_APP.load(Ordering::Relaxed)
}

/// The value `GDK_BACKEND` gets.
pub const X11_BACKEND: &str = "x11";

/// Whether `main` sets `GDK_BACKEND=x11`: only when the person did not choose a backend
/// themselves (a set, non-empty variable stays as it is) and an X server can be reached
/// (`DISPLAY` is set; XWayland provides it in a Wayland session). Without one, GTK keeps its own
/// choice, so a desktop that has Wayland alone still starts the app, with the limits ADR 0035
/// names.
pub fn should_force_x11(gdk_backend: Option<&OsStr>, display: Option<&OsStr>) -> bool {
    let set = |value: Option<&OsStr>| value.is_some_and(|value| !value.is_empty());
    !set(gdk_backend) && set(display)
}

/// How reliably the desktop delivers a key combination the app registered for the whole system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// X11 session: the grab sees every key press.
    Reliable,
    /// A Wayland session or no X server: `global-hotkey` 0.8.0 grabs keys on the X server only. In
    /// XWayland that grab sees a key press only while a window of an X11 program has the focus,
    /// and without any X server the registration reports success and grabs nothing.
    Unreliable,
}

/// The delivery of global key combinations from the session's `XDG_SESSION_TYPE`,
/// `WAYLAND_DISPLAY` and `DISPLAY`.
pub fn delivery(
    session_type: Option<&OsStr>,
    wayland_display: Option<&OsStr>,
    display: Option<&OsStr>,
) -> Delivery {
    let wayland = session_type.is_some_and(|value| value.eq_ignore_ascii_case("wayland"))
        || wayland_display.is_some_and(|value| !value.is_empty());
    let x11 = display.is_some_and(|value| !value.is_empty());
    if wayland || !x11 {
        Delivery::Unreliable
    } else {
        Delivery::Reliable
    }
}

/// What one variable of a child process becomes: removed (`None`) or set to the value.
#[cfg(unix)]
pub type Fix = (OsString, Option<OsString>);

/// The changes a helper program the app starts (the file manager, the browser, git, a sister app)
/// needs so it does not inherit what the app set for itself: the `GDK_BACKEND=x11` that `main`
/// set (`x11_set_by_app`; a backend the person chose stays), and, when this run is an AppImage,
/// what its runtime and the GTK hook of the image put into the environment: the runtime's own
/// variables, `GTK_THEME` (the image's GTK hook always sets it, to `Adwaita:light` or
/// `Adwaita:dark`, so inside the image it is never the person's own), and the entries below the image's mount point in every list
/// of paths (`XDG_DATA_DIRS`, `GTK_PATH`, `GSETTINGS_SCHEMA_DIR` and the like), which would make
/// the helper load the image's bundled modules, or none once the image is unmounted.
///
/// An AppImage counts only when `APPIMAGE` is set, `APPDIR` is an absolute path other than `/` and
/// `exe` (the app's own executable, a resolved path) lies below it: an `APPDIR=/usr` inherited
/// from some other program must not strip `/usr/bin` from every child's `PATH`. `real_appdir` is
/// `APPDIR` with its links resolved (`/tmp` may be a link): `exe` is compared with it, and the
/// entries below either form of the path are taken out.
#[cfg(unix)]
pub fn child_environment_fixes(
    inherited: &[(OsString, OsString)],
    exe: Option<&std::path::Path>,
    x11_set_by_app: bool,
    real_appdir: Option<&std::path::Path>,
) -> Vec<Fix> {
    use std::os::unix::ffi::OsStrExt as _;
    let value_of = |name: &str| {
        inherited
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_os_str())
    };
    let mut fixes = Vec::new();
    if x11_set_by_app && value_of("GDK_BACKEND") == Some(OsStr::new(X11_BACKEND)) {
        fixes.push((OsString::from("GDK_BACKEND"), None));
    }
    let appdir = value_of("APPDIR")
        .map(|dir| dir.as_bytes())
        .map(|dir| {
            let mut end = dir.len();
            while end > 1 && dir[end - 1] == b'/' {
                end -= 1;
            }
            &dir[..end]
        })
        .filter(|dir| dir.first() == Some(&b'/') && dir.len() > 1);
    let (Some(appdir), Some(_), Some(exe)) = (appdir, value_of("APPIMAGE"), exe) else {
        return fixes;
    };
    let appdir_path = std::path::Path::new(OsStr::from_bytes(appdir));
    if !exe.starts_with(appdir_path) && !real_appdir.is_some_and(|real| exe.starts_with(real)) {
        return fixes;
    }
    let mut mounts: Vec<&OsStr> = vec![OsStr::from_bytes(appdir)];
    if let Some(real) = real_appdir.map(|real| real.as_os_str()) {
        if real.as_bytes() != appdir && real.len() > 1 {
            mounts.push(real);
        }
    }
    for (name, value) in inherited {
        if crate::update::APPIMAGE_VARIABLES
            .iter()
            .any(|own| name.as_bytes() == own.as_bytes())
            || name == "GTK_THEME"
        {
            fixes.push((name.clone(), None));
        } else if !value.is_empty() {
            // An empty value is the person's choice (`SSH_ASKPASS=""` switches something off) and
            // names no mount; it stays as it is.
            if let Some(fixed) = crate::update::value_without_mounts(value, &mounts) {
                fixes.push((name.clone(), fixed));
            }
        }
    }
    fixes
}

/// Applies [`child_environment_fixes`] of this run to `command`; nothing on other platforms. Call
/// it before anything that removes variables (the `GIT_*` ones, a sister app's own): it may set a
/// variable it shortened, and that setting would undo the removal.
pub fn scrub_child(command: &mut std::process::Command) {
    #[cfg(target_os = "linux")]
    {
        let inherited: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        let exe = std::env::current_exe().ok();
        let real_appdir =
            std::env::var_os("APPDIR").and_then(|dir| std::fs::canonicalize(dir).ok());
        for (name, value) in child_environment_fixes(
            &inherited,
            exe.as_deref(),
            X11_SET_BY_APP.load(Ordering::Relaxed),
            real_appdir.as_deref(),
        ) {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = command;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn environment(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect()
    }

    #[cfg(unix)]
    const IMAGE: &[(&str, &str)] = &[
        ("APPIMAGE", "/home/me/Hangar Note.AppImage"),
        ("APPDIR", "/tmp/.mount_HangarXyz"),
        ("ARGV0", "hangar-note"),
        ("OWD", "/home/me"),
        ("GTK_THEME", "Adwaita:dark"),
        ("GDK_BACKEND", "x11"),
        (
            "XDG_DATA_DIRS",
            "/tmp/.mount_HangarXyz/usr/share:/usr/local/share:/usr/share",
        ),
        ("GTK_PATH", "/tmp/.mount_HangarXyz/usr/lib/gtk-3.0"),
        ("PATH", "/usr/bin:/bin"),
        ("LANG", "de_DE.UTF-8"),
    ];

    #[cfg(unix)]
    fn fixed(
        pairs: &[(&str, &str)],
        exe: &str,
        by_app: bool,
    ) -> std::collections::HashMap<String, Option<String>> {
        child_environment_fixes(
            &environment(pairs),
            Some(std::path::Path::new(exe)),
            by_app,
            None,
        )
        .into_iter()
        .map(|(name, value)| {
            (
                name.into_string().unwrap(),
                value.map(|value| value.into_string().unwrap()),
            )
        })
        .collect()
    }

    #[cfg(unix)]
    #[test]
    fn helpers_do_not_inherit_what_the_app_or_its_image_set_for_itself() {
        let fixes = fixed(IMAGE, "/tmp/.mount_HangarXyz/usr/bin/hangar-note", true);
        for name in [
            "APPIMAGE",
            "APPDIR",
            "ARGV0",
            "OWD",
            "GTK_THEME",
            "GDK_BACKEND",
            "GTK_PATH",
        ] {
            assert_eq!(fixes[name], None, "{name}");
        }
        assert_eq!(
            fixes["XDG_DATA_DIRS"].as_deref(),
            Some("/usr/local/share:/usr/share")
        );
        assert!(!fixes.contains_key("PATH"));
        assert!(!fixes.contains_key("LANG"));
    }

    #[cfg(unix)]
    #[test]
    fn a_variable_set_to_nothing_on_purpose_stays() {
        let inherited = [
            ("APPIMAGE", "/home/me/Hangar Note.AppImage"),
            ("APPDIR", "/tmp/.mount_HangarXyz"),
            ("SSH_ASKPASS", ""),
            ("GIT_ASKPASS", ""),
            ("PATH", "/usr/bin::/bin"),
        ];
        let fixes = fixed(
            &inherited,
            "/tmp/.mount_HangarXyz/usr/bin/hangar-note",
            false,
        );
        assert!(!fixes.contains_key("SSH_ASKPASS"));
        assert!(!fixes.contains_key("GIT_ASKPASS"));
        // A list without a mount entry is not rewritten (its empty entry is meaningful).
        assert!(!fixes.contains_key("PATH"));
    }

    #[cfg(unix)]
    #[test]
    fn the_theme_the_image_hook_set_goes_in_each_of_its_forms() {
        for theme in ["Adwaita:light", "Adwaita:dark", ""] {
            let inherited = [
                ("APPIMAGE", "/home/me/Hangar Note.AppImage"),
                ("APPDIR", "/tmp/.mount_HangarXyz"),
                ("GTK_THEME", theme),
            ];
            let fixes = fixed(
                &inherited,
                "/tmp/.mount_HangarXyz/usr/bin/hangar-note",
                false,
            );
            assert_eq!(fixes["GTK_THEME"], None, "{theme:?}");
        }
    }

    /// git's own variable, shortened to what is left outside the mount: `scrub_child` sets it,
    /// so a caller that removes `GIT_*` variables must do that after it, not before.
    #[cfg(unix)]
    #[test]
    fn a_shortened_git_path_is_set_so_the_removal_must_come_after_it() {
        let inherited = [
            ("APPIMAGE", "/home/me/Hangar Note.AppImage"),
            ("APPDIR", "/tmp/.mount_HangarXyz"),
            (
                "GIT_EXEC_PATH",
                "/tmp/.mount_HangarXyz/usr/lib/git-core:/usr/lib/git-core",
            ),
        ];
        let fixes = fixed(
            &inherited,
            "/tmp/.mount_HangarXyz/usr/bin/hangar-note",
            false,
        );
        assert_eq!(fixes["GIT_EXEC_PATH"].as_deref(), Some("/usr/lib/git-core"));
    }

    #[cfg(unix)]
    #[test]
    fn a_mount_below_a_link_is_found_through_its_resolved_path() {
        // APPDIR names /tmp/..., a link to /private/tmp; the executable path is the resolved one.
        let inherited = environment(&[
            ("APPIMAGE", "/home/me/Hangar Note.AppImage"),
            ("APPDIR", "/tmp/.mount_HangarXyz"),
            (
                "XDG_DATA_DIRS",
                "/private/tmp/.mount_HangarXyz/usr/share:/usr/share",
            ),
        ]);
        let exe = std::path::Path::new("/private/tmp/.mount_HangarXyz/usr/bin/hangar-note");
        let without = child_environment_fixes(&inherited, Some(exe), false, None);
        assert!(without.is_empty(), "not recognized as the image's mount");
        let real = std::path::Path::new("/private/tmp/.mount_HangarXyz");
        let fixes: std::collections::HashMap<_, _> =
            child_environment_fixes(&inherited, Some(exe), false, Some(real))
                .into_iter()
                .map(|(name, value)| (name.into_string().unwrap(), value))
                .collect();
        assert_eq!(fixes["APPDIR"], None);
        assert_eq!(
            fixes["XDG_DATA_DIRS"].as_deref().and_then(|v| v.to_str()),
            Some("/usr/share")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_backend_the_person_chose_stays() {
        // Not an AppImage run, `main` did not set it: nothing changes.
        let plain = [("GDK_BACKEND", "x11"), ("XDG_DATA_DIRS", "/usr/share")];
        assert!(fixed(&plain, "/usr/bin/hangar-note", false).is_empty());
        // `main` set it: it goes, also outside an AppImage.
        let fixes = fixed(&plain, "/usr/bin/hangar-note", true);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes["GDK_BACKEND"], None);
        // Another value is the person's own even when `main` forced x11 (it cannot be ours).
        assert!(fixed(&[("GDK_BACKEND", "wayland")], "/usr/bin/x", true).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn an_inherited_appdir_of_another_program_changes_nothing() {
        // The app does not run from that mount: an APPDIR and APPIMAGE left in the environment by
        // a parent must not touch the children's PATH or anything else.
        let inherited = [
            ("APPIMAGE", "/home/me/Other.AppImage"),
            ("APPDIR", "/usr"),
            ("PATH", "/usr/bin:/bin"),
            // Outside an AppImage run a theme is the person's own.
            ("GTK_THEME", "Adwaita:dark"),
        ];
        assert!(fixed(&inherited, "/opt/hangar-note/hangar-note", false).is_empty());
        // `/` as APPDIR would make every path count as inside.
        let root = [("APPIMAGE", "/x"), ("APPDIR", "/"), ("PATH", "/usr/bin")];
        assert!(fixed(&root, "/usr/bin/hangar-note", false).is_empty());
        // No APPIMAGE: not an image.
        let no_image = [("APPDIR", "/tmp/.mount_A"), ("PATH", "/tmp/.mount_A/bin")];
        assert!(fixed(&no_image, "/tmp/.mount_A/usr/bin/x", false).is_empty());
    }

    fn os(text: &str) -> Option<&OsStr> {
        Some(OsStr::new(text))
    }

    #[test]
    fn x11_is_forced_only_where_it_exists_and_nobody_chose() {
        assert!(should_force_x11(None, os(":0")));
        // An empty variable is no choice.
        assert!(should_force_x11(os(""), os(":1")));
        // The person's own choice stays, also a Wayland one.
        assert!(!should_force_x11(os("wayland"), os(":0")));
        assert!(!should_force_x11(os("x11"), os(":0")));
        // No X server: GTK keeps its own choice so the app can still start.
        assert!(!should_force_x11(None, None));
        assert!(!should_force_x11(None, os("")));
    }

    #[test]
    fn global_keys_are_reliable_only_in_an_x11_session() {
        assert_eq!(delivery(os("x11"), None, os(":0")), Delivery::Reliable);
        assert_eq!(delivery(None, None, os(":0")), Delivery::Reliable);
        assert_eq!(
            delivery(os("wayland"), os("wayland-0"), os(":0")),
            Delivery::Unreliable
        );
        assert_eq!(
            delivery(os("Wayland"), None, os(":0")),
            Delivery::Unreliable
        );
        // XWayland without the session type set (a nested compositor).
        assert_eq!(
            delivery(None, os("wayland-1"), os(":0")),
            Delivery::Unreliable
        );
        assert_eq!(delivery(os("x11"), None, None), Delivery::Unreliable);
        assert_eq!(delivery(None, None, os("")), Delivery::Unreliable);
    }
}
