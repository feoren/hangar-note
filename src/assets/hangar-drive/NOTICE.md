# Hangar Drive logo: source and license

The title area of the notes and of every sticky note shows Hangar Drive's logo while Hangar Drive
syncs the notes (ADR 0006). `hangar-drive.svg` is the app icon of Hangar Drive
(`src-tauri/app-icon.svg` in its repository), by the same author as Hangar Note and released under
the MIT license (the same license and copyright holder as this repository, see `LICENSE`); Hangar
bundles the same file. Its shapes and colors are unchanged; only the source comment, the `<title>`
and the line breaks were left out. The app reads the shapes and colors from it and draws them
inline (FamilyLogo.tsx), also in the settings' section on the Hangar family (ADR 0013).
