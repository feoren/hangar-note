# Own code reading and signer run: the Tauri updater for Hangar Note

Date: 2026-11-29. Platform: Windows 11 Pro 10.0.26300.
Versions: tauri 2.12.7, tauri-plugin-updater 2.14.1 (from `src-tauri/Cargo.lock`), semver 1.0.28,
Tauri CLI 2.12.6 (`node_modules/@tauri-apps/cli/package.json`, the version `pnpm-lock.yaml` pins).
Method: reading the crates' sources in the local Cargo registry and the NSIS template embedded in
the CLI's binary (`cli.win32-x64-msvc.node`); one run of `tauri signer` with a throwaway key under
`tests/.tmp/signer-check`. The release key was neither read nor used.

## Version comparison
- tauri-plugin-updater 2.14.1 `src/updater.rs:712-715`: without a comparator a release is an
  update when `release.version > self.current_version`; both are `semver::Version`.
- semver 1.0.28 `src/lib.rs:157-164`: `Version` derives `Ord` over `major, minor, patch, pre,
  build`, so build metadata does take part in the order, last. `src/impls.rs:107-150`
  (`impl Ord for BuildMetadata`): dot-separated parts, all-digit parts compared as numbers (by
  length after leading zeros, then by text), an empty build sorts before any digits.
- Consequence: `0.4.0+61 > 0.4.0+60` and `0.4.0+60 > 0.4.0` with the plugin's default. The claim
  in ADR 0003 ("the updater ignores build metadata") holds for SemVer precedence and for
  `VersionReq` (`src/lib.rs` doc: build metadata is "completely ignored" by comparators), not for
  `Version`'s `Ord`, which the plugin uses.
- `src/lib.rs` (plugin) `Builder::default_version_comparator` sets the comparator for every
  updater; `UpdaterBuilder::version_comparator` per updater.

## Check and download
- `src/updater.rs:576-661`: each endpoint is tried in order; a transport error is kept as
  `last_error` (line 649) and returned as `Error::Reqwest`; a non-success status only logs, and
  without any release the result is `Error::ReleaseNotFound` (line 661). Status 204 means "no
  update".
- `src/config.rs:198-215` (`validate_endpoints`): an endpoint that is not `https` is an error in a
  release build unless `dangerousInsecureTransportProtocol`.
- `src/updater.rs:825-833`: a download URL that is not `https` is only warned about.
- `src/updater.rs:1892-1960`: `verify_signature` checks the minisign signature with the configured
  public key, then (`verify_signed_version`) the `version:` field of the trusted comment against
  the version `latest.json` announces, compared as SemVer equality; `requireSignedVersion` makes a
  signature without that field an error (`MissingSignedVersion`).
- `src/updater.rs:778-810`: `Update` is `Clone`; `timeout`, `proxy`, `download_url` are public.
- Target lookup: `{os}-{arch}-{bundle}` first, then `{os}-{arch}`, here `windows-x86_64`.
- Features (`Cargo.toml`): default `rustls-tls`, `system-proxy`, `zip`; without `zip` a Windows
  update must be the plain installer (`src/updater.rs:1121-1172`, `extract` and `extract_exe`).

## Installing on Windows
- `src/updater.rs:1009-1050`: the bytes are written to a temp file, then the `on_before_exit` hook
  runs, then `ShellExecuteW` starts the installer and the process ends with
  `std::process::exit(0)`; `RunEvent::Exit` never comes.
- `src/lib.rs:121`: the plugin's default hook is `app_handle.cleanup_before_exit()`;
  `UpdaterBuilder::on_before_exit` replaces it.
- `src/updater.rs:1052-1080` with `src/config.rs:41-58`: passive mode passes `/P /UPDATE`; with
  `restart_after_install` (default true) also `/R` and `/ARGS` followed by the arguments this run
  was started with; extra arguments from `Builder::installer_arg` are appended.
- NSIS template of Tauri CLI 2.12.6, `Function .onInstSuccess`: in passive or silent mode, `/R`
  starts `$INSTDIR\<main binary>.exe` through `nsis_tauri_utils::RunAsUser` with the value of
  `/ARGS` (empty without it). `CreateOrUpdateDesktopShortcut` creates no desktop shortcut in
  update mode.

## Signing (`tauri signer sign`, CLI 2.12.6)
- `--help`: `-k/TAURI_SIGNING_PRIVATE_KEY` "Load the private key from a string",
  `-f/TAURI_SIGNING_PRIVATE_KEY_PATH` "Load the private key from a file",
  `-p/TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, `--app-version` binds the version into the trusted
  comment ("`tauri build` sets this automatically").
- Run with a throwaway key (`signer generate --ci -p <test password> -w "<folder>/throw away.key"`):
  - `TAURI_SIGNING_PRIVATE_KEY_PATH=<path with a space>` plus the password variable and
    `--app-version 0.4.0+60`: exit 0, writes `<file>.sig` next to the file; decoded, the trusted
    comment reads `timestamp:<n>\tfile:dummy-setup.exe\tversion:0.4.0+60`.
  - `TAURI_SIGNING_PRIVATE_KEY=<the same path>`: fails with "failed to decode base64 secret key:
    ... Invalid symbol 58, offset 1" (the `:` of the drive letter). The signer takes no path in
    that variable.
  - The signature's second line and the public key's second line carry the same 8-byte key id
    after the two algorithm bytes (shown little-endian in the public key's comment,
    `41B43F2A44935B45` for the throwaway key).
