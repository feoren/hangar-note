# Hangar Backup logo: source and license

The settings' section on the Hangar family shows Hangar Backup's logo (ADR 0013).
`hangar-backup.svg` is the logo of Hangar Backup (`web/public/logo.svg` in its repository), by the
same author as Hangar Note. It is not under the MIT license: that covers only the code, while the
name and the logo stay with the project (`TRADEMARKS.md` in its repository). It is shown here as
it is, to name the app; a fork of Hangar Note must not use it as its own logo. Its shapes and
colors are unchanged; only the `<title>` was left out. The app reads the shapes and colors from it
and draws them inline (FamilyLogo.tsx).
