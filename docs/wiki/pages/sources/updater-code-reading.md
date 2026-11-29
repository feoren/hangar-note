---
title: "Code reading: the Tauri updater 2.14 and the signer"
type: source
tags: [updater, release, version, signing, windows]
sources: []
raw: raw/2026-11-29-updater-code-reading.md
url:
retrieved: 2026-11-29
created: 2026-11-29
updated: 2026-11-29
---

# Code reading: the Tauri updater 2.14 and the signer

Own reading of tauri-plugin-updater 2.14.1, semver 1.0.28 and the NSIS template of Tauri CLI
2.12.6, plus one run of `tauri signer` with a throwaway key. Basis of [[0014-updater]].

## Key points
- The plugin's default comparison is `release.version > current_version` on `semver::Version`,
  whose derived `Ord` includes the build metadata, compared numerically: `0.4.0+61` is newer than
  `0.4.0+60`. This corrects [[0003-version-scheme]], which says the updater ignores it.
- A transport failure of the check is `Error::Reqwest`; a missing or broken `latest.json` ends as
  `ReleaseNotFound` or a parse error.
- Endpoints must be `https` in release builds; a plain `http` download is only warned about.
- With `requireSignedVersion` the signature's trusted comment must carry `version:<announced>`;
  `tauri signer sign --app-version` writes it.
- On Windows the plugin runs its `on_before_exit` hook, starts the installer (`/P /UPDATE`, with
  `/R /ARGS <this run's arguments>` by default) and ends the process; `RunEvent::Exit` never comes.
  Tauri's NSIS template restarts the app on `/R` with the value of `/ARGS`, empty without it.
- The signer takes the key's path only as `TAURI_SIGNING_PRIVATE_KEY_PATH`;
  `TAURI_SIGNING_PRIVATE_KEY` must hold the key itself (a path fails to decode).

## Significance for Hangar Note
- The app compares with its own rule (`update::is_newer`), which matches the default and is
  tested; a rebuild of the same `X.Y.Z` is offered.
- The app restarts after an update without the arguments of the run that installed it: a
  `capture` or `new` would otherwise run again.
- `tools/release.py` signs with `TAURI_SIGNING_PRIVATE_KEY_PATH` and checks key id and signed
  version before anything is published.
