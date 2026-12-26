---
title: "ADR 0014: Updates of the app itself"
type: decision
status: accepted
superseded_by:
tags: [updater, release, version, signing, windows, security]
sources: ["[[updater-code-reading]]"]
created: 2026-11-29
updated: 2026-12-25
---

# ADR 0014: Updates of the app itself

## Context
The owner asked for a way to update Hangar Note (2026-11-29). Until 0.3.0 every update meant
downloading the installer by hand. [[0003-version-scheme]] already fixed the rules for an updater
("Updater rules for the first release"); the owner decided on 2026-11-29 to ship it without an
Authenticode signature for now and to keep the updater key in the release machine's user profile.

## Options
1. **Official `tauri-plugin-updater` on the Rust side only, own commands for the window.**
   Chosen: the plugin checks, downloads, verifies the minisign signature and starts the NSIS
   installer; the window gets no `updater:*` permission.
2. **The plugin's JavaScript API in the window** (as Hangar does). Rejected: a compromised view
   could start or steer an update ([[0003-version-scheme]], last updater rule).
3. **An own HTTPS client and signature check.** Rejected: the code the plugin maintains.
4. **Signing inside `tauri build` (`bundle.createUpdaterArtifacts`).** Rejected for the release
   script: the key and its password would be in the environment of every build script and
   dependency (third-party code), a local `tauri build` would fail without the key, and an
   Authenticode signature added later changes the bytes after the bundler signed them.
   `tauri signer sign --app-version` after the build gives the same `.sig`.

## Decision
- **Plugin.** `tauri-plugin-updater` 2.14 without default features, with `rustls-tls` and
  `system-proxy` (no `zip`: the Windows update is the plain setup.exe). Registered with a default
  comparator (`update::is_newer` of the core) and the installer argument `/R`.
- **Feed.** `plugins.updater.endpoints` is only
  `https://github.com/feoren/hangar-note/releases/latest/download/latest.json`, the asset of
  GitHub's latest regular release; a pre-release is never offered. `requireSignedVersion: true`,
  `windows.installMode: passive`, no `dangerous*` option. The public key lives only in
  `tauri.conf.json` (`plugins.updater.pubkey`, key id `B50B4B4E032A9BB8`).
- **Versions.** `latest.json` announces `X.Y.Z+B`; the app shows `X.Y.Z-B`. `update::is_newer`
  compares major, minor, patch and then the build number as numbers; no build number counts as 0;
  anything with a pre-release part or unreadable is never an update. A rebuild of the same `X.Y.Z`
  with a higher `B` is offered. This matches the plugin's own default, which uses `semver`'s
  `Ord` including the build metadata ([[updater-code-reading]]). Every release still raises
  `X.Y.Z` ([[0003-version-scheme]]; tags are `vX.Y.Z-B` since 0.13.0, before `vX.Y.Z`, which no
  installed copy depends on).
- **When it checks.** In the background 10 s after the start, then at most once a day (the time
  of the last check that went through is `lastUpdateCheck` in `settings.json`; a failed one is
  tried again after an hour), only while "Look for updates automatically" is on (`updateChecks`,
  on by default, read tolerantly, its own command `set_update_checks`). And when the person clicks
  "Check for updates" in the settings or under Help. A failed background check shows nothing.
- **No network without need.** Debug builds reach the update server only with
  `HANGAR_NOTE_UPDATES=1` (like `HANGAR_NOTE_DATA_DIR`), so no test and no development start goes
  to the network; platforms without published updates (all but Windows for now) never check.
  What a check sends: a GET of `latest.json` to `github.com` (GitHub redirects to its download
  host) with the user agent `tauri-plugin-updater/<plugin version>`; the endpoint carries no
  version or other placeholder. README.md and SECURITY.md say so, with where to switch it off.
- **HTTPS only, redirects included.** The updater's client is built with `https_only(true)`
  (`updates::https_only`, passed as `configure_client`, which the plugin also applies to the
  download), so a redirect to `http://` fails; the plugin itself checks only the configured
  endpoint's scheme and merely warns about a plain download URL. The download URL is checked for
  `https://` again before the download (`update::download_allowed`).
- **Bounded download.** The plugin collects the installer in memory without a limit. The app
  counts the chunks and drops the download future as soon as the bytes, or the announced
  `Content-Length`, pass `update::MAX_DOWNLOAD_BYTES` (200 MiB; the installer is a few MiB):
  `update-failed`.
- **Leftovers.** The plugin writes the installer to
  `<temp>/<productName>-<version>-updater-<random>/` and never removes it (the app ends while the
  installer runs from there). Each start removes such folders of Hangar Note that are plain
  folders holding only plain files (no links or reparse points) and older than 15 minutes
  (`update::leftovers`); anything else stays.
- **What the person sees.** The settings section "Updates": the version, one sentence, "Check
  for updates", "Install update X.Y.Z-B" while one is on offer, the switch. The notes area tells a
  found update once as a quiet info with "Install" and a failed installation as an error with
  "Try again"; a failed check only in the settings, which also say quietly when the last check
  went through ("Last checked: 2 hours ago", `lastCheckMs` of the view). The tray menu starts with
  "Install update X.Y.Z-B" while one is on offer. Never a dialog, nothing installs without a
  click.
- **Help > "Check for updates"** (added in 0.6.0, the owner's wish of 2026-12-03). The app menu's
  Help group has the entry only where the view is `enabled` (no debug build, no platform without
  updates), between "Keyboard shortcuts" and "Third-party licenses". It is no second place for
  updates: it opens the settings (`openPlace("settings", shown)`, so an unsaved note that keeps the
  window where it is leaves no request behind), scrolls the section on updates to the top, puts the
  focus on the section (its button is greyed out while the check runs and would drop the focus)
  and starts a check through the same `checkForUpdates` of `src/update.ts` as the section's
  button. While a check or an installation runs (`canCheck` false) it only opens the section. The
  entry is never greyed out and has no shortcut; from settings that are open already it checks
  again, and a later visit to the settings neither scrolls nor checks.
- **Installing.** Download first (the plugin checks the signature and the signed version), then
  every editor saves as on "Quit" (`windows::save_before_update`), but without "Quit anyway": a
  note that cannot save, or does not answer within the reply timeout, comes to the front and the
  update waits (`not-saved`; `replies::update_step`, stricter than `quit_step`). Then the places and
  empty new notes are settled, the plugin's hook runs what the app's end runs (`before_exit`:
  places, Hangar Drive client, the channel's endpoint file) plus Tauri's cleanup, and the NSIS
  installer starts with `/P /UPDATE /R`. The app's own `restart_after_install` is off, so the
  installer restarts the new version without the arguments of this run (a `capture` or `new` would
  otherwise run again). Should starting the installer fail after the hook ran (tray and plugins
  are gone by then), the app starts its own program again without arguments, without a shell and
  with this run's environment (`update::plain_start_command`), and ends; `AppHandle::restart`
  would pass this run's arguments again.
- **Fixed codes.** `update-offline` (any transport failure), `update-failed`, `update-signature`
  (any signature or signed-version failure, never installed), `update-none`, `update-off`,
  `not-saved`; each with one calm sentence in all 12 languages.
- **Commands** (window `hub` only): `update_status`, `check_update`, `install_update`,
  `set_update_checks`; event `update-changed` with the view.
- **Release.** `tools/release.py --version` refuses to start without the key file in a
  folder of the release machine's user profile (named in `tools/release.py`, never read by the
  script) and its password,
  the generic credential `hangar-note-updater` in the Windows Credential Manager (read with
  `CredReadW`, given only to the signer, never printed or written), and refuses a password in the
  shell's environment. After the build it runs `tauri signer sign --app-version X.Y.Z+B` with
  `TAURI_SIGNING_PRIVATE_KEY_PATH` (the signer takes no path in `TAURI_SIGNING_PRIVATE_KEY`,
  [[updater-code-reading]]), checks key id and signed version, verifies the signature
  cryptographically with `src-tauri/examples/verify_update_sig.rs` (minisign-verify, the crate
  and call of the plugin, built before anything changes and run only with its hash unchanged;
  taken over from Hangar), and writes the `.sig` and
  `latest.json` (version, the English changelog items as notes, `pub_date` in UTC, and under
  `windows-x86_64` the signature and the GitHub download URL of the installer). Both are uploaded
  with the installer and `SHA256SUMS.txt`, `latest.json` last; publishing checks them against
  each other and the public key again and runs the verifier once more before uploading.
  `SHA256SUMS.txt` keeps listing the installer only.
- **Without Authenticode for now** (owner's decision): the update installer is signed only with
  the updater key. SmartScreen should not check an installer the app starts itself
  (see the open question below), but a first download by hand still gets its warning and shows no publisher;
  the release notes keep the `SHA256SUMS.txt` hint.

## Consequences
- 0.4.0 is the first version that updates itself; 0.3.0 and older are updated once by hand.
  Releases from 0.4.0 on must carry the `.sig` and `latest.json` (`needs_updater_files`).
- Losing the key or its password means no installed copy can be updated again without a manual
  install of a build with a new public key. The key lives outside the repository and outside any
  synced folder; a backup of both belongs to the owner.
- The plugin adds rustls with ring, hyper-rustls, rustls-platform-verifier, minisign-verify,
  infer and tempfile to the Windows build (reqwest, semver, time were in the tree already).
- `cargo deny` looks at every target and found `webpki-root-certs` 1.0.12 (Mozilla's root
  certificates as data, `CDLA-Permissive-2.0`), which rustls-platform-verifier 0.7.1 names only
  for `wasm32` targets; it is never built for Windows, macOS or Linux
  (`cargo tree --target x86_64-pc-windows-msvc -i webpki-root-certs` prints nothing).
  `src-tauri/deny.toml` allows that license for that crate alone; the owner decides whether that
  stays (the alternative, the plugin's `native-tls`, means OpenSSL on Linux).

> [!question] Unverified
> - A real update from an installed 0.4.0 to a later build has not run yet (needs two published
>   releases); same for the passive installer's restart without `/ARGS` and the Start menu
>   shortcut hook in update mode.
> - Whether Windows SmartScreen or Smart App Control blocks an unsigned installer started by the
>   app (Mark of the Web is not set on a file the app wrote itself, so SmartScreen should not
>   ask; Smart App Control may still refuse unsigned programs).

## Evidence
- [[updater-code-reading]] (plugin 2.14.1, semver 1.0.28, NSIS template and signer of CLI 2.12.6).
- Code: `crates/hangar-note-core/src/update.rs` (versions, schedule, network gate, states, codes,
  tests), `crates/hangar-note-core/src/settings.rs` (`updateChecks`, `lastUpdateCheck`),
  `src-tauri/src/updates.rs`, `src-tauri/src/tray.rs`, `src-tauri/src/windows.rs`
  (`save_before_update`), `src/update.ts`, `src/UpdateSection.tsx`, `src/appMenuItems.ts`
  (`helpItems`), `src/securityConfig.test.ts`
  (endpoint, key, no updater permission), `tools/release.py`, `tools/test_release.py`,
  `src-tauri/examples/verify_update_sig.rs` (throwaway test vectors).
- tauri-plugin-updater 2.14.1 (read 2026-11-29): `src/updater.rs:42` (user agent
  `CARGO_PKG_NAME/CARGO_PKG_VERSION`), `:427` (`configure_client`, also used by `download`),
  `:819-889` (`download` collects every chunk into one `Vec`, no limit), `:1130-1192`
  (`make_temp_dir` with the prefix `<app name>-<version>-updater-`, `.keep()`, and
  `write_to_temp`); rustls-platform-verifier 0.7.1 `Cargo.toml` (webpki-root-certs only under
  `cfg(target_arch = "wasm32")` and as a dev-dependency); reqwest 0.13.5
  `ClientBuilder::https_only`.
