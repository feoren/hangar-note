---
title: "ADR 0037: Print a note and save it as a PDF"
type: decision
status: accepted
superseded_by:
tags: [notes, print, pdf, shortcuts, capabilities, webview2]
sources: []
created: 2026-12-22
updated: 2026-12-22
---

# ADR 0037: Print a note and save it as a PDF

## Context
People want a note on paper (a shopping list, a checklist for a trip) or as a PDF to send. The app
has export as Markdown, nothing that lays a note out for reading.

Constraints:

- **No new rights without need** ([[0010-stay-on-tauri]]): every window has a minimal capability;
  no window may call `core:webview` or `core:window` commands it does not need.
- **No new dependency** for a PDF engine: the WebView already renders the preview.
- **Windows first** (WebView2); macOS and Linux follow later and must not be ruled out.
- **Ctrl+P** is caught today in release builds (`isBrowserKey`, `browserGuard.ts`): the WebView's
  own print would put the whole window with its sidebar and buttons on paper.
- A sticky note's window is small (a few hundred pixels).

## How printing works in Tauri 2 (read in the sources)

- `tauri::webview::Webview::print()` (tauri 2.12.7, `src/webview/mod.rs`) calls wry's `print()`.
  On Windows wry 0.57.4 (`src/webview2/mod.rs`) implements it as `eval("window.print()")`; on Linux
  WebKitGTK prints through its own print operation; on macOS through `WKWebView`.
- Tauri's webview plugin (`src/webview/plugin.rs`) says "window.print works on Linux/Windows; need
  to use the API on macOS" and on macOS only injects `scripts/print.js`, which replaces
  `window.print` with `invoke('plugin:webview|print')`. That command needs
  `core:webview:allow-print`, which is not in `core:webview:default`.
- So on Windows and Linux `window.print()` in the page is the same as Tauri's API and needs no
  permission; on macOS it needs `core:webview:allow-print` in the printing window's capability.
- WebView2's `window.print()` opens the browser's print preview dialog
  (`CoreWebView2PrintDialogKind.Browser`, "Opens the browser print preview dialog"; Microsoft Learn).
  The system dialog (`ShowPrintUI(System)`) needs a COM call through `ICoreWebView2_16`, which
  Tauri does not expose: unsafe code, a Windows-only path and the `webview2-com` crate directly,
  the same reasons `browserGuard.ts` gives for not turning browser keys off from Rust.
- The browser's print preview offers the destination "Save as PDF" besides the printers, and
  Windows has "Microsoft Print to PDF" as a printer anyway.
  > [!question] Unverified: "Save as PDF" in WebView2's preview is known from Edge; not seen in this
  > app's WebView2 yet. "Microsoft Print to PDF" covers the PDF either way.
- The preview is drawn inside the WebView, so it needs a window of some size.
  > [!question] Unverified: how the preview looks in a window of a sticky note's size was not
  > tried; the design below does not depend on it.

## Options

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| `window.print()` in the page with a print sheet and `@media print` (chosen) | no permission on Windows and Linux, no dependency, the preview's renderer and styles | the dialog is the browser's; its headers and footers are the person's choice |
| Tauri's `print` command | one API for all platforms | needs `core:webview:allow-print` on every printing window; on Windows it does the same `window.print()` |
| A PDF made in Rust (a PDF crate) or by a headless print | a file without a dialog | a new dependency or process, a second renderer for Markdown, and no paper |
| The system print dialog through COM | the familiar Windows dialog | unsafe COM code, Windows only, a direct `webview2-com` dependency |
| Print in the sticky window itself | no detour | the preview inside a small window; a sticky note cannot widen itself without window permissions |

## Decision

### The print sheet
`src/printNote.ts` renders the note with the preview's renderer (`renderMarkdown`, no raw HTML, no
links or images, [[0016-open-tasks-and-links]]) into an `<article class="print-sheet">` at the end
of `<body>`, hidden on screen. While it is there the root carries `print-note`, and the print
style in `styles.css` ("Printing a note") hides every other child of `<body>`, so nothing of the
app reaches the paper, whatever the window shows. The sheet:

- has the note's title as a heading, unless the note's first line already says it (the rule of
  `titleFromText`), so the title shows once;
- is light whatever the app theme: it sets the light theme's values on the variables the preview
  reads and `color-scheme: light`;
- shows tasks as checkboxes (enabled, so they do not print pale; `print-color-adjust: exact` keeps
  the fill of a done box) and due dates as words in a bordered badge ([[0036-task-due-dates]]);
- wraps long lines and code (`pre-wrap`, `overflow-wrap: anywhere`) instead of cutting them;
- keeps headings with what follows, list items, quotes and table rows whole, three lines at least
  at a page break (`orphans`, `widows`); a long code block may break across pages;
- draws borders instead of fills, as printers leave background colors out by default;
- uses `@page { margin: 16mm 18mm }`.

The page's title becomes the note's title while the dialog is open, so "Save as PDF" proposes the
note's name as the file name. Sheet, class and title go again at `afterprint`, or at the next
print at the latest. The module loads only when a note is printed (dynamic import).

### Where it is offered
- **Notes area**: "Print …" in the open note's menu and in every row's menu (with the other file
  actions beside "Export …"), and in the app menu's File. The open note prints as the editor shows
  it, saved or not; another note, and a note on the desktop, as it is saved. Nothing is saved for
  printing.
- **Sticky note**: "Print …" in its menu. It saves first, then asks the backend to have the notes
  area print it (`print_sticky`, a new request `HubRequest::Print`, the same way as "Earlier
  versions", [[0019-earlier-versions]]): the note comes from the window's label, never from the
  window's word, and the link gate holds a looping window back. A failed save prints nothing; the
  note's line says why. The notes area window has room for the dialog.
- **Shared notes** (their page and their sticky windows) are not part of this step.

### Ctrl+P
Ctrl+P (Cmd+P on macOS) prints the open note in the notes area and the note of a sticky window
(`matchPrintShortcut`, `src/shortcuts.ts`). No text field and no CodeMirror keymap uses it, and it is
what every program that prints uses, so it does not break the rule against Ctrl+letter where a text
field needs it. `isBrowserKey` still catches it, so the WebView never prints the whole window; both
windows also call `preventDefault` themselves, which covers development builds where the guard is
off. With no note open in the notes area the key does nothing. The shortcuts dialog lists it.

### Rights
One new app command, `print_sticky`, granted only to `capabilities/note.json` (tested in
`securityConfig.test.ts`). No `core:webview:allow-print` and no other core permission anywhere: on
Windows and Linux `window.print()` needs none. No new dependency, no change to the notes folder.

## Consequences
- macOS (planned) needs `core:webview:allow-print` in `hub.json` once the app ships there, as
  Tauri routes `window.print()` through that command on macOS; until then nothing changes.
- Headers and footers of the browser dialog (date, title, address) are the person's choice in the
  dialog; the address would read as the app's internal origin.
  > [!question] Unverified: whether WebView2's preview shows them by default; a hand check decides
  > whether the sheet should set `@page` margin boxes.
- A sticky note's print shows the notes area: it opens if it was closed, as for "Earlier versions".
- Printing from a sticky note prints the saved state: the sticky note saves first, and if that
  save fails nothing is printed.
- Ctrl+P does nothing in the notes area while a modal dialog (a native `<dialog>`: the shortcuts,
  the licenses, an import, "Send to Hangar") is open over the note.
- Printing shared notes can follow with the same sheet.

## Evidence
- tauri 2.12.7: `src/webview/mod.rs` (`Webview::print`), `src/webview/plugin.rs` (print script only
  on macOS and iOS), `src/webview/scripts/print.js`,
  `permissions/webview/autogenerated/reference.md` (default set without `allow-print`).
- wry 0.57.4: `src/webview2/mod.rs` (`print` is `eval("window.print()")`).
- Microsoft Learn, `CoreWebView2PrintDialogKind`: Browser "Opens the browser print preview
  dialog", System "Opens the system print dialog" (read 2026-12-22).
- `src/printNote.ts`, `src/printNote.test.ts`, the print style in `src/styles.css`,
  `src/shortcuts.ts` (`matchPrintShortcut`), `src/NotesArea.test.tsx` and
  `src/NoteWindow.test.tsx` ("printing"), `crates/hangar-note-core/src/requests.rs`
  (`HubRequest::Print`), `src-tauri/src/commands.rs` (`print_sticky`).
