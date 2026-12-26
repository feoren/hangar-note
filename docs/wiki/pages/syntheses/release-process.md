---
title: Release process (tools/release.py)
type: synthesis
tags: [release, version, git-server, github, signing, checksums]
sources: ["[[linux-ci-dry-run]]", "[[updater-code-reading]]"]
created: 2026-11-27
updated: 2026-12-26
---

# Release process

Decision: [[0003-version-scheme]] (version scheme, changelog rules, release script) and
[[0014-updater]] (updates, from 0.4.0 on). Code: `tools/release.py`, tests
`tools/test_release.py`. Modeled on Hangar's release script; the updater signature is made the
same way (`tauri signer sign --app-version` after the build), with the password from the Windows
Credential Manager instead of a prompt.

## Steps

Three separate steps; the script never commits and prints the files to commit.

1. `py -3 tools/release.py --version X.Y.Z [--allow-unsigned] [--dry-run]` (Windows): checks the
   version rules of [[0003-version-scheme]], a clean working tree, build inputs Git does not
   see and the version the README images were rendered with (see "README screenshots"), dates the changelog entry, writes `X.Y.Z+B` (B = `git rev-list --count HEAD`, no base)
   into the four version files and runs `tauri build --bundles nsis`. Then it signs the installer
   for the updater (see "Updater signing" below). The result goes to `release/X.Y.Z-B/`:
   `Hangar-Note_X.Y.Z-B_x64-setup.exe`, its `.sig`, `SHA256SUMS.txt` (the installer only),
   `latest.json` and `BUILD_COMMIT` (the id of the built commit, not uploaded).
   The frontend goes into a temporary folder beside the finished releases, on the repository's
   drive, not into `dist/`: a sync client renamed `dist/index.html` and `dist/assets` during the
   build of 0.12.0, whose program then had no user interface (2026-12-25). After the build the
   script stops if the program lacks a file of the frontend or a file carries a conflict name.
2. Commit the release state as one commit that changes only the version files and the changelog.
3. `py -3 tools/release.py --publish forgejo [--prerelease] [--draft] [--allow-unsigned]`: tags
   `vX.Y.Z-B`, pushes main and the tag to the project's own Git server and creates the release
   there through its API, as a draft until the installer and `SHA256SUMS.txt` are
   attached. The first release, 0.1.0, is planned as an unsigned pre-release:
   `--prerelease --allow-unsigned` (the owner's decision); `--draft` keeps it unpublished until
   it is released there by hand. From 0.2.0 on, releases are regular releases and
   `--prerelease` is used only on request: GitHub and the project's own Git server mark only a regular release as the
   latest one, and with nothing but pre-releases GitHub's Releases box on the repository page
   shows no release at all (seen on 2026-11-28; v0.2.0 was switched to a regular release after
   publishing).
4. Later, after the go for GitHub:
   `py -3 tools/release.py --publish github --release X.Y.Z [--prerelease] [--allow-unsigned]`
   uploads the same files without building again, through `gh release create`. After the
   step for the own Git server the script prints this command with the same `--prerelease` and
   `--allow-unsigned` flags, so a pre-release never becomes GitHub's latest release.
5. `py -3 tools/release.py --next X.Y.Z` starts the upcoming version (files without B, empty
   undated changelog entry).
6. Only when the CI run of the release is red: fix it on main, then
   `py -3 tools/release.py --push-main forgejo` and `--push-main github [--dry-run]`. This pushes
   main alone, without a tag, and so starts a new run. It refuses a release that is not published
   there yet, a main that has moved on elsewhere and, for GitHub, a run on main that is not
   finished. Lints that only fail on Linux and macOS (0.11.0: dead code behind `cfg(windows)`,
   `drop` of a type without `Drop`) show up locally by running clippy and the tests in a Linux
   container before the release.

Releases published before 0.13.0 are tagged `vX.Y.Z`. Those tags stay; every later step
(`--publish github`, `--linux`, `--complete`, `--push-main`) takes the tag that exists for the
version, so it finds both forms.

## Updater signing

- **Before anything changes**, `--version` (also with `--dry-run`) needs the updater key file in
  the release machine's user profile (the path is in `tools/release.py`; the script only looks
  at it, a link or folder is refused) and its password as the generic credential
  `hangar-note-updater` in the Windows Credential Manager (`cmdkey /generic:hangar-note-updater
  /user:release /pass` asks for it). It refuses `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in the
  shell's environment. Missing pieces abort with nothing changed.
- `tauri build` never sees the key (build scripts and dependencies run third-party code) and
  creates no updater artifacts. Afterwards `tauri signer sign --app-version X.Y.Z+B` gets the key
  as `TAURI_SIGNING_PRIVATE_KEY_PATH` (the signer takes no path in `TAURI_SIGNING_PRIVATE_KEY`,
  [[updater-code-reading]]) and the password, without Node settings such as `NODE_OPTIONS`; no
  other process gets either. The installer's hash must hold before and after.
- The signature must name the key id of `plugins.updater.pubkey` and carry `version:X.Y.Z+B` in
  its trusted comment; otherwise nothing is collected. Then the copy under `release/` is verified
  cryptographically as installed copies do it: `src-tauri/examples/verify_update_sig.rs`
  (minisign-verify, the plugin's crate and call; taken over from Hangar) is built with
  `cargo build --locked --offline --example verify_update_sig` before anything changes, its path
  taken from Cargo's JSON report, and run only while its hash is unchanged, without any secret in
  its environment. `--publish` builds and runs it again before uploading.
- `latest.json`: `version` `X.Y.Z+B`, `notes` the English changelog items, `pub_date` in UTC,
  `platforms.windows-x86_64` with the signature and
  `https://github.com/<owner>/<repo>/releases/download/vX.Y.Z-B/<installer>` (owner and
  repository from the remote `github`).
- **Publishing** (both targets) uploads installer, `.sig`, `SHA256SUMS.txt` and `latest.json`,
  read once and checked against each other and the public key; releases before 0.4.0 have
  neither file. Installed copies read only GitHub's latest regular release, so a pre-release is
  never offered as an update.

## Continuous integration

`.github/workflows/ci.yml` runs the check suite of `CONTRIBUTING.md` on `windows-latest`,
`macos-latest` and `ubuntu-latest` for pushes to `main`, pull requests and by hand
(`workflow_dispatch`). It is a check, not a release step: releases are still built locally with
`tools/release.py`.

- **Order:** frontend (`format:check`, `lint`, `test`, `build`) first, because
  `tauri::generate_context!` in `src-tauri` needs `dist/`; then fmt, clippy `-D warnings` and test
  for `crates/hangar-note-core` and `src-tauri`, with `--locked` and `--no-fail-fast`. On Linux and
  macOS the core tests include the POSIX `localtime_r` path of `capture.rs`
  (`the_local_time_is_a_valid_time`), which has no `#[ignore]` and no platform `cfg`.
- **Python tools:** Windows only. Five tests of `tools/` expect Windows paths, links and system
  programs and fail on Linux ([[linux-ci-dry-run]]).
- **Linux packages:** the Debian/Ubuntu list of the Tauri 2 prerequisites
  (https://v2.tauri.app/start/prerequisites/, read on 2026-11-29).
- **Pinning:** every action is pinned to a full commit with the release in a comment; the
  `actions/cache` commit was checked against the tag through the GitHub API. No
  `Swatinem/rust-cache` (LGPL).
- **Cache:** `actions/cache` over the Cargo registry and git database and both `target` folders,
  keyed by OS, the rustc hash of `dtolnay/rust-toolchain` (`cachekey` output) and the hash of both
  `Cargo.lock` files; `CARGO_INCREMENTAL=0` and `CARGO_PROFILE_DEV_DEBUG=0` keep the folders small.
- **Rights:** `contents: read`, `persist-credentials: false`, no secrets; a newer run on the same
  ref cancels the older one.
- **Node:** `package.json` names no Node version, so the workflow uses Node 24 (LTS, satisfies
  every `engines` range in `pnpm-lock.yaml`); pnpm comes from `packageManager`.

> [!question] Unverified
> - No GitHub Actions run has happened yet. Under WSL the core crate failed clippy on Linux
>   (`needless_bool` in `is_link_meta`, [[linux-ci-dry-run]]), fixed in commit 247d150 and clean
>   under WSL since then; macOS has not been checked at all.
> - That `pnpm/action-setup` installs pnpm 12 from `packageManager` and that pnpm 12 works with
>   `actions/setup-node`'s `cache: pnpm` is taken from the actions' `action.yml`, not from a run.

To reproduce the Linux job locally, copy the repository into the WSL file system (for example
with `rsync` to `~/ci/hangar-note`, without `target/` and `node_modules/`, never building under
`/mnt/`) and run the suite there with `DISPLAY` and `WAYLAND_DISPLAY` unset, as on a runner.

## Linux (ADR 0035)

With Linux the release takes four steps, because the CI run that builds the AppImage and the .deb of a commit exists only after that commit was pushed to GitHub main. `--version` and `--publish forgejo` are Windows only and unchanged; a release without Linux publishes as before. With Linux: `--publish github --draft` (the push starts the CI run, the script never starts one), wait for the job `linux-bundle`, `--linux X.Y.Z` (downloads the artifact of the green push run for the tagged commit, signs the AppImage, adds both bundles to the release folder, `SHA256SUMS.txt` and `latest.json` under `linux-x86_64-appimage`), then `--publish github --release X.Y.Z --complete` (uploads the Linux files and the replaced `SHA256SUMS.txt` and `latest.json` to the draft, checks that the draft holds exactly the expected files with their SHA-256, and publishes it). If Linux fails, `--publish github --release X.Y.Z --complete --windows-only` publishes the existing draft with the Windows files alone (no upload, no push). Tests with dummies: `tools/test_release.py`, `LinuxFilesTest`.

## README screenshots

Before the build, `pnpm readme:shots` (`tools/readme-shots/run.mjs`, modeled on Hangar's tool)
renders the README images into `docs/images/` from the real frontend with a mocked backend
(`tools/readme-shots/mock.ts`) in a headless Edge or Chrome: one image per scene and color
scheme, 1296 x 839, at most 300 KB. `--scene <name>` renders single scenes. Temporary files stay
under `tests/.tmp/readme-shots/` and are removed at the end; a running app is never touched.

Current scenes (files `<file>-dark.png` and `<file>-light.png`, since 0.13.0). The first thirteen are
the README's, the hero and its twelve tiles in the order it shows them; the guide shows all but the
hero and `find-replace`, and the last thirteen appear only there. `SCENES` in `run.mjs` lists them in
the same order:

| Scene | File | Shows |
| --- | --- | --- |
| `overview` | `hangar-note` | the README hero: main window in the Hangar look, a pinned note, symbols and two small pictures in the list (ADR 0079, 0080), category pills, color dots, the release checklist open (color on head and edge, no line numbers since ADR 0057) and "Links to this note" under it |
| `side-by-side` | `hangar-note-side-by-side` | three notes in the layout "One large, two stacked": the trip with its map and the frame of the active note, its budget and a packing list (ADR 0071); sidebar folded |
| `sticky` | `hangar-note-sticky` | two sticky notes docked to each other at the edge of a drawn desktop (program window and taskbar in `sticky.html`, only for this scene and `tabs`), one being edited |
| `ask` | `hangar-note-ask` | "Ask your notes" with a question, the answer of a model on this computer and its three sources, the text of the first one open at its tasks (ADR 0070): a note this short goes whole |
| `chat` | `hangar-note-chat` | the AI chat of a note: two lines struck through, two new tasks below them, "Keep" and "Discard" (ADR 0050); sidebar folded |
| `models` | `hangar-note-models` | choosing the chat's model: search, providers with the place the text goes to, and the levels (ADR 0056); sidebar folded |
| `task-board` | `hangar-note-task-board` | the note "Kitchen renovation" as a board, with due dates and a card with subtasks (ADR 0077); sidebar folded |
| `calendar` | `hangar-note-calendar` | the month with its tasks and notes of days, below it the tasks of today, one of them weekly (ADR 0062); chosen over "Today", which leaves most of the window empty |
| `locked` | `hangar-note-locked` | the locked notes after unlocking: list, colors, open note and footer as in the normal view, a lock at every title and "Lock now" (ADR 0053); the page while it is locked is the check scene `locked-unlock` |
| `files` | `hangar-note-files` | the same kitchen note as text: an "Important" box (ADR 0078), four file cards (ADR 0065) and the tasks behind the board; sidebar folded |
| `find-replace` | `hangar-note-find-replace` | find and replace in the open note, four matches marked (ADR 0058); sidebar folded; README only |
| `paper` | `hangar-note-paper` | the Paper look with ten cards placed by hand in fixed and own colors, with symbols and three small pictures, Free chosen beside Fixed and Snap (ADR 0039, 0041) |
| `shared-open` | `hangar-note-shared` | a project's encrypted shared notes under its private notes |
| `images` | `hangar-note-images` | a note with a route map and the handle that changes its size, and with the buttons for the text in it (ADR 0038, 0051); the map is drawn by `routeMap.ts`, which also draws its small picture in the list; the other two small pictures come from `pictures.ts` |
| `format-bar` | `hangar-note-format-bar` | bold words selected with the bar above them, the marks shown only in that line (ADR 0040) |
| `links` | `hangar-note-links` | a project note with `[[Title]]` links and "Links to this note" naming a private and a project note |
| `sums` | `hangar-note-sums` | a budget whose results stand pale behind their `=`, one already written (ADR 0047) |
| `search` | `hangar-note-search` | the quick search window with a word typed and the first hit chosen |
| `search-tasks` | `hangar-note-filters` | `has:tasks` in the notes area's search: the notes with open tasks of two places |
| `colors` | `hangar-note-colors` | the color picker over the settings with its preview in light and dark, the row of colors clear above it and the sidebar folded (ADR 0041) |
| `archive` | `hangar-note-archive` | the archive's page: six finished notes of three places with "Bring back" |
| `to-hangar` | `hangar-note-to-hangar` | the dialog "Send to Hangar" with Hangar's agent sessions |
| `tabs` | `hangar-note-tabs` | one sticky note window with three tabs over the drawn desktop of `sticky` (ADR 0043) |
| `tasks` | `hangar-note-tasks` | "Open tasks" of All notes, one group per due date, with times and a weekly task (ADR 0036, 0046); the mock dates the tasks relative to the scene's day |
| `themes` | `hangar-note-themes` | the settings with their menu and the twelve color themes (ADR 0044, 0045); the light image wears Paper, the dark one Ocean; sidebar folded |
| `selection` | `hangar-note-selection` | five notes selected, their check marks and the selection's bar with their number (ADR 0033, 0055); sidebar folded. The progress of a running action stays the check scene `selection-progress`: the app shows it only from 400 ms on, which five notes do not normally take |

The README shows its images at half width, where the full window is hard to read. `closeUp`
enlarges the open note (`sums`, `images`, `format-bar`), `zoom` renders the whole app in a smaller
window and enlarges it (`side-by-side`, `ask`, `chat`, `models`, `task-board`, `locked`, `files`,
`find-replace`, `paper`, `shared-open`, `colors`, `tasks`, `themes`, `selection`). Most scenes
with the list beside a note make the list 344 px wide (`WIDE_LIST` in `mock.ts`), so no title is cut
off beside its symbol, progress and time. `side-by-side` and `links` keep the usual width for the
notes; a row too narrow for all of it puts progress and time on a line of their own.

Every other scene in `run.mjs` is a check scene (`check: true`): it renders only when named and
only with `--out`, for a look at a change. Since 0.10.0 the check scenes for pasting an image, for
its size and for the format bar on a list are named `images-paste`, `images-size` and
`format-bar-list`. The check scene `quick-search` became the README's `search`, and the filter
search that had this name is `search-tasks`. Since 0.11.0 `images`, `format-bar`, `colors` and
`search` are the guide's alone, since 0.12.0 `sums` too, and since
0.13.0 `tabs`, `tasks`, `themes` and `selection`. The check scenes `locked-...`, `chat-...` and
`tabs-...` show the other states of those features.

The Team level overview (`team`, a check scene) stays out of the README: titles and times alone
leave most of the window empty. Rolled up sticky notes (`rolled-up`) stay out as well: a 36 px
strip does not read in a 1296 x 839 image.

The `categories` check scene holds a real drag: the driver presses the mouse on the row over the
DevTools protocol and moves it onto the pill without letting go (`drag` in `run.mjs`), so the
drop target styles and the dragged title show as they do in the app.

`licenses` times out at its jump step in headless Edge with `prefers-reduced-motion:
no-preference` and passes with `reduce` (own run on 2026-12-03): the smooth scroll over the long
notices stops short of the heading.

> [!question] Unverified
> Whether the smooth scroll of a license reference also stops short in the app's WebView2.

The images show `X.Y.Z-B` with the number of the build that follows them: by default the commits
of `HEAD` plus one, because the commit with the images is the last one before the build (the
release commit may change only the version files and the changelog, so they are not rendered
again afterwards). `--build <number>` names another one. Every image carries that version in a
PNG text chunk, and `--version` (also with `--dry-run`) stops before changing anything when an
image in `docs/images/` shows another version than the build or an image of the screenshot tool
carries none. After any further commit before the build, render again, with `--build` if the new
images go into a commit of their own after it.

## Safety rules carried over from Hangar

- git, node, gh and PowerShell only as absolute programs from PATH, never from the repository or
  the working folder; on Windows only `.exe`.
- git runs without fsmonitor, hooks, filters and tag signing, and without `GIT_*` variables except
  the SSH ones for pushes.
- `tauri build` through node.exe and the CLI's `tauri.js`, never through the `pnpm.cmd` shim; the
  installed CLI must match `pnpm-lock.yaml`.
- No child process sees a variable ending in `_TOKEN` (gh keeps its own), a Tauri signing key
  variable or the `HANGAR_NOTE_*` signing settings. The Authenticode setting reaches Tauri as a
  `--config` file under the git-ignored `release/`, removed after the build.

## Rules added for two targets

- **Never `git push origin`.** origin has two push URLs (the project's own Git server and GitHub). The script pushes
  only to URLs: the fetch URL of origin for the own Git server, the single push URL of the remote `github` for
  GitHub; `push_command` refuses remote names.
- **No redirected push.** Before pushing, the script aborts when a remote is named like a URL, an
  `insteadOf` or `pushInsteadOf` rule mentions the target host or matches the URL, or the
  repository's own config (`.git/config` and every file it includes, read with
  `git config --local --includes`, also from outside the repository) sets `core.sshCommand`,
  `core.askPass` or `credential.*`. After the push, `git push --porcelain` must report exactly the
  expected URL.
- **Own Git server first.** `--publish github` needs the local tag the step for the own Git
  server created and checks that the tagged `tauri.conf.json` carries the built version.
- **Never overwrite.** An existing tag (local or remote) or release of the same `X.Y.Z`, with or
  without build number, aborts.
  If the push fails, the script names the local tag to delete before the next try.
  The token must have push permission (`permissions.push` of the repository) before the tag is
  pushed.
- **The tag names the built source.** The release commit must be exactly one commit after
  `BUILD_COMMIT`, changing only the version files and the changelog.
- **The checked bytes are the uploaded bytes.** `SHA256SUMS.txt` must list exactly the installer;
  links, Windows reparse points and folders outside `release/` are refused. Each file is read once
  and the upload to the own Git server sends those bytes. gh reads the files itself, so their hashes are checked
  right before and after `gh release create`.
- **API access.** HTTPS only, redirects refused, the token only in the `Authorization` header and
  never in output, errors or files. `FORGEJO_URL` and `FORGEJO_TOKEN` come from the environment or
  the git-ignored `.env` (plain `KEY=VALUE`, nothing runs, ` #` starts a comment after an unquoted
  value); without `FORGEJO_URL`, `https://<host of origin>`.
- **Unsigned only on purpose.** Without Authenticode the script refuses to build or publish unless
  `--allow-unsigned` is given; it then warns and adds a line to the release notes asking users to
  check the installer against `SHA256SUMS.txt`.

The release notes are the English items of the changelog entry, because the release pages belong
to the public repository.

> [!note] Deviations from ADR 0003
> Recorded in the addendum of 2026-11-27 in [[0003-version-scheme]]: the installer is published
> as `Hangar-Note_X.Y.Z-B_x64-setup.exe` (hyphen instead of Tauri's space, which becomes `%20` in
> download links), English release notes, and an unsigned build only with `--allow-unsigned`.
> `latest.json` and the updater signature exist since 0.4.0 ([[0014-updater]]).

> [!question] Unverified
> - No release with `.sig` and `latest.json` has been built or published yet; the signer was run
>   only with a throwaway key ([[updater-code-reading]]).
> - The release asset API (`attachment` form field, `name` query) was read from the instance's own
>   API description on 2026-11-27; no release has been created with it yet.
> - `tauri build --bundles nsis` and the installer name `Hangar Note_<version>_x64-setup.exe` are
>   taken from Hangar; confirm both with the first build.
> - That git prints the push URL without user information after `To ` is an assumption; the check
>   accepts both forms.
