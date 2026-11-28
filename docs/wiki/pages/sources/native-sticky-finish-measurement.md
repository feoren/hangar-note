---
title: "Measurement: the finished native sticky note (M1c)"
type: source
tags: [performance, memory, win32, sticky-note, accessibility, i18n]
sources: []
raw: raw/2026-11-28-native-sticky-finish-measurement.md
url:
retrieved: 2026-11-28
created: 2026-11-28
updated: 2026-11-28
---

# Measurement: the finished native sticky note (M1c)

Own measurement of milestone M1c on Windows 11 Pro 10.0.26300 at 96 DPI, `windows` 0.62.2:
the sticky note with its menu, formatting bar, status line, message area and Drive sign, release
build with the `dev-root` feature on a test folder, and its probe in the debug build; plus the
number formats of `Intl.NumberFormat` in Node 26.13.1 (ICU 78.3, CLDR 48).

## Key points
- One sticky note: 20.2 MB working set, 3.4 MB private bytes, 2.5 MB private working set; ten:
  20.8 MB, 3.6 MB and 2.8 MB. M1c adds about 0.3 MB working set and 0.1 MB private bytes to M1b
  ([[native-sticky-measurement]]); the release exe grew from 1.6 to 2.1 MB.
- The probe passed 20 checks in its second run: the menu walks with the arrow keys and closes with
  Escape back to "…", a color lands in `meta.json` and leaves the menu open, the line numbers
  switch writes `settings.json` and every window follows, a save refused after an outside change
  shows the conflict message whose "Reload" asks before "Discard and reload" shows the file, the
  bar formats the selection, "Delete note" saves first and puts the note in the trash, and the
  read-only half shows only the read-only message, no bar and no "Delete note".
- The first run found two faults, both fixed: `SetFocus` into the menu window activates its
  sticky note (a check that opens a menu in a background process takes the activation, and the
  other process's note saves on its blur), and the saver still reported its failed save after
  "Discard and reload" (`Saver::reloaded`).
- `Intl.NumberFormat` groups four digits in German and English ("1.234", "1,234") but not in
  Spanish, Italian and Polish (CLDR `minimumGroupingDigits` 2); French groups with U+202F, Polish
  and Russian with U+00A0. `ui::number_format` holds this table.
- UI Automation sees the head's Button elements with Invoke, the line numbers switch as a Button
  with Toggle and the status line as a Group named in full words.

## Significance for Hangar Note
The native sticky note reaches the Tauri sticky note's features at almost no memory cost; the
decisions are in [[0009-native-sticky-window]] (addendum M1c). Screen readers, the notification
events, the menu and bar on screen, the Drive sign with Drive installed and other scales remain
manual checks.
