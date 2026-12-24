# Hangar Note: development

How to build Hangar Note, how it is put together and how it protects your notes. The guidelines
for pull requests are in [CONTRIBUTING.md](../CONTRIBUTING.md).

- [Build from source](#build-from-source)
- [Architecture](#architecture)
- [Security](#security)
- [Planned](#planned)

## Build from source

You need [Git](https://git-scm.com), [Rust](https://rustup.rs) (stable, 1.90 or later),
[Node.js](https://nodejs.org) 22.13 or later on an LTS line (22, 24 or 26),
[pnpm](https://pnpm.io) 12 (the exact version is pinned in `package.json`) and the
[Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform (on Windows
the Microsoft C++ Build Tools and WebView2).

The dictation builds [whisper.cpp](https://github.com/ggml-org/whisper.cpp) from source, so you
also need CMake (on `PATH` or named in `CMAKE`; the Visual Studio Build Tools ship one in
`Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin`) and libclang (on Windows install
LLVM, `LIBCLANG_PATH` names its `bin` folder if it is not found). On Linux:
`cmake clang libclang-dev libasound2-dev`; on macOS Xcode and `brew install cmake`.

```sh
git clone https://github.com/feoren/hangar-note.git
cd hangar-note
pnpm install

# Run in development mode with hot reload
pnpm tauri dev

# Build your own installer
pnpm tauri build
```

On Windows the installer lands in `src-tauri/target/release/bundle/nsis/` and installs for your
user only.

**Keep your real notes out of development.** A debug build uses Hangar's real notes folder unless
the environment variable `HANGAR_NOTE_NOTES_ROOT` points it at another folder with Hangar's
layout. The value must be an absolute path on this computer: a relative path, a network share or a
device path is refused, and a folder inside Hangar's real notes folder is ignored, so the real
notes are used then. Release builds ignore the variable.

```sh
# Bash, zsh
HANGAR_NOTE_NOTES_ROOT=/absolute/path/to/test-notes pnpm tauri dev
```

```powershell
# PowerShell
$env:HANGAR_NOTE_NOTES_ROOT = "C:\absolute\path\to\test-notes"; pnpm tauri dev
```

**Check suite.** Everything must pass before a pull request is merged:

```sh
cargo fmt --manifest-path crates/hangar-note-core/Cargo.toml --check
cargo clippy --manifest-path crates/hangar-note-core/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path crates/hangar-note-core/Cargo.toml
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
pnpm format:check && pnpm lint && pnpm test && pnpm build
```

## Architecture

Hangar Note is a [Tauri 2](https://v2.tauri.app) app. The Rust backend owns every window, file,
the tray icon and the local channel; the React frontend only renders and calls the backend
commands its window is allowed to use.

- **Core** (`crates/hangar-note-core/src/`, no Tauri): Hangar's notes store (`notes.rs`), access
  and locking (`access.rs`), the notes service (`service.rs`), colors and sticky places
  (`meta.rs`), capture (`capture.rs`), the command line (`cli.rs`), the local channel
  (`channel/`), the watcher for outside changes (`watch.rs`), the Hangar Drive client (`drive/`)
  and the settings.
- **Backend** (`src-tauri/src/`): binds the core to Tauri: the commands (`commands.rs`), the
  windows (`windows.rs`), the tray icon (`tray.rs`) and the start (`lib.rs`).
- **Frontend** (`src/`): React 19, TypeScript in strict mode and Vite. One notes area
  (`useNotesArea.tsx`) with a layout per look (`HangarLayout.tsx`, `HangarNarrowLayout.tsx`,
  `PaperLayout.tsx`), the sticky note (`NoteWindow.tsx`), the CodeMirror 6 editor (`editor.ts`),
  all shortcuts in one module (`shortcuts.ts`) and all texts in one i18n module (`i18n.ts`), which
  reads them from [`i18n/`](../i18n) (one JSON file per language, shared with the Rust core).
- **Decisions** are recorded as ADRs in [`docs/wiki`](wiki/index.md):
  [0001 Foundation](wiki/pages/decisions/0001-foundation.md),
  [0002 Taking over Hangar's notes](wiki/pages/decisions/0002-hangar-notes-takeover.md),
  [0003 Version scheme](wiki/pages/decisions/0003-version-scheme.md),
  [0004 Switchable looks](wiki/pages/decisions/0004-switchable-looks.md) and
  [0005 Sharing the notes folder with Hangar](wiki/pages/decisions/0005-shared-notes-folder.md).

**Versions** read `X.Y.Z-B`: major, minor, revision and build number, as in Hangar. The build
number is the commit count of the built state. The upcoming version and its changes are in
[`src/changelog.json`](../src/changelog.json).

## Security

- **The microphone only while you dictate.** It is off by default, audio stays in memory and is
  never written or logged, and recognition runs on this PC.
- **Least privilege for the window.** Each window may call only the backend commands granted to it.
  File access, save dialogs and the clipboard stay in the backend.
- **A strict Content Security Policy.** Scripts and styles come only from the app itself, with no
  inline scripts and no `eval`; frames, workers and remote connections are blocked. The windows
  can only navigate to the app's own pages.
- **A guarded local channel.** It listens on `127.0.0.1` only, on a random port, with a 32-byte
  token that changes on every start. The file that holds the token is readable by your user only.
  The app proves itself to a client before any content flows, and browser requests are refused.
- **No notes in logs.** A note's text never reaches a log. Storage errors are logged with the kind
  of file and the error number only, and the window shows a fixed error code as a plain sentence.
- **Two kinds of network requests.** A speech model for the dictation is downloaded only after
  you agree, from Hugging Face, and checked against a pinned size and SHA-256. The other one you
  can turn off: ten seconds after the start and then once a
  day (an hour later if it could not get through), Hangar Note asks `github.com` over HTTPS for
  `latest.json` of its latest release (GitHub redirects to its download host). GitHub sees your IP address, the time and the user
  agent `tauri-plugin-updater/<version>`; nothing about your notes is sent. Switch it off in
  _Settings > Updates > Look for updates automatically_; _Check for updates_ (in the settings or
  under _Help_) then asks only when you click. An update is installed only after its signature
  and the version it was signed for check out against the key built into the app.
- **AI chat through Hangar.** The chat in a note asks Hangar on this computer. The note, the
  question and the earlier turns leave this computer only for a model in the cloud or on another
  computer that you chose and agreed to; a shared note never does, and a locked note has no chat.
  _Send to Hangar_ hands a note to a running agent session in Hangar.
- **Checked dependencies.** [`src-tauri/deny.toml`](../src-tauri/deny.toml) keeps the license
  allowlist for every crate of the build and checks the RustSec advisories with `cargo deny`.

The channel and its checks are described in
[local-channel](wiki/pages/syntheses/local-channel.md). Please report vulnerabilities
privately as described in [SECURITY.md](../SECURITY.md), never in a public issue.

## Planned

These parts are decided but not built yet. Follow the progress in [`docs/wiki`](wiki/index.md).

- **Hangar starts Hangar Note** from its own window, shows "Open in Hangar Note" and routes its
  daily review, capture and launcher search to it.
- **macOS 13 or later** (Apple silicon and Intel) and **Linux x64** (X11 and Wayland).
- **Signed installers.**

Not planned: sync between devices beyond Git, the Hangar relay and Hangar Drive, and reminders.
