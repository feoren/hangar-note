---
title: "ADR 0026: Third-party notices"
type: decision
status: accepted
superseded_by:
tags: [licenses, release, installer, ui, security]
sources: []
created: 2026-12-03
updated: 2026-12-03
---

# ADR 0026: Third-party notices

## Context
A license review on 2026-12-01 found that Hangar Note ships no notices of the third-party code it
contains: the installer carries hundreds of Rust crates and a few dozen npm packages, most under
licenses (MIT, BSD, Apache-2.0, ISC, Unicode-3.0, BSL-1.0, Zlib) that ask for their copyright and
license text to travel with every copy, and five crates under the MPL-2.0, which also asks where
the source code is. `package.json` named no license, although `LICENSE` and both Cargo manifests
say MIT.

What holds already: `src-tauri/deny.toml` keeps the allowlist of licenses for every crate
(security review B9) and is checked with `cargo deny`; there is no such list for npm. The app's
menu has a Help group with "Keyboard shortcuts" (`src/appMenuItems.ts`), the version stands in
the sidebar's header and in the settings' update section.

## Options

**Generating the file.**

| Option | For | Against |
| --- | --- | --- |
| cargo-about (JSON) plus a Python renderer, npm from `pnpm licenses list --prod --json` | cargo-about filters by target and drops dev and build dependencies, finds license files with askalono, picks one license of an `OR` by an accepted list and falls back to a license's standard text; the renderer owns the layout and the determinism | one more tool to install (`cargo install cargo-about --locked`, MIT OR Apache-2.0, Embark Studios) |
| `cargo metadata` plus our own license file search | no new tool | our own SPDX parsing, license file detection and standard texts: the code cargo-about maintains |
| cargo-about's handlebars templates alone | one tool | no npm, no MPL source list, ordering left to the template |

**Showing it in the app.**

| Option | For | Against |
| --- | --- | --- |
| Help > "Third-party licenses", a dialog that reads the bundled file through one new command | one copy of the file in the installer; nothing in the start bundle; the window names no path | a new command and permission |
| The file compiled into the frontend (`?raw` import of a lazy chunk) | no new command | a second copy (about 380 KB) inside the program; the CSP's `connect-src` would not allow a `fetch` of it anyway |
| Open the file with the default program | no rendering | `.md` often has no program on Windows ("How do you want to open this file?"); needs a shell call with a path |

## Decision

**The file.** `tools/third_party_notices.py` writes `THIRD_PARTY_NOTICES.md` in the repository
root:

- Rust: `cargo about generate --format json --frozen --fail` with
  `tools/third_party_notices.toml`: target `x86_64-pc-windows-msvc`, build and dev dependencies
  ignored, crates with `publish = false` (Hangar Note's own and the vendored Hangar crates, same
  author, MIT) left out, `accepted` the same list and order as `[licenses] allow` in `deny.toml`,
  MIT first. `--frozen` keeps cargo-about off the network, so it reads only the crates in Cargo's
  registry. Where cargo-about reports license headers from source files deeper in a crate (ring:
  a dozen ISC headers), the texts of files at the crate's top win. Where cargo-about has only the
  license's standard text (its detection stays below the threshold for files such as windows-rs'
  `license-mit` and several tauri plugins), the crate's own license file at its top that reads as
  that license (`classify`) is used instead, with its copyright line. Failing that, for a plain
  `OR` the first other accepted alternative whose file the crate ships is taken
  (`shipped_alternative`: brotli-decompressor "BSD-3-Clause/MIT" ships only its BSD text with
  Dropbox's copyright, dunce "CC0-1.0 OR MIT-0 OR Apache-2.0" only CC0). Only a crate with no
  matching file keeps the standard text, marked as such.
- npm: `pnpm licenses list --prod --json` for the packages and their folders; the script checks
  that its set equals the production closure it reads from `pnpm-lock.yaml` itself
  (`pnpm_production`: the root importer's `dependencies` and `optionalDependencies`, then each
  snapshot's, peers and aliases resolved). An `OR` picks the first license of the accepted list
  whose text the package ships (classified by characteristic sentences).
- Per package: name and version as a heading, the declared expression and, for an `OR`, the one
  used, the copyright lines found in its license, `NOTICE` and `COPYRIGHT` files (a line starting
  with "Copyright" and a name, year or (c), such as "Copyright Mathias Bynens" without a year,
  with "(c)" and a year, or with "©"; template lines and sentences about copyright such as
  "Copyright License." or "COPYRIGHT HOLDERS AND" dropped), otherwise the manifest's authors without addresses, the repository and the
  crates.io or npm page, a link to its license text, and `NOTICE` or `COPYRIGHT` files verbatim
  (no crate of the Windows build ships a `NOTICE`; five ship a `COPYRIGHT`). A summary table counts
  the licenses used; a section names where the source of each MPL-2.0 package is. Each distinct
  license text appears once under "License texts", with the packages that use it.
- Deterministic: packages sorted by name and version (numeric), texts by license and first user,
  line endings LF, trailing spaces dropped (whitespace only; the words stay as shipped), no
  dates. Before writing, the text is checked for the repository path, the home folder and
  Cargo's home in both slash directions. `--check` builds the file again in memory and compares.
- Links: a package folder must lie in Cargo's registry or the repository's `node_modules`
  (`package_folder`, links resolved), and its license, `NOTICE` and `COPYRIGHT` files are read
  only as regular files (`package_files`, `read_small` through `_lstat`); a link with such a name
  fails the run instead of carrying a file from elsewhere on the machine into the public file.
  The texts cargo-about reports from files are not taken from its answer (it follows links): each
  file is read again (`license_file_text`), must lie in Cargo's registry (another crate's file is
  fine, as cargo-about names one file for every crate that ships the same text word for word) and
  must hold exactly the reported text, so a header cut from a source file fails the run instead of
  putting the whole source file into the notices. All 277 texts used pass; the file is unchanged.
- `.prettierignore` leaves the file alone: the license texts must stay as shipped.

**The check against the lock files.** The file ends with a fingerprint of `src-tauri/Cargo.lock`:
SHA-256 over each package's name, source, checksum, sorted dependencies and version, the version
left empty for local packages, since `tools/release.py --version` writes the release version into
Cargo.lock. `--check-locks` (offline, Python only) fails when the fingerprint differs, when a
listed crate is not in Cargo.lock at that version, when a package is listed twice, or when the npm
section differs from the production closure of `pnpm-lock.yaml`. It runs in
`tools/test_third_party_notices.py` (so in `py -3 -m unittest discover tools`) and as its own step
"Third-party notices" in `.github/workflows/ci.yml` (Windows job). A change of only dev packages
in `pnpm-lock.yaml` does not need a new file; any change of Cargo.lock's third-party content does.
`tools/release.py --version` runs the same offline check (`notices_problem`) after its other
checks and before it changes any file, so a release never ships an outdated file; it needs no
cargo-about.

**The installer.** `bundle.resources` in `src-tauri/tauri.conf.json` maps
`../THIRD_PARTY_NOTICES.md` to `THIRD_PARTY_NOTICES.md`, so it lies in the resource folder beside
the program (`$INSTDIR` with NSIS), not under `_up_`.

**The app.** Help gets "Third-party licenses" below "Keyboard shortcuts" (`menu.licenses`). It
opens `LicensesDialog` (its own chunk, `lazy` in `src/NotesArea.tsx`), a native modal dialog like
the shortcuts: title and close button stay, the text scrolls, long lines wrap, code blocks out of
view are not laid out (`content-visibility: auto`). The text comes from the new command
`third_party_notices` (hub only, permission `allow-third-party-notices` in
`capabilities/hub.json` only): no argument, it reads `notices::NOTICES_FILE` in Tauri's
`resource_dir()` through `notices::read` in the core (a regular file, no link, at most
`MAX_NOTICES_BYTES` = 8 MiB, UTF-8); every failure is the one code `notices-unreadable`, the
dialog then says "The licenses could not be read." (`licenses.unreadable`). The pure
`loadLicenses` (`src/licenses.ts`) reads the text and loads the renderer only when the dialog
opens; it renders with `renderMarkdown(text, true)` of `src/markdownPreview.ts` (`html: false`, no
links, no images). Each package's reference to its license text (`[MIT 10](#mit-10)`) becomes a
button (`linkAnchors`, the reference's text as a text node) when the anchor names a heading of the
text itself; a click scrolls that heading to the top (smoothly unless the system asks for reduced
motion) and puts the focus on it (`followReference`). Nothing navigates, `location.hash` stays,
headings get no `id`; every other link stays plain text. `anchor()` in `src/licenses.ts` and in
the generator follow one rule, checked by both test suites against
`tools/third_party_notices_anchors.json`. There is no way back to the package after a jump, as in
a printed list of licenses: the dialog is a text to look things up in.

**Project license.** `package.json` gets `"license": "MIT"`, matching `LICENSE` and both
`Cargo.toml`. README ("License") and CONTRIBUTING name the file and how to make it again.

## Consequences

- Count as generated on 2026-12-03 (Cargo.lock of 0.5.0 in progress): 302 Rust crates and 62 npm
  packages. Licenses used: MIT 261 crates and 60 packages, Unicode-3.0 20, BSD-3-Clause 8,
  Apache-2.0 6, MPL-2.0 5, ISC 3, BSL-1.0 2, CC0-1.0 1 (dunce), Zlib 1 (Rust); BSD-2-Clause 1
  (entities) and PSF-2.0 1 (argparse) (npm). File size 397,309 bytes; LZMA at the highest preset
  makes it about 30 KB, roughly what it adds to the NSIS installer (the installer itself not built for this
  measurement).
- MPL-2.0, a file-level copyleft: cssparser 0.37.0, cssparser-macros 0.7.1, dtoa-short 0.3.5,
  option-ext 0.2.0, selectors 0.38.0. Used unmodified; their source addresses are in the file. A
  change to one of them would have to be published as MPL-2.0 source.
- `deny.toml` compared: every license the Windows build uses is in its `allow` list; none is
  missing, none needed a change (CC0-1.0, now used for dunce, is in it). The exceptions there
  (target-lexicon, webpki-root-certs) do not reach the Windows build. The npm side has no allowlist; PSF-2.0 (argparse, a dependency of
  markdown-it's command line) is permissive but outside the Rust list.
- 9 packages name neither a copyright line in their files nor an author (cargo-platform,
  curve25519-dalek-derive, pin-project-lite, serde_json, webview2-com, webview2-com-macros,
  webview2-com-sys, winnow; argparse on the npm side); the file says so and points to the
  source. 46 more name their authors instead of a copyright line. The windows-rs crates do ship
  `license-mit` ("Copyright (c) Microsoft Corporation."), which the file now uses. The standard
  text stays only for webview2-com, webview2-com-macros, webview2-com-sys, alloc-stdlib and
  clipboard-win, which ship no license file.
- Every dependency change that touches Cargo.lock's third-party content needs
  `py -3 tools/third_party_notices.py` before the check suite is green; the generator needs
  cargo-about 0.9 (it refuses another line, whose detection could differ), the crates in Cargo's
  registry and `node_modules`.
- Limits of `--check-locks`: it cannot see a change of a dependency's target in a `Cargo.toml`
  that leaves Cargo.lock unchanged (a crate moved from `cfg(unix)` to every platform); `--check`
  sees it. The file lists the Windows build; macOS and Linux installers would need their own
  target in the settings once they ship.
- Security: one new read-only command without arguments for the notes area; the HTML comes from
  the program's own file through the renderer that already escapes everything. A security review
  of the command and the dialog is due.

## Evidence

- cargo-about 0.9.3 (`cargo about --version`), run with `--frozen` against `src-tauri/Cargo.lock`:
  302 crates, no `cc`, `tauri-build`, `gtk`, `zbus` or `webpki-root-certs`; `windows-sys`,
  `keyring`, `hpke` present.
- `pnpm licenses list --prod --json` (pnpm 12.18.0): 62 packages, equal to the closure read from
  `pnpm-lock.yaml` by `pnpm_production`.
- `py -3 tools/third_party_notices.py --check` and `--check-locks` pass on the generated file;
  `tools/test_third_party_notices.py`, `crates/hangar-note-core/src/notices.rs` tests,
  `src/licenses.test.ts`, `src/securityConfig.test.ts` ("the third-party notices") and the
  licenses tests in `src/NotesArea.test.tsx`; the harness scene `licenses`.

> [!question] Unverified
> That NSIS installs a mapped resource at `$INSTDIR\THIRD_PARTY_NOTICES.md` and that
> `resource_dir()` resolves to that folder in the installed app follows the Tauri 2 resource
> documentation; no installer was built for this decision.
