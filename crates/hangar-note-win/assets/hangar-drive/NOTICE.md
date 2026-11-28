# Hangar Drive logo: source and license

The head of every sticky note shows Hangar Drive's logo while Hangar Drive is installed (ADR 0006).
`hangar-drive.svg` is the app icon of Hangar Drive (`src-tauri/app-icon.svg` in its repository), by
the same author as Hangar Note and released under the MIT license (the same license and copyright
holder as this repository, see `LICENSE`); Hangar and the Tauri app of Hangar Note bundle the same
file (`src/assets/hangar-drive/`). Its shapes and colors are unchanged; only the source comment, the
`<title>` and the line breaks were left out. The native app draws its shapes with GDI
(`src/icons.rs`, `logo`); a test reads this file, so the drawn shapes cannot drift from it.
