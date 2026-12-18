# Own measurement: size of rusqlite with the bundled SQLite (2026-12-18)

Own measurement. Machine: Windows 11 Pro 10.0.26300, rustc 1.100.0, release build.
rusqlite 0.44.0 with the feature `bundled` (libsqlite3-sys 0.41.0).

## Setup
Two small programs, built outside the repository with the same release profile (`opt-level = "s"`,
`lto = true`, `codegen-units = 1`, `strip = true`, `panic = "abort"`):

- `sz_a`: prints its argument count, no dependency.
- `sz_b`: opens a database read only through rusqlite and runs `SELECT count(*) FROM Note`.

## Command
```
cargo build --release
```

## Output (size of the executable in bytes)
```
sz_a.exe   114688
sz_b.exe  1232384
```

Difference: 1117696 bytes, about 1.1 MB. The app's own release profile differs, so the figure for
Hangar Note's installer is an estimate, not a measurement of the app.
