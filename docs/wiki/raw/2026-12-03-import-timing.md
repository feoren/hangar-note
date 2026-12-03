# Own measurement: time of a Markdown import (2026-12-03)

Own measurement. Machine: Windows 11 Pro 10.0.26300, rustc 1.100.0, release build, test data
under `tests/.tmp/` on a local NTFS drive.

## Test
`crates/hangar-note-core/src/import/tests.rs`, `import_timing` (ignored by default): writes `n`
Markdown files of about 850 bytes each (`# Note <i>` and 40 lines of text) into a folder, then
times `import::run` into General of an empty notes folder.

## Command
```
IMPORT_TIMING_NOTES=<n> cargo test --release --manifest-path crates/hangar-note-core/Cargo.toml \
  --lib -- --ignored import_timing --nocapture
```

## Output
| Notes | One `create_note` plus `write_note` per note | Batches of 32 (`create_notes`) |
| --- | --- | --- |
| 200 | 1.98 s | |
| 1000 | 20.9 s | 2.59 s |
| 3000 | 145.8 s | |
| 5000 | | 13.16 s |

One note at a time, `folder.json` is rewritten once per note and grows with every note, so the
time grows with the square of the count; in batches it is written once per 32 notes.
