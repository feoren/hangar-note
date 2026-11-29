# Own measurement: the Linux CI job run locally under WSL (2026-11-29)

Own measurement, run before the first GitHub Actions run of `.github/workflows/ci.yml`.

## Machine
WSL 2, Ubuntu 26.04.1 LTS, x86_64, rustc 1.100.0 (0ef1bc386 2026-11-09), Python 3.14.4. The
Tauri 2 Debian/Ubuntu packages were already installed (libwebkit2gtk-4.1-dev, build-essential,
curl, wget, file, libxdo-dev, libssl-dev, libayatana-appindicator3-dev, librsvg2-dev). No Linux
Node.js, so the frontend steps did not run here; `dist/` came from `pnpm build` on Windows.

## Source
Commit 701bee1 plus the new, uncommitted workflow, copied with `rsync` into the WSL file system
(`~/ci/hangar-note`, without `target/` and `node_modules/`). `DISPLAY` and `WAYLAND_DISPLAY`
unset as on a runner; `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0`.

## Commands and results
```
cargo fmt --manifest-path <manifest> --check                                    # both: ok
cargo clippy --manifest-path <manifest> --all-targets --locked -- -D warnings
cargo test --manifest-path <manifest> --locked --no-fail-fast
python3 -m unittest discover tools
```

- `crates/hangar-note-core` clippy: **fails**, one error in lib and lib test,
  `clippy::needless_bool` in `is_link_meta` (`src/fsio.rs:40`): on non-Windows targets the
  function ends in `if is_symlink() { return true; } false`. Clippy suggests
  `meta.file_type().is_symlink()`. Windows does not see it, because the Windows branch is not a
  plain `false`.
- `crates/hangar-note-core` test: 333 passed, 0 failed, 0 ignored, including
  `capture::tests::the_local_time_is_a_valid_time` (the POSIX `localtime_r` path).
- `src-tauri` clippy: clean. `src-tauri` test: 20 passed, 0 failed, without a display.
- `python3 -m unittest discover tools` (115 tests with the local-only tool tests): 5 failures,
  2 skipped. Failing: `test_memory_probe.SnapshotTest.test_main_refuses_when_the_snapshot_fails`,
  `test_new_note_probe.SystemProgramTest.test_windows_programs_are_named_by_their_full_path`,
  `test_release.ChecksumTest.test_a_symlinked_installer_is_refused`,
  `test_release.PushConfigTest.test_credential_programs_from_the_repository_are_refused`,
  `test_release.PushConfigTest.test_local_config_counts_also_from_files_outside_the_repository`.
  All expect Windows paths (`D:/...`), Windows links or Windows system programs.
- For comparison on Windows 11 Pro 10.0.26300, Python 3.14.4, on a `git archive HEAD` export
  (only tracked files, as a CI checkout): 106 tests, OK, 1 skipped.
