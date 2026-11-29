---
title: "ADR 0008: The note editor on RichEdit: parser, styling, task boxes, undo"
type: decision
status: superseded
superseded_by: "[[0010-stay-on-tauri]]"
tags: [editor, richedit, markdown, win32, undo, accessibility, native]
sources: ["[[native-editor-measurement]]", "[[native-ui-measurement]]"]
created: 2026-11-28
updated: 2026-11-29
---

# ADR 0008: The note editor on RichEdit: parser, styling, task boxes, undo

> [!warning] Superseded
> Superseded on 2026-11-29 by [[0010-stay-on-tauri]]: Hangar Note stays on Tauri 2 and the native
> program `crates/hangar-note-win` is removed. Kept as a record of the decision and its evidence.

## Context
[[0007-native-windows-ui]] puts the note editor on RichEdit (`Msftedit.dll`). The Tauri editor
(`src/editor.ts`) is CodeMirror 6 with lezer's Markdown parser: live styling by syntax tags, task
boxes as replaced widgets, formatting toggles, list keys from `@codemirror/lang-markdown` 6.5.2.
RichEdit has none of that, records formatting in its undo history, pastes RTF and pictures, has
formatting shortcuts of its own and no inline controls. Milestone M1a ([[native-parity]]) rebuilds
the editor on it; the text must stay plain Markdown, the single source.

## Options

| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| Parser | own CommonMark parser | no dependency | emphasis, code spans and links by hand, the riskiest code |
| Parser | `pulldown-cmark` 0.13 (chosen) | CommonMark with GFM strikethrough and task lists, source ranges for every element, about 30 ms for 1 MiB; the native preview (M3b) needs it too | no GFM bare URLs (found by the editor itself), adds `unicase` |
| Styling | `EM_SETCHARFORMAT` on a selection | one message per run | moves the selection, scrolls, lands in the undo history |
| Styling | Text Object Model `ITextRange::SetFont` with prepared fonts, `Undo(tomSuspend)`, `Freeze` (chosen) | no selection change, no undo entries, no flicker; only runs whose look changed are applied | one COM call per run (about 26 µs measured) |
| Task box | OLE object in the text | a real control | the text would no longer be Markdown |
| Task box | `CFE_HIDDEN` on the marker, box drawn | the marker takes no room | caret and UI Automation behavior on hidden text unknown; the box needs room anyway |
| Task box | a glyph | drawn by RichEdit | no glyph stands for the three characters `[ ]` |
| Task box | marker and bullet in the background color, box drawn over them after RichEdit paints (chosen) | the text and its width stay; screen readers read `- [ ]`; a click on the marker flips the character | own drawing after every paint; captures through `PrintWindow` miss the box |
| Undo | `EM_SETUNDOLIMIT` tricks or replaying the history | none | fragile |
| Undo | `ITextDocument::Undo(tomSuspend)` and `Undo(tomResume)` around the styling (chosen) | documented TOM switch, verified: nothing of the styling can be undone | none found |

## Decision
- **Parsing.** `hangar_note_core::ui::markdown_style` styles a text with `pulldown-cmark`
  (`Options::ENABLE_STRIKETHROUGH | ENABLE_TASKLISTS | ENABLE_SUBSCRIPT | ENABLE_SUPERSCRIPT`,
  `into_offset_iter`) as the editor's `HighlightStyle` does: H1 bold 1.3em, H2 bold 1.15em, H3
  to H6 bold; bold, italic, strike; links, autolinks and bare `http://`, `https://` and `www.`
  URLs in the accent and underlined; code spans and the code of blocks in the monospace face
  (fences and info strings keep the body face, as lezer's `CodeText`); `~sub~` and `^sup^` plain
  with muted marks, so a single tilde never strikes (inside a word pulldown-cmark reads neither,
  where lezer would mute the marks); quotes italic; the marks (`#`, `**`, `*`, `~~`, backticks,
  list markers, `>`, fences, rules, link brackets) muted. The result is one list of
  runs in UTF-16 units that covers the text without gaps, plus the task boxes. A task needs a
  space after its box, as lezer reads it; a bullet right before the box belongs to the box. Tables
  and HTML get no styling (lezer would mute table pipes).
- **Applying.** After every change the editor parses the whole text, compares the runs with those
  it applied, shifted by the change (`runs_to_apply`, `shift_runs`), and applies only the
  differences through `ITextRange::SetFont` with one prepared font per look (`ITextFont` from
  `GetDuplicate` and `Reset(tomUndefined)`, so language and other properties stay), inside
  `Undo(tomSuspend)` and `Freeze`. Runs on screen first, then others for 12 ms, the rest in idle
  time on a timer (8 ms per tick), so typing stays ahead. Above 200,000 UTF-16 units the text is
  parsed anew only after a pause of 150 ms; until then runs and boxes move with the change.
  Measured: [[native-editor-measurement]].
- **Task boxes.** The box covers the marker (`[ ]`) and the bullet before it; those characters
  take the note's background color, and a 14 px box (3 px corners, 1 px frame in the text color;
  ticked: accent fill with the check mark U+E73E of Segoe Fluent Icons or Segoe MDL2 Assets) is
  drawn over them after RichEdit paints, keys and mouse moves included. A click on the marker
  flips the character in the text as one undo step, never while read-only, without moving the
  caret or the focus; the pointer is a hand there. A caret that lands inside a marker moves to its
  edge. Screen readers read the text, `- [ ] Milk`; the label "Done" of the Tauri box is not
  given (open, see below).
- **The label "Done", an option for M6.** RichEdit's own UI Automation provider owns the
  Document and its text; nothing can be added inside it without wrapping that provider
  (answering `WM_GETOBJECT` with an own provider that forwards Value and Text patterns), which is
  large and fragile. The cheaper way: the drawn boxes become UI Automation fragments of the
  window, beside the Document, through the existing `win::uia` (`AccessibleHost`): control type
  CheckBox, name "Done" (`note.task`), Toggle pattern with the ticked state, the box's rectangle,
  `Toggle` flipping the text as a click does. `win::uia` knows only buttons with Invoke today, so
  CheckBox and Toggle have to be added, and the elements change on every scroll. Not cheap
  enough for M1a; planned for the accessibility pass in M6, unverified until then whether Narrator
  and NVDA announce such siblings in a useful order next to the text.
- **Undo.** `Undo(tomSuspend)` around styling and line spacing; every edit of the editor's own
  (toggles, ticks, list keys) is one `ITextRange::SetText` framed by `EM_STOPGROUPTYPING`, one
  undo step. Verified by the probe in [[native-editor-measurement]].
- **Text form.** In with `\r` paragraphs (`ITextRange::SetText`, which never reads RTF, unlike
  `EM_SETTEXTEX` for a text starting with `{\rtf`), out with LF; Shift+Enter inserts a paragraph,
  not RichEdit's soft break; control characters from Ctrl combinations are dropped. The limit is
  4 Mi UTF-16 units, above any 1 MiB note. Automatic URL detection is off.
- **Paste and drop.** `IRichEditOleCallback::QueryAcceptData` accepts only data that offers
  `CF_UNICODETEXT` and makes RichEdit use it; `QueryInsertObject` refuses every object.
- **Keys.** The editor subclasses the control and decides every `WM_KEYDOWN` through
  `crate::shortcuts::editor_key` before RichEdit sees it: the note's shortcuts; Tab and Shift+Tab
  indent list lines by two spaces, elsewhere the focus moves on; Enter and Backspace run the
  ported list logic (`hangar_note_core::ui::list_edit`). Where no list or quote continues, and
  always with Shift, Enter runs `newline_and_indent`, the port of `insertNewlineAndIndent` of
  `@codemirror/commands` 6.11.1: the new line keeps the indentation (spaces, a tab counted as four
  columns), spaces after the cursor go, a line of spaces only is emptied, between `()`, `[]` or
  `{}` a further line opens, a selection is replaced; never RichEdit's bare paragraph break.
  Backspace in pure indentation runs `delete_indent_backward`, the port of `deleteCharBackward`:
  back to the previous indent unit of two columns, a tab as one character. Ctrl+Shift+Z redoes; every other Ctrl
  combination except select all, copy, paste, cut, undo, redo and the moving and deleting keys is
  swallowed, so RichEdit's formatting keys (alignment, spacing, underline, sub- and superscript,
  size) never change a look the text does not hold. The `WM_CHAR` that follows a handled key is
  taken out of the queue. CodeMirror's further keys (move line, copy line, extra cursors, delete
  line, select line, Ctrl+[ and Ctrl+]) are not rebuilt: RichEdit's own word and line movement
  stays.
- **Layout.** Padding as `.cm-content` through `EM_SETRECT` (8 px above, 14 px at the sides; the
  bottom padding of 16 px is not kept, and the top padding does not scroll with the text). Line
  height 1.5 as RichEdit's multiple spacing: 1.5 times the font size over the face's natural line
  height. Body face Segoe UI Variable Text (Segoe UI before Windows 11), 14 px; code in Cascadia
  Mono, Cascadia Code or Consolas. Font sizes are given in points scaled by the window's DPI over
  the control's `LOGPIXELSY` and set anew on `WM_DPICHANGED`.
- **Accessibility.** RichEdit's own provider (Document, Value and Text patterns, `IsReadOnly`);
  the name comes from `note.editorLabel` through `IAccPropServices::SetHwndPropStr`
  (`Name_Property_GUID`, `PROPID_ACC_NAME`).
- **Spell checking** stays switched on as the spike did (`SES_USECTF | SES_CTFALLOWPROOFING`,
  `IMF_SPELLCHECKING`); the language is RichEdit's own tagging of typed text.

## Consequences
- The editor is `crates/hangar-note-win/src/win/editor.rs` on `win/richedit.rs`; its pure rules
  live in `crates/hangar-note-win/src/editor_view.rs` and `src/shortcuts.rs`, the text logic in
  the core; all of them have tests. `hangar-note-win --editor-demo [file]` shows it.
- A 1 MiB note opens in under a second with its first screen styled; the rest follows within
  seconds while the note can be read and edited.
- Copying keeps RichEdit's clipboard data, RTF with the editor's colors included; pasting elsewhere
  may carry them.

> [!question] Unverified
> The spell checking squiggle on screen, IME input (ja, zh), 125 % and 150 % scaling and a move
> between monitors of different scale (the point sizes assume RichEdit converts with
> `LOGPIXELSY`), the look of a selection that covers a task box (RichEdit's selection colors and
> the box drawn over them), color emoji (RichEdit drew the apple of the sample in one color) and
> the boxes during smooth scrolling. All need a look by hand.

## Evidence
- [[native-editor-measurement]] (raw: `raw/2026-11-28-native-editor-measurement.md`): memory,
  first paint, the undo probe, line pitch, 1 MiB timings, UI Automation, read-only.
- [[native-ui-measurement]]: the spike that verified the spell checking flags.
- Code: `crates/hangar-note-core/src/ui/markdown_style.rs`, `ui/list_edit.rs`,
  `crates/hangar-note-win/src/win/editor.rs`, `win/richedit.rs`, `src/shortcuts.rs`.
