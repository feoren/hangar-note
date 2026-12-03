# Own measurement: Markdown import with the pause between batches (2026-12-03)

Own measurement. Same machine, toolchain and test as `raw/2026-12-03-import-timing.md`, after the
25 ms pause after each batch (`BATCH_PAUSE`) was added.

## Command
```
IMPORT_TIMING_NOTES=5000 cargo test --release --manifest-path crates/hangar-note-core/Cargo.toml \
  --lib -- --ignored import_timing --nocapture
```

## Output
```
imported 5000 notes in 16.545946s
```

Before the pause: 13.16 s; 156 pauses of 25 ms add 3.9 s.
