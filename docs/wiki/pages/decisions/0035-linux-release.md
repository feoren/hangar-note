---
title: "ADR 0035: Linux x64 beta, first stage"
type: decision
status: proposed
superseded_by:
tags: [linux, release, appimage, deb, updater, tray, wayland, x11, clipboard, ci]
sources: ["[[linux-ci-dry-run]]"]
created: 2026-12-20
updated: 2026-12-20
---

# ADR 0035: Linux x64 beta, first stage

## Context
Hangar Note ships for Windows only. The code builds and tests on Linux in CI since 0.1.0 (the
`check` job, [[linux-ci-dry-run]]) and `bundle.targets` already lists `appimage` and `deb`, but
nothing is bundled, tried or promised. This ADR is the first stage of a Linux beta (x64, AppImage
and .deb), modeled on Hangar's Linux release (its ADR 0013). It changes no promise: README and
changelog stay silent about Linux until the bundles were tried on a real desktop.

What Linux changes for this app:
- **Sticky notes need window positions.** A Wayland program can neither set nor read where its
  windows lie.
- **Tauri's tray sends no click events on Linux** (tauri tray documentation), and a desktop may
  show no tray icons at all (GNOME without the AppIndicator extension).
- **Global key combinations** come from `global-hotkey` 0.8.0.
- **A note from the clipboard** honors the "private" mark of password managers on Windows only.
- **Self-update** exists for one format only: the plugin replaces an AppImage file; it can do
  nothing for a .deb.

## Options
| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| Display server | X11 always, so XWayland under Wayland | window positions, sticky notes work | no native Wayland; global keys limited (below) |
| | native Wayland | the future | no window positioning at all; sticky notes cannot work |
| Signing | updater key as a CI secret | one step | the key in third-party code's reach |
| | signed on the release machine, as for Windows | no key in CI | one more step |
| Tray without a host | hide the window anyway | simple | the app is unreachable |
| | ask the session bus for a host (Hangar's solution) | honest | a D-Bus call |
| Clipboard note on Linux | read the mark `x-kde-passwordManagerHint` | parity with Windows | needs a selection request of our own, unverifiable here |
| | off on Linux | never reads a secret | a function missing |

## Decision
1. **X11 for both packages.** `main` sets `GDK_BACKEND=x11` first thing, before any thread runs,
   only when the person did not set it and `DISPLAY` is set (`linux_session::should_force_x11`).
   Without an X server nothing is forced and the app still starts. Only `main.rs` is relied on:
   the package carries no `GDK_BACKEND` setting of its own (not the .deb's desktop file, not an
   AppImage hook of ours), so a start through another route than `main` is not covered. Hangar's
   ADR 0013 reads a `GDK_BACKEND=x11` in the image's GTK hook; whether that hook sets it in this
   bundle was not checked [UNVERIFIED]. Helpers the app starts (the file manager, the browser,
   git, a sister app) do not inherit the value `main` set (`linux_session::scrub_child`); a
   backend the person set stays.
2. **CI job `linux-bundle`** (`.github/workflows/ci.yml`): ubuntu-22.04 (glibc 2.35), `tauri build
   --bundles appimage,deb`, no signing key, no cache. It checks the contents (the binary, the
   desktop file, `THIRD_PARTY_NOTICES.md`, that the bundler patched the bundle type into the
   binary), prints the highest glibc symbol version, the .deb's `Depends` and the libraries
   linuxdeploy copied into the AppImage, starts the unpacked AppImage under Xvfb with its own
   session bus for 30 s, and uploads the artifact `linux-bundles` (14 days). The .deb's
   dependencies come from the Tauri CLI itself (it adds `libayatana-appindicator3-1` for the tray
   feature); `bundle.linux.deb` sets only the section. The package-content patterns allow a space
   in a name (`Hangar Note.desktop`, `usr/lib/Hangar Note/`) and are tested against `dpkg-deb -c`
   lines (`tools/test_ci_workflow.py`).
   The bundler downloads three tools (AppRun, linuxdeploy, the AppImage plugin) without any check,
   and the plugin's appimagetool a fourth file, the runtime from `AppImage/type2-runtime`
   ("continuous"), and the result is signed later. So the job fetches the three itself into
   `~/.cache/tauri`, and the runtime from the dated release 20251108, checks fixed SHA-256
   values (measured by downloading and hashing without running; the plugin's and the runtime's
   equal the digest GitHub lists), lets the bundler find the tools there and hands the runtime
   over by absolute path (`LDAI_RUNTIME_FILE`). The build log cannot show a download (the bundler
   hides linuxdeploy's output below the debug level), so the finished AppImage is checked: its
   first bytes, as many as the pinned runtime has, must carry the same `type2-runtime/commit/<id>`
   mark as the pinned file (`dd6cebe` for 20251108), else the job fails. After the build AppRun, the plugin and the runtime are checked again
   (linuxdeploy is excepted: the bundler overwrites 3 bytes of it). The plugin's URL is a rolling
   "continuous" release: a new upstream build fails the job until the hash is renewed, on
   purpose. The compiler is a fixed version (`toolchain: 1.100.0`, the one the suite ran on), not
   "stable", so a toolchain release nobody looked at cannot change a bundle that may be
   published; it is raised on purpose. The step summary lists the libraries linuxdeploy copied
   into the AppImage with their SHA-256. The job alone holds `permissions: contents: read,
   id-token: write, attestations: write` (the workflow stays read only) and attests the AppImage
   and the .deb with `actions/attest-build-provenance` (v4.2.2, pinned by commit `4d10147`, read from the
   action's tag through the GitHub API; the action's behavior itself [UNVERIFIED], no run
   yet); `tools/test_ci_workflow.py` holds the permissions, the pin and the fixed version.
3. **Release script.** `tools/release.py` gets `--linux X.Y.Z` and `--complete`; `--version` and
   the Forgejo step stay Windows only and unchanged. The CI run of a commit exists only after that
   commit was pushed to GitHub main, which `--publish github` does as the last step of a release
   today. So a release with Linux has four steps and the script starts no run and pushes only
   where it pushed before:
   1. `--version`, commit, `--publish forgejo` as always.
   2. `--publish github --draft`: pushes main and the tag as always and leaves a draft release
      with the Windows files. The push starts the CI run (the script does not).
   3. Wait for the run. `--linux X.Y.Z` downloads the artifact `linux-bundles` of the push run of
      `ci.yml` on main for the tagged commit (`gh run list` and `gh run download` only; a run that
      is unfinished, red or missing stops the step), checks the build provenance of the AppImage and of the .deb with
      `gh attestation verify` as an argv list (`--repo`, `--signer-workflow
      OWNER/REPO/.github/workflows/ci.yml`, `--source-ref refs/heads/main`, `--source-digest` the
      release commit, `--deny-self-hosted-runners`; `release.verify_linux_attestation`), so the
      updater key never signs, and no release offers, a file that did not come out of this
      repository's CI on main;
      then signs the AppImage like the installer (same
      key, password source and environment), verifies the copy like an installed app, and adds
      `Hangar-Note_<X.Y.Z-B>_amd64.AppImage` with its `.sig` and `Hangar-Note_<X.Y.Z-B>_amd64.deb`
      to the release folder, both bundles to `SHA256SUMS.txt`, and the AppImage to `latest.json`
      next to `windows-x86_64`, under **`linux-x86_64-appimage`**: the updater plugin looks for
      `linux-x86_64-<bundle type>` first, so a plain `linux-x86_64` would offer the AppImage to
      .deb installations, which cannot install it.
   4. `--publish github --release X.Y.Z --complete` checks everything again (hashes, signatures,
      `latest.json` against the files), requires the tag on GitHub and a draft release without
      the Linux files, uploads the Linux files, `SHA256SUMS.txt` and `latest.json` (replaced; the
      draft is invisible), then checks that the draft holds exactly the expected files, the
      installer and its `.sig` included, with the SHA-256 of the checked local files (`digest` in
      `gh release view`, else the REST API through the asset's `apiUrl`), and only then
      publishes. It pushes nothing.
   If the Linux step cannot be finished (the CI run is red or the bundles are bad), the draft
   hangs on GitHub, and a second `--publish github` would stop at the existing tag. The way out
   is `--publish github --release X.Y.Z --complete --windows-only`: it uploads and pushes
   nothing, checks the tag, the draft and that the draft holds exactly the Windows files with
   their hashes, and publishes it. It refuses a release folder that holds the Linux files already
   (`latest.json` names them then). `--linux` takes `--prerelease` and `--allow-unsigned` only to
   print the follow-up command with the flags of the publication; it also refuses an unsigned
   installer without `--allow-unsigned`.
   Further guards: `--linux` builds the signature verifier before it downloads anything and keeps
   the AppImage's hash from the moment it was found through signing and copying; the CI run's own
   `headSha` is compared with the release commit; every `gh` call names the repository as
   `github.com/OWNER/REPO`; the Windows URL in `latest.json` must equal the installer's GitHub
   download URL of the remote's repository before the Linux entry is added next to it.
   A release without Linux publishes as today, with or without `--draft`. Checking the run's
   conclusion means a red unrelated job also blocks Linux; that is deliberate, the release commit
   must be green.
4. **Updater.** Enabled on Linux only when the binary carries the bundle type AppImage
   (`tauri::utils::platform::bundle_type`, the answer the plugin itself uses); the plain AppImage
   file is the update (no `zip` feature needed). The plugin ends nothing on Linux, so after the
   install the app runs what its end runs (`before_exit`, Tauri's cleanup) and starts the new
   file from `$APPIMAGE` through `/bin/sh -c 'sleep 1; exec "$0"'` with the path as `$0`: the
   second lets the old process release the single-instance lock, and no path is ever part of a
   shell text. The old run's AppImage variables and every path below its mount are removed from
   the new process's environment (`update::appimage_restart_command`), read through `vars_os` on
   raw bytes: `vars` panics on a value that is not UTF-8, and this runs after the app was ended
   half way. The plugin writes over whatever path `APPIMAGE` names, and any parent process can
   set that variable, so the updater is enabled only when `APPIMAGE` is an absolute path to a
   regular file (no link) and the running binary lies below an `APPDIR` that
   `/proc/self/mountinfo` lists as a FUSE or squashfs mount (`update::appimage_may_update`);
   `APPDIR` is resolved with `canonicalize` first, as `/tmp` may be a link. The runtime names its
   own program (`squashfuse`) as the mount's source, not the file, so the mount is not tied to
   that exact file; a source that is a path must be the AppImage. An AppImage that cannot update
   itself that way (extract-and-run, a foreign `APPIMAGE`) reports `manual` like the .deb: the
   settings say that updates come through the download page and the new version replaces the
   installation. The restart drops a `GDK_BACKEND=x11` that `main` set itself. A .deb (or .rpm) gets
   `UpdateView.manual`: the settings say that updates come through the download page, and nothing
   is checked.
5. **Tray.** `tray::present` is true only while the desktop has a notification area host: a
   thread asks `org.kde.StatusNotifierWatcher` (`IsStatusNotifierHostRegistered`, zbus, already in
   the tree) every five seconds; a call that gets no answer within two seconds counts as "no
   host". The session bus connection is kept between the looks and made again only after an I/O
   failure of the connection itself (`connection_failed`; an unknown service on a bare desktop is
   none), not every five seconds. Without a host closing the notes area closes it (and the last window quits) instead of
   hiding it out of reach; starting the app again opens it. GNOME switches the AppIndicator
   extension off while the screen is locked, so the same look also asks `org.gnome.ScreenSaver`
   and `org.freedesktop.ScreenSaver` (`GetActive`, same time limit; no answer means not locked):
   during a lock the last conclusion holds, for `present` too. The host counts as lost only after
   two looks in a row without a lock find none (a lock breaks the row), and as back at once
   (`hangar_note_core::host_watch::HostWatch`, a pure state machine with tests). On a real loss, with no window of the
   app visible, the notes area opens normally (`windows::open_hub`). The first look only records,
   so a desktop that never had a host is no loss. Linux sends no
   click events, so "New note" leads the menu there. The system language on Linux comes from
   `LC_ALL`, `LC_MESSAGES`, `LANG` (`Language::from_posix_locale`), no new crate.
6. **Global key combinations** (amends [[0012-one-click-note]]). Read in `global-hotkey` 0.8.0
   (`platform_impl/x11/mod.rs`): the manager is X11 only; `GlobalHotKeyManager::new` always
   succeeds and the grab thread connects on its own (`RustConnection::connect(None)`). Without an X
   server that thread ends silently and `register` still answers `Ok`; under XWayland the grab
   works but sees a key press only while a window of an X11 program has the focus. So on a Wayland
   session or without `DISPLAY` an accepted combination is reported as `unreliable`
   (`ShortcutState::Unreliable`), and the settings say so and name the key bound in the system's
   keyboard settings to this program with the argument `new` as the way (worded so it holds for
   the AppImage, which has no `hangar-note` on the `PATH`, as for the .deb), with the icon in the
   notification area only "if there is one", as a desktop may show none. The list of keys (File,
   Help) names the state too (`keys.unreliable`), as it does for taken and unavailable. The earlier line in ADR 0012
   that Wayland "shows as taken" was wrong: it shows as active; nothing was observed on a real
   Wayland session [UNVERIFIED].
7. **Note from the clipboard stays off on Linux.** The mark of a password manager there is the
   target `x-kde-passwordManagerHint`, which only the clipboard's owner can be asked for through a
   selection request, and under Wayland the clipboard reaches XWayland only while an X11 program
   has the focus. That cannot be read reliably here, and the text is never read unchecked:
   `clip_note::available()` is false, the combination is never registered
   (`ShortcutState::Unavailable`), `clipboard_privacy()` answers "unreadable", and the settings
   say it is not available yet, limited to this function. The app still reads the clipboard in
   one other place: it clears a copied recovery code of a shared project when the clipboard still
   holds it after 60 s (`shared.rs`), which never takes text from the clipboard into a note.
   macOS has the same gap as before (its concealed-type mark is not honored); not changed here.

## Consequences
- The first stage proves the bundles build, start under Xvfb and update; it proves nothing about a
  desktop. Everything below is open for the second stage.
- `THIRD_PARTY_NOTICES.md` lists the crates of the Windows and the Linux build
  ([[0026-third-party-notices]]; `tools/third_party_notices.toml` names both targets) and ships in
  the Linux bundles. **Before a Linux package is published**, the license texts and source
  notices of the system libraries inside the AppImage (GTK, WebKitGTK, GLib, libsoup and the
  like, several under the LGPL) must be included; the CI job lists them in its step summary, and
  they are not crates, so the notices file does not cover them. The .deb names its libraries as
  package dependencies and ships none.
- **Known beta limit:** helper programs of an AppImage started with `GDK_BACKEND=x11` already in
  the environment before `main` (set by the person or by an image hook) inherit it, as nothing
  tells the two apart. `GTK_THEME` is different: the image's GTK hook always sets it (to
  `Adwaita:light` or `Adwaita:dark`), so inside an AppImage run it is removed for helpers whatever
  its value, and left alone outside. The scrub runs before the `GIT_*` removal (git) and
  before the own-variable removal (sister apps), as it may set a variable it shortened.
- **Second stage** (files owned by other work, not changed here): transparency, moving, always on
  top and "see through" of sticky notes (`windows.rs`, `NoteWindow.tsx`, `SharedNoteWindow.tsx`),
  the archive's list behavior on Linux, the clipboard mark through X11 selection requests, and
  whether GNOME's window manager honors positions of undecorated windows.
- **Checked on Linux without a desktop (2026-12-22, WSL Ubuntu, scratch copy on the Linux file
  system):** `clippy --all-targets -D warnings`, `cargo fmt --check` and `cargo test` of the core
  crate and of `src-tauri` pass. On a Windows-mounted drive the Unix permission and lock tests
  fail (the mount reports no real modes); that is the mount, not the code.
- **Hand checks on a real desktop, all [UNVERIFIED] until done:** install the .deb and run the
  AppImage on GNOME and KDE, X11 and Wayland; the tray with and without the AppIndicator
  extension, and that the session bus connection survives (and, after a bus restart, is made
  again); "New note" in the menu; the global keys; a self-update of an AppImage from one build to
  the next, including the restart; the settings texts and the list of keys. On GitHub: the first
  CI run of `linux-bundle` (Xvfb start, SHA-256 pins, the attestation step and `gh attestation
  verify` with exactly these flags), and the libraries' licenses before a package is published.

## Evidence
- `global-hotkey` 0.8.0 `src/platform_impl/x11/mod.rs` (read 2026-12-20): `new`, `register`,
  `events_processor`.
- `tauri-plugin-updater` 2.14.1 `src/updater.rs` (read 2026-12-20): `install_appimage` writes the
  ELF bytes over the AppImage path, `zip` only for `.tar.gz`; `install` documents that Linux needs
  a restart by the caller; the platform key is `{os}-{arch}-{bundle type}` first.
- `tauri-utils` 2.10.4 `src/platform.rs`: `bundle_type` reads the string the bundler patches into
  the binary; unpatched it is `None` outside macOS.
- Hangar's ADR 0013 and its `src-tauri/src/tray.rs` (`desktop_shows_icons`), `.github/workflows/
  ci.yml` job `linux-bundle` and `tools/release.py` `--linux`, read 2026-12-20.
- `gh` 2.108.0 `gh attestation verify --help` (read 2026-12-22): `--signer-workflow`, `--source-ref`,
  `--source-digest`, `--deny-self-hosted-runners`. `actions/attest-build-provenance` v4.2.2: the tag
  names commit `4d101475d8b20a2381f78447822ac1eab6504dd8` (GitHub API, 2026-12-22).
- Tests: `crates/hangar-note-core/src/linux_session.rs`, `host_watch.rs`, `hotkey.rs`, `clip_note.rs`, `update.rs`,
  `i18n.rs` (POSIX locale), `src-tauri/src/tray.rs`, `tools/test_release.py` (`LinuxFilesTest`,
  with dummies: no network, no `gh`, no signer), `tools/test_ci_workflow.py` (`ProvenanceTest`),
  `src/NotesArea.test.tsx` (manual update section, `unreliable` in the list of keys).
