---
title: Parity list for the native Windows interface
type: synthesis
tags: [ui, native, win32, richedit, parity, accessibility, i18n, migration, superseded]
sources: ["[[native-ui-measurement]]", "[[native-demo-measurement]]", "[[native-editor-measurement]]", "[[native-sticky-measurement]]", "[[native-sticky-finish-measurement]]"]
created: 2026-11-28
updated: 2026-11-29
---

# Parity list for the native Windows interface

> [!warning] Superseded
> No longer a plan since 2026-11-29: [[0010-stay-on-tauri]] keeps Hangar Note on Tauri 2 and
> removes the native program `crates/hangar-note-win`. The page stays as a record of what the
> Tauri app does and of the milestones M0 to M1c that were built; the `Done` marks describe the
> removed native app, and references to `crates/hangar-note-win` and to the removed core modules
> under `crates/hangar-note-core/src/ui/` (all but `titles.rs`) no longer exist.

## Summary
[[0007-native-windows-ui]] replaces the Tauri and WebView2 interface with Win32 windows, RichEdit
and GDI/DirectWrite drawing in Rust. The Tauri version stays the shipped one until every row on
this page is done. The list was taken from the interface on `main` at 423b672 (2026-11-28), just
as the core moved to `crates/hangar-note-core/src/`; the memory figures behind the decision are in
[[native-ui-measurement]].

The interface has three parts: the sticky note window (`note-<scope>-<id>`), the notes area
(`hub`) with the looks Hangar wide, Hangar narrow and Paper ([[0004-switchable-looks]]), and the
tray. Most of the work is not in the windows themselves but in three places:

- the live Markdown styling with clickable checkboxes inside a RichEdit,
- the self-drawn lists, cards and menus, each with its own UI Automation provider,
- the logic that lives in the frontend today (saving, leaving, notices, error texts, scopes,
  plural rules, relative times), which moves to Rust.

**How to use this list.** Every table has an empty `Done` column; mark a row `x` once the native
app does it, with a test where the row is logic. Effort is an estimate, not a measurement.

| Native approach | Meaning |
| --- | --- |
| SC | standard control (Win32, ComCtl32, owner-drawn where needed) |
| RE | RichEdit feature (`Msftedit.dll`) |
| SZ | self-drawn with GDI and DirectWrite on a GDI target (no Direct2D, [[0007-native-windows-ui]]), with its own UI Automation provider |
| OS | operating system API without a control of its own |

| Effort | Meaning |
| --- | --- |
| S | up to about a day |
| M | a few days |
| L | one to three weeks |

> [!question] Unverified
> The native approaches named on this page are a plan, not measured behavior. Every Win32,
> RichEdit or UI Automation detail without a source below needs a spike or the Microsoft docs
> before it is relied on.

## Logic that moves from the frontend to Rust
Pure TypeScript today, each with its own Vitest tests. Each becomes a Rust module without Win32
types (in the core crate or a UI logic crate), and its tests move with it.

| Done | Module | Behavior to keep | Source | Effort |
| --- | --- | --- | --- | --- |
| x | Debounced saving | 500 ms after the last keystroke, at once on blur and close; one write at a time, the newest text wins; natively the state machine `Saver` in `crates/hangar-note-core/src/ui/saver.rs`, driven by the window's timer | `src/saver.ts:1-5` | M |
| x | Leave anyway | the first try keeps the note with a warning, a second try within 10 s leaves; `ui/leave_anyway.rs` | `src/leaveAnyway.ts:6` | S |
| x | File version and conflict | send `expected`; `changed` blocks further saves until reloaded; `NoteFile` in `ui/note_file.rs` | `src/NoteWindow.tsx:94-108`, `:313-359` | S |
| x | Automatic title | the title follows the first line while it is provisional (60 characters); an empty new note goes to the trash on close; `ui/titles.rs`, `discard_on_close` in `ui/note_file.rs` | `src/notes.ts:45`, `src/NoteWindow.tsx:192-205`, `:295-299` | S |
| x | Text logic | checklist progress, excerpt (120 characters), card lines (8), formatting toggles, CRLF to LF; `ui/note_text.rs`, positions in UTF-16 units as RichEdit counts them | `src/noteText.ts:107`, `:258` | M |
| x | Cursor statistics | line, column, selection, length in grapheme clusters; above 50,000 units recount only after 200 ms; `ui/cursor_stats.rs` with `unicode-segmentation` | `src/cursorStats.ts`, `src/editor.ts:105-107`, `:344-386` | M |
| x | Notices | one slot per kind; rank "not saved" over error over info; info leaves after 6 s, pauses on hover and focus; `ui/notices.rs` (pausing the timer stays with the window) | `src/notices.ts:1-23` | S |
| x | Error texts | a code becomes a sentence plus at most one action; `ui/errors.rs`, i18n keys as `Key` | `src/errors.ts` | S |
| x | Scopes and levels | Private, Project, Team, All; the active project; the folder for new notes; `ui/scope.rs` | `src/notesScope.ts` | M |
| x | Color section | rows, counts, "show all colors"; `ui/sidebar_colors.rs` | `src/sidebarColors.ts` | S |
| x | Paper rule | Paper opens a note only when asked to; `look_to_hold` in `ui/looks.rs` | `src/paperSheet.ts` | S |
| x | Column widths | sidebar 180 to 400 px, at most 40 % of the window, default 248; list 240 to 640 px, note at least 328 px, natural width 30 % between 280 and 420 px; `ui/column_width.rs` | `src/columnWidth.ts:17-71` | S |
| x | Layout choice | sidebar folded below 760 px; Hangar wide from 608 px beside the sidebar; narrow up to 600 px; Paper one column below 560 px; `ui/looks.rs` | `src/looks.ts:26-77` | S |
| x | Menu placement and keys | 8 px from the window edge; WAI-ARIA menu keys; `ui/menu.rs` for self-drawn menus | `src/menuPlacement.ts:15`, `src/menuNav.ts`, `src/menuKeys.ts` | S |
| x | Note colors | 8 colors in 2 themes, contrast functions; `ui/colors.rs` (the chrome token checks stay in Vitest until the native theme exists) | `src/colors.ts:11-176` | S |
| | Relative time and date | "5 minutes ago", "yesterday", short date, capture stamp; the step (`RelativeTime` in `ui/relative_time.rs`) is ported, the wording still needs i18n texts and `GetDateFormatEx` | `src/format.ts:14-35` | M |
| x | Plural rules | 7 `.one`/`.other` pairs; natively `Translator::plural` in `crates/hangar-note-core/src/i18n.rs` | `src/i18n.ts` (`pluralKey`) | S |
| x | Number format | numbers in the status line; natively `ui::number_format`, a table of CLDR 48 measured against `Intl.NumberFormat` ([[native-sticky-finish-measurement]]) | `src/cursorStats.ts:139-145` | S |
| | Markdown preview | `markdown-it` with `html: false`, no links or images, tasks carry their line | `src/markdownPreview.ts` | M |
| x | Language detection | only the primary subtag counts, unknown becomes `en`; natively `detect_language` and `resolve_language` in `crates/hangar-note-core/src/i18n.rs` | `src/i18n.ts` (`detectLanguage`), `src/appSettings.ts` (`resolveLanguage`) | S |
| x | Line numbers of sticky notes | stored in `localStorage` (`hangar-note.sticky.lineNumbers`, default off); natively `stickyLineNumbers` in `settings.json` (`SettingsStore::set_sticky_line_numbers`, kept by `set`, off when missing), M1c; both apps read the file anew before each write (ADR 0009, "Two apps, one file"), but the Tauri app up to 0.2.0 drops the field with every write, so the native poll switches line numbers off again until a Tauri version with the fresh read ships | `src/stickyLineNumbers.ts:9` | S |
| | Browser guard | blocks the context menu, F5, Ctrl+R/P/F, F3; dropped natively | `src/browserGuard.ts` | S |

Candidates for the parts Windows has no API for, each needing the dependency justification of the
root rules: `unicode-segmentation` for graphemes, `pulldown-cmark` for the preview, own rule
tables or `icu4x` for plurals and relative time (larger, Unicode-3.0 license). Dates and numbers
can use `GetDateFormatEx`, `GetTimeFormatEx` and `GetNumberFormatEx`.

## Notes area (`hub`)

### Window and frame

| Done | Feature | Source | Core call | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| | Window "Hangar Note", 980 × 660, minimum 420 × 420, hidden until ready (fallback after 4 s), system frame, native theme | `src-tauri/src/windows.rs:48-51`, `:867-895` | `open_hub` | SC, DWM dark title bar | S |
| | Close only hides while a tray exists; without one it closes, and the last window quits | `src-tauri/src/windows.rs:955-981` | internal | OS | S |
| | Always on top from the View menu, kept as `hubOnTop` | `src/useNotesArea.tsx:2114-2124`, `src/appMenuItems.ts:119` | `set_hub_on_top` | OS | S |
| | The position is not kept (only sticky notes keep bounds); keep it that way or decide anew | `src-tauri/src/windows.rs:955-963` | none | none | S |
| | Recheck the read-only state on every focus | `src/useNotesArea.tsx:902-908` | `get_status` | OS (`WM_ACTIVATE`) | S |
| | Time tick every 30 s for relative times | `src/useNotesArea.tsx:914-916` | none | OS timer | S |
| | Requests from the CLI and Hangar: `showProject`, `openNote`, `quick`, `capture`, `sharedUnavailable` | `src/useNotesArea.tsx:1116-1215`, `src/api.ts:95-100` | `take_hub_requests` | in process | M |
| | Save request before quit or flush, answered saved or not | `src/useNotesArea.tsx:1222` | `note_flushed` | in process | S |
| | Kept window state: sidebar open and width, list width, last project | `src/NotesArea.tsx:62-97` | `set_sidebar_open`, `set_sidebar_width`, `set_list_width`, `set_last_project` | direct call | S |
| | One header line across all columns, 52 px with a hairline | `src/styles.css:54` | none | SZ | S |
| | Slim scrollbars, thumb in `--muted` | `src/styles.css:126-130` | none | SZ | M |

### Sidebar

| Done | Feature | Source | Core call | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| | Head: menu button (30 px), logo in `--brand-n`/`--brand-mark`, "Hangar Note", version `X.Y.Z(-B)`, "beta" badge for major 0 | `src/Sidebar.tsx:205-215`, `src/version.ts` | none | SZ | M |
| | App menu: File (new note, export, open notes folder, settings), Edit (undo, redo, select all, find), View (sidebar, Private, Project, Team, looks, always on top), Help (shortcuts); shortcuts right aligned, submenus, check and radio items | `src/AppMenu.tsx`, `src/appMenuItems.ts:33-130` | `export_note`, `reveal_notes_folder`, `set_hub_on_top`, `set_settings` | SC (`TrackPopupMenuEx`, UIA comes with it) | M |
| | Fold button: 23 px round, chevron on the crossing of sidebar edge and header line, at the window edge when folded; expanded state, tooltip with shortcut | `src/Sidebar.tsx:54-96`, `src/NotesArea.tsx:271-281`, `src/styles.css:58-64` | `set_sidebar_open` | SZ | M |
| | Fold and unfold: width transition 180 ms, the hidden part is inert, focus moves to the fold button | `src/NotesArea.tsx:130-153` | `set_sidebar_open` | SZ | M |
| | Overlay below 760 px: modal over the notes with scrim; Escape, a click beside it or a choice closes; focus back to the opener; menu actions run after closing | `src/NotesArea.tsx:126-228`, `:294-306`, `src/Sidebar.tsx:134-149` | none | SZ modal popup | M |
| | Drag the width: separator with value, min and max; pointer capture; arrows 8 px, Shift 32 px; Home and End; double click or Enter resets to 248; saved on release; cancel restores | `src/ColumnResize.tsx`, `src/NotesArea.tsx:253-267` | `set_sidebar_width` | SZ (`SetCapture`, size cursor, UIA RangeValue) | M |
| | Levels Private, Project, Team: icon over name, one tab stop, Left, Right, Home, End select; Ctrl+1 to Ctrl+3 | `src/LevelBar.tsx:20-107` | none | SZ (UIA Tab, TabItem) | M |
| | Project menu with more than one project: click on the chosen tab, Down, Enter or Space opens radio items with counts | `src/LevelBar.tsx:29-52`, `src/useNotesArea.tsx:2332-2346` | `set_last_project` | SC popup menu | S |
| | Team level: a quiet empty state (icon, title, one sentence), no list | `src/LevelBar.tsx:125-139`, `src/NotesArea.tsx:363-374` | none | SZ | S |
| | "All notes" with count, current page state, `--selected` fill, icon and count in the accent | `src/Sidebar.tsx:171-192` | `list_note_folders` | SZ | S |
| | Project folders: name, tooltip with full path, count; choosing one shows it in the Project level | `src/Sidebar.tsx:224-233`, `src/useNotesArea.tsx:2207-2217` | `list_note_folders`, `set_last_project` | SZ | S |
| | Colors as categories: one row per used color (12 px square in the note tone, ring in the edge tone, own or default name, count); multi filter (pressed state); "clear filter" with reserved room; foldable section showing mini swatches when folded; "show all colors"/"fewer"; state per run | `src/Sidebar.tsx:303-505`, `src/sidebarColors.ts` | none (counted from the shown list) | SZ | M |
| | Rename a color: double click, F2 or context menu turns the row into a field (40 characters); Enter and blur save, Escape keeps; empty or default name resets; "use the original name" | `src/Sidebar.tsx:511-569`, `src/useNotesArea.tsx:2264-2295` | `set_settings` (`colorNames`) | SC edit in an SZ row | M |
| | Footer (49 px): trash, settings, light/dark switch (sun or moon) | `src/Sidebar.tsx:239-289`, `src/styles.css:57` | `set_settings` (`theme`) | SZ | S |
| | Roving focus: one tab stop for all entries, arrows, Home, End with wrap, the footer included | `src/Sidebar.tsx:144-169`, `src/shortcuts.ts:160-180` | none | SZ focus manager | M |

### List

| Done | Feature | Source | Core call | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| | Search: field with magnifier (32 px), clear button, Escape clears, Down jumps into the list, search over all notes 200 ms after typing, accent ring on focus | `src/NoteParts.tsx:30-70`, `src/useNotesArea.tsx:924-957` | `search_notes` | SC edit with cue banner, frame self-drawn | S |
| | New button "+" (34 × 34), tooltip with shortcut, disabled when nothing can be created | `src/NoteParts.tsx:168-180` | `create_note` | SZ | S |
| | Row: title; meta (on desktop, progress "2/5", Drive cloud, relative time); second line with project (only in All or search) and excerpt; 3 px edge in the note color; chosen row in the note tone; inset 10, gap 1, radius 6 | `src/NoteParts.tsx:247-403`, `src/colors.ts:146-156` | `list_notes`, `list_note_folders` | SZ virtual list (UIA List, ListItem) | L |
| | Row tools in the narrow layout only: color, to desktop, delete; shown on hover and keyboard focus; meta fades beneath them (120 ms) | `src/NoteParts.tsx:359-400`, `src/styles.css:2183-2195` | `set_note_color`, `to_desktop`, `delete_note` | SZ | M |
| | Keys: roving tab index, arrows move (above the first row into the search), Delete trashes with undo, menu key or Shift+F10 opens the menu | `src/useNotesArea.tsx:1813-1871`, `src/shortcuts.ts:216-223` | `delete_note` | SZ | M |
| | Row context menu at the pointer or under the row: 8 color swatches (radio, 32 px targets), to desktop or bring to front, rename (F2), copy as Markdown, export, show in Explorer, delete (red) | `src/useNotesArea.tsx:1874-1880`, `:1947-2112`, `src/PopupMenu.tsx` | `set_note_color`, `to_desktop`, `rename_note`, `copy_note`, `export_note`, `reveal_note`, `delete_note` | SZ popup for the swatch row, SC for the rest | M |
| | Empty states: load failed with retry; no hits with clear search; empty level with new note; no color hits with all colors; welcome with shortcut hint in a fresh app | `src/NoteParts.tsx:73-141`, `:557-593` | `list_notes` | SZ text plus SC buttons | S |
| | Project shown as "Private" instead of "General" | `src/useNotesArea.tsx:1726-1763` | none | logic | S |
| | Delete with undo: toast with "Undo" | `src/useNotesArea.tsx:1296-1330` | `delete_note`, `restore_note` | SZ toast | S |
| | A new note appears at once: list and counts reload as soon as it exists ([[usability-pass]]) | `src/useNotesArea.tsx` | `list_notes`, `list_note_folders` | logic | S |
| | Outside changes reload list, folders and the open note while nothing is unsaved | `src/useNotesArea.tsx:909-913` | event `notes-changed`, `read_note` | in process | S |

### Editor (shared by the notes area and the sticky note)

Built in M1a as `crates/hangar-note-win/src/win/editor.rs` on `win/richedit.rs`; the decisions
and their evidence are in [[0008-native-editor-on-richedit]] and [[native-editor-measurement]].

| Done | Feature | Source | Core call | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| x | Live Markdown styling: H1 1.3em bold, H2 1.15em bold, H3 to H6 bold; bold, italic, strike; links and URLs underlined in `--note-accent`; inline code in `--mono`; quotes italic; markers in `--note-muted`; the text stays plain Markdown | `src/editor.ts:115-131` | none | RE: `ui::markdown_style` (pulldown-cmark), `ITextRange::SetFont` with `tomSuspend`, changed runs only, long notes in idle time | L |
| x | Checkboxes: `- [ ]` and `- [x]` show as a checkbox instead of the bullet, a click toggles, done text struck through, not toggleable when read-only | `src/editor.ts:181-285` | `write_note` through saving | RE plus SZ overlay: marker in the background color, box drawn after RichEdit paints ([[0008-native-editor-on-richedit]]) | L |
| | Checkboxes labelled "Done" for screen readers; today they read the text `- [ ]` | `src/editor.ts:198` | none | UIA CheckBox fragments with Toggle beside the RichEdit Document, an option for M6 ([[0008-native-editor-on-richedit]]) | M |
| x | Formatting toggles: bold, italic, strike wrap the selection; bullet and checklist as line prefix | `src/editor.ts:305-329`, `src/noteText.ts` | none | RE: `Editor::format` with `toggle_wrap` and `editor_view::line_prefix_edit`, one undo step | M |
| x | Tab indents list lines only (Shift+Tab outdents), elsewhere Tab leaves the editor | `src/editor.ts:287-303` | none | RE subclass: `ui::list_edit::indent_list`, `EditorEvents::tab_out` | S |
| x | Enter continues a list or checklist, Backspace removes the prefix (`@codemirror/lang-markdown` 6.5.2 keymap); elsewhere Enter and Shift+Enter keep the indentation and Backspace deletes an indent unit (`@codemirror/commands` 6.11.1) | `src/editor.ts` | none | RE plus own handler: `ui::list_edit` (`continue_markup`, `delete_markup_backward`, `newline_and_indent`, `delete_indent_backward`), line based; a line without its own marker continues as plain text | M |
| x | Undo, redo, select all; the app menu calls them | `src/editor.ts:404-409`, `:452-455` | none | RE multilevel undo: `Editor::undo`, `redo`, `select_all`; Ctrl+Shift+Z redoes too (the app menu itself comes with M3a) | S |
| x | Further CodeMirror keys (`@codemirror/commands` 6.11.1 `defaultKeymap`): move line, copy line, extra cursors, delete line, indent, select line and more; decide which to rebuild and record the choice here | `src/editor.ts` | none | decided: not rebuilt; RichEdit keeps its word and line movement, every other Ctrl key is swallowed (`shortcuts::editor_key`) | M |
| x | Line wrapping | `src/editor.ts:413` | none | RE | S |
| x | Placeholder "Write a note" in `--note-muted` | `src/editor.ts:414` | none | SZ: drawn over the empty editor (`note.placeholder`) | S |
| | Spell checking with suggestions in the context menu | `src/editor.ts:416` | none | RE spell checking plus `ISpellChecker` | M |
| | Context menu: cut, copy, paste, spelling | `src/browserGuard.ts` | none | SC own menu | S |
| | Paste plain text only; a URL pasted over a selection becomes a Markdown link | `@codemirror/lang-markdown` 6.5.2 | none | RE, accept `CF_UNICODETEXT` only: done in M1a (`IRichEditOleCallback::QueryAcceptData`); the URL as link is open | S |
| | Line numbers: always on in the notes area, off by default in sticky notes; quiet, no own fill, divider at 12 %, tabular digits, active line stronger, hanging into the margin | `src/editor.ts:146-179`, `src/useNotesArea.tsx:739` | none | SZ gutter synced with the RichEdit scroll, first visual line per paragraph: built in M1c (`Editor::set_line_numbers`, drawn with the overlay); the notes area turns it on in M3 | M |
| x | Read-only | `src/editor.ts:331-337` | `get_status` | RE: `Editor::set_read_only`, UI Automation reports `IsReadOnly` | S |
| x | Limits and text form: notes up to 1 MiB, LF only, no auto URL | `src/NoteWindow.tsx:666-775` | none | RE (`EM_EXLIMITTEXT` 4 Mi units, `\r` in and LF out, `EM_AUTOURLDETECT` off, text set through TOM so `{\rtf` stays text) | S |

Verified in M1a ([[native-editor-measurement]]): `\r` as paragraph separator, the raised limit,
`ITextDocument::Undo` with `tomSuspend`/`tomResume` keeping the styling out of undo, the keys caught
before RichEdit sees them, and an own placeholder in place of a cue banner.

> [!question] Unverified
> RichEdit's built-in formatting keys (Ctrl+E/L/R/J, Ctrl+1/2/5, Ctrl+U and others) are swallowed
> by a list of the keys RichEdit may keep, not by a list of RichEdit's keys, which is not
> documented in full. The spell checking squiggle and IME remain open checks in
> [[0007-native-windows-ui]] and [[0008-native-editor-on-richedit]].

### Notes area panes

| Done | Feature | Source | Core call | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| | Title and rename: the large heading drops out when it repeats the first line; click or F2 opens the field (200 characters); Enter saves and focuses the editor, Escape cancels, blur saves | `src/NoteParts.tsx:406-460`, `src/useNotesArea.tsx:1262` | `rename_note` | SC edit plus SZ heading | S |
| | Preview per note (eye button, pressed state): HTML without links and images, clickable checkboxes, a focusable region | `src/NoteParts.tsx:461-472`, `:538-554`, `src/useNotesArea.tsx:1436-1458` | none | RE read-only or SZ | M |
| | Status line in the note color (49 px): "Ln 3, Col 811 \| 851 characters", "(12 selected)"; tooltip and screen reader text in full words; a group without tab stop or live region; Drive mark "On your server" | `src/CursorFooter.tsx`, `src/NoteParts.tsx:482-495` | `drive_sync_status` | SZ | S |
| | "Not saved" mark in the note head | `src/NoteParts.tsx:533-536` | none | SZ | S |
| | On the desktop: panel with title, icon, hint, "Bring to front", "Edit here" | `src/NoteParts.tsx:498-517`, `src/useNotesArea.tsx:1362-1400` | `to_desktop`, `from_desktop` | SZ plus SC buttons | S |
| | Held draft (a capture that could not become a note): sentence plus "Copy as Markdown" | `src/NoteParts.tsx:520-531` | `copy_text` | SZ | S |
| | Save conflict: "Reload note" with confirmation, or "Copy as Markdown" | `src/useNotesArea.tsx:1578-1600` | `read_note`, `copy_text` | SZ toast actions | S |
| | Leaving unsaved: warning with "Copy as Markdown", a second try within 10 s leaves | `src/useNotesArea.tsx:614-670` | `copy_text` | logic plus toast | S |
| | One editor per note: a note on the desktop gets `on-desktop` from the core | `src/api.ts:263` | `write_note` | logic | S |

### Looks

| Done | Feature | Source | Core call | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| | Look switch: two 32 px icons as a radio group, one tab stop, arrows, Home, End; top right in every look; focus lands on the switch of the new layout; Drive sign right before it | `src/LookSwitch.tsx`, `src/lookFocus.ts`, `src/shortcuts.ts:188-211` | `set_settings` (`look`) | SZ (UIA RadioButton) | S |
| | Hangar wide: sidebar, dense list (draggable width), note in its color with a slim head: title, progress, color dot with ring, not saved, preview, "To desktop" (icon only below about 1000 px), "…", divider, look switch; without a note the key list in a fresh app, else "Pick a note" | `src/HangarLayout.tsx:34-180`, `src/NotesArea.tsx:187-203` | as list and editor | SZ | L |
| | List width: an edge like the sidebar's, 240 to 640 px, note at least 328 px, `null` grows with the room, Hangar wide only | `src/columnWidth.ts:38-62`, `src/NotesArea.tsx:108-116` | `set_list_width` | SZ | S |
| | Hangar narrow: list or note alone up to 600 px of room, else side by side; note bar with back, project crumb, not saved, color dot, preview, to desktop, "…" with colors, look switch; rows with tools | `src/HangarNarrowLayout.tsx:32-150` | as above | SZ | M |
| | Paper grid: cards on `--table`, `minmax(260px, 1fr)`, one column below 560 px, list order; card with title button, up to 8 card lines (tickable tasks, bullets, headings, text), fade only on real overflow (from 156 px), clipped checkboxes are no tab stop; meta line; tools on hover and focus; card lifts 2 px on hover | `src/PaperLayout.tsx:44-57`, `:100-118`, `:216-344` | `list_notes`, `read_note`, `write_note`, `to_desktop` | SZ (UIA Grid or List, checkboxes as Toggle) | L |
| | Paper arrows: Up and Down by the column count, Home and End first and last card, a shorter last row lands on the last card | `src/PaperLayout.tsx:52-57`, `src/useNotesArea.tsx:1813-1862` | none | SZ | S |
| | Paper tick on a card: the open note through the editor, others read fresh and written only if the line is unchanged; never for notes on the desktop; ticks run one after another | `src/useNotesArea.tsx:1466-1510` | `read_note`, `write_note` | logic | M |
| | Paper sheet: modal over the grid (grid inert), focus trap; Escape, cross or a click beside closes; focus back to the card; colors as radio group in the head; notices inside the sheet | `src/PaperLayout.tsx:59-209`, `src/paperSheet.ts` | as editor | SZ modal layer in the same window | L |
| | Paper empty state: three slips (mint, lemon, sky) | `src/PaperLayout.tsx:347-355` | none | SZ | S |

## Sticky note window (`note-<scope>-<id>`)
The editor rows above apply here as well. Built in M1b as `crates/hangar-note-win/src/win/sticky.rs`
with its pure parts in `sticky_view.rs`; decisions in [[0009-native-sticky-window]], evidence in
[[native-sticky-measurement]].

| Done | Feature | Source | Core call | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| x | Window: frameless, resizable, not maximizable, 320 × 320, minimum 200 × 160, on top per note, native theme, hidden until ready; title "<title> · Hangar Note" (60 characters, invisible characters removed) for the taskbar and Alt+Tab | `src-tauri/src/windows.rs:569-653`, `crates/hangar-note-core/src/bounds.rs:10-13` | `get_sticky`, `window_ready` | SC (`WS_POPUP`, `WS_THICKFRAME`, `WM_NCCALCSIZE`, `WM_NCHITTEST`, DWM shadow and corner preference): `win::sticky`, `sticky_view::hit_test`, cloaked until painted, the title from `ui::titles::sticky_window_title` | M |
| x | Head as drag area (36 px, head tone, grab cursor, tooltip): Hangar look with title, progress, +; Paper look with + and fill; then compact Drive sign, "…", close | `src/NoteWindow.tsx:539-587`, `src/styles.css:501-517` | none | SZ, `HTCAPTION` outside the buttons: done in M1b (`sticky_view::head_layout`, both looks, buttons with hover, press, tooltip, keyboard focus and UIA Invoke); M1c: "…", the compact Drive sign (`win::icons`), the move cursor `IDC_SIZEALL` and "Drag to move" relayed to the tooltip, Paper head 40 px | M |
| x | New note: + and Ctrl+N open a sticky note in the same scope, offset by 32 px (`App::create_new`, `bounds::cascade`) | `src/NoteWindow.tsx:412-415`, `src-tauri/src/windows.rs:693-722`, `crates/hangar-note-core/src/bounds.rs:15` | `new_sticky` | SZ button | S |
| | Menu: heading "Color" with 8 swatches (radio), always on top (check), all notes, delete note (writable only); arrows; Escape back to the button; a click outside closes | `src/NoteWindow.tsx:589-663`, `src/menuKeys.ts` | `set_note_color`, `set_note_on_top`, `open_hub`, `delete_note` | SZ child window `win::sticky_menu` (layout and keys `sticky_menu`, `ui::menu`), UIA Menu with RadioButton and MenuItem; "All notes" left out until M3b ([[0009-native-sticky-window]]) | M |
| x | Close: saves, title from the first line, an empty new note goes to the trash; unsaved keeps the window open with "Copy as Markdown", a second try within 10 s closes; Alt+F4 takes the same path | `src/NoteWindow.tsx:270-306`, `src-tauri/src/windows.rs:973-977` | `close_note`, `delete_note`, `rename_note`, `copy_text` | OS plus logic: done in M1b (`sticky_view::close_step`, `Sticky::request_close`, `WM_CLOSE`); "Copy as Markdown" with the message area of M1c (`win::clipboard`) | M |
| x | Empty note gets the focus on open (`Sticky::show`) | `src/NoteWindow.tsx:220-245` | `write_sticky` | RE | S |
| x | Formatting bar ("Formatting" toolbar): B, I, S, bullet, checklist with shortcut tooltips; a click keeps focus and selection; shown on focus or hover; Hangar look: fixed place at the bottom plus save state ("Saved", "Saving", "Not saved"); Paper look: floating pill | `src/NoteWindow.tsx:777-817`, `src/styles.css:3905`, `:3962` | none | SZ child window `win::sticky_bar`, layout `sticky_bottom`, buttons never take focus, UIA ToolBar | M |
| x | Messages: load failed, loading, read-only, too large (over 1 MiB), save error, deleted outside (with copy), conflict (reload with confirmation, cancel, copy), close unsaved; status and alert roles | `src/NoteWindow.tsx:666-775` | `get_sticky`, `copy_text` | SZ stack `sticky_messages` with SZ buttons, `UiaRaiseNotificationEvent`; "loading" not rebuilt, the window shows only once read ([[0009-native-sticky-window]]) | M |
| x | Outside change: takes the new text without a click while nothing is unsaved; `not-found` shows "deleted outside" (`Sticky::on_reload` on the poll of `watch.rs`; the sentence for now in the notice line, its copy action with M1c) | `src/NoteWindow.tsx:342-359` | event `note-changed-outside`, `get_sticky` | in process | S |
| | Core requests: delete (saves first), flush, color change from the notes area | `src/NoteWindow.tsx:382-410` | events `note-delete-requested`, `note-flush-requested`, `note-look-changed`; `note_flushed` | in process: delete from the menu saves first (M1c, `Sticky::delete`); the requests of the notes area come with it (M3) | S |
| x | Status line (23 px): line number switch (applies to all sticky notes), Drive cloud; below 260 px the selection replaces line and column, below 300 px no Drive text, below 170 px no position | `src/NoteWindow.tsx:820-831`, `src/CursorFooter.tsx`, `src/styles.css:705-722` | `drive_sync_status` | SZ: `sticky_bottom::footer_layout`, `ui::footer`, the switch writes `settings.json` (M1c) | S |
| x | Look follows the settings and keeps editor, caret and pending save | `src/NoteWindow.tsx:516-517` | event `settings-changed` | logic: the worker watches `settings.json` (`Done::Polled`), `App::apply_settings` (M1c) | S |
| x | Keep place and size: 500 ms delay, not while minimized or maximized, pushed onto visible monitors at start (`Sticky::flush_place`, `sticky_view::to_logical`, `bounds::place`) | `src-tauri/src/windows.rs:53`, `:379-447`, `crates/hangar-note-core/src/bounds.rs:55-140` | internal | OS (`WM_EXITSIZEMOVE`, `WM_WINDOWPOSCHANGED`) | S |

## Tray

| Done | Feature | Source | Core call | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| | Icon (the window icon) and tooltip "Hangar Note" | `src-tauri/src/tray.rs:173-197` | internal | OS (`Shell_NotifyIconW`, version 4) | S |
| | Menu: All notes, New note (sticky note in General), Show all notes (every sticky note to the front), separator, Quit | `src-tauri/src/tray.rs:134-171` | `open_hub`, `create_sticky`, `show_all_stickies`, `quit` | SC (`TrackPopupMenuEx` after `SetForegroundWindow`) | S |
| | Left click opens the notes area | `src-tauri/src/tray.rs:173-197` | `open_hub` | OS | S |
| | Translated texts (64 characters, control characters removed, empty means English); natively straight from the Rust i18n module, the `may_set_labels` check goes away | `src-tauri/src/tray.rs:27-128` | `set_tray_labels` | direct | S |
| | Quit: every editor saves; one that does not keeps the app and comes to the front; a second quit within 10 s quits anyway; 2 s to answer | `src-tauri/src/windows.rs:828-865`, `crates/hangar-note-core/src/replies.rs:68` | internal | logic | S |
| | Recreate the icon after an Explorer restart | none | none | OS (`TaskbarCreated`) | S |
| | Without a working tray: closing the notes area closes it, the last window quits | `src-tauri/src/tray.rs:1-8` | internal | logic | S |
| | Save everything when Windows signs out | none | none | OS (`WM_QUERYENDSESSION`, `WM_ENDSESSION`): built in M1b on every sticky note (`App::save_everything`, `App::drain`); open until a real sign out is measured ([[0009-native-sticky-window]], Unverified) | S |

> [!question] Unverified
> Whether the Tauri app today recreates the tray icon after an Explorer restart, and whether it
> saves on sign out. Parity means at least what the Tauri app does; both rows are worth doing
> either way.

## Settings

| Done | Feature | Source | Core call | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| | Head: back (tooltip), heading "Settings"; Escape and focus back to the opener; a centred column up to 880 px | `src/NotesSettings.tsx:66-77`, `src/useNotesArea.tsx:2167-2180` | none | SZ plus SC | S |
| | Language: "Like the system" plus 12 languages in their own names, up to 420 px wide | `src/NotesSettings.tsx:79-95` | `set_settings` | SC combo box or SZ | S |
| | Theme: segments System, Light, Dark | `src/NotesSettings.tsx:97-115` | `set_settings` | SZ radio segments | S |
| | Look: two cards with mini preview, name, check mark and hint text | `src/NotesSettings.tsx:117-145`, `:286-317` | `set_settings` | SZ | M |
| | Color of new notes: 8 round swatches as radio group with check mark | `src/NotesSettings.tsx:147-168` | `set_settings` | SZ | S |
| | Color names: 8 fields with swatch, default name as placeholder, 40 characters, saved on blur and Enter | `src/NotesSettings.tsx:170-202` | `set_settings` | SC edit with cue banner | S |
| | Start with the system: checkbox with the OS state | `src/NotesSettings.tsx:204-221` | `set_autostart`, `get_settings` | SC checkbox; registry `Run` key replaces `tauri-plugin-autostart` | S |
| | Hangar Drive: a sentence per state with icon and tone, status role; "Last synced" refreshed every 30 s | `src/NotesSettings.tsx:231-283` | `drive_sync_status`, event `drive-sync-changed` | SZ | S |
| | Error line when a change failed | `src/NotesSettings.tsx:225` | none | SZ | S |

## Trash ("Recently deleted")

| Done | Feature | Source | Core call | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| | List of the shown scopes, newest first: 3 px edge, title, project in mixed views, relative time with a full sentence for screen readers and tooltip | `src/Trash.tsx:51-69`, `:121-171` | `list_trash` | SZ list with UIA | M |
| | Restore button per row, named after the note; the row disappears | `src/Trash.tsx:149-167`, `src/useNotesArea.tsx:1283` | `restore_note` | SC button in an SZ row | S |
| | Read-only: a sentence instead of the buttons | `src/Trash.tsx:102-104` | `get_status` | SZ | S |
| | Error with "Try again" (gets the focus), empty with "Back to the notes" | `src/Trash.tsx:105-120` | `list_trash` | SZ | S |
| | Escape goes back wherever the focus is; focus to the opener | `src/Trash.tsx:39-49` | none | logic | S |
| | Placement per look: Hangar in place of list and note with the sidebar marked; Paper on `--table` | `src/NotesArea.tsx:338-359` | none | layout | S |

## Dialogs, menus, notices

| Done | Feature | Source | Core call | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| | Shortcut dialog: modal, up to 420 px, 10 entries, cross, Escape, click on the backdrop; focus back | `src/KeysDialog.tsx:12-97` | none | SZ modal popup | S |
| | Export save dialog opened by the core; success as info "Saved: <path>" | `src-tauri/src/commands.rs:351-378`, `src/useNotesArea.tsx:2012-2022` | `export_note` | OS (`IFileSaveDialog`, replaces `tauri-plugin-dialog`) | S |
| | Popup menus: at a button or point, kept inside the window before the first paint, take the focus; Escape, click outside or window blur closes; focus back after a choice; grow from the opening side (150 ms) | `src/PopupMenu.tsx`, `src/menuPlacement.ts`, `src/useNotesArea.tsx:1929-1945` | none | SC with `TPM_*` alignment, SZ for swatch menus; the sticky note's menu is built (M1c, `win::sticky_menu`), the notes area's menus are open | M |
| | Menu kinds: `project`, `note`, `noteActions`, `noteColor`, `rowColor`, `row`, `navColor` | `src/useNotesArea.tsx:2330-2385` | as list | SC or SZ | in the row above |
| | Notice slot: one floating toast at the bottom (over the status line; inside the sheet in Paper); info 6 s, paused on hover and focus; errors stay; close button; actions undo, retry, open notes folder, reload list, copy as Markdown, reload; two live regions (polite always, alert for errors); focus handed on when a notice leaves | `src/NoticeSlot.tsx`, `src/notices.ts`, `src/NotesArea.tsx:292` | per action | SZ plus `UiaRaiseNotificationEvent` | M |
| | Bubbles of the read-only chip and the Drive sign: Escape or blur closes | `src/NoteParts.tsx:191-228`, `src/DriveSign.tsx:180-221` | none | SZ tooltip-like popup | S |
| | Clipboard for copy note and copy text (at most 1 MiB) | `src-tauri/src/commands.rs:426-437`, `src-tauri/src/windows.rs:302` | `copy_note`, `copy_text` | OS clipboard, replaces `tauri-plugin-clipboard-manager`: `win::clipboard` (M1c, copy text; copy note with the notes area) | S |

## Read-only state

| Done | Feature | Source | Core call | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| | Cause `otherWriter` or `lockFailed`, each with its sentence | `src/api.ts:79-80`, `src/useNotesArea.tsx:2408-2413` | `get_status` | logic | S |
| | Chip beside the search: lock plus "Read-only", text drops in a narrow list head; tooltip; click or Enter opens a bubble | `src/NoteParts.tsx:191-228` | none | SZ | S |
| | Effects: editor read-only; new and + disabled; rename disabled; delete missing from menus; card ticks disabled; trash without restore; sticky note shows the read-only message without formatting bar and delete; quick note and capture open no draft | `src/NoteWindow.tsx:646`, `:670-674`, `:777`, `src/PaperLayout.tsx:221`, `src/Trash.tsx:102` | `get_status` | logic: the sticky note's part is done (read-only message, no bar, no delete, + disabled; M1c), the notes area's is open | S |
| | The app's own data stays writable: colors, color names, sticky places ([[0002-hangar-notes-takeover]]) | `crates/hangar-note-core/src/access.rs` | `set_note_color` and others | logic | S |

## Hangar Drive sign
Behavior per [[0006-sync-through-hangar-drive]].

| Done | Feature | Source | Core call | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| | Sign in the title area: the Hangar Drive logo (`src/assets/hangar-drive/`, MIT, with its NOTICE) as icon button before the look switch; compact (14 px) in the sticky head; absent when Drive is absent | `src/DriveSign.tsx:141-224`, `src/LookSwitch.tsx:39`, `src/NoteWindow.tsx:561` | `drive_sync_status`, event `drive-sync-changed` | SZ, logo converted to GDI path data: the compact sign of the sticky note is built (M1c, `icons::logo`, `win::icons`), the title area's comes with the notes area | M |
| | States: `problem` orange "!" (`--warn`); `syncing` three running dots, the logo breathes; `quiet` grey clock; `synced` green check (`--drive`) that pops once when coming from syncing | `src/driveSync.ts`, `src/DriveSign.tsx` | as above | SZ plus motion: the states drawn statically (M1c, `drive::sign`), the motion in M6 | M |
| | Bubble: a sentence per state; while active conflicts, waiting or paused with plural forms; "Last synced" every 30 s | `src/DriveSign.tsx:108-135` | as above | SZ | S |
| | Mark per row: cloud with check before the time, only when synced | `src/NoteParts.tsx:283-293` | as above (synced ids) | SZ | S |

The status line mark and the settings section are rows of their own sections above.

## Window sizes, DPI, layout

| Done | Item | Value | Source | Native | Effort |
| --- | --- | --- | --- | --- | --- |
| | Minimum sizes (the sticky note's done in M1b through `WM_GETMINMAXINFO` and `dpi::sticky_min_size`; the notes area's open) | notes area 420 × 420, sticky note 200 × 160, in logical px | `src-tauri/src/windows.rs:48-51`, `crates/hangar-note-core/src/bounds.rs:10-13` | `WM_GETMINMAXINFO` scaled by DPI | S |
| x | Bounds logic (used by `win::sticky` and `App::create_new`) | `place` moves unreachable places to the primary monitor; `is_reachable`, `cascade` | `crates/hangar-note-core/src/bounds.rs:55-140` | unchanged in the core | S |
| x | Monitors | work area per monitor divided by its scale; an approximation with mixed DPI | `src-tauri/src/windows.rs:449-474` | exact per monitor (`EnumDisplayMonitors`, `GetDpiForMonitor`): `win::monitors`, `sticky_view::to_device` back through the monitor holding most of a place; `meta.json` keeps logical px for compatibility | M |
| | DPI mode | the WebView scales itself; no windows in `tauri.conf.json` | `src-tauri/tauri.conf.json:13` | manifest PerMonitorV2, take the suggested rectangle of `WM_DPICHANGED`, fonts, icons and metrics per DPI | M |
| | Breakpoints | 760, 608, 600, 560, 480, 460, 424 px; sticky container rules at 260, 300, 170, 190 px | `src/looks.ts:26-41`, `src/styles.css:705-722` | own layout with breakpoints in logical px | M |
| | Type sizes | base 13 px (notes area), 14 px (sticky note), editor 15 px in the notes area ([[usability-pass]]) | `src/styles.css:84`, `:496` | DirectWrite times the DPI factor | S |

> [!question] Unverified
> The behavior of 125 % and 150 % scaling and of moving a window between monitors of different
> scale is an open manual check in [[0007-native-windows-ui]].

## Motion

| Done | Element | Motion |
| --- | --- | --- |
| | Icon buttons, tabs, sidebar entries, look options, chip, rows, trash rows, look cards | background 120 ms (rows in Hangar wide 100 ms) |
| | Press | scale to 0.97 for 120 ms |
| | Menus | opacity plus scale from 0.97, 150 ms, from the opening side; closing without motion |
| | Formatting bar | fade 140 ms; Paper pill 140 ms; Hangar without |
| | Sidebar width and fold button | 180 ms; off while dragging |
| | Section chevrons | rotation 150 ms |
| | Overlay sidebar | scrim fade 160 ms, panel 200 ms |
| | Drive | badge pop 320 ms with overshoot; dots 1.2 s and logo breathing 2.4 s, endless |
| | Bubbles, row tools, meta, card tools | opacity 120 ms |
| | Toast | in from below 200 ms; notice fade 150 ms |
| | Card | lift 2 px, 160 ms, fine pointer only |
| | Paper sheet | scrim 240 ms, sheet scale from 0.96, 240 ms |
| | Reduced motion | everything 0 ms except: tools 80 ms opacity; menus, bar, notices 80 ms fade; sheet, scrim, toast 120 ms fade; no lift, no press; Drive dots stand in a row |

Source: `src/styles.css` (reduced motion at `:1616`, `:2644`, `:4047`). Natively a small animation
clock with the `cubic-bezier(0.2, 0, 0, 1)` easing, switched off by
`SPI_GETCLIENTAREAANIMATION`. Effort M.

## Keyboard shortcuts
Defined in `src/shortcuts.ts`. AltGr never fires (`src/shortcuts.ts:57-61`); letters match by the
key (Dvorak), without Latin letters by position; digits always by position. Natively the shortcuts
again live in one module with tests (root project rules).

| Done | Key | Where | Effect | Source |
| --- | --- | --- | --- | --- |
| x | Ctrl+N | sticky note | new sticky note; the editor reports it (`EditorEvents::action`), the head too (`shortcuts::head_key`), and the sticky note opens one (M1b) | `src/shortcuts.ts:80` |
| x | Ctrl+B, Ctrl+I | editor (both windows) | bold, italic; `crates/hangar-note-win/src/shortcuts.rs` | `src/shortcuts.ts:82-84` |
| x | Ctrl+Shift+X | editor | strike | `src/shortcuts.ts:69` |
| x | Ctrl+Shift+8, Ctrl+Shift+9 | editor | bullet, checklist | `src/shortcuts.ts:71-73` |
| x | Escape | sticky note | close the menu (focus to its button) or leave editor and bar; leaving the editor is done in M1b (the focus goes to the window), the menu in M1c (Escape gives the focus back to "…") | `src/shortcuts.ts:66`, `src/NoteWindow.tsx:423-432` |
| | Ctrl+Shift+N | notes area | quick note in the shown level (not in Team) | `src/shortcuts.ts:97` |
| | F2 | notes area; color row | rename the open note; rename the color | `src/shortcuts.ts:96`, `:228-232` |
| | Ctrl+1, Ctrl+2, Ctrl+3 | notes area, anywhere | Private, Project, Team | `src/shortcuts.ts:105-109` |
| | Ctrl+Shift+S | notes area, anywhere, editor included | fold or unfold the sidebar | `src/shortcuts.ts:118-120` |
| | Delete | row or card | to the trash with undo | `src/shortcuts.ts:218` |
| | Menu key, Shift+F10 | row, card, color row | context menu | `src/shortcuts.ts:219-221` |
| | Arrows | rows | previous or next; above the first into the search | `src/useNotesArea.tsx:1813-1856` |
| | Arrows, Home, End | Paper cards | grid by columns, first and last card | `src/useNotesArea.tsx:1857-1862` |
| | Arrows, Home, End | sidebar | roving focus with wrap, footer included | `src/shortcuts.ts:160-180` |
| | Left, Right, Home, End; Down, Enter, Space on Project | level tabs | move and select; open the project menu | `src/shortcuts.ts:133-151`, `src/LevelBar.tsx:33-52` |
| | Arrows, Home, End | look switch | choose (RTL aware) | `src/shortcuts.ts:188-211` |
| | Left, Right (Shift), Home, End, Enter, double click | column edges | 8 px (32 px), limits, default width | `src/columnWidth.ts`, `src/ColumnResize.tsx` |
| | Escape, Down | search field | clear; into the list | `src/NoteParts.tsx:44-51` |
| | Enter, Escape | title field; color name field | save; cancel or keep | `src/NoteParts.tsx:419-428`, `src/Sidebar.tsx:553-562` |
| | Up, Down, Home, End, Escape | popup menus | WAI-ARIA menu; the sticky note's menu in M1c (`shortcuts::menu_key`, `sticky_menu::menu_step`) | `src/menuKeys.ts` |
| | Down opens; Up, Down; Right, Enter, Space into a submenu; Left back; Escape one level; Tab closes all; first letter jumps | app menu | WAI-ARIA menu bar | `src/AppMenu.tsx:1-8`, `src/menuNav.ts` |
| | Escape, Tab, Shift+Tab | Paper sheet | close; focus trap | `src/PaperLayout.tsx:78-98` |
| | Escape | trash, settings, overlay sidebar, shortcut dialog, bubbles | back or close | `src/Trash.tsx:39-49`, `src/KeysDialog.tsx:72-75` |
| x | Tab, Shift+Tab; Enter, Backspace | editor in list lines | indent, outdent; continue the list, drop the prefix | `src/editor.ts:287-303` |
| x | Ctrl+Z, Ctrl+Y, Ctrl+A | editor; named in the app menu | undo, redo, select all | `src/shortcuts.ts:235-242` |
| x | Alt+F4 | sticky note | the close path with saving (`WM_CLOSE` to `Sticky::request_close`) | `src-tauri/src/windows.rs:973-977` |

Natively the WebView keys (F5, F3, Ctrl+R, Ctrl+P, Ctrl+F) need no blocking. RichEdit's own
shortcuts are caught before RichEdit sees them through a subclass of the control
(`shortcuts::editor_key`, [[0008-native-editor-on-richedit]]): the app's keys act, every other
Ctrl key except the editing and moving ones is swallowed.

> [!warning] Finding
> The app menu labels "New note" with Ctrl+N (`src/appMenuItems.ts:37`), but the notes area does
> not bind Ctrl+N (`src/useNotesArea.tsx:1537` skips `newNote`); its quick note is Ctrl+Shift+N,
> which the shortcut dialog names correctly. Fix the label before porting, or bind Ctrl+N in the
> notes area.

## i18n

| Done | Item | Today | Native | Effort |
| --- | --- | --- | --- | --- |
| x | Languages | 12: de, en, el, es, fr, it, ja, pl, pt (pt-BR), ru, tr, zh (simplified); order de, en, then by code; `src/i18n.ts` (`LANGUAGES`), `crates/hangar-note-core/src/settings.rs:21` | `Language` in `crates/hangar-note-core/src/i18n.rs`, tested against `settings::LANGUAGES` | S |
| x | Keys | 238 per language, 14 of them in 7 plural pairs; since M0a in `i18n/<language>.json` at the repository root, flat keys, imported by `src/i18n.ts` | the same files embedded with `include_str!`; `build.rs` generates the enums `Key` and `Plural` from `i18n/en.json`, so an unknown key does not compile; tests for equal keys, no empty text and equal placeholders ([[0007-native-windows-ui]]) | M |
| x | Placeholders | `{name}`, the same in every language, tested (`src/i18n.test.ts`) | `t_with` fills them, an unknown one stays; the test is ported | S |
| | Form of address | informal (German "du"); ja and zh neutral polite | content unchanged | S |
| | Detection | primary subtag, every zh variant to zh, unknown to en | `GetUserPreferredUILanguages` | S |
| | Switching at runtime | every window follows `settings-changed`; tray texts and sticky titles are reset (`src/appSettings.ts:135-142`, `src-tauri/src/commands.rs:565-583`) | relabel every window, rebuild menus: the sticky notes follow (M1c, `Sticky::relabel`), the tray and the notes area come with them | M |
| | RTL | none of the 12 is RTL; some code is RTL aware | not needed | S |

## Accessibility
Every self-drawn control gets its UI Automation provider in the same milestone
([[0007-native-windows-ui]]). Test with Narrator, NVDA and Accessibility Insights.

| Done | Pattern today | Where | Native | Effort |
| --- | --- | --- | --- | --- |
| | `navigation` with current page | sidebar | UIA fragment with SelectionItem | part of the SZ block (L) |
| | `tablist`, `tab`, `tabpanel` | levels | UIA Tab, TabItem, Pane | SZ block |
| | `radiogroup`, `radio` | look switch, new note color, sheet colors | UIA RadioButton plus SelectionItem | SZ block |
| | `switch` | theme, line numbers | UIA Button with Toggle | SZ block |
| | `separator` with values | column edges | UIA Thumb or Slider with RangeValue | SZ block |
| | `menu` and its items | app menu, popup menus, sticky menu | SC menus bring it; SZ swatch popups need their own: the sticky note's menu (M1c) | S |
| x | `toolbar` | formatting bar | UIA ToolBar (M1c, `win::sticky_bar`) | SZ block |
| | `dialog` with modal state | overlay sidebar, Paper sheet, shortcut dialog | UIA Window, `IsModal` through WindowPattern | SZ block |
| | `status`, `alert`, live regions | notices, sticky messages, Drive sentence | `UiaRaiseNotificationEvent`, LiveSetting: the sticky note's messages (M1c); the notes area's toasts open | M |
| | `region` | preview | RichEdit with its own UIA name | S |
| | `group` | status line, swatch groups | UIA Group | SZ block |
| | `note` with a description | chip and Drive bubbles | HelpText or FullDescription | SZ block |
| | pressed, expanded, has popup, controls | color filter, sections, menu buttons | Toggle, ExpandCollapse | SZ block |
| x | read-only editor | editor | `ValuePattern.IsReadOnly` from RichEdit, verified ([[native-editor-measurement]]); the name from `note.editorLabel` through `IAccPropServices` | S |
| | screen reader only texts | progress, times, status (`src/NoteParts.tsx:165`, `:236-239`, `src/Trash.tsx:144`) | the UIA Name instead of the visible text | SZ block |
| | Focus handling | roving tab index (sidebar, tabs, rows, cards, look switch); focus back to the opener; fallback focus when a notice leaves; focus trap in the sheet; inert behind modals; focus to the fold button and to the new look switch | one focus manager per window (one HWND, many virtual elements) plus UIA `FocusChanged` | L |
| | Focus ring | 2 px in `--accent`, 1 px offset, keyboard only (`src/styles.css:156-159`) | `WM_UPDATEUISTATE`, `UISF_HIDEFOCUS` | S |
| | Targets and contrast | targets at least 32 × 32 px; text 4.5 : 1, edges and rings 3 : 1 (`src/colors.test.ts`) | port the tests | S |
| | Reduced motion | see Motion | `SPI_GETCLIENTAREAANIMATION` | S |

> [!question] Unverified
> Whether Msftedit reports `IsReadOnly` and the text pattern to UI Automation as expected, and
> since which Windows version `UiaRaiseNotificationEvent` exists (assumed 10 1709, within the
> 1809 floor).

## Tokens and colors of both schemes

### App tokens (`src/styles.css:17-118`)

| Token | Dark (default) | Light |
| --- | --- | --- |
| `--bg` | #0e1116 | #ffffff |
| `--panel` | #151a21 | #f3f5f8 |
| `--panel-raised` | #1c222b | #ffffff |
| `--hover` | #222a35 | #e6eaef |
| `--border` | #262e39 | #d0d7de |
| `--text` | #d6dde6 | #1f2328 |
| `--muted` | #8592a3 | #59636e |
| `--accent`, `--primary` | #ffb547 | #875801 |
| `--primary-hover` | #ffc674 | #784e02 |
| `--on-primary` | #0e1116 | #ffffff |
| `--error`, `--danger` | #f47067 | #cf222e |
| `--selected` | #2b251c | #f3efe7 |
| `--table` | #0e1116 | #f3f5f8 |
| `--ok` | #57ab5a | #1a7f37 |
| `--drive` | #4fd1a5 | #0b7a5a |
| `--on-drive` | #0e1116 | #ffffff |
| `--warn` | #f0883e | #b35900 |
| `--on-warn` | #0e1116 | #ffffff |
| `--scrim` | rgb(0 0 0 / 55%) | rgb(31 35 40 / 28%) |
| `--shadow` | rgb(0 0 0 / 45%) | rgb(31 35 40 / 18%) |
| `--note-selection` | rgb(90 169 255 / 30%) | rgb(9 105 218 / 22%) |
| `--swatch-border` | rgb(255 255 255 / 22%) | #6e7781 |
| `--brand-n` | #ffb547 | #d98a14 |
| `--brand-mark` | #f2e3c6 | #8a6420 |

The same in both schemes: `--side-head` 52px, `--foot-height` 49px, `--edge-toggle-size` 23px,
`--edge-toggle-inset` 8px, `--edge-room` 40px, `--row-inset` 10px, `--row-gap` 1px,
`--row-radius` 6px, `--space-1/2/3` 8/16/24px, `--radius` 8px, `--ease-out`
cubic-bezier(0.2, 0, 0, 1). Fonts: Segoe UI Variable Text, Segoe UI, Selawik, system-ui at 13 px;
`--mono` Cascadia Mono, Cascadia Code, Consolas, DejaVu Sans Mono, monospace.

"System" follows the OS scheme (`src/appSettings.ts:69`). Natively: read `AppsUseLightTheme` and
react to `WM_SETTINGCHANGE` with "ImmersiveColorSet".

### Note tones (`src/colors.ts:40-77`)
Text, muted text and accent: light #1f2328 / #4b525a / #875801, dark #e6edf3 / #b3bcc6 / #ffb547.

| Color | Light: background / head / edge | Dark: background / head / edge |
| --- | --- | --- |
| lemon (default) | #fff7c2 / #fbec9a / #8f7600 | #3a3415 / #47401a / #e3c84a |
| peach | #ffe6d1 / #fdd3b0 / #c25a16 | #3e2a1c / #4b3322 / #f0955a |
| mint | #dcf5e5 / #c3ecd2 / #2f8a5e | #1d382a / #244433 / #5cc08b |
| sky | #dcedfd / #c5e0fa / #3b82d6 | #1b2f46 / #223a55 / #5aa9ff |
| lilac | #ede5ff / #ddd0fb / #8a63d2 | #2e2645 / #382e54 / #a98bf0 |
| rose | #ffe2eb / #fbcbda / #c94473 | #40232f / #4d2a39 / #ee77a0 |
| sand | #f4ecdc / #e9dcc4 / #96764a | #383127 / #443c30 / #cbb08a |
| slate | #e5e9ef / #d3dae3 / #6e7781 | #262d36 / #303843 / #8592a3 |

Swatches and filter dots use the light head tone in both themes (`swatchColor`,
`src/colors.ts:125`). Derived variables: `--note-*` (`toneVariables`, `:130`) and `--row-*`
(`rowToneVariables`, `:146`). Mixes with `color-mix` exist for the gutter (12, 55 and 85 %,
`src/editor.ts:161-174`) and the status line (head tone at 60 % into the background,
[[usability-pass]]); natively a mixing function in sRGB.

| Done | Item | Effort |
| --- | --- | --- |
| | App tokens and note tones as Rust constants for both schemes | S |
| | sRGB mixing function for the derived tones | S |
| | Contrast tests from `src/colors.test.ts` ported | S |
| | Theme switch live (setting and system) | S |

## Commands and events the native UI calls in the core
Natively IPC and capabilities go away: the UI calls the same core functions that
`src-tauri/src/commands.rs` delegates to today. 38 commands are registered
(`src-tauri/src/lib.rs`); a sticky note may use 16 of them (`src-tauri/capabilities/note.json`),
the notes area the rest (`src-tauri/capabilities/hub.json`).

| Done | Command | Purpose | Core call today | Hub | Sticky |
| --- | --- | --- | --- | --- | --- |
| | `get_status` | access (writable, or read-only with cause), root kind, project | status plus `requests.project()` | yes | yes |
| | `take_hub_requests` | requests from the CLI and Hangar | `requests.take()` | yes | |
| | `list_note_folders` | scopes with name, count, change | `service.list_folders()` | yes | |
| | `list_notes` | rows of a scope with a 16 KiB preview | `service.list_notes` | yes | |
| | `search_notes` | search over all notes | `service.search` | yes | |
| | `read_note` | open a note for editing, with version | `service.open_note` | yes | |
| x | `get_sticky` | the note of the own sticky window; natively `Job::Read` | `windows::sticky_note` | | yes |
| | `write_note` | save with `expected`; answers the new version, `on-desktop` or `changed` | `service.write` | yes | |
| x | `write_sticky` | the sticky note saves its own note; natively `Job::Write` | `service.write(Editor::Sticky, …)` | | yes |
| | `create_note` | a new empty note | `service.create_untitled` | yes | |
| x | `new_sticky` | a new sticky note beside the current one; natively `App::create_new` | `windows::create_sticky` | | yes |
| | `rename_note` | set the title (by person) and retitle the sticky window | `service.rename`, `windows::retitle_sticky` | yes | yes |
| | `delete_note` | to the trash; an open sticky note saves first | `windows::delete_note` | yes | yes |
| | `note_flushed` | answer to a delete or flush request | `replies.answer` | yes | yes |
| | `list_trash` | trash of a scope | `service.list_trash` | yes | |
| | `restore_note` | restore | `service.restore` | yes | |
| | `set_note_color` | set the color, tell the sticky note | `service.set_color`, `windows::notify_sticky` | yes | yes |
| | `set_note_on_top` | sticky note always on top | meta plus the window flag | | yes |
| | `to_desktop` | to the desktop or to the front | `windows::open_sticky` | yes | |
| | `from_desktop` | "Edit here": the sticky note saves and closes | `windows::return_sticky` | yes | |
| x | `close_note` | the sticky note closes itself; natively `Job::Close` | `windows::close_sticky` | | yes |
| | `export_note` | save dialog plus writing the `.md` | `store.note_for_export`, `export::write` | yes | |
| | `reveal_note` | show the file in Explorer | `desktop::reveal` | yes | |
| | `reveal_notes_folder` | open the notes folder | `desktop::open_folder` | yes | |
| | `copy_note` | the saved note to the clipboard | `store.read_note`, clipboard | yes | |
| | `copy_text` | unsaved text to the clipboard (1 MiB) | `windows::check_copy`, clipboard | yes | yes |
| | `open_hub` | open the notes area or bring it to the front | `windows::open_hub` | | yes |
| | `get_settings` | settings plus autostart state | `settings.get`, autostart | yes | yes |
| | `set_settings` | language, theme, new note color, color names, look | `settings.set`, `apply_theme`, event | yes | |
| | `set_hub_on_top` | notes area always on top | `settings.set_hub_on_top` | yes | |
| | `set_sidebar_open` | sidebar state | `settings.set_sidebar_open` | yes | |
| | `set_sidebar_width` | sidebar width | `settings.set_sidebar_width` | yes | |
| | `set_list_width` | list width or `null` | `settings.set_list_width` | yes | |
| | `set_last_project` | last project | `settings.set_last_project` | yes | |
| | `set_autostart` | autostart on or off | autostart plugin | yes | |
| | `set_tray_labels` | tray texts, sticky titles; dropped natively | `tray::set_labels`, `retitle_stickies` | yes | yes |
| x | `window_ready` | show the window after the first render; natively after the first paint | `windows::show_and_focus` | yes | yes |
| | `drive_sync_status` | the Drive view | `drive.view()` | yes | yes |

The tray calls `windows::create_sticky`, `windows::show_all_stickies` and `windows::quit`
directly. The Tauri plugins in use need native replacements: single instance, autostart (registry
`Run`), save dialog (`IFileSaveDialog`), clipboard.

Events, all defined in `src-tauri/src/windows.rs:62-83`:

| Done | Event | Target | Purpose | Native replacement |
| --- | --- | --- | --- | --- |
| | `notes-changed` | hub | reload list and folders (own changes and a 1 s poll, `crates/hangar-note-core/src/watch.rs:33`) | channel or `PostMessage` to the hub |
| | `settings-changed` | all | new settings | broadcast to every window |
| | `hub-requests` | hub | fetch requests | `PostMessage` |
| x | `note-close-requested` | one sticky | Alt+F4 or close: save first | dropped, the window handles `WM_CLOSE` |
| | `note-delete-requested` | one sticky | delete from the hub, saves first | direct call on the sticky object |
| | `note-flush-requested` | hub and sticky | before quit, "Edit here", Hangar's flush | direct call; answer synchronous or through `note_flushed` |
| | `note-look-changed` | one sticky | color changed in the hub | direct call |
| x | `note-changed-outside` | one sticky | file changed outside | direct call: the app's poll asks the worker to read each sticky note of a changed scope (`Done::Polled`) |
| | `drive-sync-changed` | all | Drive view changed (only on change) | `drive::ViewSink` (`crates/hangar-note-core/src/drive/worker.rs:53`, implemented in `src-tauri/src/lib.rs:49`) as broadcast |

New OS events natively: `WM_DPICHANGED`, `WM_SETTINGCHANGE` (theme), `TaskbarCreated`,
`WM_ACTIVATE` (recheck status), `WM_QUERYENDSESSION` and `WM_ENDSESSION`.

**Threading.** `return_sticky` and `delete_note` wait up to 2 s for answers
(`src-tauri/src/windows.rs:743-808`) and therefore never run on the main thread. Natively the
same holds: the sticky window lives on the UI thread, the waiting runs on a worker that posts back,
or the two deadlock.

## Hardest parts

| Done | Part | Why hard | Approach | Effort |
| --- | --- | --- | --- | --- |
| x | Checkboxes in the editor | CodeMirror replaces `- [ ]` with an atomic widget; RichEdit has no inline controls | marker characters in the background color with a checkbox drawn over them (position from `EM_POSFROMCHAR`, click through `EM_CHARFROMPOS`, caret skips the marker); an OLE object would corrupt the Markdown text; built in M1a ([[0008-native-editor-on-richedit]]) | L |
| x | Live styling without undo noise | every `CHARFORMAT` change lands in RichEdit's undo history | suspend undo around styling (verified); the whole text is parsed (about 30 ms for 1 MiB) and only changed runs are applied, long notes in idle time | L |
| | UI Automation for the self-drawn interface | today ARIA in the DOM comes for free | `IRawElementProviderSimple`, `IRawElementProviderFragment`, `IRawElementProviderFragmentRoot` through the `windows` crate; patterns per element type; focus and structure events | L, the largest item |
| | Paper grid and sheet | grid layout, overflow fade, ticks on cards, a modal sheet in the same window with focus trap and motion | own layout and drawing, UIA Grid or List | L |
| x | RichEdit basics | text limit, paragraph separator, built-in keys, RTF and image paste, auto URL | raise the limit over 1 MiB, normalise to LF, catch keys, plain text paste only, auto URL off; built in M1a | M |
| x | List continuation, Tab indent, CodeMirror comfort | RichEdit has none of it | own key handler, a deliberately shortened key list; built in M1a | M |
| | Line numbers beside RichEdit | no gutter; word wrap | own gutter child synced on scroll and update | M |
| | Dark mode for standard controls | ComCtl32 has no documented dark mode for combo box, edit frame, scrollbar, checkbox | draw them (recommended in the notes area) instead of undocumented theme calls | M to L |
| | Popup menus with a swatch row | Win32 menus are vertical | own popup for color menus, `TrackPopupMenuEx` for the rest | M |
| | Motion and reduced motion | about 40 transitions | an animation clock with easing on the GDI path | M |
| | Relative time and plurals in 12 languages | no Win32 equivalent of `Intl.RelativeTimeFormat` and `Intl.PluralRules` | own texts (few units) or `icu4x` | M |
| | Frameless sticky with shadow, corners and resize | non-client handling; Windows 10 without round corners; snapping | known pattern, test on Windows 10 1809 and 11; built in M1b ([[0009-native-sticky-window]]), resize and drag hit tests tested, shadow, corners and Windows 10 still to look at | M |
| x | Several windows on one UI thread with waiting flows | flush waits and file work must not block the UI thread | worker thread plus `PostMessage` back: `win::worker` with `WM_WORKER_DONE`, built in M1b | M |
| | Spell checking with suggestions | the WebView brought it | RichEdit spell checking plus `ISpellChecker` for the menu | M |
| | IME (ja, zh) | the WebView brought it | windowed RichEdit, as [[0007-native-windows-ui]] chose | S |

> [!question] Unverified
> Dark mode for ComCtl32 exists only through undocumented uxtheme ordinals and the
> "DarkMode_Explorer" theme; neither details nor stability across Windows updates are checked.
> Whether a windowless RichEdit would need the host to forward IME is moot while the editor stays
> windowed.

## Milestones
Each milestone is usable on its own and starts with the sticky note, as
[[0007-native-windows-ui]] orders. The native interface is its own program
(`crates/hangar-note-win`, binary `hangar-note-win`) with no channel to the Tauri app; both share
only the notes folder and its locks (addendum of [[0007-native-windows-ui]]). "Usable on its own"
means usable in the development build: the Tauri app stays the shipped one until M7. The
"in process" entries in the tables above mean inside the native app.

| Done | Nr. | Milestone | Content | Usable on its own because | Effort |
| --- | --- | --- | --- | --- | --- |
| | M0 | Foundation | core crate (done); the frontend logic ported (section above); i18n as one shared file; tokens and tones as constants (app tokens done in `crates/hangar-note-win/src/theme.rs`, checked against `src/styles.css` by a test); GDI drawing base (done: double-buffered GDI, text in Segoe UI Variable, rounded fills); PerMonitorV2 (done: manifest, `WM_DPICHANGED`); window base, theme detection, single instance and UI Automation fragments (done); the hybrid spike (dropped, see below) | nothing visible changes, but every module is tested | L |
| | M1 | Native sticky note | frameless window, head as drag area, +, menu, RichEdit editor with live styling, checkboxes, toggles and keys, formatting bar in both looks, status line with line numbers, every message, saving, leaving, conflict, outside change, bounds, title, compact Drive sign (static at first); opened at start for every note on the desktop and by `hangar-note-win --sticky <scope>/<id>`; the requests the notes area sends to a sticky note today (flush, delete, color) become direct calls once the native notes area exists | sticky notes are the product's core ([[0001-foundation]]) and run fully native in the development build, where most of the memory goes today | L |
| | M2 | Native tray and process model | notification icon, menu, left click, `TaskbarCreated`, texts from Rust, the quit flow, sign out; "All notes" waits for M3b | the native app runs on its own with a tray and native sticky notes | S to M |
| | M3a | Notes area core: sidebar and list | window, sidebar (head, levels, all notes, project folders, colors with filter and rename, footer), list (search, rows, context menu, keys, empty states, undo), app menu, UIA for every SZ element | first native notes area in Hangar wide | L |
| | M3b | Notes area core: note pane, trash, settings | editor shared with M1, preview, status line, notice slot, read-only chip, trash, settings, shortcut dialog; a stored `paper` look shows as Hangar for now, no look switch yet | every notes area feature native in one layout; the WebView is no longer needed | L |
| | M4 | Responsive and draggable | Hangar narrow, overlay sidebar, fold button, column edges for sidebar and list, breakpoints, look switch (Hangar only) | the window works from 420 px up | M |
| | M5 | Paper look | card grid, ticks on cards, modal sheet with focus trap, Paper rules, Paper sticky (floating pill), look switch and settings cards with both options | parity with [[0004-switchable-looks]] | L |
| | M6 | Polish | motion with reduced motion, animated Drive sign with bubble, hover blends, contrast tests, accessibility pass with Narrator and NVDA, mixed DPI | visual and accessible parity | M |
| | M7 | Removal | the release switches; `src/`, the Tauri crate, React, Vite and the pnpm toolchain go in one step; installer, CI matrix, release script and README screenshots adjusted; an ADR records the switch | smaller install, no WebView2 needed | M |

> [!note] Separate binary instead of hybrid
> Decided on 2026-11-28 (addendum of [[0007-native-windows-ui]]): the native interface is its own
> program on the core crate, not windows inside the Tauri process, and the two programs share only
> the notes folder. The hybrid mode and its tao spike fall away. The foundation's demo window
> (`hangar-note-win --demo`) measured 10.6 MB working set, 2.1 MB private bytes and a first paint
> 37 ms after the process start, median of five runs, without RichEdit; the release exe is 204 KB
> ([[native-demo-measurement]]).

> [!note] M1 in three steps
> M1a, the editor, is built: live styling, task boxes, toggles, list keys, plain paste, read-only,
> placeholder, cursor numbers through `EditorEvents::cursor_moved`, shown by
> `hangar-note-win --editor-demo [file]`. The window measured 17.7 MB working set, 2.9 MB private
> bytes and a first paint 62 ms after the process start ([[native-editor-measurement]]).
> M1b, the sticky note window and the app around it, is built ([[0009-native-sticky-window]]):
> `hangar-note-win` opens the notes on the desktop, `--sticky` and `--new`, one UI thread with a
> file worker, frame, head with title, progress, + and close, saving, closing, places, outside
> changes, read-only, a notice line; 19.9 MB working set with one sticky note and 20.5 MB with ten
> ([[native-sticky-measurement]]). M1c is built (addendum of [[0009-native-sticky-window]]): the
> menu, the formatting bar, the status line with line numbers, the message area with its actions,
> the compact Drive sign, following the settings and becoming writable at runtime; 20.2 MB working
> set with one sticky note and 20.8 MB with ten ([[native-sticky-finish-measurement]]).

Starting with the sticky note pays off: it uses only 16 commands, needs no list automation, and
puts the hardest piece (RichEdit with Markdown and checkboxes) on the table early; the notes area
reuses it.

## Open points
- The Ctrl+N finding under keyboard shortcuts.
- Line numbers of sticky notes: done in M1c (`stickyLineNumbers` in `settings.json`); the Tauri
  app keeps its own choice in the webview's storage until the switch. The Tauri app up to 0.2.0
  drops the field with every write of `settings.json`; that ends with the first Tauri release
  that reads the file anew before writing.
- The notes area's position is not kept today; parity means not keeping it, unless decided anew.
- The i18n key count: 238 per language, confirmed by the shared files `i18n/<language>.json`
  (M0a).
