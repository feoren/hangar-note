---
title: "Measurement: the Linux CI job run locally under WSL"
type: source
tags: [ci, linux, wsl, clippy, python]
sources: []
raw: raw/2026-11-29-linux-ci-dry-run.md
url:
retrieved: 2026-11-29
created: 2026-11-29
updated: 2026-11-29
---

# Measurement: the Linux CI job run locally under WSL

Own measurement under WSL 2 Ubuntu 26.04.1, rustc 1.100.0, before the first GitHub Actions run.

## Key points
- The core crate fails `clippy -D warnings` on Linux with one `needless_bool` in `is_link_meta`
  (`crates/hangar-note-core/src/fsio.rs:40`); Windows does not see it. Without a fix the first CI
  run would fail on Linux and, by the same `cfg(not(windows))` branch, presumably on macOS.
  Fixed in commit 247d150 (`fix(core): drop the needless bool in is_link_meta on Unix`); the same
  clippy command under the same WSL setup is clean since then.
- All 333 core tests and 20 app tests pass on Linux without a display, including the POSIX local
  time test `capture::tests::the_local_time_is_a_valid_time`.
- Five tests of `tools/` fail on Linux by design (Windows paths, links, system programs), so the
  Python tool tests run on Windows only.

## Significance for Hangar Note
Basis of the CI layout in [[release-process]] (section Continuous integration).
